//! What a composer shows besides its words, at the widths a window takes, in a thread and in the
//! side chat beside it.

use super::super::side_by_side::ask_in;
use super::super::subagents_page::in_sight;
use super::two_composers::{box_of, press_in, write};
use super::*;

/// Shown whole and inside the composer, or the menu above it, at every width. A picture of each
/// goes to the folder that `PLUTO_COMPOSER_SNAPSHOT_DIR` names.
#[test]
fn a_composer_shows_its_state_at_every_width() {
    let folder = std::env::var("PLUTO_COMPOSER_SNAPSHOT_DIR").ok();
    struct Scene {
        name: &'static str,
        open: fn() -> Desk,
        /// What is done in the composer of the thread, once the window has its width.
        act: fn(&mut Desk, &str),
        /// How the texts begin.
        wanted: &'static [&'static str],
    }
    let scenes = [
        Scene {
            name: "fresh",
            open: composer_commands::after_a_turn,
            act: |desk, thread| {
                composer_commands::enter(desk, thread, "/clear");
                write(desk, "Now something else");
            },
            wanted: &["Your next message starts a fresh", "Now something else"],
        },
        Scene {
            name: "fresh-plan",
            open: plan_follow_up::planned,
            act: |desk, thread| composer_commands::enter(desk, thread, "/clear"),
            wanted: &[
                "Your next message starts a fresh",
                "Write a message to start",
            ],
        },
        Scene {
            name: "commands",
            open: composer_commands::after_a_turn,
            act: |desk, thread| {
                press_in(desk, thread);
                write(desk, "/");
            },
            wanted: &["/model", "/clear"],
        },
        Scene {
            name: "suggestion",
            open: suggested_prompt::suggested,
            act: press_in,
            wanted: &["Test "],
        },
        Scene {
            name: "answer",
            open: answer_files::able,
            act: |desk, thread| {
                ask_in(desk, thread, &answer_files::which());
                answer_files::attach_image(desk, thread, "screen.png");
                answer_files::attach(desk, thread, "notes.txt", Some(Ok(())));
                answer_files::press_in(desk, thread);
                write(desk, "As in the picture");
            },
            wanted: &["Which tests?", "notes.txt", "As in the picture", "Submit"],
        },
        Scene {
            name: "mentions",
            open: mentions::stocked,
            act: |desk, thread| {
                press_in(desk, thread);
                write(desk, "Ask @plan");
            },
            wanted: &["Plan mine", "GPT Plan", "Le Plàn", "Garden"],
        },
        Scene {
            name: "instructions",
            open: mentions::stocked,
            act: |desk, thread| {
                press_in(desk, thread);
                write(desk, "Ask :");
            },
            wanted: &["Review", "Personal Skill"],
        },
    ];
    for Scene {
        name,
        open,
        act,
        wanted,
    } in scenes
    {
        for width in [1440.0, 720.0, 360.0] {
            for thread in ["a", "s"] {
                let mut desk = open();
                if thread == "a" {
                    // The panel lies over the thread in a narrow window.
                    let panel = desk.app().panels.get_mut("a").expect("a panel");
                    panel.open = false;
                }
                desk.harness.set_size(egui::vec2(width, 900.0));
                desk.steps(8);
                act(&mut desk, thread);
                desk.steps(2);
                if let Some(folder) = &folder {
                    let picture = desk.harness.render().expect("the picture");
                    let file = format!("{name}-{thread}-{width}.png");
                    let file = std::path::Path::new(folder).join(file);
                    picture.save(file).expect("the file");
                }
                let at = format!("{name} in {thread} at {width}");
                assert!(!desk.shows("widget ID"), "{at}");
                let mut place = box_of(&mut desk, thread);
                // What opens above it is no wider than it is.
                place.min.y = 0.0;
                let texts = in_sight(&desk);
                for label in wanted {
                    let mut found = texts.iter().filter(|(text, seen, whole)| {
                        text.starts_with(label) && *whole && place.contains_rect(*seen)
                    });
                    assert!(found.next().is_some(), "{at}: {label:?} in {texts:?}");
                }
            }
        }
    }
}
