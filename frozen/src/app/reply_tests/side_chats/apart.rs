//! What each of the two composers keeps for itself, and what of theirs is saved.

use std::time::{Duration, Instant};

use super::super::side_by_side::content;
use super::two_composers::{TURNS, both_run, box_of, of, press_in, shortcuts, text_of, two, write};
use super::*;
use crate::ui::composer::SendIntent;
use crate::ui::context_menu::State as Menu;

/// What a composer keeps besides its words, written as text.
fn kept(app: &mut App) -> Vec<String> {
    let menu = |menu: Option<&Menu>| menu.map(|menu| menu.at);
    let ids = ["new".to_owned()];
    let now = Instant::now();
    vec![
        format!("contexts {:?}", app.composer_contexts),
        format!("length {:?}", app.prompt_length_error),
        format!("controls {:?}", app.composer_controls),
        format!("intent {:?}", app.send_intent),
        format!("research {}", app.chat_mode.research),
        format!("image {}", app.chat_mode.image),
        format!("queue {} {:?}", app.queue.collapsed, app.queue.drag),
        format!("implement {:?}", menu(app.plans.implement_menu.as_ref())),
        format!("branch {:?}", app.branch_picker.query),
        format!("branches {}", app.branch_picker.highlight),
        format!(
            "branch menu {:?}",
            app.branch_picker
                .menu
                .as_ref()
                .map(|(state, name)| (state.at, name.clone()))
        ),
        format!("stash {} {}", app.stash.open, app.stash.highlighted),
        // A request that comes while something is typed there waits.
        format!("typing {:?}", app.typing_guard.requests("t", &ids, now)),
    ]
}

/// One composer in the middle of everything, the other at rest: each keeps its own, whichever of
/// the two is looked at.
#[test]
fn each_composer_keeps_what_is_its_own() {
    for (busy, idle) in TURNS {
        let mut desk = two();
        let before = of(&mut desk, idle, kept);
        of(&mut desk, busy, |app| {
            let at = egui::pos2(7.0, 7.0);
            app.composer_contexts = vec![json!({"contextId": "c"})];
            app.prompt_length_error = Some("Too long.".into());
            app.composer_controls = (Some("one"), Some("two"));
            app.send_intent = Some(SendIntent::Background);
            app.chat_mode.research = true;
            app.chat_mode.image = true;
            app.queue.collapsed = !app.queue.collapsed;
            app.queue.drag = Some(("r".into(), Some(1)));
            app.plans.implement_menu = Some(Menu::new(at));
            app.branch_picker.query = "main".into();
            app.branch_picker.highlight = 3;
            app.branch_picker.menu = Some((Menu::new(at), "main".into()));
            app.stash.open = true;
            app.stash.highlighted = 2;
            app.typing_guard.requests("t", &[], Instant::now());
            app.typing_guard.focus(true);
            app.typing_guard.typed(Instant::now());
        });
        let (busy, idle) = (of(&mut desk, busy, kept), of(&mut desk, idle, kept));
        assert_eq!(idle, before);
        for (one, other) in busy.iter().zip(&idle) {
            assert_ne!(one, other);
        }
    }
}

/// The words quoted from an answer are looked for in the thread they come from, when they are
/// opened from the other's composer.
#[test]
fn a_quote_is_found_in_the_other_thread() {
    for (thread, other) in TURNS {
        let mut desk = two();
        let mut quote = crate::ui::citations::collect(&quoted()).remove(0).0;
        (quote.environment_id, quote.thread_id) = ("e".into(), other.into());
        of(&mut desk, thread, |app| app.open_citation_source(&quote));
        let sought = of(&mut desk, other, |app| {
            let target = app.cite.target.as_ref();
            target.map(|target| target.message_id.clone())
        });
        assert_eq!(sought, Some(quote.message_id));
    }
}

/// The words of either composer are written on the disk a moment after they are typed.
#[test]
fn what_is_typed_in_either_is_saved() {
    for (thread, _) in TURNS {
        let mut desk = two();
        let folder = std::env::temp_dir().join(format!("pluto-apart-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let settings = folder.join("settings.json");
        desk.app().client_settings_path = Some(settings.clone());
        desk.steps(2);
        std::thread::sleep(Duration::from_millis(900));
        desk.steps(2);
        let has = |settings: &std::path::Path| {
            let saved = crate::ui::drafts::saved(Some(settings));
            saved["drafts"].to_string().contains("half a thought")
        };
        assert!(!has(&settings));
        press_in(&mut desk, thread);
        write(&mut desk, "half a thought");
        std::thread::sleep(Duration::from_millis(900));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !has(&settings) {
            assert!(Instant::now() < deadline, "{thread} was not saved");
            desk.steps(1);
            std::thread::sleep(Duration::from_millis(5));
        }
        desk.app().client_settings_path = None;
        desk.app().file_writer.wait_idle();
        std::fs::remove_dir_all(folder).expect("the folder goes");
    }
}

/// Two servers with threads of the same name: what is written in the panel is that server's, found
/// again with it.
#[test]
fn each_server_keeps_the_panels_draft() {
    let mut desk = two();
    let go = |desk: &mut Desk, server: u16| {
        desk.app().shell_server = Some(desk.app().connect.server.clone());
        desk.app().connect.server = format!("http://127.0.0.1:{server}");
        desk.app().forget_server();
        desk.connect();
        desk.load();
        offer(desk);
        list(desk, used("s", "a"));
        desk.open("a", json!({}));
        desk.app().open_related_thread("s", None);
        desk.steps(3);
        content(desk, "s", json!({}));
        assert_eq!(
            desk.app().connect.server,
            format!("http://127.0.0.1:{server}")
        );
    };
    press_in(&mut desk, "s");
    write(&mut desk, "of the first");
    go(&mut desk, 2);
    assert_eq!(text_of(&mut desk, "s"), "");
    press_in(&mut desk, "s");
    write(&mut desk, "of the second");
    go(&mut desk, 1);
    assert_eq!(text_of(&mut desk, "s"), "of the first");
    go(&mut desk, 2);
    assert_eq!(text_of(&mut desk, "s"), "of the second");
}

/// A file dropped where nobody knows goes to the active composer, and to that one alone.
#[test]
fn a_file_dropped_anywhere_goes_to_one_composer() {
    for (thread, other) in TURNS {
        let mut desk = two();
        press_in(&mut desk, thread);
        desk.harness.event(egui::Event::PointerGone);
        desk.steps(1);
        let file = std::sync::Arc::new(super::two_composers::Dropped("Cargo.toml".into()));
        desk.harness.input_mut().dropped_files.push(file);
        desk.steps(1);
        desk.harness.input_mut().dropped_files.clear();
        let files = |desk: &mut Desk, thread: &str| {
            of(desk, thread, |app| {
                let reading = crate::ui::attachments::expected(&app.incoming_images);
                (reading, app.composer_files.len())
            })
        };
        for _ in 0..200 {
            if files(&mut desk, thread) == (false, 1) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            desk.steps(1);
        }
        assert_eq!(files(&mut desk, thread), (false, 1));
        assert_eq!(files(&mut desk, other), (false, 0));
    }
}

fn enter(pressed: bool, repeat: bool) -> egui::Event {
    egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed,
        repeat,
        modifiers: NONE,
    }
}

/// The Enter that made a thread the active one, pressed in that very frame and still held, sends
/// nothing of what it holds; the next one does.
#[test]
fn a_held_enter_sends_nothing_in_either() {
    for (thread, other) in TURNS {
        let mut desk = two();
        of(&mut desk, thread, |app| app.composer = "draft".into());
        press_in(&mut desk, other);
        if thread == "s" {
            desk.app().write_in_panel("s");
        } else {
            desk.app().select_thread(Some("a".into()));
        }
        desk.harness.event(enter(true, false));
        desk.steps(1);
        for _ in 0..4 {
            desk.harness.event(enter(true, true));
            desk.steps(1);
        }
        assert_eq!(desk.commands(), [] as [Value; 0], "{thread}");
        assert_eq!(text_of(&mut desk, thread), "draft");
        desk.harness.event(enter(false, false));
        desk.steps(1);
        desk.key(egui::Key::Enter, NONE);
        let sent = command(&mut desk);
        assert_eq!(sent["threadId"], thread);
        assert_eq!(sent["text"], "draft");
        write(&mut desk, "k");
        assert_eq!(text_of(&mut desk, thread), "k");
    }
}

/// "Add to chat" while a queued message is edited in the main composer: the side chat goes with the
/// next message, and not in the one that waits.
#[test]
fn add_to_chat_leaves_a_queued_message_alone() {
    let mut desk = both_run();
    shortcuts(&mut desk, &[("thread.editQueuedMessage", "e")]);
    press_in(&mut desk, "a");
    write(&mut desk, "see ");
    desk.key(egui::Key::E, egui::Modifiers::ALT);
    assert_eq!(text_of(&mut desk, "a"), "queued in a");
    desk.click("Add to chat");
    assert_eq!(text_of(&mut desk, "a"), "queued in a");
    let contexts = |desk: &mut Desk| of(desk, "a", |app| app.composer_contexts.clone());
    assert_eq!(contexts(&mut desk), [] as [Value; 0]);
    let ctx = desk.harness.ctx.clone();
    of(&mut desk, "a", |app| app.end_queued_edit(&ctx));
    desk.steps(2);
    let text = text_of(&mut desk, "a");
    assert!(text.starts_with("see [") && text.len() > 6, "{text:?}");
    assert_eq!(contexts(&mut desk)[0]["threadId"], "s");
    assert!(box_of(&mut desk, "a").width() > 0.0);
}
