//! Virtualization of the messages timeline: upstream renders it through
//! `LegendList` (`MessagesTimeline.tsx`), which mounts only the rows near
//! the viewport. Each row's height is kept from when it was last drawn
//! (an estimate stands in before that), so a frame lays out and paints only
//! the rows around the visible part; heights that change above the visible
//! part move the scroll offset with them, keeping what is on screen in place,
//! and so do rows that come or go.
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use eframe::egui::Id;

use crate::model::{Detail, Thread};
use crate::timeline::{self, Expansion, Message, Row, Showing, ToolCalls};
use crate::ui::composer_fold::ComposerFold;

/// The space above the first row.
pub(crate) const TOP: f32 = 24.0;

/// The space above the message that a thread opens at (`CHAT_LIST_ANCHOR_OFFSET`).
const ANCHOR: f32 = 16.0;

#[derive(Default)]
pub(crate) struct TimelineView {
    rows: Option<RowsCache>,
    /// Each row's height when last drawn, the space below it included.
    heights: HashMap<Id, f32>,
    /// The thread `offset` and `follow` belong to.
    pub thread_id: String,
    /// When that thread opened (egui's input time).
    pub opened_at: f64,
    /// The scroll offset for the next pass.
    pub offset: f32,
    /// The view sticks to the end as rows grow or arrive.
    pub follow: bool,
    /// The thread opens at the user's last message, once its rows are there.
    to_place: bool,
    /// That message, which stays at the top while the rows are measured and the answer grows, until
    /// the reader goes elsewhere (`holdTimelineRowTarget`).
    held: Option<Id>,
    /// Whether the scroll folded the composer of the thread.
    pub fold: ComposerFold,
    /// Rows drawn while text is selected stay drawn until the selection
    /// ends: egui drops a selection whose ends it does not see.
    pub pinned: HashSet<Id>,
    /// The viewport height of the last pass.
    pub viewport: f32,
    /// The wheel or the scroll bar moved the view this pass (the wheel
    /// delta is used up by then).
    pub scrolled: bool,
    /// The rows of the last pass, and the history control's height then.
    keys: Vec<Id>,
    header: f32,
    /// Those of them that it drew: their heights were what they showed. With each, the blocks of its
    /// text, in their order.
    seen: HashMap<Id, Vec<BlockTop>>,
    /// The answer a citation led to, which stays shown where only the last ones are.
    pub revealed: Option<String>,
    /// The first message or plan in view (find's reading position).
    pub first_entry: Option<String>,
    /// The turn a key asks for: the next one, or the one before.
    pub turn: Option<bool>,
    /// When the view stopped following the end (the Scroll to end pill
    /// shows 150ms later).
    pub away_since: Option<f64>,
}

/// Where a block of an answer starts: a paragraph, a list, a picture.
#[derive(Debug)]
pub(crate) struct BlockTop {
    pub id: Id,
    /// From the top of the row.
    pub top: f32,
    /// A picture takes its size once it is there.
    pub picture: bool,
}

struct RowsCache {
    thread_id: String,
    revision: u64,
    expansion: Expansion,
    showing: Showing,
    images: Vec<crate::generated_images::GeneratedImage>,
    rows: Arc<Vec<Row>>,
    live_answer: Option<String>,
}

impl TimelineView {
    /// The thread's rows, rebuilt only when the thread, the folds or what the reader wants to see of
    /// the tool `calls` change.
    pub fn rows(
        &mut self,
        thread: &Thread,
        detail: &Detail,
        expansion: &Expansion,
        calls: ToolCalls,
        revision: u64,
        images: &[crate::generated_images::GeneratedImage],
    ) -> Arc<Vec<Row>> {
        let showing = Showing {
            calls,
            revealed: self.revealed.clone(),
        };
        if let Some(cache) = &self.rows
            && cache.thread_id == thread.id
            && cache.revision == revision
            && cache.expansion == *expansion
            && cache.showing == showing
            && cache.images == images
        {
            return cache.rows.clone();
        }
        let mut rows = timeline::rows_showing(thread, detail, expansion, &showing);
        timeline::insert_generated_images(&mut rows, images);
        let rows = Arc::new(rows);
        self.rows = Some(RowsCache {
            thread_id: thread.id.clone(),
            revision,
            expansion: expansion.clone(),
            showing,
            images: images.to_vec(),
            rows: rows.clone(),
            live_answer: (calls == ToolCalls::Zen)
                .then(|| timeline::live_answer(detail))
                .flatten(),
        });
        rows
    }

    /// Opens in `expansion` what folds `entry_id` away from the rows made last. Whether there was
    /// something to open.
    pub fn unfold(
        &self,
        thread: &Thread,
        detail: &Detail,
        entry_id: &str,
        expansion: &mut Expansion,
    ) -> bool {
        let Some(last) = &self.rows else {
            return false;
        };
        timeline::unfold(thread, detail, &last.showing, entry_id, expansion)
    }

    /// What the agent is writing, where its answer shows only once it is whole.
    pub fn live_answer(&self) -> Option<&str> {
        self.rows.as_ref()?.live_answer.as_deref()
    }

    /// The answer `id`, among the rows made last.
    pub fn answer(&self, id: &str) -> Option<&Message> {
        self.rows.as_ref()?.rows.iter().find_map(|row| match row {
            Row::Assistant { message, .. } if message.id == id => Some(message),
            _ => None,
        })
    }

    /// The revision of the rows made last, if they are those of the thread `id`.
    pub fn rows_revision(&self, id: &str) -> Option<u64> {
        let last = self.rows.as_ref().filter(|last| last.thread_id == id);
        last.map(|last| last.revision)
    }

    pub fn first_visible_entry(&self) -> Option<String> {
        self.first_entry.clone()
    }

    /// Starts over on another thread, opened at `now`: it opens at its end, or `at_prompt`, the
    /// user's last message.
    pub fn open(&mut self, thread_id: &str, now: f64, at_prompt: bool) {
        if self.thread_id == thread_id {
            return;
        }
        self.thread_id = thread_id.to_owned();
        self.opened_at = now;
        self.follow = true;
        self.to_place = at_prompt;
        self.held = None;
        self.pinned.clear();
        self.keys.clear();
        self.seen.clear();
        self.header = 0.0;
        self.revealed = None;
        self.turn = None;
        // Heights are kept by message and turn ids, so threads opened again
        // come back measured; the map is dropped once it grows large.
        if self.heights.len() > 5000 {
            self.heights.clear();
        }
    }

    /// A thread that opens at the user's last message finds it among its first `rows`. Without one,
    /// a long turn having left it among the older ones, the thread opens at its end.
    pub fn place(&mut self, rows: &[Row]) {
        if !rows.is_empty() && std::mem::take(&mut self.to_place) {
            let last = rows.iter().rfind(|row| matches!(row, Row::User(_)));
            self.held = last.map(row_key);
            self.follow = self.held.is_none();
        }
    }

    /// Where the view starts to have the held message at its top, among the rows `keys`.
    pub fn held_offset(&mut self, keys: &[Id]) -> Option<f32> {
        let held = self.held?;
        // Taken out of the thread, it holds nothing.
        let Some(at) = keys.iter().position(|key| *key == held) else {
            self.held = None;
            return None;
        };
        let heights = keys[..at].iter().filter_map(|key| self.heights.get(key));
        let top = TOP + self.header + heights.sum::<f32>();
        Some((top - ANCHOR).max(0.0))
    }

    /// The reader goes elsewhere: the message that the thread opened at is held no more.
    pub fn let_go(&mut self) {
        self.held = None;
    }

    /// A message was sent from the thread: it shows, where the one before it was held.
    pub fn sent(&mut self) {
        self.follow |= self.held.take().is_some();
    }

    /// The rows are now `keys`, as high as `heights`, under a history control `header` high. Unless
    /// the view follows its end, the first row in sight that is still there stays where it was
    /// (`maintainVisibleContentPosition`), whether older turns came above it or rows left.
    pub fn keep_in_place(&mut self, keys: &[Id], heights: &[f32], header: f32) {
        let moved = header - self.header;
        self.header = header;
        if self.follow {
            return;
        }
        if self.keys != keys && !self.keys.is_empty() {
            let mut end = 0.0;
            let now: HashMap<Id, f32> = keys
                .iter()
                .zip(heights)
                .map(|(key, height)| {
                    end += height;
                    (*key, end - height)
                })
                .collect();
            // Where the view starts, from the first row on.
            let start = self.offset - TOP - (self.header - moved);
            // These two go along with the turn: they hold no place.
            let live = [Id::new("live-activity"), Id::new("working")];
            let mut top = 0.0;
            let mut before = None;
            for key in &self.keys {
                let height = self.heights.get(key).copied().unwrap_or_default();
                let bottom = top + height;
                if let Some(place) = now.get(key).filter(|_| !live.contains(key)) {
                    if bottom > start {
                        before = Some(place - top);
                        break;
                    }
                    // All that was in sight left: what follows takes its place.
                    before = Some(place + height - start);
                }
                top = bottom;
            }
            self.offset += before.unwrap_or_default();
        }
        self.offset += moved;
    }

    /// The rows of this pass, and those that it drew, with their blocks.
    pub fn drawn(&mut self, keys: Vec<Id>, seen: Vec<(Id, Vec<BlockTop>)>) {
        self.keys = keys;
        self.seen.clear();
        self.seen.extend(seen);
    }

    /// How far the line that is read moved since the last pass, in the row `key` that the top of the
    /// view cuts `at` that distance from its own. `now` are its blocks in this pass. None if the last
    /// pass did not draw the row: nothing of it was read yet.
    pub fn line_moved(&self, key: Id, at: f32, now: &[BlockTop]) -> Option<f32> {
        let before = self.seen.get(&key)?;
        // What a row without blocks shows more, it shows at its end.
        let Some(cut) = before.iter().rposition(|block| block.top <= at) else {
            return Some(0.0);
        };
        // Under the end of a picture, the text that follows it is read.
        let after = before.get(cut + 1).filter(|_| before[cut].picture);
        let read = after.unwrap_or(&before[cut]);
        let still = now.iter().find(|block| block.id == read.id);
        Some(still.map_or(0.0, |still| still.top - read.top))
    }

    /// The row's last drawn height, else an estimate (kept until it is drawn).
    pub fn height(&mut self, key: Id, row: &Row, width: f32) -> f32 {
        *self
            .heights
            .entry(key)
            .or_insert_with(|| estimate(row, width))
    }

    pub fn measured(&mut self, key: Id, height: f32) {
        self.heights.insert(key, height);
    }
}

/// A stable identity for a row across rebuilds.
pub(crate) fn row_key(row: &Row) -> Id {
    match row {
        Row::User(message) => Id::new(("user", &message.id)),
        Row::Assistant { message, .. } => Id::new(("assistant", &message.id)),
        Row::TurnFold { run_id, .. } => Id::new(("fold", run_id)),
        Row::Work { id, .. } => Id::new(("work", id)),
        Row::WorkToggle { group_id, .. } => Id::new(("toggle", group_id)),
        Row::WorkDetails { group_id, .. } => Id::new(("details", group_id)),
        Row::Working { .. } => Id::new("working"),
        Row::GeneratedImage { image } => Id::new(("generated", &image.path)),
        Row::WorktreeSetup { .. } => Id::new("worktree-setup"),
        Row::Plan(plan) => Id::new(("plan", &plan.id)),
        Row::HtmlRender(page) => Id::new(("html-render", &page.id)),
        Row::McpApp(app) => Id::new(("mcp-app", &app.id)),
        Row::Event { id, .. } => Id::new(("event", id)),
        // One live row whether it shows a tool or "Thinking".
        Row::LiveWork {
            active: false,
            group_id,
            ..
        } => Id::new(("work-live", group_id)),
        Row::LiveWork { .. } | Row::Thinking { .. } => Id::new("live-activity"),
        Row::Compaction { id, .. } => Id::new(("compaction", id)),
        Row::AttemptFold { attempt_id, .. } => Id::new(("attempt-fold", attempt_id)),
    }
}

/// A row's height before it is drawn, from its line count at the chat's
/// 14px type; drawing it corrects the guess.
fn estimate(row: &Row, width: f32) -> f32 {
    const LINE: f32 = 22.75;
    let lines = |text: &str, width: f32| -> f32 {
        let per_line = (width / 7.5).max(8.0);
        text.lines()
            .map(|line| (line.chars().count() as f32 / per_line).ceil().max(1.0))
            .sum()
    };
    let height = match row {
        Row::User(message) => {
            let images = if message.attachments.is_empty() {
                0.0
            } else {
                width * 0.3
            };
            lines(message.text.trim_end(), width * 0.8 - 24.0) * LINE + images + 24.0 + 28.0 + 16.0
        }
        Row::Assistant {
            message, show_meta, ..
        } => {
            let meta = if *show_meta { 30.0 + 16.0 } else { 8.0 };
            lines(&message.text, width - 8.0) * LINE + 4.0 + meta
        }
        Row::TurnFold { .. } => 4.0 + LINE + 8.0 + 1.0 + 6.0,
        Row::Work { .. } => 9.25 + LINE + 8.0,
        Row::WorkToggle { .. } => 6.0 + LINE + 8.0,
        Row::WorkDetails { entries, .. } => entries.len() as f32 * (5.25 + LINE) + 4.0,
        Row::Working { .. } => 37.0 + 4.0,
        Row::LiveWork { thought, .. } => 28.0 + if thought.is_some() { 28.0 } else { 0.0 } + 8.0,
        Row::Thinking { .. } => 28.0 + 8.0,
        Row::Compaction { .. } => 24.0 + 8.0,
        Row::AttemptFold { .. } => 34.0 + 8.0,
        // The card or divider, then the row's space.
        Row::Event { entries, .. } => {
            let card = match entries.first().and_then(|e| e.item_type.as_deref()) {
                Some("subagent") => 46.0,
                Some("fork") => 42.0,
                Some("thread_created") => 62.0,
                Some("link_request" | "handoff_request" | "feedback_request") => {
                    crate::ui::request_card::OUTCOME_ROW
                }
                _ => 40.0,
            };
            card + 8.0
        }
        Row::GeneratedImage { .. } => width.min(384.0) * 0.75 + 16.0,
        Row::WorktreeSetup { snapshot, embedded } => {
            crate::ui::worktree_setup::card_height(snapshot, *embedded, false)
        }
        // The frame (`px-1`) at its measured height, then `pb-2`.
        Row::HtmlRender(page) => page.render.frame_height(width - 8.0, None) + 8.0,
        Row::McpApp(_) => crate::mcp_app::DEFAULT_HEIGHT + 8.0,
        // The card: padding, header, its text (a long plan folded to 26rem
        // and the Expand button) and the row's space.
        Row::Plan(plan) => {
            let text = (lines(&plan.plan_markdown, width - 48.0) * LINE).min(416.0 + 60.0);
            4.0 + 40.0 + 24.0 + 16.0 + text + 16.0
        }
    };
    // Whole points, like the layout the guess stands in for.
    height.round()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_image_refreshes_the_rows_without_a_server_event() {
        let mut view = TimelineView::default();
        let thread = Thread {
            id: "t".into(),
            ..Default::default()
        };
        let detail = Detail::default();
        let expansion = Expansion::default();
        let empty = view.rows(&thread, &detail, &expansion, ToolCalls::ShowAll, 1, &[]);
        assert!(empty.is_empty());
        let images = vec![crate::generated_images::GeneratedImage {
            path: "/fixture/native/exec-image.png".into(),
            modified: std::time::SystemTime::UNIX_EPOCH,
            bytes: 128,
        }];
        let loaded = view.rows(&thread, &detail, &expansion, ToolCalls::ShowAll, 1, &images);
        assert!(matches!(&loaded[..], [Row::GeneratedImage { .. }]));
        assert!(estimate(&loaded[0], 768.0) > 0.0);
        let unchanged = view.rows(&thread, &detail, &expansion, ToolCalls::ShowAll, 1, &images);
        assert!(Arc::ptr_eq(&loaded, &unchanged));
    }

    /// A view of rows `names`, each 100 high, that starts `offset` under the top of the first.
    fn read(names: &[&str], offset: f32) -> TimelineView {
        let mut view = TimelineView::default();
        for name in names {
            view.measured(Id::new(name), 100.0);
        }
        view.drawn(names.iter().map(Id::new).collect(), Vec::new());
        view.offset = TOP + offset;
        view
    }

    /// Where the view starts once its rows are `names`.
    fn moved(view: &mut TimelineView, names: &[&str]) -> f32 {
        let keys: Vec<Id> = names.iter().map(Id::new).collect();
        view.keep_in_place(&keys, &vec![100.0; keys.len()], 0.0);
        view.offset - TOP
    }

    #[test]
    fn the_row_that_is_read_stays_where_it_is() {
        let all = ["a", "b", "c", "d", "e"];
        // Rows leave above it, and come back.
        assert_eq!(moved(&mut read(&all, 230.0), &["c", "d", "e"]), 30.0);
        assert_eq!(moved(&mut read(&["c", "d", "e"], 30.0), &all), 230.0);
        // Rows leave and come under it: nothing moves.
        assert_eq!(moved(&mut read(&all, 30.0), &["a", "d", "x"]), 30.0);
        // It leaves itself: the next one keeps its own place on screen.
        assert_eq!(moved(&mut read(&all, 230.0), &["a", "d", "e"]), 30.0);
        // Nothing of what was in sight stays, nor of what came after.
        assert_eq!(moved(&mut read(&all, 230.0), &["a", "b"]), 200.0);
        assert_eq!(moved(&mut read(&all, 230.0), &["x", "y"]), 230.0);
        assert_eq!(moved(&mut read(&all, 230.0), &[]), 230.0);
        // The line of a working turn goes along with it.
        let mut live = read(&["a"], 0.0);
        live.measured(Id::new("working"), 100.0);
        live.measured(Id::new("b"), 100.0);
        live.drawn(
            vec![Id::new("working"), Id::new("b"), Id::new("a")],
            Vec::new(),
        );
        assert_eq!(moved(&mut live, &["b", "a", "working"]), -100.0);
        // A view that follows its end stays with it.
        let mut follows = read(&all, 230.0);
        follows.follow = true;
        assert_eq!(moved(&mut follows, &["c"]), 230.0);
    }

    #[test]
    fn the_history_control_moves_the_rows_with_it() {
        let mut view = read(&["b", "c"], 50.0);
        let keys = ["a", "b", "c"].map(Id::new);
        view.keep_in_place(&keys, &[80.0, 100.0, 100.0], 40.0);
        assert_eq!(view.offset, TOP + 50.0 + 80.0 + 40.0);
        view.drawn(keys.to_vec(), Vec::new());
        view.measured(keys[0], 80.0);
        view.keep_in_place(&keys[1..], &[100.0, 100.0], 0.0);
        assert_eq!(view.offset, TOP + 50.0);
    }

    #[test]
    fn a_choice_of_what_shows_makes_the_rows_once() {
        let mut view = TimelineView::default();
        let (thread, detail) = (Thread::default(), Detail::default());
        let expansion = Expansion::default();
        let mut rows = |calls| view.rows(&thread, &detail, &expansion, calls, 1, &[]);
        let all = rows(ToolCalls::ShowAll);
        assert!(Arc::ptr_eq(&all, &rows(ToolCalls::ShowAll)));
        let zen = rows(ToolCalls::Zen);
        assert!(!Arc::ptr_eq(&all, &zen));
        assert!(Arc::ptr_eq(&zen, &rows(ToolCalls::Zen)));
        view.revealed = Some("m".into());
        let revealed = view.rows(&thread, &detail, &expansion, ToolCalls::Zen, 1, &[]);
        assert!(!Arc::ptr_eq(&zen, &revealed));
    }

    /// Coming back to a thread shows it as it is, without what a citation once led to.
    #[test]
    fn what_a_citation_revealed_hides_again_with_its_thread() {
        let mut view = TimelineView::default();
        view.open("a", 0.0, false);
        view.revealed = Some("m".into());
        view.open("a", 1.0, false);
        assert_eq!(view.revealed.as_deref(), Some("m"));
        view.open("b", 2.0, false);
        assert_eq!(view.revealed, None);
        view.open("a", 3.0, false);
        assert_eq!(view.revealed, None);
    }
}
