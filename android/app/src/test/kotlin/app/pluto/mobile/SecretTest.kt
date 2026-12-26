package app.pluto.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException

class SecretTest {
    @get:Rule
    val folder = TemporaryFolder()

    @Test
    fun theFileTakesItsNextContent() {
        val file = File(folder.root, "server")
        for (text in listOf("http://desk:3773\n00\n11\n", "http://desk:3773\n")) {
            replaceText(file, text)
            assertEquals(text, file.readText())
            assertEquals(listOf("server"), folder.root.list()?.toList())
        }
    }

    // The remembered server stays when the next one cannot be written.
    @Test
    fun aWriteThatFailsKeepsWhatWasThere() {
        val file = File(folder.root, "server")
        replaceText(file, "http://desk:3773\n00\n11\n")
        // A folder in the way of what is written first.
        File(folder.root, "server.new/held").mkdirs()
        assertThrows(IOException::class.java) { replaceText(file, "http://other:3773\n") }
        assertEquals("http://desk:3773\n00\n11\n", file.readText())
    }
}
