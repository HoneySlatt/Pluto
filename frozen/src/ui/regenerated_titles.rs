//! The new titles that the user asked for, until the server says how it went
//! (`threadTitleRegeneration.ts`, `threadTitleRegenerationToast.ts`). It takes the command at once,
//! and writes the title later, or fails to: the list of threads tells which. The server before
//! T3 v0.1.17 never does.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::app::App;
use crate::model::{State, Thread};
use crate::ui::toasts::{Kind, Toast};

#[derive(Default)]
pub(crate) struct RegeneratedTitles {
    batches: Vec<Batch>,
}

/// The titles that one click asked for: they are told together, once the last has ended.
struct Batch {
    total: usize,
    waiting: Vec<Asked>,
    /// Why each of those that failed did.
    failures: Vec<String>,
    kept: usize,
}

struct Asked {
    thread: String,
    command: String,
    /// The event of the server's that the command became, once it took it.
    sequence: Option<u64>,
}

enum Outcome {
    Failed(String),
    /// The title already fits.
    Kept,
    /// A new title, or an end that the server does not tell.
    Other,
}

impl Asked {
    /// `settledOutcome`: none while the server is at it, or while the list is older than the
    /// command.
    fn outcome(&self, state: &State) -> Option<Outcome> {
        let taken = self.sequence?;
        if state.list_sequence().is_none_or(|seen| seen < taken) {
            return None;
        }
        let Some(thread) = state.threads.get(&self.thread) else {
            return Some(Outcome::Other);
        };
        let is_this = |of: &&Value| of["requestId"] == *self.command;
        if let Some(last) = thread.last_title_regeneration.as_ref().filter(is_this) {
            return Some(match last["status"].as_str() {
                Some("failed") => {
                    let why = last["message"]
                        .as_str()
                        .unwrap_or("Title generation failed.");
                    Outcome::Failed(why.to_owned())
                }
                Some("unchanged") => Outcome::Kept,
                _ => Outcome::Other,
            });
        }
        let goes_on = thread.title_regeneration.as_ref().filter(is_this);
        goes_on.is_none().then_some(Outcome::Other)
    }
}

impl Batch {
    /// `titleRegenerationToast`: nothing when every title is new.
    fn toast(&self) -> Option<Toast> {
        let (total, failed, kept) = (self.total, self.failures.len(), self.kept);
        if let Some(why) = self.failures.first() {
            let title = match total {
                1 => "Failed to regenerate thread title".to_owned(),
                _ => format!("Failed to regenerate {failed} of {total} thread titles"),
            };
            return Some(Toast::new(Kind::Error, title).description(why));
        }
        let (title, why) = match (kept, total) {
            (0, _) => return None,
            (1, 1) => (
                "Title kept".to_owned(),
                "The current title already fits this thread.",
            ),
            _ if kept == total => (
                "Titles kept".to_owned(),
                "The current titles already fit these threads.",
            ),
            _ => (
                format!("Kept {kept} of {total} titles"),
                "Those titles already fit their threads.",
            ),
        };
        Some(Toast::new(Kind::Info, title).description(why))
    }
}

impl App {
    /// Asks the server for a new title for each of `threads`.
    pub(crate) fn regenerate_titles(&mut self, threads: &[Arc<Thread>]) {
        let mut waiting = Vec::with_capacity(threads.len());
        for thread in threads {
            let mut command = crate::model::command("thread.metadata.update", &thread.id);
            command["regenerateTitle"] = json!(true);
            waiting.push(Asked {
                thread: thread.id.clone(),
                command: command["commandId"].as_str().unwrap_or_default().to_owned(),
                sequence: None,
            });
            self.dispatch(command);
        }
        self.regenerated_titles.batches.push(Batch {
            total: waiting.len(),
            waiting,
            failures: Vec::new(),
            kept: 0,
        });
    }

    /// The server took the command `id`, one of these or not, with the answer `receipt`.
    pub(crate) fn title_command_taken(&mut self, id: &str, receipt: &Value) {
        let batches = self.regenerated_titles.batches.iter_mut();
        let mut asked = batches.flat_map(|batch| &mut batch.waiting);
        if let Some(asked) = asked.find(|asked| asked.command == id) {
            asked.sequence = Some(receipt["sequence"].as_u64().unwrap_or_default());
            self.tell_titles();
        }
    }

    /// Whether the command `id`, refused, was one of these.
    pub(crate) fn title_command_refused(&mut self, id: &str, why: &str) -> bool {
        let batches = &mut self.regenerated_titles.batches;
        let found = batches.iter_mut().find_map(|batch| {
            let at = batch.waiting.iter().position(|asked| asked.command == id)?;
            Some((batch, at))
        });
        let Some((batch, at)) = found else {
            return false;
        };
        batch.waiting.swap_remove(at);
        let why = Some(why).filter(|why| !why.trim().is_empty());
        batch
            .failures
            .push(why.unwrap_or("An error occurred.").to_owned());
        self.tell_titles();
        true
    }

    /// Tells how the titles went that ended since. Called when the list of threads changed.
    pub(crate) fn tell_titles(&mut self) {
        let state = &self.state;
        let toasts = &mut self.toasts;
        self.regenerated_titles.batches.retain_mut(|batch| {
            let Batch {
                waiting,
                failures,
                kept,
                ..
            } = batch;
            waiting.retain(|asked| {
                match asked.outcome(state) {
                    None => return true,
                    Some(Outcome::Failed(why)) => failures.push(why),
                    Some(Outcome::Kept) => *kept += 1,
                    Some(Outcome::Other) => {}
                }
                false
            });
            if !batch.waiting.is_empty() {
                return true;
            }
            if let Some(toast) = batch.toast() {
                toasts.add(toast);
            }
            false
        });
    }

    /// Nobody waits for them any more: what the server tells meanwhile is not heard.
    pub(crate) fn titles_connection_lost(&mut self) {
        self.regenerated_titles.batches.clear();
    }
}
