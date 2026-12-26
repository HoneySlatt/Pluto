//! What the agents of the ACP registry need beside the other providers' setup: an address that an
//! agent asks to open to sign in (`onAcceptUrlAuth` in `ProviderInstanceCard.tsx`), and the removal
//! of the files that the server keeps for one, with its instance (`ProviderSettingsPanel.tsx`).
//! `acp_registry` finds and installs them.
//!
//! The address is the agent's, not the server's: the site it leads to is said, and it opens on a
//! press only, once the server has told the agent that the user goes there.
use std::collections::BTreeMap;

use eframe::egui::{Pos2, Ui};
use pluto_core::provider_setup::{AddressToOpen, managed_agent};
use pluto_core::undrawn::named;
use serde_json::{Value, json};

use super::InstanceRow;
use super::add_instance::Kind;
use super::setup::{Offer, setup_row};
use super::sign_in::{PAD, paragraph};
use crate::app::App;
use crate::protocol::{UNKNOWN_REQUEST, UNNAMED_ERROR};
use crate::theme;
use crate::ui::request_wait;
use crate::ui::thread_menu::Confirm;
use crate::ui::toasts::{Kind as ToastKind, Toast};

const OPEN: &str = "acp-address:";
const UNINSTALL: &str = "acp-uninstall:";
/// The command of a confirmed removal of an instance, for `App::provider_act_confirmed`.
pub(super) const DELETE_COMMAND: &str = "pluto.provider.delete";
const EXPIRED: &str = "Authentication request expired. Refresh the provider and start the \
    authentication flow again.";
const FAILED: &str = "Could not continue authentication.";

#[derive(Default)]
pub(crate) struct AcpAgents {
    /// Numbers the requests.
    asked: u64,
    /// The address that the user goes to, or was refused.
    going: Option<Going>,
    /// The row was drawn since the last `settle_acp_agents`.
    drawn: bool,
    /// The agents whose instance is being removed, by its id: their files go after it.
    leaving: BTreeMap<String, String>,
    /// The pages a test would have opened.
    #[cfg(test)]
    pub(super) opened: Vec<String>,
}

struct Going {
    instance: String,
    /// The agent's request (`elicitationId`).
    request: String,
    /// The key of what was asked of the server, none once it answered.
    key: Option<String>,
    url: String,
    failure: Option<String>,
}

impl App {
    /// "Agent sign-in" from `min`: what the agent says, and the address it asks to open. Returns
    /// its bottom.
    pub(super) fn acp_address(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        address: Option<&AddressToOpen>,
        min: Pos2,
        width: f32,
    ) -> f32 {
        self.acp_agents.drawn = true;
        let Some(address) = address else {
            let refused = "This agent asks to open something that is not a web address, so it is \
                not offered here.";
            return setup_row::<()>(ui, "Agent sign-in", refused, &[], min, width).0;
        };
        let going = self.acp_agents.going.as_ref();
        let going = going.filter(|g| g.instance == row.id && g.request == address.id);
        let place = ("acp-address", &row.id);
        let asked = (&address.id, &address.url, &address.message);
        let read = request_wait::takes_presses(ui.ctx(), place, asked);
        let ready = read && going.is_none_or(|going| going.key.is_none());
        let failure = going.and_then(|going| going.failure.clone());
        let text = if address.message.is_empty() {
            "This agent asks to open an address to sign in."
        } else {
            &address.message
        };
        let open = Offer::new((), "Continue authentication", Kind::Outline, ready);
        let (mut y, pressed) = setup_row(ui, "Agent sign-in", text, &[open], min, width);
        let room = width - 2.0 * PAD.x;
        let mut say = |text: &str, color| {
            let at = Pos2::new(min.x + PAD.x, y);
            y += paragraph(ui, text, color, at, room) + 4.0;
        };
        say(
            &format!("It opens a page of {}:", address.site),
            theme::foreground(),
        );
        say(&address.url, theme::muted_foreground());
        if let Some(failure) = failure {
            say(&failure, theme::error());
        }
        if pressed.is_some() {
            self.go_to_address(&row.id, address);
        }
        y + PAD.y - 4.0
    }

    /// Tells the server that the user goes to `address`, which opens once the agent waits for it.
    fn go_to_address(&mut self, instance: &str, address: &AddressToOpen) {
        let key = self.acp_agents.next_key(OPEN);
        self.acp_agents.going = Some(Going {
            instance: instance.to_owned(),
            request: address.id.clone(),
            key: Some(key.clone()),
            url: address.url.clone(),
            failure: None,
        });
        self.send_request(
            key,
            "server.acceptAcpRegistryUrlAuth",
            json!({"instanceId": instance, "elicitationId": address.id}),
        );
    }

    /// The page left the agent, or the connection dropped: a late answer opens nothing.
    pub(super) fn settle_acp_agents(&mut self) {
        if !(std::mem::take(&mut self.acp_agents.drawn) && self.connected()) {
            self.acp_agents.going = None;
        }
    }

    /// The connection dropped, or is left: what it still owed never comes.
    pub(super) fn acp_agents_lost(&mut self) {
        self.acp_agents.going = None;
        self.acp_agents.leaving.clear();
        self.registry_lost();
    }

    pub(super) fn open_agent_page(&mut self, url: String) {
        #[cfg(test)]
        self.acp_agents.opened.push(url);
        #[cfg(not(test))]
        crate::ui::widgets::open_external(&url);
    }

    pub(crate) fn acp_agents_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if key.starts_with(UNINSTALL) {
            if let Err(error) = result {
                let title = "Provider deleted, but managed files remain";
                let toast = Toast::new(ToastKind::Warning, title).description(told(error));
                self.toasts.add(toast);
            }
            return true;
        }
        if !key.starts_with(OPEN) {
            return false;
        }
        let going = self.acp_agents.going.as_mut();
        let Some(going) = going.filter(|going| going.key.as_deref() == Some(key)) else {
            return true;
        };
        going.key = None;
        match result {
            Ok(answer) if answer["accepted"] == true => {
                let url = std::mem::take(&mut going.url);
                self.acp_agents.going = None;
                self.open_agent_page(url);
            }
            Ok(_) => going.failure = Some(EXPIRED.into()),
            Err(error) => going.failure = Some(format!("{FAILED} {}", told(error))),
        }
        true
    }

    /// Asks whether to remove `row`, an instance called `name`
    /// (`confirmProviderInstanceRemoval`).
    pub(super) fn confirm_delete_instance(&mut self, row: &InstanceRow, name: &str) {
        let server = self.environment_label();
        let message = if managed_agent(&row.instance).is_some() {
            format!(
                "Its settings go, and the files that {server} downloaded for it, unless another \
                 instance runs this agent. Threads are kept."
            )
        } else {
            format!("Its settings on {server} go with it. Threads are kept.")
        };
        self.confirm = Some(Confirm {
            title: format!("Remove the {name} provider instance?"),
            message,
            confirm_label: "Remove",
            command: json!({"type": DELETE_COMMAND, "instanceId": row.id}),
            more: Vec::new(),
        });
    }

    /// The confirmed removal of `instance`.
    pub(super) fn delete_instance_confirmed(&mut self, instance: &str) {
        let saved = self.saved_instance(instance);
        if let Some(agent) = saved.as_ref().and_then(managed_agent) {
            let leaving = &mut self.acp_agents.leaving;
            leaving.insert(instance.to_owned(), agent.to_owned());
        }
        self.delete_instance(instance);
    }

    /// The server took the last change of `instance`, or refused it. The files of the agent go only
    /// after its instance: the server keeps those that an instance runs.
    pub(super) fn acp_instance_saved(&mut self, instance: &str, taken: bool) {
        let agent = self.acp_agents.leaving.remove(instance);
        if let Some(agent) = agent.filter(|_| taken) {
            let key = self.acp_agents.next_key(UNINSTALL);
            self.send_request(
                key,
                "server.uninstallAcpRegistryManagedBinary",
                json!({"agentId": agent}),
            );
        }
    }
}

/// The server's words on a refusal, which may be an agent's, or the client's where it gives none.
pub(super) fn told(error: &str) -> String {
    match error {
        UNKNOWN_REQUEST => "This server is too old for the ACP registry.".into(),
        UNNAMED_ERROR => "The server gave no reason.".into(),
        error => named(error),
    }
}

impl AcpAgents {
    fn next_key(&mut self, kind: &str) -> String {
        self.asked += 1;
        format!("{kind}{}", self.asked)
    }
}

#[cfg(test)]
mod tests;
