package app.pluto.mobile.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ChangedFilesTest {
    @Test
    fun aCutListSaysWhatItLeavesOut() {
        assertEquals("900 changed files", changedFiles(900uL))
        assertEquals("1 changed file", changedFiles(1uL))
        assertEquals("700 more files in the full diff", unlistedFiles(700uL))
        assertEquals("1 more file in the full diff", unlistedFiles(1uL))
        assertNull(unlistedFiles(0uL))
    }
}
