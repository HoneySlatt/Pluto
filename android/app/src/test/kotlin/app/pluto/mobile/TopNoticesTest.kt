package app.pluto.mobile

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TopNoticesTest {
    // "1 thing waits for you" starts there: nothing is over it, and it takes
    // its place back once the notices left.
    @Test
    fun whatWaitsStartsBelowTheNotices() {
        assertEquals(0.dp, room(0.dp, 0.dp))
        for (height in listOf(50.dp, 72.dp)) {
            assertEquals(CONNECTION_TOP + height, TOP_BAR + room(height, 0.dp))
            assertEquals(toastTop(0.dp) + height, TOP_BAR + room(0.dp, height))
            assertEquals(toastTop(50.dp) + height, TOP_BAR + room(50.dp, height))
        }
    }

    @Test
    fun aToastDoesNotCoverTheConnectionsNotice() {
        for (height in listOf(1.dp, 50.dp, 72.dp)) assertTrue(toastTop(height) > CONNECTION_TOP + height)
        assertTrue(toastTop(0.dp) > TOP_BAR)
    }
}
