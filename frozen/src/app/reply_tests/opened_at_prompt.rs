//! With "Open threads at your last message", a thread opens with it at the top and the answer
//! below. It stays there while the answer grows, until the reader goes elsewhere, and what is
//! already open never moves.

use super::side_by_side::content;
use super::side_chats::two_composers::{TURNS, box_of, of, two};
use super::subagents_page::{merge, rests};
use super::*;
use crate::ui::timeline_view::TimelineView;

const SETTING: &str = "openThreadsAtLastUserMessage";

pub(super) fn item(thread: &str, id: &str, kind: &str, ordinal: u64, text: &str) -> Value {
    json!({"id": id, "messageId": id, "threadId": thread, "type": kind, "ordinal": ordinal,
        "status": "completed", "text": text, "startedAt": AT, "updatedAt": AT})
}

fn answer(thread: &str, id: &str, ordinal: u64, lines: usize) -> Value {
    let text: String = (0..lines).map(|n| format!("{id} line {n}\n\n")).collect();
    item(thread, id, "assistant_message", ordinal, &text)
}

/// The projection of `thread` with these items.
pub(super) fn showing(thread: &str, items: Vec<Value>) -> Value {
    let shown = items.into_iter().enumerate().map(|(position, item)| {
        json!({"position": position, "visibility": "local", "sourceThreadId": thread,
            "sourceItemId": item["id"], "item": item})
    });
    json!({"visibleTurnItems": shown.collect::<Vec<_>>()})
}

/// Two prompts of `thread`, the last answered by `lines` lines.
pub(super) fn conversation(thread: &str, lines: usize) -> Value {
    let items = vec![
        item(
            thread,
            "p1",
            "user_message",
            1,
            &format!("first of {thread}"),
        ),
        answer(thread, "one", 2, 120),
        item(
            thread,
            "p2",
            "user_message",
            3,
            &format!("last of {thread}"),
        ),
        answer(thread, "two", 4, lines),
    ];
    showing(thread, items)
}

/// Where the text is seen in the window. Rows just out of it are drawn too.
pub(super) fn top_of(desk: &Desk, wanted: &str) -> Option<i32> {
    let texts = desk.texts();
    let tops = texts.iter().filter(|(text, _)| text == wanted);
    let mut tops = tops.map(|(_, rect)| rect.top().round() as i32);
    tops.find(|top| (0..900).contains(top))
}

pub(super) fn offset(desk: &mut Desk, thread: &str) -> f32 {
    of(desk, thread, |app| app.timeline_view.offset)
}

fn follows(desk: &mut Desk, thread: &str) -> bool {
    of(desk, thread, |app| app.timeline_view.follow)
}

/// The window on `b`, with the setting on, then on `a`, of which nothing came yet.
fn opening() -> Desk {
    let mut desk = Desk::new();
    desk.app().client_settings[SETTING] = json!(true);
    desk.select("b");
    desk.select("a");
    desk
}

pub(super) fn wheel(desk: &mut Desk, by: f32) {
    wheel_at(desk, egui::pos2(800.0, 300.0), by);
}

pub(super) fn wheel_at(desk: &mut Desk, at: egui::Pos2, by: f32) {
    desk.harness.event(egui::Event::PointerMoved(at));
    desk.steps(1);
    desk.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, by),
        phase: egui::TouchPhase::Move,
        modifiers: NONE,
    });
    desk.steps(20);
}

/// By T3's default a thread opens at its end.
#[test]
fn a_thread_opens_at_its_end_unless_asked() {
    let mut desk = Desk::new();
    assert_eq!(desk.app().client_setting(SETTING), false);
    content(&mut desk, "a", conversation("a", 200));
    desk.steps(5);
    assert!(follows(&mut desk, "a"));
    assert_eq!(top_of(&desk, "last of a"), None);
    assert!(top_of(&desk, "two line 199").is_some());
}

/// The last message is at the top, under the bar, whatever the rows' heights turn out to be. Growing,
/// the answer leaves it there.
#[test]
fn a_thread_opens_at_the_last_message() {
    let mut desk = opening();
    content(&mut desk, "a", conversation("a", 200));
    desk.steps(5);
    let at = top_of(&desk, "last of a").expect("the message shows");
    assert!((50..90).contains(&at), "{at}");
    assert!(top_of(&desk, "two line 0").is_some() && top_of(&desk, "two line 199").is_none());
    assert_eq!(top_of(&desk, "first of a"), None);
    assert!(!follows(&mut desk, "a"));

    desk.update("turn-item.updated", answer("a", "two", 4, 260));
    desk.update("turn-item.updated", answer("a", "one", 2, 90));
    desk.steps(5);
    assert_eq!(top_of(&desk, "last of a"), Some(at));
    // At rest, nothing is drawn again.
    assert!(rests(&mut desk) > std::time::Duration::from_secs(1));
}

/// A short answer leaves the thread at its end. It grows under the message, which goes up until it
/// is at the top and no further.
#[test]
fn a_short_answer_grows_under_the_message() {
    let mut desk = opening();
    content(&mut desk, "a", conversation("a", 2));
    desk.steps(5);
    let low = top_of(&desk, "last of a").expect("the message shows");
    assert!(low > 200, "{low}");
    let mut tops = Vec::new();
    for lines in [8, 40, 120] {
        desk.update("turn-item.updated", answer("a", "two", 4, lines));
        desk.steps(5);
        tops.push(top_of(&desk, "last of a").expect("the message shows"));
    }
    assert!(tops[0] < low, "{low} {tops:?}");
    assert!((50..90).contains(&tops[1]), "{tops:?}");
    assert_eq!(tops[2], tops[1]);
}

/// Once the reader scrolled, the view is theirs: the answer that they read grows under what they
/// read, and at the end it is followed again.
#[test]
fn a_scroll_takes_the_view_over() {
    let mut desk = opening();
    content(&mut desk, "a", conversation("a", 200));
    desk.steps(5);
    wheel(&mut desk, -300.0);
    let read = offset(&mut desk, "a");
    assert_eq!(top_of(&desk, "last of a"), None);
    desk.update("turn-item.updated", answer("a", "two", 4, 260));
    desk.steps(5);
    assert_eq!(offset(&mut desk, "a"), read);

    desk.click("Scroll to end");
    desk.steps(5);
    assert!(follows(&mut desk, "a"));
    desk.update("turn-item.updated", answer("a", "two", 4, 300));
    desk.steps(5);
    assert!(top_of(&desk, "two line 299").is_some());
}

/// A search goes to what it found, and stays there.
#[test]
fn a_search_takes_the_view_over() {
    let mut desk = opening();
    content(&mut desk, "a", conversation("a", 200));
    desk.steps(5);
    assert!(top_of(&desk, "last of a").is_some());
    assert_eq!(top_of(&desk, "one line 5"), None);
    desk.sent();
    desk.app().open_thread_find();
    desk.app().find.query = "line 5".into();
    desk.steps(3);
    let asked = desk.requests().into_iter();
    let mut asked = asked.filter(|(_, method, _)| *method == "orchestration.searchThread");
    let (key, _, _) = asked.next().expect("a search");
    let found = json!({"entryId": "one", "runId": null, "occurrence": 0});
    let result = json!({"snapshotSequence": 1, "totalMatches": 1, "activeIndex": 0,
        "match": found, "navigation": []});
    desk.receive(Event::Data(Route::Rpc(key), result));
    desk.steps(10);
    assert!(top_of(&desk, "one line 5").is_some());
    let place = offset(&mut desk, "a");
    desk.update("turn-item.updated", answer("a", "two", 4, 260));
    desk.steps(5);
    assert_eq!(offset(&mut desk, "a"), place);
}

/// The strip beside the conversation goes to another prompt.
#[test]
fn a_click_on_the_strip_takes_the_view_over() {
    let mut desk = opening();
    content(&mut desk, "a", conversation("a", 200));
    desk.steps(5);
    assert_eq!(top_of(&desk, "first of a"), None);
    let composer = box_of(&mut desk, "a");
    let left = 2.0 * composer.center().x - 1440.0;
    let middle = 900.0 - desk.app().timeline_view.viewport / 2.0;
    // Its marks are 8 points apart, the first prompt's above.
    desk.click_at(egui::pos2(left + 30.0, middle - 5.0));
    desk.steps(5);
    let at = top_of(&desk, "first of a").expect("the first prompt shows");
    assert!((50..120).contains(&at), "{at}");
}

/// Unfolding the work of a turn above the message leaves the line pressed under the pointer.
#[test]
fn a_fold_opened_above_the_message_stays_under_the_pointer() {
    let mut desk = opening();
    let work = (0..12).map(|n| {
        json!({"id": format!("w{n}"), "threadId": "a", "type": "command_execution", "runId": "r",
            "ordinal": 2, "status": "completed", "startedAt": AT, "completedAt": AT,
            "updatedAt": AT, "input": format!("make {n}")})
    });
    let in_run = |id: &str, kind: &str, ordinal: u64, text: &str| {
        let fields = json!({"runId": "r", "completedAt": AT, "inputIntent": "turn_start"});
        merge(item("a", id, kind, ordinal, text), fields)
    };
    let mut items = vec![in_run("p1", "user_message", 1, "first of a")];
    items.extend(work);
    items.push(in_run("one", "assistant_message", 3, "Done."));
    items.push(item("a", "p2", "user_message", 4, "last of a"));
    items.push(answer("a", "two", 5, 9));
    content(&mut desk, "a", showing("a", items));
    desk.steps(5);
    let fold = |desk: &Desk| {
        let texts = desk.texts();
        let fold = texts
            .iter()
            .find(|(text, _)| text.starts_with("Worked for"));
        fold.expect("the fold shows").1
    };
    let at = fold(&desk);
    assert!(
        top_of(&desk, "last of a").is_some_and(|top| top > 200),
        "not at the top yet"
    );
    desk.click_at(at.center());
    desk.steps(5);
    assert!(desk.shows("Ran 12 commands"));
    assert_eq!(fold(&desk), at);
}

/// Turned on, or its thread sent again, while someone reads: nothing moves. In the panel as in the
/// main view.
#[test]
fn what_is_open_does_not_move() {
    for (thread, _) in TURNS {
        let mut desk = two();
        content(&mut desk, thread, conversation(thread, 200));
        desk.steps(5);
        assert!(follows(&mut desk, thread));
        let read = offset(&mut desk, thread);
        desk.app().client_settings[SETTING] = json!(true);
        desk.steps(3);
        content(&mut desk, thread, conversation(thread, 200));
        desk.steps(5);
        assert_eq!(offset(&mut desk, thread), read);
        assert!(follows(&mut desk, thread));
    }
}

/// Each of the two threads on screen opens at its own.
#[test]
fn a_side_chat_opens_at_its_own_message() {
    let mut desk = two();
    desk.app().client_settings[SETTING] = json!(true);
    for thread in ["a", "s"] {
        of(&mut desk, thread, |app| {
            app.timeline_view = TimelineView::default();
        });
    }
    desk.steps(1);
    for thread in ["a", "s"] {
        content(&mut desk, thread, conversation(thread, 200));
    }
    desk.steps(5);
    let main = top_of(&desk, "last of a").expect("the message shows");
    let beside = top_of(&desk, "last of s").expect("the message shows");
    assert!((50..90).contains(&main), "{main}");
    assert!((50..150).contains(&beside), "{beside}");
}

/// Without a message of the user's among its rows, a thread opens at its end like any other.
#[test]
fn a_thread_without_one_opens_at_its_end() {
    let mut desk = opening();
    let items = vec![answer("a", "one", 1, 200)];
    content(&mut desk, "a", showing("a", items));
    desk.steps(5);
    assert!(follows(&mut desk, "a"));
    assert!(top_of(&desk, "one line 199").is_some());
}

/// What is sent from a thread shows, as it does at the end of any other.
#[test]
fn a_message_sent_from_there_shows() {
    let mut desk = opening();
    content(&mut desk, "a", conversation("a", 200));
    desk.steps(5);
    desk.send("and now this");
    let sent = item("a", "p3", "user_message", 5, "and now this");
    desk.update("turn-item.updated", sent);
    desk.steps(5);
    assert!(desk.shows("and now this"));
    assert!(follows(&mut desk, "a"));
}
