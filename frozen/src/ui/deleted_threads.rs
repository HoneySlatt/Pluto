//! What is kept here for a thread, once the server no longer has it: the words that were written in
//! it and not sent go to the stash, where the user finds them, and its saved panel goes.
//!
//! A thread may be missing from the server's list without being deleted, so nothing goes on that
//! alone:
//! - the list says of an archived thread what it says of a deleted one. The archive is asked, and
//!   without its answer, read whole, nothing goes;
//! - a list that was not read whole, or holds no thread, says nothing of what it lacks;
//! - another server may answer at the same address, and one whose backup was restored is back to
//!   before it had the thread. So each thread that something is kept for is noted with the server
//!   that listed it and the place in its history: only a later list of that server counts.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::App;
use crate::protocol::NO_RECEIPT;
use crate::ui::toasts::{Kind, Toast};

const REQUEST: &str = "deleted-threads";

/// The last known list that had a thread.
#[derive(Clone, Deserialize, Serialize)]
struct Seen {
    /// The id of the server's environment.
    server: String,
    sequence: u64,
    temporary: bool,
}

#[derive(Default)]
pub(crate) struct DeletedThreads {
    /// The threads that something is kept for, from one run to the next.
    seen: BTreeMap<String, Seen>,
    /// The server whose list the state holds: the config of the next one comes before its list.
    lister: String,
    /// This connection's list was compared with them.
    looked: bool,
    /// The threads that the list no longer has, until the archive is asked about them.
    left: BTreeSet<String>,
    /// Those that the archive was asked about.
    asked: Option<BTreeSet<String>>,
    /// Those that the archive does not have, and where in the server's history it was read. The
    /// list has to reach that place: one that has just left the archive is not in it yet.
    gone: BTreeMap<String, u64>,
    /// The deletions that the user confirmed, by thread: the command that asks for each.
    confirmed: HashMap<String, String>,
}

impl DeletedThreads {
    /// What the last run noted.
    pub(crate) fn read(saved: &Value) -> Self {
        let threads = saved.as_object().into_iter().flatten();
        let seen = threads.filter_map(|(thread, seen)| {
            let seen = Seen::deserialize(seen).ok()?;
            Some((thread.clone(), seen))
        });
        Self {
            seen: seen.collect(),
            ..Self::default()
        }
    }

    /// What the next run reads.
    pub(crate) fn saved(&self) -> Value {
        json!(self.seen)
    }

    /// What was asked is not answered, and the next connection looks again.
    pub(crate) fn connection_lost(&mut self) {
        self.looked = false;
        self.left.clear();
        self.asked = None;
        self.gone.clear();
    }

    pub(crate) fn forget_server(&mut self) {
        self.connection_lost();
        self.confirmed.clear();
    }
}

/// The threads of the archive that `answer` gives and the place in the server's history that it
/// was read at; none when a part of it cannot be read.
fn archived(answer: &Value) -> Option<(HashSet<&str>, u64)> {
    let threads = answer["threads"].as_array()?.iter();
    let ids = threads.map(|thread| thread["id"].as_str());
    Some((
        ids.collect::<Option<_>>()?,
        answer["snapshotSequence"].as_u64()?,
    ))
}

impl App {
    /// Notes the threads that something is kept for and that the list has: all of them `again`, or
    /// those that this server is not known to have. Whether something changed.
    pub(crate) fn note_kept_threads(&mut self, again: bool) -> bool {
        let server = self.deleted_threads.lister.clone();
        // Without a server, no chat is known for a temporary one: the next list finds them.
        let known = self.connected() && !server.is_empty();
        let Some(sequence) = self.state.list_sequence().filter(|_| known) else {
            return false;
        };
        let noted = |thread: &str| {
            let seen = self.deleted_threads.seen.get(thread);
            seen.is_some_and(|seen| seen.server == server)
        };
        let kept = self.panels.keys().map(String::as_str);
        let kept = kept.chain(self.threads_with_drafts());
        let kept = kept.filter(|thread| again || !noted(thread));
        let listed = kept.filter_map(|thread| self.listed_thread(thread));
        let listed: Vec<_> = listed
            .map(|thread| {
                let seen = Seen {
                    server: server.clone(),
                    sequence,
                    temporary: self.is_temporary_thread(thread),
                };
                (thread.id.clone(), seen)
            })
            .collect();
        let changed = !listed.is_empty();
        self.deleted_threads.seen.extend(listed);
        changed
    }

    /// The connection has given the list `item`, which the state holds: the threads that left it
    /// since the last one are looked for, once a connection.
    pub(crate) fn find_deleted_threads(&mut self, item: &Value) {
        // The projects' identities alone, which follow the list.
        if item.get("resolvedRepositoryIdentityRoots").is_some() {
            return;
        }
        let server = self.environment_id();
        self.deleted_threads.lister = server.clone();
        let Some(sequence) = self.state.list_sequence().filter(|_| !server.is_empty()) else {
            return;
        };
        let of_before = |seen: &Seen| seen.server == server && seen.sequence > sequence;
        self.deleted_threads.seen.retain(|_, seen| !of_before(seen));
        // This client never asks a list to leave a part out.
        let whole = item["snapshot"]["olderSettled"].is_null() && !self.state.threads.is_empty();
        if whole && !std::mem::replace(&mut self.deleted_threads.looked, true) {
            let panels = self.panels.keys().map(String::as_str);
            let kept = panels.chain(self.threads_with_drafts());
            let kept: HashSet<String> = kept.map(str::to_owned).collect();
            let known = &mut self.deleted_threads.seen;
            known.retain(|thread, seen| seen.server != server || kept.contains(thread));
            let missing = self.deleted_threads.seen.iter().filter(|(thread, seen)| {
                // One on screen keeps its words under the user's eyes.
                seen.server == server
                    && self.listed_thread(thread).is_none()
                    && !self.composer_on_screen(thread)
            });
            let missing: Vec<String> = missing.map(|(thread, _)| thread.clone()).collect();
            self.deleted_threads.left.extend(missing);
            // The deletions that the last connection took with it.
            let listed = &self.state.threads;
            let confirmed = &mut self.deleted_threads.confirmed;
            confirmed.retain(|thread, _| listed.get(thread).is_none());
            self.ask_the_archive();
        }
        if self.note_kept_threads(true) {
            crate::app::save_ui_state(self);
        }
    }

    /// `thread`, of `project`, has left the server's list.
    pub(crate) fn thread_left(&mut self, thread: &str, project: &str) {
        if !self.wrote_in(thread) && !self.panels.contains_key(thread) {
            return;
        }
        if let Some(sequence) = self.state.list_sequence() {
            let project = self.state.project(project);
            let seen = Seen {
                server: self.deleted_threads.lister.clone(),
                sequence,
                temporary: project.is_some_and(|project| self.is_temporary_chats(project)),
            };
            self.deleted_threads.seen.insert(thread.to_owned(), seen);
        }
        self.deleted_threads.left.insert(thread.to_owned());
        self.ask_the_archive();
    }

    fn ask_the_archive(&mut self) {
        if self.deleted_threads.left.is_empty() || self.deleted_threads.asked.is_some() {
            return;
        }
        self.deleted_threads.asked = Some(std::mem::take(&mut self.deleted_threads.left));
        self.send_request(
            REQUEST.into(),
            "orchestration.getArchivedShellSnapshot",
            json!({}),
        );
    }

    /// Whether `key` is that of the archive asked here, whose answer this takes.
    pub(crate) fn deleted_threads_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if key != REQUEST {
            return false;
        }
        let asked = self.deleted_threads.asked.take().unwrap_or_default();
        let Some((archived, sequence)) = result.as_ref().ok().and_then(archived) else {
            // They wait for the next thread that leaves, or the next connection.
            self.deleted_threads.left.extend(asked);
            return true;
        };
        let gone = asked.into_iter();
        let gone = gone.filter(|thread| !archived.contains(thread.as_str()));
        let gone = gone.map(|thread| (thread, sequence));
        self.deleted_threads.gone.extend(gone);
        self.clean_after_the_gone();
        // Those that left meanwhile: the archive was read before.
        self.ask_the_archive();
        true
    }

    /// The list went forward: what the archive no longer has either is gone.
    pub(crate) fn clean_after_the_gone(&mut self) {
        let Some(sequence) = self.state.list_sequence() else {
            return;
        };
        let mut reached = Vec::new();
        self.deleted_threads.gone.retain(|thread, read_at| {
            let waits = *read_at > sequence;
            if !waits {
                reached.push(thread.clone());
            }
            waits
        });
        for thread in reached {
            if self.listed_thread(&thread).is_none() {
                self.clean_after(&thread);
            }
        }
    }

    fn clean_after(&mut self, thread: &str) {
        let known = &mut self.deleted_threads;
        let temporary = known.seen.get(thread).is_some_and(|seen| seen.temporary);
        if known.confirmed.remove(thread).is_some() || temporary {
            self.forget_what_is_kept(thread);
            return;
        }
        self.panels.remove(thread);
        let incoming = self.take_incoming(thread);
        let draft = self.take_draft(thread);
        if draft.is_empty() && incoming.is_none() {
            return;
        }
        // Nothing in the stash waits for a file, which would never be there.
        let mut files = draft.files.iter();
        let ready = incoming.is_none() && files.all(|file| matches!(file.upload, Some(Ok(_))));
        let place = if self.stash_is_full() {
            self.keep_as_new_draft(draft, incoming);
            "The stash is full: they are in a draft, in the sidebar."
        } else if !ready {
            self.keep_as_new_draft(draft, incoming);
            "They are in a draft, in the sidebar."
        } else {
            self.stash_aside(draft);
            "They are in the stash, above the composer."
        };
        let title = "Words were left in a deleted thread";
        self.toasts
            .add_once(Toast::new(Kind::Info, title).description(place));
    }

    fn forget_what_is_kept(&mut self, thread: &str) {
        self.panels.remove(thread);
        self.forget_draft(thread);
    }

    /// The user was told that all goes with the thread, or the project's threads, that `command`
    /// deletes: nothing is kept of them once the server did it.
    pub(crate) fn deletion_confirmed(&mut self, command: &Value) {
        let threads: Vec<String> = match command["type"].as_str() {
            Some("thread.delete") => command["threadId"]
                .as_str()
                .map(str::to_owned)
                .into_iter()
                .collect(),
            Some("project.delete") => {
                let project = command["projectId"].as_str().unwrap_or_default();
                let threads = self.state.threads.of_project(project);
                threads.map(|thread| thread.id.clone()).collect()
            }
            _ => return,
        };
        let id = command["commandId"].as_str().unwrap_or_default();
        let confirmed = threads.into_iter().map(|thread| (thread, id.to_owned()));
        self.deleted_threads.confirmed.extend(confirmed);
    }

    /// The receipt, or with `refusal` the refusal, of the command `id`.
    pub(crate) fn deletion_settled(&mut self, id: &str, refusal: Option<&str>) {
        // Whether the server did it is not known: the list will tell.
        if refusal == Some(NO_RECEIPT) {
            return;
        }
        let confirmed = &mut self.deleted_threads.confirmed;
        let settled: Vec<String> = confirmed
            .extract_if(|_, command| command == id)
            .map(|(thread, _)| thread)
            .collect();
        if refusal.is_none() {
            for thread in settled {
                self.forget_what_is_kept(&thread);
            }
        }
    }
}
