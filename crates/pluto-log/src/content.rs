//! Digests, and content held inline or as a blob (docs/adr/0076-the-session-logs-format.md).
//!
//! Text or JSON over [`BLOB_THRESHOLD`] bytes never sits in a line: it is stored once in the
//! session's folder, under `blobs/` and its digest's name, and the entry names it. [`Content`]
//! holds text, [`JsonContent`] JSON; each is made by its one helper, [`Content::text`] and
//! [`JsonContent::from_json_text`], which choose, and serialising one inline past the threshold
//! fails, so that [`crate::entry::Entry::encode`] refuses the entry. The digest is a typed value,
//! so that no path is ever built from an entry's text.

use std::fmt;

use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;
use sha2::{Digest as _, Sha256};

use crate::json::RawJson;

/// Text longer than this many bytes becomes a blob.
pub const BLOB_THRESHOLD: usize = 32 * 1024;

/// A SHA-256 digest, written `sha256-` and 64 lowercase hexadecimal digits: the algorithm is in
/// the name, in lowercase, so that a file system that ignores case never confuses two
/// (docs/adr/0063-plutos-name-and-its-data-folders.md).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest([u8; 32]);

const PREFIX: &str = "sha256-";

impl Digest {
    /// The digest of `bytes`.
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }

    /// The digest written in `text`, in its one accepted form.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix(PREFIX)?;
        if hex.len() != 64 {
            return None;
        }
        let mut bytes = [0u8; 32];
        for (index, pair) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
            bytes[index] = (hex_value(pair[0])? << 4) | hex_value(pair[1])?;
        }
        Some(Self(bytes))
    }

    /// The digest's bytes.
    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The name of the file that holds this blob, which is also its text: `sha256-<hex>`.
    pub fn file_name(&self) -> String {
        self.to_string()
    }
}

fn hex_value(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(PREFIX)?;
        for byte in self.0 {
            write!(formatter, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl Serialize for Digest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Digest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(deserializer)?;
        Digest::parse(&text).ok_or_else(|| serde::de::Error::custom("a digest is sha256-<64 hex>"))
    }
}

/// A blob an entry names: its digest, its size and its media type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlobRef {
    /// The digest of its bytes, which names its file.
    pub blob: Digest,
    /// Its size in bytes.
    pub bytes: u64,
    /// Its media type, such as `text/plain; charset=utf-8` or `image/png`.
    pub media: String,
}

/// Text an entry holds: inline, or a blob when it is long. Written as a JSON string, or as a
/// [`BlobRef`] object. Serialising it inline past [`BLOB_THRESHOLD`] fails.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Content {
    /// The text itself, at most [`BLOB_THRESHOLD`] bytes.
    Inline(String),
    /// A blob of the session's folder.
    Blob(BlobRef),
}

impl Serialize for Content {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Inline(text) if text.len() > BLOB_THRESHOLD => Err(inline_too_long()),
            Self::Inline(text) => serializer.serialize_str(text),
            Self::Blob(reference) => reference.serialize(serializer),
        }
    }
}

/// The error of content serialised inline past the threshold: a defect of whoever made it without
/// its helper.
fn inline_too_long<E: serde::ser::Error>() -> E {
    E::custom("content over the blob threshold held inline")
}

/// The media type of text blobs.
pub const TEXT_MEDIA: &str = "text/plain; charset=utf-8";

/// The media type of JSON blobs.
pub const JSON_MEDIA: &str = "application/json";

/// JSON an entry holds, such as a typed action or a tool's details: inline, compact, when it is
/// at most [`BLOB_THRESHOLD`] bytes, otherwise a blob of media type [`JSON_MEDIA`] holding the
/// compact JSON. Written `{"json":<the value>}` inline, or as a [`BlobRef`] object: an object
/// with the one field `json` is never a blob's reference, whatever the JSON holds. Serialising it
/// inline past the threshold fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsonContent {
    /// The JSON itself, compact.
    Inline(RawJson),
    /// A blob of the session's folder.
    Blob(BlobRef),
}

impl JsonContent {
    /// `text` checked as one JSON value and made compact ([`RawJson::from_json_text`]): inline
    /// when short, otherwise a blob reference, the compact bytes pushed onto `blobs` for the writer
    /// to store first. Refused when it is not JSON.
    pub fn from_json_text(text: &str, blobs: &mut Vec<NewBlob>) -> serde_json::Result<Self> {
        let raw = RawJson::from_json_text(text)?;
        if raw.get().len() <= BLOB_THRESHOLD {
            return Ok(Self::Inline(raw));
        }
        let bytes = raw.get().as_bytes().to_vec();
        let reference = BlobRef {
            blob: Digest::of(&bytes),
            bytes: bytes.len() as u64,
            media: JSON_MEDIA.to_owned(),
        };
        blobs.push(NewBlob {
            reference: reference.clone(),
            bytes,
        });
        Ok(Self::Blob(reference))
    }

    /// The inline JSON, or `None` for a blob, which its reader fetches.
    pub fn inline(&self) -> Option<&RawJson> {
        match self {
            Self::Inline(raw) => Some(raw),
            Self::Blob(_) => None,
        }
    }
}

impl Serialize for JsonContent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Inline(raw) if raw.get().len() > BLOB_THRESHOLD => Err(inline_too_long()),
            Self::Inline(raw) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("json", raw)?;
                map.end()
            }
            Self::Blob(reference) => reference.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for JsonContent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Inline {
            json: RawJson,
        }
        // Read whole first, then as each form: a tagged form would buffer the value, which a raw
        // value cannot be read from.
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        if let Ok(inline) = serde_json::from_str::<Inline>(raw.get()) {
            return Ok(Self::Inline(inline.json));
        }
        serde_json::from_str::<BlobRef>(raw.get())
            .map(Self::Blob)
            .map_err(|_| {
                serde::de::Error::custom("JSON content is {\"json\":…} or a blob's reference")
            })
    }
}

/// Bytes to store as a blob before the entry that names them is written.
#[derive(Clone, PartialEq, Eq)]
pub struct NewBlob {
    /// What the entry names.
    pub reference: BlobRef,
    /// The bytes, whose digest is `reference.blob`.
    pub bytes: Vec<u8>,
}

impl fmt::Debug for NewBlob {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewBlob")
            .field("reference", &self.reference)
            .finish_non_exhaustive()
    }
}

impl Content {
    /// `text` as content: inline when short, otherwise a blob reference, with the blob's bytes
    /// pushed onto `blobs` for the writer to store first.
    pub fn text(text: String, blobs: &mut Vec<NewBlob>) -> Self {
        if text.len() <= BLOB_THRESHOLD {
            Self::Inline(text)
        } else {
            Self::blob(text.into_bytes(), TEXT_MEDIA, blobs)
        }
    }

    /// Binary content of a `media` type, such as an image, always as a blob: it never sits in a
    /// line, whatever its size.
    pub fn binary(bytes: Vec<u8>, media: &str, blobs: &mut Vec<NewBlob>) -> Self {
        Self::blob(bytes, media, blobs)
    }

    fn blob(bytes: Vec<u8>, media: &str, blobs: &mut Vec<NewBlob>) -> Self {
        let reference = BlobRef {
            blob: Digest::of(&bytes),
            bytes: bytes.len() as u64,
            media: media.to_owned(),
        };
        blobs.push(NewBlob {
            reference: reference.clone(),
            bytes,
        });
        Self::Blob(reference)
    }

    /// The inline text, or `None` for a blob, which its reader fetches.
    pub fn inline(&self) -> Option<&str> {
        match self {
            Self::Inline(text) => Some(text),
            Self::Blob(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_digest_has_one_form() {
        let digest = Digest::of(b"abc");
        let text = digest.to_string();
        assert_eq!(
            text,
            "sha256-ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(Digest::parse(&text), Some(digest));
        for refused in [
            "",
            "sha256-",
            "SHA256-ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "sha256-BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
            "sha256-ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015a",
            "sha256-../7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "sha512-ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ] {
            assert_eq!(Digest::parse(refused), None, "{refused}");
        }
    }

    #[test]
    fn short_text_stays_inline_and_long_text_becomes_one_blob() {
        let mut blobs = Vec::new();
        let short = Content::text("a".repeat(BLOB_THRESHOLD), &mut blobs);
        assert_eq!(short.inline().map(str::len), Some(BLOB_THRESHOLD));
        assert!(blobs.is_empty());

        let long = "b".repeat(BLOB_THRESHOLD + 1);
        let content = Content::text(long.clone(), &mut blobs);
        let Content::Blob(reference) = &content else {
            panic!("long text is a blob");
        };
        assert_eq!(reference.blob, Digest::of(long.as_bytes()));
        assert_eq!(reference.bytes, long.len() as u64);
        assert_eq!(blobs.len(), 1);
        assert_eq!(blobs[0].bytes, long.as_bytes());
    }

    #[test]
    fn binary_content_is_always_a_blob() {
        let mut blobs = Vec::new();
        let content = Content::binary(vec![0x89, b'P', b'N', b'G'], "image/png", &mut blobs);
        assert!(matches!(content, Content::Blob(ref reference) if reference.media == "image/png"));
    }

    #[test]
    fn short_json_stays_inline_compact_and_long_json_becomes_one_blob() {
        let mut blobs = Vec::new();
        let short = JsonContent::from_json_text("{ \"a\" : [1, 2] }", &mut blobs).unwrap();
        assert_eq!(short.inline().map(RawJson::get), Some(r#"{"a":[1,2]}"#));
        assert!(blobs.is_empty());
        assert_eq!(
            serde_json::to_string(&short).unwrap(),
            r#"{"json":{"a":[1,2]}}"#
        );

        let long = format!("{{ \"diff\": \"{}\" }}", "d".repeat(BLOB_THRESHOLD));
        let content = JsonContent::from_json_text(&long, &mut blobs).unwrap();
        let JsonContent::Blob(reference) = &content else {
            panic!("long JSON is a blob");
        };
        assert_eq!(reference.media, JSON_MEDIA);
        assert_eq!(blobs.len(), 1);
        assert_eq!(
            blobs[0].bytes,
            format!(r#"{{"diff":"{}"}}"#, "d".repeat(BLOB_THRESHOLD)).as_bytes(),
            "the blob holds the compact JSON"
        );
        assert_eq!(reference.blob, Digest::of(&blobs[0].bytes));
        assert!(JsonContent::from_json_text("{", &mut blobs).is_err());
    }

    #[test]
    fn json_content_reads_back_in_either_form_and_never_takes_one_for_the_other() {
        let mut blobs = Vec::new();
        for text in [
            r#"{"type":"command"}"#.to_owned(),
            // JSON shaped like a blob's reference stays inline JSON.
            format!(r#"{{"blob":"{}","bytes":1,"media":"x"}}"#, Digest::of(b"x")),
            "[1,null]".to_owned(),
            format!(r#""{}""#, "q".repeat(BLOB_THRESHOLD + 1)),
        ] {
            let content = JsonContent::from_json_text(&text, &mut blobs).unwrap();
            let written = serde_json::to_string(&content).unwrap();
            let back: JsonContent = serde_json::from_str(&written).unwrap();
            assert_eq!(back, content, "{written}");
        }
        for refused in [
            r#"{"json":1,"other":2}"#,
            r#"{"blob":"x"}"#,
            "1",
            r#""text""#,
        ] {
            assert!(
                serde_json::from_str::<JsonContent>(refused).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn content_held_inline_past_the_threshold_does_not_serialise() {
        let text = Content::Inline("t".repeat(BLOB_THRESHOLD + 1));
        assert!(serde_json::to_string(&text).is_err());
        let at_the_threshold = Content::Inline("t".repeat(BLOB_THRESHOLD));
        assert!(serde_json::to_string(&at_the_threshold).is_ok());
        let raw = RawJson::from_json_text(&format!(r#""{}""#, "j".repeat(BLOB_THRESHOLD))).unwrap();
        assert!(serde_json::to_string(&JsonContent::Inline(raw)).is_err());
    }

    #[test]
    fn content_is_a_string_or_a_blob_object() {
        let inline: Content = serde_json::from_str(r#""hi""#).unwrap();
        assert_eq!(inline, Content::Inline("hi".into()));
        let digest = Digest::of(b"x");
        let blob: Content =
            serde_json::from_str(&format!(r#"{{"blob":"{digest}","bytes":1,"media":"x/y"}}"#))
                .unwrap();
        assert!(matches!(blob, Content::Blob(_)));
        assert!(
            serde_json::from_str::<Content>(r#"{"blob":"../etc/passwd","bytes":1,"media":"x"}"#)
                .is_err()
        );
    }
}
