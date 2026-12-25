//! The Issues page (`IssuesPage.tsx`, `IssueRow.tsx`): the issues of the projects' repositories by
//! tracker, narrowed and searched, and beside them the one that is read and written on (`opened`,
//! `view`, `actions`, `words`, `comments`, `writing`), or a new one (`compose`, `filing`). The
//! issues that a thread names, beside its pull requests, are in `linked`: naming one changes the
//! thread alone.
//!
//! Pluto reads and writes those of GitHub, GitLab and Forgejo (ADR-0103); one of another tracker
//! that the server sends shows like them, to be read.
//!
//! What was read is in one `Cache`, for every place that shows an issue. Not ported: the saved
//! views, the search of people on Jira, what happened to an issue besides its comments.

mod actions;
mod comments;
mod compose;
mod filing;
mod filters;
mod lines;
mod linked;
mod opened;
#[cfg(test)]
mod tests;
mod view;
mod words;
mod writing;

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, CornerRadius, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2,
};
use pluto_core::issues::cache::{Cache, Request};
use pluto_core::issues::list::{Filters, Group, Sort};
use pluto_core::issues::writes::{Filed, Writes};
use pluto_core::issues::{Failure, Reference, Standing, Summary, tracker_name};
use serde_json::Value;

use crate::app::{App, Page, save_ui_state};
use crate::persist::Ended;
use crate::theme::{self, Weight, font};
use crate::ui::context_menu::Item;
use crate::ui::forge::{
    AMBER, Act, Blank, Chosen, Drafts, Line, Menu, Notice, acts, give_back, held, paint_icon,
};
use crate::ui::in_view::{self, Guess};
use crate::ui::settings_parts::{show_focus, wrapped};
use crate::ui::thread_pane::{OpenIntent, open_intent};
use crate::ui::widgets;

use compose::Form;
use filters::{Filtered, FiltersMenu};
use lines::Lines;
pub(crate) use opened::Opened;
use view::View;

/// Narrower than this, the issue that is read covers the list.
const BESIDE: f32 = 720.0;
/// How high a row of the list is.
const ROW: f32 = 56.0;
/// The least height that a list which holds nothing says it in.
const EMPTY: f32 = 260.0;
/// Narrower than this, the search has a line of its own (`@lg`).
const ONE_LINE: f32 = 512.0;
/// Narrower than this, a row does not show its labels (`@xl`).
const LABELLED: f32 = 576.0;
/// The pause in typing before the trackers are asked to look. A test ends it when it wants, however
/// slow its machine is.
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 10_000 } else { 300 });

const SORTS: [(Sort, &str); 2] = [
    (Sort::Updated, "Recently updated"),
    (Sort::Created, "Newest"),
];

/// What a menu of the list is open for.
enum Open {
    Sort(Menu),
    Tracker(Menu),
    Filters(Box<FiltersMenu>),
}

/// What is known of issues, and how they are being read.
#[derive(Default)]
pub(crate) struct IssuesState {
    /// What was read of them, for every place that shows one.
    pub(crate) cache: Cache,
    /// The one beside the list, and whether its panel is open.
    pub(crate) opened: Option<Opened>,
    pub(crate) panel: bool,
    /// The words of the search as they are typed, and since when they are not searched yet.
    query: String,
    typed: Option<Instant>,
    menu: Option<Open>,
    /// The row that gets the keyboard back, the issue that it opened being closed.
    returns: Option<egui::Id>,
    reading: opened::Reading,
    linked: linked::Linked,
    /// How the last issues were read and written on, the last one first.
    views: Vec<(Reference, View)>,
    writes: Writes,
    /// What was typed and not sent.
    drafts: Drafts,
    /// The page of words of each issue that is being written to, on the server it is written on.
    sending: Vec<(Reference, String)>,
    /// The new issue as it is filled, beside the list. What is written in it is in `drafts`.
    form: Option<Form>,
    /// What came of the last try to create one, until it is dismissed or tried again.
    filed: Option<Filed>,
    /// The page of words that the one on its way was sent from.
    filed_from: String,
    /// Its request, until the file says that it was sent.
    leaving: Option<(Request, Receiver<Ended>)>,
}

impl IssuesState {
    /// What the list was narrowed to the last time, and the words that were not sent.
    pub(crate) fn read(saved: &Value) -> Self {
        let mut state = Self {
            drafts: Drafts::read(&saved["issueWords"]),
            ..Self::default()
        };
        state.cache.narrow(Filters::read(&saved["issueFilters"]));
        state.query = state.cache.filters().query.clone();
        state
    }

    /// What the list is narrowed to, to be saved.
    pub(crate) fn filters(&self) -> Value {
        self.cache.filters().save()
    }
}

/// The mark of where an issue stands (`issueStatePresentation`): done and open have the colors of
/// a merged and an open pull request, and what stopped does not look like what was finished.
pub(crate) fn state_glyph(standing: Standing) -> (&'static str, Color32) {
    use pluto_core::pull_requests::Standing as Of;
    let color = |of: Of| crate::ui::pull_requests::state_glyph(&of).1;
    match standing {
        Standing::Open => ("circle-dot", color(Of::Open)),
        Standing::Done => ("circle-check", color(Of::Merged)),
        Standing::Dropped => ("circle-slash", color(Of::Draft)),
        Standing::Unknown => ("circle-dashed", theme::muted_foreground()),
    }
}

/// The mark of a tracker; an issue's own for one that Pluto keeps none of.
fn tracker_icon(tracker: &str) -> &'static str {
    match tracker {
        "github" => "sc-github",
        "gitlab" => "sc-gitlab",
        "forgejo" => "sc-forgejo",
        _ => "circle-dot",
    }
}

/// "1 project", "3 projects".
pub(crate) fn counted(count: u64, one: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        _ => format!("{count} {one}s"),
    }
}

/// A button of the list's toolbar.
struct Tool<'a> {
    id: &'a str,
    icon: &'a str,
    label: &'a str,
    /// What a screen reader calls it, and what a button without words says on hover.
    name: &'a str,
    count: usize,
    enabled: bool,
}

impl Tool<'_> {
    const HEIGHT: f32 = 32.0;

    fn width(&self, ui: &Ui) -> f32 {
        if self.label.is_empty() {
            return Self::HEIGHT;
        }
        let words = widgets::text_width(ui, self.label, font(14.0, Weight::Medium));
        let count = match self.count {
            0 => 0.0,
            count => count_width(ui, count) + 6.0,
        };
        (10.0 + 16.0 + 6.0 + words + count + 11.0).ceil()
    }

    fn show(&self, ui: &mut Ui, rect: Rect) -> egui::Response {
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(self.id));
        let id = child.id().with("tool");
        // One that waits for its own answer keeps the keyboard.
        match (self.enabled, child.memory(|memory| memory.has_focus(id))) {
            (true, _) => {}
            (false, true) => child.multiply_opacity(0.5),
            (false, false) => child.disable(),
        }
        let response = child.interact(rect, id, Sense::click());
        widgets::name_button(&response, self.name);
        let fill = match self.enabled && response.hovered() {
            true => theme::overlay(0.05),
            false => theme::control_surface(),
        };
        let border = Stroke::new(1.0, theme::input());
        let round = CornerRadius::same(8);
        child
            .painter()
            .rect(rect, round, fill, border, StrokeKind::Inside);
        show_focus(&child, &response, rect, 8);
        let pad = if self.label.is_empty() { 8.0 } else { 10.0 };
        let mut line = Line::new(rect.shrink2(Vec2::new(pad, 0.0)));
        let muted = theme::muted_foreground();
        line.icon(&child, self.icon, 16.0, muted, 6.0);
        if self.label.is_empty() {
            return response.on_hover_text(self.name);
        }
        let words = font(14.0, Weight::Medium);
        line.text(&child, self.label, words, theme::foreground(), 6.0);
        if self.count > 0
            && let Some(place) = line.take(count_width(&child, self.count), 16.0, 0.0)
        {
            let round = CornerRadius::same(8);
            child.painter().rect_filled(place, round, theme::muted());
            let small = font(12.0, Weight::Regular);
            let inner = place.shrink2(Vec2::new(6.0, 0.0));
            widgets::text_in(&child, inner, &self.count.to_string(), small, muted);
        }
        response
    }
}

fn count_width(ui: &Ui, count: usize) -> f32 {
    widgets::text_width(ui, &count.to_string(), font(12.0, Weight::Regular)).ceil() + 13.0
}

/// What a row of the list shows besides its issue.
#[derive(Clone, Copy)]
struct Beside {
    /// Its tracker, where the list has several.
    tracker: bool,
    /// Its repository, where the tracker has several.
    scope: bool,
}

impl App {
    /// Whether this server reads issues.
    pub(crate) fn reads_issues(&self) -> bool {
        self.capability("issues")
    }

    pub(crate) fn open_issues(&mut self) {
        self.page = Some(Page::Issues);
        self.open_menu = None;
    }

    fn refresh_issues(&mut self) {
        if self.connected() {
            let projects = &self.state.projects;
            let request = self.issues.cache.refresh(projects, Instant::now());
            self.ask_of_issues(request);
        }
    }

    /// Narrows the list, and remembers it.
    fn narrow_issues(&mut self, filters: Filters) {
        self.issues.cache.narrow(filters);
        save_ui_state(self);
    }

    fn search_issues(&mut self) {
        self.issues.typed = None;
        let mut filters = self.issues.cache.filters().clone();
        if filters.query != self.issues.query.trim() {
            filters.query = self.issues.query.trim().to_owned();
            self.narrow_issues(filters);
        }
    }

    /// The page in the workspace area: the list, and beside it the issue that is read or the new
    /// one that is written.
    pub(crate) fn issues_page(&mut self, ui: &mut Ui, rect: Rect) {
        match &mut self.issues.menu {
            Some(Open::Sort(menu) | Open::Tracker(menu)) => menu.keys(ui),
            Some(Open::Filters(menu)) => menu.choices.keys(ui),
            None => {}
        }
        if let Some(form) = &mut self.issues.form {
            form.keys(ui);
        }
        let opened = self.issues.opened.clone().filter(|_| self.issues.panel);
        if opened.is_none() && self.issues.form.is_none() {
            self.issues_beside(ui, rect);
            return;
        }
        let mut panel = rect;
        if rect.width() >= BESIDE {
            let widest = (rect.width() - 360.0).max(360.0);
            self.panel_width = self.panel_width.clamp(360.0, widest);
            panel.min.x = rect.right() - self.panel_width;
            let list = Rect::from_min_max(rect.min, Pos2::new(panel.left(), rect.bottom()));
            self.issues_beside(ui, list);
        } else {
            // The list is not there to be narrowed.
            self.issues.menu = None;
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(panel));
        child.painter().rect_filled(panel, 0.0, theme::background());
        if panel.left() > rect.left() {
            let border = Stroke::new(1.0, theme::border());
            child
                .painter()
                .vline(panel.left() + 0.5, panel.y_range(), border);
            self.resize_handle(&mut child, panel);
        }
        // The panel's own row of buttons is level with the page's.
        let body = Rect::from_min_max(panel.min + Vec2::new(1.0, 8.0), panel.max);
        match opened {
            Some(opened) if self.issues.form.is_none() => {
                self.issue_surface(&mut child, body, &opened, true);
            }
            _ => self.new_issue_surface(&mut child, body),
        }
    }

    fn issues_beside(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, theme::background());
        let title = Rect::from_min_size(
            Pos2::new(self.titlebar_left(rect), 16.0),
            Vec2::new(300.0, 20.0),
        );
        let medium = font(14.0, Weight::Medium);
        widgets::text_in(ui, title, "Issues", medium, theme::foreground());
        let offered = !self.connected() || self.reads_issues();
        if !self.issues.panel && self.issues.form.is_none() && offered {
            let place = Pos2::new(rect.right() - 41.0, 12.0);
            let place = Rect::from_min_size(place, Vec2::splat(28.0));
            let tip = match &self.issues.opened {
                Some(opened) => format!("Open {}", self.issue_label(opened)),
                None => "Select an issue first".to_owned(),
            };
            let muted = theme::muted_foreground();
            let id = "issue-panel";
            let button = widgets::icon_button(ui, place, id, "panel-right", 16.0, muted, &tip);
            show_focus(ui, &button, place, theme::CONTROL_RADIUS);
            if button.clicked() && self.issues.opened.is_some() {
                self.issues.panel = true;
            }
        }

        let body = Rect::from_min_max(Pos2::new(rect.left(), theme::TOPBAR_HEIGHT), rect.max);
        if !offered {
            let blank = Blank {
                icon: "circle-dot",
                title: "Issues unavailable",
                text: "This server is older and does not read issues. Update it first.",
                buttons: &[],
            };
            blank.show(ui, body);
            return;
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        let area = egui::ScrollArea::vertical()
            .id_salt("issues")
            .auto_shrink([false, false]);
        let shown = area.show(&mut child, |ui| {
            in_view::follow(ui, |ui| {
                // `scrollbar-gutter-both`, then the expanded container (`max-w-6xl px-6`).
                let width = (body.width() - 32.0).min(1152.0) - 48.0;
                let left = (body.center().x - width / 2.0).round();
                let above = ui.max_rect().top();
                let top = self.issues_toolbar(ui, Pos2::new(left, above + 24.0), width) + 16.0;
                // What is left of the view for a list that holds nothing.
                let end = body.bottom() - 48.0 + (above - body.top());
                let place = Rect::from_min_max(
                    Pos2::new(left, top),
                    Pos2::new(left + width, end.max(top + EMPTY)),
                );
                let bottom = self.issues_list(ui, place);
                let whole = Rect::from_min_max(
                    Pos2::new(left, above),
                    Pos2::new(left + width, bottom + 48.0),
                );
                ui.allocate_rect(whole, Sense::hover());
            });
        });
        in_view::keep_in_place(ui.ctx(), shown.id);
        if let Some(row) = self.issues.returns.take() {
            give_back(ui, row);
        }
        self.issues_menu(ui);
    }

    /// The search, what the list is narrowed by and its order; returns its bottom.
    fn issues_toolbar(&mut self, ui: &mut Ui, at: Pos2, width: f32) -> f32 {
        let connected = self.connected();
        let reading = self.issues.cache.reading();
        let filters = self.issues.cache.filters();
        let trackers = self.tracker_choices();
        let chosen = trackers.iter().find(|item| item.checked == Some(true));
        let chosen = chosen.map_or("All".to_owned(), |item| item.label.clone());
        let named = format!("Filter by tracker: {chosen}");
        let count = filters.count();
        let filters = match count {
            0 => "Filters".to_owned(),
            count => format!("Filters, {count} set"),
        };
        let tool = |id, icon, label, name| Tool {
            id,
            icon,
            label,
            name,
            count: 0,
            enabled: true,
        };
        let short = pluto_core::forge::one_line(&chosen);
        let mut tools = vec![
            tool("sort", "arrow-down-up", "Sort", "Sort issues"),
            Tool {
                count,
                ..tool("filters", "list-filter", "Filters", &filters)
            },
        ];
        if trackers.len() > 1 {
            tools.push(tool("tracker", "globe", &short, &named));
        }
        tools.push(Tool {
            enabled: connected && !reading,
            ..tool("refresh", "refresh-cw", "", "Refresh issues")
        });
        if self.writes_issues() {
            tools.push(tool("new", "plus", "New issue", "New issue"));
        }

        const GAP: f32 = 8.0;
        let widths: Vec<f32> = tools.iter().map(|tool| tool.width(ui)).collect();
        let taken: f32 = widths.iter().sum::<f32>() + GAP * widths.len() as f32;
        let size = Vec2::new(width, Tool::HEIGHT);
        let beside = width >= ONE_LINE && width - taken >= 192.0;
        let own = if beside { width - taken } else { width };
        self.issues_search(ui, Rect::from_min_size(at, Vec2::new(own, Tool::HEIGHT)));
        let mut line = match beside {
            true => Rect::from_min_size(at + Vec2::new(own + GAP, 0.0), size),
            false => Rect::from_min_size(at + Vec2::new(0.0, Tool::HEIGHT + GAP), size),
        };
        let right = at.x + width;
        let mut pressed = None;
        for (tool, own) in tools.iter().zip(widths) {
            if line.left() + own > right && line.left() > at.x {
                line = Rect::from_min_size(
                    Pos2::new(at.x, line.top() + Tool::HEIGHT + GAP),
                    line.size(),
                );
            }
            let own = own.min(width);
            let place = Rect::from_min_size(line.min, Vec2::new(own, Tool::HEIGHT));
            line.min.x += own + GAP;
            let response = tool.show(ui, place);
            if tool.enabled && response.clicked() && !held(ui) {
                pressed = Some((tool.id.to_owned(), place, response.id));
            }
        }
        let bottom = line.top() + Tool::HEIGHT;
        if let Some((tool, place, id)) = pressed {
            self.issue_tool(&tool, place, id);
        }
        bottom
    }

    fn issue_tool(&mut self, tool: &str, place: Rect, id: egui::Id) {
        let under = Pos2::new(place.right(), place.bottom() + 4.0);
        // A second press of what opened a menu closes it.
        self.issues.menu = match (tool, self.issues.menu.take()) {
            ("sort", Some(Open::Sort(_)))
            | ("tracker", Some(Open::Tracker(_)))
            | ("filters", Some(Open::Filters(_))) => None,
            ("sort", _) => Some(Open::Sort(Menu::under(under))),
            ("tracker", _) => Some(Open::Tracker(Menu::under(under))),
            ("filters", _) => Some(Open::Filters(Box::new(FiltersMenu::under(place, id)))),
            ("new", _) => {
                self.write_new_issue(Some(id));
                None
            }
            _ => {
                self.refresh_issues();
                None
            }
        };
    }

    /// The field that searches the issues: once typing pauses, or on Enter.
    fn issues_search(&mut self, ui: &mut Ui, rect: Rect) {
        let id = ui.id().with("issues-search");
        let focused = ui.memory(|memory| memory.has_focus(id));
        let round = CornerRadius::same(8);
        let border = match focused {
            true => Stroke::new(2.0, theme::primary()),
            false => Stroke::new(1.0, theme::input()),
        };
        let fill = theme::control_surface();
        ui.painter()
            .rect(rect, round, fill, border, StrokeKind::Inside);
        let muted = theme::muted_foreground();
        let icon = Rect::from_min_size(
            Pos2::new(rect.left() + 10.0, rect.center().y - 8.0),
            Vec2::splat(16.0),
        );
        paint_icon(ui, "search", icon, muted);
        let mut room = Rect::from_min_max(
            Pos2::new(icon.right() + 8.0, rect.top() + 6.0),
            Pos2::new(rect.right() - 10.0, rect.bottom() - 6.0),
        );
        let mut cleared = false;
        if !self.issues.query.is_empty() {
            let place = Rect::from_min_size(
                Pos2::new(rect.right() - 28.0, rect.center().y - 12.0),
                Vec2::splat(24.0),
            );
            room.max.x = place.left() - 4.0;
            let clear = "issues-search-clear";
            let button = widgets::icon_button(ui, place, clear, "x", 14.0, muted, "Clear search");
            show_focus(ui, &button, place, 6);
            cleared = button.clicked();
        }
        let regular = font(14.0, Weight::Regular);
        let mut field = ui.new_child(UiBuilder::new().max_rect(room));
        let edit = egui::TextEdit::singleline(&mut self.issues.query)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(regular.clone())
            .text_color(theme::foreground())
            .desired_width(room.width());
        let edit = field.add(edit);
        let edit = widgets::placeholder(&field, edit, room, "Search issues", regular);
        widgets::name_field(&edit, "Search issues");
        if edit.changed() {
            self.issues.typed = Some(Instant::now());
        }
        let left = edit.lost_focus();
        if left {
            // egui leaves the field for either key: Enter goes on in it, Escape empties it first.
            let pressed = |key| ui.input(|input| input.key_pressed(key));
            cleared |= pressed(Key::Escape) && !self.issues.query.is_empty();
            if pressed(Key::Enter) {
                edit.request_focus();
            }
        }
        if cleared {
            self.issues.query.clear();
            self.search_issues();
            edit.request_focus();
        } else if left && self.issues.typed.is_some() {
            self.search_issues();
        }
    }

    /// Searches what was typed, once the pause is over. To be called once a frame.
    fn pause_search(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(typed) = self.issues.typed else {
            return;
        };
        match PAUSE.checked_sub(now.saturating_duration_since(typed)) {
            Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
            _ => self.search_issues(),
        }
    }

    /// The trackers that the list can be narrowed to, "All" first; that one alone when there is
    /// only one tracker.
    fn tracker_choices(&self) -> Vec<Item> {
        let own = self.issues.cache.filters().host.as_deref();
        let mut items = vec![Item {
            checked: Some(own.is_none()),
            ..Item::new("", "All")
        }];
        let trackers = self.issues.cache.trackers();
        let is = |host: &str| own.is_some_and(|own| own.eq_ignore_ascii_case(host));
        let mut listed = false;
        for tracker in trackers {
            let name = tracker_name(&tracker.kind);
            let label = match name.eq_ignore_ascii_case(&tracker.host) {
                true => name,
                false => format!("{name} ({})", tracker.host),
            };
            listed |= is(&tracker.host);
            items.push(Item {
                checked: Some(is(&tracker.host)),
                disabled: !tracker.configured,
                detail: (!tracker.configured).then(|| "Unavailable".to_owned()),
                tooltip: tracker.detail.clone().filter(|_| !tracker.configured),
                ..Item::new(tracker.host.clone(), label)
            });
        }
        // The one that is remembered, though no project is on it any more.
        if let Some(own) = own.filter(|_| !listed) {
            items.push(Item {
                checked: Some(true),
                ..Item::new(own, own)
            });
        }
        if items.len() == 2 && own.is_none() {
            items.pop();
        }
        items
    }

    /// The menu that is open over the list.
    fn issues_menu(&mut self, ui: &mut Ui) {
        let Some(open) = self.issues.menu.take() else {
            return;
        };
        let mut filters = self.issues.cache.filters().clone();
        match open {
            Open::Sort(mut menu) => {
                let mut items = SORTS.map(|(sort, words)| Item {
                    checked: Some(sort == filters.sort),
                    ..Item::new(sort.word(), words)
                });
                match menu.show(ui, &mut items) {
                    Chosen::Nothing => self.issues.menu = Some(Open::Sort(menu)),
                    Chosen::Closed => {}
                    Chosen::Item(sort) => {
                        filters.sort = Sort::of(&sort);
                        self.narrow_issues(filters);
                    }
                }
            }
            Open::Tracker(mut menu) => match menu.show(ui, &mut self.tracker_choices()) {
                Chosen::Nothing => self.issues.menu = Some(Open::Tracker(menu)),
                Chosen::Closed => {}
                Chosen::Item(host) => {
                    filters.host = Some(host).filter(|host| !host.is_empty());
                    self.narrow_issues(filters);
                }
            },
            Open::Filters(mut menu) => {
                let shown = menu.show(ui, &self.issues.cache, &self.state.projects);
                match shown {
                    Some(Filtered::Closed) => return,
                    Some(Filtered::By(filters)) => self.narrow_issues(*filters),
                    Some(Filtered::Nothing) | None => {}
                }
                self.issues.menu = Some(Open::Filters(menu));
            }
        }
    }

    /// The issues, or why there are none, in `place`, which is all that is left of the view;
    /// returns their bottom.
    fn issues_list(&mut self, ui: &mut Ui, place: Rect) -> f32 {
        let connected = self.connected();
        let filters = self.issues.cache.filters();
        if filters.hides_all(&self.state.projects) {
            let blank = Blank {
                icon: "circle-dot",
                title: "Every project is hidden",
                text: "The filters leave all of them out.",
                buttons: &["Show all projects"],
            };
            if blank.show(ui, place).is_some() {
                let shown = Filters {
                    hidden: Vec::new(),
                    ..filters.clone()
                };
                self.narrow_issues(shown);
            }
            return place.bottom();
        }
        let failure = self.issues.cache.list_failure().cloned();
        if !self.issues.cache.has_list() {
            let why = match &failure {
                _ if !connected => "The server is not connected.",
                Some(failure) => failure.words(),
                None => return ghost(ui, place),
            };
            let again = connected && failure != Some(Failure::OldServer);
            let blank = Blank {
                icon: "circle-dot",
                title: "Could not load issues",
                text: why,
                buttons: if again { &["Retry"] } else { &[] },
            };
            if blank.show(ui, place).is_some() {
                self.refresh_issues();
            }
            return place.bottom();
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(
            place.min,
            Vec2::new(place.width(), f32::INFINITY),
        )));
        let ui = &mut child;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        self.list_may_be_old(ui, connected, failure.as_ref());
        let (groups, unread) = self.issues.cache.groups(&self.state.projects);
        match &groups[..] {
            [] => return self.no_tracker(ui, place),
            [failures] if failures.tracker.kind.is_empty() => {
                troubles(ui, failures);
                return self.no_tracker(ui, place);
            }
            _ => {}
        }
        for (index, group) in groups.iter().enumerate() {
            if index > 0 {
                ui.add_space(24.0);
            }
            self.issue_group(ui, group, groups.len() > 1);
        }
        if unread > 0 {
            ui.add_space(16.0);
            let words = format!(
                "{} came that this version cannot read.",
                counted(unread as u64, "issue")
            );
            said(ui, &words, 12.0, theme::muted_foreground());
        }
        ui.cursor().top()
    }

    /// What was read stays, and the page says that it may be old.
    fn list_may_be_old(&mut self, ui: &mut Ui, connected: bool, failure: Option<&Failure>) {
        let (icon, text) = match (connected, failure) {
            (false, _) => (
                "wifi-off",
                "Not connected. This list may be old.".to_owned(),
            ),
            (true, Some(why)) => (
                "triangle-alert",
                format!("{} Showing the issues that loaded.", why.words()),
            ),
            (true, None) => return,
        };
        let notice = Notice {
            icon,
            color: AMBER,
            text: &text,
            button: connected.then_some("Retry"),
        };
        let (id, width) = (ui.id().with("issues-old"), ui.available_width());
        if notice.show(ui, id, width) {
            self.refresh_issues();
        }
        ui.add_space(16.0);
    }

    fn no_tracker(&mut self, ui: &mut Ui, place: Rect) -> f32 {
        let filters = self.issues.cache.filters();
        let elsewhere = filters.host.is_some() && !self.issues.cache.trackers().is_empty();
        let blank = Blank {
            icon: "circle-dot",
            title: "No trackers to read",
            text: match elsewhere {
                true => "No project is on the tracker that the list is narrowed to.",
                false => "Add a project whose remote is on GitHub, GitLab or Forgejo.",
            },
            buttons: match elsewhere {
                true => &["Show all trackers"],
                false => &[],
            },
        };
        // What is above it may be longer than the view.
        let top = ui.cursor().min;
        let end = place.bottom().max(top.y + EMPTY);
        let rest = Rect::from_min_max(top, Pos2::new(place.right(), end));
        if blank.show(ui, rest).is_some() {
            let every = Filters {
                host: None,
                ..filters.clone()
            };
            self.narrow_issues(every);
        }
        end
    }

    /// The issues of one tracker, from the cursor on.
    fn issue_group(&mut self, ui: &mut Ui, group: &Group, several: bool) {
        let muted = theme::muted_foreground();
        let width = ui.available_width();
        let tracker = &group.tracker;
        let name = tracker_name(&tracker.kind);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
        let mut line = Line::new(rect.shrink2(Vec2::new(12.0, 0.0)));
        line.icon(ui, tracker_icon(&tracker.kind), 14.0, muted, 6.0);
        line.text(ui, &name, font(12.0, Weight::Medium), muted, 4.0);
        let mut about = String::new();
        if !tracker.host.is_empty() && !name.eq_ignore_ascii_case(&tracker.host) {
            about.push_str(&format!("· {} ", tracker.host));
        }
        if tracker.projects > 0 {
            about.push_str(&format!("· {}", counted(tracker.projects, "project")));
        }
        line.text(
            ui,
            about.trim_end(),
            font(12.0, Weight::Regular),
            muted,
            0.0,
        );
        ui.add_space(6.0);
        if !tracker.configured {
            let why = tracker.detail.as_deref();
            let why = why.unwrap_or("This tracker cannot be read right now.");
            said(ui, why, 14.0, muted);
        }
        troubles(ui, group);
        if tracker.configured && group.rows.is_empty() && group.troubles.is_empty() {
            let filters = self.issues.cache.filters();
            let none = match filters.query.is_empty() {
                true => "No issues under these filters.",
                false => "Nothing matches that.",
            };
            said(ui, none, 14.0, muted);
        }
        let shows = Beside {
            tracker: several,
            scope: group.scopes,
        };
        let id = ui.id();
        let key = |issue: &Summary| {
            let of = &issue.reference;
            id.with(("issue-row", &of.project, &of.tracker, &of.scope, &of.key))
        };
        in_view::column(
            ui,
            group.rows.len(),
            |row| key(&group.rows[row]),
            |_| Guess {
                height: ROW + 1.0,
                stops: true,
            },
            |ui, row| {
                let issue = &group.rows[row];
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ROW), Sense::hover());
                let id = key(issue).with("open");
                if let Some(intent) = self.issue_row(ui, rect, id, issue, shows) {
                    match intent {
                        OpenIntent::Primary => self.open_issue_beside(ui, issue, id),
                        OpenIntent::Alternate => self.browse(issue.url()),
                    }
                }
                // The line between two rows.
                ui.add_space(1.0);
                if row + 1 < group.rows.len() {
                    let line = Stroke::new(1.0, theme::alpha(theme::border(), 0.6));
                    ui.painter()
                        .hline(rect.x_range(), rect.bottom() + 0.5, line);
                }
            },
        );
        self.more_issues(ui, group);
    }

    /// The next issues of a tracker, on a press.
    fn more_issues(&mut self, ui: &mut Ui, group: &Group) {
        if !group.more {
            return;
        }
        let host = &group.tracker.host;
        if let Some(why) = &group.failure {
            ui.add_space(4.0);
            said(ui, why, 12.0, theme::error_foreground());
        }
        ui.add_space(8.0);
        let cache = &self.issues.cache;
        let own = cache.loading().is_some_and(|loading| loading == host);
        let free = cache.loading().is_none() && !cache.reading() && self.connected();
        let more = Act {
            id: ui.id().with(("more-issues", host)),
            icon: None,
            label: match (own, &group.failure) {
                (true, _) => "Loading\u{2026}",
                (false, None) => "Load more",
                (false, Some(_)) => "Retry",
            },
            or: "Load more",
            enabled: free,
        };
        let width = ui.available_width();
        let pressed = acts(ui, width, Align::Min, &[more]);
        if pressed.iter().any(|button| button.now) {
            let now = Instant::now();
            let projects = &self.state.projects;
            let request = self.issues.cache.load_more(host, projects, now);
            self.ask_of_issues(request);
        }
    }

    /// One issue (`IssueRow`); how it was clicked.
    fn issue_row(
        &self,
        ui: &Ui,
        rect: Rect,
        id: egui::Id,
        issue: &Summary,
        shows: Beside,
    ) -> Option<OpenIntent> {
        let response = ui.interact(rect, id, Sense::click());
        let name = format!(
            "{} {}, {}",
            issue.display_key, issue.title, issue.state.name
        );
        widgets::name_button(&response, &name);
        show_focus(ui, &response, rect, 6);
        let beside = self.issues.panel && self.issues.form.is_none();
        let opened = self.issues.opened.as_ref().filter(|_| beside);
        let selected = opened.is_some_and(|opened| opened.reference == issue.reference);
        if response.hovered() || selected {
            let shade = theme::alpha(theme::accent(), if selected { 1.0 } else { 0.6 });
            ui.painter().rect_filled(rect, CornerRadius::same(6), shade);
        }
        let inner = rect.shrink2(Vec2::new(12.0, 10.0));
        let (icon, tone) = state_glyph(issue.state.standing());
        let at = Pos2::new(inner.left(), inner.top() + 2.0);
        let glyph = Rect::from_min_size(at, Vec2::splat(16.0));
        paint_icon(ui, icon, glyph, tone);

        let of = &issue.reference;
        let mut lines = Lines::of(issue);
        lines.tracker = shows.tracker.then_some(of.tracker.as_str());
        lines.scope = shows.scope.then_some(of.scope.as_str());
        if rect.width() < LABELLED {
            lines = lines.without_labels();
        }
        let text = Rect::from_min_max(Pos2::new(glyph.right() + 8.0, inner.top()), inner.max);
        lines.show(ui, id, text, self.now);
        open_intent(ui, &response)
    }
}

/// The projects of a group that could not be read, and why.
fn troubles(ui: &mut Ui, group: &Group) {
    for trouble in &group.troubles {
        let words = match trouble.title.is_empty() {
            true => trouble.message.clone(),
            false => format!("{}: {}", trouble.title, trouble.message),
        };
        said(ui, &words, 12.0, theme::error_foreground());
    }
}

/// Words of the list's, in the column at the cursor.
fn said(ui: &mut Ui, words: &str, size: f32, color: Color32) {
    let at = ui.cursor().min + Vec2::new(12.0, 0.0);
    let width = ui.available_width();
    let height = wrapped(ui, at, words, size, color, width - 24.0);
    ui.allocate_exact_size(Vec2::new(width, height + 4.0), Sense::hover());
}

/// What stands for a list that is read for the first time; returns its bottom.
fn ghost(ui: &mut Ui, place: Rect) -> f32 {
    const WIDTHS: [(f32, f32); 6] = [
        (0.6, 0.4),
        (0.4, 0.33),
        (0.5, 0.4),
        (0.66, 0.25),
        (0.4, 0.33),
        (0.6, 0.4),
    ];
    let color = theme::alpha(theme::muted_foreground(), 0.15);
    let round = CornerRadius::same(4);
    let mut y = place.top();
    for (title, meta) in WIDTHS {
        let left = place.left() + 12.0;
        let dot = Pos2::new(left + 8.0, y + 21.0);
        ui.painter().circle_filled(dot, 8.0, color);
        let room = place.width() - 24.0 - 24.0;
        for (top, share, height) in [(13.0, title, 14.0), (33.0, meta, 11.0)] {
            let at = Pos2::new(left + 24.0, y + top);
            let bar = Rect::from_min_size(at, Vec2::new(room * share, height));
            ui.painter().rect_filled(bar, round, color);
        }
        y += ROW + 1.0;
    }
    // What a screen reader says of the bars.
    let whole = Rect::from_min_max(place.min, Pos2::new(place.right(), y));
    let named = ui.interact(whole, ui.id().with("issues-loading"), Sense::hover());
    let label = egui::WidgetType::Label;
    named.widget_info(|| egui::WidgetInfo::labeled(label, true, "Loading issues…"));
    y
}
