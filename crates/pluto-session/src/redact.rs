//! The redaction, the log's one rewrite, on the owner's command
//! (docs/adr/0065-the-session-logs-lasting-rules.md, docs/adr/0076-the-session-logs-format.md):
//!
//! 1. the request is checked first, the log untouched when it is refused: the entry exists, the
//!    edit (Pluto's own code, run on the writer's thread, a panic in it caught) turns it into its
//!    redacted form of the same kind, which fits in a line;
//! 2. the entry's segment must no longer be the one being written: the writer rolls;
//! 3. the redacted form's new blobs are written;
//! 4. the segment is backed up whole into `<state root>/redactions/<session id>/<segment>-<at>.jsonl`
//!    by a durable write; the backup holds the secret, and stays until [`confirm_redaction`];
//! 5. the segment is rewritten whole by a durable write, that one line replaced, its CRC new;
//! 6. a `redaction` entry records the seq, the old CRC and the new one;
//! 7. each blob the old line named that no entry names any more, which may hold the secret, moves
//!    beside the backup, into `<segment>-<at>.blobs/`, and goes with it.
//!
//! A failure at steps 2 to 7 stops the writer, as any failed write does: the log is opened again
//! to go on. When the rewrite's rename was done and only the folder's sync failed, the `redaction`
//! entry is still tried, once, before the writer stops.
//!
//! Limits, stated: a segment sealed after a tear has its valid length recorded in the next
//! segment's header, which is never rewritten; there the redacted line must keep its length, and a
//! redaction that changes it is refused (`session-redaction-refused`). A blob is taken as named by
//! an entry when a line holds `"blob":"<its digest>"`, which a tool's raw JSON could also hold: such
//! a blob is kept, never moved.

use std::collections::BTreeSet;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use pluto_base::id::SessionId;
use pluto_base::time::UnixMillis;
use pluto_log::content::{Digest, NewBlob};
use pluto_log::entry::{Body, Entry};
use pluto_log::kinds::Redaction;
use pluto_log::line::crc_text;
use pluto_log::scan::{self, End, Item};
use pluto_platform::durable::{Step, sync_folder, write_durably};

use crate::error::SessionError;
use crate::log::{Log, encode_error};
use crate::read::read_segment_bytes;
use crate::writer::{Durable, check_blobs};

/// An entry's redacted form, which a redaction's edit makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Redacted {
    /// The new body, of the same kind: the entry keeps its seq and its envelope.
    pub body: Body,
    /// The blobs it names that are new: a blob that held the secret is written again under its
    /// new digest.
    pub blobs: Vec<NewBlob>,
}

/// What a redaction did.
#[derive(Debug)]
pub struct RedactionDone {
    /// The entry rewritten.
    pub seq: u64,
    /// The segment that holds it.
    pub segment: u32,
    /// Its line's checksum before.
    pub old_crc: u32,
    /// Its line's checksum after.
    pub new_crc: u32,
    /// The backup of the segment as it was, which holds the secret.
    pub backup: RedactionBackup,
    /// The `redaction` entry.
    pub entry: Durable,
}

/// The backup a redaction made of a segment, and of the blobs it took out of the log, in the state
/// root, until the owner confirms the redaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RedactionBackup {
    path: PathBuf,
}

impl RedactionBackup {
    /// Its file: the segment as it was.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The folder of the blobs the redaction took out of the log, which exists only if it took
    /// any: `<segment>-<at>.blobs/` beside the file.
    pub fn blobs(&self) -> PathBuf {
        self.path.with_extension("blobs")
    }
}

/// The edit a redaction applies to the entry.
pub(crate) type Edit = Box<dyn FnOnce(&Entry) -> Redacted + Send>;

/// Why a redaction was not done: refused, the log untouched and the writer going on; or fatal,
/// the writer stopping.
pub(crate) enum Failure {
    Refused(SessionError),
    Fatal(SessionError),
}

/// The folder of a session's redaction backups.
fn backups_folder(state_root: &Path, session: SessionId) -> PathBuf {
    state_root.join("redactions").join(session.to_string())
}

/// The backups of `session`'s redactions that the owner has not confirmed, in the state root.
pub fn redaction_backups(
    state_root: &Path,
    session: SessionId,
) -> Result<Vec<RedactionBackup>, SessionError> {
    let folder = backups_folder(state_root, session);
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(SessionError::Io {
                path: folder,
                error,
            });
        }
    };
    let mut backups = Vec::new();
    for entry in entries {
        let entry = entry.map_err(SessionError::io(&folder))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with('.') && name.ends_with(".jsonl") {
            backups.push(RedactionBackup { path: entry.path() });
        }
    }
    backups.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(backups)
}

/// Removes a redaction's backup and the blobs it took out of the log, which hold the secret, and
/// syncs their folder: the owner's command that confirms the redaction.
pub fn confirm_redaction(backup: RedactionBackup) -> Result<(), SessionError> {
    let blobs = backup.blobs();
    match fs::remove_dir_all(&blobs) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(SessionError::Io { path: blobs, error }),
    }
    fs::remove_file(&backup.path).map_err(SessionError::io(&backup.path))?;
    if let Some(folder) = backup.path.parent() {
        sync_folder(folder).map_err(SessionError::io(folder))?;
    }
    Ok(())
}

/// The blobs a line names, as `"blob":"sha256-<hex>"`: the form a blob's reference takes in a line,
/// which no text can take, since a line escapes the quotes of its strings.
fn blobs_named(line: &[u8]) -> BTreeSet<Digest> {
    const KEY: &[u8] = b"\"blob\":\"";
    let mut named = BTreeSet::new();
    let mut rest = line;
    while let Some(at) = rest.windows(KEY.len()).position(|window| window == KEY) {
        rest = &rest[at + KEY.len()..];
        let digest = rest
            .iter()
            .position(|&byte| byte == b'"')
            .and_then(|end| std::str::from_utf8(&rest[..end]).ok())
            .and_then(Digest::parse);
        named.extend(digest);
    }
    named
}

/// Whether any segment of the log names the blob `digest`.
fn named_in_log(log: &Log, digest: &Digest) -> Result<bool, SessionError> {
    let wanted = format!("\"blob\":\"{digest}\"");
    for number in log.folder().segment_numbers()? {
        let bytes = read_segment_bytes(&log.folder().segment(number))?;
        if bytes
            .windows(wanted.len())
            .any(|window| window == wanted.as_bytes())
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Moves each blob of `candidates` that no entry names any more out of the log, into `into`:
/// written there durably, then removed, the blobs' folder synced.
fn move_unnamed_blobs(
    log: &Log,
    candidates: &BTreeSet<Digest>,
    into: &Path,
) -> Result<(), SessionError> {
    let mut moved = false;
    for digest in candidates {
        let path = log.folder().blob(digest);
        if !path.is_file() || named_in_log(log, digest)? {
            continue;
        }
        let bytes = fs::read(&path).map_err(SessionError::io(&path))?;
        pluto_platform::create_folder_durably(into).map_err(SessionError::io(into))?;
        write_durably(&into.join(digest.file_name()), &bytes)?;
        fs::remove_file(&path).map_err(SessionError::io(&path))?;
        moved = true;
    }
    if moved {
        let folder = log.folder().blobs();
        sync_folder(&folder).map_err(SessionError::io(folder))?;
    }
    Ok(())
}

pub(crate) fn redact(
    log: &mut Log,
    state_root: &Path,
    seq: u64,
    edit: Edit,
    at: UnixMillis,
) -> Result<RedactionDone, Failure> {
    let session = log.folder().session();
    let refused = |reason: &str| {
        Failure::Refused(SessionError::RedactionRefused {
            session,
            seq,
            reason: reason.to_owned(),
        })
    };
    let invalid = |reason: &str| {
        Failure::Refused(SessionError::RedactionInvalid {
            session,
            seq,
            reason: reason.to_owned(),
        })
    };
    let not_found = || Failure::Refused(SessionError::NotFound { session, seq });

    // 1. The request, checked before anything is written.
    let position = log.position();
    if seq == 0 || seq >= position.next_seq {
        return Err(not_found());
    }
    let in_current = seq >= position.first_seq;
    let (number, sealed_at) = if in_current {
        (position.segment, None)
    } else {
        let segments = log.segments();
        let index = segments
            .iter()
            .rposition(|segment| segment.first_seq <= seq)
            .ok_or_else(not_found)?;
        let sealed_at = segments
            .get(index + 1)
            .and_then(|next| next.previous.as_ref())
            .filter(|previous| previous.segment == segments[index].number)
            .map(|previous| previous.valid_bytes);
        (segments[index].number, sealed_at)
    };
    let path = log.folder().segment(number);
    let bytes = read_segment_bytes(&path).map_err(Failure::Refused)?;
    let scanned = scan::scan(&bytes, sealed_at.map_or(End::Whole, End::SealedAt));
    let Some((entry, old_crc, offset)) = scanned.items.into_iter().find_map(|item| match item {
        Item::Entry { entry, crc, offset } if entry.seq == seq => Some((*entry, crc, offset)),
        _ => None,
    }) else {
        return Err(not_found());
    };
    let start = offset as usize;
    let end = bytes[start..]
        .iter()
        .position(|&byte| byte == b'\n')
        .map_or(bytes.len(), |index| start + index + 1);
    let Ok(redacted) = catch_unwind(AssertUnwindSafe(|| edit(&entry))) else {
        return Err(invalid("its edit panicked"));
    };
    if redacted.body.kind() != entry.kind() {
        return Err(invalid("its edit changed its kind"));
    }
    check_blobs(session, &redacted.blobs).map_err(Failure::Refused)?;
    let new_entry = Entry {
        body: redacted.body,
        ..entry
    };
    let new_line = new_entry
        .encode()
        .map_err(|fault| Failure::Refused(encode_error(session, &new_entry, fault)))?;
    if sealed_at.is_some() && new_line.bytes.len() != end - start {
        return Err(refused(
            "its segment was sealed after a tear, at a length the next segment's header records: \
             the redacted line must keep its length",
        ));
    }
    let backups = backups_folder(state_root, session);
    let backup = RedactionBackup {
        path: backups.join(format!("{number:08}-{}.jsonl", at.0)),
    };
    if backup.path.exists() || backup.blobs().exists() {
        return Err(refused(
            "a backup of its segment made at the same moment is still there: try again",
        ));
    }
    let leaving = &blobs_named(&bytes[start..end]) - &blobs_named(&new_line.bytes);

    // 2. to 5. From here every failure stops the writer.
    if in_current {
        log.roll(at, None).map_err(Failure::Fatal)?;
    }
    log.write_blobs(&redacted.blobs).map_err(Failure::Fatal)?;
    pluto_platform::create_folder_durably(&backups)
        .map_err(|error| Failure::Fatal(SessionError::io(&backups)(error)))?;
    write_durably(&backup.path, &bytes).map_err(|error| Failure::Fatal(error.into()))?;
    let mut rewritten = Vec::with_capacity(bytes.len() - (end - start) + new_line.bytes.len());
    rewritten.extend_from_slice(&bytes[..start]);
    rewritten.extend_from_slice(&new_line.bytes);
    rewritten.extend_from_slice(&bytes[end..]);
    let record = Entry::new(
        0,
        at,
        Body::Redaction(Redaction {
            seq,
            old_crc: crc_text(old_crc),
            new_crc: crc_text(new_line.crc),
        }),
    );
    if let Err(error) = write_durably(&path, &rewritten) {
        if error.step == Step::SyncFolder {
            // The rename was done: the segment holds the redacted line, which its record names,
            // tried once; a failed sync is never tried again.
            let _ = log.write_now(vec![record]);
        }
        return Err(Failure::Fatal(error.into()));
    }

    // 6. and 7.
    let written = log.write_now(vec![record]).map_err(Failure::Fatal)?;
    let entry = written
        .first()
        .copied()
        .ok_or(Failure::Fatal(SessionError::Closed { session }))?;
    move_unnamed_blobs(log, &leaving, &backup.blobs()).map_err(Failure::Fatal)?;
    Ok(RedactionDone {
        seq,
        segment: number,
        old_crc,
        new_crc: new_line.crc,
        backup,
        entry,
    })
}
