//! The one writer's lock (docs/adr/0066-the-durable-write-and-the-one-writer-lock.md).
//!
//! A [`Lock`] is held on a file of its own, beside what it guards, never on the guarded file:
//! Windows' locks are mandatory and would stop readers, and it cannot lock a file opened only to
//! append. It uses the system's own lock (`flock` on Linux and macOS, `LockFileEx` on Windows,
//! through `File::try_lock`), which the kernel releases when the holding process dies, so that no
//! lock outlives its holder. Windows may release it after a delay, so a taker waits a bounded time
//! before it reports the lock held.
//!
//! The holder writes who it is beside the lock, in `<lock>.holder`: its process id, when it took
//! the lock, and on Linux its boot and its control group, which names its unit. A refused taker names them, since a frozen holder looks alive.
//! That file is text for people, never parsed, so it carries no version.
//!
//! Std opens files with close-on-exec, so a child process started while the lock is held never
//! keeps it.

use std::fmt;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use pluto_base::error::{ErrorClass, ErrorCode};

use crate::durable::write_durably;

/// The code of a lock another process holds.
pub const LOCK_HELD: ErrorCode = ErrorCode::new(
    "platform-lock-held",
    ErrorClass::TryAgain,
    "{path} is held by another process ({holder})",
);

/// The code of a lock that could not be taken for another reason.
pub const LOCK_FAILED: ErrorCode = ErrorCode::new(
    "platform-lock-failed",
    ErrorClass::Outside,
    "{path} could not be locked: {reason}",
);

/// How long a taker waits for a lock before it reports it held: long enough for Windows to release
/// a dead holder's lock.
pub const DEFAULT_WAIT: Duration = Duration::from_secs(2);

/// How often a waiting taker tries again, only while it waits.
const RETRY: Duration = Duration::from_millis(50);

/// The most of a holder's file a refused taker reads.
const HOLDER_MAX_BYTES: u64 = 1024;

/// A held lock, released when dropped or when its process dies.
#[derive(Debug)]
pub struct Lock {
    // Holding the open file holds the lock.
    _file: File,
    holder: PathBuf,
}

/// Why a lock was not taken.
#[derive(Debug)]
pub enum LockError {
    /// Another process holds it.
    Held {
        /// The lock's file.
        path: PathBuf,
        /// What the holder wrote of itself, or that it wrote nothing.
        holder: String,
    },
    /// The lock's file could not be opened, locked or described.
    Failed {
        /// The lock's file.
        path: PathBuf,
        /// The system's error.
        error: io::Error,
    },
}

impl LockError {
    /// The error's stable code.
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Held { .. } => LOCK_HELD,
            Self::Failed { .. } => LOCK_FAILED,
        }
    }
}

impl fmt::Display for LockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Held { path, holder } => {
                LOCK_HELD.render(&[("path", &path.display()), ("holder", holder)])
            }
            Self::Failed { path, error } => {
                LOCK_FAILED.render(&[("path", &path.display()), ("reason", error)])
            }
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for LockError {}

impl Lock {
    /// Takes the lock held on the file at `path`, created if needed (mode 0600 on Unix), waiting
    /// at most `wait` while another process holds it; a wait too long to count is endless. It
    /// blocks the calling thread while it waits, and for the durable write of its note: an async
    /// caller runs it on its blocking pool (docs/adr/0058-tokio-at-the-edges-a-pure-core.md).
    pub fn acquire(path: &Path, wait: Duration) -> Result<Self, LockError> {
        let failed = |error| LockError::Failed {
            path: path.to_owned(),
            error,
        };
        let file = open_lock_file(path).map_err(failed)?;
        let deadline = Instant::now().checked_add(wait);
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) => {
                    let now = Instant::now();
                    let left =
                        deadline.map_or(RETRY, |deadline| deadline.saturating_duration_since(now));
                    if left.is_zero() {
                        return Err(LockError::Held {
                            path: path.to_owned(),
                            holder: read_holder(&holder_path(path)),
                        });
                    }
                    std::thread::sleep(RETRY.min(left));
                }
                Err(TryLockError::Error(error)) => return Err(failed(error)),
            }
        }
        let holder = holder_path(path);
        write_durably(&holder, describe_this_process().as_bytes())
            .map_err(|error| failed(error.error))?;
        Ok(Self {
            _file: file,
            holder,
        })
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // The next holder writes its own; a stale one would only mislead a refused taker. The lock
        // itself goes with the file, closed after this.
        let _ = fs::remove_file(&self.holder);
    }
}

/// `<lock>.holder`, beside the lock's file.
fn holder_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".holder");
    PathBuf::from(name)
}

/// Opens the lock's file, created if needed, never truncated: its content does not matter.
#[expect(
    clippy::disallowed_methods,
    reason = "the lock's own file, which is never written"
)]
fn open_lock_file(path: &Path) -> io::Result<File> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// What a holder wrote of itself, cut and escaped, since another process wrote it.
fn read_holder(path: &Path) -> String {
    let mut bytes = Vec::new();
    match File::open(path).and_then(|file| file.take(HOLDER_MAX_BYTES).read_to_end(&mut bytes)) {
        Ok(_) if !bytes.is_empty() => String::from_utf8_lossy(&bytes)
            .trim_end()
            .replace('\n', ", ")
            .escape_debug()
            .to_string(),
        _ => "it has not said who it is".to_owned(),
    }
}

/// This process, as a refused taker will read it: one `key value` per line.
fn describe_this_process() -> String {
    let started = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default();
    let mut text = format!(
        "pid {}\nlocked at unix time {started}\n",
        std::process::id()
    );
    if cfg!(target_os = "linux") {
        if let Ok(boot) = fs::read_to_string("/proc/sys/kernel/random/boot_id") {
            text.push_str(&format!("boot {}\n", boot.trim()));
        }
        // The unified hierarchy's line, `0::/user.slice/…/name.service`: the unit is its last part.
        if let Ok(cgroup) = fs::read_to_string("/proc/self/cgroup")
            && let Some(unit) = cgroup.lines().find_map(|line| line.strip_prefix("0::"))
        {
            text.push_str(&format!("cgroup {unit}\n"));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::durable::tests::{scratch, spawning};
    use std::process::{Child, Command, Stdio};

    /// The variable that names the lock a child process takes and holds until it is killed.
    const HOLD: &str = "PLUTO_PLATFORM_TEST_HOLD";

    #[test]
    fn a_second_taker_is_refused_with_the_holder_named() {
        // It takes the lock again at once after dropping it: no other test's process may start
        // meanwhile and hold a copy of the lock's file (see `spawning`).
        let _spawning = spawning();
        let folder = scratch("lock-second");
        let path = folder.join("lock");
        let first = Lock::acquire(&path, DEFAULT_WAIT).unwrap();
        let started = Instant::now();
        let error = Lock::acquire(&path, Duration::from_millis(200)).unwrap_err();
        assert!(
            started.elapsed() >= Duration::from_millis(200),
            "it waits before refusing"
        );
        assert_eq!(error.code().name(), "platform-lock-held");
        assert!(
            error
                .to_string()
                .contains(&format!("pid {}", std::process::id())),
            "{error}"
        );
        drop(first);
        assert!(
            !holder_path(&path).exists(),
            "the holder's note goes with the lock"
        );
        drop(Lock::acquire(&path, Duration::ZERO).unwrap());
        // A wait too long to count is endless, never an overflow.
        Lock::acquire(&path, Duration::MAX).unwrap();
    }

    #[test]
    fn a_missing_folder_fails() {
        let folder = scratch("lock-missing");
        let error = Lock::acquire(&folder.join("absent").join("lock"), Duration::ZERO).unwrap_err();
        assert_eq!(error.code().name(), "platform-lock-failed");
    }

    /// Run by the tests below in a child process: takes the lock its environment names, says so on
    /// its output, and holds it until it is killed.
    #[test]
    #[ignore = "a child process of another test"]
    fn child_holds_a_lock() {
        let path = PathBuf::from(std::env::var_os(HOLD).unwrap());
        let _lock = Lock::acquire(&path, DEFAULT_WAIT).unwrap();
        println!("held");
        std::thread::sleep(Duration::from_secs(60));
    }

    /// A child process that holds the lock at `path`, once it has said it does. Its caller holds
    /// [`spawning`] while it starts.
    fn child_holding(path: &Path) -> Child {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "lock::tests::child_holds_a_lock",
                "--ignored",
                "--nocapture",
                "--quiet",
            ])
            .env(HOLD, path)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = child.stdout.take().unwrap();
        let mut said = Vec::new();
        let mut byte = [0];
        while !said.ends_with(b"held") && output.read(&mut byte).unwrap() == 1 {
            said.push(byte[0]);
        }
        assert!(said.ends_with(b"held"), "the child did not take the lock");
        child
    }

    #[test]
    fn a_killed_holder_releases_the_lock() {
        let folder = scratch("lock-killed");
        let path = folder.join("lock");
        let mut child = {
            let _spawning = spawning();
            child_holding(&path)
        };
        let error = Lock::acquire(&path, Duration::from_millis(100)).unwrap_err();
        assert!(
            error.to_string().contains(&format!("pid {}", child.id())),
            "{error}"
        );
        child.kill().unwrap();
        child.wait().unwrap();
        Lock::acquire(&path, Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn a_child_process_started_while_locked_does_not_keep_the_lock() {
        let folder = scratch("lock-child");
        let path = folder.join("lock");
        let other = folder.join("other-lock");
        // No other test's process starts until this one is done: one forked meanwhile would hold
        // a copy of the lock's file until it execs, which is not what this test is about.
        let _spawning = spawning();
        let lock = Lock::acquire(&path, DEFAULT_WAIT).unwrap();
        // Any child process will do; this one stays alive until it is killed.
        let mut child = child_holding(&other);
        drop(lock);
        Lock::acquire(&path, Duration::ZERO).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
