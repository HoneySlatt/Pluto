//! The "Repositories" section of the thread details card (`ThreadRepositorySections.tsx`): the
//! repositories that the thread changed, that its task folder holds or that someone asked for, each
//! with its branch and its counts. One opens on the actions of the header's Git control, bound to
//! its folder (`git_actions::Place`).
//!
//! `pluto_core::repositories` says which they are. Only the lines drawn are followed on the server,
//! which reads its own disk for them; the opened one alone reads its remote too. All of it ends
//! with the card.
//!
//! Unlike T3, everything unfolds in the card: a menu over it would be out of the keyboard's reach.

mod section;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{Context, Id, Ui};
use pluto_core::repositories::{
    self, GitRepository, Named, Origin, Reach, SECTIONS_SHOWN, TaskFolder, addable, has_folders,
    shown_path,
};
use pluto_core::undrawn::named;
use serde_json::{Value, json};

use crate::app::App;
use crate::app::panes::PerThread;
use crate::model::{Detail, Project, Thread};
use crate::protocol::{Action, UNKNOWN_REQUEST};
use crate::ui::git_actions::Place;
use crate::ui::project_folders::FILES_READ;
use crate::ui::toasts::{Kind, Toast};
pub(crate) use section::Section;
use section::{Part, Quick, Repository, Row};

/// The streams of the lines: `local:` or `remote:`, then the folder.
const STATUS: &str = "repository-status:";
const FOLDER: &str = "thread-repositories:folder:";
const ADD: &str = "thread-repositories:add:";
/// What creating a worktree takes (`AuthSourceControlWriteScope`).
const GIT_WRITE: &str = "source-control:write";
/// More worktrees than the threads on screen at once have.
const FOLDERS_KEPT: usize = 4;

#[derive(Default)]
pub(crate) struct ThreadRepositories {
    /// Tells a request from an earlier one.
    serial: u64,
    /// The repositories someone asked for, by server and thread, until Pluto closes
    /// (`threadRepositoryPinsStore`).
    pinned: BTreeMap<String, Vec<Named>>,
    card: Card,
    /// The task folders of the threads in sight, by worktree.
    task_folders: BTreeMap<String, Reading>,
    /// The repositories that each thread in sight changed: every checkpoint is looked through.
    changed: PerThread<Arc<Vec<GitRepository>>>,
    /// The worktree on its way to a thread's task folder, by thread.
    adding: BTreeMap<String, Adding>,
    /// What the server says of the folders followed, by folder.
    statuses: BTreeMap<String, Followed>,
    /// The folders drawn since the last frame ended, true for one whose remote is read too.
    wanted: BTreeMap<String, bool>,
}

/// How the section stands, until the card closes or shows another thread.
#[derive(Default)]
struct Card {
    thread: String,
    /// Shows more than the first few.
    all: bool,
    opened: Option<String>,
    /// The opened one lists its other actions.
    actions: bool,
    /// Lists what can be added.
    lists: bool,
    /// The line to give the keyboard to, once it is there.
    focus: Option<Id>,
}

/// Whether a thread's worktree is a task folder, and which.
#[derive(Default)]
struct Reading {
    /// To be asked for once the server can be.
    wanted: bool,
    /// The request on its way, by its key. Only its answer counts.
    asked: Option<String>,
    /// `None` until the first answer; kept while a newer one is on its way, or fails.
    folder: Option<Option<TaskFolder>>,
    failure: Option<String>,
}

struct Adding {
    key: String,
    /// The thread's own, which has or becomes its task folder.
    worktree: String,
    path: String,
    name: String,
}

#[derive(Default)]
struct Followed {
    /// The stream asked for: true for the one that reads the remote.
    stream: Option<bool>,
    status: Value,
    failure: Option<String>,
}

/// What a press in the section asks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Pick {
    /// Opens the repository at this path, or folds it.
    Open(String),
    All(bool),
    /// Runs the action that the repository's state suggests.
    Quick(Place),
    /// Lists the other actions, or no more.
    Actions(bool),
    Action(String, Place),
    /// Makes a repository of this folder.
    Initialize(String),
    /// Takes away one that was asked for.
    Remove(String),
    /// Lists what can be added, or no more.
    List(bool),
    Add(Named),
}

fn stream_key(cwd: &str, remote: bool) -> String {
    let reads = if remote { "remote" } else { "local" };
    format!("{STATUS}{reads}:{cwd}")
}

impl ThreadRepositories {
    fn next_key(&mut self, what: &str) -> String {
        self.serial += 1;
        format!("{what}{}", self.serial)
    }

    /// The card is closed: it opens again on what the server then says.
    pub(crate) fn close(&mut self) {
        self.card = Card::default();
    }
}

impl App {
    /// The state of the repository at `cwd`, while something follows it.
    pub(crate) fn repository_status(&self, cwd: &str) -> Option<&Value> {
        let followed = self.thread_repositories.statuses.get(cwd)?;
        (!followed.status.is_null()).then_some(&followed.status)
    }

    /// Follows the folders drawn in the frame that ends, and that of an open Git dialog, and no
    /// other.
    pub(crate) fn thread_repositories_end_frame(&mut self) {
        let mut wanted = std::mem::take(&mut self.thread_repositories.wanted);
        // The folder in sight is followed already.
        let in_sight =
            |place: &&Place| place.own && self.workspace_cwd().as_ref() == Some(&place.cwd);
        if let Some(place) = self.git.dialog_place().filter(|place| !in_sight(place)) {
            wanted.insert(place.cwd.clone(), true);
        }
        let mut stopped = Vec::new();
        for (cwd, followed) in &mut self.thread_repositories.statuses {
            if let Some(remote) = followed.stream.filter(|one| wanted.get(cwd) != Some(one)) {
                followed.stream = None;
                stopped.push(stream_key(cwd, remote));
            }
        }
        let statuses = &mut self.thread_repositories.statuses;
        statuses.retain(|cwd, _| wanted.contains_key(cwd));
        for key in stopped {
            self.send(Action::StopStream(key));
        }
        if !self.connected() {
            return;
        }
        for (cwd, remote) in wanted {
            let statuses = &mut self.thread_repositories.statuses;
            let followed = statuses.entry(cwd.clone()).or_default();
            if followed.stream.is_some() {
                continue;
            }
            // What was known stays on screen until the new stream says better.
            followed.stream = Some(remote);
            followed.failure = None;
            let payload = if remote {
                json!({"cwd": cwd})
            } else {
                json!({"cwd": cwd, "includeRemote": false, "omitWorkingTreeFiles": true})
            };
            self.send(Action::Stream {
                key: stream_key(&cwd, remote),
                method: "subscribeVcsStatus",
                payload,
            });
        }
    }

    /// The connection dropped. The streams come back with it, but for those that the server ended;
    /// the worktrees on their way may have been made or not, and nobody will say.
    pub(crate) fn thread_repositories_lost(&mut self) {
        let state = &mut self.thread_repositories;
        for followed in state.statuses.values_mut() {
            if followed.failure.is_some() {
                followed.stream = None;
            }
        }
        for reading in state.task_folders.values_mut() {
            reading.asked = None;
            reading.wanted = true;
        }
        for adding in std::mem::take(&mut state.adding).into_values() {
            self.not_added(
                &adding.name,
                "The connection dropped. The worktree may still have been made: it shows here if so.",
            );
        }
    }

    /// Another server: its threads have other folders. What was asked for is kept by server.
    pub(crate) fn forget_thread_repositories(&mut self) {
        let state = std::mem::take(&mut self.thread_repositories);
        self.thread_repositories.serial = state.serial;
        self.thread_repositories.pinned = state.pinned;
    }

    fn not_added(&mut self, name: &str, reason: &str) {
        let toast = Toast::new(Kind::Error, format!("Could not add {name}"));
        self.toasts.add(toast.description(reason));
    }

    /// What came of the requests and streams made here; false for other keys.
    pub(crate) fn thread_repositories_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        let state = &mut self.thread_repositories;
        if let Some(stream) = key.strip_prefix(STATUS) {
            let (reads, cwd) = stream.split_once(':').unwrap_or_default();
            let followed = state.statuses.get_mut(cwd);
            // What was sent before a stream was stopped may still arrive.
            let current = |one: &&mut Followed| one.stream == Some(reads == "remote");
            if let Some(followed) = followed.filter(current) {
                match result {
                    Ok(event) => {
                        let known = std::mem::take(&mut followed.status);
                        followed.status = repositories::status_after(known, event);
                    }
                    Err(error) => followed.failure = Some(error.clone()),
                }
            }
            return true;
        }
        if key.starts_with(FOLDER) {
            let mut readings = state.task_folders.values_mut();
            if let Some(reading) = readings.find(|r| r.asked.as_deref() == Some(key)) {
                reading.asked = None;
                reading.failure = None;
                match result {
                    Ok(answer) => reading.folder = Some(TaskFolder::of(answer)),
                    // The server is older than task folders: the thread has none.
                    Err(error) if error == UNKNOWN_REQUEST => reading.folder = Some(None),
                    Err(error) => reading.failure = Some(error.clone()),
                }
            }
            return true;
        }
        if !key.starts_with(ADD) {
            return false;
        }
        let mut adding = state.adding.iter();
        let Some((thread, _)) = adding.find(|(_, adding)| adding.key == key) else {
            return true;
        };
        let thread = thread.clone();
        let Some(added) = state.adding.remove(&thread) else {
            return true;
        };
        // The card may show another thread since.
        let here = state.card.thread == thread;
        if let Some(reading) = state.task_folders.get_mut(&added.worktree) {
            // An answer on its way is from before.
            reading.asked = None;
            match result.as_ref().ok().and_then(TaskFolder::read) {
                Some(folder) => reading.folder = Some(Some(folder)),
                None => reading.wanted = true,
            }
        }
        match result {
            Ok(_) if here => {
                state.card.all = true;
                state.card.opened = Some(added.path);
                state.card.actions = false;
            }
            Ok(_) => {}
            Err(error) => self.not_added(&added.name, error),
        }
        true
    }

    /// Has the server say whether the worktree of `thread` is a task folder, whatever its project
    /// has now, and again when the card `opens` on it.
    fn follow_task_folder(&mut self, thread: &Thread, project: &Project, opens: bool) {
        // A server that says nothing of a project's folders does not know the question.
        let answers = project.tracked_folders.is_some() && self.access.may(FILES_READ);
        let Some(worktree) = thread.worktree_path.as_ref().filter(|_| answers) else {
            return;
        };
        let connected = self.connected();
        let state = &mut self.thread_repositories;
        let known = state.task_folders.contains_key(worktree);
        if !known && state.task_folders.len() >= FOLDERS_KEPT {
            state.task_folders.clear();
        }
        let reading = state.task_folders.entry(worktree.clone()).or_default();
        reading.wanted |= opens || !known;
        if !connected || !std::mem::take(&mut reading.wanted) {
            return;
        }
        let key = state.next_key(FOLDER);
        if let Some(reading) = state.task_folders.get_mut(worktree) {
            reading.asked = Some(key.clone());
        }
        self.send_request(
            key,
            "workspace.taskFolder",
            json!({"worktreePath": worktree}),
        );
    }

    /// The same, for the thread in sight.
    pub(crate) fn follow_own_task_folder(&mut self) {
        if let Some(thread) = self.current_thread()
            && let Some(project) = self.state.project(&thread.project_id).cloned()
        {
            self.follow_task_folder(&thread, &project, false);
        }
    }

    /// The task folder that the folder `cwd` is, `Some(None)` when it is none; `None` until the
    /// server said.
    pub(crate) fn task_folder_at(&self, cwd: &str) -> Option<Option<&TaskFolder>> {
        let Some(reading) = self.thread_repositories.task_folders.get(cwd) else {
            return Some(None);
        };
        match &reading.folder {
            Some(folder) => Some(folder.as_ref()),
            // As T3 does.
            None => reading.failure.as_ref().map(|_| None),
        }
    }

    /// Whether the folder that the open thread or draft works in is a repository for Git to act on
    /// (`folderIsRepo`). The task folder of a plain project only links to the project's files, and
    /// can be inside a repository of someone else's.
    pub(crate) fn own_folder_is_repo(&self) -> bool {
        let cwd = self.workspace_cwd();
        let task_folder = cwd.and_then(|cwd| self.task_folder_at(&cwd)).flatten();
        self.workspace_is_repo() && !task_folder.is_some_and(|folder| folder.shares_project)
    }

    /// The section of `thread`; `None` when it has no repository to show and none to add.
    pub(crate) fn thread_repositories(
        &mut self,
        ui: &Ui,
        thread: &Thread,
        detail: &Detail,
    ) -> Option<Section> {
        let opens = self.thread_repositories.card.thread != thread.id;
        if opens {
            self.thread_repositories.card = Card {
                thread: thread.id.clone(),
                ..Card::default()
            };
        }
        let project = self.state.project(&thread.project_id)?.clone();
        if self.is_scratch(&project) {
            return None;
        }
        self.follow_task_folder(thread, &project, opens);
        let readings = &self.thread_repositories.task_folders;
        let worktree = thread.worktree_path.as_ref();
        let reading = worktree.and_then(|worktree| readings.get(worktree));
        let failure = reading.and_then(|reading| reading.failure.clone());
        let task_folder = match reading.map(|reading| &reading.folder) {
            // Where the thread has what it changed is not known yet.
            Some(None) if failure.is_none() && self.access.may(FILES_READ) => return None,
            answer => answer.cloned().flatten().flatten(),
        };
        let own = self.workspace_cwd();
        let revision = self.detail_revision(&thread.id);
        let changed = self
            .thread_repositories
            .changed
            .get(&thread.id, revision, || {
                Arc::new(repositories::changed(detail))
            });
        let pinned = self.pinned_repositories(&thread.id);
        let reach = Reach {
            changed: &changed,
            pinned: &pinned,
            own: own.as_deref(),
            task_folder: task_folder.as_ref(),
            shares_folders: thread.worktree_path.is_none() && has_folders(&project),
        };
        let reaches = reach.shares_folders || reach.task_folder.is_some();
        let sections = repositories::sections(reach);
        let all: Vec<&GitRepository> = sections.iter().map(|s| &s.repository).collect();
        let writes = reach.task_folder.is_none() || self.access.may(GIT_WRITE);
        let adds = reaches && writes && self.access.may(FILES_READ);
        let offered = if adds {
            self.offered(&project, reach)
        } else {
            Vec::new()
        };
        let shown = all.iter().map(|r| (r.name.as_str(), r.path.as_str()));
        let places = shown.chain(offered.iter().map(|r| (r.name.as_str(), r.path.as_str())));
        // Together: one that can be added may have the name of one that is there.
        let mut names = names(places.collect(), &project.workspace_root);
        let offered = offered
            .into_iter()
            .zip(names.split_off(all.len()))
            .collect();

        let mut parts = Vec::new();
        if let Some(error) = &failure {
            let words = format!("Could not read this thread's repositories: {error}");
            parts.push(section::note(ui, words));
        }
        // A plain folder has no Git control of its own: it says where those of its repositories
        // will be.
        if sections.is_empty() && reaches && !self.own_folder_is_repo() {
            let words = match reach.task_folder {
                None => "Repositories appear here once this thread changes them.",
                Some(_) => "This thread has no repository worktrees yet.",
            };
            parts.push(section::note(ui, words.into()));
        }
        let shown = if self.thread_repositories.card.all {
            sections.len()
        } else {
            sections.len().min(SECTIONS_SHOWN)
        };
        for (one, name) in sections.iter().zip(names).take(shown) {
            let place = Place {
                cwd: one.repository.cwd.clone(),
                name,
                thread: Some(thread.id.clone()),
                own: false,
            };
            let removable = one.origin == Origin::Pinned;
            self.repository_parts(ui, &one.repository.path, place, removable, &mut parts);
        }
        if sections.len() > SECTIONS_SHOWN {
            let label = match sections.len() - shown {
                0 => "Show fewer".to_owned(),
                hidden => format!("Show {hidden} more"),
            };
            parts.push(Part::Row(Row::plain(
                label,
                Pick::All(shown < sections.len()),
            )));
        }
        if adds {
            self.addable_parts(ui, &project, offered, &mut parts);
        }
        // Before the line is drawn, and only if it is: a screen reader's tree breaks off on a
        // control that has the keyboard and is not there.
        let focus = self.thread_repositories.card.focus.take();
        if let Some(id) = focus.filter(|id| parts.iter().any(|part| part.is(*id))) {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        (!parts.is_empty()).then_some(Section { parts })
    }

    /// The line of the repository at `path`, and what it opens on.
    fn repository_parts(
        &mut self,
        ui: &Ui,
        path: &str,
        place: Place,
        removable: bool,
        parts: &mut Vec<Part>,
    ) {
        let state = &mut self.thread_repositories;
        let opened = state.card.opened.as_deref() == Some(path);
        let actions = state.card.actions;
        state.wanted.insert(place.cwd.clone(), opened);
        let followed = state.statuses.get(&place.cwd);
        let status = followed.map(|f| &f.status).filter(|s| !s.is_null());
        let summary = status.map(repositories::summary);
        let repository = summary.as_ref().is_none_or(|summary| summary.is_repository);
        parts.push(Part::Repository(Repository {
            path: path.to_owned(),
            cwd: named(&place.cwd),
            name: place.name.clone(),
            opened,
            failure: followed.and_then(|f| f.failure.clone()),
            summary,
        }));
        if !opened {
            return;
        }
        if repository {
            let (action, icon) = self.git_quick_action(&place);
            parts.push(Part::Quick(Quick {
                action,
                icon,
                lists: actions,
                place: place.clone(),
            }));
            let items = actions.then(|| self.git_items(&place));
            for item in items.into_iter().flatten() {
                parts.push(if item.note.is_some() {
                    section::note(ui, item.label)
                } else {
                    Part::Row(Row::action(item, place.clone()))
                });
            }
        } else {
            let making = self.vcs_init.as_ref();
            let words = match making == Some(&place.cwd) {
                true => "Initializing...",
                false => "Initialize Git",
            };
            let mut row = Row::plain(words.to_owned(), Pick::Initialize(place.cwd));
            if making.is_some() || !self.access.may(GIT_WRITE) {
                row = row.disabled();
            }
            parts.push(Part::Row(row.icon("git-branch-plus").inside()));
        }
        if removable {
            let words = "Remove from this thread".to_owned();
            let row = Row::plain(words, Pick::Remove(path.to_owned()));
            parts.push(Part::Row(row.icon("pin-off").inside()));
        }
    }

    /// Those that the open list of the others has to offer.
    fn offered(&mut self, project: &Project, reach: Reach) -> Vec<Named> {
        let state = &self.thread_repositories;
        if !state.card.lists || state.adding.contains_key(&state.card.thread) {
            return Vec::new();
        }
        self.follow_folders(&project.id);
        let listing = self.folders.of(&project.id);
        let folders = listing.and_then(|listing| listing.folders());
        folders.map_or_else(Vec::new, |folders| addable(folders, reach))
    }

    /// "Other repositories...", and the list it opens on: each of `offered` with what it is called.
    fn addable_parts(
        &self,
        ui: &Ui,
        project: &Project,
        offered: Vec<(Named, String)>,
        parts: &mut Vec<Part>,
    ) {
        let state = &self.thread_repositories;
        let lists = state.card.lists;
        if let Some(adding) = state.adding.get(&state.card.thread) {
            let words = format!("Adding a worktree of {}...", adding.name);
            let row = Row::plain(words, Pick::List(false)).icon("plus");
            parts.push(Part::Row(row.disabled()));
            return;
        }
        let row = Row::plain("Other repositories...".into(), Pick::List(!lists));
        parts.push(Part::Row(row.icon("plus")));
        if !lists {
            return;
        }
        let listing = self.folders.of(&project.id);
        if listing.and_then(|listing| listing.folders()).is_none() {
            let failure = listing.and_then(|listing| listing.failure());
            let words = failure.unwrap_or("Loading repositories...").to_owned();
            parts.push(section::note(ui, words));
            return;
        }
        if offered.is_empty() {
            parts.push(section::note(ui, "No other repositories".into()));
        }
        for (folder, name) in offered {
            let path = named(&folder.path);
            let row = Row::plain(name, Pick::Add(folder));
            let row = row.icon("folder-git").tip(path).inside();
            parts.push(Part::Row(row));
        }
    }

    fn pinned_repositories(&self, thread: &str) -> Vec<Named> {
        let pinned = &self.thread_repositories.pinned;
        pinned
            .get(&self.draft_scope(thread))
            .cloned()
            .unwrap_or_default()
    }

    /// Does what a press in the section asked, on the card of `thread`.
    pub(crate) fn repositories_picked(&mut self, ctx: &Context, thread: &Thread, pick: Pick) {
        // The control pressed goes away with some: the keyboard goes on from what comes of it.
        let keyboard = ctx.input(|i| !i.pointer.any_released());
        let follow = |id: Id| keyboard.then_some(id);
        let scope = self.draft_scope(&thread.id);
        let state = &mut self.thread_repositories;
        let card = &mut state.card;
        match pick {
            Pick::Open(path) => {
                card.opened = Some(path).filter(|path| card.opened.as_ref() != Some(path));
                card.actions = false;
            }
            Pick::All(all) => card.all = all,
            Pick::Actions(lists) => card.actions = lists,
            Pick::List(lists) => card.lists = lists,
            Pick::Quick(place) => self.run_quick_git_action(place),
            Pick::Action(id, place) => {
                card.actions = false;
                self.run_git_item(&id, place);
            }
            Pick::Initialize(cwd) => self.initialize_git(cwd),
            Pick::Remove(path) => {
                card.opened = None;
                card.focus = follow(section::other_id());
                if let Some(pinned) = state.pinned.get_mut(&scope) {
                    pinned.retain(|one| one.path != path);
                }
            }
            Pick::Add(folder) if thread.worktree_path.is_none() => {
                card.lists = false;
                card.opened = Some(folder.path.clone());
                card.actions = false;
                card.focus = follow(section::repository_id(&folder.path));
                let pinned = state.pinned.entry(scope).or_default();
                // Beyond the first few, it would land out of sight.
                card.all |= pinned.len() >= SECTIONS_SHOWN;
                if !pinned.iter().any(|one| one.path == folder.path) {
                    pinned.push(folder);
                }
            }
            Pick::Add(folder) => {
                card.lists = false;
                card.focus = follow(section::other_id());
                let key = state.next_key(ADD);
                let adding = Adding {
                    key: key.clone(),
                    worktree: thread.worktree_path.clone().unwrap_or_default(),
                    path: folder.path.clone(),
                    name: named(&folder.name),
                };
                state.adding.insert(thread.id.clone(), adding);
                let payload = json!({"threadId": thread.id, "repositoryPath": folder.path});
                self.send_request(key, "workspace.addTaskFolderRepository", payload);
            }
        }
    }
}

/// What repositories are called, each by its name and its path: two of one name are told apart by
/// where they are.
fn names(places: Vec<(&str, &str)>, project_root: &str) -> Vec<String> {
    let twins = |name: &str| places.iter().filter(|(other, _)| *other == name).count() > 1;
    let name = |(name, path): &(&str, &str)| {
        if twins(name) {
            named(&shown_path(path, project_root))
        } else {
            named(name)
        }
    };
    places.iter().map(name).collect()
}
