//! Side chats, from the word that starts one to the tab that ends it. A server that has them is
//! faked: what the client sends is read, and each answer is given by hand.

use super::side_by_side::{child, list, unlist};
use super::*;
use crate::app::PanelTab;

mod answer_files;
mod answers_being_read;
mod answers_picked;
mod apart;
mod composer_commands;
mod composer_widths;
mod keys;
mod late_files;
mod mentions;
mod menu_keys;
mod plan_follow_up;
mod started;
mod suggested_prompt;
mod tab;
pub(super) mod two_composers;
mod unfinished;

/// The row of `id`, a side chat of `parent` that nobody used.
fn chat(id: &str, parent: &str) -> Value {
    let mut chat = row(id);
    chat["title"] = json!(format!("Aside {id}"));
    chat["lineage"] = json!({"parentThreadId": parent, "relationshipToParent": "fork",
        "rootThreadId": parent, "sideChat": true});
    chat
}

/// The same once its first message was sent.
fn used(id: &str, parent: &str) -> Value {
    let mut chat = chat(id, parent);
    chat["latestUserMessageAt"] = json!(AT);
    chat
}

fn offer(desk: &mut Desk) {
    let environment = &mut desk.app().state.config["environment"];
    environment["environmentId"] = json!("e");
    environment["capabilities"]["sideChats"] = json!(true);
}

/// The window on the thread `a`, on a server that has side chats.
fn desk() -> Desk {
    let mut desk = Desk::new();
    offer(&mut desk);
    desk
}

/// The one command that left since the last call.
fn command(desk: &mut Desk) -> Value {
    let mut sent = desk.commands();
    assert_eq!(sent.len(), 1, "{sent:?}");
    sent.remove(0)
}

/// Types `text` in the empty main composer and sends it.
fn send(desk: &mut Desk, text: &str) {
    desk.app().composer.clear();
    desk.steps(1);
    desk.click_composer();
    desk.harness.event(egui::Event::Text(text.into()));
    desk.steps(2);
    desk.key(egui::Key::Enter, NONE);
}

/// The fork that leaves once `text` is sent from the main composer.
fn fork(desk: &mut Desk, text: &str) -> Value {
    send(desk, text);
    let fork = command(desk);
    assert_eq!(fork["type"], "thread.fork", "{fork}");
    fork
}

fn target(fork: &Value) -> String {
    fork["targetThreadId"].as_str().expect("a thread").into()
}

/// The server makes the fork, and lists it.
fn made(desk: &mut Desk, fork: &Value) -> String {
    let id = target(fork);
    let parent = fork["sourceThreadId"].as_str().expect("a source");
    desk.answer(fork, None);
    list(desk, chat(&id, parent));
    id
}

/// The threads in the tabs of `thread`'s panel, and the one that is shown.
fn tabs(desk: &mut Desk, thread: &str) -> (Vec<String>, Option<String>) {
    let id = |tab: &PanelTab| match tab {
        PanelTab::Thread { id } => Some(id.clone()),
        _ => None,
    };
    let Some(panel) = desk.app().panels.get(thread) else {
        return (Vec::new(), None);
    };
    let shown = panel.active_tab().filter(|_| panel.open).and_then(id);
    (panel.tabs.iter().filter_map(id).collect(), shown)
}

/// `chat` in the only tab of `thread`, shown.
fn beside(chat: &str) -> (Vec<String>, Option<String>) {
    (vec![chat.to_owned()], Some(chat.to_owned()))
}

fn nowhere() -> (Vec<String>, Option<String>) {
    (Vec::new(), None)
}

/// What is typed goes to the field that has the keyboard: here the panel's composer.
fn typed_in_panel(desk: &mut Desk) -> Option<String> {
    desk.harness.event(egui::Event::Text("k".into()));
    desk.steps(2);
    let main = desk.app().composer.clone();
    assert!(!main.ends_with('k'), "typed in the main composer");
    desk.app().in_panel_pane(|app| app.composer.clone())
}

/// Puts the caret in the panel's composer.
fn click_panel_composer(desk: &mut Desk) {
    let rect = desk.app().in_panel_pane(|app| app.composer_rect);
    let rect = rect.flatten().expect("the panel's composer is drawn");
    desk.click_at(rect.min + egui::vec2(37.0, 25.0));
}

fn panel_text(desk: &mut Desk) -> String {
    let text = desk.app().in_panel_pane(|app| app.composer.clone());
    text.expect("a thread in the panel")
}

/// A deletion that the server refuses if the side chat was used.
fn if_unused(command: &Value, id: &str) {
    let mut command = command.clone();
    let sent = command.as_object_mut().expect("a command");
    assert!(sent.remove("commandId").is_some_and(|id| id.is_string()));
    assert_eq!(
        command,
        json!({"type": "thread.delete", "threadId": id, "onlyIfUnused": true})
    );
}

/// The drafts as they are on the disk once the client saved them.
fn saved(desk: &mut Desk) -> Value {
    desk.app().client_settings_path = Some("/nonexistent/settings.json".into());
    let (_, text) = desk.app().drafts_text().expect("a path");
    desk.app().client_settings_path = None;
    serde_json::from_str(&text).expect("the drafts")
}
