//! Searching the threads' messages (`state/queries.ts`'s `useThreadSearch`,
//! `orchestration.searchThreads`, `ThreadSearchMatch.tsx`): once typing
//! pauses (200ms) on two characters or more, the server returns the threads
//! whose messages match, with an excerpt. The command palette lists them
//! with their thread rows, showing "You:" or "Agent:" and the excerpt; the
//! Chat mode's sidebar lists them with its chats (Pluto, not upstream).
//! In Chat mode both search the chats and those of every chat project, and
//! no other thread.
//!
//! A thread found so opens at the message that matched (`cite`'s
//! `open_found`), which an older server does not name.
//!
//! Not ported: searching several environments (this client has one).

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Color32, Pos2, Rect, Ui};
use serde_json::{Value, json};

use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::command_menu::fold;
use crate::ui::widgets;

/// What the keys of its requests start with.
const KEY: &str = "thread-search";
/// `THREAD_SEARCH_DEBOUNCE_MS`.
const DEBOUNCE: Duration = Duration::from_millis(200);
/// The longest query that the server takes, in UTF-16 units.
const LONGEST: usize = 200;
/// How many projects an older server takes at once, and how many matches
/// both give at most.
const PROJECTS: usize = 20;
const MATCHES: usize = 50;

/// A thread's best message match.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Match {
    /// The user wrote it (else the agent).
    pub(crate) user: bool,
    pub(crate) snippet: String,
    /// The message, when the server says which.
    pub(crate) message_id: Option<String>,
}

/// The threads found, the best match first.
pub(crate) type Found = Arc<Vec<(String, Match)>>;

/// Who searches, each with its own words.
#[derive(Clone, Copy)]
pub(crate) enum Seeker {
    Palette,
    ChatSidebar,
}

#[derive(Default)]
pub(crate) struct ThreadSearch {
    /// The query typed, and when (egui's clock).
    typed: Option<(String, f64)>,
    asked: String,
    /// The requests for `asked` that the server has not answered.
    awaited: Vec<String>,
    found: Found,
}

/// `query` as the server takes it.
fn asked(query: &str) -> &str {
    let query = query.trim();
    let mut units = 0;
    let end = query.char_indices().find(|(_, c)| {
        units += c.len_utf16();
        units > LONGEST
    });
    query[..end.map_or(query.len(), |(at, _)| at)].trim_end()
}

/// Whether the title of a thread has every word of `query`, whatever their
/// accents: it is found by its name then, whatever its messages say.
pub(crate) fn named(title: &str, query: &str) -> bool {
    let title = fold(title);
    let query = fold(query);
    query.split_whitespace().all(|word| title.contains(word))
}

impl App {
    /// The threads whose messages match `query`; asks the server once
    /// typing pauses. None while it has not answered for these very words.
    pub(crate) fn thread_search(
        &mut self,
        ctx: &egui::Context,
        seeker: Seeker,
        query: &str,
    ) -> Option<Found> {
        let query = asked(query);
        let search = &mut self.thread_search[seeker as usize];
        if query.chars().count() < 2 {
            *search = ThreadSearch::default();
            return Some(Found::default());
        }
        if query != search.asked {
            let now = ctx.input(|i| i.time);
            let since = match &search.typed {
                Some((typed, since)) if typed == query => *since,
                _ => {
                    search.typed = Some((query.to_owned(), now));
                    now
                }
            };
            let left = DEBOUNCE.as_secs_f64() - (now - since);
            if left > 0.0 {
                ctx.request_repaint_after(Duration::from_secs_f64(left));
                return None;
            }
            // The server is asked once it is back, which draws a frame.
            if self.link.lost().is_some() {
                return None;
            }
            self.ask_messages(seeker, query);
        }
        let search = &self.thread_search[seeker as usize];
        search.awaited.is_empty().then(|| search.found.clone())
    }

    /// The connection dropped: what the server did not answer is asked again.
    pub(crate) fn thread_searches_lost(&mut self) {
        for search in &mut self.thread_search {
            if !search.awaited.is_empty() {
                *search = ThreadSearch::default();
            }
        }
    }

    fn ask_messages(&mut self, seeker: Seeker, query: &str) {
        let requests: Vec<Value> = if self.chat_mode() {
            let projects = self.searched_projects();
            let some = projects.chunks(PROJECTS);
            some.map(|some| json!({"query": query, "limit": MATCHES, "projectIds": some}))
                .collect()
        } else {
            vec![json!({"query": query})]
        };
        // The words are in the key: who asks for the same ones has the same answer.
        let key = |part| match part {
            0 => format!("{KEY}:{query}"),
            _ => format!("{KEY}-{part}:{query}"),
        };
        let requests = requests.into_iter().enumerate();
        let requests: Vec<(String, Value)> = requests.map(|(n, r)| (key(n), r)).collect();
        self.thread_search[seeker as usize] = ThreadSearch {
            typed: None,
            asked: query.to_owned(),
            awaited: requests.iter().map(|(key, _)| key.clone()).collect(),
            found: Found::default(),
        };
        for (key, request) in requests {
            self.send_request(key, "orchestration.searchThreads", request);
        }
    }

    /// `orchestration.searchThreads`' answer; true when `key` was one. That
    /// to words no longer searched is dropped.
    pub(crate) fn thread_search_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if !key.starts_with(KEY) {
            return false;
        }
        for search in &mut self.thread_search {
            if let Some(at) = search.awaited.iter().position(|awaited| awaited == key) {
                search.awaited.swap_remove(at);
                Arc::make_mut(&mut search.found).extend(matches(result.as_ref().ok()));
            }
        }
        true
    }
}

/// The user's and the agent's matches, the best of each thread.
fn matches(value: Option<&Value>) -> Vec<(String, Match)> {
    let mut out: Vec<(String, Match)> = Vec::new();
    for m in value
        .and_then(|v| v["matches"].as_array())
        .into_iter()
        .flatten()
    {
        let (Some(thread), Some(source)) = (m["threadId"].as_str(), m["source"].as_str()) else {
            continue;
        };
        let written = source == "user" || source == "assistant";
        if !written || out.iter().any(|(other, _)| other == thread) {
            continue;
        }
        let found = Match {
            user: source == "user",
            snippet: m["snippet"].as_str().unwrap_or_default().to_owned(),
            message_id: m["messageId"].as_str().map(str::to_owned),
        };
        out.push((thread.to_owned(), found));
    }
    out
}

/// `ThreadSearchMatchExcerpt`: "You:" or "Agent:", then the excerpt, on one
/// 12px line.
pub(crate) fn paint_excerpt(ui: &Ui, rect: Rect, found: &Match) {
    let small = font(12.0, Weight::Regular);
    let (label, color) = if found.user {
        ("You:", theme::BLUE_500)
    } else {
        ("Agent:", Color32::from_rgb(0, 188, 125))
    };
    let width = widgets::text_in(ui, rect, label, small.clone(), color);
    let snippet: String = found
        .snippet
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    widgets::text_in(
        ui,
        Rect::from_min_max(Pos2::new(rect.left() + width + 4.0, rect.top()), rect.max),
        &snippet,
        small,
        theme::alpha(theme::muted_foreground(), 0.85),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_keep_each_thread_best_message() {
        let value = json!({"matches": [
            {"threadId": "a", "source": "assistant", "snippet": "the parser", "messageId": "m"},
            {"threadId": "a", "source": "user", "snippet": "later"},
            {"threadId": "b", "source": "title", "snippet": "x"},
            {"threadId": "c", "source": "user", "snippet": "fix the parser"},
        ]});
        let found = matches(Some(&value));
        let ids: Vec<&str> = found.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["a", "c"]);
        assert!(!found[0].1.user);
        assert_eq!(found[0].1.message_id.as_deref(), Some("m"));
        assert_eq!(found[1].1.snippet, "fix the parser");
        assert_eq!(found[1].1.message_id, None);
    }

    #[test]
    fn a_query_is_cut_between_two_characters() {
        assert_eq!(asked("  two words "), "two words");
        // Two units each: the last one would be cut in half.
        let long = format!("a{}", "🦀".repeat(120));
        assert_eq!(asked(&long).encode_utf16().count(), 199);
        assert_eq!(asked(&format!("{} b", "a".repeat(199))), "a".repeat(199));
    }

    #[test]
    fn a_title_has_the_words_in_any_order() {
        assert!(named("Trip to Osaka", "osaka trip"));
        assert!(named("Dîner", "diner") && named("Diner", "dîner"));
        assert!(!named("Trip to Osaka", "osaka kyoto"));
    }
}
