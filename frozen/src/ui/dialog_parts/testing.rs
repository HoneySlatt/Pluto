//! What the tests about other machines share: a client whose server links machines, and a thread
//! open in it.

use eframe::egui::Vec2;
use pluto_core::access::{ACCESS_READ, ACCESS_WRITE};
use serde_json::{Value, json};

use crate::ui::settings_parts::testing::Client;

/// Those of a connection paired today.
pub const ALL: &[&str] = &[
    "orchestration:read",
    "orchestration:operate",
    "terminal:read",
    "terminal:operate",
    "filesystem:read",
    ACCESS_READ,
    ACCESS_WRITE,
    "relay:configure",
];
pub const SIZE: Vec2 = Vec2::new(1440.0, 1000.0);
const AT: &str = "2026-12-24T10:00:00.000Z";

/// `value` with `fields` over its own.
pub fn with(mut value: Value, fields: Value) -> Value {
    for (key, field) in fields.as_object().expect("fields") {
        value[key] = field.clone();
    }
    value
}

/// A client without an open page or thread, before a server that links machines.
pub fn client(prefix: &'static str, size: Vec2, permissions: &[&str]) -> Client {
    let mut client = Client::new(prefix, size, Some(permissions));
    let config = &mut client.app().state.config;
    config["environment"]["capabilities"]["peerLinks"] = json!(true);
    config["providers"] =
        json!([{"instanceId": "codex", "driver": "codex", "displayName": "Codex"}]);
    client.steps(2);
    client
}

/// The thread `t` as the list of threads has it, beside another one.
pub fn list_thread(client: &mut Client, fields: Value) {
    let row = |id: &str| {
        json!({"id": id, "projectId": "p", "title": format!("Thread {id}"), "createdAt": AT,
            "updatedAt": AT, "modelSelection": {"instanceId": "codex", "model": "gpt"},
            "runtimeMode": "full-access"})
    };
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
        "threads": [with(row("t"), fields), row("other")]}});
    client.app().state.shell(&shell).expect("the list loads");
    client.steps(3);
}

/// Opens the thread `t`, whose turns hold `items`, and reads it.
pub fn open_thread(client: &mut Client, fields: Value, items: &[Value]) {
    list_thread(client, fields);
    client.app().select_thread(Some("t".into()));
    fill_thread(client, items);
    client.read();
}

/// The open thread `t` as the server now sends it.
pub fn fill_thread(client: &mut Client, items: &[Value]) {
    let visible = items.iter().enumerate().map(|(position, item)| {
        json!({"position": position, "visibility": "local", "sourceThreadId": "t",
            "sourceItemId": item["id"], "item": item})
    });
    let visible: Vec<_> = visible.collect();
    let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": {
        "thread": {"id": "t"}, "turnItems": items, "visibleTurnItems": visible,
        "runtimeRequests": []}});
    let state = &mut client.app().state;
    state.thread("t", &snapshot).expect("the thread loads");
    client.steps(4);
}

/// What the agent of the thread `t` asks, of this `kind`.
pub fn request(kind: &str, fields: Value) -> Value {
    let item = json!({"id": "i", "threadId": "t", "type": kind, "ordinal": 1,
        "status": "waiting", "title": "Asked", "startedAt": AT, "updatedAt": AT});
    with(item, fields)
}
