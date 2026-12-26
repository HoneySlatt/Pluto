//! The MCP servers the environment gives its agents, as Settings → Tools lists them (T3's
//! `agentTools.ts`, `toolsSettings.logic.ts`, `mcpServerForm.logic.ts`).
//!
//! The settings are read as the server wrote them, in raw JSON. What this version does not know
//! in one, a transport or a field, is named for the interface and goes back untouched.

mod draft;

use std::cmp::Ordering;

use serde_json::{Map, Value, json};

pub use draft::{Draft, Problem, VariableDraft, VariableFault, config_of};

/// `MCP_SERVER_NAME_MAX_CHARS`.
const NAME_MAX: usize = 48;
/// `RESERVED_MCP_SERVER_NAMES`: the servers that every session gets already.
const RESERVED: [&str; 2] = ["t3-code", "t3-code-direct"];

/// `McpServerName`: what every agent accepts as a server's name.
pub fn is_name(name: &str) -> bool {
    name.len() <= NAME_MAX
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
        && !RESERVED.contains(&name)
}

/// `mcpServerNameBase`: the nearest accepted name.
fn name_base(name: &str) -> String {
    let mut base = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
            base.push(c);
        } else if !base.ends_with('\0') {
            // A run of anything else becomes one dash, whatever dashes stand beside it.
            base.push('\0');
        }
    }
    let base = base.replace('\0', "-");
    let base = base.trim_start_matches(|c: char| !c.is_ascii_lowercase());
    let base = base.trim_end_matches('-');
    match &base[..base.len().min(NAME_MAX)] {
        "" => "server".into(),
        base => base.into(),
    }
}

fn numbered_name(base: &str, number: u64) -> String {
    let suffix = format!("-{number}");
    let room = NAME_MAX.saturating_sub(suffix.len()).min(base.len());
    format!("{}{suffix}", &base[..room])
}

/// `suggestMcpServerName`: a free name for a server that an agent calls `name`.
pub fn suggest_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let free = |name: &String| !taken(name) && !RESERVED.contains(&name.as_str());
    let base = name_base(name);
    if free(&base) {
        return base;
    }
    let mut numbered = (2..).map(|number| numbered_name(&base, number));
    numbered.find(free).unwrap_or(base)
}

/// `isSuggestedMcpServerName`: whether `suggest_name` can give `candidate` for `name`.
fn is_suggested_name(name: &str, candidate: &str) -> bool {
    if RESERVED.contains(&candidate) {
        return false;
    }
    let base = name_base(name);
    let number = candidate
        .rsplit_once('-')
        .and_then(|(_, number)| number.parse::<u64>().ok());
    candidate == base || number.is_some_and(|n| n >= 2 && candidate == numbered_name(&base, n))
}

/// How agents reach a server.
#[derive(Clone, Debug, PartialEq)]
pub enum Transport {
    /// They start its command.
    Stdio,
    /// At an address.
    Http,
    /// Another type, by its name, empty when it has none.
    Unknown(String),
}

fn transport_of(transport: &Value) -> Transport {
    match transport["type"].as_str() {
        Some("stdio") => Transport::Stdio,
        Some("http") => Transport::Http,
        other => Transport::Unknown(other.unwrap_or_default().to_owned()),
    }
}

/// The transport of a server's settings.
pub fn transport(entry: &Value) -> Transport {
    transport_of(&entry["transport"])
}

/// `mcpServerTransportSummary`: a transport's command line or address.
pub fn summary(transport: &Value) -> String {
    let text = |key: &str| transport[key].as_str().unwrap_or_default().to_owned();
    match transport_of(transport) {
        Transport::Stdio => std::iter::once(text("command"))
            .chain(strings(&transport["args"]))
            .collect::<Vec<_>>()
            .join(" "),
        Transport::Http => text("url"),
        // The nearest to an address that an unknown one may have.
        Transport::Unknown(_) => match text("url") {
            url if url.is_empty() => text("command"),
            url => url,
        },
    }
}

/// `enabled`, on when it is not given.
pub fn is_on(entry: &Value) -> bool {
    entry["enabled"] != false
}

fn strings(list: &Value) -> Vec<String> {
    let items = list.as_array().into_iter().flatten();
    items.filter_map(Value::as_str).map(str::to_owned).collect()
}

/// Where a transport keeps its variables.
fn variables_key(transport: &Value) -> Option<&'static str> {
    match transport_of(transport) {
        Transport::Stdio => Some("env"),
        Transport::Http => Some("headers"),
        Transport::Unknown(_) => None,
    }
}

/// The variables of a command, the headers of an address.
fn variables(transport: &Value) -> &[Value] {
    let list = variables_key(transport).and_then(|key| transport[key].as_array());
    list.map_or(&[], Vec::as_slice)
}

/// Whether a value that this version reads as text is something else, such as a reference to a
/// secret kept elsewhere.
fn is_unread(value: &Value) -> bool {
    !value.is_null() && !value.is_string()
}

/// Whether a command's arguments hold something else than text.
fn are_args_unread(transport: &Value) -> bool {
    let args = &transport["args"];
    !args.is_null()
        && args
            .as_array()
            .is_none_or(|args| args.iter().any(is_unread))
}

/// Whether the variables, or the headers, are no list.
fn are_variables_unread(transport: &Value) -> bool {
    let key = variables_key(transport);
    key.is_some_and(|key| !transport[key].is_null() && !transport[key].is_array())
}

/// The fields of a server's settings that this version does not know, or whose value it cannot
/// read, each once. Those of a transport it does not know either are not listed: none of them is
/// understood.
pub fn unknown_fields(entry: &Value) -> Vec<String> {
    let mut unknown = Vec::new();
    let mut read = |object: &Value, texts: &[&str], known: &[&str]| {
        for (key, value) in object.as_object().into_iter().flatten() {
            let text = texts.contains(&key.as_str());
            let read = known.contains(&key.as_str()) || (text && !is_unread(value));
            if !read && !unknown.contains(key) {
                unknown.push(key.clone());
            }
        }
    };
    read(entry, &[], &["enabled", "transport"]);
    let transport = &entry["transport"];
    let secret = &transport["oauth"]["clientSecret"];
    let kept = ["value", "sensitive", "valueRedacted", "storedAs"];
    match transport_of(transport) {
        Transport::Stdio => read(transport, &["command"], &["type", "args", "env"]),
        Transport::Http => {
            read(transport, &["url"], &["type", "headers", "oauth"]);
            let texts = ["clientId", "issuer", "tokenEndpoint"];
            read(&transport["oauth"], &texts, &["clientSecret"]);
            read(secret, &[], &kept);
        }
        Transport::Unknown(_) => return unknown,
    }
    for variable in variables(transport) {
        read(variable, &["name"], &kept);
    }
    if transport_of(transport) == Transport::Stdio && are_args_unread(transport) {
        unknown.push("args".into());
    }
    if are_variables_unread(transport) {
        unknown.extend(variables_key(transport).map(str::to_owned));
    }
    // A value says whose it is.
    let names = variables(transport).iter().map(|variable| {
        let name = variable["name"].as_str().unwrap_or_default();
        (name, &variable["value"])
    });
    let values = names.chain([("clientSecret", &secret["value"])]);
    unknown.extend(
        values
            .filter(|(_, value)| is_unread(value))
            .map(|(name, _)| format!("value of {name}")),
    );
    unknown
}

/// The environment's servers by name; none from a server that has no such setting.
pub fn environment_servers(settings: &Value) -> Option<&Map<String, Value>> {
    settings["mcpServers"].as_object()
}

/// What a project says of a server: a server of its own when it has a transport, else a switch of
/// the environment's.
pub fn project_entry<'a>(settings: &'a Value, project: &str, name: &str) -> Option<&'a Value> {
    settings["projectSettingsOverrides"][project]["mcpServers"].get(name)
}

fn has_transport(entry: &Value) -> bool {
    !entry["transport"].is_null()
}

/// `projectMcpServerConfigs`: a project's own servers.
pub fn project_servers<'a>(settings: &'a Value, project: &str) -> Vec<(&'a str, &'a Value)> {
    let entries = &settings["projectSettingsOverrides"][project]["mcpServers"];
    let entries = entries.as_object().into_iter().flatten();
    entries
        .filter(|(_, entry)| has_transport(entry))
        .map(|(name, entry)| (name.as_str(), entry))
        .collect()
}

/// `isT3McpServer`: whether the environment, or a project, gives agents a server of this name.
pub fn is_own_server(settings: &Value, name: &str) -> bool {
    let projects = settings["projectSettingsOverrides"].as_object();
    settings["mcpServers"].get(name).is_some()
        || projects.into_iter().flatten().any(|(_, project)| {
            let entry = project["mcpServers"].get(name);
            entry.is_some_and(has_transport)
        })
}

/// The names of the agents' own servers that sessions skip.
pub fn agent_servers_off(settings: &Value) -> Vec<String> {
    strings(&settings["disabledAgentMcpServers"])
}

/// `isAgentMcpServerOff`: a server that the environment gives has a switch of its own, so the
/// list never reaches it.
pub fn is_agent_server_off(settings: &Value, name: &str) -> bool {
    let off = settings["disabledAgentMcpServers"].as_array();
    off.is_some_and(|off| off.iter().any(|other| other == name)) && !is_own_server(settings, name)
}

/// The settings' patch that turns an agent's own server off, or on again. `one_by_one` is the
/// server's `agentMcpServerUpdates`: without it the whole list goes.
pub fn agent_server_patch(settings: &Value, one_by_one: bool, name: &str, off: bool) -> Value {
    if one_by_one {
        return json!({"setAgentMcpServerOff": {"name": name, "off": off}});
    }
    let mut names = agent_servers_off(settings);
    names.retain(|other| other != name);
    if off {
        names.push(name.to_owned());
    }
    json!({"disabledAgentMcpServers": names})
}

/// How the user can refuse the sign-in that a server asks for (`McpSignInAction`).
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Refusal {
    /// The agent's own server: sessions skip it, and its config stays as it is.
    TurnOff,
    /// A server that the environment gives, which has its switch in the settings: its notice stops
    /// until it is signed in.
    StopAsking,
}

/// None when it was refused already, or by a server that has no such setting.
pub fn sign_in_refusal(settings: &Value, server: &str) -> Option<Refusal> {
    // Codex's config splits a key at its dots: a name that has one cannot be turned off there.
    if !is_own_server(settings, server) && !server.contains('.') {
        let known = settings["disabledAgentMcpServers"].is_array();
        return (known && !is_agent_server_off(settings, server)).then_some(Refusal::TurnOff);
    }
    let dismissed = settings["dismissedMcpSignIns"].as_array()?;
    let asked = !dismissed.iter().any(|name| name == server);
    asked.then_some(Refusal::StopAsking)
}

/// The settings' patch that stops the notice of `server`. The list goes whole, with what is in it.
pub fn stop_asking_patch(settings: &Value, server: &str) -> Value {
    let dismissed = settings["dismissedMcpSignIns"].as_array();
    let mut dismissed = dismissed.cloned().unwrap_or_default();
    dismissed.retain(|name| name != server);
    dismissed.push(server.into());
    json!({"dismissedMcpSignIns": dismissed})
}

/// The settings' patch that writes a server of the environment, or removes it with none.
pub fn server_patch(name: &str, config: Option<Value>) -> Value {
    json!({"mcpServers": {name: config}})
}

/// A server's settings with its switch turned, the rest as it is.
pub fn switched(entry: &Value, on: bool) -> Value {
    let mut entry = entry.as_object().cloned().unwrap_or_default();
    entry.insert("enabled".into(), on.into());
    Value::Object(entry)
}

/// The settings' patch that turns a server on or off for one project. The server replaces a
/// project's overrides whole, so they all go back, as they came. A switch that says what the
/// environment does is taken away: the project follows it again.
pub fn project_switch_patch(settings: &Value, project: &str, name: &str, on: bool) -> Value {
    let overrides = &settings["projectSettingsOverrides"][project];
    let mut overrides = overrides.as_object().cloned().unwrap_or_default();
    let mut entries = match overrides.remove("mcpServers") {
        Some(Value::Object(entries)) => entries,
        _ => Map::new(),
    };
    let entry = entries.remove(name).unwrap_or_default();
    let inherits = settings["mcpServers"].get(name).map(is_on) == Some(on);
    let only_switch = entry
        .as_object()
        .is_none_or(|entry| entry.keys().all(|key| key == "enabled"));
    if !(inherits && only_switch) {
        entries.insert(name.to_owned(), switched(&entry, on));
    }
    if !entries.is_empty() {
        overrides.insert("mcpServers".into(), entries.into());
    }
    let overrides = Some(overrides).filter(|overrides| !overrides.is_empty());
    json!({"projectSettingsOverrides": {project: overrides}})
}

/// Does to the client's copy of the settings what the server has done with `patch`. The settings'
/// own event comes after the server's answer, and a change made between the two goes over this copy.
pub fn apply(settings: &mut Value, patch: &Value) {
    let Some(settings) = settings.as_object_mut() else {
        return;
    };
    for (key, value) in patch.as_object().into_iter().flatten() {
        let text = |field: &str| value[field].as_str().unwrap_or_default();
        match key.as_str() {
            // One entry at a time, and none removes it.
            "mcpServers" | "projectSettingsOverrides" => {
                let saved = settings.entry(key.as_str()).or_insert(json!({}));
                let Some(saved) = saved.as_object_mut() else {
                    continue;
                };
                for (name, entry) in value.as_object().into_iter().flatten() {
                    if entry.is_null() {
                        saved.remove(name);
                    } else {
                        saved.insert(name.clone(), entry.clone());
                    }
                }
            }
            "removeProjectMcpServer" => {
                let own = settings
                    .get_mut("projectSettingsOverrides")
                    .and_then(|all| all.get_mut(text("projectId")))
                    .and_then(|project| project.get_mut("mcpServers"))
                    .and_then(Value::as_object_mut);
                if let Some(own) = own {
                    own.remove(text("name"));
                }
            }
            "setAgentMcpServerOff" => {
                let off = settings.entry("disabledAgentMcpServers");
                if let Some(off) = off.or_insert(json!([])).as_array_mut() {
                    off.retain(|name| name != text("name"));
                    if value["off"] == true {
                        off.push(text("name").into());
                    }
                }
            }
            "revokeCodexMcpToolApprovals" => {
                let kept = settings.get_mut("codexMcpToolApprovals");
                if let (Some(kept), Some(gone)) =
                    (kept.and_then(Value::as_array_mut), value.as_array())
                {
                    kept.retain(|approval| !gone.contains(approval));
                }
            }
            _ => {
                settings.insert(key.clone(), value.clone());
            }
        }
    }
}

/// What the gateway knows of the environment's own sign-in to a server (`McpGatewayServer`).
#[derive(Clone, Debug, PartialEq)]
pub enum SignIn {
    SignedIn,
    SignedOut,
    /// It answers and asks for none, or runs as a command.
    NotNeeded,
    /// Nothing answered to tell.
    Unreachable,
    Unknown(String),
}

/// Why agents do not reach a server through the gateway (`McpGatewayUnavailableReason`).
#[derive(Clone, Debug, PartialEq)]
pub enum Unavailable {
    TurnedOff,
    GatewayOff,
    RunsLocally,
    InsecureAddress,
    Unknown(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub sign_in: SignIn,
    pub unavailable: Option<Unavailable>,
}

impl Status {
    fn read(listed: &Value) -> Self {
        let sign_in = match listed["signIn"].as_str().unwrap_or_default() {
            "signed-in" => SignIn::SignedIn,
            "signed-out" => SignIn::SignedOut,
            "no-sign-in" => SignIn::NotNeeded,
            "unreachable" => SignIn::Unreachable,
            other => SignIn::Unknown(other.to_owned()),
        };
        let unavailable = match &listed["unavailable"] {
            Value::Null => None,
            reason => Some(match reason.as_str().unwrap_or_default() {
                "turned-off" => Unavailable::TurnedOff,
                "labs-off" => Unavailable::GatewayOff,
                "runs-locally" => Unavailable::RunsLocally,
                "insecure-address" => Unavailable::InsecureAddress,
                other => Unavailable::Unknown(other.to_owned()),
            }),
        };
        Self {
            sign_in,
            unavailable,
        }
    }
}

/// `McpServerGroup`, in the order of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    SignedIn,
    NeedsSignIn,
    Other,
}

/// `McpServerNoteKind`: what a row says of its server when its group does not explain it.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    SignedInTurnedOff,
    SignedInLocal,
    SignedInInsecure,
    Unreachable,
    Headers,
    NoSignIn,
    Local,
    Insecure,
    TurnedOff,
    /// The server was not asked of its state, or has not answered.
    Unchecked,
    /// A transport this version does not know, by its type.
    UnknownTransport(String),
    /// A state this version does not know, as the server names it.
    UnknownState(String),
}

/// A server of the list: its settings and what the gateway said of it.
#[derive(Clone, Debug)]
pub struct Row<'a> {
    pub name: &'a str,
    /// Its command line or address.
    pub summary: String,
    /// Its settings; none for one that the server lists and the settings do not hold.
    pub entry: Option<&'a Value>,
    status: Option<Status>,
}

/// The rows of `entries` and of `answer`, the gateway's `McpGatewayServers`: a server that only
/// one of them holds is a row too.
pub fn rows<'a>(entries: &[(&'a str, &'a Value)], answer: Option<&'a Value>) -> Vec<Row<'a>> {
    let listed = answer.and_then(|answer| answer["servers"].as_array());
    let listed = || {
        listed.into_iter().flatten().filter_map(|server| {
            let name = server["name"].as_str()?;
            Some((name, server))
        })
    };
    let mut rows: Vec<Row> = entries
        .iter()
        .map(|&(name, entry)| Row {
            name,
            summary: summary(&entry["transport"]),
            entry: Some(entry),
            status: listed()
                .find(|(other, _)| *other == name)
                .map(|(_, server)| Status::read(server))
                // It was turned on since: what the server said no longer holds.
                .filter(|status| {
                    status.unavailable != Some(Unavailable::TurnedOff) || !is_on(entry)
                }),
        })
        .collect();
    for (name, server) in listed() {
        if !rows.iter().any(|row| row.name == name) {
            rows.push(Row {
                name,
                summary: server["summary"].as_str().unwrap_or_default().to_owned(),
                entry: None,
                status: Some(Status::read(server)),
            });
        }
    }
    rows
}

impl Row<'_> {
    pub fn is_on(&self) -> bool {
        self.entry.is_none_or(is_on)
    }

    pub fn is_signed_in(&self) -> bool {
        let status = self.status.as_ref();
        status.is_some_and(|status| status.sign_in == SignIn::SignedIn)
    }

    /// The gateway can sign it in now.
    pub fn offers_sign_in(&self) -> bool {
        self.status.as_ref().is_some_and(|status| {
            status.sign_in == SignIn::SignedOut && status.unavailable.is_none() && self.is_on()
        })
    }

    /// Why the gateway leaves it aside. The settings say first whether it is on.
    fn unavailable(&self) -> Option<Unavailable> {
        if !self.is_on() {
            return Some(Unavailable::TurnedOff);
        }
        self.status.as_ref()?.unavailable.clone()
    }

    /// `classifyMcpServerGroup`. The gateway being off is said once for the list, so a server
    /// still counts as needing a sign-in then.
    pub fn group(&self) -> Group {
        let Some(status) = &self.status else {
            return Group::Other;
        };
        let reached = matches!(self.unavailable(), None | Some(Unavailable::GatewayOff));
        match status.sign_in {
            SignIn::SignedIn => Group::SignedIn,
            SignIn::SignedOut if reached => Group::NeedsSignIn,
            _ => Group::Other,
        }
    }

    /// `mcpServerNote`.
    pub fn note(&self) -> Option<Note> {
        if let Some(Transport::Unknown(kind)) = self.entry.map(transport) {
            return Some(Note::UnknownTransport(kind));
        }
        let unavailable = self.unavailable();
        if self.is_signed_in() {
            return match unavailable {
                Some(Unavailable::TurnedOff) => Some(Note::SignedInTurnedOff),
                Some(Unavailable::RunsLocally) => Some(Note::SignedInLocal),
                Some(Unavailable::InsecureAddress) => Some(Note::SignedInInsecure),
                Some(Unavailable::Unknown(reason)) => Some(Note::UnknownState(reason)),
                Some(Unavailable::GatewayOff) | None => None,
            };
        }
        match unavailable {
            Some(Unavailable::TurnedOff) => return Some(Note::TurnedOff),
            Some(Unavailable::RunsLocally) => return Some(Note::Local),
            Some(Unavailable::InsecureAddress) => return Some(Note::Insecure),
            Some(Unavailable::Unknown(reason)) => return Some(Note::UnknownState(reason)),
            Some(Unavailable::GatewayOff) | None => {}
        }
        let Some(status) = &self.status else {
            return Some(Note::Unchecked);
        };
        match &status.sign_in {
            SignIn::Unreachable => Some(Note::Unreachable),
            SignIn::NotNeeded => {
                let headers = self.entry.map(|entry| variables(&entry["transport"]));
                let headers = headers.is_some_and(|headers| !headers.is_empty());
                Some(if headers {
                    Note::Headers
                } else {
                    Note::NoSignIn
                })
            }
            SignIn::Unknown(state) => Some(Note::UnknownState(state.clone())),
            SignIn::SignedIn | SignIn::SignedOut => None,
        }
    }

    /// `serverSortRank`, within its group.
    fn rank(&self) -> u8 {
        let unavailable = self.unavailable();
        if self.is_signed_in() {
            return u8::from(!matches!(unavailable, None | Some(Unavailable::GatewayOff)));
        }
        match unavailable {
            Some(Unavailable::TurnedOff) => 3,
            Some(Unavailable::InsecureAddress) => 2,
            Some(Unavailable::RunsLocally | Unavailable::Unknown(_)) => 1,
            Some(Unavailable::GatewayOff) | None => {
                let status = self.status.as_ref();
                u8::from(status.is_none_or(|status| status.sign_in != SignIn::Unreachable))
            }
        }
    }
}

/// `localeCompare`, near enough for names.
fn by_name(left: &str, right: &str) -> Ordering {
    let lower = left.to_lowercase().cmp(&right.to_lowercase());
    lower.then_with(|| left.cmp(right))
}

/// `groupMcpServers`: the rows in the order of the list, and whether the groups have headings.
pub fn grouped(mut rows: Vec<Row>) -> (Vec<Row>, bool) {
    let key = |row: &Row| (row.group(), row.rank());
    rows.sort_by(|a, b| key(a).cmp(&key(b)).then_with(|| by_name(a.name, b.name)));
    let headings = rows.iter().any(|row| row.group() != Group::Other);
    (rows, headings)
}

/// What the gateway being off keeps the listed servers from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GatewayOff {
    SignIn,
    Use,
    Both,
}

/// `gatewayOffImpact`, for a gateway that is off.
pub fn gateway_off(rows: &[Row]) -> Option<GatewayOff> {
    let held = |sign_in: SignIn| {
        rows.iter().any(|row| {
            row.status.as_ref().is_some_and(|status| {
                status.unavailable == Some(Unavailable::GatewayOff) && status.sign_in == sign_in
            })
        })
    };
    match (held(SignIn::SignedIn), held(SignIn::SignedOut)) {
        (true, true) => Some(GatewayOff::Both),
        (false, true) => Some(GatewayOff::SignIn),
        (true, false) => Some(GatewayOff::Use),
        (false, false) => None,
    }
}

/// Where an agent's own config names a server (`AgentMcpServerSource`).
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub agent: String,
    pub driver: String,
    pub file: String,
    /// The folder of the one project the agent loads it in.
    pub project: Option<String>,
    /// Switched off in that config.
    pub disabled: bool,
}

/// A server that an agent loads from its own config, as the environment would save it
/// (`AgentMcpServer`). The server left its written secrets behind.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentServer {
    pub name: String,
    /// None for one that cannot be added.
    pub transport: Option<Value>,
    /// What it uses, when it cannot be added.
    pub unsupported: Option<String>,
    /// The settings that adding it loses.
    pub dropped: Vec<String>,
    pub sources: Vec<Source>,
}

impl AgentServer {
    /// The servers of a `tools.agentMcpServers` answer.
    pub fn read_all(answer: &Value) -> Vec<Self> {
        let servers = answer["servers"].as_array().into_iter().flatten();
        servers.filter_map(Self::read).collect()
    }

    fn read(server: &Value) -> Option<Self> {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let transport = Some(&server["transport"]).filter(|transport| !transport.is_null());
        // A transport the server supports and this version does not cannot be edited before it is
        // saved.
        let known = transport.map(transport_of);
        let unsupported = match known {
            Some(Transport::Unknown(kind)) => Some(kind),
            Some(_) => None,
            None => Some(text(&server["unsupported"])),
        };
        let sources = server["sources"].as_array().into_iter().flatten();
        Some(Self {
            name: server["name"].as_str()?.to_owned(),
            transport: transport.filter(|_| unsupported.is_none()).cloned(),
            unsupported,
            dropped: strings(&server["dropped"]),
            sources: sources
                .map(|source| Source {
                    agent: text(&source["agent"]),
                    driver: text(&source["driver"]),
                    file: text(&source["file"]),
                    project: source["project"].as_str().map(str::to_owned),
                    disabled: source["disabled"] == true,
                })
                .collect(),
        })
    }

    /// The settings it would be saved with: off only when every agent that names it has it off.
    pub fn entry(&self) -> Value {
        let on = self.sources.iter().any(|source| !source.disabled);
        json!({"enabled": on, "transport": self.transport})
    }

    /// `isAgentMcpServerInT3`: the environment has it, at the same address with the same
    /// variables, under this name or the one that adding it gives.
    pub fn is_added(&self, servers: &Map<String, Value>) -> bool {
        let Some(found) = &self.transport else {
            return false;
        };
        servers.iter().any(|(name, entry)| {
            let saved = &entry["transport"];
            is_suggested_name(&self.name, name)
                && same_address(found, saved)
                && same_variables(found, saved)
        })
    }

    /// `formatAgentSourcesCompact`: its agents, with the folder of a project's.
    pub fn sources_compact(&self) -> String {
        let labels = self.sources.iter().map(|source| match &source.project {
            Some(project) => format!("{} \u{b7} {}", source.agent, folder_name(project)),
            None => source.agent.clone(),
        });
        distinct(labels).join(", ")
    }

    /// `formatAgentSourcesDetail`: a line for each config that names it.
    pub fn sources_detail(&self) -> String {
        let lines = self.sources.iter().map(|source| match &source.project {
            Some(project) => format!("{} \u{b7} {project} ({})", source.agent, source.file),
            None => format!("{} ({})", source.agent, source.file),
        });
        distinct(lines).join("\n")
    }
}

fn distinct(labels: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = Vec::new();
    for label in labels {
        if !seen.contains(&label) {
            seen.push(label);
        }
    }
    seen
}

fn folder_name(path: &str) -> &str {
    let path = path.trim_end_matches(['/', '\\']);
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Arguments compare one by one: `["a b"]` and `["a", "b"]` show the same command line.
fn same_address(found: &Value, saved: &Value) -> bool {
    match (transport_of(found), transport_of(saved)) {
        (Transport::Http, Transport::Http) => found["url"] == saved["url"],
        (Transport::Stdio, Transport::Stdio) => {
            found["command"] == saved["command"]
                && strings(&found["args"]) == strings(&saved["args"])
        }
        _ => false,
    }
}

/// By name, and by value for those that are no secret: a secret is typed again when it is added.
fn same_variables(found: &Value, saved: &Value) -> bool {
    let (theirs, ours) = (variables(found), variables(saved));
    let value = |variable: &Value| variable["value"].as_str().unwrap_or_default().to_owned();
    theirs.len() == ours.len()
        && theirs.iter().all(|variable| {
            ours.iter().any(|own| {
                own["name"] == variable["name"]
                    && (variable["sensitive"] == true || value(own) == value(variable))
            })
        })
}

/// `sortAgentMcpServers`: those to add, those added, then those that cannot be.
pub fn sort_agent_servers(found: &mut [AgentServer], servers: &Map<String, Value>) {
    let rank = |server: &AgentServer| match &server.transport {
        None => 2,
        Some(_) => u8::from(server.is_added(servers)),
    };
    found.sort_by(|a, b| {
        let ranks = rank(a).cmp(&rank(b));
        ranks.then_with(|| by_name(&a.name, &b.name))
    });
}

/// Which configuration a server that failed to start comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum DefinedBy {
    Environment,
    Project(String),
    Agent,
    Unknown,
}

/// A server that did not start in an agent's latest session (`McpStartupFailure`).
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub name: String,
    /// The agent's provider instance, by its id and its name.
    pub instance: String,
    pub provider: String,
    pub defined_by: DefinedBy,
    /// The project it is told for, whoever defines it.
    pub project: Option<String>,
    /// The agent can be kept from loading it.
    pub can_disable: bool,
    /// The thread and provider thread to sign it in through.
    pub sign_in: Option<(String, String)>,
}

/// `mcpFailuresByEnvironmentAtom`: the failures of the providers that are on, without the servers
/// that sessions skip.
pub fn failures(config: &Value) -> Vec<Failure> {
    let mut failures = Vec::new();
    for provider in config["providers"].as_array().into_iter().flatten() {
        if provider["enabled"] != true {
            continue;
        }
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let told = provider["mcpStartupFailures"].as_array();
        for failure in told.into_iter().flatten() {
            let Some(name) = text(&failure["name"]) else {
                continue;
            };
            if is_agent_server_off(&config["settings"], &name) {
                continue;
            }
            let project = text(&failure["projectId"]);
            let defined_by = match (failure["definedBy"].as_str(), &project) {
                (Some("settings"), _) => DefinedBy::Environment,
                (Some("project"), Some(project)) => DefinedBy::Project(project.clone()),
                (Some("agent"), _) => DefinedBy::Agent,
                _ => DefinedBy::Unknown,
            };
            let sign_in = &failure["signIn"];
            failures.push(Failure {
                name,
                instance: text(&provider["instanceId"]).unwrap_or_default(),
                provider: text(&provider["displayName"])
                    .or_else(|| text(&provider["driver"]))
                    .unwrap_or_default(),
                defined_by,
                project,
                can_disable: failure["canDisable"] == true,
                sign_in: text(&sign_in["threadId"]).zip(text(&sign_in["providerThreadId"])),
            });
        }
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stdio(command: &str, args: &[&str]) -> Value {
        json!({"type": "stdio", "command": command, "args": args, "env": []})
    }

    fn http(url: &str) -> Value {
        json!({"type": "http", "url": url, "headers": []})
    }

    fn entries(servers: &Value) -> Vec<(&str, &Value)> {
        let servers = servers.as_object().expect("servers by name").iter();
        servers
            .map(|(name, entry)| (name.as_str(), entry))
            .collect()
    }

    #[test]
    fn names_follow_the_contract() {
        for name in ["a", "files", "a-b_c9", &"a".repeat(48)] {
            assert!(is_name(name), "{name}");
        }
        for name in [
            "",
            "Files",
            "9a",
            "-a",
            "a b",
            "a.b",
            " a",
            "\u{e9}",
            "t3-code",
            "t3-code-direct",
            &"a".repeat(49),
        ] {
            assert!(!is_name(name), "{name}");
        }
    }

    #[test]
    fn a_name_is_suggested_from_the_agent_s() {
        let free = |_: &str| false;
        assert_eq!(suggest_name("GitHub MCP", free), "github-mcp");
        assert_eq!(suggest_name("claude.ai Linear!", free), "claude-ai-linear");
        assert_eq!(suggest_name("a!-b", free), "a--b");
        assert_eq!(suggest_name("9 lives", free), "lives");
        assert_eq!(suggest_name("\u{65e5}\u{672c}", free), "server");
        assert_eq!(suggest_name("", free), "server");
        assert_eq!(suggest_name("T3 Code", free), "t3-code-2");
        assert_eq!(suggest_name("files", |n| n == "files"), "files-2");
        let taken = |n: &str| n == "files" || n == "files-2";
        assert_eq!(suggest_name("files", taken), "files-3");
        let long = "a".repeat(60);
        assert_eq!(suggest_name(&long, free), "a".repeat(48));
        let second = suggest_name(&long, |n| n.len() == 48 && !n.contains('-'));
        assert_eq!(second, format!("{}-2", "a".repeat(46)));
        assert!(is_name(&second));

        assert!(is_suggested_name("Files", "files"));
        assert!(is_suggested_name("Files", "files-12"));
        assert!(!is_suggested_name("Files", "files-1"));
        assert!(!is_suggested_name("Files", "files-02"));
        assert!(!is_suggested_name("Files", "other"));
        assert!(!is_suggested_name("T3 Code", "t3-code"));
    }

    #[test]
    fn a_transport_shows_its_command_line_or_address() {
        assert_eq!(summary(&stdio("npx", &["-y", "a b"])), "npx -y a b");
        assert_eq!(
            summary(&http("https://a.example/mcp")),
            "https://a.example/mcp"
        );
        // Absent, empty and malformed values read as nothing.
        assert_eq!(summary(&json!({"type": "stdio", "command": "x"})), "x");
        assert_eq!(summary(&json!({"type": "stdio", "args": "y"})), "");
        assert_eq!(summary(&json!({"type": "ws", "url": "wss://a"})), "wss://a");
        assert_eq!(summary(&Value::Null), "");
        assert_eq!(transport(&json!({})), Transport::Unknown("".into()));
        let odd = json!({"transport": {"type": "sse"}});
        assert_eq!(transport(&odd), Transport::Unknown("sse".into()));
        assert!(is_on(&json!({})));
        assert!(!is_on(&json!({"enabled": false})));
    }

    #[test]
    fn unknown_fields_are_named_wherever_they_are() {
        let known = json!({"enabled": true, "transport": {"type": "http", "url": "u",
            "headers": [{"name": "A", "value": "", "sensitive": true, "valueRedacted": true}],
            "oauth": {"clientId": "c", "clientSecret": {"value": "", "sensitive": true}}}});
        assert_eq!(unknown_fields(&known), Vec::<String>::new());
        let odd = json!({"enabled": true, "timeout": 3, "transport": {"type": "stdio",
            "command": "x", "cwd": "/a", "env": [{"name": "A", "kind": 1}, {"kind": 2}, 7]}});
        assert_eq!(unknown_fields(&odd), ["timeout", "cwd", "kind"]);
        let later = json!({"transport": {"type": "ws", "url": "u", "ping": 1}, "note": ""});
        assert_eq!(unknown_fields(&later), ["note"]);
        // Known ones that hold something else.
        let odd = json!({"transport": {"type": "stdio", "command": ["x"], "args": [],
            "env": [{"name": "A", "value": 3}, {"name": "B", "value": null}, {"name": {}}]}});
        assert_eq!(unknown_fields(&odd), ["command", "name", "value of A"]);
        let odd = json!({"transport": {"type": "stdio", "command": "x", "args": ["a", {}],
            "env": {"A": "1"}}});
        assert_eq!(unknown_fields(&odd), ["args", "env"]);
        assert_eq!(unknown_fields(&Value::Null), Vec::<String>::new());
    }

    #[test]
    fn rows_say_what_their_group_does_not() {
        let servers = json!({
            "in": {"transport": http("https://in")},
            "out": {"transport": http("https://out")},
            "off": {"enabled": false, "transport": http("https://off")},
            "local": {"transport": stdio("npx", &[])},
            "keyed": {"transport": {"type": "http", "url": "https://k",
                "headers": [{"name": "A"}]}},
            "open": {"transport": http("https://open")},
            "down": {"transport": http("https://down")},
            "plain": {"transport": http("http://plain")},
            "later": {"transport": {"type": "ws", "url": "wss://later"}},
            "new": {"transport": http("https://new")},
        });
        let answer = json!({"enabled": true, "servers": [
            {"name": "in", "summary": "", "signIn": "signed-in"},
            {"name": "out", "summary": "", "signIn": "signed-out"},
            {"name": "off", "summary": "", "signIn": "signed-out", "unavailable": "turned-off"},
            {"name": "local", "summary": "", "signIn": "no-sign-in",
                "unavailable": "runs-locally"},
            {"name": "keyed", "summary": "", "signIn": "no-sign-in"},
            {"name": "open", "summary": "", "signIn": "no-sign-in"},
            {"name": "down", "summary": "", "signIn": "unreachable"},
            {"name": "plain", "summary": "", "signIn": "no-sign-in",
                "unavailable": "insecure-address"},
            {"name": "later", "summary": "", "signIn": "no-sign-in"},
            {"name": "gone", "summary": "https://gone", "signIn": "paused"},
            {"summary": "no name"}, 7
        ]});
        let (rows, headings) = grouped(rows(&entries(&servers), Some(&answer)));
        assert!(headings);
        let said: Vec<_> = rows
            .iter()
            .map(|row| (row.name, row.group(), row.note()))
            .collect();
        use Group::{NeedsSignIn, Other, SignedIn};
        assert_eq!(
            said,
            [
                ("in", SignedIn, None),
                ("out", NeedsSignIn, None),
                ("down", Other, Some(Note::Unreachable)),
                ("gone", Other, Some(Note::UnknownState("paused".into()))),
                ("keyed", Other, Some(Note::Headers)),
                ("later", Other, Some(Note::UnknownTransport("ws".into()))),
                ("local", Other, Some(Note::Local)),
                ("new", Other, Some(Note::Unchecked)),
                ("open", Other, Some(Note::NoSignIn)),
                ("plain", Other, Some(Note::Insecure)),
                ("off", Other, Some(Note::TurnedOff)),
            ]
        );
        assert!(rows[1].offers_sign_in());
        assert!(!rows[0].offers_sign_in());
        assert_eq!(rows[3].summary, "https://gone");
        assert!(rows[3].entry.is_none());
    }

    /// The settings change before the gateway is asked again.
    #[test]
    fn a_switch_turned_since_the_answer_wins() {
        let answer = json!({"servers": [
            {"name": "a", "signIn": "signed-out", "unavailable": "turned-off"},
            {"name": "b", "signIn": "signed-in"},
        ]});
        let servers = json!({"a": {"enabled": true, "transport": http("https://a")},
            "b": {"enabled": false, "transport": http("https://b")}});
        let rows = rows(&entries(&servers), Some(&answer));
        assert_eq!(rows[0].note(), Some(Note::Unchecked));
        assert!(!rows[0].offers_sign_in());
        assert_eq!(rows[1].note(), Some(Note::SignedInTurnedOff));
        assert_eq!(rows[1].group(), Group::SignedIn);
    }

    #[test]
    fn an_answer_that_says_nothing_leaves_the_settings_rows() {
        let servers = json!({"a": {"transport": http("https://a")}});
        for answer in [json!({}), json!(null), json!({"servers": "x"}), json!([])] {
            let (rows, headings) = grouped(rows(&entries(&servers), Some(&answer)));
            assert_eq!(rows.len(), 1, "{answer}");
            assert_eq!(rows[0].note(), Some(Note::Unchecked), "{answer}");
            assert!(!headings);
        }
        assert!(grouped(rows(&[], None)).0.is_empty());
    }

    #[test]
    fn the_gateway_off_says_what_it_keeps_from() {
        let impact = |states: &[&str]| {
            let servers: Vec<Value> = states
                .iter()
                .enumerate()
                .map(|(at, state)| {
                    json!({"name": format!("s{at}"), "signIn": state, "unavailable": "labs-off"})
                })
                .collect();
            let answer = json!({"servers": servers});
            let rows = rows(&[], Some(&answer));
            assert!(rows.iter().all(|row| !row.offers_sign_in()));
            gateway_off(&rows)
        };
        assert_eq!(impact(&["signed-in", "signed-out"]), Some(GatewayOff::Both));
        assert_eq!(impact(&["signed-in"]), Some(GatewayOff::Use));
        assert_eq!(impact(&["signed-out"]), Some(GatewayOff::SignIn));
        assert_eq!(impact(&["no-sign-in", "unreachable"]), None);
        assert_eq!(impact(&[]), None);
    }

    #[test]
    fn a_switch_sends_back_what_it_does_not_know() {
        let entry = json!({"enabled": true, "later": [1], "transport": {"type": "ws", "x": {}}});
        assert_eq!(
            server_patch("a", Some(switched(&entry, false))),
            json!({"mcpServers": {"a": {"enabled": false, "later": [1],
                "transport": {"type": "ws", "x": {}}}}})
        );
        assert_eq!(server_patch("a", None), json!({"mcpServers": {"a": null}}));
    }

    #[test]
    fn a_project_switches_a_server_and_keeps_its_other_overrides() {
        let mut settings = json!({"mcpServers": {"a": {"transport": http("https://a")}},
            "projectSettingsOverrides": {"p": {"later": 1, "mcpServers": {
                "own": {"enabled": true, "transport": {"type": "ws"}}}}}});
        let patch = project_switch_patch(&settings, "p", "a", false);
        let overrides = json!({"later": 1, "mcpServers": {"a": {"enabled": false},
            "own": {"enabled": true, "transport": {"type": "ws"}}}});
        assert_eq!(patch, json!({"projectSettingsOverrides": {"p": overrides}}));
        // Turned back: the project follows the environment again.
        settings["projectSettingsOverrides"]["p"] = overrides;
        let patch = project_switch_patch(&settings, "p", "a", true);
        assert_eq!(
            patch["projectSettingsOverrides"]["p"]["mcpServers"],
            json!({"own": {"enabled": true, "transport": {"type": "ws"}}})
        );
        // Its own server keeps its transport.
        let patch = project_switch_patch(&settings, "p", "own", false);
        assert_eq!(
            patch["projectSettingsOverrides"]["p"]["mcpServers"]["own"],
            json!({"enabled": false, "transport": {"type": "ws"}})
        );
        // A project with nothing left has no overrides.
        let only = json!({"mcpServers": {"a": {"transport": http("https://a")}},
            "projectSettingsOverrides": {"p": {"mcpServers": {"a": {"enabled": false}}}}});
        let patch = project_switch_patch(&only, "p", "a", true);
        assert_eq!(patch, json!({"projectSettingsOverrides": {"p": null}}));
        // The first override of a project.
        let none = json!({"mcpServers": {"a": {}}});
        let patch = project_switch_patch(&none, "p", "a", false);
        let first = json!({"p": {"mcpServers": {"a": {"enabled": false}}}});
        assert_eq!(patch, json!({"projectSettingsOverrides": first}));
    }

    /// As `applyServerSettingsPatch` writes them.
    #[test]
    fn what_the_server_took_is_in_the_copy_of_the_settings() {
        let mut settings = json!({"theme": "dark", "mcpServers": {"a": {"enabled": true}, "b": {}},
            "projectSettingsOverrides": {"p": {"later": 1, "mcpServers": {"own": {}, "b": {}}},
                "q": {}},
            "codexMcpToolApprovals": [{"tool": "x"}, {"tool": "y"}]});
        let mut took = |patch: Value| {
            apply(&mut settings, &patch);
            settings.clone()
        };
        let after = took(server_patch("a", Some(json!({"enabled": false}))));
        assert_eq!(
            after["mcpServers"],
            json!({"a": {"enabled": false}, "b": {}})
        );
        let after = took(server_patch("b", None));
        assert_eq!(after["mcpServers"], json!({"a": {"enabled": false}}));

        let removed = json!({"projectId": "p", "name": "own"});
        let after = took(json!({"removeProjectMcpServer": removed}));
        let left = json!({"p": {"later": 1, "mcpServers": {"b": {}}}, "q": {}});
        assert_eq!(after["projectSettingsOverrides"], left);
        let after = took(json!({"projectSettingsOverrides": {"p": null}}));
        assert_eq!(after["projectSettingsOverrides"], json!({"q": {}}));

        let off = |name: &str, off: bool| agent_server_patch(&Value::Null, true, name, off);
        took(off("n", true));
        let after = took(off("m", true));
        assert_eq!(after["disabledAgentMcpServers"], json!(["n", "m"]));
        let after = took(off("n", false));
        assert_eq!(after["disabledAgentMcpServers"], json!(["m"]));
        let after = took(json!({"disabledAgentMcpServers": []}));
        assert_eq!(after["disabledAgentMcpServers"], json!([]));

        let after = took(json!({"revokeCodexMcpToolApprovals": [{"tool": "x"}]}));
        assert_eq!(after["codexMcpToolApprovals"], json!([{"tool": "y"}]));
        let after = took(json!({"mcpGatewayEnabled": true}));
        assert_eq!(after["mcpGatewayEnabled"], true);
        assert_eq!(after["theme"], "dark");

        // Settings of another shape are left alone.
        for odd in [Value::Null, json!([]), json!({"mcpServers": 3})] {
            let mut settings = odd.clone();
            apply(&mut settings, &server_patch("a", Some(json!({}))));
            apply(&mut settings, &json!({"removeProjectMcpServer": 1}));
            assert_eq!(settings, odd);
        }
    }

    #[test]
    fn a_project_s_own_servers_are_those_with_a_transport() {
        let settings = json!({"projectSettingsOverrides": {"p": {"mcpServers": {
            "own": {"transport": {"type": "stdio", "command": "x"}},
            "switch": {"enabled": false}, "null": {"transport": null}}}}});
        let own: Vec<_> = project_servers(&settings, "p")
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(own, ["own"]);
        assert!(project_servers(&settings, "other").is_empty());
        assert!(is_own_server(&settings, "own"));
        assert!(!is_own_server(&settings, "switch"));
        assert!(project_servers(&Value::Null, "p").is_empty());
        assert_eq!(environment_servers(&json!({})), None);
        assert_eq!(environment_servers(&json!({"mcpServers": null})), None);
    }

    #[test]
    fn an_agent_s_server_turns_off_one_by_one_or_with_the_whole_list() {
        let settings = json!({"disabledAgentMcpServers": ["a", "b", 3],
            "mcpServers": {"b": {"transport": http("https://b")}}});
        assert!(is_agent_server_off(&settings, "a"));
        assert!(!is_agent_server_off(&settings, "b"));
        assert!(!is_agent_server_off(&json!({}), "a"));
        let one = json!({"setAgentMcpServerOff": {"name": "a", "off": false}});
        assert_eq!(agent_server_patch(&settings, true, "a", false), one);
        let list = agent_server_patch(&settings, false, "a", false);
        assert_eq!(list, json!({"disabledAgentMcpServers": ["b"]}));
        let list = agent_server_patch(&settings, false, "c", true);
        assert_eq!(list, json!({"disabledAgentMcpServers": ["a", "b", "c"]}));
    }

    #[test]
    fn a_found_server_is_added_under_the_same_address_and_variables() {
        let server = |transport: Value| {
            let answer = json!({"servers": [{"name": "Files", "transport": transport,
                "valuesToEnter": [], "dropped": ["cwd"], "sources": [
                    {"agent": "Claude", "driver": "claudeAgent", "file": "~/.claude.json"},
                    {"agent": "Claude", "driver": "claudeAgent", "file": "~/.claude.json",
                        "project": "/work/site/", "disabled": true},
                    {"agent": "Codex", "driver": "codex", "file": "~/.codex/config.toml"}]}]});
            AgentServer::read_all(&answer).remove(0)
        };
        let keyed = |value: &str, sensitive: bool| {
            json!({"type": "stdio", "command": "npx", "args": ["a b"],
                "env": [{"name": "KEY", "value": value, "sensitive": sensitive}]})
        };
        let saved = |name: &str, transport: Value| {
            let mut servers = Map::new();
            servers.insert(
                name.into(),
                json!({"enabled": true, "transport": transport}),
            );
            servers
        };
        let found = server(keyed("", true));
        assert!(found.is_added(&saved("files", keyed("", true))));
        assert!(found.is_added(&saved("files-2", keyed("", true))));
        assert!(!found.is_added(&saved("other", keyed("", true))));
        assert!(!found.is_added(&saved("files", stdio("npx", &["a b"]))));
        let split = json!({"type": "stdio", "command": "npx", "args": ["a", "b"],
            "env": [{"name": "KEY"}]});
        assert!(!found.is_added(&saved("files", split)));
        let written = server(keyed("${KEY}", false));
        assert!(!written.is_added(&saved("files", keyed("${OTHER}", false))));
        assert!(written.is_added(&saved("files", keyed("${KEY}", false))));
        assert!(!found.is_added(&Map::new()));

        assert_eq!(found.sources_compact(), "Claude, Claude \u{b7} site, Codex");
        assert_eq!(
            found.sources_detail(),
            "Claude (~/.claude.json)\nClaude \u{b7} /work/site/ (~/.claude.json)\n\
             Codex (~/.codex/config.toml)"
        );
        assert_eq!(found.dropped, ["cwd"]);
        assert_eq!(found.entry()["enabled"], true);
    }

    #[test]
    fn what_cannot_be_added_says_what_it_uses() {
        let answer = json!({"servers": [
            {"name": "z", "transport": http("https://z"), "sources": [{"disabled": true}]},
            {"name": "old", "unsupported": "sse", "sources": []},
            {"name": "new", "transport": {"type": "ws", "url": "wss://n"}},
            {"name": "done", "transport": http("https://done")},
            {"transport": http("https://nameless")}, null]});
        let mut found = AgentServer::read_all(&answer);
        let servers = json!({"done": {"transport": http("https://done")}});
        sort_agent_servers(&mut found, servers.as_object().expect("servers"));
        let said: Vec<_> = found
            .iter()
            .map(|server| (server.name.as_str(), server.unsupported.as_deref()))
            .collect();
        let expected = [
            ("z", None),
            ("done", None),
            ("new", Some("ws")),
            ("old", Some("sse")),
        ];
        assert_eq!(said, expected);
        // Every agent has it off, so it is added off.
        assert_eq!(found[0].entry()["enabled"], false);
        assert!(found[2].transport.is_none());
        for answer in [json!({}), json!({"servers": 1}), Value::Null] {
            assert!(AgentServer::read_all(&answer).is_empty());
        }
    }

    #[test]
    fn failures_come_from_providers_that_are_on() {
        let config = json!({"settings": {"disabledAgentMcpServers": ["skipped"]}, "providers": [
            {"enabled": true, "instanceId": "codex", "driver": "codex", "displayName": "Codex",
                "mcpStartupFailures": [
                    {"name": "a", "canDisable": true, "definedBy": "agent", "projectId": null},
                    {"name": "b", "canDisable": false, "definedBy": "project", "projectId": "p",
                        "signIn": {"threadId": "t", "providerThreadId": "pt"}},
                    {"name": "c", "definedBy": "cloud", "signIn": {"threadId": "t"}},
                    {"name": "skipped", "definedBy": "agent"}, {}, 4]},
            {"enabled": false, "driver": "x", "mcpStartupFailures": [{"name": "d"}]},
            {"enabled": true, "instanceId": "i", "driver": "claudeAgent"}, 7]});
        let failures = failures(&config);
        assert_eq!(failures.len(), 3);
        assert_eq!(failures[0].defined_by, DefinedBy::Agent);
        assert!(failures[0].can_disable);
        assert_eq!(failures[0].provider, "Codex");
        assert_eq!(failures[1].defined_by, DefinedBy::Project("p".into()));
        assert_eq!(failures[1].sign_in, Some(("t".into(), "pt".into())));
        assert_eq!(failures[2].defined_by, DefinedBy::Unknown);
        assert_eq!(failures[2].sign_in, None);
        assert!(super::failures(&Value::Null).is_empty());
    }

    /// What a notice offers depends on whose server it is, and on what the settings hold.
    #[test]
    fn a_sign_in_is_refused_by_whoever_gave_the_server() {
        let settings = json!({
            "mcpServers": {"given": {"enabled": true}, "asked-no-more": {}},
            "projectSettingsOverrides": {"p": {"mcpServers": {"project": {"transport": {}}}}},
            "disabledAgentMcpServers": ["skipped", "given"],
            "dismissedMcpSignIns": ["asked-no-more", 7]});
        for (server, refusal) in [
            ("own", Some(Refusal::TurnOff)),
            ("skipped", None),
            // The environment's: the agents' list does not reach it.
            ("given", Some(Refusal::StopAsking)),
            ("project", Some(Refusal::StopAsking)),
            ("asked-no-more", None),
            // Codex could not turn it off.
            ("own.dotted", Some(Refusal::StopAsking)),
        ] {
            assert_eq!(sign_in_refusal(&settings, server), refusal, "{server}");
        }
        // An older server has neither setting; a malformed one is none.
        for settings in [
            json!({}),
            Value::Null,
            json!({"disabledAgentMcpServers": "own", "dismissedMcpSignIns": {}}),
        ] {
            for server in ["own", "own.dotted"] {
                assert_eq!(sign_in_refusal(&settings, server), None, "{settings}");
            }
        }
        // What the list holds goes back with it, read or not.
        let patch = stop_asking_patch(&settings, "given");
        let whole = json!({"dismissedMcpSignIns": ["asked-no-more", 7, "given"]});
        assert_eq!(patch, whole);
        let mut settings = settings;
        apply(&mut settings, &patch);
        assert_eq!(sign_in_refusal(&settings, "given"), None);
        assert_eq!(stop_asking_patch(&settings, "given"), whole);
    }
}
