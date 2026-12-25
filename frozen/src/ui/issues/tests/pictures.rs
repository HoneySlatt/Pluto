//! The issues at each width: no two controls take each other's clicks, and pictures of them for
//! whoever wants to look (`Client::picture`).

use eframe::egui::{Key, Vec2};
use serde_json::{Value, json};

use super::fake::*;

/// Issues with a little of all: long titles, closed ones, labels, people.
fn busy() -> Vec<Value> {
    let closed = |name: &str, reason: &str| {
        json!({"state": {"category": "closed", "name": name, "closeReason": reason},
            "closedAt": "2026-11-30T10:00:00Z"})
    };
    let labels = json!([{"name": "bug", "color": "d73a4a", "description": "Something is broken"},
        {"name": "wind", "color": "0e8a16"}, {"name": "no color"}, {"name": "night"}]);
    let people = json!([{"login": "mary"}, {"login": "zoe", "name": "Zoe"}, {"login": "bot",
        "isBot": true}]);
    vec![
        with(
            entry(ENGINE, 12),
            json!({"title": "The mill stops at night when the wind turns, and nobody hears it \
                until the morning comes", "labels": labels, "assignees": people,
                "commentCount": 42}),
        ),
        with(entry(ENGINE, 13), closed("Closed", "completed")),
        with(entry(ENGINE, 14), closed("Not planned", "not_planned")),
        with(
            entry(ENGINE, 15),
            json!({"author": null, "commentCount": 1}),
        ),
        entry(MILL, 5),
        with(
            entry(MILL, 6),
            json!({"labels": [{"name": "wind", "color": "0e8a16"}]}),
        ),
    ]
}

#[test]
fn the_issues_are_drawn_at_every_width() {
    // One client for every width: the emoji's textures belong to the first one of a process.
    let linear = json!({"tracker": "linear", "host": "linear.app", "scope": "ENG",
        "key": "ENG-7", "projectId": ENGINE, "url": "https://linear.app/x/ENG-7",
        "source": "agent", "linkedAt": AT, "displayKey": "ENG-7", "title": "From Linear"});
    let pull = json!({"host": "github.com", "repository": "ada/engine", "number": 7,
        "url": "https://github.com/ada/engine/pull/7", "source": "manual", "linkedAt": AT,
        "snapshot": {"state": "open", "title": "Turn the mill", "author": {"login": "ada"},
            "syncedAt": AT, "updatedAt": AT, "headBranch": "mill", "baseBranch": "main",
            "additions": 12, "deletions": 3}});
    let named = json!({"pullRequests": [pull],
        "issues": [link(ENGINE, 12), link(ENGINE, 13), linear]});
    let mut desk = Desk::with(Vec2::new(360.0, 900.0), capabilities(), named);
    desk.held = busy();
    desk.page = 3;
    desk.candidates = json!({"truncated": true, "labels": [{"name": "bug", "color": "d73a4a"},
        {"name": "wind", "color": "0e8a16"}, {"name": "no color"}],
        "assignees": [{"id": "1", "login": "mary", "name": "Mary"}]});
    desk.threads = json!([{"id": "t", "title": "Mend the mill", "archivedAt": null,
        "settled": false}, {"id": "gone", "title": "An older try", "archivedAt": AT,
        "settled": false}]);
    let body = "It stops **every night**.\n\n- [x] The wheel\n- [ ] The sails\n\n\
        ```rust\nfn turn(way: Way) {}\n```\n\n![the sails](https://pictures.example/1.png)\n\n\
        See [the notes](https://notes.example/mill) and `src/mill.rs`.";
    desk.details
        .insert("#12".into(), json!({"body": body, "writable": false}));
    if std::env::var("PLUTO_SETTINGS_SNAPSHOT_DIR").is_ok() {
        // The emoji's font loads on a thread of its own.
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    let title = busy()[0]["title"].as_str().unwrap().to_owned();
    let row = format!("#12 {title}, Open");
    for width in [360.0, 720.0, 1440.0] {
        desk.client.harness.set_size(Vec2::new(width, 900.0));
        desk.app().forget_issues();
        desk.app().issues.cache.narrow(Default::default());
        let filters = pluto_core::issues::list::Filters {
            which: pluto_core::issues::list::Which::All,
            ..Default::default()
        };
        desk.app().issues.cache.narrow(filters);
        desk.app().sidebar_open = width > 720.0;
        desk.slow = vec!["issues.list"];
        desk.open_page();
        desk.client.picture("loading");
        desk.arrive(false);
        desk.client.picture("list");
        desk.client.click_named("Filters, 1 set");
        desk.serve();
        desk.client.picture("filters");
        desk.client.click_named("Labels, Any");
        desk.client.picture("labels");
        desk.client.press(Key::Escape);
        desk.client.press(Key::Escape);
        desk.client.click_named("Filter by tracker: All");
        desk.client.picture("trackers");
        desk.client.press(Key::Escape);
        desk.client.click_named(&row);
        desk.serve();
        desk.client.steps(3);
        desk.client.picture("beside");
        desk.client.click_named("Link to thread");
        desk.client.picture("threads");
        desk.client.press(Key::Escape);
        desk.client.click_named("Collapse issue panel");

        let why = "GitLab CLI is not signed in. Run glab auth login, then retry.";
        let unusable = json!({"configured": false, "detail": why});
        desk.trackers.insert("gitlab.example".into(), unusable);
        desk.errors = vec![
            json!({"projectId": ENGINE, "projectTitle": "Engine (bob/engine)",
            "message": "HTTP 502: the tracker did not answer in time."}),
        ];
        desk.client.click_named("Refresh issues");
        desk.serve();
        desk.client.picture("troubles");
        desk.trackers.clear();
        desk.errors.clear();
        desk.refuses
            .insert("issues.list", "The tracker is busy.".into());
        desk.app().forget_issues();
        desk.client.steps(2);
        desk.serve();
        desk.client.picture("refused");
        desk.refuses.clear();

        desk.app().page = None;
        desk.app().show_linked_pull_requests();
        desk.client.steps(3);
        desk.serve();
        desk.client.picture("linked");
        desk.client.click_named(&row);
        desk.serve();
        desk.client.steps(3);
        desk.client.picture("tab");
        *desk.app().panel_mut().unwrap() = Default::default();
    }
}

#[test]
fn an_older_server_is_told_at_every_width() {
    let mut desk = Desk::with(Vec2::new(360.0, 900.0), json!({}), json!({}));
    for width in [360.0, 720.0, 1440.0] {
        desk.client.harness.set_size(Vec2::new(width, 900.0));
        desk.app().sidebar_open = width > 720.0;
        desk.open_page();
        desk.client.picture("older");
        // Whole, in the window, in the place of the list.
        let window = desk.client.harness.ctx.content_rect();
        for words in [
            "Issues unavailable",
            "This server is older and does not read issues. Update it first.",
        ] {
            let texts = desk.client.texts();
            let said = texts.iter().find(|one| one.0 == words);
            let (_, place) = said.unwrap_or_else(|| panic!("{words} at {width}: {texts:?}"));
            assert!(
                window.contains_rect(*place),
                "{words} at {width}: {place:?}"
            );
        }
        assert!(!desk.client.has_named("Search issues"), "at {width}");
        assert_eq!(desk.asked(), [], "at {width}");
        desk.app().page = None;
        desk.client.steps(2);
        assert!(!desk.shows("Issues unavailable"), "at {width}");
    }
}
