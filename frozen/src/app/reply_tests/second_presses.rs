//! A request that has just come under the hand takes no press meant for the one before it: neither
//! the second click of a double click, nor a key that is still held.

use std::time::Duration;

use egui_kittest::kittest::{NodeT, Queryable};

use super::side_by_side::{child, content, list};
use super::*;

const NOTHING: [Value; 0] = [];

/// The approval `id` of `thread` stands as `status` says; `order` is its place among the others.
fn approval(thread: &str, id: &str, order: u32, status: &str) -> [(&'static str, Value); 2] {
    [
        (
            "turn-item.updated",
            json!({"id": format!("i-{id}"), "threadId": thread, "type": "approval_request",
                "ordinal": order, "status": "waiting", "startedAt": AT, "updatedAt": AT,
                "requestId": id, "requestKind": "command", "prompt": format!("make {id}")}),
        ),
        (
            "runtime-request.updated",
            json!({"id": id, "kind": "command", "status": status, "createdAt": AT,
                "responseCapability": {"type": "live"}}),
        ),
    ]
}

fn stands(desk: &mut Desk, thread: &str, id: &str, order: u32, status: &str) {
    for (kind, payload) in approval(thread, id, order, status) {
        desk.update_of(thread, kind, payload);
    }
}

/// Two approvals wait in the thread `a`, and the first was read.
fn two_wait() -> Desk {
    let mut desk = Desk::by_steps_of(0.05);
    stands(&mut desk, "a", "r1", 1, "pending");
    stands(&mut desk, "a", "r2", 2, "pending");
    desk.read();
    desk.sent();
    desk
}

/// The first one ended, wherever it was answered: the other takes its place.
fn first_ends(desk: &mut Desk) {
    desk.update(
        "runtime-request.updated",
        json!({"id": "r1", "kind": "command", "status": "resolved", "createdAt": AT,
            "responseCapability": {"type": "live"}}),
    );
}

/// The answers that left since the last call, whatever they answer. The change of a setting is one.
fn answers(desk: &mut Desk) -> Vec<Value> {
    const OTHERS: [&str; 2] = ["server.updateSettings", "threadHandoff.cancel"];
    let answer = |action| match action {
        Action::Dispatch(command) => Some(command),
        Action::Request {
            method, payload, ..
        } if method.ends_with(".answerRequest") || OTHERS.contains(&method) => Some(payload),
        _ => None,
    };
    desk.sent().into_iter().filter_map(answer).collect()
}

/// `press` does nothing on what just came, now or later, and answers it once it was there to be
/// read. The answer that left then.
fn waits_to_be_read(desk: &mut Desk, about: &str, press: fn(&mut Desk)) -> Value {
    desk.sent();
    press(desk);
    assert_eq!(answers(desk), NOTHING, "{about}: answered unread");
    desk.read();
    assert_eq!(answers(desk), NOTHING, "{about}: the press was kept");
    press(desk);
    let mut sent = answers(desk);
    assert_eq!(sent.len(), 1, "{about}: {sent:?} {:?}", desk.texts());
    sent.remove(0)
}

fn press(desk: &mut Desk, key: egui::Key, pressed: bool, repeat: bool) {
    desk.harness.event(egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat,
        modifiers: NONE,
    });
    desk.steps(1);
}

fn pointer(desk: &mut Desk, pos: egui::Pos2, pressed: bool) {
    desk.harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: NONE,
    });
    desk.steps(1);
}

fn place_of(desk: &Desk, label: &str) -> egui::Pos2 {
    let texts = desk.texts();
    let found = texts.iter().rev().find(|(text, _)| text == label);
    let found = found.unwrap_or_else(|| panic!("no {label}: {texts:?}"));
    found.1.center()
}

/// Types "1", and lets go of the key.
fn first_digit(desk: &mut Desk) {
    desk.type_digit(1);
    press(desk, egui::Key::Num1, false, false);
}

/// The keyboard goes to the button that a screen reader names `label`.
fn focus(desk: &mut Desk, label: &str) {
    desk.harness.get_by_label(label).focus();
    desk.steps(2);
}

/// Two approvals wait. The second click of a double click on the first must not answer the other.
#[test]
fn a_double_click_answers_one_approval() {
    let mut desk = Desk::by_steps_of(0.05);
    let wait = |desk: &mut Desk, n: u32, request: &str, command: &str| {
        desk.update(
            "turn-item.updated",
            json!({"id": format!("i{n}"), "threadId": "a", "type": "approval_request",
                "ordinal": n, "status": "waiting", "startedAt": AT, "updatedAt": AT,
                "requestId": request, "requestKind": "command", "prompt": command}),
        );
        desk.update(
            "runtime-request.updated",
            json!({"id": request, "kind": "command", "status": "pending", "createdAt": AT,
                "responseCapability": {"type": "live"}}),
        );
    };
    wait(&mut desk, 1, "r1", "make");
    wait(&mut desk, 2, "r2", "rm -rf build");
    desk.steps(12);
    let texts = desk.texts();
    let approve = texts.iter().rev().find(|(text, _)| text == "Approve");
    let at = approve.expect("the button").1.center();
    desk.commands();
    desk.click_at(at);
    assert_eq!(desk.commands().len(), 1);
    desk.update(
        "runtime-request.updated",
        json!({"id": "r1", "kind": "command", "status": "resolved", "createdAt": AT,
            "responseCapability": {"type": "live"}}),
    );
    desk.click_at(at);
    assert_eq!(desk.commands(), NOTHING);
    // Nor is the press kept for later. Once read, the other one is answered as the first was.
    desk.steps(12);
    assert_eq!(desk.commands(), NOTHING);
    desk.click_at(at);
    let sent = desk.commands();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["requestId"], "r2");
}

/// The place may be taken with nothing pressed here.
#[test]
fn an_approval_waits_whatever_brought_it() {
    type Way = fn(&mut Desk);
    let ways: [(&str, &str, Way); 5] = [
        ("it came alone", "r1", |desk| {
            stands(desk, "a", "r1", 1, "pending");
        }),
        ("the one before was answered on the phone", "r2", |desk| {
            stands(desk, "a", "r1", 1, "pending");
            stands(desk, "a", "r2", 2, "pending");
            desk.read();
            first_ends(desk);
        }),
        ("another comes before it", "r1", |desk| {
            stands(desk, "a", "r1", 1, "pending");
            stands(desk, "a", "r2", 2, "pending");
            first_ends(desk);
            desk.read();
            stands(desk, "a", "r1", 1, "pending");
        }),
        ("another thread opens", "r2", |desk| {
            stands(desk, "a", "r1", 1, "pending");
            desk.read();
            let mut waits = approval("b", "r2", 1, "pending").map(|(_, payload)| payload);
            let fields = json!({"turnItems": [waits[0].take()],
                "runtimeRequests": [waits[1].take()]});
            desk.open("b", fields);
        }),
        ("the same thread opens again", "r1", |desk| {
            stands(desk, "a", "r1", 1, "pending");
            desk.select("b");
            desk.read();
            desk.app().select_thread(Some("a".into()));
            desk.steps(2);
        }),
    ];
    for (way, id, brings) in ways {
        let mut desk = Desk::by_steps_of(0.05);
        brings(&mut desk);
        let sent = waits_to_be_read(&mut desk, way, |desk| desk.click("Approve"));
        assert_eq!(sent["requestId"], id, "{way}");
    }
}

/// Held down, a key goes on pressing the button that has the keyboard: the other approval's, once
/// it has come.
#[test]
fn a_key_held_answers_one_approval() {
    for key in [egui::Key::Enter, egui::Key::Space] {
        let mut desk = two_wait();
        focus(&mut desk, "Approve");
        press(&mut desk, key, true, false);
        let sent = answers(&mut desk);
        assert_eq!(sent.len(), 1, "{key:?}");
        assert_eq!(sent[0]["requestId"], "r1");
        first_ends(&mut desk);
        for _ in 0..20 {
            press(&mut desk, key, true, true);
        }
        assert_eq!(answers(&mut desk), NOTHING, "{key:?} was held");
        press(&mut desk, key, false, false);
        desk.steps(1);
        // The button kept the keyboard meanwhile.
        press(&mut desk, key, true, false);
        let sent = answers(&mut desk);
        assert_eq!(sent.len(), 1, "{key:?}");
        assert_eq!(sent[0]["requestId"], "r2");
    }
}

/// The button was pressed on the first approval and let go once the other had been there for a
/// while.
#[test]
fn a_press_that_began_on_another_approval_answers_nothing() {
    let mut desk = two_wait();
    let at = place_of(&desk, "Approve");
    desk.harness.event(egui::Event::PointerMoved(at));
    desk.steps(1);
    pointer(&mut desk, at, true);
    first_ends(&mut desk);
    desk.steps(9);
    pointer(&mut desk, at, false);
    desk.steps(2);
    assert_eq!(answers(&mut desk), NOTHING);
    desk.click_at(at);
    assert_eq!(answers(&mut desk)[0]["requestId"], "r2");
}

/// The menu stays open over the approval that takes the place, or opens on a second click.
#[test]
fn the_menu_of_an_approval_waits_too() {
    let more = "Always allow this session";
    let mut desk = two_wait();
    // The threads of the sidebar have menus of this name too.
    let line = place_of(&desk, "Approve").y;
    let menus = desk.harness.query_all_by_label("More options");
    let mut menus = menus.map(|node| node.rect().center());
    let at = menus
        .find(|at| (at.y - line).abs() < 1.0)
        .expect("the menu");
    drop(menus);
    desk.click_at(at);
    assert!(desk.shows(more));
    first_ends(&mut desk);
    let sent = waits_to_be_read(&mut desk, "in the menu", |desk| {
        desk.click("Always allow this session");
    });
    assert_eq!(sent["requestId"], "r2");

    let mut desk = two_wait();
    first_ends(&mut desk);
    desk.click_at(at);
    desk.read();
    assert!(!desk.shows(more), "it opened on an approval unread");
    desk.click_at(at);
    assert!(desk.shows(more));
}

/// The next question of one request comes where the last one was: its choices, the button that goes
/// on, and the digits.
#[test]
fn the_next_question_takes_no_press_meant_for_the_last() {
    let question = |id: &str, first: &str| {
        json!({"id": id, "header": id, "question": format!("Which {id}?"), "multiSelect": true,
            "required": false, "allowCustomAnswer": false,
            "options": [{"label": first}, {"label": "None of them"}]})
    };
    let asked = |desk: &mut Desk| {
        desk.update(
            "turn-item.updated",
            json!({"id": "i", "threadId": "a", "type": "user_input_request", "ordinal": 1,
                "status": "waiting", "startedAt": AT, "updatedAt": AT, "requestId": "r",
                "questions": [question("test", "Unit"), question("branch", "main")]}),
        );
        desk.question_is("pending");
    };
    type Press = fn(&mut Desk);
    let presses: [(&str, Press, Press); 2] = [
        (
            "a click",
            |desk| desk.click("Unit"),
            |desk| desk.click("main"),
        ),
        ("a digit", first_digit, first_digit),
    ];
    for (about, first, second) in presses {
        let mut desk = Desk::by_steps_of(0.05);
        asked(&mut desk);
        // Kept, the first of the two would be undone by the second.
        first(&mut desk);
        desk.read();
        first(&mut desk);
        let next = place_of(&desk, "Next");
        desk.click_at(next);
        assert!(desk.shows("Which branch?"), "{:?}", desk.texts());
        // The second click of a double click on "Next", then a choice of the question that came.
        desk.click_at(next);
        assert_eq!(answers(&mut desk), NOTHING, "{about}: sent unread");
        second(&mut desk);
        desk.read();
        desk.click("Submit");
        let sent = answers(&mut desk);
        assert_eq!(sent.len(), 1, "{about}: {:?}", desk.texts());
        let expected = json!({"test": ["Unit"]});
        assert_eq!(sent[0]["answers"], expected, "{about}");
    }
}

/// A picked option goes to the next question by itself, maybe in the frame that lets go of "Next".
#[test]
fn next_let_go_as_the_question_changes_sends_nothing() {
    let question = |id: &str, required: bool| {
        json!({"id": id, "header": id, "question": format!("Which {id}?"), "required": required,
            "options": [{"label": format!("{id} one")}, {"label": format!("{id} two")}]})
    };
    let mut desk = Desk::by_steps_of(0.05);
    desk.update(
        "turn-item.updated",
        json!({"id": "i", "threadId": "a", "type": "user_input_request", "ordinal": 1,
            "status": "waiting", "startedAt": AT, "updatedAt": AT, "requestId": "r",
            "questions": [question("test", true), question("branch", false)]}),
    );
    desk.question_is("pending");
    desk.read();
    desk.click("test one");
    let next = place_of(&desk, "Next");
    desk.harness.event(egui::Event::PointerMoved(next));
    pointer(&mut desk, next, true);
    assert!(desk.shows("Which test?"), "the pick went on too soon");
    desk.sent();
    // Past the 200 ms that a pick waits, by the machine's clock.
    std::thread::sleep(Duration::from_millis(220));
    pointer(&mut desk, next, false);
    assert_eq!(answers(&mut desk), NOTHING, "sent with a question unseen");
    desk.steps(1);
    assert!(desk.shows("Which branch?"), "{:?}", desk.texts());
    desk.read();
    desk.click("Submit");
    assert_eq!(
        answers(&mut desk)[0]["answers"],
        json!({"test": "test one"})
    );
}

/// Whether a screen reader is told that `name` takes no press.
fn is_said_disabled(desk: &Desk, name: &str) -> bool {
    let control = desk.harness.get_by_label(name);
    control.accesskit_node().is_disabled()
}

#[test]
fn a_screen_reader_is_told_what_waits() {
    let mut desk = Desk::by_steps_of(0.05);
    stands(&mut desk, "a", "r1", 1, "pending");
    for waits in [true, false] {
        assert_eq!(is_said_disabled(&desk, "Approve"), waits);
        desk.read();
    }
    let mut desk = Desk::by_steps_of(0.05);
    let mut asked = name();
    asked["options"] = json!([{"label": "Ada"}, {"label": "Grace"}]);
    asked["required"] = json!(false);
    desk.ask(asked);
    for waits in [true, false] {
        for name in ["Ada", "Grace", "Submit"] {
            assert_eq!(is_said_disabled(&desk, name), waits, "{name}");
        }
        desk.read();
    }
}

/// What is written stays in its field, and goes with the next Enter.
#[test]
fn enter_answers_nothing_that_just_came() {
    let mut desk = Desk::by_steps_of(0.05);
    desk.app().composer = "Use pnpm".into();
    desk.click_composer();
    stands(&mut desk, "a", "r1", 1, "pending");
    let enter: fn(&mut Desk) = |desk| desk.key(egui::Key::Enter, NONE);
    let sent = waits_to_be_read(&mut desk, "a message over an approval", enter);
    assert_eq!(sent["decision"], "decline");

    // A second approval comes behind the one that was read: a message would decline both.
    let mut desk = Desk::by_steps_of(0.05);
    stands(&mut desk, "a", "r1", 1, "pending");
    desk.app().composer = "Use pnpm".into();
    desk.click_composer();
    desk.read();
    stands(&mut desk, "a", "r2", 2, "pending");
    waits_to_be_read(&mut desk, "a message over two approvals", enter);

    let mut desk = Desk::by_steps_of(0.05);
    desk.click_composer();
    let mut asked = name();
    asked["required"] = json!(false);
    desk.ask(asked);
    desk.click_composer();
    desk.question_is("resolved");
    desk.question_is("pending");
    let sent = waits_to_be_read(&mut desk, "a question", enter);
    assert_eq!(sent["requestId"], "r");
}

/// A plan is ready in the thread `a`, whose agent has just ended its turn.
fn plan_is_ready() -> Desk {
    let mut desk = Desk::by_steps_of(0.05);
    desk.app().client_settings["planModeEnabled"] = json!(true);
    let mut planning = row("a");
    let fields = json!({"interactionMode": "plan", "latestRunId": "r1", "status": "completed"});
    let fields = fields.as_object().expect("fields").clone();
    planning.as_object_mut().expect("a row").extend(fields);
    list(&mut desk, planning);
    let run = json!({"id": "r1", "threadId": "a", "ordinal": 1, "status": "completed",
        "requestedAt": AT, "completedAt": AT});
    let plan = json!({"id": "plan", "runId": "r1", "nodeId": "n", "status": "active",
        "kind": "proposed_plan", "steps": [], "markdown": "# Plan\n\nRead it."});
    desk.open("a", json!({"runs": [run], "plans": [plan]}));
    assert!(desk.shows("Plan ready"), "{:?}", desk.texts());
    desk
}

#[test]
fn a_plan_that_just_came_is_not_carried_out() {
    type Press = fn(&mut Desk);
    let presses: [(&str, Press); 2] = [
        ("Implement", |desk| desk.click("Implement")),
        ("Enter", |desk| desk.key(egui::Key::Enter, NONE)),
    ];
    for (about, press) in presses {
        let mut desk = plan_is_ready();
        desk.sent();
        press(&mut desk);
        assert_eq!(answers(&mut desk), NOTHING, "{about}");
        desk.read();
        desk.click_composer();
        press(&mut desk);
        assert!(!answers(&mut desk).is_empty(), "{about}");
    }
}

/// What an agent asks in the timeline, by the field that says how it stands.
fn card(id: &str, order: u32, kind: &str, status: &str) -> Value {
    let mut item = json!({"id": id, "threadId": "a", "type": kind, "ordinal": order,
        "status": "waiting", "startedAt": AT, "updatedAt": AT});
    let fields = match kind {
        "secret_request" => json!({"label": format!("Key of {id}"), "secretStatus": status}),
        "link_request" => json!({"url": "https://studio.example:3773/x", "reason": "Deploy",
            "requestedAccess": "auto", "linkStatus": status}),
        "handoff_request" => json!({"label": "Studio", "projectId": "demo",
            "continuationPrompt": "Go on", "handoffStatus": status}),
        _ => json!({"feedbackStatus": status, "preview": {"summary": "It is slow"}}),
    };
    let fields = fields.as_object().expect("fields").clone();
    item.as_object_mut().expect("an item").extend(fields);
    item
}

const CARDS: [(&str, &str); 3] = [
    ("secret_request", "Decline"),
    ("link_request", "Decline"),
    ("feedback_request", "Don't send"),
];

#[test]
fn a_card_that_just_came_takes_no_press() {
    for (kind, _) in CARDS {
        let mut desk = Desk::by_steps_of(0.05);
        desk.update("turn-item.updated", card("i1", 1, kind, "pending"));
        let press: fn(&mut Desk) = match kind {
            "feedback_request" => |desk| desk.click("Send"),
            _ => |desk| desk.click("Decline"),
        };
        let sent = waits_to_be_read(&mut desk, kind, press);
        assert_eq!(sent["turnItemId"], "i1", "{kind}");
    }
}

/// One of them ends elsewhere: the others move under the pointer.
#[test]
fn the_cards_that_move_wait() {
    for (kind, decline) in CARDS {
        let mut desk = Desk::by_steps_of(0.05);
        for (id, order) in [("i1", 1), ("i2", 2)] {
            desk.update("turn-item.updated", card(id, order, kind, "pending"));
        }
        desk.read();
        desk.click(decline);
        let sent = answers(&mut desk);
        assert_eq!(sent.len(), 1, "{kind}");
        let (ended, left) = match sent[0]["turnItemId"].as_str() {
            Some("i1") => (("i1", 1), "i2"),
            _ => (("i2", 2), "i1"),
        };
        desk.update(
            "turn-item.updated",
            card(ended.0, ended.1, kind, "declined"),
        );
        let press: fn(&mut Desk) = match decline {
            "Decline" => |desk| desk.click("Decline"),
            _ => |desk| desk.click("Don't send"),
        };
        let sent = waits_to_be_read(&mut desk, kind, press);
        assert_eq!(sent["turnItemId"], left, "{kind}");
    }
}

/// The server may write a card's row again as it was, at a new hour: there is nothing new to read.
#[test]
fn a_card_written_again_as_it_was_waits_no_more() {
    let kinds = CARDS.into_iter().chain([("handoff_request", "Not now")]);
    for (kind, decline) in kinds {
        let mut desk = Desk::by_steps_of(0.05);
        let mut asked = card("i1", 1, kind, "pending");
        desk.update("turn-item.updated", asked.clone());
        desk.read();
        asked["updatedAt"] = json!("2026-12-24T10:00:01.000Z");
        desk.update("turn-item.updated", asked.clone());
        desk.click(decline);
        assert_eq!(answers(&mut desk).len(), 1, "{kind}: read already");

        // Other words under the same id are another request.
        let mut desk = Desk::by_steps_of(0.05);
        desk.update("turn-item.updated", asked.clone());
        desk.read();
        match kind {
            "secret_request" => asked["label"] = json!("Another key"),
            "link_request" => asked["requestedAccess"] = json!("full"),
            "handoff_request" => asked["projectId"] = json!("another"),
            _ => asked["preview"]["summary"] = json!("It is slow, and more"),
        }
        desk.update("turn-item.updated", asked);
        desk.click(decline);
        assert_eq!(answers(&mut desk), NOTHING, "{kind}: other words");
    }
}

/// A notice that an MCP server needs a sign-in can turn the server off, or be silenced.
#[test]
fn a_notice_that_just_came_changes_no_setting() {
    let notice = |server: &str, order: u32| {
        json!({"id": format!("n-{server}"), "threadId": "a", "type": "system_notice",
            "ordinal": order, "status": "completed", "startedAt": AT, "updatedAt": AT,
            "providerThreadId": "pt", "level": "warning",
            "message": format!("{server} needs a sign-in."), "mcpSignIn": {"server": server}})
    };
    let given = json!({"files": {"enabled": true}, "mail": {"enabled": true}});
    type Press = fn(&mut Desk);
    let refusals: [(Value, &str, Press); 2] = [
        (json!({}), "Turn off", |desk| desk.click("Turn off")),
        (given, "Don't ask again", |desk| {
            desk.click("Don't ask again")
        }),
    ];
    for (servers, label, press) in refusals {
        let mut desk = Desk::by_steps_of(0.05);
        desk.app().state.config["settings"] = json!({"mcpServers": servers,
            "disabledAgentMcpServers": [], "dismissedMcpSignIns": []});
        desk.update("turn-item.updated", notice("files", 1));
        desk.sent();
        desk.click(label);
        assert_eq!(answers(&mut desk), NOTHING, "{label}: files, unread");
        assert!(is_said_disabled(&desk, label));
        desk.read();
        assert!(!is_said_disabled(&desk, label));
        // The one that comes under it is the last drawn.
        desk.update("turn-item.updated", notice("mail", 2));
        let sent = waits_to_be_read(&mut desk, label, press).to_string();
        assert!(sent.contains("mail") && !sent.contains("files"), "{sent}");
    }
}

/// The notice over the composer comes, and changes what it offers, by itself.
#[test]
fn a_notice_that_just_came_sends_nothing() {
    let mut desk = Desk::by_steps_of(0.05);
    let mut thread = row("a");
    thread["goal"] = json!({"status": "paused", "objective": "Ship it"});
    list(&mut desk, thread.clone());
    desk.sent();
    desk.click("Clear");
    assert_eq!(answers(&mut desk), NOTHING);
    assert!(is_said_disabled(&desk, "Clear"));
    desk.read();
    assert!(!is_said_disabled(&desk, "Clear"));
    thread["goal"]["status"] = json!("active");
    list(&mut desk, thread);
    let sent = waits_to_be_read(&mut desk, "the goal", |desk| desk.click("Clear"));
    assert_eq!(sent["text"], "/goal clear");
}

/// The last one covers those before.
#[test]
fn a_toast_that_just_came_does_nothing() {
    use crate::ui::toasts::{Action as Button, Kind, Toast};
    let mut desk = Desk::by_steps_of(0.05);
    for project in ["p", "q"] {
        desk.read();
        let remove = Button::Clone {
            project: project.into(),
            action: "remove",
        };
        let mut toast = Toast::new(Kind::Error, "Failed to clone");
        toast.action = Some(("Remove project".into(), remove));
        desk.app().toasts.add(toast);
        desk.steps(1);
    }
    let removed = |desk: &mut Desk| {
        desk.click("Remove project");
        let requests = desk.requests().into_iter();
        let removed = requests.filter(|(_, method, _)| *method == "projects.mutate");
        let projects = removed.map(|(_, _, command)| command["projectId"].clone());
        projects.collect::<Vec<_>>()
    };
    assert!(is_said_disabled(&desk, "Remove project"));
    assert_eq!(removed(&mut desk), NOTHING, "nobody read it");
    desk.read();
    assert_eq!(removed(&mut desk), ["q"]);
    // The one before it comes back to the front, under the pointer.
    assert_eq!(removed(&mut desk), NOTHING, "the other one");
    desk.read();
    assert_eq!(removed(&mut desk), ["p"]);
}

/// Enter in a card's field sends what was typed. Ignored, it leaves the text and the keyboard there.
#[test]
fn a_secret_waits_for_enter_as_for_a_click() {
    let mut desk = Desk::by_steps_of(0.05);
    let secret = card("i1", 1, "secret_request", "pending");
    desk.update("turn-item.updated", secret);
    desk.read();
    desk.click("Paste the secret");
    desk.harness.event(egui::Event::Text("s3cret".into()));
    desk.steps(2);
    let report = card("i2", 2, "feedback_request", "pending");
    desk.update("turn-item.updated", report);
    let sent = waits_to_be_read(&mut desk, "Enter", |desk| {
        desk.key(egui::Key::Enter, NONE);
    });
    assert_eq!(sent["turnItemId"], "i1");
}

/// The panel has its own request, and its own wait.
#[test]
fn a_thread_beside_waits_by_itself() {
    let mut chat = child("s", "a");
    chat["lineage"] = json!({"parentThreadId": "a", "relationshipToParent": "fork",
        "rootThreadId": "a", "sideChat": true});
    for (about, thread) in [("a subagent", child("s", "a")), ("a side chat", chat)] {
        let mut desk = Desk::by_steps_of(0.05);
        stands(&mut desk, "a", "main", 1, "pending");
        list(&mut desk, thread.clone());
        let mut other = thread;
        (other["id"], other["title"]) = (json!("t"), json!("The other one"));
        list(&mut desk, other);
        // The main thread's button is on the left, the panel's on the right.
        let approve = |desk: &Desk, right: bool| {
            let places = desk.texts().into_iter();
            let places = places.filter(|(text, _)| text == "Approve");
            let mut places: Vec<_> = places.map(|(_, rect)| rect.center()).collect();
            places.sort_by(|a, b| a.x.total_cmp(&b.x));
            let place = if right {
                places.pop()
            } else {
                places.first().copied()
            };
            place.expect("the button")
        };
        desk.app().open_related_thread("s", None);
        desk.steps(3);
        content(&mut desk, "s", json!({}));
        stands(&mut desk, "s", "r1", 1, "pending");
        stands(&mut desk, "s", "r2", 2, "pending");
        desk.read();
        desk.sent();
        let at = approve(&desk, true);
        desk.click_at(at);
        assert_eq!(answers(&mut desk)[0]["requestId"], "r1", "{about}");
        let ended = approval("s", "r1", 1, "resolved");
        for (kind, payload) in ended {
            desk.update_of("s", kind, payload);
        }
        desk.click_at(at);
        assert_eq!(answers(&mut desk), NOTHING, "{about}");
        // The main thread's was read all that time.
        let main = approve(&desk, false);
        desk.click_at(main);
        assert_eq!(answers(&mut desk)[0]["requestId"], "main", "{about}");
        desk.read();
        desk.click_at(at);
        assert_eq!(answers(&mut desk)[0]["requestId"], "r2", "{about}");

        // Another thread takes the panel.
        let mut waits = approval("t", "r3", 1, "pending").map(|(_, payload)| payload);
        desk.app().open_related_thread("t", None);
        desk.steps(1);
        let fields = json!({"turnItems": [waits[0].take()], "runtimeRequests": [waits[1].take()]});
        content(&mut desk, "t", fields);
        desk.sent();
        let at = approve(&desk, true);
        desk.click_at(at);
        assert_eq!(answers(&mut desk), NOTHING, "{about}: another thread");
        desk.read();
        desk.click_at(at);
        assert_eq!(answers(&mut desk)[0]["requestId"], "r3", "{about}");
    }
}

/// A request that was read takes a press at once, however it is drawn again.
#[test]
fn a_request_that_was_read_waits_no_more() {
    type Way = fn(&mut Desk);
    let ways: [(&str, Way); 4] = [
        ("resized", |desk| {
            desk.harness.set_size(egui::vec2(900.0, 700.0));
            desk.steps(2);
        }),
        ("scrolled", |desk| {
            let at = egui::pos2(800.0, 300.0);
            desk.harness.event(egui::Event::PointerMoved(at));
            desk.harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 300.0),
                modifiers: NONE,
                phase: egui::TouchPhase::Move,
            });
            desk.steps(2);
        }),
        ("written under", |desk| {
            let text = json!({"id": "said", "threadId": "a", "type": "assistant_message",
                "ordinal": 9, "status": "completed", "startedAt": AT, "updatedAt": AT,
                "text": "A line more."});
            desk.update("turn-item.updated", text);
        }),
        ("left at rest", |desk| {
            // Nothing is drawn for a minute.
            let time = desk.harness.ctx.input(|i| i.time);
            desk.harness.input_mut().time = Some(time + 60.0);
            desk.steps(1);
        }),
    ];
    for (way, happens) in ways {
        let mut desk = two_wait();
        happens(&mut desk);
        let at = place_of(&desk, "Approve");
        desk.harness.event(egui::Event::PointerMoved(at));
        desk.steps(1);
        pointer(&mut desk, at, true);
        pointer(&mut desk, at, false);
        assert_eq!(answers(&mut desk).len(), 1, "{way}");

        // So does a card, out of sight for a while.
        let mut desk = Desk::by_steps_of(0.05);
        let secret = card("i1", 1, "secret_request", "pending");
        desk.update("turn-item.updated", secret);
        desk.read();
        desk.sent();
        happens(&mut desk);
        desk.click("Decline");
        assert_eq!(answers(&mut desk).len(), 1, "a card, {way}");
    }
}

/// When the window draws from now on, in seconds, for `seconds`. The clock goes straight to each
/// frame that the client asks for, as eframe's loop does.
fn frames(desk: &mut Desk, seconds: f64) -> Vec<f64> {
    let ctx = desk.harness.ctx.clone();
    let mut frame = eframe::Frame::_new_kittest();
    let start = ctx.input(|i| i.time);
    let mut wait = desk.harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    let mut drawn = Vec::new();
    loop {
        let last = drawn.last().copied().unwrap_or_default();
        // A frame takes the time of one on a 240 Hz screen.
        let next = last
            + wait
                .min(Duration::from_secs(3600))
                .as_secs_f64()
                .max(1.0 / 240.0);
        if next > seconds {
            return drawn;
        }
        drawn.push(next);
        let input = egui::RawInput {
            screen_rect: Some(ctx.content_rect()),
            time: Some(start + next),
            predicted_dt: 1.0 / 240.0,
            focused: true,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            eframe::App::ui(desk.harness.state_mut(), ui, &mut frame)
        });
        output.textures_delta.clear();
        wait = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    }
}

/// The wait costs the one frame that ends it.
#[test]
fn a_wait_draws_one_frame() {
    let mut desk = two_wait();
    desk.harness.event(egui::Event::PointerGone);
    // The drafts are saved a moment after the last change.
    desk.steps(20);
    assert_eq!(frames(&mut desk, 3.0), [] as [f64; 0], "nothing waits");
    first_ends(&mut desk);
    // Three frames were drawn since: the request came with the first.
    let drawn = frames(&mut desk, 3.0);
    let [end] = drawn[..] else {
        panic!("one frame ends the wait: {drawn:?}");
    };
    assert!((end - 0.5).abs() < 0.02, "it ends after 0.6 s: {end}");
    assert!(desk.shows("make r2"));
}
