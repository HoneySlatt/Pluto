//! Who may use the server, as Settings → Connections lists them: the pairing links that wait for a
//! device and the clients already paired (T3's `state/auth.ts`, `ConnectionsSettings.logic.ts` and
//! `authScopeOptions.ts`), and what this very connection may do (`sessionGrantsScope`).
//!
//! A link's code is a credential. The server gives it once, in the answer to its creation
//! (`Created`), and never in the lists read here.

mod calls;

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;
use zeroize::Zeroizing;

pub use calls::{Answer, Call, Created, Failure, Unpaired, pair, send};

use crate::timeline::parse_time;

pub const ACCESS_READ: &str = "access:read";
pub const ACCESS_WRITE: &str = "access:write";
pub const DIAGNOSTICS_READ: &str = "diagnostics:read";
pub const ENVIRONMENT_MAINTAIN: &str = "environment:maintain";
const TERMINAL_READ: &str = "terminal:read";
const TERMINAL_OPERATE: &str = "terminal:operate";
const RELAY_CONFIGURE: &str = "relay:configure";

/// One permission a link can give (`AUTH_SCOPE_OPTIONS`).
pub struct ScopeOption {
    pub scope: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// What to know before giving it, said once it is chosen.
    pub warning: Option<&'static str>,
}

const fn option(
    scope: &'static str,
    title: &'static str,
    description: &'static str,
) -> ScopeOption {
    ScopeOption {
        scope,
        title,
        description,
        warning: None,
    }
}

/// `AUTH_SCOPE_OPTIONS`, in its order.
pub const SCOPES: [ScopeOption; 17] = [
    option(
        "orchestration:read",
        "View environment",
        "Read threads, status, checkpoints, and configuration.",
    ),
    option(
        "orchestration:operate",
        "Operate tasks",
        "Start, update, and stop tasks.",
    ),
    option(
        "settings:write",
        "Change environment settings",
        "Edit environment preferences and keybindings.",
    ),
    option(
        "providers:manage",
        "Manage providers",
        "Configure, install, sign in to, and update providers and usage sources.",
    ),
    option(
        ENVIRONMENT_MAINTAIN,
        "Maintain environment",
        "Update the server and control environment processes.",
    ),
    option(
        "preview:operate",
        "Control previews",
        "Open browser previews and host browser automation.",
    ),
    option(
        DIAGNOSTICS_READ,
        "View diagnostics and usage",
        "Read process diagnostics, resource history, and usage totals.",
    ),
    option(
        TERMINAL_READ,
        "View terminals",
        "Read existing terminal output and status.",
    ),
    ScopeOption {
        scope: TERMINAL_OPERATE,
        title: "Use terminals",
        description: "Create terminals and send input to running shells.",
        warning: Some(
            "Terminal commands can read or change files within the server account's permissions.",
        ),
    },
    option(
        "source-control:write",
        "Change source control",
        "Commit, push, manage branches and repositories, and change pull requests.",
    ),
    option(
        "filesystem:read",
        "Read files",
        "Browse host files, search workspaces, and inspect local changes.",
    ),
    option(
        "filesystem:write",
        "Write files",
        "Edit workspace files and save plans to disk.",
    ),
    option(
        ACCESS_READ,
        "View access",
        "Inspect pairing links and authorized clients.",
    ),
    option(
        ACCESS_WRITE,
        "Manage access",
        "Issue and revoke credentials for other clients.",
    ),
    option(
        "relay:read",
        "View relay",
        "Inspect managed relay connectivity.",
    ),
    option(
        "relay:write",
        "Manage relay",
        "Update relay preferences or unlink T3 Connect.",
    ),
    ScopeOption {
        scope: RELAY_CONFIGURE,
        title: "Configure relay (admin)",
        description: "Set up or replace T3 Connect, including its trusted pairing credential issuer.",
        warning: Some("This client can change who can issue pairing credentials."),
    },
];

/// The "Read only" choice.
const READ_ONLY: [&str; 4] = [
    "orchestration:read",
    "filesystem:read",
    DIAGNOSTICS_READ,
    TERMINAL_READ,
];

/// What a new link is about to give: each permission this connection holds, chosen or not. Nobody
/// gives more than they have. An older server's are offered by the names it knows them by, not by
/// the finer ones they stand for, which it would refuse.
#[derive(Clone)]
pub struct Choice(Vec<(&'static ScopeOption, bool)>);

impl Choice {
    /// Begins as `standard`.
    pub fn new(grants: &Grants) -> Self {
        let held = SCOPES.iter().filter(|option| grants.names(option.scope));
        let mut choice = Self(held.map(|option| (option, false)).collect());
        choice.standard();
        choice
    }

    /// `AuthStandardClientScopes`: everything but the relay's administration.
    pub fn standard(&mut self) {
        self.choose(|scope| scope != RELAY_CONFIGURE);
    }

    pub fn read_only(&mut self) {
        self.choose(|scope| READ_ONLY.contains(&scope));
    }

    fn choose(&mut self, wanted: impl Fn(&str) -> bool) {
        for (option, on) in &mut self.0 {
            *on = wanted(option.scope);
        }
    }

    pub fn options(&self) -> &[(&'static ScopeOption, bool)] {
        &self.0
    }

    pub fn holds(&self, scope: &str) -> bool {
        let mut chosen = self.0.iter();
        chosen.any(|(option, on)| *on && option.scope == scope)
    }

    fn set(&mut self, scope: &str, on: bool) {
        for (option, chosen) in &mut self.0 {
            if option.scope == scope {
                *chosen = on;
            }
        }
    }

    /// `togglePairingScopeSelection`: a terminal cannot be used without being seen.
    pub fn toggle(&mut self, scope: &str) {
        let on = !self.holds(scope);
        self.set(scope, on);
        match (scope, on) {
            (TERMINAL_OPERATE, true) => self.set(TERMINAL_READ, true),
            (TERMINAL_READ, false) => self.set(TERMINAL_OPERATE, false),
            _ => {}
        }
    }

    pub fn scopes(&self) -> Vec<String> {
        let chosen = self.0.iter().filter(|(_, on)| *on);
        chosen.map(|(option, _)| option.scope.to_owned()).collect()
    }
}

/// What a connection may do, from the server's answer about its session (`AuthSessionState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Grants {
    held: Vec<String>,
    /// The server is older than the finer permissions: a broad one stands for those it was split
    /// into (`legacyParents`).
    broad: bool,
}

impl Grants {
    pub fn of(session: &Value) -> Self {
        if session["authenticated"] != true {
            return Self {
                held: Vec::new(),
                broad: false,
            };
        }
        match session["permissions"].as_array() {
            Some(_) => Self {
                held: strings(&session["permissions"]),
                broad: false,
            },
            None => Self {
                held: strings(&session["scopes"]),
                broad: session["auth"]["serverUpdateScope"].is_null(),
            },
        }
    }

    /// Whether the server itself named this permission.
    fn names(&self, scope: &str) -> bool {
        self.held.iter().any(|name| name == scope)
    }

    /// `sessionGrantsScope`.
    pub fn allow(&self, scope: &str) -> bool {
        self.names(scope) || self.broad && broader(scope).is_some_and(|parent| self.names(parent))
    }
}

/// `legacyParents`.
fn broader(scope: &str) -> Option<&'static str> {
    match scope {
        "filesystem:read" | DIAGNOSTICS_READ => Some("orchestration:read"),
        "settings:write"
        | "providers:manage"
        | ENVIRONMENT_MAINTAIN
        | "preview:operate"
        | "source-control:write"
        | "filesystem:write" => Some("orchestration:operate"),
        TERMINAL_READ => Some(TERMINAL_OPERATE),
        _ => None,
    }
}

fn strings(list: &Value) -> Vec<String> {
    let items = list.as_array().into_iter().flatten();
    items.filter_map(Value::as_str).map(str::to_owned).collect()
}

/// A text that says something.
fn said(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The permissions of a link or a client, by their names on the wire: one that this version does
/// not know is listed as the server calls it. An older server says `scopes` alone.
fn permissions(entry: &Value) -> Vec<String> {
    match entry["permissions"].as_array() {
        Some(_) => strings(&entry["permissions"]),
        None => strings(&entry["scopes"]),
    }
}

/// A pairing link that nobody used yet (`AuthPairingLink`).
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub id: String,
    pub label: Option<String>,
    pub scopes: Vec<String>,
    pub created_at: String,
    pub expires_at: String,
    /// A T3 Connect device that waits for an approval, not a link.
    device: bool,
}

impl Link {
    fn read(entry: &Value) -> Option<Self> {
        Some(Self {
            id: said(&entry["id"])?,
            label: said(&entry["label"]),
            scopes: permissions(entry),
            created_at: said(&entry["createdAt"]).unwrap_or_default(),
            expires_at: said(&entry["expiresAt"]).unwrap_or_default(),
            device: !entry["connectDeviceRequest"].is_null(),
        })
    }

    /// The time it has left: none once it expired, `None` when the server's date says nothing.
    fn left(&self, now: DateTime<Utc>) -> Option<Duration> {
        let left = parse_time(&self.expires_at)? - now;
        Some(left.to_std().unwrap_or_default())
    }

    fn is_expired(&self, now: DateTime<Utc>) -> bool {
        self.left(now).is_some_and(|left| left.is_zero())
    }

    /// `formatExpiresInLabel`, and how long it stays true. Above a minute the seconds are left
    /// out, so that an open page is drawn again once a minute rather than once a second.
    pub fn expiry(&self, now: DateTime<Utc>) -> (String, Option<Duration>) {
        let Some(left) = self.left(now) else {
            return ("Expiry unknown".into(), None);
        };
        let seconds = left.as_secs();
        if seconds < 60 {
            let label = match seconds {
                0..5 => "Expires in a moment".into(),
                _ => format!("Expires in {seconds}s"),
            };
            let next = match seconds {
                0..5 => left,
                _ => left - Duration::from_secs(seconds) + Duration::from_millis(1),
            };
            return (label, Some(next));
        }
        let minutes = seconds / 60;
        let parts = [
            (minutes / 1440, "d"),
            (minutes / 60 % 24, "h"),
            (minutes % 60, "m"),
        ];
        let parts = parts.iter().filter(|(count, _)| *count > 0);
        let parts: Vec<_> = parts
            .map(|(count, unit)| format!("{count}{unit}"))
            .collect();
        let next = left - Duration::from_secs(minutes * 60) + Duration::from_millis(1);
        (format!("Expires in {}", parts.join(" ")), Some(next))
    }
}

/// A paired client (`AuthClientSession`).
#[derive(Clone, Debug, PartialEq)]
pub struct Client {
    pub id: String,
    pub name: String,
    /// The kind of device, its system, its browser and its address, those that are known.
    pub device: Vec<String>,
    pub scopes: Vec<String>,
    pub last_connected_at: Option<String>,
    pub connected: bool,
    /// This very connection.
    pub current: bool,
    issued_at: String,
}

impl Client {
    fn read(entry: &Value) -> Option<Self> {
        let client = &entry["client"];
        let (os, browser) = (said(&client["os"]), said(&client["browser"]));
        let kind = said(&client["deviceType"]).and_then(|kind| {
            Some(match kind.as_str() {
                "unknown" => return None,
                "desktop" => "Desktop".into(),
                "mobile" => "Mobile".into(),
                "tablet" => "Tablet".into(),
                "bot" => "Bot".into(),
                _ => kind,
            })
        });
        let system: Vec<_> = [&os, &browser].into_iter().flatten().cloned().collect();
        let name = said(&client["label"])
            .or_else(|| (!system.is_empty()).then(|| system.join(" \u{b7} ")))
            .or_else(|| said(&entry["subject"]))
            .unwrap_or_else(|| "Unnamed client".into());
        let device = [kind, os, browser, said(&client["ipAddress"])];
        Some(Self {
            id: said(&entry["sessionId"])?,
            name,
            device: device.into_iter().flatten().collect(),
            scopes: permissions(entry),
            last_connected_at: said(&entry["lastConnectedAt"]),
            connected: entry["connected"] == true,
            current: entry["current"] == true,
            issued_at: said(&entry["issuedAt"]).unwrap_or_default(),
        })
    }

    pub fn is_live(&self) -> bool {
        self.current || self.connected
    }
}

/// The links and the clients, as `subscribeAuthAccess` keeps them.
#[derive(Debug, Default, PartialEq)]
pub struct Listing {
    /// The server said who is there. Until then, there is only what this client created.
    pub listed: bool,
    links: Vec<Link>,
    clients: Vec<Client>,
    /// The links that this client created and the server did not list yet, by their ids. A list
    /// without them may have been read before.
    unlisted: Vec<String>,
    /// An entry had no id, so nothing could be done with it.
    pub unread: bool,
}

impl Listing {
    /// `applyAuthAccessStreamEvent`. An event of another type changes nothing listed here.
    pub fn apply(&mut self, event: &Value) {
        let payload = &event["payload"];
        match event["type"].as_str() {
            Some("snapshot") => {
                let mut last = std::mem::take(self);
                self.listed = true;
                last.links.retain(|link| last.unlisted.contains(&link.id));
                self.links = last.links;
                self.unlisted = last.unlisted;
                for link in payload["pairingLinks"].as_array().into_iter().flatten() {
                    self.keep_link(link);
                }
                for client in payload["clientSessions"].as_array().into_iter().flatten() {
                    self.keep_client(client);
                }
            }
            Some("pairingLinkUpserted") => self.keep_link(payload),
            Some("pairingLinkRemoved") => self.links.retain(|link| payload["id"] != link.id),
            Some("clientUpserted") => self.keep_client(payload),
            Some("clientRemoved") => {
                self.clients
                    .retain(|client| payload["sessionId"] != client.id);
            }
            _ => {}
        }
    }

    fn keep_link(&mut self, entry: &Value) {
        match Link::read(entry) {
            Some(link) => {
                self.unlisted.retain(|id| *id != link.id);
                self.insert(link);
            }
            None => self.unread = true,
        }
    }

    /// Adds a link that this client has just created, unless the server listed it already.
    pub fn add(&mut self, link: Link) {
        if self.links.iter().all(|other| other.id != link.id) {
            self.unlisted.push(link.id.clone());
            self.insert(link);
        }
    }

    /// The server is about to list everything again: a link that it leaves out has ended.
    pub fn renew(&mut self) {
        self.unlisted.clear();
    }

    /// `ConnectionsSettings` lists the newest first. The server writes every date the same way,
    /// so their texts sort as they do.
    fn insert(&mut self, link: Link) {
        self.links.retain(|other| other.id != link.id);
        self.links.push(link);
        self.links.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    }

    /// `sortDesktopClientSessions`: this one, then the connected ones, then the newest.
    fn keep_client(&mut self, entry: &Value) {
        let Some(client) = Client::read(entry) else {
            self.unread = true;
            return;
        };
        self.clients.retain(|other| other.id != client.id);
        self.clients.push(client);
        self.clients.sort_by(|a, b| {
            let rank = |client: &Client| (client.current, client.connected);
            rank(b)
                .cmp(&rank(a))
                .then_with(|| b.issued_at.cmp(&a.issued_at))
        });
    }

    /// The links that a device can still use.
    pub fn links(&self, now: DateTime<Utc>) -> impl Iterator<Item = &Link> {
        self.links
            .iter()
            .filter(move |link| !link.device && !link.is_expired(now))
    }

    /// Whether a device can still use the link `id`.
    pub fn has(&self, id: &str, now: DateTime<Utc>) -> bool {
        self.links(now).any(|link| link.id == id)
    }

    pub fn clients(&self) -> &[Client] {
        &self.clients
    }

    /// The T3 Connect devices that wait for someone to let them in.
    pub fn waiting_devices(&self, now: DateTime<Utc>) -> usize {
        let waiting = |link: &&Link| link.device && !link.is_expired(now);
        self.links.iter().filter(waiting).count()
    }

    /// `summarizeAuthorizedClients`.
    pub fn summary(&self, now: DateTime<Utc>) -> String {
        let clients = counted(self.clients.len(), "client");
        match self.links(now).count() {
            0 => clients,
            links => format!("{clients} \u{b7} {}", counted(links, "pairing link")),
        }
    }
}

pub fn counted(count: usize, name: &str) -> String {
    format!("{count} {name}{}", if count == 1 { "" } else { "s" })
}

/// `getPairingUrl`: what another device opens to pair, with the code after the `#`, which no
/// browser sends to a server. None when the server's address only means something on this machine.
pub fn pairing_url(server: &str, code: &str) -> Option<Zeroizing<String>> {
    let origin = calls::origin(server).ok()?;
    let here = match origin.host()? {
        url::Host::Domain(name) => name == "localhost" || name.ends_with(".localhost"),
        url::Host::Ipv4(ip) => ip.is_loopback() || ip.is_unspecified(),
        url::Host::Ipv6(ip) => ip.is_loopback() || ip.is_unspecified(),
    };
    if here {
        return None;
    }
    // Room for a code whose every byte is escaped: a text that grows leaves copies behind.
    let mut link = Zeroizing::new(String::with_capacity(
        origin.as_str().len() + PAIR.len() + 3 * code.len(),
    ));
    link.push_str(origin.as_str().trim_end_matches('/'));
    link.push_str(PAIR);
    for part in url::form_urlencoded::byte_serialize(code.as_bytes()) {
        link.push_str(part);
    }
    Some(link)
}

const PAIR: &str = "/pair#token=";

#[cfg(test)]
mod tests;
