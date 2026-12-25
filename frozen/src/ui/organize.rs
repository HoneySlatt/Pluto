//! What the user does to put threads in order: groups, tags, places in the list. This holds what
//! these actions keep between frames and follows the commands they send; the menus and dialogs
//! are drawn by `sidebar_groups`, `group_dialog` and `tags_dialog`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use pluto_core::thread_groups::{self, ThreadGroup, set_command};
use pluto_core::{snooze_presets, thread_tags};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app::App;
use crate::model::Thread;
use crate::snooze::Preset;
use crate::ui::group_dialog::GroupDialog;
use crate::ui::settings::{Control, Row};
use crate::ui::sidebar_groups::HeadingMenu;
use crate::ui::sidebar_keys::Hand;
use crate::ui::sidebar_layout::Layout;
use crate::ui::snooze_settings::{self, SnoozeOptions};
use crate::ui::tags_dialog::TagsDialog;
use crate::ui::toasts;

const LOST: &str = "Check the connection and try again.";
const NOT_SAVED: &str = "Could not save the change";
/// The server's settings that [`App::save_organize_settings`] writes.
const SAVED: [&str; 3] = ["snoozePresets", "hiddenThreadTags", "hideTaggedThreads"];
/// Before the name of a save, in its request's key.
const SAVE: &str = "organize-settings:";

#[derive(Default)]
pub(crate) struct Organize {
    /// The sidebar's rows, as last drawn.
    pub layout: Option<Arc<Layout>>,
    /// The [`crate::model::Threads::stamp`] that `layout` was last compared with.
    pub layout_stamp: u64,
    /// Where each section's rows started on the screen, in the order of `SECTIONS`.
    pub tops: [f32; 4],
    /// The line of the list that has the keyboard.
    pub hand: Option<Hand>,
    /// The last pass that drew lines.
    pub lines_at: Option<u64>,
    pub heading_menu: Option<HeadingMenu>,
    /// The options of the open snooze menu, or of the last one.
    pub snooze_menu: Vec<Preset>,
    pub group_dialog: Option<GroupDialog>,
    pub tags_dialog: Option<TagsDialog>,
    pub snooze_options: SnoozeOptions,
    batches: Vec<Batch>,
    chains: Vec<Chain>,
}

/// Changes sent together, whose refusals are told once.
struct Batch {
    /// The commands on their way, and the thread each changes.
    waiting: HashMap<String, String>,
    refused: Vec<String>,
    reason: Option<String>,
    /// The group dialog waits for it.
    dialog: bool,
}

/// Commands that each need the one before: a refusal drops the rest.
struct Chain {
    sent: String,
    failure: &'static str,
    next: VecDeque<Step>,
}

/// A command, and the title of the toast that tells its refusal.
pub(crate) type Step = (Value, &'static str);

fn command_id(command: &Value) -> String {
    command["commandId"].as_str().unwrap_or_default().to_owned()
}

impl App {
    /// `useSetThreadGroups`: moves threads into or out of a group. Each says which group it was
    /// seen in: the server refuses one that changed meanwhile.
    pub(crate) fn set_thread_groups(
        &mut self,
        threads: &[Arc<Thread>],
        group: Option<&ThreadGroup>,
        dialog: bool,
    ) {
        let commands = threads.iter().map(|thread| set_command(thread, group));
        self.dispatch_batch(commands.collect(), dialog);
    }

    /// Sends `commands` together. What is refused shows in one toast.
    pub(crate) fn dispatch_batch(&mut self, commands: Vec<Value>, dialog: bool) {
        let thread = |command: &Value| {
            let id = command["threadId"].as_str().unwrap_or_default();
            (command_id(command), id.to_owned())
        };
        let batch = Batch {
            waiting: commands.iter().map(thread).collect(),
            refused: Vec::new(),
            reason: None,
            dialog,
        };
        // No answer would come to end it.
        if batch.waiting.is_empty() {
            self.batch_done(batch);
            return;
        }
        self.organize.batches.push(batch);
        for command in commands {
            self.dispatch(command);
        }
    }

    /// Sends `steps` one after the other, each once the server took the one before.
    pub(crate) fn dispatch_chain(&mut self, steps: Vec<Step>) {
        let mut next: VecDeque<Step> = steps.into();
        if let Some((command, failure)) = next.pop_front() {
            self.organize.chains.push(Chain {
                sent: command_id(&command),
                failure,
                next,
            });
            self.dispatch(command);
        }
    }

    /// A command's receipt, or its refusal: true when it was one of those sent here.
    pub(crate) fn organize_settled(&mut self, id: &str, refusal: Option<&str>) -> bool {
        let chains = &mut self.organize.chains;
        if let Some(at) = chains.iter().position(|chain| chain.sent == id) {
            let chain = chains.swap_remove(at);
            match refusal {
                Some(reason) => self.organize_refused(chain.failure, Some(reason)),
                None => self.dispatch_chain(chain.next.into()),
            }
            return true;
        }
        let batches = &mut self.organize.batches;
        let Some(at) = batches.iter().position(|b| b.waiting.contains_key(id)) else {
            return false;
        };
        let batch = &mut batches[at];
        if let (Some(thread), Some(reason)) = (batch.waiting.remove(id), refusal) {
            batch.refused.push(thread);
            batch.reason.get_or_insert_with(|| reason.to_owned());
        }
        if batch.waiting.is_empty() {
            let batch = batches.swap_remove(at);
            self.batch_done(batch);
        }
        true
    }

    fn batch_done(&mut self, batch: Batch) {
        if batch.dialog {
            self.group_dialog_answered(&batch.refused);
        }
        if !batch.refused.is_empty() {
            let title = "Some threads could not be updated";
            self.organize_refused(title, batch.reason.as_deref());
        }
    }

    fn organize_refused(&mut self, title: &str, reason: Option<&str>) {
        let reason = reason.filter(|reason| !reason.trim().is_empty());
        self.toasts.add(
            toasts::Toast::new(toasts::Kind::Error, title).description(reason.unwrap_or(LOST)),
        );
    }

    /// The connection dropped: nobody will say what became of the commands on their way. The
    /// steps that waited for one are not sent, and the dialog can be used again.
    pub(crate) fn organize_connection_lost(&mut self) {
        for mut batch in std::mem::take(&mut self.organize.batches) {
            batch
                .refused
                .extend(batch.waiting.drain().map(|(_, id)| id));
            self.batch_done(batch);
        }
        for chain in std::mem::take(&mut self.organize.chains) {
            self.organize_refused(chain.failure, None);
        }
        let options = self.organize.snooze_options.connection_lost();
        let tags = self.hidden_tags_saved();
        if options || tags {
            self.organize_refused(NOT_SAVED, None);
        }
    }

    /// `visibleThreadShells`: the threads that the tag filter keeps out of what lists them. A chat
    /// is never one: nothing in Pluto shows its tags.
    pub(crate) fn tag_hidden_threads(&self) -> HashSet<&str> {
        let config = &self.state.config;
        if !thread_tags::hiding(config) {
            return HashSet::new();
        }
        let threads = &self.state.threads;
        let hidden = thread_tags::hidden_tags(config);
        let hidden = thread_tags::hidden_threads(threads.iter().map(Arc::as_ref), &hidden);
        let hidden = threads
            .iter()
            .filter(|thread| hidden.contains(thread.id.as_str()) && !self.is_chat_thread(thread));
        hidden.map(|thread| thread.id.as_str()).collect()
    }

    /// `createArchivedThreadSnapshotsAtomFamily`: those of `archived`, the server's archived
    /// threads, that the tag filter hides. One that belongs to a hidden thread goes with it.
    pub(crate) fn tag_hidden_archived(&self, archived: &[&Value]) -> HashSet<String> {
        let config = &self.state.config;
        if !thread_tags::hiding(config) {
            return HashSet::new();
        }
        let archived: Vec<Thread> = archived
            .iter()
            .filter_map(|thread| Thread::deserialize(*thread).ok())
            .collect();
        let live = self.state.threads.iter().map(Arc::as_ref);
        let hidden = thread_tags::hidden_tags(config);
        let hidden = thread_tags::hidden_threads(archived.iter().chain(live), &hidden);
        archived
            .iter()
            .filter(|thread| hidden.contains(thread.id.as_str()) && !self.is_chat_thread(thread))
            .map(|thread| thread.id.clone())
            .collect()
    }

    /// Whether the server has what the row `id` of [`Self::organize_rows`] sets; true for any
    /// other row.
    pub(crate) fn has_organize_row(&self, id: &str) -> bool {
        let config = &self.state.config;
        match id {
            "thread-groups" | "thread-group-tint" => thread_groups::supported(config),
            "hide-tagged-threads" => thread_tags::supported(config),
            snooze_settings::ROW => snooze_presets::supported(config),
            _ => true,
        }
    }

    /// Their rows in Settings → General, those that [`Self::has_organize_row`] allows. At a
    /// project's scope the server's show as the environment's: no project overrides them.
    pub(crate) fn organize_rows(&self) -> Vec<Row> {
        let config = &self.state.config;
        let row = |id: &str, title: &str, description: &str, layers, control| Row {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            status: None,
            layers,
            reset: false,
            control,
        };
        let tint = self.client_settings["sidebarThreadGroupTint"] == true;
        let mut rows = vec![
            row(
                "thread-groups",
                "Thread groups",
                "In the sidebar, choose Add to group… or Move to group…. Forks and agent-started threads join automatically. Subagents stay separate.",
                true,
                Control::Switch(thread_groups::enabled(config)),
            ),
            row(
                "thread-group-tint",
                "Group color background",
                "Tint a thread group and its threads with the group's icon color.",
                false,
                Control::Switch(tint),
            ),
            row(
                "hide-tagged-threads",
                "Hide tagged threads",
                "Keep threads with a hidden tag out of the lists. Choose the tags to hide in a thread's Tags… window.",
                true,
                Control::Switch(thread_tags::hiding(config)),
            ),
            Row {
                reset: self.snooze_options_changed(),
                ..row(
                    snooze_settings::ROW,
                    "Snooze options",
                    "Choices in every snooze menu, listed soonest first. Weekdays mean the next one after today.",
                    true,
                    Control::None,
                )
            },
        ];
        rows.retain(|row| self.has_organize_row(&row.id));
        rows
    }

    /// Writes some of [`SAVED`]. The client's copy of the settings changes with the server's
    /// answer, so a refusal leaves nothing to undo.
    pub(crate) fn save_organize_settings(&mut self, what: &str, patch: Value) {
        let key = format!("{SAVE}{what}");
        self.send_request(key, "server.updateSettings", json!({ "patch": patch }));
    }

    /// The answer to [`Self::save_organize_settings`]; true when the reply was one.
    pub(crate) fn organize_settings_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        let Some(what) = key.strip_prefix(SAVE) else {
            return false;
        };
        match result {
            Ok(settings) if self.state.config["settings"].is_object() => {
                for name in SAVED {
                    if let Some(value) = settings.get(name) {
                        self.state.config["settings"][name] = value.clone();
                    }
                }
            }
            Ok(_) => {}
            Err(reason) => self.organize_refused(NOT_SAVED, Some(reason)),
        }
        if what == snooze_settings::SAVE {
            self.organize.snooze_options.answered();
        } else {
            self.hidden_tags_saved();
        }
        true
    }

    /// The menus and dialogs over the list.
    pub(crate) fn organize_overlays(&mut self, ui: &mut eframe::egui::Ui) {
        self.heading_menu(ui);
        self.group_dialog(ui);
        self.tags_dialog(ui);
    }
}
