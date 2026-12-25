//! API keys in a pasted text, so that they stay out of the conversation, ported from upstream
//! `client-runtime/secretRequest.ts` (`detectPastedSecrets`): recognising them, storing one, and
//! the words a message carries in its place.
//!
//! Nothing here is `Debug` that holds a key, and a key is copied once, into memory that is wiped
//! when it is dropped.

use std::ops::Range;

use serde_json::{Value, json};
use zeroize::Zeroizing;

/// A line longer than this, in UTF-16 units as upstream counts them, holds no key.
const LONGEST_LINE: usize = 512;

/// The shortest key known, `sk_live_` and 24 characters: a shorter line is not read.
const SHORTEST_KEY: usize = 32;

/// What a key's random part looks like, so that names and readable slugs are not taken for keys.
enum Body {
    /// Its shape says enough.
    Any,
    /// Both cases, two capitals in a row and a digit.
    Mixed,
    /// The same without a digit, for an alphabet that has none.
    Letters,
}

/// A documented kind of key: whole tokens of known prefixes and lengths only, since a false
/// positive interrupts an ordinary paste.
struct Shape {
    name: &'static str,
    prefixes: &'static [&'static str],
    /// What ends the key after its random part.
    suffix: &'static str,
    /// Whether the part between the prefix and the suffix has the kind's length and alphabet.
    fits: fn(&[u8]) -> bool,
    body: Body,
}

const SHAPES: &[Shape] = &[
    Shape {
        name: "OPENROUTER_API_KEY",
        prefixes: &["sk-or-v1-"],
        suffix: "",
        fits: |body| body.len() == 64 && body.iter().all(is_hex),
        body: Body::Any,
    },
    Shape {
        name: "ANTHROPIC_API_KEY",
        prefixes: &["sk-ant-api03-", "sk-ant-admin01-"],
        suffix: "AA",
        fits: |body| body.len() == 93 && body.iter().all(is_url_safe),
        body: Body::Mixed,
    },
    Shape {
        name: "CLAUDE_CODE_OAUTH_TOKEN",
        prefixes: &["sk-ant-oat01-"],
        suffix: "",
        fits: |body| (80..=120).contains(&body.len()) && body.iter().all(is_url_safe),
        body: Body::Mixed,
    },
    Shape {
        name: "OPENAI_API_KEY",
        prefixes: &["sk-proj-", "sk-svcacct-", "sk-admin-"],
        suffix: "",
        fits: |body| {
            let mut halves = [74, 58].into_iter();
            halves.any(|first| {
                let (first, last) = around(body, first, OPENAI_MARK).unwrap_or_default();
                matches!(last.len(), 74 | 58) && first.iter().chain(last).all(is_url_safe)
            })
        },
        body: Body::Mixed,
    },
    Shape {
        name: "OPENAI_API_KEY",
        prefixes: &["sk-"],
        suffix: "",
        fits: |body| {
            let (first, last) = around(body, 20, OPENAI_MARK).unwrap_or_default();
            last.len() == 20 && first.iter().chain(last).all(u8::is_ascii_alphanumeric)
        },
        body: Body::Mixed,
    },
    Shape {
        name: "GITHUB_TOKEN",
        prefixes: &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"],
        suffix: "",
        fits: |body| alphanumeric(body, 36),
        body: Body::Mixed,
    },
    Shape {
        name: "GITHUB_TOKEN",
        prefixes: &["github_pat_"],
        suffix: "",
        fits: |body| {
            let (first, last) = around(body, 22, b"_").unwrap_or_default();
            alphanumeric(first, 22) && alphanumeric(last, 59)
        },
        body: Body::Mixed,
    },
    Shape {
        name: "GOOGLE_API_KEY",
        prefixes: &["AIza"],
        suffix: "",
        fits: |body| body.len() == 35 && body.iter().all(is_url_safe),
        body: Body::Mixed,
    },
    Shape {
        name: "GROQ_API_KEY",
        prefixes: &["gsk_"],
        suffix: "",
        fits: |body| alphanumeric(body, 52),
        body: Body::Mixed,
    },
    Shape {
        name: "XAI_API_KEY",
        prefixes: &["xai-"],
        suffix: "",
        fits: |body| alphanumeric(body, 80),
        body: Body::Mixed,
    },
    Shape {
        name: "HF_TOKEN",
        prefixes: &["hf_"],
        suffix: "",
        fits: |body| body.len() == 34 && body.iter().all(u8::is_ascii_alphabetic),
        body: Body::Letters,
    },
    Shape {
        name: "PERPLEXITY_API_KEY",
        prefixes: &["pplx-"],
        suffix: "",
        fits: |body| alphanumeric(body, 48),
        body: Body::Mixed,
    },
    Shape {
        name: "REPLICATE_API_TOKEN",
        prefixes: &["r8_"],
        suffix: "",
        fits: |body| alphanumeric(body, 37),
        body: Body::Mixed,
    },
    Shape {
        name: "STRIPE_SECRET_KEY",
        prefixes: &["sk_live_", "sk_test_", "rk_live_", "rk_test_"],
        suffix: "",
        fits: |body| (24..=247).contains(&body.len()) && body.iter().all(u8::is_ascii_alphanumeric),
        body: Body::Mixed,
    },
    Shape {
        name: "NPM_TOKEN",
        prefixes: &["npm_"],
        suffix: "",
        fits: |body| alphanumeric(body, 36),
        body: Body::Mixed,
    },
    Shape {
        name: "LINEAR_API_KEY",
        prefixes: &["lin_api_"],
        suffix: "",
        fits: |body| alphanumeric(body, 40),
        body: Body::Mixed,
    },
    Shape {
        name: "SENDGRID_API_KEY",
        prefixes: &["SG."],
        suffix: "",
        fits: |body| {
            let (first, last) = around(body, 22, b".").unwrap_or_default();
            last.len() == 43 && first.iter().chain(last).all(is_url_safe)
        },
        body: Body::Mixed,
    },
    Shape {
        name: "SLACK_TOKEN",
        prefixes: &["xoxb-", "xoxp-"],
        suffix: "",
        fits: is_slack,
        body: Body::Any,
    },
];

/// The letters in the middle of every key of OpenAI's.
const OPENAI_MARK: &[u8] = b"T3BlbkFJ";

/// Build tools ship the variables of these prefixes to the browser: a line that gives one holds a
/// value its owner already publishes.
const PUBLIC_PREFIXES: [&str; 9] = [
    "NEXT_PUBLIC_",
    "NUXT_PUBLIC_",
    "EXPO_PUBLIC_",
    "PUBLIC_",
    "VITE_",
    "REACT_APP_",
    "VUE_APP_",
    "GATSBY_",
    "STORYBOOK_",
];

fn is_hex(byte: &u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

fn is_url_safe(byte: &u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
}

fn is_word(byte: &u8) -> bool {
    byte.is_ascii_alphanumeric() || *byte == b'_'
}

/// What a shell skips between words.
fn is_blank(byte: &u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

fn alphanumeric(body: &[u8], length: usize) -> bool {
    body.len() == length && body.iter().all(u8::is_ascii_alphanumeric)
}

/// The `first` bytes and what follows `mark`, when it is right after them.
fn around<'a>(body: &'a [u8], first: usize, mark: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    let (first, rest) = body.split_at_checked(first)?;
    Some((first, rest.strip_prefix(mark)?))
}

/// Two or three groups of six digits or more, then the random part.
fn is_slack(body: &[u8]) -> bool {
    let groups: Vec<&[u8]> = body.splitn(5, |byte| *byte == b'-').collect();
    let Some((random, numbers)) = groups.split_last() else {
        return false;
    };
    let number = |group: &&[u8]| group.len() >= 6 && group.iter().all(u8::is_ascii_digit);
    matches!(numbers.len(), 2 | 3)
        && numbers.iter().all(number)
        && (24..=64).contains(&random.len())
        && random.iter().all(u8::is_ascii_alphanumeric)
}

/// Random bodies have both cases with two capitals in a row somewhere; camelCase names and
/// Title-Case slugs almost never do.
fn looks_random(body: &[u8], digit: bool) -> bool {
    body.iter().any(u8::is_ascii_lowercase)
        && body
            .windows(2)
            .any(|pair| pair.iter().all(u8::is_ascii_uppercase))
        && (!digit || body.iter().any(u8::is_ascii_digit))
}

/// Whether `text` starts as one of `SHAPES`' prefixes does, by two bytes: a test holds the two
/// together.
fn starts_as_a_key(text: &[u8]) -> bool {
    matches!(
        text,
        [b's' | b'r', b'k', ..]
            | [b'g', b'h' | b'i' | b's', ..]
            | [b'A', b'I', ..]
            | [b'x', b'a' | b'o', ..]
            | [b'h', b'f', ..]
            | [b'p' | b'n', b'p', ..]
            | [b'r', b'8', ..]
            | [b'l', b'i', ..]
            | [b'S', b'G', ..]
    )
}

/// Whether `line`, without the blanks before it, may be a key, alone or as a variable's value. It
/// reads the few bytes that tell: hardly any line of a log or of code is looked at further.
fn may_be_a_key(line: &[u8]) -> bool {
    if starts_as_a_key(line) {
        return true;
    }
    let mut rest = after(line, is_word);
    if line.starts_with(b"export") && rest.first().is_some_and(is_blank) {
        rest = after(after(rest, is_blank), is_word);
    }
    let Some(value) = after(rest, is_blank).strip_prefix(b"=") else {
        return false;
    };
    let value = after(value, is_blank);
    let quoted = value.strip_prefix(b"\"").or(value.strip_prefix(b"'"));
    starts_as_a_key(quoted.unwrap_or(value))
}

/// `text` without the bytes it starts with that `skipped` picks.
fn after(text: &[u8], skipped: fn(&u8) -> bool) -> &[u8] {
    let count = text.iter().take_while(|byte| skipped(byte)).count();
    &text[count..]
}

/// The usual name of the key that `value` is, whole.
fn shape_name(value: &str) -> Option<&'static str> {
    let bytes = value.as_bytes();
    let (shape, body) = SHAPES.iter().find_map(|shape| {
        let mut prefixes = shape.prefixes.iter();
        let rest = prefixes.find_map(|prefix| bytes.strip_prefix(prefix.as_bytes()))?;
        let body = rest.strip_suffix(shape.suffix.as_bytes())?;
        (shape.fits)(body).then_some((shape, body))
    })?;
    let random = match shape.body {
        Body::Any => true,
        Body::Mixed => looks_random(body, true),
        Body::Letters => looks_random(body, false),
    };
    random.then_some(shape.name)
}

/// The variable and the value of `NAME=value`, with `export`, quotes and a comment as a shell
/// allows them.
fn assignment(line: &str) -> Option<(&str, &str)> {
    let blank = [' ', '\t'];
    let exported = line
        .strip_prefix("export")
        .filter(|rest| rest.starts_with(blank));
    let line = exported.map_or(line, |rest| rest.trim_start_matches(blank));
    let (name, value) = line.split_once('=')?;
    let name = name.trim_end_matches(blank);
    if !is_name(name) {
        return None;
    }
    let value = value.trim_start_matches(blank);
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
    let value = quote.map_or(value, |quote| &value[quote.len_utf8()..]);
    let end = value
        .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '#'))
        .unwrap_or(value.len());
    let (value, rest) = value.split_at(end);
    let rest = match quote {
        Some(quote) => rest.strip_prefix(quote)?,
        None => rest,
    };
    let rest = rest.trim_start_matches(blank);
    (!value.is_empty() && (rest.is_empty() || rest.starts_with('#'))).then_some((name, value))
}

/// Whether `name` names a variable: a key may be given it.
pub fn is_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() <= 64
        && bytes.first().is_some_and(|first| !first.is_ascii_digit())
        && bytes.iter().all(is_word)
}

/// The name and the value of the key when `line` is one key of a known kind, alone or as one
/// `NAME=value`.
pub fn detect(line: &str) -> Option<(&str, &str)> {
    if line.len() < SHORTEST_KEY {
        return None;
    }
    // As JavaScript trims: a file's byte order mark too.
    let trimmed = |c: char| c.is_whitespace() || c == '\u{feff}';
    let line = line.trim_start_matches(trimmed);
    if !may_be_a_key(line.as_bytes()) {
        return None;
    }
    let line = line.trim_end_matches(trimmed);
    if line.len() < SHORTEST_KEY || line.len() > 3 * LONGEST_LINE {
        return None;
    }
    if line.len() > LONGEST_LINE && line.encode_utf16().count() > LONGEST_LINE {
        return None;
    }
    let Some((name, value)) = assignment(line) else {
        return shape_name(line).map(|name| (name, line));
    };
    let published = |prefix: &&str| {
        let start = name.as_bytes().get(..prefix.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
    };
    if PUBLIC_PREFIXES.iter().any(published) {
        return None;
    }
    let shape = shape_name(value)?;
    // The name is shown, and goes into the conversation: one that is a key itself is not kept.
    Some((
        if shape_name(name).is_some() {
            shape
        } else {
            name
        },
        value,
    ))
}

/// A key taken out of a paste. It is not `Debug`: nothing that holds one can be printed.
#[derive(Clone)]
pub struct PastedSecret {
    /// The paste's own name for it, or the usual one of its kind.
    pub name: String,
    /// The key alone.
    pub value: Zeroizing<String>,
    /// The line it came on, for whoever wants it pasted as it was.
    pub line: Zeroizing<String>,
}

/// A paste without its keys.
pub struct Split {
    /// In the paste's order.
    pub secrets: Vec<PastedSecret>,
    /// The other lines, exactly as they came; nothing when only blanks are left.
    pub text: String,
}

/// Takes the keys out of a paste, when it holds any: one per line, a line ending as `\n`, `\r\n` or
/// `\r`. In one pass, and nothing is copied until there is a key: most pastes hold none.
pub fn split(text: &str) -> Option<Split> {
    // A `\r` alone ends a line too: hardly any text has one, and most of the time goes into
    // finding where the lines end.
    let ends_alone = text.contains('\r');
    let mut secrets = Vec::new();
    let mut remaining = String::new();
    // What is before `kept` is in `remaining` already, or was a key's line.
    let (mut kept, mut at) = (0, 0);
    while at < text.len() {
        let rest = &text[at..];
        let end = if ends_alone {
            rest.find(['\n', '\r'])
        } else {
            rest.find('\n')
        };
        let line = &rest[..end.unwrap_or(rest.len())];
        let ending = match &rest.as_bytes()[line.len()..] {
            [b'\r', b'\n', ..] => 2,
            [] => 0,
            _ => 1,
        };
        let next = at + line.len() + ending;
        if let Some((name, value)) = detect(line) {
            secrets.push(PastedSecret {
                name: name.to_owned(),
                value: Zeroizing::new(value.to_owned()),
                line: Zeroizing::new(line.to_owned()),
            });
            remaining.push_str(&text[kept..at]);
            kept = next;
        }
        at = next;
    }
    if secrets.is_empty() {
        return None;
    }
    remaining.push_str(&text[kept..]);
    if remaining.trim().is_empty() {
        remaining.clear();
    }
    Some(Split {
        secrets,
        text: remaining,
    })
}

/// What `secrets.storePasted` takes: the thread whose agent will read the key, and the key.
pub fn store_payload(thread_id: &str, value: &str) -> Value {
    json!({"threadId": thread_id, "value": value})
}

/// The file `secrets.storePasted` kept the key in; `None` from an answer that names none.
pub fn stored_file(answer: &Value) -> Option<&str> {
    // A path that the reference could not hold on its line would be of no use to the agent.
    let file = answer["file"].as_str().map(str::trim);
    file.filter(|file| !file.is_empty() && !file.contains(['`', '\r', '\n']))
}

const REFERENCE_OPENS: &str = " (saved in `";
const REFERENCE_CLOSES: &str = "`; read it inside commands and never print it)";

/// What the message carries in place of a stored key: the file is all the agent needs.
pub fn reference(name: &str, file: &str) -> String {
    format!("{name}{REFERENCE_OPENS}{file}{REFERENCE_CLOSES}")
}

/// Whether `file` is one that the server keeps a pasted key in.
fn is_secret_file(file: &str) -> bool {
    let mut parts = file.rsplitn(4, ['/', '\\']);
    let name = parts.next().unwrap_or_default();
    let folders = (parts.next(), parts.next());
    name.len() == 32
        && name.as_bytes().iter().all(is_hex)
        && folders == (Some("files"), Some("secrets"))
        && parts.next().is_some_and(|above| !above.is_empty())
        && !file.contains(['\r', '\n'])
}

/// The names of the stored keys that `text` refers to, and where each reference is.
pub fn references(text: &str) -> Vec<(&str, Range<usize>)> {
    let found = text.match_indices(REFERENCE_OPENS).filter_map(|(at, _)| {
        let before = &text.as_bytes()[..at];
        let word = before.iter().rev().take_while(|byte| is_word(byte)).count();
        let name = &text[at - word..at];
        let rest = &text[at + REFERENCE_OPENS.len()..];
        let (file, _) = rest.split_once('`')?;
        let closed = rest[file.len()..].starts_with(REFERENCE_CLOSES);
        let end = at + REFERENCE_OPENS.len() + file.len() + REFERENCE_CLOSES.len();
        (is_name(name) && is_secret_file(file) && closed).then_some((name, at - word..end))
    });
    found.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made up, and put together at run time: no scanner may take this file for a leak.
    fn hex(length: usize) -> String {
        "0123456789abcdef".repeat(8)[..length].to_owned()
    }

    fn base62(length: usize) -> String {
        "aB3dEF5gH7jK9mN1pQ2rS4tU6vW8xY0zA".repeat(8)[..length].to_owned()
    }

    fn letters(length: usize) -> String {
        "aBCdefGH".repeat(5)[..length].to_owned()
    }

    fn google() -> String {
        format!("AIza{}", base62(35))
    }

    fn name_of(text: &str) -> Option<&str> {
        detect(text).map(|(name, _)| name)
    }

    #[test]
    fn a_known_key_is_named_after_its_kind() {
        let key = format!("sk-or-v1-{}", hex(64));
        assert_eq!(
            detect(&format!("{key}\n")),
            Some(("OPENROUTER_API_KEY", key.as_str()))
        );
        let project = |half: usize, other: usize| {
            format!("sk-proj-{}T3BlbkFJ{}", base62(half), base62(other))
        };
        for (key, name) in [
            (format!("ghp_{}", base62(36)), "GITHUB_TOKEN"),
            (
                format!("sk-ant-api03-{}AA", base62(93)),
                "ANTHROPIC_API_KEY",
            ),
            (project(74, 74), "OPENAI_API_KEY"),
            (format!("hf_{}", letters(34)), "HF_TOKEN"),
            (google(), "GOOGLE_API_KEY"),
            // The kinds that upstream's tests leave out.
            (
                format!("sk-ant-admin01-{}AA", base62(93)),
                "ANTHROPIC_API_KEY",
            ),
            (
                format!("sk-ant-oat01-{}", base62(80)),
                "CLAUDE_CODE_OAUTH_TOKEN",
            ),
            (
                format!("sk-ant-oat01-{}", base62(120)),
                "CLAUDE_CODE_OAUTH_TOKEN",
            ),
            (project(58, 58), "OPENAI_API_KEY"),
            (project(74, 58), "OPENAI_API_KEY"),
            (project(58, 74), "OPENAI_API_KEY"),
            (
                format!("sk-{}T3BlbkFJ{}", base62(20), base62(20)),
                "OPENAI_API_KEY",
            ),
            (
                format!("github_pat_{}_{}", base62(22), base62(59)),
                "GITHUB_TOKEN",
            ),
            (format!("gsk_{}", base62(52)), "GROQ_API_KEY"),
            (format!("xai-{}", base62(80)), "XAI_API_KEY"),
            (format!("pplx-{}", base62(48)), "PERPLEXITY_API_KEY"),
            (format!("r8_{}", base62(37)), "REPLICATE_API_TOKEN"),
            (format!("sk_live_{}", base62(24)), "STRIPE_SECRET_KEY"),
            (format!("rk_test_{}", base62(247)), "STRIPE_SECRET_KEY"),
            (format!("npm_{}", base62(36)), "NPM_TOKEN"),
            (format!("lin_api_{}", base62(40)), "LINEAR_API_KEY"),
            (
                format!("SG.{}.{}", base62(22), base62(43)),
                "SENDGRID_API_KEY",
            ),
            (
                format!("xoxb-{}-{}-{}", "123456", "1234567", base62(24)),
                "SLACK_TOKEN",
            ),
            (
                format!("xoxp-{0}-{0}-{0}-{1}", "123456", hex(32)),
                "SLACK_TOKEN",
            ),
        ] {
            assert_eq!(detect(&key), Some((name, key.as_str())), "{name}");
            // One character more or less is no key of that kind, nor is one inside other words.
            if !matches!(
                name,
                "CLAUDE_CODE_OAUTH_TOKEN" | "STRIPE_SECRET_KEY" | "SLACK_TOKEN"
            ) {
                assert_eq!(name_of(&format!("{key}a")), None, "{name}, longer");
                assert_eq!(name_of(&key[..key.len() - 1]), None, "{name}, shorter");
            }
            assert_eq!(name_of(&format!("my {key}")), None, "{name}, in a sentence");
        }
    }

    #[test]
    fn a_kind_of_several_lengths_stops_at_its_bounds() {
        for key in [
            format!("sk-ant-oat01-{}", base62(79)),
            format!("sk-ant-oat01-{}", base62(121)),
            format!("sk_live_{}", base62(23)),
            format!("sk_live_{}", base62(248)),
            format!("xoxb-{}-{}-{}", "123456", "1234567", base62(23)),
            format!("xoxb-{}-{}-{}", "123456", "12345", base62(24)),
            format!("xoxb-{}-{}", "123456", base62(24)),
            format!("xoxb-{0}-{0}-{0}-{0}-{1}", "123456", base62(24)),
            format!("sk-proj-{}T3BlbkFJ{}", base62(74), base62(73)),
        ] {
            assert_eq!(name_of(&key), None, "{} characters", key.len());
        }
    }

    #[test]
    fn an_assignment_keeps_its_own_name() {
        let key = format!("gsk_{}", base62(52));
        assert_eq!(
            detect(&format!("MY_GROQ=\"{key}\"")),
            Some(("MY_GROQ", key.as_str()))
        );
        assert_eq!(
            name_of(&format!("GOOGLE_API_KEY={}", google())),
            Some("GOOGLE_API_KEY")
        );
        for line in [
            format!("export MY_GROQ='{key}'"),
            format!("  export\t MY_GROQ \t= {key} # the team's"),
            format!("MY_GROQ={key}#x"),
            format!("\u{feff}MY_GROQ={key}"),
        ] {
            assert_eq!(detect(&line), Some(("MY_GROQ", key.as_str())));
        }
        for line in [
            format!("MY_GROQ=\"{key}"),
            format!("MY_GROQ=\"{key}'"),
            format!("MY_GROQ={key} {key}"),
            format!("MY-GROQ={key}"),
            format!("1GROQ={key}"),
            format!("{}={key}", "A".repeat(65)),
            format!("={key}"),
            format!("MY_GROQ: {key}"),
        ] {
            assert_eq!(name_of(&line), None);
        }
    }

    /// The name is on the screen and in the conversation, where no key goes.
    #[test]
    fn a_name_that_is_a_key_is_not_kept() {
        let line = format!("ghp_{}={}", base62(36), google());
        assert_eq!(name_of(&line), Some("GOOGLE_API_KEY"));
    }

    #[test]
    fn a_mixed_paste_loses_its_keys_alone() {
        let key = format!("ghp_{}", base62(36));
        let assignment = format!("export GITHUB_TOKEN = \"{key}\" # primary");
        let second = format!("ghp_9{}", base62(35));
        let public = format!("VITE_KEY={}", google());
        let paste = format!("# config\r\n{assignment}\r\n{public}\r\n{second}\r\nPORT=3000");
        let split = split(&paste).expect("two keys");
        let found: Vec<(&str, &str, &str)> = split
            .secrets
            .iter()
            .map(|s| (s.name.as_str(), s.value.as_str(), s.line.as_str()))
            .collect();
        assert!(
            found
                == [
                    ("GITHUB_TOKEN", key.as_str(), assignment.as_str()),
                    ("GITHUB_TOKEN", second.as_str(), second.as_str()),
                ],
            "the keys, in order"
        );
        assert_eq!(split.text, format!("# config\r\n{public}\r\nPORT=3000"));
    }

    #[test]
    fn what_is_left_of_a_paste_is_exact_or_nothing() {
        let key = google();
        let left = |text: &str| split(text).map(|split| (split.secrets.len(), split.text));
        assert_eq!(left(&key), Some((1, String::new())));
        assert_eq!(left(&format!("\n\n{key}\n  \n")), Some((1, String::new())));
        assert_eq!(left(&format!("a\r{key}\rb")), Some((1, "a\rb".into())));
        assert_eq!(left(&format!("a\n{key}")), Some((1, "a\n".into())));
        assert_eq!(
            left(&format!("{key}\n\n  a\n")),
            Some((1, "\n  a\n".into()))
        );
        assert_eq!(
            left(&format!("é\n{key}\n日本")),
            Some((1, "é\n日本".into()))
        );
        for none in ["", "\n", "\r\n\r", "a", "a\nb\r\n"] {
            assert_eq!(left(none), None);
        }
    }

    #[test]
    fn a_name_that_a_build_tool_publishes_is_left_alone() {
        for name in [
            "NEXT_PUBLIC_FIREBASE_API_KEY",
            "VITE_GOOGLE_MAPS_KEY",
            "EXPO_PUBLIC_KEY",
            "NUXT_PUBLIC_KEY",
            "PUBLIC_KEY",
            "REACT_APP_KEY",
            "VUE_APP_KEY",
            "GATSBY_KEY",
            "STORYBOOK_KEY",
            "vite_key",
        ] {
            assert_eq!(name_of(&format!("{name}={}", google())), None, "{name}");
        }
        let line = format!("MY_PUBLIC_KEY={}", google());
        assert_eq!(name_of(&line), Some("MY_PUBLIC_KEY"));
    }

    #[test]
    fn prose_hashes_ids_links_code_and_unknown_shapes_are_left_alone() {
        let slug = "My-Readable-Project-Name-2024-".repeat(4);
        for text in [
            "a7f3c9e1b2d4f6a8c0e2b4d6f8a0c2e4b6d8f0a2",
            "3f2b8c1e-9d4a-4b7e-8f6c-2a1d0e9b7c5f",
            "https://openrouter.ai/keys",
            &format!("Here is my key: sk-or-v1-{}", hex(64)),
            &format!("sk-or-v1-{0} sk-or-v1-{0}", hex(64)),
            "const key = process.env.OPENROUTER_API_KEY;",
            "sk-proj-this-is-the-name-of-a-very-long-project-slug",
            "sk-proj-My-Project-2024-backend-service-deployment-config",
            &format!("sk-ant-api03-{}AA", &slug[..93]),
            "sk_test_RunIntegrationSuiteV2Final",
            "hf_DownloadPretrainedWeightsV2Local12",
            &format!("ghp_{}", "a".repeat(36)),
            &format!("API_KEY={}", hex(40)),
            &base62(48),
            // Letters that are not one byte long, where the kinds are cut.
            &format!("sk-{}", "é".repeat(24)),
            &format!("sk-proj-{}", "日".repeat(60)),
            &format!("ghp_{}é", base62(34)),
        ] {
            assert_eq!(name_of(text), None, "{text}");
        }
    }

    #[test]
    fn a_line_too_long_for_a_key_is_left_alone() {
        let line =
            |filling: &str, count: usize| format!("KEY={} # {}", google(), filling.repeat(count));
        // "KEY=", the key's 39 characters and " # " take 46 of the 512.
        assert_eq!(name_of(&line("x", 466)), Some("KEY"));
        assert_eq!(name_of(&line("x", 467)), None);
        // Counted as upstream counts them, not in bytes.
        assert_eq!(name_of(&line("日", 466)), Some("KEY"));
        assert_eq!(name_of(&line("日", 467)), None);
        assert_eq!(name_of(&line("日", 5_000)), None);
    }

    #[test]
    fn a_name_is_a_variables() {
        for name in ["A", "_", "MY_KEY", "my_key2", &"A".repeat(64)] {
            assert!(is_name(name), "{name}");
        }
        for name in ["", "1A", "MY-KEY", "MY KEY", "É", " A", &"A".repeat(65)] {
            assert!(!is_name(name), "{name}");
        }
    }

    #[test]
    fn a_key_is_stored_by_its_thread_and_value_alone() {
        assert_eq!(
            store_payload("t", "made up"),
            json!({"threadId": "t", "value": "made up"})
        );
        assert_eq!(
            stored_file(&json!({"file": "/d/secrets/files/x"})),
            Some("/d/secrets/files/x")
        );
        for answer in [
            json!(null),
            json!({}),
            json!({"file": null}),
            json!({"file": 3}),
            json!({"file": "  "}),
            json!({"file": "a`b"}),
            json!({"file": "a\nb"}),
            json!([]),
        ] {
            assert_eq!(stored_file(&answer), None, "{answer}");
        }
    }

    #[test]
    fn a_reference_is_found_where_it_was_written() {
        let unix = format!("/data/secrets/files/{}", hex(32));
        let windows = format!("C:\\data\\secrets\\files\\{}", hex(32));
        let first = reference("MY_KEY", &unix);
        assert_eq!(
            first,
            format!("MY_KEY (saved in `{unix}`; read it inside commands and never print it)")
        );
        let second = reference("OTHER", &windows);
        let text = format!("é use {first} and {second}.");
        let found = references(&text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, "MY_KEY");
        assert_eq!(text[found[0].1.clone()], first);
        assert_eq!(found[1].0, "OTHER");
        assert_eq!(text[found[1].1.clone()], second);
    }

    #[test]
    fn what_only_looks_like_a_reference_is_text() {
        let file = |name: &str| format!("/data/secrets/files/{name}");
        for text in [
            String::new(),
            REFERENCE_OPENS.to_owned(),
            format!("KEY{REFERENCE_OPENS}"),
            reference("1KEY", &file(&hex(32))),
            reference(&"A".repeat(65), &file(&hex(32))),
            reference("KEY", &file(&hex(31))),
            reference("KEY", &file(&"g".repeat(32))),
            reference("KEY", &format!("secrets/files/{}", hex(32))),
            reference("KEY", &format!("/data/secrets/{}", hex(32))),
            reference("KEY", &format!("/a\nb/secrets/files/{}", hex(32))),
            format!("KEY{REFERENCE_OPENS}{}`; read it", file(&hex(32))),
        ] {
            assert!(references(&text).is_empty(), "{text}");
        }
    }

    /// The largest pastes too: what is not a key costs nothing but its reading.
    #[test]
    fn a_huge_paste_is_split_as_a_small_one() {
        let without = "a line of a log, long enough to be read for a key\n".repeat(20_000);
        let half = without.len() / 2;
        let paste = format!(
            "{}{}\n{}{}",
            &without[..half],
            google(),
            &without[half..],
            google()
        );
        let split = split(&paste).expect("two keys");
        assert_eq!(split.secrets.len(), 2);
        assert!(split.text == without);
    }

    /// The first look at a line knows every kind.
    #[test]
    fn every_kind_starts_as_a_key() {
        for shape in SHAPES {
            for prefix in shape.prefixes {
                assert!(starts_as_a_key(prefix.as_bytes()), "{prefix}");
            }
        }
    }

    /// The first look lets through whatever a full reading takes for a key.
    #[test]
    fn a_first_look_misses_no_key() {
        let key = google();
        let mut lines = Vec::new();
        for before in ["", " ", "\t \t", "\u{a0}", "\u{feff}", "\u{2003} "] {
            lines.push((format!("{before}{key} \u{a0}"), "GOOGLE_API_KEY"));
            for export in ["", "export ", "export\t \t"] {
                for equals in ["=", " =", "= ", " \t=\t "] {
                    for quote in ["", "\"", "'"] {
                        let value = format!("{quote}{key}{quote}");
                        for after in ["", "  ", " # its use", "#its use"] {
                            let line = format!("{before}{export}MINE{equals}{value}{after}");
                            lines.push((line, "MINE"));
                        }
                    }
                }
            }
        }
        lines.push((format!("export={key}"), "export"));
        lines.push((format!("exported={key}"), "exported"));
        lines.push((format!("_1={key}"), "_1"));
        for (line, name) in lines {
            assert_eq!(detect(&line), Some((name, key.as_str())), "{line:?}");
        }
    }

    /// A line may end in three ways, all of them in one paste.
    #[test]
    fn every_line_ending_ends_a_line() {
        let key = google();
        let paste = format!("a\r\n{key}\r\nb\r{key}\rc\n{key}\n\r{key}\r\r\nd");
        let split = split(&paste).expect("four keys");
        assert_eq!(split.secrets.len(), 4);
        assert_eq!(split.text, "a\r\nb\rc\n\r\r\nd");
    }
}
