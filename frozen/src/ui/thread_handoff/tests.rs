//! The menu's entry, the dialog, the notices and the request's card, against a server that answers
//! what the tests say.

use std::time::Duration;

use eframe::egui::{self, Key, Modifiers, Vec2};
use egui_kittest::kittest::{NodeT, Queryable};

use super::*;
use crate::model::command;
use crate::protocol::Action;
use crate::ui::dialog_parts::testing::{
    self, ALL, SIZE, fill_thread, list_thread, open_thread, request,
};
use crate::ui::providers::testing::Client as Agent;
use crate::ui::settings_parts::testing::{Client, Sent};

const MENU: &str = "Continue on another machine\u{2026}";

/// The only request sent: its key, its method and its payload.
#[track_caller]
fn sent(client: &mut Client) -> (String, &'static str, Value) {
    match &client.sent()[..] {
        [Sent::Request(method, key, payload)] => (key.clone(), method, payload.clone()),
        sent => panic!("{sent:?}"),
    }
}

/// The thread `t`, open.
fn thread(fields: Value) -> Client {
    let mut client = testing::client(KEY, SIZE, ALL);
    open_thread(&mut client, fields, &[]);
    client
}

fn moving(state: &str) -> Value {
    json!({"handoff": {"handoffId": "h1", "environmentId": "studio", "label": "Studio",
        "state": state, "threadId": "there 1", "lastError": "Its disk is full."}})
}

fn open_menu(client: &mut Client) {
    let at = Pos2::new(400.0, 300.0);
    client.app().open_thread_menu("t", at);
    client.steps(2);
}

/// The thread `t` with its turn over, an agent that can take the next one, and its move in `state`.
fn finished(state: Option<&str>) -> Agent {
    let codex = json!({"instanceId": "codex", "driver": "codex", "enabled": true,
        "installed": true, "status": "ready", "auth": {"status": "authenticated"},
        "models": [{"slug": "gpt", "name": "GPT", "isDefault": true}]});
    let mut agent = Agent::new(json!({}), json!([codex]), "codex");
    let app = agent.harness.state_mut();
    app.allow_turn_starts();
    app.client_settings["planModeEnabled"] = json!(true);
    if let Some(state) = state {
        app_thread(&mut agent).handoff = Some(moving(state)["handoff"].clone());
    }
    agent.harness.run_steps(3);
    agent.sent();
    agent
}

fn app_thread(agent: &mut Agent) -> &mut Thread {
    let threads = &mut agent.harness.state_mut().state.threads;
    Arc::make_mut(&mut threads[0])
}

/// Changes what the open thread holds.
fn change_detail(agent: &mut Agent, change: impl FnOnce(&mut crate::model::Detail)) {
    let state = &mut agent.harness.state_mut().state;
    let mut detail = state.detail.as_deref().expect("the thread").clone();
    change(&mut detail);
    state.detail = Some(Arc::new(detail));
    agent.harness.run_steps(3);
}

/// Its last turn proposed a plan, which waits for an answer.
fn plan_ready(agent: &mut Agent) {
    let app = agent.harness.state_mut();
    let key = app.composer_key(false);
    app.composer_interaction.insert(key, "plan".into());
    change_detail(agent, |detail| {
        detail.plans.push(crate::model::Plan {
            id: "plan".into(),
            run_id: Some("r".into()),
            status: "active".into(),
            kind: "proposed_plan".into(),
            markdown: "# Tidy the notes\n\n1. Read them".into(),
            ..Default::default()
        });
    });
}

/// Clicks `answer` in the notice of a paused goal, which may stand behind the move's.
fn answer_goal(agent: &mut Agent, answer: &str) {
    app_thread(agent).goal = Some(json!({"status": "paused", "objective": "Tidy the notes"}));
    agent.harness.run_steps(3);
    // The pointer goes up over it from the prompt.
    let prompt = agent.harness.state().composer_rect.expect("a composer");
    let mut at = prompt.center_top();
    while !agent.shows(answer) {
        at.y -= 2.0;
        assert!(at.y > prompt.top() - 200.0, "no {answer}");
        agent.harness.event(egui::Event::PointerMoved(at));
        agent.harness.run_steps(2);
    }
    agent.click(answer);
}

/// A message waits in a queue that was held.
fn queue_held(detail: &mut crate::model::Detail) {
    let mut run = detail.runs[0].clone();
    run.id = "queued".into();
    run.status = "queued".into();
    run.queue_held = Some(true);
    run.ordinal = 2;
    detail.runs.push(run);
}

/// The dialog as the menu opens it, once the server sent `options`.
fn dialog_with(client: &mut Client, options: Value) {
    open_menu(client);
    client.click(MENU);
    let (key, method, payload) = sent(client);
    assert_eq!(method, "threadHandoff.options");
    assert_eq!(payload, json!({"threadId": "t"}));
    assert!(client.shows("Asking linked machines\u{2026}"));
    client.answer(&key, Ok(json!({"options": options})));
}

fn options() -> Value {
    json!([
        {"environmentId": "studio", "label": "Studio", "projectId": "s1", "reason": null},
        {"environmentId": "vps", "label": "Hetzner box", "projectId": "v1", "reason": null},
        {"environmentId": "attic", "label": "Attic", "projectId": null,
            "reason": "It runs an older version."},
        {"environmentId": "boat", "label": "Boat", "projectId": null,
            "reason": "Several projects there have this repository; pick one: Demo, Demo again.",
            "projectSelectionRequired": true, "projectChoices": [
                {"id": "p1", "title": "Demo", "workspaceRoot": "/srv/demo"},
                {"id": "p2", "title": "Demo again", "workspaceRoot": "/srv/again"}]}
    ])
}

fn asks_to_move(fields: Value) -> Value {
    request(
        "handoff_request",
        testing::with(json!({"handoffStatus": "pending"}), fields),
    )
}

/// The dialog that the card of an agent's request opens, read once the server sent `options`.
fn card_dialog(fields: Value, options: Value) -> Client {
    let mut client = testing::client(KEY, SIZE, ALL);
    open_thread(&mut client, json!({}), &[asks_to_move(fields)]);
    client.click("Choose machine\u{2026}");
    let (key, ..) = sent(&mut client);
    client.answer(&key, Ok(json!({"options": options})));
    client.read();
    client
}

/// The payload of the move that the button `label` starts.
#[track_caller]
fn started(client: &mut Client, label: &str) -> Value {
    client.click(label);
    let (_, method, payload) = sent(client);
    assert_eq!(method, "threadHandoff.start");
    payload
}

#[test]
fn the_menu_offers_a_move_where_one_can_start() {
    let shows = |client: &mut Client| {
        open_menu(client);
        let shown = client.shows(MENU);
        client.press(Key::Escape);
        shown
    };
    assert!(shows(&mut thread(json!({}))));
    assert!(shows(&mut thread(moving("failed"))));
    let link = |fields| json!({"linkOrigin": testing::with(json!({"label": "Studio"}), fields)});
    for fields in [
        moving("pending"),
        moving("departed"),
        moving("dreaming"),
        json!({"archivedAt": "2026-12-24T10:00:00.000Z"}),
        link(json!({"access": "auto"})),
    ] {
        assert!(!shows(&mut thread(fields.clone())), "{fields}");
    }
    assert!(shows(&mut thread(link(json!({"access": "full-access"})))));

    // Nor before a server that moves no thread, a policy or a connection that refuses.
    let mut client = thread(json!({}));
    client.app().state.config["environment"]["capabilities"] = json!({});
    assert!(!shows(&mut client));
    let mut client = thread(json!({}));
    client.app().state.config["managedPolicy"] = json!({"limits": {"linkedEnvironments": false}});
    assert!(!shows(&mut client));
    let mut client = testing::client(KEY, SIZE, &["orchestration:read"]);
    list_thread(&mut client, json!({}));
    assert!(!shows(&mut client));
    // Nor for a chat.
    let mut client = thread(json!({}));
    let state = &mut client.app().state;
    state.config["scratchWorkspaceRoot"] = json!("/fixture/scratch");
    state.projects[0].workspace_root = "/fixture/chats".into();
    assert!(!shows(&mut client));
}

/// What an agent asked for is chosen as soon as the machines are known: the button that accepts may
/// then come under a second click.
#[test]
fn a_move_that_an_agent_asks_for_is_not_accepted_unread() {
    let mut client = testing::client(KEY, SIZE, ALL);
    let named = json!({"environmentId": "studio", "label": "Studio", "projectId": "s1"});
    open_thread(&mut client, json!({}), &[asks_to_move(named)]);
    client.click("Choose machine\u{2026}");
    let (key, ..) = sent(&mut client);
    client.read();
    client.answer(&key, Ok(json!({"options": options()})));
    client.click("Move to Studio");
    assert_eq!(client.sent(), []);
    client.read();
    started(&mut client, "Move to Studio");
}

#[test]
fn a_busy_thread_waits_before_it_moves() {
    for fields in [
        json!({"handoffBlocked": true}),
        json!({"pendingBackgroundTasks": [{"kind": "subagent", "id": "a"}]}),
    ] {
        let mut client = thread(fields);
        open_menu(&mut client);
        client.click(MENU);
        assert!(!client.app().handoffs.dialog_open());
        assert_eq!(client.sent(), []);
    }
}

#[test]
fn a_move_goes_to_the_machine_chosen() {
    let mut client = thread(json!({}));
    dialog_with(&mut client, options());
    // It is said before anything moves.
    assert!(client.shows("The other machine starts working on it at once, on its own accounts."));
    assert!(client.mentions("This copy becomes read-only."));
    assert!(client.shows("It runs an older version."));
    let attic = client.harness.get_by_label("Attic");
    let heard = attic.accesskit_node().description();
    assert_eq!(heard.as_deref(), Some("It runs an older version."));
    // Several can take it: nothing is chosen, and the button waits.
    client.click("Move thread");
    client.click("Attic");
    client.click("Move thread");
    assert_eq!(client.sent(), []);
    client.click("Hetzner box");
    client.click("Move to Hetzner box");
    let (key, method, payload) = sent(&mut client);
    assert_eq!(method, "threadHandoff.start");
    assert_eq!(payload, json!({"threadId": "t", "environmentId": "vps"}));
    // The thread tells the rest.
    assert!(!client.app().handoffs.dialog_open());
    assert!(client.shows("Asking the other machine\u{2026}"));
    open_menu(&mut client);
    client.click(MENU);
    assert!(!client.app().handoffs.dialog_open());
    client.press(Key::Escape);
    client.answer(&key, Ok(json!({"handoffId": "h1"})));
    assert!(!client.shows("Asking the other machine\u{2026}"));
    assert!(client.toasts().is_empty());
    list_thread(&mut client, moving("departing"));
    assert!(client.shows("Moving to Studio\u{2026}"));
    assert!(client.rest() > Duration::from_secs(1));
}

#[test]
fn a_project_is_chosen_where_the_server_cannot_tell_which() {
    let mut client = thread(json!({}));
    let mut places = options();
    let ship = json!({"environmentId": "ship", "label": "Ship"});
    let ship = testing::with(places[3].clone(), ship);
    places.as_array_mut().unwrap().push(ship);
    dialog_with(&mut client, places);
    client.click("Boat");
    assert!(client.shows("Project on Boat") && client.shows("/srv/again"));
    client.click("Move to Boat");
    assert_eq!(client.sent(), []);
    client.click("Demo again");
    client.click("Studio");
    assert!(!client.shows("Project on Boat"));
    // The project of one machine is not another's, under the same id.
    client.click("Ship");
    client.click("Move to Ship");
    assert_eq!(client.sent(), []);
    client.click("Boat");
    client.click("Move to Boat");
    let (_, _, payload) = sent(&mut client);
    assert_eq!(
        payload,
        json!({"threadId": "t", "environmentId": "boat", "projectId": "p2"})
    );

    // The only one that can take the thread is chosen first.
    let mut client = thread(json!({}));
    dialog_with(&mut client, json!([options()[2], options()[0]]));
    client.click("Move to Studio");
    let (_, _, payload) = sent(&mut client);
    assert_eq!(payload, json!({"threadId": "t", "environmentId": "studio"}));
}

/// Whoever chose it, and by its title where that is known.
#[test]
fn the_project_the_thread_goes_on_in_is_named_before_it_moves() {
    let same = "It continues there in the project that has the same repository as Demo.";
    let by_agent = "Named by the agent. Only its id is known here.";
    let mut client = thread(json!({}));
    dialog_with(&mut client, options());
    assert!(!client.shows(same));
    client.click("Studio");
    assert!(client.shows(same));
    client.click("Boat");
    assert!(!client.shows(same) && client.shows("Demo again"));

    // One that the server does not list. Another can be chosen in its place.
    let named = |machine: &str, project: &str| json!({"environmentId": machine, "label": machine, "projectId": project});
    let mut client = card_dialog(named("boat", "p9"), options());
    assert!(client.shows("Project on Boat") && client.shows(by_agent));
    let on = |client: &Client, row: &str| {
        let row = client.harness.get_by_label(row);
        row.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    assert!(on(&client, "p9") && !on(&client, "Demo again"));
    client.click("Demo again");
    assert!(on(&client, "Demo again") && !on(&client, "p9"));
    assert_eq!(started(&mut client, "Move to Boat")["projectId"], "p2");

    // One that it lists.
    let mut client = card_dialog(named("boat", "p1"), options());
    assert!(!client.shows(by_agent) && on(&client, "Demo"));
    assert_eq!(started(&mut client, "Move to Boat")["projectId"], "p1");

    // Another than the one the server found.
    let mut client = card_dialog(named("studio", "p9"), options());
    let found = "The project that has the same repository as Demo";
    assert!(client.shows("Project on Studio") && client.shows(by_agent));
    assert!(on(&client, "p9") && !on(&client, found));
    assert_eq!(started(&mut client, "Move to Studio")["projectId"], "p9");
    let mut client = card_dialog(named("studio", "p9"), options());
    client.click(found);
    assert_eq!(started(&mut client, "Move to Studio")["projectId"], "s1");
    // The same.
    let client = card_dialog(named("studio", "s1"), options());
    assert!(client.shows(same) && !client.shows(by_agent));

    // Nothing else is known there, and the agent's word is enough.
    let bare = json!([{"environmentId": "boat", "label": "Boat", "projectId": null,
        "reason": "Choose the destination project for this thread.",
        "projectSelectionRequired": true}]);
    let mut client = card_dialog(named("boat", "p9"), bare);
    assert!(client.shows("Project on Boat") && on(&client, "p9"));
    assert_eq!(started(&mut client, "Move to Boat")["projectId"], "p9");

    // A folder without Git moves without a project, whatever the agent named.
    let mut client = testing::client(KEY, SIZE, ALL);
    open_thread(
        &mut client,
        json!({}),
        &[asks_to_move(named("studio", "p9"))],
    );
    client.click("Choose machine\u{2026}");
    let (key, ..) = sent(&mut client);
    let alone = json!([{"environmentId": "studio", "label": "Studio", "projectId": null,
        "reason": null}]);
    client.answer(&key, Ok(json!({"options": alone, "scratch": true})));
    assert!(client.shows("It continues there without a project, as here."));
    client.read();
    assert_eq!(
        started(&mut client, "Move to Studio").get("projectId"),
        None
    );

    // The server says nothing of it.
    let mut client = thread(json!({}));
    dialog_with(&mut client, alone);
    assert!(client.shows("Studio did not say in which project it continues."));
}

#[test]
fn a_repository_that_the_other_machine_does_not_have_says_what_to_do() {
    let place = |reason: &str| {
        json!({"environmentId": "studio", "label": "Studio", "projectId": null, "reason": reason,
            "projectSelectionRequired": true})
    };
    for reason in [
        "Choose the destination project for this thread.",
        "No project there has this repository (git.example/a/b). Add it there first.",
    ] {
        let mut client = thread(json!({}));
        dialog_with(&mut client, json!([place(reason)]));
        assert!(!client.shows(reason), "{reason}");
        assert!(client.shows(
            "No project there is known to have this repository. Give the repository the same \
             remote address on both machines, and add it as a project there."
        ));
        client.click("Studio");
        client.click("Move thread");
        assert_eq!(client.sent(), []);
    }
}

#[test]
fn what_stays_behind_is_said_before_the_move() {
    let mut client = thread(json!({}));
    dialog_with(&mut client, options());
    assert!(client.shows("Files that Git ignores, such as .env, stay behind."));
}

#[test]
fn escape_closes_the_dialog_and_not_the_sheet_behind() {
    let mut client = testing::client(KEY, Vec2::new(700.0, 900.0), ALL);
    open_thread(&mut client, json!({}), &[]);
    client.app().sidebar_sheet_open = true;
    client.steps(2);
    client.app().open_move("t", None, None);
    client.steps(2);
    client.press(Key::Escape);
    assert!(!client.app().handoffs.dialog_open());
    assert!(client.app().sidebar_sheet_open);
    client.press(Key::Escape);
    assert!(!client.app().sidebar_sheet_open);
}

#[test]
fn a_question_that_cannot_be_answered_says_why() {
    let mut client = thread(json!({}));
    dialog_with(&mut client, json!([]));
    assert!(client.shows("This machine has no linked machines."));
    client.click("Link one in Settings");
    assert!(!client.app().handoffs.dialog_open());
    assert_eq!(client.app().settings_page, Some(CONNECTIONS_PAGE));

    let mut client = thread(json!({}));
    open_menu(&mut client);
    client.click(MENU);
    let (key, ..) = sent(&mut client);
    client.answer(&key, Err("The thread is gone."));
    assert!(client.shows("The thread is gone."));
    client.click("Try again");
    let (next, ..) = sent(&mut client);
    assert!(client.shows("Asking linked machines\u{2026}"));
    // The first answer comes again: it is not this question's.
    client.answer(&key, Ok(json!({"options": options()})));
    assert!(client.shows("Asking linked machines\u{2026}"));
    client.answer(&next, Ok(json!({"places": 1})));
    assert!(client.shows("The server's answer could not be read."));
    client.click("Try again");
    let (key, ..) = sent(&mut client);
    client.answer(&key, Err(NO_RECEIPT));
    assert!(client.shows("The server did not answer in time."));
    client.click("Try again");
    sent(&mut client);
    client.lose_connection();
    assert!(client.shows("The connection was lost."));
    client.click("Try again");
    assert_eq!(client.sent(), []);

    let mut client = thread(json!({}));
    dialog_with(&mut client, json!([{"label": "?"}, options()[0]]));
    assert!(client.shows("Studio") && client.mentions("cannot read"));
}

#[test]
fn a_dialog_closes_once_its_thread_cannot_move() {
    let mut client = thread(json!({}));
    dialog_with(&mut client, options());
    // Moved by another client meanwhile.
    list_thread(&mut client, moving("departing"));
    assert!(!client.app().handoffs.dialog_open());

    // The server stops moving threads.
    let mut client = thread(json!({}));
    dialog_with(&mut client, options());
    let policy = json!({"limits": {"linkedEnvironments": false}});
    client.app().state.config["managedPolicy"] = policy;
    client.steps(2);
    assert!(!client.app().handoffs.dialog_open());

    // Another server.
    let mut client = thread(json!({}));
    open_menu(&mut client);
    client.click(MENU);
    let (key, ..) = sent(&mut client);
    client.app().handoffs.forget_server();
    client.steps(2);
    client.answer(&key, Ok(json!({"options": options()})));
    assert!(!client.app().handoffs.dialog_open() && !client.shows("Hetzner box"));
    open_menu(&mut client);
    client.click(MENU);
    assert_ne!(sent(&mut client).0, key);
}

/// Nothing is said of a move of the last server's once its connection goes.
#[test]
fn a_move_is_forgotten_with_its_server() {
    let mut client = thread(json!({}));
    dialog_with(&mut client, options());
    client.click("Studio");
    started(&mut client, "Move to Studio");
    client.app().forget_server();
    client.lose_connection();
    assert!(client.toasts().is_empty(), "{:?}", client.toasts());
}

#[test]
fn a_move_that_starts_is_not_started_again() {
    let mut client = card_dialog(json!({}), options());
    client.click("Studio");
    client.click("Move to Studio");
    let (key, ..) = sent(&mut client);
    client.click("Choose machine\u{2026}");
    assert!(!client.app().handoffs.dialog_open());
    assert_eq!(client.sent(), []);
    client.answer(&key, Err("Its disk is full."));
    client.click("Choose machine\u{2026}");
    assert!(client.app().handoffs.dialog_open());

    // Nor is the request declined meanwhile.
    let mut client = testing::client("agent-request:", SIZE, ALL);
    open_thread(&mut client, json!({}), &[asks_to_move(json!({}))]);
    let start = What::Start("Studio".into());
    let app = client.app();
    app.send_job("start", START, "t".into(), start, json!({}));
    client.steps(2);
    client.click("Not now");
    assert_eq!(client.sent(), []);

    let mut client = thread(moving("failed"));
    client.click("Try again");
    let (key, ..) = sent(&mut client);
    client.answer(&key, Ok(json!({"options": options()})));
    started(&mut client, "Move to Studio");
    assert!(client.shows("Asking the other machine\u{2026}") && !client.shows("Try again"));
    client.app().open_move("t", None, None);
    assert!(!client.app().handoffs.dialog_open());
}

#[test]
fn a_move_tried_again_never_turns_to_another_machine() {
    let away = json!({"environmentId": "studio", "label": "Studio", "projectId": null,
        "reason": "Not answering right now."});
    for options in [json!([away, options()[1]]), json!([options()[1]])] {
        let mut client = thread(moving("failed"));
        client.click("Try again");
        let (key, ..) = sent(&mut client);
        client.answer(&key, Ok(json!({"options": options})));
        client.click("Move thread");
        assert_eq!(client.sent(), []);
        // The user may choose it.
        client.click("Hetzner box");
        assert_eq!(
            started(&mut client, "Move to Hetzner box")["environmentId"],
            "vps"
        );
    }
}

#[test]
fn a_start_that_fails_says_why() {
    let start = |client: &mut Client| {
        dialog_with(client, options());
        client.click("Studio");
        client.click("Move to Studio");
        sent(client).0
    };
    let mut client = thread(json!({}));
    let key = start(&mut client);
    client.answer(&key, Err("Its disk is full."));
    assert_eq!(client.toasts(), ["Could not move the thread to Studio"]);
    assert!(client.shows("Its disk is full."));

    let mut client = thread(json!({}));
    let key = start(&mut client);
    client.answer(&key, Err(NO_RECEIPT));
    assert_eq!(client.toasts(), ["The move to Studio may have started"]);

    let mut client = thread(json!({}));
    start(&mut client);
    client.lose_connection();
    assert_eq!(client.toasts(), ["The move to Studio may have started"]);
    assert!(!client.shows("Asking the other machine\u{2026}"));

    // The thread says that it did.
    let mut client = thread(json!({}));
    start(&mut client);
    list_thread(&mut client, moving("departing"));
    client.lose_connection();
    assert!(client.toasts().is_empty());
}

#[test]
fn a_move_that_waits_can_be_kept_back() {
    let mut client = thread(moving("pending"));
    assert!(client.shows("Moving to Studio when this turn ends"));
    assert!(client.shows("Sending a message keeps it here instead."));
    client.click("Keep it here");
    let (key, method, payload) = sent(&mut client);
    assert_eq!(method, "threadHandoff.cancel");
    assert_eq!(payload, json!({"threadId": "t"}));
    client.click("Keeping it\u{2026}");
    assert_eq!(client.sent(), []);
    client.answer(&key, Err("It left already."));
    assert_eq!(client.toasts(), ["Could not cancel the move"]);
    assert!(client.shows("Keep it here"));
    list_thread(&mut client, json!({}));
    assert!(!client.mentions("Moving to Studio"));
}

/// The server says only that the move is gone.
#[test]
fn a_move_called_off_by_a_message_says_why() {
    let at = |minute: u32| format!("2026-12-24T10:{minute:02}:00.000Z");
    let waits = || {
        let mut fields = moving("pending");
        fields["handoff"]["acceptedAt"] = json!(at(10));
        thread(fields)
    };
    let write = |client: &mut Client, role: &str, minute: u32| {
        let state = &mut client.app().state;
        let mut detail = state.detail.as_deref().expect("the thread").clone();
        let message = json!({"id": "m", "role": role, "text": "Wait", "createdAt": at(minute)});
        detail.messages.push(message);
        state.detail = Some(Arc::new(detail));
        client.steps(2);
    };
    let stays = "This thread stays here";
    let by_message = "A message sent or queued here called off its move to Studio.";
    let by_either = "Its move to Studio was called off, by a message sent or queued here or from \
                     another client.";

    let mut client = waits();
    write(&mut client, "user", 11);
    assert!(client.toasts().is_empty());
    list_thread(&mut client, json!({}));
    assert_eq!(client.toasts(), [stays]);
    assert!(client.shows(by_message));
    client.steps(5);
    assert_eq!(client.toasts().len(), 1);

    for (role, minute) in [("user", 9), ("assistant", 11)] {
        let mut client = waits();
        write(&mut client, role, minute);
        list_thread(&mut client, json!({}));
        assert!(client.shows(by_either), "{role}");
    }

    // The user's own wish, whichever of the two answers comes first.
    for thread_first in [true, false] {
        let mut client = waits();
        client.click("Keep it here");
        let (key, ..) = sent(&mut client);
        if thread_first {
            list_thread(&mut client, json!({}));
        }
        client.answer(&key, Ok(json!({})));
        list_thread(&mut client, json!({}));
        assert!(client.toasts().is_empty());
    }
    // One that was refused is not.
    let mut client = waits();
    client.click("Keep it here");
    let (key, ..) = sent(&mut client);
    client.answer(&key, Err("Not now."));
    list_thread(&mut client, json!({}));
    assert_eq!(client.toasts(), ["Could not cancel the move", stays]);

    // It goes on, or another thread is read meanwhile.
    let mut client = waits();
    list_thread(&mut client, moving("departing"));
    list_thread(&mut client, json!({}));
    let mut other = waits();
    other.app().select_thread(Some("other".into()));
    other.steps(2);
    list_thread(&mut other, json!({}));
    assert!(client.toasts().is_empty() && other.toasts().is_empty());
}

#[test]
fn a_thread_that_left_is_read_only_and_says_where_it_is() {
    let mut client = thread(moving("departed"));
    assert!(client.shows("This thread continues on Studio"));
    assert!(client.shows("This copy is read-only."));
    client.read();
    client.click("Copy address");
    let (key, method, payload) = sent(&mut client);
    assert_eq!((method, payload), ("peerLinks.list", json!({})));
    client.click("Copying\u{2026}");
    assert_eq!(client.sent(), []);
    let links = json!({"links": [{"environmentId": "vps", "label": "Hetzner box",
        "urls": ["https://vps.example"]}, {"environmentId": "studio", "label": "Studio",
        "urls": ["http://127.0.0.1:3773", "https://studio.example"]}]});
    client.answer(&key, Ok(links));
    assert_eq!(client.toasts(), ["Thread address copied"]);
    // What was put on the clipboard is what is said.
    assert!(client.shows("https://studio.example/studio/there%201"));

    client.read();
    client.click("Copy address");
    let (key, ..) = sent(&mut client);
    client.answer(&key, Ok(json!({"links": []})));
    assert_eq!(client.toasts()[1], "No address is known for Studio");

    // Not while it leaves, nor when the server does not say which thread it is there.
    let mut unsaid = moving("departed");
    unsaid["handoff"]["threadId"] = json!(null);
    for fields in [moving("departing"), unsaid] {
        assert!(!thread(fields).shows("Copy address"));
    }
}

#[test]
fn what_is_written_in_the_copy_left_behind_is_not_sent() {
    for (fields, expected) in [
        (json!({}), None),
        (moving("pending"), None),
        (moving("failed"), None),
        (moving("departing"), Some("Moving to another machine")),
        (
            moving("departed"),
            Some("This thread continues on another machine"),
        ),
    ] {
        let mut client = thread(fields.clone());
        client.app().allow_turn_starts();
        assert_eq!(client.app().move_send_block(), expected, "{fields}");
        client.type_text("Not for here");
        client.press(Key::Enter);
        client.steps(2);
        let stays = client.app().composer == "Not for here";
        assert_eq!(stays, expected.is_some(), "{fields}");
    }
}

/// Every way to give its agent something to do, beside the prompt.
#[test]
fn the_copy_left_behind_sends_nothing_by_any_path() {
    type Path = (&'static str, fn(&mut Agent));
    let paths: [Path; 5] = [
        ("a goal", |agent| answer_goal(agent, "Resume")),
        ("the end of a goal", |agent| answer_goal(agent, "Clear")),
        ("a stopped run", |agent| {
            change_detail(agent, |detail| detail.runs[0].status = "interrupted".into());
            agent.harness.state_mut().resume_thread();
        }),
        ("a held queue", |agent| {
            change_detail(agent, queue_held);
            agent.harness.state_mut().resume_thread();
        }),
        ("a command", |agent| {
            let command = command("prepared-run.retry", "t");
            agent.harness.state_mut().dispatch(command);
        }),
    ];
    for (path, take) in paths {
        // It does send where the thread is still here.
        let mut agent = finished(Some("failed"));
        take(&mut agent);
        assert_ne!(agent.turns(), [""; 0], "{path}");

        for (state, reason) in [
            ("departing", "Moving to another machine"),
            ("departed", "This thread continues on another machine"),
        ] {
            let mut agent = finished(Some(state));
            take(&mut agent);
            agent.harness.run_steps(3);
            assert_eq!(agent.turns(), [""; 0], "{path}, {state}");
            let app = agent.harness.state();
            assert_eq!(app.toasts.titles(), [reason], "{path}");
        }
    }
}

#[test]
fn a_plan_in_the_copy_left_behind_takes_no_answer() {
    for state in [None, Some("departing"), Some("departed")] {
        for (answer, button) in [("", "Implement"), ("Shorter", "Refine")] {
            let mut agent = finished(state);
            plan_ready(&mut agent);
            agent.harness.state_mut().composer = answer.into();
            agent.harness.run_steps(2);
            assert_eq!(agent.shows(button), state.is_none(), "{button}, {state:?}");
            let editor = agent.harness.state().composer_rect.expect("a composer");
            agent.click_at(editor.min + Vec2::splat(30.0));
            agent.press(Modifiers::NONE, Key::Enter);
            let left = state.is_some();
            assert_eq!(agent.turns().is_empty(), left, "{button}, {state:?}");
            if left {
                assert_eq!(agent.harness.state().composer, answer);
            }
        }
    }
}

#[test]
fn a_command_for_the_agent_that_left_fails_as_the_server_would_have_it() {
    let sent = |agent: &mut Agent| {
        let sent = agent.sent().into_iter().filter_map(|action| match action {
            Action::Dispatch(command) => command["type"].as_str().map(str::to_owned),
            _ => None,
        });
        sent.collect::<Vec<_>>()
    };
    let mut agent = finished(Some("departed"));
    let kinds = [
        "message.dispatch",
        "prepared-run.retry",
        "queue.resume",
        "queued-message.promote-to-steer",
        "queued-run.edit",
    ];
    for kind in kinds {
        agent.harness.state_mut().dispatch(command(kind, "t"));
    }
    let mut answer = command("runtime-request.respond", "t");
    answer["answers"] = json!({"q": "Yes"});
    let app = agent.harness.state_mut();
    app.dispatch_reply(answer, "asked");
    assert!(app.responding.contains("asked"));
    agent.harness.run_steps(3);
    assert_eq!(sent(&mut agent), [""; 0]);
    // The question can be answered again, or put away.
    assert!(!agent.harness.state().responding.contains("asked"));

    // What asks nothing of the agent still leaves, and so does what is for another thread.
    let mut dismissed = command("runtime-request.respond", "t");
    dismissed["decision"] = json!("cancel");
    for command in [
        dismissed,
        command("queued-run.cancel", "t"),
        command("thread.archive", "t"),
        command("message.dispatch", "other"),
    ] {
        agent.harness.state_mut().dispatch(command.clone());
        assert_eq!(sent(&mut agent), [command["type"].as_str().unwrap()]);
    }
}

#[test]
fn a_queued_message_being_edited_is_not_lost_as_its_thread_leaves() {
    let mut agent = finished(None);
    change_detail(&mut agent, queue_held);
    let ctx = agent.harness.ctx.clone();
    let queued = crate::ui::queue::QueuedRun {
        run_id: "queued".into(),
        text: "Then this".into(),
        attachments: Vec::new(),
    };
    let app = agent.harness.state_mut();
    app.begin_queued_edit(&ctx, "t", &queued);
    app.composer = "Then that".into();
    agent.harness.run_steps(2);
    // The words of the button that saves it.
    let prompt = agent.harness.state().composer_rect.expect("a composer");
    let button = prompt.right_bottom() - egui::Vec2::splat(24.0);
    agent.harness.event(egui::Event::PointerMoved(button));
    agent.harness.run_steps(8);
    agent.assert_shows("Update queued message");
    app_thread(&mut agent).handoff = Some(moving("departing")["handoff"].clone());
    agent.harness.run_steps(8);
    agent.assert_hides("Update queued message");
    agent.assert_shows("Moving to another machine");
    let app = agent.harness.state_mut();
    app.save_queued_edit(&ctx);
    assert!(app.editing_queued());
    assert_eq!(app.composer, "Then that");
    agent.harness.run_steps(2);
    let app = agent.harness.state();
    assert_eq!(app.toasts.titles(), ["Moving to another machine"]);
}

/// In the prompt of a plan too, and the button that would resume the thread is off.
#[test]
fn the_prompt_of_the_copy_left_behind_says_why_it_is_closed() {
    let closed = "This thread continues on another machine";
    let mut agent = finished(Some("departed"));
    agent.assert_shows(closed);
    change_detail(&mut agent, |detail| {
        detail.runs[0].status = "interrupted".into()
    });
    assert!(!agent.harness.state().can_resume());
    let mut agent = finished(Some("departed"));
    plan_ready(&mut agent);
    agent.assert_shows(closed);
}

#[test]
fn a_move_that_failed_is_tried_again_or_forgotten() {
    let mut client = thread(moving("failed"));
    assert!(client.shows("Could not move to Studio") && client.shows("Its disk is full."));
    client.click("Try again");
    let (key, method, _) = sent(&mut client);
    assert_eq!(method, "threadHandoff.options");
    client.answer(&key, Ok(json!({"options": options()})));
    // The same machine, unless another is chosen.
    client.click("Move to Studio");
    let (_, method, payload) = sent(&mut client);
    assert_eq!(method, "threadHandoff.start");
    assert_eq!(payload, json!({"threadId": "t", "environmentId": "studio"}));

    let mut client = thread(moving("failed"));
    // The cross after the notice's last action.
    let texts = client.texts();
    let last = texts.iter().rfind(|(text, _)| text == "Try again");
    let cross = last.expect("the action").1.right_center() + Vec2::new(22.0, 0.0);
    client.harness.event(egui::Event::PointerMoved(cross));
    client.steps(1);
    for pressed in [true, false] {
        client.harness.event(egui::Event::PointerButton {
            pos: cross,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    client.steps(3);
    let (key, method, payload) = sent(&mut client);
    assert_eq!(method, "threadHandoff.cancel");
    assert_eq!(payload, json!({"threadId": "t", "handoffId": "h1"}));
    assert!(!client.shows("Could not move to Studio"));
    client.answer(&key, Err("Refused."));
    assert!(client.toasts().is_empty() && !client.shows("Could not move to Studio"));
}

#[test]
fn a_state_this_version_does_not_know_is_told_as_it_was_sent() {
    let client = thread(moving("dreaming"));
    assert!(client.mentions("in a state Pluto does not know") && client.shows("dreaming"));
    for action in ["Keep it here", "Copy address", "Try again"] {
        assert!(!client.shows(action), "{action}");
    }
    let client = thread(json!({"handoff": {"state": "departing"}}));
    assert!(client.shows("Moving to another machine\u{2026}"));
}

#[test]
fn a_thread_moved_here_over_a_limited_link_can_be_made_a_normal_one() {
    // The server tells one by its id, which the fixture's thread does not have.
    let origin = |fields| {
        let origin = json!({"environmentId": "studio", "label": "Studio", "access": "auto"});
        crate::model::Thread {
            id: "thread:import:1".into(),
            link_origin: Some(testing::with(origin, fields)),
            ..Default::default()
        }
    };
    let mut client = thread(json!({}));
    let told = origin(json!({}));
    let notice = client.app().move_notice(&told).expect("a notice");
    let about = notice.description.as_deref().unwrap_or_default();
    assert!(about.contains("only what Studio started here"));
    // Read under the pointer where there is no room for it.
    assert_eq!(notice.tooltip, notice.description);
    let [(label, NoticeAction::Move(act))] = &notice.actions[..] else {
        panic!("one action")
    };
    assert_eq!(label, "Make it a normal thread");
    client.app().move_act(&told, act.clone());
    client.app().move_act(&told, act.clone());
    let (key, method, payload) = sent(&mut client);
    assert_eq!(method, "threadHandoff.adopt");
    assert_eq!(payload, json!({"threadId": "thread:import:1"}));
    client.answer(&key, Err(NO_RECEIPT));
    assert_eq!(client.toasts(), ["It may be a normal thread now"]);
    for fields in [json!({"adopted": true}), json!({"access": "full-access"})] {
        assert!(client.app().move_notice(&origin(fields)).is_none());
    }

    // One that may only read is told, and offered nothing.
    let mut client = testing::client(KEY, SIZE, &["orchestration:read"]);
    let notice = client.app().move_notice(&told).expect("a notice");
    assert!(notice.actions.is_empty());
}

#[test]
fn a_connection_that_may_only_read_is_told_and_changes_nothing() {
    let read = &["orchestration:read", ACCESS_READ];
    for state in ["pending", "failed"] {
        let mut client = testing::client(KEY, SIZE, read);
        open_thread(&mut client, moving(state), &[]);
        assert!(client.mentions("Studio"));
        assert!(!client.shows("Keep it here") && !client.shows("Try again"));
        // Put away here alone.
        client
            .app()
            .move_notice_dismissed("thread-move-failed:t:h1");
        client.steps(1);
        assert_eq!(client.sent(), []);
    }
    // One that may not list the linked machines cannot ask where the thread is.
    for (permissions, copies) in [(&read[..1], false), (&read[..], true)] {
        let mut client = testing::client(KEY, SIZE, permissions);
        open_thread(&mut client, moving("departed"), &[]);
        assert!(client.shows("This thread continues on Studio"));
        assert_eq!(client.shows("Copy address"), copies);
    }
    let mut client = testing::client(KEY, SIZE, read);
    open_thread(&mut client, json!({}), &[asks_to_move(json!({}))]);
    assert!(
        client.shows("Only someone who can run agents on this machine can move it or decline.")
    );
    assert!(!client.shows("Decline") && !client.shows("Choose machine\u{2026}"));
}

#[test]
fn an_agent_s_request_is_accepted_from_its_card() {
    let named = json!({"environmentId": "boat", "label": "Boat", "projectId": "p9"});
    let mut client = testing::client(KEY, SIZE, ALL);
    open_thread(&mut client, json!({}), &[asks_to_move(named)]);
    assert!(client.shows("The other machine starts working on it at once, on its own accounts."));
    client.click("Choose machine\u{2026}");
    let (key, ..) = sent(&mut client);
    client.answer(&key, Ok(json!({"options": options()})));
    client.read();
    // The machine it named, in the project it named there.
    client.click("Move to Boat");
    let (_, method, payload) = sent(&mut client);
    assert_eq!(method, "threadHandoff.start");
    assert_eq!(
        payload,
        json!({"threadId": "t", "environmentId": "boat", "projectId": "p9", "turnItemId": "i"})
    );

    // Another machine, chosen by the user: the project of the first is not said again.
    let mut client = testing::client(KEY, SIZE, ALL);
    let named = json!({"environmentId": "boat", "projectId": "p9"});
    open_thread(&mut client, json!({}), &[asks_to_move(named)]);
    client.click("Choose machine\u{2026}");
    let (key, ..) = sent(&mut client);
    client.answer(&key, Ok(json!({"options": options()})));
    client.read();
    client.click("Studio");
    client.click("Move to Studio");
    let (_, _, payload) = sent(&mut client);
    assert_eq!(
        payload,
        json!({"threadId": "t", "environmentId": "studio", "turnItemId": "i"})
    );

    // Answered by another client: the question goes.
    let mut client = testing::client(KEY, SIZE, ALL);
    open_thread(&mut client, json!({}), &[asks_to_move(json!({}))]);
    client.click("Choose machine\u{2026}");
    assert!(client.app().handoffs.dialog_open());
    let answered = json!({"handoffStatus": "declined", "status": "completed"});
    fill_thread(&mut client, &[asks_to_move(answered)]);
    assert!(!client.app().handoffs.dialog_open());
}

#[test]
fn the_keyboard_reaches_every_choice_and_nothing_behind() {
    let mut client = thread(json!({}));
    client.app().allow_turn_starts();
    client.type_text("My draft");
    dialog_with(&mut client, options());
    // The answer that moves nothing comes first.
    assert_eq!(client.focused().as_deref(), Some("Cancel"));
    // Not the machine that cannot take the thread.
    let round = ["Close", "Studio", "Hetzner box", "Boat", "Cancel"];
    assert_eq!(client.tabs(5), round);
    client.tabs(2);
    client.press(Key::Space);
    assert_eq!(client.focused().as_deref(), Some("Studio"));
    assert_eq!(client.tabs(4)[3], "Move to Studio");
    client.press(Key::Enter);
    assert_eq!(sent(&mut client).1, "threadHandoff.start");
    client.steps(3);
    assert_eq!(client.app().composer, "My draft");

    // Enter in the menu opens the dialog, and does not answer it; Escape closes it alone.
    let mut client = thread(json!({}));
    open_menu(&mut client);
    client.click(MENU);
    let (key, ..) = sent(&mut client);
    client.answer(&key, Ok(json!({"options": options()})));
    client.press(Key::Escape);
    assert!(!client.app().handoffs.dialog_open());
    assert_eq!(client.app().selected_thread_id(), Some("t"));
    assert_eq!(client.sent(), []);
}

/// For whoever wants to look at them (see `Client::picture`).
#[test]
fn the_dialog_and_the_notices_are_drawn_at_every_width() {
    for width in [360.0, 720.0, 1440.0] {
        let size = Vec2::new(width, 1000.0);
        let mut client = testing::client(KEY, size, ALL);
        open_thread(&mut client, json!({}), &[asks_to_move(json!({}))]);
        client.picture("move-card");
        client.app().open_move("t", None, None);
        client.steps(2);
        client.picture("move-loading");
        let (key, ..) = sent(&mut client);
        client.answer(&key, Ok(json!({"options": options()})));
        client.click("Boat");
        client.click("Demo");
        client.picture("move-dialog");
        for state in ["pending", "departing", "departed", "failed"] {
            let mut client = testing::client(KEY, size, ALL);
            open_thread(&mut client, moving(state), &[]);
            client.picture(&format!("move-{state}"));
        }
    }
    let mut client = thread(json!({}));
    let at = Pos2::new(700.0, 300.0);
    client.app().open_thread_menu("t", at);
    client.steps(3);
    client.picture("move-menu");
}
