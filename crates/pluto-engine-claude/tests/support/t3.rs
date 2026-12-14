//! How T3 Code's Claude adapter showed Claude Code's tools, for Stage 1's references
//! (`pluto_log::reference::Shape`).
//!
//! What the references show, and so what this follows: a file change is titled `File change`,
//! its input is the file's path and its output the new text, its details have no diff or counts;
//! a command is titled `Ran command`, its input is the command line, its details have no exit
//! code; `AskUserQuestion` is not a tool item, its question card takes its place. Any other tool
//! keeps its name, its input as sent and its output, without details, as T3's dynamic tools.
//! The synthetic references assume the titles from `scripts/seed-fixture.mjs`, unverified against
//! T3's own adapter (`.delegation/m21-synthetic-refs/report.md`, assumptions 2 and 4).

use pluto_log::reference::{Shape, ToolShape, content_text};
use pluto_log::view::Tool;
use serde_json::{Value, json};

/// T3's Claude adapter.
pub struct T3;

impl Shape for T3 {
    fn tool(&self, tool: &Tool) -> Option<ToolShape> {
        let input: Value = tool
            .input
            .inline()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or(Value::Null);
        let field = |name: &str| input.get(name).cloned().unwrap_or(Value::Null);
        let output = tool.output.as_ref().map(content_text);
        match tool.name.as_str() {
            "AskUserQuestion" => None,
            "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => Some(ToolShape {
                name: "File change".to_owned(),
                input: input
                    .get("file_path")
                    .or_else(|| input.get("notebook_path"))
                    .cloned()
                    .unwrap_or(Value::Null),
                output: input
                    .get("content")
                    .or_else(|| input.get("new_string"))
                    .or_else(|| input.get("new_source"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                details: json!({ "diff": null, "changes": null, "additions": null, "deletions": null }),
            }),
            "Bash" => Some(ToolShape {
                name: "Ran command".to_owned(),
                input: field("command"),
                output,
                details: json!({ "exitCode": null, "outputIndicatesFailure": null }),
            }),
            _ => Some(ToolShape {
                name: tool.name.clone(),
                input,
                output,
                details: Value::Null,
            }),
        }
    }
}
