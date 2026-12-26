//! What an agent asks outside its questions and approvals, waiting under the
//! timeline's last row: to link a machine (`LinkRequestCard.tsx`), to move the
//! thread (`HandoffRequestCard.tsx`), to send a report to the T3 team
//! (`FeedbackRequestCard.tsx`). A card goes once the server says it was
//! answered, here or in another client. A link and a move are accepted in
//! dialogs of their own (`links_settings`, `thread_handoff`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use eframe::egui::{self, CornerRadius, Pos2, Rect, Sense, Ui, Vec2};
use pluto_core::agent_requests::{self as requests, Reply};
use serde_json::Value;

use crate::app::App;
use crate::model::TurnItem;
use crate::theme::{self, Weight, font};
use crate::ui::links_settings::Acceptance;
use crate::ui::request_card::Stack;
use crate::ui::requests_panel::ANSWER_LOST;
use crate::ui::settings::switch_response;
use crate::ui::{request_wait, widgets};

const KEY: &str = "agent-request:";
/// Under each card, as under the timeline's rows.
const GAP: f32 = 16.0;
/// What a report's switch does.
const INCLUDE: &str = "Include the conversation";

/// The cards' state, by item id.
#[derive(Default)]
pub(crate) struct AgentRequests {
    /// The cards' height as last drawn: the timeline places its end from it
    /// before drawing them again.
    pub(crate) cards_height: f32,
    errors: HashMap<String, String>,
    busy: HashSet<String>,
    /// Reports whose outline is unfolded.
    unfolded: HashSet<String>,
    /// Reports that take the conversation's text along.
    with_conversation: HashSet<String>,
}

impl AgentRequests {
    pub(crate) fn height(&self, waiting: &[Arc<TurnItem>]) -> f32 {
        if waiting.is_empty() {
            0.0
        } else {
            self.cards_height
        }
    }

    /// The connection dropped: no answer on its way gets a receipt.
    pub(crate) fn answers_lost(&mut self) {
        for id in self.busy.drain() {
            self.errors.insert(id, ANSWER_LOST.into());
        }
    }
}

enum Click {
    Answer(Reply),
    /// Opens the dialog that accepts.
    Review,
    Unfold,
    Conversation,
}

impl App {
    /// The cards of the requests `waiting` for an answer, in `width`.
    pub(crate) fn agent_request_cards(
        &mut self,
        ui: &mut Ui,
        waiting: &[Arc<TurnItem>],
        width: f32,
    ) {
        let top = ui.cursor().top();
        for item in waiting {
            if let Some(click) = self.agent_request_card(ui, item, width) {
                self.agent_request_clicked(item, click);
            }
            ui.add_space(GAP);
        }
        self.agent_requests.cards_height = ui.cursor().top() - top;
    }

    /// Who asks: the thread's agent, by the name its settings give it.
    fn asking_agent(&self) -> String {
        let thread = self.current_thread();
        let instance = thread
            .as_ref()
            .map_or("", |thread| &thread.model_selection.instance_id);
        requests::asker(self.providers(), instance)
    }

    /// How the card of `item` accepts it, beside a report's Send.
    fn acceptance(&self, item: &TurnItem) -> Acceptance {
        match item.kind.as_str() {
            "link_request" => self.link_acceptance(item),
            "handoff_request" => self.move_acceptance(),
            _ => Acceptance::InCard,
        }
    }

    /// Whether an answer to `item` is on its way.
    fn is_answered(&self, item: &TurnItem) -> bool {
        self.agent_requests.busy.contains(&item.id)
            || match item.kind.as_str() {
                "link_request" => self.link_accepted(item),
                "handoff_request" => self.handoffs.is_starting(&item.thread_id),
                _ => false,
            }
    }

    fn agent_request_card(&self, ui: &mut Ui, item: &TurnItem, width: f32) -> Option<Click> {
        let words = requests::card(item);
        let acceptance = self.acceptance(item);
        let note = match acceptance {
            Acceptance::InCard => words.limit,
            Acceptance::Impossible(note)
            | Acceptance::Refused(note)
            | Acceptance::Offered { note, .. } => Some(note),
        };
        let state = &self.agent_requests;
        let busy = self.is_answered(item);
        let ready = self.requests_ready.cards;
        let with_conversation = state.with_conversation.contains(&item.id);
        let conversation = requests::conversation(item);
        let outline = requests::outline(item, with_conversation);
        let muted = theme::muted_foreground();
        let small = font(12.0, Weight::Regular);
        let body = font(14.0, Weight::Regular);

        let mut card = Stack::in_card(width);
        let asks = format!("{} asks", self.asking_agent());
        card.line(ui, &asks, small.clone(), muted);
        card.y += 2.0;
        let title = font(14.0, Weight::Medium);
        card.line(ui, &words.title, title, theme::foreground());
        if !words.text.is_empty() {
            card.y += 4.0;
            card.line(ui, &words.text, body.clone(), muted);
        }
        // The switch sits right of its two lines.
        let switch_y = conversation.map(|trace| {
            card.y += 12.0;
            let top = card.y;
            let whole = card.width;
            card.width -= 46.0;
            card.line(ui, INCLUDE, body.clone(), theme::foreground());
            let hint = requests::conversation_hint(trace);
            card.line(ui, &hint, small.clone(), muted);
            card.width = whole;
            (top + card.y) / 2.0
        });
        if !words.rows.is_empty() {
            card.y += 12.0;
            let rows: Vec<_> = words
                .rows
                .iter()
                .map(|row| (row.label.as_str(), row.text.as_str(), body.clone()))
                .collect();
            card.fields(ui, &body, &rows);
        }
        let summary = outline.map(|trace| {
            card.y += 8.0;
            let text = requests::outline_summary(trace);
            let height = card.place(ui, 18.0, &text, small.clone(), muted);
            let line = Rect::from_min_size(Pos2::new(0.0, card.y), Vec2::new(card.width, height));
            card.y += height;
            line
        });
        let unfolded = state.unfolded.contains(&item.id);
        if let Some(trace) = outline.filter(|_| unfolded) {
            card.y += 8.0;
            for entry in requests::outline_lines(trace) {
                card.line(ui, &entry.line, theme::mono(12.0), muted);
                if let Some(text) = &entry.text {
                    card.y += 2.0;
                    card.line(ui, text, theme::mono(12.0), theme::foreground());
                }
                card.y += 4.0;
            }
        }
        let error = state.errors.get(&item.id).map(String::as_str);
        for (text, color) in [(note, muted), (error, theme::error())] {
            if let Some(text) = text {
                card.y += 12.0;
                card.line(ui, text, small.clone(), color);
            }
        }
        let answers = !matches!(acceptance, Acceptance::Refused(_));
        if answers {
            card.y += 12.0 + 24.0;
        }
        let content = card.show_card(ui);

        let mut clicked = None;
        if let Some(y) = switch_y {
            let id = format!("feedback-conversation:{}", item.id);
            let center = content.top() + y;
            let right = content.right();
            let switched = request_wait::button(ui, ready, |ui| {
                switch_response(ui, right, center, with_conversation, &id, INCLUDE)
            });
            if switched && !busy {
                clicked = Some(Click::Conversation);
            }
        }
        if let Some(line) = summary {
            let line = line.translate(content.min.to_vec2());
            let id = ui.id().with(("agent-request-outline", &item.id));
            let response = ui
                .interact(line, id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let chevron = if unfolded {
                "chevron-up"
            } else {
                "chevron-down"
            };
            let icon = Rect::from_min_size(line.min, Vec2::new(14.0, 16.0));
            theme::paint_icon(ui, chevron, icon, 14.0, muted);
            if response.clicked() {
                clicked = Some(Click::Unfold);
            }
        }

        if !answers {
            return clicked;
        }
        let button = |ui: &Ui, right: f32, label: &str| {
            let label_width = widgets::text_width(ui, label, font(12.0, Weight::Medium));
            let size = Vec2::new((label_width + 16.0).ceil(), 24.0);
            Rect::from_min_size(Pos2::new(right, content.bottom()) - size, size)
        };
        let decline = button(ui, content.right(), words.decline);
        let declined = request_wait::button(ui, ready, |ui| {
            let id = ("agent-request-decline", &item.id);
            widgets::outline_button(ui, decline, id, None, words.decline, CornerRadius::same(8))
        });
        if declined && !busy {
            clicked = Some(Click::Answer(Reply::Decline));
        }
        if requests::can_send(item) {
            let send = button(ui, decline.left() - 6.0, "Send");
            let id = ("agent-request-send", &item.id);
            if request_wait::button(ui, ready, |ui| {
                widgets::primary_button(ui, send, id, "Send", !busy)
            }) {
                clicked = Some(Click::Answer(Reply::Send {
                    include_conversation: with_conversation,
                }));
            }
        }
        if let Acceptance::Offered { label, .. } = acceptance {
            let review = button(ui, decline.left() - 6.0, label);
            let id = ("agent-request-review", &item.id);
            let free = !busy && self.connected();
            if request_wait::button(ui, ready, |ui| {
                widgets::primary_button(ui, review, id, label, free)
            }) {
                clicked = Some(Click::Review);
            }
        }
        clicked
    }

    fn agent_request_clicked(&mut self, item: &Arc<TurnItem>, click: Click) {
        let state = &mut self.agent_requests;
        let toggle = |set: &mut HashSet<String>| {
            if !set.remove(&item.id) {
                set.insert(item.id.clone());
            }
        };
        match click {
            Click::Unfold => toggle(&mut state.unfolded),
            Click::Conversation => toggle(&mut state.with_conversation),
            Click::Review if item.kind == "link_request" => self.review_link_request(item),
            Click::Review => self.open_move(&item.thread_id, None, Some(item.clone())),
            Click::Answer(reply) => {
                if !state.busy.insert(item.id.clone()) {
                    return;
                }
                state.errors.remove(&item.id);
                let (method, payload) = requests::answer(item, reply);
                self.send_request(format!("{KEY}{}", item.id), method, payload);
            }
        }
    }

    /// The answer's receipt: the card waits for the server to end the
    /// request, or says why the answer did not go.
    pub(crate) fn agent_request_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        let Some(id) = key.strip_prefix(KEY) else {
            return false;
        };
        let state = &mut self.agent_requests;
        state.busy.remove(id);
        match result {
            Ok(_) => {
                state.unfolded.remove(id);
                state.with_conversation.remove(id);
            }
            Err(error) => {
                state.errors.insert(id.to_owned(), error.clone());
            }
        }
        true
    }
}
