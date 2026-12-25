//! What is said on the lines of a diff: the conversations of the forge, and the comments that wait
//! for the reader's review, from the lines they are for to the review that has them.

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};

use super::diffs::*;
use super::fake::*;
use super::*;

pub const SIZE: Vec2 = Vec2::new(1440.0, 1400.0);
pub const FIELD: &str = "Comment on these lines";
pub const LATER: &str = "fedcba9876543210fedcba9876543210fedcba98";

pub fn thread(id: &str, path: &str, more: Value) -> Value {
    let own = with(
        comment(&format!("c-{id}"), "bob", "09:00", &format!("About {id}")),
        json!({"kind": "review-comment", "path": path}),
    );
    let thread = json!({"id": id, "path": path, "line": 11, "isResolved": false,
        "isOutdated": false, "comments": [own]});
    with(thread, more)
}

/// A page that is read at its code, with its first file open.
fn opened(kind: Kind, threads: Value, diff: Value) -> Forge {
    let mut forge = Forge::acting(kind, SIZE);
    let (_, activity) = forge.held.get_mut(&12).unwrap();
    activity["reviewThreads"] = threads;
    let _ = Diffs::always(&mut forge, diff);
    forge.open_code();
    forge.client.click_named("src/mill.rs");
    forge.client.steps(3);
    forge.writes();
    forge
}

pub fn plain(kind: Kind) -> Forge {
    opened(kind, json!([]), small())
}

fn texts(forge: &Forge) -> Vec<String> {
    let texts = forge.client.texts();
    texts.into_iter().map(|(text, _)| text).collect()
}

/// Where `part` is written, the first from the top.
fn place(forge: &Forge, part: &str) -> Rect {
    let texts = forge.client.texts();
    let mut found = texts.iter().filter(|(text, _)| text.contains(part));
    let first = found
        .next()
        .unwrap_or_else(|| panic!("no {part}: {texts:?}"));
    first.1
}

/// The number of the line that says `code`.
fn number(forge: &Forge, code: &str) -> Pos2 {
    let line = place(forge, code);
    Pos2::new(line.left() - 24.0, line.center().y)
}

pub fn choose(forge: &mut Forge, code: &str) {
    let number = number(forge, code);
    forge.client.click_at(number);
}

pub fn drag(forge: &mut Forge, from: &str, to: &str) {
    let (from, to) = (number(forge, from), number(forge, to));
    let press = |forge: &mut Forge, pos, pressed| {
        let event = Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        forge.client.harness.event(event);
        forge.client.steps(1);
    };
    forge.client.harness.event(Event::PointerMoved(from));
    forge.client.steps(1);
    press(forge, from, true);
    for step in 1..=4 {
        let on_the_way = from + (to - from) * (step as f32 / 4.0);
        forge.client.harness.event(Event::PointerMoved(on_the_way));
        forge.client.steps(1);
    }
    press(forge, to, false);
    forge.client.steps(3);
}

/// Writes on the line that says `code`.
pub fn add(forge: &mut Forge, code: &str, words: &str) {
    choose(forge, code);
    forge.client.type_text(words);
    forge.client.click("Add to review");
}

pub fn press_with(forge: &mut Forge, modifiers: Modifiers, key: Key) {
    forge.client.harness.key_press_modifiers(modifiers, key);
    forge.client.steps(2);
}

/// Goes from the code to the review.
pub fn go_to_review(forge: &mut Forge, count: usize) {
    forge.client.click(&format!("Review ({count})"));
    forge.client.steps(3);
}

pub fn review(verdict: &str, body: &str, sha: &str, comments: Value) -> (&'static str, Value) {
    let sent = json!({"verdict": verdict, "body": body, "comments": comments,
        "expectedHeadSha": sha});
    ("submitReview", sent)
}

/// The forge has other commits, and the page is told.
pub fn push(forge: &mut Forge) {
    forge.change(json!({"headSha": LATER}));
    forge.read_again();
    forge.client.steps(2);
}

/// A frame that took long reads a press and its release at once: the line is chosen all the same.
#[test]
fn a_press_and_its_release_in_one_frame_choose_a_line() {
    let mut forge = opened(Kind::GitHub, json!([]), small());
    let pos = number(&forge, "turn(mill)");
    forge.client.harness.event(Event::PointerMoved(pos));
    forge.client.steps(1);
    for pressed in [true, false] {
        let press = Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        forge.client.harness.input_mut().events.push(press);
    }
    forge.client.steps(3);
    assert!(forge.shows("Add to review"));
}

#[test]
fn a_conversation_is_under_its_line_on_its_side() {
    let threads = json!([
        thread("new", "src/mill.rs", json!({"line": 11, "side": "right"})),
        thread("old", "src/mill.rs", json!({"line": 11, "side": "left"})),
        thread("last", "src/mill.rs", json!({"line": 13})),
        thread("away", "src/mill.rs", json!({"line": 400})),
        thread("whole", "src/mill.rs", json!({"line": null})),
        thread("elsewhere", "gone.rs", json!({})),
    ]);
    let mut forge = opened(Kind::GitHub, threads, small());
    let ordered = |forge: &Forge, wanted: &[&str]| {
        let tops: Vec<f32> = wanted.iter().map(|part| place(forge, part).top()).collect();
        assert!(
            tops.is_sorted(),
            "{wanted:?} at {tops:?}: {:?}",
            texts(forge)
        );
    };
    let stacked = [
        "mill = wind;",
        "About old",
        "wind * 2",
        "About new",
        "turn(mill)",
        "done()",
        "About last",
    ];
    ordered(&forge, &stacked);
    // Those that have no line here are said to be, and are shown when they are asked for.
    let left = "Conversations not on the current diff (3)";
    assert!(
        forge.shows(left) && !forge.mentions("About away"),
        "{:?}",
        texts(&forge)
    );
    forge.client.click(left);
    ordered(
        &forge,
        &[
            "gone.rs",
            "About elsewhere",
            "About away",
            "About whole",
            "wind * 2",
        ],
    );
    forge.client.click(left);

    // Side by side, the two are under the one row that has both lines.
    forge.client.click_named("Split diff view");
    forge.client.steps(3);
    ordered(
        &forge,
        &["wind * 2", "About new", "turn(mill)", "About last"],
    );
    ordered(&forge, &["wind * 2", "About old", "turn(mill)"]);
    let (old, new) = (place(&forge, "mill = wind;"), place(&forge, "wind * 2"));
    assert!((old.top() - new.top()).abs() < 1.0);

    // One is answered and settled from there.
    forge.client.click("Reply");
    forge.client.type_text("Because of the wind");
    forge.client.click("Reply");
    let answered = json!({"threadId": "new", "body": "Because of the wind"});
    let writes = forge.writes();
    assert_eq!(writes.len(), 1);
    assert!(
        writes[0].0 == "replyToThread" && writes[0].1["body"] == answered["body"],
        "{writes:?}"
    );
    assert!(forge.mentions("Because of the wind"));

    // One commit has other numbers: nothing is said on its lines.
    forge.client.click_named("Commits shown");
    forge.client.click("Turn it");
    forge.read_diffs();
    assert!(
        forge.mentions("wind * 2") && !forge.mentions("About new"),
        "{:?}",
        texts(&forge)
    );
}

#[test]
fn a_comment_waits_for_the_review_and_goes_with_it() {
    let mut forge = plain(Kind::GitHub);
    assert!(!forge.mentions("Review ("));
    // By its number, then by a drag over a few of them, from the last to the first.
    add(&mut forge, "wind * 2", "  Why twice?  ");
    assert!(forge.shows("Review (1)"), "{:?}", texts(&forge));
    assert!(forge.mentions("Why twice?") && !forge.client.has_named(FIELD));
    drag(&mut forge, "turn(mill)", "mill = wind;");
    assert!(
        forge.shows("Lines 11 to 12 of src/mill.rs"),
        "{:?}",
        texts(&forge)
    );
    forge.client.type_text("All of this");
    press_with(&mut forge, Modifiers::COMMAND | Modifiers::CTRL, Key::Enter);
    assert_eq!(forge.writes(), [], "nothing leaves before the review does");

    go_to_review(&mut forge, 2);
    assert!(forge.shows("Your review (2)"), "{:?}", texts(&forge));
    assert_eq!(forge.focused(), "Review summary");
    assert!(forge.shows("src/mill.rs:11") && forge.shows("src/mill.rs:12"));
    // What is said of the lines is enough.
    forge.client.click("Submit review");
    let added = |line: u32| json!({"kind": "added", "newLine": line});
    let comments = json!([
        {"path": "src/mill.rs", "position": added(11), "body": "  Why twice?"},
        {"path": "src/mill.rs", "position": added(12),
            "startPosition": {"kind": "deleted", "oldLine": 11}, "body": "All of this"},
    ]);
    assert_eq!(forge.writes(), [review("comment", "", SHA, comments)]);
    // The forge has them now: they wait no more, and are conversations like the others.
    assert!(forge.shows("Your review"), "{:?}", texts(&forge));
    forge.show_code();
    forge.client.steps(3);
    assert!(
        forge.mentions("Why twice?") && !forge.mentions("Pending"),
        "{:?}",
        texts(&forge)
    );
}

/// Without the pointer: along the lines, some of them chosen, and back to where it was.
#[test]
fn the_keyboard_writes_on_lines() {
    let mut forge = plain(Kind::GitHub);
    let first = "Line 10 of src/mill.rs: let wind = 3;";
    forge.reach(first);
    let before = place(&forge, "Turn the mill 12").top();
    forge.client.press(Key::ArrowDown);
    assert_eq!(
        forge.focused(),
        "Line 11 of src/mill.rs, deleted: let mill = wind;"
    );
    press_with(&mut forge, Modifiers::SHIFT, Key::ArrowDown);
    press_with(&mut forge, Modifiers::SHIFT, Key::ArrowDown);
    assert_eq!(
        forge.focused(),
        "Line 12 of src/mill.rs, added: turn(mill);"
    );
    assert_eq!(
        place(&forge, "Turn the mill 12").top(),
        before,
        "the page stays where it is"
    );
    forge.client.press(Key::Enter);
    assert_eq!(forge.focused(), FIELD);
    assert!(forge.shows("Lines 11 to 12 of src/mill.rs"));
    forge.client.type_text("These two");
    press_with(&mut forge, Modifiers::COMMAND | Modifiers::CTRL, Key::Enter);
    forge.client.steps(2);
    assert!(forge.shows("Review (1)"), "{:?}", texts(&forge));
    // It goes on from the last of them.
    assert_eq!(
        forge.focused(),
        "Line 12 of src/mill.rs, added: turn(mill);"
    );
    forge.client.press(Key::ArrowDown);
    assert_eq!(forge.focused(), "Line 13 of src/mill.rs: done();");
    // Nothing written, Escape leaves the form, and nothing waits for it.
    forge.client.press(Key::Enter);
    assert_eq!(forge.focused(), FIELD);
    forge.client.press(Key::Escape);
    forge.client.steps(2);
    assert!(!forge.client.has_named(FIELD) && forge.shows("Review (1)"));
    assert_eq!(forge.focused(), "Line 13 of src/mill.rs: done();");

    // Side by side, the arrows also go from one side to the other.
    forge.client.click_named("Split diff view");
    forge.client.steps(3);
    forge.reach(first);
    forge.client.press(Key::ArrowDown);
    assert_eq!(
        forge.focused(),
        "Line 11 of src/mill.rs, added: let mill = wind * 2;"
    );
    forge.client.press(Key::ArrowLeft);
    assert_eq!(
        forge.focused(),
        "Line 11 of src/mill.rs, deleted: let mill = wind;"
    );
    forge.client.press(Key::Enter);
    forge.client.type_text("The old one");
    forge.client.click("Add to review");
    go_to_review(&mut forge, 2);
    forge.client.click("Submit review");
    let sent = &forge.writes()[0].1["comments"];
    let deleted = json!({"kind": "deleted", "oldLine": 11});
    assert_eq!(
        (&sent[0]["startPosition"], &sent[1]["position"]),
        (&deleted, &deleted),
        "{sent}"
    );
}

/// The line that the keyboard goes to comes into view, however far the page was scrolled from it.
#[test]
fn a_line_far_away_comes_into_view() {
    let long = "a word and another, ".repeat(12);
    let lines: String = (0..4_000).map(|n| format!("+line {n} {long}\n")).collect();
    let file = patch_of("src/mill.rs", &format!("@@ -0,0 +1,4000 @@\n{lines}"));
    let next: String = (0..60)
        .map(|n| patch_of(&format!("next-{n:02}.rs"), HUNK))
        .collect();
    let mut forge = opened(Kind::GitHub, json!([]), page(&format!("{file}{next}")));
    assert!(
        forge.app().diff_wrap,
        "each of them takes more than one row"
    );
    forge.reach(&format!(
        "Line 1 of src/mill.rs, added: line 0 {}",
        &long.repeat(2)[..193]
    ));
    for _ in 0..30 {
        forge.client.press(Key::PageDown);
        forge.client.steps(2);
    }
    let shown = |forge: &Forge, n: u32| forge.mentions(&format!("line {n} a word"));
    assert!(shown(&forge, 300), "{:?}", texts(&forge));
    // The wheel goes far from there; the next key comes back.
    let over = place(&forge, "line 300 a word").center();
    forge.client.harness.event(Event::PointerMoved(over));
    forge.client.harness.event(Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 30_000.0),
        modifiers: Modifiers::NONE,
        phase: eframe::egui::TouchPhase::Move,
    });
    forge.client.steps(60);
    assert!(!shown(&forge, 300), "{:?}", texts(&forge));
    forge.client.press(Key::ArrowDown);
    forge.client.steps(20);
    assert!(shown(&forge, 301), "{:?}", texts(&forge));
}

/// A comment on one line, for a forge that takes no more, and words asked with a demand.
#[test]
fn a_forge_takes_what_it_can() {
    let mut forge = plain(Kind::Forgejo);
    drag(&mut forge, "mill = wind;", "turn(mill)");
    let on = "Line 12 of src/mill.rs (an agent is given lines 11 to 12)";
    assert!(forge.shows(on), "{:?}", texts(&forge));
    forge.client.type_text("Only this one");
    forge.client.click("Add to review");
    go_to_review(&mut forge, 1);
    forge.client.click("Request changes");
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), [], "this forge wants words with a demand");
    forge.client.click_named("Review summary");
    forge.client.type_text("Please");
    forge.client.click("Submit review");
    let comment = json!([{"path": "src/mill.rs", "body": "Only this one",
        "position": {"kind": "added", "newLine": 12}}]);
    assert_eq!(
        forge.writes(),
        [review("request-changes", "Please", SHA, comment)]
    );
}

/// Who may not write there at all has only an agent to ask (`agents`).
#[test]
fn nobody_writes_on_the_lines_of_one_commit() {
    // They have other numbers than those of the whole.
    let mut forge = plain(Kind::GitHub);
    forge.client.click_named("Commits shown");
    forge.client.click("Turn it");
    forge.read_diffs();
    choose(&mut forge, "wind * 2");
    assert!(!forge.client.has_named(FIELD) && !forge.shows("Add to agent"));
    assert!(!forge.client.has_named("Lines of src/mill.rs"));
    let words = "A comment is anchored to the whole change, so switch to All commits to write one.";
    assert!(forge.client.has_named(words) || forge.said(words));
}

/// Leaving the lines keeps what was typed: the next ones chosen have it.
#[test]
fn what_is_typed_follows_the_lines() {
    let mut forge = plain(Kind::GitHub);
    choose(&mut forge, "wind * 2");
    forge.client.type_text("Not here");
    choose(&mut forge, "done()");
    assert!(forge.shows("Line 13 of src/mill.rs") && forge.shows("Not here"));
    forge.client.click("Cancel");
    assert!(!forge.client.has_named(FIELD));
    choose(&mut forge, "done()");
    assert!(!forge.shows("Not here"), "it was given up");
    // One that waits is given up too, from the lines and from the review.
    forge.client.type_text("First");
    forge.client.click("Add to review");
    add(&mut forge, "turn(mill)", "Second");
    go_to_review(&mut forge, 2);
    let discard = "Discard this comment";
    forge.client.click_named(discard);
    assert!(forge.shows("Your review (1)"), "{:?}", texts(&forge));
    forge.show_code();
    forge.client.steps(3);
    forge.client.click_named(discard);
    assert!(
        !forge.mentions("Pending") && !forge.mentions("Review ("),
        "{:?}",
        texts(&forge)
    );
    assert_eq!(forge.writes(), []);
}

/// Commits that were pushed meanwhile: nothing is sent before they are loaded, then each comment is
/// where its lines are now, or is said to have lost them.
#[test]
fn comments_follow_their_lines_to_the_next_commits() {
    let mut forge = plain(Kind::GitHub);
    let held = std::sync::Arc::new(std::sync::Mutex::new(small()));
    let answer = held.clone();
    let diffs = Diffs::say(&mut forge, move |_| {
        Some((200, answer.lock().unwrap().to_string()))
    });
    forge.read_diffs();
    diffs.asked();
    add(&mut forge, "turn(mill)", "This one moves");
    add(&mut forge, "wind * 2", "This one goes");
    push(&mut forge);
    go_to_review(&mut forge, 2);
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), []);
    // The line that stays is two lines further down, the other one says something else.
    let later = "@@ -10,3 +10,6 @@ fn turn() {\n     let wind = 3;\n-    let mill = wind;\n+    // A\n\
                 +    // B\n+    let mill = wind * 3;\n+    turn(mill);\n     done();\n";
    *held.lock().unwrap() = page(&patch_of("src/mill.rs", later));
    forge.client.click("Load new commits");
    forge.serve();
    forge.client.steps(3);
    // The code was not read since: they may only be sent once it was.
    let unread = "2 comments were written on earlier commits. The code tells whether their lines are \
                  still there.";
    assert!(forge.shows(unread), "{:?}", texts(&forge));
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), []);
    forge.client.click("Open the code");
    forge.read_diffs();
    assert_eq!(diffs.asked().len(), 1);
    let ordered = [
        "Conversations not on the current diff (1)",
        "wind * 3",
        "turn(mill)",
        "This one moves",
    ];
    let tops: Vec<f32> = ordered
        .iter()
        .map(|part| place(&forge, part).top())
        .collect();
    assert!(tops.is_sorted(), "{tops:?}: {:?}", texts(&forge));
    forge
        .client
        .click("Conversations not on the current diff (1)");
    assert!(forge.mentions("Its lines are not in the diff any more. Written on 0123456"));

    go_to_review(&mut forge, 2);
    let gone = "The lines of 1 comment are not in the diff any more. Discard it, or write it again \
                on the lines of now.";
    assert!(forge.shows(gone), "{:?}", texts(&forge));
    forge.client.click("Submit review");
    assert_eq!(
        forge.writes(),
        [],
        "it is for the reader to say what becomes of it"
    );
    // The first of them is the one that moves, and stays.
    let names = forge.client.texts();
    let row = names
        .iter()
        .find(|(text, _)| text.contains("This one goes"))
        .expect("its row")
        .1;
    let discard = forge.client.named("Discard this comment").rect();
    assert!((discard.center().y - row.center().y).abs() < 14.0);
    forge.client.click_named("Discard this comment");
    forge.client.click("Submit review");
    let comment = json!([{"path": "src/mill.rs", "body": "This one moves",
        "position": {"kind": "added", "newLine": 14}}]);
    assert_eq!(forge.writes(), [review("comment", "", LATER, comment)]);
}

/// The comments that wait outlive the program, each for its own pull request; one that another
/// version kept is told, and stays as it is.
#[test]
fn comments_that_wait_survive_a_restart() {
    let folder = std::env::temp_dir().join(format!("pluto-line-words-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut forge = plain(Kind::GitHub);
    forge.app().client_settings_path = Some(folder.join("settings.json"));
    add(&mut forge, "wind * 2", "Why twice?");
    choose(&mut forge, "done()");
    forge.client.type_text("Half a");
    std::thread::sleep(std::time::Duration::from_millis(900));
    forge.client.steps(2);
    forge.app().file_writer.wait_idle();
    let saved = std::fs::read_to_string(folder.join("ui-state.json")).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let saved: Value = serde_json::from_str(&saved).unwrap();

    let mut again = Forge::acting(Kind::GitHub, SIZE);
    again
        .held
        .insert(13, (Kind::GitHub.own(13), Kind::GitHub.activity(13)));
    let _ = Diffs::always(&mut again, small());
    again.app().prs = PullRequestsState::read(&saved);
    let server = forge.app().connect.server.clone();
    again.app().connect.server = server;
    again.open(13);
    assert!(!again.mentions("Your review ("), "it is not of number 13");
    again.open(12);
    assert!(again.shows("Your review (1)"), "{:?}", texts(&again));
    again.client.click("Submit review");
    let position = json!({"kind": "added", "newLine": 11});
    let comments = json!([{"path": "src/mill.rs", "position": position, "body": "Why twice?"}]);
    assert_eq!(again.writes(), [review("comment", "", SHA, comments)]);

    // What a later version may keep.
    let reference = Reference::new(PROJECT, Some("github.com"), "ada/engine", 12);
    let page = again.app().words_of(&reference);
    let mut words = again.app().prs.drafts.take(&page);
    let circle = json!({"path": "src/mill.rs", "shape": "circle"}).to_string();
    words.set("remark\u{0}000009", circle);
    let now = std::time::Instant::now();
    again.app().prs.drafts.put(&page, words, now);
    again.client.steps(3);
    let told = "1 pending comment was kept by another version of Pluto and cannot be read here. What \
                is kept stays, and is not sent.";
    assert!(again.shows(told), "{:?}", texts(&again));
}

/// GitLab posts a review piece by piece.
#[test]
fn a_review_that_may_be_half_there_says_so() {
    let mut forge = plain(Kind::GitLab);
    add(&mut forge, "wind * 2", "Why twice?");
    go_to_review(&mut forge, 1);
    let refusal = "GitLab returned HTTP 400.";
    forge
        .refuses
        .insert("pullRequests.submitReview", refusal.into());
    forge.client.click("Submit review");
    assert_eq!(forge.writes().len(), 1);
    let words = "some of it may already be posted";
    assert!(
        forge.mentions(words) && forge.mentions(refusal),
        "{:?}",
        texts(&forge)
    );
    assert!(forge.shows("Your review (1)"), "the comment is kept");
    // Another server knows nothing of it.
    forge.app().connect.server = "http://127.0.0.1:9".into();
    forge.client.steps(3);
    assert!(!forge.mentions("Your review ("), "{:?}", texts(&forge));
}

#[test]
fn ones_own_comments_are_changed() {
    let own = json!({"kind": "review-comment", "author": {"login": "ada"}, "body": "Why *so*?"});
    let theirs = thread("T", "src/mill.rs", json!({}));
    let mut threads = json!([theirs, thread("O", "src/mill.rs", json!({"line": 12}))]);
    let first = threads[1]["comments"][0].take();
    threads[1]["comments"][0] = with(first, own);
    let mut forge = opened(Kind::GitHub, threads, small());
    // Only the one that is theirs has a pencil.
    let pencil = "Edit comment";
    use egui_kittest::kittest::Queryable;
    assert_eq!(forge.client.harness.query_all_by_label(pencil).count(), 1);
    forge.client.click_named(pencil);
    assert_eq!(forge.focused(), "Comment");
    assert!(
        forge.shows("Why *so*?"),
        "as it was written: {:?}",
        texts(&forge)
    );
    forge.client.press(Key::End);
    forge.client.type_text(" Really?");
    let refusal = "GitHub returned HTTP 502.";
    forge
        .refuses
        .insert("pullRequests.updateComment", refusal.into());
    press_with(&mut forge, Modifiers::COMMAND | Modifiers::CTRL, Key::Enter);
    let sent = json!({"commentId": "c-O", "kind": "review-comment", "body": "Why *so*? Really?"});
    assert_eq!(forge.writes(), [("updateComment", sent.clone())]);
    assert!(
        forge.mentions(refusal) && forge.shows("Why *so*? Really?"),
        "{:?}",
        texts(&forge)
    );
    // Somebody else changed it meanwhile, which is said before it is written over.
    forge.refuses.clear();
    let (_, activity) = forge.held.get_mut(&12).unwrap();
    activity["reviewThreads"][1]["comments"][0]["body"] = json!("Why so?");
    forge.read_again();
    let since = "The comment was changed on the host since you began. Saving yours replaces it.";
    assert!(forge.shows(since), "{:?}", texts(&forge));
    forge.client.click("Save");
    assert_eq!(forge.writes(), [("updateComment", sent)]);
    assert!(!forge.client.has_named("Comment"), "{:?}", texts(&forge));
    assert!(forge.mentions("Really?") && forge.client.has_named(pencil));
}

/// What is said on lines costs nothing while nothing happens, nor for what is out of view.
#[test]
fn notes_cost_only_what_shows() {
    let lines: String = (0..20_000).map(|n| format!("+line {n}\n")).collect();
    let file = patch_of("src/mill.rs", &format!("@@ -0,0 +1,20000 @@\n{lines}"));
    let threads =
        (0..600).map(|n| thread(&format!("t{n}"), "src/mill.rs", json!({"line": 1 + n * 30})));
    let mut forge = opened(Kind::GitHub, threads.collect(), page(&file));
    add(&mut forge, "line 3", "A word");
    let rest = forge.client.rest();
    assert!(rest > std::time::Duration::from_secs(1), "{rest:?}");
    let placed = in_view::count_placed(&forge.client.harness.ctx);
    assert!(placed < 1_200, "{placed} parts");
    let galleys = forge
        .client
        .harness
        .ctx
        .fonts(|fonts| fonts.num_galleys_in_cache());
    assert!(galleys < 900, "{galleys} texts");
}

/// The review is not there to be sent once the pull request is over: what waits is said to be kept.
#[test]
fn a_comment_that_waits_is_not_promised_to_one_that_is_over() {
    for state in ["closed", "merged"] {
        let mut forge = plain(Kind::GitHub);
        add(&mut forge, "turn(mill)", "Mine");
        let promise = "Pending. Sent when you submit the review";
        assert!(forge.shows(promise), "{:?}", texts(&forge));
        forge.change(json!({"state": state}));
        forge.read_again();
        assert!(!forge.shows(promise), "{:?}", texts(&forge));
        let kept = format!("Kept, not sent: this pull request is {state}");
        assert!(forge.shows(&kept), "{:?}", texts(&forge));
        forge.client.click("Summary");
        forge.client.steps(3);
        let told = format!(
            "1 comment on the code was not sent: this pull request is {state}. It is kept until you \
             discard it."
        );
        assert!(forge.shows(&told), "{:?}", texts(&forge));
        assert!(!forge.shows("Submit review"));
        assert!(forge.shows("src/mill.rs:12") && forge.shows("Mine"));
        forge.client.click_named("Discard this comment");
        forge.client.steps(2);
        assert!(!forge.shows(&told) && !forge.shows("Mine"));
        assert_eq!(forge.writes(), []);
    }
}

/// The connection was paired again to read alone: the comment is there, and nothing sends it.
#[test]
fn a_comment_that_waits_is_not_promised_to_who_may_only_read() {
    let mut forge = plain(Kind::GitHub);
    add(&mut forge, "turn(mill)", "Mine");
    let grants = json!({"authenticated": true, "permissions": ["orchestration:read"]});
    forge.app().prs.set_session(&Ok(grants));
    forge.client.steps(3);
    let kept = "Kept, not sent: no review can be sent from here";
    assert!(forge.shows(kept), "{:?}", texts(&forge));
    forge.client.click("Summary");
    forge.client.steps(3);
    let told = "1 comment on the code was not sent: no review can be sent from here. It is kept \
                until you discard it.";
    assert!(forge.shows(told), "{:?}", texts(&forge));
    assert!(forge.shows("Mine") && !forge.shows("Submit review"));
}

/// How the words of number 12 are kept, changed by `change`.
fn change_words(forge: &mut Forge, change: impl FnOnce(&mut crate::ui::forge::Words)) {
    let reference = Reference::new(PROJECT, Some("github.com"), "ada/engine", 12);
    let page = forge.app().words_of(&reference);
    let mut words = forge.app().prs.drafts.take(&page);
    change(&mut words);
    let now = std::time::Instant::now();
    forge.app().prs.drafts.put(&page, words, now);
    forge.client.steps(3);
}

/// They are kept on the disk and sent in one request: there are only so many of them.
#[test]
fn a_review_takes_so_many_comments() {
    let mut forge = plain(Kind::GitHub);
    add(&mut forge, "turn(mill)", "One of many");
    change_words(&mut forge, |words| {
        let one = words
            .get("remark\u{0}000001")
            .expect("the first")
            .to_owned();
        for n in 2..100 {
            words.set(&format!("remark\u{0}{n:06}"), one.clone());
        }
    });
    assert!(forge.shows("Review (99)"), "{:?}", texts(&forge));
    add(&mut forge, "wind * 2", "The last");
    assert!(forge.shows("Review (100)"), "{:?}", texts(&forge));
    choose(&mut forge, "wind * 2");
    forge.client.type_text("Too many");
    forge.client.click("Add to review");
    press_with(&mut forge, Modifiers::COMMAND | Modifiers::CTRL, Key::Enter);
    assert!(forge.shows("Review (100)"), "{:?}", texts(&forge));
    let why = "100 comments wait already, as many as one review takes. Submit it, or discard some of \
               them.";
    assert!(forge.shows(why), "{:?}", texts(&forge));
    // What was typed stays, and goes in once there is room.
    assert!(forge.shows("Too many") && forge.client.has_named(FIELD));
    change_words(&mut forge, |words| words.remove("remark\u{0}000050"));
    assert!(!forge.shows(why));
    forge.client.click("Add to review");
    assert!(forge.shows("Review (100)") && !forge.client.has_named(FIELD));
}

/// Words are kept for so many pages. Those left the longest ago go, and the reader is told whose.
#[test]
fn the_words_that_make_room_are_told() {
    let mut forge = plain(Kind::GitHub);
    let now = std::time::Instant::now();
    for number in 1_000..1_256 {
        let of = Reference::new(PROJECT, Some("github.com"), "ada/engine", number);
        let page = forge.app().words_of(&of);
        let mut words = forge.app().prs.drafts.take(&page);
        words.set("reply", "Never sent".to_owned());
        forge.app().prs.drafts.put(&page, words, now);
    }
    forge.client.steps(2);
    assert_eq!(forge.client.toasts(), [""; 0]);
    add(&mut forge, "turn(mill)", "One more");
    assert!(forge.shows("Review (1)"));
    let title = "The oldest words that were not sent are gone";
    assert_eq!(forge.client.toasts(), [title]);
    let why = "Pluto keeps those of 256 pages. These were left on github.com/ada/engine#1000.";
    assert!(forge.mentions(why), "{:?}", texts(&forge));
}
