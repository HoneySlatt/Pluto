//! What a new thread's worktree is made of: the branch it starts from and, in a project of several
//! repositories, those that get a worktree of their own (`WorktreeRepositoriesControl.tsx`,
//! `planComposerTurn`). `pluto_core::repositories` has the rules of the choice.
//!
//! A draft holds its choice, and its project remembers the last one for the drafts to come
//! (`worktreeRepositoryChoiceStore.ts`).

mod menu;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use pluto_core::repositories::{
    Choice, FolderState, Selection, TAKEN_BY_DEFAULT, choices, has_folders, selection,
};
use serde_json::{Value, json};

use crate::app::{App, save_ui_state};
use crate::model::Project;
use crate::ui::project_folders::{FILES_READ, Listing};

const CHOICE_NEEDED: &str = "Choose the repositories this thread works on before you send.";
const STILL_READ: &str = "The project's repositories are still being read.";
const BASE_NEEDED: &str = "Select a base branch before sending in New worktree mode.";

#[derive(Default)]
pub(crate) struct NewWorktrees {
    /// By server and project (`App::draft_scope`).
    remembered: BTreeMap<String, Remembered>,
    menu: menu::Menu,
}

/// What the user last wanted of a project's new worktrees.
#[derive(Clone, Debug, Default, PartialEq)]
struct Remembered {
    /// The paths of the repositories, once some were chosen, or none.
    repositories: Option<Vec<String>>,
    /// Where the repositories of a plain folder start, those that have this branch. Empty for
    /// their own default branches.
    branch: String,
}

impl NewWorktrees {
    /// From the interface's saved state: what cannot be read there is forgotten.
    pub(crate) fn from_saved(value: &Value) -> Self {
        let entries = value.as_object().into_iter().flatten();
        let read = |entry: &Value| Remembered {
            repositories: entry["repositories"].as_array().map(|paths| {
                let paths = paths.iter().filter_map(Value::as_str);
                paths.map(str::to_owned).collect()
            }),
            branch: entry["baseBranch"].as_str().unwrap_or_default().to_owned(),
        };
        Self {
            remembered: entries.map(|(key, v)| (key.clone(), read(v))).collect(),
            ..Self::default()
        }
    }

    pub(crate) fn saved(&self) -> Value {
        let entries = self.remembered.iter().map(|(key, known)| {
            let entry = json!({"repositories": known.repositories, "baseBranch": known.branch});
            (key.clone(), entry)
        });
        Value::Object(entries.collect())
    }
}

impl App {
    /// `tracksGitRepositories`: whether a worktree of `project` has a repository to work in
    /// besides the project's folder. Until its folders are read the server decides, so that a
    /// thread never starts in the original checkouts for want of an answer.
    pub(crate) fn isolates_repositories(&self, project: &Project) -> bool {
        let folders = self.folders.of(&project.id).and_then(Listing::folders);
        self.lists_folders(project)
            && has_folders(project)
            && folders.is_none_or(|folders| folders.iter().any(|f| f.state == FolderState::Git))
    }

    /// Has the folders of the draft's project read while the draft shows.
    pub(crate) fn follow_draft_folders(&mut self) {
        if let Some(project) = self.draft_project().filter(has_folders) {
            self.follow_folders(&project.id);
        }
    }

    /// Whether the open thread or draft can have a worktree at all (`offersWorkspaceModes`).
    pub(crate) fn offers_workspaces(&self) -> bool {
        if self.selected.is_none() && self.draft_project().is_none() {
            // Pluto: a new chat before the chat space is made works in no folder.
            return false;
        }
        if self.workspace_is_repo() {
            return true;
        }
        let project = match self.current_thread() {
            Some(thread) => self.state.project(&thread.project_id).cloned(),
            None => self.draft_project(),
        };
        project.is_some_and(|project| self.isolates_repositories(&project))
    }

    /// The repositories that the draft's new worktree can have beside its project's, and those it
    /// takes. None where the project has no other, or does not say yet.
    fn draft_repositories(&self, project: &Project) -> Option<(Vec<Choice>, Selection)> {
        if self.draft_env_mode() != "worktree" || !self.isolates_repositories(project) {
            return None;
        }
        let folders = self.folders.of(&project.id).and_then(Listing::folders)?;
        let all = choices(folders, &project.workspace_root);
        let chosen = self.chosen_repositories(project);
        let taken = selection(Some(&all), chosen);
        (!all.is_empty()).then_some((all, taken))
    }

    /// The draft's own choice, else the last one of its project.
    fn chosen_repositories(&self, project: &Project) -> Option<&[String]> {
        let own = self.draft_workspace().and_then(|w| w.repositories.as_ref());
        let last = self.remembered(project);
        let chosen = own.or_else(|| last.and_then(|known| known.repositories.as_ref()));
        chosen.map(Vec::as_slice)
    }

    fn remembered(&self, project: &Project) -> Option<&Remembered> {
        let key = self.draft_scope(&project.id);
        self.new_worktrees.remembered.get(&key)
    }

    /// Changes what is remembered of `project`, and forgets the projects that this server no
    /// longer has.
    fn remember(&mut self, project: &Project, change: impl FnOnce(&mut Remembered)) {
        let key = self.draft_scope(&project.id);
        let server = self.draft_scope("");
        let there = |key: &String| {
            let id = key.strip_prefix(&server);
            id.is_none_or(|id| self.state.project(id).is_some())
        };
        let kept = self.new_worktrees.remembered.iter();
        let kept = kept.filter(|(key, _)| there(key));
        let mut kept: BTreeMap<_, _> = kept.map(|(k, v)| (k.clone(), v.clone())).collect();
        change(kept.entry(key).or_default());
        self.new_worktrees.remembered = kept;
        save_ui_state(self);
    }

    /// The draft takes the repositories at `paths`, and so do the next ones of its project.
    fn choose_repositories(&mut self, project: &Project, paths: Vec<String>) {
        if let Some(workspace) = self.draft_workspace_mut() {
            workspace.repositories = Some(paths.clone());
        }
        self.remember(project, |known| known.repositories = Some(paths));
    }

    /// The branch that the repositories of a plain folder start from, where they have it.
    fn plain_base(&self, project: &Project) -> &str {
        self.remembered(project).map_or("", |known| &known.branch)
    }

    /// Why the draft's message cannot leave before its repositories are chosen.
    pub(crate) fn repositories_block(&self, draft: bool) -> Option<&'static str> {
        let project = self.draft_project().filter(|_| draft)?;
        if self.draft_env_mode() != "worktree" || !self.isolates_repositories(&project) {
            return None;
        }
        let listing = self.folders.of(&project.id);
        if listing.and_then(Listing::folders).is_none() {
            // There may be too many to take them all unasked. A list that could not be read, or
            // that this connection may not read, leaves the server to its default.
            let tracked = project.tracked_folders.as_ref().map_or(0, Vec::len);
            let reads = listing.is_some_and(Listing::waits) && self.access.may(FILES_READ);
            let many = tracked > TAKEN_BY_DEFAULT;
            let asks = reads && many && self.chosen_repositories(&project).is_none();
            return asks.then_some(STILL_READ);
        }
        let (_, selection) = self.draft_repositories(&project)?;
        selection.needs_choice.then_some(CHOICE_NEEDED)
    }

    /// Whether the folder that the draft starts from is a repository, once the server said.
    fn workspace_repo_status(&self) -> Option<bool> {
        let cwd = self.workspace_cwd()?;
        let status = self.vcs.as_ref().filter(|(of, _)| *of == cwd);
        status.and_then(|(_, status)| status["isRepo"].as_bool())
    }

    /// `workspaceStrategy` for a draft that starts in a new worktree. `Ok(None)` for one that
    /// does not, or whose project has no repository to make one of; otherwise why it cannot yet.
    pub(crate) fn worktree_strategy(&mut self) -> Result<Option<Value>, &'static str> {
        let Some(project) = self.draft_project() else {
            return Ok(None);
        };
        let tracks = self.isolates_repositories(&project);
        let offered = self.workspace_is_repo() || tracks;
        if self.draft_env_mode() != "worktree" || !offered {
            return Ok(None);
        }
        if let Some(why) = self.repositories_block(true) {
            return Err(why);
        }
        let mut strategy = json!({"type": "worktree"});
        let plain = Some(self.plain_base(&project).to_owned()).filter(|branch| !branch.is_empty());
        let is_repo = self.workspace_repo_status();
        let base = match is_repo {
            Some(false) => Some(plain.clone().unwrap_or_else(|| "HEAD".into())),
            Some(true) | None => self.draft_worktree_base(),
        };
        if let Some(base) = base {
            strategy["baseRef"] = json!(base);
        } else if is_repo.is_none() && tracks && self.capability("worktreeLaunchWithoutBaseRef") {
            // The server looks itself whether the folder is a repository.
            if let Some(plain) = plain {
                strategy["plainProjectBaseRef"] = json!(plain);
            }
        } else {
            return Err(BASE_NEEDED);
        }
        if self.draft_start_from_origin() {
            strategy["startFromOrigin"] = json!(true);
        }
        let folders = self.folders.of(&project.id).and_then(Listing::folders);
        let known = folders.map(|folders| choices(folders, &project.workspace_root));
        let chosen = tracks.then(|| self.chosen_repositories(&project)).flatten();
        if let Some(repositories) = selection(known.as_deref(), chosen).sent() {
            strategy["repositories"] = repositories;
        }
        Ok(Some(strategy))
    }
}
