//! The log as its writer's thread owns it: the lock, the segment being written, the next seq, the
//! resume point, and how a batch, a roll and a close are written
//! (docs/adr/0076-the-session-logs-format.md).

use pluto_base::id::SessionId;
use pluto_base::time::UnixMillis;
use pluto_log::content::NewBlob;
use pluto_log::entry::{Body, EncodeFault, Entry};
use pluto_log::header::{Header, Previous, ResumePoint};
use pluto_log::kinds::SegmentClosed;
use pluto_log::line::MAX_LINE;
use pluto_platform::append::{AppendFile, sync_file};
use pluto_platform::durable::{sync_folder, write_durably};
use pluto_platform::lock::Lock;

use crate::error::SessionError;
use crate::folder::Folder;
use crate::read::{MAX_SEGMENT_BYTES, read_blob};
use crate::resume::Tracker;
use crate::writer::{Append, Durable, Options, Reply};

/// The most bytes of lines one batch holds, written in one write and synced once: a line's worth,
/// 1 MiB, or a single entry (docs/adr/0076-the-session-logs-format.md, "group commit").
pub(crate) const BATCH_BYTES: usize = MAX_LINE;

/// Where the writer stands in the segment it writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Position {
    /// The segment's number.
    pub(crate) segment: u32,
    /// Its first seq.
    pub(crate) first_seq: u64,
    /// Its size, durable.
    pub(crate) bytes: u64,
    /// The seq the next entry gets.
    pub(crate) next_seq: u64,
}

/// A segment's start, as its header names it: what the redaction needs to find an entry's
/// segment and read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SegmentStart {
    pub(crate) number: u32,
    pub(crate) first_seq: u64,
    /// Where the torn segment before it ended, if it follows one.
    pub(crate) previous: Option<Previous>,
}

/// The header line of a new segment. A resume point too long for a line keeps the most recent of
/// its commands that fit, and says so (`commands_cut`): the opener reads the others back from the
/// segments before. One whose open seqs alone pass a line is refused, before anything is written.
pub(crate) fn segment_header(
    session: SessionId,
    number: u32,
    first_seq: u64,
    previous: Option<Previous>,
    resume: ResumePoint,
) -> Result<Vec<u8>, SessionError> {
    let mut header = Header::new(session, number, first_seq);
    header.previous = previous;
    header.resume = resume;
    if let Ok(line) = header.encode() {
        return Ok(line);
    }
    let commands = std::mem::take(&mut header.resume.commands);
    header.resume.commands_cut = true;
    let mut keeping = |kept: usize| {
        header.resume.commands = commands[commands.len() - kept..].to_vec();
        header.encode().ok()
    };
    let Some(mut line) = keeping(0) else {
        return Err(SessionError::HeaderTooLarge {
            session,
            segment: number,
            open: header.resume.open.len(),
        });
    };
    // The most commands that fit, by halving: `fits` fits, `fails` does not.
    let (mut fits, mut fails) = (0, commands.len());
    while fails - fits > 1 {
        let middle = fits + (fails - fits) / 2;
        match keeping(middle) {
            Some(shorter) => {
                fits = middle;
                line = shorter;
            }
            None => fails = middle,
        }
    }
    Ok(line)
}

/// The error of an entry that cannot be written as a line.
pub(crate) fn encode_error(session: SessionId, entry: &Entry, fault: EncodeFault) -> SessionError {
    match fault {
        EncodeFault::TooLong => SessionError::TooLarge {
            kind: entry.kind().to_owned(),
        },
        EncodeFault::NotAnObject => SessionError::Invalid {
            session,
            reason: format!("its body of kind {} is not a JSON object", entry.kind()),
        },
        EncodeFault::InlineTooLong => SessionError::Invalid {
            session,
            reason: format!(
                "its body of kind {} holds text or JSON past 32 KiB inline, which only a blob may hold",
                entry.kind()
            ),
        },
    }
}

/// What [`Log::admit`] did with an entry.
pub(crate) enum Admitted {
    /// It is in the batch, with its seq.
    Added,
    /// It cannot be written, and its asker was told.
    Refused,
    /// It waits for the next batch.
    Later(Box<Append>),
    /// The roll it needed failed, which stops the writer; the entry is to be answered with that.
    Failed(SessionError, Box<Append>),
}

/// Entries gathered for one write and one sync.
#[derive(Debug, Default)]
pub(crate) struct Batch {
    bytes: Vec<u8>,
    blobs: Vec<NewBlob>,
    answers: Vec<(Reply<Durable>, Durable)>,
}

impl Batch {
    /// How many bytes of lines it holds.
    pub(crate) fn bytes(&self) -> usize {
        self.bytes.len()
    }

    /// The seq of its last entry.
    pub(crate) fn last_seq(&self) -> Option<u64> {
        self.answers.last().map(|(_, durable)| durable.seq)
    }

    /// Tells each asker its entry is durable.
    pub(crate) fn answer(self) {
        for (reply, durable) in self.answers {
            let _ = reply.send(Ok(durable));
        }
    }

    /// Tells each asker its entry failed.
    pub(crate) fn fail(self, error: impl Fn() -> SessionError) {
        for (reply, _) in self.answers {
            let _ = reply.send(Err(error()));
        }
    }
}

/// The log, owned by its writer's thread.
pub(crate) struct Log {
    folder: Folder,
    /// Held for the log's life: the one writer's lock, let go when the thread ends.
    _lock: Lock,
    file: AppendFile,
    position: Position,
    tracker: Tracker,
    segments: Vec<SegmentStart>,
    roll_bytes: u64,
    #[cfg(feature = "fault-hooks")]
    faults: Option<crate::faults::Faults>,
}

impl Log {
    pub(crate) fn new(
        folder: Folder,
        lock: Lock,
        file: AppendFile,
        position: Position,
        tracker: Tracker,
        segments: Vec<SegmentStart>,
        options: &Options,
    ) -> Self {
        Self {
            folder,
            _lock: lock,
            file,
            position,
            tracker,
            segments,
            // A segment never grows past what a reader reads, its last batch included.
            roll_bytes: options
                .roll_bytes
                .clamp(1, MAX_SEGMENT_BYTES - BATCH_BYTES as u64),
            #[cfg(feature = "fault-hooks")]
            faults: options.faults.clone(),
        }
    }

    pub(crate) fn folder(&self) -> &Folder {
        &self.folder
    }

    pub(crate) fn position(&self) -> Position {
        self.position
    }

    pub(crate) fn segments(&self) -> &[SegmentStart] {
        &self.segments
    }

    /// The commands of the 24 hours before `now`.
    pub(crate) fn recent_commands(
        &mut self,
        now: UnixMillis,
    ) -> Vec<pluto_log::header::RecentCommand> {
        self.tracker.recent_commands(now)
    }

    /// Where a test may hold the thread, with the `fault-hooks` feature; nothing otherwise.
    pub(crate) fn hold_point(&self) {
        #[cfg(feature = "fault-hooks")]
        if let Some(faults) = &self.faults {
            faults.hold_point();
        }
    }

    /// Gives `append` its seq and adds it to `batch`, or gives it back when it must wait for the
    /// next batch: the batch would pass a line's worth of bytes, or the segment its roll size. A
    /// first entry that would pass the roll size starts a new segment. An entry that cannot be
    /// written is refused alone; a failed roll stops the writer.
    pub(crate) fn admit(&mut self, batch: &mut Batch, mut append: Box<Append>) -> Admitted {
        let session = self.folder.session();
        if let Some(intent) = &append.outcome_of {
            let Some(seq) = intent.get() else {
                let _ = append.reply.send(Err(SessionError::Invalid {
                    session,
                    reason: "its intent was refused, so it has no seq to name".to_owned(),
                }));
                return Admitted::Refused;
            };
            append.entry.refs.entry("intent".to_owned()).or_insert(seq);
        }
        append.entry.seq = self.position.next_seq;
        let line = match append.entry.encode() {
            Ok(line) => line,
            Err(fault) => {
                let _ = append
                    .reply
                    .send(Err(encode_error(session, &append.entry, fault)));
                return Admitted::Refused;
            }
        };
        let length = line.bytes.len();
        let fits_segment =
            self.position.bytes + (batch.bytes.len() + length) as u64 <= self.roll_bytes;
        if !batch.answers.is_empty() {
            if batch.bytes.len() + length > BATCH_BYTES || !fits_segment {
                return Admitted::Later(append);
            }
        } else if !fits_segment
            && self.position.next_seq > self.position.first_seq
            && let Err(error) = self.roll(append.entry.at, None)
        {
            return Admitted::Failed(error, append);
        }
        self.tracker.apply(&append.entry);
        if let Some(intent) = &append.intent {
            intent.set(append.entry.seq);
        }
        batch.bytes.extend_from_slice(&line.bytes);
        batch.blobs.append(&mut append.blobs);
        batch.answers.push((
            append.reply,
            Durable {
                seq: append.entry.seq,
                crc: line.crc,
            },
        ));
        self.position.next_seq += 1;
        Admitted::Added
    }

    /// Writes the batch's blobs, then its lines in one write, then syncs once.
    pub(crate) fn flush(&mut self, batch: &mut Batch) -> Result<(), SessionError> {
        if batch.answers.is_empty() {
            return Ok(());
        }
        self.write_blobs(&std::mem::take(&mut batch.blobs))?;
        self.write(&batch.bytes)?;
        self.sync()?;
        self.position.bytes += batch.bytes.len() as u64;
        Ok(())
    }

    /// Writes `entries` now, with the next seqs: the entries the writer adds itself (at an open, a
    /// close, a redaction). As every batch, each write holds at most a line's worth of bytes and is
    /// synced before the next, and a segment with no room left rolls first.
    pub(crate) fn write_now(&mut self, entries: Vec<Entry>) -> Result<Vec<Durable>, SessionError> {
        let mut durable = Vec::with_capacity(entries.len());
        let mut bytes = Vec::new();
        let mut lines: Vec<(Entry, u32)> = Vec::new();
        for mut entry in entries {
            entry.seq = self.position.next_seq + lines.len() as u64;
            let line = entry
                .encode()
                .map_err(|fault| encode_error(self.folder.session(), &entry, fault))?;
            let length = bytes.len() + line.bytes.len();
            let fits =
                length <= BATCH_BYTES && self.position.bytes + length as u64 <= self.roll_bytes;
            if !fits && !lines.is_empty() {
                self.write_lines(&mut bytes, &mut lines, &mut durable)?;
            }
            if lines.is_empty()
                && self.position.bytes + line.bytes.len() as u64 > self.roll_bytes
                && self.position.next_seq > self.position.first_seq
            {
                self.roll(entry.at, None)?;
            }
            bytes.extend_from_slice(&line.bytes);
            lines.push((entry, line.crc));
        }
        if !lines.is_empty() {
            self.write_lines(&mut bytes, &mut lines, &mut durable)?;
        }
        Ok(durable)
    }

    /// Writes and syncs `bytes`, the lines of `lines`, then takes them into the resume point.
    fn write_lines(
        &mut self,
        bytes: &mut Vec<u8>,
        lines: &mut Vec<(Entry, u32)>,
        durable: &mut Vec<Durable>,
    ) -> Result<(), SessionError> {
        self.write(bytes)?;
        self.sync()?;
        self.position.bytes += bytes.len() as u64;
        self.position.next_seq += lines.len() as u64;
        for (entry, crc) in lines.drain(..) {
            self.tracker.apply(&entry);
            durable.push(Durable {
                seq: entry.seq,
                crc,
            });
        }
        bytes.clear();
        Ok(())
    }

    /// Appends `segment.closed` and syncs it: the writer stopped cleanly.
    pub(crate) fn close(&mut self, at: UnixMillis) -> Result<Durable, SessionError> {
        let closed = Entry::new(0, at, Body::SegmentClosed(SegmentClosed {}));
        let written = self.write_now(vec![closed])?;
        written
            .first()
            .copied()
            .ok_or_else(|| SessionError::Closed {
                session: self.folder.session(),
            })
    }

    /// Starts the next segment, its header holding the resume point at `at`.
    pub(crate) fn roll(
        &mut self,
        at: UnixMillis,
        previous: Option<Previous>,
    ) -> Result<(), SessionError> {
        let number = self.position.segment + 1;
        let first_seq = self.position.next_seq;
        let header = segment_header(
            self.folder.session(),
            number,
            first_seq,
            previous.clone(),
            self.tracker.point(at),
        )?;
        self.file = AppendFile::create(&self.folder.segment(number), &header)?;
        self.position = Position {
            segment: number,
            first_seq,
            bytes: header.len() as u64,
            next_seq: first_seq,
        };
        self.segments.push(SegmentStart {
            number,
            first_seq,
            previous,
        });
        Ok(())
    }

    /// Stores blobs before the entries that name them. Identical content is stored once: a file
    /// already there is kept only if its bytes hash to its name, then synced with its folder, since
    /// a writer killed before its folder's sync may have left it; any other is replaced.
    pub(crate) fn write_blobs(&self, blobs: &[NewBlob]) -> Result<(), SessionError> {
        let mut kept = false;
        for blob in blobs {
            let path = self.folder.blob(&blob.reference.blob);
            if read_blob(&self.folder, &blob.reference).is_ok() {
                sync_file(&path)?;
                kept = true;
            } else {
                write_durably(&path, &blob.bytes)?;
            }
        }
        if kept {
            let folder = self.folder.blobs();
            sync_folder(&folder).map_err(SessionError::io(folder))?;
        }
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), SessionError> {
        #[cfg(feature = "fault-hooks")]
        if let Some(faults) = &self.faults {
            faults
                .before_write()
                .map_err(|error| self.injected(pluto_platform::append::AppendStep::Write, error))?;
        }
        Ok(self.file.append(bytes)?)
    }

    fn sync(&mut self) -> Result<(), SessionError> {
        #[cfg(feature = "fault-hooks")]
        if let Some(faults) = &self.faults {
            faults
                .before_sync()
                .map_err(|error| self.injected(pluto_platform::append::AppendStep::Sync, error))?;
        }
        Ok(self.file.sync()?)
    }

    /// A failure a test's hook made, as the append would report it.
    #[cfg(feature = "fault-hooks")]
    fn injected(
        &self,
        step: pluto_platform::append::AppendStep,
        error: std::io::Error,
    ) -> SessionError {
        SessionError::Append(pluto_platform::append::AppendError::Failed {
            path: self.file.path().to_owned(),
            step,
            error,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pluto_base::id::CommandId;
    use pluto_log::content::Digest;
    use pluto_log::header::RecentCommand;
    use pluto_log::line::MAX_LINE;

    fn session() -> SessionId {
        SessionId::from_parts(1_797_230_000_000, [3; 10])
    }

    fn resume(open: Vec<u64>, commands: Vec<RecentCommand>) -> ResumePoint {
        ResumePoint {
            context_from: 1,
            open,
            commands,
            ..ResumePoint::default()
        }
    }

    #[test]
    fn a_resume_point_too_long_for_a_line_keeps_its_most_recent_commands_and_says_so() {
        let commands: Vec<RecentCommand> = (1..=20_000u64)
            .map(|seq| RecentCommand {
                id: CommandId::from_parts(1_797_230_000_000 + seq, [7; 10]),
                digest: Digest::of(&seq.to_le_bytes()),
                seq,
                at: 1_797_230_000_000 + seq as i64,
            })
            .collect();
        let line = segment_header(
            session(),
            2,
            30_000,
            None,
            resume(vec![5], commands.clone()),
        )
        .unwrap();
        assert!(line.len() <= MAX_LINE);
        let header = Header::decode(&line).unwrap();
        assert!(header.resume.commands_cut);
        assert_eq!(header.resume.open, [5]);
        let kept = header.resume.commands.len();
        assert!((1_000..20_000).contains(&kept), "{kept} kept");
        assert_eq!(header.resume.commands, commands[commands.len() - kept..]);
        let mut one_more = header.clone();
        one_more.resume.commands = commands[commands.len() - kept - 1..].to_vec();
        assert!(one_more.encode().is_err(), "as many as fit are kept");

        let short = segment_header(
            session(),
            2,
            30_000,
            None,
            resume(vec![5], commands[..3].to_vec()),
        )
        .unwrap();
        let header = Header::decode(&short).unwrap();
        assert!(!header.resume.commands_cut);
        assert_eq!(header.resume.commands.len(), 3);
        assert!(
            !String::from_utf8_lossy(&short).contains("commands_cut"),
            "a header that holds them all keeps its bytes"
        );
    }

    #[test]
    fn open_seqs_that_alone_pass_a_line_refuse_the_header() {
        let open: Vec<u64> = (1_000_000_000..1_000_200_000).collect();
        let error = segment_header(session(), 2, 2_000_000_000, None, resume(open, Vec::new()))
            .unwrap_err();
        assert!(
            matches!(
                error,
                SessionError::HeaderTooLarge {
                    open: 200_000,
                    segment: 2,
                    ..
                }
            ),
            "{error}"
        );
        assert_eq!(error.code().name(), "session-header-too-large");
        assert!(
            error.to_string().contains("200000 entries are still open"),
            "{error}"
        );
    }
}
