//! What opens over the Providers page for a text generator: the wizard that adds or edits one
//! (`TextGeneratorWizard`), the list of its models (`TextGeneratorModelsDialog`) and its removal.
//!
//! "Connect" has the server list the models that the form's settings reach, then saves them. The
//! typed key is forgotten once the server took it, with the form, and when the connection drops.

use eframe::egui::{
    self, CornerRadius, Id, Key, Pos2, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2,
};
use pluto_core::text_generators::{self as wire, Draft, Model, PRESETS, Problem, SavedKey};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{Change, Job, KEY, LIST_MODELS, mark, unknown_words};
use crate::app::App;
use crate::model::{ModelSelection, RETIRED_DRIVERS};
use crate::theme::{self, Weight, font};
use crate::ui::action_editor;
use crate::ui::chat::mcp_sign_in::LOST;
use crate::ui::content_search::paint_spinner;
use crate::ui::providers::DRIVERS;
use crate::ui::providers::add_instance::{Kind, dialog_button_enabled, step_strip_with};
use crate::ui::secret_field::{REDACTED, forget_typing};
use crate::ui::settings::text_input;
use crate::ui::widgets;

pub(super) const GONE: &str = "This text generator no longer exists.";

/// `WizardPopup`.
const WIDTH: f32 = 768.0;
/// `max-w-md`.
const NARROW: f32 = 448.0;
const PAD: f32 = 24.0;
const FIELD: f32 = 28.0;
const FOOTER: f32 = 32.0;
const GAP: f32 = 16.0;
/// Under it a task's model stands below its name, and the services on two lines.
const WIDE: f32 = 520.0;
const STEPS: [&str; 2] = ["Connect", "Use it"];
/// `max-h-80`.
const MODELS_HEIGHT: f32 = 320.0;
/// With more models than this the list has a search field.
const FEW_MODELS: usize = 8;

/// The texts a generator can write: their setting, their name, and what writes them when what is
/// chosen cannot.
const TASKS: [(&str, &str, &str); 2] = [
    (
        "textGenerationModelSelection",
        "Thread titles and other generated text",
        "a coding agent writes these instead",
    ),
    (
        "sourceControlWriterModelSelection",
        "Commit messages, pull requests, and branch names",
        "the text generation model is used instead",
    ),
];
const TASK_MENU: &str = "generator-task:";

/// What is open over the page, one at a time.
pub(super) enum Dialog {
    Form(Box<Form>),
    Models(Models),
    /// Asks before the removal of the generator of this id.
    Remove(String),
}

pub(super) struct Form {
    /// Tells this form's fields from the last one's, whose state egui keeps.
    number: u64,
    /// The generator's, none until a new one is saved: then the form edits that one.
    id: Option<String>,
    added: bool,
    pub(super) draft: Draft,
    step: usize,
    /// The check, then the save on its way. The form is locked meanwhile: what was checked is
    /// what is saved.
    pending: Option<u64>,
    failure: Option<String>,
    /// Another client removed the generator. It stays so: one added since under the same id is
    /// another, which a save would replace.
    gone: bool,
    /// How many models the check found.
    models: usize,
    /// The first field takes the keyboard.
    focus: bool,
    tests: [Option<Test>; TASKS.len()],
    /// The button that the open picker belongs to.
    anchor: Rect,
}

/// A model that was asked to answer.
struct Test {
    number: u64,
    of: ModelSelection,
    answer: Option<Result<(), String>>,
}

pub(super) struct Models {
    number: u64,
    id: String,
    query: String,
}

enum Act {
    Close,
    Step(usize),
    Connect,
    Menu(usize),
    Test(usize),
    Refresh,
    Remove,
}

impl App {
    pub(super) fn open_generator_form(&mut self, id: Option<&str>) {
        let draft = match id {
            Some(id) => match self.generator_entry(id) {
                Some(entry) => Draft::of(entry),
                None => return,
            },
            None => Draft::new(),
        };
        self.text_generators.dialog = Some(Dialog::Form(Box::new(Form {
            number: self.text_generators.number(),
            id: id.map(str::to_owned),
            added: id.is_none(),
            draft,
            step: 0,
            pending: None,
            failure: None,
            gone: false,
            models: 0,
            focus: true,
            tests: Default::default(),
            anchor: Rect::NOTHING,
        })));
    }

    pub(super) fn open_generator_models(&mut self, id: &str) {
        self.text_generators.dialog = Some(Dialog::Models(Models {
            number: self.text_generators.number(),
            id: id.to_owned(),
            query: String::new(),
        }));
    }

    pub(super) fn ask_to_remove_generator(&mut self, id: &str) {
        self.text_generators.dialog = Some(Dialog::Remove(id.to_owned()));
    }

    pub(super) fn close_generator_dialog(&mut self) {
        self.text_generators.dialog = None;
        let picker = self.open_menu.as_deref();
        if picker.is_some_and(|menu| menu.starts_with(TASK_MENU)) {
            self.open_menu = None;
        }
    }

    // The check, the save, the removal and the tests.

    /// Has the server list the models that the form's settings reach (`connect`).
    fn connect_generator(&mut self) {
        let number = self.text_generators.number();
        let settings = &self.state.config["settings"];
        let Some(Dialog::Form(form)) = &self.text_generators.dialog else {
            return;
        };
        if form.pending.is_some() || form.gone || form.draft.problem().is_some() {
            return;
        }
        let latest = form.id.as_deref();
        let latest = latest.and_then(|id| wire::generator(settings, id));
        let input =
            json!({"id": self.form_generator_id(form), "config": form.draft.config(latest)});
        if let Some(Dialog::Form(form)) = &mut self.text_generators.dialog {
            form.pending = Some(number);
            form.failure = None;
        }
        self.send_request(format!("{KEY}check:{number}"), LIST_MODELS, input);
    }

    /// The id of the generator of `form`; for a new one, a free one: selections name a generator
    /// as they do an instance of a provider (`nextTextGeneratorId`).
    fn form_generator_id(&self, form: &Form) -> String {
        if let Some(id) = &form.id {
            return id.clone();
        }
        let settings = &self.state.config["settings"];
        wire::next_id(form.draft.service().id, |id| {
            settings["providerInstances"].get(id).is_some()
                || wire::generator(settings, id).is_some()
                || self.providers().iter().any(|p| p["instanceId"] == id)
                || DRIVERS.iter().any(|driver| driver.0 == id)
                || RETIRED_DRIVERS.contains(&id)
        })
    }

    /// The answer to [`Self::connect_generator`]: the settings are saved when they reach models.
    /// Nothing is once the form was closed.
    pub(super) fn generator_checked(&mut self, number: u64, models: Result<Vec<Model>, String>) {
        let Some(Dialog::Form(form)) = &mut self.text_generators.dialog else {
            return;
        };
        if form.pending != Some(number) {
            return;
        }
        form.pending = None;
        match models {
            Ok(models) => {
                form.models = models.len();
                self.save_generator();
            }
            Err(error) => form.failure = Some(form.draft.without_key(&error)),
        }
    }

    fn save_generator(&mut self) {
        let Some(Dialog::Form(form)) = &self.text_generators.dialog else {
            return;
        };
        let id = self.form_generator_id(form);
        let latest = self.generator_entry(&id);
        if form.id.is_some() && latest.is_none() {
            // The form says so as it is drawn.
            return;
        }
        let mut config = form.draft.config(latest);
        if let Some(Change::Switch(on)) = self.text_generators.job(&id) {
            // Each change writes all of the generator: this one carries the one before it.
            config = wire::switched(&config, on);
        }
        let patch = match &form.id {
            Some(id) => self.generator_update(id, &config),
            None => wire::patch(&id, Some(&config)),
        };
        let job = Job {
            change: Change::Save {
                added: form.id.is_none(),
            },
            name: wire::name(&id, &config),
            id,
            typed: Some(form.draft.clone()),
        };
        let number = self.start_generator_job(job, &patch);
        if let Some(Dialog::Form(form)) = &mut self.text_generators.dialog {
            form.pending = Some(number);
        }
    }

    /// A save was refused: its form says so and can be sent again. Returns whether it is open.
    pub(super) fn generator_dialog_refused(&mut self, number: u64, error: &str) -> bool {
        let Some(Dialog::Form(form)) = &mut self.text_generators.dialog else {
            return false;
        };
        let waits = form.pending == Some(number);
        if waits {
            form.pending = None;
            form.failure = Some(error.to_owned());
        }
        waits
    }

    /// The server took a change. The form that sent it goes on to its second step, read again
    /// from the settings: the typed key is gone. Returns whether it is open.
    pub(super) fn generator_dialog_done(&mut self, number: u64, id: &str) -> bool {
        let saved = self.generator_entry(id).map(Draft::of);
        match (&mut self.text_generators.dialog, saved) {
            (Some(Dialog::Form(form)), Some(saved)) if form.pending == Some(number) => {
                form.pending = None;
                form.id = Some(id.to_owned());
                form.draft = saved;
                form.step = 1;
                true
            }
            _ => false,
        }
    }

    /// The connection dropped: a check or a test on its way has no answer.
    pub(super) fn generator_dialog_lost(&mut self) {
        let Some(Dialog::Form(form)) = &mut self.text_generators.dialog else {
            return;
        };
        let checks = |number| !self.text_generators.jobs.contains_key(&number);
        if form.pending.is_some_and(checks) {
            form.pending = None;
            form.failure = Some(LOST.to_owned());
        }
        for test in form.tests.iter_mut().flatten() {
            test.answer.get_or_insert(Err(LOST.to_owned()));
        }
    }

    /// After each frame: a key stays typed no longer than its form is on screen, and the
    /// connection it was typed for open.
    pub(super) fn settle_generator_form(&mut self) {
        if !self.connected()
            && let Some(Dialog::Form(form)) = &mut self.text_generators.dialog
        {
            form.draft.key = Zeroizing::default();
        }
    }

    fn remove_generator(&mut self, id: &str) {
        self.close_generator_dialog();
        if self.text_generators.job(id) == Some(Change::Remove) {
            return;
        }
        let job = Job {
            change: Change::Remove,
            id: id.to_owned(),
            name: self.generator_name(id),
            typed: None,
        };
        self.start_generator_job(job, &wire::patch(id, None));
    }

    /// Has the model of a task answer a short prompt: some services list their models to anyone,
    /// so this alone proves the key and the model.
    fn test_generator(&mut self, task: usize) {
        let (of, _) = self.task_selection(task);
        let number = self.text_generators.number();
        let Some(Dialog::Form(form)) = &mut self.text_generators.dialog else {
            return;
        };
        if waits(&form.tests[task], &of) {
            return;
        }
        let input = json!({"id": of.instance_id, "test": true, "model": of.model});
        form.tests[task] = Some(Test {
            number,
            of,
            answer: None,
        });
        self.send_request(format!("{KEY}test:{number}"), LIST_MODELS, input);
    }

    pub(super) fn generator_tested(&mut self, number: u64, result: &Result<Value, String>) {
        let Some(Dialog::Form(form)) = &mut self.text_generators.dialog else {
            return;
        };
        let mut tests = form.tests.iter_mut().flatten();
        if let Some(test) = tests.find(|test| test.number == number) {
            test.answer = Some(result.as_ref().map(|_| ()).map_err(Clone::clone));
        }
    }

    /// What writes the texts of a task, and whether that is the text generation model for want of
    /// one of its own.
    fn task_selection(&self, task: usize) -> (ModelSelection, bool) {
        let settings = &self.state.config["settings"];
        let read = |key: &str| {
            let selection = serde_json::from_value::<ModelSelection>(settings[key].clone());
            selection.ok().filter(|s| !s.model.is_empty())
        };
        match read(TASKS[task].0) {
            Some(own) => (own, false),
            None => {
                let general = read(TASKS[0].0);
                let general = general.unwrap_or_else(|| self.composer_model_selection(true));
                (general, task != 0)
            }
        }
    }

    // Drawing.

    /// The dialog that is open, if any, and the picker over it.
    pub(super) fn generator_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        if let Some(Dialog::Models(models)) = &self.text_generators.dialog {
            let id = models.id.clone();
            self.ask_models_once(&id);
        }
        let Some(mut open) = self.text_generators.dialog.take() else {
            return;
        };
        let mut act = match &mut open {
            Dialog::Form(form) => {
                let id = form.id.as_deref();
                form.gone |= id.is_some_and(|id| self.generator_entry(id).is_none());
                self.generator_form(ui, screen, form)
            }
            Dialog::Models(models) => self.generator_models(ui, screen, models),
            Dialog::Remove(id) => self.generator_removal(ui, screen, id),
        };
        self.text_generators.dialog = Some(open);
        self.task_picker(ui);
        // The picker has taken its own Escape already.
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            act = Some(Act::Close);
        }
        match act {
            Some(Act::Close) => self.close_generator_dialog(),
            Some(Act::Connect) => self.connect_generator(),
            Some(Act::Test(task)) => self.test_generator(task),
            Some(Act::Step(step)) => {
                if let Some(Dialog::Form(form)) = &mut self.text_generators.dialog {
                    form.step = step;
                    form.focus = true;
                }
            }
            Some(Act::Menu(task)) => {
                let menu = format!("{TASK_MENU}{}", TASKS[task].0);
                let open = self.open_menu.as_ref() == Some(&menu);
                self.open_menu = (!open).then_some(menu);
            }
            Some(Act::Refresh) => {
                if let Some(Dialog::Models(models)) = &self.text_generators.dialog {
                    let id = models.id.clone();
                    self.ask_models(&id, true);
                }
            }
            Some(Act::Remove) => {
                if let Some(Dialog::Remove(id)) = &self.text_generators.dialog {
                    let id = id.clone();
                    self.remove_generator(&id);
                }
            }
            None => {}
        }
    }

    fn task_picker(&mut self, ui: &mut Ui) {
        let Some(Dialog::Form(form)) = &self.text_generators.dialog else {
            return;
        };
        let (anchor, id) = (form.anchor, form.id.clone());
        let Some(menu) = self.open_menu.clone() else {
            return;
        };
        let setting = menu.strip_prefix(TASK_MENU);
        let Some(task) = TASKS.iter().position(|task| Some(task.0) == setting) else {
            return;
        };
        let (current, _) = self.task_selection(task);
        let chosen = self.writer_picker_popup(ui, anchor, &menu, current, id.as_deref());
        if let Some(chosen) = chosen {
            let value = json!({"instanceId": chosen.instance_id, "model": chosen.model});
            self.save_server_setting(TASKS[task].0, value);
        }
    }

    fn generator_form(&self, ui: &mut Ui, screen: Rect, form: &mut Form) -> Option<Act> {
        let name = form.draft.name();
        let title = if form.added {
            "Add a text generator".to_owned()
        } else {
            format!("Edit {name}")
        };
        let window = Window {
            title: &title,
            about: "Writes thread titles, commit messages, and other short text without starting a coding agent. Your API key is stored on this environment.",
            step: Some(form.step),
            width: WIDTH,
        };
        let mut act = None;
        let asked = window.show(ui, screen, |ui, part| match (part, form.step) {
            (Part::Content, 0) => {
                if self.connect_step(ui, form) {
                    act = Some(Act::Connect);
                }
            }
            (Part::Content, _) => {
                let models = plural(form.models, "model");
                let how = format!(
                    "{name} is connected and lists {models}. Switch any of these to it, or keep what they use now."
                );
                paragraph(ui, &how, theme::muted_foreground());
                for task in 0..TASKS.len() {
                    ui.add_space(GAP);
                    let asked = self.task_row(ui, form, task);
                    act = asked.or(act.take());
                }
            }
            (Part::Footer(mut line), 0) => {
                let waits = form.pending.is_some();
                let label = match (waits, form.draft.is_new()) {
                    (true, _) => "Connecting",
                    (false, true) => "Connect",
                    (false, false) => "Save and continue",
                };
                let ready = !waits && !form.gone && form.draft.problem().is_none();
                if footer_button(ui, &mut line, label, Kind::Primary, ready) {
                    act = Some(Act::Connect);
                }
                if footer_button(ui, &mut line, "Cancel", Kind::Outline, true) {
                    act = Some(Act::Close);
                }
                if waits {
                    paint_spinner(ui, Pos2::new(line.right() - 12.0, line.center().y), 16.0);
                }
            }
            (Part::Footer(mut line), _) => {
                if footer_button(ui, &mut line, "Done", Kind::Primary, true) {
                    act = Some(Act::Close);
                }
                line.set_right(line.left() + button_width(ui, "Back"));
                if footer_button(ui, &mut line, "Back", Kind::GhostMuted, true) {
                    act = Some(Act::Step(0));
                }
            }
        });
        asked.or(act)
    }

    /// `Connect`: the service, its address, its key and the generator's name. Returns whether
    /// Enter sent them.
    fn connect_step(&self, ui: &mut Ui, form: &mut Form) -> bool {
        let id = Id::new(("text-generator-form", form.number));
        let enabled = form.pending.is_none();
        let new = form.draft.is_new();
        let (mut entered, mut edited) = (false, false);
        let mut focus = std::mem::take(&mut form.focus);
        let mut after = |ui: &mut Ui, response: &Response| {
            if std::mem::take(&mut focus) {
                response.request_focus();
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            entered |= response.lost_focus() && enter;
            edited |= response.changed();
        };
        if new {
            if self.services(ui, &mut form.draft, enabled) {
                form.focus = true;
                form.failure = None;
                // The fields of another service.
                ui.ctx().request_repaint();
            }
            ui.add_space(GAP);
        }
        let draft = &mut form.draft;
        if draft.asks_address() {
            let hint = "http://localhost:11434/v1";
            let text = &mut draft.base_url;
            let field = labelled(ui, id.with("url"), "Base URL", text, hint, false, enabled);
            after(ui, &field);
            if draft.problem() == Some(Problem::AddressInvalid) && !field.has_focus() {
                let how =
                    "Enter an http:// or https:// address, without a name, a password or a query.";
                small(ui, how, theme::error_foreground());
            }
            ui.add_space(GAP);
        }
        let label = if draft.needs_key() {
            "API key"
        } else {
            "API key (optional)"
        };
        match draft.saved_key() {
            SavedKey::Reference(source) => {
                heading(ui, label);
                let kept = format!(
                    "Read from a secret source, {source}. It stays as it is, and is not edited here."
                );
                paragraph(ui, &kept, theme::muted_foreground());
            }
            SavedKey::Unread => {
                heading(ui, label);
                let kept = "This version cannot read how the key is set: it stays as it is.";
                paragraph(ui, kept, theme::muted_foreground());
            }
            saved => {
                let hint = if saved == SavedKey::Kept && !draft.loses_key() {
                    REDACTED
                } else {
                    ""
                };
                let text = &mut *draft.key;
                let field = labelled(ui, id.with("key"), label, text, hint, true, enabled);
                after(ui, &field);
            }
        }
        if draft.loses_key() {
            let how = "The server keeps a key for the address it was saved with alone: with another, it forgets this one.";
            small(ui, how, theme::warning_foreground());
        }
        ui.add_space(GAP);
        let hint = match (new, draft.service().base_url.is_empty()) {
            (true, true) => "e.g. My local model".to_owned(),
            _ => draft.name(),
        };
        let text = &mut draft.label;
        let field = labelled(
            ui,
            id.with("label"),
            "Name (optional)",
            text,
            &hint,
            false,
            enabled,
        );
        after(ui, &field);
        let entry = form.id.as_deref().and_then(|id| self.generator_entry(id));
        if let Some(unknown) = entry.and_then(unknown_words) {
            small(ui, &unknown, theme::muted_foreground());
        }
        if edited {
            form.failure = None;
        }
        let wrong = if form.gone {
            Some(GONE)
        } else {
            form.failure.as_deref()
        };
        if let Some(wrong) = wrong {
            ui.add_space(GAP);
            paragraph(ui, wrong, theme::error_foreground());
        }
        entered
    }

    /// The services that a new generator can reach; returns whether another was chosen.
    fn services(&self, ui: &mut Ui, draft: &mut Draft, enabled: bool) -> bool {
        const GAP: f32 = 8.0;
        heading(ui, "Service");
        let width = ui.available_width();
        let columns = if width < WIDE { 2 } else { PRESETS.len() };
        let card = Vec2::new((width + GAP) / columns as f32 - GAP, 72.0);
        let lines = PRESETS.len().div_ceil(columns) as f32;
        let room = Vec2::new(width, lines * (card.y + GAP) - GAP);
        let (grid, _) = ui.allocate_exact_size(room, Sense::hover());
        let mut child = part(ui, grid, "services", enabled);
        let ui = &mut child;
        let mut chosen = false;
        for (index, preset) in PRESETS.iter().enumerate() {
            let (line, column) = ((index / columns) as f32, (index % columns) as f32);
            let at = Vec2::new(column * (card.x + GAP), line * (card.y + GAP));
            let rect = Rect::from_min_size(grid.min + at, card);
            let selected = draft.service().id == preset.id;
            let custom = preset.base_url.is_empty();
            let label = if custom { "Custom" } else { preset.label };
            let response = ui.interact(rect, ui.id().with(("service", index)), Sense::click());
            let kind = egui::WidgetType::RadioButton;
            response
                .widget_info(|| egui::WidgetInfo::selected(kind, ui.is_enabled(), selected, label));
            let lit = selected || response.hovered() || response.has_focus();
            let color = if lit {
                theme::foreground()
            } else {
                theme::muted_foreground()
            };
            let (fill, stroke) = if selected {
                let fill = theme::alpha(theme::primary(), 0.05);
                (fill, Stroke::new(2.0, theme::primary()))
            } else if lit {
                (theme::overlay(0.05), Stroke::new(1.0, theme::input()))
            } else {
                (theme::control_surface(), Stroke::new(1.0, theme::input()))
            };
            let radius = CornerRadius::same(10);
            let painter = ui.painter();
            painter.rect(rect, radius, fill, stroke, StrokeKind::Inside);
            let icon = Rect::from_center_size(rect.center() - Vec2::Y * 12.0, Vec2::splat(20.0));
            if custom {
                theme::paint_icon(ui, "server", icon, 20.0, color);
            } else {
                let of = json!({"kind": preset.kind, "baseUrl": preset.base_url});
                self.paint_provider_mark(ui, mark(&of), icon.min, 1.0);
            }
            let medium = font(14.0, Weight::Medium);
            let wide = widgets::text_width(ui, label, medium.clone());
            let at = Pos2::new(rect.center().x - wide / 2.0, rect.bottom() - 32.0);
            widgets::text(ui, at, label, medium, color, 20.0);
            if response.clicked() && !selected {
                draft.choose(index);
                chosen = true;
            }
        }
        chosen
    }

    /// `TextGenerationTaskPicker`: a task, what writes it, and "Test" beside a generator's model.
    fn task_row(&self, ui: &mut Ui, form: &mut Form, task: usize) -> Option<Act> {
        let (key, label, instead) = TASKS[task];
        let (selection, follows) = self.task_selection(task);
        let test = form.tests[task].as_ref();
        let test = test.filter(|test| test.of == selection);
        let (says, color) = match test.and_then(|test| test.answer.as_ref()) {
            Some(Err(error)) => (Some(error.clone()), theme::error_foreground()),
            Some(Ok(())) => (
                Some(format!("{} answered. It works.", selection.model)),
                theme::muted_foreground(),
            ),
            None => {
                let status = self.writer_status(&selection, instead);
                let follows = follows.then(|| "Follows the text generation model".to_owned());
                (status.or(follows), theme::muted_foreground())
            }
        };
        let waits = waits(&form.tests[task], &selection);
        let testable = self.generator_entry(&selection.instance_id).is_some();
        let testing = if testable {
            widgets::outline_button_width(ui, false, "Test") + 8.0
        } else {
            0.0
        };

        let width = ui.available_width();
        let wide = width >= WIDE;
        let words = if wide { width * 0.5 } else { width };
        let regular = |size: f32| font(size, Weight::Regular);
        let title = widgets::galley(ui, label, regular(14.0), theme::foreground(), 20.0, words);
        let says = says.map(|says| widgets::galley(ui, &says, regular(12.0), color, 16.0, words));
        let text = title.size().y + says.as_ref().map_or(0.0, |says| says.size().y + 2.0);
        let height = if wide {
            text.max(FIELD)
        } else {
            text + 6.0 + FIELD
        };
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let top = if wide {
            row.center().y - text / 2.0
        } else {
            row.top()
        };
        let under = top + title.size().y + 2.0;
        ui.painter()
            .galley(Pos2::new(row.left(), top), title, theme::foreground());
        if let Some(says) = says {
            ui.painter()
                .galley(Pos2::new(row.left(), under), says, color);
        }

        let center = if wide {
            row.center().y
        } else {
            row.bottom() - FIELD / 2.0
        };
        let line = Rect::from_min_max(
            Pos2::new(row.right() - words.min(width - 16.0), center - FIELD / 2.0),
            Pos2::new(row.right(), center + FIELD / 2.0),
        );
        let mut act = None;
        if testable {
            let button = Rect::from_min_max(
                Pos2::new(line.right() - testing + 8.0, center - 12.0),
                Pos2::new(line.right(), center + 12.0),
            );
            // Its label gives way to a spinner: the row keeps its width.
            let label = if waits { "" } else { "Test" };
            let id = ("generator-test", key);
            let corners = CornerRadius::same(theme::CONTROL_RADIUS);
            let mut child = part(ui, button, id, !waits);
            let response = widgets::outline_button(&mut child, button, id, None, label, corners);
            if waits {
                paint_spinner(ui, button.center(), 14.0);
            }
            if response.on_hover_text("Test this model").clicked() {
                act = Some(Act::Test(task));
            }
        }

        let (model, icon) = self.writer_label(&selection);
        let menu = format!("{TASK_MENU}{key}");
        let open = self.open_menu.as_ref() == Some(&menu);
        let marked = if icon.is_some() { 23.0 } else { 0.0 };
        let room = line.width() - testing - marked - 38.0;
        let medium = font(14.0, Weight::Medium);
        let muted = theme::muted_foreground();
        let model = widgets::galley_truncated(ui, &model, medium, muted, 20.0, room);
        let size = Vec2::new(marked + model.size().x + 38.0, FIELD);
        // Beside its name it ends where the row does, under it it starts there.
        let left = if wide {
            line.right() - testing - size.x
        } else {
            row.left() - 10.0
        };
        let button = Rect::from_min_size(Pos2::new(left, line.top()), size);
        let response = ui.interact(button, ui.id().with(&menu), Sense::click());
        let kind = egui::WidgetType::ComboBox;
        response.widget_info(|| egui::WidgetInfo::labeled(kind, ui.is_enabled(), label));
        if response.hovered() || response.has_focus() || open {
            let radius = CornerRadius::same(8);
            ui.painter().rect_filled(button, radius, theme::accent());
        }
        let mut x = button.left() + 10.0;
        if let Some(icon) = icon {
            let place = Rect::from_min_size(Pos2::new(x, line.top()), Vec2::new(16.0, FIELD));
            theme::paint_icon(ui, icon, place, 16.0, muted);
            x += marked;
        }
        let end = Pos2::new(x + model.size().x + 4.0, line.top());
        ui.painter()
            .galley(Pos2::new(x, line.top() + 4.0), model, muted);
        let place = Rect::from_min_size(end, Vec2::new(14.0, FIELD));
        theme::paint_icon(ui, "chevron-down", place, 14.0, muted);
        if open {
            form.anchor = button;
        }
        if response.clicked() {
            act = Some(Act::Menu(task));
        }
        act
    }

    fn generator_models(&self, ui: &mut Ui, screen: Rect, open: &mut Models) -> Option<Act> {
        if self.generator_entry(&open.id).is_none() {
            // Removed by another client.
            return Some(Act::Close);
        }
        let title = format!("{} models", self.generator_name(&open.id));
        let list = self.text_generators.lists.get(&open.id);
        let waits = list.is_none_or(|list| list.pending.is_some());
        let answer = list.and_then(|list| list.answer.as_ref());
        // A failure that is being asked again is not one yet.
        let answer = answer.filter(|answer| answer.is_ok() || !waits);
        let about = match answer {
            None => "Loading the model list.".to_owned(),
            Some(Err(_)) => "The model list couldn't load.".to_owned(),
            Some(Ok(models)) => {
                let count = plural(models.len(), "model");
                format!("{count} available. Pick one in a text generation model picker.")
            }
        };
        let window = Window {
            title: &title,
            about: &about,
            step: None,
            width: NARROW,
        };
        let mut act = None;
        let asked = window.show(ui, screen, |ui, part| match part {
            Part::Content => match answer {
                None => {
                    let room = Vec2::new(ui.available_width(), 24.0);
                    let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
                    paint_spinner(ui, rect.left_center() + Vec2::X * 8.0, 16.0);
                }
                Some(Err(error)) => {
                    paragraph(ui, error, theme::error_foreground());
                }
                Some(Ok(models)) => model_list(ui, models, open),
            },
            Part::Footer(mut line) => {
                if footer_button(ui, &mut line, "Done", Kind::Primary, true) {
                    act = Some(Act::Close);
                }
                if footer_button(ui, &mut line, "Refresh", Kind::Outline, !waits) {
                    act = Some(Act::Refresh);
                }
                if waits && answer.is_some() {
                    paint_spinner(ui, Pos2::new(line.right() - 12.0, line.center().y), 16.0);
                }
            }
        });
        asked.or(act)
    }

    fn generator_removal(&self, ui: &mut Ui, screen: Rect, id: &str) -> Option<Act> {
        let Some(entry) = self.generator_entry(id) else {
            return Some(Act::Close);
        };
        let environment = self.environment_label();
        let key = match wire::saved_key(entry) {
            SavedKey::Kept => format!("This deletes the API key stored on {environment}. "),
            _ => String::new(),
        };
        let about = format!(
            "{key}Anything set to use this generator falls back to the text generation model."
        );
        let window = Window {
            title: &format!("Remove {}?", wire::name(id, entry)),
            about: &about,
            step: None,
            width: NARROW,
        };
        let mut act = None;
        let asked = window.show(ui, screen, |ui, part| {
            let Part::Footer(line) = part else {
                return;
            };
            let remove = action_editor::footer_rect(ui, line.right(), line.top(), "Remove");
            let kind = action_editor::Kind::DestructiveFill;
            if action_editor::footer_button(ui, remove, "Remove", kind) {
                act = Some(Act::Remove);
            }
            let mut line = line.with_max_x(remove.left() - 8.0);
            if footer_button(ui, &mut line, "Cancel", Kind::Outline, true) {
                act = Some(Act::Close);
            }
        });
        asked.or(act)
    }
}

/// Whether the model `of` was asked to answer and has not yet.
fn waits(test: &Option<Test>, of: &ModelSelection) -> bool {
    let test = test.as_ref();
    test.is_some_and(|test| test.of == *of && test.answer.is_none())
}

fn plural(count: usize, what: &str) -> String {
    let end = if count == 1 { "" } else { "s" };
    format!("{count} {what}{end}")
}

/// `TextGeneratorModelList`. Only the rows in sight are laid out: OpenRouter has hundreds.
fn model_list(ui: &mut Ui, models: &[Model], open: &mut Models) {
    if models.len() > FEW_MODELS {
        let room = Vec2::new(ui.available_width(), FIELD);
        let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
        let id = Id::new(("text-generator-models", open.number));
        let first = !ui.ctx().memory(|memory| memory.had_focus_last_frame(id));
        let nothing = ui.ctx().memory(|memory| memory.focused().is_none());
        let named = ("Search models", "Search models");
        let search = text_input(ui, rect, &mut open.query, named, |edit| edit.id(id));
        if first && nothing {
            search.request_focus();
        }
        ui.add_space(8.0);
    }
    let needle = open.query.trim().to_lowercase();
    let holds = |text: &str| text.to_lowercase().contains(&needle);
    let shown: Vec<&Model> = models
        .iter()
        .filter(|model| needle.is_empty() || holds(&model.id) || holds(&model.name))
        .collect();
    if shown.is_empty() {
        paragraph(ui, "No models match.", theme::muted_foreground());
        return;
    }
    // One height for all: with two lines when a name differs from its id.
    let named = models.iter().any(|model| model.name != model.id);
    let row = if named { 52.0 } else { 36.0 };
    let width = ui.available_width();
    let height = (shown.len() as f32 * row).min(MODELS_HEIGHT);
    let (card, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let stroke = Stroke::new(1.0, theme::input());
    let radius = CornerRadius::same(10);
    ui.painter()
        .rect_stroke(card, radius, stroke, StrokeKind::Inside);
    let mut child = part(ui, card.shrink(1.0), "models", true);
    child.set_clip_rect(card.shrink(1.0).intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing = Vec2::ZERO;
    ScrollArea::vertical()
        .id_salt(("text-generator-models", open.number))
        .auto_shrink([false, false])
        .show_rows(&mut child, row, shown.len(), |ui, range| {
            for index in range {
                let model = shown[index];
                let room = Vec2::new(ui.available_width(), row);
                let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
                if index > 0 {
                    let line = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 1.0));
                    ui.painter().rect_filled(line, 0.0, theme::overlay(0.05));
                }
                let two = model.name != model.id;
                let text = if two { 36.0 } else { 20.0 };
                let at = Pos2::new(rect.left() + 12.0, rect.center().y - text / 2.0);
                let wide = rect.width() - 24.0;
                let color = theme::foreground();
                let regular = font(14.0, Weight::Regular);
                let name = widgets::galley_truncated(ui, &model.name, regular, color, 20.0, wide);
                ui.painter().galley(at, name, color);
                if two {
                    let color = theme::muted_foreground();
                    let mono = egui::FontId::monospace(12.0);
                    let id = widgets::galley_truncated(ui, &model.id, mono, color, 16.0, wide);
                    ui.painter().galley(at + Vec2::Y * 20.0, id, color);
                }
            }
        });
}

/// A child that draws in `rect` and takes no room; faded and inert when not `enabled`.
fn part(ui: &mut Ui, rect: Rect, id: impl egui::AsId, enabled: bool) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(id));
    if !enabled {
        child.disable();
    }
    child
}

/// Wrapped text of the dialog's width.
fn paragraph(ui: &mut Ui, text: &str, color: egui::Color32) {
    let regular = font(14.0, Weight::Regular);
    let galley = widgets::galley(ui, text, regular, color, 20.0, ui.available_width());
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

/// A note under a field.
fn small(ui: &mut Ui, text: &str, color: egui::Color32) {
    ui.add_space(6.0);
    let regular = font(12.0, Weight::Regular);
    let galley = widgets::galley(ui, text, regular, color, 16.0, ui.available_width());
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

fn heading(ui: &mut Ui, text: &str) {
    let room = Vec2::new(ui.available_width(), 26.0);
    let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
    let medium = font(14.0, Weight::Medium);
    widgets::text(ui, rect.min, text, medium, theme::foreground(), 20.0);
}

/// A label and its field. A `secret` is masked, and out of the undo history.
fn labelled(
    ui: &mut Ui,
    id: Id,
    label: &str,
    text: &mut String,
    placeholder: &str,
    secret: bool,
    enabled: bool,
) -> Response {
    heading(ui, label);
    let room = Vec2::new(ui.available_width(), FIELD);
    let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
    let mut child = part(ui, rect, id, enabled);
    let response = text_input(&mut child, rect, text, (label, placeholder), |edit| {
        edit.id(id).password(secret)
    });
    if secret {
        forget_typing(ui.ctx(), id);
    }
    response
}

fn button_width(ui: &Ui, label: &str) -> f32 {
    (widgets::text_width(ui, label, font(14.0, Weight::Medium)) + 24.0).ceil()
}

/// A button at the end of `line`, which it shortens; returns whether it was clicked.
fn footer_button(ui: &mut Ui, line: &mut Rect, label: &str, kind: Kind, enabled: bool) -> bool {
    let size = Vec2::new(button_width(ui, label), FOOTER);
    let rect = Rect::from_min_size(Pos2::new(line.right() - size.x, line.top()), size);
    line.set_right(rect.left() - 8.0);
    dialog_button_enabled(ui, rect, label, None, kind, enabled)
}

/// Which part of a dialog is being drawn.
enum Part {
    /// In a layout of the content's width.
    Content,
    /// On a line at the bottom.
    Footer(Rect),
}

/// The frame of a dialog.
struct Window<'a> {
    title: &'a str,
    about: &'a str,
    /// The wizard's step, for one that has some.
    step: Option<usize>,
    width: f32,
}

impl Window<'_> {
    /// Draws the dialog over `screen`, no wider than it lets it be, with a content that scrolls
    /// when it is higher than the window. Returns what its cross or its steps ask.
    fn show(&self, ui: &mut Ui, screen: Rect, mut draw: impl FnMut(&mut Ui, Part)) -> Option<Act> {
        let id = Id::new("text-generator-dialog");
        let mut act = None;
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min);
        area.show(ui.ctx(), |ui| {
            // The page behind stays inert to the pointer and the keyboard, and nothing typed is lost
            // to a click beside the dialog.
            let (backdrop, _) = widgets::dialog_backdrop(ui, screen.size());
            let veil = theme::alpha(theme::background(), 200.0 / 255.0);
            ui.painter().rect_filled(backdrop, 0.0, veil);

            let width = self.width.min(screen.width() - 32.0);
            let inner = width - 2.0 * PAD;
            let (color, muted) = (theme::foreground(), theme::muted_foreground());
            let bold = font(18.0, Weight::SemiBold);
            let regular = font(14.0, Weight::Regular);
            let title = widgets::galley_truncated(ui, self.title, bold, color, 24.0, inner - 28.0);
            let about = widgets::galley(ui, self.about, regular, muted, 20.0, inner);
            let above = PAD + 28.0;
            let strip = above + about.size().y + GAP;
            let header = strip + if self.step.is_some() { 44.0 + GAP } else { 0.0 };
            let bottom = GAP + FOOTER + PAD;
            // The content's height is known once it is drawn: another pass places it before it
            // shows.
            let height_id = id.with("height");
            let known: f32 = ui.data(|data| data.get_temp(height_id)).unwrap_or(0.0);
            let room = (screen.height() - 48.0 - header - bottom).max(80.0);
            let shown = known.min(room);
            let size = Vec2::new(width, header + shown + bottom);
            let min = Rect::from_center_size(screen.center(), size).min.round();
            let frame = Rect::from_min_size(min, size);
            ui.painter().rect(
                frame,
                CornerRadius::same(18),
                theme::shade(12),
                Stroke::new(1.0, theme::input()),
                StrokeKind::Inside,
            );
            let left = frame.left() + PAD;
            let at = Pos2::new(left, frame.top() + PAD - 2.0);
            ui.painter().galley(at, title, color);
            let at = Pos2::new(left, frame.top() + above);
            ui.painter().galley(at, about, muted);
            let cross = Rect::from_min_size(
                Pos2::new(frame.right() - 41.0, frame.top() + 9.0),
                Vec2::splat(32.0),
            );
            if widgets::icon_button(ui, cross, "close", "x", 16.0, muted, "Close").clicked() {
                act = Some(Act::Close);
            }
            if let Some(step) = self.step {
                let place = Pos2::new(left, frame.top() + strip);
                let place = Rect::from_min_size(place, Vec2::new(inner, 44.0));
                let chosen = step_strip_with(ui, place, &STEPS, &[], step, |index| index > step);
                if let Some(chosen) = chosen.filter(|chosen| *chosen != step) {
                    act = Some(Act::Step(chosen));
                }
            }

            let content = Rect::from_min_size(
                Pos2::new(left, frame.top() + header),
                Vec2::new(inner, shown),
            );
            // The scroll bar stands in the padding, beside the fields.
            let scrolled = Rect::from_min_max(content.min, content.max + Vec2::X * (PAD - 6.0));
            let mut child = part(ui, scrolled, "content", true);
            // The fields' borders stand on the edge.
            child.set_clip_rect(content.expand2(Vec2::new(PAD - 2.0, 1.0)));
            let drawn = ScrollArea::vertical()
                .id_salt("text-generator-dialog")
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.set_max_width(inner);
                    draw(ui, Part::Content);
                });
            let height = drawn.content_size.y;
            if (height - known).abs() > 0.5 {
                ui.data_mut(|data| data.insert_temp(height_id, height));
                ui.ctx().request_discard("the dialog's height is known");
            }
            let line = Rect::from_min_size(
                Pos2::new(left, content.bottom() + GAP),
                Vec2::new(inner, FOOTER),
            );
            draw(ui, Part::Footer(line));
        });
        act
    }
}
