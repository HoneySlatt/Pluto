//! Removing a project with its threads (`planProjectRemoval`). The command is built with the
//! question, so that the answer is about the threads that the question counted; the server refuses
//! it when the project gained one since, and the question is asked again.

use pluto_core::projects;
use serde_json::Value;

use crate::app::App;
use crate::model::Project;
use crate::ui::park::Continuation;
use crate::ui::thread_menu::Confirm;

/// A removal that was agreed to.
pub(crate) struct Removal {
    project: String,
    /// Where in the server's history its threads were counted.
    sequence: Option<u64>,
}

impl App {
    /// `removeMembers` for the whole (single-member) project.
    pub(crate) fn confirm_remove_project(&mut self, project: &Project) {
        let threads = self.state.threads.of_project(&project.id);
        let threads = threads.filter(|t| t.archived_at.is_none() && t.is_listed());
        let threads = threads.count();
        let title = if threads > 0 {
            format!(
                "Remove project \"{}\" and delete its {threads} thread{}?",
                project.title,
                if threads == 1 { "" } else { "s" }
            )
        } else {
            format!("Remove project \"{}\"?", project.title)
        };
        let mut lines = vec![format!("Path: {}", project.workspace_root)];
        if let Some(label) = self.state.config["environment"]["label"].as_str() {
            lines.push(format!("Environment: {label}"));
        }
        lines.push(if threads > 0 {
            "This permanently clears conversation history for those threads and any archived threads.".into()
        } else {
            "This permanently clears any archived conversation history.".into()
        });
        lines.push("This removes only the project entries, not the files on disk.".into());
        lines.push("This action cannot be undone.".into());
        self.confirm = Some(Confirm {
            title,
            message: lines.join("\n"),
            confirm_label: "Remove",
            command: projects::remove(&self.state, &project.id),
            more: Vec::new(),
        });
    }

    /// The user agreed to `command`, a `project.delete`.
    pub(crate) fn remove_project(&mut self, command: Value) {
        let project = command["projectId"].as_str().unwrap_or_default().to_owned();
        // Pluto: deleting the open chat project leaves for a new chat.
        let leaves = self
            .open_chat_project()
            .is_some_and(|open| open.id == project);
        let removal = Removal {
            project,
            sequence: command["snapshotSequence"].as_u64(),
        };
        self.dispatch_with(
            command,
            Continuation {
                failure: "Failed to remove project",
                removal: Some(removal),
                ..Default::default()
            },
        );
        if leaves {
            self.new_chat();
        }
    }

    /// The server refused `removal`. Nothing is asked again unless the project gained a thread.
    pub(crate) fn removal_refused(&mut self, removal: Removal, refusal: &str) {
        self.projects.removal = projects::gained_threads(refusal).then_some(removal);
        self.ask_removal_again();
    }

    /// Asks again about a project that gained a thread, once the list here has it: the count of
    /// before would be refused again.
    pub(crate) fn ask_removal_again(&mut self) {
        let listed = self.state.list_sequence();
        let caught_up = |removal: &mut Removal| listed > removal.sequence;
        let Some(removal) = self.projects.removal.take_if(caught_up) else {
            return;
        };
        // The refusal was said: another question on screen is not taken away for this one.
        if self.confirm.is_some() {
            return;
        }
        let Some(project) = self.state.project(&removal.project).cloned() else {
            return;
        };
        if self.is_chat_project(&project) {
            self.confirm_delete_chat_project(&project.id);
        } else {
            self.confirm_remove_project(&project);
        }
    }
}
