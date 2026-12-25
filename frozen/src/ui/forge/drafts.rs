//! The words typed on the pages of a forge and not sent, each kept for its own page and across a
//! restart.

use std::collections::BTreeMap;
use std::ops::Bound;
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{Value, json};

use crate::ui::toasts::{Kind, Toast};

/// The pause in typing before they are saved.
const PAUSE: Duration = Duration::from_millis(800);
/// What was typed on one page, by the names of its fields. One that is there and empty is a text
/// that is being emptied.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Words {
    fields: BTreeMap<String, String>,
    changed: bool,
    /// Another one each time they were put back changed; 0 when there are none.
    version: u64,
}

impl Words {
    /// Tells what was typed from what was there before, from one frame to the next: what is worked
    /// out from them is worked out once.
    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    /// Those of the fields whose name starts with `prefix`, by their names.
    pub(crate) fn of<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        let from = self
            .fields
            .range::<str, _>((Bound::Included(prefix), Bound::Unbounded));
        from.take_while(move |(name, _)| name.starts_with(prefix))
            .map(|(name, text)| (name.as_str(), text.as_str()))
    }

    pub(crate) fn get(&self, field: &str) -> Option<&str> {
        self.fields.get(field).map(String::as_str)
    }

    pub(crate) fn has(&self, field: &str) -> bool {
        self.fields.contains_key(field)
    }

    pub(crate) fn set(&mut self, field: &str, text: String) {
        if self.get(field) != Some(&text) {
            self.fields.insert(field.to_owned(), text);
            self.changed = true;
        }
    }

    pub(crate) fn remove(&mut self, field: &str) {
        self.changed |= self.fields.remove(field).is_some();
    }

    pub(crate) fn clear(&mut self) {
        self.changed |= !self.fields.is_empty();
        self.fields.clear();
    }

    /// `text` has reached the forge: it goes, unless it was changed while it was on its way.
    pub(crate) fn sent(&mut self, field: &str, text: &str) {
        if self.get(field) == Some(text) {
            self.remove(field);
        }
    }
}

/// The words of every page, the last ones typed last.
#[derive(Debug, Default)]
pub(crate) struct Drafts {
    pages: Vec<(String, Words)>,
    /// Since when some of them are not saved.
    changed: Option<Instant>,
    /// The last `Words::version` given.
    version: u64,
}

impl Drafts {
    /// More pages than anybody leaves words on: past it, those left the longest ago go.
    pub(crate) const PAGES: usize = 256;

    /// From what the last run saved.
    pub(crate) fn read(saved: &Value) -> Self {
        let mut version = 0;
        let pages = saved.as_array().into_iter().flatten().filter_map(|page| {
            let fields = page["fields"].as_object()?.iter();
            let fields = fields.filter_map(|(name, text)| Some((name, text.as_str()?)));
            version += 1;
            let words = Words {
                fields: fields
                    .map(|(name, text)| (name.clone(), text.to_owned()))
                    .collect(),
                changed: false,
                version,
            };
            Some((page["page"].as_str()?.to_owned(), words))
        });
        Self {
            pages: pages.collect(),
            changed: None,
            version,
        }
    }

    pub(crate) fn to_json(&self) -> Value {
        let pages = self
            .pages
            .iter()
            .map(|(page, words)| json!({"page": page, "fields": words.fields}));
        Value::Array(pages.collect())
    }

    /// The words of a page, to be looked at.
    pub(crate) fn page(&self, page: &str) -> Option<&Words> {
        let mut pages = self.pages.iter();
        pages.find(|(of, _)| of == page).map(|(_, words)| words)
    }

    /// The words of a page, to be put back once it was drawn.
    pub(crate) fn take(&mut self, page: &str) -> Words {
        let place = self.pages.iter_mut().find(|(of, _)| of == page);
        place
            .map(|(_, words)| std::mem::take(words))
            .unwrap_or_default()
    }

    /// Puts back the words of a page; the one whose words went to make room for them.
    pub(crate) fn put(&mut self, page: &str, mut words: Words, now: Instant) -> Option<String> {
        let place = self.pages.iter().position(|(of, _)| of == page);
        if !std::mem::take(&mut words.changed) {
            if let Some(place) = place {
                self.pages[place].1 = words;
            }
            return None;
        }
        self.changed = Some(now);
        self.version += 1;
        words.version = self.version;
        self.pages.retain(|(of, _)| of != page);
        if words.fields.is_empty() {
            return None;
        }
        let full = self.pages.len() >= Self::PAGES;
        let gone = full.then(|| self.pages.remove(0).0);
        self.pages.push((page.to_owned(), words));
        gone
    }

    /// Tells that the words left on `place` went to make room for others.
    pub(crate) fn gone(place: &str) -> Toast {
        let title = "The oldest words that were not sent are gone";
        let pages = Self::PAGES;
        Toast::new(Kind::Warning, title).description(format!(
            "Pluto keeps those of {pages} pages. These were left on {place}."
        ))
    }

    /// How long until they are to be saved, `None` when they are.
    pub(crate) fn unsaved(&self, now: Instant) -> Option<Duration> {
        let since = now.saturating_duration_since(self.changed?);
        Some(PAUSE.saturating_sub(since))
    }

    /// Whether the pause in typing is over, and they are to be saved now; the frame of its end is
    /// asked for before it is.
    pub(crate) fn due(&mut self, ctx: &egui::Context, now: Instant) -> bool {
        match self.unsaved(now) {
            None => false,
            Some(Duration::ZERO) => {
                self.saved();
                true
            }
            Some(left) => {
                ctx.request_repaint_after(left);
                false
            }
        }
    }

    pub(crate) fn saved(&mut self) {
        self.changed = None;
    }
}
