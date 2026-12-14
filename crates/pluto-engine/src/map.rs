//! What every engine's mapping takes and gives: frames of the vendor's traffic in, the entries to
//! append out, with what became of each frame
//! (docs/adr/0079-pluto-drives-the-vendors-agents-first.md,
//! docs/adr/0076-the-session-logs-format.md).
//!
//! A vendor's engine runs its own model calls and tools, so its mapping writes the family of
//! effects an engine reports, never an intent. Each frame's [`Fate`] says what became of it, so
//! that a test can show that none was lost.
//!
//! **Nothing a frame says is lost.** Every frame the mapping does not know is kept whole as
//! `engine.raw`, its text a JSON string ([`Made::raw`]); a frame that is not JSON becomes an
//! `error` beside it ([`Made::malformed`]). A frame the mapping maps is kept raw as well whenever
//! one of its fields is carried by no entry ([`carries_all`]), except the fields safe to drop:
//! - ids, uuids, times and durations, and suggestions: their names say so (`id`, `…_id`, `…Id`,
//!   `…ID`, `…uuid`, `…timestamp…`, `…_ms`, `…Ms`, `…suggestions`);
//! - a value that says nothing: `null`, `false`, an empty text or list, an object of nothing but
//!   such fields;
//! - the envelope every frame of its protocol shares (`type`, `jsonrpc`, the session's id);
//! - the metadata of a streamed piece (its counters and timings), whose content the finished
//!   block holds.

use std::collections::BTreeMap;
use std::fmt;

use pluto_base::error::ErrorCode;
use pluto_base::time::UnixMillis;
use pluto_log::content::{Content, NewBlob};
use pluto_log::entry::Body;
use pluto_log::kinds::{
    EngineRaw, EngineSession, ErrorEntry, ErrorSource, From, MessageUser, Quantity, Question, Side,
    TurnStart, UserPart,
};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;
use serde_json::value::RawValue;

/// One frame of the traffic, in the order it passed.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// Who sent it: the engine, or Pluto (in a recording, the client that drove the engine).
    pub from: Side,
    /// Its JSON text, as it passed.
    pub json: &'a str,
    /// When it passed.
    pub at: UnixMillis,
}

/// An entry the mapper made, by its place among all it made, from 0. The writer gives each its
/// seq in that order, and turns a mark into the seq it gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mark(pub u64);

/// An entry to append, before the writer gives it its seq.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// When.
    pub at: UnixMillis,
    /// Its body.
    pub body: Body,
    /// Named links to entries this mapper made before it.
    pub refs: BTreeMap<&'static str, Mark>,
    /// The entry that opened the sub-agent's branch it belongs to, if any.
    pub branch: Option<Mark>,
    /// The blobs its content names, to store before it.
    pub blobs: Vec<NewBlob>,
}

impl Made {
    /// An entry with no refs, no branch and no blobs.
    pub fn new(at: UnixMillis, body: Body) -> Self {
        Self {
            at,
            body,
            refs: BTreeMap::new(),
            branch: None,
            blobs: Vec::new(),
        }
    }

    /// This entry with one more named link, when there is an entry to name.
    pub fn with_ref(mut self, name: &'static str, mark: Option<Mark>) -> Self {
        if let Some(mark) = mark {
            self.refs.insert(name, mark);
        }
        self
    }

    /// This entry in a sub-agent's branch, or in the main thread for `None`.
    pub fn in_branch(mut self, branch: Option<Mark>) -> Self {
        self.branch = branch;
        self
    }

    /// This entry with the blobs its content names.
    pub fn with_blobs(mut self, blobs: Vec<NewBlob>) -> Self {
        self.blobs = blobs;
        self
    }

    /// `engine.raw` for a frame the mapping does not know: its text kept whole, as a JSON string,
    /// a blob when it is long.
    pub fn raw(frame: Frame<'_>) -> Self {
        let mut blobs = Vec::new();
        let event = Content::text(frame.json.to_owned(), &mut blobs);
        let body = Body::EngineRaw(EngineRaw {
            from: frame.from,
            event,
        });
        Self::new(frame.at, body).with_blobs(blobs)
    }

    /// `error` for a frame that is not JSON, under the engine's `code`, whose text takes `{side}`
    /// and `{reason}`. The frame itself is kept by [`Made::raw`].
    pub fn malformed(frame: Frame<'_>, code: ErrorCode, reason: &dyn fmt::Display) -> Self {
        let (side, from) = match frame.from {
            Side::Engine => ("the engine", ErrorSource::Engine),
            Side::Pluto => ("Pluto", ErrorSource::Pluto),
        };
        let message = code.render(&[("side", &side), ("reason", reason)]);
        let mut blobs = Vec::new();
        let body = Body::Error(ErrorEntry {
            code: code.name().to_owned(),
            from,
            message: Some(Content::text(message, &mut blobs)),
        });
        Self::new(frame.at, body).with_blobs(blobs)
    }
}

/// Gives each entry a mapper makes its [`Mark`], in order.
#[derive(Debug, Default)]
struct Marks {
    next: u64,
}

impl Marks {
    /// Appends `made` to `out` and returns its mark.
    fn make(&mut self, out: &mut Vec<Made>, made: Made) -> Mark {
        let mark = Mark(self.next);
        self.next += 1;
        out.push(made);
        mark
    }
}

/// A turn being run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenTurn {
    /// Its `turn.start`, which its `turn.end` names.
    pub mark: Mark,
    /// The request it answers, for a protocol whose turns answer one (ACP's `session/prompt`);
    /// `None` for a turn the agent started, or a protocol without.
    pub request: Option<String>,
    /// A person stopped it: an interrupt or a cancel.
    pub stopped: bool,
}

/// What every mapper keeps: the marks it gave, the engine's session id it wrote, and the turn
/// being run.
#[derive(Debug, Default)]
pub struct MapState {
    marks: Marks,
    engine_session: Option<String>,
    /// The turn being run, if any.
    pub turn: Option<OpenTurn>,
}

impl MapState {
    /// Appends `made` to `out` and returns its mark.
    pub fn make(&mut self, out: &mut Vec<Made>, made: Made) -> Mark {
        self.marks.make(out, made)
    }

    /// Keeps `frame` whole as `engine.raw`.
    pub fn raw(&mut self, out: &mut Vec<Made>, frame: Frame<'_>) -> Fate {
        self.make(out, Made::raw(frame));
        Fate::Raw
    }

    /// Reads `frame` as `T`; a frame that is not `T` is kept raw, with an `error` under the
    /// engine's `code` when it is not JSON at all, and its fate is the error.
    pub fn read<'a, T: Deserialize<'a>>(
        &mut self,
        out: &mut Vec<Made>,
        frame: Frame<'a>,
        code: ErrorCode,
    ) -> Result<T, Fate> {
        serde_json::from_str(frame.json).map_err(|error| {
            if !is_json(frame.json) {
                self.make(out, Made::malformed(frame, code, &error));
            }
            self.raw(out, frame)
        })
    }

    /// Starts a person's turn at `at`: `turn.start` and `message.user`, answering `request`.
    pub fn start_person_turn(
        &mut self,
        out: &mut Vec<Made>,
        at: UnixMillis,
        message: (Vec<UserPart>, Vec<NewBlob>),
        request: Option<String>,
    ) {
        let start = Body::TurnStart(TurnStart { from: From::Person });
        let mark = self.make(out, Made::new(at, start));
        let (parts, blobs) = message;
        let body = Body::MessageUser(MessageUser { parts });
        self.make(out, Made::new(at, body).with_blobs(blobs));
        self.turn = Some(OpenTurn {
            mark,
            request,
            stopped: false,
        });
    }

    /// Writes `engine.session` for the engine's own session id `id`, when it is new or changed
    /// (docs/adr/0076-the-session-logs-format.md); returns whether it wrote it.
    pub fn engine_session(&mut self, out: &mut Vec<Made>, at: UnixMillis, id: String) -> bool {
        if self.engine_session.as_deref() == Some(id.as_str()) {
            return false;
        }
        let body = Body::EngineSession(EngineSession { id: id.clone() });
        self.make(out, Made::new(at, body));
        self.engine_session = Some(id);
        true
    }

    /// Opens a turn the agent started itself, when its content comes while none runs.
    pub fn ensure_turn(&mut self, out: &mut Vec<Made>, at: UnixMillis) {
        if self.turn.is_none() {
            let start = Body::TurnStart(TurnStart { from: From::Agent });
            let mark = self.make(out, Made::new(at, start));
            self.turn = Some(OpenTurn {
                mark,
                request: None,
                stopped: false,
            });
        }
    }
}

/// What became of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// It became entries now.
    Mapped,
    /// Its content goes into an entry written later: a message's usage or stop reason, a chunk of
    /// the open block, a tool call's update before its final status, a prompt queued behind a
    /// running turn, an interrupt or a cancel that ends no block but sets the turn's outcome.
    Folded,
    /// It was kept whole as `engine.raw`.
    Raw,
    /// It was left out of the log, for a stated reason.
    Dropped(Dropped),
}

/// Why a frame was left out of the log. Each reason is safe: what the frame says is in the log by
/// another way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dropped {
    /// A streamed piece, such as Claude Code's `stream_event` `content_block_start`,
    /// `content_block_delta` or `content_block_stop`. Streamed pieces never enter the log
    /// (docs/adr/0076-the-session-logs-format.md): the finished block comes whole, and a block cut
    /// short is written partial from the pieces kept in memory.
    StreamedPiece,
    /// A content update an ACP agent sends while it loads a session (`session/load`): it replays
    /// the history, which the log already holds from the process that lived it.
    HistoryReplay,
}

/// What a mapper made of one frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapped {
    /// The entries to append, in order.
    pub entries: Vec<Made>,
    /// What became of the frame.
    pub fate: Fate,
}

/// The mapping of one session's traffic, frame by frame, which every engine's crate implements.
pub trait Mapper {
    /// Maps one frame.
    fn frame(&mut self, frame: Frame<'_>) -> Mapped;

    /// Closes what the engine's process left open when it stopped, at `at`: a block cut short is
    /// written partial, a prompt it never ran is written as a turn without an end. The turn it ran
    /// stays without its end: the log does not know how it ended.
    fn process_ended(&mut self, at: UnixMillis) -> Vec<Made>;
}

/// Whether `text` is JSON of any shape: a frame that parses as no known shape but is JSON is
/// kept raw; one that is not JSON is also an error.
pub fn is_json(text: &str) -> bool {
    serde_json::from_str::<IgnoredAny>(text).is_ok()
}

/// Whether every field of the JSON object `json` is named in `carried` or safe to drop (the
/// module's list): when not, the frame that holds it is kept raw too. `false` for what is not an
/// object.
pub fn carries_all(json: &str, carried: &[&str]) -> bool {
    let Ok(fields) = serde_json::from_str::<BTreeMap<String, &RawValue>>(json) else {
        return false;
    };
    fields.iter().all(|(name, value)| {
        carried.contains(&name.as_str()) || safe_name(name) || says_nothing(value)
    })
}

/// A field whose name says it is an id, a uuid, a time or a duration, or a suggestion.
fn safe_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    name == "id"
        || name.ends_with("_id")
        || name.ends_with("Id")
        || name.ends_with("ID")
        || name.ends_with("_ids")
        || name.ends_with("Ids")
        || lower.ends_with("uuid")
        || lower.ends_with("uuids")
        || lower.contains("timestamp")
        || name.ends_with("_ms")
        || name.ends_with("Ms")
        || lower.ends_with("suggestions")
        || name == "jsonrpc"
}

/// A value that says nothing: `null`, `false`, an empty text or list, or an object whose every
/// field is safe to drop.
fn says_nothing(value: &RawValue) -> bool {
    matches!(value.get(), "null" | "false" | "\"\"" | "[]")
        || (value.get().starts_with('{') && carries_all(value.get(), &[]))
}

/// One question as both Claude Code's `AskUserQuestion` and Grok's `ask_user_question` send it.
#[derive(Debug, Deserialize)]
pub struct WireQuestion {
    /// Its id; Claude Code gives none.
    #[serde(default)]
    pub id: Option<String>,
    /// The question.
    pub question: String,
    /// The options offered.
    #[serde(default)]
    pub options: Vec<WireOption>,
}

/// One option of a [`WireQuestion`].
#[derive(Debug, Deserialize)]
pub struct WireOption {
    /// What it reads.
    pub label: String,
}

/// The questions as the log holds them, and each one's id by its text, which both vendors key
/// their answers by. A question without an id is named by its text. A text past the blob
/// threshold is a blob, pushed onto `blobs`.
pub fn questions_of(
    wire: Vec<WireQuestion>,
    blobs: &mut Vec<NewBlob>,
) -> (Vec<Question>, BTreeMap<String, String>) {
    let mut ids = BTreeMap::new();
    let questions = wire
        .into_iter()
        .map(|question| {
            let id = question.id.unwrap_or_else(|| question.question.clone());
            ids.insert(question.question.clone(), id.clone());
            Question {
                id,
                text: Content::text(question.question, blobs),
                options: question.options.into_iter().map(|o| o.label).collect(),
            }
        })
        .collect();
    (questions, ids)
}

/// Whether the questions' JSON list carries nothing beyond what [`questions_of`] keeps: each
/// question's id, text and options' labels. A header, a description or a multiple choice is not
/// kept, so its frame is kept raw too.
pub fn questions_carried(json: &str) -> bool {
    let Ok(questions) = serde_json::from_str::<Vec<&RawValue>>(json) else {
        return false;
    };
    questions.iter().all(|question| {
        #[derive(Deserialize)]
        struct Options<'a> {
            #[serde(borrow, default)]
            options: Vec<&'a RawValue>,
        }
        carries_all(question.get(), &["id", "question", "options"])
            && serde_json::from_str::<Options<'_>>(question.get()).is_ok_and(|q| {
                q.options
                    .iter()
                    .all(|option| carries_all(option.get(), &["label"]))
            })
    })
}

/// The answers given, keyed by each question's text, as the log holds them: by the question's id,
/// each as text, a blob pushed onto `blobs` past the threshold. An answer to a question not asked
/// keeps its text as its id.
pub fn answers_by_id(
    given: BTreeMap<String, Value>,
    ids: &BTreeMap<String, String>,
    blobs: &mut Vec<NewBlob>,
) -> BTreeMap<String, Content> {
    given
        .into_iter()
        .map(|(text, value)| {
            let id = ids.get(&text).cloned().unwrap_or(text);
            (id, Content::text(answer_text(&value), blobs))
        })
        .collect()
}

/// Adds every integer of a vendor's usage object to `into`, by its dotted path:
/// `cache_creation.ephemeral_1h_input_tokens`. A count already there is replaced: a vendor's
/// later count of the same message stands. Text (a service tier) and lists (iterations, a
/// breakdown of the same counts) are left out.
pub fn flatten_usage(value: &Value, into: &mut BTreeMap<String, u64>) {
    flatten_under(value, "", into);
}

fn flatten_under(value: &Value, prefix: &str, into: &mut BTreeMap<String, u64>) {
    let Value::Object(fields) = value else {
        return;
    };
    for (name, field) in fields {
        let path = format!("{prefix}{name}");
        match field {
            Value::Number(number) => {
                if let Some(amount) = number.as_u64() {
                    into.insert(path, amount);
                }
            }
            Value::Object(_) => flatten_under(field, &format!("{path}."), into),
            _ => {}
        }
    }
}

/// The quantities of a flattened usage, in their names' order, each with its unit: `token` for a
/// name that says tokens, `request` for one that says requests, `count` otherwise.
pub fn quantities(usage: &BTreeMap<String, u64>) -> Vec<Quantity> {
    usage
        .iter()
        .map(|(name, amount)| {
            let lowercase = name.to_lowercase();
            let unit = if lowercase.contains("token") {
                "token"
            } else if lowercase.contains("request") {
                "request"
            } else {
                "count"
            };
            Quantity {
                name: name.clone(),
                amount: *amount,
                unit: unit.to_owned(),
            }
        })
        .collect()
}

/// An answer to a question as text: a list of choices joined by commas.
pub fn answer_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(answer_text).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn usage_is_flattened_by_path_and_given_its_units() {
        let mut usage = BTreeMap::new();
        flatten_usage(
            &json!({
                "input_tokens": 3,
                "cache_creation": {"ephemeral_1h_input_tokens": 7},
                "server_tool_use": {"web_search_requests": 1},
                "modelCalls": 2,
                "service_tier": "standard",
                "iterations": [{"input_tokens": 3}],
                "ratio": 0.5
            }),
            &mut usage,
        );
        flatten_usage(&json!({"input_tokens": 4}), &mut usage);
        let quantities: Vec<(String, u64, String)> = quantities(&usage)
            .into_iter()
            .map(|quantity| (quantity.name, quantity.amount, quantity.unit))
            .collect();
        assert_eq!(
            quantities,
            [
                (
                    "cache_creation.ephemeral_1h_input_tokens".into(),
                    7,
                    "token".into()
                ),
                ("input_tokens".into(), 4, "token".into()),
                ("modelCalls".into(), 2, "count".into()),
                (
                    "server_tool_use.web_search_requests".into(),
                    1,
                    "request".into()
                ),
            ]
        );
    }

    #[test]
    fn an_answer_is_its_text_or_its_choices_joined() {
        assert_eq!(answer_text(&json!("red")), "red");
        assert_eq!(answer_text(&json!(["red", "blue"])), "red, blue");
        assert_eq!(answer_text(&json!(3)), "3");
    }

    #[test]
    fn marks_count_the_entries_made() {
        let mut marks = Marks::default();
        let mut out = Vec::new();
        let frame = Frame {
            from: Side::Engine,
            json: "{}",
            at: UnixMillis(0),
        };
        assert_eq!(marks.make(&mut out, Made::raw(frame)), Mark(0));
        assert_eq!(marks.make(&mut out, Made::raw(frame)), Mark(1));
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn a_field_is_carried_named_or_safe_to_drop() {
        let carried = ["type", "message"];
        for json in [
            r#"{"type":"user","message":{}}"#,
            r#"{"type":"x","session_id":"s","uuid":"u","request_id":"r","toolUseID":"t"}"#,
            r#"{"type":"x","timestamp":"2026","ttft_ms":3,"agentTimestampMs":1}"#,
            r#"{"type":"x","permission_suggestions":[{"a":1}],"jsonrpc":"2.0"}"#,
            r#"{"type":"x","stop_reason":null,"container":null,"edits":[],"done":false,"note":""}"#,
            r#"{"type":"x","_meta":{"sessionId":"s","promptId":"p"}}"#,
        ] {
            assert!(carries_all(json, &carried), "{json}");
        }
        for json in [
            r#"{"type":"x","decisionClassification":"user_temporary"}"#,
            r#"{"type":"x","signature":"opaque"}"#,
            r#"{"type":"x","_meta":{"sessionId":"s","totalTokens":9}}"#,
            r#"{"type":"x","valid":true}"#,
            r#"[1]"#,
            "nope",
        ] {
            assert!(!carries_all(json, &carried), "{json}");
        }
    }

    #[test]
    fn questions_carry_their_ids_texts_and_labels_only() {
        assert!(questions_carried(
            r#"[{"id":"q","question":"Q?","options":[{"label":"a"}]}]"#
        ));
        assert!(!questions_carried(
            r#"[{"question":"Q?","header":"H","options":[{"label":"a"}]}]"#
        ));
        assert!(!questions_carried(
            r#"[{"question":"Q?","options":[{"label":"a","description":"d"}]}]"#
        ));
        let wire: Vec<WireQuestion> = serde_json::from_str(
            r#"[{"question":"Colour?","options":[{"label":"red"}]},{"id":"size","question":"Size?"}]"#,
        )
        .unwrap();
        let mut blobs = Vec::new();
        let (questions, ids) = questions_of(wire, &mut blobs);
        assert_eq!(
            questions[0].id, "Colour?",
            "named by its text without an id"
        );
        assert_eq!(questions[1].id, "size");
        let given = BTreeMap::from([
            ("Colour?".to_owned(), json!(["red", "blue"])),
            ("Size?".to_owned(), json!("L")),
            ("Unasked?".to_owned(), json!("x")),
        ]);
        let answers = answers_by_id(given, &ids, &mut blobs);
        assert_eq!(answers["Colour?"].inline(), Some("red, blue"));
        assert_eq!(answers["size"].inline(), Some("L"));
        assert_eq!(answers["Unasked?"].inline(), Some("x"));
        assert!(blobs.is_empty());
    }

    #[test]
    fn json_of_any_shape_is_told_from_text_that_is_not() {
        for text in ["{}", "[1]", "\"x\"", "3"] {
            assert!(is_json(text), "{text}");
        }
        for text in ["", "{", "nope"] {
            assert!(!is_json(text), "{text}");
        }
    }
}
