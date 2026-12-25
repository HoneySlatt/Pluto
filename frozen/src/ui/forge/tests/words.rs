//! The words typed for a forge: the field they are typed in, and what is kept of them.

use std::time::{Duration, Instant};

use eframe::egui::{Event, Modifiers};

use super::*;
use crate::ui::forge::drafts::Drafts;
use crate::ui::forge::field::{Field, Typed};

#[derive(Default)]
struct Page {
    text: String,
    /// How often it was sent and left.
    sent: usize,
    left: usize,
    /// What the last frame gave, and how high the field was in it.
    typed: Typed,
    height: f32,
}

fn field(rows: usize, text: &str) -> Harness<'static, Page> {
    let page = Page {
        text: text.to_owned(),
        ..Page::default()
    };
    let draw = move |ui: &mut Ui, page: &mut Page| {
        if ui.ctx().cumulative_frame_nr() == 0 {
            return theme::install(ui.ctx());
        }
        let field = Field {
            id: Id::new("field"),
            name: "Words",
            hint: "Leave a comment",
            rows,
            most: 40,
        };
        let top = ui.cursor().top();
        let typed = field.show(ui, 300.0, &mut page.text);
        page.height = ui.cursor().top() - top;
        page.sent += usize::from(typed.sent);
        page.left += usize::from(typed.left);
        page.typed = typed;
    };
    let size = Vec2::new(400.0, 800.0);
    let mut harness = Harness::builder()
        .with_size(size)
        .build_ui_state(draw, page);
    harness.run_steps(4);
    harness.get_by_label("Words").focus();
    harness.run_steps(2);
    harness
}

#[test]
fn a_field_is_as_high_as_its_words_up_to_a_limit() {
    let height = |text: &str| field(3, text).state().height;
    let least = height("");
    assert!((70.0..80.0).contains(&least), "{least}");
    assert_eq!(height("One line"), least);
    assert_eq!(height("1\n2\n3"), least);
    assert_eq!(height("1\n2\n3\n4\n5"), least + 40.0);
    // Past what it takes, it scrolls; the line under it says that it is too long.
    let most = height(&"line\n".repeat(100));
    assert!((370.0..410.0).contains(&most), "{most}");
    let one = field(1, "").state().height;
    assert!((30.0..40.0).contains(&one), "{one}");
}

/// What is typed at the end of a long text is in sight.
#[test]
fn a_field_that_scrolls_follows_what_is_typed() {
    let mut harness = field(3, &"line\n".repeat(100));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::CTRL, Key::End);
    harness.run_steps(2);
    harness.event(Event::Text("here".into()));
    harness.run_steps(3);
    let cursor = harness.output().platform_output.ime.expect("a cursor");
    let bottom = cursor.cursor_rect.bottom();
    assert!((300.0..390.0).contains(&bottom), "{bottom}");
}

#[test]
fn the_keys_that_send_and_leave() {
    let mut harness = field(3, "Words");
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    assert_eq!(
        (harness.state().text.as_str(), harness.state().sent),
        ("Words\n", 0)
    );
    // A key that is held is pressed again and again, without being released.
    let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
    for sent in [1, 1, 1] {
        harness.key_down_modifiers(ctrl, Key::Enter);
        harness.run_steps(2);
        assert_eq!(harness.state().sent, sent);
    }
    harness.key_up_modifiers(ctrl, Key::Enter);
    harness.key_press_modifiers(ctrl, Key::Enter);
    harness.run_steps(2);
    let page = harness.state();
    assert_eq!((page.text.as_str(), page.sent), ("Words\n", 2));

    let mut line = field(1, "A title");
    line.key_press(Key::Enter);
    line.run_steps(2);
    assert_eq!(
        (line.state().text.as_str(), line.state().sent),
        ("A title", 1)
    );
    line.key_press(Key::Escape);
    line.run_steps(3);
    assert_eq!((line.state().sent, line.state().left), (1, 1));
}

#[test]
fn a_text_that_the_host_refuses_says_by_how_much() {
    let harness = field(3, &"a".repeat(41));
    assert!(harness.state().typed.too_long);
    harness.get_by_label("1 character over what the host takes.");
    // The forges count as a browser does: a character out of the first plane is two.
    let harness = field(3, &"🦀".repeat(21));
    harness.get_by_label("2 characters over what the host takes.");
    assert!(!field(3, &"🦀".repeat(20)).state().typed.too_long);
}

#[test]
fn words_are_kept_for_their_page_and_across_a_restart() {
    let now = Instant::now();
    let mut drafts = Drafts::default();
    let mut words = drafts.take("a");
    words.set("comment", "Not done".into());
    words.set("title", String::new());
    drafts.put("a", words, now);
    assert_eq!(drafts.take("b").get("comment"), None);
    let wait = drafts.unsaved(now).expect("to be saved");
    assert!(wait > Duration::ZERO && wait < Duration::from_secs(1));
    drafts.saved();
    assert_eq!(drafts.unsaved(now), None);

    let mut again = Drafts::read(&drafts.to_json());
    let mut words = again.take("a");
    assert_eq!(words.get("comment"), Some("Not done"));
    // A title that is being emptied is not one that nobody touched.
    assert_eq!(words.get("title"), Some(""));
    // Read and put back, nothing is to be saved.
    again.put("a", words.clone(), now);
    assert_eq!(again.unsaved(now), None);
    // What changed on the way stays; what arrived goes.
    words.sent("comment", "Something else");
    assert_eq!(words.get("comment"), Some("Not done"));
    words.sent("comment", "Not done");
    words.remove("title");
    again.put("a", words, now);
    assert_eq!(again.to_json(), json!([]));
    assert!(again.unsaved(now).is_some());
}

#[test]
fn words_that_are_saved_wrong_are_left_out() {
    for saved in [
        Value::Null,
        json!("a"),
        json!({"a": 1}),
        json!([1, {"page": 2}]),
    ] {
        assert_eq!(Drafts::read(&saved).to_json(), json!([]), "{saved}");
    }
    let saved = json!([{"page": "a", "fields": {"comment": 1, "title": "T"}},
        {"page": "b", "fields": []}, {"fields": {"title": "T"}}]);
    let kept = Drafts::read(&saved).to_json();
    assert_eq!(kept, json!([{"page": "a", "fields": {"title": "T"}}]));
}

#[test]
fn the_words_left_the_longest_ago_go_first() {
    let now = Instant::now();
    let mut drafts = Drafts::default();
    let put = |drafts: &mut Drafts, page: &str| {
        let mut words = drafts.take(page);
        let more = format!("{}.", words.get("comment").unwrap_or_default());
        words.set("comment", more);
        drafts.put(page, words, now);
    };
    for page in 0..256 {
        put(&mut drafts, &page.to_string());
    }
    put(&mut drafts, "0");
    put(&mut drafts, "one more");
    assert_eq!(drafts.take("0").get("comment"), Some(".."));
    assert_eq!(drafts.take("1").get("comment"), None);
    assert_eq!(drafts.to_json().as_array().unwrap().len(), 256);
}
