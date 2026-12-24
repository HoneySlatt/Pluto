//! A side chat's tab: what its header does, and what goes when it closes.

use super::*;

/// The buttons of the pane's header, from its right edge.
const CLOSE: f32 = 18.0;
const MAIN_VIEW: f32 = 48.0;
const DELETE: f32 = 78.0;

fn press(desk: &mut Desk, button: f32) {
    let right = desk.harness.ctx.content_rect().right();
    desk.click_at(egui::pos2(right - button, 52.0 + 18.0));
}

/// This side chat of `a` in a tab beside it, with the server's content.
fn open(desk: &mut Desk, thread: Value) -> String {
    let id = thread["id"].as_str().expect("an id").to_owned();
    list(desk, thread);
    desk.app().open_related_thread(&id, None);
    desk.steps(3);
    super::super::side_by_side::content(desk, &id, json!({}));
    desk.sent();
    assert_eq!(tabs(desk, "a"), beside(&id));
    id
}

/// Closed by its cross, its tab's or the shortcut, a side chat that nobody used goes away, and
/// nothing is said whatever the server answers: it alone knows whether it was used.
#[test]
fn an_unused_side_chat_goes_with_its_tab() {
    for by in ["cross", "close", "all"] {
        let mut desk = desk();
        let id = open(&mut desk, chat("s", "a"));
        match by {
            "cross" => press(&mut desk, CLOSE),
            "close" => desk.app().close_panel_tab(0, true),
            _ => desk.app().close_panel_tab(0, false),
        }
        desk.steps(3);
        let delete = command(&mut desk);
        if_unused(&delete, &id);
        assert_eq!(tabs(&mut desk, "a").1, None);
        desk.answer(&delete, Some("The side chat is in use."));
        assert!(!desk.shows("in use"), "{:?}", desk.texts());
    }
}

/// Nor is one opened again that went with its tab.
#[test]
fn a_closed_view_that_is_gone_does_not_come_back() {
    let mut desk = desk();
    open(&mut desk, chat("s", "a"));
    press(&mut desk, CLOSE);
    let delete = command(&mut desk);
    desk.answer(&delete, None);
    unlist(&mut desk, "s");
    assert!(!desk.app().reopen_closed_view());
    assert_eq!(tabs(&mut desk, "a").1, None);
    // One that was used does.
    open(&mut desk, used("t", "a"));
    press(&mut desk, CLOSE);
    assert!(desk.app().reopen_closed_view());
    desk.steps(2);
    assert_eq!(tabs(&mut desk, "a"), beside("t"));
}

/// One that was used, that holds words, a file or a comment, or whose message is on its way, stays.
/// A quote put there by "Ask in side chat" is not words of the user's.
#[test]
fn a_side_chat_in_use_stays() {
    type Use = fn(&mut Desk);
    let write = |desk: &mut Desk, text: &str| {
        desk.app().in_panel_pane(|app| app.composer = text.into());
    };
    let commented = |desk: &mut Desk, comment: &str| {
        let quote = format!("{} ", quoted());
        desk.app().in_panel_pane(|app| app.composer = quote);
        desk.steps(3);
        let pencil = egui::Id::new(("composer-citation", true, 0usize)).with("pencil");
        let pencil = desk.harness.ctx.read_response(pencil);
        desk.click_at(pencil.expect("the quote is drawn").rect.center());
        desk.harness.event(egui::Event::Text(comment.into()));
        desk.steps(2);
        assert_eq!(
            desk.app().in_panel_pane(|app| app.composer.clone()),
            Some(format!("{} ", quoted())),
            "it is not in the prompt yet"
        );
    };
    let mut cases: Vec<(&str, Use, bool)> = vec![
        ("nothing", |_| {}, false),
        (
            "words",
            |desk| {
                desk.app()
                    .in_panel_pane(|app| app.composer = "half a question".into());
            },
            true,
        ),
        (
            "a quote",
            |desk| {
                desk.app()
                    .in_panel_pane(|app| app.composer = format!("{} ", quoted()));
            },
            false,
        ),
        (
            "a quote and words",
            |desk| {
                desk.app()
                    .in_panel_pane(|app| app.composer = format!("{} why?", quoted()));
            },
            true,
        ),
        (
            "a file",
            |desk| {
                let reading = desk.app().in_panel_pane(|app| app.incoming_images.clone());
                push(&reading.expect("a pane"), "notes.txt");
                desk.steps(2);
            },
            true,
        ),
        (
            "a message on its way",
            |desk| {
                desk.app().in_panel_pane(|app| app.composer = "why?".into());
                click_panel_composer(desk);
                desk.key(egui::Key::Enter, NONE);
                assert_eq!(desk.commands_of("message.dispatch").len(), 1);
            },
            true,
        ),
        (
            "an older server",
            |desk| {
                let capabilities = &mut desk.app().state.config["environment"]["capabilities"];
                capabilities["sideChats"] = json!(false);
            },
            true,
        ),
    ];
    // Its content is not known when the tab closes.
    cases.push((
        "a file being read",
        |desk| {
            let reading = desk.app().in_panel_pane(|app| app.incoming_images.clone());
            // The reader never ends.
            std::mem::forget(reading);
        },
        true,
    ));
    cases.push((
        "a run without a message",
        |desk| {
            let mut run = chat("s", "a");
            run["latestRunId"] = json!("r");
            list(desk, run);
        },
        true,
    ));
    for (what, act, stays) in cases {
        let mut desk = desk();
        open(&mut desk, chat("s", "a"));
        act(&mut desk);
        desk.steps(2);
        desk.commands();
        press(&mut desk, CLOSE);
        assert_eq!(tabs(&mut desk, "a").1, None, "{what}");
        let left = desk.commands();
        assert_eq!(left.is_empty(), stays, "{what}: {left:?}");
        // Opened again, what was written is there.
        if what == "words" {
            desk.app().open_related_thread("s", None);
            desk.steps(3);
            assert_eq!(panel_text(&mut desk), "half a question");
        }
    }

    // A comment that was not saved, one too long to be kept in the quote included.
    for comment in ["half a comment", &"x".repeat(8_001)] {
        let mut desk = desk();
        open(&mut desk, chat("s", "a"));
        commented(&mut desk, comment);
        desk.app().close_panel_tab(0, true);
        desk.steps(2);
        assert_eq!(desk.commands(), [] as [Value; 0], "{}", comment.len());
    }

    let mut desk = desk();
    open(&mut desk, used("s", "a"));
    write(&mut desk, "");
    press(&mut desk, CLOSE);
    assert_eq!(desk.commands(), [] as [Value; 0]);

    // A subagent is never deleted by its tab.
    let mut desk = super::desk();
    open(&mut desk, child("n", "a"));
    press(&mut desk, CLOSE);
    assert_eq!(desk.commands(), [] as [Value; 0]);
}

/// Hidden by another tab, another thread or a narrower panel, it is not closed: nothing goes.
#[test]
fn a_hidden_tab_is_not_a_closed_one() {
    let mut desk = desk();
    open(&mut desk, chat("s", "a"));
    desk.app().open_subagents();
    desk.steps(3);
    desk.select("b");
    desk.select("a");
    desk.app().panel_mut().expect("a panel").open = false;
    desk.steps(3);
    desk.app().forget_server();
    desk.steps(3);
    assert_eq!(desk.commands(), [] as [Value; 0]);
}

/// "Open in main view" moves an unused one instead of closing it, with what is written in it.
#[test]
fn it_moves_to_the_main_view_whole() {
    let mut desk = desk();
    open(&mut desk, chat("s", "a"));
    press(&mut desk, MAIN_VIEW);
    desk.steps(3);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert_eq!(desk.app().selected.as_deref(), Some("s"));

    let mut desk = super::desk();
    open(&mut desk, chat("s", "a"));
    desk.app().composer = "to a".into();
    desk.app()
        .in_panel_pane(|app| app.composer = "aside".into());
    press(&mut desk, MAIN_VIEW);
    desk.steps(3);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    let app = desk.app();
    assert_eq!(app.selected.as_deref(), Some("s"));
    assert_eq!(app.composer, "aside");
    desk.select("a");
    assert_eq!(desk.app().composer, "to a");
    assert_eq!(tabs(&mut desk, "a"), nowhere());
    // The list opens it beside its parent again.
    desk.app().open_thread_route("s".into());
    desk.steps(3);
    assert_eq!(tabs(&mut desk, "a"), beside("s"));
    assert_eq!(panel_text(&mut desk), "aside");
}

/// Delete asks first, and its tab stays until the server did it.
#[test]
fn delete_asks_and_waits_for_the_server() {
    let delete = json!({"type": "thread.delete", "threadId": "s"});
    let without_id = |mut command: Value| {
        command
            .as_object_mut()
            .expect("a command")
            .remove("commandId");
        command
    };
    let mut desk = desk();
    open(&mut desk, used("s", "a"));
    desk.app()
        .in_panel_pane(|app| app.composer = "half a question".into());
    press(&mut desk, DELETE);
    assert!(
        desk.shows("Delete side chat \"Aside s\"?"),
        "{:?}",
        desk.texts()
    );
    assert!(desk.shows("This permanently clears its conversation history."));
    desk.key(egui::Key::Escape, NONE);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    press(&mut desk, DELETE);
    desk.click("Delete");
    let sent = command(&mut desk);
    assert_eq!(without_id(sent.clone()), delete);
    assert_eq!(tabs(&mut desk, "a"), beside("s"));
    // Asked already: once is enough.
    press(&mut desk, DELETE);
    assert!(!desk.shows("Delete side chat \"Aside s\"?"));
    desk.answer(&sent, Some("The agent still runs."));
    assert!(
        desk.shows("Could not delete the side chat"),
        "{:?}",
        desk.texts()
    );
    assert!(desk.shows("The agent still runs."));
    assert_eq!(tabs(&mut desk, "a"), beside("s"));
    assert_eq!(panel_text(&mut desk), "half a question");

    press(&mut desk, DELETE);
    desk.click("Delete");
    let sent = command(&mut desk);
    // Another thread is open by the time it is done: its tab goes all the same.
    desk.select("b");
    desk.answer(&sent, None);
    assert_eq!(tabs(&mut desk, "a"), nowhere());
    assert!(!desk.app().has_draft("s"));
    assert!(!desk.app().reopen_closed_view());

    // Without the question, when that is how the user wants it.
    let mut desk = super::desk();
    desk.app().client_settings["confirmThreadDelete"] = json!(false);
    open(&mut desk, used("s", "a"));
    press(&mut desk, DELETE);
    assert_eq!(without_id(command(&mut desk)), delete);
}

/// "Add to chat" puts the side chat in its parent's next message, once there is something in it.
#[test]
fn add_to_chat_gives_it_to_the_next_message() {
    let mut desk = desk();
    let capabilities = &mut desk.app().state.config["environment"]["capabilities"];
    capabilities["inlineMessageContext"] = json!(true);
    open(&mut desk, chat("s", "a"));
    desk.click("Add to chat");
    assert_eq!(desk.app().composer, "", "nothing to add yet");
    list(&mut desk, used("s", "a"));
    desk.app().composer = "see".into();
    desk.click("Add to chat");
    let app = desk.app();
    assert!(app.composer.starts_with("see ["), "{:?}", app.composer);
    assert_eq!(app.composer_contexts.len(), 1);
    assert_eq!(app.composer_contexts[0]["kind"], "thread");
    assert_eq!(app.composer_contexts[0]["threadId"], "s");
    assert_eq!(
        app.in_panel_pane(|app| app.composer.clone()).as_deref(),
        Some("")
    );
    assert!(
        !desk.shows("Added to the main thread's next message"),
        "it shows"
    );
    // It goes with the message.
    desk.commands();
    desk.click_composer();
    desk.key(egui::Key::Enter, NONE);
    let sent = command(&mut desk);
    assert_eq!(sent["threadId"], "a");
    assert_eq!(sent["type"], "message.dispatch");
    assert!(sent.to_string().contains("\"threadId\":\"s\""), "{sent}");

    // Covered by the panel, the main composer changes unseen: it is said.
    let mut desk = super::desk();
    open(&mut desk, used("s", "a"));
    desk.harness.set_size(egui::vec2(360.0, 900.0));
    desk.steps(4);
    desk.click("Add to chat");
    assert_eq!(desk.app().composer_contexts.len(), 1);
    assert!(
        desk.shows("Added to the main thread's next message"),
        "{:?}",
        desk.texts()
    );
}

/// Every button is there in the narrowest window, the title gives them the room, and so does the
/// question that Delete asks.
#[test]
fn the_header_fits_a_phone() {
    let mut desk = desk();
    let mut long = used("s", "a");
    long["title"] = json!("A very long question about the way that the whole of it is made");
    open(&mut desk, long);
    desk.harness.set_size(egui::vec2(360.0, 900.0));
    desk.steps(5);
    let texts = desk.texts();
    let add = texts.iter().find(|(text, _)| text == "Add to chat");
    let add = add.expect("the button").1;
    let title = texts
        .iter()
        .rev()
        .find(|(text, _)| text.starts_with("A very"));
    let title = title.expect("the title").1;
    assert!(title.right() <= add.left(), "{title:?} {add:?}");
    assert!(title.width() > 60.0, "{title:?}");
    press(&mut desk, DELETE);
    let texts = desk.texts();
    let asked = texts
        .iter()
        .find(|(text, _)| text.starts_with("Delete side chat"));
    let asked = asked.expect("the question").1;
    assert!(asked.left() >= 32.0 && asked.right() <= 328.0, "{asked:?}");
    desk.key(egui::Key::Escape, NONE);
    press(&mut desk, CLOSE);
    assert_eq!(tabs(&mut desk, "a").1, None);
}

/// Where the panel reaches the window's edge, its first tab starts after the sidebar's button, and
/// both can be pressed.
#[test]
fn the_first_tab_is_beside_the_sidebars_button() {
    for (width, maximized) in [
        (360.0, false),
        (640.0, false),
        (640.0, true),
        (1440.0, false),
    ] {
        let mut desk = desk();
        open(&mut desk, used("s", "a"));
        desk.app().panel_mut().expect("a panel").maximized = maximized;
        desk.harness.set_size(egui::vec2(width, 900.0));
        desk.steps(5);
        let sidebar = [egui::pos2(13.0, 12.0), egui::pos2(41.0, 40.0)];
        let sidebar = egui::Rect::from_two_pos(sidebar[0], sidebar[1]);
        let texts = desk.texts();
        let tab = texts.iter().find(|(text, _)| text.starts_with("Aside"));
        let label = tab.expect("the tab").1;
        // Its icon, which closes it, is left of its title.
        let icon = label.left_center() - egui::vec2(12.0, 0.0);
        if width < 768.0 {
            assert!(icon.x - 8.0 > sidebar.right(), "{width}: {label:?}");
            desk.click_at(sidebar.center());
            assert!(desk.app().sidebar_sheet_open, "{width}");
            desk.app().sidebar_sheet_open = false;
            desk.steps(2);
        }
        desk.click_at(icon);
        assert_eq!(tabs(&mut desk, "a"), nowhere(), "{width}");
    }
}

/// The thread's details name its side chats apart from its forks, and open them beside it; in the
/// side chat's own, the parent is the parent.
#[test]
fn the_details_have_the_side_chats() {
    let details = |desk: &mut Desk| {
        desk.app().open_menu = Some(crate::ui::thread_details::MENU.into());
        desk.steps(3);
    };
    let mut desk = desk();
    let mut running = used("s", "a");
    running["activityRunStatus"] = json!("running");
    list(&mut desk, running);
    details(&mut desk);
    assert!(desk.shows("Side chats · 1 running"), "{:?}", desk.texts());
    assert!(!desk.shows("Lineage"));
    list(&mut desk, used("s", "a"));
    let mut fork = row("f");
    fork["title"] = json!("A fork");
    fork["lineage"] = json!({"parentThreadId": "a", "relationshipToParent": "fork",
        "rootThreadId": "a"});
    list(&mut desk, fork);
    details(&mut desk);
    let texts = desk.texts();
    let top = |label: &str| {
        let mut found = texts.iter().filter(|(text, _)| text == label);
        found.next_back().expect(label).1.top()
    };
    assert!(top("Lineage") < top("A fork") && top("A fork") < top("Side chats"));
    assert!(top("Side chats") < top("Aside s"));
    desk.click("Aside s");
    assert_eq!(tabs(&mut desk, "a"), beside("s"));

    desk.open("s", json!({}));
    details(&mut desk);
    assert!(desk.shows("Lineage") && !desk.shows("Side chats"));

    // The side chat is the parent of its own agents, not one of their side chats.
    list(&mut desk, child("t", "s"));
    desk.open("t", json!({}));
    details(&mut desk);
    assert!(desk.shows("Lineage") && desk.shows("Aside s"));
    assert!(!desk.shows("Side chats"), "{:?}", desk.texts());
}
