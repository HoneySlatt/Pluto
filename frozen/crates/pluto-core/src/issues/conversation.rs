//! The comments of an issue as they are read (`issues.comments`): the first page comes with the
//! issue, the others when the reader asks.
//!
//! A tracker gives them from the newest or from the oldest: a page only says where the next one is.
//! They are held in the order they were written, each once.

use std::collections::HashSet;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::json;

use super::{Comment, Comments, Failure};
use crate::forge::instant;

#[derive(Debug, Default)]
pub struct Conversation {
    all: Arc<Vec<Comment>>,
    /// Where the ones that were not read carry on.
    cursor: Option<String>,
    /// How many pages were read after the first.
    depth: u32,
    /// The issue was read again: so are the pages after its first one, as far as they had been.
    /// Until then the older rows stay, so that none that the reader reached goes away.
    rereading: Option<Rereading>,
    waiting: bool,
    failure: Option<Failure>,
    /// Those posted from here that were not read since, the last one last.
    posted: Vec<Comment>,
}

/// How much older than its posting here a comment may be on its tracker: their clocks differ.
const SKEW: i64 = 5 * 60 * 1000;

#[derive(Debug)]
struct Rereading {
    all: Vec<Comment>,
    cursor: String,
    depth: u32,
    wanted: u32,
}

impl Conversation {
    pub fn all(&self) -> &Arc<Vec<Comment>> {
        &self.all
    }

    /// The tracker has more of them.
    pub fn has_more(&self) -> bool {
        self.cursor.is_some()
    }

    /// The next ones are on their way.
    pub fn waiting(&self) -> bool {
        self.waiting || self.rereading.is_some()
    }

    /// Why the last page could not be read; `None` once one is.
    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }

    /// Those posted from here that are among the ones not read, after which they come.
    pub fn posted(&self) -> &[Comment] {
        match self.has_more() {
            true => &self.posted,
            false => &[],
        }
    }

    /// `viewer` posted `body` from here. The tracker did not say what it calls the comment.
    pub(super) fn post(&mut self, viewer: &str, body: &str, at: DateTime<Utc>) {
        let said = json!({
            "id": format!("posted {} {}", at.timestamp_millis(), self.posted.len()),
            "author": {"login": viewer},
            "body": body,
            "createdAt": at.to_rfc3339(),
        });
        self.posted.extend(Comment::read(&said));
    }

    /// Lets go of those posted from here that are read by now.
    pub(super) fn look_for_posted(&mut self) {
        // Until it is over, what shows is from before.
        if self.rereading.is_some() {
            return;
        }
        if !self.has_more() {
            self.posted.clear();
        }
        let all = &self.all;
        self.posted
            .retain(|posted| !all.iter().any(|read| is_it(read, posted)));
    }

    /// The page to ask for, for what is read again.
    pub(super) fn due(&self) -> Option<String> {
        let rereading = self.rereading.as_ref().filter(|_| !self.waiting)?;
        Some(rereading.cursor.clone())
    }

    /// The page to ask for, when the reader wants more.
    pub(super) fn next(&self) -> Option<String> {
        self.cursor.clone().filter(|_| !self.waiting())
    }

    pub(super) fn sent(&mut self) {
        self.waiting = true;
    }

    /// The issue was read, and its first page with it. A page that was on its way is asked again
    /// under this one: its cursor is of the older one.
    pub(super) fn begin(&mut self, first: &Comments) {
        let wanted = match &self.rereading {
            Some(rereading) => rereading.wanted,
            None => self.depth + u32::from(self.waiting),
        };
        self.waiting = false;
        self.failure = None;
        let all = joined(&[], first.all.clone(), true);
        match first.cursor.clone().filter(|_| wanted > 0) {
            Some(cursor) => {
                self.rereading = Some(Rereading {
                    all,
                    cursor,
                    depth: 0,
                    wanted,
                });
            }
            None => self.show(all, first.cursor.clone(), 0),
        }
    }

    /// The page that was asked for. `newer`: this tracker goes from the oldest to the newest.
    pub(super) fn take(&mut self, page: Result<Comments, Failure>, newer: bool) {
        self.waiting = false;
        self.failure = page.as_ref().err().cloned();
        match (self.rereading.take(), page) {
            (None, Err(_)) => {}
            (None, Ok(page)) => {
                let all = joined(&self.all, page.all, newer);
                self.show(all, page.cursor, self.depth + 1);
            }
            (Some(read), Err(_)) => {
                // What was read before stands in for what could not be read again.
                let all = joined(&self.all, read.all, !newer);
                self.show(all, Some(read.cursor), read.depth);
            }
            (Some(read), Ok(page)) => {
                let all = joined(&read.all, page.all, newer);
                let depth = read.depth + 1;
                match page.cursor {
                    Some(cursor) if depth < read.wanted => {
                        self.rereading = Some(Rereading {
                            all,
                            cursor,
                            depth,
                            ..read
                        });
                    }
                    cursor => self.show(all, cursor, depth),
                }
            }
        }
    }

    fn show(&mut self, all: Vec<Comment>, cursor: Option<String>, depth: u32) {
        self.all = Arc::new(all);
        self.cursor = cursor;
        self.depth = depth;
        self.rereading = None;
    }

    /// The connection is gone. What was read again is asked again; the reader presses again for
    /// more.
    pub(super) fn lost(&mut self) {
        self.waiting = false;
    }
}

/// Whether the comment that was `read` is the one that was `posted` from here, and not an older one
/// of the same words.
fn is_it(read: &Comment, posted: &Comment) -> bool {
    let by = |one: &Comment| {
        let author = one.said.author.as_ref();
        author.map(|author| author.login.to_lowercase())
    };
    let at = |one: &Comment| instant(&one.said.created_at);
    read.said.written.trim() == posted.said.written.trim()
        && by(read) == by(posted)
        && at(read) >= at(posted).map(|at| at - SKEW)
}

/// `held` with the comments of a `page` that was read since, in the order they were written; those
/// of one instant in the order they came, the page's last when it is `after`.
fn joined(held: &[Comment], mut page: Vec<Comment>, after: bool) -> Vec<Comment> {
    let mut ids = HashSet::new();
    page.retain(|comment| ids.insert(comment.said.id.clone()));
    let older = held.iter().filter(|one| !ids.contains(&one.said.id));
    let mut all: Vec<Comment> = match after {
        true => older.cloned().chain(page).collect(),
        false => {
            page.extend(older.cloned());
            page
        }
    };
    all.sort_by_cached_key(|comment| instant(&comment.said.created_at));
    all
}
