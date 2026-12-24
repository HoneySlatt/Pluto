//! Thread groups (`contracts/threadGroups.ts`, `client-runtime/state/threadGroups.ts`): the group
//! a thread carries, how a sidebar section lists groups, and what the server is sent.
//!
//! A group lives on its members only: each carries its id, name and icon, and the group is gone
//! with its last member. Where a group and its members stand comes from the order keys of its
//! members (`order`).

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::model::{Thread, command};

pub mod order;

/// The most a group's name holds, counted as the server counts, in UTF-16 units.
pub const NAME_LIMIT: usize = 80;

/// The group a thread is in, kept whole as the server sent it: what this client does not know of
/// it goes back unchanged.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "Value")]
pub struct ThreadGroup {
    pub id: String,
    pub name: String,
    raw: Value,
}

impl TryFrom<Value> for ThreadGroup {
    type Error = &'static str;

    fn try_from(raw: Value) -> Result<Self, Self::Error> {
        let text = |key: &str| raw[key].as_str().filter(|text| !text.trim().is_empty());
        let (Some(id), Some(name)) = (text("id"), text("name")) else {
            return Err("a group without an id or a name");
        };
        Ok(Self {
            id: id.to_owned(),
            name: name.to_owned(),
            raw,
        })
    }
}

impl ThreadGroup {
    /// A new group. `name` comes from [`group_name`].
    pub fn new(name: &str) -> Self {
        let id = uuid::Uuid::new_v4().to_string();
        Self {
            raw: json!({"id": id, "name": name}),
            id,
            name: name.to_owned(),
        }
    }

    /// Its `ProjectIconOverride`, as sent.
    pub fn icon(&self) -> Option<&Value> {
        self.raw.get("icon").filter(|icon| !icon.is_null())
    }

    /// The same group under another name and icon.
    pub fn edited(&self, name: &str, icon: Option<Value>) -> Self {
        let mut group = self.clone();
        group.name = name.to_owned();
        group.raw["name"] = json!(name);
        if let Some(fields) = group.raw.as_object_mut() {
            match icon {
                Some(icon) => fields.insert("icon".to_owned(), icon),
                None => fields.remove("icon"),
            };
        }
        group
    }
}

/// `threadGroupName`: a typed name as the server accepts it, or `None` when nothing is left.
pub fn group_name(typed: &str) -> Option<String> {
    one_line(typed, NAME_LIMIT)
}

/// A typed text on one line, cut at `limit` UTF-16 units, or `None` when nothing is left.
pub(crate) fn one_line(typed: &str, limit: usize) -> Option<String> {
    let printable: String = typed
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut room = limit;
    let kept: String = printable
        .trim()
        .chars()
        .take_while(|c| {
            let fits = c.len_utf16() <= room;
            room = room.saturating_sub(c.len_utf16());
            fits
        })
        .collect();
    let line = kept.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

/// Whether this server has thread groups at all.
pub fn supported(config: &Value) -> bool {
    config["environment"]["capabilities"]["threadGroups"] == true
}

/// Whether they are on. Off, T3 lists every thread as ungrouped and the server refuses changes;
/// the threads keep their groups for the day it is on again.
pub fn enabled(config: &Value) -> bool {
    supported(config) && config["settings"]["threadGroupsEnabled"] == true
}

/// `thread.group.set`: moves a thread into `group`, or out of its group. The server refuses it
/// when the thread left the group this client saw it in.
pub fn set_command(thread: &Thread, group: Option<&ThreadGroup>) -> Value {
    let raw = |group: Option<&ThreadGroup>| group.map_or(Value::Null, |group| group.raw.clone());
    let mut set = command("thread.group.set", &thread.id);
    set["group"] = raw(group);
    set["expectedGroup"] = raw(thread.group.as_ref());
    set
}

/// The icon each group shows, by group: a member that joined from an older client may lack it.
pub fn icons<'a>(threads: impl IntoIterator<Item = &'a Thread>) -> HashMap<&'a str, &'a Value> {
    let mut icons = HashMap::new();
    for thread in threads {
        if let Some(group) = thread
            .group
            .as_ref()
            .filter(|_| thread.archived_at.is_none())
            && let Some(icon) = group.icon()
        {
            icons.entry(group.id.as_str()).or_insert(icon);
        }
    }
    icons
}

/// `listedThreadGroups`: the groups a thread can join, by name. One whose members have all
/// settled is left out: reopen it to add threads again.
pub fn joinable<'a>(threads: impl IntoIterator<Item = &'a Thread>) -> Vec<ThreadGroup> {
    struct Found<'a> {
        shown: &'a ThreadGroup,
        open: bool,
    }
    let mut groups: HashMap<&str, Found> = HashMap::new();
    for thread in threads {
        let Some(group) = thread
            .group
            .as_ref()
            .filter(|_| thread.archived_at.is_none())
        else {
            continue;
        };
        let found = groups.entry(&group.id).or_insert(Found {
            shown: group,
            open: false,
        });
        found.open |= thread.settled_override.as_deref() != Some("settled");
        if found.shown.icon().is_none() && group.icon().is_some() {
            found.shown = group;
        }
    }
    let mut groups: Vec<ThreadGroup> = groups
        .into_values()
        .filter(|found| found.open)
        .map(|found| found.shown.clone())
        .collect();
    groups.sort_by_cached_key(|group| {
        (
            group.name.to_lowercase(),
            group.name.clone(),
            group.id.clone(),
        )
    });
    groups
}

/// A sidebar section that lists groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Pinned,
    Active,
    Snoozed,
    Settled,
}

/// The most folds kept (`MAX_TOGGLED_THREAD_GROUPS`).
const FOLD_LIMIT: usize = 200;

impl Section {
    /// Snoozed and Settled hold threads set aside, so their groups start folded.
    fn starts_folded(self) -> bool {
        matches!(self, Section::Snoozed | Section::Settled)
    }

    /// A saved fold is a group turned away from how its section starts. Pinned and Active never
    /// list the same group together, so they share it; each shelf keeps its own.
    fn fold_key(self, group_id: &str) -> String {
        match self {
            Section::Pinned | Section::Active => group_id.to_owned(),
            Section::Snoozed => format!("snoozed:{group_id}"),
            Section::Settled => format!("settled:{group_id}"),
        }
    }

    /// `threadGroupCollapsed`.
    pub fn folds(self, group_id: &str, turned: &[String]) -> bool {
        turned.contains(&self.fold_key(group_id)) != self.starts_folded()
    }

    /// `toggleThreadGroupCollapse`: the folds saved after a click on the group's heading. Those of
    /// groups the list does not show stay, the oldest leaving first.
    pub fn turn(self, group_id: &str, turned: &[String]) -> Vec<String> {
        let key = self.fold_key(group_id);
        let mut next = turned.to_vec();
        if let Some(at) = next.iter().position(|saved| *saved == key) {
            next.remove(at);
        } else {
            next.push(key);
            let excess = next.len().saturating_sub(FOLD_LIMIT);
            next.drain(..excess);
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: &str, group: Value) -> Thread {
        serde_json::from_value(json!({"id": id, "group": group})).unwrap()
    }

    #[test]
    fn a_group_is_read_and_sent_back_whole() {
        let raw = json!({"id": "g", "name": "Release", "icon": {"kind": "sticker", "ref": 4},
            "since": "tomorrow"});
        let grouped = thread("a", raw.clone());
        let group = grouped.group.clone().unwrap();
        assert_eq!((group.id.as_str(), group.name.as_str()), ("g", "Release"));

        let renamed = group.edited("Launch", group.icon().cloned());
        let command = set_command(&grouped, Some(&renamed));
        let id = command["commandId"].as_str().unwrap().to_owned();
        assert_eq!(
            command,
            json!({"type": "thread.group.set", "commandId": id, "threadId": "a",
                "group": {"id": "g", "name": "Launch", "icon": {"kind": "sticker", "ref": 4},
                    "since": "tomorrow"},
                "expectedGroup": raw})
        );
        let bare = group.edited("Launch", None);
        assert_eq!(
            set_command(&grouped, Some(&bare))["group"],
            json!({"id": "g", "name": "Launch", "since": "tomorrow"})
        );
        let left = set_command(&grouped, None);
        assert_eq!(
            (&left["group"], &left["expectedGroup"]),
            (&json!(null), &raw)
        );
        let joins = set_command(&thread("b", json!(null)), Some(&group));
        assert_eq!(
            (&joins["group"], &joins["expectedGroup"]),
            (&raw, &json!(null))
        );
    }

    #[test]
    fn what_is_no_group_leaves_the_thread_ungrouped() {
        for group in [
            json!(null),
            json!("g"),
            json!([]),
            json!({}),
            json!({"id": "g"}),
            json!({"id": "g", "name": "  "}),
            json!({"id": 4, "name": "Release"}),
        ] {
            assert_eq!(thread("a", group.clone()).group, None, "{group}");
        }
        let absent: Thread = serde_json::from_value(json!({"id": "a"})).unwrap();
        assert_eq!(absent.group, None);
    }

    #[test]
    fn a_typed_name_is_cleaned_like_the_server_does() {
        assert_eq!(
            group_name("  Release\n\u{7}week "),
            Some("Release  week".into())
        );
        assert_eq!(group_name(" \n\t "), None);
        assert_eq!(group_name(&"x".repeat(200)).unwrap().len(), 80);
        // Each of these counts for two.
        assert_eq!(group_name(&"🚀".repeat(60)).unwrap().chars().count(), 40);
        let cut = group_name(&format!("{} y", "x".repeat(79))).unwrap();
        assert_eq!(cut, "x".repeat(79));
    }

    #[test]
    fn groups_show_only_on_a_server_that_has_them_and_with_the_setting_on() {
        let config = |capability: Value, setting: Value| {
            json!({"environment": {"capabilities": {"threadGroups": capability}},
                "settings": {"threadGroupsEnabled": setting}})
        };
        assert!(enabled(&config(json!(true), json!(true))));
        assert!(!enabled(&config(json!(true), json!(false))));
        assert!(!enabled(&config(json!(null), json!(true))));
        assert!(!supported(&json!({})) && !enabled(&json!({})));
    }

    #[test]
    fn a_thread_can_join_the_groups_still_open_by_name() {
        let group = |id: &str, name: &str| json!({"id": id, "name": name});
        let mut threads = vec![
            thread("a", group("1", "zebra")),
            thread("b", group("2", "Apple")),
            thread("c", group("3", "done")),
            thread("d", group("4", "archived")),
            thread(
                "e",
                json!({"id": "2", "name": "Apple", "icon": {"kind": "emoji", "emoji": "🍏"}}),
            ),
            thread("f", json!(null)),
        ];
        threads[2].settled_override = Some("settled".into());
        threads[3].archived_at = Some("2026-01-01T00:00:00.000Z".into());
        let listed = joinable(&threads);
        let names: Vec<&str> = listed.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Apple", "zebra"]);
        assert_eq!(listed[0].icon().unwrap()["emoji"], "🍏");
        let icons = icons(&threads);
        assert_eq!(icons["2"]["emoji"], "🍏");
        assert_eq!(icons.len(), 1);
    }

    #[test]
    fn folds_are_kept_by_section_and_bounded() {
        let none = Vec::new();
        assert!(!Section::Active.folds("g", &none) && !Section::Pinned.folds("g", &none));
        assert!(Section::Snoozed.folds("g", &none) && Section::Settled.folds("g", &none));

        let folded = Section::Active.turn("g", &none);
        assert_eq!(folded, ["g"]);
        assert!(
            Section::Pinned.folds("g", &folded),
            "kept when it is pinned"
        );
        assert!(Section::Settled.folds("g", &folded), "a shelf has its own");
        let opened = Section::Settled.turn("g", &folded);
        assert_eq!(opened, ["g", "settled:g"]);
        assert!(!Section::Settled.folds("g", &opened));
        assert_eq!(Section::Active.turn("g", &opened), ["settled:g"]);

        let many: Vec<String> = (0..FOLD_LIMIT).map(|n| format!("old-{n}")).collect();
        let next = Section::Active.turn("g", &many);
        assert_eq!(next.len(), FOLD_LIMIT);
        assert_eq!((next[0].as_str(), next[199].as_str()), ("old-1", "g"));
    }
}
