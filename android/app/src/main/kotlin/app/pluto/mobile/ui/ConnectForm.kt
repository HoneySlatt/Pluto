package app.pluto.mobile.ui

// What the connection screen holds, and what becomes of each text that comes
// into its fields: typed, pasted, scanned or put back by the app. A pairing
// link is taken as one whatever way it comes: its address shows as the
// server's; its code shows nowhere, is saved nowhere and never stands for a
// token. Everything here runs on the main thread; `Connect.kt` draws it.

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.input.TextFieldValue
import app.pluto.core.Pairing
import app.pluto.core.Scanned
import app.pluto.core.checkAddress
import app.pluto.core.scanned

// What a press on Connect sends.
sealed interface Way {
    class Link(val pairing: Pairing) : Way

    class Token(val address: String, val token: String) : Way
}

// What an `Authorization: Bearer` header may carry (RFC 6750). No link is made
// of these alone, not even one that the core does not recognise.
private val TOKEN = Regex("[A-Za-z0-9._~+/-]+=*")

// What links add to an address, their code included, is in its query or in its
// fragment.
private fun addressIn(text: String) = text.takeWhile { it != '?' && it != '#' }

// `read` says what a text holds, `check` why an address is not one.
class ConnectForm(
    server: String,
    private val read: (String) -> Scanned = ::scanned,
    private val check: (String) -> String? = ::checkAddress,
) {
    var server by mutableStateOf(server)
        private set
    var token by mutableStateOf("")
        private set

    // The pairing link to connect with, in place of a token.
    var pairing by mutableStateOf<Pairing?>(null)
        private set

    // Not tried yet: the last failure was another code's.
    var fresh by mutableStateOf(false)
        private set

    // What is wrong, and whether it is with the address.
    var problem by mutableStateOf<Pair<String, Boolean>?>(null)
        private set

    // A link's code is on its way to its server.
    private var sending = false

    fun typeServer(text: String) {
        server = text
        // The code goes nowhere but to its own address.
        pairing = null
        problem = null
    }

    fun typeToken(text: String) {
        token = text
        problem = null
    }

    fun dropLink() {
        pairing = null
    }

    // Takes the pairing link in `text`. True too when it holds a code that
    // serves here for nothing, which no field may show.
    fun take(text: String): Boolean = when (val said = read(text)) {
        is Scanned.Link -> {
            take(said.pairing)
            true
        }
        is Scanned.Refused -> {
            if (said.secret) problem = said.why to true
            said.secret
        }
    }

    private fun take(link: Pairing) {
        pairing = link
        server = link.address()
        token = ""
        fresh = true
        problem = null
    }

    // The same for a code that the camera read: null once taken, else why not.
    fun scan(text: String): String? = when (val said = read(text)) {
        is Scanned.Link -> {
            take(said.pairing)
            null
        }
        is Scanned.Refused -> said.why
    }

    // Reads both fields, once what was put in one is whole. A link typed by
    // hand is one from the first letter of its code: it is read when its field
    // is left, or when Connect is pressed. True when a field held a code.
    fun settle(): Boolean {
        if (take(server)) {
            server = addressIn(server)
            return true
        }
        if (take(token)) {
            token = ""
            return true
        }
        server = addressIn(server)
        return false
    }

    // What a press on Connect sends. Null for nothing: a code is on its way, a
    // link was just found, whose address shows first, or `problem` says why.
    fun submit(): Way? {
        if (sending || settle()) return null
        pairing?.let {
            problem = null
            return Way.Link(it)
        }
        fresh = false
        val address = server.trim()
        val secret = token.trim()
        val wrong = check(address)
        problem = when {
            (wrong != null && "://" !in address) || address == "http://" ->
                "Enter the server’s address, like http://192.168.1.20:3774." to true
            wrong != null -> wrong to true
            secret.isEmpty() -> "Paste the session token." to false
            !TOKEN.matches(secret) -> "This is not a session token." to false
            else -> null
        }
        if (problem != null) return null
        token = ""
        return Way.Token(address, secret)
    }

    // Whether the code of a link may go now. One at a time: the session would
    // drop the token that the first is about to bring.
    fun start(): Boolean {
        if (sending) return false
        sending = true
        return true
    }

    // The code of `link` came to its end, with a session's token or without.
    fun ended(link: Pairing, secret: String?) {
        sending = false
        fresh = false
        // Neither used nor refused, it serves again.
        if (pairing !== link || !link.spent()) return
        pairing = null
        // The token stays for another try, if the connection fails after all.
        if (secret != null && !take(secret)) token = secret
    }

    companion object {
        // Android writes a screen's saved state outside the app.
        val Saver: Saver<ConnectForm, String> = Saver(save = { addressIn(it.server) }, restore = { ConnectForm(it) })
    }
}

// The text that came in a field in one go, as a paste does and typing does
// not: from where the cursor was, or what it had selected, to where it is.
fun pasted(before: TextFieldValue, now: TextFieldValue): String? {
    // A keyboard also replaces the word that it was composing.
    val from = minOf(before.selection.min, before.composition?.min ?: Int.MAX_VALUE)
    val to = now.selection.max
    if (now.text == before.text || to <= from) return null
    val came = now.text.substring(from, to)
    // It puts that word back with each letter typed.
    val word = if (before.selection.collapsed) maxOf(before.selection.max, before.composition?.max ?: 0) else from
    val back = before.text.substring(from, word)
    val start = came.commonPrefixWith(back).length
    val end = came.drop(start).commonSuffixWith(back.drop(start)).length
    return came.takeIf { it.length - start - end > 1 }
}

// Where a field's edit goes: a pasted text to `onPaste`, which may take it for
// itself, else the whole text to `onValue`. `onWhole` once nothing more is to
// come, as after a paste.
fun edited(
    before: TextFieldValue,
    now: TextFieldValue,
    onPaste: (String) -> Boolean,
    onValue: (String) -> Unit,
    onWhole: () -> Unit,
) {
    if (now.text == before.text) return
    val came = pasted(before, now)
    if (came != null) {
        // Without a scheme, it goes on from what is before it: `http://`, or
        // the beginning of a link.
        val text = if ("://" in came) came else now.text.substring(0, now.selection.max)
        if (onPaste(text)) return
    }
    onValue(now.text)
    if (came != null) onWhole()
}
