//! The page as it is drawn. What the person does comes back as `Act`s, which the client carries out
//! once the page is drawn.

mod read_aloud;

use eframe::egui::{self, Id, Key, Pos2, Rect, Ui, UiBuilder, Vec2};
use pluto_core::voice::{
    AUTOMATIC, CLOUD_LANGUAGES, Call, Capabilities, Destination, EngineState, Model, ModelState,
    OPENROUTER, PROVIDERS, Proposal, Provider, Status, Word, add_words, effective, few_languages,
    language_name, read_words, words_to_setting,
};
use serde_json::{Value, json};

use super::dialogs::{Dialog, Purpose, field};
use super::select::{self, Choice, select};
use super::{VOICE_PAGE, VoiceSettings};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::settings::{Store, switch};
use crate::ui::settings_parts::{
    BUTTON, Button, Look, PAD, Sheet, Tone, icon_button, show_focus, told, wrapped,
};
use crate::ui::settings_search::{Item, setting};
use crate::ui::voice::{
    COMMAND, MANAGE, download_label, languages_label, progress_bar, progress_label, why,
};
use crate::ui::widgets;
pub(crate) use read_aloud::READ_ALOUD;
pub(super) use read_aloud::sent_to;

pub(crate) const DESTINATION: &str = "voice-transcription-destination";
const LANGUAGE: &str = "speech-language";
const DICTIONARY: &str = "speech-dictionary";
const CLEANUP: &str = "speech-post-processing";
const SHORTCUT: &str = "dictation-shortcut-mode";
const SILENCE: &str = "speech-silence-filtering";
const FILLERS: &str = "remove-filler-words";
const MODELS: &str = "speech-models";
/// What a search in the settings finds of this page (`settingsSearch.ts`), each at its row.
pub(crate) const SEARCHED: &[Item] = &[
    setting(
        DESTINATION,
        "Transcribe with",
        VOICE_PAGE,
        "send microphone audio dictation destination speech voice stt transcription environment machine consent privacy cloud openai grok openrouter elevenlabs api key",
    ),
    setting(
        SHORTCUT,
        "Dictation shortcut",
        VOICE_PAGE,
        "speech voice keyboard hotkey hold toggle auto microphone",
    ),
    setting(
        LANGUAGE,
        "Transcription language",
        VOICE_PAGE,
        "speech voice translate english auto detect",
    ),
    setting(
        DICTIONARY,
        "Dictionary",
        VOICE_PAGE,
        "your dictionary speech voice transcription vocabulary names glossary alias misspelling",
    ),
    setting(
        SILENCE,
        "Silence filtering",
        VOICE_PAGE,
        "voice speech vad silero pauses noise",
    ),
    setting(
        FILLERS,
        "Remove filler words",
        VOICE_PAGE,
        "voice speech transcription hesitation um uh cleanup",
    ),
    setting(
        CLEANUP,
        "Clean up transcripts",
        VOICE_PAGE,
        "cleanup speech transcription polish clean provider prompt post-processing",
    ),
    setting(
        MODELS,
        "Transcription models",
        VOICE_PAGE,
        "speech voice stt download whisper parakeet canary moonshine languages",
    ),
    setting(
        READ_ALOUD,
        "Read aloud",
        VOICE_PAGE,
        "tts text to speech speak read aloud grok openrouter elevenlabs voice playback",
    ),
];
/// The rows that no search leads to.
const MODEL: &str = "voice-model";
const TRANSLATE: &str = "voice-translate";

/// The least a row's words keep beside its control.
const WORDS: f32 = 200.0;
const FIELD: f32 = 32.0;
const SWITCH: Vec2 = Vec2::new(30.0, 18.0);
/// The modes of the shortcut (`SHORTCUT_MODES`).
const MODES: [(&str, &str, &str); 3] = [
    ("auto", "Auto", "Tap to toggle, hold to talk"),
    ("hold", "Hold", "Record while held"),
    ("toggle", "Toggle", "Tap to start, tap to stop"),
];
/// The destinations' values in their list; a service's own is its id.
const OFF: &str = "off";
const HERE: &str = "environment";

enum Act {
    Set(&'static str, Value),
    Send(Destination),
    Open(Dialog),
    Use(String),
    Download(String),
    Cancel(String),
    /// Asks the server again for what it refused.
    Again,
    /// Changes what is read aloud with, and how fast.
    ReadWith(Value),
    ReadAt(f64),
    DownloadVoice(String),
    CancelVoice(String),
    ReloadVoices,
    /// Plays the sample, or stops it.
    Sample(bool),
}

/// A model on its way, as its row shows it.
struct Coming<'a> {
    id: &'a str,
    title: &'a str,
    /// The name of the button that gives it up.
    cancel: &'a str,
    size: &'a str,
    state: &'a ModelState,
    downloaded: u64,
    percent: u64,
    /// The server has begun, and nobody gave it up yet.
    known: bool,
}

struct Page<'a> {
    app: &'a App,
    state: &'a mut VoiceSettings,
    /// The list that is open, of all the settings'.
    open: &'a mut Option<String>,
    sheet: Sheet,
    rows: Vec<(&'static str, Rect)>,
    acts: Vec<Act>,
    /// The button of the sample was drawn.
    sampled: bool,
}

impl App {
    /// The page, from `top`. Returns where it ends.
    pub(crate) fn voice_page(&mut self, ui: &mut Ui, left: f32, top: f32, width: f32) -> f32 {
        let mut state = std::mem::take(&mut self.voice.page);
        let mut open = self.open_menu.take();
        let mut page = Page {
            app: self,
            state: &mut state,
            open: &mut open,
            sheet: Sheet::new(left, top, width),
            rows: Vec::new(),
            acts: Vec::new(),
            sampled: false,
        };
        page.draw(ui);
        let (bottom, rows, acts) = (page.sheet.y, page.rows, page.acts);
        if page.sampled {
            self.sample_can_be_read();
            self.read_aloud.look_for_players(ui.ctx());
        }
        self.voice.page = state;
        self.open_menu = open;
        for (target, row) in rows {
            self.settings_target_row(ui, target, row);
        }
        for act in acts {
            self.do_in_voice(ui.ctx(), act);
        }
        bottom
    }

    fn do_in_voice(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Set(key, value) => self.update_setting(Store::Client, key, value),
            Act::Send(destination) => self.set_voice_destination(&destination),
            Act::Open(dialog) => self.voice.page.dialog = Some(dialog),
            Act::Use(id) => {
                self.voice.trouble = None;
                self.ask_voice(Call::Select(id));
            }
            Act::Download(id) => self.download_model(id),
            Act::Cancel(id) => self.cancel_download(id),
            Act::Again => self.forget_voice_lists(),
            Act::ReadWith(changes) => self.change_read_aloud(&changes),
            Act::ReadAt(speed) => self.set_read_aloud_speed(speed),
            Act::DownloadVoice(id) => self.download_voice(id),
            Act::CancelVoice(id) => self.cancel_voice(id),
            Act::ReloadVoices => self.read_aloud.offer.reload(),
            Act::Sample(true) => self.read_sample(ctx),
            Act::Sample(false) => self.read_aloud.stop(),
        }
    }
}

impl Page<'_> {
    fn draw(&mut self, ui: &mut Ui) {
        let capabilities = self.app.voice_capabilities();
        let environment = self.app.environment_label();
        if !self.app.connected() {
            self.sheet.heading(ui, "Transcription", 0.0);
            self.card(ui, |page, ui| {
                let words = "Not connected to the server.";
                page.sheet.say(ui, Tone::Quiet, words);
            });
        } else if !capabilities.any() {
            self.sheet.heading(ui, "Transcription", 0.0);
            self.card(ui, |page, ui| {
                let words = format!(
                    "{environment} runs a server that does not turn speech into text. Update it \
                     to dictate."
                );
                page.sheet.say(ui, Tone::Quiet, &words);
            });
            self.read_aloud(ui);
            return;
        } else {
            self.transcription(ui, capabilities);
        }
        self.dictionary(ui);
        self.dictation(ui);
        let here = self.app.voice_destination() == Destination::Server;
        if self.app.connected() && capabilities.server && here {
            self.models(ui);
        }
        self.read_aloud(ui);
    }

    /// A card of the page's rows.
    fn card(&mut self, ui: &mut Ui, rows: impl FnOnce(&mut Self, &mut Ui)) -> Rect {
        let mut sheet = std::mem::replace(&mut self.sheet, Sheet::new(0.0, 0.0, 0.0));
        let card = sheet.card(ui, |sheet, ui| {
            std::mem::swap(&mut self.sheet, sheet);
            rows(self, ui);
            std::mem::swap(&mut self.sheet, sheet);
        });
        self.sheet = sheet;
        card
    }

    /// The room between the card's paddings.
    fn inner(&self) -> f32 {
        self.sheet.width - 2.0 * PAD
    }

    /// A setting: its title over what it says of itself, and its `control`, of that size, at their
    /// right, or under them when the page is narrow. Returns the control's place.
    fn row(
        &mut self,
        ui: &Ui,
        target: &'static str,
        title: &str,
        about: &str,
        control: Vec2,
    ) -> Rect {
        self.sheet.divide(ui);
        let (left, top, inner) = (self.sheet.left + PAD, self.sheet.y, self.inner());
        let beside = inner - control.x - 24.0 >= WORDS;
        let words = if beside && control.x > 0.0 {
            inner - control.x - 24.0
        } else {
            inner
        };
        let line = Rect::from_min_size(Pos2::new(left, top + 12.0), Vec2::new(words, 20.0));
        let medium = font(14.0, Weight::Medium);
        let id = Id::new(("voice-title", target, title));
        told(ui, line, id, title, medium, theme::foreground(), None);
        let mut height = 20.0;
        if !about.is_empty() {
            let at = Pos2::new(left, line.bottom() + 2.0);
            height += 2.0 + wrapped(ui, at, about, 12.0, theme::muted_foreground(), words);
        }
        let place = if beside {
            height = height.max(control.y);
            let middle = top + 12.0 + height / 2.0;
            let corner = Pos2::new(left + inner - control.x, middle - control.y / 2.0);
            Rect::from_min_size(corner.round(), control)
        } else {
            let under = Rect::from_min_size(Pos2::new(left, top + 20.0 + height), control);
            height += 8.0 + control.y;
            under
        };
        self.sheet.y = top + 24.0 + height;
        let whole = Rect::from_min_max(
            Pos2::new(self.sheet.left, top),
            Pos2::new(self.sheet.left + self.sheet.width, self.sheet.y),
        );
        self.rows.push((target, whole));
        place
    }

    /// The row of a setting that is on or off.
    fn toggle(
        &mut self,
        ui: &mut Ui,
        target: &'static str,
        title: &str,
        about: &str,
        key: &'static str,
        enabled: bool,
    ) {
        let on = self.app.client_setting(key) == true;
        if self.switched(ui, target, title, about, on, enabled) {
            self.acts.push(Act::Set(key, json!(!on)));
        }
    }

    /// The row of something that is on or off. Whether it was pressed.
    fn switched(
        &mut self,
        ui: &mut Ui,
        target: &'static str,
        title: &str,
        about: &str,
        on: bool,
        enabled: bool,
    ) -> bool {
        let place = self.row(ui, target, title, about, SWITCH);
        let mut part = ui.new_child(UiBuilder::new().id_salt(target));
        if !enabled {
            part.disable();
        }
        let pressed = switch(&part, place.right(), place.center().y, on, target, title);
        let id = part.id().with(("settings-switch", target));
        if let Some(response) = part.ctx().read_response(id) {
            show_focus(ui, &response, place, 9);
        }
        pressed
    }

    /// The row of a setting with a list of choices. Returns the one chosen.
    fn choose(
        &mut self,
        ui: &mut Ui,
        target: &'static str,
        (title, about): (&str, &str),
        current: (&str, &str),
        choices: impl FnOnce() -> Vec<Choice>,
    ) -> Option<String> {
        self.choose_as(ui, title, target, (title, about), current, choices)
    }

    /// The same, the list called `name`: another of the page has its title.
    fn choose_as(
        &mut self,
        ui: &mut Ui,
        name: &str,
        target: &'static str,
        (title, about): (&str, &str),
        current: (&str, &str),
        choices: impl FnOnce() -> Vec<Choice>,
    ) -> Option<String> {
        let width = select::width(ui, current.1, self.inner().min(260.0));
        let size = Vec2::new(width, select::HEIGHT);
        let place = self.row(ui, target, title, about, size);
        let list = &mut self.state.list;
        select(ui, self.open, list, place, name, current, choices)
    }

    fn transcription(&mut self, ui: &mut Ui, capabilities: Capabilities) {
        let destination = self.app.voice_destination();
        self.sheet.heading(ui, "Transcription", 0.0);
        self.card(ui, |page, ui| {
            page.trouble(ui);
            page.destination(ui, capabilities, &destination);
            match &destination {
                Destination::Server if capabilities.server => page.model(ui),
                Destination::Cloud { provider, model } if capabilities.cloud => {
                    page.cloud(ui, provider, model.as_deref());
                }
                // Nothing transcribes: nothing more to set.
                _ => return,
            }
            page.language(ui, &destination);
            let environment = page.app.environment_label();
            let about = format!(
                "Off by default. Sends the transcript and nearby draft text, never audio, to the \
                 text generation model of {environment}, and spends its quota."
            );
            page.toggle(
                ui,
                CLEANUP,
                "Clean up transcripts",
                &about,
                "speechCleanup",
                true,
            );
        });
    }

    /// What the server refused, or could not say.
    fn trouble(&mut self, ui: &mut Ui) {
        let trouble = &self.app.voice.trouble;
        if let Some(trouble) = trouble
            && self.refused(ui, trouble, "voice-again")
        {
            self.acts.push(Act::Again);
        }
    }

    /// Says `trouble` over a button to try again. Whether it was clicked.
    fn refused(&mut self, ui: &mut Ui, trouble: &str, button: &str) -> bool {
        self.sheet.say(ui, Tone::Error, trouble);
        let again = Button::new("Try again", Look::Outline);
        let at = Pos2::new(self.sheet.left + PAD + 22.0, self.sheet.y - 4.0);
        let clicked = again.show(ui, at, Id::new(button)).clicked();
        self.sheet.y += BUTTON + 8.0;
        clicked
    }

    fn destination(&mut self, ui: &mut Ui, capabilities: Capabilities, now: &Destination) {
        let environment = &*self.app.environment_label();
        let local = self.app.server_is_local();
        let unset = self.app.client_setting("voiceDestination").is_null();
        let about = match now {
            Destination::Off => "Where your speech is turned into text.".into(),
            Destination::Unset => format!(
                "{environment} is another computer: your recordings would go there, or through it \
                 to the company you choose. Nothing is recorded before you choose."
            ),
            Destination::Elsewhere => format!(
                "Your recordings go to the server this was chosen on. Choose {environment} to \
                 dictate on this one."
            ),
            Destination::Server if !capabilities.server => {
                format!("{environment} can’t transcribe audio itself. Choose another way.")
            }
            Destination::Server if unset => {
                format!("Your first dictation uses {environment}, so audio stays on this computer.")
            }
            Destination::Server if !local => format!(
                "Your recordings go to {environment}, which is another computer, and are turned \
                 into text there. They go no further, and are not kept."
            ),
            Destination::Server => format!(
                "Your speech is turned into text on {environment}. The recording goes no further, \
                 and is not kept."
            ),
            Destination::Cloud { provider, .. } if !capabilities.cloud => format!(
                "{environment} does not send recordings to {}. Choose another way.",
                provider.company
            ),
            Destination::Cloud { provider, .. } => provider.disclosure(environment),
            Destination::Unknown(service) => format!(
                "This version of Pluto does not know “{service}”. It stays chosen until you \
                 choose another way."
            ),
        };
        let current = match now {
            Destination::Off => (OFF, "Off"),
            // What nobody chose yet can be chosen in the list.
            Destination::Unset => ("", "Not set"),
            Destination::Elsewhere => ("", "Another server"),
            Destination::Server if unset => ("", environment),
            Destination::Server => (HERE, environment),
            Destination::Cloud { provider, .. } => (provider.id, provider.label),
            Destination::Unknown(service) => ("", service.as_str()),
        };
        let choices = || {
            let mut choices = Vec::new();
            if capabilities.server {
                let hint = if local {
                    "Nothing leaves this computer"
                } else {
                    "Another computer"
                };
                choices.push(Choice::new(HERE, environment, hint));
            }
            if capabilities.cloud {
                choices.extend(PROVIDERS.iter().map(|provider| {
                    Choice::new(
                        provider.id,
                        provider.label,
                        format!("Cloud, via {environment}"),
                    )
                }));
            }
            choices.push(Choice::new(OFF, "Off", ""));
            choices
        };
        let words = ("Transcribe with", about.as_str());
        let chosen = self.choose(ui, DESTINATION, words, current, choices);
        let Some(chosen) = chosen.filter(|chosen| chosen != current.0) else {
            return;
        };
        self.acts.push(match Provider::find(&chosen) {
            // Who hears the recordings is said before they do.
            Some(provider) => Act::Open(Dialog::cloud(provider, Purpose::Dictation, true)),
            None if chosen == OFF => Act::Send(Destination::Off),
            None => Act::Send(Destination::Server),
        });
    }

    /// The key that the server holds for a service, whoever uses it.
    fn key(&mut self, ui: &mut Ui, provider: &'static Provider, purpose: Purpose) {
        let app = self.app;
        let environment = app.environment_label();
        let held = app.voice.keys.as_ref().map(|keys| keys.held(provider.id));
        let manages = app.access.may(MANAGE);
        let about = match held {
            None => "Checking for a key…".to_owned(),
            Some(Some(true)) => format!("Saved on {environment}, and never shown again."),
            Some(_) if !manages => {
                format!("Ask an administrator on {environment} to add an API key.")
            }
            Some(_) => format!("Nothing is sent to {} without one.", provider.company),
        };
        let kept = held == Some(Some(true));
        let saving = app
            .voice
            .asking(|call| matches!(call, Call::SaveKey { .. }));
        let free = manages && held.is_some() && !saving;
        let change = Button::new(
            if kept { "Manage key" } else { "Add key" },
            if kept { Look::Outline } else { Look::Primary },
        )
        .enabled(free);
        let remove = Button::new("Remove", Look::Danger).enabled(free);
        let title = format!("{} API key", provider.company);
        let more = if kept { remove.width(ui) + 8.0 } else { 0.0 };
        let size = Vec2::new(change.width(ui) + more, BUTTON);
        let row = match purpose {
            Purpose::Dictation => "voice-key",
            Purpose::ReadAloud => "read-aloud-key",
        };
        let place = self.row(ui, row, &title, &about, size);
        if change.show(ui, place.min, Id::new(row)).clicked() {
            let dialog = Dialog::cloud(provider, purpose, false);
            self.acts.push(Act::Open(dialog));
        }
        if kept {
            let at = Pos2::new(place.right() - remove.width(ui), place.top());
            if remove.show(ui, at, Id::new((row, "remove"))).clicked() {
                self.acts.push(Act::Open(Dialog::RemoveKey(provider)));
            }
        }
    }

    /// The service's key, and the model it asks to choose.
    fn cloud(&mut self, ui: &mut Ui, provider: &'static Provider, model: Option<&str>) {
        self.key(ui, provider, Purpose::Dictation);
        let app = self.app;
        if provider.id != OPENROUTER {
            return;
        }
        let model = model.unwrap_or_default();
        let models = app.voice.cloud_models.iter().flatten();
        let named = models.clone().find(|(id, _)| id == model);
        let label = named.map_or(model, |(_, name)| name);
        let words = (
            "Model",
            "The OpenRouter model that transcribes your dictation.",
        );
        let listed = || {
            let models = models.map(|(id, name)| Choice::new(id, name, ""));
            models.collect()
        };
        if let Some(chosen) = self.choose(ui, "voice-cloud-model", words, (model, label), listed) {
            self.acts.push(Act::Send(Destination::Cloud {
                provider,
                model: Some(chosen),
            }));
        }
    }

    /// The model the server transcribes with, and the one to have instead when it does not know
    /// the person's language.
    fn model(&mut self, ui: &mut Ui) {
        let app = self.app;
        let environment = app.environment_label();
        if let Some(Status::Unsupported(reason)) = &app.voice.status {
            let words = format!("{environment} can’t transcribe audio: {reason}");
            self.sheet.say(ui, Tone::Warning, &words);
            return;
        }
        let Some(models) = &app.voice.models else {
            if app.voice.trouble.is_none() {
                self.sheet.say(ui, Tone::Quiet, "Loading models…");
            }
            return;
        };
        let selected = models
            .iter()
            .find(|model| model.active && model.installed());
        let about = selected.map_or_else(
            || format!("None is on {environment} yet."),
            |model| {
                let facts = [&model.name, &model.size_label(), &languages_label(model)];
                facts.map(String::as_str).join(" \u{b7} ")
            },
        );
        self.row(ui, MODEL, "Model", &about, Vec2::ZERO);
        if let Some(Status::Supported(engine)) = &app.voice.status
            && let EngineState::Unknown(state) = &engine.state
        {
            let words = format!(
                "The server says it is “{state}”, which this version of Pluto does not know."
            );
            self.sheet.say(ui, Tone::Quiet, &words);
        }
        let wish = app.voice_language();
        match app.proposed_model() {
            None | Some(Proposal::Ready) => {}
            Some(Proposal::Nothing) => {
                let words = "No model of this server knows your language. Choose another \
                             language, or a cloud service.";
                self.sheet.say(ui, Tone::Warning, words);
            }
            Some(Proposal::Download(model)) if app.voice.downloading(&model.id) => {
                self.arriving(ui, MODEL, model);
            }
            Some(Proposal::Use(model)) => {
                let there = format!(
                    "{}. It is already on {environment}.",
                    languages_label(model)
                );
                self.proposed(ui, models, &wish, model, &there, "Use model");
            }
            Some(Proposal::Download(model)) => {
                let cost = format!(
                    "{}. {}, downloaded once.",
                    languages_label(model),
                    model.size_label()
                );
                self.proposed(ui, models, &wish, model, &cost, &download_label(model));
            }
        }
    }

    fn proposed(
        &mut self,
        ui: &mut Ui,
        models: &[Model],
        wish: &str,
        model: &Model,
        facts: &str,
        label: &str,
    ) {
        let manages = self.app.access.may(MANAGE);
        // What it is, under its name; then what is wrong with the selected one.
        let mut about = facts.to_owned();
        if let Some(why) = why(models, wish, model) {
            about.push(' ');
            about.push_str(&why);
        }
        if !manages {
            about.push_str(" Needs an admin.");
        }
        let button = Button::new(label, Look::Primary).enabled(manages && !self.changing());
        let size = Vec2::new(button.width(ui), BUTTON);
        let place = self.row(ui, MODEL, &model.name, &about, size);
        if button
            .show(ui, place.min, Id::new("voice-proposed"))
            .clicked()
        {
            // The button said how much, and from where: nothing is left to ask.
            self.acts.push(if model.installed() {
                Act::Use(model.id.clone())
            } else {
                Act::Download(model.id.clone())
            });
        }
    }

    /// A model on its way, with how much of it came.
    fn arriving(&mut self, ui: &mut Ui, target: &'static str, model: &Model) {
        let coming = Coming {
            id: &model.id,
            title: &model.name,
            cancel: &format!("Cancel {} download", model.name),
            size: &model.size_label(),
            state: &model.state,
            downloaded: model.downloaded,
            percent: model.percent(),
            known: model.arriving() && !self.state.gave_up(&model.id),
        };
        if self.on_its_way(ui, target, &coming) {
            self.acts.push(Act::Cancel(model.id.clone()));
        }
    }

    /// The row of a download. Whether the person gives it up.
    fn on_its_way(&mut self, ui: &mut Ui, target: &'static str, coming: &Coming) -> bool {
        let progress = progress_label(coming.state, coming.downloaded, coming.percent);
        let about = format!("{} \u{b7} {progress}", coming.size);
        let cancel = Button::new("Cancel", Look::Outline)
            .named(coming.cancel)
            .enabled(coming.known && self.app.access.may(MANAGE));
        let size = Vec2::new(cancel.width(ui), BUTTON);
        let place = self.row(ui, target, coming.title, &about, size);
        let id = Id::new(("voice-cancel", target, coming.id));
        let clicked = cancel.show(ui, place.min, id).clicked();
        let at = Pos2::new(self.sheet.left + PAD, self.sheet.y - 4.0);
        progress_bar(ui, at, self.inner(), coming.state, coming.percent);
        self.sheet.y += 12.0;
        clicked
    }

    /// The server is changing which model it has.
    fn changing(&self) -> bool {
        self.app
            .voice
            .asking(|call| matches!(call, Call::Select(_) | Call::Remove(_)))
    }

    /// The model that transcribes, or that will once downloaded.
    fn transcriber(&self) -> Option<&Model> {
        let models = self.app.voice.models.as_deref()?;
        let selected = models
            .iter()
            .find(|model| model.active && model.installed());
        selected.or_else(|| match self.app.proposed_model()? {
            Proposal::Use(model) | Proposal::Download(model) => Some(model),
            Proposal::Ready | Proposal::Nothing => None,
        })
    }

    fn language(&mut self, ui: &mut Ui, destination: &Destination) {
        let app = self.app;
        let wish = app.voice_language();
        let label = match wish.as_str() {
            AUTOMATIC => "Automatic",
            code => language_name(code),
        };
        let about = match destination {
            Destination::Cloud { provider, .. } if wish == AUTOMATIC => format!(
                "{} recognises the language of each message: change it as you like.",
                provider.company
            ),
            Destination::Cloud { provider, .. } => {
                format!(
                    "{} is told that you speak {label}. {ONE_LANGUAGE}",
                    provider.company
                )
            }
            _ => self
                .transcriber()
                .map_or(String::new(), |model| of_model(model, &wish)),
        };
        let system = app.system_languages();
        let cloud = matches!(destination, Destination::Cloud { .. });
        let choices = || {
            let codes: Vec<&str> = if cloud {
                CLOUD_LANGUAGES.to_vec()
            } else {
                let models = app.voice.models.iter().flatten();
                let languages = models.flat_map(|model| &model.languages);
                languages.map(String::as_str).collect()
            };
            languages(&system, codes, &wish)
        };
        let current = (wish.as_str(), label);
        if let Some(code) = self.choose(ui, LANGUAGE, ("Language", &about), current, choices) {
            self.acts.push(Act::Set("speechLanguage", json!(code)));
        }
    }

    fn dictionary(&mut self, ui: &mut Ui) {
        let words = read_words(&self.app.client_setting("speechCustomWords"));
        self.sheet.heading(ui, "Dictionary", 0.0);
        self.card(ui, |page, ui| {
            let about = "Names and terms to spell your way, saved on this device: a product, a \
                         colleague, an English word in a French sentence.";
            page.row(ui, DICTIONARY, "Your dictionary", about, Vec2::ZERO);
            page.word_field(ui, &words);
            if !words.is_empty() {
                page.words(ui, &words);
            }
            if let Some(fault) = &page.state.fault {
                let at = Pos2::new(page.sheet.left + PAD, page.sheet.y);
                let width = page.inner();
                let color = theme::error_foreground();
                page.sheet.y += wrapped(ui, at, fault, 12.0, color, width) + 12.0;
            }
        });
    }

    fn word_field(&mut self, ui: &mut Ui, words: &[Word]) {
        let (left, inner) = (self.sheet.left + PAD, self.inner());
        let add = Button::new("Add", Look::Outline)
            .icon("plus")
            .enabled(!self.state.typed.trim().is_empty());
        let wide = add.width(ui);
        let rect = Rect::from_min_size(
            Pos2::new(left, self.sheet.y),
            Vec2::new(inner - wide - 8.0, FIELD),
        );
        let id = Id::new("voice-word");
        let hint = "Words split by commas";
        let typed = &mut self.state.typed;
        let name = "Add a word or phrase to the dictionary";
        let response = field(ui, rect, id, typed, name, hint, false);
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let at = Pos2::new(left + inner - wide, rect.center().y - BUTTON / 2.0);
        if add.show(ui, at, Id::new("voice-word-add")).clicked() || entered {
            // The next word is typed at once.
            response.request_focus();
            let typed = self.state.typed.clone();
            if self.add_to_dictionary(words, None, &typed) {
                self.state.typed.clear();
            }
        } else if response.changed() {
            self.state.fault = None;
        }
        self.sheet.y = rect.bottom() + 12.0;
    }

    /// Whether the words were taken; the page says why not.
    fn add_to_dictionary(&mut self, words: &[Word], of: Option<usize>, typed: &str) -> bool {
        let mut words = words.to_vec();
        self.state.fault = add_words(&mut words, of, typed).err();
        let added = self.state.fault.is_none();
        if added {
            self.keep_dictionary(&words);
        }
        added
    }

    fn keep_dictionary(&mut self, words: &[Word]) {
        let words = words_to_setting(words);
        self.acts.push(Act::Set("speechCustomWords", words));
    }

    /// The words, each with what it replaces, one after the other and from line to line.
    fn words(&mut self, ui: &mut Ui, words: &[Word]) {
        let (left, inner) = (self.sheet.left + PAD, self.inner());
        let mut at = Pos2::new(left, self.sheet.y);
        for (index, word) in words.iter().enumerate() {
            let editing = matches!(&self.state.misspelling, Some((of, _)) if *of == index);
            let name = format!("Add a misspelling of {}", word.term);
            let alias = Button::new("Misspelling", Look::Plain).named(&name);
            let act = if editing { 140.0 } else { alias.width(ui) };
            let medium = font(12.0, Weight::Medium);
            let regular = font(12.0, Weight::Regular);
            let known = match &word.aliases[..] {
                [] => String::new(),
                aliases => format!("← {}", aliases.join(", ")),
            };
            let fixed = 8.0 + 6.0 + act + 2.0 + BUTTON + 2.0;
            let term = widgets::text_width(ui, &word.term, medium.clone()).ceil() + 1.0;
            let term = term.min(inner - fixed);
            let aliases = widgets::text_width(ui, &known, regular.clone()).ceil();
            let aliases = if known.is_empty() { 0.0 } else { aliases + 7.0 };
            let aliases = aliases.min((inner - fixed - term).max(0.0));
            let width = fixed + term + aliases;
            if at.x > left && at.x + width > left + inner {
                at = Pos2::new(left, at.y + 34.0);
            }
            let chip = Rect::from_min_size(at, Vec2::new(width, 28.0));
            let edge = eframe::egui::Stroke::new(1.0, theme::border());
            ui.painter().rect(
                chip,
                eframe::egui::CornerRadius::same(8),
                theme::overlay(0.03),
                edge,
                eframe::egui::StrokeKind::Inside,
            );
            let mut x = chip.left() + 8.0;
            let line = |x: f32, width: f32| {
                Rect::from_min_size(Pos2::new(x, chip.top()), Vec2::new(width, 28.0))
            };
            let id = Id::new(("voice-term", index));
            let color = theme::foreground();
            told(ui, line(x, term), id, &word.term, medium, color, None);
            x += term + 6.0;
            if aliases > 0.0 {
                let id = Id::new(("voice-aliases", index));
                let muted = theme::muted_foreground();
                told(ui, line(x, aliases - 6.0), id, &known, regular, muted, None);
                x += aliases;
            }
            let top = chip.center().y - BUTTON / 2.0;
            if editing {
                let place =
                    Rect::from_min_size(Pos2::new(x, chip.top() + 1.0), Vec2::new(act, 26.0));
                self.misspelling_field(ui, place, words, index);
            } else if alias
                .show(ui, Pos2::new(x, top), Id::new(("voice-alias", index)))
                .clicked()
            {
                self.state.misspelling = Some((index, String::new()));
                self.state.fault = None;
            }
            x += act + 2.0;
            let cross = Rect::from_min_size(Pos2::new(x, top), Vec2::splat(BUTTON));
            let name = format!("Remove {}", word.term);
            let id = Id::new(("voice-unword", index));
            if icon_button(ui, cross, id, "x", &name, true).clicked() {
                let mut kept = words.to_vec();
                kept.remove(index);
                self.keep_dictionary(&kept);
                // It names a word by its place, which changes.
                self.state.misspelling = None;
                self.state.fault = None;
            }
            at.x = chip.right() + 6.0;
        }
        self.sheet.y = at.y + 28.0 + 14.0;
    }

    fn misspelling_field(&mut self, ui: &mut Ui, rect: Rect, words: &[Word], index: usize) {
        let Some((_, typed)) = &mut self.state.misspelling else {
            return;
        };
        let id = Id::new(("voice-misspelling", index));
        let fresh = typed.is_empty() && !ui.ctx().memory(|memory| memory.has_focus(id));
        let name = format!("Misspelling of {}", words[index].term);
        let response = field(ui, rect, id, typed, &name, "Heard as", false);
        let typed = typed.clone();
        if response.lost_focus() {
            let entered = ui.input(|i| i.key_pressed(Key::Enter));
            if entered && !typed.trim().is_empty() {
                if self.add_to_dictionary(words, Some(index), &typed) {
                    self.state.misspelling = None;
                } else {
                    response.request_focus();
                }
            } else {
                self.state.misspelling = None;
            }
        } else if fresh {
            response.request_focus();
        }
    }

    /// How a dictation starts, and what is done to its sound and its text.
    fn dictation(&mut self, ui: &mut Ui) {
        let app = self.app;
        self.sheet.heading(ui, "Dictation", 0.0);
        self.card(ui, |page, ui| {
            let setting = app.client_setting("voiceShortcutMode");
            let mode = setting.as_str().unwrap_or_default();
            let known = MODES.iter().find(|(value, ..)| *value == mode);
            let keys = crate::ui::shortcuts::effective_shortcut_label(
                &app.state.config["keybindings"],
                COMMAND,
                &[("composerFocus", true), ("editableFocus", true)],
            );
            let keys = keys.map_or("No keys are set for it.".into(), |keys| format!("{keys}."));
            let about = match known {
                Some((_, _, hint)) => format!("{hint}. {keys}"),
                None => keys,
            };
            let label = known.map_or(mode, |(_, label, _)| label);
            let choices = || {
                let modes = MODES.iter();
                modes
                    .map(|(value, label, hint)| Choice::new(value, *label, *hint))
                    .collect()
            };
            let words = ("Dictation shortcut", about.as_str());
            if let Some(mode) = page.choose(ui, SHORTCUT, words, (mode, label), choices) {
                page.acts.push(Act::Set("voiceShortcutMode", json!(mode)));
            }
            let destination = app.voice_destination();
            let translates = destination == Destination::Server
                && page.transcriber().is_some_and(|model| model.translates);
            // One that is on can always be turned off.
            if translates || app.client_setting("speechTranslateToEnglish") == true {
                let about = if translates {
                    "Speak any language and get English text."
                } else {
                    "What transcribes now cannot translate: you get the text as you say it."
                };
                let key = "speechTranslateToEnglish";
                page.toggle(ui, TRANSLATE, "Translate to English", about, key, true);
            }
            let alone = matches!(&destination, Destination::Cloud { provider, .. } if provider.id == "openai");
            let about = if alone {
                "OpenAI handles silence itself."
            } else {
                "Skip silence and background noise before transcribing."
            };
            page.toggle(ui, SILENCE, "Silence filtering", about, "speechSilenceFiltering", !alone);
            let about = fillers(&app.written_language());
            let key = "speechRemoveFillerWords";
            page.toggle(ui, FILLERS, "Remove filler words", &about, key, true);
            let words = "Pluto records the microphone chosen in the system’s sound settings, five \
                         minutes at most, in memory only: the sound is gone once its text is there.";
            page.sheet.say(ui, Tone::Quiet, words);
        });
    }

    /// The models on the server, and all that it offers when asked.
    fn models(&mut self, ui: &mut Ui) {
        let app = self.app;
        if matches!(&app.voice.status, Some(Status::Unsupported(_))) {
            return;
        }
        let Some(models) = &app.voice.models else {
            return;
        };
        let all = format!("Show all {}", models.len());
        let more = Button::new(
            if self.state.all { "Show fewer" } else { &all },
            Look::Outline,
        );
        let end = self.sheet.heading(ui, "Models", more.width(ui));
        let at = Pos2::new(end.x - more.width(ui), end.y + 2.0);
        if more.show(ui, at, Id::new("voice-all-models")).clicked() {
            self.state.all = !self.state.all;
        }
        let there = |model: &&Model| model.installed() || app.voice.downloading(&model.id);
        let shown: Vec<&Model> = models
            .iter()
            .filter(|model| self.state.all || there(model))
            .collect();
        let card = self.card(ui, |page, ui| {
            if shown.is_empty() {
                let words = format!("No model is on {} yet.", app.environment_label());
                page.sheet.say(ui, Tone::Quiet, &words);
            }
            for model in shown {
                if app.voice.downloading(&model.id) {
                    page.arriving(ui, "", model);
                } else {
                    page.model_row(ui, model);
                }
            }
        });
        self.rows.push((MODELS, card));
    }

    fn model_row(&mut self, ui: &mut Ui, model: &Model) {
        let mut about = format!("{} \u{b7} {}", model.size_label(), languages_label(model));
        if !model.description.is_empty() {
            about = format!("{}\n{about}", model.description);
        }
        if let Some(file) = &model.linked_from {
            about.push_str(&format!("\nUsing your file at {file}"));
        }
        if let ModelState::Unknown(state) = &model.state {
            about.push_str(&format!(
                "\nThe server says it is “{state}”, which this version of Pluto does not know."
            ));
        }
        let free = self.app.access.may(MANAGE) && !self.changing();
        let name = match model.state {
            ModelState::Downloadable => format!("Download {}", model.name),
            _ => format!("Use {}", model.name),
        };
        let button = match model.state {
            ModelState::Downloadable => {
                Some(Button::new("Download", Look::Outline).icon("download"))
            }
            ModelState::Installed if model.active => {
                Some(Button::new("Selected", Look::Plain).icon("check"))
            }
            ModelState::Installed => Some(Button::new("Use model", Look::Outline)),
            _ => None,
        };
        let button = button.map(|button| {
            let chosen = model.installed() && model.active;
            button.named(&name).enabled(free && !chosen)
        });
        let removes = model.installed();
        let first = button.as_ref().map_or(0.0, |button| button.width(ui));
        let wide = first + if removes { 8.0 + BUTTON } else { 0.0 };
        let place = self.row(ui, "", &model.name, &about, Vec2::new(wide, BUTTON));
        if let Some(button) = button {
            let id = Id::new(("voice-model", &model.id));
            if button.show(ui, place.min, id).clicked() {
                self.acts.push(if model.installed() {
                    Act::Use(model.id.clone())
                } else {
                    Act::Open(Dialog::Download(model.id.clone()))
                });
            }
        }
        if removes {
            let rect = Rect::from_min_size(
                Pos2::new(place.right() - BUTTON, place.top()),
                Vec2::splat(BUTTON),
            );
            let (icon, name) = if model.linked_from.is_some() {
                let kept = format!(
                    "Stop using your {} file; the file stays on disk",
                    model.name
                );
                ("unlink-2", kept)
            } else {
                ("trash-2", format!("Delete {}", model.name))
            };
            let id = Id::new(("voice-unmodel", &model.id));
            if icon_button(ui, rect, id, icon, &name, free).clicked() {
                let id = model.id.clone();
                self.acts.push(Act::Open(Dialog::RemoveModel(id)));
            }
        }
    }
}

/// The choices of a language among `codes`, the one wished with them: Automatic, those of the
/// person's own `system`, then the others by name.
fn languages<'a>(system: &[String], mut codes: Vec<&'a str>, wish: &'a str) -> Vec<Choice> {
    if wish != AUTOMATIC {
        codes.push(wish);
    }
    let own = |code: &str| system.iter().any(|spoken| spoken == code);
    codes.sort_by_key(|code| (!own(code), language_name(code), *code));
    codes.dedup();
    let named = codes.iter().map(|code| {
        let hint = if own(code) { "Your system’s" } else { "" };
        Choice::new(code, language_name(code), hint)
    });
    let automatic = Choice::new(AUTOMATIC, "Automatic", "");
    std::iter::once(automatic).chain(named).collect()
}

/// Said when one language was chosen.
const ONE_LANGUAGE: &str = "Choose Automatic to change from one message to the next.";

/// The words the server drops from what is written in `language` (`fillerWords.ts`): some belong to
/// any language, the others only to the one it was told, never to one it recognised.
fn fillers(language: &str) -> String {
    let own = match language {
        "en" => "“um”, ",
        "de" => "“äh”, ",
        "fr" => "“euh”, ",
        _ => "",
    };
    let more = if language == AUTOMATIC {
        " A language chosen above drops its own too: “um” in English, “euh” in French."
    } else {
        ""
    };
    format!("Drop {own}“uh” and “hmm” from transcripts.{more}")
}

/// What `model` makes of what is said to it, `wish` being the language wished.
fn of_model(model: &Model, wish: &str) -> String {
    let name = &model.name;
    let written = effective(&model.languages, model.detects, wish);
    if wish == AUTOMATIC
        && let Some(few) = few_languages(&model.languages, model.detects)
    {
        return format!(
            "{name} tells apart only {few}: what is said in another comes out as one of them."
        );
    }
    if written == AUTOMATIC {
        let known = wish == AUTOMATIC;
        let first = if known {
            String::new()
        } else {
            format!("{name} does not know {}. ", language_name(wish))
        };
        return format!(
            "{first}{name} recognises the language of each message, among {}: change it as you \
             like.",
            model.languages.len()
        );
    }
    let language = language_name(written);
    match &model.languages[..] {
        _ if written == wish && model.languages.len() > 1 => {
            format!("Every message is written in {language}. {ONE_LANGUAGE}")
        }
        [_] => format!("{name} understands only {language}."),
        _ => format!("{name} does not recognise the language: it writes {language}."),
    }
}
