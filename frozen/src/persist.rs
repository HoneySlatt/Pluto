//! The desktop client's own files (its settings, and beside them the drafts, the stash, the
//! threads' visits, the window's size, the interface's state), written off the interface's
//! thread and durably
//! ([`pluto_core::durable::write`]).
//!
//! One thread writes them in the order given. Each file waits at most once: a newer content
//! replaces the one still waiting, so the queue never holds more than one entry a file. A write
//! that fails waits in [`Writer::take_failures`] for the interface to show it; at the end
//! ([`Writer::finish`]) what still waits is written before the app goes.
//!
//! They are read through [`read_json`], which sets a file that does not parse aside, so that the
//! next write never replaces the owner's data with nothing kept.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// One of the client's files as JSON: None when it is missing, unreadable or does not parse. A
/// file that is there but does not parse is first renamed beside itself, as
/// `<name>.unreadable-<seconds since 1970>`, since the next write would replace it.
pub(crate) fn read_json(path: &Path) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text) {
        Ok(value) => Some(value),
        Err(_) => {
            if !text.trim().is_empty() {
                set_aside(path);
            }
            None
        }
    }
}

/// Renames `path` beside itself; a failure leaves it where it is, to be replaced.
fn set_aside(path: &Path) {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".unreadable-{seconds}"));
    let _ = std::fs::rename(path, aside);
}

/// Which of the client's files a write is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum File {
    Settings,
    Drafts,
    Stash,
    Visits,
    Window,
    InterfaceState,
}

impl File {
    /// What the file holds, as a toast names it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            File::Settings => "Settings",
            File::Drafts => "Drafts",
            File::Stash => "The stash",
            File::Visits => "Thread visits",
            File::Window => "The window's size",
            File::InterfaceState => "The layout",
        }
    }
}

/// A write that failed, and why.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) file: File,
    pub(crate) error: String,
}

#[derive(Default)]
struct Queue {
    waiting: Vec<(File, PathBuf, String)>,
    /// A write is under way: the queue is not idle until it ends.
    writing: bool,
    closing: bool,
    failures: Vec<Failure>,
}

struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub(crate) struct Writer {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Writer {
    /// Starts the writing thread, which sleeps until a write comes; `failed` asks the
    /// interface to redraw when one fails.
    pub(crate) fn new(failed: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::default(),
            changed: Condvar::new(),
        });
        let thread = std::thread::Builder::new()
            .name("pluto-files".into())
            .spawn({
                let shared = shared.clone();
                move || write_until_closed(&shared, &failed)
            })
            .ok();
        Self { shared, thread }
    }

    /// Queues `text` for `path`, replacing what still waits for the same file.
    pub(crate) fn write(&self, file: File, path: PathBuf, text: String) {
        let mut queue = self.shared.lock();
        queue.waiting.retain(|(waiting, ..)| *waiting != file);
        queue.waiting.push((file, path, text));
        self.shared.changed.notify_all();
    }

    /// The writes that failed since the last call.
    pub(crate) fn take_failures(&self) -> Vec<Failure> {
        std::mem::take(&mut self.shared.lock().failures)
    }

    /// Blocks until nothing waits and nothing is being written.
    #[cfg(test)]
    pub(crate) fn wait_idle(&self) {
        let mut queue = self.shared.lock();
        while !queue.waiting.is_empty() || queue.writing {
            queue = self
                .shared
                .changed
                .wait(queue)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    /// Writes what still waits, then stops the thread; the failures left are returned, for
    /// the app to report as it goes.
    pub(crate) fn finish(&mut self) -> Vec<Failure> {
        self.shared.lock().closing = true;
        self.shared.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.take_failures()
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        for failure in self.finish() {
            eprintln!(
                "pluto: {} could not be saved: {}",
                failure.file.label(),
                failure.error
            );
        }
    }
}

fn write_until_closed(shared: &Shared, failed: &dyn Fn()) {
    let mut queue = shared.lock();
    loop {
        if queue.waiting.is_empty() {
            if queue.closing {
                return;
            }
            queue = shared
                .changed
                .wait(queue)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            continue;
        }
        let (file, path, text) = queue.waiting.remove(0);
        queue.writing = true;
        drop(queue);
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| pluto_core::durable::write(&path, text.as_bytes()));
        queue = shared.lock();
        queue.writing = false;
        if let Err(error) = written {
            queue.failures.push(Failure {
                file,
                error: error.to_string(),
            });
            failed();
        }
        shared.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> PathBuf {
        let folder = std::env::temp_dir().join(format!("pluto-persist-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_newest_content_of_each_file_lands() {
        let folder = folder();
        let writer = Writer::new(|| {});
        for n in 0..50 {
            writer.write(
                File::Drafts,
                folder.join("drafts.json"),
                format!("drafts {n}"),
            );
            writer.write(
                File::Visits,
                folder.join("visited.json"),
                format!("visits {n}"),
            );
        }
        writer.wait_idle();
        assert_eq!(
            std::fs::read_to_string(folder.join("drafts.json")).unwrap(),
            "drafts 49"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("visited.json")).unwrap(),
            "visits 49"
        );
        assert!(writer.take_failures().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn failures_wait_to_be_shown_and_finish_writes_what_waits() {
        let folder = folder();
        std::fs::write(folder.join("not-a-folder"), "").unwrap();
        let mut writer = Writer::new(|| {});
        writer.write(
            File::Window,
            folder.join("not-a-folder/window.json"),
            "{}".into(),
        );
        writer.write(File::Drafts, folder.join("drafts.json"), "kept".into());
        let failures = writer.finish();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].file, File::Window);
        assert_eq!(
            std::fs::read_to_string(folder.join("drafts.json")).unwrap(),
            "kept"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// The copies a file that did not parse left beside it.
    fn set_aside(folder: &std::path::Path, name: &str) -> Vec<String> {
        std::fs::read_dir(folder)
            .unwrap()
            .filter_map(|entry| {
                let path = entry.unwrap().path();
                let file = path.file_name()?.to_str()?;
                file.starts_with(&format!("{name}.unreadable-"))
                    .then(|| std::fs::read_to_string(&path).unwrap())
            })
            .collect()
    }

    /// A drafts or stash file that does not parse is kept beside, before a write replaces it.
    #[test]
    fn an_unreadable_file_is_set_aside_before_it_is_replaced() {
        let folder = folder();
        let settings = folder.join("settings.json");
        std::fs::write(folder.join("drafts.json"), "{\"drafts\": {\"a\": cut here").unwrap();
        std::fs::write(folder.join("stash.json"), "not json").unwrap();
        let _ = crate::ui::drafts::saved(Some(&settings));
        let _ = crate::ui::stash::load(Some(&settings));
        assert_eq!(
            set_aside(&folder, "drafts.json"),
            ["{\"drafts\": {\"a\": cut here"]
        );
        assert_eq!(set_aside(&folder, "stash.json"), ["not json"]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
