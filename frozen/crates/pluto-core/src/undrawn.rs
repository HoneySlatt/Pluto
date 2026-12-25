//! What an approval asks to run, as it will run: a character that a screen
//! would not draw, or that reorders the text beside it, is shown by its name
//! (`ApprovalText.tsx`, `approvalTextParts` in `threadRequests.ts`).

use std::borrow::Cow;

const JOINER: char = '\u{200D}';
const TEXT_STYLE: char = '\u{FE0E}';
const EMOJI_STYLE: char = '\u{FE0F}';
const KEYCAP: char = '\u{20E3}';

/// The `HIDDEN_CHARACTERS` class (zero-width joiners are judged apart).
pub fn hidden(c: char) -> bool {
    let code = c as u32;
    (c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
        || matches!(
            code,
            0xAD | 0x34F
                | 0x61C
                | 0x115F
                | 0x1160
                | 0x17B4..=0x17B5
                | 0x180B..=0x180F
                | 0x200B
                | 0x200C
                | 0x200E..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x206F
                | 0x3164
                | 0xFE00..=0xFE0D
                | 0xFEFF
                | 0xFFA0
                | 0xFFF0..=0xFFFB
                | 0x1BCA0..=0x1BCA3
                | 0x1D173..=0x1D17A
                | 0xE0000..=0xE0FFF
        )
}

/// `\p{Extended_Pictographic}`, by its Unicode ranges.
pub fn pictographic(c: char) -> bool {
    matches!(c as u32,
        0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x2199 | 0x21A9..=0x21AA
        | 0x231A..=0x231B | 0x2328 | 0x2388 | 0x23CF | 0x23E9..=0x23F3 | 0x23F8..=0x23FA
        | 0x24C2 | 0x25AA..=0x25AB | 0x25B6 | 0x25C0 | 0x25FB..=0x25FE | 0x2600..=0x27BF
        | 0x2934..=0x2935 | 0x2B05..=0x2B07 | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55 | 0x3030
        | 0x303D | 0x3297 | 0x3299 | 0x1F000..=0x1FAFF)
}

/// `UNDRAWN`: control, format, separator and ignorable characters, but the
/// line feed and the tab, which show.
fn undrawn(c: char) -> bool {
    hidden(c)
        || matches!(c, '\r' | JOINER | TEXT_STYLE | EMOJI_STYLE)
        || matches!(
            c as u32,
            0x600..=0x605
                | 0x6DD
                | 0x70F
                | 0x890..=0x891
                | 0x8E2
                | 0x2028..=0x2029
                | 0x110BD
                | 0x110CD
                | 0x13430..=0x1343F
        )
}

fn is_skin_tone(c: Option<char>) -> bool {
    matches!(c, Some('\u{1F3FB}'..='\u{1F3FF}'))
}

/// An emoji, but a skin tone, which only colours the one before it.
fn is_picture(c: Option<char>) -> bool {
    c.is_some_and(pictographic) && !is_skin_tone(c)
}

/// `isInsideEmoji`: a joiner directly between two emoji, or a style directly
/// after an emoji or in a keycap, is part of what is drawn.
fn inside_emoji(before: &str, c: char, after: Option<char>) -> bool {
    let mut back = before.chars().rev();
    let last = back.next();
    match c {
        JOINER => {
            // The emoji before it may end in its style or its skin tone.
            let ends = last == Some(EMOJI_STYLE) || is_skin_tone(last);
            is_picture(after) && (is_picture(last) || ends && is_picture(back.next()))
        }
        EMOJI_STYLE if after == Some(KEYCAP) => {
            is_picture(last) || matches!(last, Some('0'..='9' | '#' | '*'))
        }
        TEXT_STYLE | EMOJI_STYLE => is_picture(last),
        _ => false,
    }
}

/// `text` in parts: as it is, or, with `true`, the names of characters next
/// to one another that would not show.
pub fn parts(text: &str) -> Vec<(Cow<'_, str>, bool)> {
    let mut parts: Vec<(Cow<str>, bool)> = Vec::new();
    // Where the text not yet in a part starts.
    let mut rest = 0;
    for (index, c) in text.char_indices().filter(|(_, c)| undrawn(*c)) {
        let next = index + c.len_utf8();
        if inside_emoji(&text[..index], c, text[next..].chars().next()) {
            continue;
        }
        let name = match c {
            '\r' => "\\r".to_owned(),
            '\u{8}' => "\\b".to_owned(),
            '\u{1B}' => "\\e".to_owned(),
            _ => format!("U+{:04X}", u32::from(c)),
        };
        if index > rest {
            parts.push((Cow::Borrowed(&text[rest..index]), false));
        }
        match parts.last_mut() {
            Some((names, true)) => names.to_mut().push_str(&name),
            _ => parts.push((Cow::Owned(name), true)),
        }
        rest = next;
    }
    if rest < text.len() {
        parts.push((Cow::Borrowed(&text[rest..]), false));
    }
    parts
}

/// `parts` of a command that someone reads to approve it: several empty lines in a row, which would
/// push what follows them out of sight, are named too.
pub fn command_parts(text: &str) -> Vec<(Cow<'_, str>, bool)> {
    let mut shown = Vec::new();
    // Where the text not yet in a part starts.
    let mut rest = 0;
    let (mut count, mut from, mut to) = (0, 0, 0);
    let mut start = 0;
    for line in text.split('\n').map(Some).chain([None]) {
        if let Some(line) = line.filter(|line| line.chars().all(blank)) {
            if count == 0 {
                from = start;
            }
            count += 1;
            to = start + line.len();
        } else {
            if count > 1 {
                shown.extend(parts(&text[rest..from]));
                shown.push((Cow::Owned(format!("{count} empty lines")), true));
                rest = to;
            }
            count = 0;
        }
        start += line.map_or(0, |line| line.len() + 1);
    }
    shown.extend(parts(&text[rest..]));
    shown
}

/// Whether `c` leaves its place empty on the screen, and has no name there.
fn blank(c: char) -> bool {
    // The braille cell without a dot is no space to Unicode.
    c == '\u{2800}' || c.is_whitespace() && !undrawn(c)
}

/// `text` with those names in it, for what is drawn in one colour.
pub fn named(text: &str) -> String {
    parts(text).into_iter().map(|(part, _)| part).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `parts` in one text, a run of names between brackets.
    fn bracketed(parts: Vec<(Cow<str>, bool)>) -> String {
        let shown = parts.into_iter().map(|(part, named)| match named {
            true => format!("[{part}]"),
            false => part.into_owned(),
        });
        shown.collect()
    }

    fn read(text: &str) -> String {
        bracketed(parts(text))
    }

    #[test]
    fn empty_lines_in_a_row_are_named_in_a_command() {
        for (text, shown) in [
            ("a\n\n\n\nb", "a\n[3 empty lines]\nb"),
            // Whatever leaves a line empty.
            ("a\n \t\n\u{A0}\n\u{2800}\nb\n", "a\n[3 empty lines]\nb\n"),
            ("\n\na\n\n\n", "[2 empty lines]\na\n[3 empty lines]"),
            ("\n", "[2 empty lines]"),
            // What a name stands for is not empty.
            ("a\n\r\n\u{200B}\nb", "a\n[\\r]\n[U+200B]\nb"),
            ("é\n\n\n\u{202E}b", "é\n[2 empty lines]\n[U+202E]b"),
            // One alone parts two blocks, as in any script.
            ("a\n\nb\n\nc\n", "a\n\nb\n\nc\n"),
            ("a", "a"),
            ("", ""),
        ] {
            assert_eq!(bracketed(command_parts(text)), shown, "{text:?}");
        }
    }

    #[test]
    fn what_would_not_show_is_named() {
        for (text, shown) in [
            ("rm -rf /srv/\u{200B}build", "rm -rf /srv/[U+200B]build"),
            ("a\u{202E}\u{2066}b", "a[U+202EU+2066]b"),
            ("\r\u{8}\u{1B}[2J\u{0}", "[\\r\\b\\e][2J[U+0000]"),
            ("\u{7F}\u{85}\u{AD}", "[U+007FU+0085U+00AD]"),
            ("a\u{2028}b\u{2029}", "a[U+2028]b[U+2029]"),
            ("\u{E0041}\u{1D173}", "[U+E0041U+1D173]"),
            (
                "\u{600}\u{6DD}\u{110BD}\u{13430}",
                "[U+0600U+06DDU+110BDU+13430]",
            ),
            ("", ""),
            // A line feed, a tab, accents and other scripts show.
            (
                "a\n\tb é e\u{301} 漢字 \u{A0}",
                "a\n\tb é e\u{301} 漢字 \u{A0}",
            ),
        ] {
            assert_eq!(read(text), shown, "{text:?}");
        }
    }

    #[test]
    fn what_an_emoji_is_made_of_is_not() {
        for whole in [
            "👩\u{200D}🔧",
            "👩🏽\u{200D}🔧",
            "❤\u{FE0F}\u{200D}🔥",
            "⚠\u{FE0F} ⚠\u{FE0E}",
            "1\u{FE0F}\u{20E3} #\u{FE0F}\u{20E3}",
            "👍🏽 🇫🇷",
        ] {
            assert_eq!(read(whole), whole);
        }
        // Anywhere else they would hide.
        for (text, shown) in [
            ("a\u{200D}b", "a[U+200D]b"),
            ("👩\u{200D}", "👩[U+200D]"),
            ("👩\u{200D}\u{200D}🔧", "👩[U+200DU+200D]🔧"),
            ("🏽\u{200D}🔧", "🏽[U+200D]🔧"),
            ("a\u{FE0F}", "a[U+FE0F]"),
            ("1\u{FE0F}", "1[U+FE0F]"),
            ("1\u{FE0E}\u{20E3}", "1[U+FE0E]\u{20E3}"),
            ("\u{FE0F}⚠", "[U+FE0F]⚠"),
        ] {
            assert_eq!(read(text), shown, "{text:?}");
        }
    }
}
