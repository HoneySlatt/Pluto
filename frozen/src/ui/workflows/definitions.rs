//! The files that define the workflows (`WorkflowDefinitionEditor.tsx`): their list, and one of
//! them in the editor that Pluto has for a workspace's files.
//!
//! A file is a program that the server runs, so it is saved only when asked, and never over what
//! was read before the connection came back. What was written and not saved is kept, for the next
//! run of the client too: T3 asks before leaving a file, Pluto leaves the list to say which ones
//! have unsaved changes. While a save or a deletion is on its way the text is held as it is. The
//! server reads the files again by itself, and the live list says when.

use eframe::egui::{
    self, CornerRadius, Id, Key, Modifiers, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use pluto_core::workflows::{
    Call, Changed, DiskChange, Files, GET_DEFINITIONS, Loaded, NEW_FILE, Problem, SourceFile,
    file_name,
};
use serde_json::{Value, json};

use super::keys::is_command_alone;
use super::page::say;
use super::parts::{ACTION, Column, button_before, empty, lines};
use super::{Dialog, PREFIX, Workflows, is_unsure};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::file_editor::CodeArea;
use crate::ui::settings_parts::{Button, Look, hairline, icon_button, show_focus};
use crate::ui::toasts::{Kind, Toast};
use crate::ui::widgets;

const UNREADABLE: &str = "The server's answer is in a form that Pluto cannot read.";
/// What is saved here runs, which nothing about a text field would tell.
const RUNS: &str = "This file is a program. The server runs it as soon as it is saved, even when it \
                    then refuses it, with all that it may do on that machine, and its workflows \
                    can start agents on their own.";
const ROW: f32 = 52.0;

/// What the page shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum Place {
    #[default]
    Runs,
    List,
    File(String),
}

#[derive(Default)]
pub(super) struct Definitions {
    pub place: Place,
    files: Option<Files>,
    /// They were read on the connection that stands: until then, what is held may be old.
    current: bool,
    /// The number of the request on its way.
    asked: Option<u64>,
    /// What the live list said of the files when they were last asked for.
    fresh: Option<Option<Loaded>>,
    failure: Option<String>,
    /// The name of a file to make.
    naming: Option<String>,
    /// A field or the editor takes the keyboard when it is drawn next.
    focus: bool,
    /// The open file is saved in this frame, once the editor has what was typed in it.
    saves: bool,
    refusal: Option<Refusal>,
}

/// What came of a deletion, on the page it is about: the file's, or the list once it is gone.
struct Refusal {
    at: Place,
    title: &'static str,
    problems: Vec<Problem>,
}

/// A file as it is being written.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Edit {
    pub text: String,
    /// What the text began from.
    baseline: String,
    /// The file as this editor last took note of it. Only a real change of it is acted on: after a
    /// save, what was read is the old text until the files are read again.
    disk: String,
    /// It changed on disk under the user's changes, which saving would replace.
    stale: bool,
    saving: Option<Saving>,
    /// Why the last save did not do all it was meant to.
    problems: Vec<Problem>,
    /// The last save wrote the file, so its problems are why it does not run.
    written: bool,
    /// The loading of the files that stood when it was last saved.
    revision: u64,
    failure: Option<(&'static str, String)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Saving {
    text: String,
    /// What was on disk, when it was known to have changed and is replaced on purpose.
    over: Option<String>,
}

impl Edit {
    fn of(source: &str) -> Self {
        Self {
            text: source.to_owned(),
            baseline: source.to_owned(),
            disk: source.to_owned(),
            ..Self::default()
        }
    }

    fn new_file() -> Self {
        Self {
            text: NEW_FILE.to_owned(),
            ..Self::default()
        }
    }

    /// What the last run of the client left unsaved.
    pub fn read(saved: &Value) -> Option<Self> {
        let baseline = saved["baseline"].as_str()?;
        Some(Self {
            text: saved["text"].as_str()?.to_owned(),
            ..Self::of(baseline)
        })
    }

    /// None when all of it is saved on the server.
    pub fn saved_text(&self) -> Option<Value> {
        let edit = json!({"text": self.text, "baseline": self.baseline});
        self.is_unsaved().then_some(edit)
    }

    pub fn is_unsaved(&self) -> bool {
        self.text != self.baseline
    }

    /// Takes the file as it is on disk, and drops what was written.
    fn adopt(&mut self) {
        *self = Self::of(&std::mem::take(&mut self.disk));
    }

    /// The files were read, with this one as `file`: what kept it from running after its save is
    /// over once the server has loaded them again and finds it no more.
    fn loaded(&mut self, files: &Files, file: &SourceFile) {
        let again = files.loaded.revision != self.revision;
        let stands = |problem: &Problem| files.problems.contains(problem);
        if self.written && again && file.problems.is_empty() && !self.problems.iter().any(stands) {
            self.problems.clear();
        }
    }

    /// The files were read.
    fn follow(&mut self, source: &str) {
        if source == self.disk {
            return;
        }
        source.clone_into(&mut self.disk);
        match DiskChange::of(source, &self.baseline, &self.text, self.saving.is_some()) {
            DiskChange::Stale => self.stale = true,
            DiskChange::Settle => self.stale = false,
            DiskChange::Follow => self.adopt(),
            DiskChange::Ignore => {}
        }
    }

    /// The user wrote. Undoing it all over a change on disk leaves nothing of theirs, so the
    /// editor takes the file as it is now.
    fn written_in(&mut self) {
        if self.stale && self.saving.is_none() && !self.is_unsaved() {
            self.adopt();
        }
    }

    fn saved(&mut self, result: &Result<Value, String>) {
        let Some(saving) = self.saving.take() else {
            return;
        };
        let changed = match result {
            Ok(value) => Changed::read(value).ok_or(("It may not be saved", UNREADABLE.into())),
            Err(error) if is_unsure(error) => Err(("It may not be saved", error.clone())),
            Err(error) => Err(("Could not save", error.clone())),
        };
        match changed {
            Ok(changed) => {
                self.problems = changed.problems;
                self.written = changed.changed;
                if changed.changed {
                    self.baseline = saving.text;
                    // A change that landed while this one was on its way is still replaced by none.
                    // What was read since may be this very save.
                    let known = [Some(&self.baseline), saving.over.as_ref()];
                    self.stale &= !known.contains(&Some(&self.disk));
                }
            }
            Err(failure) => self.failure = Some(failure),
        }
    }
}

/// A problem as a line to read, with its file's name where there are several.
fn told(problem: &Problem, named: bool) -> String {
    let file = problem.file.as_deref().filter(|_| named);
    match (file, problem.line) {
        (Some(file), Some(line)) => format!("{file}, line {line}: {}", problem.message),
        (Some(file), None) => format!("{file}: {}", problem.message),
        (None, Some(line)) => format!("Line {line}: {}", problem.message),
        (None, None) => problem.message.clone(),
    }
}

impl Definitions {
    /// Nothing tells whether the files are as they were read, until they are read again.
    pub fn connection_lost(&mut self) {
        self.asked = None;
        self.fresh = None;
        self.current = false;
    }

    /// The page closed: it keeps where it was, and reads the files again when it opens.
    pub fn let_go(&mut self) {
        *self = Self {
            place: std::mem::take(&mut self.place),
            ..Self::default()
        };
    }
}

impl Workflows {
    pub(super) fn go_to(&mut self, place: Place) {
        let files = &mut self.files;
        files.focus = matches!(place, Place::File(_));
        files.place = place;
        files.naming = None;
        files.refusal = None;
        self.forget_idle_edits();
    }

    /// Drops the texts of the files left without a change.
    fn forget_idle_edits(&mut self) {
        let place = self.files.place.clone();
        self.drafts_mut().edits.retain(|name, edit| {
            edit.is_unsaved() || edit.saving.is_some() || place == Place::File(name.clone())
        });
    }

    pub(super) fn take_files(&mut self, number: u64, result: &Result<Value, String>) {
        let files = &mut self.files;
        if files.asked != Some(number) {
            return;
        }
        files.asked = None;
        match result.as_ref().map(Files::read) {
            Ok(Some(read)) => {
                files.failure = None;
                files.current = true;
                files.files = Some(read.clone());
                self.follow_files(&read);
            }
            Ok(None) => files.failure = Some(UNREADABLE.into()),
            Err(error) => files.failure = Some(error.clone()),
        }
    }

    fn follow_files(&mut self, read: &Files) {
        let mut gone = Vec::new();
        let deleting = self.calls.values().filter_map(|sent| match &sent.call {
            Call::DeleteFile { name } => Some(name.clone()),
            _ => None,
        });
        let deleting: Vec<String> = deleting.collect();
        let mut landed = false;
        for (name, edit) in &mut self.drafts_mut().edits {
            match read.file(name) {
                Some(file) => {
                    let unsaved = edit.is_unsaved();
                    edit.follow(&file.source);
                    landed |= unsaved && !edit.is_unsaved();
                    edit.loaded(read, file);
                }
                // It may be the one that could not be read, or the user's own deletion, whose
                // receipt is to come.
                None if read.unread || deleting.contains(name) => {}
                None if !edit.disk.is_empty() && !edit.is_unsaved() && edit.saving.is_none() => {
                    gone.push(name.clone());
                }
                None => edit.follow(""),
            }
        }
        if landed {
            self.change();
        }
        for name in gone {
            self.drafts_mut().edits.remove(&name);
            if self.files.place == Place::File(name) {
                self.go_to(Place::List);
                self.files.refusal = Some(Refusal {
                    at: Place::List,
                    title: "The file you were reading was deleted.",
                    problems: Vec::new(),
                });
            }
        }
    }

    fn edit(&self, name: &str) -> Option<&Edit> {
        self.drafts()?.edits.get(name)
    }

    fn edit_mut(&mut self, name: &str) -> Option<&mut Edit> {
        self.drafts_mut().edits.get_mut(name)
    }

    pub(super) fn has_unsaved(&self, name: &str) -> bool {
        self.edit(name).is_some_and(Edit::is_unsaved)
    }

    fn is_deleting(&self, name: &str) -> bool {
        self.is_calling(|call| matches!(call, Call::DeleteFile { name: one } if one == name))
    }

    /// A save or a deletion of the file is on its way: until it lands, nothing changes its text.
    fn is_held(&self, name: &str) -> bool {
        self.is_deleting(name) || self.edit(name).is_some_and(|edit| edit.saving.is_some())
    }
}

impl App {
    pub(super) fn open_definitions(&mut self) {
        self.workflows.go_to(Place::List);
    }

    fn may_change_files(&self) -> bool {
        let name = String::new();
        self.access.may(Call::DeleteFile { name }.scope())
    }

    /// Whether the file may be saved or deleted now.
    fn can_change_file(&self, name: &str) -> bool {
        let state = &self.workflows;
        self.may_change_files() && state.files.current && !state.is_held(name)
    }

    /// Reads the files, unless what is held is what the live list speaks of.
    fn read_workflow_files(&mut self) {
        let live = &self.workflows.live;
        let coming = live.following && !live.loaded;
        let told = live.told.loaded.clone();
        let files = &self.workflows.files;
        if !self.connected()
            || coming
            || files.asked.is_some()
            || files.fresh.as_ref() == Some(&told)
        {
            return;
        }
        let number = self.workflows.number();
        self.workflows.files.asked = Some(number);
        self.workflows.files.fresh = Some(told);
        self.send_request(
            format!("{PREFIX}files:{number}"),
            GET_DEFINITIONS,
            json!({}),
        );
    }

    fn read_files_again(&mut self) {
        self.workflows.files.failure = None;
        self.workflows.files.fresh = None;
    }

    /// Where the page is among the files, and what can be done with the one that is open.
    pub(super) fn definitions_header(&mut self, ui: &mut Ui, bar: Rect, narrow: bool) {
        let place = self.workflows.files.place.clone();
        self.workflows.files.saves = false;
        let mut right = bar.right() - 13.0;
        if let Place::File(name) = &place {
            right = self.file_actions(ui, right, bar.top() + 14.0, name);
        }
        let mut left = self.titlebar_left(bar);
        let top = bar.top() + 12.0;
        let mut goes = None;
        if narrow {
            let back = Rect::from_min_size(Pos2::new(left - 6.0, top), Vec2::splat(28.0));
            let (to, name) = match place {
                Place::File(_) => (Place::List, "Back to the files"),
                _ => (Place::Runs, "Back to the runs"),
            };
            let id = ui.id().with("definitions-back");
            if icon_button(ui, back, id, "arrow-left", name, true).clicked() {
                goes = Some(to);
            }
            left = back.right() + 6.0;
        } else {
            let mut above = vec![(Place::Runs, "Workflows")];
            if place != Place::List {
                above.push((Place::List, "Definitions"));
            }
            for (to, name) in above {
                let (clicked, end) = crumb(ui, Pos2::new(left, top), name);
                if clicked {
                    goes = Some(to);
                }
                let line = Rect::from_min_size(Pos2::new(end + 6.0, top), Vec2::new(8.0, 28.0));
                let regular = font(14.0, Weight::Regular);
                widgets::text_in(ui, line, "/", regular, theme::muted_foreground());
                left = end + 20.0;
            }
        }
        let title = Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, top + 28.0));
        let colour = theme::foreground();
        match &place {
            Place::File(name) => {
                widgets::text_in(ui, title, name, theme::code_font(), colour);
            }
            _ => {
                let medium = font(14.0, Weight::Medium);
                widgets::text_in(ui, title, "Definitions", medium, colour);
            }
        }
        if let Some(place) = goes {
            self.workflows.go_to(place);
        }
    }

    /// The buttons of the open file, which end at `right`. Returns where they begin.
    fn file_actions(&mut self, ui: &mut Ui, right: f32, top: f32, name: &str) -> f32 {
        if !self.may_change_files() {
            return right;
        }
        let able = self.can_change_file(name);
        let files = self.workflows.files.files.as_ref();
        let deletes = files.is_some_and(|files| !files.single && files.file(name).is_some());
        let unsaved = self.workflows.has_unsaved(name);
        let save = Button::new("Save", Look::Primary).enabled(able && unsaved);
        let id = ui.id().with("definition-save");
        let (saves, mut right) = button_before(ui, right, top, id, &save);
        if deletes {
            let delete = Button::new("Delete", Look::Plain).enabled(able);
            let id = ui.id().with("definition-delete");
            let (response, end) = button_before(ui, right, top, id, &delete);
            if response.clicked() {
                self.workflows.dialog = Some(Dialog::Delete(name.to_owned()));
            }
            right = end;
        }
        self.workflows.files.saves = saves.clicked();
        right - 6.0
    }

    fn save_workflow_file(&mut self, name: &str) {
        if !self.can_change_file(name) {
            return;
        }
        let edit = self.workflows.edit(name);
        let Some(edit) = edit.filter(|edit| edit.is_unsaved()) else {
            return;
        };
        let saving = Saving {
            text: edit.text.clone(),
            over: edit.stale.then(|| edit.disk.clone()),
        };
        let call = Call::SaveFile {
            name: name.to_owned(),
            source: edit.text.clone(),
        };
        let files = self.workflows.files.files.as_ref();
        let revision = files.map_or(0, |files| files.loaded.revision);
        if self.call_workflows(call)
            && let Some(edit) = self.workflows.edit_mut(name)
        {
            edit.saving = Some(saving);
            edit.revision = revision;
            edit.failure = None;
        }
    }

    pub(super) fn workflow_file_saved(&mut self, name: &str, result: &Result<Value, String>) {
        // What is on disk now is read again, whatever the live list says of it.
        self.workflows.files.fresh = None;
        let open = self.workflows.files.place == Place::File(name.to_owned());
        let Some(edit) = self.workflows.change().edits.get_mut(name) else {
            return;
        };
        edit.saved(result);
        if open {
            return;
        }
        // Its page is closed, and would not tell.
        let why = match (&edit.failure, edit.written) {
            (Some((_, why)), _) => Some(why.clone()),
            (None, false) => edit.problems.first().map(|problem| told(problem, false)),
            (None, true) => None,
        };
        if let Some(why) = why {
            let title = format!("{name} was not saved");
            self.toasts
                .add(Toast::new(Kind::Error, title).description(why));
        }
        self.workflows.forget_idle_edits();
    }

    pub(super) fn workflow_file_deleted(&mut self, name: &str, result: &Result<Value, String>) {
        self.workflows.files.fresh = None;
        let file = Place::File(name.to_owned());
        let open = self.workflows.files.place == file;
        let message = |message: &str| Problem {
            message: message.to_owned(),
            file: None,
            line: None,
        };
        let not_deleted = "Not deleted. Nothing changed on the server.";
        let refusal = match result.as_ref().map(Changed::read) {
            Ok(Some(changed)) if changed.changed => {
                self.workflows.change().edits.remove(name);
                if open {
                    self.workflows.go_to(Place::List);
                }
                (!changed.problems.is_empty()).then_some(Refusal {
                    at: Place::List,
                    title: "Deleted, but what runs has not caught up yet.",
                    problems: changed.problems,
                })
            }
            Ok(Some(changed)) => Some(Refusal {
                at: file,
                title: not_deleted,
                problems: changed.problems,
            }),
            Ok(None) => Some(Refusal {
                at: file,
                title: "It may not be deleted.",
                problems: vec![message(UNREADABLE)],
            }),
            Err(error) => Some(Refusal {
                at: file,
                title: if is_unsure(error) {
                    "It may not be deleted."
                } else {
                    not_deleted
                },
                problems: vec![message(error)],
            }),
        };
        let Some(refusal) = refusal else {
            return;
        };
        if refusal.at == self.workflows.files.place {
            self.workflows.files.refusal = Some(refusal);
            return;
        }
        let about: Vec<String> = refusal.problems.iter().map(|one| told(one, true)).collect();
        let title = format!("{name}: {}", refusal.title);
        self.toasts
            .add(Toast::new(Kind::Error, title).description(about.join("\n")));
    }

    /// Drops what was written in a file and not saved.
    pub(super) fn drop_workflow_edit(&mut self, name: &str) {
        self.workflows.change().edits.remove(name);
        let files = &self.workflows.files;
        let kept = files.files.as_ref().and_then(|files| files.file(name));
        if kept.is_none() && files.place == Place::File(name.to_owned()) {
            self.workflows.go_to(Place::List);
        }
    }

    pub(super) fn definitions_view(&mut self, ui: &mut Ui, area: Rect, narrow: bool) {
        self.read_workflow_files();
        let connected = self.connected();
        let Some(files) = self.workflows.files.files.clone() else {
            if !connected {
                self.workflows_away(ui, area);
            } else if let Some(failure) = self.workflows.files.failure.clone() {
                let title = "Could not read the workflow files";
                if empty(ui, area, title, &failure, &["Try again"]).is_some() {
                    self.read_files_again();
                }
            } else {
                say(ui, area, "Loading the workflow files\u{2026}");
            }
            return;
        };
        let mut top = area.top();
        if !connected {
            let name = self.environment_label();
            let told = format!(
                "{name} is not connected. What you write here stays. Save it once the connection \
                 is back."
            );
            top = strip(ui, area, top, &told, None).1;
        } else if let Some(failure) = &self.workflows.files.failure {
            let told = format!("Could not read the workflow files again: {failure}");
            let again = Button::new("Try again", Look::Outline);
            let (asks, bottom) = strip(ui, area, top, &told, Some(&again));
            if asks {
                self.read_files_again();
            }
            top = bottom;
        }
        let place = self.workflows.files.place.clone();
        let refusal = self.workflows.files.refusal.as_ref();
        if let Some(refusal) = refusal.filter(|refusal| refusal.at == place) {
            top = problems(
                ui,
                area,
                top,
                refusal.title,
                &all_told(&refusal.problems, true),
            );
        } else if !files.problems.is_empty() {
            let title = "These files do not fit together. What ran before keeps running.";
            top = problems(ui, area, top, title, &all_told(&files.problems, true));
        }
        if files.unread {
            let told = "Some of the files could not be read, and are not shown.";
            top = strip(ui, area, top, told, None).1;
        }
        let area = Rect::from_min_max(Pos2::new(area.left(), top), area.max);
        match place {
            Place::File(name) => self.file_view(ui, area, &files, &name, narrow),
            _ => self.definitions_list(ui, area, &files, narrow),
        }
    }

    fn definitions_list(&mut self, ui: &mut Ui, area: Rect, files: &Files, narrow: bool) {
        let may = self.may_change_files() && !files.single;
        let unsaved = |name: &str| self.workflows.has_unsaved(name);
        let mut names: Vec<(String, Option<String>, bool, bool)> = Vec::new();
        for file in &files.files {
            let defines = if file.workflows.is_empty() {
                "Defines no workflows".to_owned()
            } else {
                file.workflows.join(", ")
            };
            let broken = !file.problems.is_empty();
            names.push((
                file.name.clone(),
                Some(defines),
                broken,
                unsaved(&file.name),
            ));
        }
        let edits = self.workflows.drafts().into_iter();
        let mut new: Vec<&String> = edits
            .flat_map(|drafts| &drafts.edits)
            .filter(|(name, edit)| edit.is_unsaved() && files.file(name).is_none())
            .map(|(name, _)| name)
            .collect();
        new.sort();
        names.extend(
            new.into_iter()
                .map(|name| (name.clone(), None, false, true)),
        );

        let mut child = ui.new_child(UiBuilder::new().max_rect(area).id_salt("workflow-files"));
        child.set_clip_rect(area.intersect(ui.clip_rect()));
        let mut opened = None;
        ScrollArea::vertical()
            .id_salt("workflow-files-list")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let origin = ui.max_rect().min;
                let pad = if narrow { 16.0 } else { 24.0 };
                let width = (area.width() - 2.0 * pad).min(720.0);
                let left = area.center().x - width / 2.0;
                let mut column = Column::new(left, origin.y + pad, width);
                let about = format!(
                    "Every file in {} defines workflows, and is a program that the server runs. A \
                     change to one is picked up without a restart.",
                    files.directory
                );
                column.small(ui, "files-about", &about);
                column.y += 12.0;
                if may {
                    if let Some(name) = self.new_file(ui, &mut column) {
                        opened = Some(name);
                    }
                    column.y += 12.0;
                }
                if names.is_empty() {
                    let told = if may {
                        "No workflows yet. Make the first file here, or ask an agent to write one \
                         in that folder."
                    } else {
                        "No workflows yet."
                    };
                    column.small(ui, "files-none", told);
                } else {
                    let height = names.len() as f32 * ROW;
                    let card = Rect::from_min_size(column.at(), Vec2::new(width, height));
                    let edge = Stroke::new(1.0, theme::border());
                    let radius = CornerRadius::same(10);
                    ui.painter()
                        .rect_stroke(card, radius, edge, StrokeKind::Inside);
                }
                for (index, (name, defines, broken, unsaved)) in names.iter().enumerate() {
                    if index > 0 {
                        hairline(ui, column.left, column.right(), column.y);
                    }
                    let place = column.row(ROW);
                    let defines = defines.as_deref().unwrap_or("Not on the server yet");
                    if file_row(ui, place, name, defines, *broken, *unsaved) {
                        opened = Some(name.clone());
                    }
                }
                let size = Vec2::new(area.width() - 1.0, column.y + pad - origin.y);
                ui.allocate_rect(Rect::from_min_size(origin, size), Sense::hover());
            });
        if let Some(name) = opened {
            self.workflows.go_to(Place::File(name));
        }
    }

    /// The way to a new file: a button, then its name. Returns the name once it is given.
    fn new_file(&mut self, ui: &mut Ui, column: &mut Column) -> Option<String> {
        let line = column.row(28.0);
        let files = &mut self.workflows.files;
        let Some(naming) = &mut files.naming else {
            let new = Button::new("New file", Look::Outline).icon("plus");
            let id = ui.id().with("definition-new");
            if new.show(ui, line.min, id).clicked() {
                files.naming = Some(String::new());
                // Drawn next, so that the key which pressed the button writes nothing in it.
                files.focus = true;
            }
            return None;
        };
        let field = Rect::from_min_size(line.min, Vec2::new(200.0, 28.0));
        let edge = Stroke::new(1.0, theme::input());
        let radius = CornerRadius::same(8);
        ui.painter().rect(
            field,
            radius,
            theme::control_surface(),
            edge,
            StrokeKind::Inside,
        );
        let inner = field.shrink2(Vec2::new(10.0, 4.0));
        let id = Id::new("workflow-file-name");
        if std::mem::take(&mut files.focus) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let regular = font(14.0, Weight::Regular);
        let hint = egui::RichText::new("release.ts")
            .font(regular.clone())
            .color(theme::muted_foreground());
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("file-name"));
        let response = child.add(
            egui::TextEdit::singleline(naming)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(regular)
                .text_color(theme::foreground())
                .hint_text(hint)
                .desired_width(inner.width()),
        );
        response.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "File name"));
        show_focus(ui, &response, field, 8);
        let named = !naming.trim().is_empty();
        let create = Button::new("Create", Look::Outline).enabled(named);
        let at = Pos2::new(field.right() + 6.0, field.top() + 2.0);
        let id = ui.id().with("definition-create");
        let created = create.show(ui, at, id).clicked();
        let left = response.lost_focus();
        let entered = left && ui.input(|i| i.key_pressed(Key::Enter));
        if left && ui.input(|i| i.key_pressed(Key::Escape)) {
            files.naming = None;
            return None;
        }
        if !named || !(created || entered) {
            return None;
        }
        Some(file_name(naming))
    }

    fn file_view(&mut self, ui: &mut Ui, area: Rect, files: &Files, name: &str, narrow: bool) {
        let on_disk = files.file(name);
        if self.workflows.edit(name).is_none() {
            let (drafts, edit) = match on_disk {
                Some(file) => (self.workflows.drafts_mut(), Edit::of(&file.source)),
                // It is only here until it is saved.
                None => (self.workflows.change(), Edit::new_file()),
            };
            drafts.edits.insert(name.to_owned(), edit);
        }
        let free = !self.is_page_covered(ui);
        let pressed = ui.input(|i| {
            i.events.iter().any(|event| {
                matches!(event, egui::Event::Key { key: Key::S, pressed: true, repeat: false,
                    modifiers, .. } if is_command_alone(*modifiers))
            })
        });
        if free && pressed && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            self.workflows.files.saves = true;
        }
        let may = self.may_change_files();
        let held = self.workflows.is_held(name);
        let status = self.file_status(name, on_disk.is_some_and(|file| !file.problems.is_empty()));
        let Some(edit) = self.workflows.edit_mut(name) else {
            return;
        };

        let mut top = area.top();
        let mut adopts = false;
        let mut closes = false;
        if edit.stale && on_disk.is_none() && !files.unread {
            let told = "The file was deleted while you were editing. Saving makes it again.";
            let close = Button::new("Drop my changes and close it", Look::Outline).enabled(!held);
            (closes, top) = strip(ui, area, top, told, Some(&close));
        } else if edit.stale {
            let told =
                "The file changed on disk while you were editing. Saving replaces that change.";
            let load =
                Button::new("Load the file and drop my changes", Look::Outline).enabled(!held);
            (adopts, top) = strip(ui, area, top, told, Some(&load));
        }
        let broken = on_disk.map_or(&[][..], |file| &file.problems);
        if !broken.is_empty() && edit.problems.is_empty() {
            let title = "The file on disk does not load. The last version that did keeps running.";
            top = problems(ui, area, top, title, &all_told(broken, false));
        }
        if !edit.problems.is_empty() {
            let title = if edit.written {
                "Saved, but it does not run yet."
            } else {
                "Not saved. The file on the server is as it was."
            };
            top = problems(ui, area, top, title, &all_told(&edit.problems, false));
        }
        if let Some((title, why)) = &edit.failure {
            top = problems(ui, area, top, title, why);
        }
        if adopts {
            edit.adopt();
        }
        let unsaved = edit.is_unsaved();
        let mut text = std::mem::take(&mut edit.text);

        let discard = Button::new("Drop my changes", Look::Plain);
        let discard = (unsaved && !held).then_some(&discard);
        let (discards, bottom) = self.file_footer(ui, area, status, discard);
        if discards {
            self.workflows.dialog = Some(Dialog::Discard(name.to_owned()));
        }

        let place =
            Rect::from_min_max(Pos2::new(area.left(), top), Pos2::new(area.right(), bottom));
        let digits = text.split('\n').count().to_string().len() as f32;
        let digit = widgets::text_width(ui, "0", theme::code_font());
        let number_right = if narrow { 9.0 } else { 25.0 } + digits * digit;
        let code = CodeArea {
            // The undo history goes with it: a file of the same name on another server is another.
            id: Id::new(("workflow-file", &self.workflows.server, name)),
            path: name,
            number_right,
            code_left: number_right + 17.0,
            wrap: f32::INFINITY,
            background: theme::mix(theme::background(), theme::PLUTO.overlay, 0.03),
            caret: std::mem::take(&mut self.workflows.files.focus).then_some(0),
            // What was written stays in reach while the permission is briefly unknown.
            editable: (may || unsaved) && !held,
        };
        let (changed, _) = self.code_area(ui, place, code, &mut text);
        if let Some(edit) = self.workflows.edit_mut(name) {
            edit.text = text;
            if changed {
                edit.written_in();
            }
        }
        if changed || adopts {
            self.workflows.change();
        }
        if std::mem::take(&mut self.workflows.files.saves) {
            self.save_workflow_file(name);
        }
        if closes {
            self.drop_workflow_edit(name);
        }
    }

    /// How the open file stands, in a word.
    fn file_status(&self, name: &str, broken: bool) -> &'static str {
        let files = &self.workflows.files;
        let Some(edit) = self.workflows.edit(name) else {
            return "";
        };
        if !self.connected() {
            "Not connected"
        } else if !self.may_change_files() {
            "Read-only"
        } else if !files.current && files.failure.is_none() {
            "Reading the files again\u{2026}"
        } else if self.workflows.is_deleting(name) {
            "Deleting\u{2026}"
        } else if edit.saving.is_some() {
            "Checking\u{2026}"
        } else if edit.is_unsaved() {
            "Unsaved changes"
        } else if edit.written && edit.problems.is_empty() && edit.failure.is_none() && !broken {
            "Saved and running"
        } else {
            ""
        }
    }

    /// What saving does, and how the file stands, under it. Returns whether its button was
    /// clicked, and where it begins.
    fn file_footer(
        &self,
        ui: &Ui,
        area: Rect,
        status: &str,
        discard: Option<&Button>,
    ) -> (bool, f32) {
        let small = font(12.0, Weight::Regular);
        let muted = theme::muted_foreground();
        let width = area.width() - 32.0;
        let about = lines(ui, RUNS, small, muted, width, 4);
        let line = !status.is_empty() || discard.is_some();
        let line = if line { ACTION + 4.0 } else { 0.0 };
        let top = area.bottom() - about.size().y - line - 16.0;
        hairline(ui, area.left(), area.right(), top);
        let at = Pos2::new(area.left() + 16.0, top + 8.0);
        let after = at.y + about.size().y + 4.0;
        ui.painter().galley(at, about, muted);
        let mut right = area.right() - 13.0;
        let mut clicked = false;
        if let Some(button) = discard {
            let id = ui.id().with("definition-discard");
            let (response, end) = button_before(ui, right, after, id, button);
            clicked = response.clicked();
            right = end;
        }
        let place = Rect::from_min_max(Pos2::new(at.x, after), Pos2::new(right, after + ACTION));
        let medium = font(12.0, Weight::Medium);
        widgets::text_in(ui, place, status, medium, theme::foreground());
        (clicked, top)
    }
}

/// A step of the way back, from `left_top`. Returns whether it was clicked, and where it ends.
fn crumb(ui: &Ui, left_top: Pos2, name: &str) -> (bool, f32) {
    let regular = font(14.0, Weight::Regular);
    let width = widgets::text_width(ui, name, regular.clone());
    let place = Rect::from_min_size(left_top, Vec2::new(width + 1.0, 28.0));
    let response = ui.interact(place, ui.id().with(("crumb", name)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, name));
    let colour = if response.hovered() {
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    widgets::text_in(ui, place, name, regular, colour);
    show_focus(ui, &response, place.shrink2(Vec2::new(-3.0, 3.0)), 4);
    (response.clicked(), place.right())
}

/// A file of the list. Returns whether it was clicked.
fn file_row(ui: &Ui, place: Rect, name: &str, defines: &str, broken: bool, unsaved: bool) -> bool {
    let response = ui.interact(place, ui.id().with(("definition", name)), Sense::click());
    let mut told = Vec::new();
    if unsaved {
        told.push(("Unsaved changes", theme::warning_foreground()));
    }
    if broken {
        told.push(("Does not load", theme::error_foreground()));
    }
    response.widget_info(|| {
        let mut label = format!("{name}, {defines}");
        for (one, _) in &told {
            label = format!("{label}, {one}");
        }
        WidgetInfo::labeled(WidgetType::Button, true, label)
    });
    if response.hovered() {
        let fill = theme::alpha(theme::accent(), 0.5);
        let inner = place.shrink(1.0);
        ui.painter().rect_filled(inner, CornerRadius::same(9), fill);
    }
    let mark = Rect::from_min_size(place.min + Vec2::new(12.0, 0.0), Vec2::new(16.0, ROW));
    theme::paint_icon(ui, "code-xml", mark, 16.0, theme::muted_foreground());
    let medium = font(12.0, Weight::Medium);
    let mut right = place.right() - 12.0;
    for (told, colour) in told {
        let width = widgets::text_width(ui, told, medium.clone());
        let line = Rect::from_min_max(
            Pos2::new(right - width, place.top()),
            Pos2::new(right + 1.0, place.bottom()),
        );
        widgets::text_in(ui, line, told, medium.clone(), colour);
        right = line.left() - 12.0;
    }
    let left = mark.right() + 12.0;
    let line = |top: f32| {
        Rect::from_min_max(
            Pos2::new(left, place.top() + top),
            Pos2::new(right, place.top() + top + 20.0),
        )
    };
    let code = theme::code_font();
    widgets::text_in(ui, line(6.0), name, code, theme::foreground());
    let small = font(12.0, Weight::Regular);
    widgets::text_in(ui, line(26.0), defines, small, theme::muted_foreground());
    show_focus(ui, &response, place.shrink(3.0), 8);
    response.clicked()
}

fn all_told(problems: &[Problem], named: bool) -> String {
    let told: Vec<String> = problems.iter().map(|one| told(one, named)).collect();
    told.join("\n")
}

/// A line across the page, from `top`, with a button at its end. Returns whether that was clicked
/// and where the line ends.
fn strip(ui: &Ui, area: Rect, top: f32, text: &str, button: Option<&Button>) -> (bool, f32) {
    let small = font(12.0, Weight::Regular);
    let muted = theme::muted_foreground();
    let room = button.map_or(0.0, |button| button.width(ui) + 12.0);
    // The button goes under the words when it would leave them no room.
    let below = button.is_some() && area.width() - 32.0 - room < 200.0;
    let width = area.width() - 32.0 - if below { 0.0 } else { room };
    let text = lines(ui, text, small, muted, width, 6);
    let beside = if button.is_some() { ACTION } else { 0.0 };
    let height = if below {
        text.size().y + 6.0 + ACTION
    } else {
        text.size().y.max(beside)
    };
    let line = if below { text.size().y } else { height };
    let at = Pos2::new(area.left() + 16.0, top + 8.0 + (line - text.size().y) / 2.0);
    ui.painter().galley(at.round(), text, muted);
    let mut clicked = false;
    if let Some(button) = button {
        let id = ui.id().with(("definition-strip", button.name));
        let at = top + 8.0 + height - ACTION;
        let right = area.right() - 13.0;
        clicked = button_before(ui, right, at, id, button).0.clicked();
    }
    let bottom = top + height + 16.0;
    hairline(ui, area.left(), area.right(), bottom);
    (clicked, bottom + 1.0)
}

/// What is wrong and why, across the page from `top`, which scrolls when there is much of it.
/// Returns where it ends.
fn problems(ui: &mut Ui, area: Rect, top: f32, title: &str, why: &str) -> f32 {
    const MOST: f32 = 128.0;
    let width = area.width() - 32.0;
    let small = font(12.0, Weight::Regular);
    let muted = theme::muted_foreground();
    let colour = theme::error_foreground();
    let title = lines(ui, title, font(12.0, Weight::Medium), colour, width, 4);
    let height = if why.is_empty() {
        0.0
    } else {
        lines(ui, why, small, muted, width, usize::MAX).size().y
    };
    let shown = height.min(MOST);
    let under = top + 8.0 + title.size().y + if shown > 0.0 { 4.0 } else { 0.0 };
    let bottom = under + shown + 8.0;
    let back = Rect::from_min_max(Pos2::new(area.left(), top), Pos2::new(area.right(), bottom));
    let fill = theme::alpha(theme::error(), 0.04);
    ui.painter().rect_filled(back, 0.0, fill);
    let at = Pos2::new(area.left() + 16.0, top + 8.0);
    let id = ui.id().with(("problems", top.to_bits()));
    ui.painter().galley(at, title, colour);
    if shown > 0.0 {
        let place = Rect::from_min_size(Pos2::new(at.x, under), Vec2::new(width + 12.0, shown));
        let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt(id));
        child.set_clip_rect(place.intersect(ui.clip_rect()));
        ScrollArea::vertical()
            .id_salt("why")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let origin = ui.max_rect().min;
                let mut column = Column::new(at.x, origin.y, width);
                column.small(ui, "why", why);
                let size = Vec2::new(width, height);
                ui.allocate_rect(Rect::from_min_size(origin, size), Sense::hover());
            });
    }
    hairline(ui, area.left(), area.right(), bottom);
    bottom + 1.0
}
