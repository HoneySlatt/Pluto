//! What opens over the page: a cloud service's key with who will hear the recordings
//! (`CloudVoiceConfiguration.tsx`), and the questions before a download or a removal.

use eframe::egui::{
    self, CornerRadius, Id, Key as Pressed, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use pluto_core::read_aloud::Service;
use pluto_core::voice::{Call, Key, Model, Provider};
use zeroize::Zeroizing;

use super::page::sent_to;
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::secret_field::{forget_typing, forget_undo};
use crate::ui::settings_parts::{Go, Heading, Said, confirm, dialog, show_focus, wrapped};
use crate::ui::voice::{MANAGE, download_label};
use crate::ui::widgets;

pub(super) enum Dialog {
    /// Asks before a model is downloaded, by its id.
    Download(String),
    RemoveModel(String),
    /// A model of *Read aloud*.
    RemoveVoice {
        id: String,
        name: String,
        /// Its file is the person's own.
        linked: bool,
    },
    Cloud(Cloud),
    RemoveKey(&'static Provider),
}

/// What a cloud service is used for: the server's key for it is the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Purpose {
    Dictation,
    ReadAloud,
}

/// A cloud service to use, or its key to change.
pub(super) struct Cloud {
    pub(super) provider: &'static Provider,
    pub(super) purpose: Purpose,
    /// The person chose it: it is used once this is accepted.
    pub(super) enables: bool,
    pub(super) typed: Zeroizing<String>,
    /// Its key was sent: the answer is for this dialog, not for one opened since.
    pub(super) sent: bool,
    pub(super) failure: Option<String>,
}

impl Dialog {
    pub(super) fn cloud(provider: &'static Provider, purpose: Purpose, enables: bool) -> Self {
        Self::Cloud(Cloud {
            provider,
            purpose,
            enables,
            typed: Zeroizing::new(String::new()),
            sent: false,
            failure: None,
        })
    }
}

fn key_field() -> Id {
    Id::new("voice-cloud-key")
}

impl App {
    fn voice_model(&self, id: &str) -> Option<&Model> {
        let mut models = self.voice.models.iter().flatten();
        models.find(|model| model.id == id)
    }

    /// What is open over the page.
    pub(crate) fn voice_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(mut open) = self.voice.page.dialog.take() else {
            return;
        };
        let environment = self.environment_label();
        let said = match &mut open {
            Dialog::Download(id) => match self.voice_model(id) {
                Some(model) => download_dialog(ui, screen, model, &environment),
                None => Some(Said::Close),
            },
            Dialog::RemoveModel(id) => {
                let model = self.voice_model(id);
                let name = model.map_or(id.as_str(), |model| &model.name);
                let linked = model.is_some_and(|model| model.linked_from.is_some());
                let about = if linked {
                    format!("{environment} forgets it. Its file stays where it is.")
                } else {
                    format!("Its file is deleted from {environment}. Using it again downloads it.")
                };
                confirm(ui, screen, &format!("Delete {name}?"), &about, "Delete")
            }
            Dialog::RemoveVoice { name, linked, .. } => {
                let about = if *linked {
                    format!("{environment} forgets it. Its file stays where it is.")
                } else {
                    format!("Its file is deleted from {environment}. Using it again downloads it.")
                };
                confirm(ui, screen, &format!("Delete {name}?"), &about, "Delete")
            }
            Dialog::RemoveKey(provider) => {
                let company = provider.company;
                let read = pluto_core::read_aloud::offered(&self.state.config)
                    && pluto_core::read_aloud::cloud().any(|service| service.id == provider.id);
                let used = if read {
                    "dictation or read aloud"
                } else {
                    "dictation"
                };
                let about = format!(
                    "Everyone using {company} for {used} on {environment} will lose access."
                );
                let title = format!("Remove the {company} key?");
                confirm(ui, screen, &title, &about, "Remove key")
            }
            Dialog::Cloud(cloud) => {
                let keys = self.voice.keys.as_ref();
                let state = KeyState {
                    held: keys.and_then(|keys| keys.held(cloud.provider.id)) == Some(true),
                    manages: self.access.may(MANAGE),
                    connected: self.connected(),
                    saving: self
                        .voice
                        .asking(|call| matches!(call, Call::SaveKey { .. })),
                };
                cloud_dialog(ui, screen, cloud, &state, &environment)
            }
        };
        match (said, open) {
            (None, open) => self.voice.page.dialog = Some(open),
            (Some(Said::Close), Dialog::Cloud(_)) => forget_undo(ui.ctx(), key_field()),
            (Some(Said::Close), _) => {}
            (Some(Said::Go), Dialog::Download(id)) => self.download_model(id),
            (Some(Said::Go), Dialog::RemoveModel(id)) => {
                self.voice.trouble = None;
                self.ask_voice(Call::Remove(id));
            }
            (Some(Said::Go), Dialog::RemoveVoice { id, .. }) => self.remove_voice(id),
            (Some(Said::Go), Dialog::RemoveKey(provider)) => {
                self.ask_voice(Call::SaveKey {
                    provider,
                    key: None,
                });
            }
            (Some(Said::Go), Dialog::Cloud(cloud)) => self.accept_cloud(ui, cloud),
        }
    }

    /// Saves the key typed, or uses the service whose key is already there.
    fn accept_cloud(&mut self, ui: &Ui, mut cloud: Cloud) {
        if cloud.typed.trim().is_empty() {
            self.use_cloud(cloud.provider, cloud.purpose);
            return;
        }
        match Key::new(std::mem::take(&mut cloud.typed)) {
            Ok(key) => {
                forget_undo(ui.ctx(), key_field());
                cloud.failure = None;
                cloud.sent = true;
                let provider = cloud.provider;
                // It stays until the answer, which it shows when it is a refusal.
                self.voice.page.dialog = Some(Dialog::Cloud(cloud));
                self.ask_voice(Call::SaveKey {
                    provider,
                    key: Some(key),
                });
            }
            Err(why) => {
                cloud.failure = Some(why.into());
                self.voice.page.dialog = Some(Dialog::Cloud(cloud));
            }
        }
    }
}

fn download_dialog(ui: &mut Ui, screen: Rect, model: &Model, environment: &str) -> Option<Said> {
    let heading = Heading {
        title: &format!("Download {}?", model.name),
        about: &format!(
            "{environment} downloads {} from Hugging Face, once. It then transcribes with this \
             model.",
            model.size_label()
        ),
        closes: true,
    };
    let go = Go {
        label: &download_label(model),
        enabled: true,
        danger: false,
    };
    dialog(ui, screen, 448.0, &heading, &go, |_| None)
}

/// What the dialog of a key depends on.
struct KeyState {
    held: bool,
    manages: bool,
    connected: bool,
    saving: bool,
}

fn cloud_dialog(
    ui: &mut Ui,
    screen: Rect,
    cloud: &mut Cloud,
    state: &KeyState,
    environment: &str,
) -> Option<Said> {
    let company = cloud.provider.company;
    let reads = cloud.purpose == Purpose::ReadAloud;
    let service = Service::Cloud(cloud.provider);
    let title = match cloud.purpose {
        _ if !cloud.enables => format!("Manage {company} key"),
        Purpose::Dictation => format!("Use {} for dictation?", cloud.provider.label),
        Purpose::ReadAloud => format!("Read replies aloud with {}?", service.label()),
    };
    let about = if reads {
        sent_to(cloud.provider, environment)
    } else {
        cloud.provider.disclosure(environment)
    };
    let enable = if reads {
        format!("Use {}", service.label())
    } else {
        "Enable".to_owned()
    };
    let heading = Heading {
        title: &title,
        about: &about,
        closes: !state.saving,
    };
    let typed = !cloud.typed.trim().is_empty();
    let go = Go {
        label: match (cloud.enables, typed || !state.held) {
            _ if state.saving => "Saving…",
            (true, true) => "Save and enable",
            (true, false) => &enable,
            (false, _) => "Save key",
        },
        enabled: state.connected
            && !state.saving
            && (typed && state.manages || cloud.enables && state.held && !typed),
        danger: false,
    };
    let mut entered = false;
    let said = dialog(ui, screen, 460.0, &heading, &go, |ui| {
        let width = ui.available_width();
        ui.add_space(16.0);
        if !state.manages {
            if !state.held {
                let words = format!("Ask an administrator on {environment} to add an API key.");
                line(ui, &words, theme::muted_foreground());
            }
            return None;
        }
        let name = format!("{company} API key");
        let (label, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
        let medium = font(12.0, Weight::Medium);
        let place = Rect::from_min_size(label.min, Vec2::new(width, 16.0));
        widgets::text_in(ui, place, &name, medium, theme::foreground());
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
        let hint = if state.held {
            "Saved. Type another to replace it"
        } else {
            "Paste the key"
        };
        let response = field(ui, rect, key_field(), &mut cloud.typed, &name, hint, true);
        entered = response.lost_focus() && ui.input(|i| i.key_pressed(Pressed::Enter));
        if state.held && !cloud.enables {
            line(
                ui,
                if reads {
                    "Updating the key keeps read aloud on."
                } else {
                    "Updating the key keeps dictation enabled."
                },
                theme::muted_foreground(),
            );
        }
        if let Some(failure) = &cloud.failure {
            line(ui, failure, theme::error_foreground());
        }
        // The ring around the field is not cut.
        ui.add_space(4.0);
        Some(response.id)
    });
    if entered && go.enabled && said.is_none() {
        return Some(Said::Go);
    }
    said
}

fn line(ui: &mut Ui, words: &str, color: egui::Color32) {
    let width = ui.available_width();
    let at = ui.cursor().min + Vec2::new(0.0, 8.0);
    let height = 8.0 + wrapped(ui, at, words, 12.0, color, width);
    ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
}

/// A field of one line, which a screen reader calls `name`. A secret one is masked, and out of the
/// undo history.
pub(super) fn field(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    text: &mut String,
    name: &str,
    hint: &str,
    secret: bool,
) -> Response {
    let stroke = Stroke::new(1.0, theme::input());
    let radius = CornerRadius::same(10);
    let fill = theme::control_surface();
    ui.painter()
        .rect(rect, radius, fill, stroke, StrokeKind::Inside);
    let inner = rect.shrink2(Vec2::new(11.0, 1.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(id));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    let regular = font(14.0, Weight::Regular);
    let response = child.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .password(secret)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(regular.clone())
            .text_color(theme::foreground())
            .vertical_align(egui::Align::Center)
            .desired_width(inner.width())
            .min_size(Vec2::new(0.0, inner.height())),
    );
    if secret {
        forget_typing(ui.ctx(), id);
    }
    if text.is_empty() {
        widgets::text_in(ui, inner, hint, regular, theme::muted_foreground());
    }
    let named = |node: &mut egui::accesskit::Node| node.set_label(name);
    ui.ctx().accesskit_node_builder(response.id, named);
    show_focus(ui, &response, rect, 10);
    response
}
