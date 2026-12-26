//! Requests attached above the composer: the approval banner
//! (`ComposerPendingApprovalPanel.tsx`, `ComposerPendingApprovalActions.tsx`)
//! and the question card (`ComposerPendingUserInputPanel.tsx`), drawn on the
//! attached `ComposerBanner` surface.
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use serde_json::json;

use crate::app::App;
use crate::protocol::NO_RECEIPT;
use crate::requests::{self, ApprovalOption, PendingApproval, PendingUserInput, Question};
use crate::theme::{self, Weight, font};
use crate::ui::request_card::Stack;
use crate::ui::toasts::Kind;
use crate::ui::{in_view, question_previews, request_wait, widgets};
use pluto_core::server_link::REQUEST_ENDED;

pub(crate) use crate::requests::ANSWER_LOST;

/// Banners slide 17px under the composer surface (`--chat-composer-attachment-overlap`).
pub const OVERLAP: f32 = 17.0;
const INSET: f32 = 22.0; // --chat-composer-drawer-inset
fn warning() -> Color32 {
    theme::warning()
}
fn warning_surface() -> Color32 {
    theme::mix(theme::background(), theme::warning(), 0.1)
}
fn warning_outline() -> Color32 {
    theme::mix(theme::background(), theme::warning(), 0.35)
}
fn neutral_surface() -> Color32 {
    theme::shade(16)
}
fn neutral_outline() -> Color32 {
    theme::shade(28)
}
/// The scroll limit of a question's body and of an approval's text
/// (`ComposerBanner.Scroll`: `max-h-[min(24rem,40dvh)]`).
fn max_body_height(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().height() * 0.4).min(384.0)
}

/// One option's wrapped label and description (`px-2.5 py-2`, the text
/// column beside the shortcut slot) and its row height, then the room that
/// what choosing it would give takes under the row.
struct OptionLayout {
    label: std::sync::Arc<egui::Galley>,
    description: Option<std::sync::Arc<egui::Galley>>,
    height: f32,
    preview: f32,
}

impl OptionLayout {
    fn height_with_preview(&self) -> f32 {
        self.height + self.preview
    }
}

fn option_layouts(ui: &Ui, request_id: &str, question: &Question, width: f32) -> Vec<OptionLayout> {
    // `Alt+1` is wider than the check mark and the digit alone.
    let slot = if question.allow_custom_answer {
        30.0
    } else {
        20.0
    };
    let text_width = width - 10.0 - 8.0 - slot - 10.0;
    question
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            let label = widgets::galley(
                ui,
                &option.label,
                font(14.0, Weight::Medium),
                theme::foreground(),
                20.0,
                text_width,
            );
            let description = option
                .description
                .as_ref()
                .filter(|d| **d != option.label)
                .map(|d| {
                    widgets::galley(
                        ui,
                        d,
                        font(11.0, Weight::Regular),
                        theme::secondary_label(),
                        16.0,
                        text_width,
                    )
                });
            let height =
                8.0 + label.size().y + description.as_ref().map_or(0.0, |d| 2.0 + d.size().y) + 8.0;
            let choice = question_previews::choice(request_id, question, index);
            let preview = match option.preview {
                Some(_) => question_previews::height(ui, choice),
                None => 0.0,
            };
            OptionLayout {
                label,
                description,
                height,
                preview,
            }
        })
        .collect()
}

/// How a number key picks an option (`ComposerPendingUserInputPanel`).
#[derive(Clone, Copy, PartialEq)]
enum OptionKeys {
    /// Nothing has the keyboard: the digit alone.
    Digit,
    /// The answer's field has it, where a digit types: Alt and the digit.
    AltDigit,
}

/// Which of the `options` a number key pressed this frame picks. The key and
/// the character it types are taken, so that nothing drawn after reads them
/// too; held down, it is one press.
fn take_option_key(ui: &Ui, options: usize, keys: OptionKeys) -> Option<usize> {
    const DIGITS: [egui::Key; 9] = [
        egui::Key::Num1,
        egui::Key::Num2,
        egui::Key::Num3,
        egui::Key::Num4,
        egui::Key::Num5,
        egui::Key::Num6,
        egui::Key::Num7,
        egui::Key::Num8,
        egui::Key::Num9,
    ];
    let mut picked = None;
    let mut typed = false;
    ui.input_mut(|input| {
        input.events.retain(|event| {
            // Its character comes right after the key.
            if std::mem::take(&mut typed) && matches!(event, egui::Event::Text(_)) {
                return false;
            }
            let egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat,
                modifiers,
            } = event
            else {
                return true;
            };
            let (key, held) = match keys {
                // Shift types the digits on some layouts.
                OptionKeys::Digit => (*key, !modifiers.alt),
                // Where the digits need Shift, the key's place tells.
                OptionKeys::AltDigit => (
                    physical_key.unwrap_or(*key),
                    modifiers.alt && !modifiers.shift,
                ),
            };
            let held = held && !(modifiers.ctrl || modifiers.command || modifiers.mac_cmd);
            let digit = DIGITS.iter().take(options).position(|digit| *digit == key);
            let Some(index) = digit.filter(|_| held) else {
                return true;
            };
            if !repeat {
                picked = Some(index);
            }
            typed = true;
            false
        });
    });
    picked
}

/// The question body's full height at `width`: the question, the
/// multi-select hint, the options (`mt-2 space-y-0.5`) and `pb-1`.
fn body_height(ui: &Ui, request_id: &str, question: &Question, width: f32) -> f32 {
    let text = widgets::galley(
        ui,
        &question.question,
        font(14.0, Weight::Regular),
        theme::foreground(),
        20.0,
        width,
    );
    let options: f32 = option_layouts(ui, request_id, question, width)
        .iter()
        .map(OptionLayout::height_with_preview)
        .sum::<f32>()
        + 2.0 * question.options.len().saturating_sub(1) as f32;
    text.size().y + if question.multi_select { 20.0 } else { 0.0 } + 8.0 + options + 4.0
}

/// The body's visible height and text width: past the scroll limit the
/// content clears the scrollbar (`pe-2`).
fn body_metrics(ui: &Ui, request_id: &str, question: &Question, width: f32) -> (f32, f32, f32) {
    let max = max_body_height(ui);
    let full = body_height(ui, request_id, question, width);
    if full <= max {
        return (full, full, width);
    }
    let narrow = width - 8.0;
    (max, body_height(ui, request_id, question, narrow), narrow)
}

thread_local! {
    /// The next banner hangs under another attachment (adjacent
    /// `ComposerBanner.Attachment`s share their outline).
    static JOINED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the banners drawn next hang under the queue's banner.
pub(crate) fn join_banners(joined: bool) {
    JOINED.set(joined);
}

fn banner_surface(ui: &Ui, rect: Rect, fill: Color32, outline: Color32) {
    if JOINED.get() {
        // `before:rounded-none before:border-t-0`.
        let stroke = Stroke::new(1.0, outline);
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, fill);
        let (left, right) = (rect.left() + 0.5, rect.right() - 0.5);
        painter.line_segment(
            [Pos2::new(left, rect.top()), Pos2::new(left, rect.bottom())],
            stroke,
        );
        painter.line_segment(
            [
                Pos2::new(right, rect.top()),
                Pos2::new(right, rect.bottom()),
            ],
            stroke,
        );
        return;
    }
    let corners = CornerRadius {
        nw: 16,
        ne: 16,
        sw: 0,
        se: 0,
    };
    ui.painter().rect(
        rect,
        corners,
        fill,
        Stroke::new(1.0, outline),
        StrokeKind::Inside,
    );
}

/// The neutral (`variant="info"`) attached surface, as the plan banner uses.
pub(crate) fn plan_banner_surface(ui: &Ui, rect: Rect) {
    banner_surface(ui, rect, neutral_surface(), neutral_outline());
}

/// The two answers with a button of their own; the others are in the menu.
fn is_primary(option: &ApprovalOption) -> bool {
    option.decision == "decline" || option.decision == "accept"
}

fn approval_button_width(ui: &Ui, option: &ApprovalOption) -> f32 {
    (widgets::text_width(ui, &option.label, font(12.0, Weight::Medium)) + 16.0).ceil()
}

/// The buttons of an approval go on a line of their own, under its text, in a banner narrower than
/// this (`@max-[560px]`).
const APPROVAL_WRAP: f32 = 560.0;

/// The height of an approval's banner `width` wide, whose text shows `visible` of its own, and that
/// of what it holds beside the buttons, or above them.
fn approval_height(width: f32, visible: f32) -> (f32, f32) {
    let content = 16.0 + 4.0 + visible;
    let buttons = if width < APPROVAL_WRAP {
        12.0 + 24.0
    } else {
        0.0
    };
    (12.0 + content + buttons + 12.0 + OVERLAP, content)
}

/// The room an approval's text has beside its icon, and beside its buttons where they are not under
/// it, in a banner `width` wide.
fn approval_text_width(ui: &Ui, approval: &PendingApproval, width: f32) -> f32 {
    if width < APPROVAL_WRAP {
        return (width - 44.0 - 12.0).max(80.0);
    }
    let options = approval.options();
    let menu = if options.iter().all(is_primary) {
        0.0
    } else {
        24.0 + 6.0
    };
    let buttons: f32 = options
        .iter()
        .filter(|option| is_primary(option))
        .map(|option| approval_button_width(ui, option) + 6.0)
        .sum();
    (width - 44.0 - 12.0 - menu - buttons - 8.0).max(80.0)
}

/// Everything an approval says, wrapped, never cut and with nothing unseen:
/// what would run, why the agent asks, and why it asks despite full access.
fn approval_text(ui: &Ui, approval: &PendingApproval, width: f32) -> Stack {
    let regular = font(12.0, Weight::Regular);
    let mono = theme::mono(12.0);
    let muted = theme::muted_foreground();
    let mut text = Stack::exact(width);
    if !approval.resumable {
        let gone = requests::PROVIDER_GONE;
        text.line(ui, gone, regular.clone(), theme::warning_foreground());
        text.y += 4.0;
    }
    if approval.push_hooks.is_empty() {
        let detail = approval.detail.as_deref().unwrap_or(approval.label());
        let detail_font = if approval.request_kind == "mcp-elicitation" {
            regular.clone()
        } else {
            mono
        };
        text.line(ui, detail, detail_font, theme::foreground());
    } else {
        let question = requests::PUSH_HOOKS_QUESTION;
        text.line(ui, question, regular.clone(), theme::foreground());
        text.y += 4.0;
        let mut rows = Vec::new();
        for row in &approval.push_hooks {
            let mut label = row.label.as_str();
            // A configured hook's name sits over its command.
            if let Some(name) = &row.name {
                rows.push((label, name.as_str(), regular.clone()));
                label = "";
            }
            rows.push((label, row.code.as_str(), mono.clone()));
        }
        text.fields(ui, &regular, &rows);
    }
    if let Some(reason) = &approval.reason {
        text.y += 4.0;
        text.line(ui, reason, regular.clone(), muted);
    }
    if let Some(explanation) = approval.full_access_explanation() {
        text.y += 4.0;
        let why = "Why am I being asked this?";
        text.line(ui, why, font(12.0, Weight::Medium), muted);
        text.line(ui, &explanation, regular, muted);
    }
    text
}

/// An approval's text in a banner `width` wide, and the height it shows: past
/// the scroll limit it scrolls, clear of the scrollbar.
fn approval_body(ui: &Ui, approval: &PendingApproval, width: f32) -> (f32, Stack) {
    let max = max_body_height(ui);
    let width = approval_text_width(ui, approval, width);
    let text = approval_text(ui, approval, width);
    if text.y <= max {
        return (text.y, text);
    }
    (max, approval_text(ui, approval, width - 8.0))
}

impl App {
    /// The wheel's move when the pointer is over a request's text that
    /// scrolls, taken so that the timeline drawn first under it leaves it.
    /// The place holds for one frame: a banner drawn again gives it anew, and
    /// where none is drawn, whatever the reason, the wheel is the timeline's.
    pub(crate) fn take_request_wheel(&mut self, ui: &Ui) -> Vec2 {
        let over = self
            .request_scroll
            .take()
            .is_some_and(|body| ui.rect_contains_pointer(body));
        if over {
            ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta))
        } else {
            Vec2::ZERO
        }
    }

    pub(crate) fn approval_banner_height(
        &self,
        ui: &Ui,
        approval: &PendingApproval,
        width: f32,
    ) -> f32 {
        let width = width - 2.0 * INSET;
        let (visible, _) = approval_body(ui, approval, width);
        approval_height(width, visible).0
    }

    pub(crate) fn question_banner_height(
        &self,
        ui: &Ui,
        input: &PendingUserInput,
        width: f32,
    ) -> f32 {
        let mut height = 4.0 + 24.0;
        if let Some(question) = input.questions.get(self.question_index)
            && self.question_collapsed.as_deref() != Some(question.id.as_str())
        {
            height += body_metrics(ui, &input.request_id, question, width - 2.0 * INSET - 40.0).0;
        }
        height + 4.0 + OVERLAP
    }

    /// Approval banner ending `OVERLAP` px under the top of the composer `surface`.
    pub(crate) fn approval_banner(
        &mut self,
        ui: &mut Ui,
        surface: Rect,
        approval: &PendingApproval,
        count: usize,
        thread_id: &str,
    ) {
        let width = surface.width() - 2.0 * INSET;
        let (visible, text) = approval_body(ui, approval, width);
        let (height, content_height) = approval_height(width, visible);
        let rect = Rect::from_min_max(
            Pos2::new(surface.left() + INSET, surface.top() + OVERLAP - height),
            Pos2::new(surface.right() - INSET, surface.top() + OVERLAP),
        );
        banner_surface(ui, rect, warning_surface(), warning_outline());
        let top = rect.top() + 12.0;
        theme::paint_icon(
            ui,
            "shield",
            Rect::from_min_size(Pos2::new(rect.left() + 16.0, top + 2.0), Vec2::splat(16.0)),
            16.0,
            warning(),
        );
        let content_left = rect.left() + 12.0 + 24.0 + 8.0;

        // Actions: primary decline/accept, the rest behind "…".
        let ready = self.requests_ready.composer;
        let responding = self.responding.contains(&approval.request_id);
        // A provider process that is gone cannot take the answer: the
        // primary buttons wait, the menu (Cancel…) stays.
        let can_respond = approval.resumable;
        let options = approval.options();
        let (primary, more): (Vec<_>, Vec<_>) = options.iter().partition(|o| is_primary(o));
        let wraps = width < APPROVAL_WRAP;
        let button_top = if wraps {
            top + content_height + 12.0
        } else {
            (top + (content_height - 24.0) / 2.0).round()
        };
        let mut x = rect.right() - 12.0;
        let mut decision = None;
        if !more.is_empty() {
            let button = Rect::from_min_size(Pos2::new(x - 24.0, button_top), Vec2::splat(24.0));
            let clicked = request_wait::button(ui, ready, |ui| {
                let corners = CornerRadius::same(8);
                let response =
                    widgets::outline_button(ui, button, "approval-more", None, "", corners);
                widgets::name_button(&response, "More options");
                theme::paint_icon(ui, "ellipsis", button, 14.0, theme::foreground());
                response
            });
            if clicked && !responding {
                self.open_menu = Some("approval-more".into());
            }
            // An option's warning: its icon, and the text on hover.
            let items: Vec<widgets::MenuEntry> = more
                .iter()
                .map(|o| {
                    let mut item = widgets::MenuItem::new(&o.label);
                    // It stays open over the approval that takes the place of its own.
                    item.disabled = !ready;
                    if let Some(warning) = &o.warning {
                        item.icon = Some("triangle-alert");
                        item.tooltip = Some(warning);
                    }
                    widgets::MenuEntry::Item(item)
                })
                .collect();
            let anchor =
                Rect::from_min_max(Pos2::new(button.right() - 200.0, button.top()), button.max);
            if let Some(index) = widgets::menu(
                ui,
                &mut self.open_menu,
                "approval-more",
                anchor,
                true,
                &items,
            ) {
                decision = Some(more[index].decision.clone());
            }
            x = button.left() - 6.0;
        }
        for option in primary.iter().rev() {
            let button_width = approval_button_width(ui, option);
            let button = Rect::from_min_size(
                Pos2::new(x - button_width, button_top),
                Vec2::new(button_width, 24.0),
            );
            let clicked = request_wait::button(ui, ready, |ui| {
                let (id, label) = (("approval", &option.decision), &option.label);
                if option.decision == "accept" {
                    widgets::primary_button(ui, button, id, label, !responding && can_respond)
                } else {
                    widgets::outline_button(ui, button, id, None, label, CornerRadius::same(8))
                }
            });
            if clicked && !responding && can_respond {
                decision = Some(option.decision.clone());
            }
            if let Some(warning) = &option.warning {
                ui.interact(
                    button,
                    ui.id().with(("approval-warning", &option.decision)),
                    Sense::hover(),
                )
                .on_hover_text(warning);
            }
            x = button.left() - 6.0;
        }

        // Label row and detail. Which of the approvals it is stays whole.
        let mut room = if wraps { rect.right() - 12.0 } else { x - 8.0 };
        if count > 1 {
            let counter = format!("1/{count}");
            let counter_width = widgets::text_width(ui, &counter, font(11.0, Weight::Regular));
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(room - counter_width, top),
                    Pos2::new(room, top + 16.0),
                ),
                &counter,
                font(11.0, Weight::Regular),
                theme::muted_foreground(),
            );
            room -= counter_width + 8.0;
        }
        let label = approval.label();
        let label_width = widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(content_left, top), Pos2::new(room, top + 16.0)),
            label,
            font(11.0, Weight::Medium),
            warning(),
        );
        if let Some(app) = &approval.app_name {
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(content_left + label_width + 8.0, top),
                    Pos2::new(room.max(content_left + label_width + 8.0), top + 16.0),
                ),
                app,
                font(11.0, Weight::Regular),
                theme::muted_foreground(),
            );
        }
        let body = Rect::from_min_size(
            Pos2::new(content_left, top + 20.0),
            Vec2::new(approval_text_width(ui, approval, rect.width()), visible),
        );
        self.request_scroll = (text.y > visible).then_some(body);
        let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
        egui::ScrollArea::vertical()
            .id_salt(("approval-body", &approval.request_id))
            .max_height(visible)
            .auto_shrink([false, true])
            .show(&mut body_ui, |ui| {
                let size = Vec2::new(text.width, text.y);
                let (content, _) = ui.allocate_exact_size(size, Sense::hover());
                text.paint(ui, content.min);
            });

        if let Some(decision) = decision {
            let id = &approval.request_id;
            let command = crate::requests::approval_answer(thread_id, id, &decision, None);
            self.dispatch_reply(command, id);
        }
    }

    /// Question card ending `OVERLAP` px under the top of the composer `surface`.
    pub(crate) fn question_banner(
        &mut self,
        ui: &mut Ui,
        surface: Rect,
        input: &PendingUserInput,
        thread_id: &str,
    ) {
        let height = self.question_banner_height(ui, input, surface.width());
        let rect = Rect::from_min_max(
            Pos2::new(surface.left() + INSET, surface.top() + OVERLAP - height),
            Pos2::new(surface.right() - INSET, surface.top() + OVERLAP),
        );
        banner_surface(ui, rect, neutral_surface(), neutral_outline());
        let ready = self.requests_ready.composer;
        // A question the provider can no longer take reads as answered.
        let responding = self.responding.contains(&input.request_id) || !input.resumable;

        // Header row toggles the card.
        let header = Rect::from_min_size(
            rect.min + Vec2::new(4.0, 4.0),
            Vec2::new(rect.width() - 8.0, 24.0),
        );
        let content_left = header.left() + 28.0;
        let mut right = header.right();
        let mut dismissed = false;
        if input.dismissible {
            let dismiss =
                Rect::from_min_size(Pos2::new(right - 24.0, header.top()), Vec2::splat(24.0));
            dismissed = request_wait::button(ui, ready, |ui| {
                let tint = theme::muted_foreground();
                let name = "Dismiss question without answering";
                widgets::icon_button(ui, dismiss, "question-dismiss", "x", 14.0, tint, name)
            });
            right = dismiss.left() - 4.0;
        }
        if dismissed && !responding {
            let mut command = crate::model::command("thread.user-input.dismiss", thread_id);
            command["requestId"] = json!(input.request_id);
            self.dispatch_reply(command, &input.request_id);
        }
        let Some(question) = input.questions.get(self.question_index).cloned() else {
            let notice = if input.dismissible {
                "Pluto cannot read this question. Answer it in T3 Code, or dismiss it."
            } else {
                "Pluto cannot read this question. Answer it in T3 Code, or stop the agent."
            };
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(content_left, header.top()),
                    Pos2::new(right, header.bottom()),
                ),
                notice,
                font(12.0, Weight::Regular),
                theme::muted_foreground(),
            );
            return;
        };
        let collapsed = self.question_collapsed.as_deref() == Some(question.id.as_str());
        let toggle = Rect::from_min_size(Pos2::new(right - 24.0, header.top()), Vec2::splat(24.0));
        theme::paint_icon(
            ui,
            if collapsed {
                "chevron-up"
            } else {
                "chevron-down"
            },
            toggle,
            14.0,
            theme::muted_foreground(),
        );
        right = toggle.left() - 4.0;
        if input.questions.len() > 1 {
            let counter = format!("{}/{}", self.question_index + 1, input.questions.len());
            let counter_width = widgets::text_width(ui, &counter, font(10.0, Weight::Medium));
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(right - counter_width, header.top()),
                    Pos2::new(right, header.bottom()),
                ),
                &counter,
                font(10.0, Weight::Medium),
                theme::muted_foreground(),
            );
            right -= counter_width + 4.0;
        }
        let header_response = ui.interact(
            Rect::from_min_max(header.min, Pos2::new(right, header.bottom())),
            ui.id().with("question-header"),
            Sense::click(),
        );
        let header_width = widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(content_left, header.top()),
                Pos2::new(right, header.bottom()),
            ),
            &question.header,
            font(12.0, Weight::Medium),
            theme::muted_foreground(),
        );
        if collapsed {
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(content_left + header_width + 4.0, header.top()),
                    Pos2::new(right, header.bottom()),
                ),
                &question.question,
                font(12.0, Weight::Regular),
                theme::secondary_label(),
            );
        }
        if header_response.clicked()
            || ui.rect_contains_pointer(toggle) && ui.input(|i| i.pointer.primary_clicked())
        {
            self.question_collapsed = if collapsed {
                None
            } else {
                Some(question.id.clone())
            };
        }

        let mut selected_value = None;
        if !collapsed {
            let full_width = rect.right() - 8.0 - content_left;
            let request_id = input.request_id.as_str();
            let (visible, content_height, body_width) =
                body_metrics(ui, request_id, &question, full_width);
            let body = Rect::from_min_size(
                Pos2::new(content_left, header.bottom()),
                Vec2::new(rect.right() - 4.0 - content_left, visible),
            );
            self.request_scroll = (content_height > visible).then_some(body);
            let draft = self.question_draft(&question);
            let custom_active = !draft.custom.trim().is_empty();
            let layouts = option_layouts(ui, request_id, &question, body_width);
            let keys = self.option_keys(ui, &question).filter(|_| !responding);
            let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
            let shown = egui::ScrollArea::vertical()
                .id_salt(("question-body", &question.id))
                .max_height(visible)
                .auto_shrink([false, true])
                .show(&mut body_ui, |ui| {
                    in_view::follow(ui, |ui| {
                        let (content, _) = ui.allocate_exact_size(
                            Vec2::new(body_width, content_height),
                            Sense::hover(),
                        );
                        let mut y = content.top();
                        let text = widgets::galley(
                            ui,
                            &question.question,
                            font(14.0, Weight::Regular),
                            theme::alpha(theme::foreground(), 0.85),
                            20.0,
                            body_width,
                        );
                        let text_height = text.size().y;
                        ui.painter()
                            .galley(Pos2::new(content_left, y), text, theme::foreground());
                        y += text_height;
                        if let Some(hint) = question.selection_hint() {
                            widgets::text(
                                ui,
                                Pos2::new(content_left, y + 4.0),
                                &hint,
                                font(12.0, Weight::Regular),
                                theme::secondary_label(),
                                16.0,
                            );
                            y += 20.0;
                        }
                        y += 8.0;
                        for (index, (option, layout)) in
                            question.options.iter().zip(layouts).enumerate()
                        {
                            if index > 0 {
                                y += 2.0;
                            }
                            let row = Rect::from_min_size(
                                Pos2::new(content_left, y),
                                Vec2::new(body_width, layout.height),
                            );
                            let response = ui.interact(
                                row,
                                ui.id().with(("question-option", &question.id, index)),
                                if responding {
                                    Sense::hover()
                                } else {
                                    Sense::click()
                                },
                            );
                            let selected = !custom_active && draft.selected.contains(&option.value);
                            let picked = request_wait::button(ui, ready, |ui| {
                                if selected {
                                    ui.painter().rect_filled(
                                        row,
                                        CornerRadius::same(6),
                                        theme::overlay(0.0165),
                                    );
                                } else if response.hovered() {
                                    ui.painter().rect_filled(
                                        row,
                                        CornerRadius::same(6),
                                        theme::overlay(0.009),
                                    );
                                }
                                let color = if selected {
                                    theme::foreground()
                                } else {
                                    theme::alpha(theme::foreground(), 0.85)
                                };
                                let label_height = layout.label.size().y;
                                ui.painter().galley(
                                    Pos2::new(row.left() + 10.0, row.top() + 8.0),
                                    layout.label,
                                    color,
                                );
                                if let Some(description) = layout.description {
                                    ui.painter().galley(
                                        Pos2::new(
                                            row.left() + 10.0,
                                            row.top() + 8.0 + label_height + 2.0,
                                        ),
                                        description,
                                        theme::secondary_label(),
                                    );
                                }
                                let slot = Rect::from_min_size(
                                    Pos2::new(row.right() - 10.0 - 20.0, row.center().y - 10.0),
                                    Vec2::splat(20.0),
                                );
                                if selected {
                                    theme::paint_icon(ui, "check", slot, 14.0, theme::primary());
                                } else if index < 9 {
                                    let shortcut = match keys {
                                        Some(OptionKeys::AltDigit) => format!("Alt+{}", index + 1),
                                        _ => (index + 1).to_string(),
                                    };
                                    let width =
                                        widgets::text_width(ui, &shortcut, theme::mono(10.0));
                                    let left = slot.center().x - width / 2.0;
                                    widgets::text_in(
                                        ui,
                                        Rect::from_min_max(
                                            Pos2::new(left.min(slot.right() - width), slot.top()),
                                            slot.max,
                                        ),
                                        &shortcut,
                                        theme::mono(10.0),
                                        theme::muted_foreground(),
                                    );
                                }
                                widgets::name_switch(&response, selected, &option.label);
                                response
                            });
                            if picked {
                                selected_value = Some(option.value.clone());
                            }
                            y = row.bottom();
                            // Out of the row, as it can hold links: a click on it picks nothing.
                            if let Some(preview) = &option.preview {
                                let choice =
                                    question_previews::choice(request_id, &question, index);
                                let at = Pos2::new(row.left() + 10.0, y);
                                // Beside the scrollbar whether there is one or not: its height is
                                // what tells.
                                let width = full_width - 8.0 - 20.0;
                                y += self.option_preview(ui, choice, preview, at, width);
                            }
                        }
                    })
                });
            in_view::keep_in_place(ui.ctx(), shown.id);
            let picked = keys.and_then(|keys| take_option_key(ui, question.options.len(), keys));
            // A number typed too early is dropped, not written in the prompt.
            if let Some(option) = picked.and_then(|index| question.options.get(index))
                && ready
            {
                selected_value = Some(option.value.clone());
            }
        }

        if let Some(value) = selected_value {
            self.pick_answer(&question, &value);
            // The check mark shows, then the next question after 200 ms.
            if !question.multi_select {
                self.question_advance = Some((question.id.clone(), std::time::Instant::now()));
            }
        }
        if let Some((id, at)) = &self.question_advance {
            if *id != question.id || responding {
                self.question_advance = None;
            } else {
                let left = std::time::Duration::from_millis(200).saturating_sub(at.elapsed());
                if left.is_zero() {
                    self.question_advance = None;
                    self.advance_question(input, thread_id);
                } else {
                    ui.ctx().request_repaint_after(left);
                }
            }
        }
    }

    /// The number keys that are for `question` on this frame, none when another
    /// field, a terminal, a dialog or a menu has the keyboard.
    fn option_keys(&self, ui: &Ui, question: &Question) -> Option<OptionKeys> {
        if self.thread_covered(ui) {
            return None;
        }
        let focused = ui.memory(|memory| memory.focused());
        let answering = focused == self.cite.editor_id && self.cite.holds_answer;
        match focused {
            None => Some(OptionKeys::Digit),
            Some(_) if answering && question.allow_custom_answer => Some(OptionKeys::AltDigit),
            // A choice-only question's field takes no text.
            Some(_) if answering => Some(OptionKeys::Digit),
            Some(_) => None,
        }
    }

    /// Whether something was typed for the field of the thread being drawn: nothing has the
    /// keyboard, and the keys are this thread's.
    ///
    /// Of two threads on screen, the active one alone is typed to. A subagent that asks for no text
    /// has no field: what is typed there is dropped, never kept for the main thread, whose next
    /// message or answer it would slip into.
    pub(crate) fn typed_here(&self, ui: &Ui) -> bool {
        crate::ui::composer_focus::typed_to_nobody(ui) && !self.thread_covered(ui)
    }

    /// Whether the keys are not for the thread being drawn: a dialog, a menu or the large video is
    /// over it, or the other thread is the active one.
    pub(crate) fn thread_covered(&self, ui: &Ui) -> bool {
        !self.pane_has_keys() || self.floats_over(ui)
    }

    /// Whether a dialog, a menu or the large video is over the window.
    pub(crate) fn floats_over(&self, ui: &Ui) -> bool {
        // These float over the thread and leave the keys alone until a field
        // of theirs has the focus.
        let passive = [
            egui::Id::new(("thread-find-bar", false)),
            egui::Id::new(("thread-find-bar", true)),
            crate::ui::cite::toolbar_layer(false),
            crate::ui::cite::toolbar_layer(true),
        ];
        let covered = ui.memory(|memory| {
            let layers = memory.areas().visible_layer_ids();
            layers
                .iter()
                .any(|layer| layer.order == egui::Order::Foreground && !passive.contains(&layer.id))
        });
        // The large video is no layer of egui's.
        covered || self.video_overlay.is_some()
    }

    /// The receipt of a reply. A request whose reply was taken stays
    /// "responding" until its thread shows it ended
    /// (`forget_ended_requests`): shown again before that, it asks nothing.
    /// Whether the end of its question says what became of it.
    pub(crate) fn finish_reply(&mut self, command_id: &str, error: Option<&str>) -> bool {
        let Some(request_id) = self.reply_commands.remove(command_id) else {
            return false;
        };
        let Some(error) = error else {
            self.drafts.questions.taken(&request_id);
            return false;
        };
        // It can be answered again, with what was picked and typed.
        self.responding.remove(&request_id);
        if [NO_RECEIPT, REQUEST_ENDED].contains(&error) {
            let answered = self.drafts.questions.unconfirmed(&request_id);
            return answered && error == REQUEST_ENDED;
        }
        self.drafts.questions.not_sent(&request_id);
        false
    }

    /// No receipt will come for the replies on their way, but for those that
    /// the link sends again when it `keeps` them: each request can be answered
    /// again, though its first answer may have arrived. How many.
    fn replies_unconfirmed(&mut self, keeps: bool) -> usize {
        let replies = std::mem::take(&mut self.reply_commands);
        let (goes_on, lost) = replies
            .into_iter()
            .partition(|(key, _)| keeps && self.goes_on(key));
        self.reply_commands = goes_on;
        let lost: std::collections::HashMap<String, String> = lost;
        for request_id in lost.values() {
            self.responding.remove(request_id);
            self.drafts.questions.unconfirmed(request_id);
        }
        lost.len()
    }

    /// The connection dropped: the answers on their way get no receipt. Their
    /// requests say so and can be answered again.
    pub(crate) fn answers_lost(&mut self) {
        self.secrets.answers_lost();
        self.pasted_keys_lost();
        self.agent_requests.answers_lost();
        if self.replies_unconfirmed(true) > 0 {
            // Beside the notice of a message given back, not in its place.
            self.toasts.notice(Kind::Warning, ANSWER_LOST.into());
        }
    }

    /// Another server: an answer on its way is given up, and what was typed
    /// for the last one's requests is out of reach. A request there may have
    /// the same id.
    pub(crate) fn forget_requests(&mut self) {
        self.secrets = Default::default();
        // The keys themselves wait with that server's drafts.
        self.pasted_keys.replies_lost();
        self.agent_requests = Default::default();
        self.replies_unconfirmed(false);
        self.responding.clear();
        self.question_advance = None;
        // Its answers are kept with its drafts, for when it is back.
        self.drafts.questions.hide();
    }
}
