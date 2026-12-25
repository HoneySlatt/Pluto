//! One pull request (`PullRequestDetailPanel.tsx`): what it is, then its summary, its timeline,
//! what it changes (`code`) or what is kept with it (`artifacts`). What the reader does to it is
//! drawn in `actions` and `words`. Nothing here asks the server: what is wanted is handed back as
//! `Ask`s.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use eframe::egui::{
    self, CornerRadius, Id, Pos2, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2,
};
use pluto_core::forge::Terms;
use pluto_core::pull_requests::activity::{Activity, Filter};
use pluto_core::pull_requests::artifacts::Artifact;
use pluto_core::pull_requests::cache::Known;
use pluto_core::pull_requests::rights::Ruling;
use pluto_core::pull_requests::viewed::Press;
use pluto_core::pull_requests::writes::Write;
use pluto_core::pull_requests::{Detail, Failure, Handoff};
use serde_json::Value;

use super::actions::Acts;
use super::artifacts::Kept;
use super::code::{Code, Need, Reading, TOOLS, Toggle};
use super::glyphs::{checks_glyph, decision_glyph, state_glyph};
use super::remarks::Remarks;
use crate::highlight::Highlighter;
use crate::theme::{self, Weight, font};
use crate::ui::context_menu::Item;
use crate::ui::diff_panel::FILE_HEADER;
use crate::ui::forge::{
    AMBER, Blank, Chosen, Confirm, Feelings, Felt, Folds, Line, Listing, Menu, Notice, Origin,
    Picker, Reader, SMALL, Wish, Words, badge, badge_width, bars, held, link, paint_icon,
};
use crate::ui::in_view;
use crate::ui::settings_parts::{show_focus, told};
use crate::ui::usage::segmented;
use crate::ui::widgets;

const PAD: f32 = 16.0;
const CRUMBS: f32 = 36.0;
const BAR: f32 = 44.0;
/// Wider than this, a line of text is hard to follow.
const COLUMN: f32 = 896.0;
/// Narrower than this, what stands at the right of a line goes below it.
const NARROW: f32 = 480.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Summary,
    Timeline,
    Code,
    Artifacts,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Self::Summary => "Summary",
            Self::Timeline => "Timeline",
            Self::Code => "Code",
            Self::Artifacts => "Artifacts",
        }
    }
}

/// What a menu is open for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Open {
    Actions,
    Threads,
    Filter,
    Commits,
    Diff,
    Stack,
}

/// What a picker is open for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    Reviewers,
    Labels,
}

impl Pick {
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Reviewers => "reviewers",
            Self::Labels => "labels",
        }
    }
}

/// How one pull request is being read: kept while the application runs.
pub(crate) struct View {
    pub(super) tab: Tab,
    pub(super) folds: Folds,
    pub(super) comments: Listing,
    pub(super) filter: Filter,
    /// The places of the comments that pass, and what they were worked out for.
    passing: Option<(Arc<Activity>, Filter, Arc<[usize]>)>,
    pub(super) timeline_oldest_first: bool,
    /// The checks were asked for: the page goes to them.
    pub(super) to_checks: bool,
    origin: Arc<Origin>,
    menu: Option<(Open, Menu)>,
    /// What was pressed once, of what takes two presses.
    pub(super) confirm: Confirm,
    pub(super) picker: Option<(Pick, Picker)>,
    /// What was picked while something else was on its way: sent after it, one of each at most.
    pub(super) picks: Vec<(Pick, Write)>,
    feelings: Option<Feelings>,
    /// What the review being written says.
    pub(super) ruling: Ruling,
    /// The field or the button that gets the keyboard once it is drawn.
    pub(super) focus: Option<String>,
    /// The commit that was read, which a merge and a review are for: a later one waits until the
    /// reader asks for it.
    pub(super) seen: Option<String>,
    /// Since when the reader waits for the later commits.
    pub(super) loading: Option<Instant>,
    /// How far the page is scrolled, how far it can be, and how much of it shows.
    offset: f32,
    end: f32,
    height: f32,
    /// Where it is to go; to its very end, which is known once what is there was drawn.
    go_to: Option<f32>,
    to_end: bool,
    /// How much further it is to be scrolled, once this frame is drawn.
    further: Option<f32>,
    pub(super) code: Reading,
    pub(super) remarks: Remarks,
    pub(super) kept: Kept,
}

/// How a key moves the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Scroll {
    By(f32),
    /// By what shows of it, up or down.
    Page(f32),
    Start,
    End,
}

impl Default for View {
    fn default() -> Self {
        Self {
            tab: Tab::Summary,
            folds: Folds::default(),
            comments: Listing::default(),
            filter: Filter {
                bots: false,
                resolved: false,
            },
            passing: None,
            timeline_oldest_first: false,
            to_checks: false,
            origin: Arc::new(Origin::new("", "")),
            menu: None,
            confirm: Confirm::default(),
            picker: None,
            picks: Vec::new(),
            feelings: None,
            ruling: Ruling::Comment,
            focus: None,
            seen: None,
            loading: None,
            offset: 0.0,
            end: 0.0,
            height: 0.0,
            go_to: None,
            to_end: false,
            further: None,
            code: Reading::default(),
            remarks: Remarks::default(),
            kept: Kept::default(),
        }
    }
}

impl View {
    /// The places of the comments of `activity` that the filter lets through, worked out once for
    /// each change of either.
    pub(super) fn passing(&mut self, activity: &Arc<Activity>) -> Arc<[usize]> {
        if let Some((of, by, places)) = &self.passing
            && Arc::ptr_eq(of, activity)
            && *by == self.filter
        {
            return places.clone();
        }
        let places: Arc<[usize]> = activity.filtered(self.filter).into();
        self.passing = Some((activity.clone(), self.filter, places.clone()));
        places
    }

    pub(super) fn scroll(&mut self, scroll: Scroll) {
        let from = self.go_to.unwrap_or(self.offset);
        // Some of what was read stays in view, as in the chat.
        let bars = match self.tab {
            // The header of the file that is read stays too.
            Tab::Code => BAR + TOOLS + FILE_HEADER,
            _ => BAR,
        };
        let page = (self.height - bars - 36.0).max(40.0);
        let to = match scroll {
            Scroll::By(points) => from + points,
            Scroll::Page(pages) => from + pages * page,
            Scroll::Start => 0.0,
            Scroll::End => self.end,
        };
        self.go_to = Some(to.clamp(0.0, self.end));
        self.to_end = scroll == Scroll::End;
    }

    /// Goes to where what is below the bar starts, as another part of the page does.
    pub(super) fn go_to_top(&mut self) {
        self.go_to = Some(0.0);
    }

    /// Moves what this frame shows by so much, up when it is less than nothing.
    pub(super) fn move_by(&mut self, points: f32) {
        self.further = Some(points);
    }
}

/// What an agent is asked: it goes in the composer, where the reader sends it or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ForAgent {
    About(Handoff),
    /// To fix what was found in it.
    Fix,
    /// Something about some lines, and the record of those.
    Lines {
        words: String,
        lines: Value,
    },
}

/// What the reader asks of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Ask {
    Refresh,
    /// The commits pushed since the page was opened.
    LoadCommits,
    Write(Write),
    /// What is asked in a dialog first: a merge of that commit, now or by itself, the updates that
    /// rewrite the branch or those of its stack, and the end of the branch.
    Merge {
        sha: String,
        auto: bool,
    },
    Rebase,
    Restack,
    DeleteBranch,
    /// Whoever read what came of the last write is done with it.
    Dismiss,
    /// The people the forge finds for these words, or its labels.
    Look(Pick, String),
    /// The stack that it is in.
    Stack,
    /// Another one of its stack, by its number.
    Layer(u64),
    /// The lines changed, by kind.
    Breakdown,
    /// The settings of the forges' tools.
    Settings,
    Fill(ForAgent),
    /// What it changes, and how that is shown.
    Changes(Need),
    Show(Toggle),
    /// Files that the reader has read, or has not.
    Viewed(Vec<Press>),
    /// What is kept with it, once more; the source of one that is a page of HTML.
    Artifacts,
    Source(Artifact),
    OpenThread(String),
    /// Closes the panel it is in.
    Close,
}

/// Where the page is drawn, and what is known around it.
#[derive(Clone, Copy)]
pub(super) struct Around<'a> {
    pub id: Id,
    /// Its address and its place, which are known before anything of it is read.
    pub address: &'a str,
    pub repository: &'a str,
    pub number: u64,
    pub connected: bool,
    /// The server reads pull requests, as far as is known.
    pub offered: bool,
    pub now: DateTime<Utc>,
    pub clock: Instant,
    /// It is beside the list of them all: it closes, and tells the threads that name it.
    pub beside_list: bool,
    /// Where its first line starts: over the list, the button of the sidebar comes before it.
    pub left: f32,
    pub acts: Acts<'a>,
    pub code: Code<'a>,
}

/// The kind of forge an address is of, as far as it tells.
fn provider_at(address: &str) -> &'static str {
    match address {
        _ if address.contains("/merge_requests/") => "gitlab",
        _ if address.starts_with("https://github.com/") => "github",
        _ if address.contains("/pulls/") => "forgejo",
        _ => "unknown",
    }
}

pub(super) fn plural(count: u64, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

/// A page being drawn.
pub(super) struct Sheet<'a> {
    pub known: Option<&'a Known>,
    pub around: Around<'a>,
    pub view: &'a mut View,
    /// What was typed here and not sent.
    pub words: &'a mut Words,
    pub reader: Reader<'a>,
    pub asks: Vec<Ask>,
    /// How many rows each wrapped line of a diff took (`Pen`).
    pub heights: &'a mut HashMap<u64, usize>,
    /// Where what scrolls starts below the bar, once the bar is at the top.
    pub pinned: f32,
}

/// What lays out code: its colours, and the lines that were wrapped.
pub(super) struct Ink<'a> {
    pub highlighter: &'a mut Highlighter,
    pub heights: &'a mut HashMap<u64, usize>,
}

/// Draws a pull request in `body`; what was asked of it.
pub(super) fn show(
    ui: &mut Ui,
    body: Rect,
    known: Option<&Known>,
    around: Around<'_>,
    view: &mut View,
    words: &mut Words,
    ink: Ink<'_>,
) -> (Vec<Ask>, Vec<Wish>) {
    let detail = known.and_then(|known| known.detail.value());
    let (provider, address) = match detail {
        Some(detail) => (detail.provider.as_str(), detail.url.as_str()),
        None => (provider_at(around.address), around.address),
    };
    if view.origin.provider != provider || view.origin.address != address {
        view.origin = Arc::new(Origin::new(provider, address));
    }
    let origin = view.origin.clone();
    let reader = Reader {
        highlighter: ink.highlighter,
        origin: &origin,
        now: around.now,
        reacts: detail
            .filter(|detail| around.acts.allowed && detail.rights.reactions)
            .map(|_| around.connected && !around.acts.waits),
        wishes: Vec::new(),
    };
    let mut sheet = Sheet {
        known,
        around,
        view,
        words,
        reader,
        asks: Vec::new(),
        heights: ink.heights,
        pinned: 0.0,
    };
    sheet.draw(ui, body);
    (sheet.asks, sheet.reader.wishes)
}

impl Sheet<'_> {
    pub(super) fn terms(&self) -> Terms {
        Terms::of(&self.reader.origin.provider)
    }

    /// Its own page, by the address the forge gave or the one it was opened with.
    fn address(&self) -> String {
        self.reader.origin.address.clone()
    }

    fn draw(&mut self, ui: &mut Ui, body: Rect) {
        let detail = self.known.and_then(|known| known.detail.value()).cloned();
        if let Some((_, menu)) = &mut self.view.menu {
            menu.keys(ui);
        }
        self.keep_commit(detail.as_deref());
        let crumbs = Rect::from_min_size(body.min, Vec2::new(body.width(), CRUMBS));
        self.crumbs(ui, crumbs, detail.as_deref());
        let border = Stroke::new(1.0, theme::alpha(theme::border(), 0.6));
        ui.painter()
            .hline(body.x_range(), crumbs.bottom() - 0.5, border);
        let page = Rect::from_min_max(crumbs.left_bottom(), body.max);
        match detail {
            Some(detail) => {
                self.page(ui, page, &detail);
                self.feelings(ui);
                self.picker(ui, &detail);
                self.menus(ui, Some(&detail));
                self.send_picks();
            }
            None => {
                self.nothing_read(ui, page);
                self.menus(ui, None);
            }
        }
    }

    /// The reactions to choose from, over the page.
    fn feelings(&mut self, ui: &mut Ui) {
        let mut wishes = std::mem::take(&mut self.reader.wishes);
        for wish in wishes.extract_if(.., |wish| {
            matches!(wish, Wish::Feelings(_) | Wish::React { .. })
        }) {
            match wish {
                Wish::React {
                    subject,
                    feeling,
                    given,
                } => self.asks.push(Ask::Write(Write::React {
                    subject,
                    feeling,
                    given,
                })),
                Wish::Feelings(feelings) => self.view.feelings = Some(feelings),
                _ => {}
            }
        }
        self.reader.wishes = wishes;
        let Some(mut feelings) = self.view.feelings.take() else {
            return;
        };
        match feelings.show(ui) {
            Felt::Nothing => self.view.feelings = Some(feelings),
            Felt::Closed => {}
            Felt::Chosen(feeling) => self.asks.push(Ask::Write(Write::React {
                subject: feelings.subject,
                feeling,
                given: true,
            })),
        }
    }

    /// Whose it is and its number, and its title once that is scrolled away.
    fn crumbs(&mut self, ui: &mut Ui, rect: Rect, detail: Option<&Detail>) {
        let id = self.around.id.with("crumbs");
        let mut line = Line::new(rect.shrink2(Vec2::new(12.0, 0.0)));
        line.x = self.around.left;
        let muted = theme::muted_foreground();
        if self.around.beside_list {
            let name = format!("Collapse {} panel", self.terms().singular);
            if let Some(place) = line.take_right(28.0, 28.0, 4.0) {
                let button = widgets::icon_button(
                    ui,
                    place,
                    id.with("close"),
                    "panel-right",
                    14.0,
                    muted,
                    &name,
                );
                show_focus(ui, &button, place, 6);
                if button.clicked() {
                    self.asks.push(Ask::Close);
                }
            }
        }
        if let Some(place) = line.take_right(28.0, 28.0, 4.0) {
            let name = format!("{} actions", self.terms().title());
            let more = id.with("more");
            let button = widgets::icon_button(ui, place, more, "ellipsis", 14.0, muted, &name);
            show_focus(ui, &button, place, 6);
            if button.clicked() && !held(ui) {
                self.open_menu(Open::Actions, place);
            }
        }
        if let Some(detail) = detail {
            self.primary(ui, &mut line, detail);
            self.stack_chip(ui, &mut line, detail);
        }
        let threads = self.known.and_then(|known| known.threads.value());
        let count = threads.map_or(0, |threads| threads.len());
        if self.around.beside_list && count > 0 {
            let small = font(12.0, Weight::Medium);
            let width = 26.0 + widgets::text_width(ui, &count.to_string(), small.clone());
            if let Some(place) = line.take_right(width.ceil() + 6.0, 24.0, 4.0) {
                let response = ui.interact(place, id.with("threads"), Sense::click());
                let name = format!("Linked from {}", plural(count as u64, "thread"));
                widgets::name_button(&response, &name);
                show_focus(ui, &response, place, 6);
                if response.hovered() {
                    let round = CornerRadius::same(6);
                    ui.painter().rect_filled(place, round, theme::accent());
                }
                let mut inner = Line::new(place.shrink2(Vec2::new(6.0, 0.0)));
                inner.icon(ui, "messages-square", 14.0, muted, 6.0);
                inner.text(ui, &count.to_string(), small, muted, 0.0);
                if response.on_hover_text(name).clicked() {
                    self.open_menu(Open::Threads, place);
                }
            }
        }
        if detail.is_some_and(|detail| detail.private) {
            let width = badge_width(ui, "Private") + 14.0;
            if let Some(place) = line.take_right(width, 18.0, 6.0) {
                badge(ui, place, "", muted);
                let mut inner = Line::new(place.shrink2(Vec2::new(5.0, 0.0)));
                inner.icon(ui, "lock", 10.0, muted, 4.0);
                inner.text(ui, "Private", font(10.0, Weight::Medium), muted, 0.0);
            }
        }
        // The number keeps its room: the repository, or the title, takes what is left.
        let tone = detail.map_or(muted, |detail| state_glyph(&detail.standing()).1);
        let number = format!("#{}", self.around.number);
        let medium = font(12.0, Weight::Medium);
        let own = widgets::text_width(ui, &number, medium.clone()).ceil() + 14.0;
        let condensed = detail.filter(|_| self.view.offset > 40.0);
        let room = line.right;
        if condensed.is_none() {
            line.right = (room - own - 6.0).max(line.x);
            let repository = detail.map_or(self.around.repository, |detail| &detail.repository);
            let home = detail.and_then(Detail::repository_url);
            let place = line.text(ui, repository, medium.clone(), muted, 6.0);
            if let (Some(place), Some(home)) = (place, home) {
                let response = ui.interact(place, id.with("repository"), Sense::click());
                if link(
                    ui,
                    response,
                    &format!("Open {repository} repository"),
                    &home,
                ) {
                    self.reader.wish(&home);
                }
            }
            line.right = room;
        }
        if let Some(place) = line.take(own, 20.0, 6.0) {
            let response = ui.interact(place, id.with("number"), Sense::click());
            let mut inner = Line::new(place);
            inner.text(ui, &number, medium, tone, 4.0);
            inner.icon(ui, "external-link", 10.0, theme::alpha(tone, 0.8), 0.0);
            let terms = self.terms();
            let name = format!("Open {} {number} on {}", terms.singular, terms.forge_name());
            let address = self.address();
            if link(ui, response, &name, &address) {
                self.reader.wish(&address);
            }
        }
        if let Some(detail) = condensed {
            let title = font(12.0, Weight::Medium);
            line.text(ui, &detail.title, title, theme::foreground(), 0.0);
        }
    }

    pub(super) fn shows_menu(&self, open: Open) -> bool {
        self.view.menu.as_ref().is_some_and(|(of, _)| *of == open)
    }

    pub(super) fn open_menu(&mut self, open: Open, anchor: Rect) {
        let at = Pos2::new(anchor.right(), anchor.bottom() + 4.0);
        self.view.confirm.release();
        self.view.menu = match self.view.menu.take() {
            Some((of, _)) if of == open => None,
            _ => Some((open, Menu::under(at))),
        };
    }

    pub(super) fn open_filter(&mut self, anchor: Rect) {
        self.open_menu(Open::Filter, anchor);
    }

    fn menus(&mut self, ui: &mut Ui, detail: Option<&Detail>) {
        let Some((of, mut menu)) = self.view.menu.take() else {
            return;
        };
        let forge = self.terms().forge_name();
        let mut items: Vec<Item> = match of {
            Open::Actions => {
                let refreshing = self.known.is_some_and(Known::refreshing);
                let mut refresh = Item::new("refresh", "Refresh").icon("refresh-cw");
                refresh.disabled = refreshing || !self.around.connected;
                let mut items = vec![refresh];
                if detail.is_some() {
                    let ask = Item::new("ask", "Ask a question").icon("message-circle");
                    items.push(ask.separated());
                    items.push(Item::new("explain", "Explain").icon("sparkles"));
                    let label = match self.around.beside_list {
                        true => "Fix findings in a thread",
                        false => "Fix findings in this thread",
                    };
                    let mut fix = Item::new("fix", label).icon("hammer");
                    // They are read with the page, a moment after it.
                    fix.disabled = self
                        .known
                        .is_none_or(|known| known.activity.value().is_none());
                    items.push(fix);
                }
                let open = Item::new("open", format!("Open on {forge}")).icon("external-link");
                items.push(open.separated());
                items.push(Item::new("link", "Copy link").icon("link"));
                items.push(Item::new("number", "Copy number").icon("hash"));
                if let Some(detail) = detail {
                    self.life(ui, detail, &mut items);
                }
                items
            }
            Open::Threads => {
                let threads = self.known.and_then(|known| known.threads.value());
                let threads = threads.into_iter().flat_map(|threads| threads.iter());
                let items = threads.map(|thread| {
                    let title = match thread.title.is_empty() {
                        true => "Untitled thread",
                        false => &thread.title,
                    };
                    Item::new(thread.id.clone(), title).icon("messages-square")
                });
                items.collect()
            }
            Open::Filter => {
                let item = |id: &str, label: &str, on: bool| Item {
                    checked: Some(on),
                    ..Item::new(id, label)
                };
                let filter = self.view.filter;
                vec![
                    item("bots", "Bot comments", filter.bots),
                    item("resolved", "Resolved or dismissed", filter.resolved),
                ]
            }
            Open::Commits => self.commit_items(),
            Open::Diff => self.diff_items(),
            Open::Stack => detail.map_or(Vec::new(), |detail| self.stack_items(detail)),
        };
        if of == Open::Stack && items.is_empty() {
            return;
        }
        let picked = match menu.show(ui, &mut items) {
            Chosen::Nothing => {
                self.view.menu = Some((of, menu));
                return;
            }
            Chosen::Closed => {
                self.view.confirm.release();
                return;
            }
            Chosen::Item(picked) => picked,
        };
        match of {
            Open::Threads => {
                self.asks.push(Ask::OpenThread(picked));
                return;
            }
            Open::Commits => {
                if self.pick_commit(&picked) {
                    self.view.menu = Some((of, menu));
                }
                return;
            }
            Open::Diff => {
                self.pick_way(&picked);
                return;
            }
            Open::Stack => {
                if let Some(detail) = detail {
                    self.pick_in_stack(detail, &picked);
                }
                return;
            }
            Open::Actions | Open::Filter => {}
        }
        match picked.as_str() {
            "refresh" => self.asks.push(Ask::Refresh),
            "ask" => self.asks.push(Ask::Fill(ForAgent::About(Handoff::Ask))),
            "explain" => self.asks.push(Ask::Fill(ForAgent::About(Handoff::Explain))),
            "fix" => self.asks.push(Ask::Fill(ForAgent::Fix)),
            "open" => {
                let address = self.address();
                self.reader.wish(&address);
            }
            "link" => ui.ctx().copy_text(self.address()),
            "number" => ui.ctx().copy_text(format!("#{}", self.around.number)),
            "bots" => self.view.filter.bots = !self.view.filter.bots,
            "resolved" => self.view.filter.resolved = !self.view.filter.resolved,
            _ => {
                // The first press of what takes two leaves the menu open.
                if let Some(detail) = detail
                    && self.live(ui, detail, &picked)
                {
                    self.view.menu = Some((of, menu));
                }
            }
        }
    }

    /// The page before anything of it was read: it waits, or says why there is nothing.
    fn nothing_read(&mut self, ui: &mut Ui, rect: Rect) {
        let terms = self.terms();
        let failure = match self.around.offered {
            true => self.known.and_then(|known| known.detail.failure()).cloned(),
            false => Some(Failure::OldServer),
        };
        let open = format!("Open on {}", terms.forge_name());
        let Some(failure) = failure else {
            if !self.around.connected {
                let text = format!("This {} is read once the server is back.", terms.singular);
                let blank = Blank {
                    icon: "wifi-off",
                    title: "Not connected",
                    text: &text,
                    buttons: &[&open],
                };
                if blank.show(ui, rect).is_some() {
                    let address = self.address();
                    self.reader.wish(&address);
                }
                return;
            }
            let mut inner = ui.new_child(UiBuilder::new().max_rect(rect.shrink(PAD)));
            let width = (rect.width() - 2.0 * PAD).min(COLUMN);
            let lines = [(0.7, 20.0), (0.4, 14.0), (0.55, 14.0)];
            bars(&mut inner, width, &lines);
            inner.add_space(28.0);
            let lines = [(1.0, 14.0), (0.92, 14.0), (0.97, 14.0), (0.6, 14.0)];
            bars(&mut inner, width, &lines);
            // What a screen reader says of the bars.
            let named = ui.interact(rect, self.around.id.with("loading"), Sense::hover());
            let words = format!("Loading {}…", terms.singular);
            let label = egui::WidgetType::Label;
            named.widget_info(|| egui::WidgetInfo::labeled(label, true, &words));
            return;
        };
        let term = terms.singular;
        let not_found = format!("{} #{} not found", terms.title(), self.around.number);
        let (title, text, buttons): (&str, String, Vec<&str>) = match &failure {
            Failure::NotFound => (
                &not_found,
                format!("It may be an issue rather than a {term}, or this account can't see it."),
                vec!["Retry", &open],
            ),
            Failure::NotSetUp(said) => (
                "Could not load pull requests",
                said.clone(),
                vec!["Retry", &open, "Open settings"],
            ),
            Failure::Unsupported => (
                "Not read here yet",
                "Pull requests cannot be read for this project's host yet.".to_owned(),
                vec![&open],
            ),
            Failure::NoProject(said) => (
                "Could not load pull requests",
                said.clone(),
                vec!["Retry", &open],
            ),
            Failure::OldServer => (
                "This server is older",
                format!("It cannot read a {term}. Update it to read this one here."),
                vec![&open],
            ),
            Failure::Other(said) => (
                "Could not load pull requests",
                said.clone(),
                vec!["Retry", &open],
            ),
        };
        let blank = Blank {
            icon: "git-pull-request",
            title,
            text: &text,
            buttons: &buttons,
        };
        match blank.show(ui, rect).map(|index| buttons[index]) {
            Some("Retry") => self.asks.push(Ask::Refresh),
            Some("Open settings") => self.asks.push(Ask::Settings),
            Some(_) => {
                let address = self.address();
                self.reader.wish(&address);
            }
            None => {}
        }
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect, detail: &Detail) {
        let id = self.around.id;
        if !self.tabs(detail).contains(&self.view.tab) {
            self.view.tab = Tab::Summary;
        }
        let tools = match self.view.tab {
            Tab::Code => TOOLS,
            Tab::Summary | Tab::Timeline | Tab::Artifacts => 0.0,
        };
        self.pinned = rect.top() + BAR + tools;
        let width = (rect.width() - 2.0 * PAD).min(COLUMN);
        let left = rect.left() + ((rect.width() - width) / 2.0).round();
        let mut outer = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
        let mut area = ScrollArea::vertical()
            .id_salt("pull-request")
            .auto_shrink([false, false]);
        if let Some(offset) = self.view.go_to.take() {
            area = area.vertical_scroll_offset(offset);
        }
        let mut bar_at = 0.0;
        let shown = area.show(&mut outer, |ui| {
            let top = ui.cursor().top();
            let column = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, f32::INFINITY));
            let mut inner = ui.new_child(UiBuilder::new().max_rect(column));
            in_view::follow(&mut inner, |ui| self.head(ui, detail, width));
            // The bar stays in view: what is under it is cut, so that it takes no click.
            let natural = inner.cursor().top();
            bar_at = natural - top;
            let view = ui.clip_rect();
            let bar = Rect::from_min_size(
                Pos2::new(left, natural.max(view.top())),
                Vec2::new(width, BAR),
            );
            self.bar(&mut inner, bar, detail);
            if tools > 0.0 {
                let wide = Rect::from_min_size(
                    Pos2::new(rect.left(), bar.bottom()),
                    Vec2::new(rect.width(), tools),
                );
                self.code_tools(&mut inner, wide);
            }
            inner.add_space(BAR + tools);
            let below = Rect::from_min_max(Pos2::new(view.left(), bar.bottom() + tools), view.max);
            inner.shrink_clip_rect(below);
            // Picked in the bar, another part shows from this frame on, without the tools that it
            // may have.
            match self.view.tab {
                Tab::Summary => {
                    in_view::follow(&mut inner, |ui| self.summary(ui, detail, width));
                }
                Tab::Timeline => {
                    in_view::follow(&mut inner, |ui| self.timeline(ui, detail, width));
                }
                // It follows the keyboard itself: the header of a file covers some of the view.
                Tab::Code => self.code(&mut inner, rect.left(), rect.width()),
                Tab::Artifacts => {
                    in_view::follow(&mut inner, |ui| self.artifacts(ui, detail, width));
                }
            }
            inner.add_space(32.0);
            let end = Pos2::new(rect.right(), inner.cursor().top());
            ui.advance_cursor_after_rect(Rect::from_min_max(Pos2::new(rect.left(), top), end));
        });
        in_view::keep_in_place(ui.ctx(), shown.id);
        let state = egui::scroll_area::State::load(ui.ctx(), shown.id);
        let view = &mut *self.view;
        view.offset = state.unwrap_or(shown.state).offset.y;
        view.height = shown.inner_rect.height();
        view.end = (shown.content_size.y - view.height).max(0.0);
        if let Some(points) = view.further.take().filter(|_| view.go_to.is_none()) {
            view.go_to = Some((view.offset + points).clamp(0.0, view.end));
        } else if let Some(go_to) = &mut view.go_to {
            // Another part of the page starts below the bar, wherever the last one was read.
            *go_to = view.offset.min(bar_at);
            view.to_end = false;
            ui.ctx().request_repaint();
        } else if std::mem::take(&mut view.to_end) && view.offset + 0.5 < view.end {
            view.scroll(Scroll::End);
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn show_tab(&mut self, tab: Tab) {
        if self.view.tab != tab {
            self.view.tab = tab;
            self.view.go_to = Some(0.0);
        }
    }

    /// The title, who wrote it, where it stands, and what it changes.
    fn head(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let id = self.around.id.with("head");
        let muted = theme::muted_foreground();
        ui.add_space(12.0);
        self.title(ui, id.with("title"), detail, width);
        ui.add_space(8.0);

        let row = |ui: &mut Ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::hover());
            Line::new(rect)
        };
        let small = font(12.0, Weight::Regular);
        let mut line = row(ui);
        let name = (small.clone(), muted);
        let mut checkout = detail.checkout_command();
        if width >= NARROW
            && let Some(command) = checkout.take_if(|command| command.len() < 48)
        {
            self.copyable(ui, &mut line, id.with("checkout"), &command, CHECKOUT, true);
        }
        self.reader.person(
            ui,
            &mut line,
            id.with("author"),
            detail.author.as_ref(),
            name,
        );
        line.text(ui, "·", small.clone(), muted, 6.0);
        self.reader
            .time(ui, &mut line, "updated ", &detail.updated_at, small.clone());
        ui.add_space(8.0);

        let mut line = row(ui);
        let standing = detail.standing();
        let (glyph, tone) = state_glyph(&standing);
        line.icon(ui, glyph, 14.0, tone, 6.0);
        line.text(ui, &standing.word(), font(12.0, Weight::Medium), tone, 10.0);
        if let Some(words) = detail.merge_words() {
            let (icon, color) = match detail.conflicts() {
                true => ("triangle-alert", theme::error_foreground()),
                false => ("git-merge", muted),
            };
            line.icon(ui, icon, 12.0, color, 5.0);
            line.text(ui, &words, small.clone(), color, 10.0);
        }
        ui.add_space(8.0);

        let mut line = row(ui);
        if width >= NARROW {
            self.lines_changed(ui, &mut line, detail, true);
        }
        self.branches(ui, &mut line, detail);
        if width < NARROW {
            ui.add_space(8.0);
            let mut line = row(ui);
            self.lines_changed(ui, &mut line, detail, false);
        }
        if let Some(command) = checkout {
            ui.add_space(8.0);
            let mut line = row(ui);
            let id = id.with("checkout");
            self.copyable(ui, &mut line, id, &command, CHECKOUT, false);
        }
        self.branch_and_checks(ui, detail, width);
        self.notices(ui, width);
        self.outcomes(ui, detail, width);
        ui.add_space(8.0);
    }

    /// What was read may be old: it stays, and the page says so.
    fn notices(&mut self, ui: &mut Ui, width: f32) {
        let Some(known) = self.known else {
            return;
        };
        let id = self.around.id.with("old");
        let read = known.detail.age(self.around.clock).unwrap_or_default();
        if !self.around.connected {
            ui.add_space(12.0);
            let text = format!("Not connected. This was read {}.", since(read));
            let notice = Notice {
                icon: "wifi-off",
                color: AMBER,
                text: &text,
                button: None,
            };
            notice.show(ui, id, width);
            return;
        }
        let Some(failure) = known.detail.failure() else {
            return;
        };
        ui.add_space(12.0);
        let text = match failure {
            Failure::NotFound => {
                "This can't be read any more. What is shown was read before.".to_owned()
            }
            Failure::NotSetUp(said) | Failure::NoProject(said) | Failure::Other(said) => {
                format!("Could not refresh, so this may be old. {said}")
            }
            Failure::Unsupported | Failure::OldServer => {
                "This server can't refresh it, so this may be old.".to_owned()
            }
        };
        let settings = matches!(failure, Failure::NotSetUp(_));
        let notice = Notice {
            icon: "triangle-alert",
            color: AMBER,
            text: &text,
            button: Some(if settings { "Open settings" } else { "Retry" }),
        };
        if notice.show(ui, id, width) {
            self.asks.push(match settings {
                true => Ask::Settings,
                false => Ask::Refresh,
            });
        }
    }

    /// `text` in a fixed font and what copies it, at the right of the line or where it stands.
    fn copyable(
        &mut self,
        ui: &mut Ui,
        line: &mut Line,
        id: Id,
        text: &str,
        (copy, copied): (&str, &str),
        at_right: bool,
    ) {
        let mono = theme::mono(11.0);
        let muted = theme::muted_foreground();
        let whole = widgets::text_width(ui, text, mono.clone()).ceil() + 1.0;
        let (button, place) = match at_right {
            true => {
                let button = line.take_right(20.0, 20.0, 4.0);
                (button, line.take_right(whole, SMALL, 12.0))
            }
            false => {
                let room = line.right;
                line.right -= 24.0;
                let place = line.take(whole, SMALL, 4.0);
                line.right = room;
                (line.take(20.0, 20.0, 8.0), place)
            }
        };
        let Some(place) = place else {
            return;
        };
        told(ui, place, id, text, mono, muted, None);
        if let Some(button) = button {
            let done = theme::EMERALD_300;
            widgets::copy_button(
                ui,
                button,
                id.with("copy"),
                copy,
                copied,
                done,
                2.0,
                false,
                || text.to_owned(),
            );
        }
    }

    /// Where it goes and where it comes from.
    fn branches(&mut self, ui: &mut Ui, line: &mut Line, detail: &Detail) {
        let mono = theme::mono(11.0);
        let muted = theme::muted_foreground();
        let id = self.around.id.with("branches");
        let whole = |ui: &Ui, text: &str| widgets::text_width(ui, text, mono.clone()).ceil() + 1.0;
        // The base first, with half the room when both are long.
        let room = line.right - line.x - 20.0 - 28.0;
        let head = whole(ui, &detail.head);
        let base = whole(ui, &detail.base).min((room - head).max(room / 2.0));
        if let Some(place) = line.take(base, SMALL, 6.0) {
            told(
                ui,
                place,
                id.with("base"),
                &detail.base,
                mono.clone(),
                muted,
                None,
            );
        }
        if let Some(place) = line.take(12.0, 12.0, 6.0) {
            paint_icon(ui, "arrow-left", place, theme::alpha(muted, 0.6));
            let arrow = ui.interact(place, id.with("arrow"), Sense::hover());
            let label = egui::WidgetType::Label;
            arrow.widget_info(|| egui::WidgetInfo::labeled(label, true, "receives changes from"));
        }
        let copy = ("Copy branch name", "Branch name copied");
        let head_id = id.with("head");
        self.copyable(ui, line, head_id, &detail.head, copy, false);
        if let Some(from) = &detail.head_repository {
            let name = format!("from {from}");
            let small = font(11.0, Weight::Regular);
            let own = widgets::text_width(ui, &name, small.clone()).ceil() + 1.0;
            if let Some(place) = line.take(own, SMALL, 0.0) {
                told(ui, place, id.with("fork"), &name, small, muted, None);
            }
        }
    }

    /// How many files and lines it changes; by kind for a pointer that rests on them.
    fn lines_changed(&mut self, ui: &mut Ui, line: &mut Line, detail: &Detail, at_right: bool) {
        let mono = theme::mono(12.0);
        let small = font(12.0, Weight::Regular);
        let muted = theme::muted_foreground();
        let files = plural(detail.files, "file");
        let (added, removed) = (
            format!("+{}", detail.additions),
            format!("-{}", detail.deletions),
        );
        let width = |ui: &Ui, text: &str, font: &egui::FontId| {
            widgets::text_width(ui, text, font.clone()).ceil() + 1.0
        };
        let lines = width(ui, &added, &mono) + 6.0 + width(ui, &removed, &mono);
        let whole = 18.0 + width(ui, &files, &small) + 10.0 + lines;
        let place = match at_right {
            true => line.take_right(whole, 20.0, 12.0),
            false => line.take(whole, 20.0, 0.0),
        };
        let Some(place) = place else {
            return;
        };
        let mut inner = Line::new(place);
        inner.icon(ui, "file-diff", 12.0, muted, 6.0);
        inner.text(ui, &files, small.clone(), muted, 10.0);
        inner.text(
            ui,
            &added,
            mono.clone(),
            theme::diff_addition_foreground(),
            6.0,
        );
        inner.text(
            ui,
            &removed,
            mono.clone(),
            theme::diff_deletion_foreground(),
            0.0,
        );
        let sense = Sense::focusable_noninteractive();
        let response = ui.interact(place, self.around.id.with("lines"), sense);
        let kind = egui::WidgetType::Label;
        let name = format!("{files} changed, {added} {removed} lines");
        response.widget_info(|| egui::WidgetInfo::labeled(kind, true, &name));
        show_focus(ui, &response, place, 4);
        if !(response.contains_pointer() || response.has_focus()) {
            return;
        }
        self.asks.push(Ask::Breakdown);
        let kinds = self.known.and_then(|known| known.breakdown.value());
        let Some(Some(breakdown)) = kinds else {
            return;
        };
        egui::Tooltip::for_widget(&response).show(|ui| {
            for (kind, added, removed) in &breakdown.kinds {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(184.0, 18.0), Sense::hover());
                let mut line = Line::new(rect);
                line.text(ui, kind, small.clone(), theme::foreground(), 0.0);
                line.x = rect.left() + 76.0;
                let added = format!("+{added}");
                line.text(
                    ui,
                    &added,
                    mono.clone(),
                    theme::diff_addition_foreground(),
                    6.0,
                );
                let removed = format!("-{removed}");
                line.text(
                    ui,
                    &removed,
                    mono.clone(),
                    theme::diff_deletion_foreground(),
                    0.0,
                );
            }
        });
    }

    /// The parts that the page of `detail` has.
    fn tabs(&self, detail: &Detail) -> Vec<Tab> {
        let mut tabs = vec![Tab::Summary, Tab::Timeline];
        if detail.rights.diff {
            tabs.push(Tab::Code);
        }
        if detail.artifacts_url().is_some() {
            tabs.push(Tab::Artifacts);
        }
        tabs
    }

    /// The parts of the page, and the sum of the one that shows.
    fn bar(&mut self, ui: &mut Ui, rect: Rect, detail: &Detail) {
        let border = Stroke::new(1.0, theme::alpha(theme::border(), 0.6));
        ui.painter().hline(rect.x_range(), rect.top() + 0.5, border);
        let tabs = self.tabs(detail);
        let labels: Vec<&str> = tabs.iter().map(|tab| tab.label()).collect();
        let medium = font(14.0, Weight::Medium);
        let texts: f32 = labels
            .iter()
            .map(|label| widgets::text_width(ui, label, medium.clone()) + 22.0)
            .sum();
        let right = (rect.left() + texts + 6.0).round();
        let active = tabs.iter().position(|tab| *tab == self.view.tab);
        let active = active.unwrap_or_default();
        let salt = "pull-request-parts";
        let (_, picked) = segmented(ui, right, rect.top() + 8.0, &labels, active, false, salt);
        for index in 0..labels.len() {
            if let Some(part) = ui.ctx().read_response(ui.id().with((salt, index))) {
                show_focus(ui, &part, part.rect, 8);
            }
        }
        if let Some(picked) = picked {
            self.show_tab(tabs[picked]);
        }
        let place = Rect::from_min_max(Pos2::new(right + 12.0, rect.top()), rect.max);
        let mut line = Line::new(place);
        match self.view.tab {
            Tab::Summary => self.checks_sum(ui, &mut line, detail),
            Tab::Timeline => self.activity_sum(ui, &mut line, detail),
            Tab::Code | Tab::Artifacts => {}
        }
    }

    /// How the checks stand, which leads to them.
    fn checks_sum(&mut self, ui: &mut Ui, line: &mut Line, detail: &Detail) {
        let sum = &detail.checks_sum;
        let (glyph, color) = checks_glyph(sum.state);
        let words = &sum.words;
        let small = font(12.0, Weight::Regular);
        let width = 20.0 + widgets::text_width(ui, words, small.clone()).ceil() + 8.0;
        let (width, told) = match line.right - line.x >= width {
            true => (width, true),
            false => (26.0, false),
        };
        let Some(place) = line.take_right(width, 24.0, 0.0) else {
            return;
        };
        let response = ui.interact(place, self.around.id.with("checks"), Sense::click());
        widgets::name_button(&response, words);
        show_focus(ui, &response, place, 6);
        if response.hovered() {
            let round = CornerRadius::same(6);
            ui.painter()
                .rect_filled(place, round, theme::alpha(theme::accent(), 0.6));
        }
        let mut inner = Line::new(place.shrink2(Vec2::new(4.0, 0.0)));
        inner.icon(ui, glyph, 14.0, color, 6.0);
        if told {
            inner.text(ui, words, small, theme::muted_foreground(), 0.0);
        }
        if response.on_hover_text(words.as_str()).clicked() {
            self.view.folds.set("checks", true);
            self.view.to_checks = true;
        }
    }

    fn activity_sum(&mut self, ui: &mut Ui, line: &mut Line, detail: &Detail) {
        let id = self.around.id.with("timeline order");
        Listing::order(&mut self.view.timeline_oldest_first, ui, line, id);
        let Some(activity) = self.known.and_then(|known| known.activity.value()) else {
            return;
        };
        let muted = theme::muted_foreground();
        let small = font(12.0, Weight::Regular);
        let room = line.right - line.x;
        if room >= 90.0 {
            line.icon(ui, "message-square", 12.0, muted, 4.0);
            line.text(ui, &activity.count.to_string(), small.clone(), muted, 8.0);
            line.icon(ui, "git-commit-horizontal", 12.0, muted, 4.0);
            let commits = activity.commits.len().to_string();
            line.text(ui, &commits, small.clone(), muted, 8.0);
        }
        if room >= 230.0
            && let Some(decision) = &detail.decision
        {
            let ((icon, color), words) = decision_glyph(decision);
            line.icon(ui, icon, 12.0, color, 4.0);
            line.text(ui, &words, small, color, 0.0);
        }
    }
}

const CHECKOUT: (&str, &str) = ("Copy checkout command", "Checkout command copied");

/// "just now", "5 minutes ago", for what this client read itself.
fn since(age: Duration) -> String {
    let minutes = age.as_secs() / 60;
    match minutes {
        0 => "just now".to_owned(),
        1..60 => format!("{} ago", plural(minutes, "minute")),
        _ => format!("{} ago", plural(minutes / 60, "hour")),
    }
}
