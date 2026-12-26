//! The rule both clients follow, against a server that answers what a test says.

use super::*;

const ROOT: &str = "/srv/chats";
const LATE: &str = "No receipt received.";

fn memories() -> ChatFile {
    ChatFile::new(FileKind::Memory, ROOT)
}

fn set(id: &str, text: &str) -> Change {
    Change::Memory(MemoryChange::Set {
        id: id.into(),
        text: text.into(),
    })
}

fn learn(on: bool) -> Change {
    Change::Memory(MemoryChange::Learn(on))
}

/// A file of the server, which holds `held`.
fn file(held: &Value) -> Result<Value, String> {
    let contents = held.to_string();
    Ok(
        json!({"byteLength": contents.len(), "contents": contents, "truncated": false,
        "exists": true}),
    )
}

fn written(request: &Request) -> Value {
    assert_eq!(request.method, "projects.writeFile", "{request:?}");
    let contents = request.payload["contents"].as_str().expect("text");
    assert!(contents.ends_with("}\n"), "a file a person can read");
    serde_json::from_str(contents).expect("JSON")
}

fn texts(held: &Value) -> Vec<&str> {
    let entries = held["memories"].as_array().expect("memories").iter();
    entries.filter_map(|entry| entry["text"].as_str()).collect()
}

/// Reads `file`, which holds `held`.
fn read(files: &mut ChatFiles, held: &Value) {
    let asked = files.read(&memories()).expect("a reading");
    files.answered(&asked.key, &file(held)).expect("its answer");
}

#[test]
fn a_change_is_made_to_what_the_file_holds_now() {
    let mut files = ChatFiles::default();
    read(
        &mut files,
        &json!({"version": 1, "memories": [{"id": "a", "text": "Nurse"}]}),
    );
    let asked = files.change(ROOT, learn(false)).expect("read again");
    assert_eq!(asked.method, "projects.readFile");
    let payload = json!({"cwd": ROOT, "relativePath": ".pluto/memory.json", "allowMissing": true});
    assert_eq!(asked.payload, payload);
    // It shows as done meanwhile.
    let shown = files.shown(&memories()).unwrap().unwrap();
    assert_eq!(shown["auto"], false);
    let now = json!({"version": 1, "later": "kept",
        "memories": [{"id": "a", "text": "Nurse"}, {"id": "b", "text": "Two children"}]});
    let answered = files.answered(&asked.key, &file(&now)).unwrap();
    assert_eq!(answered.settled, None);
    let write = answered.next.expect("a writing");
    let mut wanted = now;
    wanted["auto"] = json!(false);
    assert_eq!(written(&write), wanted);
    assert!(files.changing(&memories()));
    let done = files.answered(&write.key, &Ok(json!({}))).unwrap();
    assert_eq!(done.settled.map(|settled| settled.result), Some(Ok(())));
    assert_eq!(done.next, None);
    assert!(!files.changing(&memories()));
    assert_eq!(*files.shown(&memories()).unwrap().unwrap(), wanted);
}

/// Whatever the reason, nothing is written: the file may be there, and hold more.
#[test]
fn nothing_is_written_after_a_read_that_failed() {
    let refused = |text: &str| Err::<Value, String>(text.into());
    let cut = json!({"contents": "{\"version\": 1, \"mem", "byteLength": 2_000_000,
        "truncated": true});
    for answer in [
        refused(LATE),
        refused("Failed to read workspace file '.pluto/memory.json' in '/srv/chats'."),
        Ok(cut),
        // A later version's, someone else's, and one that is no JSON.
        file(&json!({"version": 2, "memories": []})),
        file(&json!({"version": 1})),
        file(&json!([1])),
        Ok(json!({"contents": "not json", "byteLength": 8})),
        // Told nothing of what it holds.
        Ok(json!({})),
    ] {
        let mut files = ChatFiles::default();
        let asked = files.change(ROOT, set("a", "Nurse")).unwrap();
        let answered = files.answered(&asked.key, &answer).unwrap();
        assert_eq!(answered.next, None, "{answer:?}");
        let settled = answered.settled.expect("the change is given back");
        assert_eq!(settled.changes, [set("a", "Nurse")]);
        assert!(matches!(settled.result, Err(Unsaved::Unread(_))));
        assert!(files.shown(&memories()).unwrap().is_err(), "{answer:?}");
        // And the next try reads again.
        let again = files.read(&memories()).expect("a reading");
        assert!(files.shown(&memories()).is_none(), "it loads");
        files.answered(&again.key, &file(&json!({"version": 1, "memories": []})));
        assert!(files.shown(&memories()).unwrap().is_ok());
    }
}

/// Each server has its way to say that there is no file yet.
#[test]
fn a_file_that_is_not_there_is_made() {
    for missing in [
        Ok(json!({"contents": "", "byteLength": 0, "truncated": false, "exists": false})),
        Err(NO_SUCH_FILE.to_owned()),
    ] {
        let mut files = ChatFiles::default();
        let asked = files.change(ROOT, set("a", "Nurse")).unwrap();
        let answered = files.answered(&asked.key, &missing).unwrap();
        let held = written(&answered.next.expect("a writing"));
        assert_eq!(texts(&held), ["Nurse"]);
        assert_eq!(held["version"], 1);
    }
}

/// The older server empties a file, then writes it: a reading may fall between the two.
#[test]
fn an_empty_file_is_read_once_more() {
    let empty = || Ok(json!({"contents": "", "byteLength": 0, "truncated": false}));
    let mut files = ChatFiles::default();
    let asked = files.change(ROOT, set("b", "Tall")).unwrap();
    let first = files.answered(&asked.key, &empty()).unwrap();
    assert_eq!(first.settled, None);
    let again = first.next.expect("another reading");
    assert_eq!(again.method, "projects.readFile");
    let there = json!({"version": 1, "memories": [{"id": "a", "text": "Nurse"}]});
    let write = files.answered(&again.key, &file(&there)).unwrap().next;
    assert_eq!(texts(&written(&write.unwrap())), ["Nurse", "Tall"]);

    // Still empty: something emptied it, and it is not new.
    let mut files = ChatFiles::default();
    let asked = files.change(ROOT, set("b", "Tall")).unwrap();
    let again = files.answered(&asked.key, &empty()).unwrap().next.unwrap();
    let last = files.answered(&again.key, &empty()).unwrap();
    assert_eq!(last.next, None);
    let settled = last.settled.expect("the change is given back");
    assert_eq!(settled.changes, [set("b", "Tall")]);
    assert!(matches!(settled.result, Err(Unsaved::Unread(_))));
    assert!(files.shown(&memories()).unwrap().is_err());
}

/// Of each text, what the user wrote last; the rest is of no use any more.
#[test]
fn only_the_last_of_each_text_is_given_back() {
    let about = |text: &str| Change::Instructions {
        about: Some(text.into()),
        style: None,
    };
    let forget = |id: &str| Change::Memory(MemoryChange::Forget { id: id.into() });
    let clear = || Change::Memory(MemoryChange::Clear);
    let project = |name: Option<&str>, instructions: Option<&str>| Change::Project {
        name: name.map(Into::into),
        instructions: instructions.map(Into::into),
        title: "Trip".into(),
    };
    let both = Change::Instructions {
        about: Some("A nurse".into()),
        style: Some("Short".into()),
    };
    let style = Change::Instructions {
        about: None,
        style: Some("Short".into()),
    };
    for (made, left) in [
        (
            vec![set("a", "Nurse"), set("a", "Doctor")],
            vec![set("a", "Doctor")],
        ),
        (
            vec![set("a", "Nurse"), set("b", "Tall"), forget("a")],
            vec![set("b", "Tall"), forget("a")],
        ),
        (
            vec![set("a", "Nurse"), learn(true), clear()],
            vec![learn(true), clear()],
        ),
        (vec![learn(false), learn(true)], vec![learn(true)]),
        (
            vec![both, about("A doctor")],
            vec![style, about("A doctor")],
        ),
        (
            vec![
                project(Some("Rome"), Some("Cite.")),
                project(Some("Milan"), None),
            ],
            vec![project(None, Some("Cite.")), project(Some("Milan"), None)],
        ),
    ] {
        // All wait for the same reading, which fails.
        let mut files = ChatFiles::default();
        let mut made = made.into_iter();
        let asked = files.change(ROOT, made.next().unwrap()).unwrap();
        let rest: Vec<Change> = made.collect();
        for change in &rest {
            assert_eq!(files.change(ROOT, change.clone()), None);
        }
        let failed = files.answered(&asked.key, &Err(LATE.into())).unwrap();
        assert_eq!(failed.settled.unwrap().changes, left);
    }

    // The older one was being written.
    for lost in [true, false] {
        let mut files = ChatFiles::default();
        let asked = files.change(ROOT, set("a", "Nurse")).unwrap();
        let empty = file(&json!({"version": 1, "memories": []}));
        let write = files.answered(&asked.key, &empty).unwrap().next.unwrap();
        files.change(ROOT, set("a", "Doctor"));
        if lost {
            let given: Vec<Settled> = files.lost();
            assert_eq!(given.len(), 1);
            assert_eq!(given[0].changes, [set("a", "Doctor")]);
            // The first may be in the file.
            assert!(matches!(given[0].result, Err(Unsaved::Unwritten(_))));
        } else {
            let failed = files.answered(&write.key, &Err(LATE.into())).unwrap();
            assert_eq!(failed.settled, None);
            let write = files.answered(&failed.next.unwrap().key, &empty).unwrap();
            assert_eq!(texts(&written(&write.next.unwrap())), ["Doctor"]);
        }
    }
}

/// One request at a time: those made meanwhile go together after it, and only them if it fails.
#[test]
fn quick_changes_follow_one_another() {
    let mut files = ChatFiles::default();
    read(&mut files, &json!({"version": 1, "memories": []}));
    let first = files.change(ROOT, set("a", "Nurse")).unwrap();
    let answered = files
        .answered(&first.key, &file(&json!({"version": 1, "memories": []})))
        .unwrap();
    let write = answered.next.unwrap();
    assert_eq!(files.change(ROOT, set("b", "Tall")), None);
    assert_eq!(files.change(ROOT, learn(false)), None);
    let shown = files.shown(&memories()).unwrap().unwrap();
    assert_eq!(texts(&shown), ["Nurse", "Tall"]);
    drop(shown);
    let failed = files
        .answered(&write.key, &Err("The disk is full.".into()))
        .unwrap();
    let settled = failed.settled.unwrap();
    assert_eq!(settled.changes, [set("a", "Nurse")]);
    let why = Unsaved::Unwritten("The disk is full.".into());
    assert_eq!(settled.result, Err(why));
    let again = failed.next.expect("the others are not forgotten");
    let read = files
        .answered(&again.key, &file(&json!({"version": 1, "memories": []})))
        .unwrap();
    let held = written(&read.next.unwrap());
    assert_eq!(texts(&held), ["Tall"]);
    assert_eq!(held["auto"], false);
}

/// What was lost is given back once, and a late answer changes nothing.
#[test]
fn a_drop_gives_every_change_back() {
    let mut files = ChatFiles::default();
    let first = files.change(ROOT, set("a", "Nurse")).unwrap();
    let empty = file(&json!({"version": 1, "memories": []}));
    let write = files.answered(&first.key, &empty).unwrap().next.unwrap();
    files.change(ROOT, learn(false));
    let other = ChatFile::new(FileKind::Instructions, ROOT);
    files.read(&other).unwrap();
    let lost = files.lost();
    let changes: Vec<&Change> = lost.iter().flat_map(|settled| &settled.changes).collect();
    assert_eq!(changes, [&set("a", "Nurse"), &learn(false)]);
    // The first may have been written.
    assert!(matches!(lost[0].result, Err(Unsaved::Unwritten(_))));
    assert!(matches!(lost[1].result, Err(Unsaved::Unread(_))));
    assert!(files.shown(&other).unwrap().is_err());
    assert_eq!(files.lost(), []);
    assert_eq!(files.answered(&write.key, &Ok(json!({}))), None);
    // Sent again, it is there once.
    let again = files.change(ROOT, set("a", "Nurse")).unwrap();
    let there = file(&json!({"version": 1, "memories": [{"id": "a", "text": "Nurse"}]}));
    let next = files.answered(&again.key, &there).unwrap().next.unwrap();
    assert_eq!(texts(&written(&next)), ["Nurse"]);
}

#[test]
fn each_change_touches_nothing_else() {
    let changed = |held: Value, change: Change| {
        let mut held = held;
        change.apply(&mut held);
        held
    };
    let entry = |id: &str, text: &str| json!({"id": id, "text": text, "createdAt": "then"});
    let memory = json!({"version": 1, "auto": false,
        "memories": [entry("a", "Nurse"), entry("b", "Tall")]});
    let held = changed(memory.clone(), set("b", "Short"));
    assert_eq!(texts(&held), ["Nurse", "Short"]);
    assert_eq!(held["memories"][1]["createdAt"], "then");
    assert!(held["memories"][1]["updatedAt"].is_string());
    // Forgotten elsewhere while it was edited.
    let held = changed(memory.clone(), set("c", "Left-handed"));
    assert_eq!(texts(&held), ["Nurse", "Tall", "Left-handed"]);
    let forget = Change::Memory(MemoryChange::Forget { id: "a".into() });
    let held = changed(memory.clone(), forget);
    assert_eq!(texts(&held), ["Tall"]);
    let held = changed(memory, Change::Memory(MemoryChange::Clear));
    assert_eq!(held, json!({"version": 1, "auto": false, "memories": []}));

    let instructions = json!({"version": 1, "about": "A nurse", "style": "Short", "later": 1});
    let about = Change::Instructions {
        about: Some("A doctor".into()),
        style: None,
    };
    let wanted = json!({"version": 1, "about": "A doctor", "style": "Short", "later": 1});
    assert_eq!(changed(instructions, about), wanted);

    let project = |name: Option<&str>, instructions: Option<&str>| Change::Project {
        name: name.map(Into::into),
        instructions: instructions.map(Into::into),
        title: "Trip".into(),
    };
    let held = json!({"version": 1, "name": "Rome", "instructions": "Cite.", "colour": "teal"});
    let renamed = changed(held.clone(), project(Some("Milan"), None));
    let wanted = json!({"version": 1, "name": "Milan", "instructions": "Cite.", "colour": "teal"});
    assert_eq!(renamed, wanted);
    assert_eq!(changed(held, project(None, Some("")))["name"], "Rome");
    // The server reads no file without a name.
    let made = changed(json!({"version": 1}), project(None, Some("Cite.")));
    let wanted = json!({"version": 1, "name": "Trip", "instructions": "Cite."});
    assert_eq!(made, wanted);

    let versions = Change::Versions(vec![("new".into(), "first".into())]);
    let held = json!({"version": 1, "roots": {"elsewhere": "y"}});
    let wanted = json!({"version": 1, "roots": {"elsewhere": "y", "new": "first"}});
    assert_eq!(changed(held, versions.clone()), wanted);
    let made = changed(json!({"version": 1}), versions);
    assert_eq!(made["roots"], json!({"new": "first"}));
}

/// A folder may hold what the keys are made of.
#[test]
fn answers_find_their_file_again() {
    for kind in FileKind::ALL {
        let mut files = ChatFiles::default();
        let file = ChatFile::new(kind, "C:/a:b/read:memory");
        let asked = files.read(&file).unwrap();
        assert!(ChatFiles::asked(&asked.key));
        let missing = Err(NO_SUCH_FILE.to_owned());
        let answered = files.answered(&asked.key, &missing).unwrap();
        assert_eq!(answered.file, file);
        assert!(files.shown(&file).unwrap().is_ok());
    }
    let mut files = ChatFiles::default();
    let nobody = Ok(json!({}));
    for key in ["files:read", "chat-file:read:memory:/x", "chat-file:later"] {
        assert_eq!(files.answered(key, &nobody), None, "{key}");
    }
}

/// A space that refused gets what it lacks with the next change, and no other is written for it.
#[test]
fn a_space_that_refused_the_instructions_is_given_them_again() {
    let text = |text: &str| Some(text.to_owned());
    let roots = || vec!["/chats".to_owned(), "/novel".to_owned()];
    let mut lagging = LaggingSpaces::default();
    let sent = lagging.changes(roots(), [text("A nurse"), None]);
    assert_eq!(sent.len(), 2);
    assert!(lagging.is_empty());

    lagging.refused("/novel", [text("A nurse"), None]);
    lagging.refused("/novel", [None, text("Short")]);
    let change = |about, style| Change::Instructions { about, style };
    let lacked = change(text("A nurse"), text("Short"));
    assert_eq!(
        lagging.changes(roots(), [None, None]),
        [("/novel".into(), lacked)]
    );
    assert!(lagging.is_empty());

    // What was edited since is newer.
    lagging.refused("/novel", [text("A nurse"), text("Short")]);
    let newer = lagging.changes(roots(), [text("A doctor"), None]);
    let expected = [
        ("/chats".into(), change(text("A doctor"), None)),
        ("/novel".into(), change(text("A doctor"), text("Short"))),
    ];
    assert_eq!(newer, expected);

    // One that was deleted since is not made again.
    lagging.refused("/gone", [text("A nurse"), None]);
    assert!(lagging.changes(roots(), [None, None]).is_empty());
    assert!(lagging.is_empty());
}

const TORN: &str = "{\"version\": 1, \"mem";

/// A file of the server, which holds `text`.
fn holding(text: &str) -> Result<Value, String> {
    Ok(json!({"contents": text, "byteLength": text.len(), "truncated": false}))
}

/// Answers `asked`, and returns what is asked next.
fn follow(files: &mut ChatFiles, asked: Request, answer: Result<Value, String>) -> Request {
    let answered = files.answered(&asked.key, &answer).expect("its answer");
    assert_eq!(answered.settled, None);
    answered.next.expect("another request")
}

fn links(chat: &str) -> Change {
    Change::Versions(vec![(chat.into(), "first".into())])
}

/// What it holds is kept first, and the file read again: only then is it replaced.
#[test]
fn a_damaged_file_is_kept_then_replaced() {
    // The mark that some editors put first is a part of the file, though the server drops it.
    let marked = Ok(json!({"contents": TORN, "byteLength": TORN.len() + 3}));
    for (answer, bytes) in [
        (holding(TORN), TORN.to_owned()),
        (marked, format!("\u{feff}{TORN}")),
    ] {
        let mut files = ChatFiles::default();
        let asked = files.change(ROOT, links("new")).unwrap();
        let keep = follow(&mut files, asked, answer.clone());
        assert_eq!(keep.method, "projects.writeFile");
        assert_eq!(keep.payload["contents"], bytes);
        let copy = keep.payload["relativePath"].as_str().unwrap().to_owned();
        assert!(copy.starts_with(".pluto/versions.damaged-"), "{copy}");
        let again = follow(&mut files, keep, Ok(json!({})));
        assert_eq!(again.method, "projects.readFile");
        let write = follow(&mut files, again, answer);
        let wanted = json!({"version": 1, "roots": {"new": "first"}});
        assert_eq!(write.payload["relativePath"], ".pluto/versions.json");
        assert_eq!(written(&write), wanted);
        let done = files.answered(&write.key, &Ok(json!({}))).unwrap();
        assert_eq!(done.next, None);
        assert_eq!(done.started_over, Some(StartedOver { copy: Some(copy) }));
        assert_eq!(done.settled.unwrap().result, Ok(()));
        let shown = files.shown(&done.file).unwrap().unwrap();
        assert_eq!(*shown, wanted);
    }
}

/// Every other file waits for the user, and its changes come back.
#[test]
fn only_the_versions_start_over_by_themselves() {
    for kind in [FileKind::Memory, FileKind::Instructions, FileKind::Project] {
        let mut files = ChatFiles::default();
        let file = ChatFile::new(kind, ROOT);
        let asked = files.read(&file).unwrap();
        let answered = files.answered(&asked.key, &holding(TORN)).unwrap();
        assert_eq!(answered.next, None);
        assert!(files.damaged(&file));
        let asked = files.start_over(&file, None).unwrap();
        assert!(files.shown(&file).is_none(), "it loads");
        let keep = follow(&mut files, asked, holding(TORN));
        assert_eq!(keep.method, "projects.writeFile");
        assert_ne!(keep.payload["relativePath"], kind.path());
    }
}

/// Without the copy, what the file holds would be gone. Nothing is asked again and again.
#[test]
fn nothing_is_replaced_without_its_copy() {
    let mut files = ChatFiles::default();
    let asked = files.change(ROOT, links("new")).unwrap();
    let keep = follow(&mut files, asked, holding(TORN));
    let failed = files.answered(&keep.key, &Err("The disk is full.".into()));
    let failed = failed.unwrap();
    assert_eq!((failed.next, failed.started_over), (None, None));
    assert_eq!(failed.settled.unwrap().changes, [links("new")]);
    let versions = ChatFile::new(FileKind::Versions, ROOT);
    let why = files.shown(&versions).unwrap().unwrap_err().reason();
    assert!(why.contains("The disk is full."), "{why}");

    // Someone wrote it while its copy was made: they may have repaired it, or go on.
    for (now, replaced) in [
        (holding("something else"), false),
        (holding(""), false),
        (
            file(&json!({"version": 1, "roots": {"other": "one"}})),
            true,
        ),
    ] {
        let mut files = ChatFiles::default();
        let asked = files.change(ROOT, links("new")).unwrap();
        let keep = follow(&mut files, asked, holding(TORN));
        let again = follow(&mut files, keep, Ok(json!({})));
        let answered = files.answered(&again.key, &now).unwrap();
        assert_eq!(answered.next.is_some(), replaced);
        if let Some(write) = answered.next {
            let wanted = json!({"version": 1, "roots": {"other": "one", "new": "first"}});
            assert_eq!(written(&write), wanted);
            let done = files.answered(&write.key, &Ok(json!({}))).unwrap();
            assert_eq!(done.started_over, None);
        }
    }
}

/// Its text is not its bytes, or the server gives no text: a copy would not be the file.
#[test]
fn what_cannot_be_copied_is_never_replaced() {
    for answer in [
        Err(NOT_TEXT.to_owned()),
        Ok(json!({"contents": TORN, "byteLength": 400})),
        Ok(json!({"contents": TORN})),
        // The older server's way to write bytes that are no text.
        holding("{\"version\": \u{fffd}"),
        Ok(json!({"contents": TORN, "byteLength": 2_000_000, "truncated": true})),
        Err(LATE.to_owned()),
        file(&json!({"version": 2, "roots": {}})),
    ] {
        let mut files = ChatFiles::default();
        let versions = ChatFile::new(FileKind::Versions, ROOT);
        for _ in 0..2 {
            let asked = files.start_over(&versions, Some(links("new"))).unwrap();
            let answered = files.answered(&asked.key, &answer).unwrap();
            assert_eq!(answered.next, None, "{answer:?}");
            assert_eq!(answered.settled.unwrap().changes, [links("new")]);
            assert!(!files.damaged(&versions), "{answer:?}");
        }
    }
}

/// The copy is there, but the server would not replace the file, or was gone before it said so.
#[test]
fn a_file_that_could_not_be_replaced_is_still_damaged() {
    let begin = |files: &mut ChatFiles| {
        let asked = files.start_over(&memories(), None).unwrap();
        let keep = follow(files, asked, holding(TORN));
        let copy = keep.payload["relativePath"].as_str().unwrap().to_owned();
        let again = follow(files, keep, Ok(json!({})));
        (follow(files, again, holding(TORN)), copy)
    };
    let mut files = ChatFiles::default();
    let (write, copy) = begin(&mut files);
    let refused = Err("The disk is full.".into());
    let failed = files.answered(&write.key, &refused).unwrap();
    assert_eq!((failed.settled, failed.started_over), (None, None));
    assert!(files.damaged(&memories()));
    let shown = files.shown(&memories()).unwrap().unwrap_err();
    let why = shown.reason().to_owned();
    assert!(why.contains(&copy), "{why}");
    assert!(why.contains("The disk is full."), "{why}");

    // The same text has the same copy: trying again leaves one.
    let (_, second) = begin(&mut files);
    assert_eq!(second, copy);
    assert_eq!(files.lost(), []);
    assert!(files.shown(&memories()).unwrap().is_err());
    // Asked once: reading it again does not replace it.
    let asked = files.read(&memories()).unwrap();
    assert_eq!(
        files.answered(&asked.key, &holding(TORN)).unwrap().next,
        None
    );
}
