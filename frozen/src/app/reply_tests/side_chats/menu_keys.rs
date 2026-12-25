//! What Enter, Shift+Enter, Tab, the arrows and the pointer do while the composer's menu is open, in
//! a thread and in the side chat beside it. After `:`, which ends many a French sentence, Enter
//! takes nothing unless an arrow chose; in the other menus it takes the highlighted item, as
//! upstream's does.

use super::mentions::{stocked, typed};
use super::two_composers::{TURNS, text_of, write};
use super::*;
use crate::theme;

const ENTER: egui::Key = egui::Key::Enter;
const TAB: egui::Key = egui::Key::Tab;
const DOWN: egui::Key = egui::Key::ArrowDown;
const UP: egui::Key = egui::Key::ArrowUp;

/// As the menu names them, from the top.
const SKILLS: [&str; 3] = ["Debug", "Review", "Write"];

/// Both threads, with three skills that have a file.
fn skilled() -> Desk {
    let mut desk = stocked();
    let skills = SKILLS.map(|name| {
        let name = name.to_lowercase();
        json!({"name": name, "path": name, "enabled": true, "scope": "user"})
    });
    desk.app().state.config["providers"][0]["skills"] = json!(skills);
    desk.steps(2);
    desk
}

/// What left since the last call: the words of the messages, then the skills whose file is read.
fn left(desk: &mut Desk) -> (Vec<String>, Vec<String>) {
    let (mut words, mut skills) = (Vec::new(), Vec::new());
    for sent in desk.sent() {
        match sent {
            Action::Dispatch(command) => {
                words.push(command["text"].as_str().expect("words").to_owned());
            }
            Action::Request {
                method: "projects.readFile",
                payload,
                ..
            } => skills.push(payload["relativePath"].as_str().expect("a path").to_owned()),
            _ => {}
        }
    }
    (words, skills)
}

/// The skills of the menu, each with its row's place and whether it is highlighted.
fn listed(desk: &Desk) -> Vec<(String, egui::Rect, bool)> {
    let shapes = &desk.harness.output().shapes;
    let painted: Vec<egui::Rect> = shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Rect(row) if row.fill == theme::accent() => Some(row.rect),
            _ => None,
        })
        .collect();
    let rows = desk.texts().into_iter();
    rows.filter(|(text, _)| SKILLS.contains(&&**text))
        .map(|(text, place)| {
            let active = painted.iter().any(|row| row.contains_rect(place));
            (text, place, active)
        })
        .collect()
}

fn highlighted(desk: &Desk) -> Vec<String> {
    let rows = listed(desk).into_iter();
    rows.filter_map(|(name, _, active)| active.then_some(name))
        .collect()
}

/// A sentence that ends with `:`, or with a smiley that names a skill, is sent as it is: the menu
/// is open, with nothing highlighted.
#[test]
fn enter_sends_what_ends_with_a_colon() {
    for (thread, _) in TURNS {
        for text in [
            "Corrige ceci :",
            "merci :D",
            ":",
            "Please :review",
            "a :zzz",
        ] {
            let mut desk = skilled();
            typed(&mut desk, thread, text);
            left(&mut desk);
            let open = !listed(&desk).is_empty() || desk.shows("No skills found.");
            assert!(open, "{text:?} opens no menu: {:?}", desk.texts());
            assert_eq!(highlighted(&desk), [""; 0], "{text:?}");
            desk.key(ENTER, NONE);
            assert_eq!(left(&mut desk), (vec![text.to_owned()], vec![]), "{thread}");
            assert_eq!(text_of(&mut desk, thread), "");
        }
    }
}

/// With Shift, Enter is a new line: with no menu, in each of them, and whatever is highlighted.
#[test]
fn shift_enter_is_a_new_line() {
    for (thread, _) in TURNS {
        for (text, end) in [
            ("two lines", "\n"),
            ("Voici la liste :", "\n"),
            // A chip keeps a space after it.
            ("$rev", " \n"),
            ("@plan", " \n"),
            ("/rev", "\n"),
        ] {
            for arrow in [false, true] {
                let mut desk = skilled();
                typed(&mut desk, thread, text);
                if arrow && text != "two lines" {
                    desk.key(DOWN, NONE);
                }
                left(&mut desk);
                desk.key(ENTER, egui::Modifiers::SHIFT);
                let written = text_of(&mut desk, thread);
                assert_eq!(written, format!("{text}{end}"), "{thread}, arrow: {arrow}");
                assert_eq!(left(&mut desk), (vec![], vec![]), "{text:?}");
            }
        }
    }
}

/// An arrow highlights what Enter then takes; Tab takes it too, or the first when none did.
#[test]
fn an_arrow_chooses_what_enter_takes() {
    let cases: [(&[egui::Key], &str); 5] = [
        (&[], "Debug"),
        (&[DOWN], "Debug"),
        (&[DOWN, DOWN], "Review"),
        (&[UP], "Write"),
        (&[UP, DOWN], "Debug"),
    ];
    for (thread, _) in TURNS {
        for (arrows, chosen) in cases {
            for by in [ENTER, TAB] {
                if arrows.is_empty() && by == ENTER {
                    continue;
                }
                let mut desk = skilled();
                typed(&mut desk, thread, "Do :");
                let names: Vec<String> = listed(&desk).into_iter().map(|row| row.0).collect();
                assert_eq!(names, SKILLS);
                for arrow in arrows {
                    desk.key(*arrow, NONE);
                }
                let wanted: &[&str] = if arrows.is_empty() { &[] } else { &[chosen] };
                assert_eq!(highlighted(&desk), wanted, "{arrows:?}");
                left(&mut desk);
                desk.key(by, NONE);
                let read = (vec![], vec![chosen.to_lowercase()]);
                assert_eq!(left(&mut desk), read, "{arrows:?} then {by:?} in {thread}");
                assert_eq!(text_of(&mut desk, thread), "Do :");
            }
        }
    }
}

/// What an arrow chose is for the word it was chosen in: a letter more, or the next `:`, and Enter
/// sends again.
#[test]
fn a_choice_goes_with_its_word() {
    for (thread, _) in TURNS {
        for more in ["d", " puis :", " puis"] {
            let mut desk = skilled();
            typed(&mut desk, thread, "Do :");
            desk.key(DOWN, NONE);
            assert_eq!(highlighted(&desk), ["Debug"]);
            write(&mut desk, more);
            assert_eq!(highlighted(&desk), [""; 0], "{more:?}");
            left(&mut desk);
            desk.key(ENTER, NONE);
            let words = (vec![format!("Do :{more}")], vec![]);
            assert_eq!(left(&mut desk), words, "{thread}");
        }
    }
}

/// Passing over the menu of `:`, the pointer changes nothing of what Enter does; in the others it
/// moves the highlight that Enter takes.
#[test]
fn the_pointer_chooses_nothing_after_a_colon() {
    let over = |desk: &mut Desk, wanted: &str| {
        let rows = listed(desk);
        let row = rows.iter().find(|(name, ..)| name == wanted);
        let at = row.expect("its row").1.center();
        for from in [egui::vec2(3.0, 0.0), egui::Vec2::ZERO] {
            desk.harness.event(egui::Event::PointerMoved(at + from));
            desk.steps(2);
        }
    };
    for (thread, _) in TURNS {
        let mut desk = skilled();
        typed(&mut desk, thread, "Do :");
        over(&mut desk, "Review");
        assert_eq!(highlighted(&desk), [""; 0]);
        left(&mut desk);
        desk.key(ENTER, NONE);
        assert_eq!(left(&mut desk), (vec!["Do :".to_owned()], vec![]));

        let mut desk = skilled();
        typed(&mut desk, thread, "Do $e");
        let first = highlighted(&desk);
        assert_eq!(first.len(), 1);
        let (other, written) = match first[0].as_str() {
            "Review" => ("Debug", "Do $debug "),
            _ => ("Review", "Do $review "),
        };
        over(&mut desk, other);
        assert_eq!(highlighted(&desk), [other]);
        desk.key(ENTER, NONE);
        assert_eq!(text_of(&mut desk, thread), written);
    }
}

/// Tab takes an item, and the keyboard stays where it was.
#[test]
fn tab_leaves_the_keyboard_in_the_prompt() {
    let cases = [
        ("$rev", "$review "),
        ("@gpt", "model:codex/gpt "),
        ("/skill:rev", "$review "),
        // Written once the file is read.
        (":rev", ":rev"),
    ];
    for (thread, other) in TURNS {
        for (word, written) in cases {
            let mut desk = skilled();
            typed(&mut desk, thread, word);
            desk.key(TAB, NONE);
            assert_eq!(text_of(&mut desk, thread), written);
            let focused = desk.harness.ctx.memory(|memory| memory.focused());
            write(&mut desk, "k");
            assert_eq!(text_of(&mut desk, thread), format!("{written}k"));
            assert_eq!(text_of(&mut desk, other), "");
            assert_eq!(
                desk.harness.ctx.memory(|memory| memory.focused()),
                focused,
                "a key brought it back"
            );
        }
    }
}

/// A click takes the row under it, the button being held as long as a hand holds it, and the
/// keyboard stays in the prompt.
#[test]
fn a_click_takes_its_row() {
    for (thread, _) in TURNS {
        let mut desk = skilled();
        typed(&mut desk, thread, "Please $");
        let review = listed(&desk)
            .into_iter()
            .find(|(name, ..)| name == "Review")
            .expect("the skill is listed");
        let at = review.1.center();
        desk.harness.event(egui::Event::PointerMoved(at));
        desk.steps(2);
        for pressed in [true, false] {
            desk.harness.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: NONE,
            });
            // Half a second: a press held longer than egui's 0.8 is no click.
            desk.steps(2);
        }
        assert_eq!(text_of(&mut desk, thread), "Please $review ", "{thread}");
        desk.harness.event(egui::Event::Text("now".into()));
        desk.steps(2);
        assert_eq!(text_of(&mut desk, thread), "Please $review now");
    }
}

/// A price is not a skill: right after `$`, Enter sends, as it does after `:`.
#[test]
fn enter_sends_what_ends_with_a_dollar() {
    for (thread, _) in TURNS {
        let mut desk = skilled();
        typed(&mut desk, thread, "ça coûte 5 $");
        left(&mut desk);
        assert_eq!(listed(&desk).len(), 3, "the menu is open");
        assert_eq!(highlighted(&desk), [""; 0]);
        desk.key(ENTER, NONE);
        let sent = (vec!["ça coûte 5 $".to_owned()], vec![]);
        assert_eq!(left(&mut desk), sent, "{thread}");
    }
}
