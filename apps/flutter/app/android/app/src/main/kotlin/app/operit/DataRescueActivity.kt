package app.operit

import android.app.ActivityManager
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.util.Log
import dev.flutter.packages.file_selector_android.FileSelectorAndroidPlugin
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import org.json.JSONObject
import java.io.File

/** Hosts storage maintenance in a separate process without normal owner-system initialization. */
class DataRescueActivity : FlutterActivity() {
    companion object {
        private const val TAG = "DataRescueActivity"
        private const val CLOSE = "{\"operation\":\"close\"}"
        private val rescueRequests = HostTaskExecutor(serial = true)
        private var sessionOwner: DataRescueActivity? = null

        /** Routes handoff to the current maintenance window on the main thread. */
        internal fun releaseIdleSession(reply: (Boolean) -> Unit) {
            val owner = sessionOwner
            if (owner == null) reply(true) else owner.requestIdleRelease(reply)
        }
    }

    private lateinit var storageHost: AndroidRuntimeHost
    private var pendingRequests = 0
    private var activeJob: Long? = null
    private val stagedArchives = mutableSetOf<String>()
    private var importPickerRequest: Int? = null
    private var importSelectionPending = false
    private var closing = false
    private var released = false
    private var runtimeBlocked = false

    /** Selects the maintenance route before Dart initializes any business service. */
    override fun getInitialRoute(): String = "/data-rescue"

    /** Registers only the offline Host ABI alongside ordinary file-picker plugins. */
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        val picker = FileSelectorAndroidPlugin()
        flutterEngine.plugins.add(picker)
        rescueRequests.execute { logMaintenanceExit() }
        storageHost = AndroidRuntimeHost(applicationContext)
        sessionOwner = this
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "operit/runtime").setMethodCallHandler { call, result ->
            if (call.method == "recentCrashFiles") {
                collectCrashFiles(applicationContext, result)
                return@setMethodCallHandler
            }
            if (call.method != "dataRescue") {
                result.notImplemented()
                return@setMethodCallHandler
            }
            val encoded = call.arguments as? String
            if (encoded == null) {
                result.error("INVALID_ARGS", "dataRescue expects JSON text", null)
                return@setMethodCallHandler
            }
            try {
                val command = JSONObject(encoded)
                when (val operation = command.getString("operation")) {
                    "launchMode" -> result.success("{\"ok\":true,\"value\":{\"rescue\":true,\"canStopNormalProcess\":true,\"canManageFiles\":true,\"canMoveSelectedFile\":true}}")
                    "stopNormalProcess" -> {
                        // Only the explicit stop-and-retry button may interrupt a stuck process.
                        if (runtimeBlocked && !closing) {
                            stopService(Intent(applicationContext, OperitCoreService::class.java))
                            val manager = getSystemService(ACTIVITY_SERVICE) as ActivityManager
                            manager.runningAppProcesses?.firstOrNull {
                                it.uid == android.os.Process.myUid() && it.processName == packageName
                            }?.let { android.os.Process.killProcess(it.pid) }
                        }
                        result.success("{\"ok\":true,\"value\":null}")
                    }
                    "close" -> {
                        if (closing) result.success("{\"ok\":true,\"value\":null}")
                        else enqueueRequest(command, operation, encoded, picker, result)
                    }
                    else -> when {
                        closing -> result.success(failure(R.string.data_rescue_handoff_busy))
                        operation == "manageFiles" -> {
                            OperitDocumentManagement.open(this)
                            result.success("{\"ok\":true,\"value\":null}")
                        }
                        else -> enqueueRequest(command, operation, encoded, picker, result)
                    }
                }
            } catch (error: Throwable) {
                result.error("DATA_RESCUE_ERROR", error.message, null)
            }
        }
    }

    /** Pins the session before dispatch so a handoff cannot race a queued or running request. */
    private fun enqueueRequest(
        command: JSONObject,
        operation: String,
        encoded: String,
        picker: FileSelectorAndroidPlugin,
        result: MethodChannel.Result,
        attempt: Int = 0,
    ) {
        pendingRequests++
        try {
            rescueRequests.execute {
                try {
                    val transfer = operation == "moveSelectedFile"
                    val request = if (transfer) JSONObject()
                        .put("operation", "claimImportPath")
                        .put("identityId", command.getString("identityId"))
                        .put("archiveId", command.getString("archiveId")).toString() else encoded
                    val outcome = nativeRequest(request)
                    if (transfer && outcome.getBoolean("ok")) {
                        picker.moveSelectedFile(command.getString("path"), File(outcome.getString("value")))
                        outcome.put("value", JSONObject.NULL)
                    }
                    runOnUiThread {
                        try {
                            recordOutcome(command, operation, outcome)
                            if (operation == "open") runtimeBlocked = DataRescueHandoff.rescueBlockedByRuntime(outcome)
                            if (operation == "open" && runtimeBlocked) {
                                // Reacquire the real lock after exit. The reply alone grants no access.
                                val retry = Runnable {
                                    if (closing || attempt >= 10) {
                                        result.success(failure(R.string.data_rescue_runtime_busy))
                                    } else {
                                        enqueueRequest(command, operation, encoded, picker, result, attempt + 1)
                                    }
                                }
                                if (attempt == 0) {
                                    DataRescueHandoff.requestRuntimeExit(applicationContext) { ready ->
                                        if (ready) window.decorView.postDelayed(retry, 80)
                                        else result.success(failure(R.string.data_rescue_runtime_busy))
                                    }
                                } else {
                                    window.decorView.postDelayed(retry, 80)
                                }
                            } else {
                                result.success(outcome.toString())
                            }
                        } catch (error: RuntimeException) {
                            result.error("DATA_RESCUE_ERROR", error.message, null)
                        } finally {
                            pendingRequests--
                        }
                    }
                } catch (error: Throwable) {
                    runOnUiThread {
                        pendingRequests--
                        result.error("DATA_RESCUE_ERROR", error.message, null)
                    }
                }
            }
        } catch (error: Throwable) {
            pendingRequests--
            throw error
        }
    }

    /** Keeps jobs and staged archives pinned across separate Dart calls and native picker writes. */
    private fun recordOutcome(command: JSONObject, operation: String, outcome: JSONObject) {
        val ok = outcome.getBoolean("ok")
        val value = outcome.optJSONObject("value")
        when (operation) {
            "start" -> if (ok) activeJob = checkNotNull(value).getLong("jobId")
            "poll" -> if (activeJob != null && command.getLong("jobId") == activeJob) {
                if (!ok || checkNotNull(value).getBoolean("done")) {
                    activeJob = null
                    if (ok) {
                        value?.optJSONObject("value")?.optString("archiveId")
                            ?.takeIf(String::isNotEmpty)?.let(stagedArchives::add)
                        OperitDocumentManagement.notifyRootsChanged(applicationContext)
                    }
                }
            }
            "beginUpload" -> if (ok) {
                stagedArchives.add(checkNotNull(value).getString("archiveId"))
                importSelectionPending = false
            }
            "discardArchive" -> if (ok) stagedArchives.remove(command.getString("archiveId"))
            "close" -> if (ok) {
                activeJob = null
                stagedArchives.clear()
                importSelectionPending = false
            }
        }
    }

    /** Protects the import picker and its asynchronous cache copy before Dart reserves the archive. */
    @Deprecated("Deprecated in Android API 35")
    override fun startActivityForResult(intent: Intent, requestCode: Int, options: Bundle?) {
        val pickingImport = requestCode >= 0 && intent.action == Intent.ACTION_OPEN_DOCUMENT
        if (pickingImport) {
            check(!closing) { getString(R.string.data_rescue_handoff_busy) }
            importPickerRequest = requestCode
        }
        try {
            super.startActivityForResult(intent, requestCode, options)
        } catch (error: RuntimeException) {
            if (pickingImport) importPickerRequest = null
            throw error
        }
    }

    /** Preserves the selected source until the staging request has succeeded. */
    @Deprecated("Deprecated in Android API 35")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode == importPickerRequest) {
            importPickerRequest = null
            importSelectionPending = resultCode == RESULT_OK
        }
        super.onActivityResult(requestCode, resultCode, data)
    }

    /** Closes maintenance only when every accepted request and file workflow has finished. */
    private fun requestIdleRelease(reply: (Boolean) -> Unit) {
        if (released) {
            reply(true)
            return
        }
        if (closing || pendingRequests != 0 || activeJob != null || stagedArchives.isNotEmpty() ||
            importPickerRequest != null || importSelectionPending
        ) {
            reply(false)
            return
        }
        closing = true
        try {
            rescueRequests.execute {
                val closed = closeSession()
                runOnUiThread {
                    released = closed
                    if (closed) {
                        if (!isFinishing && !isDestroyed) finishAndRemoveTask()
                    } else {
                        closing = false
                    }
                    reply(closed)
                }
            }
        } catch (error: RuntimeException) {
            closing = false
            Log.w(TAG, "Could not schedule maintenance release", error)
            reply(false)
        }
    }

    /** Reads the last maintenance process exit separately from normal app exits. */
    private fun logMaintenanceExit() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        try {
            val manager = getSystemService(ACTIVITY_SERVICE) as ActivityManager
            val exit = manager.getHistoricalProcessExitReasons(packageName, 0, 32)
                .firstOrNull { it.processName == "$packageName:maintenance" } ?: return
            Log.i(TAG, "Previous maintenance exit at ${exit.timestamp}: reason=${exit.reason} status=${exit.status} pssKiB=${exit.pss}")
        } catch (error: RuntimeException) {
            Log.w(TAG, "Cannot read maintenance exit history", error)
        }
    }

    /** Releases all accepted native work before the destroyed window's host is discarded. */
    override fun onDestroy() {
        if (::storageHost.isInitialized) {
            closing = true
            val alreadyReleased = released
            rescueRequests.execute {
                if (!alreadyReleased) closeSession()
                storageHost.runBackgroundAsync {
                    storageHost.destroy()
                    if (sessionOwner === this) sessionOwner = null
                }
            }
        }
        super.onDestroy()
    }

    /** Releases the native session and logs any failure before replying to the requester. */
    private fun closeSession(): Boolean = try {
        val response = nativeRequest(CLOSE)
        response.getBoolean("ok").also { ok ->
            if (!ok) Log.e(TAG, "Cannot close maintenance session: ${response.getString("error")}")
        }
    } catch (error: Throwable) {
        Log.e(TAG, "Cannot close maintenance session", error)
        false
    }

    /** Executes an offline command against the process's native storage owner. */
    private fun nativeRequest(request: String) = JSONObject(
        OperitRuntimeNative.dataRescue(storageHost.defaultRuntimeRootPath(), request, storageHost),
    )

    /** Encodes a localized busy response using the existing rescue channel contract. */
    private fun failure(message: Int): String = JSONObject()
        .put("ok", false)
        .put("error", getString(message))
        .toString()
}
