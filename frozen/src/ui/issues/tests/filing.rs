//! A new issue: where it goes, what it starts from, how it leaves, once, and what is kept of it.

use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use eframe::egui::{Key, Modifiers, Vec2};
use pluto_core::protocol::NO_RECEIPT;
use serde_json::{Value, json};

use super::fake::*;
use crate::app::Page;
use crate::persist::{File, Writer};
use crate::ui::palette::View;
use crate::ui::settings_parts::testing::Sent;

const SIZE: Vec2 = Vec2::new(1440.0, 1200.0);
const CREATE: &str = "issues.create";
const DRAFT: &str = "The sails turn the wrong way";

/// The templates of a repository on GitHub: one written here, one of its site and one that leads
/// nowhere.
fn templates() -> Value {
    json!({"blankIssuesEnabled": true,
        "templates": [{"key": "bug.md", "name": "Bug report", "about": "Something is broken",
            "title": "[Bug] ", "body": "**What happened**\r\n\r\n", "labels": ["bug"],
            "assignees": ["mary"]}],
        "externalTemplates": [
            {"key": "x", "name": "Ask a question", "about": "On GitHub",
                "url": "https://github.com.evil.forum.example/ask"},
            {"key": "y", "name": "A trap", "about": "", "url": "file:///etc/passwd"}]})
}

/// The form beside the list, for the open thread's repository, on GitHub.
fn writing() -> Desk {
    writing_with(json!({"templates": [], "blankIssuesEnabled": true}))
}

fn writing_with(templates: Value) -> Desk {
    let mut desk = Desk::new(SIZE);
    desk.templates = templates;
    desk.candidates = json!({"truncated": false, "labels": [{"name": "bug"}, {"name": "wind"}],
        "assignees": [{"id": "mary", "login": "mary"}, {"id": "zoe", "login": "zoe"}]});
    desk.open_page();
    desk.asked();
    desk.client.click("New issue");
    desk.serve();
    desk.client.steps(2);
    desk
}

fn title(desk: &mut Desk, text: &str) {
    desk.client.click_named("Title");
    desk.client.type_text(text);
}

fn choose(desk: &mut Desk, button: &str, row: &str) {
    desk.client.click_named(button);
    desk.client.click(row);
}

fn created(title: &str) -> (&'static str, Value) {
    let new = json!({"title": title, "body": "", "labels": [], "assignees": []});
    ("create", new)
}

/// The issue beside the list, when one shows.
fn beside(desk: &mut Desk) -> Option<String> {
    let issues = &desk.app().issues;
    let shows = issues.panel && issues.form.is_none();
    let opened = issues.opened.as_ref().filter(|_| shows);
    opened.map(|opened| opened.reference.key.clone())
}

#[test]
fn a_new_issue_is_written_sent_once_and_opened() {
    let mut desk = writing();
    // The first field has the keyboard, and there is nothing to send yet.
    assert_eq!(desk.focused().as_deref(), Some("Title"));
    assert!(desk.shows("ada/engine"), "{:?}", desk.client.texts());
    assert!(!desk.takes("Create issue"));
    desk.client.type_text(DRAFT);
    desk.client.press(Key::Enter);
    assert_eq!(desk.focused().as_deref(), Some("Description"));
    desk.client.type_text("Since **noon**.");
    desk.client.click_named("Change labels");
    desk.serve();
    desk.client.click_named("wind");
    desk.client.press(Key::Escape);
    desk.client.click_named("Change assignees");
    desk.serve();
    desk.client.click_named("zoe");
    desk.client.press(Key::Escape);
    assert_eq!(desk.writes(), []);
    desk.slow = vec![CREATE];
    desk.client.click("Create issue");
    // A second press, by the pointer or the keyboard, makes no second one.
    desk.client.click("Creating...");
    let modifiers = Modifiers::COMMAND | Modifiers::CTRL;
    desk.client
        .harness
        .key_press_modifiers(modifiers, Key::Enter);
    desk.client.steps(2);
    let sent = json!({"title": DRAFT, "body": "Since **noon**.", "labels": ["wind"],
        "assignees": ["zoe"]});
    assert_eq!(desk.writes(), [("create", sent)]);
    desk.arrive(false);
    assert_eq!(beside(&mut desk).as_deref(), Some("31"));
    assert!(desk.has("Issue state, Open"), "{:?}", desk.client.texts());
    assert_eq!(desk.focused(), Some(format!("Issue #31, {DRAFT}")));
    assert!(desk.rows().contains(&"#31".to_owned()), "{:?}", desk.rows());
    // Nothing is left of the draft.
    desk.client.click_named("New issue");
    desk.serve();
    assert_eq!(
        (desk.typed("Title"), desk.typed("Description")),
        Default::default()
    );
    assert!(!desk.takes("Create issue") && !desk.shows("wind") && !desk.shows("zoe"));
    assert_eq!(desk.writes(), []);
}

/// The form is reached from the palette wherever the reader is, and by the keyboard alone.
#[test]
fn a_new_issue_is_started_from_the_palette_and_the_keyboard() {
    let mut desk = Desk::new(SIZE);
    desk.app().toggle_palette(View::Root);
    desk.client.steps(2);
    desk.client.type_text("New issue");
    assert!(desk.shows("New issue"), "{:?}", desk.client.texts());
    desk.client.press(Key::Enter);
    desk.serve();
    desk.client.steps(3);
    assert_eq!(desk.app().page, Some(Page::Issues));
    assert_eq!(desk.focused().as_deref(), Some("Title"));
    desk.client.type_text(DRAFT);
    desk.reach("Create issue");
    desk.client.press(Key::Enter);
    assert_eq!(desk.writes(), [created(DRAFT)]);
    // The page's own button gets the keyboard back from the form it opened.
    desk.enter_on("New issue");
    desk.serve();
    desk.client.steps(2);
    assert_eq!(desk.focused().as_deref(), Some("Title"));
    desk.enter_on("Close new issue");
    desk.client.steps(2);
    assert_eq!(desk.focused().as_deref(), Some("New issue"));
}

#[test]
fn a_refusal_gives_everything_back() {
    let mut desk = writing();
    title(&mut desk, DRAFT);
    desk.refuses.insert(
        CREATE,
        "GitHub returned HTTP 410: issues are disabled.".into(),
    );
    desk.client.click("Create issue");
    assert_eq!(desk.writes().len(), 1);
    let words = "GitHub returned HTTP 410: issues are disabled.";
    assert!(desk.mentions(words), "{:?}", desk.client.texts());
    assert!(desk.shows(DRAFT));
    assert_eq!(desk.client.toasts(), [""; 0], "the form says it");
    // The reader sends it again.
    desk.refuses.clear();
    desk.client.click("Create issue");
    assert_eq!(desk.writes(), [created(DRAFT)]);
    assert_eq!(beside(&mut desk).as_deref(), Some("31"));
}

#[test]
fn a_lost_answer_is_unknown_and_takes_the_reader_to_send_again() {
    let mut desk = writing();
    title(&mut desk, DRAFT);
    desk.slow = vec![CREATE];
    desk.client.click("Create issue");
    assert_eq!(desk.writes().len(), 1);
    let (_, key, _) = desk.waiting.remove(0);
    desk.answer(&key, Err(NO_RECEIPT.into()));
    let lost = "it is not known whether the issue was created";
    assert!(desk.mentions(lost), "{:?}", desk.client.texts());
    // The list says whether it is there.
    let sent = desk.requests();
    assert!(sent.iter().any(|one| one.0 == "issues.list"), "{sent:?}");
    assert!(!sent.iter().any(|one| one.0 == CREATE), "{sent:?}");
    assert!(desk.shows(DRAFT) && !desk.takes("Create issue"));
    // Closing the form does not forget the doubt.
    desk.client.click_named("Close new issue");
    desk.client.click_named("New issue");
    desk.serve();
    assert!(desk.mentions(lost) && !desk.takes("Create issue"));
    // The answer that comes too late opens nothing.
    desk.answer(
        &key,
        Ok(json!({"key": "31", "displayKey": "#31", "url": "https://x"})),
    );
    assert_eq!(beside(&mut desk), None);
    desk.client.click("Dismiss");
    desk.slow.clear();
    desk.client.click("Create issue");
    assert_eq!(desk.writes(), [created(DRAFT)]);
}

#[test]
fn a_connection_that_drops_leaves_the_new_issue_unknown() {
    let mut desk = writing();
    title(&mut desk, DRAFT);
    desk.slow = vec![CREATE];
    desk.client.click("Create issue");
    assert_eq!(desk.writes().len(), 1);
    desk.lose_connection();
    assert!(desk.mentions("it is not known whether the issue was created"));
    assert!(desk.mentions("What you write is kept until the server is back."));
    desk.slow.clear();
    desk.reconnect();
    assert_eq!(desk.writes(), [], "nothing is sent again by itself");
    assert!(!desk.takes("Create issue"));
}

/// A client that stopped while it was on its way cannot know: the next run says so.
#[test]
fn the_draft_outlives_the_client_and_so_does_the_doubt() {
    let folder = std::env::temp_dir().join(format!("pluto-new-issue-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut desk = writing_with(templates());
    desk.app().client_settings_path = Some(folder.join("settings.json"));
    choose(&mut desk, "Template, Blank issue", "Bug report");
    title(&mut desk, DRAFT);
    let saved = |desk: &mut Desk| -> Value {
        desk.app().file_writer.wait_idle();
        let saved = std::fs::read_to_string(folder.join("ui-state.json")).unwrap();
        serde_json::from_str(&saved).unwrap()
    };
    std::thread::sleep(Duration::from_millis(900));
    desk.client.steps(2);
    let written = saved(&mut desk);
    desk.slow = vec![CREATE];
    desk.client.click("Create issue");
    // Saved before it leaves, not at the next pause in typing.
    let sent = saved(&mut desk);
    desk.app().client_settings_path = None;
    desk.app().file_writer.wait_idle();
    std::fs::remove_dir_all(&folder).unwrap();

    let again = |saved: &Value| {
        let mut later = Desk::new(SIZE);
        later.templates = templates();
        later.app().issues = super::super::IssuesState::read(saved);
        later.open_page();
        later.client.click_named("New issue");
        later.serve();
        later.client.steps(2);
        later
    };
    let mut later = again(&written);
    assert!(
        later.shows(&format!("[Bug] {DRAFT}")),
        "{:?}",
        later.client.texts()
    );
    assert!(later.has("Template, Bug report") && later.shows("bug"));
    assert!(later.takes("Create issue") && !later.mentions("it is not known"));
    assert_eq!(later.writes(), []);

    let mut later = again(&sent);
    assert!(later.shows(&format!("[Bug] {DRAFT}")));
    let texts = later.client.texts();
    assert!(later.mentions("it is not known whether"), "{texts:?}");
    assert!(!later.takes("Create issue"));
    later.client.click("Dismiss");
    assert!(later.takes("Create issue"));
    assert_eq!(later.writes(), []);
}

/// A folder of the client's files, gone at the end of the test with what it holds.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let name = format!("pluto-new-issue-{}", uuid::Uuid::new_v4());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        // Nothing can be written under it.
        std::fs::write(folder.join("a file"), "").unwrap();
        Self(folder)
    }

    fn state(&self) -> String {
        std::fs::read_to_string(self.0.join("ui-state.json")).unwrap_or_default()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Keeps the files of `desk` in `folder`, and holds the thread that writes them until what comes
/// back is dropped.
fn hold_files(desk: &mut Desk, folder: &Folder) -> Sender<()> {
    let (told, heard) = channel();
    let (go, gate) = channel::<()>();
    let ctx = desk.client.harness.ctx.clone();
    let writer = Writer::new(move || {
        let _ = told.send(());
        let _ = gate.recv();
        ctx.request_repaint();
    });
    // It is held as it tells that this one failed.
    let nowhere = folder.0.join("a file/window.json");
    writer.write(File::Window, nowhere, String::new());
    heard.recv().expect("the thread runs");
    writer.take_failures();
    desk.app().file_writer = writer;
    desk.app().client_settings_path = Some(folder.0.join("settings.json"));
    go
}

/// Draws until `done`, however slow the disk is.
fn wait_for(desk: &mut Desk, mut done: impl FnMut(&mut Desk) -> bool) {
    for _ in 0..2_000 {
        desk.client.steps(1);
        if done(desk) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it never comes: {:?}", desk.client.texts());
}

/// A client that stops between the two would send it again.
#[test]
fn a_new_issue_leaves_once_the_file_says_that_it_does() {
    let folder = Folder::new();
    let mut desk = writing();
    title(&mut desk, DRAFT);
    let go = hold_files(&mut desk, &folder);
    desk.slow = vec![CREATE];
    desk.client.click("Create issue");
    desk.client.click("Creating...");
    assert_eq!(desk.writes(), []);
    assert_eq!(folder.state(), "");
    drop(go);
    let mut sent = Vec::new();
    wait_for(&mut desk, |desk| {
        sent.extend(desk.writes());
        !sent.is_empty()
    });
    assert!(folder.state().contains("\"sent\""), "{}", folder.state());
    desk.client.steps(5);
    sent.extend(desk.writes());
    assert_eq!(sent, [created(DRAFT)]);
    desk.app().client_settings_path = None;
}

#[test]
fn a_new_issue_that_no_file_can_keep_does_not_leave() {
    let folder = Folder::new();
    let mut desk = writing();
    title(&mut desk, DRAFT);
    desk.app().client_settings_path = Some(folder.0.join("a file/settings.json"));
    desk.client.click("Create issue");
    wait_for(&mut desk, |desk| {
        let toasts = desk.client.toasts();
        toasts.contains(&"Nothing was sent".to_owned())
    });
    assert_eq!(desk.writes(), []);
    assert_eq!(desk.typed("Title"), DRAFT);
    assert!(!desk.mentions("it is not known"));
    // There is room on the disk again.
    desk.app().client_settings_path = None;
    assert!(desk.takes("Create issue"));
    let modifiers = Modifiers::COMMAND | Modifiers::CTRL;
    desk.client
        .harness
        .key_press_modifiers(modifiers, Key::Enter);
    desk.client.steps(2);
    assert_eq!(desk.writes(), [created(DRAFT)]);
}

/// Nothing is unknown of one that never left.
#[test]
fn a_connection_that_drops_before_the_new_issue_left_leaves_no_doubt() {
    let folder = Folder::new();
    let mut desk = writing();
    title(&mut desk, DRAFT);
    let go = hold_files(&mut desk, &folder);
    desk.client.click("Create issue");
    desk.lose_connection();
    assert!(
        !desk.mentions("it is not known"),
        "{:?}",
        desk.client.texts()
    );
    assert_eq!(desk.client.toasts(), ["Nothing was sent"]);
    drop(go);
    desk.app().file_writer.wait_idle();
    desk.reconnect();
    desk.client.steps(3);
    assert_eq!(desk.writes(), []);
    assert_eq!(desk.typed("Title"), DRAFT);
    assert!(desk.takes("Create issue"));
    desk.app().client_settings_path = None;
}

#[test]
fn a_new_issue_that_waits_for_its_file_goes_to_no_other_server() {
    let folder = Folder::new();
    let mut desk = writing();
    title(&mut desk, DRAFT);
    let go = hold_files(&mut desk, &folder);
    desk.client.click("Create issue");
    desk.app().connect.server = "http://127.0.0.1:9".into();
    desk.app().forget_issues();
    drop(go);
    desk.app().file_writer.wait_idle();
    desk.client.steps(3);
    assert_eq!(desk.writes(), []);
    assert_eq!(desk.client.toasts(), ["Nothing was sent"]);
    desk.app().client_settings_path = None;
}

/// Its form was closed, or another issue opened, before the answer came.
#[test]
fn a_late_answer_changes_no_page_opened_since() {
    let mut desk = writing();
    title(&mut desk, DRAFT);
    desk.slow = vec![CREATE];
    desk.client.click("Create issue");
    desk.serve();
    desk.client.click("#13");
    desk.serve();
    assert_eq!(beside(&mut desk).as_deref(), Some("13"));
    desk.arrive(false);
    assert_eq!(beside(&mut desk).as_deref(), Some("13"));
    assert_eq!(desk.client.toasts(), ["Issue #31 created"]);
    desk.client.click_named("New issue");
    desk.serve();
    assert_eq!(desk.typed("Title"), "", "it is on its tracker");
}

#[test]
fn another_server_gets_no_new_issue_of_the_last_one() {
    let mut desk = writing();
    title(&mut desk, DRAFT);
    desk.slow = vec![CREATE];
    desk.client.click("Create issue");
    assert_eq!(desk.writes().len(), 1);
    let (_, key, _) = desk.waiting.remove(0);
    desk.app().connect.server = "http://127.0.0.1:9".into();
    desk.app().forget_issues();
    desk.client.steps(2);
    let toasts = desk.client.toasts();
    assert!(toasts[0].contains("it is not known whether"), "{toasts:?}");
    desk.answer(
        &key,
        Ok(json!({"key": "31", "displayKey": "#31", "url": "https://x"})),
    );
    assert_eq!(beside(&mut desk), None);
    desk.slow.clear();
    desk.open_page();
    desk.client.click_named("New issue");
    desk.serve();
    assert_eq!(desk.typed("Title"), "");
    assert!(!desk.shows("Dismiss"), "its form knows of nothing");
    assert_eq!(desk.writes(), []);
}

// What it starts from.

#[test]
fn a_template_fills_the_fields_as_it_was_written() {
    let mut desk = writing_with(templates());
    choose(&mut desk, "Template, Blank issue", "Bug report");
    for words in ["[Bug] ", "bug", "mary"] {
        assert!(desk.shows(words), "{words}: {:?}", desk.client.texts());
    }
    title(&mut desk, "No wind");
    desk.client.click("Create issue");
    let sent = json!({"title": "[Bug] No wind", "body": "**What happened**",
        "labels": ["bug"], "assignees": ["mary"]});
    assert_eq!(desk.writes(), [("create", sent)]);
}

/// It leaves under the reader's name, who would not see what it holds.
#[test]
fn what_a_template_hides_is_named_before_it_leaves() {
    let around = "Turn the sails by hand, and wait for the wind";
    let (heading, body) = (
        "[\u{202e}Bug] ",
        format!("Close\u{200b}d by\n{around}\u{e0041}\u{e0042}{around}\nEnd"),
    );
    let hides = json!([{"key": "bug.md", "name": "Bug report", "about": "", "title": heading,
        "body": body, "labels": [], "assignees": []}]);
    let mut desk = writing_with(with(templates(), json!({"templates": hides})));
    assert!(!desk.mentions("do not show"), "{:?}", desk.client.texts());
    choose(&mut desk, "Template, Blank issue", "Bug report");
    for words in [
        "The title holds characters that do not show.",
        "The description holds characters that do not show.",
        "\n[U+202EBug] ",
        "\nCloseU+200Bd by\n",
        // As much as says where they are.
        "\n\u{2026}the sails by hand, and wait for the windU+E0041U+E0042Turn the",
    ] {
        assert!(desk.mentions(words), "{words}: {:?}", desk.client.texts());
    }
    desk.client.click("Create issue");
    let sent = json!({"title": heading.trim(), "body": body, "labels": [], "assignees": []});
    assert_eq!(desk.writes(), [("create", sent)]);

    // The many places of a long text are counted.
    let many = "a\u{200b}".repeat(30_000);
    let hides = json!([{"key": "bug.md", "name": "Bug report", "about": "", "title": "Bug",
        "body": many, "labels": [], "assignees": []}]);
    let mut desk = writing_with(with(templates(), json!({"templates": hides})));
    choose(&mut desk, "Template, Blank issue", "Bug report");
    assert!(desk.mentions("There are 29995 more places."));
    assert!(!desk.mentions("The title holds"));
}

/// GitHub takes the issue and says nothing of what it left out. The server tells that this account
/// may not give them with an issue of the repository that it read, and not otherwise.
#[test]
fn what_this_account_may_not_give_is_said_before_it_leaves() {
    let may = |labels: bool, people: bool| {
        let detail = open_to_all();
        let rights = json!({"labels": labels, "assignees": people});
        with(detail["viewerPermissions"].clone(), rights)
    };
    let said = "This account may not give";
    for (rights, lost) in [
        (Some(may(false, false)), Some("labels or assignees")),
        (Some(may(true, false)), Some("assignees")),
        (Some(may(true, true)), None),
        (None, None),
    ] {
        let mut desk = Desk::new(SIZE);
        desk.templates = templates();
        match rights {
            Some(rights) => desk.open_issue(12, json!({"viewerPermissions": rights})),
            None => desk.open_page(),
        }
        desk.client.click_named("New issue");
        desk.serve();
        desk.client.steps(2);
        assert!(!desk.mentions(said), "nothing is given yet");
        choose(&mut desk, "Template, Blank issue", "Bug report");
        match lost {
            Some(lost) => {
                let whole = format!("{said} {lost} in this repository. GitHub may leave them out.");
                assert!(desk.mentions(&whole), "{:?}", desk.client.texts());
            }
            None => assert!(!desk.mentions(said)),
        }
        assert!(desk.takes("Create issue"));
    }
}

/// What the reader typed goes only at a second press; what a template wrote goes at once.
#[test]
fn a_template_takes_no_words_of_the_readers_by_one_press() {
    let mut desk = writing_with(templates());
    choose(&mut desk, "Template, Blank issue", "Bug report");
    choose(&mut desk, "Template, Bug report", "Blank issue");
    assert!(!desk.shows("[Bug] "), "{:?}", desk.client.texts());
    title(&mut desk, DRAFT);
    choose(&mut desk, "Template, Blank issue", "Bug report");
    assert!(desk.shows(DRAFT));
    assert!(desk.shows("Press again to replace what you typed"));
    desk.confirm("Bug report");
    assert!(!desk.shows(DRAFT) && desk.shows("[Bug] "));
}

/// Whoever wrote it chose the address: it is said, and only the browser goes there.
#[test]
fn a_template_of_a_site_opens_there() {
    let mut desk = writing_with(templates());
    title(&mut desk, DRAFT);
    desk.client.click_named("Template, Blank issue");
    // Of a long host, the end says whose it is.
    let long = "On \u{2026}evil.forum.example";
    assert!(desk.shows(long), "{:?}", desk.client.texts());
    desk.client.click("A trap");
    assert_eq!(desk.browsed(), [""; 0]);
    desk.client.click("Ask a question");
    let address = "https://github.com.evil.forum.example/ask";
    assert_eq!(desk.browsed(), [address]);
    assert!(desk.shows(DRAFT), "the draft stays");
    assert_eq!(desk.writes(), []);
}

#[test]
fn a_repository_may_ask_for_one_of_its_templates() {
    let only = with(templates(), json!({"blankIssuesEnabled": false}));
    let mut desk = writing_with(only);
    title(&mut desk, DRAFT);
    assert!(desk.shows("This repository asks for one of its templates."));
    assert!(!desk.takes("Create issue"));
    desk.client.click_named("Template, Choose a template");
    assert!(!desk.shows("Blank issue"));
    desk.client.click("Bug report");
    desk.confirm("Bug report");
    assert!(desk.takes("Create issue"), "{:?}", desk.client.texts());
}

#[test]
fn templates_that_cannot_be_read_hold_nothing() {
    let mut desk = Desk::new(SIZE);
    desk.refuses.insert("issues.templates", "HTTP 502".into());
    desk.open_page();
    desk.client.click("New issue");
    desk.serve();
    desk.client.steps(2);
    assert!(desk.mentions("The templates could not be read. HTTP 502"));
    title(&mut desk, DRAFT);
    assert!(desk.takes("Create issue"));
    desk.refuses.clear();
    desk.templates = templates();
    desk.client.click("Retry");
    desk.serve();
    assert!(
        desk.has("Template, Blank issue"),
        "{:?}",
        desk.client.texts()
    );
}

// Where it goes.

/// The labels, the people and the templates are those of a repository: another has its own.
#[test]
fn the_repository_is_chosen_and_takes_the_words_with_it() {
    let mut desk = writing_with(templates());
    let asked = desk.requests();
    let of = |method: &str, asked: &[(&'static str, Value)]| {
        let of = asked.iter().filter(|(one, _)| *one == method);
        of.map(|(_, payload)| payload["scope"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(of("issues.templates", &asked), [json!("ada/engine")]);
    choose(&mut desk, "Template, Blank issue", "Bug report");
    desk.client.click_named("Description");
    desk.client.type_text("Since noon.");
    choose(&mut desk, "Repository, ada/engine", "ada/mill");
    desk.serve();
    let asked = desk.requests();
    assert_eq!(of("issues.templates", &asked), [json!("ada/mill")]);
    assert!(desk.has("Repository, ada/mill"));
    // The title was the template's; the text was changed by the reader.
    assert!(!desk.shows("[Bug] ") && desk.mentions("Since noon."));
    assert!(!desk.shows("bug") && !desk.shows("mary"));
    title(&mut desk, DRAFT);
    desk.client.click("Create issue");
    let asked = desk.requests();
    let (_, payload) = asked.iter().find(|one| one.0 == CREATE).expect("it left");
    assert_eq!(payload["tracker"], "gitlab");
    assert_eq!(payload["host"], "gitlab.example");
    assert_eq!(payload["scope"], "ada/mill");
    assert_eq!(payload["labels"], json!([]));
}

/// The repositories are worked out once, until the projects change.
#[test]
fn a_project_added_meanwhile_can_be_chosen() {
    let mut desk = writing();
    let offered = |desk: &mut Desk| {
        desk.client.click_named("Repository, ada/engine");
        let offered = desk.shows("ada/loom");
        desk.client.press(Key::Escape);
        offered
    };
    assert!(!offered(&mut desk));
    desk.projects(|projects| {
        let identity = json!({"provider": "forgejo", "displayName": "ada/loom",
            "canonicalKey": "git.example:3000/ada/loom", "owner": "ada", "name": "loom",
            "locator": {"remoteUrl": "https://git.example:3000/ada/loom.git"}});
        let loom = json!({"id": "loom", "title": "Loom", "repositoryIdentity": identity});
        projects.push(with(projects[1].clone(), loom));
    });
    assert!(offered(&mut desk));
    desk.projects(|projects| drop(projects.pop()));
    assert!(!offered(&mut desk));
}

#[test]
fn a_tracker_that_takes_no_new_issue_says_why() {
    let mut desk = Desk::new(SIZE);
    let detail = "GitHub CLI is not signed in.";
    desk.trackers.insert(
        "github.com".into(),
        json!({"configured": false, "detail": detail}),
    );
    desk.open_page();
    desk.client.click("New issue");
    desk.serve();
    title(&mut desk, DRAFT);
    assert!(desk.shows(detail) && !desk.takes("Create issue"));
    // One that cannot be written at all.
    let reads = json!({"search": true, "labels": true, "assignees": true});
    desk.trackers
        .insert("github.com".into(), json!({"capabilities": reads}));
    desk.client.click_named("Refresh issues");
    desk.serve();
    assert!(desk.shows("An issue cannot be created on GitHub from this server."));
    assert!(!desk.takes("Create issue"));
}

#[test]
fn a_text_that_the_server_would_refuse_does_not_leave() {
    let mut desk = writing();
    title(&mut desk, &"x".repeat(1_025));
    assert!(!desk.takes("Create issue"));
    let modifiers = Modifiers::COMMAND | Modifiers::CTRL;
    desk.client.harness.key_press_modifiers(modifiers, Key::A);
    desk.client.type_text("   ");
    assert!(!desk.takes("Create issue"), "spaces are no title");
    desk.client
        .harness
        .key_press_modifiers(modifiers, Key::Enter);
    desk.client.steps(2);
    assert_eq!(desk.writes(), []);
}

/// The server in daily use has no issues: nothing of it is offered or asked.
#[test]
fn an_older_server_is_asked_nothing() {
    let mut desk = Desk::with(SIZE, json!({}), json!({}));
    desk.open_page();
    assert!(!desk.has("New issue"));
    desk.app().toggle_palette(View::Root);
    desk.client.steps(2);
    desk.client.type_text("create issue");
    // The words typed, and nothing found for them.
    assert!(!desk.shows("New issue"), "{:?}", desk.client.texts());
    let none: [Sent; 0] = [];
    assert_eq!(desk.asked(), none);
}

#[test]
fn the_form_leaves_the_client_at_rest() {
    let mut desk = writing_with(templates());
    title(&mut desk, DRAFT);
    assert!(desk.rest() > Duration::from_secs(1));
    // While it is on its way too.
    desk.slow = vec![CREATE];
    desk.client.click("Create issue");
    desk.serve();
    assert!(desk.rest() > Duration::from_secs(1));
}
