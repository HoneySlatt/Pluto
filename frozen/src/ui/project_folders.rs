//! The folders of a project beside its own, and Settings → Project → Repositories, which lists,
//! adds and removes them (`ProjectRepositoriesSettings.tsx`).
//!
//! The server reads them from its disk each time it is asked. So it is asked while something shows
//! them, and never on a timer: as a page, a menu or a new thread's composer begins to, and each
//! time the server says that the project's list changed, whoever changed it.
//! `pluto_core::repositories` reads what it answers.

mod page;
#[cfg(test)]
pub(in crate::ui) mod testing;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use pluto_core::projects;
use pluto_core::repositories::{self, Folder, Named};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::Project;
use crate::protocol::UNKNOWN_REQUEST;
use crate::ui::project_requests::Asked;
use crate::ui::toasts::{Kind, Toast};

/// Begins the keys of the requests made here.
const KEY: &str = "folders:";
/// What reading the server's folders takes.
pub(crate) const FILES_READ: &str = "filesystem:read";
/// Where a search of the settings leads: the list of a project's folders.
pub(crate) const REPOSITORIES_TARGET: &str = "project-repositories";

#[derive(Default)]
pub(crate) struct ProjectFolders {
    /// Tells a request from an earlier one.
    serial: u64,
    /// The server is older than these lists: it is not asked again.
    unsupported: bool,
    /// By project.
    listings: BTreeMap<String, Listing>,
    /// What a `.code-workspace` file names, for the project whose settings are open.
    scan: Option<Scan>,
}

#[derive(Default)]
pub(crate) struct Listing {
    /// The last frame that showed it.
    shown: u64,
    /// The project's folder and its list as the server had sent them when it was asked.
    root: String,
    tracked: Option<Vec<Value>>,
    /// To be asked for once the server can be.
    wanted: bool,
    /// The request on its way, by its key. Only its answer counts.
    asked: Option<String>,
    /// Kept while a newer list is on its way.
    folders: Option<Vec<Folder>>,
    failure: Option<String>,
}

struct Scan {
    project: String,
    root: String,
    key: String,
    answer: Value,
}

impl Listing {
    pub(crate) fn folders(&self) -> Option<&[Folder]> {
        self.folders.as_deref()
    }

    /// Why there is no list, or none that is new.
    pub(crate) fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    pub(crate) fn waits(&self) -> bool {
        self.wanted || self.asked.is_some()
    }
}

impl ProjectFolders {
    fn next_key(&mut self, what: &str) -> String {
        self.serial += 1;
        format!("{KEY}{what}:{}", self.serial)
    }

    pub(crate) fn of(&self, project: &str) -> Option<&Listing> {
        self.listings.get(project)
    }

    /// Reads the list of `project` again: something changed it.
    pub(crate) fn again(&mut self, project: &str) {
        if let Some(listing) = self.listings.get_mut(project) {
            listing.wanted = true;
        }
    }

    /// The user is back in the window: a folder may have changed on the disk meanwhile. What shows
    /// them has them read again, and nothing else does.
    pub(crate) fn window_back(&mut self) {
        for listing in self.listings.values_mut() {
            listing.wanted = true;
        }
    }

    /// The connection dropped: no answer will come, the lists may change meanwhile, and the server
    /// may come back in another version.
    pub(crate) fn connection_lost(&mut self) {
        self.unsupported = false;
        self.scan = None;
        for listing in self.listings.values_mut() {
            listing.asked = None;
            listing.wanted = true;
        }
    }

    /// Another server has other projects. It does not take the keys of the last one's requests.
    pub(crate) fn forget_server(&mut self) {
        *self = Self {
            serial: self.serial,
            ..Self::default()
        };
    }
}

impl App {
    /// Has the folders of `project` read while something shows them: called at each frame that
    /// does.
    pub(crate) fn follow_folders(&mut self, project: &str) {
        let connected = self.connected();
        let may_read = self.access.may(FILES_READ);
        let frame = self
            .egui_ctx
            .as_ref()
            .map_or(0, |c| c.cumulative_frame_nr());
        let Some(known) = self.state.project(project) else {
            self.folders.listings.remove(project);
            return;
        };
        let folders = &mut self.folders;
        if folders.unsupported {
            return;
        }
        if !folders.listings.contains_key(project) {
            // Those of the projects removed since.
            let projects = &self.state.projects;
            let there = |id: &str| projects.iter().any(|project| project.id == id);
            folders.listings.retain(|id, _| there(id));
        }
        let listing = folders.listings.entry(project.to_owned()).or_default();
        let opens = listing.shown + 1 < frame || listing.shown == 0;
        listing.shown = frame;
        let changed =
            listing.root != known.workspace_root || listing.tracked != known.tracked_folders;
        if opens || changed {
            listing.wanted = true;
            listing.root = known.workspace_root.clone();
            listing.tracked = known.tracked_folders.clone();
        }
        if listing.wanted && connected && may_read {
            let key = self.folders.next_key("list");
            if let Some(listing) = self.folders.listings.get_mut(project) {
                listing.wanted = false;
                listing.asked = Some(key.clone());
            }
            let payload = json!({"projectId": project});
            self.send_request(key, "workspace.listFolders", payload);
        }
    }

    /// Whether the server lists the folders of `project`: an older one says nothing of them, and
    /// nothing is shown before it is known to.
    pub(crate) fn lists_folders(&self, project: &Project) -> bool {
        let listing = self.folders.of(&project.id);
        let answered = listing.is_some_and(|l| l.folders.is_some() || l.failure.is_some());
        !self.folders.unsupported && (answered || project.tracked_folders.is_some())
    }

    /// Has the workspace file of `project` read, once as its settings open.
    fn scan_folders(&mut self, project: &Project) {
        let known =
            self.folders.scan.as_ref().is_some_and(|scan| {
                scan.project == project.id && scan.root == project.workspace_root
            });
        if known || !self.connected() || !self.access.may(FILES_READ) {
            return;
        }
        let key = self.folders.next_key("scan");
        self.folders.scan = Some(Scan {
            project: project.id.clone(),
            root: project.workspace_root.clone(),
            key: key.clone(),
            answer: Value::Null,
        });
        let payload = json!({"workspaceRoot": project.workspace_root});
        self.send_request(key, "workspace.scanFolders", payload);
    }

    /// The answers to the requests made here.
    pub(crate) fn folders_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if !key.starts_with(KEY) {
            return false;
        }
        let folders = &mut self.folders;
        if let Some(scan) = folders.scan.as_mut().filter(|scan| scan.key == key) {
            // Without it, nothing is offered: the folders themselves are listed all the same.
            scan.answer = result.clone().unwrap_or_default();
            return true;
        }
        let mut listings = folders.listings.values_mut();
        let Some(listing) = listings.find(|l| l.asked.as_deref() == Some(key)) else {
            return true;
        };
        listing.asked = None;
        let answer = match result {
            Ok(answer) => repositories::folders(answer).map_err(str::to_owned),
            Err(error) if error == UNKNOWN_REQUEST => {
                folders.unsupported = true;
                folders.listings.clear();
                return true;
            }
            Err(error) => Err(error.clone()),
        };
        match answer {
            Ok(list) => {
                listing.folders = Some(list);
                listing.failure = None;
            }
            Err(error) => listing.failure = Some(error),
        }
        true
    }

    /// Adds `folder` to the project, or takes the one at its path out of it. The server applies it
    /// to its own list. `None` when another change is on its way.
    pub(crate) fn change_folders(
        &mut self,
        project: &str,
        folder: &Named,
        added: bool,
    ) -> Option<u64> {
        if self.folder_changing(project).is_some() {
            return None;
        }
        let command = if added {
            projects::track_folder(project, folder)
        } else {
            projects::untrack_folder(project, &folder.path)
        };
        let asked = Asked::Folder {
            project: project.to_owned(),
            path: folder.path.clone(),
            added,
        };
        Some(self.ask_project(asked, "projects.mutate", command))
    }

    /// A change of the folders of a project ended.
    pub(in crate::ui) fn folders_changed(
        &mut self,
        number: u64,
        project: &str,
        added: bool,
        result: &Result<Value, String>,
    ) {
        // Whatever became of it: the server may have done what it did not answer.
        self.folders.again(project);
        let refusal = result.as_ref().err().map(String::as_str);
        // The step that chose the folder says itself why it was refused.
        if self.folder_step_ended(number, refusal) {
            return;
        }
        if let Some(error) = refusal {
            let title = if added {
                "Failed to add folder"
            } else {
                "Failed to remove folder"
            };
            self.toasts
                .add(Toast::new(Kind::Error, title).description(error));
        }
    }
}
