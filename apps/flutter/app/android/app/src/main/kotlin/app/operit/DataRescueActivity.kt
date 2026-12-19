package app.operit

import android.app.ActivityManager
import android.os.Build
import android.os.Process
import android.content.Intent
import android.util.Log
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import dev.flutter.packages.file_selector_android.FileSelectorAndroidPlugin
import org.json.JSONObject

/** Hosts storage maintenance in a separate process without normal owner-system initialization. */
class DataRescueActivity : FlutterActivity() {
    private lateinit var storageHost: AndroidRuntimeHost
    private val rescueRequests = HostTaskExecutor(serial = true)

    /** Selects the maintenance route before Dart initializes any business service. */
    override fun getInitialRoute(): String = "/data-rescue"

    /** Registers only the offline Host ABI alongside ordinary file-picker plugins. */
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        val picker = FileSelectorAndroidPlugin()
        flutterEngine.plugins.add(picker)
        rescueRequests.execute { logMaintenanceExit() }
        storageHost = AndroidRuntimeHost(applicationContext)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "operit/runtime").setMethodCallHandler { call, result ->
            if (call.method != "dataRescue") {
                result.notImplemented()
            } else {
                val encoded = call.arguments as? String
                if (encoded == null) {
                    result.error("INVALID_ARGS", "dataRescue expects JSON text", null)
                } else {
                    try {
                        val command = JSONObject(encoded)
                        when (command.getString("operation")) {
                            "launchMode" -> result.success("{\"ok\":true,\"value\":{\"rescue\":true,\"canStopNormalProcess\":true,\"canManageFiles\":true,\"canMoveSelectedFile\":true}}")
                            "manageFiles" -> {
                                OperitDocumentManagement.open(this)
                                result.success("{\"ok\":true,\"value\":null}")
                            }
                            "stopNormalProcess" -> {
                                stopService(Intent(applicationContext, OperitCoreService::class.java))
                                val manager = getSystemService(ACTIVITY_SERVICE) as android.app.ActivityManager
                                val processes = manager.runningAppProcesses
                                if (processes != null) {
                                    for (process in processes) {
                                        if (process.uid == Process.myUid() && process.processName == packageName) Process.killProcess(process.pid)
                                    }
                                }
                                result.success("{\"ok\":true,\"value\":null}")
                            }
                            else -> rescueRequests.execute {
                                try {
                                    val transfer = command.getString("operation") == "moveSelectedFile"
                                    val request = if (transfer) JSONObject()
                                        .put("operation", "claimImportPath")
                                        .put("archiveId", command.getString("archiveId")).toString() else encoded
                                    val response = OperitRuntimeNative.dataRescue(storageHost.defaultRuntimeRootPath(), request, storageHost)
                                    val outcome = JSONObject(response)
                                    if (transfer && outcome.getBoolean("ok")) {
                                        picker.moveSelectedFile(command.getString("path"), java.io.File(outcome.getString("value")))
                                        outcome.put("value", JSONObject.NULL)
                                    }
                                    if (command.getString("operation") == "poll" && outcome.getBoolean("ok") &&
                                        outcome.optJSONObject("value")?.optBoolean("done") == true) {
                                        OperitDocumentManagement.notifyRootsChanged(applicationContext)
                                    }
                                    runOnUiThread { result.success(if (transfer) outcome.toString() else response) }
                                } catch (error: Throwable) {
                                    runOnUiThread { result.error("DATA_RESCUE_ERROR", error.message, null) }
                                }
                            }
                        }
                    } catch (error: Throwable) { result.error("DATA_RESCUE_ERROR", error.message, null) }
                }
            }
        }
    }

    /** Records the last maintenance process exit separately from normal app exits. */
    private fun logMaintenanceExit() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        try {
            val manager = getSystemService(ACTIVITY_SERVICE) as ActivityManager
            val exit = manager.getHistoricalProcessExitReasons(packageName, 0, 32)
                .firstOrNull { it.processName == "$packageName:maintenance" } ?: return
            Log.i("DataRescueActivity", "Previous maintenance exit at ${exit.timestamp}: reason=${exit.reason} status=${exit.status} pssKiB=${exit.pss}")
        } catch (error: RuntimeException) {
            Log.w("DataRescueActivity", "Cannot read maintenance exit history", error)
        }
    }

    /** Closes queued maintenance work and releases its lease when the owning window is destroyed. */
    override fun onDestroy() {
        if (::storageHost.isInitialized) {
            rescueRequests.execute {
                try {
                    val response = JSONObject(OperitRuntimeNative.dataRescue(
                        storageHost.defaultRuntimeRootPath(),
                        "{\"operation\":\"close\"}",
                        storageHost,
                    ))
                    if (!response.getBoolean("ok")) {
                        Log.e("DataRescueActivity", "Cannot close maintenance session: " + response.getString("error"))
                    }
                } finally {
                    storageHost.destroy()
                }
            }
        }
        rescueRequests.shutdown()
        super.onDestroy()
    }

}
