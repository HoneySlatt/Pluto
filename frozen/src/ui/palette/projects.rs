//! The palette's steps that add a project (`CommandPaletteAddProject.tsx`, and the add project
//! parts of `CommandPalette.tsx`): one made from a name, a folder of the server, a repository to
//! clone. The step that chooses a thread's folder walks the server's folders the same way.
//!
//! The address of a repository may hold a password. What is typed of it is erased with its step,
//! and never comes back to the screen: the next step has only what `CloneAddress` shows.

use pluto_core::clone_address::{CloneAddress, misses_repository};
use pluto_core::projects::{self, Place};
use pluto_core::repositories::{self, Named};
use pluto_core::undrawn::named;
use serde_json::{Value, json};
use zeroize::Zeroize;

use super::{Action, Browse, Icon, Item, PaletteState, View};
use crate::app::App;
use crate::model::Project;
use crate::theme;
use crate::ui::project_requests::{Asked, Here, UNREADABLE};
use crate::ui::settings::SOURCE_CONTROL_PAGE;
use crate::ui::toasts::{Kind, Toast};

/// The longest name `projects.createNew` takes.
const NAME_MAX: usize = 200;
const CHECKING: &str = "Checking this folder…";

/// Where the repository to clone is looked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Url,
    GitHub,
}

impl Source {
    /// What stands in place of the list.
    pub(super) fn hint(self) -> &'static str {
        match self {
            Source::Url => "Enter a Git clone URL and press Enter to continue.",
            Source::GitHub => "Enter a repository path and press Enter to look it up.",
        }
    }
}

/// What the steps hold beside what is typed. It goes with them.
#[derive(Default)]
pub(super) struct Adding {
    cloning: Option<Cloning>,
    /// The thread whose folder is chosen, and whether its whole project's is.
    moving: Option<(String, bool)>,
    /// The project that the folder chosen goes into.
    into: Option<String>,
    /// The request that the step waits for.
    pending: Option<u64>,
    /// Why the server refused the folder.
    error: Option<String>,
}

struct Cloning {
    address: CloneAddress,
    /// `owner/name`, once GitHub knows it.
    name: Option<String>,
    /// The clone's own folder, kept at the end of the path while folders are walked.
    folder: String,
}

/// A line above the list.
pub(super) struct Note {
    pub text: String,
    pub tone: Tone,
}

#[derive(Clone, Copy)]
pub(super) enum Tone {
    Strong,
    Plain,
    Warning,
    Error,
}

/// What a step shows beside its field and its list.
pub(super) struct Step {
    pub placeholder: &'static str,
    pub submit: &'static str,
    pub ready: bool,
    pub notes: Vec<Note>,
}

/// What stands at the path typed.
enum Chosen {
    /// Its folder is not listed yet.
    Unknown,
    /// Its folder is, without it: the server is asked what stands there.
    Unlisted,
    /// A folder, by its path as the server writes it.
    Folder(String),
    Missing(String),
    /// What the server cannot say anything of.
    Unread(String),
    /// No path the server could take.
    Refused(&'static str),
}

impl Chosen {
    /// What `listing` says of the folder `path` that it was asked for.
    fn from(listing: &Browse, path: String, loading: Self) -> Self {
        match listing {
            Browse::Loading => loading,
            Browse::Missing => Chosen::Missing(path),
            Browse::NotFolder => Chosen::Refused("This is not a folder."),
            Browse::Failed(_) => Chosen::Unread(path),
            Browse::Loaded { parent, .. } => Chosen::Folder(projects::trimmed(parent).to_owned()),
        }
    }

    /// The path to send, once the button can say what is done with it.
    fn path(&self) -> Option<&str> {
        match self {
            Chosen::Folder(path) | Chosen::Missing(path) | Chosen::Unread(path) => Some(path),
            Chosen::Unknown | Chosen::Unlisted | Chosen::Refused(_) => None,
        }
    }
}

/// A typed path, as folders are walked from it.
struct Walk {
    /// The whole path, as the server is given it.
    path: String,
    /// The folder to list, as the server is given it.
    folder: String,
    /// The same folder, as it is typed.
    base: String,
    /// The start of a name in it.
    name: String,
}

impl Walk {
    fn from(typed: &str, path: String) -> Self {
        let last = typed.rsplit('/').next().unwrap_or_default();
        if matches!(last, "" | "." | ".." | "~") {
            return Self {
                folder: projects::as_folder(&path),
                base: projects::as_folder(typed),
                name: String::new(),
                path,
            };
        }
        Self {
            folder: projects::split_path(&path).0.to_owned(),
            base: projects::split_path(typed).0.to_owned(),
            name: last.to_owned(),
            path,
        }
    }
}

fn note(tone: Tone, text: impl Into<String>) -> Note {
    Note {
        text: text.into(),
        tone,
    }
}

impl PaletteState {
    /// Shows `view` over the others, with `query` typed.
    pub(super) fn enter(&mut self, view: View, query: String) {
        self.stack.push(view);
        self.retype(query);
    }

    /// Back to the view before, as it was at first.
    pub(super) fn back(&mut self) {
        self.stack.pop();
        self.adding = Adding::default();
        self.retype(String::new());
    }

    /// Puts `query` in the field, in place of a text that may hold a password.
    fn retype(&mut self, query: String) {
        self.query.zeroize();
        self.query = query;
        self.focus = true;
        self.typed();
    }

    /// The text of the field changed.
    pub(super) fn typed(&mut self) {
        self.highlight = 0;
        self.keyboard_moved = false;
        self.adding.error = None;
    }

    /// Whether the step on screen waits for the server.
    pub(super) fn waits(&self) -> bool {
        self.adding.pending.is_some()
    }

    /// Whether the step on screen waited for the request `number`, which has just ended.
    fn waited(&mut self, number: u64) -> bool {
        self.adding.pending.take_if(|n| *n == number).is_some()
    }
}

impl App {
    /// Asks again for what `view` shows of the server, and returns what its field starts with.
    pub(super) fn prepare_project_view(&mut self, view: &View) -> String {
        match view {
            View::Browse => {
                self.browse.clear();
                return self.base_folder();
            }
            View::AddProject => {
                let unknown = !matches!(self.discovery.result, Some(Ok(_)));
                if unknown && !self.discovery.pending && self.connected() {
                    self.request_discovery();
                }
            }
            _ => {}
        }
        String::new()
    }

    fn base_folder(&self) -> String {
        let setting = &self.state.config["settings"]["addProjectBaseDirectory"];
        projects::base_folder(setting.as_str())
    }

    /// Where the server makes new projects, when it does.
    pub(super) fn new_projects_root(&self) -> Option<&str> {
        let root = self.state.config["newProjectsRoot"].as_str();
        root.filter(|root| !root.trim().is_empty())
    }

    /// Opens the step that chooses the folder of `thread`, or of its whole project.
    pub(crate) fn choose_thread_folder(&mut self, thread: &str, whole_project: bool) {
        self.browse.clear();
        self.palette = PaletteState::default();
        self.palette.open = true;
        let base = self.base_folder();
        self.palette.enter(View::ThreadFolder, base);
        self.palette.adding.moving = Some((thread.to_owned(), whole_project));
    }

    /// Opens the step that chooses a folder for `project` to have beside its own. It starts where
    /// the project's folder is: a repository next to it is the common case.
    pub(crate) fn choose_project_folder(&mut self, project: &str) {
        let Some(root) = self.state.project(project).map(|p| &p.workspace_root) else {
            return;
        };
        let own = projects::as_folder(root);
        let start = projects::parent_of(&own).unwrap_or(&own).to_owned();
        self.browse.clear();
        self.palette = PaletteState::default();
        self.palette.open = true;
        self.palette.enter(View::ProjectFolder, start);
        self.palette.adding.into = Some(project.to_owned());
    }

    /// The project that the step on screen adds a folder to, while it is there.
    fn folder_goes_into(&self) -> Option<&Project> {
        let project = self.palette.adding.into.as_deref();
        project.and_then(|id| self.state.project(id))
    }

    /// The ways to add a project that this server has.
    pub(super) fn project_sources(&self) -> Vec<Item> {
        let item = |icon, title, about: &str, action| {
            let mut item = Item::new(icon, title, action);
            item.subtitle = Some(about.to_owned());
            item
        };
        let mut items = Vec::new();
        if self.new_projects_root().is_some() {
            items.push(item(
                "folder-git-2",
                "New project",
                "Start a new Git repository from a name",
                Action::Push(View::NewProject),
            ));
        }
        items.push(item(
            "folder-plus",
            "Local folder",
            "Browse a folder on disk",
            Action::Push(View::Browse),
        ));
        if !self.capability("projectCloneTracking") {
            return items;
        }
        items.push(item(
            "link",
            "Git URL",
            "Clone from a remote URL",
            Action::Push(View::Repository(Source::Url)),
        ));
        let offered = &self.state.config["settings"]["offeredSourceControlProviders"]["github"];
        if *offered == false {
            return items;
        }
        // While the server looks, GitHub is taken as ready: a lookup says what is wrong.
        let found = self.discovery.result.as_ref();
        let blocked = found.and_then(|found| projects::github_blocked(found.as_ref().ok()));
        let settings = |app: &mut App| app.open_settings_page(SOURCE_CONTROL_PAGE);
        let (about, action) = match &blocked {
            None => (
                "Clone GitHub owner/repo",
                Action::Push(View::Repository(Source::GitHub)),
            ),
            Some(hint) => (hint.as_str(), Action::Call(settings)),
        };
        let mut github = item("github", "GitHub repository", about, action);
        github.icon = Icon::Brand("github", theme::foreground());
        github.badge = blocked.is_some().then_some("Setup Required");
        items.push(github);
        items
    }

    /// The path typed, or the one an empty field stands for.
    fn walk(&self) -> Result<Walk, &'static str> {
        let typed = match self.palette.query.trim() {
            "" => self.base_folder(),
            typed => typed.to_owned(),
        };
        let current = match self.folder_goes_into() {
            Some(project) => Some(project.workspace_root.clone()),
            None => self.workspace_cwd(),
        };
        let path = projects::resolve_path(&typed, current.as_deref())?;
        Ok(Walk::from(&typed, path))
    }

    /// The listing of `folder`, asked for the first time it is needed.
    fn listing(&mut self, folder: &str) -> &Browse {
        let key = format!("browse:{folder}");
        // Without a connection it would fail, and stay so once there is one.
        if self.connected() && !self.browse.contains_key(&key) {
            self.browse.insert(key.clone(), Browse::Loading);
            let path = json!({"partialPath": folder});
            self.send_request(key.clone(), "filesystem.browse", path);
        }
        self.browse.get(&key).unwrap_or(&Browse::Loading)
    }

    fn chosen_folder(&mut self) -> Chosen {
        let Walk {
            path, folder, name, ..
        } = match self.walk() {
            Ok(walk) => walk,
            Err(reason) => return Chosen::Refused(reason),
        };
        let listing = self.listing(&folder);
        let Browse::Loaded { entries, .. } = listing else {
            return Chosen::from(listing, path, Chosen::Unknown);
        };
        if name.is_empty() {
            return Chosen::from(listing, path, Chosen::Unknown);
        }
        if let Some((_, whole)) = entries.iter().find(|(entry, _)| *entry == name) {
            return Chosen::Folder(whole.clone());
        }
        // A listing leaves files out, and everything when the server may not read the folder.
        let itself = projects::as_folder(&path);
        Chosen::from(self.listing(&itself), path, Chosen::Unlisted)
    }

    /// What stands in place of the folders when there is none.
    pub(super) fn no_folder(&mut self) -> Option<String> {
        let walk = self.walk().ok()?;
        if !self.connected() {
            return None;
        }
        let text = match self.listing(&walk.folder) {
            Browse::Loading => "Loading folders...",
            Browse::Loaded { .. } if walk.name.is_empty() => "No folders to show.",
            // A note says it, or the list.
            _ => return None,
        };
        Some(text.to_owned())
    }

    /// The folders that the path typed may go on with, and the way up.
    pub(super) fn folder_rows(&mut self) -> Vec<Item> {
        let Ok(walk) = self.walk() else {
            return Vec::new();
        };
        let base = &walk.base;
        // The clone's own folder stays at the end.
        let cloning = self.palette.adding.cloning.as_ref();
        let own = cloning.map_or(String::new(), |cloning| cloning.folder.clone());
        let start = if own == walk.name { "" } else { &walk.name };
        let mut rows = Vec::new();
        if start.is_empty()
            && let Some(parent) = projects::parent_of(base)
        {
            let up = Action::BrowseInto(format!("{parent}{own}"));
            rows.push(Item::new("corner-left-up", "..", up));
        }
        let wanted = start.to_lowercase();
        match self.listing(&walk.folder) {
            Browse::Loaded { entries, .. } => {
                // Hidden folders show only once a dot is typed.
                let shown = entries.iter().filter(|(entry, _)| {
                    entry.to_lowercase().starts_with(&wanted)
                        && (wanted.starts_with('.') || !entry.starts_with('.'))
                });
                rows.extend(shown.map(|(entry, _)| {
                    let into = if *entry == own {
                        format!("{base}{entry}")
                    } else {
                        format!("{base}{entry}/{own}")
                    };
                    Item::new("folder", entry, Action::BrowseInto(into))
                }));
            }
            Browse::Failed(message) => {
                let again = Action::BrowseInto(format!("{base}{}", walk.name));
                let mut failed = Item::new("circle-alert", "Could not read this folder", again);
                failed.subtitle = Some(message.clone());
                rows.push(failed);
            }
            Browse::Loading | Browse::Missing | Browse::NotFolder => {}
        }
        rows
    }

    pub(super) fn browse_into(&mut self, path: String) {
        // What failed is asked for again.
        self.browse
            .retain(|_, listing| !matches!(listing, Browse::Failed(_)));
        self.palette.retype(path);
    }

    /// Tab, as in a shell: a folder alone in the list opens, several go as far as their names are
    /// the same.
    pub(super) fn completion(&self, rows: &[&Item]) -> Option<Action> {
        if self.palette.keyboard_moved {
            return Some(rows.get(self.palette.highlight)?.action.clone());
        }
        let folder = |row: &&&Item| matches!(row.icon, Icon::Lucide("folder"));
        let folders: Vec<&&Item> = rows.iter().filter(folder).collect();
        let (first, others) = folders.split_first()?;
        if others.is_empty() {
            return Some(first.action.clone());
        }
        if self.palette.adding.cloning.is_some() {
            return None;
        }
        let walk = self.walk().ok()?;
        let ends = first.title.char_indices().map(|(at, c)| at + c.len_utf8());
        let same = |end: &usize| {
            let start = &first.title[..*end];
            others.iter().all(|other| other.title.starts_with(start))
        };
        let shared = &first.title[..ends.take_while(same).last()?];
        let longer = shared.len() > walk.name.len();
        longer.then(|| Action::BrowseInto(format!("{}{shared}", walk.base)))
    }

    /// What `view` shows beside its list, when it is one of the steps.
    pub(super) fn project_step(&mut self, view: &View) -> Option<Step> {
        let busy = self.palette.waits();
        let typed = !self.palette.query.trim().is_empty();
        let mut step = match view {
            View::NewProject => Step {
                placeholder: "Project name",
                submit: if busy { "Creating" } else { "Create" },
                ready: typed,
                notes: self.new_project_notes(),
            },
            View::Repository(source) => {
                let (placeholder, submit) = match source {
                    Source::Url => ("Enter Git clone URL", "Continue"),
                    Source::GitHub => ("Enter GitHub repository (owner/repo)", "Lookup"),
                };
                Step {
                    placeholder,
                    submit: if busy { "Working" } else { submit },
                    ready: typed,
                    notes: Vec::new(),
                }
            }
            View::Browse => {
                let chosen = self.chosen_folder();
                let about = match chosen {
                    Chosen::Missing(_) => {
                        Some("Press Enter to create this folder and add it as a project.")
                    }
                    Chosen::Unlisted => Some(CHECKING),
                    _ => None,
                };
                let about = about.map(|text| note(Tone::Plain, text));
                Step {
                    placeholder: "Enter project path (e.g. ~/projects/my-app)",
                    submit: match chosen {
                        Chosen::Missing(_) | Chosen::Unlisted => "Create & Add",
                        _ => "Add",
                    },
                    ready: chosen.path().is_some(),
                    notes: about.into_iter().chain(unusable(&chosen)).collect(),
                }
            }
            View::CloneInto => {
                let chosen = self.chosen_folder();
                Step {
                    placeholder: "Enter project path (e.g. ~/projects/my-app)",
                    submit: match chosen {
                        _ if busy => "Cloning",
                        // The server makes the folder when it is missing.
                        Chosen::Missing(_) | Chosen::Unlisted | Chosen::Unread(_) => {
                            "Create & Clone"
                        }
                        _ => "Clone",
                    },
                    ready: chosen.path().is_some(),
                    notes: self.clone_notes(&chosen),
                }
            }
            View::ThreadFolder => {
                let chosen = self.chosen_folder();
                Step {
                    placeholder: "Choose a workspace folder",
                    submit: if busy { "Saving…" } else { "Use folder" },
                    // Only a folder that exists can take a thread.
                    ready: matches!(chosen, Chosen::Folder(_) | Chosen::Unread(_)),
                    notes: self.thread_folder_notes(&chosen),
                }
            }
            View::ProjectFolder => {
                let chosen = self.chosen_folder();
                Step {
                    placeholder: "/path/to/repository",
                    submit: if busy { "Adding\u{2026}" } else { "Add folder" },
                    ready: added(&chosen).is_some()
                        && self
                            .folder_goes_into()
                            .is_some_and(|project| self.folder_changing(&project.id).is_none()),
                    notes: self.project_folder_notes(&chosen),
                }
            }
            _ => return None,
        };
        step.ready &= !busy;
        if !self.connected() {
            step.ready = false;
            let lost = "The server is not connected.";
            step.notes.push(note(Tone::Warning, lost));
        }
        Some(step)
    }

    /// `NewProjectSummary`.
    fn new_project_notes(&self) -> Vec<Note> {
        let Some(root) = self.new_projects_root() else {
            return Vec::new();
        };
        let name = self.palette.query.trim();
        let folder = projects::new_folder(root, name).filter(|_| !name.is_empty());
        let place = match folder {
            Some(folder) => format!("Creates {folder}"),
            None => format!("Goes in {root}"),
        };
        let title = if name.is_empty() { "New project" } else { name };
        let about = "A new Git repository, with its first commit.";
        vec![
            note(Tone::Strong, title),
            note(Tone::Plain, place),
            note(Tone::Plain, about),
        ]
    }

    /// `RemoteRepositorySummary`, without a login, and what the clone does to the folder.
    fn clone_notes(&self, chosen: &Chosen) -> Vec<Note> {
        let Some(cloning) = &self.palette.adding.cloning else {
            return Vec::new();
        };
        let shown = cloning.address.shown();
        let mut notes = match &cloning.name {
            Some(name) => vec![note(Tone::Strong, name.as_str()), note(Tone::Plain, shown)],
            None => vec![note(Tone::Strong, shown)],
        };
        if cloning.address.holds_secret() {
            notes.push(note(
                Tone::Warning,
                "This address may hold a password or a token: Git keeps it in the clone's .git/config.",
            ));
        }
        if matches!(chosen, Chosen::Folder(_)) {
            notes.push(note(
                Tone::Plain,
                "This folder exists already: the clone starts only if it is empty.",
            ));
        }
        notes.push(note(
            Tone::Plain,
            "Cancelling the clone deletes what it has downloaded.",
        ));
        notes.extend(unusable(chosen));
        notes
    }

    fn thread_folder_notes(&self, chosen: &Chosen) -> Vec<Note> {
        let about = match self.palette.adding.moving {
            Some((_, true)) => "This project will use the folder you choose. No file is moved.",
            _ => "This thread will work in the folder you choose. No file is moved.",
        };
        let mut notes = vec![note(Tone::Plain, about)];
        match chosen {
            Chosen::Missing(_) => notes.push(note(Tone::Plain, "This folder does not exist.")),
            Chosen::Unlisted => notes.push(note(Tone::Plain, CHECKING)),
            _ => {}
        }
        notes.extend(unusable(chosen));
        let refusal = self.palette.adding.error.as_deref();
        notes.extend(refusal.map(|error| note(Tone::Error, error)));
        notes
    }

    fn project_folder_notes(&self, chosen: &Chosen) -> Vec<Note> {
        let Some(project) = self.folder_goes_into() else {
            return vec![note(Tone::Warning, "This project was removed.")];
        };
        let project = named(&project.title);
        let about = "Track a repository or folder anywhere on this project's machine.";
        let mut notes = vec![
            note(Tone::Strong, format!("Add folder to {project}")),
            note(Tone::Plain, about),
        ];
        match chosen {
            Chosen::Missing(_) => notes.push(note(Tone::Plain, "This folder does not exist.")),
            Chosen::Unlisted => notes.push(note(Tone::Plain, CHECKING)),
            Chosen::Folder(path) if added(chosen).is_none() => {
                let words = format!("{path} cannot be added: choose a folder in it.");
                notes.push(note(Tone::Plain, words));
            }
            _ => {}
        }
        notes.extend(unusable(chosen));
        let refusal = self.palette.adding.error.as_deref();
        notes.extend(refusal.map(|error| note(Tone::Error, error)));
        notes
    }

    /// The button of the step on screen, or Enter.
    pub(super) fn submit_project_step(&mut self) {
        let view = self.palette.view();
        if !self.project_step(&view).is_some_and(|step| step.ready) {
            return;
        }
        let pending = match view {
            View::NewProject => {
                let name: String = self.palette.query.trim().chars().take(NAME_MAX).collect();
                let payload = json!({"name": name});
                let here = self.here();
                Some(self.ask_project(Asked::New { name, here }, "projects.createNew", payload))
            }
            View::Repository(source) => self.submit_repository(source),
            View::Browse => {
                let chosen = self.chosen_folder();
                if let Some(path) = chosen.path() {
                    // Made only when the button said so.
                    self.add_project(path, matches!(chosen, Chosen::Missing(_)));
                }
                None
            }
            View::CloneInto => self.submit_clone(),
            View::ThreadFolder => self.submit_thread_folder(),
            View::ProjectFolder => self.submit_project_folder(),
            _ => None,
        };
        if pending.is_some() {
            self.palette.adding.pending = pending;
        }
    }

    fn submit_repository(&mut self, source: Source) -> Option<u64> {
        let address = CloneAddress::typed(&self.palette.query)?;
        if source == Source::Url {
            self.choose_destination(address, None);
            return None;
        }
        if misses_repository(&self.palette.query) {
            self.toasts.add(
                Toast::new(Kind::Error, "Repository name incomplete")
                    .description("Enter the full owner/repository name."),
            );
            return None;
        }
        let typed = self.palette.query.trim();
        let payload = json!({"provider": "github", "repository": typed});
        let asked = Asked::Repository(address);
        Some(self.ask_project(asked, "sourceControl.lookupRepository", payload))
    }

    /// The last step of a clone: where it goes, at first in the base folder.
    fn choose_destination(&mut self, address: CloneAddress, name: Option<String>) {
        let by_host = self.state.config["settings"]["ghqCloneLayout"] == true;
        let folder = address.directory(by_host);
        self.browse.clear();
        let path = format!("{}{folder}", self.base_folder());
        self.palette.enter(View::CloneInto, path);
        self.palette.adding.cloning = Some(Cloning {
            address,
            name,
            folder: projects::title_of(&folder).to_owned(),
        });
    }

    fn submit_clone(&mut self) -> Option<u64> {
        let chosen = self.chosen_folder();
        let address = self.palette.adding.cloning.as_ref()?.address.clone();
        let payload = projects::start_clone(&address, chosen.path()?);
        let here = self.here();
        let asked = Asked::Clone { address, here };
        Some(self.ask_project(asked, "projectClone.start", payload))
    }

    fn submit_thread_folder(&mut self) -> Option<u64> {
        let path = self.chosen_folder().path()?.to_owned();
        let (thread, whole_project) = self.palette.adding.moving.clone()?;
        let place = if whole_project {
            Place::ProjectFolder(path)
        } else {
            Place::Folder(path)
        };
        self.palette.adding.error = None;
        Some(self.move_thread(&thread, place))
    }

    fn submit_project_folder(&mut self) -> Option<u64> {
        let folder = added(&self.chosen_folder())?;
        let project = self.folder_goes_into()?.id.clone();
        self.palette.adding.error = None;
        self.change_folders(&project, &folder, true)
    }

    pub(in crate::ui) fn repository_found(
        &mut self,
        number: u64,
        typed: &CloneAddress,
        result: &Result<Value, String>,
    ) {
        // The user left the step: what was looked up is of no use.
        if !self.palette.waited(number) {
            return;
        }
        let refusal = match result {
            Ok(repository) => match CloneAddress::found(repository) {
                Some(address) => {
                    let name = repository["nameWithOwner"].as_str().map(str::to_owned);
                    self.choose_destination(address, name);
                    return;
                }
                None => UNREADABLE.to_owned(),
            },
            Err(error) => typed.scrub(error),
        };
        self.toasts
            .add(Toast::new(Kind::Error, "Repository lookup failed").description(refusal));
    }

    pub(in crate::ui) fn project_made(
        &mut self,
        number: u64,
        name: &str,
        here: &Here,
        result: &Result<Value, String>,
    ) {
        let waited = self.palette.waited(number);
        let refusal = match result {
            Ok(made) => match made["projectId"].as_str() {
                Some(id) => {
                    let path = made["workspaceRoot"].as_str().unwrap_or_default();
                    self.toasts.add(match made["commitError"].as_str() {
                        None => {
                            Toast::new(Kind::Success, format!("Created {name}")).description(path)
                        }
                        Some(error) => {
                            let title = format!("Created {name} without a first commit");
                            Toast::new(Kind::Warning, title)
                                .description(format!("{error} The project is in {path}."))
                        }
                    });
                    self.open_added_project(id, waited, here);
                    return;
                }
                None => UNREADABLE,
            },
            Err(error) => error.as_str(),
        };
        self.toasts
            .add(Toast::new(Kind::Error, "Could not create the project").description(refusal));
    }

    pub(in crate::ui) fn clone_started(
        &mut self,
        number: u64,
        address: &CloneAddress,
        here: &Here,
        result: &Result<Value, String>,
    ) {
        let waited = self.palette.waited(number);
        let refusal = match result {
            // Another project's when it already had this folder.
            Ok(started) => match started["projectId"].as_str() {
                // Its progress shows in the project, and in a toast elsewhere.
                Some(id) => {
                    self.open_added_project(id, waited, here);
                    return;
                }
                None => UNREADABLE.to_owned(),
            },
            Err(error) => address.scrub(error),
        };
        self.toasts
            .add(Toast::new(Kind::Error, "Clone failed").description(refusal));
    }

    /// Opens a draft in the project just added, unless the user went elsewhere meanwhile.
    fn open_added_project(&mut self, id: &str, waited: bool, here: &Here) {
        if waited {
            self.palette = PaletteState::default();
        }
        // The server answers with the project that had the folder already.
        self.bring_back(id);
        if self.palette.open || self.here() != *here {
            return;
        }
        self.settings_page = None;
        self.start_draft(Some(id.to_owned()));
    }

    /// The end of what a folder's step waited for, a thread's move or a project's change; `false`
    /// when it waited for none.
    pub(in crate::ui) fn folder_step_ended(&mut self, number: u64, refusal: Option<&str>) -> bool {
        if !self.palette.waited(number) {
            return false;
        }
        match refusal {
            Some(error) => self.palette.adding.error = Some(error.to_owned()),
            None => self.palette = PaletteState::default(),
        }
        true
    }
}

/// The folder to add to a project (`resolveTrackedFolderInput`). The server takes a whole path: one
/// that it could not list goes only if it was typed whole.
fn added(chosen: &Chosen) -> Option<Named> {
    let path = match chosen {
        Chosen::Folder(path) => path,
        Chosen::Unread(path) if path.starts_with('/') => path,
        _ => return None,
    };
    repositories::to_add(path)
}

/// Why nothing sure can be done with the path typed.
fn unusable(chosen: &Chosen) -> Option<Note> {
    match chosen {
        Chosen::Refused(reason) => Some(note(Tone::Plain, *reason)),
        Chosen::Unread(_) => Some(note(
            Tone::Plain,
            "The server cannot tell whether this folder exists.",
        )),
        _ => None,
    }
}
