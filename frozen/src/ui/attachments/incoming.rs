//! What a composer waits for: the files it was given, read off the interface's thread one after the
//! other, and what was read. A disk that no longer answers never ends a read: its file shows, and
//! holds the message, until it is taken back. The thread that reads it stays behind, and only so many
//! may.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui;

use super::{Attached, MAX_ATTACHMENTS, read_attachment};

/// Threads that read files at once for one window: one a composer, and those that a disk keeps.
const MAX_READERS: usize = 16;

/// The attachments that a composer waits for. Whoever reads something that is not a file, or chooses
/// files, holds the queue until it is done: they are for the composer it was open on.
pub(crate) type Incoming = Arc<Mutex<Queue>>;

#[derive(Default)]
pub(crate) struct Queue {
    /// What was read, or why it was refused.
    read: Vec<Result<Attached, String>>,
    files: Arc<Mutex<Files>>,
    /// Those of answers that are no more, whose files are this composer's.
    joined: Vec<Incoming>,
}

impl Queue {
    pub(crate) fn push(&mut self, read: Result<Attached, String>) {
        self.read.push(read);
    }
}

#[derive(Default)]
struct Files {
    /// In the order they were given.
    list: Vec<File>,
    /// Whether a thread goes through them.
    has_reader: bool,
}

struct File {
    id: String,
    name: String,
    path: PathBuf,
    state: State,
}

enum State {
    Waits,
    BeingRead,
    Read(Box<Result<Attached, String>>),
}

impl Files {
    /// Keeps what a reader has `read`, and gives it the next file. None ends the reader.
    fn next(
        &mut self,
        read: Option<(String, Result<Attached, String>)>,
    ) -> Option<(String, String, PathBuf)> {
        if let Some((id, read)) = read {
            // Taken back meanwhile, its file is nobody's, and another thread reads the next ones.
            let file = self.list.iter_mut().find(|file| file.id == id)?;
            file.state = State::Read(Box::new(read));
        }
        let next = self.waiting().next().map(|file| {
            file.state = State::BeingRead;
            (file.id.clone(), file.name.clone(), file.path.clone())
        });
        self.has_reader = next.is_some();
        next
    }

    fn waiting(&mut self) -> impl Iterator<Item = &mut File> {
        let files = self.list.iter_mut();
        files.filter(|file| matches!(file.state, State::Waits))
    }
}

/// Whether something was read, still is, or is being chosen: who only may bring something holds the
/// queue weakly.
pub(crate) fn expected(incoming: &Incoming) -> bool {
    Arc::weak_count(incoming) > 0
        || reading(incoming)
        || incoming
            .lock()
            .is_ok_and(|queue| queue.joined.iter().any(expected))
}

/// Whether something was read, or still is: a message would leave without it.
pub(super) fn reading(incoming: &Incoming) -> bool {
    Arc::strong_count(incoming) > 1
        || !files_being_read(incoming).is_empty()
        || incoming
            .lock()
            .is_ok_and(|queue| !queue.read.is_empty() || queue.joined.iter().any(reading))
}

/// What is read for `other` is from now on for the composer of `incoming`.
pub(crate) fn join(incoming: &Incoming, other: Incoming) {
    if let Ok(mut queue) = incoming.lock() {
        queue.joined.push(other);
    }
}

/// How many queues it still follows.
#[cfg(test)]
pub(crate) fn joined(incoming: &Incoming) -> usize {
    incoming.lock().expect("a queue").joined.len()
}

pub(crate) fn read_so_far(incoming: &Incoming) -> Vec<Result<Attached, String>> {
    let Ok(mut queue) = incoming.lock() else {
        return Vec::new();
    };
    let mut read = std::mem::take(&mut queue.read);
    if let Ok(mut files) = queue.files.lock() {
        let done = files
            .list
            .extract_if(.., |file| matches!(file.state, State::Read(_)));
        read.extend(done.filter_map(|file| match file.state {
            State::Read(read) => Some(*read),
            _ => None,
        }));
    }
    queue.joined.retain(|other| {
        // Asked first: what is read in between is taken the next time.
        let more = expected(other);
        read.extend(read_so_far(other));
        more
    });
    read
}

/// The files that the composer still waits for: what takes each back, and its name.
pub(crate) fn files_being_read(incoming: &Incoming) -> Vec<(String, String)> {
    let Ok(queue) = incoming.lock() else {
        return Vec::new();
    };
    let Ok(files) = queue.files.lock() else {
        return Vec::new();
    };
    let files = files.list.iter();
    let own = files.map(|file| (file.id.clone(), file.name.clone()));
    own.chain(queue.joined.iter().flat_map(files_being_read))
        .collect()
}

/// Reads files for the composer.
pub(super) fn add_files(incoming: &Incoming, ctx: &egui::Context, paths: Vec<PathBuf>) {
    let Ok(mut queue) = incoming.lock() else {
        return;
    };
    let files = queue.files.clone();
    if let Ok(mut files) = files.lock() {
        let room = MAX_ATTACHMENTS.saturating_sub(files.list.len());
        if paths.len() > room {
            queue.push(Err(super::too_many()));
        }
        files.list.extend(paths.into_iter().take(room).map(|path| {
            let name = path.file_name().map(|name| name.to_string_lossy());
            File {
                id: uuid::Uuid::new_v4().to_string(),
                name: name.map_or_else(|| "file".into(), String::from),
                path,
                state: State::Waits,
            }
        }));
    }
    drop(queue);
    read_on(&files, ctx);
}

/// The composer no longer waits for the file `id`. A read cannot be stopped: its thread ends with it.
pub(crate) fn take_back(incoming: &Incoming, ctx: &egui::Context, id: &str) {
    let Ok(queue) = incoming.lock() else {
        return;
    };
    for other in &queue.joined {
        take_back(other, ctx, id);
    }
    let files = queue.files.clone();
    drop(queue);
    if let Ok(mut files) = files.lock() {
        let at = files.list.iter().position(|file| file.id == id);
        if let Some(at) = at
            && matches!(files.list.remove(at).state, State::BeingRead)
        {
            files.has_reader = false;
        }
    }
    read_on(&files, ctx);
}

/// Has a thread read the files that wait, unless one does.
fn read_on(files: &Arc<Mutex<Files>>, ctx: &egui::Context) {
    let place = {
        let Ok(mut files) = files.lock() else {
            return;
        };
        if files.has_reader || files.waiting().next().is_none() {
            return;
        }
        let Some(place) = place(ctx) else {
            for file in files.waiting() {
                file.state = State::Read(Box::new(Err(format!(
                    "'{}' was not read: too many files wait for a disk that does not answer.",
                    file.name
                ))));
            }
            ctx.request_repaint();
            return;
        };
        files.has_reader = true;
        place
    };
    // A composer that is emptied for good ends its reader after the file it is at.
    let files = Arc::downgrade(files);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _place = place;
        let mut read = None;
        loop {
            let next = files
                .upgrade()
                .and_then(|files| files.lock().ok()?.next(read.take()));
            ctx.request_repaint();
            let Some((id, name, path)) = next else {
                return;
            };
            read = Some((id, read_attachment(&name, &path)));
        }
    });
}

/// What a reader holds until it ends, so that they are counted. None while there are `MAX_READERS`.
fn place(ctx: &egui::Context) -> Option<Arc<()>> {
    ctx.data_mut(|data| {
        let places = data.get_temp_mut_or_default::<Arc<()>>(egui::Id::new("file-readers"));
        // The window holds the first one.
        (Arc::strong_count(places) <= MAX_READERS).then(|| places.clone())
    })
}
