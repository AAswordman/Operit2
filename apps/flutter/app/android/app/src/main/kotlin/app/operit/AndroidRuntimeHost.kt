package app.operit

import android.content.Context
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.storage.StorageManager
import android.util.Log
import io.flutter.plugin.common.MethodChannel
import org.json.JSONObject
import java.io.File
import java.util.ArrayDeque
import java.util.Locale
import java.util.concurrent.ExecutorService

class AndroidRuntimeHost(context: Context) {
    private companion object {
        private const val TAG = "AndroidRuntimeHost"
    }

    private val applicationContext = context.applicationContext
    private val mainHandler = Handler(Looper.getMainLooper())
    // Main-thread callbacks share only the short-lived state lock.
    private val runtimeLock = Any()
    private val runtimeCreationLock = Any()
    private val runtimeExecutor: ExecutorService = HostTaskExecutor()
    private var runtimeHandle: Long = 0
    @Volatile private var runtimeStarting = false
    @Volatile private var activeWork = false

    /** Rejects automatic exit while startup or a reported Core execution is in progress. */
    fun canExitForRescue(): Boolean = !runtimeStarting && !activeWork && !runtimeExecutor.isShutdown

    private val pendingRuntimeEvents = ArrayDeque<String>()
    @Volatile private var configuredRoots: Pair<File, File>? = null
    @Volatile
    private var runtimeStartupState = "preparing"
    @Volatile
    private var runtimeStartupMessage = applicationContext.getString(app.operit.R.string.operit_runtime_preparing)

    private val documentFileSystem = AndroidDocumentFileSystem(applicationContext)
    private val terminalPrivileges by lazy { AndroidTerminalPrivileges.shared(applicationContext) }

    /** Serves native terminal privilege probes and remote PTY lifecycle operations. */
    fun terminalPrivilegeOperation(request: String): String = terminalPrivileges.execute(request)

    /** JNI worker entry point for capability-backed filesystem resources. */
    fun fileSystemResourceOperation(request: String): String = documentFileSystem.execute(request)

    /** Reads an immutable Flutter asset directly from the installed application package. */
    fun readBundledResource(key: String): ByteArray =
        applicationContext.assets.open("flutter_assets/$key").use { it.readBytes() }

    /** Executes a process-owned browser visit without requiring a Flutter engine or Activity. */
    fun webVisitOperation(request: String): String =
        io.flutter.plugins.webviewflutter.HostWebVisitManager.getInstance().execute(applicationContext, request)

    /** Keeps Wi-Fi multicast reception enabled for the native discovery daemon's lifetime. */
    fun acquireDiscoveryMulticastLock(): WifiManager.MulticastLock? {
        if (!applicationContext.packageManager.hasSystemFeature(PackageManager.FEATURE_WIFI)) {
            return null
        }
        val manager = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
        return manager.createMulticastLock("operit-service-discovery").apply {
            setReferenceCounted(false)
            acquire()
        }
    }

    /** Installs storage roots and accepts repeated identical configuration. */
    fun setStorageRoots(runtimePath: String?, workspacePath: String?) {
        val runtimeRoot = requiredAbsoluteRoot(runtimePath, "runtimeRoot")
        val workspaceRoot = requiredAbsoluteRoot(workspacePath, "workspaceRoot")
        synchronized(runtimeLock) {
            if (runtimeStarting || runtimeHandle != 0L) {
                if (configuredRoots != Pair(runtimeRoot, workspaceRoot)) {
                    throw IllegalStateException("Runtime and workspace roots cannot change after runtime startup begins")
                }
            }
            configuredRoots = Pair(runtimeRoot, workspaceRoot)
        }
    }

    /** Publishes Core-owned work revisions even when no Flutter engine is attached. */
    fun publishBackgroundWork(encoded: String) {
        val works = JSONObject(encoded).getJSONArray("works")
        activeWork = (0 until works.length()).any { works.getJSONObject(it).isNull("endedAtMillis") }
        mainHandler.post {
            try {
                app.operit.keep_alive.KeepAliveServiceHost.publishWorkSnapshot(encoded)
            } catch (error: RuntimeException) {
                Log.e(TAG, "Core work presentation failed", error)
                app.operit.keep_alive.KeepAliveServiceHost.reportWorkError(error.toString())
            }
        }
    }

    /** Stops the execution selected by an Android notification action. */
    fun stopBackgroundWork(workId: String) {
        runBackground {
            try {
                val response = JSONObject(OperitRuntimeNative.stopBackgroundWork(ensureRuntimeHandle(), workId))
                check(response.getBoolean("ok")) { response.getString("error") }
            } catch (error: Exception) {
                Log.e(TAG, "Background work stop failed: $workId", error)
                mainHandler.post { app.operit.keep_alive.KeepAliveServiceHost.reportWorkError(error.toString()) }
            }
        }
    }

    /** Returns whether Flutter has installed the roots required by the native Runtime. */
    fun isStorageConfigured(): Boolean = configuredRoots != null

    /** Moves the active Core and terminal mounts together while retaining every Flutter connection. */
    fun switchRuntimeIdentity(runtimePath: String?, workspacePath: String?): String {
        val runtime = requiredAbsoluteRoot(runtimePath, "runtimeRoot")
        val workspace = requiredAbsoluteRoot(workspacePath, "workspaceRoot")
        val handle = ensureRuntimeHandle()
        val previous = storageRoots()
        val rootfs = File(requireNotNull(android.system.Os.getenv("OPERIT_ANDROID_ROOTFS_DIR")))
        var admitted = false
        try {
            AndroidRuntimeAssets.installIdentityRoots(rootfs, runtime, workspace)
            val response = OperitRuntimeNative.switchRuntimeIdentity(handle, runtime.path, workspace.path)
            admitted = JSONObject(response).getBoolean("ok")
            if (admitted) {
                configuredRoots = Pair(runtime, workspace)
                prepareStorageDirectories(runtime, workspace)
            }
            return response
        } finally {
            if (!admitted) AndroidRuntimeAssets.installIdentityRoots(rootfs, previous.first, previous.second)
        }
    }

    /** Serializes native creation without blocking main-thread storage and lifecycle callbacks. */
    fun ensureRuntimeHandle(): Long {
        check(!BuildConfig.OPERIT_EXTERNAL_RUNTIME) { "The module UI does not own an application Core" }
        synchronized(runtimeLock) {
            if (runtimeHandle != 0L) {
                return runtimeHandle
            }
        }
        synchronized(runtimeCreationLock) {
            val storageRoots = synchronized(runtimeLock) {
                if (runtimeHandle != 0L) {
                    return runtimeHandle
                }
                val roots = storageRoots()
                runtimeStarting = true
                roots
            }
            val startedAtMillis = System.currentTimeMillis()
            updateRuntimeStartupStatus("preparingAssets", applicationContext.getString(app.operit.R.string.operit_runtime_preparing_assets))
            Log.i(TAG, "native runtime create start")
            try {
                val leaseResponse = OperitRuntimeNative.dataRescue(
                    defaultRuntimeRootPath(),
                    "{\"operation\":\"runtimeLease\"}",
                    this,
                )
                if (!JSONObject(leaseResponse).optBoolean("ok", false)) {
                    throw IllegalStateException("Runtime storage lease was not acquired: $leaseResponse")
                }
                mainHandler.post { DataRescueHandoff.listenForRescue(applicationContext, this) }
                val paths = prepareAndroidRuntimePaths(storageRoots.first, storageRoots.second)
                updateRuntimeStartupStatus("initializingCore", applicationContext.getString(app.operit.R.string.operit_runtime_initializing))
                Log.i(
                    TAG,
                    "native runtime assets ready elapsedMs=" +
                        (System.currentTimeMillis() - startedAtMillis),
                )
                val createdHandle = OperitRuntimeNative.create(
                    paths.runtimeRoot.absolutePath,
                    paths.workspaceRoot.absolutePath,
                    defaultRuntimeRootPath(),
                    Build.MODEL,
                    this,
                )
                if (createdHandle == 0L) {
                    throw IllegalStateException(OperitRuntimeNative.createError())
                }
                synchronized(runtimeLock) {
                    runtimeHandle = createdHandle
                    runtimeStarting = false
                    flushPendingRuntimeEventsLocked()
                }
                updateRuntimeStartupStatus("ready", applicationContext.getString(app.operit.R.string.operit_runtime_ready))
                Log.i(
                    TAG,
                    "native runtime create done elapsedMs=" +
                        (System.currentTimeMillis() - startedAtMillis),
                )
                return createdHandle
            } catch (error: Throwable) {
                synchronized(runtimeLock) {
                    runtimeStarting = false
                }
                updateRuntimeStartupStatus("failed", applicationContext.getString(app.operit.R.string.operit_runtime_failed))
                throw error
            }
        }
    }

    /** Returns the current native runtime startup stage for Flutter bootstrap UI. */
    fun runtimeStartupStatusMap(): Map<String, String> {
        return mapOf(
            "state" to runtimeStartupState,
            "message" to runtimeStartupMessage,
        )
    }

    /** Executes a runtime bridge call on the runtime executor. */
    fun <T> runRuntime(result: MethodChannel.Result, block: () -> T) {
        runtimeExecutor.execute {
            try {
                val response = block()
                mainHandler.post { result.success(response) }
            } catch (error: Throwable) {
                mainHandler.post {
                    result.error("RUNTIME_BRIDGE_ERROR", error.message, null)
                }
            }
        }
    }

    /** Executes host work on the runtime executor. */
    fun runBackground(block: () -> Unit) {
        runtimeExecutor.execute(block)
    }

    /** Queues Android host and lifecycle events without waiting for native Core processing. */
    fun emitRuntimeEvent(event: org.json.JSONObject) {
        val eventJson = event.toString()
        synchronized(runtimeLock) {
            val handle = runtimeHandle
            if (handle == 0L) {
                pendingRuntimeEvents.addLast(eventJson)
                return
            }
            scheduleRuntimeEventLocked(handle, eventJson)
        }
    }

    /** Schedules queued host events while the caller holds the state lock. */
    private fun flushPendingRuntimeEventsLocked() {
        while (pendingRuntimeEvents.isNotEmpty()) {
            scheduleRuntimeEventLocked(runtimeHandle, pendingRuntimeEvents.removeFirst())
        }
    }

    /** Dispatches one host event to the worker pool without running JNI under the state lock. */
    private fun scheduleRuntimeEventLocked(handle: Long, eventJson: String) {
        runtimeExecutor.execute {
            try {
                val response = OperitRuntimeNative.emitRuntimeEvent(handle, eventJson)
                val result = org.json.JSONObject(response)
                check(result.getBoolean("ok")) {
                    result.optString("error", "Core rejected Android runtime event")
                }
            } catch (error: Throwable) {
                Log.e(TAG, "failed to deliver Android runtime event", error)
            }
        }
    }

    /** Prepares Android runtime assets for the configured storage roots. */
    fun prepareAndroidRuntimePaths(): AndroidRuntimePaths {
        val roots = storageRoots()
        return prepareAndroidRuntimePaths(roots.first, roots.second)
    }

    /** Captures both roots from one published identity. */
    private fun storageRoots(): Pair<File, File> = checkNotNull(configuredRoots) { "Storage roots are not configured" }

    /** Prepares filesystem assets outside the state lock using one immutable root snapshot. */
    private fun prepareAndroidRuntimePaths(
        runtimeRoot: File,
        workspaceRoot: File,
    ): AndroidRuntimePaths {
        prepareStorageDirectories(runtimeRoot, workspaceRoot)
        return AndroidRuntimeAssets.prepare(applicationContext, runtimeRoot, workspaceRoot)
    }

    /** Creates storage directories and media markers only for an admitted identity. */
    private fun prepareStorageDirectories(runtimeRoot: File, workspaceRoot: File) {
        runtimeRoot.mkdirs()
        workspaceRoot.mkdirs()
        val sharedStorageRoots = sharedStorageRoots()
        for (root in setOf(runtimeRoot, workspaceRoot)) {
            runCatching { AndroidRuntimeMediaExclusion.ensureMarker(root, sharedStorageRoots) }
                .onFailure { Log.w(TAG, "Could not create .nomedia in ${root.path}", it) }
        }
    }

    @Suppress("DEPRECATION")
    private fun sharedStorageRoots(): List<File> = buildList {
        add(Environment.getExternalStorageDirectory())
        add(File("/sdcard"))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val storage = applicationContext.getSystemService(StorageManager::class.java)
            storage?.storageVolumes?.mapNotNullTo(this) { it.directory }
        }
    }

    /** Returns the platform default runtime and workspace roots. */
    fun defaultStoragePathsMap(): Map<String, String> {
        val base = applicationContext.filesDir
        return mapOf(
            "runtimeRoot" to File(base, "runtime").absolutePath,
            "workspaceRoot" to File(base, "workspaces").absolutePath,
        )
    }

    /** Returns the platform default Runtime root used to locate client bootstrap state. */
    fun defaultRuntimeRootPath(): String {
        return File(applicationContext.filesDir, "runtime").absolutePath
    }

    /** Returns normalized storage paths without creating the runtime. */
    fun storagePathsMap(runtimePath: String?, workspacePath: String?): Map<String, String> {
        val runtimeRoot = requiredAbsoluteRoot(runtimePath, "runtimeRoot")
        val workspaceRoot = requiredAbsoluteRoot(workspacePath, "workspaceRoot")
        return mapOf(
            "runtimeRoot" to runtimeRoot.absolutePath,
            "workspaceRoot" to workspaceRoot.absolutePath,
        )
    }

    /** Returns Android runtime asset and storage diagnostics. */
    fun androidRuntimePathsMap(): Map<String, String> {
        val paths = prepareAndroidRuntimePaths()
        return mapOf(
            "abi" to paths.abi,
            "runtimeDir" to paths.runtimeDir.absolutePath,
            "rootfsDir" to paths.rootfsDir.absolutePath,
            "busybox" to paths.busybox.absolutePath,
            "bash" to paths.bash.absolutePath,
            "proot" to paths.proot.absolutePath,
            "loader" to paths.loader.absolutePath,
            "nativeLibraryDir" to paths.nativeLibraryDir.absolutePath,
            "runtimeRoot" to paths.runtimeRoot.absolutePath,
            "workspaceRoot" to paths.workspaceRoot.absolutePath,
            "internalRoot" to paths.internalRoot.absolutePath,
            "tmpDir" to paths.tmpDir.absolutePath,
        )
    }

    /** Releases the native runtime and executor. */
    fun destroy() {
        runtimeExecutor.shutdownNow()
        synchronized(runtimeCreationLock) {
            val handle = synchronized(runtimeLock) {
                val activeHandle = runtimeHandle
                runtimeHandle = 0
                activeHandle
            }
            if (handle != 0L) {
                OperitRuntimeNative.destroy(handle)
            }
            documentFileSystem.close()
        }
    }

    /** Reads host secret bytes for native Runtime calls. */
    fun readHostSecret(key: String): ByteArray? {
        return AndroidHostSecretStore.read(applicationContext, key)
    }

    /** Writes host secret bytes for native Runtime calls. */
    fun writeHostSecret(key: String, content: ByteArray) {
        AndroidHostSecretStore.write(applicationContext, key, content)
    }

    /** Deletes host secret bytes for native Runtime calls. */
    fun deleteHostSecret(key: String) {
        AndroidHostSecretStore.delete(applicationContext, key)
    }

    /** Returns the Android system locale language tag. */
    fun systemLanguageCode(): String = Locale.getDefault().toLanguageTag()

    /** Reconciles ToolPkg timers and intervals with Android AlarmManager. */
    fun replaceHostRuntimeEventSchedules(schedulesJson: String) {
        AndroidHostEventScheduler.replaceSchedules(applicationContext, schedulesJson)
    }

    /** Executes one installed local speech-to-text model request. */
    fun transcribeLocalSpeech(requestJson: String): String {
        return AndroidLocalInference.transcribe(requestJson)
    }

    /** Executes one installed local text-to-speech model request. */
    fun synthesizeLocalSpeech(requestJson: String): String {
        return AndroidLocalInference.synthesize(requestJson)
    }

    /** Updates the startup stage after a real native runtime lifecycle boundary. */
    private fun updateRuntimeStartupStatus(state: String, message: String) {
        runtimeStartupState = state
        runtimeStartupMessage = message
    }

    /** Validates one required absolute storage root. */
    private fun requiredAbsoluteRoot(path: String?, label: String): File {
        val value = path?.trim()
        require(!value.isNullOrEmpty()) { "$label is required" }
        val root = File(value)
        require(root.isAbsolute) { "$label must be an absolute path" }
        return root.absoluteFile.normalize()
    }
}
