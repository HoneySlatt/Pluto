//! Thread notifications on the phone (`ThreadNotificationCoordinator.tsx`,
//! through `pluto_core::notifications`): while Pluto is in the background
//! and the setting is on, a thread that finishes, fails, or needs input or
//! approval waits here until the app's service posts it. In the foreground
//! the screens show it already.

use std::sync::Arc;

use pluto_core::model::Thread;
use pluto_core::notifications::{Event, Scanner};

use crate::Core;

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

pub struct Notices {
    scanner: Scanner,
    waiting: Vec<ThreadNotice>,
    /// The app is on screen.
    foreground: bool,
    /// When the newest thread seen so far was created, as the server writes
    /// it: its times sort as text. Empty before the first list.
    newest: String,
    /// The connection was lost since the last whole list.
    lost: bool,
}

impl Default for Notices {
    fn default() -> Self {
        Self {
            scanner: Scanner::with_asides(),
            waiting: Vec::new(),
            foreground: true,
            newest: String::new(),
            lost: false,
        }
    }
}

impl Notices {
    /// Keeps up with `threads`, the server's `whole` list or the one its
    /// changes made; their events wait for the service when the setting is
    /// `on` and the app is away.
    pub fn scan(&mut self, threads: &[Arc<Thread>], on: bool, whole: bool) {
        let mut events = self.scanner.scan(threads);
        if whole && std::mem::take(&mut self.lost) {
            events.extend(self.born_since(threads));
        }
        if let Some(newest) = threads.iter().map(|t| &t.created_at).max()
            && *newest > self.newest
        {
            self.newest.clone_from(newest);
        }
        if !on || self.foreground {
            return;
        }
        self.waiting
            .extend(events.into_iter().map(|event| ThreadNotice {
                attention: !event.completion && event.title != "Thread failed",
                thread_id: Some(event.thread_id),
                title: event.title.to_owned(),
                body: event.body,
            }));
    }

    /// What the threads created while the phone was offline did since. The
    /// scanner alone takes a thread it never saw as old news; these are
    /// shown to one as they were born, then as they are.
    fn born_since(&self, threads: &[Arc<Thread>]) -> Vec<Event> {
        if self.newest.is_empty() {
            return Vec::new();
        }
        let born: Vec<Arc<Thread>> = threads
            .iter()
            .filter(|thread| thread.created_at > self.newest)
            .cloned()
            .collect();
        let blank: Vec<Arc<Thread>> = born
            .iter()
            .map(|thread| {
                Arc::new(Thread {
                    id: thread.id.clone(),
                    ..Default::default()
                })
            })
            .collect();
        let mut scanner = Scanner::with_asides();
        scanner.scan(&blank);
        scanner.scan(&born)
    }

    /// The connection ended: the next whole list tells what was missed.
    pub fn lost(&mut self) {
        self.lost = true;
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

#[uniffi::export]
impl Core {
    /// The notifications waiting to be posted, once.
    pub fn take_notices(&self) -> Vec<ThreadNotice> {
        std::mem::take(&mut self.hub.lock().session.notices.waiting)
    }

    /// The app went to the background or came back.
    pub fn set_foreground(&self, foreground: bool) {
        let mut app = self.hub.lock();
        app.session.notices.foreground = foreground;
        if foreground {
            app.session.notices.waiting.clear();
        }
    }

    pub fn notifications_enabled(&self) -> bool {
        self.read(|app| app.session.prefs.flag(PREF))
    }

    pub fn set_notifications(&self, on: bool) {
        self.update(|app, _| app.session.prefs.set(PREF, serde_json::json!(on)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pluto_core::model::RunSummary;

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

    /// Inventory 1.7: listed among the others, a side chat and a workflow's step are heard as they
    /// are, those that began and ended while the phone was offline included.
    #[test]
    fn a_side_chat_and_a_workflows_step_say_when_they_finish() {
        let aside = |id: &str, field: &str, status: &str| {
            let raw = serde_json::json!({"id": id, "title": id, "status": status,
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
            let mut notices = Notices {
                foreground: false,
                ..Default::default()
            };
            if offline {
                let mut before = (*thread("completed", None)).clone();
                before.created_at = "2026-10-28T10:00:00.000Z".into();
                notices.scan(&[Arc::new(before)], true, true);
                notices.lost();
            } else {
                notices.scan(&asides("running"), true, true);
            }
            notices.scan(&asides("completed"), true, true);
            let said: Vec<_> = notices.waiting.iter().map(|n| n.body.as_str()).collect();
            assert_eq!(said, ["side", "step"], "offline: {offline}");
            assert!(notices.waiting.iter().all(|n| !n.attention));
        }
    }

    #[test]
    fn only_the_background_with_the_setting_on_keeps_events() {
        let mut notices = Notices::default();
        notices.scan(&[thread("running", None)], true, false);
        // On screen, the finished run sets no notice.
        notices.scan(
            &[thread("completed", Some("2026-10-29T10:00:00.000Z"))],
            true,
            false,
        );
        assert!(notices.waiting.is_empty());
        notices.foreground = false;
        notices.scan(&[thread("running", None)], true, false);
        notices.scan(
            &[thread("completed", Some("2026-10-29T10:05:00.000Z"))],
            true,
            false,
        );
        assert_eq!(
            notices.waiting,
            [ThreadNotice {
                thread_id: Some("a".into()),
                title: "Thread completed".into(),
                body: "Fix the build".into(),
                attention: false,
            }]
        );
    }
}
