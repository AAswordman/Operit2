package app.operit

import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.storage.StorageManager
import android.util.Base64
import android.os.ParcelFileDescriptor
import android.system.ErrnoException
import android.system.OsConstants
import android.system.Os
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileNotFoundException
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.io.InputStream
import java.io.OutputStream
import java.util.zip.ZipEntry
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream

/** Application-layer mounts: document IDs stay opaque and every access uses a tree grant.
 * Invoked by native runtime workers, never by the UI thread through MethodChannel. */
class AndroidDocumentFileSystem(
    private val documents: DocumentTreeAccess,
    private val fileSharer: ((File?, String?, String?, String) -> Unit)? = null,
    private val fileOpener: ((File?, String?, String?) -> Unit)? = null,
    private val terminalDirectoryOpener: ((String) -> Unit)? = null,
    private val terminalPeerUid: ((String) -> Int)? = null,
    private val storageManager: StorageManager? = null,
) : AutoCloseable {
    constructor(context: Context) : this(
        ContentResolverDocumentTreeAccess(context), AndroidFileOpener(context)::share, AndroidFileOpener(context)::open,
        { path -> OperitDocumentManagement.openDirectory(context, File(path)) },
        { packageName ->
            require(packageName == "com.termux") { "Unsupported external terminal owner" }
            context.packageManager.getApplicationInfo(packageName, 0).uid
        },
        context.getSystemService(StorageManager::class.java),
    )
    private val prefix = "operit-resource:"
    private class Missing(message: String) : FileNotFoundException(message)
    private val chrootTrees = TerminalDocumentRoots()
    private var terminalBridge = lazy { DocumentTerminalBridge(::terminalOperation) }
    private val peers = java.util.concurrent.ConcurrentHashMap<String, DocumentTerminalBridge>()

    private companion object {
        /** Adds status flags to a borrowed provider descriptor and returns errno on failure. */
        @JvmStatic private external fun addStatusFlags(fd: Int, flags: Int): Int

        // Document providers may auto-rename when two callers create the same name.
        val documentCreationLock = Any()
        // Open flags on the wire are independent of ARM32, ARM64 and x86 Linux ABI constants.
        const val TERMINAL_CREATE = 4
        const val TERMINAL_EXCLUSIVE = 8
        const val TERMINAL_TRUNCATE = 16
        const val TERMINAL_APPEND = 32
        const val TERMINAL_DIRECTORY = 64
        const val TERMINAL_NONBLOCK = 128
    }

    /** Dispatches terminal metadata and mutations through the same grant-scoped nodes as file tools. */
    internal fun terminalOperation(opcode: Int, flags: Int, path: String, target: String): DocumentTerminalBridge.Reply {
        val source = node(path)
        val output = ByteArrayOutputStream()
        val data = DataOutputStream(output)
        var descriptor: ParcelFileDescriptor? = null
        when (opcode) {
            1 -> terminalStat(source, data)
            2 -> {
                descriptor = source.terminalOpen(flags)
                try { terminalStat(source, data) } catch (error: Exception) { descriptor.close(); throw error }
            }
            3 -> {
                val children = source.children().filter { child ->
                    child.file == null || !OsConstants.S_ISLNK(Os.lstat(child.file.path).st_mode)
                }
                data.writeInt(children.size)
                for (child in children) {
                    terminalStat(child, data)
                    val name = child.name().toByteArray(Charsets.UTF_8)
                    data.writeInt(name.size)
                    data.write(name)
                }
            }
            4 -> {
                if (source.existence().getBoolean("exists")) throw ErrnoException("mkdir", OsConstants.EEXIST)
                source.ensure(true, false)
            }
            5 -> {
                val directory = source.stat().getBoolean("isDirectory")
                if (directory != (flags and 1 != 0))
                    throw ErrnoException("unlink", if (directory) OsConstants.EISDIR else OsConstants.ENOTDIR)
                if (directory && source.children().isNotEmpty()) throw ErrnoException("rmdir", OsConstants.ENOTEMPTY)
                source.delete(false)
            }
            6 -> source.terminalRename(node(target))
            7 -> {
                val info = source.stat()
                val permissions = info.getString("permissions")
                if (flags and OsConstants.W_OK != 0) source.writable()
                if ((flags and OsConstants.W_OK != 0 && !permissions.contains('w')) ||
                    (flags and OsConstants.X_OK != 0 && !info.getBoolean("isDirectory")))
                    throw ErrnoException("access", OsConstants.EACCES)
            }
            else -> throw UnsupportedOperationException("Unsupported document filesystem syscall")
        }
        return DocumentTerminalBridge.Reply(output.toByteArray(), descriptor)
    }

    /** Publishes provider metadata in a fixed architecture-independent wire format. */
    private fun terminalStat(source: Node, data: DataOutputStream) {
        val stat = source.stat()
        val directory = stat.getBoolean("isDirectory")
        data.writeLong(stat.getLong("size"))
        val modified = stat.getString("lastModified")
        data.writeLong(if (modified.isEmpty()) 0 else modified.toLong())
        val writable = stat.getString("permissions").contains('w') && (source.file != null || documents.hasWriteGrant(source.tree!!))
        data.writeLong(((if (directory) OsConstants.S_IFDIR or 365 else OsConstants.S_IFREG or 292) or
            (if (writable) 128 else 0)).toLong())
        data.writeLong(source.locator().hashCode().toLong() and 0xffffffffL)
    }

    /** Releases the bridge listener together with the owning runtime. */
    override fun close() {
        peers.values.forEach { it.close() }
        peers.clear()
        if (terminalBridge.isInitialized()) terminalBridge.value.close()
        terminalBridge = lazy { DocumentTerminalBridge(::terminalOperation) }
    }

    fun execute(encoded: String): String = try {
        val request = JSONObject(encoded)
        val value: Any? = when (request.getString("operation")) {
            "openTerminalDirectory" -> {
                val opener = terminalDirectoryOpener
                    ?: throw UnsupportedOperationException("Terminal directory opener is not installed")
                opener(request.getString("path"))
                JSONObject.NULL
            }
            "mountChrootDirectory" -> {
                require(node(request.getString("path")).stat().getBoolean("isDirectory")) { "Terminal mount must be a directory" }
                chrootTrees.mount(request.getString("path"), request.getString("mountPoint"))
            }
            "chrootMounts" -> ChrootFuse.plan(request, ::terminalOperation) { path ->
                chrootTrees.treeFor(path) ?: if (terminalBridge.isInitialized()) terminalBridge.value.treeFor(path) else null
            }
            "terminalBridge" -> terminalBridge.value.configuration()
            "mountPeer" -> {
                require(Build.VERSION.SDK_INT >= 26) { "Remote terminal mounts require Android 8 or newer" }
                val root = request.getString("path")
                val storage = checkNotNull(storageManager)
                peers[root] = DocumentTerminalBridge({ opcode, flags, path, target ->
                    // Share a listing only within one syscall, including all its child stat calls.
                    AndroidDocumentFileSystem(PeerDocuments(storage)).terminalOperation(opcode, flags, path, target)
                }, root)
                JSONObject.NULL
            }
            "unmountPeer" -> { peers.remove(request.getString("path"))?.close(); JSONObject.NULL }
            "authorizeTerminalPeer" -> {
                val owner = terminalPeerUid ?: throw UnsupportedOperationException("External terminal owner lookup is unavailable")
                terminalBridge.value.authorizePeer(owner(request.getString("package")))
                JSONObject.NULL
            }
            "mountTerminalDirectory" -> {
                require(node(request.getString("path")).stat().getBoolean("isDirectory")) { "Terminal mount must be a directory" }
                terminalBridge.value.mount(request.getString("path"), request.getString("mountPoint"))
            }
            "resolveTerminalDirectory" -> terminalSharedDirectory(node(request.getString("path")))
            "listFiles" -> JSONArray(node(request.getString("path")).children().map { it.entry() })
            "readFileBytes", "readFileWithLimit" -> {
                val maximum = request.optLong("maxBytes", -1)
                val bytes = node(request.getString("path")).input().use { input ->
                    if (maximum < 0) input.readBytes() else readBounded(input, maximum)
                }
                Base64.encodeToString(bytes, Base64.NO_WRAP)
            }
            "readFileBytesRange" -> {
                val offset = request.getLong("offset")
                val length = request.getLong("length")
                require(offset >= 0 && length in 0..(1024 * 1024).toLong()) { "Invalid document read range" }
                val bytes = node(request.getString("path")).input().use { input ->
                    var remaining = offset
                    while (remaining > 0) {
                        val skipped = input.skip(remaining)
                        if (skipped > 0) remaining -= skipped
                        else if (input.read() < 0) break else remaining--
                    }
                    if (remaining > 0) ByteArray(0) else readBounded(input, length)
                }
                Base64.encodeToString(bytes, Base64.NO_WRAP)
            }
            "writeFileBytes", "writeFile" -> {
                val content = Base64.decode(request.getString("content"), Base64.DEFAULT)
                node(request.getString("path")).output(request.optBoolean("append")).use { it.write(content) }
                JSONObject.NULL
            }
            "openFile", "shareFile" -> {
                val target = node(request.getString("path"))
                require(!target.stat().getBoolean("isDirectory")) { "Cannot open a directory as a file" }
                // Validate the real read capability, including revoked SAF grants.
                target.input().use { }
                val id = if (target.file == null) target.documentId() else null
                if (request.getString("operation") == "openFile") {
                    val opener = fileOpener ?: throw UnsupportedOperationException("File opener is not installed")
                    opener(target.file, target.tree, id)
                } else {
                    val sharer = fileSharer ?: throw UnsupportedOperationException("File sharing is not installed")
                    sharer(target.file, target.tree, id, request.optString("title", ""))
                }
                JSONObject.NULL
            }
            "fileExists" -> node(request.getString("path")).existence()
            "fileInfo" -> node(request.getString("path")).info()
            "makeDirectory" -> {
                node(request.getString("path")).ensure(true, request.optBoolean("createParents"))
                JSONObject.NULL
            }
            "deleteFile" -> {
                node(request.getString("path")).delete(request.optBoolean("recursive"))
                JSONObject.NULL
            }
            "copyFile", "moveFile" -> {
                val source = node(request.getString("source"))
                val destination = node(request.getString("destination"))
                require(!destination.isWithin(source)) { "Cannot copy or move a mount into itself" }
                if (request.getString("operation") == "moveFile")
                    require(source.file != null || source.relative.isNotEmpty()) { "Cannot move a document mount root" }
                copy(source, destination, request.optBoolean("recursive"))
                // A resource move is explicitly copy-then-delete, never an atomic POSIX rename.
                if (request.getString("operation") == "moveFile") source.delete(true)
                JSONObject.NULL
            }
            "findFiles" -> find(request)
            "grepCode" -> grep(request)
            "zipFiles" -> {
                val source = node(request.getString("source"))
                val destination = node(request.getString("destination"))
                require(!destination.isWithin(source)) { "Archive destination must be outside its source" }
                ZipOutputStream(destination.output(false)).use { zip -> archive(source, "", zip, 0, HashSet()) }
                JSONObject.NULL
            }
            "unzipFiles" -> {
                val source = node(request.getString("source"))
                val destination = node(request.getString("destination"))
                require(!source.isWithin(destination)) { "Archive source must be outside its extraction directory" }
                destination.ensure(true, true)
                ZipInputStream(source.input()).use { zip ->
                    while (true) {
                        val entry = zip.nextEntry ?: break
                        val parts = relativeParts(entry.name.trimEnd('/'))
                        require(parts.isNotEmpty()) { "Empty archive entry" }
                        var target = destination
                        parts.forEach { target = target.child(it) }
                        require(target.isWithin(destination)) { "Archive entry escapes extraction directory" }
                        if (entry.isDirectory) target.ensure(true, true)
                        else target.output(false).use { zip.copyTo(it) }
                        zip.closeEntry()
                    }
                }
                JSONObject.NULL
            }
            else -> throw UnsupportedOperationException("Unsupported document filesystem operation")
        }
        JSONObject().put("ok", true).put("value", value ?: JSONObject.NULL).toString()
    } catch (error: Exception) {
        val presentation = runCatching { JSONObject(encoded).optString("operation") in setOf("openFile", "shareFile") }.getOrDefault(false)
        val message = if (presentation) AndroidFileOpener.safeFailureMessage(error) else error.message
        JSONObject().put("ok", false).put("error", "${error.javaClass.simpleName}: $message").toString()
    }

    /** Resolves only the system external-storage provider's volume-relative document IDs. */
    private fun terminalSharedDirectory(source: Node): String {
        val tree = requireNotNull(source.tree)
        val uri = Uri.parse(tree)
        require(uri.scheme == "content" && uri.authority == "com.android.externalstorage.documents") {
            "Document provider has no shared-storage path"
        }
        val document = documents.describe(tree, source.documentId())
        require(document.directory) { "Terminal target must be a directory" }
        val parts = document.id.split(':', limit = 2)
        require(parts.size == 2) { "Invalid storage document ID" }
        val (volume, relative) = parts
        val root = when {
            volume == "primary" -> File("/sdcard")
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.R -> requireNotNull(
                storageManager?.storageVolumes?.singleOrNull { it.uuid.equals(volume, ignoreCase = true) }?.directory
            ) { "Shared storage volume is unavailable" }
            else -> throw UnsupportedOperationException("Secondary storage requires Android 11")
        }
        val directory = relativeParts(relative).fold(root) { parent, name -> File(parent, name) }
        require(directory.isDirectory && directory.canRead() && directory.canExecute()) {
            "Shared directory is not directly accessible"
        }
        return directory.path
    }

    private fun relativeParts(path: String): List<String> {
        require(!path.startsWith('/') && !path.contains('\\') && !path.contains('\u0000')) { "Invalid relative resource path" }
        if (path.isEmpty()) return emptyList()
        val parts = path.split('/')
        require(parts.all { it.isNotEmpty() && it != "." && it != ".." }) { "Invalid relative resource path" }
        return parts
    }

    private fun node(target: String): Node {
        if (!target.startsWith(prefix)) {
            val file = File(target)
            require(file.isAbsolute) { "Native paths must be absolute" }
            return Node(null, "", file)
        }
        val resource = JSONObject(target.substring(prefix.length))
        require(resource.getString("backend") == "android_documents") { "Unsupported Android filesystem backend" }
        val tree = resource.getString("root")
        if (!documents.hasReadGrant(tree)) {
            throw SecurityException("Document tree permission was revoked or is missing; select this folder again")
        }
        val relative = resource.getString("path")
        relativeParts(relative)
        return Node(tree, relative, null)
    }

    private inner class Node(val tree: String?, val relative: String, val file: File?, val knownId: String? = null) {
        /** Opens an actual provider descriptor; no file data passes through a staging directory. */
        fun terminalOpen(flags: Int): ParcelFileDescriptor = synchronized(if (flags and TERMINAL_CREATE != 0) documentCreationLock else this) {
            val exists = existence().getBoolean("exists")
            if (exists && flags and (TERMINAL_CREATE or TERMINAL_EXCLUSIVE) == (TERMINAL_CREATE or TERMINAL_EXCLUSIVE))
                throw ErrnoException("open", OsConstants.EEXIST)
            if (!exists) {
                if (flags and TERMINAL_CREATE == 0) throw Missing("Document does not exist")
                if (flags and TERMINAL_DIRECTORY != 0) throw ErrnoException("open", OsConstants.EINVAL)
                ensure(false, false)
            }
            val directory = stat().getBoolean("isDirectory")
            if (flags and TERMINAL_DIRECTORY != 0 && !directory) throw ErrnoException("open", OsConstants.ENOTDIR)
            if (directory) {
                if (flags and OsConstants.O_ACCMODE != OsConstants.O_RDONLY) throw ErrnoException("open", OsConstants.EISDIR)
                return@synchronized ParcelFileDescriptor.open(File("/dev/null"), ParcelFileDescriptor.MODE_READ_ONLY)
            }
            val write = flags and OsConstants.O_ACCMODE != OsConstants.O_RDONLY
            if (!write && flags and TERMINAL_TRUNCATE != 0) throw ErrnoException("open", OsConstants.EINVAL)
            if (write) writable()
            val mode = when {
                !write -> "r"
                flags and TERMINAL_TRUNCATE != 0 -> "rwt"
                else -> "rw"
            }
            val status = (if (flags and TERMINAL_APPEND != 0) OsConstants.O_APPEND else 0) or
                (if (flags and TERMINAL_NONBLOCK != 0) OsConstants.O_NONBLOCK else 0)
            if (file != null) {
                val access = flags and OsConstants.O_ACCMODE
                val truncate = if (flags and TERMINAL_TRUNCATE != 0) OsConstants.O_TRUNC else 0
                val fd = Os.open(file.path, access or truncate or status or OsConstants.O_NOFOLLOW or OsConstants.O_CLOEXEC, 0)
                return@synchronized try { ParcelFileDescriptor.dup(fd) } finally { Os.close(fd) }
            }
            val descriptor = documents.descriptor(tree!!, documentId(), mode)
            if (status != 0) {
                val errno = addStatusFlags(descriptor.fd, status)
                if (errno != 0) {
                    descriptor.close()
                    throw ErrnoException("fcntl", errno)
                }
            }
            descriptor
        }

        /** Uses the provider's rename primitive and rejects unsupported replacement or cross-directory moves. */
        fun terminalRename(destination: Node) {
            writable()
            destination.writable()
            if (file != null && destination.file != null) {
                Os.rename(file.path, destination.file.path)
                return
            }
            require(relative.isNotEmpty() && destination.relative.isNotEmpty()) { "Cannot rename a document mount root" }
            if (tree != destination.tree || parent().relative != destination.parent().relative)
                throw ErrnoException("rename", OsConstants.EXDEV)
            if (relative == destination.relative) return
            if (destination.existence().getBoolean("exists")) throw ErrnoException("rename", OsConstants.EOPNOTSUPP)
            documents.rename(tree!!, documentId(), destination.name())
        }

        fun child(name: String): Node {
            require(relativeParts(name).size == 1) { "Invalid child name" }
            return if (file != null) Node(null, "", File(file, name))
            else Node(tree, if (relative.isEmpty()) name else "$relative/$name", null)
        }
        fun parent(): Node {
            if (file != null) return Node(null, "", file.parentFile ?: throw IllegalArgumentException("Root has no parent"))
            require(relative.isNotEmpty()) { "Cannot modify a document mount root" }
            return Node(tree, relative.substringBeforeLast('/', ""), null)
        }
        fun name(): String = file?.name ?: relative.substringAfterLast('/')
        fun locator(): String = file?.absolutePath ?: prefix + JSONObject()
            .put("backend", "android_documents").put("root", tree.toString()).put("path", relative).toString()
        fun isWithin(other: Node): Boolean {
            if (file != null && other.file != null) {
                val mine = file.canonicalPath
                val theirs = other.file.canonicalPath.trimEnd('/')
                return mine == theirs || mine.startsWith("$theirs/")
            }
            return tree != null && tree == other.tree && (relative == other.relative ||
                other.relative.isEmpty() || relative.startsWith("${other.relative}/"))
        }
        fun writable() {
            if (tree != null && !documents.hasWriteGrant(tree))
                throw SecurityException("Selected document tree is read-only")
        }
        fun documentId(): String {
            knownId?.let { return it }
            var current = documents.rootId(tree!!)
            for (part in relativeParts(relative)) {
                current = findChild(tree, current, part) ?: throw Missing("Document does not exist: $relative")
            }
            return current
        }
        /** Ensures each path component once across concurrent document operations. */
        fun ensure(directory: Boolean, parents: Boolean): String? {
            if (file != null) {
                if (file.exists()) {
                    require(file.isDirectory == directory) { "Existing target has a different file type" }
                    return null
                }
                if (directory) {
                    require(if (parents) file.mkdirs() else file.mkdir()) { "Cannot create directory" }
                } else {
                    if (parents) require(file.parentFile?.isDirectory == true || file.parentFile?.mkdirs() == true) { "Cannot create parent directory" }
                    require(file.createNewFile()) { "Cannot create file" }
                }
                return null
            }
            writable()
            var current = documents.rootId(tree!!)
            val parts = relativeParts(relative)
            if (parts.isEmpty()) {
                require(directory) { "Document mount root is a directory" }
                return current
            }
            for ((index, part) in parts.withIndex()) {
                val isDirectory = index < parts.lastIndex || directory
                current = synchronized(documentCreationLock) {
                    val existing = findChild(tree, current, part)
                    if (existing != null) {
                        require(documentInfo(tree, existing).getBoolean("isDirectory") == isDirectory) { "Existing document has a different file type" }
                        existing
                    } else {
                        if (index < parts.lastIndex && !parents) throw Missing("Parent directory does not exist")
                        require(documents.describe(tree, current).writable) { "Provider does not support creating children in this directory" }
                        documents.create(tree, current, part, isDirectory)
                    }
                }
            }
            return current
        }
        fun stat(): JSONObject {
            if (file != null) {
                if (!file.exists()) throw Missing("File does not exist: $file")
                return JSONObject().put("name", file.name).put("isDirectory", file.isDirectory)
                    .put("size", if (file.isDirectory) 0 else file.length())
                    .put("permissions", (if (file.canRead()) "r" else "-") + (if (file.canWrite()) "w" else "-"))
                    .put("lastModified", file.lastModified().toString())
            }
            return documentInfo(tree!!, documentId())
        }
        fun entry(): JSONObject = stat()
        fun existence(): JSONObject = try {
            val data = stat()
            JSONObject().put("exists", true).put("isDirectory", data.getBoolean("isDirectory")).put("size", data.getLong("size"))
        } catch (_: Missing) { JSONObject().put("exists", false).put("isDirectory", false).put("size", 0) }
        fun info(): JSONObject {
            val data = stat()
            return JSONObject().put("path", locator()).put("exists", true)
                .put("fileType", if (data.getBoolean("isDirectory")) "directory" else "file")
                .put("size", data.getLong("size")).put("permissions", data.getString("permissions"))
                .put("owner", "").put("group", "").put("lastModified", data.getString("lastModified")).put("rawStatOutput", "")
        }
        fun children(): List<Node> {
            require(stat().getBoolean("isDirectory")) { "Not a directory" }
            if (file != null) return (file.listFiles() ?: throw IllegalStateException("Cannot list directory"))
                .map { Node(null, "", it) }.sortedBy { it.name() }
            return documents.children(tree!!, documentId()).map { metadata ->
                val child = child(metadata.name)
                Node(tree, child.relative, null, metadata.id)
            }.sortedBy { it.name() }
        }

        fun input(): InputStream {
            require(!stat().getBoolean("isDirectory")) { "Cannot read a directory" }
            return file?.inputStream() ?: documents.input(tree!!, documentId())
        }
        fun output(append: Boolean): OutputStream {
            writable()
            val created = ensure(false, true)
            if (tree != null) require(documents.describe(tree, created!!).writable) { "Provider reports this document as read-only" }
            return file?.outputStreamFor(append) ?: documents.output(tree!!, created!!, append)
        }
        fun isNativeSymlink(): Boolean = file?.parentFile?.let { parent ->
            File(parent.canonicalFile, file.name).absolutePath != file.canonicalPath
        } ?: false
        fun delete(recursive: Boolean, depth: Int = 0, seen: MutableSet<String> = HashSet()) {
            require(depth <= 128 && seen.add(identity())) { "Deletion encountered a cycle or excessive depth" }
            writable()
            require(file != null || relative.isNotEmpty()) { "Cannot delete a document mount root" }
            if (tree != null) require(documents.describe(tree, documentId()).deletable) { "Provider does not support deleting this document" }
            if (!isNativeSymlink() && stat().getBoolean("isDirectory")) {
                val children = children()
                require(recursive || children.isEmpty()) { "Directory is not empty; recursive deletion is required" }
                if (recursive) children.forEach { it.delete(true, depth + 1, seen) }
            }
            if (file != null) require(file.delete()) { "Could not delete $file" }
            else require(documents.delete(tree!!, documentId())) { "Provider could not delete document" }
        }
        fun identity(): String = file?.canonicalPath ?: JSONObject().put("tree", tree).put("id", documentId()).toString()
    }

    private fun File.outputStreamFor(append: Boolean): OutputStream = java.io.FileOutputStream(this, append)

    private fun findChild(tree: String, parentId: String, name: String): String? {
        val children = documents.children(tree, parentId).filter { it.name == name }
        require(children.size <= 1) { "Provider contains ambiguous duplicate document names: $name" }
        return children.firstOrNull()?.id
    }

    private fun documentInfo(tree: String, id: String): JSONObject {
        val metadata = try { documents.describe(tree, id) }
        catch (error: FileNotFoundException) { throw Missing(error.message ?: "Document does not exist") }
        return JSONObject().put("name", metadata.name).put("isDirectory", metadata.directory)
            .put("size", metadata.size).put("lastModified", metadata.modified)
            .put("permissions", if (metadata.writable) "rw" else "r-")
    }

    /** Checks the caller's deadline between chunks without changing the byte limit. */
    private fun readBounded(input: InputStream, maximum: Long, beforeRead: () -> Unit = {}): ByteArray {
        require(maximum in 0..Int.MAX_VALUE.toLong()) { "Invalid read size limit" }
        val output = java.io.ByteArrayOutputStream()
        val buffer = ByteArray(64 * 1024)
        var remaining = maximum
        while (remaining > 0) {
            beforeRead()
            val count = input.read(buffer, 0, minOf(buffer.size.toLong(), remaining).toInt())
            if (count < 0) break
            output.write(buffer, 0, count)
            remaining -= count
        }
        return output.toByteArray()
    }

    private fun copy(source: Node, destination: Node, recursive: Boolean, depth: Int = 0, seen: MutableSet<String> = HashSet()) {
        require(!source.isNativeSymlink()) { "Copying native symbolic links through document mounts is unsupported" }
        require(depth <= 128 && seen.add(source.identity())) { "Recursive copy encountered a cycle or excessive depth" }
        if (source.stat().getBoolean("isDirectory")) {
            require(recursive) { "Copying a directory requires recursive=true" }
            destination.ensure(true, true)
            source.children().forEach { copy(it, destination.child(it.name()), true, depth + 1, seen) }
        } else source.input().use { input -> destination.output(false).use { input.copyTo(it) } }
    }

    private fun glob(pattern: String, caseInsensitive: Boolean): Regex {
        val out = StringBuilder("^")
        var i = 0
        while (i < pattern.length) {
            when (val char = pattern[i]) {
                '*' -> { if (i + 1 < pattern.length && pattern[i + 1] == '*') { out.append(".*"); i++ } else out.append("[^/]*") }
                '?' -> out.append("[^/]")
                else -> out.append(Regex.escape(char.toString()))
            }
            i++
        }
        out.append('$')
        return Regex(out.toString(), if (caseInsensitive) setOf(RegexOption.IGNORE_CASE) else emptySet())
    }

    /** Stops recursion before opening another directory when the caller's result budget is full. */
    private fun walk(root: Node, maximum: Int, shouldContinue: () -> Boolean = { true }, visit: (Node, String) -> Unit) {
        val seen = HashSet<String>()
        /** Visits each document once while preserving the caller's early termination condition. */
        fun descend(current: Node, relative: String, depth: Int) {
            if (!shouldContinue()) return
            require(depth <= 128) { "Search exceeded the maximum document depth" }
            if (current.isNativeSymlink() || !seen.add(current.identity())) return
            visit(current, relative)
            if (shouldContinue() && current.stat().getBoolean("isDirectory") && (maximum < 0 || depth < maximum)) {
                for (child in current.children()) {
                    if (!shouldContinue()) break
                    descend(child, if (relative.isEmpty()) child.name() else "$relative/${child.name()}", depth + 1)
                }
            }
        }
        descend(root, "", 0)
    }
    private fun find(request: JSONObject): JSONArray {
        val root = node(request.getString("path"))
        val pattern = glob(request.getString("pattern"), request.optBoolean("caseInsensitive"))
        val matches = JSONArray()
        walk(root, request.optInt("maxDepth", -1)) { current, relative ->
            if (relative.isNotEmpty() && pattern.matches(if (request.optBoolean("usePathPattern")) relative else current.name()))
                matches.put(current.locator())
        }
        return matches
    }
    /** Shares the match budget across files and stops document traversal when it is exhausted. */
    private fun grep(request: JSONObject): JSONObject {
        val deadline = request.getLong("deadlineMs")
        /** Stop traversal, reads and matching under the same deadline as the calling tool. */
        fun checkDeadline() {
            if (System.currentTimeMillis() >= deadline) {
                throw java.util.concurrent.TimeoutException("grep_code timed out. Narrow the search path or file pattern.")
            }
        }
        checkDeadline()
        val pattern = Regex(request.getString("pattern"), if (request.optBoolean("caseInsensitive")) setOf(RegexOption.IGNORE_CASE) else emptySet())
        val filter = glob(request.optString("filePattern", "*").ifEmpty { "*" }, false)
        val matches = JSONArray()
        val maximum = request.optInt("maxResults", 100).coerceAtLeast(0)
        val context = request.optInt("contextLines", 0).coerceIn(0, 1000)
        var total = 0
        var searched = 0
        val searchLimit = 8L * 1024 * 1024
        walk(node(request.getString("path")), -1, { checkDeadline(); total < maximum }) { current, relative ->
            val stat = current.stat()
            if (total < maximum && !stat.getBoolean("isDirectory") && (filter.matches(current.name()) || filter.matches(relative))) {
                // A directory may contain build artifacts. Keep explicit file errors actionable.
                if (relative.isNotEmpty() && stat.optLong("size") > searchLimit) return@walk
                // Bound individual search reads so a provider cannot exhaust the runtime heap.
                checkDeadline()
                val bytes = current.input().use { readBounded(it, searchLimit + 1, ::checkDeadline) }
                checkDeadline()
                if (relative.isNotEmpty() && bytes.size > searchLimit) return@walk
                require(bytes.size <= searchLimit) { "Document exceeds the 8 MiB content-search limit: ${current.name()}" }
                if (bytes.contains(0.toByte())) return@walk
                val text = bytes.toString(Charsets.UTF_8)
                searched++
                if (!text.contains('\u0000')) {
                    val lines = text.lines()
                    val hits = JSONArray()
                    for ((index, line) in lines.withIndex()) {
                        if (total >= maximum) break
                        checkDeadline()
                        if (!pattern.containsMatchIn(line)) continue
                        val hit = JSONObject().put("lineNumber", index + 1).put("lineContent", line)
                        hit.put("matchContext", if (context == 0) JSONObject.NULL else lines.subList(maxOf(0, index - context), minOf(lines.size, index + context + 1)).joinToString("\n"))
                        hits.put(hit)
                        total++
                    }
                    if (hits.length() > 0) matches.put(JSONObject().put("filePath", current.locator()).put("lineMatches", hits))
                }
            }
        }
        checkDeadline()
        return JSONObject().put("matches", matches).put("totalMatches", total).put("filesSearched", searched)
    }
    private fun archive(source: Node, relative: String, zip: ZipOutputStream, depth: Int, seen: MutableSet<String>) {
        require(!source.isNativeSymlink()) { "Archiving native symbolic links through document mounts is unsupported" }
        require(depth <= 128 && seen.add(source.identity())) { "Archive source contains a cycle or excessive depth" }
        if (source.stat().getBoolean("isDirectory")) {
            if (relative.isNotEmpty()) { zip.putNextEntry(ZipEntry("$relative/")); zip.closeEntry() }
            source.children().forEach { archive(it, if (relative.isEmpty()) it.name() else "$relative/${it.name()}", zip, depth + 1, seen) }
        } else {
            zip.putNextEntry(ZipEntry(relative.ifEmpty { source.name() }))
            source.input().use { it.copyTo(zip) }
            zip.closeEntry()
        }
    }
}
