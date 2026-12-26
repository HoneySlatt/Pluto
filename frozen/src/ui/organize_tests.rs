//! Groups, tags and snooze options in the window, against a server that answers what the tests say.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender};

use eframe::egui::{self, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pluto_core::snooze_presets::INDEFINITE_UNTIL;
use serde_json::{Value, json};

use crate::app::App;
use crate::model::Thread;
use crate::protocol::{Action, Connection, Event, Route};
use crate::ui::sidebar_layout::FOLDS;

mod arrows;
mod keys;
mod lists;
mod saved_actions;
mod settings_rows;
mod shown_rows;
mod snoozing;
mod states;
mod thread_shortcuts;
mod titles;

fn thread(id: &str, minute: u32, fields: Value) -> Value {
    let at = format!("2026-12-01T10:{minute:02}:00.000Z");
    let mut thread = json!({"id": id, "projectId": "p", "title": id, "createdAt": at,
        "updatedAt": at, "latestUserMessageAt": at, "branch": "main",
        "modelSelection": {"instanceId": "codex", "model": "gpt-5"}});
    for (key, value) in fields.as_object().expect("the thread's fields") {
        thread[key] = value.clone();
    }
    thread
}

fn group(id: &str, name: &str) -> Value {
    json!({"id": id, "name": name, "icon": {"kind": "lucide", "name": "rocket", "color": "blue"}})
}

/// Two groups in Active, and threads on their own.
fn threads() -> Vec<Value> {
    let billing = group("g1", "Billing");
    vec![
        thread("invoice totals", 10, json!({"group": billing})),
        thread(
            "invoice layout",
            11,
            json!({"group": billing, "tags": ["later"]}),
        ),
        thread(
            "old invoices",
            1,
            json!({"group": billing, "archivedAt": "2026-12-02T10:00:00Z"}),
        ),
        thread(
            "search index",
            20,
            json!({"group": group("g2", "Search"), "tags": ["bug"]}),
        ),
        thread("read the logs", 30, json!({"tags": ["bug", "later"]})),
        thread("fix the menu", 31, json!({})),
    ]
}

/// What a server of T3 v0.1.17 with groups on sends.
fn settings() -> Value {
    json!({"threadGroupsEnabled": true, "hideTaggedThreads": false, "hiddenThreadTags": [],
    "enableProviderUpdateChecks": false, "snoozePresets": [
        {"kind": "after", "minutes": 60},
        {"kind": "after", "minutes": 180},
        {"kind": "at", "day": "today", "time": "18:00"},
        {"kind": "at", "day": "tomorrow", "time": "09:00"},
        {"kind": "at", "day": "monday", "time": "09:00"}
    ]})
}

fn capabilities() -> Value {
    json!({"threadGroups": true, "threadPinning": true, "threadPinReorder": true,
        "threadActiveReorder": true, "threadSettlement": true, "threadSnooze": true,
        "threadAutoSettlement": true})
}

struct Client {
    harness: Harness<'static, App>,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
}

impl Client {
    fn new() -> Self {
        Self::with(
            Vec2::new(1440.0, 1000.0),
            settings(),
            capabilities(),
            threads(),
        )
    }

    fn with(size: Vec2, settings: Value, capabilities: Value, threads: Vec<Value>) -> Self {
        let mut harness = crate::app::offline_harness();
        harness.set_size(size);
        let config = json!({"type": "snapshot", "config": {"settings": settings, "providers": [],
            "environment": {"environmentId": "e", "label": "Workshop",
                "capabilities": capabilities}}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": threads}});
        let (connection, actions, events) = Connection::fake(crate::repaint(&harness.ctx));
        let app = harness.state_mut();
        app.load_offline(&config, &shell).expect("the shell loads");
        app.use_connection_for_tests(connection);
        harness.run_steps(4);
        let mut client = Self {
            harness,
            actions,
            events,
        };
        client.sent();
        client
    }

    fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    /// What was sent since the last look.
    fn sent(&mut self) -> Vec<Action> {
        self.actions.try_iter().collect()
    }

    /// The commands sent since the last look.
    fn commands(&mut self) -> Vec<Value> {
        let sent = self.sent().into_iter().filter_map(|action| match action {
            Action::Dispatch(command) => Some(command),
            _ => None,
        });
        sent.collect()
    }

    /// The patches of the settings sent since the last look, each with its request's key.
    fn patches(&mut self) -> Vec<(String, Value)> {
        let sent = self.sent().into_iter().filter_map(|action| match action {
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
    fn patch(&mut self) -> (String, Value) {
        let mut patches = self.patches();
        assert_eq!(patches.len(), 1, "{patches:?}");
        patches.remove(0)
    }

    fn receive(&mut self, event: Event) {
        self.events.send(event).expect("the client listens");
        self.harness.run_steps(3);
    }

    fn take(&mut self, command: &Value) {
        let id = command["commandId"].as_str().unwrap().to_owned();
        self.receive(Event::Data(Route::Command(id), json!({})));
    }

    fn refuse(&mut self, command: &Value, reason: &str) {
        let id = command["commandId"].as_str().unwrap().to_owned();
        self.receive(Event::Failed(Route::Command(id), reason.into()));
    }

    fn lose_connection(&mut self) {
        self.receive(Event::Disconnected(
            "The server closed the connection".into(),
        ));
    }

    /// The server's settings change, whoever wrote them.
    fn settings_become(&mut self, settings: &Value) {
        let changed = json!({"type": "settingsUpdated", "payload": {"settings": settings}});
        self.receive(Event::Data(Route::Config, changed));
    }

    /// Changes the fields of a thread as the server would.
    fn thread_becomes(&mut self, id: &str, change: impl Fn(&mut Thread)) {
        let threads = &mut self.app().state.threads;
        let thread = threads.iter_mut().find(|thread| thread.id == id).unwrap();
        change(Arc::make_mut(thread));
        self.harness.run_steps(2);
    }

    /// The text on screen, in the order it is drawn.
    fn texts(&self) -> Vec<(String, Rect)> {
        let shapes = &self.harness.output().shapes;
        let texts = shapes.iter().filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => {
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                // What a list or a menu scrolled away is drawn too, and clipped.
                let seen = clipped.clip_rect.contains(rect.center());
                seen.then(|| (text.galley.text().to_owned(), rect))
            }
            _ => None,
        });
        texts.filter(|(text, _)| !text.is_empty()).collect()
    }

    fn shows(&self, wanted: &str) -> bool {
        self.texts().iter().any(|(text, _)| text == wanted)
    }

    /// The last text drawn that reads `wanted`: a menu's or a dialog's comes after the page's.
    #[track_caller]
    fn find(&self, wanted: &str) -> Rect {
        let texts = self.texts();
        let found = texts.iter().rfind(|(text, _)| text == wanted);
        found.unwrap_or_else(|| panic!("no {wanted}: {texts:?}")).1
    }

    fn button_at(&mut self, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.run_steps(2);
        for pressed in [true, false] {
            self.harness.event_modifiers(
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                },
                modifiers,
            );
        }
        self.harness.run_steps(3);
    }

    #[track_caller]
    fn click(&mut self, label: &str) {
        let at = self.find(label).center();
        self.button_at(at, PointerButton::Primary, Modifiers::NONE);
    }

    /// Adds each of `names` to the selection.
    #[track_caller]
    fn select(&mut self, names: &[&str]) {
        for name in names {
            let at = self.find(name).center();
            self.button_at(at, PointerButton::Primary, Modifiers::COMMAND);
        }
    }

    fn selected(&mut self) -> Vec<String> {
        let mut selected: Vec<String> = self.app().selection.iter().cloned().collect();
        selected.sort_unstable();
        selected
    }

    /// Opens the menu of the row, or the heading, that reads `label`.
    fn menu(&mut self, label: &str) {
        let at = self.find(label).center();
        self.button_at(at, PointerButton::Secondary, Modifiers::NONE);
    }

    /// Turns the wheel over `label`, to the end of what holds it.
    fn scroll_down(&mut self, label: &str) {
        let at = self.find(label).center();
        self.harness.event(egui::Event::PointerMoved(at));
        self.harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, -2000.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        self.harness.run_steps(20);
    }

    /// Clicks what a screen reader calls `name`.
    fn click_named(&mut self, name: &str) {
        self.harness.get_by_label(name).click();
        self.harness.run_steps(3);
    }

    fn has_named(&self, name: &str) -> bool {
        self.harness.query_by_label(name).is_some()
    }

    fn type_text(&mut self, text: &str) {
        self.harness.event(egui::Event::Text(text.to_owned()));
        self.harness.run_steps(2);
    }

    fn press(&mut self, key: Key) {
        self.harness.key_press(key);
        self.harness.run_steps(3);
    }

    /// Where `text` shows from left to right: an option's field comes before what it gives.
    fn places(&self, text: &str) -> Vec<Pos2> {
        let texts = self.texts().into_iter();
        let found = texts.filter(|(shown, _)| shown == text);
        let mut places: Vec<Pos2> = found.map(|(_, rect)| rect.center()).collect();
        places.sort_by(|a, b| a.x.total_cmp(&b.x));
        places
    }

    /// Replaces the text of the field that holds `held`.
    #[track_caller]
    fn fill(&mut self, held: &str, text: &str) {
        let pos = self.places(held)[0];
        self.button_at(pos, PointerButton::Primary, Modifiers::NONE);
        self.harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        self.harness.run_steps(1);
        self.harness.key_press(Key::Backspace);
        self.type_text(text);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.harness.event(egui::Event::PointerMoved(from));
        self.harness.run_steps(2);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.harness.event(button(from, true));
        self.harness.run_steps(1);
        for step in 1..=4 {
            let at = from + (to - from) * (step as f32 / 4.0);
            self.harness.event(egui::Event::PointerMoved(at));
            self.harness.run_steps(1);
        }
        self.harness.event(button(to, false));
        self.harness.run_steps(3);
    }

    fn toasts(&mut self) -> Vec<String> {
        let titles = self.app().toasts.titles();
        titles.into_iter().map(str::to_owned).collect()
    }

    fn open_general(&mut self) {
        self.app().open_settings();
        self.harness.run_steps(4);
        self.sent();
    }
}

fn ids(commands: &[Value]) -> Vec<&str> {
    let ids = commands.iter().map(|command| command["threadId"].as_str());
    ids.map(Option::unwrap).collect()
}

#[test]
fn a_heading_folds_its_group_and_the_fold_is_kept() {
    let mut client = Client::new();
    assert!(client.shows("Billing") && client.shows("invoice totals"));
    assert!(
        !client.shows("old invoices"),
        "an archived member is not listed"
    );
    client.click("Billing");
    assert!(client.shows("Billing") && !client.shows("invoice totals"));
    assert!(client.shows("search index"), "the other group stays open");
    assert_eq!(client.app().client_settings[FOLDS], json!(["g1"]));
    client.click("Billing");
    assert!(client.shows("invoice totals"));
    assert_eq!(client.app().client_settings[FOLDS], json!([]));
}

#[test]
fn a_heading_counts_its_threads_and_folded_tells_the_most_urgent_state() {
    let mut client = Client::new();
    let on_heading = |client: &Client, text: &str| {
        let line = client.find("Billing").center().y;
        let texts = client.texts();
        texts
            .iter()
            .any(|(shown, rect)| shown == text && (rect.center().y - line).abs() < 6.0)
    };
    assert!(on_heading(&client, "2"));
    client.thread_becomes("invoice layout", |thread| {
        thread.has_pending_approvals = true
    });
    client.click("Billing");
    client.harness.event(egui::Event::PointerGone);
    client.harness.run_steps(2);
    assert!(
        !on_heading(&client, "2"),
        "its state takes the count's place"
    );
}

#[test]
fn a_group_is_made_from_a_threads_menu() {
    let mut client = Client::new();
    client.menu("fix the menu");
    client.click("Add to group");
    client.click("New group…");
    assert!(client.shows("Create group"));
    // Nothing typed: nothing to send.
    client.press(Key::Enter);
    client.click("Create group");
    assert!(client.commands().is_empty());

    client.click("Group name");
    client.type_text("  Menus ");
    client.press(Key::Enter);
    let commands = client.commands();
    assert_eq!(commands.len(), 1);
    let command = &commands[0];
    let id = command["group"]["id"]
        .as_str()
        .expect("the group has an id");
    assert!(!id.is_empty());
    assert_eq!(
        *command,
        json!({"type": "thread.group.set", "commandId": command["commandId"],
            "threadId": "fix the menu", "group": {"id": id, "name": "Menus"},
            "expectedGroup": null})
    );
    // It waits for the server, and asks once.
    client.click("Create group");
    client.press(Key::Escape);
    assert!(client.commands().is_empty());
    assert!(client.shows("Create group"));
    client.take(command);
    assert!(!client.shows("Create group"));
    assert!(client.toasts().is_empty());
}

#[test]
fn a_typed_name_joins_the_group_that_has_it() {
    let mut client = Client::new();
    client.menu("fix the menu");
    client.click("Add to group");
    client.click("New group…");
    client.click("Group name");
    client.type_text("billing");
    client.click("Add to group");
    let commands = client.commands();
    assert_eq!(commands[0]["group"], group("g1", "Billing"));
}

#[test]
fn a_menu_moves_a_thread_to_another_group_or_out() {
    let mut client = Client::new();
    client.menu("invoice totals");
    client.click("Move to group");
    client.click("Search");
    let commands = client.commands();
    assert_eq!(ids(&commands), ["invoice totals"]);
    assert_eq!(commands[0]["group"], group("g2", "Search"));
    assert_eq!(commands[0]["expectedGroup"], group("g1", "Billing"));
    client.take(&commands[0]);

    client.menu("invoice layout");
    client.click("Remove from group");
    let commands = client.commands();
    assert_eq!(commands[0]["group"], Value::Null);
    // Someone moved it meanwhile.
    client.refuse(&commands[0], "The thread changed group");
    assert_eq!(client.toasts(), ["Some threads could not be updated"]);
}

#[test]
fn several_threads_join_and_the_refused_ones_can_be_tried_again() {
    let mut client = Client::new();
    client.select(&["fix the menu", "read the logs"]);
    client.menu("fix the menu");
    client.click("Add to group");
    client.click("New group…");
    client.click("Group name");
    client.type_text("Desk");
    client.press(Key::Enter);
    let commands = client.commands();
    assert_eq!(commands.len(), 2);
    assert_eq!(
        commands[0]["group"], commands[1]["group"],
        "one group for both"
    );
    client.take(&commands[0]);
    assert!(client.toasts().is_empty() && client.shows("Create group"));
    client.refuse(&commands[1], "Busy");
    assert_eq!(client.toasts(), ["Some threads could not be updated"]);
    // The dialog stays, for the one that is left.
    client.click("Create group");
    let again = client.commands();
    assert_eq!(ids(&again), ids(&commands[1..]));
}

#[test]
fn editing_a_group_changes_it_on_every_member() {
    let mut client = Client::new();
    client.menu("Billing");
    client.click("Edit group");
    client.press(Key::End);
    client.type_text(" 2027");
    client.click("Save");
    let commands = client.commands();
    let mut members = ids(&commands);
    members.sort_unstable();
    // The archived one too: it would bring the old name back.
    assert_eq!(
        members,
        ["invoice layout", "invoice totals", "old invoices"]
    );
    for command in &commands {
        assert_eq!(command["group"], group("g1", "Billing 2027"));
        assert_eq!(command["expectedGroup"], group("g1", "Billing"));
    }
}

#[test]
fn ungrouping_frees_every_member_once_confirmed() {
    let mut client = Client::new();
    client.menu("Billing");
    client.click("Ungroup threads");
    assert!(client.commands().is_empty());
    assert!(client.shows("Threads stay in their current lists."));
    client.click("Ungroup threads");
    let commands = client.commands();
    assert_eq!(commands.len(), 3);
    assert!(commands.iter().all(|command| command["group"].is_null()));
}

#[test]
fn a_headings_menu_acts_on_the_threads_it_lists() {
    let mut client = Client::new();
    client.menu("Billing");
    client.click("Pin group");
    let mut commands = client.commands();
    commands.sort_by_key(|command| command["orderKey"].as_str().map(str::to_owned));
    assert_eq!(ids(&commands), ["invoice totals", "invoice layout"]);
    assert!(
        commands
            .iter()
            .all(|command| command["type"] == "thread.pin")
    );

    client.menu("Search");
    client.click("Snooze group");
    client.click("Indefinitely");
    let commands = client.commands();
    assert_eq!(ids(&commands), ["search index"]);
    assert_eq!(commands[0]["type"], "thread.snooze");
    assert_eq!(commands[0]["snoozedUntil"], INDEFINITE_UNTIL);

    client.menu("Billing");
    client.click("Settle group");
    let commands = client.commands();
    assert_eq!(ids(&commands), ["invoice totals", "invoice layout"]);
    assert!(
        commands
            .iter()
            .all(|command| command["type"] == "thread.settle")
    );
}

#[test]
fn a_dropped_thread_is_placed_then_joins_the_group() {
    let mut client = Client::new();
    let from = client.find("fix the menu").center();
    let member = client.find("invoice layout");
    client.drag(from, Pos2::new(member.center().x, member.bottom() + 20.0));
    let first = client.commands();
    assert_eq!(
        first.len(),
        1,
        "each step waits for the one before: {first:?}"
    );
    assert_eq!(first[0]["type"], "thread.active.reorder");
    client.take(&first[0]);
    let second = client.commands();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0]["type"], "thread.group.set");
    assert_eq!(second[0]["group"]["id"], "g1");
    client.take(&second[0]);
    assert!(client.commands().is_empty() && client.toasts().is_empty());

    // A refused step ends it: the thread would join at the wrong place.
    client.drag(from, Pos2::new(member.center().x, member.bottom() + 20.0));
    let first = client.commands();
    client.refuse(&first[0], "Busy");
    assert!(client.commands().is_empty());
    assert_eq!(client.toasts(), ["Failed to reorder active threads"]);
}

#[test]
fn a_lost_connection_frees_the_dialog_and_forgets_the_steps() {
    let mut client = Client::new();
    client.menu("Billing");
    client.click("Ungroup threads");
    client.click("Ungroup threads");
    assert_eq!(client.commands().len(), 3);
    client.lose_connection();
    assert_eq!(client.toasts(), ["Some threads could not be updated"]);
    client.press(Key::Escape);
    assert!(!client.shows("Threads stay in their current lists."));

    let mut client = Client::new();
    let from = client.find("fix the menu").center();
    let to = client.find("invoice layout").center() + Vec2::new(0.0, 20.0);
    client.drag(from, to);
    let first = client.commands();
    client.lose_connection();
    assert_eq!(client.toasts(), ["Failed to reorder active threads"]);
    // The rest is not sent once the client is back.
    let id = first[0]["commandId"].as_str().unwrap().to_owned();
    assert!(!client.app().organize_settled(&id, None));
}

#[test]
fn another_server_closes_what_was_open_on_the_first() {
    let mut client = Client::new();
    client.menu("Billing");
    client.click("Edit group");
    assert!(client.shows("Save"));
    client.app().forget_server();
    client.harness.run_steps(3);
    assert!(client.app().organize.group_dialog.is_none());
}

#[test]
fn tags_are_set_and_taken_off() {
    let mut client = Client::new();
    client.menu("fix the menu");
    client.click("Tags…");
    // The most used lead, and one can be found by typing.
    let (bug, later) = (client.find("bug").top(), client.find("later").top());
    assert!(bug < later);
    client.type_text("Bug");
    assert!(client.shows("Add “Bug”"), "tags differ by their case");
    assert!(client.shows("bug") && !client.shows("later"));
    client.press(Key::Enter);
    let commands = client.commands();
    assert_eq!(
        commands,
        [
            json!({"type": "thread.tag.set", "commandId": commands[0]["commandId"],
            "threadId": "fix the menu", "tag": "Bug", "tagged": true})
        ]
    );
    // The field is ready for the next one.
    client.type_text("lat");
    client.click("later");
    let commands = client.commands();
    assert_eq!(
        (&commands[0]["tag"], &commands[0]["tagged"]),
        (&json!("later"), &json!(true))
    );
    client.thread_becomes("fix the menu", |thread| thread.tags = vec!["later".into()]);
    client.click("later");
    let commands = client.commands();
    assert_eq!(
        (&commands[0]["tag"], &commands[0]["tagged"]),
        (&json!("later"), &json!(false))
    );
    client.refuse(&commands[0], "Busy");
    assert_eq!(client.toasts(), ["Some threads could not be updated"]);
    client.click("Done");
    assert!(client.app().organize.tags_dialog.is_none());
}

#[test]
fn a_tag_some_threads_carry_is_set_on_the_others_first() {
    let mut client = Client::new();
    client.select(&["fix the menu", "read the logs"]);
    client.menu("fix the menu");
    client.click("Tags…");
    assert!(client.shows("2 threads"));
    client.click("bug");
    let commands = client.commands();
    assert_eq!(ids(&commands), ["fix the menu"], "the other one has it");
    client.thread_becomes("fix the menu", |thread| thread.tags = vec!["bug".into()]);
    client.click("bug");
    let commands = client.commands();
    assert_eq!(commands.len(), 2);
    assert!(commands.iter().all(|command| command["tagged"] == false));
}

#[test]
fn hiding_a_tag_takes_its_threads_out_of_the_list() {
    let mut client = Client::new();
    client.menu("fix the menu");
    client.click("Tags…");
    assert!(!client.shows("Hide threads with a hidden tag"));
    client.click_named("Hide the threads tagged later");
    let (key, patch) = client.patch();
    assert_eq!(
        patch,
        json!({"hiddenThreadTags": ["later"], "hideTaggedThreads": true})
    );
    // Until the server answers, a second change would start from the list before.
    client.click_named("Hide the threads tagged bug");
    assert!(client.patches().is_empty());
    let mut settings = settings();
    settings["hiddenThreadTags"] = json!(["later"]);
    settings["hideTaggedThreads"] = json!(true);
    client.receive(Event::Data(Route::Rpc(key), settings));
    assert!(client.has_named("Show the threads tagged later"));
    client.click("Done");
    assert!(!client.shows("read the logs") && !client.shows("invoice layout"));
    assert!(client.shows("invoice totals"));

    client.menu("fix the menu");
    client.click("Tags…");
    client.click_named("Hide the threads tagged bug");
    let (key, patch) = client.patch();
    assert_eq!(patch, json!({"hiddenThreadTags": ["later", "bug"]}));
    client.receive(Event::Failed(Route::Rpc(key), "Read only".into()));
    assert_eq!(client.toasts(), ["Could not save the change"]);
    assert!(
        client.has_named("Hide the threads tagged bug"),
        "nothing changed"
    );
}

#[test]
fn a_list_that_hides_everything_says_why() {
    let mut settings = settings();
    settings["hideTaggedThreads"] = json!(true);
    settings["hiddenThreadTags"] = json!(["later"]);
    let tagged = vec![thread("read the logs", 1, json!({"tags": ["later"]}))];
    let size = Vec2::new(1440.0, 900.0);
    let client = Client::with(size, settings, capabilities(), tagged);
    assert!(client.shows("Every thread is hidden by its tags"));
}

#[test]
fn an_older_server_shows_none_of_it() {
    let capabilities = json!({"threadPinning": true, "threadSettlement": true,
        "threadSnooze": true});
    let size = Vec2::new(1440.0, 1000.0);
    let old = json!({"sidebarAutoSettleAfterDays": 3});
    let mut client = Client::with(size, old, capabilities, threads());
    assert!(!client.shows("Billing"), "groups are off");
    assert!(client.shows("invoice totals"));
    client.menu("fix the menu");
    assert!(client.shows("Settle thread"));
    for absent in ["Add to group…", "Add to group", "Tags…"] {
        assert!(!client.shows(absent), "{absent}");
    }
    client.press(Key::Escape);
    client.open_general();
    assert!(client.shows("Auto-settle inactive threads"));
    for absent in ["Snooze options", "Thread groups", "Hide tagged threads"] {
        assert!(!client.shows(absent), "{absent}");
    }
    assert!(client.toasts().is_empty() && client.patches().is_empty());
}

#[test]
fn a_snooze_menu_offers_the_users_own_times() {
    let mut settings = settings();
    settings["snoozePresets"] = json!([{"kind": "after", "minutes": 2880}, {"kind": "sunrise"}]);
    let size = Vec2::new(1440.0, 1000.0);
    let mut client = Client::with(size, settings, capabilities(), threads());
    client.menu("fix the menu");
    client.click("Snooze");
    let texts = client.texts();
    let offered = |start: &str| texts.iter().any(|(text, _)| text.starts_with(start));
    assert!(offered("In 2 days (") && offered("Indefinitely") && offered("Custom…"));
    assert!(!offered("In 1 hour") && !offered("Tomorrow"));
}

/// The snooze options as last sent, in order.
fn options(patch: &Value) -> &[Value] {
    patch["snoozePresets"].as_array().expect("a list")
}

fn after(minutes: u32) -> Value {
    json!({"kind": "after", "minutes": minutes})
}

/// The settings with only `options` in the snooze menus.
fn with_options(options: Value) -> Value {
    let mut settings = settings();
    settings["snoozePresets"] = options;
    settings
}

fn general(settings: Value) -> Client {
    let size = Vec2::new(1440.0, 2400.0);
    let mut client = Client::with(size, settings, capabilities(), threads());
    client.open_general();
    client
}

#[test]
fn a_snooze_option_is_added_changed_and_removed() {
    let mut client = general(with_options(json!([after(60)])));
    assert!(client.shows("Snooze options"));
    assert!(client.shows("Menu now: In 1 hour · Indefinitely"));
    client.click("Add option");
    let (first, patch) = client.patch();
    assert_eq!(options(&patch), [after(60), after(180)]);
    // The second change builds on the first, whose answer has not come.
    client.click_named("Remove snooze option 1");
    let (second, patch) = client.patch();
    assert_eq!(options(&patch), [after(180)]);
    client.receive(Event::Data(
        Route::Rpc(first),
        with_options(json!([after(60), after(180)])),
    ));
    assert!(client.shows("Menu now: In 3 hours · Indefinitely"));
    client.receive(Event::Data(
        Route::Rpc(second),
        with_options(json!([after(180)])),
    ));
    assert!(client.shows("Menu now: In 3 hours · Indefinitely"));

    client.click_named("Increase");
    let (_, patch) = client.patch();
    assert_eq!(options(&patch), [after(240)]);
    // The amount can be typed; nothing is sent until the field is left.
    client.fill("4", "7");
    assert!(client.patches().is_empty());
    client.press(Key::Enter);
    let (_, patch) = client.patch();
    assert_eq!(options(&patch), [after(420)]);
    client.click("hours");
    client.click("days");
    let (_, patch) = client.patch();
    assert_eq!(options(&patch), [after(7 * 1440)]);
}

#[test]
fn a_snooze_option_moves_to_a_day_and_back() {
    let mut client = general(with_options(json!([after(90)])));
    client.click("In");
    client.click("Friday");
    let (_, patch) = client.patch();
    assert_eq!(
        options(&patch),
        [json!({"kind": "at", "day": "friday", "time": "09:00"})]
    );
    client.fill("9:00 AM", "2:30 pm");
    client.press(Key::Enter);
    let (_, patch) = client.patch();
    assert_eq!(
        options(&patch),
        [json!({"kind": "at", "day": "friday", "time": "14:30"})]
    );
    // What cannot be read as a time leaves the option as it was.
    client.fill("2:30 PM", "noonish");
    client.press(Key::Enter);
    assert!(client.patches().is_empty());
    assert_eq!(
        client.places("2:30 PM").len(),
        2,
        "in the field, and in what it gives"
    );
    // The option's field: on most days, what it gives says "Friday" too.
    let field = client.places("Friday")[0];
    client.button_at(field, PointerButton::Primary, Modifiers::NONE);
    client.click("In");
    let (_, patch) = client.patch();
    assert_eq!(
        options(&patch),
        [after(90)],
        "the duration it had comes back"
    );
}

#[test]
fn a_refused_snooze_option_is_undone() {
    let mut client = general(with_options(json!([after(60)])));
    client.click("Add option");
    let (key, _) = client.patch();
    assert!(client.shows("Menu now: In 1 hour · In 3 hours · Indefinitely"));
    client.receive(Event::Failed(Route::Rpc(key), "Read only".into()));
    assert_eq!(client.toasts(), ["Could not save the change"]);
    assert!(client.shows("Menu now: In 1 hour · Indefinitely"));
}

#[test]
fn an_unknown_snooze_option_shows_and_is_sent_back_whole() {
    let sunrise = json!({"kind": "sunrise", "city": "Oslo"});
    let mut client = general(with_options(json!([sunrise, after(60)])));
    assert!(client.shows("Unknown option") && client.shows("Not offered here"));
    client.click("Add option");
    let (_, patch) = client.patch();
    // Listed after those the menu offers.
    assert_eq!(options(&patch), [after(60), sunrise, after(180)]);
    client.click_named("Remove snooze option 2");
    let (_, patch) = client.patch();
    assert_eq!(options(&patch), [after(60), after(180)]);
}

#[test]
fn the_snooze_options_follow_another_client_and_go_back_to_the_defaults() {
    let mut client = general(settings());
    assert!(!client.has_named("Reset to default"));
    client.settings_become(&with_options(json!([after(60), after(60), after(30)])));
    assert!(client.shows("Duplicate of an option above"));
    assert!(client.shows("Menu now: In 30 minutes · In 1 hour · Indefinitely"));
    client.click_named("Reset to default");
    let (_, patch) = client.patch();
    let mut kinds = options(&patch).to_vec();
    let mut defaults = options(&settings()).to_vec();
    kinds.sort_by_key(Value::to_string);
    defaults.sort_by_key(Value::to_string);
    assert_eq!(kinds, defaults);
}

#[test]
fn no_more_than_eight_snooze_options_are_added() {
    let eight: Vec<Value> = (1..=8).map(|hour| after(hour * 60)).collect();
    let mut client = general(with_options(json!(eight)));
    assert!(client.shows("Up to 8 options"));
    client.click("Add option");
    assert!(client.patches().is_empty());
}

#[test]
fn the_settings_turn_groups_and_the_tag_filter_on() {
    let mut off = settings();
    off["threadGroupsEnabled"] = json!(false);
    let mut client = general(off);
    let switch = |client: &mut Client, title: &str| {
        let row = client.find(title);
        // The card is 848 wide, in the middle of the page.
        let page = (crate::theme::SIDEBAR_WIDTH + 1440.0) / 2.0;
        let at = Pos2::new(page + 424.0 - 32.0, row.center().y + 11.0);
        client.button_at(at, PointerButton::Primary, Modifiers::NONE);
    };
    switch(&mut client, "Thread groups");
    assert_eq!(client.patch().1, json!({"threadGroupsEnabled": true}));
    switch(&mut client, "Hide tagged threads");
    assert_eq!(client.patch().1, json!({"hideTaggedThreads": true}));
    switch(&mut client, "Group color background");
    assert!(client.patches().is_empty(), "this client's own");
    assert_eq!(client.app().client_settings["sidebarThreadGroupTint"], true);
}

/// The pictures of each part, for whoever wants to look at them.
#[test]
fn every_part_is_drawn_at_every_width() {
    let folder = std::env::var("PLUTO_GROUPS_SNAPSHOT_DIR").ok();
    let mut options = settings();
    options["snoozePresets"] = json!([after(60), after(90), {"kind": "sunrise"},
        {"kind": "at", "day": "friday", "time": "14:30"},
        {"kind": "at", "day": "today", "time": "00:00"}]);
    // One client for every width: the emoji's textures belong to the first one of a process.
    let mut client = Client::with(Vec2::new(360.0, 900.0), options, capabilities(), many());
    client.app().client_settings["sidebarThreadGroupTint"] = json!(true);
    client.app().snoozed_expanded = true;
    client.app().settled_expanded = true;
    client.thread_becomes("write the notes", |thread| {
        thread.has_pending_approvals = true
    });
    if folder.is_some() {
        // The emoji's font loads on a thread of its own.
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    for width in [360.0, 720.0, 1440.0] {
        let save = |client: &mut Client, name: &str| {
            // egui paints a warning over two widgets of one id: they would take each other's
            // clicks.
            let texts = client.texts();
            assert!(
                !texts.iter().any(|(text, _)| text.contains("widget ID")),
                "{texts:?}"
            );
            if let Some(folder) = &folder {
                let picture = client.harness.render().expect("the picture");
                let file = std::path::Path::new(folder).join(format!("{name}-{width}.png"));
                picture.save(file).expect("the file");
            }
        };
        client.harness.set_size(Vec2::new(width, 1400.0));
        // Below 768 px the sidebar is a sheet over the conversation.
        client.app().sidebar_sheet_open = true;
        client.harness.run_steps(6);
        assert!(client.shows("Release"), "the list at {width}");
        save(&mut client, "list");
        client.app().sidebar_sheet_open = false;
        client.harness.set_size(Vec2::new(width, 900.0));
        let layout = client.app().sidebar_layout();
        let billing = layout.headings.iter().find(|h| h.group.id == "g1").unwrap();
        let (group, threads) = (billing.group.clone(), billing.members.clone());
        client.app().open_group_dialog(threads[..1].to_vec());
        client.harness.run_steps(4);
        save(&mut client, "add");
        client.app().open_group_editor(&group);
        client.harness.run_steps(4);
        save(&mut client, "edit");
        client.app().open_group_dissolve(&group);
        client.harness.run_steps(4);
        save(&mut client, "ungroup");
        client.app().organize.group_dialog = None;
        client.app().open_tags_dialog(&threads);
        client.harness.run_steps(4);
        save(&mut client, "tags");
        client.app().organize.tags_dialog = None;
        client.harness.set_size(Vec2::new(width, 2400.0));
        client.open_general();
        save(&mut client, "settings");
        client.app().settings_page = None;
    }
}

/// A list with every kind of row.
fn many() -> Vec<Value> {
    let long = "A group whose name is far too long for the width of a sidebar";
    let pinned = |key: &str| json!({"pinnedAt": "2026-12-01T10:00:00Z", "pinOrderKey": key});
    let mut all = threads();
    let mut add = |id: &str, minute: u32, group: Value, mut fields: Value| {
        if !group.is_null() {
            fields["group"] = group;
        }
        all.push(thread(id, minute, fields));
    };
    let mut release = group("g3", "Release");
    release["icon"] = json!({"kind": "emoji", "emoji": "🚀"});
    add("ship the build", 2, release.clone(), pinned("d"));
    add("write the notes", 3, release, json!({}));
    add("keep an eye on it", 4, Value::Null, pinned("m"));
    let monogram = json!({"id": "g4", "name": long,
        "icon": {"kind": "monogram", "text": "XL", "color": "pink"}});
    let asleep = json!({"snoozedAt": "2026-12-01T10:00:00Z", "snoozedUntil": INDEFINITE_UNTIL});
    add("a member", 5, monogram, asleep.clone());
    add("sleeping", 6, Value::Null, asleep);
    let unknown = json!({"id": "g5", "name": "From later", "icon": {"kind": "hologram"}});
    let settled = json!({"settledOverride": "settled", "settledAt": "2026-12-01T10:00:00Z"});
    add("done", 7, unknown, settled.clone());
    add("done too", 8, Value::Null, settled);
    all
}
