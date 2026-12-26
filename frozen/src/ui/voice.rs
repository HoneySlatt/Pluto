//! Dictation in the composer, T3's way (`voice-input/controller.ts`, `voiceInputSession.ts`): the
//! client records, the server turns the sound into text, and the text goes in the draft it was
//! spoken for, whichever thread is open by then.
//!
//! One dictation at a time. It goes from phase to phase in `watch_voice`, once a frame; the
//! requests run on threads of their own and the sound is recorded by a program (`recorder`). Its
//! composer draws it (`controls`), and the first press opens `setup` when the server lacks a model
//! that knows the person's language.
//!
//! Two composers can be on screen, the main view's and the panel's: what is about the dictation runs
//! in the one it was started from (`in_its_composer`), never in the one that happens to be drawn.

mod controls;
mod recorder;
mod setup;
#[cfg(test)]
pub(super) mod testing;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

use eframe::egui;
use pluto_core::http::Cancel;
use pluto_core::voice::{
    AUTOMATIC, Answer, CLOUD_LANGUAGES, Call, Capabilities, Cleaning, Destination, Draft,
    EngineState, Failure, Keys, Model, ModelState, Place, Proposal, Reason, Recorded, Sound,
    Status, Vocabulary, commit, effective, propose, read_words, send, system_languages,
};
use serde_json::Value;

use crate::app::App;
use crate::ui::cite;
use crate::ui::composer::{Mode, SendIntent};
use crate::ui::drafts::ComposerDraft;
use crate::ui::settings::Store;
use crate::ui::toasts::{Action, Kind, Toast};
use crate::ui::voice_settings::VOICE_PAGE;
use recorder::{Progress, Recorders, Recording, Trouble};

pub(super) use controls::COMMAND;
pub(super) use recorder::{die_with_this_thread, program};
pub(super) use setup::{
    MANAGE, download_label, languages_label, progress_bar, progress_label, why,
};

/// The scope that lets a client dictate, as it lets it send a message.
pub(super) const OPERATE: &str = "orchestration:operate";
/// Between two looks at a download's progress, while it is shown.
const DOWNLOAD_POLL: Duration = Duration::from_secs(1);
/// How long "No speech heard" stays.
const QUIET_NOTE: Duration = Duration::from_millis(2500);
const NOT_SENT: &str = "Transcript added to its draft, not sent";

/// Before the id of a model of few languages, among the notices that are not shown again: the
/// person said that it knows theirs.
pub(crate) const KEPT_MODEL: &str = "voice-model:";

/// Dictation's state, for the client and the server it is connected to.
#[derive(Default)]
pub(crate) struct Voice {
    dictation: Option<Dictation>,
    /// Why the last one gave nothing.
    note: Option<Note>,
    setup: Option<setup::Setup>,
    hold: Option<controls::Hold>,
    /// The message that goes now that its transcript is in. The composer takes it in the same frame,
    /// or nobody does.
    sending: Option<Pending>,
    jobs: Vec<Job>,
    /// The downloads whose end this client did not hear, and why: the list of models tells.
    unheard: Vec<(String, String)>,
    /// What the server last said of its model, of all it offers, of its keys, and of OpenRouter's
    /// models. Each is asked again when it is needed again.
    pub(super) status: Option<Status>,
    pub(super) models: Option<Vec<Model>>,
    pub(super) keys: Option<Keys>,
    pub(super) cloud_models: Option<Vec<(String, String)>>,
    /// Why one of them could not be had, or a change could not be made.
    pub(super) trouble: Option<String>,
    asked_models: Option<Instant>,
    /// Counts the dictations.
    number: u64,
    /// What each view drew of it in this frame, and in the last one: a recording always has its
    /// controls on screen.
    drawn: controls::Views,
    shown: controls::Views,
    /// What the settings page has open.
    pub(super) page: crate::ui::voice_settings::VoiceSettings,
    /// The programs that record and the system's languages, when a test gives them.
    recorders: Option<Recorders>,
    languages: Option<Vec<String>>,
}

struct Dictation {
    /// The composer it was started from, by its key.
    composer: String,
    /// The queued message that was open there.
    queued: Option<String>,
    project: Option<String>,
    phase: Phase,
    /// Where its text goes.
    place: Place,
    /// The message goes once the text is in.
    send: Option<Send>,
    /// Tells its requests from an earlier one's.
    number: u64,
}

enum Phase {
    /// The server is asked whether it can transcribe. Nothing is recorded yet, or what an earlier
    /// one kept waits to be sent again.
    Preparing(Option<Sound>),
    Recording(Recording),
    Transcribing(Sound),
    /// The transcript, as it was before the clean-up.
    CleaningUp(String),
}

/// How a message was sent while its text was still spoken.
#[derive(Clone, Copy)]
pub(super) struct Send {
    pub(super) intent: Option<SendIntent>,
    /// Steer rather than queue, or the other way round.
    pub(super) alternate: bool,
}

/// A message sent that way, whose text is whole at last.
struct Pending {
    composer: String,
    queued: Option<String>,
    send: Send,
}

/// Why a dictation gave nothing, over the composer it was for.
struct Note {
    composer: String,
    title: &'static str,
    detail: String,
    /// It goes away by itself.
    quiet: bool,
    /// The settings can mend it.
    settings: bool,
    /// What was recorded, when it can be sent again.
    kept: Option<Kept>,
    since: Instant,
}

struct Kept {
    sound: Sound,
    place: Place,
    queued: Option<String>,
    project: Option<String>,
}

struct Job {
    call: Call,
    /// The dictation it is for.
    dictation: Option<u64>,
    answer: Receiver<Result<Answer, Failure>>,
    cancel: Cancel,
}

impl Note {
    fn new(composer: &str, title: &'static str, detail: impl Into<String>) -> Self {
        Self {
            composer: composer.to_owned(),
            title,
            detail: detail.into(),
            quiet: false,
            settings: false,
            kept: None,
            since: Instant::now(),
        }
    }
}

impl Voice {
    /// Another server: its models, its keys and what was being said to it are gone. The program
    /// that records stops with the dictation.
    pub(crate) fn forget_server(&mut self) {
        for job in self.jobs.drain(..) {
            // A download goes on without this client; a recording is for nobody any more.
            if job.dictation.is_some() {
                job.cancel.cancel();
            }
        }
        *self = Self {
            recorders: self.recorders.take(),
            languages: self.languages.take(),
            ..Self::default()
        };
    }

    /// The window closes: the microphone with it.
    pub(crate) fn stop(&mut self) {
        self.dictation = None;
    }

    /// Whether a dictation is open, in whatever step it is.
    pub(super) fn dictating(&self) -> bool {
        self.dictation.is_some()
    }

    /// Whether a transcript is still to come for `composer`.
    pub(crate) fn awaited_in(&self, composer: &str) -> bool {
        self.dictation
            .as_ref()
            .is_some_and(|dictation| dictation.composer == composer)
    }

    /// Whether something said for `composer` is not written yet: its transcript is to come, or can
    /// be asked for again.
    pub(crate) fn holds_words_for(&self, composer: &str) -> bool {
        let note = self.note.as_ref().filter(|note| note.kept.is_some());
        self.awaited_in(composer) || note.is_some_and(|note| note.composer == composer)
    }

    /// The request for `matching` is on its way.
    pub(super) fn asking(&self, matching: impl Fn(&Call) -> bool) -> bool {
        self.jobs.iter().any(|job| matching(&job.call))
    }

    /// The model `id` is being downloaded, as far as this client knows.
    pub(super) fn downloading(&self, id: &str) -> bool {
        let listed = self.models.iter().flatten();
        listed.filter(|model| model.id == id).any(Model::arriving)
            || self.asking(|call| matches!(call, Call::Download(of) if of == id))
    }

    /// Gives up the requests of the dictation `number`: a late answer is for no other.
    fn drop_jobs_of(&mut self, number: u64) {
        self.jobs.retain(|job| {
            let ours = job.dictation == Some(number);
            if ours {
                job.cancel.cancel();
            }
            !ours
        });
    }
}

impl App {
    pub(super) fn voice_capabilities(&self) -> Capabilities {
        Capabilities::read(&self.state.config)
    }

    /// The server a destination is chosen for, by its id.
    pub(super) fn voice_environment(&self) -> &str {
        let id = self.state.config["environment"]["environmentId"].as_str();
        id.unwrap_or_default()
    }

    pub(super) fn voice_destination(&self) -> Destination {
        let setting = self.client_setting("voiceDestination");
        match Destination::read(&setting, self.voice_environment()) {
            // On this computer the sound stays where it is spoken: the press is the choice.
            Destination::Unset if self.server_is_local() => Destination::Server,
            destination => destination,
        }
    }

    /// Who hears the recording, when it leaves this computer.
    fn dictation_leaves_for(&self) -> Option<String> {
        match self.voice_destination() {
            Destination::Cloud { provider, .. } => Some(provider.company.to_owned()),
            _ if self.server_is_local() => None,
            _ => Some(self.environment_label()),
        }
    }

    /// The language wished: a code, or [`AUTOMATIC`].
    pub(super) fn voice_language(&self) -> String {
        let setting = self.client_setting("speechLanguage");
        let wish = setting.as_str().filter(|wish| !wish.is_empty());
        wish.unwrap_or(AUTOMATIC).to_owned()
    }

    pub(super) fn system_languages(&self) -> Vec<String> {
        let given = self.voice.languages.clone();
        given.unwrap_or_else(system_languages)
    }

    /// The composer offers dictation: the server can do it, and the person did not turn it off.
    fn dictation_offered(&self) -> bool {
        self.voice_capabilities().any() && self.voice_destination() != Destination::Off
    }

    /// Every frame: takes the answers, and follows the recording and the downloads on screen.
    pub(crate) fn watch_voice(&mut self, ctx: &egui::Context) {
        self.voice.shown = std::mem::take(&mut self.voice.drawn);
        if let Some(pending) = self.voice.sending.take() {
            // Its composer was not there to send it, or an approval had taken its place.
            self.dictation_out_of_reach(&pending.composer);
        }
        self.keep_to_its_place(ctx);
        self.take_voice_answers();
        self.watch_recording();
        self.watch_hold(ctx);
        self.watch_voice_page();
        self.watch_downloads(ctx);
        if let Some(note) = &self.voice.note
            && note.quiet
        {
            match QUIET_NOTE.checked_sub(note.since.elapsed()) {
                Some(left) => ctx.request_repaint_after(left),
                None => self.voice.note = None,
            }
        }
    }

    /// A recording that was asked for starts in front of whoever asked, or not at all: the server
    /// may answer long after they left the composer, or the window.
    fn keep_to_its_place(&mut self, ctx: &egui::Context) {
        let dictation = self.voice.dictation.as_ref();
        let waits = dictation.filter(|it| matches!(it.phase, Phase::Preparing(None)));
        let Some((composer, queued)) = waits.map(|it| (it.composer.clone(), it.queued.clone()))
        else {
            return;
        };
        let open = self.in_its_composer(&composer, queued.as_deref(), |_| ());
        let here = open.is_some() && self.composer_in_sight(&composer);
        if !(here && ctx.input(|i| i.focused)) {
            self.cancel_dictation();
        }
    }

    /// Starts a dictation for the composer on screen, or ends the one that records.
    fn press_dictation(&mut self) {
        match self.voice.dictation.as_ref().map(|it| &it.phase) {
            Some(Phase::Recording(_)) => self.finish_dictation(),
            Some(Phase::Preparing(None)) => self.cancel_dictation(),
            // The last one's text is still on its way.
            Some(Phase::Preparing(Some(_)) | Phase::Transcribing(_) | Phase::CleaningUp(_)) => {}
            // A new one would lose what was recorded.
            None if self.kept_here() => self.retry_dictation(),
            None => self.start_dictation(),
        }
    }

    /// What was recorded for the composer on screen waits to be sent again.
    fn kept_here(&self) -> bool {
        let note = self.voice.note.as_ref();
        note.is_some_and(|note| note.kept.is_some() && note.composer == self.composer_key(false))
    }

    fn start_dictation(&mut self) {
        // The microphone would hear the answer being read.
        self.read_aloud.stop();
        let project = self
            .current_thread()
            .map(|thread| thread.project_id.clone());
        let project = project.or_else(|| self.draft_project().map(|project| project.id));
        self.voice.number += 1;
        self.prepare(Dictation {
            composer: self.composer_key(false),
            queued: self.queued_message_open(),
            project,
            phase: Phase::Preparing(None),
            place: self.caret_place(),
            send: None,
            number: self.voice.number,
        });
    }

    /// Has the server say again, before each dictation, what it would transcribe with: another
    /// client may have changed the model since, or removed the key.
    fn prepare(&mut self, dictation: Dictation) {
        self.voice.note = None;
        self.voice.trouble = None;
        self.voice.status = None;
        self.voice.models = None;
        self.voice.keys = None;
        self.voice.dictation = Some(dictation);
        self.prepare_dictation();
    }

    /// Goes from one question to the next until the server is known to be ready, then records, or
    /// sends what was kept.
    fn prepare_dictation(&mut self) {
        let Some(Dictation {
            phase: Phase::Preparing(sound),
            ..
        }) = &self.voice.dictation
        else {
            return;
        };
        let kept = sound.is_some();
        if !self.connected() {
            self.dictation_failed(
                "Voice input unavailable",
                "Environment disconnected.",
                false,
            );
            return;
        }
        if !self.access.may(OPERATE) {
            let why = "This connection does not have the orchestration:operate scope.";
            self.dictation_failed("Voice input unavailable", why, false);
            return;
        }
        let capabilities = self.voice_capabilities();
        let refused = |why: String| ("Voice input unavailable", why);
        let (title, why) = match self.voice_destination() {
            // What was recorded is not lost for a change of the settings.
            Destination::Off if kept => refused(
                "Voice input is turned off. Choose where it goes in Settings → Voice.".into(),
            ),
            Destination::Off => return self.cancel_dictation(),
            Destination::Unset if kept => {
                refused("Choose where your recordings go in Settings → Voice.".into())
            }
            Destination::Unset => {
                self.cancel_dictation();
                let row = crate::ui::voice_settings::page::DESTINATION;
                return self.open_settings_result(VOICE_PAGE, row.into());
            }
            Destination::Elsewhere => refused(format!(
                "Your recordings go to another server: nothing was sent to {}. Choose it in \
                 Settings → Voice to dictate here.",
                self.environment_label()
            )),
            Destination::Unknown(service) => refused(format!(
                "This version of Pluto does not know how to transcribe with “{service}”. Choose \
                 another way in Settings → Voice."
            )),
            Destination::Cloud { provider, .. } if !capabilities.cloud => refused(format!(
                "This server does not send recordings to {}. Choose another way in Settings → \
                 Voice.",
                provider.company
            )),
            Destination::Cloud { provider, .. } => match &self.voice.keys {
                None => return self.ask_voice(Call::Keys),
                Some(keys) if keys.held(provider.id) == Some(true) => return self.dictate(),
                Some(_) => refused(format!(
                    "Add your {} API key in Settings → Voice.",
                    provider.company
                )),
            },
            Destination::Server if !capabilities.server => refused(
                "This server has no speech model of its own. Choose a cloud service in Settings → \
                 Voice."
                    .into(),
            ),
            Destination::Server => {
                if self.client_setting("voiceDestination").is_null() {
                    // Not asked again, here nor in the settings.
                    let here = Destination::Server.setting(self.voice_environment());
                    self.update_setting(
                        Store::Client,
                        "voiceDestination",
                        here.unwrap_or_default(),
                    );
                }
                return self.prepare_model(kept);
            }
        };
        self.dictation_failed(title, why, true);
    }

    fn prepare_model(&mut self, kept: bool) {
        let installed = match &self.voice.status {
            None => return self.ask_voice(Call::Status),
            Some(Status::Unsupported(reason)) => {
                let reason = reason.clone();
                self.dictation_failed("Voice input is not available", reason, true);
                return;
            }
            Some(Status::Supported(engine)) => {
                let installed = engine.state != EngineState::MissingModel;
                let fits = engine.fits(&self.voice_language(), &self.system_languages());
                if installed && (fits || self.keeps_model(&engine.model_id)) {
                    return self.dictate();
                }
                installed
            }
        };
        match self.proposed_model() {
            None => self.ask_voice(Call::Models),
            Some(Proposal::Ready) => self.dictate(),
            // No model would do better.
            Some(Proposal::Nothing) if installed => self.dictate(),
            // A dialog would lose what was recorded.
            Some(_) if kept => {
                let why = format!(
                    "The model selected on {} does not know your language. Choose another in \
                     Settings → Voice, then try again.",
                    self.environment_label()
                );
                self.dictation_failed("Voice input unavailable", why, true);
            }
            Some(_) => {
                self.voice.dictation = None;
                self.voice.setup = Some(setup::Setup::default());
            }
        }
    }

    /// The model for the language wished, among those the server listed.
    pub(super) fn proposed_model(&self) -> Option<Proposal<'_>> {
        let models = self.voice.models.as_deref()?;
        let selected = models.iter().find(|model| model.active);
        if selected.is_some_and(|model| model.installed() && self.keeps_model(&model.id)) {
            return Some(Proposal::Ready);
        }
        let (wish, system) = (self.voice_language(), self.system_languages());
        Some(propose(models, &wish, &system))
    }

    /// Whether the person said that a model of few languages knows theirs.
    fn keeps_model(&self, id: &str) -> bool {
        let said = self
            .dismissed_notices
            .contains(&format!("{KEPT_MODEL}{id}"));
        said && self.voice_language() == AUTOMATIC
    }

    fn keep_model(&mut self, id: &str) {
        self.dismissed_notices.insert(format!("{KEPT_MODEL}{id}"));
        crate::app::save_ui_state(self);
    }

    /// The server is ready.
    fn dictate(&mut self) {
        let Some(mut dictation) = self.voice.dictation.take() else {
            return;
        };
        match std::mem::replace(&mut dictation.phase, Phase::Preparing(None)) {
            Phase::Preparing(Some(sound)) => self.transcribe(dictation, sound),
            _ => self.record_dictation(dictation),
        }
    }

    fn record_dictation(&mut self, mut dictation: Dictation) {
        let Some(ctx) = &self.egui_ctx else {
            return;
        };
        let recorders = self.voice.recorders.clone();
        let recorders = recorders.unwrap_or_else(recorder::system);
        dictation.phase = Phase::Recording(Recording::start(&recorders, crate::repaint(ctx)));
        self.voice.dictation = Some(dictation);
    }

    fn watch_recording(&mut self) {
        let Some(Dictation {
            phase: Phase::Recording(recording),
            ..
        }) = &self.voice.dictation
        else {
            return;
        };
        match recording.progress() {
            // Its controls left the screen, for the settings or another page: nothing is recorded
            // out of sight, and what was said is kept.
            Progress::Starting if !self.dictation_in_sight() => self.cancel_dictation(),
            Progress::Listening if !self.dictation_in_sight() => self.finish_dictation(),
            Progress::Starting | Progress::Listening => {}
            Progress::Full => {
                self.finish_dictation();
                self.toasts.add(
                    Toast::new(Kind::Info, "Recording stopped")
                        .description("A dictation lasts five minutes at most."),
                );
            }
            Progress::Cut => {
                self.finish_dictation();
                // When there was nothing to keep, why is said over the composer.
                if self.voice.dictation.is_some() {
                    self.toasts.add(
                        Toast::new(Kind::Warning, "Recording interrupted")
                            .description("The microphone stopped. What was said before is kept."),
                    );
                }
            }
            Progress::Failed(Trouble::NoRecorder) => self.dictation_failed(
                "No recorder found",
                "Pluto records with pw-record, PipeWire's own tool, or with ffmpeg. Neither is \
                 installed: install one of them, then try again.",
                false,
            ),
            Progress::Failed(Trouble::NoMicrophone) => self.dictation_failed(
                "No mic found",
                "No microphone found. Connect one, or choose it as the input in the system's \
                 sound settings.",
                false,
            ),
            Progress::Failed(Trouble::Failed(words)) => {
                let words = format!("Could not start voice recording. {words}");
                self.dictation_failed("Couldn’t start", words, false);
            }
        }
    }

    /// Stops recording and has what was said transcribed.
    fn finish_dictation(&mut self) {
        let Some(mut dictation) = self.voice.dictation.take() else {
            return;
        };
        let recording = match dictation.phase {
            Phase::Recording(recording) => recording,
            phase => {
                dictation.phase = phase;
                self.voice.dictation = Some(dictation);
                return;
            }
        };
        // The text goes where the cursor is now, unless its composer holds something else, or is no
        // longer open.
        dictation.phase = Phase::Preparing(None);
        let queued = dictation.queued.as_deref();
        let place = self.in_its_composer(&dictation.composer, queued, |app| app.caret_place());
        if let Some(place) = place {
            dictation.place = place;
        }
        let take = recording.finish();
        if take.sound.is_empty() || take.mute {
            let heard = !take.sound.is_empty();
            let detail = if heard {
                "The microphone gave only silence. Is it muted?"
            } else {
                "No speech was detected."
            };
            let mut note = Note::new(&dictation.composer, "No speech heard", detail);
            note.quiet = !heard;
            self.voice.note = Some(note);
            return;
        }
        let sound = Sound(Arc::new(take.sound));
        self.transcribe(dictation, sound);
    }

    fn transcribe(&mut self, mut dictation: Dictation, sound: Sound) {
        let cloud = match self.voice_destination() {
            Destination::Cloud { provider, model } => Some((provider, model)),
            Destination::Server => None,
            // It changed while the person spoke: why is said, and nothing goes there.
            Destination::Unset
            | Destination::Off
            | Destination::Elsewhere
            | Destination::Unknown(_) => {
                dictation.phase = Phase::Preparing(Some(sound));
                self.voice.dictation = Some(dictation);
                self.prepare_dictation();
                return;
            }
        };
        let call = Call::Transcribe {
            sound: sound.clone(),
            with: self.recorded_with(dictation.project.as_deref()),
            cloud,
        };
        dictation.phase = Phase::Transcribing(sound);
        let number = dictation.number;
        self.voice.dictation = Some(dictation);
        self.ask_voice_for(call, Some(number));
    }

    /// What goes with a recording, from the settings.
    fn recorded_with(&self, project: Option<&str>) -> Recorded {
        let on = |key: &str| self.client_setting(key) != false;
        let title = project
            .and_then(|id| self.state.project(id))
            .map(|project| project.title.clone());
        Recorded {
            language: self.voice_language(),
            translate: self.client_setting("speechTranslateToEnglish") == true,
            vocabulary: Vocabulary::new(
                &read_words(&self.project_words(project)),
                &read_words(&self.client_setting("speechCustomWords")),
                &title.as_deref().into_iter().collect::<Vec<_>>(),
            ),
            remove_fillers: on("speechRemoveFillerWords"),
            filter_silence: on("speechSilenceFiltering"),
            pcm16: self.voice_capabilities().pcm16,
        }
    }

    /// The words the server keeps for a project, or for all of them.
    fn project_words(&self, project: Option<&str>) -> Value {
        const KEY: &str = "speechProjectCustomWords";
        let settings = &self.state.config["settings"];
        let own = project.map(|id| &settings["projectSettingsOverrides"][id][KEY]);
        let own = own.filter(|words| words.is_array());
        own.unwrap_or(&settings[KEY]).clone()
    }

    /// The transcript came: it is cleaned first when the person asked for that.
    fn transcribed(&mut self, transcript: String) {
        let cleans = self.client_setting("speechCleanup") == true;
        let words = self.client_setting("speechCustomWords");
        let prompt = self.client_setting("speechPostProcessingPrompt");
        let Some(dictation) = &mut self.voice.dictation else {
            return;
        };
        if transcript.trim().is_empty() {
            let mut note = Note::new(
                &dictation.composer,
                "No speech heard",
                "No speech was detected.",
            );
            note.quiet = true;
            self.voice.note = Some(note);
            self.voice.dictation = None;
            return;
        }
        if cleans {
            let cleaning = Cleaning {
                transcript: transcript.clone(),
                draft: Draft::around(&dictation.place),
                words: read_words(&words),
                prompt,
            };
            if cleaning.fits() {
                dictation.phase = Phase::CleaningUp(transcript);
                let number = dictation.number;
                self.ask_voice_for(Call::CleanUp(cleaning), Some(number));
                return;
            }
        }
        self.insert_transcript(&transcript);
    }

    /// Puts the transcript as it was spoken, without waiting for its clean-up.
    fn skip_cleanup(&mut self) {
        let Some(dictation) = &self.voice.dictation else {
            return;
        };
        if let Phase::CleaningUp(transcript) = &dictation.phase {
            let (transcript, number) = (transcript.clone(), dictation.number);
            self.voice.drop_jobs_of(number);
            self.insert_transcript(&transcript);
        }
    }

    /// The dictation ends: its text goes in the draft it was spoken for.
    fn insert_transcript(&mut self, transcript: &str) {
        let Some(dictation) = self.voice.dictation.take() else {
            return;
        };
        let language = self.written_language();
        let place = &dictation.place;
        let composer = &dictation.composer;
        // The composer of a thread that is gone can still be there, where nobody sees it.
        let gone = self.rehoused(composer).is_some();
        if !gone {
            let open = self.in_its_composer(composer, dictation.queued.as_deref(), |app| {
                app.write_transcript(&dictation, transcript, &language);
            });
            if open.is_some() {
                return;
            }
        }
        if gone || self.composer_on_screen(composer) {
            // Its thread is gone, or another message is being edited in its place.
            let draft = ComposerDraft {
                text: transcript.trim().to_owned(),
                ..Default::default()
            };
            self.return_to_composer(composer, draft);
        } else {
            self.rewrite_draft(composer, dictation.project.clone(), |text| {
                commit(place, text, transcript, &language).map(|done| done.text)
            });
        }
        let mut threads = self.state.threads.iter();
        let thread = threads.find(|thread| thread.id == *composer);
        let mut toast = Toast::new(Kind::Success, "Transcript added to its draft");
        if let Some(thread) = thread {
            toast = toast.description(&thread.title);
            toast.action = Some(("Open thread".into(), Action::OpenThread(thread.id.clone())));
        }
        if dictation.send.is_some() {
            toast.title = NOT_SENT.into();
        }
        self.toasts.add(toast);
    }

    /// Writes the transcript in the composer of `dictation`, where it was spoken.
    fn write_transcript(&mut self, dictation: &Dictation, transcript: &str, language: &str) {
        let caret = self.caret_place().selection.end;
        let done = commit(&dictation.place, &self.composer, transcript, language);
        let Some(done) = done else {
            return;
        };
        // The cursor goes after the words, or stays with what is written elsewhere.
        let replaced = self.composer.len() + done.inserted.len() - done.text.len();
        let end = done.inserted.start + replaced;
        let caret = if caret < done.inserted.start {
            caret
        } else {
            done.inserted.end + caret.saturating_sub(end)
        };
        self.composer = done.text;
        self.set_composer_caret(caret);
        let Some(send) = dictation.send else {
            self.say_where_it_went();
            return;
        };
        self.voice.sending = Some(Pending {
            composer: dictation.composer.clone(),
            queued: dictation.queued.clone(),
            send,
        });
        // The next frame says it when its composer did not send it in this one.
        if let Some(ctx) = &self.egui_ctx {
            ctx.request_repaint();
        }
    }

    /// The send that waited for the text just written. It is for the message it was pressed for: a
    /// question, an approval or another queued message would take it for theirs. The other composer on
    /// screen leaves it to its own.
    pub(super) fn dictated_send(&mut self, draft: bool, mode: &Mode) -> Option<Send> {
        let composer = &self.voice.sending.as_ref()?.composer;
        let own = *composer == self.composer_key(draft);
        if !own && self.composer_on_screen(composer) {
            return None;
        }
        let pending = self.voice.sending.take()?;
        let same = own && pending.queued == self.queued_message_open();
        if same && matches!(mode, Mode::Normal | Mode::Plan(_)) {
            return Some(pending.send);
        }
        self.dictation_out_of_reach(&pending.composer);
        None
    }

    /// `composer`, which would have sent it, left the screen, or holds something else.
    fn dictation_out_of_reach(&mut self, composer: &str) {
        let mode = self.in_composer(composer, |app| app.composer_mode(false));
        self.dictation_not_sent(match mode {
            Some(Mode::Question(_)) => {
                "The composer shows it once the agent's request is answered."
            }
            Some(Mode::Approval(..)) => "Sent now, it would decline the agent's request.",
            _ => "Its composer had left the screen. Send it when you are ready.",
        });
    }

    pub(super) fn dictation_not_sent(&mut self, why: impl Into<String>) {
        self.toasts
            .add(Toast::new(Kind::Info, NOT_SENT).description(why));
    }

    /// The language the transcript is written in, or [`AUTOMATIC`].
    pub(super) fn written_language(&self) -> String {
        let wish = self.voice_language();
        match (&self.voice_destination(), &self.voice.status) {
            (Destination::Cloud { .. }, _) => effective(&CLOUD_LANGUAGES, true, &wish).to_owned(),
            (_, Some(Status::Supported(engine))) => {
                effective(&engine.languages, engine.detects, &wish).to_owned()
            }
            _ => wish,
        }
    }

    /// Drops the dictation with its sound: nothing more is heard, sent or written.
    fn cancel_dictation(&mut self) {
        if let Some(dictation) = self.voice.dictation.take() {
            self.voice.drop_jobs_of(dictation.number);
        }
    }

    /// Ends the dictation, and says why over the composer it was for.
    fn dictation_failed(&mut self, title: &'static str, why: impl Into<String>, settings: bool) {
        let Some(dictation) = self.voice.dictation.take() else {
            return;
        };
        self.voice.drop_jobs_of(dictation.number);
        let mut note = Note::new(&dictation.composer, title, why);
        note.settings = settings;
        if let Phase::Transcribing(sound) | Phase::Preparing(Some(sound)) = dictation.phase {
            note.kept = Some(Kept {
                sound,
                place: dictation.place,
                queued: dictation.queued,
                project: dictation.project,
            });
        }
        if !self.composer_in_sight(&note.composer) {
            self.toasts
                .add(Toast::new(Kind::Error, note.title).description(&note.detail));
        }
        self.voice.note = Some(note);
    }

    /// Sends what was recorded once more, or records again when nothing was kept.
    fn retry_dictation(&mut self) {
        let Some(note) = self.voice.note.take() else {
            return;
        };
        let Some(kept) = note.kept else {
            self.start_dictation();
            return;
        };
        self.voice.number += 1;
        self.prepare(Dictation {
            composer: note.composer,
            queued: kept.queued,
            project: kept.project,
            phase: Phase::Preparing(Some(kept.sound)),
            place: kept.place,
            send: None,
            number: self.voice.number,
        });
    }

    /// Whether the composer being drawn is the one it was started from, with the same message in it.
    fn is_open_for(&self, dictation: &Dictation) -> bool {
        dictation.composer == self.composer_key(false)
            && dictation.queued == self.queued_message_open()
    }

    /// Runs `act` in `composer`, whichever view has it. None when it is not open, or no longer with
    /// the message, a `queued` one or its own, that was there when the dictation started.
    fn in_its_composer<R>(
        &mut self,
        composer: &str,
        queued: Option<&str>,
        act: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        let done = self.in_composer(composer, |app| {
            let same = app.queued_message_open().as_deref() == queued;
            same.then(|| act(app))
        });
        done.flatten()
    }

    /// The queued message being edited in the composer.
    fn queued_message_open(&self) -> Option<String> {
        self.queue.editing.as_ref().map(|edit| edit.run_id.clone())
    }

    /// The open composer's text, and what is selected in it: its end while the cursor was never
    /// there, or while the field holds an answer.
    fn caret_place(&self) -> Place {
        let collapsed = cite::collapse(&self.composer);
        let ctx = self.egui_ctx.as_ref().filter(|_| !self.cite.holds_answer);
        let state = ctx
            .zip(self.cite.editor_id)
            .and_then(|(ctx, editor)| egui::TextEdit::load_state(ctx, editor));
        let range = state.and_then(|state| state.cursor.char_range());
        // A citation is one letter on screen, and a whole link in the text.
        let place = |letters: usize| {
            let shown: String = collapsed.display.chars().take(letters).collect();
            cite::expand(&shown, &collapsed.tokens).len()
        };
        let selection = range.map_or(self.composer.len()..self.composer.len(), |range| {
            let [start, end] = range.sorted_cursors();
            place(start.index.0)..place(end.index.0)
        });
        Place {
            selection,
            text: self.composer.clone(),
        }
    }

    fn set_composer_caret(&self, at: usize) {
        let (Some(ctx), Some(editor)) = (&self.egui_ctx, self.cite.editor_id) else {
            return;
        };
        if self.cite.holds_answer {
            // The cursor there is in the answer to the agent, not in the prompt.
            return;
        }
        let before = self.composer.get(..at).unwrap_or(&self.composer);
        let letters = cite::collapse(before).display.chars().count();
        let mut state = egui::TextEdit::load_state(ctx, editor).unwrap_or_default();
        let caret = egui::text::CCursorRange::one(egui::text::CCursor::new(letters));
        state.cursor.set_char_range(Some(caret));
        state.store(ctx, editor);
    }

    pub(super) fn ask_voice(&mut self, call: Call) {
        self.ask_voice_for(call, None);
    }

    /// Makes `call` away from the interface's thread; its answer is taken in a later frame. A
    /// question already on its way is not asked twice.
    fn ask_voice_for(&mut self, call: Call, dictation: Option<u64>) {
        if self.voice.asking(|asked| *asked == call) {
            return;
        }
        if call == Call::Models {
            self.voice.asked_models = Some(Instant::now());
        }
        let (sender, answer) = sync_channel(1);
        let (server, token) = (self.connect.server.clone(), self.connect.token.clone());
        let repaint = self.egui_ctx.as_ref().map(crate::repaint);
        let cancel = Cancel::default();
        let (asked, given_up) = (call.clone(), cancel.clone());
        let started = std::thread::Builder::new()
            .name("t3-voice".into())
            .spawn(move || {
                // Whoever asked may have gone since.
                let _ = sender.send(send(&server, &token, &asked, &given_up));
                if let Some(repaint) = repaint {
                    repaint.now();
                }
            });
        // A thread that did not start dropped the sender, which is read as an interruption.
        drop(started);
        self.voice.jobs.push(Job {
            call,
            dictation,
            answer,
            cancel,
        });
    }

    fn take_voice_answers(&mut self) {
        let mut answered = Vec::new();
        self.voice.jobs.retain(|job| {
            let answer = match job.answer.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => Err(Failure {
                    reason: Reason::Failed,
                    message: "The request was interrupted.".into(),
                }),
            };
            answered.push((job.call.clone(), answer));
            false
        });
        for (call, answer) in answered {
            match answer {
                Ok(answer) => self.voice_answered(call, answer),
                Err(failure) => self.voice_refused(&call, failure),
            }
        }
    }

    fn voice_answered(&mut self, call: Call, answer: Answer) {
        match (call, answer) {
            (_, Answer::Status(status)) => {
                self.voice.status = Some(status);
                self.prepare_dictation();
            }
            (Call::Models, Answer::Models(models)) => {
                self.voice.models = Some(models);
                self.settle_downloads();
                self.prepare_dictation();
            }
            (_, Answer::Keys(keys)) => {
                self.voice.keys = Some(keys);
                self.prepare_dictation();
            }
            (_, Answer::CloudModels(models)) => self.voice.cloud_models = Some(models),
            (call, Answer::Models(models)) => {
                self.voice.models = Some(models);
                self.models_changed(&call);
            }
            (Call::SaveKey { provider, key }, Answer::Done) => {
                let keys = self.voice.keys.get_or_insert_default();
                keys.set(provider.id, key.is_some());
                self.cloud_key_saved(provider, key.is_some());
            }
            (Call::CleanUp(_), Answer::Text(text)) => self.insert_transcript(&text),
            (_, Answer::Text(text)) => self.transcribed(text),
            (_, Answer::Done) => {}
        }
    }

    /// A model was downloaded, selected or removed, and the list says how it stands now.
    fn models_changed(&mut self, call: &Call) {
        self.voice.status = None;
        let Call::Download(id) = call else {
            if matches!(call, Call::Select(_)) {
                self.setup_selected();
            }
            return;
        };
        let mut models = self.voice.models.iter().flatten();
        let model = models.find(|model| model.id == *id);
        match model.map(|model| (&model.state, model.active)) {
            Some((ModelState::Installed, true)) => self.setup_selected(),
            // The one just chosen is the one to transcribe with.
            Some((ModelState::Installed, false)) => self.ask_voice(Call::Select(id.clone())),
            // Given up, here or by another client.
            Some((ModelState::Downloadable, _)) if self.voice.page.gave_up(id) => {}
            _ => {
                self.voice.trouble =
                    Some("The model is not ready. Try downloading it again.".into());
            }
        }
    }

    /// What became of the downloads whose request failed: the server goes on with one after this
    /// client stopped waiting for it, or lost the connection.
    fn settle_downloads(&mut self) {
        for (id, message) in std::mem::take(&mut self.voice.unheard) {
            let mut models = self.voice.models.iter().flatten();
            let model = models.find(|model| model.id == id);
            if model.is_some_and(Model::arriving) {
                self.voice.unheard.push((id, message));
            } else if model.is_some_and(Model::installed) {
                self.models_changed(&Call::Download(id));
            } else if !self.voice.page.gave_up(&id) {
                let words = "Could not download the model. Check this environment's connection \
                             and try again.";
                self.voice.trouble = Some(format!("{words} {message}"));
            }
        }
    }

    fn voice_refused(&mut self, call: &Call, failure: Failure) {
        let Failure { reason, message } = failure;
        match call {
            Call::Transcribe { .. } => {
                let title = match reason {
                    Reason::Busy => "Still transcribing",
                    Reason::Unavailable | Reason::Missing => "Voice input unavailable",
                    Reason::Failed | Reason::Settings => "Transcription failed",
                };
                let settings = matches!(reason, Reason::Settings | Reason::Unavailable);
                self.dictation_failed(title, message, settings);
            }
            Call::CleanUp(cleaning) => {
                self.insert_transcript(&cleaning.transcript);
                let detail = format!("{message} The original transcript was added.");
                self.toasts.add(
                    Toast::new(Kind::Warning, "Transcript cleanup failed").description(detail),
                );
            }
            Call::Status | Call::Models | Call::Keys => {
                self.voice.trouble = Some(message.clone());
                let preparing = self.voice.dictation.as_ref();
                if preparing.is_some_and(|it| matches!(it.phase, Phase::Preparing(_))) {
                    self.dictation_failed("Voice input unavailable", message, false);
                }
            }
            Call::CloudModels => self.voice.trouble = Some(message),
            Call::Download(id) => {
                self.voice.unheard.push((id.clone(), message));
                self.ask_voice(Call::Models);
            }
            Call::Select(_) => {
                let words = "This environment could not select the model.";
                self.voice.trouble = Some(format!("{words} {message}"));
            }
            Call::CancelDownload(_) | Call::Remove(_) => self.voice.trouble = Some(message),
            Call::SaveKey { .. } => self.cloud_key_refused(message),
        }
    }

    /// Downloads a model on the server. It goes on if the page closes.
    pub(super) fn download_model(&mut self, id: String) {
        self.voice.trouble = None;
        self.voice.page.keep(&id);
        self.ask_voice(Call::Download(id));
    }

    pub(super) fn cancel_download(&mut self, id: String) {
        self.voice.page.give_up(&id);
        self.ask_voice(Call::CancelDownload(id));
    }

    /// Looks at a download's progress, only while something on screen shows it.
    fn watch_downloads(&mut self, ctx: &egui::Context) {
        if !(self.voice_page_open() || self.voice.setup.is_some()) || !self.connected() {
            return;
        }
        let arriving = self.voice.models.iter().flatten().any(Model::arriving);
        if !arriving && !self.voice.asking(|call| matches!(call, Call::Download(_))) {
            return;
        }
        let since = self.voice.asked_models.map(|asked| asked.elapsed());
        match since.and_then(|since| DOWNLOAD_POLL.checked_sub(since)) {
            Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
            _ => self.ask_voice(Call::Models),
        }
    }
}
