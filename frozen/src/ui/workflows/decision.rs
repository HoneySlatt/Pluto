//! A question of a workflow's (`InboxPreview`): what it asks, what the run did before it, and the
//! answers under it, which stay while its run shows in its place.
//!
//! An answer lets the run go on, and the agents it starts next spend the user's quota: picking one
//! only arms it, and Enter or "Send" sends it. T3 sends on a click.

use std::collections::HashSet;
use std::sync::Arc;

use eframe::egui::{
    self, CornerRadius, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo, WidgetType,
};
use pluto_core::workflows::{
    Call, Choice, Question, QuestionKey, Reference, Row, StepKind, StepStatus, ThreadRef,
    result_lines,
};

use super::keys::reason_field;
use super::parts::{ACTION, Column, Linked, Target, ago, button_before, key_cap, lines, linked};
use super::text::one_line;
use super::{Detour, Reason, Shown, Standing};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::content_search::paint_spinner;
use crate::ui::settings_parts::{Button, Look, hairline, icon_button, show_focus};
use crate::ui::widgets;

const PAD: f32 = 16.0;
/// The narrowest a choice is drawn beside another.
const CHOICE: f32 = 176.0;
const REASON: f32 = 54.0;
/// Text is not read well in lines longer than this.
const MEASURE: f32 = 640.0;

impl App {
    /// Whether an answer to this question may be sent now: not twice, nor to a question that was
    /// read before the connection came back.
    pub(super) fn can_answer(&self, key: &QuestionKey) -> bool {
        let answer = Call::Answer {
            question: key.clone(),
            choice: String::new(),
            reason: String::new(),
        };
        let state = &self.workflows;
        let sending = matches!(state.standing(key), Some(Standing::Sending(_)));
        state.live.loaded && state.is_open(key) && !sending && self.access.may(answer.scope())
    }

    /// Why the question takes no answer here: one was given, somebody else closed it, or Pluto
    /// cannot read what it offers.
    fn why_answered(&self, ask: &Question) -> Option<String> {
        let key = ask.key();
        let state = &self.workflows;
        if state.closed(&key) {
            // Where a key leads on from it.
            let next = match &state.detour {
                Some(Detour::Question(_)) => "Press Esc to go back.",
                _ if state.needs_you || state.node(&ask.run).is_none() => {
                    "Press J for the next one."
                }
                _ => "Press O for its run.",
            };
            return Some(format!(
                "This question was closed somewhere else, so nothing here can answer it. {next}"
            ));
        }
        match state.standing(&key) {
            Some(Standing::Sent(choice)) => Some(format!(
                "Sent {choice}. The run has not said yet what came of it."
            )),
            Some(Standing::Answered(choice)) => {
                Some(format!("Answered {choice}. The run goes on without you."))
            }
            Some(Standing::TooLate { choice, why }) => {
                Some(format!("Your {choice} came too late: {why}."))
            }
            _ if ask.choices.is_empty() => Some(
                "This question has no answer that Pluto can read, so it takes another client."
                    .into(),
            ),
            _ => None,
        }
    }

    /// Whether the client can open this thread: it is on the server the client is on.
    pub(super) fn thread_is_here(&self, thread: &ThreadRef) -> bool {
        let own = &self.state.config["environment"]["environmentId"];
        let elsewhere = thread.environment.as_deref();
        elsewhere.is_none_or(|environment| own == environment)
    }

    /// What the run in view is about or touched, then what its question links to, each once
    /// (`workflowInboxLinks`). Only what opens somewhere.
    pub(super) fn workflow_links(&self, row: Option<&Row>, shown: &Shown) -> Vec<Linked> {
        let run = self.workflows.node(&shown.run).map(|node| &node.run);
        let run = run.or(row.and_then(|row| row.run.as_ref()));
        let subject = run.and_then(|run| run.subject.as_ref());
        let detail = self
            .workflows
            .run
            .as_ref()
            .and_then(|run| run.detail.as_ref());
        let detail = detail.filter(|detail| detail.run.id == shown.run);
        let touched = detail.map_or(&[][..], |detail| &detail.references[..]);
        let mut seen: HashSet<(&str, &str)> = HashSet::new();
        let references = subject.into_iter().chain(touched);
        let references: Vec<&Reference> = references.filter(|one| seen.insert(one.id())).collect();
        let mut links: Vec<Linked> = references.into_iter().map(Linked::of).collect();
        for link in shown.ask.iter().flat_map(|ask| &ask.links) {
            let target = Target::Web(link.url.clone());
            if !links.iter().any(|known| known.target == target) {
                links.push(Linked {
                    icon: "external-link",
                    label: link.label.clone(),
                    about: format!("{}: {}", link.label, link.url),
                    target,
                });
            }
        }
        links.retain(|link| link.target != Target::Nowhere);
        links
    }

    /// What the question asks, above the answers.
    pub(super) fn question_view(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        row: Option<&Row>,
        shown: &Shown,
        ask: &Arc<Question>,
        narrow: bool,
    ) {
        let top = self.question_header(ui, area, row, shown, ask, narrow);
        let body = Rect::from_min_max(Pos2::new(area.left(), top), area.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).id_salt("question-body"));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        ScrollArea::vertical()
            .id_salt(("workflow-question", ask.key()))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                self.scroll_by_keys(ui);
                let origin = ui.max_rect().min;
                let width = (body.width() - 2.0 * PAD).min(MEASURE);
                let mut column = Column::new(body.left() + PAD, origin.y + 12.0, width);
                let medium = font(14.0, Weight::Medium);
                let id = ("question-title", ask.key());
                column.text(ui, id, &ask.title, medium, theme::foreground());
                if let Some(body) = &ask.body {
                    column.y += 6.0;
                    let id = ("question-body", ask.key());
                    self.workflow_markdown(ui, &mut column, id, body);
                }
                self.what_the_run_did(ui, &mut column, &ask.run);
                let size = Vec2::new(body.width() - 1.0, column.y + 16.0 - origin.y);
                ui.allocate_rect(Rect::from_min_size(origin, size), Sense::hover());
            });
    }

    /// The question's run and links. Returns where it ends.
    fn question_header(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        row: Option<&Row>,
        shown: &Shown,
        ask: &Arc<Question>,
        narrow: bool,
    ) -> f32 {
        let mut left = area.left() + PAD;
        if narrow {
            let back = Rect::from_min_size(area.min + Vec2::new(8.0, 6.0), Vec2::splat(28.0));
            let id = ui.id().with("workflow-back");
            if icon_button(ui, back, id, "arrow-left", "Back to the list", true).clicked() {
                self.workflows.reading = false;
            }
            left = back.right() + 6.0;
        }
        let cap = 24.0;
        let open = Button::new("Open run", Look::Plain).icon("panels-top-left");
        let right = area.right() - PAD - cap;
        let id = ui.id().with("workflow-open-run");
        let (opened, end) = button_before(ui, right, area.top() + 8.0, id, &open);
        key_cap(ui, right + 2.0, area.top() + 8.0 + ACTION / 2.0, "O");
        if opened.clicked() {
            let run = row.map_or(&ask.run, |row| &row.run_id).clone();
            self.workflows.open_run(&run);
        }
        let mut column = Column::new(left, area.top() + 10.0, end - 6.0 - left);
        let run = row.and_then(|row| row.run.as_ref());
        let title = run.map_or(&ask.title, |run| &run.title);
        let id = ("question-run", &ask.run);
        column.text(
            ui,
            id,
            title,
            font(14.0, Weight::SemiBold),
            theme::foreground(),
        );
        column.width = area.right() - PAD - left;
        column.y += 2.0;
        let kind = ask.kind.as_deref().unwrap_or_default();
        let kind = self.workflows.live.listing.kind_label(kind);
        let mut about = vec![kind.to_owned()];
        about.extend(run.map(|run| run.workflow.clone()));
        about.push(format!("asked {}", ago(&ask.asked_at, self.now)));
        column.small(ui, "question-about", &about.join(" \u{b7} "));
        let mut links = self.workflow_links(row, shown);
        let keyed = !links.is_empty();
        if let Some(thread) = ask.thread.as_ref().filter(|one| self.thread_is_here(one)) {
            links.push(Linked {
                icon: "bot",
                label: "Ask the agent first".into(),
                about: "Open the thread of the run's last agent".into(),
                target: Target::Thread(thread.id.clone()),
            });
        }
        if !links.is_empty() {
            column.y += 8.0;
        }
        let opened = linked(ui, &mut column, "question-links", &links, keyed);
        let bottom = column.y + 10.0;
        hairline(ui, area.left(), area.right(), bottom);
        if let Some(target) = opened {
            self.open_workflow_link(target);
        }
        bottom + 1.0
    }

    /// One line per step before the question: enough to decide without opening the run.
    fn what_the_run_did(&self, ui: &Ui, column: &mut Column, run: &str) {
        let detail = self
            .workflows
            .run
            .as_ref()
            .and_then(|run| run.detail.as_ref());
        let Some(detail) = detail.filter(|detail| detail.run.id == run) else {
            return;
        };
        let steps = detail
            .steps
            .iter()
            .filter(|step| step.kind != StepKind::Ask);
        let mut steps = steps.peekable();
        if steps.peek().is_none() {
            return;
        }
        column.y += 16.0;
        column.line(ui);
        column.y += 12.0;
        let medium = font(12.0, Weight::Medium);
        let title = column.row(16.0);
        let muted = theme::muted_foreground();
        widgets::text_in(ui, title, "What the run did", medium.clone(), muted);
        column.y += 6.0;
        for step in steps {
            let line = column.row(20.0);
            let name = Rect::from_min_size(line.min, Vec2::new(96.0, 20.0));
            let failed = step.status == StepStatus::Failed;
            let colour = if failed {
                theme::error_foreground()
            } else {
                theme::foreground()
            };
            widgets::text_in(ui, name, &step.name, medium.clone(), colour);
            let said = step.said.as_deref().map(one_line);
            let said = said.filter(|said| !said.is_empty()).unwrap_or_else(|| {
                let lines = result_lines(&step.result).into_iter();
                let lines = lines.map(|(name, value)| match name {
                    Some(name) => format!("{name}: {value}"),
                    None => value,
                });
                lines.collect::<Vec<_>>().join(", ")
            });
            let said = match said.lines().find(|line| !line.trim().is_empty()) {
                Some(line) => line.trim().to_owned(),
                None => match &step.status {
                    StepStatus::Running => "running".into(),
                    StepStatus::Completed => "completed".into(),
                    StepStatus::Failed => step.detail.clone().unwrap_or_else(|| "failed".into()),
                    StepStatus::Unknown(word) => word.clone(),
                },
            };
            let place = Rect::from_min_max(line.min + Vec2::new(104.0, 0.0), line.max);
            widgets::text_in(ui, place, &said, font(12.0, Weight::Regular), muted);
        }
    }

    /// The answers, at the bottom of `area`. Returns where they begin.
    pub(super) fn answers(&mut self, ui: &mut Ui, area: Rect, ask: &Arc<Question>) -> f32 {
        let key = ask.key();
        let inner = area.width() - 2.0 * PAD;
        if let Some(told) = self.why_answered(ask) {
            let answered = matches!(self.workflows.standing(&key), Some(Standing::Answered(_)));
            let muted = theme::muted_foreground();
            let regular = font(14.0, Weight::Regular);
            let left = if answered { 24.0 } else { 0.0 };
            let galley = lines(ui, &told, regular, muted, inner - left, 4);
            // What was typed stays to be read and copied, and the field that the keyboard is in
            // keeps it: what the user types on reaches nothing else.
            let field = !self.workflows.reason(&key).is_empty()
                || ui.memory(|m| m.has_focus(reason_field(&key)));
            let field = if field { REASON + 12.0 } else { 0.0 };
            let words = galley.size().y;
            let top = area.bottom() - words - field - 24.0;
            let panel = Rect::from_min_max(Pos2::new(area.left(), top), area.max);
            ui.painter().rect_filled(panel, 0.0, theme::card());
            hairline(ui, area.left(), area.right(), top);
            let at = Pos2::new(area.left() + PAD, top + 12.0);
            if answered {
                let mark = Rect::from_min_size(at, Vec2::new(16.0, 20.0));
                theme::paint_icon(ui, "check", mark, 16.0, theme::EMERALD_500);
            }
            ui.painter()
                .galley(at + Vec2::new(left, 0.0), galley, muted);
            if field > 0.0 {
                self.reason(ui, at + Vec2::new(0.0, words + 12.0), inner, ask);
            }
            return top;
        }

        // The panel's height is known before anything in it is drawn.
        let most = (((inner + 8.0) / (CHOICE + 8.0)).floor() as usize).max(1);
        let across = most.min(ask.choices.len());
        let width = ((inner - 8.0 * (across - 1) as f32) / across as f32).floor();
        let about = |choice: &Choice| {
            let small = font(12.0, Weight::Regular);
            let muted = theme::muted_foreground();
            let about = choice.description.as_deref()?;
            Some(lines(ui, about, small, muted, width - 22.0, 2))
        };
        let about: Vec<_> = ask.choices.iter().map(about).collect();
        let tallest = about.iter().flatten().map(|galley| galley.size().y + 2.0);
        let height = 36.0 + tallest.fold(0.0, f32::max);
        let down = ask.choices.len().div_ceil(across);
        let grid = down as f32 * (height + 8.0) - 8.0;
        let shown = grid.min((area.height() * 0.4).max(height));
        let status = self.answer_status(ui, ask, None, inner);
        let top = area.bottom() - (12.0 + shown + 8.0 + REASON + 8.0 + status + 12.0);
        let panel = Rect::from_min_max(Pos2::new(area.left(), top), area.max);
        ui.painter().rect_filled(panel, 0.0, theme::card());
        hairline(ui, area.left(), area.right(), top);

        let left = area.left() + PAD;
        let place = Rect::from_min_size(Pos2::new(left, top + 12.0), Vec2::new(inner, shown));
        let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt("choices"));
        child.set_clip_rect(place.expand(3.0).intersect(ui.clip_rect()));
        let mut picked = None;
        ScrollArea::vertical()
            .id_salt(("workflow-choices", &key))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let origin = ui.max_rect().min;
                for (index, choice) in ask.choices.iter().enumerate() {
                    let at = Vec2::new(
                        (index % across) as f32 * (width + 8.0),
                        (index / across) as f32 * (height + 8.0),
                    );
                    let place = Rect::from_min_size(origin + at, Vec2::new(width, height));
                    if self.choice(ui, place, &key, index, choice, about[index].clone()) {
                        picked = Some(choice);
                    }
                }
                ui.allocate_rect(
                    Rect::from_min_size(origin, Vec2::new(inner - 1.0, grid)),
                    Sense::hover(),
                );
            });
        self.reason(ui, Pos2::new(left, place.bottom() + 8.0), inner, ask);
        if std::mem::take(&mut self.workflows.keyboard.sends) {
            self.send_answer(ask);
        }
        let at = Pos2::new(left, place.bottom() + 16.0 + REASON);
        self.answer_status(ui, ask, Some(at), inner);
        if let Some(choice) = picked {
            self.arm_choice(ui, ask, choice);
        }
        top
    }

    /// One answer. Returns whether it was clicked.
    fn choice(
        &self,
        ui: &Ui,
        place: Rect,
        key: &QuestionKey,
        index: usize,
        choice: &Choice,
        about: Option<Arc<egui::Galley>>,
    ) -> bool {
        let able = self.can_answer(key);
        let ready = able && self.workflows.was_read;
        let armed = self.workflows.armed.as_ref();
        let armed = armed.is_some_and(|(of, value)| of == key && *value == choice.value);
        let sending = matches!(self.workflows.standing(key),
            Some(Standing::Sending(sent)) if *sent == choice.value);
        let sense = if able { Sense::click() } else { Sense::hover() };
        let id = ui.id().with(("choice", key, index));
        let response = ui.interact(place, id, sense);
        response
            .widget_info(|| WidgetInfo::selected(WidgetType::Button, ready, armed, &choice.value));
        let faded = |colour| theme::alpha(colour, if ready || sending { 1.0 } else { 0.6 });
        let (fill, edge) = if armed {
            (theme::alpha(theme::primary(), 0.08), theme::primary())
        } else if ready && response.hovered() {
            (theme::overlay(0.05), theme::input())
        } else {
            (theme::control_surface(), theme::border())
        };
        let radius = CornerRadius::same(8);
        let stroke = Stroke::new(if armed { 1.5 } else { 1.0 }, faded(edge));
        ui.painter()
            .rect(place, radius, faded(fill), stroke, StrokeKind::Inside);
        let line = Rect::from_min_size(
            place.min + Vec2::new(10.0, 8.0),
            Vec2::new(place.width() - 20.0, 20.0),
        );
        let mut left = line.left();
        if index < 9 {
            let number = (index + 1).to_string();
            left += key_cap(ui, left, line.center().y, &number) + 8.0;
        }
        let room = if sending { 20.0 } else { 0.0 };
        let words =
            Rect::from_min_max(Pos2::new(left, line.top()), line.max - Vec2::new(room, 0.0));
        let medium = font(14.0, Weight::Medium);
        widgets::text_in(
            ui,
            words,
            &choice.value,
            medium.clone(),
            faded(theme::foreground()),
        );
        if sending {
            let center = Pos2::new(line.right() - 7.0, line.center().y);
            paint_spinner(ui, center, 14.0);
        }
        if let Some(about) = about {
            let at = Pos2::new(line.left(), line.bottom() + 2.0);
            ui.painter().galley(at, about, theme::muted_foreground());
        }
        show_focus(ui, &response, place, 8);
        let cut = widgets::text_width(ui, &choice.value, medium) > words.width();
        let response = if cut {
            response.on_hover_text(&choice.value)
        } else {
            response
        };
        response.clicked()
    }

    /// What goes with the answer, whichever it is. Once none can be given, it can still be read.
    fn reason(&mut self, ui: &mut Ui, at: Pos2, width: f32, ask: &Arc<Question>) {
        let key = ask.key();
        let able = self.can_answer(&key);
        let field = Rect::from_min_size(at, Vec2::new(width, REASON));
        let wants = std::mem::take(&mut self.workflows.keyboard.to_reason);
        let id = reason_field(&key);
        if wants && able {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = ui.memory(|m| m.has_focus(id));
        let edge = if focused {
            theme::primary()
        } else {
            theme::input()
        };
        let radius = CornerRadius::same(8);
        let stroke = Stroke::new(1.0, edge);
        ui.painter().rect(
            field,
            radius,
            theme::control_surface(),
            stroke,
            StrokeKind::Inside,
        );
        let inner = field.shrink2(Vec2::new(10.0, 7.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("reason"));
        child.set_clip_rect(inner.expand(1.0).intersect(ui.clip_rect()));
        let mut reason = self.workflows.reason(&key).to_owned();
        if !able && !focused && reason.is_empty() {
            child.disable();
        }
        let regular = font(14.0, Weight::Regular);
        let mut written;
        let text: &mut dyn egui::TextBuffer = if able {
            &mut reason
        } else {
            written = reason.as_str();
            &mut written
        };
        let response = ScrollArea::vertical()
            .id_salt(("workflow-reason-scroll", &key))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.add(
                    egui::TextEdit::multiline(text)
                        .id(id)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .font(regular.clone())
                        .text_color(theme::foreground())
                        .desired_width(inner.width())
                        .desired_rows(2),
                )
            });
        let response = response.inner;
        response.widget_info(|| {
            let name = format!("Reason for {}", ask.title);
            WidgetInfo::labeled(WidgetType::TextEdit, able, name)
        });
        if reason.is_empty() && able {
            let hint = "Reason (r). Goes with whichever answer you pick.";
            let muted = theme::muted_foreground();
            let hint = lines(ui, hint, regular, muted, inner.width(), 2);
            ui.painter().galley(inner.min, hint, muted);
        }
        if response.changed() {
            let reasons = &mut self.workflows.change().reasons;
            if reason.is_empty() {
                reasons.remove(&key);
            } else {
                let title = ask.title.clone();
                reasons.insert(
                    key,
                    Reason {
                        title,
                        text: reason,
                    },
                );
            }
        }
    }

    /// The line under the answers: what goes on, or what comes next. Drawn at `at`, or only
    /// measured without it. Returns its height.
    fn answer_status(&mut self, ui: &Ui, ask: &Arc<Question>, at: Option<Pos2>, width: f32) -> f32 {
        let key = ask.key();
        let state = &self.workflows;
        let small = font(12.0, Weight::Regular);
        let muted = theme::muted_foreground();
        let armed = state.armed.as_ref().filter(|(of, _)| *of == key);
        let armed = armed.map(|(_, choice)| choice.clone());
        let Some(choice) = armed else {
            let (told, colour) = match state.standing(&key) {
                Some(Standing::Sending(choice)) => (format!("Sending {choice}\u{2026}"), muted),
                Some(Standing::Refused { why, .. }) => (why.clone(), theme::error_foreground()),
                _ if !state.live.loaded => ("Reading the question again\u{2026}".into(), muted),
                _ if !self.can_answer(&key) => (
                    "You can read this question but not answer it here.".into(),
                    muted,
                ),
                _ => (
                    "Pick with a number or a click, then confirm with Enter.".into(),
                    muted,
                ),
            };
            let galley = lines(ui, &told, small, colour, width, 4);
            let height = galley.size().y.max(ACTION);
            if let Some(at) = at {
                let middle = Vec2::new(0.0, (height - galley.size().y) / 2.0);
                ui.painter().galley(at + middle, galley, colour);
            }
            return height;
        };
        let picked = ask.choices.iter().find(|one| one.value == choice);
        let needs = picked.is_some_and(|one| one.needs_reason);
        let needs = needs && state.reason(&key).trim().is_empty();
        let writing = needs || ui.memory(|m| m.has_focus(reason_field(&key)));
        let question = if needs {
            format!("{choice} needs a reason. Write it, then press")
        } else {
            format!("Answer {choice}? Press")
        };
        let enter = if writing { "Ctrl Enter" } else { "Enter" };
        let send = Button::new("Send", Look::Primary).enabled(!needs);
        let cancel = Button::new("Cancel", Look::Plain);
        let buttons = send.width(ui) + cancel.width(ui) + 40.0;
        let words = widgets::text_width(ui, &question, small.clone()) + 80.0;
        let one_line = words + buttons <= width;
        let height = if one_line { ACTION } else { 2.0 * ACTION + 4.0 };
        let Some(at) = at else {
            return height;
        };
        let line = Rect::from_min_size(at, Vec2::new(width, ACTION));
        let place = Rect::from_min_size(at, Vec2::new(width - 80.0, ACTION));
        let words = widgets::text_in(ui, place, &question, small, theme::foreground());
        key_cap(ui, line.left() + words + 6.0, line.center().y, enter);
        let top = line.top() + if one_line { 0.0 } else { ACTION + 4.0 };
        let right = line.right();
        let (sent, end) = button_before(ui, right, top, ui.id().with("answer-send"), &send);
        let cap = end - 28.0;
        key_cap(ui, cap, top + ACTION / 2.0, "Esc");
        let id = ui.id().with("answer-cancel");
        let (cancelled, _) = button_before(ui, cap - 2.0, top, id, &cancel);
        if cancelled.clicked() {
            self.workflows.armed = None;
        } else if sent.clicked() {
            self.send_answer(ask);
        }
        height
    }
}
