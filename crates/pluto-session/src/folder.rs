//! A session's folder: `<data root>/sessions/<session id>/`, holding `lock` and `lock.holder`,
//! `log/<8-digit segment number>.jsonl` and `blobs/sha256-<hex>`
//! (docs/adr/0076-the-session-logs-format.md). Every path inside it is built here, from typed
//! values only: never from an entry's text.

use std::fs::{self, File, TryLockError};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use pluto_base::id::SessionId;
use pluto_log::content::Digest;
use pluto_log::entry::{Entry, read_line};
use pluto_log::header::{Header, HeaderFault};
use pluto_log::line::MAX_LINE;
use pluto_platform::layout;

use crate::error::SessionError;

/// The folder of one session.
#[derive(Clone, Debug)]
pub(crate) struct Folder {
    root: PathBuf,
    session: SessionId,
}

/// A segment of the log, as its header names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    /// Its number, from 1, which names its file.
    pub number: u32,
    /// Its header, or `None` when its first line is not a header of this session's segment: the
    /// segment is then read as damage.
    pub header: Option<Header>,
}

impl Folder {
    /// The folder of `session` in the data root `data_root`.
    pub(crate) fn new(data_root: &Path, session: SessionId) -> Self {
        Self {
            root: data_root.join(layout::SESSIONS).join(session.to_string()),
            session,
        }
    }

    pub(crate) fn session(&self) -> SessionId {
        self.session
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn lock(&self) -> PathBuf {
        self.root.join("lock")
    }

    pub(crate) fn log(&self) -> PathBuf {
        self.root.join("log")
    }

    pub(crate) fn blobs(&self) -> PathBuf {
        self.root.join("blobs")
    }

    /// `log/<8 digits>.jsonl`.
    pub(crate) fn segment(&self, number: u32) -> PathBuf {
        self.log().join(format!("{number:08}.jsonl"))
    }

    /// `blobs/sha256-<hex>`.
    pub(crate) fn blob(&self, digest: &Digest) -> PathBuf {
        self.blobs().join(digest.file_name())
    }

    /// The numbers of the segments in `log/`, in order. Other names are not the log's and are
    /// left alone.
    pub(crate) fn segment_numbers(&self) -> Result<Vec<u32>, SessionError> {
        let log = self.log();
        let mut numbers = Vec::new();
        for entry in fs::read_dir(&log).map_err(SessionError::io(&log))? {
            let entry = entry.map_err(SessionError::io(&log))?;
            if let Some(number) = entry.file_name().to_str().and_then(segment_number) {
                numbers.push(number);
            }
        }
        numbers.sort_unstable();
        Ok(numbers)
    }

    /// Every segment with its header, in order. A header a newer Pluto wrote refuses the log; a
    /// malformed one leaves its segment without a header.
    pub(crate) fn segments(&self) -> Result<Vec<Segment>, SessionError> {
        self.segment_numbers()?
            .into_iter()
            .map(|number| self.read_segment_header(number))
            .collect()
    }

    /// The header of segment `number`: its first line, read bounded.
    pub(crate) fn read_segment_header(&self, number: u32) -> Result<Segment, SessionError> {
        let path = self.segment(number);
        let lines = first_lines(&path, 1)?;
        let line = lines.first().map_or(&[][..], Vec::as_slice);
        match Header::decode(line) {
            Ok(header) if header.segment == number && header.session == self.session => {
                Ok(Segment {
                    number,
                    header: Some(header),
                })
            }
            Ok(_) | Err(HeaderFault::Line(_) | HeaderFault::Malformed) => Ok(Segment {
                number,
                header: None,
            }),
            Err(HeaderFault::Newer {
                version,
                readable_by,
            }) => Err(SessionError::VersionNewer {
                path,
                version,
                readable_by,
            }),
        }
    }

    /// The log's first entry, seq 1 at the start of segment 1, if it is whole: its `session.start`.
    pub(crate) fn first_entry(&self) -> Option<Entry> {
        let lines = first_lines(&self.segment(1), 2).ok()?;
        let (entry, _) = read_line(lines.get(1)?).ok()?;
        (entry.seq == 1).then_some(entry)
    }

    /// Removes what a killed durable write left in `log/` and `blobs/`: its temporaries, which
    /// only this session's writer makes. Run by the lock's holder alone.
    pub(crate) fn remove_stale_temporaries(&self) -> Result<(), SessionError> {
        for folder in [self.log(), self.blobs()] {
            let entries = match fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(SessionError::Io {
                        path: folder,
                        error,
                    });
                }
            };
            for entry in entries {
                let entry = entry.map_err(SessionError::io(&folder))?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.starts_with('.') && name.ends_with(".tmp") {
                    let path = entry.path();
                    fs::remove_file(&path).map_err(SessionError::io(path))?;
                }
            }
        }
        Ok(())
    }

    /// Whether a writer holds the session's lock now, probed with a shared lock that is let go at
    /// once (docs/adr/0066-the-durable-write-and-the-one-writer-lock.md). A lock that cannot be
    /// probed counts as free: a reader then reads the last segment as a stopped writer left it,
    /// which never shows a tear as damage.
    pub(crate) fn writer_holds_lock(&self) -> bool {
        let Ok(file) = File::open(self.lock()) else {
            return false;
        };
        match file.try_lock_shared() {
            Ok(()) => {
                let _ = file.unlock();
                false
            }
            Err(TryLockError::WouldBlock) => true,
            Err(TryLockError::Error(_)) => false,
        }
    }
}

/// The first `count` lines of the file at `path`, each read bounded to a line's length.
fn first_lines(path: &Path, count: usize) -> Result<Vec<Vec<u8>>, SessionError> {
    let file = File::open(path).map_err(SessionError::io(path))?;
    let mut reader = BufReader::new(file);
    let mut lines = Vec::with_capacity(count);
    for _ in 0..count {
        let mut line = Vec::new();
        (&mut reader)
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(SessionError::io(path))?;
        if line.is_empty() {
            break;
        }
        lines.push(line);
    }
    Ok(lines)
}

/// The number a segment's file name holds: 8 digits then `.jsonl`, from 1.
fn segment_number(name: &str) -> Option<u32> {
    let digits = name.strip_suffix(".jsonl")?;
    if digits.len() != 8 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|&number| number > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_eight_digit_segment_names_are_the_logs() {
        assert_eq!(segment_number("00000001.jsonl"), Some(1));
        assert_eq!(segment_number("12345678.jsonl"), Some(12_345_678));
        for other in [
            "00000000.jsonl",
            "0000001.jsonl",
            "000000001.jsonl",
            "00000001.jsonl.zst",
            ".00000001.jsonl.42-0.tmp",
            "0000000a.jsonl",
            "+0000001.jsonl",
        ] {
            assert_eq!(segment_number(other), None, "{other}");
        }
    }
}
