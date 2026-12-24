//! What an agent does in a thread, at the widths a window takes: an opened output, the thread's
//! servers, a setup that failed, whose message may have gone on elsewhere.

use super::command_outputs::{frame, output, watching};
use super::subagents_page::in_sight;
use super::*;

/// A command's output, coloured, whose start is lost.
fn an_output() -> Desk {
    let (mut desk, key) = watching();
    let mut lines: String = (1..=30)
        .map(|n| format!("\u{1b}[32m   Compiling\u{1b}[0m crate-{n} v0.1.{n}\r\n"))
        .collect();
    lines += "\u{1b}[1;33mwarning\u{1b}[0m: unused import: `std::collections::HashMap`, which is told on a line longer than the narrowest window\r\n";
    lines += "\u{1b}[1;31merror[E0308]\u{1b}[0m: mismatched types \u{1b}[7m here \u{1b}[0m";
    let mut tail = frame("replace", &lines, true);
    tail["truncated"] = json!(true);
    output(&mut desk, &key, tail);
    desk
}

/// The same, which the server stopped sending.
fn a_lost_output() -> Desk {
    let (mut desk, key) = watching();
    let lines = "\u{1b}[32m   Compiling\u{1b}[0m one v0.1.0\r\n   Compiling two v0.1.0\r\n";
    output(&mut desk, &key, frame("replace", lines, true));
    let reason = "The process that ran it is gone, and the end of what it wrote with it.";
    desk.receive(Event::Failed(Route::Rpc(key), reason.into()));
    desk
}

fn servers() -> Desk {
    let mut servers: Vec<Value> = [5173, 3000, 8080, 9229, 6006]
        .map(|port| super::local_servers::server(port, "a"))
        .to_vec();
    servers[1]["terminal"] = json!({"threadId": "a", "terminalId": "t"});
    servers[2]["processName"] = json!("a-process-with-a-name-longer-than-its-row");
    let mut desk = super::local_servers::opened(&servers);
    let texts = desk.texts();
    let row = texts.iter().find(|(text, _)| text == "localhost:3000");
    let row = row.expect("a server").1.center();
    desk.harness.event(egui::Event::PointerMoved(row));
    desk.steps(1);
    desk
}

/// Each says what it must at every width, whole and inside the window. A picture of each goes to
/// the folder that `PLUTO_ACTIVITY_SNAPSHOT_DIR` names.
#[test]
fn an_agents_activity_fits_every_width() {
    let folder = std::env::var("PLUTO_ACTIVITY_SNAPSHOT_DIR").ok();
    type Scene = (&'static str, fn() -> Desk, &'static [&'static str]);
    let scenes: [Scene; 6] = [
        ("output", an_output, &["make c", "error[E0308]"]),
        (
            "lost",
            a_lost_output,
            &["   Compiling two", "Couldn't load the rest", "Try again"],
        ),
        (
            "servers",
            servers,
            &[
                "Servers",
                "localhost:5173",
                "Terminal · vite",
                "Show 1 more",
            ],
        ),
        (
            "setup",
            super::work_locally::failed,
            &["Worktree setup failed", "Details", "Work locally", "Retry"],
        ),
        (
            "leaving",
            super::work_locally::leaving,
            &[
                "Worktree setup failed",
                "Sending the message to a new thread",
                "Work locally",
            ],
        ),
        (
            "gone-on",
            super::work_locally::gone_on,
            &[
                "Worktree setup failed",
                "The message went on in another thread.",
                "Open thread",
            ],
        ),
    ];
    for (name, open, wanted) in scenes {
        for width in [1440.0, 720.0, 360.0] {
            let mut desk = open();
            desk.harness.set_size(egui::vec2(width, 900.0));
            desk.steps(8);
            let at = format!("{name} at {width}");
            assert!(!desk.shows("widget ID"), "{at}");
            let texts = in_sight(&desk);
            for label in wanted {
                let found = texts.iter().any(|(text, place, whole)| {
                    text.starts_with(label)
                        && *whole
                        && place.left() >= 0.0
                        && place.right() <= width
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
