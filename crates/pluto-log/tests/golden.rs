//! One line of each kind version 1 defines, held byte for byte in `tests/golden/<kind>.jsonl`
//! (docs/adr/0076-the-session-logs-format.md). A released kind never changes: a change to its
//! name, class, fields or their order fails here. A new kind adds its file, which a failing run
//! prints for its author to commit after reading it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use pluto_base::id::{CommandId, SessionId};
use pluto_base::time::UnixMillis;
use pluto_log::content::{BlobRef, Content, Digest, JSON_MEDIA, JsonContent};
use pluto_log::entry::{Body, Entry, KINDS, read_line};
use pluto_log::header::{Header, Previous, RecentCommand, ResumePoint};
use pluto_log::json::RawJson;
use pluto_log::kinds::*;

const AT: UnixMillis = UnixMillis(1_797_230_000_123);

fn session() -> SessionId {
    SessionId::from_parts(1_797_230_000_000, [0x5a; 10])
}

fn command() -> CommandId {
    CommandId::from_parts(1_797_230_000_100, [0x3c; 10])
}

fn json(text: &str) -> JsonContent {
    JsonContent::Inline(
        RawJson::from_json_text(text).unwrap_or_else(|error| panic!("{text}: {error}")),
    )
}

fn blob() -> BlobRef {
    BlobRef {
        blob: Digest::of(b"a long output"),
        bytes: 40_000,
        media: "text/plain; charset=utf-8".into(),
    }
}

/// One example of each kind, with its refs.
fn examples() -> Vec<Entry> {
    let bodies: Vec<(Body, &[(&str, u64)])> = vec![
        (
            Body::SessionStart(SessionStart {
                session: session(),
                origin: Origin::Native,
                parent: Some(Parent {
                    session: SessionId::from_parts(1_797_229_000_000, [1; 10]),
                    deadline: Some(1_797_233_600_000),
                }),
                engine: Engine {
                    name: "claude".into(),
                    cli: Some(Cli {
                        store_path:
                            "/nix/store/0000000000000000000000000000000a-claude-code-2.1.276".into(),
                        version: "2.1.276".into(),
                    }),
                },
                workspace: Some("/work/project".into()),
                model: Some("claude-haiku-5-5".into()),
                profile: None,
            }),
            &[],
        ),
        (Body::SessionResume(SessionResume {}), &[]),
        (
            Body::SessionStop(SessionStop {
                reason: StopReason::Idle,
            }),
            &[],
        ),
        (
            Body::SessionExposed(SessionExposed {
                by: Exposure::EngineReadsItself,
            }),
            &[],
        ),
        (
            Body::EngineSession(EngineSession {
                id: "thread-1".into(),
            }),
            &[],
        ),
        (Body::TurnStart(TurnStart { from: From::Person }), &[]),
        (
            Body::TurnEnd(TurnEnd {
                outcome: TurnOutcome::Completed,
            }),
            &[("turn", 6)],
        ),
        (
            Body::MessageUser(MessageUser {
                parts: vec![
                    UserPart::Text {
                        text: Content::Inline("Reply with exactly: pluto turn ok".into()),
                    },
                    UserPart::Image {
                        image: BlobRef {
                            media: "image/png".into(),
                            ..blob()
                        },
                    },
                ],
            }),
            &[],
        ),
        (
            Body::Command(Command {
                id: command(),
                digest: Digest::of(b"{\"send\":\"hi\"}"),
            }),
            &[],
        ),
        (
            Body::ModelCall(ModelCall {
                provider: "anthropic".into(),
                model: "claude-haiku-5-5".into(),
                digests: Some(RequestDigests {
                    profile: Digest::of(b"profile"),
                    system: Digest::of(b"system"),
                    tools: Digest::of(b"tools"),
                }),
                context: [1, 9],
            }),
            &[],
        ),
        (
            Body::ModelOutcome(ModelOutcome {
                stop: "end_turn".into(),
                usage: vec![
                    Quantity {
                        name: "input_tokens".into(),
                        amount: 2,
                        unit: "token".into(),
                    },
                    Quantity {
                        name: "cache_creation.ephemeral_1h".into(),
                        amount: 14_585,
                        unit: "token".into(),
                    },
                ],
                route: "api-key".into(),
                cost: Some(Cost {
                    nanos: 3_177_510,
                    currency: "USD".into(),
                    price_table: "2026-12-01".into(),
                }),
            }),
            &[("intent", 10)],
        ),
        (
            Body::ModelReported(ModelReported {
                id: Some("msg_011CgvTukDK1LrN9uL6qXMxu".into()),
                model: Some("claude-haiku-5-5".into()),
                stop: Some("end_turn".into()),
                usage: vec![Quantity {
                    name: "output_tokens".into(),
                    amount: 9,
                    unit: "token".into(),
                }],
                derived: false,
                cost: Some(ReportedCost {
                    amount: "0.00317751".into(),
                    currency: "USD".into(),
                }),
            }),
            &[("from", 13)],
        ),
        (
            Body::ModelBlock(ModelBlock {
                index: 1,
                block: Block::ToolUse {
                    id: Some("toolu_01".into()),
                    name: "Bash".into(),
                    input: Content::Inline("{\"command\":\"ls\"}".into()),
                },
                partial: false,
            }),
            &[("call", 10)],
        ),
        (
            Body::ActionIntent(ActionIntent {
                action: json(r#"{"type":"run","argv":["ls"],"cwd":"."}"#),
                class: "read".into(),
                provenance: "model".into(),
            }),
            &[("approval", 18), ("block", 13), ("walls", 3)],
        ),
        (
            Body::ActionOutcome(ActionOutcome {
                status: "completed".into(),
                content: Some(Content::Blob(blob())),
                details: Some(json(r#"{"exitCode":0}"#)),
                truncated: false,
            }),
            &[("intent", 14)],
        ),
        (
            Body::ActionReported(ActionReported {
                id: Some("toolu_01".into()),
                name: "Write".into(),
                input: Content::Inline("{\"file_path\":\"hello.txt\",\"content\":\"hi\"}".into()),
                status: "completed".into(),
                output: Some(Content::Inline("File created".into())),
                details: Some(JsonContent::Blob(BlobRef {
                    blob: Digest::of(b"a long diff"),
                    bytes: 40_000,
                    media: JSON_MEDIA.into(),
                })),
            }),
            &[("block", 13)],
        ),
        (
            Body::ApprovalRequest(ApprovalRequest {
                request: "command".into(),
                action: Some(Digest::of(b"action")),
                detail: Some(Content::Inline("ls".into())),
            }),
            &[("block", 13)],
        ),
        (
            Body::ApprovalAnswer(ApprovalAnswer {
                decision: "accept".into(),
                by: Answerer::Agent {
                    grant: "brief:read-only".into(),
                },
            }),
            &[("request", 17)],
        ),
        (
            Body::QuestionAsked(QuestionAsked {
                questions: vec![Question {
                    id: "q1".into(),
                    text: Content::Inline("Which colour?".into()),
                    options: vec!["red".into(), "blue".into()],
                }],
            }),
            &[],
        ),
        (
            Body::QuestionAnswered(QuestionAnswered {
                answers: BTreeMap::from([("q1".to_owned(), Content::Inline("blue".into()))]),
                by: Answerer::Person,
            }),
            &[("question", 19)],
        ),
        (
            Body::EngineRaw(EngineRaw {
                from: Side::Engine,
                event: Content::Inline("{\"type\":\"rate_limit_event\"}".into()),
            }),
            &[],
        ),
        (
            Body::Error(ErrorEntry {
                code: "provider-rate-limited".into(),
                from: ErrorSource::Provider,
                message: Some(Content::Inline("Too many requests".into())),
            }),
            &[],
        ),
        (Body::Interrupted(Interrupted {}), &[("intent", 14)]),
        (
            Body::DamageAcknowledged(DamageAcknowledged { from: 40, to: 42 }),
            &[],
        ),
        (Body::SegmentClosed(SegmentClosed {}), &[]),
        (
            Body::Redaction(Redaction {
                seq: 5,
                old_crc: "1a2b3c4d".into(),
                new_crc: "5e6f7a8b".into(),
            }),
            &[],
        ),
    ];
    bodies
        .into_iter()
        .enumerate()
        .map(|(index, (body, refs))| {
            let mut entry = Entry::new(index as u64 + 1, AT, body);
            for (name, seq) in refs {
                entry = entry.with_ref(name, *seq);
            }
            if matches!(entry.body, Body::TurnStart(_) | Body::MessageUser(_)) {
                entry.cause = Some(command());
            }
            if matches!(entry.body, Body::ActionReported(_)) {
                entry.branch = Some(13);
            }
            entry
        })
        .collect()
}

fn golden(kind: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{kind}.jsonl"))
}

#[test]
fn every_kind_has_one_example() {
    let examples = examples();
    let mut kinds: Vec<&str> = examples.iter().map(Entry::kind).collect();
    kinds.sort_unstable();
    let mut defined: Vec<&str> = KINDS.iter().map(|(name, _)| *name).collect();
    defined.sort_unstable();
    assert_eq!(kinds, defined);
}

#[test]
fn every_released_kind_is_written_as_its_golden_file_holds() {
    for entry in examples() {
        let path = golden(entry.kind());
        let line = entry.encode().unwrap().bytes;
        let held = std::fs::read(&path).unwrap_or_else(|error| {
            panic!(
                "{}: {error}; a new kind's line, to read and commit there:\n{}",
                path.display(),
                String::from_utf8_lossy(&line)
            )
        });
        assert_eq!(
            String::from_utf8_lossy(&line),
            String::from_utf8_lossy(&held),
            "{} changed: a released kind never changes; a new meaning is a new kind",
            entry.kind()
        );
        let (read, _) = read_line(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(read, entry, "{} reads back as written", entry.kind());
    }
}

/// A segment's header with every field set, held byte for byte in `tests/golden/header.jsonl`: the
/// header's fields never change their form either.
#[test]
fn the_header_is_written_as_its_golden_file_holds() {
    let mut header = Header::new(session(), 3, 120);
    header.previous = Some(Previous {
        segment: 2,
        valid_bytes: 4_096,
    });
    header.resume = ResumePoint {
        context_from: 1,
        open: vec![88, 97],
        commands: vec![RecentCommand {
            id: command(),
            digest: Digest::of(b"command"),
            seq: 101,
            at: AT.0,
        }],
        commands_cut: true,
        engine_session: Some("thread-1".into()),
    };
    let line = header.encode().unwrap();
    let path = golden("header");
    let held = std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "{}: {error}; the header's line, to read and commit there:\n{}",
            path.display(),
            String::from_utf8_lossy(&line)
        )
    });
    assert_eq!(
        String::from_utf8_lossy(&line),
        String::from_utf8_lossy(&held),
        "the header's form changed: its fields never change"
    );
    assert_eq!(
        Header::decode(&held).unwrap(),
        header,
        "it reads back as written"
    );
}
