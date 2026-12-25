//! What the server says beside the conversation, drawn in the timeline: notices and failed errors
//! (`TimelineWorkEntryRow.tsx`), and what a message marks besides its text: a new session, a model
//! switch (`V2LifecycleRow.tsx`), a workflow's script (`WorkflowOpeningBlock.tsx`). The words come
//! from `timeline::notices`.
use std::sync::LazyLock;

use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, Sense, Ui, UiBuilder, Vec2};
use serde_json::{Value, json};

use super::mcp_sign_in::Wanted;
use super::{DESTRUCTIVE, MESSAGE_LINE, fold_fade, fold_toggle};
use crate::app::App;
use crate::model::ModelSelection;
use crate::theme::{self, Weight, font};
use crate::timeline::notices::{ModelSwitch, verification_url};
use crate::timeline::{Message, WorkEntry};
use crate::ui::markdown::Markdown;
use crate::ui::widgets;
use crate::ui::worktree_setup::Stranded;

/// The icon's slot, before a row's label and what is under it (`ms-7.5`).
pub(super) const INDENT: f32 = 30.0;
/// `py-1` around a row's first line, as `work_entry_row` draws it.
const PAD: f32 = 4.625;
pub(super) const BUTTON: f32 = 24.0;
/// A folded script's height (`max-h-44`), and the one from which it folds
/// (`useTallEnoughToFold`): opening it at least doubles what shows.
const FOLDED: f32 = 176.0;
const FOLDS_FROM: f32 = 2.0 * FOLDED;

/// `REASONING_EFFORT_OPTION_IDS`: the options that hold a model's effort.
const EFFORT_OPTIONS: [&str; 8] = [
    "reasoningEffort",
    "effort",
    "reasoning",
    "variant",
    "reasoning_effort",
    "thinking_level",
    "thought_level",
    "thinking",
];
/// `DEFAULT_VARIANT_CHOICE_ID`: the choice that sends no variant.
const DEFAULT_VARIANT: &str = "t3:default";

impl App {
    /// A `system_notice`: its message, in the warning's color unless it is information. One cut
    /// off by the width opens on a click. One about an MCP server signs it in.
    pub(super) fn system_notice_row(&mut self, ui: &mut Ui, entry: &WorkEntry, width: f32) {
        let sign_in = entry.item.as_deref();
        let sign_in = sign_in.and_then(|item| Some((item, Wanted::of(item)?)));
        if let Some((item, wanted)) = &sign_in
            && wanted.requested
        {
            self.mcp_sign_in_card(ui, item, wanted, width);
            return;
        }
        let warning = entry.source_kind == "runtime.warning";
        let (tint, text_font, color) = if warning {
            (
                theme::warning(),
                font(14.0, Weight::Medium),
                theme::warning_foreground(),
            )
        } else {
            (
                theme::muted_foreground(),
                font(14.0, Weight::Regular),
                theme::alpha(theme::foreground(), 0.8),
            )
        };
        let room = width - 4.0 - INDENT;
        let whole = widgets::galley(
            ui,
            &entry.label,
            text_font.clone(),
            color,
            MESSAGE_LINE,
            room,
        );
        let folds = whole.rows.len() > 1;
        let key = format!("entry:{}", entry.id);
        let open = folds && self.expansion.groups.contains(&key);
        let height = if open { whole.size().y } else { MESSAGE_LINE };
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(width, 2.0 * PAD + height), Sense::hover());
        let sense = if folds {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(rect, ui.id().with(("work-entry", &entry.id)), sense);
        if folds && response.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(6), theme::overlay(0.008));
        }
        let line = Rect::from_min_size(
            rect.min + Vec2::new(2.0, PAD),
            Vec2::new(width - 4.0, MESSAGE_LINE),
        );
        let icon = crate::timeline::work_icon(entry);
        paint_row_icon(ui, icon, line, tint);
        let label = Rect::from_min_max(Pos2::new(line.left() + INDENT, line.top()), line.max);
        if open {
            ui.painter().galley(label.min, whole, color);
        } else {
            widgets::text_in(ui, label, &entry.label, text_font, color);
        }
        if response.clicked() {
            self.toggle_work_group(&key);
        }
        if let Some((item, wanted)) = &sign_in {
            self.mcp_sign_in(ui, item, wanted, width);
        }
    }

    /// An error that ended a turn: what failed, why, and what can be done about it.
    pub(super) fn failed_error_row(&mut self, ui: &mut Ui, entry: &WorkEntry, width: f32) {
        let Some(failure) = crate::timeline::notices::failure(entry) else {
            return;
        };
        let limit = failure["class"] == "usage_limit";
        let (label, icon_tint, color) = if limit {
            (
                usage_limit_label(failure, self.now, time_zone),
                theme::warning(),
                theme::warning_foreground(),
            )
        } else {
            (entry.label.clone(), DESTRUCTIVE, DESTRUCTIVE)
        };
        let time = widgets::clock_time(&entry.created_at, self.now);
        let time_font = font(12.0, Weight::Regular);
        let time_width = widgets::text_width(ui, &time, time_font.clone());
        let room = width - 4.0 - INDENT;
        let label = widgets::galley(
            ui,
            &label,
            font(14.0, Weight::Medium),
            color,
            MESSAGE_LINE,
            (room - time_width - 8.0).max(1.0),
        );
        let height = 2.0 * PAD + label.size().y;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let line = Rect::from_min_size(
            rect.min + Vec2::new(2.0, PAD),
            Vec2::new(width - 4.0, MESSAGE_LINE),
        );
        paint_row_icon(ui, "circle-alert", line, icon_tint);
        ui.painter()
            .galley(line.min + Vec2::new(INDENT, 0.0), label, color);
        widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(line.right() - time_width, line.top()), line.max),
            &time,
            time_font,
            theme::muted_foreground(),
        );
        let message = failure["message"].as_str().unwrap_or_default().trim_end();
        if !limit && !message.is_empty() {
            let color = theme::alpha(theme::foreground(), 0.8);
            let galley = widgets::galley(
                ui,
                message,
                font(14.0, Weight::Regular),
                color,
                MESSAGE_LINE,
                room,
            );
            let height = galley.size().y + 8.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
            let id = ui.id().with(("failure", &entry.id));
            let pos = rect.min + Vec2::new(2.0 + INDENT, 4.0);
            widgets::selectable_galley(ui, id, pos, galley, color);
        }
        if let Some(url) = verification_url(failure)
            && verification_button(ui, &entry.id, &url, width)
        {
            widgets::open_external(&url);
        }
        self.retry_preparation_button(ui, entry, width);
    }

    /// `workspacePreparationRetryRunIds`: a failed preparation retries, unless its message goes on
    /// without it, which the setup's card says.
    fn retry_preparation_button(&mut self, ui: &mut Ui, entry: &WorkEntry, width: f32) {
        let Some(item) = entry.item.as_deref() else {
            return;
        };
        let Some(run) = self.retryable_preparation(item) else {
            return;
        };
        let stranded = self.stranded(&run);
        if matches!(stranded, Stranded::WentOn(_)) {
            return;
        }
        let label = "Retry";
        let button = button_line(ui, width, widgets::outline_button_width(ui, true, label));
        let icon = Some(("rotate-ccw", theme::foreground()));
        let id = ("retry-preparation", &run.id);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(button));
        if stranded != Stranded::Free {
            ui.disable();
        }
        let corners = CornerRadius::same(6);
        let pressed = widgets::outline_button(&mut ui, button, id, icon, label, corners).clicked();
        if pressed && self.may_start_turn_in(&item.thread_id, &run.model_selection.instance_id) {
            let mut command = crate::model::command("prepared-run.retry", &item.thread_id);
            command["runId"] = json!(run.id);
            let id = command["commandId"].as_str().unwrap_or_default().to_owned();
            self.dispatch(command);
            // It may have been kept here.
            if self.awaits_reply(&id) {
                self.setup_retried(&run, id);
            }
        }
    }

    /// `useModelSwitchNote`: "GPT-5 Low → GPT-6 High", naming only what changed; none when
    /// neither the model nor its effort did.
    fn model_switch_label(&self, switch: &ModelSwitch) -> Option<String> {
        let ModelSwitch { from, to } = switch;
        let model_changed = from.model != to.model;
        let efforts = self
            .effort(from)
            .zip(self.effort(to))
            .filter(|(from, to)| from.0 != to.0)
            .map(|(from, to)| (from.1, to.1));
        if !model_changed && efforts.is_none() {
            return None;
        }
        let (from_effort, to_effort) = efforts.unzip();
        let describe = |selection: &ModelSelection, effort: Option<String>| {
            let model = model_changed.then(|| self.model_label(selection).0);
            let parts: Vec<String> = model.into_iter().chain(effort).collect();
            parts.join(" ")
        };
        Some(format!(
            "{} \u{2192} {}",
            describe(from, from_effort),
            describe(to, to_effort)
        ))
    }

    /// `resolveEffort`: the value and the label of a selection's effort; for a model the agent
    /// does not list, only the one the selection states.
    pub(crate) fn effort(&self, selection: &ModelSelection) -> Option<(String, String)> {
        // Options arrive as `[{id, value}]` (the contract) or as an id map.
        let stated = |id: &str| {
            let value = match selection.options.as_ref()? {
                Value::Array(all) => &all.iter().find(|o| o["id"] == id)?["value"],
                map => map.get(id)?,
            };
            value.as_str().map(str::to_owned)
        };
        let named = |value: String, label: Option<&str>| {
            let label = match label {
                Some(label) => label.to_owned(),
                None if value == DEFAULT_VARIANT => "Default".to_owned(),
                None => value.clone(),
            };
            (value, label)
        };
        let Some(model) = self.model_entry(selection) else {
            let value = EFFORT_OPTIONS.iter().find_map(|id| stated(id))?;
            return Some(named(value, None));
        };
        let control = model["capabilities"]["optionDescriptors"]
            .as_array()?
            .iter()
            .find(|d| {
                let id = d["id"].as_str().unwrap_or_default();
                d["type"] == "select" && (d["role"] == "reasoning" || EFFORT_OPTIONS.contains(&id))
            })?;
        let id = control["id"].as_str()?;
        let choice = |value: &str| {
            control["options"]
                .as_array()?
                .iter()
                .find(|o| o["id"] == value)
        };
        let value = stated(id).or_else(|| {
            if id == "variant" {
                // None is sent, which is what the Default choice does.
                choice(DEFAULT_VARIANT).map(|_| DEFAULT_VARIANT.to_owned())
            } else {
                let default = crate::ui::pickers::descriptor_default(control);
                default.as_str().map(str::to_owned)
            }
        })?;
        let label = choice(&value).and_then(|o| o["label"].as_str());
        Some(named(value, label))
    }

    /// The model switch a message made, at the right end of `line`, under its bubble. Returns
    /// where it starts, or the line's end.
    pub(super) fn model_switch_note(&self, ui: &Ui, message: &Message, line: Rect) -> f32 {
        let label = message.notes.model_switch.as_ref();
        let Some(label) = label.and_then(|switch| self.model_switch_label(switch)) else {
            return line.right();
        };
        let text_font = font(12.0, Weight::Regular);
        let width = widgets::text_width(ui, &label, text_font.clone()).ceil();
        let left = (line.right() - width).max(line.left());
        let slot = Rect::from_min_max(Pos2::new(left, line.top()), line.max);
        widgets::text_in(ui, slot, &label, text_font, theme::muted_foreground());
        left - 8.0
    }

    /// `WorkflowOpeningBlock`: the script a workflow runs, folded under its heading, its phases and
    /// its agents, in place of a bubble: nobody wrote it as a message.
    pub(super) fn workflow_row(&mut self, ui: &mut Ui, message: &Message, width: f32) {
        let opening = self.workflow_opening();
        let about = opening.as_ref().and_then(|o| o.description.as_deref());
        let height = 40.0 + if about.is_some() { 18.0 } else { 0.0 } + 12.0;
        let (head, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let muted = theme::muted_foreground();
        let icon = Rect::from_min_size(head.min + Vec2::new(4.0, 2.0), Vec2::splat(14.0));
        theme::paint_icon(ui, "workflow", icon, 14.0, muted);
        let line = |top: f32| {
            Rect::from_min_max(
                Pos2::new(icon.right() + 8.0, head.top() + top),
                Pos2::new(head.right(), head.top() + top + 20.0),
            )
        };
        let small = font(12.0, Weight::Medium);
        widgets::text_in(ui, line(0.0), "Workflow started", small, muted);
        let workflow = opening.as_ref().and_then(|o| o.row.workflow.as_ref());
        if let Some(agents) = workflow.and_then(|workflow| workflow.summary()) {
            let small = font(11.0, Weight::Regular);
            let size = widgets::text_width(ui, &agents, small.clone()).ceil();
            let first = line(0.0);
            let title_end = first.left() + 100.0;
            let at = first.with_min_x((first.right() - 4.0 - size).max(title_end));
            widgets::text_in(ui, at, &agents, small, muted);
        }
        // Until what launched it is here, its own thread has its name as title.
        let title = opening
            .as_ref()
            .and_then(|opening| opening.title.clone())
            .or_else(|| self.current_thread().map(|t| t.title.clone()))
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| "Workflow".to_owned());
        let medium = font(14.0, Weight::Medium);
        widgets::text_in(ui, line(20.0), &title, medium, theme::foreground());
        if let Some(about) = about {
            let small = font(12.0, Weight::Regular);
            widgets::text_in(ui, line(38.0), about, small, muted);
        }
        if let Some(opening) = &opening {
            self.workflow_agents(ui, opening, width);
        }

        let script = script_markdown(&message.text);
        let full = self.user_text_size(ui, message, &script, width).y;
        let folds = full >= FOLDS_FROM;
        let folded = folds && !self.expanded_user_messages.contains(&message.id);
        let shown = if folded { FOLDED } else { full };
        let footer = if folds { 6.0 + BUTTON } else { 0.0 };
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, shown + footer), Sense::hover());
        let body = Rect::from_min_size(rect.min, Vec2::new(width, shown));
        let column = Rect::from_min_size(rect.min, Vec2::new(width, f32::INFINITY));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(column));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        let marks = self.find_marks(&message.id);
        let id = ui.id().with(("workflow-script", &message.id));
        let mut markdown = Markdown::new(&mut self.highlighter, id);
        markdown.find = marks;
        markdown.show(&mut child, &script, width);
        let marks = markdown.find.take();
        // The active match past the fold opens the script (`beforematch`).
        if let Some(found) = self.found_mark(marks)
            && folded
            && found.bottom() > body.bottom()
        {
            self.expanded_user_messages.insert(message.id.clone());
            ui.ctx().request_repaint();
        }
        if folded {
            fold_fade(ui, body, theme::background());
        }
        if folds {
            let label = if folded {
                "Show full script"
            } else {
                "Show less"
            };
            let at = Pos2::new(rect.left() - 4.0, body.bottom() + 6.0);
            if fold_toggle(ui, at, &message.id, label) {
                self.toggle_user_message(&message.id);
            }
        }
        if message.notes.model_switch.is_some() {
            let (line, _) = ui.allocate_exact_size(Vec2::new(width, BUTTON), Sense::hover());
            self.model_switch_note(ui, message, line);
        }
    }
}

/// `FreshSessionRow`: marks where the agent started a new session, between two hairlines as the
/// timeline's other dividers are.
pub(super) fn new_session_row(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 24.0 + 8.0), Sense::hover());
    let center = Pos2::new(rect.center().x, rect.top() + 12.0);
    let label = widgets::galley(
        ui,
        "New session",
        font(12.0, Weight::Regular),
        theme::muted_foreground(),
        16.0,
        f32::INFINITY,
    );
    let slot = Align2::CENTER_CENTER.anchor_size(center, label.size());
    let line = egui::Stroke::new(1.0, theme::alpha(theme::border(), 0.7));
    for ends in [
        rect.left()..=slot.left() - 12.0,
        slot.right() + 12.0..=rect.right(),
    ] {
        ui.painter().hline(ends, center.y, line);
    }
    ui.painter()
        .galley(slot.min, label, theme::muted_foreground());
}

/// When a spent usage limit comes back, if the agent said it. The zone is named: the time alone
/// would not say whose it is.
fn usage_limit_label(
    failure: &Value,
    now: chrono::DateTime<chrono::Utc>,
    zone: impl FnOnce() -> Option<&'static str>,
) -> String {
    let when = failure["resetAt"]
        .as_str()
        .map(|at| crate::ui::usage::upcoming_time(at, now))
        .filter(|when| !when.is_empty());
    let Some(when) = when else {
        return "Usage limit reached.".to_owned();
    };
    match zone() {
        Some(zone) => format!("Usage limit reached. Retry after {when} ({zone})."),
        None => format!("Usage limit reached. Retry after {when}."),
    }
}

/// The viewer's time zone. Read once: it comes from the disk, and a row is drawn at each frame.
fn time_zone() -> Option<&'static str> {
    static ZONE: LazyLock<Option<String>> = LazyLock::new(|| iana_time_zone::get_timezone().ok());
    ZONE.as_deref()
}

/// "Verify Google account", which says on hover where it leads. Returns whether it was clicked.
fn verification_button(ui: &mut Ui, id: &str, url: &str, width: f32) -> bool {
    let label = "Verify Google account";
    let text = widgets::outline_button_width(ui, false, label);
    let button = button_line(ui, width, text + 4.0 + 14.0);
    let id = ("verify-account", id);
    let response = widgets::outline_button(ui, button, id, None, label, CornerRadius::same(6));
    let icon = Rect::from_min_size(
        Pos2::new(button.left() + text - 3.0, button.top()),
        Vec2::new(14.0, BUTTON),
    );
    theme::paint_icon(ui, "external-link", icon, 14.0, theme::foreground());
    response.on_hover_text(url).clicked()
}

/// A button's place on a line of its own, under a row's label.
pub(super) fn button_line(ui: &mut Ui, width: f32, button: f32) -> Rect {
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, BUTTON + 4.0), Sense::hover());
    Rect::from_min_size(
        Pos2::new(row.left() + 2.0 + INDENT, row.top()),
        Vec2::new(button, BUTTON),
    )
}

fn paint_row_icon(ui: &Ui, icon: &str, line: Rect, tint: Color32) {
    let slot = Rect::from_min_size(line.min, Vec2::new(24.0, MESSAGE_LINE));
    theme::paint_icon(ui, icon, slot, 16.0, tint);
}

/// `scriptMarkdown`: the script in a fence longer than any run of backticks it holds.
fn script_markdown(script: &str) -> String {
    let longest = script.split(|c| c != '`').map(str::len).max();
    let fence = "`".repeat(longest.unwrap_or(0).max(2) + 1);
    format!("{fence}javascript\n{}\n{fence}", script.trim_end())
}

#[cfg(test)]
pub(super) mod tests {
    use egui_kittest::Harness;
    use serde_json::json;

    use super::*;

    pub(in crate::ui::chat) const AT: &str = "2026-12-01T10:00:00.000Z";
    const VERIFY: &str = "https://accounts.google.com/signin/continue?sarp=1&plt=token";

    fn model(slug: &str, name: &str) -> Value {
        json!({"slug": slug, "name": name, "capabilities": {"optionDescriptors": [
            {"id": "serviceTier", "type": "select", "options": [{"id": "fast", "label": "Fast"}]},
            {"id": "reasoningEffort", "type": "select", "options": [
                {"id": "low", "label": "Low"},
                {"id": "high", "label": "High", "isDefault": true}]},
        ]}})
    }

    /// The open thread, showing one item: `kind` with `fields`.
    pub(in crate::ui::chat) fn showing(kind: &str, fields: Value) -> Harness<'static, App> {
        let mut harness = crate::app::offline_harness();
        harness.set_size(Vec2::new(1440.0, 900.0));
        load(harness.state_mut(), kind, fields);
        harness.run_steps(4);
        harness
    }

    /// Loads the thread that `showing` shows, as a server would send it.
    pub(in crate::ui::chat) fn load(app: &mut App, kind: &str, fields: Value) {
        let config = json!({"type": "snapshot", "config": {"settings": {}, "providers": [
            {"instanceId": "codex", "driver": "codex", "enabled": true, "status": "ready",
                "models": [model("gpt-5", "GPT-5"), model("gpt-6", "GPT-6")]}]}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [{"id": "t", "projectId": "p", "title": "Review the notes",
                "createdAt": AT, "updatedAt": AT,
                "modelSelection": {"instanceId": "codex", "model": "gpt-5"}}]}});
        let mut item = json!({"id": "i", "threadId": "t", "runId": "r", "status": "completed",
            "startedAt": AT, "updatedAt": AT, "type": kind});
        for (key, value) in fields.as_object().expect("the item's fields") {
            item[key] = value.clone();
        }
        let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
            "thread": {"id": "t", "projectId": "p", "title": "Review the notes"},
            "visibleTurnItems": [{"position": 0, "visibility": "local", "sourceThreadId": "t",
                "sourceItemId": "i", "item": item}],
            "updatedAt": AT}});
        app.load_offline(&config, &shell).expect("the shell loads");
        app.select_thread(Some("t".into()));
        app.load_offline_thread(&detail).expect("the thread loads");
    }

    fn message(fields: Value) -> Harness<'static, App> {
        let mut all = json!({"messageId": "m", "text": "Go on", "inputIntent": "turn_start",
            "attachments": []});
        for (key, value) in fields.as_object().expect("the message's fields") {
            all[key] = value.clone();
        }
        showing("user_message", all)
    }

    fn failed(failure: Value) -> Harness<'static, App> {
        showing("error", json!({"status": "failed", "failure": failure}))
    }

    /// The texts drawn last frame, with their place and color.
    pub(in crate::ui::chat) fn texts(
        harness: &Harness<'static, App>,
    ) -> Vec<(String, Rect, Option<Color32>)> {
        let shapes = &harness.output().shapes;
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                    text.galley.job.sections.first().map(|s| s.format.color),
                )),
                _ => None,
            })
            .collect()
    }

    pub(in crate::ui::chat) fn find(
        harness: &Harness<'static, App>,
        wanted: &str,
    ) -> Option<(Rect, Option<Color32>)> {
        texts(harness)
            .into_iter()
            .find(|(text, ..)| text == wanted)
            .map(|(_, rect, color)| (rect, color))
    }

    pub(in crate::ui::chat) fn shows(harness: &Harness<'static, App>, wanted: &str) -> bool {
        find(harness, wanted).is_some()
    }

    pub(in crate::ui::chat) fn click(harness: &mut Harness<'static, App>, pos: egui::Pos2) {
        harness.event(egui::Event::PointerMoved(pos));
        harness.run_steps(1);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.run_steps(2);
    }

    #[test]
    fn a_failed_error_says_what_failed_and_offers_the_verification() {
        let harness = failed(
            json!({"class": "provider", "message": "Verify your account.",
            "verificationUrl": VERIFY}),
        );
        assert!(shows(&harness, "Provider error"), "{:?}", texts(&harness));
        assert!(shows(&harness, "Verify your account."));
        assert!(shows(&harness, "Verify Google account"));
    }

    #[test]
    fn an_error_without_a_web_address_offers_no_verification() {
        for url in [
            Value::Null,
            json!(""),
            json!("https://"),
            json!("javascript:alert(1)"),
            json!("file:///etc/passwd"),
            json!("mailto:someone@example.com"),
            json!("accounts.google.com/signin/continue"),
            json!("https://example.com/signin/continue?a=1"),
            json!("https://accounts.google.com.example.com/signin/continue?a=1"),
            json!("https://accounts.google.com@example.com/signin/continue?a=1"),
            json!("http://accounts.google.com/signin/continue?a=1"),
            json!("https://accounts.google.com/logout?a=1"),
            json!(7),
        ] {
            let harness = failed(json!({"class": "provider", "message": "Broken",
                "verificationUrl": url}));
            assert!(shows(&harness, "Provider error"), "{url}");
            assert!(shows(&harness, "Broken"), "{url}");
            assert!(!shows(&harness, "Verify Google account"), "{url}");
        }
    }

    #[test]
    fn a_usage_limit_says_when_to_retry() {
        let failure = |reset: Value| {
            failed(json!({"class": "usage_limit", "message": "429 limit", "resetAt": reset}))
        };
        for reset in [Value::Null, json!(""), json!("soon"), json!(5)] {
            let harness = failure(reset.clone());
            let (_, color) = find(&harness, "Usage limit reached.")
                .unwrap_or_else(|| panic!("{reset}: {:?}", texts(&harness)));
            assert_eq!(color, Some(theme::warning_foreground()));
            assert!(!shows(&harness, "429 limit"));
        }
        let harness = failure(json!("2030-01-02T03:04:05.000Z"));
        assert!(
            texts(&harness).iter().any(|(text, ..)| text
                .starts_with("Usage limit reached. Retry after ")
                && text.ends_with(").")),
            "{:?}",
            texts(&harness)
        );
    }

    #[test]
    fn the_time_zone_is_read_once_and_only_for_a_reset_time() {
        let now = crate::timeline::parse_time(AT).expect("a time");
        let label = |reset: Value| {
            let mut read = false;
            let label = usage_limit_label(&json!({"resetAt": reset}), now, || {
                read = true;
                Some("Etc/UTC")
            });
            (label, read)
        };
        for reset in [Value::Null, json!(""), json!("soon"), json!(5)] {
            let expected = ("Usage limit reached.".to_owned(), false);
            assert_eq!(label(reset.clone()), expected, "{reset}");
        }
        let (named, read) = label(json!("2030-01-02T03:04:05.000Z"));
        assert!(read && named.ends_with(" (Etc/UTC)."), "{named}");
        // The same text in memory, not another reading of it.
        assert_eq!(time_zone().map(str::as_ptr), time_zone().map(str::as_ptr));
    }

    #[test]
    fn a_warning_stands_out_and_information_does_not() {
        let color = |level: Value| {
            let harness = showing(
                "system_notice",
                json!({"message": "The server is back.", "level": level}),
            );
            find(&harness, "The server is back.").expect("the notice").1
        };
        for level in [json!("warning"), Value::Null, json!("later")] {
            assert_eq!(color(level), Some(theme::warning_foreground()));
        }
        assert_ne!(color(json!("info")), Some(theme::warning_foreground()));
    }

    #[test]
    fn a_message_that_starts_a_new_session_says_so_above_it() {
        let harness = message(json!({"freshContext": true}));
        let (session, _) = find(&harness, "New session").expect("the divider");
        let (text, _) = find(&harness, "Go on").expect("the message");
        assert!(session.bottom() <= text.top());
        for absent in [json!(false), Value::Null, json!("yes")] {
            let harness = message(json!({"freshContext": absent}));
            assert!(!shows(&harness, "New session"), "{absent}");
        }
    }

    #[test]
    fn a_message_that_switched_the_model_says_so_under_it() {
        let harness = message(json!({"modelSwitch": {
            "from": {"instanceId": "codex", "model": "gpt-5"},
            "to": {"instanceId": "codex", "model": "gpt-6"}}}));
        let (note, _) = find(&harness, "GPT-5 \u{2192} GPT-6").expect("the note");
        let (text, _) = find(&harness, "Go on").expect("the message");
        assert!(note.top() >= text.bottom());
        for malformed in [Value::Null, json!({}), json!("gpt-6"), json!({"from": 1})] {
            let harness = message(json!({"modelSwitch": malformed}));
            assert!(shows(&harness, "Go on"), "{malformed}");
            assert!(
                !texts(&harness).iter().any(|t| t.0.contains('\u{2192}')),
                "{malformed}"
            );
        }
    }

    #[test]
    fn a_model_switch_names_only_what_changed() {
        let harness = message(json!({}));
        let selection = |model: &str, effort: Value| {
            let options = match effort {
                Value::Null => Value::Null,
                effort => json!([{"id": "reasoningEffort", "value": effort}]),
            };
            json!({"instanceId": "codex", "model": model, "options": options})
        };
        let label = |from: Value, to: Value| {
            let switch: ModelSwitch =
                serde_json::from_value(json!({"from": from, "to": to})).expect("a switch");
            harness.state().model_switch_label(&switch)
        };
        let (low, high) = (json!("low"), json!("high"));
        for (from, to, expected) in [
            // The same model at another effort.
            (
                selection("gpt-5", low.clone()),
                selection("gpt-5", high.clone()),
                Some("Low \u{2192} High"),
            ),
            (
                selection("gpt-5", low.clone()),
                selection("gpt-6", high.clone()),
                Some("GPT-5 Low \u{2192} GPT-6 High"),
            ),
            // No effort stated is the model's default, High.
            (
                selection("gpt-5", Value::Null),
                selection("gpt-6", high.clone()),
                Some("GPT-5 \u{2192} GPT-6"),
            ),
            (
                selection("gpt-5", Value::Null),
                selection("gpt-5", high.clone()),
                None,
            ),
            // Models the agent no longer lists.
            (
                selection("old-1", low.clone()),
                selection("old-2", high.clone()),
                Some("old-1 low \u{2192} old-2 high"),
            ),
            (
                selection("old-1", Value::Null),
                selection("old-1", high.clone()),
                None,
            ),
        ] {
            assert_eq!(
                label(from.clone(), to.clone()).as_deref(),
                expected,
                "{from} to {to}"
            );
        }
    }

    /// The button alone, outside the app: there, a click opens the address in a browser.
    #[test]
    fn the_verification_opens_only_on_a_click() {
        // The harness's context has the fonts.
        let ctx = crate::app::offline_harness().ctx.clone();
        let run = |events: Vec<egui::Event>| {
            let mut clicked = false;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 100.0))),
                events,
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                clicked = verification_button(ui, "i", VERIFY, 400.0);
            });
            output.drop_without_applying_deltas();
            clicked
        };
        let button = |pressed| egui::Event::PointerButton {
            pos: Pos2::new(60.0, 12.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(!run(Vec::new()));
        assert!(!run(vec![egui::Event::PointerMoved(Pos2::new(60.0, 12.0))]));
        assert!(!run(vec![button(true)]));
        assert!(run(vec![button(false)]));
        assert!(!run(Vec::new()));
    }

    #[test]
    fn a_script_s_backticks_do_not_close_its_fence() {
        assert_eq!(script_markdown("a();\n"), "```javascript\na();\n```");
        assert_eq!(
            script_markdown("`````js"),
            "``````javascript\n`````js\n``````"
        );
        assert_eq!(script_markdown(""), "```javascript\n\n```");
    }

    #[test]
    fn a_workflow_s_script_is_folded_under_its_heading() {
        let script: String = (0..40).map(|i| format!("step({i});\n")).collect();
        let mut harness = message(json!({"workflowScript": true, "text": script}));
        assert!(shows(&harness, "Workflow started"));
        let (more, _) = find(&harness, "Show full script").expect("the script is folded");
        click(&mut harness, more.center());
        assert!(!shows(&harness, "Show full script"));

        let short = message(json!({"workflowScript": true, "text": "step();"}));
        assert!(shows(&short, "Workflow started"));
        assert!(!shows(&short, "Show full script"));
        for absent in [json!(false), Value::Null, json!(1)] {
            let harness = message(json!({"workflowScript": absent}));
            assert!(!shows(&harness, "Workflow started"), "{absent}");
            assert!(shows(&harness, "Go on"), "{absent}");
        }
    }
}
