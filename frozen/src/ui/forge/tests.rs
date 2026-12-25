//! The parts that the pages of a forge share, drawn on a page of their own.

use eframe::egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use pluto_core::forge::Comment;
use serde_json::{Value, json};

use super::testing::{picture, site};
use super::*;

mod words;

struct Sheet {
    origin: Origin,
    folds: Folds,
    listing: Listing,
    /// What the parts drawn asked, over the frames.
    opened: Vec<String>,
    clicks: Vec<String>,
}

/// A page at `address` that `draw` fills.
fn sheet<D>(provider: &str, address: &str, draw: D) -> Harness<'static, Sheet>
where
    D: Fn(&mut Ui, &mut Reader<'_>, &mut Folds, &mut Listing, &mut Vec<String>) + 'static,
{
    let page = Sheet {
        origin: Origin::new(provider, address),
        folds: Folds::default(),
        listing: Listing::default(),
        opened: Vec::new(),
        clicks: Vec::new(),
    };
    let mut highlighter = None;
    let mut harness = Harness::builder()
        .with_size(Vec2::new(480.0, 800.0))
        .build_ui_state(
            move |ui, page: &mut Sheet| {
                let ctx = ui.ctx().clone();
                let highlighter = highlighter.get_or_insert_with(|| {
                    theme::install(&ctx);
                    ctx.add_plugin(widgets::CopyCleanup::default());
                    Highlighter::new(ctx.clone())
                });
                if ctx.cumulative_frame_nr() == 0 {
                    return;
                }
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let mut reader = Reader {
                    highlighter,
                    origin: &page.origin,
                    now: "2026-12-02T12:00:00Z".parse().unwrap(),
                    reacts: None,
                    wishes: Vec::new(),
                };
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        crate::ui::settings_parts::follow_keyboard(ui, ui.clip_rect(), |ui| {
                            let (folds, listing) = (&mut page.folds, &mut page.listing);
                            draw(ui, &mut reader, folds, listing, &mut page.clicks);
                        });
                    });
                for wish in reader.wishes {
                    if let Wish::Open(address) = wish {
                        page.opened.push(address);
                    }
                }
            },
            page,
        );
    harness.run_steps(4);
    harness
}

fn person(login: &str, picture: &str) -> Person {
    let person = json!({"login": login, "avatarUrl": picture});
    Person::read(&person).expect("a person")
}

fn comment(more: Value) -> Comment {
    let mut comment = json!({"id": "c", "author": {"login": "bob"}, "body": "Words",
        "createdAt": "2026-12-02T10:00:00Z"});
    for (key, value) in more.as_object().unwrap() {
        comment[key] = value.clone();
    }
    Comment::read(&comment).expect("a comment")
}

fn texts(harness: &Harness<'_, Sheet>) -> Vec<String> {
    let shapes = harness.output().shapes.iter();
    let texts = shapes.filter_map(|clipped| match &clipped.shape {
        egui::Shape::Text(text)
            if clipped
                .clip_rect
                .intersects(text.galley.rect.translate(text.pos.to_vec2())) =>
        {
            Some(text.galley.text().to_owned())
        }
        _ => None,
    });
    texts.collect()
}

fn until(harness: &mut Harness<'_, Sheet>, url: &str, wanted: fn(&MediaState) -> bool) {
    for _ in 0..500 {
        harness.run_steps(1);
        let state = attachments::media_state(&format!("avatar:{url}"));
        if state.as_ref().is_some_and(wanted) {
            harness.run_steps(2);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{url} never came to it");
}

fn faces(people: Vec<Person>) -> impl Fn(&mut Ui, &mut Reader<'_>) {
    move |ui, reader| {
        for (index, person) in people.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            reader.avatar(ui, rect, Id::new(index), Some(person));
        }
    }
}

#[test]
fn a_face_of_the_forge_loads_by_itself_and_another_waits_for_its_own_click() {
    let (elsewhere, unheard) = site(|_| picture());
    let (origin, heard) = site(|_| picture());
    let own = format!("{origin}/avatars/1");
    let faces = faces(vec![
        person("ada", &own),
        person("bob", &format!("{elsewhere}/bob")),
        person("eve", &format!("{elsewhere}/eve")),
    ]);
    let address = format!("{origin}/a/b/pulls/1");
    let mut harness = sheet("forgejo", &address, move |ui, reader, _, _, _| {
        faces(ui, reader);
    });
    // The others show a letter, and whose they are.
    assert!(texts(&harness).contains(&"B".to_owned()));
    until(&mut harness, &own, |state| {
        matches!(state, MediaState::Ready(_))
    });
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), ["/avatars/1"]);
    assert!(unheard.try_recv().is_err());
    let name = "Load the picture from 127.0.0.1";
    assert_eq!(harness.query_all_by_label(name).count(), 2);
    harness.query_all_by_label(name).nth(1).unwrap().click();
    until(&mut harness, &format!("{elsewhere}/eve"), |state| {
        matches!(state, MediaState::Ready(_))
    });
    assert_eq!(unheard.try_iter().collect::<Vec<_>>(), ["/eve"]);
    assert_eq!(harness.query_all_by_label(name).count(), 1);
}

#[test]
fn a_face_the_forge_refuses_stays_a_letter() {
    let (origin, heard) = site(|_| b"HTTP/1.1 404 Not Found\r\n\r\n".to_vec());
    let own = format!("{origin}/avatars/2");
    let faces = faces(vec![person("ada", &own)]);
    let address = format!("{origin}/a/b/-/merge_requests/1");
    let mut harness = sheet("gitlab", &address, move |ui, reader, _, _, _| {
        faces(ui, reader);
    });
    until(&mut harness, &own, |state| {
        matches!(state, MediaState::Failed)
    });
    harness.run_steps(50);
    assert_eq!(heard.try_iter().count(), 1, "it is not asked in a loop");
    assert!(texts(&harness).contains(&"A".to_owned()));
}

#[test]
fn a_face_that_moved_out_of_the_forge_waits_for_a_click() {
    let (elsewhere, unheard) = site(|_| picture());
    let to = format!("HTTP/1.1 302 Found\r\nLocation: {elsewhere}/moved\r\n\r\n");
    let (origin, _heard) = site(move |_| to.clone().into_bytes());
    let own = format!("{origin}/avatars/3");
    let faces = faces(vec![person("ada", &own)]);
    let address = format!("{origin}/a/b/pulls/1");
    let mut harness = sheet("forgejo", &address, move |ui, reader, _, _, _| {
        faces(ui, reader);
    });
    until(&mut harness, &own, |state| {
        matches!(state, MediaState::Refused)
    });
    assert!(unheard.try_recv().is_err());
    harness
        .get_by_label("Load the picture from 127.0.0.1")
        .click();
    until(&mut harness, &own, |state| {
        matches!(state, MediaState::Ready(_))
    });
    assert_eq!(unheard.try_iter().count(), 1);
}

/// Without an address of the forge, nothing is known to be its own.
#[test]
fn no_face_loads_by_itself_on_a_page_from_nowhere() {
    let faces = faces(vec![person(
        "ada",
        "https://avatars.githubusercontent.com/u/1",
    )]);
    let harness = sheet("github", "", move |ui, reader, _, _, _| faces(ui, reader));
    harness.get_by_label("Load the picture from avatars.githubusercontent.com");
}

fn long() -> Value {
    let lines: Vec<String> = (0..60).map(|line| format!("line {line}")).collect();
    json!({"body": format!("{}\n\n[the end](https://example.com/end)", lines.join("\n\n"))})
}

#[test]
fn a_long_comment_is_cut_until_it_is_asked_whole() {
    let mut harness = sheet("github", "", |ui, reader, folds, _, _| {
        let comment = comment(long());
        let card = Card {
            comment: &comment,
            badges: &[],
        };
        reader.card(ui, Id::new("card"), &card, 400.0, folds);
    });
    assert!(texts(&harness).contains(&"line 3".to_owned()));
    assert!(!texts(&harness).contains(&"line 20".to_owned()));
    harness.get_by_label("Show full comment").click();
    harness.run_steps(4);
    assert!(texts(&harness).contains(&"line 20".to_owned()));
    harness.get_by_label("Show less");
}

/// Goes with the Tab key to what a screen reader calls `name`; `false` when nothing leads there.
fn tab_to(harness: &mut Harness<'_, Sheet>, name: &str) -> bool {
    (0..12).any(|_| {
        harness.key_press(Key::Tab);
        harness.run_steps(4);
        let focused = harness.query_all_by(|node| node.is_focused()).next();
        let label = focused.and_then(|node| node.accesskit_node().label());
        label.is_some_and(|label| label.contains(name))
    })
}

/// What the keyboard reaches shows, were it in the part that is cut.
#[test]
fn a_cut_comment_opens_for_the_keyboard() {
    let mut harness = sheet("github", "", |ui, reader, folds, _, _| {
        let words = "word ".repeat(300);
        let comment =
            comment(json!({"body": format!("{words}[the end](https://example.com/end)")}));
        let card = Card {
            comment: &comment,
            badges: &[],
        };
        reader.card(ui, Id::new("card"), &card, 400.0, folds);
    });
    harness.get_by_label("Show full comment");
    assert!(tab_to(&mut harness, "the end"));
    harness.get_by_label("Show less");
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    assert_eq!(harness.state().opened, ["https://example.com/end"]);
    // The same from a part far below, which is not drawn before.
    let mut harness = sheet("github", "", |ui, reader, folds, _, _| {
        let comment = comment(long());
        let card = Card {
            comment: &comment,
            badges: &[],
        };
        reader.card(ui, Id::new("card"), &card, 400.0, folds);
    });
    assert!(texts(&harness).iter().all(|text| !text.contains("the end")));
    assert!(tab_to(&mut harness, "the end"));
    harness.get_by_label("Show less");
    assert!(texts(&harness).iter().any(|text| text.contains("the end")));
}

#[test]
fn a_short_comment_has_nothing_to_open() {
    let harness = sheet("github", "", |ui, reader, folds, _, _| {
        let reactions = json!([{"content": "heart", "count": 2, "users": ["ada", "eve"]}]);
        let comment = comment(json!({"reactions": reactions}));
        let badges = [("Approved".to_owned(), AMBER)];
        let card = Card {
            comment: &comment,
            badges: &badges,
        };
        reader.card(ui, Id::new("card"), &card, 400.0, folds);
    });
    let texts = texts(&harness);
    for wanted in ["bob", "2h ago", "Words", "Approved", "2"] {
        assert!(texts.contains(&wanted.to_owned()), "{wanted}: {texts:?}");
    }
    assert!(harness.query_by_label("Show full comment").is_none());
}

fn list(ui: &mut Ui, listing: &mut Listing, clicks: &mut Vec<String>, count: usize) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(400.0, 32.0), Sense::hover());
    let mut oldest_first = listing.oldest_first;
    Listing::order(
        &mut oldest_first,
        ui,
        &mut Line::new(rect),
        Id::new("order"),
    );
    listing.oldest_first = oldest_first;
    clicks.clear();
    listing.show(
        ui,
        Id::new("list"),
        count,
        |place| Id::new(("one of the list", place)),
        |_| 20.0,
        |ui, place| {
            ui.allocate_exact_size(Vec2::new(400.0, 20.0), Sense::hover());
            clicks.push(place.to_string());
        },
    );
}

#[test]
fn a_list_shows_the_latest_and_brings_the_older_ones() {
    let mut harness = sheet("github", "", |ui, _, _, listing, clicks| {
        list(ui, listing, clicks, 23);
    });
    let drawn = |harness: &Harness<'_, Sheet>| harness.state().clicks.join(" ");
    assert_eq!(drawn(&harness), "22 21 20 19 18 17 16 15 14 13");
    harness.get_by_label("Newest first").click();
    harness.run_steps(4);
    assert_eq!(drawn(&harness), "13 14 15 16 17 18 19 20 21 22");
    harness
        .get_by_label("Show 10 older conversations (13 hidden)")
        .click();
    harness.run_steps(4);
    harness
        .get_by_label("Show 3 older conversations (3 hidden)")
        .click();
    harness.run_steps(4);
    assert!(
        drawn(&harness).starts_with("0 1 2 3"),
        "{}",
        drawn(&harness)
    );
    harness
        .get_by_label("Show only 10 recent conversations")
        .click();
    harness.run_steps(4);
    assert!(drawn(&harness).starts_with("13 14"));
}

/// Out of view, each stands for as high as it was, whatever is hidden around it: the page does not
/// move under the reader.
#[test]
fn a_comment_keeps_its_height_when_others_are_hidden() {
    let height = |number: usize| 20.0 + 30.0 * number as f32;
    // Whether only the even ones pass, and whether they are in view; how high they all are.
    let mut harness = Harness::builder().build_ui_state(
        move |ui, (even, seen, whole): &mut (bool, bool, f32)| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let away = Rect::from_min_size(Pos2::new(0.0, 50_000.0), Vec2::splat(100.0));
            ui.set_clip_rect(if *seen { Rect::EVERYTHING } else { away });
            let passing: Vec<usize> = (0..10).filter(|n| !*even || n % 2 == 0).collect();
            let top = ui.cursor().top();
            Listing::default().show(
                ui,
                Id::new("list"),
                passing.len(),
                |place| Id::new(("comment", passing[place])),
                |_| 100.0,
                |ui, place| ui.add_space(height(passing[place])),
            );
            *whole = ui.cursor().top() - top;
        },
        (false, true, 0.0),
    );
    harness.run_steps(2);
    let all: f32 = (0..10).map(|n| height(n) + 8.0).sum();
    assert_eq!(harness.state().2, all);
    *harness.state_mut() = (true, false, 0.0);
    harness.run_steps(1);
    let even: f32 = (0..10).step_by(2).map(|n| height(n) + 8.0).sum();
    assert_eq!(harness.state().2, even);
}

#[test]
fn a_section_folds_by_its_title_and_not_by_what_is_beside() {
    let mut harness = sheet("github", "", |ui, _, folds, listing, clicks| {
        let open = folds.open("s", true);
        let mut oldest_first = listing.oldest_first;
        if section(ui, Id::new("s"), 400.0, "Comments", open, |ui, line| {
            Listing::order(&mut oldest_first, ui, line, Id::new("order"));
        }) {
            folds.set("s", !open);
            clicks.push("folded".into());
        }
        listing.oldest_first = oldest_first;
    });
    harness.get_by_label("Newest first").click();
    harness.run_steps(4);
    harness.get_by_label("Oldest first");
    assert!(harness.state().clicks.is_empty());
    harness.get_by_label("Comments").click();
    harness.run_steps(4);
    assert_eq!(harness.state().clicks, ["folded"]);
}

#[test]
fn an_empty_page_and_a_notice_give_what_to_do() {
    let mut harness = sheet("github", "", |ui, _, _, _, clicks| {
        let notice = Notice {
            icon: "triangle-alert",
            color: AMBER,
            text: "It may be old.",
            button: Some("Retry"),
        };
        if notice.show(ui, Id::new("notice"), 400.0) {
            clicks.push("retry".into());
        }
        let blank = Blank {
            icon: "git-pull-request",
            title: "Nothing here",
            text: "Nobody wrote anything.",
            buttons: &["One", "Two"],
        };
        let rect = Rect::from_min_size(Pos2::new(0.0, 100.0), Vec2::new(480.0, 400.0));
        if let Some(index) = blank.show(ui, rect) {
            clicks.push(index.to_string());
        }
    });
    let said = texts(&harness);
    for wanted in ["It may be old.", "Nothing here", "Nobody wrote anything."] {
        assert!(said.contains(&wanted.to_owned()), "{said:?}");
    }
    for name in ["Two", "Retry", "One"] {
        harness.get_by_label(name).click();
        harness.run_steps(3);
    }
    assert_eq!(harness.state().clicks, ["1", "retry", "0"]);
}

/// A name of a mile, and one that hides what it is, take the room of a line and say it.
#[test]
fn a_person_takes_one_line_and_leads_to_their_page() {
    let mut harness = sheet(
        "github",
        "https://github.com/a/b/pull/1",
        |ui, reader, _, _, _| {
            for login in ["ada".to_owned(), "m".repeat(5_000)] {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(300.0, 20.0), Sense::hover());
                let one = person(&login, "");
                let name = (font(12.0, Weight::Regular), theme::foreground());
                let mut line = Line::new(rect);
                reader.person(ui, &mut line, Id::new(&login), Some(&one), name);
                assert!(line.x <= rect.right() + 6.0);
            }
        },
    );
    harness.get_by_label("ada").click();
    harness.run_steps(3);
    assert_eq!(harness.state().opened, ["https://github.com/ada"]);
}
