package app.operit

import android.os.Binder
import android.os.IBinder
import android.os.Looper
import android.os.MessageQueue.OnFileDescriptorEventListener
import android.os.Parcel
import android.os.ParcelFileDescriptor
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import android.util.Log
import app.operit.embeddedshizuku.DirectProcessBinder
import org.json.JSONObject
import java.io.Closeable
import java.io.IOException

/** Owns real PTYs in a directly launched process without the Shizuku manager lifecycle. */
internal class AndroidTerminalProcess(private val ownerUid: Int) : Binder() {
    companion object {
        const val DESCRIPTOR = "app.operit.AndroidTerminalProcess"

        /** Loads only the native Host, publishes to the owning app and runs the Binder endpoint. */
        @JvmStatic fun main(arguments: Array<String>) {
            require(arguments.size == 4) { "Expected owner UID, package, nonce and native library" }
            val uid = android.os.Process.myUid()
            check(uid == 0 || uid == 2000) { "Terminal process requires a privileged identity" }
            System.load(arguments[3])
            Looper.prepareMainLooper()
            val process = AndroidTerminalProcess(arguments[0].toInt())
            Runtime.getRuntime().addShutdownHook(Thread({ synchronized(process) { process.closeAll() } }, "terminal-cleanup"))
            var exitCode = 0
            try {
                val owner = DirectProcessBinder.publish(arguments[1], arguments[0].toInt(), arguments[2], process)
                synchronized(process) {
                    owner.linkToDeath({ process.shutdown() }, 0)
                    process.owner = owner
                }
                Looper.loop()
            } catch (error: Throwable) {
                error.printStackTrace(System.err)
                exitCode = 1
            } finally {
                synchronized(process) { process.closeAll() }
                kotlin.system.exitProcess(exitCode)
            }
        }
    }

    private var owner: IBinder? = null
    private val sessions = mutableMapOf<Int, Session>()
    private var nextSession = 1
    private var stopping = false
    private val closing = mutableSetOf<ParcelFileDescriptor>()
    private data class Session(
        val pid: Int,
        val descriptor: ParcelFileDescriptor?,
        val exitSocket: ParcelFileDescriptor?,
        val streams: List<Closeable>,
        var exitCode: Int? = null,
        var workspace: DocumentTerminalBridge? = null,
    )

    /** Dispatches only the owning app's requests for this exact process. */
    @Synchronized
    override fun onTransact(code: Int, data: Parcel, reply: Parcel?, flags: Int): Boolean {
        if (code != 1 && code != 2) return super.onTransact(code, data, reply, flags)
        check(getCallingUid() == ownerUid) { "Invalid terminal service caller" }
        data.enforceInterface(DESCRIPTOR)
        if (code == 2) {
            shutdown()
            return true
        }
        val response: JSONObject
        var descriptors: List<ParcelFileDescriptor> = emptyList()
        var startedPid: Int? = null
        try {
            check(!stopping) { "Terminal process is stopping" }
            val request = JSONObject(checkNotNull(data.readString()))
            val token = checkNotNull(data.readStrongBinder())
            if (owner == null) {
                token.linkToDeath({ shutdown() }, 0)
                owner = token
            }
            check(owner == token) { "Terminal owner changed" }
            val operation = request.getString("operation")
            response = when (operation) {
                "start", "exec" -> {
                    val bridge = request.optJSONObject("workspace")?.let {
                        WorkspaceTerminalBinder.listen(checkNotNull(data.readStrongBinder()), it)
                    }
                    val (result, pipes) = try {
                        if (operation == "start") startSession(request) else startExecSession(request)
                    } catch (error: Throwable) {
                        bridge?.close()
                        throw error
                    }
                    sessions.getValue(result.getInt("pid")).workspace = bridge
                    descriptors = pipes
                    startedPid = result.getInt("pid")
                    result
                }
                "poll", "resize", "close" -> {
                    val pid = request.getInt("pid")
                    val session = checkNotNull(sessions[pid]) { "Shizuku PTY does not exist: $pid" }
                    when (operation) {
                        "poll" -> {
                            check(session.exitSocket == null) { "PTY exits use the status descriptor" }
                            if (session.exitCode == null) {
                                val result = nativeOperation(request.put("pid", session.pid))
                                if (!result.isNull("exitCode")) {
                                    session.exitCode = result.getInt("exitCode")
                                    session.workspace?.close()
                                    session.workspace = null
                                }
                            }
                            JSONObject().put("exitCode", session.exitCode ?: JSONObject.NULL)
                        }
                        "resize" -> nativeOperation(
                            request.put("fd", checkNotNull(session.descriptor) { "Shizuku exec session has no PTY" }.fd),
                        )
                        else -> { sessions.remove(pid); closeSession(session); JSONObject() }
                    }
                }
                else -> throw IllegalArgumentException("Unsupported terminal operation: $operation")
            }
        } catch (error: Exception) {
            reply?.writeNoException()
            reply?.writeString(JSONObject().put("error", error.message ?: error.javaClass.simpleName).toString())
            return true
        }
        try {
            checkNotNull(reply).writeNoException()
            reply.writeString(response.toString())
            descriptors.forEach { reply.writeTypedObject(it, 0) }
        } catch (error: Exception) {
            startedPid?.let { pid -> sessions.remove(pid)?.let { closeSession(it) } }
            throw error
        } finally {
            descriptors.forEach { it.close() }
        }
        return true
    }

    /** Keeps shell-owned devpts private and relays two ordinary pipe FDs across Binder. */
    private fun startSession(request: JSONObject): Pair<JSONObject, List<ParcelFileDescriptor>> {
        val result = nativeOperation(request)
        val pid = result.getInt("pid")
        val master = ParcelFileDescriptor.adoptFd(result.getInt("fd"))
        val exit = ParcelFileDescriptor.adoptFd(result.getInt("exitFd"))
        val resources = mutableListOf<Closeable>(master, exit)
        try {
            val exitReader = ParcelFileDescriptor.dup(exit.fileDescriptor)
            resources.add(exitReader)
            val input = ParcelFileDescriptor.createPipe()
            resources.addAll(input)
            val output = ParcelFileDescriptor.createPipe()
            resources.addAll(output)
            val ptyReader = ParcelFileDescriptor.AutoCloseInputStream(ParcelFileDescriptor.dup(master.fileDescriptor))
            resources.add(ptyReader)
            val ptyWriter = ParcelFileDescriptor.AutoCloseOutputStream(ParcelFileDescriptor.dup(master.fileDescriptor))
            resources.add(ptyWriter)
            val pipeReader = ParcelFileDescriptor.AutoCloseInputStream(input[0])
            val pipeWriter = ParcelFileDescriptor.AutoCloseOutputStream(output[1])
            val session = Session(pid, master, exit, listOf(ptyReader, ptyWriter, pipeReader, pipeWriter))
            HostTaskScheduler.executeServices(arrayOf(
                Runnable { relay(pipeReader, ptyWriter) },
                Runnable { relay(ptyReader, pipeWriter) },
            ))
            val handle = nextSession++
            sessions[handle] = session
            result.put("pid", handle)
            result.remove("fd")
            result.remove("exitFd")
            return result to listOf(output[0], input[1], exitReader)
        } catch (error: Exception) {
            resources.forEach { runCatching { it.close() } }
            throw error
        }
    }

    /** Hands the app two ordinary pipes; the child keeps its own stdin (/dev/null). */
    private fun startExecSession(request: JSONObject): Pair<JSONObject, List<ParcelFileDescriptor>> {
        val result = nativeOperation(request)
        val pid = result.getInt("pid")
        val stdout = ParcelFileDescriptor.adoptFd(result.getInt("stdoutFd"))
        val stderr = try {
            ParcelFileDescriptor.adoptFd(result.getInt("stderrFd"))
        } catch (error: Exception) {
            runCatching { stdout.close() }
            runCatching { nativeOperation(JSONObject().put("operation", "close").put("pid", pid)) }
            throw error
        }
        val handle = nextSession++
        sessions[handle] = Session(pid, null, null, emptyList())
        result.put("pid", handle)
        result.remove("stdoutFd")
        result.remove("stderrFd")
        return result to listOf(stdout, stderr)
    }

    /** Ends a relay on pipe EOF or the PTY's normal EIO after its slave exits. */
    private fun relay(input: java.io.InputStream, output: java.io.OutputStream) {
        try { input.use { source -> output.use { destination -> source.copyTo(destination) } } }
        catch (_: IOException) { /* PTY hangup and session closure terminate the relay. */ }
    }

    /** Propagates native process failures rather than fabricating an app-shell session. */
    private fun nativeOperation(request: JSONObject): JSONObject {
        val result = JSONObject(OperitRuntimeNative.privilegedPtyOperation(request.toString()))
        check(!result.has("error")) { result.optString("error") }
        return result
    }

    /** Requests PTY teardown through the status socket owned by the native child supervisor. */
    private fun closeSession(session: Session) {
        try {
            val exit = session.exitSocket
            if (exit != null) {
                closePty(exit)
            } else if (session.exitCode == null) {
                nativeOperation(JSONObject().put("operation", "close").put("pid", session.pid))
            }
        } finally {
            (session.streams + listOfNotNull(session.descriptor, session.workspace))
                .forEach { runCatching { it.close() } }
        }
    }

    /** Keeps the service alive until the native supervisor has signalled the child tree. */
    private fun closePty(exit: ParcelFileDescriptor) {
        try {
            Os.shutdown(exit.fileDescriptor, OsConstants.SHUT_WR)
        } catch (error: ErrnoException) {
            exit.close()
            if (error.errno != OsConstants.ENOTCONN) throw error
            return
        }
        val queue = Looper.getMainLooper().queue
        closing.add(exit)
        queue.addOnFileDescriptorEventListener(exit.fileDescriptor, OnFileDescriptorEventListener.EVENT_ERROR) { fd, _ ->
            val finished = synchronized(this) {
                // Unregister before closing so the loop cannot observe a reused descriptor.
                queue.removeOnFileDescriptorEventListener(fd)
                closing.remove(exit)
                runCatching { exit.close() }
                stopping && closing.isEmpty()
            }
            if (finished) kotlin.system.exitProcess(0)
            0
        }
    }

    /** Stops accepting work and exits after the remaining native close notifications. */
    private fun shutdown() {
        android.os.Handler(Looper.getMainLooper()).post {
            val finished = synchronized(this) {
                stopping = true
                closeAll()
                closing.isEmpty()
            }
            if (finished) kotlin.system.exitProcess(0)
        }
    }

    /** Reclaims all children and descriptors when the app dies or closes the direct process. */
    private fun closeAll() {
        sessions.forEach { (pid, session) ->
            runCatching { closeSession(session) }
                .onFailure { Log.w("OperitTerminal", "Failed to close Shizuku PTY $pid", it) }
        }
        sessions.clear()
        owner = null
    }
}
