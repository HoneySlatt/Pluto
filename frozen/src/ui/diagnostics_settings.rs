//! Settings → Diagnostics (T3's `DiagnosticsSettings.tsx`): the server's processes and the way to
//! signal one, what they used over the last minutes, and the failures, slow spans and warnings of
//! its traces.
//!
//! Nothing is asked while the page is closed. While it is open, at T3's rhythm: the processes and
//! the traces once, then on demand; the history every five seconds, from the samples that the
//! server takes only as long as somebody follows its telemetry. In a window that is hidden, both
//! stop. `page` draws what `pluto_core::diagnostics` read.
//!
//! Not ported: the export of the telemetry, which sends data off the machine, and the monitor of
//! the host's power and disks.

mod page;
#[cfg(test)]
pub(super) mod tests;

use std::collections::BTreeSet;
use std::time::Duration;

use eframe::egui::{Context, Rect, Ui};
use pluto_core::access::{DIAGNOSTICS_READ, ENVIRONMENT_MAINTAIN};
use pluto_core::diagnostics::{
    History, Process, Processes, Signal, Signaled, Traces, WINDOWS, Window, process_name,
};
use serde_json::{Value, json};

use crate::app::{App, Screen};
use crate::protocol::{Action, NO_RECEIPT, UNKNOWN_REQUEST};
use crate::ui::settings_parts::{Said, confirm};
use crate::ui::toasts::{Kind, Toast};

/// Index of the Diagnostics page in `PAGES`.
pub const DIAGNOSTICS_PAGE: usize = 14;

const KEY: &str = "diagnostics:";
/// The stream that keeps the server sampling. What it brings is in the history too.
const SAMPLING: &str = "diagnostics:sampling";
/// How long the server goes on sampling after the history was last asked for.
const LEASE: Duration = Duration::from_secs(15);
/// How often the history is asked for.
const RHYTHM: f64 = 5.0;
/// The most that two frames in a row are apart on screen. A compositor gives a hidden window none,
/// or one a second, and does not always say that it is hidden.
const AT_ONCE: f64 = 0.25;
/// The frames in a row that tell a window on screen from a hidden one: after a rest, the second
/// comes at any time of that second, and the third a second later.
const LOOKS: u8 = 3;

/// A long text of a table: the table, what tells its entry from the others, and the text itself.
type LongText = (&'static str, String, String);

/// The page's state.
pub(crate) struct DiagnosticsSettings {
    open: bool,
    /// Counts the requests, so that a late answer changes nothing newer.
    sent: u64,
    /// The server was asked to sample.
    sampling: bool,
    processes: Asked<Processes>,
    history: Asked<History>,
    traces: Asked<Traces>,
    window: Window,
    /// When the history was last asked for.
    history_at: f64,
    /// The frames in a row that were drawn to know whether the window is on screen: how many, and
    /// when the last was.
    look: Option<(u8, f64)>,
    /// The processes whose children are hidden, by their pids.
    closed: BTreeSet<u64>,
    /// The long texts shown whole.
    whole: BTreeSet<LongText>,
    /// The signal to confirm, for the very process that was shown.
    question: Option<(Process, Signal)>,
    /// The signal on its way: its request, its process and itself.
    signaling: Option<(u64, u64, Signal)>,
}

impl Default for DiagnosticsSettings {
    fn default() -> Self {
        Self {
            open: false,
            sent: 0,
            sampling: false,
            processes: Asked::default(),
            history: Asked::default(),
            traces: Asked::default(),
            window: WINDOWS[1],
            history_at: f64::NEG_INFINITY,
            look: None,
            closed: BTreeSet::new(),
            whole: BTreeSet::new(),
            question: None,
            signaling: None,
        }
    }
}

/// One thing that the server is asked for.
struct Asked<T> {
    /// To ask for as soon as it can be.
    wanted: bool,
    /// The request on its way.
    pending: Option<u64>,
    /// The last answer, kept while the next one comes.
    answer: Option<T>,
    failure: Option<String>,
}

impl<T> Default for Asked<T> {
    fn default() -> Self {
        Self {
            wanted: false,
            pending: None,
            answer: None,
            failure: None,
        }
    }
}

impl<T> Asked<T> {
    fn receive(&mut self, number: u64, result: &Result<Value, String>, read: fn(&Value) -> T) {
        if self.pending != Some(number) {
            return;
        }
        self.pending = None;
        match result {
            Ok(answer) => {
                self.answer = Some(read(answer));
                self.failure = None;
            }
            Err(error) => self.failure = Some(error.clone()),
        }
    }

    /// What was on its way is asked for again once the connection is back.
    fn lost(&mut self) {
        self.wanted |= self.pending.take().is_some();
    }

    /// The server has no such method: asking again would say the same.
    fn unknown(&self) -> bool {
        self.failure.as_deref() == Some(UNKNOWN_REQUEST)
    }
}

impl DiagnosticsSettings {
    pub(crate) fn dialog_open(&self) -> bool {
        self.question.is_some()
    }

    /// The page opens on what the server says now.
    fn begin(&mut self) {
        self.open = true;
        self.processes.wanted = true;
        self.history.wanted = true;
        self.traces.wanted = true;
    }

    /// The page closes, with all it showed. A signal on its way goes on, and a toast says how it
    /// ended.
    fn close(&mut self) {
        *self = Self {
            sent: self.sent,
            window: self.window,
            signaling: self.signaling.take(),
            ..Self::default()
        };
    }

    pub(crate) fn connection_lost(&mut self) {
        self.processes.lost();
        self.history.lost();
        self.traces.lost();
    }

    /// Wants the history again five seconds after it was last asked for, or with its answer when
    /// that takes longer, as long as the window is on screen. Hidden, it waits for a frame that
    /// something else draws, and looks again.
    fn keep_history(&mut self, ctx: &Context) {
        if self.history.unknown() || self.history.pending.is_some() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let left = self.history_at + RHYTHM - now;
        if !self.history.wanted && left > 0.0 {
            self.look = None;
            ctx.request_repaint_after(Duration::from_secs_f64(left));
        } else if !self.history.wanted {
            let count = match self.look {
                None => 1,
                Some((_, at)) if now - at >= AT_ONCE => 0,
                // At the same time, it is the same frame that is laid out again.
                Some((count, at)) => count + u8::from(now > at),
            };
            self.history.wanted = count == LOOKS;
            self.look = (1..LOOKS).contains(&count).then_some((count, now));
            if self.look.is_some() {
                // One frame: `request_repaint` draws two, and would never stop.
                ctx.request_repaint_after(Duration::from_millis(1));
            }
        }
        if self.history.wanted {
            self.history_at = now;
            self.look = None;
        }
    }

    /// Another server: nothing of the last one's stays. The count goes on, so that no number
    /// serves twice.
    pub(crate) fn forget_server(&mut self) {
        *self = Self {
            sent: self.sent,
            window: self.window,
            ..Self::default()
        };
    }
}

impl App {
    /// Every frame: asks for what the open page shows, and has the server sample meanwhile.
    pub(crate) fn watch_diagnostics(&mut self) {
        let open = self.screen == Screen::Main && self.settings_page == Some(DIAGNOSTICS_PAGE);
        if open != self.diagnostics.open {
            if open {
                self.diagnostics.begin();
            } else {
                self.stop_sampling();
                self.diagnostics.close();
            }
        }
        if !self.connected()
            && let Some((_, pid, signal)) = self.diagnostics.signaling.take()
        {
            self.signal_unsaid(
                pid,
                signal,
                "The connection was lost before the server answered.",
            );
        }
        if !open {
            return;
        }
        if !self.access.may(DIAGNOSTICS_READ) {
            self.stop_sampling();
            return;
        }
        if !self.connected() {
            return;
        }
        let page = &mut self.diagnostics;
        if let Some(ctx) = &self.egui_ctx {
            page.keep_history(ctx);
        }
        // With each question, the samples that answer the next ones.
        if page.history.wanted && page.history.pending.is_none() {
            page.sampling = true;
            self.send(Action::Hold {
                key: SAMPLING.into(),
                method: "subscribeResourceTelemetry",
                payload: json!({}),
                lease: LEASE,
            });
        }
        let page = &mut self.diagnostics;
        let (processes, history) = (&mut page.processes, &mut page.history);
        let requests = [
            ask(processes, &mut page.sent, "processes")
                .map(|key| (key, "server.getProcessDiagnostics", json!({}))),
            ask(history, &mut page.sent, "history")
                .map(|key| (key, "server.getProcessResourceHistory", page.window.input())),
            ask(&mut page.traces, &mut page.sent, "traces")
                .map(|key| (key, "server.getTraceDiagnostics", json!({}))),
        ];
        for (key, method, payload) in requests.into_iter().flatten() {
            self.send_request(key, method, payload);
        }
    }

    fn stop_sampling(&mut self) {
        if std::mem::take(&mut self.diagnostics.sampling) {
            self.send(Action::StopStream(SAMPLING.into()));
        }
    }

    /// The answers to the page's requests.
    pub(crate) fn diagnostics_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        let Some(rest) = key.strip_prefix(KEY) else {
            return false;
        };
        let page = &mut self.diagnostics;
        let numbered = rest
            .split_once(':')
            .and_then(|(what, number)| Some((what, number.parse::<u64>().ok()?)));
        match numbered {
            Some(("processes", number)) => {
                page.processes.receive(number, result, Processes::read);
            }
            Some(("history", number)) => page.history.receive(number, result, History::read),
            Some(("traces", number)) => page.traces.receive(number, result, Traces::read),
            Some(("signal", number)) => self.signal_result(number, result),
            _ => {}
        }
        true
    }

    /// Sends the signal that was confirmed. The server compares the process's start with the one
    /// asked for, so another that took its number since gets nothing.
    fn send_signal(&mut self, process: &Process, signal: Signal) {
        let allowed = self.connected() && self.access.may(ENVIRONMENT_MAINTAIN);
        let Some(payload) = process.signal(signal).filter(|_| allowed) else {
            let title = format!("Could not send {}", signal.name());
            let why = "Not connected to the server, or no longer allowed to.";
            self.toasts
                .add(Toast::new(Kind::Error, title).description(why));
            return;
        };
        let page = &mut self.diagnostics;
        page.sent += 1;
        let number = page.sent;
        page.signaling = Some((number, process.pid, signal));
        self.send_request(
            format!("{KEY}signal:{number}"),
            "server.signalProcess",
            payload,
        );
    }

    fn signal_result(&mut self, number: u64, result: &Result<Value, String>) {
        let page = &mut self.diagnostics;
        let Some((_, pid, signal)) = page.signaling.take_if(|(sent, ..)| *sent == number) else {
            return;
        };
        // Whatever the answer, the list says what is left.
        page.processes.wanted = page.open;
        let failed = format!("Could not send {}", signal.name());
        let toast = match result {
            Err(error) if error == NO_RECEIPT => {
                self.signal_unsaid(pid, signal, "The server did not answer in time.");
                return;
            }
            Err(error) => Toast::new(Kind::Error, failed).description(error),
            Ok(answer) => match Signaled::read(answer) {
                Signaled::Sent => return,
                Signaled::Gone => Toast::new(Kind::Info, "Process already exited").description(
                    "The process is not a child of the T3 Server. It might already have exited.",
                ),
                Signaled::Failed(why) => Toast::new(Kind::Error, failed)
                    .description(why.unwrap_or(format!("Failed to send {}.", signal.name()))),
            },
        };
        self.toasts.add(toast);
    }

    /// Nobody knows what became of `signal`. The list may say, once it is read again.
    fn signal_unsaid(&mut self, pid: u64, signal: Signal, why: &str) {
        self.diagnostics.processes.wanted = self.diagnostics.open;
        let title = format!("{} may have been sent", signal.name());
        let about = format!("To process {pid}. {why}");
        self.toasts
            .add(Toast::new(Kind::Warning, title).description(about));
    }

    /// The question before a signal.
    pub(crate) fn diagnostics_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some((process, signal)) = self.diagnostics.question.take() else {
            return;
        };
        let (name, pid) = (signal.name(), process.pid);
        let effect = match signal {
            Signal::Interrupt => "This asks the process to stop.",
            Signal::Kill => "This cannot be handled by the process.",
        };
        let program = process_name(&process.command);
        let title = format!("Send {name} to {program}?");
        let about = format!("Send {name} to process {pid}? {effect}");
        match confirm(ui, screen, &title, &about, &format!("Send {name}")) {
            None => self.diagnostics.question = Some((process, signal)),
            Some(Said::Close) => {}
            Some(Said::Go) => self.send_signal(&process, signal),
        }
    }
}

/// The key to ask for `asked` with, when it is wanted and nothing is on its way.
fn ask<T>(asked: &mut Asked<T>, sent: &mut u64, what: &str) -> Option<String> {
    if !asked.wanted || asked.pending.is_some() {
        return None;
    }
    *sent += 1;
    asked.wanted = false;
    asked.pending = Some(*sent);
    Some(format!("{KEY}{what}:{sent}"))
}
