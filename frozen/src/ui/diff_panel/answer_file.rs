//! A file that an answer names, opened from the folder of the thread that holds it
//! (`findWorkspaceFileMatch` in `ChatMarkdown.tsx`). An agent that works in a repository of the
//! task folder names its files from there: `src/main.rs` can be `api/src/main.rs`.
//!
//! A path that leads to a file as it is written wins. When several repositories hold it, the one
//! the thread changed last is taken, as the likeliest the answer speaks of, and a notice names the
//! others.
use serde_json::{Value, json};

use super::repositories::{
    GitRepository, changed_repositories, folders_request, git_repositories, listed_repositories,
};
use crate::app::{App, Page};
use crate::ui::toasts::Kind;

const FOLDERS: &str = "answer-file-folders:";
const HOLDER: &str = "answer-file:";
/// `FILESYSTEM_METADATA_BATCH_LIMIT`: how many paths one question may hold.
const MOST_PATHS: usize = 64;

/// A file being looked for. A newer one replaces it.
pub(super) struct Search {
    /// The question on its way.
    key: String,
    /// What was on screen when the file was asked for.
    scene: Scene,
    /// The thread's own folder.
    root: String,
    /// As the answer names it, from that folder or from a repository's.
    path: String,
    /// The thread's repositories, the last one it changed first.
    repositories: Vec<GitRepository>,
    /// How many of them it changed.
    changed: usize,
}

/// The thread open, the page over it, and its panel: a late answer opens nothing once one of them
/// changed.
#[derive(PartialEq)]
struct Scene(Option<String>, Option<Page>, String);

/// The path from a folder when it may start at any of the thread's folders. `./` names its file
/// exactly, as a path from the disk's root does.
fn from_some_folder(path: &str) -> Option<&str> {
    let exact = path.starts_with(['/', '~'])
        || path.starts_with("./")
        || path.chars().nth(1) == Some(':')
        || path.split('/').any(|part| part == "..");
    (!exact && !path.is_empty()).then_some(path)
}

fn joined(folder: &str, path: &str) -> String {
    format!("{}/{path}", folder.trim_end_matches('/'))
}

/// Which of the paths asked hold a file, or `None` when the answer says nothing.
fn holders(answer: &Value) -> Option<Vec<Held>> {
    let entries = answer["entries"].as_array()?;
    Some(entries.iter().map(Held::read).collect())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Nothing,
    File,
    /// A folder, or a kind of entry this version does not know.
    Other,
}

impl Held {
    fn read(entry: &Value) -> Self {
        match entry["kind"].as_str() {
            Some("file") => Self::File,
            _ if entry.is_null() => Self::Nothing,
            _ => Self::Other,
        }
    }
}

impl App {
    fn scene(&self) -> Scene {
        Scene(
            self.main_thread_id().cloned(),
            self.page,
            self.panel_signature(),
        )
    }

    /// Opens a file that an answer names. A thread that reaches one folder opens it at once.
    pub(crate) fn open_answer_file(&mut self, path: &str) {
        let (Some(relative), Some(thread), Some(root), true) = (
            from_some_folder(path),
            self.current_thread(),
            self.workspace_cwd(),
            self.connected(),
        ) else {
            self.open_markdown_file(path);
            return;
        };
        let changed = self.current_detail().as_deref().map(changed_repositories);
        let repositories = changed.unwrap_or_default();
        let folders = folders_request(&self.state, &thread);
        if folders.is_none() && repositories.is_empty() {
            self.open_markdown_file(path);
            return;
        }
        self.diff_repositories.requests += 1;
        let number = self.diff_repositories.requests;
        let mut search = Search {
            key: format!("{FOLDERS}{number}"),
            scene: self.scene(),
            root,
            path: relative.to_owned(),
            changed: repositories.len(),
            repositories,
        };
        match folders {
            // Those that no turn changed yet hold files as well.
            Some((method, payload)) => {
                self.send_request(search.key.clone(), method, payload);
                self.diff_repositories.answer = Some(search);
            }
            None => {
                search.key = format!("{HOLDER}{number}");
                self.ask_who_holds(search);
            }
        }
    }

    fn ask_who_holds(&mut self, search: Search) {
        let folders = search.repositories.iter().map(|r| r.cwd.as_str());
        let paths: Vec<String> = std::iter::once(search.root.as_str())
            .chain(folders)
            .take(MOST_PATHS)
            .map(|folder| joined(folder, &search.path))
            .collect();
        self.send_request(
            search.key.clone(),
            "filesystem.getMetadata",
            json!({"paths": paths}),
        );
        self.diff_repositories.answer = Some(search);
    }

    /// True when `key` was a search's.
    pub(crate) fn answer_file_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if !key.starts_with(HOLDER) && !key.starts_with(FOLDERS) {
            return false;
        }
        let answer = &mut self.diff_repositories.answer;
        let Some(mut search) = answer.take_if(|search| search.key == key) else {
            return true;
        };
        if search.scene != self.scene() {
            return true;
        }
        let answer = result.as_ref().ok();
        if let Some(number) = key.strip_prefix(FOLDERS) {
            // An older server lists none: those the thread changed are left.
            let reached = answer.map(|value| listed_repositories(value, &search.root));
            search.repositories = git_repositories(search.repositories, reached.as_ref());
            search.key = format!("{HOLDER}{number}");
            self.ask_who_holds(search);
        } else {
            let held = answer.and_then(holders).unwrap_or_default();
            self.open_held_file(&search, &held);
        }
        true
    }

    /// `held` tells of the thread's own folder first, then of each repository.
    fn open_held_file(&mut self, search: &Search, held: &[Held]) {
        let path = &search.path;
        let own = held.first().copied().unwrap_or(Held::Nothing);
        let mut found = held
            .iter()
            .skip(1)
            .zip(search.repositories.iter().enumerate())
            .filter(|(held, _)| own == Held::Nothing && **held == Held::File)
            .map(|(_, repository)| repository);
        let Some((place, taken)) = found.next() else {
            self.open_markdown_file(&joined(&search.root, path));
            return;
        };
        let others: Vec<&str> = found.map(|(_, other)| other.name.as_str()).collect();
        self.open_markdown_file(&joined(&taken.cwd, path));
        if others.is_empty() {
            return;
        }
        let why = if place < search.changed {
            "the repository this thread changed last"
        } else {
            "the first of the project's repositories"
        };
        self.toasts.notice(
            Kind::Info,
            format!(
                "Several repositories hold “{path}”. This is the file of {}, {why}. Also in: {}.",
                taken.name,
                others.join(", ")
            ),
        );
    }
}
