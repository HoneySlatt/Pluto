package app.pluto.mobile.ui

// What asks the user something takes no tap before it was there to be read,
// as on the desktop (`request_wait.rs`). A request comes, or moves, under the
// finger at any moment: the one before it was answered here or elsewhere,
// another thread opened, a sheet went away. The second tap of a double tap
// would answer what nobody read. The cards of a thread move together, so they
// wait together: from the moment what they ask changes, or shows again, for
// `WAIT_MS`, and until no finger is down. A tap made before that is dropped, a
// screen reader's too. Only the fields to write in stay open.

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import app.pluto.core.QuestionCard
import app.pluto.core.ThreadView
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first

/** Longer than the two taps of a double tap are apart, and too short to be in the way of who reads (ADR-0125). */
const val WAIT_MS = 600L

/** One wait, for one state of the requests on screen. `touched` tells whether a finger is down. */
class RequestWait(
    private val touched: StateFlow<Boolean>,
    private val pause: suspend (Long) -> Unit = { delay(it) },
) {
    /** The requests take a tap. It changes once, which draws them once. */
    var ready by mutableStateOf(false)
        private set

    /** Waits for the requests to be read; cancelled when others take their place. */
    suspend fun read() {
        pause(WAIT_MS)
        // A control asks whether it is enabled when the finger leaves it.
        touched.first { !it }
        ready = true
    }
}

/** Whether the cards that ask `asked` take a tap; none do while it is null. */
@Composable
fun requestsReady(asked: Any?, touched: StateFlow<Boolean>): Boolean {
    val wait = remember(asked) { RequestWait(touched) }
    LaunchedEffect(wait) { if (asked != null) wait.read() }
    return wait.ready
}

/**
 * What the cards of `thread` ask, all that there is to read before an answer; null without a card.
 * It stays equal to itself as the thread goes on, as an answer is prepared or as one leaves.
 */
fun asked(thread: String, view: ThreadView): Any? {
    val questions = view.questions.map(::unanswered)
    val secrets = view.secrets.map { it.copy(ready = false, busy = false, error = null) }
    val requests = view.requests.map {
        it.copy(withConversation = false, outline = null, busy = false, error = null)
    }
    val cards = listOf(view.approvals, questions, secrets, requests)
    if (cards.all { it.isEmpty() }) return null
    // These stand under the cards, and move them.
    val under = listOf(view.subagent, view.waits)
    return Triple(thread, cards, under)
}

private fun unanswered(card: QuestionCard) = card.copy(
    questions = card.questions.map { question ->
        question.copy(custom = "", options = question.options.map { it.copy(checked = false) })
    },
    ready = false,
    answered = 0u,
)

/** Follows the fingers on what it holds, which it leaves alone. */
fun Modifier.follows(touched: MutableStateFlow<Boolean>): Modifier = pointerInput(touched) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            touched.value = event.changes.any { it.pressed }
        }
    }
}

/** What has no disabled look of its own fades a little while it waits. */
fun Modifier.waiting(ready: Boolean): Modifier = if (ready) this else alpha(.7f)
