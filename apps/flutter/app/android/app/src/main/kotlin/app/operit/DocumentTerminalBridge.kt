package app.operit

import android.net.LocalServerSocket
import android.net.LocalSocket
import android.os.ParcelFileDescriptor
import android.system.ErrnoException
import android.system.OsConstants
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.FileNotFoundException
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import org.json.JSONObject

/** Serves live SAF capabilities to PRoot; file bytes and provider paths are never mirrored. */
internal class DocumentTerminalBridge(
    private val operation: (Int, Int, String, String) -> Reply,
    private val peerRoot: String? = null,
    private val workspace: String? = null,
    endpointName: String? = null,
) : java.io.Closeable {
    data class Reply(val bytes: ByteArray = byteArrayOf(), val descriptor: ParcelFileDescriptor? = null)
    val endpoint = endpointName ?: if (peerRoot == null) "operit-documents-${UUID.randomUUID()}" else "operit-peer-${peerRoot.substringAfterLast('/')}"
    private val mounts = ConcurrentHashMap<String, String>()
    private val registry = TerminalDocumentRoots(mounts)
    private val peerUids = ConcurrentHashMap.newKeySet<Int>()
    private val server = LocalServerSocket(endpoint)
    @Volatile private var closed = false

    init {
        if (workspace != null) mounts[workspace] = workspace
        if (peerRoot != null) mounts[peerRoot] = "operit-resource:" + JSONObject()
            .put("backend", "android_documents").put("root", peerRoot).put("path", "")
        Thread({
            while (!closed) {
                val socket = try { server.accept() } catch (error: java.io.IOException) {
                    if (!closed) android.util.Log.e("DocumentTerminalBridge", "Document bridge stopped", error)
                    break
                }
                socket.use { serve(it) }
            }
        }, "operit-document-files").apply { isDaemon = true; start() }
    }

    /** Describes whether this terminal needs interception for its registered resource mounts. */
    fun configuration(): JSONObject = JSONObject().put("endpoint", endpoint).put("hasMounts", mounts.isNotEmpty())

    /** Authorizes the explicitly launched external terminal's Android UID. */
    fun authorizePeer(uid: Int) { require(uid >= 10000); peerUids.add(uid) }

    /** Publish the interception endpoint only for terminals using the socket protocol. */
    fun mount(path: String, mountPoint: String): String {
        val point = registry.mount(path, mountPoint)
        android.system.Os.setenv("OPERIT_ANDROID_DOCUMENT_BRIDGE", endpoint, true)
        return point
    }

    /** Resolve a previously registered VFS address for host-owned consumers. */
    fun treeFor(path: String) = registry.treeFor(path)

    /** Resolves only registered tree-relative names and revalidates grants in the owning filesystem. */
    private fun resource(path: String): String {
        val root = registry.treeFor(path)?.first
            ?: throw FileNotFoundException("Unknown terminal document mount")
        val relative = path.removePrefix(root).trimStart('/')
        require(relative.split('/').none { it == "." || it == ".." || it.contains('\\') }) { "Invalid document path" }
        if (workspace != null) return relative
        return "operit-resource:" + JSONObject(mounts.getValue(root).removePrefix("operit-resource:")).put("path", relative)
    }

    /** Handles one bounded binary request and transfers opened descriptors with SCM_RIGHTS. */
    private fun serve(socket: LocalSocket) {
        var opcode = -1
        try {
            socket.soTimeout = 30000
            val uid = socket.peerCredentials.uid
            if (uid != android.os.Process.myUid() && uid != 0 && uid != 2000 && !peerUids.contains(uid))
                throw SecurityException("Document bridge peer is not authorized")
            val input = DataInputStream(socket.inputStream)
            require(input.readInt() == 0x4f444653) { "Invalid document bridge protocol" }
            opcode = input.readInt()
            val flags = input.readInt()
            val pathSize = input.readInt()
            val targetSize = input.readInt()
            require(pathSize in 0..16384 && targetSize in 0..16384) { "Document path is too long" }
            val path = ByteArray(pathSize).also { input.readFully(it) }.toString(Charsets.UTF_8)
            val target = ByteArray(targetSize).also { input.readFully(it) }.toString(Charsets.UTF_8)
            val reply = if (opcode == 0) Reply(mounts.keys.sorted().joinToString("\u0000", postfix = "\u0000").toByteArray())
                else operation(opcode, flags, resource(path), if (target.isEmpty()) "" else resource(target))
            reply.descriptor.use { descriptor ->
                if (descriptor != null) socket.setFileDescriptorsForSend(arrayOf(descriptor.fileDescriptor))
                socket.outputStream.write(packet(0, reply.bytes))
            }
        } catch (error: Exception) {
            val errno = when (error) {
                is ErrnoException -> error.errno
                is SecurityException -> OsConstants.EACCES
                is FileNotFoundException -> OsConstants.ENOENT
                is UnsupportedOperationException -> OsConstants.EOPNOTSUPP
                is IllegalArgumentException -> OsConstants.EINVAL
                else -> OsConstants.EIO
            }
            try { socket.outputStream.write(packet(-errno, if (opcode == 2) ByteArray(32) else byteArrayOf())) }
            catch (_: java.io.IOException) { /* The requesting process may already have exited. */ }
        }
    }

    /** Frames metadata without carrying file contents or provider identifiers to the tracee. */
    private fun packet(status: Int, bytes: ByteArray): ByteArray = ByteArrayOutputStream().also { output ->
        DataOutputStream(output).apply { writeInt(status); writeInt(bytes.size); write(bytes) }
    }.toByteArray()

    /** Stops accepting operations when its owning runtime is destroyed. */
    override fun close() {
        closed = true
        server.close()
        if (android.system.Os.getenv("OPERIT_ANDROID_DOCUMENT_BRIDGE") == endpoint)
            android.system.Os.unsetenv("OPERIT_ANDROID_DOCUMENT_BRIDGE")
    }
}

/** Maps VFS aliases to granted document trees without starting a socket or publishing process state. */
internal class TerminalDocumentRoots(private val mounts: ConcurrentHashMap<String, String> = ConcurrentHashMap()) {
    /** Registers the entire authorized tree at its existing VFS mount point. */
    fun mount(path: String, mountPoint: String): String {
        val resource = JSONObject(path.removePrefix("operit-resource:"))
        require(resource.getString("backend") == "android_documents") { "Unsupported document backend" }
        val relative = resource.getString("path")
        require(mountPoint.startsWith('/') && !mountPoint.contains('\u0000')) { "Invalid terminal mount point" }
        val root = if (relative.isEmpty()) mountPoint.trimEnd('/') else {
            require(mountPoint.endsWith("/$relative")) { "Terminal mount does not match its resource" }
            mountPoint.dropLast(relative.length + 1)
        }
        require(root.isNotEmpty()) { "Cannot replace the terminal root with a document tree" }
        resource.put("path", "")
        val locator = "operit-resource:$resource"
        val previous = mounts.putIfAbsent(root, locator)
        require(previous == null || previous == locator) { "Terminal mount point already belongs to another resource" }
        val alias = when {
            root.startsWith("/virtual/") -> "/mnt/" + root.removePrefix("/virtual/")
            root.startsWith("/mnt/") -> "/virtual/" + root.removePrefix("/mnt/")
            else -> root
        }
        val previousAlias = mounts.putIfAbsent(alias, locator)
        require(previousAlias == null || previousAlias == locator) { "Terminal mount alias already belongs to another resource" }
        return mountPoint
    }

    /** Selects only the registered tree containing the requested guest directory. */
    fun treeFor(path: String): Pair<String, String>? = mounts.keys
        .filter { path == it || path.startsWith("$it/") }.maxByOrNull { it.length }
        ?.let { it to mounts.getValue(it) }
}
