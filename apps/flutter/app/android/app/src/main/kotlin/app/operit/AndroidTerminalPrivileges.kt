package app.operit

import android.content.Context
import android.os.Binder
import android.os.Bundle
import android.os.DeadObjectException
import android.os.IBinder
import android.os.Parcel
import android.os.ParcelFileDescriptor
import android.util.Log
import app.operit.core.tools.system.AndroidCommandDeadline
import app.operit.core.tools.system.AndroidCommandProcessRunner
import app.operit.core.tools.system.AndroidPrivilegedCommandResult
import app.operit.core.tools.system.AndroidRootShell
import moe.shizuku.server.IRemoteProcess
import moe.shizuku.server.IShizukuService
import org.json.JSONArray
import org.json.JSONObject
import rikka.shizuku.Shizuku
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.UUID
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicInteger

/** Bridges only Android authorization and Binder mechanics; Rust chooses the transport. */
class AndroidTerminalPrivileges private constructor(private val context: Context) {
    companion object {
        @Volatile private var shared: AndroidTerminalPrivileges? = null

        private data class Pending(val server: IBinder, val uid: Int, val ready: CompletableFuture<IBinder>)
        private val pending = ConcurrentHashMap<String, Pending>()

        /** Accepts only the expected privileged identity and an unconsumed launch nonce. */
        fun receiveProcess(extras: Bundle): Bundle {
            val nonce = checkNotNull(extras.getString("nonce")) { "Terminal launch nonce is missing" }
            val launch = checkNotNull(pending[nonce]) { "Terminal launch is no longer pending" }
            check(Binder.getCallingUid() == launch.uid) { "Invalid terminal process publisher" }
            check(Shizuku.getBinder() === launch.server) { "Shizuku backend changed during terminal launch" }
            val binder = checkNotNull(extras.getBinder("terminal")) { "Terminal endpoint is missing" }
            check(launch.ready.complete(binder)) { "Terminal launch was already completed" }
            return Bundle().apply { putBinder("owner", checkNotNull(shared).owner) }
        }

        /** One client per process owns the direct terminal process and session handles. */
        fun shared(context: Context): AndroidTerminalPrivileges =
            shared ?: synchronized(this) {
                shared ?: AndroidTerminalPrivileges(context.applicationContext).also { shared = it }
            }
    }

    private val owner = Binder()
    private data class RemoteSession(val binder: IBinder, val pid: Int)
    private data class RemoteService(val server: IBinder, val binder: IBinder, val child: IRemoteProcess)
    private val sessions = ConcurrentHashMap<Int, RemoteSession>()
    private val nextSession = AtomicInteger(1)
    @Volatile private var service: RemoteService? = null

    /** Executes one native terminal bridge request without requesting new permissions. */
    fun execute(encoded: String): String = try {
        val request = JSONObject(encoded)
        when (request.getString("operation")) {
            "mtTerminalAvailable" -> JSONObject().put("available", MtTerminalExtension.available(context))
            "mtTerminalPrepare" -> JSONObject().put("prefix", MtTerminalExtension.prepare(context).absolutePath)
            "shizukuBashPrepare" -> MtTerminalExtension.prepareShizukuBash(context, request.getBoolean("mt")) { script ->
                val result = executePiped(script, 20_000L)
                check(result.exitCode == 0) { "Shizuku Bash setup failed: ${result.stderrText().take(512)}" }
            }
            "chrootBootstrap" -> JSONObject()
                .put("classpath", context.applicationInfo.sourceDir)
                .put("nativeLibraryDir", context.applicationInfo.nativeLibraryDir)
                .put("primaryStorage", android.os.Environment.getExternalStorageDirectory().absolutePath)
            "rootfsAuthorization" -> JSONObject().put("authorized", AndroidPrivilegeAuthorization.hasRootConsent(context))
            "rootfs" -> AndroidTerminalStorage.execute(context, request.getJSONObject("request"))
            "privileges" -> {
                val rootArguments = if (AndroidPrivilegeAuthorization.hasRootConsent(context)) {
                    AndroidRootShell.terminalSuArguments(AndroidPrivilegeAuthorization.rootExecutionSettings(context), 10_000L)
                } else null
                JSONObject()
                    .put("rootSuArguments", if (rootArguments == null) JSONObject.NULL else JSONArray(rootArguments))
                    .put("shizukuAuthorized", AndroidPrivilegeAuthorization.isShizukuAuthorized())
            }
            else -> remoteOperation(request)
        }.toString()
    } catch (error: Exception) {
        if (error is InterruptedException) Thread.currentThread().interrupt()
        JSONObject().put("error", error.message ?: error.javaClass.simpleName).toString()
    }

    /** Launches directly through Shizuku and receives its endpoint from this app's own provider. */
    @Synchronized
    private fun terminalBinder(): IBinder {
        check(AndroidPrivilegeAuthorization.isShizukuAuthorized()) { "Shizuku authorization is not granted" }
        val server = checkNotNull(Shizuku.getBinder()) { "Shizuku disconnected" }
        service?.let {
            if (it.server === server && it.binder.isBinderAlive) return it.binder
            stopProcess(it.binder)
            service = null
        }
        val uid = Shizuku.getUid()
        check(uid == 0 || uid == 2000) { "Unsupported Shizuku identity: $uid" }
        val ready = CompletableFuture<IBinder>()
        val nonce = UUID.randomUUID().toString()
        val info = context.applicationInfo
        val arguments = arrayOf(
            if (android.os.Process.is64Bit()) "/system/bin/app_process64" else "/system/bin/app_process32",
            "/", "app.operit.AndroidTerminalProcess", info.uid.toString(), context.packageName, nonce,
            "${info.nativeLibraryDir}/liboperit_flutter_bridge.so",
        )
        val environment = System.getenv() + mapOf(
            "CLASSPATH" to info.sourceDir, "LD_LIBRARY_PATH" to info.nativeLibraryDir,
            "HOME" to "/sdcard", "TMPDIR" to "/data/local/tmp",
        )
        pending[nonce] = Pending(server, uid, ready)
        var child: IRemoteProcess? = null
        val diagnostics = mutableListOf<java.io.Closeable>()
        try {
            val process = IShizukuService.Stub.asInterface(server).newProcess(
                arguments, environment.map { (key, value) -> "$key=$value" }.toTypedArray(), "/",
            )
            child = process
            process.outputStream.close()
            val stdout = ParcelFileDescriptor.AutoCloseInputStream(process.inputStream)
            diagnostics.add(stdout)
            val stderr = ParcelFileDescriptor.AutoCloseInputStream(process.errorStream)
            diagnostics.add(stderr)
            HostTaskScheduler.executeServices(arrayOf(
                Runnable { drainDiagnostics(stdout) }, Runnable { drainDiagnostics(stderr) },
            ))
            val binder = ready.get(10, TimeUnit.SECONDS)
            check(Shizuku.getBinder() === server) { "Shizuku backend changed during terminal launch" }
            service = RemoteService(server, binder, process)
            return binder
        } catch (error: Exception) {
            ready.cancel(false)
            // A late handoff must not leave a process waiting after its launch failed.
            if (ready.isDone && !ready.isCompletedExceptionally && !ready.isCancelled) {
                ready.getNow(null)?.let { stopProcess(it) }
            }
            runCatching { child?.destroy() }
            diagnostics.forEach { runCatching { it.close() } }
            if (error is TimeoutException) throw IllegalStateException(
                "Direct Shizuku terminal process did not publish its Binder; see OperitTerminal diagnostics", error)
            throw error
        } finally {
            pending.remove(nonce)
        }
    }

    /** Drains child diagnostics independently so startup failures remain visible and cannot fill a pipe. */
    private fun drainDiagnostics(input: java.io.InputStream) {
        try { input.bufferedReader().useLines { lines -> lines.forEach { Log.w("OperitTerminal", it) } } }
        catch (_: java.io.IOException) { /* Process teardown closes its diagnostics pipe. */ }
    }

    /** Asks the exact process to reclaim its PTYs without invoking any Shizuku service lifecycle API. */
    private fun stopProcess(binder: IBinder) {
        val data = Parcel.obtain()
        try {
            data.writeInterfaceToken(AndroidTerminalProcess.DESCRIPTOR)
            binder.transact(2, data, null, IBinder.FLAG_ONEWAY)
        } catch (_: DeadObjectException) { /* The process has already released its kernel resources. */ }
        finally { data.recycle() }
    }

    /** Transfers ordinary pipes while keeping the PTY and child owned by Shizuku. */
    private fun remoteOperation(request: JSONObject): JSONObject {
        val operation = request.getString("operation")
        val starting = operation == "start" || operation == "exec"
        if (starting) check(AndroidPrivilegeAuthorization.isShizukuAuthorized()) { "Shizuku authorization is not granted" }
        val handle = if (starting) nextSession.getAndIncrement() else request.getInt("pid")
        check(handle > 0) { "Shizuku terminal handle exhausted" }
        val session = if (starting) null else checkNotNull(sessions[handle]) { "Shizuku terminal session does not exist" }
        val binder = session?.binder ?: terminalBinder()
        // A restarted Shizuku service must never receive an old session's recycled PID.
        session?.let { request.put("pid", it.pid) }
        val data = Parcel.obtain()
        val reply = Parcel.obtain()
        try {
            data.writeInterfaceToken(AndroidTerminalProcess.DESCRIPTOR)
            val workspace = request.optJSONObject("workspace")?.let { mount ->
                WorkspaceTerminalBinder(context, mount.getString("path")).also {
                    mount.put("mountPath", it.mountPath)
                }
            }
            data.writeString(request.toString())
            data.writeStrongBinder(owner)
            if (workspace != null) data.writeStrongBinder(workspace)
            check(binder.transact(1, data, reply, 0)) { "Shizuku terminal transaction rejected" }
            reply.readException()
            val response = JSONObject(checkNotNull(reply.readString()))
            if (starting && !response.has("error")) {
                checkNotNull(reply.readTypedObject(ParcelFileDescriptor.CREATOR)).use { first ->
                    checkNotNull(reply.readTypedObject(ParcelFileDescriptor.CREATOR)).use { second ->
                        sessions[handle] = RemoteSession(binder, response.getInt("pid"))
                        response.put("pid", handle)
                        if (operation == "exec") {
                            response.put("stdoutFd", first.detachFd())
                            response.put("stderrFd", second.detachFd())
                        } else {
                            checkNotNull(reply.readTypedObject(ParcelFileDescriptor.CREATOR)).use { exit ->
                                response.put("readFd", first.detachFd())
                                response.put("writeFd", second.detachFd())
                                response.put("exitFd", exit.detachFd())
                            }
                        }
                    }
                }
            }
            return response
        } catch (error: DeadObjectException) {
            if (service?.binder === binder) service = null
            // The owning process is gone. Never send this session's PID to a replacement service.
            return when (operation) {
                "poll" -> JSONObject().put("exitCode", -1)
                "close" -> JSONObject()
                else -> throw error
            }
        } finally {
            if (operation == "close") sessions.remove(handle)
            reply.recycle()
            data.recycle()
        }
    }

    /** Runs noninteractive commands directly through the authorized Shizuku process API. */
    fun executePiped(command: String, timeoutMillis: Long): AndroidPrivilegedCommandResult {
        val deadline = AndroidCommandDeadline(timeoutMillis)
        check(AndroidPrivilegeAuthorization.isShizukuAuthorized()) { "Shizuku authorization is not granted" }
        val environment = (System.getenv() + mapOf("HOME" to "/sdcard", "TMPDIR" to "/data/local/tmp"))
        val arguments = when (val uid = Shizuku.getUid()) {
            2000 -> arrayOf("/system/bin/sh", "-c", command)
            0 -> arrayOf("${context.applicationInfo.nativeLibraryDir}/liboperit_shizuku.so",
                "--exec-shell", "/system/bin/sh", "-c", command)
            else -> throw SecurityException("Unsupported Shizuku identity: $uid")
        }
        val server = checkNotNull(Shizuku.getBinder()) { "Shizuku disconnected" }
        val process = IShizukuService.Stub.asInterface(server).newProcess(
            arguments, environment.map { (key, value) -> "$key=$value" }.toTypedArray(), "/",
        )
        try {
            process.outputStream.close()
            ParcelFileDescriptor.AutoCloseInputStream(process.inputStream).use { stdout ->
                ParcelFileDescriptor.AutoCloseInputStream(process.errorStream).use { stderr ->
                    return AndroidCommandProcessRunner.collect(
                        stdout = stdout,
                        stderr = stderr,
                        awaitExit = { process.waitFor() },
                        destroy = { process.destroy() },
                        timeoutMillis = deadline.remainingMillis(),
                    )
                }
            }
        } finally {
            process.destroy()
        }
    }
}
