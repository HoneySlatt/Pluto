//! What the actions reach: the rows the list holds, whatever hides them, and no other.

use pluto_core::model::RunSummary;
use pluto_core::thread_groups::Section;

use super::*;
use crate::theme::SIDEBAR_WIDTH;
use crate::ui::settings::ARCHIVE_PAGE;
use crate::ui::sidebar_layout::Row;

fn hiding(tag: &str) -> Value {
    let mut settings = settings();
    settings["hideTaggedThreads"] = json!(true);
    settings["hiddenThreadTags"] = json!([tag]);
    settings
}

fn sorted(commands: &[Value]) -> Vec<&str> {
    let mut ids = ids(commands);
    ids.sort_unstable();
    ids
}

fn with_threads(threads: Vec<Value>) -> Client {
    let size = Vec2::new(1440.0, 1000.0);
    Client::with(size, settings(), capabilities(), threads)
}

/// `threads` as the members of Billing, each with its own fields.
fn billing(members: &[(&str, Value)]) -> Vec<Value> {
    let member = |(at, (id, fields)): (usize, &(&str, Value))| {
        let mut member = thread(id, 10 + at as u32, fields.clone());
        member["group"] = group("g1", "Billing");
        member
    };
    members.iter().enumerate().map(member).collect()
}

impl Client {
    /// The middle of the Settle button of a row in Active, which shows while the row is hovered.
    pub(super) fn settle_button(&mut self, id: &str) -> Pos2 {
        let app = self.app();
        let layout = app.organize.layout.clone().expect("the list is drawn");
        let entries = &layout.block(Section::Active).entries;
        let entry = entries
            .iter()
            .find(|entry| entry.thread().is_some_and(|thread| thread.id == id))
            .expect("the row is listed");
        let top = app.organize.tops[Section::Active as usize] + entry.top;
        match entry.row {
            Row::Member { .. } => Pos2::new(SIDEBAR_WIDTH - 26.0, top + 18.0),
            _ => Pos2::new(SIDEBAR_WIDTH - 46.0, top + 20.0),
        }
    }

    fn pointer(&mut self, to: Pos2) {
        self.harness.event(egui::Event::PointerMoved(to));
        self.harness.run_steps(2);
    }

    fn primary(&mut self, at: Pos2, pressed: bool) {
        self.harness.event(egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        self.harness.run_steps(2);
    }

    /// Presses the Settle button of the row `id` and starts to drag from it.
    pub(super) fn start_sweep(&mut self, id: &str) -> Pos2 {
        let at = self.settle_button(id);
        self.pointer(at);
        self.primary(at, true);
        self.pointer(at + Vec2::new(0.0, 10.0));
        assert!(self.app().sidebar_sweep.is_some(), "the sweep starts");
        at
    }
}

#[test]
fn the_selections_menu_leaves_out_what_the_list_no_longer_shows() {
    let mut client = Client::new();
    let three = ["fix the menu", "read the logs", "invoice totals"];
    client.select(&three);
    client.menu("fix the menu");
    assert!(client.shows("Settle (3)"));
    // Another client hides the tag of one while the menu is open.
    client.settings_become(&hiding("bug"));
    assert!(client.shows("Settle (2)") && client.shows("Delete (2)"));
    client.press(Key::Escape);
    client.menu("fix the menu");
    client.click("Settle (2)");
    let commands = client.commands();
    assert_eq!(sorted(&commands), ["fix the menu", "invoice totals"]);

    // One that another client archived, or that a folded group holds.
    let mut client = Client::new();
    client.select(&three);
    client.thread_becomes("read the logs", |thread| {
        thread.archived_at = Some("2026-12-02T10:00:00.000Z".into());
    });
    client.click("Billing");
    assert!(!client.shows("invoice totals"));
    client.menu("fix the menu");
    client.click("Settle (2)");
    let commands = client.commands();
    assert_eq!(sorted(&commands), ["fix the menu", "invoice totals"]);
}

#[test]
fn another_project_filter_clears_the_selection() {
    let mut client = Client::new();
    client.select(&["fix the menu", "read the logs"]);
    client.menu("invoice totals");
    client.click("Filter by Demo");
    assert_eq!(client.app().project_scope.as_deref(), Some("p"));
    assert_eq!(client.selected(), [""; 0]);

    let mut client = Client::new();
    client.select(&["fix the menu", "read the logs"]);
    client.click("All projects");
    client.click("Demo");
    assert_eq!(client.app().project_scope.as_deref(), Some("p"));
    assert_eq!(client.selected(), [""; 0]);
    assert!(client.app().selection_anchor.is_none());
}

#[test]
fn a_shift_selection_takes_the_rows_shown_and_no_other() {
    let mut client = Client::new();
    // Its member stands between the two rows.
    client.click("Search");
    assert!(!client.shows("search index"));
    client.select(&["invoice totals"]);
    let to = client.find("read the logs").center();
    client.button_at(to, PointerButton::Primary, Modifiers::SHIFT);
    let mut shown = [
        "fix the menu",
        "invoice layout",
        "invoice totals",
        "read the logs",
    ];
    shown.sort_unstable();
    assert_eq!(client.selected(), shown);
}

#[test]
fn a_sweep_ends_when_the_row_it_started_from_leaves() {
    let mut client = Client::new();
    let at = client.start_sweep("fix the menu");
    client.thread_becomes("fix the menu", |thread| {
        thread.archived_at = Some("2026-12-02T10:00:00.000Z".into());
    });
    client.primary(at + Vec2::new(0.0, 10.0), false);
    assert_eq!(ids(&client.commands()), [""; 0]);
}

#[test]
fn a_sweep_reaches_the_rows_that_scrolled_out_of_sight() {
    // The latest is first; all but the last three are archived for now.
    let names: Vec<String> = (0..40).map(|at| format!("thread {at:02}")).collect();
    let archived = json!({"archivedAt": "2026-12-02T10:00:00Z"});
    let threads = names.iter().zip(0..).map(|(name, at)| {
        let fields = if at < 37 { archived.clone() } else { json!({}) };
        thread(name, 59 - at, fields)
    });
    let mut client = with_threads(threads.collect());
    let at = client.start_sweep("thread 38");
    for name in &names[..37] {
        client.thread_becomes(name, |thread| thread.archived_at = None);
    }
    assert!(!client.shows("thread 38"), "the others pushed it down");
    let first = client.settle_button("thread 00");
    assert!(first.y <= at.y);
    client.pointer(first);
    client.primary(first, false);
    assert_eq!(ids(&client.commands()), names[..39], "none is skipped");
}

#[test]
fn the_rows_are_worked_out_again_only_when_something_changes() {
    let mut client = Client::new();
    // Held, so that no later layout can take its address.
    let kept = |client: &mut Client| client.app().organize.layout.clone().unwrap();
    let first = kept(&mut client);
    client.harness.run_steps(10);
    let over = client.find("read the logs").center();
    client.pointer(over);
    client.select(&["fix the menu"]);
    client.menu("read the logs");
    assert!(Arc::ptr_eq(&first, &kept(&mut client)));

    client.thread_becomes("fix the menu", |thread| thread.title = "Fix it".into());
    let second = kept(&mut client);
    assert!(!Arc::ptr_eq(&first, &second) && client.shows("Fix it"));
    client.harness.run_steps(10);
    assert!(Arc::ptr_eq(&second, &kept(&mut client)), "once a change");
}

#[test]
fn a_heading_brings_its_group_back_from_a_shelf() {
    let settled = json!({"settledOverride": "settled", "settledAt": "2026-12-01T10:00:00Z"});
    let asleep = json!({"snoozedAt": "2026-12-01T10:00:00Z", "snoozedUntil": INDEFINITE_UNTIL});
    for (fields, item, kind) in [
        (settled, "Reopen group", "thread.unsettle"),
        (asleep, "Wake group", "thread.unsnooze"),
    ] {
        let mut client = with_threads(billing(&[("one", fields.clone()), ("two", fields)]));
        client.app().settled_expanded = true;
        client.app().snoozed_expanded = true;
        client.harness.run_steps(3);
        client.menu("Billing");
        client.click(item);
        let commands = client.commands();
        assert_eq!(sorted(&commands), ["one", "two"], "{item}");
        for command in &commands {
            assert_eq!(command["type"], kind);
            assert_eq!(command["reason"], "user");
        }
    }
}

#[test]
fn without_keys_the_last_member_is_pinned_first() {
    let mut capabilities = capabilities();
    capabilities["threadPinReorder"] = json!(false);
    let size = Vec2::new(1440.0, 1000.0);
    let mut client = Client::with(size, settings(), capabilities, threads());
    client.menu("Billing");
    client.click("Pin group");
    let commands = client.commands();
    // Each pin goes to the top: the first member is pinned last, above the other.
    assert_eq!(ids(&commands), ["invoice layout", "invoice totals"]);
    for command in &commands {
        assert_eq!(command["type"], "thread.pin");
        assert!(command.get("orderKey").is_none_or(Value::is_null));
    }
}

/// Billing in Pinned, with a member asleep, one that is not pinned and one archived.
fn pinned_billing() -> Vec<Value> {
    let at = "2026-12-01T10:00:00Z";
    billing(&[
        ("pinned", json!({"pinnedAt": at, "pinOrderKey": "d"})),
        (
            "asleep",
            json!({"pinnedAt": at, "pinOrderKey": "m", "snoozedAt": at,
                "snoozedUntil": INDEFINITE_UNTIL}),
        ),
        ("beside", json!({})),
        ("archived", json!({"pinnedAt": at, "archivedAt": at})),
    ])
}

#[test]
fn unpinning_a_group_unpins_its_sleeping_members_too() {
    let mut client = with_threads(pinned_billing());
    client.menu("Billing");
    client.click("Unpin group");
    let commands = client.commands();
    assert_eq!(sorted(&commands), ["asleep", "pinned"]);
    assert!(commands.iter().all(|c| c["type"] == "thread.unpin"));
}

#[test]
fn unpinning_a_group_asks_first_when_the_user_wants_it() {
    let mut client = with_threads(pinned_billing());
    client.app().client_settings["confirmThreadUnpin"] = json!(true);
    client.menu("Billing");
    client.click("Unpin group");
    assert!(client.commands().is_empty());
    assert!(client.shows("Unpin group \"Billing\"?"));
    client.click("Cancel");
    assert!(client.commands().is_empty());
    client.menu("Billing");
    client.click("Unpin group");
    client.click("Unpin");
    assert_eq!(sorted(&client.commands()), ["asleep", "pinned"]);
}

#[test]
fn a_group_is_snoozed_only_when_every_member_can_be() {
    let mut client = Client::new();
    client.thread_becomes("invoice layout", |thread| {
        thread.has_pending_approvals = true
    });
    client.menu("Billing");
    client.click("Snooze group");
    assert!(client.shows("Snooze group") && !client.shows("Indefinitely"));
    client.press(Key::Escape);
    client.thread_becomes("invoice layout", |thread| {
        thread.has_pending_approvals = false
    });
    client.menu("Billing");
    client.click("Snooze group");
    client.click("Indefinitely");
    assert_eq!(client.commands().len(), 2);
}

#[test]
fn a_drop_is_planned_again_when_the_list_changes_under_it() {
    let mut client = Client::new();
    let from = client.find("fix the menu").center();
    let member = client.find("invoice layout");
    let to = Pos2::new(member.center().x, member.bottom() + 20.0);
    client.pointer(from);
    client.primary(from, true);
    client.pointer(from + (to - from) / 2.0);
    client.pointer(to);
    assert!(client.shows("Add to Billing"));
    // Another client renames the group while the pointer rests.
    for member in ["invoice totals", "invoice layout", "old invoices"] {
        client.thread_becomes(member, |thread| {
            thread.group = serde_json::from_value(group("g1", "Invoices")).unwrap();
        });
    }
    assert!(client.shows("Add to Invoices"));
    client.primary(to, false);
    let place = client.commands();
    client.take(&place[0]);
    assert_eq!(client.commands()[0]["group"], group("g1", "Invoices"));
}

/// "zither lesson" in the Chat mode and "zigzag parser" in Code, both with the tag `bug`: "zi"
/// finds nothing else in the palette.
fn a_chat_and_a_thread(settings: Value) -> Client {
    use crate::ui::chat_mode::fixture::{chat, chats};
    let tags = json!({"tags": ["bug"]});
    let (harness, actions, events) = chats(&[
        chat("zither lesson", "chats", tags.clone()),
        chat("zigzag parser", "code", tags),
    ]);
    let mut client = Client {
        harness,
        actions,
        events,
    };
    let config = &mut client.app().state.config;
    config["settings"] = settings;
    config["environment"]["capabilities"] = capabilities();
    client.harness.set_size(Vec2::new(1440.0, 1000.0));
    client
}

/// Nothing in Pluto shows a chat's tags: one that another client gave it hides nothing.
#[test]
fn a_chat_is_listed_whatever_its_tags() {
    let mut client = a_chat_and_a_thread(hiding("bug"));
    let shown = [
        ("chat", "zither lesson", true),
        ("code", "zigzag parser", false),
    ];
    for (mode, title, listed) in shown {
        client.app().client_settings["plutoMode"] = json!(mode);
        client.harness.run_steps(4);
        assert_eq!(client.shows(title), listed, "{title} in the list");
        client.app().toggle_palette(crate::ui::palette::View::Root);
        client.harness.run_steps(4);
        client.type_text("zi");
        let places = client.places(title).len();
        assert_eq!(places, if listed { 2 } else { 0 }, "{title} in the palette");
        client.press(Key::Escape);
    }
}

#[test]
fn a_chat_has_neither_groups_nor_tags() {
    let mut client = a_chat_and_a_thread(settings());
    let offers = [
        ("chat", "zither lesson", false),
        ("code", "zigzag parser", true),
    ];
    for (mode, title, offered) in offers {
        client.app().client_settings["plutoMode"] = json!(mode);
        client.harness.run_steps(4);
        client.menu(title);
        assert!(client.shows("Rename thread"), "the menu of {title}");
        for item in ["Tags…", "Add to group…"] {
            assert_eq!(client.shows(item), offered, "{item} on {title}");
        }
        client.press(Key::Escape);
    }
}

#[test]
fn the_palette_leaves_out_what_the_tags_hide() {
    let mut client = Client::new();
    client.app().toggle_palette(crate::ui::palette::View::Root);
    client.harness.run_steps(4);
    client.type_text("the");
    let titled = |client: &Client, title: &str| client.places(title).len();
    // In the list and in the palette.
    assert_eq!(titled(&client, "fix the menu"), 2);
    assert_eq!(titled(&client, "read the logs"), 2);
    client.settings_become(&hiding("bug"));
    assert_eq!(titled(&client, "fix the menu"), 2);
    assert_eq!(titled(&client, "read the logs"), 0);
}

#[test]
fn the_mentions_leave_out_what_the_tags_hide() {
    let mut client = Client::new();
    let offered = |client: &mut Client| {
        let trigger = crate::ui::command_menu::detect_trigger("@the", 4).expect("a mention");
        let (items, _) = client.app().menu_items(&trigger, false);
        let mut titles: Vec<String> = items.into_iter().map(|item| item.label).collect();
        titles.sort();
        titles
    };
    assert_eq!(offered(&mut client), ["fix the menu", "read the logs"]);
    client.settings_become(&hiding("bug"));
    assert_eq!(offered(&mut client), ["fix the menu"]);
}

/// `createArchivedThreadSnapshotsAtomFamily`: a side chat goes with the thread it belongs to,
/// archived or not.
#[test]
fn the_archive_leaves_out_what_the_tags_hide() {
    let mut client = Client::new();
    client.app().open_settings_page(ARCHIVE_PAGE);
    client.harness.run_steps(2);
    let archived = |id: &str, mut fields: Value| {
        fields["archivedAt"] = json!("2026-12-02T10:00:00Z");
        thread(id, 1, fields)
    };
    let side = json!({"lineage": {"sideChat": true, "parentThreadId": "read the logs",
        "relationshipToParent": "fork", "rootThreadId": "read the logs"}});
    let threads = [
        archived("old fix", json!({"tags": ["bug"]})),
        archived("old side", side),
        archived("old menu", json!({"tags": ["later"]})),
        // What this client cannot read is not taken for hidden.
        json!({"id": 4, "projectId": "p", "title": "old riddle", "tags": "bug"}),
    ];
    let project = json!({"id": "p", "title": "Demo", "workspaceRoot": "/p"});
    client.app().archived = Some(Ok(json!({"projects": [project], "threads": threads})));
    client.harness.run_steps(4);
    let all = ["old fix", "old side", "old menu", "old riddle"];
    for title in all {
        assert!(client.shows(title), "{title}");
    }
    client.settings_become(&hiding("bug"));
    for (title, listed) in all.into_iter().zip([false, false, true, true]) {
        assert_eq!(client.shows(title), listed, "{title}");
    }
}

#[test]
fn a_thread_that_its_tags_hide_notifies_nothing() {
    let mut client = Client::new();
    client.app().client_settings["inAppNotificationsEnabled"] = json!(true);
    let told = |client: &mut Client, ids: &[&str], at: &str| {
        // Those of an earlier step go with time.
        client.app().toasts = Default::default();
        for id in ids {
            client.thread_becomes(id, |thread| {
                thread.latest_run = Some(RunSummary {
                    run_id: format!("{at} {id}"),
                    status: "completed".into(),
                    completed_at: Some(at.into()),
                    ..RunSummary::default()
                });
            });
        }
        client.app().state.revision += 1;
        client.harness.run_steps(2);
        client.toasts().len()
    };
    let (hidden, both) = (["read the logs"], ["read the logs", "fix the menu"]);
    assert_eq!(told(&mut client, &both, "2026-12-01T11:00:00Z"), 2);
    client.settings_become(&hiding("bug"));
    assert_eq!(told(&mut client, &both, "2026-12-01T12:00:00Z"), 1);
    // Shown again, it says what comes next, and not what it did meanwhile.
    client.settings_become(&settings());
    assert_eq!(told(&mut client, &[], ""), 0);
    assert_eq!(told(&mut client, &hidden, "2026-12-01T13:00:00Z"), 1);
}

/// Opens `id`, whose messages the server sent.
fn open(client: &mut Client, id: &str) {
    let app = client.app();
    app.select_thread(Some(id.to_owned()));
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": id, "projectId": "p", "title": id},
        "updatedAt": "2026-12-01T10:00:00.000Z"}});
    app.load_offline_thread(&detail).expect("the thread loads");
    client.harness.run_steps(4);
}

#[test]
fn an_open_threads_status_tells_what_is_left_of_its_snooze() {
    let mut client = Client::new();
    open(&mut client, "fix the menu");
    let mut told = |until: String| {
        client.thread_becomes("fix the menu", |thread| {
            thread.snoozed_at = Some("2026-12-01T10:00:00.000Z".into());
            thread.snoozed_until = Some(until.clone());
        });
        // The list has a shelf of that name.
        let beside_the_list = client
            .texts()
            .into_iter()
            .filter(|(text, rect)| text.starts_with("Snoozed") && rect.left() > SIDEBAR_WIDTH);
        beside_the_list.map(|(text, _)| text).collect::<Vec<_>>()
    };
    assert_eq!(told(INDEFINITE_UNTIL.into()), ["Snoozed"]);
    let ahead = chrono::Utc::now() + chrono::Duration::minutes(170);
    assert_eq!(told(ahead.to_rfc3339()), ["Snoozed, 3h left"]);
}

/// `isThreadWokeUnseen`: until the thread is read again, or its next run ends in front of its reader.
#[test]
fn an_open_thread_tells_that_it_woke_until_that_is_seen() {
    let mut client = Client::with(
        Vec2::new(1440.0, 1000.0),
        settings(),
        capabilities(),
        vec![thread("fix the menu", 10, json!({}))],
    );
    open(&mut client, "fix the menu");
    let at = |hour: u32| Some(format!("2026-12-01T{hour:02}:00:00.000Z"));
    let mut told = |visited: Option<String>, completed: Option<String>, settled: bool| {
        client.app().last_visited.clear();
        client.thread_becomes("fix the menu", |thread| {
            (thread.snoozed_at, thread.snoozed_until) = (at(10), at(12));
            thread.last_visited_at = visited.clone().map(Some);
            thread.settled_override = settled.then(|| "settled".to_owned());
            thread.latest_run = Some(RunSummary {
                run_id: "r".into(),
                status: "completed".into(),
                completed_at: completed.clone(),
                ..Default::default()
            });
        });
        client.shows("Woke from snooze")
    };
    assert!(told(at(9), at(9), false));
    assert!(told(at(11), None, false));
    assert!(!told(at(12), at(9), false), "read since");
    assert!(!told(at(9), at(12), false), "its run ended since");
    assert!(!told(at(9), at(9), true), "settled");
}
