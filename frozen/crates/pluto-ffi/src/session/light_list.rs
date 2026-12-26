//! What a trimmed list leaves out is asked for when the phone needs it: older threads as they are
//! scrolled to, those that a search finds, and one that opens by its id alone.

use pluto_core::protocol::{Action, Event, Route};
use serde_json::{Value, json};

use super::fake_server::{Server, core, online_with};
use crate::Core;

const CUT: &str = "2026-12-20T00:00:00.000Z";

fn config() -> Value {
    json!({"settings": {}, "scratchWorkspaceRoot": "/fixture/scratch",
        "shellThreadFamilies": true, "shellOlderSettled": true})
}

fn row(id: &str, project: &str, settled: Option<&str>) -> Value {
    json!({"id": id, "projectId": project, "title": format!("Thread {id}"),
        "createdAt": "2026-12-01T00:00:00.000Z", "updatedAt": "2026-12-01T00:00:00.000Z",
        "status": "completed", "settledAt": settled, "settledOverride": settled.map(|_| "settled")})
}

/// The thread `n` of those settled long ago, the latest first.
fn old(n: usize, project: &str) -> Value {
    let (day, minute) = (10 - n / 1440, n % 1440);
    let at = format!(
        "2026-12-{day:02}T{:02}:{:02}:00.000Z",
        23 - minute / 60,
        59 - minute % 60
    );
    row(&format!("old-{n}"), project, Some(&at))
}

/// The list without the 30 older threads of `p`, the 2 of `q` and the one of the chats.
fn trimmed() -> Value {
    json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 10,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"},
            {"id": "q", "title": "Tools", "workspaceRoot": "/fixture/tools"},
            {"id": "c", "title": "Chats", "workspaceRoot": "/fixture/chats"},
            {"id": "t", "title": "Temporary", "workspaceRoot": "/fixture/temporary-chats"}],
        "threads": [row("open", "p", None), row("recent", "p", Some(CUT)), row("chat", "c", None)],
        "olderSettled": {"before": CUT, "asOfSequence": 10, "counts": [
            {"projectId": "p", "count": 30}, {"projectId": "q", "count": 2},
            {"projectId": "c", "count": 1}]}}})
}

fn light() -> (std::sync::Arc<Core>, Server) {
    let core = core();
    core.update(|app, _| app.session.chat = false);
    let server = online_with(&core, config());
    server.says(&core, Event::Data(Route::Shell, trimmed()));
    server.requests();
    (core, server)
}

/// The only request for `method` since the last look.
#[track_caller]
fn asked(server: &Server, method: &str) -> (String, Value) {
    let mut asked = server.requests();
    asked.retain(|(_, name, _)| *name == method);
    assert_eq!(asked.len(), 1, "{method}: {asked:?}");
    let (key, _, payload) = asked.remove(0);
    (key, payload)
}

fn page(threads: Vec<Value>) -> Result<Value, &'static str> {
    Ok(json!({"snapshotSequence": 10, "threads": threads, "counts": []}))
}

const PAGE: &str = "orchestration.getOlderSettledThreads";
const SEARCH: &str = "orchestration.searchThreads";
const FAMILY: &str = "orchestration.getThreadFamily";

#[test]
fn the_phone_asks_for_a_trimmed_list() {
    let link = |core: &Core| format!("{:?}", core.hub.lock().session.link);
    let core = core();
    assert!(link(&core).contains("trimmed: true"), "{}", link(&core));
    core.update(|app, _| app.session.disconnect());
    assert!(link(&core).contains("trimmed: true"), "{}", link(&core));
}

#[test]
fn older_threads_come_page_by_page_as_they_are_asked_for() {
    let (core, server) = light();
    let view = core.drawer(String::new());
    let older = view.older.expect("older threads");
    assert_eq!((older.left, older.ready, older.failed), (32, true, false));
    assert_eq!((view.settled.len(), view.settled_count), (1, 33));

    core.load_older(None);
    let (key, input) = asked(&server, PAGE);
    assert_eq!(
        input,
        json!({"before": {"settledAt": CUT}, "projectIds": ["p", "q"], "limit": 25})
    );
    let older = core.drawer(String::new()).older.unwrap();
    assert!(!older.ready, "it is on its way");
    core.load_older(None);
    assert!(server.requests().is_empty(), "asked once");
    server.replies(&core, &key, page((0..25).map(|n| old(n, "p")).collect()));
    let view = core.drawer(String::new());
    let next = view.older.unwrap();
    assert_eq!((next.left, next.ready), (7, true));
    assert_ne!(next.page, older.page, "its row asks for the next one");
    assert_eq!((view.settled.len(), view.settled_count), (26, 33));

    // From the last one read, then to the end.
    core.load_older(None);
    let (key, input) = asked(&server, PAGE);
    let last = old(24, "p");
    assert_eq!(
        input["before"],
        json!({"settledAt": last["settledAt"], "threadId": "old-24"})
    );
    server.replies(&core, &key, page((25..32).map(|n| old(n, "p")).collect()));
    let view = core.drawer(String::new());
    assert_eq!(view.older, None);
    assert_eq!((view.settled.len(), view.settled_count), (33, 33));
    core.load_older(None);
    assert!(server.requests().is_empty(), "there is no more");
}

/// What ended weeks ago is told neither as its page is read nor once the server is back; what
/// happens to it from then on is.
#[test]
fn a_thread_read_from_a_page_is_no_news() {
    let mut home = config();
    home["environment"] = json!({"environmentId": "home", "serverVersion": "0.1.17"});
    let core = core();
    core.update(|app, _| {
        app.session.chat = false;
        app.session.prefs.set(crate::notices::PREF, json!(true));
    });
    let told = || {
        let notices = core.take_notices().into_iter();
        notices
            .map(|told| (told.title, told.body))
            .collect::<Vec<_>>()
    };
    let server = online_with(&core, home.clone());
    server.says(&core, Event::Data(Route::Shell, trimmed()));
    server.requests();
    core.load_older(None);
    let (key, _) = asked(&server, PAGE);
    let ended = |n: usize, status: &str, at: &str| {
        let mut thread = old(n, "p");
        thread["status"] = json!(status);
        thread["latestRunId"] = json!(at);
        thread["latestRunCompletedAt"] = json!(at);
        thread
    };
    let long_ago = "2026-12-09T00:00:00.000Z";
    let read = vec![
        ended(0, "failed", long_ago),
        ended(1, "completed", "2027-01-01T00:00:00.000Z"),
    ];
    server.replies(&core, &key, page(read));
    assert_eq!(told(), []);
    server.hangs_up(&core);
    let server = online_with(&core, home);
    let current = json!({"kind": "synchronized", "throughSequence": 10});
    server.says(&core, Event::Data(Route::Shell, current));
    assert_eq!(told(), [], "over before they were read");
    let now = ended(0, "completed", "2026-12-26T00:00:00.000Z");
    let update = json!({"kind": "thread.updated", "sequence": 11, "location": "active",
        "thread": now});
    server.says(&core, Event::Data(Route::Shell, update));
    assert_eq!(told(), [("Thread completed".into(), "Thread old-0".into())]);
}

/// Each list goes on by itself: the chats, the code and one project's page.
#[test]
fn a_page_is_of_the_list_that_asks() {
    let (core, server) = light();
    assert_eq!(core.project("q".into()).unwrap().older.unwrap().left, 2);
    core.load_older(Some("q".into()));
    let (key, input) = asked(&server, PAGE);
    assert_eq!(input["projectIds"], json!(["q"]));
    server.replies(&core, &key, page(vec![old(0, "q"), old(1, "q")]));
    let tools = core.project("q".into()).unwrap();
    assert_eq!((tools.threads.len(), tools.older), (2, None));
    assert_eq!(core.drawer(String::new()).older.unwrap().left, 30);

    core.update(|app, _| app.session.chat = true);
    assert_eq!(core.drawer(String::new()).older.unwrap().left, 1);
    core.load_older(None);
    let (_, input) = asked(&server, PAGE);
    assert_eq!(input["projectIds"], json!(["c"]));
}

/// The counts of a project say what it has, not what the phone holds.
#[test]
fn a_project_counts_the_threads_that_the_list_leaves_out() {
    let (core, server) = light();
    let counts = || {
        let rows = core.projects().into_iter();
        rows.map(|row| (row.badge.project_id, row.threads))
            .collect::<Vec<_>>()
    };
    assert_eq!(counts(), [("p".into(), 32), ("q".into(), 2)]);
    let lines = core.remove_project_view("p".into()).lines;
    assert!(lines[0].contains("its 32 threads"), "{lines:?}");
    // One of them goes: the counts are asked for again, once.
    for (sequence, id) in [(11, "old-0"), (12, "old-1")] {
        let gone = json!({"kind": "thread.removed", "sequence": sequence, "threadId": id});
        server.says(&core, Event::Data(Route::Shell, gone));
    }
    let (key, input) = asked(&server, PAGE);
    assert_eq!(input, json!({"before": {"settledAt": CUT}, "limit": 0}));
    let told = json!({"snapshotSequence": 11, "threads": [], "counts": [
        {"projectId": "p", "count": 29}, {"projectId": "q", "count": 2}]});
    server.replies(&core, &key, Ok(told));
    assert_eq!(counts(), [("p".into(), 31), ("q".into(), 2)]);
    // The second went while they were read.
    let (key, _) = asked(&server, PAGE);
    server.replies(&core, &key, Err("Busy"));
    assert_eq!(counts()[0].1, 31, "a failure changes nothing");
}

#[test]
fn a_page_that_fails_can_be_asked_for_again() {
    let (core, server) = light();
    core.load_older(None);
    let (key, _) = asked(&server, PAGE);
    server.replies(&core, &key, Err("Busy"));
    let older = core.drawer(String::new()).older.unwrap();
    assert!(older.failed && older.ready);
    core.load_older(None);
    asked(&server, PAGE);
    assert!(!core.drawer(String::new()).older.unwrap().failed);
    // The connection takes the next one away: it is no failure of the server's.
    server.hangs_up(&core);
    let older = core.drawer(String::new()).older.unwrap();
    assert!(!older.failed && !older.ready, "offline");
    core.load_older(None);
    let server = online_with(&core, config());
    assert!(core.drawer(String::new()).older.unwrap().ready);
    core.load_older(None);
    asked(&server, PAGE);
}

#[test]
fn a_search_finds_the_older_threads_too() {
    let (core, server) = light();
    core.search_older("  ol ".into());
    assert!(core.drawer("ol".into()).searching);
    let (key, input) = asked(&server, SEARCH);
    assert_eq!(
        input,
        json!({"query": "ol", "titlesOnly": true, "olderSettledBefore": CUT,
            "projectIds": ["p", "q"], "limit": 50})
    );
    // Typed meanwhile: the last one alone goes next.
    core.search_older("old".into());
    core.search_older("old-7".into());
    assert!(server.requests().is_empty());
    let found = |n: usize| json!({"matches": [], "snapshotSequence": 10, "threads": [old(n, "p")]});
    server.replies(&core, &key, Ok(found(3)));
    let (key, input) = asked(&server, SEARCH);
    assert_eq!(input["query"], "old-7");
    let view = core.drawer("old-7".into());
    assert!(
        view.searching && !view.empty,
        "nothing is said to be missing yet"
    );
    server.replies(&core, &key, Ok(found(7)));
    let view = core.drawer("old-7".into());
    assert!(!view.searching);
    assert_eq!(view.settled.len(), 1);
    assert_eq!(view.settled[0].id, "old-7");
    assert_eq!(view.older, None, "a search shows what it found");
    assert_eq!(view.settled_count, 1);
    // Nothing is asked of a single letter, nor twice.
    core.search_older("o".into());
    core.search_older("old-7".into());
    assert!(server.requests().is_empty());
    // One that the connection took away goes again once the server says what changed.
    core.search_older("old-8".into());
    asked(&server, SEARCH);
    server.hangs_up(&core);
    let server = online_with(&core, config());
    let synchronized = json!({"kind": "synchronized", "throughSequence": 12});
    server.says(&core, Event::Data(Route::Shell, synchronized));
    assert_eq!(asked(&server, SEARCH).1["query"], "old-8");
}

/// From a notification, a task or a link: the thread is not in the list.
#[test]
fn a_thread_that_the_list_lacks_is_looked_for() {
    let (core, server) = light();
    core.update(|app, _| app.session.select(Some("old-9".into())));
    let view = core.thread("old-9".into());
    assert!(!view.gone && !view.listed, "it may be an older one");
    let (key, input) = asked(&server, FAMILY);
    assert_eq!(input, json!({"threadId": "old-9"}));
    server.replies(&core, &key, page(vec![old(9, "p")]));
    let view = core.thread("old-9".into());
    assert!(view.listed && !view.gone);
    assert_eq!(view.title, "Thread old-9");

    // One that is nowhere is said to be gone, and not looked for again.
    core.update(|app, _| app.session.select(Some("nowhere".into())));
    let (key, _) = asked(&server, FAMILY);
    server.replies(&core, &key, page(Vec::new()));
    assert!(core.thread("nowhere".into()).gone);
    let updated = json!({"kind": "thread.updated", "sequence": 11, "location": "active",
        "thread": row("open", "p", None)});
    server.says(&core, Event::Data(Route::Shell, updated));
    assert!(server.requests().is_empty());
}

/// The one on screen comes back with the connection, whose list lacks it.
#[test]
fn the_open_thread_is_looked_for_after_a_new_list() {
    let (core, server) = light();
    core.update(|app, _| app.session.select(Some("old-9".into())));
    let (key, _) = asked(&server, FAMILY);
    server.replies(&core, &key, page(vec![old(9, "p")]));
    server.hangs_up(&core);
    let server = online_with(&core, config());
    // As `Session::open` leaves it.
    core.update(|app, _| app.session.resubscribe = app.session.selected.clone());
    server.says(&core, Event::Data(Route::Shell, trimmed()));
    assert!(!core.thread("old-9".into()).gone);
    let mut actions = server.actions.try_iter();
    let key = actions.find_map(|action| match action {
        Action::Request { key, method, .. } if method == FAMILY => Some(key),
        _ => None,
    });
    server.replies(&core, &key.expect("looked for"), page(vec![old(9, "p")]));
    assert!(core.thread("old-9".into()).listed);
    // And it is followed again.
    let mut actions = server.actions.try_iter();
    assert!(actions.any(|action| matches!(action, Action::Select(Some(id)) if id == "old-9")));
}

/// An older server gives its whole list, and knows none of these requests.
#[test]
fn a_server_that_gives_its_whole_list_is_asked_for_nothing() {
    let core = core();
    core.update(|app, _| app.session.chat = false);
    let server = online_with(&core, json!({"settings": {}}));
    server.lists(&core, json!([row("open", "p", None), old(0, "p")]));
    server.requests();
    let view = core.drawer(String::new());
    assert_eq!((view.older, view.settled_count), (None, 1));
    core.load_older(None);
    core.search_older("old".into());
    core.update(|app, _| app.session.select(Some("nowhere".into())));
    assert!(server.requests().is_empty());
    assert!(core.thread("nowhere".into()).gone);
    assert!(!core.drawer("old".into()).searching);
}

/// A temporary chat left before the app closed may be among those left out: it is still to delete.
#[test]
fn a_temporary_chat_that_the_list_lacks_is_deleted_all_the_same() {
    let (core, server) = light();
    core.update(|app, _| {
        app.session.opened_temporary("old-9");
        app.session.opened_temporary("gone");
    });
    server.says(&core, Event::Data(Route::Shell, trimmed()));
    let asked: Vec<_> = server.requests().into_iter().collect();
    let family = |id: &str| {
        let mut families = asked.iter().filter(|(_, method, _)| *method == FAMILY);
        let found = families.find(|(_, _, input)| input["threadId"] == id);
        found.expect("looked for").0.clone()
    };
    server.replies(&core, &family("gone"), page(Vec::new()));
    server.replies(&core, &family("old-9"), page(vec![old(9, "t")]));
    let deleted = server.commands();
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0]["type"], "thread.delete");
    assert_eq!(deleted[0]["threadId"], "old-9");
    let kept = core.hub.lock().session.prefs.get("temporaryChats").clone();
    assert_eq!(kept, json!([]));
}

/// Changes told one by one after a reconnection are compared once all of them came: a run that began
/// and ended meanwhile is told too, even in a new thread, and none is told twice.
#[test]
fn a_list_that_goes_on_tells_each_end_once() {
    let core = core();
    core.set_notifications(true);
    core.set_foreground(false);
    let thread = |id: &str, run: &str, ended: Option<&str>| {
        json!({"id": id, "projectId": "p", "title": id, "createdAt": CUT, "updatedAt": CUT,
            "status": if ended.is_some() { "completed" } else { "running" }, "latestRunId": run,
            "latestRunCompletedAt": ended, "activeRunId": ended.is_none().then_some(run)})
    };
    let mut told = Vec::new();
    let mut tells = |core: &Core| {
        core.tell_ends();
        told.extend(core.take_notices().into_iter().map(|notice| notice.body));
        told.sort();
        told.clone()
    };
    let before = Some("2026-12-26T09:00:00.000Z");
    let after = Some("2026-12-26T09:30:00.000Z");
    let server = online_with(&core, config());
    let list = json!([
        thread("short", "run-1", before),
        thread("long", "run-1", None)
    ]);
    server.lists(&core, list);
    assert_eq!(tells(&core), [""; 0]);
    server.hangs_up(&core);
    let server = online_with(&core, config());
    let ended = [
        thread("short", "run-2", after),
        thread("long", "run-1", after),
        thread("new", "run-1", after),
    ];
    for (sequence, thread) in (11..).zip(&ended) {
        let updated = json!({"kind": "thread.updated", "sequence": sequence, "location": "active",
            "thread": thread});
        server.says(&core, Event::Data(Route::Shell, updated));
    }
    let synchronized = json!({"kind": "synchronized", "throughSequence": 13});
    server.says(&core, Event::Data(Route::Shell, synchronized));
    assert_eq!(tells(&core), ["long", "new", "short"]);
    // Nor again with the next whole list.
    server.hangs_up(&core);
    let server = online_with(&core, config());
    server.lists(&core, json!(ended));
    assert_eq!(tells(&core), ["long", "new", "short"]);
}

/// What each drawing of the drawer costs, with every thread of a long-time user or without those
/// that are over.
#[test]
#[ignore = "a timed measure: run it alone, in release"]
fn what_the_drawer_costs_with_2300_threads() {
    let open = |n: usize| row(&format!("open-{n}"), "p", None);
    for (what, over) in [("every thread", 2_260), ("trimmed", 25)] {
        let core = core();
        core.update(|app, _| app.session.chat = false);
        let server = online_with(&core, config());
        let threads = (0..40).map(open).chain((0..over).map(|n| old(n, "p")));
        server.lists(&core, json!(threads.collect::<Vec<_>>()));
        let mut times: Vec<_> = (0..101)
            .map(|_| {
                let began = std::time::Instant::now();
                assert_eq!(core.drawer(String::new()).settled.len(), over);
                began.elapsed()
            })
            .collect();
        times.sort_unstable();
        println!("{what}: {:.3} ms", times[50].as_secs_f64() * 1e3);
    }
}
