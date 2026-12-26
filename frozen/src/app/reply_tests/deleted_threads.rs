//! What is kept for a thread goes once the server no longer has it, and the words written in it
//! are where the user finds them.

use super::side_by_side::unlist;
use super::*;
use crate::app::PanelTab;
use crate::ui::thread_menu::Confirm;

/// The words `kept` are in the composer of `a`, whose panel shows the changes, and `b` is open.
fn written_in_a() -> Desk {
    let mut desk = Desk::new();
    named(&mut desk, "studio");
    desk.receive(Event::Data(
        Route::Shell,
        whole(1, json!([row("a"), row("b")])),
    ));
    write_in(&mut desk, "a");
    desk.select("b");
    // Long enough for the drafts to be saved.
    desk.steps(4);
    desk.sent();
    desk
}

fn write_in(desk: &mut Desk, thread: &str) {
    desk.select(thread);
    desk.app().composer = "kept".into();
    let panel = desk.app().panel_mut().expect("a panel");
    panel.show(PanelTab::Diff, |tab| *tab == PanelTab::Diff);
    desk.steps(2);
}

/// The key of the archive's request, when the archive was asked.
fn asked(desk: &mut Desk) -> Option<String> {
    let mut requests = desk.requests();
    requests.retain(|(_, method, _)| *method == "orchestration.getArchivedShellSnapshot");
    assert!(requests.len() <= 1, "{requests:?}");
    let (key, _, payload) = requests.pop()?;
    assert_eq!(payload, json!({}));
    Some(key)
}

/// The archive answers, as it is at the last event of the list.
fn archive(desk: &mut Desk, key: String, threads: Value) {
    let sequence = desk.sequence;
    archive_at(desk, key, sequence, threads);
}

fn archive_at(desk: &mut Desk, key: String, sequence: u64, threads: Value) {
    let snapshot = json!({"schemaVersion": 2, "snapshotSequence": sequence, "projects": [], "threads": threads});
    desk.receive(Event::Data(Route::Rpc(key), snapshot));
}

/// The server's whole list, as a connection begins with it.
fn whole(sequence: u64, threads: Value) -> Value {
    json!({"kind": "snapshot", "snapshot": {"snapshotSequence": sequence,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
        "threads": threads}})
}

/// The connection drops, and comes back with `list`.
fn comes_back_with(desk: &mut Desk, list: Value) {
    desk.drop_connection();
    desk.sent();
    if let Some(sequence) = list["snapshot"]["snapshotSequence"].as_u64() {
        desk.sequence = sequence;
    }
    desk.receive(Event::Data(Route::Shell, list));
}

/// The server gives its id.
fn named(desk: &mut Desk, server: &str) {
    desk.app().state.config["environment"]["environmentId"] = json!(server);
}

/// The program stops, and starts again: no list has come yet.
fn next_run(mut desk: Desk) -> Desk {
    let folder = std::env::temp_dir().join(format!("pluto-deleted-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let settings = folder.join("settings.json");
    let app = desk.app();
    app.client_settings_path = Some(settings.clone());
    crate::app::save_ui_state(app);
    app.file_writer.wait_idle();
    app.client_settings_path = None;
    let config = app.state.config.clone();
    let saved = crate::app::read_ui_state(Some(&settings));
    std::fs::remove_dir_all(folder).expect("the folder goes");
    let mut desk = desk.restart();
    let app = desk.app();
    app.panels = crate::app::panels_from_json(&saved["panels"]);
    app.deleted_threads = crate::ui::deleted_threads::DeletedThreads::read(&saved["seenThreads"]);
    app.state = Default::default();
    app.state.config = config;
    desk.sent();
    desk
}

fn stash(desk: &mut Desk) -> Vec<String> {
    let entries = desk.app().stash.entries.iter();
    entries.map(|entry| entry.draft.text.clone()).collect()
}

fn keeps_all_of_a(desk: &mut Desk) -> bool {
    desk.app().has_draft("a") && desk.app().panels.contains_key("a") && stash(desk).is_empty()
}

#[test]
fn the_words_of_a_deleted_thread_go_to_the_stash_and_its_panel_goes() {
    // Left before, or open when it was deleted.
    for open in [false, true] {
        let mut desk = written_in_a();
        write_in(&mut desk, "b");
        desk.select(if open { "a" } else { "b" });
        desk.sent();
        unlist(&mut desk, "a");
        assert!(keeps_all_of_a(&mut desk), "the archive has not answered");
        let key = asked(&mut desk).expect("the archive is asked");
        archive(&mut desk, key, json!([row("c")]));
        assert_eq!(stash(&mut desk), ["kept"], "{open}");
        assert!(!desk.app().has_draft("a"));
        assert!(!desk.app().panels.contains_key("a"));
        assert!(desk.shows("Words were left in a deleted thread"));
        // The other thread keeps its own.
        desk.select("b");
        assert_eq!(desk.app().composer, "kept");
        assert!(desk.app().panels.contains_key("b"));
    }
}

/// The list leaves out an archived thread as it does a deleted one, and a thread may come back.
#[test]
fn nothing_goes_unless_the_archive_says_that_the_thread_is_gone() {
    let mut desk = written_in_a();
    unlist(&mut desk, "a");
    let key = asked(&mut desk).expect("the archive is asked");
    archive(&mut desk, key, json!([row("a")]));
    assert!(keeps_all_of_a(&mut desk), "it is archived");

    for answer in [Err("Refused."), Ok(json!({})), Ok(json!({"threads": 1}))] {
        let mut desk = written_in_a();
        unlist(&mut desk, "a");
        let route = Route::Rpc(asked(&mut desk).expect("the archive is asked"));
        desk.receive(match answer {
            Ok(answer) => Event::Data(route, answer),
            Err(refusal) => Event::Failed(route, refusal.into()),
        });
        assert!(keeps_all_of_a(&mut desk));
        // Another thread that leaves asks for both.
        write_in(&mut desk, "b");
        desk.select("a");
        desk.sent();
        unlist(&mut desk, "b");
        let key = asked(&mut desk).expect("the archive is asked again");
        archive(&mut desk, key, json!([]));
        assert_eq!(stash(&mut desk), ["kept", "kept"]);
    }

    let mut desk = written_in_a();
    unlist(&mut desk, "a");
    let key = asked(&mut desk).expect("the archive is asked");
    super::side_by_side::list(&mut desk, row("a"));
    archive(&mut desk, key, json!([]));
    assert!(keeps_all_of_a(&mut desk), "it is back in the list");

    let mut desk = written_in_a();
    unlist(&mut desk, "a");
    desk.drop_connection();
    assert!(keeps_all_of_a(&mut desk), "the connection was lost");
}

/// The list goes on from where it was: what the lost connection did not answer is asked again, once
/// all the changes are known.
#[test]
fn a_list_that_goes_on_looks_again_for_the_deleted() {
    let mut desk = written_in_a();
    unlist(&mut desk, "a");
    assert!(asked(&mut desk).is_some());
    desk.drop_connection();
    let identities = json!({"kind": "snapshot", "resolvedRepositoryIdentityRoots": [],
        "snapshot": {"snapshotSequence": desk.sequence, "projects": [], "threads": []}});
    desk.receive(Event::Data(Route::Shell, identities));
    assert_eq!(asked(&mut desk), None);
    let synchronized = json!({"kind": "synchronized", "throughSequence": desk.sequence});
    desk.receive(Event::Data(Route::Shell, synchronized));
    let key = asked(&mut desk).expect("the archive is asked again");
    archive(&mut desk, key, json!([]));
    assert_eq!(stash(&mut desk), ["kept"]);
}

/// A thread that nothing is kept for asks nothing.
#[test]
fn a_thread_without_words_or_panel_leaves_without_a_request() {
    let mut desk = Desk::new();
    desk.select("b");
    desk.sent();
    unlist(&mut desk, "a");
    assert_eq!(asked(&mut desk), None);
}

/// What is missing from a list that was not read whole was not deleted.
#[test]
fn a_list_that_was_not_read_whole_deletes_nothing() {
    let mut unreadable = row("b");
    unreadable["title"] = json!(5);
    let mut without = whole(5, json!([]));
    let snapshot = without["snapshot"].as_object_mut().expect("a snapshot");
    snapshot.remove("threads");
    let mut in_parts = whole(5, json!([row("b")]));
    in_parts["snapshot"]["olderSettled"] =
        json!({"before": AT, "asOfSequence": 5, "counts": [{"projectId": "p", "count": 1}]});
    let mut identities = whole(5, json!([]));
    identities["resolvedRepositoryIdentityRoots"] = json!(["/fixture/demo"]);
    let unnumbered = {
        let mut list = whole(5, json!([row("b")]));
        list["snapshot"]["snapshotSequence"] = Value::Null;
        list
    };
    for (what, list) in [
        (
            "a row cannot be read",
            whole(5, json!([row("a"), unreadable])),
        ),
        ("no thread", whole(5, json!([]))),
        ("no list", without),
        ("the older ones are left out", in_parts),
        ("the projects' identities alone", identities),
        ("no place in the server's history", unnumbered),
    ] {
        // The first list of a run, and that of a connection which comes back.
        for starts in [true, false] {
            let mut desk = written_in_a();
            if starts {
                desk = next_run(desk);
            } else {
                desk.drop_connection();
            }
            desk.receive(Event::Data(Route::Shell, list.clone()));
            assert_eq!(asked(&mut desk), None, "{what}, {starts}");
            assert!(keeps_all_of_a(&mut desk), "{what}, {starts}");
            // The next one says it.
            desk.receive(Event::Data(Route::Shell, whole(6, json!([row("b")]))));
            assert!(asked(&mut desk).is_some(), "{what}, {starts}");
        }
    }
}

/// An archive of which a part cannot be read does not say what it lacks.
#[test]
fn an_archive_that_was_not_read_whole_deletes_nothing() {
    for answer in [
        json!({"snapshotSequence": 1, "threads": [row("c"), {"id": 5}]}),
        json!({"snapshotSequence": 1, "threads": [row("c"), null]}),
        json!({"threads": [row("c")]}),
    ] {
        let mut desk = written_in_a();
        unlist(&mut desk, "a");
        let key = asked(&mut desk).expect("the archive is asked");
        desk.receive(Event::Data(Route::Rpc(key), answer));
        // Whatever comes next.
        super::side_by_side::list(&mut desk, row("c"));
        assert!(keeps_all_of_a(&mut desk));
    }
}

/// Another server answers at the address, whose threads are its own.
#[test]
fn another_server_at_the_same_address_deletes_nothing() {
    for starts in [true, false] {
        let mut desk = written_in_a();
        if starts {
            desk = next_run(desk);
        } else {
            desk.drop_connection();
        }
        named(&mut desk, "attic");
        // The list that is there is still that of the first one.
        let mut unreadable = whole(8, json!([{"id": 5}]));
        desk.receive(Event::Data(Route::Shell, unreadable.clone()));
        unreadable["resolvedRepositoryIdentityRoots"] = json!([]);
        desk.receive(Event::Data(Route::Shell, unreadable));
        desk.app().save_drafts();
        desk.drop_connection();
        desk.receive(Event::Data(Route::Shell, whole(9, json!([row("b")]))));
        assert_eq!(asked(&mut desk), None, "{starts}");
        assert!(keeps_all_of_a(&mut desk), "{starts}");
        // The first one is back, and it deleted the thread.
        desk.drop_connection();
        named(&mut desk, "studio");
        desk.sequence = 10;
        desk.receive(Event::Data(Route::Shell, whole(10, json!([row("b")]))));
        let key = asked(&mut desk).expect("the archive is asked");
        archive(&mut desk, key, json!([]));
        assert_eq!(stash(&mut desk), ["kept"], "{starts}");
    }
}

/// A server whose backup was restored is back to before it had the thread.
#[test]
fn a_restored_backup_deletes_nothing() {
    for starts in [true, false] {
        let mut desk = Desk::new();
        named(&mut desk, "studio");
        comes_back_with(&mut desk, whole(20, json!([row("a"), row("b")])));
        write_in(&mut desk, "a");
        desk.select("b");
        desk.steps(4);
        if starts {
            desk = next_run(desk);
        }
        comes_back_with(&mut desk, whole(12, json!([row("b")])));
        assert_eq!(asked(&mut desk), None, "{starts}");
        // Nor once it has gone further than it was.
        comes_back_with(&mut desk, whole(30, json!([row("b")])));
        assert_eq!(asked(&mut desk), None, "{starts}");
        assert!(keeps_all_of_a(&mut desk), "{starts}");
    }
}

/// The archive that is being read does not have a thread archived since.
#[test]
fn a_thread_archived_while_the_archive_is_asked_is_asked_for_again() {
    let mut desk = written_in_a();
    write_in(&mut desk, "b");
    super::side_by_side::list(&mut desk, row("c"));
    desk.select("c");
    desk.sent();
    unlist(&mut desk, "a");
    let key = asked(&mut desk).expect("the archive is asked");
    let read_at = desk.sequence;
    unlist(&mut desk, "b");
    assert_eq!(asked(&mut desk), None, "one request at a time");
    archive_at(&mut desk, key, read_at, json!([]));
    assert_eq!(stash(&mut desk), ["kept"]);
    assert!(desk.app().has_draft("b"));
    let key = asked(&mut desk).expect("the archive is asked again");
    archive(&mut desk, key, json!([row("b")]));
    assert!(desk.app().has_draft("b"), "it is archived");
    assert!(desk.app().panels.contains_key("b"));
}

/// The archive may be ahead of the list, which does not have yet a thread that came back.
#[test]
fn a_thread_that_leaves_the_archive_for_the_list_stays() {
    for comes_back in [true, false] {
        let mut desk = written_in_a();
        unlist(&mut desk, "a");
        let key = asked(&mut desk).expect("the archive is asked");
        let ahead = desk.sequence + 1;
        archive_at(&mut desk, key, ahead, json!([]));
        assert!(keeps_all_of_a(&mut desk), "the list is behind");
        super::side_by_side::list(&mut desk, row(if comes_back { "a" } else { "c" }));
        assert_eq!(keeps_all_of_a(&mut desk), comes_back);
        assert_eq!(asked(&mut desk), None);
    }
}

/// The threads deleted while the server was away are looked for once it is back, by one request a
/// connection.
#[test]
fn the_threads_deleted_during_a_disconnection_are_found_on_return() {
    let mut desk = written_in_a();
    let gone = |sequence| whole(sequence, json!([row("b")]));
    let mut identities = gone(5);
    identities["resolvedRepositoryIdentityRoots"] = json!([]);
    comes_back_with(&mut desk, gone(5));
    let key = asked(&mut desk).expect("the archive is asked");
    // The projects' identities follow the list, again and again.
    desk.receive(Event::Data(Route::Shell, identities.clone()));
    assert_eq!(asked(&mut desk), None, "one request at a time");
    desk.receive(Event::Failed(Route::Rpc(key), "Refused.".into()));
    desk.receive(Event::Data(Route::Shell, identities));
    desk.receive(Event::Data(Route::Shell, gone(6)));
    assert_eq!(asked(&mut desk), None, "once a connection");
    assert!(keeps_all_of_a(&mut desk));

    comes_back_with(&mut desk, gone(7));
    let key = asked(&mut desk).expect("the next connection asks");
    archive(&mut desk, key, json!([]));
    assert_eq!(stash(&mut desk), ["kept"]);
    assert!(!desk.app().panels.contains_key("a"));
    comes_back_with(&mut desk, gone(8));
    assert_eq!(asked(&mut desk), None, "nothing is left to look for");
}

/// What the runs before kept for threads deleted meanwhile goes at the first list of the server
/// that had them, and only there.
#[test]
fn what_an_earlier_run_kept_is_compared_with_the_list() {
    let mut desk = written_in_a();
    let panel = desk.app().panels["a"].clone();
    // No list had it: a server left long ago, or the version before, which noted nothing.
    desk.app().panels.insert("unknown".into(), panel.clone());
    super::side_by_side::list(&mut desk, row("archived"));
    desk.app().panels.insert("archived".into(), panel);
    desk.steps(4);

    let mut desk = next_run(desk);
    assert!(keeps_all_of_a(&mut desk));
    desk.sequence = 5;
    desk.receive(Event::Data(Route::Shell, whole(5, json!([row("b")]))));
    let key = asked(&mut desk).expect("the archive is asked");
    archive(&mut desk, key, json!([row("archived")]));
    let mut kept: Vec<String> = desk.app().panels.keys().cloned().collect();
    kept.sort();
    assert_eq!(kept, ["archived", "unknown"]);
    assert_eq!(stash(&mut desk), ["kept"]);
}

/// Words that were on the screen until the program stopped are noted as those put away.
#[test]
fn the_words_on_the_screen_as_the_program_stopped_are_looked_for() {
    let mut desk = Desk::new();
    named(&mut desk, "studio");
    comes_back_with(&mut desk, whole(1, json!([row("a"), row("b")])));
    desk.select("a");
    desk.app().composer = "kept".into();
    desk.app().save_drafts();
    let mut desk = next_run(desk);
    desk.sequence = 5;
    desk.receive(Event::Data(Route::Shell, whole(5, json!([row("b")]))));
    let key = asked(&mut desk).expect("the archive is asked");
    archive(&mut desk, key, json!([]));
    assert_eq!(stash(&mut desk), ["kept"]);
}

/// No prompt of the stash goes for the words of a deleted thread.
#[test]
fn a_full_stash_leaves_the_words_to_a_draft() {
    let mut desk = written_in_a();
    desk.select("b");
    for number in 0..20 {
        desk.app().composer = format!("prompt {number}");
        desk.app().stash_shortcut();
    }
    let before = stash(&mut desk);
    assert_eq!(before.len(), 20);
    desk.sent();
    unlist(&mut desk, "a");
    let key = asked(&mut desk).expect("the archive is asked");
    archive(&mut desk, key, json!([]));
    assert_eq!(stash(&mut desk), before);
    let rows = desk.app().draft_rows(None);
    let words: Vec<_> = rows.iter().map(|row| row.preview.as_str()).collect();
    assert_eq!(words, ["kept"]);
    assert!(desk.shows("The stash is full: they are in a draft, in the sidebar."));
}

const TOLD: &str = "Words were left in a deleted thread";

/// `a` has left the list, and the archive does not have it either.
fn deleted(desk: &mut Desk, thread: &str) {
    unlist(desk, thread);
    let key = asked(desk).expect("the archive is asked");
    archive(desk, key, json!([]));
}

fn keeps_nothing_of(desk: &mut Desk, thread: &str) -> bool {
    !desk.app().has_draft(thread)
        && !desk.app().panels.contains_key(thread)
        && stash(desk).is_empty()
        && desk.app().draft_rows(None).is_empty()
        && !desk.shows(TOLD)
}

/// `list`, with the project of the temporary chats.
fn with_chats(mut list: Value) -> Event {
    let projects = list["snapshot"]["projects"].as_array_mut();
    projects
        .expect("projects")
        .push(json!({"id": "temporary", "title": "T", "workspaceRoot": "/x/temporary-chats"}));
    Event::Data(Route::Shell, list)
}

/// A temporary chat leaves nothing behind it, and nothing is said of what was written there.
#[test]
fn nothing_is_kept_of_a_temporary_chat() {
    let chat = || {
        let mut chat = row("t");
        chat["projectId"] = json!("temporary");
        chat["updatedAt"] = json!(crate::model::now_iso());
        chat
    };
    for (written, left) in [
        ("connected", "connected"),
        ("connected", "away"),
        ("away", "away"),
    ] {
        let mut desk = Desk::new();
        named(&mut desk, "studio");
        desk.app().state.config["scratchWorkspaceRoot"] = json!("/x/scratch");
        desk.receive(with_chats(whole(1, json!([row("a"), row("b"), chat()]))));
        if written == "away" {
            desk.select("t");
            desk.receive(Event::Disconnected("gone".into()));
        }
        write_in(&mut desk, "t");
        desk.sent();
        desk.select("b");
        if left == "connected" {
            // Pluto deletes it as soon as it is left.
            let sent = desk.commands_of("thread.delete");
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0]["threadId"], "t");
            deleted(&mut desk, "t");
        } else {
            desk.steps(4);
            if written == "connected" {
                desk.receive(Event::Disconnected("gone".into()));
            }
            desk.connect();
            desk.sequence = 5;
            desk.receive(with_chats(whole(5, json!([row("a"), row("b")]))));
            let key = asked(&mut desk).expect("the archive is asked");
            archive(&mut desk, key, json!([]));
        }
        assert!(keeps_nothing_of(&mut desk, "t"), "{written}, {left}");
    }
}

/// Picks "Delete" in the menu of `a`, and answers the question if there is one.
fn delete_a(desk: &mut Desk, asks: bool) -> Value {
    desk.app().client_settings["confirmThreadDelete"] = json!(asks);
    desk.app().open_thread_menu("a", egui::pos2(300.0, 200.0));
    desk.steps(3);
    desk.click("Delete");
    if asks {
        let said = "This permanently clears conversation history for this thread.";
        assert!(desk.shows(said), "{:?}", desk.texts());
        desk.click("Delete");
    }
    let mut sent = desk.commands_of("thread.delete");
    assert_eq!(sent.len(), 1);
    sent.remove(0)
}

/// The question says that all goes with the thread.
#[test]
fn nothing_is_kept_of_a_thread_whose_deletion_was_confirmed() {
    // The receipt, the list and the connection's end come in any order.
    let mut desk = written_in_a();
    let sent = delete_a(&mut desk, true);
    assert!(keeps_all_of_a(&mut desk), "the server has not done it");
    desk.answer(&sent, None);
    assert!(keeps_nothing_of(&mut desk, "a"));
    unlist(&mut desk, "a");
    assert_eq!(asked(&mut desk), None);

    let mut desk = written_in_a();
    delete_a(&mut desk, true);
    deleted(&mut desk, "a");
    assert!(keeps_nothing_of(&mut desk, "a"));

    let mut desk = written_in_a();
    let sent = delete_a(&mut desk, true);
    desk.answer(&sent, Some(crate::protocol::NO_RECEIPT));
    comes_back_with(&mut desk, whole(5, json!([row("b")])));
    let key = asked(&mut desk).expect("the archive is asked");
    archive(&mut desk, key, json!([]));
    assert!(keeps_nothing_of(&mut desk, "a"));

    let mut desk = written_in_a_side_chat();
    delete_side_chat(&mut desk, true);
    desk.click("Delete");
    let sent = desk.commands_of("thread.delete");
    assert_eq!(sent.len(), 1);
    desk.answer(&sent[0], None);
    assert!(keeps_nothing_of(&mut desk, "s"));
}

/// A deletion that was refused, or lost, is not the one that comes later from elsewhere.
#[test]
fn a_confirmed_deletion_that_was_not_done_is_forgotten() {
    let mut desk = written_in_a();
    let sent = delete_a(&mut desk, true);
    desk.answer(&sent, Some("The agent still runs."));
    assert!(keeps_all_of_a(&mut desk));
    deleted(&mut desk, "a");
    assert_eq!(stash(&mut desk), ["kept"]);

    let mut desk = written_in_a();
    delete_a(&mut desk, true);
    comes_back_with(&mut desk, whole(5, json!([row("a"), row("b")])));
    assert!(keeps_all_of_a(&mut desk));
    deleted(&mut desk, "a");
    assert_eq!(stash(&mut desk), ["kept"]);
}

/// Without the question, nobody was told: the words stay, as when another client deletes it.
#[test]
fn the_words_of_a_thread_deleted_without_a_question_stay() {
    let mut desk = written_in_a();
    let sent = delete_a(&mut desk, false);
    desk.answer(&sent, None);
    deleted(&mut desk, "a");
    assert_eq!(stash(&mut desk), ["kept"]);
    assert!(desk.shows(TOLD));

    // A side chat's own Delete, after a question that was refused.
    let mut desk = written_in_a_side_chat();
    delete_side_chat(&mut desk, true);
    desk.click("Cancel");
    delete_side_chat(&mut desk, false);
    let sent = desk.commands_of("thread.delete");
    assert_eq!(sent.len(), 1);
    desk.answer(&sent[0], None);
    deleted(&mut desk, "s");
    assert_eq!(stash(&mut desk), ["kept"]);
}

/// The words `kept` are in the side chat `s` of `a`, and `b` is open.
fn written_in_a_side_chat() -> Desk {
    let mut desk = written_in_a();
    let mut aside = row("s");
    aside["lineage"] = json!({"parentThreadId": "a", "relationshipToParent": "fork",
        "rootThreadId": "a", "sideChat": true});
    super::side_by_side::list(&mut desk, aside);
    write_in(&mut desk, "s");
    desk.select("b");
    desk
}

fn delete_side_chat(desk: &mut Desk, asks: bool) {
    desk.app().client_settings["confirmThreadDelete"] = json!(asks);
    let chat = desk.app().listed_thread("s").expect("it is listed").clone();
    desk.app().ask_delete_side_chat(&chat);
    desk.steps(2);
}

/// The question about a project speaks for all its threads.
#[test]
fn nothing_is_kept_of_a_project_whose_removal_was_confirmed() {
    let mut desk = written_in_a();
    desk.app().confirm = Some(Confirm {
        title: "Remove project \"Demo\" and delete its 2 threads?".into(),
        message: "This permanently clears conversation history for those threads.".into(),
        confirm_label: "Remove",
        command: json!({"type": "project.delete", "commandId": "c", "projectId": "p",
            "force": true}),
        more: Vec::new(),
    });
    desk.steps(2);
    desk.click("Remove");
    let removal = desk.requests();
    let removal = removal.into_iter().find(|it| it.1 == "projects.mutate");
    let route = Route::Rpc(removal.expect("it is asked").0);
    deleted(&mut desk, "a");
    desk.receive(Event::Data(route, json!({})));
    assert!(keeps_nothing_of(&mut desk, "a"));
}

/// The stash waits for nothing: what is still on its way goes on in a draft.
#[test]
fn a_file_on_its_way_goes_on_in_a_draft() {
    // Asked for, refused, and done.
    for upload in [None, Some(Err("Refused.".to_owned())), Some(Ok("f".into()))] {
        let mut desk = written_in_a();
        desk.select("a");
        let key = desk.attach("notes.txt");
        let done = matches!(upload, Some(Ok(_)));
        let waits = upload.is_none();
        desk.app().composer_files[0].upload = upload;
        desk.select("b");
        desk.sent();
        deleted(&mut desk, "a");
        assert!(desk.shows(TOLD));
        assert!(!desk.app().has_draft("a"));
        if done {
            assert_eq!(stash(&mut desk), ["kept"]);
            assert_eq!(desk.app().stash.entries[0].draft.files.len(), 1);
            continue;
        }
        assert!(desk.shows("They are in a draft, in the sidebar."));
        assert_eq!(stash(&mut desk), [] as [&str; 0]);
        let rows = desk.app().draft_rows(None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].preview, "kept");
        if waits {
            desk.receive(Event::Failed(Route::Rpc(key), "The disk is full.".into()));
        }
        let id = "id-notes.txt";
        assert_eq!(desk.app().composer_of_file(id), Some(rows[0].key.clone()));
        let file = desk.app().attached_file(id).expect("it is there");
        assert!(matches!(file.upload, Some(Err(_))), "it ended");
    }

    // One that is being read.
    let mut desk = written_in_a();
    desk.select("a");
    let reads = desk.app().incoming_images.clone();
    desk.select("b");
    desk.sent();
    deleted(&mut desk, "a");
    assert_eq!(stash(&mut desk), [] as [&str; 0]);
    push(&reads, "late.txt");
    drop(reads);
    desk.steps(2);
    let rows = desk.app().draft_rows(None);
    assert_eq!(rows[0].preview, "kept");
    let holder = desk.app().composer_of_file("id-late.txt");
    assert_eq!(holder, Some(rows[0].key.clone()));
}
