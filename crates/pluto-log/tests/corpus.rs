//! Reads every session log of the corpus, `corpus/session-log/` (corpus/README.md,
//! docs/adr/0065-the-session-logs-lasting-rules.md): each version this crate ever wrote, and logs
//! from a future version, one it may read and one it must refuse.

use std::path::{Path, PathBuf};

use pluto_log::entry::{Body, Entry};
use pluto_log::header::{Header, HeaderFault, VERSION};
use pluto_log::scan::{End, Item, Tail, scan};
use pluto_log::view::{self, Thread};

fn corpus(case: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/session-log")
        .join(case)
}

fn segment(case: &str, number: u32) -> Vec<u8> {
    let path = corpus(case).join(format!("log/{number:08}.jsonl"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn every_version_written_has_its_logs_in_the_corpus() {
    for version in 1..=VERSION {
        assert!(
            corpus(&version.to_string()).is_dir(),
            "corpus/session-log/{version}/ is missing"
        );
    }
}

#[test]
fn a_log_closed_cleanly_reads_whole() {
    let scan = scan(&segment("1/closed", 1), End::Whole);
    assert_eq!(scan.tail, Tail::Clean { closed: true });
    assert!(!scan.damaged());
    assert_eq!(scan.last_seq(), Some(8));

    let thread = Thread::of(scan.entries());
    let turns = &thread.sessions[0].turns;
    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].outcome,
        Some(pluto_log::kinds::TurnOutcome::Completed)
    );
    assert!(matches!(
        &turns[0].items[..],
        [view::Item::Text { text, partial: false }] if text.inline() == Some("hi")
    ));

    let context = view::context(scan.entries(), 1);
    assert_eq!(context.len(), 2);
    assert_eq!(context[0].role, view::Role::User);
    assert_eq!(context[1].role, view::Role::Assistant);
}

#[test]
fn a_torn_segment_ends_where_the_next_header_says_and_the_session_goes_on() {
    let first = segment("1/torn", 1);
    let second = segment("1/torn", 2);
    let next = Header::decode(
        second
            .split_inclusive(|&byte| byte == b'\n')
            .next()
            .unwrap(),
    )
    .unwrap();
    let previous = next.previous.clone().unwrap();
    assert_eq!(previous.segment, 1);

    let alone = scan(&first, End::Whole);
    assert_eq!(
        alone.tail,
        Tail::Torn {
            valid_bytes: previous.valid_bytes
        }
    );
    let sealed = scan(&first, End::SealedAt(previous.valid_bytes));
    assert_eq!(sealed.last_seq(), Some(4));
    assert_eq!(next.first_seq, 5);
    assert_eq!(next.resume.open, [4], "the model call left open");

    let rest = scan(&second, End::Whole);
    let entries: Vec<&Entry> = sealed.entries().chain(rest.entries()).collect();
    let seqs: Vec<u64> = entries.iter().map(|entry| entry.seq).collect();
    assert_eq!(seqs, (1..=7).collect::<Vec<_>>());
    let thread = Thread::of(entries.iter().copied());
    assert_eq!(thread.sessions.len(), 2);
    assert!(thread.sessions[1].resumed);
    assert_eq!(
        thread.sessions[0].turns[0].outcome,
        Some(pluto_log::kinds::TurnOutcome::Interrupted),
        "the resumed session's turn.end names the turn the crash left open"
    );
}

#[test]
fn a_log_from_a_newer_version_is_read_only_and_its_unknown_kinds_are_kept() {
    let bytes = segment("future/2-readable-by-1", 1);
    let scan = scan(&bytes, End::Whole);
    let header = scan.header.clone().unwrap();
    assert!(header.read_only());
    assert!(!scan.damaged());

    let unknown: Vec<(String, bool)> = scan
        .entries()
        .filter_map(|entry| match &entry.body {
            Body::Unknown(unknown) => Some((unknown.kind.clone(), unknown.critical)),
            _ => None,
        })
        .collect();
    assert_eq!(
        unknown,
        [
            ("approval.vote".to_owned(), true),
            ("ui.hint".to_owned(), false)
        ]
    );
    // Kept byte for byte: written again, each line is the one read.
    for item in &scan.items {
        if let Item::Entry { entry, offset, .. } = item {
            let line = entry.encode().unwrap().bytes;
            let start = usize::try_from(*offset).unwrap();
            assert_eq!(&bytes[start..start + line.len()], line.as_slice());
        }
    }
    let thread = Thread::of(scan.entries());
    let items = &thread.sessions[0].turns[0].items;
    assert_eq!(items.len(), 2, "both unknown kinds are shown as unknown");
}

#[test]
fn a_log_only_a_newer_version_can_read_is_refused() {
    let bytes = segment("future/3-readable-by-2", 1);
    let scan = scan(&bytes, End::Whole);
    assert_eq!(
        scan.header,
        Err(HeaderFault::Newer {
            version: 3,
            readable_by: 2
        })
    );
}

/// A log holding every header field this version writes: its second segment's header carries the
/// engine's own session id and a resume point marked as cut (`commands_cut`), each read back. Made
/// by hand with valid checksums, not by the writer, which cuts only past a line's length.
#[test]
fn a_log_with_every_field_this_version_writes_reads_whole() {
    let first = scan(&segment("1/written", 1), End::Whole);
    let second = scan(&segment("1/written", 2), End::Whole);
    assert_eq!(first.tail, Tail::Clean { closed: false });
    assert_eq!(second.tail, Tail::Clean { closed: true });
    assert!(!first.damaged() && !second.damaged());
    let header = second.header.clone().unwrap();
    assert_eq!(header.first_seq, 6);
    assert_eq!(header.resume.engine_session.as_deref(), Some("thread-1"));
    assert!(header.resume.commands_cut);
    assert_eq!(header.resume.open, [5]);
    assert_eq!(
        header
            .resume
            .commands
            .iter()
            .map(|command| command.seq)
            .collect::<Vec<_>>(),
        [3]
    );
    let entries: Vec<&Entry> = first.entries().chain(second.entries()).collect();
    let seqs: Vec<u64> = entries.iter().map(|entry| entry.seq).collect();
    assert_eq!(seqs, (1..=8).collect::<Vec<_>>());
    let thread = Thread::of(entries.iter().copied());
    assert_eq!(
        thread.sessions[0].engine_session.as_deref(),
        Some("thread-1")
    );
    assert_eq!(
        thread.sessions[0].turns[0].outcome,
        Some(pluto_log::kinds::TurnOutcome::Completed)
    );
}
