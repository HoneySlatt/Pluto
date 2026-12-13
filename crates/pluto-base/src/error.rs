//! Stable error codes (docs/adr/0060-errors-with-stable-string-codes-and-diagnostics.md).
//!
//! Every error a person, a script or another part may meet names an [`ErrorCode`]: a string
//! `<part>-<name>` in kebab case, its [`ErrorClass`], and its English text with `{argument}`
//! placeholders, which the command line prints until the interface translates codes. Each crate
//! declares its codes as constants, one `ErrorCode::new` each:
//!
//! ```
//! use pluto_base::error::{ErrorClass, ErrorCode};
//!
//! /// The code of a lock another process holds.
//! pub const LOCK_HELD: ErrorCode =
//!     ErrorCode::new("platform-lock-held", ErrorClass::TryAgain, "{path} is held by {holder}");
//! ```
//!
//! `scripts/error-codes.py` reads those declarations into the registry, `docs/error-codes.md`, and
//! checks that no code is declared twice, that a code's part is its crate's, and that a retired
//! code never comes back. A code is never reused.

use std::fmt;

/// What the one who meets an error can do about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorClass {
    /// Trying again later may succeed: a resource was busy.
    TryAgain,
    /// A person must act: change a setting, free space, update Pluto.
    PersonMustAct,
    /// Something outside Pluto failed or sent what it should not: the disk, a peer, a provider.
    Outside,
    /// A defect of Pluto's own.
    Defect,
}

/// A stable error code, its class and its English text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ErrorCode {
    name: &'static str,
    class: ErrorClass,
    english: &'static str,
}

impl ErrorCode {
    /// Declares a code. Its name must be kebab case with a part and a name, `<part>-<name>`, of
    /// lowercase ASCII letters and digits: a constant with another name does not compile.
    pub const fn new(name: &'static str, class: ErrorClass, english: &'static str) -> Self {
        assert!(
            is_valid_name(name),
            "an error code is <part>-<name>, in kebab case"
        );
        Self {
            name,
            class,
            english,
        }
    }

    /// The code, such as `platform-lock-held`.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// What the one who meets the error can do.
    pub const fn class(&self) -> ErrorClass {
        self.class
    }

    /// The English text, its `{argument}` placeholders not yet filled.
    pub const fn english(&self) -> &'static str {
        self.english
    }

    /// The English text with each `{name}` replaced by its argument; a placeholder without an
    /// argument stays as written, so that a missing one shows rather than vanishes.
    pub fn render(&self, arguments: &[(&str, &dyn fmt::Display)]) -> String {
        let mut text = String::with_capacity(self.english.len());
        let mut rest = self.english;
        while let Some(open) = rest.find('{') {
            text.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else {
                text.push_str(&rest[open..]);
                return text;
            };
            let placeholder = &after[..close];
            match arguments.iter().find(|(name, _)| *name == placeholder) {
                Some((_, value)) => text.push_str(&value.to_string()),
                None => text.push_str(&rest[open..open + close + 2]),
            }
            rest = &after[close + 1..];
        }
        text.push_str(rest);
        text
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name)
    }
}

/// `<part>-<name>`: lowercase ASCII letters and digits in words joined by single hyphens, at least
/// two words, the first starting with a letter. A valid Fluent message id too.
const fn is_valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_lowercase() {
        return false;
    }
    let mut hyphens = 0;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'-' {
            let last = index + 1 == bytes.len();
            if last || bytes[index + 1] == b'-' {
                return false;
            }
            hyphens += 1;
        } else if !(byte.is_ascii_lowercase() || byte.is_ascii_digit()) {
            return false;
        }
        index += 1;
    }
    hyphens >= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: ErrorCode = ErrorCode::new(
        "base-example",
        ErrorClass::Outside,
        "{path} failed: {reason}",
    );

    #[test]
    fn names_follow_the_part_and_name_form() {
        for valid in ["base-id-malformed", "platform-lock-held", "log-v2-entry"] {
            assert!(is_valid_name(valid), "{valid}");
        }
        for invalid in [
            "", "base", "Base-id", "base_id", "base.id", "-base-id", "base-id-", "base--id",
            "1base-id", "base-ïd",
        ] {
            assert!(!is_valid_name(invalid), "{invalid:?}");
        }
    }

    #[test]
    fn render_fills_each_placeholder_and_keeps_unknown_ones() {
        assert_eq!(
            EXAMPLE.render(&[("path", &"/tmp/x"), ("reason", &"disk full")]),
            "/tmp/x failed: disk full"
        );
        assert_eq!(EXAMPLE.render(&[("path", &1)]), "1 failed: {reason}");
        let unclosed = ErrorCode::new("base-unclosed", ErrorClass::Defect, "a {b");
        assert_eq!(unclosed.render(&[("b", &"x")]), "a {b");
    }

    #[test]
    fn a_code_shows_as_its_name() {
        assert_eq!(EXAMPLE.to_string(), "base-example");
        assert_eq!(EXAMPLE.class(), ErrorClass::Outside);
    }
}
