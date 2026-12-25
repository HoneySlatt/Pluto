//! What the page asks of the server, and when: what is on screen, once, and no other's answer.

use super::fake::*;
use super::*;
use eframe::egui::Vec2;

use crate::ui::settings_parts::testing::Sent;

const SIZE: Vec2 = Vec2::new(1440.0, 900.0);

/// Nothing wakes the window but its own look at the clock, each half minute.
#[track_caller]
fn rests(forge: &mut Forge) {
    let rest = forge.client.rest();
    let why = forge.client.harness.ctx.repaint_causes();
    let awake = std::time::Duration::from_secs(25);
    assert!(rest > awake, "{rest:?} {why:?}");
}

#[test]
fn a_hidden_tab_asks_nothing_and_its_streams_end() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    forge.asked();
    // Another tab of the panel hides it: the streams it opened end.
    let app = forge.app();
    app.panel_mut()
        .unwrap()
        .show(crate::app::PanelTab::Design, |_| false);
    forge.client.steps(3);
    let stops = [
        Sent::Stop("pull-request-changes".into()),
        Sent::Stop("pull-request-links".into()),
    ];
    assert_eq!(forge.asked(), stops);
    forge.client.pass(600.0);
    assert_eq!(forge.asked(), []);
    // Back, what was read shows at once; only the signals are asked again.
    forge.app().panel_mut().unwrap().active = 0;
    forge.client.steps(3);
    assert!(forge.mentions("What it does, for 12."));
    let asked = forge.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked.iter().all(|one| matches!(one, Sent::Stream(..))));
    // So does the settings' page, over all of it, and a closed panel.
    forge.app().open_settings();
    forge.client.steps(3);
    assert_eq!(forge.asked(), stops);
    forge.app().settings_page = None;
    forge.client.steps(3);
    assert_eq!(forge.asked().len(), 2);
    forge.app().panel_mut().unwrap().open = false;
    forge.client.steps(3);
    assert_eq!(forge.asked(), stops);
}

#[test]
fn a_window_without_the_focus_reads_nothing_again() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    forge.asked();
    let changed = |revision: u64| {
        json!({"revision": revision, "streamId": "s", "reason": "webhook", "scope": {
            "reference": {"host": "github.com", "repository": "ada/engine", "number": 12}}})
    };
    // What the server repeats at first was there when this was read: it had others before it.
    let signals = "pull-request-changes";
    forge.client.answer(signals, Ok(changed(4)));
    assert_eq!(forge.asked(), []);
    forge.focus(false);
    forge.client.answer(signals, Ok(changed(5)));
    assert_eq!(forge.asked(), []);
    // It wakes for nothing: what changes it is the focus, which comes with a frame.
    rests(&mut forge);
    forge.focus(true);
    assert_eq!(forge.reads(), [("detail", 12), ("activity", 12)]);
    // It says so again with the connection: it is no news.
    forge.client.answer(signals, Ok(changed(5)));
    assert_eq!(forge.asked(), []);
}

/// The server says nothing at first when nothing changed since it started: its first signal is the
/// first change.
#[test]
fn the_first_change_after_a_server_starts_is_read() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    forge.asked();
    let changed = json!({"revision": 1, "streamId": "s", "reason": "webhook", "scope": {
        "reference": {"host": "github.com", "repository": "ada/engine", "number": 12}}});
    forge.client.answer("pull-request-changes", Ok(changed));
    assert_eq!(forge.reads(), [("detail", 12), ("activity", 12)]);
}

/// It is asked again when its time comes, and nothing draws until then: beside the list, where no
/// cursor blinks.
#[test]
fn the_window_rests_while_one_is_read() {
    for state in ["merged", "closed", "open"] {
        let mut forge = Forge::new(Kind::GitHub, SIZE);
        let (detail, _) = forge.held.get_mut(&12).unwrap();
        detail["state"] = json!(state);
        forge.app().open_pull_requests();
        forge.client.steps(3);
        forge.serve();
        let word = pluto_core::forge::capitalized(state);
        forge
            .client
            .click_named(&format!("#12 Turn the mill 12, {word}"));
        forge.serve();
        assert!(forge.mentions("What it does, for 12."), "{state}");
        rests(&mut forge);
        forge.client.click("Timeline");
        rests(&mut forge);
    }
}

#[test]
fn another_tab_opened_while_an_answer_is_on_its_way() {
    let mut forge = Forge::new(Kind::GitLab, SIZE);
    forge.slow = vec!["pullRequests.detail", "pullRequests.activity"];
    forge.open(12);
    forge.open(13);
    assert_eq!(
        forge
            .waiting
            .iter()
            .map(|(_, _, of)| &of["number"])
            .collect::<Vec<_>>(),
        [12, 12, 13, 13]
    );
    // The first one's come last, while the other shows.
    forge.arrive(true);
    assert_eq!(forge.tabs(), (vec![12, 13], Some(13)));
    assert!(forge.mentions("What it does, for 13."));
    assert!(!forge.mentions("for 12"));
    // They are that one's, which has them already.
    forge.asked();
    forge.app().panel_mut().unwrap().active = 0;
    forge.client.steps(3);
    assert!(forge.mentions("What it does, for 12."));
    assert!(!forge.mentions("for 13"));
    assert_eq!(forge.asked(), []);
}

#[test]
fn a_closed_tab_is_not_opened_again_by_its_answer() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.slow = vec!["pullRequests.detail"];
    forge.open(12);
    *forge.app().panel_mut().unwrap() = Default::default();
    forge.client.steps(2);
    forge.arrive(false);
    assert_eq!(forge.tabs(), (vec![], None));
    assert!(!forge.mentions("What it does, for 12."));
}

/// How each is read is its own: its part, what was opened of it, how far it was scrolled.
#[test]
fn two_tabs_are_read_each_in_its_own_way() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    forge.client.click("Timeline");
    assert!(forge.mentions("Turn it"));
    forge.open(13);
    assert!(forge.mentions("What it does, for 13."), "the summary first");
    forge.app().panel_mut().unwrap().active = 0;
    forge.client.steps(3);
    assert!(forge.mentions("Turn it"), "{:?}", forge.client.texts());
}

#[test]
fn another_server_gets_none_of_it() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    forge.slow = vec!["pullRequests.detail", "pullRequests.activity"];
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.serve();
    assert_eq!(forge.waiting.len(), 2);
    forge.asked();
    let panels = forge.app().panels.clone();
    forge.app().forget_server();
    let config = json!({"type": "snapshot", "config": {"settings": {}, "providers": [],
        "environment": {"environmentId": "f", "label": "Another",
            "capabilities": capabilities()}}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": [], "threads": [{"id": "t", "projectId": PROJECT, "title": "Elsewhere"}]}});
    let app = forge.app();
    app.load_offline(&config, &shell).unwrap();
    app.select_thread(Some("t".into()));
    app.panels = panels;
    // What the last server had on its way comes late.
    let (_, detail, _) = forge.waiting[0].clone();
    let late = forge.kind.detail(12);
    forge.client.answer(&detail, Ok(late));
    assert!(
        !forge.mentions("What it does, for 12."),
        "{:?}",
        forge.client.texts()
    );
    // The new one is asked for itself.
    forge.waiting.clear();
    forge.slow.clear();
    assert_eq!(forge.reads(), [("detail", 12), ("activity", 12)]);
    assert!(forge.mentions("What it does, for 12."));
}

#[test]
fn a_lost_connection_keeps_what_was_read_and_says_so() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    forge.asked();
    forge.client.lose_connection();
    assert!(forge.mentions("What it does, for 12."));
    assert!(
        forge.mentions("Not connected. This was read just now."),
        "{:?}",
        forge.client.texts()
    );
    // One never read says why there is nothing.
    let url = forge.kind.url(13);
    forge.app().open_pull_request_at(&url, false);
    forge.client.steps(3);
    assert!(forge.shows("Not connected"));
    assert_eq!(forge.tabs(), (vec![12, 13], Some(13)));
    forge.client.reconnect();
    assert!(!forge.mentions("Not connected"));
    assert_eq!(forge.reads(), [("detail", 13), ("activity", 13)]);
    assert!(forge.mentions("What it does, for 13."));
}

#[test]
fn what_was_on_its_way_when_the_connection_went_is_asked_again() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.slow = vec!["pullRequests.detail", "pullRequests.activity"];
    forge.open(12);
    assert_eq!(forge.reads(), [("detail", 12), ("activity", 12)]);
    forge.client.lose_connection();
    forge.waiting.clear();
    forge.slow.clear();
    forge.client.reconnect();
    assert_eq!(forge.reads(), [("detail", 12), ("activity", 12)]);
    assert!(forge.mentions("What it does, for 12."));
}

#[test]
fn a_refresh_asks_the_forge_itself() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    forge.asked();
    let (detail, _) = forge.held.get_mut(&12).unwrap();
    detail["title"] = json!("Turn the mill the other way");
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    let asked = forge.asked();
    let Some(Sent::Request("pullRequests.invalidate", _, payload)) = asked.first() else {
        panic!("{asked:?}");
    };
    let of = json!({"projectId": PROJECT, "host": "github.com", "repository": "ada/engine",
        "number": 12});
    assert_eq!(*payload, json!({"reference": of}));
    assert!(forge.shows("Turn the mill the other way"));
}

/// The server in daily use has no signal for the links, and says no reason with its signals.
#[test]
fn the_server_in_use_is_read_without_what_it_lacks() {
    let old = json!({"pullRequests": true, "pullRequestChecks": true, "threadPullRequests": true});
    let mut forge = Forge::with(Kind::GitHub, SIZE, old, json!({}));
    forge.open(12);
    let asked = forge.asked();
    let streams = |sent: &&Sent| matches!(sent, Sent::Stream(..));
    assert_eq!(asked.iter().filter(streams).count(), 1, "{asked:?}");
    // Its number alone does not tell whether it is repeated or new: it is read once more at most.
    for signal in [4, 5] {
        forge
            .client
            .answer("pull-request-changes", Ok(json!(signal)));
        assert_eq!(forge.reads(), [("detail", 12), ("activity", 12)]);
    }
    forge.client.answer("pull-request-changes", Ok(json!(5)));
    assert_eq!(forge.reads(), []);
    // A stream it refuses is nothing to say.
    forge
        .client
        .answer("pull-request-changes", Err("No such stream"));
    assert!(forge.client.toasts().is_empty());
    assert!(forge.mentions("What it does, for 12."));
}

#[test]
fn the_lines_by_kind_are_asked_when_pointed_at() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    assert!(
        !forge
            .reads()
            .iter()
            .any(|(method, _)| *method == "changeBreakdown")
    );
    forge.reach("2 files changed, +30 -4 lines");
    assert_eq!(forge.reads(), [("changeBreakdown", 12)]);
    forge.client.steps(3);
    assert!(forge.shows("Tests"), "{:?}", forge.client.texts());
}

/// Neither what may be done, nor words that wait, nor a press that nobody confirmed keeps the
/// window awake.
#[test]
fn a_page_to_act_on_rests() {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    // Beside the list, where the composer's cursor does not blink.
    forge.app().open_pull_requests();
    forge.client.steps(3);
    forge.serve();
    forge.client.click_named("#12 Turn the mill 12, Open");
    forge.serve();
    rests(&mut forge);
    forge.client.click_named("Edit title");
    forge.client.type_text(" too");
    // A field that is left has no cursor; its words are saved, once.
    forge.client.click("Description");
    std::thread::sleep(std::time::Duration::from_millis(900));
    rests(&mut forge);
    forge.client.click_named("Pull request actions");
    forge.client.click("Close pull request");
    assert!(forge.shows("Confirm close?"));
    forge.client.press(eframe::egui::Key::Escape);
    forge.client.pass(3.1);
    rests(&mut forge);
}

/// What waits says so without a movement: for an answer, for the reader, or for a page that could
/// not be read.
#[test]
fn a_page_that_waits_rests() {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    forge.open(12);
    forge.client.click("Merge");
    forge.serve();
    rests(&mut forge);
    forge.slow = vec!["pullRequests.runAction"];
    forge.client.click("Merge");
    forge.serve();
    forge.client.click_named("Change labels");
    forge.serve();
    forge.client.click("wind");
    forge.client.press(eframe::egui::Key::Escape);
    assert!(forge.mentions("The labels you picked"));
    rests(&mut forge);
    let refusal = || "GitHub returned HTTP 502.".to_owned();
    forge.refuses.insert("pullRequests.runAction", refusal());
    forge.refuses.insert("pullRequests.detail", refusal());
    forge.arrive(false);
    forge.serve();
    assert!(forge.mentions("The page could not be read again."));
    rests(&mut forge);
}
