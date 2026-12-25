//! Who has the keyboard while an approval waits: a message would decline it, so the composer does
//! not take it by itself.

use super::approval_replies::{live, waiting};
use super::*;

impl Scene {
    fn composer_has_keyboard(&self) -> bool {
        let field = self.harness.state().cite.editor_id;
        field.is_some() && self.harness.ctx.memory(|m| m.focused()) == field
    }

    /// Types `text` for whoever has the keyboard, then sends it.
    fn type_and_send(&mut self, text: &str) {
        self.harness.event(egui::Event::Text(text.into()));
        self.harness.run_steps(2);
        self.enter();
    }

    /// Nothing typed now declines anything.
    #[track_caller]
    fn is_safe(&mut self) {
        assert!(!self.composer_has_keyboard());
        self.commands();
        self.type_and_send("Go on, that is fine");
        assert_eq!(self.commands(), Vec::<Value>::new());
        assert_eq!(self.app().composer, "");
    }

    fn tab(&mut self) {
        for pressed in [true, false] {
            self.harness.event(egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
        self.harness.run_steps(2);
    }
}

/// The thread `t` at work, no approval waiting, its composer empty with the keyboard.
fn working() -> Scene {
    let mut scene = waiting(&live());
    scene.ends("one");
    scene.ends("two");
    assert!(scene.composer_has_keyboard(), "it is back after the last");
    scene
}

#[test]
fn a_thread_that_waits_for_an_approval_opens_without_the_keyboard() {
    let mut scene = waiting(&live());
    scene.is_safe();
    // From a thread whose composer has it, and back from a page or a search that took it.
    scene.show("other", json!([]), json!([]));
    assert!(scene.composer_has_keyboard());
    scene.back();
    scene.is_safe();
    scene.app().settings_page = Some(0);
    scene.harness.run_steps(3);
    scene.app().settings_page = None;
    scene.harness.run_steps(4);
    scene.is_safe();
    scene.app().state.config["threadFind"] = json!(true);
    scene.app().open_thread_find();
    scene.harness.run_steps(3);
    let ctx = scene.harness.ctx.clone();
    assert!(scene.app().dismiss_thread_find(&ctx));
    scene.harness.run_steps(4);
    scene.is_safe();
}

/// A click or Tab still gives it the keyboard, and an approval that waits already takes it from
/// nobody.
#[test]
fn the_reader_takes_the_keyboard_over_an_approval() {
    let mut scene = waiting(&live());
    scene.write("");
    scene.harness.run_steps(5);
    assert!(scene.composer_has_keyboard());
    scene.approval_arrives("three", 3);
    assert!(scene.composer_has_keyboard(), "the one shown is the same");
    scene.type_and_send("Use pnpm");
    assert_eq!(scene.commands()[0]["requestId"], "one");

    let mut scene = waiting(&live());
    let reached = (0..200).any(|_| {
        scene.tab();
        scene.composer_has_keyboard()
    });
    assert!(reached);
    scene.harness.run_steps(5);
    scene.type_and_send("Use pnpm");
    assert_eq!(scene.commands()[0]["decision"], "decline");
}

#[test]
fn an_approval_that_arrives_takes_the_keyboard_from_an_empty_composer() {
    let mut scene = working();
    scene.approval_arrives("three", 3);
    assert!(scene.shows("Command approval"));
    scene.is_safe();
    // So does the next one, once the first is answered: it is not the one that was seen.
    scene.write("");
    assert!(scene.composer_has_keyboard());
    scene.approval_arrives("four", 4);
    scene.update(
        "runtime-request.updated",
        json!({"id": "three", "kind": "command", "status": "resolved", "createdAt": AT,
            "responseCapability": live()}),
    );
    assert!(scene.shows("Command approval"));
    scene.is_safe();
}

#[test]
fn an_approval_that_arrives_leaves_the_keyboard_to_who_writes() {
    // A text written before the approval, or an image put there for one.
    let mut scene = working();
    scene.write("Use pnpm");
    scene.app().typing_guard.idle();
    scene.approval_arrives("three", 3);
    assert!(scene.shows("Command approval") && scene.composer_has_keyboard());
    scene.type_and_send(" please");
    let sent = scene.commands();
    assert_eq!(sent[0]["requestId"], "three");

    let mut scene = working();
    scene.attach();
    scene.approval_arrives("three", 3);
    assert!(scene.shows("Command approval") && scene.composer_has_keyboard());

    // In the middle of a sentence it waits, as before.
    let mut scene = working();
    scene.write("Use");
    scene.approval_arrives("three", 3);
    assert!(!scene.shows("Command approval") && scene.composer_has_keyboard());
}
