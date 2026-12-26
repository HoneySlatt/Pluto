//! Any answer of a chat asked again, as a new version: a fork at the run before its question, or a
//! new chat for a first question.

use super::*;

const NAME: &str = "Regenerate";

/// The chat `k`, whose three answers are to `u1`, `u2` and `u3`.
pub(super) fn talks() -> Vec<Value> {
    vec![
        said("k", "r1", "u1", "first question"),
        said("k", "r1", "a1", "first answer"),
        said("k", "r2", "u2", "second question"),
        said("k", "r2", "a2", "second answer"),
        said("k", "r3", "u3", "third question"),
        said("k", "r3", "a3", "third answer"),
    ]
}

/// The window on the chat `k`, which holds these messages.
pub(super) fn on(messages: Vec<Value>) -> Desk {
    let mut desk = chats(vec![titled("k", "chats", "Kitchen")]);
    desk.select("k");
    content(&mut desk, "k", talk("k", messages));
    desk.steps(3);
    desk.sent();
    desk
}

/// Where the button of the answer that reads `answer` is, once the pointer is over it.
fn button(desk: &mut Desk, answer: &str) -> Option<egui::Pos2> {
    let texts = desk.texts();
    let row = texts.iter().find(|(text, _)| text == answer);
    let row = row.unwrap_or_else(|| panic!("{answer:?} is not shown: {texts:?}"));
    let over = row.1.center();
    desk.harness.event(egui::Event::PointerMoved(over));
    desk.steps(2);
    let nodes = desk.harness.query_all_by_label(NAME);
    let places: Vec<egui::Pos2> = nodes.map(|node| node.rect().center()).collect();
    assert!(places.len() <= 1, "{places:?}");
    places.first().copied()
}

pub(super) fn ask_again(desk: &mut Desk, answer: &str) {
    let at = button(desk, answer).unwrap_or_else(|| panic!("{answer:?} cannot be asked again"));
    desk.click_at(at);
}

/// The fork that left, and the message that follows it once the server made it. The chat it comes
/// from stays open until the server has the message too.
pub(super) fn forked(desk: &mut Desk) -> (Value, Value) {
    let from = desk.app().selected.clone();
    let mut forks = desk.commands_of("thread.fork");
    assert_eq!(forks.len(), 1, "{forks:?}");
    let fork = forks.remove(0);
    desk.answer(&fork, None);
    let mut messages = desk.commands_of("message.dispatch");
    assert_eq!(messages.len(), 1, "{messages:?}");
    let message = messages.remove(0);
    assert_eq!(desk.app().selected, from);
    desk.answer(&message, None);
    (fork, message)
}

/// The run that `answer`'s new version starts after, and the question it asks.
fn asks(desk: &mut Desk, answer: &str) -> (String, String) {
    ask_again(desk, answer);
    let (fork, message) = forked(desk);
    let text = |value: &Value| value.as_str().expect("a text").to_owned();
    (text(&fork["sourcePoint"]["runId"]), text(&message["text"]))
}

/// The chat as it was stays: another thread goes on, with the question's files and context.
#[test]
fn an_older_answer_is_asked_again_as_a_new_version() {
    let mut messages = talks();
    let file = json!({"type": "file", "id": "f", "name": "menu.pdf", "mimeType": "application/pdf",
        "sizeBytes": 9});
    let context = json!({"references": [], "records": []});
    messages[2]["attachments"] = json!([file]);
    messages[2]["context"] = context.clone();
    let mut desk = on(messages);
    ask_again(&mut desk, "second answer");
    let (fork, message) = forked(&mut desk);
    assert_eq!(fork["sourceThreadId"], "k");
    assert_eq!(fork["sourcePoint"], json!({"type": "run", "runId": "r1"}));
    assert_eq!(fork["title"], "Kitchen");
    let version = fork["targetThreadId"].as_str().expect("a thread");
    assert_ne!(version, "k");
    assert_eq!(message["threadId"], version);
    assert_eq!(message["text"], "second question");
    assert_eq!(message["attachments"], json!([file]));
    assert_eq!(message["context"], context);
    assert_eq!(desk.app().selected.as_deref(), Some(version));
}

/// A question that is a file alone, without a word.
#[test]
fn an_answer_to_a_file_alone_is_asked_again() {
    let mut messages = talks();
    let file = json!({"type": "file", "id": "f", "name": "menu.pdf", "mimeType": "application/pdf",
        "sizeBytes": 9});
    messages[2]["text"] = json!("");
    messages[2]["attachments"] = json!([file]);
    let mut desk = on(messages);
    ask_again(&mut desk, "second answer");
    let (_, message) = forked(&mut desk);
    assert_eq!(message["text"], "");
    assert_eq!(message["attachments"], json!([file]));
}

/// Three versions of the second question, gone between from any of them.
#[test]
fn the_versions_of_an_older_answer_are_gone_between() {
    let made = |id: &str, at: &str| {
        let mut chat = titled(id, "chats", "Kitchen");
        chat["createdAt"] = json!(at);
        chat
    };
    let version = |id: &str, at: &str| {
        let mut version = made(id, at);
        version["forkedFrom"] = json!({"type": "run", "threadId": "k", "runId": "r1"});
        version
    };
    let mut desk = chats(vec![
        made("k", "2026-12-23T10:00:00Z"),
        version("v", "2026-12-24T10:00:00Z"),
        version("w", "2026-12-25T10:00:00Z"),
    ]);
    let show = |desk: &mut Desk, id: &str| {
        desk.select(id);
        let mut shown = talk(id, talks()[..4].to_vec());
        for inherited in 0..2 {
            shown["visibleTurnItems"][inherited]["sourceThreadId"] = json!("k");
        }
        content(desk, id, shown);
        desk.steps(2);
    };
    show(&mut desk, "v");
    assert!(button(&mut desk, "second answer").is_some());
    assert!(desk.shows("2/3"), "{:?}", desk.texts());
    for (arrow, opened, place) in [
        ("Previous version", "k", "1/3"),
        ("Next version", "v", "2/3"),
        ("Next version", "w", "3/3"),
    ] {
        let at = desk.harness.get_by_label(arrow).rect().center();
        desk.click_at(at);
        assert_eq!(desk.app().selected.as_deref(), Some(opened));
        show(&mut desk, opened);
        assert!(desk.shows(place), "{place}: {:?}", desk.texts());
    }
    // An answer that this version shares with the chat it was made from.
    assert_eq!(asked_first(&mut desk, "first answer"), "first question");
    show(&mut desk, "w");
    assert_eq!(
        asks(&mut desk, "second answer"),
        ("r1".into(), "second question".into())
    );
}

/// Asks the first answer again; the question of the chat this starts.
fn asked_first(desk: &mut Desk, answer: &str) -> String {
    ask_again(desk, answer);
    let requests = desk.requests();
    let launches = "orchestration.launchThread";
    let launch = requests.iter().find(|(_, method, _)| *method == launches);
    let (key, _, launched) = launch.unwrap_or_else(|| panic!("no new chat in {requests:?}"));
    desk.receive(Event::Data(Route::Rpc(key.clone()), json!({})));
    let version = launched["threadId"].as_str().expect("a thread");
    let saved = versions_saved(desk, json!({"other": "first"}));
    assert_eq!(saved, json!({"other": "first", version: "k"}));
    let text = launched["initialMessage"]["text"].as_str();
    text.expect("a question").to_owned()
}

/// No run comes before a first question: its versions are chats of their own.
#[test]
fn the_first_answer_is_asked_again_in_a_new_chat() {
    let mut desk = on(talks());
    assert_eq!(asked_first(&mut desk, "first answer"), "first question");
    assert_ne!(desk.app().selected.as_deref(), Some("k"));
}

/// The buttons are under the last answer of a run, and ask what started the run: neither what was
/// said to the agent as it worked, nor an answer whose question is gone.
#[test]
fn an_answer_asks_what_started_its_run() {
    let mut messages = talks();
    messages.splice(
        3..4,
        [
            said("k", "r2", "a2", "on my way"),
            said("k", "r2", "s2", "and quickly"),
            said("k", "r2", "b2", "second answer"),
        ],
    );
    let mut desk = on(messages);
    assert_eq!(
        asks(&mut desk, "second answer"),
        ("r1".into(), "second question".into())
    );

    // The question was withdrawn, or the run started by itself.
    let mut messages = talks();
    messages.remove(2);
    let mut desk = on(messages.clone());
    assert_eq!(button(&mut desk, "second answer"), None);
    assert!(button(&mut desk, "first answer").is_some());
    messages.insert(3, said("k", "r2", "s2", "and quickly"));
    messages.insert(4, said("k", "r2", "b2", "at once"));
    let mut desk = on(messages);
    assert_eq!(button(&mut desk, "at once"), None);

    // What answered an agent's question shows with the question, and is no message to branch at.
    let mut messages = talks();
    messages[2]["messageId"] = json!("async-answer:q");
    let mut desk = on(messages);
    assert_eq!(button(&mut desk, "second answer"), None);
}

/// Something that an older run left behind is not the run before the question.
#[test]
fn a_late_word_of_an_older_run_moves_no_version() {
    let mut messages = talks();
    let mut late = item("k", "late", "command_execution", 0, "");
    late["runId"] = json!("r1");
    late["input"] = json!("sleep 60");
    messages.insert(4, late);
    let mut desk = on(messages);
    assert_eq!(
        asks(&mut desk, "third answer"),
        ("r2".into(), "third question".into())
    );
}

#[test]
fn a_running_chat_and_a_code_thread_ask_nothing_again() {
    let mut running = titled("k", "chats", "Kitchen");
    running["runtime"] = json!({"status": "running", "activeRunId": "r4"});
    running["latestRunId"] = json!("r4");
    running["status"] = json!("running");
    let mut desk = chats(vec![running]);
    desk.select("k");
    content(&mut desk, "k", talk("k", talks()));
    assert_eq!(button(&mut desk, "second answer"), None);
    desk.select("a");
    content(&mut desk, "a", talk("a", talks()));
    assert_eq!(button(&mut desk, "second answer"), None);
}

/// A chat of which only the end is loaded: its first messages are not known.
fn partly(messages: Vec<Value>) -> Desk {
    let mut desk = chats(vec![
        titled("k", "chats", "Kitchen"),
        titled("k2", "chats", "Kitchen"),
    ]);
    // Its first question has two versions.
    let roots = json!({"version": 1, "roots": {"k2": "k"}}).to_string();
    desk.app().forget_chat_files();
    desk.steps(1);
    let read = Route::Rpc(VERSIONS.into());
    desk.receive(Event::Data(read, json!({"contents": roots})));
    desk.app().select_thread(Some("k".into()));
    let mut loaded = json!({"thread": {"id": "k"}});
    let shown = talk("k", messages);
    for (name, value) in shown.as_object().expect("fields") {
        loaded[name] = value.clone();
    }
    let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": loaded,
        "historyCursor": "older", "hasMoreHistory": true, "latestLocalTurnOrdinal": 6});
    desk.receive(Event::Data(Route::Thread("k".into()), snapshot));
    desk.sent();
    desk
}

/// The page asked for, with the messages before those loaded.
fn page(desk: &mut Desk, messages: Vec<Value>) {
    // The client's own request may have failed by itself: no server answers here.
    if desk
        .app()
        .open_detail("k")
        .is_some_and(|detail| !detail.history.loading)
    {
        desk.app()
            .state
            .begin_history_load("k")
            .expect("a page to load");
    }
    let rows = talk("k", messages)["visibleTurnItems"].take();
    let page = json!({"items": rows, "nextCursor": null, "hasMoreHistory": false});
    let state = &mut desk.app().state;
    state
        .history_page("k", "older", &page, true)
        .expect("a page");
    desk.steps(3);
}

/// The first message loaded is not the chat's first: no version of the first question is its own.
#[test]
fn the_first_message_loaded_is_no_first_message() {
    let mut desk = partly(talks().split_off(2));
    desk.steps(2);
    assert!(button(&mut desk, "second answer").is_some());
    assert!(!desk.shows("1/2"), "{:?}", desk.texts());
    page(&mut desk, talks()[..2].to_vec());
    assert!(button(&mut desk, "first answer").is_some());
    assert!(desk.shows("1/2"), "{:?}", desk.texts());
}

/// Draws until the messages before those loaded are asked for, no further: the client's own request
/// fails by itself, since no server answers here.
fn until_asked_for(desk: &mut Desk) -> bool {
    for _ in 0..10 {
        desk.harness.step();
        let detail = desk.app().open_detail("k");
        if detail.is_some_and(|detail| detail.history.loading) {
            return true;
        }
    }
    false
}

/// Nothing says after which run the first question loaded comes, so the messages before it are
/// fetched first. It is not taken for the chat's first.
#[test]
fn a_question_with_nothing_loaded_before_waits_for_it() {
    for (edited, text) in [(false, "second question"), (true, "other words")] {
        let mut desk = partly(talks().split_off(2));
        if edited {
            desk.app().branch_message("u2", text);
        } else {
            let pos = button(&mut desk, "second answer").expect("the button");
            for pressed in [true, false] {
                desk.harness.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: NONE,
                });
            }
        }
        let asked = until_asked_for(&mut desk);
        assert_eq!(desk.app().selected.as_deref(), Some("k"));
        let requests = desk.requests();
        assert!(requests.is_empty(), "{requests:?}");
        assert!(asked);
        page(&mut desk, talks()[..2].to_vec());
        let (fork, message) = forked(&mut desk);
        assert_eq!(fork["sourcePoint"], json!({"type": "run", "runId": "r1"}));
        assert_eq!(message["text"], text);
        assert_eq!(
            desk.app().selected.as_ref(),
            fork["targetThreadId"].as_str().map(str::to_owned).as_ref()
        );
        // Once.
        desk.steps(3);
        assert!(desk.commands().is_empty());
    }
}

/// The messages before did not come, or the reader went elsewhere meanwhile: no version is made.
#[test]
fn a_version_that_waits_is_given_up() {
    for left in [false, true] {
        let mut desk = partly(talks().split_off(2));
        desk.app().branch_message("u2", "other words");
        assert!(until_asked_for(&mut desk));
        if left {
            desk.select("k2");
            desk.select("k");
            page(&mut desk, talks()[..2].to_vec());
        } else {
            let state = &mut desk.app().state;
            state.history_failed("k", "older", "gone".into());
            desk.steps(2);
            assert!(desk.shows("Could not load earlier"), "{:?}", desk.texts());
            page(&mut desk, talks()[..2].to_vec());
        }
        assert!(desk.commands_of("thread.fork").is_empty(), "left: {left}");
    }
}
