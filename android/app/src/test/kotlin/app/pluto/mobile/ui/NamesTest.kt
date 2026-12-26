package app.pluto.mobile.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

// A screen reader says a control by its text. One that shows none (an icon, a switch, an image) has
// a `name`: this reads the sources of the screens for those that have neither.
class NamesTest {
    // What makes a part of the screen a control.
    private val control = Regex("""\.(tap|clickable|combinedClickable|toggleable|selectable)\s*(?=[({])""")

    // What shows a text.
    private val text = Regex("""\b(T|BasicText)\s*\(""")

    // The controls of `source` without a text or a name, by their line.
    private fun nameless(source: String): List<Int> {
        val code = withoutTexts(source)
        val found = control.findAll(code).filterNot { code.substring(0, it.range.first).endsWith("fun Modifier") }
        return found.filterNot { hasName(code, it.range.last + 1) || showsText(code, it.range.first) }
            .map { code.substring(0, it.range.first).count { c -> c == '\n' } + 1 }
            .toList()
    }

    private fun hasName(code: String, arguments: Int) =
        code[arguments] == '(' && Regex("""\bname\s*=""").containsMatchIn(code.substring(arguments, end(code, arguments)))

    // Whether the element whose modifier is at `at` shows a text: in its arguments, or its content.
    private fun showsText(code: String, at: Int): Boolean {
        var open = at
        do {
            open = opening(code, open) ?: return false
        } while (!Regex("""\b[A-Z]\w*$""").containsMatchIn(code.substring(maxOf(0, open - 40), open)))
        var last = end(code, open)
        val content = last + 1 + code.drop(last + 1).takeWhile { it.isWhitespace() }.length
        if (code.getOrNull(content) == '{') last = end(code, content)
        return text.containsMatchIn(code.substring(open, last))
    }

    // The parenthesis around `at`; none when it is in a block of its own.
    private fun opening(code: String, at: Int): Int? {
        var depth = 0
        for (i in at - 1 downTo 0) {
            when (code[i]) {
                ')', '}' -> depth++
                '(', '{' -> if (depth-- == 0) return i.takeIf { code[i] == '(' }
            }
        }
        return null
    }

    // Where what opens at `at` ends.
    private fun end(code: String, at: Int): Int {
        var depth = 0
        for (i in at until code.length) {
            when (code[i]) {
                '(', '{' -> depth++
                ')', '}' -> if (--depth == 0) return i
            }
        }
        return code.length
    }

    // `source` with its comments and its texts blank, each line in its place.
    private fun withoutTexts(source: String): String {
        val quoted = "\"\"\"[\\s\\S]*?\"\"\"|\"(?:\\\\.|\\$\\{[^}]*\\}|[^\"\\\\])*\"|'(?:\\\\.|[^'\\\\])+'"
        return Regex("//[^\n]*|/\\*[\\s\\S]*?\\*/|$quoted").replace(source) { found ->
            found.value.map { if (it == '\n') '\n' else ' ' }.joinToString("")
        }
    }

    @Test
    fun aControlWithoutATextIsFound() {
        val source = """
            // An icon alone .tap { }
            Box(Modifier.size(44.dp).tap(label = "Copy (all)") { copy() }) { Icon("copy") }
            Box(Modifier.then(if (on) Modifier.tap { open("${'$'}{item("a")}") } else Modifier)) { Icon("eye") }
            Row(Modifier.tap(onClick = onClick), content = content)
            Row(Modifier.tap(onClick = onClick)) { Icon("eye"); T("See", 14f) }
            Box(Modifier.tap(name = "Copy", onClick = copy)) { Icon("copy") }
            Box(Modifier.size(4.dp)) { Column { Box(Modifier.tap { copy() }) } ; T("beside", 14f) }
        """.trimIndent()
        assertEquals(listOf(2, 3, 4, 7), nameless(source))
    }

    @Test
    fun everyControlHasATextOrAName() {
        val screens = File("src/main/kotlin").walk().filter { it.extension == "kt" }.toList()
        assertTrue("the sources are read", screens.size > 20)
        val nameless = screens.flatMap { file -> nameless(file.readText()).map { "${file.name}:$it" } }
        assertEquals("controls without a text or a name", emptyList<String>(), nameless.sorted())
    }
}
