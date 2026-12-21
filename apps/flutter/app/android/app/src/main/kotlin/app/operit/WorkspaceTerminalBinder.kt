package app.operit

import android.content.Context
import android.os.Binder
import android.os.IBinder
import android.os.Parcel
import android.os.ParcelFileDescriptor
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import org.json.JSONObject
import java.io.File
import java.io.FileNotFoundException

/** The app owns the directory capability. Only the Shizuku process owns the PRoot socket. */
internal class WorkspaceTerminalBinder(
    private val files: AndroidDocumentFileSystem,
    directory: File,
) : Binder() {
    constructor(context: Context, path: String) : this(AndroidDocumentFileSystem(context), File(path))

    // The shell starts in cwd, but relative and absolute paths share the same mount.
    private val root: File
    val mountPath: String

    init {
        val cwd = directory.canonicalFile
        require(cwd.isDirectory) { "Terminal working directory does not exist" }
        val workspace = File(checkNotNull(Os.getenv("OPERIT_ANDROID_WORKSPACE_ROOT"))).canonicalFile
        val runtime = File(checkNotNull(Os.getenv("OPERIT_ANDROID_RUNTIME_ROOT"))).canonicalFile
        val outputs = File(runtime, "data/chat_outputs")
        root = when {
            cwd.startsWith(workspace) -> workspace
            cwd != outputs && cwd.startsWith(outputs) ->
                File(outputs, cwd.relativeTo(outputs).path.substringBefore(File.separatorChar))
            else -> throw IllegalArgumentException("Terminal directory is outside the workspace and conversation outputs")
        }
        // PRoot compares guest path components before Android can resolve aliases.
        // Preserve the spelling passed to the shell, but grant only the verified real root.
        val guest = directory.absoluteFile.normalize()
        val relative = cwd.relativeTo(root)
        var guestRoot = guest
        for (part in relative.path.split(File.separatorChar)) {
            if (part.isNotEmpty()) guestRoot = requireNotNull(guestRoot.parentFile)
        }
        require(guestRoot.canonicalFile == root && guestRoot.resolve(relative).normalize() == guest) {
            "Terminal working directory does not match its mount"
        }
        mountPath = guestRoot.path
    }

    /** Revalidate the relative path in the owning process before each filesystem operation. */
    private fun resolve(relative: String): String {
        var file = root
        if (relative.isNotEmpty()) for (part in relative.split('/')) {
            require(part.isNotEmpty() && part != "." && part != ".." && '\u0000' !in part)
            file = File(file, part)
            try {
                if (OsConstants.S_ISLNK(Os.lstat(file.path).st_mode))
                    throw SecurityException("Workspace links cannot be traversed")
            } catch (error: ErrnoException) {
                if (error.errno != OsConstants.ENOENT) throw error
            }
        }
        if (file.canonicalFile != file) throw SecurityException("Workspace path changed")
        return file.path
    }

    /** Return metadata and the opened file descriptor, never a copy of the file. */
    override fun onTransact(code: Int, data: Parcel, reply: Parcel?, flags: Int): Boolean {
        if (code != IBinder.FIRST_CALL_TRANSACTION) return super.onTransact(code, data, reply, flags)
        checkNotNull(reply)
        data.enforceInterface(DESCRIPTOR)
        val opcode = data.readInt()
        val mode = data.readInt()
        val path = checkNotNull(data.readString())
        val target = checkNotNull(data.readString())
        try {
            if ((opcode in 4..6 && path.isEmpty()) || (opcode == 6 && target.isEmpty()))
                throw SecurityException("Cannot mutate the workspace root")
            val result = files.terminalOperation(opcode, mode, resolve(path), if (opcode == 6) resolve(target) else "")
            result.descriptor.use {
                reply.writeInt(0)
                reply.writeByteArray(result.bytes)
                reply.writeTypedObject(it, 0)
            }
        } catch (error: Exception) {
            reply.writeInt(when (error) {
                is ErrnoException -> error.errno
                is FileNotFoundException -> OsConstants.ENOENT
                is SecurityException -> OsConstants.EACCES
                is IllegalArgumentException -> OsConstants.EINVAL
                else -> OsConstants.EIO
            })
        }
        return true
    }

    companion object {
        private const val DESCRIPTOR = "app.operit.WorkspaceTerminalBinder"

        /** Accept PRoot connections under its own UID and forward only this session's operations. */
        fun listen(owner: IBinder, mount: JSONObject): DocumentTerminalBridge =
            DocumentTerminalBridge({ opcode, flags, path, target ->
                val data = Parcel.obtain()
                val reply = Parcel.obtain()
                try {
                    data.writeInterfaceToken(DESCRIPTOR)
                    data.writeInt(opcode)
                    data.writeInt(flags)
                    data.writeString(path)
                    data.writeString(target)
                    check(owner.transact(IBinder.FIRST_CALL_TRANSACTION, data, reply, 0))
                    val errno = reply.readInt()
                    if (errno != 0) throw ErrnoException("workspace", errno)
                    DocumentTerminalBridge.Reply(checkNotNull(reply.createByteArray()),
                        reply.readTypedObject(ParcelFileDescriptor.CREATOR))
                } finally {
                    reply.recycle()
                    data.recycle()
                }
            }, workspace = mount.getString("mountPath"), endpointName = mount.getString("endpoint"))
    }
}
