//! One issue (`IssueDetailPanel.tsx`, `IssueThreadLinks.tsx`): its title, where it stands, its
//! labels, its people, its text, the threads that name it and what was said of it. What is done to
//! it is in `actions`, what is written on it in `words`. Nothing here asks the server: what is
//! wanted is handed back as `Ask`s, and as the `Reader`'s wishes.

use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{
    CornerRadius, Id, Pos2, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, WidgetInfo,
    WidgetType,
};
use pluto_core::forge::{Label, Person};
use pluto_core::issues::cache::{Known, Read};
use pluto_core::issues::list::Candidates;
use pluto_core::issues::writes::Write;
use pluto_core::issues::{Detail, Failure, LinkedThread, Reference, Summary, tracker_name};

use super::actions::{Acts, Pick, Picking};
use super::opened::Reading;
use super::{counted, state_glyph, tracker_icon};
use crate::theme::{self, Weight, font};
use crate::ui::forge::{
    AMBER, Blank, Confirm, Feelings, Folds, Line, Listing, Menu, Notice, Reader, Words, badge,
    badge_width, bars, held, label, label_width, link, nothing,
};
use crate::ui::in_view::{self, Guess};
use crate::ui::settings_parts::{icon_button, show_focus};
use crate::ui::widgets;

pub(super) const PAD: f32 = 16.0;
pub(super) const CRUMBS: f32 = 36.0;
/// Wider than this, a line of text is hard to follow.
pub(super) const COLUMN: f32 = 896.0;
/// The room of a name before what it names.
const NAMES: f32 = 96.0;
const THREAD: f32 = 30.0;

/// How an issue is read and written on, which the last few that were opened keep.
pub(super) struct View {
    /// What was folded, and the comments opened whole.
    pub folds: Folds,
    pub comments: Listing,
    /// The states that it can be moved to are open, under this button.
    pub menu: Option<(Menu, Id)>,
    /// The state pressed once that takes two presses.
    pub confirm: Confirm,
    pub picker: Option<Picking>,
    /// What was picked and is not sent yet.
    pub picks: Vec<(Pick, Write)>,
    /// When the issue was asked to be read again for the first of them.
    pub asked: Option<Instant>,
    /// The reactions that one is chosen from.
    pub feelings: Option<Feelings>,
    /// The field, or the button, that gets the keyboard once it is drawn.
    pub focus: Option<String>,
}

impl Default for View {
    fn default() -> Self {
        let mut comments = Listing::of("comment");
        comments.oldest_first = true;
        Self {
            folds: Folds::default(),
            comments,
            menu: None,
            confirm: Confirm::default(),
            picker: None,
            picks: Vec::new(),
            asked: None,
            feelings: None,
            focus: None,
        }
    }
}

/// What the page says of what is around the issue.
pub(super) struct Around<'a> {
    pub id: Id,
    pub reference: &'a Reference,
    pub label: &'a str,
    pub connected: bool,
    /// This server reads issues.
    pub offered: bool,
    /// It says which threads name this one.
    pub tells_threads: bool,
    /// Those that may show, once it said them: `Known::threads` has them all.
    pub threads: Option<&'a [LinkedThread]>,
    pub beside_list: bool,
    /// Where the first words may start.
    pub left: f32,
    pub linking: Linking,
    pub acts: Acts<'a>,
    /// The labels and the people of its repository, once they were asked for.
    pub candidates: Option<&'a Read<Arc<Candidates>>>,
}

/// Whether the issue can be named in a thread, or taken off it.
pub(super) struct Linking {
    /// This connection may change threads.
    pub offered: bool,
    pub enabled: bool,
    /// The server is changing one of its links.
    pub waits: bool,
    /// Whether the thread beside names it; `None` when there is no thread beside.
    pub here: Option<bool>,
}

/// What the reader asks of the page.
#[derive(Debug, PartialEq)]
pub(super) enum Ask {
    Refresh,
    Close,
    /// Named in the thread beside, or taken off it.
    Link,
    Unlink,
    /// The threads to choose from, under a button.
    Pick(Rect, Id),
    OpenThread(String),
    Write(Write),
    /// What came of the last write was read.
    Dismiss,
    /// The next page of the comments.
    MoreComments,
    /// What it can be given is about to be picked from.
    Look,
}

/// A button of the page, of an icon alone.
pub(super) struct Tool<'a> {
    pub id: Id,
    pub icon: &'a str,
    pub name: &'a str,
    pub enabled: bool,
    /// Its last press is not answered yet: it takes no other, and keeps the keyboard.
    pub waits: bool,
}

impl Tool<'_> {
    /// Its id when it was pressed.
    pub(super) fn show(&self, ui: &mut Ui, place: Rect) -> Option<Id> {
        let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt(self.id));
        if self.waits {
            child.multiply_opacity(0.5);
        }
        let button = icon_button(
            &mut child,
            place,
            self.id,
            self.icon,
            self.name,
            self.enabled,
        );
        (button.clicked() && !self.waits && !held(ui)).then_some(button.id)
    }
}

/// What the page keeps from one frame to the next.
pub(super) struct Kept<'a> {
    pub reading: &'a mut Reading,
    pub view: &'a mut View,
    pub words: &'a mut Words,
}

pub(super) struct Sheet<'a, 'b> {
    pub(super) known: Option<&'a Known>,
    pub(super) around: &'a Around<'a>,
    pub(super) reader: &'a mut Reader<'b>,
    pub(super) reading: &'a mut Reading,
    pub(super) view: &'a mut View,
    pub(super) words: &'a mut Words,
    pub(super) asks: Vec<Ask>,
}

/// Draws the issue in `body`; what is asked of the page.
pub(super) fn show(
    ui: &mut Ui,
    body: Rect,
    known: Option<&Known>,
    around: &Around<'_>,
    reader: &mut Reader<'_>,
    kept: Kept<'_>,
) -> Vec<Ask> {
    let mut sheet = Sheet {
        known,
        around,
        reader,
        reading: kept.reading,
        view: kept.view,
        words: kept.words,
        asks: Vec::new(),
    };
    if let Some((menu, _)) = &mut sheet.view.menu {
        menu.keys(ui);
    }
    let free = sheet.free();
    let reacts = sheet.rights().is_some_and(|rights| rights.reactions);
    sheet.reader.reacts = reacts.then_some(free);
    let crumbs = Rect::from_min_size(body.min, Vec2::new(body.width(), CRUMBS));
    sheet.crumbs(ui, crumbs);
    let border = Stroke::new(1.0, theme::alpha(theme::border(), 0.6));
    ui.painter()
        .hline(body.x_range(), crumbs.bottom() - 0.5, border);
    let page = Rect::from_min_max(crumbs.left_bottom(), body.max);
    match known.and_then(Known::summary) {
        Some(summary) if around.offered => {
            sheet.page(ui, page, summary);
            sheet.feelings(ui);
            sheet.picker(ui);
            sheet.states(ui);
        }
        _ => sheet.nothing_read(ui, page),
    }
    sheet.asks
}

/// The name of a row, and the room at its right.
pub(super) fn row(ui: &mut Ui, icon: &str, name: &str, width: f32) -> (Rect, Line) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
    let muted = theme::muted_foreground();
    let mut line = Line::new(rect);
    line.icon(ui, icon, 12.0, muted, 6.0);
    line.text(ui, name, font(12.0, Weight::Regular), muted, 0.0);
    line.x = rect.left() + NAMES;
    (rect, line)
}

/// Labels from where `line` is, and below when they do not fit.
pub(super) fn chips(ui: &mut Ui, id: Id, (rect, mut line): (Rect, Line), labels: &[Label]) {
    if labels.is_empty() {
        let small = font(12.0, Weight::Regular);
        line.text(ui, "None", small, theme::muted_foreground(), 0.0);
        return;
    }
    let (left, right) = (line.x, line.right);
    let mut at = Pos2::new(left, rect.center().y - 8.0);
    for (index, one) in labels.iter().enumerate() {
        let own = label_width(ui, &one.name).min(right - left);
        if at.x + own > right && at.x > left {
            at = Pos2::new(left, at.y + 20.0);
        }
        let chip = Rect::from_min_size(at, Vec2::new(own, 16.0));
        label(ui, chip, id.with(index), one, &one.name);
        at.x += own + 4.0;
    }
    ui.add_space((at.y + 22.0 - rect.bottom()).max(0.0));
}

/// People from where `line` is, and below when they do not fit.
pub(super) fn faces(
    ui: &mut Ui,
    reader: &mut Reader<'_>,
    id: Id,
    (rect, mut line): (Rect, Line),
    people: &[Person],
) {
    let small = font(12.0, Weight::Regular);
    if people.is_empty() {
        line.text(ui, "None", small, theme::muted_foreground(), 0.0);
        return;
    }
    let (start, right) = (line.x, line.right);
    for (index, person) in people.iter().enumerate() {
        let bot = if person.bot { 30.0 } else { 0.0 };
        let name = widgets::text_width(ui, &person.login, small.clone()).ceil();
        if line.x + 28.0 + name + bot > right && line.x > start {
            let size = Vec2::new(rect.width(), 24.0);
            let (next, _) = ui.allocate_exact_size(size, Sense::hover());
            line = Line::new(next);
            (line.x, line.right) = (start, right);
        }
        let name = (small.clone(), theme::foreground());
        reader.person(ui, &mut line, id.with(index), Some(person), name);
        line.x += 6.0;
    }
}

impl<'a> Sheet<'a, '_> {
    pub(super) fn tracker(&self) -> String {
        tracker_name(&self.around.reference.tracker)
    }

    pub(super) fn detail(&self) -> Option<&'a Detail> {
        self.known?.detail.value().map(|detail| &**detail)
    }

    /// The reactions that were given or taken back, and the ones to choose from, over the page.
    fn feelings(&mut self, ui: &mut Ui) {
        let given = self.reader.given(ui, &mut self.view.feelings);
        self.asks.extend(given.into_iter().map(|one| {
            Ask::Write(Write::React {
                subject: one.subject,
                feeling: one.feeling,
                given: one.given,
            })
        }));
    }

    /// Leads to its own page.
    pub(super) fn go_out(&mut self) {
        let address = self.reader.origin.address.clone();
        self.reader.wish(&address);
    }

    /// Where it is and its number, then what can be done with the page.
    fn crumbs(&mut self, ui: &mut Ui, rect: Rect) {
        let id = self.around.id.with("crumbs");
        let mut line = Line::new(rect.shrink2(Vec2::new(12.0, 0.0)));
        line.x = self.around.left;
        let muted = theme::muted_foreground();
        if self.around.beside_list
            && let Some(place) = line.take_right(28.0, 28.0, 4.0)
        {
            let name = "Collapse issue panel";
            let button = icon_button(ui, place, id.with("close"), "panel-right", name, true);
            if button.clicked() {
                self.asks.push(Ask::Close);
            }
        }
        if let Some(place) = line.take_right(28.0, 28.0, 4.0) {
            let button = Tool {
                id: id.with("refresh"),
                icon: "refresh-cw",
                name: "Refresh issue",
                enabled: self.around.connected && self.around.offered,
                waits: self.known.is_some_and(|known| known.detail.waiting()),
            };
            if button.show(ui, place).is_some() {
                self.asks.push(Ask::Refresh);
            }
        }
        self.link_button(ui, &mut line);
        // The number keeps its room: the repository takes what is left.
        let summary = self.known.and_then(Known::summary);
        let tone = summary.map_or(muted, |issue| state_glyph(issue.state.standing()).1);
        let medium = font(12.0, Weight::Medium);
        let number = self.around.label;
        let own = widgets::text_width(ui, number, medium.clone()).ceil() + 14.0;
        let room = line.right;
        line.right = (room - own - 6.0).max(line.x);
        line.icon(
            ui,
            tracker_icon(&self.around.reference.tracker),
            14.0,
            muted,
            6.0,
        );
        let scope = pluto_core::forge::one_line(&self.around.reference.scope);
        line.text(ui, &scope, medium.clone(), muted, 6.0);
        line.right = room;
        if self.reader.origin.address.is_empty() {
            line.text(ui, number, medium, tone, 0.0);
        } else if let Some(place) = line.take(own, 20.0, 6.0) {
            let response = ui.interact(place, id.with("number"), Sense::click());
            let mut inner = Line::new(place);
            inner.text(ui, number, medium, tone, 4.0);
            inner.icon(ui, "external-link", 10.0, theme::alpha(tone, 0.8), 0.0);
            let name = format!("Open issue {number} on {}", self.tracker());
            let address = self.reader.origin.address.clone();
            if link(ui, response, &name, &address) {
                self.go_out();
            }
        }
    }

    /// Names the issue in the thread beside, or in one to choose; takes it off the thread beside.
    fn link_button(&mut self, ui: &mut Ui, line: &mut Line) {
        let linking = &self.around.linking;
        if !linking.offered {
            return;
        }
        let Some(place) = line.take_right(28.0, 28.0, 4.0) else {
            return;
        };
        let (icon, name) = match linking.here {
            Some(true) => ("unlink-2", "Unlink from this thread"),
            Some(false) => ("link-2", "Link to this thread"),
            None => ("link-2", "Link to thread"),
        };
        let button = Tool {
            // It is one button, whatever it does next: the keyboard stays on it.
            id: self.around.id.with("link"),
            icon,
            name,
            enabled: linking.enabled,
            waits: linking.waits,
        };
        if let Some(button) = button.show(ui, place) {
            self.asks.push(match linking.here {
                Some(true) => Ask::Unlink,
                Some(false) => Ask::Link,
                None => Ask::Pick(place, button),
            });
        }
    }

    /// The page before anything of the issue was read: it waits, or says why there is nothing.
    fn nothing_read(&mut self, ui: &mut Ui, rect: Rect) {
        let open = format!("Open on {}", self.tracker());
        let failure = match self.around.offered {
            true => self.known.and_then(|known| known.detail.failure()),
            false => Some(&Failure::OldServer),
        };
        let (icon, title, text) = match failure {
            None if self.around.connected => {
                let mut inner = ui.new_child(UiBuilder::new().max_rect(rect.shrink(PAD)));
                let width = (rect.width() - 2.0 * PAD).min(COLUMN);
                bars(&mut inner, width, &[(0.7, 20.0), (0.4, 14.0)]);
                inner.add_space(28.0);
                bars(&mut inner, width, &[(1.0, 14.0), (0.92, 14.0), (0.6, 14.0)]);
                self.loading(ui, rect);
                return;
            }
            None => (
                "wifi-off",
                "Not connected",
                "This issue is read once the server is back.",
            ),
            Some(Failure::OldServer) => (
                "circle-dot",
                "This server is older",
                "It cannot read an issue. Update it to read this one here.",
            ),
            Some(Failure::Said(said)) => ("circle-dot", "Could not load this issue", said.as_str()),
        };
        let mut buttons = Vec::new();
        if matches!(failure, Some(Failure::Said(_))) && self.around.connected {
            buttons.push("Retry");
        }
        if !self.reader.origin.address.is_empty() {
            buttons.push(&open);
        }
        let blank = Blank {
            icon,
            title,
            text,
            buttons: &buttons,
        };
        match blank.show(ui, rect).map(|index| buttons[index]) {
            Some("Retry") => self.asks.push(Ask::Refresh),
            Some(_) => self.go_out(),
            None => {}
        }
    }

    /// What a screen reader says of what stands for lines that are not read yet.
    fn loading(&self, ui: &Ui, rect: Rect) {
        let id = self.around.id.with("loading");
        ui.interact(rect, id, Sense::hover())
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, "Loading issue…"));
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect, issue: &Summary) {
        let id = self.around.id;
        let width = (rect.width() - 2.0 * PAD).min(COLUMN);
        let left = rect.left() + ((rect.width() - width) / 2.0).round();
        // The keyboard comes to the text itself, which it scrolls.
        let text = ui.interact(rect, id.with("text"), Sense::focusable_noninteractive());
        let named = format!("Issue {}, {}", self.around.label, issue.title);
        text.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &named));
        let mut outer = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
        let mut area = ScrollArea::vertical()
            .id_salt("issue")
            .auto_shrink([false, false]);
        if let Some(offset) = self.reading.go_to.take() {
            area = area.vertical_scroll_offset(offset);
        }
        let shown = area.show(&mut outer, |ui| {
            let top = ui.cursor().top();
            let column = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, f32::INFINITY));
            let mut inner = ui.new_child(UiBuilder::new().max_rect(column));
            in_view::follow(&mut inner, |ui| {
                self.head(ui, issue, width);
                self.outcomes(ui, width);
                self.labels(ui, issue, width);
                self.assignees(ui, issue, width);
                ui.add_space(8.0);
                self.description(ui, issue, width);
                self.threads(ui, width);
                self.comments(ui, issue, width);
            });
            inner.add_space(32.0);
            let end = Pos2::new(rect.right(), inner.cursor().top());
            ui.advance_cursor_after_rect(Rect::from_min_max(Pos2::new(rect.left(), top), end));
        });
        in_view::keep_in_place(ui.ctx(), shown.id);
        show_focus(ui, &text, rect.shrink(2.0), 4);
        self.reading.drawn(ui, text.id, &shown);
    }

    /// The title, who opened it, and where it stands.
    fn head(&mut self, ui: &mut Ui, issue: &Summary, width: f32) {
        let id = self.around.id.with("head");
        let muted = theme::muted_foreground();
        ui.add_space(12.0);
        self.may_be_old(ui, width);
        self.title(ui, id.with("title"), issue, width);
        ui.add_space(8.0);

        let small = font(12.0, Weight::Regular);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
        let mut line = Line::new(rect);
        self.standing(ui, &mut line, issue);
        if self.detail().is_some_and(|detail| !detail.writable) {
            let word = "Read-only";
            if let Some(place) = line.take(badge_width(ui, word), 18.0, 6.0) {
                badge(ui, place, word, muted);
            }
        }
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
        let mut line = Line::new(rect);
        let name = (small.clone(), muted);
        let author = issue.author.as_ref();
        self.reader
            .person(ui, &mut line, id.with("author"), author, name);
        self.reader
            .time(ui, &mut line, "opened ", &issue.created_at, small.clone());
        if let Some(closed) = &issue.closed_at {
            self.reader
                .time(ui, &mut line, "closed ", closed, small.clone());
        }
        ui.add_space(8.0);
    }

    /// What was read stays, and the page says that it may be old.
    fn may_be_old(&mut self, ui: &mut Ui, width: f32) {
        let failure = self.known.and_then(|known| known.detail.failure());
        let (icon, text) = match (self.around.connected, failure) {
            (false, _) => (
                "wifi-off",
                "Not connected. This issue may be old.".to_owned(),
            ),
            (true, Some(why)) => (
                "triangle-alert",
                format!("Could not refresh this issue. {}", why.words()),
            ),
            (true, None) => return,
        };
        let notice = Notice {
            icon,
            color: AMBER,
            text: &text,
            button: self.around.connected.then_some("Retry"),
        };
        if notice.show(ui, self.around.id.with("old"), width) {
            self.asks.push(Ask::Refresh);
        }
        ui.add_space(12.0);
    }

    fn labels(&mut self, ui: &mut Ui, issue: &Summary, width: f32) {
        let (rect, mut line) = row(ui, "tag", "Labels", width);
        if self.rights().is_some_and(|rights| rights.labels) {
            self.pencil(ui, &mut line, Pick::Labels);
        }
        let id = self.around.id.with("labels");
        chips(ui, id, (rect, line), &issue.labels);
    }

    fn assignees(&mut self, ui: &mut Ui, issue: &Summary, width: f32) {
        let (rect, mut line) = row(ui, "users", "Assignees", width);
        if self.rights().is_some_and(|rights| rights.assignees) {
            self.pencil(ui, &mut line, Pick::Assignees);
        }
        let id = self.around.id.with("assignees");
        faces(ui, self.reader, id, (rect, line), &issue.assignees);
    }

    fn description(&mut self, ui: &mut Ui, issue: &Summary, width: f32) {
        let id = self.around.id.with("description");
        if !self.describes(ui, id, width) {
            return;
        }
        let Some(known) = self.known else {
            return;
        };
        match known.detail.value() {
            Some(detail) => {
                match &detail.body {
                    Some(body) => self.reader.body(ui, id.with("body"), body, width),
                    None => nothing(ui, width, "No description provided."),
                }
                if !detail.reactions.is_empty() || self.reader.reacts.is_some() {
                    ui.add_space(8.0);
                    let left = ui.cursor().left();
                    self.reader
                        .reactions(ui, left, width, None, &detail.reactions);
                }
            }
            // The list said the rest; its text is on its way, or said above not to have come.
            None if known.detail.failure().is_none() => {
                let top = ui.cursor().min;
                bars(ui, width, &[(1.0, 14.0), (0.92, 14.0), (0.6, 14.0)]);
                let read = Rect::from_min_max(top, Pos2::new(top.x + width, ui.cursor().top()));
                self.loading(ui, read);
            }
            None => {
                let text = format!("The text of {} was not read.", issue.display_key);
                nothing(ui, width, &text);
            }
        }
        ui.add_space(12.0);
    }

    /// The threads that name it.
    fn threads(&mut self, ui: &mut Ui, width: f32) {
        if !self.around.tells_threads {
            return;
        }
        let Some(known) = self.known else {
            return;
        };
        let threads = self.around.threads;
        let title = match threads.map(<[_]>::len) {
            None | Some(0) => "Linked threads".to_owned(),
            Some(count) => format!("Linked from {}", counted(count as u64, "thread")),
        };
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
        let mut line = Line::new(rect);
        let muted = theme::muted_foreground();
        line.icon(ui, "messages-square", 14.0, muted, 6.0);
        let medium = font(13.0, Weight::Medium);
        line.text(ui, &title, medium, theme::foreground(), 0.0);
        match (threads, known.threads.failure()) {
            (Some(threads), _) if !threads.is_empty() => {
                let id = self.around.id.with("threads");
                in_view::column(
                    ui,
                    threads.len(),
                    |row| id.with(&threads[row].id),
                    |_| Guess {
                        height: THREAD,
                        stops: true,
                    },
                    |ui, row| self.thread(ui, id, &threads[row], width),
                );
            }
            (_, Some(why)) => {
                let text = format!("The linked threads could not be read. {}", why.words());
                nothing(ui, width, &text);
            }
            (Some(_), None) => {
                let none = known.threads.value().is_none_or(|named| named.is_empty());
                let words = match none {
                    true => "No thread names this issue.",
                    false => "The threads that name this issue are hidden by their tags.",
                };
                nothing(ui, width, words);
            }
            (None, None) => bars(ui, width, &[(0.5, 14.0)]),
        }
        ui.add_space(12.0);
    }

    fn thread(&mut self, ui: &mut Ui, id: Id, thread: &LinkedThread, width: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, THREAD), Sense::hover());
        let response = ui.interact(rect, id.with((&thread.id, "open")), Sense::click());
        let title = match thread.title.is_empty() {
            true => "Untitled thread",
            false => &thread.title,
        };
        widgets::name_button(&response, &format!("Open thread {title}"));
        show_focus(ui, &response, rect, 6);
        if response.hovered() {
            let round = CornerRadius::same(6);
            ui.painter().rect_filled(rect, round, theme::accent());
        }
        let muted = theme::muted_foreground();
        let mut line = Line::new(rect.shrink2(Vec2::new(8.0, 0.0)));
        let small = font(11.0, Weight::Regular);
        let state = match (thread.archived, thread.settled) {
            (true, _) => "Archived",
            (false, true) => "Settled",
            (false, false) => "",
        };
        let own = widgets::text_width(ui, state, small.clone()).ceil() + 1.0;
        if !state.is_empty()
            && let Some(place) = line.take_right(own, 16.0, 8.0)
        {
            widgets::text_in(ui, place, state, small, muted);
        }
        let color = if thread.archived {
            muted
        } else {
            theme::foreground()
        };
        line.text(ui, title, font(13.0, Weight::Regular), color, 0.0);
        if response.clicked() {
            self.asks.push(Ask::OpenThread(thread.id.clone()));
        }
    }
}
