//! What a rewind can restore on disk (`threadRepositories.ts`'s `rewindFileRestore`,
//! `repositoryRewindCheckpoint`), and what it does to each repository of a task folder, to say it
//! before the press.
//!
//! The server restores repositories only in a task folder: the folder it lays out for a worktree
//! thread of a project that tracks several. It records a repository only when a run changes it, so
//! one can have no snapshot from before the turns undone: it keeps its changes then.
use std::collections::BTreeSet;

use pluto_core::repositories::TaskFolder;
use serde_json::Value;

use super::targets::holds_files;
use crate::model::{Checkpoint, Detail};
use crate::timeline::repository_scope;

/// `rewindFileRestore`'s answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Restores {
    /// Every file of the thread's folder, and the repositories of a task folder.
    Files,
    /// Only the repositories: the project's own folder holds no snapshot.
    Repositories,
}

/// What a rewind that restores does to one repository.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Undone {
    pub(super) name: String,
    /// The files that the turns undone changed in it.
    pub(super) files: usize,
    /// The server did not list them all.
    pub(super) more: bool,
}

/// What the dialog offers and says.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Restore {
    pub(super) offers: Option<Restores>,
    /// The repositories that go back, by name.
    pub(super) back: Vec<Undone>,
    /// Those changed since with nothing recorded before: they stay as they are.
    pub(super) kept: Vec<Undone>,
}

/// Whether a run changed a repository beside the thread's folder: what a rewind restores then
/// depends on whether that folder is a task folder.
pub(super) fn has_repositories(detail: &Detail) -> bool {
    let mut scopes = detail.checkpoint_scopes.iter();
    scopes.any(|scope| scope["repositoryPath"].is_string())
}

impl Restore {
    /// Of a thread that works in a worktree, back to `checkpoint`. `folder` is its task folder, if
    /// it has one.
    pub(super) fn of(
        detail: &Detail,
        checkpoint: &Checkpoint,
        folder: Option<&TaskFolder>,
    ) -> Self {
        if checkpoint.conversation_only == Some(true) {
            return Self::default();
        }
        let turn = checkpoint.app_run_ordinal.unwrap_or(0);
        let mut restore = Self::default();
        if folder.is_some() {
            for scope in &detail.checkpoint_scopes {
                let id = scope["id"].as_str().unwrap_or_default();
                if repository_scope(detail, id).is_some() {
                    restore.add(scope, &recorded(detail, id), turn);
                }
            }
            let name = |undone: &Undone| undone.name.to_lowercase();
            restore.back.sort_by_key(name);
            restore.kept.sort_by_key(name);
        }
        restore.offers = if holds_files(checkpoint) {
            Some(Restores::Files)
        } else if checkpoint.status == "missing"
            && folder.is_some_and(|folder| folder.shares_project)
            && !restore.back.is_empty()
        {
            Some(Restores::Repositories)
        } else {
            None
        };
        restore
    }

    fn add(&mut self, scope: &Value, recorded: &[&Checkpoint], turn: u64) {
        let after = recorded.iter().filter(|c| {
            c.ordinal_within_scope > turn
                && c.status != "stale"
                && (c.status == "ready" || c.run_id.is_some())
        });
        let undone: Vec<&&Checkpoint> = after.collect();
        let restored = restored_to(recorded, turn).is_some();
        if !restored && undone.is_empty() {
            return;
        }
        let files: BTreeSet<&str> = undone
            .iter()
            .flat_map(|c| c.files.iter().map(|file| file.path.as_str()))
            .collect();
        let cwd = scope["cwd"].as_str().unwrap_or_default();
        let folder = cwd.rsplit(['/', '\\']).find(|name| !name.is_empty());
        let repository = Undone {
            name: scope["label"]
                .as_str()
                .filter(|label| !label.is_empty())
                .or(folder)
                .unwrap_or(cwd)
                .to_owned(),
            files: files.len(),
            more: undone.iter().any(|c| c.files_total.is_some()),
        };
        if restored {
            self.back.push(repository);
        } else {
            self.kept.push(repository);
        }
    }
}

fn recorded<'a>(detail: &'a Detail, scope: &str) -> Vec<&'a Checkpoint> {
    let checkpoints = detail.checkpoints.iter();
    checkpoints.filter(|c| c.scope_id == scope).collect()
}

/// `repositoryRewindCheckpoint`: the checkpoint that a rewind to the turn `turn` restores a
/// repository to, given that repository's own. The first snapshot at or after the turn is the
/// turn's, or the baseline taken before the first later run that changed the repository.
fn restored_to<'a>(recorded: &[&'a Checkpoint], turn: u64) -> Option<&'a Checkpoint> {
    let first = recorded
        .iter()
        .filter(|c| c.status == "ready" && c.ordinal_within_scope >= turn)
        .min_by_key(|c| c.ordinal_within_scope)?;
    // A later run's own checkpoint holds that run's changes, not the state before them.
    if first.ordinal_within_scope != turn && first.run_id.is_some() {
        return None;
    }
    // A run whose snapshot failed in between may have changed the repository unrecorded.
    let unrecorded = recorded.iter().any(|c| {
        c.run_id.is_some()
            && matches!(c.status.as_str(), "error" | "missing")
            && c.ordinal_within_scope > turn
            && c.ordinal_within_scope < first.ordinal_within_scope
    });
    (!unrecorded).then_some(*first)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A repository's checkpoint: a run's own, or without one the state before the next run.
    fn checkpoint(scope: &str, ordinal: u64, run: Option<u64>, status: &str) -> Value {
        json!({"id": format!("{scope}{ordinal}"), "scopeId": scope, "status": status,
            "runId": run.map(|run| format!("r{run}")), "ordinalWithinScope": ordinal,
            "files": run.map_or(json!([]), |run| json!([{"path": "same.rs"},
                {"path": format!("{run}.rs")}]))})
    }

    fn detail(checkpoints: &[Value]) -> Detail {
        let scope = |id: &str| {
            json!({"id": id, "cwd": format!("/task/{id}"), "label": id,
                "repositoryPath": format!("/work/{id}")})
        };
        serde_json::from_value(json!({
            "checkpointScopes": [{"id": "s", "cwd": "/task/shop"}, scope("web"), scope("api")],
            "checkpoints": checkpoints}))
        .unwrap()
    }

    fn target(status: &str) -> Checkpoint {
        serde_json::from_value(json!({"id": "c1", "scopeId": "s", "runId": "r1",
            "ordinalWithinScope": 1, "appRunOrdinal": 1, "status": status}))
        .unwrap()
    }

    /// Of a thread whose task folder the server describes as `folder`.
    fn restore_in(detail: &Detail, checkpoint: &Checkpoint, folder: &Value) -> Restore {
        Restore::of(detail, checkpoint, TaskFolder::read(folder).as_ref())
    }

    fn named(repositories: &[Undone]) -> Vec<(&str, usize)> {
        let named = repositories.iter();
        named.map(|r| (r.name.as_str(), r.files)).collect()
    }

    /// `threadRepositories.test.ts`: the turn's own snapshot, or the baseline before a later run.
    #[test]
    fn a_repository_goes_back_to_what_was_recorded_before_the_turns_undone() {
        let back = |checkpoints: &[Value]| {
            let detail = detail(checkpoints);
            let recorded = recorded(&detail, "web");
            restored_to(&recorded, 1).map(|c| c.ordinal_within_scope)
        };
        let at = |ordinal, run, status| checkpoint("web", ordinal, run, status);
        assert_eq!(
            back(&[at(1, Some(1), "ready"), at(3, Some(3), "ready")]),
            Some(1)
        );
        assert_eq!(
            back(&[at(2, None, "ready"), at(3, Some(3), "ready")]),
            Some(2)
        );
        assert_eq!(
            back(&[at(3, Some(3), "ready"), at(2, None, "ready")]),
            Some(2)
        );
        // Only the changes of the later run were recorded, or nothing was.
        assert_eq!(back(&[at(3, Some(3), "ready")]), None);
        assert_eq!(back(&[at(0, None, "ready"), at(2, None, "missing")]), None);
        assert_eq!(back(&[]), None);
        // A run in between may have changed it unrecorded.
        for status in ["error", "missing"] {
            let hidden = [at(2, Some(2), status), at(3, None, "ready")];
            assert_eq!(back(&hidden), None, "{status}");
        }
        let after = [at(2, None, "ready"), at(3, Some(3), "error")];
        assert_eq!(back(&after), Some(2));
    }

    #[test]
    fn a_task_folder_says_which_repositories_go_back_and_which_stay() {
        let detail = detail(&[
            checkpoint("web", 1, None, "ready"),
            checkpoint("web", 2, Some(2), "ready"),
            checkpoint("web", 3, Some(3), "ready"),
            checkpoint("api", 3, Some(3), "ready"),
        ]);
        let linked = json!({"projectIsWorktree": false});
        let restore = restore_in(&detail, &target("missing"), &linked);
        assert_eq!(restore.offers, Some(Restores::Repositories));
        // A file that two turns changed counts once.
        assert_eq!(named(&restore.back), [("web", 3)]);
        assert_eq!(named(&restore.kept), [("api", 2)]);

        // The project's folder has its own snapshot: everything goes back.
        let restore = restore_in(
            &detail,
            &target("ready"),
            &json!({"projectIsWorktree": true}),
        );
        assert_eq!(restore.offers, Some(Restores::Files));
        assert_eq!(named(&restore.back), [("web", 3)]);
        // A repository of its own whose snapshot is missing restores nothing.
        let own = json!({"projectIsWorktree": true});
        assert_eq!(restore_in(&detail, &target("missing"), &own).offers, None);
        assert_eq!(restore_in(&detail, &target("error"), &linked).offers, None);
    }

    /// The turns that an earlier rewind undid are no longer in the conversation.
    #[test]
    fn what_an_earlier_rewind_undid_is_not_counted_again() {
        let detail = detail(&[
            checkpoint("web", 1, None, "ready"),
            checkpoint("web", 2, Some(2), "ready"),
            checkpoint("web", 3, Some(3), "stale"),
            checkpoint("api", 3, Some(3), "stale"),
        ]);
        let linked = json!({"projectIsWorktree": false});
        let restore = restore_in(&detail, &target("missing"), &linked);
        assert_eq!(named(&restore.back), [("web", 2)]);
        assert_eq!(named(&restore.kept), []);
    }

    /// The server leaves the repositories of any other folder alone.
    #[test]
    fn repositories_stay_outside_a_task_folder() {
        let detail = detail(&[
            checkpoint("web", 1, None, "ready"),
            checkpoint("web", 2, Some(2), "ready"),
        ]);
        assert!(has_repositories(&detail));
        for folder in [Value::Null, json!("none"), json!([])] {
            let restore = restore_in(&detail, &target("missing"), &folder);
            assert_eq!(restore, Restore::default(), "{folder}");
            let restore = restore_in(&detail, &target("ready"), &folder);
            assert_eq!(restore.offers, Some(Restores::Files));
            assert!(restore.back.is_empty() && restore.kept.is_empty());
        }
    }

    /// Scopes and checkpoints are kept as sent, so any field can be absent or of another type.
    #[test]
    fn what_says_little_still_has_a_name() {
        let detail: Detail = serde_json::from_value(json!({
            "checkpointScopes": [{"id": "s"}, {"repositoryPath": "/work/none"},
                {"id": "w", "repositoryPath": "/work/w", "label": "", "cwd": "/task/w/"}],
            "checkpoints": [{"id": "w1", "scopeId": "w", "runId": "r2", "status": "ready",
                "ordinalWithinScope": 2, "filesTotal": {"count": 9, "additions": 1,
                    "deletions": 1}, "files": [{"path": "a"}]}]}))
        .unwrap();
        let folder = json!({"projectIsWorktree": "yes"});
        let restore = restore_in(&detail, &target("missing"), &folder);
        assert_eq!(restore.offers, None);
        assert_eq!(
            restore.kept,
            [Undone {
                name: "w".into(),
                files: 1,
                more: true
            }]
        );
        let nothing = Detail::default();
        assert!(!has_repositories(&nothing));
        let restore = restore_in(&nothing, &target("missing"), &json!({}));
        assert_eq!(restore, Restore::default());
    }
}
