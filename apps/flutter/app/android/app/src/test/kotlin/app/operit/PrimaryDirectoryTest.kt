package app.operit

import java.io.File
import java.io.FileNotFoundException
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class PrimaryDirectoryTest {
    @get:Rule val temp = TemporaryFolder()

    @Test fun directoryAndFileUseTheSameUnescapedDocumentId() {
        val root = temp.newFolder("storage")
        val folder = temp.newFolder("storage", "Pictures", "测试 #100% +")
        val file = File(folder, "image.jpg").apply { createNewFile() }
        val expected = "primary:Pictures/测试 #100% +"
        assertEquals(expected, primaryDirectoryId(root, folder.path + "/"))
        assertEquals(expected, primaryDirectoryId(root, file.path))
        assertEquals("primary:", primaryDirectoryId(root, root.path))
    }

    @Test fun resolvesStorageAliasButRejectsEscapingLinksAndPrefixCollisions() {
        val root = temp.newFolder("storage")
        val outside = temp.newFolder("storage-other")
        val alias = Files.createSymbolicLink(temp.root.toPath().resolve("sdcard"), root.toPath())
        val escape = Files.createSymbolicLink(root.toPath().resolve("escape"), outside.toPath())
        assertEquals("primary:", primaryDirectoryId(root, alias.toString()))
        for (path in listOf(escape.toString(), outside.path, "${root.path}/../storage", "Pictures", "content://tree", "\u0000")) {
            assertThrows(IllegalArgumentException::class.java) { primaryDirectoryId(root, path) }
        }
    }

    @Test fun missingFileDoesNotRevealItsParent() {
        assertThrows(FileNotFoundException::class.java) {
            primaryDirectoryId(temp.root, File(temp.root, "missing").path)
        }
    }
}
