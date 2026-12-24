//! The threads a client holds open: the selected one, on screen, and those it follows beside it.
//! Each has its own content and its own place in the server's events, so that two subscriptions
//! never touch each other's.
//!
//! The selected thread's content lies in the fields of `State`, where the views read it. The
//! others' lies in `State::followed`. A thread that is neither takes nothing: what still comes
//! for it is dropped, and its next subscription starts from a new snapshot.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Detail, History, State, VisibleItem, decode};
use crate::protocol::Action;

/// How long a thread left stays among the recent ones (`threadRetention.ts` `THREAD_SNAPSHOT_IDLE_TTL_MS`).
const RECENT_TTL: Duration = Duration::from_secs(5 * 60);
/// How many recent threads are kept, the last ones: a long thread's content takes megabytes, and
/// going through the sidebar in five minutes would keep them all.
const RECENT_MAX: usize = 8;

/// The content of one open thread, and how far its events were applied.
#[derive(Clone, Default)]
pub struct OpenThread {
    /// `None` until a snapshot came. Shared so a frame can hold it without copying it.
    pub detail: Option<Arc<Detail>>,
    /// `detail` came from the current subscription's snapshot, not from the recent threads.
    pub synced: bool,
    /// The last event applied.
    sequence: Option<u64>,
    /// Changes with `detail`. A `State` never gives the same number twice, for views that cache
    /// what they derive from a thread.
    pub revision: u64,
}

/// Which thread `State::detail` holds, or will hold once its snapshot comes.
#[derive(Default)]
pub(super) enum Selected {
    /// Nothing was said yet: the first snapshot says it. A state filled from a file, without
    /// opening anything, relies on it.
    #[default]
    Unsaid,
    Nothing,
    Thread(String),
}

impl Selected {
    fn is(&self, id: &str) -> bool {
        matches!(self, Self::Thread(selected) if selected == id)
    }
}

impl OpenThread {
    /// Applies an `OrchestrationV2ThreadStreamItem` of thread `id`. Whether `detail` changed.
    fn apply(&mut self, id: &str, item: &Value) -> Result<bool, String> {
        match item["kind"].as_str() {
            Some("synchronized") => return Ok(false),
            Some("snapshot") => {
                let projection = &item["projection"];
                if projection["thread"]["id"] != id {
                    return Ok(false);
                }
                let mut detail = Detail::decode(projection)?;
                if item["turnItemsOmitLocalVisible"] == true {
                    detail.restore_local_visible_items();
                }
                // An older server's rows hold the queued messages too, which the queue shows.
                detail.reconcile_visible();
                // A bounded snapshot carries its cursor; a full one replaces progressive state.
                detail.history = History {
                    cursor: item["historyCursor"].as_str().map(str::to_owned),
                    has_more: item["hasMoreHistory"].as_bool().unwrap_or(false),
                    latest_local_ordinal: item["latestLocalTurnOrdinal"].as_u64(),
                    loading: false,
                    error: None,
                };
                self.detail = Some(Arc::new(detail));
                self.synced = true;
                self.sequence = item["snapshotSequence"].as_u64();
                return Ok(true);
            }
            _ => {}
        }
        let sequence = item["sequence"]
            .as_u64()
            .ok_or("Missing thread event sequence")?;
        let event = &item["event"];
        if self.sequence.is_some_and(|last| sequence <= last) || event["threadId"] != id {
            return Ok(false);
        }
        self.sequence = Some(sequence);
        let Some(detail) = &mut self.detail else {
            return Ok(false);
        };
        Arc::make_mut(detail).apply(event)?;
        Ok(true)
    }

    /// The cursor of the older turns to request, or `None` when there is nothing to load or a
    /// load is under way.
    fn begin_history_load(&mut self) -> Option<String> {
        let detail = self.detail.as_mut()?;
        if !detail.history.has_more || detail.history.loading {
            return None;
        }
        let cursor = detail.history.cursor.clone()?;
        let history = &mut Arc::make_mut(detail).history;
        history.loading = true;
        history.error = None;
        Some(cursor)
    }

    /// The content, while the load that `cursor` asked for is still the one awaited.
    fn loading_from(&mut self, cursor: &str) -> Option<&mut Arc<Detail>> {
        self.detail
            .as_mut()
            .filter(|detail| detail.history.cursor.as_deref() == Some(cursor))
    }

    /// Whether `detail` changed.
    fn history_page(&mut self, cursor: &str, page: &Value, complete: bool) -> Result<bool, String> {
        let Some(detail) = self.loading_from(cursor) else {
            return Ok(false);
        };
        let rows: Vec<VisibleItem> = decode(&page["items"])?;
        let detail = Arc::make_mut(detail);
        detail.merge_older(rows.into_iter().filter(|row| row.item.is_known()).collect());
        if complete {
            detail.history.cursor = page["nextCursor"].as_str().map(str::to_owned);
            detail.history.has_more = page["hasMoreHistory"].as_bool().unwrap_or(false);
            detail.history.loading = false;
            detail.history.error = None;
        }
        Ok(true)
    }

    /// Whether `detail` changed.
    fn history_failed(&mut self, cursor: &str, message: String) -> bool {
        let Some(detail) = self.loading_from(cursor) else {
            return false;
        };
        let history = &mut Arc::make_mut(detail).history;
        history.loading = false;
        history.error = Some(message);
        true
    }
}

impl State {
    /// Selects `id` in place of the thread on screen, showing what is held of it, and gives the
    /// action that moves the subscription with it. Not sent, the thread left would still receive,
    /// and opened again it would have no snapshot and a hole in its events.
    #[must_use = "the subscription follows the selection only once this is sent"]
    pub fn select(&mut self, id: Option<&str>) -> Action {
        self.switch_detail(id);
        Action::Select(id.map(str::to_owned))
    }

    /// The thread left goes back among those followed if it is one, among the recent ones
    /// otherwise.
    pub(super) fn switch_detail(&mut self, id: Option<&str>) {
        self.forget_old_threads();
        let left = self.take_selected();
        let next = id.map_or(Selected::Nothing, |id| Selected::Thread(id.to_owned()));
        if let Selected::Thread(old) = std::mem::replace(&mut self.selected, next) {
            match self.followed.get_mut(&old) {
                Some(followed) => *followed = left,
                None => self.keep_recent(old, left),
            }
        }
        if let Some(id) = id {
            // The entry of a followed thread stays, empty, while the thread is selected.
            let opened = match self.followed.get_mut(id) {
                Some(followed) => std::mem::take(followed),
                None => self.take_recent(id),
            };
            self.put_selected(opened);
        }
        self.revision += 1;
    }

    /// Follows `id` beside the selected thread, whether or not it is selected too, until
    /// `unfollow`, and gives the action that subscribes to it. How many are followed is the
    /// caller's to bound.
    #[must_use = "the thread is subscribed to only once this is sent"]
    pub fn follow(&mut self, id: &str) -> Action {
        if !self.followed.contains_key(id) {
            self.forget_old_threads();
            let held = if self.selected.is(id) {
                OpenThread::default()
            } else {
                self.take_recent(id)
            };
            self.followed.insert(id.to_owned(), held);
        }
        Action::Follow(id.to_owned())
    }

    /// Stops following `id`, and gives the action that ends its subscription; it stays open while
    /// it is selected.
    #[must_use = "the subscription ends only once this is sent"]
    pub fn unfollow(&mut self, id: &str) -> Action {
        if let Some((id, left)) = self.followed.remove_entry(id) {
            self.forget_old_threads();
            self.keep_recent(id, left);
        }
        Action::Unfollow(id.to_owned())
    }

    /// The threads followed, the selected one included when it is one of them.
    pub fn followed(&self) -> impl Iterator<Item = &str> {
        self.followed.keys().map(String::as_str)
    }

    /// Whether what the server sends for `id` is applied: it is selected, or followed.
    pub fn is_open(&self, id: &str) -> bool {
        self.selected.is(id) || self.followed.contains_key(id)
    }

    /// Thread `id` as held now, if it is open.
    pub fn open_thread(&self, id: &str) -> Option<OpenThread> {
        if self.selected.is(id) {
            return Some(OpenThread {
                detail: self.detail.clone(),
                synced: self.detail_synced,
                sequence: self.thread_sequence,
                revision: self.detail_revision,
            });
        }
        self.followed.get(id).cloned()
    }

    /// Applies an `OrchestrationV2ThreadStreamItem` to the thread its route names, `id`, or to
    /// none when that thread is no longer open.
    pub fn thread(&mut self, id: &str, item: &Value) -> Result<(), String> {
        if matches!(self.selected, Selected::Unsaid)
            && item["kind"] == "snapshot"
            && !self.followed.contains_key(id)
        {
            self.selected = Selected::Thread(id.to_owned());
        }
        self.change(id, |thread| thread.apply(id, item))
    }

    /// Starts loading older turns of the open thread `id`: the cursor to request, or `None` when
    /// there is nothing to load or a load is under way.
    pub fn begin_history_load(&mut self, id: &str) -> Option<String> {
        let mut cursor = None;
        self.change(id, |thread| {
            cursor = thread.begin_history_load();
            Ok(cursor.is_some())
        })
        .ok()?;
        cursor
    }

    /// Merges an `OrchestrationV2ThreadHistoryPage` into the open thread `id`, unless a newer
    /// snapshot replaced the cursor that requested it. Only a `complete` page advances the cursor
    /// and ends the load.
    pub fn history_page(
        &mut self,
        id: &str,
        cursor: &str,
        page: &Value,
        complete: bool,
    ) -> Result<(), String> {
        self.change(id, |thread| thread.history_page(cursor, page, complete))
    }

    pub fn history_failed(&mut self, id: &str, cursor: &str, message: String) {
        // The change itself cannot fail.
        let _ = self.change(id, |thread| Ok(thread.history_failed(cursor, message)));
    }

    /// Forgets a thread the server deleted, unless it is selected: its reader decides what to
    /// show in its place.
    pub(super) fn thread_deleted(&mut self, id: &str) {
        self.followed.remove(id);
        self.recent.retain(|(recent, ..)| recent != id);
    }

    /// Runs `change` on the open thread `id`, and counts what it changed; it says whether it
    /// did. A thread that is not open is left alone.
    fn change(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut OpenThread) -> Result<bool, String>,
    ) -> Result<(), String> {
        if self.selected.is(id) {
            // Taken out of the fields rather than copied: a second handle on the content would
            // make each event copy it whole.
            let mut thread = self.take_selected();
            let changed = change(&mut thread);
            if changed == Ok(true) {
                self.changes += 1;
                thread.revision = self.changes;
                self.revision += 1;
            }
            self.put_selected(thread);
            return changed.map(drop);
        }
        let Some(thread) = self.followed.get_mut(id) else {
            return Ok(());
        };
        if change(thread)? {
            self.changes += 1;
            thread.revision = self.changes;
        }
        Ok(())
    }

    fn take_selected(&mut self) -> OpenThread {
        OpenThread {
            detail: self.detail.take(),
            synced: std::mem::take(&mut self.detail_synced),
            sequence: self.thread_sequence.take(),
            revision: std::mem::take(&mut self.detail_revision),
        }
    }

    fn put_selected(&mut self, thread: OpenThread) {
        self.detail = thread.detail;
        self.detail_synced = thread.synced;
        self.thread_sequence = thread.sequence;
        self.detail_revision = thread.revision;
    }

    fn forget_old_threads(&mut self) {
        self.recent
            .retain(|(.., since)| since.elapsed() < RECENT_TTL);
    }

    /// Keeps a thread no longer open for a while, in place of the oldest one once they are too
    /// many.
    fn keep_recent(&mut self, id: String, thread: OpenThread) {
        if thread.detail.is_none() {
            return;
        }
        if self.recent.len() >= RECENT_MAX {
            self.recent.remove(0);
        }
        self.recent.push((id, thread, Instant::now()));
    }

    /// What was kept of thread `id`, which its new subscription brings up to date; empty when
    /// nothing was.
    fn take_recent(&mut self, id: &str) -> OpenThread {
        let Some(index) = self.recent.iter().position(|(recent, ..)| recent == id) else {
            return OpenThread::default();
        };
        let (_, thread, _) = self.recent.remove(index);
        OpenThread {
            synced: false,
            ..thread
        }
    }
}
