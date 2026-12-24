//! The snooze menus: a thread wakes when the option read, and only what the server takes is offered.

use chrono::{DateTime, Duration, SecondsFormat, Utc};

use super::*;

const TWO: [&str; 2] = ["fix the menu", "read the logs"];

fn tomorrow() -> Client {
    let settings = with_options(json!([{"kind": "at", "day": "tomorrow", "time": "09:00"}]));
    Client::with(
        Vec2::new(1440.0, 1000.0),
        settings,
        capabilities(),
        threads(),
    )
}

/// The three ways to the options: a row's menu, the selection's, and the clock of a row.
const WAYS: [fn(&mut Client); 3] = [
    |client| {
        client.menu("fix the menu");
        client.click("Snooze");
    },
    |client| {
        client.select(&TWO);
        client.menu("fix the menu");
        client.click("Snooze (2)");
    },
    |client| {
        let clock = client.settle_button("fix the menu") - Vec2::new(43.0, 0.0);
        client.button_at(clock, PointerButton::Primary, Modifiers::NONE);
    },
];

impl Client {
    /// Clicks Tomorrow in a menu open for so long that it wakes the threads at `until`.
    #[track_caller]
    fn choose_tomorrow(&mut self, until: DateTime<Utc>) {
        self.app().organize.snooze_menu[0].until = until;
        self.harness.run_steps(2);
        // A row's menu tells the time after the name.
        let texts = self.texts().into_iter();
        let mut options = texts.filter(|(text, _)| text.starts_with("Tomorrow"));
        let (_, at) = options.next().expect("Tomorrow is offered");
        self.button_at(at.center(), PointerButton::Primary, Modifiers::NONE);
    }
}

#[test]
fn a_thread_sleeps_until_the_time_its_menu_shows() {
    for (way, open) in WAYS.iter().enumerate() {
        let mut client = tomorrow();
        open(&mut client);
        // Midnight passes under the open menu: worked out again, it would be a day later.
        let shown = Utc::now() + Duration::hours(7);
        client.choose_tomorrow(shown);
        let commands = client.commands();
        assert_eq!(commands.len(), if way == 1 { 2 } else { 1 }, "way {way}");
        let until = shown.to_rfc3339_opts(SecondsFormat::Millis, true);
        for command in &commands {
            assert_eq!(command["type"], "thread.snooze");
            assert_eq!(command["snoozedUntil"], until, "way {way}");
        }
        assert!(client.toasts().is_empty() && client.selected().is_empty());
    }
}

#[test]
fn a_time_that_passed_under_the_menu_snoozes_nothing() {
    for (way, open) in WAYS.iter().enumerate() {
        let mut client = tomorrow();
        open(&mut client);
        client.choose_tomorrow(Utc::now());
        assert!(client.commands().is_empty(), "way {way}");
        assert_eq!(client.toasts(), ["Could not snooze thread"], "way {way}");
        let kept: &[&str] = if way == 1 { &TWO } else { &[] };
        assert_eq!(client.selected(), kept, "to choose another time");
    }
}

/// A server from before the snooze options refuses to snooze a thread whose question waits.
#[test]
fn a_question_is_snoozed_only_where_the_server_takes_it() {
    let mut before = settings();
    before.as_object_mut().unwrap().remove("snoozePresets");
    for (settings, offered) in [(settings(), true), (before, false)] {
        let size = Vec2::new(1440.0, 1000.0);
        let mut client = Client::with(size, settings, capabilities(), threads());
        client.thread_becomes("fix the menu", |thread| {
            thread.has_pending_user_input = true
        });
        for open in [WAYS[0], WAYS[2]] {
            open(&mut client);
            assert_eq!(client.shows("Indefinitely"), offered);
            client.press(Key::Escape);
        }
        client.menu("read the logs");
        client.click("Snooze");
        assert!(client.shows("Indefinitely"), "it asks nothing");
        client.press(Key::Escape);
        client.select(&TWO);
        client.menu("fix the menu");
        assert_eq!(client.shows("Snooze (2)"), offered);
    }
}
