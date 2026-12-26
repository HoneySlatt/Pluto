//! What a row says of its thread, and what is offered on it, as T3's present server tells it.

use super::*;

const BEFORE: &str = "2026-12-01T10:04:00.000Z";
const ENDED: &str = "2026-12-01T10:05:00.000Z";
const AFTER: &str = "2026-12-01T10:40:00.000Z";

/// A thread whose last run ended, as T3 v0.1.17 lists it, last read at `BEFORE`.
fn ended(id: &str, fields: Value) -> Value {
    let mut row = json!({"latestRunId": "r", "status": "completed", "updatedAt": ENDED,
        "latestRunRequestedAt": BEFORE, "latestRunStartedAt": BEFORE, "latestRunCompletedAt": ENDED,
        "activityRunStatus": null, "lastVisitedAt": BEFORE, "latestRunBackgroundWake": false,
        "latestRunQuiet": false, "latestRunStopRequested": false, "blockedOnThreadWait": false});
    for (key, value) in fields.as_object().expect("fields") {
        row[key] = value.clone();
    }
    thread(id, 1, row)
}

fn client(threads: Vec<Value>) -> Client {
    let mut capabilities = capabilities();
    capabilities["threadTitleRegeneration"] = json!(true);
    Client::with(Vec2::new(1440.0, 1000.0), settings(), capabilities, threads)
}

/// The state that the row of the thread `t` says, empty at rest.
fn state(row: Value) -> &'static str {
    let client = client(vec![row]);
    let states = [
        "Done", "Failed", "Limited", "Working", "Waiting", "Input", "Approval",
    ];
    let said = states
        .into_iter()
        .find(|state| client.has_named(&format!("t, {state}, Demo")));
    said.unwrap_or_else(|| {
        assert!(client.has_named("t, Demo"), "{:?}", client.texts());
        ""
    })
}

#[test]
fn a_thread_is_done_only_when_there_is_something_to_read() {
    for (fields, said) in [
        (json!({}), "Done"),
        (json!({"lastVisitedAt": AFTER}), ""),
        (json!({"lastVisitedAt": null}), ""),
        (json!({"status": "interrupted"}), ""),
        (json!({"status": "cancelled"}), ""),
        // A scheduled check without news.
        (json!({"latestRunQuiet": true}), ""),
        // Asked to stop, it answered all the same.
        (json!({"latestRunStopRequested": true}), "Done"),
    ] {
        assert_eq!(state(ended("t", fields.clone())), said, "{fields}");
    }
}

#[test]
fn a_failure_is_told_until_it_was_opened() {
    let failed = |more: Value| {
        let mut row = ended("t", json!({"status": "failed", "lastError": "No"}));
        for (key, value) in more.as_object().expect("fields") {
            row[key] = value.clone();
        }
        row
    };
    for (fields, said) in [
        (json!({}), "Failed"),
        (json!({"lastVisitedAt": AFTER}), ""),
        (json!({"lastVisitedAt": null}), "Failed"),
        // A limit stays: it says when the thread may go on.
        (
            json!({"lastVisitedAt": AFTER, "lastErrorClass": "usage_limit"}),
            "Limited",
        ),
        // It goes on.
        (
            json!({"lastVisitedAt": AFTER, "activityRunStatus": "running"}),
            "Working",
        ),
    ] {
        assert_eq!(state(failed(fields.clone())), said, "{fields}");
    }
}

/// A folded group shows it as its threads' rows do, in place of their number.
#[test]
fn a_folded_group_forgets_a_failure_that_was_opened() {
    for (visited, told) in [(BEFORE, true), (AFTER, false)] {
        let row = json!({"status": "failed", "lastVisitedAt": visited,
            "group": group("g1", "Billing")});
        let mut client = client(vec![ended("t", row)]);
        client.click("Billing");
        client.harness.event(egui::Event::PointerGone);
        client.harness.run_steps(2);
        let line = client.find("Billing").center().y;
        let beside = |(_, rect): &&(String, Rect)| (rect.center().y - line).abs() < 6.0;
        let texts = client.texts();
        let counted = texts.iter().filter(beside).any(|(text, _)| text == "1");
        assert_eq!(counted, !told, "read at {visited}");
    }
}

#[test]
fn an_agent_that_waits_for_another_thread_says_so() {
    let works = |blocked: bool| {
        json!({"status": "running", "activityRunStatus": "running", "activeRunId": "r",
            "latestRunCompletedAt": null, "blockedOnThreadWait": blocked})
    };
    assert_eq!(state(ended("t", works(true))), "Waiting");
    assert_eq!(state(ended("t", works(false))), "Working");
}

/// The palette's list of threads says what the sidebar does.
#[test]
fn the_palette_tells_what_a_thread_waits_for() {
    let works = json!({"status": "running", "activityRunStatus": "running", "activeRunId": "r",
        "latestRunCompletedAt": null, "blockedOnThreadWait": true});
    let agent = ended(
        "agent",
        json!({"pendingBackgroundTasks": [sign_in()], "lineage": {"parentThreadId": "above",
            "rootThreadId": "above", "relationshipToParent": "subagent"}}),
    );
    let mut client = client(vec![
        ended("blocked", works),
        ended("above", json!({})),
        agent,
    ]);
    let said = |client: &Client| {
        let states = client.texts().into_iter().map(|(text, _)| text);
        let mut states: Vec<_> = states
            .filter(|text| ["Waiting", "Awaiting Input", "Working"].contains(&text.as_str()))
            .collect();
        states.sort();
        states
    };
    assert_eq!(said(&client), ["Waiting"], "the sidebar's");
    client.app().toggle_palette(crate::ui::palette::View::Root);
    client.harness.run_steps(2);
    client.type_text("demo");
    assert_eq!(said(&client), ["Awaiting Input", "Waiting", "Waiting"]);
}

/// Such as a sign-in link: the agent waits for it, and nothing but the user ends it.
fn sign_in() -> Value {
    json!({"kind": "command", "taskId": "login", "description": "gh auth login", "awaited": true,
        "needsUserAction": true, "needsUserActionAt": ENDED})
}

fn open(client: &mut Client, thread: &str) {
    client.app().select_thread(Some(thread.into()));
    client.harness.run_steps(4);
}

/// The composer's notices say what the row's word is about.
#[test]
fn what_only_the_user_can_end_is_said_and_named() {
    let server = json!({"kind": "command", "taskId": "dev", "description": "npm run dev"});
    let row = |tasks: Value| {
        ended(
            "t",
            json!({"lastVisitedAt": AFTER, "pendingBackgroundTasks": tasks}),
        )
    };
    assert_eq!(state(row(json!([sign_in()]))), "Input");
    let mut client = client(vec![row(json!([server, sign_in()]))]);
    open(&mut client, "t");
    assert!(client.shows("Waiting on you"), "{:?}", client.texts());
    assert!(client.shows("gh auth login"), "{:?}", client.texts());
}

/// It asks through the thread above it, though no question can be opened there.
#[test]
fn a_subagent_that_waits_for_the_user_is_named_above_it() {
    let agent = ended(
        "agent",
        json!({"pendingBackgroundTasks": [sign_in()], "lineage": {"parentThreadId": "t",
            "rootThreadId": "t", "relationshipToParent": "subagent"}}),
    );
    let mut client = client(vec![ended("t", json!({"lastVisitedAt": AFTER})), agent]);
    assert!(client.has_named("t, Input, Demo"), "{:?}", client.texts());
    open(&mut client, "t");
    assert!(client.shows("Subagent needs input"), "{:?}", client.texts());
    assert!(!client.shows("Open question"));
    client.click("Open thread");
    client.harness.run_steps(2);
    assert_eq!(client.app().panel_thread().as_deref(), Some("agent"));
}

/// What the thread above waits for itself has no card: it hides nothing of what is asked below. A
/// question or an approval of its own does.
#[test]
fn what_is_asked_below_shows_beside_a_wait_of_the_thread_above() {
    let request = |kind: &str| json!({"pendingRuntimeRequest": {"id": "q", "kind": kind, "createdAt": ENDED}});
    let agent = |asked: Value| {
        let mut agent = ended("agent", asked);
        agent["activityRunStatus"] = json!("running");
        agent["lineage"] = json!({"parentThreadId": "t", "rootThreadId": "t",
            "relationshipToParent": "subagent"});
        agent
    };
    let wait = || json!({"pendingBackgroundTasks": [sign_in()]});
    let (approval, input) = ("Subagent needs approval", "Subagent needs input");
    let waits = "Waiting on you";
    // The first is in front, as the thread's row says it, and the other behind it.
    for (above, below, front, behind) in [
        (wait(), request("command"), Some(approval), Some(waits)),
        (wait(), wait(), Some(waits), Some(input)),
        (json!({}), request("command"), Some(approval), None),
        // A sign-in to refresh has no card either.
        (
            request("auth_refresh"),
            request("command"),
            Some(approval),
            None,
        ),
        (request("command"), request("command"), None, None),
        (request("user_input"), request("command"), None, None),
    ] {
        let mut row = ended("t", above.clone());
        row["lastVisitedAt"] = json!(AFTER);
        let mut client = client(vec![row, agent(below)]);
        open(&mut client, "t");
        let shown = |client: &Client| {
            let notices = [approval, input, waits];
            let shown = notices.into_iter().filter(|notice| client.shows(notice));
            shown.collect::<Vec<_>>()
        };
        assert_eq!(shown(&client), Vec::from_iter(front), "{above}");
        if let Some((front, behind)) = front.zip(behind) {
            let above_it = client.find(front).center() - Vec2::new(0.0, 20.0);
            client.harness.event(egui::Event::PointerMoved(above_it));
            client.harness.run_steps(3);
            let both = shown(&client);
            assert!(both.contains(&front) && both.contains(&behind), "{both:?}");
        }
    }
}

#[test]
fn work_that_nobody_awaits_only_runs() {
    let watch = |awaited: bool| {
        json!([{"kind": "monitor", "taskId": "m", "description": "Watching the build",
            "awaited": awaited}])
    };
    let row = |awaited| {
        ended(
            "t",
            json!({"lastVisitedAt": AFTER, "pendingBackgroundTasks": watch(awaited)}),
        )
    };
    assert_eq!(state(row(false)), "");
    assert_eq!(state(row(true)), "Waiting");
    let mut client = client(vec![row(false)]);
    open(&mut client, "t");
    assert!(
        client.shows("Running: Watching the build"),
        "{:?}",
        client.texts()
    );
}

#[test]
fn only_what_can_be_read_is_marked_unread() {
    for (fields, offered) in [
        (json!({}), true),
        (json!({"status": "interrupted"}), false),
        (json!({"latestRunQuiet": true}), false),
        (json!({"activityRunStatus": "running"}), false),
        (
            json!({"latestRunId": null, "latestRunCompletedAt": null, "status": "idle"}),
            false,
        ),
    ] {
        let mut client = client(vec![ended("t", fields.clone())]);
        client.menu("t");
        assert!(client.shows("Rename thread"));
        assert_eq!(client.shows("Mark unread"), offered, "{fields}");
    }
    let stopped = ended("stopped", json!({"status": "interrupted"}));
    let mut client = client(vec![ended("answered", json!({})), stopped]);
    client.select(&["answered", "stopped"]);
    client.menu("stopped");
    client.click("Mark unread (1)");
    let commands = client.commands();
    assert_eq!(ids(&commands), ["answered"]);
    assert_eq!(commands[0]["type"], "thread.mark-unread");
}
