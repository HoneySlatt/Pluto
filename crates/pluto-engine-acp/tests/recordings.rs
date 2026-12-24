//! Stage 1's recordings of Grok over ACP, converted into logs and checked against their references
//! (docs/adr/0025-agents-sessions-recorded-and-replayed.md, docs/adr/0076-the-session-logs-format.md).

// What the engines' recording tests share is one file, kept with Claude Code's tests.
#[path = "../../pluto-engine-claude/tests/support/recordings.rs"]
mod recordings;
#[path = "../../pluto-engine-claude/tests/support/scenarios.rs"]
mod scenarios;
#[path = "support/t3.rs"]
mod t3;

use pluto_base::time::UnixMillis;
use pluto_engine::map::{Dropped, Fate, Frame, Mapper as _};
use pluto_engine::reference::reference;
use pluto_engine::{RECORDING_LINE_MALFORMED, RECORDING_REFUSED};
use pluto_engine_acp::convert::convert;
use pluto_engine_acp::map::{Mapper, OPEN_TOOLS};
use pluto_engine_acp::{FRAME_MALFORMED, RESPONSE_MALFORMED};
use pluto_log::content::{BLOB_THRESHOLD, Content, Digest, JsonContent};
use pluto_log::entry::{Body, Entry};
use pluto_log::kinds::{Answerer, Block, ModelBlock, Side, TurnOutcome};
use pluto_log::view::Thread;
use serde_json::Value;

use recordings::{Answers, Engine, errors, frames, kept_raw, kinds, read, recording, round_trip};

const GROK: Engine = Engine {
    agent: "grok",
    engine: "acp:grok",
    root: env!("CARGO_MANIFEST_DIR"),
    // Its own, since the server no longer replays Grok's sessions (ADR-0088).
    recorded: "tests/recorded/grok",
    synthetic: "tests/synthetic/grok",
    scenarios: &[
        "turn",
        "approval",
        "question",
        "interrupt",
        "resume",
        "wake",
    ],
    references: "tests/synthetic/grok",
    convert,
    shape: &t3::T3,
    may_drop,
};

/// An ACP mapping drops only the history an agent replays while a `session/load` waits.
fn may_drop(json: &Value, reason: Dropped, loading: bool) -> bool {
    reason == Dropped::HistoryReplay && loading && json["method"] == "session/update"
}

// 1. The real recording.

#[test]
fn the_real_recording_converts_to_its_reference() {
    let real = GROK.real("turn");
    GROK.assert_matches(&real, &real.with_extension("thread.json"));
}

// 2. The synthetic recordings, each against its hand-written reference.

#[test]
fn synthetic_turn_converts_to_its_reference() {
    GROK.assert_matches(&GROK.synthetic("turn"), &GROK.synthetic_reference("turn"));
}

#[test]
fn synthetic_approval_converts_to_its_reference() {
    GROK.assert_matches(
        &GROK.synthetic("approval"),
        &GROK.synthetic_reference("approval"),
    );
}

#[test]
fn synthetic_question_converts_to_its_reference() {
    GROK.assert_matches(
        &GROK.synthetic("question"),
        &GROK.synthetic_reference("question"),
    );
}

#[test]
fn synthetic_interrupt_converts_to_its_reference() {
    GROK.assert_matches(
        &GROK.synthetic("interrupt"),
        &GROK.synthetic_reference("interrupt"),
    );
}

#[test]
fn synthetic_resume_converts_to_its_reference() {
    GROK.assert_matches(
        &GROK.synthetic("resume"),
        &GROK.synthetic_reference("resume"),
    );
}

#[test]
fn synthetic_wake_converts_to_its_reference() {
    GROK.assert_matches(&GROK.synthetic("wake"), &GROK.synthetic_reference("wake"));
}

// 3. The scenarios' assertions.

#[test]
fn each_scenarios_assertions_hold_on_every_recording_of_it() {
    for (scenario, recording, _) in GROK.recordings() {
        scenarios::assert_holds(&scenario, &GROK.projected(&recording));
    }
}

// 4. Every frame accounted for.

#[test]
fn no_frame_is_left_unaccounted() {
    GROK.assert_frames_accounted();
}

// 5. Every converted log is a valid log of converted origin, with the recording's answers.

#[test]
fn every_converted_log_is_whole_and_of_converted_origin() {
    GROK.assert_logs_valid();
}

#[test]
fn the_recordings_answers_are_written_as_the_recordings() {
    GROK.assert_answers(|scenario| match scenario {
        "approval" | "interrupt" | "wake" => Answers {
            approvals: &["accept"],
            questions: &[],
        },
        "question" => Answers {
            approvals: &[],
            questions: &[&[("colour_preference", "red")]],
        },
        _ => Answers {
            approvals: &[],
            questions: &[],
        },
    });
}

#[test]
fn log_sizes() {
    GROK.print_sizes();
}

// 6. Malformed, unknown and truncated input.

const HEADER: &str = r#"{"format":"pluto-agent-recording","version":1,"agent":"grok","protocol":"acp-json-rpc","recorded_on":"2026-11-11","scenario":"edge","meta":{}}"#;

#[test]
fn a_frame_that_is_not_json_becomes_an_error_and_is_kept_raw() {
    let mut mapper = Mapper::new(Answerer::Recording);
    let mapped = mapper.frame(Frame {
        from: Side::Engine,
        json: "{\"jsonrpc\":\"2.0\",",
        at: UnixMillis(1),
    });
    assert_eq!(mapped.fate, Fate::Raw);
    assert!(
        matches!(&mapped.entries[0].body, Body::Error(error) if error.code == FRAME_MALFORMED.name())
    );
    assert!(matches!(&mapped.entries[1].body, Body::EngineRaw(_)));

    let bytes = recording(
        HEADER,
        &[
            r#"{"kind":"spawn","process":0,"t_ms":0,"argv":["grok","agent","stdio"]}"#,
            r#"{"kind":"line","process":0,"t_ms":3,"from":"agent","text":"panicked at src/main.rs"}"#,
            r#"{"kind":"line","process":0,"t_ms":4,"from":"stderr","text":"warning: low disk"}"#,
        ],
    );
    let entries = round_trip(&convert(&bytes).unwrap().entries);
    assert_eq!(errors(&entries), [FRAME_MALFORMED.name()]);
    let raws = entries
        .iter()
        .filter(|entry| matches!(entry.body, Body::EngineRaw(_)))
        .count();
    assert_eq!(raws, 2, "the line and the stderr text are kept");
}

#[test]
fn a_frame_of_an_unknown_type_is_kept_raw_as_it_came() {
    for json in [
        r#"{"jsonrpc":"2.0","method":"_x.ai/brand_new","params":{"x":[1,2.50]}}"#,
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"brand_new"}}}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"fs/read_text_file","params":{"path":"/x"}}"#,
        r#"{"jsonrpc":"2.0","id":99,"result":{}}"#,
        r#"[1,2]"#,
    ] {
        let mut mapper = Mapper::new(Answerer::Recording);
        let mapped = mapper.frame(Frame {
            from: Side::Engine,
            json,
            at: UnixMillis(0),
        });
        assert_eq!(mapped.fate, Fate::Raw, "{json}");
        assert_eq!(mapped.entries.len(), 1);
        let Body::EngineRaw(raw) = &mapped.entries[0].body else {
            panic!("engine.raw");
        };
        assert_eq!(
            raw.event,
            Content::Inline(json.to_owned()),
            "kept as a string"
        );
    }
}

#[test]
fn a_truncated_recording_converts_what_it_holds() {
    let bytes = read(&GROK.real("turn"));
    let cut = &bytes[..bytes.len() - 40];
    let entries = round_trip(&convert(cut).unwrap().entries);
    assert_eq!(errors(&entries), [RECORDING_LINE_MALFORMED.name()]);

    // Cut at a line's end in the middle of the answer: the open block is written partial, and
    // the turn has no end.
    let text = std::str::from_utf8(&read(&GROK.synthetic("turn")))
        .unwrap()
        .to_owned();
    let kept: Vec<&str> = text.lines().take(14).collect();
    let entries = round_trip(&convert(kept.join("\n").as_bytes()).unwrap().entries);
    let partial = entries
        .iter()
        .find_map(|entry| match &entry.body {
            Body::ModelBlock(block) => Some(block.clone()),
            _ => None,
        })
        .expect("the open block is written");
    assert!(partial.partial);
    assert_eq!(
        partial.block,
        Block::Text {
            text: Content::Inline("pluto turn ok".into())
        }
    );
    let view = reference(&Thread::of(&entries), &t3::T3);
    assert_eq!(
        view["thread"]["sessions"][0]["turns"][0]["outcome"],
        "unfinished"
    );

    let header_only = convert(HEADER.as_bytes()).unwrap();
    assert_eq!(
        header_only.entries.len(),
        2,
        "session.start and session.exposed"
    );
    assert!(convert(b"").is_err());
}

#[test]
fn a_line_that_is_not_a_record_becomes_an_error_and_the_conversion_goes_on() {
    let bytes = recording(
        HEADER,
        &[
            r#"{"kind":"spawn","process":0,"t_ms":0,"argv":["grok"]}"#,
            r#"not a record"#,
            r#"{"kind":"teleport","process":0,"t_ms":1}"#,
            r#"{"kind":"frame","process":0,"t_ms":2,"from":"client"}"#,
            r#"{"kind":"frame","process":0,"t_ms":3,"from":"client","json":{"jsonrpc":"2.0","id":1,"method":"session/prompt","params":{"sessionId":"s","prompt":[{"type":"text","text":"hi"}]}}}"#,
        ],
    );
    let entries = round_trip(&convert(&bytes).unwrap().entries);
    assert_eq!(errors(&entries).len(), 3);
    assert!(
        entries
            .iter()
            .any(|entry| matches!(entry.body, Body::MessageUser(_)))
    );
}

#[test]
fn a_file_that_is_not_a_recording_of_an_acp_agent_is_refused_plainly() {
    for (bytes, says) in [
        (&b""[..], "empty"),
        (b"\xff\xfe", "UTF-8"),
        (br#"{"format":"asciicast","version":1}"#, "asciicast"),
        (
            br#"{"format":"pluto-agent-recording","version":2,"agent":"grok","protocol":"acp-json-rpc","scenario":"x"}"#,
            "version 2",
        ),
        (
            br#"{"format":"pluto-agent-recording","version":1,"agent":"claude","protocol":"claude-stream-json","scenario":"x"}"#,
            "claude-stream-json",
        ),
        (
            br#"{"format":"pluto-agent-recording","version":1,"protocol":"acp-json-rpc","scenario":"x"}"#,
            "no agent",
        ),
    ] {
        let error = convert(bytes).unwrap_err();
        assert_eq!(error.code(), RECORDING_REFUSED);
        let text = error.to_string();
        assert!(text.contains(says), "{text}");
        // The refusal names who speaks the protocol, and leaves no placeholder unfilled.
        assert!(
            text.starts_with("the file is not a recording of an ACP agent that this Pluto reads: "),
            "{text}"
        );
        assert!(!text.contains('{'), "{text}");
    }
}

// The mapping's own rules, beyond what the recordings hold.

const PROMPT: &str = r#"{"jsonrpc":"2.0","id":1,"method":"session/prompt","params":{"sessionId":"s","prompt":[{"type":"text","text":"go"}]}}"#;

fn chunk(kind: &str, text: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{{"sessionUpdate":"{kind}","content":{{"type":"text","text":"{text}"}}}}}}}}"#
    )
}

#[test]
fn a_block_ends_when_the_kind_of_chunk_changes_and_not_at_other_updates() {
    let thought = chunk("agent_thought_chunk", "hmm");
    let first = chunk("agent_message_chunk", "one ");
    let second = chunk("agent_message_chunk", "two");
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (Side::Engine, &thought),
            (Side::Engine, &first),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"available_commands_update","availableCommands":[]}}}"#,
            ),
            (Side::Engine, &second),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}"#,
            ),
        ],
    );
    assert_eq!(
        kinds(&bodies),
        [
            "turn.start",
            "message.user",
            "model.block",
            "engine.raw",
            "model.block",
            "turn.end"
        ]
    );
    let blocks: Vec<&Block> = bodies
        .iter()
        .filter_map(|body| match body {
            Body::ModelBlock(block) => Some(&block.block),
            _ => None,
        })
        .collect();
    assert!(matches!(blocks[0], Block::Reasoning { text, .. } if text.inline() == Some("hmm")));
    assert!(matches!(blocks[1], Block::Text { text } if text.inline() == Some("one two")));
}

#[test]
fn a_cancel_writes_the_open_block_partial() {
    let text = chunk("agent_message_chunk", "half");
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (Side::Engine, &text),
            (
                Side::Pluto,
                r#"{"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":"s"}}"#,
            ),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","id":1,"result":{"stopReason":"cancelled"}}"#,
            ),
        ],
    );
    assert_eq!(
        kinds(&bodies),
        ["turn.start", "message.user", "model.block", "turn.end"]
    );
    assert!(matches!(&bodies[2], Body::ModelBlock(block) if block.partial));
    assert!(matches!(&bodies[3], Body::TurnEnd(end) if end.outcome == TurnOutcome::Cancelled));
}

#[test]
fn a_history_replayed_at_a_load_is_dropped() {
    let replayed = chunk("agent_message_chunk", "old answer");
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (
                Side::Pluto,
                r#"{"jsonrpc":"2.0","id":1,"method":"session/load","params":{"sessionId":"s","cwd":"/","mcpServers":[]}}"#,
            ),
            (Side::Engine, &replayed),
            (Side::Engine, r#"{"jsonrpc":"2.0","id":1,"result":{}}"#),
        ],
    );
    assert_eq!(
        kinds(&bodies),
        ["engine.raw", "engine.session", "engine.raw"]
    );
    let mut mapper = Mapper::new(Answerer::Recording);
    let load = mapper.frame(Frame {
        from: Side::Pluto,
        json: r#"{"jsonrpc":"2.0","id":1,"method":"session/load","params":{"sessionId":"s"}}"#,
        at: UnixMillis(0),
    });
    assert_eq!(load.fate, Fate::Raw);
    let replay = mapper.frame(Frame {
        from: Side::Engine,
        json: &replayed,
        at: UnixMillis(1),
    });
    assert_eq!(replay.fate, Fate::Dropped(Dropped::HistoryReplay));
    assert!(replay.entries.is_empty());
}

#[test]
fn text_over_32_kib_becomes_a_blob() {
    let long = "x".repeat(BLOB_THRESHOLD + 1);
    let text = chunk("agent_message_chunk", &long);
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (Side::Engine, &text),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}"#,
            ),
        ],
    );
    let block = bodies
        .iter()
        .find_map(|body| match body {
            Body::ModelBlock(block) => Some(block),
            _ => None,
        })
        .unwrap();
    assert!(
        matches!(&block.block, Block::Text { text: Content::Blob(blob) } if blob.blob == Digest::of(long.as_bytes()))
    );
}

#[test]
fn a_declined_tool_is_reported_declined() {
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"rm","kind":"execute","rawInput":{"command":"rm -rf x"}}}}"#,
            ),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","id":0,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"t1"},"options":[{"optionId":"no","name":"No","kind":"reject_once"}]}}"#,
            ),
            (
                Side::Pluto,
                r#"{"jsonrpc":"2.0","id":0,"result":{"outcome":{"outcome":"selected","optionId":"no"}}}"#,
            ),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"failed"}}}"#,
            ),
        ],
    );
    let decision = bodies.iter().find_map(|body| match body {
        Body::ApprovalAnswer(answer) => Some(answer.decision.clone()),
        _ => None,
    });
    assert_eq!(decision.as_deref(), Some("decline"));
    let request = bodies.iter().find_map(|body| match body {
        Body::ApprovalRequest(request) => Some(request.request.clone()),
        _ => None,
    });
    assert_eq!(request.as_deref(), Some("command"));
    let status = bodies.iter().find_map(|body| match body {
        Body::ActionReported(action) => Some(action.status.clone()),
        _ => None,
    });
    assert_eq!(status.as_deref(), Some("declined"));
}

#[test]
fn a_prompt_answered_before_it_started_is_a_turn_that_ends_at_once() {
    let second = r#"{"jsonrpc":"2.0","id":2,"method":"session/prompt","params":{"sessionId":"s","prompt":[{"type":"text","text":"again"}]}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (Side::Pluto, second),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32600,"message":"busy"}}"#,
            ),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}"#,
            ),
        ],
    );
    assert_eq!(
        kinds(&bodies),
        [
            "turn.start",
            "message.user",
            "turn.end",
            "turn.start",
            "message.user",
            "error",
            "turn.end"
        ]
    );
    assert!(matches!(&bodies[6], Body::TurnEnd(end) if end.outcome == TurnOutcome::Failed));
}

// The checker's findings, each with the frames that showed it.

#[test]
fn an_error_with_a_text_code_ends_the_turn_failed_and_the_next_prompt_runs() {
    let error = r#"{"jsonrpc":"2.0","id":1,"error":{"code":"internal","message":"boom"}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (
                Side::Pluto,
                r#"{"jsonrpc":"2.0","id":1,"method":"session/prompt","params":{"sessionId":"s","prompt":[{"type":"text","text":"one"}]}}"#,
            ),
            (Side::Engine, error),
            (
                Side::Pluto,
                r#"{"jsonrpc":"2.0","id":2,"method":"session/prompt","params":{"sessionId":"s","prompt":[{"type":"text","text":"two"}]}}"#,
            ),
            (Side::Engine, &chunk("agent_message_chunk", "answer two")),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}"#,
            ),
        ],
    );
    assert_eq!(
        kinds(&bodies),
        [
            "turn.start",
            "message.user",
            "error",
            "turn.end",
            "turn.start",
            "message.user",
            "model.block",
            "turn.end"
        ]
    );
    assert!(matches!(&bodies[2], Body::Error(error) if error.code == "internal"));
    assert!(matches!(&bodies[3], Body::TurnEnd(end) if end.outcome == TurnOutcome::Failed));
    assert!(matches!(&bodies[7], Body::TurnEnd(end) if end.outcome == TurnOutcome::Completed));
}

#[test]
fn an_unreadable_response_to_a_prompt_ends_its_turn_failed_and_is_kept_raw() {
    for response in [
        r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":"done"}"#,
        r#"{"jsonrpc":"2.0","id":1,"error":"boom"}"#,
    ] {
        let mut mapper = Mapper::new(Answerer::Recording);
        let bodies = frames(
            &mut mapper,
            &[(Side::Pluto, PROMPT), (Side::Engine, response)],
        );
        assert_eq!(
            kinds(&bodies),
            [
                "turn.start",
                "message.user",
                "engine.raw",
                "error",
                "turn.end"
            ],
            "{response}"
        );
        assert!(kept_raw(&bodies, response));
        assert_eq!(errors_of(&bodies), [RESPONSE_MALFORMED.name()]);
        assert!(matches!(&bodies[4], Body::TurnEnd(end) if end.outcome == TurnOutcome::Failed));
    }
}

#[test]
fn an_unreadable_answer_keeps_its_request_waiting() {
    let permission = r#"{"jsonrpc":"2.0","id":0,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"t1","kind":"execute"},"options":[{"optionId":"yes","kind":"allow_once"}]}}"#;
    let garbled = r#"{"jsonrpc":"2.0","id":0,"result":{"outcome":7}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (Side::Engine, permission),
            (Side::Pluto, garbled),
            (
                Side::Pluto,
                r#"{"jsonrpc":"2.0","id":0,"result":{"outcome":{"outcome":"selected","optionId":"yes"}}}"#,
            ),
        ],
    );
    assert!(kept_raw(&bodies, garbled));
    let decisions: Vec<&str> = bodies
        .iter()
        .filter_map(|body| match body {
            Body::ApprovalAnswer(answer) => Some(answer.decision.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(decisions, ["accept"]);
}

#[test]
fn a_chunk_no_kind_holds_ends_the_block_and_keeps_its_place() {
    let image = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"image","data":"AAAA","mimeType":"image/png"}}}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (Side::Engine, &chunk("agent_message_chunk", "before ")),
            (Side::Engine, image),
            (Side::Engine, &chunk("agent_message_chunk", "after")),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}"#,
            ),
        ],
    );
    assert_eq!(
        kinds(&bodies),
        [
            "turn.start",
            "message.user",
            "model.block",
            "engine.raw",
            "model.block",
            "turn.end"
        ]
    );
    let texts: Vec<&str> = bodies
        .iter()
        .filter_map(|body| match body {
            Body::ModelBlock(model) => match &model.block {
                Block::Text { text } => text.inline(),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["before ", "after"]);
    assert!(kept_raw(&bodies, image));
}

#[test]
fn details_a_line_cannot_hold_keep_the_frame_raw() {
    let update = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","rawOutput":{"exit_code":0,"stdout":"cut \ud83d"}}}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"c1","title":"Run ls","kind":"execute","status":"pending","rawInput":{"command":"ls"}}}}"#,
            ),
            (Side::Engine, update),
        ],
    );
    let details = bodies.iter().find_map(|body| match body {
        Body::ActionReported(action) => Some(action.details.clone()),
        _ => None,
    });
    assert_eq!(details, Some(None));
    assert!(kept_raw(&bodies, update), "the raw output is not lost");
}

#[test]
fn a_tool_is_named_by_its_kind_and_its_title_kept_in_its_details() {
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"c1","title":"Run ls","kind":"execute","rawInput":{"command":"ls"}}}}"#,
            ),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"c2","title":"think"}}}"#,
            ),
            (
                Side::Engine,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","title":"Ran ls"}}}"#,
            ),
        ],
    );
    let blocks: Vec<&str> = bodies
        .iter()
        .filter_map(|body| match body {
            Body::ModelBlock(model) => match &model.block {
                Block::ToolUse { name, .. } => Some(name.as_str()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(blocks, ["execute", "other"]);
    let reported = bodies
        .iter()
        .find_map(|body| match body {
            Body::ActionReported(action) => Some(action),
            _ => None,
        })
        .expect("the call is reported");
    assert_eq!(reported.name, "execute");
    let details = reported.details.as_ref().expect("details");
    let details: Value = serde_json::from_str(details.inline().expect("inline").get()).unwrap();
    assert_eq!(details["title"], "Ran ls");
}

#[test]
fn a_response_signature_keeps_the_frame_raw() {
    let completed = r#"{"jsonrpc":"2.0","method":"_x.ai/session_notification","params":{"sessionId":"s","update":{"sessionUpdate":"response_completed","usage":{"input_tokens":3},"signature":"opaque"}}}"#;
    let plain = r#"{"jsonrpc":"2.0","method":"_x.ai/session_notification","params":{"sessionId":"s","update":{"sessionUpdate":"response_completed","usage":{"input_tokens":4}}}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (Side::Engine, completed),
            (Side::Engine, plain),
        ],
    );
    assert!(kept_raw(&bodies, completed), "its signature is not lost");
    assert!(!kept_raw(&bodies, plain));
    let reports = bodies
        .iter()
        .filter(|body| matches!(body, Body::ModelReported(_)))
        .count();
    assert_eq!(reports, 2);
}

/// The codes of the `error` bodies.
fn errors_of(bodies: &[Body]) -> Vec<&str> {
    bodies
        .iter()
        .filter_map(|body| match body {
            Body::Error(error) => Some(error.code.as_str()),
            _ => None,
        })
        .collect()
}

// The closing review's findings, each with the frames that showed it.

#[test]
fn the_converted_logs_written_and_read_back_give_their_references() {
    GROK.assert_written_logs_give_their_references();
}

/// An ACP edit reported completed at once, its diff's new text `length` bytes long.
fn edit(length: usize) -> String {
    let text = "y".repeat(length);
    format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{{"sessionUpdate":"tool_call","toolCallId":"e1","title":"Edit big.txt","kind":"edit","status":"completed","rawInput":{{"path":"/w/big.txt"}},"content":[{{"type":"diff","path":"/w/big.txt","oldText":"x","newText":"{text}"}}]}}}}}}"#
    )
}

#[test]
fn a_long_edit_is_a_blob_and_its_entry_is_written() {
    for length in [40_000, 1_100_000] {
        let update = edit(length);
        let mut mapper = Mapper::new(Answerer::Recording);
        let mut made = Vec::new();
        for (index, (from, json)) in [(Side::Pluto, PROMPT), (Side::Engine, update.as_str())]
            .into_iter()
            .enumerate()
        {
            let mapped = mapper.frame(Frame {
                from,
                json,
                at: UnixMillis(index as i64),
            });
            made.extend(mapped.entries);
        }
        let reported = made
            .iter()
            .find(|made| matches!(made.body, Body::ActionReported(_)))
            .expect("the call is reported");
        let Body::ActionReported(action) = &reported.body else {
            unreachable!()
        };
        let Some(JsonContent::Blob(details)) = &action.details else {
            panic!("{length}: the details are a blob");
        };
        assert!(
            reported
                .blobs
                .iter()
                .any(|blob| blob.reference.blob == details.blob),
            "{length}: its blob goes with it"
        );
        for (seq, made) in made.iter().enumerate() {
            let entry = Entry::new(seq as u64 + 1, made.at, made.body.clone());
            assert!(
                entry.encode().is_ok(),
                "{length}: {} is written",
                entry.kind()
            );
        }
    }
}

#[test]
fn only_end_turn_completes_a_turn_another_stop_reason_fails_it_under_its_own_code() {
    for (reason, outcome) in [
        ("end_turn", TurnOutcome::Completed),
        ("cancelled", TurnOutcome::Cancelled),
        ("max_tokens", TurnOutcome::Failed),
        ("max_turn_requests", TurnOutcome::Failed),
        ("refusal", TurnOutcome::Failed),
        ("brand_new_reason", TurnOutcome::Failed),
    ] {
        let response =
            format!(r#"{{"jsonrpc":"2.0","id":1,"result":{{"stopReason":"{reason}"}}}}"#);
        let mut mapper = Mapper::new(Answerer::Recording);
        let bodies = frames(
            &mut mapper,
            &[
                (Side::Pluto, PROMPT),
                (Side::Engine, &chunk("agent_message_chunk", "half an ans")),
                (Side::Engine, &response),
            ],
        );
        let end = bodies.iter().find_map(|body| match body {
            Body::TurnEnd(end) => Some(end.outcome),
            _ => None,
        });
        assert_eq!(end, Some(outcome), "{reason}");
        let failed = outcome == TurnOutcome::Failed;
        assert_eq!(
            errors_of(&bodies),
            if failed { vec![reason] } else { vec![] },
            "{reason}"
        );
        assert_eq!(
            kept_raw(&bodies, &response),
            failed,
            "{reason}: the response kept raw"
        );
    }
}

#[test]
fn a_tool_call_sent_again_after_its_report_is_kept_raw_not_a_second_call() {
    let call = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"c1","kind":"execute","status":"completed","rawInput":{"command":"ls"}}}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (Side::Pluto, PROMPT),
            (Side::Engine, call),
            (Side::Engine, call),
        ],
    );
    let tool_uses = bodies
        .iter()
        .filter(|body| {
            matches!(
                body,
                Body::ModelBlock(ModelBlock {
                    block: Block::ToolUse { .. },
                    ..
                })
            )
        })
        .count();
    let reports = bodies
        .iter()
        .filter(|body| matches!(body, Body::ActionReported(_)))
        .count();
    assert_eq!((tool_uses, reports), (1, 1), "one call, logged once");
    assert!(
        bodies.iter().any(|body| matches!(body, Body::EngineRaw(_))),
        "the second frame is kept raw"
    );
}

#[test]
fn a_reported_tool_leaves_the_map_and_the_open_ones_are_bounded() {
    let call = |n: usize| {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{{"sessionUpdate":"tool_call","toolCallId":"c{n}","kind":"execute"}}}}}}"#
        )
    };
    let done = |n: usize| {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{{"sessionUpdate":"tool_call_update","toolCallId":"c{n}","status":"completed"}}}}}}"#
        )
    };
    let calls: Vec<String> = (0..=OPEN_TOOLS).map(call).collect();
    let mut frames_in: Vec<(Side, &str)> = vec![(Side::Pluto, PROMPT)];
    frames_in.extend(calls.iter().map(|json| (Side::Engine, json.as_str())));
    let (first, last) = (done(0), done(OPEN_TOOLS));
    frames_in.push((Side::Engine, &first));
    frames_in.push((Side::Engine, &last));
    frames_in.push((Side::Engine, &last));
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(&mut mapper, &frames_in);
    let reported: Vec<&str> = bodies
        .iter()
        .filter_map(|body| match body {
            Body::ActionReported(action) => action.id.as_deref(),
            _ => None,
        })
        .collect();
    let last_id = format!("c{OPEN_TOOLS}");
    assert_eq!(
        reported,
        [last_id.as_str()],
        "the oldest open call left the map"
    );
    assert!(
        kept_raw(&bodies, &first),
        "the evicted call's update is kept raw"
    );
}
