//! A message, a launch or an answer whose connection is cut goes again by itself, under the ids it
//! was made with, and comes back to its composer only when the server refused it. The rule is the
//! core's (`pluto_core::server_link`); here is what the phone makes of it.

use pluto_core::commands::{launch_input, message_dispatch};
use pluto_core::protocol::{Action, Event, NO_RECEIPT, Route};
use pluto_core::server_link::TOO_MANY;
use serde_json::{Value, json};

use super::fake_server::{Server, core, online, online_with};
use crate::{Core, Target};

/// Sends "hi" from the composer of `t`: its command, as the server got it.
fn sends(core: &Core, server: &Server) -> Value {
    core.update(|app, _| {
        let command = message_dispatch("t", "hi", &json!({}), "auto");
        assert!(app.session.send_message(command, "t".into(), "hi".into()));
    });
    only(server.commands())
}

fn only<T: std::fmt::Debug>(mut sent: Vec<T>) -> T {
    assert_eq!(sent.len(), 1, "{sent:?}");
    sent.remove(0)
}

fn command(id: &Value) -> Route {
    Route::Command(id.as_str().expect("a command's id").into())
}

/// The server took `sent`: a second receipt of the same command is the same.
fn takes(core: &Core, server: &Server, sent: &Value) {
    let receipt = json!({"sequence": 7});
    server.says(core, Event::Data(command(&sent["commandId"]), receipt));
}

fn text_back(core: &Core, composer: &str) -> Option<String> {
    core.take_unsent(composer.into())
}

fn toast(core: &Core) -> Option<String> {
    let app = core.hub.lock();
    app.session.toast.as_ref().map(|(text, _)| text.clone())
}

/// The thread `t`, that asks for the approval `request`, or for nothing.
fn asks(request: Option<&str>) -> Value {
    let request = request
        .map(|id| json!({"id": id, "kind": "command", "createdAt": "2026-12-26T10:00:00.000Z"}));
    let at = "2026-12-26T09:00:00.000Z";
    json!([{"id": "t", "projectId": "p", "title": "t", "createdAt": at, "updatedAt": at,
        "status": "waiting", "lineage": {}, "pendingRuntimeRequest": request}])
}

#[test]
fn a_message_cut_before_its_receipt_goes_again_under_its_ids() {
    let core = core();
    let first = online(&core);
    let sent = sends(&core, &first);
    first.hangs_up(&core);
    assert_eq!(text_back(&core, "t"), None, "it waits, it is not refused");
    assert_eq!(toast(&core), None);
    // Cut again before any answer.
    let second = online(&core);
    assert_eq!(second.commands(), std::slice::from_ref(&sent));
    second.hangs_up(&core);
    let third = online(&core);
    assert_eq!(third.commands(), std::slice::from_ref(&sent));
    takes(&core, &third, &sent);
    // Taken, it is over: the next connection sends nothing.
    third.hangs_up(&core);
    let fourth = online(&core);
    assert!(fourth.commands().is_empty());
    assert_eq!(text_back(&core, "t"), None);
}

#[test]
fn a_late_receipt_has_the_command_go_again_on_the_same_connection() {
    let core = core();
    let server = online(&core);
    let sent = sends(&core, &server);
    let late = || Event::Failed(command(&sent["commandId"]), NO_RECEIPT.into());
    server.says(&core, late());
    assert_eq!(server.commands(), std::slice::from_ref(&sent));
    assert_eq!(text_back(&core, "t"), None);
    // A server that never answers is not sent the same thing without end.
    let mut again = 0;
    for _ in 0..20 {
        server.says(&core, late());
        again += server.commands().len();
    }
    assert!(again < 5, "{again}");
    assert_eq!(text_back(&core, "t"), None, "it still waits");
    server.hangs_up(&core);
    assert_eq!(online(&core).commands(), [sent]);
}

#[test]
fn a_refused_message_comes_back_once_and_goes_as_a_new_one() {
    let core = core();
    let first = online(&core);
    let sent = sends(&core, &first);
    first.hangs_up(&core);
    let server = online(&core);
    assert_eq!(server.commands(), std::slice::from_ref(&sent));
    let no = Event::Failed(command(&sent["commandId"]), "Previously rejected".into());
    server.says(&core, no);
    assert_eq!(text_back(&core, "t").as_deref(), Some("hi"));
    assert!(toast(&core).is_some_and(|text| text.contains("Previously rejected")));
    let edited = sends(&core, &server);
    assert_ne!(edited["commandId"], sent["commandId"]);
    assert_ne!(edited["messageId"], sent["messageId"]);
    // The refused one is over.
    server.hangs_up(&core);
    assert_eq!(online(&core).commands(), [edited]);
}

#[test]
fn a_launch_cut_goes_again_with_the_ids_of_its_run() {
    let core = core();
    let first = online(&core);
    let input = launch_input("n", "p", "hi", "hi", &json!({}), "full-access", "");
    core.update(|app, _| {
        assert!(
            app.session
                .launch("n", input.clone(), "chat".into(), "hi".into())
        );
        app.session.select(Some("n".into()));
    });
    let launch = ("launch:n".to_owned(), "orchestration.launchThread", input);
    assert_eq!(first.requests(), std::slice::from_ref(&launch));
    first.hangs_up(&core);
    let view = core.thread("n".into());
    assert!(view.launching && !view.gone, "its screen waits with it");
    assert_eq!(text_back(&core, "chat"), None);
    let second = online(&core);
    assert_eq!(second.requests(), [launch]);
    // Followed as the connection came back, it was not made yet: no failure to show.
    let unmade = Event::Failed(Route::Thread("n".into()), "Failed to load thread n".into());
    second.says(&core, unmade);
    let view = core.thread("n".into());
    assert_eq!(
        (view.failure, view.gone, view.launching),
        (None, false, true)
    );
    second.replies(&core, "launch:n", Ok(json!({"threadId": "n"})));
    let follows = |action: &Action| matches!(action, Action::Select(Some(id)) if id == "n");
    assert!(
        second.actions.try_iter().any(|action| follows(&action)),
        "it is followed once made"
    );
    assert_eq!(core.thread("n".into()).failure, None);
    assert!(!core.thread("n".into()).launching);
    second.hangs_up(&core);
    assert!(online(&core).requests().is_empty());
}

#[test]
fn images_that_the_server_stored_are_not_sent_again() {
    let core = core();
    let first = online(&core);
    let sent = core.update(|app, _| {
        let session = &mut app.session;
        session
            .attach("t", "a.png".into(), "image/png".into(), vec![1, 2, 3])
            .unwrap();
        let mut command = message_dispatch("t", "hi", &json!({}), "auto");
        command["attachments"] = json!(session.wire_attachments("t").unwrap());
        assert!(session.send_message(command.clone(), "t".into(), "hi".into()));
        command
    });
    // Cut while they are stored: the same images for the same message, which the server stores
    // under the same ids.
    let stores = only(first.requests());
    assert_eq!(stores.1, "assets.persistChatAttachments");
    first.hangs_up(&core);
    let second = online(&core);
    let again = only(second.requests());
    assert_eq!(again, stores);
    let stored = json!([{"type": "image", "id": "t-1", "name": "a.png", "mimeType": "image/png",
        "sizeBytes": 3}]);
    second.replies(&core, &again.0, Ok(json!({"attachments": stored})));
    let mut message = sent;
    message["attachments"] = stored;
    assert_eq!(second.commands(), std::slice::from_ref(&message));
    // Cut again: the message alone goes, with what the server kept.
    second.hangs_up(&core);
    let third = online(&core);
    let sent_again: Vec<Action> = third.actions.try_iter().collect();
    let [Action::Dispatch(command)] = sent_again.as_slice() else {
        panic!("{} actions", sent_again.len());
    };
    assert_eq!(*command, message);
    takes(&core, &third, &message);
    assert!(core.attachments("t".into()).is_empty());
    assert_eq!(text_back(&core, "t"), None);
}

/// Sends "hi" with an image from the composer of `t`: the request that stores it.
fn sends_an_image(core: &Core, server: &Server) -> (String, &'static str, Value) {
    core.update(|app, _| {
        let session = &mut app.session;
        session
            .attach("t", "a.png".into(), "image/png".into(), vec![1, 2, 3])
            .unwrap();
        let mut command = message_dispatch("t", "hi", &json!({}), "auto");
        command["attachments"] = json!(session.wire_attachments("t").unwrap());
        assert!(session.send_message(command, "t".into(), "hi".into()));
    });
    only(server.requests())
}

/// A slow network: the server may be storing them still, and would store them twice.
#[test]
fn images_slow_to_upload_are_not_sent_twice() {
    let core = core();
    let first = online(&core);
    let stores = sends_an_image(&core, &first);
    let late = || Event::Failed(Route::Rpc(stores.0.clone()), NO_RECEIPT.into());
    for _ in 0..3 {
        first.says(&core, late());
        assert_eq!(first.requests(), []);
    }
    assert_eq!(text_back(&core, "t"), None, "it waits");
    first.hangs_up(&core);
    let second = online(&core);
    assert_eq!(second.requests(), std::slice::from_ref(&stores));
    second.says(&core, late());
    assert_eq!(second.requests(), []);
    // Stored at last.
    second.replies(&core, &stores.0, Ok(json!({"attachments": []})));
    assert_eq!(only(second.commands())["text"], "hi");
}

/// Its images are stored first: what is sent meanwhile to the same thread stays behind them.
#[test]
fn a_message_does_not_pass_the_images_of_the_one_before() {
    let core = core();
    let first = online(&core);
    let stores = sends_an_image(&core, &first);
    first.hangs_up(&core);
    let second = online(&core);
    assert_eq!(second.requests(), std::slice::from_ref(&stores));
    core.update(|app, _| {
        let next = message_dispatch("t", "next", &json!({}), "auto");
        assert!(app.session.send_message(next, "t".into(), "next".into()));
    });
    assert_eq!(second.commands(), [] as [Value; 0]);
    second.replies(&core, &stores.0, Ok(json!({"attachments": []})));
    let sent = second.commands();
    let texts: Vec<_> = sent.iter().map(|sent| &sent["text"]).collect();
    assert_eq!(texts, ["hi", "next"]);
}

/// The one before is taken back: nothing holds the next one any more.
#[test]
fn a_message_leaves_once_the_one_before_is_taken_back() {
    let core = core();
    let first = online(&core);
    let stores = sends_an_image(&core, &first);
    first.hangs_up(&core);
    let second = online(&core);
    assert_eq!(second.requests(), std::slice::from_ref(&stores));
    core.update(|app, _| {
        let next = message_dispatch("t", "next", &json!({}), "auto");
        assert!(app.session.send_message(next, "t".into(), "next".into()));
    });
    core.update(|app, _| app.session.select(Some("t".into())));
    let waiting = core.thread("t".into()).sending;
    let shown: Vec<_> = waiting.iter().map(|m| (&*m.text, m.waits)).collect();
    assert_eq!(shown, [("hi", true), ("next", true)]);
    second.commands();
    assert!(core.take_back(waiting[0].key.clone()));
    assert_eq!(only(second.commands())["text"], "next");
}

/// The server is there, and answers none of 32: that is what is said, not that it is out of reach.
#[test]
fn a_message_too_many_is_told_as_such() {
    let core = core();
    let server = online(&core);
    server.lists(&core, asks(None));
    server.commands();
    for _ in 0..32 {
        sends(&core, &server);
    }
    let send = |target: Target| core.send(target, "one more".into()).error;
    let refused = send(Target::Thread { id: "t".into() });
    assert!(refused.is_some());
    assert_eq!(toast(&core).as_deref(), Some(TOO_MANY));
    assert_eq!(send(Target::Code).as_deref(), Some(TOO_MANY));
    let key = core.respond("t".into(), "r".into(), "accept".into());
    assert_eq!(core.reply_state(key).error.as_deref(), Some(TOO_MANY));
    assert_eq!(server.actions.try_iter().count(), 0);
}

#[test]
fn an_approval_goes_again_only_while_its_request_waits() {
    // The list names one request of the thread, which may hide this one.
    for (now, expected) in [(Some("r"), 1), (Some("another"), 1), (None, 0)] {
        let core = core();
        let first = online(&core);
        first.lists(&core, asks(Some("r")));
        first.commands();
        let key = core.respond("t".into(), "r".into(), "accept".into());
        let sent = only(first.commands());
        first.hangs_up(&core);
        assert!(core.reply_state(key.clone()).waiting, "{now:?}");
        // Not before the list says what still waits.
        let second = online(&core);
        assert!(second.commands().is_empty(), "{now:?}");
        second.lists(&core, asks(now));
        let again = second.commands();
        assert_eq!(again.len(), expected, "{now:?}");
        assert!(again.iter().all(|command| *command == sent));
        assert_eq!(core.reply_state(key).waiting, expected == 1, "{now:?}");
        second.hangs_up(&core);
        let third = online(&core);
        third.lists(&core, asks(now));
        assert_eq!(third.commands().len(), expected, "{now:?}");
    }
}

#[test]
fn what_waited_never_goes_to_another_server() {
    let at = |id: &str| json!({"settings": {}, "environment": {"environmentId": id}});
    let core = core();
    let first = online_with(&core, at("home"));
    sends(&core, &first);
    first.hangs_up(&core);
    // The same address, where another server answers now.
    let other = online_with(&core, at("away"));
    assert!(other.commands().is_empty());
    assert_eq!(text_back(&core, "t").as_deref(), Some("hi"));
    other.hangs_up(&core);
    assert!(online_with(&core, at("home")).commands().is_empty());
}

#[test]
fn the_access_a_message_was_sent_with_goes_before_it() {
    let core = core();
    let first = online(&core);
    let at = "2026-12-26T09:00:00.000Z";
    let thread = json!([{"id": "t", "projectId": "p", "title": "t", "createdAt": at,
        "updatedAt": at, "status": "idle", "lineage": {}, "runtimeMode": "full-access",
        "modelSelection": {"instanceId": "codex", "model": "m"}}]);
    first.lists(&core, thread);
    first.commands();
    core.update(|app, _| {
        let asks = "approval-required".to_owned();
        app.drafts.access.insert("t".into(), asks);
    });
    let outcome = core.send(Target::Thread { id: "t".into() }, "hi".into());
    assert_eq!(outcome.error, None);
    let sent = first.commands();
    let kinds: Vec<_> = sent.iter().map(|command| &command["type"]).collect();
    assert_eq!(kinds, ["thread.runtime-mode.set", "message.dispatch"]);
    first.hangs_up(&core);
    assert_eq!(online(&core).commands(), sent);
}

#[test]
fn a_message_shows_as_waiting_until_the_conversation_holds_it() {
    let core = core();
    let first = online(&core);
    first.lists(&core, asks(None));
    core.update(|app, _| app.session.select(Some("t".into())));
    let sent = sends(&core, &first);
    let shown = || {
        let sending = core.thread("t".into()).sending;
        let shown = sending.into_iter();
        shown.map(|m| (m.row, m.text, m.waits)).collect::<Vec<_>>()
    };
    let row = format!("u:{}", sent["messageId"].as_str().unwrap());
    assert_eq!(shown(), [(row.clone(), "hi".into(), false)]);
    first.hangs_up(&core);
    assert_eq!(shown(), [(row, "hi".into(), true)]);
    // The conversation may hold it before its receipt comes.
    let second = online(&core);
    second.lists(&core, asks(None));
    let message = json!({"id": sent["messageId"], "threadId": "t", "role": "user", "text": "hi"});
    let conversation = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": {
        "thread": {"id": "t", "projectId": "p", "title": "t"},
        "updatedAt": "2026-12-26T09:00:00.000Z", "messages": [message]}});
    second.says(&core, Event::Data(Route::Thread("t".into()), conversation));
    assert_eq!(shown(), []);
}

#[test]
fn what_is_taken_back_goes_no_more() {
    let core = core();
    let first = online(&core);
    let kept = sends(&core, &first);
    let sent = sends(&core, &first);
    let id = sent["commandId"].as_str().unwrap().to_owned();
    first.hangs_up(&core);
    assert!(core.take_back(id.clone()));
    assert_eq!(text_back(&core, "t").as_deref(), Some("hi"));
    assert!(!core.take_back(id.clone()), "once");
    let second = online(&core);
    assert_eq!(second.commands(), std::slice::from_ref(&kept));
    // On its way still, it is taken back too: what the server says of it is told to nobody.
    let id = kept["commandId"].as_str().unwrap().to_owned();
    assert!(core.take_back(id));
    let told = toast(&core);
    let refused = Event::Failed(command(&kept["commandId"]), "Previously rejected".into());
    second.says(&core, refused);
    assert_eq!(toast(&core), told);
    assert_eq!(text_back(&core, "t").as_deref(), Some("hi"));
    second.hangs_up(&core);
    assert!(online(&core).commands().is_empty());
}

#[test]
fn a_launch_taken_back_leaves_the_screen_of_its_thread() {
    let core = core();
    let first = online(&core);
    core.update(|app, _| {
        let input = launch_input("n", "p", "hi", "hi", &json!({}), "full-access", "");
        let session = &mut app.session;
        session
            .attach("chat", "a.png".into(), "image/png".into(), vec![1, 2, 3])
            .unwrap();
        let mut input = input;
        input["initialMessage"]["attachments"] = json!(session.wire_attachments("chat").unwrap());
        assert!(session.launch("n", input, "chat".into(), "hi".into()));
        session.select(Some("n".into()));
    });
    first.hangs_up(&core);
    let waiting = core.thread("n".into()).sending;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].attachments.as_deref(), Some("1 attachment"));
    assert!(waiting[0].waits);
    assert!(core.take_back("launch:n".into()));
    assert_eq!(text_back(&core, "chat").as_deref(), Some("hi"));
    assert_eq!(core.attachments("chat".into()).len(), 1);
    assert!(!core.thread("n".into()).launching);
    assert_eq!(core.shell().selected, None);
    let second = online(&core);
    assert!(second.requests().is_empty(), "nor its image");
}
