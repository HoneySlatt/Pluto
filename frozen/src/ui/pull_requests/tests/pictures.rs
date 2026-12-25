//! The page at each width: no two of its controls take each other's clicks, and pictures of it for
//! whoever wants to look (`Client::picture`).

use super::diffs::*;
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

/// The page of one that its reader may act on, with what it asks and what it says of its writes.
#[test]
fn the_actions_are_drawn_at_every_width() {
    let mut forge = Forge::acting(Kind::GitHub, Vec2::new(360.0, 900.0));
    if std::env::var("PLUTO_SETTINGS_SNAPSHOT_DIR").is_ok() {
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    for width in [360.0, 720.0, 1440.0] {
        let (detail, activity) = busy(Kind::GitHub);
        let more = json!({"baseComparison": "behind", "behindBy": 3,
            "workflowApprovalsRequired": 2, "checks": [], "observedAt": 1_000_000.0});
        let own = with(with(Kind::GitHub.own(12), detail), more);
        let rights = Kind::GitHub.own(12);
        let own = with(own, json!({"capabilities": rights["capabilities"]}));
        forge.held.insert(12, (own, activity));
        *forge.app().panel_mut().unwrap() = Default::default();
        forge.app().prs.cache.forget();
        forge.app().prs.views.clear();
        forge.app().prs.writes = Writes::default();
        forge.refuses.clear();
        forge.client.harness.set_size(Vec2::new(width, 900.0));
        forge.client.steps(3);
        forge.open(12);
        forge.client.picture("acts-top");
        forge.client.click_named("Pull request actions");
        forge.client.picture("acts-menu");
        forge.client.press(egui::Key::Escape);
        forge.client.click("Merge");
        forge.serve();
        forge.client.picture("acts-merge");
        forge.change(json!({"baseBranch": "release"}));
        forge.read_again();
        forge.client.picture("acts-target");
        forge.client.press(egui::Key::Escape);
        forge.client.click("Approve workflows to run");
        forge.client.picture("acts-armed");
        forge.client.press(egui::Key::Escape);
        let refusal = "Required status check \"build\" is failing. Ask an administrator.";
        forge
            .refuses
            .insert("pullRequests.runAction", refusal.into());
        forge.client.click("Update branch");
        forge.serve();
        forge.client.harness.set_size(Vec2::new(width, 2600.0));
        forge.client.steps(3);
        forge.client.click("Your review");
        forge.client.click("Reply");
        forge.client.steps(2);
        forge.client.picture("acts-whole");
        forge.client.click("Cancel");
        forge.client.click("Your review");
        forge.client.click_named("Request a review");
        forge.serve();
        forge.client.steps(2);
        forge.client.click("bob");
        forge.client.picture("acts-people");
        forge.client.press(egui::Key::Escape);
        forge.serve();
        forge.client.click_named("Edit title");
        forge.client.click_named("Edit description");
        forge.client.steps(2);
        forge.client.picture("acts-edit");
        forge.client.click("Cancel");
        forge.client.click("Cancel");
        forge.client.click_named("Add a reaction");
        forge.client.steps(2);
        forge.client.picture("acts-feelings");
        forge.client.press(egui::Key::Escape);
        // A label picked and a title changed by somebody else, with a comment on its way.
        forge.client.click_named("Comment on this pull request");
        forge.client.type_text("Fine");
        forge.slow = vec!["pullRequests.comment"];
        forge.client.click("Comment");
        forge.serve();
        forge.client.click_named("Change labels");
        forge.serve();
        forge.client.click("wind");
        forge.client.press(egui::Key::Escape);
        forge.client.click_named("Edit title");
        forge.change(json!({"title": "Turn the mill the other way"}));
        forge.read_again();
        forge.client.picture("acts-waits");
        forge.client.click_named("Title");
        forge.client.press(egui::Key::Escape);
        forge.arrive(false);
        forge.writes();
    }
}

/// What is said on the lines of a diff: a conversation, one that has no line there, a comment that
/// waits, the form that writes one, and the review that they go with.
#[test]
fn the_comments_on_lines_are_drawn_at_every_width() {
    let mut forge = Forge::acting(Kind::GitHub, Vec2::new(360.0, 900.0));
    let (_, activity) = forge.held.get_mut(&12).unwrap();
    let said = |id: &str, by: &str, body: &str| {
        with(
            comment(id, by, "09:00", body),
            json!({"kind": "review-comment"}),
        )
    };
    let first = "Why **twice** the wind? It turns `mill` fast enough when it blows from the north.";
    activity["reviewThreads"] = json!([
        {"id": "T", "path": "src/mill.rs", "line": 11, "side": "right", "isResolved": false,
            "isOutdated": false, "comments": [said("a", "bob", first),
                said("b", "ada", "The sails are small.")]},
        {"id": "U", "path": "src/mill.rs", "line": 400, "isResolved": false, "isOutdated": true,
            "comments": [said("c", "eve", "A name would help.")]},
    ]);
    Diffs::always(&mut forge, small());
    for width in [360.0, 720.0, 1440.0] {
        *forge.app().panel_mut().unwrap() = Default::default();
        forge.app().prs.views.clear();
        forge.app().diff_split = false;
        forge.client.harness.set_size(Vec2::new(width, 900.0));
        forge.client.steps(3);
        forge.open_code();
        forge.client.click("src/mill.rs");
        forge.client.steps(10);
        let write_on = |forge: &mut Forge, code: &str, words: &str| {
            let texts = forge.client.texts();
            let line = texts
                .iter()
                .find(|(text, _)| text.contains(code))
                .expect("the line")
                .1;
            forge
                .client
                .click_at(line.left_center() - Vec2::new(24.0, 0.0));
            forge.client.type_text(words);
            forge.client.steps(6);
        };
        write_on(&mut forge, "let wind", "Where does it come from?");
        forge.client.picture("lines-form");
        forge.client.click("Add to review");
        forge.client.steps(6);
        forge.client.picture("lines-waiting");
        forge.app().panel_mut().unwrap().maximized = true;
        forge.app().diff_split = width > 1000.0;
        forge.client.steps(10);
        forge.client.picture("lines-wide");
        forge.client.click("Review (1)");
        forge.client.steps(10);
        forge.client.picture("lines-review");
        forge.client.click_named("Discard this comment");
        forge.app().panel_mut().unwrap().maximized = false;
    }
}

/// What a pull request changes: folded, open, as a tree, split, and with what may be missing.
#[test]
fn the_code_is_drawn_at_every_width() {
    let mut forge = Forge::acting(Kind::GitHub, Vec2::new(360.0, 900.0));
    let long = "let the_wind = Some(\"north\".to_owned()).filter(|wind| !wind.is_empty()); ";
    let body = format!(
        "@@ -1,4 +1,6 @@ impl Mill {{\n use std::time::Duration;\n \n-fn turn(speed: u32) {{\n\
         +fn turn(speed: u32, wind: &str) {{\n+    {}\n+    println!(\"turning at {{speed}}\");\n \
         }}\n@@ -80,2 +82,2 @@\n-    mill.stop()\n+    mill.stop().await\n",
        long.repeat(3)
    );
    let patch = [
        patch_of("src/mill/turning.rs", &body),
        patch_of("src/mill/tests.rs", HUNK),
        patch_of(
            "docs/a rather long name for a page about how the wind turns the mill.md",
            HUNK,
        ),
        "diff --git a/logo.png b/logo.png\nindex 1..2 100644\n\
         Binary files a/logo.png and b/logo.png differ\n"
            .to_owned(),
        patch_of("assets/huge.json", ""),
    ];
    let mut said = page(&patch.concat());
    said["truncated"] = json!(true);
    said["withheldFilesReadable"] = json!(true);
    said["omittedFileStats"] = json!([{"path": "assets/huge.json", "additions": 90_000,
        "deletions": 3}]);
    Diffs::always(&mut forge, said);
    forge.marks = vec![
        ("src/mill/tests.rs".to_owned(), "viewed"),
        ("src/mill/turning.rs".to_owned(), "dismissed"),
    ];
    for width in [360.0, 720.0, 1440.0] {
        *forge.app().panel_mut().unwrap() = Default::default();
        forge.app().prs.views.clear();
        forge.app().prs.tree = false;
        forge.app().diff_split = false;
        forge.client.harness.set_size(Vec2::new(width, 900.0));
        forge.client.steps(3);
        forge.open_code();
        forge.client.picture("code-folded");
        forge.client.click("assets/huge.json");
        forge.client.click("src/mill/turning.rs");
        forge.client.steps(20);
        forge.client.picture("code-open");
        forge.app().panel_mut().unwrap().maximized = true;
        forge.client.steps(3);
        forge.app().prs.tree = true;
        forge.app().diff_split = width > 1000.0;
        forge.client.steps(20);
        forge.client.picture("code-tree");
        forge.app().panel_mut().unwrap().maximized = false;
    }
}
