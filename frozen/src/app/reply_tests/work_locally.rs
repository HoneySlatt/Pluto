//! "Work locally": the message of a setup that failed goes on in a thread of its own, without the
//! worktree, once, whatever is written, opened, refused or lost meanwhile.

use std::collections::HashMap;

use egui_kittest::kittest::{NodeT, Queryable};

use super::side_by_side::{both, content, list};
use super::work_locally_files::Files;
use super::*;
use crate::app::Page;
use crate::protocol::{NO_RECEIPT, THREAD_ID_TAKEN};

pub(super) const LABEL: &str = "Work locally";
pub(super) const LEAVING: &str = "Sending the message to a new thread\u{2026}";
const WENT_ON: &str = "The message went on in another thread.";

/// What T3's server does with a message whose worktree failed (`Orchestrator.ts`,
/// `ThreadLaunchService.ts`): it holds what is sent to such a thread until its setup is tried
/// again, applies a command once, and gives a thread's id once, even to one deleted since.
#[derive(Default)]
pub(super) struct Server {
    /// What it answered, by command.
    outcomes: HashMap<String, Result<(), String>>,
    threads: Vec<Value>,
    /// The messages that reached an agent, each with its thread, and those held.
    ran: Vec<(String, String)>,
    held: Vec<(String, String)>,
    /// The launches as they came.
    pub(super) launches: Vec<Value>,
    /// Why it refuses the next command.
    pub(super) refuses: Option<&'static str>,
    pub(super) files: Files,
    /// Its list of threads comes later.
    pub(super) lags: bool,
}

impl Server {
    /// Takes what left the client. Gives what the client should be told, which may be lost.
    pub(super) fn take(&mut self, desk: &mut Desk) -> Vec<Event> {
        let mut told = Vec::new();
        for action in desk.sent() {
            let (route, outcome) = match action {
                // An image that the thread shows, which has nothing to do here.
                Action::Request { key, .. } if key.starts_with("attachment:") => continue,
                Action::Request {
                    key,
                    method,
                    payload,
                } if Files::has(method) => {
                    let answer = self.files.answer(method, &payload);
                    told.push(match answer {
                        Ok(value) => Event::Data(Route::Rpc(key), value),
                        Err(reason) => Event::Failed(Route::Rpc(key), reason),
                    });
                    continue;
                }
                Action::Request {
                    key,
                    method: "orchestration.launchThread",
                    payload,
                } => {
                    self.launches.push(payload.clone());
                    // Its uploads are looked at first, which leaves no trace of a refusal.
                    let taken = self.files.claim(&payload);
                    let outcome =
                        taken.and_then(|()| self.once(&payload, |server| server.launch(&payload)));
                    (Route::Rpc(key), outcome)
                }
                Action::Dispatch(command) => {
                    let id = command["commandId"].as_str().expect("an id").to_owned();
                    let outcome = self.once(&command, |server| server.command(&command));
                    (Route::Command(id), outcome)
                }
                _ => continue,
            };
            told.push(match outcome {
                Ok(()) => Event::Data(route, json!({})),
                Err(reason) => Event::Failed(route, reason),
            });
        }
        told
    }

    fn once(
        &mut self,
        command: &Value,
        apply: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let id = command["commandId"].as_str().expect("an id").to_owned();
        if let Some(outcome) = self.outcomes.get(&id) {
            let refused = |_: String| "This command was previously rejected.".to_owned();
            return outcome.clone().map_err(refused);
        }
        let outcome = match self.refuses.take() {
            Some(reason) => Err(reason.to_owned()),
            None => apply(self),
        };
        self.outcomes.insert(id, outcome.clone());
        outcome
    }

    fn launch(&mut self, input: &Value) -> Result<(), String> {
        let id = input["threadId"].as_str().expect("an id");
        if self.threads.iter().any(|thread| thread["id"] == id) {
            return Err(THREAD_ID_TAKEN.into());
        }
        let mut thread = row(id);
        thread["title"] = input["title"].clone();
        self.threads.push(thread);
        let text = input["initialMessage"]["text"].as_str().expect("a text");
        self.ran.push((id.to_owned(), text.to_owned()));
        Ok(())
    }

    fn command(&mut self, command: &Value) -> Result<(), String> {
        let thread = command["threadId"].as_str().expect("a thread").to_owned();
        match command["type"].as_str().expect("a type") {
            "message.dispatch" => {
                let text = command["text"].as_str().expect("a text").to_owned();
                self.held.push((thread, text));
            }
            "prepared-run.retry" => {
                self.ran.push((thread.clone(), format!("Fix {thread}")));
                self.ran.append(&mut self.held);
            }
            // Reading a thread is told to the server.
            "thread.visit" => {}
            other => panic!("{other}: the thread is left as it is"),
        }
        Ok(())
    }

    /// The client's list has its threads.
    pub(super) fn list(&self, desk: &mut Desk) {
        for thread in &self.threads {
            list(desk, thread.clone());
        }
    }

    /// Takes what left and answers it, once the list has its threads.
    pub(super) fn serve(&mut self, desk: &mut Desk) {
        let told = self.take(desk);
        if !self.lags {
            self.list(desk);
        }
        for event in told {
            desk.receive(event);
        }
    }

    /// The same, when its answer comes before its list, which may be a while later.
    fn serve_then_list(&mut self, desk: &mut Desk) {
        for event in self.take(desk) {
            desk.receive(event);
        }
        desk.steps(3);
        self.list(desk);
    }

    pub(super) fn ran(&self) -> Vec<(&str, &str)> {
        let ran = self.ran.iter();
        ran.map(|(thread, text)| (thread.as_str(), text.as_str()))
            .collect()
    }
}

/// `thread` as its setup leaves it: its message, the run that never started, and the card's news.
fn stopped(desk: &mut Desk, thread: &str, phase: &str) {
    content(desk, thread, left(thread, phase));
    setup(desk, thread, phase);
}

pub(super) fn left(thread: &str, status: &str) -> Value {
    let run = json!({"id": format!("{thread}-r"), "threadId": thread, "ordinal": 1,
        "userMessageId": "m", "status": status, "startedAt": null, "requestedAt": AT,
        "completedAt": AT, "modelSelection": {"instanceId": "codex", "model": "gpt"},
        "workspacePreparation": {"type": "worktree", "baseRef": "main"}});
    let text = format!("Fix {thread}");
    let message = json!({"id": "m", "threadId": thread, "runId": run["id"], "role": "user",
        "createdBy": "user", "text": text, "attachments": [], "createdAt": AT, "updatedAt": AT});
    let said = json!({"id": "m", "type": "user_message", "messageId": "m", "threadId": thread,
        "ordinal": 1, "status": "completed", "startedAt": AT, "completedAt": AT, "updatedAt": AT,
        "inputIntent": "turn_start", "text": text});
    let failure = json!({"id": "e", "type": "error", "threadId": thread, "runId": run["id"],
        "ordinal": 2, "status": "failed", "startedAt": AT, "completedAt": AT, "updatedAt": AT,
        "failure": {"code": "workspace_preparation_failed", "message": "No such branch",
            "class": "unknown", "retryable": true}});
    let mut items = vec![said];
    if status == "failed" {
        items.push(failure);
    }
    let shown = items.into_iter().enumerate().map(|(position, item)| {
        json!({"position": position, "visibility": "local", "sourceThreadId": thread,
            "sourceItemId": item["id"], "item": item})
    });
    let shown: Vec<Value> = shown.collect();
    json!({"runs": [run], "messages": [message], "visibleTurnItems": shown})
}

pub(super) fn setup(desk: &mut Desk, thread: &str, phase: &str) {
    let news = json!({"threadId": thread, "phase": phase, "startedAt": AT, "endedAt": AT,
        "sequence": 2, "error": "No such branch", "baseRef": "main",
        "stages": [{"id": "checkout", "status": "failed", "startedAt": AT, "endedAt": AT}]});
    let key = format!("worktree-setup:{thread}");
    desk.receive(Event::Data(Route::Rpc(key), news));
    desk.sent();
}

/// The window on `a`, whose setup failed.
pub(super) fn failed() -> Desk {
    let mut desk = Desk::new();
    stopped(&mut desk, "a", "failed");
    desk
}

/// The same, while its message is on its way.
pub(super) fn leaving() -> Desk {
    let mut desk = failed();
    press(&mut desk, LABEL);
    desk
}

/// The same, once its message went on.
pub(super) fn gone_on() -> Desk {
    let mut desk = failed();
    list(&mut desk, row("local:a-r"));
    desk
}

/// Presses the button named `label`, the one on the left when both threads have it.
pub(super) fn press(desk: &mut Desk, label: &str) {
    let found = desk.harness.query_all_by_label(label);
    let places = found.map(|button| button.rect().center());
    let left = places.min_by(|a, b| a.x.total_cmp(&b.x));
    let left = left.unwrap_or_else(|| panic!("no {label:?} in {:?}", desk.texts()));
    desk.click_at(left);
}

/// How many buttons named `label` there are, and how many can be pressed.
pub(super) fn buttons(desk: &Desk, label: &str) -> (usize, usize) {
    let found = desk.harness.query_all_by_label(label);
    let free: Vec<bool> = found
        .map(|button| !button.accesskit_node().is_disabled())
        .collect();
    (free.len(), free.iter().filter(|free| **free).count())
}

fn write(desk: &mut Desk, text: &str) {
    desk.click_composer();
    desk.harness.event(egui::Event::Text(text.into()));
    desk.steps(2);
}

pub(super) fn shown(desk: &mut Desk) -> Option<String> {
    desk.app().selected.clone()
}

pub(super) fn toasts(desk: &mut Desk) -> Vec<String> {
    let titles = desk.app().toasts.titles().into_iter();
    titles.map(str::to_owned).collect()
}

#[test]
fn a_message_goes_on_once_in_a_thread_that_opens_in_place_of_its_own() {
    for phase in ["failed", "cancelled"] {
        let mut server = Server::default();
        let mut desk = Desk::new();
        // The setup made a worktree before it stopped: it stays the thread's.
        let mut there = row("a");
        there["worktreePath"] = json!("/w/a");
        there["interactionMode"] = json!("plan");
        list(&mut desk, there);
        stopped(&mut desk, "a", phase);
        write(&mut desk, "and then the docs");
        press(&mut desk, LABEL);
        press(&mut desk, LABEL);
        assert_eq!(buttons(&desk, LABEL), (1, 0), "on its way, it says so");
        assert!(desk.shows(LEAVING));
        server.serve(&mut desk);
        assert_eq!(server.ran(), [("local:a-r", "Fix a")], "{phase}");
        assert!(server.held.is_empty());
        let [launch] = server.launches.as_slice() else {
            panic!("{phase}: {:?}", server.launches);
        };
        assert_eq!(launch["workspaceStrategy"], json!({"type": "root"}));
        assert_eq!(launch["projectId"], "p");
        assert_eq!(launch["interactionMode"], "plan");
        assert_eq!(launch["initialMessage"]["attachments"], json!([]));
        assert!(!launch.to_string().contains("/w/a"));

        assert_eq!(shown(&mut desk).as_deref(), Some("local:a-r"));
        assert_eq!(desk.app().composer, "");
        desk.select("a");
        assert_eq!(desk.app().composer, "and then the docs");
        assert!(desk.shows("Worktree setup") && desk.shows(WENT_ON));
        assert_eq!(buttons(&desk, LABEL), (0, 0));
        assert_eq!(buttons(&desk, "Retry"), (0, 0));
        press(&mut desk, "Open thread");
        assert_eq!(shown(&mut desk).as_deref(), Some("local:a-r"));
        server.serve(&mut desk);
        assert_eq!(server.launches.len(), 1);
    }
}

/// The button comes by itself, where "Cancel" was a moment before.
#[test]
fn a_message_does_not_go_on_by_a_press_meant_for_what_was_there() {
    let mut server = Server::default();
    let mut desk = Desk::by_steps_of(0.05);
    stopped(&mut desk, "a", "failed");
    press(&mut desk, LABEL);
    server.serve(&mut desk);
    assert_eq!(server.launches, [] as [Value; 0]);
    assert_eq!(buttons(&desk, LABEL), (1, 0), "it is said to wait");
    desk.read();
    press(&mut desk, LABEL);
    server.serve(&mut desk);
    assert_eq!(server.launches.len(), 1);
}

/// Beside the main thread, it opens there. Each of two such threads sends its own.
#[test]
fn a_message_of_the_panels_goes_on_in_the_panel() {
    let mut server = Server::default();
    let mut desk = both();
    stopped(&mut desk, "s", "cancelled");
    press(&mut desk, LABEL);
    server.serve_then_list(&mut desk);
    assert_eq!(server.ran(), [("local:s-r", "Fix s")]);
    assert_eq!(desk.app().panel_thread().as_deref(), Some("local:s-r"));
    assert_eq!(shown(&mut desk).as_deref(), Some("a"));
    // From its card, in the panel too, unless the main view has it.
    desk.app().open_related_thread("s", None);
    desk.steps(3);
    content(&mut desk, "s", left("s", "cancelled"));
    press(&mut desk, "Open thread");
    assert_eq!(desk.app().panel_thread().as_deref(), Some("local:s-r"));

    desk.app().open_related_thread("s", None);
    desk.steps(3);
    content(&mut desk, "s", left("s", "cancelled"));
    stopped(&mut desk, "a", "failed");
    desk.read();
    assert_eq!(buttons(&desk, LABEL), (1, 1), "of the main one");
    press(&mut desk, LABEL);
    server.serve_then_list(&mut desk);
    assert_eq!(server.ran().len(), 2);
    assert_eq!(server.ran()[1], ("local:a-r", "Fix a"));
    assert_eq!(shown(&mut desk).as_deref(), Some("local:a-r"));
}

/// Answered once the owner is elsewhere, it changes nothing that they opened.
#[test]
fn a_late_answer_opens_nothing_over_another_page() {
    type Away = fn(&mut Desk);
    let aways: [(&str, Away); 3] = [
        ("b", |desk| desk.select("b")),
        ("a page", |desk| desk.app().page = Some(Page::Usage)),
        ("the settings", |desk| desk.app().open_settings()),
    ];
    for (name, away) in aways {
        let mut server = Server::default();
        let mut desk = failed();
        press(&mut desk, LABEL);
        let told = server.take(&mut desk);
        away(&mut desk);
        desk.steps(3);
        let page = |desk: &mut Desk| {
            let app = desk.app();
            (app.page, app.settings_page.is_some(), app.selected.clone())
        };
        let before = page(&mut desk);
        server.list(&mut desk);
        for event in told {
            desk.receive(event);
        }
        assert!(page(&mut desk) == before, "{name}");
        assert_eq!(toasts(&mut desk), ["Started in background"], "{name}");
        desk.click("Open");
        assert_eq!(shown(&mut desk).as_deref(), Some("local:a-r"), "{name}");
    }
    // The other thread takes the main view, the one that waits is in the panel.
    let mut server = Server::default();
    let mut desk = both();
    stopped(&mut desk, "s", "failed");
    press(&mut desk, LABEL);
    let told = server.take(&mut desk);
    server.list(&mut desk);
    desk.select("local:s-r");
    for event in told {
        desk.receive(event);
    }
    assert_eq!(shown(&mut desk).as_deref(), Some("local:s-r"));
    assert_eq!(toasts(&mut desk), [""; 0], "it is on screen");
}

#[test]
fn a_refused_message_has_its_button_back() {
    let mut server = Server::default();
    let mut desk = failed();
    server.refuses = Some("Provider instance codex is disabled");
    press(&mut desk, LABEL);
    server.serve(&mut desk);
    assert!(desk.shows("Message not sent: Provider instance codex is disabled"));
    assert_eq!(shown(&mut desk).as_deref(), Some("a"));
    assert_eq!(buttons(&desk, LABEL), (1, 1));
    assert_eq!(buttons(&desk, "Retry"), (1, 1));
    // The refusal lasts for its command, not for the message.
    press(&mut desk, LABEL);
    let told = server.take(&mut desk);
    assert_eq!(server.ran(), [("local:a-r", "Fix a")]);
    // Without an answer the server may have it: the same command again, by itself, once the server
    // is no longer at work on the first.
    let [Event::Data(Route::Rpc(key), _)] = told.as_slice() else {
        panic!("one answer");
    };
    desk.receive(Event::Failed(Route::Rpc(key.clone()), NO_RECEIPT.into()));
    assert!(!desk.shows("The operation may have been accepted"));
    server.serve(&mut desk);
    assert_eq!(server.launches.len(), 2);
    desk.drop_connection();
    server.serve(&mut desk);
    assert_eq!(server.launches[2], server.launches[1]);
    assert_eq!(server.ran().len(), 1);
    assert_eq!(shown(&mut desk).as_deref(), Some("local:a-r"));

    // From elsewhere, the refusal names the thread, which may be the panel's.
    let mut beside = both();
    stopped(&mut beside, "s", "failed");
    for (mut desk, name) in [(failed(), "Thread a"), (beside, "Helper s")] {
        let mut server = Server {
            refuses: Some("no"),
            ..Server::default()
        };
        press(&mut desk, LABEL);
        let told = server.take(&mut desk);
        desk.select("b");
        for event in told {
            desk.receive(event);
        }
        assert!(desk.shows(&format!("In “{name}”.")), "{:?}", desk.texts());
    }
}

/// The connection falls after the button: whether the message arrived or not, the same launch goes
/// again by itself, and it is there once.
#[test]
fn a_message_the_connection_took_goes_once() {
    for (arrives, listed) in [(true, true), (true, false), (false, false)] {
        let mut server = Server::default();
        let mut desk = failed();
        write(&mut desk, "more");
        press(&mut desk, LABEL);
        if arrives {
            server.take(&mut desk);
        }
        desk.receive(Event::Disconnected("gone".into()));
        assert_eq!(buttons(&desk, LABEL), (1, 0));
        assert!(desk.shows(LEAVING));
        desk.connect();
        desk.steps(3);
        if listed {
            server.list(&mut desk);
        }
        server.serve(&mut desk);
        let launches = &server.launches;
        assert_eq!(launches.len(), 1 + usize::from(arrives));
        assert!(launches.iter().all(|launch| *launch == launches[0]));
        assert_eq!(server.ran(), [("local:a-r", "Fix a")]);
        assert_eq!(shown(&mut desk).as_deref(), Some("local:a-r"));
        desk.select("a");
        assert_eq!(desk.app().composer, "more");
    }
}

/// The program that starts again knows it by the list, long after the server forgot the setup.
#[test]
fn a_message_that_went_on_is_known_after_a_restart() {
    for status in ["failed", "cancelled"] {
        let mut desk = Desk::new();
        content(&mut desk, "a", left("a", status));
        let retry = usize::from(status == "failed");
        assert_eq!(buttons(&desk, "Retry"), (retry, retry));
        assert!(!desk.shows("Worktree setup"), "as T3 has it");
        list(&mut desk, row("local:a-r"));
        assert!(desk.shows(&format!("Worktree setup {status}")));
        assert!(desk.shows(WENT_ON));
        assert_eq!(buttons(&desk, "Retry"), (0, 0));
        assert_eq!(buttons(&desk, LABEL), (0, 0));
        assert_eq!(buttons(&desk, "Details"), (0, 0), "there are none");
        // Whatever was written after it.
        let mut more = left("a", status);
        let items = more["visibleTurnItems"].as_array_mut().expect("items");
        let mut said = items[0].clone();
        said["sourceItemId"] = json!("m2");
        said["item"]["id"] = json!("m2");
        items.push(said);
        content(&mut desk, "a", more);
        assert!(desk.shows(WENT_ON));
        press(&mut desk, "Open thread");
        assert_eq!(shown(&mut desk).as_deref(), Some("local:a-r"));
    }
}

/// The thread was made by another command, and deleted or not since: nothing goes twice.
#[test]
fn a_thread_that_the_server_already_has_is_not_made_again() {
    for listed in [true, false] {
        let mut server = Server::default();
        let mut desk = failed();
        server.threads.push(row("local:a-r"));
        press(&mut desk, LABEL);
        let told = server.take(&mut desk);
        if listed {
            server.list(&mut desk);
        }
        for event in told {
            desk.receive(event);
        }
        assert!(server.ran().is_empty());
        let expected = if listed { "local:a-r" } else { "a" };
        assert_eq!(shown(&mut desk).as_deref(), Some(expected));
        let gone = "This thread is no longer available";
        assert_eq!(desk.shows(gone), !listed);
        desk.select("a");
        assert!(desk.shows(WENT_ON));
        assert_eq!(buttons(&desk, LABEL), (0, 0));
        desk.drop_connection();
        assert!(desk.shows(WENT_ON), "it is known for good");
    }
}

/// Its setup is tried again, or it goes without a worktree: never both.
#[test]
fn a_message_goes_one_way_at_a_time() {
    let mut server = Server::default();
    let mut desk = failed();
    press(&mut desk, LABEL);
    assert_eq!(buttons(&desk, "Retry"), (1, 0));
    press(&mut desk, "Retry");
    server.take(&mut desk);
    assert_eq!(server.ran(), [("local:a-r", "Fix a")]);

    let mut server = Server::default();
    let mut desk = failed();
    server.refuses = Some("The run cannot be retried");
    press(&mut desk, "Retry");
    assert_eq!(buttons(&desk, "Retry"), (1, 0));
    assert_eq!(buttons(&desk, LABEL), (1, 0));
    press(&mut desk, LABEL);
    server.serve(&mut desk);
    assert!(server.launches.is_empty());
    // Refused, both are back.
    assert!(desk.shows("The run cannot be retried"));
    assert_eq!(buttons(&desk, LABEL), (1, 1));
    press(&mut desk, "Retry");
    server.serve(&mut desk);
    assert_eq!(server.ran(), [("a", "Fix a")]);
    // Accepted, and not told yet.
    assert_eq!(buttons(&desk, LABEL), (1, 0));
    assert_eq!(buttons(&desk, "Retry"), (1, 0));
    // It failed once more.
    let mut again = left("a", "failed");
    again["runs"][0]["completedAt"] = json!("2026-10-29T11:00:00.000Z");
    content(&mut desk, "a", again);
    assert_eq!(buttons(&desk, LABEL), (1, 1));
    assert_eq!(buttons(&desk, "Retry"), (1, 1));
    // The connection took the answer away.
    press(&mut desk, "Retry");
    desk.drop_connection();
    assert_eq!(buttons(&desk, LABEL), (1, 1));
}

#[test]
fn a_message_goes_on_only_when_its_setup_is_over() {
    let mut desk = Desk::new();
    content(&mut desk, "a", left("a", "preparing"));
    setup(&mut desk, "a", "running");
    assert_eq!(buttons(&desk, LABEL), (0, 0));
    assert!(desk.shows("Cancel"));
    // The card may know before the run.
    setup(&mut desk, "a", "failed");
    assert_eq!(buttons(&desk, LABEL), (0, 0));
    content(&mut desk, "a", left("a", "failed"));
    desk.read();
    assert_eq!(buttons(&desk, LABEL), (1, 1));
    setup(&mut desk, "a", "done");
    assert_eq!(buttons(&desk, LABEL), (0, 0));
}

/// What keeps a turn from starting in the thread keeps its message too.
#[test]
fn a_message_that_may_not_leave_stays() {
    let mut server = Server::default();
    let mut desk = failed();
    desk.app().block_turn_starts = true;
    press(&mut desk, LABEL);
    server.serve(&mut desk);
    assert!(desk.shows("Turn starts are blocked in this run"));
    assert_eq!(buttons(&desk, LABEL), (1, 1));
    desk.app().block_turn_starts = false;
    let mut moved = row("a");
    moved["handoff"] = json!({"handoffId": "h1", "environmentId": "studio", "label": "Studio",
        "state": "departed", "threadId": "t2"});
    list(&mut desk, moved);
    press(&mut desk, LABEL);
    server.serve(&mut desk);
    assert!(server.launches.is_empty(), "it goes on on another machine");
    list(&mut desk, row("a"));
    press(&mut desk, LABEL);
    server.serve(&mut desk);
    assert_eq!(server.ran().len(), 1);
    // Another server has no such message.
    desk.app().forget_server();
    assert!(desk.app().resent.is_empty());
}

#[test]
fn the_buttons_answer_the_keyboard() {
    let mut server = Server::default();
    let mut desk = failed();
    let enter = |desk: &mut Desk, label: &str| {
        desk.harness.get_by_label(label).focus();
        desk.steps(2);
        desk.key(egui::Key::Enter, NONE);
    };
    enter(&mut desk, LABEL);
    desk.key(egui::Key::Enter, NONE);
    server.serve(&mut desk);
    assert_eq!(server.launches.len(), 1);
    desk.select("a");
    enter(&mut desk, "Open thread");
    assert_eq!(shown(&mut desk).as_deref(), Some("local:a-r"));
}
