package app.operit

import android.content.ContextWrapper
import android.content.pm.ApplicationInfo
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/** Exercises runtime link installation against Android's actual no-follow filesystem operations. */
@RunWith(AndroidJUnit4::class)
class AndroidRuntimeExecutableLinkTest {
    private lateinit var fixtures: File
    private lateinit var target: File
    private lateinit var link: File

    /** Creates isolated files without touching installed runtime assets. */
    @Before
    fun setUp() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        fixtures = File(context.cacheDir, "runtime-link-test-${UUID.randomUUID()}")
        check(fixtures.mkdir())
        target = File(fixtures, "native-tool.so").apply { writeText("native tool") }
        link = File(fixtures, "tool")
    }

    /** Removes only this test's files, unlinking the fixture link before directory traversal. */
    @After
    fun tearDown() {
        if (::link.isInitialized) {
            link.delete()
        }
        if (::fixtures.isInitialized) fixtures.deleteRecursively()
    }

    /** Creates a missing link and keeps its inode intact on repeated preparation. */
    @Test
    fun repeatedPreparationPreservesCorrectLink() {
        AndroidRuntimeAssets.createExecutableLink(target, link)
        val inode = Os.lstat(link.absolutePath).st_ino
        AndroidRuntimeAssets.createExecutableLink(target, link)
        assertEquals(target.absolutePath, Os.readlink(link.absolutePath))
        assertEquals(inode, Os.lstat(link.absolutePath).st_ino)
        assertEquals("native tool", target.readText())
    }

    /** Replaces an upgrade's dangling link without treating it as a missing directory entry. */
    @Test
    fun replacesDanglingLink() {
        Os.symlink(File(fixtures, "removed-install/native-tool.so").absolutePath, link.absolutePath)
        AndroidRuntimeAssets.createExecutableLink(target, link)
        assertEquals(target.absolutePath, Os.readlink(link.absolutePath))
    }

    /** Replaces a stale link without modifying the previous executable. */
    @Test
    fun replacesStaleLinkWithoutDeletingItsTarget() {
        val previous = File(fixtures, "previous.so").apply { writeText("previous tool") }
        Os.symlink(previous.absolutePath, link.absolutePath)
        AndroidRuntimeAssets.createExecutableLink(target, link)
        assertEquals(target.absolutePath, Os.readlink(link.absolutePath))
        assertEquals("previous tool", previous.readText())
    }

    /** Migrates a regular executable copy to the installed native library link. */
    @Test
    fun replacesRegularFile() {
        link.writeText("old copy")
        AndroidRuntimeAssets.createExecutableLink(target, link)
        assertEquals(target.absolutePath, Os.readlink(link.absolutePath))
        assertEquals("native tool", target.readText())
    }

    /** Removes an empty directory occupying the executable's exact path. */
    @Test
    fun replacesEmptyDirectory() {
        check(link.mkdir())
        AndroidRuntimeAssets.createExecutableLink(target, link)
        assertEquals(target.absolutePath, Os.readlink(link.absolutePath))
    }

    /** Reports a nonempty directory conflict with its path and errno while retaining its files. */
    @Test
    fun preservesNonemptyDirectoryAndReportsConflict() {
        check(link.mkdir())
        val child = File(link, "keep.txt").apply { writeText("keep") }
        val error = runCatching {
            AndroidRuntimeAssets.createExecutableLink(target, link)
        }.exceptionOrNull()
        assertTrue("Expected a contextual filesystem error: $error", error is IllegalStateException)
        assertTrue(error?.message.orEmpty().contains(link.absolutePath))
        assertTrue(error?.message.orEmpty().contains(target.absolutePath))
        assertEquals(OsConstants.ENOTEMPTY, (error?.cause as ErrnoException).errno)
        assertEquals("keep", child.readText())
    }

    /** Preserves guest files across changed or missing image markers and refreshes APK links. */
    @Test
    fun updatePreservesInstalledRootfs() {
        val base = InstrumentationRegistry.getInstrumentation().targetContext
        val context = object : ContextWrapper(base) {
            override fun getFilesDir() = fixtures
            override fun getApplicationInfo() = ApplicationInfo(base.applicationInfo).apply {
                dataDir = fixtures.absolutePath
            }
        }
        val abi = AndroidRuntimeAssets.selectPackagedAbi(
            android.os.Build.SUPPORTED_ABIS.toList(), context.assets.list("android-runtime")!!.toSet(),
        )
        val runtime = File(fixtures, "android-runtime/$abi").apply { mkdirs() }
        val rootfs = File(runtime, "rootfs").apply { mkdir() }
        val guest = File(rootfs, "user-package").apply { writeText("keep installed package") }
        val marker = File(runtime, "rootfs.installed.sha256").apply { writeText("previous-image") }
        Os.symlink("/previous-apk/liboperit_proot.so", File(runtime, "proot").absolutePath)
        val environment = listOf("RUNTIME_DIR", "NATIVE_LIBRARY_DIR", "BUSYBOX", "BASH", "PROOT", "LOADER", "ROOTFS_DIR",
            "RUNTIME_ROOT", "WORKSPACE_ROOT", "INTERNAL_ROOT", "RUNTIME_TMP").associate { "OPERIT_ANDROID_$it" to Os.getenv("OPERIT_ANDROID_$it") }
        try { repeat(2) {
            val paths = AndroidRuntimeAssets.prepare(context, fixtures, fixtures)
            assertEquals(rootfs, paths.rootfsDir)
            assertEquals("keep installed package", guest.readText())
            assertEquals(File(base.applicationInfo.nativeLibraryDir, "liboperit_proot.so").absolutePath,
                Os.readlink(paths.proot.absolutePath))
            if (it == 0) assertEquals("previous-image", marker.readText())
            marker.delete()
        } } finally { environment.forEach { (key, value) -> if (value == null) Os.unsetenv(key) else Os.setenv(key, value, true) } }
        val error = runCatching { AndroidRuntimeAssets.installRootfs(target, target, rootfs, marker) }.exceptionOrNull()
        assertTrue(error is IllegalStateException)
        assertEquals("keep installed package", guest.readText())
    }
}
