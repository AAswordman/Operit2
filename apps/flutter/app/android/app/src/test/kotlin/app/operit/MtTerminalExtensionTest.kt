package app.operit

import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipOutputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class MtTerminalExtensionTest {
    @get:Rule val temp = TemporaryFolder()

    private fun archive(vararg entries: String): ZipFile {
        val apk = temp.newFile()
        ZipOutputStream(apk.outputStream()).use { zip ->
            for (entry in entries) {
                zip.putNextEntry(ZipEntry(entry))
                zip.write(if (entry.endsWith(".link")) "libssl.so.3".toByteArray() else byteArrayOf(42))
                zip.closeEntry()
            }
        }
        return ZipFile(apk)
    }

    @Test fun linksOnlyInstalledToolsAndRestoresRuntimeFiles() {
        val commands = temp.newFolder()
        val prefix = temp.newFolder()
        val tools = listOf("bash", "sh", "su", "sudo", "ls", "coreutils", "curl")
        tools.forEach { File(commands, it).apply { createNewFile(); setExecutable(true) } }
        val links = mutableMapOf<String, String>()
        archive(*tools.map { "lib/arm64-v8a/$it" }.toTypedArray(), "lib/arm64-v8a/absent",
            "lib/arm64-v8a/lib/libandroid-support.so.rename", "lib/arm64-v8a/lib/libssl.so.link",
            "lib/arm64-v8a/lib/libssl.so.3", "assets/etc/ssl/cert.pem", "classes.dex").use { apk ->
            MtTerminalExtension.populate(apk, commands, prefix) { target, file ->
                links[file.relativeTo(prefix).invariantSeparatorsPath] = target
                file.createNewFile()
            }
        }
        assertEquals(setOf("bin/ls", "bin/coreutils", "bin/curl", "lib/libssl.so"), links.keys)
        assertEquals(File(commands, "curl").absolutePath, links["bin/curl"])
        assertEquals("libssl.so.3", links["lib/libssl.so"])
        assertTrue(File(prefix, "lib/libandroid-support.so").isFile)
        assertTrue(File(prefix, "etc/ssl/cert.pem").isFile)
        assertFalse(File(prefix, "classes.dex").exists())
    }

    @Test fun rejectsPathsOutsideCache() {
        val prefix = temp.newFolder()
        archive("assets/etc/../../escape").use { apk ->
            val result = runCatching {
                MtTerminalExtension.populate(apk, temp.newFolder(), prefix) { _, _ -> error("unexpected link") }
            }
            assertTrue(result.exceptionOrNull() is IllegalArgumentException)
        }
        assertFalse(File(temp.root, "escape").exists())
    }
}
