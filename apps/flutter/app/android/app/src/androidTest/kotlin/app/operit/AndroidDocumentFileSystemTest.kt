package app.operit

import android.content.Intent
import android.provider.DocumentsContract
import android.util.Base64
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit.SECONDS
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicBoolean

class AndroidDocumentFileSystemTest {
    @get:Rule val temporary = TemporaryFolder()

    @Test
    fun revealBuildsAnExactDirectoryViewWithoutDelegatingAccess() {
        val id = "primary:Pictures/测试 #100% +"
        val intent = OperitDocumentManagement.sharedDirectoryIntent(id)
        val uri = requireNotNull(intent.data)
        assertEquals(Intent.ACTION_VIEW, intent.action)
        assertEquals(DocumentsContract.Document.MIME_TYPE_DIR, intent.type)
        assertEquals(Intent.FLAG_ACTIVITY_NEW_TASK, intent.flags)
        assertEquals("content", uri.scheme)
        assertEquals("com.android.externalstorage.documents", uri.authority)
        assertEquals(id, DocumentsContract.getDocumentId(uri))
    }

    @Test
    fun revealReportsLaunchFailureWithoutLeakingThePath() {
        val path = temporary.newFolder().path
        val request = JSONObject().put("operation", "revealPath").put("path", path).toString()
        val provider = RenamingDocumentProvider(temporary.root)
        var calls = 0
        AndroidDocumentFileSystem(provider, pathRevealer = {
            assertEquals(path, it)
            if (++calls == 2) throw SecurityException(path)
        }).use { filesystem ->
            val first = JSONObject(filesystem.execute(request))
            assertTrue(first.getBoolean("ok"))
            assertTrue(first.has("value") && first.isNull("value"))
            val denied = JSONObject(filesystem.execute(request))
            assertTrue(!denied.getBoolean("ok"))
            assertTrue(!denied.getString("error").contains(path))
            assertEquals(2, calls)
        }
    }

    /** An expired search fails explicitly and does not cancel the next request. */
    @Test
    fun grepDeadlineIsPerRequest() {
        val root = temporary.newFolder()
        File(root, "test.txt").writeText("needle")
        val path = JSONObject().put("backend", "android_documents").put("root", "fixture").put("path", "")
        val request = JSONObject().put("operation", "grepCode").put("path", "operit-resource:$path")
            .put("pattern", "needle").put("deadlineMs", 0)
        AndroidDocumentFileSystem(RenamingDocumentProvider(root)).use { filesystem ->
            val expired = JSONObject(filesystem.execute(request.toString()))
            assertTrue(!expired.getBoolean("ok"))
            assertTrue(expired.getString("error").startsWith("TimeoutException:"))
            request.put("deadlineMs", System.currentTimeMillis() + 30_000)
            val fresh = JSONObject(filesystem.execute(request.toString()))
            assertEquals(1, fresh.getJSONObject("value").getInt("totalMatches"))
        }
    }

    /** Writes two files through the document bridge while their shared parent is being created. */
    @Test
    fun concurrentWritesReuseTheSameDocumentDirectory() {
        val root = temporary.newFolder()
        val provider = RenamingDocumentProvider(root)
        val workers = Executors.newFixedThreadPool(2)
        try {
            val first = workers.submit<String> { write(AndroidDocumentFileSystem(provider), "first.txt") }
            assertTrue(provider.creatingParent.await(5, SECONDS))
            val secondStarted = CountDownLatch(1)
            val second = workers.submit<String> {
                secondStarted.countDown()
                write(AndroidDocumentFileSystem(provider), "second.txt")
            }
            assertTrue(secondStarted.await(5, SECONDS))
            try {
                second.get(1, SECONDS)
            } catch (_: TimeoutException) {
                // The first request still owns creation of the parent directory.
            } finally {
                provider.finishCreatingParent.countDown()
            }
            first.get(5, SECONDS)
            second.get(5, SECONDS)

            assertEquals(listOf("task"), root.list()!!.toList())
            for (name in listOf("first.txt", "second.txt")) {
                assertEquals(name, File(root, "task/$name").readText())
            }
        } finally {
            provider.finishCreatingParent.countDown()
            workers.shutdownNow()
        }
    }

    /** Sends a regular filesystem bridge request against a document tree. */
    private fun write(filesystem: AndroidDocumentFileSystem, name: String): String {
        val locator = JSONObject().put("backend", "android_documents").put("root", "fixture").put("path", "task/$name")
        val response = filesystem.execute(JSONObject().put("operation", "writeFileBytes")
            .put("path", "operit-resource:$locator")
            .put("content", Base64.encodeToString(name.toByteArray(), Base64.NO_WRAP)).toString())
        assertTrue(response, JSONObject(response).getBoolean("ok"))
        return response
    }

    /** Mimics a provider that disambiguates duplicate names at create time. */
    private class RenamingDocumentProvider(private val root: File) : DocumentTreeAccess {
        val creatingParent = CountDownLatch(1)
        val finishCreatingParent = CountDownLatch(1)
        private val firstParent = AtomicBoolean(true)

        override fun hasReadGrant(tree: String) = true
        override fun hasWriteGrant(tree: String) = true
        override fun rootId(tree: String) = ""
        override fun children(tree: String, parentId: String) = File(root, parentId).listFiles()!!.map(::metadata)
        override fun describe(tree: String, documentId: String) = metadata(File(root, documentId))

        /** Pauses the first parent creation after the caller has observed the name missing. */
        override fun create(tree: String, parentId: String, name: String, directory: Boolean): String {
            if (name == "task" && firstParent.getAndSet(false)) {
                creatingParent.countDown()
                check(finishCreatingParent.await(10, SECONDS))
            }
            val parent = File(root, parentId)
            val requested = File(parent, name)
            val target = if (requested.exists()) File(parent, "$name (1)") else requested
            check(if (directory) target.mkdir() else target.createNewFile())
            return metadata(target).id
        }

        override fun delete(tree: String, documentId: String) = File(root, documentId).delete()
        override fun input(tree: String, documentId: String) = File(root, documentId).inputStream()
        override fun output(tree: String, documentId: String, append: Boolean) = FileOutputStream(File(root, documentId), append)

        /** Describes the on-disk fixture using tree-relative document IDs. */
        private fun metadata(file: File) = DocumentMetadata(file.relativeTo(root).invariantSeparatorsPath,
            file.name, file.isDirectory, file.length(), "", writable = true)
    }
}
