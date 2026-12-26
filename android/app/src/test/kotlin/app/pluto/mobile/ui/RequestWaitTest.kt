package app.pluto.mobile.ui

import app.pluto.core.AnswerOption
import app.pluto.core.ApprovalCard
import app.pluto.core.ApprovalChoice
import app.pluto.core.QuestionCard
import app.pluto.core.QuestionView
import app.pluto.core.RequestCard
import app.pluto.core.SecretCard
import app.pluto.core.SecretField
import app.pluto.core.SubagentCard
import app.pluto.core.TextPart
import app.pluto.core.ThreadView
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RequestWaitTest {
    // The clock of a wait, moved by hand.
    private class Clock {
        private var now = 0L
        private val pauses = mutableListOf<Pair<Long, CompletableDeferred<Unit>>>()

        suspend fun pause(length: Long) {
            val end = CompletableDeferred<Unit>()
            pauses += now + length to end
            end.await()
        }

        fun pass(length: Long) {
            now += length
            pauses.filter { (end, _) -> end <= now }.forEach { (_, pause) -> pause.complete(Unit) }
        }
    }

    private val clock = Clock()
    private val touched = MutableStateFlow(false)
    private val scope = CoroutineScope(Dispatchers.Unconfined)
    private val wait = RequestWait(touched, clock::pause)

    @Test
    fun aRequestTakesATapOnceItWasThereLongEnough() {
        scope.launch { wait.read() }
        assertFalse(wait.ready)
        clock.pass(599)
        assertFalse(wait.ready)
        clock.pass(1)
        assertTrue(wait.ready)
    }

    // The control answers when the finger leaves it: the tap would be one made before.
    @Test
    fun aFingerDownSinceBeforeAnswersNothing() {
        scope.launch { wait.read() }
        clock.pass(300)
        touched.value = true
        clock.pass(1_000)
        assertFalse(wait.ready)
        touched.value = false
        assertTrue(wait.ready)
        // The next tap is an answer.
        touched.value = true
        assertTrue(wait.ready)
    }

    @Test
    fun aRequestThatLeftIsNeverRead() {
        val reading = scope.launch { wait.read() }
        clock.pass(300)
        reading.cancel()
        clock.pass(1_000)
        assertFalse(wait.ready)
    }

    private val run = ApprovalCard(
        requestId = "r1", label = "Command", app = null, detail = listOf(TextPart("make", false)), code = true,
        hooks = emptyList(), reason = emptyList(), why = null, gone = null, warnings = emptyList(),
        pair = listOf(ApprovalChoice("accept", "Approve")), rest = emptyList(),
    )
    private val which = QuestionCard(
        requestId = "q",
        questions = listOf(
            QuestionView(
                id = "one", title = "Which one?", multi = false, hint = null,
                options = listOf(AnswerOption("a", "A", null, null, false)),
                customAllowed = true, custom = "", literal = false,
            ),
        ),
        unreadable = null, gone = null, dismissible = true, ready = false, needed = 1u, answered = 0u,
    )
    private val key = SecretCard(
        id = "s", label = "Key", reason = null, page = null,
        fields = listOf(SecretField("value", null, "Paste the secret", true)),
        unreadable = null, privacy = "The agent never sees it.", ready = false, busy = false, error = null,
    )
    private val report = RequestCard(
        id = "f", asks = "Codex asks", title = "Send this report?", text = "", rows = emptyList(),
        conversation = "Its texts go too", withConversation = false, outline = null, limit = null,
        canSend = true, decline = "Don't send", busy = false, error = null,
    )
    private val thread = ThreadView(
        listed = true, title = "Demo", chat = false, day = "", modelLabel = "GPT", project = null, branch = null,
        worktree = false, items = emptyList(), sending = emptyList(), approvals = listOf(run), questions = listOf(which),
        secrets = listOf(key), requests = listOf(report), subagent = null, waits = emptyList(), loaded = true,
        failure = null, launching = false, gone = false, partial = false, loadingHistory = false, historyError = null,
        online = true, running = true,
    )

    // What a request asks is read once: neither the thread that goes on nor the answer in hand makes it wait again.
    @Test
    fun aRequestThatWasReadWaitsNoMore() {
        val picked = which.questions[0].copy(options = listOf(AnswerOption("a", "A", null, null, true)))
        val typed = which.questions[0].copy(custom = "Another")
        val same = listOf(
            thread.copy(running = false, title = "Demo again"),
            thread.copy(online = false),
            thread.copy(questions = listOf(which.copy(questions = listOf(picked), ready = true, answered = 1u))),
            thread.copy(questions = listOf(which.copy(questions = listOf(typed)))),
            thread.copy(secrets = listOf(key.copy(ready = true))),
            thread.copy(secrets = listOf(key.copy(busy = true))),
            thread.copy(requests = listOf(report.copy(withConversation = true, outline = "2 messages"))),
        )
        for (view in same) assertEquals(asked("t", thread), asked("t", view))
    }

    @Test
    fun whateverBringsARequestMakesItWait() {
        val other = run.copy(requestId = "r2", detail = listOf(TextPart("rm -rf build", false)))
        val two = thread.copy(approvals = listOf(run, other))
        assertNotEquals("the one before ended", asked("t", two), asked("t", two.copy(approvals = listOf(other))))
        assertNotEquals("the list was reordered", asked("t", two), asked("t", two.copy(approvals = listOf(other, run))))
        assertNotEquals("another thread", asked("t", thread), asked("u", thread))
        val changed = listOf(
            thread.copy(approvals = listOf(run.copy(detail = other.detail))),
            thread.copy(questions = emptyList()),
            thread.copy(secrets = emptyList()),
            thread.copy(requests = emptyList()),
            thread.copy(subagent = SubagentCard("s", "Tests", false)),
            thread.copy(waits = listOf("Open the link")),
        )
        for (view in changed) assertNotEquals(asked("t", thread), asked("t", view))
    }

    @Test
    fun aThreadThatAsksNothingWaitsForNothing() {
        val quiet = thread.copy(approvals = emptyList(), questions = emptyList(), secrets = emptyList(), requests = emptyList())
        assertNull(asked("t", quiet))
        assertNull(asked("t", quiet.copy(subagent = SubagentCard("s", "Tests", false))))
    }
}
