use super::*;

fn thread(fields: Value) -> Thread {
    let mut raw = json!({"id": "t", "projectId": "p", "title": "T", "status": "idle"});
    for (key, value) in fields.as_object().unwrap() {
        raw[key] = value.clone();
    }
    Thread::from_shell(&raw).unwrap()
}

fn moving(state: &str) -> Thread {
    thread(
        json!({"handoff": {"state": state, "handoffId": "h", "environmentId": "studio",
        "label": "Studio", "threadId": "thread:import:1", "lastError": "No room."}}),
    )
}

fn request(fields: Value) -> TurnItem {
    let mut item = json!({"id": "i", "threadId": "t", "type": "handoff_request"});
    for (key, value) in fields.as_object().unwrap() {
        item[key] = value.clone();
    }
    serde_json::from_value(item).unwrap()
}

#[test]
fn each_state_of_a_move_is_read() {
    let stage = |state: &str| of(&moving(state)).unwrap().stage;
    assert_eq!(stage("pending"), Stage::Pending);
    assert_eq!(stage("departing"), Stage::Departing);
    assert_eq!(
        stage("departed"),
        Stage::Departed(Some("thread:import:1".into()))
    );
    assert_eq!(stage("failed"), Stage::Failed(Some("No room.".into())));
    assert_eq!(stage("returning"), Stage::Unknown("returning".into()));
    let read = of(&moving("pending")).unwrap();
    assert_eq!(
        (&*read.id, &*read.machine, &*read.label),
        ("h", "studio", "Studio")
    );

    assert_eq!(of(&thread(json!({}))), None);
    assert_eq!(of(&thread(json!({"handoff": null}))), None);
    // What is missing is not guessed, and the thread still opens.
    let bare = of(&thread(json!({"handoff": {"state": "departed"}}))).unwrap();
    assert_eq!(bare.label, "another machine");
    assert_eq!(bare.stage, Stage::Departed(None));
    let odd = of(&thread(
        json!({"handoff": "later", "handoffBlocked": "maybe"}),
    ));
    assert_eq!(odd.unwrap().stage, Stage::Unknown("no state".into()));
}

#[test]
fn the_copy_left_behind_takes_no_message() {
    for (state, closed) in [
        ("pending", false),
        ("departing", true),
        ("departed", true),
        ("failed", false),
        ("returning", false),
    ] {
        assert_eq!(closes_composer(&moving(state)).is_some(), closed, "{state}");
    }
    assert_eq!(closes_composer(&thread(json!({}))), None);
}

#[test]
fn a_move_starts_only_where_the_server_would_take_it() {
    for (state, free) in [
        ("pending", false),
        ("departing", false),
        ("departed", false),
        ("failed", true),
        ("returning", false),
    ] {
        assert_eq!(can_start(&moving(state)), free, "{state}");
    }
    let start = |fields: Value| can_start(&thread(fields));
    assert!(start(json!({})));
    assert!(!start(json!({"archivedAt": "2026-12-24T10:00:00.000Z"})));
    // A thread that a limited link started would shed its limit.
    let limited = json!({"sessionId": "s", "label": "Studio", "access": "auto"});
    assert!(!start(json!({"linkOrigin": limited})));
    assert!(!start(
        json!({"linkOrigin": {"sessionId": "s", "label": "Studio"}})
    ));
    let mut adopted = limited.clone();
    adopted["adopted"] = json!(true);
    assert!(start(json!({"linkOrigin": adopted})));
    let full = json!({"sessionId": "s", "label": "Studio", "access": "full-access"});
    assert!(start(json!({"linkOrigin": full})));

    let busy = |fields: Value| is_busy(&thread(fields));
    assert!(!busy(json!({})));
    assert!(busy(json!({"status": "running", "latestRunId": "r"})));
    assert!(busy(json!({"handoffBlocked": true})));
    assert!(busy(
        json!({"pendingBackgroundTasks": [{"kind": "subagent"}]})
    ));
    assert!(!busy(
        json!({"pendingBackgroundTasks": [{"kind": "command"}]})
    ));
}

#[test]
fn a_thread_moved_over_a_limited_link_waits_to_be_adopted() {
    let origin = |fields: Value| {
        let mut origin = json!({"sessionId": "s", "label": "Studio", "access": "auto"});
        for (key, value) in fields.as_object().unwrap() {
            origin[key] = value.clone();
        }
        origin
    };
    let moved = |origin: Value| {
        awaits_adoption(&thread(
            json!({"id": "thread:import:1", "linkOrigin": origin}),
        ))
    };
    assert_eq!(moved(origin(json!({}))).as_deref(), Some("Studio"));
    assert_eq!(
        moved(origin(json!({"label": ""}))).as_deref(),
        Some("The other machine")
    );
    assert_eq!(moved(origin(json!({"adopted": true}))), None);
    assert_eq!(moved(origin(json!({"access": "full-access"}))), None);
    assert_eq!(moved(json!(null)), None);
    // Started here by a linked machine's agent, not moved.
    let started = thread(json!({"linkOrigin": origin(json!({}))}));
    assert_eq!(awaits_adoption(&started), None);
}

fn places() -> Places {
    Places::read(&json!({"options": [
        {"environmentId": "studio", "label": "Studio", "projectId": "p1", "reason": null},
        {"environmentId": "old", "label": "Old", "projectId": null, "reason": "The link expired."},
        {"environmentId": "box", "label": "Box", "projectId": null, "reason": "Two match.",
            "projectSelectionRequired": true, "projectChoices": [
                {"id": "a", "title": "App", "workspaceRoot": "/srv/app"},
                {"id": "b"}, {"title": "No id"}]},
        {"environmentId": "bare", "projectSelectionRequired": true},
        {"environmentId": "odd", "reason": {"later": 1}},
        {"label": "No id"},
    ], "scratch": false}))
    .unwrap()
}

#[test]
fn each_machine_tells_why_it_cannot_take_the_thread() {
    let places = places();
    assert_eq!(places.unread, 1);
    let told: Vec<_> = places
        .list
        .iter()
        .map(|place| (&*place.label, place.takes(None), place.obstacle(None)))
        .collect();
    assert_eq!(
        told,
        [
            ("Studio", true, None),
            ("Old", false, Some("The link expired.")),
            ("Box", true, Some("Two match.")),
            (
                "bare",
                false,
                Some(
                    "No project there is known to have this repository. Give the repository the \
                     same remote address on both machines, and add it as a project there.",
                ),
            ),
            ("odd", false, Some("It cannot move there.")),
        ]
    );
    let projects = &places.list[2].projects;
    assert_eq!(projects.len(), 2);
    assert_eq!(
        (&*projects[0].title, &*projects[0].folder),
        ("App", "/srv/app")
    );
    assert_eq!((&*projects[1].title, &*projects[1].folder), ("b", ""));

    assert_eq!(Places::read(&json!({"options": []})), Ok(Places::default()));
    assert!(Places::read(&json!({})).is_err());
}

#[test]
fn the_machine_is_chosen_only_when_nothing_else_could_be_meant() {
    let places = places();
    let chosen = |wanted: Option<&str>, request: Option<&TurnItem>| {
        places.chosen(wanted, request).map(|place| &*place.id)
    };
    assert_eq!(chosen(None, None), None);
    assert_eq!(chosen(Some("box"), None), Some("box"));
    // One that refuses it is not chosen, whoever wants it, nor is another in its place.
    assert_eq!(chosen(Some("old"), None), None);
    assert_eq!(chosen(Some("gone"), None), None);
    let alone = Places {
        list: places.list[..2].to_vec(),
        unread: 0,
    };
    assert_eq!(
        alone.chosen(None, None).map(|place| &*place.id),
        Some("studio")
    );
    assert_eq!(alone.chosen(Some("old"), None), None);
    // The agent's word, but never another machine in its place.
    let names = request(json!({"environmentId": "studio"}));
    assert_eq!(chosen(None, Some(&names)), Some("studio"));
    assert_eq!(chosen(Some("box"), Some(&names)), Some("box"));
    assert_eq!(chosen(Some("old"), Some(&names)), None);
    let silent = request(json!({}));
    assert_eq!(alone.chosen(None, Some(&silent)), None);
    let refused = request(json!({"environmentId": "old"}));
    assert_eq!(alone.chosen(None, Some(&refused)), None);
}

#[test]
fn an_agents_project_holds_for_the_machine_it_named() {
    let places = places();
    let named = request(json!({"environmentId": "bare", "projectId": "p9"}));
    let bare = &places.list[3];
    assert_eq!(bare.suggested_project(Some(&named)), Some("p9"));
    assert!(bare.takes(Some(&named)) && !bare.takes(None));
    assert_eq!(places.list[2].suggested_project(Some(&named)), None);
    assert_eq!(bare.suggested_project(None), None);
    // It is enough where the server knows no other.
    assert_eq!(bare.candidates(Some(&named)), [Candidate::Named("p9")]);
    assert_eq!(
        bare.obstacle(Some(&named)),
        Some("Choose the project it continues in.")
    );
}

#[test]
fn the_projects_there_are_told_by_who_proposes_them() {
    let ids = |place: &Place, fields: Value| {
        let request = request(fields);
        let candidates = place.candidates(Some(&request));
        let ids = candidates.iter().map(|candidate| {
            let named = matches!(candidate, Candidate::Named(_));
            (candidate.id().to_owned(), named)
        });
        ids.collect::<Vec<_>>()
    };
    let known = |id: &str| (id.to_owned(), false);
    let named = |id: &str| (id.to_owned(), true);
    let places = places();
    let [studio, _, choice, ..] = &places.list[..] else {
        panic!("{places:?}")
    };
    assert_eq!(studio.candidates(None), [Candidate::Found("p1")]);
    let asks =
        |machine: &str, project: &str| json!({"environmentId": machine, "projectId": project});
    assert_eq!(ids(studio, asks("studio", "p1")), [known("p1")]);
    let both = [named("p9"), known("p1")];
    assert_eq!(ids(studio, asks("studio", "p9")), both);
    assert_eq!(ids(studio, asks("box", "p9")), [known("p1")]);
    assert_eq!(ids(choice, asks("box", "b")), [known("a"), known("b")]);
    let three = [named("p9"), known("a"), known("b")];
    assert_eq!(ids(choice, asks("box", "p9")), three);

    // A folder without a repository goes on in none, whatever the agent named.
    let answer = json!({"options": [{"environmentId": "studio", "projectId": null,
        "reason": null}], "scratch": true});
    let places = Places::read(&answer).unwrap();
    let place = &places.list[0];
    assert!(place.without_project && place.takes(None));
    assert_eq!(ids(place, asks("studio", "p9")), []);
}

#[test]
fn a_command_is_for_the_agent_when_it_gives_it_something_to_do() {
    for kind in [
        "message.dispatch",
        "prepared-run.retry",
        "queue.resume",
        "queued-message.promote-to-steer",
        "queued-run.edit",
    ] {
        assert!(is_for_agent(&json!({"type": kind})), "{kind}");
    }
    let answer = json!({"type": "runtime-request.respond", "answers": {}});
    assert!(is_for_agent(&answer));
    let dismissed = json!({"type": "runtime-request.respond", "decision": "cancel"});
    assert!(!is_for_agent(&dismissed));
    for kind in ["thread.archive", "queued-run.cancel", "run.interrupt"] {
        assert!(!is_for_agent(&json!({"type": kind})), "{kind}");
    }
    assert!(!is_for_agent(&json!({})));
}

#[test]
fn a_message_calls_a_waiting_move_off() {
    let waiting =
        |accepted: Value| thread(json!({"handoff": {"state": "pending", "acceptedAt": accepted}}));
    let holds = |role: &str, minute: u32, run: &str| Detail {
        messages: vec![json!({"role": role,
            "createdAt": format!("2026-12-24T10:{minute}:00.000Z")})],
        runs: vec![crate::model::Run {
            status: run.into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let at = || waiting(json!("2026-12-24T10:10:00.000Z"));
    assert!(is_called_off_by_message(
        &at(),
        &holds("user", 11, "completed")
    ));
    assert!(is_called_off_by_message(
        &at(),
        &holds("user", 10, "queued")
    ));
    for (role, minute) in [("user", 10), ("assistant", 11)] {
        let told = is_called_off_by_message(&at(), &holds(role, minute, "completed"));
        assert!(!told, "{role} {minute}");
    }
    // A server that does not say when it was accepted.
    let unsaid = waiting(json!(null));
    assert!(!is_called_off_by_message(
        &unsaid,
        &holds("user", 11, "completed")
    ));
}

#[test]
fn each_call_carries_what_the_server_asks_for() {
    assert_eq!(options("t"), json!({"threadId": "t"}));
    assert_eq!(
        start("t", "studio", None, None),
        json!({"threadId": "t", "environmentId": "studio"})
    );
    assert_eq!(
        start("t", "studio", Some("p1"), Some(&request(json!({})))),
        json!({"threadId": "t", "environmentId": "studio", "projectId": "p1", "turnItemId": "i"})
    );
    assert_eq!(keep_here("t"), json!({"threadId": "t"}));
    assert_eq!(
        dismiss("t", "h"),
        json!({"threadId": "t", "handoffId": "h"})
    );
    assert_eq!(adopt("t"), json!({"threadId": "t"}));
}
