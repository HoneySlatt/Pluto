//! What the server says beside the conversation, in T3 Code's words: notices and failed errors
//! (`TimelineWorkEntryRow.tsx`), what a message marks besides its text
//! (`TimelineUserMessageRow.tsx`), and the compactions the server starts by itself
//! (`client-runtime/user-message`).
use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde_json::Value;

use super::{Entry, Message, WorkEntry, format_tokens, text};
use crate::model::{ModelSelection, TurnItem};
use crate::tool_presentation::published;

/// What a message marks besides its text. A server that sends none of it marks nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessageNotes {
    /// `freshContext`: the agent starts a new session with this message.
    pub new_session: bool,
    /// Boxed, as few messages have one and all would grow by its size.
    pub model_switch: Option<Box<ModelSwitch>>,
    /// `workflowScript`: the text is the script a workflow runs, not prose.
    pub workflow_script: bool,
    pub idle_compaction: Option<IdleCompaction>,
    /// `delivery` is `async`: the agent sent this during its turn, apart from the answer.
    pub mid_turn: bool,
    /// The agent sent this with `send_to_user` ([`sent_to_user`]): no reply of its turn, and the
    /// message's id is its call's.
    pub sent: bool,
    pub phase: Option<Phase>,
}

/// `AssistantMessagePhase`: what the agent itself says that a reply is. Some agents never say, nor
/// did T3's servers before v0.1.17.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// A word on its way.
    Commentary,
    FinalAnswer,
    /// A part of an answer, or something this client does not know.
    Other,
}

impl Phase {
    fn of(item: &TurnItem) -> Option<Self> {
        Some(match item.str("phase")? {
            "commentary" => Self::Commentary,
            "final_answer" => Self::FinalAnswer,
            _ => Self::Other,
        })
    }
}

/// `sentMessageFromToolItem`: the text that a finished call of `send_to_user` showed the user. The
/// agent is told not to repeat it, so it is read nowhere else.
pub fn sent_to_user(item: &TurnItem) -> Option<&str> {
    let sent = published(item, "send_to_user", "sentMessage")?.as_str()?;
    (!sent.trim().is_empty()).then_some(sent)
}

impl MessageNotes {
    pub(super) fn of(item: &TurnItem) -> Self {
        Self {
            new_session: item.flag("freshContext"),
            model_switch: Deserialize::deserialize(item.get("modelSwitch")).ok(),
            workflow_script: item.flag("workflowScript"),
            idle_compaction: IdleCompaction::of(item),
            mid_turn: item.str("delivery") == Some("async"),
            sent: false,
            phase: Phase::of(item),
        }
    }
}

/// `OrchestrationV2ModelSwitch`: the model, or its effort, changed with a message.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ModelSwitch {
    pub from: ModelSelection,
    pub to: ModelSelection,
}

/// `OrchestrationV2IdleCompaction`: why the server compacted a thread nobody was using.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IdleCompaction {
    BeforeCacheExpires,
    OnReturn,
}

impl IdleCompaction {
    /// `idleCompactionOf`: none for a `/compact` someone asked for, nor for a reason this client
    /// does not know: that message shows as it was sent.
    fn of(item: &TurnItem) -> Option<Self> {
        let only_compacts = item.kind == "user_message"
            && item.text().trim().eq_ignore_ascii_case("/compact")
            && item
                .get("attachments")
                .as_array()
                .is_none_or(|a| a.is_empty());
        if !only_compacts {
            return None;
        }
        match item.get("idleCompaction") {
            // Servers of before the field marked theirs as sent by themselves.
            Value::Null => (item.str("createdBy") == Some("agent")
                && item.str("creationSource") == Some("server"))
            .then_some(Self::BeforeCacheExpires),
            reason => match reason.as_str()? {
                "beforeCacheExpires" => Some(Self::BeforeCacheExpires),
                "onReturn" => Some(Self::OnReturn),
                _ => None,
            },
        }
    }

    /// `IDLE_COMPACTING_LABELS`.
    fn compacting(self) -> &'static str {
        match self {
            Self::BeforeCacheExpires => "Compacting before the cache expires\u{2026}",
            Self::OnReturn => "Compacting\u{2026}",
        }
    }

    /// `IDLE_COMPACTION_TITLES`.
    fn compacted(self) -> &'static str {
        match self {
            Self::BeforeCacheExpires => "Auto-compacted before cache expiry",
            Self::OnReturn => "Context compacted before sending",
        }
    }
}

/// `contextCompactionLabel`, with the reason of one the server started by itself, and what a
/// failed one says of its failure.
pub(super) fn compaction_label(item: &TurnItem, reason: Option<IdleCompaction>) -> String {
    match item.status.as_str() {
        "pending" | "running" | "waiting" => reason
            .map_or("Compacting context", IdleCompaction::compacting)
            .to_owned(),
        "failed" => match text(item.get("summary")) {
            Some(failure) => format!("Context compaction failed · {failure}"),
            None => "Context compaction failed".to_owned(),
        },
        "cancelled" | "interrupted" => "Context compaction stopped".to_owned(),
        _ => {
            let title = reason.map_or("Context compacted", IdleCompaction::compacted);
            let count = |key: &str| item.get(key).as_u64().map(format_tokens);
            match (count("beforeTokenCount"), count("afterTokenCount")) {
                (Some(before), Some(after)) => format!("{title} {before} → {after} tokens"),
                _ => title.to_owned(),
            }
        }
    }
}

/// The compactions the server started by itself, by run. One divider stands in for such a turn,
/// from its `/compact` on: nobody typed that message.
#[derive(Default)]
pub(super) struct IdleCompactions<'a> {
    reasons: HashMap<&'a str, IdleCompaction>,
    /// The runs whose compaction has an entry of its own.
    compacted: HashSet<&'a str>,
}

impl<'a> IdleCompactions<'a> {
    pub(super) fn of(entries: &'a [Entry]) -> Self {
        let mut all = Self::default();
        for entry in entries {
            match entry {
                Entry::Message(message) => {
                    if let (Some(run), Some(reason)) =
                        (message.run_id.as_deref(), message.notes.idle_compaction)
                    {
                        all.reasons.insert(run, reason);
                    }
                }
                Entry::Work(work) if work.source_kind == "context-compaction" => {
                    all.compacted.extend(work.run_id.as_deref());
                }
                _ => {}
            }
        }
        all
    }

    /// What the divider of `entry`, a compaction, says.
    pub(super) fn label(&self, entry: &WorkEntry) -> String {
        let reason = entry.run_id.as_deref().and_then(|r| self.reasons.get(r));
        match (&entry.item, reason) {
            (Some(item), Some(reason)) => compaction_label(item, Some(*reason)),
            _ => entry.label.clone(),
        }
    }

    /// Whether a divider stands in for `message`.
    pub(super) fn replaces(&self, message: &Message) -> bool {
        message.notes.idle_compaction.is_some() && message.run_id.is_some()
    }

    /// What `message`'s divider says until its compaction has an entry; none from then on.
    /// `pending` while its run still works.
    pub(super) fn awaited(&self, message: &Message, pending: bool) -> Option<&'static str> {
        let reason = message.notes.idle_compaction?;
        let run = message.run_id.as_deref()?;
        (!self.compacted.contains(run)).then_some(if pending {
            reason.compacting()
        } else {
            "Context compaction"
        })
    }
}

/// Whether a `system_notice` is a warning: all are but those that say they are information.
pub(super) fn is_warning(item: &TurnItem) -> bool {
    item.str("level") != Some("info")
}

/// The failure of a failed error, which has a row of its own.
pub fn failure(entry: &WorkEntry) -> Option<&Value> {
    let item = entry.item.as_deref()?;
    (item.kind == "error" && item.status == "failed").then(|| item.get("failure"))
}

/// The page where a failure's account is verified (`failure.verificationUrl`), if it is Google's
/// (`GoogleAccountVerificationUrl`): the button names Google, so nothing else is ever opened.
pub fn verification_url(failure: &Value) -> Option<String> {
    let url = url::Url::parse(failure["verificationUrl"].as_str()?).ok()?;
    let is_google = url.origin().ascii_serialization() == "https://accounts.google.com"
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.path(), "/signin/continue" | "/v3/signin/continue");
    is_google.then(|| url.into())
}

/// `address` as an http or https URL, or none.
pub fn web_url(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then(|| url.into())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::*;
    use crate::model::RuntimeSummary;

    const AT: &str = "2026-12-01T10:00:00.000Z";

    fn item(id: &str, kind: &str, run: Option<&str>, extra: Value) -> TurnItem {
        let mut raw = json!({"id": id, "threadId": "t", "runId": run, "status": "completed",
            "startedAt": AT, "updatedAt": AT, "type": kind});
        for (key, value) in extra.as_object().expect("the item's fields") {
            raw[key] = value.clone();
        }
        serde_json::from_value(raw).expect("a turn item")
    }

    fn entry(kind: &str, extra: Value) -> WorkEntry {
        work_entry(&Arc::new(item("i", kind, Some("run"), extra)), AT)
    }

    fn detail(items: Vec<TurnItem>) -> Detail {
        Detail {
            visible: items
                .into_iter()
                .map(|item| crate::model::VisibleItem {
                    visibility: "local".into(),
                    source_thread_id: "t".into(),
                    source_item_id: item.id.clone(),
                    item: Arc::new(item),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    /// The thread whose latest run is `run`, still working or completed.
    fn thread(working: bool) -> Thread {
        let status = if working { "running" } else { "completed" };
        Thread {
            id: "t".into(),
            latest_run: Some(RunSummary {
                run_id: "run".into(),
                status: status.into(),
                completed_at: (!working).then(|| AT.into()),
                ..Default::default()
            }),
            runtime: working.then(|| RuntimeSummary {
                status: status.into(),
                active_run_id: Some("run".into()),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// The dividers of a turn that is one `/compact` and `compaction`, and whether its message
    /// shows.
    fn compaction_turn(
        message: Value,
        compaction: Option<Value>,
        working: bool,
    ) -> (Vec<(String, bool)>, bool) {
        let mut fields = json!({"messageId": "u", "text": "/compact", "attachments": [],
            "inputIntent": "turn_start"});
        for (key, value) in message.as_object().expect("the message's fields") {
            fields[key] = value.clone();
        }
        let mut items = vec![item("u", "user_message", Some("run"), fields)];
        items.extend(compaction.map(|c| item("c", "compaction", Some("run"), c)));
        let rows = rows(&thread(working), &detail(items), &Expansion::default());
        let dividers = rows
            .iter()
            .filter_map(|row| match row {
                Row::Compaction { label, active, .. } => Some((label.clone(), *active)),
                _ => None,
            })
            .collect();
        (dividers, rows.iter().any(|r| matches!(r, Row::User(_))))
    }

    #[test]
    fn a_notice_is_a_warning_unless_it_says_it_is_information() {
        let notice = |level: Value| {
            let entry = entry(
                "system_notice",
                json!({"message": "The server is back.", "level": level}),
            );
            assert_eq!(entry.label, "The server is back.");
            (entry.source_kind.clone(), work_icon(&entry))
        };
        assert_eq!(notice(json!("info")), (String::new(), "zap"));
        for level in [json!("warning"), Value::Null, json!("later"), json!(3)] {
            assert_eq!(
                notice(level),
                ("runtime.warning".to_owned(), "circle-alert")
            );
        }
    }

    #[test]
    fn a_failed_error_is_never_grouped_with_tool_calls() {
        let command = |id: &str| item(id, "command_execution", None, json!({"input": "ls"}));
        let error = item(
            "e",
            "error",
            None,
            json!({"status": "failed", "failure": {"class": "usage_limit", "message": "Spent"}}),
        );
        let rows = rows(
            &Thread::default(),
            &detail(vec![command("a"), command("b"), error, command("c")]),
            &Expansion::default(),
        );
        assert!(
            rows.iter()
                .any(|r| matches!(r, Row::Work { id, .. } if id == "e")),
            "{rows:?}"
        );
    }

    #[test]
    fn an_idle_compaction_says_why_it_ran_in_place_of_its_message() {
        let counts = json!({"beforeTokenCount": 180_000, "afterTokenCount": 12_000});
        let done = |message: Value| compaction_turn(message, Some(counts.clone()), false);
        let divider = |label: &str| (vec![(label.to_owned(), false)], false);
        assert_eq!(
            done(json!({"idleCompaction": "beforeCacheExpires"})),
            divider("Auto-compacted before cache expiry 180K → 12K tokens")
        );
        assert_eq!(
            done(json!({"idleCompaction": "onReturn"})),
            divider("Context compacted before sending 180K → 12K tokens")
        );
        // A server of before the field.
        assert_eq!(
            done(json!({"createdBy": "agent", "creationSource": "server"})),
            divider("Auto-compacted before cache expiry 180K → 12K tokens")
        );
        assert_eq!(
            compaction_turn(
                json!({"idleCompaction": "onReturn"}),
                Some(json!({})),
                false
            ),
            divider("Context compacted before sending")
        );
    }

    #[test]
    fn a_compaction_someone_asked_for_keeps_its_message_and_words() {
        let counts = json!({"beforeTokenCount": 180_000, "afterTokenCount": 12_000});
        for message in [
            json!({}),
            // Not a bare `/compact`, or a reason this client does not know.
            json!({"text": "/compact the notes", "idleCompaction": "onReturn"}),
            json!({"text": "", "idleCompaction": "onReturn"}),
            json!({"attachments": [{"type": "file"}], "idleCompaction": "onReturn"}),
            json!({"idleCompaction": "forFun"}),
            json!({"idleCompaction": 4}),
        ] {
            assert_eq!(
                compaction_turn(message.clone(), Some(counts.clone()), false),
                (
                    vec![("Context compacted 180K → 12K tokens".to_owned(), false)],
                    true
                ),
                "{message}"
            );
        }
    }

    #[test]
    fn an_idle_compaction_shows_from_the_moment_its_turn_starts() {
        let running = |reason: &str, compaction: Option<Value>| {
            compaction_turn(json!({"idleCompaction": reason}), compaction, true)
        };
        let status = json!({"status": "running"});
        for (reason, label) in [
            (
                "beforeCacheExpires",
                "Compacting before the cache expires\u{2026}",
            ),
            ("onReturn", "Compacting\u{2026}"),
        ] {
            let live = (vec![(label.to_owned(), true)], false);
            assert_eq!(running(reason, None), live);
            assert_eq!(running(reason, Some(status.clone())), live);
        }
        // Its turn ended without compacting anything.
        assert_eq!(
            compaction_turn(json!({"idleCompaction": "onReturn"}), None, false),
            (vec![("Context compaction".to_owned(), false)], false)
        );
    }

    #[test]
    fn a_compaction_that_did_not_finish_does_not_say_it_did() {
        let label = |extra: Value| entry("compaction", extra).label;
        assert_eq!(
            label(json!({"status": "failed", "summary": " Out of tokens "})),
            "Context compaction failed · Out of tokens"
        );
        assert_eq!(
            label(json!({"status": "failed"})),
            "Context compaction failed"
        );
        for status in ["cancelled", "interrupted"] {
            assert_eq!(
                label(json!({"status": status})),
                "Context compaction stopped"
            );
        }
        for status in ["pending", "running", "waiting"] {
            assert_eq!(label(json!({"status": status})), "Compacting context");
        }
        assert_eq!(label(json!({})), "Context compacted");
    }

    #[test]
    fn a_message_sent_mid_turn_is_not_the_turn_s_answer() {
        let answer = |id: &str, extra: Value| {
            let mut fields = json!({"messageId": id, "text": id});
            for (key, value) in extra.as_object().expect("the message's fields") {
                fields[key] = value.clone();
            }
            item(id, "assistant_message", Some("run"), fields)
        };
        let answers = |last: Value| -> Vec<String> {
            let items = vec![
                item(
                    "u",
                    "user_message",
                    Some("run"),
                    json!({"messageId": "u", "text": "go"}),
                ),
                answer("a", json!({})),
                answer("b", last),
            ];
            rows(&thread(false), &detail(items), &Expansion::default())
                .into_iter()
                .filter_map(|row| match row {
                    Row::Assistant {
                        message,
                        show_meta: true,
                        ..
                    } => Some(message.id),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(answers(json!({"delivery": "async"})), ["a"]);
        for last in [
            json!({}),
            json!({"delivery": null}),
            json!({"delivery": "later"}),
        ] {
            assert_eq!(answers(last), ["b"]);
        }
    }

    /// The rows of a finished turn, folded: its fold, replies and compactions, by id or label.
    fn folded_turn(items: Vec<TurnItem>) -> Vec<String> {
        let prompt = json!({"messageId": "u", "text": "go"});
        let mut all = vec![item("u", "user_message", Some("run"), prompt)];
        all.extend(items);
        rows(&thread(false), &detail(all), &Expansion::default())
            .into_iter()
            .filter_map(|row| match row {
                Row::User(_) => None,
                Row::TurnFold { .. } => Some("fold".to_owned()),
                Row::Assistant { message, .. } => Some(message.id),
                Row::Compaction { label, .. } => Some(label),
                other => Some(format!("{other:?}")),
            })
            .collect()
    }

    fn reply(id: &str, delivery: Value) -> TurnItem {
        let fields = json!({"messageId": id, "text": id, "delivery": delivery});
        item(id, "assistant_message", Some("run"), fields)
    }

    fn command(id: &str) -> TurnItem {
        item(id, "command_execution", Some("run"), json!({"input": "ls"}))
    }

    /// T3's `async-note`, in `turnFoldReplies.test.ts`.
    #[test]
    fn a_message_sent_mid_turn_outlives_the_fold() {
        let note = || reply("note", json!("async"));
        // The turn's only reply.
        assert_eq!(
            folded_turn(vec![command("a"), note(), command("b")]),
            ["fold", "note"]
        );
        assert_eq!(
            folded_turn(vec![
                command("a"),
                note(),
                command("b"),
                reply("answer", Value::Null)
            ]),
            ["fold", "note", "answer"]
        );
        assert_eq!(
            folded_turn(vec![command("a"), reply("answer", Value::Null), note()]),
            ["fold", "answer", "note"]
        );
        // An ordinary reply before the last still folds.
        assert_eq!(
            folded_turn(vec![
                reply("first", Value::Null),
                command("a"),
                reply("answer", Value::Null)
            ]),
            ["fold", "answer"]
        );
        // Nothing left to hide: no fold.
        assert_eq!(folded_turn(vec![note()]), ["note"]);
    }

    #[test]
    fn the_last_compaction_outlives_the_fold() {
        let compaction = |id: &str, after: u64| {
            let counts = json!({"beforeTokenCount": 180_000, "afterTokenCount": after});
            item(id, "compaction", Some("run"), counts)
        };
        let label = |after: &str| format!("Context compacted 180K → {after} tokens");
        for work in [
            item("w", "reasoning", Some("run"), json!({"text": "Hm"})),
            command("w"),
        ] {
            let turn = vec![work, compaction("c", 12_000)];
            assert_eq!(folded_turn(turn), ["fold".to_owned(), label("12K")]);
        }
        // Folded dividers lose their place in the turn: only the latest shows.
        assert_eq!(
            folded_turn(vec![
                compaction("c", 12_000),
                command("a"),
                compaction("d", 9_000),
                reply("answer", Value::Null),
            ]),
            ["fold".to_owned(), label("9K"), "answer".to_owned()]
        );
        // Compactions alone make no fold.
        assert_eq!(
            folded_turn(vec![compaction("c", 12_000), compaction("d", 9_000)]),
            [label("12K"), label("9K")]
        );
    }

    #[test]
    fn an_idle_compaction_that_worked_without_a_reply_leaves_its_divider() {
        let message = json!({"messageId": "u", "text": "/compact",
            "idleCompaction": "beforeCacheExpires"});
        let items = vec![
            item("u", "user_message", Some("run"), message),
            item("w", "reasoning", Some("run"), json!({"text": "Hm"})),
            item("c", "compaction", Some("run"), json!({})),
        ];
        let rows = rows(&thread(false), &detail(items), &Expansion::default());
        assert!(
            rows.iter()
                .any(|row| matches!(row, Row::Compaction { label, .. }
                if label == "Auto-compacted before cache expiry")),
            "{rows:?}"
        );
    }
}
