//! Settings → Voice (`VoiceSettingsPanel.tsx`): where speech is turned into text, the model and its
//! download, the language, the clean-up, the person's dictionary, how the shortcut works, and what
//! reads the answers aloud.
//!
//! What the server says is kept in `ui::voice`, which the composer reads too, and in
//! `ui::read_aloud`. Here are what the page has open, what it asks for when it opens, and its drawing
//! (`page`, `dialogs`).

mod dialogs;
pub(crate) mod page;
mod select;
#[cfg(test)]
mod tests;

use pluto_core::read_aloud::{Service, Settings, offered};
use pluto_core::voice::{Call, Destination, OPENROUTER, Provider};

use crate::app::{App, Screen};
use crate::ui::settings::Store;
use crate::ui::toasts::{Kind, Toast};
use dialogs::{Dialog, Purpose};

/// Index of the Voice page in `PAGES`.
pub const VOICE_PAGE: usize = 15;

/// What the page has open.
#[derive(Default)]
pub(crate) struct VoiceSettings {
    open: bool,
    /// What the page shows was asked for since it opened, and since the server came back.
    asked: bool,
    dialog: Option<Dialog>,
    /// Every model is listed, not only those on the server.
    all: bool,
    /// The same for those that read aloud.
    all_voices: bool,
    /// What is typed for the dictionary, and what is wrong with it.
    typed: String,
    /// The word that takes a misspelling, and what is typed for it.
    misspelling: Option<(usize, String)>,
    fault: Option<String>,
    /// What is typed for a voice that no list has.
    voice: Option<String>,
    /// Where the open list of choices is.
    list: select::List,
    /// The downloads the person gave up: they end without an error.
    given_up: Vec<String>,
}

impl VoiceSettings {
    /// Escape closes what the page has open before the settings.
    pub(crate) fn takes_escape(&self) -> bool {
        self.dialog.is_some() || self.misspelling.is_some()
    }

    pub(super) fn gave_up(&self, model: &str) -> bool {
        self.given_up.iter().any(|id| id == model)
    }

    pub(super) fn give_up(&mut self, model: &str) {
        if !self.gave_up(model) {
            self.given_up.push(model.to_owned());
        }
    }

    pub(super) fn keep(&mut self, model: &str) {
        self.given_up.retain(|id| id != model);
    }

    /// The page closes with what was typed there, the key with it.
    fn close(&mut self) {
        *self = Self {
            given_up: std::mem::take(&mut self.given_up),
            ..Self::default()
        };
    }
}

impl App {
    pub(super) fn voice_page_open(&self) -> bool {
        self.screen == Screen::Main && self.settings_page == Some(VOICE_PAGE)
    }

    /// Every frame: asks for what the open page shows and is not known yet. A question that failed
    /// is asked again when the person says so.
    pub(crate) fn watch_voice_page(&mut self) {
        if !self.voice_page_open() {
            if self.voice.page.open {
                self.voice.page.close();
                self.voice.trouble = None;
            }
            return;
        }
        self.voice.page.open = true;
        if !self.connected() {
            self.voice.page.asked = false;
            return;
        }
        if !self.voice.page.asked {
            self.voice.page.asked = true;
            self.forget_voice_lists();
        }
        if self.voice.trouble.is_some() {
            return;
        }
        let capabilities = self.voice_capabilities();
        if capabilities.server && self.voice.status.is_none() {
            self.ask_voice(Call::Status);
        }
        if capabilities.server && self.voice.models.is_none() {
            self.ask_voice(Call::Models);
        }
        let reads = offered(&self.state.config);
        if (capabilities.cloud || reads) && self.voice.keys.is_none() {
            self.ask_voice(Call::Keys);
        }
        let router = matches!(
            self.voice_destination(),
            Destination::Cloud { provider, .. } if provider.id == OPENROUTER
        );
        if capabilities.cloud && router && self.voice.cloud_models.is_none() {
            self.ask_voice(Call::CloudModels);
        }
    }

    fn forget_voice_lists(&mut self) {
        self.voice.trouble = None;
        self.voice.status = None;
        self.voice.models = None;
        self.voice.keys = None;
        self.voice.cloud_models = None;
    }

    fn set_voice_destination(&mut self, destination: &Destination) {
        if let Some(setting) = destination.setting(self.voice_environment()) {
            self.update_setting(Store::Client, "voiceDestination", setting);
        }
    }

    /// A service whose key the server holds is used from now on.
    fn use_cloud(&mut self, provider: &'static Provider, purpose: Purpose) {
        match purpose {
            Purpose::Dictation => self.set_voice_destination(&Destination::Cloud {
                provider,
                model: provider.default_model().map(str::to_owned),
            }),
            Purpose::ReadAloud => {
                let service = Service::Cloud(provider);
                let changes = Settings::choosing(&service, self.voice_environment());
                self.change_read_aloud(&changes);
            }
        }
    }

    /// The server took the key, or forgot it.
    pub(super) fn cloud_key_saved(&mut self, provider: &'static Provider, held: bool) {
        // The dialog may have closed, and another be open.
        let dialog = &mut self.voice.page.dialog;
        let sent = dialog.take_if(|open| matches!(open, Dialog::Cloud(cloud) if cloud.sent));
        if held
            && let Some(Dialog::Cloud(cloud)) = sent
            && cloud.enables
        {
            self.use_cloud(provider, cloud.purpose);
        }
        // What the service offers may depend on the key.
        self.read_aloud.offer.reload();
        let title = if held {
            format!("{} API key saved", provider.company)
        } else {
            format!("{} API key removed", provider.company)
        };
        self.toasts.add(Toast::new(Kind::Success, title));
    }

    pub(super) fn cloud_key_refused(&mut self, why: String) {
        if let Some(Dialog::Cloud(cloud)) = &mut self.voice.page.dialog
            && cloud.sent
        {
            cloud.sent = false;
            cloud.failure = Some(why);
            return;
        }
        self.toasts
            .add(Toast::new(Kind::Error, "Could not change the API key").description(why));
    }
}
