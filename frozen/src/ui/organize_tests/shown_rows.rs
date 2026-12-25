//! What a card of the sidebar shows, as chosen in Settings → Appearance.

use std::time::{Duration, Instant};

use pluto_core::thread_groups::Section;

use super::*;
use crate::ui::shown_items::ROW_LAYOUT;
use crate::ui::sidebar_layout::{CARD_DETAILS, CARD_SLOT, MEMBER_HEIGHT, SLIM_HEIGHT};

const LINK: &str = "PR #7, status pending";

/// "plain" has nothing but its branch, "linked" a pull request, "shell" a terminal that runs a
/// command, and "member" is in a group.
fn list() -> Client {
    let link = json!([{"number": 7, "state": "open", "url": "https://e.test/pull/7", "repository": "o/r"}]);
    let threads = vec![
        thread("plain", 10, json!({"branch": "topic/plain"})),
        thread(
            "linked",
            11,
            json!({"branch": "topic/linked", "pullRequests": link}),
        ),
        thread(
            "shell",
            12,
            json!({"branch": null, "pinnedAt": "2026-12-01T10:00:00Z"}),
        ),
        thread(
            "member",
            13,
            json!({"branch": "topic/member", "group": group("g1", "Billing")}),
        ),
    ];
    let size = Vec2::new(1440.0, 1000.0);
    let mut client = Client::with(size, settings(), capabilities(), threads);
    let terminal = |id: &str, runs: bool| {
        json!({"type": "upsert", "terminal": {"threadId": id, "terminalId": "one",
            "hasRunningSubprocess": runs}})
    };
    client
        .app()
        .terminal_metadata_event(&terminal("shell", true));
    client
        .app()
        .terminal_metadata_event(&terminal("plain", false));
    client.harness.run_steps(2);
    client
}

impl Client {
    fn toggle(&mut self, item: &str) {
        self.app().toggle_shown(ROW_LAYOUT, item);
        self.harness.run_steps(2);
    }

    /// The height of a thread's row in the list.
    fn height(&mut self, id: &str) -> f32 {
        let layout = self.app().sidebar_layout();
        let blocks = [Section::Pinned, Section::Active].map(|section| layout.block(section));
        let mut entries = blocks.into_iter().flat_map(|block| &block.entries);
        let entry = entries.find(|entry| entry.thread().is_some_and(|thread| thread.id == id));
        entry.expect("the row is listed").height
    }

    /// Whether the window sleeps once what a change set off is over.
    fn rests(&mut self) -> bool {
        self.harness.event(egui::Event::PointerGone);
        // The drafts are saved within the first second, by the machine's clock.
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            self.harness.run_steps(60);
            let window = &self.harness.output().viewport_output[&egui::ViewportId::ROOT];
            if window.repaint_delay > Duration::from_secs(1) || Instant::now() > deadline {
                return window.repaint_delay > Duration::from_secs(1);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

const FOLDED: f32 = CARD_SLOT - CARD_DETAILS;

#[test]
fn a_card_is_as_tall_as_what_it_shows() {
    let mut client = list();
    let branches = ["topic/plain", "topic/linked", "topic/member"];
    // As the cards were before they could be chosen: all as tall, even without a branch.
    client.toggle("terminals");
    for id in ["plain", "linked", "shell"] {
        assert_eq!(client.height(id), CARD_SLOT, "{id}");
    }
    assert!(branches.iter().all(|branch| client.shows(branch)));
    client.toggle("terminals");

    client.toggle("branch");
    for (id, height) in [
        ("plain", FOLDED),
        ("linked", CARD_SLOT),
        ("shell", CARD_SLOT),
        ("member", MEMBER_HEIGHT),
    ] {
        assert_eq!(client.height(id), height, "{id}");
    }
    assert!(!branches.iter().any(|branch| client.shows(branch)));
    assert!(client.has_named(LINK));
    assert!(client.has_named("1 terminal process running. Open terminal"));

    // Nothing is left of a line whose items are hidden.
    for item in ["pullRequest", "terminals", "agents"] {
        client.toggle(item);
    }
    for id in ["plain", "linked", "shell"] {
        assert_eq!(client.height(id), FOLDED, "{id}");
    }
    assert_eq!(client.height("member"), SLIM_HEIGHT);
    assert!(!client.has_named(LINK) && client.shows("linked"));
    assert!(!client.has_named("1 terminal process running. Open terminal"));
}

/// The rows below move with those above, and each still answers where it is drawn.
#[test]
fn a_change_moves_the_rows_and_their_clicks() {
    let mut client = list();
    client.toggle("branch");
    let order = |client: &mut Client| {
        let mut rows: Vec<(f32, &str)> = ["linked", "plain", "shell"]
            .map(|id| (client.find(id).center().y, id))
            .into();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows
    };
    let before = order(&mut client);
    client.toggle("terminals");
    let after = order(&mut client);
    let moved: Vec<f32> = before.iter().zip(&after).map(|(b, a)| b.0 - a.0).collect();
    assert_eq!(
        moved,
        [0.0, CARD_DETAILS, CARD_DETAILS],
        "{before:?} {after:?}"
    );
    for (at, id) in after {
        let pos = Pos2::new(100.0, at);
        client.button_at(pos, PointerButton::Primary, Modifiers::NONE);
        assert_eq!(client.app().selected.as_deref(), Some(id));
    }
}

#[test]
fn the_top_line_shows_what_is_chosen_and_always_the_status() {
    let mut client = list();
    let count = |client: &Client, text: &str| {
        let texts = client.texts();
        let cards = |rect: &Rect| rect.left() < crate::theme::SIDEBAR_WIDTH && rect.top() > 180.0;
        texts
            .iter()
            .filter(|(t, rect)| t == text && cards(rect))
            .count()
    };
    let ages = |client: &Client| {
        let texts = client.texts();
        let age =
            |text: &str| text.ends_with('d') && text.trim_end_matches('d').parse::<u32>().is_ok();
        texts.iter().filter(|(text, _)| age(text)).count()
    };
    assert_eq!(count(&client, "Demo"), 3);
    let aged = ages(&client);
    assert!(aged >= 3, "{:?}", client.texts());
    client.toggle("projectName");
    assert_eq!(count(&client, "Demo"), 0);
    client.toggle("time");
    assert!(ages(&client) <= aged - 3);
    client.thread_becomes("plain", |thread| thread.has_pending_approvals = true);
    assert_eq!(count(&client, "Approval"), 1, "{:?}", client.texts());
}

/// A terminal that runs something pulses on its card, and draws each frame of it: hidden, it does
/// not wake the window.
#[test]
fn a_hidden_terminal_draws_nothing_at_rest() {
    let mut client = list();
    client.toggle("branch");
    assert!(!client.rests());
    client.toggle("terminals");
    assert!(client.rests());
    // Nor is the list laid out again for another.
    let before = client.app().sidebar_layout();
    let started = json!({"type": "upsert", "terminal": {"threadId": "plain", "terminalId": "one",
        "hasRunningSubprocess": true}});
    client.app().terminal_metadata_event(&started);
    assert!(Arc::ptr_eq(&before, &client.app().sidebar_layout()));
    let ended = json!({"type": "remove", "threadId": "plain", "terminalId": "one"});
    client.app().terminal_metadata_event(&ended);
    // It counts again as soon as it is shown, whatever happened meanwhile.
    let ended = json!({"type": "remove", "threadId": "shell", "terminalId": "one"});
    client.app().terminal_metadata_event(&ended);
    client.toggle("terminals");
    assert_eq!(client.height("shell"), FOLDED);
    assert!(client.rests());
}
