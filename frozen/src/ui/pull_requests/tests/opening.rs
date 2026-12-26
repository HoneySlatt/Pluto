//! From where a pull request opens to be read, and what stays of it.

use super::fake::*;
use super::*;
use eframe::egui::{Key, Modifiers, PointerButton, Vec2};

use crate::ui::settings_parts::testing::Sent;
use crate::ui::toasts::{self, Kind as Said, Toast};

const WIDE: Vec2 = Vec2::new(1440.0, 900.0);

fn link(kind: Kind, number: u64, state: &str) -> Value {
    json!({"projectId": PROJECT, "provider": kind.provider(), "host": kind.host(),
        "repository": "ada/engine", "number": number, "url": kind.url(number),
        "source": "manual", "linkedAt": "2026-12-01T10:00:00Z", "stack": null,
        "snapshot": {"state": state, "title": format!("Turn the mill {number}"),
            "headBranch": format!("mill-{number}"), "baseBranch": "main", "isDraft": false,
            "updatedAt": "2026-12-01T10:00:00Z", "syncedAt": "2026-12-01T10:00:00Z"}})
}

/// A click on the control named `name`, with the middle button or with a key held.
pub fn click_with(forge: &mut Forge, name: &str, button: PointerButton, modifiers: Modifiers) {
    use egui_kittest::kittest::Queryable;
    let harness = &mut forge.client.harness;
    let pos = harness.get_by_label(name).rect().center();
    harness.event(egui::Event::PointerMoved(pos));
    harness.run_steps(1);
    for pressed in [true, false] {
        let event = egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        };
        harness.event_modifiers(event, modifiers);
    }
    harness.run_steps(4);
}

fn open_launcher(forge: &mut Forge) {
    let panel = forge.app().panel_mut().expect("a thread is open");
    panel.open = true;
    forge.client.steps(3);
}

#[test]
fn a_link_opens_a_tab_which_reads_it() {
    for kind in [Kind::GitHub, Kind::GitLab, Kind::Forgejo] {
        let mut forge = Forge::new(kind, WIDE);
        forge.open(12);
        assert_eq!(forge.tabs(), (vec![12], Some(12)), "{kind:?}");
        assert!(forge.shows("Turn the mill 12"), "{kind:?}");
        assert!(forge.mentions("What it does, for 12."), "{kind:?}");
        // The payloads are T3's: nothing more, and one of each.
        let of = json!({"projectId": PROJECT, "host": kind.host(), "repository": "ada/engine",
            "number": 12});
        let asked = forge.asked().into_iter().map(|one| match one {
            Sent::Request(method, _, payload) => (method, payload),
            Sent::Stream(method, _, payload) => (method, payload),
            other => panic!("{other:?}"),
        });
        let asked: Vec<_> = asked.collect();
        assert_eq!(
            asked,
            [
                ("pullRequests.subscribeRefreshes", json!({"scoped": true})),
                ("pullRequests.subscribeLinkedThreadRefreshes", json!({})),
                (
                    "pullRequests.detail",
                    with(of.clone(), json!({"allowStale": false}))
                ),
                ("pullRequests.activity", of),
            ],
            "{kind:?}"
        );
        // Opened again, it is the same tab, and nothing is read twice.
        forge.open(12);
        assert_eq!(forge.tabs(), (vec![12], Some(12)));
        assert_eq!(forge.asked(), []);
        assert!(forge.browsed().is_empty());
    }
}

#[test]
fn an_address_nobody_reads_opens_in_the_browser() {
    let mut forge = Forge::new(Kind::GitHub, WIDE);
    for address in [
        "https://elsewhere.example/a/b/pull/3",
        "https://github.com/ada/engine/issues/3",
        "not an address",
    ] {
        forge.app().open_pull_request_at(address, false);
        assert_eq!(forge.browsed(), [address]);
    }
    // Asked for its own page, one that is read here opens there.
    let url = forge.kind.url(12);
    forge.app().open_pull_request_at(&url, true);
    assert_eq!(forge.browsed(), [url.as_str()]);
    assert_eq!(forge.tabs(), (vec![], None));
}

#[test]
fn the_launcher_opens_the_one_of_the_branch() {
    let branch = json!({"branchPullRequest": link(Kind::GitHub, 12, "open")});
    let mut forge = Forge::with(Kind::GitHub, WIDE, capabilities(), branch);
    open_launcher(&mut forge);
    assert!(forge.shows("Pull request"));
    forge.client.press(Key::P);
    forge.serve();
    assert_eq!(forge.tabs(), (vec![12], Some(12)));
    assert!(forge.mentions("What it does, for 12."));

    // Its thread's own link says it first, the one that is open.
    let links = json!({"pullRequests": [link(Kind::GitHub, 12, "merged"),
        link(Kind::GitHub, 13, "open")], "branchPullRequest": link(Kind::GitHub, 12, "open")});
    let mut forge = Forge::with(Kind::GitHub, WIDE, capabilities(), links);
    open_launcher(&mut forge);
    forge.client.press(Key::P);
    forge.serve();
    assert_eq!(forge.tabs(), (vec![13], Some(13)));

    // A branch without one: the entry is there, says why, and its key does nothing.
    let mut forge = Forge::new(Kind::GitHub, WIDE);
    open_launcher(&mut forge);
    assert!(forge.shows("Pull request"));
    forge.client.press(Key::P);
    assert_eq!(forge.tabs(), (vec![], None));
}

/// Before the server says it with the thread, git's status does.
#[test]
fn the_one_of_the_branch_is_also_what_git_says() {
    let mut forge = Forge::new(Kind::GitHub, WIDE);
    let folder = forge.app().workspace_cwd().expect("the thread's folder");
    let url = forge.kind.url(12);
    let status = json!({"isRepo": true, "pr": {"state": "open", "url": url}});
    // Of another folder, it says nothing of this one.
    forge.app().vcs = Some(("/elsewhere".to_owned(), status.clone()));
    assert!(!forge.app().has_branch_pull_request());
    forge.app().vcs = Some((folder, status));
    assert!(forge.app().has_branch_pull_request());
    open_launcher(&mut forge);
    forge.client.press(Key::P);
    forge.serve();
    assert_eq!(forge.tabs(), (vec![12], Some(12)));
    assert!(forge.mentions("What it does, for 12."));
}

/// In a narrow window the page is over the chat, whose fields and buttons are under it.
#[test]
fn a_click_on_the_page_stays_there() {
    let narrow = Vec2::new(620.0, 800.0);
    let mut forge = Forge::new(Kind::GitHub, narrow);
    let button = "Full access";
    let texts = forge.client.texts();
    let found = texts.iter().find(|(text, _)| text == button);
    let (_, at) = found.unwrap_or_else(|| panic!("no {button}: {texts:?}"));
    let at = at.center();
    let words = |forge: &Forge| forge.client.texts().len();
    let before = words(&forge);
    forge.client.click_at(at);
    assert!(words(&forge) > before, "its menu opens");
    forge.client.press(Key::Escape);
    assert_eq!(words(&forge), before);
    forge.open(12);
    let before = words(&forge);
    // Nothing of the page is there, which does not make it a hole.
    forge.client.click_at(at);
    assert_eq!(words(&forge), before, "{:?}", forge.client.texts());
    forge.client.click_at(at - Vec2::new(0.0, 80.0));
    let focused = forge.client.focused();
    assert_eq!(focused, None, "the composer is under it");
}

/// How each was being read is kept for the last ones only.
#[test]
fn how_the_last_ones_were_read_is_kept() {
    let mut forge = Forge::new(Kind::GitHub, WIDE);
    forge.held = (1..=20)
        .map(|n| (n, (Kind::GitHub.detail(n), Kind::GitHub.activity(n))))
        .collect();
    forge.open(1);
    forge.client.click("Timeline");
    for number in 2..=20 {
        forge.open(number);
        // The first is looked at again each time: it stays.
        forge.open(1);
        assert!(forge.shows("Pull request opened"), "after {number}");
    }
    assert_eq!(forge.app().prs.views.len(), 16);
    let numbers: Vec<u64> = forge
        .app()
        .prs
        .views
        .iter()
        .map(|(of, _)| of.number)
        .collect();
    assert_eq!(numbers[..3], [1, 20, 19]);
}

#[test]
fn an_older_server_has_no_such_entry() {
    let branch = json!({"branchPullRequest": link(Kind::GitHub, 12, "open"),
        "pullRequests": [link(Kind::GitHub, 12, "open")]});
    let old = json!({"threadPullRequests": true});
    let mut forge = Forge::with(Kind::GitHub, WIDE, old, branch);
    open_launcher(&mut forge);
    assert!(forge.shows("Linked pull requests"));
    assert!(!forge.shows("Pull request"));
    forge.client.press(Key::P);
    assert_eq!(forge.tabs(), (vec![], None));
    // What names one still leads to its page.
    let url = forge.kind.url(12);
    forge.app().open_pull_request_at(&url, false);
    assert_eq!(forge.browsed(), [url.as_str()]);
    // A tab saved with a newer server says why it is empty, and asks nothing.
    let opened = Opened {
        reference: Reference::of(&link(Kind::GitHub, 12, "open"), None).expect("a reference"),
        url: url.clone(),
    };
    forge.app().panel_mut().unwrap().tabs = vec![crate::app::PanelTab::PullRequest(opened)];
    forge.client.steps(3);
    assert!(
        forge.shows("This server is older"),
        "{:?}",
        forge.client.texts()
    );
    assert_eq!(forge.asked(), []);
    forge.client.click("Open on GitHub");
    assert_eq!(forge.browsed(), [url]);
}

#[test]
fn the_rows_of_a_thread_open_theirs() {
    let links = json!({"pullRequests": [link(Kind::GitLab, 12, "open")]});
    let mut forge = Forge::with(Kind::GitLab, WIDE, capabilities(), links);
    forge.app().show_linked_pull_requests();
    forge.client.steps(3);
    let row = "#12 Turn the mill 12, Open";
    forge.client.click_named(row);
    forge.serve();
    assert_eq!(forge.tabs(), (vec![12], Some(12)));
    assert!(forge.browsed().is_empty());

    forge.app().show_linked_pull_requests();
    forge.client.steps(3);
    let url = forge.kind.url(12);
    click_with(&mut forge, row, PointerButton::Middle, Modifiers::NONE);
    assert_eq!(forge.browsed(), [url.as_str()]);
    click_with(&mut forge, row, PointerButton::Primary, Modifiers::COMMAND);
    assert_eq!(forge.browsed(), [url.as_str()]);
    // Its menu says both, and the keyboard reaches it.
    forge.reach(row);
    forge.enter_on("More actions");
    forge.client.click("Open on host");
    assert_eq!(forge.browsed(), [url.as_str()]);
}

#[test]
fn the_badge_of_the_sidebar_opens_its_thread_and_the_tab() {
    let links = json!({"pullRequests": [link(Kind::GitHub, 12, "open")]});
    let mut forge = Forge::with(Kind::GitHub, WIDE, capabilities(), links);
    forge.app().select_thread(Some("other".into()));
    forge.client.steps(3);
    let url = forge.kind.url(12);
    forge.app().open_pull_request_of("t", &url, false);
    forge.client.steps(3);
    forge.serve();
    assert_eq!(forge.app().selected_thread_id(), Some("t"));
    assert_eq!(forge.tabs(), (vec![12], Some(12)));
    // For its own page, no thread is opened.
    forge.app().select_thread(Some("other".into()));
    forge.app().open_pull_request_of("t", &url, true);
    assert_eq!(forge.app().selected_thread_id(), Some("other"));
    assert_eq!(forge.browsed(), [url]);
}

/// The badge is a button of its row: pressed with the pointer or the keyboard, it opens the tab and
/// not the thread alone.
#[test]
fn the_badge_of_a_row_is_pressed_from_the_list() {
    const ROW: &str = "Mend the mill, Engine";
    const BADGE: &str = "PR #12 - Open: Turn the mill 12";
    for keyboard in [false, true] {
        let links = json!({"pullRequests": [link(Kind::GitHub, 12, "open")]});
        let mut forge = Forge::with(Kind::GitHub, WIDE, capabilities(), links);
        forge.app().select_thread(Some("other".into()));
        forge.client.steps(3);
        if keyboard {
            forge.reach(ROW);
            forge.enter_on(BADGE);
        } else {
            forge.client.click_named(BADGE);
        }
        forge.serve();
        assert_eq!(forge.app().selected_thread_id(), Some("t"));
        assert_eq!(forge.tabs(), (vec![12], Some(12)));
    }
    // A menu over the list has the key.
    let links = json!({"pullRequests": [link(Kind::GitHub, 12, "open")]});
    let mut forge = Forge::with(Kind::GitHub, WIDE, capabilities(), links);
    forge.reach(ROW);
    forge.reach(BADGE);
    forge.app().open_menu = Some("scope".into());
    forge.client.press(Key::Enter);
    assert_eq!(forge.tabs(), (vec![], None));
}

#[test]
fn the_word_of_a_push_opens_the_tab() {
    let mut forge = Forge::new(Kind::Forgejo, WIDE);
    let url = forge.kind.url(13);
    let mut toast = Toast::new(Said::Success, "Pushed");
    toast.action = Some(("View pull request".into(), toasts::Action::OpenUrl(url)));
    forge.app().toasts.add(toast);
    forge.client.steps(20);
    forge.client.read();
    forge.client.click("View pull request");
    forge.serve();
    assert_eq!(forge.tabs(), (vec![13], Some(13)));
    assert!(forge.browsed().is_empty());
}

#[test]
fn the_list_opens_one_beside_it() {
    let mut forge = Forge::new(Kind::GitHub, WIDE);
    forge.app().open_pull_requests();
    forge.client.steps(3);
    forge.serve();
    let asked = forge.asked();
    let list = json!({"state": "open", "limit": 99});
    assert!(
        asked.iter().any(|one| matches!(one,
            Sent::Request("pullRequests.list", _, payload) if *payload == list)),
        "{asked:?}"
    );
    forge.client.click_named("#12 Turn the mill 12, Open");
    forge.serve();
    assert!(forge.mentions("What it does, for 12."));
    // The threads that name it are told here, the tab of a thread being one of them.
    assert_eq!(
        forge.reads(),
        [("detail", 12), ("activity", 12), ("linkedThreads", 12)]
    );
    // Another takes its place, and the list stays.
    forge.client.click_named("#13 Turn the mill 13, Open");
    forge.serve();
    assert!(forge.mentions("What it does, for 13."));
    assert!(!forge.mentions("What it does, for 12."));
    forge.client.click_named("Linked from 1 thread");
    forge.client.click("Another thread");
    assert_eq!(forge.app().selected_thread_id(), Some("other"));
    assert_eq!(forge.app().page, None);
    // No tab was made of it.
    assert_eq!(forge.tabs(), (vec![], None));

    forge.app().open_pull_requests();
    forge.client.steps(3);
    forge.serve();
    let row = "#12 Turn the mill 12, Open";
    click_with(&mut forge, row, PointerButton::Middle, Modifiers::NONE);
    assert_eq!(forge.browsed(), [forge.kind.url(12)]);
    forge.client.click_named("Collapse pull request panel");
    assert!(!forge.mentions("What it does, for 13."));
}

#[test]
fn a_tab_comes_back_after_a_restart() {
    let mut forge = Forge::new(Kind::Forgejo, WIDE);
    forge.open(12);
    forge.open(13);
    let app = forge.app();
    let saved = crate::app::panels_to_json(&app.panels, &app.server_browser);
    assert_eq!(
        saved["t"]["tabs"][0],
        json!({"kind": "pull-request", "projectId": PROJECT, "host": "git.example:3000",
            "repository": "ada/engine", "number": 12, "url": Kind::Forgejo.url(12)})
    );
    let mut later = Forge::new(Kind::Forgejo, WIDE);
    later.app().panels = crate::app::panels_from_json(&saved);
    later.client.steps(3);
    assert_eq!(later.tabs(), (vec![12, 13], Some(13)));
    // Only the one that shows is read.
    assert_eq!(later.reads(), [("detail", 13), ("activity", 13)]);
    assert!(later.mentions("What it does, for 13."));
}

/// One that this client cannot read is kept for the one that wrote it.
#[test]
fn a_tab_that_is_not_understood_is_kept_as_it_was() {
    let odd = json!({"kind": "pull-request", "repository": "ada/engine", "number": "twelve"});
    let saved = json!({"t": {"open": true, "maximized": false, "active": 1,
        "tabs": [odd, {"kind": "diff"}]}});
    let mut forge = Forge::new(Kind::GitHub, WIDE);
    forge.app().panels = crate::app::panels_from_json(&saved);
    forge.client.steps(3);
    assert_eq!(forge.tabs(), (vec![], None));
    let app = forge.app();
    let again = crate::app::panels_to_json(&app.panels, &app.server_browser);
    assert_eq!(again["t"]["tabs"][0], odd);
}
