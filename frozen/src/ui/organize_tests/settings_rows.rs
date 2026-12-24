//! The rows of groups, tags and snooze options in Settings → General, and what leads to them.

use super::*;

const ROWS: [(&str, &str); 4] = [
    ("snooze-options", "Snooze options"),
    ("thread-groups", "Thread groups"),
    ("thread-group-tint", "Group color background"),
    ("hide-tagged-threads", "Hide tagged threads"),
];

#[test]
fn the_settings_of_automatic_settling_stay_together() {
    let mut settings = settings();
    settings["sidebarAutoSettleAfterDays"] = json!(3);
    settings["sidebarAutoSettleKeepPullRequests"] = json!(false);
    let mut capabilities = capabilities();
    capabilities["threadAutoSettlementScope"] = json!(true);
    let size = Vec2::new(1440.0, 2400.0);
    let mut client = Client::with(size, settings, capabilities, threads());
    client.open_general();
    let tops: Vec<f32> = [
        "Days of inactivity before auto-settle",
        "Keep threads with a PR",
        "Thread groups",
        "Hide tagged threads",
        "Snooze options",
    ]
    .iter()
    .map(|title| client.find(title).top())
    .collect();
    assert!(tops.is_sorted(), "{tops:?}");
}

#[test]
fn a_rows_layers_tell_where_its_value_comes_from() {
    let mut on = with_options(json!([after(60)]));
    on["threadGroupsEnabled"] = json!(true);
    on["hideTaggedThreads"] = json!(true);
    let mut client = general(on);
    let mut values = |id: &str| {
        client.app().open_menu = Some(format!("setting-inheritance:{id}"));
        client.harness.run_steps(3);
        let texts = client.texts();
        let line = |label: &str| {
            let (_, name) = texts.iter().rfind(|(text, _)| text == label)?;
            let beside = texts.iter().rfind(|(text, rect)| {
                text != label
                    && rect.left() > name.right()
                    && (rect.center().y - name.center().y).abs() < 4.0
            });
            beside.map(|(text, _)| text.clone())
        };
        (line("Environment"), line("Default"))
    };
    let told = |environment: &str, default: &str| {
        let text = |value: &str| Some(value.to_owned());
        (text(environment), text(default))
    };
    assert_eq!(values("thread-groups"), told("On", "Off"));
    assert_eq!(values("hide-tagged-threads"), told("On", "Off"));
    assert_eq!(values("snooze-options"), told("1 item", "5 items"));

    let mut defaults = settings();
    defaults["threadGroupsEnabled"] = json!(false);
    client.settings_become(&defaults);
    let mut inherited = |id: &str| {
        client.app().open_menu = Some(format!("setting-inheritance:{id}"));
        client.harness.run_steps(3);
        client.shows("Inherits")
    };
    for id in ["thread-groups", "hide-tagged-threads", "snooze-options"] {
        assert!(inherited(id), "{id}");
    }
}

#[test]
fn a_project_shows_the_environments_rows_without_changing_them() {
    let mut client = general(with_options(json!([after(60)])));
    client.app().settings_scope.project = Some("p".into());
    client.harness.run_steps(4);
    for (_, title) in ROWS {
        assert!(client.shows(title), "{title}");
    }
    let page = (crate::theme::SIDEBAR_WIDTH + 1440.0) / 2.0;
    for title in ["Thread groups", "Hide tagged threads"] {
        let row = client.find(title);
        let at = Pos2::new(page + 424.0 - 32.0, row.center().y + 11.0);
        client.button_at(at, PointerButton::Primary, Modifiers::NONE);
    }
    client.click("Add option");
    client.click("hour");
    assert!(!client.shows("minutes"), "the unit's menu stays closed");
    client.click_named("Remove snooze option 1");
    assert!(client.patches().is_empty());
}

#[test]
fn the_search_offers_only_the_rows_the_server_has() {
    let offered = |client: &mut Client, title: &str| {
        let found = client.app().search_settings(title);
        found.iter().any(|found| found.title == title)
    };
    let size = Vec2::new(1440.0, 1000.0);
    let old = json!({"sidebarAutoSettleAfterDays": 3});
    let none = json!({"threadSnooze": true, "threadAutoSettlement": true});
    let mut older = Client::with(size, old, none, threads());
    let mut current = Client::new();
    for (id, title) in ROWS {
        assert!(!offered(&mut older, title), "{title}");
        assert!(offered(&mut current, title), "{title}");
        // What is offered leads to its row.
        let found = current.app().search_settings(title);
        let found = found.into_iter().find(|found| found.title == title);
        let found = found.expect("it is offered");
        assert_eq!(found.target, id);
        current.app().open_settings_result(found.page, found.target);
        current.harness.run_steps(200);
        assert!(current.shows(title));
        assert!(current.app().settings_target.is_none(), "{title}");
    }
    assert!(offered(&mut older, "Auto-settle inactive threads"));
}
