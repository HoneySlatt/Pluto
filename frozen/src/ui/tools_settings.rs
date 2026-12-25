//! Settings → Tools (T3's `ToolsSettingsPanel.tsx`): the MCP servers that the environment gives
//! its agents, or a project gives its own, their switches and sign-ins; the servers found in the
//! agents' own configs; the approvals an agent remembers for the server's tools.
//!
//! The server holds all of it. This module keeps what the page asked and what is on its way, and
//! a change enters the client's copy of the settings once the server took it, without the secrets
//! typed here; a refusal is said. `page` draws the lists and `dialogs` what opens over them;
//! `pluto_core::mcp_servers` reads the settings.
//!
//! Not ported: the servers' own icons, and the locks of an administrator's policy, which the
//! client shows nowhere: the server refuses such a change, and says so.

mod dialogs;
mod page;
mod parts;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use pluto_core::mcp_servers::{self as mcp, AgentServer, Draft, Refusal};
use serde_json::{Value, json};

use crate::app::App;
use crate::ui::chat::mcp_sign_in::LOST;
use crate::ui::toasts::{Kind, Toast};
use dialogs::{Dialog, Owner};
pub(crate) use page::AGENTS_TARGET;

/// Index of the Tools page in `PAGES`.
pub const TOOLS_PAGE: usize = 13;

const KEY: &str = "tools:";
/// `AuthProvidersManageScope`: a server is a command that runs for every agent.
pub(in crate::ui) const MANAGE: &str = "providers:manage";
/// `AuthSettingsWriteScope`.
const WRITE: &str = "settings:write";

/// The page's state.
#[derive(Default)]
pub(crate) struct ToolsSettings {
    /// Counts the requests, so that a late answer changes nothing newer.
    sent: u64,
    environment: Check,
    project: Check,
    found: Found,
    /// The agent whose servers alone are listed, by its driver.
    agent: Option<String>,
    approvals_open: bool,
    /// The changes on their way, by their request's number.
    jobs: BTreeMap<u64, Job>,
    dialog: Option<Dialog>,
    /// A server just added at an address: its sign-in begins once the list says that it takes one.
    sign_in_next: Option<String>,
    /// What this connection may do, once the server said it.
    permissions: Option<Vec<String>>,
}

/// What the gateway says of the servers of the environment, or of one project.
#[derive(Default)]
struct Check {
    /// What it was asked under: another project, or other settings, ask it again.
    asked: Option<(Option<String>, [Value; 4])>,
    pending: Option<u64>,
    answer: Option<Value>,
    failure: Option<String>,
}

/// The servers of the agents' own configs.
#[derive(Default)]
enum Found {
    /// The server opens the agents' files to answer, so only a click asks it.
    #[default]
    Unasked,
    Reading(u64),
    Failed(String),
    Read(Vec<AgentServer>),
}

/// A change on its way.
struct Job {
    change: Change,
    /// The settings to write once the sign-out that goes first is done.
    next: Option<Value>,
    /// The form it came from: a refusal is shown without the secrets typed there.
    typed: Option<Draft>,
}

#[derive(Clone, PartialEq)]
enum Change {
    /// A server's switch, for the environment or for one project.
    Switch {
        server: String,
        project: Option<String>,
        on: bool,
    },
    Save {
        server: String,
        added: bool,
        http: bool,
    },
    Remove {
        server: String,
        of: Owner,
    },
    /// An agent's own server is loaded again, or no more.
    Agent {
        server: String,
        on: bool,
    },
    /// The notice that a server needs a sign-in shows no more.
    StopAsking {
        server: String,
    },
    SignOut {
        server: String,
        project: Option<String>,
    },
    Gateway(bool),
    /// The approvals to forget.
    Revoke(Vec<Value>),
}

impl Change {
    /// The toast once it is done; none where the list shows it.
    fn done(&self) -> Option<String> {
        match self {
            Self::Save {
                server,
                added: true,
                ..
            } => Some(format!("Added {server}")),
            Self::Save { server, .. } => Some(format!("Saved {server}")),
            Self::Remove { server, .. } => Some(format!("Removed {server}")),
            Self::SignOut { server, .. } => Some(format!("Signed out of {server}")),
            _ => None,
        }
    }

    /// Whether it writes over the settings of `server`, or in `project` over those of any server:
    /// a project's go back together.
    fn writes(&self, server: &str, project: Option<&str>) -> bool {
        match self {
            Self::Switch {
                server: other,
                project: of,
                ..
            } => of.as_deref() == project && (project.is_some() || other == server),
            Self::Remove {
                of: Owner::Project { id, .. },
                ..
            } => project == Some(id),
            Self::Save { server: other, .. } | Self::Remove { server: other, .. } => {
                other == server
            }
            _ => false,
        }
    }

    /// Whether it writes over the agents' own servers that are off: an older server takes their
    /// whole list.
    fn writes_agent_servers(&self) -> bool {
        matches!(
            self,
            Self::Agent { .. }
                | Self::Remove {
                    of: Owner::Agent,
                    ..
                }
        )
    }

    fn failed(&self) -> String {
        let on_or_off = |on: &bool| if *on { "on" } else { "off" };
        match self {
            Self::Switch { server, on, .. } => {
                format!("Couldn't turn {server} {}", on_or_off(on))
            }
            Self::Save { server, .. } => format!("Couldn't save {server}"),
            Self::Remove { server, .. } => format!("Couldn't remove {server}"),
            Self::Agent { server, on } => format!("Couldn't turn {server} {}", on_or_off(on)),
            Self::StopAsking { server } => {
                format!("Couldn't stop asking to sign in to {server}")
            }
            Self::SignOut { server, .. } => format!("Couldn't sign out of {server}"),
            Self::Gateway(on) => format!("Couldn't turn the MCP gateway {}", on_or_off(on)),
            Self::Revoke(_) => "Couldn't revoke the approval".into(),
        }
    }
}

impl ToolsSettings {
    fn number(&mut self) -> u64 {
        self.sent += 1;
        self.sent
    }

    /// The page opens: what it lists is asked anew, and the agents' configs are closed again.
    pub(crate) fn open(&mut self) {
        self.environment = Check::default();
        self.project = Check::default();
        self.found = Found::Unasked;
        self.agent = None;
        self.sign_in_next = None;
    }

    /// Another screen is shown: what is open over the page goes, with the secrets typed there.
    /// What was sent goes on, and a toast says how it ended.
    pub(crate) fn leave(&mut self) {
        self.dialog = None;
    }

    pub(crate) fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    pub(crate) fn set_permissions(&mut self, permissions: &[&str]) {
        self.permissions = Some(permissions.iter().map(|&name| name.into()).collect());
    }

    /// Until the server said what the connection may do, everything is offered: it refuses the
    /// rest itself.
    fn may(&self, permission: &str) -> bool {
        let names = self.permissions.as_ref();
        names.is_none_or(|names| names.iter().any(|name| name == permission))
    }

    /// Another server: nothing of the last one's stays, a typed secret least of all. The count
    /// goes on, so that no number serves twice.
    pub(crate) fn forget_server(&mut self) {
        *self = Self {
            sent: self.sent,
            ..Self::default()
        };
    }

    /// Asks for the state of the servers again.
    fn check_again(&mut self) {
        self.environment.asked = None;
        self.project.asked = None;
    }

    /// The change under way that `wanted` recognises.
    fn job(&self, wanted: impl Fn(&Change) -> bool) -> Option<&Change> {
        let mut changes = self.jobs.values().map(|job| &job.change);
        changes.find(|change| wanted(change))
    }
}

impl App {
    /// Whether the server has the setting; one that has not is older than this page.
    pub(crate) fn tools_available(&self) -> bool {
        mcp::environment_servers(&self.state.config["settings"]).is_some()
    }

    /// Whether the page has the servers found in the agents' own configs.
    pub(crate) fn shows_agent_servers(&self) -> bool {
        self.tools_available() && self.tools.may(MANAGE)
    }

    /// Asks the gateway of the servers' state, once for what the settings now hold.
    fn check_servers(&mut self, project: Option<&str>) {
        if !self.connected() {
            return;
        }
        let settings = &self.state.config["settings"];
        let own = project.map(|id| &settings["projectSettingsOverrides"][id]["mcpServers"]);
        let inputs = [
            &settings["mcpGatewayEnabled"],
            &settings["mcpServers"],
            &settings["secretProviders"],
            own.unwrap_or(&Value::Null),
        ];
        let check = match project {
            Some(_) => &self.tools.project,
            None => &self.tools.environment,
        };
        let asked = check.asked.as_ref().is_some_and(|(of, under)| {
            of.as_deref() == project && under.iter().eq(inputs.iter().copied())
        });
        if asked {
            return;
        }
        let inputs = inputs.map(Value::clone);
        let number = self.tools.number();
        let check = match project {
            Some(_) => &mut self.tools.project,
            None => &mut self.tools.environment,
        };
        check.asked = Some((project.map(str::to_owned), inputs));
        check.pending = Some(number);
        check.failure = None;
        let input = project.map_or(json!({}), |id| json!({"projectId": id}));
        self.send_request(format!("{KEY}check:{number}"), "mcpGateway.servers", input);
    }

    /// Reads the agents' own configs, which only a click asks for.
    fn find_agent_servers(&mut self) {
        let number = self.tools.number();
        self.tools.found = Found::Reading(number);
        self.send_request(
            format!("{KEY}found:{number}"),
            "tools.agentMcpServers",
            json!({}),
        );
    }

    /// The settings' patch that makes `change` over the settings as they are now. None for one
    /// that writes none, that a form writes, or whose server is gone.
    fn tools_patch(&self, change: &Change) -> Option<Value> {
        let settings = &self.state.config["settings"];
        let agent_server = |server: &str, off: bool| {
            let one_by_one = self.capability("agentMcpServerUpdates");
            mcp::agent_server_patch(settings, one_by_one, server, off)
        };
        Some(match change {
            Change::Switch {
                server,
                project: Some(project),
                on,
            } => mcp::project_switch_patch(settings, project, server, *on),
            Change::Switch {
                server,
                project: None,
                on,
            } => {
                let entry = settings["mcpServers"].get(server)?;
                mcp::server_patch(server, Some(mcp::switched(entry, *on)))
            }
            Change::Remove { server, of } => match of {
                Owner::Environment => mcp::server_patch(server, None),
                Owner::Project { id, .. } => {
                    json!({"removeProjectMcpServer": {"projectId": id, "name": server}})
                }
                Owner::Agent => agent_server(server, true),
            },
            Change::Agent { server, on } => agent_server(server, !on),
            Change::StopAsking { server } => mcp::stop_asking_patch(settings, server),
            Change::Gateway(on) => json!({"mcpGatewayEnabled": on}),
            Change::Revoke(approvals) => json!({"revokeCodexMcpToolApprovals": approvals}),
            Change::Save { .. } | Change::SignOut { .. } => return None,
        })
    }

    /// Writes `change` to the settings.
    fn write_tools(&mut self, change: Change) {
        if let Some(patch) = self.tools_patch(&change) {
            self.start_tools_job(change, None, Some(patch), None);
        }
    }

    /// How the sign-in that `server` asks for can be refused from its notice, and whether it can
    /// now: a list of the settings goes whole, so that one change waits for the last one's answer.
    pub(crate) fn sign_in_refusal(&self, server: &str) -> Option<(Refusal, bool)> {
        if !self.access.may(WRITE) {
            return None;
        }
        let refusal = mcp::sign_in_refusal(&self.state.config["settings"], server)?;
        let writing = |change: &Change| match refusal {
            Refusal::TurnOff => change.writes_agent_servers(),
            Refusal::StopAsking => matches!(change, Change::StopAsking { .. }),
        };
        let free = self.connected() && self.tools.job(writing).is_none();
        Some((refusal, free))
    }

    pub(crate) fn refuse_sign_in(&mut self, server: &str) {
        let server = server.to_owned();
        match self.sign_in_refusal(&server) {
            Some((Refusal::TurnOff, true)) => self.write_tools(Change::Agent { server, on: false }),
            Some((Refusal::StopAsking, true)) => self.write_tools(Change::StopAsking { server }),
            _ => {}
        }
    }

    /// The client's copy of the settings has what the server took, before their own event says it:
    /// the next change goes over that copy, and one of a project's writes all of them. A saved
    /// server comes from the `answer`, where its secrets are redacted, never from the form.
    fn keep_tools_change(&mut self, change: &Change, answer: &Value) {
        let patch = match change {
            Change::Save { server, .. } => {
                let entry = answer["mcpServers"].get(server).cloned();
                entry.map(|entry| mcp::server_patch(server, Some(entry)))
            }
            _ => self.tools_patch(change),
        };
        if let Some(patch) = patch {
            mcp::apply(&mut self.state.config["settings"], &patch);
        }
    }

    /// Sends a change: `sign_out` first when a sign-in goes with it, then the settings' `patch`.
    /// Returns its number.
    fn start_tools_job(
        &mut self,
        change: Change,
        sign_out: Option<Value>,
        patch: Option<Value>,
        typed: Option<Draft>,
    ) -> u64 {
        let number = self.tools.number();
        let next = match sign_out {
            Some(input) => {
                self.send_request(format!("{KEY}job:{number}"), "mcpGateway.signOut", input);
                patch
            }
            None => {
                self.send_tools_patch(number, patch);
                None
            }
        };
        let job = Job {
            change,
            next,
            typed,
        };
        self.tools.jobs.insert(number, job);
        number
    }

    fn send_tools_patch(&mut self, number: u64, patch: Option<Value>) {
        self.send_request(
            format!("{KEY}job:{number}"),
            "server.updateSettings",
            json!({"patch": patch}),
        );
    }

    /// The answers to the page's requests.
    pub(crate) fn tools_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        let Some((what, number)) = key
            .strip_prefix(KEY)
            .and_then(|key| key.split_once(':'))
            .and_then(|(what, number)| Some((what, number.parse::<u64>().ok()?)))
        else {
            return false;
        };
        match what {
            "check" => {
                let checks = [&mut self.tools.environment, &mut self.tools.project];
                for check in checks {
                    if check.pending == Some(number) {
                        check.pending = None;
                        match result {
                            Ok(answer) => check.answer = Some(answer.clone()),
                            Err(error) => check.failure = Some(error.clone()),
                        }
                    }
                }
            }
            "found" if matches!(self.tools.found, Found::Reading(asked) if asked == number) => {
                self.tools.found = match result {
                    Ok(answer) => Found::Read(AgentServer::read_all(answer)),
                    Err(error) => Found::Failed(error.clone()),
                };
            }
            "job" => self.tools_job_result(number, result),
            "sign-in" => self.tools_sign_in_result(number, result),
            _ => {}
        }
        true
    }

    fn tools_job_result(&mut self, number: u64, result: &Result<Value, String>) {
        let Some(mut job) = self.tools.jobs.remove(&number) else {
            return;
        };
        let error = match result {
            Err(error) => error,
            Ok(_) if job.next.is_some() => {
                let patch = job.next.take();
                self.tools.jobs.insert(number, job);
                self.send_tools_patch(number, patch);
                return;
            }
            Ok(answer) => {
                self.keep_tools_change(&job.change, answer);
                self.tools_job_done(number, job.change);
                return;
            }
        };
        let error = match &job.typed {
            Some(typed) => typed.without_secrets(error),
            None => error.clone(),
        };
        if self.tools_dialog_refused(number, &error) {
            return;
        }
        let toast = Toast::new(Kind::Error, job.change.failed()).description(error);
        self.toasts.add(toast);
    }

    fn tools_job_done(&mut self, number: u64, change: Change) {
        if self.tools.dialog.as_ref().and_then(Dialog::job) == Some(number) {
            self.tools.dialog = None;
        }
        if let Some(title) = change.done() {
            self.toasts.add(Toast::new(Kind::Success, title));
        }
        match change {
            Change::Save {
                server,
                added: true,
                http: true,
            } => self.tools.sign_in_next = Some(server),
            Change::SignOut { .. } => self.tools.check_again(),
            _ => {}
        }
    }

    /// The connection dropped: nothing on its way will be answered. The lists are asked for again
    /// once it is back; what the user began is said to have failed, with all that was typed.
    pub(crate) fn tools_connection_lost(&mut self) {
        for check in [&mut self.tools.environment, &mut self.tools.project] {
            check.asked = None;
            check.pending = None;
        }
        // It would open much later, whenever the connection is back.
        self.tools.sign_in_next = None;
        if matches!(self.tools.found, Found::Reading(_)) {
            self.tools.found = Found::Failed(LOST.into());
        }
        let numbers: Vec<u64> = self.tools.jobs.keys().copied().collect();
        for number in numbers {
            self.tools_job_result(number, &Err(LOST.into()));
        }
        if let Some(Dialog::SignIn(sign_in)) = &mut self.tools.dialog {
            sign_in.exchange.connection_lost();
        }
    }
}
