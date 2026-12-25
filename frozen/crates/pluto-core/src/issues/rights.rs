//! What may be done to an issue from here (`issueWriteAccess` of T3's `issuePresentation.ts`): what
//! its tracker can do at all, and this account on it. What neither says is not offered.

use serde_json::Value;

use super::writes::Write;
use super::{Category, Detail, State};
use crate::forge::filled;

/// The states of an issue on GitHub where the repository names none of its own (`ISSUE_STATES`).
const PLAIN: [&str; 4] = ["Open", "Completed", "Not planned", "Duplicate"];

/// A state that an issue can be moved to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    /// The tracker's name for it as it came: it is asked for by that.
    pub name: String,
    pub state: State,
}

impl Move {
    fn read_all(value: &Value) -> Vec<Self> {
        let states = value.as_array().into_iter().flatten();
        let read = states.filter_map(|state| {
            Some(Self {
                name: filled(&state["name"])?,
                state: State::read(state)?,
            })
        });
        read.collect()
    }

    /// Whether the issue is no longer open there, or may not be: a kind of state that this version
    /// does not know is asked twice as well.
    pub fn closes(&self) -> bool {
        self.state.category != Category::Open
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    pub comments: bool,
    /// Its title and its text.
    pub edits: bool,
    pub labels: bool,
    pub assignees: bool,
    pub reactions: bool,
    /// The states it may be moved to, in the tracker's order, without the one it is in.
    pub moves: Vec<Move>,
}

impl Rights {
    /// `labels` and `people`: every one that the issue has could be read, so that they can be sent
    /// back with a change.
    pub(super) fn read(value: &Value, labels: bool, people: bool) -> Self {
        // Pluto writes to the git hosts alone (ADR-0103).
        let tracker = value["tracker"].as_str().unwrap_or_default();
        let host = matches!(tracker, "github" | "gitlab" | "forgejo");
        if !host || value["writable"] != true {
            return Self::default();
        }
        let can = |what: &str| value["capabilities"][what] == true;
        let may = |what: &str| value["viewerPermissions"][what] == true;
        let mut moves = match may("setState") {
            true => Move::read_all(&value["states"]),
            false => Vec::new(),
        };
        let plain = tracker == "github" && moves.iter().all(|to| PLAIN.contains(&&*to.name));
        if plain && value["state"]["category"] == "closed" {
            // GitHub never changes why an issue was closed: it is opened again first.
            moves.retain(|to| !to.closes());
        }
        moves.retain(|to| value["state"]["name"] != to.name);
        Self {
            // Where a comment may be kept from the issue's customer, which none of these hosts
            // has, nothing here says who would read it.
            comments: can("comment") && may("comment") && value["commentAudiences"] != true,
            edits: can("edit") && may("edit"),
            labels: can("labels") && may("labels") && labels,
            assignees: can("assignees") && may("assignees") && people,
            reactions: can("reactions"),
            moves,
        }
    }
}

impl Detail {
    pub fn may(&self, write: &Write) -> bool {
        let rights = &self.rights;
        match write {
            Write::Comment(_) => rights.comments,
            Write::React { .. } => rights.reactions,
            Write::Move(to) => rights.moves.contains(to),
            Write::Title(_) | Write::Description(_) => rights.edits,
            Write::Labels(_) => rights.labels,
            Write::Assignees(_) => rights.assignees,
        }
    }
}
