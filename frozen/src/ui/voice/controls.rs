//! What the composer shows of a dictation (`ComposerSpeechButton.tsx`, `VoiceInputErrorPill.tsx`):
//! the microphone's button, the pill over the composer with the levels, what went wrong, and the
//! keys: the shortcut, pressed or held (`useDictationShortcut.ts`), and Escape.

use std::time::{Duration, Instant};

use eframe::egui::{
    Color32, Context, CornerRadius, Id, Key, Modifiers, Pos2, Rect, Response, Sense, Ui, Vec2,
};

use super::recorder::{Progress, TICK};
use super::{App, Dictation, Note, Phase, Send, VOICE_PAGE};
use crate::theme::{self, Weight, font};
use crate::ui::content_search::paint_spinner;
use crate::ui::settings_parts::{BUTTON, Button, Look, icon_button, show_focus, told, wrapped};
use crate::ui::widgets;

pub(crate) const COMMAND: &str = "composer.dictation";
/// Past it, a press is held: its release ends the recording (`HOLD_THRESHOLD_MS`).
pub(super) const HELD: Duration = Duration::from_millis(300);
const PILL: f32 = 32.0;
const PAD: f32 = 10.0;
/// A level is a bar of 2, and as much between two.
const BAR: f32 = 2.0;
/// The fewest levels shown, in a narrow window.
const LEAST: usize = 8;
const NOTE_WIDTH: f32 = 380.0;

/// The shortcut that started a recording, while its keys are down.
pub(super) struct Hold {
    key: Key,
    modifiers: Modifiers,
    pub(super) since: Instant,
}

/// What of the dictation has a place in one of the two views.
#[derive(Clone, Copy, Default)]
pub(super) struct Drawn {
    /// A composer, over which its state is told.
    composer: bool,
    /// One that takes a prompt, with the microphone's button.
    button: bool,
}

/// The same for both.
#[derive(Clone, Copy, Default)]
pub(super) struct Views {
    main: Drawn,
    panel: Drawn,
}

impl Views {
    fn of(&mut self, panel: bool) -> &mut Drawn {
        if panel {
            &mut self.panel
        } else {
            &mut self.main
        }
    }
}

impl App {
    /// What the main view, or the `panel`, had in sight of it: a main view under the panel has
    /// nothing.
    fn in_sight_of(&self, panel: bool) -> Drawn {
        let views = self.voice.shown;
        if panel {
            views.panel
        } else if self.main_composer_covered() {
            Drawn::default()
        } else {
            views.main
        }
    }

    /// Whether the composer `key` is in sight, with what it shows of the dictation.
    pub(super) fn composer_in_sight(&self, key: &str) -> bool {
        let side = self.composer_side(key);
        side.is_some_and(|panel| self.in_sight_of(panel).composer)
    }

    /// Whether a composer is in sight to show the dictation in, its own or another.
    pub(super) fn dictation_in_sight(&self) -> bool {
        [false, true].map(|panel| self.in_sight_of(panel).composer) != [false, false]
    }

    /// Whether the composer being drawn is the one that shows the dictation: its own while it is in
    /// sight, else the active thread's, else the one there is.
    fn shows_dictation(&self, dictation: &Dictation) -> bool {
        if self.composer_in_sight(&dictation.composer) {
            return dictation.composer == self.composer_key(false);
        }
        let other = self.in_sight_of(!self.in_panel()).composer;
        self.pane_has_keys() || !other
    }

    /// Whether the dictation on its way is shown in the other composer.
    fn dictating_beside(&self) -> bool {
        let dictation = self.voice.dictation.as_ref();
        dictation.is_some_and(|dictation| !self.shows_dictation(dictation))
    }

    /// The shortcut's press, for the active thread. False when there is nothing to dictate into, so
    /// that the keys go on.
    pub(crate) fn dictation_shortcut(&mut self, key: Key, modifiers: Modifiers) -> bool {
        let ends = self.voice.dictation.is_some();
        let sight = self.in_sight_of(self.in_panel());
        let starts = sight.button && self.dictation_offered() && !self.dialog_shown();
        if self.palette.open || !(ends || starts) {
            return false;
        }
        if self.dictating_beside() {
            // It is the other thread's, as its own button says here.
            return true;
        }
        self.press_dictation();
        self.voice.hold = (!ends).then(|| Hold {
            key,
            modifiers,
            since: Instant::now(),
        });
        true
    }

    /// A dialog keeps the keyboard from the composer.
    fn dialog_shown(&self) -> bool {
        let ctx = self.egui_ctx.as_ref();
        ctx.is_some_and(|ctx| ctx.memory(|memory| memory.top_modal_layer().is_some()))
    }

    /// Ends the recording as the keys that started it come up, when they were held. A window that
    /// loses the keyboard never hears of the release: it counts as one.
    pub(super) fn watch_hold(&mut self, ctx: &Context) {
        let Some(hold) = &self.voice.hold else {
            return;
        };
        let held = ctx
            .input(|i| i.focused && i.key_down(hold.key) && i.modifiers.contains(hold.modifiers));
        if held && self.voice.dictation.is_some() {
            return;
        }
        let long = hold.since.elapsed() >= HELD;
        self.voice.hold = None;
        let mode = self.client_setting("voiceShortcutMode");
        if mode != "hold" && (mode == "toggle" || !long) {
            return;
        }
        match self.voice.dictation.as_ref().map(|it| &it.phase) {
            Some(Phase::Preparing(None)) => self.cancel_dictation(),
            Some(Phase::Recording(_)) => self.finish_dictation(),
            _ => {}
        }
    }

    /// A dictation for this composer is on its way: its message is not whole yet.
    pub(crate) fn dictating_here(&self, draft: bool) -> bool {
        let dictation = self.voice.dictation.as_ref();
        dictation.is_some_and(|it| it.composer == self.composer_key(draft) && self.is_open_for(it))
    }

    /// Send, while speaking: ends the recording, and the message goes once its text is in. False
    /// when nothing is spoken for this composer, whose message goes at once.
    pub(crate) fn send_once_dictated(&mut self, draft: bool, alternate: bool) -> bool {
        if !self.dictating_here(draft) {
            return false;
        }
        let send = Send {
            intent: self.send_intent,
            alternate,
        };
        match &mut self.voice.dictation {
            Some(dictation) if !matches!(dictation.phase, Phase::Preparing(None)) => {
                dictation.send = Some(send);
                self.finish_dictation();
                true
            }
            // Nothing was said yet: what is written goes.
            _ => {
                self.cancel_dictation();
                false
            }
        }
    }

    /// The microphone, at the left of what ends at `right`. Returns its own left edge.
    pub(crate) fn dictation_button(&mut self, ui: &mut Ui, right: f32, top: f32) -> f32 {
        if !self.dictation_offered() && self.voice.dictation.is_none() {
            return right;
        }
        let panel = self.in_panel();
        self.voice.drawn.of(panel).button = true;
        let rect = Rect::from_min_size(Pos2::new(right - 36.0, top), Vec2::splat(28.0));
        let shortcut = crate::ui::shortcuts::effective_shortcut_label(
            &self.state.config["keybindings"],
            COMMAND,
            &[("composerFocus", true), ("editableFocus", true)],
        );
        let shortcut = shortcut
            .map(|label| format!(" ({label})"))
            .unwrap_or_default();
        let dictation = self.voice.dictation.as_ref();
        let beside = dictation.filter(|it| !self.shows_dictation(it));
        let beside = beside.map(|it| {
            let place = self.spoken_for(it);
            format!("Voice input is running for {place}")
        });
        let phase = dictation.map(|it| &it.phase).filter(|_| beside.is_none());
        let (name, tip, busy) = match phase {
            _ if let Some(beside) = &beside => (beside.as_str(), beside.clone(), false),
            None if self.kept_here() => (
                "Retry transcription",
                format!("Retry transcription{shortcut}"),
                false,
            ),
            None => (
                "Start voice input",
                format!("Start voice input{shortcut}"),
                false,
            ),
            Some(Phase::Preparing(_)) => ("Starting…", "Starting…".into(), true),
            Some(Phase::Recording(_)) => (
                "Stop voice input",
                format!("Stop voice input{shortcut}\nEsc discards the recording"),
                false,
            ),
            Some(Phase::Transcribing(_)) => ("Transcribing…", "Transcribing…".into(), true),
            Some(Phase::CleaningUp(_)) => ("Cleaning up…", "Cleaning up…".into(), true),
        };
        let recording = matches!(phase, Some(Phase::Recording(_)));
        let id = Id::new(("dictation-button", panel));
        let response = if busy || beside.is_some() {
            let response = ui.interact(rect, id, Sense::hover());
            named(&response, name, false);
            if busy {
                paint_spinner(ui, rect.center(), 16.0);
            } else {
                let color = theme::alpha(theme::muted_foreground(), 0.5);
                theme::paint_icon(ui, "mic", rect, 16.0, color);
            }
            response.on_hover_text(tip)
        } else {
            let response = ui.interact(rect, id, Sense::click());
            named(&response, name, true);
            let fill = match (recording, response.hovered()) {
                (true, _) => theme::alpha(theme::error(), 0.16),
                (false, true) => theme::accent(),
                (false, false) => Color32::TRANSPARENT,
            };
            ui.painter()
                .rect_filled(rect, CornerRadius::same(theme::CONTROL_RADIUS), fill);
            let (icon, size, color) = if recording {
                ("stop-square", 11.0, theme::error())
            } else if response.hovered() {
                ("mic", 16.0, theme::foreground())
            } else {
                ("mic", 16.0, theme::muted_foreground())
            };
            theme::paint_icon(ui, icon, rect, size, color);
            show_focus(ui, &response, rect, theme::CONTROL_RADIUS);
            response.on_hover_text(tip)
        };
        if response.clicked() {
            self.press_dictation();
        }
        self.dictation_escape(ui);
        rect.left()
    }

    /// Escape drops the recording, or closes what went wrong, unless something over the thread, a
    /// menu or its search, is there to take it. It closes an open microphone from any thread whose
    /// composer shows it, and touches nothing else that belongs to another one.
    fn dictation_escape(&mut self, ui: &Ui) {
        let here = self.composer_key(false);
        let noted = self.voice.note.as_ref();
        let noted = noted.is_some_and(|note| note.composer == here);
        let dictated = self.voice.dictation.as_ref();
        let dictated = dictated.is_some_and(|it| {
            self.shows_dictation(it)
                && (it.composer == here || matches!(it.phase, Phase::Recording(_)))
        });
        if !(noted || dictated) {
            return;
        }
        let search = self.find_bar_id();
        let searching = ui.memory(|memory| {
            let layers = memory.areas().visible_layer_ids();
            layers.iter().any(|layer| layer.id == search)
        });
        if searching || self.thread_covered(ui) {
            return;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if noted {
                self.voice.note = None;
            }
            if dictated {
                self.cancel_dictation();
            }
        }
    }

    /// The state of the dictation, over the composer drawn at `surface`, from `bottom` up. With
    /// `prompt` the composer has the microphone's button too.
    pub(crate) fn dictation_pill(&mut self, ui: &mut Ui, surface: Rect, bottom: f32, prompt: bool) {
        let panel = self.in_panel();
        self.voice.drawn.of(panel).composer = true;
        if !prompt {
            self.dictation_escape(ui);
        }
        let end = Pos2::new(surface.right() - 8.0, bottom - 8.0);
        match &self.voice.dictation {
            Some(dictation) if !self.shows_dictation(dictation) => {}
            Some(dictation) => {
                let act = pill(
                    ui,
                    end,
                    surface.width() - 16.0,
                    dictation,
                    self.about(dictation),
                );
                match act {
                    Some(Act::Stop) => self.finish_dictation(),
                    Some(Act::Skip) => self.skip_cleanup(),
                    Some(Act::Discard) => self.cancel_dictation(),
                    _ => {}
                }
            }
            None => self.dictation_note(ui, end, surface.width() - 16.0),
        }
    }

    /// Where the sound goes, when it leaves this computer, and the draft it is for, when that is
    /// not the one on screen.
    fn about(&self, dictation: &Dictation) -> Option<String> {
        let recording = matches!(dictation.phase, Phase::Recording(_));
        let place = self.dictation_leaves_for().filter(|_| recording);
        let place = place.map(|place| format!("to {place}"));
        let elsewhere = dictation.composer != self.composer_key(false);
        let whose = elsewhere.then(|| format!("for {}", self.spoken_for(dictation)));
        let said: Vec<String> = place.into_iter().chain(whose).collect();
        (!said.is_empty()).then(|| said.join(", "))
    }

    /// Whose draft it is for.
    fn spoken_for(&self, dictation: &Dictation) -> String {
        let thread = self.listed_thread(&dictation.composer);
        thread.map_or("another draft".to_owned(), |thread| {
            format!("“{}”", thread.title)
        })
    }

    fn dictation_note(&mut self, ui: &mut Ui, end: Pos2, room: f32) {
        let here = self.composer_key(false);
        let note = self.voice.note.as_ref();
        let Some(note) = note.filter(|note| note.composer == here) else {
            return;
        };
        match note_card(ui, end, room, note) {
            Some(Act::Again) => self.retry_dictation(),
            Some(Act::Settings) => self.open_settings_page(VOICE_PAGE),
            Some(Act::Discard) => self.voice.note = None,
            _ => {}
        }
    }
}

enum Act {
    Stop,
    Skip,
    Discard,
    Again,
    Settings,
}

fn named(response: &Response, name: &str, enabled: bool) {
    response.widget_info(|| {
        eframe::egui::WidgetInfo::labeled(eframe::egui::WidgetType::Button, enabled, name)
    });
}

/// `0:07`, `4:59`.
fn clock(length: Duration) -> String {
    let seconds = length.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn pill(
    ui: &mut Ui,
    end: Pos2,
    room: f32,
    dictation: &Dictation,
    about: Option<String>,
) -> Option<Act> {
    let (words, act) = match &dictation.phase {
        Phase::Preparing(_) => ("Starting…".into(), None),
        Phase::Recording(recording) => (clock(recording.length()), Some(("Stop", Act::Stop))),
        Phase::Transcribing(_) => ("Transcribing…".into(), None),
        Phase::CleaningUp(_) => ("Cleaning up…".into(), Some(("Skip", Act::Skip))),
    };
    let words = if dictation.send.is_some() {
        format!("{words} Then sends")
    } else {
        words
    };
    let small = font(12.0, Weight::Medium);
    let levels = match &dictation.phase {
        Phase::Recording(recording) => {
            if recording.progress() == Progress::Listening {
                // One frame for each level, and for the clock with it: egui wakes one frame early.
                let early = Duration::from_secs_f32(ui.input(|i| i.predicted_dt));
                ui.ctx().request_repaint_after(TICK + early);
            }
            Some(recording.levels())
        }
        _ => None,
    };
    let about_width = about.as_ref().map_or(0.0, |about| {
        widgets::text_width(ui, about, small.clone()).ceil() + 6.0
    });
    let button = act.as_ref().map(|(label, _)| {
        let name = if *label == "Stop" {
            "Stop and transcribe"
        } else {
            "Skip the cleanup"
        };
        Button::new(label, Look::Outline).named(name)
    });
    let after = button.as_ref().map_or(0.0, |button| button.width(ui) + 6.0) + BUTTON;
    let said = widgets::text_width(ui, &words, small.clone()).ceil();
    let around = PAD + 8.0 + said + 8.0 + after + 4.0;
    // Where the sound goes is worth more than the oldest levels.
    let levels = levels.as_ref().map(|levels| {
        let room = ((room - around - about_width) / (2.0 * BAR)).max(0.0) as usize;
        &levels[levels.len() - room.clamp(LEAST, levels.len())..]
    });
    let sign = levels.map_or(14.0, |levels| levels.len() as f32 * 2.0 * BAR);
    let fixed = around + sign;
    let about_width = about_width.min(room - fixed).max(0.0);
    let size = Vec2::new(fixed + about_width, PILL);
    let rect = Rect::from_min_size((end - size).round(), size.round());
    surface(ui, rect);
    let mut x = rect.left() + PAD;
    let middle = rect.center().y;
    match levels {
        Some(levels) => {
            for level in levels {
                let height = (level * 18.0).max(BAR);
                let bar = Rect::from_center_size(
                    Pos2::new(x + BAR / 2.0, middle),
                    Vec2::new(BAR, height),
                );
                ui.painter().rect_filled(bar, 1.0, theme::error());
                x += 2.0 * BAR;
            }
        }
        None => {
            paint_spinner(ui, Pos2::new(x + 7.0, middle), 14.0);
            x += sign;
        }
    }
    x += 8.0;
    let line =
        |x: f32, width: f32| Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(width, PILL));
    let color = theme::foreground();
    widgets::text_in(ui, line(x, said + 1.0), &words, small.clone(), color);
    x += said + 8.0;
    if let Some(about) = about.filter(|_| about_width > 24.0) {
        let place = line(x, about_width - 6.0);
        let id = Id::new("dictation-about");
        told(
            ui,
            place,
            id,
            &about,
            small,
            theme::muted_foreground(),
            None,
        );
    }
    x = rect.right() - 4.0 - after;
    let top = middle - BUTTON / 2.0;
    let mut asked = None;
    if let (Some(button), Some((_, act))) = (button, act) {
        let response = button.show(ui, Pos2::new(x, top), Id::new("dictation-act"));
        if response.clicked() {
            asked = Some(act);
        }
        x += button.width(ui) + 6.0;
    }
    let cross = Rect::from_min_size(Pos2::new(x, top), Vec2::splat(BUTTON));
    let name = "Discard the recording";
    if icon_button(ui, cross, Id::new("dictation-discard"), "x", name, true).clicked() {
        asked = Some(Act::Discard);
    }
    asked
}

fn note_card(ui: &mut Ui, end: Pos2, room: f32, note: &Note) -> Option<Act> {
    let width = room.min(NOTE_WIDTH);
    let title = font(12.0, Weight::Medium);
    let inner = width - 2.0 * PAD - 22.0;
    let detail = widgets::galley(
        ui,
        &note.detail,
        font(12.0, Weight::Regular),
        theme::muted_foreground(),
        widgets::line_height_for(12.0),
        inner,
    );
    let height = 8.0 + 20.0 + detail.size().y + if note.quiet { 8.0 } else { 8.0 + BUTTON + 10.0 };
    let size = Vec2::new(width, height);
    let rect = Rect::from_min_size((end - size).round(), size.round());
    surface(ui, rect);
    let (icon, color) = if note.quiet {
        ("mic", theme::muted_foreground())
    } else {
        ("triangle-alert", theme::error_foreground())
    };
    let sign = Rect::from_min_size(rect.min + Vec2::new(PAD, 10.0), Vec2::splat(16.0));
    theme::paint_icon(ui, icon, sign, 14.0, color);
    let left = rect.left() + PAD + 22.0;
    let line = Rect::from_min_size(
        Pos2::new(left, rect.top() + 8.0),
        Vec2::new(inner - 20.0, 20.0),
    );
    widgets::text_in(ui, line, note.title, title, theme::foreground());
    let at = Pos2::new(left, rect.top() + 28.0);
    wrapped(ui, at, &note.detail, 12.0, theme::muted_foreground(), inner);
    let mut asked = None;
    if !note.quiet {
        let mut at = Pos2::new(left, rect.bottom() - 10.0 - BUTTON);
        let again = match (&note.kept, note.settings) {
            (Some(_), _) => Some(("Retry", "rotate-ccw")),
            // Recording again changes nothing before the settings do.
            (None, true) => None,
            (None, false) => Some(("Record again", "mic")),
        };
        if let Some((label, icon)) = again {
            let button = Button::new(label, Look::Outline).icon(icon);
            if button.show(ui, at, Id::new("dictation-again")).clicked() {
                asked = Some(Act::Again);
            }
            at.x += button.width(ui) + 8.0;
        }
        if note.settings {
            let button = Button::new("Settings", Look::Outline).icon("settings-2");
            if button.show(ui, at, Id::new("dictation-settings")).clicked() {
                asked = Some(Act::Settings);
            }
        }
    }
    let cross = Rect::from_min_size(
        Pos2::new(rect.right() - 4.0 - BUTTON, rect.top() + 6.0),
        Vec2::splat(BUTTON),
    );
    if icon_button(
        ui,
        cross,
        Id::new("dictation-dismiss"),
        "x",
        "Dismiss",
        true,
    )
    .clicked()
    {
        asked = Some(Act::Discard);
    }
    asked
}

/// The menu's own surface, which takes the pointer from the thread behind it.
fn surface(ui: &mut Ui, rect: Rect) {
    ui.interact(
        rect,
        Id::new("dictation-surface"),
        Sense::click_and_drag() - Sense::FOCUSABLE,
    );
    widgets::popup_surface(ui, rect);
}
