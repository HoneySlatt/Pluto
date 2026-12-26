//! The threads that a trimmed list leaves out (`listing.rs`): how many there are, and those read
//! since for a page, a search or a thread that opens (`olderSettledThreads.ts`,
//! `threadFamilies.ts`).

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use super::{State, Thread};
use crate::timeline::parse_time;

/// What a trimmed list says of the settled threads it leaves out
/// (`OrchestrationV2OlderSettledThreads`).
#[derive(Debug)]
pub struct OlderSettled {
    /// They were settled before this time, as the server wrote it.
    pub before: String,
    cut: DateTime<Utc>,
    /// How many of them each project has, those held here included.
    counts: HashMap<String, u64>,
    /// A change moved the counts since the server told them.
    moved: bool,
}

/// The counts by project, as the server sends them.
fn counts(sent: &Value) -> HashMap<String, u64> {
    let counts = sent.as_array().into_iter().flatten();
    let counts = counts.filter_map(|entry| {
        let project = entry["projectId"].as_str()?;
        Some((project.to_owned(), entry["count"].as_u64()?))
    });
    counts.collect()
}

impl OlderSettled {
    pub(super) fn of(snapshot: &Value) -> Option<Self> {
        let sent = &snapshot["olderSettled"];
        let before = sent["before"].as_str()?;
        Some(Self {
            cut: parse_time(before)?,
            before: before.to_owned(),
            counts: counts(&sent["counts"]),
            moved: false,
        })
    }

    /// `isOlderSettledThreadShell`: whether `thread` is one of them.
    fn includes(&self, thread: &Thread) -> bool {
        let settled = thread.settled_at.as_deref().and_then(parse_time);
        !thread.is_aside()
            && thread.delegated_from.is_none()
            && thread.settled_override.as_deref() == Some("settled")
            && settled.is_some_and(|settled| settled < self.cut)
    }

    /// Whether the counts still hold once `now` takes the place of `held`; none for a thread that
    /// is not there.
    fn hold(&self, held: Option<&Thread>, now: Option<&Thread>) -> bool {
        match (held, now) {
            // One of them, or not: nothing here says.
            (None, None) => false,
            // One of them that is read, or one that never was: a thread settles after it is made.
            (None, Some(now)) => {
                let made = parse_time(&now.created_at);
                now.is_aside() || self.includes(now) || made.is_some_and(|made| made >= self.cut)
            }
            (Some(held), now) => self.includes(held) == now.is_some_and(|now| self.includes(now)),
        }
    }
}

impl State {
    /// The settled threads that the list leaves out; none when it is whole.
    pub fn older_settled(&self) -> Option<&OlderSettled> {
        self.older.as_ref()
    }

    /// How many settled threads the list lacks in the projects that `within` picks by their id.
    pub fn count_unlisted(&self, within: impl Fn(&str) -> bool) -> u64 {
        let Some(older) = &self.older else {
            return 0;
        };
        let counted = older.counts.iter().filter(|(project, _)| within(project));
        let counted: u64 = counted.map(|(_, count)| count).sum();
        let held = self.threads.iter();
        let held = held.filter(|thread| within(&thread.project_id) && older.includes(thread));
        counted.saturating_sub(held.count() as u64)
    }

    /// What to ask of `getOlderSettledThreads` when a change moved the counts: they alone. Asked
    /// for once each time.
    pub fn take_recount(&mut self) -> Option<Value> {
        let older = self.older.as_mut()?;
        let before = json!({"settledAt": older.before});
        std::mem::take(&mut older.moved).then(|| json!({"before": before, "limit": 0}))
    }

    /// The answer to it.
    pub fn recounted(&mut self, page: &Value) {
        if let Some(older) = &mut self.older {
            older.counts = counts(&page["counts"]);
            self.revision += 1;
        }
    }

    /// Adds the threads of `read` that the list lacks, and returns them. It holds newer ones of the
    /// others, and those that left it since are not to come back.
    pub fn add_threads(&mut self, read: &Value) -> Result<Vec<Arc<Thread>>, String> {
        let read_at = read["snapshotSequence"].as_u64().unwrap_or_default();
        let threads = read["threads"].as_array().into_iter().flatten();
        let threads = threads
            .map(Thread::from_shell)
            .collect::<Result<Vec<_>, _>>()?;
        let lacks = |thread: &Thread| {
            let left = self
                .left
                .get(&thread.id)
                .is_some_and(|left| *left > read_at);
            thread.archived_at.is_none() && !left && self.threads.get(&thread.id).is_none()
        };
        let threads: Vec<_> = threads.into_iter().filter(lacks).map(Into::into).collect();
        if !threads.is_empty() {
            self.threads.extend(threads.clone());
            self.refresh_subagent_requests();
            self.revision += 1;
        }
        Ok(threads)
    }

    /// The change `sequence` makes `now` of the thread `id`, or takes it from the list.
    pub(super) fn thread_changes(&mut self, id: &str, now: Option<&Thread>, sequence: u64) {
        match now {
            Some(_) => self.left.remove(id),
            None => self.left.insert(id.to_owned(), sequence),
        };
        if let Some(older) = &mut self.older {
            let held = self.threads.get(id).map(|held| &**held);
            older.moved |= !older.hold(held, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUT: &str = "2026-12-20T00:00:00.000Z";

    fn row(id: &str, project: &str, settled: Option<&str>) -> Value {
        json!({"id": id, "projectId": project, "title": id, "createdAt": "2026-12-01T00:00:00.000Z",
            "updatedAt": "2026-12-01T00:00:00.000Z", "settledAt": settled,
            "settledOverride": settled.map(|_| "settled")})
    }

    fn old(id: &str) -> Value {
        row(id, "p", Some("2026-12-10T00:00:00.000Z"))
    }

    /// A list that leaves out two threads of `p` and one of `q`.
    fn trimmed() -> State {
        let mut state = State::default();
        let list = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 10, "projects": [],
            "threads": [row("open", "p", None), row("recent", "p", Some(CUT))],
            "olderSettled": {"before": CUT, "asOfSequence": 10, "counts": [
                {"projectId": "p", "count": 2}, {"projectId": "q", "count": 1}]}}});
        state.shell(&list).unwrap();
        state
    }

    fn updated(state: &mut State, sequence: u64, thread: Value) {
        let item = json!({"kind": "thread.updated", "sequence": sequence, "location": "active",
            "thread": thread});
        state.shell(&item).unwrap();
    }

    fn removed(state: &mut State, sequence: u64, id: &str) {
        let item = json!({"kind": "thread.removed", "sequence": sequence, "threadId": id});
        state.shell(&item).unwrap();
    }

    #[test]
    fn those_read_since_are_no_longer_missing() {
        let mut state = trimmed();
        assert_eq!(state.count_unlisted(|_| true), 3);
        assert_eq!(state.count_unlisted(|project| project == "q"), 1);
        let page = json!({"snapshotSequence": 12, "threads": [old("a")]});
        state.add_threads(&page).unwrap();
        assert_eq!(state.count_unlisted(|project| project == "p"), 1);
        // Read twice, it is there once.
        state.add_threads(&page).unwrap();
        assert_eq!(state.threads.len(), 3);
        assert_eq!(state.count_unlisted(|project| project == "p"), 1);
        // One that the server's changes bring is there too.
        updated(&mut state, 11, old("b"));
        assert_eq!(state.count_unlisted(|project| project == "p"), 0);
        assert_eq!(state.take_recount(), None);
    }

    #[test]
    fn a_page_never_undoes_what_changed_since_it_was_read() {
        let mut state = trimmed();
        let mut renamed = old("a");
        renamed["title"] = json!("Another title");
        updated(&mut state, 11, renamed);
        removed(&mut state, 12, "b");
        // Archived: it has left the list too.
        let archived = json!({"kind": "thread.updated", "sequence": 13, "location": "archived",
            "thread": old("c")});
        state.shell(&archived).unwrap();
        let page = json!({"snapshotSequence": 10, "threads": [old("a"), old("b"), old("c")]});
        state.add_threads(&page).unwrap();
        assert_eq!(state.threads.get("a").unwrap().title, "Another title");
        assert!(state.threads.get("b").is_none() && state.threads.get("c").is_none());
        // One that came back since is read again.
        let page = json!({"snapshotSequence": 14, "threads": [old("c")]});
        state.add_threads(&page).unwrap();
        assert!(state.threads.get("c").is_some());
    }

    #[test]
    fn the_counts_are_asked_for_again_when_a_change_moves_them() {
        let counts = json!({"before": {"settledAt": CUT}, "limit": 0});
        type Change = fn(&mut State);
        let moves: [(&str, Change); 3] = [
            ("one of them goes", |state| removed(state, 11, "a")),
            ("one of them opens again", |state| {
                updated(state, 11, row("a", "p", None));
            }),
            ("an open one is settled as if long ago", |state| {
                updated(state, 11, old("open"));
            }),
        ];
        for (what, moves) in moves {
            let mut state = trimmed();
            moves(&mut state);
            assert_eq!(state.take_recount(), Some(counts.clone()), "{what}");
            assert_eq!(state.take_recount(), None, "{what}, once");
            state.recounted(&json!({"counts": [{"projectId": "p", "count": 1}], "threads": []}));
            let left = u64::from(what != "an open one is settled as if long ago");
            assert_eq!(state.count_unlisted(|_| true), left, "{what}");
        }
        // Nor for what never was one of them, or stays one.
        let mut state = trimmed();
        let mut new = row("new", "p", None);
        new["createdAt"] = json!("2026-12-26T00:00:00.000Z");
        updated(&mut state, 11, new);
        let mut child = row("child", "p", None);
        child["lineage"] = json!({"relationshipToParent": "subagent", "parentThreadId": "open"});
        updated(&mut state, 12, child);
        updated(&mut state, 13, row("recent", "p", None));
        updated(&mut state, 14, old("a"));
        updated(&mut state, 15, old("a"));
        assert_eq!(state.take_recount(), None);
        // Of a whole list, nothing is missing.
        let mut whole = State::default();
        removed(&mut whole, 11, "a");
        assert_eq!(whole.take_recount(), None);
        assert_eq!(whole.count_unlisted(|_| true), 0);
    }
}
