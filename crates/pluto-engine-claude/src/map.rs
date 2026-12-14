//! The mapping of Claude Code's `stream-json` traffic into the session log, pure: frames in,
//! entries out (docs/adr/0079-pluto-drives-the-vendors-agents-first.md,
//! docs/adr/0076-the-session-logs-format.md).
//!
//! Claude Code runs its own model calls and tools, so the mapping writes the family of effects an
//! engine reports, never an intent: `model.block` for each finished content block, taken whole
//! from the `assistant` frame at the index its `content_block_start` gave it; `model.reported`
//! once a message's blocks are written, with the message's own usage; `action.reported` for each
//! tool result. A person's message starts a turn (`turn.start`, `message.user`), the `result`
//! frame ends it (`turn.end`). `can_use_tool` requests become `approval.request`, or
//! `question.asked` for `AskUserQuestion`; the client's answers become `approval.answer` and
//! `question.answered`, by whom the mapper is told.
//!
//! Streamed pieces never enter the log: the deltas only keep the open block in memory, so that an
//! interrupt, or a process that stops, writes it marked partial.
//!
//! Nothing a frame says is lost (`pluto_engine::map`'s rule): a frame the mapping does not know is
//! kept whole as `engine.raw`, and a frame it maps is kept raw as well whenever a field of it is
//! carried by no entry, past the fields safe to drop. Here that keeps raw:
//! - `system/init` (its tools, versions, settings) and `result` (the turn's cost and totals), whose
//!   content no kind of version 1 holds;
//! - an `assistant` frame with a block of a type no kind holds, a field past its blocks, model,
//!   usage and ids, a block's own field past those its block holds (a text's `citations`), or a
//!   usage that holds more than counts: `usage` is carried only when every value in it is an
//!   integer, or an object of integers, since only counts become quantities (a service tier, a
//!   region or a speed is text);
//! - a tool results frame whose structured result cannot go into one tool's details (several tool
//!   results, or JSON that does not parse), or that holds more than tool results;
//! - a `can_use_tool` request with more than its tool, input and suggestions, such as a question's
//!   header, its options' descriptions or a multiple choice;
//! - an answer with more than its decision: a decision's classification, rules added, a reason,
//!   an input changed from the one asked;
//! - a prompt with a part no kind holds, such as an image.
//!
//! The stream events' envelope (`ttft_ms`, a display setting, the message's empty fields) is
//! streaming metadata, safe to drop. Each frame's [`Fate`] says what became of it.
//!
//! A tool's structured result (`tool_use_result`) goes whole into its `action.reported`'s details,
//! as JSON, a blob past 32 KiB: a file Claude Code read is then held twice, as the result's text
//! in the output and in the details, as the engine reported both. It is kept so, faithful to what
//! the engine said. The tool uses waiting for their result are bounded by [`OPEN_TOOLS`].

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
use serde::de::IgnoredAny;
use serde_json::Value;
use serde_json::value::RawValue;

use crate::FRAME_MALFORMED;

/// How many tool calls the mapper keeps open at most: those announced and not yet reported.
/// A call leaves the map once reported; at the bound, the oldest open call leaves it, and what
/// comes for it later is kept raw (docs/adr/0059-ownership-cancellation-and-limits.md).
pub const OPEN_TOOLS: usize = 1024;

/// The mapping of one session's traffic, frame by frame. It holds what a frame needs from the ones
/// before: the open turn and message, the tool uses by their ids, the requests waiting for their
/// answer.
pub struct Mapper {
    answers_by: Answerer,
    state: MapState,
    /// Prompts sent while a turn ran, with their blobs: Claude Code runs each after the one before.
    queued: VecDeque<(Vec<UserPart>, Vec<NewBlob>)>,
    message: Option<Message>,
    /// The last message reported, so that a late `assistant` frame of it is not reported twice.
    reported: Option<String>,
    tools: BTreeMap<String, ToolUse>,
    requests: BTreeMap<String, Request>,
}

/// The model's message being received.
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: BTreeMap<String, u64>,
    stop: Option<String>,
    branch: Option<Mark>,
    first_block: Option<Mark>,
    /// The index the next block takes when no `content_block_start` gave it one.
    next_index: u32,
    /// The indices `content_block_start` gave, in order, whose block has not come whole yet: the
    /// next block of an `assistant` frame takes the first.
    started: VecDeque<u32>,
    /// Blocks streamed and not yet written, by their index.
    streamed: BTreeMap<u32, Streamed>,
    /// `message_stop` came while a streamed block was not yet written.
    stopped: bool,
}

/// A block as its streamed pieces built it so far.
struct Streamed {
    piece: Piece,
    /// Its `content_block_stop` came: it is whole.
    whole: bool,
}

enum Piece {
    Text(String),
    Thinking {
        text: String,
        signature: Option<String>,
    },
    Redacted(String),
    ToolUse {
        id: String,
        name: String,
        input: String,
    },
}

/// A block ready to write: the block, the blobs its content names, and for a tool use its id, name
/// and input.
struct Finished {
    block: Block,
    blobs: Vec<NewBlob>,
    tool: Option<NewTool>,
}

struct NewTool {
    id: String,
    name: String,
    input: String,
}

struct ToolUse {
    block: Mark,
    name: String,
    input: String,
    branch: Option<Mark>,
    declined: bool,
}

/// A `can_use_tool` request waiting for its answer.
struct Request {
    mark: Mark,
    /// The input it asked about, which an answer may echo.
    input: Value,
    asked: Asked,
}

enum Asked {
    Approval {
        tool_use_id: Option<String>,
    },
    Question {
        /// Each question's id by its text, which Claude Code keys the answers by.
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
        self.close_message(at, &mut out);
        self.state.turn = None;
        while let Some(message) = self.queued.pop_front() {
            self.state.start_person_turn(&mut out, at, message, None);
            self.state.turn = None;
        }
        self.requests.clear();
        self.reported = None;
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
            queued: VecDeque::new(),
            message: None,
            reported: None,
            tools: BTreeMap::new(),
            requests: BTreeMap::new(),
        }
    }

    fn dispatch(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Fate {
        let head: Head = match self.state.read(out, frame, FRAME_MALFORMED) {
            Ok(head) => head,
            Err(fate) => return fate,
        };
        let kind = head.kind.as_deref().unwrap_or_default();
        let handled = match (frame.from, kind) {
            (Side::Pluto, "user") => self.prompt(frame, out),
            (Side::Pluto, "control_request") => self.client_request(frame, out),
            (Side::Pluto, "control_response") => self.answer(frame, out),
            (Side::Engine, "system") if head.subtype.as_deref() == Some("init") => {
                self.init(frame, out)
            }
            (Side::Engine, "stream_event") => self.stream_event(frame, out),
            (Side::Engine, "assistant") => self.assistant(frame, out),
            (Side::Engine, "user") => self.tool_results(frame, out),
            (Side::Engine, "result") => self.result(frame, out),
            (Side::Engine, "control_request") => self.engine_request(frame, out),
            _ => None,
        };
        handled.unwrap_or_else(|| self.state.raw(out, frame))
    }

    /// A person's message: a turn, or a prompt queued behind the running one.
    fn prompt(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Option<Fate> {
        let prompt: WithMessage<'_> = serde_json::from_str(frame.json).ok()?;
        let message: MessageContent<'_> = serde_json::from_str(prompt.message.get()).ok()?;
        let mut blobs = Vec::new();
        let (parts, parts_whole) = user_parts(message.content, &mut blobs)?;
        let whole = parts_whole
            && carries_all(frame.json, &["type", "message"])
            && carries_all(prompt.message.get(), &["role", "content"]);
        if !whole {
            self.state.raw(out, frame);
        }
        if self.state.turn.is_some() {
            self.queued.push_back((parts, blobs));
            return Some(if whole { Fate::Folded } else { Fate::Mapped });
        }
        self.state
            .start_person_turn(out, frame.at, (parts, blobs), None);
        Some(Fate::Mapped)
    }

    fn client_request(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Option<Fate> {
        let request: WithRequest<'_> = serde_json::from_str(frame.json).ok()?;
        let head: RequestHead = serde_json::from_str(request.request.get()).ok()?;
        if head.subtype.as_deref() != Some("interrupt") {
            return None;
        }
        let whole = carries_all(frame.json, &["type", "request"])
            && carries_all(request.request.get(), &["subtype"]);
        let turn = self.state.turn.as_mut()?;
        turn.stopped = true;
        let before = out.len();
        self.close_message(frame.at, out);
        if !whole {
            self.state.raw(out, frame);
        }
        Some(if out.len() > before {
            Fate::Mapped
        } else {
            Fate::Folded
        })
    }

    /// The client's answer to a `can_use_tool` request.
    fn answer(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Option<Fate> {
        let answer: WithResponse<'_> = serde_json::from_str(frame.json).ok()?;
        let response: AnswerResponse<'_> = serde_json::from_str(answer.response.get()).ok()?;
        let request = self.requests.remove(&response.request_id)?;
        let permission: Option<Permission<'_>> = response
            .response
            .and_then(|response| serde_json::from_str(response.get()).ok());
        let allowed = response.subtype == "success"
            && permission.as_ref().map(|p| p.behavior.as_str()) == Some("allow");
        let echoed = permission
            .as_ref()
            .and_then(|permission| permission.updated_input)
            .and_then(|input| serde_json::from_str::<Value>(input.get()).ok());
        let mut whole = carries_all(frame.json, &["type", "response"])
            && carries_all(answer.response.get(), &["subtype", "response"]);
        match request.asked {
            Asked::Approval { tool_use_id } => {
                let decision = match (response.subtype.as_str(), &permission) {
                    ("success", Some(permission)) => match permission.behavior.as_str() {
                        "allow"
                            if permission
                                .updated_permissions
                                .is_some_and(|rules| rules > 0) =>
                        {
                            "accept-always".to_owned()
                        }
                        "allow" => "accept".to_owned(),
                        "deny" => "decline".to_owned(),
                        other => other.to_owned(),
                    },
                    (subtype, _) => subtype.to_owned(),
                };
                // The input given back is carried when it is the one asked about.
                let input_echoed = echoed.is_none_or(|input| input == request.input);
                whole &= input_echoed
                    && response.response.is_none_or(|response| {
                        carries_all(response.get(), &["behavior", "updatedInput"])
                    });
                if !allowed && let Some(tool) = tool_use_id.and_then(|id| self.tools.get_mut(&id)) {
                    tool.declined = true;
                }
                let body = Body::ApprovalAnswer(ApprovalAnswer {
                    decision,
                    by: self.answers_by.clone(),
                });
                let made = Made::new(frame.at, body).with_ref("request", Some(request.mark));
                self.state.make(out, made);
            }
            Asked::Question { ids } => {
                let given = echoed
                    .as_ref()
                    .and_then(|input| serde_json::from_value::<Answers>(input.clone()).ok());
                // The questions given back are an echo of those asked: only the answers are new.
                whole &= allowed
                    && given.as_ref().is_some_and(|given| {
                        given.questions.as_ref().is_none_or(|questions| {
                            Some(questions) == request.input.get("questions")
                        }) && given.rest.is_empty()
                    })
                    && response.response.is_none_or(|response| {
                        carries_all(response.get(), &["behavior", "updatedInput"])
                    });
                let mut blobs = Vec::new();
                let answers = answers_by_id(
                    given.map(|given| given.answers).unwrap_or_default(),
                    &ids,
                    &mut blobs,
                );
                let body = Body::QuestionAnswered(QuestionAnswered {
                    answers,
                    by: self.answers_by.clone(),
                });
                let made = Made::new(frame.at, body)
                    .with_ref("question", Some(request.mark))
                    .with_blobs(blobs);
                self.state.make(out, made);
            }
        }
        if !whole {
            self.state.raw(out, frame);
        }
        Some(Fate::Mapped)
    }

    /// `system/init`: the engine's own session id, written when it is new or changed; the frame
    /// is kept raw too, for its tools, versions and settings, which `engine.capabilities` will
    /// hold at Stage 3.
    fn init(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Option<Fate> {
        let init: Init = serde_json::from_str(frame.json).ok()?;
        let wrote = init
            .session_id
            .is_some_and(|id| self.state.engine_session(out, frame.at, id));
        self.state.raw(out, frame);
        Some(if wrote { Fate::Mapped } else { Fate::Raw })
    }

    fn branch_of(&self, parent_tool_use_id: Option<&str>) -> Option<Mark> {
        parent_tool_use_id
            .and_then(|id| self.tools.get(id))
            .map(|tool| tool.block)
    }

    fn open_message(
        &mut self,
        id: Option<String>,
        model: Option<String>,
        usage: Option<&Value>,
        branch: Option<Mark>,
    ) {
        let mut flat = BTreeMap::new();
        if let Some(usage) = usage {
            flatten_usage(usage, &mut flat);
        }
        self.message = Some(Message {
            id,
            model,
            usage: flat,
            stop: None,
            branch,
            first_block: None,
            next_index: 0,
            started: VecDeque::new(),
            streamed: BTreeMap::new(),
            stopped: false,
        });
    }

    fn stream_event(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Option<Fate> {
        let stream: StreamEvent<'_> = serde_json::from_str(frame.json).ok()?;
        let event = stream.event.get();
        let head: Head = serde_json::from_str(event).ok()?;
        match head.kind.as_deref()? {
            "message_start" => {
                let start: MessageStart = serde_json::from_str(event).ok()?;
                self.state.ensure_turn(out, frame.at);
                self.close_message(frame.at, out);
                let branch = self.branch_of(stream.parent_tool_use_id.as_deref());
                let message = start.message;
                self.open_message(message.id, message.model, message.usage.as_ref(), branch);
                Some(if out.is_empty() {
                    Fate::Folded
                } else {
                    Fate::Mapped
                })
            }
            "content_block_start" => {
                let start: BlockStart<'_> = serde_json::from_str(event).ok()?;
                if let Some(message) = self.message.as_mut() {
                    // Every block takes its place, those of a type no kind holds too.
                    message.started.push_back(start.index);
                    if let Some(piece) = streamed_piece(start.content_block) {
                        let streamed = Streamed {
                            piece,
                            whole: false,
                        };
                        message.streamed.insert(start.index, streamed);
                    }
                }
                Some(Fate::Dropped(Dropped::StreamedPiece))
            }
            "content_block_delta" => {
                let delta: BlockDelta = serde_json::from_str(event).ok()?;
                if let Some(streamed) = self
                    .message
                    .as_mut()
                    .and_then(|message| message.streamed.get_mut(&delta.index))
                {
                    add_delta(&mut streamed.piece, delta.delta);
                }
                Some(Fate::Dropped(Dropped::StreamedPiece))
            }
            "content_block_stop" => {
                let stop: BlockStop = serde_json::from_str(event).ok()?;
                if let Some(streamed) = self
                    .message
                    .as_mut()
                    .and_then(|message| message.streamed.get_mut(&stop.index))
                {
                    streamed.whole = true;
                }
                Some(Fate::Dropped(Dropped::StreamedPiece))
            }
            "message_delta" => {
                let delta: MessageDelta = serde_json::from_str(event).ok()?;
                let message = self.message.as_mut()?;
                if let Some(stop) = delta.delta.and_then(|delta| delta.stop_reason) {
                    message.stop = Some(stop);
                }
                // Its counts are the message's so far, not an increment: the last one stands.
                if let Some(usage) = &delta.usage {
                    flatten_usage(usage, &mut message.usage);
                }
                Some(Fate::Folded)
            }
            "message_stop" => {
                let message = self.message.as_mut()?;
                if message.streamed.is_empty() {
                    self.close_message(frame.at, out);
                    Some(Fate::Mapped)
                } else {
                    // Its last blocks come whole in an `assistant` frame still on its way.
                    message.stopped = true;
                    Some(Fate::Folded)
                }
            }
            _ => None,
        }
    }

    /// The index the next whole block takes: the one its `content_block_start` gave, or the next.
    fn next_block_index(&mut self) -> u32 {
        let Some(open) = self.message.as_mut() else {
            return 0;
        };
        let index = open.started.pop_front().unwrap_or(open.next_index);
        open.streamed.remove(&index);
        open.next_index = open.next_index.max(index.saturating_add(1));
        index
    }

    /// An `assistant` frame: finished blocks of the model's message.
    fn assistant(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Option<Fate> {
        let assistant: WithMessage<'_> = serde_json::from_str(frame.json).ok()?;
        let message: AssistantMessage<'_> = serde_json::from_str(assistant.message.get()).ok()?;
        if message.id.is_some() && message.id == self.reported {
            return None;
        }
        let mut whole = carries_all(frame.json, &["type", "message"])
            && carries_all(
                assistant.message.get(),
                &["type", "role", "model", "content", "usage"],
            )
            && message.usage.as_ref().is_none_or(counts_only);
        self.state.ensure_turn(out, frame.at);
        let same = self
            .message
            .as_ref()
            .is_some_and(|open| open.id == message.id);
        if !same {
            self.close_message(frame.at, out);
            let branch = self.branch_of(assistant.parent_tool_use_id.as_deref());
            self.open_message(message.id, message.model, message.usage.as_ref(), branch);
        } else if let Some(open) = self.message.as_mut()
            && open.usage.is_empty()
            && let Some(usage) = &message.usage
        {
            flatten_usage(usage, &mut open.usage);
        }
        for raw in message.content {
            // Each block takes its index, those that no kind holds too, which are kept raw.
            let index = self.next_block_index();
            match finished_block(raw) {
                Some(finished) => {
                    whole &= block_carried(raw);
                    self.write_block(frame.at, out, index, false, finished);
                }
                None => whole = false,
            }
        }
        if !whole {
            self.state.raw(out, frame);
        }
        if self
            .message
            .as_ref()
            .is_some_and(|open| open.stopped && open.streamed.is_empty())
        {
            self.close_message(frame.at, out);
        }
        Some(Fate::Mapped)
    }

    fn write_block(
        &mut self,
        at: UnixMillis,
        out: &mut Vec<Made>,
        index: u32,
        partial: bool,
        finished: Finished,
    ) {
        let branch = self.message.as_ref().and_then(|open| open.branch);
        let body = Body::ModelBlock(ModelBlock {
            index,
            block: finished.block,
            partial,
        });
        let made = Made::new(at, body)
            .in_branch(branch)
            .with_blobs(finished.blobs);
        let mark = self.state.make(out, made);
        if let Some(open) = self.message.as_mut() {
            open.first_block.get_or_insert(mark);
            open.next_index = open.next_index.max(index.saturating_add(1));
        }
        if let Some(NewTool { id, name, input }) = finished.tool {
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
                id,
                ToolUse {
                    block: mark,
                    name,
                    input,
                    branch,
                    declined: false,
                },
            );
        }
    }

    /// Ends the open message: its streamed blocks not yet written are written, partial unless
    /// their stop came, then the message is reported with its usage.
    fn close_message(&mut self, at: UnixMillis, out: &mut Vec<Made>) {
        let Some(open) = self.message.as_mut() else {
            return;
        };
        let streamed = std::mem::take(&mut open.streamed);
        for (index, streamed) in streamed {
            self.write_block(
                at,
                out,
                index,
                !streamed.whole,
                block_of_piece(streamed.piece),
            );
        }
        let Some(message) = self.message.take() else {
            return;
        };
        let body = Body::ModelReported(ModelReported {
            id: message.id.clone(),
            model: message.model,
            stop: message.stop,
            usage: quantities(&message.usage),
            derived: false,
            cost: None,
        });
        self.state.make(
            out,
            Made::new(at, body)
                .with_ref("from", message.first_block)
                .in_branch(message.branch),
        );
        self.reported = message.id;
    }

    /// An engine's `user` frame: the results of the tools it ran.
    fn tool_results(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Option<Fate> {
        let results: WithMessage<'_> = serde_json::from_str(frame.json).ok()?;
        let message: MessageContent<'_> = serde_json::from_str(results.message.get()).ok()?;
        let blocks: Vec<&RawValue> = serde_json::from_str(message.content.get()).ok()?;
        let mut found = Vec::new();
        let mut whole = carries_all(frame.json, &["type", "message", "tool_use_result"])
            && carries_all(results.message.get(), &["role", "content"]);
        for raw in &blocks {
            let head: Head = serde_json::from_str(raw.get()).ok()?;
            match head.kind.as_deref() {
                Some("tool_result") => match serde_json::from_str::<ToolResult<'_>>(raw.get()) {
                    Ok(result) if self.tools.contains_key(&result.tool_use_id) => {
                        whole &= carries_all(raw.get(), &["type", "content", "is_error"]);
                        found.push(result);
                    }
                    _ => whole = false,
                },
                _ => whole = false,
            }
        }
        if found.is_empty() {
            return None;
        }
        self.state.ensure_turn(out, frame.at);
        self.close_message(frame.at, out);
        // The structured result the frame carries belongs to its one tool result; with several,
        // it goes to no tool's details and the frame is kept raw.
        let details_json = match (found.len(), results.tool_use_result) {
            (_, None) => None,
            (1, Some(raw)) => Some(raw),
            (_, Some(_)) => {
                whole = false;
                None
            }
        };
        for result in found {
            // A reported call leaves the map: a second result for it is kept raw.
            let Some(tool) = self.tools.remove(&result.tool_use_id) else {
                whole = false;
                continue;
            };
            let status = match (result.is_error, tool.declined) {
                (true, true) => "declined",
                (true, false) => "failed",
                (false, _) => "completed",
            };
            let mut blobs = Vec::new();
            // JSON that does not parse goes to no details, and the frame is kept raw.
            let details = details_json
                .and_then(|raw| JsonContent::from_json_text(raw.get(), &mut blobs).ok());
            whole &= details_json.is_none() || details.is_some();
            let (output, output_whole) = match result.content {
                Some(content) => {
                    let (text, all_text) = result_text(content);
                    (Some(Content::text(text, &mut blobs)), all_text)
                }
                None => (None, true),
            };
            whole &= output_whole;
            let body = Body::ActionReported(ActionReported {
                id: Some(result.tool_use_id.clone()),
                name: tool.name,
                input: Content::text(tool.input, &mut blobs),
                status: status.to_owned(),
                output,
                details,
            });
            let made = Made::new(frame.at, body)
                .with_ref("block", Some(tool.block))
                .in_branch(tool.branch)
                .with_blobs(blobs);
            self.state.make(out, made);
        }
        if !whole {
            self.state.raw(out, frame);
        }
        Some(Fate::Mapped)
    }

    /// `result`: the turn's end. The frame is kept raw first, for the turn's cost and totals,
    /// which no kind of version 1 holds; then a failure's error, and `turn.end`.
    fn result(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Option<Fate> {
        let result: ResultFrame = serde_json::from_str(frame.json).ok()?;
        self.close_message(frame.at, out);
        self.state.raw(out, frame);
        if let Some(turn) = self.state.turn.take() {
            let success = result.subtype.as_deref() == Some("success") && !result.is_error;
            let outcome = if success {
                TurnOutcome::Completed
            } else if turn.stopped {
                TurnOutcome::Interrupted
            } else {
                TurnOutcome::Failed
            };
            if outcome == TurnOutcome::Failed {
                let text = result
                    .result
                    .or_else(|| result.errors.map(|errors| errors.to_string()));
                // A failure reported as `success` with `is_error`, or with no subtype, is an
                // `error`: its code never says it succeeded.
                let code = result
                    .subtype
                    .filter(|subtype| subtype != "success")
                    .unwrap_or_else(|| "error".to_owned());
                let mut blobs = Vec::new();
                let body = Body::Error(ErrorEntry {
                    code,
                    from: ErrorSource::Engine,
                    message: text.map(|text| Content::text(text, &mut blobs)),
                });
                self.state
                    .make(out, Made::new(frame.at, body).with_blobs(blobs));
            }
            let end = Body::TurnEnd(TurnEnd { outcome });
            let made = Made::new(frame.at, end).with_ref("turn", Some(turn.mark));
            self.state.make(out, made);
        }
        if let Some(message) = self.queued.pop_front() {
            self.state.start_person_turn(out, frame.at, message, None);
        }
        Some(Fate::Mapped)
    }

    /// A request from the engine: `can_use_tool`, an approval or, for `AskUserQuestion`, a
    /// question to the owner.
    fn engine_request(&mut self, frame: Frame<'_>, out: &mut Vec<Made>) -> Option<Fate> {
        let request: WithRequest<'_> = serde_json::from_str(frame.json).ok()?;
        let request_id = request.request_id?;
        let asked: CanUseTool<'_> = serde_json::from_str(request.request.get()).ok()?;
        if asked.subtype != "can_use_tool" {
            return None;
        }
        let tool_name = asked.tool_name?;
        let input = asked.input.map_or("null", RawValue::get);
        let tool = asked
            .tool_use_id
            .as_deref()
            .and_then(|id| self.tools.get(id));
        let block = tool.map(|tool| tool.block);
        let branch = tool.and_then(|tool| tool.branch);
        let mut whole = carries_all(frame.json, &["type", "request"])
            && carries_all(request.request.get(), &["subtype", "tool_name", "input"]);
        self.state.ensure_turn(out, frame.at);
        let questions = (tool_name == "AskUserQuestion")
            .then(|| serde_json::from_str::<AskInput<'_>>(input).ok())
            .flatten()
            .and_then(|ask| {
                let wire = serde_json::from_str::<Vec<WireQuestion>>(ask.questions.get()).ok()?;
                Some((ask.questions, wire))
            });
        let mut blobs = Vec::new();
        let (body, asked_kind) = match questions {
            Some((raw, wire)) => {
                whole &= carries_all(input, &["questions"]) && questions_carried(raw.get());
                let (questions, ids) = questions_of(wire, &mut blobs);
                (
                    Body::QuestionAsked(QuestionAsked { questions }),
                    Asked::Question { ids },
                )
            }
            None => {
                let body = Body::ApprovalRequest(ApprovalRequest {
                    request: request_kind(&tool_name).to_owned(),
                    action: None,
                    detail: Some(Content::text(input.to_owned(), &mut blobs)),
                });
                let tool_use_id = asked.tool_use_id.clone();
                (body, Asked::Approval { tool_use_id })
            }
        };
        let made = Made::new(frame.at, body)
            .with_ref("block", block)
            .in_branch(branch)
            .with_blobs(blobs);
        let mark = self.state.make(out, made);
        if !whole {
            self.state.raw(out, frame);
        }
        let pending = Request {
            mark,
            input: serde_json::from_str(input).unwrap_or(Value::Null),
            asked: asked_kind,
        };
        self.requests.insert(request_id, pending);
        Some(Fate::Mapped)
    }
}

/// Whether a usage holds counts only: integers, or objects of them. Only counts become
/// quantities; any other value is carried by no entry.
fn counts_only(usage: &Value) -> bool {
    match usage {
        Value::Object(fields) => fields.values().all(|value| match value {
            Value::Number(number) => number.is_u64(),
            Value::Object(_) => counts_only(value),
            _ => false,
        }),
        _ => false,
    }
}

/// Whether a block of a known type carries nothing past what its `model.block` holds.
fn block_carried(raw: &RawValue) -> bool {
    let fields: &[&str] = match serde_json::from_str::<Head>(raw.get())
        .ok()
        .and_then(|head| head.kind)
        .as_deref()
    {
        Some("text") => &["type", "text"],
        Some("thinking") => &["type", "thinking", "signature"],
        Some("redacted_thinking") => &["type", "data"],
        Some("tool_use") => &["type", "name", "input"],
        _ => return false,
    };
    carries_all(raw.get(), fields)
}

/// What an approval's request asks for, by Claude Code's tool.
fn request_kind(tool_name: &str) -> &'static str {
    match tool_name {
        "Bash" => "command",
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => "file-change",
        "WebFetch" | "WebSearch" => "network",
        _ => "tool",
    }
}

/// A person's message's parts, and whether every part was one a kind holds. `None` when the
/// content is neither a text nor a list of blocks.
fn user_parts(content: &RawValue, blobs: &mut Vec<NewBlob>) -> Option<(Vec<UserPart>, bool)> {
    if let Ok(text) = serde_json::from_str::<String>(content.get()) {
        let text = Content::text(text, blobs);
        return Some((vec![UserPart::Text { text }], true));
    }
    let blocks: Vec<&RawValue> = serde_json::from_str(content.get()).ok()?;
    let mut parts = Vec::new();
    let mut whole = true;
    for block in blocks {
        match serde_json::from_str::<TextBlock>(block.get()) {
            Ok(text) if text.kind == "text" => parts.push(UserPart::Text {
                text: Content::text(text.text, blobs),
            }),
            _ => whole = false,
        }
    }
    Some((parts, whole))
}

/// A tool result's content as text, and whether it was text only.
fn result_text(content: &RawValue) -> (String, bool) {
    if let Ok(text) = serde_json::from_str::<String>(content.get()) {
        return (text, true);
    }
    let Ok(blocks) = serde_json::from_str::<Vec<&RawValue>>(content.get()) else {
        return (content.get().to_owned(), false);
    };
    let mut texts = Vec::new();
    let mut whole = true;
    for block in blocks {
        match serde_json::from_str::<TextBlock>(block.get()) {
            Ok(text) if text.kind == "text" => texts.push(text.text),
            _ => whole = false,
        }
    }
    (texts.join("\n"), whole)
}

/// A finished block of an `assistant` frame; `None` for a block of a type no kind holds.
fn finished_block(raw: &RawValue) -> Option<Finished> {
    let head: Head = serde_json::from_str(raw.get()).ok()?;
    let mut blobs = Vec::new();
    let (block, tool) = match head.kind.as_deref()? {
        "text" => {
            let text: TextBlock = serde_json::from_str(raw.get()).ok()?;
            let text = Content::text(text.text, &mut blobs);
            (Block::Text { text }, None)
        }
        "thinking" => {
            let thinking: ThinkingBlock = serde_json::from_str(raw.get()).ok()?;
            let block = Block::Reasoning {
                text: Content::text(thinking.thinking, &mut blobs),
                signature: thinking
                    .signature
                    .map(|signature| Content::text(signature, &mut blobs)),
            };
            (block, None)
        }
        "redacted_thinking" => {
            let redacted: RedactedBlock = serde_json::from_str(raw.get()).ok()?;
            let data = Content::text(redacted.data, &mut blobs);
            (Block::RedactedReasoning { data }, None)
        }
        "tool_use" => {
            let tool: ToolUseBlock<'_> = serde_json::from_str(raw.get()).ok()?;
            let input = tool.input.get().to_owned();
            let block = Block::ToolUse {
                id: Some(tool.id.clone()),
                name: tool.name.clone(),
                input: Content::text(input.clone(), &mut blobs),
            };
            let tool = NewTool {
                id: tool.id,
                name: tool.name,
                input,
            };
            (block, Some(tool))
        }
        _ => return None,
    };
    Some(Finished { block, blobs, tool })
}

/// The piece a streamed block starts from.
fn streamed_piece(raw: &RawValue) -> Option<Piece> {
    let head: Head = serde_json::from_str(raw.get()).ok()?;
    match head.kind.as_deref()? {
        "text" => {
            let text: TextBlock = serde_json::from_str(raw.get()).ok()?;
            Some(Piece::Text(text.text))
        }
        "thinking" => {
            let thinking: ThinkingBlock = serde_json::from_str(raw.get()).ok()?;
            Some(Piece::Thinking {
                text: thinking.thinking,
                signature: thinking.signature,
            })
        }
        "redacted_thinking" => {
            let redacted: RedactedBlock = serde_json::from_str(raw.get()).ok()?;
            Some(Piece::Redacted(redacted.data))
        }
        "tool_use" => {
            let tool: ToolUseBlock<'_> = serde_json::from_str(raw.get()).ok()?;
            Some(Piece::ToolUse {
                id: tool.id,
                name: tool.name,
                input: String::new(),
            })
        }
        _ => None,
    }
}

fn add_delta(piece: &mut Piece, delta: Delta) {
    match (piece, delta) {
        (Piece::Text(text), Delta::Text { text: more }) => text.push_str(&more),
        (Piece::Thinking { text, .. }, Delta::Thinking { thinking }) => text.push_str(&thinking),
        (Piece::Thinking { signature, .. }, Delta::Signature { signature: given }) => {
            *signature = Some(given);
        }
        (Piece::ToolUse { input, .. }, Delta::InputJson { partial_json }) => {
            input.push_str(&partial_json);
        }
        _ => {}
    }
}

/// The block a streamed piece built. A tool use streamed without input has the empty object, as
/// its start gave it.
fn block_of_piece(piece: Piece) -> Finished {
    let mut blobs = Vec::new();
    let (block, tool) = match piece {
        Piece::Text(text) => {
            let text = Content::text(text, &mut blobs);
            (Block::Text { text }, None)
        }
        Piece::Thinking { text, signature } => {
            let text = Content::text(text, &mut blobs);
            let signature = signature.map(|signature| Content::text(signature, &mut blobs));
            (Block::Reasoning { text, signature }, None)
        }
        Piece::Redacted(data) => {
            let data = Content::text(data, &mut blobs);
            (Block::RedactedReasoning { data }, None)
        }
        Piece::ToolUse { id, name, input } => {
            let input = if input.is_empty() {
                "{}".to_owned()
            } else {
                input
            };
            let block = Block::ToolUse {
                id: Some(id.clone()),
                name: name.clone(),
                input: Content::text(input.clone(), &mut blobs),
            };
            (block, Some(NewTool { id, name, input }))
        }
    };
    Finished { block, blobs, tool }
}

// The frames' shapes, as far as the mapping reads them. Unknown fields are ignored: a frame keeps
// what the mapping does not read in `engine.raw` when no kind holds it.

#[derive(Deserialize)]
struct Head {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    subtype: Option<String>,
}

/// A frame around a `message`, kept as its text so that its fields can be checked: a prompt, an
/// `assistant` frame, a tool results frame.
#[derive(Deserialize)]
struct WithMessage<'a> {
    #[serde(borrow)]
    message: &'a RawValue,
    #[serde(default)]
    parent_tool_use_id: Option<String>,
    #[serde(borrow, default)]
    tool_use_result: Option<&'a RawValue>,
}

/// A message's content: a text, or a list of blocks.
#[derive(Deserialize)]
struct MessageContent<'a> {
    #[serde(borrow)]
    content: &'a RawValue,
}

#[derive(Deserialize)]
struct TextBlock {
    #[serde(rename = "type")]
    kind: String,
    text: String,
}

#[derive(Deserialize)]
struct ThinkingBlock {
    #[serde(default)]
    thinking: String,
    #[serde(default)]
    signature: Option<String>,
}

#[derive(Deserialize)]
struct RedactedBlock {
    data: String,
}

#[derive(Deserialize)]
struct ToolUseBlock<'a> {
    id: String,
    name: String,
    #[serde(borrow)]
    input: &'a RawValue,
}

/// A control request, its `request` kept as its text.
#[derive(Deserialize)]
struct WithRequest<'a> {
    #[serde(default)]
    request_id: Option<String>,
    #[serde(borrow)]
    request: &'a RawValue,
}

#[derive(Deserialize)]
struct RequestHead {
    #[serde(default)]
    subtype: Option<String>,
}

/// A control response, its `response` kept as its text.
#[derive(Deserialize)]
struct WithResponse<'a> {
    #[serde(borrow)]
    response: &'a RawValue,
}

#[derive(Deserialize)]
struct AnswerResponse<'a> {
    subtype: String,
    request_id: String,
    #[serde(borrow, default)]
    response: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Permission<'a> {
    behavior: String,
    #[serde(rename = "updatedInput", borrow, default)]
    updated_input: Option<&'a RawValue>,
    /// How many rules the answer added for later calls; only their count is read.
    #[serde(
        rename = "updatedPermissions",
        default,
        deserialize_with = "count_items"
    )]
    updated_permissions: Option<usize>,
}

fn count_items<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<usize>, D::Error> {
    let items = Option::<Vec<IgnoredAny>>::deserialize(deserializer)?;
    Ok(items.map(|items| items.len()))
}

/// The input an answer to `AskUserQuestion` gives back: the questions asked, their answers, and
/// anything else, which is not carried.
#[derive(Deserialize)]
struct Answers {
    #[serde(default)]
    questions: Option<Value>,
    #[serde(default)]
    answers: BTreeMap<String, Value>,
    #[serde(flatten)]
    rest: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Init {
    #[serde(default)]
    session_id: Option<String>,
}

#[derive(Deserialize)]
struct StreamEvent<'a> {
    #[serde(borrow)]
    event: &'a RawValue,
    #[serde(default)]
    parent_tool_use_id: Option<String>,
}

#[derive(Deserialize)]
struct MessageStart {
    message: StartedMessage,
}

#[derive(Deserialize)]
struct StartedMessage {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    usage: Option<Value>,
}

#[derive(Deserialize)]
struct BlockStart<'a> {
    index: u32,
    #[serde(borrow)]
    content_block: &'a RawValue,
}

#[derive(Deserialize)]
struct BlockDelta {
    index: u32,
    delta: Delta,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Delta {
    #[serde(rename = "text_delta")]
    Text { text: String },
    #[serde(rename = "thinking_delta")]
    Thinking { thinking: String },
    #[serde(rename = "signature_delta")]
    Signature { signature: String },
    #[serde(rename = "input_json_delta")]
    InputJson { partial_json: String },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct BlockStop {
    index: u32,
}

#[derive(Deserialize)]
struct MessageDelta {
    #[serde(default)]
    delta: Option<StopDelta>,
    #[serde(default)]
    usage: Option<Value>,
}

#[derive(Deserialize)]
struct StopDelta {
    #[serde(default)]
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct AssistantMessage<'a> {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(borrow, default)]
    content: Vec<&'a RawValue>,
    #[serde(default)]
    usage: Option<Value>,
}

#[derive(Deserialize)]
struct ToolResult<'a> {
    tool_use_id: String,
    #[serde(borrow, default)]
    content: Option<&'a RawValue>,
    #[serde(default)]
    is_error: bool,
}

#[derive(Deserialize)]
struct ResultFrame {
    #[serde(default)]
    subtype: Option<String>,
    #[serde(default)]
    is_error: bool,
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    errors: Option<Value>,
}

#[derive(Deserialize)]
struct CanUseTool<'a> {
    subtype: String,
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(borrow, default)]
    input: Option<&'a RawValue>,
    #[serde(default)]
    tool_use_id: Option<String>,
}

/// `AskUserQuestion`'s input, its questions kept as their text.
#[derive(Deserialize)]
struct AskInput<'a> {
    #[serde(borrow)]
    questions: &'a RawValue,
}
