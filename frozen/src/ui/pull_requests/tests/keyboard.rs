//! A pull request read with the keyboard alone.

use super::fake::*;
use super::*;
use eframe::egui::{self, Event, Key, Modifiers, Pos2, Vec2};

const SIZE: Vec2 = Vec2::new(1440.0, 900.0);

fn paragraphs(count: usize) -> String {
    (0..count).map(|n| format!("Paragraph {n}.\n\n")).collect()
}

fn with_body(body: String, size: Vec2) -> Forge {
    let mut forge = Forge::new(Kind::GitHub, size);
    let (detail, _) = forge.held.get_mut(&12).unwrap();
    detail["body"] = json!(body);
    forge
}

/// The paragraphs in sight below the bar of the page, each with where it is.
fn in_sight(forge: &Forge) -> Vec<(usize, f32)> {
    let height = forge.client.harness.ctx.content_rect().height();
    let texts = forge.client.texts();
    let bar = texts.iter().find(|(text, _)| text == "Timeline");
    let bar = bar.expect("the bar").1.bottom() + 10.0;
    let paragraph = |(text, at): (String, egui::Rect)| {
        let number = text.strip_prefix("Paragraph ")?.strip_suffix('.')?;
        let seen = at.top() > bar && at.bottom() < height;
        seen.then(|| (number.parse().expect("a number"), at.top()))
    };
    texts.into_iter().filter_map(paragraph).collect()
}

fn first(forge: &Forge) -> usize {
    in_sight(forge)[0].0
}

/// Where a paragraph is that stays in sight.
fn place(forge: &Forge, wanted: usize) -> f32 {
    let seen = in_sight(forge);
    let found = seen.iter().find(|(number, _)| *number == wanted);
    found.unwrap_or_else(|| panic!("{wanted} in {seen:?}")).1
}

/// The key and what it writes come in one frame.
fn press_space(forge: &mut Forge, modifiers: Modifiers) {
    let key = |pressed| Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    let events = &mut forge.client.harness.input_mut().events;
    events.extend([key(true), Event::Text(" ".into())]);
    forge.client.steps(1);
    forge.client.harness.input_mut().events.push(key(false));
    forge.client.steps(3);
}

/// The last comment is right above the bottom of the page.
fn at_the_end(forge: &Forge) {
    let texts = forge.client.texts();
    let last = texts.iter().filter(|(text, _)| text == "A word about 12");
    let last = last.map(|(_, at)| at.bottom()).next();
    let bottom = forge.client.harness.ctx.content_rect().bottom();
    assert!(
        last.is_some_and(|last| last < bottom && last > bottom - 90.0),
        "{last:?}"
    );
}

/// Each of the keys, from wherever the page is.
fn scrolls(forge: &mut Forge) {
    // No line is skipped: the first is one that was in sight, in part at least.
    let last = in_sight(forge).pop().expect("a paragraph").0;
    forge.client.press(Key::PageDown);
    let down = first(forge);
    assert!((6..=last + 1).contains(&down), "{down} after {last}");
    forge.client.press(Key::PageDown);
    let further = first(forge);
    assert!(further > down + 5, "{further} after {down}");
    forge.client.press(Key::PageUp);
    assert_eq!(first(forge), down);
    press_space(forge, Modifiers::NONE);
    assert_eq!(first(forge), further);
    press_space(forge, Modifiers::SHIFT);
    assert_eq!(first(forge), down);
    let (seen, before) = in_sight(forge)[5];
    forge.client.press(Key::ArrowDown);
    forge.client.press(Key::ArrowDown);
    assert_eq!(place(forge, seen), before - 80.0);
    forge.client.press(Key::ArrowUp);
    assert_eq!(place(forge, seen), before - 40.0);
    // To the very end, whose place is not known before what is there was drawn.
    forge.client.press(Key::End);
    forge.client.steps(6);
    let seen = in_sight(forge);
    assert_eq!(seen.last().map(|(number, _)| *number), Some(299));
    at_the_end(forge);
    forge.client.press(Key::Home);
    assert_eq!(first(forge), 0);
    assert!(forge.app().composer.is_empty());
}

#[test]
fn the_keys_of_a_page_scroll_the_one_that_is_read() {
    // Beside the chat, once it is pressed.
    let mut forge = with_body(paragraphs(300), SIZE);
    forge.open(12);
    forge.client.click("Paragraph 5.");
    scrolls(&mut forge);
    // A control of it has the keyboard, which it keeps, and Space is its own.
    forge.reach("Summary");
    forge.client.press(Key::PageDown);
    assert!(first(&forge) > 5);
    forge.client.press(Key::ArrowDown);
    forge.client.press(Key::ArrowUp);
    assert_eq!(forge.focused(), "Summary");
    forge.client.press(Key::Home);
    forge.reach("Description");
    press_space(&mut forge, Modifiers::NONE);
    assert_eq!(in_sight(&forge), [], "it is folded");

    // Over the chat, or beside the list, nothing else is read.
    let mut forge = with_body(paragraphs(300), SIZE);
    forge.open(12);
    forge.app().panel_mut().unwrap().maximized = true;
    forge.client.steps(3);
    scrolls(&mut forge);
    let mut forge = with_body(paragraphs(300), SIZE);
    forge.app().open_pull_requests();
    forge.client.steps(3);
    forge.serve();
    forge.client.click_named("#12 Turn the mill 12, Open");
    forge.serve();
    forge
        .client
        .harness
        .ctx
        .memory_mut(|memory| memory.stop_text_input());
    scrolls(&mut forge);
}

/// Its last part is higher than was thought, which shows once it is there.
#[test]
fn the_end_is_reached_whatever_is_not_known_of_it() {
    let wide = format!("{}\n\n", "W".repeat(1_500));
    let mut forge = with_body(paragraphs(300) + &wide.repeat(8), SIZE);
    let (_, activity) = forge.held.get_mut(&12).unwrap();
    activity["comments"][1]["body"] = json!("Another word");
    forge.open(12);
    forge.client.click("Paragraph 5.");
    forge.client.press(Key::End);
    forge.client.steps(10);
    at_the_end(&forge);
}

/// Whoever else has the keyboard keeps its keys, and none of them does two things.
#[test]
fn the_page_takes_no_key_that_is_not_its_own() {
    let mut forge = with_body(paragraphs(300), SIZE);
    forge.open(12);
    let stays = |forge: &mut Forge, why: &str| {
        for key in [Key::PageDown, Key::End, Key::ArrowDown] {
            forge.client.press(key);
            assert_eq!(first(forge), 0, "{why}: {key:?}");
        }
    };
    // The composer had it since the thread opened.
    stays(&mut forge, "the composer");
    press_space(&mut forge, Modifiers::NONE);
    assert_eq!((first(&forge), forge.app().composer.as_str()), (0, " "));
    // Nothing has it, and the chat was pressed last.
    forge.client.click("Paragraph 5.");
    forge.client.click_at(Pos2::new(560.0, 300.0));
    stays(&mut forge, "the chat");
    // Its own menu goes through its items.
    forge.client.click("Paragraph 5.");
    forge.client.click_named("Pull request actions");
    stays(&mut forge, "a menu");
    forge.client.press(Key::Escape);
    forge.app().palette.open = true;
    forge.client.steps(2);
    stays(&mut forge, "the palette");
    forge.app().palette.open = false;
    forge.client.steps(3);
    // A chord is a command's.
    forge.client.click("Paragraph 5.");
    let harness = &mut forge.client.harness;
    harness.key_press_modifiers(Modifiers::ALT, Key::ArrowDown);
    harness.key_press_modifiers(Modifiers::SHIFT, Key::PageDown);
    forge.client.steps(3);
    assert_eq!(first(&forge), 0);
    forge.client.press(Key::PageDown);
    assert!(first(&forge) > 5);
    // Another tab in its place, whose keys these are not.
    forge.app().panel_mut().unwrap().open = false;
    forge.client.steps(3);
    forge.client.press(Key::PageDown);
    forge.app().panel_mut().unwrap().open = true;
    forge.client.steps(3);
    assert!(first(&forge) > 5);
    forge.client.press(Key::Home);
    assert!(first(&forge) > 5, "it was not pressed since it came back");
    // In a narrow window it is over the chat, and the sheet of the threads over it.
    let mut forge = with_body(paragraphs(300), Vec2::new(600.0, 900.0));
    forge.open(12);
    forge.client.click("Paragraph 5.");
    forge.app().sidebar_sheet_open = true;
    forge.client.steps(3);
    forge.client.press(Key::End);
    forge.app().sidebar_sheet_open = false;
    forge.client.steps(3);
    assert_eq!(first(&forge), 0, "the sheet");
    forge.client.press(Key::PageDown);
    assert!(first(&forge) > 5);
}

/// The arrows are the threads' while one of their rows has the keyboard, and the page's again once
/// the list let go of it.
#[test]
fn the_list_of_the_threads_and_the_page_share_the_arrows() {
    let mut forge = with_body(paragraphs(300), SIZE);
    forge.open(12);
    forge.client.click("Paragraph 5.");
    forge.reach("Another thread, Engine");
    forge.client.press(Key::ArrowDown);
    assert_eq!(forge.focused(), "Mend the mill, Engine");
    forge.client.press(Key::ArrowUp);
    assert_eq!(forge.focused(), "Another thread, Engine");
    let still = place(&forge, 8);
    forge.client.press(Key::Escape);
    assert_eq!(forge.focused(), "");
    forge.client.press(Key::ArrowDown);
    assert_eq!(forge.focused(), "", "no row takes it back");
    assert_eq!(place(&forge, 8), still - 40.0);
}

#[test]
fn tab_reaches_a_link_far_in_a_long_text() {
    let link = "[far](https://far.example/)\n\n";
    let long = paragraphs(250) + link + &paragraphs(50);
    let mut forge = with_body(long.clone(), SIZE);
    forge.open(12);
    forge.reach("far (far.example)");
    forge.client.press(Key::Enter);
    assert_eq!(forge.browsed(), ["https://far.example/"]);
    // What is under it is reached too, by going on, and it by going back.
    forge.client.press(Key::Tab);
    assert_eq!(forge.focused(), "Checks");
    forge
        .client
        .harness
        .key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    forge.client.steps(8);
    assert_eq!(forge.focused(), "far (far.example)");
    forge.client.ring();

    // In a long comment, which is cut: it opens.
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    let (_, activity) = forge.held.get_mut(&12).unwrap();
    activity["comments"][1]["body"] = json!(long);
    forge.open(12);
    forge.reach("far (far.example)");
    assert!(forge.shows("Show less") || forge.mentions("Paragraph 249."));
}

/// A question about what is read from a page over the chat has no field to go to.
#[test]
fn a_context_added_from_over_the_chat_leaves_the_keyboard_alone() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    forge.app().panel_mut().unwrap().maximized = true;
    forge.client.steps(3);
    let ctx = forge.client.harness.ctx.clone();
    let record = json!({"kind": "thread", "contextId": "c", "label": "Other"});
    forge.app().add_composer_context(&ctx, record);
    forge.client.steps(3);
    assert_eq!(forge.app().composer_contexts.len(), 1);
    assert!(forge.app().composer.contains("Other"));
}
