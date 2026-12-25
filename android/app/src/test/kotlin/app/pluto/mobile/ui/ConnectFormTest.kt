package app.pluto.mobile.ui

import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import app.pluto.core.NoHandle
import app.pluto.core.Pairing
import app.pluto.core.Scanned
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

private const val CODE = "PAIRCODE7Q2X"
private const val ADDRESS = "http://192.168.1.4:3773"
private const val LINK = "$ADDRESS/pair#token=$CODE"

// Its code would cross a public network in clear.
private const val PUBLIC = "http://box.example.org/pair#token=$CODE"

// What the core does not take for a link, though it holds a code: there is no
// such port.
private const val UNREAD = "http://192.168.1.4:99999/pair#token=$CODE"
private const val OTHER = "http://10.0.0.9:3773"

// A session's token is two parts in Base64, 608 letters in all.
private val TOKEN = "eyJ2IjoxLCJraW5kIjoi".repeat(27) + "." + "aZ_-0".repeat(13) + "Zq"

private class FakeLink(private val address: String, val code: String) : Pairing(NoHandle) {
    var used = false

    override fun address() = address

    override fun spent() = used
}

// The core reads texts and addresses in Rust, which does not run in these
// tests: its rules, for the texts above.
private val WRITTEN = Regex("""(?:(https?)://)?([\w.]+(?::\d{1,4})?)/pair/?#token=(\w+)""")

private fun read(text: String): Scanned {
    val (scheme, host, code) = WRITTEN.find(text)?.destructured
        ?: return Scanned.Refused("This is not a Pluto pairing code.", false)
    if (host == "box.example.org") return Scanned.Refused("Use HTTPS", true)
    return Scanned.Link(FakeLink("${scheme.ifEmpty { "https" }}://$host", code))
}

private fun check(address: String): String? =
    if (Regex("""https?://[\w.]+(:\d{1,4})?/?""").matches(address)) null else "Enter a valid server URL"

private class Screen(server: String = "http://") {
    val form = ConnectForm(server, ::read, ::check)
    val server = Field({ form.server }, form::typeServer)
    val token = Field({ form.token }, form::typeToken)

    // As `Inbox`: the cursor is the field's own, the text is the form's.
    inner class Field(private val value: () -> String, private val type: (String) -> Unit) {
        private var edit = TextFieldValue(value())

        fun select(selection: TextRange) {
            edit = TextFieldValue(value(), selection)
        }

        fun selectAll() = select(TextRange(0, value().length))

        fun put(text: String) {
            val before = edit.copy(text = value())
            val start = before.selection.min
            val whole = before.text.replaceRange(start, before.selection.max, text)
            edit = TextFieldValue(whole, TextRange(start + text.length))
            edited(before, edit, form::take, type) { form.settle() }
        }

        fun type(text: String) = text.forEach { put(it.toString()) }

        fun leave() {
            form.settle()
        }
    }

    fun saved(): String? = with(ConnectForm.Saver) { SaverScope { true }.save(form) }

    // What the screen shows and what Android saves of it.
    fun texts() = listOf(form.server, form.token, form.problem?.first, saved()).joinToString("\n")

    fun assertTaken(what: String, address: String = ADDRESS) {
        val link = form.pairing as FakeLink?
        assertEquals(what, listOf(address, CODE, address, "", null), listOf(link?.address(), link?.code, form.server, form.token, form.problem))
        assertFalse(what, CODE in texts())
    }

    fun press(): Pairing = (form.submit() as Way.Link).pairing
}

private fun bothFields(server: String = "http://", test: (String, Screen, Screen.Field) -> Unit) {
    Screen(server).let { test("Server", it, it.server) }
    Screen(server).let { test("Token", it, it.token) }
}

class ConnectFormTest {
    @Test
    fun aLinkIsTakenWhateverItIsPastedOver() {
        for (old in listOf("", "http://", OTHER, TOKEN, "x".repeat(LINK.length))) {
            for (text in listOf(LINK, "$ADDRESS/pair/#token=$CODE", "Pair here: $LINK", "$LINK see you")) {
                bothFields { name, screen, field ->
                    if (name == "Server") screen.form.typeServer(old) else screen.form.typeToken(old)
                    field.selectAll()
                    field.put(text)
                    screen.assertTaken("$text over ${old.length} letters in $name")
                }
            }
        }
    }

    // The field that starts with `http://` gives its scheme to an address that
    // has none, and the beginning of a link its address to a code.
    @Test
    fun aPasteThatEndsALinkIsReadWithItsBeginning() {
        val screen = Screen()
        screen.server.select(TextRange(7))
        screen.server.put(LINK.removePrefix("http://"))
        screen.assertTaken("the address")

        bothFields { name, typed, field ->
            field.selectAll()
            field.type("$ADDRESS/pair#token=")
            assertNull(name, typed.form.pairing)
            field.put(CODE)
            typed.assertTaken("the code in $name")
        }
    }

    @Test
    fun aLinkTypedByHandIsTakenOnceItsFieldIsLeft() = bothFields { name, screen, field ->
        field.selectAll()
        for (letter in LINK) {
            field.type(letter.toString())
            // Its code is not whole, but Android may save the screen now.
            assertNull(name, screen.form.pairing)
            assertFalse(name, "#" in screen.saved().orEmpty())
        }
        field.leave()
        screen.assertTaken(name)
    }

    @Test
    fun aLinkIsShownBeforeItIsSent() = bothFields(OTHER) { name, screen, field ->
        field.selectAll()
        field.type(LINK)
        // The first press finds the link, which leads elsewhere.
        assertNull(name, screen.form.submit())
        screen.assertTaken(name)
        assertEquals(name, ADDRESS, screen.press().address())
    }

    @Test
    fun aLinkIsNeverSentAsAToken() {
        val ways = mapOf<String, Screen.Field.(String) -> Unit>("pasted" to { put(it) }, "typed" to { type(it) })
        for (text in listOf(LINK, "Pair here: $LINK", PUBLIC, UNREAD, "t3code://pair?token=$CODE")) {
            for ((how, enter) in ways) {
                val screen = Screen(OTHER)
                screen.form.typeToken(TOKEN)
                screen.token.selectAll()
                screen.token.enter(text)
                // However many times Connect is pressed.
                repeat(3) {
                    val sent = (screen.form.submit() as? Way.Token)?.token.orEmpty()
                    assertFalse("$text, $how: $sent", CODE in sent)
                }
            }
        }
    }

    @Test
    fun aCodeThatServesForNothingStaysInNoField() = bothFields(OTHER) { name, screen, field ->
        // The field keeps what it had, and the screen says why.
        field.selectAll()
        field.put(PUBLIC)
        assertNull(name, screen.form.pairing)
        assertEquals(name, OTHER to "", screen.form.server to screen.form.token)
        assertEquals(name, "Use HTTPS" to true, screen.form.problem)
        assertFalse(name, CODE in screen.texts())
        // By hand.
        field.selectAll()
        field.type(PUBLIC)
        field.leave()
        assertEquals(name, "Use HTTPS" to true, screen.form.problem)
        assertFalse(name, CODE in screen.texts())
    }

    @Test
    fun noCodeShowsAsAnAddressOrIsSaved() {
        for (text in listOf(LINK, PUBLIC, UNREAD, "$ADDRESS/#token=$CODE", "t3code://pair?pairingUrl=http%3A%2F%2Fbox%2Fpair%23token%3D$CODE")) {
            val pasted = Screen(OTHER)
            pasted.server.selectAll()
            pasted.server.put(text)
            assertFalse(text, CODE in pasted.texts())

            val typed = Screen(OTHER)
            typed.server.selectAll()
            typed.server.type(text)
            assertFalse(text, CODE in typed.saved().orEmpty())
            typed.server.leave()
            assertFalse(text, CODE in typed.texts())
        }
        // An address is saved as it is.
        val screen = Screen()
        screen.server.select(TextRange(7))
        screen.server.type("10.0.0.9:3773")
        assertEquals(OTHER, screen.saved())
    }

    @Test
    fun aTokenThatIsPutBackIsReadAsAnyText() {
        val screen = Screen()
        assertNull(screen.form.scan(LINK))
        val link = screen.press() as FakeLink
        assertTrue(screen.form.start())
        link.used = true
        screen.form.ended(link, TOKEN)
        // The connection failed after all: the next press tries with it.
        assertEquals(listOf(null, ADDRESS, TOKEN), listOf(screen.form.pairing, screen.form.server, screen.form.token))
        // Another link takes its place.
        screen.token.selectAll()
        screen.token.put(LINK)
        screen.assertTaken("over the token put back")

        // A server may answer anything.
        val again = screen.press() as FakeLink
        assertTrue(screen.form.start())
        again.used = true
        screen.form.ended(again, "$OTHER/pair#token=$CODE")
        screen.assertTaken("in place of a token", OTHER)
    }

    @Test
    fun aSecondPressLeavesTheCodeOnItsWayAlone() {
        val screen = Screen()
        assertNull(screen.form.scan(LINK))
        val link = screen.press() as FakeLink
        assertTrue(screen.form.start())
        assertNull("another press", screen.form.submit())
        assertFalse("another exchange", screen.form.start())
        assertSame(link, screen.form.pairing)
        // It never arrived: the same code serves again.
        screen.form.ended(link, null)
        assertSame(link, screen.form.pairing)
        assertSame(link, screen.press())
        assertTrue(screen.form.start())
        // The server refused it: only another one helps.
        link.used = true
        screen.form.ended(link, null)
        assertNull(screen.form.pairing)
        assertEquals("", screen.form.token)
        assertFalse(screen.form.fresh)
        // The next one may go.
        assertNull(screen.form.scan(LINK))
        screen.press()
        assertTrue(screen.form.start())
    }

    @Test
    fun anExchangeThatEndsLateLeavesTheNextLinkAlone() {
        val screen = Screen()
        assertNull(screen.form.scan(LINK))
        val link = screen.press() as FakeLink
        assertTrue(screen.form.start())
        // The address is typed over meanwhile, then another code is scanned.
        screen.server.selectAll()
        screen.server.type(OTHER)
        assertNull(screen.form.pairing)
        assertNull(screen.form.scan("$OTHER/pair#token=$CODE"))
        link.used = true
        screen.form.ended(link, TOKEN)
        screen.assertTaken("the next link", OTHER)
    }

    @Test
    fun anAddressAndATokenGoTogether() {
        fun wrong(server: String, token: String): Pair<String, Boolean>? {
            val screen = Screen(server)
            screen.form.typeToken(token)
            assertNull(screen.form.submit())
            return screen.form.problem
        }
        val enter = "Enter the server’s address, like http://192.168.1.20:3774." to true
        assertEquals(enter, wrong("http://", TOKEN))
        assertEquals(enter, wrong("nowhere at all", TOKEN))
        assertEquals("Enter a valid server URL" to true, wrong("ftp://10.0.0.9", TOKEN))
        assertEquals("Paste the session token." to false, wrong(OTHER, " "))
        assertEquals("This is not a session token." to false, wrong(OTHER, "two words"))

        val screen = Screen(" $OTHER ")
        screen.token.put(" $TOKEN\n")
        assertEquals(" $TOKEN\n", screen.form.token)
        val way = screen.form.submit() as Way.Token
        assertEquals(OTHER to TOKEN, way.address to way.token)
        assertEquals("" to null, screen.form.token to screen.form.problem)
    }
}
