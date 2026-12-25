//! What a frame may read of the thread list: a long-time user's holds thousands of threads, and
//! while an agent works the window is drawn many times a second.

use pluto_core::model::threads::reads;
use serde_json::{Value, json};

use crate::app::{App, Page, offline_harness};

/// Leads the window to a page.
type Open = fn(&mut App);

/// Frames where nothing changed, once the first ones filled what is kept.
#[test]
fn a_frame_where_nothing_changed_reads_no_thread_list() {
    let threads: Vec<Value> = (0..40)
        .map(|i| {
            json!({"id": format!("t{i}"), "projectId": if i % 4 == 0 { "c" } else { "p" },
                "title": format!("Thread {i}"), "createdAt": "2026-01-01T00:00:00.000Z",
                "updatedAt": "2026-01-01T00:00:00.000Z", "runtimeMode": "full-access",
                "modelSelection": {"instanceId": "codex", "model": "gpt"}})
        })
        .collect();
    let config = json!({"type": "snapshot", "config": {"scratchWorkspaceRoot": "/fixture/scratch", "providers": [], "settings": {},
        "environment": {"environmentId": "e", "capabilities": {"threadGroups": true,
            "threadPinning": true, "threadSettlement": true, "threadSnooze": true}}}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"},
            {"id": "c", "title": "Chats", "workspaceRoot": "/fixture/chats"}],
        "threads": threads}});
    let mut harness = offline_harness();
    let app = harness.state_mut();
    app.load_offline(&config, &shell).unwrap();
    let (connection, _actions, _events) =
        pluto_core::protocol::Connection::fake(crate::repaint(&harness.ctx));
    harness.state_mut().use_connection_for_tests(connection);
    let mut found = std::collections::BTreeMap::<(&str, String), usize>::new();
    let pages: [(&str, Open); 9] = [
        ("a new thread", |app| app.select_thread(None)),
        ("an open thread", |app| app.select_thread(Some("t1".into()))),
        ("a new chat", |app| app.set_chat_mode(true)),
        ("an open chat", |app| app.select_thread(Some("t4".into()))),
        ("usage", |app| app.page = Some(Page::Usage)),
        ("pull requests", |app| app.page = Some(Page::PullRequests)),
        ("issues", |app| app.page = Some(Page::Issues)),
        ("workflows", |app| app.page = Some(Page::Workflows)),
        ("settings", |app| app.settings_page = Some(0)),
    ];
    for (page, open) in pages {
        open(harness.state_mut());
        harness.run_steps(10);
        for read in reads::during(|| harness.step()) {
            *found.entry((page, read)).or_default() += 1;
        }
    }
    let list: String = found
        .iter()
        .map(|((page, read), times)| format!("{page}: {read}, {times} times\n"))
        .collect();
    assert!(found.is_empty(), "\n{list}");
}
