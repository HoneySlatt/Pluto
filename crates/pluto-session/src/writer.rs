//! The one writer of a session's log, under its lock (docs/adr/0076-the-session-logs-format.md,
//! docs/adr/0066-the-durable-write-and-the-one-writer-lock.md,
//! docs/adr/0059-ownership-cancellation-and-limits.md).
//!
//! A [`Writer`] owns one thread, which owns the log: the lock, the segment being written, the next
//! seq and the resume point. Callers send it entries through a bounded queue
//! ([`crate::QUEUE_BOUND`]) and get a [`Ticket`] each. The thread takes what waits, up to a line's
//! worth of bytes (1 MiB) or a single entry, writes the blobs
//! those entries name, then the batch in one write, then syncs once, then answers every ticket of
//! the batch; one unsynced batch at a time. A failed write or sync stops it: every ticket waiting
//! or to come gets the failure, and nothing more is written until the log is opened again.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use pluto_base::id::{CommandId, SessionId};
use pluto_base::time::UnixMillis;
use pluto_log::content::{Digest, NewBlob};
use pluto_log::entry::{Body, Entry};
use pluto_log::header::{RecentCommand, ResumePoint};
use pluto_log::kinds::SessionStart;
use pluto_platform::append::AppendFile;
use pluto_platform::lock::{self, Lock};

use crate::error::SessionError;
use crate::folder::Folder;
use crate::log::{Admitted, BATCH_BYTES, Batch, Log, segment_header};
use crate::queue::{Closed, Queue};
use crate::read::DamageRange;
use crate::redact::{self, Edit, Redacted, RedactionDone};
use crate::resume::Tracker;

/// The size at which a segment rolls: the next entry that would pass it starts a new segment.
pub const ROLL_BYTES: u64 = 8 << 20;

/// How a writer is made or opened: [`Options::default`], then its `with_…` methods. New options may
/// come without breaking a caller.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Options {
    /// How long to wait for the session's lock while another process holds it, before reporting
    /// it held: [`lock::DEFAULT_WAIT`] by default.
    pub lock_wait: Duration,
    /// The size at which a segment rolls, [`ROLL_BYTES`] by default; tests roll at a few KiB. It
    /// is kept below [`crate::MAX_SEGMENT_BYTES`] less a batch.
    pub roll_bytes: u64,
    /// For [`Writer::open`] only: the damaged ranges the owner acknowledges, by a command. One
    /// `damage.acknowledged` entry is appended for each, then the log opens if they cover its
    /// damage.
    pub acknowledge: Vec<DamageRange>,
    /// The test hooks, with the `fault-hooks` feature.
    #[cfg(feature = "fault-hooks")]
    pub faults: Option<crate::faults::Faults>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            lock_wait: lock::DEFAULT_WAIT,
            roll_bytes: ROLL_BYTES,
            acknowledge: Vec::new(),
            #[cfg(feature = "fault-hooks")]
            faults: None,
        }
    }
}

impl Options {
    /// These options, with the lock waited for at most `wait`.
    pub fn with_lock_wait(mut self, wait: Duration) -> Self {
        self.lock_wait = wait;
        self
    }

    /// These options, with segments rolling at `bytes`.
    pub fn with_roll_bytes(mut self, bytes: u64) -> Self {
        self.roll_bytes = bytes;
        self
    }

    /// These options, acknowledging the damaged `ranges` at [`Writer::open`].
    pub fn with_acknowledged(mut self, ranges: Vec<DamageRange>) -> Self {
        self.acknowledge = ranges;
        self
    }

    /// These options, with a test's hooks.
    #[cfg(feature = "fault-hooks")]
    pub fn with_faults(mut self, faults: crate::faults::Faults) -> Self {
        self.faults = Some(faults);
        self
    }
}

/// An entry to append: its body and envelope, less the seq the writer gives it, and the blobs its
/// content names, which the writer stores before the entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// Its body.
    pub body: Body,
    /// When it happened.
    pub at: UnixMillis,
    /// The seq of the entry that opened its sub-agent's branch, if any.
    pub branch: Option<u64>,
    /// The command that caused it, if any.
    pub cause: Option<CommandId>,
    /// Named links to other entries, by seq. An outcome given to [`OutcomeSlot::fill`] gets
    /// `intent` from its slot when it has none.
    pub refs: BTreeMap<String, u64>,
    /// The blobs its content names that may not be stored yet.
    pub blobs: Vec<NewBlob>,
}

impl Pending {
    /// An entry of `body` at `at`, with no branch, cause, refs or blobs.
    pub fn new(body: Body, at: UnixMillis) -> Self {
        Self {
            body,
            at,
            branch: None,
            cause: None,
            refs: BTreeMap::new(),
            blobs: Vec::new(),
        }
    }

    /// This entry with one more named link.
    pub fn with_ref(mut self, name: &str, seq: u64) -> Self {
        self.refs.insert(name.to_owned(), seq);
        self
    }

    /// This entry with the blobs its content names.
    pub fn with_blobs(mut self, blobs: Vec<NewBlob>) -> Self {
        self.blobs = blobs;
        self
    }

    /// The entry, its seq not given yet.
    fn into_entry(self) -> (Entry, Vec<NewBlob>) {
        let entry = Entry {
            seq: 0,
            at: self.at,
            branch: self.branch,
            cause: self.cause,
            refs: self.refs,
            body: self.body,
        };
        (entry, self.blobs)
    }
}

/// An entry made durable: its seq, and its line's checksum, which a reference keeps beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Durable {
    /// Its seq.
    pub seq: u64,
    /// Its CRC-32C.
    pub crc: u32,
}

/// The answer to one entry: [`Durable`] once the batch holding it is synced, or why not.
/// Dropping it stops nothing: the entry is written all the same (a cancel never cuts an append).
#[derive(Debug)]
pub struct Ticket {
    answer: Receiver<Result<Durable, SessionError>>,
    /// Asked why, when the answer was dropped unsent: by a thread that panicked.
    shared: Arc<Shared>,
}

impl Ticket {
    fn new(shared: &Arc<Shared>) -> (Reply<Durable>, Self) {
        let (reply, answer) = sync_channel(1);
        let shared = shared.clone();
        (reply, Self { answer, shared })
    }

    fn failed(shared: &Arc<Shared>, error: SessionError) -> Self {
        let (reply, ticket) = Self::new(shared);
        let _ = reply.send(Err(error));
        ticket
    }

    /// Waits until the entry is durable, or the writer refused or failed it.
    pub fn wait(self) -> Result<Durable, SessionError> {
        self.answer
            .recv()
            .unwrap_or_else(|_| Err(self.shared.unanswered()))
    }
}

/// The place an intent reserved in the writer's queue for its outcome
/// (docs/adr/0076-the-session-logs-format.md: "an intent reserves its outcome's place"). Filling
/// it never waits, so that an outcome is never dropped by a cancel or a full queue. Dropped
/// unfilled, it gives the place back, and the intent stays open until a resume closes it as
/// interrupted.
#[derive(Debug)]
pub struct OutcomeSlot {
    shared: Arc<Shared>,
    intent: Arc<IntentSeq>,
    reserved: bool,
}

impl OutcomeSlot {
    /// Appends the outcome in the reserved place, without waiting for room. Its `refs.intent` is
    /// the intent's seq when it names none.
    pub fn fill(mut self, pending: Pending) -> Ticket {
        let session = self.shared.session;
        if !self.reserved {
            return Ticket::failed(&self.shared, SessionError::Closed { session });
        }
        if let Err(error) = check_pending(session, &pending) {
            return Ticket::failed(&self.shared, error);
        }
        self.reserved = false;
        let (reply, ticket) = Ticket::new(&self.shared);
        let (entry, blobs) = pending.into_entry();
        let request = Request::Append(Box::new(Append {
            entry,
            blobs,
            reply,
            intent: None,
            outcome_of: Some(self.intent.clone()),
        }));
        if let Err((request, closed)) = self.shared.queue.fill(request) {
            request.fail(self.shared.refusal(closed));
        }
        ticket
    }
}

impl Drop for OutcomeSlot {
    fn drop(&mut self) {
        if self.reserved {
            self.shared.queue.release();
        }
    }
}

/// What [`Writer::open`] recovered for its caller to resume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovered {
    /// The last seq durable once the log was opened, the entries `open` appended included.
    pub head: u64,
    /// The seq the context runs from.
    pub context_from: u64,
    /// The seqs of the `model.call` and `action.intent` left open, each now closed by an
    /// `interrupted` entry: "outcome unknown", never run again.
    pub interrupted: Vec<u64>,
    /// The approval requests still waiting for their answer, which a resume leaves open.
    pub approvals: Vec<Entry>,
    /// The questions still waiting for their answer.
    pub questions: Vec<Entry>,
    /// The commands of the 24 hours before the open, so that a retry acts once.
    pub commands: Vec<RecentCommand>,
    /// The engine's own id for the session, from which a vendor's engine resumes
    /// (docs/adr/0080-a-vendors-session-resumes-from-its-own-file.md).
    pub engine_session: Option<String>,
}

/// The one writer of a session's log; see the module's documentation.
#[derive(Debug)]
pub struct Writer {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    folder: PathBuf,
}

/// What the writer's handles and its thread share.
#[derive(Debug)]
pub(crate) struct Shared {
    pub(crate) queue: Queue,
    /// The last seq made durable.
    pub(crate) head: AtomicU64,
    pub(crate) session: SessionId,
}

impl Shared {
    /// The error of a request the queue refused.
    fn refusal(&self, closed: Closed) -> SessionError {
        match closed {
            Closed::ByOwner => SessionError::Closed {
                session: self.session,
            },
            Closed::Stopped(cause) => SessionError::Stopped {
                session: self.session,
                cause,
            },
        }
    }

    /// The error of a request whose answer was dropped unsent: the queue's stop, or its close,
    /// which a thread that panicked makes as it unwinds.
    fn unanswered(&self) -> SessionError {
        self.refusal(self.queue.wait_closed())
    }
}

/// The seq the writer gave an intent, which its outcome names: 0 until it has one.
#[derive(Debug, Default)]
pub(crate) struct IntentSeq(AtomicU64);

impl IntentSeq {
    pub(crate) fn set(&self, seq: u64) {
        self.0.store(seq, Ordering::Release);
    }

    pub(crate) fn get(&self) -> Option<u64> {
        Some(self.0.load(Ordering::Acquire)).filter(|&seq| seq != 0)
    }
}

/// Where the writer's thread answers one request.
pub(crate) type Reply<T> = SyncSender<Result<T, SessionError>>;

/// An entry for the writer's thread.
pub(crate) struct Append {
    /// The entry, its seq given by the writer.
    pub(crate) entry: Entry,
    pub(crate) blobs: Vec<NewBlob>,
    pub(crate) reply: Reply<Durable>,
    /// Set to the entry's seq when it is an intent whose outcome has a slot.
    pub(crate) intent: Option<Arc<IntentSeq>>,
    /// The intent this entry is the outcome of.
    pub(crate) outcome_of: Option<Arc<IntentSeq>>,
}

/// What the writer's thread is asked, in the queue's order.
pub(crate) enum Request {
    Append(Box<Append>),
    Close {
        at: UnixMillis,
        reply: Reply<Durable>,
    },
    Redact {
        state_root: PathBuf,
        seq: u64,
        edit: Edit,
        at: UnixMillis,
        reply: Reply<RedactionDone>,
    },
}

impl Request {
    /// The bytes of the blobs it carries, which the queue's byte bound counts.
    pub(crate) fn blob_bytes(&self) -> u64 {
        match self {
            Self::Append(append) => append
                .blobs
                .iter()
                .map(|blob| blob.bytes.len() as u64)
                .sum(),
            Self::Close { .. } | Self::Redact { .. } => 0,
        }
    }

    /// Answers the request with `error`; an asker that stopped waiting is not told.
    pub(crate) fn fail(self, error: SessionError) {
        match self {
            Self::Append(append) => {
                let _ = append.reply.send(Err(error));
            }
            Self::Close { reply, .. } => {
                let _ = reply.send(Err(error));
            }
            Self::Redact { reply, .. } => {
                let _ = reply.send(Err(error));
            }
        }
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Append(append) => write!(formatter, "Append({})", append.entry.kind()),
            Self::Close { .. } => formatter.write_str("Close"),
            Self::Redact { seq, .. } => write!(formatter, "Redact({seq})"),
        }
    }
}

impl Writer {
    /// Makes the session's folder and its log: segment 1, its header then `session.start` as seq
    /// 1, written durably, under the session's lock, which the writer holds until it is closed or
    /// dropped. Refused when the data root has no layout this Pluto can use (`platform-layout-…`),
    /// which also means a missing data root is never made here, or one older than this Pluto's
    /// (`session-layout-old`), and when the folder already holds a log (`session-log-exists`).
    pub fn create(
        data_root: &Path,
        start: SessionStart,
        at: UnixMillis,
        options: Options,
    ) -> Result<Self, SessionError> {
        // The data root is made by the holder of its lock, which writes its layout and raises it:
        // a session is never made in a root that has none, nor in one this Pluto cannot use, nor
        // in one still at an older layout, which may not know the sessions' folder.
        let layout = pluto_platform::layout::read(data_root)?;
        if layout.version < pluto_platform::layout::CURRENT.version {
            return Err(SessionError::LayoutOld {
                path: data_root.to_owned(),
                found: layout.version,
                current: pluto_platform::layout::CURRENT.version,
            });
        }
        let session = start.session;
        let folder = Folder::new(data_root, session);
        let root = folder.root().to_owned();
        pluto_platform::create_folder_durably(&root).map_err(SessionError::io(&root))?;
        let lock = Lock::acquire(&folder.lock(), options.lock_wait)?;
        for inner in [folder.log(), folder.blobs()] {
            pluto_platform::create_folder_durably(&inner).map_err(SessionError::io(&inner))?;
        }
        if !folder.segment_numbers()?.is_empty() {
            return Err(SessionError::Exists { path: root });
        }
        folder.remove_stale_temporaries()?;

        let mut tracker = Tracker::from_point(&ResumePoint {
            context_from: 1,
            ..ResumePoint::default()
        });
        let mut first = segment_header(session, 1, 1, None, tracker.point(at))?;
        let entry = Entry::new(1, at, Body::SessionStart(start));
        let line = entry.encode().map_err(|_| SessionError::TooLarge {
            kind: entry.kind().to_owned(),
        })?;
        tracker.apply(&entry);
        first.extend_from_slice(&line.bytes);
        let file = AppendFile::create(&folder.segment(1), &first)?;
        let log = Log::new(
            folder,
            lock,
            file,
            crate::log::Position {
                segment: 1,
                first_seq: 1,
                bytes: first.len() as u64,
                next_seq: 2,
            },
            tracker,
            vec![crate::log::SegmentStart {
                number: 1,
                first_seq: 1,
                previous: None,
            }],
            &options,
        );
        Self::spawn(log, 1)
    }

    /// Opens an existing log to write it, under the session's lock, repairing what an unclean
    /// stop left (docs/adr/0076-the-session-logs-format.md, "A torn tail"):
    /// - a log whose segments need a newer Pluto is refused (`log-version-newer`), one whose last
    ///   segment a newer Pluto wrote is shown but never continued (`session-log-read-only`);
    /// - the last segment is synced, then read; it is continued only if its writer closed it, its
    ///   version is this one, it has room and holds no damage; otherwise a new segment starts after
    ///   its last whole entry, its header naming where a torn segment ended. No byte of an old
    ///   segment changes;
    /// - damage from the resume point on that no `damage.acknowledged` covers refuses the open
    ///   (`log-entry-damaged`), unless [`Options::acknowledge`] covers it, whose ranges are then
    ///   appended; an entry of an unknown kind refuses it too (`session-entry-unknown`);
    /// - a converted or imported log is refused (`session-not-native`);
    /// - each `model.call` and `action.intent` left open gets an `interrupted` entry; approval
    ///   requests and questions stay open, and are returned with the recent commands.
    pub fn open(
        data_root: &Path,
        session: SessionId,
        at: UnixMillis,
        options: Options,
    ) -> Result<(Self, Recovered), SessionError> {
        let (log, recovered) = crate::repair::open(data_root, session, at, &options)?;
        let writer = Self::spawn(log, recovered.head)?;
        Ok((writer, recovered))
    }

    fn spawn(log: Log, head: u64) -> Result<Self, SessionError> {
        let folder = log.folder().root().to_owned();
        let shared = Arc::new(Shared {
            queue: Queue::default(),
            head: AtomicU64::new(head),
            session: log.folder().session(),
        });
        let thread = thread::Builder::new()
            .name("pluto-session".to_owned())
            .spawn({
                let shared = shared.clone();
                move || run(log, &shared)
            })
            .map_err(SessionError::io(&folder))?;
        Ok(Self {
            shared,
            thread: Some(thread),
            folder,
        })
    }

    /// The session.
    pub fn session(&self) -> SessionId {
        self.shared.session
    }

    /// The session's folder.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The last seq made durable: the head a follower may read up to.
    pub fn head(&self) -> u64 {
        self.shared.head.load(Ordering::Acquire)
    }

    /// Sends an entry to the writer, waiting while the queue is full; the writer gives it its seq.
    /// Refused at once: an entry of a kind this Pluto does not know (`session-kind-not-written`),
    /// and a blob that does not match its reference (`session-entry-invalid`). The writer refuses
    /// text or JSON held inline past 32 KiB (`session-entry-invalid`).
    pub fn append(&self, pending: Pending) -> Ticket {
        self.send(pending, None).0
    }

    /// Sends an intent (a `model.call`, an `action.intent`), waiting while the queue is full for
    /// room for it and for its outcome, whose place it reserves: the outcome's
    /// [`OutcomeSlot::fill`] never waits.
    pub fn append_intent(&self, pending: Pending) -> (Ticket, OutcomeSlot) {
        let intent = Arc::new(IntentSeq::default());
        // The place is reserved only if the queue took the intent: a refused intent's ticket
        // already holds the refusal, and its slot reserves nothing.
        let (ticket, reserved) = self.send(pending, Some(intent.clone()));
        let slot = OutcomeSlot {
            shared: self.shared.clone(),
            intent,
            reserved,
        };
        (ticket, slot)
    }

    /// Sends an entry, and says whether the queue took it, with its outcome's place reserved when
    /// `intent` is given.
    fn send(&self, pending: Pending, intent: Option<Arc<IntentSeq>>) -> (Ticket, bool) {
        let session = self.shared.session;
        if let Err(error) = check_pending(session, &pending) {
            return (Ticket::failed(&self.shared, error), false);
        }
        let reserve = intent.is_some();
        let (reply, ticket) = Ticket::new(&self.shared);
        let (entry, blobs) = pending.into_entry();
        let request = Request::Append(Box::new(Append {
            entry,
            blobs,
            reply,
            intent,
            outcome_of: None,
        }));
        match self.shared.queue.push(request, reserve) {
            Ok(()) => (ticket, true),
            Err((request, closed)) => {
                request.fail(self.shared.refusal(closed));
                (ticket, false)
            }
        }
    }

    /// Rewrites entry `seq` to remove a secret, the log's one rewrite, on the owner's command
    /// (docs/adr/0076-the-session-logs-format.md, "Redaction"); see [`crate::redact`]. The segment's
    /// backup goes under `state_root`.
    pub fn redact<F>(
        &self,
        state_root: &Path,
        seq: u64,
        edit: F,
        at: UnixMillis,
    ) -> Result<RedactionDone, SessionError>
    where
        F: FnOnce(&Entry) -> Redacted + Send + 'static,
    {
        let (reply, answer) = sync_channel(1);
        let request = Request::Redact {
            state_root: state_root.to_owned(),
            seq,
            edit: Box::new(edit),
            at,
            reply,
        };
        if let Err((request, closed)) = self.shared.queue.push(request, false) {
            request.fail(self.shared.refusal(closed));
        }
        answer
            .recv()
            .unwrap_or_else(|_| Err(self.shared.unanswered()))
    }

    /// Appends `segment.closed`, syncs it, and lets go of the lock, once every entry sent before
    /// is written. An outcome filled afterwards is refused (`session-writer-closed`).
    pub fn close(mut self, at: UnixMillis) -> Result<Durable, SessionError> {
        let (reply, ticket) = Ticket::new(&self.shared);
        if let Err((request, closed)) = self.shared.queue.push(Request::Close { at, reply }, false)
        {
            request.fail(self.shared.refusal(closed));
        }
        let closed = ticket.wait();
        self.stop_thread();
        closed
    }

    /// Lets the thread write what waits, then end, and waits for it: the lock goes with it.
    fn stop_thread(&mut self) {
        self.shared.queue.close();
        if let Some(thread) = self.thread.take() {
            // A thread that panicked stopped the queue as it unwound, which failed every ticket;
            // its payload, already printed by the panic hook, is not reported again here.
            let _ = thread.join();
        }
    }
}

impl Drop for Writer {
    /// Dropped without [`Writer::close`]: what was sent is still written, and the lock let go, but
    /// the segment is not closed, so the next open starts a new one.
    fn drop(&mut self) {
        self.stop_thread();
    }
}

/// Refuses an entry its writer must never write: one of a kind this Pluto does not know, whose
/// shape it cannot vouch for, and one whose blobs lie.
fn check_pending(session: SessionId, pending: &Pending) -> Result<(), SessionError> {
    if let Body::Unknown(unknown) = &pending.body {
        return Err(SessionError::KindNotWritten {
            session,
            kind: unknown.kind.clone(),
        });
    }
    check_blobs(session, &pending.blobs)
}

/// Refuses blobs whose bytes are not what their reference names: the writer would store them
/// under a name that lies.
pub(crate) fn check_blobs(session: SessionId, blobs: &[NewBlob]) -> Result<(), SessionError> {
    for blob in blobs {
        if blob.bytes.len() as u64 != blob.reference.bytes
            || Digest::of(&blob.bytes) != blob.reference.blob
        {
            return Err(SessionError::Invalid {
                session,
                reason: format!(
                    "the blob {} does not hold the bytes its reference names",
                    blob.reference.blob
                ),
            });
        }
    }
    Ok(())
}

/// What the writer's thread holds between taking requests and answering them. If the thread
/// panics, dropping it while unwinding stops the queue with [`SessionError::Panicked`] and fails
/// all of it, so that no ticket, `close` or redaction waits forever.
struct InFlight<'a> {
    shared: &'a Shared,
    batch: Batch,
    carry: Option<Request>,
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            let cause = Arc::new(SessionError::Panicked {
                session: self.shared.session,
            });
            let batch = std::mem::take(&mut self.batch);
            stop_with(self.shared, cause, batch, self.carry.take());
        }
    }
}

/// The writer's thread: takes requests in order until the queue is closed and empty, or a write
/// fails, or it panics.
fn run(mut log: Log, shared: &Shared) {
    let mut work = InFlight {
        shared,
        batch: Batch::default(),
        carry: None,
    };
    loop {
        let Some(request) = work.carry.take().or_else(|| shared.queue.pop_wait()) else {
            return;
        };
        log.hold_point();
        match request {
            Request::Append(first) => {
                let gathered = gather(&mut log, shared, &mut work.batch, first, &mut work.carry);
                let written = gathered.and_then(|()| log.flush(&mut work.batch));
                let batch = std::mem::take(&mut work.batch);
                match written {
                    Ok(()) => {
                        if let Some(last) = batch.last_seq() {
                            shared.head.store(last, Ordering::Release);
                        }
                        batch.answer();
                    }
                    Err(error) => return stop(shared, error, batch, work.carry.take()),
                }
            }
            Request::Close { at, reply } => match log.close(at) {
                Ok(durable) => {
                    shared.head.store(durable.seq, Ordering::Release);
                    let _ = reply.send(Ok(durable));
                    shared.queue.close();
                    while let Some(late) = shared.queue.try_pop() {
                        late.fail(SessionError::Closed {
                            session: shared.session,
                        });
                    }
                    return;
                }
                Err(error) => {
                    let cause = Arc::new(error);
                    let _ = reply.send(Err(stopped(shared, &cause)));
                    return stop_with(shared, cause, Batch::default(), None);
                }
            },
            Request::Redact {
                state_root,
                seq,
                edit,
                at,
                reply,
            } => match redact::redact(&mut log, &state_root, seq, edit, at) {
                Ok(done) => {
                    shared.head.store(done.entry.seq, Ordering::Release);
                    let _ = reply.send(Ok(done));
                }
                Err(redact::Failure::Refused(error)) => {
                    let _ = reply.send(Err(error));
                }
                Err(redact::Failure::Fatal(error)) => {
                    let cause = Arc::new(error);
                    let _ = reply.send(Err(stopped(shared, &cause)));
                    return stop_with(shared, cause, Batch::default(), None);
                }
            },
        }
    }
}

/// Fills `batch` from `first` and what else waits, up to a line's worth of bytes; a request that
/// must wait for the next batch goes to `carry`. An error is one that stops the writer; the entry
/// it stopped at goes to `carry` too, to be answered with the stop.
fn gather(
    log: &mut Log,
    shared: &Shared,
    batch: &mut Batch,
    first: Box<Append>,
    carry: &mut Option<Request>,
) -> Result<(), SessionError> {
    let mut next = first;
    loop {
        match log.admit(batch, next) {
            Admitted::Added | Admitted::Refused => {}
            Admitted::Later(later) => {
                *carry = Some(Request::Append(later));
                return Ok(());
            }
            Admitted::Failed(error, stopped_at) => {
                *carry = Some(Request::Append(stopped_at));
                return Err(error);
            }
        }
        if batch.bytes() >= BATCH_BYTES {
            return Ok(());
        }
        match shared.queue.try_pop() {
            Some(Request::Append(append)) => next = append,
            Some(other) => {
                *carry = Some(other);
                return Ok(());
            }
            None => return Ok(()),
        }
    }
}

fn stopped(shared: &Shared, cause: &Arc<SessionError>) -> SessionError {
    SessionError::Stopped {
        session: shared.session,
        cause: cause.clone(),
    }
}

/// Stops the writer at `error`: the batch's tickets, the request carried, every request waiting
/// and every one to come get the failure.
fn stop(shared: &Shared, error: SessionError, batch: Batch, carry: Option<Request>) {
    stop_with(shared, Arc::new(error), batch, carry);
}

fn stop_with(shared: &Shared, cause: Arc<SessionError>, batch: Batch, carry: Option<Request>) {
    batch.fail(|| stopped(shared, &cause));
    if let Some(request) = carry {
        request.fail(stopped(shared, &cause));
    }
    for request in shared.queue.stop(cause.clone()) {
        request.fail(stopped(shared, &cause));
    }
}
