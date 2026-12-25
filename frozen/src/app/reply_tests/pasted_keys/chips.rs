//! What a paste leaves in the text and what it leaves above it, and what the chips do.

use egui_kittest::kittest::Queryable;

use super::*;

const PLAIN: egui::Modifiers = egui::Modifiers {
    alt: false,
    ctrl: true,
    shift: true,
    mac_cmd: false,
    command: true,
};
const TAB: egui::Key = egui::Key::Tab;

/// Opens the popover of the chip `name`.
fn open(desk: &mut Desk, name: &str) {
    desk.click(name);
    desk.steps(2);
    let title = desk.harness.query_by_label("Key name");
    assert!(title.is_some(), "the popover of {name} is closed");
}

/// Writes `name` in the open popover.
fn rename(desk: &mut Desk, name: &str) {
    desk.key(egui::Key::A, egui::Modifiers::COMMAND);
    desk.harness.event(egui::Event::Text(name.into()));
    desk.steps(2);
}

fn is_open(desk: &Desk) -> bool {
    desk.harness.query_by_label("Key name").is_some()
}

#[test]
fn a_pasted_key_waits_above_the_text() {
    for (thread, _) in TURNS {
        let mut desk = desk();
        press_in(&mut desk, thread);
        write(&mut desk, "deploy with ");
        paste(&mut desk, &google(0));
        assert_eq!(names(&mut desk), ["GOOGLE_API_KEY"]);
        assert_eq!(text_of(&mut desk, thread), "deploy with ");
        assert!(desk.shows("GOOGLE_API_KEY") && desk.shows("Secure key"));
        is_out_of_sight(&mut desk, &google(0));
        // The field keeps the keyboard, and what is typed next goes on from there.
        write(&mut desk, "care");
        assert_eq!(text_of(&mut desk, thread), "deploy with care");
    }
}

/// The other lines go where the caret is, in place of what is selected, public variables with them.
#[test]
fn only_the_keys_leave_a_mixed_paste() {
    let mut desk = desk();
    press_in(&mut desk, "a");
    write(&mut desk, "before after");
    for _ in 0.."after".len() {
        desk.key(egui::Key::ArrowLeft, egui::Modifiers::SHIFT);
    }
    let public = format!("VITE_KEY={}", google(10));
    let lines = format!(
        "PORT=1\nMY_KEY=\"{}\"\n{public}\n{}\nend",
        google(0),
        github(1)
    );
    paste(&mut desk, &lines);
    let left = format!("before PORT=1\n{public}\nend");
    assert_eq!(text_of(&mut desk, "a"), left);
    assert_eq!(names(&mut desk), ["MY_KEY", "GITHUB_TOKEN"]);
    assert!(desk.shows("Secure all (2)"));
    for key in [google(0), github(1)] {
        is_out_of_sight(&mut desk, &key);
    }
}

/// Pasted over a selection, a key takes its place, as anything pasted.
#[test]
fn a_key_pasted_over_a_selection_removes_it() {
    let mut desk = desk();
    press_in(&mut desk, "a");
    write(&mut desk, "keep this");
    for _ in 0.." this".len() {
        desk.key(egui::Key::ArrowLeft, egui::Modifiers::SHIFT);
    }
    paste(&mut desk, &google(0));
    assert_eq!(text_of(&mut desk, "a"), "keep");
    assert_eq!(names(&mut desk), ["GOOGLE_API_KEY"]);
}

/// The selection goes once, whatever the frame reads with the paste.
#[test]
fn a_selection_is_replaced_once() {
    let left = |key: egui::Key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: NONE,
    };
    let key = |text: String| egui::Event::Paste(text);
    let cases = [
        (vec![key(google(0)), key(github(0))], "keep"),
        (vec![key(" it".into()), key(github(0))], "keep it"),
        (
            vec![key(format!(" it\n{}", google(0))), key(github(0))],
            "keep it\n",
        ),
        // The caret left the selection before the paste.
        (
            vec![left(egui::Key::ArrowRight), key(github(0))],
            "keep this",
        ),
    ];
    for (events, text) in cases {
        let mut desk = desk();
        press_in(&mut desk, "a");
        write(&mut desk, "keep this");
        for _ in 0.." this".len() {
            desk.key(egui::Key::ArrowLeft, egui::Modifiers::SHIFT);
        }
        desk.harness.input_mut().events.extend(events);
        desk.steps(4);
        assert_eq!(text_of(&mut desk, "a"), text);
        assert!(names(&mut desk).contains(&"GITHUB_TOKEN".to_owned()));
    }
}

/// egui keeps what the window sent until the next frame, which at rest may be hours away.
#[test]
fn a_pasted_key_is_wiped_from_the_frame_that_read_it() {
    let mut desk = desk();
    press_in(&mut desk, "a");
    let pasted = format!("words\n{}", google(0));
    desk.harness
        .input_mut()
        .events
        .push(egui::Event::Paste(pasted));
    desk.harness.step();
    assert_eq!(names(&mut desk).len(), 1);
    let read = desk
        .harness
        .ctx
        .input(|input| format!("{input:?} {:?}", input.raw));
    assert!(read.contains("words"), "the frame of the paste");
    assert!(!read.contains(&google(0)[8..30]));
}

#[test]
fn nothing_brings_a_key_back_in_the_text() {
    let mut desk = desk();
    press_in(&mut desk, "a");
    write(&mut desk, "one ");
    desk.steps(8);
    paste(&mut desk, &format!("two\n{}\n", google(0)));
    desk.steps(8);
    let undo = egui::Modifiers::COMMAND;
    for key in [egui::Key::Z, egui::Key::Z, egui::Key::Z, egui::Key::Y] {
        desk.key(key, undo);
        is_out_of_sight(&mut desk, &google(0));
    }
    // A chip removed is no more to be undone.
    open(&mut desk, "GOOGLE_API_KEY");
    desk.click("Remove");
    desk.steps(3);
    desk.key(egui::Key::Z, undo);
    assert_eq!(names(&mut desk), [] as [&str; 0]);
    is_out_of_sight(&mut desk, &google(0));
}

/// Ctrl+Shift+V pastes the text as it is, and so do a server that keeps no pasted key and one that
/// does not let this connection give it one.
#[test]
fn a_paste_may_stay_as_it_is() {
    let text = format!("MY_KEY={}", google(0));
    let mut desk = desk();
    press_in(&mut desk, "a");
    desk.harness
        .event_modifiers(egui::Event::Paste(text.clone()), PLAIN);
    desk.steps(3);
    assert_eq!(text_of(&mut desk, "a"), text);
    assert_eq!(names(&mut desk), [] as [&str; 0]);

    for says in [json!(null), json!(false), json!("yes")] {
        let mut desk = two();
        desk.app().state.config["pastedSecretFiles"] = says;
        paste_in(&mut desk, "a", &text);
        assert_eq!(text_of(&mut desk, "a"), text);
    }

    let mut desk = self::desk();
    let granted = json!({"authenticated": true, "scopes": ["orchestration:read"]});
    desk.app().access.set_session(&Ok(granted));
    paste_in(&mut desk, "a", &text);
    assert_eq!(text_of(&mut desk, "a"), text);
}

/// Ctrl and Shift as the paste was pressed count, not what is held by the end of a slow frame, and
/// both of them: Shift+Insert pastes on Windows.
#[test]
fn only_its_own_shortcut_keeps_a_paste_as_it_is() {
    use egui::Event::{ModifiersChanged, Paste};
    let ctrl = egui::Modifiers::COMMAND | egui::Modifiers::CTRL;
    let shift = egui::Modifiers::SHIFT;
    let enter = egui::Event::Key {
        key: ENTER,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: shift,
    };
    let key = || Paste(google(0));
    let cases = [
        // Ctrl+V, then Shift+Enter.
        (
            vec![
                ModifiersChanged(ctrl),
                key(),
                ModifiersChanged(shift),
                enter.clone(),
            ],
            true,
        ),
        (
            vec![ModifiersChanged(ctrl), key(), ModifiersChanged(PLAIN)],
            true,
        ),
        (vec![ModifiersChanged(shift), key()], true),
        (
            vec![ModifiersChanged(PLAIN), key(), ModifiersChanged(NONE)],
            false,
        ),
        (
            vec![
                ModifiersChanged(PLAIN),
                key(),
                ModifiersChanged(ctrl),
                enter,
            ],
            false,
        ),
    ];
    for (events, caught) in cases {
        let at = format!(
            "{:?}",
            events
                .iter()
                .map(|event| match event {
                    Paste(_) => "a key".to_owned(),
                    other => format!("{other:?}"),
                })
                .collect::<Vec<_>>()
        );
        let mut desk = desk();
        press_in(&mut desk, "a");
        // Read by one frame.
        desk.harness.input_mut().events.extend(events);
        desk.steps(4);
        assert_eq!(names(&mut desk).len(), usize::from(caught), "{at}");
        let inside = text_of(&mut desk, "a").contains(&google(0));
        assert_eq!(inside, !caught, "{at}");
    }
}

/// A paste large enough for a file makes one of its other lines.
#[test]
fn a_large_paste_makes_a_file_without_its_keys() {
    let mut desk = desk();
    let lines = "a line of a log\n".repeat(3_000);
    paste_in(&mut desk, "a", &format!("{lines}{}\n{lines}", google(0)));
    assert_eq!(names(&mut desk), ["GOOGLE_API_KEY"]);
    assert_eq!(text_of(&mut desk, "a"), "");
    let app = desk.app();
    let [file] = &app.composer_files[..] else {
        panic!("{} files", app.composer_files.len());
    };
    let FileSource::Pasted(bytes) = &file.source else {
        panic!("not what was pasted");
    };
    assert!(**bytes == *[&lines[..], &lines[..]].concat().as_bytes());
}

#[test]
fn a_paste_of_too_many_keys_is_refused_whole() {
    let mut desk = desk();
    let line = |n: usize| format!("KEY_{n}={}\n", google(n % 30));
    let lines = |from: usize, to: usize| (from..to).map(line).collect::<String>();
    paste_in(&mut desk, "a", &lines(0, 99));
    assert_eq!(names(&mut desk).len(), 99);
    paste(&mut desk, &format!("words\n{}", lines(99, 101)));
    assert_eq!(names(&mut desk).len(), 99);
    assert_eq!(text_of(&mut desk, "a"), "");
    assert!(desk.shows("Too many keys, so nothing was pasted"));
    paste(&mut desk, &lines(99, 100));
    assert_eq!(names(&mut desk).len(), 100);
    // The other composer has its own.
    paste_in(&mut desk, "s", &lines(0, 1));
    assert_eq!(names(&mut desk).len(), 101);
}

/// The value shows once it is asked for, and is painted alone: nothing tells it.
#[test]
fn a_chip_shows_its_key_on_demand() {
    let mut desk = desk();
    let key = google(0);
    paste_in(&mut desk, "a", &key);
    open(&mut desk, "GOOGLE_API_KEY");
    let last = &key[key.len() - 4..];
    let hidden = format!("•••• •••• {last}");
    assert!(desk.shows(&hidden));
    is_out_of_sight(&mut desk, &key);
    desk.harness.get_by_label("Show GOOGLE_API_KEY").click();
    desk.steps(3);
    assert!(desk.shows(&key) && !desk.shows(&hidden));
    assert!(!told(&desk).contains(&key[8..30]));
    // What closes it hides it again.
    desk.key(egui::Key::Escape, NONE);
    assert!(!is_open(&desk));
    is_out_of_sight(&mut desk, &key);
    open(&mut desk, "GOOGLE_API_KEY");
    assert!(desk.shows(&hidden) && !desk.shows(&key));
}

#[test]
fn a_chip_is_renamed() {
    let mut desk = desk();
    let lines = format!("ONE={}\nTWO={}", google(0), github(0));
    paste_in(&mut desk, "a", &lines);
    let saved = pasted_secrets::reference("THREE", &file(3));
    desk.app().composer = saved.clone();
    desk.steps(2);
    open(&mut desk, "ONE");
    assert!(desk.harness.query_by_label("Rename").is_none());
    // Not a name, another's, a key itself.
    for refused in ["1ONE", "ON-E", "", "TWO", "THREE", &github(5)] {
        rename(&mut desk, refused);
        let button = desk.harness.get_by_label("Rename");
        use egui_kittest::kittest::NodeT;
        assert!(button.accesskit_node().is_disabled(), "{refused:?}");
        desk.key(ENTER, NONE);
        assert_eq!(names(&mut desk), ["ONE", "TWO"], "{refused:?}");
    }
    rename(&mut desk, "MY_KEY");
    desk.key(ENTER, NONE);
    assert_eq!(names(&mut desk), ["MY_KEY", "TWO"]);
    assert!(is_open(&desk));
    // Enter left the keyboard there; the button does the same.
    rename(&mut desk, "MINE");
    desk.click("Rename");
    assert_eq!(names(&mut desk), ["MINE", "TWO"]);
    assert_eq!(text_of(&mut desk, "a"), saved);
}

/// One field takes every chip's name in turn: undoing in it does not go back to another's.
#[test]
fn undoing_in_a_name_stays_in_its_chip() {
    let mut desk = desk();
    let lines = format!("ONE={}\nTWO={}", google(0), github(0));
    paste_in(&mut desk, "a", &lines);
    open(&mut desk, "ONE");
    rename(&mut desk, "ONE_MORE");
    desk.steps(8);
    desk.key(egui::Key::Escape, NONE);
    open(&mut desk, "TWO");
    desk.steps(8);
    for _ in 0..3 {
        desk.key(egui::Key::Z, egui::Modifiers::COMMAND);
        assert!(!desk.shows("ONE_MORE"));
        assert!(
            desk.harness.query_by_label("Rename").is_none(),
            "another name"
        );
    }
}

/// The field of the name shows what it holds, and tells it: a key is not pasted there.
#[test]
fn no_key_is_pasted_in_the_name() {
    let mut desk = desk();
    paste_in(&mut desk, "a", &google(0));
    open(&mut desk, "GOOGLE_API_KEY");
    paste(&mut desk, &github(4));
    assert!(is_open(&desk));
    is_out_of_sight(&mut desk, &github(4));
    paste(&mut desk, "_2");
    desk.key(ENTER, NONE);
    assert_eq!(names(&mut desk), ["GOOGLE_API_KEY_2"]);
}

#[test]
fn a_chip_is_pasted_as_it_was_once_confirmed() {
    let mut desk = desk();
    let line = format!("export MY_KEY={} # mine", google(0));
    paste_in(&mut desk, "a", &format!("words\n{line}"));
    open(&mut desk, "MY_KEY");
    desk.click("Paste as is");
    desk.steps(2);
    let warning = "The full key will appear in your draft and chat history if you send it.";
    assert!(desk.shows(warning));
    desk.click("Cancel");
    desk.steps(2);
    assert!(is_open(&desk) && !desk.shows(warning));
    assert_eq!(names(&mut desk), ["MY_KEY"]);
    desk.click("Paste as is");
    desk.steps(2);
    desk.click("Paste as is");
    desk.steps(4);
    assert_eq!(names(&mut desk), [] as [&str; 0]);
    assert!(!is_open(&desk));
    assert_eq!(text_of(&mut desk, "a"), format!("words\n{line}"));
    // The caret is after it, and the field has the keyboard.
    write(&mut desk, "!");
    assert_eq!(text_of(&mut desk, "a"), format!("words\n{line}!"));
}

/// The confirmation lies under the pointer that asked for it.
#[test]
fn a_double_click_confirms_nothing() {
    let mut desk = Desk::by_steps_of(0.02);
    keeps_keys(&mut desk);
    paste_in(&mut desk, "a", &google(0));
    open(&mut desk, "GOOGLE_API_KEY");
    desk.click("Paste as is");
    desk.click("Paste as is");
    assert!(desk.shows("Cancel"));
    assert_eq!(names(&mut desk).len(), 1);
    // Longer than between the two presses of a double click.
    desk.steps(30);
    desk.click("Paste as is");
    desk.steps(4);
    assert_eq!(names(&mut desk).len(), 0);
}

/// The key that opens the popover, or asks to paste, answers neither while it is held.
#[test]
fn the_chips_are_reached_and_answered_by_keyboard() {
    let mut desk = desk();
    paste_in(&mut desk, "a", &google(0));
    let focused = |desk: &Desk, label: &str| {
        use egui_kittest::kittest::NodeT;
        let node = desk.harness.query_all_by(|node| node.is_focused()).next();
        node.and_then(|node| node.accesskit_node().label())
            .is_some_and(|at| at == label)
    };
    let go_to = |desk: &mut Desk, label: &str, way: egui::Modifiers| {
        for _ in 0..5 {
            if focused(desk, label) {
                return;
            }
            desk.key(TAB, way);
        }
        panic!("the keyboard does not reach {label}");
    };
    let press = |desk: &mut Desk, repeat: bool| {
        desk.harness.event(egui::Event::Key {
            key: ENTER,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: NONE,
        });
        desk.steps(2);
    };
    let release = |desk: &mut Desk| {
        desk.harness.event(egui::Event::Key {
            key: ENTER,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: NONE,
        });
        desk.steps(2);
    };
    // Back from the text.
    go_to(&mut desk, "GOOGLE_API_KEY", egui::Modifiers::SHIFT);
    press(&mut desk, false);
    assert!(is_open(&desk) && focused(&desk, "Key name"));
    press(&mut desk, true);
    assert!(is_open(&desk) && focused(&desk, "Key name"));
    release(&mut desk);
    desk.key(egui::Key::Escape, NONE);
    assert!(!is_open(&desk) && focused(&desk, "GOOGLE_API_KEY"));

    press(&mut desk, false);
    release(&mut desk);
    go_to(&mut desk, "Paste as is", NONE);
    press(&mut desk, false);
    press(&mut desk, true);
    // The choice that changes nothing has the keyboard.
    assert!(focused(&desk, "Cancel"));
    assert_eq!(names(&mut desk).len(), 1);
    release(&mut desk);
    go_to(&mut desk, "Paste as is", NONE);
    press(&mut desk, false);
    desk.steps(3);
    assert_eq!(names(&mut desk).len(), 0);
    // The field has the keyboard again, and the press that is still held does not send.
    press(&mut desk, true);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert_eq!(text_of(&mut desk, "a"), google(0));
    release(&mut desk);
    desk.key(ENTER, NONE);
    assert_eq!(desk.commands_of("message.dispatch").len(), 1);
}

/// The popover goes with the thread that showed it, and leaves the keyboard alone after.
#[test]
fn a_popover_closes_with_its_thread() {
    let mut desk = desk();
    paste_in(&mut desk, "a", &google(0));
    open(&mut desk, "GOOGLE_API_KEY");
    desk.select("b");
    assert!(!is_open(&desk) && !desk.shows("GOOGLE_API_KEY"));
    assert!(!desk.app().menu_open());
    desk.select("a");
    assert!(!is_open(&desk) && desk.shows("GOOGLE_API_KEY"));
}

/// A name that is in the message already is to be replaced or changed before anything leaves.
#[test]
fn two_keys_of_one_name_wait_for_a_choice() {
    // In two chips: the one that came first gives way.
    let mut desk = desk();
    paste_in(&mut desk, "a", &format!("{}\n{}", google(0), google(1)));
    assert_eq!(names(&mut desk), ["GOOGLE_API_KEY"; 2]);
    desk.click("Secure all (2)");
    assert_eq!(storing(&mut desk), []);
    assert_eq!(desk.app().composer_block(false), Some(DUPLICATES));
    // The second of the two is drawn last, and `click` presses that one.
    open(&mut desk, "GOOGLE_API_KEY");
    assert!(desk.shows("Duplicate key name"));
    desk.click("Replace existing");
    desk.steps(3);
    assert_eq!(names(&mut desk), ["GOOGLE_API_KEY"]);
    assert!(is_open(&desk) && !desk.shows("Duplicate key name"));
    desk.key(egui::Key::Escape, NONE);
    desk.click("Secure key");
    assert_eq!(storing(&mut desk)[0].1["value"], google(1));

    // One in the text already, twice: its first reference goes, then the other.
    let mut desk = self::desk();
    let saved = pasted_secrets::reference("GOOGLE_API_KEY", &file(1));
    desk.app().composer = format!("use {saved} and {saved}!");
    desk.steps(2);
    paste_in(&mut desk, "a", &google(0));
    for left in [format!("use  and {saved}!"), "use  and !".to_owned()] {
        assert_eq!(desk.app().composer_block(false), Some(DUPLICATES));
        if !is_open(&desk) {
            open(&mut desk, "GOOGLE_API_KEY");
        }
        desk.click("Replace existing");
        desk.steps(3);
        assert_eq!(text_of(&mut desk, "a"), left);
    }
    assert_eq!(desk.app().composer_block(false), Some(PENDING));
}

/// Many chips scroll in three rows, and the button stays in sight.
#[test]
fn many_chips_leave_room_to_write() {
    for width in [360.0, 1440.0] {
        let mut desk = desk();
        desk.harness.set_size(egui::vec2(width, 900.0));
        desk.steps(3);
        // On a narrow window the side chat takes the whole of it.
        let thread = if width < 700.0 { "s" } else { "a" };
        let line = |n: usize| format!("A_LONG_NAME_OF_A_KEY_{n}={}\n", google(n % 30));
        let lines: String = (0..40).map(line).collect();
        paste_in(&mut desk, thread, &lines);
        assert_eq!(names(&mut desk).len(), 40);
        let place = box_of(&mut desk, thread);
        assert!(place.height() < 320.0, "{width}: {place:?}");
        let texts = desk.texts();
        let button = texts.iter().find(|(text, _)| text == "Secure all (40)");
        assert!(
            place.contains_rect(button.expect("the button").1),
            "{width}"
        );
        press_in(&mut desk, thread);
        write(&mut desk, "words");
        assert_eq!(text_of(&mut desk, thread), "words");
    }
}
