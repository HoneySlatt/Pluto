//! What an agent offers in one folder, its skills and its commands
//! (`createProviderWorkspaceSnapshotRefreshAtomFamily`). The server looks for them only when asked:
//! a composer asks when it opens on a folder that nobody looked at, when the server lost what it
//! had found there, and when that is old and the menu opens. The answer comes with the providers.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::app::App;

pub(crate) const ANSWER: &str = "workspace-catalog:";

/// `PROVIDER_WORKSPACE_SNAPSHOT_TTL_MS`.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// `WORKSPACE_SNAPSHOT_RETRY_COOLDOWN_MS`.
const RETRY: Duration = Duration::from_secs(10);
/// `WORKSPACE_SNAPSHOT_MAX_ATTEMPTS`: a folder that is gone would be asked for ever.
const TRIES: u8 = 3;

/// What was asked, by the key of its request.
pub(super) type Asked = HashMap<String, Ask>;

#[derive(Default)]
pub(super) struct Ask {
    at: Option<Instant>,
    waits: bool,
    failed: u8,
    /// The server had looked at the folder when the composer was last drawn.
    had: bool,
}

impl Ask {
    /// Whether to ask now. `found` says whether the server has looked there, `old` whether that is
    /// to be done again.
    fn due(&mut self, found: bool, old: bool, now: Instant) -> bool {
        if self.had && !found {
            *self = Self::default();
        }
        self.had = found;
        let since = self.at.map(|at| now.duration_since(at));
        if since.is_some_and(|since| since >= FRESH) {
            self.failed = 0;
            self.waits = false;
        }
        let wait = match self.failed {
            1..TRIES => RETRY,
            _ => FRESH,
        };
        let due = (!found || old) && !self.waits && since.is_none_or(|since| since >= wait);
        if due {
            self.at = Some(now);
            self.waits = true;
        }
        due
    }
}

fn request_key(instance: &str, cwd: &str) -> String {
    format!("{ANSWER}{instance}\0{cwd}")
}

/// The whole of what the server found in `cwd`, once it has finished looking.
fn found<'a>(provider: &'a Value, cwd: &str) -> Option<&'a Value> {
    let folders = provider["workspaceSnapshots"].as_array()?;
    let folder = folders.iter().find(|folder| folder["cwd"] == cwd)?;
    let pending = ["slashCommandsPending", "modelsPending"].map(|key| folder[key] == true);
    (pending == [false; 2]).then_some(folder)
}

impl App {
    /// Called on every frame of a composer; `open` says whether its menu is.
    pub(super) fn follow_workspace_catalog(&mut self, draft: bool, open: bool) {
        let Some(cwd) = self.workspace_cwd() else {
            return;
        };
        let Some(provider) = self.composer_provider(draft) else {
            return;
        };
        let Some(instance) = provider["instanceId"].as_str().map(str::to_owned) else {
            return;
        };
        if provider["enabled"] == false {
            return;
        }
        let folder = found(provider, &cwd);
        let old = open
            && folder.is_some_and(|folder| {
                let at = folder["checkedAt"]
                    .as_str()
                    .and_then(crate::timeline::parse_time);
                let age = at.and_then(|at| (chrono::Utc::now() - at).to_std().ok());
                age.is_some_and(|age| age >= FRESH)
            });
        let (key, found) = (request_key(&instance, &cwd), folder.is_some());
        let ask = self.command_menu.asked.entry(key.clone()).or_default();
        if ask.due(found, old, Instant::now()) {
            let folder = json!({"instanceId": instance, "cwd": cwd});
            self.send_request(key, "server.refreshProviders", folder);
        }
    }

    /// The server looked in the folder, or could not: the next composer drawn there tries again.
    pub(crate) fn workspace_catalog_answered(&mut self, key: &str, result: &Result<Value, String>) {
        let Some((instance, cwd)) = key
            .strip_prefix(ANSWER)
            .and_then(|key| key.split_once('\0'))
        else {
            return;
        };
        let providers = result.as_ref().ok().and_then(|r| r["providers"].as_array());
        let complete = providers
            .into_iter()
            .flatten()
            .any(|provider| provider["instanceId"] == instance && found(provider, cwd).is_some());
        if let Some(ask) = self.command_menu.asked.get_mut(key) {
            ask.waits = false;
            ask.failed = if complete { 0 } else { ask.failed + 1 };
        }
    }

    /// Whether the agent's skills in the composer's folder are still being looked for.
    pub(super) fn looks_for_skills(&self, draft: bool) -> bool {
        let (Some(cwd), Some(provider)) = (self.workspace_cwd(), self.composer_provider(draft))
        else {
            return false;
        };
        let instance = provider["instanceId"].as_str().unwrap_or_default();
        let ask = self.command_menu.asked.get(&request_key(instance, &cwd));
        ask.is_some_and(|ask| ask.waits) && found(provider, &cwd).is_none()
    }
}

#[cfg(test)]
impl App {
    /// The server has answered for every folder asked so far, and found there what the tests'
    /// config says.
    pub(crate) fn workspace_catalogs_answered(&mut self) {
        for ask in self.command_menu.asked.values_mut() {
            ask.waits = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_asked_for_when_it_is_missing_old_or_lost() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut ask = Ask::default();
        assert!(ask.due(false, false, start));
        assert!(!ask.due(false, false, at(20)), "it is being looked at");
        ask.waits = false;
        assert!(!ask.due(true, false, at(21)));
        assert!(!ask.due(true, true, at(22)), "a clock that is ahead");
        assert!(!ask.due(true, false, at(400)), "the menu is closed");
        assert!(ask.due(true, true, at(400)));
        ask.waits = false;
        assert!(ask.due(false, false, at(401)), "the server started again");
    }

    #[test]
    fn a_folder_that_never_answers_is_left_alone() {
        let start = Instant::now();
        let mut ask = Ask::default();
        let mut asked = Vec::new();
        for second in 0..310 {
            if ask.due(false, false, start + Duration::from_secs(second)) {
                asked.push(second);
                ask.waits = false;
                ask.failed += 1;
            }
        }
        assert_eq!(asked, [0, 10, 20]);
        // An answer that never comes does not hold the next ones for ever.
        let mut ask = Ask::default();
        assert!(ask.due(false, false, start));
        assert!(!ask.due(false, false, start + RETRY));
        assert!(ask.due(false, false, start + FRESH));
    }
}
