//! The rules by which the server deletes: worktrees, browser captures, logs and usage history.
//!
//! The server starts a cleanup at each change of a rule. So one that is turned on, or that deletes
//! more than before, waits for a button that says what goes; one that deletes less is saved at
//! once. T3's `RetentionControl` holds an age in the same way, but saves it as its row is left.

use std::sync::Arc;

use eframe::egui::{Galley, Pos2, Rect, Ui, Vec2};
use serde_json::{Value, json};

use super::{UNLIMITED, at};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::providers::add_instance::{Kind, dialog_button};
use crate::ui::settings::{Control, Row, RowAction, default_server_setting};
use crate::ui::widgets;

/// The longest age that a day count goes up to; a longer one that was set elsewhere stays.
const MOST_DAYS: i64 = 3650;
const USAGE_HISTORY: &str = "usageHistoryRetentionDays";
/// The button and the row's own padding under it.
const CONFIRM: f32 = 32.0;
const CONFIRM_GAP: f32 = 12.0;

/// What a rule chooses.
enum Rule {
    /// Whether these are deleted.
    When(&'static str),
    /// After how many days; `least` of them, `first` when it is turned on.
    After {
        what: &'static str,
        least: i64,
        first: i64,
    },
    /// Which local changes keep a worktree.
    Keep,
}

struct Deletion {
    /// Its row's.
    id: &'static str,
    /// Where its setting is.
    path: &'static str,
    title: &'static str,
    /// Empty for `Keep`, which says what its choice means.
    description: &'static str,
    rule: Rule,
}

const fn days(what: &'static str) -> Rule {
    Rule::After {
        what,
        least: 1,
        first: 8,
    }
}

const DELETIONS: [Deletion; 9] = [
    Deletion {
        id: "worktreeOnDelete",
        path: "storageCleanup.worktreeOnDelete",
        title: "Delete worktrees with deleted threads",
        description: "Remove unused worktrees when active or archived threads are deleted. Worktrees with local changes are kept.",
        rule: Rule::When("worktrees of deleted threads"),
    },
    Deletion {
        id: "worktreeAfterDays",
        path: "storageCleanup.worktreeAfterDays",
        title: "Delete inactive worktrees",
        description: "Remove worktrees after their threads have been inactive for this many days. Branches and thread history are kept.",
        rule: days("worktrees inactive for"),
    },
    Deletion {
        id: "worktreeOnMerge",
        path: "storageCleanup.worktreeOnMerge",
        title: "Delete merged worktrees",
        description: "Remove worktrees whose pull request is merged and whose commits are included in the default branch.",
        rule: Rule::When("merged worktrees"),
    },
    Deletion {
        id: "worktreeUnchanged",
        path: "storageCleanup.worktreeUnchanged",
        title: "Delete unchanged worktrees",
        description: "Remove worktrees with no commits beyond the default branch.",
        rule: Rule::When("unchanged worktrees"),
    },
    Deletion {
        id: "worktreeSettledAfterDays",
        path: "storageCleanup.worktreeSettledAfterDays",
        title: "Delete settled worktrees",
        description: "Remove worktrees this many days after their thread settles. Set 0 days to remove them at the next cleanup. Branches and thread history are kept.",
        rule: Rule::After {
            what: "worktrees settled for",
            least: 0,
            first: 8,
        },
    },
    Deletion {
        id: "worktreeKeepWhen",
        path: "storageCleanup.worktreeKeepWhen",
        title: "Keep worktrees with local changes",
        description: "",
        rule: Rule::Keep,
    },
    Deletion {
        id: "browserArtifactsAfterDays",
        path: "storageCleanup.browserArtifactsAfterDays",
        title: "Delete old browser artifacts",
        description: "Delete saved browser captures after this many days. Older capture links will no longer open.",
        rule: days("browser captures older than"),
    },
    Deletion {
        id: "logsAfterDays",
        path: "storageCleanup.logsAfterDays",
        title: "Delete old rotated logs",
        description: "Delete inactive rotated log files after this many days. Current logs are kept.",
        rule: days("rotated logs older than"),
    },
    Deletion {
        id: "usage-history-retention",
        path: USAGE_HISTORY,
        title: "Delete old usage history",
        description: "Forget what the Usage page counted after this many days. Some agents delete their own history sooner, Claude Code after 30 days: what is deleted here cannot be counted again.",
        rule: Rule::After {
            what: "usage history older than",
            least: 1,
            first: 92,
        },
    },
];

/// `KEEP_WHEN_LABELS`, from the one that keeps the most: its value, its label, what it means for
/// the files that Git ignores, and what goes with it that goes with none before it.
const KEEP_WHEN: [(&str, &str, &str, &str); 3] = [
    (
        "any-local-files",
        "Any local files",
        "Includes ignored files, except node_modules.",
        "worktrees without local files",
    ),
    (
        "uncommitted-changes",
        "Uncommitted changes",
        "Keeps edits and untracked files. Deletes ignored files, including .env.",
        "ignored files with worktrees",
    ),
    (
        "tracked-changes",
        "Edited tracked files",
        "Deletes untracked and ignored files, including .env.",
        "untracked and ignored files with worktrees",
    ),
];

/// The place of a choice in `KEEP_WHEN`; none for a later server's own.
fn kept(value: &Value) -> Option<usize> {
    KEEP_WHEN.iter().position(|(name, ..)| value == name)
}

/// A rule that the user changed so that it deletes more, until it is confirmed.
pub(crate) struct Waiting {
    wanted: Value,
    /// What it was then. A change made elsewhere since ends the wait: the button would no longer
    /// say what goes.
    over: Value,
}

impl Deletion {
    fn of(id: &str) -> Option<&'static Self> {
        DELETIONS.iter().find(|deletion| deletion.id == id)
    }

    fn saved(&self, settings: &Value) -> Value {
        let saved = at(settings, self.path).cloned().unwrap_or_default();
        match self.rule {
            Rule::Keep if saved.is_null() => json!(KEEP_WHEN[1].0),
            _ => saved,
        }
    }

    /// The value of a rule that deletes nothing.
    fn off(&self) -> Value {
        match self.rule {
            Rule::When(_) => json!(false),
            _ if self.path == USAGE_HISTORY => json!(UNLIMITED),
            _ => Value::Null,
        }
    }

    /// Whether `next` deletes what `now` keeps.
    fn deletes_more(&self, now: &Value, next: &Value) -> bool {
        match self.rule {
            Rule::When(_) => *next == true && *now != true,
            Rule::After { .. } => next
                .as_i64()
                .is_some_and(|next| now.as_i64().is_none_or(|now| next < now)),
            Rule::Keep => kept(now).is_none_or(|now| kept(next) > Some(now)),
        }
    }

    /// The button that saves `value`.
    fn button(&self, value: &Value) -> String {
        let what = match self.rule {
            Rule::When(what) => what.to_owned(),
            Rule::After { what, .. } => match value.as_i64().unwrap_or_default() {
                0 => "all settled worktrees".into(),
                1 => format!("{what} 1 day"),
                days => format!("{what} {days} days"),
            },
            Rule::Keep => kept(value).map_or("", |kept| KEEP_WHEN[kept].3).into(),
        };
        format!("Save and delete {what}")
    }

    /// The value that `action` asks for; none for one that asks for nothing.
    fn wanted(&self, action: &RowAction) -> Option<Value> {
        Some(match (action, &self.rule) {
            (RowAction::Toggle(false), _) => self.off(),
            (RowAction::Toggle(true), Rule::When(_)) => json!(true),
            (RowAction::Toggle(true), Rule::After { first, .. }) => json!(first),
            (RowAction::Number(days), Rule::After { least, .. }) => json!(days.max(least)),
            (RowAction::Select(value), Rule::Keep) => json!(value),
            (RowAction::Reset, _) if self.path == USAGE_HISTORY => {
                default_server_setting(USAGE_HISTORY)
            }
            _ => return None,
        })
    }
}

impl App {
    /// The rows of these rules, each as the user left it.
    pub(crate) fn deletion_rows(&self, ids: &[&str]) -> Vec<Row> {
        let deletions = DELETIONS.iter().filter(|d| ids.contains(&d.id));
        deletions.map(|d| self.deletion_row(d)).collect()
    }

    fn deletion_row(&self, deletion: &Deletion) -> Row {
        let saved = deletion.saved(&self.state.config["settings"]);
        let waiting = self.waiting_deletion(deletion);
        let shown = waiting.unwrap_or(&saved);
        let mut description = deletion.description;
        let control = match deletion.rule {
            Rule::When(_) => Control::Switch(*shown == true),
            Rule::After { .. } => Control::Retention(shown.as_i64()),
            Rule::Keep => {
                description = kept(shown).map_or("", |kept| KEEP_WHEN[kept].2);
                let options = KEEP_WHEN.iter().map(|k| (k.0.into(), k.1.into()));
                Control::Select {
                    value: shown.as_str().unwrap_or_default().to_owned(),
                    options: options.collect(),
                    width: 208.0,
                    icon: None,
                }
            }
        };
        Row {
            id: deletion.id.into(),
            title: deletion.title.into(),
            description: description.into(),
            status: None,
            layers: false,
            reset: deletion.path == USAGE_HISTORY && saved != default_server_setting(USAGE_HISTORY),
            control: match waiting {
                Some(wanted) => Control::Unconfirmed {
                    control: Box::new(control),
                    confirm: deletion.button(wanted),
                },
                None => control,
            },
        }
    }

    /// What waits to be confirmed for a rule. A project's page shows the environment's rules as
    /// they are, for nothing changes them there.
    fn waiting_deletion(&self, deletion: &Deletion) -> Option<&Value> {
        let waiting = self.unsaved_settings.deletions.get(deletion.id)?;
        (!self.is_project_scope()).then_some(&waiting.wanted)
    }

    /// Does `action` on the row of a rule; false for another row.
    pub(super) fn apply_deletion_row(&mut self, id: &str, action: &RowAction) -> bool {
        let Some(deletion) = Deletion::of(id) else {
            return false;
        };
        let waiting = self.unsaved_settings.deletions.remove(id);
        if matches!(action, RowAction::Click) {
            if let Some(waiting) = waiting {
                self.save_server_setting(deletion.path, waiting.wanted);
            }
            return true;
        }
        let Some(wanted) = deletion.wanted(action) else {
            return true;
        };
        let over = deletion.saved(&self.state.config["settings"]);
        if deletion.deletes_more(&over, &wanted) {
            let waiting = Waiting { wanted, over };
            self.unsaved_settings.deletions.insert(id.into(), waiting);
        } else if wanted != over {
            self.save_server_setting(deletion.path, wanted);
        }
        true
    }

    /// Gives up the rules that wait and what is typed in their day counts; false when there is
    /// nothing to give up.
    pub(crate) fn give_up_deletions(&mut self) -> bool {
        let mut any = !self.unsaved_settings.deletions.is_empty();
        self.unsaved_settings.deletions.clear();
        for deletion in &DELETIONS {
            let typed = self.edit_key(deletion.id);
            any |= self.settings_edits.remove(&typed).is_some();
        }
        any
    }

    /// Ends the wait of the rules that were changed elsewhere meanwhile.
    pub(super) fn settle_deletions(&mut self) {
        let settings = &self.state.config["settings"];
        let deletions = &mut self.unsaved_settings.deletions;
        deletions.retain(|id, waiting| {
            Deletion::of(id).is_some_and(|deletion| deletion.saved(settings) == waiting.over)
        });
    }

    /// The least and the most that the day count of a rule's row takes.
    pub(crate) fn day_bounds(&self, id: &str) -> (i64, i64) {
        let Some(deletion) = Deletion::of(id) else {
            return (1, MOST_DAYS);
        };
        let saved = deletion.saved(&self.state.config["settings"]);
        let least = match deletion.rule {
            Rule::After { least, .. } => least,
            _ => 1,
        };
        (least, saved.as_i64().unwrap_or_default().max(MOST_DAYS))
    }

    /// The line under a rule that waits, on what [`confirm_height`] adds to its row: what a save
    /// does, and the buttons that save or give up.
    pub(crate) fn confirm_deletion(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        id: &str,
        confirm: &str,
    ) -> Option<RowAction> {
        let line = Confirm::of(ui, area.width(), confirm);
        let mut ui = ui.new_child(eframe::egui::UiBuilder::new().max_rect(area).id_salt(id));
        let mut button = |place: Rect, label: &str, kind: Kind| {
            dialog_button(
                &mut ui,
                place.translate(area.min.to_vec2()),
                label,
                None,
                kind,
            )
        };
        let saved = button(line.save, confirm, Kind::Primary);
        if button(line.cancel, "Cancel", Kind::Outline) {
            self.unsaved_settings.deletions.remove(id);
        }
        ui.painter().galley(
            area.min + Vec2::new(0.0, line.warning_top),
            line.warning,
            theme::warning(),
        );
        saved.then_some(RowAction::Click)
    }
}

/// The line under a rule that waits, laid out from its corner: the warning beside the buttons, or
/// above them, and one button above the other, where there is no room.
struct Confirm {
    warning: Arc<Galley>,
    warning_top: f32,
    save: Rect,
    cancel: Rect,
    height: f32,
}

impl Confirm {
    fn of(ui: &Ui, width: f32, confirm: &str) -> Self {
        let warning = widgets::galley(
            ui,
            "Once this is saved, the server may delete at once.",
            font(12.0, Weight::Regular),
            theme::warning(),
            16.0,
            width,
        );
        let medium = font(14.0, Weight::Medium);
        let label = |label: &str| {
            let color = theme::foreground();
            widgets::galley(ui, label, medium.clone(), color, 20.0, width - 24.0).size()
        };
        let size = |label: Vec2| Vec2::new((label.x + 24.0).ceil(), label.y + CONFIRM - 20.0);
        let (save, cancel) = (size(label(confirm)), size(label("Cancel")));
        let buttons = cancel.x + 8.0 + save.x;
        let (warning_top, top) = if warning.size().x + 8.0 + buttons <= width {
            (8.0, 0.0)
        } else {
            (0.0, warning.size().y + 8.0)
        };
        let save = Rect::from_min_size(Pos2::new(width - save.x, top), save);
        let cancel_at = if buttons <= width {
            Pos2::new(save.left() - 8.0 - cancel.x, top)
        } else {
            Pos2::new(width - cancel.x, save.bottom() + 8.0)
        };
        let cancel = Rect::from_min_size(cancel_at, cancel);
        Self {
            warning,
            warning_top,
            save,
            cancel,
            height: save.bottom().max(cancel.bottom()),
        }
    }
}

/// What the line of a rule that waits adds to its row, `width` wide.
pub(crate) fn confirm_height(ui: &Ui, width: f32, confirm: &str) -> f32 {
    Confirm::of(ui, width, confirm).height + CONFIRM_GAP
}
