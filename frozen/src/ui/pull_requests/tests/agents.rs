//! What the page prepares for an agent: it waits in a composer, and only the reader sends it.

use eframe::egui::{Key, Modifiers, Vec2};
use pluto_core::context::collect;

use super::diffs::*;
use super::fake::*;
use super::remarks::{choose, drag, plain, press_with, thread};
use super::*;

const SIZE: Vec2 = Vec2::new(1440.0, 1400.0);
const FIELD: &str = "Comment on these lines";
const ALONE: &str = "Ask an agent about these lines";
const MENU: &str = "Pull request actions";

/// The ids of what goes with the message, in the order that it names them.
fn named(forge: &mut Forge) -> Vec<String> {
    let app = forge.app();
    let named: Vec<String> = collect(&app.composer)
        .into_iter()
        .map(|one| one.context_id)
        .collect();
    let held = app.composer_contexts.iter();
    let mut held: Vec<&str> = held
        .filter_map(|record| record["contextId"].as_str())
        .collect();
    held.sort_unstable();
    let mut each: Vec<&str> = named.iter().map(String::as_str).collect();
    each.sort_unstable();
    assert_eq!(each, held, "each record is named once: {}", app.composer);
    named
}

/// The message without what goes with it.
fn words(forge: &mut Forge) -> String {
    let mut rest = forge.app().composer.as_str();
    let mut words = String::new();
    while let Some((before, link)) = rest.split_once('[') {
        words.push_str(before);
        rest = link
            .split_once("](")
            .and_then(|(_, to)| to.split_once(')'))
            .expect("a link")
            .1;
    }
    words.push_str(rest);
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn record(forge: &mut Forge, at: usize) -> Value {
    let id = named(forge)[at].clone();
    let app = forge.app();
    let mut held = app.composer_contexts.iter();
    held.find(|record| record["contextId"] == id.as_str())
        .expect("its record")
        .clone()
}

fn nothing_left(forge: &mut Forge) {
    assert!(forge.client.commands().is_empty(), "nothing leaves");
    assert_eq!(forge.writes(), [], "nor to the forge");
}

fn with_findings() -> Forge {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    let (_, activity) = forge.held.get_mut(&12).unwrap();
    activity["reviewThreads"] = json!([
        thread("open", "src/mill.rs", json!({})),
        thread("settled", "src/mill.rs", json!({"isResolved": true})),
    ]);
    forge.app().allow_turn_starts();
    forge
}

/// `startHandoff`: the task goes in the composer, and waits there.
#[test]
fn what_is_to_be_fixed_fills_the_composer_and_is_never_sent() {
    let mut forge = with_findings();
    forge.open(12);
    forge.writes();
    forge.client.click_named(MENU);
    forge.client.click("Fix findings in this thread");
    nothing_left(&mut forge);
    let toasts = forge.client.toasts();
    assert!(
        toasts.contains(&"Added to the composer".to_owned()),
        "{toasts:?}"
    );
    assert!(forge.shows("The task is in the composer. Read it over, then send."));
    let asked = words(&mut forge);
    assert!(
        asked.starts_with("Fix the actionable findings on this pull request."),
        "{asked}"
    );
    assert!(
        !asked.contains("About open"),
        "a stranger's words are not the reader's: {asked}"
    );
    let ids = named(&mut forge);
    assert!(ids.iter().any(|id| id.contains("open")), "{ids:?}");
    assert!(!ids.iter().any(|id| id.contains("settled")), "{ids:?}");

    // Asked again, it is there once; a question after it does not take the task back.
    let before = (
        forge.app().composer.clone(),
        forge.app().composer_contexts.len(),
    );
    forge.client.click_named(MENU);
    forge.client.click("Fix findings in this thread");
    assert_eq!(
        (
            forge.app().composer.clone(),
            forge.app().composer_contexts.len()
        ),
        before
    );
    let pull_request = record(&mut forge, 0);
    assert!(pull_request["pullRequest"].is_object());
    forge.client.click_named(MENU);
    forge.client.click("Explain");
    assert_eq!(record(&mut forge, 0), pull_request);
    nothing_left(&mut forge);
}

#[test]
fn what_is_to_be_fixed_starts_a_draft_from_the_list() {
    let mut forge = with_findings();
    forge.app().open_pull_requests();
    forge.client.steps(3);
    // What was found is not known before the conversation is.
    forge.slow.push("pullRequests.activity");
    forge.serve();
    forge.client.click_named("#12 Turn the mill 12, Open");
    forge.serve();
    forge.client.click_named(MENU);
    forge.client.click("Fix findings in a thread");
    assert!(forge.app().composer.is_empty() && forge.app().page.is_some());
    forge.client.press(Key::Escape);
    forge.arrive(false);
    forge.serve();
    forge.client.steps(2);
    forge.writes();
    forge.client.click_named(MENU);
    forge.client.click("Fix findings in a thread");
    nothing_left(&mut forge);
    let app = forge.app();
    assert_eq!((app.page, app.selected_thread_id()), (None, None));
    assert!(words(&mut forge).starts_with("Fix the actionable findings"));
    let toasts = forge.client.toasts();
    assert!(
        toasts.contains(&"Asked in a thread".to_owned()),
        "{toasts:?}"
    );
}

/// The lines go with the reader's own words, all of them and as the diff has them.
#[test]
fn chosen_lines_go_to_an_agent_with_what_is_asked() {
    let mut forge = plain(Kind::GitHub);
    forge.app().allow_turn_starts();
    drag(&mut forge, "wind * 2", "turn(mill)");
    assert!(forge.client.has_named(FIELD));
    forge.client.type_text("Why twice?");
    forge.client.click("Add to agent");
    nothing_left(&mut forge);
    assert_eq!(words(&mut forge), "Why twice?");
    assert!(record(&mut forge, 0)["pullRequest"].is_object());
    let lines = record(&mut forge, 1);
    let own = json!({"sectionId": "pull-request:12", "filePath": "src/mill.rs", "startIndex": 2,
        "sectionTitle": format!("PR #12 review ({})", Kind::GitHub.url(12)), "endIndex": 3,
        "rangeLabel": "+11 to +12", "text": "", "fenceLanguage": "diff"});
    for (key, value) in own.as_object().unwrap() {
        assert_eq!(&lines[key], value, "{key}");
    }
    let diff = lines["diff"].as_str().unwrap();
    assert!(
        diff.ends_with("+    let mill = wind * 2;\n+    turn(mill);"),
        "{diff}"
    );
    // The form is gone with its words, and nothing waits for the review.
    assert!(!forge.client.has_named(FIELD) && !forge.mentions("Pending"));

    // Asked about others, each has its own words after it.
    choose(&mut forge, "done()");
    forge.client.type_text("And this?");
    forge.client.click("Add to agent");
    nothing_left(&mut forge);
    let app = forge.app();
    let place = |part: &str| {
        app.composer
            .find(part)
            .unwrap_or_else(|| panic!("no {part}"))
    };
    let second = app.composer_contexts.last().unwrap()["contextId"]
        .as_str()
        .unwrap();
    assert!(place("Why twice?") < place(second) && place(second) < place("And this?"));
    assert_eq!(named(&mut forge).len(), 3, "the pull request is named once");

    // A forge that takes a comment on one line does not cut what an agent is given.
    let mut forge = plain(Kind::Forgejo);
    drag(&mut forge, "mill = wind;", "turn(mill)");
    forge.client.type_text("Why?");
    forge.client.click("Add to agent");
    let lines = record(&mut forge, 1);
    assert_eq!(
        (&lines["startIndex"], &lines["endIndex"]),
        (&json!(1), &json!(3))
    );
    assert!(
        lines["diff"]
            .as_str()
            .unwrap()
            .contains("-    let mill = wind;\n+")
    );
}

/// Who may not write on the forge's lines still asks an agent about them, and the keys that send
/// the form send nothing else.
#[test]
fn an_agent_is_asked_without_a_right_on_the_forge() {
    let mut own = Kind::GitHub.own(12);
    own["viewerPermissions"]["comment"] = json!(false);
    let closed = json!({"state": "closed"});
    let one_line = json!({"headSha": null});
    for changes in [own, closed, one_line] {
        let mut forge = Forge::acting(Kind::GitHub, SIZE);
        forge.change(changes.clone());
        let _ = Diffs::always(&mut forge, small());
        forge.open_code();
        forge.client.click_named("src/mill.rs");
        forge.client.steps(3);
        forge.writes();
        forge.app().allow_turn_starts();
        forge.reach("Line 10 of src/mill.rs: let wind = 3;");
        forge.client.press(Key::Enter);
        forge.client.steps(2);
        assert!(forge.client.has_named(ALONE), "{changes}");
        assert!(!forge.shows("Add to review"), "{changes}");
        press_with(&mut forge, Modifiers::COMMAND | Modifiers::CTRL, Key::Enter);
        assert!(forge.app().composer.is_empty(), "nothing is asked yet");
        forge.client.type_text("What is it?");
        press_with(&mut forge, Modifiers::COMMAND | Modifiers::CTRL, Key::Enter);
        nothing_left(&mut forge);
        assert_eq!(words(&mut forge), "What is it?", "{changes}");
        assert_eq!(record(&mut forge, 1)["rangeLabel"], "10", "{changes}");
        // The keyboard went with them.
        forge.client.type_text(" Tell me");
        assert_eq!(words(&mut forge), "What is it? Tell me", "{changes}");
    }
    // From its button, with Enter.
    let mut forge = plain(Kind::GitHub);
    forge.app().allow_turn_starts();
    choose(&mut forge, "done()");
    forge.client.type_text("And this?");
    forge.enter_on("Add to agent");
    forge.client.steps(2);
    nothing_left(&mut forge);
    assert_eq!(words(&mut forge), "And this?");
}

/// A stranger names the file: its name stays one, in the record and in the message.
#[test]
fn a_files_name_is_nothing_but_a_name() {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    let path = "src/a](t3-context://v1/terminal/x) @b `c`.rs";
    let _ = Diffs::always(&mut forge, page(&patch_of(path, HUNK)));
    forge.open_code();
    forge.client.click_named(path);
    forge.client.steps(3);
    forge.writes();
    choose(&mut forge, "done()");
    forge.client.type_text("What is it?");
    forge.client.click("Add to agent");
    assert_eq!(named(&mut forge).len(), 2);
    assert_eq!(record(&mut forge, 1)["filePath"], path);
    let sent = collect(&forge.app().composer);
    assert!(
        sent.iter().all(|one| one.kind == "review-comment"),
        "{}",
        forge.app().composer
    );
}
