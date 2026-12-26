//! A message written while an approval waits: what it sends, in what order, and what stops it.

use super::*;

const FEEDBACK: &str = "Send feedback to decline this request";
const REDIRECT: &str = "Send a message to decline and redirect the agent";

/// The approval `id`, which asks to run `command`, first of all by its `order`.
fn approval(id: &str, order: u32, command: &str) -> Value {
    let mut item = item(
        "approval_request",
        json!({"requestId": id, "requestKind": "command", "prompt": command, "title": null}),
    );
    item["id"] = json!(format!("item-{id}"));
    item["ordinal"] = json!(order);
    item
}

/// The approval's request, whose agent's side is `capability`.
fn waits(id: &str, order: u32, status: &str, capability: Value) -> Value {
    json!({"id": id, "kind": "command", "status": status,
        "createdAt": format!("2026-12-24T10:00:0{order}.000Z"), "responseCapability": capability})
}

pub(super) fn live() -> Value {
    json!({"type": "live", "providerSessionId": "s"})
}

fn takes_feedback() -> Value {
    json!({"type": "live", "providerSessionId": "s", "supportsFeedback": true})
}

/// The thread `t` at work, waiting for the approvals `one` and `two` of an agent of `capability`.
pub(super) fn waiting(capability: &Value) -> Scene {
    waiting_for(&[capability.clone(), capability.clone()])
}

/// The same, waiting for the approvals `one`, `two` and `three`, or for less, whose agents are of
/// these `capabilities`.
fn waiting_for(capabilities: &[Value]) -> Scene {
    let mut scene = Scene::new(json!([]), json!([]));
    let (mut items, mut requests) = (Vec::new(), Vec::new());
    for ((order, id), capability) in (1..).zip(["one", "two", "three"]).zip(capabilities) {
        items.push(approval(id, order, &format!("make {id}")));
        requests.push(waits(id, order, "pending", capability.clone()));
    }
    scene.show("t", json!(items), json!(requests));
    let mut thread = row("t");
    thread["status"] = json!("waiting");
    thread["latestRunId"] = json!("run");
    thread["activeRunId"] = json!("run");
    thread["interactionMode"] = json!("default");
    let event = json!({"kind": "thread.updated", "sequence": 2, "location": "active",
        "thread": thread});
    scene.receive(Event::Data(Route::Shell, event));
    assert!(scene.app().running());
    scene.app().allow_turn_starts();
    scene.harness.run_steps(2);
    scene.commands();
    scene
}

impl Scene {
    /// The Enter key goes down, or stays there, or comes up.
    fn enter_is(&mut self, pressed: bool) {
        self.harness.event(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        self.harness.run_steps(2);
    }

    pub(super) fn enter(&mut self) {
        self.enter_is(true);
        self.enter_is(false);
    }

    /// The one command sent since the last call.
    #[track_caller]
    fn command(&mut self) -> Value {
        let mut sent = self.commands();
        assert_eq!(sent.len(), 1, "{sent:?} {:?}", self.texts());
        sent.remove(0)
    }

    /// Adds an image to the message being written.
    pub(super) fn attach(&mut self) {
        let shot = crate::ui::attachments::ComposerImage {
            id: "shot".into(),
            name: "shot.png".into(),
            mime_type: "image/png".into(),
            bytes: Default::default(),
            preview: std::sync::Arc::new(image::RgbaImage::new(2, 2)),
        };
        self.app().composer_images.push(shot);
    }

    /// Where the answer to the image's upload goes. No command left with it.
    fn upload(&mut self) -> Route {
        let actions: Vec<Action> = self.actions.try_iter().collect();
        assert!(!actions.iter().any(|a| matches!(a, Action::Dispatch(_))));
        let key = actions.into_iter().find_map(|action| match action {
            Action::Request { key, method, .. } => {
                (method == "assets.persistChatAttachments").then_some(key)
            }
            _ => None,
        });
        Route::Rpc(key.expect("the image goes up"))
    }

    /// The approval `id` arrives, of an agent that listens.
    pub(super) fn approval_arrives(&mut self, id: &str, order: u32) {
        self.update("turn-item.updated", approval(id, order, "make more"));
        let request = waits(id, order, "pending", live());
        self.update("runtime-request.updated", request);
    }

    pub(super) fn ends(&mut self, id: &str) {
        let order = if id == "one" { 1 } else { 2 };
        let request = waits(id, order, "resolved", live());
        self.update("runtime-request.updated", request);
    }
}

/// What `command` is, but the id it is given.
fn payload(command: &Value) -> Value {
    let mut command = command.clone();
    assert!(command["commandId"].is_string());
    command.as_object_mut().unwrap().remove("commandId");
    command
}

fn declined(id: &str) -> Value {
    json!({"type": "runtime-request.respond", "threadId": "t", "requestId": id,
        "decision": "decline"})
}

#[test]
fn a_message_is_the_feedback_of_an_agent_that_takes_one() {
    let mut scene = waiting(&takes_feedback());
    assert_eq!(scene.field(), FEEDBACK);
    scene.write("  Use pnpm instead\n");
    scene.enter();
    let mut expected = declined("one");
    expected["feedback"] = json!("Use pnpm instead");
    let sent = scene.command();
    assert_eq!(payload(&sent), expected);
    assert_eq!(scene.app().composer, "");
    // The words are on their way: more of them wait for the next approval, and are kept.
    scene.write("And run the tests");
    scene.enter();
    assert_eq!(scene.commands(), Vec::<Value>::new());
    assert!(scene.shows("An approval is already being answered"));
    // Taken: the other approval still waits, for an answer of its own.
    scene.receipt(&sent);
    scene.ends("one");
    assert_eq!(scene.app().composer, "And run the tests");
    assert!(scene.shows("Command approval"));
    scene.read();
    scene.enter();
    let sent = scene.command();
    assert_eq!(sent["requestId"], "two");
    assert_eq!(sent["feedback"], "And run the tests");
}

#[test]
fn feedback_that_did_not_go_comes_back() {
    let mut scene = waiting(&takes_feedback());
    scene.write("Use pnpm");
    scene.enter();
    let sent = scene.command();
    scene.refusal(&sent);
    assert_eq!(scene.app().composer, "Use pnpm");
    assert!(scene.shows("Refused."), "{:?}", scene.texts());
    // It can be sent again, then lost with the connection, which gives it back once the approval
    // ended.
    scene.enter();
    assert_eq!(scene.command()["feedback"], "Use pnpm");
    scene.drop_connection();
    assert_eq!(scene.app().composer, "");
    scene.list_again(None);
    assert_eq!(scene.app().composer, "Use pnpm");
    assert_eq!(scene.commands(), Vec::<Value>::new());
}

#[test]
fn feedback_goes_with_words_alone() {
    let mut scene = waiting(&takes_feedback());
    scene.write("Like this");
    let context = json!({"kind": "thread", "contextId": "c", "label": "Other"});
    scene.app().composer_contexts.push(context);
    scene.enter();
    assert_eq!(scene.commands(), Vec::<Value>::new());
    assert!(scene.shows("Send approval feedback without attachments or added context."));
    assert_eq!(scene.app().composer, "Like this");
    // Nor does an empty composer send any, whatever the key: Stop is there instead.
    scene.app().composer_contexts.clear();
    scene.write("");
    scene.enter();
    assert_eq!(scene.commands(), Vec::<Value>::new());
}

#[test]
fn a_message_redirects_an_agent_that_takes_no_feedback() {
    // As from a server that knows nothing of feedback.
    let mut scene = waiting(&live());
    // How many it declines is said: the banner shows one of them.
    let all = "Send a message to decline all 2 requests and redirect the agent";
    assert_eq!(scene.field(), all);
    let settings = &mut scene.app().state.config["settings"];
    settings["followUpBehavior"] = json!("queue");
    let thread = scene.app().composer_key(false);
    let runtime = &mut scene.app().composer_runtime;
    runtime.insert(thread, "approval-required".into());
    scene.write("Use pnpm");
    scene.enter();
    // One after another, each once the last was taken, then the composer's choices and the message,
    // in the turn.
    let first = scene.command();
    assert_eq!(payload(&first), declined("one"));
    assert_eq!(scene.app().composer, "");
    scene.receipt(&first);
    let second = scene.command();
    assert_eq!(payload(&second), declined("two"));
    scene.ends("one");
    scene.ends("two");
    assert_eq!(scene.commands(), Vec::<Value>::new());
    scene.receipt(&second);
    let runtime = scene.command();
    assert_eq!(runtime["type"], "thread.runtime-mode.set");
    scene.receipt(&runtime);
    let message = scene.command();
    assert_eq!(message["type"], "message.dispatch");
    assert_eq!(message["text"], "Use pnpm");
    assert_eq!(message["deliveryIntent"], "steer");
    assert_eq!(scene.app().composer, "");
}

#[test]
fn a_refused_decline_stops_the_message() {
    let mut scene = waiting(&live());
    scene.write("Use pnpm");
    scene.enter();
    let first = scene.command();
    scene.refusal(&first);
    assert_eq!(scene.commands(), Vec::<Value>::new());
    assert_eq!(scene.app().composer, "Use pnpm");
    assert!(scene.shows("Message not sent: Refused."));
    // Lost with the connection, it goes again while its approval waits, and the message after it.
    scene.enter();
    let first = scene.command();
    assert_eq!(payload(&first), declined("one"));
    scene.drop_connection();
    assert_eq!(scene.commands(), Vec::<Value>::new());
    scene.list_again(Some(("one", "command")));
    assert_eq!(scene.command(), first);
    assert_eq!(scene.app().composer, "");
    scene.refusal(&first);
    assert_eq!(scene.app().composer, "Use pnpm");
}

/// The approvals that a message was declining ended while the connection was cut: nothing holds the
/// message any more.
#[test]
fn a_decline_that_is_no_longer_needed_lets_the_message_go() {
    let mut scene = waiting(&live());
    scene.write("Use pnpm");
    scene.enter();
    scene.command();
    scene.drop_connection();
    scene.list_again(None);
    assert_eq!(scene.app().composer, "");
    let message = scene.command();
    assert_eq!(message["type"], "message.dispatch");
    assert_eq!(message["text"], "Use pnpm");
}

/// The row of a thread names one request alone, the newest approval: the older one still waits, and
/// is declined all the same before the message leaves.
#[test]
fn the_older_of_two_approvals_is_still_declined() {
    let mut scene = waiting(&live());
    scene.write("Use pnpm");
    scene.enter();
    let first = scene.command();
    assert_eq!(payload(&first), declined("one"));
    scene.drop_connection();
    scene.list_again(Some(("two", "command")));
    assert_eq!(scene.command(), first);
    scene.receipt(&first);
    let second = scene.command();
    assert_eq!(payload(&second), declined("two"));
    scene.receipt(&second);
    assert_eq!(scene.command()["type"], "message.dispatch");
}

#[test]
fn an_approval_that_arrives_meanwhile_stops_the_message() {
    let mut scene = waiting(&live());
    scene.write("Use pnpm");
    scene.enter();
    let first = scene.command();
    scene.update("turn-item.updated", approval("three", 3, "rm -rf build"));
    let request = waits("three", 3, "pending", live());
    scene.update("runtime-request.updated", request);
    scene.receipt(&first);
    let second = scene.command();
    // The one nobody had seen is not declined.
    assert_eq!(payload(&second), declined("two"));
    scene.receipt(&second);
    assert_eq!(scene.commands(), Vec::<Value>::new());
    assert!(scene.shows("Another approval arrived, so your message wasn't sent."));
    assert_eq!(scene.app().composer, "Use pnpm");
}

#[test]
fn an_approval_answered_already_is_not_declined() {
    // Here, by its button.
    let mut scene = waiting(&live());
    scene.click("Approve");
    let accepted = scene.command();
    assert_eq!(accepted["decision"], "accept");
    scene.write("Use pnpm");
    scene.enter();
    assert_eq!(scene.commands(), Vec::<Value>::new());
    assert!(scene.shows("An approval is already being answered, so your message wasn't sent."));
    assert_eq!(scene.app().composer, "Use pnpm");
    scene.receipt(&accepted);
    scene.ends("one");
    // In another client, while the first is declined.
    scene.read();
    scene.enter();
    let only = scene.command();
    assert_eq!(payload(&only), declined("two"));

    let mut scene = waiting(&live());
    scene.write("Use pnpm");
    scene.enter();
    let first = scene.command();
    scene.ends("two");
    scene.receipt(&first);
    assert_eq!(scene.command()["type"], "message.dispatch");
}

#[test]
fn only_what_is_shown_and_alive_is_declined() {
    // Its provider is gone: there is nobody to tell, and the message goes.
    let mut scene = waiting(&json!({"type": "not_resumable"}));
    assert!(scene.shows("Provider process is gone"));
    scene.write("Start again");
    scene.enter();
    assert_eq!(scene.command()["type"], "message.dispatch");

    // One that arrives while the user types is not on screen.
    let mut scene = waiting(&live());
    scene.write("Use pnpm");
    scene.update("turn-item.updated", approval("three", 3, "rm -rf build"));
    let request = waits("three", 3, "pending", live());
    scene.update("runtime-request.updated", request);
    scene.enter();
    let first = scene.command();
    assert_eq!(payload(&first), declined("one"));
    scene.receipt(&first);
    let second = scene.command();
    assert_eq!(payload(&second), declined("two"));
    scene.receipt(&second);
    assert_eq!(scene.command()["type"], "message.dispatch");
}

/// A refusal cannot be taken back: it waits for the images that go with the message.
#[test]
fn the_images_go_up_before_anything_is_declined() {
    for uploaded in [true, false] {
        let mut scene = waiting(&live());
        scene.write("Like this");
        scene.attach();
        scene.enter();
        let route = scene.upload();
        if uploaded {
            scene.receive(Event::Data(route, json!({"attachments": [{"id": "up"}]})));
            assert_eq!(payload(&scene.command()), declined("one"));
        } else {
            scene.receive(Event::Failed(route, "No room.".into()));
            assert_eq!(scene.commands(), Vec::<Value>::new());
            assert_eq!(scene.app().composer, "Like this");
        }
    }
}

/// Accepted by its button while the message waits for its image, an approval is not declined too.
#[test]
fn an_approval_accepted_while_the_images_go_up_stops_the_message() {
    let mut scene = waiting(&live());
    scene.write("Like this");
    scene.attach();
    scene.enter();
    let route = scene.upload();
    scene.click("Approve");
    let accepted = scene.command();
    assert_eq!(
        (&accepted["requestId"], &accepted["decision"]),
        (&json!("one"), &json!("accept"))
    );
    scene.receive(Event::Data(route, json!({"attachments": [{"id": "up"}]})));
    assert_eq!(scene.commands(), Vec::<Value>::new());
    assert!(scene.shows("An approval is already being answered, so your message wasn't sent."));
    assert_eq!(scene.app().composer, "Like this");
    assert_eq!(scene.app().composer_images.len(), 1);
}

/// The agent of one approval is gone, and that of the other listens: only that one is told, whether
/// the thread is still on screen or was left while the images went up.
#[test]
fn an_agent_that_is_gone_is_not_told_beside_one_that_answers() {
    let gone = || json!({"type": "not_resumable"});
    for left in [false, true] {
        let mut scene = waiting_for(&[live(), gone()]);
        // Nor is it counted.
        assert_eq!(scene.field(), REDIRECT);
        scene.write("Use pnpm");
        scene.attach();
        scene.enter();
        let route = scene.upload();
        if left {
            scene.show("other", json!([]), json!([]));
        }
        scene.receive(Event::Data(route, json!({"attachments": [{"id": "up"}]})));
        let only = scene.command();
        assert_eq!(payload(&only), declined("one"));
        scene.receipt(&only);
        assert_eq!(scene.command()["type"], "message.dispatch", "left: {left}");
    }
    // The one shown is the one that is gone.
    let mut scene = waiting_for(&[gone(), live(), live()]);
    let two = "Send a message to decline all 2 requests and redirect the agent";
    assert_eq!(scene.field(), two);
    // One goes too, while the other is declined.
    scene.write("Use pnpm");
    scene.enter();
    let first = scene.command();
    assert_eq!(payload(&first), declined("two"));
    scene.update(
        "runtime-request.updated",
        waits("three", 3, "pending", gone()),
    );
    scene.receipt(&first);
    assert_eq!(scene.command()["type"], "message.dispatch");
    // Nobody is left to tell: nothing is promised.
    let scene = waiting(&gone());
    assert!(scene.field().starts_with("Ask "), "{}", scene.field());
}

/// Another thread opens between two declines: what was shown is still declined, and what waits in
/// the thread on screen now is neither declined nor in the way.
#[test]
fn a_thread_left_between_two_declines_gets_the_message() {
    let mut scene = waiting(&live());
    scene.write("Use pnpm");
    scene.enter();
    let first = scene.command();
    assert_eq!(payload(&first), declined("one"));
    let elsewhere = waits("elsewhere", 1, "pending", live());
    let asks = json!([approval("elsewhere", 1, "make elsewhere")]);
    scene.show("other", asks, json!([elsewhere]));
    assert!(scene.shows("Command approval"), "{:?}", scene.texts());
    scene.receipt(&first);
    let second = scene.command();
    assert_eq!(payload(&second), declined("two"));
    scene.receipt(&second);
    let message = scene.command();
    assert_eq!(
        (&message["type"], &message["threadId"], &message["text"]),
        (&json!("message.dispatch"), &json!("t"), &json!("Use pnpm"))
    );
}

/// Enter sent a message and is still down when the approval shows.
#[test]
fn a_held_key_answers_no_approval() {
    let mut scene = waiting(&live());
    scene.ends("one");
    scene.ends("two");
    scene.write("Go on");
    scene.enter_is(true);
    assert_eq!(scene.command()["type"], "message.dispatch");
    scene.app().composer = "Written since".into();
    scene.app().typing_guard.idle();
    scene.update("turn-item.updated", approval("three", 3, "make three"));
    let request = waits("three", 3, "pending", live());
    scene.update("runtime-request.updated", request);
    assert!(scene.shows("Command approval"));
    // egui tells a key that is still down from one pressed anew.
    for _ in 0..3 {
        scene.enter_is(true);
    }
    assert_eq!(scene.commands(), Vec::<Value>::new());
    scene.enter_is(false);
    scene.enter();
    assert_eq!(payload(&scene.command()), declined("three"));
}

/// The other server's thread has the same id, and its approval too.
#[test]
fn another_server_gets_none_of_it() {
    let mut scene = waiting(&live());
    scene.write("Use pnpm");
    scene.enter();
    assert_eq!(payload(&scene.command()), declined("one"));
    scene.app().connect.server = "http://127.0.0.1:2".into();
    scene.app().forget_requests();
    let items = json!([
        approval("one", 1, "make one"),
        approval("two", 2, "make two")
    ]);
    let requests = json!([
        waits("one", 1, "pending", live()),
        waits("two", 2, "pending", live())
    ]);
    scene.open(items, requests);
    scene.harness.run_steps(5);
    assert_eq!(scene.commands(), Vec::<Value>::new());
}

/// The command stands whole in the banner: its row above only names it, and the other approval's
/// row says what it asks.
#[test]
fn an_approval_shows_its_command_once() {
    let times = |scene: &Scene, text: &str| {
        let shown = scene.texts();
        shown.iter().filter(|(t, _)| t.contains(text)).count()
    };
    let mut scene = waiting(&live());
    assert_eq!(times(&scene, "make one"), 1, "{:?}", scene.texts());
    assert_eq!(times(&scene, "make two"), 1);
    // The banner's title, and the row's.
    assert_eq!(times(&scene, "Command approval"), 2);
    // Answered, it leaves the banner to the other.
    scene.ends("one");
    assert_eq!(times(&scene, "make two"), 1);
    assert_eq!(times(&scene, "Command approval"), 2);
    assert_eq!(scene.field(), REDIRECT);
}

/// Where the prompt has the field, everything about it works: Stop is there while it is empty.
#[test]
fn the_turn_can_be_stopped_while_an_approval_waits() {
    let mut scene = waiting(&live());
    let composer = scene.app().composer_rect.unwrap();
    scene.click_at(egui::pos2(
        composer.right() - 33.0,
        composer.bottom() - 35.0,
    ));
    let sent = scene.commands();
    assert!(
        sent.iter().any(|c| c["type"] == "run.interrupt"),
        "{sent:?} {:?}",
        scene.texts()
    );
}
