//! The Pull requests page (`routes/_chat.pull-requests.tsx`,
//! `PullRequestRow.tsx`, `PullRequestListRow.tsx`, `PullRequestListEmptyState.tsx`,
//! `PullRequestGhosts.tsx`,
//! `pullRequestList.logic.ts`, `pullRequestPresentation.tsx`).
//!
//! Ported: the toolbar (sort, refresh), the
//! `pullRequests.list` listing grouped by involvement and sorted like
//! upstream, the rows (state and conflict glyphs, number, title, checks and
//! review verdict, line counts, author, repository, labels, update time), the
//! loading ghost and the empty and error states, and the panel beside the list
//! where a pull request is read (`tab`, `view`, `code`, `artifacts`) and acted on
//! (`actions`, `words`, `remarks`, `stack`, `asking`, `writing`).
//!
//! What is read of pull requests, here and everywhere they show, is in one
//! `Cache`, but for what they change, which comes over HTTP (`fetching`) and
//! is in one `Shelf`; what is done to them goes through one `Writes`.
//!
//! Not ported: line-count backfill (`pullRequests.listStats`),
//! paging past the first 99 rows per repository, avatars (initials are shown)
//! and the condensed topbar.
mod actions;
mod artifacts;
mod asking;
mod code;
mod fetching;
mod glyphs;
mod keys;
mod remarks;
mod stack;
mod summary;
mod tab;
#[cfg(test)]
mod tests;
mod threads;
mod timeline;
mod view;
mod words;
mod writing;

use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::access::Grants;
use pluto_core::forge::{Label, Person, one_line};
use pluto_core::pull_requests::cache::{Cache, LISTED};
use pluto_core::pull_requests::changes::{Of, Shelf};
use pluto_core::pull_requests::rights::Method;
use pluto_core::pull_requests::writes::Writes;
use pluto_core::pull_requests::{Failure, Reference, Standing};
use serde_json::Value;

use crate::app::{App, Page};
use crate::theme::{self, Weight, font};
use crate::ui::context_menu::{self, Item};
use crate::ui::forge::{AMBER, Drafts, Notice, label, label_width};
use crate::ui::in_view::{self, Guess};
use crate::ui::settings_parts::show_focus;
use crate::ui::thread_pane::{OpenIntent, open_intent};
use crate::ui::widgets;

pub(crate) use glyphs::state_glyph;
pub(crate) use tab::Opened;

const DESTRUCTIVE: Color32 = Color32::from_rgb(251, 65, 74);
/// Narrower than this, the panel covers the list.
const BESIDE: f32 = 720.0;
/// How high a row of the list is.
const ROW: f32 = 56.0;

/// `SORT_OPTIONS`.
const SORTS: [(&str, &str, &str); 7] = [
    ("ready", "Merge readiness", "list-checks"),
    ("blocked", "Blocked on me", "user-lock"),
    ("updated", "Recently updated", "clock"),
    ("newest", "Newest shown", "calendar-arrow-down"),
    ("oldest", "Oldest shown", "calendar-arrow-up"),
    ("largest", "Largest shown", "maximize-2"),
    ("smallest", "Smallest shown", "minimize-2"),
];

/// A pull request of the list, and what its row needs of it at each frame.
struct Listed {
    entry: Value,
    reference: Option<Reference>,
    standing: Standing,
    title: String,
    login: String,
    /// Its first label, and what the chip says of them all.
    label: Option<(Label, String)>,
}

impl Listed {
    fn of(entry: Value) -> Self {
        let labels = Label::read_all(&entry["labels"]);
        let author = Person::read(&entry["author"]);
        Self {
            reference: Reference::of(&entry, None),
            standing: Standing::of(&entry),
            // A title of a megabyte is still one line, without what would not show.
            title: one_line(str_field(&entry, "title")),
            login: author.map_or("ghost".to_owned(), |author| author.login),
            label: labels.first().map(|first| {
                let words = match labels.len() {
                    1 => first.name.clone(),
                    all => format!("{} +{}", first.name, all - 1),
                };
                (first.clone(), words)
            }),
            entry,
        }
    }
}

/// The list, grouped and sorted.
struct Grouped {
    of: Arc<Value>,
    sort: &'static str,
    groups: Arc<Vec<Group<Listed>>>,
}

/// What is known of pull requests, and how they are being read.
pub struct PullRequestsState {
    sort: &'static str,
    menu: Option<context_menu::State>,
    /// What was read of them, for every place that shows one.
    pub(crate) cache: Cache,
    /// What they change, the pages of it that are on their way, and which one shows.
    changes: Shelf,
    fetches: Vec<fetching::Fetch>,
    showing: Option<Of>,
    /// The reader asked for the one that shows again.
    read_again: bool,
    /// The tree of the files changed is open, and the files for tests are left out.
    tree: bool,
    hide_tests: bool,
    grouped: Option<Grouped>,
    /// The one beside the list, and whether its panel is open.
    pub(crate) opened: Option<Opened>,
    pub(crate) panel: bool,
    /// How each was being read, the last one first.
    views: Vec<(Reference, view::View)>,
    /// What was sent to the forges and what came of it.
    writes: Writes,
    /// What was typed and not sent.
    drafts: Drafts,
    /// Where the words of each write on its way are kept, on the server that it was sent by: the
    /// application may have another one once it is over.
    sending: Vec<(Reference, String)>,
    /// What is asked before it is sent.
    asking: Option<asking::Asking>,
    /// How the last merge was made.
    method: Option<Method>,
    /// What this connection may do, once the server said.
    grants: Option<Grants>,
    /// The page the last frame drew, whose the next keys are, and whether the pointer was last
    /// pressed in it.
    reading: Option<keys::Reading>,
    pressed: bool,
    /// The server was asked to tell what changes, of the threads' links too.
    following: bool,
    following_links: bool,
    /// The connection was lost since.
    lost: bool,
    /// What would have opened in the browser.
    #[cfg(test)]
    pub(crate) browsed: Vec<String>,
}

impl Default for PullRequestsState {
    fn default() -> Self {
        Self {
            sort: "ready",
            menu: None,
            cache: Cache::default(),
            changes: Shelf::default(),
            fetches: Vec::new(),
            showing: None,
            read_again: false,
            tree: false,
            hide_tests: false,
            grouped: None,
            opened: None,
            panel: false,
            views: Vec::new(),
            writes: Writes::default(),
            drafts: Drafts::default(),
            sending: Vec::new(),
            asking: None,
            method: None,
            grants: None,
            reading: None,
            pressed: false,
            following: false,
            following_links: false,
            lost: false,
            #[cfg(test)]
            browsed: Vec::new(),
        }
    }
}

impl PullRequestsState {
    /// The list in its groups, worked out once for each answer and each order.
    fn groups(&mut self, list: &Arc<Value>) -> Arc<Vec<Group<Listed>>> {
        if let Some(grouped) = &self.grouped
            && Arc::ptr_eq(&grouped.of, list)
            && grouped.sort == self.sort
        {
            return grouped.groups.clone();
        }
        let entries = list["entries"].as_array().into_iter().flatten();
        let mut groups = group_entries(entries.cloned().collect(), &list["viewers"]);
        sort_groups(&mut groups, self.sort);
        let groups = groups.into_iter().map(|group| Group {
            key: group.key,
            label: group.label,
            entries: group.entries.into_iter().map(Listed::of).collect(),
        });
        let groups = Arc::new(groups.collect::<Vec<_>>());
        self.grouped = Some(Grouped {
            of: list.clone(),
            sort: self.sort,
            groups: groups.clone(),
        });
        groups
    }
}

/// Why something could not be read, in words.
fn reason(failure: &Failure) -> String {
    match failure {
        Failure::NotFound => {
            "The host has nothing under this number that this account can see.".to_owned()
        }
        Failure::Unsupported => {
            "Pull requests cannot be read for this project's host yet.".to_owned()
        }
        Failure::OldServer => {
            "This server is older and cannot read it. Update it first.".to_owned()
        }
        Failure::NotSetUp(said) | Failure::NoProject(said) | Failure::Other(said) => said.clone(),
    }
}

fn str_field<'a>(entry: &'a Value, key: &str) -> &'a str {
    entry[key].as_str().unwrap_or_default()
}

fn lines(entry: &Value) -> i64 {
    entry["additions"].as_i64().unwrap_or(0) + entry["deletions"].as_i64().unwrap_or(0)
}

fn viewer_of<'a>(entry: &Value, viewers: &'a Value) -> Option<&'a str> {
    viewers[str_field(entry, "host")].as_str()
}

fn authored(entry: &Value, viewers: &Value) -> bool {
    viewer_of(entry, viewers).is_some_and(|viewer| {
        entry["author"]["login"]
            .as_str()
            .is_some_and(|login| login.eq_ignore_ascii_case(viewer.trim()))
    })
}

/// One involvement group (`groupPullRequestsByInvolvement`).
struct Group<E = Value> {
    key: &'static str,
    label: &'static str,
    entries: Vec<E>,
}

fn group_entries(entries: Vec<Value>, viewers: &Value) -> Vec<Group> {
    let mut authored_entries = Vec::new();
    let mut requested = Vec::new();
    let mut others = Vec::new();
    for entry in entries {
        if authored(&entry, viewers) {
            authored_entries.push(entry);
        } else if entry["viewerReviewRequested"] == true {
            requested.push(entry);
        } else {
            others.push(entry);
        }
    }
    [
        ("authored", "Authored", authored_entries),
        ("reviewRequested", "Review requested", requested),
        ("others", "Others", others),
    ]
    .into_iter()
    .filter(|(_, _, entries)| !entries.is_empty())
    .map(|(key, label, entries)| Group {
        key,
        label,
        entries,
    })
    .collect()
}

/// `sortPullRequestGroups` (the listing arrives newest update first).
fn sort_groups(groups: &mut [Group], sort: &str) {
    let updated = |e: &Value| str_field(e, "updatedAt").to_owned();
    let created = |e: &Value| str_field(e, "createdAt").to_owned();
    let measured = |e: &Value| lines(e) > 0;
    for group in groups.iter_mut() {
        let entries = &mut group.entries;
        match sort {
            "ready" => {
                let tier = |e: &Value| {
                    if e["mergeability"] == "conflicting" {
                        4
                    } else if e["state"] != "open" {
                        3
                    } else if e["isDraft"] == true {
                        2
                    } else if e["checksState"] == "passing" && e["reviewDecision"] == "approved" {
                        0
                    } else if e["checksState"] == "passing" {
                        1
                    } else {
                        2
                    }
                };
                entries.sort_by(|a, b| {
                    tier(a)
                        .cmp(&tier(b))
                        .then(measured(b).cmp(&measured(a)))
                        .then(lines(a).cmp(&lines(b)))
                        .then(updated(b).cmp(&updated(a)))
                });
            }
            "blocked" => {
                let role = match group.key {
                    "others" => "all",
                    "authored" => "authored",
                    _ => "reviewing",
                };
                let tier = |e: &Value| -> i32 {
                    if role == "authored" {
                        if e["state"] != "open" {
                            6
                        } else if e["mergeability"] == "conflicting" {
                            0
                        } else if e["reviewDecision"] == "changes-requested" {
                            1
                        } else if e["checksState"] == "failing" {
                            2
                        } else if e["isDraft"] == true {
                            3
                        } else if e["checksState"] == "passing" && e["reviewDecision"] == "approved"
                        {
                            5
                        } else {
                            4
                        }
                    } else {
                        i32::from(e["state"] != "open")
                    }
                };
                if role != "all" {
                    entries.sort_by(|a, b| tier(a).cmp(&tier(b)).then(updated(b).cmp(&updated(a))));
                }
            }
            "newest" | "oldest" => entries.sort_by(|a, b| {
                let order = created(a).cmp(&created(b));
                let order = if sort == "newest" {
                    order.reverse()
                } else {
                    order
                };
                order.then(updated(b).cmp(&updated(a)))
            }),
            "largest" | "smallest" => entries.sort_by(|a, b| {
                let order = lines(a).cmp(&lines(b));
                measured(b)
                    .cmp(&measured(a))
                    .then(if sort == "largest" {
                        order.reverse()
                    } else {
                        order
                    })
                    .then(updated(b).cmp(&updated(a)))
            }),
            _ => {}
        }
    }
}

/// Text balanced over as few lines as `max_width` allows (`text-balance`).
fn balanced_lines(ui: &Ui, text: &str, font: egui::FontId, max_width: f32) -> Vec<String> {
    let wrap = |width: f32| -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for word in text.split(' ') {
            match lines.last_mut() {
                Some(line)
                    if widgets::text_width(ui, &format!("{line} {word}"), font.clone())
                        <= width =>
                {
                    line.push(' ');
                    line.push_str(word);
                }
                _ => lines.push(word.to_owned()),
            }
        }
        lines
    };
    let lines = wrap(max_width);
    if lines.len() < 2 {
        return lines;
    }
    let (mut low, mut high) = (0.0f32, max_width);
    while high - low > 1.0 {
        let middle = (low + high) / 2.0;
        if wrap(middle).len() > lines.len() {
            low = middle;
        } else {
            high = middle;
        }
    }
    wrap(high)
}

/// An outline button (`size="sm"` 28 tall, or the default 32) with an
/// optional leading icon; returns its response.
fn outline_button(
    ui: &Ui,
    rect: Rect,
    id: &str,
    icon: Option<(&str, f32)>,
    label: &str,
    large: bool,
) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(("pr-button", id)), Sense::click());
    widgets::name_button(&response, label);
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        if response.hovered() {
            theme::overlay(0.05)
        } else {
            theme::control_surface()
        },
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    let pad = if large { 10.0 } else { 8.0 };
    let mut x = rect.left() + pad;
    if let Some((icon, size)) = icon {
        theme::paint_icon(
            ui,
            icon,
            Rect::from_min_size(
                Pos2::new(x, rect.center().y - size / 2.0),
                Vec2::splat(size),
            ),
            size,
            theme::muted_foreground(),
        );
        x += size + 6.0;
    }
    if !label.is_empty() {
        widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(x, rect.top()), rect.max),
            label,
            font(14.0, Weight::Medium),
            theme::foreground(),
        );
    }
    response
}

/// Width of `outline_button`: padding, icon and gap, label.
fn outline_width(ui: &Ui, icon: Option<f32>, label: &str, large: bool) -> f32 {
    let pad = if large { 10.0 } else { 8.0 };
    let label_width = if label.is_empty() {
        0.0
    } else {
        widgets::text_width(ui, label, font(14.0, Weight::Medium))
    };
    let icon_width = icon.map_or(0.0, |size| size + if label.is_empty() { 0.0 } else { 6.0 });
    (pad + icon_width + label_width + pad + 2.0).round()
}

impl App {
    pub(crate) fn open_pull_requests(&mut self) {
        self.page = Some(Page::PullRequests);
        self.open_menu = None;
    }

    fn refresh_pull_requests(&mut self) {
        if self.connected() {
            let request = self.prs.cache.refresh_list(Instant::now());
            self.ask_of_pull_requests(request);
        }
    }

    /// The page in the workspace area: the list, and beside it the pull request that is read.
    pub(crate) fn pull_requests_page(&mut self, ui: &mut Ui, rect: Rect) {
        let opened = self.prs.opened.clone().filter(|_| self.prs.panel);
        let Some(opened) = opened else {
            self.pull_requests_beside(ui, rect);
            return;
        };
        let mut panel = rect;
        if rect.width() >= BESIDE {
            let widest = (rect.width() - 360.0).max(360.0);
            self.panel_width = self.panel_width.clamp(360.0, widest);
            panel.min.x = rect.right() - self.panel_width;
            let list = Rect::from_min_max(rect.min, Pos2::new(panel.left(), rect.bottom()));
            self.pull_requests_beside(ui, list);
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(panel));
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
        self.pull_request_surface(&mut child, body, &opened, true);
    }

    fn pull_requests_beside(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, theme::background());
        widgets::text_in(
            ui,
            Rect::from_min_size(
                Pos2::new(self.titlebar_left(rect), 16.0),
                Vec2::new(300.0, 20.0),
            ),
            "Pull Requests",
            font(14.0, Weight::Medium),
            theme::foreground(),
        );
        let panel = Rect::from_min_size(Pos2::new(rect.right() - 41.0, 12.0), Vec2::splat(28.0));
        if !self.prs.panel {
            let tooltip = match &self.prs.opened {
                Some(opened) => format!("Open {}", opened.label()),
                None => "Select a pull request first".to_owned(),
            };
            let muted = theme::muted_foreground();
            let id = "pr-right-panel";
            let button = widgets::icon_button(ui, panel, id, "panel-right", 16.0, muted, &tooltip);
            if button.clicked() && self.prs.opened.is_some() {
                self.prs.panel = true;
            }
        }

        let body = Rect::from_min_max(Pos2::new(rect.left(), theme::TOPBAR_HEIGHT), rect.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        let area = egui::ScrollArea::vertical()
            .id_salt("pull-requests")
            .auto_shrink([false, false]);
        let shown = area.show(&mut child, |ui| {
            in_view::follow(ui, |ui| {
                // `scrollbar-gutter-both`, then the expanded container (`max-w-6xl px-6`).
                let width = (body.width() - 32.0).min(1152.0) - 48.0;
                let left = body.center().x - width / 2.0;
                let top = ui.max_rect().top() + 24.0;
                self.pull_requests_toolbar(ui, left, top, width);
                let list_top = top + 34.0 + 17.0;
                let min_bottom = body.bottom() - 48.0 + (ui.max_rect().top() - body.top());
                let bottom = self.pull_requests_list(ui, left, list_top, width, min_bottom);
                ui.allocate_rect(
                    Rect::from_min_max(
                        Pos2::new(left, ui.max_rect().top()),
                        Pos2::new(left + width, bottom + 48.0),
                    ),
                    Sense::hover(),
                );
            });
        });
        in_view::keep_in_place(ui.ctx(), shown.id);
        self.sort_menu(ui);
    }

    fn pull_requests_toolbar(&mut self, ui: &mut Ui, left: f32, top: f32, width: f32) {
        let right = left + width;
        let refresh = Rect::from_min_size(Pos2::new(right - 32.0, top + 1.0), Vec2::splat(32.0));
        let again = outline_button(ui, refresh, "refresh", Some(("refresh-cw", 16.0)), "", true);
        widgets::name_button(&again, "Refresh pull requests");
        if again.on_hover_text("Refresh pull requests").clicked() {
            self.refresh_pull_requests();
        }
        let w = outline_width(ui, Some(16.0), "Sort", true);
        let rect = Rect::from_min_size(
            Pos2::new(refresh.left() - 8.0 - w, top + 1.0),
            Vec2::new(w, 32.0),
        );
        if outline_button(
            ui,
            rect,
            "sort",
            Some(("arrow-down-up", 16.0)),
            "Sort",
            true,
        )
        .clicked()
        {
            self.prs.menu = if self.prs.menu.is_some() {
                None
            } else {
                Some(context_menu::State::dropdown(Pos2::new(
                    rect.left(),
                    rect.bottom() + 4.0,
                )))
            };
        }
    }

    /// The listing, or its loading, empty or error state; returns its bottom.
    fn pull_requests_list(
        &mut self,
        ui: &mut Ui,
        left: f32,
        top: f32,
        width: f32,
        min_bottom: f32,
    ) -> f32 {
        let list = &self.prs.cache.list;
        let failure = list.failure().map(reason);
        let connected = self.connected();
        let Some(value) = list.value().cloned() else {
            if failure.is_none() && connected {
                return pull_request_ghost(ui, left, top, width);
            }
            let why = failure.unwrap_or_else(|| "The server is not connected.".to_owned());
            return self.pull_requests_empty(
                ui,
                left,
                top,
                width,
                min_bottom,
                "Could not load pull requests",
                &why,
                Some("Retry"),
            );
        };
        let mut top = top;
        // What was read stays, and the page says that it may be old.
        let old = match (connected, failure) {
            (false, _) => Some("Not connected. This list may be old.".to_owned()),
            (true, Some(why)) => Some(format!("Could not refresh, so this may be old. {why}")),
            (true, None) => None,
        };
        if let Some(text) = old {
            let notice = Notice {
                icon: if connected {
                    "triangle-alert"
                } else {
                    "wifi-off"
                },
                color: AMBER,
                text: &text,
                button: connected.then_some("Retry"),
            };
            let place = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, 200.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(place));
            if notice.show(&mut child, ui.id().with("list-old"), width) {
                self.refresh_pull_requests();
            }
            top = child.cursor().top() + 12.0;
        }
        let groups = self.prs.groups(&value);
        if groups.is_empty() {
            if self.state.projects.is_empty() {
                return self.pull_requests_empty(
                    ui,
                    left,
                    top,
                    width,
                    min_bottom,
                    "No projects in this workspace",
                    "Add a project, and the pull requests from its repository appear here.",
                    None,
                );
            }
            return self.pull_requests_empty(
                ui,
                left,
                top,
                width,
                min_bottom,
                "No pull requests",
                "Pull requests from every project in this workspace appear here.",
                Some("Check again"),
            );
        }
        let multiple_hosts = value["providers"].as_array().is_some_and(|p| p.len() > 1);
        let mut y = top;
        for (index, group) in groups.iter().enumerate() {
            if index > 0 {
                y += 12.0;
            }
            y = pull_request_group_header(ui, group, left, y, width);
            let place = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, f32::INFINITY));
            let mut column = ui.new_child(egui::UiBuilder::new().max_rect(place));
            let id = ui.id();
            in_view::column(
                &mut column,
                group.entries.len(),
                |row| id.with(("pr-row", str_field(&group.entries[row].entry, "url"))),
                |_| Guess {
                    height: ROW + 2.0,
                    stops: true,
                },
                |ui, row| {
                    let listed = &group.entries[row];
                    if let Some(intent) = self.pull_request_row(ui, id, listed, multiple_hosts) {
                        self.open_listed(listed, intent);
                    }
                    ui.add_space(ROW + 2.0);
                },
            );
            y = column.cursor().top();
        }
        if value["truncated"] == true {
            widgets::text(
                ui,
                Pos2::new(left + width / 2.0 - 120.0, y + 12.0),
                &format!("Only the first {LISTED} pull requests of each repository are shown."),
                font(12.0, Weight::Regular),
                theme::muted_foreground(),
                16.0,
            );
            y += 40.0;
        }
        y
    }

    /// Opens an entry of the list beside it, or in the browser.
    fn open_listed(&mut self, listed: &Listed, intent: OpenIntent) {
        let url = str_field(&listed.entry, "url").to_owned();
        let reference = listed.reference.clone();
        let reference = reference.filter(|_| self.reads_pull_requests());
        match (intent, reference) {
            (OpenIntent::Primary, Some(reference)) => {
                self.prs.opened = Some(Opened { reference, url });
                self.prs.panel = true;
            }
            _ => self.browse(&url),
        }
    }

    /// One row (`PullRequestRow`) at the cursor of a column of the list called `id`; returns how it
    /// was clicked.
    fn pull_request_row(
        &self,
        ui: &Ui,
        id: egui::Id,
        listed: &Listed,
        show_provider: bool,
    ) -> Option<OpenIntent> {
        let entry = &listed.entry;
        let size = Vec2::new(ui.available_width(), ROW);
        let rect = Rect::from_min_size(ui.cursor().min, size);
        let response = ui.interact(
            rect,
            id.with(("pr-row", str_field(entry, "url"))),
            Sense::click(),
        );
        let title = &listed.title;
        let reference = listed.reference.as_ref();
        let known = reference.and_then(|reference| {
            let cache = &self.prs.cache;
            cache.standing(reference, entry["updatedAt"].as_str())
        });
        let standing = known.unwrap_or_else(|| listed.standing.clone());
        let opened = self.prs.opened.as_ref().filter(|_| self.prs.panel);
        let selected = opened.is_some_and(|opened| Some(&opened.reference) == reference);
        let name = format!("#{} {title}, {}", entry["number"], standing.word());
        widgets::name_button(&response, &name);
        show_focus(ui, &response, rect, 6);
        if response.hovered() || selected {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(6),
                theme::alpha(theme::accent(), if selected { 1.0 } else { 0.6 }),
            );
        }
        let inner_left = rect.left() + 12.0;
        let inner_right = rect.right() - 12.0;
        let line1 = rect.top() + 10.0;
        let line2 = line1 + 20.0;
        // Lifecycle glyph (`mt-0.75`), with the conflict badge on its corner.
        let (icon, tone) = state_glyph(&standing);
        theme::paint_icon(
            ui,
            icon,
            Rect::from_min_size(Pos2::new(inner_left, line1 + 3.0), Vec2::splat(16.0)),
            16.0,
            tone,
        );
        if standing == Standing::Open && entry["mergeability"] == "conflicting" {
            let badge =
                Rect::from_min_size(Pos2::new(inner_left + 8.0, line1 + 11.0), Vec2::splat(12.0));
            ui.painter()
                .circle_filled(badge.center(), 6.0, theme::background());
            theme::paint_icon(ui, "triangle-alert", badge, 12.0, DESTRUCTIVE);
        }
        let text_left = inner_left + 16.0 + 8.0;
        // First line: number, title, signals; line counts on the right.
        let number = format!("#{}", entry["number"]);
        let number_width = widgets::tabular_width(ui, &number, theme::mono(12.0));
        widgets::text(
            ui,
            Pos2::new(text_left, line1 + 2.0),
            &number,
            theme::mono(12.0),
            theme::muted_foreground(),
            16.0,
        );
        let mut status_left = inner_right;
        let (additions, deletions) = (
            entry["additions"].as_i64().unwrap_or(0),
            entry["deletions"].as_i64().unwrap_or(0),
        );
        if additions + deletions > 0 {
            let mono = theme::mono(11.0);
            let removed = format!("-{deletions}");
            let added = format!("+{additions}");
            let removed_width = widgets::text_width(ui, &removed, mono.clone());
            let added_width = widgets::text_width(ui, &added, mono.clone());
            widgets::text(
                ui,
                Pos2::new(inner_right - removed_width, line1 + 3.0),
                &removed,
                mono.clone(),
                theme::diff_deletion_foreground(),
                16.0,
            );
            widgets::text(
                ui,
                Pos2::new(inner_right - removed_width - 4.0 - added_width, line1 + 3.0),
                &added,
                mono,
                theme::diff_addition_foreground(),
                16.0,
            );
            status_left = inner_right - removed_width - 4.0 - added_width - 6.0;
        }
        let mut signals: Vec<(&str, Color32)> = Vec::new();
        match entry["checksState"].as_str() {
            Some("passing") => {
                signals.push(("circle-check", theme::alpha(theme::EMERALD_300, 0.9)))
            }
            Some("failing") => signals.push(("circle-x", DESTRUCTIVE)),
            Some("pending") => signals.push(("circle-dot", theme::alpha(AMBER, 0.9))),
            _ => {}
        }
        match entry["reviewDecision"].as_str() {
            Some("approved") => signals.push(("user-check", theme::alpha(theme::EMERALD_300, 0.9))),
            Some("changes-requested") => signals.push(("user-round-x", theme::alpha(AMBER, 0.8))),
            Some("review-required") => {
                signals.push(("user-round", theme::alpha(theme::muted_foreground(), 0.6)))
            }
            _ => {}
        }
        let signals_width = signals.len() as f32 * 18.0;
        let title_left = text_left + number_width + 6.0;
        let title_max = (status_left
            - title_left
            - if signals.is_empty() {
                0.0
            } else {
                signals_width + 6.0
            })
        .max(0.0);
        let title_width = widgets::text_in(
            ui,
            Rect::from_min_size(Pos2::new(title_left, line1), Vec2::new(title_max, 20.0)),
            title,
            font(14.0, Weight::Regular),
            theme::foreground(),
        );
        let mut x = title_left + title_width + 6.0;
        for (icon, color) in signals {
            theme::paint_icon(
                ui,
                icon,
                Rect::from_min_size(Pos2::new(x, line1 + 3.0), Vec2::splat(14.0)),
                14.0,
                color,
            );
            x += 18.0;
        }
        // Second line: provider, author, repository, labels; the time on the right.
        let small = font(11.0, Weight::Regular);
        let time = widgets::relative_time(str_field(entry, "updatedAt"), self.now);
        let time_label = if time == "now" || time.is_empty() {
            time
        } else {
            format!("{time} ago")
        };
        let time_width = widgets::tabular_width(ui, &time_label, small.clone());
        widgets::tabular_text(
            ui,
            Pos2::new(inner_right - time_width, line2),
            &time_label,
            small.clone(),
            theme::muted_foreground(),
            16.0,
        );
        let meta_right = inner_right - time_width - 6.0;
        let mut x = text_left;
        if show_provider {
            let icon = provider_icon(str_field(entry, "provider"));
            theme::paint_icon(
                ui,
                icon,
                Rect::from_min_size(Pos2::new(x, line2 + 2.0), Vec2::splat(12.0)),
                12.0,
                theme::muted_foreground(),
            );
            x += 18.0;
        }
        // Avatar initial (`size-3.5`) and login.
        let login = &listed.login;
        let avatar = Rect::from_min_size(Pos2::new(x, line2 + 1.0), Vec2::splat(14.0));
        ui.painter()
            .circle_filled(avatar.center(), 7.0, theme::muted());
        let initial = login
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_default();
        let initial_width = widgets::text_width(ui, &initial, font(10.0, Weight::Medium));
        widgets::text(
            ui,
            Pos2::new(avatar.center().x - initial_width / 2.0, avatar.top() + 1.0),
            &initial,
            font(10.0, Weight::Medium),
            theme::muted_foreground(),
            12.0,
        );
        x = avatar.right() + 4.0;
        let login_width = widgets::text_in(
            ui,
            Rect::from_min_size(
                Pos2::new(x, line2),
                Vec2::new((meta_right - x).clamp(0.0, 160.0), 16.0),
            ),
            login,
            small.clone(),
            theme::muted_foreground(),
        );
        x += login_width + 6.0;
        let repository = str_field(entry, "repository");
        if x < meta_right {
            let w = widgets::text_in(
                ui,
                Rect::from_min_size(Pos2::new(x, line2), Vec2::new(meta_right - x, 16.0)),
                repository,
                small.clone(),
                theme::muted_foreground(),
            );
            x += w + 6.0;
        }
        // The first label, with "+N" for the rest.
        if let Some((first, words)) = &listed.label
            && x + 40.0 < meta_right
        {
            let own = label_width(ui, words).min(meta_right - x);
            let chip = Rect::from_min_size(Pos2::new(x, line2 + 1.0), Vec2::new(own, 14.0));
            let id = id.with(("pr-label", str_field(entry, "url")));
            label(ui, chip, id, first, words);
        }
        open_intent(ui, &response)
    }

    /// `PullRequestListEmptyState` / `PullRequestsUnavailableState`,
    /// centered in the rest of the page; returns its bottom.
    #[allow(clippy::too_many_arguments)]
    fn pull_requests_empty(
        &mut self,
        ui: &mut Ui,
        left: f32,
        top: f32,
        width: f32,
        min_bottom: f32,
        title: &str,
        description: &str,
        button: Option<&str>,
    ) -> f32 {
        let description_font = font(14.0, Weight::Regular);
        let lines = balanced_lines(ui, description, description_font.clone(), 384.0);
        let content = 80.0
            + 24.0
            + 28.0
            + 4.0
            + lines.len() as f32 * 20.0
            + if button.is_some() { 24.0 + 28.0 } else { 0.0 };
        let region_bottom = min_bottom.max(top + content + 48.0);
        let center_x = left + width / 2.0;
        let mut y = ((top + region_bottom) / 2.0 - content / 2.0).round();
        paint_branch_mark(
            ui,
            Rect::from_min_size(Pos2::new(center_x - 64.0, y), Vec2::new(128.0, 80.0)),
        );
        y += 80.0 + 24.0;
        let title_font = font(20.0, Weight::SemiBold);
        let title_width = widgets::text_width(ui, title, title_font.clone());
        widgets::text(
            ui,
            Pos2::new(center_x - title_width / 2.0, y),
            title,
            title_font,
            theme::foreground(),
            28.0,
        );
        y += 28.0 + 4.0;
        for line in &lines {
            let w = widgets::text_width(ui, line, description_font.clone());
            widgets::text(
                ui,
                Pos2::new(center_x - w / 2.0, y),
                line,
                description_font.clone(),
                theme::muted_foreground(),
                20.0,
            );
            y += 20.0;
        }
        if let Some(label) = button {
            y += 24.0;
            let label = if self.prs.cache.refreshing_list() {
                "Checking..."
            } else {
                label
            };
            let w = outline_width(ui, Some(14.0), label, false);
            let rect = Rect::from_min_size(
                Pos2::new((center_x - w / 2.0).round(), y),
                Vec2::new(w, 28.0),
            );
            if outline_button(
                ui,
                rect,
                "check-again",
                Some(("refresh-cw", 14.0)),
                label,
                false,
            )
            .clicked()
            {
                self.refresh_pull_requests();
            }
            y += 28.0;
        }
        region_bottom.max(y)
    }

    /// The open sort menu.
    fn sort_menu(&mut self, ui: &mut Ui) {
        let Some(state) = self.prs.menu.take() else {
            return;
        };
        let items: Vec<Item> = SORTS
            .iter()
            .map(|(value, label, icon)| Item {
                selected: *value == self.prs.sort,
                ..Item::new(*value, *label).icon(icon)
            })
            .collect();
        let mut open = Some(state);
        let chosen = context_menu::show(ui, &mut open, &items);
        self.prs.menu = open;
        if let Some(chosen) = chosen {
            self.prs.menu = None;
            if let Some((value, _, _)) = SORTS.iter().find(|(value, _, _)| *value == chosen) {
                self.prs.sort = value;
            }
        }
    }
}

/// `PullRequestGroupHeader`: glyph, name, count, a rule to the edge;
/// returns the top of the first row.
fn pull_request_group_header<E>(ui: &Ui, group: &Group<E>, left: f32, top: f32, width: f32) -> f32 {
    let icon = match group.key {
        "authored" => "pen-line",
        "reviewRequested" => "eye",
        "others" => "users",
        _ => "layers",
    };
    let color = theme::alpha(theme::muted_foreground(), 0.7);
    let mut x = left + 12.0;
    theme::paint_icon(
        ui,
        icon,
        Rect::from_min_size(Pos2::new(x, top + 1.0), Vec2::splat(14.0)),
        14.0,
        color,
    );
    x += 14.0 + 8.0;
    let label_font = font(12.0, Weight::Medium);
    widgets::text(
        ui,
        Pos2::new(x, top),
        group.label,
        label_font.clone(),
        color,
        16.0,
    );
    x += widgets::text_width(ui, group.label, label_font.clone()) + 8.0;
    let count = group.entries.len().to_string();
    widgets::tabular_text(
        ui,
        Pos2::new(x, top),
        &count,
        label_font.clone(),
        theme::alpha(theme::muted_foreground(), 0.5),
        16.0,
    );
    x += widgets::tabular_width(ui, &count, label_font) + 8.0;
    ui.painter().hline(
        x..=left + width - 12.0,
        top + 8.5,
        Stroke::new(1.0, theme::border()),
    );
    top + 16.0 + 4.0 + 2.0
}

/// `PullRequestListGhost` (seven rows); returns its bottom.
fn pull_request_ghost(ui: &Ui, left: f32, top: f32, width: f32) -> f32 {
    const TITLES: [f32; 7] = [0.6, 0.4, 0.5, 0.667, 0.4, 0.6, 0.5];
    const METAS: [f32; 7] = [0.4, 0.333, 0.4, 0.25, 0.333, 0.4, 0.333];
    let bar = theme::alpha(theme::muted_foreground(), 0.15);
    let mut y = top;
    for index in 0..7 {
        let row = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, 56.0));
        let inner_left = row.left() + 12.0;
        let inner_right = row.right() - 12.0;
        ui.painter()
            .circle_filled(Pos2::new(inner_left + 8.0, row.center().y), 8.0, bar);
        let text_left = inner_left + 24.0;
        let column = inner_right - 64.0 - 8.0 - text_left;
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(text_left, row.center().y - 14.0),
                Vec2::new(column * TITLES[index], 16.0),
            ),
            CornerRadius::same(4),
            bar,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(text_left, row.center().y + 4.0),
                Vec2::new(column * METAS[index], 14.0),
            ),
            CornerRadius::same(4),
            bar,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(inner_right - 48.0, row.center().y - 10.5),
                Vec2::new(48.0, 12.0),
            ),
            CornerRadius::same(4),
            bar,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(inner_right - 64.0, row.center().y + 3.5),
                Vec2::new(64.0, 12.0),
            ),
            CornerRadius::same(4),
            bar,
        );
        y += 58.0;
    }
    y
}

/// `BranchMark` (not joined), the empty state's drawing: viewBox 120x72
/// fitted into `rect` (128x80), stroked at 2.
fn paint_branch_mark(ui: &Ui, rect: Rect) {
    let scale = (rect.width() / 120.0).min(rect.height() / 72.0);
    let origin = rect.center() - Vec2::new(60.0, 36.0) * scale;
    let at = |x: f32, y: f32| origin + Vec2::new(x, y) * scale;
    let base = theme::muted_foreground();
    let current = theme::alpha(base, 0.6);
    let stroke = |color: Color32| Stroke::new(2.0 * scale, color);
    let painter = ui.painter();
    painter.line_segment(
        [at(10.0, 58.0), at(110.0, 58.0)],
        stroke(theme::alpha(base, 0.3)),
    );
    for x in [10.0, 110.0] {
        painter.circle(
            at(x, 58.0),
            5.0 * scale,
            theme::alpha(current, 0.25),
            stroke(current),
        );
    }
    let cubic = |p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| -> Vec<Pos2> {
        (0..=24)
            .map(|i| {
                let t = i as f32 / 24.0;
                let u = 1.0 - t;
                let x = u * u * u * p0.0
                    + 3.0 * u * u * t * p1.0
                    + 3.0 * u * t * t * p2.0
                    + t * t * t * p3.0;
                let y = u * u * u * p0.1
                    + 3.0 * u * u * t * p1.1
                    + 3.0 * u * t * t * p2.1
                    + t * t * t * p3.1;
                at(x, y)
            })
            .collect()
    };
    // The branch leaving the base, stopped short of the node.
    let mut left_branch = cubic((30.0, 58.0), (30.0, 40.0), (38.0, 32.0), (54.0, 32.0));
    left_branch.push(at(58.0, 32.0));
    painter.add(egui::Shape::line(left_branch, stroke(current)));
    // The returning half, dashed (`2 7`).
    let mut right_branch = cubic((90.0, 58.0), (90.0, 40.0), (82.0, 32.0), (66.0, 32.0));
    right_branch.push(at(62.0, 32.0));
    let dashed = theme::alpha(base, 0.5);
    painter.extend(egui::Shape::dashed_line(
        &right_branch,
        stroke(dashed),
        2.0 * scale,
        7.0 * scale,
    ));
    painter.circle_stroke(
        at(60.0, 32.0),
        4.0 * scale,
        stroke(theme::alpha(base, 0.45)),
    );
}

/// A source control provider's mark: GitHub's when none is given, as the git
/// quick action does. Any forge Pluto does not keep (Bitbucket, Azure DevOps)
/// gets the neutral pull-request mark, not GitHub's.
fn provider_icon(provider: &str) -> &'static str {
    match provider {
        "gitlab" => "sc-gitlab",
        "forgejo" => "sc-forgejo",
        "github" | "" => "sc-github",
        _ => "git-pull-request-arrow",
    }
}
