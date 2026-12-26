//! Formulas are typeset in chats unless their owner says no, and in code threads once asked.

use super::*;
use crate::ui::math::{kept, waiting};

const OF_CODE: &str = "mathRenderingEnabled";
const OF_CHATS: &str = "chatMathRenderingEnabled";

/// Whether the thread's answer shows its formula typeset, not as it is written.
fn typeset(desk: &mut Desk, thread: &str) -> bool {
    desk.select(thread);
    let answer = "The area is $x^2$ here.";
    let messages = vec![
        said(thread, "r", "u", "What is the area?"),
        said(thread, "r", "a", answer),
    ];
    content(desk, thread, talk(thread, messages));
    for _ in 0..2_000 {
        desk.steps(1);
        if waiting(&desk.harness.ctx) == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    desk.steps(3);
    assert!(desk.shows("The area is"), "{:?}", desk.texts());
    !desk.shows("$x^2$")
}

/// In a chat, a temporary one and a project's; in a code thread its owner's choice, which is no.
/// Nothing is typeset where it is not shown.
#[test]
fn chats_show_formulas_and_code_threads_as_before() {
    let mut desk = chats(vec![
        titled("k", "chats", "Kitchen"),
        titled("t", "temporary", "Trash"),
        titled("o", "open", "Outings"),
    ]);
    desk.app().client_settings["plutoMode"] = json!("code");
    assert!(!typeset(&mut desk, "a"), "a code thread");
    assert_eq!(kept(&desk.harness.ctx), 0);
    for chat in ["k", "t", "o"] {
        assert!(typeset(&mut desk, chat), "{chat}");
    }
    // Each has its own answer to the question.
    desk.app().client_settings[OF_CHATS] = json!(false);
    assert!(!typeset(&mut desk, "k"));
    desk.app().client_settings[OF_CODE] = json!(true);
    assert!(!typeset(&mut desk, "k"));
    assert!(typeset(&mut desk, "a"));
}

/// The server gone, what is read does not turn back into TeX.
#[test]
fn formulas_stay_while_the_server_is_away() {
    let mut desk = chats(vec![titled("k", "chats", "Kitchen")]);
    assert!(typeset(&mut desk, "k"));
    desk.receive(Event::Disconnected("gone".into()));
    desk.steps(3);
    assert!(!desk.shows("$x^2$"), "{:?}", desk.texts());
}

/// The settings file of an earlier version holds the old key whether its owner chose it or not: it
/// says nothing of chats.
#[test]
fn an_earlier_settings_file_leaves_them_on_in_chats() {
    let folder = std::env::temp_dir().join(format!("pluto-math-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join("client-settings.json");
    let mut desk = chats(vec![titled("k", "chats", "Kitchen")]);
    for (saved, wanted) in [
        (json!({OF_CODE: false}), true),
        (json!({}), true),
        (json!({OF_CODE: false, OF_CHATS: false}), false),
        (json!({OF_CODE: true, OF_CHATS: false}), false),
    ] {
        std::fs::write(&path, saved.to_string()).expect("the file");
        let mode = desk.app().client_settings["plutoMode"].take();
        desk.app().client_settings = crate::ui::settings::load_client_settings(Some(&path));
        desk.app().client_settings["plutoMode"] = mode;
        assert_eq!(typeset(&mut desk, "k"), wanted, "{saved}");
    }
    std::fs::remove_dir_all(folder).expect("the folder goes");
}
