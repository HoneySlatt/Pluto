//! Where groups and their members stand in a section (`threadSort.ts`, `adjacentGroupMembers`),
//! and the keys that put them where the user drops them (`planSidebarGroupMove`,
//! `planSidebarThreadDrop`).
//!
//! A plan is never trusted on its own: each is checked against [`arrange`], the order the list
//! itself uses, and a wider one is tried when it falls short.

use std::collections::{HashMap, HashSet};

use super::Section;
use crate::model::Thread;
use crate::order_keys;
use crate::timeline::parse_time;

/// What a section lists: a thread on its own, or a group's members together.
#[derive(Clone, Debug)]
pub enum Unit<'a> {
    Thread(&'a Thread),
    Group(Vec<&'a Thread>),
}

impl<'a> Unit<'a> {
    pub fn threads(&self) -> &[&'a Thread] {
        match self {
            Unit::Thread(thread) => std::slice::from_ref(thread),
            Unit::Group(members) => members,
        }
    }
}

/// A key to write on a thread.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyWrite {
    pub thread: String,
    pub key: String,
}

fn millis(iso: Option<&str>) -> Option<i64> {
    iso.and_then(parse_time).map(|at| at.timestamp_millis())
}

fn group_id(thread: &Thread) -> Option<&str> {
    thread.group.as_ref().map(|group| group.id.as_str())
}

/// When a thread came to the Active section (`activeThreadAnchorTimestampMs`).
fn anchor(thread: &Thread) -> i64 {
    let created = millis(Some(&thread.created_at)).unwrap_or(0);
    created.max(millis(thread.unsettled_at.as_deref()).unwrap_or(0))
}

fn own_key(section: Section, thread: &Thread) -> Option<&str> {
    match section {
        Section::Pinned => thread.pin_order_key.as_deref(),
        _ => thread.active_order_key.as_deref(),
    }
}

/// `groupMemberKeys`, for one group: a group stands where its first thread does. A member nobody
/// placed lists below the members created before it, and below those placed before it was
/// created, so that a later move does not take it along.
fn member_keys(section: Section, mut members: Vec<&Thread>) -> HashMap<&str, String> {
    let created = |thread: &Thread| millis(Some(&thread.created_at)).unwrap_or(0);
    members.sort_by_cached_key(|&thread| (created(thread), thread.id.as_str()));
    let Some(first) = members.first() else {
        return HashMap::new();
    };
    let placed: Vec<(&str, i64)> = members
        .iter()
        .filter_map(|thread| {
            // A key saved without a time is older than every member.
            let at = match section {
                Section::Pinned => i64::MIN,
                _ => millis(thread.active_order_at.as_deref()).unwrap_or(i64::MIN),
            };
            Some((own_key(section, thread)?, at))
        })
        .collect();
    let first_place = match own_key(section, first) {
        Some(key) => Some(key.to_owned()),
        None if section == Section::Pinned => None,
        None => Some(order_keys::implied(anchor(first))),
    };
    let mut floor = first_place.clone();
    if own_key(section, first).is_some() {
        floor = placed.iter().map(|(key, _)| (*key).to_owned()).min();
    }
    let mut keys = HashMap::new();
    for (index, thread) in members.iter().enumerate() {
        let own = match index {
            0 => first_place.clone(),
            _ => own_key(section, thread).map(str::to_owned),
        };
        let key = own.or_else(|| {
            let below = placed
                .iter()
                .filter(|(_, at)| *at < created(thread))
                .map(|(key, _)| (*key).to_owned())
                .chain(floor.clone())
                .max()?;
            // This sorts right after `below`, with room on both sides for a later drop.
            floor = Some(format!("{below}n"));
            floor.clone()
        });
        if let Some(key) = key {
            keys.insert(thread.id.as_str(), key);
        }
    }
    keys
}

/// The key each grouped thread of `threads` stands at. `context` holds the group's place while a
/// member is in another section.
fn grouped_keys<'a>(
    section: Section,
    threads: &[&'a Thread],
    context: &[&'a Thread],
) -> HashMap<&'a str, String> {
    let listed: HashSet<&str> = threads.iter().filter_map(|t| group_id(t)).collect();
    let mut groups: HashMap<&str, HashMap<&str, &'a Thread>> = HashMap::new();
    for thread in context.iter().chain(threads) {
        if let Some(group) = group_id(thread).filter(|group| listed.contains(group)) {
            let members = groups.entry(group).or_default();
            members.insert(thread.id.as_str(), thread);
        }
    }
    groups
        .into_values()
        .flat_map(|members| member_keys(section, members.into_values().collect()))
        .collect()
}

/// `placePinnedGroups`: a pinned member keeps the whole group in Pinned. A snoozed or settled
/// member stays where it is.
pub fn follow_pinned<'a>(pinned: &mut Vec<&'a Thread>, active: &mut Vec<&'a Thread>) {
    let groups: HashSet<&str> = pinned.iter().filter_map(|t| group_id(t)).collect();
    if groups.is_empty() {
        return;
    }
    let (mut follow, stay) = std::mem::take(active)
        .into_iter()
        .partition(|t| group_id(t).is_some_and(|group| groups.contains(group)));
    pinned.append(&mut follow);
    *active = stay;
}

/// `sortPinnedThreadsByOrderKey`: placed threads by key, then the others, newest first. A group
/// nobody placed stands where its oldest member would, its members oldest first.
fn sort_pinned(threads: &mut [&Thread]) {
    let grouped = grouped_keys(Section::Pinned, threads, &[]);
    let key_of = |thread: &Thread| match group_id(thread) {
        Some(_) => grouped.get(thread.id.as_str()).cloned(),
        None => thread.pin_order_key.clone(),
    };
    let created = |thread: &Thread| millis(Some(&thread.created_at)).unwrap_or(0);
    let mut oldest: HashMap<&str, i64> = HashMap::new();
    for thread in threads.iter().filter(|thread| key_of(thread).is_none()) {
        if let Some(group) = group_id(thread) {
            let at = oldest.entry(group).or_insert(i64::MAX);
            *at = (*at).min(created(thread));
        }
    }
    threads.sort_by_cached_key(|&thread| {
        let key = key_of(thread);
        let (place, group, at) = match (&key, group_id(thread)) {
            (Some(_), _) => (0, "", 0),
            (None, Some(group)) => (oldest[group], group, created(thread)),
            (None, None) => (created(thread), "", 0),
        };
        let unplaced = key.is_none();
        let place = std::cmp::Reverse(place);
        (unplaced, key, place, group, at, thread.id.as_str())
    });
}

/// The threads of `section` as listed, its groups each in one block. `threads` come in the
/// client's own order, which the threads outside groups keep in Active, Snoozed and Settled.
/// Active and Snoozed list their groups first. `visible` is every thread of the list, whatever
/// its section.
pub fn arrange<'a>(
    section: Section,
    mut threads: Vec<&'a Thread>,
    visible: &[&'a Thread],
) -> Vec<Unit<'a>> {
    if section == Section::Pinned {
        sort_pinned(&mut threads);
    }
    if threads.iter().all(|thread| thread.group.is_none()) {
        return threads.into_iter().map(Unit::Thread).collect();
    }
    if section == Section::Active {
        let keys = grouped_keys(section, &threads, visible);
        threads.sort_by_cached_key(|&thread| match keys.get(thread.id.as_str()) {
            Some(key) => (0, key.as_str(), thread.id.as_str()),
            None => (1, "", ""),
        });
    }
    let mut units: Vec<Unit> = Vec::new();
    let mut blocks: HashMap<&str, usize> = HashMap::new();
    for thread in threads {
        let Some(group) = group_id(thread) else {
            units.push(Unit::Thread(thread));
            continue;
        };
        let at = *blocks.entry(group).or_insert_with(|| {
            units.push(Unit::Group(Vec::new()));
            units.len() - 1
        });
        if let Unit::Group(members) = &mut units[at] {
            members.push(thread);
        }
    }
    if section == Section::Snoozed {
        // The sort is stable: each kind keeps its order.
        units.sort_by_key(|unit| matches!(unit, Unit::Thread(_)));
    }
    units
}

/// The units whose place comes from keys: Active orders its groups by them, and the threads
/// outside groups by its own rule.
fn keyed_units(section: Section, units: &[Unit]) -> Vec<Vec<String>> {
    units
        .iter()
        .filter(|unit| section == Section::Pinned || matches!(unit, Unit::Group(_)))
        .map(|unit| unit.threads().iter().map(|t| t.id.clone()).collect())
        .collect()
}

/// A drop in Pinned or Active, once the thread's section and group are changed.
pub struct Drop<'a> {
    pub section: Section,
    /// The section's threads after the drop, in any order: it only tells where Active lists the
    /// threads outside groups, which a drop does not place.
    pub threads: Vec<&'a Thread>,
    pub visible: Vec<&'a Thread>,
    /// The section's units after the drop, as thread ids: the threads outside groups count in
    /// Pinned only.
    pub wanted: Vec<Vec<String>>,
    /// What was dragged: a thread, or the members that hold their group's place, in order.
    pub moved: Vec<String>,
    /// Whether a whole group was dragged.
    pub whole: bool,
    /// Whether the dragged thread takes a key even where it would list there without one: a pin
    /// without a key goes to the top.
    pub keyed: bool,
    /// The thread that now leads the group the dragged one led, and the key that holds the
    /// group's place.
    pub heir: Option<KeyWrite>,
    pub now: chrono::DateTime<chrono::Utc>,
}

impl<'a> Drop<'a> {
    /// The keys that give the wanted order, the fewest first; `None` when none does.
    pub fn plan(&self) -> Option<Vec<KeyWrite>> {
        let heir: Vec<KeyWrite> = self.heir.iter().cloned().collect();
        let attempts: [&dyn Fn() -> Option<Vec<KeyWrite>>; 4] = [
            &|| Some(heir.clone()),
            &|| self.place(&self.moved, self.whole, &heir),
            &|| self.place(self.home()?, true, &heir),
            &|| self.place_all(),
        ];
        attempts.into_iter().find_map(|attempt| {
            let writes = attempt()?;
            let has_key = |id: &String| writes.iter().any(|write| write.thread == *id);
            let complete = !self.keyed || self.moved.iter().all(has_key);
            (complete && self.listed(&writes) == self.wanted).then_some(writes)
        })
    }

    /// The wanted unit the dragged one is in.
    fn home(&self) -> Option<&Vec<String>> {
        let moved = self.moved.first()?;
        self.wanted.iter().find(|unit| unit.contains(moved))
    }

    /// The section's keyed units once `writes` are applied.
    fn listed(&self, writes: &[KeyWrite]) -> Vec<Vec<String>> {
        let threads = self.apply(writes);
        keyed_units(self.section, &self.arranged(&threads))
    }

    fn arranged<'t>(&'t self, written: &'t HashMap<&str, Thread>) -> Vec<Unit<'t>> {
        let new = |thread: &&'t Thread| written.get(thread.id.as_str()).unwrap_or(thread);
        arrange(
            self.section,
            self.threads.iter().map(new).collect(),
            &self.visible.iter().map(new).collect::<Vec<_>>(),
        )
    }

    fn apply<'w>(&self, writes: &'w [KeyWrite]) -> HashMap<&'w str, Thread> {
        let now = self.now.to_rfc3339();
        writes
            .iter()
            .filter_map(|write| {
                let mut thread = (*self.threads.iter().find(|t| t.id == write.thread)?).clone();
                if self.section == Section::Pinned {
                    thread.pin_order_key = Some(write.key.clone());
                    // A key pins a member that only followed its group.
                    thread.pinned_at.get_or_insert_with(|| now.clone());
                } else {
                    thread.active_order_key = Some(write.key.clone());
                    thread.active_order_at = Some(now.clone());
                }
                Some((write.thread.as_str(), thread))
            })
            .collect()
    }

    /// `ids`, of one wanted unit, keyed in a row between what surrounds them: the units beside
    /// theirs when they hold the place of the `whole`, else their neighbours.
    fn place(&self, ids: &[String], whole: bool, heir: &[KeyWrite]) -> Option<Vec<KeyWrite>> {
        let applied = self.apply(heir);
        let keys = self.keys(&self.arranged(&applied));
        let first = ids.first()?;
        let at = self.wanted.iter().position(|unit| unit.contains(first))?;
        let unit = &self.wanted[at];
        let from = unit.iter().position(|id| id == first)?;
        let lead = |at: Option<usize>| self.wanted.get(at?)?.first();
        // Another member of the group, or the lead of the unit beside it.
        let before = match from {
            0 => lead(at.checked_sub(1)),
            _ => unit.get(from - 1),
        };
        let after = match unit.get(from + ids.len()).filter(|_| !whole) {
            None if whole || from == 0 => lead(Some(at + 1)),
            next => next,
        };
        // A neighbour nobody placed has no key to stand beside.
        let key_of = |id: Option<&String>| match id {
            Some(id) => keys.get(id).map(Some),
            None => Some(None),
        };
        let (before, after) = (key_of(before)?, key_of(after)?);
        let taken: HashSet<&String> = keys.values().collect();
        let mut writes = Vec::with_capacity(ids.len() + heir.len());
        let mut below = self.room_above(before.cloned(), after);
        for id in ids {
            let mut key = order_keys::between(below.as_deref(), after.map(String::as_str))?;
            while taken.contains(&key) {
                key = order_keys::between(Some(&key), after.map(String::as_str))?;
            }
            below = Some(key.clone());
            writes.push(KeyWrite {
                thread: id.clone(),
                key,
            });
        }
        let new = heir.iter().filter(|heir| !ids.contains(&heir.thread));
        writes.extend(new.cloned());
        Some(writes)
    }

    /// Every thread the keys order, keyed anew: for a section with threads nobody placed.
    fn place_all(&self) -> Option<Vec<KeyWrite>> {
        let mut below = self.room_above(None, None);
        self.wanted
            .iter()
            .flatten()
            .map(|id| {
                let key = order_keys::between(below.as_deref(), None)?;
                below = Some(key.clone());
                Some(KeyWrite {
                    thread: id.clone(),
                    key,
                })
            })
            .collect()
    }

    /// At the top of Active, what comes back later still needs room above.
    fn room_above(&self, before: Option<String>, after: Option<&String>) -> Option<String> {
        if before.is_some() || self.section == Section::Pinned {
            return before;
        }
        let newest = order_keys::implied(self.now.timestamp_millis());
        after.is_none_or(|after| newest < *after).then_some(newest)
    }

    /// The key every listed thread stands at.
    fn keys(&self, units: &[Unit]) -> HashMap<String, String> {
        let threads: Vec<&Thread> = units.iter().flat_map(|u| u.threads()).copied().collect();
        let grouped = grouped_keys(self.section, &threads, &self.visible);
        threads
            .iter()
            .filter_map(|thread| {
                let key = match thread.group {
                    Some(_) => grouped.get(thread.id.as_str()).cloned(),
                    None => own_key(self.section, thread).map(str::to_owned),
                };
                Some((thread.id.clone(), key?))
            })
            .collect()
    }
}

/// The key `thread` stands at in `section`, which its heir takes to hold the group's place.
pub fn key_in(
    section: Section,
    threads: &[&Thread],
    visible: &[&Thread],
    thread: &str,
) -> Option<String> {
    grouped_keys(section, threads, visible).remove(thread)
}

#[cfg(test)]
mod tests;
