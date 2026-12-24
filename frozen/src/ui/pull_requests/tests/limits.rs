//! A pull request of any size: only what is in view is laid out, once for each change.

use super::fake::*;
use super::*;
use eframe::egui::{self, Vec2, vec2};

const SIZE: Vec2 = Vec2::new(1440.0, 900.0);

fn galleys(forge: &mut Forge) -> usize {
    forge.client.steps(3);
    let ctx = &forge.client.harness.ctx;
    ctx.fonts(|fonts| fonts.num_galleys_in_cache())
}

fn scroll(forge: &mut Forge, by: f32) {
    let harness = &mut forge.client.harness;
    harness.event(egui::Event::PointerMoved(egui::pos2(1200.0, 600.0)));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -by),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
    });
    forge.client.steps(20);
}

fn huge() -> (Value, Value) {
    let detail = with(
        Kind::GitHub.detail(12),
        json!({
            "title": "word ".repeat(20_000),
            "body": (0..20_000).map(|n| format!("Paragraph {n} of the body, which is long.\n\n"))
                .collect::<String>() + &"x".repeat(100_000),
            "checks": (0..500).map(|n| json!({"name": format!("check {n}"), "status": "success"}))
                .collect::<Vec<_>>(),
            "labels": (0..100).map(|n| json!({"name": format!("label {n}")})).collect::<Vec<_>>(),
        }),
    );
    let comments: Vec<Value> = (0..3_000)
        .map(|n| {
            let mut one = comment(&format!("c{n}"), &format!("by{}", n % 50), "08:00", "");
            one["body"] = json!(format!("Comment number {n}\n\nand its second line {n}"));
            one["createdAt"] = json!(format!(
                "2026-11-{:02}T{:02}:{:02}:00Z",
                1 + n / 1_440,
                n / 60 % 24,
                n % 60
            ));
            one
        })
        .collect();
    let activity = with(
        Kind::GitHub.activity(12),
        json!({"comments": comments, "commentCount": 3_000}),
    );
    (detail, activity)
}

#[test]
fn only_what_is_in_view_is_laid_out() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    let empty = galleys(&mut forge);
    forge.held.insert(12, huge());
    forge.open(12);
    // The body is read beside the interface's thread.
    for _ in 0..500 {
        if forge.mentions("Paragraph 3 of the body") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        forge.client.steps(1);
    }
    assert!(
        forge.mentions("Paragraph 3 of the body"),
        "{:?}",
        forge.client.texts()
    );
    let own = |forge: &mut Forge, place: &str| {
        let count = galleys(forge).saturating_sub(empty);
        assert!(count < 400, "{place}: {count} galleys");
    };
    own(&mut forge, "at the top");
    scroll(&mut forge, 30_000.0);
    own(&mut forge, "inside the body");
    // Folded, the body leaves its place to the checks, then to the comments.
    scroll(&mut forge, -1_000_000.0);
    forge.client.click_named("Description");
    forge.client.click_named("Checks");
    own(&mut forge, "at the checks");
    assert!(forge.shows("check 3"), "{:?}", forge.client.texts());
    assert!(!forge.shows("check 400"));
    forge.client.click_named("Checks");
    assert!(
        forge.mentions("Comment number 2999"),
        "{:?}",
        forge.client.texts()
    );
    own(&mut forge, "at the comments");
    let mut more = 0;
    for _ in 0..60 {
        let texts = forge.client.texts();
        let older = texts.iter().find(|(text, at)| {
            text.starts_with("Show 10 older conversations") && at.bottom() < SIZE.y
        });
        match older.map(|(text, _)| text.clone()) {
            Some(older) => {
                forge.client.click(&older);
                more += 1;
            }
            None => scroll(&mut forge, 400.0),
        }
    }
    assert!(more > 5, "{more}");
    own(&mut forge, "at the older comments");
    // The timeline has them all in one group.
    scroll(&mut forge, -1_000_000.0);
    forge.client.click("Timeline");
    forge.client.click("3000 comments");
    own(&mut forge, "at the open group");
    scroll(&mut forge, 100_000.0);
    own(&mut forge, "inside the group");
}

/// How many parts of the page, of the list or of a conversation a frame goes through.
fn placed(forge: &mut Forge) -> usize {
    forge.client.steps(3);
    in_view::count_placed(&forge.client.harness.ctx)
}

#[test]
fn a_frame_goes_through_what_shows_and_not_through_all_there_is() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    let (_, activity) = huge();
    let checks: Vec<Value> = (0..1_000)
        .map(|n| json!({"name": format!("check {n}"), "status": "success"}))
        .collect();
    let detail = with(Kind::GitHub.detail(12), json!({"checks": checks}));
    forge.held.insert(12, (detail, activity));
    forge.open(12);
    forge.client.click_named("Checks");
    let few = |forge: &mut Forge, place: &str| {
        let count = placed(forge);
        assert!((1..400).contains(&count), "{place}: {count}");
    };
    few(&mut forge, "a thousand checks");
    forge.client.click("Timeline");
    forge.client.click("3000 comments");
    few(&mut forge, "three thousand comments");
    scroll(&mut forge, 100_000.0);
    few(&mut forge, "far in them");

    // The rows of the list too, each of which looks up where it stands.
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.held = (1..=500)
        .map(|n| (n, (Kind::GitHub.detail(n), Kind::GitHub.activity(n))))
        .collect();
    forge.app().open_pull_requests();
    forge.client.steps(3);
    forge.serve();
    few(&mut forge, "five hundred pull requests");
    assert!(!forge.shows("Turn the mill 480"));
    let harness = &mut forge.client.harness;
    harness.event(egui::Event::PointerMoved(egui::pos2(800.0, 600.0)));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -1_000_000.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
    });
    forge.client.steps(20);
    few(&mut forge, "the last of them");
    // The least sure of its place: the rows above it were never drawn.
    let texts = forge.client.texts();
    let last = texts
        .iter()
        .rfind(|(text, _)| text.starts_with("Turn the mill"));
    let (title, _) = last.cloned().expect("the last row");
    forge.client.click(&title);
    forge.serve();
    let opened = forge.app().prs.opened.clone().expect("a pull request");
    assert_eq!(title, format!("Turn the mill {}", opened.reference.number));
}

/// What a frame needs of a conversation and of the list is worked out when they change, or when
/// the reader filters or sorts them.
#[test]
fn what_a_frame_needs_is_worked_out_once_for_each_change() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.held.insert(12, huge());
    forge.app().open_pull_requests();
    forge.client.steps(3);
    forge.serve();
    let row = forge.app().prs.cache.list.value().expect("the list")["entries"][0].clone();
    let url = str_field(&row, "url").to_owned();
    let reference = Reference::of(&row, None).expect("a reference");
    forge.app().prs.opened = Some(Opened { reference, url });
    forge.app().prs.panel = true;
    forge.client.steps(3);
    forge.serve();
    let held = |forge: &mut Forge| {
        let prs = &mut forge.app().prs;
        let list = prs.cache.list.value().cloned().expect("the list");
        let (of, view) = &mut prs.views[0];
        let known = prs.cache.known(of).expect("it is read");
        let activity = known.activity.value().expect("the conversation");
        let passing = view.passing(activity);
        let (timeline, reviewers) = (known.timeline.clone(), known.reviewers.clone());
        (passing, timeline, reviewers, prs.groups(&list))
    };
    let first = held(&mut forge);
    assert_eq!(first.0.len(), 3_000);
    let same = |forge: &mut Forge, (filtered, sorted): (bool, bool)| {
        let now = held(forge);
        assert_eq!(!Arc::ptr_eq(&first.0, &now.0), filtered, "the filter");
        assert!(Arc::ptr_eq(&first.1, &now.1), "the timeline");
        assert!(Arc::ptr_eq(&first.2, &now.2), "who reviews");
        assert_eq!(!Arc::ptr_eq(&first.3, &now.3), sorted, "the list");
    };
    for _ in 0..5 {
        forge.client.steps(1);
        same(&mut forge, (false, false));
    }
    // The forge says the same again.
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.serve();
    same(&mut forge, (false, false));
    forge.client.click("Sort");
    forge.client.click("Oldest shown");
    same(&mut forge, (false, true));
    forge.app().prs.views[0].1.filter.bots = true;
    forge.client.steps(2);
    same(&mut forge, (true, true));
    // It says something else.
    let (detail, activity) = forge.held.get_mut(&12).unwrap();
    detail["title"] = json!("Another title");
    activity["comments"].as_array_mut().unwrap().truncate(2_999);
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.serve();
    assert_eq!(held(&mut forge).0.len(), 2_999);
    let request = forge.app().prs.cache.refresh_list(Instant::now());
    forge.app().ask_of_pull_requests(request);
    forge.serve();
    assert!(forge.shows("Another title"), "{:?}", forge.client.texts());
    let groups = held(&mut forge).3;
    let mut titles = groups.iter().flat_map(|group| &group.entries);
    assert!(titles.any(|one| one.title == "Another title"));
}

/// A frame where nothing changed lays out nothing, and the answer that says the same again is no
/// change.
#[test]
fn what_did_not_change_is_not_laid_out_again() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    let known = |forge: &Forge| {
        let prs = &forge.client.harness.state().prs;
        let place = prs.views[0].0.clone();
        let known = prs.cache.known(&place).unwrap();
        (
            Arc::as_ptr(known.detail.value().unwrap()),
            Arc::as_ptr(known.activity.value().unwrap()),
            Arc::as_ptr(&known.timeline),
        )
    };
    let first = known(&forge);
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.serve();
    assert_eq!(known(&forge), first);
}
