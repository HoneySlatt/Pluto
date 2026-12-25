//! Naming an issue in a thread and taking it off, and the issues of a thread beside its pull
//! requests. Either sends one command, which changes the thread alone.

use std::time::Duration;

use eframe::egui::{Key, Vec2};
use serde_json::{Value, json};

use super::fake::*;
use crate::ui::issues::Opened;

const SIZE: Vec2 = Vec2::new(1280.0, 900.0);

/// `thread.issue.link` as the contract has it (`orchestrationV2.ts`).
fn linking(thread: &str) -> Value {
    json!({"type": "thread.issue.link", "threadId": thread, "tracker": "github",
        "host": "github.com", "scope": "ada/engine", "key": "12", "projectId": ENGINE,
        "url": "https://github.com/ada/engine/issues/12", "displayKey": "#12",
        "title": "The mill stops 12", "source": "manual"})
}

fn unlinking(thread: &str) -> Value {
    json!({"type": "thread.issue.unlink", "threadId": thread, "tracker": "github",
        "host": "github.com", "scope": "ada/engine", "key": "12"})
}

fn number_12() -> Opened {
    Opened {
        reference: reference(ENGINE, 12),
        url: "https://github.com/ada/engine/issues/12".into(),
    }
}

/// Number 12 in a tab beside the open thread.
fn beside(desk: &mut Desk) {
    desk.app().show_issue(number_12());
    desk.client.steps(3);
    desk.serve();
    desk.client.steps(2);
    desk.asked();
}

/// The list of the open thread's links.
fn listed(desk: &mut Desk) {
    desk.app().show_linked_pull_requests();
    desk.client.steps(3);
    desk.serve();
    desk.client.steps(2);
}

#[test]
fn an_issue_of_the_list_is_linked_to_a_thread_that_is_chosen() {
    let mut desk = Desk::new(SIZE);
    desk.threads(|threads| {
        let mut archived = threads[1].clone();
        archived["id"] = json!("old");
        archived["title"] = json!("Archived thread");
        archived["archivedAt"] = json!(AT);
        threads.push(archived);
        threads[1]["issues"] = json!([link(ENGINE, 12)]);
    });
    desk.open_page();
    desk.client.click("The mill stops 12");
    desk.serve();
    desk.client.steps(2);
    desk.client.click_named("Link to thread");
    // Not to one that names it already, nor to one that is put away.
    assert!(desk.has("Mend the mill, Engine") && desk.has("Another thread, Linked"));
    assert!(!desk.shows("Archived thread"));
    desk.client.click("Another thread");
    assert_eq!(desk.commands(), [Value::Null; 0]);
    desk.client.type_text("nothing like it");
    assert!(desk.shows("No active threads found."));
    for _ in 0.."nothing like it".len() {
        desk.client.press(Key::Backspace);
    }
    desk.client.type_text("engine mend");
    desk.client.press(Key::Enter);
    assert_eq!(desk.commands(), [linking("t")]);
    assert!(!desk.client.has_named("Link issue to a thread"));
    // The keyboard is back on the button.
    assert_eq!(desk.focused().as_deref(), Some("Link to thread"));
    desk.asked();
    desk.settle(None);
    // The threads that name it are read again, and nothing else.
    let asked = desk.requests();
    let methods: Vec<_> = asked.iter().map(|one| one.0).collect();
    assert_eq!(methods, ["issues.linkedThreads"]);
    assert_eq!(desk.client.toasts(), [""; 0]);
    assert_eq!(desk.commands(), [Value::Null; 0], "one command and no turn");
}

#[test]
fn the_press_that_opens_the_threads_chooses_none() {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.client.click("The mill stops 12");
    desk.serve();
    desk.client.steps(2);
    desk.reach("Link to thread");
    let enter = |pressed, repeat| eframe::egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed,
        repeat,
        modifiers: eframe::egui::Modifiers::NONE,
    };
    desk.client.harness.event(enter(true, false));
    desk.client.steps(1);
    for _ in 0..10 {
        desk.client.harness.event(enter(true, true));
        desk.client.steps(1);
    }
    assert!(desk.client.has_named("Link issue to a thread"));
    assert_eq!(desk.commands(), [Value::Null; 0]);
    desk.client.harness.event(enter(false, false));
    desk.client.steps(1);
    desk.client.press(Key::Escape);
    assert!(!desk.client.has_named("Link issue to a thread"));
    assert_eq!(desk.commands(), [Value::Null; 0]);
}

#[test]
fn an_issue_beside_a_thread_is_linked_to_it_and_taken_off() {
    let mut desk = Desk::new(SIZE);
    beside(&mut desk);
    desk.client.click_named("Link to this thread");
    assert_eq!(desk.commands(), [linking("t")]);
    // Not twice while the server thinks, whatever asks for it.
    desk.client.click_named("Link to this thread");
    assert_eq!(desk.commands().len(), 1);
    desk.app().link_issue("t", &number_12().reference);
    assert_eq!(desk.commands().len(), 1);
    desk.settle(None);
    desk.names(json!([link(ENGINE, 12)]));
    assert_eq!(desk.app().linked_issue_count(), 1);
    desk.client.click_named("Unlink from this thread");
    assert_eq!(desk.commands(), [unlinking("t")]);
    desk.settle(None);
    desk.names(json!([]));
    assert!(desk.client.has_named("Link to this thread"));
    assert_eq!(desk.client.toasts(), [""; 0]);
}

#[test]
fn a_refusal_says_why_and_the_issue_can_be_linked_again() {
    let mut desk = Desk::new(SIZE);
    beside(&mut desk);
    desk.client.click_named("Link to this thread");
    desk.commands();
    desk.settle(Some("Thread t names 50 issues already."));
    assert_eq!(desk.client.toasts(), ["Could not link the issue"]);
    assert!(desk.shows("Thread t names 50 issues already."));
    desk.client.click_named("Link to this thread");
    assert_eq!(desk.commands(), [linking("t")]);
    // The receipt that a lost connection took does not hold the button for ever.
    desk.lose_connection();
    desk.client.click_named("Link to this thread");
    assert_eq!(
        desk.commands().len(),
        1,
        "nothing is sent without a connection"
    );
    desk.reconnect();
    desk.client.click_named("Link to this thread");
    assert_eq!(desk.commands().len(), 2);
}

#[test]
fn who_may_not_change_a_thread_reads_its_issues_all_the_same() {
    let named = json!({"issues": [link(ENGINE, 12)]});
    let reads = ["orchestration:read"];
    let mut desk = Desk::allowed(SIZE, capabilities(), named, Some(&reads));
    beside(&mut desk);
    assert!(desk.shows("What #12 is about."));
    assert!(!desk.client.has_named("Unlink from this thread"));
    listed(&mut desk);
    desk.client.click_named("More actions");
    assert!(desk.shows("Copy link") && !desk.shows("Unlink from thread"));
}

#[test]
fn the_issues_of_a_thread_show_with_its_pull_requests() {
    let pull = json!({"host": "github.com", "repository": "ada/engine", "number": 7,
        "url": "https://github.com/ada/engine/pull/7", "source": "manual", "linkedAt": AT,
        "snapshot": {"state": "open", "title": "Turn the mill", "author": {"login": "ada"},
            "syncedAt": AT, "updatedAt": AT, "headBranch": "mill", "baseBranch": "main"}});
    let agents = with(link(MILL, 5), json!({"source": "agent"}));
    let linear = json!({"tracker": "linear", "host": "linear.app", "scope": "ENG",
        "key": "ENG-7", "projectId": ENGINE, "url": "https://linear.app/x/ENG-7",
        "source": "manual", "linkedAt": AT, "displayKey": "ENG-7", "title": "From Linear"});
    let named = json!([link(ENGINE, 12), link(ENGINE, 13), agents, link(MILL, 6), linear,
        {"key": 3, "title": "Of a later server", "url": "https://x.example/3"}]);
    let mut desk = Desk::with(
        SIZE,
        capabilities(),
        json!({"pullRequests": [pull], "issues": named}),
    );
    desk.held[1]["state"] = json!({"category": "closed", "name": "Closed",
        "closeReason": "completed"});
    listed(&mut desk);
    let mut asked = desk.requests();
    asked.sort_by_key(|one| (one.0, one.1["key"].to_string()));
    let github = |key: &str| {
        json!({"projectId": ENGINE, "tracker": "github",
        "host": "github.com", "scope": "ada/engine", "key": key})
    };
    // Those of a repository of GitLab at once, the others one by one.
    assert_eq!(
        asked,
        [
            ("issues.detail", github("12")),
            ("issues.detail", github("13")),
            (
                "issues.detail",
                json!({"projectId": ENGINE, "tracker": "linear",
                "host": "linear.app", "scope": "ENG", "key": "ENG-7"})
            ),
            (
                "issues.summaries",
                json!({"projectId": MILL, "tracker": "gitlab",
                "host": "gitlab.example", "scope": "ada/mill", "keys": ["5", "6"]})
            ),
        ]
    );
    assert!(desk.shows("Turn the mill"));
    for name in [
        "#12 The mill stops 12, Open",
        "#13 The mill stops 13, Closed",
        "#5 The mill stops 5, Open",
        // The tracker did not say how these stand, or is not asked.
        "#6 The mill stops 6, not read yet",
        "ENG-7 From Linear, not read yet",
        "Of a later server, not read yet",
    ] {
        assert!(
            desk.client.has_named(name),
            "{name}: {:?}",
            desk.client.texts()
        );
    }
    assert!(desk.mentions("1 open · 1 linked · 6 issues"));
    // The issues first, as in T3.
    let texts = desk.client.texts();
    let top = |wanted: &str| {
        let found = texts.iter().find(|one| one.0 == wanted);
        found
            .unwrap_or_else(|| panic!("{wanted}: {texts:?}"))
            .1
            .top()
    };
    let down = ["Issues", "From Linear", "Pull requests", "Turn the mill"].map(top);
    assert!(down.is_sorted(), "{down:?}");
    assert!(desk.rest() > Duration::from_secs(1));

    // One that this version cannot tell opens where it is.
    desk.client.click("Of a later server");
    assert_eq!(desk.browsed(), ["https://x.example/3"]);
}

#[test]
fn a_server_that_cannot_read_several_issues_at_once_is_asked_for_each() {
    let methods = |can: Value| {
        let named = json!({"issues": [link(MILL, 5), link(MILL, 6)]});
        let mut desk = Desk::with(SIZE, can, named);
        listed(&mut desk);
        assert!(desk.client.has_named("#5 The mill stops 5, Open"));
        let asked = desk.requests().into_iter();
        asked.map(|one| one.0).collect::<Vec<_>>()
    };
    assert_eq!(methods(capabilities()), ["issues.summaries"]);
    let mut older = capabilities();
    older
        .as_object_mut()
        .unwrap()
        .remove("gitLabIssueSummaries");
    assert_eq!(methods(older), ["issues.detail", "issues.detail"]);
}

#[test]
fn a_row_says_what_was_read_last_of_its_issue() {
    let named = json!({"issues": [link(ENGINE, 12)]});
    let mut desk = Desk::with(SIZE, capabilities(), named);
    beside(&mut desk);
    assert!(desk.client.has_named("#12, Open"));
    // It is closed after its page read it, and before its row does.
    desk.held[0]["state"] = json!({"category": "closed", "name": "Closed"});
    listed(&mut desk);
    assert!(desk.client.has_named("#12 The mill stops 12, Closed"));
    // Its page is read later still.
    desk.held[0]["title"] = json!("The mill goes on");
    desk.app().show_issue(number_12());
    desk.client.steps(3);
    desk.client.click_named("Refresh issue");
    desk.serve();
    listed(&mut desk);
    assert!(desk.client.has_named("#12 The mill goes on, Closed"));
}

#[test]
fn a_row_opens_its_issue_and_its_menu_does_the_rest() {
    let named = json!({"issues": [link(ENGINE, 12), link(ENGINE, 13)]});
    let mut desk = Desk::with(SIZE, capabilities(), named);
    listed(&mut desk);
    let menu = |desk: &mut Desk| {
        let row = desk.client.named("#12 The mill stops 12, Open").rect();
        let more = row.right_bottom() - Vec2::new(14.0, 12.0);
        desk.client.click_at(more);
    };
    menu(&mut desk);
    assert_eq!(
        desk.client.click("Copy link").as_deref(),
        Some(&*number_12().url)
    );
    menu(&mut desk);
    desk.client.click("Open on host");
    assert_eq!(desk.browsed(), [number_12().url]);
    menu(&mut desk);
    desk.client.click("Unlink from thread");
    assert_eq!(desk.commands(), [unlinking("t")]);
    desk.settle(Some(""));
    assert_eq!(desk.client.toasts(), ["Could not unlink the issue"]);
    assert!(desk.shows("The server refused it."));
    desk.client.click("The mill stops 12");
    desk.serve();
    desk.client.steps(2);
    assert!(desk.shows("What #12 is about."));
    assert_eq!(desk.browsed(), [""; 0]);
}

#[test]
fn a_server_that_reads_no_issues_shows_the_links_of_a_thread_and_opens_them_outside() {
    let named = json!({"issues": [link(ENGINE, 12)]});
    let mut desk = Desk::with(SIZE, json!({}), named);
    listed(&mut desk);
    assert_eq!(desk.asked(), []);
    assert!(desk.shows("The mill stops 12") && desk.shows("1 issue"));
    // It links no pull request either: the button for one is not there.
    assert!(!desk.shows("Link"));
    desk.client.click("The mill stops 12");
    assert_eq!(desk.browsed(), [number_12().url]);
}

#[test]
fn many_issues_are_drawn_and_asked_about_where_they_show() {
    let named: Vec<Value> = (1..=400).map(|n| link(MILL, n)).collect();
    let mut desk = Desk::with(SIZE, capabilities(), json!({"issues": named}));
    desk.held = (1..=400).map(|n| entry(MILL, n)).collect();
    listed(&mut desk);
    let asked = desk.requests();
    let keys = |one: &(&str, Value)| one.1["keys"].as_array().expect("the keys").len();
    let keys: usize = asked.iter().map(keys).sum();
    assert!((10..80).contains(&keys), "{keys} issues were asked about");
    assert!(desk.rows().len() < 40);
    assert!(desk.rest() > Duration::from_secs(1));
}

/// Number 12 read beside the list, the server having threads of these titles besides its two: each
/// is like the second one, but for what it says.
fn among(others: &[(&str, Value)]) -> Desk {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.client.click("The mill stops 12");
    desk.serve();
    desk.client.steps(2);
    desk.threads(|threads| {
        for (title, own) in others {
            let named = json!({"id": title, "title": title});
            threads.push(with(with(threads[1].clone(), named), own.clone()));
        }
    });
    desk
}

/// The threads that number 12 can be linked to, of the second project's.
fn offered(desk: &mut Desk, titles: &[&'static str]) -> Vec<&'static str> {
    desk.client.click_named("Link to thread");
    assert!(desk.has("Mend the mill, Engine"), "the list is open");
    let mut offered = titles.to_vec();
    offered.retain(|title| desk.has(&format!("{title}, Mill")));
    desk.client.press(Key::Escape);
    offered
}

#[test]
fn a_thread_whose_tag_is_hidden_is_not_offered() {
    let mut desk = among(&[
        ("Private", json!({"tags": ["private"]})),
        // It belongs to a hidden one, and goes with it.
        (
            "Delegated",
            json!({"delegatedFrom": {"threadId": "Private"}}),
        ),
        ("Tagged", json!({"tags": ["later"]})),
    ]);
    let all = ["Another thread", "Private", "Delegated", "Tagged"];
    assert_eq!(offered(&mut desk, &all), all);
    desk.hide_tags(Some(&["private"]));
    assert_eq!(offered(&mut desk, &all), ["Another thread", "Tagged"]);
    desk.hide_tags(None);
    assert_eq!(offered(&mut desk, &all), all);
}

#[test]
fn a_step_of_a_workflow_is_offered_only_while_it_waits_for_the_owner() {
    let step = json!({"parentThreadId": "t", "workflowStep": true});
    let waits = json!({"lineage": step.clone(),
        "pendingRuntimeRequest": {"id": "q", "kind": "user_input"}});
    let mut desk = among(&[("Step", json!({"lineage": step})), ("Asking step", waits)]);
    let all = ["Another thread", "Step", "Asking step"];
    assert_eq!(offered(&mut desk, &all), ["Another thread", "Asking step"]);
}

#[test]
fn a_side_thread_is_not_offered() {
    let subagent = json!({"parentThreadId": "t", "relationshipToParent": "subagent"});
    let side_chat =
        json!({"parentThreadId": "t", "relationshipToParent": "fork", "sideChat": true});
    // A fork is a thread like the others.
    let fork = json!({"parentThreadId": "t", "relationshipToParent": "fork"});
    let mut desk = among(&[
        ("Subagent", json!({"lineage": subagent})),
        ("Side chat", json!({"lineage": side_chat})),
        ("Fork", json!({"lineage": fork})),
    ]);
    let all = ["Another thread", "Subagent", "Side chat", "Fork"];
    assert_eq!(offered(&mut desk, &all), ["Another thread", "Fork"]);
}

#[test]
fn a_temporary_chat_is_not_offered() {
    let mut desk = among(&[
        ("Chat", json!({"projectId": "chats"})),
        ("Temporary chat", json!({"projectId": "temporary"})),
    ]);
    desk.app().state.config["scratchWorkspaceRoot"] = json!("/fixture/scratch");
    desk.projects(|projects| {
        for (id, folder) in [("chats", "chats"), ("temporary", "temporary-chats")] {
            projects.push(json!({"id": id, "title": "Mill",
                "workspaceRoot": format!("/fixture/{folder}")}));
        }
    });
    let all = ["Another thread", "Chat", "Temporary chat"];
    assert_eq!(offered(&mut desk, &all), ["Another thread", "Chat"]);
}

#[test]
fn nothing_is_linked_when_every_thread_names_the_issue_already() {
    let mut desk = among(&[]);
    desk.threads(|threads| {
        for thread in threads {
            thread["issues"] = json!([link(ENGINE, 12)]);
        }
    });
    desk.client.click_named("Link to thread");
    assert!(desk.has("Mend the mill, Linked") && desk.has("Another thread, Linked"));
    desk.client.press(Key::Enter);
    desk.client.press(Key::ArrowDown);
    desk.client.press(Key::Enter);
    assert_eq!(desk.commands(), [Value::Null; 0]);
    assert!(desk.client.has_named("Link issue to a thread"), "it stays");
}

#[test]
fn an_issue_whose_host_or_address_is_not_known_cannot_be_linked() {
    // The server would refuse the link (`ThreadIssueLink`): the button says so beforehand.
    for (missing, button) in [
        (json!({}), true),
        (json!({"host": null}), false),
        (json!({"url": ""}), false),
    ] {
        let mut desk = Desk::new(SIZE);
        desk.held = vec![with(entry(ENGINE, 12), missing.clone())];
        desk.open_page();
        desk.client.click("The mill stops 12");
        desk.serve();
        desk.client.steps(2);
        assert!(desk.shows("What #12 is about."), "{missing}");
        assert_eq!(desk.takes("Link to thread"), button, "{missing}");
        desk.client.click_named("Link to thread");
        let asks = desk.client.has_named("Link issue to a thread");
        assert_eq!(asks, button, "{missing}");
    }
}

#[test]
fn the_number_of_a_row_says_who_linked_its_issue() {
    let by = |number, source| with(link(ENGINE, number), json!({"source": source}));
    let named = [
        (by(12, json!("manual")), "#12", "Linked by you"),
        (by(13, json!("agent")), "#13", "Linked by the agent"),
        // A later server's word, and none: nobody is named.
        (by(14, json!("workflow")), "#14", "Linked"),
        (by(15, json!(null)), "#15", "Linked"),
    ];
    let links: Vec<Value> = named.iter().map(|one| one.0.clone()).collect();
    let mut desk = Desk::with(SIZE, capabilities(), json!({"issues": links}));
    listed(&mut desk);
    for (_, number, words) in &named {
        let texts = desk.client.texts();
        let row = texts.iter().find(|one| one.0 == *number);
        let (_, place) = row.unwrap_or_else(|| panic!("{number}: {texts:?}"));
        desk.hover(place.center());
        let texts = desk.client.texts();
        let said = texts.iter().find_map(|one| one.0.split_once(" · "));
        let (who, when) = said.unwrap_or_else(|| panic!("{number}: {texts:?}"));
        assert_eq!(who, *words, "{number}");
        assert!(when.ends_with(" ago"), "{when}");
    }
    // What the server keeps is as it was, and nothing is sent of it.
    let thread = desk.app().current_thread().expect("the thread");
    assert_eq!(thread.issues, links);
    assert_eq!(desk.commands(), [Value::Null; 0]);
}
