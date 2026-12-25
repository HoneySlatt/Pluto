//! A project's files over a connection that drops, and over another server, which may hold the same
//! folder: what was read is of one machine, and what was typed is written there and nowhere else.

use super::*;
use crate::app::Screen;

const FIRST: &str = "http://127.0.0.1:1";
const SECOND: &str = "http://127.0.0.1:2";

/// Another server is connected to, with a project in the same folder.
fn change(desk: &mut Desk, server: &str) {
    desk.receive(Event::Disconnected("gone".into()));
    desk.app().change_server();
    let left = desk.app().connect.server.clone();
    desk.app().shell_server = Some(left);
    desk.app().connect.server = server.into();
    // As `connect_now`, but for its connection.
    desk.app().forget_server();
    desk.connect();
    desk.app().screen = Screen::Main;
    desk.load();
    desk.open("a", json!({}));
    desk.app().workspace_catalogs_answered();
    desk.steps(3);
}

fn asked(desk: &mut Desk, wanted: &str) -> Vec<(String, Value)> {
    let requests = desk.requests().into_iter();
    let wanted = requests.filter(|(_, method, _)| *method == wanted);
    wanted.map(|(key, _, payload)| (key, payload)).collect()
}

/// Opens `notes.md`, and gives `text` to whoever reads it: how many times it was asked for.
fn open_notes(desk: &mut Desk, text: &str) -> usize {
    desk.app().open_file("notes.md".into());
    desk.steps(3);
    let mut reads = asked(desk, "projects.readFile");
    // Not those of the project's design.
    reads.retain(|(_, payload)| payload["relativePath"] == "notes.md");
    for (key, _) in &reads {
        let answer = json!({"relativePath": "notes.md", "contents": text, "byteLength": text.len(),
            "truncated": false});
        desk.receive(Event::Data(Route::Rpc(key.clone()), answer));
    }
    desk.steps(3);
    reads.len()
}

/// Clicks in the file and types at its start.
fn type_in(desk: &mut Desk, shown: &str, typed: &str) {
    let texts = desk.texts();
    let line = texts.iter().find(|(text, _)| text.contains(shown));
    let (_, line) = line.unwrap_or_else(|| panic!("{shown:?} is not shown: {texts:?}"));
    desk.click_at(line.left_center() + egui::vec2(1.0, 0.0));
    desk.steps(2);
    desk.harness.event(egui::Event::Text(typed.into()));
    desk.steps(2);
}

/// What was written once the 500 ms that a save waits are over.
fn written(desk: &mut Desk) -> Vec<(String, String)> {
    std::thread::sleep(std::time::Duration::from_millis(520));
    desk.steps(3);
    let writes = asked(desk, "projects.writeFile").into_iter();
    writes
        .map(|(key, payload)| {
            (
                key,
                payload["contents"].as_str().expect("a text").to_owned(),
            )
        })
        .collect()
}

fn texts_of(writes: &[(String, String)]) -> Vec<&str> {
    writes.iter().map(|(_, text)| text.as_str()).collect()
}

#[test]
fn a_file_is_read_on_the_server_it_is_shown_for() {
    let mut desk = Desk::new();
    assert_eq!(open_notes(&mut desk, "of the first machine"), 1);
    change(&mut desk, SECOND);
    assert_eq!(open_notes(&mut desk, "of the second machine"), 1);
    assert!(desk.shows("of the second machine"));
    assert!(!desk.shows("of the first machine"));
}

#[test]
fn an_edit_waits_for_its_own_server() {
    let mut desk = Desk::new();
    open_notes(&mut desk, "of the first machine");
    type_in(&mut desk, "of the first machine", "Words ");
    change(&mut desk, SECOND);
    assert!(desk.shows("notes.md is not saved"), "{:?}", desk.texts());
    open_notes(&mut desk, "of the second machine");
    assert_eq!(written(&mut desk), []);
    type_in(&mut desk, "of the second machine", "Other words ");
    let writes = written(&mut desk);
    assert_eq!(texts_of(&writes), ["Other words of the second machine"]);
    desk.receive(Event::Data(Route::Rpc(writes[0].0.clone()), json!({})));

    change(&mut desk, FIRST);
    let writes = written(&mut desk);
    assert_eq!(texts_of(&writes), ["Words of the first machine"]);
}

/// A save on its way when the connection drops may not have arrived: it leaves again.
#[test]
fn an_edit_is_saved_again_after_a_lost_connection() {
    let mut desk = Desk::new();
    open_notes(&mut desk, "of the first machine");
    type_in(&mut desk, "of the first machine", "Words ");
    assert_eq!(written(&mut desk).len(), 1);
    desk.receive(Event::Disconnected("gone".into()));
    type_in(&mut desk, "Words of the first machine", "More ");
    assert_eq!(written(&mut desk), [], "there is no connection");
    assert!(!desk.shows("Not connected"), "{:?}", desk.texts());
    desk.connect();
    let writes = written(&mut desk);
    assert_eq!(writes.len(), 1);
    assert!(writes[0].1.contains("More ") && writes[0].1.contains("Words "));
}

/// The answer to a read is lost with the connection: the file is read again, not awaited for ever.
#[test]
fn a_file_is_read_again_after_a_lost_connection() {
    let mut desk = Desk::new();
    desk.app().open_file("notes.md".into());
    desk.steps(3);
    assert_eq!(asked(&mut desk, "projects.readFile").len(), 1);
    assert!(desk.shows("Loading file"));
    desk.drop_connection();
    assert_eq!(open_notes(&mut desk, "of the first machine"), 1);
    assert!(desk.shows("of the first machine"));
    // What came is not asked for again.
    desk.drop_connection();
    assert_eq!(asked(&mut desk, "projects.readFile").len(), 0);
}
