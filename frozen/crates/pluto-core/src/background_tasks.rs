//! What the work that a run leaves going in the background is called
//! (`presentPendingBackgroundWork`).

use serde_json::Value;

/// The kinds of such work, in the order they are told, and their nouns.
pub const KINDS: [(&str, &str); 4] = [
    ("subagent", "subagent"),
    ("command", "command"),
    ("monitor", "monitor"),
    ("background_task", "background task"),
];

/// What `task` is: a kind this version does not know is a background task.
pub fn noun(task: &Value) -> &'static str {
    let known = KINDS.iter().find(|(kind, _)| task["kind"] == *kind);
    known.unwrap_or(&KINDS[3]).1
}

pub fn description(task: &Value) -> Option<&str> {
    let said = task["description"].as_str().map(str::trim);
    said.filter(|said| !said.is_empty())
}

/// What `task` does, else what it is.
pub fn label(task: &Value) -> &str {
    description(task).unwrap_or_else(|| noun(task))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_task_is_called_by_what_it_does_else_by_what_it_is() {
        for (task, said) in [
            (
                json!({"kind": "command", "description": " npm run dev "}),
                "npm run dev",
            ),
            (json!({"kind": "command", "description": "  "}), "command"),
            (json!({"kind": "monitor", "description": 3}), "monitor"),
            (json!({"kind": "of a later server"}), "background task"),
            (json!(null), "background task"),
        ] {
            assert_eq!(label(&task), said, "{task}");
        }
    }
}
