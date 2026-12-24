//! The page at each width: no two of its controls take each other's clicks, and pictures of it for
//! whoever wants to look (`Client::picture`).

use super::fake::*;
use super::reading::busy;
use super::*;
use eframe::egui::Vec2;

#[test]
fn the_page_is_drawn_at_every_width() {
    // One client for every width: the emoji's textures belong to the first one of a process.
    let mut forge = Forge::new(Kind::GitHub, Vec2::new(360.0, 900.0));
    forge.held.insert(12, busy(Kind::GitHub));
    let merged = json!({"state": "merged", "mergedAt": "2026-12-03T10:00:00Z", "body": "",
        "mergedBy": {"login": "eve"}, "visibility": "private",
        "headRepositoryNameWithOwner": "bob/engine"});
    let (detail, activity) = busy(Kind::GitHub);
    let merged = with(
        with(detail, merged),
        json!({"number": 13, "url": Kind::GitHub.url(13)}),
    );
    forge.held.insert(13, (merged, activity));
    // Images wherever a text may have one, each of a host that is not the forge's.
    let images = "[![CI](https://ci.example/badge.svg)](https://ci.example/run) \
        [![docs](https://docs.example/badge.svg)](https://docs.example/)\n\n\
        Before the change:\n![one](https://pictures.example/1.png)\n\
        ![](https://pictures.example/2.png)\n\n- first ![item](https://pictures.example/3.png)\n\
        - second\n\n| Before | After |\n|---|---|\n\
        | ![before](https://pictures.example/4.png) | the new ![after](https://pictures.example/5.png) |\n\n\
        > quoted ![shot](https://pictures.example/6.png)\n\nAnd ![broken](mill.png) the last words.";
    let detail = with(Kind::GitHub.detail(16), json!({"body": images}));
    let activity = Kind::GitHub.activity(16);
    forge.held.insert(16, (detail, activity));
    if std::env::var("PLUTO_SETTINGS_SNAPSHOT_DIR").is_ok() {
        // The emoji's font loads on a thread of its own.
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    for width in [360.0, 720.0, 1440.0] {
        forge.client.harness.set_size(Vec2::new(width, 900.0));
        forge.client.steps(3);
        forge.open(12);
        forge.client.click("Summary");
        forge.client.picture("summary");
        forge.client.harness.set_size(Vec2::new(width, 1800.0));
        forge.client.steps(3);
        forge.client.picture("summary-whole");
        forge.client.click("Timeline");
        forge.client.steps(3);
        forge.client.picture("timeline");
        forge.client.harness.set_size(Vec2::new(width, 900.0));
        forge.client.steps(3);
        forge.client.click_named("Pull request actions");
        forge.client.picture("menu");
        forge.client.press(egui::Key::Escape);
        forge.open(16);
        forge.client.harness.set_size(Vec2::new(width, 1400.0));
        forge.client.picture("images");
        forge.client.harness.set_size(Vec2::new(width, 900.0));
        forge.open(13);
        forge.client.picture("merged");
        forge.app().panel_mut().unwrap().maximized = true;
        forge.client.steps(3);
        forge.client.click_named("Checks");
        forge.client.picture("maximized");
        forge.app().panel_mut().unwrap().maximized = false;
        forge.refuses.insert(
            "pullRequests.detail",
            "The tool this host is read through is not installed or set up. Install gh.".into(),
        );
        forge.open(14);
        assert!(forge.shows("Open settings"), "{width}");
        forge.client.picture("refused");
        forge.refuses.clear();
        forge.slow = vec!["pullRequests.detail", "pullRequests.activity"];
        forge.open(15);
        forge.client.picture("loading");
        forge.slow.clear();
        forge.waiting.clear();
        let panel = forge.app().panel_mut().unwrap();
        *panel = Default::default();
        panel.open = true;
        forge.client.steps(3);
        forge.client.picture("launcher");
        *forge.app().panel_mut().unwrap() = Default::default();
        forge.app().open_pull_requests();
        forge.client.steps(3);
        forge.serve();
        forge.client.picture("list");
        let row = "#12 Turn the mill the other way when the wind does, Open";
        forge.client.click_named(row);
        forge.serve();
        forge.client.picture("beside");
        forge.app().prs.panel = false;
        forge.app().page = None;
    }
}
