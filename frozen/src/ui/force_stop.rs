//! Force stop, for an agent that no longer answers Stop
//! (`useForceStopThread.ts`, `runStopNowItem` in `ThreadActivityBanners.tsx`).
//! The server marks an interrupt request `unresponsiveAt` when the provider
//! leaves it without an answer; the composer's Stop then asks before killing
//! the agent's processes.
//!
//! Not ported: the "Stopping" line at the end of the timeline, and forcing
//! the background work of a run that already ended.

use eframe::egui::{Response, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::{Detail, Run};
use crate::ui::thread_menu::Confirm;
use crate::ui::toasts::{Kind, Toast};

/// The confirmation's command, which `confirm_dialog` gives to
/// [`App::force_stop`]; the server has no such command.
pub(crate) const COMMAND: &str = "pluto.thread.force-stop";
const REQUEST: &str = "force-stop:";

/// The run whose Stop the provider left without an answer
/// (`presentRunStop`'s `unresponsive`).
fn unresponsive_run(detail: &Detail) -> Option<&Run> {
    let latest = |wanted: fn(&Run) -> bool| {
        detail
            .runs
            .iter()
            .filter(|run| wanted(run))
            .max_by_key(|run| run.ordinal)
    };
    let run = latest(|run| matches!(run.status.as_str(), "preparing" | "starting" | "running"))
        .or_else(|| latest(|run| run.status != "queued"))?;
    let mut unresponsive = false;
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
        unresponsive = item
            .str("unresponsiveAt")
            .is_some_and(|at| crate::timeline::parse_time(at).is_some());
    }
    unresponsive.then_some(run)
}

impl App {
    /// `thread`, one on screen, and its run to force stop: one that ignored
    /// Stop, on a server that can.
    fn force_stop_target(&self, thread: Option<&str>) -> Option<(String, String)> {
        if !self.capability("threadForceStop") {
            return None;
        }
        let detail = self.open_detail(thread?)?;
        let run = unresponsive_run(&detail)?;
        Some((detail.id().to_owned(), run.id.clone()))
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
        let Some((thread, run)) = self.force_stop_target(self.selected.as_deref()) else {
            return false;
        };
        self.confirm = Some(Confirm {
            title: "Agent not responding to Stop".into(),
            message: "It may be short on memory. Force stop kills its processes.".into(),
            confirm_label: "Force stop",
            command: json!({"type": COMMAND, "threadId": thread, "runId": run}),
            more: Vec::new(),
        });
        true
    }

    /// Whether the run that `command` stops still ignores Stop, in a thread on
    /// screen.
    fn force_stop_stands(&self, command: &Value) -> bool {
        self.force_stop_target(command["threadId"].as_str())
            .is_some_and(|(thread, run)| command["threadId"] == thread && command["runId"] == run)
    }

    /// Closes the confirmation once its run answered, ended or left the
    /// screen: confirming would kill an idle agent and its background work.
    pub(crate) fn close_outdated_force_stop(&mut self) {
        if self.confirm.as_ref().is_some_and(|confirm| {
            confirm.command["type"] == COMMAND && !self.force_stop_stands(&confirm.command)
        }) {
            self.confirm = None;
        }
    }

    /// The confirmed Force stop, unless its run needs none any more.
    pub(crate) fn force_stop(&mut self, command: &Value) {
        if !self.force_stop_stands(command) {
            return;
        }
        let thread = command["threadId"].as_str().unwrap_or_default();
        self.notify(Kind::Info, "Force stopping...");
        self.send_request(
            format!("{REQUEST}{thread}"),
            "orchestration.forceStopThread",
            json!({"threadId": thread, "runId": command["runId"]}),
        );
    }

    /// A Force stop's answer; true when `key` was one.
    pub(crate) fn force_stop_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if !key.starts_with(REQUEST) {
            return false;
        }
        if let Some(toast) = outcome_toast(result) {
            self.toasts.add(toast);
        }
        true
    }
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

    /// Clicks the Stop button drawn under `label`, in thread `t`.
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
        harness.get_by_label(label).click();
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
