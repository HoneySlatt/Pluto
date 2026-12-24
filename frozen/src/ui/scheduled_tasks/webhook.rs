//! What the editor shows of a task that a web address starts (`WebhookEndpointField`,
//! `WebhookFiltersField` and the webhook part of `ScheduledTaskEditorDialog`): the address and its
//! rotation, the placeholders of the prompt, the filters, the keys against repeats and the
//! signature. `pluto_core::webhook_tasks` has the rules.
//!
//! The address is a credential, so it is masked until it is asked for. The secret goes one way:
//! the server never says it, and what is typed is forgotten with the dialog.

use std::time::Duration;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType,
};
use pluto_core::webhook_tasks::{
    self, Address, ENCODINGS, Endpoint, Filter, MAX_FILTERS, OPS, Op, RULES_CAPABILITY, Test,
    denied,
};
use serde_json::{Value, json};

use super::parts::{
    CONTROL, Field, GAP, label, labeled, line, note, pair, select, switch_line, warning,
};
use super::{Draft, Mode, Rotation, is_webhook};
use crate::app::App;
use crate::theme;
use crate::ui::secret_field::{forget_typing, forget_undo};
use crate::ui::settings_parts::{BUTTON, Button, Look, icon_button};

/// How long a button says "Copied", in seconds.
const COPIED: f64 = 2.0;

const PLACEHOLDERS: &str = "Each request runs the prompt. Use {{body.path}}, {{headers.name}}, \
    {{query.name}}, {{body}} or {{request}} in the prompt; only what it names reaches the agent.";
const EXAMPLE: &str = "For example, {{body.issue.title}} becomes the title of the issue in the \
    request's body, or nothing when it has none. A header or a query value that you name goes to \
    the agent as it came, secrets included.";
const FRAMED: &str = "The agent is told not to trust what came with a request.";
const UNFRAMED: &str = "This server puts what came with a request into the prompt as if you had \
    written it: the agent is not told to distrust it.";
const NO_RULES: &str = "Filters and keys against repeated requests need a newer server.";

/// What the server has, now, of the task that the editor is open on.
pub(super) struct Live {
    pub task: Option<Value>,
    /// Why nothing can be changed.
    pub stopped: Option<&'static str>,
    /// Why the organization refuses webhook tasks.
    pub denied: Option<String>,
    /// It takes filters and keys against repeats. It has told agents what came with a request, and
    /// not to trust it, for longer.
    takes_rules: bool,
    /// Where the task can be called; none while it is no webhook.
    addresses: Vec<Address>,
    has_secret: bool,
    /// The access of the thread that the task is tied to, when this client has that thread.
    thread_access: Option<String>,
}

impl Live {
    /// The task is a webhook on the server.
    pub fn listens(&self) -> bool {
        self.task.as_ref().is_some_and(is_webhook)
    }

    /// Whether the policy leaves nothing of the task to edit: it is on, and may not be.
    pub fn refused(&self, draft: &Draft) -> bool {
        self.denied.is_some() && draft.timing.mode == Mode::Webhook && draft.enabled
    }

    /// Its address can be replaced.
    pub fn rotates(&self) -> bool {
        self.stopped.is_none() && !self.addresses.is_empty()
    }

    /// A text of the task as the server has it.
    fn text(&self, key: &str) -> Option<&str> {
        self.task.as_ref()?[key].as_str()
    }
}

fn secret_id() -> Id {
    Id::new("scheduled-task-signature-secret")
}

fn filter_path_id(index: usize) -> Id {
    Id::new(("scheduled-task-filter-path", index))
}

fn filter_value_id(index: usize) -> Id {
    Id::new(("scheduled-task-filter-value", index))
}

impl Draft {
    /// Forgets the secret typed. Returns whether there was one.
    pub(super) fn forget_secret(&mut self) -> bool {
        !std::mem::take(&mut self.webhook.secret).is_empty()
    }

    /// Whether the secret that a dropped connection took is still needed. Without it, a save would
    /// keep the one stored, or none, and say nothing.
    pub(super) fn lacks_secret(&self) -> bool {
        self.secret_lost && self.timing.mode == Mode::Webhook && self.webhook.signed
    }

    /// The schedule to send, `live` being the task as the server has it.
    pub(super) fn schedule_to_send(&self, live: &Live) -> Result<Value, String> {
        let schedule = self.schedule()?;
        if self.timing.mode != Mode::Webhook {
            return Ok(schedule);
        }
        // A server that has some takes them, whatever it says of itself.
        let stored_rules = || webhook_tasks::Draft::read(self.stored()).has_rules();
        if !live.takes_rules && self.webhook.has_rules() && !stored_rules() {
            // An older server drops them without a word: every request would run.
            return Err(format!("{NO_RULES} Remove them, or update it."));
        }
        self.webhook.to_send(schedule, live.task.as_ref())
    }
}

impl App {
    pub(super) fn scheduled_task_live(&self, draft: &Draft) -> Live {
        let listed = self.scheduled_task_list();
        let task = draft.editing.as_ref();
        let task = task.and_then(|id| self.scheduled.task(id));
        let endpoint = task
            .filter(|task| is_webhook(task))
            .and_then(Endpoint::read);
        let threads = &self.state.threads;
        let thread = draft.thread_id.as_ref();
        let thread = thread.and_then(|id| threads.iter().find(|thread| thread.id == *id));
        let stopped = if !self.connected() {
            Some("Not connected to the server.")
        } else if !self.access.may("orchestration:operate") {
            Some("This connection does not have the orchestration:operate scope.")
        } else if draft.editing.is_none() || task.is_some() {
            None
        } else if matches!(listed, Some(Ok(_))) {
            Some("This scheduled task no longer exists.")
        } else {
            Some("Could not load scheduled tasks.")
        };
        Live {
            stopped,
            denied: denied(&self.state.config),
            takes_rules: self.capability(RULES_CAPABILITY),
            addresses: endpoint.as_ref().map_or_else(Vec::new, |endpoint| {
                endpoint.addresses(&self.connect.server, &self.state.config)
            }),
            has_secret: endpoint.is_some_and(|endpoint| endpoint.has_secret),
            thread_access: thread.map(|thread| thread.runtime_mode.clone()),
            task: task.cloned(),
        }
    }

    /// `scheduledTasks.rotateWebhookToken`, once it is confirmed.
    pub(super) fn rotate_webhook(&mut self, draft: &mut Draft) {
        let Some(id) = &draft.editing else {
            return;
        };
        let (request, input) = (self.scheduled.next_request(), json!({"id": id}));
        draft.error = None;
        draft.rotation = Some(Rotation::Sent(request));
        self.send_request(
            format!("scheduled-rotate:{request}"),
            "scheduledTasks.rotateWebhookToken",
            input,
        );
    }
}

/// The webhook's part of the form.
pub(super) fn fields(ui: &mut Ui, draft: &mut Draft, live: &Live, open: &mut Option<String>) {
    let muted = theme::muted_foreground();
    unattended(ui, draft, live);
    if live.text("gateScript").is_some_and(|gate| !gate.is_empty()) {
        ui.add_space(8.0);
        let text = "This task's gate script does not check requests: every accepted one runs.";
        warning(ui, text);
    }
    ui.add_space(GAP);
    addresses(ui, draft, live);
    ui.add_space(GAP);
    note(ui, PLACEHOLDERS, 12.0, muted);
    ui.add_space(6.0);
    note(ui, EXAMPLE, 12.0, muted);
    ui.add_space(6.0);
    if live.takes_rules {
        note(ui, FRAMED, 12.0, muted);
    } else {
        warning(ui, UNFRAMED);
    }
    ui.add_space(GAP);
    if live.takes_rules || draft.webhook.has_rules() {
        filters(ui, draft, open);
        ui.add_space(GAP);
        repeats(ui, draft);
    } else {
        note(ui, NO_RULES, 12.0, muted);
    }
    ui.add_space(GAP);
    signature(ui, draft, live, open);
}

/// Said wherever a task is, or becomes, a webhook: nobody waits for what it starts.
fn unattended(ui: &mut Ui, draft: &Draft, live: &Live) {
    // A task that moves to another project leaves its thread behind.
    let stays = live.text("projectId") == Some(draft.project_id.as_str());
    let tied = draft.thread_id.is_some() && stays;
    let own = Some(draft.runtime_mode.as_str());
    let (started, access) = if tied {
        // A run there has the thread's access, whatever the task's is.
        let access = live.thread_access.as_deref();
        (
            "An accepted request runs the agent in this task's thread",
            access,
        )
    } else if let Some("continue" | "fresh_session") = live.text("threadMode") {
        (
            "The first accepted request starts a thread, and the others go on in it,",
            own,
        )
    } else {
        ("An accepted request starts a thread", own)
    };
    let access = match access {
        Some("full-access") => ", and the agent acts without asking",
        Some(_) => "",
        None => ", with that thread's own access",
    };
    let text = format!(
        "{started} with nobody watching{access}. Whoever has the URL can send one: require a \
         signature when the sender can sign."
    );
    warning(ui, &text);
}

/// Said when a task that was a webhook becomes another kind.
pub(super) fn leaving(ui: &mut Ui) {
    warning(
        ui,
        "Saving ends this task's webhook URL, its secret and its filters. If it becomes a webhook \
         again, it gets another URL.",
    );
}

/// The addresses, masked until they are asked for, each with what copies it and who can call it:
/// the one on the server as this client reaches it, with what shows them all and what replaces
/// them, then the server's others.
fn addresses(ui: &mut Ui, draft: &mut Draft, live: &Live) {
    let muted = theme::muted_foreground();
    label(ui, "Webhook URL", "");
    if live.addresses.is_empty() {
        let why = if live.listens() {
            "The server shows the URL only to a connection with the orchestration:operate scope."
        } else {
            "The URL appears after you save. Edit the task again to copy it."
        };
        note(ui, why, 12.0, muted);
        return;
    }
    let time = ui.input(|i| i.time);
    let copied = draft.copied.filter(|(_, at)| time - at < COPIED);
    if let Some((_, at)) = copied {
        let left = Duration::from_secs_f64(COPIED - (time - at));
        ui.ctx().request_repaint_after(left);
    }
    // What is being replaced would be dead by the time it is used.
    let sent = matches!(draft.rotation, Some(Rotation::Sent(_)));
    let mut copy = None;
    for (index, address) in live.addresses.iter().enumerate() {
        if index > 0 {
            ui.add_space(12.0);
        }
        let done = copied.is_some_and(|(last, _)| last == index);
        let end = url(ui, index, address, draft.address_shown);
        let clicked = if index == 0 {
            show_all(ui, end, &mut draft.address_shown);
            ui.add_space(8.0);
            let at = line(ui, BUTTON).min;
            let clicked = copy_button(ui, at, done, !sent);
            let after = Button::new("Copied", Look::Outline).icon("check").width(ui) + 4.0;
            rotate_button(ui, at + Vec2::new(after, 0.0), draft, live);
            clicked
        } else {
            let icon = if done { "check" } else { "copy" };
            let name = format!("Copy the webhook URL at {}", address.host());
            let id = Id::new(("scheduled-task-copy-url", index));
            icon_button(ui, end, id, icon, &name, !sent).clicked()
        };
        if clicked {
            copy = Some((index, address));
        }
        ui.add_space(8.0);
        note(ui, address.reach.told(), 12.0, muted);
    }
    if let Some((index, address)) = copy {
        ui.ctx().copy_text(address.text.clone());
        draft.copied = Some((index, time));
    }
    // Of no use once a service on the internet may reach one of them.
    let advice = live.addresses.iter().map(|address| address.reach.advice());
    let advice: Option<Vec<_>> = advice.collect();
    if let Some(advice) = advice.as_ref().and_then(|advice| advice.first()) {
        ui.add_space(4.0);
        note(ui, advice, 12.0, muted);
    }
}

/// One address in its frame, whole when it is `shown`. Returns the place at its end, for a button.
fn url(ui: &mut Ui, index: usize, address: &Address, shown: bool) -> Rect {
    let shown = if shown {
        address.text.clone()
    } else {
        address.masked()
    };
    // Laid out here rather than by `widgets::galley`, which keeps the texts it laid out after they
    // are gone from the screen.
    let mut job = LayoutJob::default();
    let format = TextFormat {
        line_height: Some(18.0),
        ..TextFormat::simple(theme::mono(12.0), theme::foreground())
    };
    job.append(&shown, 0.0, format);
    let width = ui.available_width();
    job.wrap.max_width = width - 24.0 - BUTTON;
    job.wrap.break_anywhere = true;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let frame = line(ui, galley.size().y + 14.0);
    ui.painter().rect(
        frame,
        CornerRadius::same(theme::CONTROL_RADIUS),
        theme::overlay(0.03),
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    let place = Rect::from_min_size(frame.min + Vec2::new(10.0, 7.0), galley.size());
    ui.painter()
        .galley(place.min, galley, theme::muted_foreground());
    // Not `paint_text`, which would make an id of the address.
    let read = ui.interact(place, ui.id().with(("webhook-url", index)), Sense::hover());
    read.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &shown));
    let end = Pos2::new(frame.right() - BUTTON - 4.0, frame.top() + 4.0);
    Rect::from_min_size(end, Vec2::splat(BUTTON))
}

fn show_all(ui: &mut Ui, place: Rect, shown: &mut bool) {
    let (icon, name) = if *shown {
        ("eye-off", "Hide the webhook URL")
    } else {
        ("eye", "Show the webhook URL")
    };
    let id = Id::new("scheduled-task-show-url");
    if icon_button(ui, place, id, icon, name, true).clicked() {
        *shown = !*shown;
    }
}

fn copy_button(ui: &Ui, at: Pos2, done: bool, enabled: bool) -> bool {
    let copy = if done {
        Button::new("Copied", Look::Outline).icon("check")
    } else {
        Button::new("Copy", Look::Outline).icon("copy")
    };
    let copy = copy.named("Copy the webhook URL").enabled(enabled);
    copy.show(ui, at, Id::new("scheduled-task-copy-url"))
        .clicked()
}

fn rotate_button(ui: &Ui, at: Pos2, draft: &mut Draft, live: &Live) {
    let sent = matches!(draft.rotation, Some(Rotation::Sent(_)));
    let words = if sent { "Rotating\u{2026}" } else { "Rotate" };
    let rotate = Button::new(words, Look::Outline)
        .icon("refresh-cw")
        .named("Rotate the webhook URL")
        .enabled(!sent && live.rotates())
        .show(ui, at, Id::new("scheduled-task-rotate"));
    if rotate.clicked() {
        draft.rotation = Some(Rotation::Asked);
        // It has the keyboard back when what it opens closes.
        rotate.request_focus();
    }
}

fn filters(ui: &mut Ui, draft: &mut Draft, open: &mut Option<String>) {
    let muted = theme::muted_foreground();
    label(ui, "Filters", "");
    if draft.webhook.unread.filters {
        let text = "This version cannot read this task's filters. They stay as they are.";
        note(ui, text, 12.0, muted);
        return;
    }
    let text = "Run only when every filter matches. Other requests are logged as filtered. \
                Separate \u{201c}is one of\u{201d} values with commas; a value can't contain a \
                comma.";
    note(ui, text, 12.0, muted);
    ui.add_space(8.0);
    let filters = &mut draft.webhook.filters;
    let mut removed = None;
    for (index, filter) in filters.iter_mut().enumerate() {
        let number = index + 1;
        let first = line(ui, CONTROL);
        let path = Rect::from_min_max(
            first.min,
            Pos2::new(first.right() - CONTROL - 8.0, first.bottom()),
        );
        match filter.test {
            Test::Unread => unread_filter(ui, path, filter),
            Test::Known(op) => {
                let field = Field {
                    id: filter_path_id(index),
                    name: &format!("Filter {number} path"),
                    example: "body.action",
                    secret: false,
                };
                field.show(ui, path, &mut filter.path);
                ui.add_space(8.0);
                let second = line(ui, CONTROL);
                let split = second.left() + (second.width() * 0.45).min(176.0);
                let test = Rect::from_min_max(second.min, Pos2::new(split, second.bottom()));
                let menu = format!("scheduled-filter-test-{index}");
                let choices = OPS.map(|other| (other.label(), other == op));
                let name = format!("Filter {number} test");
                if let Some(chosen) = select(ui, test, open, &menu, &name, op.label(), &choices) {
                    filter.test = Test::Known(OPS[chosen]);
                }
                let example = match op {
                    Op::Exists => None,
                    Op::In => Some("opened, reopened"),
                    Op::Equals | Op::NotEquals | Op::StartsWith => Some("opened"),
                };
                if let Some(example) = example {
                    let field = Field {
                        id: filter_value_id(index),
                        name: &format!("Filter {number} value"),
                        example,
                        secret: false,
                    };
                    let value = Pos2::new(split + 8.0, second.top());
                    let value = Rect::from_min_max(value, second.max);
                    field.show(ui, value, &mut filter.value);
                }
            }
        }
        let bin = Pos2::new(first.right() - CONTROL, first.top());
        let bin = Rect::from_min_size(bin, Vec2::splat(CONTROL));
        let id = Id::new(("scheduled-task-filter-remove", index));
        let name = format!("Remove filter {number}");
        if icon_button(ui, bin, id, "trash-2", &name, true).clicked() {
            removed = Some(index);
        }
        ui.add_space(12.0);
    }
    let add = Id::new("scheduled-task-filter-add");
    if let Some(index) = removed {
        filters.remove(index);
        // What was typed in a row must not come back, by an undo, in the one that takes its place.
        for index in index..=filters.len() {
            forget_undo(ui.ctx(), filter_path_id(index));
            forget_undo(ui.ctx(), filter_value_id(index));
        }
        ui.memory_mut(|memory| memory.request_focus(add));
    }
    let at = line(ui, BUTTON).min;
    let button = Button::new("Add filter", Look::Outline)
        .icon("plus")
        .enabled(filters.len() < MAX_FILTERS);
    if button.show(ui, at, add).clicked() {
        filters.push(Filter::default());
        ui.memory_mut(|memory| memory.request_focus(filter_path_id(filters.len() - 1)));
        // A screen reader must never be told of a control that is not drawn yet.
        ui.ctx().request_discard("a filter was added");
    }
}

/// A filter that this client cannot read: it can only be kept or removed.
fn unread_filter(ui: &Ui, rect: Rect, filter: &Filter) {
    let (test, path) = (filter.unread_name(), filter.path.as_str());
    let path = if path.is_empty() { "no path" } else { path };
    let text = format!("Unknown filter, kept as it is: {path}, {test}");
    let regular = theme::font(12.0, theme::Weight::Regular);
    let id = Id::new(("scheduled-task-filter-unread", &text));
    let muted = theme::muted_foreground();
    crate::ui::settings_parts::told(ui, rect, id, &text, regular, muted, None);
}

fn repeats(ui: &mut Ui, draft: &mut Draft) {
    let muted = theme::muted_foreground();
    let webhook = &mut draft.webhook;
    if webhook.unread.repeats {
        label(ui, "Repeated requests", "");
        let text = "This version cannot read what this task does of repeated requests. It stays \
                    as it is.";
        note(ui, text, 12.0, muted);
        return;
    }
    let replay = Field {
        id: Id::new("scheduled-task-replay-key"),
        name: "Duplicate request key",
        example: "{{headers.delivery-id}}",
        secret: false,
    };
    let hint = "template, optional";
    labeled(ui, replay.name, hint, &replay, &mut webhook.replay_key);
    ui.add_space(6.0);
    let text = "Requests with the same key run only once within 7 days.";
    note(ui, text, 12.0, muted);
    ui.add_space(GAP);
    let coalesce = Field {
        id: Id::new("scheduled-task-coalesce-key"),
        name: "Coalesce key",
        example: "{{body.id}}",
        secret: false,
    };
    let window = Field {
        id: Id::new("scheduled-task-coalesce-window"),
        name: "Coalesce window",
        example: "120",
        secret: false,
    };
    pair(ui, |ui, index| match index {
        0 => labeled(
            ui,
            coalesce.name,
            hint,
            &coalesce,
            &mut webhook.coalesce_key,
        ),
        _ => labeled(
            ui,
            window.name,
            "seconds, 10\u{2013}3600",
            &window,
            &mut webhook.coalesce_window,
        ),
    });
    ui.add_space(6.0);
    let text = "Coalescing runs the latest payload once when the window from the first delivery \
                closes. Empty keys run normally.";
    note(ui, text, 12.0, muted);
}

fn signature(ui: &mut Ui, draft: &mut Draft, live: &Live, open: &mut Option<String>) {
    let webhook = &mut draft.webhook;
    if webhook.unread.signature {
        label(ui, "Require signature", "");
        let text = "This version cannot read how this task checks signatures. It stays as it is.";
        note(ui, text, 12.0, theme::muted_foreground());
        return;
    }
    switch_line(
        ui,
        "scheduled-signature",
        "Require signature",
        "Reject requests without a valid HMAC-SHA256 signature of the body.",
        &mut webhook.signed,
    );
    if !webhook.signed {
        if live.has_secret {
            ui.add_space(6.0);
            let text = "Saving forgets the stored secret.";
            note(ui, text, 12.0, theme::muted_foreground());
        }
        return;
    }
    ui.add_space(12.0);
    let header = Field {
        id: Id::new("scheduled-task-signature-header"),
        name: "Signature header",
        example: "x-hub-signature-256",
        secret: false,
    };
    let prefix = Field {
        id: Id::new("scheduled-task-signature-prefix"),
        name: "Signature prefix",
        example: "None",
        secret: false,
    };
    pair(ui, |ui, index| match index {
        0 => labeled(ui, "Header", "", &header, &mut webhook.header),
        _ => labeled(ui, "Prefix", "", &prefix, &mut webhook.prefix),
    });
    ui.add_space(12.0);
    let secret = Field {
        id: secret_id(),
        name: "Signature secret",
        example: if live.has_secret && !draft.secret_lost {
            "Unchanged"
        } else {
            "Shared secret"
        },
        secret: true,
    };
    pair(ui, |ui, index| match index {
        0 => {
            label(ui, "Encoding", "");
            let choices = ENCODINGS.map(|encoding| (encoding, encoding == webhook.encoding));
            let rect = line(ui, CONTROL);
            let (menu, name) = ("scheduled-signature-encoding", "Signature encoding");
            let chosen = select(ui, rect, open, menu, name, &webhook.encoding, &choices);
            if let Some(chosen) = chosen {
                webhook.encoding = ENCODINGS[chosen].into();
            }
        }
        _ => {
            labeled(ui, "Secret", "", &secret, &mut webhook.secret);
            forget_typing(ui.ctx(), secret_id());
        }
    });
    if !webhook.secret.trim().is_empty() {
        draft.secret_lost = false;
    }
    ui.add_space(6.0);
    let text = "The secret is stored on the server and never shown again.";
    note(ui, text, 12.0, theme::muted_foreground());
}
