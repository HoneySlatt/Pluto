//! Where the formulas of an answer are, by the rules of the renderer of T3's answers (Words, with
//! `texDelimiters`; written down in `patches/micromark-extension-llm-math@3.1.0.patch` and
//! `packages/shared/src/markdownMath.test.ts`): `$…$` and `\(…\)` within a line of text, `$$…$$` and
//! `\[…\]` on their own, never in code, an address or HTML. A `math` fence is code, which the
//! Markdown parser finds by itself (`super::events`).
//!
//! CommonMark's parser knows no TeX: a `*` or a line that starts with `-` in a formula means
//! something to it. So the text is parsed once as it is, for its blocks, its code and its links; the
//! formulas are found in what remains, and each gives its place to a word the parser leaves alone.
//!
//! Every scan is linear: a delimiter that finds no end tells the next ones there is none.

use std::collections::HashMap;
use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

use super::Formula;

/// A formula in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    /// Where it stands with its delimiters, in bytes.
    range: Range<usize>,
    formula: Formula,
    /// It holds whole lines, and is a paragraph by itself.
    block: bool,
}

/// How far a closing `$` looks for the end of a link's label that it may stand in. A longer label is
/// read as text, so that a text of nothing but `$[$[` stays cheap.
const LABEL_REACH: usize = 256;

/// Whether `text` may hold a formula at all: most answers do not, and cost nothing more.
pub(super) fn may_hold(text: &str) -> bool {
    text.contains('$') || text.contains("\\(") || text.contains("\\[")
}

/// `text` with each formula replaced by `mark`, its number and `mark` again, and the formulas in the
/// order of their numbers. None when it holds none. `mark` is not in `text`.
///
/// Whether a delimiter closes depends on the character after it: while the text is `streaming`, one
/// that ends it closes nothing yet. Nor does one after a delimiter still open, which may take all that
/// follows: `` `echo $x$ `` is the start of a code, `\[ \text{if $x$}` that of another formula. T3
/// typesets those until the end comes, then takes them back.
pub(super) fn place(
    text: &str,
    options: Options,
    mark: char,
    streaming: bool,
) -> Option<(String, Vec<Formula>)> {
    let parse = |text| -> Vec<_> { Parser::new_ext(text, options).into_offset_iter().collect() };
    // Takes out the formula that ends the text, and says how far from its end it starts.
    let unfollowed = |text: &str, found: &mut Vec<Found>| {
        let ends = |last: &mut Found| text[last.range.end..].trim_matches([' ', '\t']).is_empty();
        let last = found.pop_if(|last| streaming && ends(last));
        last.map_or(0, |last| text.len() - last.range.start)
    };
    let mut formulas = Vec::new();
    let events = parse(text);
    let mut blocks = blocks(text, &events);
    let waits = unfollowed(text, &mut blocks);
    let in_lines = |text: &str, events: &[(Event, Range<usize>)]| {
        let mut found = in_line(text, events, streaming);
        // What stands in the block that waits is a part of it.
        found.retain(|found| found.range.start < text.len() - waits);
        unfollowed(text, &mut found);
        found
    };
    if blocks.is_empty() {
        let found = in_lines(text, &events);
        if found.is_empty() {
            return None;
        }
        return Some((substitute(text, found, mark, &mut formulas), formulas));
    }
    // What a block's lines meant to the parser is gone: `- b` starts no list there.
    drop(events);
    let text = substitute(text, blocks, mark, &mut formulas);
    let found = in_lines(&text, &parse(&text));
    Some((substitute(&text, found, mark, &mut formulas), formulas))
}

/// `text` with `mark`, a number and `mark` in place of each formula of `found`, which go to
/// `formulas`. A block gets a paragraph of its own.
fn substitute(text: &str, found: Vec<Found>, mark: char, formulas: &mut Vec<Formula>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for Found {
        range,
        formula,
        block,
    } in found
    {
        out.push_str(&text[at..range.start]);
        let number = formulas.len();
        let word = format!("{mark}{number}{mark}");
        if block {
            // The blank lines keep the marks around it: `>`, or a list's indentation.
            let line = out.rfind('\n').map_or(0, |newline| newline + 1);
            let before = out[line..].to_owned();
            let quotes: String = before.chars().filter(|c| *c == '>').collect();
            if before.chars().all(|c| matches!(c, ' ' | '\t' | '>')) {
                out.truncate(line);
                out.push_str(&quotes);
                out.push('\n');
                out.push_str(&before);
            }
            out.push_str(&word);
            out.push('\n');
            out.push_str(&quotes);
        } else {
            out.push_str(&word);
        }
        at = range.end;
        formulas.push(formula);
    }
    out.push_str(&text[at..]);
    out
}

/// What holds a line: each asks for its own mark at the line's start.
#[derive(Clone, Copy, Debug)]
enum Holder {
    Quote,
    /// A list item, its text this many columns in.
    Item {
        indent: usize,
        start: usize,
    },
}

/// What is left of a line once its holders have taken their marks.
struct Line<'t> {
    /// Where it starts in the text.
    start: usize,
    /// The columns of space before its first character.
    indent: usize,
    /// From its first character to its end, without the spaces after.
    rest: &'t str,
}

/// The line at `start`, read inside `holders`; None when one of them ends before it.
fn line_in<'t>(text: &'t str, start: usize, holders: &[Holder]) -> Option<Line<'t>> {
    let end = text[start..].find('\n').map_or(text.len(), |n| start + n);
    let line = &text[start..end];
    let bytes = line.as_bytes();
    let (mut at, mut column, mut spare) = (0, 0, 0);
    // `spare` counts the columns of space met since the last mark.
    let space = |at: &mut usize, column: &mut usize, spare: &mut usize| {
        while let Some(byte @ (b' ' | b'\t')) = bytes.get(*at) {
            let step = if *byte == b'\t' { 4 - *column % 4 } else { 1 };
            *column += step;
            *spare += step;
            *at += 1;
        }
    };
    for holder in holders {
        space(&mut at, &mut column, &mut spare);
        match *holder {
            Holder::Quote => {
                if spare > 3 || bytes.get(at) != Some(&b'>') {
                    return None;
                }
                at += 1;
                column += 1;
                spare = 0;
                if matches!(bytes.get(at), Some(b' ')) {
                    at += 1;
                    column += 1;
                }
            }
            Holder::Item {
                indent,
                start: item,
            } => {
                if item >= start && item < end {
                    // The line that starts the item: its marker stands for the indentation.
                    let marker = marker(&line[at..])?;
                    let from = column - spare;
                    at += marker;
                    column += marker;
                    spare = 0;
                    space(&mut at, &mut column, &mut spare);
                    spare = (column - from).saturating_sub(indent);
                } else if at < bytes.len() {
                    spare = spare.checked_sub(indent)?;
                }
            }
        }
    }
    space(&mut at, &mut column, &mut spare);
    Some(Line {
        start: start + at,
        indent: spare,
        rest: line[at..].trim_end_matches([' ', '\t', '\r']),
    })
}

/// How long a list item's marker is: `-`, `*`, `+`, or a number and its `.` or `)`.
fn marker(line: &str) -> Option<usize> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    match line.as_bytes().get(digits)? {
        b'-' | b'*' | b'+' if digits == 0 => Some(1),
        b'.' | b')' if digits > 0 => Some(digits + 1),
        _ => None,
    }
}

/// How far in an item's text is, from where its marker's line has its own first column.
fn item_indent(text: &str, item: usize) -> usize {
    let line = &text[item..];
    let line = &line[..line.find('\n').unwrap_or(line.len())];
    let marker = marker(line).unwrap_or(1);
    let mut column = marker;
    for byte in line.bytes().skip(marker) {
        match byte {
            b' ' => column += 1,
            b'\t' => column += 4 - column % 4,
            _ => {
                let spaces = column - marker;
                return if spaces > 4 { marker + 1 } else { column };
            }
        }
    }
    marker + 1
}

/// `line` without the `close` that ends it. A dollar may be escaped: `\\]` still closes.
fn without_close<'t>(line: &'t str, close: &str) -> Option<&'t str> {
    line.strip_suffix(close)
        .filter(|before| close != "$$" || !escapes(before.as_bytes()))
}

/// The formulas that are blocks: `$$` or `\[` first on their line, up to the line that ends with
/// `$$` or `\]` in the same list item or quote.
fn blocks(text: &str, events: &[(Event, Range<usize>)]) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    // What the events before a line opened, with where each ends.
    let mut holders: Vec<(Holder, usize)> = Vec::new();
    let mut code = 0;
    let mut events = events.iter().peekable();
    // Up to there, no line ends a `$$`, or a `\[`.
    let mut unclosed = [0usize; 2];
    let mut start = 0;
    while start < text.len() {
        let end = text[start..].find('\n').map_or(text.len(), |n| start + n);
        let line = &text[start..end];
        let next = end + 1;
        let open = line.trim_start_matches(|c: char| {
            c.is_ascii_digit() || matches!(c, ' ' | '\t' | '>' | '-' | '*' | '+' | '.' | ')')
        });
        let kind = match open {
            _ if open.starts_with("$$") => 0,
            _ if open.starts_with("\\[") => 1,
            _ => {
                start = next;
                continue;
            }
        };
        let at = end - open.len();
        while let Some((event, range)) = events.next_if(|(_, range)| range.start <= at) {
            match event {
                Event::Start(Tag::BlockQuote(_)) => holders.push((Holder::Quote, range.end)),
                Event::Start(Tag::Item) => {
                    let first = text[..range.start].rfind('\n').map_or(0, |n| n + 1);
                    holders.retain(|(_, end)| *end > range.start);
                    let outer: Vec<Holder> = holders.iter().map(|(holder, _)| *holder).collect();
                    let before = line_in(text, first, &outer).map_or(0, |line| line.indent);
                    let indent = before + item_indent(text, range.start);
                    let start = range.start;
                    holders.push((Holder::Item { indent, start }, range.end));
                }
                Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) => code = range.end,
                _ => {}
            }
        }
        holders.retain(|(_, end)| *end > at);
        let mut inside: Vec<Holder> = holders.iter().map(|(holder, _)| *holder).collect();
        // A formula ends what does not hold its line, where a paragraph would go on without the mark.
        let mut opener = line_in(text, start, &inside);
        while opener.is_none() && inside.pop().is_some() {
            opener = line_in(text, start, &inside);
        }
        let opener = opener.filter(|line| line.start == at && line.indent <= 3 && at >= code);
        let first = open[2..].trim_end_matches([' ', '\t', '\r']);
        let formula = opener.and_then(|opener| {
            let close = ["$$", "\\]"][kind];
            // With a dollar on its line, it is a text that holds formulas.
            let alone = !first.contains('$') && (kind == 0 || first.is_empty());
            if !alone || start < unclosed[kind] {
                return None;
            }
            let mut lines = first.to_owned();
            let mut start = next;
            while start < text.len() {
                let end = text[start..].find('\n').map_or(text.len(), |n| start + n);
                let Some(line) = line_in(text, start, &inside) else {
                    break;
                };
                if !lines.is_empty() {
                    lines.push('\n');
                }
                let spaces = line.indent.saturating_sub(opener.indent);
                if let Some(last) = without_close(line.rest, close) {
                    if !last.is_empty() {
                        lines.extend(std::iter::repeat_n(' ', spaces));
                        lines.push_str(last);
                    }
                    return Some((line.start + line.rest.len(), lines));
                }
                lines.extend(std::iter::repeat_n(' ', spaces));
                lines.push_str(line.rest);
                start = end + 1;
            }
            unclosed[kind] = start;
            None
        });
        start = match formula {
            Some((end, tex)) => {
                found.push(Found {
                    range: at..end,
                    formula: Formula::new(&tex, true),
                    block: true,
                });
                text[end..].find('\n').map_or(text.len(), |n| end + n + 1)
            }
            None => next,
        };
    }
    found
}

/// The text of a paragraph, a heading or a table's row, its lines joined without the marks of what
/// holds them.
#[derive(Default)]
struct Run {
    text: String,
    /// Where each line starts, here and in the source.
    lines: Vec<(usize, usize)>,
}

impl Run {
    fn push(&mut self, text: &str, range: Range<usize>) {
        if !self.lines.is_empty() {
            self.text.push('\n');
        }
        self.lines.push((self.text.len(), range.start));
        self.text.push_str(&text[range]);
    }

    fn source(&self, at: usize) -> usize {
        let line = self.lines.partition_point(|(here, _)| *here <= at);
        let (here, there) = self.lines[line.saturating_sub(1)];
        there + (at - here)
    }

    /// Whether what comes at the end of the source may belong to it: no blank line ended it.
    fn goes_on(&self, source: &str) -> bool {
        let end = self.source(self.text.len());
        source[end..].matches('\n').count() < 2
    }

    /// The first place here that is at `source` or after it.
    fn here(&self, source: usize) -> usize {
        let line = self.lines.partition_point(|(_, there)| *there <= source);
        let (here, there) = self.lines[line.saturating_sub(1)];
        let end = self
            .lines
            .get(line)
            .map_or(self.text.len(), |(here, _)| *here);
        (here + source.saturating_sub(there)).min(end)
    }
}

/// What holds no formula within a text, by where it starts: code, HTML, a link's address.
type Opaque = HashMap<usize, usize>;

/// The formulas of `text` that stand in a line of it.
fn in_line(text: &str, events: &[(Event, Range<usize>)], streaming: bool) -> Vec<Found> {
    let mut found = Vec::new();
    let (runs, opaque) = runs(text, events);
    for (index, run) in runs.iter().enumerate() {
        let open = formulas(run, &opaque, &mut found);
        if streaming && index + 1 == runs.len() && run.goes_on(text) {
            found.truncate(open.unwrap_or(found.len()));
        }
    }
    found
}

/// The texts of `text` where a formula may stand.
fn runs(text: &str, events: &[(Event, Range<usize>)]) -> (Vec<Run>, Opaque) {
    let mut opaque = Opaque::new();
    // The places of the text that is not yet in a run.
    let mut line: Option<Range<usize>> = None;
    let mut run = Run::default();
    let mut runs: Vec<Run> = Vec::new();
    // The links open, where the last of their words ends, and whether what is read is a block of code
    // or a table's row, taken whole.
    let mut links: Vec<Option<Range<usize>>> = Vec::new();
    let mut last = 0;
    let mut skipped = false;
    let end_run = |line: &mut Option<Range<usize>>, run: &mut Run, runs: &mut Vec<Run>| {
        if let Some(line) = line.take() {
            run.push(text, line);
        }
        if !run.lines.is_empty() {
            runs.push(std::mem::take(run));
        }
    };
    for (event, range) in events {
        match event {
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                end_run(&mut line, &mut run, &mut runs);
                run.push(text, range.clone());
                end_run(&mut line, &mut run, &mut runs);
                skipped = true;
                continue;
            }
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => skipped = false,
            // An image's text is a name, not a sentence.
            Event::Code(_) | Event::InlineHtml(_) | Event::Start(Tag::Image { .. }) => {
                opaque.insert(range.start, range.end);
            }
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) => skipped = true,
            Event::End(TagEnd::CodeBlock | TagEnd::HtmlBlock) => skipped = false,
            Event::Start(Tag::Link { link_type, .. }) => {
                last = range.start;
                links.push(match link_type {
                    LinkType::Autolink | LinkType::Email => {
                        opaque.insert(range.start, range.end);
                        None
                    }
                    _ => Some(range.clone()),
                });
            }
            Event::End(TagEnd::Link) => {
                if let Some(Some(link)) = links.pop()
                    && let Some(label) = text[last.max(link.start)..link.end].find("](")
                {
                    opaque.insert(last.max(link.start) + label, link.end);
                }
                last = range.end;
                continue;
            }
            _ => {}
        }
        // A line may be nothing but the backslash that breaks it.
        let broken = matches!(event, Event::HardBreak) && text[range.start..].starts_with('\\');
        let inline = broken
            || matches!(
                event,
                Event::Text(_)
                    | Event::Code(_)
                    | Event::InlineHtml(_)
                    | Event::FootnoteReference(_)
                    | Event::Start(
                        Tag::Emphasis
                            | Tag::Strong
                            | Tag::Strikethrough
                            | Tag::Link { .. }
                            | Tag::Image { .. }
                    )
            );
        if matches!(
            event,
            Event::Text(_) | Event::Code(_) | Event::InlineHtml(_)
        ) {
            last = range.end;
        }
        if skipped {
            continue;
        }
        if !inline {
            let breaks = matches!(
                event,
                Event::SoftBreak
                    | Event::HardBreak
                    | Event::TaskListMarker(_)
                    | Event::End(
                        TagEnd::Emphasis
                            | TagEnd::Strong
                            | TagEnd::Strikethrough
                            | TagEnd::Link
                            | TagEnd::Image
                    )
            );
            if !breaks {
                end_run(&mut line, &mut run, &mut runs);
            }
            continue;
        }
        // An escaped character's text starts after its backslash.
        let start = range.start - usize::from(text[..range.start].ends_with('\\'));
        let end = if broken { start + 1 } else { range.end };
        let end_of_line = |from: usize| text[from..].find('\n').map_or(text.len(), |n| from + n);
        match &mut line {
            Some(line) if !text[line.end.min(start)..start].contains('\n') => {
                line.end = line.end.max(end);
            }
            _ => {
                if let Some(line) = line.take() {
                    let whole = line.start..end_of_line(line.end);
                    run.push(text, whole);
                }
                line = Some(start..end);
            }
        }
    }
    end_run(&mut line, &mut run, &mut runs);
    (runs, opaque)
}

/// Adds the formulas of one text to `found`. Returns how many there were before the first delimiter
/// that its end leaves open.
fn formulas(run: &Run, opaque: &Opaque, found: &mut Vec<Found>) -> Option<usize> {
    let text = run.text.as_str();
    let bytes = text.as_bytes();
    // Up to there, nothing closes a `\(`, or a `\[`.
    let mut unclosed = [0usize; 2];
    // The link labels open around the place read.
    let mut labels = 0usize;
    let mut open = None;
    let mut at = 0;
    while at < bytes.len() {
        let formula = match bytes[at] {
            b'\\' => {
                let kind = match bytes.get(at + 1) {
                    Some(b'(') => 0,
                    Some(b'[') => 1,
                    // An escape, or a backslash alone.
                    Some(next) if next.is_ascii_punctuation() => {
                        at += 2;
                        continue;
                    }
                    _ => {
                        at += 1;
                        continue;
                    }
                };
                let closed = match at < unclosed[kind] {
                    true => None,
                    false => tex(bytes, at + 2, kind == 1, &mut unclosed[kind]),
                };
                let Some(end) = closed else {
                    if unclosed[kind] >= bytes.len() {
                        open.get_or_insert(found.len());
                    }
                    at += 2;
                    continue;
                };
                Some((2, end, kind == 1))
            }
            b'$' => {
                let size = bytes[at..].iter().take_while(|b| **b == b'$').count();
                let closed = match size {
                    1 => dollar(text, at + 1, labels > 0).map(|end| (1, end, false)),
                    2 => dollars(bytes, at + 2).map(|end| (2, end, true)),
                    _ => None,
                };
                if closed.is_none() {
                    if size == 2 && !ends_dollars(&bytes[at + 2..]) {
                        open.get_or_insert(found.len());
                    }
                    at += size;
                    continue;
                }
                closed
            }
            b'`' | b'<' | b'!' | b']' => {
                if let Some(end) = opaque.get(&run.source(at)) {
                    labels = labels.saturating_sub(usize::from(bytes[at] == b']'));
                    at = run.here(*end).max(at + 1);
                    continue;
                }
                match bytes[at] {
                    b']' => labels = labels.saturating_sub(1),
                    b'`' => drop(open.get_or_insert(found.len())),
                    _ => {}
                }
                at += bytes[at..]
                    .iter()
                    .take_while(|b| **b == bytes[at])
                    .count()
                    .max(1);
                continue;
            }
            b'[' => {
                labels += 1;
                None
            }
            // A link's label holds no other link.
            b'h' | b'w' if labels == 0 => {
                at = address(text, at).unwrap_or(at + 1);
                continue;
            }
            _ => None,
        };
        let Some((size, end, display)) = formula else {
            at += 1;
            continue;
        };
        found.push(Found {
            range: run.source(at)..run.source(end + size - 1) + 1,
            formula: Formula::new(&text[at + size..end], display),
            block: false,
        });
        at = end + size;
    }
    open
}

/// Whether something in `rest` ends the `$$` before it, be it for nothing: another, or code.
fn ends_dollars(rest: &[u8]) -> bool {
    // Looked for together: the next `$$` ends the search, however many there are.
    let ends = |at: usize| rest[at] == b'`' || rest[at..].starts_with(b"$$");
    (0..rest.len()).any(ends)
}

/// Where the bare address that starts at `at` ends.
fn address(text: &str, at: usize) -> Option<usize> {
    let before = text[..at].chars().next_back();
    let rest = &text[at..];
    let starts = if rest.starts_with("www.") {
        before.is_none_or(|c| c.is_whitespace() || "(*_~[]".contains(c))
    } else {
        (rest.starts_with("https://") || rest.starts_with("http://"))
            && !before.is_some_and(|c| c.is_ascii_alphabetic())
    };
    starts.then(|| {
        let end = rest.find(|c: char| c.is_whitespace() || c == '<');
        end.map_or(text.len(), |end| at + end)
    })
}

/// Where the `\)` or `\]` stands that ends the formula begun before `from`. None when there is none,
/// or code first; `\[1, 2\]` is a text with escaped brackets.
fn tex(bytes: &[u8], from: usize, display: bool, unclosed: &mut usize) -> Option<usize> {
    let close = if display { b']' } else { b')' };
    let mut plain = true;
    let mut at = from;
    while at < bytes.len() && bytes[at] != b'`' {
        if bytes[at] == b'\\' {
            if bytes.get(at + 1) == Some(&close) {
                return (!display || !plain).then_some(at);
            }
            // An escaped backslash escapes nothing.
            at += 1 + usize::from(bytes.get(at + 1) == Some(&b'\\'));
            continue;
        }
        plain &= matches!(bytes[at], b' ' | b',' | b'\n' | b'0'..=b'9');
        at += 1;
    }
    *unclosed = at;
    None
}

/// Whether a `/` after `before` is the second of an address (`https://`).
fn in_address(before: &[u8]) -> bool {
    before
        .strip_suffix(b":/")
        .is_some_and(|before| !escapes(before))
}

/// Whether what follows `before` is escaped: it ends with an odd number of backslashes.
fn escapes(before: &[u8]) -> bool {
    before.iter().rev().take_while(|b| **b == b'\\').count() % 2 == 1
}

/// Where the `$$` stands that ends the formula begun before `from`.
fn dollars(bytes: &[u8], from: usize) -> Option<usize> {
    if matches!(bytes.get(from), None | Some(b'\n')) {
        return None;
    }
    let mut at = from;
    while at < bytes.len() && bytes[at] != b'`' {
        match bytes[at] {
            b'\\' => at += 2,
            b'/' if in_address(&bytes[from..at]) => return None,
            b'$' if bytes.get(at + 1) == Some(&b'$') => {
                return (at > from && bytes[at - 1] != b'\n').then_some(at);
            }
            _ => at += 1,
        }
    }
    None
}

/// Where the `$` stands that ends the formula begun before `from`: the next one or none, for prices
/// (`$5 and $10`), variables (`$HOME`) and the names of routes in a link (`[routes/$id](…)`).
fn dollar(text: &str, from: usize, in_label: bool) -> Option<usize> {
    let bytes = text.as_bytes();
    if matches!(
        bytes.get(from),
        None | Some(b'\n' | b'\r' | b' ' | b'\t' | b',')
    ) {
        return None;
    }
    // The brackets and the link address open since the formula began, and whether a `]` was just read.
    let (mut brackets, mut address, mut label_end) = (0usize, 0usize, false);
    let mut at = from;
    loop {
        let byte = *bytes.get(at)?;
        match byte {
            b'\n' | b'`' => return None,
            b'$' => break,
            b'/' if in_address(&bytes[from..at]) => return None,
            b'(' if label_end => {
                brackets = brackets.checked_sub(1)?;
                address += 1;
            }
            _ => {
                brackets = brackets.saturating_sub(usize::from(label_end));
                match byte {
                    b'[' => brackets += 1,
                    b'(' if address > 0 => address += 1,
                    b')' if address > 0 => address -= 1,
                    _ => {}
                }
            }
        }
        label_end = byte == b']';
        // An escaped character, a dollar included, is one of the formula's.
        at += 1 + usize::from(byte == b'\\' && at + 1 < bytes.len());
    }
    brackets = brackets.saturating_sub(usize::from(label_end));
    let before = bytes[at - 1];
    let after = text[at + 1..].chars().next();
    let ends = |c: char| c.is_whitespace() || ".,;:)]}".contains(c);
    let refused = at == from
        || matches!(before, b' ' | b'\t' | b'\n')
        || after.is_some_and(|c| c.is_ascii_digit())
        || before == b',' && !after.is_none_or(ends)
        || address > 0
        || brackets > 0 && !in_label && in_link(&bytes[at + 1..], brackets);
    (!refused).then_some(at)
}

/// Whether what follows a closing `$` ends the label of a link that opened within the formula.
fn in_link(after: &[u8], open: usize) -> bool {
    let (mut depth, mut formula) = (open, 0);
    let mut at = 0;
    while let Some(byte) = after.get(at).filter(|_| at < LABEL_REACH) {
        match byte {
            b'\\' => at += 1,
            b'$' if depth > open => formula = depth - open,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 || depth == formula {
                    if after.get(at + 1) == Some(&b'(') {
                        return true;
                    }
                    if depth == 0 {
                        return false;
                    }
                }
            }
            _ => {}
        }
        at += 1;
    }
    false
}
