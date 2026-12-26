//! Several threads held at once, their events interleaved.

use super::*;

const AT: &str = "2026-01-01T00:00:00.000Z";

fn snapshot(id: &str, sequence: u64) -> Value {
    json!({"kind":"snapshot","snapshotSequence":sequence,"projection":{
        "thread":{"id":id,"projectId":"p","title":format!("{id}{sequence}")},"updatedAt":AT},
        "historyCursor":format!("{id}-older"),"hasMoreHistory":true})
}

fn renamed(id: &str, sequence: u64, title: &str) -> Value {
    json!({"kind":"event","sequence":sequence,"event":{"id":format!("e{sequence}"),"threadId":id,
        "type":"thread.metadata-updated","occurredAt":AT,
        "payload":{"id":id,"projectId":"p","title":title}}})
}

/// The title of the thread on screen.
fn title(state: &State) -> Option<&str> {
    state.detail.as_ref()?.thread["title"].as_str()
}

#[test]
fn another_threads_event_leaves_the_open_ones_sequence() {
    let mut state = State::default();
    state.switch_detail(Some("a"));
    state.thread("a", &snapshot("a", 1)).expect("a snapshot");
    state
        .thread("b", &renamed("b", 90, "B"))
        .expect("an event of a thread that is not open");
    state
        .thread("a", &renamed("a", 2, "new"))
        .expect("an event of the open thread");
    assert_eq!(title(&state), Some("new"));
}

#[test]
fn another_threads_snapshot_leaves_the_open_one() {
    let mut state = State::default();
    state.switch_detail(Some("a"));
    state.thread("a", &snapshot("a", 1)).expect("a snapshot");
    state
        .thread("b", &snapshot("b", 90))
        .expect("a snapshot of a thread that is not open");
    assert_eq!(title(&state), Some("a1"));
}

#[test]
fn a_thread_left_takes_no_late_snapshot() {
    let mut state = State::default();
    state.switch_detail(Some("a"));
    state.switch_detail(None);
    state
        .thread("a", &snapshot("a", 1))
        .expect("a snapshot come too late");
    assert_eq!(title(&state), None);
}

#[test]
fn the_threads_left_are_bounded_in_number() {
    let mut state = State::default();
    for index in 0..100 {
        let id = format!("t{index}");
        state.switch_detail(Some(&id));
        state.thread(&id, &snapshot(&id, 1)).expect("a snapshot");
    }
    // The one just left still shows at once; the first ones were let go.
    state.switch_detail(Some("t98"));
    assert_eq!(title(&state), Some("t981"));
    state.switch_detail(Some("t0"));
    assert_eq!(title(&state), None);
}

/// `a` on screen and `b` followed beside it, both synchronized.
fn two() -> State {
    let mut state = State::default();
    state.switch_detail(Some("a"));
    let _ = state.follow("b");
    state.thread("a", &snapshot("a", 1)).expect("a snapshot");
    state.thread("b", &snapshot("b", 50)).expect("b's snapshot");
    state
}

/// The title held of an open thread.
fn held(state: &State, id: &str) -> Option<String> {
    let detail = state.open_thread(id)?.detail?;
    assert_eq!(detail.id(), id);
    detail.thread["title"].as_str().map(str::to_owned)
}

#[test]
fn two_threads_take_their_own_events() {
    let mut state = two();
    assert_eq!(title(&state), Some("a1"));
    assert_eq!(held(&state, "b").as_deref(), Some("b50"));
    // Interleaved: `b` is far ahead of `a` in the server's sequence.
    for (id, sequence, title) in [
        ("b", 51, "B"),
        ("a", 2, "A"),
        ("b", 52, "BB"),
        ("a", 53, "AA"),
    ] {
        state
            .thread(id, &renamed(id, sequence, title))
            .expect("an event");
        assert_eq!(held(&state, id).as_deref(), Some(title));
    }
    assert_eq!(held(&state, "b").as_deref(), Some("BB"));
    // An event of one on the other's stream changes neither, and skips nothing.
    state
        .thread("a", &renamed("b", 90, "wrong"))
        .expect("an event of another thread");
    state
        .thread("a", &renamed("a", 54, "A3"))
        .expect("an event");
    assert_eq!(held(&state, "a").as_deref(), Some("A3"));
    assert_eq!(held(&state, "b").as_deref(), Some("BB"));
    // One already applied is not applied twice.
    state
        .thread("b", &renamed("b", 52, "again"))
        .expect("an old event");
    assert_eq!(held(&state, "b").as_deref(), Some("BB"));
}

#[test]
fn a_followed_thread_that_is_resubscribed_starts_from_its_snapshot() {
    let mut state = two();
    state.thread("b", &renamed("b", 90, "B")).expect("an event");
    state.thread("a", &renamed("a", 2, "A")).expect("an event");
    // The server restarted from an older copy: `b`'s sequence goes back, `a`'s stays.
    state.thread("b", &snapshot("b", 60)).expect("b's snapshot");
    state
        .thread("b", &renamed("b", 61, "BB"))
        .expect("an event");
    assert_eq!(held(&state, "b").as_deref(), Some("BB"));
    state
        .thread("a", &renamed("a", 2, "again"))
        .expect("an old event");
    assert_eq!(held(&state, "a").as_deref(), Some("A"));
}

#[test]
fn a_deleted_followed_thread_is_forgotten() {
    let mut state = two();
    let removed = json!({"kind":"thread.removed","sequence":60,"threadId":"b"});
    state.shell(&removed).expect("the deletion");
    assert!(!state.is_open("b"));
    // What was on its way for it goes nowhere.
    state
        .thread("b", &renamed("b", 61, "B"))
        .expect("a late event");
    state
        .thread("b", &snapshot("b", 62))
        .expect("a late snapshot");
    assert!(state.open_thread("b").is_none());
    assert_eq!(title(&state), Some("a1"));
    state.thread("a", &renamed("a", 2, "A")).expect("an event");
    assert_eq!(title(&state), Some("A"));
    // Nor does it come back from the threads left.
    state.switch_detail(Some("b"));
    assert_eq!(title(&state), None);
}

#[test]
fn a_thread_no_longer_followed_takes_nothing_and_shows_at_once_when_opened() {
    let mut state = two();
    let _ = state.unfollow("b");
    state
        .thread("b", &renamed("b", 51, "late"))
        .expect("a late event");
    state
        .thread("b", &snapshot("b", 52))
        .expect("a late snapshot");
    assert!(state.open_thread("b").is_none());
    assert_eq!(title(&state), Some("a1"));
    // Opened again, it shows what it held; its events apply from there.
    state.switch_detail(Some("b"));
    assert_eq!(title(&state), Some("b50"));
    assert!(!state.detail_synced);
    state.thread("b", &renamed("b", 51, "B")).expect("an event");
    assert_eq!(title(&state), Some("B"));
}

#[test]
fn the_selected_thread_changes_among_those_followed() {
    let mut state = two();
    let _ = state.follow("a");
    // `a` leaves the screen and is still followed, with what it held.
    state.switch_detail(Some("b"));
    assert_eq!(title(&state), Some("b50"));
    assert!(state.detail_synced);
    state.thread("a", &renamed("a", 2, "A")).expect("an event");
    assert_eq!(held(&state, "a").as_deref(), Some("A"));
    state.switch_detail(Some("a"));
    assert_eq!(title(&state), Some("A"));
    assert!(state.detail_synced);
    // `b` was followed all along.
    state.thread("b", &renamed("b", 51, "B")).expect("an event");
    assert_eq!(held(&state, "b").as_deref(), Some("B"));
    // No longer followed, the selected thread stays open until it is left.
    let _ = state.unfollow("a");
    state.thread("a", &renamed("a", 3, "AA")).expect("an event");
    assert_eq!(title(&state), Some("AA"));
    state.switch_detail(None);
    assert!(!state.is_open("a"));
    assert_eq!(state.followed().collect::<Vec<_>>(), ["b"]);
}

#[test]
fn a_followed_thread_loads_its_own_history() {
    let mut state = two();
    assert_eq!(state.begin_history_load("b").as_deref(), Some("b-older"));
    assert_eq!(state.begin_history_load("b"), None);
    let loading = |state: &State, id: &str| {
        let detail = state.open_thread(id).and_then(|t| t.detail);
        detail.map(|d| (d.history.loading, d.history.error.clone()))
    };
    assert_eq!(loading(&state, "a"), Some((false, None)));
    state.history_failed("b", "b-older", "Refused.".into());
    assert_eq!(loading(&state, "b"), Some((false, Some("Refused.".into()))));
    let page = json!({"items":[],"nextCursor":"b-oldest","hasMoreHistory":true});
    state
        .history_page("b", "b-older", &page, true)
        .expect("a page");
    assert_eq!(state.begin_history_load("b").as_deref(), Some("b-oldest"));
    assert_eq!(state.begin_history_load("a").as_deref(), Some("a-older"));
    // A thread that is not open loads nothing, and a page for it goes nowhere.
    assert_eq!(state.begin_history_load("c"), None);
    state.history_page("c", "x", &page, true).expect("a page");
    state
        .history_page("b", "b-oldest", &json!({"items":"none"}), true)
        .expect_err("a malformed page");
}

/// A view that caches by revision sees each change, and only its own thread's.
#[test]
fn each_open_thread_counts_its_own_changes() {
    let mut state = two();
    let revisions = |state: &State| {
        ["a", "b"].map(|id| state.open_thread(id).expect("an open thread").revision)
    };
    let (screen, before) = (state.revision, revisions(&state));
    assert_ne!(before[0], before[1]);
    state.thread("b", &renamed("b", 51, "B")).expect("an event");
    let after = revisions(&state);
    assert_eq!(after[0], before[0]);
    assert_ne!(after[1], before[1]);
    // What is on screen did not change.
    assert_eq!(state.revision, screen);
    state.thread("a", &renamed("a", 2, "A")).expect("an event");
    assert_eq!(revisions(&state)[1], after[1]);
    assert_ne!(state.revision, screen);
    // The number of a thread's content is the same once it is opened again.
    let kept = revisions(&state);
    state.switch_detail(Some("b"));
    let _ = state.follow("a");
    assert_eq!(revisions(&state), kept);
}

#[test]
fn malformed_events_are_refused_and_change_nothing() {
    let mut state = two();
    for bad in [
        json!({}),
        Value::Null,
        json!({"kind":"event","sequence":"2"}),
    ] {
        state.thread("b", &bad).expect_err("no sequence");
    }
    for ignored in [
        json!({"kind":"synchronized"}),
        json!({"kind":"snapshot"}),
        json!({"kind":"snapshot","projection":{"thread":{"id":"a"}}}),
        json!({"kind":"event","sequence":99}),
    ] {
        state.thread("b", &ignored).expect("an item of no thread");
    }
    state.thread("b", &renamed("b", 51, "B")).expect("an event");
    assert_eq!(held(&state, "b").as_deref(), Some("B"));
    assert_eq!(title(&state), Some("a1"));
}

/// An item of the thread `t`, and its row in a list of what shows.
fn sent(id: &str, kind: &str, ordinal: u64, fields: Value) -> Value {
    let mut item = json!({"id": id, "threadId": "t", "runId": "r1", "nodeId": null,
        "ordinal": ordinal, "status": "completed", "title": null, "startedAt": AT,
        "completedAt": AT, "updatedAt": AT, "type": kind, "messageId": id, "text": id});
    for (key, value) in fields.as_object().expect("the item's fields") {
        item[key] = value.clone();
    }
    item
}

/// What `t` shows once the page before its last answer came: the snapshot held `held` too, outside
/// the rows it listed, and its first turn stood at `status`.
fn after_its_page(held: &[Value], status: &str, page: &[Value]) -> Vec<(String, String)> {
    let row = |item: &Value| {
        json!({"position": 0, "visibility": "local", "sourceThreadId": "t",
            "sourceItemId": item["id"], "item": item})
    };
    let run = |id: &str, status: &str| {
        json!({"id": id, "threadId": "t", "ordinal": 1, "status": status, "requestedAt": AT,
            "startedAt": AT, "completedAt": AT})
    };
    let last = sent("last", "assistant_message", 9, json!({"runId": "r2"}));
    let mut items = held.to_vec();
    items.push(last.clone());
    let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": {
            "thread": {"id": "t", "projectId": "p", "title": "T"},
            "runs": [run("r1", status), run("r2", "completed")],
            "turnItems": items, "visibleTurnItems": [row(&last)], "updatedAt": AT},
        "historyCursor": "older", "hasMoreHistory": true, "latestLocalTurnOrdinal": 9});
    let mut state = State::default();
    state.switch_detail(Some("t"));
    state.thread("t", &snapshot).expect("a snapshot");
    assert_eq!(state.begin_history_load("t").as_deref(), Some("older"));
    let mut rows: Vec<Value> = page.iter().map(row).collect();
    rows.push(row(&last));
    let page = json!({"snapshotSequence": 1, "nextCursor": null, "hasMoreHistory": false,
        "items": rows});
    state
        .history_page("t", "older", &page, true)
        .expect("a page");
    let detail = state.detail.as_ref().expect("the thread");
    let shown = detail.visible.iter();
    shown
        .map(|row| (row.item.id.clone(), row.item.status.clone()))
        .collect()
}

fn ids(shown: &[(String, String)]) -> Vec<&str> {
    shown.iter().map(|(id, _)| id.as_str()).collect()
}

/// A snapshot also holds what waits for an answer outside the rows it lists: their page shows it,
/// as the snapshot had it.
#[test]
fn a_request_older_than_the_window_comes_with_its_page() {
    let prompt = sent("prompt", "user_message", 1, json!({}));
    for kind in [
        "user_input_request",
        "approval_request",
        "run_interrupt_request",
    ] {
        let request = |status: &str| {
            let fields = json!({"requestId": "q", "status": status, "completedAt": null});
            sent("q", kind, 2, fields)
        };
        let page = [prompt.clone(), request("pending")];
        let shown = after_its_page(&[request("waiting")], "completed", &page);
        assert_eq!(ids(&shown), ["prompt", "q", "last"], "{kind}");
        assert_eq!(shown[1].1, "waiting", "{kind}: the newer one");
    }
    // Anything else the thread holds and does not show stays hidden.
    let hidden = sent("w", "command_execution", 2, json!({"input": "ls"}));
    let page = [prompt.clone(), hidden.clone()];
    let shown = after_its_page(&[hidden], "completed", &page);
    assert_eq!(ids(&shown), ["prompt", "last"]);
}

/// The turn was taken back before the page that holds it came.
#[test]
fn a_page_brings_back_no_turn_that_was_taken_back() {
    let page = [
        sent("prompt", "user_message", 1, json!({})),
        sent("answer", "assistant_message", 2, json!({})),
        sent("imported", "assistant_message", 3, json!({"runId": null})),
    ];
    let shown = after_its_page(&[], "rolled_back", &page);
    assert_eq!(ids(&shown), ["imported", "last"]);
    // Nor what the snapshot held of it.
    let request = json!({"requestId": "q", "status": "waiting"});
    let waits = [sent("q", "approval_request", 2, request)];
    let shown = after_its_page(&waits, "rolled_back", &waits);
    assert_eq!(ids(&shown), ["last"]);
    let kept = after_its_page(&[], "completed", &page);
    assert_eq!(ids(&kept), ["prompt", "answer", "imported", "last"]);
}
