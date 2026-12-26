//! Thread notifications (`ThreadNotificationCoordinator.tsx`,
//! `threadNotifications.ts`): when a thread finishes, fails, or needs input
//! or approval, a system notification, or a toast while Pluto has focus and
//! in-app notifications are on. Pluto, after Claude Code: a system
//! notification also comes while Pluto has focus on another thread, not only
//! while it is in the background. They go through `notify-send` (libnotify),
//! and clicking one opens its thread.
//!
//! The sounds are the desktop's: the notification names one of its sound theme, and its server
//! plays it, once, or keeps quiet in "do not disturb". A player started by Pluto could not know of
//! that. So a sound always has a notification to carry it: a passing one where T3 only plays (a
//! toast, "Sound only"), and none for the thread on screen.
//!
//! An end that waits a little before it is told (`Scanner::released`) asks for one frame, when its
//! time is over. A connection lost meanwhile changes nothing to it, and Pluto that closes tells it.
//!
//! Not ported: the dock badge, and closing the notifications when the window gets focus.

use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use eframe::egui;

use pluto_core::notifications::{Event, Scanner};

use crate::app::App;
use crate::ui::toasts;

/// The icon the notifications show: Pluto's logo, written once to the cache.
const ICON: &[u8] = include_bytes!("../../../assets/logo/pluto.png");

/// The two sounds, by their names in the freedesktop sound naming specification: a thread that
/// finished, and one that needs the user (`notification-completion`, `notification-input`).
const COMPLETION_SOUND: &str = "complete";
const INPUT_SOUND: &str = "window-attention";

/// How long a sound is taken to last, in seconds: the same one is not asked again meanwhile, so
/// threads that finish together are heard once. T3's last 0.6 and 0.7.
const SOUND_LENGTH: f64 = 1.0;

/// How long a notification that only carries its sound stays, in milliseconds.
const PASSING: u32 = 2000;

/// How the desktop is asked to tell an event.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Alert {
    /// The notification is there to be read, and the desktop may keep it in its list. Otherwise it
    /// only carries the sound, and passes.
    lasting: bool,
    sound: Option<&'static str>,
}

/// What the desktop is asked in `mode` (`notificationMode`), if anything: `toast` tells that Pluto
/// shows the event itself, `sound` is the one to play unless the same is being played. An unknown
/// mode asks nothing.
fn alert(mode: Option<&str>, toast: bool, sound: Option<&'static str>) -> Option<Alert> {
    let (shown, heard) = match mode {
        Some("notifications") => (true, false),
        Some("sound") => (false, true),
        Some("notifications-and-sound") => (true, true),
        _ => (false, false),
    };
    let alert = Alert {
        lasting: shown && !toast,
        sound: sound.filter(|_| heard),
    };
    (alert.lasting || alert.sound.is_some()).then_some(alert)
}

pub(crate) struct ThreadNotifications {
    scanner: Scanner,
    /// The stamp of the thread list last scanned; `None` before the first scan.
    scanned: Option<u64>,
    /// When each sound was last asked, on egui's clock.
    played: HashMap<&'static str, f64>,
    /// Threads whose notification was clicked.
    opened: (mpsc::Sender<String>, mpsc::Receiver<String>),
}

impl Default for ThreadNotifications {
    fn default() -> Self {
        Self {
            scanner: Scanner::default(),
            scanned: None,
            played: HashMap::new(),
            opened: mpsc::channel(),
        }
    }
}

/// What `notify-send` is started with for `event`. It runs until a `clickable` notification is
/// clicked or closed, and ends at once after another.
fn notification_arguments(
    event: &Event,
    alert: Alert,
    icon: Option<&Path>,
    clickable: bool,
) -> Vec<String> {
    let mut arguments = vec!["--app-name=Pluto".to_owned()];
    if clickable {
        arguments.push("--action=default=Open thread".to_owned());
    }
    arguments.push(match alert.sound {
        Some(sound) => format!("--hint=string:sound-name:{sound}"),
        // Else the server may play its own for any notification.
        None => "--hint=boolean:suppress-sound:true".to_owned(),
    });
    if !alert.lasting {
        arguments.extend(["--transient".to_owned(), format!("--expire-time={PASSING}")]);
    }
    if let Some(icon) = icon {
        arguments.push(format!("--icon={}", icon.display()));
    }
    arguments.extend([
        "--".to_owned(),
        event.title.to_owned(),
        notification_body(&event.body),
    ]);
    arguments
}

fn notify_send(event: &Event, alert: Alert, clickable: bool) -> Command {
    let icon = icon_path();
    let mut command = Command::new("notify-send");
    command
        .args(notification_arguments(
            event,
            alert,
            icon.as_deref(),
            clickable,
        ))
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// Tells `event` through a system notification; a click sends its thread to `opened`. The program
/// waits for that click, on a thread of its own.
fn notify_desktop(event: Event, alert: Alert, opened: mpsc::Sender<String>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let Ok(output) = notify_send(&event, alert, true).output() else {
            return;
        };
        if String::from_utf8_lossy(&output.stdout).trim() == "default" {
            let _ = opened.send(event.thread_id);
            ctx.request_repaint();
        }
    });
}

/// The notification's body: a thread's title, from the server, escaped, since notification
/// servers read the body as markup (the Desktop Notifications specification's `body-markup`).
fn notification_body(title: &str) -> String {
    title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Pluto's logo in the cache directory, written on first use. Its name
/// changed with the logo: the T3 mark's `notification-icon.svg` is left
/// behind, unread.
fn icon_path() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".cache"))
        })?
        .join("pluto");
    let path = dir.join("notification-icon.png");
    if !path.exists() {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&path, ICON).ok()?;
    }
    Some(path)
}

impl App {
    /// Notifies the thread events since the last frame, and opens the
    /// threads whose notification was clicked.
    pub(crate) fn thread_notifications(&mut self, ctx: &egui::Context) {
        while let Ok(thread_id) = self.thread_notifications.opened.1.try_recv() {
            self.settings_page = None;
            self.select_thread(Some(thread_id));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        for (event, alert) in self.thread_alerts(ctx) {
            let opened = self.thread_notifications.opened.0.clone();
            notify_desktop(event, alert, opened, ctx.clone());
        }
    }

    /// Pluto closes: what waits is told now, and nobody is left to open its thread.
    pub(crate) fn last_thread_notifications(&mut self) {
        for (event, alert) in self.last_thread_alerts() {
            // Without the desktop's program, there is nowhere left to say it.
            let _ = notify_send(&event, alert, false).spawn();
        }
    }

    fn last_thread_alerts(&mut self) -> Vec<(Event, Alert)> {
        let scanner = &mut self.thread_notifications.scanner;
        let (events, _) = scanner.released(Duration::MAX);
        let ctx = self.egui_ctx.as_ref();
        let now = ctx.map_or(0.0, |ctx| ctx.input(|i| i.time));
        // The window is gone: a toast would not be seen, nor is any thread in sight.
        self.tell_events(events, false, now)
    }

    /// Shows a toast for the events since the last call that Pluto tells itself, and gives those
    /// the desktop is to tell.
    fn thread_alerts(&mut self, ctx: &egui::Context) -> Vec<(Event, Alert)> {
        let (focused, now) = ctx.input(|i| (i.viewport().focused.unwrap_or(true), i.time));
        let list = self.state.threads.stamp();
        let seen = &mut self.thread_notifications;
        let mut events = Vec::new();
        if seen.scanned.replace(list) != Some(list) {
            // The scan sees every thread: one whose tag is shown again tells what it does from then
            // on, not what it did meanwhile.
            events = seen.scanner.scan(&self.state.threads);
        }
        let clock = Duration::try_from_secs_f64(now).unwrap_or_default();
        let (ended, wait) = seen.scanner.released(clock);
        events.extend(ended);
        if let Some(wait) = wait {
            // The frame that tells the next one, and not one before it: egui wakes one early.
            let early = Duration::from_secs_f32(ctx.input(|i| i.predicted_dt));
            ctx.request_repaint_after(wait + early);
        }
        self.tell_events(events, focused, now)
    }

    /// Shows a toast for those of `events` that Pluto tells itself, `focused` or not, at `now` on
    /// egui's clock, and gives those the desktop is to tell.
    fn tell_events(
        &mut self,
        mut events: Vec<Event>,
        focused: bool,
        now: f64,
    ) -> Vec<(Event, Alert)> {
        let mut alerts = Vec::new();
        if events.is_empty() {
            return alerts;
        }
        let hidden = self.tag_hidden_threads();
        let listed = self.scoped_project().map(|project| project.id.as_str());
        let threads = &self.state.threads;
        events.retain(|event| {
            let thread = threads.iter().find(|thread| thread.id == event.thread_id);
            let silent = thread.is_some_and(|thread| {
                // The chats have a list of their own, which the filter does not change.
                let left_out = listed.is_some_and(|project| thread.project_id != project)
                    && !self.is_chat_thread(thread);
                left_out || event.completion && crate::snooze::finishes_asleep(thread, self.now)
            });
            !silent && !hidden.contains(event.thread_id.as_str())
        });
        let mode = self.client_setting("notificationMode");
        let in_app = self.client_setting("inAppNotificationsEnabled") == true;
        // Only the main view's: one beside it still says that it ended, as in T3.
        let [in_sight, _] = self.threads_in_sight();
        for event in events {
            let viewing = in_sight.as_ref().is_some_and(|t| t.id == event.thread_id);
            if focused && viewing {
                continue;
            }
            let toast = in_app && focused;
            let sound = if event.completion {
                COMPLETION_SOUND
            } else {
                INPUT_SOUND
            };
            let played = &mut self.thread_notifications.played;
            let playing = (played.get(sound)).is_some_and(|at| now < at + SOUND_LENGTH);
            let alert = alert(mode.as_str(), toast, (!playing).then_some(sound));
            if alert.is_some_and(|alert| alert.sound.is_some()) {
                played.insert(sound, now);
            }
            if toast {
                let kind = if event.completion {
                    toasts::Kind::Success
                } else if event.title == "Thread failed" {
                    toasts::Kind::Error
                } else {
                    toasts::Kind::Info
                };
                let mut toast =
                    toasts::Toast::new(kind, event.title).description(event.body.clone());
                toast.action = Some((
                    "Open thread".into(),
                    toasts::Action::OpenThread(event.thread_id.clone()),
                ));
                self.toasts.add(toast);
            }
            alerts.extend(alert.map(|alert| (event, alert)));
        }
        alerts
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use eframe::egui::{RawInput, ViewportId};
    use serde_json::{Value, json};

    use super::*;

    /// A client told of `rows`, threads that run, on a server that is not there. Its frames are
    /// never drawn, which would start `notify-send`: [`Client::told`] only asks what it would be.
    struct Client {
        harness: egui_kittest::Harness<'static, App>,
        /// The window that asks: `harness` draws none.
        ctx: egui::Context,
        rows: Vec<Value>,
        sequence: u32,
        /// How long after the last frame the next one is due, if it is.
        next_frame: Option<Duration>,
    }

    impl Client {
        fn new(mode: Value, in_app: bool, threads: &[&str]) -> Self {
            let mut client = Self {
                harness: crate::app::offline_harness(),
                ctx: egui::Context::default(),
                rows: threads.iter().map(|id| thread(id)).collect(),
                sequence: 0,
                next_frame: None,
            };
            let app = client.harness.state_mut();
            app.client_settings["notificationMode"] = mode;
            app.client_settings["inAppNotificationsEnabled"] = json!(in_app);
            assert_eq!(client.told(true, 0.0), [], "a first look tells nothing");
            // A new window draws a few frames by itself.
            for _ in 0..3 {
                client.frame(true, 0.0);
            }
            client
        }

        /// The thread's run ends at `minute`, or fails, or the agent asks something.
        fn becomes(&mut self, id: &str, change: &Value) {
            let row = self.rows.iter_mut().find(|row| row["id"] == id);
            let row = row.expect("the thread").as_object_mut().unwrap();
            row.extend(change.as_object().unwrap().clone());
        }

        fn finishes(&mut self, id: &str, minute: u32) {
            let at = format!("2026-12-01T10:{minute:02}:00Z");
            self.becomes(
                id,
                &json!({"status": "completed", "latestRunCompletedAt": at}),
            );
        }

        /// What the desktop is asked at `time`, in seconds: each event's thread, and how.
        fn told(&mut self, focused: bool, time: f64) -> Vec<(String, Alert)> {
            self.sequence += 1;
            let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": self.sequence,
                "projects": [{"id": "p", "title": "App", "workspaceRoot": "/srv/app"},
                    {"id": "chats", "title": "Chats", "workspaceRoot": "/x/chats"},
                    {"id": "open", "title": "Trip", "workspaceRoot": "/x/chat-projects/trip"}],
                "threads": self.rows}});
            let config = json!({"type": "snapshot", "config": {"settings": {}, "providers": [],
                "scratchWorkspaceRoot": "/x/scratch"}});
            let app = self.harness.state_mut();
            app.load_offline(&config, &shell).expect("the shell loads");
            self.frame(focused, time)
        }

        /// The same of a frame that comes with nothing new from the server.
        fn frame(&mut self, focused: bool, time: f64) -> Vec<(String, Alert)> {
            let app = self.harness.state_mut();
            let mut input = RawInput {
                time: Some(time),
                ..RawInput::default()
            };
            input.viewports.entry(ViewportId::ROOT).or_default().focused = Some(focused);
            let mut told = Vec::new();
            let mut frame = self
                .ctx
                .run_ui(input, |ui| told.extend(app.thread_alerts(ui.ctx())));
            frame.textures_delta.clear();
            let delay = frame.viewport_output[&ViewportId::ROOT].repaint_delay;
            self.next_frame = (delay < Duration::MAX).then_some(delay);
            let told = told
                .into_iter()
                .map(|(event, alert)| (event.thread_id, alert));
            told.collect()
        }
    }

    fn thread(id: &str) -> Value {
        json!({"id": id, "projectId": "p", "title": format!("Thread {id}"), "status": "running",
            "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z",
            "latestRunId": "r", "latestRunCompletedAt": null})
    }

    const READ: Alert = Alert {
        lasting: true,
        sound: None,
    };

    fn heard(lasting: bool, sound: &'static str) -> Alert {
        Alert {
            lasting,
            sound: Some(sound),
        }
    }

    /// What the desktop is asked once "a" finishes behind the window, then in front of it.
    fn finished(mode: Value, in_app: bool) -> [Option<Alert>; 2] {
        [false, true].map(|focused| {
            let mut client = Client::new(mode.clone(), in_app, &["a", "b"]);
            client.finishes("a", 5);
            let told = client.told(focused, 10.0);
            assert!(told.iter().all(|(id, _)| id == "a") && told.len() < 2);
            told.first().map(|(_, alert)| *alert)
        })
    }

    #[test]
    fn each_mode_shows_and_plays_what_it_says() {
        let default = crate::ui::settings::default_client_settings();
        assert_eq!(default["notificationMode"], "off");
        let sounding = Some(heard(true, "complete"));
        let passing = Some(heard(false, "complete"));
        for (mode, asked) in [
            (json!("off"), None),
            (json!("notifications"), Some(READ)),
            (json!("sound"), passing),
            (json!("notifications-and-sound"), sounding),
            // What a later version may write.
            (json!("vibrate"), None),
            (Value::Null, None),
        ] {
            assert_eq!(finished(mode.clone(), false), [asked; 2], "{mode}");
        }
        // Pluto in front shows a toast itself: the desktop only plays.
        for (mode, behind, front) in [
            ("off", None, None),
            ("notifications", Some(READ), None),
            ("sound", passing, passing),
            ("notifications-and-sound", sounding, passing),
        ] {
            assert_eq!(finished(json!(mode), true), [behind, front], "{mode}");
        }
    }

    #[test]
    fn what_needs_the_user_has_a_sound_of_its_own() {
        let ask = json!({"pendingRuntimeRequest": {"id": "q", "kind": "command",
            "createdAt": "2026-12-01T10:05:00Z"}});
        for change in [ask, json!({"status": "failed"})] {
            let mut client = Client::new(json!("notifications-and-sound"), false, &["a"]);
            client.becomes("a", &change);
            let asked = [("a".to_owned(), heard(true, "window-attention"))];
            assert_eq!(client.told(false, 10.0), asked, "{change}");
        }
    }

    /// Inventory 1.7: only the phone, which lists it among the others, tells of a side chat.
    #[test]
    fn a_side_chat_that_finishes_says_nothing_here() {
        let mut client = Client::new(json!("notifications-and-sound"), false, &["a", "side"]);
        let aside = json!({"lineage": {"parentThreadId": "a", "rootThreadId": "a",
            "relationshipToParent": "fork", "sideChat": true}});
        client.becomes("side", &aside);
        assert_eq!(client.told(false, 5.0), []);
        client.finishes("side", 5);
        assert_eq!(client.told(false, 10.0), []);
    }

    /// Threads that finish together are all shown, and heard once; a thread that asks meanwhile is
    /// heard too.
    #[test]
    fn the_same_sound_is_not_asked_while_it_plays() {
        let mut client = Client::new(json!("notifications-and-sound"), false, &["a", "b", "c"]);
        client.finishes("a", 5);
        client.finishes("b", 5);
        client.becomes("c", &json!({"status": "failed"}));
        let told = client.told(false, 10.0);
        let alerts: Vec<Alert> = told.iter().map(|(_, alert)| *alert).collect();
        let first = heard(true, "complete");
        assert_eq!(alerts, [first, READ, heard(true, "window-attention")]);
        client.finishes("a", 6);
        assert_eq!(client.told(false, 10.5), [("a".to_owned(), READ)]);
        client.finishes("a", 7);
        assert_eq!(client.told(false, 11.5), [("a".to_owned(), first)]);

        // A notification that would carry no sound has nothing to say.
        let mut client = Client::new(json!("sound"), false, &["a", "b"]);
        client.finishes("a", 5);
        client.finishes("b", 5);
        let passing = heard(false, "complete");
        assert_eq!(client.told(false, 10.0), [("a".to_owned(), passing)]);
    }

    /// A client whose thread "a" works for a monitor's line, then ends at 10 s.
    fn woken(in_app: bool) -> Client {
        let mut client = Client::new(json!("notifications"), in_app, &["a", "b"]);
        client.becomes("a", &json!({"latestRunBackgroundWake": true}));
        assert_eq!(client.told(false, 5.0), []);
        assert_eq!(client.next_frame, None, "nothing waits");
        client.finishes("a", 5);
        assert_eq!(client.told(false, 10.0), []);
        client
    }

    /// The monitor's last line may begin one more run: the end waits for that, and the window for
    /// nothing else.
    #[test]
    fn the_end_that_a_monitor_began_is_told_a_little_later() {
        let told = [("a".to_owned(), READ)];
        let mut client = woken(false);
        let left = client.next_frame.expect("a frame to tell it");
        assert!(left <= Duration::from_secs(5) && left > Duration::from_secs_f64(4.9));
        // A frame that comes for something else, as when the pointer moves.
        assert_eq!(client.frame(false, 13.0), []);
        let left = client.next_frame.expect("a frame to tell it");
        assert!(left <= Duration::from_secs(2) && left > Duration::from_secs_f64(1.9));
        assert_eq!(client.frame(false, 15.0), told);
        assert_eq!(client.next_frame, None, "nothing waits any more");
        assert_eq!(client.told(false, 30.0), []);

        // It goes on: its next end is told, once.
        let mut client = woken(false);
        let works = json!({"status": "running", "latestRunId": "r2", "latestRunCompletedAt": null});
        client.becomes("a", &works);
        assert_eq!(client.told(false, 12.0), []);
        assert_eq!(client.next_frame, None);
        assert_eq!(client.frame(false, 15.0), []);
        client.finishes("a", 6);
        assert_eq!(client.told(false, 20.0), []);
        assert_eq!(client.frame(false, 25.0), told);

        // It is on screen by then, or asleep.
        let mut client = woken(true);
        client.harness.state_mut().selected = Some("a".into());
        assert_eq!(client.frame(true, 15.0), []);
        assert_eq!(client.harness.state().toasts.titles(), [""; 0]);
        let mut client = woken(false);
        client.harness.state_mut().now = "2026-12-01T10:07:00Z".parse().expect("a time");
        let snoozed = json!({"snoozedAt": "2026-12-01T10:06:00Z",
            "snoozedUntil": "2026-12-01T11:00:00Z"});
        client.becomes("a", &snoozed);
        assert_eq!(client.told(false, 12.0), []);
        assert_eq!(client.frame(false, 15.0), []);
    }

    /// Pluto closes while an end waits: the desktop tells it, for want of a window.
    #[test]
    fn an_end_that_waits_is_told_as_pluto_closes() {
        for in_app in [false, true] {
            let mut client = woken(in_app);
            client.finishes("b", 6);
            assert_eq!(client.told(false, 11.0), [("b".to_owned(), READ)]);
            let app = client.harness.state_mut();
            let told: Vec<_> = app.last_thread_alerts().into_iter().collect();
            let told = told
                .iter()
                .map(|(event, alert)| (&*event.thread_id, *alert));
            assert_eq!(told.collect::<Vec<_>>(), [("a", READ)]);
            assert_eq!(app.last_thread_alerts(), []);
        }
        // Nobody is there to click on it.
        let event = Event {
            thread_id: "a".into(),
            completion: true,
            title: "Thread completed",
            body: "A".into(),
        };
        let arguments = notification_arguments(&event, READ, None, false);
        assert!(!arguments.iter().any(|argument| argument.contains("action")));
        let mut client = Client::new(json!("off"), true, &["a"]);
        client.becomes("a", &json!({"latestRunBackgroundWake": true}));
        client.finishes("a", 5);
        client.told(false, 10.0);
        assert_eq!(client.harness.state_mut().last_thread_alerts(), []);
    }

    #[test]
    fn the_thread_on_screen_says_nothing() {
        let mode = || json!("notifications-and-sound");
        let mut client = Client::new(mode(), true, &["a"]);
        client.harness.state_mut().selected = Some("a".into());
        client.finishes("a", 5);
        assert_eq!(client.told(true, 10.0), []);
        // The same thread, once another window is in front.
        client.finishes("a", 6);
        let told = client.told(false, 20.0);
        assert_eq!(told, [("a".to_owned(), heard(true, "complete"))]);
    }

    /// A snoozed thread does not say that it finished, nor once it wakes; what it asks is heard.
    #[test]
    fn a_snoozed_thread_finishes_in_silence() {
        let minute = |minute: u32| format!("2026-12-01T10:{minute:02}:00Z");
        let now = |client: &mut Client, at: u32| {
            client.harness.state_mut().now = minute(at).parse().expect("a time");
        };
        let snoozed = || {
            let mut client = Client::new(json!("notifications"), false, &["a", "b"]);
            client.becomes(
                "a",
                &json!({"snoozedAt": minute(2), "snoozedUntil": minute(30)}),
            );
            client
        };
        let heard = |id: &str| [(id.to_owned(), READ)];
        let mut client = snoozed();
        now(&mut client, 5);
        client.finishes("a", 5);
        client.finishes("b", 5);
        assert_eq!(client.told(false, 10.0), heard("b"));
        now(&mut client, 31);
        client.becomes("a", &json!({"title": "Renamed"}));
        assert_eq!(client.told(false, 20.0), []);
        client.finishes("a", 32);
        assert_eq!(client.told(false, 30.0), heard("a"));

        // It finished while it slept, and the news comes after it woke; or before it slept.
        for (finished, told) in [(29, false), (31, true), (1, true)] {
            let mut client = snoozed();
            now(&mut client, 31);
            client.finishes("a", finished);
            assert_eq!(
                client.told(false, 10.0).len(),
                usize::from(told),
                "{finished}"
            );
        }

        // The question of before the snooze does not wake it.
        for (kind, asked) in [("command", 5), ("user_input", 1)] {
            let mut client = snoozed();
            now(&mut client, 5);
            let asks = json!({"id": "q", "kind": kind, "createdAt": minute(asked)});
            client.becomes("a", &json!({"pendingRuntimeRequest": asks}));
            assert_eq!(client.told(false, 10.0), heard("a"), "{kind}");
        }
    }

    /// The list shows one project: the others are quiet (`sidebarProjectScopeKeys`).
    #[test]
    fn a_thread_outside_the_project_listed_says_nothing() {
        let mut client = Client::new(json!("notifications"), true, &["a"]);
        client.harness.state_mut().project_scope = Some("q".into());
        client.finishes("a", 5);
        // The project is not there: every thread is listed.
        assert_eq!(client.told(false, 10.0), [("a".to_owned(), READ)]);
        let mut client = Client::new(json!("notifications"), true, &["a", "b"]);
        client.becomes("b", &json!({"projectId": "q"}));
        assert_eq!(client.told(false, 5.0), []);
        client.harness.state_mut().project_scope = Some("p".into());
        client.finishes("a", 5);
        client.finishes("b", 5);
        assert_eq!(client.told(false, 10.0), [("a".to_owned(), READ)]);
        client.becomes("b", &json!({"status": "failed"}));
        assert_eq!(client.told(true, 20.0), []);
        assert_eq!(client.harness.state().toasts.titles(), [""; 0]);
    }

    /// The filter is that of the code's list: the chats have their own.
    #[test]
    fn a_chat_tells_what_it_does_whichever_project_is_listed() {
        let ask = json!({"pendingRuntimeRequest": {"id": "q", "kind": "command",
            "createdAt": "2026-12-01T10:05:00Z"}});
        for mode in ["code", "chat"] {
            let mut client = Client::new(json!("notifications"), true, &["a", "b", "c"]);
            client.becomes("b", &json!({"projectId": "chats"}));
            client.becomes("c", &json!({"projectId": "open"}));
            // Which projects hold chats is known of a server that is there.
            let repaint = crate::repaint(&client.harness.ctx);
            let (connection, _actions, _events) = crate::protocol::Connection::fake(repaint);
            let app = client.harness.state_mut();
            app.use_connection_for_tests(connection);
            app.client_settings["plutoMode"] = json!(mode);
            app.project_scope = Some("p".into());
            assert_eq!(client.told(false, 5.0), []);
            client.finishes("b", 5);
            client.becomes("c", &ask);
            let told = [("b".to_owned(), READ), ("c".to_owned(), READ)];
            assert_eq!(client.told(false, 10.0), told, "{mode}");
        }
    }

    /// Nothing here plays: the desktop's server does, if it is not in "do not disturb".
    #[test]
    fn the_sound_goes_with_the_notification() {
        let event = |body: &str| Event {
            thread_id: "a".into(),
            completion: true,
            title: "Thread completed",
            body: body.into(),
        };
        let icon = Path::new("/cache/icon.png");
        assert_eq!(
            notification_arguments(&event("Fix <b>"), heard(true, "complete"), Some(icon), true),
            [
                "--app-name=Pluto",
                "--action=default=Open thread",
                "--hint=string:sound-name:complete",
                "--icon=/cache/icon.png",
                "--",
                "Thread completed",
                "Fix &lt;b&gt;",
            ]
        );
        assert_eq!(
            notification_arguments(&event("--hint"), heard(false, "complete"), None, true),
            [
                "--app-name=Pluto",
                "--action=default=Open thread",
                "--hint=string:sound-name:complete",
                "--transient",
                "--expire-time=2000",
                "--",
                "Thread completed",
                "--hint",
            ]
        );
        let silent = notification_arguments(&event("Fix"), READ, None, true);
        assert_eq!(silent[2], "--hint=boolean:suppress-sound:true");
        assert!(
            !silent
                .iter()
                .any(|argument| argument.contains("sound-name"))
        );
    }

    /// Notification servers read the body as markup: a thread's title is shown as written,
    /// never taken for a tag, a link or an image.
    #[test]
    fn a_threads_title_is_never_read_as_markup() {
        assert_eq!(
            notification_body("Fix <b>x</b> & <img src=\"https://e.test/a.png\"/>"),
            "Fix &lt;b&gt;x&lt;/b&gt; &amp; &lt;img src=\"https://e.test/a.png\"/&gt;"
        );
        assert_eq!(notification_body("Plain title"), "Plain title");
    }
}
