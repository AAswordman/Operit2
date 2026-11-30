package app.operit

import android.content.ComponentName
import android.content.Context
import android.content.ServiceConnection
import android.os.Binder
import android.os.DeadObjectException
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Parcel
import android.os.ParcelFileDescriptor
import android.util.Log
import app.operit.core.tools.system.AndroidCommandDeadline
import app.operit.core.tools.system.AndroidCommandProcessRunner
import app.operit.core.tools.system.AndroidPrivilegedCommandResult
import app.operit.core.tools.system.AndroidRootShell
import moe.shizuku.server.IShizukuService
import org.json.JSONArray
import org.json.JSONObject
import rikka.shizuku.Shizuku
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicInteger

/** Bridges only Android authorization and Binder mechanics; Rust chooses the transport. */
class AndroidTerminalPrivileges private constructor(private val context: Context) {
    companion object {
        @Volatile private var shared: AndroidTerminalPrivileges? = null

        /** One client per process: the privileged service accepts a single owner token. */
        fun shared(context: Context): AndroidTerminalPrivileges =
            shared ?: synchronized(this) {
                shared ?: AndroidTerminalPrivileges(context.applicationContext).also { shared = it }
            }
    }

    private val mainHandler = Handler(Looper.getMainLooper())
    private val owner = Binder()
    private data class RemoteSession(val binder: IBinder, val pid: Int)
    private data class RemoteService(val server: IBinder, val binder: IBinder)
    private val sessions = ConcurrentHashMap<Int, RemoteSession>()
    private val nextSession = AtomicInteger(1)
    private val nextBinding = AtomicInteger(1)
    @Volatile private var service: RemoteService? = null

    /** Executes one native terminal bridge request without requesting new permissions. */
    fun execute(encoded: String): String = try {
        val request = JSONObject(encoded)
        if (request.getString("operation") == "privileges") {
            val rootArguments = if (AndroidPrivilegeAuthorization.hasRootConsent(context)) {
                AndroidRootShell.terminalSuArguments(AndroidPrivilegeAuthorization.rootExecutionSettings(context), 10_000L)
            } else null
            JSONObject()
                .put("rootSuArguments", if (rootArguments == null) JSONObject.NULL else JSONArray(rootArguments))
                .put("shizukuAuthorized", AndroidPrivilegeAuthorization.isShizukuAuthorized())
                .toString()
        } else {
            remoteOperation(request).toString()
        }
    } catch (error: Exception) {
        if (error is InterruptedException) Thread.currentThread().interrupt()
        JSONObject().put("error", error.message ?: error.javaClass.simpleName).toString()
    }

    /** Obtains one service connection; an existing session never reconnects to a new process. */
    @Synchronized
    private fun bindService(): IBinder {
        check(AndroidPrivilegeAuthorization.isShizukuAuthorized()) { "Shizuku authorization is not granted" }
        val server = checkNotNull(Shizuku.getBinder()) { "Shizuku disconnected" }
        service?.let { if (it.server === server && it.binder.isBinderAlive) return it.binder }
        val args = Shizuku.UserServiceArgs(ComponentName(context, AndroidTerminalUserService::class.java))
            .daemon(false).processNameSuffix("terminal").version(1).tag("operit-terminal-${nextBinding.getAndIncrement()}")
        val ready = CompletableFuture<IBinder>()
        var boundBinder: IBinder? = null
        val connection = object : ServiceConnection {

            /** Publishes the privileged Binder on the Android callback thread. */
            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                synchronized(ready) {
                    if (ready.isDone) return
                    if (Shizuku.getBinder() !== server) {
                        ready.completeExceptionally(IllegalStateException("Shizuku backend changed while binding"))
                        return
                    }
                    boundBinder = binder
                    service = RemoteService(server, binder)
                    ready.complete(binder)
                }
            }
            /** Invalidates the connection without replacing any live terminal session. */
            override fun onServiceDisconnected(name: ComponentName) {
                if (service?.binder === boundBinder) service = null
            }
        }
        mainHandler.post {
            try {
                check(Shizuku.getBinder() === server) { "Shizuku backend changed before binding" }
                Shizuku.bindUserService(args, connection)
            }
            catch (error: Exception) { ready.completeExceptionally(error) }
        }
        try {
            return ready.get(10, TimeUnit.SECONDS)
        } catch (error: Exception) {
            synchronized(ready) {
                ready.cancel(false)
                if (service?.binder === boundBinder) service = null
            }
            mainHandler.post {
                try {
                    if (Shizuku.getBinder() === server) Shizuku.unbindUserService(args, connection, false)
                } catch (cleanupError: Exception) {
                    Log.w("OperitTerminal", "Failed to unbind terminal service after binding failed", cleanupError)
                }
            }
            if (error is TimeoutException) throw IllegalStateException(
                "Shizuku UserService did not return its Binder within 10 seconds; UI server deployment has not started. " +
                    "Check ShizukuServiceStarter and UserServiceManager logs for the service startup or manager Provider failure.", error)
            throw error
        }
    }

    /** Transfers ordinary pipes while keeping the PTY and child owned by Shizuku. */
    private fun remoteOperation(request: JSONObject): JSONObject {
        val operation = request.getString("operation")
        val starting = operation == "start" || operation == "exec"
        if (starting) check(AndroidPrivilegeAuthorization.isShizukuAuthorized()) { "Shizuku authorization is not granted" }
        val handle = if (starting) nextSession.getAndIncrement() else request.getInt("pid")
        check(handle > 0) { "Shizuku terminal handle exhausted" }
        val session = if (starting) null else checkNotNull(sessions[handle]) { "Shizuku terminal session does not exist" }
        val binder = session?.binder ?: bindService()
        // A restarted Shizuku service must never receive an old session's recycled PID.
        session?.let { request.put("pid", it.pid) }
        val data = Parcel.obtain()
        val reply = Parcel.obtain()
        try {
            data.writeInterfaceToken(AndroidTerminalUserService.DESCRIPTOR)
            data.writeString(request.toString())
            data.writeStrongBinder(owner)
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
                            response.put("readFd", first.detachFd())
                            response.put("writeFd", second.detachFd())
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

    /** Runs noninteractive commands directly on Shizuku without binding a UserService. */
    fun executePiped(command: String, timeoutMillis: Long): AndroidPrivilegedCommandResult {
        val deadline = AndroidCommandDeadline(timeoutMillis)
        check(AndroidPrivilegeAuthorization.isShizukuAuthorized()) { "Shizuku authorization is not granted" }
        val environment = (System.getenv() + mapOf("HOME" to "/sdcard", "TMPDIR" to "/data/local/tmp")).toMutableMap()
        val arguments = when (val uid = Shizuku.getUid()) {
            2000 -> arrayOf("/system/bin/sh", "-c", command)
            0 -> {
                val info = context.applicationInfo
                environment["CLASSPATH"] = info.sourceDir
                environment["LD_LIBRARY_PATH"] = info.nativeLibraryDir
                arrayOf(if (android.os.Process.is64Bit()) "/system/bin/app_process64" else "/system/bin/app_process32",
                    "/", "app.operit.AndroidShellCommand", "${info.nativeLibraryDir}/liboperit_flutter_bridge.so", command)
            }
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

/** Drops a Root-backed Shizuku command to the same shell identity as interactive terminals. */
internal object AndroidShellCommand {
    /** Executes the system shell only after the existing native identity boundary succeeds. */
    @JvmStatic fun main(arguments: Array<String>) {
        require(arguments.size == 2) { "Expected native library and shell command" }
        check(android.os.Process.myUid() == 0) { "Shell identity transition requires a Root parent" }
        System.load(arguments[0])
        execAsShell(arrayOf("/system/bin/sh", "-c", arguments[1]))
        error("Shell command exec unexpectedly returned")
    }

    /** Reuses the Host's UID, GID and supplementary-group transition before exec. */
    @JvmStatic private external fun execAsShell(arguments: Array<String>)
}
