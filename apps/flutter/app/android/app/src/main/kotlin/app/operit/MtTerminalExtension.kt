package app.operit

import android.content.Context
import android.content.pm.PackageManager
import android.system.Os
import app.operit.core.tools.system.AndroidCommandProcessRunner
import java.io.File
import java.security.MessageDigest
import java.util.UUID
import java.util.zip.ZipFile
import org.json.JSONObject

/** Binds an opt-in Bash profile to the installed MTermEx package. */
internal object MtTerminalExtension {
    private const val PACKAGE = "bin.mt.termex"
    private const val SIGNER = "8501dd29dc8b452391ff427936591e19c4bdc1bdd9f15ee8e5ace4e8b74cc96b"
    private const val ABI = "arm64-v8a"
    private data class Installation(val apk: File, val commands: File, val generation: String)

    // A package name alone must never authorize third-party code to execute as Operit.
    @Suppress("DEPRECATION")
    private fun installed(context: Context): Installation {
        val pkg = try {
            context.packageManager.getPackageInfo(PACKAGE, PackageManager.GET_SIGNATURES)
        } catch (_: PackageManager.NameNotFoundException) {
            error("Install MT terminal extension (bin.mt.termex) on this device or disable it in the Bash profile")
        }
        val signature = checkNotNull(pkg.signatures?.singleOrNull()) { "Missing MTermEx signature" }
        val digest = MessageDigest.getInstance("SHA-256").digest(signature.toByteArray())
        check(digest.joinToString("") { "%02x".format(it) } == SIGNER) { "Unrecognized MTermEx signing certificate" }
        val app = checkNotNull(pkg.applicationInfo)
        val commands = File(checkNotNull(app.nativeLibraryDir))
        check(app.enabled && commands.name in setOf("arm64", ABI) && listOf("coreutils", "ls", "grep").all {
            File(commands, it).let { command -> command.isFile && command.canExecute() }
        }) { "MTermEx requires accessible ARM64 commands (v3.8)" }
        return Installation(File(app.sourceDir), commands, "v1-${pkg.lastUpdateTime}-${app.sourceDir.hashCode()}")
    }

    fun available(context: Context): Boolean = try {
        installed(context)
        true
    } catch (_: Exception) { false }

    /** Recheck every launch, including sessions created after an uninstall or update. */
    @Synchronized
    fun prepare(context: Context): File = prepare(installed(context), File(context.codeCacheDir, "mtermex"))

    /** Shell cannot traverse the app's files or code cache. Keep its home and tools shell-owned. */
    @Synchronized
    fun prepareShizukuBash(context: Context, mt: Boolean, execute: (String) -> Unit): JSONObject {
        val info = context.applicationInfo
        val root = "/data/local/tmp/operit-bash-${info.uid}"
        val result = JSONObject().put("root", root)
        val installation = if (mt) installed(context) else null
        fun quote(value: String): String = "'${value.replace("'", "'\\''")}'"
        val script = buildString {
            appendLine("set -e")
            appendLine("umask 077")
            appendLine("/system/bin/mkdir -p $root/home $root/bin")
            for ((name, library) in listOf("bash" to "libbash.so", "busybox" to "liboperit_busybox.so")) {
                val source = quote("${info.nativeLibraryDir}/$library")
                appendLine("if [ ! $root/bin/$name -ef $source ]; then /system/bin/ln -sfn $source $root/bin/$name; fi")
                appendLine("test -x $root/bin/$name")
            }
            if (installation != null) {
                val prefix = "$root/mtermex/${installation.generation}"
                result.put("prefix", prefix)
                val args = listOf(installation.apk.path, installation.commands.path, installation.generation, root)
                appendLine("if [ ! -d $prefix ]; then")
                appendLine("  CLASSPATH=${quote(info.sourceDir)} /system/bin/app_process64 / app.operit.MtTerminalExtension " +
                    args.joinToString(" ", transform = ::quote))
                appendLine("fi")
                appendLine("test -x $prefix/bin/coreutils")
            }
        }
        execute(script)
        return result
    }

    /** The app has checked the installed package and passed its exact read-only APK and native paths. */
    @JvmStatic fun main(args: Array<String>) {
        check(android.os.Process.myUid() == 2000 && args.size == 4)
        prepare(Installation(File(args[0]), File(args[1]), args[2]), File(args[3], "mtermex"))
    }

    private fun prepare(installation: Installation, cache: File): File {
        val prefix = File(cache, installation.generation)
        if (!prefix.isDirectory) {
            val staging = File(cache, ".${UUID.randomUUID()}")
            check(staging.mkdirs()) { "Cannot create MTermEx support directory" }
            try {
                ZipFile(installation.apk).use { archive ->
                    populate(archive, installation.commands, staging) { target, link ->
                        Os.symlink(target, link.absolutePath)
                    }
                }
                val probe = ProcessBuilder(File(staging, "bin/coreutils").absolutePath, "--coreutils-prog=true")
                probe.environment()["LD_LIBRARY_PATH"] = File(staging, "lib").absolutePath
                val process = probe.start()
                try {
                    process.outputStream.close()
                    val probeResult = AndroidCommandProcessRunner.collect(
                        process.inputStream, process.errorStream, { process.waitFor() }, { process.destroy() }, 5000L,
                    )
                    check(probeResult.exitCode == 0) {
                        "MTermEx coreutils cannot run on this device: ${probeResult.stderrText().take(512)}"
                    }
                } finally { process.destroy() }
                Os.rename(staging.absolutePath, prefix.absolutePath)
            } finally {
                if (staging.exists()) staging.deleteRecursively()
            }
        }
        return prefix
    }

    /** Commands stay in Android's read-only installation. Restore only support files from the APK. */
    internal fun populate(archive: ZipFile, commands: File, prefix: File, link: (String, File) -> Unit) {
        val abiRoot = "lib/$ABI/"
        val bin = File(prefix, "bin").apply { mkdirs() }
        val reserved = setOf("bash", "sh", "su", "su2", "sudo", "add-trusted-certificate")
        for (entry in archive.entries()) {
            if (entry.isDirectory) continue
            val path = when {
                entry.name.startsWith(abiRoot) -> entry.name.removePrefix(abiRoot)
                entry.name.startsWith("assets/etc/") -> entry.name.removePrefix("assets/")
                else -> continue
            }
            require(path.split('/').none { it.isEmpty() || it == "." || it == ".." })
            if ('/' !in path) {
                val command = File(commands, path)
                if (path !in reserved && command.isFile && command.canExecute()) {
                    link(command.absolutePath, File(bin, path))
                }
            } else if (path.startsWith("lib/") || path.startsWith("etc/")) {
                val file = File(prefix, path.removeSuffix(".rename").removeSuffix(".link"))
                file.parentFile!!.mkdirs()
                archive.getInputStream(entry).use { input ->
                    if (path.endsWith(".link")) {
                        val target = input.bufferedReader().readText().trim()
                        require(target.matches(Regex("lib[a-zA-Z0-9_.+-]+")))
                        link(target, file)
                    } else {
                        check(file.createNewFile())
                        // Read-only before writing is required for dynamically loaded code on Android 14+.
                        file.outputStream().use { output ->
                            check(file.setReadOnly())
                            input.copyTo(output)
                        }
                    }
                }
            }
        }
        check(File(bin, "ls").isFile && File(bin, "coreutils").isFile && File(prefix, "lib/libandroid-support.so").isFile) {
            "Incompatible MT terminal extension layout; install ARM64 MTermEx v3.8"
        }
    }
}
