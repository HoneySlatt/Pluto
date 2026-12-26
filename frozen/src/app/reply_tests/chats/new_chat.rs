//! A new chat's page, whatever the server has of the chats: at the start, without a chat space,
//! without a connection.

use super::*;

const PAGE: &str = "How can I help?";
/// What the page of a code thread to come reads, with or without a project.
const CODE: [&str; 4] = [
    "What should we work on?",
    "What should we build in ",
    "Add project",
    "New thread",
];

/// The server's list, with the chat space or not.
fn shell(space: bool) -> Value {
    let project = |id: &str, folder: &str| json!({"id": id, "title": id, "workspaceRoot": format!("/x/{folder}")});
    let mut projects = vec![project("p", "demo")];
    if space {
        projects.push(project("chats", "chats"));
    }
    json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1, "projects": projects,
        "threads": [row("a")]}})
}

/// The client as it starts in Chat mode, on a server that has not given its list yet.
fn started() -> Desk {
    let mut desk = Desk::new();
    let app = desk.app();
    app.select_thread(None);
    app.client_settings["plutoMode"] = json!("chat");
    app.state = Default::default();
    let config = json!({"type": "snapshot", "config": {"settings": {},
        "scratchWorkspaceRoot": "/x/scratch", "environment": {"environmentId": "e"},
        "providers": [{"instanceId": "codex", "driver": "codex", "displayName": "Codex",
            "enabled": true, "status": "ready", "models": [{"slug": "gpt", "name": "GPT"}]}]}});
    app.state.config_event(&config);
    desk.steps(3);
    desk
}

fn told(desk: &mut Desk, space: bool) {
    desk.receive(Event::Data(Route::Shell, shell(space)));
}

fn is_the_new_chats(desk: &Desk) {
    assert!(desk.shows(PAGE), "{:?}", desk.texts());
    assert!(desk.shows("New chat"), "{:?}", desk.texts());
    for code in CODE {
        assert!(!desk.shows(code), "{code}: {:?}", desk.texts());
    }
}

/// What was asked of the server to make a chat space: each command's id and folder.
fn made(desk: &mut Desk) -> Vec<(String, String)> {
    let sent = desk.sent().into_iter().filter_map(|action| match action {
        Action::Dispatch(command) => Some(command),
        Action::Request { payload, .. } => Some(payload),
        _ => None,
    });
    let text = |value: &Value| value.as_str().expect("a text").to_owned();
    sent.filter(|command| command["type"] == "project.create")
        .map(|command| (text(&command["commandId"]), text(&command["workspaceRoot"])))
        .collect()
}

/// The chat space is made by itself, once the server said that it has none; what is written
/// meanwhile leaves from there.
#[test]
fn a_start_without_a_chat_is_a_new_one() {
    let mut desk = started();
    is_the_new_chats(&desk);
    assert_eq!(made(&mut desk), [], "nothing is known of the server yet");
    told(&mut desk, false);
    is_the_new_chats(&desk);
    assert!(!desk.shows("Current checkout"), "it has no folder");
    desk.picture("chat-new-without-space");
    let asked = made(&mut desk);
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].1, "/x/chats");
    // Sent before the space is there, the text stays, and it is said.
    desk.send("Where to eat?");
    assert_eq!(desk.app().composer, "Where to eat?");
    let said = desk.app().toasts.titles().join(" ");
    assert!(said.contains("still being set up"), "{said:?}");
    assert_eq!(made(&mut desk), [], "it is on its way");
    told(&mut desk, true);
    is_the_new_chats(&desk);
    assert_eq!(desk.app().composer, "Where to eat?");
    desk.key(egui::Key::Enter, NONE);
    let requests = desk.requests().into_iter();
    let mut launches = requests.filter(|(_, method, _)| *method == "orchestration.launchThread");
    let (.., launched) = launches.next().expect("the first chat");
    assert_eq!(launched["projectId"], "chats");
    assert_eq!(launched["initialMessage"]["text"], "Where to eat?");
}

/// Refused, the space is not asked for in a loop: a message to send asks again.
#[test]
fn a_chat_space_refused_is_said_once() {
    let mut desk = started();
    told(&mut desk, false);
    let asked = made(&mut desk);
    assert_eq!(asked.len(), 1, "{asked:?}");
    let route = Route::Rpc(format!("project-mutation:{}", asked[0].0));
    desk.receive(Event::Failed(route, "read-only disk".into()));
    let said = desk.app().toasts.titles().join(" ");
    assert!(said.contains("read-only disk"), "{said:?}");
    desk.steps(20);
    assert_eq!(made(&mut desk), []);
    is_the_new_chats(&desk);
    desk.send("Where to eat?");
    assert_eq!(desk.app().composer, "Where to eat?");
    assert_eq!(made(&mut desk).len(), 1);
}

/// The connection dropped before the space was made: it is asked for once it is back.
#[test]
fn a_chat_space_lost_on_its_way_is_asked_for_again() {
    let mut desk = started();
    told(&mut desk, false);
    assert_eq!(made(&mut desk).len(), 1);
    desk.drop_connection();
    desk.steps(3);
    assert_eq!(made(&mut desk).len(), 1);
}

/// While the server is away the page stays, and what is written in it.
#[test]
fn a_new_chat_stays_one_without_a_connection() {
    let mut desk = started();
    told(&mut desk, true);
    is_the_new_chats(&desk);
    assert_eq!(made(&mut desk), []);
    desk.receive(Event::Disconnected("gone".into()));
    desk.steps(3);
    is_the_new_chats(&desk);
    desk.send("Where to eat?");
    desk.steps(3);
    assert_eq!(desk.app().composer, "Where to eat?");
    is_the_new_chats(&desk);
    // So it is where there was no space yet.
    let mut desk = started();
    told(&mut desk, false);
    desk.receive(Event::Disconnected("gone".into()));
    desk.steps(3);
    is_the_new_chats(&desk);
    desk.send("Where to eat?");
    assert_eq!(desk.app().composer, "Where to eat?");
}

/// A chat just started opens before the server lists it: nothing says to add a project meanwhile.
#[test]
fn a_chat_not_listed_yet_is_no_code_page() {
    let mut desk = started();
    told(&mut desk, true);
    desk.app().select_thread(Some("just-made".into()));
    desk.steps(3);
    for code in CODE {
        assert!(!desk.shows(code), "{code}: {:?}", desk.texts());
    }
}

/// In Code mode the page is as ever, and nothing is made.
#[test]
fn code_mode_makes_no_chat_space() {
    let mut desk = started();
    desk.app().client_settings["plutoMode"] = json!("code");
    told(&mut desk, false);
    assert!(desk.shows("What should we build in "), "{:?}", desk.texts());
    assert_eq!(made(&mut desk), []);
}

/// What was learnt of a server's chats is not another's: its file of versions would be written over
/// with those of the last one.
#[test]
fn another_server_has_its_own_versions() {
    let mut desk = chats(vec![titled("k", "chats", "Kitchen")]);
    desk.app().forget_server();
    desk.connect();
    list(&mut desk, vec![titled("k", "chats", "Kitchen")], &[]);
    desk.steps(3);
    let mut asked = desk.requests().into_iter().map(|(key, ..)| key);
    assert!(asked.any(|key| key == VERSIONS));
}
