//! The one way to write a whole file (docs/adr/0066-the-durable-write-and-the-one-writer-lock.md).
//!
//! [`write_durably`] leaves the target holding either its old content or the new one, never a
//! mixture, and once it returns `Ok` the new content survives a power loss as far as the system
//! promises it:
//!
//! 1. a temporary file is created exclusively in the target's folder (mode 0600 on Unix);
//! 2. the bytes are written to it, then synced (`sync_all`: `fsync` on Linux, `F_FULLFSYNC` on
//!    macOS, `FlushFileBuffers` on Windows);
//! 3. it is renamed over the target;
//! 4. on Unix the folder is synced, so that the rename itself is durable. Windows offers no
//!    documented way to flush a folder without administrator rights (see the limits below).
//!
//! A failed sync is never retried: the kernel reports a lost write-back once and may drop the data
//! (PostgreSQL's finding of 2018), so the error is returned and the data counted as not durable.
//!
//! Limits, stated:
//! - On Windows the rename is atomic, since NTFS journals it, but nothing makes it durable: after a
//!   power loss Windows may give back the old content. Another program may also hold the target
//!   for a moment (an indexer, an antivirus): the rename is retried for at most a second.
//! - A process killed during a write may leave its temporary file, named
//!   `.<target>.<pid>-<n>.tmp`, beside the target. Whoever owns a folder removes its own stale
//!   temporaries when it opens it, as [`crate::layout::open`] does.
//! - A symbolic link at the target is replaced by a regular file; the link's own target is left as
//!   it was.
//! - It blocks the calling thread for two syncs, milliseconds on an SSD
//!   (docs/measurements.md): an async caller runs it on its blocking pool, never on its runtime's
//!   thread (docs/adr/0058-tokio-at-the-edges-a-pure-core.md).
//!
//! Every other way to write a file is refused by clippy outside this crate (`clippy.toml`).

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use std::{fmt, fs};

use pluto_base::error::{ErrorClass, ErrorCode};

/// The code of a write that did not complete.
pub const WRITE_FAILED: ErrorCode = ErrorCode::new(
    "platform-write-failed",
    ErrorClass::Outside,
    "{path} was not written durably, at the step {step}: {reason}",
);

/// The steps of a durable write, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Creating the temporary file. The target is untouched.
    Create,
    /// Writing the bytes to it. The target is untouched.
    Write,
    /// Syncing it. The target is untouched.
    Sync,
    /// Renaming it over the target. The target is untouched.
    Rename,
    /// Syncing the folder, on Unix. The target holds the new content, which may not survive a
    /// power loss.
    SyncFolder,
}

impl Step {
    /// The step's name, as errors show it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Write => "write",
            Self::Sync => "sync",
            Self::Rename => "rename",
            Self::SyncFolder => "sync-folder",
        }
    }
}

/// A durable write that did not complete.
#[derive(Debug)]
pub struct WriteError {
    /// The target.
    pub path: PathBuf,
    /// The step that failed.
    pub step: Step,
    /// The system's error.
    pub error: io::Error,
}

impl WriteError {
    /// The error's code: [`WRITE_FAILED`].
    pub const fn code(&self) -> ErrorCode {
        WRITE_FAILED
    }
}

impl fmt::Display for WriteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&WRITE_FAILED.render(&[
            ("path", &self.path.display()),
            ("step", &self.step.name()),
            ("reason", &self.error),
        ]))
    }
}

impl std::error::Error for WriteError {}

/// Replaces the content of the file at `path` with `bytes`, durably; see the module's
/// documentation. The folder must exist.
pub fn write_durably(path: &Path, bytes: &[u8]) -> Result<(), WriteError> {
    let failed = |step, error| WriteError {
        path: path.to_owned(),
        step,
        error,
    };
    let folder = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let Some(name) = path.file_name() else {
        return Err(failed(
            Step::Create,
            io::Error::from(io::ErrorKind::InvalidInput),
        ));
    };
    let (temporary, mut file) =
        create_temporary(folder, name).map_err(|error| failed(Step::Create, error))?;
    let replaced = (|| {
        checkpoint(Step::Write)
            .and_then(|()| file.write_all(bytes))
            .map_err(|error| (Step::Write, error))?;
        checkpoint(Step::Sync)
            .and_then(|()| file.sync_all())
            .map_err(|error| (Step::Sync, error))?;
        drop(file);
        checkpoint(Step::Rename)
            .and_then(|()| rename_over(&temporary, path))
            .map_err(|error| (Step::Rename, error))
    })();
    if let Err((step, error)) = replaced {
        // The target is untouched; the temporary goes. Its removal failing changes nothing for the
        // caller, who learns of the first failure.
        let _ = fs::remove_file(&temporary);
        return Err(failed(step, error));
    }
    checkpoint(Step::SyncFolder)
        .and_then(|()| sync_folder(folder))
        .map_err(|error| failed(Step::SyncFolder, error))
}

/// Creates a new, empty temporary file in `folder` for the target `name`, under a name no other
/// writer uses: the process's id and a counter, created exclusively so that a clash is retried.
fn create_temporary(folder: &Path, name: &std::ffi::OsStr) -> io::Result<(PathBuf, File)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    const ATTEMPTS: usize = 100;
    let mut last_error = io::Error::from(io::ErrorKind::AlreadyExists);
    for _ in 0..ATTEMPTS {
        let mut temporary_name = std::ffi::OsString::from(".");
        temporary_name.push(name);
        temporary_name.push(format!(
            ".{}-{}.tmp",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let temporary = folder.join(temporary_name);
        match create_new_private(&temporary) {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last_error = error,
            Err(error) => return Err(error),
        }
    }
    Err(last_error)
}

/// Opens a file that must not exist yet, for writing, mode 0600 on Unix.
#[expect(
    clippy::disallowed_methods,
    reason = "the durable write's own temporary file"
)]
pub(crate) fn create_new_private(path: &Path) -> io::Result<File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Renames `from` over `to`. On Windows, a sharing violation or a refused access, which another
/// program holding `to` for a moment causes, is retried for at most a second.
#[expect(clippy::disallowed_methods, reason = "the durable write's rename")]
fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    const ATTEMPTS: u32 = 20;
    const PAUSE: Duration = Duration::from_millis(50);
    let mut attempt = 1;
    loop {
        match fs::rename(from, to) {
            Err(error)
                if cfg!(windows) && is_transient_on_windows(&error) && attempt < ATTEMPTS =>
            {
                attempt += 1;
                std::thread::sleep(PAUSE);
            }
            result => return result,
        }
    }
}

/// `ERROR_ACCESS_DENIED` (5) and `ERROR_SHARING_VIOLATION` (32), what Windows answers while
/// another program holds a file.
fn is_transient_on_windows(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5 | 32))
}

/// Syncs the folder's entries, so that a rename in it survives a power loss. Unix only: Windows
/// has no documented way to do it without administrator rights.
pub fn sync_folder(folder: &Path) -> io::Result<()> {
    if cfg!(unix) {
        File::open(folder)?.sync_all()
    } else {
        Ok(())
    }
}

/// Where the tests interrupt a write: nothing outside the tests.
#[cfg(not(test))]
#[inline(always)]
fn checkpoint(_step: Step) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
use tests::checkpoint;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;
    use std::process::Command;

    thread_local! {
        /// A step at which this thread's next write fails, and how.
        static FAIL_AT: Cell<Option<(Step, io::ErrorKind)>> = const { Cell::new(None) };
    }

    /// Held by every test of this crate while it starts a process, and by a test that needs no
    /// other test's process to start meanwhile: a child that another test forks holds a copy of
    /// every open file of this process until it execs, so it may hold for a moment a lock a test
    /// has just dropped.
    static SPAWNING: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Takes [`SPAWNING`], whatever a test that panicked while holding it left.
    pub(crate) fn spawning() -> std::sync::MutexGuard<'static, ()> {
        SPAWNING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The variable that makes a child process abort before a step.
    const ABORT_AT: &str = "PLUTO_PLATFORM_TEST_ABORT_AT";
    /// The variable that names the child's target.
    const TARGET: &str = "PLUTO_PLATFORM_TEST_TARGET";

    pub(crate) fn checkpoint(step: Step) -> io::Result<()> {
        if std::env::var(ABORT_AT).as_deref() == Ok(step.name()) {
            std::process::abort();
        }
        match FAIL_AT.with(Cell::get) {
            Some((failing, kind)) if failing == step => {
                FAIL_AT.with(|cell| cell.set(None));
                Err(io::Error::from(kind))
            }
            _ => Ok(()),
        }
    }

    /// A new, empty folder for one test, under the system's temporary folder, removed with what
    /// it holds when the test ends.
    pub(crate) struct Scratch(PathBuf);

    impl std::ops::Deref for Scratch {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl AsRef<Path> for Scratch {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn scratch(name: &str) -> Scratch {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let folder = std::env::temp_dir().join(format!(
            "pluto-platform-test-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Scratch(folder)
    }

    /// The names in `folder`, sorted.
    fn entries(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_write_replaces_the_content_and_leaves_no_temporary() {
        let folder = scratch("replace");
        let target = folder.join("settings.toml");
        write_durably(&target, b"old").unwrap();
        write_durably(&target, b"new").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(entries(&folder), ["settings.toml"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&target).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn an_empty_write_and_a_large_one_complete() {
        let folder = scratch("sizes");
        let target = folder.join("file");
        write_durably(&target, b"").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"");
        let large = vec![0xa5; 8 << 20];
        write_durably(&target, &large).unwrap();
        assert_eq!(fs::read(&target).unwrap(), large);
    }

    #[test]
    fn a_failure_before_the_rename_leaves_the_target_and_no_temporary() {
        for (step, kind) in [
            (Step::Write, io::ErrorKind::StorageFull),
            (Step::Sync, io::ErrorKind::Other),
            (Step::Rename, io::ErrorKind::PermissionDenied),
        ] {
            let folder = scratch("failure");
            let target = folder.join("file");
            write_durably(&target, b"old").unwrap();
            FAIL_AT.with(|cell| cell.set(Some((step, kind))));
            let error = write_durably(&target, b"new").unwrap_err();
            assert_eq!((error.step, error.error.kind()), (step, kind));
            assert_eq!(error.code().name(), "platform-write-failed");
            assert!(error.to_string().contains(step.name()), "{error}");
            assert_eq!(fs::read(&target).unwrap(), b"old", "{step:?}");
            assert_eq!(entries(&folder), ["file"], "{step:?}");
        }
    }

    #[test]
    fn a_failed_folder_sync_is_reported_after_the_rename() {
        let folder = scratch("folder-sync");
        let target = folder.join("file");
        FAIL_AT.with(|cell| cell.set(Some((Step::SyncFolder, io::ErrorKind::Other))));
        let error = write_durably(&target, b"new").unwrap_err();
        assert_eq!(error.step, Step::SyncFolder);
        assert_eq!(fs::read(&target).unwrap(), b"new");
    }

    #[test]
    fn a_missing_folder_fails_at_create() {
        let folder = scratch("missing");
        let error = write_durably(&folder.join("absent").join("file"), b"x").unwrap_err();
        assert_eq!(
            (error.step, error.error.kind()),
            (Step::Create, io::ErrorKind::NotFound)
        );
    }

    #[test]
    fn a_reader_holding_the_target_does_not_block_the_write() {
        let folder = scratch("reader");
        let target = folder.join("file");
        write_durably(&target, b"old").unwrap();
        let held = File::open(&target).unwrap();
        write_durably(&target, b"new").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        drop(held);
    }

    /// Run by [`a_write_killed_at_any_step_leaves_the_old_or_the_new_content`] in a child process,
    /// which aborts before the step its environment names.
    #[test]
    #[ignore = "a child process of another test"]
    fn child_writes_then_aborts() {
        let target = PathBuf::from(std::env::var_os(TARGET).unwrap());
        let _ = write_durably(&target, b"new");
    }

    #[test]
    fn a_write_killed_at_any_step_leaves_the_old_or_the_new_content() {
        let test_binary = std::env::current_exe().unwrap();
        for (step, expected) in [
            (Step::Write, b"old"),
            (Step::Sync, b"old"),
            (Step::Rename, b"old"),
            (Step::SyncFolder, b"new"),
        ] {
            let folder = scratch("killed");
            let target = folder.join("file");
            write_durably(&target, b"old").unwrap();
            let spawning = spawning();
            let status = Command::new(&test_binary)
                .args([
                    "--exact",
                    "durable::tests::child_writes_then_aborts",
                    "--ignored",
                    "--quiet",
                ])
                .env(ABORT_AT, step.name())
                .env(TARGET, &target)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap();
            drop(spawning);
            assert!(!status.success(), "the child must abort before {step:?}");
            // It died of its abort, not of something else that a passing check would hide.
            #[cfg(unix)]
            assert_eq!(
                std::os::unix::process::ExitStatusExt::signal(&status),
                Some(6),
                "SIGABRT"
            );
            assert_eq!(
                fs::read(&target).unwrap(),
                expected,
                "killed before {step:?}"
            );
            // What a killed write may leave: its own temporary, until the rename, never another
            // file.
            let temporaries = entries(&folder)
                .iter()
                .filter(|name| name.ends_with(".tmp"))
                .count();
            assert_eq!(
                temporaries,
                usize::from(step != Step::SyncFolder),
                "{step:?}"
            );
            for name in entries(&folder) {
                assert!(
                    name == "file" || (name.starts_with(".file.") && name.ends_with(".tmp")),
                    "{name}"
                );
            }
        }
    }
}
