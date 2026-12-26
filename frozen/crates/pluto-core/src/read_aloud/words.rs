//! Where the sentences and the words of a spoken text begin and end, and how a person says what is
//! not written as words: a web address, a file, the keys of a shortcut (`shared/readAloud.ts`).
//!
//! Positions are counted in characters.

use std::ops::Range;

/// What may close after the mark that ends a sentence.
const CLOSERS: &str = "\"'”’)]）」』";
/// Those that cannot open the next one: a second straight quote may.
const CLOSING_ONLY: &str = "”’)]）」』";
/// They end a sentence without a space after them.
const FULL_WIDTH_STOPS: &str = "。！？";
/// A longer lead-in delays the word picked by more speech than it is worth.
const LONGEST_LEAD_IN: usize = 400;

fn closer(c: char) -> bool {
    CLOSERS.contains(c)
}

/// Whether `text` ends as a sentence does: the voice then pauses by itself.
pub(super) fn ends_sentence(text: &[char]) -> bool {
    let last = text.iter().rev().find(|c| !closer(**c));
    last.is_some_and(|last| ".!?؟۔।॥…:;。！？：；".contains(*last))
}

/// The marks before which a space that the text does not have is not said.
pub(super) fn pauses(c: char) -> bool {
    ",.;:!?…".contains(c)
}

fn skip(text: &[char], mut at: usize, passed: impl Fn(char) -> bool) -> usize {
    while text.get(at).is_some_and(|c| passed(*c)) {
        at += 1;
    }
    at
}

/// The end of the sentence that the mark at `at` ends, or none when it ends nothing: the dot of a
/// number, of an address. `spaces` takes the blanks after it.
fn sentence_end(
    text: &[char],
    at: usize,
    spaces: impl Fn(usize) -> Option<usize>,
) -> Option<usize> {
    let one_closer = |at: usize| at + usize::from(text.get(at).is_some_and(|c| closer(*c)));
    match text[at] {
        '.' | '!' | '?' => spaces(skip(text, at + 1, closer)),
        '۔' | '।' | '॥' => spaces(at + 1),
        '؟' => spaces(skip(text, one_closer(at + 1), |c| CLOSING_ONLY.contains(c))),
        c if FULL_WIDTH_STOPS.contains(c) => {
            let end = skip(text, one_closer(at + 1), |c| CLOSING_ONLY.contains(c));
            Some(spaces(end).unwrap_or(end))
        }
        _ => None,
    }
}

/// Where to start a reading that should be heard from `at`: at the start of its sentence, which
/// gives the voice its context, unless that is too long before.
pub(super) fn sentence_start(text: &[char], at: usize) -> usize {
    let before = &text[..at.min(text.len())];
    // The blanks between two sentences belong to neither.
    let blanks = |from: usize| {
        let end = skip(before, from, char::is_whitespace);
        (end > from).then_some(end)
    };
    let (mut start, mut next) = (0, 0);
    while next < before.len() {
        let end = match before[next] {
            '\n' => Some(next + 1),
            // It needs no space after it, as the full width marks.
            '؟' => {
                let end = sentence_end(before, next, Some);
                end.map(|end| blanks(end).unwrap_or(end))
            }
            _ => sentence_end(before, next, blanks),
        };
        if let Some(end) = end {
            start = end;
        }
        next = end.unwrap_or(next + 1);
    }
    if at - start > LONGEST_LEAD_IN {
        at
    } else {
        start
    }
}

/// Cuts `text` at the ends of its sentences, into parts of at most `limit` UTF-16 units: what one
/// request may hold. A sentence that is longer is cut between two words, and a word inside.
pub(super) fn split(text: &[char], limit: usize) -> Vec<Range<usize>> {
    let blank = |at: usize| text[at].is_whitespace();
    let mut spans = Vec::new();
    let mut start = 0;
    let mut end = text.len();
    while end > 0 && blank(end - 1) {
        end -= 1;
    }
    loop {
        while start < end && blank(start) {
            start += 1;
        }
        if start >= end {
            return spans;
        }
        let mut units = 0;
        let fits = text[start..end].iter().position(|c| {
            units += c.len_utf16();
            units > limit
        });
        let Some(fits) = fits else {
            spans.push(start..end);
            return spans;
        };
        // Never empty, whatever the limit.
        let part = &text[start..start + fits.max(1)];
        let ended = |at: usize| match part.get(at) {
            None => Some(at),
            Some(c) => c.is_whitespace().then_some(at + 1),
        };
        let mut cut = None;
        let mut next = 0;
        while next < part.len() {
            let sentence = sentence_end(part, next, ended);
            cut = sentence.or(cut);
            next = sentence.unwrap_or(next + 1);
        }
        let cut = cut.or_else(|| part.iter().rposition(|c| *c == ' ').filter(|at| *at > 0));
        let cut = start + cut.unwrap_or(part.len());
        let mut last = cut;
        while last > start && blank(last - 1) {
            last -= 1;
        }
        spans.push(start..last);
        start = cut;
    }
}

/// The end of the word that starts at `at`. A mark that ends a sentence without a space, as in
/// Chinese, ends the word.
fn word_end(text: &[char], at: usize) -> usize {
    let stop = |c: char| c == '؟' || FULL_WIDTH_STOPS.contains(c);
    let end = skip(text, at, |c| !c.is_whitespace() && !stop(c));
    let stopped = skip(text, end, stop);
    if stopped == end {
        return end;
    }
    let one = stopped + usize::from(text.get(stopped).is_some_and(|c| closer(*c)));
    skip(text, one, |c| CLOSING_ONLY.contains(c))
}

/// The word that holds `at`, or the next one.
pub(super) fn word_at(text: &[char], at: usize) -> Range<usize> {
    let at = skip(text, at.min(text.len()), char::is_whitespace);
    let before = text[..at].iter().rposition(|c| c.is_whitespace());
    let mut start = before.map_or(0, |space| space + 1);
    while start < text.len() {
        let end = word_end(text, start);
        if end > at || end == start {
            return start..end;
        }
        start = end;
    }
    start..start
}

/// A host and one short part, such as `t3.codes/docs`, is said whole.
const SHORT_ADDRESS: usize = 32;

/// A web address: its host, in brackets when it is an IPv6 one, the parts of its path, and whether
/// more follows.
fn address(link: &str) -> Option<(String, Vec<&str>, bool)> {
    let (scheme, rest) = link.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, after) = rest.split_at(end);
    let (_, place) = authority.rsplit_once('@').unwrap_or(("", authority));
    let (host, port) = match place.strip_prefix('[') {
        Some(rest) => {
            let (host, port) = place.split_at(rest.find(']')? + 2);
            let six = host.contains(':');
            let written = |c: char| c.is_ascii_hexdigit() || ":.[]".contains(c);
            (six && host.chars().all(written)).then_some((host, port))?
        }
        None => place.split_at(place.find(':').unwrap_or(place.len())),
    };
    let digits = |port: &str| port.bytes().all(|c| c.is_ascii_digit());
    let sound = port.is_empty() || port.strip_prefix(':').is_some_and(digits);
    if host.is_empty() || !sound {
        return None;
    }
    let end = after.find(['?', '#']).unwrap_or(after.len());
    let (path, more) = after.split_at(end);
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    let path = path.split('/').filter(|part| !part.is_empty()).collect();
    Some((host, path, !more.is_empty()))
}

/// Whether `label` is only the address of its own link: it is said as a person would.
pub fn is_bare_address(label: &str, link: &str) -> bool {
    let written = ["", "http://", "https://"];
    let same = |scheme: &&str| link.strip_prefix(*scheme) == Some(label);
    address(link).is_some() && written.iter().any(same)
}

/// An address as it is said: a place on a code host, a short address, or else its host.
pub(super) fn spoken_address(link: &str) -> String {
    let Some((host, path, more)) = address(link) else {
        return link.to_owned();
    };
    if let Some(place) = place_on_a_code_host(&host, &path) {
        return place;
    }
    let mut short = host.clone();
    for part in &path {
        short.push('/');
        short.push_str(part);
    }
    let fits = short.encode_utf16().count() <= SHORT_ADDRESS;
    if !more && path.len() <= 1 && fits {
        short
    } else {
        host
    }
}

fn place_on_a_code_host(host: &str, path: &[&str]) -> Option<String> {
    let site = match host {
        "github.com" => "GitHub",
        "gitlab.com" => "GitLab",
        _ => return None,
    };
    // GitLab nests its groups, and puts `-` between a project and its pages.
    let dash = path.iter().position(|part| *part == "-");
    let (project, page) = match dash.filter(|at| site == "GitLab" && *at > 0) {
        Some(dash) => (&path[..dash], &path[dash + 1..]),
        None if site == "GitLab" => (path, &[][..]),
        None => path.split_at(path.len().min(2)),
    };
    let repository = project.last()?;
    Some(match page {
        ["pull", id, ..] => format!("{repository} pull request {id}"),
        ["merge_requests", id, ..] => format!("{repository} merge request {id}"),
        ["issues", id, ..] => format!("{repository} issue {id}"),
        ["commit", id, ..] => {
            let short: String = id.chars().take(7).collect();
            format!("{repository} commit {short}")
        }
        ["blob", _, .., file] => format!("{file} in {repository}"),
        _ => format!("{repository} on {site}"),
    })
}

/// The name of a key's sign, in shortcuts such as ⌘K. An arrow is a key only after a modifier: in
/// "a → b", the voice reads it.
fn key_name(sign: char) -> Option<(&'static str, Key)> {
    Some(match sign {
        '⌘' => ("Command", Key::Modifier),
        '⌥' => ("Option", Key::Modifier),
        '⇧' => ("Shift", Key::Modifier),
        '⌃' => ("Control", Key::Modifier),
        '⎋' => ("Escape", Key::Other),
        '⏎' | '↵' => ("Return", Key::Other),
        '⌫' => ("Delete", Key::Other),
        '⌦' => ("Forward Delete", Key::Other),
        '⇥' => ("Tab", Key::Other),
        '↑' => ("Up", Key::Arrow),
        '↓' => ("Down", Key::Arrow),
        '←' => ("Left", Key::Arrow),
        '→' => ("Right", Key::Arrow),
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Modifier,
    Arrow,
    Other,
}

/// The names of the keys at the start of `text`, with the place of each: a run of modifiers and
/// the arrow after them, or one other key.
pub(super) fn keys(text: &[char]) -> Vec<&'static str> {
    let mut names = Vec::new();
    for sign in text {
        match key_name(*sign) {
            Some((name, Key::Modifier)) => names.push(name),
            Some((name, Key::Arrow)) if !names.is_empty() => {
                names.push(name);
                break;
            }
            Some((name, Key::Other)) if names.is_empty() => return vec![name],
            _ => break,
        }
    }
    names
}
