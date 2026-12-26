//! A message without its receipt shows as waiting, can be taken back, and goes to its own server
//! alone.

use super::*;

const WAITS: &str = "Your message waits for the server";

fn cut(desk: &mut Desk) {
    desk.receive(Event::Disconnected("gone".into()));
    assert!(!desk.app().connected());
}

fn messages(desk: &mut Desk) -> usize {
    desk.commands_of("message.dispatch").len()
}

/// The new threads asked for since the last call: the key of each, and what it starts.
fn launches(desk: &mut Desk) -> Vec<(String, Value)> {
    let asked = desk.requests().into_iter();
    let launches = asked.filter(|(_, method, _)| *method == "orchestration.launchThread");
    launches.map(|(key, _, launch)| (key, launch)).collect()
}

#[test]
fn a_message_that_waits_says_so_until_its_receipt() {
    let mut desk = Desk::new();
    desk.send("for a");
    let sent = desk.commands_of("message.dispatch");
    assert!(!desk.shows(WAITS), "it only left");
    cut(&mut desk);
    assert!(desk.shows(WAITS), "{:?}", desk.texts());
    desk.select("b");
    assert!(!desk.shows(WAITS), "it is of the other thread");
    desk.select("a");
    desk.connect();
    desk.steps(3);
    assert_eq!(desk.commands_of("message.dispatch"), sent);
    assert!(desk.shows(WAITS), "sent again is not received");
    desk.answer(&sent[0], None);
    assert!(!desk.shows(WAITS), "{:?}", desk.texts());
    assert_eq!(desk.app().composer, "");
}

/// What a connection was slow to answer is over with it: the next one tells its own.
#[test]
fn the_notice_of_slow_requests_leaves_with_its_connection() {
    let mut desk = Desk::new();
    desk.receive(Event::Slow(vec![crate::protocol::SlowRequest {
        method: "orchestration.launchThread",
        started: std::time::SystemTime::now(),
        threshold: std::time::Duration::from_secs(15),
    }]));
    assert!(desk.shows("Some requests are slow"), "{:?}", desk.texts());
    cut(&mut desk);
    let titles = desk.app().toasts.titles();
    assert!(
        !titles.iter().any(|title| title.contains("slow")),
        "{titles:?}"
    );
}

/// Its words join what was being typed, and it never goes; what they become is a new message.
#[test]
fn a_message_that_waits_is_taken_back() {
    let mut desk = Desk::new();
    desk.send("for a");
    let sent = desk.commands_of("message.dispatch");
    cut(&mut desk);
    desk.click("Take back");
    assert_eq!(desk.app().composer, "for a");
    assert!(!desk.shows(WAITS));
    desk.connect();
    desk.steps(3);
    assert_eq!(messages(&mut desk), 0);
    desk.send("for a, better");
    let again = desk.commands_of("message.dispatch");
    assert_eq!(again.len(), 1);
    for id in ["commandId", "messageId"] {
        assert_ne!(again[0][id], sent[0][id], "{id}");
    }
}

#[test]
fn a_new_thread_that_waits_is_taken_back() {
    let mut desk = Desk::new();
    desk.app().start_draft(Some("p".into()));
    desk.steps(2);
    desk.send("a new task");
    assert_eq!(launches(&mut desk).len(), 1);
    cut(&mut desk);
    assert!(desk.shows(WAITS), "{:?}", desk.texts());
    desk.click("Take back");
    assert_eq!(desk.app().composer, "a new task");
    desk.connect();
    desk.steps(3);
    assert_eq!(launches(&mut desk), []);
}

/// `text`, sent to two models at once from the draft that stays open: its two launches.
fn sent_to_two_models(desk: &mut Desk, text: &str) -> [(String, Value); 2] {
    let agent = |id: &str, model: &str| {
        json!({"instanceId": id, "driver": id, "displayName": id, "enabled": true,
            "installed": true, "status": "ready", "models": [{"slug": model, "name": model}]})
    };
    let agents = json!([agent("codex", "gpt"), agent("claudeAgent", "opus")]);
    let models = [("codex", "gpt"), ("claudeAgent", "opus")].map(|(agent, model)| {
        crate::model::ModelSelection {
            instance_id: agent.into(),
            model: model.into(),
            options: None,
        }
    });
    let app = desk.app();
    app.state.config["providers"] = agents;
    app.start_draft(Some("p".into()));
    desk.steps(3);
    let app = desk.app();
    app.vcs = Some((
        "/fixture/demo".into(),
        json!({"isRepo": true, "refName": "main"}),
    ));
    app.draft_env_mode = Some(("p".into(), "worktree".into()));
    app.draft_workspace = Some(crate::ui::branch_picker::DraftWorkspace {
        project: "p".into(),
        branch: Some("main".into()),
        worktree: None,
        from_origin: None,
        repositories: None,
    });
    let draft = app.draft_key.clone();
    app.fanout.insert(draft, models.to_vec());
    desk.steps(2);
    desk.sent();
    desk.send(text);
    let asked = desk.requests().into_iter();
    let mut layouts = asked.filter(|(key, ..)| key.contains("layout"));
    let (layout, ..) = layouts.next().expect("the project's layout is read first");
    desk.receive(Event::Data(Route::Rpc(layout), json!({"commands": []})));
    let launches = launches(desk);
    launches.try_into().expect("a thread per model")
}

/// One text for two threads: both wait, and neither goes once it is taken back.
#[test]
fn a_message_to_several_models_is_taken_back_whole() {
    let mut desk = Desk::new();
    sent_to_two_models(&mut desk, "a task for both");
    cut(&mut desk);
    assert!(
        desk.shows("2 messages wait for the server"),
        "{:?}",
        desk.texts()
    );
    desk.click("Take back");
    assert_eq!(desk.app().composer, "a task for both");
    assert!(!desk.shows("for the server"), "{:?}", desk.texts());
    desk.connect();
    desk.steps(3);
    assert_eq!(launches(&mut desk), [], "launched after Take back");
}

/// So does the one left, whichever model the server took first.
#[test]
fn the_model_that_has_no_receipt_yet_is_taken_back_alone() {
    for (taken, left) in [(0, 1), (1, 0)] {
        let mut desk = Desk::new();
        let sent = sent_to_two_models(&mut desk, "a task for both");
        let done = Event::Data(Route::Rpc(sent[taken].0.clone()), json!({}));
        desk.receive(done);
        cut(&mut desk);
        assert!(desk.shows(WAITS), "{left}: {:?}", desk.texts());
        // Sent again, it is the same.
        desk.connect();
        desk.steps(3);
        assert_eq!(launches(&mut desk), [sent[left].clone()]);
        desk.click("Take back");
        assert_eq!(desk.app().composer, "a task for both", "{left}");
        assert!(!desk.shows(WAITS), "{left}");
    }
}

/// The client that stops writes it once among its drafts too.
#[test]
fn a_message_to_several_models_is_one_draft_after_a_restart() {
    let mut desk = Desk::new();
    sent_to_two_models(&mut desk, "a task for both");
    assert_eq!(desk.app().waiting_drafts().len(), 0, "they only left");
    cut(&mut desk);
    let drafts = desk.app().waiting_drafts();
    let texts: Vec<&str> = drafts.iter().map(|(_, draft)| &*draft.text).collect();
    assert_eq!(texts, ["a task for both"]);
}

#[test]
fn a_text_that_every_model_refuses_comes_back_once() {
    let mut desk = Desk::new();
    let sent = sent_to_two_models(&mut desk, "a task for both");
    for (key, _) in &sent {
        desk.receive(Event::Failed(Route::Rpc(key.clone()), "no room".into()));
        assert_eq!(desk.app().composer, "a task for both");
    }
    assert!(!desk.app().message_on_its_way(&sent[0].0));
    assert_eq!(desk.app().drafts.sent().count(), 0);
}

/// The first goes in two steps, a change of access then its words: the next one waits for both.
#[test]
fn what_is_sent_next_does_not_pass_a_message_that_waits() {
    let mut desk = Desk::new();
    let runtime = &mut desk.app().composer_runtime;
    runtime.insert("a".into(), "approval-required".into());
    desk.send("first");
    let [access] = desk.commands().try_into().expect("its access first");
    cut(&mut desk);
    desk.connect();
    desk.steps(3);
    assert_eq!(desk.commands(), std::slice::from_ref(&access));
    desk.send("second");
    assert!(desk.commands().is_empty());
    assert!(
        desk.shows("2 messages wait for the server"),
        "{:?}",
        desk.texts()
    );
    desk.answer(&access, None);
    let texts: Vec<Value> = desk
        .commands()
        .iter()
        .filter(|sent| sent["type"] == "message.dispatch")
        .map(|sent| sent["text"].clone())
        .collect();
    assert_eq!(texts.first(), Some(&json!("first")), "{texts:?}");
}

/// What waits lives in memory only: the client that stops leaves its words in their composer.
#[test]
fn a_message_that_waits_is_a_draft_after_a_restart() {
    let mut desk = Desk::new();
    desk.send("for a");
    desk.app().composer = "next".into();
    cut(&mut desk);
    let mut desk = desk.restart();
    desk.select("a");
    let text = desk.app().composer.clone();
    assert!(text.contains("for a") && text.contains("next"), "{text:?}");
    assert_eq!(messages(&mut desk), 0);
}

#[test]
fn another_server_never_gets_what_waited() {
    let mut desk = Desk::new();
    desk.send("for a");
    assert_eq!(messages(&mut desk), 1);
    cut(&mut desk);
    desk.app().forget_server();
    desk.connect();
    desk.load();
    desk.select("a");
    assert_eq!(messages(&mut desk), 0);
    assert!(!desk.shows(WAITS));
}
