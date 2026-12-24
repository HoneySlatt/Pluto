//! The files that define the workflows (`WorkflowDefinitionEditor.logic.ts`). Each is a program
//! that the server runs, so nothing here is ever saved without being asked for.

use serde_json::Value;

use super::{Loaded, count, list, text, words};

/// What a new file starts from.
pub const NEW_FILE: &str = r#"const { workflow, step, agent, ask, stop } = T3;

workflow(
  "my-workflow",
  { version: 1, payload: Schema.Struct({}) },
  Effect.fn(function* () {
    // yield* agent("first", { project: "/path/to/project", brief: "What to do." });
  }),
);
"#;

/// The name of a new file as the server takes it: one of the languages it runs, TypeScript unless
/// `typed` says another.
pub fn file_name(typed: &str) -> String {
    let typed = typed.trim();
    let known = [".ts", ".mts", ".js", ".mjs"];
    if known.iter().any(|end| typed.ends_with(end)) {
        typed.to_owned()
    } else {
        format!("{typed}.ts")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub message: String,
    pub file: Option<String>,
    pub line: Option<u64>,
}

impl Problem {
    fn all(value: &Value) -> Vec<Self> {
        let read = |value: &Value| Self {
            // One that says nothing is a problem all the same.
            message: words(&value["message"]).unwrap_or_else(|| "It does not load.".into()),
            file: words(&value["file"]),
            line: value["line"].as_f64().map(|_| count(&value["line"])),
        };
        list(value).iter().map(read).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceFile {
    pub name: String,
    /// As it is on disk, which is not what runs while it has problems.
    pub source: String,
    /// The names of the workflows that its last good version defines.
    pub workflows: Vec<String>,
    pub problems: Vec<Problem>,
}

impl SourceFile {
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            name: words(&value["name"])?,
            // Editing what could not be read would write over it.
            source: value["source"].as_str()?.to_owned(),
            workflows: list(&value["workflows"])
                .iter()
                .map(|name| {
                    let name = text(name);
                    let version = name.rfind('@').filter(|at| *at > 0);
                    version.map_or(name.clone(), |at| name[..at].to_owned())
                })
                .collect(),
            problems: Problem::all(&value["problems"]),
        })
    }
}

/// `WorkflowDefinitionFiles`.
#[derive(Clone, Debug, PartialEq)]
pub struct Files {
    pub directory: String,
    /// The server was pointed at one file: none is added beside it, nor deleted.
    pub single: bool,
    pub files: Vec<SourceFile>,
    /// Between the files, such as a workflow that two of them define.
    pub problems: Vec<Problem>,
    pub loaded: Loaded,
    /// Some of the files could not be read.
    pub unread: bool,
}

impl Files {
    pub fn read(value: &Value) -> Option<Self> {
        let sent = value["files"].as_array()?;
        let files: Vec<SourceFile> = sent.iter().filter_map(SourceFile::read).collect();
        Some(Self {
            directory: text(&value["directory"]),
            single: value["single"] == true,
            problems: Problem::all(&value["problems"]),
            loaded: Loaded::read(value),
            unread: files.len() < sent.len(),
            files,
        })
    }

    pub fn file(&self, name: &str) -> Option<&SourceFile> {
        self.files.iter().find(|file| file.name == name)
    }
}

/// What came of saving or deleting a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Changed {
    /// The file was written, or deleted.
    pub changed: bool,
    /// Why what is on disk now is not what runs.
    pub problems: Vec<Problem>,
}

impl Changed {
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            changed: value["changed"].as_bool()?,
            problems: Problem::all(&value["problems"]),
        })
    }
}

/// What a new version of the file on disk means for an editor (`diskChange`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DiskChange {
    /// The editor shows it.
    Follow,
    /// Another change than the editor's own: saving would replace it.
    Stale,
    /// The file is back to what the editor began from.
    Settle,
    Ignore,
}

impl DiskChange {
    /// `baseline` is what the editor's `text` began from, and `saving` tells that this text is on
    /// its way: a change that lands meanwhile is the save's own only when it is that very text.
    pub fn of(source: &str, baseline: &str, text: &str, saving: bool) -> Self {
        let edited = text != baseline;
        match source {
            _ if source == text && saving => Self::Ignore,
            _ if saving => Self::Stale,
            _ if source == baseline && edited => Self::Settle,
            _ if source == baseline => Self::Ignore,
            // A save whose receipt was lost, or the same change made elsewhere, replaces nothing.
            _ if source == text || !edited => Self::Follow,
            _ => Self::Stale,
        }
    }
}
