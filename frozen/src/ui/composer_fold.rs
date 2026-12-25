//! The composer of an open thread folds to one line while its conversation is scrolled, and opens
//! again for whoever goes back to it: a press, the keyboard, the end of the conversation. T3 had it
//! until 0.1.17 (`shouldUseRestingComposerLayout`, `composerScrollGesture.ts`).
//!
//! The conversation goes on under the composer, with the same room at its end whether it is folded
//! or not: what is read never moves.

use eframe::egui::{Context, Id, Key, Rect, Ui, emath::easing};

use crate::app::App;
use crate::ui::composer::Mode;
use crate::ui::motion;

/// The height of the composer once folded: its button and the space around it.
pub(crate) const LINE: f32 = 52.0;
/// How far a scroll goes before it folds the composer, in points.
const THRESHOLD: f32 = 24.0;
/// The pause that ends a scroll, in seconds.
const PAUSE: f64 = 0.12;
/// How long it takes to fold or open, in seconds.
const MOTION: f32 = 0.2;

#[derive(Default)]
pub(crate) struct ComposerFold {
    folded: bool,
    /// How far the scroll under way went, and when it last moved.
    travelled: f32,
    moved_at: f64,
    /// The composer was opened during that scroll, whose last steps do not fold it again.
    opened: bool,
    /// Its field had the keyboard in the last frame.
    had_keys: bool,
    /// How folded it is drawn in this frame, from 0 to 1, and the height that this gives back.
    pub(crate) shown: f32,
    pub(crate) given_back: f32,
    /// The room its buttons took in the last frame.
    pub(crate) buttons: f32,
}

impl ComposerFold {
    /// The reader scrolled by `moved` points at `now`, maybe to the end. Whether that folds the
    /// composer, or opens it.
    pub(crate) fn scrolled(&mut self, moved: f32, to_the_end: bool, now: f64) -> bool {
        let before = self.folded;
        if now - self.moved_at > PAUSE {
            self.travelled = 0.0;
            self.opened = false;
        }
        self.moved_at = now;
        if to_the_end {
            self.folded = false;
            self.travelled = 0.0;
        } else if !self.opened {
            self.travelled += moved.abs();
            self.folded |= self.travelled >= THRESHOLD;
        }
        self.folded != before
    }

    pub(crate) fn open(&mut self, now: f64) {
        self.folded = false;
        self.travelled = 0.0;
        self.opened |= now - self.moved_at <= PAUSE;
    }
}

impl App {
    /// Whether nothing is being written, chosen, dictated or answered in the open thread's composer.
    fn composer_rests(&self, ui: &Ui, mode: &Mode) -> bool {
        // A comment being written is on a quote that is in the text.
        let empty = self.composer_is_empty()
            && !crate::ui::attachments::expected(&self.incoming_images)
            && !self.editing_queued()
            && ui.input(|i| i.raw.hovered_files.is_empty());
        let chosen = self.research_on(false) || self.image_on(false);
        let open = self.open_menu.is_some() || self.tasks_open || self.stash.open;
        let said = self.voice.holds_words_for(&self.composer_key(false));
        matches!(mode, Mode::Normal)
            && empty
            && !chosen
            && !open
            && !said
            // Why no message can leave is read whole.
            && self.composer_block(false).is_none()
    }

    /// Folds the composer of the open thread, `open` high when it is not, or opens it, a step further
    /// in each frame.
    pub(crate) fn fold_composer(&mut self, ui: &Ui, mode: &Mode, open: f32) {
        let may_fold = self.client_setting("composerCollapseOnScroll") == true
            && self.composer_rests(ui, mode);
        let of_this_thread = self.selected.as_deref() == Some(&self.timeline_view.thread_id);
        let place = Id::new(("composer-fold", self.in_panel()));
        let fold = &mut self.timeline_view.fold;
        if !may_fold || !of_this_thread {
            fold.open(ui.input(|i| i.time));
        }
        // A thread that has just opened does not start by the motion of the one it replaces.
        let time = if of_this_thread {
            motion::time(ui.ctx(), MOTION)
        } else {
            0.0
        };
        let shown = ui.ctx().animate_bool_with_time_and_easing(
            place,
            fold.folded,
            time,
            easing::cubic_in_out,
        );
        // A request takes the composer's place at once.
        let writable = of_this_thread && matches!(mode, Mode::Normal);
        fold.shown = if writable { shown } else { 0.0 };
        fold.given_back = (open - LINE).max(0.0) * fold.shown;
    }

    /// Opens the composer for a key that would change what only the open one shows. Whether it was
    /// folded.
    pub(crate) fn unfold_composer(&mut self, ctx: &Context) -> bool {
        let fold = &mut self.timeline_view.fold;
        if !fold.folded {
            return false;
        }
        fold.open(ctx.input(|i| i.time));
        ctx.request_repaint();
        true
    }

    /// Opens the folded composer for who goes back to it: its field takes the keyboard, the Tab key
    /// looks for its controls, or `line`, what it shows but its buttons, is pressed.
    pub(crate) fn open_used_composer(&mut self, ui: &Ui, line: Rect, field: Id, focused: bool) {
        let keys = self.pane_has_keys();
        let fold = &mut self.timeline_view.fold;
        let had_keys = std::mem::replace(&mut fold.had_keys, focused);
        let came = focused && !had_keys;
        if !fold.folded {
            return;
        }
        let pressed = ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(line);
        let looked_for = keys && ui.input(|i| i.key_pressed(Key::Tab));
        if came || pressed || looked_for {
            fold.open(ui.input(|i| i.time));
            ui.ctx().request_repaint();
        }
        if pressed {
            ui.memory_mut(|m| m.request_focus(field));
        }
    }
}
