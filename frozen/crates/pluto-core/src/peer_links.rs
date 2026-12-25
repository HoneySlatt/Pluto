//! The machines linked to the server's own, where its agents may start and drive threads: what the
//! server says of them, how one is linked, and how an agent's request for a link is accepted (T3's
//! `contracts/peerLink.ts`, `state/peerLinks.ts` and `linkRequest.ts`).
//!
//! A link is made with a pairing code of the other machine, which is a credential. It is here only
//! as it is read from a pairing link and in the payload that carries it; `failure` keeps it out of
//! what is said of a refusal.

#[cfg(test)]
mod tests;

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::agent_requests::filled;
use crate::model::TurnItem;
use crate::timeline::parse_time;

pub const LIST: &str = "peerLinks.list";
pub const LINK: &str = "peerLinks.link";
pub const UNLINK: &str = "peerLinks.unlink";
pub const ANSWER_REQUEST: &str = "peerLinks.answerRequest";

/// `EXPIRY_WARNING_DAYS`.
const EXPIRES_SOON: i64 = 5;
/// In milliseconds.
const DAY: i64 = 86_400_000;

/// `offersLinkedEnvironments`: the server links machines, and its policy lets it.
pub fn offered(config: &Value) -> bool {
    config["environment"]["capabilities"]["peerLinks"] == true
        && config["managedPolicy"]["limits"]["linkedEnvironments"] != false
}

/// What the agents here may do on a linked machine (`AuthMcpClientAccess`), the least first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadOnly,
    Supervised,
    AcceptEdits,
    Auto,
    Full,
}

impl Access {
    pub const ALL: [Self; 5] = [
        Self::ReadOnly,
        Self::Supervised,
        Self::AcceptEdits,
        Self::Auto,
        Self::Full,
    ];

    /// Its name on the wire.
    pub fn key(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::Supervised => "approval-required",
            Self::AcceptEdits => "auto-accept-edits",
            Self::Auto => "auto",
            Self::Full => "full-access",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => "Read only",
            Self::Supervised => "Supervised",
            Self::AcceptEdits => "Auto-accept edits",
            Self::Auto => "Auto",
            Self::Full => "Full access",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::ReadOnly => {
                "Read projects and threads. Cannot start, message or change anything."
            }
            Self::Supervised => "Ask before commands and file changes.",
            Self::AcceptEdits => "Auto-approve edits, ask before other actions.",
            Self::Auto => "Supported providers approve routine actions; others still ask.",
            Self::Full => "Allow commands and edits without prompts.",
        }
    }

    /// What to know before giving it, said once it is chosen.
    pub fn warning(self) -> Option<&'static str> {
        (self == Self::Full).then_some(
            "This machine's agents will act on the other one as you would: they run commands and \
             change files, threads, projects and settings there, and nobody is asked first.",
        )
    }
}

/// An access as the server names it, in the user's words. One this version does not know is told
/// as it was sent.
pub fn access_label(key: &str) -> &str {
    let known = Access::ALL.into_iter().find(|access| access.key() == key);
    known.map_or(key, |access| access.label())
}

/// A linked machine (`PeerLinkSummary`).
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub id: String,
    pub label: String,
    /// Where the server reaches it, the preferred first.
    pub urls: Vec<String>,
    /// As the server names it: read it through `access_label`.
    pub access: String,
    expires_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    status: String,
}

/// How a link stands (`peerLinkHealth`).
#[derive(Clone, Debug, PartialEq)]
pub enum Health {
    Reachable {
        /// The days it has left, once they are few.
        expires_in: Option<i64>,
    },
    /// The machine answers, but the last call over the link failed.
    Failing(String),
    /// With what the server said of it.
    Unreachable(Option<String>),
    Expired,
    /// A status this version does not know, as it was sent.
    Unknown(String),
}

impl Health {
    /// `peerLinkStatusText`.
    pub fn text(&self) -> String {
        match self {
            Self::Reachable { expires_in: None } => "Reachable".into(),
            Self::Reachable {
                expires_in: Some(days),
            } => {
                let plural = if *days == 1 { "" } else { "s" };
                format!("Expires in {days} day{plural}. Link it again to renew.")
            }
            Self::Failing(why) | Self::Unreachable(Some(why)) => why.clone(),
            Self::Unreachable(None) => "Not answering right now.".into(),
            Self::Expired => "Expired. Link it again with a new pairing code.".into(),
            Self::Unknown(status) => {
                format!("In a state that this version of Pluto does not know: {status}")
            }
        }
    }
}

/// A text that says something.
pub(crate) fn said(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

impl Machine {
    /// None without an id: nothing could be asked about it.
    fn read(entry: &Value) -> Option<Self> {
        let id = said(&entry["environmentId"])?;
        let urls = entry["urls"].as_array().into_iter().flatten();
        Some(Self {
            label: said(&entry["label"]).unwrap_or_else(|| id.clone()),
            urls: urls.filter_map(said).collect(),
            access: said(&entry["access"]).unwrap_or_else(|| "Unknown access".into()),
            expires_at: entry["expiresAt"].as_str().and_then(parse_time),
            last_error: said(&entry["lastError"]),
            status: said(&entry["status"]).unwrap_or_else(|| "no status".into()),
            id,
        })
    }

    pub fn health(&self, now: DateTime<Utc>) -> Health {
        let expired = self.expires_at.is_some_and(|end| end <= now);
        match self.status.as_str() {
            _ if expired => Health::Expired,
            "expired" => Health::Expired,
            "unreachable" => Health::Unreachable(self.last_error.clone()),
            "reachable" => match (&self.last_error, self.expires_at) {
                (Some(why), _) => Health::Failing(why.clone()),
                (None, end) => {
                    // A day begun counts as one.
                    let days = end.map(|end| (end - now).num_milliseconds());
                    let days = days.map(|left| (left + DAY - 1).div_euclid(DAY));
                    Health::Reachable {
                        expires_in: days.filter(|days| *days <= EXPIRES_SOON),
                    }
                }
            },
            _ => Health::Unknown(self.status.clone()),
        }
    }

    /// Its addresses to link it at again. One on the loopback names the machine that opens it:
    /// the server refuses it for another machine.
    pub fn addresses(&self) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for url in &self.urls {
            if let Some(origin) = origin(url)
                && !is_loopback(&origin)
                && !found.contains(&origin)
            {
                found.push(origin);
            }
        }
        found
    }

    /// The first address the server has for it, whoever can reach it.
    pub fn address(&self) -> Option<String> {
        let anywhere = self.addresses().into_iter().next();
        anywhere.or_else(|| self.urls.iter().find_map(|url| origin(url)))
    }

    /// The address of a thread there, to open in a browser.
    pub fn thread_address(&self, thread: &str) -> Option<String> {
        let mut address = url::Url::parse(&self.address()?).ok()?;
        let mut path = address.path_segments_mut().ok()?;
        path.clear().push(&self.id).push(thread);
        drop(path);
        Some(address.into())
    }
}

/// The server's answer to `LIST`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machines {
    pub list: Vec<Machine>,
    /// Entries this version cannot read, which are said to be there.
    pub unread: usize,
}

impl Machines {
    pub fn read(answer: &Value) -> Result<Self, String> {
        let Some(links) = answer["links"].as_array() else {
            return Err("The server's answer could not be read.".into());
        };
        let list: Vec<_> = links.iter().filter_map(Machine::read).collect();
        Ok(Self {
            unread: links.len() - list.len(),
            list,
        })
    }

    pub fn find(&self, id: &str) -> Option<&Machine> {
        self.list.iter().find(|machine| machine.id == id)
    }
}

/// `linkDestination`: where a link to `address` sends its pairing code, which a username or a path
/// in it can hide. None when it is not an address on the web.
pub fn origin(address: &str) -> Option<String> {
    let url = url::Url::parse(address.trim()).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

/// Where the address a user typed leads: a name alone is on HTTPS.
pub fn typed_origin(address: &str) -> Option<String> {
    let url = typed_url(address)?;
    origin(url.as_str())
}

fn typed_url(address: &str) -> Option<url::Url> {
    let address = address.trim();
    let is_scheme = |name: &str| {
        let mut letters = name.chars();
        letters.next().is_some_and(|c| c.is_ascii_alphabetic())
            && letters.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    };
    let scheme = address.split_once("://").map(|(scheme, _)| scheme);
    if address.is_empty() || scheme.is_some_and(is_scheme) {
        url::Url::parse(address).ok()
    } else {
        url::Url::parse(&format!("https://{address}")).ok()
    }
}

/// What is in a pairing link, which a machine makes for a new client to open.
pub struct PairingLink {
    /// None when it leads to no address on the web.
    pub origin: Option<String>,
    pub code: Zeroizing<String>,
}

/// The pairing link that `text` is, so that its code is never shown with its address
/// (`resolveRemotePairingTarget`): the machine's own, the one that T3's site opens for it, or
/// either of them in one that opens T3's app.
pub fn pairing_link(text: &str) -> Option<PairingLink> {
    in_link(&opened(text)?)
}

/// The first link in a text that nobody chose, such as a QR code that a camera met or a message
/// that was pasted whole: it must be as servers write it, at `/pair`, since other sites have a
/// `token` in their addresses too. Its code is given alone or not at all.
pub fn written_pairing_link(text: &str) -> Option<PairingLink> {
    // T3's codes are letters and digits (`PAIRING_CODE_ALPHABET`): these belong to the text around
    // the link.
    let around = |c: char| !c.is_ascii_graphic() || "\"'`()[]{}<>|\\,;:!?#*".contains(c);
    written_links(text).find(|link| link.origin.is_some() && !link.code.contains(around))
}

/// Whether there is a pairing code in `text`, even one that `written_pairing_link` does not give:
/// its link leads nowhere on the web, or other words are stuck to it.
pub fn holds_pairing_code(text: &str) -> bool {
    written_links(text).next().is_some()
}

/// What each word of `text` gives when it is a link to `/pair`, less the marks around it, or when
/// one starts in it.
fn written_links(text: &str) -> impl Iterator<Item = PairingLink> {
    // Several times the longest link that a QR code of the desktop client holds.
    const LONGEST: usize = 2_048;
    let words = text.split_whitespace().filter(|word| word.len() <= LONGEST);
    let starts = words.flat_map(|word| {
        // An address may start with the bracket of an IPv6 one. A code ends with a letter or a
        // digit, escaped or not.
        let word = word
            .trim_start_matches(|c: char| !c.is_alphanumeric() && c != '[')
            .trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        let schemes = ["http://", "https://", "t3code://"].into_iter();
        let inside = schemes.flat_map(move |scheme| word.match_indices(scheme));
        std::iter::once(word).chain(inside.map(move |(at, _)| &word[at..]))
    });
    starts.filter_map(|start| {
        let url = opened(start)?;
        matches!(url.path(), "/pair" | "/pair/").then(|| in_link(&url))?
    })
}

/// The address `text`, or the one that it asks T3's app to open.
fn opened(text: &str) -> Option<url::Url> {
    let url = typed_url(text)?;
    let app = url.scheme() == "t3code" || url.scheme().starts_with("t3code-");
    match named(url.query(), "pairingUrl") {
        Some(inner) if app => typed_url(&inner),
        _ => Some(url),
    }
}

fn in_link(url: &url::Url) -> Option<PairingLink> {
    let code = named(url.fragment(), "token").or_else(|| named(url.query(), "token"))?;
    let origin = match named(url.query(), "host") {
        Some(host) => typed_origin(&host),
        None => origin(url.as_str()),
    };
    Some(PairingLink { origin, code })
}

/// What the part `pairs` of a link gives `name`, when it says something.
fn named(pairs: Option<&str>, name: &str) -> Option<Zeroizing<String>> {
    let mut pairs = url::form_urlencoded::parse(pairs?.as_bytes());
    let (_, value) = pairs.find(|(key, _)| key == name)?;
    let value = Zeroizing::new(value.trim().to_owned());
    (!value.is_empty()).then_some(value)
}

/// Whether the server refuses to send a credential to `origin` (`peerOrigin`): over plain http, it
/// does only on its own machine and on a Tailscale network, which encrypts.
pub fn in_the_clear(origin: &str) -> bool {
    origin.starts_with("http:") && !is_loopback(origin) && !is_tailnet(origin)
}

/// `isLocalLoopbackHost`: the server's own machine.
pub fn is_loopback(origin: &str) -> bool {
    let url = url::Url::parse(origin).ok();
    match url.as_ref().and_then(url::Url::host) {
        Some(url::Host::Domain(name)) => name.trim_end_matches('.') == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// `isTailnetHost`: a name of MagicDNS or an address in fd7a:115c:a1e0::/48. Tailscale's IPv4
/// addresses are in a range that others use too, and tell nothing.
fn is_tailnet(origin: &str) -> bool {
    let url = url::Url::parse(origin).ok();
    match url.as_ref().and_then(url::Url::host) {
        Some(url::Host::Domain(name)) => name.trim_end_matches('.').ends_with(".ts.net"),
        Some(url::Host::Ipv6(ip)) => ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
        _ => false,
    }
}

/// A machine by its id, and what to call it.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub id: String,
    pub label: String,
}

impl From<&Machine> for Named {
    fn from(machine: &Machine) -> Self {
        Self {
            id: machine.id.clone(),
            label: machine.label.clone(),
        }
    }
}

/// Where a pairing code goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// Origins, the preferred first.
    pub urls: Vec<String>,
    /// The machine that must answer there, when it is known.
    pub expected: Option<Named>,
}

/// What links the server's machine to `target` with a pairing code made there.
pub fn link(target: &Target, code: &str, access: Access) -> Value {
    let mut payload = json!({"pairingCode": code.trim(), "access": access.key()});
    let mut urls = target.urls.iter();
    payload["url"] = json!(urls.next());
    let others: Vec<_> = urls.collect();
    if !others.is_empty() {
        payload["alternateUrls"] = json!(others);
    }
    if let Some(machine) = &target.expected {
        payload["expectedEnvironmentId"] = json!(machine.id);
        payload["expectedLabel"] = json!(machine.label);
    }
    payload
}

pub fn unlink(machine: &str) -> Value {
    json!({"environmentId": machine})
}

/// Whether the machine that was forgotten did not end its side of the link: its answer says so,
/// or says nothing.
pub fn left_open_there(answer: &Value) -> bool {
    answer["removed"] == true && answer["endedThere"] != true
}

/// Accepts an agent's request by linking `target`.
pub fn accept_with_link(item: &TurnItem, target: &Target, code: &str, access: Access) -> Value {
    let mut answer = json!({"type": "link", "urls": target.urls, "access": access.key(),
        "pairingCode": code.trim()});
    if let Some(machine) = &target.expected {
        answer["environmentId"] = json!(machine.id);
        answer["label"] = json!(machine.label);
    }
    json!({"threadId": item.thread_id, "turnItemId": item.id, "answer": answer})
}

/// Accepts an agent's request with the link there is already.
pub fn accept_with_existing(item: &TurnItem, machine: &str) -> Value {
    json!({"threadId": item.thread_id, "turnItemId": item.id,
        "answer": {"type": "use-existing", "environmentId": machine}})
}

/// Why a link failed, to show: never a refusal that repeats the pairing code.
pub fn failure(error: &str, code: &str) -> String {
    let code = code.trim();
    if !code.is_empty() && error.contains(code) {
        "The pairing code was not accepted.".into()
    } else {
        error.to_owned()
    }
}

/// What an agent's request asks to link (`linkRequestTarget`).
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    /// Whatever answers at this address. The name and the id that came beside it prove nothing.
    Address(String),
    Machine(Named),
    /// The user chooses.
    Any,
}

/// `machines` are those already linked. An address is one of them only where the server reaches
/// it, and no other, there.
pub fn asked(item: &TurnItem, machines: &[Machine]) -> Asked {
    if let Some(address) = filled(item, "url") {
        let wanted = origin(address);
        let there = |machine: &&Machine| {
            let mut urls = machine.urls.iter();
            wanted.is_some() && urls.any(|url| origin(url) == wanted)
        };
        let mut found = machines.iter().filter(there);
        return match (found.next(), found.next()) {
            (Some(machine), None) => Asked::Machine(machine.into()),
            _ => Asked::Address(address.to_owned()),
        };
    }
    let Some(id) = filled(item, "environmentId") else {
        return Asked::Any;
    };
    let known = machines.iter().find(|machine| machine.id == id);
    Asked::Machine(known.map_or_else(
        || Named {
            id: id.to_owned(),
            label: filled(item, "label").unwrap_or(id).to_owned(),
        },
        Named::from,
    ))
}

/// The machine whose name fits the agent's hint best, which is often the user's own words
/// (`linkRequestInitialMachine`).
pub fn hinted<'a>(item: &TurnItem, machines: &'a [Machine]) -> Option<&'a Machine> {
    let hint = filled(item, "hint")?.to_lowercase();
    let mut wanted = hint.as_str();
    for word in ["my ", "our ", "the "] {
        if let Some(rest) = hint.strip_prefix(word) {
            wanted = rest.trim_start();
            break;
        }
    }
    let ranked = machines.iter().filter_map(|machine| {
        let rank = hint_rank(&machine.label.trim().to_lowercase(), wanted)?;
        Some((rank, machine))
    });
    ranked.min_by_key(|(rank, _)| *rank).map(|(_, found)| found)
}

/// `hintRank`: the same name, its beginning, a part of it, or a hint that names it among other
/// words ("the box on hetzner").
fn hint_rank(name: &str, wanted: &str) -> Option<u8> {
    let words = |text: &str| {
        let words = text.split(|c: char| !c.is_alphanumeric());
        let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
        format!(" {} ", words.join(" "))
    };
    if name == wanted {
        Some(0)
    } else if name.starts_with(wanted) {
        Some(1)
    } else if name.contains(wanted) {
        Some(2)
    } else {
        let name = words(name);
        (name.len() > 2 && words(wanted).contains(&name)).then_some(3)
    }
}

/// How a request the user accepted ended (`linkRequestOutcome`). The server takes the answer even
/// when the other machine then refuses the link.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Linked(String),
    Failed(Option<String>),
}

/// None while the server has not said, or when nobody accepted it.
pub fn outcome(item: &TurnItem) -> Option<Outcome> {
    match item.str("linkStatus")? {
        "linked" => {
            let name = filled(item, "linkedLabel").or(filled(item, "linkedEnvironmentId"));
            Some(Outcome::Linked(name.unwrap_or("the machine").to_owned()))
        }
        "failed" => Some(Outcome::Failed(filled(item, "failure").map(str::to_owned))),
        _ => None,
    }
}
