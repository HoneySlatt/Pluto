//! What a card of the sidebar and the thread details card show, chosen in Settings → Appearance
//! (`shared/sidebarRowLayout.ts`, `client-runtime/threadRowLayout.ts`, `threadDetailsItems.ts`).
//!
//! Both are kept with the device's settings as T3 keeps them, and only once they differ from the
//! default, which then may change for everyone else. What is not understood there stays where it is:
//! an item that a later version added, or one that Pluto does not draw and so does not offer.
//!
//! Not ported: placing the items on the card's lines, their short forms and the rows' height; the
//! order of the details, and the list on the card's right click.

use serde_json::{Value, json};

use crate::app::App;
use crate::model::Thread;
use crate::ui::settings::Store;
use crate::ui::toasts::{Kind, Toast};

/// The client setting of the sidebar's cards: the items on each line, in order, and those hidden.
pub(crate) const ROW_LAYOUT: &str = "sidebarRowLayout";
/// The client setting of the details card: the items shown or not, where it is not the default.
pub(crate) const DETAILS: &str = "threadDetailsItems";

/// An item to show or not, as the settings list it.
pub(crate) struct Choice {
    pub id: &'static str,
    pub label: &'static str,
    pub on: bool,
    /// It always shows.
    pub fixed: bool,
}

/// `SIDEBAR_ROW_ITEMS`, without those Pluto's cards do not have: the environment (it is connected
/// to one), the linked issues and the running subagents.
const ROW_ITEMS: [(&str, &str); 8] = [
    (TITLE, "Thread title"),
    ("projectIcon", "Project icon"),
    ("projectName", "Project name"),
    ("branch", "Branch and worktree"),
    ("terminals", "Running terminals"),
    ("pullRequest", "Pull request"),
    ("agents", "Provider"),
    ("time", "Time and status"),
];
/// Every row needs it.
const TITLE: &str = "title";
const HIDDEN: &str = "hidden";

/// `DEFAULT_STORED_SIDEBAR_ROW_LAYOUT`: an item is `id` or `id:form`, a spacer may repeat.
///
/// T3 hides the branch. Pluto's cards showed it before they could be chosen, and nobody's sidebar
/// changes until they ask: it shows, where T3 puts it once it is asked for. So a layout that is T3's
/// default is a choice here, and is saved as one.
const DEFAULT_LAYOUT: [(&str, &[&str]); 4] = [
    ("top", &["projectIcon", "projectName", "spacer", "time"]),
    ("middle", &[TITLE]),
    (
        "bottom",
        &[
            "environment:wide",
            "branch:wide",
            "spacer",
            "terminals",
            "subagents",
            "pullRequest",
            "issues",
            "agents",
        ],
    ),
    (HIDDEN, &[]),
];

/// `THREAD_DETAILS_ITEMS`, those that Pluto's card has. All show by default.
const DETAIL_ITEMS: [(&str, &str); 7] = [
    ("workspace", "Local checkout or worktree"),
    ("branch", "Branch"),
    ("repositories", "Repositories"),
    ("servers", "Servers"),
    ("automations", "Automations"),
    ("lineage", "Lineage"),
    ("sideChats", "Side chats"),
];

/// Which items the sidebar's cards show, besides the title.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RowItems {
    pub project_icon: bool,
    pub project_name: bool,
    pub branch: bool,
    pub terminals: bool,
    pub pull_request: bool,
    pub provider: bool,
    /// The status shows even without the time.
    pub time: bool,
}

impl RowItems {
    fn of(layout: &Value) -> Self {
        let shows = |id| !hidden(layout, id);
        Self {
            project_icon: shows("projectIcon"),
            project_name: shows("projectName"),
            branch: shows("branch"),
            terminals: shows("terminals"),
            pull_request: shows("pullRequest"),
            provider: shows("agents"),
            time: shows("time"),
        }
    }

    /// Whether the last line of `thread`'s card has something to say, `terminal` telling that one of
    /// its terminals runs something. A line without folds away; a provider alone is not enough, and
    /// goes to the title's line (`resolveSidebarRowLines`). The branch keeps the line even of a
    /// thread that has none, unlike in T3: the cards are all as tall until it is hidden.
    pub(crate) fn has_details(self, thread: &Thread, terminal: bool) -> bool {
        self.branch
            || (self.terminals && terminal)
            || (self.pull_request
                && crate::ui::thread_pull_requests::current_link(&thread.pull_requests).is_some())
    }

    /// Whether the last line can hold anything, whatever the thread.
    pub(crate) fn any_details(self) -> bool {
        self.branch || self.terminals || self.pull_request || self.provider
    }
}

impl Default for RowItems {
    fn default() -> Self {
        Self::of(&Value::Null)
    }
}

/// The item's id, without its form.
fn id_of(item: &str) -> &str {
    item.split(':').next().unwrap_or(item)
}

/// The line that `layout` puts `id` on, when it names it.
fn line_of(layout: &Value, id: &str) -> Option<&'static str> {
    let names = |line: &str| {
        let items = layout[line].as_array().into_iter().flatten();
        items
            .filter_map(Value::as_str)
            .any(|item| id_of(item) == id)
    };
    let mut lines = DEFAULT_LAYOUT.iter().map(|(line, _)| *line);
    lines.find(|line| names(line))
}

/// Whether `layout` leaves `id` out of the card; one that it does not name shows, as by default.
fn hidden(layout: &Value, id: &str) -> bool {
    id != TITLE && line_of(layout, id) == Some(HIDDEN)
}

/// `resolveSidebarRowLayout`: each line and its items, those saved, if any are, then those that the
/// saved ones do not name.
fn lines_of(layout: &Value) -> [(&'static str, Vec<Value>); 4] {
    let saved = |line: &str| layout[line].as_array().filter(|items| !items.is_empty());
    let any = DEFAULT_LAYOUT.iter().any(|(line, _)| saved(line).is_some());
    DEFAULT_LAYOUT.map(|(line, items)| {
        let mut all = saved(line).cloned().unwrap_or_default();
        let missing = items.iter().filter(|item| {
            let id = id_of(item);
            !any || (id != "spacer" && line_of(layout, id).is_none())
        });
        all.extend(missing.map(|item| json!(item)));
        (line, all)
    })
}

/// Whether `value` was saved, in a form that is not the one expected: it is kept as it is.
fn unreadable(value: &Value, expected: fn(&Value) -> bool) -> bool {
    !value.is_null() && !expected(value)
}

/// `layout` with `id` shown or hidden, `{}` once it is the default again. An item that comes back
/// goes to its default place; should that line be unreadable, it is named nowhere, and so shows.
/// `layout` itself when it has nowhere to note that an item is hidden.
fn with_row_item(layout: &Value, id: &str, shown: bool) -> Value {
    let kept = |line: &str| unreadable(&layout[line], Value::is_array);
    if id == TITLE
        || shown != hidden(layout, id)
        || unreadable(layout, Value::is_object)
        || (!shown && kept(HIDDEN))
    {
        return layout.clone();
    }
    let is_one_of = |ids: &[&str], item: &Value| {
        let item = item.as_str().map(id_of);
        item.is_some_and(|item| ids.contains(&item))
    };
    let mut lines = lines_of(layout);
    let mut moved = json!(id);
    for (_, items) in &mut lines {
        while let Some(at) = items.iter().position(|item| is_one_of(&[id], item)) {
            moved = items.remove(at);
        }
    }
    let place = default_place(id).filter(|_| shown);
    let (line, before) = place.unwrap_or((HIDDEN, Vec::new()));
    for (_, items) in lines.iter_mut().filter(|(name, _)| *name == line) {
        let last = items.iter().rposition(|item| is_one_of(&before, item));
        let at = if shown {
            last.map_or(0, |last| last + 1)
        } else {
            items.len()
        };
        items.insert(at, moved.clone());
    }
    // `keep`, and what a later version adds.
    let mut next = layout.as_object().cloned().unwrap_or_default();
    next.retain(|key, _| kept(key) || !DEFAULT_LAYOUT.iter().any(|(line, _)| line == key));
    if next.is_empty() && is_default(&lines) {
        return json!({});
    }
    let lines = lines.into_iter().filter(|(line, _)| !kept(line));
    next.extend(lines.map(|(line, items)| (line.to_owned(), Value::Array(items))));
    Value::Object(next)
}

/// The line where `id` shows by default, and what comes before it there.
fn default_place(id: &str) -> Option<(&'static str, Vec<&'static str>)> {
    DEFAULT_LAYOUT.iter().find_map(|(line, items)| {
        let at = items.iter().position(|item| id_of(item) == id)?;
        Some((*line, items[..at].iter().map(|item| id_of(item)).collect()))
    })
}

/// `isDefaultSidebarRowLayout`: a form that is an item's first one may be left out.
fn is_default(lines: &[(&'static str, Vec<Value>); 4]) -> bool {
    fn plain(item: &str) -> &str {
        let wide = item.strip_suffix(":wide");
        wide.or(item.strip_suffix(":truncate")).unwrap_or(item)
    }
    lines
        .iter()
        .zip(DEFAULT_LAYOUT)
        .all(|((_, items), (_, default))| {
            let items = items.iter().map(|item| item.as_str().map(plain));
            items.eq(default.iter().map(|item| Some(plain(item))))
        })
}

/// `resolveThreadDetailsVisibility`.
fn detail_shows(kept: &Value, id: &str) -> bool {
    kept[id]
        .as_bool()
        .unwrap_or_else(|| detail_default(kept, id))
}

/// `SPLIT_FROM`: an item that was part of another one starts as that one was set.
fn detail_default(kept: &Value, id: &str) -> bool {
    let whole = match id {
        "workspace" => "environment",
        "repositories" => "gitActions",
        _ => return true,
    };
    kept[whole].as_bool().unwrap_or(true)
}

/// `setThreadDetailsItem`; `kept` itself when it cannot hold a choice.
fn with_detail(kept: &Value, id: &str, shown: bool) -> Value {
    if unreadable(kept, Value::is_object) {
        return kept.clone();
    }
    let mut next = kept.as_object().cloned().unwrap_or_default();
    next.remove(id);
    if shown != detail_default(kept, id) {
        next.insert(id.into(), json!(shown));
    }
    Value::Object(next)
}

impl App {
    pub(crate) fn row_items(&self) -> RowItems {
        RowItems::of(&self.client_settings[ROW_LAYOUT])
    }

    pub(crate) fn detail_shows(&self, id: &str) -> bool {
        detail_shows(&self.client_settings[DETAILS], id)
    }

    /// The items that the setting `key` shows or not.
    pub(crate) fn shown_choices(&self, key: &str) -> Vec<Choice> {
        let kept = &self.client_settings[key];
        let (items, shows): (&[_], fn(&Value, &str) -> bool) = match key {
            ROW_LAYOUT => (&ROW_ITEMS, |kept, id| !hidden(kept, id)),
            _ => (&DETAIL_ITEMS, detail_shows),
        };
        let choice = |&(id, label): &(&'static str, &'static str)| Choice {
            id,
            label,
            on: shows(kept, id),
            fixed: id == TITLE,
        };
        items.iter().map(choice).collect()
    }

    /// Shows `id` where the setting `key` hides it, or hides it.
    pub(crate) fn toggle_shown(&mut self, key: &str, id: &str) {
        let kept = &self.client_settings[key];
        let next = match key {
            ROW_LAYOUT => with_row_item(kept, id, hidden(kept, id)),
            _ => with_detail(kept, id, !detail_shows(kept, id)),
        };
        if next == *kept {
            let toast = Toast::new(Kind::Error, "Choice not saved").description(
                "What is saved is in a form that this version of Pluto does not read, and stays \
                 as it is. \"Reset to default\" starts over.",
            );
            self.toasts.add(toast);
            return;
        }
        self.update_setting(Store::Client, key, next);
    }
}

#[cfg(test)]
mod tests;
