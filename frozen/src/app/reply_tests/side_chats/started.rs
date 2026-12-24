//! How a side chat starts: each entry, each step, and what stops it.

use super::*;

/// `/side` with words: the thread is forked at its last stable point, the fork gets the words once
/// the list has it, and its tab opens once the server took them, with the keyboard.
#[test]
fn a_question_asked_aside_leaves_the_thread_alone() {
    let mut desk = desk();
    let first = fork(&mut desk, "/side why  this\nfile?");
    let id = target(&first);
    let mut sent = first.clone();
    let ids = sent.as_object_mut().expect("a command");
    assert!(ids.remove("commandId").is_some_and(|id| id.is_string()));
    assert_eq!(
        sent,
        json!({"type": "thread.fork", "createdBy": "user", "creationSource": "web",
            "sourceThreadId": "a", "targetThreadId": id, "sideChat": true,
            "sourcePoint": {"type": "latest_stable"}, "title": "Side chat"})
    );
    assert_eq!(desk.app().composer, "");
    // Neither the answer nor the list is enough alone.
    desk.answer(&first, None);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    list(&mut desk, chat(&id, "a"));
    let message = command(&mut desk);
    let mut sent = message.clone();
    let ids = sent.as_object_mut().expect("a command");
    for id in ["commandId", "messageId"] {
        assert!(ids.remove(id).is_some_and(|id| id.is_string()), "{id}");
    }
    assert_eq!(
        sent,
        json!({"type": "message.dispatch", "createdBy": "user", "creationSource": "web",
            "threadId": id, "text": "why  this\nfile?", "titleSeed": "why  this\nfile?",
            "attachments": [], "modelSelection": {"instanceId": "codex", "model": "gpt"},
            "dispatchMode": {"type": "start_immediately"}, "deliveryIntent": "auto"})
    );
    assert_eq!(tabs(&mut desk, "a"), nowhere(), "it is not sent yet");
    desk.answer(&message, None);
    assert_eq!(tabs(&mut desk, "a"), beside(&id));
    assert_eq!(typed_in_panel(&mut desk).as_deref(), Some("k"));
    let app = desk.app();
    assert_eq!(app.selected.as_deref(), Some("a"));
    assert_eq!(app.composer, "");
    assert_eq!(desk.commands(), [] as [Value; 0]);
}

/// The list can have the fork before its answer comes: nothing starts twice.
#[test]
fn the_list_can_be_first() {
    let mut desk = desk();
    let fork = fork(&mut desk, "/side why?");
    let id = target(&fork);
    list(&mut desk, chat(&id, "a"));
    assert_eq!(desk.commands(), [] as [Value; 0]);
    desk.answer(&fork, None);
    let message = command(&mut desk);
    assert_eq!(message["threadId"], json!(id));
}

/// Alone, `/btw` opens an empty side chat; so does the panel's launcher, by its key or a click.
#[test]
fn a_side_chat_opens_empty() {
    for by in ["/btw ", "key", "click"] {
        let mut desk = desk();
        if by.starts_with('/') {
            send(&mut desk, by);
        } else {
            desk.app().panel_mut().expect("a panel").open = true;
            desk.steps(3);
            assert!(desk.shows("Side chat"), "{:?}", desk.texts());
            if by == "key" {
                desk.key(egui::Key::S, NONE);
            } else {
                desk.click("Side chat");
            }
        }
        let fork = command(&mut desk);
        assert_eq!(fork["type"], "thread.fork", "{by}");
        assert_eq!(fork["sideChat"], true);
        let id = made(&mut desk, &fork);
        assert_eq!(desk.commands(), [] as [Value; 0], "{by}");
        assert_eq!(tabs(&mut desk, "a"), beside(&id), "{by}");
        assert_eq!(typed_in_panel(&mut desk).as_deref(), Some("k"), "{by}");
    }
}

/// The words selected in an answer go in the side chat's own composer, unsent, and the main one
/// keeps what it holds.
#[test]
fn a_quote_waits_in_the_side_chats_composer() {
    let mut desk = desk();
    desk.app().composer = "half a thought".into();
    assert!(desk.app().ask_in_side_chat("> quoted"));
    let fork = command(&mut desk);
    let id = made(&mut desk, &fork);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert_eq!(tabs(&mut desk, "a"), beside(&id));
    assert_eq!(panel_text(&mut desk), "> quoted ");
    assert_eq!(typed_in_panel(&mut desk).as_deref(), Some("> quoted k"));
    assert_eq!(desk.app().composer, "half a thought");
}

/// The composer's choices are the side chat's: its model goes with the message, its rights before.
#[test]
fn a_side_chat_starts_as_its_parent_would_go_on() {
    let choose = |desk: &mut Desk| {
        let mut model = desk.app().composer_model_selection(false);
        model.model = "gpt-mini".into();
        let app = desk.app();
        app.composer_selection.insert("a".into(), model);
        app.composer_runtime
            .insert("a".into(), "approval-required".into());
    };
    let mut asked = desk();
    choose(&mut asked);
    let first = fork(&mut asked, "/side why?");
    let id = made(&mut asked, &first);
    let mode = command(&mut asked);
    assert_eq!(mode["type"], "thread.runtime-mode.set");
    assert_eq!(
        (&mode["threadId"], &mode["runtimeMode"]),
        (&json!(id), &json!("approval-required"))
    );
    asked.answer(&mode, None);
    let message = command(&mut asked);
    assert_eq!(message["threadId"], json!(id));
    assert_eq!(message["modelSelection"]["model"], "gpt-mini");
    asked.answer(&message, None);
    assert_eq!(tabs(&mut asked, "a"), beside(&id));

    // Opened empty, its composer has them, and nothing is set for its parent.
    let mut empty = desk();
    choose(&mut empty);
    empty
        .app()
        .start_side_chat(crate::ui::side_chat::Opening::Nothing);
    let first = command(&mut empty);
    let id = made(&mut empty, &first);
    assert_eq!(empty.commands(), [] as [Value; 0]);
    let app = empty.app();
    assert_eq!(app.composer_runtime[&id], "approval-required");
    assert_eq!(app.composer_selection[&id].model, "gpt-mini");
}

/// The files attached go with the question, which waits for the last of them.
#[test]
fn files_go_with_the_question() {
    let mut desk = desk();
    desk.attach("notes.txt");
    send(&mut desk, "/side read it");
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert_eq!(desk.app().composer, "/side read it");
    let uploaded = |desk: &mut Desk| {
        desk.app().composer_files[0].upload = Some(Ok("staged".into()));
        desk.steps(2);
    };
    uploaded(&mut desk);
    let fork = fork(&mut desk, "/side read it");
    assert!(desk.app().composer_files.is_empty());
    made(&mut desk, &fork);
    let message = command(&mut desk);
    let attachments = message["attachments"].as_array().expect("a list");
    assert_eq!(attachments.len(), 1, "{message}");
    assert_eq!(attachments[0]["name"], "notes.txt");

    // Alone with `/side`, a file is a first message too.
    let mut desk = super::desk();
    desk.attach("notes.txt");
    uploaded(&mut desk);
    let fork = super::fork(&mut desk, "/side ");
    made(&mut desk, &fork);
    let message = command(&mut desk);
    assert_eq!(message["text"], "");
    assert_eq!(message["attachments"][0]["name"], "notes.txt");
}

/// Where no side chat can start: why is said, nothing leaves, and what was typed stays.
#[test]
fn a_thread_without_side_chats_says_why() {
    let gone = |desk: &mut Desk, change: fn(&mut Value)| {
        let mut thread = row("a");
        change(&mut thread);
        list(desk, thread);
    };
    let mut older = Desk::new();
    older.steps(1);
    let mut aside = desk();
    gone(&mut aside, |thread| *thread = chat("a", "b"));
    let mut subagent = desk();
    gone(&mut subagent, |thread| *thread = child("a", "b"));
    let mut draft = desk();
    draft.app().start_draft(None);
    draft.steps(3);
    let cases = [
        (older, "Update this environment's server to use side chats."),
        (aside, "Side chats cannot start side chats."),
        (subagent, "Subagent threads cannot start side chats."),
        (draft, "Side chats start after the first message."),
    ];
    for (mut desk, why) in cases {
        desk.commands();
        send(&mut desk, "/side why?");
        assert_eq!(desk.commands(), [] as [Value; 0], "{why}");
        assert!(
            desk.requests()
                .iter()
                .all(|(_, method, _)| *method != "orchestration.launchThread")
        );
        assert!(
            desk.shows("Side chat not started"),
            "{why}: {:?}",
            desk.texts()
        );
        assert!(desk.shows(why), "{why}: {:?}", desk.texts());
        assert_eq!(desk.app().composer, "/side why?");
        // Nothing offers what cannot be had there.
        assert!(!desk.app().side_chat_offered());
    }
}

/// A subagent in the panel has its own composer, where `/side` would open a tab over it.
#[test]
fn a_thread_in_the_panel_starts_none() {
    let mut desk = desk();
    list(&mut desk, chat("s", "a"));
    list(&mut desk, child("n", "a"));
    for (thread, why) in [
        ("s", "Side chats cannot start side chats."),
        ("n", "Subagent threads cannot start side chats."),
    ] {
        desk.app().open_related_thread(thread, None);
        desk.steps(3);
        desk.commands();
        let blocked = desk.app().in_panel_pane(|app| {
            app.composer = "/side why?".into();
            assert!(app.send_aside());
            assert!(!app.side_chat_offered());
            (app.side_chat_blocked(), app.composer.clone())
        });
        assert_eq!(blocked, Some((Some(why), "/side why?".into())));
        assert_eq!(desk.commands(), [] as [Value; 0]);
    }
}

/// What the server or the list says no to: the words come back where they were typed, and a fork
/// that was made does not stay behind.
#[test]
fn a_refusal_gives_the_words_back() {
    // The fork itself: there is nothing to undo.
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    desk.answer(&first, Some("There is no stable point yet."));
    assert_eq!(desk.app().composer, "/side why?");
    assert!(
        desk.shows("Could not start a side chat"),
        "{:?}",
        desk.texts()
    );
    assert!(desk.shows("There is no stable point yet."));
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert_eq!(tabs(&mut desk, "a"), nowhere());
    // Another one asks for another fork.
    let again = fork(&mut desk, "/side why?");
    assert_ne!(target(&again), target(&first));

    // The list never shows it.
    let mut desk = super::desk();
    let first = fork(&mut desk, "/side why?");
    desk.answer(&first, None);
    assert_eq!(desk.app().composer, "");
    desk.app().side_chats.expire_for_tests();
    desk.steps(2);
    assert_eq!(desk.app().composer, "/side why?");
    assert!(
        desk.shows("did not reach this client"),
        "{:?}",
        desk.texts()
    );
    if_unused(&command(&mut desk), &target(&first));
    // Listed later all the same: it is not taken for one that starts.
    list(&mut desk, chat(&target(&first), "a"));
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert_eq!(tabs(&mut desk, "a"), nowhere());

    // The first message.
    let mut desk = super::desk();
    let first = fork(&mut desk, "/side why?");
    let id = made(&mut desk, &first);
    let message = command(&mut desk);
    desk.answer(&message, Some("The agent is signed out."));
    assert_eq!(desk.app().composer, "/side why?");
    // Of the thread in sight: the side chat that it was for is not there to be named.
    assert!(
        desk.shows("Your text is back in the composer."),
        "{:?}",
        desk.texts()
    );
    assert!(desk.shows("The agent is signed out."), "{:?}", desk.texts());
    let delete = command(&mut desk);
    if_unused(&delete, &id);
    assert_eq!(tabs(&mut desk, "a"), nowhere());
    // Used elsewhere meanwhile, it stays: nothing is said.
    desk.answer(&delete, Some("The side chat is in use."));
    assert!(!desk.shows("in use"), "{:?}", desk.texts());
}

/// What was typed since is not lost either, and a quote that could not open one stays in place.
#[test]
fn what_was_typed_since_stays() {
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    desk.harness.event(egui::Event::Text("next".into()));
    desk.steps(2);
    desk.answer(&first, Some("No."));
    let text = desk.app().composer.clone();
    assert!(
        text.contains("/side why?") && text.contains("next"),
        "{text:?}"
    );
}

/// The main view shows another thread by the time an answer comes: the words go back to the draft
/// they came from, and a tab opens on its own thread without taking the keyboard.
#[test]
fn an_answer_finds_the_thread_it_was_asked_from() {
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    desk.select("b");
    desk.app().composer = "to b".into();
    desk.answer(&first, Some("No."));
    assert_eq!(desk.app().composer, "to b");
    assert!(desk.shows("Thread a"), "{:?}", desk.texts());
    desk.select("a");
    assert_eq!(desk.app().composer, "/side why?");

    let mut desk = super::desk();
    let first = fork(&mut desk, "/side why?");
    desk.select("b");
    let id = target(&first);
    desk.answer(&first, None);
    list(&mut desk, chat(&id, "a"));
    let message = command(&mut desk);
    assert_eq!(message["threadId"], json!(id));
    desk.answer(&message, None);
    assert_eq!(tabs(&mut desk, "a"), beside(&id));
    assert_eq!(tabs(&mut desk, "b"), nowhere());
    desk.click_composer();
    desk.harness.event(egui::Event::Text("k".into()));
    desk.steps(2);
    assert_eq!(desk.app().composer, "k");
    assert_eq!(desk.app().selected.as_deref(), Some("b"));
}

/// The parent goes while its side chat starts: the words are in a draft still, or were sent, and no
/// tab opens on a thread that is not there.
#[test]
fn the_parent_can_go_meanwhile() {
    // Before the fork is refused.
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    unlist(&mut desk, "a");
    desk.answer(&first, Some("The thread is gone."));
    let rows = desk.app().draft_rows(None);
    assert_eq!(rows.len(), 1);
    desk.app().open_draft_session(&rows[0].key);
    desk.steps(2);
    assert_eq!(desk.app().composer, "/side why?");
    assert_eq!(tabs(&mut desk, "a"), nowhere());

    // Before an empty one is listed: it goes too.
    let mut desk = super::desk();
    desk.app()
        .start_side_chat(crate::ui::side_chat::Opening::Nothing);
    let first = command(&mut desk);
    unlist(&mut desk, "a");
    let id = made(&mut desk, &first);
    if_unused(&command(&mut desk), &id);
    assert_eq!(tabs(&mut desk, "a").1, None);
}

/// The tab opens on the answer to the first message, and on no other: closed before, it would take
/// its side chat away.
#[test]
fn the_tab_waits_for_the_message() {
    let mut desk = desk();
    let app = desk.app();
    app.composer_runtime
        .insert("a".into(), "approval-required".into());
    let first = fork(&mut desk, "/side why?");
    let id = made(&mut desk, &first);
    let mode = command(&mut desk);
    assert_eq!(mode["type"], "thread.runtime-mode.set");
    // Something else is asked of the thread meanwhile.
    let rename = json!({"type": "thread.meta.update", "commandId": "c", "threadId": "a"});
    desk.app().dispatch(rename.clone());
    desk.answer(&rename, None);
    desk.answer(&mode, None);
    assert_eq!(tabs(&mut desk, "a"), nowhere());
    let messages = desk.commands_of("message.dispatch");
    assert_eq!(messages.len(), 1);
    assert_eq!(tabs(&mut desk, "a"), nowhere());
    desk.answer(&messages[0], None);
    assert_eq!(tabs(&mut desk, "a"), beside(&id));
}

/// One at a time: the second waits for its turn in the composer.
#[test]
fn a_second_one_waits() {
    let mut desk = desk();
    let first = fork(&mut desk, "/side one");
    send(&mut desk, "/side two");
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert_eq!(desk.app().composer, "/side two");
    assert!(desk.shows("Another side chat is starting."));
    let id = made(&mut desk, &first);
    let message = command(&mut desk);
    assert_eq!(message["text"], "one");
    desk.answer(&message, None);
    assert_eq!(tabs(&mut desk, "a"), beside(&id));
    let second = fork(&mut desk, "/side two");
    assert_ne!(target(&second), id);
}

/// In the answer to a question it is no answer, except where there are no side chats.
#[test]
fn a_question_can_be_left_for_a_side_chat() {
    let mut desk = desk();
    desk.ask(name());
    desk.app().composer = "set aside".into();
    desk.click_composer();
    desk.harness.event(egui::Event::Text("/side why?".into()));
    desk.steps(2);
    desk.key(egui::Key::Enter, NONE);
    let first = command(&mut desk);
    assert_eq!(first["type"], "thread.fork");
    let draft = |desk: &mut Desk| {
        let app = desk.app();
        let asked = crate::requests::derive(&app.current_detail().expect("content"));
        app.question_draft(&asked.user_inputs[0].questions[0])
            .custom
    };
    assert_eq!(draft(&mut desk), "", "the question waits for its answer");
    assert!(desk.shows("Which name?"));
    made(&mut desk, &first);
    assert_eq!(command(&mut desk)["text"], "why?");

    // Refused, the words are not lost: they are in the prompt, and still no answer.
    let mut desk = super::desk();
    desk.ask(name());
    desk.app().composer = "set aside".into();
    desk.click_composer();
    desk.harness.event(egui::Event::Text("/side why?".into()));
    desk.steps(2);
    desk.key(egui::Key::Enter, NONE);
    let first = command(&mut desk);
    desk.answer(&first, Some("No."));
    assert_eq!(desk.app().composer, "set aside\n\n/side why?");
    assert_eq!(draft(&mut desk), "");
    assert_eq!(desk.commands(), [] as [Value; 0]);

    // On a server without them, it is an answer like any other.
    let mut desk = Desk::new();
    desk.ask(name());
    desk.click_composer();
    desk.harness.event(egui::Event::Text("/side why?".into()));
    desk.steps(2);
    desk.key(egui::Key::Enter, NONE);
    let answer = command(&mut desk);
    assert_eq!(answer["type"], "runtime-request.respond");
    assert_eq!(answer["answers"], json!({"q": "/side why?"}));
}

/// `/side` and `/btw` are in the menu where they can be had, with why when they cannot start now;
/// picked, they wait for the question.
#[test]
fn the_menu_has_it_where_it_can_be_had() {
    let open = |desk: &mut Desk, text: &str| {
        desk.click_composer();
        desk.harness.event(egui::Event::Text(text.into()));
        desk.steps(4);
    };
    let mut desk = desk();
    open(&mut desk, "/");
    assert!(
        desk.shows("/side") && desk.shows("/btw"),
        "{:?}",
        desk.texts()
    );
    assert!(desk.shows("Ask a side question in a new side chat"));
    desk.key(egui::Key::Backspace, NONE);
    open(&mut desk, "/si");
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(desk.app().composer, "/side ");
    assert_eq!(desk.commands(), [] as [Value; 0]);
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(command(&mut desk)["type"], "thread.fork");

    let mut older = Desk::new();
    open(&mut older, "/");
    assert!(older.shows("/model") && !older.shows("/side"));
    older.app().composer.clear();
    older.app().panel_mut().expect("a panel").open = true;
    older.steps(3);
    assert!(!older.shows("Side chat"));
    older.key(egui::Key::S, NONE);
    assert_eq!(older.commands(), [] as [Value; 0]);
}

/// Not yet: the menu and the launcher say why, and picking it there does nothing.
#[test]
fn what_cannot_start_yet_says_why() {
    let why = "Available once the thread's worktree is set up.";
    let mut desk = desk();
    let setup = crate::worktree_setup::WorktreeSetup {
        phase: "running".into(),
        ..Default::default()
    };
    desk.app().worktree_setups.insert("a".into(), setup);
    desk.click_composer();
    desk.harness.event(egui::Event::Text("/si".into()));
    desk.steps(4);
    assert!(desk.shows("/side") && desk.shows(why), "{:?}", desk.texts());
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(desk.app().composer, "/si");
    desk.app().composer.clear();
    desk.app().panel_mut().expect("a panel").open = true;
    desk.steps(3);
    desk.key(egui::Key::S, NONE);
    desk.click("Side chat");
    assert_eq!(desk.commands(), [] as [Value; 0]);
    // Longer than a tooltip waits, on the row again: the click closed it.
    let texts = desk.texts();
    let row = texts.iter().find(|(text, _)| text == "Side chat");
    let row = row.expect("the row").1.center();
    for at in [egui::pos2(500.0, 300.0), row] {
        desk.harness.event(egui::Event::PointerMoved(at));
        desk.steps(8);
    }
    assert!(desk.shows(why), "{:?}", desk.texts());
}
