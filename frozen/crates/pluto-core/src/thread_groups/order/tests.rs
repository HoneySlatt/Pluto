use chrono::TimeZone;
use serde_json::json;

use super::*;

/// Minutes into a day: later is newer.
fn at(minute: i64) -> String {
    chrono::Utc
        .timestamp_opt(1_766_000_000 + minute * 60, 0)
        .unwrap()
        .to_rfc3339()
}

fn thread(id: &str, created: i64, group: Option<&str>) -> Thread {
    let group = group.map(|id| json!({"id": id, "name": id}));
    serde_json::from_value(json!({"id": id, "createdAt": at(created), "group": group})).unwrap()
}

fn listed(section: Section, threads: &[Thread]) -> String {
    listed_among(section, threads, threads)
}

/// `a (b c) d`: threads on their own, and groups between brackets.
fn listed_among(section: Section, threads: &[Thread], visible: &[Thread]) -> String {
    let visible: Vec<&Thread> = visible.iter().collect();
    arrange(section, threads.iter().collect(), &visible)
        .iter()
        .map(|unit| {
            let ids: Vec<&str> = unit.threads().iter().map(|t| t.id.as_str()).collect();
            match unit {
                Unit::Thread(_) => ids.join(" "),
                Unit::Group(_) => format!("({})", ids.join(" ")),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn active_lists_groups_first_at_their_first_threads_place() {
    let mut threads = vec![
        thread("new", 90, None),
        thread("old", 1, None),
        thread("a1", 10, Some("a")),
        thread("b1", 20, Some("b")),
        thread("a2", 80, Some("a")),
    ];
    // The threads outside groups keep the client's order; a group does not follow its newest.
    assert_eq!(listed(Section::Active, &threads), "(b1) (a1 a2) new old");
    // Back from Settled, the first thread takes its group along.
    threads[2].unsettled_at = Some(at(50));
    assert_eq!(listed(Section::Active, &threads), "(a1 a2) (b1) new old");
}

#[test]
fn a_member_in_another_section_still_holds_the_groups_place() {
    let visible = [
        thread("a1", 10, Some("a")),
        thread("a2", 80, Some("a")),
        thread("b1", 20, Some("b")),
    ];
    let active = [visible[1].clone(), visible[2].clone()];
    assert_eq!(
        listed_among(Section::Active, &active, &visible),
        "(b1) (a2)"
    );
    assert_eq!(listed(Section::Active, &active), "(a2) (b1)");
}

#[test]
fn a_member_nobody_placed_lists_below_the_older_ones() {
    let mut threads = [
        thread("a1", 10, Some("a")),
        thread("a2", 20, Some("a")),
        thread("a3", 30, Some("a")),
        thread("a4", 90, Some("a")),
    ];
    assert_eq!(listed(Section::Active, &threads), "(a1 a2 a3 a4)");
    // Placed last while a4 did not exist: a4 lists below it, and a2 stays where it was.
    threads[2].active_order_key = Some("t".into());
    threads[2].active_order_at = Some(at(60));
    assert_eq!(listed(Section::Active, &threads), "(a1 a2 a3 a4)");
    // Placed after a4 came: a4 does not follow.
    threads[2].active_order_at = Some(at(100));
    assert_eq!(listed(Section::Active, &threads), "(a1 a2 a4 a3)");
}

#[test]
fn a_pinned_member_keeps_its_group_in_pinned() {
    let mut threads = [
        thread("p", 5, None),
        thread("a1", 10, Some("a")),
        thread("a2", 20, Some("a")),
        thread("q", 30, None),
        thread("b1", 40, Some("b")),
    ];
    for (index, key) in [(0, "c"), (2, "m"), (3, "t")] {
        threads[index].pinned_at = Some(at(100));
        threads[index].pin_order_key = Some(key.into());
    }
    let (mut pinned, mut active): (Vec<&Thread>, Vec<&Thread>) =
        threads.iter().partition(|t| t.pinned_at.is_some());
    follow_pinned(&mut pinned, &mut active);
    let ids =
        |threads: &[&Thread]| -> Vec<String> { threads.iter().map(|t| t.id.clone()).collect() };
    assert_eq!(ids(&active), ["b1"]);
    let pinned: Vec<Thread> = pinned.into_iter().cloned().collect();
    // The unpinned member has no key: it lists last, and the two stay together.
    assert_eq!(listed(Section::Pinned, &pinned), "p (a2 a1) q");
}

#[test]
fn threads_pinned_without_a_key_list_last_the_newest_first() {
    let mut threads = [
        thread("a1", 10, Some("a")),
        thread("old", 5, None),
        thread("a2", 60, Some("a")),
        thread("new", 30, None),
        thread("keyed", 1, None),
    ];
    threads[4].pin_order_key = Some("m".into());
    // The group stands where its oldest member would.
    assert_eq!(listed(Section::Pinned, &threads), "keyed new (a1 a2) old");
}

#[test]
fn the_shelves_keep_their_order_and_gather_each_group() {
    let threads = [
        thread("x", 1, None),
        thread("a1", 9, Some("a")),
        thread("y", 3, None),
        thread("a2", 2, Some("a")),
    ];
    assert_eq!(listed(Section::Settled, &threads), "x (a1 a2) y");
    assert_eq!(listed(Section::Snoozed, &threads), "(a1 a2) x y");
}

/// The threads as the server leaves them after `writes`.
fn written(section: Section, threads: &[Thread], writes: &[KeyWrite], now: &str) -> Vec<Thread> {
    let mut threads = threads.to_vec();
    for write in writes {
        let thread = threads.iter_mut().find(|t| t.id == write.thread).unwrap();
        assert!(order_keys::valid(&write.key), "{write:?}");
        if section == Section::Pinned {
            thread.pin_order_key = Some(write.key.clone());
        } else {
            thread.active_order_key = Some(write.key.clone());
            thread.active_order_at = Some(now.to_owned());
        }
    }
    threads
}

fn units(section: Section, threads: &[Thread]) -> Vec<Vec<String>> {
    let all: Vec<&Thread> = threads.iter().collect();
    keyed_units(section, &arrange(section, all.clone(), &all))
}

/// Drops `moved` (one thread, or a whole group) so that the section reads `wanted`.
fn drop_onto(
    section: Section,
    threads: &[Thread],
    moved: Vec<String>,
    wanted: Vec<Vec<String>>,
    heir: Option<KeyWrite>,
) -> Option<Vec<KeyWrite>> {
    let now = chrono::Utc.timestamp_opt(1_766_900_000, 0).unwrap();
    let writes = Drop {
        section,
        threads: threads.iter().collect(),
        visible: threads.iter().collect(),
        wanted: wanted.clone(),
        whole: moved.len() > 1,
        moved,
        keyed: false,
        heir,
        now,
    }
    .plan()?;
    let after = written(section, threads, &writes, &now.to_rfc3339());
    assert_eq!(units(section, &after), wanted, "{writes:?}");
    Some(writes)
}

/// Sections of every shape a user can reach: members placed or not, before or after others came.
fn shapes(section: Section) -> Vec<Vec<Thread>> {
    // A fixed sequence, so that a failure can be run again.
    let mut state = 7_u64;
    let mut next = move |bound: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % bound
    };
    (0..300)
        .map(|_| {
            let count = 2 + next(7) as i64;
            (0..count)
                .map(|index| {
                    let group = ["a", "b", "c"].get(next(4) as usize).copied();
                    let group = group.or((section == Section::Active).then_some("a"));
                    let mut thread = thread(&format!("t{index}"), index * 10, group);
                    if next(3) > 0 {
                        let key = format!("{}n", ["b", "f", "m", "t", "w"][next(5) as usize]);
                        let key = format!("{key}{}b", ["c", "k", "q"][next(3) as usize]);
                        if section == Section::Pinned {
                            thread.pin_order_key = Some(key);
                        } else {
                            thread.active_order_key = Some(key);
                            thread.active_order_at = Some(at(next(100) as i64));
                        }
                    }
                    thread
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_group_lands_where_it_is_dropped_whatever_was_placed_before() {
    for section in [Section::Active, Section::Pinned] {
        let mut checked = 0;
        for threads in shapes(section) {
            let units = units(section, &threads);
            let all: Vec<&Thread> = threads.iter().collect();
            let mut leads: Vec<Option<String>> = units
                .iter()
                .map(|unit| key_in(section, &all, &all, &unit[0]))
                .collect();
            leads.sort_unstable();
            leads.dedup();
            // Between two equal keys there is no room: the whole section is then keyed anew.
            // Pinned does so too when it has threads nobody placed.
            let roomy = section == Section::Active && leads.len() == units.len();
            for from in 0..units.len() {
                for to in 0..units.len() {
                    let mut wanted = units.clone();
                    let group = wanted.remove(from);
                    wanted.insert(to, group.clone());
                    let size = group.len();
                    let writes = drop_onto(section, &threads, group, wanted, None)
                        .unwrap_or_else(|| panic!("no plan from {from} to {to}: {units:?}"));
                    if from == to {
                        assert!(writes.is_empty(), "nothing moved");
                    }
                    if roomy {
                        assert!(writes.len() <= size, "{writes:?} for {size} in {units:?}");
                        checked += 1;
                    }
                }
            }
        }
        assert!(section == Section::Pinned || checked > 100, "{checked}");
    }
}

#[test]
fn a_thread_lands_where_it_is_dropped_inside_a_group() {
    for section in [Section::Active, Section::Pinned] {
        for threads in shapes(section) {
            let before = units(section, &threads);
            for thread in 0..threads.len() {
                for target in 0..before.len() {
                    let id = threads[thread].id.clone();
                    let mut wanted = before.clone();
                    let home = wanted.iter().position(|unit| unit.contains(&id)).unwrap();
                    let led = wanted[home][0] == id;
                    wanted[home].retain(|member| *member != id);
                    let next = wanted[home].first().cloned();
                    let Some(group) = wanted[target].first().and_then(|lead| {
                        let lead = threads.iter().find(|t| t.id == *lead)?;
                        lead.group.clone()
                    }) else {
                        // Not a group, or one the drag emptied.
                        continue;
                    };
                    for place in 0..=wanted[target].len() {
                        let mut wanted = wanted.clone();
                        wanted[target].insert(place, id.clone());
                        let mut after = threads.clone();
                        after[thread].group = Some(group.clone());
                        let all: Vec<&Thread> = threads.iter().collect();
                        let heir = next
                            .clone()
                            .filter(|_| led && !(target == home && place == 0))
                            .zip(key_in(section, &all, &all, &id))
                            .map(|(thread, key)| KeyWrite { thread, key });
                        wanted.retain(|unit| !unit.is_empty());
                        assert!(
                            drop_onto(section, &after, vec![id.clone()], wanted.clone(), heir)
                                .is_some(),
                            "{id} to {place} of {target} in {before:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_drop_among_placed_threads_writes_the_dragged_one_only() {
    let mut threads = [
        thread("a1", 10, Some("a")),
        thread("a2", 20, Some("a")),
        thread("b1", 30, Some("b")),
    ];
    threads[2].group = threads[0].group.clone();
    let to = |ids: &[&str]| vec![ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>()];
    let writes = drop_onto(
        Section::Active,
        &threads,
        vec!["b1".into()],
        to(&["a1", "b1", "a2"]),
        None,
    )
    .unwrap();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].thread, "b1");
    // Last is where a new member lists by itself.
    let none = drop_onto(
        Section::Active,
        &threads,
        vec!["b1".into()],
        to(&["a1", "a2", "b1"]),
        None,
    );
    assert_eq!(none, Some(Vec::new()));
}

#[test]
fn keys_from_elsewhere_that_leave_no_room_are_replaced() {
    // Two machines gave the same key; a third wrote one that is no key at all.
    let mut threads = [
        thread("a", 10, None),
        thread("b", 20, None),
        thread("c", 30, None),
    ];
    threads[0].pin_order_key = Some("m".into());
    threads[1].pin_order_key = Some("m".into());
    threads[2].pin_order_key = Some("??".into());
    let wanted: Vec<Vec<String>> = ["a", "c", "b"].map(|id| vec![id.to_owned()]).to_vec();
    let writes = drop_onto(Section::Pinned, &threads, vec!["c".into()], wanted, None).unwrap();
    assert_eq!(writes.len(), 3);
}

#[test]
fn a_group_moves_by_the_members_that_hold_its_place() {
    // Only a1 is pinned: the others follow it and are not pinned by the move.
    let mut threads = [
        thread("a1", 10, Some("a")),
        thread("a2", 20, Some("a")),
        thread("a3", 30, Some("a")),
        thread("p", 40, None),
        thread("q", 50, None),
    ];
    for (index, key) in [(0, "c"), (3, "m"), (4, "t")] {
        threads[index].pin_order_key = Some(key.into());
        threads[index].pinned_at = Some(at(60));
    }
    assert_eq!(listed(Section::Pinned, &threads), "(a1 a2 a3) p q");
    let unit = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
    let plan = |keyed: bool, wanted: Vec<Vec<String>>, moved: &str, whole: bool| {
        Drop {
            section: Section::Pinned,
            threads: threads.iter().collect(),
            visible: threads.iter().collect(),
            wanted,
            moved: unit(&[moved]),
            whole,
            keyed,
            heir: None,
            now: chrono::Utc.timestamp_opt(1_766_900_000, 0).unwrap(),
        }
        .plan()
        .unwrap()
    };
    let between = vec![unit(&["p"]), unit(&["a1", "a2", "a3"]), unit(&["q"])];
    let writes = plan(false, between, "a1", true);
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].thread, "a1");

    // Where it is already: a key only when one is asked for.
    let same = vec![unit(&["a1", "a2", "a3"]), unit(&["p"]), unit(&["q"])];
    assert!(plan(false, same.clone(), "a2", false).is_empty());
    let keyed = |writes: Vec<KeyWrite>| -> Vec<String> {
        writes.into_iter().map(|write| write.thread).collect()
    };
    assert_eq!(keyed(plan(true, same.clone(), "a2", false)), ["a2"]);
    // A member without a key lists below every member that has one: to stay above a3, a2 takes
    // one too.
    assert_eq!(keyed(plan(true, same, "a3", false)), ["a1", "a2", "a3"]);
}
