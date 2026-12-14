//! Test hooks for the writer, compiled only with the `fault-hooks` feature, which this crate's own
//! tests turn on and no program does.
//!
//! They make the writer's next write or sync of a segment fail as the system would report it, or
//! panic, or hold the writer's thread before its next batch, so that a test can fill its queue;
//! they count the syncs; and they make [`crate::Writer::open`] judge a log as a later version of
//! Pluto would, so that a test can resume a session after an upgrade. A failure is made before the
//! real call: the bytes of a failed sync are written, those of a failed write are not.

use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The hooks one test shares with one writer, through [`crate::Options`].
#[derive(Clone, Debug, Default)]
pub struct Faults(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    flags: Mutex<Flags>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct Flags {
    fail_write: bool,
    fail_sync: bool,
    panic_write: bool,
    syncs: u64,
    version: Option<u32>,
    hold: bool,
    holding: bool,
}

impl Faults {
    /// New hooks, none set.
    pub fn new() -> Self {
        Self::default()
    }

    fn flags(&self) -> MutexGuard<'_, Flags> {
        self.0.flags.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes the writer's next write of a batch fail, before any byte is written.
    pub fn fail_next_write(&self) {
        self.flags().fail_write = true;
    }

    /// Makes the writer's next sync of a segment fail, after its batch was written.
    pub fn fail_next_sync(&self) {
        self.flags().fail_sync = true;
    }

    /// Makes the writer's thread panic at its next write of a batch, the batch gathered.
    pub fn panic_next_write(&self) {
        self.flags().panic_write = true;
    }

    /// Makes [`crate::Writer::open`] take `version` as the version of the kinds this Pluto writes:
    /// a log closed at a lower one is then a log from before an upgrade. The segments written
    /// keep pluto-log's version in their header.
    pub fn pretend_version(&self, version: u32) {
        self.flags().version = Some(version);
    }

    /// The version a test pretends, if any.
    pub(crate) fn version(&self) -> Option<u32> {
        self.flags().version
    }

    /// How many syncs of a segment the writer has made, or tried, since these hooks were made.
    pub fn syncs(&self) -> u64 {
        self.flags().syncs
    }

    /// Holds the writer's thread once it has taken its next request, before it takes any more,
    /// until [`Self::release`].
    pub fn hold(&self) {
        self.flags().hold = true;
    }

    /// Lets a held writer go on.
    pub fn release(&self) {
        self.flags().hold = false;
        self.0.changed.notify_all();
    }

    /// Waits, at most `timeout`, until the writer is held; says whether it is.
    pub fn wait_until_holding(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut flags = self.flags();
        while !flags.holding {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            flags = self
                .0
                .changed
                .wait_timeout(flags, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }

    /// Where the writer is held.
    pub(crate) fn hold_point(&self) {
        let mut flags = self.flags();
        if !flags.hold {
            return;
        }
        flags.holding = true;
        self.0.changed.notify_all();
        while flags.hold {
            flags = self
                .0
                .changed
                .wait(flags)
                .unwrap_or_else(PoisonError::into_inner);
        }
        flags.holding = false;
    }

    /// Before a write: the panic or the failure asked for, once.
    pub(crate) fn before_write(&self) -> io::Result<()> {
        let mut flags = self.flags();
        if std::mem::take(&mut flags.panic_write) {
            drop(flags);
            panic!("a panic made by the test's fault hook");
        }
        Self::take(&mut flags.fail_write)
    }

    /// Before a sync: counted, then the failure asked for, once.
    pub(crate) fn before_sync(&self) -> io::Result<()> {
        let mut flags = self.flags();
        flags.syncs += 1;
        Self::take(&mut flags.fail_sync)
    }

    fn take(flag: &mut bool) -> io::Result<()> {
        if std::mem::take(flag) {
            Err(io::Error::other("a failure made by the test's fault hook"))
        } else {
            Ok(())
        }
    }
}
