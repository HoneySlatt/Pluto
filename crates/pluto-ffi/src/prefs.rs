//! The phone's own settings, the desktop's client settings it shares
//! (`timestampFormat`, `diffIgnoreWhitespace`, `diffFilesCollapsed`,
//! `confirmThreadDelete`, with the desktop's defaults), kept as JSON in the
//! app's private files.

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use serde_json::{Value, json};

const FILE: &str = "settings.json";

#[derive(Clone)]
pub struct Prefs {
    values: Value,
    dir: Option<PathBuf>,
    /// Where a write that failed is told, as a toast.
    hub: Weak<crate::Hub>,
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

    pub fn load(dir: Option<PathBuf>) -> Self {
        let mut values = Self::defaults();
        let saved = dir
            .as_ref()
            .and_then(|dir| std::fs::read_to_string(dir.join(FILE)).ok())
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());
        if let (Some(target), Some(Value::Object(saved))) = (values.as_object_mut(), saved) {
            target.extend(saved);
        }
        Self {
            values,
            dir,
            hub: Weak::new(),
        }
    }

    /// Tells `hub` of a write that fails, once it exists.
    pub fn report_to(&mut self, hub: &Arc<crate::Hub>) {
        self.hub = Arc::downgrade(hub);
    }

    pub fn get(&self, key: &str) -> &Value {
        &self.values[key]
    }

    pub fn flag(&self, key: &str) -> bool {
        self.values[key] == true
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.values[key] = value;
        // Written off the caller's thread (the interface's), durably, so a
        // crash never leaves half a file; a failure shows as a toast.
        // The latest settings wait in `LATEST`; each writer takes them, so
        // two quick changes never land out of order.
        static LATEST: std::sync::Mutex<Option<(PathBuf, String)>> = std::sync::Mutex::new(None);
        static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        if let Some(dir) = self.dir.clone() {
            *LATEST.lock().unwrap_or_else(|p| p.into_inner()) =
                Some((dir, self.values.to_string()));
            let hub = self.hub.clone();
            std::thread::spawn(move || {
                let _writing = WRITING.lock().unwrap_or_else(|p| p.into_inner());
                let latest = LATEST.lock().unwrap_or_else(|p| p.into_inner()).take();
                let Some((dir, text)) = latest else {
                    return;
                };
                let written = pluto_core::durable::write(&dir.join(FILE), text.as_bytes());
                if let (Err(error), Some(hub)) = (written, hub.upgrade()) {
                    hub.update(|app, _| {
                        app.session
                            .show_toast(format!("Settings could not be saved: {error}"));
                    });
                }
            });
        }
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
