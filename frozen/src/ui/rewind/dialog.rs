//! "Edit from here?" (`ChatOverlayHosts.tsx`'s `RevertConfirmHost`): Cancel, Revert files too, or
//! Revert repositories too, Revert and keep changes. Pluto adds which repositories go back and
//! which stay as they are, and why the files cannot be restored, all of which T3 leaves unsaid.
use eframe::egui::{
    self, Align, Color32, CornerRadius, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
    text::LayoutJob,
};

use super::repositories::{Restore, Restores, Undone};
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::show_focus;
use crate::ui::thread_menu::confirm_message;
use crate::ui::widgets;

/// The three buttons on one line, the longest of their labels included.
const WIDTH: f32 = 520.0;
const PAD: f32 = 24.0;
const LINE: f32 = 20.0;
const BUTTON: f32 = 32.0;
const GAP: f32 = 8.0;

/// Why the files cannot be restored (`Restore::offers`).
const FILES_STAY: &str = "The files stay as they are: they can go back only in a worktree of the \
                          thread's own, to a turn whose files were recorded.";
const LOOKING: &str = "Looking for the repositories that would go back…";

/// What is known of what the rewind can restore.
pub(super) enum Found {
    /// The server has not said yet whether the thread is in a task folder.
    Looking,
    /// It did not say, for this reason.
    Unknown(String),
    Known(Restore),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Choice {
    Cancel,
    Restore,
    Keep,
}

impl Found {
    fn offers(&self) -> Option<Restores> {
        match self {
            Found::Known(restore) => restore.offers,
            Found::Looking | Found::Unknown(_) => None,
        }
    }

    /// Why nothing can be restored.
    fn refusal(&self) -> &str {
        match self {
            Found::Looking => LOOKING,
            Found::Unknown(why) => why,
            Found::Known(_) => FILES_STAY,
        }
    }

    /// The dialog's text, each part with its color.
    fn says(&self) -> Vec<(String, Color32)> {
        let muted = theme::muted_foreground();
        let message = match self.offers() {
            Some(Restores::Repositories) => {
                "Rewind chat to before this message. Your prompt and attachments return to the \
                 composer. “Revert repositories too” also undoes your own edits in this thread’s \
                 repository worktrees. Files in the project folder itself stay as they are."
            }
            Some(Restores::Files) | None => {
                "Rewind chat to before this message. Your prompt and attachments return to the \
                 composer. “Revert files too” also undoes your own edits."
            }
        };
        let mut parts = vec![(message.to_owned(), muted)];
        let restore = match self {
            Found::Looking => {
                parts.push((format!("\n\n{LOOKING}"), muted));
                return parts;
            }
            Found::Unknown(why) => {
                parts.push((format!("\n\n{why}"), theme::warning_foreground()));
                return parts;
            }
            Found::Known(restore) if restore.offers.is_some() => restore,
            Found::Known(_) => return parts,
        };
        for (repositories, title) in [
            (&restore.back, "With it, these repositories go back:"),
            (
                &restore.kept,
                "These keep their changes, for nothing was recorded before these turns:",
            ),
        ] {
            if repositories.is_empty() {
                continue;
            }
            parts.push((format!("\n\n{title}"), theme::foreground()));
            for repository in repositories {
                parts.push((format!("\n{}", repository.name), theme::foreground()));
                parts.push((format!(" · {}", changes(repository)), muted));
            }
        }
        parts
    }
}

fn changes(repository: &Undone) -> String {
    let more = if repository.more { " or more" } else { "" };
    match repository.files {
        0 => "unchanged by these turns".into(),
        1 if more.is_empty() => "1 file changed by these turns".into(),
        files => format!("{files} files{more} changed by these turns"),
    }
}

/// Draws the dialog over `screen`; the choice made in this frame.
pub(super) fn show(ui: &mut Ui, screen: Rect, found: &Found) -> Option<Choice> {
    let id = ui.id().with("rewind-dialog");
    let mut choice = None;
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min);
    area.show(ui.ctx(), |ui| {
        let layer = ui.layer_id();
        let opens = !ui.memory(|memory| memory.areas().visible_last_frame(&layer));
        let (backdrop, _) = widgets::dialog_backdrop(ui, screen.size());
        let veil = Color32::from_black_alpha(140);
        ui.painter().rect_filled(backdrop, 0.0, veil);
        let width = WIDTH.min(screen.width() - 32.0);
        let inner = width - 2.0 * PAD;
        let (bold, regular) = (font(16.0, Weight::SemiBold), font(14.0, Weight::Regular));
        let color = theme::foreground();
        let title = widgets::galley(ui, "Edit from here?", bold, color, 24.0, inner);
        let mut job = LayoutJob::default();
        for (words, color) in found.says() {
            job.append(&words, 0.0, widgets::format(regular.clone(), color, LINE));
        }
        job.wrap.max_width = inner;
        job.halign = Align::LEFT;
        let message = widgets::center_rows(ui.fonts_mut(|fonts| fonts.layout_job(job)));

        let restores = match found.offers() {
            Some(Restores::Repositories) => "Revert repositories too",
            Some(Restores::Files) | None => "Revert files too",
        };
        // Drawn in the order that Tab follows.
        let buttons = [
            (Choice::Cancel, "Cancel"),
            (Choice::Restore, restores),
            (Choice::Keep, "Revert and keep changes"),
        ];
        let medium = font(14.0, Weight::Medium);
        let widths =
            buttons.map(|(_, label)| (widgets::text_width(ui, label, medium.clone()) + PAD).ceil());
        // Too narrow for one line, they stand one above the other (`flex-col-reverse`).
        let stacked = widths.iter().sum::<f32>() + 2.0 * GAP > inner;
        let footer = if stacked {
            3.0 * BUTTON + 2.0 * GAP
        } else {
            BUTTON
        };

        // All that is asked is in the window, and so are its buttons: the message scrolls.
        let around = PAD + title.size().y + GAP + PAD + footer + PAD;
        let room = (screen.height() - 32.0 - around).max(LINE);
        let shown = message.size().y.min(room);
        let size = Vec2::new(width, around + shown);
        let dialog = Rect::from_center_size(backdrop.center(), size);
        ui.painter().rect(
            dialog,
            CornerRadius::same(14),
            theme::card(),
            Stroke::new(1.0, theme::input()),
            StrokeKind::Inside,
        );
        let top = title.size().y;
        let corner = dialog.min + Vec2::splat(PAD);
        ui.painter().galley(corner, title, color);
        // Its bar is in the margin, beside the text.
        let place = Rect::from_min_size(
            corner + Vec2::new(0.0, top + GAP),
            Vec2::new(inner + PAD / 2.0, shown),
        );
        confirm_message(ui, place, message);

        let right = dialog.right() - PAD;
        let bottom = dialog.bottom() - PAD;
        for (index, (does, label)) in buttons.into_iter().enumerate() {
            let rect = if stacked {
                let below = bottom - index as f32 * (BUTTON + GAP);
                Rect::from_min_max(Pos2::new(corner.x, below - BUTTON), Pos2::new(right, below))
            } else {
                let after: f32 = widths[index + 1..].iter().map(|width| width + GAP).sum();
                let corner = Pos2::new(right - after - widths[index], bottom - BUTTON);
                Rect::from_min_size(corner, Vec2::new(widths[index], BUTTON))
            };
            let refusal =
                (does == Choice::Restore && found.offers().is_none()).then(|| found.refusal());
            let response = button(ui, rect, does, label, refusal);
            // The keyboard begins in the dialog, on what changes nothing.
            if opens && does == Choice::Cancel {
                response.request_focus();
            }
            if response.clicked() {
                choice = Some(does);
            }
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            choice = Some(Choice::Cancel);
        }
    });
    choice
}

/// One of the three. `refusal` says why it cannot be used.
fn button(ui: &Ui, rect: Rect, does: Choice, label: &str, refusal: Option<&str>) -> egui::Response {
    let enabled = refusal.is_none();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let mut response = ui.interact(rect, ui.id().with(("rewind", does as u8)), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if let Some(refusal) = refusal {
        // A screen reader hears why, as the pointer reads it.
        let explain = |node: &mut egui::accesskit::Node| node.set_description(refusal);
        ui.ctx().accesskit_node_builder(response.id, explain);
        response = response.on_hover_text(refusal);
    }
    let destructive = Color32::from_rgb(251, 65, 74);
    let hovered = response.hovered();
    let (fill, color, stroke) = match does {
        Choice::Keep => (
            if hovered {
                theme::primary_hover()
            } else {
                theme::primary()
            },
            theme::primary_foreground(),
            Stroke::NONE,
        ),
        Choice::Restore if !enabled => (
            theme::alpha(destructive, 0.9 * 0.64),
            theme::alpha(Color32::WHITE, 0.64),
            Stroke::NONE,
        ),
        Choice::Restore => (
            if hovered {
                destructive
            } else {
                theme::alpha(destructive, 0.9)
            },
            Color32::WHITE,
            Stroke::NONE,
        ),
        Choice::Cancel => (
            if hovered {
                theme::overlay(0.06)
            } else {
                theme::control_surface()
            },
            theme::foreground(),
            Stroke::new(1.0, theme::input()),
        ),
    };
    let radius = CornerRadius::same(8);
    ui.painter()
        .rect(rect, radius, fill, stroke, StrokeKind::Inside);
    let medium = font(14.0, Weight::Medium);
    let width = widgets::text_width(ui, label, medium.clone());
    let place = Rect::from_center_size(rect.center(), Vec2::new(width + 1.0, rect.height()));
    widgets::text_in(ui, place, label, medium, color);
    show_focus(ui, &response, rect, 8);
    response
}
