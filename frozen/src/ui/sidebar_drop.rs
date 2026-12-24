//! Drops among groups (`resolveSidebarDropTarget`, `planSidebarThreadDrop`,
//! `planSidebarGroupMove`): where a dragged row or heading lands in Pinned or Active, and what the
//! server is asked for. A thread dropped under a heading or between a group's members joins the
//! group there; dropped anywhere else, it leaves its own. A heading moves its whole group within
//! its section.
//!
//! In Active, groups list above the other threads, which keep the client's own order: a thread
//! out of groups has no place to choose there.

use std::collections::HashSet;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use pluto_core::order_keys;
use pluto_core::thread_groups::order::{Drop, KeyWrite, key_in};
use pluto_core::thread_groups::{Section, ThreadGroup, set_command};
use serde_json::{Value, json};

use crate::model::{Thread, command};
use crate::ui::organize::Step;
use crate::ui::sidebar_layout::{Heading, Layout, Row};

/// How far down a heading or a card in Pinned a drop still lands above it.
const ABOVE: f32 = 0.35;

/// What is dragged.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Dragged {
    Thread(String),
    /// A group, by its heading in Pinned or Active.
    Group(String),
}

/// Where a drop lands. What is dragged is not counted among its new neighbours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    /// In the group of the heading at `heading`, above its member at `index`.
    Inside { heading: usize, index: usize },
    /// Out of any group, above the unit at this index: a thread on its own, or a group. Active
    /// counts its groups only.
    Beside(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Landing {
    pub section: Section,
    pub place: Place,
    /// Where the insertion line goes, from the top of the section's block; none where the
    /// client's own order places the thread.
    pub mark: Option<f32>,
}

/// A row on its own, or a heading and the members it lists, folded ones included.
struct Unit<'a> {
    heading: Option<&'a Heading>,
    threads: Vec<&'a Arc<Thread>>,
    top: f32,
    bottom: f32,
}

fn units(layout: &Layout, section: Section) -> Vec<Unit<'_>> {
    let mut units: Vec<Unit> = Vec::new();
    for entry in &layout.block(section).entries {
        let bottom = entry.top + entry.height;
        match &entry.row {
            Row::Heading(heading) => {
                let heading = &layout.headings[*heading];
                units.push(Unit {
                    heading: Some(heading),
                    threads: heading.members.iter().collect(),
                    top: entry.top,
                    bottom,
                });
            }
            Row::Member { .. } => {
                if let Some(unit) = units.last_mut() {
                    unit.bottom = bottom;
                }
            }
            Row::Thread(thread) => units.push(Unit {
                heading: None,
                threads: vec![thread],
                top: entry.top,
                bottom,
            }),
        }
    }
    units
}

fn ids(threads: &[&Arc<Thread>]) -> Vec<String> {
    threads.iter().map(|thread| thread.id.clone()).collect()
}

/// Where `dragged` lands at `y`, from the top of the section's block. `None` where a drop would
/// change nothing by its place, or is not allowed.
pub(crate) fn landing(
    layout: &Layout,
    section: Section,
    dragged: &Dragged,
    y: f32,
) -> Option<Landing> {
    match dragged {
        Dragged::Group(id) => group_landing(layout, section, id, y),
        Dragged::Thread(id) => thread_landing(layout, section, id, y),
    }
}

fn group_landing(layout: &Layout, section: Section, id: &str, y: f32) -> Option<Landing> {
    let units: Vec<Unit> = units(layout, section)
        .into_iter()
        .filter(|unit| section == Section::Pinned || unit.heading.is_some())
        .collect();
    let of_group = |unit: &Unit| unit.heading.is_some_and(|heading| heading.group.id == id);
    let own = units.iter().position(of_group)?;
    let middle = |unit: &Unit| (unit.top + unit.bottom) / 2.0;
    let others = || units.iter().filter(|unit| !of_group(unit));
    let index = others().filter(|unit| middle(unit) < y).count();
    if index == own {
        return None;
    }
    let mark = match others().nth(index) {
        Some(below) => below.top,
        None => others().next_back()?.bottom,
    };
    Some(Landing {
        section,
        place: Place::Beside(index),
        mark: Some(mark),
    })
}

fn thread_landing(layout: &Layout, section: Section, id: &str, y: f32) -> Option<Landing> {
    let land = |place: Place, mark: Option<f32>| {
        Some(Landing {
            section,
            place,
            mark,
        })
    };
    let units = units(layout, section);
    // The units above `y`, without one that only held the dragged thread.
    let beside = |y: f32| {
        let stays = |unit: &&Unit| unit.threads.iter().any(|thread| thread.id != id);
        let counted = |unit: &&Unit| section == Section::Pinned || unit.heading.is_some();
        let above = |unit: &&Unit| unit.top < y;
        Place::Beside(
            units
                .iter()
                .filter(stays)
                .filter(counted)
                .filter(above)
                .count(),
        )
    };
    let entries = &layout.block(section).entries;
    let started = entries.partition_point(|entry| entry.top <= y);
    let Some(entry) = started.checked_sub(1).map(|at| &entries[at]) else {
        return land(beside(y), (section == Section::Pinned).then_some(0.0));
    };
    let bottom = entry.top + entry.height;
    let above = y < entry.top + entry.height * ABOVE;
    let (heading, index, mark) = match &entry.row {
        Row::Thread(thread) if thread.id == id => return None,
        Row::Thread(_) if section == Section::Active => return land(beside(y), None),
        Row::Thread(_) | Row::Heading(_) if above && section == Section::Pinned => {
            return land(beside(entry.top), Some(entry.top));
        }
        Row::Thread(_) => return land(beside(bottom), Some(bottom)),
        // The member shown under a folded heading is the open thread: its neighbours are hidden.
        Row::Heading(heading) | Row::Member { heading, .. } if layout.headings[*heading].folded => {
            (*heading, usize::MAX, bottom)
        }
        Row::Heading(heading) => (*heading, 0, bottom),
        Row::Member { thread, .. } if thread.id == id => return None,
        Row::Member {
            heading, thread, ..
        } => {
            let members = &layout.headings[*heading].members;
            let member = members.iter().position(|member| member.id == thread.id)?;
            let lower = y >= entry.top + entry.height / 2.0;
            let mark = if lower { bottom } else { entry.top };
            (*heading, member + usize::from(lower), mark)
        }
    };
    let members = &layout.headings[heading].members;
    let own = members.iter().position(|member| member.id == id);
    if layout.headings[heading].folded && own.is_some() {
        return None;
    }
    let others = members.len() - usize::from(own.is_some());
    // The members above, without the dragged one.
    let index = match own {
        Some(own) if own < index => index - 1,
        _ => index.min(others),
    };
    if own == Some(index) {
        return None;
    }
    land(Place::Inside { heading, index }, Some(mark))
}

/// What the server lets this client write.
#[derive(Clone, Copy)]
pub(crate) struct Allowed {
    pub pin: bool,
    pub order_pinned: bool,
    pub order_active: bool,
}

/// One section after the drop, against the order it should have.
struct After<'a> {
    section: Section,
    threads: Vec<&'a Thread>,
    visible: Vec<&'a Thread>,
}

impl<'a> After<'a> {
    fn drop(&self, wanted: Vec<Vec<String>>, now: DateTime<Utc>) -> Drop<'a> {
        Drop {
            section: self.section,
            threads: self.threads.clone(),
            visible: self.visible.clone(),
            wanted,
            moved: Vec::new(),
            whole: false,
            keyed: false,
            heir: None,
            now,
        }
    }
}

/// The command that writes a key, by what its thread is once the steps before it are taken.
fn key_step(section: Section, write: &KeyWrite, pinned: bool) -> Step {
    let (kind, failure) = match (section, pinned) {
        (Section::Pinned, true) => ("thread.pin.reorder", "Failed to reorder pinned threads"),
        (Section::Pinned, false) => ("thread.pin", "Failed to pin thread"),
        _ => ("thread.active.reorder", "Failed to reorder active threads"),
    };
    let mut step = command(kind, &write.thread);
    step["orderKey"] = json!(write.key);
    (step, failure)
}

/// The commands of a drop, in the order they need each other; `None` when it changes nothing or
/// cannot be written.
pub(crate) fn plan(
    layout: &Layout,
    dragged: &Dragged,
    landing: &Landing,
    allowed: Allowed,
    now: DateTime<Utc>,
) -> Option<Vec<Step>> {
    let steps = match dragged {
        Dragged::Group(id) => plan_group(layout, id, landing, now),
        Dragged::Thread(id) => plan_thread(layout, id, landing, now),
    }?;
    let may = |(step, _): &Step| match step["type"].as_str() {
        Some("thread.pin") => allowed.pin && allowed.order_pinned,
        Some("thread.unpin") => allowed.pin,
        Some("thread.pin.reorder") => allowed.order_pinned,
        Some("thread.active.reorder") => allowed.order_active,
        _ => true,
    };
    (!steps.is_empty() && steps.iter().all(may)).then_some(steps)
}

fn plan_group(
    layout: &Layout,
    id: &str,
    landing: &Landing,
    now: DateTime<Utc>,
) -> Option<Vec<Step>> {
    let section = landing.section;
    let Place::Beside(index) = landing.place else {
        return None;
    };
    let heading = layout.heading(section, id)?;
    let units = units(layout, section);
    let mut wanted: Vec<Vec<String>> = units
        .iter()
        .filter(|unit| section == Section::Pinned || unit.heading.is_some())
        .filter(|unit| unit.heading.is_none_or(|heading| heading.group.id != id))
        .map(|unit| ids(&unit.threads))
        .collect();
    let members: Vec<&Arc<Thread>> = heading.members.iter().collect();
    wanted.insert(index.min(wanted.len()), ids(&members));
    // In Pinned, the members that are not pinned follow the others and hold no place.
    let hold = |thread: &&&Arc<Thread>| section != Section::Pinned || thread.pinned_at.is_some();
    let writes = Drop {
        section,
        threads: units
            .iter()
            .flat_map(|unit| &unit.threads)
            .map(|thread| thread.as_ref())
            .collect(),
        visible: layout.listed.iter().map(Arc::as_ref).collect(),
        wanted,
        moved: members
            .iter()
            .filter(hold)
            .map(|thread| thread.id.clone())
            .collect(),
        whole: true,
        keyed: false,
        heir: None,
        now,
    }
    .plan()?;
    Some(key_steps(section, &writes, layout))
}

fn key_steps(section: Section, writes: &[KeyWrite], layout: &Layout) -> Vec<Step> {
    let pinned = |id: &str| {
        let thread = layout.listed.iter().find(|thread| thread.id == id);
        thread.is_some_and(|thread| thread.pinned_at.is_some())
    };
    writes
        .iter()
        .map(|write| key_step(section, write, pinned(&write.thread)))
        .collect()
}

/// Where a thread is before a drop.
struct Origin<'a> {
    section: Section,
    thread: &'a Arc<Thread>,
    /// The member that leads the group once the thread, which led it, is gone.
    next: Option<&'a Arc<Thread>>,
    units: Vec<Unit<'a>>,
}

fn origin<'a>(layout: &'a Layout, id: &str) -> Option<Origin<'a>> {
    [Section::Pinned, Section::Active]
        .into_iter()
        .find_map(|section| {
            let units = units(layout, section);
            let home = units
                .iter()
                .position(|unit| unit.threads.iter().any(|thread| thread.id == id))?;
            let members = units[home].threads.clone();
            Some(Origin {
                section,
                thread: members.iter().copied().find(|thread| thread.id == id)?,
                next: (members[0].id == id)
                    .then(|| members.get(1).copied())
                    .flatten(),
                units,
            })
        })
}

fn plan_thread(
    layout: &Layout,
    id: &str,
    landing: &Landing,
    now: DateTime<Utc>,
) -> Option<Vec<Step>> {
    let from = origin(layout, id)?;
    let to = landing.section;
    let group: Option<&ThreadGroup> = match landing.place {
        Place::Inside { heading, .. } => Some(&layout.headings.get(heading)?.group),
        Place::Beside(_) => None,
    };
    let group_id = |group: Option<&ThreadGroup>| group.map(|group| group.id.clone());
    let regroups = group_id(from.thread.group.as_ref()) != group_id(group);
    let pins = to == Section::Pinned && from.thread.pinned_at.is_none();
    let unpins = to == Section::Active && from.thread.pinned_at.is_some();

    // The thread as it is once it changed section and group, before any key.
    let moved = Thread {
        group: group.cloned(),
        pinned_at: match to {
            Section::Pinned => from.thread.pinned_at.clone().or(Some(now.to_rfc3339())),
            _ => None,
        },
        ..(**from.thread).clone()
    };
    let visible: Vec<&Thread> = layout
        .listed
        .iter()
        .map(|thread| match thread.id == id {
            true => &moved,
            false => thread.as_ref(),
        })
        .collect();
    let without = |units: &[Unit], section: Section| -> Vec<Vec<String>> {
        units
            .iter()
            .filter(|unit| section == Section::Pinned || unit.heading.is_some())
            .map(|unit| {
                let others = unit.threads.iter().filter(|thread| thread.id != id);
                others.map(|thread| thread.id.clone()).collect()
            })
            .filter(|unit: &Vec<String>| !unit.is_empty())
            .collect()
    };
    let others = |units: &[Unit<'_>]| -> Vec<&Thread> {
        let threads = units.iter().flat_map(|unit| &unit.threads);
        let others = threads.filter(|thread| thread.id != id);
        let ids: HashSet<&str> = others.map(|thread| thread.id.as_str()).collect();
        let is_other = |thread: &&&Thread| ids.contains(thread.id.as_str());
        visible.iter().filter(is_other).copied().collect()
    };
    let before: Vec<&Thread> = layout.listed.iter().map(Arc::as_ref).collect();
    let threads_of = |units: &[Unit<'_>]| -> Vec<Thread> {
        let threads = units.iter().flat_map(|unit| &unit.threads);
        threads.map(|thread| (***thread).clone()).collect()
    };
    // The group the thread leaves keeps the place its first thread held.
    let from_threads = threads_of(&from.units);
    let own_key = || {
        let threads: Vec<&Thread> = from_threads.iter().collect();
        key_in(from.section, &threads, &before, id)
    };
    let stays_first = matches!(landing.place, Place::Inside { index: 0, .. }) && !regroups;
    let heir = from
        .next
        .filter(|_| from.thread.group.is_some() && !stays_first)
        .and_then(|next| {
            Some(KeyWrite {
                thread: next.id.clone(),
                key: own_key()?,
            })
        });

    let target_units = match to == from.section {
        true => None,
        false => Some(units(layout, to)),
    };
    let target_units: &[Unit] = target_units.as_deref().unwrap_or(&from.units);
    let mut wanted = without(target_units, to);
    match landing.place {
        Place::Inside { index, .. } => {
            let joins = |unit: &&Unit| {
                let of = unit.heading.map(|heading| heading.group.id.as_str());
                of.is_some() && of == group.map(|group| group.id.as_str())
            };
            let host = target_units.iter().find(joins)?;
            let first = host.threads.iter().find(|thread| thread.id != id)?;
            let unit = wanted.iter_mut().find(|unit| unit.contains(&first.id))?;
            unit.insert(index.min(unit.len()), id.to_owned());
        }
        Place::Beside(index) if to == Section::Pinned => {
            wanted.insert(index.min(wanted.len()), vec![id.to_owned()]);
        }
        // Active places it by the client's own order.
        Place::Beside(_) => {}
    }
    let after = After {
        section: to,
        threads: others(target_units).into_iter().chain([&moved]).collect(),
        visible: visible.clone(),
    };
    let placed = matches!(landing.place, Place::Inside { .. }) || to == Section::Pinned;
    let writes = Drop {
        moved: placed.then(|| id.to_owned()).into_iter().collect(),
        keyed: pins,
        heir: heir.clone().filter(|_| to == from.section),
        ..after.drop(wanted, now)
    }
    .plan()?;

    let mut steps: Vec<Step> = Vec::new();
    if unpins {
        steps.push((command("thread.unpin", id), "Failed to unpin thread"));
    }
    steps.extend(key_steps(to, &writes, layout));
    // In the section it left, the group may need the key too. Pinned keeps it only while another
    // member is pinned.
    let still_there =
        from.section == Section::Active || from.next.is_some_and(|next| next.pinned_at.is_some());
    if to != from.section && still_there {
        let left = After {
            section: from.section,
            threads: others(&from.units),
            visible,
        };
        let writes = Drop {
            heir,
            ..left.drop(without(&from.units, from.section), now)
        }
        .plan();
        // More than the heir's key would be more than this drop is worth.
        let writes = writes
            .filter(|writes| writes.len() <= 1)
            .unwrap_or_default();
        steps.extend(key_steps(from.section, &writes, layout));
    }
    if regroups {
        steps.push((
            set_command(from.thread, group),
            "Failed to update the thread group",
        ));
    }
    Some(steps)
}

/// The keys that pin `count` threads on top of Pinned, in order, the first one highest.
pub(crate) fn top_keys(threads: &[Arc<Thread>], count: usize) -> Vec<Option<String>> {
    let mut after = crate::ui::sidebar::top_pin_key(threads);
    let mut keys = Vec::with_capacity(count);
    for _ in 0..count {
        keys.push(after.clone());
        after = after.and_then(|key| order_keys::between(None, Some(&key)));
    }
    keys.reverse();
    keys
}

/// The payload of a pin at `key`.
pub(crate) fn pin_at(thread: &str, key: Option<&str>) -> Value {
    let mut pin = command("thread.pin", thread);
    if let Some(key) = key {
        pin["orderKey"] = json!(key);
    }
    pin
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::sidebar_layout::tests::{group, now, read, thread, view_with};

    const ALL: Allowed = Allowed {
        pin: true,
        order_pinned: true,
        order_active: true,
    };

    fn active(id: &str, hour: u32, in_group: Option<&str>) -> Arc<Thread> {
        thread(id, hour, json!({"group": in_group.map(group)}))
    }

    fn pinned(id: &str, key: &str, in_group: Option<&str>) -> Arc<Thread> {
        let pinned_at = "2026-12-24T08:00:00.000Z";
        let fields = json!({"group": in_group.map(group), "pinnedAt": pinned_at,
            "pinOrderKey": key});
        thread(id, 1, fields)
    }

    /// Pinned: `p1 [A 2] >a1 >a2. p2`. Active: `[C 2] >c1 >c2. [B 3] >b1 >b2 >b3. loose`.
    fn threads() -> Vec<Arc<Thread>> {
        let threads = vec![
            pinned("p1", "d", None),
            pinned("a1", "h", Some("a")),
            pinned("a2", "m", Some("a")),
            pinned("p2", "s", None),
            active("b1", 1, Some("b")),
            active("b2", 2, Some("b")),
            active("b3", 3, Some("b")),
            active("c1", 4, Some("c")),
            active("c2", 5, Some("c")),
            active("loose", 6, None),
        ];
        assert_eq!(
            read(&threads, view_with(&[]))[..2],
            [
                "p1 [A 2] >a1 >a2. p2",
                "[C 2] >c1 >c2. [B 3] >b1 >b2 >b3. loose"
            ]
        );
        threads
    }

    /// The height `part` of the way down the row of a thread, or of a group's heading (`[a]`).
    fn y(layout: &Layout, section: Section, row: &str, part: f32) -> f32 {
        let entries = &layout.block(section).entries;
        let is_row = |entry: &&crate::ui::sidebar_layout::Entry| match &entry.row {
            Row::Heading(at) => format!("[{}]", layout.headings[*at].group.id) == row,
            _ => entry.thread().is_some_and(|thread| thread.id == row),
        };
        let entry = entries.iter().find(is_row).expect("the row is listed");
        entry.top + entry.height * part
    }

    /// The commands of a drop on a row, or why there is none: it lands nowhere, or the server
    /// cannot take it.
    fn drop_on(
        threads: &[Arc<Thread>],
        folds: &[&str],
        dragged: Dragged,
        (section, row, part): (Section, &str, f32),
        allowed: Allowed,
    ) -> Result<Vec<Value>, &'static str> {
        let layout = Layout::new(threads, view_with(folds), now());
        let at = landing(&layout, section, &dragged, y(&layout, section, row, part));
        let steps = plan(&layout, &dragged, &at.ok_or("nowhere")?, allowed, now());
        Ok(steps
            .ok_or("refused")?
            .into_iter()
            .map(|step| step.0)
            .collect())
    }

    /// The threads once the server took `commands`.
    fn after(threads: &[Arc<Thread>], commands: &[Value]) -> Vec<Arc<Thread>> {
        let mut threads = threads.to_vec();
        for command in commands {
            let id = command["threadId"].as_str().unwrap();
            let thread = threads.iter_mut().find(|thread| thread.id == id).unwrap();
            let thread = Arc::make_mut(thread);
            let key = command["orderKey"].as_str().map(str::to_owned);
            let at = Some(now().to_rfc3339());
            match command["type"].as_str().unwrap() {
                "thread.pin" => (thread.pinned_at, thread.pin_order_key) = (at, key),
                "thread.pin.reorder" => {
                    assert!(thread.pinned_at.is_some(), "{id} is not pinned");
                    thread.pin_order_key = key;
                }
                "thread.unpin" => (thread.pinned_at, thread.pin_order_key) = (None, None),
                "thread.active.reorder" => {
                    assert!(thread.pinned_at.is_none(), "{id} is pinned");
                    (thread.active_order_at, thread.active_order_key) = (at, key);
                }
                "thread.group.set" => {
                    let raw = |group: &Option<ThreadGroup>| {
                        let set = set_command(
                            &Thread {
                                group: group.clone(),
                                ..Thread::default()
                            },
                            None,
                        );
                        set["expectedGroup"].clone()
                    };
                    assert_eq!(command["expectedGroup"], raw(&thread.group));
                    let of = json!({"id": id, "group": command["group"]});
                    thread.group = serde_json::from_value::<Thread>(of).unwrap().group;
                }
                other => panic!("{other}"),
            }
        }
        threads
    }

    fn kinds(commands: &[Value]) -> Vec<String> {
        let kind = |command: &Value| {
            let kind = command["type"]
                .as_str()
                .unwrap()
                .trim_start_matches("thread.");
            format!("{kind} {}", command["threadId"].as_str().unwrap())
        };
        commands.iter().map(kind).collect()
    }

    /// Drops the thread `id`; returns what was sent and the two sections after it.
    fn move_thread(
        folds: &[&str],
        id: &str,
        on: (Section, &str, f32),
    ) -> Result<(Vec<String>, [String; 2]), &'static str> {
        let threads = threads();
        let commands = drop_on(&threads, folds, Dragged::Thread(id.into()), on, ALL)?;
        let [pinned, active, ..] = read(&after(&threads, &commands), view_with(folds));
        Ok((kinds(&commands), [pinned, active]))
    }

    use Section::{Active, Pinned};

    #[test]
    fn a_thread_joins_a_group_where_it_is_dropped() {
        // Under the heading.
        let (sent, lists) = move_thread(&[], "loose", (Active, "[b]", 0.9)).unwrap();
        assert_eq!(lists[1], "[C 2] >c1 >c2. [B 4] >loose >b1 >b2 >b3.");
        assert_eq!(sent.last().unwrap(), "group.set loose");
        // On the lower half of a member, and on the upper one of the next: the same place.
        for on in [(Active, "b1", 0.8), (Active, "b2", 0.2)] {
            let (_, lists) = move_thread(&[], "loose", on).unwrap();
            assert_eq!(lists[1], "[C 2] >c1 >c2. [B 4] >b1 >loose >b2 >b3.");
        }
        // From another group.
        let (sent, lists) = move_thread(&[], "c2", (Active, "b3", 0.9)).unwrap();
        assert_eq!(lists[1], "[C 1] >c1. [B 4] >b1 >b2 >b3 >c2. loose");
        assert_eq!(sent.last().unwrap(), "group.set c2");
    }

    #[test]
    fn a_folded_group_takes_a_thread_at_its_end() {
        let (_, lists) = move_thread(&["b"], "loose", (Active, "[b]", 0.5)).unwrap();
        assert_eq!(lists[1], "[C 2] >c1 >c2. [B 4-]");
        let threads = threads();
        let on = (Active, "[b]", 0.5);
        let loose = Dragged::Thread("loose".into());
        let commands = drop_on(&threads, &["b"], loose, on, ALL).unwrap();
        let open = read(&after(&threads, &commands), view_with(&[]));
        assert_eq!(open[1], "[C 2] >c1 >c2. [B 4] >b1 >b2 >b3 >loose.");
    }

    #[test]
    fn a_member_moves_within_its_group() {
        let (sent, lists) = move_thread(&[], "b3", (Active, "b1", 0.1)).unwrap();
        assert_eq!(lists[1], "[C 2] >c1 >c2. [B 3] >b3 >b1 >b2. loose");
        assert!(
            sent.iter().all(|step| step.starts_with("active.reorder")),
            "{sent:?}"
        );
        let (sent, lists) = move_thread(&[], "a1", (Pinned, "a2", 0.9)).unwrap();
        assert_eq!(lists[0], "p1 [A 2] >a2 >a1. p2");
        assert!(
            sent.iter().all(|step| step.starts_with("pin.reorder")),
            "{sent:?}"
        );
    }

    #[test]
    fn a_member_dropped_beside_the_groups_leaves_its_own() {
        // Active places it by the client's own order: only its group is written.
        let (sent, lists) = move_thread(&[], "b2", (Active, "loose", 0.9)).unwrap();
        assert_eq!(sent, ["group.set b2"]);
        assert_eq!(lists[1], "[C 2] >c1 >c2. [B 2] >b1 >b3. loose b2");
        // In Pinned, it takes the place it is dropped at.
        let (_, lists) = move_thread(&[], "a2", (Pinned, "p1", 0.1)).unwrap();
        assert_eq!(lists[0], "a2 p1 [A 1] >a1. p2");
    }

    #[test]
    fn a_group_keeps_its_place_when_its_first_thread_leaves() {
        let (sent, lists) = move_thread(&[], "c1", (Active, "loose", 0.9)).unwrap();
        assert_eq!(lists[1], "[C 1] >c2. [B 3] >b1 >b2 >b3. loose c1");
        assert_eq!(sent, ["active.reorder c2", "group.set c1"]);
        let (_, lists) = move_thread(&[], "a1", (Pinned, "p2", 0.9)).unwrap();
        assert_eq!(lists[0], "p1 [A 1] >a2. p2 a1");
    }

    #[test]
    fn a_thread_is_pinned_or_unpinned_before_it_changes_group() {
        let (sent, lists) = move_thread(&[], "loose", (Pinned, "a1", 0.9)).unwrap();
        assert_eq!(sent, ["pin loose", "group.set loose"]);
        assert_eq!(lists[0], "p1 [A 3] >a1 >loose >a2. p2");
        let (sent, lists) = move_thread(&[], "a2", (Active, "b1", 0.9)).unwrap();
        assert_eq!(sent.first().unwrap(), "unpin a2");
        assert_eq!(sent.last().unwrap(), "group.set a2");
        assert_eq!(lists[0], "p1 [A 1] >a1. p2");
        assert_eq!(lists[1], "[C 2] >c1 >c2. [B 4] >b1 >a2 >b2 >b3. loose");
    }

    #[test]
    fn a_heading_moves_its_whole_group() {
        let threads = threads();
        let group = |id: &str| Dragged::Group(id.into());
        let on = (Active, "c1", 0.1);
        let commands = drop_on(&threads, &[], group("b"), on, ALL).unwrap();
        let lists = read(&after(&threads, &commands), view_with(&[]));
        assert_eq!(lists[1], "[B 3] >b1 >b2 >b3. [C 2] >c1 >c2. loose");
        assert!(
            kinds(&commands)
                .iter()
                .all(|step| step.starts_with("active.reorder b"))
        );

        let commands = drop_on(&threads, &[], group("a"), (Pinned, "p2", 0.9), ALL).unwrap();
        let lists = read(&after(&threads, &commands), view_with(&[]));
        assert_eq!(lists[0], "p1 p2 [A 2] >a1 >a2.");
        // Over itself, and over the threads out of groups, which no key orders.
        for row in ["b1", "[b]", "loose"] {
            let nowhere = drop_on(&threads, &[], group("b"), (Active, row, 0.9), ALL);
            assert_eq!(nowhere, Err("nowhere"), "{row}");
        }
    }

    #[test]
    fn a_drop_where_the_thread_already_is_changes_nothing() {
        for (id, on) in [
            ("b2", (Active, "b2", 0.5)),
            ("b2", (Active, "b1", 0.9)),
            ("b2", (Active, "b3", 0.1)),
            ("b1", (Active, "[b]", 0.9)),
        ] {
            assert_eq!(move_thread(&[], id, on), Err("nowhere"), "{id} on {on:?}");
        }
        assert_eq!(
            move_thread(&["b"], "b1", (Active, "[b]", 0.5)),
            Err("nowhere")
        );
    }

    #[test]
    fn a_server_that_keeps_no_order_is_not_asked_for_one() {
        let threads = threads();
        let old = Allowed {
            order_active: false,
            ..ALL
        };
        let loose = || Dragged::Thread("loose".into());
        let joined = drop_on(&threads, &[], loose(), (Active, "b1", 0.9), old);
        assert_eq!(joined, Err("refused"));
        // Leaving takes no key.
        let left = Dragged::Thread("b2".into());
        assert!(drop_on(&threads, &[], left, (Active, "loose", 0.5), old).is_ok());
        for no_pins in [
            Allowed { pin: false, ..ALL },
            Allowed {
                order_pinned: false,
                ..ALL
            },
        ] {
            let pinned = drop_on(&threads, &[], loose(), (Pinned, "a1", 0.9), no_pins);
            assert_eq!(pinned, Err("refused"));
        }
    }

    #[test]
    fn keys_for_the_top_of_pinned_are_in_order_and_above_the_first() {
        let keys: Vec<String> = top_keys(&threads(), 3).into_iter().flatten().collect();
        assert_eq!(keys.len(), 3);
        assert!(keys.is_sorted() && keys[2].as_str() < "d", "{keys:?}");
        let pin = pin_at("x", Some("c"));
        assert_eq!(
            (&pin["type"], &pin["orderKey"]),
            (&json!("thread.pin"), &json!("c"))
        );
        assert!(pin_at("x", None).get("orderKey").is_none());
    }
}
