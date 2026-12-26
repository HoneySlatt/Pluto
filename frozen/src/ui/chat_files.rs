//! The chat spaces' files on the desktop: what their pages show, and what is said and kept when a
//! change could not be saved. The rule itself is the core's (`pluto_core::chat_files`).

use pluto_core::chat_files::{
    Change, ChatFile, ChatFiles, FileKind, MemoryChange, Request, Settled, StartedOver, Unsaved,
};
use serde_json::Value;

use crate::app::App;
use crate::ui::toasts::{self, Toast};

impl App {
    fn ask_chat_file(&mut self, request: Option<Request>) {
        if let Some(request) = request {
            self.send_request(request.key, request.method, request.payload);
        }
    }

    pub(crate) fn read_chat_file(&mut self, file: &ChatFile) {
        let request = self.chat_files.read(file);
        self.ask_chat_file(request);
    }

    /// Changes a file of the chat space whose folder is `root`.
    pub(crate) fn change_chat_file(&mut self, root: &str, change: Change) {
        let request = self.chat_files.change(root, change);
        self.ask_chat_file(request);
    }

    /// Replaces a damaged file by a new one, made `with` a change, once what it holds is kept in a
    /// copy beside it.
    pub(crate) fn start_chat_file_over(&mut self, file: &ChatFile, with: Option<Change>) {
        let request = self.chat_files.start_over(file, with);
        self.ask_chat_file(request);
    }

    pub(crate) fn chat_file_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if !ChatFiles::asked(key) {
            return false;
        }
        if let Some(answered) = self.chat_files.answered(key, result) {
            self.ask_chat_file(answered.next);
            if let Some(over) = answered.started_over {
                self.chat_file_started_over(&answered.file, &over);
            }
            if let Some(settled) = answered.settled {
                self.chat_file_settled(settled);
            }
            match answered.file.kind {
                FileKind::Versions => self.chat_versions_read(&answered.file),
                FileKind::Instructions => self.instructions_read(&answered.file),
                FileKind::Memory | FileKind::Project => {}
            }
        }
        true
    }

    /// The connection is gone: the pages say so, and what was typed is there to save again.
    pub(crate) fn chat_files_lost(&mut self) {
        for settled in self.chat_files.lost() {
            self.chat_file_settled(settled);
        }
        self.chat_versions_lost();
        self.chat_projects_lost();
        self.chat_spaces_lost();
        self.shared_instructions_lost();
    }

    /// Nothing of the last server's files stays, nor what was typed for them.
    pub(crate) fn forget_chat_files(&mut self) {
        self.chat_files = Default::default();
        self.memory = Default::default();
        self.chat_projects = Default::default();
        self.chat_versions = Default::default();
        self.forget_chat_spaces();
    }

    /// Says so, and where what the file held is, until the user closes it.
    fn chat_file_started_over(&mut self, file: &ChatFile, over: &StartedOver) {
        let mut kept = over.kept(file);
        let title = match file.kind {
            FileKind::Memory => "The memories start over",
            FileKind::Instructions => "The custom instructions start over",
            FileKind::Project => "The project's instructions start over",
            FileKind::Versions => {
                self.chat_versions_started_over(file);
                kept += " The versions of a first message that it alone knew show as chats.";
                "The chat versions were damaged, and start over"
            }
        };
        let mut toast = Toast::new(toasts::Kind::Warning, title).description(kept);
        toast.timeout = None;
        self.toasts.add(toast);
    }

    fn chat_file_settled(&mut self, settled: Settled) {
        let Err(why) = settled.result else {
            return;
        };
        let title = match settled.file.kind {
            FileKind::Memory => "Could not save the memories",
            FileKind::Instructions => "Could not save the custom instructions",
            FileKind::Project => "Could not save the project's instructions",
            FileKind::Versions => "Could not save the chat versions",
        };
        let mut title = title.to_owned();
        let unread = matches!(why, Unsaved::Unread(_));
        let mut unchanged = unread;
        let mut waits = None;
        for change in settled.changes {
            match change {
                Change::Memory(MemoryChange::Set { id, text }) => {
                    waits = self.memory_unsaved(&settled.file, id, text);
                }
                Change::Memory(_) => {}
                Change::Instructions { about, style } => {
                    self.instructions_unsaved(&settled.file, [about, style]);
                }
                Change::Project {
                    name, instructions, ..
                } => {
                    if let Some(name) = name {
                        // The project itself is renamed apart from its file.
                        unchanged = false;
                        let know = if unread {
                            "still know"
                        } else {
                            "may still know"
                        };
                        let renamed = if self.is_project_named(&settled.file.root, &name) {
                            "The project was renamed, but"
                        } else {
                            "The project may still have its former name, and"
                        };
                        title = format!(
                            "{renamed} its chats {know} it as before. Rename it again to tell them."
                        );
                    }
                    if let Some(instructions) = instructions {
                        self.project_instructions_unsaved(&settled.file, instructions);
                    }
                }
                Change::Versions(linked) => self.chat_versions_unsaved(linked),
            }
        }
        let mut why = why.reason().to_owned();
        if unchanged {
            why = format!("Nothing was changed: {why}");
        }
        if let Some(page) = waits {
            why = format!("What you wrote waits in {page}. {why}");
        }
        // Several files may fail for one reason.
        self.toasts
            .add_once(Toast::new(toasts::Kind::Error, title).description(why));
    }

    /// Whether the server says that the project whose folder is `root` has this name.
    fn is_project_named(&self, root: &str, name: &str) -> bool {
        let mut projects = self.state.projects.iter();
        projects.any(|project| project.workspace_root == root && project.title == name)
    }
}

#[cfg(test)]
mod tests;
