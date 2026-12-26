//! Settings → Scheduled Tasks (`ScheduledTasksSettings.tsx`,
//! `scheduledTasksSettings.logic.ts`): the environment's tasks, followed live
//! (`scheduledTasks.subscribe`), each with its schedule, next run and last
//! outcome, a switch that pauses it (`scheduledTasks.setEnabled`), and an
//! actions menu that runs it now (`scheduledTasks.runNow`) or, once that is
//! confirmed, deletes it (`scheduledTasks.delete`). A project scope keeps its
//! project's tasks.
//!
//! "New task" and Edit open the editor (`editor`, `ScheduledTaskEditorDialog`):
//! name, project, workspace (a new worktree off a base branch, the project
//! checkout, or a given checkout), prompt, model, the schedule (at a time on
//! chosen days, once at a date, every interval, or on webhook) and whether it
//! runs, saved with `scheduledTasks.upsert`. What a stored schedule holds that
//! the editor does not show is sent back as it was, and what the user did not
//! change follows the server while the form is open (`draft`). A webhook's own
//! fields are in `webhook`, and the requests it received in `deliveries`.
//!
//! Each request carries a number, so that a late answer changes nothing that
//! was opened since.
//!
//! Not ported: T3 Connect's relay, which gives a webhook a public address, the
//! base branch picker (the branch is typed), and the environment selector
//! (this client has one).

mod deliveries;
mod draft;
mod editor;
#[cfg(test)]
mod page_tests;
mod parts;
mod webhook;

use eframe::egui::{Rect, Ui};
use pluto_core::scheduled_tasks::reported_run_status;
use serde_json::{Value, json};

use crate::app::App;
use crate::model::ModelSelection;
use crate::protocol::{Action, NO_RECEIPT};
use crate::ui::context_menu;
use crate::ui::settings::{Control, Row, RowAction, Section};
use crate::ui::settings_parts::{Said, confirm};
use crate::ui::toasts::{Kind, Toast};
use deliveries::Deliveries;
use draft::{Draft, Mode, Rotation};

/// The page's index among the settings pages (after Pluto's own).
pub const SCHEDULED_TASKS_PAGE: usize = 12;

const WEEKDAY_LABELS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

const STREAM: &str = "scheduled-tasks";
/// The name that a dialog holds in `App::open_menu` while no menu of its own is open.
const HOLD: &str = "scheduled-dialog";

/// The page's state: the live list, an open actions menu, and the dialogs.
#[derive(Default)]
pub(crate) struct ScheduledTasks {
    tasks: Option<Result<Vec<Value>, String>>,
    /// The server sends the list's changes.
    following: bool,
    /// Something showed the tasks in this frame.
    watched: bool,
    /// The number of the last request.
    requests: u64,
    menu: Option<(String, context_menu::State)>,
    editor: Option<Draft>,
    deliveries: Option<Deliveries>,
    /// The task to delete, by its id, once that is confirmed.
    deleting: Option<String>,
}

impl ScheduledTasks {
    fn next_request(&mut self) -> u64 {
        self.requests += 1;
        self.requests
    }

    /// Nothing of the last server's stays, nor of the answers to come from it.
    pub(crate) fn forget_server(&mut self) {
        *self = Self {
            requests: self.requests,
            ..Self::default()
        };
    }

    /// The task `id`, as the server had it last.
    fn task(&self, id: &str) -> Option<&Value> {
        let tasks = self.tasks.as_ref()?.as_ref().ok()?;
        tasks.iter().find(|task| task["id"] == id)
    }
}

const WEEKDAY_ORDER: [u64; 7] = [1, 2, 3, 4, 5, 6, 0];
const WEEKDAY_SHORT: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

/// How the editor writes a one-time task's date and time.
const RUN_AT_FORMAT: &str = "%Y-%m-%d %H:%M";

/// A one-time schedule's date and time on this machine's clock; empty for any other schedule.
fn local_run_at(schedule: &Value) -> String {
    schedule["runAt"]
        .as_str()
        .and_then(crate::timeline::parse_time)
        .map(|at| {
            at.with_timezone(&chrono::Local)
                .format(RUN_AT_FORMAT)
                .to_string()
        })
        .unwrap_or_default()
}

/// `scheduleLabel`.
pub(crate) fn schedule_label(schedule: &Value) -> String {
    match schedule["type"].as_str() {
        Some("webhook") => "On webhook".into(),
        Some("interval") => {
            let ms = schedule["everyMs"].as_f64().unwrap_or(0.0);
            let minutes = ms / 60_000.0;
            if minutes.fract() == 0.0 {
                format!("Every {minutes} min")
            } else {
                format!("Every {} sec", (ms / 1000.0).round())
            }
        }
        Some("once") => format!("Once, {}", local_run_at(schedule)),
        Some("fixed_time") => {
            let weekdays: Vec<u64> = schedule["weekdays"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .collect();
            let days = if weekdays.is_empty() {
                "Daily".to_owned()
            } else if weekdays.len() == 5 && weekdays.iter().all(|d| (1..=5).contains(d)) {
                "Weekdays".to_owned()
            } else {
                weekdays
                    .iter()
                    .filter_map(|d| WEEKDAY_LABELS.get(*d as usize))
                    .copied()
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            format!(
                "{days} at {}",
                schedule["timeOfDay"].as_str().unwrap_or_default()
            )
        }
        _ => "Unknown schedule".into(),
    }
}

/// `relativeLabel`: "in 5m" for an upcoming run, the past as "5m ago".
pub(crate) fn relative_label(value: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> String {
    let Some(at) = value.and_then(crate::timeline::parse_time) else {
        return "Not scheduled".into();
    };
    let diff = (at - now).num_milliseconds();
    if diff <= 0 {
        let past = crate::ui::widgets::relative_time(value.unwrap_or_default(), now);
        return if past.is_empty() {
            "Not scheduled".into()
        } else {
            past
        };
    }
    let minutes = (diff as f64 / 60_000.0).ceil() as i64;
    if minutes < 2 {
        return "in under a minute".into();
    }
    if minutes < 60 {
        return format!("in {minutes}m");
    }
    let hours = (minutes as f64 / 60.0).round() as i64;
    if hours < 24 {
        return format!("in {hours}h");
    }
    format!("in {}d", (hours as f64 / 24.0).round() as i64)
}

impl App {
    /// Follows the environment's tasks (`scheduledTasksLive`) once connected, for as long as this
    /// is called at every frame.
    pub(crate) fn watch_scheduled_tasks(&mut self) {
        self.scheduled.watched = true;
        if !self.connected() {
            return;
        }
        // A server that cannot list them is asked again once the page is opened again. Once open,
        // a connection that comes back opens the stream again by itself.
        let failed = matches!(self.scheduled.tasks, Some(Err(_)));
        if self.scheduled.following || failed {
            return;
        }
        self.scheduled.following = true;
        self.send(Action::Stream {
            key: STREAM.into(),
            method: "scheduledTasks.subscribe",
            payload: json!({}),
        });
    }

    /// The live list, once it arrived.
    pub(crate) fn scheduled_task_list(&self) -> Option<&Result<Vec<Value>, String>> {
        self.scheduled.tasks.as_ref()
    }

    /// `scheduledTasks.setEnabled` or `scheduledTasks.runNow` for `task`.
    pub(crate) fn scheduled_task_action(&mut self, task: &str, method: &'static str, extra: Value) {
        if method == "scheduledTasks.runNow" {
            let task = self.scheduled.task(task);
            let agent = task.and_then(|task| task["modelSelection"]["instanceId"].as_str());
            let agent = agent.unwrap_or_default().to_owned();
            // The thread that its runs go on in, if it has one.
            let thread = task.and_then(|task| task["threadId"].as_str());
            let thread = thread.unwrap_or_default().to_owned();
            if !self.may_start_turn_in(&thread, &agent) {
                return;
            }
        }
        let mut input = json!({"id": task});
        if let (Some(input), Some(extra)) = (input.as_object_mut(), extra.as_object()) {
            input.extend(extra.clone());
        }
        self.send_request(format!("scheduled-mutation:{task}"), method, input);
    }

    pub(crate) fn scheduled_tasks_sections(&mut self) -> Vec<Section> {
        self.watch_scheduled_tasks();
        let row =
            |id: String, title: String, description: String, status: Option<String>, control| Row {
                id,
                title,
                description,
                status,
                layers: false,
                reset: false,
                control,
            };
        let note = |title: &str, description: &str| {
            row(
                "scheduled-note".into(),
                title.into(),
                description.into(),
                None,
                Control::None,
            )
        };
        let rows = if !self.connected() {
            vec![note(
                "Environment disconnected",
                "Reconnect this environment to view its scheduled tasks.",
            )]
        } else {
            match &self.scheduled.tasks {
                None => vec![note("Loading scheduled tasks…", "")],
                Some(Err(error)) => vec![note("Could not load scheduled tasks", error)],
                Some(Ok(tasks)) => {
                    // `matchesScheduledTaskScope`.
                    let project = self.settings_project().map(|p| p.id);
                    let tasks: Vec<&Value> = tasks
                        .iter()
                        .filter(|t| {
                            project
                                .as_ref()
                                .is_none_or(|id| t["projectId"] == id.as_str())
                        })
                        .collect();
                    if tasks.is_empty() {
                        vec![note(
                            "No scheduled tasks",
                            "No tasks match this environment and project selection.",
                        )]
                    } else {
                        tasks
                            .into_iter()
                            .map(|task| {
                                let enabled = task["enabled"] == true;
                                let webhook = task["schedule"]["type"] == "webhook";
                                let when = if let Some(why) = task["blockedByPolicy"].as_str() {
                                    why.to_owned()
                                } else if !enabled {
                                    "Paused".to_owned()
                                } else if webhook {
                                    "Listening".to_owned()
                                } else if let Some(next) = task["nextRunAt"].as_str() {
                                    format!("Next run {}", relative_label(Some(next), self.now))
                                } else {
                                    "Not scheduled".to_owned()
                                };
                                let mut status =
                                    format!("{} · {when}", schedule_label(&task["schedule"]));
                                let last = reported_run_status(task);
                                if let Some(last) = last.filter(|last| *last != "never") {
                                    status.push_str(&format!(" · {last}"));
                                }
                                if let Some(error) = task["lastRunError"].as_str() {
                                    status.push_str(&format!(" · {error}"));
                                }
                                // `line-clamp-2`.
                                let prompt: String = task["prompt"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .lines()
                                    .take(2)
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                row(
                                    format!(
                                        "scheduled:{}",
                                        task["id"].as_str().unwrap_or_default()
                                    ),
                                    task["title"].as_str().unwrap_or_default().to_owned(),
                                    prompt,
                                    Some(status),
                                    Control::SwitchMenu(enabled),
                                )
                            })
                            .collect()
                    }
                }
            }
        };
        vec![Section {
            title: "Scheduled tasks".into(),
            project: None,
            unavailable: None,
            rows,
        }]
    }

    /// A row's switch or actions menu.
    pub(crate) fn apply_scheduled(&mut self, id: &str, action: RowAction) {
        let Some(task) = id.strip_prefix("scheduled:") else {
            return;
        };
        match action {
            RowAction::Toggle(on) => self.send_request(
                format!("scheduled-mutation:{task}"),
                "scheduledTasks.setEnabled",
                json!({"id": task, "enabled": on}),
            ),
            RowAction::Menu(at) => {
                self.scheduled.menu = Some((task.to_owned(), context_menu::State::new(at)));
            }
            _ => {}
        }
    }

    /// The actions menu: Edit, Run now, or the requests received for a webhook task, and Delete.
    pub(crate) fn scheduled_context_menu(&mut self, ui: &mut eframe::egui::Ui) {
        let Some((task, state)) = self.scheduled.menu.take() else {
            return;
        };
        let webhook = self.scheduled.task(&task).is_some_and(is_webhook);
        let mut items = vec![context_menu::Item::new("edit", "Edit")];
        items.push(if webhook {
            context_menu::Item::new("deliveries", "Deliveries")
        } else {
            context_menu::Item::new("run", "Run now")
        });
        items.push(context_menu::Item {
            destructive: true,
            ..context_menu::Item::new("delete", "Delete")
        });
        let mut open = Some(state);
        let picked = context_menu::show(ui, &mut open, &items);
        match picked.as_deref() {
            Some("edit") => self.edit_scheduled_task(&task),
            Some("deliveries") => self.open_scheduled_deliveries(&task),
            Some("run") => {
                self.scheduled_task_action(&task, "scheduledTasks.runNow", json!({}));
            }
            Some("delete") => self.scheduled.deleting = Some(task.clone()),
            _ => {}
        }
        if let Some(state) = open {
            self.scheduled.menu = Some((task, state));
        }
    }

    /// Opens the editor on a new task, in the scoped project, else the first
    /// one a picker offers.
    pub(crate) fn new_scheduled_task(&mut self) {
        let project = self
            .settings_project()
            .or_else(|| self.pickable_projects().first().map(|p| (*p).clone()));
        let model = project
            .as_ref()
            .map(|p| self.project_default_model(p))
            .or_else(|| Some(self.state.config["settings"]["defaultModelSelection"].clone()))
            .and_then(|v| serde_json::from_value::<ModelSelection>(v).ok())
            .filter(|m| !m.model.is_empty());
        self.scheduled.editor = Some(Draft::new(project.map(|p| p.id).unwrap_or_default(), model));
    }

    pub(crate) fn edit_scheduled_task(&mut self, id: &str) {
        if let Some(draft) = self.scheduled.task(id).map(Draft::from_task) {
            self.scheduled.editor = Some(draft);
        }
    }

    /// Every frame, once the page is drawn: the dialogs over it, and the end of what it left behind.
    pub(crate) fn scheduled_task_editor(&mut self, ui: &mut Ui, screen: Rect) {
        self.settle_scheduled_tasks();
        self.scheduled_editor_dialog(ui, screen);
        self.scheduled_deliveries_dialog(ui, screen);
        self.scheduled_deletion(ui, screen);
        // The page closes on an Escape unless a menu is open. While something of ours is over it,
        // the Escape is ours: it holds the place of a menu.
        let over = self.scheduled.editor.is_some()
            || self.scheduled.deliveries.is_some()
            || self.scheduled.deleting.is_some()
            || self.scheduled.menu.is_some();
        if over && self.open_menu.is_none() {
            self.open_menu = Some(HOLD.into());
        } else if !over && self.open_menu.as_deref() == Some(HOLD) {
            self.open_menu = None;
        }
    }

    /// Asks before `scheduledTasks.delete`.
    fn scheduled_deletion(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(id) = self.scheduled.deleting.take() else {
            return;
        };
        // Another device may have deleted it meanwhile.
        let Some(task) = self.scheduled.task(&id) else {
            return;
        };
        let title = format!("Delete \"{}\"?", task["title"].as_str().unwrap_or_default());
        let about = if is_webhook(task) {
            "This cannot be undone. Its webhook URL stops working at once."
        } else {
            "This cannot be undone."
        };
        match confirm(ui, screen, &title, about, "Delete") {
            Some(Said::Go) => self.send_request(
                format!("scheduled-mutation:{id}"),
                "scheduledTasks.delete",
                json!({"id": id}),
            ),
            Some(Said::Close) => {}
            None => self.scheduled.deleting = Some(id),
        }
    }

    /// Ends what no longer has a reason: the dialogs once their page closed, the stream once
    /// nothing shows the tasks, and what waits for an answer once the connection is lost.
    fn settle_scheduled_tasks(&mut self) {
        if self.settings_page != Some(SCHEDULED_TASKS_PAGE) {
            self.scheduled.editor = None;
            self.scheduled.deliveries = None;
            self.scheduled.deleting = None;
            self.scheduled.menu = None;
        }
        if !std::mem::take(&mut self.scheduled.watched) {
            if self.scheduled.following {
                self.scheduled.following = false;
                self.send(Action::StopStream(STREAM.into()));
            }
            // The list stays, for what acts on a task by its id.
            self.scheduled.tasks = self.scheduled.tasks.take().filter(Result::is_ok);
        }
        if self.connected() {
            return;
        }
        // Nor can what is asked be done: the page may be another once it is back.
        self.scheduled.deleting = None;
        if let Some(deliveries) = &mut self.scheduled.deliveries {
            deliveries.lose_connection();
        }
        if let Some(draft) = &mut self.scheduled.editor {
            draft.secret_lost |= draft.forget_secret();
            let rotating = matches!(draft.rotation.take(), Some(Rotation::Sent(_)));
            if draft.saving.take().is_some() || rotating {
                draft.error = Some(UNSAID.into());
            }
        }
    }

    /// The live list and the answers to what the page sent; true when `key` was one.
    pub(crate) fn scheduled_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if key == STREAM {
            // One that was on its way as the page closed says nothing any more.
            if self.scheduled.following {
                self.scheduled.following = result.is_ok();
                self.scheduled.tasks = Some(match result {
                    Ok(value) => Ok(value["tasks"].as_array().cloned().unwrap_or_default()),
                    Err(error) => Err(error.clone()),
                });
            }
            return true;
        }
        let Some((asked, about)) = key.split_once(':') else {
            return false;
        };
        let request = about.parse().unwrap_or_default();
        match asked {
            "scheduled-upsert" => self.task_saved(request, result),
            "scheduled-rotate" => self.webhook_rotated(request, result),
            "scheduled-deliveries" => self.deliveries_result(request, result),
            "scheduled-delivery" => self.delivery_result(request, result),
            "scheduled-mutation" => {
                if let Err(error) = result {
                    self.scheduled_failed("Could not update scheduled task", error);
                }
            }
            _ => return false,
        }
        true
    }

    fn scheduled_failed(&mut self, title: &str, error: &str) {
        let toast = Toast::new(Kind::Error, title).description(said(error));
        self.toasts.add(toast);
    }

    /// Closes the editor that asked for the save, or says there why it was not made.
    fn task_saved(&mut self, request: u64, result: &Result<Value, String>) {
        let title = "Could not save scheduled task";
        let editor = self.scheduled.editor.as_mut();
        match (editor.filter(|draft| draft.saving == Some(request)), result) {
            (Some(_), Ok(_)) => self.scheduled.editor = None,
            (Some(draft), Err(error)) => {
                draft.saving = None;
                draft.error = Some(format!("{title}: {}", said(error)));
            }
            (None, Ok(_)) => {}
            (None, Err(error)) => self.scheduled_failed(title, error),
        }
    }

    fn webhook_rotated(&mut self, request: u64, result: &Result<Value, String>) {
        let title = "Could not rotate webhook URL";
        if let Ok(answer) = result {
            // The list follows on its own, but until then it would have the dead address copied.
            let task = &answer["task"];
            let tasks = self.scheduled.tasks.as_mut();
            let tasks = tasks.and_then(|tasks| tasks.as_mut().ok());
            let listed = tasks.and_then(|tasks| {
                let mut tasks = tasks.iter_mut();
                tasks.find(|listed| task["id"].is_string() && listed["id"] == task["id"])
            });
            if let Some(listed) = listed {
                listed.clone_from(task);
            }
        }
        let editor = self.scheduled.editor.as_mut();
        let editor = editor.filter(|draft| draft.rotation == Some(Rotation::Sent(request)));
        match (editor, result) {
            (Some(draft), _) => {
                draft.rotation = None;
                draft.copied = None;
                if let Err(error) = result {
                    draft.error = Some(format!("{title}: {}", said(error)));
                }
            }
            (None, Ok(_)) => {}
            (None, Err(error)) => self.scheduled_failed(title, error),
        }
    }
}

fn is_webhook(task: &Value) -> bool {
    task["schedule"]["type"] == "webhook"
}

/// What a request that may have been carried out says when its answer never came.
const UNSAID: &str = "The connection dropped before the server answered. What you asked may have \
    been done: look at the task before trying again.";

/// A failure's words. The connection's own speak of a conversation, which there is none of here.
fn said(error: &str) -> String {
    if error == NO_RECEIPT { UNSAID } else { error }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_read_like_upstream() {
        assert_eq!(
            schedule_label(&json!({"type": "interval", "everyMs": 900_000})),
            "Every 15 min"
        );
        assert_eq!(
            schedule_label(
                &json!({"type": "fixed_time", "timeOfDay": "09:00", "weekdays": [1, 2, 3, 4, 5]})
            ),
            "Weekdays at 09:00"
        );
        assert_eq!(
            schedule_label(
                &json!({"type": "fixed_time", "timeOfDay": "18:30", "weekdays": [0, 6]})
            ),
            "Sun, Sat at 18:30"
        );
        assert_eq!(schedule_label(&json!({"type": "webhook"})), "On webhook");
        let now = chrono::Utc::now();
        let later = |m: i64| (now + chrono::Duration::minutes(m)).to_rfc3339();
        assert_eq!(relative_label(Some(&later(30)), now), "in 30m");
        assert_eq!(relative_label(Some(&later(180)), now), "in 3h");
        assert_eq!(relative_label(None, now), "Not scheduled");
    }

    #[test]
    fn drafts_become_upstream_schedules() {
        let mut draft = Draft::new("p".into(), None);
        assert_eq!(
            draft.schedule().unwrap(),
            json!({"type": "fixed_time", "timeOfDay": "09:00", "weekdays": [1, 2, 3, 4, 5]})
        );
        draft.timing.weekdays = (0..7).collect();
        assert_eq!(
            draft.schedule().unwrap(),
            json!({"type": "fixed_time", "timeOfDay": "09:00"})
        );
        draft.timing.mode = Mode::Interval;
        draft.timing.interval_minutes = "0.5".into();
        assert!(draft.schedule().is_err());
        draft.timing.interval_minutes = "30".into();
        assert_eq!(
            draft.schedule().unwrap(),
            json!({"type": "interval", "everyMs": 1_800_000})
        );
        draft.timing.mode = Mode::Webhook;
        assert_eq!(
            draft.schedule().unwrap(),
            json!({"type": "webhook", "signature": null, "maxDeliveryAgeMinutes": null})
        );
        // An edit keeps its task's fields.
        let task = json!({"id": "t", "title": "Daily", "prompt": "Go", "enabled": false,
            "projectId": "p", "threadId": null,
            "schedule": {"type": "interval", "everyMs": 3_600_000},
            "workspaceStrategy": {"type": "root"},
            "modelSelection": {"instanceId": "codex", "model": "gpt"},
            "runtimeMode": "approval-required", "interactionMode": "plan"});
        let draft = Draft::from_task(&task);
        assert_eq!(draft.timing.interval_minutes, "60");
        assert_eq!(draft.place.kind, "root");
        assert_eq!(draft.runtime_mode, "approval-required");
    }
    fn task(schedule: Value) -> Value {
        json!({"id": "t", "title": "T", "prompt": "Go", "enabled": true, "projectId": "p",
            "schedule": schedule, "workspaceStrategy": {"type": "root"}})
    }

    #[test]
    fn an_edit_keeps_the_kind_of_schedule_and_what_it_does_not_show() {
        for schedule in [
            json!({"type": "once", "runAt": "2027-01-31T09:00:30+02:00"}),
            json!({"type": "webhook", "signature": null, "maxDeliveryAgeMinutes": 5,
                "dedupe": {"replayKey": "{{body.id}}"}, "filters": [{"path": "body.a"}]}),
            json!({"type": "on_full_moon", "phase": 4}),
            json!({"type": "interval", "everyMs": 900_000, "later": true}),
        ] {
            let draft = Draft::from_task(&task(schedule.clone()));
            assert_eq!(draft.schedule().unwrap(), schedule);
        }
        // A stored secret never goes back.
        let signed = json!({"type": "webhook", "signature": {"header": "x", "secret": "s"}});
        let saved = Draft::from_task(&task(signed)).schedule().unwrap();
        assert_eq!(saved["signature"], json!({"header": "x"}));
    }

    #[test]
    fn a_new_task_starts_in_an_open_project_a_pinned_one_first() {
        let mut harness = crate::app::offline_harness();
        let app = harness.state_mut();
        let at = "2026-01-01T00:00:00.000Z";
        let archived = json!({"id": "archived", "archivedAt": at, "pinnedAt": at});
        let open = json!({"id": "open"});
        let pinned = json!({"id": "pinned", "pinnedAt": at});
        let mut project_of = |projects: Value| {
            let config = json!({"type": "snapshot", "config": {"providers": []}});
            let shell = json!({"kind": "snapshot", "snapshot":
                {"snapshotSequence": 1, "projects": projects, "threads": []}});
            app.load_offline(&config, &shell).unwrap();
            app.new_scheduled_task();
            app.scheduled.editor.take().unwrap().project_id
        };
        assert_eq!(project_of(json!([archived, open])), "open");
        assert_eq!(project_of(json!([archived, open, pinned])), "pinned");
        assert_eq!(project_of(json!([archived])), "");
        assert_eq!(project_of(json!([])), "");
    }

    #[test]
    fn a_one_time_task_takes_a_local_date() {
        let mut draft = Draft::new("p".into(), None);
        draft.timing.mode = Mode::Once;
        assert!(draft.schedule().is_err());
        draft.timing.run_at = "2027-02-30 09:00".into();
        assert!(draft.schedule().is_err());
        draft.timing.run_at = "2027-01-31 09:00".into();
        let schedule = draft.schedule().unwrap();
        assert_eq!(schedule["type"], "once");
        assert_eq!(local_run_at(&schedule), "2027-01-31 09:00");
        assert_eq!(schedule_label(&schedule), "Once, 2027-01-31 09:00");
        assert_eq!(
            schedule_label(&json!({"type": "on_full_moon"})),
            "Unknown schedule"
        );
    }
}
