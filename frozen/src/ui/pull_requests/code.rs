//! The Code tab (`PullRequestCodeTab.tsx`): what a pull request changes, or one of its commits, as
//! files that fold open into their diffs, with the tree of them beside. Diffs are drawn by
//! `diff_panel`; a file is drawn in `file`.
//!
//! Only what is near the view is laid out, and nothing is worked out from all the files in a frame:
//! the files that show and the rows of the tree are kept until something changes them.

mod file;
#[cfg(test)]
pub(super) use file::ROWS;

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use eframe::egui::{self, Align, Id, Pos2, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2};
use pluto_core::forge::{instant, one_line};
use pluto_core::pull_requests::activity::Commit;
use pluto_core::pull_requests::cache::Known;
use pluto_core::pull_requests::changes::{ChangedFile, Changes};
use pluto_core::pull_requests::viewed::{Keeper, Press, Viewed};
use pluto_core::pull_requests::{Detail, Failure};

use super::actions::short;
use super::view::{Ask, Open, Sheet, plural};
use crate::diff::FileDiff;
use crate::theme::{self, Weight, font};
use crate::ui::context_menu::Item;
use crate::ui::diff_panel::{self, TreeRow, layout_toggle, picker_button};
use crate::ui::forge::{
    AMBER, Act, Blank, Line, Notice, acts, bars, ghost_button, ghost_width, held, nothing,
    paint_icon,
};
use crate::ui::in_view::{self, Guess};
use crate::ui::settings_parts::show_focus;
use crate::ui::widgets;

/// How high the tab's own controls are, below the parts of the page.
pub(super) const TOOLS: f32 = 40.0;
/// Narrower than this, the ways to show a diff are in a menu.
const NARROW: f32 = 520.0;
/// From here on there is room for the way to a review that has no comment yet.
const ROOMY: f32 = 640.0;
/// The next page is read when its place is this near the view.
const NEAR: f32 = 240.0;
/// What the page's scroll bar takes at the right.
const STRIP: f32 = 8.0;
/// How many commits the menu shows at once.
const COMMITS: usize = 10;
const TREE_ROW: f32 = 24.0;
/// How high the end of the tree is, where the next page is asked for.
const TREE_FOOT: f32 = 40.0;

/// How the changes of every pull request are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Look {
    pub split: bool,
    pub wrap: bool,
    /// With the changes of whitespace alone.
    pub whitespace: bool,
    /// Files start folded.
    pub folded: bool,
    pub tree: bool,
    pub hide_tests: bool,
}

/// What changes how they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Toggle {
    Split(bool),
    Wrap,
    Whitespace,
    Tree,
    Tests,
}

/// What is wanted of the changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Need {
    Again,
    More,
    /// A file that the host withheld.
    Alone(String),
}

/// What the tab draws.
#[derive(Clone, Copy)]
pub(super) struct Code<'a> {
    pub changes: Option<&'a Changes>,
    /// Those of all the commits, whatever shows.
    pub whole: Option<&'a Changes>,
    pub look: Look,
}

/// What is worked out from all the files, and what it was worked out for.
struct Files {
    of: (u64, u64, u64, Look),
    /// Those that show.
    places: Arc<[usize]>,
    /// Which of them are open.
    open: Vec<bool>,
    /// How many of them were viewed.
    viewed: usize,
    /// How many of all are for tests.
    tests: usize,
}

struct Tree {
    of: (u64, bool, u64),
    rows: Arc<[TreeRow]>,
}

/// Where a row of a file was, for as long as the file is there.
struct RowRead {
    /// The key of the file, and which of the rows that show it was.
    key: String,
    row: usize,
    /// How far below the start of the view.
    below: f32,
}

/// How the changes of one pull request are being read.
#[derive(Default)]
pub(super) struct Reading {
    /// The commit whose changes show; without one, all of them.
    pub(super) commit: Option<String>,
    commits: usize,
    /// The files that the reader folded or opened, and what all the others are.
    open: HashMap<String, bool>,
    all: Option<bool>,
    /// How often any of that changed.
    presses: u64,
    /// The folders that are folded in the tree, and the file that was gone to from there.
    collapsed: BTreeSet<String>,
    selected: Option<String>,
    /// How often all the files, or a folder, were folded or opened.
    folds: u64,
    files: Option<Files>,
    tree: Option<Tree>,
    /// How high the files were when they were last drawn, for the way they are shown now.
    heights: HashMap<String, f32>,
    layout: Option<Id>,
    /// The file to go to, and how many frames may still correct where it is.
    reveal: Option<(String, u8)>,
    /// The file that the view starts in the middle of.
    top: Option<String>,
    /// How wide the files were, and the first of their rows that started in view then.
    width: f32,
    read: Option<RowRead>,
    /// The one to keep where it was, now that they are of another width, and for how many passes
    /// still (`KEEPS`).
    keep: Option<(RowRead, u8)>,
    /// The last file that was marked as viewed, or not: another one may take those between.
    marked: Option<String>,
}

impl Reading {
    /// Files that were viewed start folded, whatever the others do.
    pub(super) fn is_open(
        &self,
        file: &ChangedFile,
        look: Look,
        viewed: Option<Viewed<'_>>,
    ) -> bool {
        let own = self.open.get(&file.key).copied().or(self.all);
        own.unwrap_or_else(|| {
            !look.folded && !viewed.is_some_and(|viewed| viewed.is_viewed(file.path()))
        })
    }

    fn set_open(&mut self, key: String, open: bool) {
        self.open.insert(key, open);
        self.presses += 1;
    }

    fn reveal(&mut self, key: &str) {
        self.reveal = Some((key.to_owned(), 4));
    }

    /// Opens a file among all the changes, and goes to it once it shows. A file is known by its
    /// path, the first time that it comes.
    pub(super) fn show_file(&mut self, path: &str) {
        self.commit = None;
        self.set_open(path.to_owned(), true);
        self.reveal(path);
    }

    /// Heights are about to change all over: the file being read stays where it is.
    pub(super) fn stay(&mut self) {
        if let Some(top) = self.top.clone() {
            self.reveal(&top);
        }
    }

    /// The places of the files that show and how many are for tests, worked out once for each change
    /// of them.
    fn files(
        &mut self,
        changes: &Changes,
        look: Look,
        viewed: Option<Viewed<'_>>,
    ) -> (Arc<[usize]>, usize) {
        let marks = viewed.map_or(0, |viewed| viewed.version());
        let of = (changes.version, self.presses, marks, look);
        if let Some(files) = self.files.as_ref().filter(|files| files.of == of) {
            return (files.places.clone(), files.tests);
        }
        let all = changes.files.iter().enumerate();
        let shown = all.filter(|(_, file)| !(look.hide_tests && file.for_tests));
        let places: Arc<[usize]> = shown.map(|(place, _)| place).collect();
        let tests = changes.files.iter().filter(|file| file.for_tests).count();
        let shown = || places.iter().map(|place| &changes.files[*place]);
        let open: Vec<bool> = shown()
            .map(|file| self.is_open(file, look, viewed))
            .collect();
        let is_viewed =
            |file: &&Arc<ChangedFile>| viewed.is_some_and(|marks| marks.is_viewed(file.path()));
        let viewed = shown().filter(is_viewed).count();
        // Marks that were read may fold files anywhere, which nobody pressed.
        let folded = self.files.as_ref().is_some_and(|last| {
            last.of.0 == of.0 && last.of.1 == of.1 && last.of.3 == look && last.open != open
        });
        if folded {
            self.stay();
            self.folds += 1;
        }
        self.files = Some(Files {
            of,
            places: places.clone(),
            open,
            viewed,
            tests,
        });
        (places, tests)
    }

    fn all_folded(&self) -> bool {
        let files = self.files.as_ref();
        files.is_none_or(|files| !files.open.contains(&true))
    }

    /// Marks the file at `at` of those at `places` as viewed or not, and every one from the last one
    /// that was marked when `along`. What is marked folds, as if nobody had opened it.
    fn mark(
        &mut self,
        changes: &Changes,
        places: &[usize],
        (at, viewed, along): (usize, bool, bool),
    ) -> Vec<Press> {
        let key = |at: usize| &changes.files[places[at]].key;
        let last = self.marked.as_ref().filter(|_| along);
        let last = last.and_then(|last| (0..places.len()).find(|at| key(*at) == last));
        let last = last.unwrap_or(at);
        self.marked = Some(key(at).clone());
        let range = last.min(at)..=last.max(at);
        if range.end() > range.start() {
            self.stay();
            self.folds += 1;
        }
        self.presses += 1;
        let mut presses = Vec::new();
        for place in range {
            let file = &changes.files[places[place]];
            match self.all {
                Some(_) => self.open.insert(file.key.clone(), !viewed),
                None => self.open.remove(&file.key),
            };
            // One commit's file is not the head's.
            let whole = self.commit.is_none().then(|| changes.in_full(file));
            presses.push(Press {
                path: file.path().to_owned(),
                viewed,
                revision: whole.and_then(|whole| whole.revision.clone()),
            });
        }
        presses
    }

    fn tree(&mut self, changes: &Changes, places: &[usize], look: Look) -> Arc<[TreeRow]> {
        let of = (changes.version, look.hide_tests, self.folds);
        if let Some(tree) = self.tree.as_ref().filter(|tree| tree.of == of) {
            return tree.rows.clone();
        }
        let files: Vec<&FileDiff> = places
            .iter()
            .map(|place| &changes.files[*place].whole.file)
            .collect();
        let mut rows = diff_panel::tree_rows(&files, &self.collapsed);
        for row in &mut rows {
            row.name = one_line(&row.name);
        }
        let rows: Arc<[TreeRow]> = rows.into();
        let tree = Tree {
            of,
            rows: rows.clone(),
        };
        self.tree = Some(tree);
        rows
    }
}

/// The commits of the menu, the last one first.
fn commits_of<'a>(provider: &str, commits: &'a [Commit]) -> Vec<&'a Commit> {
    let mut commits: Vec<&Commit> = commits.iter().rev().collect();
    if provider != "github" {
        // The other hosts give them in an order of their own.
        commits.sort_by_key(|commit| std::cmp::Reverse(instant(&commit.at)));
    }
    commits
}

/// What the sign at `place` means, for a pointer that rests on it, for the keyboard and for a
/// screen reader.
fn told_of(ui: &Ui, place: Rect, id: Id, words: &str) {
    let sign = ui.interact(place, id, Sense::focusable_noninteractive());
    let label = egui::WidgetType::Label;
    sign.widget_info(|| egui::WidgetInfo::labeled(label, true, words));
    show_focus(ui, &sign, place, 4);
    sign.on_hover_text(words);
}

/// Whether the host refuses for having been asked too much.
fn is_rate_limit(said: &str) -> bool {
    let said = said.to_lowercase();
    said.contains("rate limit") || said.contains("too many requests")
}

impl<'a> Sheet<'a> {
    fn detail(&self) -> Option<&'a Detail> {
        let known: &'a Known = self.known?;
        known.detail.value().map(|detail| &**detail)
    }

    /// Which files were read, where that is kept.
    fn viewed(&self) -> Option<Viewed<'a>> {
        self.detail()?.rights.viewed.as_ref()?;
        self.known.map(Known::viewed)
    }

    /// What the changes are called in the words of the page.
    fn all_of(&self) -> &'static str {
        match self.view.code.commit {
            Some(_) => "commit",
            None => self.terms().singular,
        }
    }

    /// A commit that the branch has no more is left for all of them.
    fn keep_choice(&mut self) {
        let Some(chosen) = &self.view.code.commit else {
            return;
        };
        let activity = self.known.and_then(|known| known.activity.value());
        if activity.is_some_and(|activity| activity.commits.iter().all(|one| one.id != *chosen)) {
            self.view.code.commit = None;
        }
    }

    /// The controls of the tab: which commits, how much of it was read, and how it is shown.
    pub(super) fn code_tools(&mut self, ui: &mut Ui, rect: Rect) {
        self.keep_choice();
        let border = Stroke::new(1.0, theme::alpha(theme::border(), 0.6));
        for y in [rect.top() + 0.5, rect.bottom() - 0.5] {
            ui.painter().hline(rect.x_range(), y, border);
        }
        let id = self.around.id.with("code tools");
        let mut line = Line::new(rect.shrink2(Vec2::new(12.0, 0.0)));
        let changes = self.around.code.changes.filter(|changes| changes.read());
        let look = self.around.code.look;
        let has_files = changes.is_some_and(|changes| !changes.files.is_empty());
        if has_files {
            let tip = if look.tree {
                "Hide file tree"
            } else {
                "Show file tree"
            };
            if self.tool(
                ui,
                &mut line,
                id.with("tree"),
                "folder-tree",
                look.tree,
                tip,
            ) {
                self.asks.push(Ask::Show(Toggle::Tree));
            }
        }
        if rect.width() < NARROW {
            let name = "Diff options";
            if let Some(place) = line.take_right(28.0, 28.0, 8.0) {
                let muted = theme::foreground();
                let own = id.with("options");
                let button = widgets::icon_button(ui, place, own, "settings-2", 14.0, muted, name);
                show_focus(ui, &button, place, 8);
                if button.clicked() && !held(ui) {
                    self.open_menu(Open::Diff, place);
                }
            }
        } else {
            self.ways(ui, &mut line, id, changes);
        }
        self.review_button(ui, &mut line, id, rect.width());
        self.commit_picker(ui, &mut line, id);
        let Some(changes) = changes else {
            return;
        };
        self.sums(ui, &mut line, id, changes);
    }

    /// What leads to the review that the comments on lines go with, and how many of them wait.
    fn review_button(&mut self, ui: &mut Ui, line: &mut Line, id: Id, wide: f32) {
        if !self
            .detail()
            .is_some_and(|detail| self.writes_on_lines(detail))
        {
            return;
        }
        let label = match self.count_waiting() {
            // How much was read is worth more than a way to what is not begun.
            0 if wide < ROOMY => return,
            0 => "Review".to_owned(),
            count => format!("Review ({count})"),
        };
        if let Some(place) = line.take_right(ghost_width(ui, &label), 24.0, 4.0)
            && ghost_button(
                ui,
                place,
                &format!("review {id:?}"),
                "message-square",
                &label,
            )
        {
            self.go_to_review(ui);
        }
    }

    /// How many files there are and how many of them were read, as far as there is room for it, and
    /// what is missing.
    fn sums(&mut self, ui: &mut Ui, line: &mut Line, id: Id, changes: &Changes) {
        let muted = theme::muted_foreground();
        let small = font(12.0, Weight::Regular);
        let width = |text: &str| widgets::text_width(ui, text, small.clone()).ceil() + 1.0;
        let all = self.view.code.commit.is_none() && !self.around.code.look.hide_tests;
        // The forge says how many there are before all of them are read.
        let told = self.detail().map_or(0, |detail| detail.files);
        let told = if all { told } else { 0 };
        let shown = self.view.code.files.as_ref();
        let read = shown.map_or(changes.files.len(), |files| files.places.len()) as u64;
        let count = told.max(read);
        let more = if changes.more() && told < count {
            "+"
        } else {
            ""
        };

        let mut signs = Vec::new();
        if let Some(detail) = self.detail().filter(|detail| self.writes_on_lines(detail)) {
            if self.view.code.commit.is_some() {
                let words = "A comment is anchored to the whole change, so switch to All commits to \
                             write one.";
                signs.push(("one commit", words.to_owned()));
            } else if self.seen_commit(detail).is_none() {
                let words = "New commits were pushed. What you write is kept, and is sent once you \
                             have loaded them, at the top of the page.";
                signs.push(("moved", words.to_owned()));
            }
        }
        if changes.truncated() {
            let words = "The host withheld part of this diff: a binary file, or a change too large \
                         to inline.";
            signs.push(("withheld", words.to_owned()));
        }
        let mut sum = None;
        if let Some(viewed) = self.viewed().filter(|_| !changes.files.is_empty()) {
            let keeper = self
                .detail()
                .and_then(|detail| detail.rights.viewed.as_ref());
            // What the forge says of all its files, or what is known of those that show.
            let all = all && keeper == Some(&Keeper::Host) && viewed.count() as u64 <= count;
            let own = shown.map_or(0, |files| files.viewed);
            let (own, some) = match all {
                true => (viewed.count(), ""),
                false if (changes.more() || read < count) && own < viewed.count() => (own, "+"),
                false => (own, ""),
            };
            let (words, about) = match keeper {
                Some(Keeper::Host) => ("viewed", None),
                _ => (
                    "viewed in Pluto",
                    Some(
                        "This host keeps no shared record of which files you have read: these \
                         marks are kept by this server. They follow you between the applications \
                         connected to it, and the host's own page does not show them.",
                    ),
                ),
            };
            sum = Some((format!("{own}{some} / {count}{more}"), words, about));
            let marks = self.known.map(|known| &known.marks);
            if let Some(failure) = marks.and_then(|marks| marks.failure()) {
                let words = format!(
                    "The boxes below are whatever was last read, and empty if nothing has been \
                     read yet. {}",
                    super::reason(failure)
                );
                signs.push(("not read", words));
            }
            if viewed.truncated() {
                let words = "This change has more files than the host will report marks for in one \
                             read, so the count is short and some boxes below start empty.";
                signs.push(("cut", words.to_owned()));
            }
        }

        let files = plural(count, "file").replacen(' ', &format!("{more} "), 1);
        let mut room = line.right - line.x - 24.0 * signs.len() as f32;
        let own = width(&files) + 10.0;
        // The second sum says the first one's number again: it is enough where there is little room.
        let short = sum.as_ref().map(|(sum, ..)| width(sum) + 8.0);
        if own <= room && short.is_none_or(|short| own + short <= room) {
            line.text(ui, &files, small.clone(), muted, 10.0);
            room -= own;
        }
        if let Some((sum, words, about)) = sum {
            let whole = format!("{sum} {words}");
            let text = if width(&whole) + 8.0 <= room {
                &whole
            } else {
                &sum
            };
            let wide = width(text);
            if wide <= room
                && let Some(place) = line.take(wide, 20.0, 8.0)
            {
                widgets::text_in(ui, place, text, small, muted);
                let about = about.map_or(whole.clone(), |about| format!("{whole}. {about}"));
                told_of(ui, place, id.with("viewed"), &about);
            }
        }
        for (name, words) in signs {
            if let Some(place) = line.take(16.0, 16.0, 8.0).filter(|it| it.width() > 15.0) {
                let (icon, color) = match name {
                    "one commit" => ("info", muted),
                    _ => ("triangle-alert", AMBER),
                };
                paint_icon(ui, icon, place.shrink(1.0), color);
                told_of(ui, place, id.with(name), &words);
            }
        }
    }

    /// A button that stays pressed, at the right of what is left of the line.
    fn tool(&self, ui: &mut Ui, line: &mut Line, id: Id, icon: &str, on: bool, name: &str) -> bool {
        let Some(place) = line.take_right(28.0, 28.0, 4.0) else {
            return false;
        };
        let button = ui.interact(place, id, Sense::click());
        widgets::name_switch(&button, on, name);
        if on || button.hovered() {
            let round = egui::CornerRadius::same(10);
            ui.painter().rect_filled(place, round, theme::accent());
        }
        theme::paint_icon(ui, icon, place, 14.0, theme::foreground());
        show_focus(ui, &button, place, 10);
        button.on_hover_text(name).clicked() && !held(ui)
    }

    /// The ways to show the diffs, each with a button of its own.
    fn ways(&mut self, ui: &mut Ui, line: &mut Line, id: Id, changes: Option<&Changes>) {
        let look = self.around.code.look;
        for (toggle, icon, on, tip) in self.toggles(changes) {
            if self.tool(ui, line, id.with(tip), icon, on, tip) {
                self.show_as(toggle);
            }
        }
        if let Some(place) = line.take_right(70.0, 28.0, 4.0) {
            let mut own = ui.new_child(UiBuilder::new().id_salt(id.with("layout")).max_rect(place));
            let picked = layout_toggle(&mut own, place.min, look.split);
            for split in [false, true] {
                if let Some(half) = own
                    .ctx()
                    .read_response(own.id().with(("diff-style", split)))
                {
                    let name = match split {
                        true => "Split diff view",
                        false => "Stacked diff view",
                    };
                    widgets::name_switch(&half, split == look.split, name);
                    show_focus(ui, &half, half.rect, 8);
                }
            }
            if let Some(split) = picked.filter(|split| *split != look.split) {
                self.show_as(Toggle::Split(split));
            }
        }
        if changes.is_some_and(|changes| !changes.files.is_empty())
            && let Some(place) = line.take_right(28.0, 28.0, 4.0)
        {
            let (icon, name) = match self.view.code.all_folded() {
                true => ("chevrons-up-down", "Expand all files"),
                false => ("chevrons-down-up", "Collapse all files"),
            };
            let muted = theme::muted_foreground();
            let button = widgets::icon_button(ui, place, id.with("fold"), icon, 14.0, muted, name);
            show_focus(ui, &button, place, 6);
            if button.clicked() && !held(ui) {
                self.fold_all();
            }
        }
    }

    fn toggles(
        &self,
        changes: Option<&Changes>,
    ) -> Vec<(Toggle, &'static str, bool, &'static str)> {
        let look = self.around.code.look;
        let mut toggles = Vec::new();
        let tests = self.view.code.files.as_ref().map_or(0, |files| files.tests);
        if changes.is_some() && tests > 0 {
            let tip = if look.hide_tests {
                "Show test files"
            } else {
                "Hide test files"
            };
            toggles.push((Toggle::Tests, "flask-conical", look.hide_tests, tip));
        }
        let tip = if look.whitespace {
            "Hide whitespace changes"
        } else {
            "Show whitespace changes"
        };
        toggles.push((Toggle::Whitespace, "pilcrow", !look.whitespace, tip));
        let tip = if look.wrap {
            "Disable line wrapping"
        } else {
            "Enable line wrapping"
        };
        toggles.push((Toggle::Wrap, "text-wrap", look.wrap, tip));
        toggles
    }

    fn show_as(&mut self, toggle: Toggle) {
        self.view.code.stay();
        self.asks.push(Ask::Show(toggle));
    }

    /// Folds every file, or opens them all when they are folded.
    fn fold_all(&mut self) {
        let code = &mut self.view.code;
        code.stay();
        code.open.clear();
        code.all = Some(code.all_folded());
        code.presses += 1;
        code.folds += 1;
    }

    /// Which commits the changes are of.
    fn commit_picker(&mut self, ui: &mut Ui, line: &mut Line, id: Id) {
        let activity = self.known.and_then(|known| known.activity.value());
        let Some(activity) = activity.filter(|activity| !activity.commits.is_empty()) else {
            return;
        };
        let chosen = self.view.code.commit.as_ref();
        let mut commits = activity.commits.iter();
        let commit = commits.find(|commit| Some(&commit.id) == chosen);
        let label = commit.map_or("All commits", |commit| &commit.headline);
        let own = widgets::text_width(ui, label, font(12.0, Weight::Medium)).ceil() + 32.0;
        // The count of the files keeps some room.
        let room = (line.right - line.x - 60.0).clamp(80.0, 260.0);
        let Some(place) = line.take(own.min(room), 28.0, 8.0) else {
            return;
        };
        let open = self.shows_menu(Open::Commits);
        let mut inner = ui.new_child(UiBuilder::new().id_salt(id).max_rect(place));
        let button = picker_button(&mut inner, place, "commits", label, open);
        widgets::name_select(&button, "Commits shown", label);
        show_focus(ui, &button, place, 8);
        let button = match commit {
            Some(commit) => button.on_hover_text(short(&commit.id)),
            None => button,
        };
        if button.clicked() && !held(ui) {
            self.view.code.commits = COMMITS;
            let end = place.with_max_x(place.left() + 300.0);
            self.open_menu(Open::Commits, end);
        }
    }

    pub(super) fn commit_items(&self) -> Vec<Item> {
        let mut items = vec![Item {
            selected: self.view.code.commit.is_none(),
            ..Item::new("all", "All commits")
        }];
        let Some(activity) = self.known.and_then(|known| known.activity.value()) else {
            return items;
        };
        let commits = commits_of(&self.reader.origin.provider, &activity.commits);
        let shown = self.view.code.commits.max(COMMITS);
        items.extend(commits.iter().take(shown).map(|commit| Item {
            selected: self.view.code.commit.as_ref() == Some(&commit.id),
            detail: Some(short(&commit.id).to_owned()),
            ..Item::new(format!("commit:{}", commit.id), commit.headline.clone())
        }));
        if commits.len() > shown {
            let left = commits.len() - shown;
            items.push(Item::new("more", format!("Show more ({left} left)")).separated());
        }
        items
    }

    /// Does what an item of the menu of commits says; whether the menu stays.
    pub(super) fn pick_commit(&mut self, picked: &str) -> bool {
        let commit = match picked.strip_prefix("commit:") {
            Some(commit) => Some(commit.to_owned()),
            None if picked == "more" => {
                self.view.code.commits += COMMITS;
                return true;
            }
            None => None,
        };
        if self.view.code.commit != commit {
            self.view.code.commit = commit;
            self.view.code.reveal = None;
            self.view.go_to_top();
        }
        false
    }

    /// The ways to show the diffs, for a narrow page.
    pub(super) fn diff_items(&self) -> Vec<Item> {
        let look = self.around.code.look;
        let changes = self.around.code.changes.filter(|changes| changes.read());
        let mut items: Vec<Item> = Vec::new();
        for (_, icon, _, tip) in self.toggles(changes) {
            items.push(Item::new(tip, tip).icon(icon));
        }
        let (icon, name) = match look.split {
            true => ("rows-3", "Stacked diff view"),
            false => ("columns-2", "Split diff view"),
        };
        items.push(Item::new("layout", name).icon(icon));
        let (icon, name) = match self.view.code.all_folded() {
            true => ("chevrons-up-down", "Expand all files"),
            false => ("chevrons-down-up", "Collapse all files"),
        };
        items.push(Item::new("fold", name).icon(icon).separated());
        items
    }

    pub(super) fn pick_way(&mut self, picked: &str) {
        match picked {
            "layout" => self.show_as(Toggle::Split(!self.around.code.look.split)),
            "fold" => self.fold_all(),
            _ => {
                let toggles = self.toggles(self.around.code.changes);
                let toggle = toggles.into_iter().find(|(_, _, _, tip)| *tip == picked);
                if let Some((toggle, ..)) = toggle {
                    self.show_as(toggle);
                }
            }
        }
    }

    /// The changes, over all the width of the page from `left` on.
    pub(super) fn code(&mut self, ui: &mut Ui, left: f32, width: f32) {
        let at = Pos2::new(left, ui.cursor().top());
        let size = Vec2::new(width - STRIP, f32::INFINITY);
        let mut wide = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(at, size)));
        match self.around.code.changes.filter(|changes| changes.read()) {
            Some(changes) => self.changes(&mut wide, changes, width - STRIP),
            None => self.nothing_changed(&mut wide, width - STRIP),
        }
        ui.add_space(wide.cursor().top() - at.y);
    }

    /// Before the first page is there: it is waited for, or could not be read.
    fn nothing_changed(&mut self, ui: &mut Ui, width: f32) {
        let failure = self
            .around
            .code
            .changes
            .and_then(|changes| changes.failure.clone());
        let Some(failure) = failure else {
            let place = Rect::from_min_size(ui.cursor().min, Vec2::new(width, 200.0));
            if !self.around.connected {
                let text = "The changes are read once the server is back.";
                let blank = Blank {
                    icon: "wifi-off",
                    title: "Not connected",
                    text,
                    buttons: &[],
                };
                blank.show(ui, place);
                ui.add_space(200.0);
                return;
            }
            let words = "Loading pull request diff...";
            let named = ui.interact(place, self.around.id.with("loading diff"), Sense::hover());
            let label = egui::WidgetType::Label;
            named.widget_info(|| egui::WidgetInfo::labeled(label, true, words));
            let column = place
                .shrink2(Vec2::new(16.0, 0.0))
                .with_max_y(f32::INFINITY);
            let mut inner = ui.new_child(UiBuilder::new().max_rect(column));
            inner.add_space(16.0);
            nothing(&mut inner, column.width(), words);
            inner.add_space(12.0);
            let lines = [(0.5, 16.0), (0.7, 16.0), (0.4, 16.0), (0.6, 16.0)];
            bars(&mut inner, column.width(), &lines);
            ui.add_space(inner.cursor().top() - place.top());
            return;
        };
        let place = Rect::from_min_size(ui.cursor().min, Vec2::new(width, 260.0));
        let forge = self.terms().forge_name();
        let open = format!("Open on {forge}");
        let (title, text) = match &failure {
            Failure::OldServer => (
                "This server is older".to_owned(),
                "It can't read what a pull request changes. Update it to read it here.".to_owned(),
            ),
            Failure::Other(said) if is_rate_limit(said) => {
                (format!("{forge} rate limit reached"), said.clone())
            }
            _ => (
                "Couldn't load the changes".to_owned(),
                super::reason(&failure),
            ),
        };
        let buttons: &[&str] = match failure {
            Failure::OldServer => &[&open],
            _ if !self.around.connected => &[&open],
            _ => &["Try again", &open],
        };
        let blank = Blank {
            icon: "file-diff",
            title: &title,
            text: &text,
            buttons,
        };
        match blank.show(ui, place).map(|index| buttons[index]) {
            Some("Try again") => self.asks.push(Ask::Changes(Need::Again)),
            Some(_) => self.open_files_page(),
            None => {}
        }
        ui.add_space(place.height());
    }

    /// Its page on its forge.
    fn open_files_page(&mut self) {
        let address = self.reader.origin.address.clone();
        self.reader.wish(&address);
    }

    fn changes(&mut self, ui: &mut Ui, changes: &Changes, width: f32) {
        let id = self.around.id.with("changes");
        let behind = self.is_behind(changes);
        if let Some(text) = self.old_words(changes) {
            let again = changes.failure.is_some() && self.around.connected;
            if self.note(ui, id.with("old"), &text, again.then_some("Retry"), width) {
                self.asks.push(Ask::Changes(Need::Again));
            }
        }
        let notes = self.notes(changes);
        if !changes.raw.is_empty() {
            self.raw_patch(ui, id, &changes.raw, width);
        } else if changes.files.is_empty() && !changes.more() {
            in_view::follow(ui, |ui| self.left_notes(ui, changes, &notes, width));
            if changes.full || changes.stopped {
                self.rest(ui, changes, width);
            } else if !behind {
                let words = format!("This {} has no file changes.", self.all_of());
                self.words_in(ui, &words, width);
            }
            return;
        }
        let look = self.around.code.look;
        let viewed = self.viewed();
        let (places, tests) = self.view.code.files(changes, look, viewed);
        let mut list = width;
        if look.tree && !changes.files.is_empty() {
            let wide = (width * 0.4).clamp(160.0, 256.0).round();
            list -= wide;
            // It stays in view beside the files, whatever of them shows.
            let view = ui.clip_rect();
            let top = ui.cursor().top().max(view.top());
            let right = ui.max_rect().left() + width;
            let place = Rect::from_min_max(
                Pos2::new(right - wide, top),
                Pos2::new(right, view.bottom()),
            );
            if place.height() > 2.0 * TREE_ROW {
                self.file_tree(ui, changes, &places, place);
            }
        }
        let min = ui.cursor().min;
        let column = Rect::from_min_size(min, Vec2::new(list, f32::INFINITY));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(column));
        inner.shrink_clip_rect(Rect::everything_left_of(min.x + list));
        in_view::follow(&mut inner, |ui| {
            self.left_notes(ui, changes, &notes, list);
        });
        self.files(&mut inner, changes, &places, &notes, list);
        self.end_drag(ui);
        if look.hide_tests && tests > 0 {
            let words = format!("{} hidden", plural(tests as u64, "test file"));
            self.words_in(&mut inner, &words, list);
        }
        self.rest(&mut inner, changes, list);
        ui.add_space(inner.cursor().top() - min.y);
    }

    /// What is said of the files that show when they may not be those of now.
    fn old_words(&self, changes: &Changes) -> Option<String> {
        let connected = self.around.connected;
        let failed = changes.failure.as_ref().map(|failure| {
            let why = super::reason(failure);
            // The forge's own words may have no full stop.
            let why = why.trim_end_matches('.');
            format!("Could not refresh, so these may be old. {why}.")
        });
        if !self.is_behind(changes) {
            return failed;
        }
        let of = changes.came_for().map_or("other commits", short);
        let words = match failed {
            None if connected => format!(
                "These files are of {of}. Those of the new commits are on their way: no line can be \
                 chosen until they are read."
            ),
            _ => format!(
                "These files are of {of}: no line can be chosen until those of the new commits are \
                 read{}.",
                if connected {
                    ""
                } else {
                    ", once the server is back"
                }
            ),
        };
        Some(failed.map_or(words.clone(), |failed| format!("{failed} {words}")))
    }

    /// Whether the next page is to be asked for, by whoever wants it.
    pub(super) fn takes_more(&self, changes: &Changes) -> bool {
        changes.more()
            && changes.more_failed.is_none()
            && !changes.loading()
            && !self.is_behind(changes)
    }

    /// What follows the files that were read. Nothing of it is asked for old ones.
    fn rest(&mut self, ui: &mut Ui, changes: &Changes, width: f32) {
        let id = self.around.id.with("rest");
        let connected = self.around.connected;
        let forge = self.terms().forge_name();
        let open = format!("Open on {forge}");
        if let Some(failure) = &changes.more_failed {
            let text = format!(
                "The rest of this diff could not be loaded. {}",
                super::reason(failure)
            );
            let again = connected && !self.is_behind(changes);
            if self.note(ui, id, &text, again.then_some("Retry"), width) {
                self.asks.push(Ask::Changes(Need::More));
            }
        } else if changes.full {
            let text = format!(
                "{} are as much of one diff as Pluto keeps. The rest is on {forge}.",
                plural(changes.files.len() as u64, "file"),
            );
            if self.note(ui, id, &text, Some(&open), width) {
                self.open_files_page();
            }
        } else if changes.stopped {
            let text = format!(
                "{forge} said that more files follow, and sent none. Look for the rest there."
            );
            if self.note(ui, id, &text, Some(&open), width) {
                self.open_files_page();
            }
        } else if changes.more() && !connected {
            let words = "The rest of the files is read once the server is back.";
            self.words_in(ui, words, width);
        } else if changes.more() {
            let near = ui.cursor().top() <= ui.clip_rect().bottom() + NEAR;
            if near && self.takes_more(changes) {
                self.asks.push(Ask::Changes(Need::More));
            }
            self.words_in(ui, "Loading more files...", width);
        }
    }

    fn note(&mut self, ui: &mut Ui, id: Id, text: &str, button: Option<&str>, width: f32) -> bool {
        let notice = Notice {
            icon: "triangle-alert",
            color: AMBER,
            text,
            button,
        };
        let min = ui.cursor().min + Vec2::new(12.0, 8.0);
        let column = Rect::from_min_size(min, Vec2::new(width - 24.0, f32::INFINITY));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(column));
        let pressed = notice.show(&mut inner, id, width - 24.0);
        ui.add_space(inner.cursor().top() + 8.0 - ui.cursor().top());
        pressed
    }

    fn words_in(&self, ui: &mut Ui, words: &str, width: f32) {
        let min = ui.cursor().min + Vec2::new(16.0, 12.0);
        let column = Rect::from_min_size(min, Vec2::new(width - 32.0, f32::INFINITY));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(column));
        nothing(&mut inner, width - 32.0, words);
        ui.add_space(inner.cursor().top() + 12.0 - ui.cursor().top());
    }

    /// A patch that nothing here understands, as it came.
    fn raw_patch(&mut self, ui: &mut Ui, id: Id, lines: &[String], width: f32) {
        const PART: usize = 32;
        let words = "Unsupported diff format. Showing raw patch.";
        self.note(ui, id.with("raw"), words, None, width);
        let line = diff_panel::code_line_height();
        let count = lines.len().div_ceil(PART);
        let of = |part: usize| &lines[part * PART..lines.len().min((part + 1) * PART)];
        let guess = |part: usize| Guess {
            height: of(part).len() as f32 * line,
            stops: false,
        };
        in_view::column(
            ui,
            count,
            |part| id.with(("raw", part)),
            guess,
            |ui, part| {
                for text in of(part) {
                    let size = Vec2::new(width, line);
                    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
                    let row = row.shrink2(Vec2::new(16.0, 0.0));
                    widgets::text_in(ui, row, text, theme::code_font(), theme::foreground());
                }
            },
        );
    }

    /// The files as the folders that they are in, beside their diffs.
    fn file_tree(&mut self, ui: &mut Ui, changes: &Changes, places: &[usize], rect: Rect) {
        let id = self.around.id.with("file tree");
        let look = self.around.code.look;
        let border = Stroke::new(1.0, theme::alpha(theme::border(), 0.6));
        ui.painter()
            .vline(rect.left() + 0.5, rect.y_range(), border);
        let rows = self.view.code.tree(changes, places, look);
        let head = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 28.0));
        let mut line = Line::new(head.shrink2(Vec2::new(12.0, 0.0)));
        let folders = rows.iter().any(|row| row.directory);
        let mut fold = false;
        if folders && let Some(place) = line.take_right(24.0, 24.0, 4.0) {
            let (icon, name) = match self.view.code.collapsed.is_empty() {
                true => ("chevrons-down-up", "Collapse all folders"),
                false => ("chevrons-up-down", "Expand all folders"),
            };
            let muted = theme::muted_foreground();
            let own = id.with("folders");
            let button = widgets::icon_button(ui, place, own, icon, 14.0, muted, name);
            show_focus(ui, &button, place, 6);
            fold = button.clicked() && !held(ui);
        }
        let medium = font(12.0, Weight::Medium);
        line.text(ui, "Files", medium, theme::foreground(), 8.0);
        let small = font(12.0, Weight::Regular);
        let count = places.len().to_string();
        line.text(ui, &count, small, theme::muted_foreground(), 0.0);

        let mut below = Rect::from_min_max(head.left_bottom(), rect.max);
        if changes.more() && below.height() > TREE_FOOT + 2.0 * TREE_ROW {
            let (rows, foot) = below.split_top_bottom_at_y(below.bottom() - TREE_FOOT);
            ui.painter().hline(foot.x_range(), foot.top() + 0.5, border);
            let label = match &changes.more_failed {
                _ if changes.loading_more() => "Loading more files...",
                Some(_) => "Retry",
                None => "Load more files",
            };
            let button = Act {
                id: id.with("more"),
                icon: None,
                label,
                or: "",
                enabled: self.around.connected && !changes.loading(),
            };
            let foot = foot.shrink(8.0);
            let mut own = ui.new_child(UiBuilder::new().id_salt(id.with("foot")).max_rect(foot));
            let pressed = acts(&mut own, foot.width(), Align::Center, &[button]);
            if pressed[0].now {
                self.asks.push(Ask::Changes(Need::More));
            }
            below = rows;
        }
        let mut outer = ui.new_child(UiBuilder::new().id_salt(id).max_rect(below));
        outer.shrink_clip_rect(below);
        let guides = outer.rect_contains_pointer(below);
        let selected = self.view.code.selected.clone();
        let mut pressed = None;
        let area = ScrollArea::vertical()
            .id_salt("tree")
            .auto_shrink([false, false]);
        let shown = area.show(&mut outer, |ui| {
            in_view::follow(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                // A path may come twice.
                let key = |at: usize| id.with((at, &rows[at].path));
                let guess = |_| Guess {
                    height: TREE_ROW,
                    stops: true,
                };
                in_view::column(ui, rows.len(), key, guess, |ui, at| {
                    let row = &rows[at];
                    let size = Vec2::new(below.width(), TREE_ROW);
                    let (place, _) = ui.allocate_exact_size(size, Sense::hover());
                    let item = place.with_min_x(place.left() + 12.0);
                    let item = item.with_max_x(place.right() - 10.0);
                    let own = key(at).with("row");
                    let response = ui.interact(item, own, Sense::click());
                    let name = one_line(&row.path);
                    let kind = match row.directory {
                        true => egui::WidgetType::CollapsingHeader,
                        false => egui::WidgetType::Button,
                    };
                    let info = || egui::WidgetInfo::selected(kind, true, row.open, &name);
                    response.widget_info(info);
                    let on = !row.directory && selected.as_ref() == Some(&row.path);
                    row.show(ui, item, &response, on, guides);
                    show_focus(ui, &response, item, 5);
                    if response.on_hover_text(&name).clicked() {
                        pressed = Some(at);
                    }
                });
                ui.add_space(8.0);
            });
        });
        in_view::keep_in_place(ui.ctx(), shown.id);
        let code = &mut self.view.code;
        if fold {
            let all = std::mem::take(&mut code.collapsed).is_empty();
            if all {
                let all = rows.iter().filter(|row| row.directory);
                code.collapsed = all.map(|row| row.path.clone()).collect();
            }
            code.folds += 1;
        }
        let Some(row) = pressed.map(|at: usize| &rows[at]) else {
            return;
        };
        if row.directory {
            if !code.collapsed.remove(&row.path) {
                code.collapsed.insert(row.path.clone());
            }
            code.folds += 1;
            return;
        }
        let of = |place: &&usize| changes.files[**place].path() == row.path;
        if let Some(place) = places.iter().find(of) {
            let key = &changes.files[*place].key;
            code.set_open(key.clone(), true);
            code.reveal(key);
            code.selected = Some(row.path.clone());
            ui.ctx().request_repaint();
        }
    }
}
