//! The suggested next prompt (`usePromptSuggestion.ts`): after a turn, the empty composer shows
//! what the agent expects to be asked next. Tab, the right arrow or its hint write it there, and
//! Escape puts it away for the run of the program.
//!
//! The agent makes one after each turn, on the user's plan: it is a setting of the server, off
//! until asked for. The composers on screen follow their own thread's, and only while it is on.

use std::collections::HashSet;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, CornerRadius, Event, EventFilter, Galley, Key, Modifiers, Pos2, Rect, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};
use serde_json::{Value, json};

use super::{MAX_TEXT_HEIGHT, Mode};
use crate::app::App;
use crate::model::{Run, RunSummary};
use crate::protocol::Action;
use crate::theme::{self, Weight, font};
use crate::ui::{settings_parts, widgets};

const METHOD: &str = "orchestration.subscribePromptSuggestion";
/// The streams' keys start with it, and end with their thread.
const STREAM: &str = "prompt-suggestion:";
const SETTING: &str = "promptSuggestionsEnabled";
const HINT: &str = "\u{21e5} Tab";
/// Between the text and its hint (`ms-2`).
const HINT_GAP: f32 = 8.0;
const HINT_HEIGHT: f32 = 20.0;
/// What is drawn of a suggestion, in characters: far more than the box shows.
const SHOWN: usize = 2_000;

/// The suggestions of the threads whose composer is on screen.
#[derive(Default)]
pub(crate) struct PromptSuggestions {
    /// The threads whose composer this frame drew.
    drawn: Vec<String>,
    followed: Vec<Followed>,
    /// The runs whose suggestion was put away, each by its server and thread.
    dismissed: HashSet<String>,
}

struct Followed {
    thread: String,
    /// `App::draft_scope` of the thread: another server may have one of that name.
    scope: String,
    made: Option<Suggestion>,
}

/// `OrchestrationV2PromptSuggestion`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Suggestion {
    run: String,
    pub(super) text: String,
}

impl Suggestion {
    /// None when there is none, or nothing that can be read.
    fn read(frame: &Value) -> Option<Self> {
        let text = frame["text"].as_str().filter(|t| !t.trim().is_empty())?;
        Some(Self {
            run: frame["runId"].as_str()?.to_owned(),
            text: text.to_owned(),
        })
    }
}

/// `offeredPromptSuggestion`: whether what `suggested`, a run, made is still about where the thread
/// stands. A run rolled back, or cancelled before it started, does not count, once the thread's
/// content has it: the list may be ahead.
fn is_current(suggested: &str, latest: &RunSummary, runs: &[Run]) -> bool {
    let left_out = |run: &Run| {
        run.status == "rolled_back" || (run.status == "cancelled" && run.started_at.is_none())
    };
    if !runs
        .iter()
        .any(|run| run.id == latest.run_id && left_out(run))
    {
        return latest.run_id == suggested && latest.status == "completed";
    }
    let kept = runs.iter().filter(|run| !left_out(run));
    // An unfinished one is after all that ended.
    let last = kept.max_by_key(|run| (run.completed_at.is_none(), &run.completed_at, run.ordinal));
    last.is_some_and(|run| run.id == suggested && run.status == "completed")
}

/// A suggestion laid out for a composer's box, and its hint.
struct Laid {
    text: Arc<Galley>,
    hint: Rect,
    height: f32,
}

/// Lays `suggestion` out in a box this wide, from its corner: on as many lines as the box shows,
/// its end cut, and the hint after its last word, or under it when there is no room.
fn lay_out(ui: &Ui, suggestion: &Suggestion, width: f32) -> Laid {
    let line = theme::composer_line();
    // The words alone, as a browser lays them out, whatever lines the agent wrote them on.
    let words: Vec<&str> = suggestion.text.split_whitespace().collect();
    let shown: String = words.join(" ").chars().take(SHOWN).collect();
    let rows = ((MAX_TEXT_HEIGHT / line) as usize).saturating_sub(1).max(1);
    let color = theme::alpha(theme::muted_foreground(), 0.75);
    let text =
        settings_parts::clamped(ui, &shown, theme::composer_font(), color, line, width, rows);
    let last = text.rows.last().map_or(Rect::NOTHING, |row| row.rect());
    let hint = widgets::text_width(ui, HINT, font(12.0, Weight::Medium)) + 14.0;
    let fits = last.right() + HINT_GAP + hint <= width;
    let left = if fits { last.right() + HINT_GAP } else { 0.0 };
    let below = if fits { 1.0 } else { 0.0 };
    let top = text.size().y - below * line + (line - HINT_HEIGHT) / 2.0;
    Laid {
        height: text.size().y + (1.0 - below) * line,
        hint: Rect::from_min_size(Pos2::new(left, top), Vec2::new(hint, HINT_HEIGHT)),
        text,
    }
}

/// The height that `suggestion` takes in the box, its hint included.
pub(super) fn height(ui: &Ui, suggestion: &Suggestion, width: f32) -> f32 {
    lay_out(ui, suggestion, width).height
}

/// Draws `suggestion` where the prompt would be. The hint is for [`hint`], once the field is there.
pub(super) fn paint(ui: &Ui, area: Rect, suggestion: &Suggestion) {
    let laid = lay_out(ui, suggestion, area.width());
    ui.painter()
        .galley(area.min, laid.text, theme::muted_foreground());
}

/// The hint, over the field, which would take its clicks. Whether it was pressed.
fn hint(ui: &Ui, area: Rect, suggestion: &Suggestion) -> bool {
    let laid = lay_out(ui, suggestion, area.width());
    let rect = laid.hint.translate(area.min.to_vec2());
    let response = ui
        .interact(rect, ui.id().with("prompt-suggestion"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    widgets::name_button(&response, "Use suggested prompt");
    let color = if response.hovered() {
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    let border = theme::alpha(theme::foreground(), 0.15);
    let painter = ui.painter();
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    // A key's lower edge is twice as thick (`border-b-2`).
    let edge = rect.bottom() - 1.5;
    painter.hline(
        rect.left() + 3.0..=rect.right() - 3.0,
        edge,
        Stroke::new(1.0, border),
    );
    painter.text(
        rect.center() - Vec2::new(0.0, 0.5),
        Align2::CENTER_CENTER,
        HINT,
        font(12.0, Weight::Medium),
        color,
    );
    response.clicked()
}

/// Takes the press of `key` alone, not of its repetition: held, it goes nowhere.
fn pressed(ui: &Ui, key: Key) -> bool {
    ui.input_mut(|input| {
        let first = input.events.iter().any(|event| {
            matches!(event, Event::Key { key: pressed, pressed: true, repeat: false, modifiers, .. }
                if *pressed == key && modifiers.is_none())
        });
        first && input.consume_key(Modifiers::NONE, key)
    })
}

impl App {
    /// Whether the server has its agents make suggestions. One that does not know the setting has
    /// not the subscription either.
    fn suggestions_on(&self) -> bool {
        self.state.config["settings"][SETTING] == true
    }

    /// The composer of the thread being drawn is on screen, to show what its agent suggests.
    pub(super) fn wants_suggestion(&mut self) {
        // A thread without a turn has none to come from.
        let thread = self.current_thread().filter(|t| t.latest_run.is_some());
        if let Some(thread) = thread.filter(|_| self.suggestions_on()) {
            let drawn = &mut self.command_menu.suggestions.drawn;
            drawn.push(thread.id.clone());
        }
    }

    /// After each frame, on every screen: a suggestion is followed as long as its composer is
    /// there.
    pub(crate) fn follow_suggestions(&mut self) {
        let wanted = std::mem::take(&mut self.command_menu.suggestions.drawn);
        let followed = std::mem::take(&mut self.command_menu.suggestions.followed);
        let (mut kept, left): (Vec<_>, Vec<_>) = followed.into_iter().partition(|it| {
            wanted.contains(&it.thread) && it.scope == self.draft_scope(&it.thread)
        });
        for gone in left {
            let key = format!("{STREAM}{}", gone.thread);
            // One that ended is not open, nor is another server's.
            if self.streams.iter().any(|(open, ..)| *open == key) {
                self.send(Action::StopStream(key));
            }
        }
        for thread in wanted {
            if !self.connected() || kept.iter().any(|it| it.thread == thread) {
                continue;
            }
            self.send(Action::Stream {
                key: format!("{STREAM}{thread}"),
                method: METHOD,
                payload: json!({"threadId": thread}),
            });
            kept.push(Followed {
                scope: self.draft_scope(&thread),
                thread,
                made: None,
            });
        }
        self.command_menu.suggestions.followed = kept;
    }

    /// What an agent suggests now; false for other keys. A subscription that fails is not asked
    /// again while its composer stays: there is no suggestion, and nothing to say of it.
    pub(crate) fn prompt_suggestion_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        let Some(thread) = key.strip_prefix(STREAM) else {
            return false;
        };
        let followed = &mut self.command_menu.suggestions.followed;
        if let Some(it) = followed.iter_mut().find(|it| it.thread == thread) {
            it.made = result.as_ref().ok().and_then(Suggestion::read);
        }
        true
    }

    /// What `dismissed` keeps of a suggestion of the thread being drawn.
    fn dismissal(&self, suggestion: &Suggestion) -> String {
        let thread = self.selected.as_deref().unwrap_or_default();
        self.draft_scope(&format!("{thread}\n{}", suggestion.run))
    }

    /// The suggestion to show in the empty composer being drawn: only where its usual words would
    /// be, so that it never hides why nothing can be sent, or what is asked.
    pub(super) fn offered_suggestion(&self, mode: &Mode) -> Option<Suggestion> {
        let thread = self.current_thread()?;
        let scope = self.draft_scope(&thread.id);
        let mut followed = self.command_menu.suggestions.followed.iter();
        let made = followed.find(|it| it.scope == scope)?.made.as_ref()?;
        let empty = self.composer.is_empty()
            && self.composer_images.is_empty()
            && self.composer_files.is_empty()
            && self.composer_contexts.is_empty();
        let free = matches!(mode, Mode::Normal)
            && !thread.is_running()
            && !self.message_on_its_way(&thread.id)
            && !self.fresh_session_armed()
            && !self.dictating_here(false)
            && self.composer_provider(false).is_some()
            && self.composer_block(false).is_none()
            && !self.image_on(false)
            && !self.research_on(false);
        let runs = self.current_detail()?;
        let offered = empty
            && free
            && self.suggestions_on()
            && is_current(&made.run, thread.latest_run.as_ref()?, &runs.runs)
            && !(self.command_menu.suggestions.dismissed).contains(&self.dismissal(made));
        offered.then(|| made.clone())
    }

    /// The keys of a suggestion shown in the empty field `editor`, before the field reads them. The
    /// caller knows that it has the keyboard, and that no menu is open.
    pub(super) fn suggestion_keys(
        &mut self,
        ui: &mut Ui,
        editor: egui::Id,
        suggestion: &Suggestion,
    ) {
        if pressed(ui, Key::Escape) {
            let dismissed = self.dismissal(suggestion);
            self.command_menu.suggestions.dismissed.insert(dismissed);
        } else if pressed(ui, Key::Tab) {
            // Tab would give the keyboard to the next control too.
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            self.take_suggestion(ui, editor, suggestion);
        } else if pressed(ui, Key::ArrowRight) {
            self.take_suggestion(ui, editor, suggestion);
        }
    }

    /// Once the field is drawn: the hint over it, and Escape kept from taking the keyboard off a
    /// field that shows a suggestion.
    pub(super) fn suggestion_hint(
        &mut self,
        ui: &mut Ui,
        editor: egui::Id,
        area: Rect,
        suggestion: &Suggestion,
    ) {
        let keys = EventFilter {
            escape: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(editor, keys));
        // Written since: the words come first (`promptSuggestionToAccept`).
        if self.composer.is_empty() && hint(ui, area, suggestion) {
            self.take_suggestion(ui, editor, suggestion);
            ui.memory_mut(|m| m.request_focus(editor));
            ui.ctx().request_repaint();
        }
    }

    fn take_suggestion(&mut self, ui: &Ui, editor: egui::Id, suggestion: &Suggestion) {
        self.composer = suggestion.text.clone();
        self.typing_guard.typed(std::time::Instant::now());
        super::caret_at_end(ui.ctx(), editor, &self.composer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str, ordinal: u64, status: &str) -> Run {
        let at = format!("2026-12-24T10:0{ordinal}:00.000Z");
        Run {
            id: id.into(),
            ordinal,
            status: status.into(),
            started_at: Some(at.clone()),
            completed_at: Some(at),
            ..Default::default()
        }
    }

    fn latest(run: &Run) -> RunSummary {
        RunSummary {
            run_id: run.id.clone(),
            status: run.status.clone(),
            ..Default::default()
        }
    }

    #[test]
    fn a_frame_is_a_suggestion_or_none() {
        let read = |frame: Value| Suggestion::read(&frame).map(|it| (it.run, it.text));
        assert_eq!(
            read(json!({"runId": "r1", "text": "Run the tests", "later": 1})),
            Some(("r1".into(), "Run the tests".into()))
        );
        for none in [
            json!(null),
            json!({}),
            json!({"runId": "r1"}),
            json!({"text": "Run the tests"}),
            json!({"runId": 1, "text": "Run the tests"}),
            json!({"runId": "r1", "text": ["Run"]}),
            json!({"runId": "r1", "text": " \n"}),
            json!([]),
            json!("Run the tests"),
        ] {
            assert_eq!(read(none.clone()), None, "{none}");
        }
    }

    /// `threadActivityAnnouncement.test.ts`, and the cases around it.
    #[test]
    fn a_suggestion_is_of_the_latest_run_that_counts() {
        let done = run("r1", 1, "completed");
        let undone = run("r2", 2, "rolled_back");
        let mut removed = run("r3", 3, "cancelled");
        removed.started_at = None;
        let stopped = run("r3", 3, "cancelled");
        let mut waits = run("r3", 3, "queued");
        waits.completed_at = None;
        let cases: [(&str, bool, &Run, Vec<&Run>); 9] = [
            ("its own", true, &done, vec![&done]),
            ("before the content has it", true, &done, vec![]),
            ("one rolled back since", true, &undone, vec![&done, &undone]),
            (
                "and one removed from the queue",
                true,
                &removed,
                vec![&done, &undone, &removed],
            ),
            ("one stopped since", false, &stopped, vec![&done, &stopped]),
            ("one that waits", false, &waits, vec![&done, &waits]),
            ("one the content has not", false, &undone, vec![&done]),
            (
                "one that waits behind it",
                false,
                &removed,
                vec![&done, &waits, &removed],
            ),
            ("nothing left of it", false, &undone, vec![&undone]),
        ];
        for (what, wanted, last, runs) in cases {
            let runs: Vec<Run> = runs.into_iter().cloned().collect();
            assert_eq!(is_current("r1", &latest(last), &runs), wanted, "{what}");
        }
        let own = run("r1", 1, "rolled_back");
        assert!(!is_current("r1", &latest(&own), std::slice::from_ref(&own)));
        assert!(!is_current("r1", &latest(&undone), &[own, undone.clone()]));
        let failed = run("r1", 1, "failed");
        let runs = std::slice::from_ref(&failed);
        assert!(!is_current("r1", &latest(&failed), runs));
    }
}
