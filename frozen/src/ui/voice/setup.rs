//! What the first press opens when the server has no model for the person's language
//! (`VoiceInputSetup.tsx`): the model to download, its progress, then the dictation itself.
//!
//! T3 starts the download by itself when the server is on the same machine. Here nothing is
//! downloaded before a press on a button that says how much, and from where.

use eframe::egui::{Id, Pos2, Rect, Sense, Ui, Vec2};
use pluto_core::voice::{
    AUTOMATIC, Model, ModelState, Proposal, effective, few_languages, language_name,
};
use serde_json::json;

use super::{App, Call, VOICE_PAGE};
use crate::theme;
use crate::ui::request_wait;
use crate::ui::settings::Store;
use crate::ui::settings_parts::{Button, Go, Heading, Look, Said, dialog, wrapped};

/// The scope that lets a client change the server's models.
pub(in crate::ui) const MANAGE: &str = "settings:write";

#[derive(Default)]
pub(super) struct Setup {
    /// The model is there and selected.
    done: bool,
}

/// What a click in the dialog's text asked for.
enum Aside {
    CancelDownload(String),
    /// Dictate in this language alone, which the selected model knows.
    Only(String),
    /// Dictate in the few languages of the selected model, by its id.
    Keep(String),
    Settings,
    Reload,
}

/// Where a download comes from, said on the button that starts it.
pub(in crate::ui) fn download_label(model: &Model) -> String {
    format!("Download {} from Hugging Face", model.size_label())
}

/// How far a download is (`VoiceInputSetup.tsx`).
pub(in crate::ui) fn progress_label(state: &ModelState, downloaded: u64, percent: u64) -> String {
    match state {
        ModelState::Verifying => "Verifying…".into(),
        _ if downloaded == 0 => "Starting download…".into(),
        _ => format!("{percent}% downloaded"),
    }
}

/// What a model makes of what is said to it.
pub(in crate::ui) fn languages_label(model: &Model) -> String {
    if let Some(few) = few_languages(&model.languages, model.detects) {
        return format!("Tells apart only {few}");
    }
    let count = model.languages.len();
    match &model.languages[..] {
        [] => "Languages unknown".into(),
        [only] => format!("{} only", language_name(only)),
        _ if model.detects => format!("Recognises {count} languages by itself"),
        _ => format!("{count} languages, to be chosen by hand"),
    }
}

/// A bar that fills with the download, and the room it took.
pub(in crate::ui) fn progress_bar(ui: &Ui, at: Pos2, width: f32, state: &ModelState, percent: u64) {
    let track = Rect::from_min_size(at, Vec2::new(width, 4.0));
    ui.painter().rect_filled(track, 2.0, theme::overlay(0.1));
    let part = if *state == ModelState::Verifying {
        1.0
    } else {
        percent as f32 / 100.0
    };
    let done = Rect::from_min_size(at, Vec2::new(width * part, 4.0));
    ui.painter().rect_filled(done, 2.0, theme::primary());
}

impl App {
    /// The proposed model was selected: the person can speak.
    pub(super) fn setup_selected(&mut self) {
        if let Some(setup) = &mut self.voice.setup {
            setup.done = true;
        }
    }

    /// The dialog, while it is open.
    pub(crate) fn voice_setup_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(setup) = &self.voice.setup else {
            return;
        };
        let wish = self.voice_language();
        let environment = self.environment_label();
        let models = self.voice.models.as_deref();
        let proposal = self.proposed_model();
        let ready = setup.done || proposal == Some(Proposal::Ready);
        let may = self.connected() && self.access.may(MANAGE);
        let selecting = self.voice.asking(|call| matches!(call, Call::Select(_)));
        let mut go = Go {
            label: "Download model",
            enabled: false,
            danger: false,
        };
        let mut lines: Vec<String> = Vec::new();
        let mut arriving = None;
        let label;
        match proposal {
            _ if ready => {
                go = Go {
                    label: "Start dictating",
                    enabled: self.connected(),
                    ..go
                };
                lines.push("Press the microphone, or hold its shortcut, and speak.".into());
            }
            None => lines.push("Loading models…".into()),
            Some(Proposal::Nothing) => {
                go = Go {
                    label: "Open Voice settings",
                    enabled: true,
                    ..go
                };
                lines.push(
                    "No model matches your language. Choose a model or change the language in \
                     Voice settings."
                        .into(),
                );
            }
            Some(Proposal::Use(model)) => {
                label = format!("Use {}", model.name);
                go = Go {
                    label: &label,
                    enabled: may && !selecting,
                    ..go
                };
                lines.extend(why(models.unwrap_or_default(), &wish, model));
                lines.push(format!("{} is already on {environment}.", model.name));
            }
            Some(Proposal::Download(model)) if self.voice.downloading(&model.id) => {
                go.label = "Downloading…";
                lines.push(format!("{} · {}", model.name, model.size_label()));
                arriving = Some(model.clone());
            }
            Some(Proposal::Download(model)) => {
                label = download_label(model);
                go = Go {
                    label: &label,
                    enabled: may && !selecting,
                    ..go
                };
                lines.extend(why(models.unwrap_or_default(), &wish, model));
                lines.push(format!(
                    "{} · {}. {}. It is downloaded once, to {environment}, with a silence \
                     detector of 1.2 MB.",
                    model.name,
                    model.size_label(),
                    languages_label(model),
                ));
            }
            Some(Proposal::Ready) => {}
        }
        if !may && !ready && matches!(proposal, Some(Proposal::Use(_) | Proposal::Download(_))) {
            lines.push("Needs an admin to download.".into());
        }
        // Who speaks one language alone needs no model that tells several apart, nor one that knows
        // more of them, who speaks those of the selected one.
        let selected = models.into_iter().flatten().find(|model| model.active);
        let selected = selected.filter(|_| wish == AUTOMATIC && !ready && arriving.is_none());
        let only = selected
            .map(|model| effective(&model.languages, model.detects, &wish))
            .filter(|only| *only != AUTOMATIC)
            .map(str::to_owned);
        let few = |model: &&Model| few_languages(&model.languages, model.detects).is_some();
        let keep = selected.filter(|model| model.installed()).filter(few);
        let trouble = self.voice.trouble.clone().filter(|_| !ready);
        let heading = Heading {
            title: if ready {
                "Voice input is ready"
            } else {
                "Set up voice input"
            },
            about: &if ready {
                format!("Your audio is transcribed on {environment}.")
            } else {
                format!(
                    "A speech model is needed once. Your audio is transcribed on {environment}."
                )
            },
            closes: true,
        };
        // What it offers changes by itself, as the models come and go.
        let offered = (go.label, &lines, &only, keep.map(|model| &model.id));
        let read = request_wait::takes_presses(ui.ctx(), "voice-setup", offered);
        go.enabled &= read;
        let mut aside = None;
        let said = dialog(ui, screen, 460.0, &heading, &go, |ui| {
            for line in &lines {
                paragraph(ui, line, false);
            }
            if let Some(model) = &arriving {
                let (state, percent) = (&model.state, model.percent());
                paragraph(ui, &progress_label(state, model.downloaded, percent), false);
                let at = ui.cursor().min + Vec2::new(0.0, 10.0);
                let width = ui.available_width();
                progress_bar(ui, at, width, state, percent);
                ui.allocate_exact_size(Vec2::new(width, 14.0), Sense::hover());
            }
            if let Some(trouble) = &trouble {
                paragraph(ui, trouble, true);
            }
            aside = asides(
                ui,
                arriving.as_ref(),
                only,
                keep,
                models.is_none(),
                ready,
                read,
            );
            None
        });
        // Read before the proposal's models are let go of.
        let chosen = match proposal {
            Some(Proposal::Use(model)) => Some(Call::Select(model.id.clone())),
            Some(Proposal::Download(model)) => Some(Call::Download(model.id.clone())),
            _ => None,
        };
        match said {
            Some(Said::Close) => self.close_setup(),
            Some(Said::Go) if ready => {
                self.close_setup();
                self.in_active_pane(Self::start_dictation);
            }
            Some(Said::Go) => match chosen {
                Some(Call::Download(id)) => self.download_model(id),
                Some(call) => {
                    self.voice.trouble = None;
                    self.ask_voice(call);
                }
                None => aside = Some(Aside::Settings),
            },
            None => {}
        }
        match aside {
            Some(Aside::CancelDownload(id)) => self.cancel_download(id),
            Some(Aside::Only(language)) => {
                self.voice.trouble = None;
                self.update_setting(Store::Client, "speechLanguage", json!(language));
            }
            Some(Aside::Keep(id)) => {
                self.voice.trouble = None;
                self.keep_model(&id);
            }
            Some(Aside::Settings) => {
                self.close_setup();
                self.open_settings_page(VOICE_PAGE);
            }
            Some(Aside::Reload) => {
                self.voice.trouble = None;
                self.ask_voice(Call::Models);
            }
            None => {}
        }
    }

    fn close_setup(&mut self) {
        self.voice.setup = None;
        self.voice.trouble = None;
    }
}

/// Why another model than the selected one, when that one is there.
pub(in crate::ui) fn why(models: &[Model], wish: &str, proposed: &Model) -> Option<String> {
    let selected = models.iter().find(|model| model.active)?;
    if !selected.installed() || selected.id == proposed.id {
        return None;
    }
    let written = effective(&selected.languages, selected.detects, wish);
    if wish == AUTOMATIC
        && let Some(few) = few_languages(&selected.languages, selected.detects)
    {
        return Some(format!("{} tells apart only {few}.", selected.name));
    }
    if written == AUTOMATIC {
        return Some(format!("{} does not know your language.", selected.name));
    }
    let language = language_name(written);
    Some(if selected.languages.len() == 1 {
        format!("{} understands only {language}.", selected.name)
    } else {
        format!(
            "{} does not recognise the language by itself: it would write everything in \
             {language}.",
            selected.name
        )
    })
}

/// The buttons under the text, each on what is there to change, once it was there to be `read`.
fn asides(
    ui: &mut Ui,
    arriving: Option<&Model>,
    only: Option<String>,
    keep: Option<&Model>,
    unlisted: bool,
    ready: bool,
    read: bool,
) -> Option<Aside> {
    let one = only
        .as_ref()
        .map(|only| format!("I dictate only in {}", language_name(only)));
    let kept = keep.map(|model| format!("Keep {}", model.name));
    let mut buttons: Vec<(&str, Aside)> = Vec::new();
    if let Some(model) = arriving {
        buttons.push(("Cancel download", Aside::CancelDownload(model.id.clone())));
    }
    if let (Some(label), Some(only)) = (&one, only) {
        buttons.push((label, Aside::Only(only)));
    }
    if let (Some(label), Some(model)) = (&kept, keep) {
        buttons.push((label, Aside::Keep(model.id.clone())));
    }
    if unlisted {
        buttons.push(("Retry loading models", Aside::Reload));
    }
    if !ready {
        buttons.push(("Other models", Aside::Settings));
    }
    let width = ui.available_width();
    let start = ui.cursor().min + Vec2::new(0.0, 14.0);
    let mut at = start;
    let mut aside = None;
    for (label, asked) in buttons {
        let button = Button::new(label, Look::Outline);
        let wide = button.width(ui);
        if at.x > start.x && at.x + wide > start.x + width {
            at = Pos2::new(start.x, at.y + 32.0);
        }
        let id = Id::new(("voice-setup", label));
        if request_wait::button(ui, read, |ui| button.show(ui, at, id)) {
            aside = Some(asked);
        }
        at.x += wide + 8.0;
    }
    let height = at.y - ui.cursor().min.y + 26.0;
    ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    aside
}

fn paragraph(ui: &mut Ui, text: &str, wrong: bool) {
    let width = ui.available_width();
    let at = ui.cursor().min + Vec2::new(0.0, 10.0);
    let color = if wrong {
        theme::error_foreground()
    } else {
        theme::muted_foreground()
    };
    let height = 10.0 + wrapped(ui, at, text, 13.0, color, width);
    ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
}
