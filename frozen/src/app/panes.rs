//! Two threads on screen: the main one, and the one a tab of the right panel shows beside it.
//!
//! `App` keeps one set of fields for the thread it draws. What belongs to one shown thread, its
//! composer included, waits in a `ParkedPane` while the other is drawn: `in_panel_pane` trades it
//! with `App`'s fields, draws, and trades back. So the timeline, the requests, the find and the
//! composer are the same code for both. `trade_pane` names every field of `App`: a new one does not
//! compile until it is said whether it belongs to one thread or to the window.
//!
//! One of the two is active, the last one pressed: it alone reads the keys. Where the panel lies
//! over the main thread, the panel's is the active one, however it came there: no key goes to what
//! is out of sight.
//! The panel's thread is followed only while its tab is the one shown, and only then has it a
//! composer: once hidden, what it held is a draft like any other thread's.
//!
//! What comes from outside a thread's drawing (a reply, an upload, a refusal) finds its composer by
//! its key, never by which one is drawn or active: `in_composer`.

mod areas;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{Context, Id, Order, Pos2, Rect};

use super::layout::{Layout, Place};
use super::{App, PanelTab, Screen};
use crate::model::{Detail, Thread};
use crate::theme;
use crate::timeline::Expansion;
use crate::ui::drafts::OpenDraft;

pub(crate) use areas::mark_current;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Side {
    #[default]
    Main,
    Panel,
}

/// Which of the two threads makes its rows anew when both changed. The cost is in laying out the
/// answer that grew: one does it, the other shows its last rows for that frame and goes first on
/// the next one. Neither waits twice in a row.
#[derive(Default)]
struct Turns {
    /// A thread took its turn in this frame.
    taken: bool,
    /// Who waited in the last frame, and who waits in this one.
    waited: Option<Side>,
    waits: Option<Side>,
}

impl Turns {
    fn next_frame(&mut self) {
        self.taken = false;
        self.waited = self.waits.take();
    }

    fn take(&mut self, side: Side) -> bool {
        let first = self.waited.is_none_or(|waited| waited == side);
        if self.taken || !first {
            self.waits = Some(side);
            return false;
        }
        self.taken = true;
        true
    }
}

/// What is made from the content of each thread on screen, once for every change of it: a long one
/// has thousands of items to look through.
#[derive(Default)]
pub(crate) struct PerThread<T>(RefCell<HashMap<String, (u64, T)>>);

impl<T: Clone> PerThread<T> {
    /// More than are on screen at once.
    const MAX: usize = 4;

    /// What `make` gave for the thread `id` at this `revision` (`App::detail_revision`).
    pub(crate) fn get(&self, id: &str, revision: u64, make: impl FnOnce() -> T) -> T {
        let kept = self.0.borrow();
        if let Some((_, made)) = kept.get(id).filter(|(at, _)| *at == revision) {
            return made.clone();
        }
        drop(kept);
        let made = make();
        let mut kept = self.0.borrow_mut();
        if kept.len() >= Self::MAX && !kept.contains_key(id) {
            kept.clear();
        }
        kept.insert(id.to_owned(), (revision, made.clone()));
        made
    }
}

/// What the panel's thread asked of the main view, done once that one is back.
type Later = Box<dyn FnOnce(&mut App)>;

#[derive(Default)]
pub(crate) struct Panes {
    /// The thread that is not in `App`'s fields: the panel's, while its tab is shown, or the main
    /// one while the panel's is being drawn.
    parked: Option<Box<ParkedPane>>,
    /// The panel's thread is being drawn: `App`'s fields are its own.
    drawing: bool,
    /// The main thread, while the panel's is being drawn.
    host: Option<String>,
    /// Where the last press was. The panel's only while a thread is shown there.
    active: Side,
    /// Where the right panel was last drawn.
    panel: Option<Rect>,
    /// How the window is shared in this frame, none while the threads are not on screen.
    layout: Option<Layout>,
    /// A thread was opened in the main view.
    arrived: bool,
    /// What had the keyboard on the last frame.
    focused: Option<Id>,
    later: Vec<Later>,
    /// The server said that the panel's thread is gone: it is not followed again.
    gone: Option<String>,
    /// The panel's thread in the list, and how many times it changed there.
    listed: Option<Arc<Thread>>,
    listed_changes: u64,
    /// The thread whose tab was opened to be written in (`write_in_panel`).
    wanted: Option<String>,
    turns: Turns,
    areas: areas::Areas,
}

/// What belongs to one shown thread and is needed to draw it.
#[derive(Default)]
struct ParkedPane {
    selected: Option<String>,
    expansion: Expansion,
    keep_scroll: bool,
    timeline_view: crate::ui::timeline_view::TimelineView,
    open_menu: Option<String>,
    picker_provider: Option<String>,
    picker_query: String,
    picker_legacy_open: bool,
    picker_jump: Option<usize>,
    picker_cycle: Option<i32>,
    bubble_popover: Option<(Rect, serde_json::Value)>,
    answer_sources: (u64, Option<String>, HashMap<String, Arc<HashSet<String>>>),
    tasks_open: bool,
    tasks_thread: Option<String>,
    find: crate::ui::thread_find::ThreadFind,
    find_paint: Option<crate::ui::thread_find::FindPaint>,
    find_attempts: u32,
    question_index: usize,
    question_advance: Option<(String, Instant)>,
    question_collapsed: Option<String>,
    /// `Questions::shown`.
    question_shown: Option<(String, String)>,
    request_scroll: Option<Rect>,
    /// `AgentRequests::cards_height`.
    cards_height: f32,
    typing_guard: crate::ui::typing_guard::TypingGuard,
    visited_turn: Option<(String, String)>,

    composer: String,
    composer_owner: String,
    composer_images: Vec<crate::ui::attachments::ComposerImage>,
    composer_files: Vec<crate::ui::attachments::ComposerFile>,
    composer_contexts: Vec<serde_json::Value>,
    /// What is being read for it: the readers hold this very list, so it moves with the composer.
    incoming_images: crate::ui::attachments::Incoming,
    prompt_recall: Option<(String, crate::ui::prompt_history::Position)>,
    prompt_length_error: Option<String>,
    composer_rect: Option<Rect>,
    composer_controls: (Option<&'static str>, Option<&'static str>),
    composer_focus: crate::ui::composer_focus::ComposerFocus,
    send_intent: Option<crate::ui::composer::SendIntent>,
    /// The next message is a research request, or asks for an image (`ChatMode`).
    research: bool,
    image: bool,
    command_menu: crate::ui::command_menu::MenuState,
    /// The selection and the comment being made in its timeline, its field and its chips.
    cite: crate::ui::cite::CiteState,
    queue_collapsed: bool,
    queue_drag: Option<(String, Option<usize>)>,
    queue_editing: Option<crate::ui::queue::QueuedEdit>,
    stash_open: bool,
    stash_highlighted: usize,
    implement_menu: Option<crate::ui::context_menu::State>,
    branch_query: String,
    branch_highlight: usize,
    branch_menu: Option<(crate::ui::context_menu::State, String)>,
}

impl Panes {
    fn place(&self) -> Place {
        self.layout.map_or(Place::Closed, |layout| layout.place)
    }

    /// The files attached in the composer that is not in `App`'s fields, those that a queued message
    /// set aside included.
    pub(crate) fn files_beside(
        &mut self,
    ) -> impl Iterator<Item = &mut crate::ui::attachments::ComposerFile> {
        self.parked.iter_mut().flat_map(|pane| {
            let ParkedPane {
                composer_files,
                queue_editing,
                ..
            } = &mut **pane;
            let set_aside = queue_editing.iter_mut().flat_map(|e| &mut e.saved.files);
            composer_files.iter_mut().chain(set_aside)
        })
    }
}

/// Takes the keyboard from `field`. Whether it had it.
fn give_up_focus(ctx: &Context, field: Option<Id>) -> bool {
    ctx.memory_mut(|m| {
        let had = m.focused().filter(|holder| field == Some(*holder));
        had.inspect(|field| m.surrender_focus(*field)).is_some()
    })
}

impl App {
    /// The panel's thread is the one being drawn.
    pub(crate) fn in_panel(&self) -> bool {
        self.panes.drawing
    }

    /// The thread whose panel, terminals and drawer are on screen: the main one, whichever is
    /// being drawn.
    pub(crate) fn main_thread_id(&self) -> Option<&String> {
        if self.panes.drawing {
            self.panes.host.as_ref()
        } else {
            self.selected.as_ref()
        }
    }

    /// The panel's thread as the list has it, once the panel follows it.
    pub(crate) fn thread_beside(&self) -> Option<Arc<Thread>> {
        self.panes.listed.clone()
    }

    /// The threads whose conversation is in sight: the main one, unless a page, the settings or the
    /// panel hides it, then the one of the panel's tab.
    pub(crate) fn threads_in_sight(&self) -> [Option<Arc<Thread>>; 2] {
        if self.screen != Screen::Main || self.settings_page.is_some() || self.page.is_some() {
            return [None, None];
        }
        let main = self.current_thread();
        let main = main.filter(|_| self.panes.place() != Place::Alone);
        [main, self.thread_beside()]
    }

    /// Whether the thread being drawn is the active one, whose keys these are.
    pub(crate) fn pane_has_keys(&self) -> bool {
        self.panes.drawing == self.panel_thread_active()
    }

    /// Whether the panel's thread is the active one, whichever is being drawn.
    pub(crate) fn panel_thread_active(&self) -> bool {
        self.panes.active == Side::Panel && self.panes.parked.is_some()
    }

    /// A thread was opened in the main view: the keys are its own, unless the panel hides it.
    pub(super) fn activate_main(&mut self) {
        self.panes.active = Side::Main;
        self.panes.arrived = true;
    }

    /// Whether what falls at `at`, a file or a press, can be for the thread being drawn: in a narrow
    /// window the panel lies over the main one.
    pub(crate) fn reaches_pane(&self, at: Pos2) -> bool {
        let panel = self.panes.panel;
        panel.is_none_or(|panel| panel.contains(at) == self.panes.drawing)
    }

    /// Runs `act` on the main view: at once, or when it is back if the panel's thread is being
    /// drawn, whose fields are not the ones to change.
    pub(crate) fn in_main_view(&mut self, act: impl FnOnce(&mut Self) + 'static) {
        if self.panes.drawing {
            self.panes.later.push(Box::new(act));
        } else {
            act(self);
        }
    }

    /// Whether the right panel is on screen, beside its thread.
    pub(crate) fn panel_on_screen(&self) -> bool {
        self.page.is_none() && self.panel_open() && self.current_thread().is_some()
    }

    /// The thread of the tab that the right panel shows, none when it shows something else.
    pub(crate) fn panel_thread(&self) -> Option<String> {
        if self.screen != Screen::Main || self.settings_page.is_some() || !self.panel_on_screen() {
            return None;
        }
        let main = self.selected.as_ref()?;
        match self.panels.get(main)?.active_tab()? {
            PanelTab::Thread { id } if id != main => Some(id.clone()),
            _ => None,
        }
    }

    /// The time of the thread that makes its rows anew. Called as each frame starts.
    pub(super) fn next_turn(&mut self, ctx: &Context) {
        // A frame laid out twice is one frame.
        if ctx.current_pass_index() == 0 {
            self.panes.turns.next_frame();
        }
    }

    /// Follows the panel to the thread it shows now, and only that one, those that launched the
    /// workflows on screen and those being rewound, and gives the keys to one of the two on screen.
    /// Called on every frame before anything is drawn, and again once the window's own keys did
    /// what they do.
    pub(super) fn sync_panes(&mut self, ctx: &Context, window: Rect) {
        let shown = self.panel_thread();
        let parked = self.panes.parked.as_ref();
        let mut arrived = std::mem::take(&mut self.panes.arrived);
        if parked.and_then(|pane| pane.selected.as_deref()) != shown.as_deref() {
            arrived = true;
            self.close_pane();
            self.panes.parked = shown.clone().map(|id| {
                Box::new(ParkedPane {
                    selected: Some(id),
                    ..ParkedPane::default()
                })
            });
            self.in_panel_pane(|app| {
                let owner = app.composer_key(false);
                app.take_up_composer(owner);
            });
            self.panes.gone = None;
        } else if parked.is_some_and(|pane| pane.composer_owner.is_empty()) {
            // Its thread took the main view and left it at once: its draft was put away for that.
            self.in_panel_pane(|app| {
                let owner = app.composer_key(false);
                app.take_up_composer(owner);
            });
        }
        self.follow_wanted(ctx, shown.as_ref());
        self.sync_followed(shown);
        self.follow_press(ctx);
        self.keep_keys_in_sight(ctx, window, arrived);
    }

    /// The panel's thread is the active one while the panel hides the main one, or from the moment
    /// it covers part of it (`arrived`, or the window's layout changed): what is left in sight there
    /// takes the keys back only when it is pressed.
    fn keep_keys_in_sight(&mut self, ctx: &Context, window: Rect, arrived: bool) {
        let threads = self.screen == Screen::Main && self.settings_page.is_none();
        let layout = threads.then(|| self.layout(window));
        let before = self.panes.place();
        self.panes.layout = layout;
        let place = self.panes.place();
        let hidden = place == Place::Alone && self.panes.active == Side::Main;
        let covered = self.main_composer_covered() && (arrived || place != before);
        if self.panes.parked.is_none() {
            return;
        }
        if hidden || covered {
            self.forget_wanted_terminal();
            self.activate_panel(ctx);
        } else if arrived && self.panes.active == Side::Main {
            // Its field takes the keyboard from nothing else, the panel's included.
            give_up_focus(ctx, self.field_beside());
        }
    }

    /// The panel shows its thread no more: its search would go on without it, and what its composer
    /// holds is that thread's draft from here on.
    pub(super) fn close_pane(&mut self) {
        self.in_panel_pane(|app| {
            app.close_thread_find();
            app.put_away_composer();
        });
        self.panes.parked = None;
    }

    fn sync_followed(&mut self, shown: Option<String>) {
        let listed = shown.as_ref();
        let listed = listed.and_then(|id| self.listed_thread(id)).cloned();
        let panes = &mut self.panes;
        let same = match (&panes.listed, &listed) {
            (Some(held), Some(now)) => Arc::ptr_eq(held, now),
            (held, now) => held.is_none() && now.is_none(),
        };
        if !same {
            panes.listed = listed;
            panes.listed_changes += 1;
        }
        if panes.listed.is_some() {
            panes.gone = None;
        }
        // The threads on screen, then what says how the workflow in one of them goes.
        let main = self.selected.as_ref();
        let parents = main.into_iter().chain(&shown);
        let parents = parents.filter_map(|id| Some(self.workflow_parent(id)?.id.clone()));
        // So does a thread that is to say when its rewind is over.
        let parents = parents.chain(self.rewinding_threads().map(str::to_owned));
        let others: Vec<String> = parents.filter(|id| Some(id) != main).collect();
        let shown = shown.filter(|id| self.panes.gone.as_ref() != Some(id));
        let mut wanted: Vec<String> = shown.into_iter().collect();
        for other in others {
            if !wanted.contains(&other) {
                wanted.push(other);
            }
        }
        let followed: Vec<String> = self.state.followed().map(str::to_owned).collect();
        for id in followed.iter().filter(|id| !wanted.contains(id)) {
            let unfollowed = self.state.unfollow(id);
            self.send(unfollowed);
        }
        for id in wanted.iter().filter(|id| !followed.contains(id)) {
            let follow = self.state.follow(id);
            self.send(follow);
        }
    }

    /// The side last pressed is the active one, or the one whose field took the keyboard since.
    fn follow_press(&mut self, ctx: &Context) {
        if !self.panel_on_screen() {
            self.panes.active = Side::Main;
            self.panes.panel = None;
        }
        let (pressed, at) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.interact_pos()));
        // A menu or a dialog over the threads belongs to whichever opened it.
        let on_them = |at: &Pos2| {
            let over = ctx.layer_id_at(*at);
            over.is_none_or(|layer| layer.order == Order::Background)
        };
        let at = at.filter(|at| pressed && on_them(at));
        if let Some(at) = at {
            let inside = self.panes.panel.is_some_and(|panel| panel.contains(at));
            if inside {
                self.panes.active = Side::Panel;
            } else if !self.main_composer_covered() || self.on_main_thread(at) {
                self.panes.active = Side::Main;
            }
        }
        let main_field = self.cite.editor_id;
        let pane_field = self.panes.parked.as_ref().map(|_| self.field_beside());
        let mut focused = ctx.memory(|m| m.focused());
        if let Some(pane_field) = pane_field {
            if at.is_some() {
                // egui takes the keyboard from a field once the press is released elsewhere: until
                // then what is typed would go to the thread that is no longer the active one.
                let other = if self.panes.active == Side::Panel {
                    main_field
                } else {
                    pane_field
                };
                if give_up_focus(ctx, other) {
                    focused = None;
                }
            } else if focused.is_some() && focused != self.panes.focused {
                if focused == main_field {
                    self.panes.active = Side::Main;
                } else if focused == pane_field {
                    self.panes.active = Side::Panel;
                }
            }
        }
        self.panes.focused = focused;
    }

    /// Whether `at` is on the main thread itself, beside the panel that covers some of it: not on
    /// the window's own buttons above it, nor on the sidebar.
    fn on_main_thread(&self, at: Pos2) -> bool {
        let layout = self.panes.layout.as_ref();
        layout.is_some_and(|Layout { main, .. }| {
            main.contains(at) && at.y > main.top() + theme::TOPBAR_HEIGHT
        })
    }

    /// Runs `act` with the panel's thread in `App`'s fields, then puts the main one back whatever
    /// way `act` returned, and does what it left for the main view. `None` without such a thread.
    pub(crate) fn in_panel_pane<R>(&mut self, act: impl FnOnce(&mut Self) -> R) -> Option<R> {
        if self.panes.drawing || !self.trade_places() {
            return None;
        }
        let done = act(self);
        self.trade_places();
        for later in std::mem::take(&mut self.panes.later) {
            later(self);
        }
        Some(done)
    }

    /// Runs `act` with the active thread in `App`'s fields: what a key asks of a thread is asked of
    /// that one.
    pub(crate) fn in_active_pane<R>(&mut self, act: impl FnOnce(&mut Self) -> R) -> Option<R> {
        if self.panel_thread_active() {
            self.in_panel_pane(act)
        } else {
            Some(act(self))
        }
    }

    /// Runs `act` with the composer `key` (`App::composer_key`) in `App`'s fields. `None` when it is
    /// not on screen: what it holds is in the drafts.
    pub(crate) fn in_composer<R>(
        &mut self,
        key: &str,
        act: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        if self.composer_owner == key {
            return Some(act(self));
        }
        let waits = self.panes.parked.as_ref();
        waits.filter(|pane| pane.composer_owner == key)?;
        if !self.panes.drawing {
            return self.in_panel_pane(act);
        }
        // The panel's thread is being drawn: the main one is lent for the time of `act`.
        self.trade_places();
        let done = act(self);
        self.trade_places();
        Some(done)
    }

    /// Which of the two has the composer `key`, whichever is being drawn: true for the panel. None
    /// when it is not on screen.
    pub(crate) fn composer_side(&self, key: &str) -> Option<bool> {
        if self.composer_owner == key {
            return Some(self.panes.drawing);
        }
        let waits = self.panes.parked.as_ref();
        let waits = waits.filter(|pane| pane.composer_owner == key);
        waits.map(|_| !self.panes.drawing)
    }

    /// Whether the composer `key` is on screen, in the main view or in the panel.
    pub(crate) fn composer_on_screen(&self, key: &str) -> bool {
        self.composer_side(key).is_some()
    }

    /// The composer on screen at `at`: its key and its box.
    pub(crate) fn composer_at(&self, at: Pos2) -> Option<(String, Rect)> {
        let on_panel = self.panes.panel.is_some_and(|panel| panel.contains(at));
        let (key, rect) = if on_panel {
            let pane = self.panes.parked.as_ref()?;
            (&pane.composer_owner, pane.composer_rect?)
        } else {
            (&self.composer_owner, self.composer_rect?)
        };
        rect.contains(at).then(|| (key.clone(), rect))
    }

    /// Whether the panel lies over the main thread's composer: it does in a narrow window, or once
    /// it takes the whole one.
    pub(crate) fn main_composer_covered(&self) -> bool {
        matches!(self.panes.place(), Place::Over | Place::Alone)
    }

    /// Whether the panel, opened now on another tab, would hide what the user works on: the main
    /// thread under it, or the tab in front.
    pub(crate) fn panel_in_the_way(&mut self) -> bool {
        let working = self.panel_on_screen() && self.panes.active == Side::Panel;
        let terminal = matches!(self.panel().active_tab(), Some(PanelTab::Terminal { .. }))
            && self.terminal_focused();
        let layout = self.panes.layout;
        let place = layout.map(|layout| self.panel_place(layout.workspace.width()));
        working || terminal || matches!(place, Some(Place::Over | Place::Alone))
    }

    /// Asks that the next words typed go to the thread `id`, whose tab was just opened in the panel.
    pub(crate) fn write_in_panel(&mut self, id: &str) {
        self.panes.wanted = Some(id.to_owned());
    }

    /// Gives the keyboard to the panel's thread if its tab was opened to be written in.
    fn follow_wanted(&mut self, ctx: &Context, shown: Option<&String>) {
        let wanted = self.panes.wanted.take();
        if wanted.is_some() && wanted.as_ref() == shown {
            self.activate_panel(ctx);
        }
    }

    /// The keys, and the keyboard, are the panel's thread's from here on.
    fn activate_panel(&mut self, ctx: &Context) {
        self.panes.active = Side::Panel;
        // A field, or a terminal of the main thread's drawer, does not give it up by itself.
        give_up_focus(ctx, self.cite.editor_id);
        if self.terminal_focused() {
            give_up_focus(ctx, ctx.memory(|m| m.focused()));
        }
        self.in_panel_pane(|app| app.composer_focus.opened());
    }

    /// Whether some of the active thread is in sight. Once the panel takes the whole view, the main
    /// one is not, and what is shown there may be no thread.
    pub(crate) fn active_thread_in_sight(&self) -> bool {
        self.panel_thread_active() || self.panes.place() != Place::Alone
    }

    /// Whether a menu is open, in either of the two threads.
    pub(crate) fn menu_open(&self) -> bool {
        let beside = self.panes.parked.as_ref();
        self.open_menu.is_some() || beside.is_some_and(|pane| pane.open_menu.is_some())
    }

    /// The field of the composer that is not in `App`'s fields.
    pub(crate) fn field_beside(&self) -> Option<Id> {
        self.panes.parked.as_ref()?.cite.editor_id
    }

    /// What the composer that is not in `App`'s fields holds, by its key.
    pub(crate) fn composer_beside(&self) -> Option<(&str, OpenDraft<'_>)> {
        let pane = self.panes.parked.as_deref()?;
        // Put away already: its thread took the main view in this very frame.
        if pane.composer_owner.is_empty() {
            return None;
        }
        let held = OpenDraft::of(
            pane.queue_editing.as_ref(),
            &pane.composer,
            &pane.composer_images,
            &pane.composer_files,
            &pane.composer_contexts,
        );
        Some((&pane.composer_owner, held))
    }

    /// Trades `App`'s fields with those of the thread that waits. Whether there is one.
    fn trade_places(&mut self) -> bool {
        let Some(mut pane) = self.panes.parked.take() else {
            return false;
        };
        let to_panel = !self.panes.drawing;
        self.panes.host = self.selected.clone().filter(|_| to_panel);
        self.trade_pane(&mut pane);
        self.panes.drawing = to_panel;
        self.panes.parked = Some(pane);
        true
    }

    /// Where the right panel is drawn: what is pressed there makes its thread the active one.
    pub(super) fn panel_drawn_at(&mut self, panel: Rect) {
        self.panes.panel = Some(panel);
    }

    /// Thread `id` left the list: it is not followed again unless it comes back.
    pub(super) fn thread_gone(&mut self, id: &str) {
        self.panes.gone = Some(id.to_owned());
    }

    /// Whether the thread being drawn, in the panel, is known to be gone: removed, or refused by a
    /// server whose list does not have it.
    pub(crate) fn panel_thread_missing(&self) -> bool {
        let Some(id) = self.selected.as_ref() else {
            return true;
        };
        self.panes.gone.as_ref() == Some(id)
            || (self.panes.listed.is_none() && self.thread_retry.contains_key(id))
    }

    /// Whether every attempt to subscribe to the thread being drawn failed.
    pub(crate) fn thread_load_failed(&self) -> bool {
        let id = self.selected.as_ref();
        id.and_then(|id| self.thread_retry.get(id))
            .is_some_and(|(attempts, _)| *attempts > super::THREAD_RETRIES)
    }

    /// The content of the thread `id` when it is on screen, in the main view or in the panel.
    pub(crate) fn open_detail(&self, id: &str) -> Option<Arc<Detail>> {
        // The main thread first: a state filled from a file has its content without a selection.
        let main = self.state.detail.as_ref().filter(|d| d.id() == id);
        main.cloned()
            .or_else(|| self.state.open_thread(id)?.detail)
            .filter(|detail| detail.id() == id)
    }

    /// Changes with the content of the thread `id`, when `open_detail` gives one.
    pub(crate) fn detail_revision(&self, id: &str) -> u64 {
        // A state filled from a file has its content without a selection.
        let open = self.state.open_thread(id);
        open.map_or(self.state.revision, |open| open.revision)
    }

    /// Whether the content of the thread being drawn comes from its current subscription.
    pub(crate) fn detail_synced(&self) -> bool {
        if !self.panes.drawing {
            return self.state.detail_synced;
        }
        let id = self.selected.as_deref();
        id.and_then(|id| self.state.open_thread(id))
            .is_some_and(|thread| thread.synced)
    }

    /// Changes with what the rows of the thread being drawn come from, for what is cached from it.
    /// The panel's thread has its own, so that the main one's stream does not rebuild its rows.
    pub(crate) fn rows_revision(&self) -> u64 {
        if !self.panes.drawing {
            return self.state.revision;
        }
        let id = self.selected.as_deref();
        let content = id
            .and_then(|id| self.state.open_thread(id))
            .map_or(0, |thread| thread.revision);
        // Neither ever goes down for a thread, so the sum tells every change.
        content + self.panes.listed_changes
    }

    /// The revision whose rows the thread being drawn, `id`, shows in this frame: `now`, or that of
    /// its last ones while the other thread makes its own (`Turns`).
    pub(crate) fn shown_revision(&mut self, ctx: &Context, id: &str, now: u64) -> u64 {
        let Some(last) = self.timeline_view.rows_revision(id) else {
            return now;
        };
        let side = if self.panes.drawing {
            Side::Panel
        } else {
            Side::Main
        };
        if last == now || self.panes.turns.take(side) {
            return now;
        }
        ctx.request_repaint();
        last
    }

    /// Exchanges what belongs to one shown thread with `pane`.
    ///
    /// Both sides name every field, without `..`: one added to either is not forgotten here. A
    /// field that is `_` belongs to the window, or is already kept by thread, message or request.
    ///
    /// Of the composer's own, some of a field stays, for both: the answers that come outside a
    /// thread's drawing and are kept by what was asked (`file_uploads`, the branches and the pull
    /// requests listed, a resume's continuation), the prompts put aside, and the citation being
    /// revealed, which names its thread.
    fn trade_pane(&mut self, pane: &mut ParkedPane) {
        use std::mem::swap;
        let Self {
            panes: _,
            side_chats: _,
            subagents: _,
            screen: _,
            connect: _,
            link: _,
            sidebar_drag: _,
            sidebar_zones: _,
            sidebar_sweep: _,
            sidebar_rows: _,
            composer_rect,
            clones_streaming: _,
            link_inbox: _,
            pending_links: _,
            worktree_setups: _,
            worktree_streams: _,
            resent: _,
            keep_full_history: _,
            clones: _,
            clone_toasts: _,
            permission_notice_shown: _,
            closed_views: _,
            quit_hold: _,
            undo: _,
            pending_commands: _,
            advance: _,
            slow_toast: _,
            migration_toast: _,
            keybindings_toast_at: _,
            shell_server: _,
            focused: _,
            window: _,
            streams: _,
            local_failures: _,
            state: _,
            selected,
            thread_retry: _,
            replies: _,
            draft_project_id: _,
            draft_key: _,
            draft_listed: _,
            draft_menu: _,
            fanout: _,
            fanout_picking: _,
            draft_env_mode: _,
            draft_workspace: _,
            branch_picker,
            composer,
            composer_owner,
            composer_images,
            composer_files,
            file_uploads: _,
            unwanted_uploads: _,
            prompt_recall,
            incoming_images,
            typography: _,
            lightbox: _,
            video_overlay: _,
            turn_sends: _,
            drafts,
            file_writer: _,
            block_turn_starts: _,
            status: _,
            expansion,
            settled_expanded: _,
            snoozed_expanded: _,
            keep_scroll,
            timeline_view,
            open_menu,
            sidebar_open: _,
            sidebar_sheet_open: _,
            mobile: _,
            composer_selection: _,
            fallback_options: _,
            sticky_models: _,
            composer_runtime: _,
            composer_interaction: _,
            command_menu,
            composer_contexts,
            bubble_popover,
            expanded_user_messages: _,
            user_text_sizes: _,
            answer_sources,
            tasks_open,
            queue,
            mcp_apps: _,
            thread_details: _,
            thread_search: _,
            storage_report: _,
            scheduled: _,
            storage_stream: _,
            storage_running: _,
            tasks_thread,
            picker_provider,
            picker_query,
            picker_legacy_open,
            picker_jump,
            picker_cycle,
            composer_controls,
            nav_back: _,
            recent: _,
            nav_forward: _,
            navigating: _,
            rewind: _,
            other_rewinds: _,
            dismissed_notices: _,
            revealed_notices: _,
            send_intent,
            background_launches: _,
            secrets: _,
            pasted_keys: _,
            agent_requests,
            mcp_sign_ins: _,
            tools: _,
            access: _,
            diagnostics: _,
            text_generators: _,
            voice: _,
            read_aloud: _,
            unsaved_settings: _,
            organize: _,
            deleted_threads: _,
            projects: _,
            folders: _,
            worktree_layout: _,
            new_worktrees: _,
            links: _,
            handoffs: _,
            provider_sign_in: _,
            provider_install: _,
            acp_agents: _,
            stash,
            typing_guard,
            composer_focus,
            prompt_length_error,
            dismissed_provider_status: _,
            restoring_branch: _,
            notice_busy: _,
            run_stops: _,
            context_readings: _,
            dismissed_thread_errors: _,
            favorite_models: _,
            panels: _,
            launcher_highlight: _,
            launcher_focused: _,
            palette: _,
            browse: _,
            thread_menu: _,
            last_visited: _,
            visited_turn,
            project_scope: _,
            scope_menu: _,
            renaming: _,
            rename_focus: _,
            last_row_click: _,
            hero_project_menu: _,
            toasts: _,
            thread_notifications: _,
            regenerated_titles: _,
            announcer: _,
            git: _,
            plans,
            publish: _,
            last_editor: _,
            open_in_menu: _,
            media_pending: _,
            media_menu: _,
            scratch: _,
            selection: _,
            selection_anchor: _,
            selection_menu: _,
            terminal_metadata: _,
            discovered_servers: _,
            terminal_metadata_open: _,
            local_servers: _,
            thread_repositories: _,
            text_menu: _,
            pending_copy: _,
            cite,
            find,
            find_paint,
            find_attempts,
            find_keys: _,
            tool_outputs: _,
            command_outputs: _,
            preview: _,
            html_renders: _,
            design: _,
            design_home: _,
            chat_mode,
            chat_files: _,
            chat_versions: _,
            chat_projects: _,
            pending_chat_export: _,
            memory: _,
            confirm: _,
            snooze_dialog: _,
            linked_prs: _,
            prices_dialog: _,
            custom_model_input: _,
            accent_picker: _,
            custom_model_editor: _,
            env_drafts: _,
            provider_saves: _,
            add_instance: _,
            source_control_expanded: _,
            settings_scope: _,
            action_editor: _,
            last_script: _,
            icon_picker: _,
            egui_ctx: _,
            drawers: _,
            keybinding_edit: _,
            new_keybinding: _,
            keybinding_search: _,
            keybinding_search_focus: _,
            panel_width: _,
            diff_scopes: _,
            diff_scope_menu: _,
            diff_commits: _,
            diff_repositories: _,
            diff_find: _,
            diff_reading: _,
            diff_file_menu: _,
            diff_lazy: _,
            diff_file_patches: _,
            workspace_refreshes: _,
            edits: _,
            review: _,
            panel_tab_menu: _,
            saved_panels: _,
            proactive: _,
            server_browser: _,
            server_previews_listed: _,
            diff_branch_refs: _,
            diff_contents: _,
            diff_rows: _,
            diff_expanded: _,
            diff_base_refs: _,
            base_ref_query: _,
            diff_refs: _,
            diff_tree_open: _,
            diff_list_overflows: _,
            diff_tree_selected: _,
            diff_tree_collapsed: _,
            diff_scope_menu_suppress: _,
            diffs: _,
            diff_open_files: _,
            diff_wrap: _,
            diff_split: _,
            diff_ignore_whitespace: _,
            diff_reveal: _,
            question_index,
            question_advance,
            question_collapsed,
            request_scroll,
            requests_ready: _,
            responding: _,
            reply_commands: _,
            search: _,
            settings_page: _,
            settings_picker: _,
            page: _,
            workflows: _,
            discovery: _,
            providers_selected: _,
            providers_refreshing: _,
            usage: _,
            prs: _,
            issues: _,
            files: _,
            content_search: _,
            terminals: _,
            client_settings: _,
            client_settings_path: _,
            settings_search: _,
            settings_search_active: _,
            settings_target: _,
            archived: _,
            archive_menu: _,
            settings_edits: _,
            secret_fields: _,
            highlighter: _,
            now: _,
            vcs: _,
            watched_vcs: _,
            vcs_init: _,
        } = self;
        let ParkedPane {
            selected: parked_selected,
            expansion: parked_expansion,
            keep_scroll: parked_keep_scroll,
            timeline_view: parked_timeline_view,
            open_menu: parked_open_menu,
            picker_provider: parked_picker_provider,
            picker_query: parked_picker_query,
            picker_legacy_open: parked_picker_legacy_open,
            picker_jump: parked_picker_jump,
            picker_cycle: parked_picker_cycle,
            bubble_popover: parked_bubble_popover,
            answer_sources: parked_answer_sources,
            tasks_open: parked_tasks_open,
            tasks_thread: parked_tasks_thread,
            find: parked_find,
            find_paint: parked_find_paint,
            find_attempts: parked_find_attempts,
            question_index: parked_question_index,
            question_advance: parked_question_advance,
            question_collapsed: parked_question_collapsed,
            question_shown,
            request_scroll: parked_request_scroll,
            cards_height,
            typing_guard: parked_typing_guard,
            visited_turn: parked_visited_turn,
            composer: parked_composer,
            composer_owner: parked_composer_owner,
            composer_images: parked_composer_images,
            composer_files: parked_composer_files,
            composer_contexts: parked_composer_contexts,
            incoming_images: parked_incoming_images,
            prompt_recall: parked_prompt_recall,
            prompt_length_error: parked_prompt_length_error,
            composer_rect: parked_composer_rect,
            composer_controls: parked_composer_controls,
            composer_focus: parked_composer_focus,
            send_intent: parked_send_intent,
            research,
            image,
            command_menu: parked_command_menu,
            cite: parked_cite,
            queue_collapsed,
            queue_drag,
            queue_editing,
            stash_open,
            stash_highlighted,
            implement_menu,
            branch_query,
            branch_highlight,
            branch_menu,
        } = pane;
        swap(selected, parked_selected);
        swap(expansion, parked_expansion);
        swap(keep_scroll, parked_keep_scroll);
        swap(timeline_view, parked_timeline_view);
        swap(open_menu, parked_open_menu);
        swap(picker_provider, parked_picker_provider);
        swap(picker_query, parked_picker_query);
        swap(picker_legacy_open, parked_picker_legacy_open);
        swap(picker_jump, parked_picker_jump);
        swap(picker_cycle, parked_picker_cycle);
        swap(bubble_popover, parked_bubble_popover);
        swap(answer_sources, parked_answer_sources);
        swap(tasks_open, parked_tasks_open);
        swap(tasks_thread, parked_tasks_thread);
        swap(find, parked_find);
        swap(find_paint, parked_find_paint);
        swap(find_attempts, parked_find_attempts);
        swap(question_index, parked_question_index);
        swap(question_advance, parked_question_advance);
        swap(question_collapsed, parked_question_collapsed);
        swap(&mut drafts.questions.shown, question_shown);
        swap(request_scroll, parked_request_scroll);
        swap(&mut agent_requests.cards_height, cards_height);
        swap(typing_guard, parked_typing_guard);
        swap(visited_turn, parked_visited_turn);

        swap(composer, parked_composer);
        swap(composer_owner, parked_composer_owner);
        swap(composer_images, parked_composer_images);
        swap(composer_files, parked_composer_files);
        swap(composer_contexts, parked_composer_contexts);
        swap(incoming_images, parked_incoming_images);
        swap(prompt_recall, parked_prompt_recall);
        swap(prompt_length_error, parked_prompt_length_error);
        swap(composer_rect, parked_composer_rect);
        swap(composer_controls, parked_composer_controls);
        swap(composer_focus, parked_composer_focus);
        swap(send_intent, parked_send_intent);
        swap(&mut chat_mode.research, research);
        swap(&mut chat_mode.image, image);
        command_menu.trade(parked_command_menu);
        swap(cite, parked_cite);
        swap(&mut cite.target, &mut parked_cite.target);
        swap(&mut queue.collapsed, queue_collapsed);
        swap(&mut queue.drag, queue_drag);
        swap(&mut queue.editing, queue_editing);
        swap(&mut stash.open, stash_open);
        swap(&mut stash.highlighted, stash_highlighted);
        swap(&mut plans.implement_menu, implement_menu);
        swap(&mut branch_picker.query, branch_query);
        swap(&mut branch_picker.highlight, branch_highlight);
        swap(&mut branch_picker.menu, branch_menu);
    }
}
