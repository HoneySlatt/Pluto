//! How a line's JSON is written, and how JSON from outside is made fit to sit in a line
//! (docs/adr/0076-the-session-logs-format.md).
//!
//! serde_json already escapes `"`, `\` and the control characters below U+0020, so no string can
//! end a line. [`LineFormatter`] also escapes U+2028, U+2029 and U+0085, which some line readers
//! (Python's `splitlines`, JavaScript before ES2019) take for line ends. Raw JSON from outside, such
//! as a tool's input, enters an entry only through [`RawJson::from_json_text`], which checks it,
//! drops the whitespace between its tokens (a pretty-printed value would hold line feeds) and
//! escapes the same three characters, without reordering anything.

use std::fmt;
use std::io;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

/// The characters escaped beyond serde_json's own: they end a line for some readers.
fn needs_escape(character: char) -> bool {
    matches!(character, '\u{2028}' | '\u{2029}' | '\u{0085}')
}

/// serde_json's compact formatter, with [`needs_escape`]'s characters escaped as `\uXXXX`.
pub(crate) struct LineFormatter;

impl serde_json::ser::Formatter for LineFormatter {
    fn write_string_fragment<W>(&mut self, writer: &mut W, fragment: &str) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        let mut rest = fragment;
        while let Some(position) = rest.find(needs_escape) {
            writer.write_all(&rest.as_bytes()[..position])?;
            let character = rest[position..].chars().next().unwrap_or('\u{2028}');
            write!(writer, "\\u{:04x}", u32::from(character))?;
            rest = &rest[position + character.len_utf8()..];
        }
        writer.write_all(rest.as_bytes())
    }
}

/// Serialises `value` as one compact line's worth of JSON, with [`LineFormatter`].
pub(crate) fn to_line_json<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(256);
    let mut serializer = serde_json::Serializer::with_formatter(&mut bytes, LineFormatter);
    value.serialize(&mut serializer)?;
    Ok(bytes)
}

/// A JSON value kept as its text, compact and fit for a line: the exact bytes a tool's input or a
/// detail had, less the whitespace between tokens. Kept as text rather than parsed, so that no
/// library's map order changes it, and its digest stays the same in every build.
#[derive(Clone)]
pub struct RawJson(Box<RawValue>);

impl RawJson {
    /// `text` checked as one JSON value, then made compact and fit for a line. Refused when it is
    /// not JSON.
    pub fn from_json_text(text: &str) -> serde_json::Result<Self> {
        // Parsed whole, not skipped: only decoding a string refuses a lone surrogate's escape,
        // which no valid text holds and serde_json would refuse when the line is read.
        serde_json::from_str::<serde_json::Value>(text)?;
        let compact = compact(text);
        RawValue::from_string(compact).map(Self)
    }

    /// The JSON text.
    pub fn get(&self) -> &str {
        self.0.get()
    }
}

impl PartialEq for RawJson {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl Eq for RawJson {}

impl fmt::Debug for RawJson {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.get())
    }
}

impl Serialize for RawJson {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for RawJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // What a line holds was made fit when it was written; a value read from elsewhere goes
        // through the same check before it can be written again.
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        if raw.get().contains(['\n', '\r']) || raw.get().contains(needs_escape) {
            RawValue::from_string(compact(raw.get()))
                .map(Self)
                .map_err(serde::de::Error::custom)
        } else {
            Ok(Self(raw))
        }
    }
}

/// `text`, valid JSON, without the whitespace between its tokens, and with [`needs_escape`]'s
/// characters inside strings escaped. Nothing else changes, so neither order nor numbers move.
fn compact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for character in text.chars() {
        if in_string {
            if escaped {
                escaped = false;
                out.push(character);
            } else if character == '\\' {
                escaped = true;
                out.push(character);
            } else if character == '"' {
                in_string = false;
                out.push(character);
            } else if needs_escape(character) {
                out.push_str(&format!("\\u{:04x}", u32::from(character)));
            } else {
                out.push(character);
            }
        } else if character == '"' {
            in_string = true;
            out.push(character);
        } else if !matches!(character, ' ' | '\t' | '\n' | '\r') {
            out.push(character);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_separators_are_escaped_and_control_characters_too() {
        let text = "a\u{2028}b\u{2029}c\u{85}d\ne\u{1}f";
        let bytes = to_line_json(text).unwrap();
        let line = String::from_utf8(bytes).unwrap();
        assert_eq!(line, r#""a\u2028b\u2029c\u0085d\ne\u0001f""#);
        let back: String = serde_json::from_str(&line).unwrap();
        assert_eq!(back, text);
    }

    #[test]
    fn raw_json_is_compacted_without_reordering_or_changing_numbers() {
        let text = "{\n  \"b\": 1.50,\n  \"a\": [ 1 , \"x y\\n\" ],\n  \"c\": \"\u{2028}\"\n}";
        let raw = RawJson::from_json_text(text).unwrap();
        assert_eq!(raw.get(), r#"{"b":1.50,"a":[1,"x y\n"],"c":"\u2028"}"#);
    }

    #[test]
    fn raw_json_refuses_what_is_not_json() {
        for text in ["", "{", "{\"a\":1} {}", "nul", "\"\\ud800\""] {
            assert!(RawJson::from_json_text(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn strings_with_escaped_quotes_survive_compaction() {
        let text = r#"{ "a" : "q\" \\ " , "b":"\\" }"#;
        let raw = RawJson::from_json_text(text).unwrap();
        assert_eq!(raw.get(), r#"{"a":"q\" \\ ","b":"\\"}"#);
    }
}
