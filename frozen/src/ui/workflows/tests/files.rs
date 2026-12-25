//! The files: what is written in one is never lost without a word, nor sent without being asked.

use super::*;

const STALE: &str = "The file changed on disk while you were editing. Saving replaces that change.";
const GONE: &str = "The file was deleted while you were editing. Saving makes it again.";

/// `release.ts` open, with `// mine` written at its top.
fn writing() -> Client {
    let mut client = definitions(WIDE);
    client.click("release.ts");
    client.type_text("// mine\n");
    client
}

fn mine() -> String {
    format!("// mine\n{SOURCE}")
}

fn saved(problems: Value) -> Value {
    json!({"changed": true, "problems": problems})
}

/// The list that says the files were loaded once more, for the client to read them again.
fn loaded(client: &mut Client, revision: u64) -> String {
    let mut list = listing();
    list["definition"]["revision"] = json!(revision);
    client.answer(LIVE, Ok(list));
    asked(client, GET_DEFINITIONS).0
}

/// The files without `release.ts`.
fn without_it() -> Value {
    let mut left = files(SOURCE);
    left["files"].as_array_mut().expect("files").remove(0);
    left
}

#[test]
fn a_file_is_saved_after_a_reconnection_only_once_it_was_read_again() {
    let mut client = writing();
    client.lose_connection();
    assert!(client.mentions("What you write here stays. Save it once the connection is back."));
    // Asked for while it is away, it is neither sent then nor kept to be sent later.
    key(&mut client, Key::S, CTRL, 0);
    client.click("Save");
    assert!(client.app().workflows.calls.is_empty() && !client.mentions("Checking"));
    client.reconnect();
    key(&mut client, Key::S, CTRL, 0);
    client.click("Save");
    assert_eq!(changes(&mut client), []);
    client.answer(LIVE, Ok(listing()));
    let (read, _) = asked(&mut client, GET_DEFINITIONS);
    key(&mut client, Key::S, CTRL, 0);
    client.click("Delete");
    assert_eq!(changes(&mut client), []);
    assert!(!client.shows("Delete release.ts?"));
    // The connection fails the reading too: there is a way to ask once more.
    client.answer(&read, Err("The folder is busy"));
    assert!(client.mentions("The folder is busy"));
    client.click("Try again");
    let (read, _) = asked(&mut client, GET_DEFINITIONS);
    client.answer(&read, Ok(files("// theirs\n")));
    assert!(client.shows(STALE));
    let (_, payload) = save(&mut client);
    assert_eq!(payload["source"], mine());
}

#[test]
fn only_ctrl_and_s_save_a_file() {
    let mut client = writing();
    let shift = Modifiers {
        shift: true,
        ..CTRL
    };
    let alt = Modifiers { alt: true, ..CTRL };
    for more in [shift, alt] {
        key(&mut client, Key::S, more, 0);
        assert_eq!(changes(&mut client), []);
    }
    save(&mut client);
}

#[test]
fn a_file_is_held_while_a_save_or_a_deletion_is_on_its_way() {
    let mut client = writing();
    let (saving, _) = save(&mut client);
    client.type_text("// more\n");
    assert_eq!(text_of(&mut client), mine());
    assert!(!client.shows("Drop my changes"));
    client.answer(&saving, Ok(saved(json!([]))));
    // The keyboard is still in the file, and what was saved is the file's.
    client.type_text("// more\n");
    assert_eq!(text_of(&mut client), format!("// mine\n// more\n{SOURCE}"));
    reread(&mut client, &mine());

    client.click("Delete");
    assert!(client.mentions("What you wrote here and did not save goes with it."));
    client.click("Delete");
    let (deleting, _) = asked(&mut client, "workflows.deleteDefinition");
    let held = text_of(&mut client);
    client.click(&held);
    client.type_text("// late\n");
    key(&mut client, Key::S, CTRL, 0);
    assert_eq!(text_of(&mut client), held);
    assert!(client.shows("Deleting\u{2026}") && !client.shows("Drop my changes"));
    assert_eq!(changes(&mut client), []);
    let refused = json!({"changed": false, "problems": [{"message": "A run uses it"}]});
    client.answer(&deleting, Ok(refused));
    client.click(&held);
    client.type_text("// late\n");
    assert_ne!(text_of(&mut client), held);
}

#[test]
fn deleting_a_file_without_changes_speaks_of_none() {
    let mut client = definitions(WIDE);
    client.click("release.ts");
    client.click("Delete");
    assert!(client.mentions("can no longer be started") && !client.mentions("did not save"));
}

#[test]
fn a_file_is_not_saved_from_under_what_covers_it() {
    let mut client = writing();
    client.click("Delete");
    key(&mut client, Key::S, CTRL, 0);
    assert_eq!(changes(&mut client), [], "a dialog");
    client.press(Key::Escape);
    let palette = crate::ui::palette::View::Root;
    client.app().toggle_palette(palette);
    client.steps(2);
    key(&mut client, Key::S, CTRL, 0);
    assert_eq!(changes(&mut client), [], "the palette");
    client.app().palette = Default::default();
    client.steps(2);
    save(&mut client);
}

#[test]
fn a_deletion_that_lands_late_closes_no_other_file() {
    let mut client = definitions(WIDE);
    client.click("release.ts");
    client.click("Delete");
    client.click("Delete");
    let (deleting, _) = asked(&mut client, "workflows.deleteDefinition");
    client.click("Definitions");
    client.click("triage.ts");
    client.answer(&deleting, Ok(saved(json!([]))));
    let place = definitions::Place::File("triage.ts".into());
    assert_eq!(client.app().workflows.files.place, place);

    // The files that no longer have it can come before its receipt: it is the user's own doing.
    let mut client = writing();
    client.click("Delete");
    client.click("Delete");
    let (deleting, _) = asked(&mut client, "workflows.deleteDefinition");
    let read = loaded(&mut client, 2);
    client.answer(&read, Ok(without_it()));
    assert!(client.shows("Deleting\u{2026}") && !client.shows(GONE));
    client.answer(&deleting, Ok(saved(json!([]))));
    assert_eq!(client.app().workflows.files.place, definitions::Place::List);
    assert!(!client.shows("The file you were reading was deleted.") && client.toasts().is_empty());
}

#[test]
fn what_kept_a_file_from_running_goes_once_the_server_loads_it() {
    let held = "Saved, but it does not run yet.";
    let mut client = writing();
    let (saving, _) = save(&mut client);
    let problem = json!([{"message": "A run holds the last version"}]);
    client.answer(&saving, Ok(saved(problem.clone())));
    assert!(client.shows(held));
    // The same loading still stands.
    reread(&mut client, &mine());
    assert!(client.shows(held));
    // Others that have the problem too, of the file or of the folder, then one without it.
    let mut loads = |revision: u64, of_file: &Value, of_folder: &Value| {
        let read = loaded(&mut client, revision);
        let mut now = files(&mine());
        now["revision"] = json!(revision);
        now["files"][0]["problems"] = of_file.clone();
        now["problems"] = of_folder.clone();
        client.answer(&read, Ok(now));
        (client.shows(held), client.shows("Saved and running"))
    };
    let none = json!([]);
    assert_eq!(loads(2, &problem, &none), (true, false));
    assert_eq!(loads(3, &none, &problem), (true, false));
    assert_eq!(loads(4, &none, &none), (false, true));
}

#[test]
fn a_save_that_landed_is_never_taken_for_somebody_elses() {
    // The connection dropped before its receipt.
    let mut client = writing();
    save(&mut client);
    client.lose_connection();
    assert!(client.shows("It may not be saved"));
    client.reconnect();
    let read = loaded(&mut client, 2);
    client.answer(&read, Ok(files(&mine())));
    assert!(!client.shows(STALE) && !client.shows("Unsaved changes"));
    assert!(!client.shows("It may not be saved"));

    // The files were read before its receipt came, over a change that it replaces.
    let mut client = writing();
    on_disk(&mut client, 2, "// theirs\n");
    assert!(client.shows(STALE));
    let (saving, _) = save(&mut client);
    let read = loaded(&mut client, 3);
    client.answer(&read, Ok(files(&mine())));
    client.answer(&saving, Ok(saved(json!([]))));
    assert!(!client.shows(STALE) && client.shows("Saved and running"));
}

#[test]
fn undoing_brings_back_no_text_of_another_server() {
    let mut client = writing();
    client.app().forget_server();
    client.app().connect.server = "http://other:1".into();
    client.app().state.config = json!({"settings": {ENABLED: true},
        "environment": {"environmentId": "e", "label": "Workshop"}});
    client.app().open_workflows();
    client.steps(3);
    client.answer(LIVE, Ok(listing()));
    client.sent();
    client.click_named("Definitions");
    let (read, _) = asked(&mut client, GET_DEFINITIONS);
    client.answer(&read, Ok(files("// the other's\n")));
    client.click("release.ts");
    key(&mut client, Key::Z, CTRL, 0);
    assert_eq!(text_of(&mut client), "// the other's\n");
}

#[test]
fn a_file_deleted_elsewhere_is_told_as_deleted() {
    let mut client = writing();
    let read = loaded(&mut client, 2);
    client.answer(&read, Ok(without_it()));
    assert!(client.shows(GONE) && !client.shows(STALE));
    assert_eq!(text_of(&mut client), mine());
    client.click("Drop my changes and close it");
    assert_eq!(client.app().workflows.files.place, definitions::Place::List);
    assert!(client.shows("triage.ts") && !client.shows("release.ts"));

    // With nothing written in it, it closes and says why.
    let mut client = definitions(WIDE);
    client.click("release.ts");
    let read = loaded(&mut client, 2);
    client.answer(&read, Ok(without_it()));
    assert!(client.shows("The file you were reading was deleted."));

    // One that cannot be read is not deleted.
    let mut client = definitions(WIDE);
    client.click("release.ts");
    let read = loaded(&mut client, 2);
    let mut unread = without_it();
    let broken = json!({"name": "release.ts", "source": null});
    unread["files"].as_array_mut().expect("files").push(broken);
    client.answer(&read, Ok(unread));
    assert_eq!(text_of(&mut client), SOURCE);
    assert!(client.shows("Some of the files could not be read, and are not shown."));
}

#[test]
fn undoing_it_all_over_a_change_on_disk_takes_the_file_as_it_is() {
    let mut client = definitions(WIDE);
    client.click("release.ts");
    client.type_text("m");
    on_disk(&mut client, 2, "// theirs\n");
    assert!(client.shows(STALE));
    client.press(Key::Backspace);
    assert_eq!(text_of(&mut client), "// theirs\n");
    assert!(!client.shows(STALE) && !client.shows("Unsaved changes"));
}

#[test]
fn settings_opened_from_a_file_lead_back_to_it() {
    let mut client = writing();
    client.app().open_settings_page(0);
    client.steps(3);
    client.app().settings_page = None;
    client.steps(3);
    client.answer(LIVE, Ok(listing()));
    let (read, _) = asked(&mut client, GET_DEFINITIONS);
    client.answer(&read, Ok(files(SOURCE)));
    assert!(client.shows("Unsaved changes"));
    assert_eq!(text_of(&mut client), mine());
    // Another page is another place.
    client.app().open_usage();
    client.steps(2);
    client.app().open_workflows();
    client.steps(3);
    let place = client.app().workflows.files.place.clone();
    assert_eq!(place, definitions::Place::Runs);
}

#[test]
fn what_was_written_survives_a_quit() {
    let mut client = needs_you(WIDE);
    client.press(Key::R);
    client.type_text("The corpus is green");
    client.press(Key::Escape);
    client.click_named("Definitions");
    let (read, _) = asked(&mut client, GET_DEFINITIONS);
    client.answer(&read, Ok(files(SOURCE)));
    client.click("New file");
    client.type_text("nightly");
    client.press(Key::Enter);
    client.click("Definitions");
    client.click("release.ts");
    client.type_text("// mine\n");

    let mut client = restart(client);
    let server = client.app().connect.server.clone();
    client.app().connect.server = "http://other:1".into();
    client.app().open_workflows();
    client.steps(3);
    assert!(written(&mut client).is_empty(), "the other server's");
    client.app().connect.server = server;
    client.steps(2);
    client.answer(LIVE, Ok(listing()));
    client.click("Needs you");
    assert!(client.shows("The corpus is green"));
    client.sent();
    client.click_named("Definitions");
    let (read, _) = asked(&mut client, GET_DEFINITIONS);
    // The file changed while the client was away.
    client.answer(&read, Ok(files("// theirs\n")));
    let unsaved = client.texts();
    let unsaved = unsaved.iter().filter(|(text, _)| text == "Unsaved changes");
    assert_eq!(unsaved.count(), 2);
    assert!(client.shows("nightly.ts") && client.shows("Not on the server yet"));
    client.click("release.ts");
    assert_eq!(text_of(&mut client), mine());
    assert!(client.shows(STALE));

    // What was saved or dropped does not come back.
    client.click("Load the file and drop my changes");
    let mut client = restart(client);
    client.app().workflows.server = client.app().connect.server.clone();
    assert_eq!(written(&mut client), ["nightly.ts"]);

    // What a later version or a broken file holds is left out, and the rest kept.
    let mut broken = Workflows::read(&json!({"workflows": {"there": 1, "here": {
        "edits": {"a.ts": 3, "b.ts": {"text": "b"}, "c.ts": {"text": "c", "baseline": ""}},
        "reasons": [{"run": "r"}, "?"]}}}));
    broken.server = "here".into();
    let drafts = broken.drafts().expect("some of it is read");
    assert_eq!(drafts.edits.keys().collect::<Vec<_>>(), ["c.ts"]);
    assert!(drafts.reasons.is_empty());
}

#[test]
fn what_is_written_reaches_the_disk_a_moment_later() {
    let folder = std::env::temp_dir().join(format!("pluto-workflows-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let mut client = definitions(WIDE);
    client.app().client_settings_path = Some(folder.join("settings.json"));
    let written = |wanted: &'static str| {
        let file = folder.join("drafts.json");
        move |_: &App| std::fs::read_to_string(&file).is_ok_and(|text| text.contains(wanted))
    };
    client.click("release.ts");
    client.type_text("// mine");
    client.wait(written("// mine"));
    // By then nothing is left to write, and nothing draws for it.
    assert!(client.rest() > Duration::from_secs(5));
    client.type_text("// more");
    client.wait(written("// more"));
    client.app().client_settings_path = None;
    client.app().file_writer.wait_idle();
    std::fs::remove_dir_all(folder).expect("the folder goes");
}
