//! What a pull request changes: its diff, or that of one of its commits, which the server gives a
//! page at a time over HTTP (`pullRequests.diff` of `EnvironmentHttpApi`, `PullRequestCodeTab.tsx`).
//!
//! A `Shelf` says what to ask for and keeps what came. It asks nothing itself: whoever has it sends
//! an `Order` away from the interface's thread and reads the answer there with `Page::read_within`,
//! which does all that takes long. An answer is taken by the number of its order: one that comes when
//! nobody waits for it any more changes nothing.
//!
//! What is kept is bounded: `ONE` bytes, `FILES` files and `PAGES` pages for a pull request (or one
//! commit of it), `ALL` bytes for all of them. Past the first no more pages are read, and the page
//! says so; past the second the one that was seen the longest ago is dropped, and read again when it
//! shows. What was on its way when the room went is counted as it comes.
//!
//! The files that are kept are of the commit that the reader had read when they were asked for
//! (`Changes::came_for`). They stay on the page while those of later commits come, and when these
//! cannot be read; nothing else is asked for them then (`Changes::behind`).

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::kinds::is_for_tests;
use super::{Failure, Reference, refusal_words};
use crate::diff::{self, Effort, FileDiff, Rows};
use crate::forge::{filled, one_line};
use crate::http::Patience;

/// Where the server answers, and how long it may take: it gives its tools 60 s.
pub const PATH: &str = "/api/pull-requests/diff";
pub const PATIENCE: Patience = Patience {
    time: Duration::from_secs(75),
    bytes: 32 << 20,
};

/// What one pull request may take: bytes, files, and pages, which hold 30 files on the forge that
/// gives the fewest (GitLab).
pub const ONE: usize = 48 << 20;
pub const FILES: usize = 5_000;
const PAGES: usize = 200;
/// What all of them may take, and how many they are. The one that shows always has its room.
const ALL: usize = 96 << 20;
const KEPT: usize = 8;
const _: () = assert!(ONE <= ALL);
/// How many files are read on their own at once: each is a request, then a processor's work.
const ALONE: usize = 4;
/// What a file takes beside its paths and its lines, what a hunk or a block of it does, and what a
/// line takes beside its text.
const FILE: usize = 512;
const BLOCK: usize = 150;
const LINE: usize = 96;
/// A longer line is cut: it would be laid out whole to be drawn.
const LONGEST: usize = 2_000;
/// The most lines that are shown of a patch that is not understood.
const RAW: usize = 5_000;
/// Read longer ago, it is read again when the reader comes back to it.
const OLD: Duration = Duration::from_secs(60);

/// What changes are read of: a pull request, whole or one commit of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Of {
    pub reference: Reference,
    pub commit: Option<String>,
}

/// A request to send, and the number that its answer is given back with.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub serial: u64,
    pub payload: Value,
    /// How many bytes and files its answer may take.
    pub room: (usize, usize),
}

/// A file's diff, and where its rows are.
#[derive(Debug)]
pub struct Shown {
    pub file: FileDiff,
    /// How long all its lines are, which tells how high they are once they wrap, near enough.
    pub bytes: usize,
    stacked: Rows,
    split: Rows,
}

impl Shown {
    fn of(file: FileDiff) -> Self {
        let lines = file.hunks.iter().flat_map(|hunk| hunk.lines());
        Self {
            bytes: lines.map(|line| line.text.len()).sum(),
            stacked: Rows::of(&file, false),
            split: Rows::of(&file, true),
            file,
        }
    }

    pub fn rows(&self, split: bool) -> &Rows {
        if split { &self.split } else { &self.stacked }
    }
}

/// A file that a pull request changes.
#[derive(Debug)]
pub struct ChangedFile {
    /// What it is known by on the page: its path, and which one it is when it comes twice.
    pub key: String,
    /// Its path for one line. That of `whole` is what the server knows it by.
    pub name: String,
    pub whole: Shown,
    /// Without the changes of whitespace, when it has some.
    quiet: Option<Shown>,
    pub additions: u64,
    pub deletions: u64,
    /// The host has changes of it that it did not send.
    pub withheld: bool,
    /// It has too many of them to be kept here.
    pub too_large: bool,
    pub for_tests: bool,
    /// The git object that it becomes.
    pub revision: Option<String>,
    weight: usize,
}

impl ChangedFile {
    pub fn path(&self) -> &str {
        &self.whole.file.path
    }

    /// What is drawn of it, with or without the changes of whitespace.
    pub fn shown(&self, whitespace: bool) -> &Shown {
        let quiet = self.quiet.as_ref().filter(|_| !whitespace);
        quiet.unwrap_or(&self.whole)
    }

    /// It without its lines: its name, and how many it changes.
    fn bare(self) -> Self {
        let file = FileDiff {
            hunks: Vec::new(),
            ..self.whole.file
        };
        Self {
            weight: weight(&file),
            whole: Shown::of(file),
            quiet: None,
            withheld: true,
            too_large: true,
            ..self
        }
    }

    /// It as far as there is room `left`, which it takes: without its lines when they do not fit,
    /// and `None` when nothing of it does.
    fn fitting(self, left: &mut usize) -> Option<Self> {
        let file = match self.weight <= *left {
            true => self,
            false => self.bare(),
        };
        *left = left.checked_sub(file.weight)?;
        Some(file)
    }
}

/// A page of changes as it was read.
#[derive(Debug, Default)]
pub struct Page {
    files: Vec<ChangedFile>,
    next: Option<String>,
    truncated: bool,
    readable: bool,
    /// There was more in it than there was room for.
    cut: bool,
    raw: Vec<String>,
    /// Of all that the server said.
    hash: u64,
}

impl Page {
    #[cfg(test)]
    pub fn read(status: u16, body: &[u8], room: (usize, usize)) -> Result<Self, Failure> {
        Self::read_within(status, body, room, &mut Effort::default())
    }

    /// The answer to an order, read with no more than an `effort`; a failure that nobody waits for
    /// once it is given up. It takes its time: not for the interface's thread.
    pub fn read_within(
        status: u16,
        body: &[u8],
        (bytes, files): (usize, usize),
        effort: &mut Effort,
    ) -> Result<Self, Failure> {
        let text = match std::str::from_utf8(body) {
            Err(_) if status == 200 => return Err(unreadable()),
            text => text.unwrap_or_default(),
        };
        let answer = crate::protocol::read_json(text).unwrap_or_default();
        let Some(patch) = answer["patch"].as_str().filter(|_| status == 200) else {
            return Err(refusal(status, &answer));
        };
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let omitted = answer["omittedFileStats"].as_array();
        let omitted: HashMap<&str, (u64, u64)> = omitted
            .into_iter()
            .flatten()
            .filter_map(|file| {
                // JavaScript has no other numbers than these.
                let count = |key: &str| file[key].as_f64().unwrap_or_default().max(0.0) as u64;
                Some((
                    file["path"].as_str()?,
                    (count("additions"), count("deletions")),
                ))
            })
            .collect();
        let given_up = || Failure::Other("Nobody waits for this page any more.".to_owned());
        let fitting = fitting(patch, bytes, files);
        let revisions = diff::revisions(&fitting.patch);
        let parsed = diff::parse_within(&fitting.patch, effort).ok_or_else(given_up)?;
        let (mut left, mut cut) = (bytes, fitting.cut);
        let mut read = Vec::with_capacity(revisions.len());
        for (at, mut file) in parsed.into_iter().enumerate() {
            diff::shorten(&mut file, LONGEST);
            let too_large = fitting.bare.contains_key(&at);
            let empty = file.hunks.is_empty();
            let withheld = omitted.get(file.path.as_str()).filter(|_| empty);
            let withheld = withheld.or(fitting.bare.get(&at));
            let (additions, deletions) = match withheld {
                Some(counts) => *counts,
                None => (file.additions.into(), file.deletions.into()),
            };
            let file = ChangedFile {
                key: file.path.clone(),
                name: one_line(&file.path),
                additions,
                deletions,
                withheld: withheld.is_some(),
                too_large,
                for_tests: is_for_tests(&file.path),
                revision: revisions.get(at).cloned().flatten(),
                weight: weight(&file),
                whole: Shown::of(file),
                quiet: None,
            };
            // What was counted before it was taken apart is near enough, and this is what it takes.
            let Some(mut file) = file.fitting(&mut left) else {
                cut = true;
                break;
            };
            let quiet = diff::without_whitespace_within(&file.whole.file, effort);
            let own = quiet.as_ref().map_or(0, weight);
            if let Some(rest) = left.checked_sub(own) {
                left = rest;
                file.weight += own;
                file.quiet = quiet.map(Shown::of);
            }
            if effort.given_up() {
                return Err(given_up());
            }
            read.push(file);
        }
        let mut raw = Vec::new();
        if read.is_empty() && !patch.trim().is_empty() {
            for line in patch.lines().take(RAW) {
                let line: String = line.chars().take(LONGEST).collect();
                let Some(rest) = left.checked_sub(raw_weight(&line)) else {
                    cut = true;
                    break;
                };
                left = rest;
                raw.push(line);
            }
        }
        Ok(Self {
            files: read,
            next: filled(&answer["nextCursor"]),
            truncated: answer["truncated"].as_bool().unwrap_or_default(),
            readable: answer["withheldFilesReadable"]
                .as_bool()
                .unwrap_or_default(),
            cut,
            raw,
            hash: hasher.finish(),
        })
    }

    #[cfg(test)]
    fn weight(&self) -> usize {
        self.files.iter().map(|file| file.weight).sum()
    }
}

/// What `file` takes in memory, near enough.
fn weight(file: &FileDiff) -> usize {
    let lines = file.hunks.iter().flat_map(|hunk| hunk.lines());
    let lines = lines.map(|line| LINE + line.text.len() + 16 * line.emphasis.len());
    let blocks: usize = file.hunks.iter().map(|hunk| 1 + hunk.blocks.len()).sum();
    let paths = 3 * file.path.len() + file.old_path.as_ref().map_or(0, String::len);
    FILE + paths + BLOCK * blocks + lines.sum::<usize>()
}

fn raw_weight(line: &str) -> usize {
    line.len() + 24
}

/// What the hunks of a patch will take once they are taken apart (`weight`), near enough: their
/// lines are not paired yet.
fn weight_of_hunks(hunks: &str) -> usize {
    let mut last = None;
    let mut sum = 0;
    for line in hunks.lines() {
        let sign = line.bytes().next().unwrap_or(b' ');
        if sign == b'@' {
            sum += BLOCK;
            last = None;
            continue;
        }
        if !matches!(sign, b' ' | b'+' | b'-') {
            continue;
        }
        let goes_on = last == Some(sign) || (last, sign) == (Some(b'-'), b'+');
        sum += if goes_on { 0 } else { BLOCK };
        // A longer line is cut.
        sum += LINE + line.len().min(4 * LONGEST);
        last = Some(sign);
    }
    sum
}

fn unreadable() -> Failure {
    Failure::Other("The server's answer could not be read.".to_owned())
}

/// Why the server gave no page.
fn refusal(status: u16, answer: &Value) -> Failure {
    let words = refusal_words(answer)
        .or_else(|| filled(&answer["detail"]))
        .or_else(|| filled(&answer["message"]));
    match (status, words) {
        (200, _) if !answer.is_null() => unreadable(),
        // Its page for browsers, for whatever address it does not know.
        (200, _) | (404 | 405, None) => Failure::OldServer,
        (401 | 403, _) => Failure::Other("This connection may not read it.".to_owned()),
        (_, Some(words)) => Failure::of(&words),
        (status, None) => Failure::Other(format!("The server answered {status}.")),
    }
}

/// What of a patch there is room for.
struct Fitting {
    patch: String,
    /// The places of the files that only their header is left of, and the lines that they add and
    /// remove.
    bare: HashMap<usize, (u64, u64)>,
    cut: bool,
}

/// Cuts a patch to what may be kept of it, before it is taken apart: a file that is too large on
/// its own keeps its header, and the files after the last one that fits go.
fn fitting(patch: &str, mut bytes: usize, files: usize) -> Fitting {
    let mut fitting = Fitting {
        patch: String::new(),
        bare: HashMap::new(),
        cut: false,
    };
    let mut rest = patch;
    let mut count = 0;
    while !rest.is_empty() {
        // Within a hunk every line starts with a sign: this one starts a file.
        let end = rest.find("\ndiff --git ").map(|at| at + 1);
        let (section, after) = rest.split_at(end.unwrap_or(rest.len()));
        rest = after;
        if !section.starts_with("diff --git ") {
            // The words before the first file.
            continue;
        }
        let head = section.find("\n@@").map_or(section.len(), |at| at + 1);
        let size = FILE + head + weight_of_hunks(&section[head..]);
        if count == files || bytes == 0 {
            fitting.cut = true;
            break;
        }
        if size <= bytes {
            fitting.patch += section;
            bytes -= size;
        } else {
            // A header is a few lines of paths: whatever this is, it is not one.
            if head > 64 << 10 {
                fitting.cut = true;
                break;
            }
            fitting.patch += &section[..head];
            let signed = |sign: char| {
                let lines = section[head..].lines();
                lines.filter(|line| line.starts_with(sign)).count() as u64
            };
            fitting.bare.insert(count, (signed('+'), signed('-')));
            bytes = bytes.saturating_sub(FILE + head);
        }
        count += 1;
    }
    fitting
}

/// A file that the host withheld, asked for on its own.
#[derive(Debug)]
pub enum Alone {
    /// Others are read before it.
    Queued(u64),
    Waiting(u64),
    /// There is no text to show of it.
    Empty,
    TooLarge,
    Failed(Failure),
    Read(Arc<ChangedFile>),
}

/// What a page is waited for.
#[derive(Clone, Debug, PartialEq)]
enum Want {
    First,
    Next,
}

/// What is kept of a page beside its files.
#[derive(Debug)]
struct Slice {
    hash: u64,
    truncated: bool,
}

/// What is known of the changes of a pull request.
#[derive(Debug)]
pub struct Changes {
    of: Of,
    pub files: Vec<Arc<ChangedFile>>,
    slices: Vec<Slice>,
    next: Option<String>,
    /// The host reads on its own a file that it withheld.
    pub readable: bool,
    /// The most there is room for was read: the rest is on the host.
    pub full: bool,
    /// The last page brought nothing, though it said that another one follows it.
    pub stopped: bool,
    /// A patch that is not understood, by its lines.
    pub raw: Vec<String>,
    /// Why the first page could not be read, or the last one after it.
    pub failure: Option<Failure>,
    pub more_failed: Option<Failure>,
    waiting: Option<(u64, Want)>,
    alone: HashMap<String, Alone>,
    /// When the first page was read, and the commit that the reader had read then.
    at: Option<Instant>,
    head: Option<String>,
    /// The commit that they had read when the files that are kept came.
    came_for: Option<String>,
    /// Another one each time that its files changed, which no other changes have.
    pub version: u64,
}

impl Changes {
    fn new(of: Of) -> Self {
        Self {
            of,
            files: Vec::new(),
            slices: Vec::new(),
            next: None,
            readable: false,
            full: false,
            stopped: false,
            raw: Vec::new(),
            failure: None,
            more_failed: None,
            waiting: None,
            alone: HashMap::new(),
            at: None,
            head: None,
            came_for: None,
            version: 0,
        }
    }

    pub fn read(&self) -> bool {
        self.at.is_some()
    }

    /// The commit that the reader had read when these were last asked for.
    pub fn head(&self) -> Option<&str> {
        self.head.as_deref()
    }

    /// The commit that the files that are kept are of.
    pub fn came_for(&self) -> Option<&str> {
        self.came_for.as_deref()
    }

    /// The files that are kept are not of the commits that the reader went on to: those of these are
    /// on their way, or could not be read.
    pub fn behind(&self) -> bool {
        self.read() && self.came_for != self.head
    }

    /// There is another page to ask for, and nothing says not to.
    pub fn more(&self) -> bool {
        self.next.is_some() && !self.full && !self.stopped && !self.behind()
    }

    pub fn loading(&self) -> bool {
        self.waiting.is_some()
    }

    fn awaits(&self, serial: u64) -> bool {
        let page = self.waiting.as_ref().is_some_and(|(of, _)| *of == serial);
        let own = |alone: &Alone| matches!(alone, Alone::Waiting(of) if *of == serial);
        page || self.alone.values().any(own)
    }

    pub fn loading_more(&self) -> bool {
        matches!(self.waiting, Some((_, Want::Next)))
    }

    /// The host left something out: a binary file, or a change too large for it.
    pub fn truncated(&self) -> bool {
        !self.raw.is_empty() || self.slices.iter().any(|slice| slice.truncated)
    }

    /// What became of a withheld file that was asked for on its own.
    pub fn alone(&self, path: &str) -> Option<&Alone> {
        self.alone.get(path)
    }

    /// The file that is shown for `file`: itself, or what came when it was asked for on its own.
    pub fn in_full<'a>(&'a self, file: &'a Arc<ChangedFile>) -> &'a Arc<ChangedFile> {
        match self.alone(file.path()).filter(|_| file.withheld) {
            Some(Alone::Read(whole)) => whole,
            _ => file,
        }
    }

    /// What it takes in memory.
    pub fn weight(&self) -> usize {
        let files: usize = self.files.iter().map(|file| file.weight).sum();
        let alone = self.alone.values().map(|alone| match alone {
            Alone::Read(file) => file.weight,
            _ => 0,
        });
        let raw = self.raw.iter().map(|line| raw_weight(line));
        files + alone.sum::<usize>() + raw.sum::<usize>()
    }

    fn room(&self) -> (usize, usize) {
        let files = FILES.saturating_sub(self.files.len());
        (ONE.saturating_sub(self.weight()), files)
    }

    fn order(&self, serial: u64, more: Option<(&str, &str)>, room: (usize, usize)) -> Order {
        let mut payload = self.of.reference.payload();
        if let Some(commit) = &self.of.commit {
            payload["commit"] = json!(commit);
        }
        if let Some((key, value)) = more {
            payload[key] = json!(value);
        }
        Order {
            serial,
            payload,
            room,
        }
    }

    fn take(&mut self, page: Page, first: bool, serial: u64, now: Instant) {
        if first {
            self.failure = None;
            self.at = Some(now);
            // The same page again: those after it are still what follows, unless other commits may
            // have changed them.
            let same = |slice: &Slice| slice.hash == page.hash;
            let alone = self.slices.len() == 1 && self.alone.is_empty();
            let came_for = std::mem::replace(&mut self.came_for, self.head.clone());
            let moved = came_for != self.head;
            if self.slices.first().is_some_and(same) && (alone || !moved) {
                if moved {
                    // The files are the same, but not the lines that a comment may be on.
                    self.version = serial;
                    self.more_failed = None;
                }
                return;
            }
            self.files.clear();
            self.slices.clear();
            self.alone.clear();
            self.readable = page.readable;
            self.raw = Vec::new();
        }
        self.more_failed = None;
        self.version = serial;
        // A path may come twice, and once more on another page.
        let mut times: HashMap<String, usize> = HashMap::new();
        for file in &self.files {
            *times.entry(file.path().to_owned()).or_default() += 1;
        }
        let nothing = page.files.is_empty() && page.raw.is_empty();
        // Other files may have come since it was asked for.
        let (mut left, _) = self.room();
        let mut cut = page.cut;
        for file in page.files {
            let Some(mut file) = file.fitting(&mut left) else {
                cut = true;
                break;
            };
            let times = times.entry(file.key.clone()).or_default();
            *times += 1;
            if *times > 1 {
                file.key += &format!("\0{times}");
            }
            self.files.push(Arc::new(file));
        }
        for line in page.raw {
            match left.checked_sub(raw_weight(&line)) {
                Some(rest) if self.raw.len() < RAW => {
                    left = rest;
                    self.raw.push(line);
                }
                _ => {
                    cut = true;
                    break;
                }
            }
        }
        self.slices.push(Slice {
            hash: page.hash,
            truncated: page.truncated,
        });
        // A page that leads to itself would never end.
        self.next = page
            .next
            .filter(|next| first || Some(next) != self.next.as_ref());
        let most = left == 0 || self.files.len() >= FILES || self.slices.len() >= PAGES;
        self.full = cut || self.next.is_some() && most;
        self.stopped = self.next.is_some() && nothing;
    }
}

/// The changes that were read, those that were seen last first.
#[derive(Debug, Default)]
pub struct Shelf {
    kept: Vec<Changes>,
    serial: u64,
}

impl Shelf {
    pub fn get(&self, of: &Of) -> Option<&Changes> {
        self.kept.iter().find(|changes| changes.of == *of)
    }

    fn at(&mut self, of: &Of) -> &mut Changes {
        let place = self.kept.iter().position(|changes| changes.of == *of);
        let changes = match place {
            Some(place) => self.kept.remove(place),
            None => Changes::new(of.clone()),
        };
        self.kept.truncate(KEPT - 1);
        self.kept.insert(0, changes);
        &mut self.kept[0]
    }

    /// What to ask for as `of` shows, `head` being the commit that its reader has read: its first
    /// page, when it was not read, when the reader asks for it `again`, when they went on to other
    /// commits, or when they just `came` and it is old.
    pub fn look(
        &mut self,
        of: &Of,
        head: Option<&str>,
        (came, again): (bool, bool),
        now: Instant,
    ) -> Option<Order> {
        let serial = self.serial + 1;
        let changes = self.at(of);
        // One commit stays what it is.
        let head = head.filter(|_| of.commit.is_none());
        let moved = changes.head.as_deref() != head;
        let never = changes.at.is_none() && changes.failure.is_none();
        let fresh = |at: Instant| now.saturating_duration_since(at) < OLD;
        let old = came && (changes.behind() || !changes.at.is_some_and(fresh));
        if !again && !moved && (changes.loading() || !never && !old) {
            return None;
        }
        if moved {
            // Nobody waits for what was asked of the last commits.
            let there = |alone: &Alone| !matches!(alone, Alone::Queued(_) | Alone::Waiting(_));
            changes.alone.retain(|_, alone| there(alone));
        }
        changes.head = head.map(str::to_owned);
        changes.failure = None;
        changes.waiting = Some((serial, Want::First));
        // What it says takes the place of all there is.
        let order = changes.order(serial, None, (ONE, FILES));
        self.serial = serial;
        Some(order)
    }

    /// The next page of `of`, when there is one and nothing else is on its way.
    pub fn more(&mut self, of: &Of) -> Option<Order> {
        let serial = self.serial + 1;
        let changes = self.at(of);
        let next = changes.next.clone()?;
        if !changes.more() || changes.loading() {
            return None;
        }
        changes.more_failed = None;
        changes.waiting = Some((serial, Want::Next));
        let order = changes.order(serial, Some(("cursor", &next)), changes.room());
        self.serial = serial;
        Some(order)
    }

    /// One file that the host withheld. Without an order it waits for its turn (`next_alone`), or
    /// there is no such file to ask for.
    pub fn alone(&mut self, of: &Of, path: &str) -> Option<Order> {
        let serial = self.serial + 1;
        let changes = self.at(of);
        let asked = matches!(
            changes.alone(path),
            Some(Alone::Queued(_) | Alone::Waiting(_) | Alone::Read(_))
        );
        if !changes.readable || changes.behind() || asked {
            return None;
        }
        changes.alone.insert(path.to_owned(), Alone::Queued(serial));
        self.serial = serial;
        self.next_alone()
    }

    /// The first of the files asked for on their own that wait for their turn, once it has come: to
    /// ask for each time that an answer came, or that nobody waits for one any more.
    pub fn next_alone(&mut self) -> Option<Order> {
        let own = self.kept.iter().flat_map(|changes| changes.alone.values());
        let reading = own.filter(|alone| matches!(alone, Alone::Waiting(_)));
        if reading.count() >= ALONE {
            return None;
        }
        let queued = self.kept.iter().enumerate().flat_map(|(place, changes)| {
            let alone = changes.alone.iter();
            alone.filter_map(move |(path, alone)| match alone {
                Alone::Queued(serial) => Some((*serial, place, path)),
                _ => None,
            })
        });
        let (serial, place, path) = queued.min()?;
        let path = path.clone();
        let changes = &mut self.kept[place];
        // What it finds taken when it comes is counted then.
        let (bytes, _) = changes.room();
        let order = changes.order(serial, Some(("path", &path)), (bytes, 1));
        changes.alone.insert(path, Alone::Waiting(serial));
        Some(order)
    }

    /// Whether the answer to the order of that `serial` is still of use.
    pub fn awaits(&self, serial: u64) -> bool {
        self.kept.iter().any(|changes| changes.awaits(serial))
    }

    /// The answer to the order of that `serial`; whether anybody waited for it.
    pub fn answer(&mut self, serial: u64, answer: Result<Page, Failure>, now: Instant) -> bool {
        let mut kept = self.kept.iter_mut();
        let Some(changes) = kept.find(|changes| changes.awaits(serial)) else {
            return false;
        };
        match changes.waiting.take_if(|(of, _)| *of == serial) {
            Some((_, Want::First)) => match answer {
                Ok(page) => changes.take(page, true, serial, now),
                Err(failure) => changes.failure = Some(failure),
            },
            Some((_, Want::Next)) => match answer {
                Ok(page) => changes.take(page, false, serial, now),
                Err(failure) => changes.more_failed = Some(failure),
            },
            None => {
                let (left, _) = changes.room();
                let mut alone = changes.alone.iter_mut();
                let own =
                    alone.find(|(_, alone)| matches!(alone, Alone::Waiting(of) if *of == serial));
                if let Some((path, alone)) = own {
                    *alone = match answer {
                        Ok(page) => read_alone(path, page, left),
                        Err(failure) => Alone::Failed(failure),
                    };
                    changes.version = serial;
                }
            }
        }
        self.make_room();
        true
    }

    fn make_room(&mut self) {
        let mut sum = 0;
        let mut weights = self.kept.iter().map(|changes| {
            sum += changes.weight();
            sum
        });
        let fits = weights.position(|sum| sum > ALL).unwrap_or(KEPT);
        self.kept.truncate(fits);
    }

    /// Another server: nothing of what the last one said stays, nor what it was asked.
    pub fn forget(&mut self) {
        self.kept.clear();
    }

    /// What all of them take in memory.
    pub fn weight(&self) -> usize {
        self.kept.iter().map(Changes::weight).sum()
    }
}

/// What came of the file `path`, for which there is room `left`.
fn read_alone(path: &str, page: Page, left: usize) -> Alone {
    let mut files = page.files.into_iter();
    match files.find(|file| file.path() == path) {
        Some(file) if file.too_large || file.weight > left => Alone::TooLarge,
        Some(file) if !file.whole.file.hunks.is_empty() => Alone::Read(Arc::new(file)),
        _ if page.cut => Alone::TooLarge,
        _ => Alone::Empty,
    }
}

#[cfg(test)]
mod tests;
