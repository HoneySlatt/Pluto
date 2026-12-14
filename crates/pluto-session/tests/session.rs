//! A session's log on disk, end to end: written, closed, killed, torn, damaged, read, redacted
//! (docs/adr/0076-the-session-logs-format.md). Each test works in a folder of its own under
//! cargo's temporary folder for tests, never in a real data root.

#![expect(
    clippy::unwrap_used,
    reason = "a test's helpers stop it on a failed step; clippy.toml's allowance reaches only tests"
)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use pluto_base::id::{CommandId, SessionId};
use pluto_base::time::UnixMillis;
use pluto_log::content::{BLOB_THRESHOLD, Content, Digest, JsonContent};
use pluto_log::entry::{Body, Entry, UnknownBody};
use pluto_log::header::{Header, Previous};
use pluto_log::json::RawJson;
use pluto_log::kinds::{
    ActionIntent, ActionOutcome, ApprovalRequest, Block, Command, Engine, EngineSession, From,
    MessageUser, ModelBlock, ModelCall, Origin, Question, QuestionAsked, SessionStart, TurnStart,
    UserPart,
};
use pluto_log::line::crc_text;
use pluto_platform::durable::write_durably;
use pluto_session::faults::Faults;
use pluto_session::{
    DamageRange, Options, Pending, QUEUE_BOUND, ReadItem, Reader, Redacted, SessionError, Ticket,
    Writer, confirm_redaction, redaction_backups, session_folder,
};

/// A moment of the tests' made-up clock, in milliseconds after the first.
fn at(millis: i64) -> UnixMillis {
    UnixMillis(1_797_230_000_000 + millis)
}

const HOUR: i64 = 60 * 60 * 1000;

/// A new, empty folder under cargo's temporary folder for tests, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "pluto-session-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

/// A data root as the holder of its lock sets it up, its layout written: what a session needs.
fn data_root(name: &str) -> Scratch {
    let root = Scratch::new(name);
    let lock = pluto_platform::lock::Lock::acquire(
        &root.join(pluto_platform::layout::LOCK_NAME),
        Duration::from_secs(2),
    )
    .unwrap();
    pluto_platform::layout::open(&root).unwrap();
    drop(lock);
    root
}

impl std::ops::Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn session(n: u8) -> SessionId {
    SessionId::from_parts(1_797_230_000_000, [n; 10])
}

fn start(session: SessionId, origin: Origin) -> SessionStart {
    SessionStart {
        session,
        origin,
        parent: None,
        engine: Engine {
            name: "pluto-loop".into(),
            cli: None,
        },
        workspace: None,
        model: None,
        profile: None,
    }
}

/// Options that keep a test fast: a refused lock is reported after a tenth of a second.
fn options() -> Options {
    Options::default().with_lock_wait(Duration::from_millis(100))
}

fn with_faults(faults: &Faults) -> Options {
    options().with_faults(faults.clone())
}

fn create(root: &Path, session: SessionId) -> Writer {
    Writer::create(root, start(session, Origin::Native), at(0), options()).unwrap()
}

fn turn(millis: i64) -> Pending {
    Pending::new(
        Body::TurnStart(TurnStart { from: From::Person }),
        at(millis),
    )
}

fn message(millis: i64, text: &str) -> Pending {
    Pending::new(
        Body::MessageUser(MessageUser {
            parts: vec![UserPart::Text {
                text: Content::Inline(text.to_owned()),
            }],
        }),
        at(millis),
    )
}

fn model_call(millis: i64) -> Pending {
    Pending::new(
        Body::ModelCall(ModelCall {
            provider: "ollama".into(),
            model: "qwen3".into(),
            digests: None,
            context: [1, 1],
        }),
        at(millis),
    )
}

fn action_intent(millis: i64) -> Pending {
    Pending::new(
        Body::ActionIntent(ActionIntent {
            action: JsonContent::Inline(
                RawJson::from_json_text(r#"{"type":"command","argv":["ls"]}"#).unwrap(),
            ),
            class: "read".into(),
            provenance: "model".into(),
        }),
        at(millis),
    )
}

fn action_outcome(millis: i64) -> Pending {
    Pending::new(
        Body::ActionOutcome(ActionOutcome {
            status: "completed".into(),
            content: None,
            details: None,
            truncated: false,
        }),
        at(millis),
    )
}

fn approval_request(millis: i64) -> Pending {
    Pending::new(
        Body::ApprovalRequest(ApprovalRequest {
            request: "command".into(),
            action: None,
            detail: None,
        }),
        at(millis),
    )
}

fn question(millis: i64) -> Pending {
    Pending::new(
        Body::QuestionAsked(QuestionAsked {
            questions: vec![Question {
                id: "q1".into(),
                text: Content::Inline("Which branch?".into()),
                options: vec!["main".into()],
            }],
        }),
        at(millis),
    )
}

fn command(millis: i64, n: u8) -> Pending {
    Pending::new(
        Body::Command(Command {
            id: CommandId::from_parts(at(millis).0 as u64, [n; 10]),
            digest: Digest::of(&[n]),
        }),
        at(millis),
    )
}

fn segment_path(root: &Path, session: SessionId, number: u32) -> PathBuf {
    session_folder(root, session)
        .join("log")
        .join(format!("{number:08}.jsonl"))
}

/// Every segment's number, from the folder.
fn segment_numbers(root: &Path, session: SessionId) -> Vec<u32> {
    let mut numbers: Vec<u32> = fs::read_dir(session_folder(root, session).join("log"))
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".jsonl")?.parse().ok()
        })
        .collect();
    numbers.sort_unstable();
    numbers
}

/// Everything a reader yields from seq 1, with no writer.
fn read_all(root: &Path, session: SessionId) -> Vec<ReadItem> {
    let mut reader = Reader::open(root, session).unwrap();
    reader
        .read(1, None)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

fn entries(items: &[ReadItem]) -> Vec<&Entry> {
    items
        .iter()
        .filter_map(|item| match item {
            ReadItem::Entry { entry, .. } => Some(&**entry),
            ReadItem::Damaged(_) => None,
        })
        .collect()
}

fn seqs(items: &[ReadItem]) -> Vec<u64> {
    entries(items).iter().map(|entry| entry.seq).collect()
}

/// Asserts that `items` are whole entries from 1 to their last, without a gap or damage.
fn assert_gapless(items: &[ReadItem]) -> u64 {
    assert!(
        items
            .iter()
            .all(|item| matches!(item, ReadItem::Entry { .. })),
        "no damage: {:?}",
        items
            .iter()
            .filter(|item| matches!(item, ReadItem::Damaged(_)))
            .collect::<Vec<_>>()
    );
    let seqs = seqs(items);
    let last = seqs.len() as u64;
    assert_eq!(seqs, (1..=last).collect::<Vec<_>>());
    last
}

/// The start of each line of `bytes`, its header's included.
fn line_starts(bytes: &[u8]) -> Vec<usize> {
    let mut starts = vec![0];
    starts.extend(
        bytes
            .iter()
            .enumerate()
            .filter(|&(index, &byte)| byte == b'\n' && index + 1 < bytes.len())
            .map(|(index, _)| index + 1),
    );
    starts
}

// 1.
#[test]
fn create_append_close_reopen_continues_the_same_segment_with_gapless_seqs() {
    let root = data_root("continue");
    let session = session(1);
    let writer = create(&root, session);
    let tickets: Vec<_> = (1..=5).map(|n| writer.append(turn(n))).collect();
    let durable: Vec<u64> = tickets
        .into_iter()
        .map(|ticket| ticket.wait().unwrap().seq)
        .collect();
    assert_eq!(durable, [2, 3, 4, 5, 6]);
    assert_eq!(writer.head(), 6);
    assert_eq!(writer.close(at(10)).unwrap().seq, 7);

    let (writer, recovered) = Writer::open(&root, session, at(20), options()).unwrap();
    assert_eq!(recovered.head, 7);
    assert!(recovered.interrupted.is_empty());
    assert_eq!(writer.append(turn(21)).wait().unwrap().seq, 8);
    writer.close(at(22)).unwrap();

    assert_eq!(
        segment_numbers(&root, session),
        [1],
        "a cleanly closed segment is continued"
    );
    let items = read_all(&root, session);
    assert_eq!(assert_gapless(&items), 9);
    assert!(matches!(entries(&items)[0].body, Body::SessionStart(_)));

    let mut reader = Reader::open(&root, session).unwrap();
    let head: Vec<u64> = reader
        .read(2, Some(4))
        .unwrap()
        .map(|item| match item.unwrap() {
            ReadItem::Entry { entry, .. } => entry.seq,
            ReadItem::Damaged(range) => panic!("damage {range:?}"),
        })
        .collect();
    assert_eq!(head, [2, 3, 4], "never past the head it is given");
}

/// Run by [`a_writer_killed_mid_append_loses_no_acknowledged_entry`] in a child process: appends
/// in a loop, printing each seq once it is durable, until it is killed.
#[test]
#[ignore = "a child process of another test"]
fn child_appends_until_killed() {
    let (Some(root), Some(session)) = (
        std::env::var_os("PLUTO_SESSION_TEST_ROOT"),
        std::env::var("PLUTO_SESSION_TEST_SESSION").ok(),
    ) else {
        return;
    };
    let session = SessionId::parse(&session).unwrap();
    let writer = Writer::create(
        Path::new(&root),
        start(session, Origin::Native),
        at(0),
        Options::default(),
    )
    .unwrap();
    let text = "k".repeat(2_000);
    let mut stdout = std::io::stdout();
    // Far more than the parent waits for, and bounded, so that a child left alone ends.
    for round in 0..1_000 {
        let tickets: Vec<_> = (0..20)
            .map(|n| writer.append(message(round * 20 + n, &text)))
            .collect();
        for ticket in tickets {
            writeln!(stdout, "acked {}", ticket.wait().unwrap().seq).unwrap();
            stdout.flush().unwrap();
        }
    }
}

// 2.
#[test]
fn a_writer_killed_mid_append_loses_no_acknowledged_entry() {
    let root = data_root("killed");
    let session = session(2);
    let mut child = Process::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "child_appends_until_killed",
            "--ignored",
            "--nocapture",
            "--quiet",
        ])
        .env("PLUTO_SESSION_TEST_ROOT", &*root)
        .env("PLUTO_SESSION_TEST_SESSION", session.to_string())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut acknowledged = Vec::new();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    while acknowledged.len() < 400 {
        let Some(line) = lines.next() else { break };
        if let Some(seq) = line.unwrap().strip_prefix("acked ") {
            acknowledged.push(seq.parse::<u64>().unwrap());
        }
    }
    // SIGKILL on Unix: the child stops wherever it is, a write possibly cut short.
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(acknowledged.len(), 400, "the child appended");

    let as_killed = fs::read(segment_path(&root, session, 1)).unwrap();
    let (writer, recovered) = Writer::open(&root, session, at(1_000_000), options()).unwrap();
    assert_eq!(
        fs::read(segment_path(&root, session, 1)).unwrap(),
        as_killed,
        "the old segment stays as the kill left it"
    );
    assert_eq!(
        segment_numbers(&root, session),
        [1, 2],
        "an unclean stop starts a new segment"
    );
    assert!(recovered.head >= *acknowledged.last().unwrap());
    assert_eq!(
        writer.append(turn(1_000_001)).wait().unwrap().seq,
        recovered.head + 1
    );
    writer.close(at(1_000_002)).unwrap();

    let items = read_all(&root, session);
    assert_gapless(&items);
    let read = seqs(&items);
    for seq in &acknowledged {
        assert!(read.contains(seq), "acknowledged entry {seq} is there");
    }
}

// 3.
#[test]
fn a_segment_cut_inside_its_last_line_is_sealed_and_a_new_one_starts_at_the_torn_seq() {
    let root = data_root("torn");
    let session = session(3);
    let writer = create(&root, session);
    for n in 1..=5 {
        writer.append(turn(n)).wait().unwrap();
    }
    drop(writer);
    let path = segment_path(&root, session, 1);
    let whole = fs::read(&path).unwrap();
    let last_line = *line_starts(&whole).last().unwrap();
    let cut = last_line + (whole.len() - last_line) / 2;
    write_durably(&path, &whole[..cut]).unwrap();

    let (writer, recovered) = Writer::open(&root, session, at(100), options()).unwrap();
    assert_eq!(recovered.head, 5, "entry 6 was torn: its seq is free again");
    assert_eq!(fs::read(&path).unwrap(), &whole[..cut], "sealed unchanged");
    let header = Reader::open(&root, session).unwrap().segments()[1]
        .header
        .clone()
        .unwrap();
    assert_eq!(header.first_seq, 6);
    assert_eq!(
        header.previous,
        Some(Previous {
            segment: 1,
            valid_bytes: last_line as u64
        })
    );
    assert_eq!(writer.append(turn(101)).wait().unwrap().seq, 6);
    writer.close(at(102)).unwrap();
    assert_eq!(assert_gapless(&read_all(&root, session)), 7);
}

// 4.
#[test]
fn a_line_damaged_in_the_middle_refuses_the_open_until_its_range_is_acknowledged() {
    let root = data_root("damaged");
    let session = session(4);
    let writer = create(&root, session);
    for n in 1..=9 {
        writer.append(turn(n)).wait().unwrap();
    }
    writer.close(at(10)).unwrap();
    let path = segment_path(&root, session, 1);
    let mut bytes = fs::read(&path).unwrap();
    // Line 0 is the header, line 5 entry 5: one letter of its kind changes.
    let fifth = line_starts(&bytes)[5];
    let kind = fifth
        + bytes[fifth..]
            .windows(4)
            .position(|window| window == b"turn")
            .unwrap();
    bytes[kind] ^= 0x01;
    write_durably(&path, &bytes).unwrap();

    let error = Writer::open(&root, session, at(20), options()).unwrap_err();
    assert_eq!(error.code().name(), "log-entry-damaged");
    let SessionError::Damaged { ranges, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!(ranges, &[DamageRange { from: 5, to: 5 }]);
    assert!(
        error.to_string().contains("damaged at entries 5 to 5:"),
        "{error}"
    );

    let items = read_all(&root, session);
    assert_eq!(items[4], ReadItem::Damaged(DamageRange { from: 5, to: 5 }));
    assert_eq!(seqs(&items), [1, 2, 3, 4, 6, 7, 8, 9, 10, 11]);

    let acknowledging = options().with_acknowledged(vec![DamageRange { from: 5, to: 5 }]);
    let (writer, recovered) = Writer::open(&root, session, at(30), acknowledging).unwrap();
    assert_eq!(recovered.head, 12);
    writer.close(at(31)).unwrap();
    let items = read_all(&root, session);
    assert!(entries(&items).iter().any(|entry| entry.seq == 12
        && matches!(&entry.body, Body::DamageAcknowledged(range) if (range.from, range.to) == (5, 5))));
    // Acknowledged in the log, the damage no longer refuses the open.
    let (writer, _) = Writer::open(&root, session, at(40), options()).unwrap();
    writer.close(at(41)).unwrap();
}

// 5.
#[test]
fn a_second_writer_is_refused_while_the_first_holds_the_lock() {
    let root = data_root("second");
    let session = session(5);
    let first = create(&root, session);
    let error = Writer::open(&root, session, at(1), options()).unwrap_err();
    assert_eq!(error.code().name(), "platform-lock-held");
    let error =
        Writer::create(&root, start(session, Origin::Native), at(1), options()).unwrap_err();
    assert_eq!(error.code().name(), "platform-lock-held");
    first.close(at(2)).unwrap();
    let (second, _) = Writer::open(&root, session, at(3), options()).unwrap();
    second.close(at(4)).unwrap();
}

/// A segment 1 whose header has `version` and `readable_by`, then the given lines.
fn write_segment(root: &Path, session: SessionId, version: u32, readable_by: u32, lines: &[Entry]) {
    fs::create_dir_all(session_folder(root, session).join("log")).unwrap();
    let mut header = Header::new(session, 1, 1);
    header.version = version;
    header.readable_by = readable_by;
    let mut bytes = header.encode().unwrap();
    for entry in lines {
        bytes.extend(entry.encode().unwrap().bytes);
    }
    write_durably(&segment_path(root, session, 1), &bytes).unwrap();
}

// 6.
#[test]
fn a_newer_envelope_is_refused_and_a_newer_version_is_read_but_never_continued() {
    let root = data_root("newer");
    let newer = session(6);
    let begin = Entry::new(1, at(0), Body::SessionStart(start(newer, Origin::Native)));
    write_segment(&root, newer, 2, 2, &[begin]);
    let error = Writer::open(&root, newer, at(1), options()).unwrap_err();
    assert_eq!(error.code().name(), "log-version-newer");
    assert!(error.to_string().contains("update Pluto"), "{error}");
    assert_eq!(
        Reader::open(&root, newer).unwrap_err().code().name(),
        "log-version-newer"
    );

    let later = session(7);
    let unknown = |seq, critical| {
        Entry::new(
            seq,
            at(seq as i64),
            Body::Unknown(UnknownBody {
                kind: "future.thing".into(),
                critical,
                json: r#"{"x":1}"#.into(),
            }),
        )
    };
    let begin = Entry::new(1, at(0), Body::SessionStart(start(later, Origin::Native)));
    write_segment(
        &root,
        later,
        2,
        1,
        &[begin, unknown(2, true), unknown(3, false)],
    );
    let items = read_all(&root, later);
    assert_eq!(seqs(&items), [1, 2, 3]);
    let shown = entries(&items);
    assert!(
        matches!(&shown[1].body, Body::Unknown(body) if body.kind == "future.thing" && body.critical)
    );
    assert!(matches!(&shown[2].body, Body::Unknown(body) if !body.critical));
    let error = Writer::open(&root, later, at(4), options()).unwrap_err();
    assert_eq!(error.code().name(), "session-log-read-only");
    assert_eq!(
        segment_numbers(&root, later),
        [1],
        "nothing was appended to it"
    );
}

// 7.
#[test]
fn open_closes_each_intent_and_call_left_open_once_and_keeps_requests_open() {
    let root = data_root("intents");
    let session = session(8);
    let writer = create(&root, session);
    assert_eq!(writer.append(model_call(1)).wait().unwrap().seq, 2);
    let (intent, slot) = writer.append_intent(action_intent(2));
    assert_eq!(intent.wait().unwrap().seq, 3);
    drop(slot); // its effect's outcome never came
    assert_eq!(writer.append(approval_request(3)).wait().unwrap().seq, 4);
    assert_eq!(writer.append(question(4)).wait().unwrap().seq, 5);
    let (closed_intent, closed_slot) = writer.append_intent(action_intent(5));
    assert_eq!(closed_intent.wait().unwrap().seq, 6);
    assert_eq!(closed_slot.fill(action_outcome(6)).wait().unwrap().seq, 7);
    writer.close(at(7)).unwrap();

    let (writer, recovered) = Writer::open(&root, session, at(10), options()).unwrap();
    assert_eq!(recovered.interrupted, [2, 3]);
    let request_seqs =
        |entries: &[Entry]| entries.iter().map(|entry| entry.seq).collect::<Vec<_>>();
    assert_eq!(request_seqs(&recovered.approvals), [4]);
    assert_eq!(request_seqs(&recovered.questions), [5]);
    assert_eq!(recovered.head, 10);
    writer.close(at(11)).unwrap();

    let (writer, again) = Writer::open(&root, session, at(20), options()).unwrap();
    assert!(again.interrupted.is_empty(), "closed once, never again");
    assert_eq!(request_seqs(&again.approvals), [4]);
    writer.close(at(21)).unwrap();

    let items = read_all(&root, session);
    assert_gapless(&items);
    let shown = entries(&items);
    let interrupted: Vec<(u64, Option<u64>)> = shown
        .iter()
        .filter(|entry| matches!(entry.body, Body::Interrupted(_)))
        .map(|entry| (entry.seq, entry.refs.get("intent").copied()))
        .collect();
    assert_eq!(interrupted, [(9, Some(2)), (10, Some(3))]);
    assert_eq!(
        shown[6].refs.get("intent"),
        Some(&6),
        "the outcome names its intent"
    );
}

// 8.
#[test]
fn a_dropped_ticket_keeps_its_entry_and_an_outcome_never_waits_for_a_full_queue() {
    let root = data_root("queue");
    let session = session(9);
    let faults = Faults::new();
    let writer = Writer::create(
        &root,
        start(session, Origin::Native),
        at(0),
        with_faults(&faults),
    )
    .unwrap();
    drop(writer.append(turn(1)));
    // Written in order: once the next is durable, the dropped one is too.
    assert_eq!(writer.append(turn(2)).wait().unwrap().seq, 3);

    faults.hold();
    let mut tickets = vec![writer.append(turn(3))];
    assert!(faults.wait_until_holding(Duration::from_secs(10)));
    // The held writer took one request; the queue is empty. Fill it: every place but two, then
    // an intent, which takes one and reserves its outcome's.
    for n in 0..QUEUE_BOUND - 2 {
        tickets.push(writer.append(turn(4 + n as i64)));
    }
    let (intent, slot) = writer.append_intent(action_intent(5_000));
    thread::scope(|scope| {
        let waiting = scope.spawn(|| writer.append(turn(6_000)).wait());
        thread::sleep(Duration::from_millis(300));
        assert!(
            !waiting.is_finished(),
            "with the queue full, a producer waits"
        );
        let started = Instant::now();
        let outcome = slot.fill(action_outcome(5_001));
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "filling an outcome never waits"
        );
        faults.release();
        let intent = intent.wait().unwrap();
        assert_eq!(outcome.wait().unwrap().seq, intent.seq + 1);
        assert!(waiting.join().unwrap().is_ok());
    });
    for ticket in tickets {
        ticket.wait().unwrap();
    }
    writer.close(at(7_000)).unwrap();

    let items = read_all(&root, session);
    assert_eq!(
        assert_gapless(&items) as usize,
        3 + 1 + (QUEUE_BOUND - 2) + 2 + 1 + 1
    );
    assert!(matches!(entries(&items)[1].body, Body::TurnStart(_)));
}

// 9.
#[test]
fn a_failed_sync_fails_its_ticket_and_every_later_one_and_reopening_repairs() {
    let root = data_root("sync");
    let session = session(10);
    let faults = Faults::new();
    let writer = Writer::create(
        &root,
        start(session, Origin::Native),
        at(0),
        with_faults(&faults),
    )
    .unwrap();
    writer.append(turn(1)).wait().unwrap();
    writer.append(turn(2)).wait().unwrap();

    faults.fail_next_sync();
    let error = writer.append(turn(3)).wait().unwrap_err();
    assert_eq!(error.code().name(), "session-writer-stopped");
    let SessionError::Stopped { cause, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!(cause.code().name(), "platform-append-failed");
    assert!(error.to_string().contains("sync"), "{error}");
    let path = segment_path(&root, session, 1);
    let after_failure = fs::read(&path).unwrap();

    let later = writer.append(turn(4)).wait().unwrap_err();
    assert_eq!(later.code().name(), "session-writer-stopped");
    let (intent, slot) = writer.append_intent(action_intent(5));
    assert_eq!(
        intent.wait().unwrap_err().code().name(),
        "session-writer-stopped"
    );
    assert!(slot.fill(action_outcome(6)).wait().is_err());
    assert!(writer.close(at(7)).is_err());
    assert_eq!(
        fs::read(&path).unwrap(),
        after_failure,
        "nothing more is written"
    );

    let (writer, recovered) = Writer::open(&root, session, at(10), options()).unwrap();
    assert_eq!(segment_numbers(&root, session), [1, 2]);
    assert_eq!(
        writer.append(turn(11)).wait().unwrap().seq,
        recovered.head + 1
    );
    writer.close(at(12)).unwrap();
    assert_gapless(&read_all(&root, session));
}

// 10.
#[test]
fn segments_roll_and_each_header_carries_the_open_seqs_and_the_last_days_commands() {
    let root = data_root("roll");
    let session = session(11);
    let rolling = options().with_roll_bytes(4 * 1024);
    let writer = Writer::create(&root, start(session, Origin::Native), at(0), rolling).unwrap();
    assert_eq!(writer.append(command(0, 1)).wait().unwrap().seq, 2);
    assert_eq!(writer.append(command(2 * HOUR, 2)).wait().unwrap().seq, 3);
    assert_eq!(writer.append(model_call(2 * HOUR)).wait().unwrap().seq, 4);
    assert_eq!(
        writer
            .append(approval_request(2 * HOUR))
            .wait()
            .unwrap()
            .seq,
        5
    );
    let (intent, slot) = writer.append_intent(action_intent(2 * HOUR));
    assert_eq!(intent.wait().unwrap().seq, 6);
    slot.fill(action_outcome(2 * HOUR)).wait().unwrap();
    let tickets: Vec<_> = (0..300)
        .map(|n| writer.append(turn(25 * HOUR + n)))
        .collect();
    for ticket in tickets {
        ticket.wait().unwrap();
    }
    writer.close(at(26 * HOUR)).unwrap();

    let reader = Reader::open(&root, session).unwrap();
    let segments = reader.segments();
    assert!(segments.len() >= 4, "{} segments", segments.len());
    for segment in &segments[1..] {
        let resume = &segment.header.as_ref().unwrap().resume;
        assert_eq!(resume.context_from, 1);
        assert_eq!(resume.open, [4, 5], "segment {}", segment.number);
        let commands: Vec<u64> = resume.commands.iter().map(|command| command.seq).collect();
        assert_eq!(
            commands,
            [3],
            "segment {}: the command of 25 hours before is no longer listed",
            segment.number
        );
    }
    for number in segment_numbers(&root, session) {
        let size = fs::metadata(segment_path(&root, session, number))
            .unwrap()
            .len();
        assert!(size <= 4 * 1024, "segment {number} holds {size} bytes");
    }
    assert_eq!(assert_gapless(&read_all(&root, session)), 308);
}

#[test]
fn the_engines_own_session_id_rides_in_each_header_and_comes_back_at_a_resume() {
    let root = data_root("engine-session");
    let session = session(17);
    let rolling = options().with_roll_bytes(4 * 1024);
    let writer = Writer::create(&root, start(session, Origin::Native), at(0), rolling).unwrap();
    let engine = Body::EngineSession(EngineSession {
        id: "thread-1".into(),
    });
    writer.append(Pending::new(engine, at(1))).wait().unwrap();
    let tickets: Vec<_> = (0..200).map(|n| writer.append(turn(2 + n))).collect();
    for ticket in tickets {
        ticket.wait().unwrap();
    }
    writer.close(at(300)).unwrap();

    let reader = Reader::open(&root, session).unwrap();
    let segments = reader.segments();
    assert!(segments.len() >= 2, "{} segments", segments.len());
    for segment in &segments[1..] {
        assert_eq!(
            segment
                .header
                .as_ref()
                .unwrap()
                .resume
                .engine_session
                .as_deref(),
            Some("thread-1"),
            "segment {}",
            segment.number
        );
    }
    let (writer, recovered) = Writer::open(&root, session, at(400), options()).unwrap();
    assert_eq!(recovered.engine_session.as_deref(), Some("thread-1"));
    writer.close(at(401)).unwrap();
}

// 11.
#[test]
fn an_empty_log_opens_and_reads() {
    let root = data_root("empty");
    let session = session(12);
    drop(create(&root, session));
    let segment = fs::read(segment_path(&root, session, 1)).unwrap();
    assert_eq!(
        line_starts(&segment).len(),
        2,
        "its header and session.start"
    );
    let items = read_all(&root, session);
    assert_eq!(seqs(&items), [1]);

    let (writer, recovered) = Writer::open(&root, session, at(1), options()).unwrap();
    assert_eq!(recovered.head, 1);
    assert!(recovered.interrupted.is_empty() && recovered.approvals.is_empty());
    assert!(recovered.commands.is_empty());
    drop(writer);
    assert_eq!(seqs(&read_all(&root, session)), [1]);
}

// 12. Run in release for the figures: cargo test --release -p pluto-session huge -- --nocapture
#[test]
fn a_huge_log_reopens_and_reads_from_a_late_seq() {
    const ENTRIES: u64 = 100_000;
    let root = data_root("huge");
    let session = session(13);
    let writer = create(&root, session);
    // About 300 bytes a line.
    let text = "h".repeat(160);
    let mut appended = 1;
    while appended < ENTRIES {
        let count = (ENTRIES - appended).min(1_000);
        let tickets: Vec<_> = (0..count)
            .map(|n| writer.append(message((appended + n) as i64, &text)))
            .collect();
        for ticket in tickets {
            ticket.wait().unwrap();
        }
        appended += count;
    }
    assert_eq!(writer.head(), ENTRIES);
    writer.close(at(ENTRIES as i64 + 1)).unwrap();
    let line = fs::read(segment_path(&root, session, 2)).unwrap();
    let per_line = line.len() / line_starts(&line).len();
    assert!((250..350).contains(&per_line), "{per_line} bytes a line");

    let started = Instant::now();
    let (writer, recovered) =
        Writer::open(&root, session, at(ENTRIES as i64 + 2), options()).unwrap();
    let reopening = started.elapsed();
    assert_eq!(recovered.head, ENTRIES + 1);
    drop(writer);

    let started = Instant::now();
    let mut reader = Reader::open(&root, session).unwrap();
    let read: Vec<u64> = reader
        .read(99_000, None)
        .unwrap()
        .map(|item| match item.unwrap() {
            ReadItem::Entry { entry, .. } => entry.seq,
            ReadItem::Damaged(range) => panic!("damage {range:?}"),
        })
        .collect();
    let reading = started.elapsed();
    assert_eq!(read, (99_000..=ENTRIES + 1).collect::<Vec<_>>());

    println!(
        "huge log of {ENTRIES} entries, {} segments: reopening took {reopening:?}, reading from seq 99,000 took {reading:?}",
        segment_numbers(&root, session).len()
    );
    assert!(reopening < Duration::from_secs(30), "{reopening:?}");
    assert!(reading < Duration::from_secs(30), "{reading:?}");
}

// 13.
#[test]
fn a_blob_is_written_before_its_entry_and_verified_when_read() {
    let root = data_root("blobs");
    let session = session(14);
    let faults = Faults::new();
    let writer = Writer::create(
        &root,
        start(session, Origin::Native),
        at(0),
        with_faults(&faults),
    )
    .unwrap();
    let long = "y".repeat(BLOB_THRESHOLD + 100);
    let mut blobs = Vec::new();
    let text = Content::text(long.clone(), &mut blobs);
    let Content::Blob(reference) = text.clone() else {
        panic!("long text is a blob");
    };
    let block = || {
        Pending::new(
            Body::ModelBlock(ModelBlock {
                index: 0,
                block: Block::Text { text: text.clone() },
                partial: false,
            }),
            at(1),
        )
        .with_blobs(blobs.clone())
    };

    // The batch's write fails: its blob was stored first, its entry never written.
    faults.fail_next_write();
    assert!(writer.append(block()).wait().is_err());
    let blob_path = session_folder(&root, session)
        .join("blobs")
        .join(reference.blob.file_name());
    assert_eq!(fs::read(&blob_path).unwrap(), long.as_bytes());
    drop(writer);
    assert_eq!(seqs(&read_all(&root, session)), [1]);

    let (writer, _) = Writer::open(&root, session, at(2), options()).unwrap();
    assert_eq!(writer.append(block()).wait().unwrap().seq, 2);
    let mut wrong = blobs.clone();
    wrong[0].bytes[0] = b'z';
    let refused = writer.append(block().with_blobs(wrong)).wait().unwrap_err();
    assert_eq!(refused.code().name(), "session-entry-invalid");
    writer.close(at(3)).unwrap();

    let reader = Reader::open(&root, session).unwrap();
    assert_eq!(reader.read_blob(&reference).unwrap(), long.as_bytes());
    let items = read_all(&root, session);
    assert!(matches!(
        &entries(&items)[1].body,
        Body::ModelBlock(ModelBlock { block: Block::Text { text: Content::Blob(named) }, .. })
            if *named == reference
    ));

    let mut changed = long.clone().into_bytes();
    changed[10] = b'x';
    write_durably(&blob_path, &changed).unwrap();
    let error = reader.read_blob(&reference).unwrap_err();
    assert_eq!(error.code().name(), "session-blob-damaged");
    write_durably(&blob_path, &changed[..100]).unwrap();
    assert_eq!(
        reader.read_blob(&reference).unwrap_err().code().name(),
        "session-blob-damaged"
    );
}

// 14.
#[test]
fn a_redaction_backs_up_its_segment_rewrites_one_line_and_records_both_checksums() {
    let root = data_root("redaction");
    let state = Scratch::new("redaction-state");
    let session = session(15);
    let writer = create(&root, session);
    assert_eq!(
        writer
            .append(message(1, "the key is sk-secret-123"))
            .wait()
            .unwrap()
            .seq,
        2
    );
    writer.append(turn(2)).wait().unwrap();
    let path = segment_path(&root, session, 1);
    let before = fs::read(&path).unwrap();

    let redacted_at = at(3);
    let done = writer
        .redact(
            &state,
            2,
            |entry| {
                let Body::MessageUser(message) = &entry.body else {
                    panic!("a message");
                };
                let mut message = message.clone();
                message.parts = vec![UserPart::Text {
                    text: Content::Inline("the key is [redacted]".into()),
                }];
                Redacted {
                    body: Body::MessageUser(message),
                    blobs: Vec::new(),
                }
            },
            redacted_at,
        )
        .unwrap();
    assert_eq!((done.seq, done.segment), (2, 1));
    assert_ne!(done.old_crc, done.new_crc);
    assert_eq!(
        done.backup.path(),
        state
            .join("redactions")
            .join(session.to_string())
            .join(format!("00000001-{}.jsonl", redacted_at.0))
    );
    let backup = fs::read(done.backup.path()).unwrap();
    assert_eq!(backup, before, "the backup is the segment as it was");
    assert!(String::from_utf8_lossy(&backup).contains("sk-secret-123"));

    let after = fs::read(&path).unwrap();
    let lines = |bytes: &[u8]| -> Vec<Vec<u8>> {
        bytes
            .split_inclusive(|&byte| byte == b'\n')
            .map(<[u8]>::to_vec)
            .collect()
    };
    let (old, new) = (lines(&before), lines(&after));
    assert_eq!(old.len(), new.len());
    let differing: Vec<usize> = (0..old.len()).filter(|&i| old[i] != new[i]).collect();
    assert_eq!(differing, [2], "only entry 2's line changed");
    assert!(!String::from_utf8_lossy(&after).contains("sk-secret"));

    let same_kind = writer.redact(
        &state,
        3,
        |_| Redacted {
            body: Body::TurnStart(TurnStart { from: From::Agent }),
            blobs: Vec::new(),
        },
        at(4),
    );
    assert!(same_kind.is_ok(), "a body of the same kind may change");
    let error = writer
        .redact(
            &state,
            3,
            move |_| Redacted {
                body: Body::SessionStart(start(session, Origin::Native)),
                blobs: Vec::new(),
            },
            at(5),
        )
        .unwrap_err();
    assert_eq!(
        error.code().name(),
        "session-redaction-invalid",
        "an edit that changes the kind is Pluto's defect"
    );
    let error = writer
        .redact(&state, 999, |_| unreachable!(), at(6))
        .unwrap_err();
    assert_eq!(error.code().name(), "session-entry-not-found");
    writer.close(at(7)).unwrap();

    let items = read_all(&root, session);
    assert_gapless(&items);
    let record = entries(&items)
        .into_iter()
        .find_map(|entry| match &entry.body {
            Body::Redaction(redaction) if redaction.seq == 2 => Some(redaction.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(record.old_crc, crc_text(done.old_crc));
    assert_eq!(record.new_crc, crc_text(done.new_crc));
    let rewritten = items
        .iter()
        .find_map(|item| match item {
            ReadItem::Entry { entry, crc } if entry.seq == 2 => Some(*crc),
            _ => None,
        })
        .unwrap();
    assert_eq!(rewritten, done.new_crc);

    let backups = redaction_backups(&state, session).unwrap();
    assert_eq!(backups.len(), 2, "one backup for each redaction done");
    assert!(backups.contains(&done.backup));
    let path = done.backup.path().to_owned();
    confirm_redaction(done.backup).unwrap();
    assert!(!path.exists(), "confirming removes the backup");
    assert_eq!(redaction_backups(&state, session).unwrap().len(), 1);
}

// 15.
#[test]
#[cfg_attr(
    not(unix),
    ignore = "Unix only: on Windows a file held open is neither renamed over nor removed as on Unix"
)]
fn a_reader_holding_a_segment_keeps_reading_it_after_it_is_replaced_and_removed() {
    let root = data_root("held");
    let session = session(16);
    let writer = create(&root, session);
    for n in 1..=3 {
        writer.append(turn(n)).wait().unwrap();
    }
    writer.close(at(4)).unwrap();
    let reader = Reader::open(&root, session).unwrap();
    let held = reader.open_segment(1).unwrap();
    assert_eq!(held.number(), 1);

    let path = segment_path(&root, session, 1);
    write_durably(&path, b"replaced\n").unwrap();
    fs::remove_file(&path).unwrap();
    assert!(!path.exists());

    let items = held.read().unwrap();
    assert_eq!(seqs(&items), [1, 2, 3, 4, 5]);
}

// 16.
#[test]
fn open_refuses_a_converted_log() {
    let root = data_root("converted");
    let session = session(17);
    let origin = Origin::Converted {
        recording: Digest::of(b"recording"),
        name: "claude/turn".into(),
    };
    let writer = Writer::create(&root, start(session, origin), at(0), options()).unwrap();
    writer.append(turn(1)).wait().unwrap();
    writer.close(at(2)).unwrap();
    let error = Writer::open(&root, session, at(3), options()).unwrap_err();
    assert_eq!(error.code().name(), "session-not-native");
    assert!(error.to_string().contains("converted"), "{error}");
    assert_eq!(
        seqs(&read_all(&root, session)),
        [1, 2, 3],
        "it is still shown"
    );
}

#[test]
fn opening_a_session_that_does_not_exist_is_refused() {
    let root = data_root("missing");
    let error = Writer::open(&root, session(18), at(0), options()).unwrap_err();
    assert_eq!(error.code().name(), "session-log-missing");
    assert_eq!(
        Reader::open(&root, session(18)).unwrap_err().code().name(),
        "session-log-missing"
    );
    let writer = create(&root, session(18));
    drop(writer);
    let error =
        Writer::create(&root, start(session(18), Origin::Native), at(1), options()).unwrap_err();
    assert_eq!(error.code().name(), "session-log-exists");
}

// The correction round's findings (m21-session-2), one test each.

/// What a ticket answers, waited for at most 10 s on a thread of its own, so that a writer that
/// never answers fails the test instead of hanging it.
fn answer_within(ticket: Ticket) -> Result<u64, String> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(
            ticket
                .wait()
                .map(|durable| durable.seq)
                .map_err(|error| error.code().name().to_owned()),
        );
    });
    receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("the ticket was answered")
}

/// A message whose text is a blob of `long` bytes, and the blob.
fn blob_message(millis: i64, text: String) -> (Pending, pluto_log::content::BlobRef) {
    let mut blobs = Vec::new();
    let content = Content::text(text, &mut blobs);
    let Content::Blob(reference) = content.clone() else {
        panic!("long text is a blob");
    };
    let pending = Pending::new(
        Body::MessageUser(MessageUser {
            parts: vec![UserPart::Text { text: content }],
        }),
        at(millis),
    )
    .with_blobs(blobs);
    (pending, reference)
}

/// An edit that turns a message into one short text, with no blob.
fn redacted_message(_: &Entry) -> Redacted {
    Redacted {
        body: Body::MessageUser(MessageUser {
            parts: vec![UserPart::Text {
                text: Content::Inline("[redacted]".into()),
            }],
        }),
        blobs: Vec::new(),
    }
}

// Finding 1.
#[test]
fn a_panicking_redaction_edit_is_refused_and_the_writer_goes_on() {
    let root = data_root("edit-panic");
    let state = Scratch::new("edit-panic-state");
    let session = session(30);
    let writer = create(&root, session);
    writer.append(turn(1)).wait().unwrap();
    let error = writer
        .redact(
            &state,
            2,
            |_| -> Redacted { panic!("the edit panics") },
            at(2),
        )
        .unwrap_err();
    assert_eq!(error.code().name(), "session-redaction-invalid");
    assert!(error.to_string().contains("panicked"), "{error}");
    assert_eq!(answer_within(writer.append(turn(3))), Ok(3));
    writer.close(at(4)).unwrap();
    assert_eq!(segment_numbers(&root, session), [1], "nothing was rolled");
}

// Finding 1.
#[test]
fn a_panic_on_the_writers_thread_fails_every_ticket_and_close_instead_of_hanging() {
    let root = data_root("thread-panic");
    let session = session(31);
    let faults = Faults::new();
    let writer = Writer::create(
        &root,
        start(session, Origin::Native),
        at(0),
        with_faults(&faults),
    )
    .unwrap();
    writer.append(turn(1)).wait().unwrap();
    faults.hold();
    let first = writer.append(turn(2));
    assert!(faults.wait_until_holding(Duration::from_secs(10)));
    let second = writer.append(turn(3));
    faults.panic_next_write();
    faults.release();
    let stopped = Err("session-writer-stopped".to_owned());
    assert_eq!(answer_within(first), stopped);
    assert_eq!(answer_within(second), stopped);
    let error = writer.append(turn(4)).wait().unwrap_err();
    let SessionError::Stopped { cause, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!(cause.code().name(), "session-writer-panicked");
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(writer.close(at(5)).map_err(|error| error.code().name()));
    });
    let closed = receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("close returned");
    assert_eq!(closed.unwrap_err(), "session-writer-stopped");

    let (writer, recovered) = Writer::open(&root, session, at(6), options()).unwrap();
    assert_eq!(recovered.head, 2);
    writer.close(at(7)).unwrap();
    assert_gapless(&read_all(&root, session));
}

// Finding 2.
#[test]
fn a_redaction_whose_backup_cannot_be_written_stops_the_writer() {
    let root = data_root("backup-fails");
    let state = Scratch::new("backup-fails-state");
    // A file where the state root's folder should be: the backup cannot be made.
    let blocked = state.join("not-a-folder");
    write_durably(&blocked, b"").unwrap();
    let session = session(32);
    let writer = create(&root, session);
    writer
        .append(message(1, "the key is sk-secret-123"))
        .wait()
        .unwrap();
    let segment = segment_path(&root, session, 1);
    let before = fs::read(&segment).unwrap();

    let error = writer
        .redact(&blocked, 2, redacted_message, at(2))
        .unwrap_err();
    assert_eq!(error.code().name(), "session-writer-stopped");
    assert_eq!(
        fs::read(&segment).unwrap(),
        before,
        "the segment is not rewritten"
    );
    assert_eq!(
        writer.append(turn(3)).wait().unwrap_err().code().name(),
        "session-writer-stopped",
        "nothing more is written"
    );
    drop(writer);
    let (writer, _) = Writer::open(&root, session, at(4), options()).unwrap();
    writer.close(at(5)).unwrap();
    assert_gapless(&read_all(&root, session));
}

// Finding 3.
#[test]
fn a_blob_no_entry_names_after_a_redaction_moves_to_its_backup_and_goes_with_it() {
    let root = data_root("blob-backup");
    let state = Scratch::new("blob-backup-state");
    let session = session(33);
    let writer = create(&root, session);
    let secret = format!("sk-secret-123 {}", "s".repeat(BLOB_THRESHOLD));
    let (pending, secret_blob) = blob_message(1, secret.clone());
    assert_eq!(writer.append(pending).wait().unwrap().seq, 2);
    let shared = "t".repeat(BLOB_THRESHOLD + 1);
    let (first_sharer, shared_blob) = blob_message(2, shared.clone());
    let (second_sharer, _) = blob_message(3, shared);
    assert_eq!(writer.append(first_sharer).wait().unwrap().seq, 3);
    assert_eq!(writer.append(second_sharer).wait().unwrap().seq, 4);
    let blobs = session_folder(&root, session).join("blobs");

    let done = writer.redact(&state, 2, redacted_message, at(5)).unwrap();
    assert!(
        !blobs.join(secret_blob.blob.file_name()).exists(),
        "out of the log"
    );
    let moved = done.backup.blobs().join(secret_blob.blob.file_name());
    assert_eq!(
        fs::read(&moved).unwrap(),
        secret.as_bytes(),
        "kept beside the backup"
    );

    // A blob another entry still names stays where it is.
    let kept = writer.redact(&state, 3, redacted_message, at(6)).unwrap();
    assert!(blobs.join(shared_blob.blob.file_name()).exists());
    assert!(!kept.backup.blobs().exists());
    writer.close(at(7)).unwrap();
    assert_eq!(
        Reader::open(&root, session)
            .unwrap()
            .read_blob(&shared_blob)
            .unwrap()
            .len(),
        BLOB_THRESHOLD + 1
    );

    let backup_blobs = done.backup.blobs();
    let backup = done.backup.path().to_owned();
    confirm_redaction(done.backup).unwrap();
    assert!(
        !backup.exists() && !backup_blobs.exists(),
        "both go when confirmed"
    );
}

// Finding 4. Unix only, so compiled only there: it takes away the write permission of the log's
// folder, which Windows has no equivalent for.
#[cfg(unix)]
#[test]
fn a_failed_roll_answers_the_entry_that_started_it_with_the_writers_stop() {
    use std::os::unix::fs::PermissionsExt;
    let root = data_root("roll-fails");
    let session = session(34);
    let rolling = options().with_roll_bytes(4 * 1024);
    let writer = Writer::create(&root, start(session, Origin::Native), at(0), rolling).unwrap();
    writer.append(turn(1)).wait().unwrap();
    let log = session_folder(&root, session).join("log");
    fs::set_permissions(&log, fs::Permissions::from_mode(0o500)).unwrap();
    if write_durably(&log.join("probe"), b"").is_ok() {
        // Rights that ignore permissions, such as root's: the roll cannot be made to fail.
        let _ = fs::remove_file(log.join("probe"));
        fs::set_permissions(&log, fs::Permissions::from_mode(0o700)).unwrap();
        eprintln!("skipped: this user writes in a folder without write permission");
        return;
    }
    let answers: Vec<Result<u64, String>> = (0..100)
        .map(|n| writer.append(turn(2 + n)))
        .collect::<Vec<_>>()
        .into_iter()
        .map(answer_within)
        .collect();
    fs::set_permissions(&log, fs::Permissions::from_mode(0o700)).unwrap();
    let failed: Vec<&String> = answers
        .iter()
        .filter_map(|answer| answer.as_ref().err())
        .collect();
    assert!(!failed.is_empty(), "a roll was needed and failed");
    assert!(
        failed.iter().all(|code| *code == "session-writer-stopped"),
        "{failed:?}"
    );
    let first_failed = answers.iter().position(Result::is_err).unwrap();
    assert!(answers[..first_failed].iter().all(Result::is_ok));
    drop(writer);
    let (writer, _) = Writer::open(&root, session, at(200), options()).unwrap();
    writer.close(at(201)).unwrap();
    assert_gapless(&read_all(&root, session));
}

// Finding 5.
#[test]
fn thousands_of_commands_cut_the_headers_and_come_back_whole_at_a_resume() {
    const COMMANDS: u64 = 14_000;
    let root = data_root("commands");
    let session = session(35);
    let rolling = || options().with_roll_bytes(2 << 20);
    let writer = Writer::create(&root, start(session, Origin::Native), at(0), rolling()).unwrap();
    let tickets: Vec<_> = (1..=COMMANDS)
        .map(|n| {
            let mut random = [0u8; 10];
            random[..8].copy_from_slice(&n.to_le_bytes());
            writer.append(Pending::new(
                Body::Command(Command {
                    id: CommandId::from_parts(at(n as i64).0 as u64, random),
                    digest: Digest::of(&n.to_le_bytes()),
                }),
                at(n as i64),
            ))
        })
        .collect();
    for ticket in tickets {
        ticket.wait().unwrap();
    }
    drop(writer);

    let reader = Reader::open(&root, session).unwrap();
    let cut: Vec<usize> = reader.segments()[1..]
        .iter()
        .map(|segment| segment.header.as_ref().unwrap())
        .filter(|header| header.resume.commands_cut)
        .map(|header| header.resume.commands.len())
        .collect();
    assert!(!cut.is_empty(), "a header was cut");
    assert!(cut.iter().all(|&kept| kept > 0 && (kept as u64) < COMMANDS));

    let (writer, recovered) = Writer::open(&root, session, at(HOUR), rolling()).unwrap();
    assert_eq!(recovered.commands.len() as u64, COMMANDS);
    assert_eq!(
        recovered
            .commands
            .iter()
            .map(|command| command.seq)
            .collect::<Vec<_>>(),
        (2..=COMMANDS + 1).collect::<Vec<_>>()
    );
    writer.close(at(HOUR + 1)).unwrap();
    let (writer, again) = Writer::open(&root, session, at(HOUR + 2), rolling()).unwrap();
    assert_eq!(again.commands.len() as u64, COMMANDS);
    writer.close(at(HOUR + 3)).unwrap();
    let (writer, later) = Writer::open(&root, session, at(25 * HOUR), rolling()).unwrap();
    assert!(
        later.commands.is_empty(),
        "none is recognised after 24 hours"
    );
    writer.close(at(25 * HOUR + 1)).unwrap();
}

/// Rewrites the last segment's header with its context starting at its first seq, as a
/// compaction will, and returns that seq.
fn move_context_to_last_segment(root: &Path, session: SessionId) -> u64 {
    let last = *segment_numbers(root, session).last().unwrap();
    let path = segment_path(root, session, last);
    let bytes = fs::read(&path).unwrap();
    let header_end = bytes.iter().position(|&byte| byte == b'\n').unwrap() + 1;
    let mut header = Header::decode(&bytes[..header_end]).unwrap();
    header.resume.context_from = header.first_seq;
    let mut rewritten = header.encode().unwrap();
    rewritten.extend_from_slice(&bytes[header_end..]);
    write_durably(&path, &rewritten).unwrap();
    header.first_seq
}

// Finding 11.
#[test]
fn the_origin_is_read_from_the_first_segment_whatever_the_contexts_start() {
    let root = data_root("origin");
    let rolling = || options().with_roll_bytes(4 * 1024);
    for (n, origin) in [
        (36, Origin::Native),
        (
            37,
            Origin::Converted {
                recording: Digest::of(b"recording"),
                name: "claude/turn".into(),
            },
        ),
    ] {
        let session = session(n);
        let native = origin == Origin::Native;
        let writer = Writer::create(&root, start(session, origin), at(0), rolling()).unwrap();
        let tickets: Vec<_> = (1..=100).map(|n| writer.append(turn(n))).collect();
        for ticket in tickets {
            ticket.wait().unwrap();
        }
        writer.close(at(200)).unwrap();
        assert!(move_context_to_last_segment(&root, session) > 1);
        let opened = Writer::open(&root, session, at(300), rolling());
        if native {
            let (writer, recovered) = opened.unwrap();
            assert!(recovered.context_from > 1);
            writer.close(at(301)).unwrap();
        } else {
            let error = opened.unwrap_err();
            assert_eq!(error.code().name(), "session-not-native");
            assert!(error.to_string().contains("converted"), "{error}");
        }
    }
}

// Finding 13.
#[test]
fn the_entries_an_open_appends_are_written_in_batches_of_a_line_at_most() {
    const CALLS: usize = 12_000;
    let root = data_root("open-batches");
    let session = session(38);
    let writer = create(&root, session);
    let tickets: Vec<_> = (0..CALLS)
        .map(|n| writer.append(model_call(1 + n as i64)))
        .collect();
    for ticket in tickets {
        ticket.wait().unwrap();
    }
    drop(writer);

    let faults = Faults::new();
    let (writer, recovered) =
        Writer::open(&root, session, at(100_000), with_faults(&faults)).unwrap();
    assert_eq!(recovered.interrupted.len(), CALLS);
    let written = fs::metadata(segment_path(&root, session, 2)).unwrap().len();
    assert!(
        written > 1 << 20,
        "{written} bytes of `interrupted` entries"
    );
    let batches = faults.syncs();
    assert!(
        batches >= written.div_ceil(1 << 20),
        "{batches} batches for {written} bytes"
    );
    writer.close(at(100_001)).unwrap();
    assert_gapless(&read_all(&root, session));
}

// Finding 14.
#[test]
fn a_refused_redaction_writes_nothing_and_rolls_no_segment() {
    let root = data_root("refused-redaction");
    let state = Scratch::new("refused-redaction-state");
    let session = session(39);
    let writer = create(&root, session);
    writer.append(turn(1)).wait().unwrap();
    for n in 0..3 {
        let error = writer
            .redact(
                &state,
                2,
                |_| Redacted {
                    body: Body::TurnEnd(pluto_log::kinds::TurnEnd {
                        outcome: pluto_log::kinds::TurnOutcome::Completed,
                    }),
                    blobs: Vec::new(),
                },
                at(2 + n),
            )
            .unwrap_err();
        assert_eq!(error.code().name(), "session-redaction-invalid");
    }
    writer.close(at(10)).unwrap();
    assert_eq!(segment_numbers(&root, session), [1]);
    assert!(redaction_backups(&state, session).unwrap().is_empty());
}

// Finding 16.
#[test]
fn a_blob_already_there_is_kept_only_if_its_bytes_hash_to_its_name() {
    let root = data_root("blob-reuse");
    let session = session(40);
    let writer = create(&root, session);
    let text = "b".repeat(BLOB_THRESHOLD + 10);
    let (pending, reference) = blob_message(1, text.clone());
    // A file of the blob's name and size, but other bytes, left by someone else.
    let path = session_folder(&root, session)
        .join("blobs")
        .join(reference.blob.file_name());
    write_durably(&path, "c".repeat(text.len()).as_bytes()).unwrap();
    writer.append(pending).wait().unwrap();
    assert_eq!(fs::read(&path).unwrap(), text.as_bytes(), "replaced");
    let (again, _) = blob_message(2, text.clone());
    writer.append(again).wait().unwrap();
    writer.close(at(3)).unwrap();
    assert_eq!(
        Reader::open(&root, session)
            .unwrap()
            .read_blob(&reference)
            .unwrap(),
        text.as_bytes()
    );
}

// Finding 17.
#[test]
fn a_sealed_segment_whose_header_is_broken_reads_as_damage_and_the_rest_goes_on() {
    let root = data_root("broken-header");
    let session = session(41);
    let rolling = options().with_roll_bytes(4 * 1024);
    let writer = Writer::create(&root, start(session, Origin::Native), at(0), rolling).unwrap();
    let tickets: Vec<_> = (1..=150).map(|n| writer.append(turn(n))).collect();
    for ticket in tickets {
        ticket.wait().unwrap();
    }
    writer.close(at(200)).unwrap();
    let first_seqs: Vec<u64> = Reader::open(&root, session)
        .unwrap()
        .segments()
        .iter()
        .map(|segment| segment.header.as_ref().unwrap().first_seq)
        .collect();
    assert!(first_seqs.len() >= 3, "{first_seqs:?}");
    let path = segment_path(&root, session, 2);
    let mut bytes = fs::read(&path).unwrap();
    let format = bytes
        .windows(11)
        .position(|window| window == b"session-log")
        .unwrap();
    bytes[format] ^= 0x01;
    write_durably(&path, &bytes).unwrap();
    let lost = DamageRange {
        from: first_seqs[1],
        to: first_seqs[2] - 1,
    };

    let reader = Reader::open(&root, session).unwrap();
    assert!(reader.segments()[1].header.is_none());
    let items = read_all(&root, session);
    assert!(items.contains(&ReadItem::Damaged(lost)), "{lost:?}");
    let read = seqs(&items);
    assert_eq!(read.first(), Some(&1));
    assert!(
        read.contains(&first_seqs[2]),
        "the segments after it are read"
    );

    let error = Writer::open(&root, session, at(300), options()).unwrap_err();
    assert_eq!(error.code().name(), "log-entry-damaged");
    let (writer, _) = Writer::open(
        &root,
        session,
        at(301),
        options().with_acknowledged(vec![lost]),
    )
    .unwrap();
    writer.close(at(302)).unwrap();
}

// Finding 18.
#[test]
fn a_session_is_made_only_in_a_data_root_with_a_layout_this_pluto_uses() {
    let bare = Scratch::new("no-layout");
    let session = session(42);
    let error =
        Writer::create(&bare, start(session, Origin::Native), at(0), options()).unwrap_err();
    assert_eq!(error.code().name(), "platform-layout-failed");
    assert!(!bare.join("sessions").exists(), "nothing is made");

    let absent = bare.join("absent");
    assert!(Writer::create(&absent, start(session, Origin::Native), at(0), options()).is_err());
    assert!(!absent.exists(), "a missing data root is never made");

    write_durably(&bare.join("layout"), b"layout 9 compatible 9\n").unwrap();
    let error =
        Writer::create(&bare, start(session, Origin::Native), at(0), options()).unwrap_err();
    assert_eq!(error.code().name(), "platform-layout-newer");
}

// The closing review's findings (m21-close-a), one test each.

/// The review's probe, inverted (S6, docs/adr/0085-a-torn-tail-is-a-last-line-never-finished.md):
/// a byte gone bad in an acknowledged entry near the end of an unclosed segment is damage, never a
/// tear: the open is refused, the entries after it stay readable, and acknowledging the range opens
/// the log without giving any seq twice.
#[test]
fn damage_near_the_end_after_an_unclean_stop_is_reported_never_taken_for_a_tear() {
    let root = data_root("damage-near-end");
    let session = session(50);
    let writer = create(&root, session);
    let acknowledged: Vec<u64> = (1..=10)
        .map(|n| writer.append(turn(n)).wait().unwrap().seq)
        .collect();
    assert_eq!(acknowledged, (2..=11).collect::<Vec<_>>());
    drop(writer);
    let path = segment_path(&root, session, 1);
    let mut bytes = fs::read(&path).unwrap();
    // Line 0 is the header; line 5 holds seq 5, synced long before the stop.
    let fifth = line_starts(&bytes)[5];
    bytes[fifth + 3] ^= 0x01;
    write_durably(&path, &bytes).unwrap();

    let error = Writer::open(&root, session, at(100), options()).unwrap_err();
    assert_eq!(error.code().name(), "log-entry-damaged");
    let SessionError::Damaged { ranges, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!(ranges, &[DamageRange { from: 5, to: 5 }]);
    let items = read_all(&root, session);
    assert_eq!(
        seqs(&items),
        [1, 2, 3, 4, 6, 7, 8, 9, 10, 11],
        "read past the damage"
    );

    let acknowledging = options().with_acknowledged(vec![DamageRange { from: 5, to: 5 }]);
    let (writer, recovered) = Writer::open(&root, session, at(101), acknowledging).unwrap();
    assert_eq!(recovered.head, 12, "11 entries, then the acknowledgement");
    assert_eq!(
        writer.append(turn(102)).wait().unwrap().seq,
        13,
        "no seq given twice"
    );
    writer.close(at(103)).unwrap();
    let read = seqs(&read_all(&root, session));
    let mut unique = read.clone();
    unique.dedup();
    assert_eq!(read, unique);
    assert!(read.windows(2).all(|pair| pair[0] < pair[1]));
}

/// The review's probe, inverted (S4): the writer never writes a kind this Pluto does not know,
/// through any of its three ways in.
#[test]
fn the_writer_never_writes_a_kind_it_does_not_know() {
    let root = data_root("unknown-kind");
    let session = session(51);
    let writer = create(&root, session);
    let unknown = || {
        Pending::new(
            Body::Unknown(UnknownBody {
                kind: "x.y".into(),
                critical: false,
                json: "{\n\"a\":1}".into(),
            }),
            at(1),
        )
    };
    let refused = writer.append(unknown()).wait().unwrap_err();
    assert_eq!(refused.code().name(), "session-kind-not-written");
    let (intent, _) = writer.append_intent(unknown());
    assert_eq!(
        intent.wait().unwrap_err().code().name(),
        "session-kind-not-written"
    );
    let (intent, slot) = writer.append_intent(action_intent(2));
    assert_eq!(intent.wait().unwrap().seq, 2);
    assert_eq!(
        slot.fill(unknown()).wait().unwrap_err().code().name(),
        "session-kind-not-written"
    );
    writer.close(at(3)).unwrap();
    assert_eq!(seqs(&read_all(&root, session)), [1, 2, 3]);
}

// S5.
#[test]
fn a_log_holding_a_kind_this_pluto_does_not_know_is_not_resumed() {
    let root = Scratch::new("unknown-resume");
    let session = session(52);
    let begin = Entry::new(1, at(0), Body::SessionStart(start(session, Origin::Native)));
    let unknown = Entry::new(
        2,
        at(1),
        Body::Unknown(UnknownBody {
            kind: "future.notice".into(),
            critical: false,
            json: "{}".into(),
        }),
    );
    write_segment(&root, session, 1, 1, &[begin, unknown]);
    let error = Writer::open(&root, session, at(2), options()).unwrap_err();
    assert_eq!(error.code().name(), "session-entry-unknown");
    assert!(error.to_string().contains("future.notice"), "{error}");
    assert_eq!(seqs(&read_all(&root, session)), [1, 2], "it is still shown");
}

// S5: docs/adr/0065-the-session-logs-lasting-rules.md, "a session resumed after an upgrade opens a
// new segment".
#[test]
fn a_session_resumed_after_an_upgrade_opens_a_new_segment() {
    let root = data_root("upgrade");
    let session = session(53);
    let writer = create(&root, session);
    writer.append(turn(1)).wait().unwrap();
    writer.close(at(2)).unwrap();
    let (writer, _) = Writer::open(&root, session, at(3), options()).unwrap();
    writer.close(at(4)).unwrap();
    assert_eq!(
        segment_numbers(&root, session),
        [1],
        "the same version continues it"
    );

    let faults = Faults::new();
    faults.pretend_version(2);
    let (writer, recovered) = Writer::open(&root, session, at(5), with_faults(&faults)).unwrap();
    assert_eq!(
        segment_numbers(&root, session),
        [1, 2],
        "a later version starts its own"
    );
    assert_eq!(
        writer.append(turn(6)).wait().unwrap().seq,
        recovered.head + 1
    );
    writer.close(at(7)).unwrap();
    assert_gapless(&read_all(&root, session));
}

/// The review's probe, inverted (B1): text held inline past 32 KiB is refused, and the writer
/// goes on.
#[test]
fn the_writer_refuses_text_held_inline_past_32_kib() {
    let root = data_root("inline");
    let session = session(54);
    let writer = create(&root, session);
    let refused = writer
        .append(message(1, &"w".repeat(200_000)))
        .wait()
        .unwrap_err();
    assert_eq!(refused.code().name(), "session-entry-invalid");
    assert!(refused.to_string().contains("32 KiB"), "{refused}");
    assert_eq!(writer.append(turn(2)).wait().unwrap().seq, 2);
    writer.close(at(3)).unwrap();
}

// M8.
#[test]
fn a_session_is_not_made_in_a_root_still_at_an_older_layout() {
    let root = Scratch::new("layout-1");
    write_durably(&root.join("layout"), b"layout 1 compatible 1\n").unwrap();
    let session = session(55);
    let error =
        Writer::create(&root, start(session, Origin::Native), at(0), options()).unwrap_err();
    assert_eq!(error.code().name(), "session-layout-old");
    assert!(!root.join("sessions").exists(), "nothing is made");
    assert_eq!(
        fs::read(root.join("layout")).unwrap(),
        b"layout 1 compatible 1\n",
        "a session's writer never writes the layout"
    );
}

// M9.
#[test]
fn every_damaged_range_is_named() {
    let root = data_root("ranges");
    let session = session(56);
    let writer = create(&root, session);
    for n in 1..=9 {
        writer.append(turn(n)).wait().unwrap();
    }
    writer.close(at(10)).unwrap();
    let path = segment_path(&root, session, 1);
    let mut bytes = fs::read(&path).unwrap();
    let starts = line_starts(&bytes);
    for line in [3, 7] {
        bytes[starts[line] + 3] ^= 0x01;
    }
    write_durably(&path, &bytes).unwrap();
    let error = Writer::open(&root, session, at(11), options()).unwrap_err();
    let SessionError::Damaged { ranges, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!(
        ranges,
        &[
            DamageRange { from: 3, to: 3 },
            DamageRange { from: 7, to: 7 }
        ]
    );
    assert!(
        error
            .to_string()
            .contains("damaged at entries 3 to 3, 7 to 7:"),
        "{error}"
    );
}
