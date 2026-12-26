//! Signs an MCP server in from the notice that says it needs one (`McpSignInAction.tsx`,
//! `McpSignInCard.tsx`): the user approves in a browser, then pastes the address it landed on,
//! often a page that does not load. The steps of T3's dialog (`McpSignInDialog.tsx`) are here
//! under the notice. The pasted address holds a one-time code: it is sent once, and never goes
//! to the drafts, toasts or logs.
//!
//! The notice can be refused too: "Turn off" keeps the agent's own server out of its sessions, and
//! "Don't ask again" stops the notice of one that the environment gives (`crate::ui::tools_settings`
//! writes both).
//!
//! Not ported: the server's icon and address on the card.
use std::collections::HashMap;

use chrono::{DateTime, Utc};
use eframe::egui::{
    self, CornerRadius, Key, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use pluto_core::mcp_servers::{Refusal, is_agent_server_off};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::MESSAGE_LINE;
use super::notices::{BUTTON, INDENT, button_line};
use crate::app::App;
use crate::model::TurnItem;
use crate::theme::{self, Weight, font};
use crate::timeline::{notices::web_url, parse_time};
use crate::ui::secret_field::forget_typing;
use crate::ui::toasts::{Kind, Toast};
use crate::ui::tools_settings::MANAGE;
use crate::ui::{request_wait, widgets};

const KEY: &str = "mcp-sign-in:";
/// The longest address the server takes (`ProviderMcpSignInCompleteInput`).
const CALLBACK_MAX: usize = 16_384;
/// What a step says when its answer can no longer come.
pub(crate) const LOST: &str = "The connection dropped before the server answered. Try again.";
/// The requested sign-in's card pads its content by this.
const CARD_PAD: f32 = 16.0;
const FIELD: f32 = 32.0;

/// The sign-in under way, and the servers signed in since the client started.
#[derive(Default)]
pub(crate) struct McpSignIns {
    /// One at a time, as T3's dialog.
    flow: Option<Flow>,
    /// Counts the sign-ins begun, so that the answer of one given up changes no other.
    begun: u64,
    /// When a server was last signed in, by the server's clock, by thread and name.
    signed_in: HashMap<(String, String), DateTime<Utc>>,
}

struct Flow {
    /// The item of the notice it was begun from.
    notice: String,
    wanted: Wanted,
    exchange: Exchange,
}

/// The steps of one sign-in, whoever asks for it: a notice, or Settings → Tools.
pub(crate) struct Exchange {
    number: u64,
    step: Step,
    /// The page to approve on, once the server gave it.
    page: Option<String>,
    /// The address the browser landed on, as pasted.
    callback: Zeroizing<String>,
    failure: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Starting,
    /// Waits for the user: to approve and paste, or to try again.
    Approving,
    Finishing,
}

/// `OrchestrationV2McpSignIn`: the sign-in a notice asks for.
#[derive(Clone)]
pub(super) struct Wanted {
    thread: String,
    provider_thread: String,
    server: String,
    /// The agent just added the server for the user, whose setup this finishes.
    pub(super) requested: bool,
    noticed_at: Option<DateTime<Utc>>,
}

impl Wanted {
    /// None for a notice that asks for none, or whose session is gone.
    pub(super) fn of(item: &TurnItem) -> Option<Self> {
        let sign_in = item.get("mcpSignIn");
        let server = sign_in["server"].as_str().filter(|s| !s.is_empty())?;
        Some(Self {
            thread: item.thread_id.clone(),
            provider_thread: item.provider_thread_id.clone()?,
            server: server.to_owned(),
            requested: sign_in["requested"] == true,
            noticed_at: parse_time(&item.updated_at),
        })
    }

    /// `ProviderMcpSignInStartInput`.
    fn payload(&self) -> Value {
        json!({"threadId": self.thread, "providerThreadId": self.provider_thread,
            "server": self.server})
    }

    fn title(&self) -> String {
        format!("Sign in to {}", self.server)
    }
}

impl McpSignIns {
    /// `mcpSignedInAtom`: a notice newer than the sign-in means that the server needs one again.
    fn done(&self, wanted: &Wanted) -> bool {
        let key = (wanted.thread.clone(), wanted.server.clone());
        let since = self.signed_in.get(&key);
        since.zip(wanted.noticed_at).is_some_and(|(at, n)| n <= *at)
    }

    /// Begins, or begins again, from a notice: the request to send.
    fn begin(&mut self, notice: &str, wanted: &Wanted) -> (String, Value) {
        self.begun += 1;
        self.flow = Some(Flow {
            notice: notice.to_owned(),
            wanted: wanted.clone(),
            exchange: Exchange::new(self.begun),
        });
        (reply_key(self.begun, wanted), wanted.payload())
    }

    /// Sends the pasted address back: the request to send, if there is one to.
    fn finish(&mut self) -> Option<(String, Value)> {
        let flow = self.flow.as_mut()?;
        let callback = flow.exchange.finish()?;
        let mut payload = flow.wanted.payload();
        payload["callbackUrl"] = callback.into();
        Some((reply_key(flow.exchange.number, &flow.wanted), payload))
    }

    /// The answer to either request. Returns the server the user has just signed in.
    fn receive(&mut self, key: &str, result: &Result<Value, String>) -> Option<String> {
        let (number, thread, server): (u64, String, String) = serde_json::from_str(key).ok()?;
        // Even of a sign-in given up meanwhile: the server is signed in.
        if let Some(at) = result.as_ref().ok().and_then(signed_in_at) {
            let last = self.signed_in.entry((thread, server.clone())).or_insert(at);
            *last = at.max(*last);
        }
        let flow = self.flow.as_mut();
        let flow = flow.filter(|flow| flow.exchange.number == number)?;
        if !flow.exchange.receive(result) {
            return None;
        }
        self.flow = None;
        Some(server)
    }

    pub(crate) fn connection_lost(&mut self) {
        if let Some(flow) = &mut self.flow {
            flow.exchange.connection_lost();
        }
    }

    /// Another server, whose threads may have the same ids: it signed none of these in, and the
    /// pasted code is not for it. The count goes on, so that no number serves twice.
    pub(crate) fn forget_server(&mut self) {
        self.flow = None;
        self.signed_in.clear();
    }
}

fn signed_in_at(answer: &Value) -> Option<DateTime<Utc>> {
    parse_time(answer["signedInAt"].as_str()?)
}

impl Exchange {
    /// A sign-in whose first request is on its way, under a number that no other has.
    pub(crate) fn new(number: u64) -> Self {
        Self {
            number,
            step: Step::Starting,
            page: None,
            callback: Zeroizing::default(),
            failure: None,
        }
    }

    pub(crate) fn number(&self) -> u64 {
        self.number
    }

    fn ready(&self) -> bool {
        self.step == Step::Approving && self.page.is_some() && !self.callback.trim().is_empty()
    }

    /// The pasted address to send back, if there is one to.
    pub(crate) fn finish(&mut self) -> Option<String> {
        if !self.ready() {
            return None;
        }
        self.step = Step::Finishing;
        self.failure = None;
        Some(self.callback.trim().to_owned())
    }

    /// The answer to either request. Returns whether the server is signed in, which ends it.
    pub(crate) fn receive(&mut self, result: &Result<Value, String>) -> bool {
        self.step = Step::Approving;
        match result {
            Err(error) => {
                // The refusal may quote the address, whose code works until it is used.
                let pasted = self.callback.trim();
                self.failure = Some(if pasted.is_empty() {
                    error.clone()
                } else {
                    error.replace(pasted, "\u{2022}\u{2022}\u{2022}")
                });
            }
            // No page: the server needs no sign-in any more.
            Ok(answer)
                if signed_in_at(answer).is_some()
                    || answer.get("authorizationUrl") == Some(&Value::Null) =>
            {
                return true;
            }
            Ok(answer) => match answer["authorizationUrl"].as_str().and_then(web_url) {
                Some(page) => self.page = Some(page),
                None => self.failure = Some("The server gave no web page to sign in on.".into()),
            },
        }
        false
    }

    /// The connection dropped: the step in flight will have no answer. The user tries it again,
    /// with the page and the pasted address as they were.
    pub(crate) fn connection_lost(&mut self) {
        if self.step != Step::Approving {
            self.step = Step::Approving;
            self.failure = Some(LOST.into());
        }
    }

    /// The steps, `inset` from both sides of `width`. The page opens in the browser on a click.
    pub(crate) fn steps(&mut self, ui: &mut Ui, inset: f32, width: f32) -> Option<Act> {
        let muted = theme::muted_foreground();
        let how = "Approve access in your browser. It then opens a page that may not \
            load: copy that page's address and paste it here.";
        paragraph(ui, how, muted, inset, width);
        if self.step == Step::Starting {
            paragraph(ui, "Starting the sign-in\u{2026}", muted, inset, width);
        }
        let mut act = None;
        if self.page.is_some() {
            act = page_step(ui, self, inset, width);
        }
        if let Some(failure) = &self.failure {
            paragraph(ui, failure, theme::error(), inset, width);
        }
        act.or(footer(ui, self, inset, width))
    }
}

/// The number, thread and server travel in the request's key: an answer names none of them.
fn reply_key(number: u64, wanted: &Wanted) -> String {
    format!("{KEY}{}", json!([number, wanted.thread, wanted.server]))
}

/// What the user asks for in the steps.
pub(crate) enum Act {
    Finish,
    Again,
    Cancel,
}

impl App {
    /// "Sign in" under a notice's message and what refuses it, then its steps, or that it is
    /// settled. A session that may not manage the providers has the message alone.
    pub(super) fn mcp_sign_in(
        &mut self,
        ui: &mut Ui,
        item: &TurnItem,
        wanted: &Wanted,
        width: f32,
    ) {
        if !self.access.may(MANAGE) {
            return;
        }
        let settled = |ui: &mut Ui, text: &str, color| {
            let (row, _) = ui.allocate_exact_size(Vec2::new(width, MESSAGE_LINE), Sense::hover());
            let at = Rect::from_min_max(row.min + Vec2::new(2.0 + INDENT, 0.0), row.max);
            widgets::text_in(ui, at, text, font(14.0, Weight::Regular), color);
        };
        if self.mcp_sign_ins.done(wanted) {
            settled(ui, "Signed in", theme::EMERALD_500);
        } else if self.signing_in(item) {
            self.mcp_sign_in_steps(ui, item, 2.0 + INDENT, width);
        } else if is_agent_server_off(&self.state.config["settings"], &wanted.server) {
            settled(ui, "Turned off", theme::muted_foreground());
        } else {
            self.mcp_sign_in_choices(ui, item, wanted, width);
        }
    }

    /// "Sign in", and beside it what refuses it.
    fn mcp_sign_in_choices(&mut self, ui: &mut Ui, item: &TurnItem, wanted: &Wanted, width: f32) {
        let server = &wanted.server;
        let refusal = self.sign_in_refusal(server);
        let refusal = refusal.map(|(refusal, free)| match refusal {
            Refusal::TurnOff => (
                "Turn off",
                format!("Turn off {server} for agents in Pluto"),
                free,
            ),
            Refusal::StopAsking => (
                "Don't ask again",
                format!("Don't ask to sign in to {server} again"),
                free,
            ),
        });
        let label = "Sign in";
        let size = |ui: &Ui, label| widgets::outline_button_width(ui, false, label);
        let first = size(ui, label);
        let second = refusal.as_ref().map(|(label, ..)| size(ui, label));
        let line = button_line(ui, width, first + second.map_or(0.0, |second| 8.0 + second));
        let corners = CornerRadius::same(6);
        let button = line.with_max_x(line.left() + first);
        let id = ("mcp-sign-in", &item.id);
        if widgets::outline_button(ui, button, id, None, label, corners).clicked() {
            self.begin_mcp_sign_in(item, wanted);
        }
        let Some((label, meaning, free)) = refusal else {
            return;
        };
        let button = line.with_min_x(button.right() + 8.0);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(button));
        if !free {
            ui.disable();
        }
        let id = ("mcp-refuse", &item.id);
        let refused = request_wait::button(&mut ui, self.requests_ready.cards, |ui| {
            widgets::outline_button(ui, button, id, None, label, corners).on_hover_text(meaning)
        });
        if refused {
            self.refuse_sign_in(server);
        }
    }

    /// What tells the sign-in of `item` from the others, when it is a notice whose button refuses it
    /// at once.
    pub(crate) fn sign_in_refusable(&self, item: &TurnItem) -> Option<egui::Id> {
        if item.kind != "system_notice" || !self.access.may(MANAGE) {
            return None;
        }
        // A requested one is a card, which only signs in.
        let wanted = Wanted::of(item).filter(|wanted| !wanted.requested)?;
        if self.mcp_sign_ins.done(&wanted) || self.signing_in(item) {
            return None;
        }
        let (refusal, _) = self.sign_in_refusal(&wanted.server)?;
        Some(egui::Id::new((&wanted.server, refusal)))
    }

    /// `McpSignInCard`: the sign-in that finishes a server the agent just added, in place of the
    /// notice; a quiet row once it is done.
    pub(super) fn mcp_sign_in_card(
        &mut self,
        ui: &mut Ui,
        item: &TurnItem,
        wanted: &Wanted,
        width: f32,
    ) {
        let muted = theme::muted_foreground();
        if self.mcp_sign_ins.done(wanted) {
            let (row, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
            let slot = Rect::from_min_size(row.min + Vec2::new(2.0, 0.0), Vec2::new(24.0, 32.0));
            theme::paint_icon(ui, "check", slot, 14.0, theme::EMERALD_500);
            let text = Rect::from_min_max(row.min + Vec2::new(2.0 + INDENT, 0.0), row.max);
            let done = format!("Signed in to {}", wanted.server);
            widgets::text_in(ui, text, &done, font(14.0, Weight::Regular), muted);
            return;
        }
        if !self.access.may(MANAGE) {
            let (row, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
            let slot = Rect::from_min_size(row.min + Vec2::new(2.0, 0.0), Vec2::new(24.0, 32.0));
            theme::paint_icon(ui, "wrench", slot, 14.0, muted);
            let text = Rect::from_min_max(row.min + Vec2::new(2.0 + INDENT, 0.0), row.max);
            let needs = format!("{} needs a sign-in in Pluto", wanted.server);
            widgets::text_in(ui, text, &needs, font(14.0, Weight::Regular), muted);
            return;
        }
        // Painted last, under the content, whose height decides it.
        let backdrop = ui.painter().add(Shape::Noop);
        let head = Vec2::new(width, CARD_PAD + BUTTON + 4.0);
        let (head, _) = ui.allocate_exact_size(head, Sense::hover());
        let signing_in = self.signing_in(item);
        let line = Rect::from_min_max(
            head.min + Vec2::splat(CARD_PAD),
            Pos2::new(head.right() - CARD_PAD, head.top() + CARD_PAD + BUTTON),
        );
        let label = "Sign in";
        let button = widgets::text_width(ui, label, font(12.0, Weight::Medium)).ceil() + 22.0;
        let button = Rect::from_min_max(Pos2::new(line.right() - button, line.top()), line.max);
        let title = Rect::from_min_max(line.min, Pos2::new(button.left() - 8.0, line.bottom()));
        let title_font = font(14.0, Weight::Medium);
        widgets::text_in(ui, title, &wanted.title(), title_font, theme::foreground());
        if !signing_in {
            let id = ("mcp-sign-in", &item.id);
            if widgets::primary_button(ui, button, id, label, true).clicked() {
                self.begin_mcp_sign_in(item, wanted);
            }
        }
        let why =
            "The agent needs this sign-in to use the server. You'll finish it in your browser.";
        paragraph(ui, why, muted, CARD_PAD, width);
        if signing_in {
            self.mcp_sign_in_steps(ui, item, CARD_PAD, width);
        }
        let (foot, _) = ui.allocate_exact_size(Vec2::new(width, CARD_PAD - 8.0), Sense::hover());
        let card = Rect::from_min_max(head.min, foot.max);
        let stroke = Stroke::new(1.0, theme::alpha(theme::border(), 0.6));
        let radius = CornerRadius::same(14);
        let card =
            egui::epaint::RectShape::new(card, radius, theme::card(), stroke, StrokeKind::Inside);
        ui.painter().set(backdrop, card);
    }

    fn signing_in(&self, item: &TurnItem) -> bool {
        let flow = self.mcp_sign_ins.flow.as_ref();
        flow.is_some_and(|flow| flow.notice == item.id)
    }

    fn begin_mcp_sign_in(&mut self, item: &TurnItem, wanted: &Wanted) {
        let (key, payload) = self.mcp_sign_ins.begin(&item.id, wanted);
        self.send_request(key, "provider.mcpSignIn.start", payload);
    }

    /// The steps of the sign-in under way, `inset` from both sides.
    fn mcp_sign_in_steps(&mut self, ui: &mut Ui, item: &TurnItem, inset: f32, width: f32) {
        let Some(flow) = self.mcp_sign_ins.flow.as_mut() else {
            return;
        };
        let act = ui
            .push_id(("mcp-sign-in-steps", &item.id), |ui| {
                flow.exchange.steps(ui, inset, width)
            })
            .inner;
        match act {
            Some(Act::Cancel) => self.mcp_sign_ins.flow = None,
            Some(Act::Again) => {
                let wanted = flow.wanted.clone();
                self.begin_mcp_sign_in(item, &wanted);
            }
            Some(Act::Finish) => {
                if let Some((key, payload)) = self.mcp_sign_ins.finish() {
                    self.send_request(key, "provider.mcpSignIn.complete", payload);
                }
            }
            None => {}
        }
    }

    /// The answers to both requests; T3's toast once the server is signed in.
    pub(crate) fn mcp_sign_in_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        let Some(key) = key.strip_prefix(KEY) else {
            return false;
        };
        if let Some(server) = self.mcp_sign_ins.receive(key, result) {
            let title = format!("Signed in to {server}");
            self.toasts.add(Toast::new(Kind::Success, title));
        }
        true
    }
}

/// The page to approve on, opened or copied, and the field for the address it leads to.
fn page_step(ui: &mut Ui, exchange: &mut Exchange, inset: f32, width: f32) -> Option<Act> {
    let page = exchange.page.clone()?;
    let mut act = None;
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, BUTTON + 12.0), Sense::hover());
    let mut left = row.left() + inset;
    let mut button = |ui: &mut Ui, icon: &str, label: &str| {
        let size = Vec2::new(widgets::outline_button_width(ui, true, label), BUTTON);
        let rect = Rect::from_min_size(Pos2::new(left, row.top()), size);
        left = rect.right() + 8.0;
        let icon = Some((icon, theme::foreground()));
        widgets::outline_button(ui, rect, label, icon, label, CornerRadius::same(6))
    };
    let open = button(ui, "external-link", "Open sign-in page").on_hover_text(&page);
    if open.clicked() {
        widgets::open_external(&page);
    }
    if button(ui, "copy", "Copy link").clicked() {
        ui.ctx().copy_text(page);
    }

    let (block, _) = ui.allocate_exact_size(Vec2::new(width, 26.0 + FIELD + 12.0), Sense::hover());
    let block = block.shrink2(Vec2::new(inset, 0.0));
    let label = Rect::from_min_size(block.min, Vec2::new(block.width(), 20.0));
    let text_font = font(14.0, Weight::Regular);
    let name = "Address of the page your browser opened";
    widgets::text_in(ui, label, name, text_font.clone(), theme::foreground());
    let field = Rect::from_min_size(
        block.min + Vec2::new(0.0, 26.0),
        Vec2::new(block.width(), FIELD),
    );
    ui.painter().rect(
        field,
        CornerRadius::same(8),
        theme::background(),
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    // In its own child: the block's height alone moves the timeline on.
    let inner = field.shrink2(Vec2::new(11.0, 6.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    let edit = child.add(
        egui::TextEdit::singleline(&mut *exchange.callback)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .char_limit(CALLBACK_MAX)
            .interactive(exchange.step != Step::Finishing)
            .desired_width(inner.width())
            .font(text_font),
    );
    forget_typing(ui.ctx(), edit.id);
    if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        act = Some(Act::Finish);
    }
    act
}

/// "Cancel", and what comes next: "Try again" without a page, else "Finish sign-in".
fn footer(ui: &mut Ui, exchange: &Exchange, inset: f32, width: f32) -> Option<Act> {
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, BUTTON + 8.0), Sense::hover());
    let cancel = Vec2::new(widgets::outline_button_width(ui, false, "Cancel"), BUTTON);
    let cancel = Rect::from_min_size(row.min + Vec2::new(inset, 0.0), cancel);
    let radius = CornerRadius::same(6);
    let mut act = None;
    if widgets::outline_button(ui, cancel, "cancel", None, "Cancel", radius).clicked() {
        act = Some(Act::Cancel);
    }
    let (label, next, enabled) = if exchange.page.is_none() && exchange.failure.is_some() {
        ("Try again", Act::Again, true)
    } else {
        ("Finish sign-in", Act::Finish, exchange.ready())
    };
    let size = widgets::text_width(ui, label, font(12.0, Weight::Medium)).ceil() + 22.0;
    let button = Rect::from_min_size(
        Pos2::new(cancel.right() + 8.0, cancel.top()),
        Vec2::new(size, BUTTON),
    );
    if widgets::primary_button(ui, button, "next", label, enabled).clicked() {
        act = Some(next);
    }
    act
}

fn paragraph(ui: &mut Ui, text: &str, color: egui::Color32, inset: f32, width: f32) {
    let text_font = font(14.0, Weight::Regular);
    let galley = widgets::galley(ui, text, text_font, color, 20.0, width - 2.0 * inset);
    let size = Vec2::new(width, galley.size().y + 8.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.min + Vec2::new(inset, 0.0);
    ui.painter().galley(at, galley, color);
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, SyncSender};

    use egui_kittest::Harness;

    use super::*;
    use crate::protocol::{Action, Connection, Event, Route};
    use crate::ui::chat::notices::tests::{AT, click, find, load, showing, shows, texts};

    const PAGE: &str = "https://auth.example.com/authorize?state=1";
    const LANDED: &str = "http://localhost:4100/callback?code=abc";
    const SIGN_IN: &str = "provider.mcpSignIn.start";
    const COMPLETE: &str = "provider.mcpSignIn.complete";

    fn notice(fields: Value) -> Value {
        let mut all = json!({"message": "files needs a sign-in.", "level": "warning",
            "providerThreadId": "pt", "mcpSignIn": {"server": "files"}});
        for (key, value) in fields.as_object().expect("the notice's fields") {
            all[key] = value.clone();
        }
        all
    }

    /// The open thread with one notice, and a server that answers what the test says.
    struct Client {
        harness: Harness<'static, App>,
        actions: Receiver<Action>,
        events: SyncSender<Event>,
    }

    impl Client {
        fn new(fields: Value) -> Self {
            let mut harness = showing("system_notice", notice(fields));
            let (actions, events) = Self::connect(&mut harness);
            Self {
                harness,
                actions,
                events,
            }
        }

        fn connect(harness: &mut Harness<'static, App>) -> (Receiver<Action>, SyncSender<Event>) {
            let (connection, actions, events) = Connection::fake(crate::repaint(&harness.ctx));
            harness.state_mut().use_connection_for_tests(connection);
            (actions, events)
        }

        /// The connection drops, then another is made.
        fn lose_connection(&mut self) {
            let lost = Event::Disconnected("The server closed the connection".into());
            self.events.send(lost).expect("the client listens");
            self.harness.run_steps(3);
            assert!(!self.harness.state().connected());
        }

        fn reconnect(&mut self) {
            (self.actions, self.events) = Self::connect(&mut self.harness);
            self.harness.run_steps(3);
        }

        /// Another server, which holds the same thread and notice.
        fn change_server(&mut self) {
            self.harness.state_mut().forget_server();
            load(self.harness.state_mut(), "system_notice", notice(json!({})));
            self.reconnect();
        }

        /// The time to read what just came: what refuses a sign-in takes no press before
        /// (`request_wait.rs`).
        fn read(&mut self) {
            self.harness.run_steps(4);
        }

        fn click(&mut self, label: &str) {
            let (rect, _) = find(&self.harness, label)
                .unwrap_or_else(|| panic!("no {label}: {:?}", texts(&self.harness)));
            click(&mut self.harness, rect.center());
        }

        /// The sign-in requests sent since the last look: method, key and payload.
        fn requests(&mut self) -> Vec<(&'static str, String, Value)> {
            let sent = self.actions.try_iter().filter_map(|action| match action {
                Action::Request {
                    key,
                    method,
                    payload,
                } if key.starts_with(KEY) => Some((method, key, payload)),
                _ => None,
            });
            sent.collect()
        }

        /// The only one, of `method`: its key and payload.
        fn request(&mut self, method: &str) -> (String, Value) {
            let mut sent = self.requests();
            assert_eq!(sent.len(), 1, "{method}: {sent:?}");
            let (sent_method, key, payload) = sent.remove(0);
            assert_eq!(sent_method, method);
            (key, payload)
        }

        fn answer(&mut self, key: &str, result: Result<Value, String>) {
            let route = Route::Rpc(key.to_owned());
            let event = match result {
                Ok(value) => Event::Data(route, value),
                Err(error) => Event::Failed(route, error),
            };
            self.events.send(event).expect("the client listens");
            self.harness.run_steps(3);
        }

        fn shows(&self, text: &str) -> bool {
            shows(&self.harness, text)
        }

        fn paste(&mut self, text: &str) {
            let (label, _) = find(&self.harness, "Address of the page your browser opened")
                .expect("the field's label");
            let field = Pos2::new(label.left() + 20.0, label.top() + 40.0);
            click(&mut self.harness, field);
            self.harness.event(egui::Event::Paste(text.to_owned()));
            self.harness.run_steps(2);
        }
    }

    #[test]
    fn a_notice_signs_its_server_in() {
        let mut client = Client::new(json!({}));
        assert!(client.shows("files needs a sign-in."));
        client.click("Sign in");
        let (key, payload) = client.request(SIGN_IN);
        let target = json!({"threadId": "t", "providerThreadId": "pt", "server": "files"});
        assert_eq!(payload, target);
        assert!(client.shows("Starting the sign-in\u{2026}"));

        let page = json!({"authorizationUrl": PAGE, "signedInAt": null});
        client.answer(&key, Ok(page));
        assert!(client.shows("Open sign-in page"));
        // Nothing to send before an address is pasted.
        client.click("Finish sign-in");
        assert_eq!(client.requests(), Vec::new());

        client.paste(&format!(" {LANDED} "));
        client.click("Finish sign-in");
        let (key, payload) = client.request(COMPLETE);
        let mut sent = target.clone();
        sent["callbackUrl"] = LANDED.into();
        assert_eq!(payload, sent);

        // Refused: the page stays, to finish again.
        client.answer(&key, Err("The code has expired.".into()));
        assert!(client.shows("The code has expired."));
        client.click("Finish sign-in");
        let (key, _) = client.request(COMPLETE);
        client.answer(&key, Ok(json!({"signedInAt": AT})));
        assert!(client.shows("Signed in"), "{:?}", texts(&client.harness));
        assert!(!client.shows("Sign in"));
        let titles = client.harness.state().toasts.titles();
        assert!(titles.contains(&"Signed in to files"), "{titles:?}");
    }

    impl Client {
        /// The notice of `files` on a server with these `settings`.
        fn with_settings(settings: Value) -> Self {
            let mut client = Self::new(json!({}));
            client.harness.state_mut().state.config["settings"] = settings;
            client.harness.run_steps(2);
            client
        }

        /// What the session may do, as the server says it.
        fn may(&mut self, permissions: &[&str]) {
            let session = json!({"authenticated": true, "permissions": permissions});
            self.answer("auth-session", Ok(session));
        }

        /// The settings' changes sent since the last look: key and patch.
        fn patches(&mut self) -> Vec<(String, Value)> {
            let sent = self.actions.try_iter().filter_map(|action| match action {
                Action::Request {
                    key,
                    method: "server.updateSettings",
                    payload,
                } => Some((key, payload)),
                _ => None,
            });
            sent.collect()
        }
    }

    #[test]
    fn an_agent_s_own_server_is_turned_off_from_its_notice() {
        let settings = json!({"mcpServers": {}, "disabledAgentMcpServers": ["old"],
            "dismissedMcpSignIns": []});
        let mut client = Client::with_settings(settings);
        assert!(!client.shows("Don't ask again"));
        client.patches();
        client.read();
        client.click("Turn off");
        let mut sent = client.patches();
        assert_eq!(sent.len(), 1, "{sent:?}");
        let (key, payload) = sent.remove(0);
        // An older server takes the whole list.
        let patch = json!({"patch": {"disabledAgentMcpServers": ["old", "files"]}});
        assert_eq!(payload, patch);
        // Once, until it is answered.
        client.click("Turn off");
        assert!(client.patches().is_empty());
        client.answer(&key, Err("Not allowed.".into()));
        let titles = client.harness.state().toasts.titles();
        assert!(titles.contains(&"Couldn't turn files off"), "{titles:?}");
        assert!(client.shows("Sign in") && !client.shows("Turned off"));

        client.harness.state_mut().state.config["environment"]["capabilities"] =
            json!({"agentMcpServerUpdates": true});
        client.read();
        client.click("Turn off");
        let (key, payload) = client.patches().remove(0);
        let one = json!({"patch": {"setAgentMcpServerOff": {"name": "files", "off": true}}});
        assert_eq!(payload, one);
        client.answer(&key, Ok(json!({})));
        assert!(client.shows("Turned off"), "{:?}", texts(&client.harness));
        assert!(!client.shows("Sign in") && !client.shows("Turn off"));
    }

    #[test]
    fn a_server_the_environment_gives_is_asked_about_no_more() {
        let settings = json!({"mcpServers": {"files": {"enabled": true}},
            "disabledAgentMcpServers": [], "dismissedMcpSignIns": ["old"]});
        let mut client = Client::with_settings(settings);
        assert!(!client.shows("Turn off"));
        client.read();
        client.patches();
        client.click("Don't ask again");
        let (key, payload) = client.patches().remove(0);
        let patch = json!({"patch": {"dismissedMcpSignIns": ["old", "files"]}});
        assert_eq!(payload, patch);
        // The connection drops before the answer: it can be asked again.
        client.lose_connection();
        client.read();
        client.click("Don't ask again");
        client.reconnect();
        client.answer(&key, Ok(json!({})));
        assert!(client.shows("Don't ask again"));
        client.read();
        client.patches();
        client.click("Don't ask again");
        let (key, _) = client.patches().remove(0);
        client.answer(&key, Ok(json!({})));
        assert!(!client.shows("Don't ask again"));
        // It can still be signed in.
        assert!(client.shows("Sign in"));
    }

    /// A server that has neither setting refuses nothing, and is asked for nothing.
    #[test]
    fn an_older_server_s_notice_only_signs_in() {
        let mut client = Client::with_settings(json!({}));
        assert!(client.shows("Sign in"));
        assert!(!client.shows("Turn off") && !client.shows("Don't ask again"));
        assert!(
            client
                .patches()
                .iter()
                .all(|(key, _)| !key.starts_with("tools:"))
        );
    }

    #[test]
    fn a_session_is_offered_only_what_it_may_do() {
        let settings = json!({"mcpServers": {}, "disabledAgentMcpServers": []});
        let mut client = Client::with_settings(settings.clone());
        client.may(&["providers:manage"]);
        assert!(client.shows("Sign in") && !client.shows("Turn off"));
        client.may(&["providers:manage", "settings:write"]);
        assert!(client.shows("Sign in") && client.shows("Turn off"));
        client.may(&["orchestration:operate", "settings:write"]);
        assert!(client.shows("files needs a sign-in."));
        assert!(!client.shows("Sign in") && !client.shows("Turn off"));

        // The card says what is missing in its place.
        let mut client = Client::new(json!({"mcpSignIn": {"server": "files", "requested": true}}));
        client.may(&["orchestration:operate"]);
        assert!(client.shows("files needs a sign-in in Pluto"));
        assert!(!client.shows("Sign in") && !client.shows("Sign in to files"));
    }

    #[test]
    fn a_requested_sign_in_is_a_card_that_settles() {
        let mut client = Client::new(json!({"mcpSignIn": {"server": "files", "requested": true}}));
        assert!(client.shows("Sign in to files"));
        assert!(!client.shows("files needs a sign-in."));
        client.click("Sign in");
        let (key, _) = client.request(SIGN_IN);
        // The server found it signed in already.
        let done = json!({"authorizationUrl": null, "signedInAt": AT});
        client.answer(&key, Ok(done));
        assert!(client.shows("Signed in to files"));
        assert!(!client.shows("Sign in"));
    }

    #[test]
    fn a_failed_start_tries_again_and_a_cancelled_one_is_forgotten() {
        let mut client = Client::new(json!({}));
        client.click("Sign in");
        let (first, _) = client.request(SIGN_IN);
        client.answer(&first, Err("The agent is gone.".into()));
        assert!(client.shows("The agent is gone."));
        client.click("Try again");
        let (second, _) = client.request(SIGN_IN);
        assert_ne!(first, second);
        client.click("Cancel");
        assert!(client.shows("Sign in"));
        let page = json!({"authorizationUrl": PAGE, "signedInAt": null});
        client.answer(&second, Ok(page));
        assert!(!client.shows("Open sign-in page"));
    }

    #[test]
    fn a_start_whose_connection_drops_tries_again() {
        let mut client = Client::new(json!({}));
        client.click("Sign in");
        let (first, _) = client.request(SIGN_IN);
        client.lose_connection();
        assert!(!client.shows("Starting the sign-in\u{2026}"));
        assert!(client.shows(LOST), "{:?}", texts(&client.harness));
        client.reconnect();
        client.click("Try again");
        let (second, _) = client.request(SIGN_IN);
        assert_ne!(first, second);
        let page = json!({"authorizationUrl": PAGE, "signedInAt": null});
        client.answer(&second, Ok(page));
        assert!(client.shows("Open sign-in page"));
        assert!(!client.shows(LOST));

        // A step that waits for the user has nothing in flight to fail.
        client.lose_connection();
        assert!(client.shows("Open sign-in page"));
        assert!(!client.shows(LOST));
    }

    #[test]
    fn a_finish_whose_connection_drops_keeps_the_pasted_address() {
        let mut client = Client::new(json!({}));
        client.click("Sign in");
        let (key, _) = client.request(SIGN_IN);
        let page = json!({"authorizationUrl": PAGE, "signedInAt": null});
        client.answer(&key, Ok(page));
        client.paste(LANDED);
        client.click("Finish sign-in");
        client.request(COMPLETE);
        client.lose_connection();
        assert!(client.shows(LOST), "{:?}", texts(&client.harness));
        client.reconnect();
        client.click("Finish sign-in");
        let (_, payload) = client.request(COMPLETE);
        assert_eq!(payload["callbackUrl"], LANDED);
    }

    /// Its threads may have the same ids: a copy of the same database.
    #[test]
    fn another_server_knows_nothing_of_the_last_one_s_sign_ins() {
        // Signed in on the first server.
        let mut client = Client::new(json!({}));
        client.click("Sign in");
        let (key, _) = client.request(SIGN_IN);
        let done = json!({"authorizationUrl": null, "signedInAt": AT});
        client.answer(&key, Ok(done));
        assert!(client.shows("Signed in"));
        client.change_server();
        assert!(!client.shows("Signed in"));
        assert!(client.shows("Sign in"), "{:?}", texts(&client.harness));

        // Under way on the first server, with its code pasted.
        client.click("Sign in");
        let (key, _) = client.request(SIGN_IN);
        let page = json!({"authorizationUrl": PAGE, "signedInAt": null});
        client.answer(&key, Ok(page));
        client.paste(LANDED);
        client.change_server();
        assert!(!client.shows("Finish sign-in"));
        assert!(client.shows("Sign in"), "{:?}", texts(&client.harness));
    }

    #[test]
    fn only_a_web_page_is_offered() {
        for page in [
            json!("javascript:alert(1)"),
            json!("file:///etc/passwd"),
            json!(""),
            json!(3),
        ] {
            let mut client = Client::new(json!({}));
            client.click("Sign in");
            let (key, _) = client.request(SIGN_IN);
            let answer = json!({"authorizationUrl": page, "signedInAt": null});
            client.answer(&key, Ok(answer));
            assert!(!client.shows("Open sign-in page"), "{page}");
            assert!(client.shows("Try again"), "{page}");
        }
    }

    #[test]
    fn a_notice_that_asks_for_no_sign_in_has_no_button() {
        for fields in [
            json!({"mcpSignIn": null}),
            json!({"mcpSignIn": {}}),
            json!({"mcpSignIn": {"server": ""}}),
            json!({"mcpSignIn": "files"}),
            json!({"providerThreadId": null}),
        ] {
            let client = Client::new(fields.clone());
            assert!(client.shows("files needs a sign-in."), "{fields}");
            assert!(!client.shows("Sign in"), "{fields}");
        }
    }

    #[test]
    fn a_newer_notice_asks_again() {
        let wanted = |at: &str| {
            let item = json!({"type": "system_notice", "threadId": "t", "providerThreadId": "pt",
                "updatedAt": at, "mcpSignIn": {"server": "files"}});
            let item: TurnItem = serde_json::from_value(item).expect("an item");
            Wanted::of(&item).expect("a sign-in")
        };
        let mut all = McpSignIns::default();
        assert!(!all.done(&wanted(AT)));
        let (key, _) = all.begin("i", &wanted(AT));
        let key = key.strip_prefix(KEY).expect("the key");
        let done = json!({"signedInAt": "2026-12-01T11:00:00.000Z"});
        assert_eq!(all.receive(key, &Ok(done)).as_deref(), Some("files"));
        assert!(all.done(&wanted(AT)));
        assert!(!all.done(&wanted("2026-12-01T12:00:00.000Z")));
        assert!(!all.done(&wanted("")));
        // A key or an answer that says nothing changes nothing.
        assert_eq!(all.receive("nonsense", &Ok(json!({}))), None);
    }

    /// Both choices are in the window, from the narrowest to the widest.
    #[test]
    fn the_choices_fit_every_width() {
        for width in [360.0, 720.0, 1440.0] {
            let settings = json!({"mcpServers": {}, "disabledAgentMcpServers": []});
            let mut client = Client::with_settings(settings);
            client.harness.set_size(egui::vec2(width, 800.0));
            client.harness.run_steps(4);
            for wanted in ["Sign in", "Turn off"] {
                let (rect, _) = find(&client.harness, wanted).expect(wanted);
                assert!(
                    rect.left() > 0.0 && rect.right() < width,
                    "{wanted} at {width}"
                );
            }
            if let Ok(folder) = std::env::var("PLUTO_PANEL_SNAPSHOT_DIR") {
                let picture = client.harness.render().expect("the picture");
                let file = std::path::Path::new(&folder).join(format!("sign-in-{width}.png"));
                picture.save(file).expect("the file");
            }
        }
    }
}
