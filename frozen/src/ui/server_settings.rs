//! Settings of the server that take one plain control, added to the pages `settings.rs` and
//! `providers.rs` draw: a row for each that the connected server has, none for one it lacks.
//!
//! A change shows at once and is confirmed by the server's answer. A refusal is said, and the
//! setting shows again what the server last told. `deletions` holds the rules by which the server
//! deletes, which take a confirmation first.

mod deletions;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};

use eframe::egui::{self, CornerRadius, Rect, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::server_settings as wire;
use serde_json::{Value, json};

use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::chat::mcp_sign_in::LOST;
use crate::ui::settings::{Control, Row, RowAction, default_server_setting};
use crate::ui::settings_scope::is_project_scoped;
use crate::ui::toasts::{Kind, Toast};
use crate::ui::widgets;
pub(crate) use deletions::confirm_height;

const REQUEST: &str = "server-settings:";
/// `usageHistoryRetentionDays` without an end.
const UNLIMITED: &str = "unlimited";

/// The section that a row belongs to.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Place {
    Organization,
    Behavior,
    Projects,
    TextGeneration,
    /// The Source Control page's defaults.
    Repositories,
    /// The Storage page's rules for worktrees.
    Worktrees,
    /// Its artifacts and logs.
    History,
    /// The Providers page's last section.
    Providers,
}

/// A setting that is on or off.
struct Switch {
    place: Place,
    id: &'static str,
    key: &'static str,
    title: &'static str,
    description: &'static str,
    /// What the server must say it can do, beside having the setting.
    capability: Option<&'static str>,
}

const SWITCHES: [Switch; 8] = [
    Switch {
        place: Place::Organization,
        id: "keep-threads-with-pull-requests",
        key: "sidebarAutoSettleKeepPullRequests",
        title: "Keep threads with a PR",
        description: "Inactivity does not settle threads with a pull request. Merge and close still do.",
        capability: Some("threadAutoSettlementScope"),
    },
    Switch {
        place: Place::Behavior,
        id: "auto-resume-limited-threads",
        key: "autoResumeLimitedThreads",
        title: "Resume after usage limits",
        description: "Automatically resume threads when their usage limits reset. You can cancel auto-resume in each thread.",
        capability: None,
    },
    Switch {
        place: Place::Behavior,
        id: "snooze-limited-threads",
        key: "snoozeLimitedThreads",
        title: "Snooze until limits reset",
        description: "Snooze threads until their usage limits reset. Enable auto-resume to continue the agent after the reset.",
        capability: None,
    },
    Switch {
        place: Place::Behavior,
        id: "keep-awake-while-agents-work",
        key: "keepAwakeWhileAgentsWork",
        title: "Keep awake while agents work",
        description: "Stop the computer from going to sleep while agents are working, and let it sleep once they finish. Closing a laptop lid still puts it to sleep.",
        capability: None,
    },
    Switch {
        place: Place::Projects,
        id: "fast-worktree-checkout",
        key: "fastWorktreeCheckout",
        title: "Fast worktree checkout",
        description: "On a Mac, clone new worktrees from a checkout cached in the server's home folder instead of writing every file. Uses Git's normal checkout when it can't. Turning it off deletes the cache.",
        capability: Some("fastWorktreeCheckout"),
    },
    // Off at first, unlike upstream: what it costs is said before it is paid.
    Switch {
        place: Place::TextGeneration,
        id: "prompt-suggestions",
        key: "promptSuggestionsEnabled",
        title: "Suggest next prompt",
        description: "Show a predicted next message in the empty composer after a turn, for providers that support it. Tab uses it. The agent makes one after every turn, in every thread: each is an extra cached request on your plan. Open threads may need a restart to pick up a change.",
        capability: None,
    },
    Switch {
        place: Place::Repositories,
        id: "remove-agent-credits-on-merge",
        key: "removeAgentCreditsOnMerge",
        title: "Remove agent credits when merging",
        description: "Remove recognized agent credit lines from merge and squash messages on hosts that support it, keeping human co-authors. Includes auto-merge. Excludes merge queues, stack merges, and existing commits.",
        capability: None,
    },
    Switch {
        place: Place::Providers,
        id: "background-compaction",
        key: "backgroundCompactionEnabled",
        title: "Background compaction",
        description: "Prepare context while the agent works with Codex, Claude, Pi, OpenCode 1.x. For OpenCode 2.3.1+, changes apply the next time the server starts it. Codex requires remote compaction v2 and applies changes on the next turn.",
        capability: None,
    },
];

/// `IDLE_COMPACTION_MODE_LABELS`.
const IDLE_MODES: [(&str, &str); 3] = [
    (wire::ON_RETURN, "When you return"),
    (
        wire::BEFORE_CACHE_EXPIRES,
        "Before the cache expires (beta)",
    ),
    (wire::NEVER, "Never"),
];

/// `BranchNamingMode`.
const BRANCH_NAMING: [(&str, &str); 3] = [
    ("static", "Static prefix"),
    ("semantic", "Semantic prefix"),
    ("custom", "Custom instructions"),
];

/// The height of a text area: four lines and its padding.
const LINES: f32 = 4.0 * 20.0 + 16.0;
/// The gap above it, and the row's own padding under it.
const LINES_GAP: f32 = 12.0;

/// A label for `format_value`: how a project's inheritance names a value of these settings.
pub(crate) fn value_label(key: &str, value: &str) -> Option<String> {
    let of = |list: &[(&str, &str)]| {
        let found = list.iter().find(|(name, _)| *name == value);
        found.map(|(_, label)| (*label).to_owned())
    };
    match key {
        "branchNamingMode" => of(&BRANCH_NAMING),
        // Whole paragraphs do not fit there.
        "threadTitleInstructions" | "branchNameInstructions" if !value.is_empty() => {
            Some("Custom instructions".into())
        }
        _ => None,
    }
}

/// What the server has not confirmed yet, and what the user has not finished.
#[derive(Default)]
pub(crate) struct Unsaved {
    /// The changes on their way, by the path of their setting.
    changes: BTreeMap<String, Change>,
    /// The rules that wait to be confirmed, by their row.
    deletions: HashMap<String, deletions::Waiting>,
    /// What is typed in the text areas, by [`App::edit_key`]. The settings closed over one, its
    /// text is there at the next visit.
    texts: HashMap<String, String>,
    /// The page that was last drawn.
    page: Option<usize>,
}

struct Change {
    /// The requests on their way that write the setting.
    awaited: u32,
    shown: Value,
    /// What the server last told of it.
    told: Value,
}

/// The setting at `path`: a key, or a key and that of a field in it (`storageCleanup.logsAfterDays`).
fn at<'a>(settings: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(settings, |value, key| value.get(key))
}

/// Puts a setting's value in the client's copy; none when the server had none.
fn put(settings: &mut Value, path: &str, value: Value) {
    let (place, key) = match path.split_once('.') {
        None => (Some(settings), path),
        Some((group, key)) => {
            let groups = settings.as_object_mut();
            let group = groups.map(|groups| groups.entry(group).or_insert_with(|| json!({})));
            (group, key)
        }
    };
    if let Some(place) = place.and_then(Value::as_object_mut) {
        if value.is_null() {
            place.remove(key);
        } else {
            place.insert(key.to_owned(), value);
        }
    }
}

impl App {
    /// Whether a page shows the row `id` of this module: the server has its setting, and can apply
    /// it. The settings' search follows the same rule.
    pub(crate) fn shows_server_row(&self, id: &str) -> bool {
        let settings = &self.state.config["settings"];
        let has = |key: &str| settings.get(key).is_some();
        let naming =
            |mode: &str| has("branchNamingMode") && self.scoped_setting("branchNamingMode") == mode;
        match id {
            "compact-idle-threads" => wire::idle_compaction(settings).is_some(),
            "thread-title-instructions" => has("threadTitleInstructions"),
            "worktree-branch-naming" => has("branchNamingMode"),
            "worktree-branch-prefix" => naming("static"),
            "worktree-branch-instructions" => naming("custom"),
            "worktreeSettledAfterDays" => self.capability("settledWorktreeCleanup"),
            "worktreeKeepWhen" => self.capability("storageCleanupRun"),
            "storage-worktrees-location" => self.capability("worktreesDirectory"),
            "usage-history-retention" => has("usageHistoryRetentionDays"),
            _ => SWITCHES.iter().any(|switch| {
                // It says nothing while inactivity settles no thread.
                let idle = switch.key == "sidebarAutoSettleKeepPullRequests"
                    && self.scoped_setting("sidebarAutoSettleAfterDays").is_null();
                let able = switch.capability.is_none_or(|name| self.capability(name));
                switch.id == id && has(switch.key) && able && !idle
            }),
        }
    }

    /// The rows of `place` whose settings the server has.
    pub(crate) fn server_rows(&self, place: Place) -> Vec<Row> {
        let settings = &self.state.config["settings"];
        // The Providers page is the environment's, whatever the scope chosen on the others.
        let scoped = |key: &str| match place {
            Place::Providers => settings[key].clone(),
            _ => self.scoped_setting(key),
        };
        let row = |id: &str, title: &str, description: &str, reset: bool, control: Control| Row {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            status: None,
            layers: !matches!(place, Place::Providers | Place::Worktrees),
            reset,
            control,
        };
        let text = |key: &str| scoped(key).as_str().unwrap_or_default().to_owned();
        let is_changed = |key: &str| scoped(key) != default_server_setting(key);

        let mut rows = Vec::new();
        if place == Place::Providers
            && let Some(mode) = wire::idle_compaction(settings)
        {
            let modes = wire::reads_idle_compaction_modes(settings);
            // A server from before the modes cannot store "Never".
            let offered = IDLE_MODES.iter().filter(|m| modes || m.0 != wire::NEVER);
            rows.push(row(
                "compact-idle-threads",
                "Compact idle threads",
                "When to compact an idle Claude thread over 200,000 tokens: after you return, just before its prompt cache expires, or never. Each Claude provider can override this.",
                mode != wire::ON_RETURN,
                Control::Select {
                    value: mode,
                    options: offered.map(|m| (m.0.into(), m.1.into())).collect(),
                    width: 256.0,
                    icon: None,
                },
            ));
        }
        for switch in SWITCHES.iter().filter(|switch| switch.place == place) {
            rows.push(row(
                switch.id,
                switch.title,
                switch.description,
                is_changed(switch.key),
                Control::Switch(scoped(switch.key) == true),
            ));
        }
        match place {
            Place::TextGeneration => rows.push(row(
                "thread-title-instructions",
                "Thread title instructions",
                "Appended to the prompt for new and regenerated thread titles.",
                is_changed("threadTitleInstructions"),
                Control::Lines {
                    value: text("threadTitleInstructions"),
                    placeholder: "Keep titles to a few words. Lead with the main subject.",
                },
            )),
            Place::Repositories => {
                let mode = text("branchNamingMode");
                rows.push(Row {
                    status: (mode == "semantic").then(|| {
                        "The model chooses a prefix that describes the work, such as feat/add-search or fix/login-timeout.".into()
                    }),
                    ..row(
                        "worktree-branch-naming",
                        "Worktree branch naming",
                        "Choose how new worktree branches are named from your first message.",
                        is_changed("branchNamingMode"),
                        Control::Select {
                            value: mode.clone(),
                            options: BRANCH_NAMING
                                .iter()
                                .map(|m| (m.0.into(), m.1.into()))
                                .collect(),
                            width: 192.0,
                            icon: None,
                        },
                    )
                });
                rows.push(row(
                    "worktree-branch-prefix",
                    "Branch prefix",
                    "For example, t3 or t3/ produces t3/add-search. Leave empty for no prefix.",
                    is_changed("branchNamePrefix"),
                    Control::Field {
                        value: text("branchNamePrefix"),
                        placeholder: "No prefix".into(),
                        width: 192.0,
                    },
                ));
                rows.push(row(
                    "worktree-branch-instructions",
                    "Branch naming instructions",
                    "Appended to the naming prompt. The model returns the complete branch name; no prefix or suffix is added.",
                    is_changed("branchNameInstructions"),
                    Control::Lines {
                        value: text("branchNameInstructions"),
                        placeholder: "Use julius/ followed by the issue ID and a short description.",
                    },
                ));
            }
            Place::Worktrees => {
                rows.extend(self.deletion_rows(&["worktreeSettledAfterDays", "worktreeKeepWhen"]));
                rows.push(row(
                    "storage-worktrees-location",
                    "Worktree location",
                    "Folder where new worktrees are created, on any drive, such as ~/worktrees. Existing worktrees stay where they are. Leave empty to use the server's home folder.",
                    is_changed("worktreesDirectory"),
                    Control::Field {
                        value: text("worktreesDirectory"),
                        placeholder: "Default".into(),
                        width: 288.0,
                    },
                ));
            }
            Place::History => rows.extend(self.deletion_rows(&["usage-history-retention"])),
            _ => {}
        }
        rows.retain(|row| self.shows_server_row(&row.id));
        rows
    }

    /// Does `action` on a row of [`Self::server_rows`]; false for another row.
    pub(crate) fn apply_server_row(&mut self, id: &str, action: &RowAction) -> bool {
        use RowAction::{Reset, Select, Text, Toggle};
        if self.apply_deletion_row(id, action) {
            return true;
        }
        let key = match id {
            "compact-idle-threads" => {
                let mode = match action {
                    Select(mode) => mode.as_str(),
                    Reset => wire::ON_RETURN,
                    _ => return true,
                };
                let settings = &self.state.config["settings"];
                let (key, value) = wire::idle_compaction_change(settings, mode);
                self.save_server_setting(key, value);
                return true;
            }
            "thread-title-instructions" => "threadTitleInstructions",
            "worktree-branch-naming" => "branchNamingMode",
            "worktree-branch-prefix" => "branchNamePrefix",
            "worktree-branch-instructions" => "branchNameInstructions",
            "storage-worktrees-location" => "worktreesDirectory",
            _ => match SWITCHES.iter().find(|switch| switch.id == id) {
                Some(switch) => switch.key,
                None => return false,
            },
        };
        let value = match action {
            Toggle(on) => json!(on),
            Select(value) | Text(value) => json!(value),
            Reset => default_server_setting(key),
            _ => return true,
        };
        if self.is_project_scope() && is_project_scoped(key) {
            self.write_project_override(key, value);
        } else {
            self.save_server_setting(key, value);
        }
        true
    }

    /// Writes a setting of the environment, that alone: another client may have changed those
    /// beside it.
    pub(crate) fn save_server_setting(&mut self, path: &'static str, value: Value) {
        let settings = &mut self.state.config["settings"];
        let unsaved = self.unsaved_settings.changes.entry(path.to_owned());
        let unsaved = unsaved.or_insert_with(|| Change {
            awaited: 0,
            shown: Value::Null,
            told: at(settings, path).cloned().unwrap_or_default(),
        });
        unsaved.awaited += 1;
        unsaved.shown = value.clone();
        put(settings, path, value.clone());
        let keys = path.rsplit('.');
        let patch = keys.fold(value, |value, key| json!({key: value}));
        self.send_request(
            format!("{REQUEST}{path}"),
            "server.updateSettings",
            json!({"patch": patch}),
        );
    }

    /// The server's answer to [`Self::save_server_setting`]: its settings, or why it refused.
    pub(crate) fn server_settings_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        let Some(path) = key.strip_prefix(REQUEST) else {
            return false;
        };
        let changes = &mut self.unsaved_settings.changes;
        if let Some(change) = changes.get_mut(path) {
            change.awaited -= 1;
            if let Ok(answer) = result {
                change.told = at(answer, path).unwrap_or(&change.shown).clone();
            }
            // Until the last one is answered, what was chosen last stays shown.
            if change.awaited == 0
                && let Some(change) = changes.remove(path)
            {
                put(&mut self.state.config["settings"], path, change.told);
            }
        }
        if let Err(error) = result {
            let toast = Toast::new(Kind::Error, "Couldn't save the setting").description(error);
            self.toasts.add(toast);
        }
        true
    }

    /// The server told its settings while changes are on their way: those stay shown.
    pub(crate) fn server_settings_told(&mut self) {
        let settings = &mut self.state.config["settings"];
        for (path, change) in &mut self.unsaved_settings.changes {
            change.told = at(settings, path).cloned().unwrap_or_default();
            put(settings, path, change.shown.clone());
        }
    }

    /// The connection dropped: nothing tells whether the changes on their way arrived, until the
    /// server gives its settings again.
    pub(crate) fn server_settings_lost(&mut self) {
        let lost = std::mem::take(&mut self.unsaved_settings.changes);
        if lost.is_empty() {
            return;
        }
        for (path, change) in lost {
            put(&mut self.state.config["settings"], &path, change.told);
        }
        self.toasts.notice(Kind::Warning, LOST.into());
    }

    /// The key of what is typed in the row `id`: a project and the environment each have their own.
    pub(crate) fn edit_key(&self, id: &str) -> String {
        match self.settings_project_ref() {
            Some(project) => format!("{id}\0{}", project.id),
            None => id.to_owned(),
        }
    }

    /// After each frame. Another page is shown, or none: what is typed in the last one's fields
    /// goes, and so do the rules that waited there. What the suggestions' setting turned on or off
    /// follows it.
    pub(crate) fn settle_server_settings(&mut self) {
        self.follow_suggestions();
        if self.unsaved_settings.page != self.settings_page {
            self.unsaved_settings.page = self.settings_page;
            self.unsaved_settings.deletions.clear();
            self.settings_edits.clear();
        }
        self.settle_deletions();
    }

    /// The text area under a row, saved when it loses the keyboard. `area` is what
    /// [`lines_height`] asked for.
    pub(crate) fn settings_lines(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        row: &Row,
        value: &str,
        placeholder: &str,
    ) -> Option<RowAction> {
        let field = Rect::from_min_size(area.min, Vec2::new(area.width(), LINES));
        let stroke = Stroke::new(1.0, theme::input());
        let (radius, fill) = (CornerRadius::same(10), theme::control_surface());
        ui.painter()
            .rect(field, radius, fill, stroke, StrokeKind::Inside);
        let inner = field.shrink2(Vec2::new(10.0, 8.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        // Only what is typed is kept: the field follows the server as long as it is left alone.
        let key = self.edit_key(&row.id);
        let draft = self.unsaved_settings.texts.get(&key);
        let mut text = draft.cloned().unwrap_or_else(|| value.to_owned());
        let regular = font(14.0, Weight::Regular);
        let response = egui::ScrollArea::vertical()
            .id_salt(("settings-lines-scroll", &key))
            .max_height(inner.height())
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .id_salt(("settings-lines", &key))
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .font(regular.clone())
                        .text_color(theme::foreground())
                        .desired_width(inner.width())
                        .desired_rows(4),
                )
            })
            .inner;
        widgets::name_field(&response, &row.title);
        if text.is_empty() {
            let muted = theme::muted_foreground();
            widgets::text(ui, inner.min, placeholder, regular, muted, 20.0);
        }
        if response.changed() {
            let texts = &mut self.unsaved_settings.texts;
            texts.insert(key.clone(), text.clone());
        }
        if !response.lost_focus() {
            return None;
        }
        self.unsaved_settings.texts.remove(&key)?;
        let text = text.trim();
        (text != value).then(|| RowAction::Text(text.to_owned()))
    }
}

/// What a row's text area adds to its height.
pub(crate) fn lines_height() -> f32 {
    LINES + LINES_GAP
}
