//! What fuzzing calls, and the replay of what it found
//! ([ADR-0048](../../../docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)).
//!
//! Compiled under the `fuzzing` feature, which the targets in `fuzz/` turn on, and in tests.
//! Each `pub fn` taking `&[u8]` is a target's entry point: it reads the fuzzer's bytes as the
//! arguments the functions take, calls them as their callers do, and checks what must hold.
//! A panic is a finding.

use std::path::Path;

/// A fuzzer's bytes read as arguments: numbers from the front, then text, in parts split at
/// each NUL.
pub struct Input<'a> {
    data: &'a [u8],
}

impl<'a> Input<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    /// A number from the next two bytes (0 once they run out).
    pub fn number(&mut self) -> usize {
        let (taken, rest) = self.data.split_at(self.data.len().min(2));
        self.data = rest;
        taken
            .iter()
            .rev()
            .fold(0, |number, byte| number << 8 | usize::from(*byte))
    }

    /// The rest as text, invalid UTF-8 replaced, cut into `count` parts at the first NULs; the
    /// missing parts are empty.
    pub fn texts(&self, count: usize) -> Vec<String> {
        let text = String::from_utf8_lossy(self.data);
        let mut parts: Vec<String> = text.splitn(count, '\0').map(str::to_owned).collect();
        parts.resize(count, String::new());
        parts
    }

    /// The rest as one text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(self.data).into_owned()
    }

    /// The rest as bytes.
    pub fn bytes(&self) -> &'a [u8] {
        self.data
    }
}

/// The char boundary of `text` at or before `byte`, `byte` taken modulo the text's length plus
/// one: a cursor the interface could hold.
pub fn boundary(text: &str, byte: usize) -> usize {
    let mut at = byte % (text.len() + 1);
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Feeds `run` each input kept under `fuzz/regressions/<target>/`, `root` being the
/// workspace's root, in the order of their names, and fails naming every one that fails. A
/// missing or empty folder fails too: a target renamed must not stop being replayed. An input
/// that overflows the stack aborts the test's process instead, which fails it all the same.
pub fn replay(root: &Path, target: &str, run: fn(&[u8])) {
    let folder = root.join("fuzz/regressions").join(target);
    let mut paths: Vec<_> = std::fs::read_dir(&folder)
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "{} holds no input", folder.display());
    let failed: Vec<String> = paths
        .iter()
        .filter(|path| {
            let input = std::fs::read(path).unwrap();
            std::panic::catch_unwind(|| run(&input)).is_err()
        })
        .map(|path| path.display().to_string())
        .collect();
    assert!(failed.is_empty(), "these fail again: {failed:?}");
}

/// Agents' and servers' text, through the core's parsers.
pub fn core_text(data: &[u8]) {
    let mut input = Input::new(data);
    let cursor = input.number();
    let [text, other] = <[String; 2]>::try_from(input.texts(2)).unwrap();

    for file in crate::diff::parse(&text) {
        let _ = file;
    }
    if let Some(program) = crate::timeline::command_program(&text) {
        assert!(!program.is_empty());
    }
    let _ = crate::timeline::live_thought_line(&text);
    let _ = crate::timeline::thread_read_prefix(&text);
    let _ = crate::timeline::parse_time(&text);
    let _ = crate::tool_presentation::t3_tool(&text);
    let _ = crate::tool_presentation::pull_request_number(&text);
    let _ =
        crate::tool_presentation::classify(Some(&text), Some(&other), Some(&text), Some(&other));
    let _ = crate::model::subagent_display_title(&text);
    let _ = crate::media::percent_decode(&text);
    let _ = crate::media::classify(&text, Some(&other));
    let _ = crate::media::segments(&text);
    let _ = crate::media::remote_image_url(&text);
    let _ = crate::context::sanitize_label(&text, &other);
    for reference in crate::context::collect(&text) {
        let _ = reference;
    }
    let records: Vec<serde_json::Value> = serde_json::from_str(&other).unwrap_or_default();
    let _ = crate::context::legacy_text(&text, &records);
    let _ = crate::context::referenced(&text, &records);
    let at = boundary(&text, cursor);
    let (prompt, caret) = crate::context::insert_reference(&text, at, &other);
    assert!(prompt.is_char_boundary(caret), "{caret} in {prompt:?}");
    let _ = crate::change_request::parse_change_request_url(&text);
    let _ = crate::change_request::parse_pull_request_reference(&text);
    let _ = crate::change_request::resolve_link_input(&text, None);
    let _ = crate::protocol::frames(&text);
    let _ = crate::protocol::socket_url(&text);
    let _ = crate::http::is_public_host(&text);
}

/// An HTTP answer's bytes, as a server sends them.
pub fn core_http(data: &[u8]) {
    crate::http::fuzz(data);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    #[test]
    fn what_fuzzing_found_in_core_text_stays_fixed() {
        replay(root(), "core-text", core_text);
    }

    #[test]
    fn what_fuzzing_found_in_core_http_stays_fixed() {
        replay(root(), "core-http", core_http);
    }

    #[test]
    fn inputs_read_as_arguments() {
        let mut input = Input::new(b"\x01\x02a\0b\0c");
        assert_eq!(input.number(), 0x0201);
        assert_eq!(input.texts(2), ["a", "b\0c"]);
        assert_eq!(input.texts(4), ["a", "b", "c", ""]);
        assert_eq!(Input::new(b"\x07").number(), 7);
        assert_eq!(boundary("é", 1), 0);
        assert_eq!(boundary("ab", 7), 1);
    }
}
