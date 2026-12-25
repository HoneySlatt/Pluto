//! An issue and the threads (`IssueThreadLinks.tsx`, `ThreadLinkPicker.tsx`,
//! `ThreadDetailsIssueRows.tsx`): naming an issue in a thread and taking it off, and the issues
//! that the open thread names, beside its pull requests (`linked_pull_requests`). Either changes
//! the thread alone, and starts no turn.

use std::cmp::Reverse;
use std::sync::Arc;

use eframe::egui::{CornerRadius, Id, Pos2, Rect, Sense, Ui, UiBuilder, Vec2};
use pluto_core::issues::{self, Link, LinkedThread, Reference, Source, is_linked};
use pluto_core::model::Thread;
use pluto_core::thread_handoff::OPERATE;
use pluto_core::thread_tags;
use serde_json::Value;

use super::choices::{Choice, Choices, Chose, Offer};
use super::opened::Opened;
use super::{Lines, state_glyph};
use crate::app::App;
use crate::theme;
use crate::ui::context_menu::Item;
use crate::ui::forge::{Chosen, Menu, ago, held, paint_icon};
use crate::ui::in_view::{self, Guess};
use crate::ui::linked_pull_requests::{ROW, heading, more_button};
use crate::ui::settings_parts::show_focus;
use crate::ui::thread_pane::{OpenIntent, open_intent};
use crate::ui::toasts::{Kind, Toast};
use crate::ui::widgets;

/// What a thread and its issues have going on.
#[derive(Default)]
pub(super) struct Linked {
    /// What the open thread names, read once for each state of the thread.
    read: Option<(Arc<Thread>, Arc<Vec<Link>>)>,
    naming: Option<Naming>,
    /// The issues whose rows the last frame drew, and those the server was last asked about.
    drawn: Vec<Reference>,
    looked: Vec<Reference>,
    /// The row whose menu is open, by what it shows.
    menu: Option<(String, Menu)>,
    /// The commands on their way.
    sent: Vec<Sent>,
}

/// The threads that name an issue and that the tag filter lets show, and what they were worked out
/// from: the threads are thousands.
struct Naming {
    named: Arc<Vec<LinkedThread>>,
    /// The `Threads::stamp` of the threads.
    threads: u64,
    hidden_tags: Vec<String>,
    shown: Arc<Vec<LinkedThread>>,
}

struct Sent {
    command: String,
    issue: Reference,
    /// What a refusal is called.
    failure: &'static str,
}

impl Linked {
    /// The issues whose rows are on screen, for the server to say how they stand.
    pub(super) fn take_drawn(&mut self) -> Vec<Reference> {
        let drawn = std::mem::take(&mut self.drawn);
        self.looked.clone_from(&drawn);
        drawn
    }

    /// Whether a link of this issue is being changed.
    pub(super) fn busy(&self, issue: &Reference) -> bool {
        self.sent.iter().any(|sent| sent.issue.same_place(issue))
    }

    /// The answers to what was sent never come.
    pub(super) fn lost(&mut self) {
        self.sent.clear();
        self.menu = None;
    }
}

/// The thread that an issue is linked to, being chosen.
pub(super) struct ThreadPicker {
    pub choices: Choices,
    /// Worked out when it opens and when the words searched change: the threads are thousands.
    rows: Option<Vec<Choice>>,
    threads: Vec<String>,
}

impl ThreadPicker {
    pub(super) fn under(anchor: Rect, back: Id) -> Self {
        Self {
            choices: Choices::under(anchor, back),
            rows: None,
            threads: Vec::new(),
        }
    }
}

/// What names a row among the others.
fn key_of(link: &Link) -> String {
    match &link.reference {
        Some(of) => format!(
            "{}\0{}\0{}\0{}",
            of.tracker,
            of.host.as_deref().unwrap_or_default(),
            of.scope,
            of.key
        ),
        None => format!("{}\0{}", link.url, link.linked_at),
    }
}

impl App {
    /// How many issues the open thread names.
    pub(crate) fn linked_issue_count(&self) -> usize {
        self.current_thread()
            .map_or(0, |thread| thread.issues.len())
    }

    /// The issues that a thread names.
    pub(crate) fn linked_issues(&mut self, thread: &Arc<Thread>) -> Arc<Vec<Link>> {
        let known = &mut self.issues.linked.read;
        if let Some((of, links)) = known
            && Arc::ptr_eq(of, thread)
        {
            return links.clone();
        }
        let links = Arc::new(thread.issues.iter().map(Link::read).collect::<Vec<_>>());
        *known = Some((thread.clone(), links.clone()));
        links
    }

    /// The threads that name an issue, but for those that the tag filter keeps out of the lists
    /// (`visibleLinkedThreads`). One that the shell does not hold is left out too while the filter
    /// is on: nobody here knows its tags.
    pub(super) fn threads_naming(&mut self, issue: &Reference) -> Option<Arc<Vec<LinkedThread>>> {
        let named = self.issues.cache.known(issue)?.threads.value()?.clone();
        let config = &self.state.config;
        if named.is_empty() || !thread_tags::hiding(config) {
            return Some(named);
        }
        let hidden_tags = thread_tags::hidden_tags(config);
        let threads = self.state.threads.stamp();
        if let Some(known) = &self.issues.linked.naming
            && Arc::ptr_eq(&known.named, &named)
            && known.threads == threads
            && known.hidden_tags == hidden_tags
        {
            return Some(known.shown.clone());
        }
        let hidden = self.tag_hidden_threads();
        let shows = |thread: &&LinkedThread| {
            self.state.threads.get(&thread.id).is_some() && !hidden.contains(thread.id.as_str())
        };
        let shown = Arc::new(named.iter().filter(shows).cloned().collect::<Vec<_>>());
        self.issues.linked.naming = Some(Naming {
            named,
            threads,
            hidden_tags,
            shown: shown.clone(),
        });
        Some(shown)
    }

    /// Names an issue in a thread.
    pub(super) fn link_issue(&mut self, thread: &str, issue: &Reference) {
        let command = self
            .issue_summary(issue)
            .and_then(|summary| issues::link(thread, summary));
        self.change_issue_link(issue, command, "Could not link the issue");
    }

    /// Takes an issue off a thread.
    pub(super) fn unlink_issue(&mut self, thread: &str, issue: &Reference) {
        let command = issues::unlink(thread, issue);
        self.change_issue_link(issue, command, "Could not unlink the issue");
    }

    fn change_issue_link(
        &mut self,
        issue: &Reference,
        command: Option<Value>,
        failure: &'static str,
    ) {
        let Some(command) = command.filter(|_| !self.issues.linked.busy(issue)) else {
            return;
        };
        let id = command["commandId"].as_str().unwrap_or_default();
        self.issues.linked.sent.push(Sent {
            command: id.to_owned(),
            issue: issue.clone(),
            failure,
        });
        self.dispatch(command);
    }

    /// The receipt of one of these commands, or why it was refused; whether it was one.
    pub(crate) fn issue_link_settled(&mut self, id: &str, refusal: Option<&str>) -> bool {
        let sent = &mut self.issues.linked.sent;
        let Some(place) = sent.iter().position(|sent| sent.command == id) else {
            return false;
        };
        let sent = sent.remove(place);
        match refusal {
            Some(why) => {
                let why = match why.trim() {
                    "" => "The server refused it.",
                    why => why,
                };
                self.toasts
                    .add(Toast::new(Kind::Error, sent.failure).description(why));
            }
            None => self.issues.cache.relinked(&sent.issue),
        }
        true
    }

    /// The threads to link an issue to, under the button that asked for them.
    pub(super) fn issue_thread_picker(&mut self, ui: &mut Ui, issue: &Reference) {
        let Some(mut picker) = self.issues.reading.picker.take() else {
            return;
        };
        let rows = match picker.rows.take() {
            Some(rows) => rows,
            None => {
                let found = self.threads_to_link(&picker.choices.query, issue);
                let (threads, rows): (Vec<String>, Vec<Choice>) = found.into_iter().unzip();
                picker.threads = threads;
                let first = rows.iter().position(|row| !row.disabled);
                picker.choices.cursor = first.unwrap_or(0);
                rows
            }
        };
        let offer = Offer {
            title: "Link issue to a thread",
            hint: Some("Search threads or projects..."),
            nested: false,
            rows: &rows,
            note: rows.is_empty().then_some("No active threads found."),
        };
        match picker.choices.show(ui, &offer) {
            Chose::Closed => return,
            Chose::Row(row) => {
                if let Some(thread) = picker.threads.get(row) {
                    self.link_issue(&thread.clone(), issue);
                }
                picker.choices.release(ui);
                return;
            }
            Chose::Typed => ui.ctx().request_repaint(),
            Chose::Nothing | Chose::Back => picker.rows = Some(rows),
        }
        self.issues.reading.picker = Some(picker);
    }

    /// The threads whose title or project has the words of `query`, the last active first.
    fn threads_to_link(&self, query: &str, issue: &Reference) -> Vec<(String, Choice)> {
        let query = query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let hidden = self.tag_hidden_threads();
        // One that no list shows is not offered here either, whichever mode the sidebar is in.
        let listed = |thread: &Thread| {
            thread.archived_at.is_none()
                && thread.is_listed()
                && !self.is_temporary_thread(thread)
                && !hidden.contains(thread.id.as_str())
        };
        let threads = self.state.threads.iter();
        let mut threads: Vec<_> = threads
            .filter(|thread| listed(thread))
            .filter_map(|thread| {
                let project = self.state.project(&thread.project_id);
                let project = project.map_or("", |project| &project.title);
                let whole = format!("{} {project}", thread.title).to_lowercase();
                words
                    .iter()
                    .all(|word| whole.contains(word))
                    .then_some((thread, project))
            })
            .collect();
        threads.sort_by_key(|(thread, _)| Reverse(&thread.updated_at));
        threads
            .into_iter()
            .map(|(thread, project)| {
                let linked = is_linked(&thread.issues, issue);
                let title = pluto_core::forge::one_line(&thread.title);
                let row = Choice {
                    name: match title.is_empty() {
                        true => "Untitled thread".to_owned(),
                        false => title,
                    },
                    about: if linked { "Linked" } else { project }.to_owned(),
                    disabled: linked,
                    ..Choice::default()
                };
                (thread.id.clone(), row)
            })
            .collect()
    }

    /// The issues that the thread names, from `place`'s top on, only those in view being drawn;
    /// returns their bottom.
    pub(crate) fn linked_issue_rows(&mut self, ui: &mut Ui, place: Rect, links: &[Link]) -> f32 {
        let width = place.width();
        let mut rows = place;
        rows.min.y = heading(ui, place.min, width, "Issues");
        let mut child = ui.new_child(UiBuilder::new().max_rect(rows).id_salt("linked-issues"));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let id = child.id();
        in_view::follow(&mut child, |ui| {
            in_view::column(
                ui,
                links.len(),
                |row| id.with(key_of(&links[row])),
                |_| Guess {
                    height: ROW,
                    stops: true,
                },
                |ui, row| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ROW), Sense::hover());
                    self.linked_issue_row(ui, rect, &links[row]);
                },
            );
        });
        if self.issues.linked.drawn != self.issues.linked.looked {
            // The next frame asks how these stand.
            ui.ctx().request_repaint();
        }
        child.cursor().top()
    }

    fn linked_issue_row(&mut self, ui: &mut Ui, rect: Rect, link: &Link) {
        let key = key_of(link);
        let id = ui.id().with(("linked-issue", &key));
        let response = ui.interact(rect, id, Sense::click());
        let menu = &self.issues.linked.menu;
        let menu_open = menu.as_ref().is_some_and(|(of, _)| *of == key);
        let hovered = response.hovered() || menu_open;
        if hovered {
            let shade = theme::alpha(theme::accent(), 0.6);
            ui.painter().rect_filled(rect, CornerRadius::same(6), shade);
        }
        let reads = self.reads_issues();
        let summary = match &link.reference {
            Some(reference) if reads => {
                self.issues.linked.drawn.push(reference.clone());
                self.issue_summary(reference)
            }
            _ => None,
        };
        let state = summary.map(|summary| &summary.state);
        let said = state.map_or("not read yet", |state| &state.name);
        // The issue may have another title since it was linked.
        let title = summary.map_or(&link.title, |summary| &summary.title);
        let named = format!("{} {title}", link.display_key);
        widgets::name_button(&response, &format!("{}, {said}", named.trim_start()));
        show_focus(ui, &response, rect, 6);
        let glyph = Rect::from_min_size(
            Pos2::new(rect.left() + 8.0, rect.center().y - 8.0),
            Vec2::splat(16.0),
        );
        let (icon, tone) = state.map_or(("circle-dot", theme::muted_foreground()), |state| {
            state_glyph(state.standing())
        });
        paint_icon(ui, icon, glyph, tone);
        let mut lines = match summary {
            Some(summary) => Lines::of(summary),
            None => Lines::of_link(link),
        };
        // Here, unlike in the list, nothing else says where it is.
        let of = link.reference.as_ref();
        lines.tracker = of.map(|of| of.tracker.as_str());
        lines.scope = of.map(|of| of.scope.as_str());
        let text = Rect::from_min_max(
            Pos2::new(glyph.right() + 8.0, rect.top() + 4.0),
            Pos2::new(rect.right() - 4.0, rect.bottom()),
        );
        let place = lines.show(ui, id, text, self.now);
        if let Some(place) = place {
            let by = match link.source {
                Source::Owner => "Linked by you",
                Source::Agent => "Linked by the agent",
                Source::Unknown(_) => "Linked",
            };
            ui.interact(place, id.with("number"), Sense::hover())
                .on_hover_text(format!("{by} · {}", ago(&link.linked_at, self.now)));
        }
        let more = more_button(ui, rect, hovered, id.with("more"));
        let under = match response.secondary_clicked() {
            true => response.interact_pointer_pos(),
            false => (more.clicked() && !held(ui))
                .then(|| more.rect.right_bottom() + Vec2::new(0.0, 4.0)),
        };
        if let Some(under) = under {
            self.issues.linked.menu = Some((key, Menu::under(under)));
        }
        if let Some(intent) = open_intent(ui, &response) {
            self.open_linked_issue(link, intent == OpenIntent::Alternate);
        }
    }

    /// Opens an issue that the thread names in a tab of its panel; on its tracker when this server
    /// does not read it, or when `outside` asks for its own page.
    fn open_linked_issue(&mut self, link: &Link, outside: bool) {
        let reads = self.reads_issues() && !outside;
        match link.reference.clone().filter(|_| reads) {
            Some(reference) => self.show_issue(Opened {
                reference,
                url: link.url.clone(),
            }),
            None => self.browse(&link.url),
        }
    }

    /// Takes the keys of the menu of a row, before the rows see them.
    pub(crate) fn linked_issue_keys(&mut self, ui: &Ui) {
        if let Some((_, menu)) = &mut self.issues.linked.menu {
            menu.keys(ui);
        }
    }

    /// The menu of a row, over the panel.
    pub(crate) fn linked_issue_menu(&mut self, ui: &mut Ui, thread: &str, links: &[Link]) {
        let Some((key, mut menu)) = self.issues.linked.menu.take() else {
            return;
        };
        let Some(link) = links.iter().find(|link| key_of(link) == key) else {
            return;
        };
        let mut items = Vec::new();
        let own = link.reference.as_ref();
        if own.is_some() && self.reads_issues() {
            items.push(Item::new("open", "Open").icon("circle-dot"));
        }
        if !link.url.is_empty() {
            items.push(Item::new("outside", "Open on host").icon("external-link"));
            items.push(Item::new("copy", "Copy link").icon("link"));
        }
        let named = own.filter(|own| own.host.is_some());
        if let Some(own) = named.filter(|_| self.access.may(OPERATE)) {
            let mut unlink = Item::new("unlink", "Unlink from thread").icon("unlink-2");
            unlink.disabled = !self.connected() || self.issues.linked.busy(own);
            items.push(unlink);
        }
        match menu.show(ui, &mut items) {
            Chosen::Nothing => self.issues.linked.menu = Some((key, menu)),
            Chosen::Closed => {}
            Chosen::Item(picked) => match (picked.as_str(), named) {
                ("open", _) => self.open_linked_issue(link, false),
                ("outside", _) => self.open_linked_issue(link, true),
                ("copy", _) => ui.ctx().copy_text(link.url.clone()),
                ("unlink", Some(own)) => self.unlink_issue(thread, own),
                _ => {}
            },
        }
    }
}
