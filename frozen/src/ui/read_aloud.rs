//! Answers read aloud, T3's way (`speech/readAloud.ts`, `ReadAloudButton.tsx`): a button under each
//! finished one, a small player over the composer, and the word being said shown in the text, which
//! the thread follows.
//!
//! One reading at a time, for this client and the server it is connected to. It lives on threads of
//! its own (`reading`), its sound is played by programs of the system (`player`), and it asks for a
//! frame when there is something new to show. It ends when its thread leaves the screen, when the
//! settings change, and before the microphone opens. The settings page plays a sample the same way,
//! and shows what each service offers (`offer`).

mod bar;
mod follow;
mod offer;
mod player;
mod reading;
#[cfg(test)]
pub(super) mod testing;
#[cfg(test)]
mod tests;

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui::{self, Id, Rect, Ui};
use pluto_core::http::Cancel;
use pluto_core::read_aloud::{
    Block, Call, Part, Piece, SETTING, Service, Settings, Speech, offered,
};
use pluto_core::voice::AUTOMATIC;
use serde_json::{Value, json};

use crate::app::App;
use crate::timeline::{self, Message};
use crate::ui::markdown::Markdown;
use crate::ui::markdown::read_aloud::Said;
use crate::ui::settings::Store;
use crate::ui::settings_parts::show_focus;
use crate::ui::toasts::{Kind, Toast};
use crate::ui::voice::OPERATE;
use crate::ui::widgets;
use follow::Follow;
use offer::Offer;
use player::Players;
use reading::{Plan, Reading, Server, Stage};

pub(super) use bar::speed_label;
pub(super) use reading::install;

/// The server keeps its model for five minutes: it is asked to load it again before that
/// (`WARM_INTERVAL_MS`).
const WARM: Duration = Duration::from_secs(4 * 60);
const UNREAD: &str = "Could not read aloud";
/// The microphone would hear the answer: none is read before the dictation is over.
const DICTATED: &str = "A dictation is open. Finish or discard it first.";
const SAMPLE: &str = "This is Pluto. Your agent’s response is ready to read aloud.";

/// What is read, and what is known of what reads it.
#[derive(Default)]
pub(crate) struct ReadAloud {
    current: Option<Current>,
    /// The answer that could not be read, and why, for its button to say.
    unread: Option<(String, String)>,
    /// The program that lacks to hear anything, once it was looked for.
    lacks: Option<Arc<OnceLock<Option<&'static str>>>>,
    /// The model the server was asked to load, and when.
    warmed: Option<(String, Instant)>,
    /// What was drawn since the last frame began, among what can be read.
    on_screen: Vec<Shown>,
    /// Why the sample could not be read.
    pub(super) unread_sample: Option<String>,
    pub(super) offer: Offer,
    /// The programs that play, when a test gives them.
    players: Option<Players>,
}

#[derive(Clone, PartialEq)]
enum Shown {
    Thread(String),
    /// The settings page, with the button that plays its sample.
    Page,
}

/// What is being read: an answer, or the sample.
struct Current {
    place: Shown,
    /// Of the answer. Empty for the sample.
    message: String,
    /// As they were when it started: other ones end it.
    settings: Settings,
    reading: Reading,
    follow: Follow,
}

/// What a press on an answer's button does (`readAloudButtonAction`).
#[derive(Clone, Copy, PartialEq)]
enum Press {
    Read,
    Stop,
    Resume,
}

impl ReadAloud {
    /// Another server: the answer was one of its own.
    pub(crate) fn forget_server(&mut self) {
        *self = Self {
            players: self.players.take(),
            lacks: self.lacks.take(),
            ..Self::default()
        };
    }

    /// Nothing more is heard.
    pub(crate) fn stop(&mut self) {
        self.current = None;
    }

    #[cfg(test)]
    pub(super) fn play_with(&mut self, machine: &testing::Machine) {
        self.players = Some(machine.players());
        self.lacks = None;
    }

    fn players(&self) -> Players {
        self.players.clone().unwrap_or_else(player::system)
    }

    /// What is read of the answer `message` of `thread`.
    fn of(&self, thread: Option<&str>, message: &str) -> Option<&Current> {
        let current = self.current.as_ref();
        current.filter(|it| it.message == message && it.is_in(thread))
    }

    /// Whether the sample is being read, or made.
    pub(super) fn plays_sample(&self) -> bool {
        let current = self.current.as_ref();
        current.is_some_and(|it| it.place == Shown::Page)
    }

    /// Looks, once and off the interface's thread, for the programs that play.
    pub(super) fn look_for_players(&mut self, ctx: &egui::Context) {
        if self.lacks.is_some() {
            return;
        }
        let lacks = Arc::new(OnceLock::new());
        self.lacks = Some(lacks.clone());
        let (players, repaint) = (self.players(), crate::repaint(ctx));
        std::thread::spawn(move || {
            if lacks.set(players.missing()).is_ok() {
                repaint.now();
            }
        });
    }

    pub(super) fn lacks(&self) -> Option<&'static str> {
        *self.lacks.as_ref()?.get()?
    }

    /// Whether what is missing is known.
    #[cfg(test)]
    pub(super) fn looked(&self) -> bool {
        self.lacks
            .as_ref()
            .is_some_and(|lacks| lacks.get().is_some())
    }
}

impl Current {
    fn is_in(&self, thread: Option<&str>) -> bool {
        matches!(&self.place, Shown::Thread(own) if Some(own.as_str()) == thread)
    }
}

impl App {
    pub(super) fn read_aloud_settings(&self) -> Settings {
        Settings::read(&self.client_setting(SETTING))
    }

    /// Whether answers have their button: the server reads aloud, and the person chose with what.
    fn reads_aloud(&self) -> bool {
        offered(&self.state.config) && self.read_aloud_settings().service != Service::Off
    }

    /// Why no answer can be read here, whatever it says.
    pub(super) fn read_aloud_blocked(&self, settings: &Settings) -> Option<String> {
        let who = match settings.server() {
            Some(_) => "Another server reads your answers",
            None => "No server was chosen to read your answers",
        };
        Some(match &settings.service {
            Service::Off => "Choose a speech provider in Settings → Voice.".into(),
            Service::System => {
                "Pluto does not read with the system's voices. Choose another speech provider in \
                 Settings → Voice."
                    .into()
            }
            Service::Unknown(id) => format!(
                "This version of Pluto does not know how to read with “{id}”. Choose another \
                 speech provider in Settings → Voice."
            ),
            _ if !settings.reads_on(self.voice_environment()) => format!(
                "{who}: nothing was sent to {}. Choose a speech provider in Settings → Voice to \
                 hear them here.",
                self.environment_label()
            ),
            _ if !self.connected() => "Environment disconnected.".into(),
            _ if !self.access.may(OPERATE) => {
                "This connection does not have the orchestration:operate scope.".into()
            }
            _ => return None,
        })
    }

    /// Why nothing can be read at this moment.
    fn read_aloud_refused(&self, settings: &Settings) -> Option<String> {
        let dictated = self.voice.dictating().then(|| DICTATED.to_owned());
        self.read_aloud_blocked(settings).or(dictated)
    }

    /// Every frame: ends what nobody hears any more, and says why something was not read.
    pub(crate) fn watch_read_aloud(&mut self, ctx: &egui::Context) {
        self.watch_offer(ctx);
        if !self.voice_page_open() {
            self.read_aloud.unread_sample = None;
        }
        let on_screen = std::mem::take(&mut self.read_aloud.on_screen);
        let Some(current) = &self.read_aloud.current else {
            return;
        };
        if let Some(ended) = current.reading.ended() {
            let (place, message) = (current.place.clone(), current.message.clone());
            self.read_aloud.stop();
            match (ended, place) {
                (Ok(()), _) => {}
                (Err(failure), Shown::Thread(_)) => self.answer_unread(message, failure.message),
                (Err(failure), Shown::Page) => {
                    self.read_aloud.unread_sample = Some(failure.message);
                }
            }
            return;
        }
        let mut chosen = self.read_aloud_settings();
        // The player takes another speed as it goes.
        chosen.speed = current.settings.speed;
        if chosen != current.settings || !on_screen.contains(&current.place) {
            self.read_aloud.stop();
        }
    }

    fn answer_unread(&mut self, message: String, why: String) {
        self.tell_unread(why.clone());
        self.read_aloud.unread = Some((message, why));
    }

    fn tell_unread(&mut self, why: String) {
        let toast = Toast::new(Kind::Error, UNREAD).description(why);
        self.toasts.add(toast);
    }

    /// The thread being drawn is on screen, with these messages.
    pub(super) fn thread_can_be_read(&mut self, thread: &str, detail: &crate::model::Detail) {
        let place = Shown::Thread(thread.to_owned());
        // Taken back with its turn, an answer is nobody's any more.
        let gone = |it: &Current| {
            it.place == place && timeline::message_role(detail, &it.message).is_none()
        };
        if self.read_aloud.current.as_ref().is_some_and(gone) {
            self.read_aloud.stop();
        }
        self.read_aloud.on_screen.push(place);
    }

    /// The id of an answer's text in the view being drawn, which its speech knows it by.
    pub(super) fn answer_text_id(&self, message: &str) -> Id {
        Id::new(("answer-text", self.in_panel(), message))
    }

    /// The button beside Copy, drawn only while `shown` or while it has the keyboard. False when the
    /// answer has none.
    pub(super) fn read_aloud_button(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        message: &Message,
        shown: bool,
    ) -> bool {
        if message.streaming || message.text.trim().is_empty() || !self.reads_aloud() {
            return false;
        }
        self.warm_read_aloud();
        self.read_aloud.look_for_players(ui.ctx());
        let current = self.read_aloud.of(self.selected.as_deref(), &message.id);
        let (press, name) = match current.map(|it| it.reading.stage()) {
            None => (Press::Read, "Read aloud"),
            Some(Stage::Making) => (Press::Stop, "Cancel speech generation"),
            Some(Stage::Reading) => (Press::Stop, "Stop reading"),
            Some(Stage::Paused) => (Press::Resume, "Resume reading"),
        };
        let refused = self.read_aloud_refused(&self.read_aloud_settings());
        let refused = refused.or_else(|| self.read_aloud.lacks().map(install));
        let unread = self.read_aloud.unread.as_ref();
        let unread = unread.filter(|(of, _)| *of == message.id);
        let why = refused.or_else(|| Some(unread?.1.clone()));
        let id = ("read-aloud", &message.id);
        let response = widgets::icon_button_while(shown, ui, rect, id, "volume-2", 12.0, name);
        show_focus(ui, &response, rect, crate::theme::CONTROL_RADIUS);
        let response = match why.filter(|_| press == Press::Read) {
            Some(why) => response.on_hover_text(why),
            None => response,
        };
        if response.clicked() {
            match (press, &self.read_aloud.current) {
                (Press::Resume, Some(current)) => current.reading.resume(),
                (Press::Read, _) => self.read_answer(ui.ctx(), &message.id, &message.text, None),
                _ => self.read_aloud.stop(),
            }
        }
        true
    }

    /// Reads an answer of the thread being drawn, whole or from a place in it, instead of what was
    /// being read.
    fn read_answer(
        &mut self,
        ctx: &egui::Context,
        message: &str,
        text: &str,
        from: Option<(u64, usize, usize)>,
    ) {
        self.read_aloud.stop();
        self.read_aloud.unread = None;
        // Looked for again: it may have been installed since.
        self.read_aloud.lacks = None;
        let Some(thread) = self.selected.clone() else {
            return;
        };
        let settings = self.read_aloud_settings();
        if let Some(why) = self.read_aloud_refused(&settings) {
            // The button says it for as long as it holds.
            return self.tell_unread(why);
        }
        let blocks = self.said_blocks(ctx, message, text, settings.skip_code);
        match self.start_reading(ctx, blocks, &settings, from) {
            Ok(reading) => {
                self.read_aloud.current = Some(Current {
                    place: Shown::Thread(thread),
                    message: message.to_owned(),
                    settings,
                    reading,
                    follow: Follow::default(),
                });
            }
            Err(why) => self.answer_unread(message.to_owned(), why),
        }
    }

    /// Says the sample with the settings as they are, for the page that shows them.
    pub(super) fn read_sample(&mut self, ctx: &egui::Context) {
        self.read_aloud.stop();
        self.read_aloud.unread_sample = None;
        let settings = self.read_aloud_settings();
        let parts = vec![Part::Text(SAMPLE.into())];
        let blocks = vec![Block {
            pieces: vec![Piece { id: 0, parts }],
            silent: false,
        }];
        let started = match self.read_aloud_refused(&settings) {
            Some(why) => Err(why),
            None => self.start_reading(ctx, blocks, &settings, None),
        };
        match started {
            Ok(reading) => {
                self.read_aloud.current = Some(Current {
                    place: Shown::Page,
                    message: String::new(),
                    settings,
                    reading,
                    follow: Follow::default(),
                });
            }
            Err(why) => self.read_aloud.unread_sample = Some(why),
        }
    }

    /// The page's button for the sample is on screen: gone, the sample ends.
    pub(super) fn sample_can_be_read(&mut self) {
        self.read_aloud.on_screen.push(Shown::Page);
    }

    fn said_blocks(
        &mut self,
        ctx: &egui::Context,
        message: &str,
        text: &str,
        skip_code: bool,
    ) -> Vec<Block> {
        let id = self.answer_text_id(message);
        let math = self.renders_math();
        let mut markdown = Markdown::new(&mut self.highlighter, id);
        markdown.math = math;
        markdown.said(ctx, text, skip_code)
    }

    fn start_reading(
        &self,
        ctx: &egui::Context,
        blocks: Vec<Block>,
        settings: &Settings,
        from: Option<(u64, usize, usize)>,
    ) -> Result<Reading, String> {
        let language = match settings.language.as_str() {
            AUTOMATIC => self.system_languages().into_iter().next(),
            language => Some(language.to_owned()),
        };
        let plan = Plan {
            server: self.read_aloud_server(),
            settings: settings.clone(),
            blocks,
            from,
            language: language.unwrap_or_else(|| "en".into()),
        };
        let started = Reading::start(plan, self.read_aloud.players(), crate::repaint(ctx));
        started.map_err(|error| format!("{UNREAD}: {error}"))
    }

    fn read_aloud_server(&self) -> Server {
        Server {
            address: self.connect.server.clone(),
            token: self.connect.token.clone(),
        }
    }

    /// Whether an answer of the thread being drawn has "Read from here" for its selection.
    pub(super) fn reads_from_here(&self, message: &str) -> bool {
        self.reads_aloud() && self.finished_answer(message).is_some()
    }

    fn finished_answer(&self, message: &str) -> Option<String> {
        let answer = self.timeline_view.answer(message)?;
        let finished = !answer.streaming && !answer.text.trim().is_empty();
        finished.then(|| answer.text.clone())
    }

    /// Reads the answer `message` from a place of its text: a piece, a part of it, a character. It is
    /// asked for in words, so that it also ends a pause.
    pub(super) fn read_from(
        &mut self,
        ctx: &egui::Context,
        message: &str,
        from: (u64, usize, usize),
    ) {
        if let Some(current) = self.read_aloud.of(self.selected.as_deref(), message)
            && let Some(speech) = current.reading.speech()
        {
            let (piece, part, at) = from;
            if let Some(at) = speech.said_from(piece, part, at) {
                current.reading.jump(at);
                current.reading.resume();
                return;
            }
        }
        if let Some(text) = self.finished_answer(message) {
            self.read_answer(ctx, message, &text, Some(from));
        }
    }

    /// What is said of the answer `message` now, for its text to show.
    pub(super) fn said_of(&self, message: &str) -> Option<Said> {
        let current = self.read_aloud.of(self.selected.as_deref(), message)?;
        let (speech, word): (Arc<Speech>, _) = match current.reading.word() {
            Some((speech, word)) => (speech, Some(word)),
            None => (current.reading.speech()?, None),
        };
        Some(Said::new(speech, word))
    }

    /// The answer being read was drawn with this: where its word is, and the one pressed.
    pub(super) fn answer_drawn(&mut self, ui: &Ui, said: &Said) {
        let Some(current) = &mut self.read_aloud.current else {
            return;
        };
        let moved = ui.input(|i| i.pointer.is_moving());
        let pointed = said.pointed && moved;
        current
            .follow
            .drawn(said.place, pointed, ui.input(|i| i.time));
        if let Some(at) = said.pressed {
            // Paused, it stays so: Play goes on from there.
            current.reading.jump(at);
        }
    }

    /// Whether the row of `message` is wanted though it is out of view: the thread goes back to it.
    pub(super) fn wants_answer(&self, message: &str) -> bool {
        let current = self.read_aloud.of(self.selected.as_deref(), message);
        current.is_some_and(|it| it.follow.returning())
    }

    /// Where the thread being drawn scrolls to, from `offset`, for the word being said to stay in
    /// `view`. `scrolled` when the reader did it.
    pub(super) fn follow_reading(
        &mut self,
        ui: &Ui,
        view: Rect,
        (offset, max): (f32, f32),
        scrolled: bool,
    ) -> Option<f32> {
        let thread = self.selected.as_deref();
        let current = self.read_aloud.current.as_mut();
        let current = current.filter(|it| it.is_in(thread))?;
        let word = current.reading.word().map(|(_, word)| word);
        let (now, passed) = ui.input(|i| (i.time, i.stable_dt));
        let still = crate::ui::motion::time(ui.ctx(), 1.0) == 0.0;
        let passed = if still { f32::INFINITY } else { passed };
        let step = current.follow.step(word, view, now, scrolled, passed)?;
        let to = (offset + step).clamp(0.0, max);
        if (to - offset).abs() < 0.5 {
            // The thread goes no further.
            current.follow.arrived();
            return None;
        }
        ui.ctx().request_repaint();
        Some(to)
    }

    /// The thread being drawn goes where the reader asked, by a search, the minimap or a button: it
    /// counts as their scrolling.
    pub(super) fn leave_reading(&mut self, ui: &Ui) {
        let thread = self.selected.as_deref();
        let current = self.read_aloud.current.as_mut();
        if let Some(current) = current.filter(|it| it.is_in(thread)) {
            current.follow.left(ui.input(|i| i.time));
        }
    }

    /// Has the server load its own model while answers are on screen, which hides its start from the
    /// first press (`warmReadAloud`).
    fn warm_read_aloud(&mut self) {
        let settings = self.read_aloud_settings();
        if settings.service != Service::Local || self.read_aloud_blocked(&settings).is_some() {
            return;
        }
        let warmed = self.read_aloud.warmed.as_ref();
        if warmed.is_some_and(|(model, at)| *model == settings.model && at.elapsed() < WARM) {
            return;
        }
        self.read_aloud.warmed = Some((settings.model.clone(), Instant::now()));
        let server = self.read_aloud_server();
        // Whether it did is for nobody: the first press asks for it again, and says why it cannot.
        std::thread::spawn(move || server.ask(&Call::Prepare(settings.model), &Cancel::default()));
    }

    pub(super) fn change_read_aloud(&mut self, changes: &Value) {
        let setting = Settings::changed(&self.client_setting(SETTING), changes);
        self.update_setting(Store::Client, SETTING, setting);
    }

    pub(super) fn set_read_aloud_speed(&mut self, speed: f64) {
        self.change_read_aloud(&json!({"speed": speed}));
        if let Some(current) = &self.read_aloud.current {
            current.reading.set_speed(speed);
        }
    }
}
