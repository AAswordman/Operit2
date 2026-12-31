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
import java.util.Locale
import java.util.concurrent.ExecutorService

import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.coroutines.suspendCoroutine
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

class AndroidRuntimeHost(context: Context) {
    private companion object {
        private const val TAG = "AndroidRuntimeHost"
    }

    private val applicationContext = context.applicationContext
    private val mainHandler = Handler(Looper.getMainLooper())
    private val runtimeExecutor: ExecutorService = HostTaskExecutor()
    private val runtimeScope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    // Runtime ownership is confined to Main. The coroutine mutex spans native completions.
    private val runtimeOperations = Mutex()
    private val storageConfigured = CompletableDeferred<Unit>()
    private var nextStartup = CompletableDeferred<CompletableDeferred<Long>>()
    private var startup: CompletableDeferred<Long>? = null
    private var runtimeHandle = 0L
    @Volatile private var destroyed = false
    @Volatile private var runtimeStarting = false
    @Volatile private var runtimeSwitching = false
    @Volatile private var activeWork = false

    /** Rejects automatic exit while startup or a reported Core execution is in progress. */
    fun canExitForRescue(): Boolean = !runtimeStarting && !runtimeSwitching && !activeWork && !destroyed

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
        check(Looper.myLooper() == Looper.getMainLooper()) { "Storage roots must be configured on Main" }
        check(!destroyed) { "The Android runtime host has been destroyed" }
        val roots = Pair(runtimeRoot, workspaceRoot)
        check(startup == null || configuredRoots == roots) {
            "Runtime and workspace roots cannot change after runtime startup begins"
        }
        configuredRoots = roots
        storageConfigured.complete(Unit)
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
        runBackgroundAsync {
            try {
                withRuntimeHandle { handle ->
                    val (_, encoded) = awaitNative { completion ->
                        OperitRuntimeNative.stopBackgroundWork(handle, workId, completion)
                    }
                    val response = JSONObject(checkNotNull(encoded))
                    check(response.getBoolean("ok")) { response.getString("error") }
                }
            } catch (error: Exception) {
                Log.e(TAG, "Background work stop failed: $workId", error)
                mainHandler.post { app.operit.keep_alive.KeepAliveServiceHost.reportWorkError(error.toString()) }
            }
        }
    }

    /** Moves Core and terminal mounts together while retaining all Flutter connections. */
    suspend fun switchRuntimeIdentity(runtimePath: String?, workspacePath: String?): String {
        val runtime = requiredAbsoluteRoot(runtimePath, "runtimeRoot")
        val workspace = requiredAbsoluteRoot(workspacePath, "workspaceRoot")
        return withRuntimeHandle { handle ->
            val previous = storageRoots()
            val rootfs = File(requireNotNull(android.system.Os.getenv("OPERIT_ANDROID_ROOTFS_DIR")))
            runtimeSwitching = true
            var admitted = false
            var failure: Throwable? = null
            try {
                runHostWork { AndroidRuntimeAssets.installIdentityRoots(rootfs, runtime, workspace) }
                val response = awaitNative { completion ->
                    OperitRuntimeNative.switchRuntimeIdentity(handle, runtime.path, workspace.path, completion)
                }.second ?: error("Native identity switch returned no response")
                admitted = JSONObject(response).getBoolean("ok")
                if (admitted) {
                    configuredRoots = Pair(runtime, workspace)
                    runHostWork { prepareStorageDirectories(runtime, workspace) }
                } else {
                    failure = IllegalStateException(JSONObject(response).getString("error"))
                }
                response
            } catch (error: Throwable) {
                failure = error
                throw error
            } finally {
                try {
                    if (!admitted) {
                        runHostWork { AndroidRuntimeAssets.installIdentityRoots(rootfs, previous.first, previous.second) }
                    }
                } catch (rollbackError: Throwable) {
                    val original = checkNotNull(failure)
                    original.addSuppressed(rollbackError)
                    throw IllegalStateException("${original.message}; Android mount rollback failed: ${rollbackError.message}", original)
                } finally {
                    runtimeSwitching = false
                }
            }
        }
    }

    /** Waits for the shared startup attempt before running an operation with the live handle. */
    suspend fun <T> withRuntimeHandle(block: suspend (Long) -> T): T {
        check(Looper.myLooper() == Looper.getMainLooper()) { "Runtime operations must run on Main" }
        check(!BuildConfig.OPERIT_EXTERNAL_RUNTIME) { "The module UI does not own an application Core" }
        storageConfigured.await()
        check(!destroyed) { "The Android runtime host has been destroyed" }
        val attempt = startup ?: CompletableDeferred<Long>().also {
            startup = it
            nextStartup.complete(it)
            runtimeStarting = true
            runtimeScope.launch { startRuntime(it) }
        }
        val handle = attempt.await()
        return runtimeOperations.withLock {
            check(!destroyed) { "The Android runtime host has been destroyed" }
            // Keep the handle and any identity cleanup alive through native completion.
            withContext(NonCancellable) { block(handle) }
        }
    }

    /** Runs one process-owned startup attempt and resolves every caller waiting for it. */
    private suspend fun startRuntime(attempt: CompletableDeferred<Long>) {
        runtimeOperations.withLock {
            try {
                check(!destroyed) { "The Android runtime host has been destroyed" }
                val roots = storageRoots()
                updateRuntimeStartupStatus("preparingAssets", applicationContext.getString(R.string.operit_runtime_preparing_assets))
                val paths = runHostWork {
                    val leaseResponse = OperitRuntimeNative.dataRescue(
                        defaultRuntimeRootPath(), "{\"operation\":\"runtimeLease\"}", this,
                    )
                    check(JSONObject(leaseResponse).getBoolean("ok")) {
                        "Runtime storage lease was not acquired: $leaseResponse"
                    }
                    mainHandler.post { DataRescueHandoff.listenForRescue(applicationContext, this) }
                    prepareAndroidRuntimePaths(roots.first, roots.second).also { paths ->
                        AndroidRuntimeAssets.installIdentityRoots(paths.rootfsDir, roots.first, roots.second)
                    }
                }
                check(!destroyed) { "The Android runtime host has been destroyed" }
                updateRuntimeStartupStatus("initializingCore", applicationContext.getString(R.string.operit_runtime_initializing))
                val (handle, _) = awaitNative { completion ->
                    OperitRuntimeNative.create(
                        paths.runtimeRoot.absolutePath, paths.workspaceRoot.absolutePath,
                        defaultRuntimeRootPath(), Build.MODEL, this, completion,
                    )
                }
                check(handle != 0L) { "Native startup returned no runtime handle" }
                if (destroyed) {
                    runHostWork { OperitRuntimeNative.destroy(handle) }
                    return@withLock
                }
                runtimeHandle = handle
                updateRuntimeStartupStatus("ready", applicationContext.getString(R.string.operit_runtime_ready))
                attempt.complete(handle)
            } catch (error: Throwable) {
                startup = null
                if (!destroyed) {
                    nextStartup = CompletableDeferred()
                    updateRuntimeStartupStatus("failed", applicationContext.getString(R.string.operit_runtime_failed))
                }
                attempt.completeExceptionally(error)
            } finally {
                runtimeStarting = false
            }
        }
    }

    /** Suspends the caller until native admission completes or reports its error. */
    private suspend fun awaitNative(submit: (OperitRuntimeNative.Completion) -> Unit): Pair<Long, String?> =
        suspendCoroutine { continuation ->
            submit { handle, value, error ->
                if (error == null) continuation.resume(Pair(handle, value))
                else continuation.resumeWithException(IllegalStateException(error))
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

    /** Runs a suspendable bridge call and completes the Flutter result on Main. */
    fun <T> runRuntimeAsync(result: MethodChannel.Result, block: suspend () -> T) {
        runBackgroundAsync {
            val response = try {
                block()
            } catch (error: Throwable) {
                result.error("RUNTIME_BRIDGE_ERROR", error.message, null)
                return@runBackgroundAsync
            }
            result.success(response)
        }
    }

    /** Starts process-owned work on Main so runtime readiness can suspend the caller. */
    fun runBackgroundAsync(block: suspend () -> Unit) {
        runtimeScope.launch { block() }
    }

    /** Resumes on the caller's dispatcher after existing Host worker capacity runs the request. */
    suspend fun <T> runHostWork(block: () -> T): T = suspendCoroutine { continuation ->
        runtimeExecutor.execute { continuation.resumeWith(runCatching(block)) }
    }

    /** Retains host events through startup and logs a delivery failure explicitly. */
    fun emitRuntimeEvent(event: JSONObject) {
        val encoded = event.toString()
        runBackgroundAsync {
            try {
                check(!destroyed) { "The Android runtime host has been destroyed" }
                val attempt = startup ?: nextStartup.await()
                attempt.await()
                withRuntimeHandle { handle ->
                    val (_, result) = awaitNative { completion ->
                        OperitRuntimeNative.emitRuntimeEvent(handle, encoded, completion)
                    }
                    val response = JSONObject(checkNotNull(result))
                    check(response.getBoolean("ok")) { response.getString("error") }
                }
            } catch (error: Throwable) {
                Log.e(TAG, "Failed to deliver Android runtime event", error)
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

    /** Cancels startup waiters and releases the owner after in-flight native work completes. */
    suspend fun destroy() = withContext(Dispatchers.Main.immediate + NonCancellable) {
        if (!destroyed) {
            destroyed = true
            val closed = IllegalStateException("The Android runtime host has been destroyed")
            storageConfigured.completeExceptionally(closed)
            nextStartup.completeExceptionally(closed)
            startup?.completeExceptionally(closed)
        }
        runtimeOperations.withLock {
            if (runtimeExecutor.isShutdown) return@withLock
            val handle = runtimeHandle
            runtimeHandle = 0L
            try {
                runHostWork {
                    if (handle != 0L) OperitRuntimeNative.destroy(handle)
                    documentFileSystem.close()
                }
            } finally {
                runtimeExecutor.shutdown()
            }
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
