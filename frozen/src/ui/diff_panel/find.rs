//! Find in the diff (Pierre's `CodeView` search panel, `docs/user/diffs.md`): Mod+F in a diff opens
//! a field above its files. The matches come from the loaded patches, never from what is drawn, so
//! a folded file and a row far below count; the file of the current match unfolds, and the list
//! scrolls to it.
//!
//! A search reads the whole diff, on a thread of its own, once per change of the query or of the
//! diff. One runs at a time: what changed meanwhile is searched when it ends.
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use eframe::egui::{self, Align, Key, Modifiers, Pos2, Rect, Ui, Vec2};

use super::{ContentsSource, EXPANSION, LoadedFile, expandable, file_key, gaps, hunk_rows};
use crate::app::App;
use crate::diff::LineKind;
use crate::ui::markdown::{find_occurrences, fold_find_case};
use crate::ui::thread_find::{FindField, find_field, step_index};

const BAR_WIDTH: f32 = 320.0;
const BAR_HEIGHT: f32 = 36.0;
/// `MAX_SEARCH_MATCHES`.
const MAX_MATCHES: usize = 100_000;
/// How often the list may move for one match: the height of a wrapped row out of view is a guess,
/// put right once it is drawn.
const AIM: u8 = 4;

/// A place in the list, ordered as the list reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Spot {
    file: usize,
    /// `2n` for the unchanged lines before hunk `n`, `2n + 1` for the hunk.
    part: usize,
    /// A row of the hunk as it is drawn, or an unchanged line's new number.
    line: usize,
    /// The new side of a row of the split view.
    right: bool,
}

impl Spot {
    fn new(file: usize, part: usize, line: usize) -> Self {
        Self {
            file,
            part,
            line,
            right: false,
        }
    }

    pub(super) fn header(file: usize) -> Self {
        Self::new(file, 0, 0)
    }

    pub(super) fn unchanged(file: usize, hunk: usize, number: u32) -> Self {
        Self::new(file, 2 * hunk, number as usize)
    }

    pub(super) fn hunk(file: usize, hunk: usize, row: usize) -> Self {
        Self::new(file, 2 * hunk + 1, row)
    }

    /// Another line of the same part.
    pub(super) fn at(self, line: usize) -> Self {
        Self { line, ..self }
    }

    pub(super) fn side(self, side: usize) -> Self {
        Self {
            right: side == 1,
            ..self
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Match {
    spot: Spot,
    /// What tells it from the others when the diff or its layout changes: the number of its line,
    /// and whether that is the old side's.
    number: u32,
    old: bool,
    /// Its bytes in the line.
    bytes: Range<usize>,
}

/// A match in the cell being drawn.
pub(super) struct Mark {
    pub(super) bytes: Range<usize>,
    pub(super) current: bool,
}

/// A file as it is searched, with all its lines once they are loaded.
#[derive(Clone)]
struct Searched {
    file: Arc<LoadedFile>,
    contents: Option<Arc<Vec<String>>>,
}

#[derive(Clone)]
struct Request {
    query: String,
    match_case: bool,
    split: bool,
    files: Vec<Searched>,
}

impl Request {
    /// Whether both look at the same rows. By address: comparing the patches would cost a search.
    fn same_rows(&self, other: &Request) -> bool {
        let same = |(one, two): (&Searched, &Searched)| {
            Arc::ptr_eq(&one.file, &two.file)
                && match (&one.contents, &two.contents) {
                    (Some(one), Some(two)) => Arc::ptr_eq(one, two),
                    (one, two) => one.is_none() && two.is_none(),
                }
        };
        self.split == other.split
            && self.files.len() == other.files.len()
            && self.files.iter().zip(&other.files).all(same)
    }

    fn same(&self, other: &Request) -> bool {
        self.query == other.query && self.match_case == other.match_case && self.same_rows(other)
    }

    /// The matches, in the order of the list.
    fn search(&self) -> Vec<Match> {
        let mut finder = Finder::new(&self.query, self.match_case);
        for (index, searched) in self.files.iter().enumerate() {
            let file = &searched.file.diff;
            // Unchanged lines the patch leaves out are searched once the file is loaded.
            let lines = searched.contents.as_deref().map_or(&[][..], Vec::as_slice);
            let total = searched.contents.as_ref().map(|lines| lines.len() as u32);
            for (part, gap) in gaps(file, total).into_iter().enumerate() {
                if let Some(gap) = gap {
                    // The patch may number more lines than the file has.
                    for number in gap.first..=gap.last.min(lines.len() as u32) {
                        let text = &lines[number as usize - 1];
                        let spot = Spot::unchanged(index, part, number);
                        if self.split {
                            finder.line(spot, gap.old_number(number), true, text);
                        }
                        let side = usize::from(self.split);
                        finder.line(spot.side(side), number, false, text);
                    }
                }
                let Some(hunk) = file.hunks.get(part) else {
                    continue;
                };
                for (row, cells) in hunk_rows(hunk, self.split, 0).into_iter().enumerate() {
                    let spot = Spot::hunk(index, part, row);
                    for (side, cell) in cells.into_iter().enumerate() {
                        let Some((_, line)) = cell else {
                            continue;
                        };
                        let old = match line.kind {
                            LineKind::Deletion => true,
                            LineKind::Addition => false,
                            LineKind::Context => self.split && side == 0,
                        };
                        let number = if old { line.old } else { line.new };
                        finder.line(spot.side(side), number, old, &line.text);
                    }
                }
                if finder.matches.len() >= MAX_MATCHES {
                    return finder.matches;
                }
            }
        }
        finder.matches
    }
}

/// Looks for one query in many lines.
struct Finder {
    /// The query, folded unless the case counts.
    query: String,
    /// The folded query's characters; `None` when the case counts.
    folded: Option<Vec<char>>,
    /// The line looked at, in lower case: kept for its allocation.
    lower: String,
    matches: Vec<Match>,
}

impl Finder {
    fn new(query: &str, match_case: bool) -> Self {
        let folded = (!match_case).then(|| fold_find_case(query));
        Self {
            query: match &folded {
                Some(folded) => folded.iter().collect(),
                None => query.to_owned(),
            },
            folded,
            lower: String::new(),
            matches: Vec::new(),
        }
    }

    fn line(&mut self, spot: Spot, number: u32, old: bool, text: &str) {
        let Self {
            query,
            folded,
            lower,
            matches,
        } = self;
        let mut add = |bytes: Range<usize>| {
            if matches.len() < MAX_MATCHES {
                matches.push(Match {
                    spot,
                    number,
                    old,
                    bytes,
                });
            }
        };
        let Some(folded) = folded else {
            for (at, _) in text.match_indices(query.as_str()) {
                add(at..at + query.len());
            }
            return;
        };
        // Most code is ASCII, whose folding keeps every byte in its place.
        if text.is_ascii() {
            if query.len() > text.len() || !query.is_ascii() {
                return;
            }
            lower.clear();
            lower.push_str(text);
            lower.make_ascii_lowercase();
            for (at, _) in lower.match_indices(query.as_str()) {
                add(at..at + query.len());
            }
            return;
        }
        let occurrences = find_occurrences(text, folded);
        if occurrences.is_empty() {
            return;
        }
        let ends = [text.len()];
        let starts: Vec<usize> = text.char_indices().map(|(at, _)| at).chain(ends).collect();
        for chars in occurrences {
            add(starts[chars.start]..starts[chars.end]);
        }
    }
}

/// A search that ended.
struct Found {
    request: Arc<Request>,
    /// `None` when it could not be carried out.
    matches: Option<Vec<Match>>,
}

impl Found {
    fn matches(&self) -> &[Match] {
        self.matches.as_deref().unwrap_or_default()
    }

    fn path(&self, found: &Match) -> &str {
        &self.request.files[found.spot.file].file.diff.path
    }

    /// Where `earlier`'s match is among these, if it still is.
    fn place_of(&self, earlier: &Found, found: &Match) -> Option<usize> {
        let path = earlier.path(found);
        self.matches().iter().position(|other| {
            (other.number, other.old, other.bytes.start)
                == (found.number, found.old, found.bytes.start)
                && self.path(other) == path
        })
    }

    /// The first match at `top` or below it.
    fn below(&self, top: Option<Spot>) -> usize {
        self.matches()
            .partition_point(|found| top.is_some_and(|top| found.spot < top))
    }
}

struct Running {
    request: Arc<Request>,
    answer: Receiver<Vec<Match>>,
}

/// The open bar.
#[derive(Default)]
struct Open {
    /// The thread and the section it was opened in: it closes with them.
    section: Option<(String, String)>,
    query: String,
    match_case: bool,
    /// Its field is to take the keyboard.
    focus: bool,
    running: Option<Running>,
    found: Option<Found>,
    /// The query changed: its first match becomes the current one.
    fresh: bool,
    current: Option<usize>,
    /// Steps asked for before the answer came.
    steps: i64,
    /// How often the list may still move to bring the current match in view.
    aim: u8,
    /// The first place of the list in view.
    top: Option<Spot>,
    /// Whether what was found answers the query, and is of the diff being drawn.
    settled: bool,
    /// Whether it is of the diff being drawn, if not of the query.
    fits: bool,
}

impl Open {
    /// Takes the answer that came, and searches when the diff or the query is not the one searched.
    fn follow(&mut self, ctx: &egui::Context, wanted: Arc<Request>) {
        if wanted.query.is_empty() {
            self.running = None;
            self.found = None;
            self.current = None;
            self.steps = 0;
            return;
        }
        let answer = self.running.as_ref().map(|r| r.answer.try_recv());
        let matches = match answer {
            None | Some(Err(TryRecvError::Empty)) => None,
            Some(Ok(matches)) => Some(Some(matches)),
            // Its thread broke off.
            Some(Err(TryRecvError::Disconnected)) => Some(None),
        };
        if let Some(matches) = matches
            && let Some(Running { request, .. }) = self.running.take()
            && request.same(&wanted)
        {
            self.accept(Found { request, matches });
        }
        let answered =
            |open: &Self| matches!(&open.found, Some(found) if found.request.same(&wanted));
        if !answered(self) {
            if self.running.is_none() {
                self.search(ctx, wanted.clone());
            }
        } else if self.fresh
            && let Some(found) = self.found.take()
        {
            // Edited back to what was searched last.
            self.accept(found);
        }
        self.settled = answered(self);
        self.fits = matches!(&self.found, Some(found) if found.request.same_rows(&wanted));
    }

    /// The thread ends with its search, whose answer nobody takes once the bar is closed.
    fn search(&mut self, ctx: &egui::Context, request: Arc<Request>) {
        let (send, answer) = sync_channel(1);
        let (asked, ctx) = (request.clone(), ctx.clone());
        let work = move || {
            let _ = send.send(asked.search());
            ctx.request_repaint();
        };
        let thread = std::thread::Builder::new().name("diff-find".into());
        match thread.spawn(work) {
            Ok(_) => self.running = Some(Running { request, answer }),
            // Without a thread to spare, the interface waits for its search.
            Err(_) => {
                let matches = Some(request.search());
                self.accept(Found { request, matches });
            }
        }
    }

    fn accept(&mut self, found: Found) {
        self.settled = true;
        let current = if std::mem::take(&mut self.fresh) {
            let total = found.matches().len();
            self.aim = if total > 0 { AIM } else { 0 };
            (total > 0).then(|| found.below(self.top) % total)
        } else {
            // The diff changed: the current match stays while it is there, without a move.
            let earlier = self.found.as_ref();
            let current = self.current.zip(earlier);
            current.and_then(|(at, earlier)| found.place_of(earlier, &earlier.matches()[at]))
        };
        self.current = current;
        self.found = Some(found);
        let steps = std::mem::take(&mut self.steps);
        if steps != 0 {
            self.step(steps);
        }
    }

    fn step(&mut self, delta: i64) {
        if self.query.is_empty() {
            return;
        }
        let found = self.found.as_ref();
        let Some(found) = found.filter(|_| self.settled && !self.fresh) else {
            self.steps += delta;
            return;
        };
        let total = found.matches().len();
        if total == 0 {
            return;
        }
        let from = match self.current {
            Some(current) => current,
            // From what is in view: the match below it comes next, the one above it before.
            None => step_index(found.below(self.top) % total, total, -i64::from(delta > 0)),
        };
        self.current = Some(step_index(from, total, delta));
        self.aim = AIM;
    }

    fn label(&self) -> String {
        let Some(found) = self.found.as_ref().filter(|_| !self.query.is_empty()) else {
            return String::new();
        };
        match (&found.matches, self.current) {
            (None, _) => "Search failed".into(),
            (Some(matches), _) if matches.is_empty() => "No results".into(),
            (Some(matches), Some(current)) => format!("{} of {}", current + 1, matches.len()),
            (Some(matches), None) if matches.len() == 1 => "1 result".into(),
            (Some(matches), None) => format!("{} results", matches.len()),
        }
    }

    /// The current match, in the diff being drawn.
    fn current(&self) -> Option<(&Found, &Match)> {
        let found = self.found.as_ref().filter(|_| self.fits)?;
        Some((found, found.matches().get(self.current?)?))
    }

    /// Moves the list to `rect`.
    fn come_to(&mut self, ui: &Ui, rect: Rect) {
        self.aim -= 1;
        ui.scroll_to_rect_animation(
            rect,
            Some(Align::Center),
            egui::style::ScrollAnimation::none(),
        );
        ui.ctx().request_repaint();
    }
}

#[derive(Default)]
pub(crate) struct DiffFind {
    open: Option<Open>,
    /// Whether the last press, or the widget that has the keyboard, is in the diff or its bar.
    focused: bool,
    /// The pass the diff was last drawn in.
    drawn_in: u64,
    /// Its text field, once drawn.
    field: Option<egui::Id>,
}

impl DiffFind {
    /// The matches of the cell at `spot`.
    pub(super) fn marks(&self, spot: Spot) -> Vec<Mark> {
        let Some(open) = self.open.as_ref().filter(|open| open.fits) else {
            return Vec::new();
        };
        let matches = open.found.as_ref().map_or(&[][..], Found::matches);
        let first = matches.partition_point(|found| found.spot < spot);
        matches[first..]
            .iter()
            .take_while(|found| found.spot == spot)
            .enumerate()
            .map(|(index, found)| Mark {
                bytes: found.bytes.clone(),
                current: open.current == Some(first + index),
            })
            .collect()
    }

    /// A header or a row is in view.
    pub(super) fn in_view(&mut self, spot: Spot) {
        if let Some(open) = &mut self.open {
            open.top.get_or_insert(spot);
        }
    }

    /// A row keeps its place out of view: the list comes to it for the current match.
    pub(super) fn out_of_view(&mut self, ui: &Ui, row: Spot, place: Rect) {
        let Some(open) = self.open.as_mut().filter(|open| open.aim > 0) else {
            return;
        };
        let here = |(_, found): (&Found, &Match)| found.spot.side(0) == row;
        if open.current().is_some_and(here) {
            open.come_to(ui, place);
        }
    }

    /// The current match is drawn at `rect`: the list still moves when its view cuts it.
    pub(super) fn drawn(&mut self, ui: &Ui, rect: Rect) {
        let Some(open) = self.open.as_mut().filter(|open| open.aim > 0) else {
            return;
        };
        let view = ui.clip_rect();
        if view.top() <= rect.top() && rect.bottom() <= view.bottom() {
            open.aim = 0;
        } else {
            open.come_to(ui, rect);
        }
    }
}

/// The diff the panel shows.
pub(super) struct Shown<'a> {
    pub(super) key: &'a str,
    pub(super) files: &'a [Arc<LoadedFile>],
    pub(super) source: Option<&'a ContentsSource>,
}

impl App {
    /// Whether the diff has the focus: Mod+F is then its find's, and Escape closes it.
    pub(crate) fn diff_has_focus(&self, ctx: &egui::Context) -> bool {
        let find = &self.diff_find;
        // A maximized panel leaves no chat to have it. The chat is drawn before the panel: the
        // last pass counts too.
        (find.focused || self.panel().maximized)
            && ctx.cumulative_pass_nr() <= find.drawn_in + 1
            && self.panel_open()
            && !self.palette.open
    }

    /// Whether Escape is for the diff: for a comment being written, else for its open find.
    pub(crate) fn diff_takes_escape(&self, ctx: &egui::Context) -> bool {
        self.diff_has_focus(ctx)
            && (self.diff_find.open.is_some() || self.written_comment(ctx).is_some())
    }

    /// The field of the review comment being written: the one of the diff that has the keyboard and
    /// is not its find's.
    fn written_comment(&self, ctx: &egui::Context) -> Option<egui::Id> {
        let field = ctx.memory(|m| m.focused())?;
        let written = self.diff_find.focused && self.diff_find.field != Some(field);
        (written && egui::TextEdit::load_state(ctx, field).is_some()).then_some(field)
    }

    /// Called once the diff is drawn. egui takes the keyboard from a field at Escape before the
    /// field sees the key: a comment, which it cancels, asks to keep both.
    pub(super) fn leave_escape_to_comment(&self, ctx: &egui::Context) {
        if let Some(field) = self.written_comment(ctx) {
            let keys = egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
                ..Default::default()
            };
            ctx.memory_mut(|m| m.set_focus_lock_filter(field, keys));
        }
    }

    /// `chat.find` (Mod+F) in the diff: opens its find, or takes its field again.
    pub(crate) fn open_diff_find(&mut self) {
        self.diff_find.open.get_or_insert_default().focus = true;
        self.diff_find.focused = true;
    }

    /// The find's keys, before the panel's menus take theirs.
    pub(super) fn diff_find_keys(&mut self, ui: &Ui) {
        let menu_open = self.diff_scope_menu.is_some()
            || self.diff_repositories.menu_open()
            || self.diff_file_menu.is_some()
            || self.open_menu.is_some();
        if menu_open || self.diff_find.open.is_none() || !self.diff_has_focus(ui.ctx()) {
            return;
        }
        // A comment being written takes its own.
        if self.written_comment(ui.ctx()).is_none()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.diff_find.open = None;
            return;
        }
        let Some(open) = &mut self.diff_find.open else {
            return;
        };
        // With Shift first: a shortcut without it takes the key with it too.
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::G)) {
            open.step(-1);
        } else if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::G)) {
            open.step(1);
        }
    }

    /// Draws the open find at the top of `body` and keeps its matches those of `shown` (`None`
    /// while a diff loads). Returns what is left of `body` for the files.
    pub(super) fn diff_find_bar(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        (thread_id, section): (&str, &str),
        shown: Option<&Shown>,
    ) -> Rect {
        let pass = ui.ctx().cumulative_pass_nr();
        if pass > self.diff_find.drawn_in + 1 {
            // Another tab was shown: the find closes with the diff, as T3's does.
            self.diff_find = DiffFind::default();
        }
        self.diff_find.drawn_in = pass;
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.diff_find.focused = ui.rect_contains_pointer(body);
        } else if let Some(focused) = ui.memory(|m| m.focused())
            && let Some(widget) = ui.ctx().read_response(focused)
        {
            let inside = body.contains(widget.rect.center());
            self.diff_find.focused = inside && widget.layer_id == ui.layer_id();
        }
        let elsewhere = |open: &mut Open| {
            let (of, in_section) = open
                .section
                .get_or_insert_with(|| (thread_id.to_owned(), section.to_owned()));
            of != thread_id || in_section != section
        };
        if self.diff_find.open.as_mut().is_some_and(elsewhere) {
            self.diff_find.open = None;
        }
        if self.diff_find.open.is_none() {
            return body;
        }
        let files = shown.map(|shown| self.searched_files(shown));
        let split = self.diff_split;
        let Some(open) = &mut self.diff_find.open else {
            return body;
        };
        if let Some(files) = files {
            let wanted = Request {
                query: open.query.clone(),
                match_case: open.match_case,
                split,
                files,
            };
            open.follow(ui.ctx(), Arc::new(wanted));
        }

        let width = BAR_WIDTH.min(body.width() - 24.0);
        let bar = Rect::from_min_size(
            Pos2::new(body.right() - 12.0 - width, body.top()),
            Vec2::new(width, BAR_HEIGHT),
        );
        let label = open.label();
        let found = open.found.as_ref();
        let failed = found.is_some_and(|found| found.matches.is_none());
        let empty = found.is_none_or(|found| found.matches().is_empty());
        let no_results = found.is_some() && empty && !failed;
        let (mut query, mut match_case) = (open.query.clone(), open.match_case);
        let done = find_field(
            &mut ui.new_child(egui::UiBuilder::new().max_rect(bar)),
            bar,
            FindField {
                id: "diff-find",
                hint: "Search",
                query: &mut query,
                label: &label,
                no_results,
                can_step: !empty,
                retry: failed,
                match_case: Some(&mut match_case),
                focus: std::mem::take(&mut open.focus),
            },
        );
        if query != open.query || match_case != open.match_case {
            open.query = query;
            open.match_case = match_case;
            open.fresh = true;
            open.steps = 0;
            ui.ctx().request_repaint();
        }
        if done.retry {
            open.found = None;
            ui.ctx().request_repaint();
        }
        if done.step != 0 {
            open.step(done.step);
        }
        open.top = None;
        self.diff_find.field = Some(done.field);
        if done.close {
            self.diff_find.open = None;
        } else if let Some(shown) = shown {
            self.uncover_match(shown);
        }
        Rect::from_min_max(Pos2::new(body.left(), bar.bottom() + 12.0), body.max)
    }

    /// The files as far as they are loaded: a cut diff's have their own patches.
    fn searched_files(&self, shown: &Shown) -> Vec<Searched> {
        let lazy = self.diff_lazy.contains(shown.key);
        let one = |file: &Arc<LoadedFile>| {
            let own = lazy
                .then(|| self.diff_file_patches.get(&patch_key(shown.key, file)))
                .flatten();
            let file = match own {
                Some(Some((Ok(own), _))) => own,
                _ => file,
            };
            let contents = shown
                .source
                .filter(|_| !self.diff_contents.is_empty() && expandable(&file.diff))
                .and_then(|source| self.diff_contents.get(&source.contents_key(file)))
                .and_then(|lines| lines.as_ref().ok());
            Searched {
                file: file.clone(),
                contents: contents.cloned(),
            }
        };
        shown.files.iter().map(one).collect()
    }

    /// Opens what hides the current match while the list goes to it: its file, and the unchanged
    /// lines from the nearer hunk to it.
    fn uncover_match(&mut self, shown: &Shown) {
        let Some(open) = self.diff_find.open.as_ref().filter(|open| open.aim > 0) else {
            return;
        };
        let Some((found, current)) = open.current() else {
            return;
        };
        let searched = &found.request.files[current.spot.file];
        let file = &searched.file;
        self.diff_open_files
            .insert(file_key(shown.key, &file.diff.path));
        let index = current.spot.part / 2;
        let total = searched.contents.as_ref().map(|lines| lines.len() as u32);
        let gap = gaps(&file.diff, total).get(index).copied().flatten();
        if let (0, Some(gap), Some(source)) = (current.spot.part % 2, gap, shown.source) {
            let key = (source.contents_key(file), index);
            let (above, below) = self.diff_expanded.entry(key).or_default();
            // An unchanged line's place is its new number, whichever side the match is on.
            let number = current.spot.line as u32;
            let from_first = number - gap.first + 1;
            let from_last = gap.last - number + 1;
            if from_first <= *above || from_last <= *below {
                return;
            }
            if from_first < from_last {
                *above = from_first + EXPANSION;
            } else {
                *below = from_last + EXPANSION;
            }
        }
    }
}

/// A cut diff's file by the request that asks for its own patch.
pub(super) fn patch_key(diff_key: &str, file: &LoadedFile) -> String {
    format!("diff-file:{diff_key}\0{}", file.diff.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n\
        @@ -3,3 +3,3 @@\n Keep keep\n-old Keep\n+new keep\n tail\n\
        diff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -1,0 +1,1 @@\n+KEEP\n";

    fn files(patch: &str) -> Vec<Searched> {
        let searched = |diff| Searched {
            file: LoadedFile::new(diff),
            contents: None,
        };
        crate::diff::parse(patch)
            .into_iter()
            .map(searched)
            .collect()
    }

    fn request(query: &str, files: &[Searched]) -> Request {
        Request {
            query: query.into(),
            match_case: false,
            split: false,
            files: files.to_vec(),
        }
    }

    /// File, line number, side and first byte of each match.
    fn places(request: &Request) -> Vec<(usize, u32, bool, usize)> {
        let matches = request.search();
        assert!(matches.is_sorted_by_key(|found| found.spot));
        let place = |found: &Match| (found.spot.file, found.number, found.old, found.bytes.start);
        matches.iter().map(place).collect()
    }

    #[test]
    fn matches_come_in_the_order_of_the_list() {
        let files = files(PATCH);
        let mut keep = request("keep", &files);
        let unified = [
            (0, 3, false, 0),
            (0, 3, false, 5),
            (0, 4, true, 4),
            (0, 4, false, 4),
            (1, 1, false, 0),
        ];
        assert_eq!(places(&keep), unified);
        keep.match_case = true;
        assert_eq!(places(&keep), [(0, 3, false, 5), (0, 4, false, 4)]);
        keep.match_case = false;
        // Side by side, an unchanged line shows on both.
        keep.split = true;
        let mut split = unified.to_vec();
        split.splice(0..0, [(0, 3, true, 0), (0, 3, true, 5)]);
        assert_eq!(places(&keep), split);
        for nothing in ["keeps", "keep\nold", "KEEP\u{301}"] {
            assert!(places(&request(nothing, &files)).is_empty(), "{nothing:?}");
        }
    }

    #[test]
    fn a_match_covers_the_bytes_of_its_line() {
        let line = "é ÉTÉ été İstanbul ΣΑΣ K";
        let patch = format!("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,0 +1,1 @@\n+{line}\n");
        let files = files(&patch);
        let texts = |query: &str| -> Vec<&str> {
            let matches = request(query, &files).search();
            let text = |found: Match| &line[found.bytes];
            matches.into_iter().map(text).collect()
        };
        assert_eq!(texts("été"), ["ÉTÉ", "été"]);
        assert_eq!(texts("ISTANBUL"), Vec::<&str>::new());
        assert_eq!(texts("stanbul"), ["stanbul"]);
        assert_eq!(texts("σας"), ["ΣΑΣ"]);
        assert_eq!(texts("k"), ["K"]);
        assert_eq!(texts("tt"), Vec::<&str>::new());
    }

    #[test]
    fn unchanged_lines_are_searched_as_far_as_the_file_has_them() {
        let mut files = files(PATCH);
        let lines = ["keep one", "two", "x", "y", "z", "after keep"];
        let lines: Vec<String> = lines.iter().map(|&line| line.to_owned()).collect();
        files[0].contents = Some(Arc::new(lines));
        files.truncate(1);
        let found = places(&request("keep", &files));
        assert_eq!(found.first(), Some(&(0, 1, false, 0)));
        assert_eq!(found.last(), Some(&(0, 6, false, 6)));
        // The file on disk is shorter than its patch says.
        files[0].contents = Some(Arc::new(vec!["keep".into()]));
        let found = places(&request("keep", &files));
        assert_eq!(found.first(), Some(&(0, 1, false, 0)));
        assert_eq!(found.len(), 5);
        files[0].contents = Some(Arc::new(Vec::new()));
        assert_eq!(places(&request("keep", &files)).len(), 4);
    }

    #[test]
    fn a_search_stops_at_its_limit() {
        let line = format!("+{}\n", "a".repeat(300));
        let patch = format!(
            "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,0 +1,400 @@\n{}",
            line.repeat(400)
        );
        assert_eq!(request("a", &files(&patch)).search().len(), MAX_MATCHES);
    }

    /// Follows until the search ends.
    fn settle(open: &mut Open, wanted: &Arc<Request>) {
        let ctx = egui::Context::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            open.follow(&ctx, wanted.clone());
            if open.settled && open.running.is_none() {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "the search ends");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn typed(query: &str) -> Open {
        Open {
            query: query.into(),
            fresh: true,
            ..Open::default()
        }
    }

    #[test]
    fn a_diff_is_searched_once_until_it_or_the_query_changes() {
        let ctx = egui::Context::default();
        let one = files(PATCH);
        let mut open = typed("keep");
        let wanted = Arc::new(request("keep", &one));
        // The search is elsewhere: nothing is found yet, and a step waits for it.
        open.follow(&ctx, wanted.clone());
        assert!(open.running.is_some() && open.found.is_none());
        open.step(1);
        assert_eq!(open.current, None);
        settle(&mut open, &wanted);
        assert_eq!(open.label(), "2 of 5");

        // The same files, listed anew every frame.
        open.follow(&ctx, Arc::new(request("keep", &one)));
        assert!(open.running.is_none());
        // The same patch loaded again is another diff: its current match stays.
        let again = Arc::new(request("keep", &files(PATCH)));
        open.follow(&ctx, again.clone());
        assert!(open.running.is_some() && !open.fits);
        settle(&mut open, &again);
        assert_eq!(open.label(), "2 of 5");
        assert!(open.fits);
        open.follow(&ctx, Arc::new(request("tail", &one)));
        assert!(open.running.is_some());
    }

    #[test]
    fn a_query_typed_back_starts_again_without_a_search() {
        let files = files(PATCH);
        let wanted = Arc::new(request("keep", &files));
        let mut open = typed("keep");
        settle(&mut open, &wanted);
        open.step(-1);
        assert_eq!(open.label(), "5 of 5");
        open.fresh = true;
        open.follow(&egui::Context::default(), wanted.clone());
        assert!(open.running.is_none());
        assert_eq!(open.label(), "1 of 5");
        // From what is in view when none is current.
        open.current = None;
        open.top = Some(Spot::header(1));
        assert_eq!(open.label(), "5 results");
        open.step(-1);
        assert_eq!(open.label(), "4 of 5");
    }

    #[test]
    fn a_search_that_breaks_off_says_so_and_is_not_repeated() {
        let ctx = egui::Context::default();
        let wanted = Arc::new(request("keep", &files(PATCH)));
        let mut open = typed("keep");
        let (send, answer) = sync_channel(1);
        open.running = Some(Running {
            request: wanted.clone(),
            answer,
        });
        drop(send);
        open.follow(&ctx, wanted.clone());
        assert_eq!(open.label(), "Search failed");
        open.follow(&ctx, wanted);
        assert!(open.running.is_none());
        open.step(1);
        assert_eq!(open.current, None);
    }
}
