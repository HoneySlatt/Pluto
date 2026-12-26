//! What the server is asked about projects, beside the commands of `projects.mutate`: a new
//! project, a clone, a thread that moves. Each request has its own number: an answer that comes
//! late, or once the user went elsewhere, never acts on what replaced it.

use std::collections::BTreeMap;

use pluto_core::clone_address::{CloneAddress, without_logins};
use pluto_core::projects::{self, Place, Standing};
use serde_json::{Value, json};

use crate::app::{App, Page};
use crate::ui::palette::Browse;
use crate::ui::project_missing::FolderCheck;
use crate::ui::project_move::MoveDialog;
use crate::ui::toasts::{Kind, Toast};

const KEY: &str = "projects:";
/// The server may have done what it was asked all the same.
pub(crate) const LOST: &str =
    "The connection dropped before the server answered. Look at your projects before trying again.";
/// An answer without what it is asked for.
pub(crate) const UNREADABLE: &str = "The server's answer could not be read.";

/// What was open when a project was asked for: it opens only over that.
#[derive(Clone, PartialEq)]
pub(crate) struct Here {
    thread: Option<String>,
    draft: Option<String>,
    settings: Option<usize>,
    /// What stands in place of the chat.
    page: Option<Page>,
}

pub(crate) enum Asked {
    /// A project made from its name.
    New { name: String, here: Here },
    /// The repository typed for GitHub.
    Repository(CloneAddress),
    /// The start of a clone; its progress comes by `subscribeProjectClones`.
    Clone { address: CloneAddress, here: Here },
    /// A thread's move.
    Move(Place),
    /// A thread without a project that becomes one.
    Promotion { thread: String, title: String },
    /// A folder that goes into a project, or out of it.
    Folder {
        project: String,
        path: String,
        added: bool,
    },
    /// Whether the open thread's folder is there.
    ThreadFolder,
    /// What stands at a path whose listing, by its key, failed or has nothing.
    Listing { key: String, listing: Browse },
}

#[derive(Default)]
pub(crate) struct ProjectRequests {
    last: u64,
    waiting: BTreeMap<u64, Asked>,
    pub(crate) moving: Option<MoveDialog>,
    pub(crate) folder: Option<FolderCheck>,
    /// The removal to ask about again, once the list has what the project gained.
    pub(crate) removal: Option<super::project_removal::Removal>,
}

impl App {
    pub(crate) fn here(&self) -> Here {
        Here {
            thread: self.selected.clone(),
            draft: self.draft_project_id.clone(),
            settings: self.settings_page,
            page: self.page,
        }
    }

    /// Sends a request, whose answer `project_answer` takes by the number returned.
    pub(crate) fn ask_project(
        &mut self,
        asked: Asked,
        method: &'static str,
        payload: Value,
    ) -> u64 {
        self.projects.last += 1;
        let number = self.projects.last;
        self.projects.waiting.insert(number, asked);
        self.send_request(format!("{KEY}{number}"), method, payload);
        number
    }

    /// An answer that concerns projects; `false` for the others.
    pub(crate) fn project_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if key == "project-clones" {
            return self.clone_result(key, &result.clone().map(projects::clones));
        }
        if let (true, Err(error)) = (key.starts_with("clone-action:"), result) {
            return self.clone_result(key, &Err(without_logins(error)));
        }
        if let Some(command) = key.strip_prefix("project-mutation:") {
            // Only those whose failure has a title.
            return self.command_settled(command, result.as_ref().err().map(String::as_str));
        }
        if let Some(path) = key.strip_prefix("browse:") {
            let key = key.to_owned();
            let listing = Browse::from_result(result.clone());
            // An error does not say whether the folder is missing, and a folder that the server may
            // not read is listed as an empty one.
            let vague = match &listing {
                Browse::Loaded { entries, .. } => entries.is_empty(),
                _ => true,
            };
            if vague {
                let asked = Asked::Listing { key, listing };
                let paths = json!({"paths": [path]});
                self.ask_project(asked, "filesystem.getMetadata", paths);
            } else {
                self.browse.insert(key, listing);
            }
            return true;
        }
        let Some(number) = key.strip_prefix(KEY) else {
            return false;
        };
        if let Ok(number) = number.parse() {
            self.project_answer(number, result);
        }
        true
    }

    fn project_answer(&mut self, number: u64, result: &Result<Value, String>) {
        let Some(asked) = self.projects.waiting.remove(&number) else {
            return;
        };
        match asked {
            Asked::New { name, here } => self.project_made(number, &name, &here, result),
            Asked::Repository(typed) => self.repository_found(number, &typed, result),
            Asked::Clone { address, here } => self.clone_started(number, &address, &here, result),
            Asked::Move(place) => self.thread_moved(number, &place, result),
            Asked::Promotion { title, .. } => {
                self.toasts.add(match result {
                    Ok(_) => Toast::new(Kind::Success, "Project created").description(title),
                    Err(error) => Toast::new(Kind::Error, "Could not turn thread into a project")
                        .description(error.clone()),
                });
            }
            Asked::Folder { project, added, .. } => {
                self.folders_changed(number, &project, added, result);
            }
            Asked::ThreadFolder => self.thread_folder_checked(number, result),
            Asked::Listing { key, listing } => {
                let standing = result.as_ref().ok().and_then(projects::standing);
                let listing = match (standing, listing) {
                    (Some(Standing::Folder), listing) => listing,
                    (Some(Standing::Other), _) => Browse::NotFolder,
                    (Some(Standing::Nothing), Browse::Failed(_)) => Browse::Missing,
                    (None, Browse::Failed(error)) => Browse::Failed(error),
                    // Listed, and nothing there: only a folder it may not read is both.
                    _ => Browse::Failed("The server may not read this folder.".into()),
                };
                self.browse.insert(key, listing);
            }
        }
    }

    /// Whether `thread` is becoming a project.
    pub(crate) fn becomes_project(&self, thread: &str) -> bool {
        self.projects.waiting.values().any(
            |asked| matches!(asked, Asked::Promotion { thread: waiting, .. } if waiting == thread),
        )
    }

    /// The folder that goes into `project` or out of it now, by its path, and whether it goes in.
    pub(crate) fn folder_changing(&self, project: &str) -> Option<(&str, bool)> {
        self.projects
            .waiting
            .values()
            .find_map(|asked| match asked {
                Asked::Folder {
                    project: changed,
                    path,
                    added,
                } if changed == project => Some((path.as_str(), *added)),
                _ => None,
            })
    }

    pub(crate) fn projects_connection_lost(&mut self) {
        let numbers: Vec<u64> = self.projects.waiting.keys().copied().collect();
        for number in numbers {
            self.project_answer(number, &Err(LOST.into()));
        }
        // What is on its way never comes, and the folders may change meanwhile.
        self.browse.clear();
        self.projects.folder = None;
    }

    /// Another server has other folders, projects and threads.
    pub(crate) fn forget_projects(&mut self) {
        self.projects = ProjectRequests {
            last: self.projects.last,
            ..Default::default()
        };
        self.browse.clear();
        self.palette = Default::default();
        // Its stream is asked for again.
        self.clones.clear();
        self.clones_streaming = false;
    }
}
