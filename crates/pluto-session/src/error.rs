//! The errors a session's log meets, each with its stable code
//! (docs/adr/0060-errors-with-stable-string-codes-and-diagnostics.md).
//!
//! The codes of this crate start with `session-`. An error that another crate already names keeps
//! that crate's code: the lock's and the writes' (`platform-…`), and the format's (`log-…`).

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use pluto_base::error::{ErrorClass, ErrorCode};
use pluto_base::id::SessionId;
use pluto_log::content::Digest;
use pluto_platform::append::AppendError;
use pluto_platform::durable::WriteError;
use pluto_platform::layout::LayoutError;
use pluto_platform::lock::LockError;

use crate::read::DamageRange;

/// The code of a session's file or folder that could not be read or made.
pub const IO_FAILED: ErrorCode = ErrorCode::new(
    "session-io-failed",
    ErrorClass::Outside,
    "{path} could not be read or created: {reason}",
);

/// The code of a session folder that holds no log.
pub const LOG_MISSING: ErrorCode = ErrorCode::new(
    "session-log-missing",
    ErrorClass::PersonMustAct,
    "{path} holds no session log",
);

/// The code of a session created twice.
pub const LOG_EXISTS: ErrorCode = ErrorCode::new(
    "session-log-exists",
    ErrorClass::Defect,
    "{path} already holds a session log: a new session needs a new id",
);

/// The code of a log whose last segment a newer Pluto wrote: an older one never appends to it.
pub const LOG_READ_ONLY: ErrorCode = ErrorCode::new(
    "session-log-read-only",
    ErrorClass::PersonMustAct,
    "{path} was written by a newer Pluto (format version {version}): this one shows it but never continues it; update Pluto to resume the session",
);

/// The code of a converted or imported log, which is shown and never resumed.
pub const NOT_NATIVE: ErrorCode = ErrorCode::new(
    "session-not-native",
    ErrorClass::PersonMustAct,
    "the log of session {session} is {origin}: it is shown, never resumed; a new session may refer to it",
);

/// The code of an entry whose kind this Pluto does not know, which a resume cannot leave out.
pub const ENTRY_UNKNOWN: ErrorCode = ErrorCode::new(
    "session-entry-unknown",
    ErrorClass::PersonMustAct,
    "entry {seq} of session {session} is of kind {kind}, which this Pluto does not know: update Pluto to resume the session",
);

/// The code of an entry of a kind this Pluto does not know, sent to its writer: it reads such
/// kinds, keeps their bytes, and never writes one.
pub const KIND_NOT_WRITTEN: ErrorCode = ErrorCode::new(
    "session-kind-not-written",
    ErrorClass::Defect,
    "an entry of kind {kind} for session {session} was refused: this Pluto never writes a kind it does not know",
);

/// The code of a data root whose layout is older than this Pluto's: only the holder of the root's
/// lock raises it, never a session's writer.
pub const LAYOUT_OLD: ErrorCode = ErrorCode::new(
    "session-layout-old",
    ErrorClass::PersonMustAct,
    "{path} holds layout {found}, older than this Pluto's {current}: the program that holds the data root's lock raises it before a session is made",
);

/// The code of an entry its caller built wrong.
pub const ENTRY_INVALID: ErrorCode = ErrorCode::new(
    "session-entry-invalid",
    ErrorClass::Defect,
    "an entry for session {session} was refused: {reason}",
);

/// The code of a segment's header that cannot fit in a line: too many entries are open.
pub const HEADER_TOO_LARGE: ErrorCode = ErrorCode::new(
    "session-header-too-large",
    ErrorClass::Defect,
    "the header of segment {segment} of session {session} would take more than a line's 1 MiB: {open} entries are still open, more than a header holds",
);

/// The code of a blob whose file does not match the digest that names it.
pub const BLOB_DAMAGED: ErrorCode = ErrorCode::new(
    "session-blob-damaged",
    ErrorClass::Outside,
    "{path} does not hold the blob {digest} its entry names: it was changed or damaged",
);

/// The code of an entry asked for by its seq, such as by the owner's redaction, that the log does
/// not hold whole.
pub const ENTRY_NOT_FOUND: ErrorCode = ErrorCode::new(
    "session-entry-not-found",
    ErrorClass::PersonMustAct,
    "session {session} holds no whole entry {seq}",
);

/// The code of a redaction the log cannot take as asked: the owner chooses another way.
pub const REDACTION_REFUSED: ErrorCode = ErrorCode::new(
    "session-redaction-refused",
    ErrorClass::PersonMustAct,
    "entry {seq} of session {session} cannot be redacted: {reason}",
);

/// The code of a redaction whose edit, Pluto's own code, did not make a redacted form of the entry.
pub const REDACTION_INVALID: ErrorCode = ErrorCode::new(
    "session-redaction-invalid",
    ErrorClass::Defect,
    "the edit of entry {seq} of session {session} is not a redaction: {reason}",
);

/// The code of a writer stopped by a failed write or sync.
pub const WRITER_STOPPED: ErrorCode = ErrorCode::new(
    "session-writer-stopped",
    ErrorClass::Outside,
    "the log of session {session} stopped writing after a failure ({cause}): nothing more is written until it is opened again",
);

/// The code of a writer whose thread panicked.
pub const WRITER_PANICKED: ErrorCode = ErrorCode::new(
    "session-writer-panicked",
    ErrorClass::Defect,
    "the writer of session {session} panicked: nothing more is written until the log is opened again",
);

/// The code of an entry sent to a writer already closed.
pub const WRITER_CLOSED: ErrorCode = ErrorCode::new(
    "session-writer-closed",
    ErrorClass::Defect,
    "the log of session {session} is closed: the entry was not written",
);

/// Why a session's log could not be written, opened or read.
#[derive(Debug)]
pub enum SessionError {
    /// The session's lock: another writer holds it, or it could not be taken.
    Lock(LockError),
    /// A segment could not be created, appended to or synced.
    Append(AppendError),
    /// A whole file (a blob, a rewritten segment, a backup) was not written durably.
    Write(WriteError),
    /// The data root's layout is missing, or one this Pluto cannot use.
    Layout(LayoutError),
    /// The data root's layout is older than this Pluto's, which only the root's lock holder raises.
    LayoutOld {
        /// The data root.
        path: PathBuf,
        /// Its layout's version.
        found: u32,
        /// This Pluto's.
        current: u32,
    },
    /// An entry of a kind this Pluto does not know, sent to its writer.
    KindNotWritten {
        /// The session.
        session: SessionId,
        /// The kind.
        kind: String,
    },
    /// A file or a folder could not be read or made.
    Io {
        /// The file or folder.
        path: PathBuf,
        /// The system's error.
        error: io::Error,
    },
    /// The session's folder holds no log.
    Missing {
        /// The folder.
        path: PathBuf,
    },
    /// A session created again.
    Exists {
        /// The folder.
        path: PathBuf,
    },
    /// A segment whose envelope this Pluto cannot read.
    VersionNewer {
        /// The segment.
        path: PathBuf,
        /// The version that wrote it.
        version: u32,
        /// The oldest reader it allows.
        readable_by: u32,
    },
    /// A segment whose first line is not a header.
    HeaderMalformed {
        /// The segment.
        path: PathBuf,
    },
    /// A log whose last segment a newer version wrote: shown, never continued.
    ReadOnly {
        /// The segment.
        path: PathBuf,
        /// Its version.
        version: u32,
    },
    /// Damage that the owner has not acknowledged, which refuses a resume.
    Damaged {
        /// The session.
        session: SessionId,
        /// Each damaged range not acknowledged, in order.
        ranges: Vec<DamageRange>,
    },
    /// An entry of a kind this Pluto does not know, which refuses a resume.
    UnknownKind {
        /// The session.
        session: SessionId,
        /// The entry.
        seq: u64,
        /// Its kind.
        kind: String,
    },
    /// A converted or imported log, or one whose start is lost, which is never resumed.
    NotNative {
        /// The session.
        session: SessionId,
        /// What the log is instead, in words.
        origin: String,
    },
    /// An entry whose line would pass a line's length.
    TooLarge {
        /// Its kind.
        kind: String,
    },
    /// A segment's header whose line would pass a line's length even without its commands: too
    /// many entries are open.
    HeaderTooLarge {
        /// The session.
        session: SessionId,
        /// The segment.
        segment: u32,
        /// How many entries are open.
        open: usize,
    },
    /// An entry its caller built wrong: a blob that does not match its reference, an outcome
    /// whose intent was refused, a range that is not one.
    Invalid {
        /// The session.
        session: SessionId,
        /// What is wrong, in words.
        reason: String,
    },
    /// A blob whose file does not match its digest or its size.
    BlobDamaged {
        /// The blob's file.
        path: PathBuf,
        /// Its digest.
        digest: Digest,
    },
    /// An entry the log does not hold whole.
    NotFound {
        /// The session.
        session: SessionId,
        /// The entry.
        seq: u64,
    },
    /// A redaction the log cannot take as asked.
    RedactionRefused {
        /// The session.
        session: SessionId,
        /// The entry.
        seq: u64,
        /// Why, in words.
        reason: String,
    },
    /// A redaction whose edit changed the entry's kind, or panicked.
    RedactionInvalid {
        /// The session.
        session: SessionId,
        /// The entry.
        seq: u64,
        /// Why, in words.
        reason: String,
    },
    /// The writer's thread panicked: every entry waiting, and every later one, was not written.
    Panicked {
        /// The session.
        session: SessionId,
    },
    /// The writer stopped at a failed write or sync: this entry, and every later one, was not
    /// written, or not durably. Opening the log again repairs it.
    Stopped {
        /// The session.
        session: SessionId,
        /// The failure that stopped it.
        cause: Arc<SessionError>,
    },
    /// The writer was closed, or dropped, before this entry reached it.
    Closed {
        /// The session.
        session: SessionId,
    },
}

impl SessionError {
    /// The error's stable code.
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Lock(error) => error.code(),
            Self::Append(error) => error.code(),
            Self::Write(error) => error.code(),
            Self::Layout(error) => error.code(),
            Self::LayoutOld { .. } => LAYOUT_OLD,
            Self::KindNotWritten { .. } => KIND_NOT_WRITTEN,
            Self::Io { .. } => IO_FAILED,
            Self::Missing { .. } => LOG_MISSING,
            Self::Exists { .. } => LOG_EXISTS,
            Self::VersionNewer { .. } => pluto_log::VERSION_NEWER,
            Self::HeaderMalformed { .. } => pluto_log::HEADER_MALFORMED,
            Self::ReadOnly { .. } => LOG_READ_ONLY,
            Self::Damaged { .. } => pluto_log::ENTRY_DAMAGED,
            Self::UnknownKind { .. } => ENTRY_UNKNOWN,
            Self::NotNative { .. } => NOT_NATIVE,
            Self::TooLarge { .. } => pluto_log::ENTRY_TOO_LARGE,
            Self::HeaderTooLarge { .. } => HEADER_TOO_LARGE,
            Self::Invalid { .. } => ENTRY_INVALID,
            Self::BlobDamaged { .. } => BLOB_DAMAGED,
            Self::NotFound { .. } => ENTRY_NOT_FOUND,
            Self::RedactionRefused { .. } => REDACTION_REFUSED,
            Self::RedactionInvalid { .. } => REDACTION_INVALID,
            Self::Panicked { .. } => WRITER_PANICKED,
            Self::Stopped { .. } => WRITER_STOPPED,
            Self::Closed { .. } => WRITER_CLOSED,
        }
    }

    /// An error of a file or a folder at `path`.
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Self {
        let path = path.into();
        move |error| Self::Io { path, error }
    }
}

impl fmt::Display for SessionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.code();
        let text = match self {
            Self::Lock(error) => return fmt::Display::fmt(error, formatter),
            Self::Append(error) => return fmt::Display::fmt(error, formatter),
            Self::Write(error) => return fmt::Display::fmt(error, formatter),
            Self::Layout(error) => return fmt::Display::fmt(error, formatter),
            Self::Io { path, error } => {
                code.render(&[("path", &path.display()), ("reason", error)])
            }
            Self::LayoutOld {
                path,
                found,
                current,
            } => code.render(&[
                ("path", &path.display()),
                ("found", found),
                ("current", current),
            ]),
            Self::KindNotWritten { session, kind } => {
                code.render(&[("session", session), ("kind", kind)])
            }
            Self::Missing { path } | Self::Exists { path } | Self::HeaderMalformed { path } => {
                code.render(&[("path", &path.display())])
            }
            Self::VersionNewer {
                path,
                version,
                readable_by,
            } => code.render(&[
                ("path", &path.display()),
                ("version", version),
                ("readable_by", readable_by),
            ]),
            Self::ReadOnly { path, version } => {
                code.render(&[("path", &path.display()), ("version", version)])
            }
            Self::Damaged { session, ranges } => {
                // The first ranges only, so that the message stays short; `ranges` holds them all.
                const SHOWN: usize = 10;
                let mut shown = ranges
                    .iter()
                    .take(SHOWN)
                    .map(|range| format!("{} to {}", range.from, range.to))
                    .collect::<Vec<_>>()
                    .join(", ");
                if ranges.len() > SHOWN {
                    shown.push_str(&format!(", and {} more", ranges.len() - SHOWN));
                }
                let ranges = shown;
                code.render(&[("session", session), ("ranges", &ranges)])
            }
            Self::UnknownKind { session, seq, kind } => {
                code.render(&[("session", session), ("seq", seq), ("kind", kind)])
            }
            Self::NotNative { session, origin } => {
                code.render(&[("session", session), ("origin", origin)])
            }
            Self::TooLarge { kind } => code.render(&[("kind", kind)]),
            Self::HeaderTooLarge {
                session,
                segment,
                open,
            } => code.render(&[("session", session), ("segment", segment), ("open", open)]),
            Self::Invalid { session, reason } => {
                code.render(&[("session", session), ("reason", reason)])
            }
            Self::BlobDamaged { path, digest } => {
                code.render(&[("path", &path.display()), ("digest", digest)])
            }
            Self::NotFound { session, seq } => code.render(&[("session", session), ("seq", seq)]),
            Self::RedactionRefused {
                session,
                seq,
                reason,
            }
            | Self::RedactionInvalid {
                session,
                seq,
                reason,
            } => code.render(&[("session", session), ("seq", seq), ("reason", reason)]),
            Self::Panicked { session } => code.render(&[("session", session)]),
            Self::Stopped { session, cause } => {
                code.render(&[("session", session), ("cause", cause)])
            }
            Self::Closed { session } => code.render(&[("session", session)]),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for SessionError {}

impl From<LockError> for SessionError {
    fn from(error: LockError) -> Self {
        Self::Lock(error)
    }
}

impl From<AppendError> for SessionError {
    fn from(error: AppendError) -> Self {
        Self::Append(error)
    }
}

impl From<LayoutError> for SessionError {
    fn from(error: LayoutError) -> Self {
        Self::Layout(error)
    }
}

impl From<WriteError> for SessionError {
    fn from(error: WriteError) -> Self {
        Self::Write(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_damage_message_names_its_first_ranges_and_counts_the_rest() {
        let ranges: Vec<DamageRange> = (0..25)
            .map(|n| DamageRange {
                from: 10 * n + 1,
                to: 10 * n + 2,
            })
            .collect();
        let error = SessionError::Damaged {
            session: pluto_base::id::SessionId::from_parts(1, [1; 10]),
            ranges,
        };
        let text = error.to_string();
        assert!(text.contains("91 to 92, and 15 more"), "{text}");
        assert!(!text.contains("101 to 102"), "{text}");
    }

    #[test]
    fn a_persons_mistake_and_pluto_s_defect_have_their_own_class() {
        assert_eq!(ENTRY_NOT_FOUND.class(), ErrorClass::PersonMustAct);
        assert_eq!(REDACTION_REFUSED.class(), ErrorClass::PersonMustAct);
        assert_eq!(REDACTION_INVALID.class(), ErrorClass::Defect);
        assert_eq!(WRITER_PANICKED.class(), ErrorClass::Defect);
    }
}
