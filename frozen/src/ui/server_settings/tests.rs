//! The rows, what each writes, and what becomes of a change that the server does not take.

use eframe::egui::{Key, Modifiers, Pos2, Vec2};
use serde_json::{Value, json};

use super::*;
use crate::protocol::Action;
use crate::ui::providers::testing::Client;
use crate::ui::settings::{PROVIDERS_PAGE, SOURCE_CONTROL_PAGE, STORAGE_PAGE};

const GENERAL_PAGE: usize = 0;
const PLACES: [Place; 8] = [
    Place::Organization,
    Place::Behavior,
    Place::Projects,
    Place::TextGeneration,
    Place::Repositories,
    Place::Worktrees,
    Place::History,
    Place::Providers,
];

/// The settings of a server on v0.1.17, as it starts.
fn settings() -> Value {
    json!({
        "enableProviderUpdateChecks": false,
        "sidebarAutoSettleAfterDays": 14,
        "sidebarAutoSettleKeepPullRequests": false,
        "autoResumeLimitedThreads": false,
        "snoozeLimitedThreads": false,
        "keepAwakeWhileAgentsWork": true,
        "fastWorktreeCheckout": false,
        "promptSuggestionsEnabled": true,
        "threadTitleInstructions": "",
        "removeAgentCreditsOnMerge": false,
        "branchNamingMode": "static",
        "branchNamePrefix": "t3",
        "branchNameInstructions": "",
        "backgroundCompactionEnabled": false,
        "idleCompaction": "onReturn",
        "worktreesDirectory": "",
        "usageHistoryRetentionDays": 92,
        "storageCleanup": {"worktreeAfterDays": null, "worktreeOnMerge": false,
            "worktreeOnDelete": false, "worktreeUnchanged": false,
            "worktreeKeepWhen": "uncommitted-changes", "worktreeSettledAfterDays": null,
            "browserArtifactsAfterDays": null, "logsAfterDays": null, "later": "kept"},
        "projectSettingsOverrides": {},
    })
}

/// The same with every rule that deletes on.
fn deleting() -> Value {
    let mut settings = settings();
    settings["storageCleanup"] = json!({"worktreeAfterDays": 30, "worktreeOnMerge": true,
        "worktreeOnDelete": true, "worktreeUnchanged": true,
        "worktreeKeepWhen": "uncommitted-changes", "worktreeSettledAfterDays": 5,
        "browserArtifactsAfterDays": 40, "logsAfterDays": 50, "later": "kept"});
    settings
}

/// A client of a server that can do all that these settings need.
fn client(settings: Value) -> Client {
    let mut client = Client::new(settings, json!([]), "codex");
    client.harness.set_size(Vec2::new(1440.0, 6000.0));
    let app = client.harness.state_mut();
    app.state.config["environment"]["capabilities"] = json!({
        "threadAutoSettlementScope": true,
        "fastWorktreeCheckout": true,
        "settledWorktreeCleanup": true,
        "storageCleanupRun": true,
        "worktreesDirectory": true,
    });
    client.harness.run_steps(2);
    client.sent();
    client
}

fn open(client: &mut Client, page: usize) {
    client.harness.state_mut().open_settings_page(page);
    client.harness.run_steps(4);
    client.sent();
}

fn ids(client: &Client, place: Place) -> Vec<String> {
    let rows = client.harness.state().server_rows(place);
    rows.into_iter().map(|row| row.id).collect()
}

/// The patches sent since the last look.
fn patches(client: &mut Client) -> Vec<(String, Value)> {
    let sent = client.sent().into_iter().filter_map(|action| match action {
        Action::Request {
            key,
            method: "server.updateSettings",
            mut payload,
        } => Some((key, payload["patch"].take())),
        _ => None,
    });
    sent.collect()
}

#[track_caller]
fn patch(client: &mut Client) -> (String, Value) {
    let mut sent = patches(client);
    assert_eq!(sent.len(), 1, "{sent:?}");
    sent.remove(0)
}

fn act(client: &mut Client, id: &str, action: &RowAction) -> bool {
    client.harness.state_mut().apply_server_row(id, action)
}

fn held(client: &Client, key: &str) -> Value {
    client.harness.state().state.config["settings"][key].clone()
}

fn rule(client: &Client, id: &str) -> Value {
    held(client, "storageCleanup")[id].clone()
}

/// `text` as it is drawn on the row titled `title`.
#[track_caller]
fn on_row(client: &Client, title: &str, text: &str) -> Rect {
    let row = client.find(title).unwrap_or_else(|| panic!("no {title:?}"));
    let near = |rect: &Rect| (rect.center().y - row.center().y).abs();
    let texts = client.texts().into_iter();
    let drawn = texts.filter(|(drawn, _)| drawn == text).map(|(_, r)| r);
    let found = drawn.min_by(|a, b| near(a).total_cmp(&near(b)));
    found
        .filter(|rect| near(rect) < 40.0)
        .unwrap_or_else(|| panic!("no {text:?} by {title:?}"))
}

/// Clicks a day count's - or +.
#[track_caller]
fn step(client: &mut Client, title: &str, forward: bool) {
    let days = on_row(client, title, "days");
    let count = days.left() - 9.0;
    let numbers = client.texts().into_iter().filter(|(text, rect)| {
        text.parse::<i64>().is_ok() && (rect.center().y - days.center().y).abs() < 6.0
    });
    let left = numbers.map(|(_, rect)| rect.left()).fold(count, f32::min);
    let x = if forward {
        days.right() + 8.0 + 17.0
    } else {
        left - 9.0 - 17.0
    };
    client.click_at(Pos2::new(x, days.center().y));
}

/// The place of the control at the end of the row titled `title`, `back` from the card's edge.
#[track_caller]
fn control(client: &Client, title: &str, back: f32) -> Pos2 {
    let row = client.find(title).unwrap_or_else(|| panic!("no {title:?}"));
    let main = 1440.0 - theme::SIDEBAR_WIDTH;
    let right = theme::SIDEBAR_WIDTH + main / 2.0 + 848.0 / 2.0;
    Pos2::new(right - 16.0 - back, row.center().y)
}

#[test]
fn each_row_shows_where_the_server_has_its_setting() {
    let client_of_today = client(settings());
    let shown = PLACES.map(|place| ids(&client_of_today, place));
    assert_eq!(
        shown,
        [
            vec!["keep-threads-with-pull-requests"],
            vec![
                "auto-resume-limited-threads",
                "snooze-limited-threads",
                "keep-awake-while-agents-work",
            ],
            vec!["fast-worktree-checkout"],
            vec!["prompt-suggestions", "thread-title-instructions"],
            vec![
                "remove-agent-credits-on-merge",
                "worktree-branch-naming",
                "worktree-branch-prefix",
            ],
            vec![
                "worktreeSettledAfterDays",
                "worktreeKeepWhen",
                "storage-worktrees-location",
            ],
            vec!["usage-history-retention"],
            vec!["compact-idle-threads", "background-compaction"],
        ]
        .map(|ids| ids.into_iter().map(str::to_owned).collect::<Vec<_>>())
    );

    // The server in daily use has none of them.
    let older = Client::new(json!({"providers": {}}), json!([]), "codex");
    for place in PLACES {
        assert_eq!(ids(&older, place), [""; 0]);
    }
    // One that has the settings but cannot apply them says so by its capabilities.
    let unable = Client::new(settings(), json!([]), "codex");
    assert_eq!(ids(&unable, Place::Projects), [""; 0]);
    assert_eq!(ids(&unable, Place::Worktrees), [""; 0]);
    assert_eq!(ids(&unable, Place::Organization), [""; 0]);
}

/// The owner cut provider update checks (ADR-0022), and the updates that need them.
#[test]
fn nothing_offers_to_update_the_agents_programs() {
    let mut with = settings();
    with["autoUpdateProviders"] = json!(false);
    let mut client = client(with);
    for place in PLACES {
        let ids = ids(&client, place);
        assert!(!ids.iter().any(|id| id.contains("update")), "{ids:?}");
    }
    open(&mut client, PROVIDERS_PAGE);
    client.assert_shows("Advanced");
    let texts = client.texts();
    assert!(!texts.iter().any(|(text, _)| text.contains("update")));
}

#[test]
fn each_action_writes_one_setting() {
    use RowAction::{Reset, Select, Text, Toggle};
    let text = |text: &str| Text(text.to_owned());
    let select = |value: &str| Select(value.to_owned());
    let mut client = client(settings());
    for (id, action, wanted) in [
        (
            "keep-threads-with-pull-requests",
            Toggle(true),
            json!({"sidebarAutoSettleKeepPullRequests": true}),
        ),
        (
            "auto-resume-limited-threads",
            Toggle(true),
            json!({"autoResumeLimitedThreads": true}),
        ),
        (
            "snooze-limited-threads",
            Toggle(true),
            json!({"snoozeLimitedThreads": true}),
        ),
        (
            "keep-awake-while-agents-work",
            Toggle(false),
            json!({"keepAwakeWhileAgentsWork": false}),
        ),
        (
            "keep-awake-while-agents-work",
            Reset,
            json!({"keepAwakeWhileAgentsWork": true}),
        ),
        (
            "fast-worktree-checkout",
            Toggle(true),
            json!({"fastWorktreeCheckout": true}),
        ),
        (
            "prompt-suggestions",
            Toggle(false),
            json!({"promptSuggestionsEnabled": false}),
        ),
        (
            "prompt-suggestions",
            Toggle(true),
            json!({"promptSuggestionsEnabled": true}),
        ),
        (
            "prompt-suggestions",
            Reset,
            json!({"promptSuggestionsEnabled": false}),
        ),
        (
            "remove-agent-credits-on-merge",
            Toggle(true),
            json!({"removeAgentCreditsOnMerge": true}),
        ),
        (
            "background-compaction",
            Toggle(true),
            json!({"backgroundCompactionEnabled": true}),
        ),
        (
            "thread-title-instructions",
            text("Few words."),
            json!({"threadTitleInstructions": "Few words."}),
        ),
        (
            "thread-title-instructions",
            Reset,
            json!({"threadTitleInstructions": ""}),
        ),
        (
            "worktree-branch-naming",
            select("custom"),
            json!({"branchNamingMode": "custom"}),
        ),
        (
            "worktree-branch-prefix",
            text(""),
            json!({"branchNamePrefix": ""}),
        ),
        (
            "worktree-branch-prefix",
            Reset,
            json!({"branchNamePrefix": "t3"}),
        ),
        (
            "worktree-branch-instructions",
            text("Use the issue."),
            json!({"branchNameInstructions": "Use the issue."}),
        ),
        (
            "storage-worktrees-location",
            text("~/worktrees"),
            json!({"worktreesDirectory": "~/worktrees"}),
        ),
        (
            "compact-idle-threads",
            select("off"),
            json!({"idleCompaction": "off"}),
        ),
        (
            "compact-idle-threads",
            Reset,
            json!({"idleCompaction": "onReturn"}),
        ),
    ] {
        assert!(act(&mut client, id, &action), "{id}");
        assert_eq!(patch(&mut client).1, wanted, "{id}");
        let (key, value) = wanted
            .as_object()
            .and_then(|patch| patch.iter().next())
            .expect("one setting");
        assert_eq!(held(&client, key), *value, "{id} shows at once");
    }
    // Another page's row is not this module's.
    assert!(!act(&mut client, "automatic-pull", &Toggle(true)));
    assert_eq!(patches(&mut client), []);
}

/// The suggested prompt costs a request after each turn: off is how it starts, so a server that has
/// it on shows it as changed, and the row says what it takes.
#[test]
fn suggestions_start_off_and_say_their_cost() {
    for on in [false, true] {
        let mut told = settings();
        told["promptSuggestionsEnabled"] = json!(on);
        let client = client(told);
        let rows = client.harness.state().server_rows(Place::TextGeneration);
        let row = rows.iter().find(|row| row.id == "prompt-suggestions");
        let row = row.expect("the server has it");
        assert!(matches!(row.control, Control::Switch(shown) if shown == on));
        assert_eq!(row.reset, on);
        assert!(
            row.description
                .contains("extra cached request on your plan")
        );
    }
    let mut older = settings();
    let known = older.as_object_mut().expect("settings");
    known.remove("promptSuggestionsEnabled");
    let shown = ids(&client(older), Place::TextGeneration);
    assert_eq!(shown, ["thread-title-instructions"]);
}

#[test]
fn a_server_from_before_the_idle_modes_is_written_its_switch() {
    let mut before = settings();
    before
        .as_object_mut()
        .expect("settings")
        .remove("idleCompaction");
    before["compactIdleThreads"] = json!(false);
    let mut client = client(before);
    let offered = |client: &Client| {
        let mut rows = client.harness.state().server_rows(Place::Providers);
        match rows.remove(0).control {
            Control::Select { options, .. } => options.len(),
            _ => panic!("a select"),
        }
    };
    assert_eq!(offered(&client), 2, "it cannot store Never");
    let action = RowAction::Select(wire::BEFORE_CACHE_EXPIRES.into());
    act(&mut client, "compact-idle-threads", &action);
    assert_eq!(patch(&mut client).1, json!({"compactIdleThreads": true}));
}

#[test]
fn a_refused_change_is_taken_back_and_said() {
    let mut client = client(settings());
    let on = RowAction::Toggle(false);
    act(&mut client, "keep-awake-while-agents-work", &on);
    let (key, _) = patch(&mut client);
    client.answer(&key, Err("The disk is full.".into()));
    assert_eq!(held(&client, "keepAwakeWhileAgentsWork"), true);
    client.assert_shows("Couldn't save the setting");
    client.assert_shows("The disk is full.");

    // Of two on their way, the last one chosen shows until both are answered.
    let days = |days| RowAction::Number(days);
    act(&mut client, "usage-history-retention", &days(100));
    act(&mut client, "usage-history-retention", &days(200));
    let sent = patches(&mut client);
    let mut told = settings();
    told["usageHistoryRetentionDays"] = json!(100);
    client.answer(&sent[0].0, Ok(told));
    assert_eq!(held(&client, "usageHistoryRetentionDays"), 200);
    client.answer(&sent[1].0, Err("No.".into()));
    assert_eq!(held(&client, "usageHistoryRetentionDays"), 100);
}

#[test]
fn what_the_server_tells_meanwhile_does_not_undo_a_change() {
    let mut client = client(settings());
    let off = RowAction::Toggle(false);
    act(&mut client, "keep-awake-while-agents-work", &off);
    let (key, _) = patch(&mut client);
    let mut other = settings();
    other["threadTitleInstructions"] = json!("Short.");
    client.settings(other);
    assert_eq!(held(&client, "keepAwakeWhileAgentsWork"), false);
    assert_eq!(held(&client, "threadTitleInstructions"), "Short.");
    // Refused, it goes back to what was told last.
    client.answer(&key, Err("No.".into()));
    assert_eq!(held(&client, "keepAwakeWhileAgentsWork"), true);
}

#[test]
fn a_lost_connection_takes_back_what_was_not_confirmed() {
    let mut client = client(settings());
    let off = RowAction::Toggle(false);
    act(&mut client, "keep-awake-while-agents-work", &off);
    let (key, _) = patch(&mut client);
    client.disconnect();
    assert_eq!(held(&client, "keepAwakeWhileAgentsWork"), true);
    assert_eq!(client.harness.state().toasts.titles(), [LOST]);
    client.reconnect();
    // Its answer, should it come, changes nothing.
    client.answer(&key, Ok(json!({"keepAwakeWhileAgentsWork": false})));
    assert_eq!(held(&client, "keepAwakeWhileAgentsWork"), true);
}

#[test]
fn another_server_keeps_its_own_settings() {
    let mut client = client(settings());
    let off = RowAction::Toggle(false);
    act(&mut client, "keep-awake-while-agents-work", &off);
    client.change_server();
    assert!(client.harness.state().unsaved_settings.changes.is_empty());
}

#[test]
fn a_project_takes_its_own_value_of_a_setting_it_may_override() {
    let mut client = client(settings());
    client.harness.state_mut().settings_scope.project = Some("p".into());
    let action = RowAction::Text("Short.".into());
    act(&mut client, "thread-title-instructions", &action);
    assert_eq!(held(&client, "threadTitleInstructions"), "");
    let (_, sent) = patch(&mut client);
    assert_eq!(
        sent["projectSettingsOverrides"]["p"]["threadTitleInstructions"],
        "Short."
    );
    // The environment's own is written there, whatever the scope.
    let off = RowAction::Toggle(false);
    act(&mut client, "keep-awake-while-agents-work", &off);
    assert_eq!(
        patch(&mut client).1,
        json!({"keepAwakeWhileAgentsWork": false})
    );
}

/// What each rule deletes once it is saved, as its button says it.
const SAVES: [(&str, RowAction, &str); 11] = {
    use RowAction::{Number, Reset, Toggle};
    [
        (
            "worktreeOnDelete",
            Toggle(true),
            "worktrees of deleted threads",
        ),
        ("worktreeOnMerge", Toggle(true), "merged worktrees"),
        ("worktreeUnchanged", Toggle(true), "unchanged worktrees"),
        (
            "worktreeAfterDays",
            Toggle(true),
            "worktrees inactive for 8 days",
        ),
        (
            "worktreeAfterDays",
            Number(1),
            "worktrees inactive for 1 day",
        ),
        (
            "worktreeSettledAfterDays",
            Number(3),
            "worktrees settled for 3 days",
        ),
        (
            "worktreeSettledAfterDays",
            Number(0),
            "all settled worktrees",
        ),
        (
            "browserArtifactsAfterDays",
            Toggle(true),
            "browser captures older than 8 days",
        ),
        (
            "logsAfterDays",
            Toggle(true),
            "rotated logs older than 8 days",
        ),
        (
            "usage-history-retention",
            Toggle(true),
            "usage history older than 92 days",
        ),
        (
            "usage-history-retention",
            Reset,
            "usage history older than 92 days",
        ),
    ]
};

#[test]
fn a_rule_that_deletes_more_waits_for_the_button_that_says_what_goes() {
    let mut saved = settings();
    saved["usageHistoryRetentionDays"] = json!("unlimited");
    for (id, action, what) in SAVES {
        let mut client = client(saved.clone());
        open(&mut client, STORAGE_PAGE);
        assert!(act(&mut client, id, &action), "{id}");
        client.harness.run_steps(2);
        assert_eq!(patches(&mut client), [], "{id} is saved at the first click");
        client.click(&format!("Save and delete {what}"));
        let (_, sent) = patch(&mut client);
        let wanted = match action {
            RowAction::Number(days) => json!(days),
            _ if id == "usage-history-retention" => json!(92),
            RowAction::Toggle(on) if !id.ends_with("Days") => json!(on),
            _ => json!(8),
        };
        // One field goes alone: another client may have changed the others.
        let wanted = match id {
            "usage-history-retention" => json!({"usageHistoryRetentionDays": wanted}),
            _ => json!({"storageCleanup": {id: wanted}}),
        };
        assert_eq!(sent, wanted);
        assert_eq!(rule(&client, "later"), "kept");
        client.harness.run_steps(2);
        client.assert_hides(&format!("Save and delete {what}"));
    }
}

#[test]
fn worktrees_that_lose_more_of_their_files_wait_too() {
    let mut client = client(settings());
    open(&mut client, STORAGE_PAGE);
    client.assert_shows("Keep worktrees with local changes");
    let keep = |mode: &str| RowAction::Select(mode.to_owned());
    act(&mut client, "worktreeKeepWhen", &keep("tracked-changes"));
    client.harness.run_steps(2);
    assert_eq!(patches(&mut client), []);
    // The row says what the choice that waits means.
    client.assert_shows("Edited tracked files");
    client.assert_shows("Deletes untracked and ignored files, including .env.");
    client.click("Save and delete untracked and ignored files with worktrees");
    let wanted = json!({"storageCleanup": {"worktreeKeepWhen": "tracked-changes"}});
    assert_eq!(patch(&mut client).1, wanted);
    act(&mut client, "worktreeKeepWhen", &keep("any-local-files"));
    let wanted = json!({"storageCleanup": {"worktreeKeepWhen": "any-local-files"}});
    assert_eq!(patch(&mut client).1, wanted, "it keeps more");
    act(
        &mut client,
        "worktreeKeepWhen",
        &keep("uncommitted-changes"),
    );
    client.harness.run_steps(2);
    assert_eq!(patches(&mut client), []);
    client.assert_shows("Save and delete ignored files with worktrees");
}

#[test]
fn how_much_a_later_server_s_own_choice_keeps_is_not_known() {
    let mut later = settings();
    later["storageCleanup"]["worktreeKeepWhen"] = json!("everything");
    let mut client = client(later);
    open(&mut client, STORAGE_PAGE);
    client.assert_shows("everything");
    let keep = RowAction::Select("any-local-files".into());
    act(&mut client, "worktreeKeepWhen", &keep);
    client.harness.run_steps(2);
    assert_eq!(patches(&mut client), []);
    client.assert_shows("Save and delete worktrees without local files");
    client.click("Cancel");
    client.assert_shows("everything");
    assert_eq!(rule(&client, "worktreeKeepWhen"), "everything");
}

#[test]
fn a_rule_that_deletes_less_is_saved_at_once() {
    use RowAction::{Number, Toggle};
    let mut client = client(deleting());
    for (id, action, value) in [
        ("worktreeOnDelete", Toggle(false), json!(false)),
        ("worktreeOnMerge", Toggle(false), json!(false)),
        ("worktreeUnchanged", Toggle(false), json!(false)),
        ("worktreeAfterDays", Number(31), json!(31)),
        ("worktreeAfterDays", Toggle(false), json!(null)),
        ("worktreeSettledAfterDays", Number(6), json!(6)),
        ("worktreeSettledAfterDays", Toggle(false), json!(null)),
        ("browserArtifactsAfterDays", Toggle(false), json!(null)),
        ("logsAfterDays", Number(51), json!(51)),
    ] {
        assert!(act(&mut client, id, &action), "{id}");
        let wanted = json!({"storageCleanup": {id: value}});
        assert_eq!(patch(&mut client).1, wanted, "{id}");
        assert_eq!(rule(&client, id), value, "{id} shows at once");
    }
    for (action, value) in [
        (Number(400), json!(400)),
        (Toggle(false), json!("unlimited")),
    ] {
        act(&mut client, "usage-history-retention", &action);
        let wanted = json!({"usageHistoryRetentionDays": value});
        assert_eq!(patch(&mut client).1, wanted);
    }
}

#[test]
fn a_day_count_waits_while_it_is_stepped_down_and_not_when_it_goes_up() {
    const TITLE: &str = "Delete inactive worktrees";
    let mut client = client(deleting());
    open(&mut client, STORAGE_PAGE);
    step(&mut client, TITLE, false);
    step(&mut client, TITLE, false);
    on_row(&client, TITLE, "28");
    client.assert_shows("Save and delete worktrees inactive for 28 days");
    assert_eq!(rule(&client, "worktreeAfterDays"), 30);
    // Back to what is saved, there is nothing left to confirm; above it, it deletes less.
    step(&mut client, TITLE, true);
    step(&mut client, TITLE, true);
    on_row(&client, TITLE, "30");
    client.assert_hides("Cancel");
    assert_eq!(patches(&mut client), []);
    step(&mut client, TITLE, true);
    let wanted = json!({"storageCleanup": {"worktreeAfterDays": 31}});
    assert_eq!(patch(&mut client).1, wanted);

    // Given up, it is as it was; turned off while it waits, nothing that waited is saved.
    step(&mut client, TITLE, false);
    client.click("Cancel");
    on_row(&client, TITLE, "31");
    client.assert_hides("Cancel");
    assert_eq!(patches(&mut client), []);
    step(&mut client, TITLE, false);
    let switch = on_row(&client, TITLE, "days").center();
    let right = control(&client, TITLE, 15.0).x;
    client.click_at(Pos2::new(right, switch.y));
    let wanted = json!({"storageCleanup": {"worktreeAfterDays": null}});
    assert_eq!(patch(&mut client).1, wanted);
    client.assert_hides("Cancel");
}

#[test]
fn a_rule_that_waits_gives_way_to_another_client_s_change() {
    let mut client = client(deleting());
    open(&mut client, STORAGE_PAGE);
    act(&mut client, "worktreeAfterDays", &RowAction::Number(8));
    client.harness.run_steps(2);
    client.assert_shows("Cancel");
    // Another rule's change leaves it there.
    let mut told = deleting();
    told["storageCleanup"]["logsAfterDays"] = json!(3);
    client.settings(told.clone());
    client.assert_shows("Cancel");
    told["storageCleanup"]["worktreeAfterDays"] = json!(5);
    client.settings(told);
    client.assert_hides("Cancel");
    on_row(&client, "Delete inactive worktrees", "5");
    // Nor does it come back with the value it was drawn over.
    client.settings(deleting());
    client.assert_hides("Cancel");
    assert_eq!(patches(&mut client), []);
}

#[test]
fn a_refused_rule_is_taken_back_and_said() {
    for id in ["worktreeSettledAfterDays", "worktreeAfterDays"] {
        let mut client = client(deleting());
        let before = rule(&client, id);
        act(&mut client, id, &RowAction::Toggle(false));
        let (key, _) = patch(&mut client);
        assert!(rule(&client, id).is_null());
        // Meanwhile another rule is changed, and taken.
        act(&mut client, "logsAfterDays", &RowAction::Number(60));
        let (other, _) = patch(&mut client);
        let mut told = deleting();
        told["storageCleanup"]["logsAfterDays"] = json!(60);
        client.answer(&other, Ok(told.clone()));
        client.settings(told);
        assert!(rule(&client, id).is_null(), "{id} is still on its way");
        client.answer(&key, Err("The disk is full.".into()));
        client.assert_shows("Couldn't save the setting");
        client.assert_shows("The disk is full.");
        assert_eq!(rule(&client, id), before);
        assert_eq!(rule(&client, "logsAfterDays"), 60);
    }
    // One that was confirmed is on its way like any other.
    let mut client = client(deleting());
    act(&mut client, "worktreeAfterDays", &RowAction::Number(8));
    act(&mut client, "worktreeAfterDays", &RowAction::Click);
    let (_, sent) = patch(&mut client);
    assert_eq!(sent, json!({"storageCleanup": {"worktreeAfterDays": 8}}));
    client.disconnect();
    assert_eq!(rule(&client, "worktreeAfterDays"), 30);
    assert_eq!(client.harness.state().toasts.titles(), [LOST]);
}

#[test]
fn a_day_count_keeps_to_its_bounds() {
    use RowAction::Number;
    // At least a day, but for settled worktrees: 0 removes them at the next cleanup.
    let mut low = deleting();
    for id in [
        "worktreeAfterDays",
        "browserArtifactsAfterDays",
        "logsAfterDays",
    ] {
        low["storageCleanup"][id] = json!(1);
    }
    low["storageCleanup"]["worktreeSettledAfterDays"] = json!(1);
    low["usageHistoryRetentionDays"] = json!(1);
    let mut client = client(low);
    open(&mut client, STORAGE_PAGE);
    for title in [
        "Delete inactive worktrees",
        "Delete old browser artifacts",
        "Delete old rotated logs",
        "Delete old usage history",
    ] {
        step(&mut client, title, false);
        on_row(&client, title, "1");
        client.assert_hides("Cancel");
    }
    act(&mut client, "worktreeAfterDays", &Number(0));
    act(&mut client, "usage-history-retention", &Number(-4));
    client.harness.run_steps(2);
    client.assert_hides("Cancel");
    step(&mut client, "Delete settled worktrees", false);
    on_row(&client, "Delete settled worktrees", "0");
    client.assert_shows("Save and delete all settled worktrees");
    step(&mut client, "Delete settled worktrees", false);
    on_row(&client, "Delete settled worktrees", "0");
    assert_eq!(patches(&mut client), []);

    // At most ten years, unless more is saved: a step must not shorten that.
    let mut high = deleting();
    high["storageCleanup"]["worktreeAfterDays"] = json!(3650);
    high["storageCleanup"]["logsAfterDays"] = json!(3649);
    high["usageHistoryRetentionDays"] = json!(5000);
    client.settings(high);
    for title in ["Delete inactive worktrees", "Delete old usage history"] {
        step(&mut client, title, true);
        assert_eq!(patches(&mut client), [], "{title}");
        client.assert_hides("Cancel");
    }
    step(&mut client, "Delete old rotated logs", true);
    let wanted = json!({"storageCleanup": {"logsAfterDays": 3650}});
    assert_eq!(patch(&mut client).1, wanted);
    step(&mut client, "Delete old usage history", false);
    client.assert_shows("Save and delete usage history older than 4999 days");
    step(&mut client, "Delete old usage history", true);
    on_row(&client, "Delete old usage history", "5000");
    client.assert_hides("Cancel");
}

/// Types `days` in the day count of the row titled `title`, which is at `shown`.
fn type_days(client: &mut Client, title: &str, shown: &str, days: &str) {
    let count = on_row(client, title, shown);
    client.click_at(count.center());
    client.press(Modifiers::COMMAND, Key::A);
    client.paste(days);
}

#[test]
fn escape_and_another_page_give_up_a_day_count() {
    const TITLE: &str = "Delete old usage history";
    let mut client = client(settings());
    open(&mut client, STORAGE_PAGE);
    type_days(&mut client, TITLE, "92", "1");
    on_row(&client, TITLE, "1");
    client.press(Modifiers::NONE, Key::Escape);
    let page = |client: &Client| client.harness.state().settings_page;
    assert_eq!(page(&client), Some(STORAGE_PAGE), "the page closed");
    on_row(&client, TITLE, "92");
    // In and out, it saves nothing.
    let count = on_row(&client, TITLE, "92");
    client.click_at(count.center());
    client.click("Artifacts and logs");
    assert_eq!(patches(&mut client), []);
    client.assert_hides("Cancel");

    // Left, what was typed waits like a step; Escape gives it up before it closes the page.
    type_days(&mut client, TITLE, "92", "30");
    client.press(Modifiers::NONE, Key::Enter);
    client.assert_shows("Save and delete usage history older than 30 days");
    client.press(Modifiers::NONE, Key::Escape);
    client.assert_hides("Cancel");
    assert_eq!(page(&client), Some(STORAGE_PAGE));
    client.press(Modifiers::NONE, Key::Escape);
    assert_eq!(page(&client), None);

    // Another page, or none, gives up both.
    for leave in [Some(GENERAL_PAGE), None] {
        open(&mut client, STORAGE_PAGE);
        act(&mut client, "worktreeOnMerge", &RowAction::Toggle(true));
        type_days(&mut client, TITLE, "92", "2");
        client.assert_shows("Cancel");
        client.harness.state_mut().settings_page = leave;
        client.harness.run_steps(2);
        open(&mut client, STORAGE_PAGE);
        on_row(&client, TITLE, "92");
        client.assert_hides("Cancel");
        assert_eq!(patches(&mut client), []);
    }
}

#[test]
fn a_field_that_escape_closes_the_settings_over_is_as_it_was_at_the_next_visit() {
    const TITLE: &str = "Days of inactivity before auto-settle";
    let mut client = client(settings());
    open(&mut client, GENERAL_PAGE);
    type_days(&mut client, TITLE, "14", "1");
    on_row(&client, TITLE, "1");
    client.press(Modifiers::NONE, Key::Escape);
    assert_eq!(client.harness.state().settings_page, None);
    open(&mut client, GENERAL_PAGE);
    let count = on_row(&client, TITLE, "14");
    client.click_at(count.center());
    client.click("Organization");
    // The same number typed again is no change either.
    type_days(&mut client, TITLE, "14", "014");
    client.click("Organization");
    let app = client.harness.state();
    assert_eq!(app.settings_edits.len(), 0);
    assert_eq!(patches(&mut client), []);
}

#[test]
fn a_project_s_page_shows_the_rules_as_they_are_saved() {
    let mut client = client(deleting());
    open(&mut client, STORAGE_PAGE);
    act(&mut client, "worktreeAfterDays", &RowAction::Number(8));
    let scope = |client: &mut Client, project: Option<&str>| {
        let app = client.harness.state_mut();
        app.settings_scope.project = project.map(str::to_owned);
        client.harness.run_steps(2);
    };
    scope(&mut client, Some("p"));
    client.assert_hides("Cancel");
    on_row(&client, "Delete inactive worktrees", "30");
    scope(&mut client, None);
    client.assert_shows("Save and delete worktrees inactive for 8 days");
}

#[test]
fn what_is_typed_stays_with_its_scope_and_its_server() {
    const HINT: &str = "Keep titles to a few words. Lead with the main subject.";
    let mut client = client(settings());
    let scope = |client: &mut Client, project: Option<&str>| {
        let app = client.harness.state_mut();
        app.settings_scope.project = project.map(str::to_owned);
        open(client, GENERAL_PAGE);
    };
    scope(&mut client, Some("p"));
    client.click(HINT);
    client.paste("Only for Demo");
    client.press(Modifiers::NONE, Key::Escape);
    scope(&mut client, None);
    client.assert_hides("Only for Demo");
    client.click(HINT);
    client.press(Modifiers::COMMAND, Key::Z);
    client.assert_hides("Only for Demo");
    client.click("Text generation");
    assert_eq!(patches(&mut client), []);
    // It is there again for its project, whose own value it becomes.
    scope(&mut client, Some("p"));
    client.click("Only for Demo");
    client.click("Text generation");
    let sent = patch(&mut client).1;
    let own = &sent["projectSettingsOverrides"]["p"]["threadTitleInstructions"];
    assert_eq!(own, "Only for Demo");

    // Another server's settings are not this one's.
    scope(&mut client, None);
    client.click(HINT);
    client.paste("For this machine");
    client.press(Modifiers::NONE, Key::Escape);
    client.change_server();
    open(&mut client, GENERAL_PAGE);
    client.assert_hides("For this machine");
    client.assert_shows(HINT);
    // Nor is what was typed in a field, or waited, while the settings are open.
    open(&mut client, SOURCE_CONTROL_PAGE);
    client.click("t3");
    client.paste("mine");
    let app = client.harness.state_mut();
    assert!(
        app.settings_edits
            .values()
            .any(|text| text.contains("mine"))
    );
    // At once: its next frame is already the other's.
    app.forget_server();
    assert!(app.settings_edits.is_empty());
    let mut client = self::client(settings());
    open(&mut client, STORAGE_PAGE);
    act(&mut client, "worktreeOnMerge", &RowAction::Toggle(true));
    client.change_server();
    client.assert_shows("Delete merged worktrees");
    client.assert_hides("Cancel");
}

/// What the settings' search offers for `query`.
fn offered(client: &mut Client, query: &str) -> Vec<String> {
    let app = client.harness.state_mut();
    let found = app.search_settings(query).into_iter();
    found.map(|found| found.title).collect()
}

#[test]
fn the_search_offers_a_row_where_it_is_shown_and_not_elsewhere() {
    let mut with = settings();
    with["textGenerators"] = json!({});
    let mut able = client(with.clone());
    let titles = [
        "Text generators",
        "Compact idle threads",
        "Background compaction",
        "Keep threads with a PR",
        "Resume after usage limits",
        "Snooze until limits reset",
        "Keep awake while agents work",
        "Fast worktree checkout",
        "Suggest next prompt",
        "Thread title instructions",
        "Remove agent credits when merging",
        "Worktree branch naming",
        "Worktree location",
        "Keep worktrees with local changes",
        "Delete settled worktrees",
        "Delete old usage history",
    ];
    for title in titles {
        assert!(
            offered(&mut able, title).contains(&title.to_owned()),
            "{title}"
        );
        // What is offered leads to its row.
        let app = able.harness.state_mut();
        let mut found = app.search_settings(title);
        found.retain(|found| found.title == title);
        let found = found.remove(0);
        app.open_settings_result(found.page, found.target);
        able.harness.run_steps(200);
        able.assert_shows(title);
        let waits = able.harness.state().settings_target.is_some();
        assert!(!waits, "{title} leads nowhere");
    }
    // A server that has none of them.
    let mut older = Client::new(json!({"providers": {}}), json!([]), "codex");
    for title in titles {
        assert!(
            !offered(&mut older, title).contains(&title.to_owned()),
            "{title}"
        );
    }
    assert!(
        !offered(&mut older, "Storage").is_empty(),
        "the others stay"
    );
    // One that is no Mac, one whose inactivity settles no thread.
    let app = able.harness.state_mut();
    app.state.config["environment"]["capabilities"]["fastWorktreeCheckout"] = json!(false);
    assert_eq!(offered(&mut able, "Fast worktree checkout"), [""; 0]);
    with["sidebarAutoSettleAfterDays"] = json!(null);
    able.settings(with);
    assert_eq!(offered(&mut able, "Keep threads with a PR"), [""; 0]);
}

/// A page is laid out each frame: it must not copy the settings of every project to read its own.
#[test]
fn the_rows_do_not_copy_the_settings_of_every_project() {
    let mut many = settings();
    let script = json!({"id": "s", "name": "Build", "command": "cargo build", "icon": "play"});
    let own = json!({"defaultProjectScripts": vec![script; 10]});
    for project in 0..1000 {
        many["projectSettingsOverrides"][format!("p{project}")] = own.clone();
    }
    let client = client(many);
    let app = client.harness.state();
    // The best of a few runs, as another program may take the processor meanwhile.
    let best = |work: &dyn Fn()| {
        let runs = (0..5).map(|_| {
            let start = std::time::Instant::now();
            work();
            start.elapsed()
        });
        runs.min().expect("five runs")
    };
    let copy = best(&|| drop(std::hint::black_box(app.state.config["settings"].clone())));
    let rows = best(&|| {
        for place in PLACES {
            std::hint::black_box(app.server_rows(place));
        }
        std::hint::black_box(app.general_rows());
    });
    assert!(rows < copy / 2, "{rows:?}, and one copy takes {copy:?}");
}

#[test]
fn the_instructions_are_saved_as_the_field_is_left() {
    let mut client = client(settings());
    open(&mut client, GENERAL_PAGE);
    let hint = "Keep titles to a few words. Lead with the main subject.";
    client.click(hint);
    client.paste("Lead with\nthe file. ");
    assert_eq!(patches(&mut client), [], "not while it is typed");
    // The settings closed over it, what was typed is there at the next visit.
    client.press(Modifiers::NONE, Key::Escape);
    open(&mut client, GENERAL_PAGE);
    client.click("Lead with\nthe file. ");
    client.click("Text generation");
    let wanted = json!({"threadTitleInstructions": "Lead with\nthe file."});
    let (key, sent) = patch(&mut client);
    assert_eq!(sent, wanted);
    let mut told = settings();
    told["threadTitleInstructions"] = json!("Lead with\nthe file.");
    client.answer(&key, Ok(told));

    // Another client changes it: a field left alone follows, and writes nothing back.
    let mut told = settings();
    told["threadTitleInstructions"] = json!("Say the issue.");
    client.settings(told);
    client.assert_shows("Say the issue.");
    client.click("Say the issue.");
    client.click("Text generation");
    assert_eq!(patches(&mut client), []);
}

#[test]
fn a_branch_prefix_left_alone_does_not_undo_another_client() {
    let mut client = client(settings());
    open(&mut client, SOURCE_CONTROL_PAGE);
    client.assert_shows("Branch prefix");
    client.click("t3");
    let mut told = settings();
    told["branchNamePrefix"] = json!("team");
    client.settings(told);
    client.press(Modifiers::NONE, Key::Tab);
    assert_eq!(patches(&mut client), []);
    client.assert_shows("team");
}

/// The pictures of the pages these rows are on, for whoever wants to look at them.
#[test]
fn the_pages_are_drawn_with_their_rows() {
    let folder = std::env::var("PLUTO_GENERATORS_SNAPSHOT_DIR").ok();
    let mut shown = settings();
    shown["branchNamingMode"] = json!("custom");
    shown["branchNameInstructions"] = json!("Use the issue's number, then a few words.");
    // The rules wait on the last: the longest button of all is drawn there.
    let (keep, on) = ("tracked-changes".to_owned(), RowAction::Toggle(true));
    let waiting = [
        ("worktreeAfterDays", on),
        ("worktreeKeepWhen", RowAction::Select(keep)),
        ("usage-history-retention", RowAction::Number(30)),
    ];
    for (page, name, row, waiting) in [
        (
            GENERAL_PAGE,
            "general",
            "Thread title instructions",
            &[][..],
        ),
        (
            SOURCE_CONTROL_PAGE,
            "source-control",
            "Branch naming instructions",
            &[],
        ),
        (STORAGE_PAGE, "storage", "Delete old usage history", &[]),
        (STORAGE_PAGE, "storage-waiting", "Cancel", &waiting),
    ] {
        let mut client = client(shown.clone());
        let height = if page == STORAGE_PAGE { 1500.0 } else { 4200.0 };
        client.harness.set_size(Vec2::new(1440.0, height));
        open(&mut client, page);
        for (id, action) in waiting {
            act(&mut client, id, action);
        }
        client.harness.run_steps(2);
        client.assert_shows(row);
        let texts = client.texts();
        assert!(!texts.iter().any(|(text, _)| text.contains("widget ID")));
        if let Some(folder) = &folder {
            let picture = client.harness.render().expect("the picture");
            let file = std::path::Path::new(folder).join(format!("{name}.png"));
            picture.save(file).expect("the file");
        }
    }
}
