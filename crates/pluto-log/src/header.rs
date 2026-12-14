//! A segment's header, its first line (docs/adr/0076-the-session-logs-format.md).
//!
//! It names the format, the version of the kinds written, and the oldest reader that understands
//! the envelope. A reader of a version at least `readable_by` reads the segment, read-only and its
//! unknown kinds shown as unknown when it is older than `version`; one older than `readable_by`
//! refuses it. It also records where a torn segment before it ended, and the resume point.

use pluto_base::id::SessionId;
use serde::{Deserialize, Serialize};

use crate::content::Digest;
use crate::json::to_line_json;
use crate::kinds::{command_id, session_id};
use crate::line::{self, LineFault};

/// The format's name, without Pluto's (docs/adr/0063-plutos-name-and-its-data-folders.md).
pub const FORMAT: &str = "session-log";

/// The version of the kinds this crate writes.
pub const VERSION: u32 = 1;

/// The oldest reader that understands what this crate writes: the envelope never changes.
pub const READABLE_BY: u32 = 1;

/// Where the torn segment before this one ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Previous {
    /// That segment's number.
    pub segment: u32,
    /// How many of its bytes, its header included, are whole lines.
    pub valid_bytes: u64,
}

/// A command recorded by the resume point.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentCommand {
    /// Its id.
    #[serde(with = "command_id")]
    pub id: pluto_base::id::CommandId,
    /// The digest of its content.
    pub digest: Digest,
    /// The seq of its `command` entry.
    pub seq: u64,
    /// When it was accepted, in milliseconds since the Unix epoch.
    pub at: i64,
}

/// What a resume needs from the segments before this one
/// (docs/adr/0078-commands-recognised-for-24-hours.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ResumePoint {
    /// The seq from which the context runs: the compaction in effect, or 1.
    pub context_from: u64,
    /// The seqs of the intents, calls, approval requests and questions still open.
    pub open: Vec<u64>,
    /// The commands of the last 24 hours, or, when [`Self::commands_cut`] is set, the most recent
    /// of them that fit in the header's line.
    pub commands: Vec<RecentCommand>,
    /// Whether older commands of the last 24 hours were left out of [`Self::commands`] for the
    /// line's length: a resume then reads them back from the segments before. Written only when
    /// set, so that a header that holds them all keeps its bytes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub commands_cut: bool,
    /// The engine's own id for the session, the last `engine.session` gave: a vendor's engine
    /// resumes from its own file, found by it
    /// (docs/adr/0080-a-vendors-session-resumes-from-its-own-file.md). Absent for Pluto's loop.
    #[serde(default)]
    pub engine_session: Option<String>,
}

/// A segment's header.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    /// Always [`FORMAT`].
    pub format: String,
    /// The version of the kinds written in this segment.
    pub version: u32,
    /// The oldest reader that understands the envelope.
    pub readable_by: u32,
    /// The session.
    #[serde(with = "session_id")]
    pub session: SessionId,
    /// The segment's number, from 1.
    pub segment: u32,
    /// The seq of its first entry.
    pub first_seq: u64,
    /// Where the torn segment before it ended, when it follows one.
    pub previous: Option<Previous>,
    /// What a resume needs from before this segment.
    pub resume: ResumePoint,
}

/// Why a first line is not a header this reader can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderFault {
    /// Its bytes are not a whole line.
    Line(LineFault),
    /// It is not a header: not JSON, another format, a field missing.
    Malformed,
    /// It needs a newer reader: `readable_by` is above [`VERSION`].
    Newer {
        /// The version that wrote it.
        version: u32,
        /// The oldest reader it allows.
        readable_by: u32,
    },
}

impl Header {
    /// The header of a new segment written by this version.
    pub fn new(session: SessionId, segment: u32, first_seq: u64) -> Self {
        Self {
            format: FORMAT.to_owned(),
            version: VERSION,
            readable_by: READABLE_BY,
            session,
            segment,
            first_seq,
            previous: None,
            resume: ResumePoint {
                context_from: 1,
                ..ResumePoint::default()
            },
        }
    }

    /// Writes the header as one line.
    pub fn encode(&self) -> Result<Vec<u8>, LineFault> {
        let object = to_line_json(self).map_err(|_| LineFault::TooLong)?;
        line::seal(object).map(|(bytes, _)| bytes)
    }

    /// Reads a header from its line, and refuses one this reader cannot read.
    pub fn decode(bytes: &[u8]) -> Result<Self, HeaderFault> {
        let checked = line::check(bytes).map_err(HeaderFault::Line)?;
        let header: Self =
            serde_json::from_slice(checked.json).map_err(|_| HeaderFault::Malformed)?;
        if header.format != FORMAT || header.segment == 0 || header.first_seq == 0 {
            return Err(HeaderFault::Malformed);
        }
        if header.readable_by > VERSION {
            return Err(HeaderFault::Newer {
                version: header.version,
                readable_by: header.readable_by,
            });
        }
        if header.readable_by > header.version {
            return Err(HeaderFault::Malformed);
        }
        Ok(header)
    }

    /// Whether this reader is older than the segment's version, and so reads it only.
    pub fn read_only(&self) -> bool {
        self.version > VERSION
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> SessionId {
        SessionId::from_parts(1_797_230_000_000, [7; 10])
    }

    #[test]
    fn a_header_round_trips() {
        let mut header = Header::new(session(), 3, 120);
        header.previous = Some(Previous {
            segment: 2,
            valid_bytes: 4_096,
        });
        let bytes = header.encode().unwrap();
        assert!(bytes.starts_with(br#"{"format":"session-log","version":1,"readable_by":1,"#));
        assert_eq!(Header::decode(&bytes).unwrap(), header);
    }

    #[test]
    fn a_newer_version_is_read_only_and_a_newer_envelope_refused() {
        let mut header = Header::new(session(), 1, 1);
        header.version = 4;
        let read = Header::decode(&header.encode().unwrap()).unwrap();
        assert!(read.read_only());

        header.readable_by = 2;
        assert_eq!(
            Header::decode(&header.encode().unwrap()),
            Err(HeaderFault::Newer {
                version: 4,
                readable_by: 2
            })
        );
    }

    #[test]
    fn unknown_header_fields_are_ignored_and_other_formats_refused() {
        let session = session();
        let json = format!(
            r#"{{"format":"session-log","version":2,"readable_by":1,"session":"{session}","segment":1,"first_seq":1,"previous":null,"resume":{{"context_from":1,"open":[],"commands":[]}},"later":{{"a":1}}}}"#
        );
        let (line, _) = line::seal(json.into_bytes()).unwrap();
        assert!(Header::decode(&line).is_ok());

        let other = format!(
            r#"{{"format":"other-log","version":1,"readable_by":1,"session":"{session}","segment":1,"first_seq":1,"previous":null,"resume":{{"context_from":1,"open":[],"commands":[]}}}}"#
        );
        let (line, _) = line::seal(other.into_bytes()).unwrap();
        assert_eq!(Header::decode(&line), Err(HeaderFault::Malformed));
    }
}
