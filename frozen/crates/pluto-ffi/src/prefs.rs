//! The phone's own settings, the desktop's client settings it shares
//! (`timestampFormat`, `diffIgnoreWhitespace`, `diffFilesCollapsed`,
//! `confirmThreadDelete`, with the desktop's defaults), kept as JSON in the
//! app's private files.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::store::Store;

const FILE: &str = "settings.json";

#[derive(Clone)]
pub struct Prefs {
    values: Value,
    store: Store,
}

impl Prefs {
    fn defaults() -> Value {
        json!({
            "timestampFormat": "locale",
            "diffIgnoreWhitespace": true,
            "diffFilesCollapsed": true,
            "confirmThreadDelete": true,
        })
    }

    pub fn load(dir: Option<&Path>) -> Self {
        let mut values = Self::defaults();
        let store = Store::new(dir, FILE, "Settings");
        let saved = store
            .read()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());
        if let (Some(target), Some(Value::Object(saved))) = (values.as_object_mut(), saved) {
            target.extend(saved);
        }
        Self { values, store }
    }

    /// Tells `hub` of a write that fails, once it exists.
    pub fn report_to(&mut self, hub: &Arc<crate::Hub>) {
        self.store.report_to(hub);
    }

    pub fn get(&self, key: &str) -> &Value {
        &self.values[key]
    }

    pub fn flag(&self, key: &str) -> bool {
        self.values[key] == true
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.values[key] = value;
        self.store.write(self.values.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Silent;
    impl crate::Listener for Silent {
        fn changed(&self) {}
    }

    /// Settings the phone cannot write say so in a toast, rather than the change being lost
    /// unseen: here the files' folder is a file.
    #[test]
    fn a_write_that_fails_is_shown() {
        let root = std::env::temp_dir().join(format!("pluto-prefs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let blocker = root.join("not-a-folder");
        std::fs::write(&blocker, "").unwrap();
        let core = crate::Core::new(
            blocker.to_string_lossy().into_owned(),
            true,
            std::sync::Arc::new(Silent),
        );
        core.set_notifications(true);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let toast = loop {
            let toast = core.hub.lock().session.toast.clone();
            if toast.is_some() || std::time::Instant::now() > deadline {
                break toast;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        std::fs::remove_dir_all(&root).unwrap();
        let (text, _) = toast.expect("no toast said the settings were not saved");
        assert!(text.contains("could not be saved"), "{text}");
    }

    #[test]
    fn defaults_follow_the_desktop() {
        let prefs = Prefs::load(None);
        assert!(prefs.flag("diffFilesCollapsed"));
        assert_eq!(prefs.get("timestampFormat"), "locale");
    }
}
