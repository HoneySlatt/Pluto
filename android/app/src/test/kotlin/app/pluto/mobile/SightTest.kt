package app.pluto.mobile

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

// A thread in sight is read: its end is not told as new.
class SightTest {
    @Test
    fun theBaseThreadIsCoveredByAPageOrTheDrawer() {
        assertTrue(inSight("t", false, emptyList(), false))
        assertFalse(inSight("t", false, emptyList(), true))
        for (page in listOf(Page.Settings, Page.Diff("t", null, null), Page.Tasks)) {
            assertFalse("$page", inSight("t", false, listOf(page), false))
        }
    }

    @Test
    fun aThreadsPageIsInSightOnTopAlone() {
        val page = Page.Thread("t")
        assertTrue(inSight("t", true, listOf(Page.Projects, page), false))
        assertFalse(inSight("t", true, listOf(page, Page.Diff("t", null, null)), false))
        // It slides out, over another or over nothing.
        assertFalse(inSight("t", true, listOf(Page.Thread("above")), false))
        assertFalse(inSight("t", true, emptyList(), false))
    }
}
