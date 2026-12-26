//! The panel beside a chat: neither terminal, nor diff, nor pull request, whatever the way to them. A
//! code thread keeps them all.

use super::*;
use crate::app::{Panel, PanelTab, panels_from_json};
use crate::ui::terminal_drawer::drawers_from_json;

const CODE: [&str; 4] = ["Terminal", "Diff", "Pull request", "Linked pull requests"];
const PULL_REQUEST: &str = "https://github.com/acme/demo/pull/7";

/// The window in which every thread, chat or not, names a pull request: a chat, one of a project,
/// a temporary one, and the code thread `c`.
fn threads() -> Desk {
    let named = |id: &str, project: &str, title: &str| {
        let mut thread = titled(id, project, title);
        thread["pullRequests"] = json!([{"host": "github.com", "repository": "acme/demo",
            "number": 7, "url": PULL_REQUEST, "source": "manual", "title": "Fix the parser",
            "addedAt": AT}]);
        thread
    };
    chats(vec![
        named("k", "chats", "Kitchen"),
        named("o", "open", "Outings"),
        named("t", "temporary", "Trash"),
        named("c", "p", "Parser"),
    ])
}

const CHATS: [&str; 3] = ["k", "o", "t"];

fn open(desk: &mut Desk, thread: &str) {
    desk.select(thread);
    let messages = vec![
        said(thread, "r", "u", "How do I list files?"),
        said(thread, "r", "a", "Like this:\n\n```sh\nls -l\n```\n"),
    ];
    content(desk, thread, talk(thread, messages));
    desk.steps(2);
    desk.sent();
}

/// The labels shown right of the conversation, in the panel and its menus.
fn offered(desk: &Desk) -> Vec<String> {
    let mut texts = desk.texts();
    texts.retain(|(_, rect)| rect.left() > 700.0);
    texts.into_iter().map(|(text, _)| text).collect()
}

fn holds(labels: &[String], wanted: &str) -> bool {
    labels.iter().any(|label| label == wanted)
}

/// A chat stays one while the server is away: it does not turn into a code thread meanwhile.
#[test]
fn a_chat_stays_one_without_a_server() {
    for thread in CHATS {
        let mut desk = threads();
        open(&mut desk, thread);
        desk.app().panel_mut().expect("a panel").open = true;
        desk.receive(Event::Disconnected("gone".into()));
        desk.steps(3);
        let shown = desk.texts();
        for label in CODE.into_iter().chain(["Commit", "Add action"]) {
            let there = shown.iter().any(|(text, _)| text == label);
            assert!(!there, "{thread}: {label} in {shown:?}");
        }
        // The sidebar still lists the chats, none of them as a project of code.
        assert!(shown.iter().any(|(text, _)| text == "Cuisine"), "{shown:?}");
        assert!(!shown.iter().any(|(text, _)| text == "New project"));
    }
}

/// What the server was asked about terminals since the last call.
fn of_terminals(desk: &mut Desk) -> Vec<&'static str> {
    let asked = desk.sent().into_iter().filter_map(|action| match action {
        Action::Request { method, .. } | Action::Stream { method, .. } => Some(method),
        _ => None,
    });
    asked.filter(|method| method.contains("erminal")).collect()
}

fn tabs(desk: &mut Desk) -> Vec<PanelTab> {
    desk.app().panel().tabs.clone()
}

#[test]
fn the_panel_of_a_chat_offers_no_tool_of_code() {
    for thread in CHATS {
        let mut desk = threads();
        open(&mut desk, thread);
        desk.app().panel_mut().expect("a panel").open = true;
        desk.steps(3);
        let launcher = offered(&desk);
        assert!(holds(&launcher, "Files"), "{launcher:?}");
        for label in CODE {
            assert!(!holds(&launcher, label), "{thread}: {launcher:?}");
        }
        // Nor do their letters.
        for key in [egui::Key::T, egui::Key::D, egui::Key::P, egui::Key::L] {
            desk.key(key, NONE);
        }
        assert!(tabs(&mut desk).is_empty(), "{thread}");
        desk.picture("chat-panel");

        // The menu of the tabs, then the header, with the panel open or not.
        desk.key(egui::Key::F, NONE);
        assert!(
            matches!(tabs(&mut desk)[..], [PanelTab::Files { .. }]),
            "{thread}"
        );
        desk.app().open_menu = Some(crate::ui::surfaces::ADD_MENU.into());
        desk.steps(3);
        let menu = offered(&desk);
        assert!(holds(&menu, "Design"), "{menu:?}");
        for label in CODE {
            assert!(!holds(&menu, label), "{thread}: {menu:?}");
        }
        desk.app().open_menu = None;
        for shown in [true, false] {
            desk.app().panel_mut().expect("a panel").open = shown;
            desk.steps(2);
            let button = |label: &str| desk.harness.query_all_by_label(label).count();
            assert_eq!(
                button("Toggle terminal"),
                0,
                "{thread}, panel open: {shown}"
            );
            assert!(button("Toggle right panel") > 0);
        }
    }
}

#[test]
fn a_code_thread_keeps_its_tools() {
    let mut desk = threads();
    open(&mut desk, "c");
    desk.app().panel_mut().expect("a panel").open = true;
    desk.steps(3);
    let launcher = offered(&desk);
    for label in CODE {
        assert!(holds(&launcher, label), "{label}: {launcher:?}");
    }
    assert!(desk.harness.query_all_by_label("Toggle terminal").count() > 0);
    assert!(desk.harness.query_all_by_label("Run in terminal").count() > 0);
    desk.app().open_pull_request_at(PULL_REQUEST, false);
    assert!(matches!(tabs(&mut desk)[..], [PanelTab::PullRequest(_)]));
    desk.app().show_linked_pull_requests();
    desk.app().open_diff("r", None);
    desk.app().open_terminal_tab();
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    assert_eq!(tabs(&mut desk).len(), 4);
    assert!(desk.app().drawer_open() && desk.app().panel_open());
}

/// The keys do nothing in a chat, and the projects' actions run in no terminal of it.
#[test]
fn the_shortcuts_open_none_beside_a_chat() {
    for (command, expected) in [
        ("terminal.toggle", "drawer"),
        ("diff.toggle", "tab"),
        ("terminal.new", "drawer"),
        ("script.list.run", "drawer"),
    ] {
        for thread in ["c", "k", "o"] {
            let mut desk = threads();
            // An action of every project.
            let action = json!({"id": "list", "name": "List", "command": "ls", "icon": "play",
                "runOnWorktreeCreate": false});
            desk.app().state.config["settings"]["defaultProjectScripts"] = json!([action]);
            desk.app().state.config["keybindings"] = json!([{"command": command,
                "shortcut": {"key": "y", "modKey": true}}]);
            open(&mut desk, thread);
            if command == "terminal.new" && thread == "c" {
                desk.app().toggle_terminal_drawer();
            }
            desk.key(
                egui::Key::Y,
                egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
            );
            desk.steps(2);
            let opened = match expected {
                "drawer" => desk.app().drawer_open(),
                _ => tabs(&mut desk) == [PanelTab::Diff],
            };
            assert_eq!(opened, thread == "c", "{command} in {thread}");
            if thread != "c" {
                assert!(!desk.app().panel_open(), "{command} in {thread}");
                let none: [&str; 0] = [];
                assert_eq!(of_terminals(&mut desk), none, "{command} in {thread}");
            }
        }
    }
}

/// The palette names the pull requests of a code thread alone; the page of them all stays.
#[test]
fn the_palette_links_no_pull_request_to_a_chat() {
    for (thread, wanted) in [("c", true), ("k", false), ("o", false)] {
        let mut desk = threads();
        open(&mut desk, thread);
        desk.app().toggle_palette(crate::ui::palette::View::Root);
        desk.app().palette.query = "pull request".into();
        desk.steps(3);
        for label in ["Link pull request to thread", "Show linked pull requests"] {
            assert_eq!(desk.shows(label), wanted, "{label} in {thread}");
        }
        assert!(desk.shows("Open pull requests"), "{thread}");
    }
}

/// An address opens on its own page, in the browser: there is no tab to read it in.
#[test]
fn a_pull_request_named_in_a_chat_opens_in_the_browser() {
    for thread in CHATS {
        let mut desk = threads();
        open(&mut desk, thread);
        desk.app().open_pull_request_at(PULL_REQUEST, false);
        desk.steps(3);
        assert!(tabs(&mut desk).is_empty(), "{thread}");
        assert_eq!(desk.app().prs.browsed, [PULL_REQUEST]);
    }
}

#[test]
fn a_command_in_a_chat_runs_in_no_terminal() {
    for thread in CHATS {
        let mut desk = threads();
        open(&mut desk, thread);
        assert!(desk.shows("ls -l"));
        let buttons = desk.harness.query_all_by_label("Run in terminal").count();
        assert_eq!(buttons, 0, "{thread}");
    }
}

/// What a version before left open beside a chat goes at once, and says nothing. The other tabs
/// stay, on the one that was read.
#[test]
fn what_was_left_open_closes_quietly() {
    let mut desk = threads();
    let terminal = json!({"kind": "terminal", "id": "term-1", "number": 1, "split": [],
        "active": 0, "vertical": false});
    let several = json!([{"kind": "diff"}, terminal, {"kind": "files", "file": null},
        {"kind": "pull-requests"}]);
    let saved = json!({
        "k": {"open": true, "active": 2, "tabs": several},
        "o": {"open": true, "active": 0, "tabs": [{"kind": "diff"}]},
        "t": {"open": true, "maximized": true, "active": 0, "tabs": [terminal]},
        "c": {"open": true, "active": 2, "tabs": several},
    });
    desk.app().panels = panels_from_json(&saved);
    let drawer = json!({"open": true, "height": 280.0, "active": "default",
        "groups": [{"ids": ["default"], "vertical": false}]});
    desk.app().drawers = drawers_from_json(&json!({"k": drawer, "o": drawer, "c": drawer}));
    let left = |desk: &mut Desk, thread: &str| {
        open(desk, thread);
        let Panel {
            open, tabs, active, ..
        } = desk.app().panel().clone();
        (open, tabs.len(), active, desk.app().drawer_open())
    };
    assert_eq!(left(&mut desk, "k"), (true, 1, 0, false));
    assert!(matches!(tabs(&mut desk)[..], [PanelTab::Files { .. }]));
    assert_eq!(left(&mut desk, "o"), (false, 0, 0, false));
    assert_eq!(left(&mut desk, "t"), (false, 0, 0, false));
    let toasts = desk.harness.query_all_by_label("Dismiss").count();
    assert_eq!(toasts, 0);
    // No session of a terminal was opened, nor ended.
    assert!(of_terminals(&mut desk).is_empty());
    assert_eq!(left(&mut desk, "c"), (true, 4, 2, true));
}

/// "Reopen closed view" gives back what the chat still offers.
#[test]
fn a_closed_diff_does_not_come_back_beside_a_chat() {
    let mut desk = threads();
    open(&mut desk, "k");
    desk.app().closed_views = vec![
        ("k".into(), PanelTab::Diff, None),
        ("k".into(), PanelTab::Files { file: None }, None),
        ("c".into(), PanelTab::Diff, None),
    ];
    assert!(desk.app().reopen_closed_view());
    desk.steps(2);
    assert!(matches!(tabs(&mut desk)[..], [PanelTab::Files { .. }]));
    assert!(desk.app().reopen_closed_view());
    desk.steps(2);
    assert_eq!(desk.app().selected.as_deref(), Some("c"));
    assert!(tabs(&mut desk) == [PanelTab::Diff]);
}

/// "Proactive panels" opens the linked pull requests of a code thread by itself.
#[test]
fn no_panel_opens_by_itself_beside_a_chat() {
    for (thread, wanted) in [("c", true), ("k", false), ("o", false)] {
        let mut desk = threads();
        desk.app().client_settings["proactivePanelsEnabled"] = json!(true);
        open(&mut desk, thread);
        assert_eq!(desk.app().panel_open(), wanted, "{thread}");
    }
}
