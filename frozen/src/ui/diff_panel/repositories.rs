//! The panel's filter by repository (`threadRepositories.ts`, the repository menus of
//! `DiffPanel.tsx`): a turn that changed several repositories narrows to one of them, and the Git
//! scopes read the thread's folder or one of the repositories the thread reaches.
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{Rect, Ui};
use serde_json::{Value, json};

use super::DiffScope;
use super::answer_file::Search;
use crate::app::App;
use crate::model::{Detail, State, Thread};
use crate::timeline::{Repository, RunChanges};
use crate::ui::context_menu::{self, Item};
use crate::ui::file_menu::workspace_path;

const KEY: &str = "diff-folders:";
/// `ALL_REPOSITORIES`, `THREAD_FOLDER`: menu ids that no path is.
const ALL: &str = "all";
const THREAD_FOLDER: &str = "thread";
/// What the ids of the repositories start with.
const REPOSITORY: &str = "repository:";

/// `TurnDiffSection`: the files a turn changed in the thread's folder or in one repository.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Section {
    /// `None` for the thread's own folder.
    pub(super) repository: Option<SectionRepository>,
    /// Its files' places in the turn's list.
    pub(super) files: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct SectionRepository {
    /// What tells two repositories apart (`repositoryPath`).
    path: String,
    name: String,
    /// From the thread's folder.
    relative_path: String,
}

impl SectionRepository {
    pub(super) fn read(repository: &Value) -> Self {
        let text = |key: &str| repository[key].as_str().unwrap_or_default().to_owned();
        Self {
            path: text("repositoryPath"),
            name: text("name"),
            relative_path: text("relativePath"),
        }
    }
}

/// `ThreadGitRepository`: a repository whose branch and working tree the panel can read.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct GitRepository {
    path: String,
    pub(super) name: String,
    /// Its folder on the server's disk: the tracked one, or the thread's worktree of it.
    pub(super) cwd: String,
}

impl GitRepository {
    fn read(value: &Value, path: &str, cwd: &str) -> Option<Self> {
        let text = |key: &str| value[key].as_str().filter(|text| !text.is_empty());
        let cwd = text(cwd)?;
        let folder = cwd.rsplit(['/', '\\']).find(|name| !name.is_empty());
        Some(Self {
            path: text(path)?.to_owned(),
            name: text("name")
                .or(text("label"))
                .or(folder)
                .unwrap_or(cwd)
                .to_owned(),
            cwd: cwd.to_owned(),
        })
    }

    /// The id and the title of a scope's review comments, in this repository.
    pub(super) fn review_section(&self, (id, title): (String, String)) -> (String, String) {
        (
            format!("{id}:{}", self.path),
            format!("{title} ({})", self.name),
        )
    }
}

/// Where the paths of the drawn files start.
#[derive(Default)]
pub(super) enum FilesIn {
    #[default]
    Thread,
    /// At a repository's folder on the server's disk.
    Repository(String),
    /// At the thread's folder, for a turn. The files of the repositories outside it start with
    /// the way to their folder; each comes with that folder.
    Turn(Vec<(String, String)>),
}

impl FilesIn {
    pub(super) fn of_turn(sections: &[Section], repositories: &[GitRepository]) -> Self {
        let outside = sections.iter().filter_map(|section| {
            let changed = section.repository.as_ref()?;
            let way = &changed.relative_path;
            if workspace_path(way, "", None).is_some() {
                return None;
            }
            let mut known = repositories.iter();
            let folder = known.find(|repository| repository.path == changed.path)?;
            Some((format!("{way}/"), folder.cwd.clone()))
        });
        Self::Turn(outside.collect())
    }
}

/// What the Git scopes read (`gitRepository`, `gitRepositoryResolving`).
#[derive(Clone, Debug, PartialEq)]
pub(super) enum GitFolder {
    /// The thread's own folder.
    Thread,
    Repository(GitRepository),
    /// The repository chosen is not listed yet: reading the thread's folder meanwhile would show
    /// its history as that repository's.
    Resolving,
}

/// The folders listed for the open thread, and the request that lists them.
struct Listing {
    key: String,
    /// The thread's own, which the list may hold: another thread may be open when it comes.
    thread_folder: String,
    /// `None` until the first answer; kept while a newer one is on its way.
    repositories: Option<Vec<GitRepository>>,
}

#[derive(Default)]
pub(crate) struct Repositories {
    /// The repository (`Section`'s path, empty for the thread's folder) a thread's turn is
    /// narrowed to; absent: all.
    turn: HashMap<String, String>,
    /// The repository a thread's Git scopes read; absent: its own folder.
    git: HashMap<String, String>,
    listing: Option<Listing>,
    /// The file of an answer whose folder is being looked for.
    pub(super) answer: Option<Search>,
    /// Tells a request of these two from an earlier one.
    pub(super) requests: u64,
    menu: Option<context_menu::State>,
    /// The press that closes the open menu must not open it again on release.
    menu_closing: bool,
    pub(super) files_in: FilesIn,
}

impl Repositories {
    /// A file asked for from the conversation may sit outside the repository the turn was
    /// narrowed to.
    pub(crate) fn show_all(&mut self, thread_id: &str) {
        self.turn.remove(thread_id);
    }

    /// `selectCommit`: a commit is of the repository it was picked in, whichever a plain folder
    /// starts on once a later run changes another.
    pub(super) fn stay_in(&mut self, thread_id: &str, folder: &GitFolder) {
        match folder {
            GitFolder::Repository(repository) => {
                self.git
                    .insert(thread_id.to_owned(), repository.path.clone());
            }
            GitFolder::Thread | GitFolder::Resolving => {
                self.git.remove(thread_id);
            }
        }
    }

    pub(super) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// The section a thread's turn is narrowed to; one that this turn did not change shows all.
    pub(super) fn section<'a>(
        &self,
        thread_id: &str,
        sections: &'a [Section],
    ) -> Option<&'a Section> {
        let chosen = self.turn.get(thread_id)?;
        sections.iter().find(|section| section.path() == chosen)
    }
}

impl Section {
    fn path(&self) -> &str {
        self.repository.as_ref().map_or("", |r| r.path.as_str())
    }

    fn name<'a>(&'a self, thread_folder: &'a str) -> &'a str {
        self.repository
            .as_ref()
            .map_or(thread_folder, |r| r.name.as_str())
    }
}

/// `threadChangedRepositories`: the last one changed first, then by name.
pub(super) fn changed_repositories(detail: &Detail) -> Vec<GitRepository> {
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
pub(super) fn git_repositories(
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

/// What lists the repositories a thread reaches besides those it changed; `None` when its project
/// tracks no folder.
pub(super) fn folders_request(state: &State, thread: &Thread) -> Option<(&'static str, Value)> {
    let project = state.project(&thread.project_id)?;
    let tracked = project.tracked_folders.as_ref()?;
    (!tracked.is_empty()).then(|| match &thread.worktree_path {
        Some(worktree) => ("workspace.taskFolder", json!({"worktreePath": worktree})),
        None => (
            "workspace.listFolders",
            json!({"projectId": thread.project_id}),
        ),
    })
}

/// The repositories of a `workspace.taskFolder` or a `workspace.listFolders` answer.
pub(super) fn listed_repositories(value: &Value, thread_cwd: &str) -> Vec<GitRepository> {
    let entries = |list: &Value| list.as_array().cloned().unwrap_or_default();
    if value["taskFolder"].is_object() {
        return entries(&value["taskFolder"]["repositories"])
            .iter()
            .filter_map(|r| GitRepository::read(r, "repositoryPath", "worktreePath"))
            .collect();
    }
    entries(&value["folders"])
        .iter()
        .filter(|folder| folder["state"] == "git" && folder["path"] != thread_cwd)
        .filter_map(|folder| GitRepository::read(folder, "path", "path"))
        .collect()
}

impl App {
    /// `threadFolderName`.
    fn thread_folder_name(&self, thread: &Thread) -> String {
        self.state
            .project(&thread.project_id)
            .map(|project| project.title.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "Project folder".into())
    }

    /// Asks for the repositories a project tracks besides those the thread changed, once per
    /// thread and again after its files change: work done outside a turn only shows there.
    fn list_folders(&mut self, thread: &Thread) {
        let Some((method, payload)) = folders_request(&self.state, thread) else {
            self.diff_repositories.listing = None;
            return;
        };
        if !self.connected() {
            return;
        }
        let place = match &thread.worktree_path {
            Some(worktree) => format!("{KEY}{}\0{worktree}\0", thread.id),
            None => format!("{KEY}{}\0\0", thread.id),
        };
        let kept = self
            .diff_repositories
            .listing
            .take()
            .filter(|listing| listing.key.starts_with(&place));
        let changed = self.workspace_changed(format!("diff-folders:{}", thread.id));
        if kept.is_some() && !changed {
            self.diff_repositories.listing = kept;
            return;
        }
        self.diff_repositories.requests += 1;
        let key = format!("{place}{}", self.diff_repositories.requests);
        self.diff_repositories.listing = Some(Listing {
            key: key.clone(),
            thread_folder: self.workspace_cwd().unwrap_or_default(),
            repositories: kept.and_then(|listing| listing.repositories),
        });
        self.send_request(key, method, payload);
    }

    /// True when `key` was a listing's. One that fails leaves the repositories the thread changed,
    /// as T3 does.
    pub(crate) fn diff_folders_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if !key.starts_with(KEY) {
            return false;
        }
        let listing = &mut self.diff_repositories.listing;
        if let Some(listing) = listing.as_mut().filter(|listing| listing.key == key) {
            listing.repositories = Some(match result {
                Ok(value) => listed_repositories(value, &listing.thread_folder),
                Err(_) => Vec::new(),
            });
        }
        true
    }

    /// Whether the thread reaches repositories besides its own folder.
    pub(in crate::ui) fn tracks_repositories(&self, thread: &Thread) -> bool {
        folders_request(&self.state, thread).is_some()
    }

    /// The panel that opens by itself on a turn's changes: its Git scopes read a folder that the
    /// turn changed, the one they read already when it is one of them, else the first.
    pub(in crate::ui) fn read_a_changed_repository(
        &mut self,
        thread_id: &str,
        changes: &RunChanges,
    ) {
        let read = self
            .diff_repositories
            .git
            .get(thread_id)
            .map(String::as_str);
        let mut folders = changes.folders.iter().map(|folder| &folder.repository);
        let path = |folder: &Option<Repository>| folder.as_ref().map(|r| r.path.clone());
        if folders
            .clone()
            .any(|folder| path(folder).as_deref() == read)
        {
            return;
        }
        // A plain folder starts on the last repository changed, whichever that becomes.
        let first = folders
            .next()
            .and_then(path)
            .filter(|_| self.workspace_is_repo());
        match first {
            Some(path) => self
                .diff_repositories
                .git
                .insert(thread_id.to_owned(), path),
            None => self.diff_repositories.git.remove(thread_id),
        };
        self.diff_base_refs.remove(thread_id);
    }

    /// The repositories the Git scopes can read besides the thread's folder, and the one they do.
    pub(super) fn diff_git_folder(
        &mut self,
        thread: &Arc<Thread>,
    ) -> (Vec<GitRepository>, GitFolder) {
        self.list_folders(thread);
        let changed = self
            .current_detail()
            .as_deref()
            .map(changed_repositories)
            .unwrap_or_default();
        let listing = self.diff_repositories.listing.as_ref();
        let all = git_repositories(changed, listing.and_then(|l| l.repositories.as_ref()));
        let folder = match self.diff_repositories.git.get(&thread.id) {
            Some(path) => match all.iter().find(|repository| repository.path == *path) {
                Some(repository) => Some(GitFolder::Repository(repository.clone())),
                None if listing.is_some_and(|l| l.repositories.is_none()) => {
                    Some(GitFolder::Resolving)
                }
                None => None,
            },
            None => None,
        };
        // A plain folder has no history of its own: it starts on the last repository changed.
        let folder = folder.unwrap_or_else(|| match all.first() {
            Some(first) if !self.workspace_is_repo() => GitFolder::Repository(first.clone()),
            _ => GitFolder::Thread,
        });
        (all, folder)
    }

    /// The Git scopes' repository menu; `None` when there is only the thread's folder.
    pub(super) fn git_repository_menu(
        &self,
        thread: &Thread,
        repositories: &[GitRepository],
        folder: &GitFolder,
    ) -> Option<RepositoryMenu> {
        if repositories.is_empty() {
            return None;
        }
        let thread_folder = self.thread_folder_name(thread);
        let current = match folder {
            GitFolder::Repository(repository) => Some(repository),
            GitFolder::Thread | GitFolder::Resolving => None,
        };
        let own = self.workspace_is_repo().then(|| Item {
            selected: current.is_none(),
            ..Item::new(THREAD_FOLDER, thread_folder.clone())
        });
        let items = repositories.iter().map(|repository| Item {
            selected: current.is_some_and(|current| current.path == repository.path),
            ..Item::new(format!("{REPOSITORY}{}", repository.path), &repository.name)
        });
        Some(RepositoryMenu {
            label: current.map_or(thread_folder, |repository| repository.name.clone()),
            items: own.into_iter().chain(items).collect(),
        })
    }

    /// A turn's repository menu; `None` when it changed no repository besides the thread's folder.
    pub(super) fn turn_repository_menu(
        &self,
        thread: &Thread,
        sections: &[Section],
    ) -> Option<RepositoryMenu> {
        if sections.is_empty() {
            return None;
        }
        let thread_folder = self.thread_folder_name(thread);
        let selected = self.diff_repositories.section(&thread.id, sections);
        let all = Item {
            selected: selected.is_none(),
            ..Item::new(ALL, "All repositories")
        };
        let items = sections.iter().map(|section| {
            let name = section.name(&thread_folder);
            let place = section.repository.as_ref().map(|r| r.relative_path.clone());
            Item {
                selected: selected == Some(section),
                detail: place.filter(|place| !place.is_empty() && place != name),
                ..Item::new(format!("{REPOSITORY}{}", section.path()), name)
            }
        });
        Some(RepositoryMenu {
            label: selected
                .map_or("All repositories", |section| section.name(&thread_folder))
                .to_owned(),
            items: std::iter::once(all).chain(items).collect(),
        })
    }

    /// Where a drawn file is (`repositoryFileTarget`): from the thread's folder when it lies
    /// inside, and on the server's disk. `None` for a path that cannot be told.
    pub(super) fn diff_file_place(&self, path: &str) -> Option<(Option<String>, String)> {
        let workspace = self.workspace_cwd()?;
        let workspace = workspace.trim_end_matches('/');
        let (folder, path) = match &self.diff_repositories.files_in {
            FilesIn::Thread => (workspace, path),
            FilesIn::Repository(folder) => (folder.as_str(), path),
            // `repositorySectionForPath`: the deepest repository, for one may hold another.
            FilesIn::Turn(outside) => outside
                .iter()
                .filter_map(|(way, folder)| Some((folder.as_str(), path.strip_prefix(way)?)))
                .min_by_key(|(_, rest)| rest.len())
                .unwrap_or((workspace, path)),
        };
        let folder = folder.trim_end_matches('/');
        let absolute = format!("{folder}/{}", workspace_path(path, folder, None)?);
        let inside = absolute
            .strip_prefix(workspace)
            .and_then(|rest| rest.strip_prefix('/'))
            .map(str::to_owned);
        Some((inside, absolute))
    }

    /// The path a review comment names `path` by: the diff names its files from the repository
    /// shown, while the agent reads them from the thread's folder. A turn's files are named from
    /// that folder already.
    pub(in crate::ui) fn commented_path(&self, path: &str) -> String {
        let named = match self.diff_repositories.files_in {
            FilesIn::Repository(_) => self.diff_file_place(path),
            FilesIn::Thread | FilesIn::Turn(_) => None,
        };
        named.map_or_else(
            || path.to_owned(),
            |(inside, absolute)| inside.unwrap_or(absolute),
        )
    }

    /// Draws a repository menu's button in `rect`, and applies what is picked in it.
    pub(super) fn repository_picker(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        thread_id: &str,
        scope: &DiffScope,
        menu: &RepositoryMenu,
    ) {
        let open = self.diff_repositories.menu.is_some();
        let response = super::picker_button(ui, rect, "diff-repository", &menu.label, open);
        super::toggle_menu(
            ui,
            &response,
            &mut self.diff_repositories.menu,
            &mut self.diff_repositories.menu_closing,
        );
        let Some(picked) = context_menu::show(ui, &mut self.diff_repositories.menu, &menu.items)
        else {
            return;
        };
        let repository = picked.strip_prefix(REPOSITORY).map(str::to_owned);
        if matches!(scope, DiffScope::Turn(_)) {
            let chosen = &mut self.diff_repositories.turn;
            match repository {
                Some(path) => chosen.insert(thread_id.to_owned(), path),
                None => chosen.remove(thread_id),
            };
            return;
        }
        // The one already shown keeps its commit and its base.
        if menu
            .items
            .iter()
            .any(|item| item.selected && item.id == picked)
        {
            return;
        }
        let chosen = &mut self.diff_repositories.git;
        match repository {
            Some(path) => chosen.insert(thread_id.to_owned(), path),
            None => chosen.remove(thread_id),
        };
        // A commit or a base of the repository being left means nothing in the next one.
        self.diff_base_refs.remove(thread_id);
        if matches!(scope, DiffScope::Commit(_)) {
            self.diff_scopes
                .insert(thread_id.to_owned(), DiffScope::Branch);
        }
    }
}

/// A repository menu as it shows: its button's label and its rows.
pub(super) struct RepositoryMenu {
    pub(super) label: String,
    items: Vec<Item>,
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

    #[test]
    fn a_task_folder_gives_each_repository_its_worktree() {
        let answer = json!({"taskFolder": {"repositories": [
            {"repositoryPath": "/work/lib", "worktreePath": "/trees/x/lib", "name": "lib"},
            {"repositoryPath": "/work/broken", "name": "broken"}, null]}});
        let listed = listed_repositories(&answer, "/trees/x/shop");
        assert_eq!(listed, [repository("/work/lib", "lib", "/trees/x/lib")]);
        // The changed ones come first, where the thread reaches them now.
        let changed = vec![
            repository("/work/old", "old", "/work/old"),
            repository("/work/lib", "lib", "/work/lib"),
        ];
        assert_eq!(
            git_repositories(changed, Some(&listed)),
            [
                repository("/work/old", "old", "/work/old"),
                repository("/work/lib", "lib", "/trees/x/lib")
            ]
        );
    }

    #[test]
    fn what_cannot_be_read_lists_nothing() {
        for answer in [
            Value::Null,
            json!({"taskFolder": null}),
            json!({"taskFolder": {}}),
            json!({"folders": "none"}),
            json!({"folders": [{"path": "", "state": "git"}, {"state": "git"}, 7]}),
        ] {
            assert!(listed_repositories(&answer, "/p").is_empty(), "{answer}");
        }
        assert!(git_repositories(Vec::new(), None).is_empty());
    }
}
