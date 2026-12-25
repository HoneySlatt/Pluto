//! What was made for a revision of a pull request and is kept with it, a report or a page of HTML,
//! on a forge that has such a place (`PullRequestArtifacts`).
//!
//! The server gives a few at a time, a text with the list that names it. The source of a page of
//! HTML is asked apart, when its reader opens it. It is a stranger's: it is shown as text, never
//! run.

use serde_json::{Value, json};

use super::UNREADABLE;
use crate::forge::{Body, TEXT, filled, line_of, too_long};

/// The largest page of HTML that the server gives, in bytes (`ARTIFACT_HTML_BYTES`).
const HTML: usize = 2 * 1024 * 1024;
/// How many lines of its source show, and how many characters of each: a page may be one line.
pub const LINES: usize = 100_000;
const LONGEST: usize = 2_000;

/// Which of them are asked: a page of them, the first one being one, for a commit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    pub page: u32,
    pub sha: Option<String>,
}

impl Wanted {
    pub(super) fn add_to(&self, payload: &mut Value) {
        payload["page"] = json!(self.page.max(1));
        if let Some(sha) = &self.sha {
            payload["headSha"] = json!(sha);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    pub number: u64,
    /// A stranger's, for one line.
    pub name: String,
    pub author: Option<String>,
    pub commit: Option<String>,
    /// What it says, when it is a text.
    pub text: Option<Body>,
    /// When it last changed, for a page of HTML whose source can be asked.
    pub html: Option<String>,
}

impl Artifact {
    fn read(value: &Value) -> Option<Self> {
        let text = value["markdown"].as_str();
        Some(Self {
            number: value["number"].as_u64().filter(|number| *number > 0)?,
            name: line_of(&value["name"]),
            author: filled(&value["author"]),
            commit: filled(&value["commitSha"]),
            // The server leaves out what is longer. One with nothing to see is empty, not unknown.
            text: text
                .filter(|text| !too_long(text, TEXT))
                .map(|text| Body::read(text).unwrap_or_else(|| Body::new(""))),
            html: filled(&value["htmlUpdatedAt"]),
        })
    }

    /// Whether it opens here: any other is on its forge alone.
    pub fn opens(&self) -> bool {
        self.text.is_some() || self.html.is_some()
    }
}

/// A page of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifacts {
    pub items: Vec<Artifact>,
    pub more: bool,
}

impl Artifacts {
    pub(super) fn read(value: &Value) -> Result<Self, String> {
        let items = value["items"].as_array().ok_or(UNREADABLE)?;
        let items: Option<Vec<Artifact>> = items.iter().map(Artifact::read).collect();
        Ok(Self {
            items: items.ok_or(UNREADABLE)?,
            more: value["hasNextPage"] == true,
        })
    }
}

/// The source of a page of HTML.
#[derive(Debug, PartialEq, Eq)]
pub struct Source {
    text: String,
    /// Where each line starts.
    starts: Vec<u32>,
    /// It has more lines than show.
    pub cut: bool,
}

impl Source {
    pub(super) fn read(value: &Value) -> Result<Self, String> {
        // The server leaves it out once the forge has another version of it.
        let text = value["html"].as_str().ok_or(
            "The host has another version of it now, or none. Refresh the page to see which.",
        )?;
        Self::of(text)
    }

    fn of(text: &str) -> Result<Self, String> {
        if text.len() > HTML {
            return Err("It is too large to be shown here.".to_owned());
        }
        let ends = text.match_indices('\n').map(|(at, _)| at as u32 + 1);
        // What follows the last end is a line when there is something in it.
        let ends = ends.filter(|end| (*end as usize) < text.len());
        let mut starts: Vec<u32> = std::iter::once(0).chain(ends).take(LINES + 1).collect();
        let cut = starts.len() > LINES;
        starts.truncate(LINES);
        Ok(Self {
            text: text.to_owned(),
            starts,
            cut,
        })
    }

    /// The whole of it, to be copied.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The line at `at`, as much of it as shows, and whether that is all.
    pub fn line(&self, at: usize) -> (&str, bool) {
        let Some(start) = self.starts.get(at) else {
            return ("", true);
        };
        let rest = &self.text[*start as usize..];
        // A line may be the whole of it: no more is looked at than shows.
        let end = rest.char_indices().take(LONGEST + 1);
        let end = end.map(|(at, c)| (at, c == '\n')).enumerate();
        for (count, (at, ends)) in end {
            if ends || count == LONGEST {
                return (rest[..at].trim_end_matches('\r'), ends);
            }
        }
        (rest, true)
    }
}

#[cfg(test)]
mod tests;
