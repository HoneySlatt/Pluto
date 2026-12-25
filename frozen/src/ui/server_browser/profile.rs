//! The one browser profile of the owner (ADR-0108): said in the settings and cleared there, and
//! named when a tab that has it is handed to the agents.

use serde_json::{Value, json};

use crate::app::App;
use crate::ui::settings::{Control, RowAction};
use crate::ui::thread_menu::Confirm;
use crate::ui::toasts::{Kind, Toast};

/// The settings' row, which the search leads to.
pub(crate) const ROW: &str = "browser-profile";
pub(crate) const ROW_TITLE: &str = "Your browser profile";
pub(crate) const ROW_DESCRIPTION: &str = "The browser tabs you open share one profile, in every project: its cookies and log-ins stay on the server until you clear them.";
/// Over a tab of the owner's that they let go.
pub(super) const HANDED: &str = "Agents may use this tab, with your log-ins";
/// The command of the confirmation, and the key of the request it sends.
pub(crate) const CLEAR: &str = "preview-clear-profile";
/// `DEFAULT_BROWSER_PROFILE_ID`.
const PROFILE: &str = "default";

impl crate::server_browser::ServerBrowser {
    /// Whether the owner opened the tab, rather than an agent: it may have their log-ins.
    pub(crate) fn is_owners(&self, id: u64) -> bool {
        self.tabs
            .get(&id)
            .is_some_and(|tab| tab.snapshot["automationOwner"].is_null())
    }
}

impl App {
    pub(crate) fn browser_profile_control(&self) -> Control {
        Control::Button(if self.preview.clearing_profile {
            "Clearing\u{2026}"
        } else {
            "Clear"
        })
    }

    /// What a click on the row does: the profile is asked about before it goes.
    pub(crate) fn browser_profile_action(&mut self, action: RowAction) {
        if !matches!(action, RowAction::Click) || self.preview.clearing_profile {
            return;
        }
        self.confirm = Some(Confirm {
            title: "Clear your browser profile?".into(),
            message: "The browser tabs you opened close, and you are signed out of every site \
                      in them. This cannot be undone."
                .into(),
            confirm_label: "Clear",
            command: json!({"type": CLEAR}),
            more: Vec::new(),
        });
    }

    pub(crate) fn clear_browser_profile(&mut self) {
        self.preview.clearing_profile = true;
        let input = json!({"profileId": PROFILE});
        self.send_request(CLEAR.into(), "preview.clearProfile", input);
    }

    pub(super) fn browser_profile_cleared(&mut self, result: &Result<Value, String>) {
        self.preview.clearing_profile = false;
        match result {
            Ok(_) => self.notify(Kind::Success, "Browser profile cleared".to_owned()),
            Err(error) => {
                let failed = Toast::new(Kind::Error, "Could not clear the browser profile");
                self.toasts.add(failed.description(error.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui;
    use serde_json::json;

    use super::*;
    use crate::ui::settings_parts::testing::{Client, Sent};

    fn client() -> Client {
        let mut client = Client::new("preview-", egui::vec2(1440.0, 900.0), None);
        client.app().state.config["environment"]["capabilities"]["serverBrowser"] = json!(true);
        client
    }

    #[test]
    fn the_profile_is_cleared_once_confirmed() {
        let mut client = client();
        client.app().browser_profile_action(RowAction::Click);
        let cleared = |client: &mut Client| {
            let sent = client.sent().into_iter().filter_map(|sent| match sent {
                Sent::Request("preview.clearProfile", key, payload) => Some((key, payload)),
                _ => None,
            });
            sent.collect::<Vec<_>>()
        };
        client.steps(2);
        assert!(client.shows("Clear your browser profile?"));
        assert_eq!(cleared(&mut client), [], "not before it is confirmed");

        client.app().confirm = None;
        client.app().clear_browser_profile();
        let asked = cleared(&mut client);
        let input = json!({"profileId": "default"});
        assert_eq!(asked, [(CLEAR.to_owned(), input)]);
        client.app().browser_profile_action(RowAction::Click);
        assert!(client.app().confirm.is_none(), "one at a time");
        client.answer(CLEAR, Err("The disk is full"));
        client.steps(2);
        assert!(client.shows("The disk is full"));
        client.app().browser_profile_action(RowAction::Click);
        assert!(client.app().confirm.is_some(), "it may be asked for again");
    }

    #[test]
    fn a_tab_with_the_log_ins_is_known_from_an_agents() {
        let mut client = client();
        let app = client.app();
        let next = &mut app.preview.next_tab;
        let mut tab = |id: &str, more: Value| {
            let mut snapshot = json!({"threadId": "a", "tabId": id});
            for (key, value) in more.as_object().expect("fields") {
                snapshot[key] = value.clone();
            }
            let tab = app.server_browser.upsert(&snapshot, next).expect("a tab");
            app.server_browser.is_owners(tab)
        };
        assert!(tab("mine", json!({})));
        assert!(tab("default", json!({"profileId": "default"})));
        assert!(tab("private", json!({"profileId": "incognito"})));
        assert!(!tab("agent", json!({"automationOwner": "session"})));
    }
}
