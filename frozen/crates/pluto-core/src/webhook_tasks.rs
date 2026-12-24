//! Scheduled tasks that a web address starts (T3's `scheduledTaskWebhook.ts` and
//! `webhookAddress.ts`): the address and who can call it (`Endpoint`), what the form edits of the
//! schedule (`Draft`), and the requests received (`deliveries`).
//!
//! The address is a credential: its last part is a token, and whoever has it can start an agent.

mod deliveries;
mod filters;
#[cfg(test)]
mod tests;

use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

pub use deliveries::{Deliveries, Delivery, Summary, Tone, deliveries_input, delivery_input};
pub use filters::{Filter, MAX_FILTERS, OPS, Op, Test};

use crate::protocol::socket_url;

/// Which server offers filters and keys against repeats: it has had them since before it said so
/// of one-time schedules. An older one drops them without a word, and would run every request.
pub const RULES_CAPABILITY: &str = "oneTimeSchedules";

/// Where a task's requests go (`task.webhook`). The server says it only to a connection that may
/// operate tasks. Not `Debug`: it holds the token.
pub struct Endpoint {
    path: String,
    /// The public address of T3's relay, when another client set that up.
    relay: Option<String>,
    /// The server has a secret to check signatures with. It never says which.
    pub has_secret: bool,
}

/// Who can call an address.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    /// The machine the server runs on, and the server listens to no other.
    OnlyMachine,
    /// The machine the server runs on. Others may reach the server at another address.
    Machine,
    PrivateNetwork,
    /// The devices of a Tailscale network, unless Funnel opens the address to everyone: only that
    /// network's owner knows.
    Tailnet,
    /// Whoever reaches the server's own address: the client cannot tell who.
    Server,
    /// Anyone, through T3's relay.
    Relay,
}

/// A whole address. Not `Debug`: it holds the token.
pub struct Address {
    pub text: String,
    pub reach: Reach,
}

impl Endpoint {
    pub fn read(task: &Value) -> Option<Self> {
        let webhook = &task["webhook"];
        let text = |key: &str| {
            let text = webhook[key].as_str()?.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        Some(Self {
            path: text("path")?,
            relay: text("url"),
            has_secret: webhook["hasSecret"] == true,
        })
    }

    /// The addresses that are known of the task: the one on `server`, as this client reaches it,
    /// then the others that the server says it answers at (`directEndpoints` of its `config`).
    pub fn addresses(&self, server: &str, config: &Value) -> Vec<Address> {
        let mut addresses: Vec<_> = self.address(server).into_iter().collect();
        let listed = config["directEndpoints"].as_array();
        let elsewhere = listed.into_iter().flatten();
        for other in elsewhere.filter_map(|other| self.elsewhere(other)) {
            let known = addresses.iter_mut().find(|known| known.text == other.text);
            match known {
                // The server knows its networks better than the address tells.
                Some(known) => known.reach = other.reach,
                None => addresses.push(other),
            }
        }
        // How the server was started says whether it listens to others, but not whether something
        // passes requests on to it: the list does, for what the server set up itself.
        let policy = config["auth"]["policy"].as_str();
        let local = matches!(policy, Some("loopback-browser" | "desktop-managed-local"));
        if let [only] = &mut addresses[..]
            && only.reach == Reach::Machine
            && local
            && listed.is_some()
        {
            only.reach = Reach::OnlyMachine;
        }
        addresses
    }

    /// The address on `server`, as this client reaches it. None when it cannot be told.
    fn address(&self, server: &str) -> Option<Address> {
        if let Some(text) = &self.relay {
            return Some(Address {
                text: text.clone(),
                reach: Reach::Relay,
            });
        }
        let mut url = socket_url(server).ok()?;
        let scheme = if url.scheme() == "wss" {
            "https"
        } else {
            "http"
        };
        url.set_scheme(scheme).ok()?;
        let url = url.join(&self.path).ok()?;
        let reach = reach(&url);
        let text = url.into();
        Some(Address { text, reach })
    }

    /// The task at another address of the server's (`ServerDirectEndpoint`).
    fn elsewhere(&self, endpoint: &Value) -> Option<Address> {
        let base = url::Url::parse(endpoint["httpBaseUrl"].as_str()?).ok()?;
        let url = base.join(&self.path).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let reach = match endpoint["kind"].as_str() {
            Some("lan") => Reach::PrivateNetwork,
            Some("tailnet") => Reach::Tailnet,
            _ => reach(&url),
        };
        let text = url.into();
        Some(Address { text, reach })
    }
}

fn reach(url: &url::Url) -> Reach {
    let Some(host) = url.host() else {
        return Reach::Server;
    };
    let machine = match &host {
        url::Host::Domain(name) => {
            let within = |zone: &str| {
                let parent = name.strip_suffix(zone);
                parent.is_some_and(|parent| parent.is_empty() || parent.ends_with('.'))
            };
            if within("ts.net") {
                return Reach::Tailnet;
            }
            if within("local") || within("home.arpa") {
                return Reach::PrivateNetwork;
            }
            within("localhost")
        }
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    };
    // The addresses that the connection itself takes for a private network's, and a bare name.
    let private = || match &host {
        url::Host::Domain(name) => !name.contains('.'),
        _ => socket_url(&format!("http://{host}")).is_ok(),
    };
    if machine {
        Reach::Machine
    } else if private() {
        Reach::PrivateNetwork
    } else {
        Reach::Server
    }
}

impl Reach {
    /// Who can call the address, in words.
    pub fn told(self) -> &'static str {
        match self {
            Self::OnlyMachine => "Only this computer can call this address.",
            Self::Machine => {
                "This computer can call this address. The server may answer others at another one."
            }
            Self::PrivateNetwork => "The devices of this private network can call this address.",
            Self::Tailnet => {
                "The devices of your Tailscale network can call this address, and anyone if \
                 Tailscale Funnel opens it."
            }
            Self::Server => {
                "Works wherever this environment's address is reachable, for example over \
                 Tailscale or your own proxy."
            }
            Self::Relay => {
                "This address goes through T3 Connect's relay, which another client set up. \
                 Pluto neither sets it up nor changes it."
            }
        }
    }

    /// What the owner can do for a service on the internet to call an address that it cannot reach.
    pub fn advice(self) -> Option<&'static str> {
        match self {
            Self::Server | Self::Relay => None,
            Self::OnlyMachine | Self::Machine | Self::PrivateNetwork | Self::Tailnet => Some(
                "To let a service on the internet call it, put your own proxy or Tailscale \
                 Funnel in front of the server, open to the path /api/hooks alone, and give the \
                 service your public address with the same path.",
            ),
        }
    }
}

impl Address {
    /// The machine and the port, which tell one address of a task from another.
    pub fn host(&self) -> &str {
        let after = self.text.split_once("://").map_or("", |(_, rest)| rest);
        after.split('/').next().unwrap_or_default()
    }

    /// The address without its token.
    pub fn masked(&self) -> String {
        let end = self.text.trim_end_matches('/').rfind('/');
        let kept = end.map_or("", |end| &self.text[..=end]);
        format!("{kept}{}", "\u{2022}".repeat(12))
    }
}

/// Why the organization that manages the server refuses these tasks (`managedCapabilityDenial`),
/// from its configuration.
pub fn denied(config: &Value) -> Option<String> {
    let policy = &config["managedPolicy"];
    (policy["limits"]["webhookTasks"] == false).then(|| {
        let name = policy["organization"].as_str().map(str::trim);
        let name = name.filter(|name| !name.is_empty());
        let name = name.unwrap_or("Your organization");
        format!("{name}'s policy does not allow webhook tasks.")
    })
}

/// A key that says which requests are the same (`dedupe`), each a template of the request's parts.
#[derive(Clone, Default, PartialEq)]
struct Repeats {
    replay_key: String,
    coalesce_key: String,
    window: String,
}

/// How a request proves who sent it (`signature`).
#[derive(Clone)]
struct Signature {
    on: bool,
    header: String,
    prefix: String,
    encoding: String,
}

impl Default for Signature {
    fn default() -> Self {
        Self {
            on: false,
            header: "x-hub-signature-256".into(),
            prefix: "sha256=".into(),
            encoding: ENCODINGS[0].into(),
        }
    }
}

pub const ENCODINGS: [&str; 2] = ["hex", "base64"];

/// What the form edits of a webhook task's schedule. Its age limit is not shown, and goes back as
/// it was: a request that comes straight to the server is never too old, only one that T3 Connect's
/// relay held back is. Not `Debug`: it holds the secret that is typed.
pub struct Draft {
    pub filters: Vec<Filter>,
    pub replay_key: String,
    pub coalesce_key: String,
    /// In seconds, as typed.
    pub coalesce_window: String,
    pub signed: bool,
    pub header: String,
    pub prefix: String,
    /// One of `ENCODINGS`, or one that a later server knows, kept until another is chosen.
    pub encoding: String,
    /// The secret typed, empty when the stored one stays.
    pub secret: Zeroizing<String>,
    /// The parts this client cannot read. Each is shown as such and saved as it was.
    pub unread: Parts,
    /// The schedule as the server stored it; null when it was of another kind.
    stored: Value,
}

/// Something true or not of each part of a webhook's schedule that the form changes as one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Parts {
    pub filters: bool,
    pub repeats: bool,
    pub signature: bool,
}

impl Draft {
    pub fn read(schedule: &Value) -> Self {
        let stored = if schedule["type"] == "webhook" {
            schedule.clone()
        } else {
            Value::Null
        };
        let filters = read_filters(&stored["filters"]);
        let repeats = Repeats::read(&stored["dedupe"]);
        let signature = Signature::read(&stored["signature"]);
        let unread = Parts {
            filters: filters.is_none(),
            repeats: repeats.is_none(),
            signature: signature.is_none(),
        };
        let repeats = repeats.unwrap_or_default();
        let signature = signature.unwrap_or_default();
        Self {
            filters: filters.unwrap_or_default(),
            replay_key: repeats.replay_key,
            coalesce_key: repeats.coalesce_key,
            coalesce_window: repeats.window,
            signed: signature.on,
            header: signature.header,
            prefix: signature.prefix,
            encoding: signature.encoding,
            secret: Zeroizing::default(),
            unread,
            stored,
        }
    }

    fn repeats(&self) -> Repeats {
        Repeats {
            replay_key: self.replay_key.trim().into(),
            coalesce_key: self.coalesce_key.trim().into(),
            window: self.coalesce_window.trim().into(),
        }
    }

    fn signature(&self) -> Signature {
        Signature {
            on: self.signed,
            header: self.header.clone(),
            prefix: self.prefix.clone(),
            encoding: self.encoding.clone(),
        }
    }

    /// The parts that a save would write otherwise than the server has them.
    pub fn changed(&self) -> Parts {
        Parts {
            filters: self.filters_changed(),
            repeats: self.repeats_changed(),
            signature: self.signature_changed() || (self.signed && !self.secret.trim().is_empty()),
        }
    }

    fn filters_changed(&self) -> bool {
        if self.unread.filters {
            return false;
        }
        // One that the server has but this client cannot read was changed since the form had its own.
        read_filters(&self.stored["filters"]).is_none_or(|saved| {
            let same = |(saved, now): (&Filter, &Filter)| saved.same(now);
            let same =
                saved.len() == self.filters.len() && saved.iter().zip(&self.filters).all(same);
            // Typed otherwise, two lists may still be written alike.
            !same && filters::written(&self.filters).ok().as_ref() != Some(&self.stored["filters"])
        })
    }

    fn repeats_changed(&self) -> bool {
        let saved = Repeats::read(&self.stored["dedupe"]);
        !self.unread.repeats && saved.is_none_or(|saved| saved != self.repeats())
    }

    fn signature_changed(&self) -> bool {
        let saved = Signature::read(&self.stored["signature"]);
        let now = self.signature();
        !self.unread.signature && saved.is_none_or(|saved| !saved.same(&now))
    }

    /// Takes the task's `schedule` as the server has it now. Each part that the form did not change
    /// becomes the server's. Returns those that both changed, differently: they stay the form's.
    pub fn follow(&mut self, schedule: &Value) -> Parts {
        let live = Self::read(schedule);
        let mine = self.changed();
        if !mine.filters {
            self.filters = live.filters;
            self.unread.filters = live.unread.filters;
        }
        if !mine.repeats {
            self.replay_key = live.replay_key;
            self.coalesce_key = live.coalesce_key;
            self.coalesce_window = live.coalesce_window;
            self.unread.repeats = live.unread.repeats;
        }
        if !mine.signature {
            self.signed = live.signed;
            self.header = live.header;
            self.prefix = live.prefix;
            self.encoding = live.encoding;
            self.unread.signature = live.unread.signature;
        }
        let read = std::mem::replace(&mut self.stored, live.stored);
        let moved = |key: &str| read[key] != self.stored[key];
        let still = self.changed();
        Parts {
            filters: mine.filters && still.filters && moved("filters"),
            repeats: mine.repeats && still.repeats && moved("dedupe"),
            signature: mine.signature && still.signature && moved("signature"),
        }
    }

    /// The form has a rule that an old server would drop.
    pub fn has_rules(&self) -> bool {
        self.unread.filters
            || self.unread.repeats
            || !self.filters.is_empty()
            || self.repeats() != Repeats::default()
    }

    /// The whole schedule, with what this client does not show or cannot read as it was stored.
    /// `Err` names what is wrong.
    pub fn schedule(&self) -> Result<Value, String> {
        let mut schedule = match &self.stored {
            Value::Object(stored) => stored.clone(),
            _ => Map::from_iter([("type".to_owned(), json!("webhook"))]),
        };
        schedule
            .entry("maxDeliveryAgeMinutes")
            .or_insert(Value::Null);
        if self.filters_changed() {
            schedule.insert("filters".into(), filters::written(&self.filters)?);
        }
        if self.repeats_changed() {
            let stored = &self.stored["dedupe"];
            schedule.insert("dedupe".into(), self.repeats().written(stored)?);
        }
        let signature = &self.stored["signature"];
        let mut written = if !self.signature_changed() {
            signature.clone()
        } else if Signature::read(signature).is_some() {
            self.signature().written(signature)
        } else {
            // Another way to sign, which this client cannot read: none of it goes with this one.
            self.signature().written(&Value::Null)
        };
        if let Some(signature) = written.as_object_mut() {
            // The stored secret stays on the server, which keeps it when none comes.
            signature.remove("secret");
            let typed = self.secret.trim();
            if !typed.is_empty() {
                signature.insert("secret".into(), json!(typed));
            }
        }
        schedule.insert("signature".into(), written);
        Ok(Value::Object(schedule))
    }

    /// What of `schedule` a save sends, `live` being the task as the server has it now.
    ///
    /// Filters and keys that were not touched are left out for the server to keep: another device
    /// may have changed them meanwhile. It can keep them only while the task is still the webhook
    /// that the form opened on: once the kind changed on either side both go whole, blanks included
    /// (`cannotInheritWebhookSettings`).
    pub fn to_send(&self, mut schedule: Value, live: Option<&Value>) -> Result<Value, String> {
        let is_webhook = |task: &Value| task["schedule"]["type"] == "webhook";
        let whole = live.is_some_and(|task| self.stored.is_null() || !is_webhook(task));
        let kept_secret = live.is_some_and(|task| {
            is_webhook(task) && Endpoint::read(task).is_some_and(|endpoint| endpoint.has_secret)
        });
        if !self.unread.signature
            && self.signed
            && (self.header.trim().is_empty() || (self.secret.trim().is_empty() && !kept_secret))
        {
            return Err("Enter the signature header and secret.".into());
        }
        let Some(fields) = schedule.as_object_mut() else {
            return Ok(schedule);
        };
        let blank = |key: &str| {
            if key == "filters" {
                json!([])
            } else {
                json!({})
            }
        };
        let parts = [
            ("filters", self.filters_changed()),
            ("dedupe", self.repeats_changed()),
        ];
        for (key, changed) in parts {
            if whole {
                let empty = fields.get(key).is_none_or(Value::is_null);
                if empty {
                    fields.insert(key.into(), blank(key));
                }
            } else if !changed {
                fields.remove(key);
            }
        }
        Ok(schedule)
    }
}

/// None when `filters` is not a list. An absent one is empty.
fn read_filters(filters: &Value) -> Option<Vec<Filter>> {
    match filters {
        Value::Null => Some(Vec::new()),
        Value::Array(filters) => Some(filters.iter().map(Filter::read).collect()),
        _ => None,
    }
}

impl Repeats {
    /// None when `dedupe` cannot be read whole.
    fn read(dedupe: &Value) -> Option<Self> {
        if !dedupe.is_null() && !dedupe.is_object() {
            return None;
        }
        let text = |key: &str| match &dedupe[key] {
            Value::Null => Some(String::new()),
            Value::String(text) => Some(text.clone()),
            _ => None,
        };
        let window = match &dedupe["coalesceWindowSeconds"] {
            Value::Null => String::new(),
            window => window.as_u64()?.to_string(),
        };
        Some(Self {
            replay_key: text("replayKey")?,
            coalesce_key: text("coalesceKey")?,
            window,
        })
    }

    fn written(&self, stored: &Value) -> Result<Value, String> {
        let template = |text: &str, name: &str| match text.trim() {
            "" => Ok(None),
            text if is_template(text) => Ok(Some(json!(text))),
            _ => Err(format!("{name} must contain a valid request placeholder.")),
        };
        let window = match self.window.trim() {
            "" => None,
            typed => {
                let seconds = typed.parse::<u64>().ok();
                let seconds = seconds.filter(|seconds| (10..=3600).contains(seconds));
                let wrong = "Coalesce window must be whole seconds from 10 to 3600.";
                Some(json!(seconds.ok_or(wrong)?))
            }
        };
        let mut written = stored.as_object().cloned().unwrap_or_default();
        for (key, value) in [
            (
                "replayKey",
                template(&self.replay_key, "Duplicate request key")?,
            ),
            ("coalesceKey", template(&self.coalesce_key, "Coalesce key")?),
            ("coalesceWindowSeconds", window),
        ] {
            match value {
                Some(value) => written.insert(key.into(), value),
                None => written.remove(key),
            };
        }
        Ok(Value::Object(written))
    }
}

impl Signature {
    /// None when `signature` cannot be read whole.
    fn read(signature: &Value) -> Option<Self> {
        if signature.is_null() {
            return Some(Self::default());
        }
        let default = Self::default();
        let text = |key: &str, absent: String| match &signature.as_object()?.get(key) {
            None => Some(absent),
            Some(value) => value.as_str().map(str::to_owned),
        };
        Some(Self {
            on: true,
            header: signature["header"].as_str()?.to_owned(),
            prefix: text("prefix", String::new())?,
            encoding: text("encoding", default.encoding)?,
        })
    }

    /// Whether both check a request alike. The server writes a header's name in small letters.
    fn same(&self, other: &Self) -> bool {
        let how = || {
            let [header, other_header] = [self, other].map(|of| of.header.trim());
            header.eq_ignore_ascii_case(other_header)
                && self.prefix == other.prefix
                && self.encoding == other.encoding
        };
        self.on == other.on && (!self.on || how())
    }

    fn written(&self, stored: &Value) -> Value {
        if !self.on {
            return Value::Null;
        }
        let mut written = stored.as_object().cloned().unwrap_or_default();
        written.insert("header".into(), json!(self.header.trim()));
        written.insert("prefix".into(), json!(self.prefix));
        written.insert("encoding".into(), json!(self.encoding));
        Value::Object(written)
    }
}

/// Whether `path` is under one of a request's parts.
fn of_request(path: &str) -> bool {
    let root = path.split('.').next().unwrap_or_default();
    matches!(root, "body" | "headers" | "query")
}

/// `isWebhookDedupeTemplate`: at least one placeholder, each of which names a part of the request,
/// and no half of one.
pub fn is_template(text: &str) -> bool {
    let (mut rest, mut outside, mut found) = (text, String::new(), false);
    while let Some(start) = rest.find("{{") {
        let inside = &rest[start + 2..];
        let end = inside.find(['{', '}']).unwrap_or(inside.len());
        if let Some(after) = inside[end..].strip_prefix("}}") {
            let named = inside[..end].trim();
            let parts = || named.split('.').all(|part| !part.trim().is_empty());
            if named != "request" && !(of_request(named) && parts()) {
                return false;
            }
            found = true;
            outside.push_str(&rest[..start]);
            rest = after;
        } else {
            // The placeholder may begin at the next brace.
            outside.push_str(&rest[..=start]);
            rest = &rest[start + 1..];
        }
    }
    outside.push_str(rest);
    found && !outside.contains("{{") && !outside.contains("}}")
}
