//! Where a transcript goes in a draft that may have changed while it was made
//! (`resolveTranscriptCommit`), and the spaces around it.

use std::ops::Range;

use super::AUTOMATIC;

/// A place in a draft, as it was when the recording stopped: the bytes selected, or the caret.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub text: String,
    pub selection: Range<usize>,
}

/// The draft with the transcript in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub text: String,
    /// What was put in, its spaces with it. The caret goes after it.
    pub inserted: Range<usize>,
}

/// Puts `transcript`, written in `language`, in `current`. The text that was selected is replaced
/// only when the draft did not change since; otherwise nothing of it is, and the transcript goes
/// after the place it was for. None when nothing was said.
pub fn commit(place: &Place, current: &str, transcript: &str, language: &str) -> Option<Commit> {
    let transcript = transcript.trim();
    if transcript.is_empty() {
        return None;
    }
    let (start, end) = if current == place.text {
        let end = floor(current, place.selection.end);
        (floor(current, place.selection.start).min(end), end)
    } else {
        // Where a text repeats itself, an edit can be read two ways: after both.
        let end = floor(&place.text, place.selection.end);
        let first = follow(&place.text, current, end, false);
        let end = first.max(follow(&place.text, current, end, true));
        (end, end)
    };
    let (left, right) = (&current[..start], &current[end..]);
    let mut inserted = transcript.to_owned();
    if start == end && !spaceless(language) {
        let automatic = language == AUTOMATIC;
        let mut letters = transcript.chars().filter(|c| c.is_alphanumeric());
        let first = letters.next();
        // Under Automatic only the letters tell whether the language puts spaces between words.
        let spaced = |edge: Option<char>| !automatic || edge.is_some_and(|c| !spaceless_letter(c));
        let at_end = right.is_empty() || right.starts_with(char::is_whitespace);
        let at_start = left.is_empty() || left.ends_with(char::is_whitespace);
        if spaced(first) && at_end && ends_word(left, transcript, automatic) {
            inserted.insert(0, ' ');
        }
        if spaced(letters.next_back().or(first)) && at_start && begins_word(right, automatic) {
            inserted.push(' ');
        }
    }
    Some(Commit {
        inserted: start..start + inserted.len(),
        text: [left, &inserted, right].concat(),
    })
}

/// Whether what comes after `left` needs a space.
fn ends_word(left: &str, transcript: &str, automatic: bool) -> bool {
    let mut before = left.chars().rev();
    let Some(last) = before.next() else {
        return false;
    };
    match last {
        '.' | '!' | '?' | ',' | ':' | ';' | ')' | ']' | '}' | '\'' | '"' => true,
        '।' | '॥' | '؟' | '،' | '؛' | '۔' => true,
        // These quotes open in some languages and close in others: one that hugs the text before
        // it closes. French puts a no-break space there.
        '“' | '”' | '»' | '›' | '…' => {
            let hugs = before.next().is_some_and(|c| {
                !c.is_whitespace() && !"([{«‹“".contains(c)
                    || "»›".contains(last) && "\u{a0}\u{202f}".contains(c)
            });
            hugs && transcript.starts_with(char::is_alphanumeric)
        }
        letter => word_letter(letter, automatic),
    }
}

/// Whether what comes before `right` needs a space.
fn begins_word(right: &str, automatic: bool) -> bool {
    let mut after = right.chars();
    match after.next() {
        None => false,
        Some('(' | '[' | '{' | '\'' | '"') => true,
        Some('“' | '”' | '«' | '»' | '‹' | '›' | '„') => {
            let mut after = after.skip_while(|c| "\u{a0}\u{202f}".contains(*c));
            after.next().is_some_and(char::is_alphanumeric)
        }
        Some(letter) => word_letter(letter, automatic),
    }
}

fn word_letter(letter: char, automatic: bool) -> bool {
    // A vowel sign of Hindi or Bengali is a mark, not a letter.
    let mark = ('\u{900}'..='\u{9ff}').contains(&letter);
    (letter.is_alphanumeric() || mark) && !(automatic && spaceless_letter(letter))
}

/// The languages written without spaces between words.
fn spaceless(language: &str) -> bool {
    let code = language.split(['-', '_']).next().unwrap_or_default();
    ["ja", "zh", "cmn", "yue", "th", "lo", "km", "my"].contains(&code)
}

/// A letter of one of them: Thai, Lao, Burmese, Khmer, kana, bopomofo and Chinese characters.
fn spaceless_letter(letter: char) -> bool {
    matches!(letter,
        '\u{0e00}'..='\u{0eff}'
        | '\u{1000}'..='\u{109f}'
        | '\u{1780}'..='\u{17ff}'
        | '\u{3040}'..='\u{31bf}'
        | '\u{3400}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{3ffff}')
}

/// Where byte `at` of `before` lands in `after`, past anything put in at it (`mapPosition`): what
/// they share at both ends is what stayed. `end_first` gives the shared end the letters that both
/// ends could claim.
fn follow(before: &str, after: &str, at: usize, end_first: bool) -> usize {
    let shared = before.len().min(after.len());
    let common = |limit: usize, from_end: bool| {
        let same = |offset: &usize| {
            let (a, b) = (before.as_bytes(), after.as_bytes());
            if from_end {
                a[a.len() - 1 - offset] == b[b.len() - 1 - offset]
            } else {
                a[*offset] == b[*offset]
            }
        };
        let mut length = (0..limit).take_while(same).count();
        // Never in the middle of a letter, in either text.
        while !before.is_char_boundary(if from_end {
            before.len() - length
        } else {
            length
        }) || !after.is_char_boundary(if from_end {
            after.len() - length
        } else {
            length
        }) {
            length -= 1;
        }
        length
    };
    let (start, end) = if end_first {
        let end = common(shared, true);
        (common(shared - end, false), end)
    } else {
        let start = common(shared, false);
        (start, common(shared - start, true))
    };
    if at < start {
        at
    } else if at >= before.len() - end {
        at + after.len() - before.len()
    } else {
        after.len() - end
    }
}

/// The start of the letter that byte `at` is in, or the end of a shorter text.
fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}
