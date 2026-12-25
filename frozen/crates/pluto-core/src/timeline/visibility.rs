//! How much of an agent's work the chat shows (T3's `toolCallVisibility`, `timelineRowEntries` in
//! `MessagesTimeline.logic.ts`). The filter works on the entries, before they fold and group: a
//! hidden call leaves no trace in a summary. Approvals, questions and errors always show.
use std::collections::HashSet;

use serde_json::Value;

use super::{
    Entry, WorkEntry, entry_attempts, indicates_failure, last_boundary, live_thought_line,
    subagent, terminal_assistant_ids,
};
use crate::model::{Detail, RunSummary, TurnItem};

/// `ToolCallVisibility`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolCalls {
    #[default]
    ShowAll,
    /// A call shows while it runs, and stays only if it fails.
    HideSuccessful,
    HideAll,
    /// Also hides what the agent writes before its answer, until the turn ends.
    Zen,
}

impl ToolCalls {
    /// The setting `toolCallVisibility`; a choice of a newer version shows everything.
    pub fn read(setting: &Value) -> Self {
        match setting.as_str() {
            Some("hideSuccessful") => Self::HideSuccessful,
            Some("hideAll") => Self::HideAll,
            Some("zen") => Self::Zen,
            _ => Self::ShowAll,
        }
    }

    /// `workEntryHiddenByToolCallVisibility`.
    fn hides(self, entry: &WorkEntry) -> bool {
        let hideable = matches!(
            entry.item_type.as_deref(),
            Some(
                "command_execution" | "file_change" | "file_search" | "web_search" | "dynamic_tool"
            )
        );
        match self {
            Self::ShowAll => false,
            Self::HideSuccessful => {
                hideable
                    && entry.status.as_deref() == Some("completed")
                    && !indicates_failure(entry)
            }
            Self::HideAll | Self::Zen => hideable,
        }
    }
}

/// What the timeline shows of a thread.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Showing {
    pub calls: ToolCalls,
    /// The answer a citation led to, which zen would hide.
    pub revealed: Option<String>,
}

/// The run that answers, while its provider's turn goes on.
pub(super) struct Answering<'a> {
    pub working: bool,
    pub unsettled: Option<&'a str>,
}

impl Showing {
    pub(super) fn zen(&self) -> bool {
        self.calls == ToolCalls::Zen
    }

    /// The entries that show.
    pub(super) fn filter(
        &self,
        entries: Vec<Entry>,
        detail: &Detail,
        answering: &Answering,
    ) -> Vec<Entry> {
        match self.calls {
            ToolCalls::ShowAll => entries,
            ToolCalls::Zen => self.answers_only(entries, detail, answering),
            calls => {
                let shown = |entry: &Entry| !matches!(entry, Entry::Work(w) if calls.hides(w));
                entries.into_iter().filter(shown).collect()
            }
        }
    }

    /// The prompts, the answers of the turns that ended, and what always shows.
    fn answers_only(
        &self,
        entries: Vec<Entry>,
        detail: &Detail,
        answering: &Answering,
    ) -> Vec<Entry> {
        let from = if answering.working {
            last_boundary(&entries).map_or(0, |index| index + 1)
        } else {
            entries.len()
        };
        let unfinished = answering.unsettled.filter(|_| answering.working);
        let terminal = terminal_assistant_ids(&entries);
        let steered = steer_answers(&entries);
        let complete = super::complete_superseded_replies(&entries, &entry_attempts(detail));
        let final_answers = final_answers(detail);
        let approvals = pending_requests(detail);
        let shown = |index: usize, entry: &Entry| match entry {
            Entry::Message(m) if m.role == "assistant" => {
                self.revealed.as_ref() == Some(&m.id)
                    || steered.contains(&m.id)
                    || complete.contains(&m.id)
                    || final_answers.contains(m.id.as_str())
                    || ((terminal.contains(&m.id) || m.notes.mid_turn)
                        && index < from
                        && (unfinished.is_none() || m.run_id.as_deref() != unfinished))
            }
            Entry::Work(w) => always_shows(w, &approvals),
            _ => true,
        };
        let kept = entries.into_iter().enumerate();
        kept.filter(|(index, entry)| shown(*index, entry))
            .map(|(_, entry)| entry)
            .collect()
    }
}

/// `workShownAsFinalAnswerOnly`.
fn always_shows(entry: &WorkEntry, pending: &HashSet<&str>) -> bool {
    if entry.source_kind == "event" {
        return !subagent(entry);
    }
    let kind = entry.item_type.as_deref();
    waiting_approval(entry, pending)
        || entry.question.is_some()
        || kind == Some("notification")
        || matches!(
            entry.source_kind.as_str(),
            "context-compaction" | "runtime.error"
        )
        || entry.tone == "error"
        || (kind == Some("error") && entry.status.as_deref() != Some("completed"))
}

/// `isPendingApproval`: the entry asks for an approval that nobody gave yet.
pub(super) fn waiting_approval(entry: &WorkEntry, pending: &HashSet<&str>) -> bool {
    let request = entry.item.as_ref().and_then(|item| item.str("requestId"));
    entry.item_type.as_deref() == Some("approval_request")
        && request.is_some_and(|id| pending.contains(id))
}

pub(super) fn pending_requests(detail: &Detail) -> HashSet<&str> {
    let requests = detail.runtime_requests.iter();
    requests
        .filter(|request| request.status == "pending")
        .map(|request| request.id.as_str())
        .collect()
}

/// The answers that the agent itself said were its last.
fn final_answers(detail: &Detail) -> HashSet<&str> {
    let items = detail.visible.iter().map(|row| &row.item);
    items
        .filter(|item| {
            item.kind == "assistant_message" && item.str("phase") == Some("final_answer")
        })
        .filter_map(|item| item.str("messageId"))
        .collect()
}

/// `deriveInFlightSteerAnswerIds`: what the agent answered to a steer, once it wrote again.
fn steer_answers(entries: &[Entry]) -> HashSet<String> {
    let mut answers = HashSet::new();
    let mut awaiting = false;
    let mut candidate: Option<&str> = None;
    for entry in entries {
        if matches!(entry, Entry::Work(w) if w.item_type.as_deref() == Some("reasoning")) {
            continue;
        }
        let reply = match entry {
            Entry::Message(m) if m.role == "assistant" => Some(m.id.as_str()),
            _ => None,
        };
        if let Some(answer) = candidate.take().filter(|_| reply.is_some()) {
            answers.insert(answer.to_owned());
        }
        match entry {
            Entry::Message(m) if m.role == "user" => awaiting = !entry.starts_response(),
            _ if reply.is_some() && awaiting => {
                candidate = reply;
                awaiting = false;
            }
            _ => {}
        }
    }
    answers
}

/// `turnEnded`: the provider's turn is over, though the run still settles.
pub(super) fn turn_ended(detail: &Detail, latest: Option<&RunSummary>) -> bool {
    let active = |status: &str| matches!(status, "preparing" | "starting" | "running" | "waiting");
    let Some(latest) = latest.filter(|latest| active(&latest.status)) else {
        return false;
    };
    let run = detail.runs.iter().find(|run| run.id == latest.run_id);
    let Some(attempt) = run.and_then(|run| run.active_attempt_id.as_deref()) else {
        return false;
    };
    let turns = detail.provider_turns.iter();
    let last = turns
        .filter(|turn| turn["runAttemptId"] == attempt)
        .max_by_key(|turn| turn["ordinal"].as_u64());
    last.and_then(|turn| turn["status"].as_str())
        .is_some_and(|status| !matches!(status, "pending" | "running"))
}

/// What `live_answer` reads of a text for its first sentence: the text grows with each update.
const PREVIEW: usize = 4096;

/// `liveAnswerPreview`: how the last thing the agent wrote or thought since the prompt starts, which
/// zen shows in place of "Thinking".
pub fn live_answer(detail: &Detail) -> Option<String> {
    let steer = |item: &TurnItem| {
        matches!(
            item.str("inputIntent"),
            Some("steer" | "promoted_queued_to_steer")
        )
    };
    let items = detail.visible.iter().rev().map(|row| &row.item);
    let since = items.take_while(|item| match item.kind.as_str() {
        "user_message" => steer(item),
        "notification" => false,
        _ => true,
    });
    since
        .filter(|item| matches!(item.kind.as_str(), "assistant_message" | "reasoning"))
        .map(|item| {
            let text = item.text();
            live_thought_line(&text[..text.floor_char_boundary(PREVIEW)])
        })
        .find(|line| !line.is_empty())
}

#[cfg(test)]
mod tests;
