//! What an agent asks to keep secret (`SecretRequestCard.tsx`): while pending
//! in this thread, a card with a field per value, "Save securely" and
//! "Decline"; otherwise one row saying how it ended. The values stay in
//! memory, zeroed when dropped, are sent once with `secrets.answerRequest`,
//! and never go to the drafts, toasts or logs. What is asked and answered is
//! the core's (`secret_requests`).

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, CornerRadius, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::forge::one_line;
use pluto_core::secret_requests::{self as requests, Input, Page, Values};
use serde_json::json;
use zeroize::Zeroizing;

use crate::app::App;
use crate::model::TurnItem;
use crate::theme::{self, Weight, font};
use crate::ui::request_card::{self, Stack};
use crate::ui::requests_panel::ANSWER_LOST;
use crate::ui::secret_field::forget_typing;
use crate::ui::{request_wait, widgets};

/// What was typed in a card, and the thread that asks for it.
struct Typed {
    thread_id: String,
    values: Values,
    /// The pass that last drew the card.
    drawn: u64,
}

/// A field of a card on screen, still empty.
pub(crate) struct EmptyField {
    item: String,
    key: String,
    id: egui::Id,
}

/// The cards' values, failures and answers on their way, by item id.
#[derive(Default)]
pub(crate) struct Secrets {
    values: HashMap<String, Typed>,
    errors: HashMap<String, String>,
    busy: HashSet<String>,
}

impl Secrets {
    /// The connection dropped: no answer on its way gets a receipt. The
    /// values stay, in memory only, to be sent again.
    pub(crate) fn answers_lost(&mut self) {
        for id in self.busy.drain() {
            self.errors.insert(id, ANSWER_LOST.into());
        }
    }

    #[cfg(test)]
    pub(crate) fn holds_values(&self) -> bool {
        !self.values.is_empty()
    }
}

const KEY: &str = "secret-answer:";
const SAVE: &str = "Save securely";
const FIELD: f32 = 32.0;

enum Click {
    Save,
    Decline,
}

impl App {
    /// The card (pending here) or its outcome row, in `width`.
    pub(crate) fn secret_request(&mut self, ui: &mut Ui, item: &TurnItem, width: f32) {
        let local = self.selected.as_deref() == Some(item.thread_id.as_str());
        if !requests::is_pending(item) || !local {
            secret_outcome(ui, item, width);
            return;
        }
        match self.secret_card(ui, item, width) {
            Some(Click::Save) => {
                let typed = self.secrets.values.get(&item.id);
                if let Some(answer) = typed.and_then(|t| requests::answer(item, &t.values)) {
                    self.answer_secret(item, answer);
                }
            }
            Some(Click::Decline) => self.answer_secret(item, json!({"type": "decline"})),
            None => {}
        }
    }

    fn secret_card(&mut self, ui: &mut Ui, item: &TurnItem, width: f32) -> Option<Click> {
        let muted = theme::muted_foreground();
        let small = font(12.0, Weight::Regular);
        let body = font(14.0, Weight::Regular);
        let busy = self.secrets.busy.contains(&item.id);
        let read = self.requests_ready.cards;
        // Without fields it can read, the card can only refuse.
        let inputs = requests::inputs(item);
        let several = inputs.as_ref().is_some_and(|inputs| inputs.len() > 1);
        let button_font = font(12.0, Weight::Medium);
        let button_width = |ui: &Ui, label: &str, padding: f32| {
            (widgets::text_width(ui, label, button_font.clone()) + padding).ceil()
        };
        let save_width = button_width(ui, SAVE, 28.0);
        let decline_width = button_width(ui, "Decline", 14.0);

        let mut card = Stack::in_card(width);
        let label = item.str("label").unwrap_or("Secret");
        card.line(ui, label, font(14.0, Weight::Medium), theme::foreground());
        if let Some(reason) = item.str("reason").map(str::trim).filter(|r| !r.is_empty()) {
            card.y += 4.0;
            card.line(ui, reason, body.clone(), muted);
        }
        let page = requests::page(item).map(|page| {
            card.y += 4.0;
            let top = card.y;
            card.y += 20.0;
            (page, top)
        });
        card.y += 12.0;
        // One field shares its line with the button; several have a line each
        // under their label.
        let named = several || !item.get("fields").is_null();
        let mut fields = Vec::new();
        for input in inputs.iter().flatten() {
            if named {
                card.line(ui, &input.label, small.clone(), muted);
                card.y += 4.0;
            }
            let field_width = if several {
                card.width
            } else {
                card.width - 8.0 - save_width
            };
            let min = Pos2::new(0.0, card.y);
            fields.push(Rect::from_min_size(min, Vec2::new(field_width, FIELD)));
            card.y += FIELD + 8.0;
        }
        let unreadable = inputs
            .is_none()
            .then_some("Pluto cannot read what this request asks for. Answer it in T3 Code.");
        let error = self.secrets.errors.get(&item.id).map(String::as_str);
        for (text, color) in [(unreadable, muted), (error, theme::error())] {
            if let Some(text) = text {
                card.line(ui, text, small.clone(), color);
                card.y += 8.0;
            }
        }
        card.y += 4.0;
        // The note, and right of it what the fields' line does not hold.
        let actions_width = decline_width + if several { 8.0 + save_width } else { 0.0 };
        let footer = card.y;
        let whole = card.width;
        card.width -= actions_width + 12.0;
        card.y += 4.0;
        let note = card.place(ui, 20.0, requests::privacy_note(item), small, muted);
        card.width = whole;
        let footer_height = (note + 8.0).max(24.0);
        card.y = footer + footer_height;

        let content = card.show_card(ui);
        let at = |rect: Rect| rect.translate(content.min.to_vec2());
        theme::paint_icon(
            ui,
            "shield-check",
            at(Rect::from_min_size(
                Pos2::new(0.0, footer + 5.0),
                Vec2::splat(14.0),
            )),
            14.0,
            muted,
        );
        if let Some((page, top)) = &page {
            let pos = content.min + Vec2::new(0.0, *top);
            if request_wait::button(ui, read, |ui| page_link(ui, item, page, pos)) {
                widgets::open_external(&page.href);
            }
        }

        let mut submitted = None;
        let mut ready = false;
        if let Some(inputs) = &inputs {
            let typed = self.secrets.values.entry(item.id.clone());
            let typed = typed.or_insert_with(|| Typed {
                thread_id: item.thread_id.clone(),
                values: Values::new(),
                drawn: 0,
            });
            typed.drawn = ui.ctx().cumulative_pass_nr();
            let values = &mut typed.values;
            for (index, (input, rect)) in inputs.iter().zip(&fields).enumerate() {
                let id = field_id(&item.id, index);
                let value = values.entry(input.key.clone()).or_default();
                if secret_field(ui, id, at(*rect), input, value, !busy) {
                    submitted = Some(id);
                }
            }
            ready = !busy && requests::is_ready(inputs, values);
        }

        let mut clicked = None;
        let middle = content.bottom() - footer_height / 2.0;
        let decline = Rect::from_center_size(
            Pos2::new(content.right() - decline_width / 2.0, middle),
            Vec2::new(decline_width, 24.0),
        );
        if request_wait::button(ui, read, |ui| decline_button(ui, item, decline, !busy)) {
            clicked = Some(Click::Decline);
        }
        if inputs.is_some() {
            let save = match fields.first() {
                Some(field) if !several => Rect::from_min_size(
                    at(*field).right_top() + Vec2::new(8.0, 0.0),
                    Vec2::new(save_width, FIELD),
                ),
                _ => Rect::from_center_size(
                    Pos2::new(decline.left() - 8.0 - save_width / 2.0, middle),
                    Vec2::new(save_width, 24.0),
                ),
            };
            let id = ("secret-save", &item.id);
            let saved = request_wait::button(ui, read, |ui| {
                widgets::primary_button(ui, save, id, SAVE, ready)
            });
            if saved || submitted.is_some() && ready && read {
                clicked = Some(Click::Save);
            } else if let Some(field) = submitted.filter(|_| !read) {
                // Enter left the field: what is typed next still goes there.
                ui.memory_mut(|memory| memory.request_focus(field));
            }
        }
        clicked
    }

    /// The first hidden field still empty in the newest card on screen of the thread being drawn,
    /// for a key pasted in its composer.
    pub(crate) fn empty_secret_field(&self, ctx: &egui::Context) -> Option<EmptyField> {
        if !self.access.may("orchestration:operate") {
            return None;
        }
        let detail = self.current_detail()?;
        let pass = ctx.cumulative_pass_nr();
        detail.turn_items.iter().rev().find_map(|item| {
            // A card drawn a moment ago has them, and is of this thread.
            let typed = self.secrets.values.get(&item.id)?;
            let shown = typed.drawn + 1 >= pass && typed.thread_id == detail.id();
            if !shown || !requests::is_pending(item) || self.secrets.busy.contains(&item.id) {
                return None;
            }
            let mut inputs = requests::inputs(item)?.into_iter().enumerate();
            let (index, input) = inputs.find(|(_, input)| {
                let value = typed.values.get(&input.key);
                input.masked && value.is_none_or(|value| value.trim().is_empty())
            })?;
            Some(EmptyField {
                item: item.id.clone(),
                id: field_id(&item.id, index),
                key: input.key,
            })
        })
    }

    /// Puts a key pasted in the composer in the field of the agent's own request that waits for one
    /// (`fillPendingSecretRequest`), and the keyboard there: the owner still chooses to save it.
    /// Whether there was such a field.
    pub(crate) fn fill_secret_request(&mut self, ctx: &egui::Context, value: &str) -> bool {
        let Some(field) = self.empty_secret_field(ctx) else {
            return false;
        };
        let Some(typed) = self.secrets.values.get_mut(&field.item) else {
            return false;
        };
        let value = Zeroizing::new(value.to_owned());
        typed.values.insert(field.key, value);
        self.secrets.errors.remove(&field.item);
        ctx.memory_mut(|memory| memory.request_focus(field.id));
        true
    }

    fn answer_secret(&mut self, item: &TurnItem, answer: serde_json::Value) {
        if !self.secrets.busy.insert(item.id.clone()) {
            return;
        }
        self.secrets.errors.remove(&item.id);
        self.send_request(
            format!("{KEY}{}", item.id),
            "secrets.answerRequest",
            json!({"threadId": item.thread_id, "turnItemId": item.id, "answer": answer}),
        );
    }

    /// The answer's receipt: the fields empty, or the failure shows.
    pub(crate) fn secret_result(
        &mut self,
        key: &str,
        result: &Result<serde_json::Value, String>,
    ) -> bool {
        let Some(id) = key.strip_prefix(KEY) else {
            return false;
        };
        self.secrets.busy.remove(id);
        match result {
            Ok(_) => {
                self.secrets.values.remove(id);
            }
            Err(error) => {
                let typed = self.secrets.values.get(id).map(|typed| &typed.values);
                let error = requests::failure(error, typed);
                self.secrets.errors.insert(id.to_owned(), error);
            }
        }
        true
    }

    /// Drops what was typed for the requests that ended, here or in another
    /// client, or whose thread is gone. Called when the server says something
    /// new of the threads, whatever is on screen.
    pub(crate) fn forget_ended_secrets(&mut self) {
        let mut values = std::mem::take(&mut self.secrets.values);
        values.retain(|id, typed| {
            let open = self.open_detail(&typed.thread_id);
            requests::may_wait(open.as_deref(), &self.state.threads, &typed.thread_id, id)
        });
        self.secrets.values = values;
    }
}

fn field_id(item: &str, index: usize) -> egui::Id {
    egui::Id::new(("secret-field", item, index))
}

/// The row of a request answered, ended, or asked in another thread.
fn secret_outcome(ui: &mut Ui, item: &TurnItem, width: f32) {
    let label = one_line(item.str("label").unwrap_or("Secret"));
    let (icon, outcome) = requests::outcome_or_unknown(item);
    request_card::outcome_row(ui, icon, &format!("{label} · {outcome}"), width);
}

/// The request's page (`HostLink`): the host it leads to, and the whole
/// address on hover. Only a click opens it.
fn page_link(ui: &mut Ui, item: &TurnItem, page: &Page, pos: Pos2) -> egui::Response {
    let color = ui.visuals().hyperlink_color;
    let host = widgets::text(
        ui,
        pos,
        &page.host,
        font(14.0, Weight::Regular),
        color,
        20.0,
    );
    let icon = Rect::from_min_size(pos + Vec2::new(host.x + 2.0, 0.0), Vec2::new(14.0, 20.0));
    theme::paint_icon(ui, "arrow-up-right", icon, 14.0, color);
    let id = ui.id().with(("secret-page", &item.id));
    let response = ui
        .interact(Rect::from_min_max(pos, icon.max), id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&page.href);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, &page.href));
    if response.hovered() {
        ui.painter().hline(
            pos.x..=pos.x + host.x,
            pos.y + 18.0,
            Stroke::new(1.0, color),
        );
    }
    response
}

/// One value's field; true when Enter submits the card.
fn secret_field(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    input: &Input,
    value: &mut Zeroizing<String>,
    enabled: bool,
) -> bool {
    ui.painter().rect(
        rect.shrink2(Vec2::new(0.0, 1.0)),
        CornerRadius::same(8),
        theme::background(),
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    // In its own child: the card's height alone moves the timeline on.
    let inner = rect.shrink2(Vec2::new(11.0, 6.0));
    let mut field_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    let text: &mut String = value;
    let edit = field_ui.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .password(input.masked)
            .frame(egui::Frame::NONE)
            .hint_text(input.placeholder.as_str())
            .desired_width(inner.width())
            .interactive(enabled)
            .font(font(14.0, Weight::Regular)),
    );
    forget_typing(ui.ctx(), id);
    edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn decline_button(ui: &mut Ui, item: &TurnItem, rect: Rect, enabled: bool) -> egui::Response {
    let response = ui.interact(
        rect,
        ui.id().with(("secret-decline", &item.id)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, "Decline"));
    if response.hovered() && enabled {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::accent());
    }
    widgets::text_in(
        ui,
        rect.shrink2(Vec2::new(7.0, 0.0)),
        "Decline",
        font(12.0, Weight::Medium),
        theme::muted_foreground(),
    );
    response
}

#[cfg(test)]
mod tests {
    use egui::{Event, Modifiers};

    use super::*;

    const AT: &str = "2026-12-01T10:00:00.000Z";

    #[test]
    fn a_typed_secret_enters_no_undo_history() {
        let mut harness = crate::app::offline_harness();
        harness.set_size(Vec2::new(1440.0, 900.0));
        let config = json!({"type": "snapshot", "config": {"settings": {}, "providers": []}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [{"id": "t", "projectId": "p", "title": "Deploy", "createdAt": AT,
                "updatedAt": AT,
                "modelSelection": {"instanceId": "codex", "model": "gpt-5"}}]}});
        let item = json!({"id": "i", "threadId": "t", "runId": "r", "status": "completed",
            "startedAt": AT, "updatedAt": AT, "type": "secret_request", "label": "Deploy key",
            "secretStatus": "pending"});
        let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
            "thread": {"id": "t", "projectId": "p", "title": "Deploy"},
            "visibleTurnItems": [{"position": 0, "visibility": "local", "sourceThreadId": "t",
                "sourceItemId": "i", "item": item}],
            "updatedAt": AT}});
        let app = harness.state_mut();
        app.load_offline(&config, &shell).expect("the shell loads");
        app.select_thread(Some("t".into()));
        app.load_offline_thread(&detail).expect("the thread loads");
        harness.run_steps(4);

        let shapes = &harness.output().shapes;
        let field = shapes.iter().find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text() == "Paste the secret" => {
                Some(text.galley.rect.translate(text.pos.to_vec2()).center())
            }
            _ => None,
        });
        let pos = field.expect("the card's field");
        harness.event(Event::PointerMoved(pos));
        harness.run_steps(1);
        for pressed in [true, false] {
            harness.event(Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        harness.run_steps(2);
        let typed = |app: &App| {
            let card = app.secrets.values.get("i")?;
            card.values.values().next().map(|value| value.to_string())
        };
        harness.event(Event::Text("s3cret-Value".into()));
        // egui's history takes what has stood for a second.
        harness.run_steps(8);
        assert_eq!(typed(harness.state()).as_deref(), Some("s3cret-Value"));

        harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        harness.run_steps(1);
        harness.key_press(Key::Backspace);
        harness.run_steps(2);
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        harness.run_steps(2);
        assert_eq!(typed(harness.state()).as_deref(), Some(""));
    }
}
