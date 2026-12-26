//! A new version of a message that the server does not take, or not yet: its reader stays in the
//! chat, with the text they edited, and is told why.

use super::again::{ask_again, forked, on, talks};
use super::*;
use crate::protocol::NO_RECEIPT;

/// The chat `k`, whose second question is being edited to `text`.
fn editing(text: &str) -> Desk {
    let mut desk = on(talks());
    edit(&mut desk, "u2", text);
    desk
}

pub(super) fn edit(desk: &mut Desk, message: &str, text: &str) {
    desk.app().chat_versions.editing = Some((message.into(), text.into()));
    desk.steps(2);
}

/// The reader is where they were, with what they wrote, and was told `why`.
fn stayed(desk: &mut Desk, text: &str, why: &str) {
    assert_eq!(desk.app().selected.as_deref(), Some("k"), "{why}");
    let kept = desk.app().chat_versions.editing.clone();
    assert_eq!(kept.map(|(_, text)| text).as_deref(), Some(text), "{why}");
    assert!(desk.shows(text), "{why}: {:?}", desk.texts());
    let said = desk.app().toasts.titles().join(" ");
    assert!(said.contains(why), "{said:?} does not say {why:?}");
    desk.app().toasts = Default::default();
}

/// The one command of this kind that left.
pub(super) fn command(desk: &mut Desk, kind: &str) -> Value {
    let mut commands = desk.commands_of(kind);
    assert_eq!(commands.len(), 1, "{kind}: {commands:?}");
    commands.remove(0)
}

/// The key of the request that starts a chat, and that chat.
fn launch(desk: &mut Desk) -> (String, String) {
    let requests = desk.requests().into_iter();
    let mut launches = requests.filter(|(_, method, _)| *method == "orchestration.launchThread");
    let (key, _, payload) = launches.next().expect("a new chat");
    let chat = payload["threadId"].as_str().expect("its id").to_owned();
    (key, chat)
}

/// The server lists the chat `k` and its version `id`, made of its first run. `checks` when it can
/// tell an empty chat from another as it deletes one.
fn listed(desk: &mut Desk, id: &str, checks: bool) {
    let mut version = titled(id, "chats", "Kitchen");
    version["forkedFrom"] = json!({"type": "run", "threadId": "k", "runId": "r1"});
    list(desk, vec![titled("k", "chats", "Kitchen"), version], &[]);
    desk.app().state.config["environment"]["capabilities"]["sideChats"] = json!(checks);
    desk.steps(3);
}

#[test]
fn without_a_server_nothing_leaves_and_the_text_stays() {
    for message in ["u1", "u2"] {
        let mut desk = on(talks());
        desk.receive(Event::Disconnected("gone".into()));
        desk.app().toasts = Default::default();
        edit(&mut desk, message, "other words");
        desk.click("Send");
        stayed(&mut desk, "other words", "Not connected");
        // Nor when an answer is asked again as it was.
        desk.app().chat_versions.editing = None;
        desk.steps(2);
        ask_again(&mut desk, "second answer");
        assert_eq!(desk.app().selected.as_deref(), Some("k"));
        // Nothing of it leaves later by itself.
        desk.connect();
        desk.steps(5);
        let sent = desk.sent().into_iter();
        let left: Vec<String> = sent
            .filter_map(|action| match action {
                Action::Dispatch(command) => Some(command.to_string()),
                Action::Request { method, .. } if method != "projects.readFile" => {
                    Some(method.to_owned())
                }
                _ => None,
            })
            .collect();
        assert_eq!(left, Vec::<String>::new());
    }
}

#[test]
fn a_fork_refused_leaves_the_reader_in_the_chat() {
    let mut desk = editing("other words");
    desk.click("Send");
    let fork = command(&mut desk, "thread.fork");
    // On its way, it is not sent twice, nor changed.
    assert!(desk.shows("Sending…"), "{:?}", desk.texts());
    desk.picture("chat-version-leaves");
    desk.click("Sending…");
    desk.app().branch_message("u3", "more words");
    assert!(desk.commands().is_empty());
    desk.answer(&fork, Some("no such run"));
    stayed(&mut desk, "other words", "no such run");
    assert!(desk.commands_of("message.dispatch").is_empty());
    // It can be tried again.
    desk.click("Send");
    let (_, message) = forked(&mut desk);
    assert_eq!(message["text"], "other words");
    assert_ne!(desk.app().selected.as_deref(), Some("k"));
    assert_eq!(desk.app().chat_versions.editing, None);
}

/// A fork made without its message would show the chat cut short: it is deleted once it is listed.
/// Where the message may have arrived, only a server that checks is asked to.
#[test]
fn a_version_without_its_message_does_not_stay() {
    enum Lost {
        Message(&'static str),
        Connection { forked: bool },
    }
    for (lost, why, sure) in [
        (Lost::Message("the agent is gone"), "agent is gone", true),
        (Lost::Message(NO_RECEIPT), "No receipt received", false),
        (
            Lost::Connection { forked: false },
            "The connection dropped",
            true,
        ),
        (
            Lost::Connection { forked: true },
            "The connection dropped",
            false,
        ),
    ] {
        for checks in [true, false] {
            let mut desk = editing("other words");
            desk.click("Send");
            let fork = command(&mut desk, "thread.fork");
            let version = fork["targetThreadId"].as_str().expect("a chat").to_owned();
            if !matches!(lost, Lost::Connection { forked: false }) {
                desk.answer(&fork, None);
                let message = command(&mut desk, "message.dispatch");
                assert_eq!(message["threadId"], version);
                if let Lost::Message(error) = &lost {
                    desk.answer(&message, Some(error));
                }
            }
            if let Lost::Connection { .. } = lost {
                desk.drop_connection();
            }
            stayed(&mut desk, "other words", why);
            assert!(desk.commands_of("thread.delete").is_empty(), "{why}");
            listed(&mut desk, &version, checks);
            let deleted: Vec<(Value, Value)> = desk
                .commands_of("thread.delete")
                .into_iter()
                .map(|it| (it["threadId"].clone(), it["onlyIfUnused"].clone()))
                .collect();
            let wanted = match (checks, sure) {
                (true, _) => vec![(json!(version), json!(true))],
                (false, true) => vec![(json!(version), Value::Null)],
                (false, false) => vec![],
            };
            assert_eq!(deleted, wanted, "{why}, {checks}");
            assert_eq!(desk.app().selected.as_deref(), Some("k"));
        }
    }
}

#[test]
fn a_new_first_question_refused_leaves_the_reader_in_the_chat() {
    let mut desk = on(talks());
    edit(&mut desk, "u1", "other words");
    desk.click("Send");
    let (key, chat) = launch(&mut desk);
    assert_eq!(desk.app().selected.as_deref(), Some("k"));
    desk.receive(Event::Failed(Route::Rpc(key), "no agent".into()));
    stayed(&mut desk, "other words", "no agent");
    let requests = desk.requests();
    assert!(requests.is_empty(), "{requests:?}");
    // Tried again, the file of the versions does not name the chat that never was.
    desk.click("Send");
    let (key, other) = launch(&mut desk);
    assert_ne!(other, chat);
    desk.receive(Event::Data(Route::Rpc(key), json!({})));
    assert_eq!(versions_saved(&mut desk, json!({})), json!({other: "k"}));
}

/// Whatever was on its way when the connection dropped, the reader has their text, and can go on.
#[test]
fn a_connection_that_drops_takes_no_text_with_it() {
    for step in ["fork", "launch"] {
        let mut desk = on(talks());
        let message = if step == "launch" { "u1" } else { "u2" };
        edit(&mut desk, message, "other words");
        desk.click("Send");
        let started = (step == "launch").then(|| launch(&mut desk).1);
        assert!(started.is_some() || !desk.sent().is_empty());
        desk.drop_connection();
        stayed(&mut desk, "other words", "The connection dropped");
        desk.steps(1);
        if let Some(chat) = started {
            // The server may have made it: it is no chat of its own.
            assert_eq!(versions_saved(&mut desk, json!({})), json!({chat: "k"}));
        }
        desk.sent();
        // The fork, if it was made, has no message.
        desk.click("Send");
        let sent = desk.sent().into_iter();
        let turn = |action: &Action| match action {
            Action::Dispatch(command) => command["type"] == "thread.fork",
            Action::Request { method, .. } => *method == "orchestration.launchThread",
            _ => false,
        };
        assert_eq!(sent.filter(turn).count(), 1, "{step}");
    }
}

/// The reader who went elsewhere meanwhile stays there.
#[test]
fn a_version_does_not_call_its_reader_back() {
    let mut desk = editing("other words");
    desk.click("Send");
    let fork = command(&mut desk, "thread.fork");
    desk.answer(&fork, None);
    let message = command(&mut desk, "message.dispatch");
    desk.select("a");
    desk.answer(&message, None);
    assert_eq!(desk.app().selected.as_deref(), Some("a"));
    assert_eq!(desk.app().chat_versions.editing, None);
}

/// The versions' file, asked for as the connection dropped, is read once it is back: until then no
/// first question can be asked again.
#[test]
fn the_versions_are_read_once_the_connection_is_back() {
    let mut desk = chats(vec![titled("k", "chats", "Kitchen")]);
    desk.app().chat_versions = Default::default();
    let reads = |desk: &mut Desk| {
        let asked = desk.requests().into_iter();
        asked.filter(|(key, ..)| key == VERSIONS).count()
    };
    desk.steps(2);
    assert_eq!(reads(&mut desk), 1);
    desk.drop_connection();
    desk.steps(2);
    assert_eq!(reads(&mut desk), 1);
}
