package app.operit

import android.net.LocalServerSocket
import android.os.ParcelFileDescriptor
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants.*
import android.system.StructPollfd
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.DataInputStream
import java.io.File
import java.io.FileDescriptor
import java.io.FileNotFoundException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.UUID
import kotlin.concurrent.thread

private typealias Operation = (Int, Int, String, String) -> DocumentTerminalBridge.Reply

/** One app-owned worker per private FUSE superblock. No guest syscall tracing. */
internal class ChrootFuse private constructor(private val device: FileDescriptor, private val operation: Operation) {
    companion object {
        /** Captures only the requested workspace capabilities, never the global document list. */
        fun plan(request: JSONObject, files: Operation, tree: (String) -> Pair<String, String>?): JSONObject {
            val roots = linkedMapOf<String, String>()
            val home = request.getString("home")
            val reserved = listOf(home, "/dev", "/proc", "/sys", "/system", "/apex", "/linkerconfig", "/data/adb", "/data/local/tmp", "/run/operit")
            /** Forbid targets inside existing system mounts or above them. */
            fun add(target: String, source: String) {
                require(target.startsWith('/') && target.drop(1).split('/').none { it in listOf("", ".", "..") })
                require(reserved.none { it == target || it.startsWith("$target/") || target.startsWith("$it/") }) { "Reserved chroot mount: $target" }
                require(roots[target] == null || roots[target] == source) { "Conflicting chroot mount: $target" }
                roots[target] = source
            }
            val mounts = request.getJSONArray("mounts")
            for (i in 0 until mounts.length()) {
                val mount = mounts.getJSONObject(i)
                add(mount.getString("target"), mount.getString("source"))
            }
            val configured = roots.toMap()
            val directories = request.getJSONArray("workspaces")
            val cwd = request.getString("directory")
            val workspace = checkNotNull(Os.getenv("OPERIT_ANDROID_WORKSPACE_ROOT"))
            val runtime = checkNotNull(Os.getenv("OPERIT_ANDROID_RUNTIME_ROOT"))
            val internal = checkNotNull(Os.getenv("OPERIT_ANDROID_INTERNAL_ROOT"))
            for (i in -1 until directories.length()) {
                val path = if (i < 0) cwd else directories.getString(i)
                if (path == home || path.startsWith("$home/")) continue
                if (configured.any { (target, source) -> path == target || path.startsWith("$target/") || path == source || path.startsWith("$source/") }) continue
                val document = tree(path)
                if (document != null) add(document.first, document.second)
                else if (i >= 0 || path == workspace || listOf(workspace, runtime, internal).any { path.startsWith("$it/") }) add(path, path)
            }
            val selected = linkedMapOf<String, Operation>()
            for ((target, source) in roots.entries.sortedBy { it.key.length }) {
                val parent = selected.keys.firstOrNull { target.startsWith("$it/") }
                if (parent != null) {
                    require(roots[parent] == parent && source == target) { "Overlapping chroot mounts: $target" }
                    continue
                }
                val resolve = resolver(source)
                files(1, 0, resolve(""), "").also { require(metadata(it.bytes).directory) { "Not a directory: $target" } }
                selected[target] = { op, flags, path, to -> files(op, flags, resolve(path), if (to.isEmpty()) "" else resolve(to)) }
            }
            val plan = JSONObject().put("targets", JSONArray(selected.keys.toList()))
            if (selected.isEmpty()) return plan
            val endpoint = "operit-fuse-${UUID.randomUUID()}"
            val server = LocalServerSocket(endpoint)
            thread(isDaemon = true, name = "chroot-fuse-setup") {
                try {
                    for (operation in selected.values) {
                        val poll = StructPollfd().apply { fd = server.fileDescriptor; events = POLLIN.toShort() }
                        check(Os.poll(arrayOf(poll), 60000) > 0) { "Chroot setup expired" }
                        val socket = server.accept()
                        val device = try {
                            socket.soTimeout = 30000
                            check(socket.peerCredentials.uid == 0 && socket.inputStream.read() == 1)
                            socket.ancillaryFileDescriptors.single()
                        } catch (error: Exception) { socket.close(); throw error }
                        thread(isDaemon = true, name = "chroot-fuse") {
                            try { ChrootFuse(device, operation).serve { socket.outputStream.write(1); socket.close() } }
                            catch (error: Exception) { android.util.Log.e("ChrootFuse", "Workspace disconnected", error) }
                            finally { Os.close(device); socket.close() }
                        }
                    }
                } catch (error: Exception) { android.util.Log.e("ChrootFuse", "Mount setup failed", error) }
                finally { server.close() }
            }
            return plan.put("endpoint", endpoint)
        }

        /** Resolve names against one fixed grant; reject links, special files and parent traversal. */
        private fun resolver(source: String): (String) -> String {
            if (source.startsWith("operit-resource:")) {
                val locator = source.removePrefix("operit-resource:")
                return { path -> "operit-resource:" + JSONObject(locator).put("path", path) }
            }
            val root = File(source).canonicalFile
            require(root.parent != null && root.isDirectory) { "Invalid workspace: $source" }
            return { path ->
                var file = root
                if (path.isNotEmpty()) for (part in path.split('/')) {
                    file = File(file, part)
                    try {
                        val mode = Os.lstat(file.path).st_mode
                        if (!S_ISREG(mode) && !S_ISDIR(mode)) throw SecurityException("Unsupported workspace entry")
                    } catch (error: ErrnoException) { if (error.errno != ENOENT) throw error }
                }
                if (file.canonicalFile != file) throw SecurityException("Workspace path changed")
                file.path
            }
        }

        /** Decode the existing terminal document metadata wire format. */
        private fun metadata(bytes: ByteArray) = DataInputStream(ByteArrayInputStream(bytes)).stat()

        /** Consume a single record, including the provider's opaque inode hint. */
        private fun DataInputStream.stat() = Stat(readLong(), readLong(), readLong().toInt()).also { readLong() }
    }

    private data class Stat(val size: Long, val millis: Long, val mode: Int) {
        val directory get() = S_ISDIR(mode)
    }
    private data class Node(var path: String, var refs: Long)
    private val nodes = mutableMapOf(1L to Node("", 1))
    private val handles = mutableMapOf<Long, ParcelFileDescriptor>()
    private var next = 2L
    private val input = ByteBuffer.allocate(131072).order(ByteOrder.nativeOrder())
    private val output = ByteBuffer.allocate(131072).order(ByteOrder.nativeOrder())

    /** Implements Linux FUSE 7.23 with direct file I/O and no writeback cache. */
    private fun serve(ready: () -> Unit) {
        try {
            while (true) {
                val length = try { Os.read(device, input.array(), 0, input.capacity()) }
                catch (error: ErrnoException) { if (error.errno == ENODEV) return else throw error }
                if (length == 0) return
                input.clear(); input.limit(length)
                check(input.int == length)
                val opcode = input.int
                val unique = input.long
                val ino = input.long
                input.position(40)
                if (opcode == 38) return // DESTROY
                if (opcode == 2 || opcode == 42) {
                    if (opcode == 2) forget(ino, input.long) else repeat(input.int.also { input.int }) { forget(input.long, input.long) }
                    continue
                }
                output.clear(); output.position(16)
                val errno = try { dispatch(opcode, ino); 0 }
                catch (error: ErrnoException) { error.errno }
                catch (_: FileNotFoundException) { ENOENT }
                catch (_: SecurityException) { EACCES }
                catch (_: IllegalArgumentException) { EINVAL }
                catch (_: UnsupportedOperationException) { EOPNOTSUPP }
                catch (_: Exception) { EIO }
                val size = if (errno == 0) output.position() else 16
                output.putInt(0, size).putInt(4, -errno).putLong(8, unique)
                try { check(Os.write(device, output.array(), 0, size) == size) }
                catch (error: ErrnoException) { if (error.errno != ENOENT) throw error }
                if (opcode == 26) { check(errno == 0); ready() }
            }
        } finally { handles.values.forEach { it.close() } }
    }

    /** Release kernel lookup references. */
    private fun forget(id: Long, count: Long) {
        val node = nodes[id] ?: return
        node.refs -= count
        if (id != 1L && node.refs <= 0) nodes.remove(id)
    }

    /** Read one NUL-terminated kernel filename, never an absolute or multi-part path. */
    private fun child(parent: String): String {
        val start = input.position()
        while (input.get().toInt() != 0) Unit
        val name = input.array().decodeToString(start, input.position() - 1, throwOnInvalidSequence = true)
        require(name.isNotEmpty() && name != "." && name != ".." && '/' !in name)
        return if (parent.isEmpty()) name else "$parent/$name"
    }

    /** Encode fuse_attr with the requesting application's ownership. */
    private fun attr(ino: Long, stat: Stat) {
        output.putLong(ino).putLong(stat.size).putLong((stat.size + 511) / 512)
        repeat(3) { output.putLong(stat.millis / 1000) }
        repeat(3) { output.putInt((stat.millis % 1000).toInt() * 1000000) }
        output.putInt(stat.mode).putInt(if (stat.directory) 2 else 1).putInt(Os.getuid()).putInt(Os.getgid())
            .putInt(0).putInt(4096).putInt(0)
    }

    /** Return a stable node id while the kernel holds a reference. */
    private fun entry(path: String, stat: Stat) {
        val id = nodes.entries.firstOrNull { it.value.path == path }?.key ?: next++
        nodes.getOrPut(id) { Node(path, 0) }.refs++
        output.putLong(id).putLong(1).putLong(0).putLong(0).putLong(0)
        attr(id, stat)
    }

    /** Resolve an open handle without interpreting an untrusted number as a process FD. */
    private fun handle(id: Long) = handles[id] ?: throw ErrnoException("handle", EBADF)

    /** Open through the same grant and descriptor checks used by other terminal hosts. */
    private fun open(path: String, flags: Int, create: Boolean) {
        var mode = flags and O_ACCMODE
        if (create) mode = mode or 4
        if (flags and O_EXCL != 0) mode = mode or 8
        if (flags and O_TRUNC != 0) mode = mode or 16
        val reply = operation(2, mode, path, "")
        val id = next++
        handles[id] = checkNotNull(reply.descriptor)
        if (create) entry(path, metadata(reply.bytes))
        output.putLong(id).putInt(1).putInt(0) // FOPEN_DIRECT_IO
    }

    /** Emit whole, eight-byte-aligned fuse_dirent records using stable offset cookies. */
    private fun list(path: String, offset: Long, limit: Int) {
        val data = DataInputStream(ByteArrayInputStream(operation(3, 0, path, "").bytes))
        val count = data.readInt()
        for (index in 0 until count + 2) {
            val directory: Boolean
            val name: ByteArray
            if (index < 2) {
                directory = true
                name = if (index == 0) byteArrayOf(46) else byteArrayOf(46, 46)
            } else {
                directory = data.stat().directory
                name = ByteArray(data.readInt()).also { data.readFully(it) }
                require(name.size in 1..255 && name.none { it.toInt() == 0 || it.toInt() == 47 })
            }
            if (index < offset) continue
            val end = (output.position() + 24 + name.size + 7) and -8
            if (end > 16 + limit) return
            output.putLong(-1).putLong(index + 1L).putInt(name.size).putInt(if (directory) 4 else 8).put(name)
            while (output.position() < end) output.put(0)
        }
    }

    /** Respond to kernel requests using the Linux 7.23 UAPI field order. */
    private fun dispatch(op: Int, ino: Long) {
        if (op == 26) { // INIT
            require(input.int == 7 && input.int >= 23)
            output.putInt(7).putInt(23).putInt(0).putInt(input.getInt(52) and 8) // ATOMIC_O_TRUNC
            output.putInt(0).putInt(65536).putInt(1000000)
            repeat(9) { output.putInt(0) }
            return
        }
        if (op == 36) throw ErrnoException("interrupt", ENOSYS)
        // Open descriptors remain valid after unlink or replacement until RELEASE.
        val path = when (op) {
            15, 16, 18, 20, 25 -> ""
            else -> nodes[ino]?.path ?: throw ErrnoException("node", ESTALE)
        }
        when (op) {
            1 -> { // LOOKUP
                val name = child(path)
                entry(name, metadata(operation(1, 0, name, "").bytes))
            }
            3, 4 -> { // GETATTR, SETATTR (size only)
                if (op == 4) {
                    val valid = input.int
                    if (valid and 8 == 0 || valid and 7 != 0) throw UnsupportedOperationException()
                    val size = input.getLong(56)
                    if (valid and 64 != 0) Os.ftruncate(handle(input.getLong(48)).fileDescriptor, size)
                    else checkNotNull(operation(2, 1, path, "").descriptor).use { Os.ftruncate(it.fileDescriptor, size) }
                }
                output.putLong(0).putLong(0)
                attr(ino, metadata(operation(1, 0, path, "").bytes))
            }
            9 -> { // MKDIR
                input.position(48)
                val name = child(path)
                operation(4, 0, name, "")
                entry(name, metadata(operation(1, 0, name, "").bytes))
            }
            10, 11 -> { // UNLINK, RMDIR
                val name = child(path)
                operation(5, if (op == 11) 1 else 0, name, "")
                nodes.entries.removeAll { it.value.path == name }
            }
            12, 45 -> { // RENAME, RENAME2
                val parent = nodes[input.long]?.path ?: throw ErrnoException("rename", ESTALE)
                if (op == 45 && input.long != 0L) throw UnsupportedOperationException()
                val from = child(path)
                val to = child(parent)
                if (from == to) return
                operation(6, 0, from, to)
                nodes.entries.removeAll { it.value.path == to }
                for (node in nodes.values) if (node.path == from || node.path.startsWith("$from/")) {
                    node.path = to + node.path.removePrefix(from)
                }
            }
            14 -> open(path, input.int, false)
            15, 16, 28 -> { // READ, WRITE, READDIR
                val id = input.long
                val offset = input.long
                val size = input.int
                require(size in 0..65536 && offset >= 0)
                when (op) {
                    15 -> output.position(16 + Os.pread(handle(id).fileDescriptor, output.array(), 16, size, offset))
                    16 -> output.putInt(Os.pwrite(handle(id).fileDescriptor, input.array(), 80, size, offset)).putInt(0)
                    28 -> list(path, offset, size)
                }
            }
            18 -> handles.remove(input.long)?.close() // RELEASE
            20 -> Os.fsync(handle(input.long).fileDescriptor)
            25, 29, 30 -> Unit // FLUSH, RELEASEDIR, FSYNCDIR
            27 -> output.putLong(0).putLong(0) // OPENDIR
            34 -> operation(7, input.int, path, "") // ACCESS
            35 -> { // CREATE
                val flags = input.int
                input.position(56)
                open(child(path), flags, true)
            }
            else -> throw ErrnoException("fuse", ENOSYS)
        }
    }
}
