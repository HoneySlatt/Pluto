//! Thread tags (`contracts/threadTags.ts`, `client-runtime/state/threadTagFilter.ts`): the labels
//! a thread carries, and the ones whose threads stay out of the lists. Two tags are the same when
//! they read the same, case included.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::model::{Thread, command};
use crate::thread_groups::one_line;

/// The most a tag holds, in UTF-16 units.
const TAG_LIMIT: usize = 64;

/// A typed tag as the server accepts it, or `None` when nothing is left.
pub fn tag(typed: &str) -> Option<String> {
    one_line(typed, TAG_LIMIT)
}

/// Whether this server has tags: it has no capability to say so, but one that has them always
/// sends the settings that hide them.
pub fn supported(config: &Value) -> bool {
    config["settings"]["hiddenThreadTags"].is_array()
}

/// `thread.tag.set`.
pub fn set_command(thread_id: &str, tag: &str, tagged: bool) -> Value {
    let mut set = command("thread.tag.set", thread_id);
    set["tag"] = json!(tag);
    set["tagged"] = json!(tagged);
    set
}

/// `hiddenThreadTags`, filter on or off. A hand-edited entry may carry spaces.
pub fn hidden_tags(config: &Value) -> Vec<String> {
    config["settings"]["hiddenThreadTags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `hideTaggedThreads`: whether the filter is on.
pub fn hiding(config: &Value) -> bool {
    config["settings"]["hideTaggedThreads"] == true
}

/// `hiddenThreadTags` once `tag` is hidden or shown. What the list holds that this client cannot
/// read stays.
pub fn with_hidden(config: &Value, tag: &str, hide: bool) -> Value {
    let mut entries = config["settings"]["hiddenThreadTags"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let is_tag = |entry: &Value| entry.as_str().is_some_and(|entry| entry.trim() == tag);
    if !hide {
        entries.retain(|entry| !is_tag(entry));
    } else if !entries.iter().any(is_tag) {
        entries.push(json!(tag));
    }
    Value::Array(entries)
}

/// The tags in use and the hidden ones, those of the most threads first.
pub fn known<'a>(threads: impl IntoIterator<Item = &'a Thread>, hidden: &[String]) -> Vec<String> {
    let mut uses: HashMap<&str, usize> = hidden.iter().map(|tag| (tag.as_str(), 0)).collect();
    for tag in threads.into_iter().flat_map(|thread| &thread.tags) {
        *uses.entry(tag).or_default() += 1;
    }
    let mut tags: Vec<(&str, usize)> = uses.into_iter().collect();
    tags.sort_by_cached_key(|(tag, uses)| {
        (
            std::cmp::Reverse(*uses),
            tag.to_lowercase(),
            (*tag).to_owned(),
        )
    });
    tags.into_iter().map(|(tag, _)| tag.to_owned()).collect()
}

/// `visibilityParentKey`: the thread a subagent, side chat or delegated task is hidden with.
fn parent(thread: &Thread) -> Option<&str> {
    let lineage = &thread.lineage;
    if thread.is_aside()
        && let Some(parent) = &lineage.parent_thread_id
    {
        return Some(parent);
    }
    thread.delegated_from.as_ref()?["threadId"].as_str()
}

/// `hiddenThreadKeys`: the threads the filter hides. One that belongs to another follows it, and
/// hides when the other is not loaded: its tag is then unknown. Threads that follow each other in
/// a circle stay shown.
pub fn hidden_threads<'a>(
    threads: impl IntoIterator<Item = &'a Thread>,
    hidden: &[String],
) -> HashSet<&'a str> {
    if hidden.is_empty() {
        return HashSet::new();
    }
    let loaded: HashMap<&str, &Thread> = threads
        .into_iter()
        .map(|thread| (thread.id.as_str(), thread))
        .collect();
    let is_hidden = |thread: &'a Thread| {
        let mut thread = thread;
        // No chain is longer than the threads there are: past it, it is a circle.
        for _ in 0..loaded.len() {
            match parent(thread) {
                None => return thread.tags.iter().any(|tag| hidden.contains(tag)),
                Some(parent) => match loaded.get(parent) {
                    Some(next) => thread = next,
                    None => return true,
                },
            }
        }
        false
    };
    loaded
        .values()
        .filter(|thread| is_hidden(thread))
        .map(|thread| thread.id.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: &str, fields: Value) -> Thread {
        let mut raw = json!({"id": id});
        raw.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        serde_json::from_value(raw).unwrap()
    }

    #[test]
    fn a_thread_carries_its_tags_and_opens_whatever_was_sent() {
        let tags = |tags: Value| thread("a", json!({"tags": tags})).tags;
        assert_eq!(tags(json!(["later", "Later"])), ["later", "Later"]);
        for unreadable in [json!(null), json!("later"), json!([1]), json!({})] {
            assert!(tags(unreadable.clone()).is_empty(), "{unreadable}");
        }
        assert!(thread("a", json!({})).tags.is_empty());
    }

    #[test]
    fn a_tag_is_set_and_taken_off_by_its_exact_text() {
        let set = set_command("a", "Next week", true);
        assert_eq!(
            set,
            json!({"type": "thread.tag.set", "commandId": set["commandId"], "threadId": "a",
                "tag": "Next week", "tagged": true})
        );
        assert_eq!(set_command("a", "x", false)["tagged"], false);
        assert_eq!(tag("  Next\tweek "), Some("Next week".into()));
        assert_eq!(tag(" \u{1} "), None);
        assert_eq!(tag(&"x".repeat(80)).unwrap().len(), 64);
    }

    #[test]
    fn a_server_without_the_settings_has_no_tags() {
        assert!(!supported(
            &json!({"settings": {"sidebarAutoSettleAfterDays": 3}})
        ));
        assert!(!supported(&json!({})));
        assert!(supported(&json!({"settings": {"hiddenThreadTags": []}})));
    }

    #[test]
    fn hiding_a_tag_keeps_the_rest_of_the_list() {
        let config = json!({"settings": {"hiddenThreadTags": [" private ", 4, "", "later"],
            "hideTaggedThreads": true}});
        assert_eq!(hidden_tags(&config), ["private", "later"]);
        assert!(hiding(&config) && !hiding(&json!({})));
        assert_eq!(
            with_hidden(&config, "old", true),
            json!([" private ", 4, "", "later", "old"])
        );
        assert_eq!(
            with_hidden(&config, "later", true),
            config["settings"]["hiddenThreadTags"]
        );
        assert_eq!(
            with_hidden(&config, "private", false),
            json!([4, "", "later"])
        );
    }

    #[test]
    fn suggestions_lead_with_the_tags_most_used() {
        let threads = [
            thread("a", json!({"tags": ["later", "bug"]})),
            thread("b", json!({"tags": ["bug"]})),
            thread("c", json!({"tags": ["Alpha"]})),
        ];
        let known = known(&threads, &["private".into(), "bug".into()]);
        assert_eq!(known, ["bug", "Alpha", "later", "private"]);
    }

    #[test]
    fn children_hide_with_the_thread_they_belong_to() {
        let child = |id: &str, parent: &str, relationship: &str| {
            thread(
                id,
                json!({"lineage": {"parentThreadId": parent, "rootThreadId": parent,
                    "relationshipToParent": relationship}}),
            )
        };
        let mut side = child("side", "tagged", "fork");
        side.lineage.side_chat = Some(true);
        let threads = [
            thread("tagged", json!({"tags": ["later"]})),
            thread("plain", json!({"tags": ["Later"]})),
            child("subagent", "tagged", "subagent"),
            child("below", "subagent", "subagent"),
            side,
            // A fork is a thread of its own.
            child("fork", "tagged", "fork"),
            child("orphan", "elsewhere", "subagent"),
            thread(
                "delegated",
                json!({"delegatedFrom": {"environmentId": "e", "threadId": "tagged"}}),
            ),
            child("left", "right", "subagent"),
            child("right", "left", "subagent"),
        ];
        let mut hidden: Vec<&str> = hidden_threads(&threads, &["later".into()])
            .into_iter()
            .collect();
        hidden.sort_unstable();
        assert_eq!(
            hidden,
            ["below", "delegated", "orphan", "side", "subagent", "tagged"]
        );
        assert!(hidden_threads(&threads, &[]).is_empty());
    }
}
