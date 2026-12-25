//! A whole life with pasted keys, in a program of its own whose files and output are searched for
//! them.

use egui_kittest::kittest::Queryable;

use super::*;
use crate::app::App;

/// The folder of that program's files.
const FOLDER: &str = "PLUTO_PASTED_KEYS_FOLDER";
/// What it prints once it did everything.
const DONE: &str = "lived with its keys";

/// Every file under `folder`.
fn files(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
    let entries = std::fs::read_dir(folder).expect("a folder");
    let paths = entries.map(|entry| entry.expect("an entry").path());
    let inside = paths.flat_map(|path| {
        if path.is_dir() {
            files(&path)
        } else {
            vec![path]
        }
    });
    inside.collect()
}

/// The keys of [`live`], and the words written beside them.
fn keys() -> [String; 6] {
    [
        google(0),
        github(0),
        google(2),
        github(3),
        google(4),
        github(5),
    ]
}

fn holds(bytes: &[u8], part: &str) -> bool {
    bytes
        .windows(part.len())
        .any(|window| window == part.as_bytes())
}

/// Once in every state a key goes through, nothing the program wrote or said holds any of it.
#[test]
fn no_file_and_no_line_of_the_log_holds_a_key() {
    if let Some(folder) = std::env::var_os(FOLDER) {
        live(std::path::Path::new(&folder));
        println!("{DONE}");
        return;
    }
    let folder = std::env::temp_dir().join(format!("pluto-keys-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let test = std::thread::current();
    let program = std::env::current_exe().expect("this program");
    let run = std::process::Command::new(program)
        .args([test.name().expect("a name"), "--exact", "--nocapture"])
        .env(FOLDER, &folder)
        .env("HOME", &folder)
        .env("XDG_CONFIG_HOME", folder.join("config"))
        .env("XDG_CACHE_HOME", folder.join("cache"))
        .env("XDG_DATA_HOME", folder.join("data"))
        .env("XDG_STATE_HOME", folder.join("state"))
        .env("TMPDIR", &folder)
        .env("RUST_LOG", "trace")
        .env("RUST_BACKTRACE", "full")
        .output()
        .expect("it runs");
    let written = files(&folder);
    let mut found = Vec::new();
    let mut drafts = 0;
    for path in &written {
        let bytes = std::fs::read(path).expect("a file");
        drafts += usize::from(holds(&bytes, "words beside a key"));
        if keys().iter().any(|key| holds(&bytes, &key[8..24])) {
            found.push(path.file_name().expect("a name").to_owned());
        }
    }
    std::fs::remove_dir_all(&folder).expect("the folder goes");
    let output = [run.stdout, run.stderr].concat();
    let said = keys().iter().any(|key| holds(&output, &key[8..24]));
    // Its output is not repeated when it holds a key.
    assert!(!said, "a line of its output holds a key");
    let output = String::from_utf8_lossy(&output);
    assert!(run.status.success() && output.contains(DONE), "{output}");
    assert_eq!(found, [] as [&str; 0]);
    // The drafts were written, with the words beside the keys.
    assert!(drafts > 0, "{written:?}");
}

/// Pastes keys everywhere they are kept, and does everything with them but paste them as they are.
fn live(folder: &std::path::Path) {
    let [first, second, third, fourth, fifth, sixth] = keys();
    let mut desk = both_run();
    keeps_keys(&mut desk);
    desk.app().client_settings_path = Some(folder.join("settings.json"));
    let saves = |desk: &mut Desk, waiting: usize| {
        assert_eq!(names(desk).len(), waiting);
        // The drafts are written a moment after the last change.
        std::thread::sleep(std::time::Duration::from_millis(600));
        desk.steps(3);
        for key in keys() {
            is_out_of_sight(desk, &key);
        }
    };
    let refused = |desk: &mut Desk, why: String| {
        let asked = desk.requests().into_iter();
        let stored = asked.filter(|(_, method, _)| *method == "secrets.storePasted");
        let keys: Vec<String> = stored.map(|(key, ..)| key).collect();
        for key in keys {
            refuse(desk, &key, &why);
        }
    };

    press_in(&mut desk, "a");
    write(&mut desk, "words beside a key ");
    paste(&mut desk, &format!("more\nMY_KEY={first}\n{second}"));
    saves(&mut desk, 2);
    desk.click("MY_KEY");
    desk.steps(2);
    desk.harness.get_by_label("Show MY_KEY").click();
    desk.steps(2);
    assert!(desk.shows(&first), "shown on demand");
    assert!(!told(&desk).contains(&first[8..24]));
    desk.key(egui::Key::Escape, NONE);
    desk.click("Secure all (2)");
    refused(&mut desk, format!("Could not store {first}"));
    saves(&mut desk, 2);
    desk.click("Secure all (2)");
    desk.drop_connection();
    saves(&mut desk, 2);
    desk.key(egui::Key::Z, egui::Modifiers::COMMAND);
    press_in(&mut desk, "a");
    paste(&mut desk, &format!("{}{sixth}", large::lines()));
    for _ in 0..2_000 {
        if desk.app().pasted_keys.searching() == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        desk.steps(1);
    }
    saves(&mut desk, 3);

    // Beside it, in a queued message, for a question, for a secret, and in a new thread.
    paste_in(&mut desk, "s", &third);
    let ctx = desk.harness.ctx.clone();
    assert!(of(&mut desk, "s", |app| app.edit_latest_queued(&ctx)));
    desk.steps(2);
    paste_in(&mut desk, "s", &fourth);
    saves(&mut desk, 5);
    ask_in(&mut desk, "a", &name());
    press_in(&mut desk, "a");
    write(&mut desk, "an answer");
    paste(&mut desk, &fifth);
    saves(&mut desk, 6);
    desk.update("runtime-request.updated", question("expired"));
    asked::ask_secret(&mut desk, "secret", 9, json!({}));
    paste_in(&mut desk, "a", &third);
    let filled = desk.app().empty_secret_field(&ctx).is_none();
    assert!(filled, "the card has it");
    saves(&mut desk, 6);
    desk.app().start_draft(Some("p".into()));
    desk.steps(3);
    desk.click_composer();
    write(&mut desk, "a new thread");
    paste(&mut desk, &third);
    desk.app().start_draft(Some("p".into()));
    saves(&mut desk, 7);
    desk.select("a");
    saves(&mut desk, 7);
    let app: &mut App = desk.app();
    app.save_drafts();
    eframe::App::on_exit(app);
}
