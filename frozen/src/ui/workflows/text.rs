//! What the page makes of the texts it is given: an agent's reply cut short or told in one line,
//! and the letters that stand for a workflow (T3's `client-runtime/workflows.ts`).

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use unicode_segmentation::UnicodeSegmentation;

/// An agent that wrote a page gets a few lines of it; the rest is a click away.
const SAID: usize = 320;

/// The beginning of a long reply: whole paragraphs, or the first one cut at a word when it runs
/// on. None when all of it is short enough (`workflowSaidStart`).
pub(super) fn said_start(said: &str) -> Option<String> {
    let length = |text: &str| text.chars().count();
    if length(said) <= SAID {
        return None;
    }
    let paragraphs = paragraphs(said);
    let (first, rest) = paragraphs.split_first()?;
    let mut kept = first.clone();
    for paragraph in rest {
        if length(&kept) + length(paragraph) + 2 > SAID {
            break;
        }
        kept = format!("{kept}\n\n{paragraph}");
    }
    if length(&kept) > SAID * 2 {
        kept = cut(&kept);
    }
    (length(&kept) < length(said.trim_end())).then_some(kept)
}

/// A blank line inside a fenced code block does not end a paragraph.
fn paragraphs(text: &str) -> Vec<String> {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut open = false;
    let mut fence: Option<&str> = None;
    for line in text.lines() {
        if line.trim().is_empty() && fence.is_none() {
            open = false;
            continue;
        }
        match paragraphs.last_mut().filter(|_| open) {
            Some(last) => {
                last.push('\n');
                last.push_str(line);
            }
            None => paragraphs.push(line.to_owned()),
        }
        open = true;
        let mark = line.trim_start();
        let ticks = mark.len() - mark.trim_start_matches(['`', '~']).len();
        let mark = &mark[..ticks];
        match fence {
            Some(opened) if mark.starts_with(opened) => fence = None,
            None if ticks >= 3 => fence = Some(mark),
            _ => {}
        }
    }
    paragraphs
}

/// `text` up to the limit, at a word where there is one, and never inside a character that is made
/// of several, such as a flag.
fn cut(text: &str) -> String {
    let limit = text
        .char_indices()
        .nth(SAID)
        .map_or(text.len(), |(at, _)| at);
    let end = match text[..limit].rfind(' ').filter(|space| *space > 0) {
        Some(space) => space,
        None => {
            let ends = text.grapheme_indices(true).map(|(at, _)| at);
            ends.take_while(|at| *at <= limit).last().unwrap_or(limit)
        }
    };
    format!("{}\u{2026}", &text[..end])
}

/// The first sentence of a reply, without its markup (`workflowOneLine`).
pub(super) fn one_line(markdown: &str) -> String {
    let mut line = String::new();
    // A mark inside code ends no sentence.
    let mut code: Vec<std::ops::Range<usize>> = Vec::new();
    let mut skipped = 0;
    for event in Parser::new(markdown) {
        match event {
            Event::Start(Tag::Heading { .. } | Tag::CodeBlock(_) | Tag::Table(_)) => skipped += 1,
            Event::End(TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::Table) => skipped -= 1,
            _ if skipped > 0 => {}
            Event::Text(text) => line.push_str(&text),
            Event::Code(text) => {
                let start = line.len();
                line.push_str(&text);
                code.push(start..line.len());
            }
            Event::SoftBreak | Event::HardBreak => line.push(' '),
            Event::End(TagEnd::Paragraph | TagEnd::Item) if !line.trim().is_empty() => break,
            _ => {}
        }
    }
    let in_code = |at: usize| code.iter().any(|range| range.contains(&at));
    let mut marks = line.char_indices().filter(|(at, _)| !in_code(*at));
    let end = marks.find_map(|(at, mark)| {
        let after = at + mark.len_utf8();
        let ends = match mark {
            '.' | '!' | '?' => line[after..].chars().next().is_none_or(char::is_whitespace),
            // These need no space after them.
            '\u{3002}' | '\u{ff01}' | '\u{ff1f}' => true,
            _ => false,
        };
        ends.then_some(after)
    });
    if line.trim().is_empty() {
        // Nothing but a heading or code: its first line says more than nothing.
        let first = markdown.lines().find(|line| !line.trim().is_empty());
        return first.unwrap_or_default().trim().to_owned();
    }
    line[..end.unwrap_or(line.len())].trim().to_owned()
}

/// The two letters that stand for a workflow wherever it shows (`workflowChip`).
pub(super) fn letters(workflow: &str) -> String {
    let words = workflow.split(|letter: char| !letter.is_alphanumeric());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let first = |word: &str, count| word.graphemes(true).take(count).collect::<String>();
    let letters = match &words[..] {
        [] => first(workflow, 2),
        [word] => first(word, 2),
        [one, other, ..] => first(one, 1) + &first(other, 1),
    };
    letters.to_uppercase()
}

/// Which of `count` colours a workflow has, the same wherever it shows.
pub(super) fn colour(workflow: &str, count: usize) -> usize {
    let hash = |hash: u32, letter: char| (hash * 31 + u32::from(letter)) % 9973;
    workflow.chars().fold(0, hash) as usize % count
}

/// "2nd try".
pub(super) fn nth_try(count: u64) -> String {
    let ending = match (count % 10, count % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{count}{ending} try")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_reply_is_cut_between_paragraphs_and_never_inside_code() {
        assert_eq!(said_start("Short."), None);
        let page = "word ".repeat(50);
        let text = format!("Done.\n\n{page}\n\n{page}");
        let start = said_start(&text).expect("it is long");
        assert_eq!(start, format!("Done.\n\n{page}"));

        // The blank line in the block does not part it.
        let code = format!("```\nlet a = 1;\n\n{page}\n```");
        let start = said_start(&format!("{code}\n\n{page}")).expect("it is long");
        assert_eq!(start, code);

        // One paragraph that runs on is cut at a word.
        let start = said_start(&"word ".repeat(200)).expect("it is long");
        assert!(start.ends_with("word\u{2026}") && start.chars().count() <= SAID + 1);
        // Without a space, between two characters, whatever they are made of.
        let flag = "\u{1f1eb}\u{1f1f7}";
        let start = said_start(&flag.repeat(400)).expect("it is long");
        let flags = start.trim_end_matches('\u{2026}');
        assert_eq!(flags.len() % flag.len(), 0);
        assert!(!flags.is_empty());
    }

    #[test]
    fn a_reply_in_one_line_is_its_first_sentence_without_markup() {
        let line = "## Report\n\n**Fixed** the `a. b` case in\nthe parser. Tests pass.";
        assert_eq!(one_line(line), "Fixed the a. b case in the parser.");
        assert_eq!(one_line("- Reads v1.2 first\n- Then"), "Reads v1.2 first");
        assert_eq!(one_line("```\ncode\n```\n\nAll good!"), "All good!");
        assert_eq!(one_line("# Only a title"), "# Only a title");
        assert_eq!(one_line(""), "");
    }

    #[test]
    fn a_workflow_has_its_letters_and_its_colour() {
        assert_eq!(letters("release-notes"), "RN");
        assert_eq!(letters("triage"), "TR");
        assert_eq!(letters("---"), "--");
        assert_eq!(letters(""), "");
        assert_eq!(colour("triage", 5), colour("triage", 5));
        assert_eq!(nth_try(2), "2nd try");
        assert_eq!(nth_try(11), "11th try");
        assert_eq!(nth_try(23), "23rd try");
    }
}
