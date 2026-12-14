//! The log's append, the second way to write a file
//! (docs/adr/0066-the-durable-write-and-the-one-writer-lock.md).
//!
//! An [`AppendFile`] is a segment of a session's log, held open by its one writer, who holds the
//! log's lock ([`crate::lock`]):
//!
//! 1. [`AppendFile::create`] makes a new file through [`write_durably`], so that its first bytes
//!    (a segment's header) and its entry in the folder are durable before anything is appended;
//! 2. [`AppendFile::append`] writes a whole batch with one `write_all`;
//! 3. [`AppendFile::sync`] makes it durable (`sync_data`: `fdatasync` on Linux, `F_FULLFSYNC` on
//!    macOS, `FlushFileBuffers` on Windows). Entries waiting at the same time are synced together,
//!    which is the caller's to arrange.
//!
//! A failed write or sync is never retried: the kernel reports a lost write-back once and may drop
//! the data (PostgreSQL's finding of 2018). The file is then poisoned: every later call fails, and
//! nothing more is appended to it. Whoever opens the log next repairs it.
//!
//! [`sync_file`] is for that opener: a writer killed mid-write leaves its last bytes in the
//! system's cache, and syncing them before reading them makes durable what a reader may already
//! have seen; only a power loss can still take an entry back.
//!
//! Limits, stated:
//! - A write cut short (a full disk, a signal) leaves part of the batch in the file; the file is
//!   poisoned, and the next opener reads those bytes as a torn tail.
//! - On Windows, a folder cannot be synced, so the new file's entry rests on NTFS's journal
//!   ([`crate::durable`]'s limits).
//! - Every call blocks the calling thread: an async caller runs it on its blocking pool, never on
//!   its runtime's thread (docs/adr/0058-tokio-at-the-edges-a-pure-core.md).

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use pluto_base::error::{ErrorClass, ErrorCode};

use crate::durable::{WriteError, write_durably};

/// The code of an append that did not complete.
pub const APPEND_FAILED: ErrorCode = ErrorCode::new(
    "platform-append-failed",
    ErrorClass::Outside,
    "{path} could not be appended to, at the step {step}: {reason}",
);

/// The steps of an append file's life, as errors name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppendStep {
    /// Opening an existing file to append to it, or to sync it.
    Open,
    /// Writing a batch.
    Write,
    /// Syncing what was written.
    Sync,
}

impl AppendStep {
    /// The step's name, as errors show it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Write => "write",
            Self::Sync => "sync",
        }
    }
}

/// An append that did not complete.
#[derive(Debug)]
pub enum AppendError {
    /// The new file's durable write failed: nothing was created, or nothing durable.
    Create(WriteError),
    /// Opening, writing or syncing failed, now or before: the file takes nothing more.
    Failed {
        /// The file.
        path: PathBuf,
        /// The step that failed.
        step: AppendStep,
        /// The system's error, or the note that an earlier step failed.
        error: io::Error,
    },
}

impl AppendError {
    /// The error's stable code: the durable write's for a file not created, [`APPEND_FAILED`]
    /// otherwise.
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Create(error) => error.code(),
            Self::Failed { .. } => APPEND_FAILED,
        }
    }
}

impl fmt::Display for AppendError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Create(error) => fmt::Display::fmt(error, formatter),
            Self::Failed { path, step, error } => formatter.write_str(&APPEND_FAILED.render(&[
                ("path", &path.display()),
                ("step", &step.name()),
                ("reason", error),
            ])),
        }
    }
}

impl std::error::Error for AppendError {}

/// A file open to append to, by its one writer; see the module's documentation.
#[derive(Debug)]
pub struct AppendFile {
    file: File,
    path: PathBuf,
    /// Set by the first failed write or sync, after which every call fails.
    poisoned: bool,
}

impl AppendFile {
    /// Makes a new file at `path` holding `first` (a segment's header), durably, and opens it to
    /// append. A file already at `path` is replaced: the caller names a file that does not exist.
    /// The folder must exist.
    pub fn create(path: &Path, first: &[u8]) -> Result<Self, AppendError> {
        write_durably(path, first).map_err(AppendError::Create)?;
        Self::open(path)
    }

    /// Opens the existing file at `path` to append to it.
    pub fn open(path: &Path) -> Result<Self, AppendError> {
        let file = open_to_append(path).map_err(|error| AppendError::Failed {
            path: path.to_owned(),
            step: AppendStep::Open,
            error,
        })?;
        Ok(Self {
            file,
            path: path.to_owned(),
            poisoned: false,
        })
    }

    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes `bytes` at the end of the file, in one `write_all`. Not durable until [`Self::sync`].
    pub fn append(&mut self, bytes: &[u8]) -> Result<(), AppendError> {
        self.step(AppendStep::Write, |file| file.write_all(bytes))
    }

    /// Makes what was appended durable. A failure is never retried: the file is poisoned.
    pub fn sync(&mut self) -> Result<(), AppendError> {
        self.step(AppendStep::Sync, |file| file.sync_data())
    }

    /// Runs one step, unless an earlier one failed; a failure poisons the file.
    fn step(
        &mut self,
        step: AppendStep,
        run: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> Result<(), AppendError> {
        let failed = |error| AppendError::Failed {
            path: self.path.clone(),
            step,
            error,
        };
        if self.poisoned {
            return Err(failed(io::Error::other(
                "an earlier write or sync of this file failed: it takes nothing more",
            )));
        }
        match checkpoint(step).and_then(|()| run(&mut self.file)) {
            Ok(()) => Ok(()),
            Err(error) => {
                self.poisoned = true;
                Err(failed(error))
            }
        }
    }
}

/// Makes durable what any process wrote to the existing file at `path` and the system still
/// caches: the opener of a log runs it on the last segment before reading it, so that a killed
/// writer's last bytes, which a reader may have seen, survive a power loss. It opens the file with
/// write access, which Windows' flush needs, and never changes its content.
pub fn sync_file(path: &Path) -> Result<(), AppendError> {
    let failed = |step, error| AppendError::Failed {
        path: path.to_owned(),
        step,
        error,
    };
    let file = open_to_sync(path).map_err(|error| failed(AppendStep::Open, error))?;
    checkpoint(AppendStep::Sync)
        .and_then(|()| file.sync_all())
        .map_err(|error| failed(AppendStep::Sync, error))
}

/// Opens an existing file to append to it, never creating or truncating it.
#[expect(
    clippy::disallowed_methods,
    reason = "the log's append, the second way to write a file"
)]
fn open_to_append(path: &Path) -> io::Result<File> {
    fs::OpenOptions::new().append(true).open(path)
}

/// Opens an existing file with write access, to sync it, never creating, truncating or writing it.
#[expect(
    clippy::disallowed_methods,
    reason = "a sync needs write access on Windows; nothing is written"
)]
fn open_to_sync(path: &Path) -> io::Result<File> {
    fs::OpenOptions::new().write(true).open(path)
}

/// Where the tests make a step fail: nothing outside the tests.
#[cfg(not(test))]
#[inline(always)]
fn checkpoint(_step: AppendStep) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
use tests::checkpoint;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::durable::tests::scratch;
    use std::cell::Cell;

    thread_local! {
        /// A step at which this thread's next call fails, and how.
        static FAIL_AT: Cell<Option<(AppendStep, io::ErrorKind)>> = const { Cell::new(None) };
    }

    pub(super) fn checkpoint(step: AppendStep) -> io::Result<()> {
        match FAIL_AT.with(Cell::get) {
            Some((failing, kind)) if failing == step => {
                FAIL_AT.with(|cell| cell.set(None));
                Err(io::Error::from(kind))
            }
            _ => Ok(()),
        }
    }

    fn fail_next(step: AppendStep, kind: io::ErrorKind) {
        FAIL_AT.with(|cell| cell.set(Some((step, kind))));
    }

    #[test]
    fn create_writes_the_first_bytes_durably_then_appends_after_them() {
        let folder = scratch("append-create");
        let path = folder.join("00000001.jsonl");
        let mut file = AppendFile::create(&path, b"header\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"header\n");
        file.append(b"one\ntwo\n").unwrap();
        file.sync().unwrap();
        file.append(b"three\n").unwrap();
        file.sync().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"header\none\ntwo\nthree\n");
        assert_eq!(file.path(), path);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "a segment is the owner's alone");
        }
    }

    #[test]
    fn open_appends_to_an_existing_file_and_never_creates_one() {
        let folder = scratch("append-open");
        let path = folder.join("segment");
        drop(AppendFile::create(&path, b"a\n").unwrap());
        let mut file = AppendFile::open(&path).unwrap();
        file.append(b"b\n").unwrap();
        file.sync().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"a\nb\n");

        let error = AppendFile::open(&folder.join("absent")).unwrap_err();
        assert!(matches!(
            &error,
            AppendError::Failed { step: AppendStep::Open, error, .. }
                if error.kind() == io::ErrorKind::NotFound
        ));
        assert_eq!(error.code().name(), "platform-append-failed");
        assert!(!folder.join("absent").exists());
    }

    #[test]
    fn a_failed_sync_poisons_the_file_and_is_never_retried() {
        let folder = scratch("append-sync");
        let path = folder.join("segment");
        let mut file = AppendFile::create(&path, b"h\n").unwrap();
        file.append(b"x\n").unwrap();
        fail_next(AppendStep::Sync, io::ErrorKind::Other);
        let error = file.sync().unwrap_err();
        assert!(matches!(
            error,
            AppendError::Failed {
                step: AppendStep::Sync,
                ..
            }
        ));
        assert_eq!(error.code().name(), "platform-append-failed");
        assert!(error.to_string().contains("sync"), "{error}");

        // The hook is spent: a retried sync would succeed, so its failure proves the poison.
        let again = file.sync().unwrap_err();
        assert!(again.to_string().contains("earlier"), "{again}");
        let write = file.append(b"y\n").unwrap_err();
        assert!(
            matches!(
                write,
                AppendError::Failed {
                    step: AppendStep::Write,
                    ..
                }
            ),
            "{write}"
        );
        assert_eq!(
            fs::read(&path).unwrap(),
            b"h\nx\n",
            "nothing more is written"
        );
    }

    #[test]
    fn a_failed_write_poisons_the_file_too() {
        let folder = scratch("append-write");
        let path = folder.join("segment");
        let mut file = AppendFile::create(&path, b"h\n").unwrap();
        fail_next(AppendStep::Write, io::ErrorKind::StorageFull);
        let error = file.append(b"x\n").unwrap_err();
        assert!(matches!(
            &error,
            AppendError::Failed { step: AppendStep::Write, error, .. }
                if error.kind() == io::ErrorKind::StorageFull
        ));
        assert!(file.append(b"y\n").is_err());
        assert!(file.sync().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"h\n");
    }

    #[test]
    fn create_fails_with_the_durable_writes_code_in_a_missing_folder() {
        let folder = scratch("append-missing");
        let error = AppendFile::create(&folder.join("absent").join("segment"), b"h\n").unwrap_err();
        assert!(matches!(error, AppendError::Create(_)));
        assert_eq!(error.code().name(), "platform-write-failed");
    }

    #[test]
    fn sync_file_syncs_without_changing_the_content() {
        let folder = scratch("append-sync-file");
        let path = folder.join("segment");
        let mut file = AppendFile::create(&path, b"h\n").unwrap();
        file.append(b"cached\n").unwrap();
        sync_file(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"h\ncached\n");

        fail_next(AppendStep::Sync, io::ErrorKind::Other);
        let error = sync_file(&path).unwrap_err();
        assert!(matches!(
            error,
            AppendError::Failed {
                step: AppendStep::Sync,
                ..
            }
        ));
        let error = sync_file(&folder.join("absent")).unwrap_err();
        assert!(matches!(
            error,
            AppendError::Failed {
                step: AppendStep::Open,
                ..
            }
        ));
        assert!(!folder.join("absent").exists(), "sync_file creates nothing");
    }

    #[test]
    fn an_empty_append_and_a_large_one_complete() {
        let folder = scratch("append-sizes");
        let path = folder.join("segment");
        let mut file = AppendFile::create(&path, b"").unwrap();
        file.append(b"").unwrap();
        let large = vec![b'x'; 1 << 20];
        file.append(&large).unwrap();
        file.sync().unwrap();
        assert_eq!(fs::read(&path).unwrap(), large);
    }
}
