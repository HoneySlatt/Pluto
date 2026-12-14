//! The mapping of an ACP agent's JSON-RPC traffic into the session log, pure: frames in, entries
//! out (docs/adr/0079-pluto-drives-the-vendors-agents-first.md,
//! docs/adr/0076-the-session-logs-format.md).
//!
//! An ACP agent runs its own model calls and tools, so the mapping writes the family of effects an
//! engine reports, never an intent. ACP streams a message in chunks and marks no block's end.
//! ADR-0076 ends a block "when the kind of update changes"; this mapping reads that as the kind of
//! *content*: a block ends when a chunk of another kind comes (text after reasoning, or the
//! reverse, or content no kind holds, such as an image, which is kept raw in its place), at a tool
//! call, when Grok reports a response or a turn complete (`response_completed`,
//! `turn_completed`), or at the end of the turn. Updates that carry no content (commands offered,
//! a title, a plan) end nothing, so that a text is not cut in two by them. A cancel ends the open
//! block marked partial.
//!
//! Each tool call is a `model.block` holding its tool use when it is announced, and an
//! `action.reported` once its status is final. Both name the tool by its ACP `kind` (`edit`,
//! `execute`, …, or `other`): ACP gives no tool name, and a title is text for a person, which the
//! details keep with the call's content, locations, raw output and the agent's own `_meta`, as
//! last sent, as JSON, a blob past 32 KiB (an edit's diff holds whole files). Grok's
//! `response_completed` gives a response's usage: `model.reported`. The calls waiting for their
//! final status are bounded by [`OPEN_TOOLS`].
//!
//! A person's `session/prompt` starts a turn, its response ends it; a response no one can read
//! ends it `failed`, with [`crate::RESPONSE_MALFORMED`]. A turn the agent starts by itself (Grok's
//! wake, after a background task) starts with its first content while no turn runs, and ends at
//! Grok's `turn_completed`. `session/request_permission` and Grok's `_x.ai/ask_user_question`
//! become `approval.request` and `question.asked`; the client's answers become `approval.answer`
//! and `question.answered`, by whom the mapper is told.
//!
//! Nothing a frame says is lost (`pluto_engine::map`'s rule): a frame the mapping does not know is
//! kept whole as `engine.raw`, and a frame it maps is kept raw as well whenever a field of it is
//! carried by no entry, past the fields safe to drop. Here that keeps raw:
//! - the responses to `session/new` and `session/load` (the models and modes) and Grok's
//!   `turn_completed` (the turn's totals and cost), whose content no kind of version 1 holds;
//! - a permission request (its options' names), a question (a multiple choice, a description, a
//!   mode), a cancel's reason, Grok's `response_completed` `signature`, a prompt's response's
//!   `_meta` beyond ids;
//! - a tool call update whose details JSON does not parse, or with a field past the call's;
//! - a prompt's response whose stop reason is not `end_turn` or `cancelled`: the turn fails, its
//!   `error`'s code the reason itself, the vendor's own code (`max_tokens`, `refusal`, …);
//! - a prompt with a part no kind holds, such as an image.
//!
//! The envelope every request and update shares (`jsonrpc`, the ids, the client's tracing:
//! `traceId`, `spanId`, `sampled`; an update's `_meta` of event ids and counters) is safe to drop,
//! as is a streamed chunk's metadata. Each frame's [`Fate`] says what became of it.

use std::collections::{BTreeMap, VecDeque};

use pluto_base::time::UnixMillis;
use pluto_engine::map::{
    Dropped, Fate, Frame, Made, MapState, Mapped, Mark, WireQuestion, answers_by_id, carries_all,
    flatten_usage, quantities, questions_carried, questions_of,
};
use pluto_log::content::{Content, JsonContent, NewBlob};
use pluto_log::entry::Body;
use pluto_log::kinds::{
    ActionReported, Answerer, ApprovalAnswer, ApprovalRequest, Block, ErrorEntry, ErrorSource,
    ModelBlock, ModelReported, QuestionAnswered, QuestionAsked, Side, TurnEnd, TurnOutcome,
    UserPart,
};
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use crate::{FRAME_MALFORMED, RESPONSE_MALFORMED};

/// The envelope of a request or a notification: carried by its kind, or the client's tracing.
const ENVELOPE: [&str; 5] = ["method", "params", "traceId", "spanId", "sampled"];

/// The fields of a tool call or its update that the call's entries carry.
const TOOL_FIELDS: [&str; 10] = [
    "sessionUpdate",
    "toolCallId",
    "title",
    "kind",
    "status",
    "content",
    "locations",
    "rawInput",
    "rawOutput",
    "_meta",
];

/// How many tool calls the mapper keeps open at most: those announced and not yet reported.
/// A call leaves the map once reported; at the bound, the oldest open call leaves it, and what
/// comes for it later is kept raw (docs/adr/0059-ownership-cancellation-and-limits.md).
pub const OPEN_TOOLS: usize = 1024;

/// The mapping of one session's traffic, frame by frame. It holds what a frame needs from the ones
/// before: the open turn and block, the tool calls by their ids, the requests waiting for their
/// answer.
pub struct Mapper {
    answers_by: Answerer,
    state: MapState,
    model: Option<String>,
    /// Prompts sent while a turn ran, each started when the one before ends.
    queued: VecDeque<Queued>,
    block: Option<OpenBlock>,
    /// The next block's index in the current answer.
    index: u32,
    /// The current answer's first block, which its report names.
    first_block: Option<Mark>,
    tools: BTreeMap<String, ToolCall>,
    /// The ids of the calls already reported, the last [`OPEN_TOOLS`] of them, oldest first: a
    /// `tool_call` sent again for one of them is not a new call.
    reported: VecDeque<String>,
    /// Pluto's requests waiting for the agent's response, by their id's JSON text.
    client_requests: BTreeMap<String, ClientRequest>,
    /// The agent's requests waiting for Pluto's response, by their id's JSON text.
    agent_requests: BTreeMap<String, AgentRequest>,
    /// A `session/load` waits for its response: the agent replays the history meanwhile.
    loading: bool,
}

struct Queued {
    request: String,
    message: (Vec<UserPart>, Vec<NewBlob>),
    /// How it ended, when the agent answered it before it could start.
    ended: Option<Ending>,
}

/// How a turn ended, with the error a failure carries: its code and its text.
struct Ending {
    outcome: TurnOutcome,
    error: Option<(String, Option<String>)>,
}

struct OpenBlock {
    reasoning: bool,
    text: String,
}

/// A tool call as its announcement and updates built it.
struct ToolCall {
    block: Mark,
    title: Option<String>,
    kind: Option<String>,
    status: Option<String>,
    /// The JSON text of each field, as the agent last sent it.
    content: Option<String>,
    locations: Option<String>,
    raw_input: Option<String>,
    raw_output: Option<String>,
    meta: Option<String>,
    declined: bool,
}

enum ClientRequest {
    Prompt,
    New,
    Load { session: Option<String> },
}

enum AgentRequest {
    Permission {
        mark: Mark,
        tool: Option<String>,
        /// Each option's kind by its id: `allow_once`, `reject_always`, …
        options: BTreeMap<String, String>,
    },
    Question {
        mark: Mark,
        /// Each question's id by its text, which Grok keys the answers by.
        ids: BTreeMap<String, String>,
    },
}

impl pluto_engine::map::Mapper for Mapper {
    fn frame(&mut self, frame: Frame<'_>) -> Mapped {
        let mut out = Vec::new();
        let fate = self.dispatch(frame, &mut out);
        Mapped { entries: out, fate }
    }

    fn process_ended(&mut self, at: UnixMillis) -> Vec<Made> {
        let mut out = Vec::new();
        self.close_block(at, &mut out, true);
        self.state.turn = None;
        while let Some(queued) = self.queued.pop_front() {
            self.start_queued(at, queued, &mut out);
            self.state.turn = None;
        }
        self.index = 0;
        self.first_block = None;
        self.client_requests.clear();
        self.agent_requests.clear();
        self.loading = false;
        out
    }
}

impl Mapper {
    /// A mapper whose client's answers to approvals and questions were given by `answers_by`:
    /// [`Answerer::Recording`] when converting a recording, whose answers are never approvals
    /// (docs/adr/0073-permissions-approvals-and-provenance.md).
    pub fn new(answers_by: Answerer) -> Self {
        Self {
            answers_by,
            state: MapState::default(),
            model: None,
            queued: VecDeque::new(),
            block: None,
            index: 0,
            first_block: None,
            tools: BTreeMap::new(),
            reported: VecDeque::new(),
            client_requests: BTreeMap::new(),
            agent_requests: BTreeMap::new(),
            loading: false,
        }
    }

    fn dispatch(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Fate {
        let rpc: Rpc<'_> = match self.state.read(out, frame, FRAME_MALFORMED) {
            Ok(rpc) => rpc,
            Err(fate) => return fate,
        };
        let id = rpc.id.map(|id| id.get().to_owned());
        let params = rpc.params.map_or("null", RawValue::get);
        let handled = match (frame.from, rpc.method.as_deref(), id) {
            (Side::Pluto, Some(method), Some(id)) => {
                self.client_request(frame, out, method, id, params)
            }
            (Side::Pluto, Some("session/cancel"), None) => self.cancel(frame, out, params),
            (Side::Pluto, None, Some(id)) => self.client_response(frame, out, &id, rpc.result),
            (Side::Engine, Some(method), Some(id)) => {
                self.agent_request(frame, out, method, id, params)
            }
            (Side::Engine, Some("session/update"), None) => self.update(frame, out, params),
            (Side::Engine, Some("_x.ai/session_notification"), None) => {
                self.x_notification(frame, out, params)
            }
            (Side::Engine, None, Some(id)) => {
                self.agent_response(frame, out, &id, rpc.result, rpc.error)
            }
            _ => None,
        };
        handled.unwrap_or_else(|| self.state.raw(out, frame))
    }

    /// A request of Pluto's: a prompt starts a turn; a new or loaded session is remembered until
    /// its response; any other is kept raw.
    fn client_request(
        &mut self,
        frame: Frame<'_>,
        out: &mut Vec<Made>,
        method: &str,
        id: String,
        params: &str,
    ) -> Option<Fate> {
        match method {
            "session/prompt" => {
                let prompt: PromptParams<'_> = serde_json::from_str(params).ok()?;
                let mut blobs = Vec::new();
                let (parts, parts_whole) = prompt_parts(&prompt.prompt, &mut blobs);
                let whole = parts_whole
                    && carries_all(frame.json, &ENVELOPE)
                    && carries_all(params, &["prompt"]);
                self.client_requests
                    .insert(id.clone(), ClientRequest::Prompt);
                if !whole {
                    self.state.raw(out, frame);
                }
                let queued = Queued {
                    request: id,
                    message: (parts, blobs),
                    ended: None,
                };
                if self.state.turn.is_some() {
                    self.queued.push_back(queued);
                    return Some(if whole { Fate::Folded } else { Fate::Mapped });
                }
                self.start_queued(frame.at, queued, out);
                Some(Fate::Mapped)
            }
            "session/new" => {
                self.client_requests.insert(id, ClientRequest::New);
                Some(self.state.raw(out, frame))
            }
            "session/load" => {
                let load: SessionParams = serde_json::from_str(params).ok()?;
                self.client_requests.insert(
                    id,
                    ClientRequest::Load {
                        session: load.session_id,
                    },
                );
                self.loading = true;
                Some(self.state.raw(out, frame))
            }
            _ => None,
        }
    }

    /// Starts a person's turn for a prompt; one the agent already answered ends at once.
    fn start_queued(&mut self, at: UnixMillis, queued: Queued, out: &mut Vec<Made>) {
        self.state
            .start_person_turn(out, at, queued.message, Some(queued.request));
        if let Some(ending) = queued.ended {
            self.end_turn(at, out, ending);
        }
    }

    fn cancel(&mut self, frame: Frame<'_>, out: &mut Vec<Made>, params: &str) -> Option<Fate> {
        self.state.turn.as_mut()?.stopped = true;
        let before = out.len();
        self.close_block(frame.at, out, true);
        let wrote = out.len() > before;
        // A cancel's `_meta`, such as what triggered it, is carried by no entry.
        if !(carries_all(frame.json, &ENVELOPE) && carries_all(params, &[])) {
            self.state.raw(out, frame);
            return Some(Fate::Mapped);
        }
        Some(if wrote { Fate::Mapped } else { Fate::Folded })
    }

    /// Ends the turn: its open block, a failure's error, `turn.end`; then the next prompt queued.
    fn end_turn(&mut self, at: UnixMillis, out: &mut Vec<Made>, ending: Ending) {
        let Some(turn) = self.state.turn.take() else {
            return;
        };
        self.close_block(at, out, turn.stopped);
        self.index = 0;
        self.first_block = None;
        if let Some((code, message)) = ending.error {
            let mut blobs = Vec::new();
            let body = Body::Error(ErrorEntry {
                code,
                from: ErrorSource::Engine,
                message: message.map(|text| Content::text(text, &mut blobs)),
            });
            self.state.make(out, Made::new(at, body).with_blobs(blobs));
        }
        let end = Body::TurnEnd(TurnEnd {
            outcome: ending.outcome,
        });
        let made = Made::new(at, end).with_ref("turn", Some(turn.mark));
        self.state.make(out, made);
        if let Some(queued) = self.queued.pop_front() {
            self.start_queued(at, queued, out);
        }
    }

    /// The agent's response to one of Pluto's requests. It is read before its request is taken,
    /// so that an unreadable response neither loses the request nor leaves its turn open.
    fn agent_response(
        &mut self,
        frame: Frame<'_>,
        out: &mut Vec<Made>,
        id: &str,
        result: Option<&RawValue>,
        error: Option<&RawValue>,
    ) -> Option<Fate> {
        let whole = carries_all(frame.json, &["result", "error"]);
        match self.client_requests.get(id)? {
            ClientRequest::Prompt => {
                let (ending, read) = prompt_ending(result, error);
                self.client_requests.remove(id);
                if !(whole && read) {
                    self.state.raw(out, frame);
                }
                let answers_open_turn = self
                    .state
                    .turn
                    .as_ref()
                    .is_some_and(|turn| turn.request.as_deref() == Some(id));
                if answers_open_turn {
                    self.end_turn(frame.at, out, ending);
                    return Some(Fate::Mapped);
                }
                match self.queued.iter_mut().find(|queued| queued.request == id) {
                    Some(queued) => {
                        queued.ended = Some(ending);
                        Some(if whole && read {
                            Fate::Folded
                        } else {
                            Fate::Mapped
                        })
                    }
                    None if whole && read => None,
                    None => Some(Fate::Raw),
                }
            }
            ClientRequest::New => {
                let created: Option<NewSession> =
                    result.and_then(|result| serde_json::from_str(result.get()).ok());
                self.client_requests.remove(id);
                let created = created?;
                if let Some(model) = created.models.and_then(|models| models.current_model_id) {
                    self.model = Some(model);
                }
                if let Some(session) = created.session_id {
                    self.state.engine_session(out, frame.at, session);
                }
                // Kept raw too, for the session's models and modes, which no kind holds yet.
                self.state.raw(out, frame);
                Some(Fate::Mapped)
            }
            ClientRequest::Load { session } => {
                let session = session.clone();
                self.client_requests.remove(id);
                self.loading = false;
                if error.is_none()
                    && let Some(session) = session
                {
                    self.state.engine_session(out, frame.at, session);
                }
                if let Some(loaded) =
                    result.and_then(|r| serde_json::from_str::<NewSession>(r.get()).ok())
                    && let Some(model) = loaded.models.and_then(|models| models.current_model_id)
                {
                    self.model = Some(model);
                }
                let wrote = !out.is_empty();
                self.state.raw(out, frame);
                Some(if wrote { Fate::Mapped } else { Fate::Raw })
            }
        }
    }

    /// A request of the agent's: a permission or, Grok's own, a question to the owner.
    fn agent_request(
        &mut self,
        frame: Frame<'_>,
        out: &mut Vec<Made>,
        method: &str,
        id: String,
        params: &str,
    ) -> Option<Fate> {
        match method {
            "session/request_permission" => {
                let asked: PermissionParams<'_> = serde_json::from_str(params).ok()?;
                let tool_call: ToolFields<'_> = serde_json::from_str(asked.tool_call.get()).ok()?;
                let options: Vec<PermissionOption> = asked
                    .options
                    .iter()
                    .filter_map(|option| serde_json::from_str(option.get()).ok())
                    .collect();
                let whole = carries_all(frame.json, &ENVELOPE)
                    && carries_all(params, &["toolCall", "options"])
                    && carries_all(asked.tool_call.get(), &TOOL_FIELDS)
                    && options.len() == asked.options.len()
                    && asked
                        .options
                        .iter()
                        .all(|option| carries_all(option.get(), &["optionId", "kind"]));
                self.state.ensure_turn(out, frame.at);
                let tool_id = tool_call.tool_call_id.clone();
                self.tool_seen(frame.at, out, tool_call);
                let tool = self.tools.get(&tool_id);
                let block = tool.map(|tool| tool.block);
                let request = request_kind(tool.and_then(|tool| tool.kind.as_deref()));
                let detail = tool
                    .and_then(|tool| tool.title.clone())
                    .unwrap_or_else(|| tool_id.clone());
                let mut blobs = Vec::new();
                let body = Body::ApprovalRequest(ApprovalRequest {
                    request: request.to_owned(),
                    action: None,
                    detail: Some(Content::text(detail, &mut blobs)),
                });
                let made = Made::new(frame.at, body)
                    .with_ref("block", block)
                    .with_blobs(blobs);
                let mark = self.state.make(out, made);
                if !whole {
                    self.state.raw(out, frame);
                }
                let options = options
                    .into_iter()
                    .map(|option| (option.option_id, option.kind))
                    .collect();
                self.agent_requests.insert(
                    id,
                    AgentRequest::Permission {
                        mark,
                        tool: Some(tool_id),
                        options,
                    },
                );
                Some(Fate::Mapped)
            }
            "_x.ai/ask_user_question" => {
                let asked: AskParams<'_> = serde_json::from_str(params).ok()?;
                let wire: Vec<WireQuestion> = serde_json::from_str(asked.questions.get()).ok()?;
                let whole = carries_all(frame.json, &ENVELOPE)
                    && carries_all(params, &["toolCallId", "questions"])
                    && questions_carried(asked.questions.get());
                self.state.ensure_turn(out, frame.at);
                let block = asked
                    .tool_call_id
                    .as_deref()
                    .and_then(|id| self.tools.get(id))
                    .map(|tool| tool.block);
                let mut blobs = Vec::new();
                let (questions, ids) = questions_of(wire, &mut blobs);
                let body = Body::QuestionAsked(QuestionAsked { questions });
                let made = Made::new(frame.at, body)
                    .with_ref("block", block)
                    .with_blobs(blobs);
                let mark = self.state.make(out, made);
                if !whole {
                    self.state.raw(out, frame);
                }
                self.agent_requests
                    .insert(id, AgentRequest::Question { mark, ids });
                Some(Fate::Mapped)
            }
            _ => None,
        }
    }

    /// Pluto's response to one of the agent's requests. It is read before its request is taken: a
    /// response that cannot be read is kept raw and the request still waits.
    fn client_response(
        &mut self,
        frame: Frame<'_>,
        out: &mut Vec<Made>,
        id: &str,
        result: Option<&RawValue>,
    ) -> Option<Fate> {
        let result = result?;
        let whole = carries_all(frame.json, &["result"]);
        match self.agent_requests.get(id)? {
            AgentRequest::Permission { .. } => {
                let answer: PermissionResult<'_> = serde_json::from_str(result.get()).ok()?;
                let outcome: PermissionOutcome = serde_json::from_str(answer.outcome.get()).ok()?;
                let whole = whole
                    && carries_all(result.get(), &["outcome"])
                    && carries_all(answer.outcome.get(), &["outcome", "optionId"]);
                let Some(AgentRequest::Permission {
                    mark,
                    tool,
                    options,
                }) = self.agent_requests.remove(id)
                else {
                    return None;
                };
                let decision = if outcome.outcome == "selected" {
                    let chosen = outcome.option_id.unwrap_or_default();
                    match options.get(&chosen).map(String::as_str) {
                        Some("allow_once") => "accept".to_owned(),
                        Some("allow_always") => "accept-always".to_owned(),
                        Some("reject_once") => "decline".to_owned(),
                        Some("reject_always") => "decline-always".to_owned(),
                        _ => chosen,
                    }
                } else {
                    outcome.outcome
                };
                if !decision.starts_with("accept")
                    && let Some(tool) = tool.and_then(|tool| self.tools.get_mut(&tool))
                {
                    tool.declined = true;
                }
                let body = Body::ApprovalAnswer(ApprovalAnswer {
                    decision,
                    by: self.answers_by.clone(),
                });
                let made = Made::new(frame.at, body).with_ref("request", Some(mark));
                self.state.make(out, made);
                if !whole {
                    self.state.raw(out, frame);
                }
            }
            AgentRequest::Question { .. } => {
                let answer: AskResult = serde_json::from_str(result.get()).ok()?;
                // Answers say the question was accepted; another outcome is not carried.
                let whole = whole
                    && carries_all(result.get(), &["outcome", "answers"])
                    && answer.outcome.as_deref().is_none_or(|o| o == "accepted");
                let Some(AgentRequest::Question { mark, ids }) = self.agent_requests.remove(id)
                else {
                    return None;
                };
                let mut blobs = Vec::new();
                let body = Body::QuestionAnswered(QuestionAnswered {
                    answers: answers_by_id(answer.answers, &ids, &mut blobs),
                    by: self.answers_by.clone(),
                });
                let made = Made::new(frame.at, body)
                    .with_ref("question", Some(mark))
                    .with_blobs(blobs);
                self.state.make(out, made);
                if !whole {
                    self.state.raw(out, frame);
                }
            }
        }
        Some(Fate::Mapped)
    }

    /// `session/update`: a chunk, a tool call or its update; anything else is kept raw.
    fn update(&mut self, frame: Frame<'_>, out: &mut Vec<Made>, params: &str) -> Option<Fate> {
        let update: UpdateParams<'_> = serde_json::from_str(params).ok()?;
        let raw = update.update.get();
        let head: UpdateHead = serde_json::from_str(raw).ok()?;
        let kind = head.session_update.as_str();
        let content = matches!(
            kind,
            "user_message_chunk"
                | "agent_message_chunk"
                | "agent_thought_chunk"
                | "tool_call"
                | "tool_call_update"
                | "plan"
        );
        if self.loading && content {
            return Some(Fate::Dropped(Dropped::HistoryReplay));
        }
        match kind {
            "agent_message_chunk" | "agent_thought_chunk" => {
                let chunk: Chunk = serde_json::from_str(raw).ok()?;
                let before = out.len();
                self.state.ensure_turn(out, frame.at);
                if chunk.content.kind != "text" {
                    // Content no kind holds, such as an image: it ends the open block and is
                    // kept raw in its place.
                    self.close_block(frame.at, out, false);
                    self.state.raw(out, frame);
                    return Some(if out.len() > before + 1 {
                        Fate::Mapped
                    } else {
                        Fate::Raw
                    });
                }
                let text = chunk.content.text.unwrap_or_default();
                self.add_chunk(frame.at, out, kind == "agent_thought_chunk", &text);
                Some(if out.len() > before {
                    Fate::Mapped
                } else {
                    Fate::Folded
                })
            }
            "tool_call" | "tool_call_update" => {
                let fields: ToolFields<'_> = serde_json::from_str(raw).ok()?;
                let id = fields.tool_call_id.clone();
                // A reported call has left the map: an update to it, such as a background task's
                // later output, changes no entry, nor one to a call never announced, or one that
                // left the map at its bound: kept raw. So is a `tool_call` sent again for a call
                // already reported, as clients update a call by its id; any other `tool_call`
                // with an id not in the map is a new call.
                if !self.tools.contains_key(&id)
                    && (kind == "tool_call_update" || self.reported.contains(&id))
                {
                    return None;
                }
                let whole = carries_all(raw, &TOOL_FIELDS);
                let before = out.len();
                self.state.ensure_turn(out, frame.at);
                self.tool_seen(frame.at, out, fields);
                let details_kept = self.report_if_final(frame.at, out, &id);
                if !(whole && details_kept) {
                    self.state.raw(out, frame);
                }
                Some(if out.len() > before {
                    Fate::Mapped
                } else {
                    Fate::Folded
                })
            }
            _ => None,
        }
    }

    fn add_chunk(&mut self, at: UnixMillis, out: &mut Vec<Made>, reasoning: bool, text: &str) {
        if self
            .block
            .as_ref()
            .is_some_and(|open| open.reasoning != reasoning)
        {
            self.close_block(at, out, false);
        }
        self.block
            .get_or_insert_with(|| OpenBlock {
                reasoning,
                text: String::new(),
            })
            .text
            .push_str(text);
    }

    fn write_block(
        &mut self,
        at: UnixMillis,
        out: &mut Vec<Made>,
        block: Block,
        partial: bool,
        blobs: Vec<NewBlob>,
    ) -> Mark {
        let body = Body::ModelBlock(ModelBlock {
            index: self.index,
            block,
            partial,
        });
        let mark = self.state.make(out, Made::new(at, body).with_blobs(blobs));
        self.index = self.index.saturating_add(1);
        self.first_block.get_or_insert(mark);
        mark
    }

    /// Writes the open block, if any.
    fn close_block(&mut self, at: UnixMillis, out: &mut Vec<Made>, partial: bool) {
        let Some(open) = self.block.take() else {
            return;
        };
        let mut blobs = Vec::new();
        let text = Content::text(open.text, &mut blobs);
        let block = if open.reasoning {
            Block::Reasoning {
                text,
                signature: None,
            }
        } else {
            Block::Text { text }
        };
        self.write_block(at, out, block, partial, blobs);
    }

    /// A tool call announced or updated: a new one ends the open block and is written as a tool
    /// use; a known one takes the fields the update gives.
    fn tool_seen(&mut self, at: UnixMillis, out: &mut Vec<Made>, fields: ToolFields<'_>) {
        let text = |raw: Option<&RawValue>| raw.map(|raw| raw.get().to_owned());
        if let Some(tool) = self.tools.get_mut(&fields.tool_call_id) {
            tool.title = fields.title.or(tool.title.take());
            tool.kind = fields.kind.or(tool.kind.take());
            tool.status = fields.status.or(tool.status.take());
            tool.content = text(fields.content).or(tool.content.take());
            tool.locations = text(fields.locations).or(tool.locations.take());
            tool.raw_input = text(fields.raw_input).or(tool.raw_input.take());
            tool.raw_output = text(fields.raw_output).or(tool.raw_output.take());
            tool.meta = text(fields.meta).or(tool.meta.take());
            return;
        }
        self.close_block(at, out, false);
        let raw_input = text(fields.raw_input);
        let mut blobs = Vec::new();
        let block = Block::ToolUse {
            id: Some(fields.tool_call_id.clone()),
            name: tool_name(fields.kind.as_deref()),
            input: Content::text(
                raw_input.clone().unwrap_or_else(|| "null".to_owned()),
                &mut blobs,
            ),
        };
        let mark = self.write_block(at, out, block, false, blobs);
        if self.tools.len() >= OPEN_TOOLS
            && let Some(oldest) = self
                .tools
                .iter()
                .min_by_key(|(_, tool)| tool.block)
                .map(|(id, _)| id.clone())
        {
            self.tools.remove(&oldest);
        }
        self.tools.insert(
            fields.tool_call_id,
            ToolCall {
                block: mark,
                title: fields.title,
                kind: fields.kind,
                status: fields.status,
                content: text(fields.content),
                locations: text(fields.locations),
                raw_input,
                raw_output: text(fields.raw_output),
                meta: text(fields.meta),
                declined: false,
            },
        );
    }

    /// Reports a tool call whose status is final: `action.reported`, named by its kind, with its
    /// last input, its text output, and as details its kind, title, content, locations, raw
    /// output and `_meta`, a blob past 32 KiB; the call then leaves the map. Returns whether the
    /// details were kept whole: JSON that does not parse, such as a lone surrogate's escape,
    /// leaves them out, and the frame is kept raw.
    fn report_if_final(&mut self, at: UnixMillis, out: &mut Vec<Made>, id: &str) -> bool {
        let status = match self
            .tools
            .get(id)
            .map(|tool| (tool.status.as_deref(), tool.declined))
        {
            Some((Some("completed"), _)) => "completed",
            Some((Some("failed"), true)) => "declined",
            Some((Some("failed"), false)) => "failed",
            _ => return true,
        };
        let Some(tool) = self.tools.remove(id) else {
            return true;
        };
        if self.reported.len() >= OPEN_TOOLS {
            self.reported.pop_front();
        }
        self.reported.push_back(id.to_owned());
        let mut blobs = Vec::new();
        let output = tool
            .content
            .as_deref()
            .and_then(content_text)
            .map(|text| Content::text(text, &mut blobs));
        let (details, details_kept) = details_of(&tool, &mut blobs);
        let input = tool.raw_input.clone().unwrap_or_else(|| "null".to_owned());
        let body = Body::ActionReported(ActionReported {
            id: Some(id.to_owned()),
            name: tool_name(tool.kind.as_deref()),
            input: Content::text(input, &mut blobs),
            status: status.to_owned(),
            output,
            details,
        });
        let made = Made::new(at, body)
            .with_ref("block", Some(tool.block))
            .with_blobs(blobs);
        self.state.make(out, made);
        details_kept
    }

    /// Grok's own notifications: a response's usage, a turn's end, the model in use.
    fn x_notification(
        &mut self,
        frame: Frame<'_>,
        out: &mut Vec<Made>,
        params: &str,
    ) -> Option<Fate> {
        let notification: UpdateParams<'_> = serde_json::from_str(params).ok()?;
        let raw = notification.update.get();
        let head: UpdateHead = serde_json::from_str(raw).ok()?;
        match head.session_update.as_str() {
            "response_completed" => {
                self.state.turn.as_ref()?;
                let completed: Completed = serde_json::from_str(raw).ok()?;
                self.close_block(frame.at, out, false);
                let mut usage = BTreeMap::new();
                if let Some(given) = &completed.usage {
                    flatten_usage(given, &mut usage);
                }
                let body = Body::ModelReported(ModelReported {
                    id: None,
                    model: self.model.clone(),
                    stop: None,
                    usage: quantities(&usage),
                    derived: false,
                    cost: None,
                });
                let from = self.first_block.take();
                self.index = 0;
                self.state
                    .make(out, Made::new(frame.at, body).with_ref("from", from));
                // Its `signature` belongs to reasoning already written, or to none: kept raw.
                if !carries_all(raw, &["sessionUpdate", "usage"]) {
                    self.state.raw(out, frame);
                }
                Some(Fate::Mapped)
            }
            "turn_completed" => {
                let completed: TurnCompleted = serde_json::from_str(raw).ok()?;
                // The agent's work is over: its open block ends here.
                let cut = self.state.turn.as_ref().is_some_and(|turn| turn.stopped);
                let before = out.len();
                self.close_block(frame.at, out, cut);
                // Kept raw, for the turn's totals and cost, which no kind holds yet.
                self.state.raw(out, frame);
                let agents_turn = self
                    .state
                    .turn
                    .as_ref()
                    .is_some_and(|turn| turn.request.is_none());
                if !agents_turn {
                    // A person's turn ends at its prompt's response.
                    return Some(if out.len() > before + 1 {
                        Fate::Mapped
                    } else {
                        Fate::Raw
                    });
                }
                // The frame is kept raw already, its stop reason with it.
                let (ending, _) = ending_of(completed.stop_reason.as_deref());
                self.end_turn(frame.at, out, ending);
                Some(Fate::Mapped)
            }
            "model_changed" => {
                let changed: ModelChanged = serde_json::from_str(raw).ok()?;
                self.model = changed.model_id;
                None
            }
            _ => None,
        }
    }
}

/// A tool's name in the log: its ACP kind, or `other` when it gave none.
fn tool_name(kind: Option<&str>) -> String {
    kind.unwrap_or("other").to_owned()
}

/// How a prompt's turn ended, by its response, and whether the turn's end carries all the
/// response says: when not, the response is kept raw. One that cannot be read ends the turn
/// `failed`, with [`RESPONSE_MALFORMED`].
fn prompt_ending(result: Option<&RawValue>, error: Option<&RawValue>) -> (Ending, bool) {
    let unreadable = |reason: &str| {
        let message = RESPONSE_MALFORMED.render(&[("reason", &reason)]);
        let ending = Ending {
            outcome: TurnOutcome::Failed,
            error: Some((RESPONSE_MALFORMED.name().to_owned(), Some(message))),
        };
        (ending, false)
    };
    match (result, error) {
        (_, Some(error)) => match serde_json::from_str::<RpcError<'_>>(error.get()) {
            Ok(rpc) => {
                // A JSON-RPC code is a number; one sent as text is kept as its text.
                let code = serde_json::from_str::<String>(rpc.code.get())
                    .unwrap_or_else(|_| rpc.code.get().to_owned());
                let ending = Ending {
                    outcome: TurnOutcome::Failed,
                    error: Some((code, rpc.message)),
                };
                (ending, carries_all(error.get(), &["code", "message"]))
            }
            Err(_) => unreadable("its error has no code"),
        },
        (Some(result), None) => match serde_json::from_str::<PromptResult>(result.get()) {
            Ok(PromptResult {
                stop_reason: Some(stop),
            }) => {
                let (ending, carried) = ending_of(Some(&stop));
                (
                    ending,
                    carried && carries_all(result.get(), &["stopReason"]),
                )
            }
            _ => unreadable("its result has no stop reason"),
        },
        (None, None) => unreadable("it has neither a result nor an error"),
    }
}

/// How a turn ended, by ACP's stop reason, and whether the reason is carried by the turn's end.
/// Only `end_turn` completes a turn, and `cancelled` cancels it; any other reason (`max_tokens`,
/// `max_turn_requests`, `refusal`, one this version does not know, or none) fails it, with an
/// `error` whose code is the reason itself, the vendor's own code, as ACP names it (`none` when
/// it gave none); the frame that gave it is then kept raw.
fn ending_of(stop_reason: Option<&str>) -> (Ending, bool) {
    match stop_reason {
        Some("end_turn") => (
            Ending {
                outcome: TurnOutcome::Completed,
                error: None,
            },
            true,
        ),
        Some("cancelled") => (
            Ending {
                outcome: TurnOutcome::Cancelled,
                error: None,
            },
            true,
        ),
        other => (
            Ending {
                outcome: TurnOutcome::Failed,
                error: Some((other.unwrap_or("none").to_owned(), None)),
            },
            false,
        ),
    }
}

/// What a permission asks for, by the tool call's ACP kind.
fn request_kind(kind: Option<&str>) -> &'static str {
    match kind {
        Some("execute") => "command",
        Some("edit" | "delete" | "move") => "file-change",
        Some("fetch") => "network",
        _ => "tool",
    }
}

/// A prompt's parts, and whether every part was one a kind holds.
fn prompt_parts(blocks: &[&RawValue], blobs: &mut Vec<NewBlob>) -> (Vec<UserPart>, bool) {
    let mut parts = Vec::new();
    let mut whole = true;
    for block in blocks {
        match serde_json::from_str::<TextContent>(block.get()) {
            Ok(content) if content.kind == "text" => {
                whole &= carries_all(block.get(), &["type", "text"]);
                parts.push(UserPart::Text {
                    text: Content::text(content.text.unwrap_or_default(), blobs),
                });
            }
            _ => whole = false,
        }
    }
    (parts, whole)
}

/// A tool call's content as text: its text blocks, joined by line feeds; `None` when it has none.
fn content_text(content: &str) -> Option<String> {
    let items: Vec<ToolContent> = serde_json::from_str(content).ok()?;
    let texts: Vec<String> = items
        .into_iter()
        .filter(|item| item.kind == "content")
        .filter_map(|item| item.content)
        .filter(|content| content.kind == "text")
        .filter_map(|content| content.text)
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

/// A tool call's details: its kind, title, content, locations, raw output and `_meta`, as the
/// agent last sent each, a blob pushed onto `blobs` when long; `None` when it sent none of them.
/// The flag says whether they were kept: JSON that does not parse is not.
fn details_of(tool: &ToolCall, blobs: &mut Vec<NewBlob>) -> (Option<JsonContent>, bool) {
    let quoted = |text: &Option<String>| {
        text.as_ref()
            .and_then(|text| serde_json::to_string(text).ok())
    };
    let fields = [
        ("kind", quoted(&tool.kind)),
        ("title", quoted(&tool.title)),
        ("content", tool.content.clone()),
        ("locations", tool.locations.clone()),
        ("rawOutput", tool.raw_output.clone()),
        ("_meta", tool.meta.clone()),
    ];
    let present: Vec<String> = fields
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| format!("\"{name}\":{value}")))
        .collect();
    if present.is_empty() {
        return (None, true);
    }
    match JsonContent::from_json_text(&format!("{{{}}}", present.join(",")), blobs) {
        Ok(details) => (Some(details), true),
        Err(_) => (None, false),
    }
}

// The frames' shapes, as far as the mapping reads them. Unknown fields are ignored: a frame keeps
// what the mapping does not read in `engine.raw` when no kind holds it.

#[derive(Deserialize)]
struct Rpc<'a> {
    #[serde(borrow, default)]
    id: Option<&'a RawValue>,
    #[serde(default)]
    method: Option<String>,
    #[serde(borrow, default)]
    params: Option<&'a RawValue>,
    #[serde(borrow, default)]
    result: Option<&'a RawValue>,
    #[serde(borrow, default)]
    error: Option<&'a RawValue>,
}

/// A JSON-RPC error, its code kept as sent.
#[derive(Deserialize)]
struct RpcError<'a> {
    #[serde(borrow)]
    code: &'a RawValue,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Deserialize)]
struct PromptParams<'a> {
    #[serde(borrow)]
    prompt: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
struct TextContent {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct PromptResult {
    #[serde(rename = "stopReason", default)]
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct SessionParams {
    #[serde(rename = "sessionId", default)]
    session_id: Option<String>,
}

#[derive(Deserialize)]
struct NewSession {
    #[serde(rename = "sessionId", default)]
    session_id: Option<String>,
    #[serde(default)]
    models: Option<Models>,
}

#[derive(Deserialize)]
struct Models {
    #[serde(rename = "currentModelId", default)]
    current_model_id: Option<String>,
}

#[derive(Deserialize)]
struct UpdateParams<'a> {
    #[serde(borrow)]
    update: &'a RawValue,
}

#[derive(Deserialize)]
struct UpdateHead {
    #[serde(rename = "sessionUpdate")]
    session_update: String,
}

#[derive(Deserialize)]
struct Chunk {
    content: TextContent,
}

#[derive(Deserialize)]
struct ToolFields<'a> {
    #[serde(rename = "toolCallId")]
    tool_call_id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(borrow, default)]
    content: Option<&'a RawValue>,
    #[serde(borrow, default)]
    locations: Option<&'a RawValue>,
    #[serde(rename = "rawInput", borrow, default)]
    raw_input: Option<&'a RawValue>,
    #[serde(rename = "rawOutput", borrow, default)]
    raw_output: Option<&'a RawValue>,
    /// The agent's own data about the call, such as Grok's `x.ai/tool`.
    #[serde(rename = "_meta", borrow, default)]
    meta: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct ToolContent {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    content: Option<TextContent>,
}

/// A permission request, its tool call and options kept as their text.
#[derive(Deserialize)]
struct PermissionParams<'a> {
    #[serde(rename = "toolCall", borrow)]
    tool_call: &'a RawValue,
    #[serde(borrow, default)]
    options: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
struct PermissionOption {
    #[serde(rename = "optionId")]
    option_id: String,
    kind: String,
}

#[derive(Deserialize)]
struct PermissionResult<'a> {
    #[serde(borrow)]
    outcome: &'a RawValue,
}

#[derive(Deserialize)]
struct PermissionOutcome {
    outcome: String,
    #[serde(rename = "optionId", default)]
    option_id: Option<String>,
}

/// Grok's question, its questions kept as their text.
#[derive(Deserialize)]
struct AskParams<'a> {
    #[serde(rename = "toolCallId", default)]
    tool_call_id: Option<String>,
    #[serde(borrow)]
    questions: &'a RawValue,
}

#[derive(Deserialize)]
struct AskResult {
    #[serde(default)]
    outcome: Option<String>,
    #[serde(default)]
    answers: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Completed {
    #[serde(default)]
    usage: Option<Value>,
}

#[derive(Deserialize)]
struct TurnCompleted {
    #[serde(default)]
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct ModelChanged {
    #[serde(default)]
    model_id: Option<String>,
}
