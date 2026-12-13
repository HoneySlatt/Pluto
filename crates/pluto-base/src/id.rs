//! Typed identifiers in UUID v7 (docs/adr/0064-identifiers-uuid-v7.md).
//!
//! An id is made from its inputs, the time in milliseconds since the Unix epoch and 10 random
//! bytes, which its caller reads at the edges: this crate reads no clock and no random source. Its
//! text is the canonical lowercase form, `0193d4a1-7c2e-7b3f-9a1d-5e8f2c4b6a10`, and parsing accepts
//! that form alone, of version 7. Each kind is its own type, so that a session's id is never taken
//! for a command's.

use std::fmt;

use uuid::{Uuid, Variant};

use crate::error::{ErrorClass, ErrorCode};

/// The code of a text that is not an id of the expected form.
pub const ID_MALFORMED: ErrorCode = ErrorCode::new(
    "base-id-malformed",
    ErrorClass::Outside,
    "{text} is not a {kind}: an id is a UUID v7 in lowercase, such as 0193d4a1-7c2e-7b3f-9a1d-5e8f2c4b6a10",
);

/// A text that is not an id of the expected kind's form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdError {
    kind: &'static str,
    /// The text's first characters, escaped: it came from outside, and is kept cut, never whole.
    shown: String,
}

/// How many characters of a malformed text an error keeps.
const SHOWN_CHARACTERS: usize = 64;

impl IdError {
    /// The error's code: [`ID_MALFORMED`].
    pub const fn code(&self) -> ErrorCode {
        ID_MALFORMED
    }
}

impl fmt::Display for IdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&ID_MALFORMED.render(&[("text", &self.shown), ("kind", &self.kind)]))
    }
}

impl std::error::Error for IdError {}

/// Parses `text` as a UUID v7 in canonical lowercase text, or says why not.
fn parse_v7(text: &str, kind: &'static str) -> Result<Uuid, IdError> {
    let malformed = || IdError {
        kind,
        shown: text
            .chars()
            .take(SHOWN_CHARACTERS)
            .collect::<String>()
            .escape_debug()
            .to_string(),
    };
    let uuid = Uuid::try_parse(text).map_err(|_| malformed())?;
    let canonical =
        text.len() == 36 && uuid.hyphenated().encode_lower(&mut Uuid::encode_buffer()) == text;
    if canonical && uuid.get_version_num() == 7 && uuid.get_variant() == Variant::RFC4122 {
        Ok(uuid)
    } else {
        Err(malformed())
    }
}

/// Defines one kind of id: a UUID v7 in a type of its own.
macro_rules! id_kind {
    ($(#[$documentation:meta])* $name:ident, $kind:literal) => {
        $(#[$documentation])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Uuid);

        impl $name {
            /// The id made at `unix_millis` (milliseconds since the Unix epoch, of which the id
            /// keeps the low 48 bits) with 10 random bytes, both given by the caller.
            pub fn from_parts(unix_millis: u64, random: [u8; 10]) -> Self {
                Self(uuid::Builder::from_unix_timestamp_millis(unix_millis, &random).into_uuid())
            }

            /// The id written in `text`, which must be a UUID v7 in canonical lowercase form.
            pub fn parse(text: &str) -> Result<Self, IdError> {
                parse_v7(text, $kind).map(Self)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0.hyphenated(), formatter)
            }
        }

        impl std::str::FromStr for $name {
            type Err = IdError;

            fn from_str(text: &str) -> Result<Self, IdError> {
                Self::parse(text)
            }
        }
    };
}

id_kind!(
    /// A session's id: one session of an agent, its log and its folder
    /// (docs/adr/0033-one-pluto-agent-process-per-session.md).
    SessionId,
    "session id"
);

id_kind!(
    /// A command's id, chosen by the client that sends it, so that a retry acts once
    /// (docs/adr/0068-the-command-line-and-pluto-agent.md). A v7, as every id: a client in
    /// another language makes one too (a v4 from `crypto.randomUUID()` is refused).
    CommandId,
    "command id"
);

#[cfg(test)]
mod tests {
    use super::*;

    const RANDOM: [u8; 10] = [0x5a, 0x1d, 0x5e, 0x8f, 0x2c, 0x4b, 0x6a, 0x10, 0x33, 0xc7];

    #[test]
    fn an_id_from_given_inputs_is_the_same_everywhere() {
        let id = SessionId::from_parts(1_734_048_000_123, RANDOM);
        assert_eq!(id.to_string(), "0193bd50-a87b-7a1d-9e8f-2c4b6a1033c7");
        assert_eq!(SessionId::parse(&id.to_string()), Ok(id));
    }

    #[test]
    fn ids_sort_by_their_time() {
        let earlier = CommandId::from_parts(1_000, [0xff; 10]);
        let later = CommandId::from_parts(1_001, [0x00; 10]);
        assert!(earlier < later);
    }

    #[test]
    fn parsing_accepts_only_the_canonical_lowercase_v7() {
        let canonical = "0193bd50-a87b-7a1d-9e8f-2c4b6a1033c7";
        assert!(SessionId::parse(canonical).is_ok());
        for refused in [
            "",
            "0193BF86-D67B-75A1-9D5E-8F2C4B6A1033", // uppercase
            "{0193bd50-a87b-7a1d-9e8f-2c4b6a1033c7}", // braces
            "0193bf86d67b75a19d5e8f2c4b6a1033",     // no hyphens
            "urn:uuid:0193bd50-a87b-7a1d-9e8f-2c4b6a1033c7",
            "0193bf86-d67b-45a1-9d5e-8f2c4b6a1033", // version 4
            "0193bf86-d67b-75a1-cd5e-8f2c4b6a1033", // another variant
            "0193bf86-d67b-75a1-9d5e-8f2c4b6a103",  // short
            " 0193bd50-a87b-7a1d-9e8f-2c4b6a1033c7",
        ] {
            assert!(SessionId::parse(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn a_malformed_id_names_its_kind_and_its_code() {
        let error = CommandId::parse("1").unwrap_err();
        assert_eq!(error.code().name(), "base-id-malformed");
        assert!(
            error.to_string().starts_with("1 is not a command id"),
            "{error}"
        );
        let long = "é".repeat(500);
        let error = SessionId::parse(&long).unwrap_err();
        let shown = error.to_string();
        assert!(
            shown.len() < 300,
            "an outside text is cut: {} bytes",
            shown.len()
        );
        assert!(format!("{error:?}").len() < 300, "and so is its debug form");
    }
}
