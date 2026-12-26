//! The Chat mode's window: its search, what a chat's answers can do, a project's page, and what the
//! panel beside a chat offers.

use egui_kittest::kittest::Queryable;

use super::opened_at_prompt::{item, showing, top_of};
use super::side_by_side::content;
use super::subagents_page::rests;
use super::*;
use crate::ui::chat_mode::fixture::chat;

mod again;
mod images;
mod mathematics;
mod new_chat;
mod panel;
mod project_page;
mod refused_versions;

const SEARCH: &str = "orchestration.searchThreads";
/// The key of the request that reads the file of the versions.
const VERSIONS: &str = "chat-file:read:versions:/x/chats";
/// The pause in typing after which the messages are searched, by either clock.
const PAUSE: std::time::Duration = std::time::Duration::from_millis(320);

/// The window in Chat mode: the chats and the temporary ones, the projects "Cuisine" and the
/// archived "Jardin", and the code project `p`, with these threads.
fn chats(threads: Vec<Value>) -> Desk {
    chats_among(threads, &[])
}

/// The same, with a chat project more for each id of `more`.
fn chats_among(threads: Vec<Value>, more: &[String]) -> Desk {
    let mut desk = Desk::new();
    desk.app().client_settings["plutoMode"] = json!("chat");
    list(&mut desk, threads, more);
    // No version of a first message was made yet.
    let read = Route::Rpc(VERSIONS.into());
    desk.steps(1);
    desk.receive(Event::Data(read, json!({"contents": "", "exists": false})));
    desk.sent();
    desk
}

/// The links that the client writes in the file of the versions, which holds `held` when it is read
/// again for them.
fn versions_saved(desk: &mut Desk, held: Value) -> Value {
    let held = json!({"version": 1, "roots": held}).to_string();
    let read = Route::Rpc(VERSIONS.into());
    desk.receive(Event::Data(read, json!({"contents": held})));
    let requests = desk.requests();
    let mut written = requests
        .iter()
        .filter(|(_, method, _)| *method == "projects.writeFile");
    let (key, _, file) = written.next().unwrap_or_else(|| panic!("{requests:?}"));
    assert_eq!(file["relativePath"], ".pluto/versions.json");
    desk.receive(Event::Data(Route::Rpc(key.clone()), json!({})));
    let contents = file["contents"].as_str().expect("a file");
    serde_json::from_str::<Value>(contents).expect("JSON")["roots"].take()
}

/// The threads that the server lists.
fn list(desk: &mut Desk, mut threads: Vec<Value>, more: &[String]) {
    let config = json!({"type": "snapshot", "config": {"settings": {}, "threadFind": true,
        "scratchWorkspaceRoot": "/x/scratch",
        "environment": {"environmentId": "e", "label": "Here",
            "capabilities": {"pullRequests": true, "threadPullRequests": true}},
        "providers": [{"instanceId": "codex", "driver": "codex", "displayName": "Codex",
            "enabled": true, "status": "ready", "models": [{"slug": "gpt", "name": "GPT"}]}]}});
    let project = |id: &str, title: &str, folder: &str| json!({"id": id, "title": title, "workspaceRoot": format!("/x/{folder}")});
    let mut archived = project("archived", "Jardin", "chat-projects/a");
    archived["archivedAt"] = json!(AT);
    let mut projects = vec![
        project("p", "Demo", "demo"),
        project("chats", "Chats", "chats"),
        project("temporary", "Temporary chats", "temporary-chats"),
        project("open", "Cuisine", "chat-projects/o"),
        archived,
    ];
    let folder = |id: &String| project(id, id, &format!("chat-projects/{id}"));
    projects.extend(more.iter().map(folder));
    threads.extend([row("a"), row("b")]);
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": projects, "threads": threads}});
    desk.app()
        .load_offline(&config, &shell)
        .expect("the shell loads");
}

/// A chat called `title`.
fn titled(id: &str, project: &str, title: &str) -> Value {
    let agent = json!({"instanceId": "codex", "model": "gpt"});
    chat(
        id,
        project,
        json!({"title": title, "modelSelection": agent, "runtimeMode": "approval-required",
            "interactionMode": "default"}),
    )
}

/// A message of `thread` in `run`, by its id: `u…` starts the turn, `s…` was sent into it, and the
/// others are answers.
fn said(thread: &str, run: &str, id: &str, text: &str) -> Value {
    let (kind, intent) = match &id[..1] {
        "u" => ("user_message", "turn_start"),
        "s" => ("user_message", "steer"),
        _ => ("assistant_message", ""),
    };
    let mut said = item(thread, id, kind, 0, text);
    said["runId"] = json!(run);
    if !intent.is_empty() {
        said["inputIntent"] = json!(intent);
    }
    said
}

/// The projection of `thread` with these messages, whose runs are over.
fn talk(thread: &str, mut messages: Vec<Value>) -> Value {
    let mut runs: Vec<Value> = Vec::new();
    for (ordinal, message) in messages.iter_mut().enumerate() {
        message["ordinal"] = json!(ordinal + 1);
        if runs.iter().all(|run| run["id"] != message["runId"]) {
            runs.push(json!({"id": message["runId"], "threadId": thread,
                "ordinal": runs.len() + 1, "status": "completed", "startedAt": AT}));
        }
    }
    let mut talk = showing(thread, messages);
    talk["runs"] = json!(runs);
    talk
}

/// `count` lines, each a paragraph that reads `{name} line {n}`.
fn lines(name: &str, count: usize) -> String {
    (0..count).map(|n| format!("{name} line {n}\n\n")).collect()
}

/// Types `words` in the sidebar's search; what the server is then asked, with the keys.
fn search(desk: &mut Desk, words: &str) -> Vec<(String, Value)> {
    desk.app().search = words.into();
    desk.steps(1);
    std::thread::sleep(PAUSE);
    desk.steps(4);
    asked(desk)
}

fn asked(desk: &mut Desk) -> Vec<(String, Value)> {
    let requests = desk.requests().into_iter();
    requests
        .filter(|(_, method, _)| *method == SEARCH)
        .map(|(key, _, payload)| (key, payload))
        .collect()
}

/// A message that the server found; an older one does not say which.
fn hit(thread: &str, project: &str, message: Option<&str>, snippet: &str) -> Value {
    let mut hit = json!({"threadId": thread, "projectId": project, "source": "assistant",
        "snippet": snippet, "messageCreatedAt": AT});
    if let Some(message) = message {
        hit["messageId"] = json!(message);
    }
    hit
}

fn found(desk: &mut Desk, key: &str, hits: Vec<Value>) {
    let route = Route::Rpc(key.to_owned());
    desk.receive(Event::Data(route, json!({"matches": hits})));
}

/// What the sidebar's list reads, from its top.
fn sidebar(desk: &Desk) -> Vec<String> {
    let mut texts = desk.texts();
    texts.retain(|(_, rect)| rect.right() < 260.0 && rect.top() > 150.0 && rect.top() < 840.0);
    texts.sort_by(|(_, a), (_, b)| a.top().total_cmp(&b.top()));
    texts.into_iter().map(|(text, _)| text).collect()
}

/// Presses the chat `title` of the sidebar.
fn press(desk: &mut Desk, title: &str) {
    let texts = desk.texts();
    let row = texts
        .iter()
        .find(|(text, rect)| text == title && rect.right() < 260.0);
    let at = row.unwrap_or_else(|| panic!("{title:?} is not listed: {texts:?}"));
    let at = at.1.center();
    desk.click_at(at);
}

/// Whether a mark, in the translucent primary color, lies over the words `wanted`.
fn marked(desk: &Desk, wanted: &str) -> bool {
    let texts = desk.texts();
    let words: Vec<egui::Rect> = texts
        .iter()
        .filter(|(text, rect)| text.contains(wanted) && rect.left() > 260.0)
        .map(|(_, rect)| *rect)
        .collect();
    let shapes = &desk.harness.output().shapes;
    shapes.iter().any(|shape| match &shape.shape {
        egui::Shape::Rect(mark) => {
            let alpha = mark.fill.a();
            let color = crate::theme::primary().gamma_multiply(f32::from(alpha) / 255.0);
            let channels = mark.fill.to_array().into_iter().zip(color.to_array());
            let colored = channels.into_iter().all(|(a, b)| a.abs_diff(b) <= 1);
            // Fainter, it could be any grey.
            let marks = colored && (16..=130).contains(&alpha);
            marks && words.iter().any(|words| words.intersects(mark.rect))
        }
        _ => false,
    })
}

/// Draws up to three seconds; whether `wanted` was marked, and whether it still is.
fn marked_for_a_moment(desk: &mut Desk, wanted: &str) -> (bool, bool) {
    let mut seen = false;
    for _ in 0..16 {
        desk.steps(1);
        seen |= marked(desk, wanted);
    }
    (seen, marked(desk, wanted))
}

/// A long conversation, whose first answer says "osaka" in its middle and whose last question says
/// "kyoto" at its end.
fn long(thread: &str) -> Vec<Value> {
    let first = format!("{}Crêpes à Osaka.\n\n{}", lines("one", 60), lines("on", 60));
    let question = format!("{}and Kyoto?", "last\n".repeat(20));
    vec![
        said(thread, "r1", "u1", "Where to eat?"),
        said(thread, "r1", "a1", &first),
        said(thread, "r2", "u2", &question),
        said(thread, "r2", "a2", &lines("two", 120)),
    ]
}

#[test]
fn the_search_covers_the_projects_and_says_which() {
    let mut desk = chats(vec![
        titled("k", "chats", "Kitchen"),
        titled("o", "open", "Outings"),
        titled("g", "archived", "Garden"),
        titled("t", "temporary", "Trash"),
    ]);
    let asked = search(&mut desk, "osaka");
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (key, payload) = &asked[0];
    let mut scope: Vec<&str> = payload["projectIds"]
        .as_array()
        .expect("a scope")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    scope.sort_unstable();
    assert_eq!(scope, ["archived", "chats", "open"]);
    let hits = vec![
        hit("o", "open", Some("a1"), "eat in Osaka"),
        hit("g", "archived", Some("a1"), "a garden in Osaka"),
        hit("k", "chats", Some("a1"), "a pan from Osaka"),
    ];
    found(&mut desk, key, hits);
    let listed = sidebar(&desk);
    let at = |wanted: &str| listed.iter().position(|text| text == wanted);
    for (title, project, excerpt) in [
        ("Outings", "Cuisine", "eat in Osaka"),
        ("Garden", "Jardin", "a garden in Osaka"),
    ] {
        let place = at(title).unwrap_or_else(|| panic!("{title} is not in {listed:?}"));
        let below = &listed[place..listed.len().min(place + 3)];
        assert!(below.iter().any(|text| text == project), "{listed:?}");
        assert!(below.iter().any(|text| text == excerpt), "{listed:?}");
    }
    let kitchen = at("Kitchen").expect("the chat of no project");
    assert_eq!(
        listed.get(kitchen + 1).map(String::as_str),
        Some("a pan from Osaka")
    );
    desk.picture("chat-search");
    // Its title is enough, before the server answers.
    desk.app().search = "outing".into();
    desk.steps(1);
    let listed = sidebar(&desk);
    assert!(listed.iter().any(|text| text == "Outings"), "{listed:?}");
    assert!(listed.iter().any(|text| text == "Cuisine"), "{listed:?}");
    assert!(!listed.iter().any(|text| text == "Kitchen"), "{listed:?}");
}

/// The older server takes 20 projects at once.
#[test]
fn a_search_reaches_every_one_of_many_projects() {
    let more: Vec<String> = (0..45).map(|n| format!("n{n}")).collect();
    let last = more.last().expect("some").clone();
    let mut desk = chats_among(vec![titled("far", &last, "Far")], &more);
    let mut asked = search(&mut desk, "osaka");
    let mut scope = Vec::new();
    for (_, payload) in &asked {
        let ids = payload["projectIds"].as_array().expect("a scope");
        assert!((1..=20).contains(&ids.len()), "{}", ids.len());
        scope.extend(ids.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    assert_eq!(scope.len(), 48);
    scope.sort_unstable();
    scope.dedup();
    assert_eq!(scope.len(), 48);
    // Whichever request it answers, and in whatever order.
    asked.reverse();
    for (key, payload) in &asked {
        let holds = payload["projectIds"]
            .to_string()
            .contains(&format!("\"{last}\""));
        let hits = holds.then(|| hit("far", &last, None, "in Osaka"));
        found(&mut desk, key, hits.into_iter().collect());
    }
    assert!(sidebar(&desk).iter().any(|text| text == "in Osaka"));
}

#[test]
fn an_answer_to_an_old_query_is_never_shown_for_a_new_one() {
    let mut desk = chats(vec![titled("k", "chats", "Kitchen")]);
    let osaka = search(&mut desk, "osaka").remove(0).0;
    found(&mut desk, &osaka, vec![hit("k", "chats", None, "in Osaka")]);
    assert!(sidebar(&desk).iter().any(|text| text == "in Osaka"));
    // Typed further, before the server is asked again.
    desk.app().search = "osaka to".into();
    desk.steps(1);
    assert!(!sidebar(&desk).iter().any(|text| text == "in Osaka"));
    // Answered once another question was asked.
    let first = search(&mut desk, "kyoto").remove(0).0;
    let second = search(&mut desk, "nara").remove(0).0;
    found(&mut desk, &first, vec![hit("k", "chats", None, "in Kyoto")]);
    assert!(!sidebar(&desk).iter().any(|text| text == "in Kyoto"));
    found(&mut desk, &second, vec![hit("k", "chats", None, "in Nara")]);
    assert!(sidebar(&desk).iter().any(|text| text == "in Nara"));
    // Settled, nothing is asked nor drawn again.
    assert!(rests(&mut desk) > std::time::Duration::from_secs(1));
    assert_eq!(asked(&mut desk), []);
}

/// The connection drops before the answer: the words still typed are asked again once it is back.
#[test]
fn a_search_lost_with_the_connection_is_asked_again() {
    let mut desk = chats(vec![titled("k", "chats", "Kitchen")]);
    assert_eq!(search(&mut desk, "osaka").len(), 1);
    desk.receive(Event::Disconnected("gone".into()));
    desk.steps(4);
    desk.connect();
    desk.steps(1);
    std::thread::sleep(PAUSE);
    desk.steps(4);
    let again = asked(&mut desk);
    assert_eq!(again.len(), 1, "{again:?}");
    found(
        &mut desk,
        &again[0].0,
        vec![hit("k", "chats", None, "in Osaka")],
    );
    assert!(sidebar(&desk).iter().any(|text| text == "in Osaka"));
    // What was answered stays through another drop.
    desk.drop_connection();
    std::thread::sleep(PAUSE);
    desk.steps(4);
    assert_eq!(asked(&mut desk), []);
    assert!(sidebar(&desk).iter().any(|text| text == "in Osaka"));
}

/// As the server finds words in the messages: whatever their accents, and in any order.
#[test]
fn a_title_is_found_whatever_its_accents() {
    let mut desk = chats(vec![titled("k", "chats", "Idées de dîner")]);
    desk.app().search = "diner idees".into();
    desk.steps(1);
    let listed = sidebar(&desk);
    assert!(
        listed.iter().any(|text| text == "Idées de dîner"),
        "{listed:?}"
    );
}

/// The server refuses a longer one.
#[test]
fn a_query_is_cut_to_what_the_server_takes() {
    let mut desk = chats(vec![titled("k", "chats", "Kitchen")]);
    let asked = search(&mut desk, &"é".repeat(300));
    let sent = asked[0].1["query"].as_str().expect("a query");
    assert_eq!(sent.chars().count(), 200);
    assert!(search(&mut desk, "é").is_empty(), "too short");
}

/// In the middle of a long answer, and under the fold of a long question.
#[test]
fn a_chat_found_by_a_message_opens_at_it() {
    for (space, message, query, wanted) in [
        ("chats", "a1", "crepes osaka", "Crêpes à Osaka."),
        ("open", "u2", "kyoto", "and Kyoto?"),
    ] {
        let mut desk = chats(vec![titled("o", space, "Outings")]);
        let key = search(&mut desk, query).remove(0).0;
        found(
            &mut desk,
            &key,
            vec![hit("o", space, Some(message), "found")],
        );
        press(&mut desk, "Outings");
        assert_eq!(desk.app().selected.as_deref(), Some("o"));
        content(&mut desk, "o", talk("o", long("o")));
        desk.steps(1);
        desk.picture(&format!("chat-found-{message}"));
        let (seen, still) = marked_for_a_moment(&mut desk, wanted);
        let at = desk.texts().into_iter().find_map(|(text, rect)| {
            (text.contains(wanted) && rect.left() > 260.0).then_some(rect)
        });
        let at = at.unwrap_or_else(|| panic!("{wanted} is not drawn"));
        let line = at.bottom() - 10.0;
        assert!((60.0..760.0).contains(&line), "{message} at {at:?}");
        assert!(seen, "{message} was not marked");
        assert!(!still, "{message} is still marked");
        assert!(rests(&mut desk) > std::time::Duration::from_secs(1));
    }
}

/// The projection of the chat `o`, whose first answer says "Osaka" and was cut off by "s1".
fn cut_off() -> Value {
    let mut messages = vec![
        said("o", "r1", "u1", "Where to eat?"),
        said("o", "r1", "a0", "A first word."),
        said("o", "r1", "a1", "Crêpes à Osaka."),
        said("o", "r1", "s1", "In Kyoto, rather."),
        said("o", "r1", "a2", &lines("two", 60)),
    ];
    for (message, attempt) in [(1, "n1"), (2, "n1"), (4, "n2")] {
        messages[message]["nodeId"] = json!(attempt);
        messages[message]["completedAt"] = json!(AT);
    }
    let attempt = |id: &str, root: &str, status: &str| json!({"id": id, "runId": "r1", "rootNodeId": root, "status": status, "completedAt": AT});
    let mut talk = talk("o", messages);
    talk["attempts"] = json!([
        attempt("cut", "n1", "superseded"),
        attempt("last", "n2", "completed"),
    ]);
    talk
}

/// It is under the fold of what was cut off, itself under its turn's.
#[test]
fn a_message_found_in_an_answer_cut_off_is_reached() {
    for calls in ["showAll", "zen"] {
        let mut desk = chats(vec![titled("o", "chats", "Outings")]);
        desk.app().client_settings["toolCallVisibility"] = json!(calls);
        let key = search(&mut desk, "osaka").remove(0).0;
        let hits = vec![hit("o", "chats", Some("a1"), "in Osaka")];
        found(&mut desk, &key, hits);
        press(&mut desk, "Outings");
        content(&mut desk, "o", cut_off());
        let (seen, still) = marked_for_a_moment(&mut desk, "Crêpes à Osaka.");
        desk.picture(&format!("chat-found-cut-off-{calls}"));
        assert!(top_of(&desk, "Crêpes à Osaka.").is_some(), "{calls}");
        assert!(seen && !still, "{calls}: {seen}, {still}");
        assert!(rests(&mut desk) > std::time::Duration::from_secs(1));
    }
}

/// Find in thread goes there too.
#[test]
fn words_found_in_an_answer_cut_off_are_reached() {
    let mut desk = chats(vec![titled("o", "chats", "Outings")]);
    desk.select("o");
    content(&mut desk, "o", cut_off());
    desk.steps(5);
    assert_eq!(top_of(&desk, "Crêpes à Osaka."), None);
    desk.sent();
    desk.app().open_thread_find();
    desk.app().find.query = "osaka".into();
    desk.steps(3);
    let asked = desk.requests().into_iter();
    let mut asked = asked.filter(|(_, method, _)| *method == "orchestration.searchThread");
    let (key, _, _) = asked.next().expect("a search");
    let result = json!({"snapshotSequence": 1, "totalMatches": 1, "activeIndex": 0,
        "match": {"entryId": "a1", "runId": "r1", "occurrence": 0}, "navigation": []});
    desk.receive(Event::Data(Route::Rpc(key), result));
    desk.steps(10);
    assert!(top_of(&desk, "Crêpes à Osaka.").is_some());
}

/// What the words name may not be drawn as they are: the message is marked whole.
#[test]
fn a_message_whose_words_are_not_drawn_is_marked_too() {
    let mut desk = chats(vec![titled("o", "chats", "Outings")]);
    let key = search(&mut desk, "example").remove(0).0;
    found(
        &mut desk,
        &key,
        vec![hit("o", "chats", Some("a1"), "example")],
    );
    press(&mut desk, "Outings");
    let answer = format!(
        "[This guide](https://example.org/x)\n\n{}",
        lines("one", 90)
    );
    let mut messages = long("o");
    messages[1] = said("o", "r1", "a1", &answer);
    content(&mut desk, "o", talk("o", messages));
    let (seen, still) = marked_for_a_moment(&mut desk, "one line 3");
    assert!(top_of(&desk, "one line 0").is_some(), "its start shows");
    assert!(seen && !still);
}

/// A server of before says nothing of the message, and a title is no message.
#[test]
fn a_chat_found_otherwise_opens_as_ever() {
    for (query, message) in [("osaka", None), ("outings", Some("a1"))] {
        let mut desk = chats(vec![titled("o", "chats", "Outings")]);
        let key = search(&mut desk, query).remove(0).0;
        found(
            &mut desk,
            &key,
            vec![hit("o", "chats", message, "in Osaka")],
        );
        press(&mut desk, "Outings");
        content(&mut desk, "o", talk("o", long("o")));
        desk.steps(8);
        assert!(top_of(&desk, "two line 119").is_some(), "{query}: its end");
    }
}

/// Until the older messages asked for come, the chat stays at its end.
#[test]
fn a_message_before_those_loaded_is_fetched() {
    let mut desk = chats(vec![titled("o", "chats", "Outings")]);
    let key = search(&mut desk, "osaka").remove(0).0;
    found(
        &mut desk,
        &key,
        vec![hit("o", "chats", Some("a1"), "in Osaka")],
    );
    press(&mut desk, "Outings");
    let mut messages = long("o");
    let mut loaded = json!({"thread": {"id": "o"}});
    let shown = talk("o", messages.split_off(2));
    for (name, value) in shown.as_object().expect("fields") {
        loaded[name] = value.clone();
    }
    let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": loaded,
        "historyCursor": "older", "hasMoreHistory": true, "latestLocalTurnOrdinal": 4});
    let route = Route::Thread("o".into());
    let event = Event::Data(route, snapshot);
    desk.events.send(event).expect("the client listens");
    let loads = |desk: &mut Desk| {
        let detail = desk.app().open_detail("o");
        detail.is_some_and(|detail| detail.history.loading)
    };
    for _ in 0..40 {
        if loads(&mut desk) {
            break;
        }
        desk.harness.step();
    }
    assert!(loads(&mut desk), "the messages before are asked for");
    // At once: no server answers here, and the client's own request fails by itself.
    let rows = talk("o", messages)["visibleTurnItems"].take();
    let page = json!({"items": rows, "nextCursor": null, "hasMoreHistory": false});
    let state = &mut desk.app().state;
    state
        .history_page("o", "older", &page, true)
        .expect("a page");
    let (seen, _) = marked_for_a_moment(&mut desk, "Crêpes à Osaka.");
    assert!(top_of(&desk, "Crêpes à Osaka.").is_some());
    assert!(seen);
}

/// The palette's threads are found by the same search, with the same arrival.
#[test]
fn the_palette_opens_a_thread_at_the_message_found() {
    let mut desk = chats(vec![titled("o", "open", "Outings")]);
    desk.app().toggle_palette(crate::ui::palette::View::Root);
    desk.steps(2);
    desk.app().palette.query = "osaka crepes".into();
    desk.steps(1);
    std::thread::sleep(PAUSE);
    desk.steps(4);
    let (key, payload) = asked(&mut desk).remove(0);
    assert!(payload["projectIds"].to_string().contains("\"open\""));
    // The server's rule finds the words, in any order and whatever their accents.
    found(
        &mut desk,
        &key,
        vec![hit("o", "open", Some("a1"), "Crêpes à Osaka.")],
    );
    desk.key(egui::Key::ArrowDown, NONE);
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(desk.app().selected.as_deref(), Some("o"));
    content(&mut desk, "o", talk("o", long("o")));
    let (seen, _) = marked_for_a_moment(&mut desk, "Crêpes à Osaka.");
    assert!(top_of(&desk, "Crêpes à Osaka.").is_some());
    assert!(seen);
}

/// In Code mode it asks for every thread, as before.
#[test]
fn the_palette_searches_code_threads_as_before() {
    let mut desk = Desk::new();
    desk.app().toggle_palette(crate::ui::palette::View::Root);
    desk.steps(2);
    desk.app().palette.query = "parser".into();
    desk.steps(4);
    let (_, payload) = asked(&mut desk).remove(0);
    assert_eq!(payload["query"], "parser");
    assert!(payload["projectIds"].is_null(), "{payload}");
}
