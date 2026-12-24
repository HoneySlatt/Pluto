//! When a server that was lost, or did not answer at launch, is tried again:
//! by itself, for as long as the app or its service runs. The delays are
//! those of T3's clients (`client-runtime/src/connection/supervisor.ts`):
//! the tries slow down to one every few minutes, stop while the phone has
//! no network, and start over at once when Android tells of a network or
//! the app comes to the front.
//!
//! The wait itself is the app's (`RetryTimer.kt`): Android's clocks know how
//! long the phone slept, a thread's sleep does not.

use std::sync::Arc;
use std::time::{Duration, Instant};

use pluto_core::protocol::Action;

use super::{Net, Session};
use crate::{Core, Hub};

/// The most a live session that was just lost waits.
const JUST_LOST: Duration = Duration::from_millis(250);
const BASE: Duration = Duration::from_secs(1);
const CEILING: Duration = Duration::from_secs(300);
/// A connection shorter than this does not start the delays over: a server
/// that takes it and drops it would be tried in a loop.
const STABLE: Duration = Duration::from_secs(30);
/// How many tries the bar counts before it says the server is out of reach.
const SHOWN: u8 = 3;

/// The wait before the next try, after `failures` in a row: half of a
/// ceiling that doubles, and a part of the other half by `chance` (0 to 1),
/// so that clients of one server do not all come back together.
fn delay(failures: u32, chance: f64) -> Duration {
    let ceiling = match failures {
        0 => JUST_LOST,
        // 2^9 seconds is past the ceiling.
        _ => (BASE * (1 << failures.min(9))).min(CEILING),
    };
    let chance = if chance.is_nan() { 0.0 } else { chance };
    ceiling.mul_f64(0.5 + chance.clamp(0.0, 1.0) / 2.0)
}

fn chance() -> f64 {
    // The last four bytes of a random UUID are all random.
    f64::from(uuid::Uuid::new_v4().as_u128() as u32) / f64::from(u32::MAX)
}

#[derive(Default)]
pub struct Retries {
    /// Failures in a row, short connections included.
    failures: u32,
    /// When the present connection synchronized.
    since: Option<Instant>,
    /// The phone's default network; none when it has none, or when neither
    /// the app nor its service is there to use one.
    pub network: Option<i64>,
    /// The wait before the next try, until the app's timer takes it.
    wait: Option<Duration>,
}

impl Retries {
    /// The connection synchronized.
    pub fn reached(&mut self) {
        self.since = Some(Instant::now());
        self.wait = None;
    }

    /// The connection ended or never started: plans the next try, unless
    /// there is no network to try on.
    fn failed(&mut self) {
        let lasted = self.since.take().is_some_and(|at| at.elapsed() >= STABLE);
        self.failures = if lasted {
            0
        } else {
            self.failures.saturating_add(1)
        };
        self.wait = self.network.map(|_| delay(self.failures, chance()));
    }

    /// Nothing waits any more, and the next failure counts as the first.
    pub fn start_over(&mut self) {
        self.failures = 0;
        self.wait = None;
    }
}

impl Session {
    /// The server is out of reach: what shows, and the next try.
    pub(super) fn lost(&mut self) {
        self.retries.failed();
        if !self.established {
            self.net = Net::Unreachable;
            self.launch = Some(true);
            return;
        }
        let attempt = match self.net {
            Net::Reconnecting { attempt } => attempt + 1,
            Net::Offline => SHOWN + 1,
            _ => 1,
        };
        self.net = if attempt > SHOWN || self.retries.network.is_none() {
            Net::Offline
        } else {
            Net::Reconnecting { attempt }
        };
    }

    /// Whether the server is out of reach and no try is on its way.
    fn waits(&self) -> bool {
        self.connection.is_none()
            && matches!(
                self.net,
                Net::Reconnecting { .. } | Net::Offline | Net::Unreachable
            )
    }

    /// Whether a try is on its way that nobody asked for by hand.
    fn tries(&self) -> bool {
        self.connection.is_some()
            && !self.net.online()
            && (self.established || self.launch.is_some())
    }

    /// Tries at once, the delays starting over.
    fn try_now(&mut self, hub: &Arc<Hub>) {
        self.retries.start_over();
        if self.established {
            self.net = Net::Reconnecting { attempt: 1 };
        }
        self.open(hub, !self.established);
    }

    /// Retry, from the bar or from the unreachable page.
    pub fn retry(&mut self, hub: &Arc<Hub>) {
        if !self.established {
            self.net = Net::Connecting;
        }
        self.try_now(hub);
    }

    /// Checks a session that may have died while the phone slept: the
    /// server must answer at once, else it reconnects. Its settings come
    /// back as `probe` once it answered. Out of reach, it is tried at once.
    pub fn probe(&mut self, hub: &Arc<Hub>) {
        if self.net.online() {
            self.send(Action::Ping);
            self.request("probe", "server.getSettings", serde_json::json!({}));
        } else if self.waits() {
            self.try_now(hub);
        }
    }

    /// The phone's default network is `network` now.
    fn network(&mut self, hub: &Arc<Hub>, network: Option<i64>) {
        if std::mem::replace(&mut self.retries.network, network) == network {
            return;
        }
        if network.is_none() {
            // An open socket is left alone: it may outlive a short loss.
            self.retries.wait = None;
            if self.waits() && self.established {
                self.net = Net::Offline;
            }
        } else if self.net.online() {
            // The socket may belong to the network before: it answers this,
            // or the session reconnects.
            self.send(Action::Ping);
        } else if self.waits() || self.tries() {
            self.try_now(hub);
        }
    }

    /// Whether the server is out of reach for want of a network.
    pub fn no_network(&self) -> bool {
        self.waits() && self.retries.network.is_none()
    }
}

#[uniffi::export]
impl Core {
    /// The phone's default network, by a number that changes when it does
    /// (`NetworkWatch.kt`): none when there is none, or when neither the
    /// screen nor the service needs one.
    pub fn set_network(&self, network: Option<i64>) {
        self.update(|app, hub| app.session.network(hub, network));
    }

    /// The milliseconds to wait before `try_again`, told once.
    pub fn take_retry_wait(&self) -> Option<u64> {
        let wait = self.hub.lock().session.retries.wait.take()?;
        Some(u64::try_from(wait.as_millis()).unwrap_or(u64::MAX))
    }

    /// The wait is over. A timer that something overtook finds nothing to do.
    pub fn try_again(&self) {
        self.update(|app, hub| {
            let session = &mut app.session;
            if session.waits() && session.retries.network.is_some() {
                session.open(hub, !session.established);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Instant;

    use serde_json::{Value, json};

    use super::super::fake_server::{core, online, silent};
    use super::*;

    const WIFI: Option<i64> = Some(100);
    const MOBILE: Option<i64> = Some(101);

    fn net(core: &Core) -> Net {
        core.shell().net
    }

    /// How many connections were opened so far.
    fn tries(core: &Core) -> u64 {
        core.hub.lock().session.generation
    }

    fn until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(10), "never {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_tries_slow_down_to_a_ceiling() {
        let ms = |failures, chance| delay(failures, chance).as_millis();
        // A live session just lost is tried almost at once.
        assert_eq!((ms(0, 0.0), ms(0, 1.0)), (125, 250));
        // Then the ceiling doubles, half of it left to chance.
        assert_eq!((ms(1, 0.0), ms(1, 1.0)), (1_000, 2_000));
        assert_eq!((ms(2, 0.0), ms(2, 1.0)), (2_000, 4_000));
        assert_eq!((ms(8, 0.0), ms(8, 1.0)), (128_000, 256_000));
        // Up to five minutes, however long the server stays away.
        for failures in [9, 10, 31, 32, 33, 64, u32::MAX] {
            assert_eq!(
                (ms(failures, 0.0), ms(failures, 1.0)),
                (150_000, 300_000),
                "{failures}"
            );
        }
        // Chance out of its range changes nothing.
        assert_eq!((ms(1, -1.0), ms(1, 9.0)), (1_000, 2_000));
        assert_eq!(ms(1, f64::NAN), 1_000);
    }

    #[test]
    fn a_lost_session_is_tried_again_for_as_long_as_it_takes() {
        let core = core();
        core.set_network(WIFI);
        online(&core).hangs_up(&core);
        assert_eq!(net(&core), Net::Reconnecting { attempt: 1 });
        let mut waits = Vec::new();
        for _ in 0..12 {
            let wait = core.take_retry_wait().expect("another try is planned");
            // Planned once: the app reads this after every change.
            assert_eq!(core.take_retry_wait(), None);
            waits.push(wait);
            let before = tries(&core);
            core.try_again();
            assert_eq!(tries(&core), before + 1);
        }
        assert!(
            waits[0] >= 1_000,
            "a session that lasted no time: {waits:?}"
        );
        assert!(waits[11] >= 150_000, "{waits:?}");
        // The first tries show; then the bar says the server is out of
        // reach, which stays true while the tries go on.
        assert_eq!(net(&core), Net::Offline);
        assert!(!core.shell().no_network);
    }

    #[test]
    fn the_first_tries_show_then_the_server_is_out_of_reach() {
        let core = core();
        core.set_network(WIFI);
        online(&core).hangs_up(&core);
        let mut seen = vec![net(&core)];
        for _ in 0..4 {
            core.try_again();
            seen.push(net(&core));
        }
        assert_eq!(
            seen,
            [
                Net::Reconnecting { attempt: 1 },
                Net::Reconnecting { attempt: 2 },
                Net::Reconnecting { attempt: 3 },
                Net::Offline,
                Net::Offline,
            ]
        );
        // Retry starts over, in sight.
        core.retry();
        assert_eq!(net(&core), Net::Reconnecting { attempt: 2 });
        assert!(core.take_retry_wait().unwrap() <= 2_000);
    }

    #[test]
    fn nothing_is_tried_without_a_network_and_its_return_tries_at_once() {
        let core = core();
        core.set_network(WIFI);
        let server = online(&core);
        // The network goes first: the socket may outlive a short loss.
        core.set_network(None);
        assert!(core.online());
        server.hangs_up(&core);
        assert_eq!(net(&core), Net::Offline);
        assert!(core.shell().no_network);
        assert_eq!(core.take_retry_wait(), None);
        // A timer left from before finds nothing to do.
        let before = tries(&core);
        core.try_again();
        assert_eq!(tries(&core), before);
        core.set_network(WIFI);
        assert_eq!(tries(&core), before + 1);
        assert!(!core.shell().no_network);
        assert!(core.take_retry_wait().unwrap() <= 2_000);
        // The same network told again is no news.
        core.set_network(WIFI);
        assert_eq!(tries(&core), before + 1);
        // Another one is, whatever the wait had grown to.
        for _ in 0..12 {
            core.try_again();
        }
        assert!(core.take_retry_wait().unwrap() >= 150_000);
        let before = tries(&core);
        core.set_network(MOBILE);
        assert_eq!(tries(&core), before + 1);
        assert!(core.take_retry_wait().unwrap() <= 2_000);
        // Lost while a try waits: the wait ends with it.
        core.set_network(None);
        assert_eq!(net(&core), Net::Offline);
        assert_eq!(core.take_retry_wait(), None);
        // Retry tries all the same: Android may be wrong.
        let before = tries(&core);
        core.retry();
        assert_eq!(tries(&core), before + 1);
        assert_eq!(net(&core), Net::Offline);
    }

    #[test]
    fn a_long_session_starts_the_delays_over_and_a_short_one_does_not() {
        for (lasted, longest) in [(STABLE, 250), (STABLE - BASE, 300_000)] {
            let core = core();
            core.set_network(WIFI);
            // As after a long absence.
            core.hub.lock().session.retries.failures = 20;
            let server = online(&core);
            core.hub.lock().session.retries.since = Instant::now().checked_sub(lasted);
            server.hangs_up(&core);
            let wait = core.take_retry_wait().unwrap();
            assert!(
                (longest / 2..=longest).contains(&wait),
                "{lasted:?}: {wait}"
            );
        }
    }

    #[test]
    fn coming_to_the_front_checks_the_open_socket() {
        let core = core();
        core.set_network(WIFI);
        let server = online(&core);
        let before = tries(&core);
        assert!(!server.pinged());
        core.probe();
        assert!(server.pinged());
        assert_eq!(tries(&core), before);
        assert!(core.online());
    }

    #[test]
    fn a_change_of_network_checks_the_open_socket() {
        let core = core();
        core.set_network(WIFI);
        let server = online(&core);
        assert!(!server.pinged());
        core.set_network(WIFI);
        assert!(!server.pinged());
        core.set_network(MOBILE);
        assert!(server.pinged());
        core.set_network(None);
        assert!(!server.pinged());
        core.set_network(MOBILE);
        assert!(server.pinged());
        assert!(core.online());
    }

    #[test]
    fn a_change_of_network_replaces_the_try_on_its_way() {
        // The old network's try would hold until its deadline.
        let (_server, address) = silent();
        let core = core();
        core.set_network(WIFI);
        core.connect(address.clone(), "token".into(), true);
        let before = tries(&core);
        core.set_network(MOBILE);
        assert_eq!(tries(&core), before + 1);
        // A connection asked for by hand answers for itself.
        core.connect(address, "token".into(), false);
        let before = tries(&core);
        core.set_network(WIFI);
        assert_eq!(tries(&core), before);
    }

    #[test]
    fn a_remembered_server_away_at_launch_is_tried_again() {
        let core = core();
        core.set_network(WIFI);
        core.connect("nowhere".into(), "token".into(), true);
        assert_eq!(net(&core), Net::Unreachable);
        let before = tries(&core);
        assert!(core.take_retry_wait().is_some());
        core.try_again();
        assert_eq!(tries(&core), before + 1);
        // The page stays: its button only spins for a person's try.
        assert_eq!(net(&core), Net::Unreachable);
        assert_eq!(core.shell().launch, Some(true));
        assert!(core.take_retry_wait().is_some());
        // An address typed by hand fails once, on its screen.
        core.connect("nowhere".into(), "token".into(), false);
        assert!(matches!(net(&core), Net::Disconnected { .. }));
        assert_eq!(core.take_retry_wait(), None);
    }

    #[test]
    fn coming_to_the_front_tries_at_once() {
        let core = core();
        core.set_network(WIFI);
        online(&core).hangs_up(&core);
        for _ in 0..12 {
            core.try_again();
        }
        let before = tries(&core);
        core.probe();
        assert_eq!(tries(&core), before + 1);
        assert!(core.take_retry_wait().unwrap() <= 2_000);
        // From the page of a server away at launch too.
        core.connect("nowhere".into(), "token".into(), true);
        let before = tries(&core);
        core.probe();
        assert_eq!(tries(&core), before + 1);
        // Never on the connection screen.
        core.disconnect();
        let before = tries(&core);
        core.probe();
        assert_eq!(tries(&core), before);
        assert_eq!(core.take_retry_wait(), None);
    }

    #[test]
    fn leaving_the_server_keeps_the_phones_network() {
        let core = core();
        core.set_network(WIFI);
        online(&core).hangs_up(&core);
        core.disconnect();
        core.connect("nowhere".into(), "token".into(), true);
        assert!(core.take_retry_wait().is_some());
    }

    #[test]
    fn a_refused_token_stops_the_tries_and_is_told() {
        // The server's own answer, so that the core's words for it stay the
        // ones read here.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        for lost in [false, true] {
            let core = core();
            core.set_network(WIFI);
            core.set_notifications(true);
            core.set_foreground(false);
            if lost {
                let server = online(&core);
                core.hub.lock().session.server = address.clone();
                server.hangs_up(&core);
                core.try_again();
            } else {
                core.connect(address.clone(), "token".into(), true);
            }
            until("refused", || matches!(net(&core), Net::Disconnected { .. }));
            let Net::Disconnected { error, refused } = net(&core) else {
                unreachable!()
            };
            assert!(refused);
            assert!(error.unwrap().contains("expired"), "lost: {lost}");
            // Nothing tries again, whatever the phone does.
            assert_eq!(core.take_retry_wait(), None);
            let before = tries(&core);
            core.try_again();
            core.set_network(MOBILE);
            core.probe();
            assert_eq!(tries(&core), before);
            let notices = core.take_notices();
            assert_eq!(notices.len(), 1, "{notices:?}");
            assert_eq!(notices[0].thread_id, None);
            assert!(notices[0].attention);
            assert!(!format!("{notices:?}").contains("token:"));
            assert!(core.take_notices().is_empty());
        }
        // On screen, the connection page says it alone; and nothing does away
        // from it when the owner turned the notifications off.
        for (foreground, notifications) in [(true, true), (false, false)] {
            let core = core();
            core.set_network(WIFI);
            core.set_notifications(notifications);
            core.set_foreground(foreground);
            core.connect(address.clone(), "token".into(), true);
            until("refused", || matches!(net(&core), Net::Disconnected { .. }));
            assert_eq!(core.take_notices(), [], "on screen: {foreground}");
        }
    }

    /// A listed thread whose only run ended at `ended`, else still runs.
    fn thread(id: &str, created: &str, ended: Option<&str>) -> Value {
        json!({"id": id, "projectId": "p", "title": id, "createdAt": created,
            "updatedAt": ended.unwrap_or(created), "lineage": {},
            "status": if ended.is_some() { "completed" } else { "running" },
            "latestRunId": format!("run-{id}"), "latestRunCompletedAt": ended})
    }

    #[test]
    fn what_ended_while_offline_is_told_once_at_the_return() {
        let core = core();
        core.set_network(WIFI);
        core.set_notifications(true);
        let server = online(&core);
        let old = "2026-01-01T00:00:00.000Z";
        server.lists(
            &core,
            json!([
                thread("running", old, None),
                thread("ended", old, Some(old)),
            ]),
        );
        core.set_foreground(false);
        server.hangs_up(&core);
        let noon = "2026-01-01T12:00:00.000Z";
        let after = json!([
            thread("running", old, Some("2026-01-02T00:00:00.000Z")),
            thread("ended", old, Some(old)),
            // Started on the computer, or by a schedule, and done before the
            // phone ever saw it.
            thread("new", noon, Some("2026-01-01T13:00:00.000Z")),
            thread("still running", noon, None),
            // Older than the last list: unarchived meanwhile.
            thread("unarchived", "2025-12-01T00:00:00.000Z", Some(old)),
        ]);
        let titles = |core: &Core| -> Vec<String> {
            let mut threads: Vec<String> = core
                .take_notices()
                .into_iter()
                .map(|notice| {
                    assert_eq!(notice.title, "Thread completed");
                    notice.body
                })
                .collect();
            threads.sort();
            threads
        };
        let server = online(&core);
        server.lists(&core, after.clone());
        assert_eq!(titles(&core), ["new", "running"]);
        // Listed again, or after another loss: nothing twice.
        server.lists(&core, after.clone());
        server.hangs_up(&core);
        let server = online(&core);
        server.lists(&core, after);
        assert_eq!(titles(&core), [""; 0]);
    }

    #[test]
    fn the_first_list_of_a_server_is_no_news() {
        let core = core();
        core.set_network(WIFI);
        core.set_notifications(true);
        core.set_foreground(false);
        // A launch that failed first, as when the service starts alone.
        core.connect("nowhere".into(), "token".into(), true);
        let server = online(&core);
        let old = "2026-01-01T00:00:00.000Z";
        server.lists(&core, json!([thread("ended", old, Some(old))]));
        assert!(core.take_notices().is_empty());
    }

    #[test]
    fn a_drop_while_sending_gives_back_and_tries_again() {
        let core = core();
        core.set_network(WIFI);
        let server = online(&core);
        core.update(|app, _| {
            let command = pluto_core::commands::message_dispatch("t", "hi", &json!({}), "auto");
            assert!(app.session.send_message(command, "t".into(), "hi".into()));
            app.session
                .request("asked", "server.getSettings", json!({}));
        });
        server.hangs_up(&core);
        let app = core.hub.lock();
        assert_eq!(app.session.unsent["t"], ["hi"]);
        assert!(app.session.replies["asked"].is_err());
        drop(app);
        assert!(core.take_retry_wait().is_some());
    }

    #[test]
    fn a_connection_replaced_while_sending_gives_back_too() {
        // The app opens again on the process its service kept, and connects
        // to the remembered server: the connection that was open ends without
        // a word.
        let (_server, address) = silent();
        let core = core();
        core.set_network(WIFI);
        let _online = online(&core);
        core.update(|app, _| {
            let command = pluto_core::commands::message_dispatch("t", "hi", &json!({}), "auto");
            assert!(app.session.send_message(command, "t".into(), "hi".into()));
            app.session
                .request("asked", "server.getSettings", json!({}));
        });
        core.connect(address, "token".into(), true);
        let app = core.hub.lock();
        assert_eq!(app.session.unsent["t"], ["hi"]);
        assert!(!app.session.waiting("asked"));
        assert!(app.session.replies["asked"].is_err());
        // Nothing failed: the try that replaces it is on its way.
        assert_eq!(app.session.net, Net::Connecting);
        assert_eq!(app.session.retries.wait, None);
    }

    #[test]
    fn a_connection_replaced_tells_what_it_missed() {
        let (_server, address) = silent();
        let core = core();
        core.set_notifications(true);
        let old = "2026-01-01T00:00:00.000Z";
        online(&core).lists(&core, json!([thread("old", old, Some(old))]));
        core.connect(address, "token".into(), true);
        core.set_foreground(false);
        let list = json!([
            thread("old", old, Some(old)),
            thread(
                "new",
                "2026-01-01T12:00:00.000Z",
                Some("2026-01-01T13:00:00.000Z")
            ),
        ]);
        online(&core).lists(&core, list);
        let notices = core.take_notices();
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert_eq!(notices[0].thread_id.as_deref(), Some("new"));
    }
}
