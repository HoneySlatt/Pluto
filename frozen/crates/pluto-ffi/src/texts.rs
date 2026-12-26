//! What is typed in the composers and not sent yet, kept on the phone's disk: Android may stop the
//! app at any time while it is away. The interface holds the texts while it runs, and hands them
//! here when they change. A temporary chat's text is never written.
//!
//! Not kept: the attachments, and the answers typed to an agent's questions.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::Core;
use crate::compose::Target;
use crate::store::Store;

const FILE: &str = "drafts.json";

pub struct Texts {
    store: Store,
    /// What the file holds, by composer (`Target::key`).
    saved: BTreeMap<String, String>,
}

impl Texts {
    /// `dir`: the app's private folder, none to keep nothing.
    pub fn load(dir: Option<&Path>) -> Self {
        let store = Store::new(dir, FILE, "Drafts");
        let saved = store.read().and_then(|text| {
            let mut file: Value = serde_json::from_str(&text).ok()?;
            (file["version"] == 1).then_some(())?;
            serde_json::from_value(file["texts"].take()).ok()
        });
        Self {
            store,
            saved: saved.unwrap_or_default(),
        }
    }

    pub fn report_to(&mut self, hub: &Arc<crate::Hub>) {
        self.store.report_to(hub);
    }

    pub fn keep(&mut self, texts: BTreeMap<String, String>) {
        if self.saved != texts {
            self.store
                .write(json!({"version": 1, "texts": texts}).to_string());
            self.saved = texts;
        }
    }
}

#[uniffi::export]
impl Core {
    /// The composers' texts as the app left them, by composer key.
    pub fn kept_texts(&self) -> HashMap<String, String> {
        self.read(|app| app.texts.saved.clone().into_iter().collect())
    }

    /// Keeps the composers' texts, all of them, in place of those kept before.
    pub fn keep_texts(&self, texts: HashMap<String, String>) {
        let mut app = self.hub.lock();
        let texts = texts
            .into_iter()
            .filter(|(key, text)| {
                let temporary = if *key == Target::Chat.key() {
                    app.drafts.temporary
                } else {
                    app.session.is_temporary(key)
                };
                !temporary && !text.trim().is_empty()
            })
            .collect();
        app.texts.keep(texts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    struct Silent;
    impl crate::Listener for Silent {
        fn changed(&self) {}
    }

    fn texts(list: &[(&str, &str)]) -> HashMap<String, String> {
        list.iter()
            .map(|(key, text)| (key.to_string(), text.to_string()))
            .collect()
    }

    #[test]
    fn what_was_typed_is_there_when_the_app_starts_again() {
        let dir = std::env::temp_dir().join(format!("pluto-texts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let start = || Core::new(dir.to_string_lossy().into_owned(), true, Arc::new(Silent));
        // The app starts again once the disk holds `wanted`.
        let finds = |wanted: &[(&str, &str)]| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while start().kept_texts() != texts(wanted) {
                assert!(Instant::now() < deadline, "{:?}", start().kept_texts());
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let core = start();
        assert!(core.kept_texts().is_empty());
        let long = "é🙂\n\"".repeat(100_000);
        core.keep_texts(texts(&[("chat", "Bonjour"), ("t", &long), ("code", " \n")]));
        finds(&[("chat", "Bonjour"), ("t", &long)]);

        // Sent, then a temporary chat: neither its text nor the one before stays.
        core.keep_texts(texts(&[("chat", "Bonjour")]));
        finds(&[("chat", "Bonjour")]);
        core.hub.lock().drafts.temporary = true;
        core.keep_texts(texts(&[("chat", "Between us")]));
        finds(&[]);

        for broken in ["", "{", r#"{"version":1,"texts":[]}"#, r#"{"version":2}"#] {
            std::fs::write(dir.join(FILE), broken).unwrap();
            assert!(start().kept_texts().is_empty(), "{broken:?}");
        }

        let core = start();
        core.keep_texts(texts(&[("code", "Fix it")]));
        finds(&[("code", "Fix it")]);
        // Another server's threads are not these.
        core.disconnect();
        finds(&[]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
