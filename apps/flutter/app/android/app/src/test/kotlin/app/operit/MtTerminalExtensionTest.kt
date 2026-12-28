package app.operit

import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.content.pm.Signature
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
import org.mockito.Mockito.*

class MtTerminalExtensionTest {
    @get:Rule val temp = TemporaryFolder()

    private fun shellContext(): Context {
        val context = mock(Context::class.java)
        val app = mock(ApplicationInfo::class.java).apply {
            uid = 10432
            nativeLibraryDir = "/data/app/operit/lib/arm64"
        }
        `when`(context.applicationInfo).thenReturn(app)
        return context
    }

    @Test fun shizukuBashWithoutMtNeedsOnlyTheAppLibraries() {
        val context = shellContext()
        val scripts = mutableListOf<String>()
        val result = MtTerminalExtension.prepareShizukuBash(context, false) { scripts.add(it) }
        val root = "/data/local/tmp/operit-bash-10432"
        assertEquals(root, result.getString("root"))
        assertFalse(result.has("prefix"))
        val script = scripts.single()
        assertTrue(script.contains("umask 077"))
        assertTrue(script.contains("mkdir -p $root/home $root/bin"))
        assertTrue(script.contains("'/data/app/operit/lib/arm64/libbash.so' $root/bin/bash"))
        assertTrue(script.contains("'/data/app/operit/lib/arm64/liboperit_busybox.so' $root/bin/busybox"))
        assertFalse(script.contains("app_process"))
        verify(context, never()).getPackageManager()
        verify(context, never()).getCodeCacheDir()
    }

    @Suppress("DEPRECATION")
    @Test fun shizukuRejectsUnknownSignerBeforeExecutingTheSetupScript() {
        val context = shellContext()
        val packages = mock(PackageManager::class.java)
        val signature = mock(Signature::class.java)
        `when`(signature.toByteArray()).thenReturn(byteArrayOf(1, 2, 3))
        val pkg = mock(PackageInfo::class.java).apply { signatures = arrayOf(signature) }
        `when`(context.packageManager).thenReturn(packages)
        `when`(packages.getPackageInfo("bin.mt.termex", PackageManager.GET_SIGNATURES)).thenReturn(pkg)
        var launched = false
        val result = runCatching {
            MtTerminalExtension.prepareShizukuBash(context, true) { launched = true }
        }
        assertEquals("Unrecognized MTermEx signing certificate", result.exceptionOrNull()?.message)
        assertFalse(launched)
    }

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
