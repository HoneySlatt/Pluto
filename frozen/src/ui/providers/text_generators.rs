//! Text generators (T3's `TextGeneratorsSettings.tsx`, `textGenerators.ts`): the APIs that write
//! titles, branch names, commit and pull request texts without starting an agent. Their list on
//! the Providers page, and their models wherever the client picks the model of a text.
//!
//! The server holds them and their keys. This module keeps what was asked and what is on its way.
//! A change enters the client's copy of the settings once the server took it, from its answer,
//! where a key is a mark; the key typed here lives in the form and in the requests alone. `dialogs`
//! draws what opens over the page; `pluto_core::text_generators` reads the settings.
//!
//! Not ported: the voice transcripts' model, for this client has no dictation, and the choice of a
//! secret source for a key: a reference that is there is kept and named.

mod dialogs;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use eframe::egui::{Pos2, Rect, Ui, Vec2};
use pluto_core::text_generators::{self as wire, Brand, Draft, Kind, Model};
use serde_json::{Value, json};

use super::{DRIVERS, GUTTER, WIDTH, ghost_button, section_title};
use crate::app::App;
use crate::model::ModelSelection;
use crate::theme::{Weight, font};
use crate::ui::chat::mcp_sign_in::LOST;
use crate::ui::context_menu::{self, Item};
use crate::ui::pickers::provider_icon;
use crate::ui::server_settings::Place;
use crate::ui::settings::{Control, PROVIDERS_PAGE, Row, RowAction};
use crate::ui::toasts::{Kind as Tone, Toast};
use crate::ui::widgets;
use dialogs::Dialog;

const KEY: &str = "text-generators:";
const LIST_MODELS: &str = "server.listTextGeneratorModels";
/// The id of their section, for the settings' search.
pub(crate) const TEXT_GENERATORS: &str = "text-generators";
/// The ids of the generators' rows, before their own.
pub(crate) const GENERATOR_ROW: &str = "text-generator:";
const UNREADABLE: &str = "The server's answer cannot be read.";

/// What the page and the pickers keep of the generators.
#[derive(Default)]
pub(crate) struct TextGenerators {
    /// Counts the requests, so that a late answer changes nothing newer.
    sent: u64,
    /// The models that each generator lists, by its id. They go with it.
    lists: BTreeMap<String, List>,
    /// The changes on their way, by their request's number.
    jobs: BTreeMap<u64, Job>,
    dialog: Option<Dialog>,
    /// The open menu of a generator's row.
    menu: Option<(String, context_menu::State)>,
}

struct List {
    /// The settings that it was asked under: with others it is asked again.
    of: [Value; 3],
    pending: Option<u64>,
    /// The last answer, still shown while another is on its way.
    answer: Option<Result<Vec<Model>, String>>,
}

/// A change on its way.
struct Job {
    change: Change,
    id: String,
    /// As a toast calls it, whatever becomes of it meanwhile.
    name: String,
    /// The form that it came from: a refusal is said without the key typed there.
    typed: Option<Draft>,
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Switch(bool),
    Save { added: bool },
    Remove,
}

impl TextGenerators {
    fn number(&mut self) -> u64 {
        self.sent += 1;
        self.sent
    }

    pub(crate) fn dialog_open(&self) -> bool {
        self.dialog.is_some() || self.menu.is_some()
    }

    /// Another server: nothing of the last one's stays, a typed key least of all. The count goes
    /// on, so that no number serves twice.
    pub(crate) fn forget_server(&mut self) {
        *self = Self {
            sent: self.sent,
            ..Self::default()
        };
    }

    fn job(&self, id: &str) -> Option<Change> {
        let mut jobs = self.jobs.values().filter(|job| job.id == id);
        jobs.next().map(|job| job.change)
    }

    #[cfg(test)]
    fn holds_key(&self, key: &str) -> bool {
        let typed = self.jobs.values().filter_map(|job| job.typed.as_ref());
        let form = match &self.dialog {
            Some(Dialog::Form(form)) => Some(&form.draft),
            _ => None,
        };
        typed.chain(form).any(|draft| draft.key.contains(key))
    }
}

/// What the model list of a generator depends on.
fn list_inputs(entry: &Value) -> [Value; 3] {
    ["kind", "baseUrl", "apiKey"].map(|field| entry[field].clone())
}

/// The agent whose mark a generator's service has in this client.
fn mark(entry: &Value) -> &'static str {
    match wire::brand(entry) {
        Brand::OpenAi => "codex",
        Brand::Anthropic => "claudeAgent",
        Brand::Ollama => "ollama",
        // No logo of theirs is bundled: `provider_icon` has a neutral mark for them.
        Brand::OpenRouter => "openrouter",
        Brand::Other => "openaiCompatible",
    }
}

/// The names of a generator's unknown settings, as a sentence.
fn unknown_words(entry: &Value) -> Option<String> {
    let kept = "stays as it is";
    if let Kind::Unknown(kind) = wire::kind(entry) {
        let service = if kind.is_empty() {
            "It names no service".to_owned()
        } else {
            format!("This version does not know its service, {kind}")
        };
        return Some(format!("{service}: it {kept}."));
    }
    let fields = wire::unknown_fields(entry);
    let named = fields.join(", ");
    match fields.len() {
        0 => None,
        1 => Some(format!(
            "This version does not know its setting {named}: it {kept}."
        )),
        _ => Some(format!(
            "This version does not know its settings {named}: they stay as they are."
        )),
    }
}

impl App {
    fn generator_entry(&self, id: &str) -> Option<&Value> {
        wire::generator(&self.state.config["settings"], id)
    }

    fn generator_name(&self, id: &str) -> String {
        let entry = self.generator_entry(id);
        entry.map_or_else(|| id.to_owned(), |entry| wire::name(id, entry))
    }

    /// The mark of the generator that a settings row lists, before its title.
    pub(crate) fn generator_row_mark(&self, row: &str) -> Option<&'static str> {
        let id = row.strip_prefix(GENERATOR_ROW)?;
        self.generator_entry(id).map(mark)
    }

    // What picks the model of a text.

    /// The button of a model that writes texts: a generator's, or an agent's.
    pub(crate) fn writer_label(
        &self,
        selection: &ModelSelection,
    ) -> (String, Option<&'static str>) {
        let Some(entry) = self.generator_entry(&selection.instance_id) else {
            return self.model_label(selection);
        };
        let list = self.text_generators.lists.get(&selection.instance_id);
        let listed = list.and_then(|list| list.answer.as_ref()?.as_ref().ok());
        let model = listed.and_then(|models| models.iter().find(|m| m.id == selection.model));
        let label = model.map_or(&selection.model, |model| &model.name).clone();
        (label, provider_icon(mark(entry)).map(|(icon, _)| icon))
    }

    /// Its traits; a generator's models have none.
    pub(crate) fn writer_traits(&self, selection: &ModelSelection) -> Option<String> {
        if self.generator_entry(&selection.instance_id).is_some() {
            return None;
        }
        self.traits_label(selection)
    }

    /// Why the server does not use `selection`, and what writes `instead`: its generator is off,
    /// or nothing answers to its id any more. None from a server without generators.
    pub(crate) fn writer_status(
        &self,
        selection: &ModelSelection,
        instead: &str,
    ) -> Option<String> {
        let settings = &self.state.config["settings"];
        let id = selection.instance_id.as_str();
        wire::generators(settings)?;
        if let Some(entry) = wire::generator(settings, id) {
            let name = wire::name(id, entry);
            return (!wire::is_on(entry)).then(|| format!("{name} is off: {instead}."));
        }
        let agent = self.providers().is_empty()
            || self.providers().iter().any(|p| p["instanceId"] == id)
            || settings["providerInstances"].get(id).is_some()
            || DRIVERS.iter().any(|driver| driver.0 == id);
        (!agent).then(|| format!("What ran this model was removed: {instead}."))
    }

    /// The model picker of a text: the agents that write some, and the generators that are on
    /// (`useTextGenerationTargets`). `connected` is the generator that was just connected: the
    /// picker opens on it when what writes now has no model to offer.
    pub(crate) fn writer_picker_popup(
        &mut self,
        ui: &mut Ui,
        anchor: Rect,
        menu: &str,
        current: ModelSelection,
        connected: Option<&str>,
    ) -> Option<ModelSelection> {
        if self.open_menu.as_deref() != Some(menu) {
            return None;
        }
        self.ask_generator_models();
        let offered = self.writers(&current);
        if self.picker_provider.is_none() {
            let of = |id: &str| offered.iter().find(|p| p["instanceId"] == id);
            let ready = |p: &&Value| p["status"] == "ready";
            let models = |p: &&Value| p["models"].as_array().is_some_and(|m| !m.is_empty());
            let now = of(&current.instance_id);
            let offers = now.filter(ready).filter(models).is_some();
            let connected = connected.filter(|id| !offers && of(id).is_some());
            // What wrote it is off or gone: the picker opens on the first that can.
            let first = || offered.iter().find(ready).filter(|_| now.is_none());
            self.picker_provider = connected
                .or_else(|| first()?["instanceId"].as_str())
                .map(str::to_owned);
        }
        // The picker lists the providers of the server's config: it is lent this list meanwhile.
        let config = &mut self.state.config;
        let providers = std::mem::replace(&mut config["providers"], Value::Array(offered));
        let chosen = self.model_picker_popup(ui, anchor, menu, current, true, true, None);
        self.state.config["providers"] = providers;
        if self.open_menu.as_deref() != Some(menu) {
            // The next opening asks again those that failed.
            let lists = &mut self.text_generators.lists;
            lists.retain(|_, list| !matches!(list.answer, Some(Err(_))));
        }
        chosen
    }

    /// The providers that write texts, then a stand-in for each generator that is on
    /// (`textGeneratorSnapshot`). It never leaves the pickers.
    fn writers(&self, current: &ModelSelection) -> Vec<Value> {
        let generators = wire::generators(&self.state.config["settings"]);
        let named = |id: &Value| {
            let id = id.as_str().unwrap_or_default();
            generators.is_some_and(|generators| generators.contains_key(id))
        };
        // The server takes a generator before a provider of the same id.
        let agents = self
            .providers()
            .iter()
            .filter(|p| p["supportsTextGeneration"] != false && !named(&p["instanceId"]));
        let on = generators.into_iter().flatten();
        let on = on.filter(|(_, entry)| wire::is_on(entry));
        let stand_ins = on.map(|(id, entry)| {
            let list = self.text_generators.lists.get(id);
            let answer = list.and_then(|list| list.answer.as_ref());
            let mut models: Vec<Value> = Vec::new();
            if let Some(Ok(listed)) = answer {
                models.extend(listed.iter().map(|m| json!({"slug": m.id, "name": m.name})));
            }
            // The chosen model stays there while the list loads, and when it leaves the list.
            let chosen = Some(&current.model)
                .filter(|model| current.instance_id == *id && !model.is_empty())
                .filter(|model| !models.iter().any(|m| m["slug"] == model.as_str()));
            models.extend(chosen.map(|model| json!({"slug": model, "name": model})));
            let failure = answer.and_then(|answer| answer.as_ref().err());
            json!({
                "instanceId": id,
                "driver": mark(entry),
                "displayName": wire::name(id, entry),
                "enabled": true,
                "installed": true,
                "status": if failure.is_some() { "error" } else { "ready" },
                "message": failure,
                "auth": {"status": "unknown"},
                "models": models,
            })
        });
        agents.cloned().chain(stand_ins).collect()
    }

    // What is asked of the server.

    /// Asks each generator that is on for its models, once for what its settings now hold.
    fn ask_generator_models(&mut self) {
        let settings = &self.state.config["settings"];
        let Some(generators) = wire::generators(settings) else {
            return;
        };
        let lists = &mut self.text_generators.lists;
        lists.retain(|id, _| generators.contains_key(id));
        let missing = generators.iter().filter(|(id, entry)| {
            let known = lists.get(*id);
            wire::is_on(entry) && known.is_none_or(|list| list.of != list_inputs(entry))
        });
        let missing: Vec<String> = missing.map(|(id, _)| id.clone()).collect();
        for id in missing {
            self.ask_models(&id, false);
        }
    }

    /// Asks a generator for its models unless they are known, or asked for already.
    fn ask_models_once(&mut self, id: &str) {
        let of = self.generator_entry(id).map(list_inputs);
        let known = self.text_generators.lists.get(id).map(|list| &list.of);
        if known != of.as_ref() {
            self.ask_models(id, false);
        }
    }

    /// Asks a generator for its models; with `refresh` the server asks its service again.
    fn ask_models(&mut self, id: &str, refresh: bool) {
        let Some(of) = self.generator_entry(id).map(list_inputs) else {
            return;
        };
        let number = self.text_generators.number();
        let last = self.text_generators.lists.remove(id);
        let list = List {
            answer: last.filter(|list| list.of == of).and_then(|l| l.answer),
            of,
            pending: Some(number),
        };
        self.text_generators.lists.insert(id.to_owned(), list);
        let mut input = json!({"id": id});
        if refresh {
            input["refresh"] = json!(true);
        }
        self.send_request(format!("{KEY}models:{number}"), LIST_MODELS, input);
    }

    /// Sends a change of the settings; returns its number.
    fn start_generator_job(&mut self, job: Job, patch: &Value) -> u64 {
        let number = self.text_generators.number();
        self.text_generators.jobs.insert(number, job);
        self.send_request(
            format!("{KEY}job:{number}"),
            "server.updateSettings",
            json!({"patch": patch}),
        );
        number
    }

    /// The patch that writes `config` over a generator that is there.
    fn generator_update(&self, id: &str, config: &Value) -> Value {
        wire::update_patch(id, config, self.capability("textGeneratorUpdates"))
    }

    fn switch_generator(&mut self, id: &str, on: bool) {
        // One change of a generator at a time: each writes all of it.
        if self.text_generators.job(id).is_some() {
            return;
        }
        let Some(entry) = self.generator_entry(id) else {
            return;
        };
        let patch = self.generator_update(id, &wire::switched(entry, on));
        let job = Job {
            change: Change::Switch(on),
            id: id.to_owned(),
            name: self.generator_name(id),
            typed: None,
        };
        self.start_generator_job(job, &patch);
    }

    /// The answers to what this module asked.
    pub(crate) fn text_generators_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        let Some((what, number)) = key
            .strip_prefix(KEY)
            .and_then(|key| key.split_once(':'))
            .and_then(|(what, number)| Some((what, number.parse::<u64>().ok()?)))
        else {
            return false;
        };
        match what {
            "models" => {
                let mut lists = self.text_generators.lists.values_mut();
                if let Some(list) = lists.find(|list| list.pending == Some(number)) {
                    list.pending = None;
                    list.answer = Some(read_models(result));
                }
            }
            "check" => self.generator_checked(number, read_models(result)),
            "test" => self.generator_tested(number, result),
            "job" => self.generator_job_result(number, result),
            _ => {}
        }
        true
    }

    fn generator_job_result(&mut self, number: u64, result: &Result<Value, String>) {
        let Some(job) = self.text_generators.jobs.remove(&number) else {
            return;
        };
        let error = match result {
            Ok(answer) => {
                // As the server keeps it, its key a mark; none once another client removed it.
                let entry = match job.change {
                    Change::Remove => None,
                    _ => wire::generator(answer, &job.id).cloned(),
                };
                let gone = entry.is_none() && job.change != Change::Remove;
                wire::keep(&mut self.state.config["settings"], &job.id, entry);
                if matches!(job.change, Change::Save { .. }) {
                    // Another key may list others, and its mark is the same.
                    self.text_generators.lists.remove(&job.id);
                }
                if !gone {
                    self.generator_job_done(number, job);
                    return;
                }
                dialogs::GONE.to_owned()
            }
            Err(error) => match &job.typed {
                Some(typed) => typed.without_key(error),
                None => error.clone(),
            },
        };
        if self.generator_dialog_refused(number, &error) {
            return;
        }
        let name = &job.name;
        let title = match job.change {
            Change::Switch(true) => format!("Couldn't turn {name} on"),
            Change::Switch(false) => format!("Couldn't turn {name} off"),
            Change::Save { .. } => format!("Couldn't save {name}"),
            Change::Remove => format!("Couldn't remove {name}"),
        };
        let toast = Toast::new(Tone::Error, title).description(error);
        self.toasts.add(toast);
    }

    fn generator_job_done(&mut self, number: u64, job: Job) {
        // A form that is still open goes on to its second step, which says it.
        let shown = self.generator_dialog_done(number, &job.id);
        let title = match job.change {
            Change::Save { added: true } if !shown => format!("Added {}", job.name),
            Change::Save { added: false } if !shown => format!("Saved {}", job.name),
            Change::Remove => format!("Removed {}", job.name),
            _ => return,
        };
        self.toasts.add(Toast::new(Tone::Success, title));
    }

    /// The connection dropped: nothing on its way will be answered. What the user began is said to
    /// have failed; the lists are asked for again when they are next needed.
    pub(crate) fn text_generators_lost(&mut self) {
        let lost = Err(LOST.to_owned());
        let lists = &mut self.text_generators.lists;
        lists.retain(|_, list| list.pending.is_none());
        self.generator_dialog_lost();
        let numbers: Vec<u64> = self.text_generators.jobs.keys().copied().collect();
        for number in numbers {
            self.generator_job_result(number, &lost);
        }
    }

    /// After each frame. Another page is shown: what is open over this one goes, with the key
    /// typed there. What was sent goes on, and a toast says how it ended.
    pub(super) fn settle_text_generators(&mut self) {
        if self.settings_page != Some(PROVIDERS_PAGE) {
            self.text_generators.menu = None;
            if self.text_generators.dialog.is_some() {
                self.close_generator_dialog();
            }
        }
        if self.settings_page.is_none() {
            // The services get new models: the next visit asks again.
            self.text_generators.lists.clear();
        }
        self.settle_generator_form();
    }

    // What the Providers page shows under its card.

    /// Whether the server has text generators, and so the page their section.
    pub(crate) fn has_text_generators(&self) -> bool {
        wire::generators(&self.state.config["settings"]).is_some()
    }

    /// The text generators, then the settings of `server_settings.rs` that belong to this page,
    /// under a page that ends at `bottom`; returns the new end. `left` is that of a page as wide
    /// as `WIDTH`.
    pub(crate) fn provider_page_sections(&mut self, ui: &mut Ui, left: f32, bottom: f32) -> f32 {
        let width = (ui.max_rect().width() - 2.0 * GUTTER).min(WIDTH);
        let left = left + (WIDTH - width) / 2.0;
        let mut bottom = bottom;
        if self.has_text_generators() {
            bottom = self.generator_rows(ui, Pos2::new(left, bottom + 32.0), width);
        }
        let mut rows = self.server_rows(Place::Providers);
        for row in &mut rows {
            // In a narrow page the description keeps the larger half.
            if let Control::Select { width: select, .. } = &mut row.control {
                *select = select.min(width * 0.45);
            }
        }
        if !rows.is_empty() {
            let top = bottom + 32.0;
            section_title(ui, Pos2::new(left + 16.0, top), "Advanced");
            let height = self.rows_height(ui, &rows, width);
            for (id, action) in self.provider_card_rows(ui, left, top + 38.0, width, &rows) {
                self.apply_server_row(&id, &action);
            }
            bottom = top + 38.0 + height;
        }
        bottom
    }

    fn generator_rows(&mut self, ui: &mut Ui, at: Pos2, width: f32) -> f32 {
        section_title(ui, at + Vec2::new(16.0, 0.0), "Text generators");
        let header = Rect::from_min_size(at, Vec2::new(width, 28.0));
        self.settings_target_row(ui, TEXT_GENERATORS, header);
        let label = "Add generator";
        let wide = widgets::text_width(ui, label, font(12.0, Weight::Medium)).ceil() + 28.0;
        let place = Pos2::new(at.x + width - 16.0 - wide, at.y + 2.0);
        let add = Rect::from_min_size(place, Vec2::new(wide, 24.0));
        if ghost_button(ui, add, "add-generator", Some("plus"), label) {
            self.open_generator_form(None);
        }
        let rows = self.generator_list();
        let top = at.y + 38.0;
        let height = self.rows_height(ui, &rows, width);
        for (row, action) in self.provider_card_rows(ui, at.x, top, width, &rows) {
            let Some(id) = row.strip_prefix(GENERATOR_ROW) else {
                continue;
            };
            match action {
                RowAction::Toggle(on) => self.switch_generator(id, on),
                RowAction::Menu(at) => {
                    let menu = context_menu::State::dropdown(at + Vec2::new(28.0, 4.0));
                    self.text_generators.menu = Some((id.to_owned(), menu.aligned_end()));
                }
                _ => {}
            }
        }
        top + height
    }

    fn generator_list(&self) -> Vec<Row> {
        let row = |id: String, title: String, description: String, control: Control| Row {
            id,
            title,
            description,
            status: None,
            layers: false,
            reset: false,
            control,
        };
        let settings = &self.state.config["settings"];
        let entries = wire::generators(settings).into_iter().flatten();
        let mut rows: Vec<Row> = entries
            .map(|(id, entry)| {
                // On its way, it shows as it will be.
                let on = match self.text_generators.job(id) {
                    Some(Change::Switch(on)) => on,
                    _ => wire::is_on(entry),
                };
                let off = if on { "" } else { "Off · " };
                let mut about = format!("{off}{}", wire::shown_address(entry));
                if let Some(unknown) = unknown_words(entry) {
                    about = format!("{about}\n{unknown}");
                }
                let removing = self.text_generators.job(id) == Some(Change::Remove);
                Row {
                    status: removing.then(|| "Removing".to_owned()),
                    ..row(
                        format!("{GENERATOR_ROW}{id}"),
                        wire::name(id, entry),
                        about,
                        Control::SwitchMenu(on),
                    )
                }
            })
            .collect();
        if rows.is_empty() {
            rows.push(row(
                "text-generators-empty".into(),
                "No text generators yet".into(),
                "Add a model API to write thread titles, commit messages, and other short text without starting a coding agent.".into(),
                Control::None,
            ));
        }
        rows
    }

    /// The menu of a generator's row.
    fn generator_menu(&mut self, ui: &mut Ui) {
        let Some((id, state)) = self.text_generators.menu.take() else {
            return;
        };
        let Some(entry) = self.generator_entry(&id) else {
            return;
        };
        let unknown = matches!(wire::kind(entry), Kind::Unknown(_));
        let mut items = Vec::new();
        // The form would have to understand the service to edit it.
        if !unknown {
            items.push(Item::new("edit", "Edit"));
        }
        if wire::is_on(entry) {
            items.push(Item::new("models", "Show models"));
        }
        items.push(Item {
            destructive: true,
            ..Item::new("remove", "Remove")
        });
        let mut open = Some(state);
        let picked = context_menu::show(ui, &mut open, &items);
        match picked.as_deref() {
            Some("edit") => self.open_generator_form(Some(&id)),
            Some("models") => self.open_generator_models(&id),
            Some("remove") => self.ask_to_remove_generator(&id),
            _ => {}
        }
        if let Some(state) = open {
            self.text_generators.menu = Some((id, state));
        }
    }

    /// What is open over the Providers page: a row's menu, or a dialog with its picker.
    pub(crate) fn text_generator_layers(&mut self, ui: &mut Ui, screen: Rect) {
        self.generator_menu(ui);
        self.generator_dialog(ui, screen);
    }
}

fn read_models(result: &Result<Value, String>) -> Result<Vec<Model>, String> {
    match result {
        Ok(answer) => wire::models(answer).ok_or_else(|| UNREADABLE.to_owned()),
        Err(error) => Err(error.clone()),
    }
}
