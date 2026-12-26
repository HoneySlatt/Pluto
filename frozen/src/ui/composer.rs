//! Composer (`ChatComposer.tsx`, `ComposerSurface.tsx`, `ComposerPrimaryActions.tsx`,
//! `BranchToolbar.tsx`): prompt editor, model/traits/runtime pickers, send and
//! stop buttons, attached request banners and the checkout strip.
use eframe::egui::{
    self, Color32, CornerRadius, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use serde_json::{Value, json};

pub(crate) use pluto_core::commands::{launch_input, message_dispatch};

use crate::app::App;
use crate::model::{ModelSelection, RETIRED_DRIVERS, is_retired};
use crate::requests::{PendingApproval, PendingUserInput, Question, approval_answer};
use crate::theme::{self, Weight, font};
use crate::ui::composer_fold::LINE;
use crate::ui::requests_panel::OVERLAP;
use crate::ui::{cite, request_wait, widgets};

mod commands;
pub(crate) mod fresh_session;
pub(crate) mod pasted_keys;
mod redirect;
mod suggestion;

pub(crate) use fresh_session::FreshSessions;
use redirect::Step;
pub(crate) use suggestion::PromptSuggestions;

pub(crate) const MIN_TEXT_HEIGHT: f32 = 70.0;
/// One line of it.
const TEXT_LINE: f32 = 22.75;
/// An icon-only picker: padding, 16px icon, 4px gap, chevron, padding.
const ICON_PICKER: f32 = 11.0 + 16.0 + 4.0 + 14.0 + 9.0;
/// The icon-only Build/Plan toggle.
const ICON_TOGGLE: f32 = 10.0 + 16.0 + 10.0;
/// The "…" overflow trigger: an icon between paddings.
const OVERFLOW_TRIGGER: f32 = 11.0 + 16.0 + 9.0;
/// The model picker's narrowest form (icon and a few letters), with its gap.
const MODEL_MIN: f32 = 11.0 + 22.0 + 32.0 + 4.0 + 14.0 + 9.0 + 6.0;
pub(crate) const MAX_TEXT_HEIGHT: f32 = 200.0;
/// The composer card (gray 16 on the stock palette).
pub(crate) fn card_surface() -> Color32 {
    theme::shade(16)
}
pub(crate) fn outline() -> Color32 {
    theme::shade(28)
}
const DESTRUCTIVE: Color32 = Color32::from_rgb(251, 65, 74); // --destructive
pub(crate) fn message_action_hover() -> Color32 {
    theme::primary_hover()
}

pub fn runtime_label(mode: &str) -> (&'static str, &'static str) {
    match mode {
        "approval-required" => ("Supervised", "lock"),
        "auto-accept-edits" => ("Auto-accept edits", "pen-line"),
        "auto" => ("Auto", "sparkles"),
        _ => ("Full access", "lock-open"),
    }
}

/// What the composer is waiting on, in upstream priority order.
/// How a send goes (`ComposerSubmissionIntent`): in the background, or
/// followed by a new thread or by the next one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SendIntent {
    Background,
    AndNewThread,
    AndNextThread,
}

#[derive(Clone)]
pub(crate) enum Mode {
    Normal,
    /// After a settled plan-mode turn proposed a plan (`showPlanFollowUpPrompt`).
    Plan(Box<crate::timeline::ProposedPlan>),
    Approval(PendingApproval, usize),
    Question(PendingUserInput),
}

/// The title of a message's thread: what its text reads, or its first image's name
/// (`truncate(titleSeed)`, 50 characters).
pub(crate) fn title_seed(
    prompt: &str,
    images: &[crate::ui::attachments::ComposerImage],
    files: &[crate::ui::attachments::ComposerFile],
) -> String {
    let text = crate::ui::mentions::as_text(prompt);
    let text = text.trim();
    let seed = match (images.first(), files.first()) {
        (Some(image), _) if text.is_empty() => format!("Image: {}", image.name),
        // Pluto: a message of files alone.
        (None, Some(file)) if text.is_empty() => format!("File: {}", file.name),
        _ => text.to_owned(),
    };
    let chars: Vec<char> = seed.chars().collect();
    if chars.len() <= 50 {
        seed
    } else {
        format!("{}...", chars[..50].iter().collect::<String>())
    }
}

/// The empty prompt's text, in the prompt's own type.
pub(crate) fn placeholder_galley(ui: &Ui, text: &str, wrap: f32) -> std::sync::Arc<egui::Galley> {
    let color = theme::alpha(theme::muted_foreground(), 0.75);
    let line = theme::composer_line();
    widgets::galley(ui, text, theme::composer_font(), color, line, wrap)
}

/// Takes the presses of `key` in this frame, unless Shift was held: `consume_key` alone takes both,
/// and Shift+Enter is a new line, whatever Enter does.
pub(crate) fn takes_unshifted(ui: &Ui, key: Key) -> bool {
    takes_unless(ui, key, |held| held.shift)
}

/// Takes the Enter that sends or saves what is written: with Shift or Alt it is a new line.
pub(crate) fn takes_enter(ui: &Ui) -> bool {
    takes_unless(ui, Key::Enter, |held| held.shift || held.alt)
}

fn takes_unless(ui: &Ui, key: Key, left: impl Fn(&Modifiers) -> bool) -> bool {
    ui.input_mut(|input| {
        let left = input.events.iter().any(|event| {
            matches!(event, egui::Event::Key { key: pressed, pressed: true, modifiers, .. }
                if *pressed == key && left(modifiers))
        });
        !left && input.consume_key(Modifiers::NONE, key)
    })
}

/// Puts the caret of the field `editor` after all of `prompt`, which was just written there.
pub(crate) fn caret_at_end(ctx: &egui::Context, editor: egui::Id, prompt: &str) {
    let end = cite::collapse(prompt).display.chars().count();
    let mut state = egui::TextEdit::load_state(ctx, editor).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(end),
        )));
    state.store(ctx, editor);
}

/// What `images` thumbnails and `files` chips take above a composer's text, `width` wide.
fn strip_height(images: usize, files: usize, width: f32) -> f32 {
    let thumbnails = images_block_height(images, width - 34.0);
    // Pluto: file chips follow the images.
    let (_, chips) = crate::ui::attachments::file_grid(files, width - 34.0);
    if thumbnails == 0.0 && chips.y == 0.0 {
        return 0.0;
    }
    let gap = if thumbnails > 0.0 && chips.y > 0.0 {
        8.0
    } else {
        0.0
    };
    thumbnails + gap + chips.y + 12.0
}

/// The rows of `images` thumbnails within `width`.
fn images_block_height(images: usize, width: f32) -> f32 {
    if images == 0 {
        return 0.0;
    }
    let per_row = (((width + 8.0) / 72.0).floor() as usize).max(1);
    let rows = images.div_ceil(per_row) as f32;
    rows * 64.0 + (rows - 1.0) * 8.0
}

/// Width of a labelled picker (`picker`).
fn picker_width(icon: bool, label_width: f32) -> f32 {
    11.0 + if icon { 22.0 } else { 0.0 } + label_width + 4.0 + 14.0 + 9.0
}

/// Width of the labelled Build/Plan toggle (`interaction_toggle`).
pub(crate) fn toggle_width(label_width: f32) -> f32 {
    (10.0 + 16.0 + 6.0 + label_width + 10.0).ceil()
}

/// A group of the footer's controls, after the model picker.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Block {
    Traits,
    /// Access, and Build or Plan.
    Mode,
    Research,
    Image,
}

/// How the footer controls fit their room.
#[derive(Debug, PartialEq)]
pub(crate) struct Fit {
    /// Trailing blocks showing only their icons.
    pub icon_only: usize,
    /// How many trailing blocks moved behind "…".
    pub hidden: usize,
    /// The model picker's width, its gap included.
    pub model_width: f32,
    pub model_shrunk: bool,
}

/// `resolveRestingComposerControlsLayout`: the blocks after the model picker
/// (`(natural, icon-only)` widths) drop their labels from the end, then the
/// last one moves into the overflow menu; past that the model label
/// truncates, down to `MODEL_MIN`, and only then the other blocks follow the
/// last one into the menu.
pub(crate) fn fit_controls(model: f32, blocks: &[(f32, f32)], overflow: f32, room: f32) -> Fit {
    let n = blocks.len();
    let width = |icon_only: usize, hidden: usize| {
        let blocks: f32 = blocks[..n - hidden]
            .iter()
            .enumerate()
            .map(|(i, (natural, icon))| if i + icon_only >= n { *icon } else { *natural })
            .sum();
        blocks + if hidden > 0 { overflow } else { 0.0 }
    };
    let least = MODEL_MIN.min(model);
    let (icon_only, hidden) = (0..=n)
        .map(|k| (k, 0))
        .chain((n > 0).then_some((n, 1)))
        .find(|&(k, hidden)| model + width(k, hidden) <= room)
        .or_else(|| {
            (1..=n)
                .map(|hidden| (n, hidden))
                .find(|&(k, hidden)| least + width(k, hidden) <= room)
        })
        .unwrap_or((n, n));
    let model_width = model.min(room - width(icon_only, hidden)).max(least);
    Fit {
        icon_only,
        hidden,
        model_width,
        model_shrunk: model_width < model,
    }
}

/// A message on its way (`startThreadTurn`): its images are persisted
/// first (`assets.persistChatAttachments`), then the commands it waits on
/// go one after another, each after the last one's receipt
/// (`persistThreadSettingsForNextTurn`), then the message itself.
#[derive(Clone)]
pub(crate) struct TurnSend {
    pub(crate) thread_id: String,
    pub(crate) before: Vec<Value>,
    /// A `message.dispatch`, or an `orchestration.launchThread` input.
    pub(crate) message: Value,
    pub(crate) launch: bool,
    /// `UploadChatImageAttachment`s still to persist.
    pub(crate) uploads: Vec<Value>,
    /// The approvals it declines, once its images are persisted and before
    /// anything else goes (`composer/redirect.rs`).
    pub(crate) redirect: Option<redirect::Redirect>,
}

impl TurnSend {
    /// Where the server's answer lands: the launch request, or the
    /// message's command.
    pub(crate) fn send_key(&self) -> String {
        if self.launch {
            format!("launch:{}", self.thread_id)
        } else {
            format!(
                "command:{}",
                self.message["commandId"].as_str().unwrap_or_default()
            )
        }
    }

    /// The agent that would run the turn.
    fn instance_id(&self) -> String {
        let instance = self.message["modelSelection"]["instanceId"].as_str();
        instance.unwrap_or_default().to_owned()
    }

    pub(crate) fn message_id(&self) -> String {
        let message = if self.launch {
            &self.message["initialMessage"]
        } else {
            &self.message
        };
        message["messageId"].as_str().unwrap_or_default().to_owned()
    }

    /// Adds attachments to the message (its files, then its persisted
    /// images).
    pub(crate) fn set_attachments(&mut self, attachments: Value) {
        let slot = if self.launch {
            &mut self.message["initialMessage"]["attachments"]
        } else {
            &mut self.message["attachments"]
        };
        let mut all = slot.as_array().cloned().unwrap_or_default();
        all.extend(attachments.as_array().cloned().unwrap_or_default());
        *slot = Value::Array(all);
    }
}

impl App {
    pub(crate) fn composer_mode(&mut self, draft: bool) -> Mode {
        if draft {
            return Mode::Normal;
        }
        let Some(detail) = self.current_detail() else {
            return Mode::Normal;
        };
        let Some(thread) = self.current_thread() else {
            return Mode::Normal;
        };
        // The task drawer closes on another thread.
        if self.tasks_thread.as_deref() != Some(thread.id.as_str()) {
            self.tasks_thread = Some(thread.id.clone());
            self.tasks_open = false;
        }
        let mut pending = crate::requests::derive(&detail);
        // A request arriving mid-sentence waits for the typing to pause.
        let ids: Vec<String> = pending
            .approvals
            .iter()
            .map(|a| a.request_id.clone())
            .chain(pending.user_inputs.iter().map(|i| i.request_id.clone()))
            .collect();
        let now = std::time::Instant::now();
        let held = self.typing_guard.requests(&thread.id, &ids, now).clone();
        if let Some(wait) = self.typing_guard.release_in(now)
            && let Some(ctx) = &self.egui_ctx
        {
            ctx.request_repaint_after(wait);
        }
        pending.approvals.retain(|a| !held.contains(&a.request_id));
        pending
            .user_inputs
            .retain(|i| !held.contains(&i.request_id));
        self.forget_ended_requests(&detail);
        if !pending.approvals.is_empty() || !pending.user_inputs.is_empty() {
            self.tasks_open = false;
        }
        if let Some(approval) = pending.approvals.first() {
            self.drafts.questions.hide();
            return Mode::Approval(approval.clone(), pending.approvals.len());
        }
        if let Some(input) = pending.user_inputs.first() {
            self.open_question(input, &thread.id);
            return Mode::Question(self.for_this_server(input));
        }
        self.drafts.questions.hide();
        match self.plan_follow_up(&thread, &detail) {
            Some(plan) => Mode::Plan(Box::new(plan)),
            None => Mode::Normal,
        }
    }

    /// The height of the field's text: the question's answer, or the prompt.
    fn composer_text_height(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        let answer = self.active_question(mode).map(|q| self.question_draft(q));
        let text = answer
            .as_ref()
            .map_or(&self.composer, |draft| &draft.custom);
        let collapsed = cite::collapse(text);
        let chips: Vec<cite::Chip> = collapsed.tokens.iter().map(|(c, _)| c.clone()).collect();
        let mut height = cite::composer_galley(ui, &collapsed.display, &chips, width - 34.0)
            .size()
            .y;
        // Why no message can leave stands in the empty prompt, whole.
        if self.composer.is_empty()
            && let Some(reason) = self.composer_block(self.selected.is_none())
        {
            height = height.max(placeholder_galley(ui, reason, width - 34.0).size().y);
        }
        if let Some(suggestion) = self.offered_suggestion(mode) {
            height = height.max(suggestion::height(ui, &suggestion, width - 34.0));
        }
        height.clamp(MIN_TEXT_HEIGHT, MAX_TEXT_HEIGHT)
    }

    /// Whether no image and no file is attached to what has the field: the prompt, or the answer to
    /// `question`.
    pub(crate) fn nothing_attached(&self, question: Option<&Question>) -> bool {
        self.composer_images.is_empty()
            && self.composer_files.is_empty()
            && self.files_being_read(question).is_empty()
    }

    /// The attached images' row above the prompt (`mb-3 flex flex-wrap
    /// gap-2` of 64px thumbnails), wrapping to the editor width.
    /// They are those of the answer to `question` while it has the field, else the prompt's.
    pub(crate) fn image_strip_height(&self, width: f32, question: Option<&Question>) -> f32 {
        let read = self.files_being_read(question).len();
        let files = self.composer_files.len() + read;
        strip_height(self.composer_images.len(), files, width)
    }

    fn surface_height(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        // A draft's never folds.
        let fold = self.selected.is_some() && matches!(mode, Mode::Normal);
        let given_back = self.timeline_view.fold.given_back;
        self.open_surface_height(ui, width, mode) - if fold { given_back } else { 0.0 }
    }

    /// Its height when it is not folded (`composer_fold.rs`).
    pub(crate) fn open_surface_height(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        let strip = match (mode, self.active_question(mode)) {
            (_, Some(question)) => {
                let (images, files) = self.answer_files(question);
                let read = self.files_being_read(Some(question)).len();
                strip_height(images, files + read, width)
            }
            (Mode::Question(_), None) => 0.0,
            _ => self.image_strip_height(width, None),
        };
        let strip = strip + self.keys_height(ui, width, mode);
        // The prompt-length alert takes a line under the editor.
        let alert = if self.prompt_length_error.is_some() {
            20.0
        } else {
            0.0
        };
        let text = self.composer_text_height(ui, width, mode);
        match mode {
            Mode::Question(_) => 17.0 + strip + text + 16.0 + 28.0 + 17.0,
            _ => 17.0 + strip + text + alert + 10.0 + 28.0 + 19.0,
        }
    }

    /// The attached banners' height: the notices above the queue's, above
    /// the mode's banner.
    fn banner_height(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        let lower = self.mode_banner_height(ui, width, mode);
        let queue = if self.selected.is_some() {
            self.queue_banner_height(self.queue_workflow().as_ref())
        } else {
            0.0
        };
        let below = if queue > 0.0 && lower > 0.0 {
            lower + queue - OVERLAP
        } else {
            lower + queue
        };
        let notices =
            Self::notices_height(ui, width, &self.composer_notices(self.selected.is_none()));
        // The notices, and what is read aloud between them and the rest.
        [self.reading_bar_height(), notices]
            .into_iter()
            .filter(|height| *height > 0.0)
            .fold(below, |below, height| {
                height + if below > 0.0 { below } else { OVERLAP }
            })
    }

    fn mode_banner_height(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        match mode {
            Mode::Normal => self
                .composer_tasks()
                .map_or(0.0, |plan| self.tasks_banner_height(ui, &plan, width)),
            Mode::Plan(_) => crate::ui::plan_card::PLAN_BANNER,
            Mode::Approval(approval, _) => self.approval_banner_height(ui, approval, width),
            Mode::Question(input) => self.question_banner_height(ui, input, width),
        }
    }

    /// Top of the composer surface when pinned to the bottom of `body`.
    pub(crate) fn composer_layout_top(&self, ui: &Ui, body: Rect, width: f32, mode: &Mode) -> f32 {
        body.bottom() - 20.0 - 32.0 - self.surface_height(ui, width, mode)
    }

    /// Height of what is attached over the surface: its banners and the stash's tab.
    fn attached(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        (self.banner_height(ui, width, mode) - OVERLAP).max(0.0)
            + if self.stash.entries.is_empty() {
                0.0
            } else {
                crate::ui::stash::TAB
            }
    }

    /// Height the composer overlay covers above the window bottom, banner included: that of the
    /// composer when it is not folded.
    pub(crate) fn composer_overlay(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        let attached = self.attached(ui, width, mode);
        // Measured: the list keeps 26px more than the composer overlay (pt-2 + clearance).
        20.0 + 32.0 + self.open_surface_height(ui, width, mode) + attached + 26.0
    }

    pub(crate) fn composer(
        &mut self,
        ui: &mut Ui,
        top_left: Pos2,
        width: f32,
        draft: bool,
        mode: &Mode,
    ) {
        let height = self.surface_height(ui, width, mode);
        // Folded, it is one line with its button.
        let fold = if draft {
            0.0
        } else {
            self.timeline_view.fold.shown
        };
        let folded_to = |open: f32, line: f32| egui::lerp(open..=line, fold);
        let text_height = folded_to(self.composer_text_height(ui, width, mode), TEXT_LINE);
        let surface = Rect::from_min_size(top_left, Vec2::new(width, height));
        self.composer_rect = Some(surface);
        let thread_id = self.selected.clone().unwrap_or_default();
        // Ctrl+Enter in a citation's comment sends the prompt it is in. While a
        // request has the composer it sends nothing, then or later.
        let comment_sent = std::mem::take(&mut self.cite.send);

        if !draft {
            self.settle_fresh_session();
            self.wants_suggestion();
        }
        // Attached banners sit behind the surface's top edge, the queue's behind the mode's banner,
        // and the notices, over them all, behind either: they are drawn first.
        self.check_queued_edit(ui.ctx());
        let notices = self.composer_notices(draft);
        let reading = self.reading_bar_height();
        if !notices.is_empty() || reading > 0.0 {
            let below = if draft {
                0.0
            } else {
                let lower = self.mode_banner_height(ui, width, mode);
                let queue = self.queue_banner_height(self.queue_workflow().as_ref());
                if queue > 0.0 && lower > 0.0 {
                    lower + queue - OVERLAP
                } else {
                    lower + queue
                }
            };
            let bottom = if below > 0.0 {
                surface.top() + OVERLAP - below
            } else {
                surface.top()
            };
            self.paint_notices(ui, surface, bottom - reading, &notices);
            if reading > 0.0 {
                self.reading_bar(ui, surface, bottom);
            }
        }
        if !draft {
            let lower = self.mode_banner_height(ui, width, mode);
            let bottom = if lower > 0.0 {
                surface.top() + OVERLAP - lower
            } else {
                surface.top()
            };
            self.queue_banner(ui, surface, bottom);
            let queued = self.queue_workflow().is_some_and(|w| !w.queued.is_empty());
            crate::ui::requests_panel::join_banners(queued && lower > 0.0);
        }
        match mode {
            Mode::Approval(approval, count) => {
                self.approval_banner(ui, surface, approval, *count, &thread_id)
            }
            Mode::Question(input) => self.question_banner(ui, surface, input, &thread_id),
            Mode::Plan(plan) => self.plan_banner(ui, surface, plan),
            Mode::Normal => match self.composer_tasks().filter(|_| !draft) {
                Some(plan) => self.tasks_banner(ui, surface, &plan),
                None => self.tasks_open = false,
            },
        }
        crate::ui::requests_panel::join_banners(false);

        // The stash's tab rides on top of everything attached above.
        let attached = (self.banner_height(ui, width, mode) - OVERLAP).max(0.0);
        let bottom = if attached > 0.0 {
            surface.top() - attached
        } else {
            surface.top()
        };
        self.stash_tab(ui, surface, bottom);
        // A dictation's state over the tab, whatever the composer is taken by meanwhile.
        // `dictationDisabled`: words that are only heard decline no approval.
        let prompt = matches!(mode, Mode::Normal | Mode::Plan(_));
        self.dictation_pill(
            ui,
            surface,
            surface.top() - self.attached(ui, width, mode),
            prompt,
        );

        // Checkout strip, tucked 16px under the surface (`-mt-4`); only where there is a
        // repository (`shouldShowComposerContextStrip`, one environment).
        if draft {
            self.follow_draft_folders();
        } else {
            self.follow_own_task_folder();
        }
        if self.offers_workspaces() {
            let strip = Rect::from_min_max(
                Pos2::new(surface.left() + 22.0, surface.bottom() - 16.0),
                Pos2::new(surface.right() - 22.0, surface.bottom() + 32.0),
            );
            let strip_corners = CornerRadius {
                nw: 0,
                ne: 0,
                sw: 16,
                se: 16,
            };
            ui.painter().rect(
                strip,
                strip_corners,
                theme::shade(19),
                Stroke::new(1.0, theme::overlay(0.07)),
                StrokeKind::Inside,
            );
            self.checkout_strip(
                ui,
                Rect::from_min_max(Pos2::new(strip.left(), surface.bottom()), strip.max),
                draft,
            );
        }

        ui.painter().rect(
            surface,
            CornerRadius::same(22),
            card_surface(),
            Stroke::new(1.0, outline()),
            StrokeKind::Inside,
        );

        self.take_incoming_images();
        // The prompt has the field: a message answers an approval too.
        let normal = !matches!(mode, Mode::Question(_));
        // `ChatComposer`'s placeholder, by state.
        let question = self.active_question(mode);
        let choice_only = question.is_some_and(|q| !q.allow_custom_answer);
        let text_only = question.is_some_and(|q| q.options.is_empty());
        // An answer on its way is no longer edited.
        let asked = match mode {
            Mode::Question(input) if question.is_some() => Some(&input.request_id),
            _ => None,
        };
        let answering = asked.is_some_and(|id| self.responding.contains(id));
        let locked = choice_only || answering;
        let waiting = self.lend_field(mode);
        // What is attached to the prompt, or to the answer that has its place.
        let strip_height = if normal || waiting.is_some() {
            self.image_strip_height(width, question)
        } else {
            0.0
        };
        if strip_height > 0.0 {
            let at = surface.min + Vec2::new(17.0, 17.0);
            if answering {
                let strip = Rect::from_min_size(at, Vec2::new(width - 34.0, strip_height));
                let disabled = egui::UiBuilder::new().max_rect(strip).disabled();
                self.composer_image_strip(&mut ui.new_child(disabled), at, width - 34.0, question);
            } else {
                self.composer_image_strip(ui, at, width - 34.0, question);
            }
        }
        // Then the API keys kept out of its text.
        let keys_height = self.keys_height(ui, width, mode);
        let at = surface.min + Vec2::new(17.0, 17.0 + strip_height);
        self.keys_strip(ui, at, width - 34.0, mode);
        let strip_height = strip_height + keys_height;
        let text_top = folded_to(17.0 + strip_height, (LINE - TEXT_LINE) / 2.0);
        let buttons = folded_to(0.0, self.timeline_view.fold.buttons + 8.0);
        let text_rect = Rect::from_min_size(
            surface.min + Vec2::new(17.0, text_top),
            Vec2::new(width - 34.0 - buttons, text_height),
        );
        // The selected provider is gone from the catalog.
        let provider_unavailable =
            !self.providers().is_empty() && self.composer_provider(draft).is_none();
        // `phase === "disconnected"`: a thread that never ran (or a draft).
        let never_ran = draft || self.current_thread().is_none_or(|t| t.runtime.is_none());
        let blocked = self.composer_block(draft).map(str::to_owned);
        let redirects = match mode {
            Mode::Approval(..) => Self::redirect_words(&self.shown_approvals()),
            _ => None,
        };
        let placeholder = match mode {
            Mode::Question(_) if question.is_none() => "This question cannot be answered here",
            Mode::Question(_) if choice_only => "Choose an option above",
            Mode::Question(_) if text_only => "Type your answer",
            Mode::Question(_) => {
                "Type your own answer, or leave this blank to use the selected option"
            }
            Mode::Normal if draft && self.draft_project().is_none() && !self.chat_mode() => {
                "Choose a project above to start a thread"
            }
            Mode::Normal | Mode::Plan(_) | Mode::Approval(..) if let Some(reason) = &blocked => {
                reason.as_str()
            }
            Mode::Approval(..) if let Some(words) = &redirects => words.as_str(),
            // The plan's buttons are gone with its session (below): nothing is built from here.
            Mode::Plan(_) if self.fresh_session_armed() => {
                "Write a message to start a fresh session without this plan"
            }
            Mode::Plan(_) => "Add feedback to refine the plan, or leave this blank to implement it",
            // The prompt alone, or over an approval whose agent is gone: the message declines nothing.
            _ if provider_unavailable => "Enable a provider in Settings to send a message",
            // Pluto: a chat asks like the chat sites do.
            _ if self.image_on(draft) => "Describe the image to make",
            _ if self.research_on(draft) => "What should I research?",
            _ if self.chat_context(draft) => "Ask anything",
            _ if never_ran => "Ask for changes, send follow-ups, or attach images",
            _ => "Ask anything, @tag files/folders, $use skills, or / for commands",
        };
        let suggestion = self.offered_suggestion(mode);
        // Attached images count as context, which hides the placeholder.
        if let Some(suggestion) = &suggestion {
            suggestion::paint(ui, text_rect, suggestion);
        } else if self.composer.is_empty() && self.nothing_attached(question) {
            let color = theme::muted_foreground();
            if fold > 0.0 {
                let line =
                    Rect::from_min_size(text_rect.min, Vec2::new(text_rect.width(), TEXT_LINE));
                widgets::text_in(ui, line, placeholder, theme::composer_font(), color);
            } else {
                // Painted here so it shares the editor's 22.75px line box.
                let galley = placeholder_galley(ui, placeholder, text_rect.width());
                ui.painter().galley(text_rect.min, galley, color);
            }
        }

        // Prompt editor.
        let editor_id = ui.id().with((
            "composer-editor",
            &self.connect.server,
            self.selected.as_deref().unwrap_or(&self.draft_key),
            asked.map(|request| (request, self.question_index)),
        ));
        self.cite.editor_id = Some(editor_id);
        self.cite.holds_answer = waiting.is_some();
        let approval = match mode {
            Mode::Approval(approval, _) => Some(approval.request_id.clone()),
            _ => None,
        };
        let holds_nothing = self.composer.is_empty() && self.nothing_attached(None);
        self.composer_focus
            .approval(ui, approval.as_ref(), editor_id, holds_nothing);
        if self.typed_here(ui) && !self.launcher_takes_key(ui) {
            self.composer_focus.opened();
        }
        // Over an approval it is the reader's to take: what is typed to nobody declines nothing.
        let field = (!locked && approval.is_none()).then_some(editor_id);
        if self.pane_has_keys() {
            self.composer_focus.follow(ui, field);
        } else {
            self.composer_focus.pass(ui, field);
        }
        let focused = ui.memory(|m| m.has_focus(editor_id));
        if focused {
            self.composer_has_keyboard();
        }
        if normal {
            // A citation's comment is part of the prompt: a request does not cut
            // it short either, nor take a digit typed there for its answer.
            let comment = cite::comment_field(self.in_panel());
            let commenting = ui.memory(|m| m.has_focus(comment));
            self.typing_guard.focus(focused || commenting);
        }
        let rich = normal && self.client_setting("composerRichTextEnabled") != false;
        self.prompt_editor_keys(ui, editor_id, rich, focused && !locked);
        // The suggestion menu takes its keys after code-block editing.
        if normal {
            self.refresh_skill_metas(draft);
            self.command_menu_keys(ui, editor_id, draft);
        }
        if let Some(suggestion) = suggestion.as_ref().filter(|_| focused) {
            self.suggestion_keys(ui, editor_id, suggestion);
        }
        // The Enter that chose this thread, or closed a dialog, sends nothing while it is held, nor
        // declines an approval that shows meanwhile. The keys are the active thread's: the other one
        // leaves them to it.
        if self.pane_has_keys() {
            let dialog =
                ui.memory(|memory| memory.top_modal_layer().is_some()) || self.key_details_open();
            let opened = (self.composer_key(draft), dialog, approval);
            let keys = egui::Id::new(("composer-keys", self.in_panel()));
            widgets::fresh_answers(ui.ctx(), keys, opened);
        }
        // `composer.sendAndNextThread` (Mod+Enter on a thread at rest). The next thread is the main
        // view's: a side chat's message only goes.
        let next = focused
            && normal
            && !draft
            && !self.in_panel()
            && !self.running()
            && self.send_and_next_pressed(ui);
        // Ctrl or Cmd+Enter sends the other way during a turn.
        let modifier = self.sends_with_modifier();
        // `composer.sendBackground` (Mod+Enter, Mod+Alt+Enter on a draft)
        // and `composer.sendAndNewThread` (Mod+Alt+Enter on a thread).
        let alt_enter = focused
            && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::ALT, Key::Enter));
        let mod_enter = focused && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        self.send_intent = match (draft, alt_enter, mod_enter) {
            (true, true, _) | (true, _, true) => Some(SendIntent::Background),
            (false, true, _) => Some(SendIntent::AndNewThread),
            _ => next.then_some(SendIntent::AndNextThread),
        };
        let submit = (focused && !modifier && takes_enter(ui))
            || alt_enter
            || mod_enter
            || next
            || (comment_sent && prompt);
        if focused && normal && self.composer_images.is_empty() && self.composer_files.is_empty() {
            self.recall_prompt(ui, editor_id, text_rect.width());
        }
        if !locked {
            self.key_details(ui, mode);
            self.write_stored_keys(ui, mode);
            if focused {
                self.take_pasted_keys(ui, mode);
            }
        }
        // Citation links are edited as chips, one character each.
        cite::pad_chips(&mut self.composer);
        let collapsed = cite::collapse(&self.composer);
        if focused {
            cite::set_copy_tokens(&collapsed);
        }
        let chips: Vec<cite::Chip> = collapsed.tokens.iter().map(|(c, _)| c.clone()).collect();
        let mut display = collapsed.display.clone();
        // A large paste goes as a file (`pastedTextDisposition`), unless
        // Ctrl+Shift+V asked to keep it inline, or nothing can be attached.
        let attaches = normal || asked.is_some();
        if focused && attaches && self.no_files_here(mode).is_none() {
            let pastes: Vec<String> = ui.input(|i| {
                let plain = pasted_keys::is_pasted_plain(i);
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Paste(text) if !plain => Some(text.clone()),
                        _ => None,
                    })
                    .collect()
            });
            for text in pastes {
                let total = crate::ui::citations::utf16_len(self.composer.trim())
                    + crate::ui::citations::utf16_len(&text);
                let large = text.len() >= crate::ui::attachments::PASTED_TEXT_FILE_BYTES
                    || total > MAX_PROMPT_CHARS;
                if !large {
                    continue;
                }
                ui.input_mut(|i| {
                    i.events
                        .retain(|e| !matches!(e, egui::Event::Paste(t) if *t == text))
                });
                let into = self.attach_here(mode);
                self.attach_large_paste(text, &into);
            }
        }
        let mut editor_ui = ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
        egui::ScrollArea::vertical()
            .id_salt("composer-scroll")
            .max_height(text_height)
            .show(&mut editor_ui, |ui| {
                let output = egui::TextEdit::multiline(&mut display)
                    .id(editor_id)
                    .interactive(!locked)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .font(theme::composer_font())
                    .text_color(theme::foreground())
                    .desired_width(text_rect.width())
                    // The least height is the box's: egui's own, four lines, is more and scrolls.
                    .desired_rows(1)
                    .min_size(Vec2::new(text_rect.width(), text_height))
                    .layouter(&mut |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                        cite::composer_galley(ui, text.as_str(), &chips, wrap)
                    })
                    .show(ui);
                if display != collapsed.display {
                    self.typing_guard.typed(std::time::Instant::now());
                    self.composer = cite::expand(&display, &collapsed.tokens);
                    if cite::collapse(&self.composer).display != display {
                        self.remap_composer_caret(ui.ctx(), &display, &collapsed.tokens);
                    }
                }
                self.composer_chips(ui, &output.galley, output.galley_pos, &collapsed);
            });
        self.take_field_back(mode, waiting);
        // One taken or put away just now is no longer offered.
        if let Some(suggestion) = self.offered_suggestion(mode) {
            self.suggestion_hint(ui, editor_id, text_rect, &suggestion);
        }

        // An image paste: egui only pastes text, and drops a paste the text
        // clipboard cannot serve, but still reports the V key's release.
        let pasted = focused
            && attaches
            && ui.input(|i| {
                i.events.iter().any(|event| {
                    matches!(event, egui::Event::Key { key: Key::V, pressed: false, modifiers, .. }
                        if modifiers.command)
                })
            });
        if pasted {
            let into = self.attach_here(mode);
            crate::ui::attachments::paste_clipboard_image(&into, ui.ctx());
        }
        // Image files dropped on the composer. Where they fell is not always known: they are then for
        // the active thread.
        let dropped = ui.input(|i| i.raw.dropped_files.clone());
        let at = ui.input(|i| i.pointer.latest_pos());
        let over = match at {
            Some(at) => surface.contains(at) && self.reaches_pane(at),
            None => self.pane_has_keys(),
        };
        if attaches && !dropped.is_empty() && over {
            if let Some(refusal) = self.no_files_here(mode) {
                self.notify(crate::ui::toasts::Kind::Error, refusal);
            } else {
                let into = self.attach_here(mode);
                crate::ui::attachments::add_dropped_files(&into, ui.ctx(), dropped);
            }
        }

        if normal {
            self.composer_command_menu(ui, surface, editor_id, draft);
        }

        // `ComposerPromptLengthValidation`: kept while the prompt is too
        // long, gone once it fits.
        if self.prompt_length_error.is_some() {
            self.prompt_length_error = prompt_length_message(&self.composer);
        }
        let alert_height = if let Some(error) = &self.prompt_length_error {
            widgets::text_in(
                ui,
                Rect::from_min_size(
                    Pos2::new(surface.left() + 17.0, text_rect.bottom() + 4.0),
                    Vec2::new(text_rect.width(), 16.0),
                ),
                error,
                font(12.0, Weight::Regular),
                theme::error(),
            );
            20.0
        } else {
            0.0
        };
        // Toolbar. The actions go first: the controls fit the room they leave.
        let bar_top = text_rect.bottom()
            + alert_height
            + if matches!(mode, Mode::Question(_)) {
                16.0
            } else {
                10.0
            };
        let bar_top = folded_to(bar_top, surface.top() + (LINE - 28.0) / 2.0);
        let right = surface.right() - 17.0;
        let dictated = self.dictated_send(draft, mode);
        let spoken = dictated.is_some() || prompt && self.dictating_here(draft);
        let actions_left = match mode {
            Mode::Question(input) => {
                self.question_actions(ui, right, bar_top, input, &thread_id, submit)
            }
            // A plan's own buttons would send what cannot leave, take what is spoken for an
            // answer to the plan, or answer it in the session that `/clear` leaves.
            Mode::Plan(plan) if blocked.is_none() && !spoken && !self.fresh_session_armed() => {
                self.plan_actions(ui, right, bar_top, plan, submit)
            }
            _ => self.send_actions(ui, right, bar_top, draft, submit, dictated),
        };
        self.timeline_view.fold.buttons = right - actions_left;
        let line = surface.with_max_x(actions_left - 4.0);
        self.open_used_composer(ui, line, editor_id, focused);
        if fold >= 1.0 {
            return;
        }
        let opacity = ui.opacity();
        ui.set_opacity(opacity * (1.0 - fold));
        // The context window meter sits between the attach button and the actions.
        let meter = Rect::from_min_size(
            Pos2::new(actions_left - 8.0 - 28.0, bar_top),
            Vec2::splat(28.0),
        );
        let metered = matches!(mode, Mode::Normal | Mode::Approval(..));
        let actions_left = if metered && self.context_meter(ui, meter, draft) {
            meter.left() + 4.0
        } else {
            actions_left
        };
        let actions_left = if prompt {
            self.dictation_button(ui, actions_left, bar_top)
        } else {
            actions_left
        };
        let attach = Rect::from_min_size(
            Pos2::new(actions_left - 8.0 - 28.0, bar_top),
            Vec2::splat(28.0),
        );
        // A question that only its options answer takes no file.
        let refusal = self.no_files_here(mode);
        let tip = refusal.unwrap_or("Attach files");
        if attaches
            && !choice_only
            && widgets::icon_button(
                ui,
                attach,
                "attach",
                "paperclip",
                16.0,
                theme::muted_foreground(),
                tip,
            )
            .clicked()
        {
            if let Some(refusal) = refusal {
                self.notify(crate::ui::toasts::Kind::Error, refusal);
            } else {
                let into = self.attach_here(mode);
                crate::ui::attachments::pick_files(&into, ui.ctx());
            }
        }

        let mut x = surface.left() + 7.0;
        let selection = self.composer_model_selection(draft);
        let (mut model_label, mut provider_icon) = self.model_label(&selection);
        // Several models: "A, B" and ", N more" (`ProviderModelPicker`).
        if let Some(models) = self.fanout_models(draft).cloned() {
            let names: Vec<String> = models.iter().map(|m| self.model_label(m).0).collect();
            model_label = names[..names.len().min(2)].join(", ");
            if names.len() > 2 {
                model_label.push_str(&format!(", {} more", names.len() - 2));
            }
            provider_icon = self.model_label(&models[0]).1;
        }
        let trait_label = self.traits_button_label(&selection);
        let runtime = self.composer_runtime_mode(draft);
        let (runtime_text, runtime_icon) = runtime_label(&runtime);
        let plan_toggle = self.plan_mode_enabled(draft);
        let label_font = font(14.0, Weight::Medium);
        let labelled = |icon: bool, label: &str| {
            picker_width(icon, widgets::text_width(ui, label, label_font.clone()))
        };
        let mut blocks = Vec::new();
        let mut kinds = Vec::new();
        if let Some(label) = &trait_label {
            kinds.push(Block::Traits);
            blocks.push((7.0 + labelled(false, label) + 6.0, 7.0 + ICON_PICKER + 6.0));
        }
        let interaction = if self.composer_interaction_mode(draft) == "plan" {
            "Plan"
        } else {
            "Build"
        };
        let toggle = |icon_only: bool| {
            if !plan_toggle {
                0.0
            } else if icon_only {
                6.0 + 7.0 + ICON_TOGGLE
            } else {
                6.0 + 7.0 + toggle_width(widgets::text_width(ui, interaction, label_font.clone()))
            }
        };
        // A chat has no runtime or interaction mode to pick; it has the
        // Research toggle instead (Pluto, `chat_research`).
        let chat = self.chat_context(draft);
        let research = chat && !self.temporary_context();
        if !chat {
            kinds.push(Block::Mode);
            blocks.push((
                7.0 + labelled(true, runtime_text) + toggle(false),
                7.0 + ICON_PICKER + toggle(true),
            ));
        } else {
            if research {
                kinds.push(Block::Research);
                let label = widgets::text_width(ui, "Research", label_font.clone());
                blocks.push((7.0 + toggle_width(label), 7.0 + ICON_TOGGLE));
            }
            kinds.push(Block::Image);
            let label = widgets::text_width(ui, "Image", label_font.clone());
            blocks.push((7.0 + toggle_width(label), 7.0 + ICON_TOGGLE));
        }
        let fit = fit_controls(
            labelled(provider_icon.is_some(), &model_label) + 6.0,
            &blocks,
            7.0 + OVERFLOW_TRIGGER,
            attach.left() - 8.0 - x,
        );
        let model_rect = self.picker(
            ui,
            x,
            bar_top,
            provider_icon,
            &model_label,
            "model-picker",
            fit.model_shrunk.then_some(fit.model_width - 6.0),
        );
        x = model_rect.right() + 6.0;
        let icon_only = |index: usize| index >= blocks.len() - fit.icon_only;
        let (shown, hidden) = kinds.split_at(kinds.len() - fit.hidden);
        // What `composer.mode` and `composer.effort` open (`openControl`).
        self.composer_controls = (
            (!chat).then_some(if hidden.contains(&Block::Mode) {
                "composer-overflow"
            } else {
                "runtime-picker"
            }),
            trait_label.as_ref().map(|_| "traits-picker"),
        );
        let mut traits_rect = None;
        for (index, block) in shown.iter().enumerate() {
            self.separator(ui, x, bar_top);
            x += 7.0;
            match block {
                Block::Traits => {
                    let label = trait_label.as_deref().unwrap_or_default();
                    let rect = if icon_only(index) {
                        self.icon_picker(ui, x, bar_top, "brain", label, "traits-picker")
                    } else {
                        self.picker(ui, x, bar_top, None, label, "traits-picker", None)
                    };
                    x = rect.right() + 6.0;
                    traits_rect = Some(rect);
                }
                Block::Mode => {
                    let rect = if icon_only(index) {
                        self.icon_picker(
                            ui,
                            x,
                            bar_top,
                            runtime_icon,
                            runtime_text,
                            "runtime-picker",
                        )
                    } else {
                        self.picker(
                            ui,
                            x,
                            bar_top,
                            Some(runtime_icon),
                            runtime_text,
                            "runtime-picker",
                            None,
                        )
                    };
                    if plan_toggle {
                        let x = rect.right() + 6.0;
                        self.separator(ui, x, bar_top);
                        self.interaction_toggle(ui, x + 7.0, bar_top, draft, icon_only(index));
                    }
                    self.runtime_menu(ui, rect, draft);
                }
                Block::Research => {
                    x = self.research_toggle(ui, x, bar_top, icon_only(index)) + 6.0;
                }
                Block::Image => self.image_toggle(ui, x, bar_top, icon_only(index)),
            }
        }
        if !hidden.is_empty() {
            self.separator(ui, x, bar_top);
            // `CompactComposerControlsMenu`: what has no room, behind "…".
            let rect = self.icon_picker(
                ui,
                x + 7.0,
                bar_top,
                "ellipsis",
                "More composer controls",
                "composer-overflow",
            );
            if hidden.contains(&Block::Traits) {
                traits_rect = Some(rect);
            }
            let traits = trait_label.as_deref().unwrap_or_default();
            self.composer_overflow_menu(ui, rect, draft, hidden, traits, plan_toggle, &runtime);
        }
        self.model_picker(ui, model_rect, draft);
        if let Some(rect) = traits_rect {
            self.traits_menu(ui, rect, draft);
        }
        ui.set_opacity(opacity);
    }

    /// The attached images: 64px thumbnails (`h-16 w-16 rounded-lg border
    /// border-border/80 bg-background`) with their remove button.
    /// `question` is the one whose answer has the field, if any.
    pub(crate) fn composer_image_strip(
        &mut self,
        ui: &mut Ui,
        origin: Pos2,
        width: f32,
        question: Option<&Question>,
    ) {
        let per_row = (((width + 8.0) / 72.0).floor() as usize).max(1);
        let mut remove = None;
        let mut preview = None;
        for (index, image) in self.composer_images.iter().enumerate() {
            let cell = Rect::from_min_size(
                origin
                    + Vec2::new(
                        (index % per_row) as f32 * 72.0,
                        (index / per_row) as f32 * 72.0,
                    ),
                Vec2::splat(64.0),
            );
            let radius = CornerRadius::same(8);
            let cell_response = ui
                .interact(
                    cell,
                    ui.id().with(("composer-image", &image.id)),
                    Sense::click(),
                )
                .on_hover_text(format!("Preview {}", image.name));
            widgets::name_button(&cell_response, &format!("Preview {}", image.name));
            if cell_response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
            }
            if cell_response.clicked() {
                preview = Some(index);
            }
            ui.painter().rect_filled(cell, radius, theme::background());
            crate::ui::attachments::paint_cover(
                ui,
                cell.shrink(1.0),
                &format!("composer:{}", image.id),
                &image.preview,
                CornerRadius::same(7),
            );
            ui.painter().rect_stroke(
                cell,
                radius,
                Stroke::new(1.0, theme::alpha(theme::border(), 0.8)),
                StrokeKind::Inside,
            );
            // `variant="media-close" size="icon-xs"` at `right-1 top-1`.
            let close = Rect::from_min_size(
                Pos2::new(cell.right() - 4.0 - 24.0, cell.top() + 4.0),
                Vec2::splat(24.0),
            );
            let response = ui
                .interact(
                    close,
                    ui.id().with(("composer-image-remove", &image.id)),
                    Sense::click(),
                )
                .on_hover_text(format!("Remove {}", image.name));
            widgets::name_button(&response, &format!("Remove {}", image.name));
            let fill = if response.hovered() { 0.8 } else { 0.65 };
            ui.painter().rect(
                close,
                CornerRadius::same(6),
                theme::alpha(Color32::BLACK, fill),
                Stroke::new(1.0, theme::alpha(Color32::WHITE, 0.2)),
                StrokeKind::Outside,
            );
            theme::paint_icon(ui, "x", close, 14.0, Color32::WHITE);
            if response.clicked() {
                remove = Some(index);
            }
        }
        // Pluto: file chips under the images.
        let files_top = origin.y
            + images_block_height(self.composer_images.len(), width)
            + if self.composer_images.is_empty() {
                0.0
            } else {
                8.0
            };
        self.composer_file_chips(ui, Pos2::new(origin.x, files_top), width, question);
        if let Some(index) = remove {
            self.composer_images.remove(index);
        } else if let Some(index) = preview {
            // The full images, decoded from the attachments' bytes.
            let items = self
                .composer_images
                .iter()
                .filter_map(|image| {
                    Some(crate::ui::lightbox::Item {
                        name: image.name.clone(),
                        key: format!("composer:{}", image.id),
                        image: std::sync::Arc::new(crate::ui::attachments::decode(&image.bytes)?),
                        source: None,
                    })
                })
                .collect();
            self.open_lightbox(items, index);
        }
    }

    /// Pluto: the attached files as chips, each with its upload state and
    /// a remove button, then those still being read.
    fn composer_file_chips(
        &mut self,
        ui: &mut Ui,
        origin: Pos2,
        width: f32,
        question: Option<&Question>,
    ) {
        use crate::ui::attachments::{
            FILE_CHIP, file_grid, file_kind, format_size, paint_file_chip, paint_sent_image,
        };
        let being_read = self.files_being_read(question);
        let attached = self.composer_files.len();
        let (per_row, _) = file_grid(attached + being_read.len(), width);
        let place = |index: usize| {
            let across = (index % per_row) as f32 * (FILE_CHIP.x + 8.0);
            let down = (index / per_row) as f32 * (FILE_CHIP.y + 8.0);
            Rect::from_min_size(origin + Vec2::new(across, down), FILE_CHIP)
        };
        let removed = |ui: &mut Ui, chip: Rect, id: &str, name: &str| {
            let close = Rect::from_min_size(
                Pos2::new(chip.right() - 4.0 - 22.0, chip.top() + 4.0),
                Vec2::splat(22.0),
            );
            widgets::icon_button(
                ui,
                close,
                ("composer-file-remove", id),
                "x",
                14.0,
                theme::muted_foreground(),
                &format!("Remove {name}"),
            )
            .clicked()
        };
        let mut remove = None;
        let mut retry = None;
        for (index, file) in self.composer_files.iter().enumerate() {
            let chip = place(index);
            let (detail, color) = match &file.upload {
                None => ("Uploading…".to_owned(), theme::muted_foreground()),
                Some(Err(_)) => (
                    "Upload failed · Retry".to_owned(),
                    theme::error_foreground(),
                ),
                Some(Ok(_)) => (
                    format!("{} · {}", file_kind(&file.name), format_size(file.size)),
                    theme::muted_foreground(),
                ),
            };
            let icon = paint_file_chip(ui, chip, &file.name, &detail, color);
            paint_sent_image(ui, icon, file);
            if let Some(Err(error)) = &file.upload {
                let id = ui.id().with(("composer-file", &file.id));
                let response = ui.interact(chip, id, Sense::click()).on_hover_text(error);
                let label = format!("Upload {} again", file.name);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label)
                });
                crate::ui::settings_parts::show_focus(ui, &response, chip, 12);
                if response.clicked() {
                    retry = Some(file.id.clone());
                }
            }
            if removed(ui, chip, &file.id, &file.name) {
                remove = Some(index);
            }
        }
        // A disk may never answer: the message can then leave without them.
        for (index, (id, name)) in being_read.iter().enumerate() {
            let chip = place(attached + index);
            paint_file_chip(ui, chip, name, "Reading…", theme::muted_foreground());
            if removed(ui, chip, id, name) {
                self.take_back_file(question, ui.ctx(), id);
            }
        }
        if let Some(index) = remove {
            self.remove_file(index);
        } else if let Some(id) = retry {
            self.retry_upload(&id);
        }
    }

    pub(crate) fn running(&self) -> bool {
        self.current_thread().is_some_and(|t| t.is_running())
    }

    /// The Compact chip beside the send button: on, the next send compacts
    /// `tokens` of history first; off, it keeps them. Returns its left edge.
    fn compact_chip(&mut self, ui: &mut Ui, send: Rect, tokens: f64, keep_full: bool) -> f32 {
        let count = crate::ui::context_meter::format_tokens(tokens);
        let label = if keep_full { "Full" } else { "Compact" };
        let font = theme::font(12.0, Weight::Regular);
        let painter = ui.painter();
        let text = painter.layout_no_wrap(label.into(), font.clone(), Color32::WHITE);
        let number = painter.layout_no_wrap(count.clone(), font.clone(), Color32::WHITE);
        let width = 10.0 + 14.0 + 6.0 + text.size().x + 6.0 + number.size().x + 10.0;
        let rect = Rect::from_min_size(
            Pos2::new(send.left() - 8.0 - width, send.top()),
            Vec2::new(width, 32.0),
        );
        let response = ui.interact(rect, ui.id().with("compact-chip"), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Button,
                true,
                !keep_full,
                format!("Compact {count} tokens of history before sending"),
            )
        });
        let hovered = response.hovered();
        let (border, color) = if keep_full {
            (
                theme::border(),
                if hovered {
                    theme::foreground()
                } else {
                    theme::muted_foreground()
                },
            )
        } else {
            (theme::alpha(theme::warning(), 0.4), theme::warning())
        };
        let painter = ui.painter();
        if hovered && !keep_full {
            painter.rect_filled(
                rect,
                CornerRadius::same(16),
                theme::alpha(theme::warning(), 0.08),
            );
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(16),
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let icon = Rect::from_center_size(
            Pos2::new(rect.left() + 17.0, rect.center().y),
            Vec2::splat(14.0),
        );
        theme::paint_icon(ui, "minimize-2", icon, 14.0, color);
        let x = icon.right() + 6.0;
        ui.painter().text(
            Pos2::new(x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font.clone(),
            color,
        );
        ui.painter().text(
            Pos2::new(x + text.size().x + 6.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            &count,
            font,
            color,
        );
        let tip = if keep_full {
            format!("Next send keeps all {count} tokens. Click to compact first")
        } else {
            format!("Next send compacts {count} tokens first. Click to keep full history")
        };
        if response.on_hover_text(tip).clicked()
            && let Some(thread) = self.current_thread()
            && !self.keep_full_history.remove(&thread.id)
        {
            self.keep_full_history.insert(thread.id.clone());
        }
        rect.left()
    }

    /// The primary action (`ComposerPrimaryActions.tsx`): Stop while a turn
    /// runs and the composer is empty, Resume for a stopped thread, else
    /// the send button (queue or steer during a turn, update while a
    /// queued message is edited). `dictated` is a send that waited for the text. Returns the left
    /// edge.
    fn send_actions(
        &mut self,
        ui: &mut Ui,
        right: f32,
        bar_top: f32,
        draft: bool,
        submit: bool,
        dictated: Option<crate::ui::voice::Send>,
    ) -> f32 {
        let send = Rect::from_min_size(Pos2::new(right - 32.0, bar_top - 2.0), Vec2::splat(32.0));
        let editing = !draft && self.editing_queued();
        let has_content = if editing {
            self.queued_edit_sendable()
        } else {
            !self.composer.trim().is_empty()
                || !self.nothing_attached(None)
                || self.dictating_here(draft)
        };
        let running = !draft && self.running();
        if running && !has_content && !editing {
            let response = ui.interact(send, ui.id().with("stop"), Sense::click());
            let fill = if response.hovered() {
                DESTRUCTIVE
            } else {
                theme::alpha(DESTRUCTIVE, 0.9)
            };
            ui.painter().circle_filled(send.center(), 16.0, fill);
            theme::paint_icon(ui, "stop-square", send, 12.0, Color32::WHITE);
            if self.describe_stop(response).clicked() {
                self.interrupt();
            }
            return send.left();
        }
        let resume = !draft && !has_content && !editing && self.can_resume();
        // A queued message can still be changed, unless its thread left or keys wait in it.
        let stopped = self.keys_block().is_some() || self.move_send_block().is_some();
        let blocked = self
            .composer_block(draft)
            .filter(|_| !editing || stopped)
            .map(str::to_owned);
        // `submitStatus`: why the button is off, shown as its tooltip.
        let refused = self.link.lost().is_some_and(|lost| lost.refused);
        let refused = refused.then_some(crate::app::KEY_REFUSED);
        let status = if refused.is_some() {
            refused
        } else if !self.connected() {
            Some(if self.connecting() {
                "Connecting"
            } else {
                "Environment disconnected"
            })
        } else {
            let blocked = blocked.as_deref();
            blocked
                .or_else(|| self.waited_layout().filter(|_| draft))
                .or_else(|| self.worktree_send_block())
                .or_else(|| self.clone_send_block())
        };
        let can_send = (has_content || resume) && status.is_none();
        // `compactBeforeSendTokens`: a stale Claude session offers to compact
        // first; the chip turns that off for the next send.
        // A fresh session has no history to compact, and steers nothing.
        let fresh = !draft && self.fresh_session_armed();
        let compact = self
            .resume_compaction_tokens()
            .filter(|_| !resume && !editing && !draft && !fresh);
        let keep_full = self
            .current_thread()
            .is_some_and(|t| self.keep_full_history.contains(&t.id));
        let compacts = compact.is_some() && !keep_full;
        let mut left = send.left();
        if let Some(tokens) = compact {
            left = self.compact_chip(ui, send, tokens, keep_full);
        }
        let response = ui.interact(
            send,
            ui.id().with("send"),
            if can_send {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let approvals = if draft || editing {
            Vec::new()
        } else {
            self.shown_approvals()
        };
        let seen = approvals.is_empty() || self.requests_ready.message;
        let opacity = if can_send && seen { 1.0 } else { 0.64 };
        // A circle; Pluto stock fills it with its gradient, and the arrow takes
        // the accent's text color (white on the stock palette, dark on a
        // white accent).
        let arrow = crate::ui::backdrop::fill_action(
            ui,
            Rect::from_center_size(send.center(), Vec2::splat(32.0)),
            CornerRadius::same(16),
            response.hovered() && can_send && seen,
            opacity,
        );
        // `resolveComposerDispatchMode`: Ctrl flips the follow-up behavior.
        let follow_up = self.follow_up(draft);
        let alternate = if follow_up == "queue" {
            "steer"
        } else {
            "queue"
        };
        let redirects = Self::redirect_words(&approvals);
        let queuing = running
            && !editing
            && (fresh || (follow_up == "queue") != ui.input(|i| i.modifiers.command));
        let (icon, label) = if resume {
            ("play-fill", "Resume thread")
        } else if editing {
            ("check", "Update queued message")
        } else if compacts {
            ("send-arrow", "Compact and send")
        } else if approvals.first().is_some_and(|a| a.supports_feedback) {
            ("corner-up-right", "Send feedback")
        } else if queuing {
            ("list-plus", "Queue message")
        } else if running {
            ("corner-up-right", "Steer message")
        } else {
            ("send-arrow", "Submit message")
        };
        let size = if icon == "send-arrow" { 14.0 } else { 16.0 };
        theme::paint_icon(ui, icon, send, size, arrow);
        let tooltip = if let Some(status) = status {
            status.to_owned()
        } else if let Some(tokens) = compact.filter(|_| compacts) {
            format!(
                "Summarize {} tokens of history, then send",
                crate::ui::context_meter::format_tokens(tokens)
            )
        } else if let Some(words) = redirects {
            words
        } else if running && !editing && !fresh {
            let shortcut = crate::ui::shortcuts::effective_shortcut_label(
                &self.state.config["keybindings"],
                "composer.sendAlternate",
                &[("composerFocus", true), ("turnRunning", true)],
            )
            .map(|label| format!(" or {label}"))
            .unwrap_or_default();
            format!("Click to {follow_up}, Ctrl/⌘-click{shortcut} to {alternate}")
        } else {
            label.to_owned()
        };
        let response = response.on_hover_text(tooltip);
        if resume {
            if response.clicked() {
                self.resume_thread();
            }
        } else if (response.clicked() || submit) && can_send && !seen {
            // The press is dropped, and the message stays.
        } else if (response.clicked() || submit || dictated.is_some()) && can_send {
            // The keys that were held when it was sent, not those of this frame.
            let alternate = match dictated {
                Some(sent) => {
                    self.send_intent = sent.intent;
                    sent.alternate
                }
                None => ui.input(|i| i.modifiers.command),
            };
            if self.send_once_dictated(draft, alternate) {
                // It goes once what is being said is written.
            } else if editing {
                self.save_queued_edit(ui.ctx());
            } else {
                self.submit_message(draft, alternate);
            }
        } else if dictated.is_some() {
            let why = status.unwrap_or("Send it when you are ready.").to_owned();
            self.dictation_not_sent(why);
        } else if let Some(reason) = refused
            .map(str::to_owned)
            .or(blocked)
            .filter(|_| submit && has_content)
        {
            // The prompt hides the reason, and the button's tooltip is out of the keyboard's reach.
            self.notify(crate::ui::toasts::Kind::Warning, reason);
        }
        left
    }

    /// Stop (while a turn runs), Previous, Next / Submit for a pending
    /// question. Returns the left edge.
    pub(crate) fn question_actions(
        &mut self,
        ui: &mut Ui,
        right: f32,
        bar_top: f32,
        input: &PendingUserInput,
        thread_id: &str,
        submit: bool,
    ) -> f32 {
        let responding = self.responding.contains(&input.request_id) || !input.resumable;
        let last = self.question_index + 1 >= input.questions.len();
        let label = if responding {
            "Submitting..."
        } else if last {
            "Submit"
        } else {
            "Next"
        };
        let enabled = !responding && self.question_can_advance(input);
        let ready = self.requests_ready.composer;
        let label_font = font(14.0, Weight::Medium);
        let width = (widgets::text_width(ui, label, label_font.clone()) + 24.0).ceil();
        let pill = Rect::from_min_size(Pos2::new(right - width, bar_top), Vec2::new(width, 28.0));
        let response = ui.interact(
            pill,
            ui.id().with("question-next"),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let fill = if response.hovered() && enabled && ready {
            message_action_hover()
        } else {
            theme::primary()
        };
        let opacity = if enabled && ready { 1.0 } else { 0.64 };
        ui.painter()
            .rect_filled(pill, CornerRadius::same(14), theme::alpha(fill, opacity));
        widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(pill.left() + 12.0, pill.top()), pill.max),
            label,
            label_font,
            theme::alpha(theme::primary_foreground(), opacity),
        );
        widgets::name_button(&response, label);
        request_wait::tell_ready(&response, enabled && ready);
        if (response.clicked() || submit) && enabled {
            if ready {
                self.advance_question(input, thread_id);
            }
        } else if let Some(reason) = self.answer_keys_block(input).filter(|_| !responding) {
            if submit {
                self.notify(crate::ui::toasts::Kind::Warning, reason);
            }
            response.on_hover_text(reason);
        }
        let mut left = pill.left();
        if self.question_index > 0 {
            let previous =
                Rect::from_min_size(Pos2::new(left - 8.0 - 28.0, bar_top), Vec2::splat(28.0));
            let response = widgets::outline_button(
                ui,
                previous,
                "question-previous",
                None,
                "",
                CornerRadius::same(8),
            );
            widgets::name_button(&response, "Previous question");
            theme::paint_icon(ui, "chevron-left", previous, 14.0, theme::foreground());
            if response.on_hover_text("Previous question").clicked() && !responding {
                self.previous_question();
            }
            left = previous.left();
        }
        if self.running() {
            let stop =
                Rect::from_min_size(Pos2::new(left - 8.0 - 28.0, bar_top), Vec2::splat(28.0));
            let response = ui.interact(stop, ui.id().with("question-stop"), Sense::click());
            let fill = if response.hovered() {
                DESTRUCTIVE
            } else {
                theme::alpha(DESTRUCTIVE, 0.9)
            };
            ui.painter().circle_filled(stop.center(), 14.0, fill);
            theme::paint_icon(ui, "stop-square", stop, 12.0, Color32::WHITE);
            if self.describe_stop(response).clicked() {
                self.interrupt();
            }
            left = stop.left();
        }
        left
    }

    /// `interruptThreadTurn`: stops the active run and holds the queue
    /// behind it; one that ignored a Stop is force stopped, once confirmed.
    /// Settled runs' background work and pull request watches are not
    /// stopped from here yet.
    pub(crate) fn interrupt(&mut self) {
        let Some(thread) = self.current_thread() else {
            return;
        };
        if self.ask_force_stop() {
            return;
        }
        let run = self
            .current_detail()
            .and_then(|d| crate::ui::queue::active_run(&d).map(|r| r.id.clone()))
            .or_else(|| {
                thread
                    .runtime
                    .as_ref()
                    .and_then(|r| r.active_run_id.clone())
            });
        let Some(run) = run else {
            return;
        };
        let mut command = crate::model::command("run.interrupt", &thread.id);
        command["runId"] = json!(run);
        command["holdQueue"] = json!(true);
        self.dispatch(command);
    }

    fn separator(&self, ui: &Ui, x: f32, bar_top: f32) {
        ui.painter().rect_filled(
            Rect::from_min_size(Pos2::new(x, bar_top + 6.0), Vec2::new(1.0, 16.0)),
            0.0,
            theme::border(),
        );
    }

    /// Ghost picker button: optional 16px icon, 14px medium label, chevron.
    /// With `max_width` the label truncates to fit it.
    #[allow(clippy::too_many_arguments)]
    fn picker(
        &mut self,
        ui: &mut Ui,
        x: f32,
        top: f32,
        icon: Option<&str>,
        label: &str,
        id: &str,
        max_width: Option<f32>,
    ) -> Rect {
        let label_font = font(14.0, Weight::Medium);
        let natural_label = widgets::text_width(ui, label, label_font.clone());
        let natural = picker_width(icon.is_some(), natural_label);
        let width = max_width.map_or(natural, |max| max.min(natural));
        let label_width = (natural_label - (natural - width)).max(0.0);
        let rect = Rect::from_min_size(Pos2::new(x, top), Vec2::new(width, 28.0));
        let response = ui.interact(rect, ui.id().with(id), Sense::click());
        let open = self.open_menu.as_deref() == Some(id);
        if response.hovered() || open {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), theme::accent());
        }
        let color = if response.hovered() {
            theme::foreground()
        } else {
            theme::muted_foreground()
        };
        let mut cx = x + 11.0;
        if let Some(icon) = icon {
            // Brand glyphs keep their own color (Claude's orange).
            let tint = match icon {
                "claude" => Color32::from_rgb(0xd9, 0x77, 0x57),
                _ => color,
            };
            theme::paint_icon(
                ui,
                icon,
                Rect::from_min_size(Pos2::new(cx, top + 6.0), Vec2::splat(16.0)),
                16.0,
                tint,
            );
            cx += 22.0;
        }
        widgets::text_in(
            ui,
            Rect::from_min_size(Pos2::new(cx, top), Vec2::new(label_width, 28.0)),
            label,
            label_font,
            color,
        );
        theme::paint_icon(
            ui,
            "chevron-down",
            Rect::from_min_size(
                Pos2::new(cx + label_width + 4.0, top + 7.0),
                Vec2::splat(14.0),
            ),
            14.0,
            color,
        );
        if response.clicked() {
            self.open_menu = if self.open_menu.as_deref() == Some(id) {
                None
            } else {
                Some(id.to_owned())
            };
        }
        rect
    }

    /// A picker showing its icon only (`data-composer-block-icon-only`),
    /// its label as the tooltip; the "…" trigger has no chevron.
    fn icon_picker(
        &mut self,
        ui: &mut Ui,
        x: f32,
        top: f32,
        icon: &str,
        label: &str,
        id: &str,
    ) -> Rect {
        let chevron = icon != "ellipsis";
        let width = if chevron {
            ICON_PICKER
        } else {
            OVERFLOW_TRIGGER
        };
        let rect = Rect::from_min_size(Pos2::new(x, top), Vec2::new(width, 28.0));
        let response = ui
            .interact(rect, ui.id().with(id), Sense::click())
            .on_hover_text(label);
        let open = self.open_menu.as_deref() == Some(id);
        if response.hovered() || open {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), theme::accent());
        }
        let color = if response.hovered() {
            theme::foreground()
        } else {
            theme::muted_foreground()
        };
        theme::paint_icon(
            ui,
            icon,
            Rect::from_min_size(Pos2::new(x + 11.0, top + 6.0), Vec2::splat(16.0)),
            16.0,
            color,
        );
        if chevron {
            theme::paint_icon(
                ui,
                "chevron-down",
                Rect::from_min_size(Pos2::new(x + 31.0, top + 7.0), Vec2::splat(14.0)),
                14.0,
                color,
            );
        }
        if response.clicked() {
            self.open_menu = if open { None } else { Some(id.to_owned()) };
        }
        rect
    }

    /// `CompactComposerControlsMenu`: the Mode (with plan mode) and Access
    /// choices of the controls that no longer fit.
    #[allow(clippy::too_many_arguments)]
    fn composer_overflow_menu(
        &mut self,
        ui: &mut Ui,
        anchor: Rect,
        draft: bool,
        hidden: &[Block],
        traits: &str,
        plan_toggle: bool,
        runtime: &str,
    ) {
        use crate::ui::pickers::RUNTIME_MODES;
        use crate::ui::widgets::{MenuEntry, MenuItem};
        #[derive(Clone, Copy)]
        enum Pick {
            Traits,
            Interaction(&'static str),
            Runtime(&'static str),
            Research,
            Image,
        }
        let plan = self.composer_interaction_mode(draft) == "plan";
        // What each entry does; None for a title and a separator.
        let mut picks: Vec<Option<Pick>> = Vec::new();
        let mut entries = Vec::new();
        let ticked = |label, on| {
            MenuEntry::Item(MenuItem {
                checked: Some(on),
                ..MenuItem::new(label)
            })
        };
        for block in hidden {
            if !entries.is_empty() && *block == Block::Mode {
                entries.push(MenuEntry::Separator);
                picks.push(None);
            }
            match block {
                Block::Traits => {
                    entries.push(MenuEntry::Item(MenuItem {
                        icon: Some("brain"),
                        ..MenuItem::new(traits)
                    }));
                    picks.push(Some(Pick::Traits));
                }
                Block::Mode => {
                    if plan_toggle {
                        entries.push(MenuEntry::Header("Mode"));
                        entries.push(ticked("Chat", !plan));
                        entries.push(ticked("Plan", plan));
                        entries.push(MenuEntry::Separator);
                        picks.extend([
                            None,
                            Some(Pick::Interaction("default")),
                            Some(Pick::Interaction("plan")),
                            None,
                        ]);
                    }
                    entries.push(MenuEntry::Header("Access"));
                    picks.push(None);
                    for (mode, label, _, _) in RUNTIME_MODES {
                        entries.push(ticked(label, mode == runtime));
                        picks.push(Some(Pick::Runtime(mode)));
                    }
                }
                Block::Research => {
                    entries.push(ticked("Research", self.chat_mode.research));
                    picks.push(Some(Pick::Research));
                }
                Block::Image => {
                    entries.push(MenuEntry::Item(MenuItem {
                        checked: Some(self.chat_mode.image),
                        disabled: self.image_model().is_none() && !self.chat_mode.image,
                        ..MenuItem::new("Image")
                    }));
                    picks.push(Some(Pick::Image));
                }
            }
        }
        let Some(index) = widgets::menu(
            ui,
            &mut self.open_menu,
            "composer-overflow",
            anchor,
            true,
            &entries,
        ) else {
            return;
        };
        let key = self.composer_key(draft);
        match picks[index] {
            Some(Pick::Traits) => self.open_menu = Some("traits-picker".to_owned()),
            Some(Pick::Interaction(mode)) => {
                self.composer_interaction.insert(key, mode.to_owned());
            }
            Some(Pick::Runtime(mode)) => {
                self.composer_runtime.insert(key, mode.to_owned());
            }
            Some(Pick::Research) => self.toggle_research(),
            Some(Pick::Image) => self.toggle_image(),
            None => {}
        }
    }

    /// `resolveNewThreadEnvMode`: the draft's pick, else the project's
    /// override, the project's own default, then the environment's.
    pub(crate) fn draft_env_mode(&self) -> String {
        let Some(project) = self.draft_project() else {
            return "local".into();
        };
        // Each model starts in its own worktree.
        if self.fanout_models(true).is_some() {
            return "worktree".into();
        }
        // A draft in an existing worktree works there (`resolveEffectiveEnvMode`).
        if self.draft_workspace().is_some_and(|w| w.worktree.is_some()) {
            return "local".into();
        }
        if let Some((id, mode)) = &self.draft_env_mode
            && *id == project.id
        {
            return mode.clone();
        }
        let settings = &self.state.config["settings"];
        settings["projectSettingsOverrides"][&project.id]["defaultThreadEnvMode"]
            .as_str()
            .map(str::to_owned)
            .or(project.default_thread_env_mode.clone())
            .or_else(|| settings["defaultThreadEnvMode"].as_str().map(str::to_owned))
            .filter(|mode| mode == "worktree")
            .unwrap_or_else(|| "local".into())
    }

    /// The checked-out branch the workspace status reports (`refName`).
    pub(crate) fn workspace_branch(&self) -> Option<String> {
        let cwd = self.workspace_cwd()?;
        self.vcs
            .as_ref()
            .filter(|(c, _)| *c == cwd)
            .and_then(|(_, status)| status["refName"].as_str().map(str::to_owned))
    }

    fn checkout_strip(&mut self, ui: &mut Ui, rect: Rect, draft: bool) {
        let muted = if draft {
            theme::muted_foreground()
        } else {
            theme::alpha(theme::muted_foreground(), 0.7)
        };
        // `BranchToolbarEnvModeSelector`: a draft picks where it starts.
        let worktree = draft && self.draft_env_mode() == "worktree";
        let in_worktree = if draft {
            self.draft_workspace().is_some_and(|w| w.worktree.is_some())
        } else {
            self.current_thread()
                .is_some_and(|t| t.worktree_path.is_some())
        };
        // `resolveCurrentWorkspaceLabel`, `resolveLockedWorkspaceLabel`.
        let (icon, label) = match (worktree, draft, in_worktree) {
            (true, _, _) => ("folder-git-2", "New worktree"),
            (_, true, true) => ("folder-git", "Current worktree"),
            (_, true, false) => ("folder", "Current checkout"),
            (_, false, true) => ("folder-git", "Worktree"),
            (_, false, false) => ("folder", "Local checkout"),
        };
        let left = rect.left() + 4.0;
        let label_font = font(12.0, Weight::Regular);
        // In the place of the controls: they are for the next message, not the one on its way.
        if let Some(words) = self.waited_layout().filter(|_| draft) {
            let line = Rect::from_min_max(
                Pos2::new(left + 8.0, rect.top() + 4.0),
                Pos2::new(rect.right() - 8.0, rect.top() + 28.0),
            );
            let id = ui.id().with("composer-waits");
            crate::ui::settings_parts::told(ui, line, id, words, label_font, muted, None);
            return;
        }
        theme::paint_icon(
            ui,
            icon,
            Rect::from_min_size(Pos2::new(left + 8.0, rect.top() + 10.0), Vec2::splat(12.0)),
            12.0,
            muted,
        );
        let width = widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(left + 24.0, rect.top() + 4.0),
                Pos2::new(rect.center().x, rect.top() + 28.0),
            ),
            label,
            label_font.clone(),
            muted,
        );
        if draft {
            theme::paint_icon(
                ui,
                "chevron-down",
                Rect::from_min_size(
                    Pos2::new(left + 28.0 + width, rect.top() + 10.0),
                    Vec2::splat(12.0),
                ),
                12.0,
                theme::alpha(muted, 0.5),
            );
            let control = Rect::from_min_max(
                Pos2::new(left + 1.0, rect.top() + 4.0),
                Pos2::new(left + 28.0 + width + 14.0, rect.top() + 28.0),
            );
            let response = ui
                .interact(control, ui.id().with("composer-workspace"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(label);
            if response.clicked() {
                self.open_menu = Some("composer-workspace".into());
            }
            self.workspace_menu(ui, control, worktree, in_worktree);
        }
        let right = rect.right() - 8.0;
        // Its branch can be changed there: never that of a repository around it.
        let is_repo = self.own_folder_is_repo();
        if worktree {
            let end = if is_repo {
                self.branch_control_left(ui, right, draft)
            } else {
                right
            };
            let from = left + 28.0 + width + 14.0 + 4.0;
            let from = self.repositories_control(ui, rect.top(), (from, end - 4.0));
            if !is_repo {
                self.plain_base_told(ui, rect.top(), (from + 8.0, right));
            }
        }
        if is_repo {
            self.branch_control(ui, rect.top(), right, draft);
        }
    }

    fn workspace_menu(&mut self, ui: &mut Ui, anchor: Rect, worktree: bool, in_worktree: bool) {
        use crate::ui::widgets::{MenuEntry, MenuItem};
        if self.open_menu.as_deref() != Some("composer-workspace") {
            return;
        }
        let current = self.draft_workspace().and_then(|w| w.worktree.clone());
        let previous = self.draft_project().and_then(|project| {
            crate::ui::branch_picker::previous_worktree(
                &self.state.threads,
                &project.id,
                current.as_deref(),
            )
        });
        // `resolvePreviousWorktreeLabel`.
        let previous_label = previous.as_ref().map(|(branch, _)| match branch {
            Some(branch) => format!("Previous worktree ({branch})"),
            None => "Previous worktree".to_owned(),
        });
        let mut entries = vec![
            MenuEntry::Item(MenuItem {
                icon: Some(if in_worktree { "folder-git" } else { "folder" }),
                selected: !worktree,
                ..MenuItem::new(if in_worktree {
                    "Current worktree"
                } else {
                    "Current checkout"
                })
            }),
            MenuEntry::Item(MenuItem {
                icon: Some("folder-git-2"),
                selected: worktree,
                ..MenuItem::new("New worktree")
            }),
        ];
        if let Some(label) = &previous_label {
            entries.push(MenuEntry::Item(MenuItem {
                icon: Some("folder-git"),
                ..MenuItem::new(label)
            }));
        }
        let Some(index) = widgets::menu(
            ui,
            &mut self.open_menu,
            "composer-workspace",
            anchor,
            true,
            &entries,
        ) else {
            return;
        };
        match (index, previous) {
            (2, Some((branch, path))) => self.use_previous_worktree(branch, path),
            (1, _) => self.set_draft_mode("worktree"),
            _ => self.set_draft_mode("local"),
        }
    }

    pub(crate) fn providers(&self) -> &[Value] {
        self.state.config["providers"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The driver whose mark shows for `instance_id`: Ollama's for its
    /// OpenCode companion. A retired agent's default instance keeps its own
    /// where the server lists it no more.
    pub(crate) fn provider_driver(&self, instance_id: &str) -> Option<String> {
        let provider = self
            .providers()
            .iter()
            .find(|p| p["instanceId"] == instance_id);
        let Some(provider) = provider else {
            return RETIRED_DRIVERS
                .contains(&instance_id)
                .then(|| instance_id.to_owned());
        };
        if crate::ui::pickers::is_ollama_companion(self.providers(), provider) {
            return Some("ollama".into());
        }
        provider["driver"].as_str().map(str::to_owned)
    }

    pub(crate) fn model_entry(&self, selection: &ModelSelection) -> Option<Value> {
        self.providers()
            .iter()
            .find(|p| p["instanceId"] == selection.instance_id.as_str())
            .and_then(|p| {
                p["models"]
                    .as_array()?
                    .iter()
                    .find(|m| m["slug"] == selection.model.as_str())
                    .cloned()
            })
    }

    pub(crate) fn model_label(&self, selection: &ModelSelection) -> (String, Option<&'static str>) {
        let label = self
            .model_entry(selection)
            .and_then(|m| {
                m["displayName"]
                    .as_str()
                    .or(m["name"].as_str())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| selection.model.clone());
        let icon = self
            .provider_driver(&selection.instance_id)
            .and_then(|driver| crate::ui::pickers::provider_icon(&driver))
            .map(|(icon, _)| icon);
        (label, icon)
    }

    /// What the button that opens the traits says: the first select trait's choice, or the
    /// trait's own name where the server names no default, so that it can still be chosen.
    pub(crate) fn traits_button_label(&self, selection: &ModelSelection) -> Option<String> {
        self.traits_label(selection).or_else(|| {
            let descriptor = self.first_select_trait(selection)?;
            if descriptor["options"].as_array()?.is_empty() {
                return None;
            }
            let name = descriptor["label"].as_str().or(descriptor["id"].as_str())?;
            Some(name.to_owned())
        })
    }

    fn first_select_trait(&self, selection: &ModelSelection) -> Option<Value> {
        self.model_entry(selection)?["capabilities"]["optionDescriptors"]
            .as_array()?
            .iter()
            .find(|d| d["type"] == "select")
            .cloned()
    }

    /// Label of the first select trait's choice (reasoning effort), like `TraitsPicker`.
    pub(crate) fn traits_label(&self, selection: &ModelSelection) -> Option<String> {
        let descriptor = self.first_select_trait(selection)?;
        let id = descriptor["id"].as_str()?;
        // Options arrive as `[{id, value}]` (the contract) or as an id map.
        let chosen = selection
            .options
            .as_ref()
            .and_then(|o| match o {
                Value::Array(list) => list.iter().find(|e| e["id"] == id).map(|e| &e["value"]),
                _ => o.get(id),
            })
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                crate::ui::pickers::descriptor_default(&descriptor)
                    .as_str()
                    .map(str::to_owned)
            })?;
        descriptor["options"]
            .as_array()?
            .iter()
            .find(|o| o["id"] == chosen.as_str())
            .and_then(|o| o["label"].as_str().map(str::to_owned))
    }

    pub(crate) fn composer_model_selection(&self, draft: bool) -> ModelSelection {
        if let Some(selection) = self.picked_model(draft) {
            return selection.clone();
        }
        if !draft && let Some(thread) = self.current_thread() {
            // Pluto: an image leaves a chat's model as it was (`chat_image`).
            let own = self.model_beside_images(&thread);
            return own.unwrap_or_else(|| thread.model_selection.clone());
        }
        match self.draft_default_model(draft) {
            Some(default) => self.default_or_fallback(default),
            // Without a default, the last model picked (`applyStickyState`).
            None => self.sticky_model(draft).unwrap_or_default(),
        }
    }

    /// The model picked in this composer.
    pub(crate) fn picked_model(&self, draft: bool) -> Option<&ModelSelection> {
        self.composer_selection.get(&self.composer_key(draft))
    }

    /// The model a draft starts on by itself, unless the last one picked decides.
    pub(crate) fn draft_default_model(&self, draft: bool) -> Option<ModelSelection> {
        // A draft starts on its project's default model.
        let settings = match self.draft_project().filter(|_| draft) {
            Some(project) => self.project_default_model(&project),
            None => self.state.config["settings"]["defaultModelSelection"].clone(),
        };
        if let Ok(selection) = serde_json::from_value::<ModelSelection>(settings)
            && !selection.model.is_empty()
            && self.retired_agent(&selection.instance_id).is_none()
        {
            return Some(selection);
        }
        if self.sticky_model(draft).is_some() {
            return None;
        }
        for provider in self.providers() {
            if provider["status"] != "ready" || is_retired(provider) {
                continue;
            }
            let models = provider["models"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if let Some(model) = models
                .iter()
                .find(|m| m["isDefault"] == true)
                .or(models.first())
            {
                return Some(ModelSelection {
                    instance_id: provider["instanceId"].as_str().unwrap_or_default().into(),
                    model: model["slug"].as_str().unwrap_or_default().into(),
                    options: None,
                });
            }
        }
        None
    }

    /// The server reads context records (`capabilities.inlineMessageContext`).
    pub(crate) fn inline_message_context(&self) -> bool {
        self.state.config["environment"]["capabilities"]["inlineMessageContext"] == true
    }

    pub(crate) fn composer_runtime_mode(&self, draft: bool) -> String {
        // Pluto: chats ask before anything that would write or run.
        if self.chat_context(draft) {
            return "approval-required".to_owned();
        }
        if let Some(mode) = self.composer_runtime.get(&self.composer_key(draft)) {
            return mode.clone();
        }
        if !draft && let Some(thread) = self.current_thread() {
            return thread.runtime_mode.clone();
        }
        self.state.config["settings"]["defaultRuntimeMode"]
            .as_str()
            .unwrap_or("full-access")
            .to_owned()
    }

    /// The composer's model selection as sent on the wire.
    pub(crate) fn composer_model_json(&self, draft: bool) -> serde_json::Value {
        let selection = self.composer_model_selection(draft);
        let mut model = json!({"instanceId": selection.instance_id, "model": selection.model});
        if let Some(options) = &selection.options {
            model["options"] = options.clone();
        }
        model
    }

    /// Sends the composer's message; during a turn of an existing thread the
    /// "Queue" follow-up behavior queues it instead (`followUpBehavior`).
    /// Prompt recall (`composerPromptHistory.ts`): ArrowUp on an empty
    /// composer, or from the first row of a recalled prompt, brings back the
    /// open thread's previous prompt; ArrowDown from the last row walks
    /// forward, emptying the composer past the newest. The caret lands at
    /// the end; anywhere else the arrows move it as usual.
    fn recall_prompt(&mut self, ui: &mut Ui, editor_id: egui::Id, wrap: f32) {
        use crate::ui::prompt_history::{self, Direction};
        let pressed = ui.input(|i| {
            if !i.modifiers.is_none() {
                None
            } else if i.key_pressed(Key::ArrowUp) {
                Some((Direction::Backward, Key::ArrowUp))
            } else if i.key_pressed(Key::ArrowDown) {
                Some((Direction::Forward, Key::ArrowDown))
            } else {
                None
            }
        });
        let (Some((direction, key)), Some(thread)) = (pressed, self.current_thread()) else {
            return;
        };
        // A recall belongs to the thread it was made in.
        let position = self
            .prompt_recall
            .as_ref()
            .filter(|(id, _)| *id == thread.id)
            .map(|(_, position)| position.clone());
        if position.is_none() && !self.composer.is_empty() {
            return;
        }
        let collapsed = cite::collapse(&self.composer);
        let chips: Vec<cite::Chip> = collapsed.tokens.iter().map(|(c, _)| c.clone()).collect();
        let galley = cite::composer_galley(ui, &collapsed.display, &chips, wrap);
        let row = egui::TextEdit::load_state(ui.ctx(), editor_id)
            .and_then(|state| state.cursor.char_range())
            .map_or(0, |range| galley.layout_from_cursor(range.primary).row);
        let on_edge = match direction {
            Direction::Backward => row == 0,
            Direction::Forward => row + 1 >= galley.rows.len(),
        };
        if !on_edge {
            return;
        }
        let detail = self.current_detail().unwrap_or_default();
        let entries = prompt_history::entries(
            detail
                .visible
                .iter()
                .filter(|row| row.item.kind == "user_message")
                .map(|row| {
                    (
                        row.item.str("messageId").unwrap_or_default(),
                        "user",
                        row.item.text(),
                    )
                }),
        );
        let Some(step) =
            prompt_history::step(direction, &entries, position.as_ref(), &self.composer)
        else {
            return;
        };
        ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        self.composer = step.prompt;
        self.prompt_recall = step.position.map(|position| (thread.id.clone(), position));
        caret_at_end(ui.ctx(), editor_id, &self.composer);
    }

    /// `composerRequiresModifier`: the Send shortcut setting decides whether a plain Enter sends or
    /// starts a new line.
    pub(crate) fn sends_with_modifier(&self) -> bool {
        let shortcut = self.client_setting("sendShortcut");
        shortcut == "mod-enter"
            || (shortcut == "mod-enter-multiline" && self.composer.contains('\n'))
    }

    /// `resolveComposerDispatchMode`: during a turn the follow-up behavior
    /// decides between queueing and steering; Ctrl or Cmd flips it.
    fn submit_message(&mut self, draft: bool, alternate: bool) {
        let mode = if draft || !self.running() {
            "auto"
        } else {
            let queue = self.follow_up(draft) == "queue";
            if queue != alternate { "queue" } else { "steer" }
        };
        self.send_message(draft, mode);
    }

    /// What a message does during a turn unless Ctrl or Cmd is held: the setting's choice, but the
    /// one that declines the approvals shown redirects the turn that waits for them.
    fn follow_up(&self, draft: bool) -> &'static str {
        let steers = self.client_setting("followUpBehavior").as_str() == Some("steer");
        if steers || !draft && !self.shown_approvals().is_empty() {
            "steer"
        } else {
            "queue"
        }
    }

    pub(crate) fn send_message(&mut self, draft: bool, mode: &str) {
        let text = self.composer.trim().to_owned();
        if text.is_empty() && self.nothing_attached(None) {
            return;
        }
        if let Some(reason) = self.keys_block() {
            self.notify(crate::ui::toasts::Kind::Warning, reason);
            return;
        }
        if self.composer_owner != self.composer_key(draft) {
            // No path leads here (`swap_drafts`): a mistake in the client must
            // not hand one thread's words to another's agent.
            self.notify(
                crate::ui::toasts::Kind::Error,
                "This text was written for another thread, so it was not sent. Copy it to the thread it is for.",
            );
            return;
        }
        // `start_turn` asks it too, once the words have left the composer.
        if let Some(thread) = self.selected.clone().filter(|_| !draft)
            && !self.may_write_to(&thread)
        {
            return;
        }
        self.name_copies();
        if self.waits_for_skill_text(draft) || self.send_aside() || self.send_command(draft) {
            return;
        }
        let approvals = if draft {
            Vec::new()
        } else {
            self.shown_approvals()
        };
        let redirect = self.redirect(&approvals);
        self.typing_guard.idle();
        // Too long for a provider turn: refused here, the text stays.
        if let Some(error) = prompt_length_message(&text) {
            self.prompt_length_error = Some(error);
            return;
        }
        if self.approvals_being_answered(&approvals) {
            return;
        }
        if let Some(approval) = approvals.first().filter(|a| a.supports_feedback) {
            self.send_approval_feedback(approval, &text);
            return;
        }
        // Pluto: files go once uploaded.
        let files = match self.file_attachments() {
            Ok(files) => files,
            Err(reason) => {
                self.notify(crate::ui::toasts::Kind::Warning, reason);
                return;
            }
        };
        let runtime = self.composer_runtime_mode(draft);
        let title = title_seed(&text, &self.composer_images, &self.composer_files);
        // Pluto: an image request goes to Codex (`chat_image`).
        let image = self.image_on(draft);
        let Some(model) = self.question_model(draft, image) else {
            return;
        };
        let interaction = self.composer_interaction_mode(draft);
        let uploads = crate::ui::attachments::upload_payload(&self.composer_images);
        let inline = self.inline_message_context();
        // Pluto: a chat's Research or Image toggle leads the message with its chip.
        let (text, contexts) = if image {
            crate::ui::chat_image::image_message(&text, &self.composer_contexts)
        } else if self.research_on(draft) {
            crate::ui::chat_research::research_message(&text, &self.composer_contexts)
        } else {
            (text, self.composer_contexts.clone())
        };
        let send = if draft {
            let Some(project) = self.draft_project() else {
                if self.chat_mode() {
                    self.chats_not_ready();
                }
                return;
            };
            if let Some(models) = self.fanout_models(true).cloned() {
                self.send_fanout(&project, &models, &text, &title, &contexts, inline, files);
                return;
            }
            // New worktree mode branches off the picked base.
            let new_worktree = match self.worktree_strategy() {
                Ok(strategy) => strategy,
                Err(why) => {
                    self.notify(crate::ui::toasts::Kind::Warning, why);
                    return;
                }
            };
            if new_worktree.is_some() && self.waits_for_layout(&project.id) {
                return;
            }
            // Pluto: the chat space keeps the last chat model as its default,
            // so Chat mode has its own default model. One taken by fallback is no choice.
            let chosen = self.composer_model_json(true);
            if self.is_chats(&project)
                && project.default_model_selection.as_ref() != Some(&chosen)
                && !self.starts_on_fallback()
            {
                self.dispatch(json!({
                    "type": "project.update",
                    "commandId": uuid::Uuid::new_v4().to_string(),
                    "projectId": project.id,
                    "defaultModelSelection": chosen,
                }));
            }
            let thread_id = uuid::Uuid::new_v4().to_string();
            let mut input = launch_input(
                &thread_id,
                &project.id,
                &title,
                &text,
                &model,
                &runtime,
                &interaction,
            );
            crate::ui::composer_context::apply(
                &mut input["initialMessage"],
                &text,
                &contexts,
                inline,
            );
            // Without a new one, an existing worktree or a switched branch is the
            // thread's workspace.
            let workspace = self.draft_workspace().cloned().unwrap_or_default();
            if let Some(strategy) = new_worktree {
                input["workspaceStrategy"] = strategy;
            } else if let Some(path) = workspace.worktree {
                input["workspaceStrategy"] =
                    json!({"type": "existing_worktree", "worktreePath": path});
                if let Some(branch) = self.workspace_branch().or(workspace.branch) {
                    input["workspaceStrategy"]["branch"] = json!(branch);
                }
            } else if let Some(branch) = self.workspace_branch().or(workspace.branch) {
                // `resolveBranchToolbarValue`: the checkout's branch first.
                input["workspaceStrategy"]["branch"] = json!(branch);
            }
            TurnSend {
                thread_id,
                before: Vec::new(),
                message: input,
                launch: true,
                uploads,
                redirect: None,
            }
        } else {
            let Some(thread) = self.current_thread() else {
                return;
            };
            // A stale Claude session compacts first; the message queues
            // behind the `/compact` run, since steering into it is refused.
            // A fresh one has nothing to compact, and never joins a turn.
            let fresh = self.fresh_session_armed();
            let compact = !fresh
                && self.resume_compaction_tokens().is_some()
                && !self.keep_full_history.remove(&thread.id)
                && text.to_lowercase() != "/compact";
            let mut command = message_dispatch(
                &thread.id,
                &text,
                &model,
                if compact || fresh && mode == "steer" {
                    "queue"
                } else {
                    mode
                },
            );
            command["titleSeed"] = json!(title);
            crate::ui::composer_context::apply(&mut command, &text, &contexts, inline);
            let mut before = self.mode_commands(&thread, &runtime, &interaction);
            if compact {
                before.push(message_dispatch(&thread.id, "/compact", &model, "auto"));
            }
            let mut send = TurnSend {
                thread_id: thread.id.clone(),
                before,
                message: command,
                launch: false,
                uploads,
                redirect,
            };
            if fresh {
                self.send_fresh(&mut send);
            }
            send
        };
        let mut send = send;
        send.set_attachments(json!(files));
        let thread_id = send.thread_id.clone();
        if image {
            self.leaves_for_image(&send, draft);
        }
        // The draft waits for the server: refused, it comes back.
        let key = send.send_key();
        let composer = self.composer_key(draft);
        let held = self.take_composer();
        self.hold_sent(key, composer, held);
        // Sending answers a wake as well.
        if !draft
            && let Some(thread) = self.current_thread()
            && let Some(woke) = self.woke_at(&thread)
        {
            self.acknowledge_woke(&thread.id, &woke);
        }
        // The next thread is the one after this one now: a turn that starts moves it in the list.
        let next = (self.send_intent == Some(SendIntent::AndNextThread))
            .then(|| self.next_after(&thread_id, &[], false))
            .flatten();
        self.start_turn(send);
        if !draft {
            self.timeline_view.sent();
        }
        self.chat_mode.research = false;
        self.chat_mode.image = false;
        match (draft, self.send_intent.take()) {
            // Started in the background: a fresh draft in the same
            // project and workspace takes the composer.
            (true, Some(SendIntent::Background)) => {
                let (env, workspace) = (self.draft_env_mode.clone(), self.draft_workspace.clone());
                let project = self.draft_project().map(|p| p.id);
                self.start_draft(project);
                self.draft_env_mode = env;
                self.draft_workspace =
                    workspace.map(|w| crate::ui::branch_picker::DraftWorkspace {
                        worktree: None,
                        ..w
                    });
                self.background_launches.insert(thread_id);
            }
            (true, _) => self.select_thread(Some(thread_id)),
            // Sent, then a new thread in the same project.
            (false, Some(SendIntent::AndNewThread)) => {
                let project = self.current_thread().map(|t| t.project_id.clone());
                self.start_draft(project);
            }
            (false, _) => {
                if let Some(next) = next {
                    self.go_to(next);
                }
            }
        }
    }

    /// `ChatView`'s fan-out: one new thread per model, each in its own
    /// worktree off the draft's base branch, started in the background;
    /// the user stays on the draft, which keeps its models.
    #[allow(clippy::too_many_arguments)]
    fn send_fanout(
        &mut self,
        project: &crate::model::Project,
        models: &[crate::model::ModelSelection],
        text: &str,
        title: &str,
        contexts: &[Value],
        inline: bool,
        files: Vec<Value>,
    ) {
        use crate::ui::toasts::{Kind, Toast};
        if let Some(why) = self.repositories_block(true) {
            self.notify(Kind::Warning, why);
            return;
        }
        let Ok(Some(strategy)) = self.worktree_strategy() else {
            self.toasts.add(
                Toast::new(Kind::Warning, "Choose models and a base branch").description(
                    "Multiple models need a new thread in a Git project. Each gets its own worktree.",
                ),
            );
            return;
        };
        for selection in models {
            let ready = self.providers().iter().any(|p| {
                p["instanceId"] == selection.instance_id.as_str()
                    && p["enabled"] != false
                    && p["status"] == "ready"
                    && p["availability"] != "unavailable"
            });
            if !ready {
                let name = self.model_label(selection).0;
                self.toasts.add(Toast::new(
                    Kind::Error,
                    format!("Provider for {name} is unavailable."),
                ));
                return;
            }
        }
        if self.waits_for_layout(&project.id) {
            return;
        }
        let runtime = self.composer_runtime_mode(true);
        let interaction = self.composer_interaction_mode(true);
        let uploads = crate::ui::attachments::upload_payload(&self.composer_images);
        let composer = self.composer_key(true);
        let held = std::sync::Arc::new(self.take_composer());
        let mut sends = Vec::new();
        for selection in models {
            let thread_id = uuid::Uuid::new_v4().to_string();
            let mut model = json!({"instanceId": selection.instance_id, "model": selection.model});
            if let Some(options) = &selection.options {
                model["options"] = options.clone();
            }
            let mut input = launch_input(
                &thread_id,
                &project.id,
                title,
                text,
                &model,
                &runtime,
                &interaction,
            );
            crate::ui::composer_context::apply(
                &mut input["initialMessage"],
                text,
                contexts,
                inline,
            );
            input["workspaceStrategy"] = strategy.clone();
            let mut send = TurnSend {
                thread_id: thread_id.clone(),
                before: Vec::new(),
                message: input,
                launch: true,
                uploads: uploads.clone(),
                redirect: None,
            };
            send.set_attachments(json!(files));
            // The draft comes back once, for the first launch that is refused or taken back: all
            // hold it before one leaves.
            self.hold_sent(send.send_key(), composer.clone(), held.clone());
            sends.push(send);
        }
        for send in sends {
            self.start_turn(send);
        }
        let count = models.len();
        self.toasts.add(Toast::new(
            Kind::Success,
            format!(
                "Started {count} thread{} in background",
                if count == 1 { "" } else { "s" }
            ),
        ));
    }

    /// `persistThreadSettingsForNextTurn`: the thread takes the composer's
    /// runtime and interaction modes before the message goes.
    pub(crate) fn mode_commands(
        &self,
        thread: &crate::model::Thread,
        runtime: &str,
        interaction: &str,
    ) -> Vec<Value> {
        let mut commands = Vec::new();
        if runtime != thread.runtime_mode {
            let mut command = crate::model::command("thread.runtime-mode.set", &thread.id);
            command["runtimeMode"] = json!(runtime);
            commands.push(command);
        }
        let interaction = if interaction.is_empty() {
            "default"
        } else {
            interaction
        };
        if interaction != thread.interaction_mode {
            let mut command = crate::model::command("thread.interaction-mode.set", &thread.id);
            command["interactionMode"] = json!(interaction);
            commands.push(command);
        }
        commands
    }

    /// Sends a message: persists its images, then declines the approvals that
    /// it answers, then each command it waits on, then the message
    /// (`startThreadTurn`). False when nothing leaves, as the thread left for
    /// another machine, it is being rewound or its agent takes no message
    /// (`may_start_turn_in`), its folder is missing or turns may not start in
    /// this run: what was typed for it stays, or comes back.
    pub(crate) fn start_turn(&mut self, mut send: TurnSend) -> bool {
        if !self.may_leave(&send) {
            return false;
        }
        self.side_chats.follow_first_message(&send);
        if !send.uploads.is_empty() {
            let key = format!("persist:{}", send.message_id());
            let payload = json!({
                "threadId": send.thread_id,
                "messageId": send.message_id(),
                "attachments": std::mem::take(&mut send.uploads),
            });
            self.turn_sends.insert(key.clone(), send);
            self.send_request(key, "assets.persistChatAttachments", payload);
            return true;
        }
        if let Some(redirect) = &mut send.redirect {
            match self.next_decline(&send.thread_id, redirect) {
                Step::Decline(request) => {
                    let command = approval_answer(&send.thread_id, &request, "decline", None);
                    let id = command["commandId"].as_str().unwrap_or_default().to_owned();
                    self.turn_sends.insert(format!("after:{id}"), send);
                    self.dispatch_reply(command, &request);
                    return true;
                }
                Step::Stop(why) => {
                    let given_back = self.give_back(&send.send_key());
                    self.refused(why.into(), given_back);
                    return false;
                }
                Step::Go => send.redirect = None,
            }
        }
        if !send.before.is_empty() {
            let command = send.before.remove(0);
            let id = command["commandId"].as_str().unwrap_or_default().to_owned();
            self.turn_sends.insert(format!("after:{id}"), send);
            self.dispatch(command);
        } else if send.launch {
            let key = format!("launch:{}", send.thread_id);
            self.worktree_layout.launched(&send);
            self.send_request(key, "orchestration.launchThread", send.message);
        } else {
            self.dispatch(send.message);
        }
        true
    }

    /// Whether the message of `send` may leave now. Says why when it may not.
    pub(crate) fn may_leave(&mut self, send: &TurnSend) -> bool {
        if !self.may_send_to(&send.thread_id)
            || !self.may_start_in_folder(&send.thread_id)
            || !self.may_start_turn_in(&send.thread_id, &send.instance_id())
        {
            self.give_back(&send.send_key());
            return false;
        }
        if self.blocks_turn_starts() {
            self.notify(
                crate::ui::toasts::Kind::Warning,
                "Turn starts are blocked in this run",
            );
            return false;
        }
        true
    }

    /// The persisted images of a message on its way, a launch's outcome or a
    /// Force stop's.
    pub(crate) fn turn_send_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if self.force_stop_result(key, result) {
            return true;
        }
        if let Some(thread) = key.strip_prefix("launch:") {
            let project = self.worktree_layout.answered(thread);
            match result {
                Ok(_) => {
                    self.sent_done(key);
                    self.version_taken(key);
                    if self.background_launches.remove(thread) {
                        self.started_in_background(thread);
                    }
                }
                Err(error) if self.version_refused(key, error) => {}
                Err(error) => {
                    let failure = crate::app::not_done("Could not start the thread", error);
                    let unapproved = pluto_core::worktree_layout::refused(error);
                    match project.filter(|_| unapproved) {
                        Some(project) => {
                            let given_back = self.unsend(key, thread);
                            self.offer_layout_review(&project, &failure, given_back);
                        }
                        None => self.refused_send(key, thread, &failure),
                    }
                }
            }
            return true;
        }
        if !key.starts_with("persist:") {
            return false;
        }
        let Some(mut send) = self.turn_sends.remove(key) else {
            return true;
        };
        match result {
            Ok(value) => {
                send.set_attachments(value["attachments"].clone());
                self.start_turn(send);
            }
            Err(error) => {
                let (key, thread) = (send.send_key(), send.thread_id.clone());
                self.refused_send(
                    &key,
                    &thread,
                    &format!("Could not upload the images: {error}"),
                );
            }
        }
        true
    }

    /// Says that `thread` started, which nothing on screen shows.
    pub(crate) fn started_in_background(&mut self, thread: &str) {
        let mut toast = crate::ui::toasts::Toast::new(
            crate::ui::toasts::Kind::Success,
            "Started in background",
        );
        toast.action = Some((
            "Open".into(),
            crate::ui::toasts::Action::OpenThread(thread.to_owned()),
        ));
        self.toasts.add(toast);
    }

    /// A message that did not go comes back to its composer, and says why.
    fn refused_send(&mut self, key: &str, thread: &str, error: &str) {
        let given_back = self.unsend(key, thread);
        self.refused(error.to_owned(), given_back);
    }

    /// A message that did not go: a new thread that will not exist leaves
    /// for the draft, and the text comes back to its composer. Whether it held one.
    pub(crate) fn unsend(&mut self, key: &str, thread: &str) -> bool {
        if !key.starts_with("launch:") {
            return self.give_back(key);
        }
        if self.selected.as_deref() == Some(thread) {
            self.select_thread(None);
        }
        self.give_back_launch(key, thread)
    }

    /// A command a message waited on was received: the message goes on, or
    /// stops with the command's failure.
    /// Returns whether a message waiting on it came back to its composer.
    pub(crate) fn turn_command_done(&mut self, command_id: &str, ok: bool) -> bool {
        self.resume_queue_after(command_id, ok);
        if ok {
            self.fresh_session_started(command_id);
        }
        let Some(send) = self.turn_sends.remove(&format!("after:{command_id}")) else {
            return false;
        };
        if ok {
            let key = send.send_key();
            if !self.start_turn(send) {
                // Said already.
                self.version_unsent(&key);
            }
            return false;
        }
        // The mode change before it failed: the message stays here.
        self.give_back(&send.send_key())
    }
}

/// `PROVIDER_SEND_TURN_MAX_INPUT_CHARS`, in UTF-16 units like upstream.
pub(crate) const MAX_PROMPT_CHARS: usize = 120_000;

/// `composerSubmission`'s alert for a prompt over the limit.
pub(crate) fn prompt_length_message(prompt: &str) -> Option<String> {
    let length = crate::ui::citations::utf16_len(prompt.trim());
    let excess = length.checked_sub(MAX_PROMPT_CHARS).filter(|e| *e > 0)?;
    let group = |n: usize| {
        let digits = n.to_string();
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        out
    };
    Some(format!(
        "Prompt is {} {} over the {}-character limit. Shorten or split it before sending.",
        group(excess),
        if excess == 1 {
            "character"
        } else {
            "characters"
        },
        group(MAX_PROMPT_CHARS)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A thread is named by what its first message reads, not by how a link is written.
    #[test]
    fn a_title_reads_the_names_of_the_files() {
        let link = crate::ui::command_menu::file_link("src/my_[id].rs");
        let prompt = format!("  fix {link} as [Terminal 1](t3-context://v1/terminal/t1) says ");
        assert_eq!(
            title_seed(&prompt, &[], &[]),
            "fix my_[id].rs as Terminal 1 says"
        );
    }

    #[test]
    fn footer_controls_drop_labels_then_overflow_then_truncate() {
        // Model 150, traits (80 → 60), mode (130 → 61), "…" 43.
        let blocks = [(80.0, 60.0), (130.0, 61.0)];
        let fit = |room| fit_controls(150.0, &blocks, 43.0, room);
        assert_eq!(fit(400.0).icon_only, 0);
        assert_eq!(fit(340.0).icon_only, 1);
        assert_eq!(fit(290.0).icon_only, 2);
        assert_eq!(fit(290.0).hidden, 0);
        let hidden = fit(260.0);
        assert!(hidden.hidden == 1 && !hidden.model_shrunk);
        let shrunk = fit(210.0);
        assert!(shrunk.hidden == 1 && shrunk.model_shrunk);
        assert_eq!(shrunk.model_width, 210.0 - 60.0 - 43.0);
        // The model at its narrowest would push them out: the traits go too.
        let bare = fit(MODEL_MIN + 60.0 + 42.0);
        assert!(bare.hidden == 2 && bare.model_width <= 150.0);
        assert_eq!(fit(MODEL_MIN + 43.0).model_width, MODEL_MIN);
        assert_eq!(fit(10.0).model_width, MODEL_MIN);
    }
}
