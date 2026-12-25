//! A side chat whose start is cut short: the client quits, goes to another server or loses the
//! connection. Its words are found again, once, and it is never made twice.

use super::super::side_by_side::content;
use super::*;

const QUESTION: &str = "/side a long question";

fn same(one: &Value, other: &Value) -> bool {
    one["commandId"] == other["commandId"]
        && (one["type"] != "thread.fork" || one["targetThreadId"] == other["targetThreadId"])
}

/// The messages that left, by their thread and their words.
fn messages(commands: &[Value]) -> Vec<(String, String)> {
    let messages = commands
        .iter()
        .filter(|it| it["type"] == "message.dispatch");
    let part = |it: &Value, key: &str| it[key].as_str().unwrap_or_default().to_owned();
    messages
        .map(|it| (part(it, "threadId"), part(it, "text")))
        .collect()
}

/// It quits before the message leaves: the words are back in the composer they were typed in, with
/// what was typed there since, and sent again they ask for the same side chat.
#[test]
fn quitting_before_the_message_left_keeps_the_words() {
    for listed in [false, true] {
        let mut desk = desk();
        let first = fork(&mut desk, QUESTION);
        desk.app().composer = "typed since".into();
        if listed {
            desk.answer(&first, None);
        }
        let mut desk = desk.restart();
        offer(&mut desk);
        desk.select("a");
        assert_eq!(desk.app().composer, format!("typed since\n\n{QUESTION}"));
        assert_eq!(tabs(&mut desk, "a"), nowhere());
        desk.commands();
        let again = fork(&mut desk, QUESTION);
        assert!(same(&first, &again), "{again}");
        let id = made(&mut desk, &again);
        assert_eq!(
            messages(&desk.commands()),
            [(id, "a long question".to_owned())]
        );
    }
}

/// The parent is not the thread on screen: its draft has the words all the same.
#[test]
fn quitting_from_another_thread_keeps_the_words() {
    let mut desk = desk();
    let _ = fork(&mut desk, QUESTION);
    desk.select("b");
    let mut desk = desk.restart();
    assert_eq!(desk.app().composer, "");
    desk.select("a");
    assert_eq!(desk.app().composer, QUESTION);
}

/// A file goes with the words.
#[test]
fn quitting_keeps_what_was_attached() {
    let mut desk = desk();
    desk.attach("notes.txt");
    desk.app().composer_files[0].upload = Some(Ok("att".into()));
    let _ = fork(&mut desk, QUESTION);
    assert!(desk.app().composer_files.is_empty());
    let mut desk = desk.restart();
    desk.select("a");
    assert_eq!(desk.app().composer, QUESTION);
    let files = &desk.app().composer_files;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "notes.txt");
}

/// It quits once the message left. The list tells whether it arrived: the words are then in the side
/// chat, whose tab opens, and nowhere else; or they are back in the composer.
#[test]
fn quitting_once_the_message_left_finds_the_words_once() {
    for arrived in [true, false] {
        let mut desk = desk();
        let first = fork(&mut desk, QUESTION);
        let id = made(&mut desk, &first);
        assert_eq!(command(&mut desk)["type"], "message.dispatch");
        // While nobody knows, no composer has them: they could be sent twice.
        let drafts = saved(&mut desk)["drafts"].to_string();
        assert!(!drafts.contains("a long question"), "{drafts}");

        let mut desk = desk.restart();
        offer(&mut desk);
        let row = if arrived { used } else { chat };
        list(&mut desk, row(&id, "a"));
        desk.select("a");
        if arrived {
            assert_eq!(desk.app().composer, "");
            assert_eq!(tabs(&mut desk, "a"), beside(&id));
        } else {
            assert_eq!(desk.app().composer, QUESTION);
            assert_eq!(tabs(&mut desk, "a"), nowhere());
        }
        desk.commands();
        // Saved again, it is settled.
        let drafts = saved(&mut desk).to_string();
        assert_eq!(drafts.contains("a long question"), !arrived, "{drafts}");
        // The next one goes in the side chat that nobody used, else in a new one.
        let again = fork(&mut desk, "/side why?");
        assert_eq!(target(&again) == id, !arrived);
    }
}

/// Until the list is there nobody knows, and the words wait: a second stop loses nothing.
#[test]
fn a_second_stop_before_the_list_keeps_the_words() {
    let mut desk = desk();
    let first = fork(&mut desk, QUESTION);
    made(&mut desk, &first);
    let mut desk = desk.restart();
    desk.app().state = Default::default();
    desk.steps(3);
    let kept = saved(&mut desk);
    assert!(kept["sideChats"].to_string().contains("a long question"));
    let mut desk = desk.restart();
    desk.select("a");
    assert_eq!(desk.app().composer, QUESTION);
}

/// The words are on the disk before the message leaves, and as soon as the start changes: a client
/// that is killed finds them too.
#[test]
fn a_start_is_saved_as_it_goes() {
    let mut desk = desk();
    let stage = |desk: &mut Desk| {
        let app = desk.app();
        app.side_chats
            .stage()
            .map(|(chat, sent)| (chat.to_owned(), sent))
    };
    assert_eq!(stage(&mut desk), None);
    let before = desk.app().drafts_fingerprint();
    let first = fork(&mut desk, QUESTION);
    let asked = desk.app().drafts_fingerprint();
    assert_ne!(before, asked);
    assert_eq!(stage(&mut desk), Some((target(&first), false)));
    desk.answer(&first, None);
    list(&mut desk, chat(&target(&first), "a"));
    let left = desk.app().drafts_fingerprint();
    assert_ne!(asked, left);
    assert_eq!(stage(&mut desk), Some((target(&first), true)));
    let message = command(&mut desk);
    desk.answer(&message, None);
    assert_ne!(left, desk.app().drafts_fingerprint());
    assert_eq!(stage(&mut desk), None);
}

/// The step that lets the message go is on the disk before it leaves, not a moment later: a client
/// killed in between would find its words in the composer, and they could be sent twice.
#[test]
fn the_disk_knows_that_the_message_leaves() {
    let folder = std::env::temp_dir().join(format!("pluto-side-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let settings = folder.join("settings.json");
    let mut desk = desk();
    let first = fork(&mut desk, QUESTION);
    desk.answer(&first, None);
    desk.app().client_settings_path = Some(settings.clone());
    list(&mut desk, chat(&target(&first), "a"));
    assert_eq!(command(&mut desk)["type"], "message.dispatch");
    // No frame is drawn meanwhile, which would save what changed a moment ago.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let leaving = |saved: &Value| {
        let starts = saved["sideChats"].as_object();
        starts.is_some_and(|starts| starts.values().any(|start| start["sent"].is_object()))
    };
    let mut saved = Value::Null;
    while !leaving(&saved) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(10));
        saved = crate::ui::drafts::saved(Some(&settings));
    }
    desk.app().client_settings_path = None;
    desk.app().file_writer.wait_idle();
    std::fs::remove_dir_all(folder).expect("the folder goes");
    assert!(leaving(&saved), "{saved}");
}

/// After a restart, before the server takes commands, another side chat of the same thread is asked
/// for: it is refused, and the words of the first are still to be found.
#[test]
fn another_start_before_the_list_keeps_the_words() {
    let mut desk = desk();
    let first = fork(&mut desk, QUESTION);
    made(&mut desk, &first);
    let mut desk = desk.restart();
    offer(&mut desk);
    // The threads are there already.
    let interrupted = std::mem::take(&mut desk.app().drafts.interrupted);
    desk.select("a");
    let (connection, actions, events) = Connection::fake(crate::repaint(&desk.harness.ctx));
    desk.app().link.hold(connection);
    (desk.actions, desk.events) = (actions, events);
    desk.app().drafts.interrupted = interrupted;
    let nothing = crate::ui::side_chat::Opening::Nothing;
    assert!(desk.app().start_side_chat(nothing));
    desk.steps(3);
    assert!(
        desk.shows("Could not start a side chat"),
        "{:?}",
        desk.app().toasts.titles()
    );
    let kept = saved(&mut desk)["sideChats"].to_string();
    assert!(kept.contains("a long question"), "{kept}");
    desk.app().link.config(&json!({"type": "snapshot"}));
    desk.steps(3);
    assert_eq!(desk.app().composer, QUESTION);
}

/// Another server knows nothing of what was starting on the first, which has its words when the
/// client comes back to it.
#[test]
fn a_change_of_server_leaves_the_words_there() {
    const FIRST: &str = "http://127.0.0.1:1";
    const OTHER: &str = "http://127.0.0.1:2";
    let go = |desk: &mut Desk, server: &str| {
        // As the settings and the links do: the address is the next one's already.
        desk.app().shell_server = Some(desk.app().connect.server.clone());
        desk.app().connect.server = server.into();
        desk.app().forget_server();
        desk.connect();
        desk.load();
        offer(desk);
        desk.steps(3);
    };
    for left in [false, true] {
        let mut desk = desk();
        let first = fork(&mut desk, QUESTION);
        if left {
            made(&mut desk, &first);
            desk.commands();
        }
        go(&mut desk, OTHER);
        desk.open("a", json!({}));
        assert_eq!(desk.app().composer, "", "{left}");
        desk.commands();
        // A late answer, and a thread that has the same name there, start nothing.
        desk.answer(&first, None);
        list(&mut desk, chat(&target(&first), "a"));
        assert_eq!(desk.commands(), [] as [Value; 0]);
        assert_eq!(tabs(&mut desk, "a"), nowhere());
        let other = fork(&mut desk, "/side why?");
        assert!(!same(&first, &other));
        desk.answer(&other, Some("No."));
        desk.app().composer.clear();
        // Nor does what the connection takes there bring the first one's words.
        desk.drop_connection();
        assert_eq!(desk.app().composer, "", "{left}");

        go(&mut desk, FIRST);
        desk.open("a", json!({}));
        assert_eq!(desk.app().composer, QUESTION, "{left}");
        desk.commands();
        let again = fork(&mut desk, QUESTION);
        assert!(same(&first, &again), "{left}");
    }
}

/// The connection drops at each step of the start, and the same commands leave again once it is
/// back, until they are answered: the side chat is made once and has its message once. Nothing comes
/// back to the composer, where it would be sent a second time.
#[test]
fn what_the_connection_took_is_asked_for_again() {
    // Before the fork is answered.
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    desk.drop_connection();
    assert_eq!(desk.app().composer, "");
    let again = command(&mut desk);
    assert!(same(&first, &again), "{again}");
    // Lost again.
    desk.drop_connection();
    let again = command(&mut desk);
    assert!(same(&first, &again), "{again}");
    offer(&mut desk);
    let id = made(&mut desk, &again);
    // Before the message is.
    let message = command(&mut desk);
    assert_eq!(
        messages(std::slice::from_ref(&message)),
        [(id.clone(), "why?".to_owned())]
    );
    desk.drop_connection();
    assert_eq!(desk.app().composer, "");
    assert_eq!(tabs(&mut desk, "a"), nowhere());
    let again = command(&mut desk);
    assert_eq!(again, message, "it is the same message");
    desk.answer(&again, None);
    assert_eq!(desk.app().composer, "");
    assert_eq!(tabs(&mut desk, "a"), beside(&id));
    assert_eq!(desk.commands(), [] as [Value; 0]);
    // Answered, it is over.
    desk.drop_connection();
    assert_eq!(desk.commands(), [] as [Value; 0]);
}

/// While the connection is down, the composer is empty and there is no tab: that the side chat waits
/// is said, once, however many times it drops. A side chat that is there already waits for nothing.
#[test]
fn a_side_chat_that_waits_for_the_connection_says_so() {
    const WAITS: &str = "The side chat waits for the connection";
    let said = |desk: &mut Desk| {
        let toasts = desk.app().toasts.titles();
        toasts.iter().filter(|title| **title == WAITS).count()
    };
    for (asked, listed) in [
        ("/side why?", false),
        ("/side why?", true),
        ("/side ", false),
    ] {
        let mut desk = desk();
        let first = fork(&mut desk, asked);
        if listed {
            made(&mut desk, &first);
        }
        desk.receive(Event::Disconnected("gone".into()));
        assert_eq!(said(&mut desk), 1, "{asked:?}");
        assert!(desk.shows(WAITS), "{:?}", desk.texts());
        desk.connect();
        desk.steps(3);
        desk.drop_connection();
        assert_eq!(said(&mut desk), 1, "{asked:?}");
    }
    let mut desk = desk();
    let first = fork(&mut desk, "/side ");
    made(&mut desk, &first);
    desk.drop_connection();
    assert_eq!(said(&mut desk), 0);
}

/// It arrived before the connection dropped: the list has the message, and so has the server, which
/// answers as it did.
#[test]
fn a_message_that_arrived_opens_its_side_chat() {
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    let id = made(&mut desk, &first);
    let message = command(&mut desk);
    desk.receive(Event::Disconnected("gone".into()));
    desk.connect();
    list(&mut desk, used(&id, "a"));
    let again = command(&mut desk);
    assert_eq!(again, message);
    desk.answer(&again, None);
    assert_eq!(desk.app().composer, "");
    assert_eq!(tabs(&mut desk, "a"), beside(&id));
}

/// Refused at last, the words come back, and the fork goes.
#[test]
fn what_is_asked_again_can_be_refused() {
    let mut desk = desk();
    fork(&mut desk, "/side why?");
    desk.drop_connection();
    let again = command(&mut desk);
    desk.answer(&again, Some("No."));
    assert_eq!(desk.app().composer, "/side why?");

    let mut desk = super::desk();
    let first = fork(&mut desk, "/side why?");
    let id = made(&mut desk, &first);
    desk.commands();
    desk.drop_connection();
    offer(&mut desk);
    let again = command(&mut desk);
    desk.answer(&again, Some("No."));
    assert_eq!(desk.app().composer, "/side why?");
    if_unused(&command(&mut desk), &id);
}

/// The parent is deleted while the connection is down: its words make a draft of its project.
#[test]
fn a_parent_gone_with_the_connection_leaves_the_words() {
    let mut desk = desk();
    let _ = fork(&mut desk, "/side why?");
    desk.select("b");
    desk.receive(Event::Disconnected("gone".into()));
    desk.app().state.threads.retain(|thread| thread.id != "a");
    desk.connect();
    desk.steps(3);
    let again = command(&mut desk);
    desk.answer(&again, Some("The thread was not found."));
    let rows = desk.app().draft_rows(Some("p"));
    let previews: Vec<&str> = rows.iter().map(|row| row.preview.as_str()).collect();
    assert_eq!(previews, ["/side why?"]);

    // Its message was on its way.
    let mut desk = super::desk();
    let first = fork(&mut desk, "/side why?");
    made(&mut desk, &first);
    desk.commands();
    desk.select("b");
    desk.receive(Event::Disconnected("gone".into()));
    desk.app().state.threads.retain(|thread| thread.id != "a");
    desk.connect();
    desk.steps(3);
    let again = command(&mut desk);
    assert_eq!(again["type"], "message.dispatch");
    desk.answer(&again, Some("The thread was not found."));
    let rows = desk.app().draft_rows(Some("p"));
    let previews: Vec<&str> = rows.iter().map(|row| row.preview.as_str()).collect();
    assert_eq!(previews, ["/side why?"]);
}

/// The one asked for again has a conversation of its own since: the message goes in another.
#[test]
fn a_side_chat_used_meanwhile_takes_no_message() {
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    desk.drop_connection();
    offer(&mut desk);
    let again = command(&mut desk);
    assert!(same(&first, &again));
    desk.answer(&again, None);
    list(&mut desk, used(&target(&first), "a"));
    let other = command(&mut desk);
    assert_eq!(other["type"], "thread.fork");
    assert!(!same(&first, &other));
    let id = made(&mut desk, &other);
    assert_eq!(messages(&desk.commands()), [(id, "why?".to_owned())]);
}

/// The server takes more time than an answer has, the connection holding: it is asked again, and it
/// is said once.
#[test]
fn a_slow_server_is_asked_again() {
    use crate::protocol::NO_RECEIPT;
    // What the composer holds, and how many times it was said.
    let state = |desk: &mut Desk| {
        let toasts = desk.app().toasts.titles();
        let said = toasts
            .iter()
            .filter(|title| **title == "The side chat is still starting")
            .count();
        (desk.app().composer.clone(), said)
    };
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    desk.answer(&first, Some(NO_RECEIPT));
    let again = command(&mut desk);
    assert!(same(&first, &again));
    assert_eq!(state(&mut desk), (String::new(), 1));
    let id = made(&mut desk, &again);
    let message = command(&mut desk);
    desk.answer(&message, Some(NO_RECEIPT));
    let again = command(&mut desk);
    assert_eq!(again, message);
    assert_eq!(state(&mut desk), (String::new(), 1));
    desk.answer(&again, None);
    assert_eq!(tabs(&mut desk, "a"), beside(&id));
}

/// Its mode changes first: what was answered already is not sent again.
#[test]
fn a_message_goes_on_from_where_it_was() {
    let mut desk = desk();
    let app = desk.app();
    app.composer_runtime
        .insert("a".into(), "approval-required".into());
    let first = fork(&mut desk, "/side why?");
    let id = made(&mut desk, &first);
    let mode = command(&mut desk);
    assert_eq!(mode["type"], "thread.runtime-mode.set");
    desk.drop_connection();
    let again = command(&mut desk);
    assert!(same(&mode, &again), "{again}");
    desk.answer(&again, None);
    let message = command(&mut desk);
    assert_eq!(
        messages(std::slice::from_ref(&message)),
        [(id, "why?".to_owned())]
    );
    desk.drop_connection();
    assert_eq!(command(&mut desk), message);
}

/// Its tab, opened from elsewhere, is closed while the first message is on its way: it stays, since
/// the message is for it.
#[test]
fn a_side_chat_that_starts_is_not_unused() {
    let mut desk = desk();
    let app = desk.app();
    app.composer_runtime
        .insert("a".into(), "approval-required".into());
    let first = fork(&mut desk, "/side why?");
    let id = made(&mut desk, &first);
    let mode = command(&mut desk);
    desk.app().open_related_thread(&id, None);
    desk.steps(3);
    content(&mut desk, &id, json!({}));
    desk.app().close_panel_tab(0, true);
    desk.steps(2);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    desk.answer(&mode, None);
    assert_eq!(messages(&desk.commands()), [(id, "why?".to_owned())]);
}
