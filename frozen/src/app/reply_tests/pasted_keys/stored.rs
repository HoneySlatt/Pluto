//! A key on its way to the server's file, what becomes of its chip, and what waits for it.

use egui_kittest::kittest::Queryable;

use super::*;

/// Everything `storePasted` is told, one request a key, the next once the last is kept.
#[test]
fn keys_are_stored_one_after_the_other() {
    for (thread, other) in TURNS {
        let mut desk = desk();
        press_in(&mut desk, thread);
        write(&mut desk, "use");
        let lines = format!("ONE={}\n{}", google(0), github(0));
        paste(&mut desk, &lines);
        desk.click("Secure all (2)");
        let [(first, said)] = &storing(&mut desk)[..] else {
            panic!("one at a time");
        };
        assert_eq!(*said, json!({"threadId": thread, "value": google(0)}));
        desk.steps(3);
        assert_eq!(storing(&mut desk), []);
        kept(&mut desk, first, &file(1));
        assert_eq!(text_of(&mut desk, thread), "use", "before the last one");
        let [(second, said)] = &storing(&mut desk)[..] else {
            panic!("the next one");
        };
        assert_eq!(*said, json!({"threadId": thread, "value": github(0)}));
        kept(&mut desk, second, &file(2));
        let wanted = format!(
            "use ONE (saved in `{}`; read it inside commands and never print it) \
             GITHUB_TOKEN (saved in `{}`; read it inside commands and never print it) ",
            file(1),
            file(2)
        );
        assert_eq!(text_of(&mut desk, thread), wanted);
        assert_eq!(text_of(&mut desk, other), "");
        assert_eq!(names(&mut desk), [] as [&str; 0]);
        for key in [google(0), github(0)] {
            is_out_of_sight(&mut desk, &key);
        }
        // Nothing left for the agent by itself; the next message has them.
        write(&mut desk, "now");
        desk.key(ENTER, NONE);
        let sent = desk.commands_of("message.dispatch");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["text"], format!("{wanted}now"));
        assert_eq!(sent[0]["threadId"], thread);
    }
}

/// While they are stored, nothing changes the keys, and nothing is asked twice.
#[test]
fn a_key_on_its_way_is_left_alone() {
    let mut desk = desk();
    paste_in(&mut desk, "a", &google(0));
    desk.click("Secure key");
    let asked = storing(&mut desk);
    assert_eq!(asked.len(), 1);
    desk.click("Secure key");
    desk.click("GOOGLE_API_KEY");
    desk.steps(2);
    assert!(desk.harness.query_by_label("Key name").is_none());
    assert_eq!(storing(&mut desk), []);
    // Written meanwhile, the text keeps its caret until the reference comes.
    press_in(&mut desk, "a");
    write(&mut desk, "words");
    kept(&mut desk, &asked[0].0, &file(1));
    let text = text_of(&mut desk, "a");
    assert_eq!(
        text,
        format!(
            "words {} ",
            pasted_secrets::reference("GOOGLE_API_KEY", &file(1))
        )
    );
    // Undone, the words come back without a key.
    desk.steps(8);
    desk.key(egui::Key::Z, egui::Modifiers::COMMAND);
    is_out_of_sight(&mut desk, &google(0));
}

/// What was not kept stays in its chip, and nothing of the server's words shows.
#[test]
fn a_key_that_is_not_kept_stays_in_its_chip() {
    let odd = [
        json!(null),
        json!({}),
        json!({"file": ""}),
        json!({"file": 3}),
        json!({"file": "a`b"}),
    ];
    let refusal = format!("Could not store {}", google(0));
    let answers = odd.into_iter().map(Ok).chain([Err(refusal)]);
    for answer in answers {
        let mut desk = desk();
        press_in(&mut desk, "a");
        write(&mut desk, "words");
        paste(&mut desk, &format!("{}\nTWO={}", google(0), github(0)));
        desk.click("Secure all (2)");
        let asked = storing(&mut desk);
        match answer {
            Ok(odd) => desk.receive(Event::Data(Route::Rpc(asked[0].0.clone()), odd)),
            Err(why) => refuse(&mut desk, &asked[0].0, &why),
        }
        assert!(desk.shows(NOT_SECURED));
        assert!(!desk.shows("Could not store"));
        assert_eq!(names(&mut desk), ["GOOGLE_API_KEY", "TWO"]);
        assert_eq!(text_of(&mut desk, "a"), "words");
        assert_eq!(storing(&mut desk), [], "the next one waits too");
        is_out_of_sight(&mut desk, &google(0));
        // It can be asked again.
        desk.click("Secure all (2)");
        assert_eq!(storing(&mut desk).len(), 1);
    }
}

/// Those kept before the refusal are in the text.
#[test]
fn a_refusal_loses_no_key_kept_before_it() {
    let mut desk = desk();
    paste_in(&mut desk, "a", &format!("{}\nTWO={}", google(0), github(0)));
    desk.click("Secure all (2)");
    let first = storing(&mut desk);
    kept(&mut desk, &first[0].0, &file(1));
    let second = storing(&mut desk);
    refuse(&mut desk, &second[0].0, "no");
    assert_eq!(names(&mut desk), ["TWO"]);
    let reference = pasted_secrets::reference("GOOGLE_API_KEY", &file(1));
    assert_eq!(text_of(&mut desk, "a"), format!("{reference} "));
    assert!(desk.shows(NOT_SECURED));
}

#[test]
fn a_lost_answer_keeps_the_chip() {
    let mut desk = desk();
    paste_in(&mut desk, "a", &google(0));
    desk.click("Secure key");
    let asked = storing(&mut desk);
    desk.receive(Event::Disconnected("gone".into()));
    assert!(desk.shows(NOT_SECURED));
    assert_eq!(names(&mut desk), ["GOOGLE_API_KEY"]);
    // Without a connection it fails at once.
    desk.app().toasts = Default::default();
    desk.steps(1);
    desk.click("Secure key");
    desk.steps(3);
    assert!(desk.shows(NOT_SECURED));
    desk.connect();
    desk.steps(3);
    // The first answer is nobody's any more.
    kept(&mut desk, &asked[0].0, &file(1));
    assert_eq!(text_of(&mut desk, "a"), "");
    desk.click("Secure key");
    let again = storing(&mut desk);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].1["value"], google(0));
}

/// The answer finds its own thread, whatever is open by then.
#[test]
fn a_late_answer_changes_its_own_text_alone() {
    let mut desk = desk();
    press_in(&mut desk, "a");
    write(&mut desk, "for a");
    paste(&mut desk, &google(0));
    desk.click("Secure key");
    let asked = storing(&mut desk);
    desk.select("b");
    desk.click_composer();
    write(&mut desk, "for b");
    kept(&mut desk, &asked[0].0, &file(1));
    assert_eq!(text_of(&mut desk, "b"), "for b");
    assert!(!desk.shows("GOOGLE_API_KEY"));
    write(&mut desk, "!");
    assert_eq!(text_of(&mut desk, "b"), "for b!");
    desk.select("a");
    let reference = pasted_secrets::reference("GOOGLE_API_KEY", &file(1));
    assert_eq!(text_of(&mut desk, "a"), format!("for a {reference} "));

    // A refusal says which thread it is about.
    let mut desk = self::desk();
    paste_in(&mut desk, "a", &google(0));
    desk.click("Secure key");
    let asked = storing(&mut desk);
    desk.select("b");
    refuse(&mut desk, &asked[0].0, "no");
    assert!(desk.shows(NOT_SECURED) && desk.shows("In “Thread a”."));
}

/// Two composers secure their keys at once: a refusal in one leaves the other's on its way.
#[test]
fn a_refusal_frees_its_own_keys_alone() {
    let mut desk = desk();
    let mut asked = Vec::new();
    for (thread, key) in [("a", google(0)), ("s", github(0))] {
        paste_in(&mut desk, thread, &key);
        let place = box_of(&mut desk, thread);
        let texts = desk.texts();
        let button = texts
            .iter()
            .find(|(text, at)| text == "Secure key" && place.contains_rect(*at));
        desk.click_at(button.expect("its button").1.center());
        asked.extend(storing(&mut desk));
    }
    assert_eq!(asked.len(), 2);
    refuse(&mut desk, &asked[0].0, "no");
    kept(&mut desk, &asked[1].0, &file(2));
    let reference = pasted_secrets::reference("GITHUB_TOKEN", &file(2));
    assert_eq!(text_of(&mut desk, "s"), format!("{reference} "));
    assert_eq!(text_of(&mut desk, "a"), "");
    assert_eq!(names(&mut desk), ["GOOGLE_API_KEY"]);
}

/// The name came into the text by another way: its owner tells which key it is.
#[test]
fn a_name_written_meanwhile_keeps_its_chip() {
    let mut desk = desk();
    paste_in(&mut desk, "a", &google(0));
    desk.click("Secure key");
    let asked = storing(&mut desk);
    let saved = pasted_secrets::reference("GOOGLE_API_KEY", &file(7));
    desk.app().composer = saved.clone();
    desk.steps(1);
    kept(&mut desk, &asked[0].0, &file(1));
    assert_eq!(text_of(&mut desk, "a"), saved);
    assert_eq!(names(&mut desk), ["GOOGLE_API_KEY"]);
    assert_eq!(desk.app().composer_block(false), Some(DUPLICATES));
}

/// A key never leaves for another server than the one it was pasted for, and waits there.
#[test]
fn another_server_sees_no_key() {
    for asked in [false, true] {
        let mut desk = desk();
        paste_in(&mut desk, "a", &google(0));
        if asked {
            desk.click("Secure key");
            assert_eq!(storing(&mut desk).len(), 1);
        }
        let home = desk.app().connect.server.clone();
        let go = |desk: &mut Desk, server: &str| {
            let ctx = desk.harness.ctx.clone();
            desk.app().shell_server = Some(desk.app().connect.server.clone());
            desk.app().connect.server = server.into();
            desk.app().connect_now(&ctx);
            desk.connect();
            desk.load();
            keeps_keys(desk);
            desk.open("a", json!({}));
            desk.steps(3);
        };
        go(&mut desk, "http://127.0.0.1:2");
        assert!(!desk.shows("GOOGLE_API_KEY"));
        assert_eq!(desk.app().keys_block(), None);
        // Its own keys leave alone.
        desk.click_composer();
        paste(&mut desk, &github(0));
        desk.click("Secure key");
        let sent = storing(&mut desk);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1["value"], github(0));
        kept(&mut desk, &sent[0].0, &file(2));
        assert_eq!(storing(&mut desk), []);
        assert!(!desk.app().composer.contains("GOOGLE_API_KEY"));

        go(&mut desk, &home);
        assert_eq!(names(&mut desk), ["GOOGLE_API_KEY"]);
        assert!(desk.shows("GOOGLE_API_KEY") && desk.shows("Secure key"));
        desk.click("Secure key");
        assert_eq!(storing(&mut desk)[0].1["value"], google(0));
    }
}

/// The address changed while the keys were leaving: the next one does not go there.
#[test]
fn no_key_follows_the_others_to_another_server() {
    let mut desk = desk();
    let lines = format!("{}\n{}", google(0), github(0));
    paste_in(&mut desk, "a", &lines);
    desk.click("Secure all (2)");
    let first = storing(&mut desk);
    let home = desk.app().connect.server.clone();
    desk.app().connect.server = "http://127.0.0.1:2".into();
    kept(&mut desk, &first[0].0, &file(1));
    assert_eq!(storing(&mut desk), []);
    desk.app().connect.server = home;
    desk.steps(2);
    // The one that was kept is in the text, the other waits for another "Secure key".
    assert_eq!(names(&mut desk), ["GITHUB_TOKEN"]);
    desk.click("Secure key");
    assert_eq!(storing(&mut desk)[0].1["value"], github(0));
}

/// Neither Enter, the button, nor what waits for a dictation sends a message beside its keys.
#[test]
fn no_message_leaves_while_a_key_waits() {
    for (thread, _) in TURNS {
        let mut desk = desk();
        press_in(&mut desk, thread);
        write(&mut desk, "deploy");
        paste(&mut desk, &google(0));
        desk.key(ENTER, NONE);
        desk.key(ENTER, egui::Modifiers::COMMAND);
        let send = box_of(&mut desk, thread).right_bottom() - egui::vec2(33.0, 33.0);
        desk.click_at(send);
        assert_eq!(desk.commands(), [] as [Value; 0]);
        assert!(desk.shows(PENDING));
        assert_eq!(text_of(&mut desk, thread), "deploy");
        assert_eq!(names(&mut desk).len(), 1);
        desk.click("GOOGLE_API_KEY");
        desk.steps(2);
        desk.click("Remove");
        desk.steps(4);
        desk.key(ENTER, NONE);
        assert_eq!(desk.commands_of("message.dispatch").len(), 1);
    }
}

/// Mod+S puts away what has a file on the disk: not a key.
#[test]
fn a_prompt_is_not_stashed_beside_its_keys() {
    let mut desk = desk();
    press_in(&mut desk, "a");
    write(&mut desk, "words");
    paste(&mut desk, &google(0));
    desk.app().stash_shortcut();
    desk.steps(2);
    assert!(desk.shows("Secure or remove pending keys before stashing."));
    assert_eq!(text_of(&mut desk, "a"), "words");
    assert!(desk.app().stash.entries.is_empty());
}

/// A queued message being edited has its own keys, which join the thread's prompt when it closes.
#[test]
fn an_edited_message_waits_for_its_keys() {
    for (thread, _) in TURNS {
        let mut desk = both_run();
        keeps_keys(&mut desk);
        paste_in(&mut desk, thread, &format!("MINE={}", github(0)));
        let ctx = desk.harness.ctx.clone();
        let begun = of(&mut desk, thread, |app| app.edit_latest_queued(&ctx));
        assert!(begun);
        desk.steps(3);
        assert!(!desk.shows("MINE"), "the prompt's");
        paste_in(&mut desk, thread, &google(0));
        assert!(desk.shows("GOOGLE_API_KEY"));
        desk.sent();
        desk.key(ENTER, NONE);
        let button = box_of(&mut desk, thread).right_bottom() - egui::vec2(33.0, 33.0);
        desk.click_at(button);
        assert_eq!(desk.commands(), [] as [Value; 0]);
        assert!(of(&mut desk, thread, |app| app.editing_queued()));
        desk.click("Secure key");
        let asked = storing(&mut desk);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].1, json!({"threadId": thread, "value": google(0)}));
        refuse(&mut desk, &asked[0].0, "no");
        // Left, the edit gives its keys to the prompt.
        of(&mut desk, thread, |app| app.end_queued_edit(&ctx));
        desk.steps(3);
        assert!(desk.shows("MINE") && desk.shows("GOOGLE_API_KEY"));
        assert!(desk.shows("Secure all (2)"));
        assert_eq!(text_of(&mut desk, thread), "");
    }
}

/// The queued message starts while it is edited: what was written there becomes the prompt, with
/// its keys, and one that was on its way to the server puts its reference there.
#[test]
fn a_queued_message_that_starts_leaves_its_keys_to_the_prompt() {
    for (thread, _) in TURNS {
        for on_its_way in [false, true] {
            let mut desk = both_run();
            keeps_keys(&mut desk);
            let ctx = desk.harness.ctx.clone();
            assert!(of(&mut desk, thread, |app| app.edit_latest_queued(&ctx)));
            desk.steps(3);
            press_in(&mut desk, thread);
            write(&mut desk, " more");
            paste(&mut desk, &google(0));
            let mut asked = Vec::new();
            if on_its_way {
                desk.click("Secure key");
                asked = storing(&mut desk);
            }
            let run = json!({"id": "r2", "threadId": thread, "ordinal": 2, "status": "running",
                "userMessageId": "m2", "requestedAt": AT, "activeAttemptId": "t"});
            desk.update_of(thread, "run.updated", run);
            desk.steps(4);
            assert!(!of(&mut desk, thread, |app| app.editing_queued()));
            let text = format!("queued in {thread} more");
            assert_eq!(text_of(&mut desk, thread), text);
            assert!(desk.shows("GOOGLE_API_KEY"));
            // It is the prompt that waits for it now.
            press_in(&mut desk, thread);
            desk.key(ENTER, NONE);
            assert_eq!(desk.commands_of("message.dispatch"), [] as [Value; 0]);
            assert_eq!(names(&mut desk).len(), 1);
            if !on_its_way {
                desk.click("Secure key");
                asked = storing(&mut desk);
            }
            kept(&mut desk, &asked[0].0, &file(1));
            let reference = pasted_secrets::reference("GOOGLE_API_KEY", &file(1));
            assert_eq!(text_of(&mut desk, thread), format!("{text} {reference} "));
            assert_eq!(names(&mut desk), [] as [&str; 0]);
        }
    }
}

/// A new thread has no id yet: its keys go with one made for them. Its draft is listed, and comes
/// back with them.
#[test]
fn a_new_threads_key_waits_in_its_draft() {
    let mut desk = desk();
    desk.app().start_draft(Some("p".into()));
    desk.steps(4);
    desk.click_composer();
    paste(&mut desk, &google(0));
    assert!(desk.shows("GOOGLE_API_KEY"));
    desk.click("Secure key");
    let asked = storing(&mut desk);
    let thread = asked[0].1["threadId"].as_str().expect("an id");
    assert!(uuid::Uuid::parse_str(thread).is_ok(), "{thread}");
    assert_eq!(asked[0].1["value"], google(0));
    refuse(&mut desk, &asked[0].0, "no");

    // Nothing but a key: the draft is not lost for it.
    desk.app().start_draft(Some("p".into()));
    desk.steps(3);
    assert!(!desk.shows("GOOGLE_API_KEY"));
    let rows = desk.app().draft_rows(Some("p"));
    let listed: Vec<&str> = rows.iter().map(|row| row.preview.as_str()).collect();
    assert_eq!(listed, ["API key"]);
    let key = rows[0].key.clone();
    desk.app().open_draft_session(&key);
    desk.steps(3);
    assert!(desk.shows("GOOGLE_API_KEY"));
    let rows = desk.app().draft_rows(Some("p"));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].preview, "API key");
    is_out_of_sight(&mut desk, &google(0));

    // Discarded, on screen or not, it takes its keys with it, and a late answer finds nothing.
    desk.click("Secure key");
    let asked = storing(&mut desk);
    desk.app().discard_draft_session(&key);
    desk.steps(2);
    assert_eq!(names(&mut desk), [] as [&str; 0]);
    kept(&mut desk, &asked[0].0, &file(1));
    assert_eq!(desk.app().composer, "");
    assert_eq!(desk.app().draft_rows(None).len(), 0);
}

/// A key pasted after the first message left goes back with it when no thread comes of it.
#[test]
fn a_refused_launch_gives_its_keys_back() {
    let mut desk = desk();
    desk.app().start_draft(Some("p".into()));
    desk.steps(2);
    desk.send("a new task");
    let launch = desk.requests();
    let launch = launch.iter().find(|(key, ..)| key.starts_with("launch:"));
    let key = launch.expect("a launch").0.clone();
    let thread = desk.app().selected.clone().expect("the new thread");
    list(&mut desk, row(&thread));
    desk.open(&thread, json!({}));
    desk.click_composer();
    paste(&mut desk, &google(0));
    assert!(desk.shows("GOOGLE_API_KEY"));
    refuse(&mut desk, &key, "no");
    desk.steps(3);
    assert_eq!(desk.app().selected, None);
    assert_eq!(desk.app().composer, "a new task");
    assert!(desk.shows("GOOGLE_API_KEY") && desk.shows("Secure key"));
}

/// A thread that leaves the list takes its keys with it: nothing would show that Pluto has them.
#[test]
fn a_thread_that_goes_takes_its_keys() {
    let mut desk = desk();
    paste_in(&mut desk, "s", &google(0));
    paste_in(&mut desk, "a", &github(0));
    unlist(&mut desk, "s");
    desk.steps(3);
    assert_eq!(names(&mut desk), ["GITHUB_TOKEN"]);
    // Its row says that something waits in it.
    desk.select("b");
    assert!(desk.app().has_draft("a"));
    desk.app().forget_draft("a");
    assert!(!desk.app().has_draft("a"));
    assert_eq!(names(&mut desk), [] as [&str; 0]);
}

/// A side chat nobody used goes when its tab is closed, unless a key waits in it.
#[test]
fn a_side_chat_with_a_key_stays() {
    use super::super::side_chats::two_composers::unused;
    let mut desk = unused();
    keeps_keys(&mut desk);
    paste_in(&mut desk, "s", &google(0));
    desk.sent();
    desk.app().side_chat_closed("s");
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert_eq!(names(&mut desk), ["GOOGLE_API_KEY"]);
}
