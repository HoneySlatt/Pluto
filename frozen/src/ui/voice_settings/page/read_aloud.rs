//! *Read aloud* (`ReadAloudSettingsSection.tsx`): what reads the answers, its model and the
//! download of it, its voice, how fast, in which language, and a sample to hear.

use pluto_core::read_aloud::{
    Catalog, Install, Model, SPEEDS, Service, Settings, WORD_TIMING, cloud, offered,
};

use super::*;
use crate::ui::read_aloud::{install, speed_label};
use crate::ui::voice_settings::dialogs::Purpose;

pub(crate) const READ_ALOUD: &str = "read-aloud";
const ABOUT: &str = "Read completed replies with the play button beside Copy. Hosted providers \
    receive the response text through the selected environment; a local model runs on it.";
const TIMING: &str = "Follows each spoken word exactly and starts reading right at the word you \
    pick. Without it, the highlight is estimated. The model is for non-commercial use only.";
const SAMPLE: &str = "Play a short sample using the selected speech provider.";

impl Page<'_> {
    pub(super) fn read_aloud(&mut self, ui: &mut Ui) {
        let app = self.app;
        if !app.connected() || !offered(&app.state.config) {
            return;
        }
        let settings = app.read_aloud_settings();
        self.sheet.heading(ui, "Read aloud", 0.0);
        self.card(ui, |page, ui| {
            page.reader(ui, &settings);
            let blocked = app.read_aloud_blocked(&settings);
            if settings.service == Service::Off || blocked.is_some() {
                // What is wrong with the service itself was said under its name.
                let scope = blocked.filter(|_| page.is_here(&settings));
                if let Some(why) = scope {
                    page.sheet.say(ui, Tone::Warning, &why);
                }
                return;
            }
            if let Some(missing) = app.read_aloud.lacks() {
                page.sheet.say(ui, Tone::Warning, &install(missing));
            }
            if let Service::Cloud(provider) = &settings.service {
                page.key(ui, provider, Purpose::ReadAloud);
            }
            page.offered(ui, &settings);
            page.speed(ui, &settings);
            page.spoken_language(ui, &settings);
            page.word_timing(ui);
            let about =
                "Read the prose and inline identifiers without narrating fenced code blocks.";
            let skips = settings.skip_code;
            if page.switched(
                ui,
                "read-aloud-code",
                "Skip code blocks",
                about,
                skips,
                true,
            ) {
                let changes = json!({"skipCodeBlocks": !skips});
                page.acts.push(Act::ReadWith(changes));
            }
            page.sample(ui);
        });
    }

    /// A service of this server was chosen.
    fn is_here(&self, settings: &Settings) -> bool {
        settings.service.on_the_server() && settings.reads_on(self.app.voice_environment())
    }

    /// What reads, and who is given the answers for it.
    fn reader(&mut self, ui: &mut Ui, settings: &Settings) {
        let environment = &*self.app.environment_label();
        let kept = "It stays chosen until you choose another.";
        let elsewhere = match settings.server() {
            Some(_) => "Another server",
            None => "No server",
        };
        let about = match &settings.service {
            Service::Off => ABOUT.to_owned(),
            Service::System => {
                format!("Not available here: Pluto does not read with the system’s voices. {kept}")
            }
            Service::Unknown(service) => {
                format!("This version of Pluto does not know “{service}”. {kept}")
            }
            _ if !self.is_here(settings) => format!(
                "{elsewhere} was chosen to read your answers. Choose {environment} to hear them \
                 here."
            ),
            Service::Local => {
                format!("Replies are read by a model on {environment}: their text goes no further.")
            }
            Service::Cloud(provider) => sent_to(provider, environment),
        };
        let label = match &settings.service {
            Service::Local if self.is_here(settings) => environment,
            service if service.on_the_server() && !self.is_here(settings) => elsewhere,
            service => service.label(),
        };
        // What cannot be chosen here is none of the list's.
        let current = match &settings.service {
            Service::Off => OFF,
            service if self.is_here(settings) => service.id(),
            _ => "",
        };
        let services: Vec<Service> = std::iter::once(Service::Local)
            .chain(cloud().map(Service::Cloud))
            .collect();
        let choices = || {
            let listed = services.iter().map(|service| match service {
                Service::Local => Choice::new(service.id(), environment, "A model of its own"),
                _ => Choice::new(
                    service.id(),
                    service.label(),
                    format!("Billed, via {environment}"),
                ),
            });
            listed.chain([Choice::new(OFF, "Off", "")]).collect()
        };
        let words = ("Speech provider", about.as_str());
        let chosen = self.choose_as(
            ui,
            "Read-aloud provider",
            READ_ALOUD,
            words,
            (current, label),
            choices,
        );
        let Some(chosen) = chosen.filter(|chosen| chosen != current) else {
            return;
        };
        let service = services.into_iter().find(|service| service.id() == chosen);
        self.acts.push(match service.unwrap_or(Service::Off) {
            // Who is given the answers is said before they are.
            Service::Cloud(provider) => {
                Act::Open(Dialog::cloud(provider, Purpose::ReadAloud, true))
            }
            service => {
                let environment = self.app.voice_environment();
                Act::ReadWith(Settings::choosing(&service, environment))
            }
        });
    }

    /// The models and the voices of the service, once the server said them.
    fn offered(&mut self, ui: &mut Ui, settings: &Settings) {
        let offer = &self.app.read_aloud.offer;
        if let Some(trouble) = &offer.trouble
            && self.refused(ui, trouble, "read-aloud-again")
        {
            self.acts.push(Act::ReloadVoices);
        }
        let Some(catalog) = &offer.catalog else {
            if offer.trouble.is_none() {
                self.sheet.say(ui, Tone::Quiet, "Loading voices…");
            }
            return;
        };
        if let Some(error) = &catalog.error {
            self.sheet.say(ui, Tone::Error, error);
        }
        let chosen = catalog.model(&settings.model);
        match &settings.service {
            Service::Local => self.speech_models(ui, catalog, chosen),
            Service::Cloud(provider) if catalog.models_offered && !catalog.models.is_empty() => {
                let about = format!("The {} model that reads replies aloud.", provider.company);
                let label = catalog.find(chosen).map_or(chosen, |model| &model.name);
                let choices = || {
                    let models = catalog.models.iter();
                    let hint = |model: &Model| if model.recommended { "Recommended" } else { "" };
                    models
                        .map(|model| Choice::new(&model.id, &model.name, hint(model)))
                        .collect()
                };
                let words = ("Model", about.as_str());
                let picked = self.choose_as(
                    ui,
                    "Read-aloud model",
                    "read-aloud-model",
                    words,
                    (chosen, label),
                    choices,
                );
                if let Some(model) = picked.filter(|model| model != chosen) {
                    let changes = json!({"model": model, "voice": ""});
                    self.acts.push(Act::ReadWith(changes));
                }
            }
            _ => {}
        }
        if catalog.voices_offered && !catalog.models.is_empty() {
            self.voice(ui, catalog.find(chosen), &settings.voice);
        }
    }

    fn voice(&mut self, ui: &mut Ui, model: Option<&Model>, voice: &str) {
        let (title, about) = ("Voice", "An empty value uses the provider’s default voice.");
        let voices = model.map_or(&[][..], |model| &model.voices);
        if voices.is_empty() {
            return self.voice_field(ui, (title, about), voice);
        }
        let named = voices.iter().find(|(id, _)| id == voice);
        let label = match named {
            Some((_, name)) => name,
            None if voice.is_empty() => "Default",
            None => voice,
        };
        let choices = || {
            let voices = voices.iter().map(|(id, name)| Choice::new(id, name, ""));
            std::iter::once(Choice::new("", "Default", ""))
                .chain(voices)
                .collect()
        };
        let picked = self.choose_as(
            ui,
            "Read-aloud voice",
            "read-aloud-voice",
            (title, about),
            (voice, label),
            choices,
        );
        if let Some(picked) = picked.filter(|picked| picked != voice) {
            self.acts.push(Act::ReadWith(json!({"voice": picked})));
        }
    }

    /// The voice of a service that does not list them, by the name it gives it.
    fn voice_field(&mut self, ui: &mut Ui, (title, about): (&str, &str), voice: &str) {
        let size = Vec2::new(self.inner().min(260.0), FIELD);
        let place = self.row(ui, "read-aloud-voice", title, about, size);
        let typed = self.state.voice.get_or_insert_with(|| voice.to_owned());
        let id = Id::new("read-aloud-voice");
        let response = field(
            ui,
            place,
            id,
            typed,
            "Read-aloud voice",
            "Default voice",
            false,
        );
        // Once it is whole: each letter would be a voice that is not.
        if response.lost_focus() {
            let typed = typed.trim().to_owned();
            if typed != voice {
                self.acts.push(Act::ReadWith(json!({"voice": typed})));
            }
        }
        if !response.has_focus() {
            self.state.voice = None;
        }
    }

    fn speed(&mut self, ui: &mut Ui, settings: &Settings) {
        let label = speed_label(settings.speed);
        let choices = || {
            let speeds = SPEEDS.map(speed_label);
            speeds
                .iter()
                .map(|label| Choice::new(label, label, ""))
                .collect()
        };
        let words = ("Speed", "Playback speed.");
        let picked = self.choose_as(
            ui,
            "Read-aloud speed",
            "read-aloud-speed",
            words,
            (&label, &label),
            choices,
        );
        let speed = picked.and_then(|picked| {
            let mut speeds = SPEEDS.into_iter();
            speeds.find(|speed| speed_label(*speed) == picked)
        });
        if let Some(speed) = speed.filter(|speed| *speed != settings.speed) {
            self.acts.push(Act::ReadAt(speed));
        }
    }

    /// The language that the text is said in.
    fn spoken_language(&mut self, ui: &mut Ui, settings: &Settings) {
        let app = self.app;
        let catalog = app.read_aloud.offer.catalog.as_ref();
        let model = catalog.and_then(|catalog| catalog.find(catalog.model(&settings.model)));
        let spoken = model.map_or(&[][..], |model| &model.languages);
        let spoken = || match spoken {
            [] => CLOUD_LANGUAGES.to_vec(),
            spoken => spoken.iter().map(String::as_str).collect(),
        };
        let wish = settings.language.as_str();
        let label = match wish {
            AUTOMATIC => "Automatic",
            code => language_name(code),
        };
        let choices = || languages(&app.system_languages(), spoken(), wish);
        let about = "Automatic lets the provider recognise it from the text.";
        let words = ("Language", about);
        let picked = self.choose_as(
            ui,
            "Read-aloud language",
            "read-aloud-language",
            words,
            (wish, label),
            choices,
        );
        if let Some(language) = picked.filter(|picked| picked != wish) {
            self.acts.push(Act::ReadWith(json!({"language": language})));
        }
    }

    /// The models that the server runs by itself, once downloaded.
    fn speech_models(&mut self, ui: &mut Ui, catalog: &Catalog, chosen: &str) {
        let models = || {
            let models = catalog.models.iter();
            models.filter_map(|model| Some((model, model.install.as_ref()?)))
        };
        let there = |(model, install): &(&Model, &Install)| {
            model.id == chosen || install.installed() || self.fetches(&model.id, install)
        };
        // Until one is there, the one to begin with is proposed too.
        let none = !models().any(|(_, install)| install.installed());
        let shown: Vec<_> = models()
            .filter(|it| self.state.all_voices || there(it) || none && it.0.recommended)
            .collect();
        let count = models().count();
        let all = format!("Show all {count}");
        let more = Button::new(
            if self.state.all_voices {
                "Show fewer"
            } else {
                &all
            },
            Look::Outline,
        );
        let hidden = self.state.all_voices || shown.len() < count;
        let size = Vec2::new(if hidden { more.width(ui) } else { 0.0 }, BUTTON);
        let about = "Downloaded once to the selected environment, which reads replies without the \
                     text leaving it.";
        let place = self.row(ui, "read-aloud-models", "Models", about, size);
        let id = Id::new("read-aloud-all");
        if hidden && more.show(ui, place.min, id).clicked() {
            self.state.all_voices = !self.state.all_voices;
        }
        for (model, install) in shown {
            self.speech_model(ui, model, install, model.id == chosen);
        }
    }

    /// It is on its way, or was just asked for.
    fn fetches(&self, model: &str, install: &Install) -> bool {
        install.arriving() || self.app.read_aloud.offer.requested(model)
    }

    fn speech_model(&mut self, ui: &mut Ui, model: &Model, install: &Install, chosen: bool) {
        if self.fetches(&model.id, install) {
            self.fetching(ui, &model.id, &model.name, &model.name, install);
            return;
        }
        let languages = match &model.languages[..] {
            [] => String::new(),
            [only] => language_name(only).to_owned(),
            many => format!("{} languages", many.len()),
        };
        let recommended = if model.recommended { "Recommended" } else { "" };
        let facts = [recommended, &languages, &install.size_label()];
        let facts = facts.into_iter().filter(|fact| !fact.is_empty());
        let mut about = facts.collect::<Vec<_>>().join(" \u{b7} ");
        if !model.description.is_empty() {
            about = format!("{}\n{about}", model.description);
        }
        if let Some(file) = &install.linked_from {
            about.push_str(&format!("\nUsing your file at {file}"));
        }
        if let ModelState::Unknown(state) = &install.state {
            about.push_str(&unknown_state(state));
        }
        let manages = self.manages_voices();
        let (label, name, icon) = match install.state {
            ModelState::Installed if chosen => ("Selected", "Use", Some("check")),
            ModelState::Installed => ("Use model", "Use", None),
            ModelState::Downloadable => ("Download", "Download", Some("download")),
            _ => ("", "", None),
        };
        let name = format!("{name} {}", model.name);
        let look = if chosen && install.installed() {
            Look::Plain
        } else {
            Look::Outline
        };
        // Which one reads is this device's own setting.
        let free = if install.installed() {
            !chosen
        } else {
            manages
        };
        let button = Button::new(label, look).named(&name).enabled(free);
        let button = match icon {
            Some(icon) => button.icon(icon),
            None => button,
        };
        let first = if label.is_empty() {
            0.0
        } else {
            button.width(ui)
        };
        let more = if install.installed() {
            8.0 + BUTTON
        } else {
            0.0
        };
        let place = self.row(ui, "", &model.name, &about, Vec2::new(first + more, BUTTON));
        let id = Id::new(("read-aloud-model", &model.id));
        if !label.is_empty() && button.show(ui, place.min, id).clicked() {
            self.acts.push(if install.installed() {
                Act::ReadWith(json!({"model": model.id, "voice": ""}))
            } else {
                Act::DownloadVoice(model.id.clone())
            });
        }
        if install.installed() {
            self.voice_removal(ui, place, &model.id, &model.name, install);
        }
    }

    /// The button that takes a model away, at the end of its row.
    fn voice_removal(&mut self, ui: &mut Ui, row: Rect, id: &str, name: &str, install: &Install) {
        let corner = Pos2::new(row.right() - BUTTON, row.top());
        let place = Rect::from_min_size(corner, Vec2::splat(BUTTON));
        let free = self.manages_voices();
        let (icon, tip) = match &install.linked_from {
            Some(_) => (
                "unlink-2",
                format!("Stop using your {name} file; the file stays on disk"),
            ),
            None => ("trash-2", format!("Delete {name}")),
        };
        let button = Id::new(("read-aloud-remove", id));
        if icon_button(ui, place, button, icon, &tip, free).clicked() {
            self.acts.push(Act::Open(Dialog::RemoveVoice {
                id: id.to_owned(),
                name: name.to_owned(),
                linked: install.linked_from.is_some(),
            }));
        }
    }

    /// Whether the server's models can be changed now.
    fn manages_voices(&self) -> bool {
        self.app.access.may(MANAGE) && !self.app.read_aloud.offer.changing()
    }

    /// The row of a model on its way.
    fn fetching(&mut self, ui: &mut Ui, id: &str, title: &str, name: &str, install: &Install) {
        let coming = Coming {
            id,
            title,
            cancel: &format!("Cancel {name} download"),
            size: &install.size_label(),
            state: &install.state,
            downloaded: install.downloaded,
            percent: install.percent(),
            known: install.arriving() && !self.app.read_aloud.offer.gave_up(id),
        };
        if self.on_its_way(ui, "", &coming) {
            self.acts.push(Act::CancelVoice(id.to_owned()));
        }
    }

    /// The model that times the words, for the services that do not say when each one is.
    fn word_timing(&mut self, ui: &mut Ui) {
        let title = "Word timing";
        let catalog = self.app.read_aloud.offer.catalog.as_ref();
        let Some(install) = catalog.and_then(|catalog| catalog.word_timing.as_ref()) else {
            return;
        };
        if self.fetches(WORD_TIMING, install) {
            self.fetching(ui, WORD_TIMING, title, "word timing", install);
            return;
        }
        let mut about = TIMING.to_owned();
        if let ModelState::Unknown(state) = &install.state {
            about.push_str(&unknown_state(state));
        }
        if install.installed() {
            let size = Vec2::splat(BUTTON);
            let place = self.row(ui, "read-aloud-timing", title, &about, size);
            self.voice_removal(ui, place, WORD_TIMING, "the word timing model", install);
            return;
        }
        let label = format!("Download {}", install.size_label());
        let known = install.state == ModelState::Downloadable;
        let button = Button::new(&label, Look::Outline)
            .icon("download")
            .enabled(known && self.manages_voices());
        let size = Vec2::new(button.width(ui), BUTTON);
        let place = self.row(ui, "read-aloud-timing", title, &about, size);
        let id = Id::new("read-aloud-timing");
        if button.show(ui, place.min, id).clicked() {
            self.acts.push(Act::DownloadVoice(WORD_TIMING.to_owned()));
        }
    }

    fn sample(&mut self, ui: &mut Ui) {
        self.sampled = true;
        let state = &self.app.read_aloud;
        let plays = state.plays_sample();
        let about = state.unread_sample.as_deref().unwrap_or(SAMPLE);
        let button = Button::new(
            if plays {
                "Stop preview"
            } else {
                "Play preview"
            },
            Look::Outline,
        );
        let size = Vec2::new(button.width(ui), BUTTON);
        let place = self.row(ui, "read-aloud-preview", "Preview", about, size);
        let id = Id::new("read-aloud-preview");
        if button.show(ui, place.min, id).clicked() {
            self.acts.push(Act::Sample(!plays));
        }
    }
}

/// Said before the first answer is sent to a company, and as long as it reads them.
pub(in crate::ui::voice_settings) fn sent_to(provider: &Provider, environment: &str) -> String {
    let company = provider.company;
    format!(
        "Replies you play are sent to {company} through {environment}, which bills its API key. \
         The key is shared with dictation."
    )
}

fn unknown_state(state: &str) -> String {
    format!("\nThe server says it is “{state}”, which this version of Pluto does not know.")
}
