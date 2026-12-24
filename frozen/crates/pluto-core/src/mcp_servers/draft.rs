//! The add and edit form of an MCP server (T3's `mcpServerForm.logic.ts`): its fields, what stops
//! a save, and the settings it writes.
//!
//! A save changes only what the user changed, over the settings as they are at that moment: what
//! this version does not know stays, and so does another client's change to another field. A typed
//! secret lives in the draft and the request alone, zeroed with the draft; nothing here prints it.

use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use super::{
    Transport, are_args_unread, are_variables_unread, is_name, is_unread, strings, transport_of,
    variables,
};
use crate::timeline::notices::web_url;

/// An environment variable or header being edited (`McpVariableDraft`).
#[derive(Clone)]
pub struct VariableDraft {
    /// Its row's identity while the form is open.
    pub id: usize,
    pub name: String,
    pub value: Zeroizing<String>,
    pub sensitive: bool,
    /// The name its secret was saved under; the server never sends the value.
    pub saved_as: Option<String>,
    /// Its value is something else than text, which this version cannot show.
    unread: bool,
    /// Its place in the settings the form was read from.
    origin: Option<usize>,
}

impl VariableDraft {
    /// `keepsSavedValue`: a saved secret that the user has not replaced.
    pub fn keeps_saved_value(&self) -> bool {
        self.saved_as.is_some() && self.value.is_empty()
    }

    /// A value that is not text and that the user has not replaced.
    pub fn keeps_unread_value(&self) -> bool {
        self.unread && self.value.is_empty()
    }
}

/// `McpOAuthDraft`.
#[derive(Clone, Default, PartialEq)]
pub struct OAuthDraft {
    /// The user registered a client. Without one the server registers its own.
    pub manual: bool,
    pub client_id: String,
    /// As typed; empty keeps the saved one.
    pub client_secret: Zeroizing<String>,
    pub secret_saved: bool,
    pub issuer: String,
    pub token_endpoint: String,
}

/// `McpServerDraft`.
#[derive(Clone)]
pub struct Draft {
    pub name: String,
    /// An address rather than a command.
    pub http: bool,
    pub command: String,
    /// One argument per line, so that one can hold spaces.
    pub args: String,
    /// Some argument is not text: they stay as they are.
    pub args_unread: bool,
    pub url: String,
    pub variables: Vec<VariableDraft>,
    /// The variables are no list: they stay as they are, and none is added.
    pub variables_unread: bool,
    pub oauth: OAuthDraft,
    next_id: usize,
}

/// What a name, value or repetition of a variable has wrong.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VariableFault {
    Name,
    Duplicate,
    Value,
}

/// `McpServerDraftProblem`: the first thing that stops a save.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    NameInvalid,
    NameTaken,
    CommandMissing,
    UrlMissing,
    UrlInvalid,
    ClientIdMissing,
    IssuerInvalid,
    TokenEndpointInvalid,
    Variable(usize, VariableFault),
}

impl Draft {
    /// `draftOf`: the form of a server's settings, or an empty one of none.
    pub fn new(name: &str, entry: &Value) -> Self {
        let transport = &entry["transport"];
        let kind = transport_of(transport);
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let of_kind = |wanted: Transport, key: &str| {
            if kind == wanted {
                text(&transport[key])
            } else {
                String::new()
            }
        };
        let read = variables(transport).iter().enumerate();
        let read = read.filter_map(|(at, variable)| {
            let name = variable["name"].as_str()?.to_owned();
            Some(VariableDraft {
                id: at,
                saved_as: (variable["valueRedacted"] == true).then(|| name.clone()),
                name,
                value: Zeroizing::new(text(&variable["value"])),
                sensitive: variable["sensitive"] == true,
                unread: is_unread(&variable["value"]),
                origin: Some(at),
            })
        });
        let oauth = &transport["oauth"];
        let secret = &oauth["clientSecret"];
        let secret_saved = secret["valueRedacted"] == true || is_unread(&secret["value"]);
        Self {
            name: name.to_owned(),
            http: kind == Transport::Http,
            command: of_kind(Transport::Stdio, "command"),
            args: strings(&transport["args"]).join("\n"),
            args_unread: are_args_unread(transport),
            url: of_kind(Transport::Http, "url"),
            variables: read.collect(),
            variables_unread: are_variables_unread(transport),
            oauth: OAuthDraft {
                manual: oauth.is_object(),
                client_id: text(&oauth["clientId"]),
                client_secret: Zeroizing::new(if secret_saved {
                    String::new()
                } else {
                    text(&secret["value"])
                }),
                secret_saved,
                issuer: text(&oauth["issuer"]),
                token_endpoint: text(&oauth["tokenEndpoint"]),
            },
            next_id: variables(transport).len(),
        }
    }

    /// `newVariableDraft`: a row to fill, a secret unless the user says otherwise.
    pub fn add_variable(&mut self) {
        self.variables.push(VariableDraft {
            id: self.next_id,
            name: String::new(),
            value: Zeroizing::default(),
            sensitive: true,
            saved_as: None,
            unread: false,
            origin: None,
        });
        self.next_id += 1;
    }

    /// `draftProblem`: `taken` tells the names of the other servers.
    pub fn problem(&self, taken: impl Fn(&str) -> bool) -> Option<Problem> {
        let name = self.name.trim();
        if !is_name(name) {
            return Some(Problem::NameInvalid);
        }
        if taken(name) {
            return Some(Problem::NameTaken);
        }
        if self.http {
            let url = self.url.trim();
            if url.is_empty() {
                return Some(Problem::UrlMissing);
            }
            if !is_address(url) {
                return Some(Problem::UrlInvalid);
            }
            if self.oauth.manual {
                if self.oauth.client_id.trim().is_empty() {
                    return Some(Problem::ClientIdMissing);
                }
                let invalid = |url: &str| !url.trim().is_empty() && web_url(url.trim()).is_none();
                if invalid(&self.oauth.issuer) {
                    return Some(Problem::IssuerInvalid);
                }
                if invalid(&self.oauth.token_endpoint) {
                    return Some(Problem::TokenEndpointInvalid);
                }
            }
        } else if self.command.trim().is_empty() {
            return Some(Problem::CommandMissing);
        }
        let mut seen = Vec::new();
        for variable in &self.variables {
            let fault = |fault| Some(Problem::Variable(variable.id, fault));
            let name = variable.name.trim();
            if name.is_empty() || name.contains(|c: char| c.is_whitespace() || "=:".contains(c)) {
                return fault(VariableFault::Name);
            }
            let key = same_name_key(self.http, name);
            if seen.contains(&key) {
                return fault(VariableFault::Duplicate);
            }
            seen.push(key);
            let kept = variable.keeps_saved_value() || variable.keeps_unread_value();
            if variable.value.is_empty() && variable.sensitive && !kept {
                return fault(VariableFault::Value);
            }
        }
        None
    }

    /// `message` without the secrets typed here: a refused save may quote what it refuses.
    pub fn without_secrets(&self, message: &str) -> String {
        let values = self.variables.iter().filter(|variable| variable.sensitive);
        let values = values.map(|variable| &variable.value);
        let mut shown: Vec<Zeroizing<String>> = Vec::new();
        for secret in values.chain([&self.oauth.client_secret]) {
            // As typed, as the server trims it, and as JSON writes both.
            for text in [secret.as_str(), secret.trim()] {
                if !text.trim().is_empty() {
                    let quoted = Zeroizing::new(Value::from(text).to_string());
                    shown.push(Zeroizing::new(quoted[1..quoted.len() - 1].to_owned()));
                    shown.push(Zeroizing::new(text.to_owned()));
                }
            }
        }
        // The longest first: a shorter one that begins it would leave its end to read.
        shown.sort_by_key(|text| std::cmp::Reverse(text.len()));
        let hide = |message: String, text: &Zeroizing<String>| {
            message.replace(text.as_str(), "\u{2022}\u{2022}\u{2022}")
        };
        shown.iter().fold(message.to_owned(), hide)
    }
}

/// `isHttpUrl`: whether `url` is an http(s) address once the server has filled its `${NAME}`
/// references in. One that leads can hold the scheme.
fn is_address(url: &str) -> bool {
    if reference(url).is_some() {
        return true;
    }
    let mut filled = String::new();
    let mut at = 0;
    while let Some(next) = url[at..].chars().next() {
        if let Some(length) = reference(&url[at..]) {
            // A port needs digits, but a last host label of digits (`mcp.0`) reads as a bad IPv4.
            let port = url[..at].trim_end_matches(|c: char| c.is_ascii_digit());
            filled.push(if port.ends_with(':') { '0' } else { 'x' });
            at += length;
        } else {
            filled.push(next);
            at += next.len_utf8();
        }
    }
    web_url(&filled).is_some()
}

/// The length of the `${NAME}`, `${NAME:-default}` or `${env:NAME}` that `text` begins with.
fn reference(text: &str) -> Option<usize> {
    let inside = text.strip_prefix("${")?;
    let inside = &inside[..inside.find('}')?];
    let names_one = |text: &str| {
        let name = text.split_once(":-").map_or(text, |(name, _)| name);
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let valid = names_one(inside) || inside.strip_prefix("env:").is_some_and(names_one);
    valid.then_some("${".len() + inside.len() + "}".len())
}

/// `configOf`: the settings to save for `draft`, which was read from `opened`, over `latest`, what
/// the settings hold now. Both are nothing for a new server.
pub fn config_of(draft: &Draft, opened: &Value, latest: &Value) -> Value {
    let was = Draft::new(&draft.name, opened);
    let mut config = latest.as_object().cloned().unwrap_or_default();
    config.entry("enabled").or_insert(true.into());
    let mut transport = match config.remove("transport") {
        Some(Value::Object(transport)) => transport,
        _ => Map::new(),
    };
    let kind = if draft.http { "http" } else { "stdio" };
    transport.insert("type".into(), kind.into());
    let list = if draft.http {
        set_text(&mut transport, "url", &draft.url, &was.url);
        if draft.oauth.manual {
            let latest = transport.remove("oauth");
            if let Some(oauth) = oauth_of(&draft.oauth, &was.oauth, latest) {
                transport.insert("oauth".into(), oauth);
            }
        } else if was.oauth.manual {
            transport.remove("oauth");
        }
        "headers"
    } else {
        set_text(&mut transport, "command", &draft.command, &was.command);
        // Lines cannot hold an empty argument or a line break, so untouched ones stay as saved.
        if draft.args != was.args || !transport.contains_key("args") {
            let args = draft.args.split('\n').filter(|arg| !arg.trim().is_empty());
            transport.insert("args".into(), args.collect::<Vec<_>>().into());
        }
        "env"
    };
    let latest = transport.get(list);
    if latest.is_none_or(|latest| latest.is_null() || latest.is_array()) {
        let variables = variables_of(draft, &was, opened, latest);
        transport.insert(list.into(), variables.into());
    }
    config.insert("transport".into(), transport.into());
    Value::Object(config)
}

fn set_text(object: &mut Map<String, Value>, key: &str, text: &str, was: &str) {
    if text != was {
        object.insert(key.into(), text.trim().into());
    }
}

/// `oauthOf`: the client the user registered, over the one of the settings.
fn oauth_of(draft: &OAuthDraft, was: &OAuthDraft, latest: Option<Value>) -> Option<Value> {
    let nothing = OAuthDraft::default();
    let (mut oauth, was) = match latest {
        Some(Value::Object(latest)) if was.manual => (latest, was),
        // Another client removed it, and the user left it as it was.
        _ if draft == was => return None,
        // Written whole: a part of one client is of no use, nor with a part of another.
        _ => (Map::new(), &nothing),
    };
    set_text(&mut oauth, "clientId", &draft.client_id, &was.client_id);
    for (key, text, was) in [
        ("issuer", &draft.issuer, &was.issuer),
        ("tokenEndpoint", &draft.token_endpoint, &was.token_endpoint),
    ] {
        set_text(&mut oauth, key, text, was);
        // Without one, the server's own.
        if oauth.get(key).is_some_and(|url| url == "") {
            oauth.remove(key);
        }
    }
    if *draft.client_secret != *was.client_secret {
        if draft.client_secret.is_empty() {
            oauth.remove("clientSecret");
        } else {
            let secret = json!({"value": *draft.client_secret, "sensitive": true});
            oauth.insert("clientSecret".into(), secret);
        }
    }
    Some(Value::Object(oauth))
}

/// The variables to save: those of `latest`, with what the user removed, changed and added.
fn variables_of(draft: &Draft, was: &Draft, opened: &Value, latest: Option<&Value>) -> Vec<Value> {
    let opened = variables(&opened["transport"]);
    let latest = latest.and_then(Value::as_array);
    let latest = latest.map_or(&[][..], Vec::as_slice);
    // Which of `latest` an entry that was opened is: the one of the same name, and of the same
    // rank among those that share it.
    let place = |origin: usize| {
        let name = &opened[origin]["name"];
        let same = |list: &[Value]| {
            let places = list.iter().enumerate();
            let same = places.filter(|(_, variable)| variable["name"] == *name);
            same.map(|(at, _)| at).collect::<Vec<_>>()
        };
        let rank = same(opened).iter().position(|at| *at == origin)?;
        same(latest).get(rank).copied()
    };
    let mut saved: Vec<Option<Value>> = latest.iter().cloned().map(Some).collect();
    for before in &was.variables {
        let kept = draft.variables.iter().any(|v| v.origin == before.origin);
        if let Some(removed) = before.origin.and_then(place).filter(|_| !kept) {
            saved[removed] = None;
        }
    }
    // Those that another client added.
    let known: Vec<usize> = (0..opened.len()).filter_map(place).collect();
    let theirs = |name: &str| {
        let name = same_name_key(draft.http, name);
        let key = |variable: &Value| {
            let name = variable["name"].as_str();
            name.map(|name| same_name_key(draft.http, name))
        };
        let mut others = (0..latest.len()).filter(|at| !known.contains(at));
        others.find(|at| key(&latest[*at]).as_ref() == Some(&name))
    };
    for variable in &draft.variables {
        let mut before = was.variables.iter();
        let before = before.find(|before| before.origin == variable.origin);
        if before.is_some_and(|before| unchanged(variable, before)) {
            continue;
        }
        let own = variable.origin.and_then(place);
        if own.is_none() && variable.keeps_saved_value() {
            // Another client removed it, and its secret with it: only a value brings it back.
            continue;
        }
        // Two of one name would leave it to the agent which of them it reads.
        let theirs = theirs(&variable.name);
        let raw = own.or(theirs).and_then(|at| saved[at].take());
        let raw = raw.or_else(|| Some(opened[variable.origin?].clone()));
        let written = Some(variable_of(&draft.name, variable, raw.unwrap_or_default()));
        if let Some(theirs) = theirs {
            saved[theirs] = None;
        }
        match own.or(theirs) {
            Some(at) => saved[at] = written,
            None => saved.push(written),
        }
    }
    saved.into_iter().flatten().collect()
}

/// What two variables of the same name have in common: headers have no case.
fn same_name_key(http: bool, name: &str) -> String {
    let name = name.trim();
    if http {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

fn unchanged(after: &VariableDraft, before: &VariableDraft) -> bool {
    after.name == before.name
        && after.sensitive == before.sensitive
        && *after.value == *before.value
}

/// `variableOf`: a changed variable, over its settings.
fn variable_of(server: &str, draft: &VariableDraft, raw: Value) -> Value {
    let name = draft.name.trim();
    let mut variable = raw.as_object().cloned().unwrap_or_default();
    variable.remove("valueRedacted");
    variable.remove("storedAs");
    variable.insert("name".into(), name.into());
    if !draft.keeps_unread_value() {
        variable.insert("value".into(), draft.value.as_str().into());
    }
    let kept = draft
        .saved_as
        .as_ref()
        .filter(|_| draft.keeps_saved_value());
    variable.insert(
        "sensitive".into(),
        (draft.sensitive || kept.is_some()).into(),
    );
    if let Some(saved_as) = kept {
        variable.insert("valueRedacted".into(), true.into());
        // Where its secret was saved, so that the save moves it.
        if saved_as != name {
            let stored = json!({"server": server.trim(), "variable": saved_as});
            variable.insert("storedAs".into(), stored);
        }
    }
    Value::Object(variable)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Value = Value::Null;

    fn open(name: &str) -> impl Fn(&str) -> bool {
        move |other| other == name
    }

    fn command(name: &str, command: &str) -> Draft {
        let mut draft = Draft::new(name, &NONE);
        draft.command = command.into();
        draft
    }

    fn address(name: &str, url: &str) -> Draft {
        let mut draft = Draft::new(name, &NONE);
        draft.http = true;
        draft.url = url.into();
        draft
    }

    fn add(draft: &mut Draft, name: &str, value: &str, sensitive: bool) {
        draft.add_variable();
        let added = draft.variables.last_mut().expect("the row just added");
        added.name = name.into();
        added.value = Zeroizing::new(value.into());
        added.sensitive = sensitive;
    }

    fn saved() -> Value {
        json!({"enabled": false, "transport": {"type": "http", "url": "https://a.example/mcp",
            "headers": [
                {"name": "Authorization", "value": "", "sensitive": true, "valueRedacted": true},
                {"name": "X-Team", "value": "core", "sensitive": false}],
            "oauth": {"clientId": "id", "issuer": "https://issuer.example",
                "clientSecret": {"value": "", "sensitive": true, "valueRedacted": true}}}})
    }

    #[test]
    fn problems_come_in_the_order_of_the_form() {
        let none = |_: &str| false;
        assert_eq!(command("", "x").problem(none), Some(Problem::NameInvalid));
        assert_eq!(command("A", "x").problem(none), Some(Problem::NameInvalid));
        let taken = command("a", "").problem(open("a"));
        assert_eq!(taken, Some(Problem::NameTaken));
        let missing = Some(Problem::CommandMissing);
        assert_eq!(command("a", "  ").problem(none), missing);
        assert_eq!(command(" a ", "x").problem(none), None);
        let missing = Some(Problem::UrlMissing);
        assert_eq!(address("a", " ").problem(none), missing);
        let invalid = Some(Problem::UrlInvalid);
        assert_eq!(address("a", "ftp://x").problem(none), invalid);
        assert_eq!(address("a", "a.example/mcp").problem(none), invalid);

        let mut oauth = address("a", "https://x");
        oauth.oauth.manual = true;
        assert_eq!(oauth.problem(none), Some(Problem::ClientIdMissing));
        oauth.oauth.client_id = "id".into();
        assert_eq!(oauth.problem(none), None);
        oauth.oauth.token_endpoint = "x".into();
        assert_eq!(oauth.problem(none), Some(Problem::TokenEndpointInvalid));
        oauth.oauth.issuer = "javascript:1".into();
        assert_eq!(oauth.problem(none), Some(Problem::IssuerInvalid));
        // A client that is no longer registered by hand has nothing to check.
        oauth.oauth.manual = false;
        assert_eq!(oauth.problem(none), None);
    }

    #[test]
    fn variables_need_a_name_and_a_secret_its_value() {
        let none = |_: &str| false;
        let problem = |name: &str, value: &str, sensitive: bool| {
            let mut draft = command("a", "x");
            add(&mut draft, name, value, sensitive);
            draft.problem(none)
        };
        let fault = |fault| Some(Problem::Variable(0, fault));
        for name in ["", " ", "A B", "A=B", "A:B"] {
            assert_eq!(
                problem(name, "v", true),
                fault(VariableFault::Name),
                "{name}"
            );
        }
        assert_eq!(problem("A", "", true), fault(VariableFault::Value));
        assert_eq!(problem("A", "", false), None);
        assert_eq!(problem(" A ", "v", true), None);

        let mut twice = command("a", "x");
        add(&mut twice, "A", "1", true);
        add(&mut twice, "a", "2", true);
        assert_eq!(twice.problem(none), None);
        twice.http = true;
        twice.url = "https://x".into();
        let duplicate = Some(Problem::Variable(1, VariableFault::Duplicate));
        assert_eq!(twice.problem(none), duplicate);

        // A saved secret needs no value; one that the import left empty does.
        assert_eq!(Draft::new("a", &saved()).problem(none), None);
        let import = json!({"transport": {"type": "stdio", "command": "x",
            "env": [{"name": "KEY", "value": "", "sensitive": true}]}});
        let import = Draft::new("a", &import).problem(none);
        assert_eq!(import, fault(VariableFault::Value));
    }

    /// The addresses of T3's `mcpServerForm.logic.test.ts`, and the edges of its pattern.
    #[test]
    fn an_address_may_hold_references() {
        for url in [
            "http://localhost:3000/mcp",
            "HTTPS://A.example",
            "${MCP_URL:-https://tracker.example/mcp}",
            "https://mcp.${MCP_DOMAIN}:${MCP_PORT}/mcp",
            "https://mcp.1${MCP_DOMAIN}:8${MCP_PORT}/mcp",
            "${BASE_URL}/mcp",
            "${env:BASE}",
            "${env:-https://a.example}",
            "https://${HOST}/mcp",
            "https://${HOST:-mcp.example}/mcp",
            "https://mcp.${env:DOMAIN}",
            "http://localhost:${PORT}/mcp",
            "http://localhost:80${PORT:-80}/mcp",
        ] {
            assert!(is_address(url), "{url}");
        }
        for url in [
            "",
            "x",
            "https://",
            "ftp://${HOST}",
            "tracker.example/mcp?token=${MCP_TOKEN}",
            "javascript:${CODE}",
            "$BASE/mcp",
            "${}/mcp",
            "${1A}/mcp",
            "${BASE",
            "${A-B}/mcp",
            "http://a b/${X}",
        ] {
            assert!(!is_address(url), "{url}");
        }
    }

    #[test]
    fn a_new_server_writes_what_t3_writes() {
        let mut draft = command(" files ", " npx ");
        draft.args = "-y\n\n a b \n--flag".into();
        add(&mut draft, " API_KEY ", "s3cret", true);
        add(&mut draft, "MODE", "${MODE}", false);
        assert_eq!(
            config_of(&draft, &NONE, &NONE),
            json!({"enabled": true, "transport": {"type": "stdio", "command": "npx",
                "args": ["-y", " a b ", "--flag"], "env": [
                    {"name": "API_KEY", "value": "s3cret", "sensitive": true},
                    {"name": "MODE", "value": "${MODE}", "sensitive": false}]}})
        );
        let plain = config_of(&command("a", "x"), &NONE, &NONE);
        let transport = json!({"type": "stdio", "command": "x", "args": [], "env": []});
        assert_eq!(plain, json!({"enabled": true, "transport": transport}));

        let mut draft = address("web", " https://a.example/mcp ");
        let transport = json!({"type": "http", "url": "https://a.example/mcp", "headers": []});
        let config = config_of(&draft, &NONE, &NONE);
        assert_eq!(config, json!({"enabled": true, "transport": transport}));
        draft.oauth.manual = true;
        draft.oauth.client_id = " id ".into();
        draft.oauth.issuer = " https://i ".into();
        draft.oauth.client_secret = Zeroizing::new("cs".into());
        let oauth = json!({"clientId": "id", "issuer": "https://i",
            "clientSecret": {"value": "cs", "sensitive": true}});
        assert_eq!(config_of(&draft, &NONE, &NONE)["transport"]["oauth"], oauth);
    }

    #[test]
    fn an_untouched_form_writes_back_what_it_read() {
        let odd = json!({"enabled": true, "later": 1, "transport": {"type": "stdio",
            "command": " x ", "args": ["", "a\nb"], "cwd": "/a",
            "env": [{"name": "A", "value": "1", "kind": 2}, 7, {"value": "nameless"}]}});
        for entry in [saved(), odd] {
            let draft = Draft::new("a", &entry);
            assert_eq!(config_of(&draft, &entry, &entry), entry);
        }
    }

    #[test]
    fn a_saved_secret_is_kept_moved_or_replaced() {
        let entry = saved();
        let headers =
            |draft: &Draft| config_of(draft, &entry, &entry)["transport"]["headers"].take();
        let mut draft = Draft::new("a", &entry);
        assert!(draft.variables[0].keeps_saved_value());
        assert!(draft.variables[0].value.is_empty());
        draft.variables[0].name = "X-Key".into();
        assert_eq!(
            headers(&draft)[0],
            json!({"name": "X-Key", "value": "", "sensitive": true, "valueRedacted": true,
                "storedAs": {"server": "a", "variable": "Authorization"}})
        );
        draft.variables[0].value = Zeroizing::new("new".into());
        let replaced = json!({"name": "X-Key", "value": "new", "sensitive": true});
        assert_eq!(headers(&draft)[0], replaced);
        draft.variables.remove(0);
        let left = json!([{"name": "X-Team", "value": "core", "sensitive": false}]);
        assert_eq!(headers(&draft), left);

        // The client's: kept, replaced, then gone with the client.
        let oauth = |draft: &Draft| config_of(draft, &entry, &entry)["transport"]["oauth"].take();
        let mut draft = Draft::new("a", &entry);
        draft.oauth.issuer = String::new();
        let kept = json!({"clientId": "id",
            "clientSecret": {"value": "", "sensitive": true, "valueRedacted": true}});
        assert_eq!(oauth(&draft), kept);
        draft.oauth.client_secret = Zeroizing::new("cs".into());
        let typed = json!({"value": "cs", "sensitive": true});
        assert_eq!(oauth(&draft)["clientSecret"], typed);
        draft.oauth.manual = false;
        let config = config_of(&draft, &entry, &entry);
        assert_eq!(config["transport"].get("oauth"), None);
    }

    /// Another client changed the server while the form was open.
    #[test]
    fn a_save_keeps_what_another_client_changed() {
        let opened = saved();
        let mut latest = opened.clone();
        latest["enabled"] = true.into();
        latest["transport"]["url"] = "https://b.example/mcp".into();
        latest["transport"]["headers"] = json!([
            {"name": "New", "value": "n", "sensitive": false},
            {"name": "Authorization", "value": "", "sensitive": true, "valueRedacted": true}]);
        let mut draft = Draft::new("a", &opened);
        draft.variables[0].value = Zeroizing::new("mine".into());
        add(&mut draft, "X-Mine", "m", false);
        let config = config_of(&draft, &opened, &latest);
        assert_eq!(config["enabled"], true);
        assert_eq!(config["transport"]["url"], "https://b.example/mcp");
        let expected = json!([
            {"name": "New", "value": "n", "sensitive": false},
            {"name": "Authorization", "value": "mine", "sensitive": true},
            {"name": "X-Mine", "value": "m", "sensitive": false}]);
        assert_eq!(config["transport"]["headers"], expected);

        // It removed the secret that the user renames, and the variable the user changes.
        latest["transport"]["headers"] = json!([]);
        let mut draft = Draft::new("a", &opened);
        draft.variables[0].name = "X-Key".into();
        draft.variables[1].value = Zeroizing::new("other".into());
        let headers = config_of(&draft, &opened, &latest)["transport"]["headers"].take();
        let team = json!([{"name": "X-Team", "value": "other", "sensitive": false}]);
        assert_eq!(headers, team);
    }

    #[test]
    fn a_client_that_another_removed_is_written_whole_or_not_at_all() {
        let opened = saved();
        let mut latest = opened.clone();
        let transport = latest["transport"].as_object_mut();
        transport.expect("the transport").remove("oauth");
        let oauth = |draft: &Draft| {
            let config = config_of(draft, &opened, &latest);
            config["transport"].get("oauth").cloned()
        };
        // The user changed something else: it stays removed.
        let mut draft = Draft::new("a", &opened);
        draft.variables[1].value = Zeroizing::new("blue".into());
        assert_eq!(oauth(&draft), None);
        // The user changed it: it comes back, without the secret that went with it.
        draft.oauth.token_endpoint = "https://issuer.example/token".into();
        let whole = json!({"clientId": "id", "issuer": "https://issuer.example",
            "tokenEndpoint": "https://issuer.example/token"});
        assert_eq!(oauth(&draft), Some(whole));

        // Two clients registered one each: the user's is not mixed with the other's.
        let mut draft = Draft::new("a", &latest);
        draft.oauth.manual = true;
        draft.oauth.client_id = "mine".into();
        let config = config_of(&draft, &latest, &opened);
        assert_eq!(config["transport"]["oauth"], json!({"clientId": "mine"}));
    }

    #[test]
    fn a_variable_that_two_clients_add_is_written_once() {
        let of = |kind: &str, list: Value| {
            let mut entry = json!({"enabled": true, "transport": {"type": kind}});
            let key = if kind == "http" { "headers" } else { "env" };
            entry["transport"][key] = list;
            entry
        };
        let saved = |name: &str| {
            json!({"name": name, "value": "", "sensitive": true,
                "valueRedacted": true, "later": 1})
        };
        let mine = |name: &str| json!({"name": name, "value": "mine", "sensitive": true});
        let opened = of("stdio", json!([mine("KEY")]));
        let latest = of("stdio", json!([mine("KEY"), saved("TOKEN")]));
        let env = |draft: &Draft| config_of(draft, &opened, &latest)["transport"]["env"].take();
        // Added by both: the value typed here wins, over what the other one's holds.
        let mut draft = Draft::new("a", &opened);
        add(&mut draft, "TOKEN", "mine", true);
        let mut added = mine("TOKEN");
        added["later"] = 1.into();
        assert_eq!(env(&draft), json!([mine("KEY"), added]));
        // Renamed here to what the other one added.
        let mut draft = Draft::new("a", &opened);
        draft.variables[0].name = "TOKEN".into();
        assert_eq!(env(&draft), json!([mine("TOKEN")]));

        // Two headers whose names differ by their case are the same; two variables are not.
        let mut draft = Draft::new("a", &of("http", json!([])));
        add(&mut draft, "x-key", "mine", true);
        let config = config_of(
            &draft,
            &of("http", json!([])),
            &of("http", json!([saved("X-Key")])),
        );
        let mut added = mine("x-key");
        added["later"] = 1.into();
        assert_eq!(config["transport"]["headers"], json!([added]));
        let mut draft = Draft::new("a", &of("stdio", json!([])));
        add(&mut draft, "key", "mine", true);
        let config = config_of(&draft, &of("stdio", json!([])), &latest);
        let env = json!([mine("KEY"), saved("TOKEN"), mine("key")]);
        assert_eq!(config["transport"]["env"], env);
    }

    /// Such as the `{source, reference}` that an agent's own variables may hold.
    #[test]
    fn a_value_that_is_not_text_stays_until_it_is_replaced() {
        let reference = json!({"source": "op", "reference": "a/b"});
        for sensitive in [true, false] {
            let variable = json!({"name": "TOKEN", "value": reference, "sensitive": sensitive});
            let entry = json!({"enabled": true, "transport": {"type": "stdio", "command": "x",
                "args": [], "env": [variable]}});
            assert_eq!(super::super::unknown_fields(&entry), ["value of TOKEN"]);
            let env = |draft: &Draft| config_of(draft, &entry, &entry)["transport"]["env"].take();
            // It stops no change, and a rename leaves it.
            let mut draft = Draft::new("a", &entry);
            draft.command = "y".into();
            assert_eq!(draft.problem(|_| false), None);
            assert_eq!(env(&draft), json!([variable]));
            draft.variables[0].name = "KEY".into();
            assert_eq!(draft.problem(|_| false), None);
            let renamed = json!([{"name": "KEY", "value": reference, "sensitive": sensitive}]);
            assert_eq!(env(&draft), renamed);
            // Even if another client removed it meanwhile.
            let mut latest = entry.clone();
            latest["transport"]["env"] = json!([]);
            let config = config_of(&draft, &entry, &latest);
            assert_eq!(config["transport"]["env"], renamed);
            draft.variables[0].value = Zeroizing::new("typed".into());
            let typed = json!([{"name": "KEY", "value": "typed", "sensitive": sensitive}]);
            assert_eq!(env(&draft), typed);
        }

        // Lists of another shape are kept whole.
        let odd = json!({"enabled": true, "transport": {"type": "stdio", "command": "x",
            "args": ["a", {"from": "b"}], "env": {"A": "1"}}});
        let mut draft = Draft::new("a", &odd);
        assert!(draft.args_unread && draft.variables_unread);
        draft.command = "y".into();
        let mut wanted = odd.clone();
        wanted["transport"]["command"] = "y".into();
        assert_eq!(config_of(&draft, &odd, &odd), wanted);

        // The secret of a client is one too.
        let mut entry = saved();
        let secret = json!({"value": reference, "sensitive": true});
        entry["transport"]["oauth"]["clientSecret"] = secret.clone();
        assert_eq!(
            super::super::unknown_fields(&entry),
            ["value of clientSecret"]
        );
        let mut draft = Draft::new("a", &entry);
        assert!(draft.oauth.secret_saved);
        draft.oauth.client_id = "other".into();
        let oauth = config_of(&draft, &entry, &entry)["transport"]["oauth"].take();
        assert_eq!(oauth["clientSecret"], secret);
    }

    #[test]
    fn entries_of_the_same_name_keep_their_places() {
        let entry = json!({"transport": {"type": "stdio", "command": "x", "env": [
            {"name": "A", "value": "1"}, {"name": "A", "value": "2", "kind": 1}]}});
        let mut draft = Draft::new("a", &entry);
        let duplicate = Some(Problem::Variable(1, VariableFault::Duplicate));
        assert_eq!(draft.problem(|_| false), duplicate);
        draft.variables[1].name = "B".into();
        let env = config_of(&draft, &entry, &entry)["transport"]["env"].take();
        let renamed = json!([{"name": "A", "value": "1"},
            {"name": "B", "value": "2", "sensitive": false, "kind": 1}]);
        assert_eq!(env, renamed);
        draft.variables.remove(0);
        let env = config_of(&draft, &entry, &entry)["transport"]["env"].take();
        assert_eq!(env.as_array().map(Vec::len), Some(1));
        assert_eq!(env[0]["name"], "B");
    }

    #[test]
    fn no_message_shows_a_typed_secret() {
        let mut draft = address("a", "https://x");
        add(&mut draft, "A", "hush\"1", true);
        add(&mut draft, "B", "plain", false);
        draft.oauth.client_secret = Zeroizing::new("client".into());
        let said = r#"Expected x, got {"value":"hush\"1"} for client, hush"1 and plain"#;
        let dots = "\u{2022}\u{2022}\u{2022}";
        assert_eq!(
            draft.without_secrets(said),
            format!(r#"Expected x, got {{"value":"{dots}"}} for {dots}, {dots} and plain"#)
        );
        assert_eq!(address("a", "u").without_secrets("Refused"), "Refused");

        // One that begins another leaves none of it, in whatever order they were typed.
        let mut draft = address("a", "https://x");
        add(&mut draft, "A", "hunter", true);
        add(&mut draft, "B", "hunter-two-secret", true);
        assert_eq!(
            draft.without_secrets("no hunter-two-secret, no hunter"),
            format!("no {dots}, no {dots}")
        );
        // The server trims what it quotes, and JSON escapes it.
        let mut draft = address("a", "https://x");
        add(&mut draft, "A", " Bearer \"s3cret\" ", true);
        add(&mut draft, "B", "  ", true);
        assert_eq!(
            draft.without_secrets(r#"'Bearer "s3cret"',  "Bearer \"s3cret\"""#),
            format!(r#"'{dots}',  "{dots}""#)
        );
    }

    #[test]
    fn a_malformed_server_opens_as_an_empty_form() {
        for entry in [
            NONE,
            json!(3),
            json!({"transport": "npx"}),
            json!({"transport": {"type": "stdio", "command": 1, "args": {}, "env": "x"}}),
            json!({"transport": {"type": "http", "headers": [null, {"name": 1}], "oauth": 1}}),
        ] {
            let draft = Draft::new("a", &entry);
            assert!(draft.command.is_empty() && draft.url.is_empty(), "{entry}");
            assert!(draft.variables.is_empty() && !draft.oauth.manual, "{entry}");
        }
    }
}
