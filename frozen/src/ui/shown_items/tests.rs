use eframe::egui::{Key, Pos2, Rect, Vec2};
use serde_json::{Value, json};

use super::*;
use crate::ui::settings_parts::testing::Client;
use crate::ui::typography::APPEARANCE_PAGE;

/// Pluto's card before anyone edits it: all of them.
const DEFAULT: RowItems = RowItems {
    project_icon: true,
    project_name: true,
    branch: true,
    terminals: true,
    pull_request: true,
    provider: true,
    time: true,
};

fn default_layout() -> Value {
    json!({"top": ["projectIcon", "projectName", "spacer", "time"], "middle": ["title"],
        "bottom": ["environment:wide", "branch:wide", "spacer", "terminals", "subagents",
            "pullRequest", "issues", "agents"],
        "hidden": []})
}

/// T3's own default, without the branch.
fn t3_layout() -> Value {
    json!({"top": ["projectIcon", "projectName", "spacer", "time"], "middle": ["title"],
        "bottom": ["environment:wide", "spacer", "terminals", "subagents", "pullRequest", "issues",
            "agents"],
        "hidden": ["branch:wide"]})
}

#[test]
fn a_layout_that_is_absent_or_unreadable_is_the_default() {
    for layout in [
        Value::Null,
        json!({}),
        json!([]),
        json!("top"),
        json!({"top": "time", "hidden": 3}),
        json!({"top": [], "middle": [], "hidden": []}),
        json!({"hidden": [null, 4, {"id": "time"}]}),
        default_layout(),
    ] {
        assert_eq!(RowItems::of(&layout), DEFAULT, "{layout}");
    }
}

#[test]
fn a_saved_layout_says_what_the_cards_show() {
    let layout = json!({"top": ["title", "branch:compact", "weather"],
        "hidden": ["time", "title", "projectIcon", "terminals:none", "branch"], "sides": ["agents"]});
    let shown = RowItems {
        // The first line that names an item has it.
        branch: true,
        time: false,
        project_icon: false,
        terminals: false,
        // Named nowhere: they show.
        ..DEFAULT
    };
    assert_eq!(RowItems::of(&layout), shown);
    assert!(!hidden(&layout, "title"), "every row needs its title");
}

#[test]
fn an_item_is_hidden_and_shown_as_t3_saves_it() {
    let mut without_time = default_layout();
    without_time["top"] = json!(["projectIcon", "projectName", "spacer"]);
    without_time["hidden"] = json!(["time"]);
    assert_eq!(with_row_item(&json!({}), "time", false), without_time);
    // Back to the default, which later versions may change.
    assert_eq!(with_row_item(&without_time, "time", true), json!({}));

    // T3 saves nothing for its own default, which is not Pluto's: here it is a choice.
    assert_eq!(with_row_item(&json!({}), "branch", false), t3_layout());
    assert_eq!(with_row_item(&t3_layout(), "branch", true), json!({}));
    let other = with_row_item(&t3_layout(), "time", false);
    assert_eq!(with_row_item(&other, "time", true), t3_layout());

    // Each item goes and comes back alone.
    for (id, _) in ROW_ITEMS {
        let shown = !hidden(&Value::Null, id);
        let other = with_row_item(&json!({}), id, !shown);
        for (each, _) in ROW_ITEMS {
            let changed = each == id && id != TITLE;
            let was = hidden(&Value::Null, each);
            assert_eq!(hidden(&other, each) != was, changed, "{each} after {id}");
        }
        assert_eq!(with_row_item(&other, id, shown), json!({}), "{id}");
    }
    // Nothing to change.
    assert_eq!(with_row_item(&json!({}), "time", true), json!({}));
}

/// What another version or T3's own editor saved stays where it was.
#[test]
fn what_is_not_understood_stays_in_the_layout() {
    let saved = json!({"top": ["title:wrap", "weather:sunny", "time", 7], "middle": [],
        "bottom": ["spacer", "agents", "spacer", "branch:compact"], "hidden": ["issues"],
        "keep": ["middle", "bottom"], "sides": {"left": ["agents"]}});
    let hidden = with_row_item(&saved, "branch", false);
    assert_eq!(
        hidden,
        json!({"top": ["title:wrap", "weather:sunny", "time", 7, "projectIcon", "projectName"],
            "middle": [],
            "bottom": ["spacer", "agents", "spacer", "environment:wide", "terminals", "subagents",
                "pullRequest"],
            "hidden": ["issues", "branch:compact"], "keep": ["middle", "bottom"],
            "sides": {"left": ["agents"]}})
    );
    // It comes back with its form.
    let shown = with_row_item(&hidden, "branch", true);
    let at = shown["bottom"].as_array().unwrap();
    assert!(at.contains(&json!("branch:compact")), "{shown}");
    assert_eq!(shown["hidden"], json!(["issues"]));
}

/// A line that is no list says nothing of the card, and is not the client's to throw away.
#[test]
fn a_line_that_cannot_be_read_is_never_overwritten() {
    let saved = json!({"top": "time", "middle": {"items": ["title"]}, "bottom": ["agents"]});
    let hidden = with_row_item(&saved, "agents", false);
    for line in ["top", "middle"] {
        assert_eq!(hidden[line], saved[line], "{line}");
    }
    assert_eq!(hidden["hidden"], json!(["agents"]));
    let hidden = with_row_item(&hidden, "time", false);
    assert_eq!(hidden["hidden"], json!(["agents", "time"]));
    // Its line cannot take it back: named nowhere, it shows all the same.
    let shown = with_row_item(&hidden, "time", true);
    assert!(RowItems::of(&shown).time, "{shown}");
    assert_eq!(shown["top"], json!("time"));
    assert_eq!(shown["hidden"], json!(["agents"]));
    // Nor is what remains the default, which would drop it.
    let mut other = default_layout();
    other["hidden"] = json!(["terminals"]);
    other["top"] = json!(4);
    let shown = with_row_item(&other, "terminals", true);
    assert_eq!(shown["top"], json!(4));

    // Nowhere to hide it: the layout stays as it is.
    for saved in [
        json!({"top": ["time"], "hidden": {"time": true}}),
        json!({"hidden": 3}),
        json!(["time"]),
        json!("compact"),
    ] {
        assert_eq!(with_row_item(&saved, "time", false), saved);
    }
    for saved in [json!(["branch"]), json!(true)] {
        assert_eq!(with_detail(&saved, "branch", false), saved);
    }
}

/// The menu does not look dead then.
#[test]
fn a_choice_that_cannot_be_saved_says_so() {
    const SAID: &str = "Choice not saved";
    for (key, id, kept) in [
        (ROW_LAYOUT, "time", json!({"hidden": 3})),
        (DETAILS, "branch", json!("all")),
    ] {
        let mut client = page();
        client.app().client_settings[key] = kept.clone();
        client.app().toggle_shown(key, id);
        client.steps(2);
        assert_eq!(client.app().client_settings[key], kept);
        assert!(client.shows(SAID), "{key}");
    }
    let mut client = page();
    client.app().toggle_shown(ROW_LAYOUT, "time");
    client.app().toggle_shown(DETAILS, "branch");
    client.steps(2);
    assert!(!client.shows(SAID));
}

#[test]
fn a_cards_last_line_needs_something_to_say() {
    let thread = |fields: Value| -> Thread {
        let mut raw = json!({"id": "t", "projectId": "p"});
        let given = fields.as_object().unwrap().clone();
        raw.as_object_mut().unwrap().extend(given);
        serde_json::from_value(raw).unwrap()
    };
    let linked = json!({"pullRequests": [{"number": 7, "state": "open",
        "url": "https://e.test/pull/7", "repository": "o/r"}]});
    let (bare, linked) = (thread(json!({})), thread(linked));
    let branch = thread(json!({"branch": "main", "worktreePath": "/srv/trees/fix"}));
    // The branch's line is there for every card.
    assert!(DEFAULT.has_details(&bare, false) && DEFAULT.has_details(&branch, false));
    let all = RowItems {
        branch: false,
        ..DEFAULT
    };
    assert!(!all.has_details(&bare, false) && !all.has_details(&branch, false));
    for (thread, terminal, without) in [
        (
            &bare,
            true,
            RowItems {
                terminals: false,
                ..all
            },
        ),
        (
            &linked,
            false,
            RowItems {
                pull_request: false,
                ..all
            },
        ),
    ] {
        assert!(all.has_details(thread, terminal));
        assert!(!without.has_details(thread, terminal), "{without:?}");
    }
}

#[test]
fn the_details_keep_only_what_differs_from_the_default() {
    let shown = |kept: &Value| DETAIL_ITEMS.map(|(id, _)| detail_shows(kept, id));
    for kept in [
        Value::Null,
        json!({}),
        json!([]),
        json!({"branch": "no", "lineage": null, "weather": false}),
    ] {
        assert_eq!(shown(&kept), [true; 7], "{kept}");
    }
    let kept = with_detail(&Value::Null, "branch", false);
    assert_eq!(kept, json!({"branch": false}));
    assert_eq!(shown(&kept), [true, false, true, true, true, true, true]);
    assert_eq!(with_detail(&kept, "branch", true), json!({}));
    // What Pluto's card does not have, or does not know, is kept.
    let more = json!({"usage": true, "weather": [1], "lineage": false});
    let mut wanted = more.clone();
    wanted["branch"] = json!(false);
    assert_eq!(with_detail(&more, "branch", false), wanted);
    // The workspace was split from the environment.
    let split = json!({"environment": false});
    assert_eq!(shown(&split), [false, true, true, true, true, true, true]);
    let back = with_detail(&split, "workspace", true);
    assert_eq!(back, json!({"environment": false, "workspace": true}));
    assert_eq!(with_detail(&back, "workspace", false), split);
    // And the repositories from the Git actions.
    let split = json!({"gitActions": false});
    assert_eq!(shown(&split), [true, true, false, true, true, true, true]);
    let back = with_detail(&split, "repositories", true);
    assert_eq!(back, json!({"gitActions": false, "repositories": true}));
}

fn page() -> Client {
    let mut client = Client::new("shown", Vec2::new(1440.0, 1000.0), None);
    client.open(APPEARANCE_PAGE);
    client.steps(3);
    client
}

#[test]
fn the_menu_stays_open_and_says_how_many_show() {
    let mut client = page();
    assert!(client.shows("Thread details") && client.shows("Sidebar thread rows"));
    client.click("8 of 8 on");
    for (_, label) in ROW_ITEMS {
        assert!(client.shows(label), "{label}");
    }
    client.click("Provider");
    assert!(client.shows("7 of 8 on") && client.shows("Reset to default"));
    client.click("Branch and worktree");
    assert!(client.shows("6 of 8 on"));
    let items = client.app().row_items();
    assert!(!items.branch && !items.provider);
    // The title cannot go.
    client.click("Thread title");
    assert!(client.shows("6 of 8 on") && client.shows("Reset to default"));
    client.click("Reset to default");
    assert_eq!(client.app().client_settings[ROW_LAYOUT], json!({}));
    assert!(client.shows("8 of 8 on") && !client.shows("Reset to default"));
    // At the default there is nothing to put back.
    client.click("8 of 8 on");
    client.click("Reset to default");
    assert!(client.shows("Reset to default"), "it does nothing");
    client.press(Key::Escape);
    assert!(!client.shows("Reset to default"));
    assert!(
        client.app().settings_page.is_some(),
        "Escape closed the menu alone"
    );

    client.click("7 of 7 on");
    client.click("Automations");
    assert!(client.shows("6 of 7 on"));
    let settings = &client.app().client_settings;
    assert_eq!(settings[DETAILS], json!({"automations": false}));
    assert_eq!(settings[ROW_LAYOUT], json!({}));
}

/// A layout that T3 would take for its default is not the one here: it stays as it was saved.
#[test]
fn t3s_default_is_a_choice() {
    let mut client = page();
    client.app().client_settings[ROW_LAYOUT] = t3_layout();
    client.steps(2);
    assert!(client.shows("7 of 8 on") && !client.app().row_items().branch);
    client.click("7 of 8 on");
    client.click("Provider");
    client.click("Provider");
    assert_eq!(client.app().client_settings[ROW_LAYOUT], t3_layout());
    client.click("Reset to default");
    assert_eq!(client.app().client_settings[ROW_LAYOUT], json!({}));
    assert!(client.app().row_items().branch);
}

#[test]
fn the_menu_is_used_from_the_keyboard() {
    let mut client = page();
    let name = "Sidebar thread rows";
    for _ in 0..80 {
        if client.focused().as_deref() == Some(name) {
            break;
        }
        client.press(Key::Tab);
    }
    assert_eq!(client.focused().as_deref(), Some(name));
    client.press(Key::Enter);
    assert!(client.shows("Provider"));
    for _ in 0..80 {
        if client.focused().as_deref() == Some("Provider") {
            break;
        }
        client.press(Key::Tab);
    }
    client.press(Key::Space);
    assert!(!client.app().row_items().provider);
    assert_eq!(client.focused().as_deref(), Some("Provider"));
    client.press(Key::Space);
    assert!(client.app().row_items().provider);
    client.press(Key::Escape);
    assert!(!client.shows("Provider") && client.app().settings_page.is_some());
}

/// The choices are saved with the settings and read again; the file of a later version keeps what
/// it added to them.
#[test]
fn the_choices_are_kept_with_the_settings() {
    let folder = std::env::temp_dir().join(format!("pluto-shown-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("client-settings.json");
    let saved = json!({DETAILS: {"weather": true, "branch": false},
        ROW_LAYOUT: {"hidden": ["time", "weather"]}});
    std::fs::write(&path, saved.to_string()).unwrap();
    let mut client = page();
    client.app().client_settings = crate::ui::settings::load_client_settings(Some(&path));
    client.app().client_settings_path = Some(path.clone());
    client.steps(2);
    assert!(client.shows("7 of 8 on") && client.shows("6 of 7 on"));
    client.app().toggle_shown(DETAILS, "lineage");
    client.app().toggle_shown(ROW_LAYOUT, "agents");
    let wanted = client.app().client_settings.clone();
    let late = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let read = crate::ui::settings::load_client_settings(Some(&path));
        if read == wanted {
            break;
        }
        assert!(std::time::Instant::now() < late, "{read}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let details = json!({"weather": true, "branch": false, "lineage": false});
    assert_eq!(wanted[DETAILS], details);
    assert_eq!(
        wanted[ROW_LAYOUT]["hidden"],
        json!(["time", "weather", "agents"])
    );
    std::fs::remove_dir_all(&folder).unwrap();
}

/// The details card of the thread "t", on a branch: it has a parent, a side chat and a server that
/// its terminal started.
fn card(kept: Value) -> Client {
    let mut client = Client::new("scheduled", Vec2::new(1440.0, 1000.0), None);
    let at = "2026-12-01T10:00:00Z";
    let row = |id: &str, title: &str, lineage: Value| {
        json!({"id": id, "projectId": "p", "title": title, "createdAt": at, "updatedAt": at,
            "branch": "topic/fix", "worktreePath": "/srv/trees/build", "lineage": lineage,
            "modelSelection": {"instanceId": "codex", "model": "gpt"}})
    };
    let child = |parent: &str, side: bool| {
        json!({"parentThreadId": parent, "relationshipToParent": "fork", "rootThreadId": "parent",
            "sideChat": side})
    };
    let config = json!({"type": "snapshot", "config": {"settings": {}, "providers": []}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2,
        "projects": [{"id": "p", "title": "App", "workspaceRoot": "/srv/app"}],
        "threads": [row("parent", "Where it began", json!({"rootThreadId": "parent"})),
            row("t", "Fix the build", child("parent", false)),
            row("side", "A question aside", child("t", true))]}});
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": "t"}, "turnItems": [], "visibleTurnItems": [], "runtimeRequests": []}});
    let app = client.app();
    app.load_offline(&config, &shell).expect("the shell loads");
    app.client_settings[DETAILS] = kept;
    app.select_thread(Some("t".into()));
    app.state.thread("t", &detail).expect("the thread loads");
    client.steps(4);
    client.sent();
    client.app().discovered_servers = vec![json!({"host": "localhost", "port": 5173,
        "url": "http://localhost:5173/", "processName": "vite", "pid": 7,
        "terminal": {"threadId": "t", "terminalId": "one"}})];
    client.app().open_menu = Some(crate::ui::thread_details::MENU.into());
    client.steps(2);
    client
}

fn follows_tasks(client: &mut Client) -> bool {
    use crate::ui::settings_parts::testing::Sent;
    let sent = client.sent();
    let follows = |sent: &Sent| matches!(sent, Sent::Stream("scheduledTasks.subscribe", ..));
    sent.iter().any(follows)
}

#[test]
fn the_details_card_has_only_what_is_chosen() {
    let all = [
        "build",
        "topic/fix",
        "Servers",
        "Lineage",
        "Where it began",
        "Side chats",
        "A question aside",
    ];
    // The composer, at the bottom, names the branch too, and the sidebar the parent.
    let place = Rect::from_min_max(Pos2::new(1000.0, 0.0), Pos2::new(1440.0, 600.0));
    let shown = |client: &Client| {
        let mut texts = client.texts();
        texts.retain(|(_, rect)| place.contains_rect(*rect));
        all.map(|text| texts.iter().any(|(shown, _)| shown == text))
    };
    let mut client = card(json!({}));
    assert_eq!(shown(&client), [true; 7]);
    assert!(follows_tasks(&mut client));
    for (hidden, left) in [
        ("workspace", [false, true, true, true, true, true, true]),
        ("branch", [true, false, true, true, true, true, true]),
        ("servers", [true, true, false, true, true, true, true]),
        ("automations", [true; 7]),
        ("lineage", [true, true, true, false, false, true, true]),
        ("sideChats", [true, true, true, true, true, false, false]),
    ] {
        let mut client = card(json!({hidden: false}));
        assert_eq!(shown(&client), left, "without {hidden}");
        assert!(!client.shows("Choose what to show"));
        assert_eq!(
            follows_tasks(&mut client),
            hidden != "automations",
            "{hidden}"
        );
    }
}

/// An emptied card leads to where it is filled again.
#[test]
fn an_empty_details_card_leads_to_its_choices() {
    let none = json!({"workspace": false, "branch": false, "repositories": false,
        "servers": false, "automations": false, "lineage": false, "sideChats": false});
    let mut client = card(none);
    assert!(client.shows("Choose what to show") && !client.shows("Lineage"));
    client.picture("details-card-empty");
    client.click("Choose what to show");
    client.steps(4);
    assert_eq!(client.app().settings_page, Some(APPEARANCE_PAGE));
    assert!(client.shows("0 of 7 on") && client.app().open_menu.is_none());
}

/// The pictures, for whoever wants to look at them; and no two controls have one id.
#[test]
fn the_choices_are_drawn_at_every_width() {
    let mut client = page();
    let mut details = card(json!({}));
    for width in [360.0, 720.0, 1440.0] {
        for client in [&mut client, &mut details] {
            client.harness.set_size(Vec2::new(width, 900.0));
            client.steps(4);
        }
        for row in ["sidebar-row-layout", "thread-details-items"] {
            client.app().open_menu = Some(format!("settings-choices:{row}"));
            client.steps(2);
            assert!(client.shows("Reset to default"), "{row} at {width}");
            client.picture(row);
        }
        assert!(details.shows("Lineage"), "the card at {width}");
        details.picture("details-card");
    }
}
