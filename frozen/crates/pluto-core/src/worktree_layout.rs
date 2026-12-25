//! The commands by which a project makes and removes its threads' worktrees (`worktreeLayout` of
//! its `t3.json`, `worktreeLayoutApproval.ts`). They run on the server's machine with the user's
//! permissions, so the server runs only a text that someone approved, to the character.

use serde_json::{Value, json};

use crate::server_settings::policy_denial;
use crate::undrawn::named;

/// When a command runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Create,
    Remove,
    /// One that this version does not know, as the server sent it: it is shown, never approved.
    Unknown(String),
}

impl Kind {
    pub fn title(&self) -> String {
        match self {
            Kind::Create => "Create command".into(),
            Kind::Remove => "Remove command".into(),
            Kind::Unknown(kind) => format!("Unknown command ({})", named(kind)),
        }
    }

    pub fn about(&self) -> &'static str {
        match self {
            Kind::Create => "Runs when a worktree thread starts, and when its folder is restored",
            Kind::Remove => "Runs when a thread's worktree is removed",
            Kind::Unknown(_) => {
                "This version of Pluto does not know when it runs, and cannot approve it"
            }
        }
    }

    fn wire(&self) -> &str {
        match self {
            Kind::Create => "create",
            Kind::Remove => "remove",
            Kind::Unknown(kind) => kind,
        }
    }
}

/// `WorktreeLayoutCommand`.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub kind: Kind,
    /// As the project's file holds it: what is approved is this very text.
    pub text: String,
    pub approved: bool,
}

impl Command {
    /// `None` when any of it cannot be read: it is not a command to approve then.
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            kind: match value["kind"].as_str()? {
                "create" => Kind::Create,
                "remove" => Kind::Remove,
                kind => Kind::Unknown(kind.to_owned()),
            },
            text: value["command"].as_str()?.to_owned(),
            approved: value["approved"].as_bool()?,
        })
    }

    /// Whether someone has to approve it before it runs, and can here.
    pub fn waits(&self) -> bool {
        !self.approved && self.can_change()
    }

    pub fn can_change(&self) -> bool {
        !matches!(self.kind, Kind::Unknown(_))
    }
}

/// The answer to `workspace.layoutCommands` and to `workspace.approveLayoutCommands`. A command
/// that cannot be read fails it whole: one left out would be one that nobody saw.
pub fn commands(answer: &Value) -> Result<Vec<Command>, &'static str> {
    let commands = answer["commands"].as_array();
    let commands = commands.and_then(|list| list.iter().map(Command::read).collect());
    commands.ok_or("The server's answer could not be read.")
}

/// `workspace.approveLayoutCommands`'s input: the texts of `shown` are approved, as they were on
/// screen. The server compares them with the file's again before it runs anything.
pub fn approve(project_id: &str, shown: &[Command]) -> Value {
    let known = shown.iter().filter(|command| command.can_change());
    let approvals: Vec<Value> = known
        .map(|command| json!({"kind": command.kind.wire(), "command": command.text}))
        .collect();
    json!({"projectId": project_id, "approvals": approvals})
}

/// The same, which takes back the approval of the `kind` command.
pub fn withdraw(project_id: &str, kind: &Kind) -> Value {
    json!({"projectId": project_id, "approvals": [{"kind": kind.wire(), "command": null}]})
}

/// Whether the server refused a launch because nobody approved a command of its project. It has
/// no code for it: only its words say so (`layoutCommand` in its `TaskFolders.ts`).
pub fn refused(error: &str) -> bool {
    error.contains("nobody has approved as it is written now")
}

/// `managedCapabilityDenial`: why the organization that manages the server lets no such command
/// run.
pub fn denied(config: &Value) -> Option<String> {
    policy_denial(
        config,
        "worktreeLayoutCommands",
        "project worktree layout commands",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(list: Value) -> Vec<Command> {
        commands(&json!({"commands": list})).expect("the commands")
    }

    #[test]
    fn the_text_shown_is_the_text_approved() {
        let text = "./scripts/new.sh \u{202E}\n  --force\r\n ";
        let shown = read(json!([
            {"kind": "create", "command": text, "approved": false},
            {"kind": "remove", "command": "rm -r x", "approved": false}]));
        assert_eq!(
            approve("p", &shown),
            json!({"projectId": "p", "approvals": [
                {"kind": "create", "command": text},
                {"kind": "remove", "command": "rm -r x"}]})
        );
        assert_eq!(
            withdraw("p", &shown[0].kind),
            json!({"projectId": "p", "approvals": [{"kind": "create", "command": null}]})
        );
    }

    #[test]
    fn a_command_of_an_unknown_kind_is_shown_and_never_approved() {
        let shown = read(json!([{"kind": "re\u{200B}pair", "command": "x", "approved": false}]));
        assert_eq!(shown[0].kind.title(), "Unknown command (reU+200Bpair)");
        assert!(!shown[0].waits());
        assert_eq!(approve("p", &shown)["approvals"], json!([]));
    }

    #[test]
    fn an_answer_with_a_command_that_cannot_be_read_is_not_one() {
        assert_eq!(read(json!([])), []);
        for answer in [
            Value::Null,
            json!({"commands": {}}),
            json!({"commands": [{"kind": "create", "command": "x"}]}),
            json!({"commands": [{"kind": "create", "command": 7, "approved": true}]}),
            json!({"commands": [{"kind": "create", "command": "x", "approved": "yes"}]}),
            json!({"commands": [{"command": "x", "approved": true}]}),
        ] {
            assert!(commands(&answer).is_err(), "{answer}");
        }
    }

    #[test]
    fn a_refusal_for_lack_of_approval_is_told_from_the_others() {
        // `layoutRefusedDetail` around the reason.
        assert!(refused(
            "Could not start the turn: the project's worktree layout command, which nobody has \
             approved as it is written now. Review and approve it in the web or desktop app."
        ));
        assert!(!refused(
            "The command, which an agent can only have run from a thread in Full access."
        ));
    }

    #[test]
    fn the_organization_that_forbids_them_is_named() {
        let limits = |allowed: bool| {
            json!({"managedPolicy": {"organization": "Example Corp",
                "limits": {"worktreeLayoutCommands": allowed}}})
        };
        assert_eq!(
            denied(&limits(false)).as_deref(),
            Some("Example Corp's policy does not allow project worktree layout commands.")
        );
        assert_eq!(denied(&limits(true)), None);
        assert_eq!(denied(&json!({})), None);
    }
}
