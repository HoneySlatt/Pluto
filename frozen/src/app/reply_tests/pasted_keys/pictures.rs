//! The chips and their popover at the widths a window takes.

use egui_kittest::kittest::Queryable;

use super::super::subagents_page::in_sight;
use super::*;

/// A window `width` wide on a prompt being written, and the thread that is on screen.
fn writing(width: f32) -> (Desk, &'static str) {
    let mut desk = desk();
    desk.harness.set_size(egui::vec2(width, 900.0));
    desk.steps(4);
    // In a narrow window the side chat is over its parent.
    let covered = desk.app().main_composer_covered();
    let thread = if covered { "s" } else { "a" };
    press_in(&mut desk, thread);
    write(&mut desk, "Deploy the site with these");
    (desk, thread)
}

/// Three keys, two of which have the same name.
fn three(desk: &mut Desk) {
    let lines = [google(0), github(0), format!("GITHUB_TOKEN={}", github(1))];
    paste(desk, &format!("DEPLOY_KEY={}", lines.join("\n")));
}

/// One scene: its name, what it does, and the texts it must show whole.
type Scene = (&'static str, fn(&mut Desk, &str), &'static [&'static str]);

const SCENES: [Scene; 7] = [
    (
        "chips",
        |desk, _| three(desk),
        &["DEPLOY_KEY", "GITHUB_TOKEN", "Secure all (3)"],
    ),
    (
        "details",
        |desk, _| {
            three(desk);
            desk.click("DEPLOY_KEY");
        },
        &[
            "\u{2022}\u{2022}",
            "Kept out of chat",
            "Remove",
            "Paste as is",
        ],
    ),
    (
        "revealed",
        |desk, _| {
            // As long as OpenAI's of a project.
            let half = random(0, 74);
            let key = format!("sk-pr{}-{half}T3Blb{}{half}", "oj", "kFJ");
            paste(desk, &key);
            desk.click("OPENAI_API_KEY");
            desk.steps(2);
            desk.harness.get_by_label("Show OPENAI_API_KEY").click();
        },
        &["sk-proj", "Kept out of chat", "Remove", "Paste as is"],
    ),
    (
        "duplicate",
        |desk, _| {
            three(desk);
            desk.click("GITHUB_TOKEN");
        },
        &["Duplicate key name", "Replace existing", "Remove"],
    ),
    (
        "confirm",
        |desk, _| {
            three(desk);
            desk.click("DEPLOY_KEY");
            desk.steps(2);
            desk.click("Paste as is");
        },
        &["The full key will appear", "Cancel", "Paste as is"],
    ),
    (
        "question",
        |desk, thread| {
            let asked = json!({"id": "q", "header": "Deployment", "question": "Which key is it?",
                "options": [{"label": "The site's", "description": "It publishes the pages"}]});
            // What is typed holds the question back for a while.
            of(desk, thread, |app| app.typing_guard = Default::default());
            ask_in(desk, thread, &asked);
            press_in(desk, thread);
            paste(desk, &google(0));
        },
        &["GOOGLE_API_KEY", "Secure key", "Submit"],
    ),
    (
        "many",
        |desk, _| {
            let line = |n: usize| format!("SERVICE_{n}_KEY={}\n", google(n));
            paste(desk, &(0..30).map(line).collect::<String>());
        },
        &["SERVICE_0_KEY", "Secure all (30)"],
    ),
];

/// Each says what it must at every width, whole and inside the window. A picture of each goes to
/// the folder that `PLUTO_KEYS_SNAPSHOT_DIR` names.
#[test]
fn the_keys_fit_every_width() {
    let folder = std::env::var("PLUTO_KEYS_SNAPSHOT_DIR").ok();
    for (name, act, wanted) in SCENES {
        for width in [1440.0, 720.0, 360.0] {
            let (mut desk, thread) = writing(width);
            act(&mut desk, thread);
            desk.steps(4);
            let at = format!("{name} at {width}");
            assert!(!desk.shows("widget ID"), "{at}");
            let texts = in_sight(&desk);
            for label in wanted {
                let found = texts.iter().any(|(text, place, whole)| {
                    let inside = place.left() >= 0.0 && place.right() <= width;
                    text.starts_with(label) && *whole && inside
                });
                assert!(found, "{at}: {label:?} in {texts:?}");
            }
            if let Some(folder) = &folder {
                let picture = desk.harness.render().expect("the picture");
                let file = std::path::Path::new(folder).join(format!("{name}-{width}.png"));
                picture.save(file).expect("the file");
            }
        }
    }
}
