//! The live output of one command (`orchestration.subscribeCommandOutput`, T3's
//! `client-runtime/src/state/commandOutput.ts`): the server sends the tail it holds, then the text
//! as it comes, then the final output, which ends the stream.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::model::TurnItem;
use crate::terminal_output::{TAIL_UNITS, TerminalOutput};

pub const METHOD: &str = "orchestration.subscribeCommandOutput";

/// The bytes that wait to be read, if nobody reads them meanwhile.
const MAX_WAITING: usize = 4 * TAIL_UNITS;

/// Whether the server streams a command's output. One that does not gives it once it is done, with
/// the call itself (`orchestration.getTurnItem`).
pub fn streams(config: &Value) -> bool {
    config["environment"]["capabilities"]["commandOutputStreaming"] == true
}

/// A command, by the thread it ran in: a fork shows its source's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Command {
    pub thread: String,
    pub item: String,
}

impl Command {
    /// The command of a timeline item, if it is one.
    pub fn of(item: &TurnItem) -> Option<Self> {
        (item.kind == "command_execution").then(|| Self {
            thread: item.thread_id.clone(),
            item: item.id.clone(),
        })
    }

    pub fn subscription(&self) -> Value {
        json!({"threadId": self.thread, "itemId": self.item})
    }
}

/// `OrchestrationV2CommandOutputFrame`.
#[derive(Debug, Deserialize)]
struct Frame {
    kind: Kind,
    text: String,
    /// The server dropped earlier output.
    #[serde(default)]
    truncated: bool,
    running: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    /// The whole tail: the first frame, the final one, and what a client too slow to follow gets.
    Replace,
    /// The text since the last frame.
    Append,
}

/// `CommandOutputView`.
#[derive(Clone, Debug, Default)]
pub struct CommandOutput {
    terminal: TerminalOutput,
    /// What came since the last `fold`.
    waiting: String,
    /// How many times the whole tail came: another count, and no line is the one it was.
    pub tails: u64,
    truncated: bool,
    /// The output is final: the server has nothing more to say.
    pub done: bool,
}

impl CommandOutput {
    /// Applies one frame (`applyCommandOutputFrame`). One that is not understood changes nothing,
    /// and says so.
    pub fn apply(&mut self, frame: &Value) -> Result<(), String> {
        let frame = Frame::deserialize(frame)
            .map_err(|_| "The server sent output that this version of Pluto cannot read.")?;
        if matches!(frame.kind, Kind::Replace) {
            self.waiting.clear();
            self.terminal.restart();
            self.tails += 1;
            self.truncated = false;
        }
        self.truncated |= frame.truncated;
        self.waiting.push_str(&frame.text);
        if self.waiting.len() > MAX_WAITING {
            self.fold();
        }
        self.done = !frame.running;
        Ok(())
    }

    /// Reads what came since the last time, as a terminal does. A command can write thousands of
    /// times between two drawings, and reading costs the same for one letter as for many.
    pub fn fold(&mut self) {
        if !self.waiting.is_empty() {
            self.terminal.append(&self.waiting);
            self.waiting.clear();
        }
    }

    /// The output as of the last `fold`.
    pub fn terminal(&self) -> &TerminalOutput {
        &self.terminal
    }

    /// Whether earlier output is not shown, dropped by the server or here.
    pub fn truncated(&self) -> bool {
        self.truncated || self.terminal.truncated()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(kind: &str, text: &str, running: bool) -> Value {
        json!({"kind": kind, "text": text, "truncated": false, "running": running})
    }

    fn text(output: &mut CommandOutput) -> String {
        output.fold();
        output.terminal().text()
    }

    #[test]
    fn frames_follow_on_and_the_last_one_replaces_all() {
        let mut output = CommandOutput::default();
        output.apply(&frame("replace", "a: 1%", true)).unwrap();
        output.apply(&frame("append", "\ra: 50%\nb", true)).unwrap();
        assert_eq!(text(&mut output), "a: 50%\nb");
        assert!(!output.done && !output.truncated());
        output.apply(&frame("replace", "a: done\n", false)).unwrap();
        assert_eq!(text(&mut output), "a: done\n");
        assert!(output.done);
        // The server's word on what it dropped holds until it sends the tail again.
        let mut cut = frame("append", "x", true);
        cut["truncated"] = json!(true);
        output.apply(&cut).unwrap();
        output.apply(&frame("append", "y", true)).unwrap();
        assert!(output.truncated() && !output.done);
        output.apply(&frame("replace", "", false)).unwrap();
        assert_eq!(text(&mut output), "");
        assert!(!output.truncated());
    }

    /// Thousands of frames are read at once, and what waits for it is bounded.
    #[test]
    fn frames_wait_to_be_read_together() {
        let mut output = CommandOutput::default();
        output.apply(&frame("replace", "", true)).unwrap();
        for _ in 0..1000 {
            output.apply(&frame("append", "ab", true)).unwrap();
        }
        assert!(output.terminal().is_empty());
        assert_eq!(text(&mut output), "ab".repeat(1000));
        // A sequence cut between two frames is one all the same.
        output.apply(&frame("replace", "\u{1b}[3", true)).unwrap();
        output.apply(&frame("append", "2mgreen", true)).unwrap();
        assert_eq!(text(&mut output), "green");
        let long = frame("append", &"x".repeat(10_000), true);
        for _ in 0..1000 {
            output.apply(&long).unwrap();
            assert!(output.waiting.len() <= MAX_WAITING);
        }
        assert!(text(&mut output).len() <= TAIL_UNITS);
        assert!(output.truncated());
    }

    #[test]
    fn a_frame_that_is_not_understood_changes_nothing() {
        let mut output = CommandOutput::default();
        output.apply(&frame("replace", "kept", true)).unwrap();
        let unknown = [
            json!(null),
            json!("text"),
            json!({}),
            json!({"kind": "insert", "text": "x", "truncated": false, "running": true}),
            json!({"kind": "append", "text": null, "truncated": false, "running": true}),
            json!({"kind": "append", "text": "x", "truncated": false}),
            json!({"kind": "append", "text": "x", "truncated": "yes", "running": true}),
        ];
        for frame in unknown {
            assert!(output.apply(&frame).is_err(), "{frame}");
        }
        assert_eq!(text(&mut output), "kept");
        assert!(!output.done);
        // A field it lacks and one it adds.
        let newer = json!({"kind": "append", "text": "!", "running": true, "stream": "stderr"});
        output.apply(&newer).unwrap();
        assert_eq!(text(&mut output), "kept!");
    }

    #[test]
    fn a_server_says_that_it_streams_and_a_command_names_its_thread() {
        let config = |streaming: Value| json!({"environment": {"capabilities": {"commandOutputStreaming": streaming}}});
        assert!(streams(&config(json!(true))));
        for config in [config(json!("true")), json!({}), json!({"environment": {}})] {
            assert!(!streams(&config), "{config}");
        }
        let item = |kind: &str| TurnItem {
            id: "i".into(),
            thread_id: "source".into(),
            kind: kind.into(),
            ..TurnItem::default()
        };
        assert!(Command::of(&item("dynamic_tool")).is_none());
        let command = Command::of(&item("command_execution")).expect("a command");
        let payload = json!({"threadId": "source", "itemId": "i"});
        assert_eq!(command.subscription(), payload);
    }
}
