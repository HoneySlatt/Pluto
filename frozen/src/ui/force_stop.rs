//! Force stop, for an agent that no longer answers Stop
//! (`useForceStopThread.ts`, `runStopNowItem` in `ThreadActivityBanners.tsx`).
//! The server marks an interrupt request `unresponsiveAt` when the provider
//! leaves it without an answer; the composer's Stop then asks before killing
//! the agent's processes. So does the "Stopping" notice, for the work that a
//! run left going when it ended as well: T3 has it as a line at the end of the
//! timeline, where Pluto's notices are over the composer.

use std::collections::HashSet;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use eframe::egui::{Response, WidgetInfo, WidgetType};
use pluto_core::background_tasks;
use pluto_core::forge::one_line;
use serde_json::{Value, json};

use crate::app::App;
use crate::model::{Detail, Run, Thread};
use crate::ui::composer_notices::{Notice, NoticeAction, Priority, Variant};
use crate::ui::thread_menu::Confirm;
use crate::ui::toasts::{Kind, Toast};

/// The confirmation's command, which `confirm_dialog` gives to
/// [`App::force_stop`]; the server has no such command.
pub(crate) const COMMAND: &str = "pluto.thread.force-stop";
const REQUEST: &str = "force-stop:";
const IGNORED: &str = "Agent not responding to Stop";
const SHORT: &str = "It may be short on memory.";
const KILLS: &str = "It may be short on memory. Force stop kills its processes.";
/// The characters of each name of what a Force stop kills.
const NAME: usize = 100;
/// The right that the server asks of who forces a stop.
const OPERATE: &str = "orchestration:operate";

/// `RunStopPresentation`: a Stop that the provider has not finished.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RunStop {
    run: String,
    since: Option<DateTime<Utc>>,
    /// It was not confirmed in time.
    unresponsive: bool,
    /// The run had ended: the Stop was for the work that it left going.
    background: bool,
}

/// `presentRunStop`: the last Stop of the run at work, else that of the last one that ran, which
/// counts only once its provider left it without an answer.
fn run_stop(detail: &Detail) -> Option<RunStop> {
    let latest = |wanted: fn(&Run) -> bool| {
        detail
            .runs
            .iter()
            .filter(|run| wanted(run))
            .max_by_key(|run| run.ordinal)
    };
    let working = latest(|run| matches!(run.status.as_str(), "preparing" | "starting" | "running"));
    let run = working.or_else(|| latest(|run| run.status != "queued"))?;
    let mut request = None;
    // The kind first: hardly an item of a long thread is a Stop.
    let stops = detail.turn_items.iter().filter(|item| {
        matches!(
            item.kind.as_str(),
            "run_interrupt_request" | "run_interrupt_result"
        ) && item.run_id.as_deref() == Some(run.id.as_str())
            && item.status != "cancelled"
    });
    for item in stops {
        if item.kind == "run_interrupt_result" {
            return None;
        }
        // The last request counts: asking again gives the agent its time again.
        request = Some(item);
    }
    let request = request?;
    let marked = request.str("unresponsiveAt");
    let unresponsive = marked.is_some_and(|at| crate::timeline::parse_time(at).is_some());
    let since = request.started_at.as_deref().unwrap_or(&request.updated_at);
    (working.is_some() || unresponsive).then(|| RunStop {
        run: run.id.clone(),
        since: crate::timeline::parse_time(since),
        unresponsive,
        background: working.is_none(),
    })
}

/// The run whose Stop the provider left without an answer.
#[cfg(test)]
fn unresponsive_run(detail: &Detail) -> Option<&Run> {
    let stop = run_stop(detail).filter(|stop| stop.unresponsive)?;
    detail.run(&stop.run)
}

/// The ids of the work in the background of `thread`.
fn task_ids(thread: &Thread) -> Vec<&Value> {
    let tasks = thread.pending_background_tasks.iter();
    tasks.map(|task| &task["taskId"]).collect()
}

/// The work in the background that a Force stop kills with the agent, each on a line of its own: an
/// agent chose the names. All of it, as nothing brings it back.
fn named(tasks: &[Value]) -> String {
    let name = |task: &Value| {
        let label = one_line(background_tasks::label(task));
        match label.char_indices().nth(NAME) {
            Some((end, _)) => format!("\n\u{2022} {}\u{2026}", label[..end].trim_end()),
            None => format!("\n\u{2022} {label}"),
        }
    };
    tasks.iter().map(name).collect()
}

/// Whether `stop` is of something that still goes in `thread`: the work in the background can have
/// ended by itself.
fn goes_on(stop: &RunStop, thread: &Thread) -> bool {
    !stop.background || !thread.pending_background_tasks.is_empty()
}

impl App {
    /// `canForceStop`: the server can, and this connection has the right to ask.
    fn can_force_stop(&self) -> bool {
        self.capability("threadForceStop") && self.access.may(OPERATE)
    }

    /// `thread`, one on screen, and its Stop to force: one that its provider ignored.
    fn force_stop_target(&self, thread: Option<&str>) -> Option<(Arc<Thread>, RunStop)> {
        if !self.can_force_stop() {
            return None;
        }
        let detail = self.open_detail(thread?)?;
        let listed = self.listed_thread(detail.id()).cloned();
        let thread = listed.or_else(|| detail.shell_thread().map(Arc::new))?;
        let stop = run_stop(&detail).filter(|stop| stop.unresponsive && goes_on(stop, &thread))?;
        Some((thread, stop))
    }

    /// `runStopNowItem`: a Stop that the provider has not finished, how long ago it was asked, and
    /// Force stop once it stops answering.
    pub(crate) fn stopping_notice(&self, thread: &Thread) -> Option<Notice> {
        let revision = self.detail_revision(&thread.id);
        let stop = self.run_stops.get(&thread.id, revision, || {
            run_stop(&*self.open_detail(&thread.id)?)
        });
        let stop = stop.filter(|stop| goes_on(stop, thread))?;
        let id = notice_of(&thread.id);
        let forcing = self.notice_busy.contains(&id);
        let (variant, icon, title) = if stop.unresponsive {
            (Variant::Warning, "triangle-alert", IGNORED)
        } else {
            (Variant::Default, "stop-square", "Stopping")
        };
        let mut notice = Notice::new(id, variant, Priority::Activity, icon, title.into());
        notice.since = stop.since;
        let able = self.can_force_stop();
        if stop.unresponsive {
            // Who cannot force stop has none to hear of.
            let said = if able { KILLS } else { SHORT };
            notice.description = Some(said.into());
            // A narrow window has no room for it.
            notice.tooltip = Some(said.into());
        }
        if stop.unresponsive && able {
            let label = if forcing {
                "Force stopping..."
            } else {
                "Force stop"
            };
            notice.actions.push((label.into(), NoticeAction::ForceStop));
        }
        Some(notice)
    }

    /// Names a Stop button of the composer after what it does now, in its
    /// tooltip and to a screen reader. Worked out only when one of them asks.
    pub(crate) fn describe_stop(&self, button: Response) -> Response {
        let forces = || self.force_stop_target(self.selected.as_deref()).is_some();
        button.widget_info(|| {
            let name = if forces() {
                "Force stop"
            } else {
                "Stop generation"
            };
            WidgetInfo::labeled(WidgetType::Button, true, name)
        });
        button.on_hover_ui(|ui| {
            ui.label(if forces() { "Force stop" } else { "Interrupt" });
        })
    }

    /// Asks before a Force stop; false when a plain Stop is the one to send.
    pub(crate) fn ask_force_stop(&mut self) -> bool {
        let Some((thread, stop)) = self.force_stop_target(self.selected.as_deref()) else {
            return false;
        };
        if self.notice_busy.contains(&notice_of(&thread.id)) {
            return true;
        }
        let tasks = &thread.pending_background_tasks;
        let mut message = KILLS.to_owned();
        if !tasks.is_empty() {
            message += " What still runs in the background ends too:";
            message += &named(tasks);
        }
        self.confirm = Some(Confirm {
            title: IGNORED.into(),
            message,
            confirm_label: "Force stop",
            // `taskIds` is for `force_stop_stands` alone: the server takes none.
            command: json!({"type": COMMAND, "threadId": thread.id, "runId": stop.run,
                "taskIds": task_ids(&thread)}),
            more: Vec::new(),
        });
        true
    }

    /// Whether the run that `command` stops still ignores Stop, in a thread on
    /// screen, and all that would die with its agent was named: work in the
    /// background that began since was not.
    fn force_stop_stands(&self, command: &Value) -> bool {
        let target = self.force_stop_target(command["threadId"].as_str());
        target.is_some_and(|(thread, stop)| {
            let named: HashSet<&Value> = command["taskIds"]
                .as_array()
                .into_iter()
                .flatten()
                .collect();
            command["runId"] == stop.run.as_str()
                && task_ids(&thread).iter().all(|id| named.contains(id))
        })
    }

    /// Closes the confirmation once it no longer stands: confirming would kill
    /// an idle agent, or work that the reader was not told of.
    pub(crate) fn close_outdated_force_stop(&mut self) {
        if self.confirm.as_ref().is_some_and(|confirm| {
            confirm.command["type"] == COMMAND && !self.force_stop_stands(&confirm.command)
        }) {
            self.confirm = None;
        }
    }

    /// The confirmed Force stop, unless its run needs none any more or one is on its way.
    pub(crate) fn force_stop(&mut self, command: &Value) {
        let thread = command["threadId"].as_str().unwrap_or_default();
        if !self.force_stop_stands(command) || !self.notice_busy.insert(notice_of(thread)) {
            return;
        }
        self.notify(Kind::Info, "Force stopping...");
        self.send_request(
            format!("{REQUEST}{thread}"),
            "orchestration.forceStopThread",
            json!({"threadId": thread, "runId": command["runId"]}),
        );
    }

    /// A Force stop's answer; true when `key` was one.
    pub(crate) fn force_stop_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        let Some(thread) = key.strip_prefix(REQUEST) else {
            return false;
        };
        self.notice_busy.remove(&notice_of(thread));
        if let Some(toast) = outcome_toast(result) {
            self.toasts.add(toast);
        }
        true
    }
}

/// The notice of the Stop under way in `thread`.
fn notice_of(thread: &str) -> String {
    format!("run-stop:{thread}")
}

/// What a Force stop's answer says; nothing when the agent is gone, which
/// the end of its turn shows.
fn outcome_toast(result: &Result<Value, String>) -> Option<Toast> {
    let value = match result {
        Ok(value) => value,
        Err(error) => {
            return Some(
                Toast::new(Kind::Error, "Could not force stop the agent")
                    .description(error.as_str()),
            );
        }
    };
    match value["outcome"].as_str() {
        Some("releasing") => Some(Toast::new(
            Kind::Info,
            "Turn stopped; the agent is still shutting down",
        )),
        Some("shared") => {
            let others = value["sharedWithThreadIds"].as_array().map_or(0, Vec::len);
            let shared = match others {
                0 => "It is shared with other working threads. Stop those to free it.".to_owned(),
                1 => "It is shared with 1 working thread. Stop that thread to free it.".to_owned(),
                n => format!("It is shared with {n} working threads. Stop those to free it."),
            };
            Some(
                Toast::new(Kind::Info, "Turn stopped; the agent process kept running")
                    .description(shared),
            )
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui;
    use serde_json::{Value, json};

    use super::*;

    const AT: &str = "2026-01-01T00:00:00.000Z";

    fn run(id: &str, ordinal: u64, status: &str) -> Value {
        json!({"id": id, "threadId": "t", "ordinal": ordinal, "status": status})
    }

    fn request(run: &str, status: &str, unresponsive_at: Value) -> Value {
        let mut item = json!({"id": format!("stop-{run}"), "threadId": "t", "runId": run,
            "ordinal": 1, "status": status, "type": "run_interrupt_request"});
        if !unresponsive_at.is_null() {
            item["unresponsiveAt"] = unresponsive_at;
        }
        item
    }

    /// Opens thread `t`, at work on run `r`, on a server that can force stop or not.
    fn open(app: &mut App, capable: bool, runs: Value, items: Value) {
        let config = json!({"type": "snapshot", "config": {"environment":
            {"capabilities": {"threadForceStop": capable}}}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [{"id": "t", "projectId": "p", "title": "T", "createdAt": AT,
                "updatedAt": AT, "status": "running", "latestRunId": "r", "activeRunId": "r",
                "modelSelection": {"instanceId": "codex", "model": "gpt"}}]}});
        app.load_offline(&config, &shell).unwrap();
        app.select_thread(Some("t".into()));
        let detail = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": {
            "thread": {"id": "t", "projectId": "p", "title": "T"}, "runs": runs,
            "turnItems": items, "updatedAt": AT}});
        app.load_offline_thread(&detail).unwrap();
    }

    #[test]
    fn stop_asks_to_force_only_a_run_that_does_not_answer() {
        let mut harness = crate::app::offline_harness();
        let app = harness.state_mut();
        let runs = json!([run("r", 1, "running")]);
        // Not stopped yet, or still answering.
        for items in [json!([]), json!([request("r", "running", Value::Null)])] {
            open(app, true, runs.clone(), items);
            app.interrupt();
            assert!(app.confirm.is_none());
        }
        let ignored = json!([request("r", "running", AT.into())]);
        // A server that cannot force stop keeps the plain Stop.
        open(app, false, runs.clone(), ignored.clone());
        app.interrupt();
        assert!(app.confirm.is_none());
        open(app, true, runs, ignored);
        app.interrupt();
        let confirm = app.confirm.as_ref().expect("Force stop asks first");
        assert_eq!(confirm.confirm_label, "Force stop");
        assert_eq!(confirm.command["threadId"], "t");
        assert_eq!(confirm.command["runId"], "r");
    }

    /// Clicks the composer's Stop button drawn under `label`, in thread `t`. The notice above it may
    /// have one of the same name.
    fn click_stop(items: Value, label: &str) -> egui_kittest::Harness<'static, App> {
        use egui_kittest::kittest::Queryable;
        let mut harness = crate::app::offline_harness();
        open(
            harness.state_mut(),
            true,
            json!([run("r", 1, "running")]),
            items,
        );
        harness.run_steps(3);
        let composer = harness.state().composer_rect.expect("the composer");
        let named = harness.get_all_by_label(label);
        let mut stops = named.filter(|button| composer.contains_rect(button.rect()));
        let stop = stops.next().expect("the composer's Stop");
        assert!(stops.next().is_none(), "two of them");
        stop.click();
        drop(stops);
        harness.run_steps(2);
        harness
    }

    #[test]
    fn the_stop_button_forces_once_confirmed() {
        let harness = click_stop(json!([]), "Stop generation");
        assert!(harness.state().confirm.is_none());
        let ignored = json!([request("r", "running", AT.into())]);
        for (key, sent) in [(egui::Key::Escape, false), (egui::Key::Enter, true)] {
            let mut harness = click_stop(ignored.clone(), "Force stop");
            assert!(harness.state().confirm.is_some());
            harness.key_press(key);
            harness.run_steps(2);
            let app = harness.state();
            assert!(app.confirm.is_none());
            assert_eq!(app.toasts.titles().contains(&"Force stopping..."), sent);
        }
    }

    #[test]
    fn a_confirmation_closes_once_its_run_needs_no_force() {
        let ignored = request("r", "running", AT.into());
        let answer = json!({"id": "a", "threadId": "t", "runId": "r", "ordinal": 2,
            "status": "completed", "type": "run_interrupt_result"});
        let running = json!([run("r", 1, "running")]);
        // The agent answers late, and its run ends; or a newer run starts,
        // even one that ignores its own Stop.
        let late = |app: &mut App| {
            let runs = json!([run("r", 1, "interrupted")]);
            open(app, true, runs, json!([ignored, answer]));
        };
        let newer = |app: &mut App| {
            let runs = json!([run("r", 1, "running"), run("s", 2, "running")]);
            let items = json!([ignored, request("s", "running", AT.into())]);
            open(app, true, runs, items);
        };
        let another = |app: &mut App| app.select_thread(Some("u".into()));
        let draft = |app: &mut App| app.select_thread(None);
        let changes: [&dyn Fn(&mut App); 4] = [&late, &newer, &another, &draft];
        for (at, change) in changes.into_iter().enumerate() {
            let mut harness = click_stop(json!([ignored]), "Force stop");
            // Seen again as it was, the question stays.
            open(harness.state_mut(), true, running.clone(), json!([ignored]));
            harness.run_steps(2);
            let app = harness.state_mut();
            let command = app.confirm.as_ref().expect("still asked").command.clone();
            change(app);
            // Confirmed in the same moment, it sends nothing.
            app.force_stop(&command);
            harness.run_steps(2);
            let app = harness.state();
            assert_eq!(app.toasts.titles(), [""; 0], "change {at}");
            assert!(app.confirm.is_none(), "change {at}");
        }
    }

    #[test]
    fn only_an_unanswered_stop_of_the_last_run_is_unresponsive() {
        let unresponsive = |runs: Value, items: Value| {
            let detail: Detail =
                serde_json::from_value(json!({"runs": runs, "turnItems": items})).unwrap();
            unresponsive_run(&detail).map(|run| run.id.clone())
        };
        let ignored = request("r", "running", AT.into());
        let running = json!([run("r", 1, "running")]);
        assert_eq!(
            unresponsive(running.clone(), json!([ignored])).as_deref(),
            Some("r")
        );
        // Withdrawn, answered, or asked again since.
        let withdrawn = request("r", "cancelled", AT.into());
        assert_eq!(unresponsive(running.clone(), json!([withdrawn])), None);
        let answer = json!({"id": "a", "threadId": "t", "runId": "r", "ordinal": 2,
            "status": "completed", "type": "run_interrupt_result"});
        assert_eq!(
            unresponsive(running.clone(), json!([ignored, answer])),
            None
        );
        let again = request("r", "running", Value::Null);
        assert_eq!(unresponsive(running.clone(), json!([ignored, again])), None);
        // A mark that is no time is none.
        for mark in [json!(""), json!("soon"), json!(3), json!({})] {
            let odd = request("r", "running", mark);
            assert_eq!(unresponsive(running.clone(), json!([odd])), None);
        }
        // A newer run at work has a Stop of its own; a queued one never ran.
        let newer = json!([run("r", 1, "running"), run("s", 2, "running")]);
        assert_eq!(unresponsive(newer, json!([ignored])), None);
        let queued = json!([run("r", 1, "waiting"), run("s", 2, "queued")]);
        assert_eq!(unresponsive(queued, json!([ignored])).as_deref(), Some("r"));
        assert_eq!(unresponsive(json!([]), json!([ignored])), None);
    }

    #[test]
    fn a_force_stop_says_how_it_ended() {
        let said = |result: Result<Value, String>| {
            outcome_toast(&result).map(|toast| {
                let description = toast.description.unwrap_or_default();
                (toast.title, description)
            })
        };
        let pair = |title: &str, description: &str| Some((title.into(), description.into()));
        assert_eq!(
            said(Ok(json!({"outcome": "killed", "sharedWithThreadIds": []}))),
            None
        );
        assert_eq!(said(Ok(json!({"outcome": "released"}))), None);
        assert_eq!(said(Ok(Value::Null)), None);
        assert_eq!(
            said(Ok(json!({"outcome": "releasing"}))),
            pair("Turn stopped; the agent is still shutting down", "")
        );
        let kept = "Turn stopped; the agent process kept running";
        assert_eq!(
            said(Ok(json!({"outcome": "shared"}))),
            pair(
                kept,
                "It is shared with other working threads. Stop those to free it."
            )
        );
        assert_eq!(
            said(Ok(
                json!({"outcome": "shared", "sharedWithThreadIds": ["a"]})
            )),
            pair(
                kept,
                "It is shared with 1 working thread. Stop that thread to free it."
            )
        );
        assert_eq!(
            said(Ok(
                json!({"outcome": "shared", "sharedWithThreadIds": ["a", "b"]})
            )),
            pair(
                kept,
                "It is shared with 2 working threads. Stop those to free it."
            )
        );
        assert_eq!(
            said(Err(
                "A new turn started, so nothing was force stopped.".into()
            )),
            pair(
                "Could not force stop the agent",
                "A new turn started, so nothing was force stopped."
            )
        );
    }

    #[test]
    fn a_force_stops_answer_reaches_it() {
        let mut harness = crate::app::offline_harness();
        let app = harness.state_mut();
        assert!(app.turn_send_result("force-stop:t", &Err("No.".into())));
        assert_eq!(app.toasts.titles(), ["Could not force stop the agent"]);
        assert!(!app.force_stop_result("launch:t", &Ok(Value::Null)));
    }
}
