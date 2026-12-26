package app.pluto.mobile.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

// Every control that answers a request takes a tap once the request was there to be read
// (`RequestWait.kt`), whatever its card: this reads the sources of the screens for those that do not.
class AnswerTapsTest {
    // What answers, or prepares an answer, but for what is typed.
    private val answer = Regex(
        """core\.(respond|pickAnswer|dismissQuestion|submitAnswers|answerSecret|answerRequest|includeConversation|answerUsageAccess)\(|openUri\(page\.""",
    )
    private val control = Regex("""\b(Btn|Toggle)\(|\.tap\(""")
    // `card.ready` is something else: the answer is complete.
    private val waits = Regex("""(?<!\.)\b(taps|ready)\b""")

    // The answers of `source` whose control does not wait, by their line. One written before
    // any control counts too: nothing tells what calls it.
    private fun early(source: String): List<Int> = answer.findAll(source)
        .filterNot { call ->
            val of = control.findAll(source.substring(0, call.range.first)).lastOrNull()
            of != null && waits.containsMatchIn(source.substring(of.range.first, call.range.first))
        }
        .map { call -> source.substring(0, call.range.first).count { it == '\n' } + 1 }
        .toList()

    @Test
    fun aControlThatAnswersAtOnceIsFound() {
        val source = """
            val answer = { core.answerUsageAccess(answers) }
            Btn("Decline", enabled = enabled) { core.answerSecret(thread, card.id, false) }
            Btn("Decline", enabled = taps) { core.answerSecret(thread, card.id, false) }
            Btn("Save", enabled = enabled && card.ready) { core.answerSecret(thread, card.id, true) }
            Row(Modifier.tap(enabled = taps) { core.pickAnswer(thread, id, option) }) { T(option) }
            Column(Modifier.tap(label = "Open") { links.openUri(page.href) }) { T(page.host) }
        """.trimIndent()
        assertEquals(listOf(1, 2, 4, 6), early(source))
    }

    @Test
    fun everyAnswerWaits() {
        val screens = File("src/main/kotlin").walk().filter { it.extension == "kt" }.associate { it.name to it.readText() }
        val answers = screens.values.sumOf { answer.findAll(it).count() }
        assertTrue("the answers are found: $answers", answers >= 12)
        val early = screens.flatMap { (name, source) -> early(source).map { "$name:$it" } }
        assertEquals("answers that a second tap may give unread", emptyList<String>(), early.sorted())
    }
}
