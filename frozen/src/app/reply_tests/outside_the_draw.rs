//! What runs while no thread is being drawn, for something that the panel's thread asked: a menu, a
//! dialog, an answer that comes in, the start and the end of a frame. `App`'s fields are the main
//! thread's then.

use super::side_by_side::{both, child, list};
use super::subagents_page::{merge, place};
use super::*;
use crate::app::PanelTab;
use crate::preview::FakeBrowser;
use crate::ui::media::{Source, file_reference};

const MAIN_FOLDER: &str = "/fixture/demo";
const PANEL_FOLDER: &str = "/fixture/worktree-s";

/// The thread `a` in its project's folder, and beside it `s`, in a folder of its own.
fn in_two_folders() -> Desk {
    let mut desk = both();
    let fields = json!({"worktreePath": PANEL_FOLDER});
    list(&mut desk, merge(child("s", "a"), fields));
    desk.sent();
    desk
}

/// Clicks along the header of the plan called `title` until its menu opens: the button has no text.
fn open_plan_menu(desk: &mut Desk, title: &str) {
    let header = place(desk, title);
    for step in 0..60 {
        desk.click_at(header.left_center() + egui::vec2(step as f32 * 16.0, 0.0));
        if desk.shows("Save to workspace") {
            return;
        }
    }
    panic!("no menu: {:?}", desk.texts());
}

/// The menu and its dialog are drawn after the threads: they keep the folder of the card they came
/// from, even if the main view shows another thread before "Save" is pressed.
#[test]
fn a_plan_is_saved_in_the_folder_of_its_own_thread() {
    for (thread, folder) in [("s", PANEL_FOLDER), ("a", MAIN_FOLDER)] {
        let mut desk = in_two_folders();
        let elsewhere = json!({"worktreePath": "/fixture/worktree-b"});
        list(&mut desk, merge(row("b"), elsewhere));
        for of in ["a", "s"] {
            let plan = json!({"id": "p", "threadId": of, "type": "proposed_plan", "ordinal": 1,
                "status": "completed", "planId": format!("plan-{of}"),
                "markdown": format!("# Plan of {of}\n\nRead it."), "startedAt": AT, "updatedAt": AT});
            desk.update_of(of, "turn-item.updated", plan);
        }
        open_plan_menu(&mut desk, &format!("Plan of {thread}"));
        desk.click("Save to workspace");
        desk.steps(2);
        assert!(desk.shows(folder), "{:?}", desk.texts());
        desk.select("b");
        assert!(desk.shows(folder), "{:?}", desk.texts());
        desk.requests();
        desk.click("Save");
        let mut written = desk.requests();
        written.retain(|(_, method, _)| *method == "projects.writeFile");
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].2["cwd"], folder);
        assert_eq!(
            written[0].2["contents"],
            format!("# Plan of {thread}\n\nRead it.\n")
        );
    }
}

/// The picture's menu too: the panel's files are the main thread's, and one of another folder is not
/// among them, whatever has its name there.
#[test]
fn a_picture_opens_among_the_files_of_its_own_folder() {
    for (root, viewable) in [(MAIN_FOLDER, true), (PANEL_FOLDER, false)] {
        let mut desk = in_two_folders();
        let path = format!("{root}/shot.png");
        let opened = desk.app().in_panel_pane(|app| {
            let source = Source {
                name: "shot.png".into(),
                reference: Some(file_reference(&path, Some(root))),
                key: "shot".into(),
                local_file: None,
            };
            app.open_media_menu(source, egui::pos2(1000.0, 300.0));
        });
        assert!(opened.is_some());
        desk.steps(3);
        assert!(desk.shows("Copy relative path"));
        assert_eq!(desk.shows("Open in file viewer"), viewable, "{root}");
        if viewable {
            desk.click("Open in file viewer");
            let wanted = PanelTab::Files {
                file: Some("shot.png".into()),
            };
            assert!(desk.app().panel().active_tab() == Some(&wanted));
        }
    }
}

/// The result of a tool that gave an app, in `thread`.
fn app_of(thread: &str) -> Value {
    json!({"id": "app", "threadId": thread, "type": "dynamic_tool", "ordinal": 1,
        "status": "completed", "toolName": "notes.show", "input": {}, "startedAt": AT,
        "updatedAt": AT, "output": {"t3McpApp": {"attachmentId": "page", "server": "notes",
            "tool": "show", "resourceUri": "ui://notes/show"}}})
}

/// Both threads, and an app in each of `threads`, loaded.
fn with_app(threads: &[&str]) -> (Desk, FakeBrowser) {
    let mut desk = both();
    let (preview, browser) = FakeBrowser::new();
    desk.app().preview.engine = Some(preview);
    for thread in threads {
        desk.update_of(thread, "turn-item.updated", app_of(thread));
    }
    let url = Route::Rpc("mcp-app-url:app".into());
    desk.receive(Event::Data(url, json!({"relativeUrl": "/app.html"})));
    browser.asked();
    desk.sent();
    (desk, browser)
}

/// The app asks `method` of its host; the key of the request that leaves for it, if one does.
fn app_asks(
    desk: &mut Desk,
    browser: &FakeBrowser,
    id: usize,
    method: &str,
    params: Value,
) -> Option<String> {
    browser.post(
        1,
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
    );
    desk.steps(2);
    let mut asked = desk.requests();
    asked.retain(|(key, ..)| key.starts_with("mcp-app-rpc:"));
    asked.pop().map(|(key, ..)| key)
}

fn read_note(desk: &mut Desk, browser: &FakeBrowser, id: usize) -> Option<String> {
    let note = json!({"uri": "ui://notes/1"});
    app_asks(desk, browser, id, "resources/read", note)
}

/// What the server answers an app comes in between two frames: it reaches the app, whichever thread
/// shows it, and the app can ask again.
#[test]
fn an_app_gets_its_answers_in_either_thread() {
    for thread in ["a", "s"] {
        let (mut desk, browser) = with_app(&[thread]);
        // More than it may have waiting at once.
        for id in 0..20 {
            let key = read_note(&mut desk, &browser, id);
            let key = key.unwrap_or_else(|| panic!("{thread}: the request {id} is refused"));
            browser.asked();
            let note = json!({"contents": [{"text": format!("note {id}")}]});
            desk.receive(Event::Data(Route::Rpc(key), note));
            let (_, scripts) = browser.asked();
            let answered = scripts.iter().any(|script| {
                script.contains(&format!("\"id\":{id},")) && script.contains(&format!("note {id}"))
            });
            assert!(answered, "{thread}: {scripts:?}");
        }
        // It asks first before it runs a tool that writes.
        let write = json!({"name": "write", "arguments": {}});
        let key = app_asks(&mut desk, &browser, 30, "tools/call", write).expect("a request");
        let info = json!({"callable": true, "readOnly": false, "title": "Write a note"});
        desk.receive(Event::Data(Route::Rpc(key), info));
        assert!(
            desk.shows("Allow notes to run Write a note?"),
            "{thread}: {:?}",
            desk.texts()
        );
        desk.read();
        desk.click("Decline");
        // Its message is for its own thread.
        let said = json!({"role": "user", "content": {"type": "text", "text": "Go on"}});
        app_asks(&mut desk, &browser, 31, "ui/message", said);
        desk.read();
        desk.click("Allow");
        let sent = desk.commands_of("message.dispatch");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["threadId"], thread);
    }
}

/// Answers that come when no thread on screen shows the app are counted all the same.
#[test]
fn an_app_that_left_the_screen_can_ask_again() {
    let (mut desk, browser) = with_app(&["a"]);
    let keys: Vec<String> = (0..16)
        .map(|id| read_note(&mut desk, &browser, id).expect("a request"))
        .collect();
    assert_eq!(read_note(&mut desk, &browser, 16), None, "too many at once");
    desk.select("b");
    for key in keys {
        desk.receive(Event::Data(Route::Rpc(key), json!({"contents": []})));
    }
    desk.select("a");
    assert!(read_note(&mut desk, &browser, 17).is_some());
}

/// One app on screen twice, in a side chat and its source, is one page: two sizes asked in every
/// frame would have it laid out again without end.
#[test]
fn an_app_in_both_threads_has_one_size() {
    let sizes = |threads: &[&str]| {
        let (mut desk, browser) = with_app(threads);
        desk.steps(3);
        browser.asked();
        desk.steps(4);
        let (mut sizes, _) = browser.asked();
        assert_eq!(sizes.len(), 4, "{threads:?}");
        sizes.dedup();
        assert_eq!(sizes.len(), 1, "{threads:?}");
        sizes[0]
    };
    let (main, panel) = (sizes(&["a"]), sizes(&["s"]));
    assert_ne!(main, panel);
    assert_eq!(sizes(&["a", "s"]), main);
}

/// The folder being made for the panel's thread shows its progress there, asked for once. Its
/// terminal is in that thread's drawer, which only the main view has.
#[test]
fn a_worktree_being_made_is_followed_beside() {
    let mut desk = both();
    let streams = |desk: &mut Desk| -> Vec<String> {
        let sent = desk.sent().into_iter();
        sent.filter_map(|action| match action {
            Action::Stream { key, .. } if key.starts_with("worktree-setup:") => Some(key),
            _ => None,
        })
        .collect()
    };
    let preparing = json!({"worktreePath": PANEL_FOLDER, "latestRunId": "r", "activeRunId": "r",
        "status": "running"});
    list(&mut desk, merge(child("s", "a"), preparing));
    assert_eq!(streams(&mut desk), ["worktree-setup:s"]);
    let setup = json!({"threadId": "s", "phase": "running", "startedAt": AT, "sequence": 1,
        "worktreePath": PANEL_FOLDER,
        "setupScript": {"name": "Install", "command": "make deps", "terminalId": "setup"},
        "stages": [{"id": "setup-script", "status": "running", "startedAt": AT}]});
    desk.receive(Event::Data(Route::Rpc("worktree-setup:s".into()), setup));
    assert!(desk.shows("Install"), "{:?}", desk.texts());
    assert!(desk.shows("Details"));
    assert!(!desk.shows("Open terminal"));
    desk.steps(5);
    desk.select("s");
    assert_eq!(streams(&mut desk), [] as [String; 0]);
    desk.click("Open terminal");
    assert!(desk.app().drawers["s"].open);
}

/// `thread.visit`, by thread, since the last call.
fn visits(desk: &mut Desk) -> Vec<(String, String)> {
    let of = |command: &Value, field: &str| command[field].as_str().expect(field).to_owned();
    let mut visits: Vec<_> = desk
        .commands_of("thread.visit")
        .iter()
        .map(|command| (of(command, "threadId"), of(command, "visitedAt")))
        .collect();
    visits.sort();
    visits
}

/// Each thread on screen is read (`SideThreadPane.tsx` has the main view's visit marker): the server
/// is told once for each time it moves on.
#[test]
fn a_thread_read_beside_is_visited() {
    let later = |minute: u64| format!("2026-12-24T10:{minute:02}:00.000Z");
    let at = |minute: u64| json!({"lastVisitedAt": null, "updatedAt": later(minute)});
    let mut desk = both();
    list(&mut desk, merge(row("a"), at(1)));
    list(&mut desk, merge(child("s", "a"), at(2)));
    let seen = |thread: &str, minute| (thread.to_owned(), later(minute));
    assert_eq!(visits(&mut desk), [seen("a", 1), seen("s", 2)]);
    desk.steps(5);
    assert_eq!(visits(&mut desk), []);
    list(&mut desk, merge(child("s", "a"), at(3)));
    assert_eq!(visits(&mut desk), [seen("s", 3)]);
    // Not at every word of a running turn.
    let run = json!({"status": "running", "latestRunId": "r", "activeRunId": "r"});
    list(&mut desk, merge(merge(child("s", "a"), at(4)), run));
    assert_eq!(visits(&mut desk), []);
    // Under a page nobody reads it.
    desk.app().page = Some(crate::app::Page::Usage);
    list(&mut desk, merge(child("s", "a"), at(5)));
    assert_eq!(visits(&mut desk), []);
    desk.app().page = None;
    desk.steps(2);
    assert_eq!(visits(&mut desk), [seen("s", 5)]);

    // A server that does not keep visits: the client does.
    let mut desk = both();
    let ended = json!({"status": "completed", "latestRunId": "r",
        "latestRunCompletedAt": later(6)});
    list(&mut desk, merge(child("s", "a"), ended));
    let app = desk.app();
    let thread = app.listed_thread("s").expect("listed").clone();
    assert_eq!(app.last_visited(&thread), Some(later(6)));
}

/// Only the main view's own thread ends without a notice, as in T3
/// (`ThreadNotificationCoordinator.tsx` compares with the address). A subagent never has one: the
/// lists leave it out.
#[test]
fn a_thread_beside_still_says_that_it_ended() {
    let mut desk = both();
    let intent = Some(crate::ui::thread_pane::OpenIntent::Primary);
    desk.app().open_related_thread("b", intent);
    desk.steps(3);
    assert_eq!(desk.app().panel_thread().as_deref(), Some("b"));
    desk.app().client_settings["inAppNotificationsEnabled"] = json!(true);
    let ends = |desk: &mut Desk, thread: Value| {
        let run = |status: &str, completed: Value| json!({"status": status, "latestRunId": "r", "latestRunCompletedAt": completed});
        list(desk, merge(thread.clone(), run("running", Value::Null)));
        list(desk, merge(thread, run("completed", json!(AT))));
        desk.shows("Thread completed")
    };
    assert!(!ends(&mut desk, row("a")));
    assert!(!ends(&mut desk, child("s", "a")));
    assert!(ends(&mut desk, row("b")), "{:?}", desk.texts());
}
