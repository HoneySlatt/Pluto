//! What a run changed, in the thread's own folder and in each repository the project tracks
//! (`client-runtime`'s `state/threadCheckpoints.ts` and `state/threadRepositories.ts`).
//!
//! The server records one checkpoint a run for the thread's folder, and one more for each tracked
//! repository the run changed. A repository's checkpoint belongs to a scope that names the
//! repository (`repositoryPath`), lists its files from the repository's folder, and carries no
//! `appRunOrdinal`: its place is the run's ordinal, `ordinalWithinScope`.
use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::model::{Checkpoint, CheckpointFile, CheckpointFileTotals, Detail};

/// `ThreadCheckpointSummary`: one run's changes, folder by folder.
#[derive(Clone, Debug, PartialEq)]
pub struct RunChanges {
    pub run_id: String,
    /// The run's ordinal, by which the server's turn diffs go.
    pub turn: u64,
    /// The thread's own folder first, when it changed, then the repositories by name.
    pub folders: Vec<FolderChanges>,
}

impl RunChanges {
    /// Across every folder, the files the server did not list included.
    pub fn totals(&self) -> CheckpointFileTotals {
        let totals = || self.folders.iter().map(|folder| folder.totals);
        CheckpointFileTotals {
            count: sum(totals().map(|total| total.count)),
            additions: sum(totals().map(|total| total.additions)),
            deletions: sum(totals().map(|total| total.deletions)),
        }
    }

    /// How many changed files the server counted without listing them.
    pub fn unlisted(&self) -> u64 {
        let listed: usize = self.folders.iter().map(|folder| folder.files.len()).sum();
        self.totals().count.saturating_sub(listed as u64)
    }
}

/// What a run changed in one folder.
#[derive(Clone, Debug, PartialEq)]
pub struct FolderChanges {
    /// `None` for the thread's own folder.
    pub repository: Option<Repository>,
    /// Paths from the folder. The first ones only when `totals` counts more.
    pub files: Vec<CheckpointFile>,
    pub totals: CheckpointFileTotals,
}

impl FolderChanges {
    fn new(repository: Option<Repository>, checkpoint: &Checkpoint) -> Self {
        Self {
            repository,
            files: checkpoint.files.clone(),
            totals: totals(checkpoint),
        }
    }

    /// The name the turn's diff gives one of the folder's files; `None` when no path leads from
    /// the thread's folder to this one.
    pub fn diff_path(&self, file: &str) -> Option<String> {
        let folder = match &self.repository {
            Some(repository) => repository.relative_path.as_deref()?,
            None => "",
        };
        Some(repository_file_path(folder, file))
    }
}

/// `TurnRepositoryChanges`' repository.
#[derive(Clone, Debug, PartialEq)]
pub struct Repository {
    pub name: String,
    /// The path the project tracks (`repositoryPath`): what tells two repositories apart.
    pub path: String,
    /// Its folder from the thread's own, `/`-separated; starts with `../` outside it.
    pub relative_path: Option<String>,
    /// The run changed it, but nothing was recorded before the run to compare with.
    pub baseline_missing: bool,
}

/// `repositoryFilePath`: a repository's file named from the thread's folder.
pub fn repository_file_path(folder: &str, file: &str) -> String {
    if folder.is_empty() || folder == "." {
        file.to_owned()
    } else {
        format!("{folder}/{file}")
    }
}

/// The scope of a repository's checkpoints, `None` when `scope_id` is the thread's own: only
/// that one's checkpoints are places a thread can go back to.
pub fn repository_scope<'a>(detail: &'a Detail, scope_id: &str) -> Option<&'a Value> {
    detail
        .checkpoint_scopes
        .iter()
        .find(|scope| scope["id"] == scope_id && scope["repositoryPath"].is_string())
}

/// `deriveThreadCheckpointSummaries`: the runs that changed something, in the order of their
/// checkpoints.
pub(super) fn changes_by_run(detail: &Detail) -> Vec<RunChanges> {
    changes_of_runs(detail, |_| true)
}

/// What one run changed: `None` while nothing says so, and when it changed nothing.
pub fn changes_of_run(detail: &Detail, run_id: &str) -> Option<RunChanges> {
    changes_of_runs(detail, |id| id == run_id).pop()
}

fn changes_of_runs(detail: &Detail, wanted: impl Fn(&str) -> bool) -> Vec<RunChanges> {
    let repositories = repositories_by_run(detail, &wanted);
    detail
        .checkpoints
        .iter()
        // A rewind keeps the checkpoints of the turns it discarded, marked stale.
        .filter(|checkpoint| checkpoint.status != "stale")
        .filter_map(|checkpoint| {
            let run_id = checkpoint.run_id.as_ref().filter(|id| wanted(id))?;
            let turn = checkpoint.app_run_ordinal?;
            if repository_scope(detail, &checkpoint.scope_id).is_some() {
                return None;
            }
            let own = (!checkpoint.files.is_empty()).then(|| FolderChanges::new(None, checkpoint));
            let folders: Vec<FolderChanges> = own
                .into_iter()
                .chain(
                    repositories
                        .get(run_id.as_str())
                        .cloned()
                        .unwrap_or_default(),
                )
                .collect();
            (!folders.is_empty()).then(|| RunChanges {
                run_id: run_id.clone(),
                turn,
                folders,
            })
        })
        .collect()
}

/// `deriveTurnRepositoryChanges`: the repositories each wanted run changed, by name then path.
fn repositories_by_run(
    detail: &Detail,
    wanted: impl Fn(&str) -> bool,
) -> HashMap<&str, Vec<FolderChanges>> {
    let mut by_run: HashMap<&str, Vec<FolderChanges>> = HashMap::new();
    let tracked = |scope: &Value| scope["repositoryPath"].is_string();
    if !detail.checkpoint_scopes.iter().any(tracked) {
        return by_run;
    }
    // A run's checkpoint right after a missing one has nothing to be compared with.
    let without_baseline: HashSet<(&str, u64)> = detail
        .checkpoints
        .iter()
        .filter(|checkpoint| checkpoint.status == "missing")
        .map(|checkpoint| {
            (
                checkpoint.scope_id.as_str(),
                checkpoint.ordinal_within_scope.saturating_add(1),
            )
        })
        .collect();
    for checkpoint in &detail.checkpoints {
        let Some(run_id) = checkpoint.run_id.as_deref().filter(|id| wanted(id)) else {
            continue;
        };
        let Some(scope) = repository_scope(detail, &checkpoint.scope_id) else {
            continue;
        };
        let baseline_missing = checkpoint.files.is_empty()
            && without_baseline.contains(&(
                checkpoint.scope_id.as_str(),
                checkpoint.ordinal_within_scope,
            ));
        if checkpoint.status != "ready" || (checkpoint.files.is_empty() && !baseline_missing) {
            continue;
        }
        by_run.entry(run_id).or_default().push(FolderChanges::new(
            Some(repository(detail, scope, baseline_missing)),
            checkpoint,
        ));
    }
    for folders in by_run.values_mut() {
        folders.sort_by_cached_key(|folder| {
            folder
                .repository
                .as_ref()
                .map(|repository| (repository.name.to_lowercase(), repository.path.clone()))
        });
    }
    by_run
}

/// `repositoryScope`.
fn repository(detail: &Detail, scope: &Value, baseline_missing: bool) -> Repository {
    let text = |key: &str| scope[key].as_str().filter(|text| !text.is_empty());
    let path = text("repositoryPath").unwrap_or_default();
    let cwd = text("cwd").unwrap_or(path);
    let thread_cwd = text("parentScopeId").and_then(|parent| {
        detail
            .checkpoint_scopes
            .iter()
            .find(|candidate| candidate["id"] == parent)
            .and_then(|parent| parent["cwd"].as_str())
    });
    let folder_name = cwd.rsplit(['/', '\\']).find(|name| !name.is_empty());
    Repository {
        name: text("label").or(folder_name).unwrap_or(cwd).to_owned(),
        path: path.to_owned(),
        relative_path: thread_cwd.and_then(|thread_cwd| relative_folder(thread_cwd, cwd)),
        baseline_missing,
    }
}

/// `changedFileTotals`: what the server counted, else what it listed.
fn totals(checkpoint: &Checkpoint) -> CheckpointFileTotals {
    let listed = checkpoint.files.len() as u64;
    checkpoint
        .files_total
        // A count below what is listed is no total.
        .filter(|total| total.count >= listed)
        .unwrap_or_else(|| CheckpointFileTotals {
            count: listed,
            additions: sum(checkpoint.files.iter().map(|file| file.additions)),
            deletions: sum(checkpoint.files.iter().map(|file| file.deletions)),
        })
}

/// The server's counts, which nothing here bounds, added without overflowing.
fn sum(counts: impl Iterator<Item = u64>) -> u64 {
    counts.fold(0, u64::saturating_add)
}

/// `pathSegments`: an absolute path's root and the folders below it.
fn path_segments(path: &str) -> Option<(String, Vec<&str>)> {
    // A backslash separates folders on Windows and is a plain character in a POSIX name.
    let separators: &[char] = if path.starts_with('/') {
        &['/']
    } else {
        &['/', '\\']
    };
    let mut segments: Vec<&str> = path
        .split(separators)
        .filter(|segment| !segment.is_empty())
        .collect();
    if path.starts_with(['/', '\\']) {
        return Some((path[..1].to_owned(), segments));
    }
    let drive = segments
        .first()
        .filter(|drive| matches!(drive.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic()))?
        .to_lowercase();
    segments.remove(0);
    Some((drive, segments))
}

/// `relativeFolderPath`: the way from one folder to another; `None` when they share no root.
pub(crate) fn relative_folder(from: &str, to: &str) -> Option<String> {
    let (root, from) = path_segments(from)?;
    let (to_root, to) = path_segments(to)?;
    if root != to_root {
        return None;
    }
    let same = |(a, b): &(&&str, &&str)| {
        if root == "/" {
            a == b
        } else {
            a.to_lowercase() == b.to_lowercase()
        }
    };
    let shared = from.iter().zip(&to).take_while(same).count();
    let up = std::iter::repeat_n("..", from.len() - shared);
    let way: Vec<&str> = up.chain(to[shared..].iter().copied()).collect();
    Some(way.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scope(id: &str, cwd: &str, repository: Option<&str>) -> Value {
        match repository {
            Some(label) => json!({"id": id, "parentScopeId": "root", "kind": "manual", "cwd": cwd,
                "label": label, "repositoryPath": cwd}),
            None => json!({"id": id, "parentScopeId": null, "kind": "root_run", "cwd": cwd}),
        }
    }

    /// As the server sends them: only the thread's own checkpoint carries `appRunOrdinal`.
    fn checkpoint(scope: &str, turn: u64, status: &str, files: Value) -> Value {
        json!({"id": format!("{scope}-{turn}"), "scopeId": scope, "runId": format!("run-{turn}"),
            "ordinalWithinScope": turn, "status": status, "files": files,
            "appRunOrdinal": (scope == "root").then_some(turn)})
    }

    fn file(path: &str, additions: u64, deletions: u64) -> Value {
        json!({"path": path, "kind": "modified", "additions": additions, "deletions": deletions})
    }

    fn detail(scopes: Value, checkpoints: Value) -> Detail {
        serde_json::from_value(json!({"checkpointScopes": scopes, "checkpoints": checkpoints}))
            .unwrap()
    }

    fn names(changes: &RunChanges) -> Vec<Option<(&str, Option<&str>)>> {
        changes
            .folders
            .iter()
            .map(|folder| {
                folder
                    .repository
                    .as_ref()
                    .map(|r| (r.name.as_str(), r.relative_path.as_deref()))
            })
            .collect()
    }

    /// `threadRepositories.test.ts`'s plain folder holding repositories: the thread's own
    /// checkpoint is missing on every turn.
    #[test]
    fn a_run_holds_the_files_of_every_repository_it_changed() {
        let detail = detail(
            json!([
                scope("root", "/work/wrapper", None),
                scope("web", "/work/wrapper/web", Some("web")),
                scope("api", "/work/wrapper/services/api", Some("api")),
                scope("shared", "/work/shared", Some("api")),
            ]),
            json!([
                checkpoint("root", 1, "missing", json!([])),
                checkpoint("web", 0, "missing", json!([])),
                checkpoint("web", 1, "ready", json!([])),
                checkpoint(
                    "api",
                    1,
                    "ready",
                    json!([file("src/a.ts", 4, 2), file("b.ts", 1, 0)])
                ),
                checkpoint("shared", 1, "ready", json!([file("src/a.ts", 1, 1)])),
                checkpoint("root", 2, "missing", json!([])),
                checkpoint("api", 2, "ready", json!([])),
                checkpoint("shared", 2, "error", json!([file("lost.ts", 1, 1)])),
            ]),
        );
        let changes = changes_by_run(&detail);
        assert_eq!(changes.len(), 1, "the second run changed nothing recorded");
        let run = &changes[0];
        assert_eq!((run.run_id.as_str(), run.turn), ("run-1", 1));
        assert_eq!(changes_of_run(&detail, "run-1").as_ref(), Some(run));
        assert_eq!(changes_of_run(&detail, "run-2"), None);
        assert_eq!(changes_of_run(&detail, "gone"), None);
        assert_eq!(
            names(run),
            [
                Some(("api", Some("../shared"))),
                Some(("api", Some("services/api"))),
                Some(("web", Some("web"))),
            ]
        );
        assert_eq!(
            run.totals(),
            CheckpointFileTotals {
                count: 3,
                additions: 6,
                deletions: 3
            }
        );
        // The same path in two repositories stays two files.
        assert_eq!(
            run.folders[0].diff_path("src/a.ts").as_deref(),
            Some("../shared/src/a.ts")
        );
        assert_eq!(
            run.folders[1].diff_path("src/a.ts").as_deref(),
            Some("services/api/src/a.ts")
        );
        let missing: Vec<bool> = run
            .folders
            .iter()
            .map(|f| f.repository.as_ref().unwrap().baseline_missing)
            .collect();
        assert_eq!(missing, [false, false, true]);
    }

    #[test]
    fn the_threads_own_files_come_first_and_a_discarded_turn_is_left_out() {
        let detail = detail(
            json!([
                scope("lib", "/work/app/lib", Some("Lib")),
                scope("root", "/work/app", None)
            ]),
            json!([
                checkpoint("lib", 1, "ready", json!([file("l.rs", 1, 0)])),
                checkpoint("root", 1, "ready", json!([file("m.rs", 2, 0)])),
                checkpoint("root", 2, "stale", json!([file("gone.rs", 9, 9)])),
            ]),
        );
        let changes = changes_by_run(&detail);
        assert_eq!(changes.len(), 1);
        assert_eq!(names(&changes[0]), [None, Some(("Lib", Some("lib")))]);
        assert_eq!(
            changes[0].folders[0].diff_path("m.rs").as_deref(),
            Some("m.rs")
        );
    }

    #[test]
    fn totals_count_the_files_the_server_did_not_list() {
        let run = |total: Value| {
            let mut own = checkpoint(
                "root",
                1,
                "ready",
                json!([file("a", 1, 2), file("b", 3, 4)]),
            );
            if !total.is_null() {
                own["filesTotal"] = total;
            }
            let detail = detail(json!([]), json!([own]));
            let changes = changes_by_run(&detail).remove(0);
            (changes.totals(), changes.unlisted())
        };
        let total = |count, additions, deletions| CheckpointFileTotals {
            count,
            additions,
            deletions,
        };
        let listed = (total(2, 4, 6), 0);
        assert_eq!(run(Value::Null), listed, "a whole list has no total");
        assert_eq!(
            run(json!({"count": 300, "additions": 900, "deletions": 30})),
            (total(300, 900, 30), 298)
        );
        // What is not a total leaves what is listed.
        assert_eq!(run(json!({})), listed);
        assert_eq!(
            run(json!({"count": -1, "additions": 1, "deletions": 1})),
            listed
        );
        assert_eq!(run(json!("many")), listed);
        assert_eq!(run(json!({"count": 1, "additions": 1})), listed);
    }

    /// Scopes are kept as sent, so any of their fields can be absent or of another type.
    #[test]
    fn a_scope_that_says_little_still_names_its_files() {
        let own = checkpoint("root", 1, "ready", json!([]));
        let lib = checkpoint("lib", 1, "ready", json!([file("l.rs", 1, 0)]));
        let folders = |scopes: Value| {
            let detail = detail(scopes, json!([own, lib]));
            changes_by_run(&detail)
                .into_iter()
                .flat_map(|run| run.folders)
                .collect::<Vec<_>>()
        };
        let bare = folders(json!([{"id": "lib", "repositoryPath": "/work/lib/"}]));
        let repository = bare[0].repository.as_ref().unwrap();
        assert_eq!(repository.name, "lib");
        assert_eq!(repository.relative_path, None);
        assert_eq!(bare[0].diff_path("l.rs"), None);
        let odd = folders(
            json!([{"id": "root", "cwd": 3}, {"id": "lib", "repositoryPath": "/l",
            "parentScopeId": "root", "label": "", "cwd": null}]),
        );
        assert_eq!(odd[0].repository.as_ref().unwrap().name, "l");
        // Without its scope, nothing says whose files these are.
        assert!(folders(json!([])).is_empty());
        assert!(folders(json!([{"id": "lib", "repositoryPath": null}])).is_empty());
    }

    #[test]
    fn folders_are_named_from_the_threads_on_every_system() {
        let relative = |from, to| relative_folder(from, to);
        assert_eq!(relative("/a/b", "/a/b/c").as_deref(), Some("c"));
        assert_eq!(relative("/a/b", "/a/b").as_deref(), Some(""));
        assert_eq!(relative("/a/b", "/x").as_deref(), Some("../../x"));
        assert_eq!(relative("/a/B", "/a/b").as_deref(), Some("../b"));
        assert_eq!(relative("/a", "/a/b\\c").as_deref(), Some("b\\c"));
        assert_eq!(
            relative("C:\\Work\\a", "c:/work/lib").as_deref(),
            Some("../lib")
        );
        assert_eq!(relative("C:\\a", "D:\\a"), None);
        assert_eq!(
            relative("\\\\host\\a", "\\\\host\\b").as_deref(),
            Some("../b")
        );
        assert_eq!(relative("a", "/a"), None);
        assert_eq!(relative("", ""), None);
        assert_eq!(repository_file_path("", "a"), "a");
        assert_eq!(repository_file_path(".", "a"), "a");
        assert_eq!(repository_file_path("../lib", "a"), "../lib/a");
    }
}
