//! The two views of a log: the thread a person reads, and the context a model receives
//! (docs/adr/0033-one-pluto-agent-process-per-session.md, docs/adr/0076-the-session-logs-format.md).
//!
//! Both are built from entries in seq order, and from nothing else. Neither reads blobs: content
//! stays as the entries hold it, inline or by reference, and the caller fetches what it shows.

use std::collections::BTreeMap;

use crate::content::{Content, JsonContent};
use crate::entry::{Body, Entry};
use crate::kinds::{Answerer, Block, From, Origin, Question, TurnOutcome, UserPart};

/// The status of a tool call whose session stopped before its outcome: "interrupted, outcome
/// unknown"; it is never run again (docs/adr/0065-the-session-logs-lasting-rules.md).
pub const INTERRUPTED: &str = "interrupted";

/// The thread as a person reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Thread {
    /// Where the log comes from.
    pub origin: Option<Origin>,
    /// Each run of a process on the session: its start, then each resume.
    pub sessions: Vec<ThreadSession>,
}

/// One run of a process on the session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadSession {
    /// Whether it resumed the session rather than started it.
    pub resumed: bool,
    /// The engine's own id for the session, the last one it gave, kept across a resume until it
    /// changes.
    pub engine_session: Option<String>,
    /// Its turns.
    pub turns: Vec<Turn>,
    /// What happened outside a turn, in order: before its first turn, or after one ended and
    /// before the next, such as an engine that failed to start, or an entry of an unknown kind.
    pub items: Vec<Item>,
}

/// One turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    /// The seq of its `turn.start`.
    pub seq: u64,
    /// Who started it.
    pub from: From,
    /// What the person sent, if anything.
    pub prompt: Vec<UserPart>,
    /// How it ended; `None` while it runs, or when the log stops inside it.
    pub outcome: Option<TurnOutcome>,
    /// What happened in it, in order.
    pub items: Vec<Item>,
}

/// One thing a person sees in a turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// The model's text.
    Text {
        /// The text.
        text: Content,
        /// Whether it was cut short.
        partial: bool,
    },
    /// The model's reasoning, which an interface may fold.
    Reasoning {
        /// The reasoning.
        text: Content,
    },
    /// A tool call, from its request to its result.
    Tool(Tool),
    /// A request for approval.
    Approval {
        /// The seq of its `approval.request`.
        seq: u64,
        /// What it asks for.
        request: String,
        /// The seq that keys the tool call it is about, if any.
        tool: Option<u64>,
        /// The answer, once given.
        answer: Option<(String, Answerer)>,
    },
    /// Questions to the owner.
    Question {
        /// The seq of its `question.asked`.
        seq: u64,
        /// The questions.
        questions: Vec<Question>,
        /// The answers, once given.
        answer: Option<(BTreeMap<String, Content>, Answerer)>,
    },
    /// An error.
    Error {
        /// Its code.
        code: String,
        /// Its text.
        message: Option<Content>,
    },
    /// An entry of a kind this version does not know.
    Unknown {
        /// Its seq.
        seq: u64,
        /// Its kind.
        kind: String,
        /// Its class.
        critical: bool,
    },
}

/// A tool call as a person sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    /// The seq that keys it: its tool use's block, or its report when no block came first.
    pub key: u64,
    /// The provider's or engine's id for the call.
    pub id: Option<String>,
    /// The tool's name.
    pub name: String,
    /// Its input.
    pub input: Content,
    /// Its status: `None` until its result or report comes.
    pub status: Option<String>,
    /// Its output.
    pub output: Option<Content>,
    /// Its details by type.
    pub details: Option<JsonContent>,
    /// Whether the engine ran it by itself.
    pub reported: bool,
}

impl Thread {
    /// The thread `entries` hold, in seq order.
    pub fn of<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Self {
        let mut thread = Thread::default();
        // Each action's intent names the tool use it answers; its outcome names only the intent.
        let mut intents: BTreeMap<u64, u64> = BTreeMap::new();
        for entry in entries {
            if let (Body::ActionIntent(_), Some(&block)) = (&entry.body, entry.refs.get("block")) {
                intents.insert(entry.seq, block);
            }
            let block = entry
                .refs
                .get("intent")
                .and_then(|intent| intents.get(intent))
                .copied();
            thread.add(entry, block);
        }
        thread
    }

    fn session(&mut self) -> &mut ThreadSession {
        if self.sessions.is_empty() {
            self.sessions.push(ThreadSession::default());
        }
        let last = self.sessions.len() - 1;
        &mut self.sessions[last]
    }

    fn turn(&mut self) -> Option<&mut Turn> {
        self.sessions.last_mut()?.turns.last_mut()
    }

    /// Where an item goes: the running turn's items, or the session's own when no turn runs.
    fn items(&mut self) -> &mut Vec<Item> {
        let session = self.session();
        let running = session
            .turns
            .last()
            .is_some_and(|turn| turn.outcome.is_none());
        match session.turns.last_mut() {
            Some(turn) if running => &mut turn.items,
            _ => &mut session.items,
        }
    }

    /// Every item, the latest session first, each session's own items after its turns'.
    fn all_items(&mut self) -> impl Iterator<Item = &mut Item> {
        self.sessions.iter_mut().rev().flat_map(|session| {
            session
                .turns
                .iter_mut()
                .rev()
                .flat_map(|turn| turn.items.iter_mut())
                .chain(session.items.iter_mut())
        })
    }

    fn tool(&mut self, key: u64) -> Option<&mut Tool> {
        self.all_items().find_map(|item| match item {
            Item::Tool(tool) if tool.key == key => Some(tool),
            _ => None,
        })
    }

    fn add(&mut self, entry: &Entry, intent_block: Option<u64>) {
        let reference = |name: &str| entry.refs.get(name).copied();
        match &entry.body {
            Body::SessionStart(start) => {
                self.origin = Some(start.origin.clone());
                self.session();
            }
            // `engine.session` is written again only when the engine's id changes, so a resumed
            // run keeps the last one until then.
            Body::SessionResume(_) => {
                let engine_session = self
                    .sessions
                    .last()
                    .and_then(|last| last.engine_session.clone());
                self.sessions.push(ThreadSession {
                    resumed: true,
                    engine_session,
                    ..ThreadSession::default()
                });
            }
            Body::EngineSession(engine) => self.session().engine_session = Some(engine.id.clone()),
            Body::TurnStart(start) => self.session().turns.push(Turn {
                seq: entry.seq,
                from: start.from,
                prompt: Vec::new(),
                outcome: None,
                items: Vec::new(),
            }),
            Body::TurnEnd(end) => {
                // It names its turn, which may lie in an earlier run, as when a resume closes a
                // turn the crash left open.
                let named = reference("turn").and_then(|seq| {
                    self.sessions
                        .iter_mut()
                        .rev()
                        .find_map(|session| session.turns.iter_mut().find(|turn| turn.seq == seq))
                });
                if let Some(turn) = named {
                    turn.outcome = Some(end.outcome);
                } else if let Some(turn) = self.turn() {
                    turn.outcome = Some(end.outcome);
                }
            }
            Body::MessageUser(message) => {
                if let Some(turn) = self.turn() {
                    turn.prompt.extend(message.parts.iter().cloned());
                }
            }
            Body::ModelBlock(model) => {
                let item = match &model.block {
                    Block::Text { text } => Item::Text {
                        text: text.clone(),
                        partial: model.partial,
                    },
                    Block::Reasoning { text, .. } => Item::Reasoning { text: text.clone() },
                    Block::RedactedReasoning { .. } => return,
                    Block::ToolUse { id, name, input } => Item::Tool(Tool {
                        key: entry.seq,
                        id: id.clone(),
                        name: name.clone(),
                        input: input.clone(),
                        status: None,
                        output: None,
                        details: None,
                        reported: false,
                    }),
                };
                self.items().push(item);
            }
            Body::ActionReported(action) => {
                let key = reference("block");
                if let Some(tool) = key.and_then(|key| self.tool(key)) {
                    tool.status = Some(action.status.clone());
                    tool.output = action.output.clone();
                    tool.details = action.details.clone();
                    tool.reported = true;
                    tool.name = action.name.clone();
                    tool.input = action.input.clone();
                } else {
                    self.items().push(Item::Tool(Tool {
                        key: entry.seq,
                        id: action.id.clone(),
                        name: action.name.clone(),
                        input: action.input.clone(),
                        status: Some(action.status.clone()),
                        output: action.output.clone(),
                        details: action.details.clone(),
                        reported: true,
                    }));
                }
            }
            Body::ActionOutcome(outcome) => {
                // The outcome names its intent; the intent names the block that keys the tool.
                if let Some(tool) = intent_block.and_then(|key| self.tool(key)) {
                    tool.status = Some(outcome.status.clone());
                    tool.output = outcome.content.clone();
                    tool.details = outcome.details.clone();
                }
            }
            Body::ApprovalRequest(request) => {
                let tool = reference("block").or_else(|| reference("action"));
                self.items().push(Item::Approval {
                    seq: entry.seq,
                    request: request.request.clone(),
                    tool,
                    answer: None,
                });
            }
            Body::ApprovalAnswer(answer) => {
                let request = reference("request");
                if let Some(Item::Approval { answer: slot, .. }) =
                    request.and_then(|seq| self.item_by_seq(seq))
                {
                    *slot = Some((answer.decision.clone(), answer.by.clone()));
                }
            }
            Body::QuestionAsked(asked) => {
                self.items().push(Item::Question {
                    seq: entry.seq,
                    questions: asked.questions.clone(),
                    answer: None,
                });
            }
            Body::QuestionAnswered(answered) => {
                if let Some(Item::Question { answer, .. }) =
                    reference("question").and_then(|seq| self.item_by_seq(seq))
                {
                    *answer = Some((answered.answers.clone(), answered.by.clone()));
                }
            }
            Body::Error(error) => {
                self.items().push(Item::Error {
                    code: error.code.clone(),
                    message: error.message.clone(),
                });
            }
            Body::Unknown(unknown) => {
                self.items().push(Item::Unknown {
                    seq: entry.seq,
                    kind: unknown.kind.clone(),
                    critical: unknown.critical,
                });
            }
            Body::Interrupted(_) => {
                if let Some(tool) = intent_block.and_then(|key| self.tool(key)) {
                    tool.status = Some(INTERRUPTED.to_owned());
                }
            }
            Body::SessionStop(_)
            | Body::SessionExposed(_)
            | Body::Command(_)
            | Body::ModelCall(_)
            | Body::ModelOutcome(_)
            | Body::ModelReported(_)
            | Body::ActionIntent(_)
            | Body::EngineRaw(_)
            | Body::DamageAcknowledged(_)
            | Body::SegmentClosed(_)
            | Body::Redaction(_) => {}
        }
    }

    fn item_by_seq(&mut self, seq: u64) -> Option<&mut Item> {
        self.all_items().find(|item| match item {
            Item::Approval { seq: own, .. } | Item::Question { seq: own, .. } => *own == seq,
            _ => false,
        })
    }
}

/// Who speaks in a message of the context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The person, or Pluto on the person's behalf.
    User,
    /// The model.
    Assistant,
}

/// A part of a message of the context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Text.
    Text(Content),
    /// An image.
    Image(crate::content::BlobRef),
    /// Reasoning, sent back with its signature.
    Reasoning {
        /// The reasoning.
        text: Content,
        /// The provider's signature.
        signature: Option<Content>,
    },
    /// Hidden reasoning, sent back as given.
    RedactedReasoning(Content),
    /// A tool use.
    ToolUse {
        /// The seq of its block, which its result names.
        block: u64,
        /// The provider's id.
        id: Option<String>,
        /// The tool's name.
        name: String,
        /// Its input.
        input: Content,
    },
    /// A tool's result, in the provider's role for tool results
    /// (docs/adr/0073-permissions-approvals-and-provenance.md).
    ToolResult {
        /// The seq of the tool use's block.
        block: u64,
        /// The provider's id of the tool use.
        id: Option<String>,
        /// The status.
        status: String,
        /// What it returned; for an interrupted call, `None`, and the status says so.
        content: Option<Content>,
    },
}

/// One message of the context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// Who speaks.
    pub role: Role,
    /// Its parts, in order.
    pub parts: Vec<Part>,
}

/// The context a model receives: the messages from `from` on, in the provider-neutral form each
/// provider client turns into its wire's. A tool use left without a result gets a stated
/// "interrupted" result, since providers refuse a tool use with none.
pub fn context<'a>(entries: impl IntoIterator<Item = &'a Entry>, from: u64) -> Vec<Message> {
    let mut messages: Vec<Message> = Vec::new();
    // The tool uses still waiting for their result: block seq, provider id.
    let mut open: Vec<(u64, Option<String>)> = Vec::new();
    let mut intents: BTreeMap<u64, u64> = BTreeMap::new();

    fn push(messages: &mut Vec<Message>, role: Role, part: Part) {
        match messages.last_mut() {
            Some(last) if last.role == role => last.parts.push(part),
            _ => messages.push(Message {
                role,
                parts: vec![part],
            }),
        }
    }
    fn close_open(messages: &mut Vec<Message>, open: &mut Vec<(u64, Option<String>)>) {
        for (block, id) in open.drain(..) {
            push(
                messages,
                Role::User,
                Part::ToolResult {
                    block,
                    id,
                    status: INTERRUPTED.to_owned(),
                    content: None,
                },
            );
        }
    }
    fn answer(
        messages: &mut Vec<Message>,
        open: &mut Vec<(u64, Option<String>)>,
        block: u64,
        status: &str,
        content: Option<Content>,
    ) {
        if let Some(position) = open.iter().position(|(seq, _)| *seq == block) {
            let (block, id) = open.remove(position);
            push(
                messages,
                Role::User,
                Part::ToolResult {
                    block,
                    id,
                    status: status.to_owned(),
                    content,
                },
            );
        }
    }

    for entry in entries.into_iter().filter(|entry| entry.seq >= from) {
        if entry.branch.is_some() {
            // A sub-agent's entries are its own context, never the main thread's.
            continue;
        }
        match &entry.body {
            Body::MessageUser(message) => {
                close_open(&mut messages, &mut open);
                for part in &message.parts {
                    let part = match part {
                        UserPart::Text { text } => Part::Text(text.clone()),
                        UserPart::Image { image } => Part::Image(image.clone()),
                    };
                    push(&mut messages, Role::User, part);
                }
            }
            Body::ModelCall(_) => close_open(&mut messages, &mut open),
            Body::ModelBlock(model) => {
                let part = match &model.block {
                    Block::Text { text } => Part::Text(text.clone()),
                    Block::Reasoning { text, signature } => Part::Reasoning {
                        text: text.clone(),
                        signature: signature.clone(),
                    },
                    Block::RedactedReasoning { data } => Part::RedactedReasoning(data.clone()),
                    Block::ToolUse { id, name, input } => {
                        open.push((entry.seq, id.clone()));
                        Part::ToolUse {
                            block: entry.seq,
                            id: id.clone(),
                            name: name.clone(),
                            input: input.clone(),
                        }
                    }
                };
                push(&mut messages, Role::Assistant, part);
            }
            Body::ActionIntent(_) => {
                if let Some(&block) = entry.refs.get("block") {
                    intents.insert(entry.seq, block);
                }
            }
            Body::ActionOutcome(outcome) => {
                if let Some(&block) = entry
                    .refs
                    .get("intent")
                    .and_then(|intent| intents.get(intent))
                {
                    answer(
                        &mut messages,
                        &mut open,
                        block,
                        &outcome.status,
                        outcome.content.clone(),
                    );
                }
            }
            Body::ActionReported(action) => {
                if let Some(&block) = entry.refs.get("block") {
                    answer(
                        &mut messages,
                        &mut open,
                        block,
                        &action.status,
                        action.output.clone(),
                    );
                }
            }
            Body::Interrupted(_) => {
                if let Some(&block) = entry
                    .refs
                    .get("intent")
                    .and_then(|intent| intents.get(intent))
                {
                    answer(&mut messages, &mut open, block, INTERRUPTED, None);
                }
            }
            _ => {}
        }
    }
    close_open(&mut messages, &mut open);
    messages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::{EngineSession, SessionResume, TurnStart};
    use pluto_base::time::UnixMillis;

    fn entry(seq: u64, body: Body) -> Entry {
        Entry::new(seq, UnixMillis(0), body)
    }

    /// `engine.session` is written again only when the engine's id changes at a resume
    /// (docs/adr/0076-the-session-logs-format.md): a resumed run that kept it still has it.
    #[test]
    fn a_resume_keeps_the_engine_session_until_it_changes() {
        let kept = [
            entry(1, Body::EngineSession(EngineSession { id: "a".into() })),
            entry(2, Body::TurnStart(TurnStart { from: From::Person })),
            entry(3, Body::SessionResume(SessionResume {})),
            entry(4, Body::TurnStart(TurnStart { from: From::Person })),
        ];
        let thread = Thread::of(&kept);
        assert_eq!(thread.sessions.len(), 2);
        assert!(thread.sessions[1].resumed);
        assert_eq!(thread.sessions[1].engine_session.as_deref(), Some("a"));

        let changed = [
            entry(1, Body::EngineSession(EngineSession { id: "a".into() })),
            entry(2, Body::SessionResume(SessionResume {})),
            entry(3, Body::EngineSession(EngineSession { id: "b".into() })),
        ];
        let thread = Thread::of(&changed);
        assert_eq!(thread.sessions[0].engine_session.as_deref(), Some("a"));
        assert_eq!(thread.sessions[1].engine_session.as_deref(), Some("b"));
    }

    #[test]
    fn what_happens_before_a_turn_or_between_two_is_shown_outside_them() {
        use crate::entry::UnknownBody;
        use crate::kinds::{ErrorEntry, ErrorSource, TurnEnd};
        let unknown = |seq| {
            entry(
                seq,
                Body::Unknown(UnknownBody {
                    kind: "future.notice".into(),
                    critical: true,
                    json: "{}".into(),
                }),
            )
        };
        let error = |seq| {
            entry(
                seq,
                Body::Error(ErrorEntry {
                    code: "engine-failed-to-start".into(),
                    from: ErrorSource::Engine,
                    message: None,
                }),
            )
        };
        let entries = [
            unknown(1),
            error(2),
            entry(3, Body::TurnStart(TurnStart { from: From::Person })),
            error(4),
            entry(
                5,
                Body::TurnEnd(TurnEnd {
                    outcome: TurnOutcome::Failed,
                }),
            )
            .with_ref("turn", 3),
            unknown(6),
        ];
        let thread = Thread::of(&entries);
        let session = &thread.sessions[0];
        let kinds = |items: &[Item]| {
            items
                .iter()
                .map(|item| match item {
                    Item::Unknown { seq, .. } => format!("unknown {seq}"),
                    Item::Error { code, .. } => format!("error {code}"),
                    other => format!("{other:?}"),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds(&session.items),
            ["unknown 1", "error engine-failed-to-start", "unknown 6"],
            "before the first turn, and after it ended"
        );
        assert_eq!(
            kinds(&session.turns[0].items),
            ["error engine-failed-to-start"],
            "inside the turn"
        );
    }
}
