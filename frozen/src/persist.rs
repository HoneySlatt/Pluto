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
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// One of the client's files as JSON: None when it is missing, unreadable or does not parse. A
/// file that is there but does not parse is first renamed beside itself, as
/// `<name>.unreadable-<seconds since 1970>`, since the next write would replace it.
pub(crate) fn read_json(path: &Path) -> Option<serde_json::Value> {
    // Bytes: a file that holds no text does not parse either.
    let bytes = std::fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(value) => Some(value),
        Err(_) => {
            if !bytes.trim_ascii().is_empty() {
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

/// How a write ended: on the disk, or why it is not.
pub(crate) type Ended = Result<(), String>;

/// A write that waits, and whom its end is told to.
struct Write {
    file: File,
    path: PathBuf,
    text: String,
    told: Vec<Sender<Ended>>,
}

#[derive(Default)]
struct Queue {
    waiting: Vec<Write>,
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
    /// Starts the writing thread, which sleeps until a write comes; `news` asks the
    /// interface to redraw when one fails, or ends and is waited for.
    pub(crate) fn new(news: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::default(),
            changed: Condvar::new(),
        });
        let thread = std::thread::Builder::new()
            .name("pluto-files".into())
            .spawn({
                let shared = shared.clone();
                move || write_until_closed(&shared, &news)
            })
            .ok();
        Self { shared, thread }
    }

    /// Queues `text` for `path`, replacing what still waits for the same file.
    pub(crate) fn write(&self, file: File, path: PathBuf, text: String) {
        self.queue(file, path, text, Vec::new());
    }

    /// The same, for what may only happen once `text` is on the disk, by itself or within a newer
    /// content of the file: its end is received from what comes back.
    pub(crate) fn write_told(&self, file: File, path: PathBuf, text: String) -> Receiver<Ended> {
        let (tell, told) = channel();
        if self.thread.is_none() {
            // Nobody would ever answer.
            let _ = tell.send(Err("The thread that writes the files did not start.".into()));
        }
        self.queue(file, path, text, vec![tell]);
        told
    }

    fn queue(&self, file: File, path: PathBuf, text: String, mut told: Vec<Sender<Ended>>) {
        let mut queue = self.shared.lock();
        if let Some(older) = queue.waiting.iter().position(|write| write.file == file) {
            told.extend(queue.waiting.remove(older).told);
        }
        queue.waiting.push(Write {
            file,
            path,
            text,
            told,
        });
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

fn write_until_closed(shared: &Shared, news: &dyn Fn()) {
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
        let Write {
            file,
            path,
            text,
            told,
        } = queue.waiting.remove(0);
        queue.writing = true;
        drop(queue);
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| pluto_core::durable::write(&path, text.as_bytes()))
            .map_err(|error| error.to_string());
        let is_news = written.is_err() || !told.is_empty();
        for tell in told {
            // Nobody waits for it any more, perhaps.
            let _ = tell.send(written.clone());
        }
        queue = shared.lock();
        queue.writing = false;
        if let Err(error) = written {
            queue.failures.push(Failure { file, error });
        }
        shared.changed.notify_all();
        if is_news {
            // Not under the lock: the interface takes it in each of its frames.
            drop(queue);
            news();
            queue = shared.lock();
        }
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

    /// What must not happen before a write is on the disk waits for its end, which a newer content
    /// of the file brings too.
    #[test]
    fn the_end_of_a_write_is_told_to_who_waits_for_it() {
        let folder = folder();
        let path = folder.join("ui-state.json");
        std::fs::write(folder.join("not-a-folder"), "").unwrap();
        let (news, heard) = channel();
        let (go, gate) = channel::<()>();
        let writer = Writer::new(move || {
            let _ = news.send(());
            let _ = gate.recv();
        });
        // Its thread is held, telling that this one failed.
        let lost = folder.join("not-a-folder/window.json");
        let lost = writer.write_told(File::Window, lost, "{}".into());
        heard.recv().unwrap();
        assert!(lost.recv().unwrap().is_err());
        let told = writer.write_told(File::InterfaceState, path.clone(), "first".into());
        writer.write(File::InterfaceState, path.clone(), "second".into());
        assert!(told.try_recv().is_err() && !path.exists());
        drop(go);
        assert_eq!(told.recv().unwrap(), Ok(()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        writer.wait_idle();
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

    /// Nor is one that holds no text at all: a crash can leave a file of zeros, or half a
    /// character.
    #[test]
    fn a_file_of_no_text_is_set_aside_too() {
        let folder = folder();
        let settings = folder.join("settings.json");
        let cut = b"{\"drafts\": {\"a\": \"caf\xc3";
        std::fs::write(folder.join("drafts.json"), cut).unwrap();
        let _ = crate::ui::drafts::saved(Some(&settings));
        let names = std::fs::read_dir(&folder).unwrap();
        let kept: Vec<Vec<u8>> = names
            .map(|entry| std::fs::read(entry.unwrap().path()).unwrap())
            .collect();
        assert_eq!(kept, [cut]);
        assert!(
            !folder.join("drafts.json").exists(),
            "it is still in the way"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
