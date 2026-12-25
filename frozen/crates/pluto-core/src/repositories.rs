//! The Git repositories of a project and of its threads (`client-runtime`'s
//! `state/threadRepositories.ts` and `state/projectTrackedFolders.ts`): what the server says of
//! them, and what may be shown, chosen and added.
//!
//! A project works in its own folder and in others: the repositories that the server finds inside
//! it, and the folders someone added. A thread in a worktree has a *task folder*: the project's
//! folder and a worktree of each repository chosen, at the same places.

use serde_json::{Map, Value, json};

use crate::model::{Detail, Project, Thread};
use crate::timeline::relative_folder;

/// `PROJECT_TRACKED_FOLDERS_MAX`: the most folders a project has beside its own.
pub const FOLDERS_MAX: usize = 128;
/// `TASK_FOLDER_DEFAULT_REPOSITORIES_MAX`: a new worktree takes every repository only up to this
/// many.
pub const TAKEN_BY_DEFAULT: usize = 8;
/// `THREAD_REPOSITORY_SECTIONS_VISIBLE`: the others are behind "Show N more".
pub const SECTIONS_SHOWN: usize = 4;
/// An answer without what it is asked for.
const UNREADABLE: &str = "The server's answer could not be read.";

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value[key].as_str().filter(|text| !text.is_empty())
}

/// The last folder of `path`, on any system.
fn last_folder(path: &str) -> &str {
    let mut parts = path.rsplit(['/', '\\']);
    parts.find(|name| !name.is_empty()).unwrap_or(path)
}

/// The way from the folder `root` to `path`, when that is inside it.
fn inside(root: &str, path: &str) -> Option<String> {
    let way = relative_folder(root, path)?;
    let outside = way.is_empty() || way == ".." || way.starts_with("../");
    (!outside).then_some(way)
}

/// `trackedFolderDisplayPath`: from the project's folder when it is inside, whole otherwise.
pub fn shown_path(path: &str, project_root: &str) -> String {
    inside(project_root, path).unwrap_or_else(|| path.to_owned())
}

/// `ThreadGitRepository`: a repository whose branch and working tree can be read.
#[derive(Clone, Debug, PartialEq)]
pub struct GitRepository {
    /// What tells two repositories apart (`repositoryPath`): the folder the project has.
    pub path: String,
    pub name: String,
    /// Its folder on the server's disk: that one, or the thread's worktree of it.
    pub cwd: String,
}

impl GitRepository {
    fn read(value: &Value, path: &str, cwd: &str) -> Option<Self> {
        let cwd = text(value, cwd)?;
        let name = text(value, "name").or(text(value, "label"));
        Some(Self {
            path: text(value, path)?.to_owned(),
            name: name.unwrap_or(last_folder(cwd)).to_owned(),
            cwd: cwd.to_owned(),
        })
    }
}

/// A folder by its path and its name: one to add to a project, or to show in a thread.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub path: String,
    pub name: String,
}

/// What stands at a folder of a project.
#[derive(Clone, Debug, PartialEq)]
pub enum FolderState {
    /// A repository with its own history.
    Git,
    /// Only files.
    Plain,
    Missing,
    /// A state this version does not know, as the server sent it.
    Unknown(String),
}

/// `WorkspaceFolder`: a folder of a project beside its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub path: String,
    pub name: String,
    pub state: FolderState,
    /// Found by the server inside the project's folder: nobody added it, nobody can remove it.
    pub discovered: bool,
    /// Without a commit, a worktree has nothing to check out.
    pub has_commits: bool,
}

impl Folder {
    fn read(value: &Value) -> Option<Self> {
        let path = text(value, "path")?;
        Some(Self {
            path: path.to_owned(),
            name: text(value, "name").unwrap_or(last_folder(path)).to_owned(),
            state: match value["state"].as_str() {
                Some("git") => FolderState::Git,
                Some("plain") => FolderState::Plain,
                Some("missing") => FolderState::Missing,
                state => FolderState::Unknown(state.unwrap_or_default().to_owned()),
            },
            discovered: value["discovered"] == true,
            has_commits: value["hasCommits"] != false,
        })
    }

    fn is_git(&self) -> bool {
        self.state == FolderState::Git
    }

    fn named(&self) -> Named {
        Named {
            path: self.path.clone(),
            name: self.name.clone(),
        }
    }
}

/// `workspace.listFolders`'s answer. A folder without a path is nothing that can be shown.
pub fn folders(answer: &Value) -> Result<Vec<Folder>, &'static str> {
    let folders = answer["folders"].as_array().ok_or(UNREADABLE)?;
    Ok(folders.iter().filter_map(Folder::read).collect())
}

/// `TaskFolder`: where a worktree thread of a project with several repositories works.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskFolder {
    pub root: String,
    /// The project's folder that it was made from.
    pub project_root: String,
    /// Said to be no repository: the thread's folder then links to the project's own files.
    pub shares_project: bool,
    /// Each with the thread's worktree of it.
    pub repositories: Vec<GitRepository>,
}

impl TaskFolder {
    /// What `workspace.addTaskFolderRepository` answers with; `None` for anything else.
    pub fn read(value: &Value) -> Option<Self> {
        value.as_object()?;
        let repositories = value["repositories"].as_array().into_iter().flatten();
        Some(Self {
            root: text(value, "root").unwrap_or_default().to_owned(),
            project_root: text(value, "projectRoot").unwrap_or_default().to_owned(),
            shares_project: value["projectIsWorktree"] == false,
            repositories: repositories
                .filter_map(|r| GitRepository::read(r, "repositoryPath", "worktreePath"))
                .collect(),
        })
    }

    /// `workspace.taskFolder`'s answer: none for a thread whose worktree is a single checkout.
    pub fn of(answer: &Value) -> Option<Self> {
        Self::read(&answer["taskFolder"])
    }
}

/// Whether the project has folders beside its own, as the server's snapshot says: an older server
/// says nothing of them.
pub fn has_folders(project: &Project) -> bool {
    let tracked = project.tracked_folders.as_ref();
    tracked.is_some_and(|folders| !folders.is_empty())
}

/// What lists the repositories a thread reaches besides those it changed; `None` when its project
/// has no other folder.
pub fn folders_request(project: &Project, thread: &Thread) -> Option<(&'static str, Value)> {
    has_folders(project).then(|| match &thread.worktree_path {
        Some(worktree) => ("workspace.taskFolder", json!({"worktreePath": worktree})),
        None => (
            "workspace.listFolders",
            json!({"projectId": thread.project_id}),
        ),
    })
}

/// The repositories of a `workspace.taskFolder` or a `workspace.listFolders` answer.
pub fn listed(answer: &Value, thread_cwd: &str) -> Vec<GitRepository> {
    if let Some(task_folder) = TaskFolder::of(answer) {
        return task_folder.repositories;
    }
    let folders = folders(answer).unwrap_or_default().into_iter();
    folders
        .filter(|folder| folder.is_git() && folder.path != thread_cwd)
        .map(|folder| GitRepository {
            cwd: folder.path.clone(),
            path: folder.path,
            name: folder.name,
        })
        .collect()
}

/// `threadChangedRepositories`: the last one changed first, then by name.
pub fn changed(detail: &Detail) -> Vec<GitRepository> {
    let mut changed: Vec<(u64, GitRepository)> = detail
        .checkpoint_scopes
        .iter()
        .filter_map(|scope| {
            let repository = GitRepository::read(scope, "repositoryPath", "cwd")?;
            let last = detail
                .checkpoints
                .iter()
                .filter(|c| c.run_id.is_some() && scope["id"] == c.scope_id.as_str())
                .map(|c| c.ordinal_within_scope + 1)
                .max();
            Some((last.unwrap_or(0), repository))
        })
        .collect();
    changed.sort_by(|(left_last, left), (right_last, right)| {
        right_last
            .cmp(left_last)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.path.cmp(&right.path))
    });
    changed
        .into_iter()
        .map(|(_, repository)| repository)
        .collect()
}

/// `threadGitRepositories`: the changed ones first, each where the thread reaches it now, for a
/// checkpoint keeps the folder it was taken in, which a moved thread has left.
pub fn reached(
    changed: Vec<GitRepository>,
    reached: Option<&Vec<GitRepository>>,
) -> Vec<GitRepository> {
    let reached = reached.map_or(&[][..], Vec::as_slice);
    let at = |path: &str| reached.iter().find(|repository| repository.path == path);
    let mut all: Vec<GitRepository> = changed
        .into_iter()
        .map(|repository| at(&repository.path).cloned().unwrap_or(repository))
        .collect();
    for repository in reached {
        if !all.iter().any(|listed| listed.path == repository.path) {
            all.push(repository.clone());
        }
    }
    all
}

/// Why a thread shows a repository.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// The user asked for it, and can take it away.
    Pinned,
    Changed,
    /// The thread has its own worktree of it.
    Worktree,
}

/// `ThreadRepositorySection`: a repository that a thread shows the Git state and actions of.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub repository: GitRepository,
    pub origin: Origin,
}

/// What a thread has of repositories.
#[derive(Clone, Copy, Default)]
pub struct Reach<'a> {
    pub changed: &'a [GitRepository],
    pub pinned: &'a [Named],
    /// The thread's own folder, which has its own Git controls.
    pub own: Option<&'a str>,
    pub task_folder: Option<&'a TaskFolder>,
    /// Whether the thread reaches the project's other folders: not in a worktree of one repository,
    /// nor in a project without any. It shows what it changed, such as a submodule, and no pin.
    pub shares_folders: bool,
}

/// `threadRepositorySections`, all of them: those of its task folder, for the others are someone
/// else's checkouts; without one, what the user asked for, then what the thread changed.
pub fn sections(reach: Reach) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut add = |repository: GitRepository, origin| {
        let shown = |section: &Section| section.repository.path == repository.path;
        if !sections.iter().any(shown) {
            sections.push(Section { repository, origin });
        }
    };
    let Some(task_folder) = reach.task_folder else {
        for pin in reach.pinned.iter().filter(|_| reach.shares_folders) {
            if reach.own != Some(pin.path.as_str()) {
                let repository = GitRepository {
                    path: pin.path.clone(),
                    name: pin.name.clone(),
                    cwd: pin.path.clone(),
                };
                add(repository, Origin::Pinned);
            }
        }
        for repository in reach.changed {
            if reach.own != Some(repository.path.as_str()) {
                add(repository.clone(), Origin::Changed);
            }
        }
        return sections;
    };
    let worktrees = &task_folder.repositories;
    let worktree = |path: &str| worktrees.iter().find(|r| r.path == path);
    let first = reach.changed.iter().filter_map(|r| worktree(&r.path));
    for repository in first.chain(worktrees) {
        add(repository.clone(), Origin::Worktree);
    }
    // One inside a worktree, such as a submodule.
    for repository in reach.changed {
        if inside(&task_folder.root, &repository.cwd).is_some() {
            add(repository.clone(), Origin::Changed);
        }
    }
    sections
}

/// `pinnableThreadRepositories` and `addableTaskFolderRepositories`: the project's repositories
/// that a thread can still add, to its list or to its task folder.
pub fn addable(folders: &[Folder], reach: Reach) -> Vec<Named> {
    let shown = sections(reach);
    let own = match reach.task_folder {
        Some(task_folder) => Some(task_folder.project_root.as_str()),
        None => reach.own,
    };
    let there = |path: &str| {
        shown.iter().any(|section| {
            // A submodule that the thread changed is not a worktree of that repository.
            section.repository.path == path
                && (reach.task_folder.is_none() || section.origin == Origin::Worktree)
        })
    };
    folders
        .iter()
        .filter(|folder| folder.is_git() && own != Some(folder.path.as_str()))
        .filter(|folder| !there(&folder.path))
        .map(Folder::named)
        .collect()
}

/// `WorktreeRepositoryChoice`: a repository that a new worktree thread can have.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub path: String,
    pub name: String,
    /// From the project's folder, when it is inside it.
    pub way: Option<String>,
}

/// `worktreeRepositoryChoices`: in the project's order.
pub fn choices(folders: &[Folder], project_root: &str) -> Vec<Choice> {
    folders
        .iter()
        .filter(|folder| folder.is_git() && folder.has_commits)
        .map(|folder| Choice {
            path: folder.path.clone(),
            name: folder.name.clone(),
            way: inside(project_root, &folder.path),
        })
        .collect()
}

/// `WorktreeRepositorySelection`: which repositories a new worktree thread takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    /// Their paths, in the project's order.
    pub taken: Vec<String>,
    /// What the control that opens the list says.
    pub label: String,
    /// There are too many to take them all without asking, and nothing was chosen.
    pub needs_choice: bool,
    /// Something was chosen: without that, the server takes its own default.
    pub chosen: bool,
}

/// `resolveWorktreeRepositorySelection`. `choices` is `None` until the project's folders are
/// known; `chosen` is until the user chooses. A path that the project has no more goes once its
/// folders are known.
pub fn selection(choices: Option<&[Choice]>, chosen: Option<&[String]>) -> Selection {
    let Some(choices) = choices else {
        return Selection {
            taken: chosen.unwrap_or_default().to_vec(),
            label: "Repositories".into(),
            needs_choice: false,
            chosen: chosen.is_some(),
        };
    };
    let few = choices.len() <= TAKEN_BY_DEFAULT;
    let taken: Vec<String> = choices
        .iter()
        .filter(|choice| chosen.map_or(few, |chosen| chosen.contains(&choice.path)))
        .map(|choice| choice.path.clone())
        .collect();
    let needs_choice = chosen.is_none() && !few;
    Selection {
        label: match taken.len() {
            _ if needs_choice => "Choose repositories".into(),
            0 => "No repositories".into(),
            1 => "1 repository".into(),
            all if all == choices.len() => "All repositories".into(),
            some => format!("{some} repositories"),
        },
        taken,
        needs_choice,
        chosen: chosen.is_some(),
    }
}

impl Selection {
    /// `workspaceStrategy.repositories`; `None` leaves the server to its default.
    pub fn sent(&self) -> Option<Value> {
        let paths = self.taken.iter().map(|path| json!({"path": path}));
        self.chosen.then(|| paths.collect())
    }
}

/// `suggestedTrackedFolders`: what the project's `.code-workspace` file names and the project does
/// not have, by `workspace.scanFolders`'s answer.
pub fn suggested(folders: &[Folder], scan: &Value) -> Vec<Named> {
    let mut suggested: Vec<Named> = Vec::new();
    for found in scan["folders"].as_array().into_iter().flatten() {
        let Some(path) = text(found, "path").filter(|_| found["source"] == "code-workspace") else {
            continue;
        };
        let known = folders.iter().any(|folder| folder.path == path);
        if known || suggested.iter().any(|folder| folder.path == path) {
            continue;
        }
        let name = match folder_name(found["name"].as_str().unwrap_or_default()) {
            "" => folder_name(last_folder(path)),
            name => name,
        };
        suggested.push(Named {
            path: path.to_owned(),
            name: name.to_owned(),
        });
    }
    suggested
}

/// The folder at `path`, named by its last part; `None` for the root of the disk.
pub fn to_add(path: &str) -> Option<Named> {
    let name = folder_name(last_folder(path));
    let named = !name.is_empty() && !matches!(name, "/" | "\\");
    named.then(|| Named {
        path: path.to_owned(),
        name: name.to_owned(),
    })
}

/// What `ProjectTrackedFolder.name` takes of `name`: 128 characters as JavaScript counts them.
fn folder_name(name: &str) -> &str {
    let name = name.trim();
    let mut units = 0;
    let end = name.char_indices().find_map(|(at, c)| {
        units += c.len_utf16();
        (units > 128).then_some(at)
    });
    name[..end.unwrap_or(name.len())].trim_end()
}

/// `applyGitStatusStreamEvent`: the status of a folder once `event` of `subscribeVcsStatus` came.
/// The server sends what is on its disk and what it knows of the remote apart.
pub fn status_after(status: Value, event: &Value) -> Value {
    let mut status = match status {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    let mut merge = |part: &Value| {
        let fields = part.as_object().into_iter().flatten();
        status.extend(fields.map(|(key, value)| (key.clone(), value.clone())));
    };
    match event["_tag"].as_str() {
        Some("snapshot") => {
            merge(&event["local"]);
            merge(&event["remote"]);
        }
        Some("localUpdated") => merge(&event["local"]),
        Some("remoteUpdated") => merge(&event["remote"]),
        _ => {}
    }
    Value::Object(status)
}

/// `RepositorySectionSummary`: what a repository's line says of a `VcsStatusResult`.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub is_repository: bool,
    /// `None` when no branch is checked out.
    pub branch: Option<String>,
    pub files: u64,
    pub insertions: u64,
    pub deletions: u64,
    pub pull_request: Option<PullRequest>,
}

/// The branch's pull request, from the last time anyone read the remote of this folder.
#[derive(Clone, Debug, PartialEq)]
pub struct PullRequest {
    pub number: u64,
    /// `open`, `closed`, `merged`, or one this version does not know.
    pub state: String,
    pub title: String,
    pub url: String,
}

pub fn summary(status: &Value) -> Summary {
    let tree = &status["workingTree"];
    let count = |key: &str| tree[key].as_u64();
    let listed = tree["files"]
        .as_array()
        .map_or(0, |files| files.len() as u64);
    let request = &status["pr"];
    Summary {
        is_repository: status["isRepo"] == true,
        branch: text(status, "refName").map(str::to_owned),
        files: count("fileCount").unwrap_or(listed),
        insertions: count("insertions").unwrap_or(0),
        deletions: count("deletions").unwrap_or(0),
        pull_request: request["number"].as_u64().map(|number| PullRequest {
            number,
            state: text(request, "state").unwrap_or_default().to_owned(),
            title: text(request, "title").unwrap_or_default().to_owned(),
            url: text(request, "url").unwrap_or_default().to_owned(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository(path: &str, name: &str, cwd: &str) -> GitRepository {
        GitRepository {
            path: path.into(),
            name: name.into(),
            cwd: cwd.into(),
        }
    }

    fn named(path: &str, name: &str) -> Named {
        Named {
            path: path.into(),
            name: name.into(),
        }
    }

    fn read(list: Value) -> Vec<Folder> {
        folders(&json!({"folders": list})).expect("a list")
    }

    /// The threads' cases of T3 (`threadRepositories.test.ts`): a plain folder that holds
    /// repositories, and one beside it.
    fn detail() -> Detail {
        let scope = |id: &str, cwd: &str, label: Option<&str>| match label {
            Some(label) => json!({"id": id, "parentScopeId": "scope-root", "cwd": cwd,
                "label": label, "repositoryPath": cwd}),
            None => json!({"id": id, "cwd": cwd}),
        };
        let checkpoint = |scope: &str, turn: u64, run: bool| {
            json!({"id": format!("{scope}-{turn}"), "scopeId": scope,
                "runId": run.then(|| format!("run-{turn}")), "ordinalWithinScope": turn,
                "status": "ready", "files": []})
        };
        serde_json::from_value(json!({
            "checkpointScopes": [
                scope("scope-root", "/work/wrapper", None),
                scope("scope-web", "/work/wrapper/web", Some("web")),
                scope("scope-api", "/work/wrapper/services/api", Some("api")),
                scope("scope-shared", "/work/shared", Some("api")),
            ],
            "checkpoints": [
                checkpoint("scope-root", 1, true),
                checkpoint("scope-api", 0, false),
                checkpoint("scope-api", 1, true),
                checkpoint("scope-web", 0, false),
                checkpoint("scope-web", 1, true),
                checkpoint("scope-root", 2, true),
                checkpoint("scope-shared", 1, false),
                checkpoint("scope-shared", 2, true),
            ],
        }))
        .expect("a detail")
    }

    fn shown(sections: &[Section]) -> Vec<(&str, Origin)> {
        sections
            .iter()
            .map(|section| (section.repository.path.as_str(), section.origin))
            .collect()
    }

    #[test]
    fn pins_come_first_and_the_threads_own_folder_is_left_out() {
        let changed = changed(&detail());
        let paths: Vec<&str> = changed.iter().map(|r| r.path.as_str()).collect();
        // The last one changed first, then by name.
        assert_eq!(
            paths,
            [
                "/work/shared",
                "/work/wrapper/services/api",
                "/work/wrapper/web"
            ]
        );
        let pinned = [
            named("/work/wrapper/docs", "docs"),
            named("/work/wrapper/web", "web"),
            named("/work/wrapper", "wrapper"),
            named("/work/wrapper/docs", "docs"),
        ];
        let reach = Reach {
            changed: &changed,
            pinned: &pinned,
            own: Some("/work/wrapper"),
            task_folder: None,
            shares_folders: true,
        };
        assert_eq!(
            shown(&sections(reach)),
            [
                ("/work/wrapper/docs", Origin::Pinned),
                ("/work/wrapper/web", Origin::Pinned),
                ("/work/shared", Origin::Changed),
                ("/work/wrapper/services/api", Origin::Changed),
            ]
        );
        // A thread that reaches no other folder shows what it changed, and no pin.
        let alone = Reach {
            shares_folders: false,
            ..reach
        };
        let origins: Vec<Origin> = sections(alone).iter().map(|s| s.origin).collect();
        assert_eq!(origins, [Origin::Changed; 3]);
        assert!(sections(Reach::default()).is_empty());
    }

    #[test]
    fn the_last_changed_comes_first_whatever_its_name() {
        let mut detail = detail();
        let mut checkpoints = detail.checkpoints.iter_mut();
        let web = checkpoints.find(|c| c.scope_id == "scope-web" && c.run_id.is_some());
        web.expect("a checkpoint").ordinal_within_scope = 9;
        assert_eq!(changed(&detail)[0].name, "web");
    }

    #[test]
    fn a_task_folder_shows_its_worktrees_and_never_a_shared_checkout() {
        let task_folder = TaskFolder::read(&json!({
            "root": "/wt/task", "projectRoot": "/work/wrapper", "projectIsWorktree": false,
            "repositories": [
                {"repositoryPath": "/work/wrapper/docs", "worktreePath": "/wt/task/docs",
                    "name": "docs"},
                {"repositoryPath": "/work/wrapper/web", "worktreePath": "/wt/task/web",
                    "name": "web"},
                {"repositoryPath": "/work/wrapper/services/api",
                    "worktreePath": "/wt/task/services/api", "name": "api"}]}))
        .expect("a task folder");
        let mut changed = changed(&detail());
        let submodule = "/work/wrapper/web/vendor/lib";
        changed.push(repository(submodule, "lib", "/wt/task/web/vendor/lib"));
        let pinned = [named("/work/wrapper/cli", "cli")];
        let reach = Reach {
            changed: &changed,
            pinned: &pinned,
            own: Some("/wt/task"),
            task_folder: Some(&task_folder),
            shares_folders: true,
        };
        let all = sections(reach);
        let places: Vec<(&str, &str)> = all
            .iter()
            .map(|s| (s.repository.cwd.as_str(), s.repository.name.as_str()))
            .collect();
        // `/work/shared` is changed, but the thread has no worktree of it.
        assert_eq!(
            places,
            [
                ("/wt/task/services/api", "api"),
                ("/wt/task/web", "web"),
                ("/wt/task/docs", "docs"),
                ("/wt/task/web/vendor/lib", "lib"),
            ]
        );
        assert_eq!(all[0].origin, Origin::Worktree);
        assert_eq!(all[3].origin, Origin::Changed);

        let none = TaskFolder {
            repositories: Vec::new(),
            ..task_folder.clone()
        };
        let changed = changed[..3].to_vec();
        let empty = Reach {
            changed: &changed,
            task_folder: Some(&none),
            ..reach
        };
        assert!(sections(empty).is_empty());

        let listed = read(json!([
            {"path": "/work/wrapper", "name": "wrapper", "state": "git"},
            {"path": "/work/wrapper/docs", "name": "docs", "state": "git"},
            {"path": "/work/wrapper/notes", "name": "notes", "state": "plain"},
            {"path": "/work/shared", "name": "shared", "state": "git"},
        ]));
        assert_eq!(addable(&listed, reach), [named("/work/shared", "shared")]);
    }

    #[test]
    fn what_a_thread_can_add_is_what_it_does_not_show() {
        let listed = read(json!([
            {"path": "/work", "name": "work", "state": "git"},
            {"path": "/work/api", "name": "api", "state": "git"},
            {"path": "/work/web", "name": "web", "state": "git"},
            {"path": "/work/notes", "name": "notes", "state": "plain"},
            {"path": "/work/gone", "name": "gone", "state": "missing"},
            {"path": "/work/next", "name": "next", "state": "from-tomorrow"},
        ]));
        let changed = [repository("/work/web", "web", "/work/web")];
        let reach = Reach {
            changed: &changed,
            own: Some("/work"),
            shares_folders: true,
            ..Reach::default()
        };
        assert_eq!(addable(&listed, reach), [named("/work/api", "api")]);
    }

    #[test]
    fn the_changed_repositories_come_first_where_the_thread_reaches_them() {
        let answer = json!({"folders": [
            {"path": "/work", "name": "work", "state": "git"},
            {"path": "/work/api", "name": "api", "state": "git"},
            {"path": "/work/web", "name": "web", "state": "git"},
            {"path": "/work/notes", "name": "notes", "state": "plain"}]});
        let web = repository("/work/web", "web", "/work/web");
        let api = repository("/work/api", "api", "/work/api");
        assert_eq!(
            reached(vec![web.clone()], Some(&listed(&answer, "/work"))),
            [web, api.clone()]
        );
        // A worktree thread reads its own checkouts, never the shared ones.
        let answer = json!({"taskFolder": {"repositories": [
            {"repositoryPath": "/work/api", "worktreePath": "/wt/api", "name": "api"},
            {"repositoryPath": "/work/broken", "name": "broken"}, null]}});
        assert_eq!(
            reached(vec![api.clone()], Some(&listed(&answer, "/wt"))),
            [repository("/work/api", "api", "/wt/api")]
        );
        assert_eq!(reached(vec![api.clone()], None), [api]);
        assert!(reached(Vec::new(), None).is_empty());
    }

    #[test]
    fn what_cannot_be_read_lists_nothing() {
        for answer in [
            Value::Null,
            json!({"taskFolder": null}),
            json!({"taskFolder": {}}),
            json!({"taskFolder": "/wt"}),
            json!({"folders": "none"}),
            json!({"folders": [{"path": "", "state": "git"}, {"state": "git"}, 7]}),
        ] {
            assert!(listed(&answer, "/p").is_empty(), "{answer}");
        }
        assert!(folders(&json!({})).is_err());
        assert!(TaskFolder::of(&json!({"taskFolder": null})).is_none());
    }

    #[test]
    fn a_folder_keeps_the_state_this_version_does_not_know() {
        let all = read(json!([
            {"path": "/a", "name": "a", "state": "git", "discovered": true, "hasCommits": false},
            {"path": "/b/last folder", "state": "plain"},
            {"path": "/c", "name": "c", "state": "missing", "later": 1},
            {"path": "/d", "name": "d", "state": "archived"},
            {"path": "/e", "name": "e"},
        ]));
        let states: Vec<FolderState> = all.iter().map(|folder| folder.state.clone()).collect();
        assert_eq!(
            states,
            [
                FolderState::Git,
                FolderState::Plain,
                FolderState::Missing,
                FolderState::Unknown("archived".into()),
                FolderState::Unknown(String::new()),
            ]
        );
        assert!(all[0].discovered && !all[0].has_commits);
        assert!(!all[1].discovered && all[1].has_commits);
        assert_eq!(all[1].name, "last folder");
    }

    fn choices_of_a_shop() -> Vec<Choice> {
        let folders = read(json!([
            {"path": "/work/wrapper/web", "name": "web", "state": "git"},
            {"path": "/work/wrapper/services/api", "name": "api", "state": "git"},
            {"path": "/work/wrapper/notes", "name": "notes", "state": "plain"},
            {"path": "/work/wrapper/scratch", "name": "scratch", "state": "git",
                "hasCommits": false},
            {"path": "/work/shared", "name": "shared", "state": "git"},
        ]));
        choices(&folders, "/work/wrapper")
    }

    #[test]
    fn a_new_worktree_offers_the_repositories_that_have_a_commit() {
        let ways: Vec<(String, Option<String>)> = choices_of_a_shop()
            .into_iter()
            .map(|choice| (choice.name, choice.way))
            .collect();
        assert_eq!(
            ways,
            [
                ("web".to_owned(), Some("web".to_owned())),
                ("api".to_owned(), Some("services/api".to_owned())),
                ("shared".to_owned(), None),
            ]
        );
    }

    #[test]
    fn every_repository_is_taken_and_nothing_is_sent_until_the_user_chooses() {
        let choices = choices_of_a_shop();
        let default = selection(Some(&choices), None);
        assert_eq!(default.taken.len(), 3);
        assert_eq!(default.label, "All repositories");
        assert!(!default.needs_choice);
        assert_eq!(default.sent(), None);
        // One alone is counted: "All repositories" would say more than it is.
        let one = selection(Some(&choices[..1]), None);
        assert_eq!(one.label, "1 repository");
        let none = selection(Some(&[]), None);
        assert_eq!(
            (none.label.as_str(), none.needs_choice),
            ("No repositories", false)
        );
    }

    #[test]
    fn what_was_chosen_is_sent_in_the_projects_order_without_what_it_has_no_more() {
        let choices = choices_of_a_shop();
        let chosen = ["/work/shared", "/work/untracked", "/work/wrapper/web"].map(String::from);
        let some = selection(Some(&choices), Some(&chosen));
        assert_eq!(some.label, "2 repositories");
        assert_eq!(
            some.sent(),
            Some(json!([{"path": "/work/wrapper/web"}, {"path": "/work/shared"}]))
        );
        let none = selection(Some(&choices), Some(&[]));
        assert_eq!(none.label, "No repositories");
        assert!(!none.needs_choice);
        assert_eq!(none.sent(), Some(json!([])));
        // Until the folders are known, the choice goes as it was made.
        let early = selection(None, Some(&chosen));
        assert_eq!(early.label, "Repositories");
        assert_eq!(
            early.sent().expect("the choice")[1]["path"],
            "/work/untracked"
        );
        assert_eq!(selection(None, None).sent(), None);
    }

    #[test]
    fn more_than_eight_repositories_ask_for_a_choice() {
        let many = |count: usize| -> Vec<Choice> {
            let folders: Vec<Value> = (0..count)
                .map(|i| json!({"path": format!("/w/{i}"), "name": "same", "state": "git"}))
                .collect();
            choices(&read(folders.into()), "/w")
        };
        assert!(!selection(Some(&many(TAKEN_BY_DEFAULT)), None).needs_choice);
        let full = many(FOLDERS_MAX);
        let asked = selection(Some(&full), None);
        assert!(asked.needs_choice && asked.taken.is_empty());
        assert_eq!(asked.label, "Choose repositories");
        assert_eq!(asked.sent(), None);
        // Two of one name are told apart by their paths.
        let one = selection(Some(&full), Some(&["/w/7".to_owned()]));
        assert_eq!(one.sent(), Some(json!([{"path": "/w/7"}])));
        assert!(!one.needs_choice);
    }

    #[test]
    fn a_workspace_files_folders_are_offered_once_and_only_if_the_project_lacks_them() {
        let known = read(json!([{"path": "/work/api", "name": "API", "state": "git"}]));
        let scan = json!({"folders": [
            {"path": "/work/api", "name": "api", "source": "code-workspace"},
            {"path": "/work/web", "name": " web ", "source": "code-workspace"},
            {"path": "/work/web", "name": "again", "source": "code-workspace"},
            {"path": "/work/child", "name": "child", "source": "child"},
            {"path": "/work/tools", "name": " ", "source": "code-workspace"},
            {"path": "/work/long", "name": "\u{1F600}".repeat(70), "source": "code-workspace"},
            {"name": "nowhere", "source": "code-workspace"}]});
        assert_eq!(
            suggested(&known, &scan),
            [
                named("/work/web", "web"),
                named("/work/tools", "tools"),
                named("/work/long", &"\u{1F600}".repeat(64)),
            ]
        );
        assert!(suggested(&known, &Value::Null).is_empty());
    }

    #[test]
    fn a_folder_is_added_by_its_path_and_the_name_of_its_last_part() {
        assert_eq!(
            to_add("/srv/my repos/tools"),
            Some(named("/srv/my repos/tools", "tools"))
        );
        assert_eq!(
            to_add("/w/a\u{202E}b"),
            Some(named("/w/a\u{202E}b", "a\u{202E}b"))
        );
        assert_eq!(to_add("/"), None);
        let long = format!("/w/{}", "x".repeat(200));
        assert_eq!(to_add(&long).expect("a folder").name.len(), 128);
    }

    #[test]
    fn a_path_shows_from_the_projects_folder_when_it_is_inside() {
        assert_eq!(
            shown_path("/work/shop/services/api", "/work/shop/"),
            "services/api"
        );
        assert_eq!(shown_path("/work/shop-two", "/work/shop"), "/work/shop-two");
        assert_eq!(shown_path("/work/shop", "/work/shop"), "/work/shop");
        assert_eq!(shown_path("/elsewhere", "/work/shop"), "/elsewhere");
    }

    #[test]
    fn a_status_is_summed_up_with_or_without_the_list_of_its_files() {
        let status = json!({"isRepo": true, "refName": "feature/summary",
            "workingTree": {"files": [{"path": "a.ts", "insertions": 3, "deletions": 1}],
                "insertions": 3, "deletions": 1},
            "pr": null});
        let first = summary(&status);
        assert_eq!(
            first,
            Summary {
                is_repository: true,
                branch: Some("feature/summary".into()),
                files: 1,
                insertions: 3,
                deletions: 1,
                pull_request: None,
            }
        );
        let omitted = json!({"isRepo": true, "refName": null,
            "workingTree": {"files": [], "filesOmitted": true, "fileCount": 7,
                "insertions": 12, "deletions": 4},
            "pr": {"number": 12, "title": "Add it", "url": "https://example.com/12",
                "state": "open"}});
        let second = summary(&omitted);
        assert_eq!((second.files, second.insertions), (7, 12));
        assert_eq!(second.branch, None);
        assert_eq!(second.pull_request.expect("a pull request").number, 12);
        let nothing = summary(&json!({"isRepo": "yes", "workingTree": 3, "pr": {}}));
        assert!(!nothing.is_repository && nothing.pull_request.is_none());
    }

    #[test]
    fn a_status_keeps_what_an_update_says_nothing_of() {
        let first = json!({"_tag": "snapshot", "local": {"isRepo": true, "refName": "main"},
            "remote": null});
        let status = status_after(Value::Null, &first);
        assert_eq!(status, first["local"]);
        let remote = json!({"_tag": "remoteUpdated", "remote": {"pr": {"number": 4}}});
        let status = status_after(status, &remote);
        let local = json!({"_tag": "localUpdated", "local": {"refName": "next"}});
        let status = status_after(status, &local);
        let both = json!({"isRepo": true, "refName": "next", "pr": {"number": 4}});
        assert_eq!(status, both);
        for event in [json!({"_tag": "from-tomorrow"}), json!("odd"), Value::Null] {
            assert_eq!(status_after(status.clone(), &event), both, "{event}");
        }
    }

    #[test]
    fn a_thread_asks_for_its_task_folder_or_the_projects_folders() {
        let mut project = Project::default();
        let mut thread = Thread {
            project_id: "p".into(),
            ..Thread::default()
        };
        // An older server sends no list, and a project of one folder an empty one.
        assert_eq!(folders_request(&project, &thread), None);
        project.tracked_folders = Some(Vec::new());
        assert_eq!(folders_request(&project, &thread), None);
        project.tracked_folders = Some(vec![json!({"path": "/w/lib", "name": "lib"})]);
        assert_eq!(
            folders_request(&project, &thread),
            Some(("workspace.listFolders", json!({"projectId": "p"})))
        );
        thread.worktree_path = Some("/wt/x".into());
        assert_eq!(
            folders_request(&project, &thread),
            Some(("workspace.taskFolder", json!({"worktreePath": "/wt/x"})))
        );
    }
}
