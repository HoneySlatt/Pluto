package app.pluto.mobile.ui

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

private const val LINK = "http://192.168.1.4:3773/pair#token=PAIRCODE7Q2X"

class PastedTest {
    // `text` put where `field` has its cursor or its selection.
    private fun put(field: TextFieldValue, text: String): TextFieldValue {
        val start = field.selection.min
        val whole = field.text.replaceRange(start, field.selection.max, text)
        return TextFieldValue(whole, TextRange(start + text.length))
    }

    // The address field starts with `http://`: a press held on it selects a
    // part of it, whose rest would otherwise be read as the end of the code.
    @Test
    fun aLinkIsPastedWholeWhereverItGoes() {
        val start = "http://"
        val selections = listOf(
            TextRange(7),
            TextRange(0),
            TextRange(4),
            // The word under the finger, all, and all from its end.
            TextRange(0, 4),
            TextRange(0, 7),
            TextRange(7, 0),
        )
        for (selection in selections) {
            val field = TextFieldValue(start, selection)
            assertEquals("$selection", LINK, pasted(field, put(field, LINK)))
        }
        val empty = TextFieldValue("")
        assertEquals(LINK, pasted(empty, put(empty, LINK)))
        // A keyboard that pastes in place of the word it was composing.
        val composing = TextFieldValue("http", TextRange(4), TextRange(0, 4))
        assertEquals(LINK, pasted(composing, TextFieldValue(LINK, TextRange(LINK.length))))
    }

    // A session's token has 608 letters, and a link another of the same length.
    @Test
    fun aLinkIsPastedOverALongerTextOrOneLikeIt() {
        val other = LINK.replace("7Q2X", "7Q2Y")
        for (text in listOf("x".repeat(608), other, LINK + "x", "x".repeat(LINK.length))) {
            for (selection in listOf(TextRange(0, text.length), TextRange(text.length, 0))) {
                val field = TextFieldValue(text, selection)
                assertEquals("over ${text.length} letters", LINK, pasted(field, put(field, LINK)))
            }
        }
        // Over the end of an address.
        val address = "http://" + "x".repeat(200)
        val end = TextFieldValue(address, TextRange(7, address.length))
        assertEquals(LINK, pasted(end, put(end, LINK)))
        // Over a longer one that the keyboard was composing.
        val composing = TextFieldValue(address, TextRange(address.length), TextRange(0, address.length))
        assertEquals(LINK, pasted(composing, TextFieldValue(LINK, TextRange(LINK.length))))
    }

    @Test
    fun aLetterTypedOverASelectionIsNotPasted() {
        for (selection in listOf(TextRange(0, LINK.length), TextRange(LINK.length - 4, LINK.length), TextRange(3, 5))) {
            val field = TextFieldValue(LINK, selection)
            assertNull("$selection", pasted(field, put(field, "A")))
            assertNull("$selection", pasted(field, put(field, "")))
        }
        // The keyboard puts a letter in the middle of what it composes, or takes one from it.
        val composing = TextFieldValue(LINK, TextRange(40), TextRange(0, LINK.length))
        assertNull(pasted(composing, put(composing, "A")))
        assertNull(pasted(composing, TextFieldValue(LINK.removeRange(39, 40), TextRange(39))))
        // It may leave the cursor at the end of the word.
        assertNull(pasted(composing, TextFieldValue(LINK.replaceRange(40, 40, "A"), TextRange(LINK.length + 1))))
    }

    // Else a link typed by hand would be taken at the first letter of its code.
    @Test
    fun whatIsTypedIsNotPasted() {
        var field = TextFieldValue("")
        for (letter in LINK) {
            val next = put(field, letter.toString())
            assertNull("$letter", pasted(field, next))
            // The same from a keyboard that composes the whole.
            val composed = field.copy(composition = TextRange(0, field.text.length).takeUnless { it.collapsed })
            assertNull("$letter", pasted(composed, next))
            field = next
        }
        // Erased, all at once too, and the cursor moved or the text selected.
        assertNull(pasted(field, TextFieldValue(LINK.dropLast(1), TextRange(LINK.length - 1))))
        assertNull(pasted(field, TextFieldValue("")))
        assertNull(pasted(field.copy(selection = TextRange(0)), field))
        assertNull(pasted(field, field.copy(selection = TextRange(0, LINK.length))))
    }
}
