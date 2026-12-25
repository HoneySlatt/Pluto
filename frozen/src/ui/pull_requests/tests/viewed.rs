//! The files that the reader has read, on the page: what a press says at once, what is sent of it,
//! and what becomes of it.

use std::time::Duration;

use eframe::egui::{Key, Modifiers, PointerButton, Vec2};

use super::diffs::*;
use super::fake::*;
use super::opening::click_with;
use super::*;

const SIZE: Vec2 = Vec2::new(1440.0, 900.0);
/// The version of a file that `patch_of` names.
const VERSION: &str = "2222222";

fn forge_of(kind: Kind) -> Forge {
    let mut forge = Forge::acting(kind, SIZE);
    let _ = Diffs::always(&mut forge, small());
    forge
}

impl Forge {
    /// The presses pause for as long as they wait for each other, and what is due leaves.
    fn pause(&mut self) {
        std::thread::sleep(Duration::from_millis(420));
        self.client.steps(2);
        self.serve();
        self.client.steps(2);
    }

    /// Whether the box of the file is said to be ticked.
    fn ticked(&self, name: &str) -> bool {
        use egui_kittest::kittest::NodeT;
        let node = self.client.named(name);
        let toggled = node.accesskit_node().toggled();
        toggled == Some(egui::accesskit::Toggled::True)
    }
}

#[test]
fn a_file_is_marked_as_viewed_at_once_and_sent_a_moment_later() {
    let mut forge = forge_of(Kind::GitHub);
    forge.open_code();
    forge.asked();
    assert!(forge.shows("0 / 3 viewed"), "{:?}", forge.client.texts());
    forge.client.click_named("src/mill.rs");
    assert!(forge.mentions("wind * 2"));
    forge.client.click_named("Viewed: src/mill.rs");
    assert!(forge.shows("1 / 3 viewed"), "{:?}", forge.client.texts());
    assert!(forge.ticked("Viewed: src/mill.rs"));
    assert!(!forge.mentions("wind * 2"), "what was read folds");
    assert_eq!(forge.writes(), []);
    // One more before the pause is over leaves with it.
    forge.client.click_named("Viewed: src/wind/north.rs");
    forge.pause();
    let file =
        |path: &str, viewed: bool| json!({"path": path, "viewed": viewed, "revision": VERSION});
    let files = [file("src/mill.rs", true), file("src/wind/north.rs", true)];
    assert_eq!(
        forge.writes(),
        [("setFilesViewed", json!({"files": files}))]
    );
    // It is not sent again, and what it did is told by the boxes alone.
    forge.pause();
    assert_eq!(forge.writes(), []);
    assert!(forge.client.toasts().is_empty());
    assert!(forge.shows("2 / 3 viewed"));
    // Another press takes it back.
    forge.client.click_named("Viewed: src/mill.rs");
    forge.pause();
    let files = [file("src/mill.rs", false)];
    assert_eq!(
        forge.writes(),
        [("setFilesViewed", json!({"files": files}))]
    );
    assert!(forge.shows("1 / 3 viewed") && !forge.ticked("Viewed: src/mill.rs"));
}

#[test]
fn shift_marks_the_files_between() {
    let mut forge = forge_of(Kind::GitHub);
    forge.open_code();
    forge.asked();
    forge.client.click_named("Viewed: src/mill.rs");
    let (button, shift) = (PointerButton::Primary, Modifiers::SHIFT);
    click_with(&mut forge, "Viewed: tests/turning.rs", button, shift);
    assert!(forge.shows("3 / 3 viewed"), "{:?}", forge.client.texts());
    forge.pause();
    let sent = forge.writes();
    let files = sent[0].1["files"].as_array().expect("the files");
    assert_eq!((sent.len(), files.len()), (1, 3), "{sent:?}");
}

/// The keyboard reaches a box, and a box is not its header.
#[test]
fn a_box_is_ticked_from_the_keyboard() {
    let mut forge = forge_of(Kind::GitHub);
    forge.open_code();
    forge.asked();
    forge.reach("Viewed: src/mill.rs");
    forge.client.press(Key::Space);
    assert!(
        forge.ticked("Viewed: src/mill.rs"),
        "{:?}",
        forge.client.texts()
    );
    assert!(!forge.mentions("wind * 2"));
}

/// A commit's file is not the head's: which version was read is left to the server.
#[test]
fn a_file_of_one_commit_is_marked_without_a_version() {
    let mut forge = forge_of(Kind::GitHub);
    forge.open_code();
    forge.client.click_named("Commits shown");
    forge.client.click("Turn it");
    forge.read_diffs();
    forge.asked();
    forge.client.click_named("Viewed: src/mill.rs");
    forge.pause();
    let files = json!([{"path": "src/mill.rs", "viewed": true}]);
    assert_eq!(
        forge.writes(),
        [("setFilesViewed", json!({"files": files}))]
    );
}

#[test]
fn a_file_pushed_to_since_says_that_it_changed() {
    let mut forge = forge_of(Kind::GitHub);
    forge.marks = vec![
        ("src/mill.rs".to_owned(), "dismissed"),
        ("src/wind/north.rs".to_owned(), "viewed"),
        ("tests/turning.rs".to_owned(), "skimmed"),
    ];
    forge.open_code();
    assert!(forge.shows("1 / 3 viewed"), "{:?}", forge.client.texts());
    assert!(forge.shows("Changed") && !forge.ticked("Changed: src/mill.rs"));
    assert!(forge.ticked("Viewed: src/wind/north.rs"));
    // A word that this version does not know claims nothing.
    assert!(!forge.ticked("Viewed: tests/turning.rs"));
    forge.client.click_named("Changed: src/mill.rs");
    assert!(forge.ticked("Viewed: src/mill.rs") && !forge.shows("Changed"));
}

/// Files start folded or open by the owner's setting: those that were read are folded at any rate.
#[test]
fn what_was_read_starts_folded() {
    let mut forge = forge_of(Kind::GitHub);
    forge.app().client_settings["diffFilesCollapsed"] = json!(false);
    forge.marks = vec![("src/mill.rs".to_owned(), "viewed")];
    forge.open_code();
    assert!(!forge.mentions("wind * 2"), "{:?}", forge.client.texts());
    assert!(forge.mentions("storm"));
    forge.client.click_named("src/mill.rs");
    assert!(
        forge.mentions("wind * 2"),
        "it opens for whoever wants to see it again"
    );
}

#[test]
fn a_mark_that_was_refused_is_taken_back_and_told() {
    let mut forge = forge_of(Kind::GitHub);
    let refused = "HTTP 403: Must have write access".to_owned();
    forge.refuses.insert("pullRequests.setFilesViewed", refused);
    forge.open_code();
    forge.asked();
    forge.client.click_named("Viewed: src/mill.rs");
    assert!(forge.ticked("Viewed: src/mill.rs"));
    forge.pause();
    assert!(!forge.ticked("Viewed: src/mill.rs"));
    let toasts = forge.client.toasts();
    assert!(
        toasts
            .iter()
            .any(|toast| toast.contains("Could not update viewed files")),
        "{toasts:?}"
    );
    assert_eq!(forge.writes().len(), 1);
    forge.pause();
    assert_eq!(forge.writes(), [], "it is not sent again by itself");
}

/// Nobody waits on a page that is gone, and what was pressed there is not lost.
#[test]
fn a_mark_leaves_when_its_page_is_closed() {
    let mut forge = forge_of(Kind::GitHub);
    forge.open_code();
    forge.asked();
    forge.client.click_named("Viewed: src/mill.rs");
    forge.app().panel_mut().expect("the panel").open = false;
    forge.client.steps(2);
    let sent = forge.writes();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "setFilesViewed");
}

/// What was pressed on a server's page never goes to the next server.
#[test]
fn a_mark_does_not_follow_to_another_server() {
    let mut forge = forge_of(Kind::GitHub);
    forge.open_code();
    forge.asked();
    forge.client.click_named("Viewed: src/mill.rs");
    forge.app().forget_pull_requests();
    forge.pause();
    assert_eq!(forge.writes(), []);
}

/// One write at a time leaves for a pull request: a mark waits for the one before.
#[test]
fn a_mark_waits_for_the_write_before_it() {
    let mut forge = forge_of(Kind::GitHub);
    forge.slow = vec!["pullRequests.setFilesViewed"];
    forge.open_code();
    forge.asked();
    forge.client.click_named("Viewed: src/mill.rs");
    forge.pause();
    forge.client.click_named("Viewed: tests/turning.rs");
    forge.pause();
    assert_eq!(forge.writes().len(), 1, "the first is not answered");
    forge.arrive(false);
    forge.client.steps(2);
    let sent = forge.writes();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].1["files"][0]["path"], "tests/turning.rs");
}

/// GitLab and Forgejo keep no such marks: T3's server does, and the page says so.
#[test]
fn marks_that_the_server_keeps_are_said_to_be() {
    let mut forge = forge_of(Kind::GitLab);
    forge.open_code();
    assert!(
        forge.shows("0 / 3 viewed in Pluto"),
        "{:?}",
        forge.client.texts()
    );
}

/// What cannot be read or kept offers no box, and says so once at most.
#[test]
fn an_older_server_offers_no_marks() {
    let mut forge = forge_of(Kind::GitHub);
    let mut own = Kind::GitHub.own(12);
    let capabilities = own["capabilities"].as_object_mut().expect("them");
    capabilities.remove("viewedFiles");
    forge.held.insert(12, (own, Kind::GitHub.activity(12)));
    forge.open_code();
    assert!(forge.shows("3 files") && !forge.mentions("viewed"));
    assert!(!forge.client.has_named("Viewed: src/mill.rs"));
    let asked = forge.reads();
    assert!(
        asked.iter().all(|(method, _)| *method != "filesViewed"),
        "{asked:?}"
    );

    // It says that it keeps them, and knows no such request.
    let mut forge = forge_of(Kind::GitHub);
    let unknown = crate::protocol::UNKNOWN_REQUEST.to_owned();
    forge.refuses.insert("pullRequests.filesViewed", unknown);
    forge.open_code();
    assert!(forge.client.has_named("Viewed: src/mill.rs"));
    let asked = |forge: &mut Forge| {
        let reads = forge.reads();
        reads
            .iter()
            .filter(|(method, _)| *method == "filesViewed")
            .count()
    };
    assert_eq!(asked(&mut forge), 1);
    forge.client.click("Timeline");
    forge.show_code();
    forge.read_diffs();
    assert_eq!(asked(&mut forge), 0, "it is not asked at each opening");
}

/// Someone who may only read sees what was marked.
#[test]
fn a_reader_without_the_right_marks_nothing() {
    let mut forge = forge_of(Kind::GitHub);
    let grants = json!({"authenticated": true, "permissions": ["orchestration:read"]});
    forge.app().prs.set_session(&Ok(grants));
    forge.marks = vec![("src/mill.rs".to_owned(), "viewed")];
    forge.open_code();
    forge.asked();
    assert!(forge.shows("1 / 3 viewed"), "{:?}", forge.client.texts());
    forge.client.click_named("Viewed: tests/turning.rs");
    forge.pause();
    assert!(!forge.ticked("Viewed: tests/turning.rs"));
    assert_eq!(forge.writes(), []);
}

/// Once the presses left, nothing is drawn and nothing is asked.
#[test]
fn marks_leave_the_page_at_rest() {
    let mut forge = forge_of(Kind::GitHub);
    forge.open_code();
    forge.client.click_named("Viewed: src/mill.rs");
    forge.pause();
    forge.asked();
    assert!(forge.client.rest() > Duration::from_secs(1));
    assert_eq!(forge.asked().len(), 0);
}
