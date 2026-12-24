//! The requests that a webhook task received (`WebhookDeliveriesDialog`): the list, then one of
//! them. They are asked for as the dialog opens and on "Refresh", never followed.

use chrono::{DateTime, Utc};
use eframe::egui::{
    Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Ui, Vec2, WidgetInfo, WidgetType,
};
use pluto_core::webhook_tasks::{self as wire, Delivery, Summary, Tone};
use serde_json::Value;

use super::parts::{Dialog, Said, line, note, read_only};
use crate::app::App;
use crate::protocol::{NO_RECEIPT, UNKNOWN_REQUEST};
use crate::theme::{self, Weight, font};
use crate::ui::settings::format_bytes;
use crate::ui::settings_parts::{clamped, hairline, show_focus};
use crate::ui::widgets;

const DROPPED: &str = "The connection dropped before the answer came. Refresh to ask again.";

/// The dialog's state.
pub(super) struct Deliveries {
    task: String,
    title: String,
    list: Loading<wire::Deliveries>,
    /// The request opened, by its id.
    opened: Option<(String, Loading<Delivery>)>,
    /// The one opened last: the keyboard goes back to it.
    left: Option<String>,
}

/// An answer asked for, by the number of its request, and what came last.
struct Loading<T> {
    asked: Option<u64>,
    got: Option<T>,
    failure: Option<String>,
}

impl<T> Loading<T> {
    fn new(request: u64) -> Self {
        Self {
            asked: Some(request),
            got: None,
            failure: None,
        }
    }

    /// Takes the answer to `request`. One that came too late changes nothing.
    fn take(
        &mut self,
        request: u64,
        answer: &Result<Value, String>,
        read: impl FnOnce(&Value) -> Result<T, String>,
    ) {
        if self.asked != Some(request) {
            return;
        }
        self.asked = None;
        match answer.as_ref().map_err(String::clone).and_then(read) {
            Ok(got) => {
                self.got = Some(got);
                self.failure = None;
            }
            Err(error) => self.failure = Some(told(&error)),
        }
    }

    /// The connection is lost: the answer will not come.
    fn lose(&mut self) {
        if self.asked.take().is_some() {
            self.failure = Some(DROPPED.into());
        }
    }
}

/// What a failure to read says. Nothing was asked to change, so that nothing may have.
fn told(error: &str) -> String {
    match error {
        NO_RECEIPT => DROPPED.into(),
        UNKNOWN_REQUEST => {
            "This server is too old to show the requests it received. Update it to see them.".into()
        }
        error => error.into(),
    }
}

impl Deliveries {
    pub(super) fn lose_connection(&mut self) {
        self.list.lose();
        if let Some((_, delivery)) = &mut self.opened {
            delivery.lose();
        }
    }
}

enum Act {
    Open(String),
    Back,
    Refresh,
}

impl App {
    pub(super) fn open_scheduled_deliveries(&mut self, task: &str) {
        let listed = self
            .scheduled_task_list()
            .and_then(|list| list.as_ref().ok());
        let task = listed.and_then(|tasks| tasks.iter().find(|listed| listed["id"] == task));
        let Some(task) = task else {
            return;
        };
        let text = |key: &str| task[key].as_str().unwrap_or_default().to_owned();
        let (id, title) = (text("id"), text("title"));
        let request = self.ask_deliveries(&id);
        self.scheduled.deliveries = Some(Deliveries {
            task: id,
            title,
            list: Loading::new(request),
            opened: None,
            left: None,
        });
    }

    fn ask_deliveries(&mut self, task: &str) -> u64 {
        let request = self.scheduled.next_request();
        self.send_request(
            format!("scheduled-deliveries:{request}"),
            "scheduledTasks.listWebhookDeliveries",
            wire::deliveries_input(task),
        );
        request
    }

    pub(super) fn deliveries_result(&mut self, request: u64, answer: &Result<Value, String>) {
        if let Some(shown) = &mut self.scheduled.deliveries {
            shown.list.take(request, answer, wire::Deliveries::read);
        }
    }

    pub(super) fn delivery_result(&mut self, request: u64, answer: &Result<Value, String>) {
        let shown = self.scheduled.deliveries.as_mut();
        if let Some((_, delivery)) = shown.and_then(|shown| shown.opened.as_mut()) {
            delivery.take(request, answer, Delivery::read);
        }
    }

    pub(super) fn scheduled_deliveries_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(mut shown) = self.scheduled.deliveries.take() else {
            return;
        };
        let (connected, now) = (self.connected(), self.now);
        let task = self.scheduled.task(&shown.task);
        let failed = task.and_then(|task| Failed::of(task, shown.list.got.as_ref()?));
        let opened = shown.opened.is_some();
        let failure = match &shown.opened {
            Some((_, delivery)) => delivery.failure.as_deref(),
            None => shown.list.failure.as_deref(),
        };
        let title = format!("Deliveries \u{b7} {}", shown.title);
        let first = if opened {
            ("Back", true)
        } else {
            ("Refresh", shown.list.asked.is_none() && connected)
        };
        let dialog = Dialog {
            id: "scheduled-deliveries",
            page: shown.opened.as_ref().map_or("list", |(id, _)| id),
            title: &title,
            about: "Recent requests to this task's webhook URL.",
            width: 672.0,
            closes: true,
            covered: false,
            notice: None,
            problem: failure,
            buttons: [first, ("Done", true)],
        };
        let mut act = None;
        let said = dialog.show(ui, screen, |ui| {
            if let Some((_, delivery)) = &shown.opened {
                match &delivery.got {
                    Some(delivery) => detail(ui, delivery, now, failed.as_ref()),
                    None if delivery.asked.is_some() => quiet(ui, "Loading delivery\u{2026}"),
                    None => {}
                }
                return None;
            }
            match &shown.list.got {
                Some(list) => {
                    let left = shown.left.as_deref();
                    rows(ui, list, now, failed.as_ref(), left, &mut act)
                }
                None if shown.list.asked.is_some() => {
                    quiet(ui, "Loading deliveries\u{2026}");
                    None
                }
                None => None,
            }
        });
        match said {
            Some(Said::Close | Said::Button(1)) => return,
            Some(Said::Button(_)) if opened => act = Some(Act::Back),
            Some(Said::Button(_)) => act = Some(Act::Refresh),
            None => {}
        }
        match act {
            Some(Act::Open(id)) => {
                let request = self.scheduled.next_request();
                self.send_request(
                    format!("scheduled-delivery:{request}"),
                    "scheduledTasks.getWebhookDelivery",
                    wire::delivery_input(&shown.task, &id),
                );
                shown.left = Some(id.clone());
                shown.opened = Some((id, Loading::new(request)));
            }
            Some(Act::Back) => shown.opened = None,
            Some(Act::Refresh) => shown.list.asked = Some(self.ask_deliveries(&shown.task)),
            None => {}
        }
        self.scheduled.deliveries = Some(shown);
    }
}

/// The run that a request started, as it seems, and that failed: the server accepts a request
/// before it knows.
struct Failed {
    request: String,
    words: String,
}

impl Failed {
    fn of(task: &Value, list: &wire::Deliveries) -> Option<Self> {
        let (request, error) = list.failed_run(task)?;
        let error = error.map_or(".".to_owned(), |error| format!(": {error}"));
        Some(Self {
            request: request.to_owned(),
            // True of whichever request it was.
            words: format!("The task's last run, which began after this request, failed{error}"),
        })
    }

    /// What to say of `request`, when it is the one.
    fn words(&self, request: &Summary) -> Option<&str> {
        (self.request == request.id).then_some(&self.words)
    }
}

fn quiet(ui: &mut Ui, text: &str) {
    note(ui, text, 14.0, theme::muted_foreground());
}

fn row_id(delivery: &str) -> Id {
    Id::new(("scheduled-delivery", delivery))
}

fn when(delivery: &Summary, now: DateTime<Utc>) -> String {
    match widgets::relative_time(&delivery.received_at, now).as_str() {
        "" => "at an unknown time".into(),
        "now" => "just now".into(),
        ago => format!("{ago} ago"),
    }
}

/// The badge's words and surface.
fn colors(tone: Tone) -> (Color32, Color32) {
    let (words, surface) = match tone {
        Tone::Good => (theme::EMERALD_300, theme::EMERALD_500),
        Tone::Held => (theme::warning_foreground(), theme::warning()),
        Tone::Bad => (theme::error_foreground(), theme::error()),
        Tone::Plain => return (theme::foreground(), theme::overlay(0.08)),
    };
    (words, theme::alpha(surface, 0.12))
}

/// What became of a request, on its color. Returns where the badge ends.
fn badge(ui: &Ui, at: Pos2, delivery: &Summary) -> f32 {
    let (words, surface) = colors(delivery.tone());
    let (label, medium) = (delivery.label(), font(12.0, Weight::Medium));
    // The server's own word for an outcome this client does not know may be of any length.
    let width = widgets::text_width(ui, &label, medium.clone()).min(180.0) + 12.0;
    let rect = Rect::from_min_size(at, Vec2::new(width.ceil(), 20.0));
    ui.painter()
        .rect_filled(rect, CornerRadius::same(6), surface);
    let inner = rect.shrink2(Vec2::new(6.0, 0.0));
    widgets::text_in(ui, inner, &label, medium, words);
    rect.right()
}

/// The list. Returns the row where the keyboard begins: the one `left` last, or the first.
fn rows(
    ui: &mut Ui,
    list: &wire::Deliveries,
    now: DateTime<Utc>,
    failed: Option<&Failed>,
    left: Option<&str>,
    act: &mut Option<Act>,
) -> Option<Id> {
    if list.list.is_empty() && list.unread == 0 {
        quiet(ui, "No requests yet.");
        return None;
    }
    for (index, delivery) in list.list.iter().enumerate() {
        if index > 0 {
            let edge = line(ui, 1.0);
            hairline(ui, edge.left(), edge.right(), edge.top());
        }
        let failed = failed.and_then(|failed| failed.words(delivery));
        if row(ui, delivery, now, failed) {
            *act = Some(Act::Open(delivery.id.clone()));
        }
    }
    if list.unread > 0 {
        ui.add_space(8.0);
        let text = match list.unread {
            1 => "1 more request, which this version cannot read.".to_owned(),
            count => format!("{count} more requests, which this version cannot read."),
        };
        note(ui, &text, 12.0, theme::muted_foreground());
    }
    let mut ids = list.list.iter().map(|delivery| delivery.id.as_str());
    let back = left.filter(|left| ids.clone().any(|id| id == *left));
    back.or_else(|| ids.next()).map(row_id)
}

/// The color of `Summary::error`.
fn error_color(delivery: &Summary) -> Color32 {
    if delivery.filtered() {
        theme::muted_foreground()
    } else {
        theme::error_foreground()
    }
}

/// One request of the list: what became of it, its method, when it came, why, and that its run
/// `failed`. Returns whether it was clicked.
fn row(ui: &mut Ui, delivery: &Summary, now: DateTime<Utc>, failed: Option<&str>) -> bool {
    let muted = theme::muted_foreground();
    let (top, width) = (ui.cursor().min, ui.available_width());
    // Painted last, under the words, whose height decides it.
    let hover = ui.painter().add(Shape::Noop);
    let mut at = Pos2::new(badge(ui, top + Vec2::new(8.0, 9.0), delivery), top.y + 9.0);
    let (regular, came) = (font(14.0, Weight::Regular), when(delivery, now));
    for (words, color) in [(&delivery.method, theme::foreground()), (&came, muted)] {
        at.x += 8.0;
        let end = Pos2::new(top.x + width - 8.0, at.y + 20.0);
        let place = Rect::from_min_max(at, end.max(at));
        at.x += widgets::text_in(ui, place, words, regular.clone(), color);
    }
    let missing = match delivery.missing_fields.len() {
        0 => None,
        1 => Some("1 empty placeholder".to_owned()),
        count => Some(format!("{count} empty placeholders")),
    };
    let below = [
        (delivery.error.as_deref(), error_color(delivery)),
        (failed, theme::error_foreground()),
        (missing.as_deref(), muted),
    ];
    let below = below
        .into_iter()
        .filter_map(|(words, color)| Some((words?, color)));
    let mut bottom = at.y + 20.0;
    // A screen reader hears it all from the button that they make. What is cut here is whole in the
    // request, once opened.
    let mut name = format!("{}, {}, {came}", delivery.label(), delivery.method);
    for (words, color) in below {
        let small = font(12.0, Weight::Regular);
        let laid = clamped(ui, words, small, color, 16.0, width - 16.0, 3);
        let at = Pos2::new(top.x + 8.0, bottom + 4.0);
        bottom = at.y + laid.size().y;
        ui.painter().galley(at, laid, color);
        name = format!("{name}. {words}");
    }
    let rect = line(ui, bottom + 9.0 - top.y);
    let response = ui.interact(rect, row_id(&delivery.id), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
    if response.hovered() {
        let fill = theme::alpha(theme::accent(), 0.4);
        let shape = Shape::rect_filled(rect, CornerRadius::same(6), fill);
        ui.painter().set(hover, shape);
    }
    show_focus(ui, &response, rect, 6);
    response
        .on_hover_text(widgets::timestamp_tooltip(&delivery.received_at))
        .clicked()
}

/// One request, as the server kept it: its bodies cut and its credentials redacted.
fn detail(ui: &mut Ui, delivery: &Delivery, now: DateTime<Utc>, failed: Option<&Failed>) {
    let muted = theme::muted_foreground();
    let summary = &delivery.summary;
    let first = line(ui, 20.0);
    let start = badge(ui, first.min, summary) + 8.0;
    let words = Rect::from_min_max(Pos2::new(start, first.top()), first.max);
    let text = format!("{} \u{b7} {}", summary.method, when(summary, now));
    let regular = font(14.0, Weight::Regular);
    widgets::text_in(ui, words, &text, regular, theme::foreground());
    if summary.signature_verified {
        ui.add_space(4.0);
        note(ui, "Signature verified", 12.0, muted);
    }
    if let Some(error) = &summary.error {
        ui.add_space(8.0);
        note(ui, error, 14.0, error_color(summary));
    }
    if let Some(words) = failed.and_then(|failed| failed.words(summary)) {
        ui.add_space(8.0);
        note(ui, words, 14.0, theme::error_foreground());
    }
    ui.add_space(16.0);
    let (title, none) = if summary.pending_window {
        (
            "Scheduled run",
            "Run scheduled when the window closes; no run started yet.",
        )
    } else {
        // The run may have failed before any agent had it.
        (
            "Prompt for the agent",
            "No run was started for this request.",
        )
    };
    let id = |part: &str| Id::new(("scheduled-delivery-part", part, &summary.id));
    let prompt = delivery.prompt.as_deref();
    read_only(ui, id("prompt"), title, prompt.unwrap_or(none));
    if delivery.prompt_full {
        ui.add_space(6.0);
        let text = "The log keeps only the first 65,536 characters of a prompt: the agent may have \
                    been given more.";
        note(ui, text, 12.0, muted);
    }
    if !summary.missing_fields.is_empty() {
        ui.add_space(8.0);
        let fields = summary.missing_fields.join(", ");
        note(ui, &format!("Empty placeholders: {fields}"), 12.0, muted);
    }
    ui.add_space(16.0);
    let headers = delivery.headers.iter();
    let headers: Vec<_> = headers
        .map(|(name, value)| format!("{name}: {value}"))
        .collect();
    read_only(ui, id("headers"), "Headers", &headers.join("\n"));
    if !delivery.query.is_empty() {
        ui.add_space(16.0);
        read_only(ui, id("query"), "Query", &delivery.query);
    }
    ui.add_space(16.0);
    let title = if delivery.body_truncated {
        "Body (truncated)"
    } else {
        "Body"
    };
    let body = Some(delivery.body.as_str()).filter(|body| !body.is_empty());
    read_only(ui, id("body"), title, body.unwrap_or("(empty)"));
    if let Some(whole) = summary.body_bytes.filter(|_| delivery.body_truncated) {
        ui.add_space(6.0);
        let [kept, whole] = [delivery.body.len() as f64, whole as f64].map(format_bytes);
        let text = format!("The server kept the first {kept} of {whole}.");
        note(ui, &text, 12.0, muted);
    }
}
