//! API keys pasted in a composer: out of its text from the paste to the reference that stands for
//! each, in every composer and wherever its answer finds it. The keys are made up, and put together
//! at run time: no scanner may take these files for a leak.

use pluto_core::pasted_secrets;

use super::side_by_side::{ask_in, command_waits_in, list, unlist};
use super::side_chats::two_composers::{TURNS, both_run, box_of, of, text_of, two, write};
use super::*;

mod asked;
mod chips;
mod large;
mod leaks;
mod pictures;
mod stored;

const ENTER: egui::Key = egui::Key::Enter;
const PENDING: &str = "Secure or remove pending keys before sending.";
const DUPLICATES: &str = "Resolve duplicate key names before sending.";
const NOT_SECURED: &str = "Could not secure all keys. Try again.";

/// `length` characters as random as a key's, another series for each `seed`.
fn random(seed: usize, length: usize) -> String {
    let series = "aB3dEF5gH7jK9mN1pQ2rS4tU6vW8xY0zA".repeat(9);
    series[seed..seed + length].to_owned()
}

fn google(seed: usize) -> String {
    format!("AI{}{}", "za", random(seed, 35))
}

fn github(seed: usize) -> String {
    format!("gh{}{}", "p_", random(seed, 36))
}

/// The server keeps the keys pasted in the composer.
fn keeps_keys(desk: &mut Desk) {
    desk.app().state.config["pastedSecretFiles"] = json!(true);
}

/// The thread `a` and its side chat, on a server that keeps pasted keys.
fn desk() -> Desk {
    let mut desk = two();
    keeps_keys(&mut desk);
    desk
}

/// Puts the caret in the field of `thread`, under its chips.
fn press_in(desk: &mut Desk, thread: &str) {
    let place = box_of(desk, thread);
    desk.click_at(place.left_bottom() + egui::vec2(37.0, -72.0));
}

fn paste(desk: &mut Desk, text: &str) {
    desk.harness.event(egui::Event::Paste(text.into()));
    desk.steps(3);
}

/// Pastes `text` in the field of `thread`.
fn paste_in(desk: &mut Desk, thread: &str, text: &str) {
    press_in(desk, thread);
    paste(desk, text);
}

/// The names of the keys that wait, in every composer.
fn names(desk: &mut Desk) -> Vec<String> {
    let names = desk.app().pasted_keys.names();
    names.into_iter().map(str::to_owned).collect()
}

/// What `secrets.storePasted` was asked since the last call: each request's key and what it says.
fn storing(desk: &mut Desk) -> Vec<(String, Value)> {
    let requests = desk.requests().into_iter();
    let stored = requests.filter(|(_, method, _)| *method == "secrets.storePasted");
    stored.map(|(key, _, payload)| (key, payload)).collect()
}

/// A file of the server's for a pasted key.
fn file(number: u32) -> String {
    format!("/data/secrets/files/{number:032x}")
}

fn kept(desk: &mut Desk, request: &str, file: &str) {
    let route = Route::Rpc(request.to_owned());
    desk.receive(Event::Data(route, json!({"file": file})));
}

fn refuse(desk: &mut Desk, request: &str, why: &str) {
    desk.receive(Event::Failed(Route::Rpc(request.to_owned()), why.into()));
}

/// Everything told to a screen reader.
fn told(desk: &Desk) -> String {
    use egui_kittest::kittest::{NodeT, Queryable};
    let nodes = desk.harness.query_all_by(|_| true);
    let nodes = nodes.map(|node| format!("{:?}\n", node.accesskit_node().data()));
    let told: String = nodes.collect();
    assert!(told.contains("Label") || told.contains("Button"), "no tree");
    told
}

/// No part of `key` is anywhere but in its chip: not in a text, on the screen, in what a screen
/// reader is told, in the drafts to save, nor in what left for the server.
fn is_out_of_sight(desk: &mut Desk, key: &str) {
    // Its middle: neither its prefix, which its kind shares, nor the four that its popover shows.
    let part = &key[8..key.len() - 4];
    let shown = desk.texts();
    assert!(!shown.iter().any(|(text, _)| text.contains(part)), "shown");
    assert!(!told(desk).contains(part), "told");
    assert!(!desk.app().composer.contains(part), "in the text");
    let settings = desk.app().client_settings_path.take();
    desk.app().client_settings_path = Some("/fixture/settings.json".into());
    let (_, drafts) = desk.app().drafts_text().expect("a path");
    desk.app().client_settings_path = settings;
    assert!(!drafts.contains(part), "in the drafts");
    let left = desk.sent().into_iter().map(|action| match action {
        Action::Dispatch(said)
        | Action::Request { payload: said, .. }
        | Action::Stream { payload: said, .. } => said.to_string(),
        _ => String::new(),
    });
    assert!(!left.collect::<String>().contains(part), "sent");
}
