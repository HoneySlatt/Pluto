//! The thread projected into Stage 1's reference format, `pluto-thread-reference` version 1
//! (docs/adr/0025-agents-sessions-recorded-and-replayed.md).
//!
//! Stage 1 kept, beside each recording of an agent's session, its reference: the thread a person
//! saw in T3 Code, as the fork's harness wrote it (`threadView` in
//! `crates/pluto-recording/fork-harness/harness.ts`). This module gives the same document from a
//! log's [`Thread`], so that a converted recording is checked against the reference its live run
//! wrote. It follows `threadView`'s rules: per session, per turn, its items in order; no reasoning;
//! ids named by their order of first appearance, per kind (`thread-1`, `tool-1`, `question-1`); a
//! tool its stopped turn cut short shown as `stopped`, without output or details.
//!
//! What only an engine knows, how T3's adapter for it showed a tool (its title, its input and
//! details as T3 shaped them), a prompt T3 wrapped, and a status's spelling, comes from the
//! engine's crate through [`Shape`]. The projection never reads blobs: a blob's text is shown as
//! its reference, `[blob sha256-…]`.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use pluto_log::content::Content;
use pluto_log::kinds::{From, Origin, TurnOutcome, UserPart};
use pluto_log::view::{Item, Thread, Tool, Turn};

/// The format's name, in every reference.
pub const FORMAT: &str = "pluto-thread-reference";

/// The format's version.
pub const VERSION: u32 = 1;

/// A tool as T3's adapter showed it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolShape {
    /// Its name or title.
    pub name: String,
    /// Its input, as T3 shaped it.
    pub input: Value,
    /// Its output, as T3 shaped it.
    pub output: Option<String>,
    /// Its details by type, as T3 shaped them; `null` for tools without.
    pub details: Value,
}

/// What a reference shows as T3's adapter for one engine showed it.
pub trait Shape {
    /// The tool as T3 showed it, or `None` for a tool T3 did not show as one, such as a question
    /// whose card took its place.
    fn tool(&self, tool: &Tool) -> Option<ToolShape>;

    /// The prompt as the person typed it, from what the engine received; `None` for a turn without
    /// one. By default the text parts, joined by line feeds.
    fn prompt(&self, parts: &[UserPart]) -> Option<String> {
        let texts: Vec<String> = parts
            .iter()
            .filter_map(|part| match part {
                UserPart::Text { text } => Some(content_text(text)),
                UserPart::Image { .. } => None,
            })
            .collect();
        (!texts.is_empty()).then(|| texts.join("\n"))
    }

    /// A tool's status as T3 spelled it; `None` while no result came. By default Pluto's own
    /// spelling, and `inProgress` for a tool still running.
    fn status(&self, status: Option<&str>) -> String {
        status.unwrap_or("inProgress").to_owned()
    }
}

/// The text of `content`, or its blob's reference: the projection reads no blob.
pub fn content_text(content: &Content) -> String {
    match content {
        Content::Inline(text) => text.clone(),
        Content::Blob(blob) => format!("[blob {}]", blob.blob),
    }
}

/// The reference document of `thread`, as `pluto-thread-reference` version 1 writes it. The agent
/// and the scenario come from a converted log's origin, `<agent>/<scenario>`; another origin gives
/// `null` for both.
pub fn reference(thread: &Thread, shape: &dyn Shape) -> Value {
    let (agent, scenario) = match &thread.origin {
        Some(Origin::Converted { name, .. }) => match name.split_once('/') {
            Some((agent, scenario)) => (json!(agent), json!(scenario)),
            None => (json!(name), Value::Null),
        },
        _ => (Value::Null, Value::Null),
    };
    let mut ids = IdNames::default();
    let mut ordinal = 0;
    let sessions: Vec<Value> = thread
        .sessions
        .iter()
        .enumerate()
        .map(|(index, session)| {
            let native = session
                .engine_session
                .as_ref()
                .map_or(Value::Null, |id| json!(ids.name("thread", id)));
            let turns: Vec<Value> = session
                .turns
                .iter()
                .map(|turn| {
                    ordinal += 1;
                    view_turn(ordinal, turn, shape, &mut ids)
                })
                .collect();
            json!({
                "session": index + 1,
                "resumed": session.resumed,
                "nativeThread": native,
                "turns": turns,
            })
        })
        .collect();
    json!({
        "format": FORMAT,
        "version": VERSION,
        "thread": {
            "agent": agent,
            "scenario": scenario,
            "sessions": sessions,
        },
    })
}

/// Names ids by their order of first appearance, per kind, as `threadView`'s `IdNames` does.
#[derive(Default)]
struct IdNames {
    names: BTreeMap<(&'static str, String), String>,
    counts: BTreeMap<&'static str, usize>,
}

impl IdNames {
    fn name(&mut self, kind: &'static str, id: &str) -> String {
        if let Some(known) = self.names.get(&(kind, id.to_owned())) {
            return known.clone();
        }
        let count = self.counts.entry(kind).or_insert(0);
        *count += 1;
        let name = format!("{kind}-{count}");
        self.names.insert((kind, id.to_owned()), name.clone());
        name
    }
}

/// Turn outcomes after which a tool that did not complete was stopped by the person.
const STOPPED_OUTCOMES: [&str; 2] = ["interrupted", "cancelled"];
/// What a tool that did not complete may end as, once its turn is stopped.
const STOPPED_TOOL_STATUSES: [&str; 3] = ["failed", "cancelled", "interrupted"];

fn outcome_name(outcome: Option<TurnOutcome>) -> &'static str {
    match outcome {
        Some(TurnOutcome::Completed) => "completed",
        Some(TurnOutcome::Interrupted) => "interrupted",
        Some(TurnOutcome::Cancelled) => "cancelled",
        Some(TurnOutcome::Failed) => "failed",
        None => "unfinished",
    }
}

/// The tool's own id, or the seq that keys it when the engine gave none.
fn native_id(tool: &Tool) -> String {
    tool.id.clone().unwrap_or_else(|| tool.key.to_string())
}

fn view_turn(ordinal: usize, turn: &Turn, shape: &dyn Shape, ids: &mut IdNames) -> Value {
    let outcome = outcome_name(turn.outcome);
    let stopped = STOPPED_OUTCOMES.contains(&outcome);
    let items: Vec<Value> = turn
        .items
        .iter()
        .filter_map(|item| view_item(item, turn, shape, ids, stopped))
        .collect();
    json!({
        "turn": ordinal,
        "from": match turn.from {
            From::Person => "user",
            From::Agent => "agent",
        },
        "prompt": shape.prompt(&turn.prompt),
        "outcome": outcome,
        "items": items,
    })
}

fn view_item(
    item: &Item,
    turn: &Turn,
    shape: &dyn Shape,
    ids: &mut IdNames,
    stopped: bool,
) -> Option<Value> {
    match item {
        Item::Text { text, .. } => {
            let text = content_text(text);
            (!text.trim().is_empty()).then(|| json!({ "kind": "assistant", "text": text }))
        }
        Item::Reasoning { .. } => None,
        Item::Tool(tool) => {
            let shaped = shape.tool(tool)?;
            let status = shape.status(tool.status.as_deref());
            let (status, output, details) =
                if stopped && STOPPED_TOOL_STATUSES.contains(&status.as_str()) {
                    ("stopped".to_owned(), None, Value::Null)
                } else {
                    (status, shaped.output, shaped.details)
                };
            Some(json!({
                "kind": "tool",
                "id": ids.name("tool", &native_id(tool)),
                "name": shaped.name,
                "input": shaped.input,
                "status": status,
                "output": output,
                "details": details,
            }))
        }
        // T3's Claude and Grok adapters report neither an approval's decision nor a question's
        // answers: their requests stay pending (`scenarios.ts`'s header). A reference of version 1
        // shows them so, whatever answer the log holds.
        Item::Approval { request, tool, .. } => {
            let tool_call = tool
                .and_then(|key| {
                    turn.items.iter().find_map(|other| match other {
                        Item::Tool(found) if found.key == key && found.id.is_some() => {
                            Some(native_id(found))
                        }
                        _ => None,
                    })
                })
                .map_or(Value::Null, |id| json!(ids.name("tool", &id)));
            Some(json!({
                "kind": "approval",
                "request": request,
                "toolCall": tool_call,
                "status": "pending",
                "answer": null,
            }))
        }
        Item::Question { questions, .. } => {
            let questions: Vec<Value> = questions
                .iter()
                .map(|question| {
                    json!({
                        "id": ids.name("question", &question.id),
                        "question": content_text(&question.text),
                        "options": question.options,
                    })
                })
                .collect();
            Some(json!({
                "kind": "question",
                "questions": questions,
                "status": "pending",
                "answer": null,
            }))
        }
        // `threadView` shows any other item as a notice of its type, with its message.
        Item::Error { message, .. } => Some(json!({
            "kind": "notice",
            "type": "error",
            "text": message.as_ref().map(content_text),
        })),
        Item::Unknown { kind, .. } => Some(json!({ "kind": "notice", "type": kind, "text": null })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pluto_base::id::SessionId;
    use pluto_base::time::UnixMillis;
    use pluto_log::content::Digest;
    use pluto_log::entry::{Body, Entry};
    use pluto_log::kinds::*;

    /// A shape that shows every tool under its own name, its input as text.
    struct Plain;

    impl Shape for Plain {
        fn tool(&self, tool: &Tool) -> Option<ToolShape> {
            (tool.name != "hidden").then(|| ToolShape {
                name: tool.name.clone(),
                input: json!(content_text(&tool.input)),
                output: tool.output.as_ref().map(content_text),
                details: Value::Null,
            })
        }
    }

    fn entries(bodies: Vec<(Body, &[(&str, u64)])>) -> Vec<Entry> {
        bodies
            .into_iter()
            .enumerate()
            .map(|(index, (body, refs))| {
                let mut entry = Entry::new(index as u64 + 1, UnixMillis(0), body);
                for (name, seq) in refs {
                    entry = entry.with_ref(name, *seq);
                }
                entry
            })
            .collect()
    }

    fn start() -> Body {
        Body::SessionStart(SessionStart {
            session: SessionId::from_parts(0, [0; 10]),
            origin: Origin::Converted {
                recording: Digest::of(b""),
                name: "claude/approval".into(),
            },
            parent: None,
            engine: Engine {
                name: "claude".into(),
                cli: None,
            },
            workspace: None,
            model: None,
            profile: None,
        })
    }

    fn tool_use(id: &str, name: &str) -> Body {
        Body::ModelBlock(ModelBlock {
            index: 0,
            block: Block::ToolUse {
                id: Some(id.into()),
                name: name.into(),
                input: Content::Inline("{}".into()),
            },
            partial: false,
        })
    }

    fn reported(id: &str, name: &str, status: &str) -> Body {
        Body::ActionReported(ActionReported {
            id: Some(id.into()),
            name: name.into(),
            input: Content::Inline("{}".into()),
            status: status.into(),
            output: Some(Content::Inline("out".into())),
            details: None,
        })
    }

    #[test]
    fn ids_are_named_by_first_appearance_and_reasoning_and_hidden_tools_are_left_out() {
        let log = entries(vec![
            (start(), &[]),
            (
                Body::EngineSession(EngineSession {
                    id: "native".into(),
                }),
                &[],
            ),
            (Body::TurnStart(TurnStart { from: From::Person }), &[]),
            (
                Body::MessageUser(MessageUser {
                    parts: vec![UserPart::Text {
                        text: Content::Inline("hello".into()),
                    }],
                }),
                &[],
            ),
            (
                Body::ModelBlock(ModelBlock {
                    index: 0,
                    block: Block::Reasoning {
                        text: Content::Inline("thinking".into()),
                        signature: None,
                    },
                    partial: false,
                }),
                &[],
            ),
            (tool_use("hidden-id", "hidden"), &[]),
            (tool_use("b", "Second"), &[]),
            (tool_use("a", "First"), &[]),
            (
                Body::ApprovalRequest(ApprovalRequest {
                    request: "command".into(),
                    action: None,
                    detail: None,
                }),
                &[("block", 8)],
            ),
            (
                Body::ApprovalAnswer(ApprovalAnswer {
                    decision: "accept".into(),
                    by: Answerer::Recording,
                }),
                &[("request", 9)],
            ),
            (reported("a", "First", "completed"), &[("block", 8)]),
            (
                Body::TurnEnd(TurnEnd {
                    outcome: TurnOutcome::Completed,
                }),
                &[("turn", 3)],
            ),
        ]);
        let document = reference(&Thread::of(&log), &Plain);
        assert_eq!(
            document,
            json!({
                "format": "pluto-thread-reference",
                "version": 1,
                "thread": {
                    "agent": "claude",
                    "scenario": "approval",
                    "sessions": [{
                        "session": 1,
                        "resumed": false,
                        "nativeThread": "thread-1",
                        "turns": [{
                            "turn": 1,
                            "from": "user",
                            "prompt": "hello",
                            "outcome": "completed",
                            "items": [
                                {"kind": "tool", "id": "tool-1", "name": "Second", "input": "{}",
                                 "status": "inProgress", "output": null, "details": null},
                                {"kind": "tool", "id": "tool-2", "name": "First", "input": "{}",
                                 "status": "completed", "output": "out", "details": null},
                                {"kind": "approval", "request": "command", "toolCall": "tool-2",
                                 "status": "pending", "answer": null},
                            ],
                        }],
                    }],
                },
            })
        );
    }

    #[test]
    fn a_stopped_turn_shows_its_cut_tools_as_stopped() {
        let log = entries(vec![
            (start(), &[]),
            (Body::TurnStart(TurnStart { from: From::Agent }), &[]),
            (tool_use("x", "Cut"), &[]),
            (reported("x", "Cut", "failed"), &[("block", 3)]),
            (tool_use("y", "Done"), &[]),
            (reported("y", "Done", "completed"), &[("block", 5)]),
            (
                Body::TurnEnd(TurnEnd {
                    outcome: TurnOutcome::Interrupted,
                }),
                &[("turn", 2)],
            ),
        ]);
        let document = reference(&Thread::of(&log), &Plain);
        let turn = &document["thread"]["sessions"][0]["turns"][0];
        assert_eq!(turn["from"], "agent");
        assert_eq!(turn["prompt"], Value::Null);
        assert_eq!(turn["outcome"], "interrupted");
        assert_eq!(turn["items"][0]["status"], "stopped");
        assert_eq!(turn["items"][0]["output"], Value::Null);
        assert_eq!(turn["items"][1]["status"], "completed");
        assert_eq!(turn["items"][1]["output"], "out");
    }

    #[test]
    fn a_blob_is_shown_by_its_reference_and_never_read() {
        let mut blobs = Vec::new();
        let long = Content::text(
            "x".repeat(pluto_log::content::BLOB_THRESHOLD + 1),
            &mut blobs,
        );
        let shown = content_text(&long);
        assert!(shown.starts_with("[blob sha256-"), "{shown}");
    }
}
