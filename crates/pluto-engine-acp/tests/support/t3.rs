//! How T3 Code's Grok adapter showed Grok's tool calls and prompts, for Stage 1's references
//! (`pluto_engine::reference::Shape`).
//!
//! What the references show, and so what this follows: a tool call is titled with the last title
//! Grok gave it; a file change's input is its path and its output the new text, its details have
//! no diff or counts; a command's input is its command line and its output its text, its details
//! its exit code when Grok gave one; `ask_user_question` is not a tool item, its question card
//! takes its place. Any other tool keeps its input as sent, without details, as T3's dynamic tools.
//! T3 wrapped the person's text in `<user_request>`: the prompt shown is what it wrapped. The
//! synthetic references made these choices by hand, unverified against T3's own adapter; their
//! assumptions are listed in `../synthetic/README.md`.

use pluto_engine::reference::{Shape, ToolShape, content_text};
use pluto_log::content::JsonContent;
use pluto_log::json::RawJson;
use pluto_log::kinds::UserPart;
use pluto_log::view::Tool;
use serde_json::{Value, json};

/// T3's Grok adapter.
pub struct T3;

fn parsed(text: Option<&str>) -> Value {
    text.and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(Value::Null)
}

impl Shape for T3 {
    fn prompt(&self, parts: &[UserPart]) -> Option<String> {
        let wrapped = parts.iter().find_map(|part| match part {
            UserPart::Text { text } => {
                let text = content_text(text);
                let (_, after) = text.split_once("<user_request>\n")?;
                let (request, _) = after.split_once("\n</user_request>")?;
                Some(request.to_owned())
            }
            UserPart::Image { .. } => None,
        });
        wrapped.or_else(|| {
            let texts: Vec<String> = parts
                .iter()
                .filter_map(|part| match part {
                    UserPart::Text { text } => Some(content_text(text)),
                    UserPart::Image { .. } => None,
                })
                .collect();
            (!texts.is_empty()).then(|| texts.join("\n"))
        })
    }

    fn tool(&self, tool: &Tool) -> Option<ToolShape> {
        let input = parsed(tool.input.inline());
        let details = parsed(
            tool.details
                .as_ref()
                .and_then(JsonContent::inline)
                .map(RawJson::get),
        );
        // The log names a tool by its ACP kind; T3 showed its last title, which the details keep.
        let title = details["title"].as_str().unwrap_or(&tool.name).to_owned();
        if title == "ask_user_question" {
            return None;
        }
        let output = tool.output.as_ref().map(content_text);
        let diff = details["content"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["type"] == "diff"));
        match details["kind"].as_str() {
            Some("edit" | "delete" | "move") => Some(ToolShape {
                name: title,
                input: details["locations"][0]["path"]
                    .as_str()
                    .or_else(|| diff.and_then(|diff| diff["path"].as_str()))
                    .or_else(|| input["file_path"].as_str())
                    .map_or(Value::Null, |path| json!(path)),
                output: diff
                    .and_then(|diff| diff["newText"].as_str())
                    .map(str::to_owned),
                details: json!({ "diff": null, "changes": null, "additions": null, "deletions": null }),
            }),
            Some("execute") => Some(ToolShape {
                name: title,
                input: input["command"].clone(),
                output,
                details: json!({
                    "exitCode": details["rawOutput"]["exit_code"].clone(),
                    "outputIndicatesFailure": null,
                }),
            }),
            _ => Some(ToolShape {
                name: title,
                input,
                output,
                details: Value::Null,
            }),
        }
    }
}
