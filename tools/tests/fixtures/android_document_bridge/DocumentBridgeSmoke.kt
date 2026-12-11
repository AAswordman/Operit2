package app.operit

import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.ParcelFileDescriptor
import android.system.Os
import android.system.OsConstants
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.FileDescriptor
import java.nio.ByteBuffer
import java.util.UUID
import org.json.JSONObject

/** Supplies opaque IDs and actual Android descriptors without publishing a native directory mapping. */
private class SmokeDocuments(private val backing: File) : DocumentTreeAccess {
    data class Item(val name: String, val directory: Boolean, val parent: String?, val file: File)
    val tree = "content://opaque.test/tree/capability"
    val items = linkedMapOf("opaque:root" to Item("Root", true, null, backing))
    var readable = true
    var writable = true
    /** Keeps grant revocation observable on every operation. */
    override fun hasReadGrant(tree: String) = tree == this.tree && readable
    /** Preserves read-only grants independently of provider metadata. */
    override fun hasWriteGrant(tree: String) = tree == this.tree && writable
    /** Returns an ID that cannot be decoded as a filesystem path. */
    override fun rootId(tree: String) = "opaque:root"
    /** Describes real provider-owned bytes through an opaque record. */
    override fun describe(tree: String, documentId: String): DocumentMetadata {
        val item = items.getValue(documentId)
        return DocumentMetadata(documentId, item.name, item.directory, item.file.length(), "123000", true)
    }
    /** Enumerates only direct children of the selected record. */
    override fun children(tree: String, parentId: String) = items.filterValues { it.parent == parentId }.keys.map { describe(tree, it) }
    /** Allocates unrelated backing names so guest paths cannot accidentally access them natively. */
    override fun create(tree: String, parentId: String, name: String, directory: Boolean): String {
        val id = UUID.randomUUID().toString()
        val file = File(backing, id)
        check(if (directory) file.mkdir() else file.createNewFile())
        items[id] = Item(name, directory, parentId, file)
        return id
    }
    /** Deletes only the selected provider record. */
    override fun delete(tree: String, documentId: String) = items.remove(documentId)!!.file.delete()
    /** Renames the provider record while retaining its ID and bytes. */
    override fun rename(tree: String, documentId: String, name: String): String {
        items[documentId] = items.getValue(documentId).copy(name = name)
        return documentId
    }
    /** Opens a fresh provider-owned descriptor for each terminal request. */
    override fun descriptor(tree: String, documentId: String, mode: String): ParcelFileDescriptor =
        ParcelFileDescriptor.open(items.getValue(documentId).file, ParcelFileDescriptor.parseMode(mode))
    /** Lets file tools read the same original bytes after terminal mutations. */
    override fun input(tree: String, documentId: String) = FileInputStream(items.getValue(documentId).file)
    /** Lets file tools write the same original bytes before terminal reads. */
    override fun output(tree: String, documentId: String, append: Boolean) = FileOutputStream(items.getValue(documentId).file, append)
}

/** Runs the real Android socket and filesystem implementation without installing or replacing the app. */
object DocumentBridgeSmoke {
    data class Response(val status: Int, val bytes: ByteArray, val descriptors: List<FileDescriptor>)

    /** Collects ancillary descriptors immediately after each socket read. */
    private fun receive(socket: LocalSocket, size: Int, descriptors: MutableList<FileDescriptor>): ByteArray {
        val bytes = ByteArray(size)
        var offset = 0
        while (offset < size) {
            val count = socket.inputStream.read(bytes, offset, size - offset)
            check(count > 0)
            socket.ancillaryFileDescriptors?.let { descriptors.addAll(it) }
            offset += count
        }
        return bytes
    }

    /** Sends the production binary protocol, including the direct tracee open operation. */
    private fun call(endpoint: String, operation: Int, path: String, flags: Int = 0, target: String = ""): Response {
        val a = path.toByteArray(); val b = target.toByteArray()
        val request = ByteArrayOutputStream().also { buffer ->
            DataOutputStream(buffer).apply {
                writeInt(0x4f444653); writeInt(operation); writeInt(flags); writeInt(a.size); writeInt(b.size); write(a); write(b)
            }
        }.toByteArray()
        return LocalSocket().use { socket ->
            socket.connect(LocalSocketAddress(endpoint, LocalSocketAddress.Namespace.ABSTRACT))
            socket.outputStream.write(request)
            val descriptors = mutableListOf<FileDescriptor>()
            val header = ByteBuffer.wrap(receive(socket, 8, descriptors))
            Response(header.int, receive(socket, header.int, descriptors), descriptors)
        }
    }

    /** Verifies live reads, writes, aliases, read-only grants, revocation, and descriptor cleanup. */
    @JvmStatic fun main(arguments: Array<String>) {
        val temporary = File("/data/local/tmp/operit-document-smoke-${UUID.randomUUID()}").apply { check(mkdir()) }
        val documents = SmokeDocuments(temporary)
        val filesystem = AndroidDocumentFileSystem(documents)
        val mount = "/virtual/android/documents/test"
        val resource = "operit-resource:" + JSONObject().put("backend", "android_documents").put("root", documents.tree).put("path", "")
        try {
            val registered = JSONObject(filesystem.execute(JSONObject().put("operation", "mountTerminalDirectory")
                .put("path", resource).put("mountPoint", mount).toString()))
            check(registered.getBoolean("ok")) { registered.toString() }
            val configuration = JSONObject(filesystem.execute("{\"operation\":\"terminalBridge\"}")).getJSONObject("value")
            check(configuration.getBoolean("hasMounts"))
            val endpoint = configuration.getString("endpoint")
            if (arguments.isNotEmpty()) {
                val process = ProcessBuilder(arguments[0], "--operit-document-fs=$endpoint", "-r", "/", "-w", mount,
                    "--kill-on-exit", "/system/bin/sh", "-c",
                    "[ \"\u0024PWD\" = '$mount' ] && mkdir 'shell 目录' && printf 'from shell' > 'shell 目录/live.txt' && " +
                    "cat 'shell 目录/live.txt' && ls 'shell 目录' && mv 'shell 目录/live.txt' 'shell 目录/renamed.txt' && " +
                    "rm 'shell 目录/renamed.txt' && rmdir 'shell 目录' && printf '\\nANDROID_PROOT_DOCUMENT_PASSED\\n'")
                    .redirectErrorStream(true).apply {
                        environment()["PROOT_LOADER"] = arguments[1]
                        environment()["PROOT_TMP_DIR"] = temporary.path
                    }.start()
                val text = process.inputStream.bufferedReader().readText()
                check(process.waitFor() == 0 && text.contains("ANDROID_PROOT_DOCUMENT_PASSED")) { text }
                print(text)
            }
            check(call(endpoint, 1, mount).status == 0)
            check(call(endpoint, 4, "$mount/项目 with spaces").status == 0)
            val opened = call(endpoint, 2, "$mount/项目 with spaces/data.bin", 2 or 4 or 8)
            check(opened.status == 0 && opened.descriptors.size == 1) { "Open response: ${opened.status}" }
            val fd = opened.descriptors.single()
            val original = "live original bytes".toByteArray()
            Os.write(fd, original, 0, original.size)
            Os.close(fd)
            val stored = documents.items.values.single { it.name == "data.bin" }.file
            check(stored.readBytes().contentEquals(original))
            val read = call(endpoint, 2, "/mnt/android/documents/test/项目 with spaces/data.bin")
            check(read.status == 0 && read.descriptors.size == 1)
            check(FileInputStream(read.descriptors.single()).use { it.readBytes() }.contentEquals(original))
            check(call(endpoint, 6, "$mount/项目 with spaces/data.bin", target = "$mount/项目 with spaces/renamed.bin").status == 0)
            documents.writable = false
            check(call(endpoint, 2, "$mount/项目 with spaces/renamed.bin", 1).status == -OsConstants.EACCES)
            documents.readable = false
            check(call(endpoint, 1, "$mount/项目 with spaces").status == -OsConstants.EACCES)
            documents.readable = true; documents.writable = true
            check(call(endpoint, 5, "$mount/项目 with spaces/renamed.bin").status == 0)
            check(call(endpoint, 5, "$mount/项目 with spaces", 1).status == 0)
            check(call(endpoint, 999, mount).status == -OsConstants.EOPNOTSUPP)
            check(call(endpoint, 1, "$mount/../escape").status == -OsConstants.EINVAL)
            println("ANDROID_DOCUMENT_BRIDGE_PASSED")
        } finally { filesystem.close(); temporary.deleteRecursively() }
    }
}
