//! A paste too large to be searched for keys at once: out of the text while a thread searches it,
//! and never let in unsearched.

use std::sync::Arc;

use super::*;

const TOO_LARGE: &str = "Pasted text is too large to attach";

/// Lines without a key, too many to be searched at once.
pub(super) fn lines() -> String {
    "a line of a log\n".repeat(40_000)
}

/// Pastes `text` in the field of `thread`, and holds back what its search finds until `meanwhile`
/// is done.
fn paste_and(desk: &mut Desk, thread: &str, text: &str, meanwhile: impl FnOnce(&mut Desk)) {
    press_in(desk, thread);
    let searched = desk.app().pasted_keys.searched();
    let held = searched.lock().expect("what was searched");
    paste(desk, text);
    assert_eq!(desk.app().pasted_keys.searching(), 1);
    assert_eq!(names(desk), [] as [&str; 0]);
    meanwhile(desk);
    drop(held);
    // Those that hold it: this function, the app, and the thread until it is done.
    for _ in 0..2_000 {
        if Arc::strong_count(&searched) == 2 {
            desk.steps(3);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the search never ended");
}

fn files(app: &App) -> Vec<Vec<u8>> {
    let files = app.composer_files.iter().map(|file| match &file.source {
        FileSource::Pasted(bytes) => bytes.to_vec(),
        _ => panic!("{} was not pasted", file.name),
    });
    files.collect()
}

/// Its keys wait above the text and its other lines make a file, as those of a smaller one; no
/// message leaves before.
#[test]
fn a_large_paste_is_searched_beside_the_text() {
    for (thread, _) in TURNS {
        let mut desk = desk();
        press_in(&mut desk, thread);
        write(&mut desk, "see this");
        let text = format!("{0}MINE={1}\n{0}{2}", lines(), google(0), github(0));
        paste_and(&mut desk, thread, &text, |desk| {
            assert_eq!(text_of(desk, thread), "see this");
            assert!(of(desk, thread, |app| files(app)).is_empty());
            desk.key(ENTER, NONE);
            assert!(desk.shows("Wait for the attachments to be read."));
            assert_eq!(desk.commands_of("message.dispatch"), [] as [Value; 0]);
            assert_eq!(text_of(desk, thread), "see this");
            is_out_of_sight(desk, &google(0));
        });
        assert_eq!(names(&mut desk), ["MINE", "GITHUB_TOKEN"]);
        assert!(desk.shows("MINE") && desk.shows("Large paste attached as pasted-text.txt"));
        assert_eq!(text_of(&mut desk, thread), "see this");
        let [file] = &of(&mut desk, thread, |app| files(app))[..] else {
            panic!("not one file");
        };
        assert!(*file == lines().repeat(2).into_bytes());
        for key in [google(0), github(0)] {
            is_out_of_sight(&mut desk, &key);
        }
    }
}

/// Without a key, it goes whole, and nothing more is said of it.
#[test]
fn a_large_paste_without_a_key_makes_a_file() {
    let mut desk = desk();
    paste_and(&mut desk, "a", &lines(), |_| {});
    assert_eq!(names(&mut desk), [] as [&str; 0]);
    assert!(files(desk.app()) == [lines().into_bytes()]);
    assert_eq!(
        desk.app().toasts.titles(),
        ["Large paste attached as pasted-text.txt"]
    );
}

/// A server that keeps no pasted key gets it as it came, at once, also while an agent waits for a
/// secret: one is a key alone.
#[test]
fn a_large_paste_is_searched_for_a_server_that_keeps_keys_alone() {
    for waits in [false, true] {
        let mut desk = two();
        if waits {
            asked::ask_secret(&mut desk, "secret", 9, json!({}));
            desk.steps(3);
        }
        let text = format!("{}{}", lines(), google(0));
        paste_in(&mut desk, "a", &text);
        assert_eq!(desk.app().pasted_keys.searching(), 0);
        assert!(files(desk.app()) == [text.into_bytes()]);
    }
}

/// Another thread was opened meanwhile, or the message or the question it was pasted in is no more.
#[test]
fn what_a_large_paste_held_stays_where_it_was_pasted() {
    let text = format!("{}{}", lines(), google(0));
    let holds = |desk: &mut Desk| (names(desk).len(), desk.shows("GOOGLE_API_KEY"));

    let mut desk = desk();
    paste_and(&mut desk, "a", &text, |desk| desk.select("b"));
    assert_eq!(holds(&mut desk), (1, false));
    assert_eq!(files(desk.app()).len(), 0);
    desk.select("a");
    assert_eq!(holds(&mut desk), (1, true));
    assert!(files(desk.app()) == [lines().into_bytes()]);

    let mut desk = self::desk();
    let environment = &mut desk.app().state.config["environment"];
    environment["capabilities"]["questionAttachments"] = json!(true);
    desk.ask(name());
    paste_and(&mut desk, "a", &text, |desk| {
        desk.question_is("expired");
        desk.steps(3);
    });
    assert_eq!(holds(&mut desk), (1, true));
    assert!(files(desk.app()) == [lines().into_bytes()]);

    let mut desk = both_run();
    keeps_keys(&mut desk);
    let ctx = desk.harness.ctx.clone();
    assert!(desk.app().edit_latest_queued(&ctx));
    desk.steps(3);
    paste_and(&mut desk, "a", &text, |desk| {
        assert!(desk.app().close_queued_edit());
        desk.steps(3);
    });
    assert_eq!(holds(&mut desk), (1, true));
    assert_eq!(files(desk.app()).len(), 1);
}

/// Its composer went meanwhile: nothing of it comes back.
#[test]
fn a_large_paste_goes_with_its_composer() {
    let text = format!("{}{}", lines(), google(0));
    let mut desk = desk();
    paste_and(&mut desk, "s", &text, |desk| {
        unlist(desk, "s");
        desk.steps(3);
        assert_eq!(desk.app().pasted_keys.searching(), 0);
    });
    assert_eq!(names(&mut desk), [] as [&str; 0]);
    assert_eq!(files(desk.app()).len(), 0);
    assert_eq!(desk.app().toasts.titles(), [] as [&str; 0]);
    let searched = desk.app().pasted_keys.searched();
    let kept = searched.lock().expect("what was searched").len();
    assert_eq!(kept, 0, "its keys are still in memory");
}

#[test]
fn a_large_paste_of_too_many_keys_is_refused_whole() {
    let mut desk = desk();
    let keys: String = (0..101)
        .map(|n| format!("KEY_{n}={}\n", google(n % 30)))
        .collect();
    paste_and(&mut desk, "a", &format!("{}{keys}", lines()), |_| {});
    assert!(desk.shows("Too many keys, so nothing was pasted"));
    assert_eq!(names(&mut desk), [] as [&str; 0]);
    assert_eq!(files(desk.app()).len(), 0);
}

/// Larger than any message, it can only be a file: where none can go, and past what a file holds,
/// nothing of it is let in.
#[test]
fn a_large_paste_that_no_file_can_hold_is_refused() {
    let text = format!("{}{}", lines(), google(0));
    let mut desk = desk();
    ask_in(&mut desk, "a", &name());
    let mut state = question("pending");
    state["id"] = json!("r-a");
    state["responseCapability"] = json!({"type": "not_resumable"});
    desk.update_of("a", "runtime-request.updated", state);
    paste_in(&mut desk, "a", &text);
    assert!(desk.shows(TOO_LARGE));
    assert!(desk.shows("This question cannot accept attachments."));
    assert_eq!(desk.app().pasted_keys.searching(), 0);
    assert_eq!(text_of(&mut desk, "a"), "");

    let mut desk = self::desk();
    let text = format!("{}{}", "\n".repeat(50 * 1024 * 1024), google(0));
    paste_in(&mut desk, "a", &text);
    assert!(desk.shows(TOO_LARGE));
    assert!(desk.shows("'pasted-text.txt' is too large to attach (50 MB at most)."));
    assert_eq!(desk.app().pasted_keys.searching(), 0);
    assert_eq!(names(&mut desk), [] as [&str; 0]);
    assert_eq!(files(desk.app()).len(), 0);
    assert_eq!(text_of(&mut desk, "a"), "");
}
