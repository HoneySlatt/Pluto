//! What is typed or pasted in a terminal reaches its program whole and in order, or the terminal
//! says that it did not. The server takes 65,536 characters a write, as JavaScript counts them.

use super::side_by_side::drop_and_come_back;
use super::*;

const LIMIT: usize = 65_536;

/// The thread `a` with its terminal open, which has the keyboard.
fn with_a_terminal() -> Desk {
    let mut desk = Desk::new();
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    attach(&mut desk, "");
    desk.sent();
    desk
}

/// The program starts, and wrote `history`.
fn attach(desk: &mut Desk, history: &str) {
    let streams = desk.sent().into_iter().find_map(|action| match action {
        Action::Stream {
            key,
            method: "terminal.attach",
            ..
        } => Some(key),
        _ => None,
    });
    let key = streams.expect("the terminal is attached");
    let snapshot = json!({"type": "snapshot",
        "snapshot": {"history": history, "status": "running"}});
    desk.receive(Event::Data(Route::Rpc(key), snapshot));
}

/// The writes that left since the last look: their key and what they hold.
fn writes(desk: &mut Desk) -> Vec<(String, Value)> {
    let sent = desk.requests().into_iter();
    let writes = sent.filter(|(_, method, _)| *method == "terminal.write");
    writes.map(|(key, _, payload)| (key, payload)).collect()
}

fn paste(desk: &mut Desk, text: &str) {
    desk.harness.event(egui::Event::Paste(text.into()));
    desk.steps(2);
}

fn type_in(desk: &mut Desk, text: &str) {
    desk.harness.event(egui::Event::Text(text.into()));
    desk.steps(2);
}

fn took(desk: &mut Desk, key: &str) {
    desk.receive(Event::Data(Route::Rpc(key.into()), Value::Null));
}

fn refused(desk: &mut Desk, key: &str, why: &str) {
    desk.receive(Event::Failed(Route::Rpc(key.into()), why.into()));
}

fn text(write: &(String, Value)) -> &str {
    write.1["data"].as_str().expect("text")
}

/// Takes every write until none comes; what the program was given, in order.
fn take_all(desk: &mut Desk) -> Vec<Value> {
    let mut given = Vec::new();
    loop {
        let sent = writes(desk);
        if sent.is_empty() {
            return given;
        }
        for (key, payload) in sent {
            given.push(payload);
            took(desk, &key);
        }
    }
}

fn joined(given: &[Value]) -> String {
    let texts = given
        .iter()
        .map(|write| write["data"].as_str().expect("text"));
    texts.collect()
}

/// Each piece fits, none cuts a character in two, and each waits for the one before it.
#[test]
fn a_long_paste_arrives_whole_and_in_order() {
    let mut desk = with_a_terminal();
    // A character of two units stands across the first limit.
    let long = format!("{}\u{1F600}{}", "a".repeat(LIMIT - 1), "b".repeat(LIMIT));
    paste(&mut desk, &long);
    let first = writes(&mut desk);
    assert_eq!(first.len(), 1, "one piece a round trip");
    assert_eq!(text(&first[0]), "a".repeat(LIMIT - 1));
    // Typed meanwhile, it waits behind the paste.
    type_in(&mut desk, "!");
    assert!(writes(&mut desk).is_empty());
    took(&mut desk, &first[0].0);
    let mut given = vec![first[0].1.clone()];
    given.extend(take_all(&mut desk));
    assert_eq!(joined(&given).len(), long.len() + 1);
    assert!(joined(&given) == format!("{long}!"), "in another order");
    for write in &given {
        let units = write["data"].as_str().expect("text").encode_utf16().count();
        assert!(units <= LIMIT, "{units}");
    }
    let phases: Vec<&Value> = given.iter().map(|write| &write["plainWrite"]).collect();
    assert_eq!(
        phases,
        [
            &json!("start"),
            &json!("continue"),
            &json!("end"),
            &Value::Null
        ]
    );
}

/// A key typed goes at once: it waits for no answer.
#[test]
fn keys_wait_for_no_answer() {
    let mut desk = with_a_terminal();
    for letter in ["l", "s"] {
        type_in(&mut desk, letter);
        let sent = writes(&mut desk);
        assert_eq!(sent.len(), 1);
        assert_eq!(text(&sent[0]), letter);
        assert!(sent[0].1.get("plainWrite").is_none(), "{:?}", sent[0]);
    }
}

#[test]
fn a_refused_write_is_said_in_the_terminal() {
    let mut desk = with_a_terminal();
    type_in(&mut desk, "ls");
    let sent = writes(&mut desk);
    let why = "Terminal is not running for thread: a, terminal: term-1";
    refused(&mut desk, &sent[0].0, why);
    let texts = desk.texts();
    assert!(desk.shows(why), "{texts:?}");
    // Until its program takes something again.
    type_in(&mut desk, "ls");
    let sent = writes(&mut desk);
    took(&mut desk, &sent[0].0);
    assert!(!desk.shows(why));
}

/// The rest of the paste would be typed after a hole.
#[test]
fn a_paste_refused_in_the_middle_stops_and_says_so() {
    let mut desk = with_a_terminal();
    paste(&mut desk, &"0123456789abcdef".repeat(10_000));
    let first = writes(&mut desk);
    took(&mut desk, &first[0].0);
    let second = writes(&mut desk);
    assert_eq!(second.len(), 1, "the next piece");
    refused(&mut desk, &second[0].0, "The disk is full.");
    let texts = desk.texts();
    assert!(desk.shows("The disk is full."), "{texts:?}");
    let after = joined(&take_all(&mut desk));
    assert_eq!(after, "", "the rest was sent");
}

/// The program asked for pastes between brackets: a paste that stops is closed, or what is typed
/// next would be taken for more of it.
#[test]
fn an_interrupted_paste_is_closed() {
    let mut desk = Desk::new();
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    attach(&mut desk, "\u{1b}[?2004h");
    desk.sent();
    paste(&mut desk, &"0123456789abcdef".repeat(10_000));
    let first = writes(&mut desk);
    assert!(
        text(&first[0]).starts_with("\u{1b}[200~"),
        "a bracketed paste"
    );
    assert_eq!(first[0].1["bracketedPaste"], "start");
    // Ctrl+C goes past the paste, and ends it.
    let ctrl = egui::Modifiers {
        ctrl: true,
        command: true,
        ..NONE
    };
    desk.harness.key_press_modifiers(ctrl, egui::Key::C);
    desk.steps(2);
    let interrupt = writes(&mut desk);
    assert_eq!(interrupt.len(), 1, "{interrupt:?}");
    assert_eq!(text(&interrupt[0]), "\u{3}");
    took(&mut desk, &interrupt[0].0);
    took(&mut desk, &first[0].0);
    let close = writes(&mut desk);
    assert_eq!(close.len(), 1);
    assert_eq!(text(&close[0]), "\u{1b}[201~");
    assert_eq!(close[0].1["bracketedPaste"], "abort");
    took(&mut desk, &close[0].0);
    assert!(writes(&mut desk).is_empty());
}

/// The drawer is hidden in the middle: its program goes on, and so does the paste.
#[test]
fn a_paste_goes_on_when_its_terminal_is_hidden() {
    let mut desk = with_a_terminal();
    let long = "0123456789abcdef".repeat(10_000);
    paste(&mut desk, &long);
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    let given = joined(&take_all(&mut desk));
    assert_eq!(given.len(), long.len());
}

/// Another thread is opened in the middle: the paste stops, and its terminal says so.
#[test]
fn a_paste_stops_when_its_thread_is_left() {
    let mut desk = with_a_terminal();
    paste(&mut desk, &"0123456789abcdef".repeat(10_000));
    let first = writes(&mut desk);
    desk.select("b");
    took(&mut desk, &first[0].0);
    assert_eq!(joined(&take_all(&mut desk)), "");
    desk.select("a");
    let texts = desk.texts();
    assert!(desk.shows("The paste stopped"), "{texts:?}");
}

/// Closed for good, its terminal takes nothing any more.
#[test]
fn a_paste_ends_with_its_terminal() {
    let mut desk = with_a_terminal();
    paste(&mut desk, &"0123456789abcdef".repeat(10_000));
    let first = writes(&mut desk);
    let id = first[0].1["terminalId"].as_str().expect("an id").to_owned();
    desk.app()
        .close_confirmed_terminals(&json!({"threadId": "a", "terminalIds": [id],
        "drawer": true}));
    desk.steps(3);
    desk.sent();
    took(&mut desk, &first[0].0);
    assert!(writes(&mut desk).is_empty());
}

#[test]
fn a_paste_lost_with_the_connection_is_said_and_blocks_nothing() {
    let mut desk = with_a_terminal();
    paste(&mut desk, &"0123456789abcdef".repeat(10_000));
    drop_and_come_back(&mut desk);
    let texts = desk.texts();
    assert!(desk.shows("The connection dropped"), "{texts:?}");
    desk.sent();
    type_in(&mut desk, "x");
    assert_eq!(joined(&take_all(&mut desk)), "x");
}

/// Two project actions started before their terminal is ready both run.
#[test]
fn commands_queued_before_the_terminal_starts_are_all_typed() {
    let mut desk = Desk::new();
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    let id = desk.app().drawers["a"].active.clone();
    desk.app().queue_terminal_input("a", &id, "make\r".into());
    desk.app()
        .queue_terminal_input("a", &id, "make test\r".into());
    desk.steps(1);
    attach(&mut desk, "");
    assert_eq!(joined(&take_all(&mut desk)), "make\rmake test\r");
}

/// T3's `terminalLaunchContext`: what is started to be stopped when the thread settles runs in a
/// terminal of its own, which the server knows by its mark.
#[test]
fn an_action_that_stops_on_settle_has_a_marked_terminal_of_its_own() {
    let mut desk = with_a_terminal();
    let attached = |desk: &mut Desk| -> Vec<Value> {
        desk.steps(3);
        let streams = desk.sent().into_iter().filter_map(|action| match action {
            Action::Stream {
                method: "terminal.attach",
                payload,
                ..
            } => Some(payload),
            _ => None,
        });
        streams.collect()
    };
    let action = |id: &str, more: Value| {
        let mut action = json!({"id": id, "name": id, "command": id, "icon": "play",
            "runOnWorktreeCreate": false});
        action
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        action
    };
    let first = desk.app().drawers["a"].active.clone();
    let serve = action("serve", json!({"stopOnSettle": true}));
    desk.app().run_project_script("p", &serve);
    let marked = attached(&mut desk);
    assert_eq!(marked.len(), 1, "a terminal of its own: {marked:?}");
    assert_eq!(marked[0]["stopOnSettle"], true);
    assert_ne!(marked[0]["terminalId"], first.as_str());
    // One without the mark is not stopped with it.
    desk.app()
        .run_project_script("p", &action("test", json!({})));
    let plain = attached(&mut desk);
    let active = desk.app().drawers["a"].active.clone();
    assert_ne!(
        marked[0]["terminalId"],
        active.as_str(),
        "it would be stopped too"
    );
    assert!(
        plain.iter().all(|sent| sent.get("stopOnSettle").is_none()),
        "{plain:?}"
    );
    // In a thread that had none, it is the only one.
    desk.select("b");
    desk.app().run_project_script("p", &serve);
    let marked = attached(&mut desk);
    assert_eq!(marked.len(), 1, "{marked:?}");
    assert_eq!(marked[0]["stopOnSettle"], true);
    assert_eq!(desk.app().drawers["b"].groups.len(), 1);
}
