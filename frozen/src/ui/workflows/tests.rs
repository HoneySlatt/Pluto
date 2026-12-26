//! The page against a server that says what the tests say, in the shapes of T3's own
//! (`apps/server/src/workflows/*.test.ts`).

use std::time::Duration;

use eframe::egui::{Event, Key, Modifiers, Vec2};
use pluto_core::workflows::GET_DEFINITIONS;
use serde_json::{Value, json};

mod files;
mod questions;
mod rules;

use super::*;
use crate::ui::settings::RowAction;
use crate::ui::settings_parts::testing::{Client, Sent};

const WIDE: Vec2 = Vec2::new(1440.0, 900.0);
const ALL: &[&str] = &[
    "orchestration:read",
    "orchestration:operate",
    "terminal:read",
    "terminal:operate",
    "filesystem:read",
    "access:read",
    "access:write",
    "relay:configure",
];
const SOURCE: &str = "workflow(\"release\", { version: 3 });\n";
/// Ctrl held, as the system says it where it is the command key.
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

/// The time `minutes` ago, as the server writes it. Counted from one moment for all, or a millisecond
/// between two runs would order them.
fn at(minutes: i64) -> String {
    static NOW: std::sync::LazyLock<chrono::DateTime<chrono::Utc>> =
        std::sync::LazyLock::new(chrono::Utc::now);
    let time = *NOW - chrono::TimeDelta::minutes(minutes);
    time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn with(mut base: Value, fields: Value) -> Value {
    if let (Some(base), Value::Object(fields)) = (base.as_object_mut(), fields) {
        base.extend(fields);
    }
    base
}

fn run(id: &str, title: &str, fields: Value) -> Value {
    let base = json!({"runId": id, "workflow": "release", "version": 1, "title": title,
        "status": "waiting", "detail": null, "result": null, "pauses": 0, "retired": false,
        "resumesAt": null, "parentRunId": null, "parentStep": null, "startedAt": at(50),
        "updatedAt": at(3), "endedAt": null});
    with(base, fields)
}

fn ended(status: &str, ago: i64) -> Value {
    json!({"status": status, "startedAt": at(ago + 4), "updatedAt": at(ago), "endedAt": at(ago)})
}

fn step(name: &str, kind: &str, from: i64, to: Option<i64>, fields: Value) -> Value {
    let base = json!({"name": name, "kind": kind,
        "status": if to.is_some() { "completed" } else { "running" }, "attempts": 1,
        "detail": null, "threadId": null, "environmentId": null, "result": null, "said": null,
        "startedAt": at(from), "endedAt": to.map(at)});
    with(base, fields)
}

fn question(run: &str, title: &str, ago: i64) -> Value {
    json!({"runId": run, "name": "approve", "askedAt": at(ago), "thread": null, "kind": "merge",
        "request": {"title": title, "choices": ["Merge", "Reject"], "choiceDetails": [
            {"value": "Reject", "description": "Send it back to the agent",
                "requireReason": true}]}})
}

fn pull() -> Value {
    json!({"kind": "pullRequest", "key": "pluto/app#41", "title": "Rewrite the parser",
        "url": "https://github.com/pluto/app/pull/41",
        "address": {"projectId": "p", "repository": "pluto/app", "number": 41}})
}

/// Two questions, the older first, a run at work, one paused and two that ended.
fn listing() -> Value {
    json!({
        "workflows": [{"name": "release", "version": 3, "triggers": [],
            "asks": [{"kind": "merge", "label": "Merges"}]}],
        "runs": [
            run("ship", "Ship the parser", json!({"detail": "ask approve",
                "subject": pull(), "progress": {"done": 3, "step": null}})),
            run("docs", "Write the guide", json!({"detail": "ask approve"})),
            run("nightly", "Nightly checks", json!({"workflow": "checks", "detail": "agent fix",
                "progress": {"done": 5, "step": {"name": "fix-flakes", "startedAt": at(2)}}})),
            run("triage", "Triage of issue 12", json!({"workflow": "triage", "status": "paused",
                "detail": "The agent went away"})),
            run("done", "Release 0.4", ended("completed", 300)),
            run("skip", "Nothing to release", ended("skipped", 200)),
        ],
        "questions": [question("ship", "Merge the parser?", 9), question("docs", "Publish it?", 2)],
        "definition": {"revision": 1, "problem": null},
    })
}

fn detail(id: &str, title: &str) -> Value {
    json!({
        "run": run(id, title, json!({"detail": "ask approve"})),
        "steps": [
            step("checkout", "step", 50, Some(49), json!({"result": "main at 4f1c2ab"})),
            step("review", "agent", 48, Some(12), json!({"threadId": "step-1",
                "said": "The parser reads every file of the corpus. **Two** edge cases remain.",
                "result": {"verdict": "good", "filesRead": 214}})),
            step("approve", "ask", 9, None, json!({})),
        ],
        "references": [with(pull(), json!({"state": "open", "steps": ["review"]}))],
        "questions": [], "children": [],
    })
}

/// The run `id` once its question came to `result`.
fn decided(id: &str, title: &str, result: &Value) -> Value {
    let mut whole = detail(id, title);
    whole["steps"][2] = step("approve", "ask", 9, Some(0), json!({"result": result}));
    whole
}

/// The page as it opens in an automated run, before the server says anything.
fn guarded(size: Vec2, permissions: &[&str]) -> Client {
    let mut client = Client::new("workflows:", size, Some(permissions));
    client.app().state.config["settings"] = json!({ENABLED: true, "workflowSkippedRunsKept": 500});
    // The server's own bindings, of the keys that the page uses too.
    client.app().state.config["keybindings"] = json!([
        {"command": "composer.stash", "shortcut": {"key": "s", "modKey": true}},
        {"command": "thread.steerQueuedMessage", "shortcut": {"key": "enter", "ctrlKey": true}},
        {"command": "thread.stop", "shortcut": {"key": "escape"}},
    ]);
    client.app().open_workflows();
    client.steps(3);
    client
}

/// The same for a user, who may start agents.
fn opened(size: Vec2, permissions: &[&str]) -> Client {
    let mut client = guarded(size, permissions);
    client.app().allow_turn_starts();
    client
}

/// With what the server lists, in the list of what waits. The first question was read.
fn needs_you(size: Vec2) -> Client {
    let mut client = opened(size, ALL);
    client.answer(LIVE, Ok(listing()));
    client.app().workflows.needs_you = true;
    client.read();
    client.sent();
    client
}

fn requests(client: &mut Client) -> Vec<(&'static str, String, Value)> {
    let sent = client.sent().into_iter().filter_map(|sent| match sent {
        Sent::Request(method, key, payload) => Some((method, key, payload)),
        _ => None,
    });
    sent.collect()
}

/// The only request of `method` since the last look, among those that read runs.
fn asked(client: &mut Client, method: &str) -> (String, Value) {
    let mut all = requests(client);
    all.retain(|(one, ..)| *one != GET || method == GET);
    let [(sent, key, payload)] = &all[..] else {
        panic!("one {method}, not {all:?}");
    };
    assert_eq!(*sent, method);
    (key.clone(), payload.clone())
}

/// The client reads the run `id` again, which is `whole` now.
fn read_again(client: &mut Client, id: &str, whole: Value) {
    let reads = requests(client).into_iter();
    let reads = reads.filter(|(method, _, payload)| *method == GET && payload["runId"] == id);
    let reads: Vec<String> = reads.map(|(_, key, _)| key).collect();
    assert!(!reads.is_empty(), "{id} is not read again");
    for read in reads {
        client.answer(&read, Ok(whole.clone()));
    }
}

fn changes(client: &mut Client) -> Vec<(&'static str, String, Value)> {
    let mut all = requests(client);
    all.retain(|(method, ..)| *method != GET);
    all
}

fn change(fields: Value) -> Value {
    let base = json!({"_tag": "changed", "runs": [], "removed": [], "questions": [], "closed": []});
    with(base, fields)
}

fn picked(client: &mut Client) -> Option<String> {
    let picked = client.app().workflows.picked.as_ref();
    picked.map(|row| row.title().to_owned())
}

/// `key` goes down, comes again while it is held as often as `repeats` says, and goes up.
fn key(client: &mut Client, key: Key, modifiers: Modifiers, repeats: usize) {
    let presses = std::iter::repeat_n(true, repeats + 1);
    for pressed in presses.chain([false]) {
        client.harness.event(Event::Key {
            key,
            physical_key: None,
            pressed,
            // egui tells a repeat by itself.
            repeat: false,
            modifiers,
        });
        client.steps(2);
    }
}

/// `text` is typed and Ctrl with `key` pressed within one frame, as in one that took long.
fn type_and_press(client: &mut Client, text: &str, key: Key) {
    client.harness.input_mut().events.extend([
        Event::Text(text.to_owned()),
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: CTRL,
        },
    ]);
    client.steps(2);
}

/// Leads the keyboard to the control `name`, by Tab alone.
fn to(client: &mut Client, name: &str) {
    for _ in 0..80 {
        client.press(Key::Tab);
        if client.focused().as_deref() == Some(name) {
            client.ring();
            return;
        }
    }
    panic!("no key reaches {name}");
}

#[test]
fn the_runs_are_followed_while_the_page_shows_and_no_longer() {
    let mut client = opened(WIDE, ALL);
    let follows = || {
        let changes = json!({"changes": true});
        Sent::Stream("workflows.subscribe", LIVE.into(), changes)
    };
    assert_eq!(client.sent(), [follows()]);
    assert!(client.has_named("Loading workflow runs"));
    client.answer(LIVE, Ok(listing()));
    assert!(client.shows("Ship the parser") && client.shows("Merge the parser?"));

    client.app().page = None;
    client.steps(2);
    assert_eq!(client.sent().last(), Some(&Sent::Stop(LIVE.into())));
    client.answer(LIVE, Ok(listing()));
    assert!(!client.app().workflows.live.loaded, "a frame came late");

    client.app().open_workflows();
    client.steps(2);
    assert_eq!(client.sent(), [follows()]);
    // Settings stand over the page.
    client.app().open_settings_page(0);
    client.steps(2);
    assert_eq!(client.sent(), [Sent::Stop(LIVE.into())]);
}

#[test]
fn nothing_draws_while_nothing_works() {
    let mut client = opened(WIDE, ALL);
    let mut quiet = listing();
    quiet["runs"] = json!([run("done", "Release 0.4", ended("completed", 300))]);
    quiet["questions"] = json!([]);
    client.answer(LIVE, Ok(quiet));
    let (read, payload) = asked(&mut client, GET);
    assert_eq!(payload, json!({"runId": "done"}));
    let mut whole = detail("done", "Release 0.4");
    whole["run"] = run("done", "Release 0.4", ended("completed", 300));
    client.answer(&read, Ok(whole));
    assert!(client.rest() > Duration::from_secs(5));
    // The run ended: the list may move without it being read again.
    client.answer(LIVE, Ok(change(json!({}))));
    assert_eq!(client.sent(), []);
}

#[test]
fn a_server_without_workflows_or_with_them_off_says_so_and_is_asked_nothing() {
    let mut client = Client::new("workflows:", WIDE, Some(ALL));
    client.app().open_workflows();
    client.steps(3);
    assert!(client.shows("This server has no workflows"));
    assert!(!client.shows("Definitions"));
    client.app().state.config["settings"] = json!({ENABLED: false});
    client.steps(2);
    assert!(client.shows("Workflows are off"));
    assert!(client.mentions("spends your quota"));
    assert_eq!(client.sent(), []);
    client.click("Open settings");
    assert_eq!(client.app().settings_page, Some(0));
}

#[test]
fn a_list_that_cannot_load_says_why_and_is_asked_again_on_a_click() {
    let mut client = opened(WIDE, ALL);
    client.sent();
    client.answer(LIVE, Err("The store is locked"));
    assert!(client.shows("Could not load workflow runs") && client.shows("The store is locked"));
    client.steps(5);
    assert!(
        !client
            .sent()
            .iter()
            .any(|sent| matches!(sent, Sent::Stream(..))),
        "it asks again by itself"
    );
    client.click("Try again");
    let streams = client.sent();
    assert!(
        matches!(&streams[..], [.., Sent::Stream(..)]),
        "{streams:?}"
    );
    client.answer(LIVE, Err(UNKNOWN_REQUEST));
    assert!(client.shows("This version of the server cannot list them."));
}

#[test]
fn what_shows_when_there_is_nothing_and_when_a_file_is_broken() {
    let mut client = opened(WIDE, ALL);
    let nothing = json!({"workflows": [], "runs": [], "questions": [],
        "definition": {"revision": 1, "problem": "release.ts does not load"}});
    client.answer(LIVE, Ok(nothing));
    assert!(client.shows("No workflow runs yet") && client.shows("Read the guide"));
    assert!(client.mentions("A workflow file has a problem."));
    client.click("Open the file");
    assert_eq!(client.app().workflows.files.place, definitions::Place::List);
}

#[test]
fn an_answer_takes_two_gestures_and_moves_on_to_the_next_question() {
    let mut client = needs_you(WIDE);
    assert_eq!(picked(&mut client).as_deref(), Some("Ship the parser"));
    client.click("Merge");
    assert_eq!(changes(&mut client), [], "a click sent it");
    assert!(client.shows("Answer Merge? Press"));
    client.press(Key::Enter);
    let (answer, payload) = asked(&mut client, "workflows.answer");
    assert_eq!(
        payload,
        json!({"runId": "ship", "name": "approve", "choice": "Merge"})
    );
    assert!(client.mentions("Sending Merge"));
    // Nothing goes twice.
    client.press(Key::Num1);
    client.press(Key::Enter);
    assert_eq!(changes(&mut client), []);
    client.answer(&answer, Ok(Value::Null));
    assert_eq!(picked(&mut client).as_deref(), Some("Write the guide"));
    // The server says as much of an answer that changed nothing: the run tells.
    assert!(client.shows("1 waiting"));
    let taken = |choice: &str| json!({"choice": choice});
    let whole = decided("ship", "Ship the parser", &taken("Merge"));
    read_again(&mut client, "ship", whole);
    assert!(client.shows("1 waiting \u{b7} 1 answered"));
    // The list says so too, later: the answered one keeps its place.
    let closed = json!({"closed": [{"runId": "ship", "name": "approve"}]});
    client.answer(LIVE, Ok(change(closed)));
    assert!(client.shows("Ship the parser") && client.shows("1 waiting \u{b7} 1 answered"));

    client.read();
    client.press(Key::Num2);
    assert_eq!(client.focused().as_deref(), Some("Reason for Publish it?"));
    client.press(Key::Escape);
    client.press(Key::Enter);
    assert_eq!(
        changes(&mut client),
        [],
        "a refusal went without its reason"
    );
    assert!(client.shows("Reject needs a reason. Write it, then press"));
    client.type_text("Not yet, the index is missing.");
    key(&mut client, Key::Enter, CTRL, 0);
    let (answer, payload) = asked(&mut client, "workflows.answer");
    assert_eq!(
        payload,
        json!({"runId": "docs", "name": "approve", "choice": "Reject",
            "reason": "Not yet, the index is missing."})
    );
    client.answer(&answer, Ok(Value::Null));
    let whole = decided("docs", "Write the guide", &taken("Reject"));
    read_again(&mut client, "docs", whole);
    assert!(client.shows("Queue clear.") && client.shows("2 answered in this session."));
}

#[test]
fn a_run_of_tests_never_sends_what_starts_agents() {
    let mut client = guarded(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    client.click("Needs you");
    client.read();
    client.sent();
    client.press(Key::Num1);
    client.press(Key::Enter);
    assert_eq!(changes(&mut client), []);
    assert_eq!(client.toasts(), ["Turn starts are blocked in this run"]);
    let app = client.app();
    let run = String::from("triage");
    assert!(!app.call_workflows(Call::Resume { run: run.clone() }));
    // The run that invoked it goes on, and those that wait for its place begin.
    assert!(!app.call_workflows(Call::Cancel { run }));
    let (name, source) = (String::from("a.ts"), String::new());
    let file = name.clone();
    assert!(!app.call_workflows(Call::SaveFile { name, source }));
    app.state.config["settings"][ENABLED] = json!(false);
    app.apply_general("workflows", RowAction::Toggle(true));
    assert_eq!(app.state.config["settings"][ENABLED], false);
    // What starts none goes.
    assert!(app.call_workflows(Call::DeleteFile { name: file }));
}

#[test]
fn a_refused_answer_says_why_and_can_be_given_again() {
    let mut client = needs_you(WIDE);
    client.press(Key::R);
    client.type_text("Looks right");
    client.press(Key::Escape);
    client.press(Key::Num1);
    client.press(Key::Enter);
    let (answer, _) = asked(&mut client, "workflows.answer");
    client.answer(&answer, Err("Merge is closed for the freeze"));
    assert!(
        client.shows("Not answered: Merge is closed for the freeze. Nothing changed; try again.")
    );
    assert_eq!(picked(&mut client).as_deref(), Some("Ship the parser"));
    assert!(client.shows("2 waiting"));
    client.press(Key::Num1);
    client.press(Key::Enter);
    let (_, payload) = asked(&mut client, "workflows.answer");
    assert_eq!(payload["reason"], "Looks right");
    // The connection drops before the server answers: it may have done it.
    client.lose_connection();
    let mut decisions = client.app().workflows.decisions.values();
    let standing = decisions.next().map(|decision| decision.standing.clone());
    let refused = Standing::Refused {
        why: format!("{LOST}."),
        unsure: Some("Merge".into()),
    };
    assert_eq!(standing, Some(refused));
}

#[test]
fn a_reason_is_kept_through_changes_a_drop_and_another_server() {
    let mut client = needs_you(WIDE);
    let draft = "Wait for the changelog";
    assert_eq!(picked(&mut client).as_deref(), Some("Ship the parser"));
    client.press(Key::R);
    client.type_text(draft);
    // The very question changes, another arrives, and the field keeps the keyboard.
    let mut again = question("ship", "Merge the parser now?", 9);
    again["request"]["data"] = json!({"body": "The checks passed."});
    let new = json!({"questions": [again, question("nightly", "Keep going?", 0)]});
    client.answer(LIVE, Ok(change(new)));
    assert!(client.shows(draft) && client.shows("Merge the parser now?"));
    client.type_text("!");
    client.press(Key::J);
    assert!(client.shows(&format!("{draft}!j")) || client.shows(&format!("{draft}!")));

    client.lose_connection();
    assert!(client.shows("Workshop is not connected"));
    client.reconnect();
    client.answer(LIVE, Ok(listing()));
    assert!(client.mentions(draft));

    let server = client.app().connect.server.clone();
    for (server, kept) in [("http://other:1", false), (&server, true)] {
        client.app().forget_server();
        client.app().connect.server = server.to_owned();
        client.app().state.config = json!({"settings": {ENABLED: true},
            "environment": {"environmentId": "e", "label": "Workshop"}});
        client.app().workflows.needs_you = true;
        client.app().open_workflows();
        client.steps(3);
        client.answer(LIVE, Ok(listing()));
        assert_eq!(client.mentions(draft), kept, "{server}");
    }
}

#[test]
fn a_question_closed_elsewhere_stays_in_view_and_takes_no_answer() {
    let mut client = needs_you(WIDE);
    client.press(Key::Num1);
    let closed = json!({"closed": [{"runId": "ship", "name": "approve"}],
        "runs": [run("ship", "Ship the parser", json!({"status": "running"}))]});
    client.answer(LIVE, Ok(change(closed)));
    assert!(client.shows("Closed elsewhere"));
    assert!(client.mentions("closed somewhere else") && !client.shows("Reject"));
    assert_eq!(picked(&mut client).as_deref(), Some("Ship the parser"));
    client.press(Key::Num1);
    client.press(Key::Enter);
    assert_eq!(changes(&mut client), []);
    client.press(Key::J);
    assert_eq!(picked(&mut client).as_deref(), Some("Write the guide"));
    assert!(!client.shows("Closed elsewhere"));

    // One asked again under the same name is another question: it takes neither the place of the
    // one that the user reads, nor the choice that is armed for it.
    client.press(Key::Num1);
    let again = json!({"questions": [question("docs", "Publish it as it is?", 0)]});
    client.answer(LIVE, Ok(change(again)));
    assert!(client.shows("Publish it?") && client.shows("Closed elsewhere"));
    client.press(Key::Enter);
    client.press(Key::J);
    assert!(client.shows("Publish it as it is?") && !client.shows("Closed elsewhere"));
    client.read();
    client.press(Key::Enter);
    assert_eq!(changes(&mut client), []);
}

#[test]
fn a_late_answer_moves_nothing_that_the_user_picked_since() {
    let mut client = needs_you(WIDE);
    // Not the one that follows the answered question, where the page would go by itself.
    let third = json!({"questions": [question("nightly", "Keep going?", 0)]});
    client.answer(LIVE, Ok(change(third)));
    client.press(Key::Num1);
    client.press(Key::Enter);
    let (answer, _) = asked(&mut client, "workflows.answer");
    client.press(Key::J);
    client.press(Key::J);
    client.read();
    client.press(Key::Num2);
    client.press(Key::Escape);
    let armed = client.app().workflows.armed.clone();
    assert!(armed.is_some());
    client.answer(&answer, Ok(Value::Null));
    assert_eq!(picked(&mut client).as_deref(), Some("Nightly checks"));
    assert_eq!(client.app().workflows.armed, armed);

    // A run that was left does not take the place of the one that shows.
    client.sent();
    client.app().workflows.run = None;
    client.steps(2);
    let (late, _) = asked(&mut client, GET);
    client.press(Key::K);
    client.answer(&late, Ok(detail("nightly", "Nightly checks")));
    let reading = client.app().workflows.run.as_ref().expect("a run is read");
    assert_eq!(reading.id, "docs");
    assert!(reading.detail.is_none() && reading.failure.is_none());

    // One from a server that the client left does nothing, though its number is known.
    let sent = client.app().workflows.sent;
    client.app().forget_server();
    client.app().state.config = json!({"settings": {ENABLED: true},
        "environment": {"environmentId": "e", "label": "Workshop"}});
    client.app().open_workflows();
    client.answer(&format!("workflows:call:{sent}"), Ok(Value::Null));
    client.answer(
        &format!("workflows:run:{sent}"),
        Ok(detail("ship", "Ship the parser")),
    );
    client.answer(&format!("workflows:files:{sent}"), Ok(files(SOURCE)));
    let state = &client.app().workflows;
    assert!(state.decisions.is_empty() && state.run.is_none());
    assert_eq!(state.sent, sent, "a number would name two requests");
    client.answer(LIVE, Ok(listing()));
    client.click("Definitions");
    assert!(!client.shows("release.ts"), "the last server's file");
}

#[test]
fn a_run_is_told_whole_and_read_again_when_it_changes() {
    let mut client = needs_you(WIDE);
    client.app().workflows.run = None;
    client.steps(2);
    let (read, payload) = asked(&mut client, GET);
    assert_eq!(payload, json!({"runId": "ship"}));
    client.answer(&read, Ok(detail("ship", "Ship the parser")));
    assert!(client.shows("What the run did") && client.shows("main at 4f1c2ab"));
    client.press(Key::O);
    assert!(client.shows("Back to decision") && client.mentions("Two edge cases"));
    // The answers stay under the run.
    assert!(client.shows("Merge") && client.mentions("Send it back to the agent"));
    assert!(client.shows("214") && client.shows("#41"));
    assert_eq!(client.sent(), []);

    client.answer(
        LIVE,
        Ok(change(
            json!({"runs": [run("docs", "Write the guide", json!({}))]}),
        )),
    );
    let (read, _) = asked(&mut client, GET);
    client.answer(&read, Err("The run is gone"));
    assert!(client.shows("The run is gone") && client.mentions("Two edge cases"));
    client.press(Key::Escape);
    assert!(client.shows("What the run did"));
}

#[test]
fn resuming_and_cancelling_ask_first() {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    client.click("Triage of issue 12");
    client.sent();
    for (button, title, does, method) in [
        (
            "Resume",
            "Resume Triage of issue 12?",
            "Resume",
            "workflows.resume",
        ),
        (
            "Cancel run",
            "Cancel Triage of issue 12?",
            "Cancel the run",
            "workflows.cancel",
        ),
    ] {
        client.click_named(button);
        assert!(client.shows(title), "{:?}", client.texts());
        client.press(Key::Escape);
        assert!(!client.shows(title));
        client.click_named(button);
        // The dialog begins at the button that does nothing.
        assert_eq!(client.focused().as_deref(), Some("Cancel"));
        assert_eq!(changes(&mut client), []);
        client.click(does);
        let (call, payload) = asked(&mut client, method);
        assert_eq!(payload, json!({"runId": "triage"}));
        client.answer(&call, Err("It ended meanwhile"));
        assert_eq!(client.toasts().len(), 1);
        client.app().toasts = Default::default();
    }
    // The run goes on while the dialog is open: there is nothing left to resume.
    client.click_named("Resume");
    let resumed = run("triage", "Triage of issue 12", json!({"status": "running"}));
    client.answer(LIVE, Ok(change(json!({"runs": [resumed]}))));
    assert!(!client.shows("Resume Triage of issue 12?"));
}

#[test]
fn a_key_that_opens_a_dialog_does_not_answer_it() {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    client.click("Triage of issue 12");
    client.sent();
    to(&mut client, "Resume");
    client.press(Key::Enter);
    assert!(client.shows("Resume Triage of issue 12?"));
    assert_eq!(changes(&mut client), []);
    client.press(Key::Enter);
    assert!(!client.shows("Resume Triage of issue 12?"), "Enter cancels");
    assert_eq!(changes(&mut client), []);
}

#[test]
fn a_run_that_is_not_there_says_so_and_leads_back() {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    client.app().workflows.open_run("gone");
    client.steps(2);
    assert!(client.mentions("Loading the run"));
    let reads = requests(&mut client);
    let (_, read, _) = reads.last().expect("the run is asked for");
    client.answer(read, Err("No run gone"));
    assert!(client.shows("This run is not here") && client.shows("No run gone"));
    client.click("Back to the runs");
    assert!(!client.shows("This run is not here"));
}

#[test]
fn the_keys_of_the_list_are_t3s() {
    let mut client = needs_you(WIDE);
    client.press(Key::J);
    assert_eq!(picked(&mut client).as_deref(), Some("Write the guide"));
    // It stays at either end.
    key(&mut client, Key::K, Modifiers::NONE, 3);
    assert_eq!(picked(&mut client).as_deref(), Some("Ship the parser"));
    client.read();
    // The button of a choice pressed with Enter arms it; the key held on does not confirm it.
    to(&mut client, "Merge");
    key(&mut client, Key::Enter, Modifiers::NONE, 3);
    assert!(client.app().workflows.armed.is_some());
    assert_eq!(changes(&mut client), []);
    client.press(Key::Escape);
    assert_eq!(client.app().workflows.armed, None);
    // With another key held down, a letter is somebody else's.
    key(&mut client, Key::Num1, CTRL, 0);
    assert_eq!(client.app().workflows.armed, None);

    client.press(Key::Slash);
    assert_eq!(client.focused().as_deref(), Some("Filter questions"));
    client.type_text("guide");
    client.read();
    client.press(Key::Num1);
    assert_eq!(client.app().workflows.armed, None, "a field keeps its keys");
    assert!(!client.shows("Ship the parser"));
    client.press(Key::ArrowDown);
    assert_eq!(client.focused(), None);
    client.read();
    client.press(Key::Num1);
    let armed = client.app().workflows.armed.clone();
    assert_eq!(armed.map(|(key, _)| key.run).as_deref(), Some("docs"));

    client.app().workflows.filter.text = "nothing like it".into();
    client.steps(2);
    assert!(client.shows("No question matches the filter."));
    client.click("Show all");
    assert!(client.shows("Ship the parser"));
}

#[test]
fn what_waits_is_narrowed_by_kind_and_ordered() {
    let mut client = opened(WIDE, ALL);
    let mut list = listing();
    list["questions"][1]["kind"] = json!("copy");
    client.answer(LIVE, Ok(list));
    client.click("Needs you");
    client.click_named("Order: Oldest first");
    client.click("Newest first");
    let top = |client: &Client, title: &str| {
        let texts = client.texts();
        let found = texts.iter().find(|(text, _)| text == title);
        found.map(|(_, rect)| rect.top())
    };
    assert!(top(&client, "Write the guide") < top(&client, "Ship the parser"));
    client.click_named("Kind of question: All kinds");
    // One that no workflow declares has no name of its own.
    client.click("Other");
    assert!(top(&client, "Ship the parser").is_none());
    assert!(client.shows("1 waiting"));
}

#[test]
fn every_run_shows_with_the_skipped_ones_on_demand() {
    let mut client = opened(WIDE, ALL);
    let mut list = listing();
    list["unlisted"] = json!({"runs": 3, "questions": 1});
    client.answer(LIVE, Ok(list));
    assert!(client.shows("5 runs \u{b7} 2 waiting on you"));
    assert!(client.mentions("3 runs more on the server"));
    assert!(client.shows("fix flakes") && client.shows("Paused"));
    assert!(!client.shows("Nothing to release"));
    client.click("Show 1 skipped");
    assert!(client.shows("Nothing to release"));
    client.click_named("Workflow: All workflows");
    client.click("triage");
    assert!(client.shows("1 run \u{b7} 2 waiting on you"));
}

#[test]
fn an_agent_of_a_workflow_that_waits_leads_to_its_thread() {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2, "projects": [],
        "threads": [{"id": "step-1", "projectId": "p", "title": "Fix the flakes",
            "createdAt": at(5), "updatedAt": at(1),
            "modelSelection": {"instanceId": "codex", "model": "gpt-6"},
            "lineage": {"rootThreadId": "step-1", "workflowStep": true},
            "pendingRuntimeRequest": {"id": "q", "kind": "command", "createdAt": at(1)}}]}});
    let state = &mut client.app().state;
    state.shell(&shell).unwrap();
    assert!(state.threads[0].is_waiting_step());
    client.steps(2);
    client.click_named("Fix the flakes, Approval needed");
    assert_eq!(client.app().selected.as_deref(), Some("step-1"));
    assert_eq!(client.app().page, None);
}

#[test]
fn who_may_only_read_is_offered_no_answer_and_no_file_to_change() {
    let mut client = opened(WIDE, &["orchestration:read"]);
    client.answer(LIVE, Ok(listing()));
    client.click("Needs you");
    assert!(client.shows("You can read this question but not answer it here."));
    client.press(Key::Num1);
    client.press(Key::Enter);
    client.click("Merge");
    assert_eq!(client.app().workflows.armed, None);
    assert_eq!(changes(&mut client), []);

    client.click("Definitions");
    let (read, _) = asked(&mut client, GET_DEFINITIONS);
    client.answer(&read, Ok(files(SOURCE)));
    assert!(!client.shows("New file"));
    client.click("release.ts");
    assert!(client.shows("Read-only") && !client.shows("Save") && !client.shows("Delete"));
    client.type_text("mine");
    assert!(!client.mentions("mine"));
}

fn files(source: &str) -> Value {
    json!({"directory": "/srv/t3/workflows", "single": false, "revision": 1, "problem": null,
        "problems": [], "files": [
            {"name": "release.ts", "source": source, "workflows": ["release@3"], "problems": []},
            {"name": "triage.ts", "source": "workflow(", "workflows": ["triage@1"],
                "problems": [{"message": "Unexpected end of file", "file": "triage.ts",
                    "line": 1}]}]})
}

/// The files, as the page lists them.
fn definitions(size: Vec2) -> Client {
    let mut client = opened(size, ALL);
    client.answer(LIVE, Ok(listing()));
    client.sent();
    client.click_named("Definitions");
    let (read, payload) = asked(&mut client, GET_DEFINITIONS);
    assert_eq!(payload, json!({}));
    client.answer(&read, Ok(files(SOURCE)));
    client
}

/// The program stops as it is, and starts again with what it had written to the disk.
fn restart(mut client: Client) -> Client {
    client.app().client_settings_path = Some("/nonexistent/settings.json".into());
    let (_, text) = client.app().drafts_text().expect("a path");
    let written: Value = serde_json::from_str(&text).expect("it can be read");
    let mut next = opened(WIDE, ALL);
    next.app().workflows = Workflows::read(&written);
    next
}

/// The names of the files with a text of the user's.
fn written(client: &mut Client) -> Vec<String> {
    let drafts = client.app().workflows.drafts();
    let names = drafts.into_iter().flat_map(|drafts| drafts.edits.keys());
    names.cloned().collect()
}

/// The files changed on disk, and the server says so.
fn on_disk(client: &mut Client, revision: u64, source: &str) {
    let mut list = listing();
    list["definition"]["revision"] = json!(revision);
    client.answer(LIVE, Ok(list));
    reread(client, source);
}

/// The client reads the files again, by itself.
fn reread(client: &mut Client, source: &str) {
    let (read, _) = asked(client, GET_DEFINITIONS);
    client.answer(&read, Ok(files(source)));
}

fn text_of(client: &mut Client) -> String {
    let drafts = client.app().workflows.drafts();
    drafts.expect("a file is open").edits["release.ts"]
        .text
        .clone()
}

fn save(client: &mut Client) -> (String, Value) {
    // Held down, it saves once.
    key(client, Key::S, CTRL, 2);
    asked(client, "workflows.saveDefinition")
}

#[test]
fn a_file_is_written_only_when_asked_and_with_all_of_its_text() {
    let mut client = definitions(WIDE);
    client.app().composer = "For later".into();
    assert!(client.shows("Does not load") && client.mentions("/srv/t3/workflows"));
    client.click("release.ts");
    // It is a program: the page says what saving it does.
    assert!(client.mentions("The server runs it as soon as it is saved"));
    client.type_text("// mine\n");
    client.pass(5.0);
    assert_eq!(client.sent(), [], "it saved by itself");
    assert!(client.shows("Unsaved changes"));
    let (saved, payload) = save(&mut client);
    let written = format!("// mine\n{SOURCE}");
    assert_eq!(payload, json!({"name": "release.ts", "source": written}));
    assert!(client.mentions("Checking"));
    key(&mut client, Key::S, CTRL, 0);
    assert_eq!(client.sent(), [], "it went twice");
    // The same key stashes what the composer holds, which this page hides.
    assert_eq!(client.app().composer, "For later");
    assert!(client.app().is_out_of_sight("thread.steerQueuedMessage"));
    client.app().page = None;
    assert!(!client.app().is_out_of_sight("composer.stash"));
    client.app().page = Some(Page::Workflows);

    client.answer(&saved, Err("The folder is read-only"));
    assert!(client.shows("Could not save") && client.shows("The folder is read-only"));
    assert!(client.shows("Unsaved changes"));
    reread(&mut client, SOURCE);
    client.click("Save");
    let (saved, _) = asked(&mut client, "workflows.saveDefinition");
    let refused = json!({"changed": false, "problems": [{"message": "No such step", "line": 2}]});
    client.answer(&saved, Ok(refused));
    // It ran to be checked, so that something else may have changed.
    assert!(client.shows("Not saved. The file on the server is as it was."));
    assert!(client.shows("Line 2: No such step"));
    // The files are read again after each, and hold the old text: it does not come back.
    reread(&mut client, SOURCE);
    assert_eq!(text_of(&mut client), written);

    client.click(&written);
    let (saved, _) = save(&mut client);
    client.answer(&saved, Ok(json!({"changed": true, "problems": []})));
    // Before the files are read again, which hold the text that was saved.
    client.type_text("// more\n");
    let more = text_of(&mut client);
    assert_ne!(more, written);
    assert!(client.shows("Unsaved changes"));
    reread(&mut client, &written);
    assert_eq!(text_of(&mut client), more);
    let (saved, _) = save(&mut client);
    client.answer(&saved, Ok(json!({"changed": true, "problems": []})));
    assert!(client.shows("Saved and running"));
}

#[test]
fn what_is_typed_in_the_frame_of_the_key_goes_with_it() {
    let mut client = definitions(WIDE);
    client.click("release.ts");
    type_and_press(&mut client, "// mine\n", Key::S);
    let (_, payload) = asked(&mut client, "workflows.saveDefinition");
    assert_eq!(payload["source"], format!("// mine\n{SOURCE}"));

    let mut client = needs_you(WIDE);
    client.press(Key::Num2);
    client.type_text("Not");
    type_and_press(&mut client, " yet", Key::Enter);
    let (_, payload) = asked(&mut client, "workflows.answer");
    assert_eq!(payload["reason"], "Not yet");
}

#[test]
fn a_change_on_disk_is_told_and_replaces_nothing_written_here() {
    let mut client = definitions(WIDE);
    client.click("release.ts");
    on_disk(&mut client, 2, "// theirs\n");
    assert_eq!(
        text_of(&mut client),
        "// theirs\n",
        "nothing written: it follows"
    );
    client.type_text("// mine\n");
    on_disk(&mut client, 3, "// theirs again\n");
    assert!(client.mentions("The file changed on disk while you were editing."));
    assert_eq!(text_of(&mut client), "// mine\n// theirs\n");
    client.click("Load the file and drop my changes");
    assert_eq!(text_of(&mut client), "// theirs again\n");
    assert!(!client.mentions("The file changed on disk"));

    // Saved over on purpose; but a change that lands while that save is on its way is not.
    client.click("// theirs again\n");
    client.type_text("// mine\n");
    on_disk(&mut client, 4, "// a third\n");
    let (saved, _) = save(&mut client);
    on_disk(&mut client, 5, "// a fourth\n");
    client.answer(&saved, Ok(json!({"changed": true, "problems": []})));
    assert!(client.mentions("The file changed on disk while you were editing."));
}

#[test]
fn what_was_written_outlives_the_page_and_the_connection() {
    let mut client = definitions(WIDE);
    client.click("release.ts");
    client.type_text("// mine\n");
    client.lose_connection();
    assert!(client.mentions("What you write here stays. Save it once the connection is back."));
    client.type_text("// offline\n");
    let written = format!("// mine\n// offline\n{SOURCE}");
    assert_eq!(text_of(&mut client), written);
    client.app().page = None;
    client.steps(2);
    client.reconnect();
    client.app().open_workflows();
    client.steps(2);
    client.answer(LIVE, Ok(listing()));
    client.sent();
    client.click("Definitions");
    let (read, _) = asked(&mut client, GET_DEFINITIONS);
    client.answer(&read, Ok(files(SOURCE)));
    assert!(client.shows("Unsaved changes"));
    client.click("release.ts");
    assert_eq!(text_of(&mut client), written);

    client.click("Drop my changes");
    assert!(client.shows("Drop your changes to release.ts?"));
    client.click("Drop them");
    assert_eq!(text_of(&mut client), SOURCE);
}

#[test]
fn a_save_that_lands_once_its_file_is_left_says_only_what_failed() {
    let mut client = definitions(WIDE);
    client.click("release.ts");
    client.type_text("// mine\n");
    let (saved, _) = save(&mut client);
    client.click("Definitions");
    client.click("triage.ts");
    client.answer(&saved, Err("The folder is read-only"));
    assert_eq!(client.toasts(), ["release.ts was not saved"]);
    let place = definitions::Place::File("triage.ts".into());
    assert_eq!(client.app().workflows.files.place, place);
    assert!(!client.shows("Could not save"));
    assert_eq!(text_of(&mut client), format!("// mine\n{SOURCE}"));
}

#[test]
fn a_file_is_deleted_after_a_question_and_made_from_a_name() {
    let mut client = definitions(WIDE);
    client.click("release.ts");
    client.click("Delete");
    assert!(client.shows("Delete release.ts?"));
    assert_eq!(client.sent(), []);
    client.click("Delete");
    let (deleted, payload) = asked(&mut client, "workflows.deleteDefinition");
    assert_eq!(payload, json!({"name": "release.ts"}));
    let refused = json!({"changed": false, "problems": [{"message": "A run uses it"}]});
    client.answer(&deleted, Ok(refused));
    assert!(client.shows("Not deleted. Nothing changed on the server."));
    assert!(client.shows("A run uses it"));
    client.sent();
    client.click("Delete");
    client.click("Delete");
    let (deleted, _) = asked(&mut client, "workflows.deleteDefinition");
    client.answer(&deleted, Ok(json!({"changed": true, "problems": []})));
    assert_eq!(client.app().workflows.files.place, definitions::Place::List);
    client.sent();

    client.click("New file");
    assert_eq!(client.focused().as_deref(), Some("File name"));
    client.press(Key::Escape);
    assert!(client.shows("New file"));
    client.click("New file");
    client.type_text("nightly");
    client.press(Key::Enter);
    assert!(client.shows("nightly.ts") && client.shows("Unsaved changes"));
    assert!(!client.shows("Delete"), "it is not on the server yet");
    let (_, payload) = save(&mut client);
    assert_eq!(payload["name"], "nightly.ts");
    assert_eq!(payload["source"], pluto_core::workflows::NEW_FILE);
}

#[test]
fn a_server_with_one_file_gets_no_other_and_keeps_it() {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    client.sent();
    client.click("Definitions");
    let (read, _) = asked(&mut client, GET_DEFINITIONS);
    client.answer(&read, Err("The folder cannot be read"));
    assert!(client.shows("Could not read the workflow files"));
    client.click("Try again");
    let (read, _) = asked(&mut client, GET_DEFINITIONS);
    let one = with(files(SOURCE), json!({"single": true}));
    client.answer(&read, Ok(one));
    assert!(client.shows("release.ts") && !client.shows("New file"));
    client.click("release.ts");
    assert!(client.shows("Save") && !client.shows("Delete"));
}

#[test]
fn the_switch_is_in_the_settings_of_a_server_that_has_it() {
    let mut client = Client::new("server-settings:", WIDE, Some(ALL));
    let app = client.app();
    assert!(app.workflow_rows().is_empty());
    let found = |app: &App| {
        let found = app.search_settings("workflow");
        found
            .iter()
            .map(|one| one.target.clone())
            .collect::<Vec<_>>()
    };
    assert!(found(app).is_empty(), "{:?}", found(app));
    app.state.config["settings"] = json!({ENABLED: false, "workflowSkippedRunsKept": 500});
    app.allow_turn_starts();
    assert_eq!(found(app), ["workflows"]);
    let rows = app.workflow_rows();
    let [switch] = &rows[..] else {
        panic!("the switch alone while it is off");
    };
    assert!(switch.description.contains("starts agents on its own"));
    assert!(switch.description.contains("spend your quota"));

    app.apply_general("workflows", RowAction::Toggle(true));
    assert_eq!(app.state.config["settings"][ENABLED], true);
    assert_eq!(app.workflow_rows().len(), 2);
    for (typed, kept) in [(-4, 0), (90_000, 10_000), (20, 20)] {
        app.apply_general("workflow-skipped-runs", RowAction::Number(typed));
        assert_eq!(
            app.state.config["settings"]["workflowSkippedRunsKept"],
            kept
        );
    }
    assert!(app.workflow_rows()[1].reset);
    let sent = requests(&mut client).into_iter();
    let sent: Vec<Value> = sent
        .map(|(_, _, payload)| payload["patch"].clone())
        .collect();
    assert_eq!(sent[0], json!({"workflowsEnabled": true}));
    assert_eq!(sent[2], json!({"workflowSkippedRunsKept": 10_000}));
}

#[test]
fn the_sidebar_and_the_palette_lead_to_it_where_it_is_on() {
    let mut client = Client::new("workflows:", WIDE, Some(ALL));
    assert!(!client.has_named("Workflows"));
    client.app().state.config["settings"] = json!({ENABLED: true});
    client.steps(2);
    client.click_named("Workflows");
    assert_eq!(client.app().page, Some(Page::Workflows));
    client.app().page = None;
    client.app().toggle_palette(crate::ui::palette::View::Root);
    client.steps(2);
    client.type_text("automation");
    client.press(Key::Enter);
    assert_eq!(client.app().page, Some(Page::Workflows));
}

#[test]
fn a_narrow_window_shows_the_list_then_the_detail() {
    let mut client = needs_you(Vec2::new(360.0, 720.0));
    assert!(client.shows("Write the guide") && !client.shows("Reject"));
    client.click("Write the guide");
    assert!(client.shows("Publish it?") && client.shows("Reject"));
    assert!(!client.shows("Ship the parser"));
    client.press(Key::Escape);
    assert!(client.shows("Ship the parser") && !client.shows("Reject"));
}

#[test]
fn pictures_of_the_page() {
    for (width, height) in [(360.0, 720.0), (720.0, 900.0), (1440.0, 900.0)] {
        let size = Vec2::new(width, height);
        let mut client = needs_you(size);
        client.app().workflows.run = None;
        client.steps(2);
        let narrow = width < 1000.0;
        if narrow {
            client.picture("needs-you-list");
            client.click("Ship the parser");
        }
        let reads = requests(&mut client);
        if let Some((_, read, _)) = reads.last() {
            client.answer(read, Ok(detail("ship", "Ship the parser")));
        }
        client.press(Key::Num1);
        client.picture("question");
        client.press(Key::Escape);
        client.press(Key::O);
        client.picture("run");
        client.app().workflows.needs_you = false;
        client.app().workflows.detour = None;
        client.app().workflows.reading = false;
        client.steps(2);
        client.picture("all-runs");
        client.click("Triage of issue 12");
        client.click_named("Resume");
        client.picture("resume");
        client.press(Key::Escape);

        let mut client = needs_you(size);
        if narrow {
            client.click("Ship the parser");
        }
        client.press(Key::R);
        client.type_text("The corpus is green");
        let closed = json!({"closed": [{"runId": "ship", "name": "approve"}]});
        client.answer(LIVE, Ok(change(closed)));
        client.picture("closed-question");

        let mut client = definitions(size);
        client.picture("definitions");
        client.click("release.ts");
        client.type_text("// mine\n");
        on_disk(&mut client, 2, "// theirs\n");
        client.picture("definition");
        client.click_named(if narrow {
            "Back to the files"
        } else {
            "Definitions"
        });
        client.click("triage.ts");
        client.picture("broken-file");

        let mut client = opened(size, ALL);
        let none = json!({"workflows": [], "runs": [], "questions": [],
            "definition": {"revision": 1, "problem": "triage.ts does not load"}});
        client.answer(LIVE, Ok(none));
        client.picture("no-runs");
        client.app().state.config["settings"][ENABLED] = json!(false);
        client.steps(2);
        client.picture("off");
        client.app().open_settings_page(0);
        client.app().state.config["settings"][ENABLED] = json!(true);
        client.app().settings_target = Some(crate::ui::settings_search::Target {
            id: "workflow-skipped-runs".into(),
            pulse_from: None,
        });
        client.pass(5.0);
        client.picture("settings");
    }
}
