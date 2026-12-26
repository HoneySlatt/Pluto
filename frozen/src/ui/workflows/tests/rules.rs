//! What the page may do, to whom it offers it, and the small rules that no other test would see
//! broken.

use eframe::egui::{MouseWheelUnit, TouchPhase};

use super::*;

/// The threads of the server: an agent of a workflow, with `fields`.
fn agent(client: &mut Client, fields: Value) {
    let thread = json!({"id": "step-1", "projectId": "p", "title": "Fix the flakes",
        "createdAt": at(5), "updatedAt": at(1),
        "modelSelection": {"instanceId": "codex", "model": "gpt-6"},
        "lineage": {"rootThreadId": "step-1", "workflowStep": true}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2, "projects": [],
        "threads": [with(thread, fields)]}});
    client.app().state.shell(&shell).expect("the shell loads");
    client.steps(2);
}

/// The run `ship` in view, with its agent of the step `review` still at work in `environment`.
fn watching(environment: Value) -> Client {
    let mut client = opened(WIDE, ALL);
    let mut list = listing();
    list["questions"] = json!([]);
    client.answer(LIVE, Ok(list));
    client.sent();
    client.click("Ship the parser");
    let (read, _) = asked(&mut client, GET);
    let mut whole = detail("ship", "Ship the parser");
    let fields = json!({"threadId": "step-1", "environmentId": environment});
    whole["steps"] = json!([step("review", "agent", 9, None, fields)]);
    client.answer(&read, Ok(whole));
    client
}

#[test]
fn the_keys_wait_under_what_covers_the_page() {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    client.click("Ship the parser");
    client.sent();
    let quiet = |client: &mut Client, what: &str| {
        for key in [Key::Num1, Key::J, Key::O] {
            client.press(key);
        }
        let state = &client.app().workflows;
        assert_eq!(state.armed, None, "{what}");
        assert_eq!(state.detour, None, "{what}");
        assert_eq!(picked(client).as_deref(), Some("Ship the parser"), "{what}");
    };
    client.app().toggle_palette(crate::ui::palette::View::Root);
    client.steps(2);
    quiet(&mut client, "the palette");
    client.app().palette = Default::default();
    client.steps(2);

    client.click_named("Workflow: All workflows");
    assert!(client.app().workflows.menu.is_some());
    quiet(&mut client, "a menu");
    client.press(Key::Escape);

    client.press(Key::O);
    client.click_named("Cancel run");
    client.app().workflows.detour = None;
    client.steps(2);
    quiet(&mut client, "a dialog");
    client.click("Cancel");

    // The menu of a thread in the sidebar, which stays beside the page.
    agent(&mut client, json!({}));
    let at = eframe::egui::pos2(100.0, 300.0);
    client.app().open_thread_menu("step-1", at);
    client.steps(2);
    quiet(&mut client, "a thread's menu");
    client.app().thread_menu = None;
    client.read();
    client.press(Key::Num1);
    assert!(client.app().workflows.armed.is_some());

    // The sidebar over a narrow window.
    let mut client = opened(Vec2::new(720.0, 900.0), ALL);
    client.answer(LIVE, Ok(listing()));
    client.click("Ship the parser");
    client.app().toggle_sidebar();
    client.steps(2);
    quiet(&mut client, "the sidebar");
    client.app().toggle_sidebar();
    client.read();
    client.press(Key::Num1);
    assert!(client.app().workflows.armed.is_some());
}

#[test]
fn a_choice_is_not_kept_ready_on_a_page_that_was_left() {
    let mut client = needs_you(WIDE);
    client.press(Key::Num1);
    client.app().page = None;
    client.steps(2);
    client.app().open_workflows();
    client.steps(3);
    client.answer(LIVE, Ok(listing()));
    client.read();
    client.press(Key::Enter);
    assert_eq!(changes(&mut client), []);
}

#[test]
fn an_answer_given_among_all_runs_stays_on_its_run() {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    client.click("Ship the parser");
    client.read();
    client.press(Key::Num1);
    client.press(Key::Enter);
    let (answer, _) = asked(&mut client, "workflows.answer");
    client.answer(&answer, Ok(Value::Null));
    assert_eq!(picked(&mut client).as_deref(), Some("Ship the parser"));
    // Its question closed, the run shows in its place.
    let closed = json!({"closed": [{"runId": "ship", "name": "approve"}],
        "runs": [run("ship", "Ship the parser", json!({"status": "running"}))]});
    client.answer(LIVE, Ok(change(closed)));
    assert_eq!(picked(&mut client).as_deref(), Some("Ship the parser"));
    assert!(client.has_named("Cancel run") && !client.shows("Merge the parser?"));
}

#[test]
fn a_question_reached_from_its_run_stays_once_it_closes() {
    let mut client = opened(WIDE, ALL);
    let mut list = listing();
    let mut second = question("ship", "Tag it too?", 1);
    second["name"] = json!("tag");
    list["questions"].as_array_mut().expect("some").push(second);
    client.answer(LIVE, Ok(list));
    client.click("Ship the parser");
    client.press(Key::O);
    client.click("Go to decision");
    assert!(client.shows("Tag it too?"));
    client.read();
    client.press(Key::Num1);
    let closed = json!({"closed": [{"runId": "ship", "name": "tag"}]});
    client.answer(LIVE, Ok(change(closed)));
    assert!(client.shows("Tag it too?") && client.mentions("closed somewhere else"));
    client.press(Key::Enter);
    client.press(Key::Num1);
    client.press(Key::Enter);
    assert_eq!(changes(&mut client), []);
    // Escape leads back to the question of the row.
    client.press(Key::Escape);
    assert!(client.shows("Merge the parser?") && !client.shows("Tag it too?"));
}

#[test]
fn a_run_is_resumed_or_stopped_only_where_it_can_be() {
    let press = |retired: bool, permissions: &[&str]| {
        let mut client = opened(WIDE, permissions);
        let mut list = listing();
        list["runs"][3]["retired"] = json!(retired);
        client.answer(LIVE, Ok(list));
        client.click("Triage of issue 12");
        client.click_named("Resume");
        let resumes = client.app().workflows.dialog.take().is_some();
        client.steps(2);
        client.click_named("Cancel run");
        (resumes, client.app().workflows.dialog.is_some())
    };
    assert_eq!(press(false, ALL), (true, true));
    // Its version is gone: it cannot go on, but it can be put to an end.
    assert_eq!(press(true, ALL), (false, true));
    assert_eq!(press(false, &["orchestration:read"]), (false, false));
}

#[test]
fn a_right_withdrawn_under_a_dialog_sends_nothing() {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    client.click("Triage of issue 12");
    client.click_named("Resume");
    let session = json!({"authenticated": true, "permissions": ["orchestration:read"]});
    client.answer("auth-session", Ok(session));
    client.sent();
    client.click("Resume");
    assert_eq!(changes(&mut client), []);
}

#[test]
fn a_question_about_a_run_goes_once_the_run_ends() {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    client.click("Triage of issue 12");
    client.click_named("Cancel run");
    assert!(client.shows("Cancel Triage of issue 12?"));
    let over = run("triage", "Triage of issue 12", ended("stopped", 0));
    client.answer(LIVE, Ok(change(json!({"runs": [over]}))));
    assert!(!client.shows("Cancel Triage of issue 12?"));
}

#[test]
fn an_agent_that_waits_for_the_user_says_for_what() {
    let request = |kind: &str| json!({"id": "q", "kind": kind, "createdAt": at(1)});
    for (kind, on_step, in_list) in [
        ("user_input", "Asks you", "Fix the flakes, Input needed"),
        (
            "command",
            "waits for your approval",
            "Fix the flakes, Approval needed",
        ),
    ] {
        let mut client = watching(Value::Null);
        assert!(client.shows("working"), "{:?}", client.texts());
        agent(&mut client, json!({"pendingRuntimeRequest": request(kind)}));
        assert!(client.shows(on_step), "{:?}", client.texts());
        assert!(client.has_named(in_list));

        // The one it started waits, and shows on it.
        agent(&mut client, json!({}));
        assert!(!client.has_named(in_list));
        let below = if kind == "command" { "approval" } else { kind };
        let thread = &mut client.app().state.threads[0];
        Arc::make_mut(thread).pending_subagent_request = Some(below.into());
        client.steps(2);
        assert!(client.shows(on_step) && client.has_named(in_list));

        // Archived, it waits for nobody.
        let archived = json!({"pendingRuntimeRequest": request(kind), "archivedAt": at(0)});
        agent(&mut client, archived);
        assert!(!client.has_named(in_list));
    }
}

#[test]
fn a_thread_opens_only_from_the_server_it_is_on() {
    for (environment, opens) in [
        (Value::Null, true),
        (json!("e"), true),
        (json!("far"), false),
    ] {
        let client = watching(environment.clone());
        assert_eq!(client.shows("Watch live"), opens, "{environment}");
        assert_eq!(client.mentions("thread on far"), !opens, "{environment}");

        let mut client = opened(WIDE, ALL);
        let mut list = listing();
        let thread = json!({"threadId": "step-1", "environmentId": environment});
        list["questions"][0]["thread"] = thread;
        client.answer(LIVE, Ok(list));
        client.click("Ship the parser");
        assert_eq!(client.shows("Ask the agent first"), opens, "{environment}");
    }
}

#[test]
fn who_answered_is_told_on_the_step() {
    for (session, who) in [("mine", "You said Merge"), ("phone", "Phone said Merge")] {
        let mut client = opened(WIDE, ALL);
        client.app().workflows.session = Some("mine".into());
        let mut list = listing();
        list["questions"] = json!([]);
        client.answer(LIVE, Ok(list));
        client.sent();
        client.click("Ship the parser");
        let (read, _) = asked(&mut client, GET);
        let result = json!({"choice": "Merge", "answeredBy": "Phone",
            "answeredBySession": session, "answeredAt": at(1)});
        client.answer(&read, Ok(decided("ship", "Ship the parser", &result)));
        assert!(client.shows(who), "{:?}", client.texts());
    }
}

#[test]
fn what_has_no_address_is_not_offered_as_a_link() {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    // It is the first row, whose run is read at once.
    let (read, _) = asked(&mut client, GET);
    let mut whole = detail("ship", "Ship the parser");
    let nowhere = json!({"kind": "note", "key": "n", "title": "A note", "url": null,
        "address": null, "state": null, "steps": ["review"]});
    whole["references"]
        .as_array_mut()
        .expect("some")
        .push(nowhere);
    client.answer(&read, Ok(whole));
    assert!(client.shows("#41 \u{b7} open") || client.shows("#41"));
    assert!(!client.shows("A note"));
}

#[test]
fn a_project_has_no_switch_of_its_own() {
    let mut client = Client::new("server-settings:", WIDE, Some(ALL));
    let project = json!({"id": "p", "title": "App", "workspaceRoot": "/srv/app",
        "createdAt": at(5), "updatedAt": at(5)});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2,
        "projects": [project], "threads": []}});
    let app = client.app();
    app.state.shell(&shell).expect("the shell loads");
    app.state.config["settings"] = json!({ENABLED: true, "workflowSkippedRunsKept": 500});
    assert_eq!(app.workflow_rows().len(), 2);
    app.settings_scope.project = Some("p".into());
    assert!(app.is_project_scope() && app.workflow_rows().is_empty());
}

#[test]
fn a_file_scrolls_sideways_as_far_as_its_text() {
    let left = |client: &Client, text: &str| {
        let texts = client.texts();
        let found = texts.iter().find(|(one, _)| one == text);
        found.map(|(_, rect)| rect.left())
    };
    let scroll = |client: &mut Client, left: f32| {
        client
            .harness
            .event(Event::PointerMoved(eframe::egui::pos2(700.0, 400.0)));
        client.harness.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: Vec2::new(-left, 0.0),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        client.steps(40);
    };
    let mut client = definitions(WIDE);
    client.click("release.ts");
    let before = left(&client, SOURCE);
    scroll(&mut client, 3_000.0);
    assert_eq!(left(&client, SOURCE), before, "all of it was in view");

    let long = format!("// {}\n", "a long line ".repeat(200));
    on_disk(&mut client, 2, &long);
    let before = left(&client, &long).expect("it shows");
    scroll(&mut client, 300.0);
    let after = left(&client, &long).expect("it shows");
    assert!((before - after - 300.0).abs() < 1.0, "{before} {after}");
}
