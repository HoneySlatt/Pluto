//! Thread notifications on the phone (`ThreadNotificationCoordinator.tsx`,
//! through `pluto_core::notifications`): while Pluto is in the background
//! and the setting is on, a thread that finishes, fails, or needs input or
//! approval waits here until the app's service posts it. In the foreground
//! the screens show it already.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pluto_core::model::Thread;
use pluto_core::notifications::{Heard, Scanner, Status, status};
use serde_json::{Value, json};

use crate::Core;
use crate::store::Store;

/// The phone setting that turns them on.
pub const PREF: &str = "threadNotifications";

/// A notification to post.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ThreadNotice {
    /// The thread it opens; none when it is about the connection.
    pub thread_id: Option<String>,
    /// "Thread completed", "Input needed"…
    pub title: String,
    /// The thread's title, or what to do about the connection.
    pub body: String,
    /// The thread waits on the user (input, approval), rather than done.
    pub attention: bool,
}

/// How long a request must have been on screen, in its open thread, for its owner to have seen it.
const SEEN: Duration = Duration::from_secs(10);

/// The file that says what was told, for when Android stops the app and starts it again.
const FILE: &str = "notices.json";

/// What the file holds.
#[derive(Clone, Debug, PartialEq)]
struct Told {
    /// The server it is about (`environmentId`).
    server: Option<String>,
    heard: Heard,
}

impl Told {
    fn text(&self) -> String {
        json!({"version": 1, "server": self.server, "heard": self.heard}).to_string()
    }

    /// None for a file that is empty, damaged or of another version.
    fn read(text: &str) -> Option<Self> {
        let mut file: Value = serde_json::from_str(text).ok()?;
        (file["version"] == 1).then_some(())?;
        Some(Self {
            server: file["server"].as_str().map(str::to_owned),
            heard: serde_json::from_value(file["heard"].take()).ok()?,
        })
    }
}

/// A request that came while the app was on screen.
struct Asked {
    notice: ThreadNotice,
    at: Instant,
    /// Its thread was open since.
    opened: bool,
}

pub struct Notices {
    scanner: Scanner,
    waiting: Vec<ThreadNotice>,
    /// The app is on screen. It says so when it is; Android may run its service alone.
    foreground: bool,
    /// What was told before the connection was lost, or the app stopped, until the next whole
    /// list says what happened since.
    since: Option<Told>,
    store: Store,
    /// What the file holds.
    saved: Option<Told>,
    asked: Vec<Asked>,
}

impl Notices {
    /// `dir`: the app's private folder, none to keep nothing.
    pub fn load(dir: Option<&Path>) -> Self {
        let store = Store::new(dir, FILE, "What was notified");
        let saved = store.read().and_then(|text| Told::read(&text));
        Self {
            scanner: Scanner::with_asides(),
            waiting: Vec::new(),
            foreground: false,
            since: saved.clone(),
            store,
            saved,
            asked: Vec::new(),
        }
    }

    pub fn report_to(&mut self, hub: &Arc<crate::Hub>) {
        self.store.report_to(hub);
    }

    /// Keeps up with `threads`, the list of `server`, `whole` or the one its
    /// changes made; their events wait for the service when the setting is
    /// `on` and the app is away.
    pub fn scan(&mut self, threads: &[Arc<Thread>], server: Option<&str>, on: bool, whole: bool) {
        let since = if whole { self.since.take() } else { None };
        let events = match since {
            Some(told) if told.server.as_deref() == server => {
                self.scanner.scan_since(threads, &told.heard)
            }
            _ => self.scanner.scan(threads),
        };
        if !on {
            return;
        }
        self.keep(server);
        // A request answered is no longer to be told.
        self.asked.retain(|asked| {
            threads
                .iter()
                .any(|t| asked.notice.thread_id.as_ref() == Some(&t.id) && waits(t))
        });
        for event in events {
            let notice = ThreadNotice {
                attention: !event.completion && event.title != "Thread failed",
                thread_id: Some(event.thread_id),
                title: event.title.to_owned(),
                body: event.body,
            };
            if !self.foreground {
                self.waiting.push(notice);
            } else if notice.attention {
                self.asked.push(Asked {
                    notice,
                    at: Instant::now(),
                    opened: false,
                });
            }
        }
    }

    /// Writes what was told, when it changed.
    fn keep(&mut self, server: Option<&str>) {
        let told = Told {
            server: server.map(str::to_owned),
            heard: self.scanner.heard(),
        };
        if self.saved.as_ref() != Some(&told) {
            self.store.write(told.text());
            self.saved = Some(told);
        }
    }

    /// Nothing is told of what happens from here on: another server, or the setting turned off.
    pub fn forget(&mut self) {
        self.scanner = Scanner::with_asides();
        self.since = None;
        self.waiting.clear();
        self.asked.clear();
        if self.saved.take().is_some() {
            self.store.write(String::new());
        }
    }

    /// The connection ended: the next whole list tells what was missed.
    pub fn lost(&mut self) {
        // Lost again before that list came: what was told is still what it was.
        if self.since.is_none() {
            self.since = self.saved.clone();
        }
    }

    /// The thread `id` is on screen.
    fn opened(&mut self, id: &str) {
        for asked in &mut self.asked {
            asked.opened |= asked.notice.thread_id.as_deref() == Some(id);
        }
    }

    /// The app came on screen, or left it at `now`: a request that came meanwhile and that its
    /// owner has not seen, or barely, is told then.
    fn show(&mut self, foreground: bool, now: Instant) {
        self.foreground = foreground;
        if foreground {
            self.waiting.clear();
            return;
        }
        let asked = std::mem::take(&mut self.asked).into_iter();
        self.waiting.extend(
            asked
                .filter(|asked| !asked.opened || now.duration_since(asked.at) < SEEN)
                .map(|asked| asked.notice),
        );
    }

    /// The server refused the token: without a new one, nothing else comes.
    pub fn signed_out(&mut self, on: bool) {
        if on && !self.foreground {
            self.waiting.push(ThreadNotice {
                thread_id: None,
                title: "Pluto was signed out".into(),
                body: "The server refused its token. Open Pluto to paste a new one.".into(),
                attention: true,
            });
        }
    }
}

/// Whether `thread` waits on the user.
fn waits(thread: &Thread) -> bool {
    matches!(
        status(thread),
        Status::Approval | Status::Input | Status::Limited
    )
}

#[uniffi::export]
impl Core {
    /// The notifications waiting to be posted, once.
    pub fn take_notices(&self) -> Vec<ThreadNotice> {
        std::mem::take(&mut self.hub.lock().session.notices.waiting)
    }

    /// The app went to the background or came back.
    pub fn set_foreground(&self, foreground: bool) {
        // Told as a change: what waits is posted then.
        self.update(|app, _| app.session.notices.show(foreground, Instant::now()));
    }

    /// The thread `id` is open on screen.
    pub fn thread_shown(&self, id: String) {
        self.hub.lock().session.notices.opened(&id);
    }

    pub fn notifications_enabled(&self) -> bool {
        self.read(|app| app.session.prefs.flag(PREF))
    }

    pub fn set_notifications(&self, on: bool) {
        self.update(|app, _| {
            app.session.prefs.set(PREF, json!(on));
            let session = &mut app.session;
            if !on {
                session.notices.forget();
            } else if session.listed {
                // What came before is no news, should the app stop now.
                session.notices.keep(session.link.environment());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pluto_core::model::RunSummary;

    const HERE: Option<&str> = Some("here");

    fn thread(status: &str, completed_at: Option<&str>) -> Arc<Thread> {
        Arc::new(Thread {
            id: "a".into(),
            title: "Fix the build".into(),
            latest_run: Some(RunSummary {
                run_id: "r1".into(),
                status: status.into(),
                completed_at: completed_at.map(Into::into),
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    fn asks() -> Arc<Thread> {
        let mut thread = (*thread("waiting", None)).clone();
        thread.has_pending_user_input = true;
        Arc::new(thread)
    }

    fn titles(notices: &Notices) -> Vec<&str> {
        notices.waiting.iter().map(|n| n.title.as_str()).collect()
    }

    /// Inventory 1.7: listed among the others, a side chat and a workflow's step are heard as they
    /// are, those that began and ended while the phone was offline included.
    #[test]
    fn a_side_chat_and_a_workflows_step_say_when_they_finish() {
        let aside = |id: &str, field: &str, status: &str| {
            let raw = json!({"id": id, "title": id, "status": status,
                "createdAt": "2026-10-29T10:00:00.000Z", "latestRunId": "r",
                "latestRunCompletedAt": "2026-10-29T10:05:00.000Z",
                "lineage": {"parentThreadId": "a", "rootThreadId": "a",
                    "relationshipToParent": "fork", field: true}});
            Arc::new(Thread::from_shell(&raw).expect("a shell thread"))
        };
        let asides = |status: &str| {
            [("side", "sideChat"), ("step", "workflowStep")]
                .map(|(id, field)| aside(id, field, status))
        };
        for offline in [false, true] {
            let mut notices = Notices::load(None);
            if offline {
                notices.scan(&[thread("completed", None)], HERE, true, true);
                notices.lost();
            } else {
                notices.scan(&asides("running"), HERE, true, true);
            }
            notices.scan(&asides("completed"), HERE, true, true);
            let said: Vec<_> = notices.waiting.iter().map(|n| n.body.as_str()).collect();
            assert_eq!(said, ["side", "step"], "offline: {offline}");
            assert!(notices.waiting.iter().all(|n| !n.attention));
        }
    }

    #[test]
    fn only_the_background_with_the_setting_on_keeps_events() {
        let mut notices = Notices::load(None);
        notices.show(true, Instant::now());
        notices.scan(&[thread("running", None)], HERE, true, false);
        // On screen, the finished run sets no notice.
        let done = thread("completed", Some("2026-10-29T10:00:00.000Z"));
        notices.scan(&[done], HERE, true, false);
        assert!(notices.waiting.is_empty());
        notices.show(false, Instant::now());
        notices.scan(&[thread("running", None)], HERE, true, false);
        let done = thread("completed", Some("2026-10-29T10:05:00.000Z"));
        notices.scan(&[done], HERE, true, false);
        assert_eq!(
            notices.waiting,
            [ThreadNotice {
                thread_id: Some("a".into()),
                title: "Thread completed".into(),
                body: "Fix the build".into(),
                attention: false,
            }]
        );
        notices.show(true, Instant::now());
        notices.show(false, Instant::now());
        notices.scan(&[asks()], HERE, false, false);
        assert!(notices.waiting.is_empty(), "the setting is off");
    }

    /// Android stops the app while an agent asks, and starts its service again: the request is
    /// told, once, and only about the same server.
    #[test]
    fn a_request_made_while_the_app_was_stopped_is_told_when_it_starts_again() {
        let dir = std::env::temp_dir().join(format!("pluto-notices-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // Waits for the file to tell of so many requests, or to be emptied: it is written beside.
        let written = |requests: Option<usize>| {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let text = std::fs::read_to_string(dir.join(FILE)).unwrap_or_default();
                let told = Told::read(&text);
                if told.map(|t| t.heard.attention.len()) == requests {
                    return;
                }
                assert!(Instant::now() < deadline, "not written: {text:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let mut before = Notices::load(Some(&dir));
        before.scan(&[thread("running", None)], HERE, true, true);
        assert!(before.waiting.is_empty(), "the first list is no news");
        written(Some(0));

        let mut elsewhere = Notices::load(Some(&dir));
        elsewhere.store = Store::new(None, FILE, "");
        elsewhere.scan(&[asks()], Some("there"), true, true);
        assert!(elsewhere.waiting.is_empty(), "another server's list");

        let mut again = Notices::load(Some(&dir));
        // The first try does not reach the server.
        again.lost();
        again.scan(&[asks()], HERE, true, true);
        assert_eq!(titles(&again), ["Input needed"]);
        written(Some(1));

        let mut third = Notices::load(Some(&dir));
        third.scan(&[asks()], HERE, true, true);
        assert!(third.waiting.is_empty(), "told already");
        third.forget();
        assert_eq!(third.saved, None);
        written(None);

        for broken in ["", "{", "[]", r#"{"version":2,"heard":{}}"#] {
            std::fs::write(dir.join(FILE), broken).unwrap();
            let mut notices = Notices::load(Some(&dir));
            notices.store = Store::new(None, FILE, "");
            notices.scan(&[asks()], HERE, true, true);
            assert!(notices.waiting.is_empty(), "{broken:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A request that came on screen is told when the app leaves, unless its thread was open long
    /// enough to be read, or it was answered.
    #[test]
    fn a_request_barely_seen_is_told_when_the_app_leaves() {
        let later = |seconds| Instant::now() + Duration::from_secs(seconds);
        for (opened, seconds, answered, told) in [
            (true, 2, false, true),
            (true, 60, false, false),
            (false, 60, false, true),
            (false, 60, true, false),
        ] {
            let mut notices = Notices::load(None);
            notices.show(true, Instant::now());
            notices.scan(&[thread("running", None)], HERE, true, true);
            notices.scan(&[asks()], HERE, true, false);
            assert!(notices.waiting.is_empty());
            if opened {
                notices.opened("a");
            }
            if answered {
                notices.scan(&[thread("running", None)], HERE, true, false);
            }
            notices.show(false, later(seconds));
            assert_eq!(
                notices.waiting.len(),
                usize::from(told),
                "{opened} {seconds}"
            );
            // Once.
            notices.show(true, Instant::now());
            notices.show(false, later(0));
            assert!(notices.waiting.is_empty());
        }
    }
}
