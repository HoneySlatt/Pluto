//! Stage 1's recordings of Claude Code, converted into logs and checked against their references
//! (docs/adr/0025-agents-sessions-recorded-and-replayed.md, docs/adr/0076-the-session-logs-format.md).

#[path = "support/recordings.rs"]
mod recordings;
#[path = "support/scenarios.rs"]
mod scenarios;
#[path = "support/t3.rs"]
mod t3;

use pluto_base::time::UnixMillis;
use pluto_engine::map::Made;
use pluto_engine::map::{Dropped, Fate, Frame, Mapper as _};
use pluto_engine::reference::reference;
use pluto_engine::{RECORDING_LINE_MALFORMED, RECORDING_REFUSED};
use pluto_engine_claude::FRAME_MALFORMED;
use pluto_engine_claude::convert::convert;
use pluto_engine_claude::map::{Mapper, OPEN_TOOLS};
use pluto_log::content::{BLOB_THRESHOLD, Content, Digest, JsonContent};
use pluto_log::entry::{Body, Entry};
use pluto_log::kinds::{Answerer, Block, Side, TurnOutcome};
use pluto_log::view::Thread;
use serde_json::Value;

use recordings::{Answers, Engine, errors, frames, kept_raw, kinds, read, recording, round_trip};

const CLAUDE: Engine = Engine {
    agent: "claude",
    engine: "claude",
    root: env!("CARGO_MANIFEST_DIR"),
    recorded: "../pluto-recording/recordings/claude",
    synthetic: "../pluto-recording/fork-harness/synthetic/claude",
    scenarios: &["turn", "approval", "question", "interrupt", "resume"],
    references: "tests/synthetic",
    convert,
    shape: &t3::T3,
    may_drop,
};

/// Claude Code's mapping drops only streamed pieces: `content_block_*` stream events.
fn may_drop(json: &Value, reason: Dropped, _loading: bool) -> bool {
    let event = json["event"]["type"].as_str().unwrap_or_default();
    reason == Dropped::StreamedPiece
        && json["type"] == "stream_event"
        && event.starts_with("content_block_")
}

// 1. The real recording.

#[test]
fn the_real_recording_converts_to_its_reference() {
    let real = CLAUDE.real("turn");
    CLAUDE.assert_matches(&real, &real.with_extension("thread.json"));
}

// 2. The synthetic recordings, each against its hand-written reference.

#[test]
fn synthetic_turn_converts_to_its_reference() {
    CLAUDE.assert_matches(
        &CLAUDE.synthetic("turn"),
        &CLAUDE.synthetic_reference("turn"),
    );
}

#[test]
fn synthetic_approval_converts_to_its_reference() {
    CLAUDE.assert_matches(
        &CLAUDE.synthetic("approval"),
        &CLAUDE.synthetic_reference("approval"),
    );
}

#[test]
fn synthetic_question_converts_to_its_reference() {
    CLAUDE.assert_matches(
        &CLAUDE.synthetic("question"),
        &CLAUDE.synthetic_reference("question"),
    );
}

#[test]
fn synthetic_interrupt_converts_to_its_reference() {
    CLAUDE.assert_matches(
        &CLAUDE.synthetic("interrupt"),
        &CLAUDE.synthetic_reference("interrupt"),
    );
}

#[test]
fn synthetic_resume_converts_to_its_reference() {
    CLAUDE.assert_matches(
        &CLAUDE.synthetic("resume"),
        &CLAUDE.synthetic_reference("resume"),
    );
}

// 3. The scenarios' assertions.

#[test]
fn each_scenarios_assertions_hold_on_every_recording_of_it() {
    for (scenario, recording, _) in CLAUDE.recordings() {
        scenarios::assert_holds(&scenario, &CLAUDE.projected(&recording));
    }
}

// 4. Every frame accounted for.

#[test]
fn no_frame_is_left_unaccounted() {
    CLAUDE.assert_frames_accounted();
}

// 5. Every converted log is a valid log of converted origin, with the recording's answers.

#[test]
fn every_converted_log_is_whole_and_of_converted_origin() {
    CLAUDE.assert_logs_valid();
}

#[test]
fn the_recordings_answers_are_written_as_the_recordings() {
    CLAUDE.assert_answers(|scenario| match scenario {
        "approval" | "interrupt" => Answers {
            approvals: &["accept"],
            questions: &[],
        },
        "question" => Answers {
            approvals: &[],
            questions: &[&[("Which colour do you prefer?", "red")]],
        },
        _ => Answers {
            approvals: &[],
            questions: &[],
        },
    });
}

#[test]
fn log_sizes() {
    CLAUDE.print_sizes();
}

// 6. Malformed, unknown and truncated input.

const HEADER: &str = r#"{"format":"pluto-agent-recording","version":1,"agent":"claude","protocol":"claude-stream-json","recorded_on":"2026-11-11","scenario":"edge","meta":{}}"#;

#[test]
fn a_frame_that_is_not_json_becomes_an_error_and_is_kept_raw() {
    let mut mapper = Mapper::new(Answerer::Recording);
    let mapped = mapper.frame(Frame {
        from: Side::Engine,
        json: "{\"type\":\"assistant\",",
        at: UnixMillis(1),
    });
    assert_eq!(mapped.fate, Fate::Raw);
    assert!(
        matches!(&mapped.entries[0].body, Body::Error(error) if error.code == FRAME_MALFORMED.name())
    );
    assert!(
        matches!(&mapped.entries[1].body, Body::EngineRaw(raw) if raw.event == Content::Inline("{\"type\":\"assistant\",".into()))
    );

    // In a recording, a line on the agent's pipe that was not JSON.
    let bytes = recording(
        HEADER,
        &[
            r#"{"kind":"spawn","process":0,"t_ms":0,"argv":["claude"]}"#,
            r#"{"kind":"line","process":0,"t_ms":3,"from":"agent","text":"Segmentation fault"}"#,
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
        r#"{"type":"brand_new","x":[1,2.50]}"#,
        r#"[1,2]"#,
        r#""text""#,
        r#"{"no_type":true}"#,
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
        assert_eq!(raw.from, Side::Engine);
        assert_eq!(
            raw.event,
            Content::Inline(json.to_owned()),
            "kept as a string"
        );
    }
}

#[test]
fn a_truncated_recording_converts_what_it_holds() {
    let bytes = read(&CLAUDE.real("turn"));
    // Cut inside the last frame's line: the torn line becomes an error, the rest converts.
    let cut = &bytes[..bytes.len() - 40];
    let converted = convert(cut).unwrap();
    let entries = round_trip(&converted.entries);
    assert_eq!(errors(&entries), [RECORDING_LINE_MALFORMED.name()]);

    // Cut at a line's end in the middle of the answer: the open block is written partial, and
    // the turn has no end.
    let text = std::str::from_utf8(&read(&CLAUDE.synthetic("turn")))
        .unwrap()
        .to_owned();
    let kept: Vec<&str> = text.lines().take(10).collect();
    let converted = convert(kept.join("\n").as_bytes()).unwrap();
    let entries = round_trip(&converted.entries);
    let partial = entries.iter().find_map(|entry| match &entry.body {
        Body::ModelBlock(block) => Some(block.clone()),
        _ => None,
    });
    let partial = partial.expect("the open block is written");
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

    // Nothing but the header, and an empty file.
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
            r#"{"kind":"spawn","process":0,"t_ms":0,"argv":["claude","--model","claude-haiku-5-5"]}"#,
            r#"not a record"#,
            r#"{"kind":"teleport","process":0,"t_ms":1}"#,
            r#"{"kind":"frame","process":0,"t_ms":2,"from":"nobody","json":{}}"#,
            r#"{"kind":"frame","process":0,"t_ms":3,"from":"client","json":{"type":"user","message":{"role":"user","content":"hi"}}}"#,
        ],
    );
    let converted = convert(&bytes).unwrap();
    let entries = round_trip(&converted.entries);
    assert_eq!(errors(&entries).len(), 3);
    let Body::SessionStart(start) = &entries[0].body else {
        panic!("session.start first");
    };
    assert_eq!(start.model.as_deref(), Some("claude-haiku-5-5"));
    assert!(
        entries
            .iter()
            .any(|entry| matches!(entry.body, Body::MessageUser(_)))
    );
}

#[test]
fn a_file_that_is_not_a_recording_of_claude_code_is_refused_plainly() {
    for (bytes, says) in [
        (&b""[..], "empty"),
        (b"\xff\xfe", "UTF-8"),
        (br#"{"format":"asciicast","version":1}"#, "asciicast"),
        (
            br#"{"format":"pluto-agent-recording","version":2,"protocol":"claude-stream-json","scenario":"x"}"#,
            "version 2",
        ),
        (
            br#"{"format":"pluto-agent-recording","version":1,"protocol":"acp-json-rpc","scenario":"x"}"#,
            "acp-json-rpc",
        ),
    ] {
        let error = convert(bytes).unwrap_err();
        assert_eq!(error.code(), RECORDING_REFUSED);
        let text = error.to_string();
        assert!(text.contains(says), "{text}");
        // The refusal names who speaks the protocol, and leaves no placeholder unfilled.
        assert!(
            text.starts_with("the file is not a recording of Claude Code that this Pluto reads: "),
            "{text}"
        );
        assert!(!text.contains('{'), "{text}");
    }
}

// The mapping's own rules, beyond what the recordings hold.

#[test]
fn an_interrupt_writes_the_streamed_block_partial() {
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (
                Side::Pluto,
                r#"{"type":"user","message":{"role":"user","content":"count"}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1","model":"x","usage":{"input_tokens":3,"output_tokens":1}}}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"one, two"}}}"#,
            ),
            (
                Side::Pluto,
                r#"{"type":"control_request","request_id":"r","request":{"subtype":"interrupt"}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#,
            ),
        ],
    );
    assert_eq!(
        kinds(&bodies),
        [
            "turn.start",
            "message.user",
            "model.block",
            "model.reported",
            "engine.raw",
            "turn.end"
        ]
    );
    let Body::ModelBlock(block) = &bodies[2] else {
        panic!("model.block");
    };
    assert!(block.partial);
    assert_eq!(
        block.block,
        Block::Text {
            text: Content::Inline("one, two".into())
        }
    );
    let Body::TurnEnd(end) = &bodies[5] else {
        panic!("turn.end");
    };
    assert_eq!(end.outcome, TurnOutcome::Interrupted);
}

#[test]
fn text_over_32_kib_becomes_a_blob() {
    let long = "x".repeat(BLOB_THRESHOLD + 1);
    let assistant = format!(
        r#"{{"type":"assistant","message":{{"id":"m1","content":[{{"type":"text","text":"{long}"}}]}}}}"#
    );
    let mut mapper = Mapper::new(Answerer::Recording);
    let mapped = mapper.frame(Frame {
        from: Side::Engine,
        json: &assistant,
        at: UnixMillis(0),
    });
    let block = mapped
        .entries
        .iter()
        .find(|made| matches!(made.body, Body::ModelBlock(_)))
        .unwrap();
    let Body::ModelBlock(model) = &block.body else {
        unreachable!()
    };
    let Block::Text {
        text: Content::Blob(reference),
    } = &model.block
    else {
        panic!("a blob");
    };
    assert_eq!(reference.blob, Digest::of(long.as_bytes()));
    assert_eq!(block.blobs.len(), 1);
    assert_eq!(block.blobs[0].bytes, long.as_bytes());

    // A frame kept raw whose text is long is a blob too: no line passes its limit.
    let unknown = format!(r#"{{"type":"brand_new","text":"{long}"}}"#);
    let mapped = mapper.frame(Frame {
        from: Side::Engine,
        json: &unknown,
        at: UnixMillis(1),
    });
    let Body::EngineRaw(raw) = &mapped.entries[0].body else {
        panic!("engine.raw");
    };
    assert!(
        matches!(&raw.event, Content::Blob(reference) if reference.blob == Digest::of(unknown.as_bytes()))
    );
}

#[test]
fn a_prompt_sent_while_a_turn_runs_starts_the_next_turn_at_its_end() {
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (
                Side::Pluto,
                r#"{"type":"user","message":{"role":"user","content":"one"}}"#,
            ),
            (
                Side::Pluto,
                r#"{"type":"user","message":{"role":"user","content":"two"}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"result","subtype":"success","is_error":false}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"result","subtype":"success","is_error":false}"#,
            ),
        ],
    );
    assert_eq!(
        kinds(&bodies),
        [
            "turn.start",
            "message.user",
            "engine.raw",
            "turn.end",
            "turn.start",
            "message.user",
            "engine.raw",
            "turn.end"
        ]
    );
}

#[test]
fn a_declined_tool_is_reported_declined() {
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            (
                Side::Pluto,
                r#"{"type":"user","message":{"role":"user","content":"rm"}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"rm -rf x"}}]}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"control_request","request_id":"q1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"rm -rf x"},"tool_use_id":"t1"}}"#,
            ),
            (
                Side::Pluto,
                r#"{"type":"control_response","response":{"subtype":"success","request_id":"q1","response":{"behavior":"deny","message":"no"}}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"denied","is_error":true}]}}"#,
            ),
        ],
    );
    let decision = bodies.iter().find_map(|body| match body {
        Body::ApprovalAnswer(answer) => Some(answer.decision.clone()),
        _ => None,
    });
    assert_eq!(decision.as_deref(), Some("decline"));
    let status = bodies.iter().find_map(|body| match body {
        Body::ActionReported(action) => Some(action.status.clone()),
        _ => None,
    });
    assert_eq!(status.as_deref(), Some("declined"));
}

// The checker's findings, each with the frames that showed it.

const PROMPT: (Side, &str) = (
    Side::Pluto,
    r#"{"type":"user","message":{"role":"user","content":"hi"}}"#,
);

#[test]
fn a_block_of_a_type_no_kind_holds_keeps_its_index_and_is_never_written_twice() {
    let server_tool = r#"{"type":"assistant","message":{"id":"m1","model":"x","content":[{"type":"server_tool_use","id":"s1","name":"web_search","input":{}}]}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            PROMPT,
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1","model":"x","usage":{}}}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"s1","name":"web_search","input":{}}}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"content_block_stop","index":0}}"#,
            ),
            (Side::Engine, server_tool),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"hello"}}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"content_block_stop","index":1}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"assistant","message":{"id":"m1","model":"x","content":[{"type":"text","text":"hello"}]}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"message_stop"}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"result","subtype":"success","is_error":false}"#,
            ),
        ],
    );
    assert_eq!(
        kinds(&bodies),
        [
            "turn.start",
            "message.user",
            "engine.raw",
            "model.block",
            "model.reported",
            "engine.raw",
            "turn.end"
        ]
    );
    assert!(kept_raw(&bodies, server_tool));
    let Body::ModelBlock(block) = &bodies[3] else {
        panic!("model.block");
    };
    assert_eq!(block.index, 1, "the text keeps the index its start gave it");
    assert!(!block.partial);

    // Without streaming, a block no kind holds still takes its place.
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            PROMPT,
            (
                Side::Engine,
                r#"{"type":"assistant","message":{"id":"m2","content":[{"type":"server_tool_use","id":"s1","name":"web_search","input":{}},{"type":"text","text":"found"}]}}"#,
            ),
        ],
    );
    let indices: Vec<u32> = bodies
        .iter()
        .filter_map(|body| match body {
            Body::ModelBlock(block) => Some(block.index),
            _ => None,
        })
        .collect();
    assert_eq!(indices, [1]);
}

#[test]
fn a_block_index_at_its_limit_does_not_overflow() {
    let mut mapper = Mapper::new(Answerer::Recording);
    let mut bodies = frames(
        &mut mapper,
        &[
            PROMPT,
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"content_block_start","index":4294967295,"content_block":{"type":"text","text":"x"}}}"#,
            ),
            (
                Side::Engine,
                r#"{"type":"stream_event","event":{"type":"message_stop"}}"#,
            ),
            (
                Side::Pluto,
                r#"{"type":"control_request","request_id":"r","request":{"subtype":"interrupt"}}"#,
            ),
        ],
    );
    bodies.extend(
        mapper
            .process_ended(UnixMillis(99))
            .into_iter()
            .map(|made| made.body),
    );
    let block = bodies.iter().find_map(|body| match body {
        Body::ModelBlock(block) => Some(block),
        _ => None,
    });
    assert_eq!(block.map(|block| block.index), Some(u32::MAX));
}

#[test]
fn details_a_line_cannot_hold_keep_the_frame_raw() {
    let results = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]},"tool_use_result":{"stdout":"cut \ud83d","stderr":"","interrupted":false}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            PROMPT,
            (
                Side::Engine,
                r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}]}}"#,
            ),
            (Side::Engine, results),
        ],
    );
    let details = bodies.iter().find_map(|body| match body {
        Body::ActionReported(action) => Some(action.details.clone()),
        _ => None,
    });
    assert_eq!(details, Some(None));
    assert!(
        kept_raw(&bodies, results),
        "the structured result is not lost"
    );
}

#[test]
fn several_tool_results_keep_their_frame_raw() {
    let results = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"a"},{"type":"tool_result","tool_use_id":"t2","content":"b"}]},"tool_use_result":{"stdout":"structured","stderr":"","interrupted":false}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            PROMPT,
            (
                Side::Engine,
                r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}},{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"pwd"}}]}}"#,
            ),
            (Side::Engine, results),
        ],
    );
    let reports: Vec<(String, bool)> = bodies
        .iter()
        .filter_map(|body| match body {
            Body::ActionReported(action) => Some((
                action.output.as_ref()?.inline()?.to_owned(),
                action.details.is_some(),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(reports, [("a".to_owned(), false), ("b".to_owned(), false)]);
    assert!(
        kept_raw(&bodies, results),
        "the structured result is not lost"
    );
}

#[test]
fn a_request_or_an_answer_with_more_than_an_entry_holds_keeps_its_frame_raw() {
    let question = r#"{"type":"control_request","request_id":"q1","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Colour?","header":"Colour","options":[{"label":"red","description":"The colour red"}],"multiSelect":false}]},"tool_use_id":"t1"}}"#;
    let plain = r#"{"type":"control_request","request_id":"q2","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"},"permission_suggestions":[{"type":"addRules"}],"tool_use_id":"t2"}}"#;
    let echoed = r#"{"type":"control_response","response":{"subtype":"success","request_id":"q2","response":{"behavior":"allow","updatedInput":{"command":"ls"},"toolUseID":"t2"}}}"#;
    let classified = r#"{"type":"control_response","response":{"subtype":"success","request_id":"q3","response":{"behavior":"allow","updatedInput":{"command":"pwd"},"decisionClassification":"user_temporary"}}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            PROMPT,
            (Side::Engine, question),
            (Side::Engine, plain),
            (Side::Pluto, echoed),
            (
                Side::Engine,
                r#"{"type":"control_request","request_id":"q3","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"pwd"}}}"#,
            ),
            (Side::Pluto, classified),
        ],
    );
    assert!(
        kept_raw(&bodies, question),
        "a question's header and descriptions"
    );
    assert!(!kept_raw(&bodies, plain), "suggestions are safe to drop");
    assert!(
        !kept_raw(&bodies, echoed),
        "the input given back is the one asked"
    );
    assert!(kept_raw(&bodies, classified), "a decision's classification");
}

#[test]
fn a_record_before_the_first_spawn_does_not_make_it_a_resume() {
    let bytes = recording(
        HEADER,
        &[
            r#"{"kind":"line","process":0,"t_ms":0,"from":"stderr","text":"warming up"}"#,
            r#"{"kind":"spawn","process":0,"t_ms":0,"argv":["claude","--model","m"]}"#,
            r#"{"kind":"exit","process":0,"t_ms":5,"code":0}"#,
        ],
    );
    let entries = round_trip(&convert(&bytes).unwrap().entries);
    assert!(
        !entries
            .iter()
            .any(|entry| matches!(entry.body, Body::SessionResume(_))),
        "{entries:?}"
    );
    let Body::SessionStart(start) = &entries[0].body else {
        panic!("session.start first");
    };
    assert_eq!(
        start.model.as_deref(),
        Some("m"),
        "the first spawn names the model"
    );
}

#[test]
fn a_recording_cut_inside_a_character_converts_its_whole_lines() {
    let bytes = read(&CLAUDE.real("turn"));
    let dot = "·".as_bytes();
    let at = bytes
        .windows(dot.len())
        .position(|window| window == dot)
        .expect("the recording holds a character of two bytes");
    let entries = round_trip(&convert(&bytes[..=at]).unwrap().entries);
    assert_eq!(errors(&entries), [RECORDING_LINE_MALFORMED.name()]);
    assert!(
        entries
            .iter()
            .any(|entry| matches!(entry.body, Body::MessageUser(_))),
        "the lines before it are converted"
    );

    // A byte that is not UTF-8 in a middle line loses that line only.
    let mut broken = bytes.clone();
    broken[at] = 0xff;
    let entries = round_trip(&convert(&broken).unwrap().entries);
    assert_eq!(errors(&entries), [RECORDING_LINE_MALFORMED.name()]);
    assert!(
        entries
            .iter()
            .any(|entry| matches!(entry.body, Body::TurnEnd(_))),
        "the lines after it are converted"
    );
}

#[test]
fn a_failure_reported_as_success_has_the_code_error() {
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            PROMPT,
            (
                Side::Engine,
                r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: overloaded"}"#,
            ),
        ],
    );
    let error = bodies.iter().find_map(|body| match body {
        Body::Error(error) => Some(error),
        _ => None,
    });
    assert_eq!(error.map(|error| error.code.as_str()), Some("error"));
    let end = bodies.iter().find_map(|body| match body {
        Body::TurnEnd(end) => Some(end.outcome),
        _ => None,
    });
    assert_eq!(end, Some(TurnOutcome::Failed));
}

// The closing review's findings, each with the frames that showed it.

#[test]
fn the_converted_logs_written_and_read_back_give_their_references() {
    CLAUDE.assert_written_logs_give_their_references();
}

/// Claude Code reading a file `length` bytes long: its result's structured `tool_use_result`
/// holds the file's text.
fn read_file_frames(length: usize) -> Vec<Made> {
    let content = "z".repeat(length);
    let results = format!(
        r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t1","content":"read"}}]}},"tool_use_result":{{"type":"text","file":{{"filePath":"/w/big.txt","content":"{content}"}}}}}}"#
    );
    let mut mapper = Mapper::new(Answerer::Recording);
    let mut made = Vec::new();
    for (index, (from, json)) in [
        PROMPT,
        (
            Side::Engine,
            r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/w/big.txt"}}]}}"#,
        ),
        (Side::Engine, results.as_str()),
    ]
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
    made
}

#[test]
fn a_long_structured_result_is_a_blob_and_its_entry_is_written() {
    for length in [40_000, 1_100_000] {
        let made = read_file_frames(length);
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
fn usage_text_and_a_blocks_own_fields_keep_the_frame_raw() {
    let text_usage = r#"{"type":"assistant","message":{"id":"m1","model":"claude-x","type":"message","role":"assistant","content":[{"type":"text","text":"hi"}],"usage":{"input_tokens":2,"output_tokens":4,"service_tier":"priority","inference_geo":"eu-west","speed":"fast"}}}"#;
    let counts_only = r#"{"type":"assistant","message":{"id":"m2","model":"claude-x","type":"message","role":"assistant","content":[{"type":"text","text":"bye"}],"usage":{"input_tokens":1,"cache_creation":{"ephemeral_1h_input_tokens":3},"output_tokens":1}}}"#;
    let cited = r#"{"type":"assistant","message":{"id":"m3","content":[{"type":"text","text":"Paris is the capital.","citations":[{"type":"web_search_result_location","url":"https://example.org/paris","title":"Paris","cited_text":"Paris is the capital of France"}]}]}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            PROMPT,
            (Side::Engine, text_usage),
            (Side::Engine, counts_only),
            (Side::Engine, cited),
        ],
    );
    assert!(kept_raw(&bodies, text_usage), "the tier, region and speed");
    assert!(!kept_raw(&bodies, counts_only), "counts are carried");
    assert!(kept_raw(&bodies, cited), "the citations");
}

#[test]
fn a_reported_tool_leaves_the_map_and_the_open_ones_are_bounded() {
    let result = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t0","content":"ok"}]}}"#;
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            PROMPT,
            (
                Side::Engine,
                r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t0","name":"Bash","input":{"command":"ls"}}]}}"#,
            ),
            (Side::Engine, result),
            (Side::Engine, result),
        ],
    );
    let reports = bodies
        .iter()
        .filter(|body| matches!(body, Body::ActionReported(_)))
        .count();
    assert_eq!(
        reports, 1,
        "a result for a call already reported is not reported again"
    );
    assert!(kept_raw(&bodies, result));

    // One more open call than the bound: the oldest leaves the map, and its result is kept raw.
    let uses: Vec<String> = (0..=OPEN_TOOLS)
        .map(|n| format!(r#"{{"type":"tool_use","id":"t{n}","name":"Bash","input":{{}}}}"#))
        .collect();
    let assistant = format!(
        r#"{{"type":"assistant","message":{{"id":"m2","content":[{}]}}}}"#,
        uses.join(",")
    );
    let last = format!(
        r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t{OPEN_TOOLS}","content":"ok"}}]}}}}"#
    );
    let mut mapper = Mapper::new(Answerer::Recording);
    let bodies = frames(
        &mut mapper,
        &[
            PROMPT,
            (Side::Engine, &assistant),
            (Side::Engine, result),
            (Side::Engine, &last),
        ],
    );
    let reported: Vec<&str> = bodies
        .iter()
        .filter_map(|body| match body {
            Body::ActionReported(action) => action.id.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(reported, [format!("t{OPEN_TOOLS}").as_str()]);
    assert!(
        kept_raw(&bodies, result),
        "the evicted call's result is kept raw"
    );
}
