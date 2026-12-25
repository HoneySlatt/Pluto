//! A new issue as it is written: the repository it goes to, what that one offers to start from,
//! its title, its text, its labels and its people. T3's server creates issues and no page of T3's
//! does: this one is Pluto's.
//!
//! All of it is kept as a draft, as the words of an issue's page are, until the tracker has it.

use std::sync::Arc;

use eframe::egui::{Align, Id, Pos2, Rect, ScrollArea, Stroke, Ui, UiBuilder, Vec2};
use pluto_core::forge::{Label, Person, TEXT, one_line, too_long};
use pluto_core::issues::cache::Read;
use pluto_core::issues::list::{Candidates, Scope};
use pluto_core::issues::places::Place;
use pluto_core::issues::templates::{Template, Templates};
use pluto_core::issues::tracker_name;
use pluto_core::issues::writes::New;
use pluto_core::undrawn;
use serde_json::{Value, json};

use super::actions::{Has, Opens, Pick, Picking};
use super::tracker_icon;
use super::view::{COLUMN, CRUMBS, PAD, chips, faces, row};
use crate::theme::{self, Weight, font};
use crate::ui::forge::{
    AMBER, Act, Choice, Choices, Choosing, Chose, Confirm, Field, Fields, LONGEST_TITLE, Line,
    Notice, Origin, Outcome, Reader, TITLE, Words, acts, held, nothing,
};
use crate::ui::in_view;
use crate::ui::md_links::external_host;
use crate::ui::settings_parts::icon_button;

/// More repositories than this are searched.
const SEARCHED: usize = 8;

/// The names that what is written is kept by, besides its title.
const BODY: &str = "description";
const LABELS: &str = "labels";
const PEOPLE: &str = "assignees";
const PLACE: &str = "repository";
const TEMPLATE: &str = "template";
/// What the template wrote.
const GIVEN: &str = "template\0gave";
/// It has left, and no answer said yet what became of it.
const SENT: &str = "sent";

/// What the reader writes, or what a template wrote for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Text {
    title: String,
    body: String,
    labels: Vec<String>,
    people: Vec<String>,
}

fn names(value: &Value) -> Vec<String> {
    let names = value.as_array().into_iter().flatten();
    names
        .filter_map(|name| Some(name.as_str()?.to_owned()))
        .collect()
}

/// What a field keeps that is no text.
fn kept(words: &Words, field: &str) -> Value {
    serde_json::from_str(words.get(field).unwrap_or_default()).unwrap_or_default()
}

fn set_names(words: &mut Words, field: &str, names: &[String]) {
    match names.is_empty() {
        true => words.remove(field),
        false => words.set(field, json!(names).to_string()),
    }
}

impl Text {
    fn written(words: &Words) -> Self {
        Self {
            title: words.get(TITLE.0).unwrap_or_default().to_owned(),
            body: words.get(BODY).unwrap_or_default().to_owned(),
            labels: names(&kept(words, LABELS)),
            people: names(&kept(words, PEOPLE)),
        }
    }

    fn given(words: &Words) -> Self {
        let given = kept(words, GIVEN);
        let text = |field: &str| given[field].as_str().unwrap_or_default().to_owned();
        Self {
            title: text("title"),
            body: text("body"),
            labels: names(&given["labels"]),
            people: names(&given["people"]),
        }
    }

    fn of(template: &Template) -> Self {
        Self {
            title: template.title.clone(),
            body: template.body.clone(),
            labels: template.labels.clone(),
            people: template.assignees.clone(),
        }
    }

    /// Writes it in place of what is there, as the text of `template`.
    fn start(&self, words: &mut Words, template: Option<&str>) {
        for (field, text) in [(TITLE.0, &self.title), (BODY, &self.body)] {
            match text.is_empty() {
                true => words.remove(field),
                false => words.set(field, text.clone()),
            }
        }
        set_names(words, LABELS, &self.labels);
        set_names(words, PEOPLE, &self.people);
        match template {
            Some(key) => {
                words.set(TEMPLATE, key.to_owned());
                let given = json!({"title": self.title, "body": self.body,
                    "labels": self.labels, "people": self.people});
                words.set(GIVEN, given.to_string());
            }
            None => {
                words.remove(TEMPLATE);
                words.remove(GIVEN);
            }
        }
    }
}

/// Whether nothing of the reader's is in a draft.
pub(super) fn is_blank(words: &Words) -> bool {
    Text::written(words) == Text::given(words) && !words.has(SENT)
}

/// Where the draft goes, when that is still one of the `places`.
pub(super) fn place<'a>(words: &Words, places: &'a [Place]) -> Option<&'a Place> {
    let scope = Scope::read(&kept(words, PLACE))?;
    let same = places.iter().find(|place| place.scope == scope);
    // Another project may read the same repository by now.
    same.or_else(|| places.iter().find(|place| place.scope.same_place(&scope)))
}

/// The draft goes to `scope`. What the last repository's template wrote goes, and its labels and
/// its people, which are its own; what the reader typed stays.
pub(super) fn go_to(words: &mut Words, scope: &Scope) {
    let (own, given) = (Text::written(words), Text::given(words));
    let typed = |own: String, given: &str| if own == given { String::new() } else { own };
    let text = Text {
        title: typed(own.title, &given.title),
        body: typed(own.body, &given.body),
        ..Text::default()
    };
    text.start(words, None);
    words.set(PLACE, scope.payload().to_string());
}

/// It leaves. This is written before anything is sent: after a crash as after a lost answer, it is
/// said that nobody knows, and nothing is sent again by itself.
pub(super) fn leaves(words: &mut Words) {
    words.set(SENT, "yes".to_owned());
}

/// What became of it is known, or was read by the reader.
pub(super) fn comes_back(words: &mut Words) {
    words.remove(SENT);
}

pub(super) fn is_sent(words: &Words) -> bool {
    words.has(SENT)
}

/// What is open over the form.
enum Over {
    Places(Choices),
    Templates(Choices),
    Picker(Picking),
}

/// How the form is being filled. What is written in it is in its words.
#[derive(Default)]
pub(super) struct Form {
    over: Option<Over>,
    /// The template that was pressed once over what the reader typed.
    confirm: Confirm,
    focus: Option<String>,
    /// What opened it, which gets the keyboard back.
    pub from: Option<Id>,
    origin: Option<Arc<Origin>>,
    /// The labels and the people as they show, and what they were worked out from.
    shown: Option<Shown>,
    /// What is said of the characters of its title and of its text that do not show, for a version
    /// of its words.
    unseen: Option<(u64, [Option<String>; 2])>,
}

struct Shown {
    version: u64,
    known: Option<Arc<Candidates>>,
    names: (Vec<String>, Vec<String>),
    labels: Vec<Label>,
    people: Vec<Person>,
}

impl Form {
    /// The keyboard goes to its first field.
    pub(super) fn arrive(&mut self) {
        self.focus = Some(TITLE.0.to_owned());
    }

    /// Takes the keys of the list that is open over it, before anything draws.
    pub(super) fn keys(&mut self, ui: &Ui) {
        if let Some(Over::Places(choices) | Over::Templates(choices)) = &mut self.over {
            choices.keys(ui);
        }
    }

    /// Whether labels or people are being picked.
    pub(super) fn picks(&self) -> bool {
        matches!(self.over, Some(Over::Picker(_)))
    }

    /// The page that the people of the repository are on: their pictures are its host's own.
    pub(super) fn origin(&mut self, place: Option<&Place>) -> Arc<Origin> {
        let (tracker, address) = match place {
            Some(place) => {
                let host = place.scope.host.as_deref().unwrap_or_default();
                let address = format!("https://{host}/{}", place.scope.scope);
                (&*place.scope.tracker, address)
            }
            None => ("", String::new()),
        };
        let same = |origin: &&Arc<Origin>| origin.address == address;
        let origin = match self.origin.as_ref().filter(same) {
            Some(origin) => origin.clone(),
            None => Arc::new(Origin::new(tracker, &address)),
        };
        self.origin = Some(origin.clone());
        origin
    }

    fn unseen(&mut self, words: &Words) -> &[Option<String>; 2] {
        let version = words.version();
        let old = self.unseen.take().filter(|(of, _)| *of == version);
        let (_, said) = self.unseen.insert(old.unwrap_or_else(|| {
            let of = |what, field| unseen(what, words.get(field).unwrap_or_default());
            (version, [of("title", TITLE.0), of("description", BODY)])
        }));
        said
    }

    /// The labels and the people of the draft as they show: a template only gives their names.
    fn shown(&mut self, words: &Words, known: Option<&Arc<Candidates>>) -> &Shown {
        let version = words.version();
        let same = |shown: &Shown| {
            shown.version == version
                && shown.known.as_ref().map(Arc::as_ptr) == known.map(Arc::as_ptr)
        };
        let old = self.shown.take().filter(same);
        self.shown.insert(old.unwrap_or_else(|| {
            let text = Text::written(words);
            let label = |name: &String| {
                let own = known.and_then(|known| {
                    let mut all = known.labels.iter();
                    all.find(|(one, _)| one == name).map(|(_, label)| label)
                });
                own.cloned().unwrap_or_else(|| Label {
                    name: one_line(name),
                    color: None,
                    description: None,
                })
            };
            let person = |login: &String| {
                let own = known.and_then(|known| {
                    let mut all = known.people.iter();
                    all.find(|one| one.login == *login).map(|one| &one.person)
                });
                own.cloned().unwrap_or_else(|| Person {
                    login: one_line(login),
                    name: None,
                    avatar_url: None,
                    bot: false,
                })
            };
            Shown {
                version,
                known: known.cloned(),
                labels: text.labels.iter().map(label).collect(),
                people: text.people.iter().map(person).collect(),
                names: (text.labels, text.people),
            }
        }))
    }
}

/// Whether the list was read, which says what each tracker can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Listed<'a> {
    Read,
    Coming,
    /// It could not be, and why.
    Failed(&'a str),
}

/// What the form is told of what is around it.
pub(super) struct Writing<'a> {
    pub id: Id,
    /// Where the first words may start.
    pub left: f32,
    pub connected: bool,
    /// The connection may write to a tracker, as far as the server said.
    pub allowed: bool,
    pub places: &'a [Place],
    pub place: Option<&'a Place>,
    pub listed: Listed<'a>,
    pub templates: Option<&'a Read<Arc<Templates>>>,
    pub candidates: Option<&'a Read<Arc<Candidates>>>,
    /// The server said that this account may not give labels there, or people.
    pub withheld: (bool, bool),
    /// It is on its way.
    pub filing: bool,
    /// What came of the last try, and whether it was a refusal.
    pub told: Option<(bool, (String, Option<String>))>,
}

/// What the form asks of the application.
#[derive(Debug, PartialEq)]
pub(super) enum Asked {
    Close,
    /// The list again, for what the trackers can do.
    List,
    /// The templates again.
    Templates,
    /// Labels or people are about to be picked.
    Look,
    /// A template that is filled on the tracker's site.
    Browse(String),
    Create(New),
    Dismiss,
}

struct Sheet<'a, 'b> {
    around: &'a Writing<'a>,
    form: &'a mut Form,
    words: &'a mut Words,
    reader: &'a mut Reader<'b>,
    asks: Vec<Asked>,
}

/// Draws the form in `body`; what is asked of the application.
pub(super) fn show(
    ui: &mut Ui,
    body: Rect,
    around: &Writing<'_>,
    form: &mut Form,
    words: &mut Words,
    reader: &mut Reader<'_>,
) -> Vec<Asked> {
    let mut sheet = Sheet {
        around,
        form,
        words,
        reader,
        asks: Vec::new(),
    };
    let crumbs = Rect::from_min_size(body.min, Vec2::new(body.width(), CRUMBS));
    sheet.crumbs(ui, crumbs);
    let border = Stroke::new(1.0, theme::alpha(theme::border(), 0.6));
    ui.painter()
        .hline(body.x_range(), crumbs.bottom() - 0.5, border);
    let page = Rect::from_min_max(crumbs.left_bottom(), body.max);
    sheet.page(ui, page);
    sheet.over(ui);
    sheet.asks
}

/// The last characters of a longer text, `shown` of them.
fn end_of(text: &str, shown: usize) -> String {
    let hidden = text.chars().count().saturating_sub(shown);
    let end: String = text.chars().skip(hidden).collect();
    match hidden {
        0 => end,
        _ => format!("\u{2026}{end}"),
    }
}

/// The same for its first ones.
fn start_of(text: &str, shown: usize) -> String {
    match text.char_indices().nth(shown) {
        None => text.to_owned(),
        Some((end, _)) => format!("{}\u{2026}", &text[..end]),
    }
}

/// What is said of a text that holds characters which do not show, and may turn the others around:
/// a stranger's template leaves under the reader's name. They are named among the words around
/// them, in the first few places where there are some.
fn unseen(what: &str, text: &str) -> Option<String> {
    const PLACES: usize = 5;
    const AROUND: usize = 40;
    const NAMES: usize = 80;
    let parts = undrawn::parts(text);
    let words = |at: Option<usize>| {
        let part = at.and_then(|at| parts.get(at));
        part.map_or("", |(words, _)| &**words)
    };
    let mut places = Vec::new();
    let mut count = 0;
    for (at, (names, _)) in parts.iter().enumerate().filter(|(_, part)| part.1) {
        count += 1;
        if count > PLACES {
            continue;
        }
        let before = words(at.checked_sub(1)).rsplit('\n').next();
        let after = words(Some(at + 1)).split('\n').next();
        places.push(format!(
            "{}{}{}",
            end_of(before.unwrap_or_default(), AROUND),
            start_of(names, NAMES),
            start_of(after.unwrap_or_default(), AROUND)
        ));
    }
    if places.is_empty() {
        return None;
    }
    let more = match count - places.len() {
        0 => String::new(),
        1 => "\nThere is one more place.".to_owned(),
        more => format!("\nThere are {more} more places."),
    };
    let places = places.join("\n");
    Some(format!(
        "The {what} holds characters that do not show. They are sent as they are:\n{places}{more}"
    ))
}

/// The one that the draft started from, as long as its repository has it.
fn template_of<'a>(words: &Words, templates: &'a Templates) -> Option<&'a Template> {
    let key = words.get(TEMPLATE)?;
    templates.own.iter().find(|one| one.key == key)
}

impl<'a> Sheet<'a, '_> {
    fn crumbs(&mut self, ui: &mut Ui, rect: Rect) {
        let mut line = Line::new(rect.shrink2(Vec2::new(12.0, 0.0)));
        line.x = self.around.left;
        if let Some(place) = line.take_right(28.0, 28.0, 4.0) {
            let id = self.around.id.with("close");
            let button = icon_button(ui, place, id, "panel-right", "Close new issue", true);
            if button.clicked() && !held(ui) {
                self.asks.push(Asked::Close);
            }
        }
        let muted = theme::muted_foreground();
        line.icon(ui, "circle-dot", 14.0, muted, 6.0);
        let medium = font(12.0, Weight::Medium);
        line.text(ui, "New issue", medium, theme::foreground(), 0.0);
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect) {
        let width = (rect.width() - 2.0 * PAD).min(COLUMN);
        let left = rect.left() + ((rect.width() - width) / 2.0).round();
        let mut outer = ui.new_child(UiBuilder::new().id_salt(self.around.id).max_rect(rect));
        let area = ScrollArea::vertical()
            .id_salt("new-issue")
            .auto_shrink([false, false]);
        let shown = area.show(&mut outer, |ui| {
            let top = ui.cursor().top();
            let column = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, f32::INFINITY));
            let mut inner = ui.new_child(UiBuilder::new().max_rect(column));
            in_view::follow(&mut inner, |ui| self.fill(ui, width));
            inner.add_space(32.0);
            let end = Pos2::new(rect.right(), inner.cursor().top());
            ui.advance_cursor_after_rect(Rect::from_min_max(Pos2::new(rect.left(), top), end));
        });
        in_view::keep_in_place(ui.ctx(), shown.id);
    }

    fn templates(&self) -> Option<&'a Templates> {
        self.around.templates?.value().map(|all| &**all)
    }

    /// Whether the repository says what its issues start from.
    fn has_templates(&self) -> bool {
        let tracker = self.around.place.and_then(|place| place.tracker.as_ref());
        tracker.is_some_and(|tracker| tracker.templates)
    }

    fn fill(&mut self, ui: &mut Ui, width: f32) {
        self.notices(ui, width);
        ui.add_space(8.0);
        // What is on its way is not changed under it.
        let around = self.around;
        let from = ui.cursor().min;
        let column = Rect::from_min_size(from, Vec2::new(width, f32::INFINITY));
        let mut fields = ui.new_child(UiBuilder::new().max_rect(column));
        if around.filing {
            fields.disable();
        }
        let startable = self.start(&mut fields, width);
        let sent = self.write(&mut fields, width);
        let to = Pos2::new(from.x + width, fields.cursor().top());
        ui.advance_cursor_after_rect(Rect::from_min_max(from, to));
        ui.add_space(8.0);

        let doubt = is_sent(self.words) && !around.filing;
        let title = self.words.get(TITLE.0).unwrap_or_default();
        let body = self.words.get(BODY).unwrap_or_default();
        let place = around.place.filter(|place| place.trouble().is_none());
        let takes = !too_long(title, LONGEST_TITLE) && !too_long(body, TEXT);
        let free = around.connected && around.allowed && !around.filing && !doubt;
        let ready = free && startable && takes && !title.trim().is_empty();
        let button = Act {
            id: around.id.with("create"),
            icon: Some(("send-arrow", theme::muted_foreground())),
            label: match around.filing {
                true => "Creating...",
                false => "Create issue",
            },
            or: "",
            enabled: ready && place.is_some(),
        };
        let pressed = acts(ui, width, Align::Max, &[button]);
        let pressed = pressed.iter().any(|button| button.now);
        if let Some(place) = place.filter(|_| ready && (sent || pressed)) {
            let text = Text::written(self.words);
            // Those of a tracker that takes none are not shown either.
            let can = place.tracker.as_ref();
            self.asks.push(Asked::Create(New {
                scope: place.scope.clone(),
                title: text.title,
                body: text.body,
                labels: match can.is_some_and(|can| can.labels) {
                    true => text.labels,
                    false => Vec::new(),
                },
                assignees: match can.is_some_and(|can| can.assignees) {
                    true => text.people,
                    false => Vec::new(),
                },
            }));
        }
    }

    /// What stands before it can be created.
    fn notices(&mut self, ui: &mut Ui, width: f32) {
        let around = self.around;
        let id = around.id.with("notices");
        if let Some((refused, told)) = &around.told {
            let outcome = Outcome {
                told: told.clone(),
                refused: *refused,
                doubt: false,
                waits: false,
                connected: around.connected,
                unreadable: false,
            };
            if outcome.show(ui, id.with("told"), width).is_some() {
                self.asks.push(Asked::Dismiss);
            }
        }
        let muted = theme::muted_foreground();
        let (icon, color, text, button) = match (around.place, around.listed) {
            _ if !around.connected => (
                "wifi-off",
                AMBER,
                "Not connected. What you write is kept until the server is back.".to_owned(),
                None,
            ),
            _ if !around.allowed => (
                "info",
                muted,
                "This connection may only read. Pair this device again to create an issue from \
                 here."
                    .to_owned(),
                None,
            ),
            (_, Listed::Failed(why)) => (
                "triangle-alert",
                AMBER,
                format!("Could not read what the trackers can do. {why}"),
                Some(("Retry", Asked::List)),
            ),
            (_, Listed::Coming) => return,
            (Some(place), Listed::Read) => match place.trouble() {
                Some(why) => ("triangle-alert", AMBER, why, None),
                None => return,
            },
            (None, Listed::Read) if around.places.is_empty() => (
                "info",
                muted,
                "Add a project whose remote is on GitHub, GitLab or Forgejo.".to_owned(),
                None,
            ),
            (None, Listed::Read) => return,
        };
        let notice = Notice {
            icon,
            color,
            text: &text,
            button: button.as_ref().map(|(label, _)| *label),
        };
        ui.add_space(12.0);
        if notice.show(ui, id.with("state"), width) {
            self.asks.extend(button.map(|(_, ask)| ask));
        }
    }

    /// The repository and the template; whether an issue may start as this one does.
    fn start(&mut self, ui: &mut Ui, width: f32) -> bool {
        let around = self.around;
        let (_, mut line) = row(ui, "folder-git-2", "Repository", width);
        let scope = around.place.map(|place| one_line(&place.scope.scope));
        let label = scope.as_deref().unwrap_or("Choose a repository");
        let icon = around.place.map(|place| {
            let icon = tracker_icon(&place.scope.tracker);
            (icon, theme::muted_foreground())
        });
        let button = Opens {
            id: around.id.with("repository"),
            icon,
            label,
            name: &format!("Repository, {label}"),
            enabled: !around.places.is_empty(),
        };
        if let Some((place, id)) = button.show(ui, &mut line) {
            let own = around.place.map(|place| &place.scope);
            let mut choices = Choices::onwards_from(place, id);
            let at = around.places.iter().position(|one| Some(&one.scope) == own);
            choices.start_at(at.unwrap_or(0));
            self.form.over = Some(Over::Places(choices));
        }
        if !self.has_templates() {
            return true;
        }
        let read = around.templates;
        let (chosen, startable) = match self.templates() {
            Some(all) if all.is_empty() && all.blank => return true,
            Some(all) => match template_of(self.words, all) {
                Some(template) => (template.name.clone(), true),
                None if all.blank => ("Blank issue".to_owned(), true),
                None => ("Choose a template".to_owned(), false),
            },
            None => match read.and_then(Read::failure) {
                Some(failure) => {
                    let text = format!("The templates could not be read. {}", failure.words());
                    let notice = Notice {
                        icon: "triangle-alert",
                        color: AMBER,
                        text: &text,
                        button: around.connected.then_some("Retry"),
                    };
                    ui.add_space(8.0);
                    if notice.show(ui, around.id.with("templates"), width) {
                        self.asks.push(Asked::Templates);
                    }
                    return true;
                }
                None => ("Loading\u{2026}".to_owned(), false),
            },
        };
        let (_, mut line) = row(ui, "file-text", "Template", width);
        let button = Opens {
            id: around.id.with("template"),
            icon: None,
            label: &chosen,
            name: &format!("Template, {chosen}"),
            enabled: self.templates().is_some(),
        };
        if let Some((place, id)) = button.show(ui, &mut line) {
            self.form.confirm.release();
            self.form.over = Some(Over::Templates(Choices::onwards_from(place, id)));
        }
        if !startable && self.templates().is_some() {
            nothing(ui, width, "This repository asks for one of its templates.");
        }
        startable
    }

    fn fields(&mut self) -> Fields<'_> {
        Fields {
            id: self.around.id,
            free: true,
            words: self.words,
            focus: &mut self.form.focus,
        }
    }

    /// The words, the labels and the people; whether the keyboard sends it.
    fn write(&mut self, ui: &mut Ui, width: f32) -> bool {
        ui.add_space(8.0);
        let title = Field {
            id: self.fields().id(TITLE.0),
            name: "Title",
            hint: "Title",
            rows: 1,
            most: LONGEST_TITLE,
        };
        let titled = self.fields().typed(ui, TITLE.0, &title, true, width);
        self.warn_of_unseen(ui, 0, width);
        let mut sent = false;
        if titled.sent {
            // Enter goes on to the text; Ctrl+Enter sends from either.
            match ui.input(|input| input.modifiers.command) {
                true => sent = true,
                false => self.fields().go_to(ui, BODY),
            }
        }
        let body = Field {
            id: self.fields().id(BODY),
            name: "Description",
            hint: "Describe the issue",
            rows: 8,
            most: TEXT,
        };
        sent |= self.fields().typed(ui, BODY, &body, true, width).sent;
        self.warn_of_unseen(ui, 1, width);

        let tracker = self.around.place.and_then(|place| place.tracker.as_ref());
        let Some(tracker) = tracker else {
            return sent;
        };
        let known = self.around.candidates.and_then(Read::value);
        let id = self.around.id;
        if tracker.labels {
            let (rect, mut line) = row(ui, "tag", "Labels", width);
            self.pencil(ui, &mut line, Pick::Labels);
            let shown = self.form.shown(self.words, known);
            chips(ui, id.with("labels"), (rect, line), &shown.labels);
        }
        if tracker.assignees {
            let (rect, mut line) = row(ui, "users", "Assignees", width);
            self.pencil(ui, &mut line, Pick::Assignees);
            let shown = self.form.shown(self.words, known);
            let own = id.with("assignees");
            faces(ui, self.reader, own, (rect, line), &shown.people);
        }
        let (labels, people) = &self.form.shown(self.words, known).names;
        let (no_labels, no_people) = self.around.withheld;
        let lost = match (
            tracker.labels && no_labels && !labels.is_empty(),
            tracker.assignees && no_people && !people.is_empty(),
        ) {
            (true, true) => "labels or assignees",
            (true, false) => "labels",
            (false, true) => "assignees",
            (false, false) => return sent,
        };
        // It takes the issue without a word of what it left out.
        let text = format!(
            "This account may not give {lost} in this repository. {} may leave them out.",
            tracker_name(&tracker.kind)
        );
        self.warn(ui, "withheld", &text, width);
        sent
    }

    /// Names what does not show in the title, or in the text.
    fn warn_of_unseen(&mut self, ui: &mut Ui, which: usize, width: f32) {
        if let Some(text) = self.form.unseen(self.words)[which].clone() {
            self.warn(ui, if which == 0 { TITLE.0 } else { BODY }, &text, width);
        }
    }

    fn warn(&self, ui: &mut Ui, of: &str, text: &str, width: f32) {
        let notice = Notice {
            icon: "triangle-alert",
            color: AMBER,
            text,
            button: None,
        };
        notice.show(ui, self.around.id.with(("warned", of)), width);
        ui.add_space(8.0);
    }

    fn pencil(&mut self, ui: &mut Ui, line: &mut Line, pick: Pick) {
        let Some(place) = line.take_right(24.0, 24.0, 6.0) else {
            return;
        };
        let name = pick.title();
        let id = self.around.id.with(("pick", name));
        let button = icon_button(ui, place, id, "pencil", name, true);
        if button.clicked() && !held(ui) {
            let picking = Picking::new(pick, place, button.id);
            self.form.over = Some(Over::Picker(picking));
            self.asks.push(Asked::Look);
        }
    }

    /// The list that is open over the form.
    fn over(&mut self, ui: &mut Ui) {
        let Some(over) = self.form.over.take() else {
            return;
        };
        if self.around.filing {
            return;
        }
        self.form.over = match over {
            Over::Places(choices) => self.places(ui, choices),
            Over::Templates(choices) => self.choose_template(ui, choices),
            Over::Picker(picking) => self.picker(ui, picking),
        };
    }

    fn places(&mut self, ui: &mut Ui, mut choices: Choices) -> Option<Over> {
        let needle = choices.query().trim().to_lowercase();
        let own = self.around.place.map(|place| &place.scope);
        let found = |place: &&Place| {
            let name = format!("{} {}", place.scope.scope, place.title);
            name.to_lowercase().contains(&needle)
        };
        let found: Vec<&Place> = self.around.places.iter().filter(found).collect();
        let rows: Vec<Choice> = found
            .iter()
            .map(|place| Choice {
                name: one_line(&place.scope.scope),
                about: place.title.clone(),
                on: Some(Some(&place.scope) == own),
                ..Choice::default()
            })
            .collect();
        let choosing = Choosing {
            title: "Repository",
            hint: (self.around.places.len() > SEARCHED).then_some("Search repositories"),
            nested: false,
            rows: &rows,
            note: rows.is_empty().then_some("No matching repositories."),
        };
        match choices.show(ui, &choosing) {
            Chose::Closed => None,
            Chose::Row(row) => {
                choices.release(ui);
                let scope = &found.get(row)?.scope;
                if Some(scope) != own {
                    go_to(self.words, scope);
                }
                ui.ctx().request_repaint();
                None
            }
            Chose::Nothing | Chose::Typed | Chose::Back => Some(Over::Places(choices)),
        }
    }

    fn choose_template(&mut self, ui: &mut Ui, mut choices: Choices) -> Option<Over> {
        let templates = self.templates()?;
        let own = template_of(self.words, templates).map(|one| one.key.clone());
        // What each row starts it from; one that is filled on a site only leads there.
        enum Row<'a> {
            Blank,
            Own(&'a Template),
            Site(Option<&'a str>),
        }
        let mut starts = Vec::new();
        let mut rows = Vec::new();
        let armed = "Press again to replace what you typed";
        let mut about = |ui: &Ui, key: &str, about: &str| match self.form.confirm.waits_for(ui, key)
        {
            true => armed.to_owned(),
            false => about.to_owned(),
        };
        for template in &templates.own {
            starts.push(Row::Own(template));
            rows.push(Choice {
                name: template.name.clone(),
                about: about(ui, &template.key, &template.about),
                on: Some(own.as_ref() == Some(&template.key)),
                ..Choice::default()
            });
        }
        if templates.blank {
            starts.push(Row::Blank);
            rows.push(Choice {
                name: "Blank issue".to_owned(),
                about: about(ui, "", ""),
                on: Some(own.is_none()),
                ..Choice::default()
            });
        }
        for external in &templates.external {
            // Whoever wrote it chose the address, which may be anywhere.
            let url = external.url.as_deref();
            let host = url.and_then(external_host);
            starts.push(Row::Site(url.filter(|_| host.is_some())));
            rows.push(Choice {
                name: external.name.clone(),
                about: match &host {
                    None => "Cannot be opened".to_owned(),
                    // Its end says whose it is.
                    Some(host) => format!("On {}", end_of(host, 18)),
                },
                on: Some(false),
                disabled: host.is_none(),
                ..Choice::default()
            });
        }
        let choosing = Choosing {
            title: "Template",
            hint: None,
            nested: false,
            rows: &rows,
            note: None,
        };
        let row = match choices.show(ui, &choosing) {
            Chose::Closed => {
                self.form.confirm.release();
                return None;
            }
            Chose::Row(row) => row,
            Chose::Nothing | Chose::Typed | Chose::Back => return Some(Over::Templates(choices)),
        };
        let (text, key) = match starts.get(row)? {
            Row::Blank => (Text::default(), None),
            Row::Own(template) => (Text::of(template), Some(&*template.key)),
            Row::Site(url) => {
                choices.release(ui);
                self.asks
                    .extend(url.map(|url| Asked::Browse(url.to_owned())));
                return None;
            }
        };
        if own.as_deref() != key {
            let name = key.unwrap_or_default();
            if !is_blank(self.words) && !self.form.confirm.press(ui, name) {
                return Some(Over::Templates(choices));
            }
            text.start(self.words, key);
        }
        self.form.confirm.release();
        choices.release(ui);
        ui.ctx().request_repaint();
        None
    }

    fn picker(&mut self, ui: &mut Ui, mut picking: Picking) -> Option<Over> {
        let known = self.around.candidates.and_then(Read::value);
        let shown = self.form.shown(self.words, known);
        let has = Has {
            labels: (&shown.names.0, &shown.labels),
            people: (&shown.names.1, &shown.people),
        };
        let (read, connected) = (self.around.candidates, self.around.connected);
        let Some(changes) = picking.show(ui, self.reader, read, connected, &has) else {
            return Some(Over::Picker(picking));
        };
        let (field, own) = match picking.pick {
            Pick::Labels => (LABELS, &shown.names.0),
            Pick::Assignees => (PEOPLE, &shown.names.1),
        };
        let all = changes.made_to(own);
        set_names(self.words, field, &all);
        ui.ctx().request_repaint();
        None
    }
}
