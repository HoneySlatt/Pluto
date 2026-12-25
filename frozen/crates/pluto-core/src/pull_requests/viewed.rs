//! Which files of a pull request its reader has read (`usePullRequestFilesViewed.ts`,
//! `filesViewedStore.ts`). The forge keeps it, or T3's server for one that does not.
//!
//! What is pressed shows at once and is sent a moment later, several files together. It stands over
//! what was read until a read that left after the write says how things are: a file pushed to
//! meanwhile comes back as changed.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::UNREADABLE;
use crate::forge::words;

/// How long a press waits for the next one.
const PAUSE: Duration = Duration::from_millis(400);
/// The longest path that the server takes, as JavaScript counts.
const PATH: usize = 4096;
/// The longest name of a file's version.
const REVISION: usize = 256;

words! {
    /// What is said of a file (`PullRequestFileViewedState`).
    Mark { Unviewed = "unviewed", Viewed = "viewed", Changed = "dismissed" }
}
words! {
    /// Who keeps the marks (`PullRequestViewedFilesStore`): the forge, or the server.
    Keeper { Host = "host", Server = "environment" }
}

/// The marks as they were read (`PullRequestFilesViewedResult`).
#[derive(Debug, Default, PartialEq)]
pub struct Marks {
    of: HashMap<String, Mark>,
    /// The forge says no more than these of them.
    pub truncated: bool,
}

impl Marks {
    pub(super) fn read(value: &Value) -> Result<Self, String> {
        let files = value["files"].as_array().ok_or(UNREADABLE)?;
        let of = files.iter().filter_map(|file| {
            let mark = Mark::of(file["state"].as_str()?);
            Some((file["path"].as_str()?.to_owned(), mark))
        });
        Ok(Self {
            of: of.collect(),
            truncated: value["truncated"] == true,
        })
    }
}

/// A file that its reader says they have read, or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Press {
    pub path: String,
    pub viewed: bool,
    /// The file as it was shown, when the diff names it. Without it the head's is taken.
    pub revision: Option<String>,
}

#[derive(Debug, PartialEq)]
enum Stage {
    Waiting,
    Sent,
    /// It was taken then: a read that left since tells how things are.
    Done(Instant),
}

/// What was pressed and is not read back yet.
#[derive(Debug, Default)]
pub struct Presses {
    all: HashMap<String, (Press, Stage)>,
    /// When the last one was made.
    last: Option<Instant>,
    /// How many files are viewed, with what was read.
    count: usize,
    /// Another one each time that something changed.
    version: u64,
}

impl Presses {
    pub(super) fn press(&mut self, files: Vec<Press>, now: Instant) {
        let fits =
            |text: &str, most: usize| !text.is_empty() && text.encode_utf16().count() <= most;
        for mut press in files {
            // The server takes nothing longer, and would refuse all that is sent with it.
            press.revision = press.revision.filter(|revision| fits(revision, REVISION));
            if fits(&press.path, PATH) {
                let path = press.path.clone();
                self.all.insert(path, (press, Stage::Waiting));
            }
        }
        self.last = Some(now);
    }

    fn waiting(&self) -> impl Iterator<Item = &Press> {
        let all = self.all.values();
        all.filter(|(_, stage)| *stage == Stage::Waiting)
            .map(|(press, _)| press)
    }

    /// How long until what was pressed is to be sent: at once when the page does not show any more.
    pub(super) fn left(&self, shown: bool, now: Instant) -> Option<Duration> {
        self.waiting().next()?;
        let last = self.last.filter(|_| shown);
        Some(last.map_or(Duration::ZERO, |last| {
            PAUSE.saturating_sub(now.saturating_duration_since(last))
        }))
    }

    /// What there is to send, by path.
    pub(super) fn batch(&self) -> Vec<Press> {
        let mut batch: Vec<Press> = self.waiting().cloned().collect();
        batch.sort_by(|one, other| one.path.cmp(&other.path));
        batch
    }

    pub(super) fn sent(&mut self) {
        for (_, stage) in self.all.values_mut() {
            if *stage == Stage::Waiting {
                *stage = Stage::Sent;
            }
        }
    }

    /// Those that were sent are over: taken, or not. What was pressed since is another one.
    pub(super) fn settled(&mut self, taken: bool, now: Instant) {
        self.all.retain(|_, (_, stage)| {
            if *stage != Stage::Sent {
                return true;
            }
            *stage = Stage::Done(now);
            taken
        });
    }

    /// The marks were read, asked for at `asked`.
    pub(super) fn read_back(&mut self, asked: Option<Instant>) {
        self.all.retain(|_, (_, stage)| match stage {
            Stage::Done(at) => asked.is_none_or(|asked| asked < *at),
            _ => true,
        });
    }

    pub(super) fn count(&mut self, marks: Option<&Marks>) {
        let marks = marks.map(|marks| &marks.of);
        let read = marks.into_iter().flatten();
        let read =
            read.filter(|(path, mark)| **mark == Mark::Viewed && !self.all.contains_key(*path));
        let pressed = self.all.values().filter(|(press, _)| press.viewed);
        self.count = read.count() + pressed.count();
        self.version += 1;
    }
}

/// The marks of a pull request as its page shows them.
#[derive(Clone, Copy)]
pub struct Viewed<'a> {
    pub(super) marks: Option<&'a Marks>,
    pub(super) presses: &'a Presses,
}

impl Viewed<'_> {
    pub fn is_viewed(&self, path: &str) -> bool {
        match self.presses.all.get(path) {
            Some((press, _)) => press.viewed,
            None => self.mark(path) == Some(&Mark::Viewed),
        }
    }

    /// Whether commits changed it since it was viewed.
    pub fn is_changed(&self, path: &str) -> bool {
        !self.presses.all.contains_key(path) && self.mark(path) == Some(&Mark::Changed)
    }

    fn mark(&self, path: &str) -> Option<&Mark> {
        self.marks?.of.get(path)
    }

    /// How many are, of all that is known of them.
    pub fn count(&self) -> usize {
        self.presses.count
    }

    pub fn truncated(&self) -> bool {
        self.marks.is_some_and(|marks| marks.truncated)
    }

    /// Another one each time that any of this changed.
    pub fn version(&self) -> u64 {
        self.presses.version
    }
}

#[cfg(test)]
mod tests;
