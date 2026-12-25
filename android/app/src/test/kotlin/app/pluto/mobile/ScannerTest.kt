package app.pluto.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

private const val LINK = "http://192.168.1.4:3773/pair#token=PAIRCODE7Q2X"
private const val WRONG = "This is not a Pluto pairing code."

class ScannerTest {
    // Android's side: whether the camera runs, and what it sees.
    private class Phone(var camera: Boolean = true) : Camera {
        var starts = 0
        var running = false
        var sees: (String) -> Unit = {}
        var breaks: () -> Unit = {}

        override fun present() = camera

        override fun start(read: (String) -> Unit, failed: () -> Unit) {
            assertFalse("started twice", running)
            running = true
            starts++
            sees = read
            breaks = failed
        }

        override fun stop() {
            running = false
        }
    }

    // The scanner over the phone, and what came of it. What a code says is
    // judged by the core (`session/pairing.rs`), whose words these are.
    private class Screen(val phone: Phone = Phone()) {
        var questions = 0
        val paired = mutableListOf<String>()
        val read = mutableListOf<String>()
        var scan: Scan? = null
        val scanner = Scanner(
            phone,
            ask = { questions++ },
            accept = {
                read += it
                if (it == LINK) {
                    // The camera is not left on for whoever takes the link.
                    paired += it
                    null
                } else {
                    WRONG
                }
            },
            show = { scan = it },
        )
    }

    @Test
    fun theCameraIsAskedForWhenTheScannerOpens() {
        val screen = Screen()
        assertEquals(0, screen.questions)
        screen.scanner.shown(allowed = false)
        assertEquals(1, screen.questions)
        assertEquals(Scan.Asking, screen.scan)
        assertFalse(screen.phone.running)
        screen.scanner.answered(true)
        assertEquals(Scan.Looking(), screen.scan)
        assertTrue(screen.phone.running)
        // Allowed before: no question.
        val again = Screen()
        again.scanner.shown(allowed = true)
        assertEquals(0, again.questions)
        assertTrue(again.phone.running)
    }

    @Test
    fun refusedTheScannerSaysSoAndAsksOnlyWhenPressed() {
        val screen = Screen()
        screen.scanner.shown(allowed = false)
        // Android's question may hide the app: no second one.
        screen.scanner.hidden()
        screen.scanner.shown(allowed = false)
        assertEquals(1, screen.questions)
        screen.scanner.answered(false)
        assertEquals(Scan.Refused, screen.scan)
        assertEquals(0, screen.phone.starts)
        // Back from elsewhere: still refused, and not asked again.
        screen.scanner.hidden()
        screen.scanner.shown(allowed = false)
        assertEquals(Scan.Refused, screen.scan)
        assertEquals(1, screen.questions)
        // Two presses, one question.
        screen.scanner.askAgain()
        screen.scanner.askAgain()
        assertEquals(2, screen.questions)
        screen.scanner.answered(false)
        assertEquals(Scan.Refused, screen.scan)
        // Allowed in Android's settings meanwhile.
        screen.scanner.hidden()
        screen.scanner.shown(allowed = true)
        assertEquals(Scan.Looking(), screen.scan)
        assertTrue(screen.phone.running)
    }

    @Test
    fun aPhoneWithoutACameraIsNotAskedForIt() {
        val screen = Screen(Phone(camera = false))
        screen.scanner.shown(allowed = false)
        assertEquals(Scan.NoCamera, screen.scan)
        assertEquals(0, screen.questions)
        assertEquals(0, screen.phone.starts)
    }

    @Test
    fun aCameraThatFailsIsLetGoAndTriedAgainOnReturn() {
        val screen = Screen()
        screen.scanner.shown(allowed = true)
        screen.phone.breaks()
        assertEquals(Scan.NoCamera, screen.scan)
        assertFalse(screen.phone.running)
        screen.scanner.hidden()
        screen.scanner.shown(allowed = true)
        assertEquals(Scan.Looking(), screen.scan)
        assertTrue(screen.phone.running)
    }

    @Test
    fun theCameraStopsWhenTheAppIsHiddenAndWhenTheScannerCloses() {
        val screen = Screen()
        screen.scanner.shown(allowed = true)
        screen.scanner.hidden()
        assertFalse(screen.phone.running)
        // A picture that was on its way.
        screen.phone.sees(LINK)
        assertEquals(emptyList<String>(), screen.read)
        screen.scanner.shown(allowed = true)
        assertTrue(screen.phone.running)
        screen.scanner.close()
        assertFalse(screen.phone.running)
        screen.phone.sees(LINK)
        screen.phone.breaks()
        assertEquals(emptyList<String>(), screen.read)
        assertEquals(Scan.Looking(), screen.scan)
        // Closed for good, whatever Android still tells.
        screen.scanner.answered(true)
        screen.scanner.shown(allowed = true)
        screen.scanner.askAgain()
        assertEquals(2, screen.phone.starts)
        assertEquals(0, screen.questions)
    }

    @Test
    fun anAnswerThatComesWhileHiddenStartsNothing() {
        val screen = Screen()
        screen.scanner.shown(allowed = false)
        screen.scanner.hidden()
        screen.scanner.answered(true)
        assertEquals(0, screen.phone.starts)
        screen.scanner.shown(allowed = true)
        assertTrue(screen.phone.running)
    }

    @Test
    fun aCodeReadTwicePairsOnceAndLetsTheCameraGo() {
        val screen = Screen()
        screen.scanner.shown(allowed = true)
        screen.phone.sees(LINK)
        assertFalse(screen.phone.running)
        screen.phone.sees(LINK)
        assertEquals(listOf(LINK), screen.paired)
        assertEquals(1, screen.phone.starts)
    }

    @Test
    fun anotherCodeIsRefusedInWordsAndTheScannerGoesOn() {
        val screen = Screen()
        screen.scanner.shown(allowed = true)
        val others = listOf(
            "https://shop.example/",
            "Hello, world",
            "pluto://thread/7",
            "http://192.168.1.4:3773/pair#token=",
            "A".repeat(4_000),
        )
        for (other in others) {
            screen.phone.sees(other)
            assertEquals(Scan.Looking(WRONG), screen.scan)
            assertTrue(screen.phone.running)
        }
        assertEquals(emptyList<String>(), screen.paired)
        screen.phone.sees(LINK)
        assertEquals(listOf(LINK), screen.paired)
        assertFalse(screen.phone.running)
    }
}
