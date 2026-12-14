//! The kinds of entry version 1 defines, each with its body
//! (docs/adr/0076-the-session-logs-format.md).
//!
//! A kind's name, its class, its body's fields and the values of its enums never change once
//! released: a new meaning, or a new value of a closed set (a turn's outcome, an answerer), is a
//! new kind (docs/adr/0065-the-session-logs-lasting-rules.md). Each body refuses unknown fields,
//! since a writer that adds one breaks that rule, and an enum refuses an unknown value. The golden
//! files in `tests/golden/` hold one line of each kind and fail when a released kind's
//! serialisation moves; a test matches every enum exhaustively, so that a new value does not
//! compile until it is seen there.
//!
//! What a line holds is bounded: text that may grow past [`crate::content::BLOB_THRESHOLD`] is
//! [`Content`], and JSON is [`JsonContent`], each a blob when long. That is any text from outside
//! Pluto that is not a name: a message, a block, a tool's input and output, a detail, an error's
//! message, a question's text and its answers, a provider's signature; and every JSON value (a
//! typed action, a tool's details). The plain strings are names, ids, codes, versions, paths,
//! statuses, decisions, units and amounts, and a question's option labels, short by nature; a
//! line's 1 MiB still bounds them.
//!
//! Two families of effects: those Pluto runs, behind an intent made durable before the effect
//! (`model.call`, `action.intent`) and paired with their outcome by `refs.intent`; and those an
//! engine ran by itself and reports (`model.reported`, `action.reported`), which claim no gate.

use std::collections::BTreeMap;

use pluto_base::id::{CommandId, SessionId};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::content::{BlobRef, Content, Digest, JsonContent};

/// Serialises a typed id as its canonical text, and parses it back strictly.
macro_rules! id_serde {
    ($module:ident, $type:ty) => {
        pub(crate) mod $module {
            use super::*;

            pub fn serialize<S: Serializer>(id: &$type, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(id)
            }

            pub fn deserialize<'de, D: Deserializer<'de>>(
                deserializer: D,
            ) -> Result<$type, D::Error> {
                let text = std::borrow::Cow::<str>::deserialize(deserializer)?;
                <$type>::parse(&text).map_err(serde::de::Error::custom)
            }
        }
    };
}

id_serde!(session_id, SessionId);
id_serde!(command_id, CommandId);

/// Where a log comes from. Only a native log is resumed: a converted or imported one holds
/// approvals no person gave in this session (docs/adr/0073-permissions-approvals-and-provenance.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Origin {
    /// Written by its own session.
    Native,
    /// Converted from a recording of an agent's traffic.
    Converted {
        /// The recording's digest.
        recording: Digest,
        /// The recording's name, such as `claude/turn`.
        name: String,
    },
    /// Imported from another program's history.
    Imported {
        /// The source, such as `t3-fork`.
        from: String,
    },
}

/// A child session's parent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parent {
    /// The parent session.
    #[serde(with = "session_id")]
    pub session: SessionId,
    /// When the child must have stopped, in milliseconds since the Unix epoch.
    pub deadline: Option<i64>,
}

/// An engine's CLI, as the session runs it for its whole life
/// (docs/adr/0075-plutos-nix-packages-and-the-engines-clis.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cli {
    /// The store path of the CLI, such as `/nix/store/…-claude-code-2.1.276`.
    pub store_path: String,
    /// Its version, as `engines.toml` names it.
    pub version: String,
}

/// The engine that runs the session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Engine {
    /// `pluto-loop`, `claude`, `codex`, `acp:<agent>`.
    pub name: String,
    /// The vendor's CLI, for a vendor's engine.
    pub cli: Option<Cli>,
}

/// `session.start`: the log's first entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionStart {
    /// The session's id, which also names its folder.
    #[serde(with = "session_id")]
    pub session: SessionId,
    /// Where the log comes from.
    pub origin: Origin,
    /// The parent, for a child session.
    pub parent: Option<Parent>,
    /// The engine.
    pub engine: Engine,
    /// The workspace's path, when the session has one.
    pub workspace: Option<String>,
    /// The model, when the session names one at its start.
    pub model: Option<String>,
    /// The profile, for Pluto's loop.
    pub profile: Option<String>,
}

/// `session.resume`: a new process takes the session up again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct SessionResume {}

/// Why a session stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// Its work was done, or it was asked to stop.
    Finished,
    /// It was idle, and resumes from its log when it is next needed.
    Idle,
    /// It was cancelled, with its children.
    Cancelled,
    /// It failed.
    Failed,
}

/// `session.stop`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionStop {
    /// Why.
    pub reason: StopReason,
}

/// What made a session exposed (docs/adr/0073-permissions-approvals-and-provenance.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exposure {
    /// Its engine reads by itself, out of Pluto's sight: exposed from its start.
    EngineReadsItself,
    /// It read untrusted content, which `refs.source` names.
    UntrustedContent,
    /// A child or a file it read was exposed.
    Inherited,
}

/// `session.exposed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionExposed {
    /// What exposed it.
    pub by: Exposure,
}

/// `engine.session`: the engine's own id for the session, needed to resume it; it may change at a
/// resume.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineSession {
    /// The engine's id.
    pub id: String,
}

/// Who started a turn, or who answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum From {
    /// A person.
    Person,
    /// An agent, such as a woken background task.
    Agent,
}

/// `turn.start`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnStart {
    /// Who started it.
    pub from: From,
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnOutcome {
    /// It ran to its end.
    Completed,
    /// A person interrupted it.
    Interrupted,
    /// It was cancelled.
    Cancelled,
    /// It failed.
    Failed,
}

/// `turn.end`, whose `refs.turn` names its `turn.start`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnEnd {
    /// How it ended.
    pub outcome: TurnOutcome,
}

/// A part of a person's message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum UserPart {
    /// Text.
    Text {
        /// The text.
        text: Content,
    },
    /// An image, always a blob.
    Image {
        /// The image.
        image: BlobRef,
    },
}

/// `message.user`: what a person sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageUser {
    /// Its parts, in order.
    pub parts: Vec<UserPart>,
}

/// `command`: a command accepted, so that a retry acts once
/// (docs/adr/0078-commands-recognised-for-24-hours.md). The entries it causes carry its id in
/// their envelope's `cause`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    /// The id its client chose.
    #[serde(with = "command_id")]
    pub id: CommandId,
    /// The digest of its content.
    pub digest: Digest,
}

/// The digests of what a model call was given, their contents stored once by digest
/// (docs/adr/0065-the-session-logs-lasting-rules.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestDigests {
    /// The profile.
    pub profile: Digest,
    /// The system prompt.
    pub system: Digest,
    /// The tool set.
    pub tools: Digest,
}

/// `model.call`: the intent of a model call Pluto makes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelCall {
    /// The provider, as the registry names it.
    pub provider: String,
    /// The model.
    pub model: String,
    /// What it was given.
    pub digests: Option<RequestDigests>,
    /// The first and last seq of the context view it was sent.
    pub context: [u64; 2],
}

/// A billed quantity as the provider reports it: a name, an amount, a unit
/// (docs/adr/0065-the-session-logs-lasting-rules.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quantity {
    /// The provider's name for it, such as `input_tokens` or `cache_creation.ephemeral_1h`.
    pub name: String,
    /// The amount.
    pub amount: u64,
    /// The unit, such as `token` or `request`.
    pub unit: String,
}

/// A cost Pluto priced, in billionths of its currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    /// Billionths of the currency.
    pub nanos: u64,
    /// The currency, such as `USD`.
    pub currency: String,
    /// The version of the price table that priced it.
    pub price_table: String,
}

/// `model.outcome`, whose `refs.intent` names its `model.call`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelOutcome {
    /// The stop reason, as the provider names it.
    pub stop: String,
    /// The billed quantities, raw.
    pub usage: Vec<Quantity>,
    /// The billing route: `api-key`, `plan`, `gateway`, `local`.
    pub route: String,
    /// The cost, when a price table priced it.
    pub cost: Option<Cost>,
}

/// A cost a vendor reported, kept as the text it sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportedCost {
    /// The amount, as sent, such as `0.00317751`.
    pub amount: String,
    /// The currency.
    pub currency: String,
}

/// `model.reported`: a model call an engine made by itself, reported after its blocks; `refs.from`
/// names its first block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelReported {
    /// The vendor's id for the call or message.
    pub id: Option<String>,
    /// The model.
    pub model: Option<String>,
    /// The stop reason, as sent.
    pub stop: Option<String>,
    /// The quantities, as reported.
    pub usage: Vec<Quantity>,
    /// Whether `usage` was derived as a delta from the vendor's cumulative counters.
    pub derived: bool,
    /// The cost the vendor reported.
    pub cost: Option<ReportedCost>,
}

/// A finished block of a model's answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Block {
    /// Text.
    Text {
        /// The text.
        text: Content,
    },
    /// Reasoning the provider shows.
    Reasoning {
        /// The reasoning.
        text: Content,
        /// The provider's signature, which must be sent back with it: opaque, of no stated length.
        signature: Option<Content>,
    },
    /// Reasoning the provider hides, sent back as given.
    RedactedReasoning {
        /// The opaque data.
        data: Content,
    },
    /// A request to use a tool.
    ToolUse {
        /// The provider's id for the call; some providers give none.
        id: Option<String>,
        /// The tool's name.
        name: String,
        /// Its input, as the model sent it.
        input: Content,
    },
}

/// `model.block`: one finished block, or one cut short and marked partial. `refs.call` names its
/// `model.call` for Pluto's loop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelBlock {
    /// Its index in the answer.
    pub index: u32,
    /// The block.
    pub block: Block,
    /// Cut short by an interrupt, a cancel, an error or a stop.
    pub partial: bool,
}

/// `action.intent`: a typed action Pluto is about to run, durable before it runs. `refs.block`
/// names the tool use it answers, `refs.approval` the answer it runs under, `refs.walls` the
/// sandbox's walls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionIntent {
    /// The typed action, an object with its `type`
    /// (docs/adr/0073-permissions-approvals-and-provenance.md).
    pub action: JsonContent,
    /// Its class, as the permissions classified it.
    pub class: String,
    /// The provenance of what asked for it.
    pub provenance: String,
}

/// `action.outcome`, whose `refs.intent` names its `action.intent`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionOutcome {
    /// `completed`, `failed`, `declined`, `stopped`.
    pub status: String,
    /// What it returned.
    pub content: Option<Content>,
    /// Details by type: a command's exit code, a change's diff and counts.
    pub details: Option<JsonContent>,
    /// Whether the content was cut to its cap.
    pub truncated: bool,
}

/// `action.reported`: a tool call an engine ran by itself. `refs.block` names its tool use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionReported {
    /// The engine's id for the call.
    pub id: Option<String>,
    /// The tool's name, as the engine gave it.
    pub name: String,
    /// Its input, as the engine reported it.
    pub input: Content,
    /// `completed`, `failed`, `declined`, `stopped`.
    pub status: String,
    /// What it returned.
    pub output: Option<Content>,
    /// Details by type, as reported.
    pub details: Option<JsonContent>,
}

/// `approval.request`: something waits for a decision. `refs.block` or `refs.action` names what.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalRequest {
    /// What it asks for: `command`, `file-change`, `network`, …
    pub request: String,
    /// The digest of the typed action it would approve.
    pub action: Option<Digest>,
    /// What to show.
    pub detail: Option<Content>,
}

/// Who answered a request or a question. Only a native session's `person` or in-grant `agent`
/// answer is an approval (docs/adr/0073-permissions-approvals-and-provenance.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Answerer {
    /// A person, through the person's channel.
    Person,
    /// An agent, within a named grant.
    Agent {
        /// The grant.
        grant: String,
    },
    /// The engine, reporting its own decision.
    Engine,
    /// A recording's script.
    Recording,
}

/// `approval.answer`, whose `refs.request` names its request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalAnswer {
    /// The decision, such as `accept`, `accept-for-session`, `decline`.
    pub decision: String,
    /// Who gave it.
    pub by: Answerer,
}

/// One question of a `question.asked`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    /// Its id.
    pub id: String,
    /// The question.
    pub text: Content,
    /// The options offered, by their labels.
    pub options: Vec<String>,
}

/// `question.asked`: an agent asks the owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionAsked {
    /// The questions.
    pub questions: Vec<Question>,
}

/// `question.answered`, whose `refs.question` names its question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionAnswered {
    /// Each question's answer, by its id.
    pub answers: BTreeMap<String, Content>,
    /// Who answered.
    pub by: Answerer,
}

/// Which side of an engine's pipe sent an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The engine.
    Engine,
    /// Pluto, to the engine.
    Pluto,
}

/// `engine.raw`: an event the engine's mapping does not know, kept as it came
/// (docs/adr/0079-pluto-drives-the-vendors-agents-first.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineRaw {
    /// Who sent it.
    pub from: Side,
    /// Its text, as a JSON string, never embedded.
    pub event: Content,
}

/// Where an error came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorSource {
    /// Pluto.
    Pluto,
    /// The engine.
    Engine,
    /// The provider.
    Provider,
}

/// `error`: an error the session met.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorEntry {
    /// Its code, Pluto's or the source's own.
    pub code: String,
    /// Where it came from.
    pub from: ErrorSource,
    /// Its text, a literal with its source as provenance.
    pub message: Option<Content>,
}

/// `interrupted`: closes, at a resume, an intent or a call left without its outcome, named by
/// `refs.intent`: "interrupted, outcome unknown"; it is never run again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Interrupted {}

/// `damage.acknowledged`: the owner accepted that the entries from `from` to `to` are lost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageAcknowledged {
    /// The first seq lost.
    pub from: u64,
    /// The last seq lost.
    pub to: u64,
}

/// `segment.closed`: the writer stopped cleanly; the segment may be continued.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct SegmentClosed {}

/// `redaction`: the entry at `seq` was rewritten to remove a secret, the log's one rewrite
/// (docs/adr/0065-the-session-logs-lasting-rules.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Redaction {
    /// The entry rewritten.
    pub seq: u64,
    /// Its checksum before.
    pub old_crc: String,
    /// Its checksum after.
    pub new_crc: String,
}

/// The marker that replaces a secret in a redacted entry's text.
pub const REDACTED: &str = "[redacted]";

#[cfg(test)]
mod tests {
    use super::*;

    /// The name each value is written as. The matches are exhaustive: a value added to one of
    /// these enums does not compile until it is named here, which sends its author to the golden
    /// files and to the module's rule that a released enum's values never change.
    fn written(value: &impl Serialize) -> String {
        let json = serde_json::to_value(value).unwrap();
        match json {
            serde_json::Value::String(name) => name,
            serde_json::Value::Object(fields) => fields["type"].as_str().unwrap().to_owned(),
            other => panic!("{other}"),
        }
    }

    #[test]
    fn every_enum_of_every_kind_has_the_values_version_1_released() {
        let digest = Digest::of(b"x");
        let blob = BlobRef {
            blob: digest,
            bytes: 1,
            media: "x/y".into(),
        };
        let text = Content::Inline("t".into());
        let origins = [
            Origin::Native,
            Origin::Converted {
                recording: digest,
                name: "n".into(),
            },
            Origin::Imported { from: "f".into() },
        ];
        for origin in &origins {
            let name = match origin {
                Origin::Native => "native",
                Origin::Converted { .. } => "converted",
                Origin::Imported { .. } => "imported",
            };
            assert_eq!(written(origin), name);
        }
        for reason in [
            StopReason::Finished,
            StopReason::Idle,
            StopReason::Cancelled,
            StopReason::Failed,
        ] {
            let name = match reason {
                StopReason::Finished => "finished",
                StopReason::Idle => "idle",
                StopReason::Cancelled => "cancelled",
                StopReason::Failed => "failed",
            };
            assert_eq!(written(&reason), name);
        }
        for exposure in [
            Exposure::EngineReadsItself,
            Exposure::UntrustedContent,
            Exposure::Inherited,
        ] {
            let name = match exposure {
                Exposure::EngineReadsItself => "engine_reads_itself",
                Exposure::UntrustedContent => "untrusted_content",
                Exposure::Inherited => "inherited",
            };
            assert_eq!(written(&exposure), name);
        }
        for from in [From::Person, From::Agent] {
            let name = match from {
                From::Person => "person",
                From::Agent => "agent",
            };
            assert_eq!(written(&from), name);
        }
        for outcome in [
            TurnOutcome::Completed,
            TurnOutcome::Interrupted,
            TurnOutcome::Cancelled,
            TurnOutcome::Failed,
        ] {
            let name = match outcome {
                TurnOutcome::Completed => "completed",
                TurnOutcome::Interrupted => "interrupted",
                TurnOutcome::Cancelled => "cancelled",
                TurnOutcome::Failed => "failed",
            };
            assert_eq!(written(&outcome), name);
        }
        for part in [
            UserPart::Text { text: text.clone() },
            UserPart::Image {
                image: blob.clone(),
            },
        ] {
            let name = match part {
                UserPart::Text { .. } => "text",
                UserPart::Image { .. } => "image",
            };
            assert_eq!(written(&part), name);
        }
        for block in [
            Block::Text { text: text.clone() },
            Block::Reasoning {
                text: text.clone(),
                signature: None,
            },
            Block::RedactedReasoning { data: text.clone() },
            Block::ToolUse {
                id: None,
                name: "n".into(),
                input: text.clone(),
            },
        ] {
            let name = match block {
                Block::Text { .. } => "text",
                Block::Reasoning { .. } => "reasoning",
                Block::RedactedReasoning { .. } => "redacted_reasoning",
                Block::ToolUse { .. } => "tool_use",
            };
            assert_eq!(written(&block), name);
        }
        for answerer in [
            Answerer::Person,
            Answerer::Agent { grant: "g".into() },
            Answerer::Engine,
            Answerer::Recording,
        ] {
            let name = match answerer {
                Answerer::Person => "person",
                Answerer::Agent { .. } => "agent",
                Answerer::Engine => "engine",
                Answerer::Recording => "recording",
            };
            assert_eq!(written(&answerer), name);
        }
        for side in [Side::Engine, Side::Pluto] {
            let name = match side {
                Side::Engine => "engine",
                Side::Pluto => "pluto",
            };
            assert_eq!(written(&side), name);
        }
        for source in [
            ErrorSource::Pluto,
            ErrorSource::Engine,
            ErrorSource::Provider,
        ] {
            let name = match source {
                ErrorSource::Pluto => "pluto",
                ErrorSource::Engine => "engine",
                ErrorSource::Provider => "provider",
            };
            assert_eq!(written(&source), name);
        }
        // The two forms of content, matched so that a third does not pass unseen.
        for content in [text, Content::Blob(blob.clone())] {
            match content {
                Content::Inline(_) | Content::Blob(_) => {}
            }
        }
        let mut blobs = Vec::new();
        for json in [
            JsonContent::from_json_text("{}", &mut blobs).unwrap(),
            JsonContent::Blob(blob),
        ] {
            match json {
                JsonContent::Inline(_) | JsonContent::Blob(_) => {}
            }
        }
    }
}
