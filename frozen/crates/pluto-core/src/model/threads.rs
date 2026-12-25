//! The shell's threads: the list the server gave, each found by its id without a search, and a
//! stamp that says whether the list is still the one a value was derived from.
//!
//! A frame asks the list many things, and a long-time user's holds thousands of threads: what a
//! frame needs is gathered in one pass after a change ([`Index`]), or kept under the
//! [`Threads::stamp`].

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use super::Thread;

/// The last stamp given. Shared by every list, so that a list replaced by another, after a
/// reconnection, never has the stamp of the first.
static STAMPS: AtomicU64 = AtomicU64::new(0);

fn next_stamp() -> u64 {
    STAMPS.fetch_add(1, Ordering::Relaxed) + 1
}

/// What frames ask of the list, as places in it.
#[derive(Default)]
struct Index {
    /// Where each id first is.
    ids: HashMap<String, usize>,
    /// Each project's threads, in the list's order.
    projects: HashMap<String, Vec<usize>>,
    /// Each project's newest thread among those the lists show.
    newest: HashMap<String, usize>,
    /// The threads that wait on the user and tell the thread above them.
    asking: Vec<usize>,
}

impl Index {
    fn of(list: &[Arc<Thread>]) -> Self {
        let mut index = Self {
            ids: HashMap::with_capacity(list.len()),
            ..Self::default()
        };
        for (place, thread) in list.iter().enumerate() {
            index.ids.entry(thread.id.clone()).or_insert(place);
            let project = &thread.project_id;
            match index.projects.get_mut(project) {
                Some(places) => places.push(place),
                None => {
                    index.projects.insert(project.clone(), vec![place]);
                }
            }
            if thread.archived_at.is_none() {
                let newest = index.newest.entry(project.clone()).or_insert(place);
                if thread.created_at >= list[*newest].created_at {
                    *newest = place;
                }
            }
            if thread.pending_runtime_request.is_some()
                && thread.is_subagent()
                && !thread.is_provider_native_subagent()
                && thread.child_run_live()
            {
                index.asking.push(place);
            }
        }
        index
    }
}

/// Read as the `Vec` it holds. Borrowing it mutably counts as a change.
pub struct Threads {
    list: Vec<Arc<Thread>>,
    /// Made when first asked for after a change.
    index: OnceLock<Index>,
    stamp: u64,
}

impl Threads {
    pub fn get(&self, id: &str) -> Option<&Arc<Thread>> {
        self.index().ids.get(id).map(|place| &self.list[*place])
    }

    /// The threads of `project`, in the list's order.
    pub fn of_project(&self, project: &str) -> impl Iterator<Item = &Arc<Thread>> {
        let places = self.index().projects.get(project);
        places.into_iter().flatten().map(|place| &self.list[*place])
    }

    /// The thread created last among those of `projects` that the lists show; of two created at
    /// once, the one later in the list.
    pub fn newest_of<'a>(&self, projects: impl Iterator<Item = &'a str>) -> Option<&Arc<Thread>> {
        let newest = &self.index().newest;
        let places = projects.filter_map(|project| newest.get(project));
        let place = places.max_by_key(|place| (&self.list[**place].created_at, **place))?;
        Some(&self.list[*place])
    }

    /// The threads that wait on the user and tell the thread above them (live subagents).
    pub fn asking_parent(&self) -> impl Iterator<Item = &Arc<Thread>> {
        self.index().asking.iter().map(|place| &self.list[*place])
    }

    fn index(&self) -> &Index {
        self.index.get_or_init(|| Index::of(&self.list))
    }

    /// Changes whenever the list may have, and is never given twice.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }
}

impl From<Vec<Arc<Thread>>> for Threads {
    fn from(list: Vec<Arc<Thread>>) -> Self {
        Self {
            list,
            index: OnceLock::new(),
            stamp: next_stamp(),
        }
    }
}

impl Default for Threads {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl Deref for Threads {
    type Target = Vec<Arc<Thread>>;

    #[cfg_attr(debug_assertions, track_caller)]
    fn deref(&self) -> &Self::Target {
        #[cfg(debug_assertions)]
        reads::count();
        &self.list
    }
}

impl DerefMut for Threads {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.index = OnceLock::new();
        self.stamp = next_stamp();
        &mut self.list
    }
}

impl<'a> IntoIterator for &'a Threads {
    type Item = &'a Arc<Thread>;
    type IntoIter = std::slice::Iter<'a, Arc<Thread>>;

    #[cfg_attr(debug_assertions, track_caller)]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Threads {
    type Item = &'a mut Arc<Thread>;
    type IntoIter = std::slice::IterMut<'a, Arc<Thread>>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// Where this program's thread read the list as a whole: the tests' way to see that a frame does
/// not. Debug builds only.
#[cfg(debug_assertions)]
pub mod reads {
    use std::cell::RefCell;
    use std::panic::Location;

    thread_local! {
        static READS: RefCell<Option<Vec<&'static Location<'static>>>> =
            const { RefCell::new(None) };
    }

    #[track_caller]
    pub(super) fn count() {
        let caller = Location::caller();
        READS.with_borrow_mut(|reads| {
            if let Some(reads) = reads {
                reads.push(caller);
            }
        });
    }

    /// The lines that read a list while `work` ran, one entry a read.
    pub fn during(work: impl FnOnce()) -> Vec<String> {
        READS.set(Some(Vec::new()));
        work();
        let reads = READS.take().unwrap_or_default();
        reads
            .iter()
            .map(|at| format!("{}:{}", at.file(), at.line()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: &str, title: &str) -> Arc<Thread> {
        Arc::new(Thread {
            id: id.into(),
            title: title.into(),
            ..Thread::default()
        })
    }

    #[test]
    fn finds_a_thread_through_every_change() {
        let mut threads = Threads::from(vec![thread("a", "A"), thread("b", "B"), thread("a", "2")]);
        let title = |threads: &Threads, id| threads.get(id).map(|t| t.title.clone());
        assert_eq!(title(&threads, "a").as_deref(), Some("A"), "the first one");
        assert_eq!(title(&threads, "c"), None);
        threads.push(thread("c", "C"));
        assert_eq!(title(&threads, "c").as_deref(), Some("C"));
        threads.remove(0);
        assert_eq!(title(&threads, "a").as_deref(), Some("2"));
        assert_eq!(title(&threads, "c").as_deref(), Some("C"));
        threads.clear();
        assert_eq!(title(&threads, "a"), None);
    }

    #[test]
    fn tells_each_projects_threads_and_its_newest_listed_one() {
        let one = |id: &str, project: &str, created: &str| Thread {
            id: id.into(),
            project_id: project.into(),
            created_at: created.into(),
            ..Thread::default()
        };
        let archived = Thread {
            archived_at: Some("4".into()),
            ..one("archived", "p", "4")
        };
        let list = [
            one("old", "p", "1"),
            one("new", "p", "3"),
            one("q", "q", "2"),
            archived,
            one("same", "q", "3"),
        ];
        let threads = Threads::from(list.map(Arc::new).to_vec());
        let ids = |project| {
            threads
                .of_project(project)
                .map(|t| &t.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("p"), ["old", "new", "archived"]);
        assert_eq!(ids("none"), Vec::<&String>::new());
        let newest = |projects: &[&str]| {
            let newest = threads.newest_of(projects.iter().copied());
            newest.map(|thread| thread.id.as_str())
        };
        assert_eq!(newest(&["p"]), Some("new"));
        assert_eq!(newest(&["none", "q"]), Some("same"));
        assert_eq!(newest(&["p", "q"]), Some("same"), "the later in the list");
        assert_eq!(newest(&["q", "p"]), Some("same"));
        assert_eq!(newest(&["none"]), None);
    }

    #[test]
    fn a_stamp_is_never_given_twice() {
        let mut threads = Threads::default();
        let mut stamps = vec![threads.stamp(), Threads::default().stamp()];
        threads.push(thread("a", "A"));
        stamps.push(threads.stamp());
        assert!(threads.get("a").is_some());
        assert_eq!(threads.stamp(), stamps[2], "reading changes nothing");
        for thread in &mut threads {
            Arc::make_mut(thread).title = "B".into();
        }
        stamps.push(threads.stamp());
        stamps.sort_unstable();
        stamps.dedup();
        assert_eq!(stamps.len(), 4);
    }
}
