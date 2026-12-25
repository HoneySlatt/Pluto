//! The composer of an open thread folds to one line while its conversation is scrolled. It never
//! does under what is being written, chosen, dictated or answered, and what is read stays in place.

use egui_kittest::kittest::Queryable;

use super::opened_at_prompt::{conversation, top_of, wheel, wheel_at};
use super::side_by_side::{content, list};
use super::side_chats::two_composers::{TURNS, box_of, of, press_in, two, write};
use super::subagents_page::{merge, rests};
use super::*;
use crate::ui::composer_fold::LINE;

const SETTING: &str = "composerCollapseOnScroll";

fn height(desk: &mut Desk, thread: &str) -> f32 {
    box_of(desk, thread).height()
}

fn folded(desk: &mut Desk, thread: &str) -> bool {
    height(desk, thread) == LINE
}

/// The thread `a` at the end of a long conversation.
fn reading() -> Desk {
    reading_in(Desk::new())
}

/// The same by small steps, where what moves is seen moving. Zero asks for less motion, as every
/// bench does by default.
fn moving(animation_time: f32) -> Desk {
    let desk = Desk::by_steps_of(0.04);
    let ctx = &desk.harness.ctx;
    ctx.all_styles_mut(|style| style.animation_time = animation_time);
    reading_in(desk)
}

fn reading_in(mut desk: Desk) -> Desk {
    content(&mut desk, "a", conversation("a", 200));
    desk.steps(5);
    assert!(!folded(&mut desk, "a"));
    desk
}

/// Takes the keyboard from every field.
fn leave(desk: &mut Desk) {
    desk.harness.ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    desk.steps(1);
}

#[test]
fn a_scroll_folds_the_composer_to_one_line() {
    let mut desk = reading();
    let open = height(&mut desk, "a");
    wheel(&mut desk, 20.0);
    assert_eq!(height(&mut desk, "a"), open, "a nudge folds nothing");
    wheel(&mut desk, 300.0);
    assert!(folded(&mut desk, "a"));
    assert!(desk.shows("Ask for changes"));
    assert!(desk.harness.query_by_label("Attach files").is_none());
    assert!(rests(&mut desk) > std::time::Duration::from_secs(1));

    // Back at the end, it opens.
    wheel(&mut desk, -100.0);
    assert!(folded(&mut desk, "a"));
    wheel(&mut desk, -400.0);
    assert_eq!(height(&mut desk, "a"), open);
    assert!(desk.harness.query_by_label("Attach files").is_some());

    desk.key(egui::Key::PageUp, NONE);
    desk.steps(3);
    assert!(folded(&mut desk, "a"));
    desk.key(egui::Key::PageDown, NONE);
    desk.steps(3);
    assert_eq!(height(&mut desk, "a"), open);

    desk.app().client_settings[SETTING] = json!(false);
    wheel(&mut desk, 300.0);
    assert_eq!(height(&mut desk, "a"), open);
}

/// A conversation that fits in the window has nothing to scroll.
#[test]
fn a_short_conversation_folds_nothing() {
    let mut desk = Desk::new();
    wheel(&mut desk, 300.0);
    wheel(&mut desk, -300.0);
    desk.key(egui::Key::PageUp, NONE);
    desk.steps(3);
    assert!(!folded(&mut desk, "a"));
}

/// Whoever goes back to it finds it whole, and writes at once.
#[test]
fn it_opens_for_who_goes_back_to_it() {
    let mut desk = reading();
    let open = height(&mut desk, "a");
    let fold = |desk: &mut Desk| {
        leave(desk);
        wheel(desk, 200.0);
        assert!(folded(desk, "a"));
    };

    fold(&mut desk);
    // Beside the field, over the empty end of the line.
    let line = box_of(&mut desk, "a");
    desk.click_at(line.left_bottom() + egui::vec2(6.0, -4.0));
    desk.steps(3);
    assert_eq!(height(&mut desk, "a"), open);
    write(&mut desk, "pressed");
    assert_eq!(desk.app().composer, "pressed");
    desk.app().composer.clear();

    fold(&mut desk);
    desk.key(egui::Key::Tab, NONE);
    desk.steps(3);
    assert_eq!(height(&mut desk, "a"), open);

    // A key typed anywhere in the thread writes in it.
    fold(&mut desk);
    desk.harness.event(egui::Event::Key {
        key: egui::Key::T,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: NONE,
    });
    write(&mut desk, "typed");
    desk.steps(3);
    assert_eq!(desk.app().composer, "typed");
    assert_eq!(height(&mut desk, "a"), open);
    desk.app().composer.clear();

    fold(&mut desk);
    desk.app().composer_focus.opened();
    desk.steps(4);
    assert_eq!(height(&mut desk, "a"), open);
}

/// Nothing being written, chosen, dictated or answered is folded away.
#[test]
fn it_stays_whole_while_it_is_used() {
    type Use = (&'static str, fn(&mut App));
    let uses: [Use; 6] = [
        ("text", |app| app.composer = "a word".into()),
        ("file", |app| {
            push(&app.incoming_images.clone(), "notes.txt")
        }),
        ("menu", |app| app.open_menu = Some("model-picker".into())),
        ("prompts put aside", |app| {
            for words in ["for later", "too"] {
                app.composer = words.into();
                app.stash_shortcut();
            }
            app.stash_shortcut();
            assert!(app.stash.open);
        }),
        ("image", |app| app.composer_images.push(image())),
        // Why no message can leave takes more than a line.
        ("no agent", |app| {
            app.state.config["providers"] = json!([{"instanceId": "codex",
                "driver": crate::model::RETIRED_DRIVERS[0], "enabled": false}]);
            assert!(app.composer_block(false).is_some());
        }),
    ];
    for (name, act) in uses {
        let mut desk = reading();
        act(desk.app());
        desk.steps(2);
        wheel(&mut desk, 300.0);
        assert!(!folded(&mut desk, "a"), "{name}");
        // Nor does what begins once it is folded stay hidden.
        let mut desk = reading();
        wheel(&mut desk, 300.0);
        assert!(folded(&mut desk, "a"), "{name}");
        act(desk.app());
        desk.steps(3);
        assert!(!folded(&mut desk, "a"), "{name}");
    }
}

/// Files held over the window look for a place to fall.
#[test]
fn it_is_whole_under_the_files_that_are_held_over_it() {
    let mut desk = reading();
    let open = height(&mut desk, "a");
    wheel(&mut desk, 300.0);
    assert!(folded(&mut desk, "a"));
    let held = egui::HoveredFile::default();
    desk.harness.input_mut().hovered_files.push(held);
    desk.steps(3);
    assert_eq!(height(&mut desk, "a"), open);
    wheel(&mut desk, 300.0);
    assert_eq!(height(&mut desk, "a"), open);
}

/// What the next message is for is chosen in the composer, and shows there.
#[test]
fn research_or_an_image_chosen_keeps_it_whole() {
    let choices: [fn(&mut App); 2] = [
        |app| app.chat_mode.research = true,
        |app| app.chat_mode.image = true,
    ];
    for choose in choices {
        let mut desk = Desk::new();
        desk.app().state.config["scratchWorkspaceRoot"] = json!("/fixture/scratch");
        desk.app().state.projects[0].workspace_root = "/fixture/chats".into();
        let mut desk = reading_in(desk);
        wheel(&mut desk, 300.0);
        assert!(folded(&mut desk, "a"));
        choose(desk.app());
        desk.steps(3);
        assert!(!folded(&mut desk, "a"));
        wheel(&mut desk, 300.0);
        assert!(!folded(&mut desk, "a"));
    }
}

/// A queued message is still edited once all its words are deleted: a line that asks for a message
/// would not say so.
#[test]
fn a_queued_message_emptied_keeps_it_whole() {
    let mut desk = Desk::new();
    let run = json!({"latestRunId": "r1", "activeRunId": "r1", "status": "running"});
    list(&mut desk, merge(row("a"), run));
    let run = |id: &str, ordinal: u64, status: &str| {
        json!({"id": id, "threadId": "a", "ordinal": ordinal, "status": status,
            "userMessageId": "m2", "requestedAt": AT, "queuePosition": ordinal})
    };
    let queued = json!({"runs": [run("r1", 1, "running"), run("r2", 2, "queued")],
        "messages": [{"id": "m2", "threadId": "a", "role": "user", "createdAt": AT,
            "text": "queued", "attachments": [], "updatedAt": AT}],
        "providerSessions": [{"id": "ps", "status": "running",
            "capabilities": {"turns": {"supportsQueuedMessages": true}}}]});
    content(&mut desk, "a", merge(conversation("a", 200), queued));
    desk.steps(5);
    let ctx = desk.harness.ctx.clone();
    assert!(desk.app().edit_latest_queued(&ctx));
    assert_eq!(desk.app().composer, "queued");
    desk.app().composer.clear();
    leave(&mut desk);
    desk.steps(2);
    wheel(&mut desk, 300.0);
    assert!(!folded(&mut desk, "a"));
    desk.app().end_queued_edit(&ctx);
    leave(&mut desk);
    desk.steps(2);
    wheel(&mut desk, 300.0);
    assert!(folded(&mut desk, "a"));
}

/// The level of effort shows in the open composer alone: the first press of its key opens it, the
/// next one changes the level.
#[test]
fn the_effort_never_changes_out_of_sight() {
    let bound = |command: &str, key: &str| json!({"command": command, "shortcut": {"key": key, "altKey": true}});
    let levels = [
        json!({"id": "low", "label": "Low", "isDefault": true}),
        json!({"id": "high", "label": "High"}),
    ];
    for (used, other) in TURNS {
        for key in [egui::Key::E, egui::Key::D] {
            let mut desk = two();
            let config = &mut desk.app().state.config;
            config["keybindings"] = json!([
                bound("composer.increaseEffort", "e"),
                bound("composer.decreaseEffort", "d")
            ]);
            config["providers"][0]["models"][0]["capabilities"] = json!({"optionDescriptors": [
                {"id": "effort", "label": "Reasoning", "type": "select", "options": levels}]});
            for thread in [other, used] {
                content(&mut desk, thread, conversation(thread, 200));
                press_in(&mut desk, thread);
            }
            leave(&mut desk);
            desk.steps(3);
            let at = box_of(&mut desk, used).center_top() - egui::vec2(0.0, 200.0);
            wheel_at(&mut desk, at, 300.0);
            assert!(folded(&mut desk, used));
            desk.key(key, egui::Modifiers::ALT);
            desk.steps(3);
            assert!(!folded(&mut desk, used), "{used}");
            assert!(desk.app().composer_selection.is_empty(), "{used}");
            desk.key(key, egui::Modifiers::ALT);
            let chosen = &desk.app().composer_selection;
            assert_eq!(chosen.keys().collect::<Vec<_>>(), [used]);
            assert_eq!(chosen[used].options, Some(json!({"effort": "high"})));
        }
    }
}

/// The way back to the end of the conversation is just over the composer, folded or not, and leads
/// to it.
#[test]
fn the_way_to_the_end_opens_it() {
    let mut desk = reading();
    desk.app().client_settings[SETTING] = json!(false);
    let over = |desk: &mut Desk| {
        let texts = desk.texts();
        let pill = texts.iter().find(|(text, _)| text == "Scroll to end");
        let (_, pill) = pill.expect("the pill shows");
        box_of(desk, "a").top() - pill.bottom()
    };
    wheel(&mut desk, 300.0);
    let gap = over(&mut desk);
    desk.app().client_settings[SETTING] = json!(true);
    wheel(&mut desk, 300.0);
    assert!(folded(&mut desk, "a"));
    assert_eq!(over(&mut desk), gap);
    assert_eq!(top_of(&desk, "two line 199"), None);
    // One click, and no scroll, brings the end and the composer back.
    desk.click("Scroll to end");
    desk.steps(3);
    assert!(top_of(&desk, "two line 199").is_some());
    assert!(!folded(&mut desk, "a"));
}

fn image() -> crate::ui::attachments::ComposerImage {
    crate::ui::attachments::ComposerImage {
        id: "shot".into(),
        name: "shot.png".into(),
        mime_type: "image/png".into(),
        bytes: Default::default(),
        preview: std::sync::Arc::new(image::RgbaImage::new(2, 2)),
    }
}

/// It takes the place of the line at once, without its motion.
#[test]
fn a_question_has_the_whole_composer() {
    let mut desk = moving(0.1);
    wheel(&mut desk, 300.0);
    assert!(folded(&mut desk, "a"));
    desk.ask(name());
    assert_eq!(desk.app().timeline_view.fold.shown, 0.0);
    assert!(desk.shows("Which name?"));
    assert!(!folded(&mut desk, "a"));
    wheel(&mut desk, 300.0);
    assert!(!folded(&mut desk, "a"));
    desk.question_is("resolved");
    desk.steps(3);
    assert!(!folded(&mut desk, "a"), "the answer's composer stays");
}

/// The text under the reader's eyes stays where it is while the composer folds and opens, in the
/// middle of the conversation as near its end.
#[test]
fn what_is_read_stays_in_place() {
    for (up, line) in [(1500.0, "two line 150"), (30.0, "two line 190")] {
        let mut desk = moving(0.1);
        desk.app().client_settings[SETTING] = json!(false);
        wheel(&mut desk, up);
        let at = top_of(&desk, line).expect("the line shows");
        desk.app().client_settings[SETTING] = json!(true);
        let now = desk.harness.ctx.input(|i| i.time);
        assert!(desk.app().timeline_view.fold.scrolled(100.0, false, now));
        for _ in 0..10 {
            desk.steps(1);
            assert_eq!(top_of(&desk, line), Some(at));
        }
        assert!(folded(&mut desk, "a"));
        press_in(&mut desk, "a");
        for _ in 0..10 {
            assert_eq!(top_of(&desk, line), Some(at));
            desk.steps(1);
        }
        assert!(!folded(&mut desk, "a"));
    }
}

/// Opened in the middle of a scroll, it does not fold again under its last steps.
#[test]
fn the_end_of_a_scroll_does_not_fold_it_again() {
    let mut desk = reading();
    let fold = &mut desk.app().timeline_view.fold;
    assert!(fold.scrolled(30.0, false, 10.0));
    fold.open(10.05);
    assert!(!fold.scrolled(30.0, false, 10.1));
    assert!(!fold.scrolled(30.0, false, 10.2));
    // The next scroll folds it, however slow its steps.
    assert!(!fold.scrolled(20.0, false, 10.5));
    assert!(fold.scrolled(20.0, false, 10.6));
    fold.open(20.0);
    assert!(!fold.scrolled(20.0, false, 20.05));
    assert!(!fold.scrolled(20.0, false, 20.5), "a pause starts another");
}

/// Of two composers on screen, only that of the conversation scrolled folds.
#[test]
fn each_folds_with_its_own_conversation() {
    for (used, other) in TURNS {
        let mut desk = two();
        for thread in ["a", "s"] {
            content(&mut desk, thread, conversation(thread, 200));
        }
        leave(&mut desk);
        desk.steps(3);
        let at = box_of(&mut desk, used).center_top() - egui::vec2(0.0, 200.0);
        wheel_at(&mut desk, at, 300.0);
        assert!(folded(&mut desk, used), "{used}");
        assert!(!folded(&mut desk, other), "{other}");
        press_in(&mut desk, used);
        desk.steps(3);
        assert!(!folded(&mut desk, used), "{used}");
        assert_eq!(of(&mut desk, other, |app| app.composer.clone()), "");
    }
}

/// Folded, its field is in the middle of the line, and stops before the button.
#[test]
fn its_field_fits_in_the_line() {
    for (thread, _) in TURNS {
        let mut desk = two();
        content(&mut desk, thread, conversation(thread, 200));
        leave(&mut desk);
        desk.steps(3);
        let line = box_of(&mut desk, thread);
        wheel_at(&mut desk, line.center_top() - egui::vec2(0.0, 200.0), 300.0);
        assert!(folded(&mut desk, thread), "{thread}");
        let line = box_of(&mut desk, thread);
        let (field, buttons) = of(&mut desk, thread, |app| {
            let field = app.cite.editor_id.expect("its field");
            (field, app.timeline_view.fold.buttons)
        });
        let field = desk.harness.ctx.read_response(field).expect("it is drawn");
        let field = field.rect;
        assert!(
            (field.center().y - line.center().y).abs() < 1.0,
            "{field:?}"
        );
        assert!(buttons >= 28.0, "a button of {buttons}");
        assert!(field.right() < line.right() - 17.0 - buttons, "{field:?}");
    }
}

/// The thread opened next has its composer whole, at once and once its messages are there: it does
/// not start by the motion of the one before.
#[test]
fn another_thread_opens_with_it_whole() {
    let mut desk = moving(0.1);
    let open = height(&mut desk, "a");
    wheel(&mut desk, 300.0);
    assert!(folded(&mut desk, "a"));
    desk.app().select_thread(Some("b".into()));
    for frame in 0..10 {
        desk.steps(1);
        assert_eq!(height(&mut desk, "b"), open, "{frame}");
    }
    content(&mut desk, "b", conversation("b", 200));
    desk.steps(5);
    assert_eq!(height(&mut desk, "b"), open);
}

/// With less motion asked, it folds and opens at once.
#[test]
fn it_moves_only_where_motion_is_wanted() {
    for (mut desk, at_once) in [(moving(0.1), false), (moving(0.0), true)] {
        let now = desk.harness.ctx.input(|i| i.time);
        desk.app().timeline_view.fold.scrolled(100.0, false, now);
        desk.steps(1);
        assert_eq!(folded(&mut desk, "a"), at_once);
        desk.steps(8);
        assert!(folded(&mut desk, "a"));
    }
}
