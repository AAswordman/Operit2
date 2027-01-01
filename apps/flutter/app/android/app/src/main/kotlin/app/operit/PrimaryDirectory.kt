package app.operit

import java.io.File

/** Returns an unescaped ExternalStorageProvider ID. DocumentsContract handles URI encoding. */
internal fun primaryDirectoryId(primary: File, path: String): String {
    val target = File(path)
    require(target.isAbsolute && '\u0000' !in path && path.split('/').none { it == ".." || it == "." }) {
        "Expected a resolved native path"
    }
    val root = primary.canonicalFile
    val file = target.canonicalFile
    require(file == root || file.path.startsWith(root.path + File.separator)) {
        "Only primary shared storage can be browsed"
    }
    val directory = when {
        file.isDirectory -> file
        file.isFile && file.canRead() -> requireNotNull(file.parentFile)
        else -> throw java.io.FileNotFoundException("Reveal target is unavailable")
    }
    require(directory.canRead() && directory.canExecute()) { "Directory is not accessible" }
    return "primary:" + directory.relativeTo(root).invariantSeparatorsPath
}
