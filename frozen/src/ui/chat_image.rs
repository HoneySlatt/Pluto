//! Image generation in chats (Pluto, not upstream), after the image tools of
//! ChatGPT and Le Chat. Of the subscriptions Pluto drives, only Codex (a
//! ChatGPT login) generates images, so the chat composer's Image toggle sends
//! the next message to Codex's default model with an `image-request` context
//! record (a chip in the bubble), whatever model the chat uses: the server
//! hands the thread over with its context. The next message goes back to the
//! chat's model unless the user picked one, and so does a new version of either
//! (`chat_versions`). Codex saves the images under its
//! own folder, which `generated_images` reads (local servers only).

use std::sync::Arc;

use eframe::egui::{CornerRadius, Pos2, Rect, Sense, Ui, Vec2};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::{ModelSelection, Thread, TurnItem};
use crate::theme::{self, Weight, font};
use crate::ui::composer::TurnSend;
use crate::ui::toasts::Kind;
use crate::ui::widgets;

use pluto_core::chat_requests::IMAGE_LABEL as LABEL;
pub(crate) use pluto_core::chat_requests::image_message;

/// Whether a message with this `context` asks for an image.
pub(crate) fn asks_for_image(context: &Value) -> bool {
    let records = context["records"].as_array();
    records.is_some_and(|records| records.iter().any(|it| it["kind"] == "image-request"))
}

impl App {
    /// Codex's default model, when a Codex provider is ready.
    pub(crate) fn image_model(&self) -> Option<Value> {
        let provider = self
            .providers()
            .iter()
            .find(|p| p["driver"] == "codex" && p["enabled"] != false && p["status"] == "ready")?;
        let models = provider["models"].as_array()?;
        let model = models
            .iter()
            .find(|m| m["isDefault"] == true)
            .or(models.first())?;
        Some(json!({
            "instanceId": provider["instanceId"],
            "model": model["slug"],
        }))
    }

    /// Whether the next chat message asks for an image.
    pub(crate) fn image_on(&self, draft: bool) -> bool {
        self.chat_mode.image && self.chat_context(draft)
    }

    /// The model a chat's question goes to, asked from the composer or again:
    /// the one that makes images when it asks for an `image`, else the one the
    /// chat talks with. None, once said, when nothing makes images.
    pub(crate) fn question_model(&mut self, draft: bool, image: bool) -> Option<Value> {
        if !image {
            return Some(self.composer_model_json(draft));
        }
        let model = self.image_model();
        if model.is_none() {
            let why = "Image generation needs Codex (a ChatGPT login)";
            self.notify(Kind::Warning, why);
        }
        model
    }

    /// `send` asks for an image: its chat comes back after it to the model of
    /// the composer it is asked from.
    pub(crate) fn leaves_for_image(&mut self, send: &TurnSend, draft: bool) {
        let own = self.composer_model_selection(draft);
        let left = (send.message_id(), own);
        self.chat_mode
            .image_return
            .insert(send.thread_id.clone(), left);
    }

    /// The model the chat `thread` talks with, as if the image that its last
    /// question asked for had not been. None when that asked for none: it is
    /// the thread's.
    pub(crate) fn model_beside_images(&self, thread: &Thread) -> Option<ModelSelection> {
        if !self.is_chat_thread(thread) {
            return None;
        }
        let left = self.chat_mode.image_return.get(&thread.id);
        let Some(detail) = self.open_detail(&thread.id) else {
            return left.map(|(_, own)| own.clone());
        };
        let items = detail.visible.iter().rev().map(|row| &row.item);
        let mut questions = items.filter(|item| item.kind == "user_message");
        let last = questions.clone().next();
        if let Some((message, own)) = left {
            let is_it = |item: &&Arc<TurnItem>| item.str("messageId") == Some(message);
            // On its way, it does not show yet: the last one is the one before.
            if last.as_ref().is_some_and(is_it) || !questions.clone().any(|item| is_it(&item)) {
                return Some(own.clone());
            }
        }
        if !asks_for_image(last?.get("context")) {
            return None;
        }
        // Asked before this start of the client, or by another one: the model of
        // the last question that asked for none, or a new chat's.
        let talk = questions.find_map(|item| {
            let mut runs = detail.runs.iter();
            let run = runs.find(|run| Some(run.id.as_str()) == item.run_id.as_deref())?;
            (!asks_for_image(item.get("context"))).then(|| run.model_selection.clone())
        });
        talk.or_else(|| {
            let project = self.state.project(&thread.project_id)?;
            serde_json::from_value(self.project_default_model(project)).ok()
        })
        .filter(|own| !own.model.is_empty())
    }

    /// The chat composer's Image toggle at `x`.
    pub(crate) fn image_toggle(&mut self, ui: &mut Ui, x: f32, top: f32, icon_only: bool) {
        let on = self.chat_mode.image;
        let label_font = font(14.0, Weight::Medium);
        let width = if icon_only {
            10.0 + 16.0 + 10.0
        } else {
            crate::ui::composer::toggle_width(widgets::text_width(ui, LABEL, label_font.clone()))
        };
        let rect = Rect::from_min_size(Pos2::new(x, top), Vec2::new(width, 28.0));
        let available = self.image_model().is_some();
        let tip = if !available {
            "Image generation needs Codex (a ChatGPT login) to be ready"
        } else if on {
            "Image is on for the next message — click to turn it off"
        } else {
            "Image: the next message makes an image, with Codex"
        };
        let response = ui
            .interact(rect, ui.id().with("image-toggle"), Sense::click())
            .on_hover_text(tip);
        if on {
            crate::ui::backdrop::paint_toggle_on(ui, rect, response.hovered());
        } else if response.hovered() && available {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), theme::accent());
        }
        let alpha = if available { 1.0 } else { 0.5 };
        let color = if on || response.hovered() {
            theme::foreground()
        } else {
            theme::secondary_label()
        };
        theme::paint_icon(
            ui,
            "image",
            Rect::from_min_size(Pos2::new(x + 10.0, top + 6.0), Vec2::splat(16.0)),
            16.0,
            theme::alpha(
                if on {
                    theme::primary()
                } else {
                    theme::muted_foreground()
                },
                alpha,
            ),
        );
        if !icon_only {
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(x + 32.0, top), rect.max),
                LABEL,
                label_font,
                theme::alpha(color, alpha),
            );
        }
        if response.clicked() && (available || on) {
            self.toggle_image();
        }
    }

    pub(crate) fn toggle_image(&mut self) {
        self.chat_mode.image = !self.chat_mode.image;
        // One tool per message.
        if self.chat_mode.image {
            self.chat_mode.research = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_messages_lead_with_their_chip() {
        let (text, records) = image_message("un chat roux sur un toit, style aquarelle", &[]);
        let found = crate::ui::composer_context::collect(&text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, "image-request");
        assert_eq!(records[0]["kind"], "image-request");
        assert!(text.ends_with(" un chat roux sur un toit, style aquarelle"));
    }
}
