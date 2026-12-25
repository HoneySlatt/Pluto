package app.pluto.mobile

import app.pluto.core.Net
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FrontTest {
    // A pairing link that did not reach the server serves again: the screen
    // that holds it must not be another one while the try goes on.
    @Test
    fun theConnectionScreenStaysWhileItTries() {
        val states = listOf(
            Net.Disconnected(null, false),
            Net.Connecting,
            Net.Disconnected("The server could not be reached.", false),
            Net.Disconnected("The server refused this code.", true),
        )
        for (state in states) assertEquals("$state", Front.Connect, front(state, null))
    }

    // A pairing goes on when Android makes the screen again, and its code
    // serves once.
    @Test
    fun aConnectionOnItsWayIsLeftAlone() {
        assertFalse(connectsAtLaunch(Net.Connecting))
        for (state in listOf(Net.Disconnected(null, false), Net.Unreachable)) assertTrue("$state", connectsAtLaunch(state))
    }

    @Test
    fun aRememberedServerHasScreensOfItsOwn() {
        assertEquals(Front.Splash, front(Net.Connecting, false))
        assertEquals(Front.Unreachable, front(Net.Connecting, true))
        assertEquals(Front.Unreachable, front(Net.Unreachable, true))
        // Its token was refused.
        assertEquals(Front.Connect, front(Net.Disconnected("Refused", true), false))
        for (state in listOf(Net.Connected, Net.Offline, Net.Back)) assertEquals(Front.Session, front(state, null))
    }
}
