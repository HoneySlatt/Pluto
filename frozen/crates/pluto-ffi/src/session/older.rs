//! What a trimmed list leaves out (`pluto_core::listing`), asked for when a screen needs it: the
//! next page of the threads that are over, those that a search finds, and the thread that opens by
//! its id alone (`olderSettledThreads.ts`, `threadFamilies.ts`). Of a server that gives its whole
//! list, nothing is asked.
//!
//! What was asked is forgotten with the connection, and with each new list: whoever still needs it
//! asks again.

use std::collections::HashMap;

use pluto_core::protocol::Action;
use pluto_core::spaces::Space;
use serde_json::{Value, json};

use super::Session;
use super::last_place::LastPlace;

/// How many threads a page has, as in T3's sidebar.
const PAGE: usize = 25;
/// The most threads that a search brings: more would not be read.
const FOUND: usize = 50;
/// What the server searches for at least (`OrchestrationSearchThreadsInput`).
const SHORTEST_QUERY: usize = 2;

/// Where a list goes on past what the phone holds.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct OlderThreads {
    /// How many there are.
    pub left: u32,
    /// The page to ask for: another one each time a page came.
    pub page: u32,
    /// `load_older` would ask for it: it is not on its way, and the server is there.
    pub ready: bool,
    /// The last try failed: the owner asks again.
    pub failed: bool,
}

/// How far one list of the phone was read.
#[derive(Default)]
struct Shelf {
    /// The last thread read; none at the first page.
    after: Option<Value>,
    pages: u32,
    loading: bool,
    failed: bool,
    /// The server has no more.
    ended: bool,
}

/// A search: in the chats or not, and its words.
type Search = (bool, String);

#[derive(Default)]
pub struct Older {
    /// Counts the lists: an answer about an earlier one says nothing of this one.
    list: u64,
    shelves: HashMap<String, Shelf>,
    counting: bool,
    /// What the drawer searches for.
    search: Option<Search>,
    /// The search on its way: one at a time.
    searching: Option<Search>,
    /// The last one that the server answered.
    searched: Option<Search>,
    /// The threads looked for by their id: false on their way, true when the server has none.
    sought: HashMap<String, bool>,
}

impl Older {
    /// The connection is gone, and what was asked with it.
    pub fn cut(&mut self) {
        for shelf in self.shelves.values_mut() {
            shelf.loading = false;
        }
        self.counting = false;
        self.searching = None;
        self.sought.clear();
    }

    /// Another list: it holds none of what was read beside the last one.
    fn another_list(&mut self) {
        let (list, search) = (self.list + 1, self.search.take());
        *self = Self {
            list,
            search,
            ..Self::default()
        };
    }
}

impl Session {
    /// The projects of the list of `project`, else of the place on screen.
    fn shelf_projects(&self, project: Option<&str>) -> Vec<&str> {
        let shown = self.state.projects.iter().filter(|p| match project {
            Some(id) => p.id == id,
            None => {
                let space = self.project_space(p);
                space != Space::Temporary && space.is_chat() == self.chat
            }
        });
        shown.map(|p| p.id.as_str()).collect()
    }

    fn shelf_name(&self, project: Option<&str>) -> String {
        match project {
            Some(id) => format!("project:{id}"),
            None => if self.chat { "chat" } else { "code" }.to_owned(),
        }
    }

    /// Where the list of `project`, else of the place on screen, goes on; none when the phone holds
    /// all of it.
    pub fn older_threads(&self, project: Option<&str>) -> Option<OlderThreads> {
        let projects = self.shelf_projects(project);
        let left = self.state.count_unlisted(|id| projects.contains(&id));
        let shelf = self.older.shelves.get(&self.shelf_name(project));
        if left == 0 || shelf.is_some_and(|shelf| shelf.ended) {
            return None;
        }
        Some(OlderThreads {
            left: left as u32,
            page: shelf.map_or(0, |shelf| shelf.pages),
            ready: self.net.online() && !shelf.is_some_and(|shelf| shelf.loading),
            failed: shelf.is_some_and(|shelf| shelf.failed),
        })
    }

    /// Asks for the next page of that list, unless it is on its way.
    pub fn load_older(&mut self, project: Option<&str>) {
        let Some(older) = self.state.older_settled() else {
            return;
        };
        if !self.older_threads(project).is_some_and(|older| older.ready) {
            return;
        }
        let name = self.shelf_name(project);
        let after = self.older.shelves.get(&name);
        let after = after.and_then(|shelf| shelf.after.clone());
        let page = json!({
            "before": after.unwrap_or_else(|| json!({"settledAt": older.before})),
            "projectIds": self.shelf_projects(project),
            "limit": PAGE,
        });
        let loading = self.ask_older(
            &format!("page:{name}"),
            "orchestration.getOlderSettledThreads",
            page,
        );
        let shelf = self.older.shelves.entry(name).or_default();
        (shelf.loading, shelf.failed) = (loading, false);
    }

    /// The drawer searches for `query`: among the older threads too.
    pub fn search_older(&mut self, query: &str) {
        self.older.search = searchable(query).map(|query| (self.chat, query));
        self.go_on_searching();
    }

    /// Whether the server has yet to say what it finds for `query`.
    pub fn searches_older(&self, query: &str) -> bool {
        let search = searchable(query).map(|query| (self.chat, query));
        search.is_some_and(|search| self.to_search(&search))
    }

    fn to_search(&self, search: &Search) -> bool {
        let projects = self.shelf_projects(None);
        self.net.online()
            && search.0 == self.chat
            && self.older.searched.as_ref() != Some(search)
            && self.state.count_unlisted(|id| projects.contains(&id)) > 0
    }

    /// Asks for what the drawer searches for, once the search before it is answered.
    fn go_on_searching(&mut self) {
        let (None, Some(search)) = (&self.older.searching, self.older.search.clone()) else {
            return;
        };
        let Some(older) = self.state.older_settled() else {
            return;
        };
        if !self.to_search(&search) {
            return;
        }
        let input = json!({
            "query": search.1,
            "titlesOnly": true,
            "olderSettledBefore": older.before,
            "projectIds": self.shelf_projects(None),
            "limit": FOUND,
        });
        if self.ask_older("search", "orchestration.searchThreads", input) {
            self.older.searching = Some(search);
        }
    }

    /// Whether the thread `id`, which the list lacks, may still be one that it leaves out.
    pub fn may_be_older(&self, id: &str) -> bool {
        self.leaves_families_out() && self.older.sought.get(id) != Some(&true)
    }

    /// Whether the list may lack a thread that exists, whatever its state.
    fn leaves_families_out(&self) -> bool {
        self.state.config["shellThreadFamilies"] == true
    }

    /// The server said something of the list: a `whole` new one, or a change.
    pub(super) fn list_changed(&mut self, whole: bool) {
        if whole {
            self.older.another_list();
        }
        self.go_on_searching();
        self.recount_older();
        self.seek_absent();
    }

    /// Asks how many threads the list leaves out, when a change moved their number.
    fn recount_older(&mut self) {
        if !self.older.counting
            && self.net.online()
            && let Some(input) = self.state.take_recount()
        {
            let method = "orchestration.getOlderSettledThreads";
            self.older.counting = self.ask_older("counts", method, input);
        }
    }

    /// Looks for the threads that the phone needs and that the list lacks: the one on screen, and
    /// the temporary chats still to delete.
    pub(super) fn seek_absent(&mut self) {
        if !self.listed || !self.net.online() || !self.leaves_families_out() {
            return;
        }
        let left = self.temporary.iter();
        let left = left.filter(|id| !self.deleted.contains(*id));
        let needed: Vec<String> = self.selected.iter().chain(left).cloned().collect();
        for id in needed {
            // A new thread is not there before its launch is answered.
            let known = self.thread(&id).is_some() || self.waiting(&format!("launch:{id}"));
            if known || self.older.sought.contains_key(&id) {
                continue;
            }
            let input = json!({"threadId": id});
            if self.ask_older(
                &format!("family:{id}"),
                "orchestration.getThreadFamily",
                input,
            ) {
                self.older.sought.insert(id, false);
            }
        }
    }

    /// Looks for the thread `id` again after a failure.
    pub(super) fn seek_again(&mut self, id: &str) {
        self.older.sought.remove(id);
        self.seek_absent();
    }

    fn ask_older(&mut self, what: &str, method: &'static str, payload: Value) -> bool {
        self.send(Action::Request {
            key: format!("older:{}:{what}", self.older.list),
            method,
            payload,
        })
    }

    /// Takes the answer to the request `key`, when it is one of these.
    pub(super) fn older_answered(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        let Some((list, what)) = key.strip_prefix("older:").and_then(|k| k.split_once(':')) else {
            return false;
        };
        if list != self.older.list.to_string() {
            return true;
        }
        // Threads that cannot be read are a failure like another.
        let result = result.as_ref().map_err(String::clone).and_then(|read| {
            let added = self.state.add_threads(read)?;
            self.notices.learn(&added);
            Ok(read)
        });
        match what.split_once(':') {
            Some(("page", shelf)) => self.page_read(shelf, result),
            Some(("family", id)) => self.sought(id, result.map(|_| ())),
            _ if what == "counts" => {
                self.older.counting = false;
                // Failed, they stay what they were until the next change.
                if let Ok(read) = result {
                    self.state.recounted(read);
                    self.recount_older();
                }
            }
            _ => self.searched(result.map(|_| ())),
        }
        // Those read may be the one on screen, or a chat to delete.
        self.threads_came();
        self.confirm_last_place();
        true
    }

    fn page_read(&mut self, shelf: &str, read: Result<&Value, String>) {
        let Some(shelf) = self.older.shelves.get_mut(shelf) else {
            return;
        };
        shelf.loading = false;
        let Ok(read) = read else {
            shelf.failed = true;
            return;
        };
        let threads = read["threads"].as_array().map_or(&[][..], Vec::as_slice);
        shelf.pages += 1;
        shelf.ended = threads.len() < PAGE;
        if let Some(last) = threads.last() {
            shelf.after = Some(json!({"settledAt": last["settledAt"], "threadId": last["id"]}));
        }
    }

    fn searched(&mut self, found: Result<(), String>) {
        self.older.searched = self.older.searching.take();
        if let Err(error) = found {
            self.show_toast(format!("Could not search the older threads: {error}"));
        }
        self.go_on_searching();
    }

    fn sought(&mut self, id: &str, found: Result<(), String>) {
        if self.thread(id).is_some() {
            self.older.sought.remove(id);
            return;
        }
        self.older.sought.insert(id.to_owned(), true);
        match found {
            // It was deleted already.
            Ok(()) => {
                if self.temporary.remove(id) {
                    self.keep_temporary();
                }
            }
            Err(error) if self.selected.as_deref() == Some(id) => {
                // Not known to be gone: its page says why it does not open.
                self.last_place = LastPlace::Over;
                self.thread_error.get_or_insert((id.to_owned(), error));
            }
            Err(_) => {}
        }
    }
}

/// `query` as the server searches for it; none when it is too short.
fn searchable(query: &str) -> Option<String> {
    let query = query.trim();
    (query.chars().count() >= SHORTEST_QUERY).then(|| query.to_owned())
}
