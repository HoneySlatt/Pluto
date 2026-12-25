//! The issue that is open to be read, in a tab of the thread's panel or beside the list of them
//! all: what opens it, what it asks of the server while it shows, and what it asks of the rest of
//! the application.

use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, EventFilter, Id, Key, Modifiers, Rect, Sense, Ui, scroll_area};
use pluto_core::forge::one_line;
use pluto_core::issues::cache::{Known, Request, Screen as InView};
use pluto_core::issues::list::Scope;
use pluto_core::issues::places::Place;
use pluto_core::issues::writes::Lost;
use pluto_core::issues::{Offers, Reference, Summary, is_linked};
use pluto_core::thread_handoff::OPERATE;
use serde_json::{Value, json};

use super::actions::Acts;
use super::compose::Form;
use super::linked::ThreadPicker;
use super::view::{self, Around, Ask, Kept, Linking, View};
use super::{Open, state_glyph};
use crate::app::{App, Page, PanelTab, Screen};
use crate::protocol::Action;
use crate::ui::forge::{Origin, Reader, Wish};

/// The stream that tells that a thread was linked to something, or is no longer
/// (`linkedThreads.ts`), open while an issue or their list is on screen.
const LINKS: &str = "issue-links";
/// What an arrow scrolls by, as in the browsers.
const ARROW: f32 = 40.0;
/// How many issues keep how they were being read and written on.
const VIEWS: usize = 16;

/// An issue that is open to be read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Opened {
    pub reference: Reference,
    /// Its page on the tracker.
    pub url: String,
}

impl Opened {
    /// As the panels are saved (T3's `issue` surface).
    pub(crate) fn to_json(&self) -> Value {
        let mut saved = self.reference.payload();
        saved["kind"] = json!("issue");
        saved["url"] = json!(self.url);
        saved
    }

    pub(crate) fn from_json(saved: &Value) -> Option<Self> {
        Some(Self {
            reference: Reference::of(saved)?,
            url: saved["url"].as_str().unwrap_or_default().to_owned(),
        })
    }
}

/// How the issue on screen is being read. Another one starts anew: where each was scrolled to is
/// egui's to remember.
#[derive(Default)]
pub(super) struct Reading {
    of: Option<(Reference, bool)>,
    origin: Option<Arc<Origin>>,
    /// The thread that it is linked to is being chosen.
    pub picker: Option<ThreadPicker>,
    /// The row that the keyboard opened it from, which gets it back.
    from: Option<Id>,
    /// The keyboard goes to it once it is drawn.
    arrives: bool,
    /// Its text, which the keys scroll while it has the keyboard, and its scroll area.
    text: Option<Id>,
    area: Option<Id>,
    height: f32,
    end: f32,
    /// Where a key asked it to be scrolled to, or that it goes back to the list.
    pub go_to: Option<f32>,
    pub leaves: bool,
    following: bool,
    lost: bool,
}

impl Reading {
    fn turn_to(&mut self, reference: &Reference, beside_list: bool) {
        let same = |(of, beside): &(Reference, bool)| of == reference && *beside == beside_list;
        if self.of.as_ref().is_some_and(same) {
            return;
        }
        *self = Self {
            of: Some((reference.clone(), beside_list)),
            from: self.from,
            arrives: self.arrives,
            following: self.following,
            lost: self.lost,
            ..Self::default()
        };
    }

    /// The keyboard goes to the page that opens, and to no row once it closes.
    pub(super) fn arrive(&mut self) {
        self.arrives = true;
        self.from = None;
    }

    /// Takes the keys that what is over the page answers, then those that scroll its text while
    /// that has the keyboard, before anything draws.
    pub(super) fn keys(&mut self, ui: &Ui) {
        if let Some(picker) = &mut self.picker {
            picker.choices.keys(ui);
            return;
        }
        let Some((text, area)) = self.text.zip(self.area) else {
            return;
        };
        if !ui.memory(|memory| memory.has_focus(text)) {
            return;
        }
        let beside_list = self.of.as_ref().is_some_and(|(_, beside)| *beside);
        // egui would go to the control above or below, and take the keyboard from the text.
        let own = EventFilter {
            vertical_arrows: true,
            escape: beside_list,
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(text, own));
        if beside_list {
            self.leaves = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        }
        let state = scroll_area::State::load(ui.ctx(), area);
        let from = state.map_or(0.0, |state| state.offset.y);
        // Some of what was read stays in view.
        let page = (self.height - 36.0).max(ARROW);
        let to = ui.input_mut(|input| {
            let mut pressed = |modifiers, key| input.consume_key(modifiers, key);
            let mut to = from;
            for (modifiers, key, by) in [
                (Modifiers::NONE, Key::ArrowDown, ARROW),
                (Modifiers::NONE, Key::ArrowUp, -ARROW),
                (Modifiers::NONE, Key::PageDown, page),
                (Modifiers::NONE, Key::PageUp, -page),
                (Modifiers::SHIFT, Key::Space, -page),
                (Modifiers::NONE, Key::Space, page),
                (Modifiers::NONE, Key::Home, f32::NEG_INFINITY),
                (Modifiers::NONE, Key::End, f32::INFINITY),
            ] {
                if pressed(modifiers, key) {
                    to += by;
                }
            }
            to
        });
        if to != from {
            self.go_to = Some(to.clamp(0.0, self.end));
        }
    }

    /// The page was drawn: `text` is what the keyboard scrolls, `area` what it scrolls in.
    pub(super) fn drawn(&mut self, ui: &Ui, text: Id, area: &scroll_area::ScrollAreaOutput<()>) {
        self.text = Some(text);
        self.area = Some(area.id);
        self.height = area.inner_rect.height();
        self.end = (area.content_size.y - self.height).max(0.0);
        if std::mem::take(&mut self.arrives) {
            ui.memory_mut(|memory| memory.request_focus(text));
        }
    }
}

impl App {
    /// The issue that shows, and whether it is beside the list of them all.
    pub(super) fn issue_in_view(&self) -> Option<(Opened, bool)> {
        if self.screen != Screen::Main || self.settings_page.is_some() {
            return None;
        }
        if self.page == Some(Page::Issues) {
            // The form of a new one takes its place.
            let shows = self.issues.panel && self.issues.form.is_none();
            let opened = self.issues.opened.clone().filter(|_| shows);
            return opened.map(|opened| (opened, true));
        }
        if !self.panel_on_screen() {
            return None;
        }
        match self.panel().active_tab()? {
            PanelTab::Issue(opened) => Some((opened.clone(), false)),
            _ => None,
        }
    }

    fn issue_offers(&self) -> Offers {
        Offers {
            issues: self.reads_issues(),
            threads: self.capability("issueLinkedThreads"),
            summaries: self.capability("gitLabIssueSummaries"),
        }
    }

    /// Asks the server for what shows of issues, and follows what it tells of them while it does.
    /// To be called once a frame, before they are drawn.
    pub(crate) fn watch_issues(&mut self, ctx: &egui::Context) {
        let main = self.screen == Screen::Main && self.settings_page.is_none();
        let list = main && self.page == Some(Page::Issues);
        let opened = self.issue_in_view();
        // The rows that the last frame drew: a thread may name more than show.
        let links = self.issues.linked.take_drawn();
        let now = Instant::now();
        let offers = self.issue_offers();
        self.pause_search(ctx, now);
        self.save_issue_words(ctx, now);
        if !list {
            self.issues.menu = None;
        }
        if opened.is_none() {
            self.issues.reading.picker = None;
        }
        let connected = self.connected();
        let tells = offers.issues && offers.threads && self.capability("linkedThreadRefreshes");
        let reading = &mut self.issues.reading;
        if reading.following && !(tells && (list || opened.is_some())) {
            reading.following = false;
            self.send(Action::StopStream(LINKS.into()));
        } else if tells && connected && (list || opened.is_some()) && !reading.following {
            reading.following = true;
            reading.lost = false;
            self.issues.cache.followed(now);
            self.send(Action::Stream {
                key: LINKS.into(),
                method: "pullRequests.subscribeLinkedThreadRefreshes",
                payload: json!({}),
            });
        } else if reading.following && connected && std::mem::take(&mut reading.lost) {
            // The stream opened again with the connection.
            self.issues.cache.followed(now);
        }
        if !connected {
            return;
        }
        self.let_new_issue_leave();
        if let Some((opened, _)) = &opened {
            self.read_after_issue_writes(&opened.reference);
        }
        if offers.issues {
            self.send_picks();
        }
        let new = self.new_issue_place();
        let picks = |form: &Form| form.picks();
        let picked_from = match &opened {
            Some((opened, _)) => {
                let mut views = self.issues.views.iter();
                let view = views.find(|(of, _)| *of == opened.reference);
                view.filter(|(_, view)| view.picker.is_some())
                    .map(|_| Scope::of(&opened.reference))
            }
            None if self.issues.form.as_ref().is_some_and(picks) => {
                new.as_ref().map(|new| new.scope.clone())
            }
            None => None,
        };
        let starts = |new: &&Place| new.tracker.as_ref().is_some_and(|one| one.templates);
        let screen = InView {
            list,
            issue: opened.as_ref().map(|(opened, _)| &opened.reference),
            links: &links,
            filters: matches!(self.issues.menu, Some(Open::Filters(_))),
            picked_from: picked_from.as_ref(),
            written_for: new.as_ref().filter(starts).map(|new| &new.scope),
            away: !self.focused,
            projects: &self.state.projects,
        };
        for request in self.issues.cache.look(screen, offers, now) {
            self.ask_of_issues(Some(request));
        }
        // The focus comes back with a frame of its own.
        if self.focused
            && let Some(left) = self.issues.cache.next(now)
        {
            ctx.request_repaint_after(left);
        }
    }

    pub(super) fn ask_of_issues(&mut self, request: Option<Request>) {
        if let Some(request) = request {
            self.send_request(request.key, request.method, request.payload);
        }
    }

    /// The answer to a request about issues, or a signal of their stream; whether it was one.
    pub(crate) fn issue_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        match (key, result) {
            (LINKS, Ok(signal)) => self.issues.cache.linked(signal),
            // Without it, what shows is read again when it is opened, and when the owner asks.
            (LINKS, Err(_)) => {}
            _ if self.issue_write_result(key, result) => {}
            _ => return self.issues.cache.answer(key, result, Instant::now()),
        }
        true
    }

    /// The connection is gone: what was read stays, and is said to be old. Nobody knows any more
    /// what became of the writes on their way.
    pub(crate) fn issues_lost(&mut self) {
        self.issues.reading.lost = true;
        self.issues.linked.lost();
        self.new_issue_lost();
        let lost = self.issues.writes.lost(Instant::now());
        self.issue_writes_lost(lost, true);
        self.issues.cache.lost();
    }

    /// Another server: nothing the last one said stays, but for what the list is narrowed to. The
    /// words that were not sent are kept for it.
    pub(crate) fn forget_issues(&mut self) {
        self.new_issue_lost();
        let lost = self.issues.writes.forget(Instant::now());
        self.issue_writes_lost(lost, false);
        self.issues.cache.forget();
        self.issues.linked.lost();
        self.issues.reading = Reading::default();
        self.issues.views.clear();
        self.issues.form = None;
        self.issues.filed = None;
        self.issues.menu = None;
        self.issues.opened = None;
        self.issues.panel = false;
    }

    fn issue_writes_lost(&mut self, lost: Lost, stays: bool) {
        for settled in &lost.settled {
            self.issue_write_settled(settled, stays);
        }
        if let Some(filed) = lost.filed {
            self.issue_filed(filed, stays);
        }
    }

    /// `#12`, as its tracker writes it.
    pub(crate) fn issue_label(&self, opened: &Opened) -> String {
        let reference = &opened.reference;
        if let Some(summary) = self.issue_summary(reference) {
            return summary.display_key.clone();
        }
        let key = one_line(&reference.key);
        match reference.tracker.as_str() {
            "github" | "gitlab" | "forgejo" => format!("#{key}"),
            _ => key,
        }
    }

    /// What was last read of an issue, wherever it was: the row of a thread learns what its page
    /// does, and is read again when that is not.
    pub(super) fn issue_summary(&self, reference: &Reference) -> Option<&Summary> {
        let cache = &self.issues.cache;
        let linked = cache.linked_summary(reference).map(|summary| &**summary);
        linked.or_else(|| cache.known(reference).and_then(Known::summary))
    }

    /// The label of an issue's tab, its glyph, and how it stands when that was read.
    pub(crate) fn issue_tab(
        &self,
        opened: &Opened,
    ) -> (String, &'static str, egui::Color32, Option<String>) {
        let state = self.issue_summary(&opened.reference).map(|one| &one.state);
        let (icon, tint) = state
            .map_or(("circle-dot", crate::theme::muted_foreground()), |state| {
                state_glyph(state.standing())
            });
        let said = state.map(|state| state.name.clone());
        (self.issue_label(opened), icon, tint, said)
    }

    /// Opens an issue of the list beside it. The keyboard goes with it when it opened it.
    pub(super) fn open_issue_beside(&mut self, ui: &Ui, issue: &Arc<Summary>, row: Id) {
        let reference = issue.reference.clone();
        let url = issue.url().to_owned();
        self.issues
            .cache
            .open(&reference, Some(issue.clone()), Instant::now());
        self.issues.opened = Some(Opened { reference, url });
        self.issues.panel = true;
        // The words of a new one are kept.
        self.issues.form = None;
        let by_key = !ui.input(|input| input.pointer.any_click());
        self.issues.reading.arrives = by_key;
        self.issues.reading.from = by_key.then_some(row);
        ui.ctx().request_repaint();
    }

    /// Opens an issue in a tab of the open thread's panel.
    pub(super) fn show_issue(&mut self, opened: Opened) {
        let listed = self.issues.cache.linked_summary(&opened.reference).cloned();
        self.issues
            .cache
            .open(&opened.reference, listed, Instant::now());
        self.page = None;
        let Some(panel) = self.panel_mut() else {
            return;
        };
        let reference = opened.reference.clone();
        panel.show(
            PanelTab::Issue(opened),
            |tab| matches!(tab, PanelTab::Issue(other) if other.reference.same_place(&reference)),
        );
        panel.open = true;
    }

    pub(crate) fn issue_surface(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        opened: &Opened,
        beside_list: bool,
    ) {
        // In a narrow window the chat, or the list, is under it: no click goes through.
        ui.interact(body, ui.id().with("issue"), Sense::click());
        let reference = &opened.reference;
        self.issues.reading.turn_to(reference, beside_list);
        self.issues.reading.keys(ui);
        let leaves = std::mem::take(&mut self.issues.reading.leaves);
        let connected = self.connected();
        let mut left = body.left() + 12.0;
        if beside_list {
            left = left.max(self.titlebar_left(ui.ctx().content_rect()));
        }
        let label = self.issue_label(opened);
        let page = self.words_of_issue(reference);
        let offers = self.issue_offers();
        // Before the server said what it can do, its issues are offered.
        let offered = !connected || offers.issues;
        let thread = match beside_list {
            true => None,
            false => self.selected.as_deref().and_then(|id| {
                let listed = self.state.threads.get(id)?;
                Some((id.to_owned(), is_linked(&listed.issues, reference)))
            }),
        };
        let naming = self.threads_naming(reference);
        let known = self.issues.cache.known(reference);
        let summary = known.and_then(Known::summary);
        let address = match summary.map(Summary::url) {
            Some(url) if !url.is_empty() => url,
            _ => &opened.url,
        };
        // An issue whose host the server did not say cannot be named in a thread.
        let linkable = reference.host.is_some() && !address.is_empty() && summary.is_some();
        let linking = Linking {
            offered: offered && self.access.may(OPERATE),
            enabled: connected && linkable,
            waits: self.issues.linked.busy(reference),
            here: thread.as_ref().map(|(_, linked)| *linked),
        };
        let reading = &mut self.issues.reading;
        let same = |origin: &&Arc<Origin>| origin.address == address;
        let origin = match reading.origin.as_ref().filter(same) {
            Some(origin) => origin.clone(),
            None => Arc::new(Origin::new(&reference.tracker, address)),
        };
        reading.origin = Some(origin.clone());
        let writes = &self.issues.writes;
        let told = writes.told(reference);
        let acts = Acts {
            allowed: self.prs.may_write(),
            waits: writes.waits(reference),
            busy: writes.busy(reference),
            told,
            doubt: told.is_some() && writes.unread(reference).is_some_and(|unread| unread.doubt),
        };
        let views = &mut self.issues.views;
        let mut own = match views.iter().position(|(of, _)| of == reference) {
            Some(place) => views.remove(place),
            None => (reference.clone(), View::default()),
        };
        // The one seen the longest ago is the last. What was picked on one is not sent yet: it stays.
        let mut kept = 0;
        views.retain(|(_, view)| {
            kept += 1;
            kept < VIEWS || !view.picks.is_empty()
        });
        let mut words = self.issues.drafts.take(&page);
        let place = (&reference.project, &reference.tracker, &reference.host);
        let around = Around {
            id: Id::new((
                "issue",
                beside_list,
                place,
                reference.scope.to_lowercase(),
                reference.key.to_lowercase(),
            )),
            reference,
            label: &label,
            connected,
            offered,
            tells_threads: offers.threads && reference.host.is_some(),
            threads: naming.as_deref().map(Vec::as_slice),
            beside_list,
            left,
            linking,
            acts,
            candidates: self.issues.cache.candidates_of(&Scope::of(reference)),
        };
        let mut reader = Reader {
            highlighter: &mut self.highlighter,
            origin: &origin,
            now: self.now,
            reacts: None,
            wishes: Vec::new(),
        };
        let kept = Kept {
            reading,
            view: &mut own.1,
            words: &mut words,
        };
        let mut asks = view::show(ui, body, known, &around, &mut reader, kept);
        asks.extend(leaves.then_some(Ask::Close));
        let wishes = reader.wishes;
        self.issues.views.insert(0, own);
        self.keep_issue_words(&page, words);
        self.hear_of_issues(wishes);
        let thread = thread.map(|(id, _)| id);
        for ask in asks {
            self.answer_issue(ui, opened, thread.as_deref(), ask);
        }
        self.issue_thread_picker(ui, reference);
    }

    /// Does what was asked of a page beside what it is about.
    pub(super) fn hear_of_issues(&mut self, wishes: Vec<Wish>) {
        for wish in wishes {
            match wish {
                Wish::Open(address) => self.browse(&address),
                Wish::Show(source, image) => {
                    self.markdown_media(Vec::new(), Some((source, image)), None);
                }
                Wish::ImageMenu(source, at) => {
                    self.markdown_media(Vec::new(), None, Some((source, at)));
                }
                // The page has made writes of them.
                Wish::React(_) | Wish::Feelings(_) => {}
            }
        }
    }

    fn refresh_issue(&mut self, reference: &Reference) {
        if self.connected() {
            let request = self.issues.cache.refresh_issue(reference, Instant::now());
            self.ask_of_issues(request);
        }
    }

    fn answer_issue(&mut self, ui: &Ui, opened: &Opened, thread: Option<&str>, ask: Ask) {
        let reference = &opened.reference;
        match ask {
            Ask::Refresh => self.refresh_issue(reference),
            Ask::Write(write) => self.write_to_issue(reference, write),
            Ask::Dismiss => {
                self.issues.writes.dismiss(reference);
                ui.ctx().request_repaint();
            }
            Ask::MoreComments => {
                if self.connected() {
                    let request = self.issues.cache.load_comments(reference, Instant::now());
                    self.ask_of_issues(request);
                }
            }
            Ask::Look => {
                // The list shows what the issue has, which may be old.
                self.refresh_issue(reference);
                let scope = Scope::of(reference);
                self.issues.cache.refresh_candidates(&scope);
                ui.ctx().request_repaint();
            }
            Ask::Close => {
                self.issues.panel = false;
                self.issues.returns = self.issues.reading.from.take();
                ui.ctx().request_repaint();
            }
            Ask::Link => {
                if let Some(thread) = thread {
                    self.link_issue(thread, reference);
                }
            }
            Ask::Unlink => {
                if let Some(thread) = thread {
                    self.unlink_issue(thread, reference);
                }
            }
            Ask::Pick(anchor, button) => {
                self.issues.reading.picker = match self.issues.reading.picker.take() {
                    Some(_) => None,
                    None => Some(ThreadPicker::under(anchor, button)),
                };
            }
            Ask::OpenThread(thread) => self.select_thread(Some(thread)),
        }
    }
}
