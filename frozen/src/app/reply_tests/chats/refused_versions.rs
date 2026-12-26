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
        Refused,
        TakenBackAtTheFork,
        TakenBack,
    }
    for (lost, why, sure) in [
        (Lost::Refused, "agent is gone", true),
        (Lost::TakenBackAtTheFork, "Back in its editor", true),
        (Lost::TakenBack, "Back in its editor", false),
    ] {
        for checks in [true, false] {
            let mut desk = editing("other words");
            desk.click("Send");
            let fork = command(&mut desk, "thread.fork");
            let version = fork["targetThreadId"].as_str().expect("a chat").to_owned();
            if matches!(lost, Lost::TakenBackAtTheFork) {
                desk.receive(Event::Disconnected("gone".into()));
                desk.click("Take back");
                desk.connect();
                desk.steps(3);
                // Neither the chat nor its message goes any more.
                assert_eq!(desk.commands(), [] as [Value; 0]);
            } else {
                desk.answer(&fork, None);
                let message = command(&mut desk, "message.dispatch");
                assert_eq!(message["threadId"], version);
                if matches!(lost, Lost::Refused) {
                    desk.answer(&message, Some("the agent is gone"));
                } else {
                    desk.receive(Event::Disconnected("gone".into()));
                    desk.click("Take back");
                    desk.connect();
                    desk.steps(3);
                    assert!(desk.commands_of("message.dispatch").is_empty());
                }
            }
            stayed(&mut desk, "other words", why);
            assert!(desk.shows("Send"), "{why}: {:?}", desk.texts());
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

/// Its message goes again by itself, the same: the version is made once, stays in the lists, and
/// opens when the server has it.
#[test]
fn a_version_whose_message_has_no_receipt_waits_and_opens() {
    for cut in [true, false] {
        let mut desk = editing("other words");
        desk.click("Send");
        let fork = command(&mut desk, "thread.fork");
        let version = fork["targetThreadId"].as_str().expect("a chat").to_owned();
        desk.answer(&fork, None);
        let message = command(&mut desk, "message.dispatch");
        if cut {
            desk.receive(Event::Disconnected("gone".into()));
            assert!(desk.shows("Waits for the server"), "{:?}", desk.texts());
            desk.picture("chat-version-waits");
            desk.connect();
            desk.steps(3);
        } else {
            desk.answer(&message, Some(NO_RECEIPT));
        }
        assert_eq!(command(&mut desk, "message.dispatch"), message, "{cut}");
        assert!(desk.shows("Waits for the server"), "{:?}", desk.texts());
        assert_eq!(desk.app().selected.as_deref(), Some("k"));
        listed(&mut desk, &version, true);
        // Nothing else is made of it meanwhile, and its editor keeps what was sent.
        desk.app().branch_message("u3", "more words");
        desk.app().edit_message("u3", "third");
        desk.app().edit_message("u2", "second");
        desk.steps(2);
        assert!(desk.commands().is_empty(), "{cut}");
        let kept = desk.app().chat_versions.editing.clone();
        assert_eq!(kept, Some(("u2".into(), "other words".into())));
        desk.answer(&message, None);
        assert_eq!(desk.app().selected.as_deref(), Some(version.as_str()));
        assert_eq!(desk.app().chat_versions.editing, None);
        assert!(desk.commands_of("thread.delete").is_empty(), "{cut}");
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

/// A fork on its way when the connection drops, or that the server is slow to make, goes again by
/// itself, the same, then its message: the version is made once.
#[test]
fn a_connection_that_drops_takes_no_text_with_it() {
    for cut in [true, false] {
        let mut desk = editing("other words");
        desk.click("Send");
        let fork = command(&mut desk, "thread.fork");
        if cut {
            desk.drop_connection();
        } else {
            desk.answer(&fork, Some(NO_RECEIPT));
        }
        assert_eq!(desk.app().toasts.titles(), [] as [&str; 0], "{cut}");
        assert!(desk.shows("Waits for the server"), "{:?}", desk.texts());
        assert!(desk.shows("other words"), "{:?}", desk.texts());
        assert_eq!(command(&mut desk, "thread.fork"), fork, "{cut}");
        desk.answer(&fork, None);
        let message = command(&mut desk, "message.dispatch");
        assert_eq!(message["threadId"], fork["targetThreadId"]);
        assert_eq!(message["text"], "other words");
        assert_eq!(desk.app().selected.as_deref(), Some("k"));
        desk.answer(&message, None);
        assert_eq!(desk.app().selected.as_deref(), message["threadId"].as_str());
        assert!(desk.commands_of("thread.fork").is_empty(), "{cut}");
    }
}

/// The version that waited comes at a time its reader does not expect: it does not take them from
/// what they write meanwhile.
#[test]
fn a_version_that_waited_leaves_its_reader_to_what_they_write() {
    for (waited, written, opens) in [
        (true, "", true),
        (true, "a next question", false),
        (false, "a next question", true),
    ] {
        let case = format!("{waited}, {written:?}");
        let mut desk = editing("other words");
        desk.click("Send");
        let fork = command(&mut desk, "thread.fork");
        let version = fork["targetThreadId"].as_str().expect("a chat").to_owned();
        if waited {
            desk.drop_connection();
        }
        desk.answer(&fork, None);
        let message = command(&mut desk, "message.dispatch");
        listed(&mut desk, &version, true);
        desk.app().composer = written.into();
        desk.steps(2);
        desk.answer(&message, None);
        assert_eq!(desk.app().chat_versions.editing, None, "{case}");
        if !opens {
            assert_eq!(desk.app().selected.as_deref(), Some("k"), "{case}");
            assert_eq!(desk.app().composer, written);
            assert!(desk.shows("The new version is ready"), "{:?}", desk.texts());
            desk.click("Open");
        }
        assert_eq!(
            desk.app().selected.as_deref(),
            Some(version.as_str()),
            "{case}"
        );
        desk.select("k");
        assert_eq!(desk.app().composer, written, "{case}");
    }
}

/// A new first question goes again by itself, as the same chat; taken back, it may be one all the
/// same, which is no chat of its own.
#[test]
fn a_new_first_question_waits_for_the_server() {
    for taken_back in [false, true] {
        let mut desk = on(talks());
        edit(&mut desk, "u1", "other words");
        desk.click("Send");
        let sent = launch(&mut desk);
        desk.receive(Event::Disconnected("gone".into()));
        assert!(desk.shows("Waits for the server"), "{:?}", desk.texts());
        if taken_back {
            desk.click("Take back");
            stayed(&mut desk, "other words", "Back in its editor");
        }
        desk.connect();
        desk.steps(3);
        let mut launched = desk.requests();
        launched.retain(|(_, method, _)| *method == "orchestration.launchThread");
        let (key, chat) = sent;
        if taken_back {
            assert_eq!(launched, []);
        } else {
            assert_eq!(launched.len(), 1);
            assert_eq!(
                (&launched[0].0, &launched[0].2["threadId"]),
                (&key, &json!(chat))
            );
            desk.receive(Event::Data(Route::Rpc(key), json!({})));
            assert_eq!(desk.app().selected.as_deref(), Some(chat.as_str()));
        }
        assert_eq!(versions_saved(&mut desk, json!({})), json!({chat: "k"}));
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
