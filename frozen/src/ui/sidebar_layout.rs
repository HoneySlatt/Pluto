//! What the sidebar lists and where each row goes. It is worked out once and kept until something
//! it depends on changes, so that a frame costs what it shows, however many threads there are.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use pluto_core::thread_groups::order::{Unit, arrange, follow_pinned};
use pluto_core::thread_groups::{self, Section, ThreadGroup};
use pluto_core::thread_tags;
use serde_json::Value;

use crate::app::App;
use crate::model::Thread;
use crate::timeline::parse_time;
use crate::ui::shown_items::RowItems;
use crate::ui::sidebar::{Sections, sections, sort_settled};

/// The client setting that keeps which groups are turned away from how their section starts.
pub(crate) const FOLDS: &str = "plutoTurnedThreadGroups";

/// A card and its margins (`py-0.5`), measured.
pub(crate) const CARD_SLOT: f32 = 83.0;
/// A card's last line, which folds away when it has nothing to say (`sidebarCardHeightRem`).
pub(crate) const CARD_DETAILS: f32 = 18.0;
/// The other rows are 1px apart (`gap-px`).
pub(crate) const LIST_GAP: f32 = 1.0;
/// `h-9`.
pub(crate) const SLIM_HEIGHT: f32 = 36.0;
/// A group's member in Pinned or Active: its title over its branch.
pub(crate) const MEMBER_HEIGHT: f32 = 54.0;

pub(crate) const SECTIONS: [Section; 4] = [
    Section::Pinned,
    Section::Active,
    Section::Snoozed,
    Section::Settled,
];

/// Whether the section is a shelf at the bottom of the list, which folds.
pub(crate) fn is_shelf(section: Section) -> bool {
    matches!(section, Section::Snoozed | Section::Settled)
}

/// What decides the list, besides the threads and the time.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct View {
    /// The one project listed, or all of them.
    scope: Option<String>,
    /// The projects whose threads list elsewhere: the chats'.
    elsewhere: Vec<String>,
    /// Whether groups show.
    grouped: bool,
    hidden_tags: Vec<String>,
    /// The open thread, whose row shows even where its group or its shelf is folded.
    open: Option<String>,
    snoozed_open: bool,
    settled_open: bool,
    folds: Vec<String>,
    /// What the rows show.
    items: RowItems,
    /// The threads of which a terminal runs something, in order, when the rows show it.
    terminals: Vec<String>,
}

impl View {
    /// The height of a row, and the gap under it.
    fn height(&self, section: Section, row: &Row) -> (f32, f32) {
        match (row, is_shelf(section)) {
            (Row::Heading(_), _) | (_, true) => (SLIM_HEIGHT, LIST_GAP),
            // A member keeps its last line, unless nothing can be there.
            (Row::Member { .. }, false) if self.items.any_details() => (MEMBER_HEIGHT, LIST_GAP),
            (Row::Member { .. }, false) => (SLIM_HEIGHT, LIST_GAP),
            // A card holds its margins.
            (Row::Thread(thread), false) => {
                let terminal = self.terminals.binary_search(&thread.id).is_ok();
                let folds = !self.items.has_details(thread, terminal);
                (CARD_SLOT - if folds { CARD_DETAILS } else { 0.0 }, 0.0)
            }
        }
    }
}

/// A group as one section lists it: a group with members in two sections has two headings.
pub(crate) struct Heading {
    pub section: Section,
    pub group: ThreadGroup,
    pub members: Vec<Arc<Thread>>,
    /// Whether the open thread is one of them.
    pub open: bool,
    pub folded: bool,
    /// When all of a snoozed group's members wake together.
    pub wake: Option<String>,
    pub pull_requests: usize,
}

pub(crate) enum Row {
    /// The heading at this place of [`Layout::headings`].
    Heading(usize),
    Thread(Arc<Thread>),
    Member {
        thread: Arc<Thread>,
        heading: usize,
        /// The group's last row, where its line ends.
        last: bool,
    },
}

pub(crate) struct Entry {
    pub row: Row,
    /// From the top of its block.
    pub top: f32,
    /// Without the gap under it.
    pub height: f32,
}

impl Entry {
    pub(crate) fn thread(&self) -> Option<&Arc<Thread>> {
        match &self.row {
            Row::Heading(_) => None,
            Row::Thread(thread) | Row::Member { thread, .. } => Some(thread),
        }
    }
}

/// The rows of one section.
#[derive(Default)]
pub(crate) struct Block {
    pub entries: Vec<Entry>,
    pub height: f32,
    /// How many threads the section holds, folded ones included.
    pub threads: usize,
}

impl Block {
    fn push(&mut self, view: &View, section: Section, row: Row) {
        let (height, gap) = view.height(section, &row);
        self.entries.push(Entry {
            row,
            top: self.height,
            height,
        });
        self.height += height + gap;
    }

    /// The entries that show between `top` and `bottom`, both from the top of the block.
    pub(crate) fn between(&self, top: f32, bottom: f32) -> Range<usize> {
        let first = self.entries.partition_point(|e| e.top + e.height <= top);
        let end = self.entries.partition_point(|e| e.top < bottom);
        first..end.max(first)
    }
}

pub(crate) struct Layout {
    /// In the order of [`SECTIONS`].
    pub blocks: [Block; 4],
    pub headings: Vec<Heading>,
    /// How many threads the tag filter keeps out of the list.
    pub tag_hidden: usize,
    /// Every thread of the list, those in a folded group or shelf included, in the state's order.
    pub listed: Vec<Arc<Thread>>,
    view: View,
    /// The threads it was made from. Holding them makes each address stand for one content: the
    /// state copies a shared thread before it changes it.
    threads: Vec<Arc<Thread>>,
    ungrouped: Ungrouped,
    made: DateTime<Utc>,
    /// The next snooze to end, which moves its thread.
    until: Option<DateTime<Utc>>,
}

/// With groups off, the grouped threads as they read then, by the address of the one each was
/// copied from: a thread keeps its group for the day they are on again. The copies pass from a
/// layout to the next, which copies only what changed.
type Ungrouped = HashMap<usize, Arc<Thread>>;

/// `threadGroupPullRequestCount`: a fork keeps its source's pull requests, so each counts once.
fn pull_requests(members: &[&Thread]) -> usize {
    let links = members
        .iter()
        .flat_map(|thread| crate::ui::thread_pull_requests::visible_links(&thread.pull_requests));
    let keys: HashSet<(String, Option<u64>)> = links
        .map(|link| {
            let repository = link["repository"].as_str().unwrap_or_default();
            (repository.trim().to_lowercase(), link["number"].as_u64())
        })
        .collect();
    keys.len()
}

impl Layout {
    pub(crate) fn new(threads: &[Arc<Thread>], view: View, now: DateTime<Utc>) -> Self {
        Self::after(None, threads, view, now)
    }

    /// The layout that comes after `last`, whose copies it takes over.
    fn after(
        last: Option<&Layout>,
        threads: &[Arc<Thread>],
        view: View,
        now: DateTime<Utc>,
    ) -> Self {
        let mut ungrouped = Ungrouped::new();
        // `last` holds the threads it was made from, so that no other thread has their addresses.
        let mut as_shown = |thread: &Arc<Thread>| {
            if view.grouped || thread.group.is_none() {
                return thread.clone();
            }
            let address = Arc::as_ptr(thread).addr();
            let known = last.and_then(|last| last.ungrouped.get(&address));
            let copy = known.cloned().unwrap_or_else(|| {
                Arc::new(Thread {
                    group: None,
                    ..(**thread).clone()
                })
            });
            ungrouped.insert(address, copy.clone());
            copy
        };
        let hidden =
            thread_tags::hidden_threads(threads.iter().map(Arc::as_ref), &view.hidden_tags);
        let in_view = |thread: &&Arc<Thread>| {
            view.scope
                .as_ref()
                .is_none_or(|id| thread.project_id == *id)
                && !view.elsewhere.contains(&thread.project_id)
                && thread.archived_at.is_none()
                && thread.is_listed()
        };
        let listed: Vec<Arc<Thread>> = threads
            .iter()
            .filter(in_view)
            .filter(|thread| !hidden.contains(thread.id.as_str()))
            .map(&mut as_shown)
            .collect();
        // By address, which costs a fraction of a map by id.
        let mut by_address: Vec<&Arc<Thread>> = listed.iter().collect();
        by_address.sort_unstable_by_key(|thread| Arc::as_ptr(thread));
        let shared = |thread: &Thread| {
            let address = std::ptr::from_ref(thread);
            match by_address.binary_search_by_key(&address, |thread| Arc::as_ptr(thread)) {
                Ok(at) => by_address[at].clone(),
                Err(_) => Arc::new(thread.clone()),
            }
        };
        let grouped = threads.iter().filter(|_| view.grouped);
        let icons = thread_groups::icons(grouped.map(Arc::as_ref));
        let Sections {
            mut pinned,
            mut active,
            snoozed,
            settled,
        } = sections(listed.iter().map(Arc::as_ref), now);
        follow_pinned(&mut pinned, &mut active);
        let visible: Vec<&Thread> = [&pinned, &active, &snoozed, &settled]
            .into_iter()
            .flatten()
            .copied()
            .collect();
        let mut headings = Vec::new();
        let mut parts = [pinned, active, snoozed, settled];
        let blocks = SECTIONS.map(|section| {
            let mut threads = std::mem::take(&mut parts[section as usize]);
            let mut block = Block {
                threads: threads.len(),
                ..Block::default()
            };
            let is_open = |thread: &Thread| view.open.as_ref() == Some(&thread.id);
            match section {
                Section::Settled if !view.settled_open => return block,
                Section::Settled => sort_settled(&mut threads),
                Section::Snoozed if !view.snoozed_open => {
                    if let Some(open) = threads.into_iter().find(|t| is_open(t)) {
                        block.push(&view, section, Row::Thread(shared(open)));
                    }
                    return block;
                }
                _ => {}
            }
            for unit in arrange(section, threads, &visible) {
                let members = match unit {
                    Unit::Thread(thread) => {
                        block.push(&view, section, Row::Thread(shared(thread)));
                        continue;
                    }
                    Unit::Group(members) => members,
                };
                let Some(group) = members.first().and_then(|first| first.group.as_ref()) else {
                    continue;
                };
                let heading = headings.len();
                let folded = section.folds(&group.id, &view.folds);
                let wake = members[0].snoozed_until.as_ref().filter(|wake| {
                    let same = |thread: &&Thread| thread.snoozed_until.as_ref() == Some(*wake);
                    section == Section::Snoozed && members.iter().all(same)
                });
                headings.push(Heading {
                    section,
                    group: match icons.get(group.id.as_str()) {
                        Some(icon) => group.edited(&group.name, Some((*icon).clone())),
                        None => group.clone(),
                    },
                    open: members.iter().any(|thread| is_open(thread)),
                    folded,
                    wake: wake.cloned(),
                    pull_requests: pull_requests(&members),
                    members: members.iter().map(|thread| shared(thread)).collect(),
                });
                block.push(&view, section, Row::Heading(heading));
                let shown: Vec<&Thread> = members
                    .into_iter()
                    .filter(|thread| !folded || is_open(thread))
                    .collect();
                let count = shown.len();
                for (index, thread) in shown.into_iter().enumerate() {
                    let row = Row::Member {
                        thread: shared(thread),
                        heading,
                        last: index + 1 == count,
                    };
                    block.push(&view, section, row);
                }
            }
            block
        });
        let until = listed
            .iter()
            .filter_map(|thread| parse_time(thread.snoozed_until.as_deref()?))
            .filter(|wake| *wake > now)
            .min();
        Self {
            blocks,
            headings,
            tag_hidden: threads
                .iter()
                .filter(in_view)
                .filter(|t| hidden.contains(t.id.as_str()))
                .count(),
            listed,
            threads: threads.to_vec(),
            ungrouped,
            made: now,
            until,
            view,
        }
    }

    /// Whether it still says what `view` shows of its threads.
    fn shows(&self, view: &View, now: DateTime<Utc>) -> bool {
        self.view == *view && self.made <= now && self.until.is_none_or(|until| now < until)
    }

    fn is_made_from(&self, threads: &[Arc<Thread>]) -> bool {
        self.threads.len() == threads.len()
            && self
                .threads
                .iter()
                .zip(threads)
                .all(|(mine, current)| Arc::ptr_eq(mine, current))
    }

    pub(crate) fn items(&self) -> RowItems {
        self.view.items
    }

    pub(crate) fn block(&self, section: Section) -> &Block {
        &self.blocks[section as usize]
    }

    /// The threads of the rows shown, from the top.
    pub(crate) fn threads(&self) -> impl Iterator<Item = &Arc<Thread>> {
        let entries = self.blocks.iter().flat_map(|block| &block.entries);
        entries.filter_map(Entry::thread)
    }

    /// The heading of `group` in `section`.
    pub(crate) fn heading(&self, section: Section, group: &str) -> Option<&Heading> {
        self.headings
            .iter()
            .find(|heading| heading.section == section && heading.group.id == group)
    }
}

impl App {
    /// What the sidebar would list now, with or without the chats.
    fn sidebar_view(&self, chats: bool) -> View {
        let config = &self.state.config;
        let elsewhere = self.state.projects.iter().filter(|p| self.is_chats(p));
        let items = self.row_items();
        let mut terminals: Vec<String> = match items.terminals {
            true => self.running_terminals().cloned().collect(),
            false => Vec::new(),
        };
        terminals.sort_unstable();
        View {
            scope: self.scoped_project().map(|project| project.id.clone()),
            elsewhere: match chats {
                true => Vec::new(),
                false => elsewhere.map(|project| project.id.clone()).collect(),
            },
            grouped: thread_groups::enabled(config),
            hidden_tags: match thread_tags::hiding(config) {
                true => thread_tags::hidden_tags(config),
                false => Vec::new(),
            },
            open: self.selected.clone(),
            snoozed_open: self.snoozed_expanded,
            settled_open: self.settled_expanded,
            folds: self.thread_group_folds(),
            items,
            terminals,
        }
    }

    /// The thread of each terminal that runs something.
    pub(crate) fn running_terminals(&self) -> impl Iterator<Item = &String> {
        let terminals = self.terminal_metadata.iter();
        let running = terminals.filter(|(_, terminal)| terminal["hasRunningSubprocess"] == true);
        running.map(|((thread, _), _)| thread)
    }

    pub(crate) fn thread_group_folds(&self) -> Vec<String> {
        let saved = self.client_settings[FOLDS].as_array();
        let folds = saved.into_iter().flatten().filter_map(Value::as_str);
        folds.map(str::to_owned).collect()
    }

    /// The sidebar's rows, made again only when something moved.
    pub(crate) fn sidebar_layout(&mut self) -> Arc<Layout> {
        let view = self.sidebar_view(false);
        let threads = &self.state.threads;
        let stamp = threads.stamp();
        let same_list = self.organize.layout_stamp == stamp;
        let layout = match self.organize.layout.take() {
            Some(kept)
                if kept.shows(&view, self.now) && (same_list || kept.is_made_from(threads)) =>
            {
                kept
            }
            last => Arc::new(Layout::after(last.as_deref(), threads, view, self.now)),
        };
        self.organize.layout = Some(layout.clone());
        self.organize.layout_stamp = stamp;
        layout
    }

    /// `orderedThreads`: pinned, active, then the shelves as rendered, the chats among them.
    pub(crate) fn ordered_sidebar_threads(&self) -> Vec<String> {
        let layout = Layout::new(&self.state.threads, self.sidebar_view(true), self.now);
        layout.threads().map(|thread| thread.id.clone()).collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    pub(crate) fn now() -> DateTime<Utc> {
        parse_time("2026-12-24T12:00:00.000Z").unwrap()
    }

    fn at(hour: u32) -> String {
        format!("2026-12-24T{hour:02}:00:00.000Z")
    }

    pub(crate) fn thread(id: &str, hour: u32, fields: Value) -> Arc<Thread> {
        let mut raw = json!({"id": id, "projectId": "p", "createdAt": at(hour)});
        let given = fields.as_object().unwrap().clone();
        raw.as_object_mut().unwrap().extend(given);
        Arc::new(serde_json::from_value(raw).unwrap())
    }

    fn holds(layout: &Layout, threads: &[Arc<Thread>], view: &View, now: DateTime<Utc>) -> bool {
        layout.shows(view, now) && layout.is_made_from(threads)
    }

    pub(crate) fn group(id: &str) -> Value {
        json!({"id": id, "name": id.to_uppercase()})
    }

    fn view() -> View {
        view_with(&[])
    }

    /// Every section open, and `folds`.
    pub(crate) fn view_with(folds: &[&str]) -> View {
        View {
            grouped: true,
            snoozed_open: true,
            settled_open: true,
            folds: folds.iter().map(|fold| (*fold).to_owned()).collect(),
            ..View::default()
        }
    }

    /// Each block's rows: `[B 2]` a heading and its count, `[B 2-]` folded, `b1` a thread,
    /// `>b1` a member, `>b1.` a group's last one.
    pub(crate) fn read(threads: &[Arc<Thread>], view: View) -> [String; 4] {
        let layout = Layout::new(threads, view, now());
        layout.blocks.each_ref().map(|block| {
            let rows = block.entries.iter().map(|entry| match &entry.row {
                Row::Heading(index) => {
                    let heading = &layout.headings[*index];
                    let folded = if heading.folded { "-" } else { "" };
                    format!("[{} {}{folded}]", heading.group.name, heading.members.len())
                }
                Row::Thread(thread) => thread.id.clone(),
                Row::Member { thread, last, .. } => {
                    format!(">{}{}", thread.id, if *last { "." } else { "" })
                }
            });
            rows.collect::<Vec<_>>().join(" ")
        })
    }

    fn sample() -> Vec<Arc<Thread>> {
        let settled = |hour| json!({"settledOverride": "settled", "settledAt": at(hour)});
        let with_group = |mut fields: Value, id: &str| {
            fields["group"] = group(id);
            fields
        };
        vec![
            thread("loose", 9, json!({})),
            thread("a1", 1, with_group(json!({}), "a")),
            thread(
                "a2",
                2,
                with_group(json!({"pinnedAt": at(3), "pinOrderKey": "m"}), "a"),
            ),
            thread("b1", 3, with_group(json!({}), "b")),
            thread("b2", 4, with_group(json!({}), "b")),
            thread(
                "b3",
                5,
                with_group(json!({"snoozedAt": at(11), "snoozedUntil": at(20)}), "b"),
            ),
            thread("b4", 6, with_group(settled(10), "b")),
            thread("done", 7, settled(11)),
        ]
    }

    #[test]
    fn groups_list_in_each_section_their_threads_are_in() {
        let threads = sample();
        assert_eq!(
            read(&threads, view()),
            [
                // A pinned member keeps the group together in Pinned.
                "[A 2] >a2 >a1.",
                "[B 2] >b1 >b2. loose",
                // The shelves' groups start folded.
                "[B 1-]",
                "done [B 1-]",
            ]
        );
        let folds = View {
            folds: vec!["b".into(), "settled:b".into()],
            ..view()
        };
        assert_eq!(
            read(&threads, folds.clone()),
            [
                "[A 2] >a2 >a1.",
                "[B 2-] loose",
                "[B 1-]",
                "done [B 1] >b4."
            ]
        );
        // The open thread shows in a folded group.
        let open = View {
            open: Some("b2".into()),
            ..folds
        };
        assert_eq!(read(&threads, open)[1], "[B 2-] >b2. loose");
    }

    #[test]
    fn groups_off_list_every_thread_on_its_own() {
        let off = View {
            grouped: false,
            ..view()
        };
        assert_eq!(
            read(&sample(), off),
            ["a2", "loose b2 b1 a1", "b3", "done b4"]
        );
    }

    #[test]
    fn with_groups_off_only_a_changed_thread_is_copied_again() {
        let off = || View {
            grouped: false,
            ..view()
        };
        let find = |layout: &Layout, id: &str| -> Arc<Thread> {
            let shown = layout.listed.iter().find(|thread| thread.id == id);
            shown.unwrap().clone()
        };
        let mut threads = sample();
        let first = Layout::new(&threads, off(), now());
        Arc::make_mut(&mut threads[1]).title = "Renamed".into();
        let second = Layout::after(Some(&first), &threads, off(), now());
        assert!(Arc::ptr_eq(&find(&first, "b1"), &find(&second, "b1")));
        let renamed = find(&second, "a1");
        assert_eq!((renamed.title.as_str(), &renamed.group), ("Renamed", &None));
        // Their groups come back with the setting.
        let on = Layout::after(Some(&second), &threads, view(), now());
        assert!(find(&on, "b1").group.is_some());
    }

    #[test]
    fn closed_shelves_show_the_open_snoozed_thread_alone() {
        let closed = View {
            snoozed_open: false,
            settled_open: false,
            open: Some("b3".into()),
            ..view()
        };
        let threads = sample();
        let rows = read(&threads, closed.clone());
        assert_eq!((rows[2].as_str(), rows[3].as_str()), ("b3", ""));
        let layout = Layout::new(&threads, closed, now());
        assert_eq!(layout.block(Section::Settled).threads, 2);
    }

    #[test]
    fn the_filters_leave_threads_out_and_count_the_tagged_ones() {
        let mut threads = sample();
        threads.push(thread("other", 8, json!({"projectId": "q"})));
        threads.push(thread(
            "tagged",
            8,
            json!({"tags": ["later"], "group": group("b")}),
        ));
        threads.push(thread("chat", 8, json!({"projectId": "chats"})));
        let filtered = View {
            scope: Some("p".into()),
            elsewhere: vec!["chats".into()],
            hidden_tags: vec!["later".into()],
            ..view()
        };
        assert_eq!(read(&threads, filtered.clone())[1], "[B 2] >b1 >b2. loose");
        assert_eq!(Layout::new(&threads, filtered, now()).tag_hidden, 1);
        let all = View {
            elsewhere: vec!["chats".into()],
            ..view()
        };
        assert_eq!(read(&threads, all)[1], "[B 3] >b1 >b2 >tagged. loose other");
    }

    #[test]
    fn a_heading_carries_what_its_members_share() {
        let icon = json!({"kind": "emoji", "emoji": "🚀"});
        let link = |number: u32| json!({"repository": "r", "number": number});
        let mut iconic = group("g");
        iconic["icon"] = icon.clone();
        let snoozed = |links: Value, group: Value, until: u32| json!({"group": group, "snoozedUntil": at(until), "pullRequests": links});
        let mut threads = vec![
            thread("one", 1, snoozed(json!([link(1), link(2)]), group("g"), 20)),
            thread("two", 2, snoozed(json!([link(1)]), iconic, 20)),
        ];
        let layout = Layout::new(&threads, view(), now());
        let heading = layout.heading(Section::Snoozed, "g").unwrap();
        assert_eq!(heading.group.icon(), Some(&icon));
        assert_eq!(heading.pull_requests, 2);
        assert_eq!(heading.wake.as_deref(), Some(at(20).as_str()));
        assert!(layout.heading(Section::Active, "g").is_none());

        threads.push(thread("three", 3, snoozed(json!([]), group("g"), 21)));
        let layout = Layout::new(&threads, view(), now());
        assert_eq!(
            layout.headings[0].wake, None,
            "they no longer wake together"
        );
    }

    #[test]
    fn rows_follow_each_other_and_only_those_in_sight_are_found() {
        let layout = Layout::new(&sample(), view(), now());
        for block in &layout.blocks {
            let mut bottom = 0.0;
            for entry in &block.entries {
                assert!((0.0..=LIST_GAP).contains(&(entry.top - bottom)));
                bottom = entry.top + entry.height;
            }
            assert!((0.0..=LIST_GAP).contains(&(block.height - bottom)));
        }
        let active = layout.block(Section::Active);
        assert_eq!(active.between(0.0, active.height), 0..4);
        assert_eq!(active.between(-50.0, -10.0), 0..0);
        // From inside the first member to the top edge of the second.
        assert_eq!(active.between(40.0, active.entries[2].top), 1..2);
        assert_eq!(active.between(active.height, active.height + 9.0), 4..4);
        assert_eq!(Block::default().between(0.0, 100.0), 0..0);
    }

    #[test]
    fn a_layout_is_kept_until_something_it_shows_moves() {
        let mut threads = sample();
        let layout = Layout::new(&threads, view(), now());
        assert!(holds(&layout, &threads, &view(), now()));
        assert!(holds(
            &layout,
            &threads,
            &view(),
            now() + chrono::Duration::hours(7)
        ));
        // A snooze ends, the clock goes back, a view changes, a thread changes or goes.
        assert!(!holds(
            &layout,
            &threads,
            &view(),
            now() + chrono::Duration::hours(8)
        ));
        assert!(!holds(
            &layout,
            &threads,
            &view(),
            now() - chrono::Duration::hours(1)
        ));
        assert!(!holds(&layout, &threads, &View::default(), now()));
        Arc::make_mut(&mut threads[0]).title = "Renamed".into();
        assert!(!holds(&layout, &threads, &view(), now()));
        let threads = &sample()[1..];
        assert!(!holds(&layout, threads, &view(), now()));
    }
}
