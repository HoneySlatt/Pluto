//! What a client asks of the server's workflows, and what it must be allowed for it
//! (`clientRpcPermissions.ts`).

use serde_json::{Value, json};

use super::QuestionKey;

/// The live list: a stream, whose frames `Listing::read` takes.
pub const SUBSCRIBE: &str = "workflows.subscribe";
/// One run whole, which `Detail::read` takes.
pub const GET: &str = "workflows.get";
/// The files, which `Files::read` takes.
pub const GET_DEFINITIONS: &str = "workflows.getDefinition";

/// A change the user asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    Answer {
        /// The server takes its run and its name alone: an answer that crosses with the question
        /// being asked again goes to the one asked last.
        question: QuestionKey,
        choice: String,
        /// Empty for none.
        reason: String,
    },
    Resume {
        run: String,
    },
    Cancel {
        run: String,
    },
    /// Makes the file when there is none of that name.
    SaveFile {
        name: String,
        source: String,
    },
    DeleteFile {
        name: String,
    },
}

impl Call {
    pub fn method(&self) -> &'static str {
        match self {
            Self::Answer { .. } => "workflows.answer",
            Self::Resume { .. } => "workflows.resume",
            Self::Cancel { .. } => "workflows.cancel",
            Self::SaveFile { .. } => "workflows.saveDefinition",
            Self::DeleteFile { .. } => "workflows.deleteDefinition",
        }
    }

    pub fn payload(&self) -> Value {
        match self {
            Self::Answer {
                question,
                choice,
                reason,
            } => {
                let QuestionKey { run, name, .. } = question;
                let mut payload = json!({"runId": run, "name": name, "choice": choice});
                if !reason.trim().is_empty() {
                    payload["reason"] = reason.trim().into();
                }
                payload
            }
            Self::Resume { run } | Self::Cancel { run } => json!({"runId": run}),
            Self::SaveFile { name, source } => json!({"name": name, "source": source}),
            Self::DeleteFile { name } => json!({"name": name}),
        }
    }

    /// The scope that the server asks for. A file is a program that it runs, so changing one takes
    /// what a terminal does.
    pub fn scope(&self) -> &'static str {
        match self {
            Self::Answer { .. } | Self::Resume { .. } | Self::Cancel { .. } => {
                "orchestration:operate"
            }
            Self::SaveFile { .. } | Self::DeleteFile { .. } => "terminal:operate",
        }
    }

    /// Whether the server may start agents for it, which spend the user's quota: a run goes on, or
    /// a file runs, whose workflows may be due. A run that is cancelled sets others going too: the
    /// one that invoked it, and those that wait for the place it had.
    pub fn starts_agents(&self) -> bool {
        match self {
            Self::Answer { .. }
            | Self::Resume { .. }
            | Self::Cancel { .. }
            | Self::SaveFile { .. } => true,
            Self::DeleteFile { .. } => false,
        }
    }
}
