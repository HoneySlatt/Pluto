//! What sets an agent up on its server: the installation of its program
//! (`ProviderInstallState`, `vendorCliInstall.ts`), the terminal of a sign-in, the agents of the
//! ACP registry and the ChatGPT accounts that Codex keeps itself, as the server tells them.
//!
//! Names and sentences are read as they are to be shown: `undrawn` names what would not show in
//! them. What the server knows a thing by stays as it is.
use serde_json::Value;

use crate::timeline::notices::web_url;
use crate::undrawn::named;
use crate::version::server_behind;

/// How far an installation went (`ProviderInstallPhase`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Downloading,
    Extracting,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
    /// One of a later server.
    Other(String),
}

impl Phase {
    fn of(name: &str) -> Self {
        match name {
            "idle" => Self::Idle,
            "downloading" => Self::Downloading,
            "extracting" => Self::Extracting,
            "verifying" => Self::Verifying,
            "succeeded" => Self::Succeeded,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            other => Self::Other(other.to_owned()),
        }
    }

    /// An installation runs; one in a phase this client does not know is not known to be over.
    pub fn is_active(&self) -> bool {
        !matches!(
            self,
            Self::Idle | Self::Succeeded | Self::Failed | Self::Cancelled
        )
    }
}

/// What the server says of the program of a provider it can install (`ProviderInstallState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installation {
    pub operation: Option<String>,
    pub phase: Phase,
    pub downloaded: u64,
    /// The size of the download, once known.
    pub total: Option<u64>,
    /// The version it would install, or installs.
    pub version: Option<String>,
    pub installed: Option<String>,
    /// The program is one that was on the machine already.
    pub local: bool,
    /// The server downloaded the program itself, and can remove it.
    pub can_remove: bool,
    pub message: Option<String>,
}

impl Installation {
    /// None when `state` does not say how far it went.
    pub fn read(state: &Value) -> Option<Self> {
        let phase = Phase::of(state["phase"].as_str()?);
        Some(Self {
            operation: words(&state["operationId"]),
            phase,
            downloaded: state["downloadedBytes"].as_u64().unwrap_or(0),
            total: state["totalBytes"].as_u64().filter(|total| *total > 0),
            version: shown(&state["version"]),
            installed: shown(&state["installedVersion"]),
            local: state["source"] == "local",
            can_remove: state["canRemove"] == true,
            message: shown(&state["message"]),
        })
    }
}

fn words(value: &Value) -> Option<String> {
    let words = value.as_str()?.trim();
    (!words.is_empty()).then(|| words.to_owned())
}

/// `words` that are shown: they may be a stranger's.
fn shown(value: &Value) -> Option<String> {
    words(value).map(|words| named(&words))
}

/// Where the server takes a program from: said before it is asked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The script of the program's maker, run by this command.
    Script {
        command: &'static str,
        /// Where the server downloads the program from when the script fails.
        fallback: Option<&'static str>,
    },
    /// An archive that the server downloads from this site and unpacks for itself.
    Download(&'static str),
}

const CODEX_RELEASES: &str = "github.com/openai/codex";
const ANTIGRAVITY_RELEASES: &str = "storage.googleapis.com/antigravity-public";
/// Where the servers before `ANTIGRAVITY_MOVED` took Antigravity from.
const ANTIGRAVITY_BEFORE: &str = "dl.google.com";
/// The first release that takes it from `ANTIGRAVITY_RELEASES`.
const ANTIGRAVITY_MOVED: &str = "0.1.10";
/// The first release that runs the makers' scripts. No capability tells it.
const RUNS_SCRIPTS: &str = "0.1.15";

/// The makers' scripts, for a POSIX shell and for PowerShell (`VENDOR_CLI_INSTALL_COMMANDS`): the
/// server does not say which command it runs.
const SCRIPTS: [(&str, &str, &str); 3] = [
    (
        "claudeAgent",
        "curl -fsSL https://claude.ai/install.sh | bash",
        "irm https://claude.ai/install.ps1 | iex",
    ),
    (
        "codex",
        "curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh",
        "$env:CODEX_NON_INTERACTIVE='1'; irm https://chatgpt.com/codex/install.ps1 | iex",
    ),
    (
        "antigravity",
        "curl -fsSL https://antigravity.google/cli/install.sh | bash",
        "irm https://antigravity.google/cli/install.ps1 | iex",
    ),
];

impl Source {
    /// Where the server of `config` takes the program of `driver` from, none when this client does
    /// not know. `managed`: a Codex whose accounts the server keeps. `present`: the server already
    /// has a program, or what is left of one that it downloaded: it runs no script then.
    pub fn of(driver: &str, managed: bool, present: bool, config: &Value) -> Option<Self> {
        let environment = &config["environment"];
        let version = environment["serverVersion"].as_str()?;
        let since = |first| !version.trim().is_empty() && !server_behind(version, first);
        let scripts = since(RUNS_SCRIPTS);
        let windows = environment["platform"]["os"] == "windows";
        let command = SCRIPTS
            .iter()
            .find(|(of, ..)| *of == driver)
            .map(|(_, posix, powershell)| if windows { *powershell } else { *posix })?;
        match driver {
            "codex" if managed => Some(Self::Download(CODEX_RELEASES)),
            "antigravity" if !since(ANTIGRAVITY_MOVED) => Some(Self::Download(ANTIGRAVITY_BEFORE)),
            "antigravity" if present || !scripts => Some(Self::Download(ANTIGRAVITY_RELEASES)),
            _ if !scripts => None,
            _ => Some(Self::Script {
                command,
                fallback: (driver == "antigravity").then_some(ANTIGRAVITY_RELEASES),
            }),
        }
    }
}

/// The part of a terminal's `output` that a reader who has `read` units of it lacks, and whether
/// the terminal starts over with it. `offset` counts what was ever written, in UTF-16 units as
/// JavaScript does; `output` is the end of it.
pub fn unread(output: &str, offset: Option<u64>, read: u64) -> (&str, bool) {
    if offset == Some(read) {
        return ("", false);
    }
    let length = output.encode_utf16().count() as u64;
    let missing = offset.unwrap_or(length).checked_sub(read);
    match missing {
        Some(0) => ("", false),
        Some(missing) if missing <= length => {
            let mut before = length - missing;
            // A character of two units that was cut in the middle comes whole.
            let at = output.char_indices().find(|(_, c)| {
                let units = c.len_utf16() as u64;
                let there = before < units;
                before = before.saturating_sub(units);
                there
            });
            (at.map_or("", |(at, _)| &output[at..]), false)
        }
        // More was written than what is left of it, or another output took its place.
        _ => (output, true),
    }
}

/// The start of `text` that holds at most `units` UTF-16 units, in bytes.
pub fn first_units(text: &str, units: usize) -> usize {
    let mut taken = 0;
    let end = text.char_indices().find(|(_, c)| {
        taken += c.len_utf16();
        taken > units
    });
    end.map_or(text.len(), |(at, _)| at)
}

/// An address that an agent of the ACP registry asks to open to sign in
/// (`AcpRegistryUrlAuthAction`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressToOpen {
    pub id: String,
    pub message: String,
    /// As a browser reads it: what is shown is what opens.
    pub url: String,
    /// The site it leads to.
    pub site: String,
}

impl AddressToOpen {
    /// None without a request, or one that is no web address: nothing may be opened then.
    pub fn read(action: &Value) -> Option<Self> {
        let url = web_url(action["url"].as_str()?)?;
        Some(Self {
            id: words(&action["elicitationId"])?,
            message: shown(&action["message"]).unwrap_or_default(),
            site: site(&url)?,
            url,
        })
    }
}

/// The host of a web address, with its port when it is not the usual one.
pub fn site(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// How an agent of the ACP registry comes to the server (`AcpRegistryDistribution`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Distribution {
    Binary,
    Npx,
    Uvx,
    Other(String),
}

/// An agent of the ACP registry (`AcpRegistrySearchAgent`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryAgent {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    authors: String,
    pub distribution: Distribution,
    /// The registry gives the archive's digest, which the server checks.
    pub checked: bool,
    /// Its site, else its source.
    pub about: Option<String>,
    /// Its picture on the registry's own site: `config.registryIconUrl` takes no other.
    pub icon: Option<String>,
}

/// The agents that T3 has a driver of its own for (`FIRST_CLASS_REGISTRY_AGENT_IDS`).
const HAVE_A_DRIVER: [&str; 8] = [
    "codex-acp",
    "claude-acp",
    "antigravity-acp",
    "cursor",
    "grok-build",
    "opencode",
    "opencode-v2",
    "pi-acp",
];

impl RegistryAgent {
    /// The agents of a search's answer; one without its id or its name is left out, as nothing
    /// could be asked of the server for it. None when the answer is no list.
    pub fn list(answer: &Value) -> Option<Vec<Self>> {
        let agents = answer["agents"].as_array()?.iter().filter_map(Self::read);
        Some(
            agents
                .filter(|agent| !HAVE_A_DRIVER.contains(&agent.id.as_str()))
                .collect(),
        )
    }

    fn read(agent: &Value) -> Option<Self> {
        let link = |key: &str| agent[key].as_str().and_then(web_url);
        Some(Self {
            id: words(&agent["id"])?,
            name: shown(&agent["name"])?,
            version: shown(&agent["version"]).unwrap_or_default(),
            description: shown(&agent["description"]).unwrap_or_default(),
            authors: {
                let authors = agent["authors"].as_array().into_iter().flatten();
                let authors: Vec<&str> = authors.filter_map(Value::as_str).collect();
                authors.join(" ")
            },
            distribution: match agent["distribution"].as_str().unwrap_or_default() {
                "binary" => Distribution::Binary,
                "npx" => Distribution::Npx,
                "uvx" => Distribution::Uvx,
                other => Distribution::Other(named(other)),
            },
            checked: agent["integrity"] == "sha256",
            about: link("website").or_else(|| link("repository")),
            icon: link("icon").filter(|icon| {
                let url = url::Url::parse(icon);
                url.is_ok_and(|url| {
                    url.origin().ascii_serialization() == "https://cdn.agentclientprotocol.com"
                        && url.username().is_empty()
                        && url.password().is_none()
                })
            }),
        })
    }

    /// Whether `query` is found in what the server's own search reads (`scoreAgent`).
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        let texts = [&self.id, &self.name, &self.authors, &self.description];
        query.is_empty()
            || texts
                .iter()
                .any(|text| text.to_lowercase().contains(&query))
    }

    /// How the server installs it, and from where, as far as the registry tells.
    pub fn installation(&self) -> String {
        match &self.distribution {
            Distribution::Binary => {
                let check = if self.checked {
                    "It is checked against the registry's SHA-256."
                } else {
                    "The registry gives nothing to check it against."
                };
                format!("Its publisher's program, downloaded by the server. {check}")
            }
            Distribution::Npx => {
                "Its npm package, installed by the server with `npm install --global`.".into()
            }
            Distribution::Uvx => {
                "Its Python package, installed by the server with `uv tool install`.".into()
            }
            Distribution::Other(kind) => {
                format!("Installed by the server in a way this client does not know (`{kind}`).")
            }
        }
    }

    /// Whether an instance of `instances`, the settings' `providerInstances`, runs this agent.
    pub fn is_added(&self, instances: &Value) -> bool {
        let mut instances = instances.as_object().into_iter().flatten();
        instances.any(|(_, instance)| managed_agent(instance).is_some_and(|id| id == self.id))
    }
}

/// The agent whose files the server keeps for `instance`, none for one that runs a command of the
/// user's own.
pub fn managed_agent(instance: &Value) -> Option<&str> {
    let config = &instance["config"];
    let id = config["agentId"].as_str().filter(|id| !id.is_empty());
    id.filter(|_| instance["driver"] == "acpRegistry" && config["source"] != "local")
}

/// The sign-in method that registers another ChatGPT account.
pub const OTHER_CHATGPT_ACCOUNT: &str = "chatgpt-change-account";
/// The one that takes the last account again.
pub const LAST_CHATGPT_ACCOUNT: &str = "chatgpt";

/// A ChatGPT account that a managed Codex was connected to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatGptAccount {
    /// The method that signs in with it.
    pub method: String,
    pub name: String,
    pub can_remove: bool,
}

impl ChatGptAccount {
    /// Those among the `methods` of a sign-in's state.
    pub fn list(methods: &Value) -> Vec<Self> {
        let methods = methods.as_array().into_iter().flatten();
        let accounts = methods.filter_map(|method| {
            let id = method["id"].as_str()?;
            id.strip_prefix("chatgpt-profile:")?;
            Some(Self {
                method: id.to_owned(),
                name: shown(&method["name"])?,
                can_remove: method["canRemove"] == true,
            })
        });
        accounts.collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_installation_is_read_from_what_the_server_says_of_it() {
        let state = json!({"driver": "antigravity", "operationId": "op", "phase": "downloading",
            "downloadedBytes": 1_500_000, "totalBytes": 80_000_000, "version": "1.2.0",
            "installedVersion": null, "source": null, "canRemove": false, "message": null});
        let read = Installation::read(&state).expect("a state");
        assert_eq!(read.operation.as_deref(), Some("op"));
        assert_eq!((read.downloaded, read.total), (1_500_000, Some(80_000_000)));
        assert_eq!(read.version.as_deref(), Some("1.2.0"));
        assert_eq!((read.installed, read.message), (None, None));
        assert!(!read.can_remove && !read.local && read.phase.is_active());

        // Absent and malformed fields.
        let bare = Installation::read(&json!({"phase": "failed", "downloadedBytes": "many",
            "totalBytes": 0, "message": "  "}))
        .expect("a phase is enough");
        assert_eq!((bare.downloaded, bare.total), (0, None));
        assert_eq!(bare.message, None);
        assert!(!bare.phase.is_active());
        for odd in [json!({}), json!({"phase": 3}), json!("idle"), Value::Null] {
            assert_eq!(Installation::read(&odd), None, "{odd}");
        }

        let later = Installation::read(&json!({"phase": "unsealing"})).expect("a phase");
        assert_eq!(later.phase, Phase::Other("unsealing".into()));
        assert!(later.phase.is_active());
    }

    fn server(version: &str, os: &str) -> Value {
        json!({"environment": {"serverVersion": version, "platform": {"os": os}}})
    }

    #[test]
    fn a_program_s_source_is_the_one_its_server_uses() {
        let new = server("0.1.17", "linux");
        let script = |driver, config: &Value| match Source::of(driver, false, false, config) {
            Some(Source::Script { command, fallback }) => (command, fallback),
            other => panic!("{driver}: {other:?}"),
        };
        let (claude, fallback) = script("claudeAgent", &new);
        assert_eq!(claude, "curl -fsSL https://claude.ai/install.sh | bash");
        assert_eq!(fallback, None);
        let (codex, _) = script("codex", &server("0.1.15-nightly.20261206.5825", "darwin"));
        assert!(codex.starts_with("curl -fsSL https://chatgpt.com/codex/install.sh | "));
        let (windows, _) = script("claudeAgent", &server("0.1.17", "windows"));
        assert_eq!(windows, "irm https://claude.ai/install.ps1 | iex");
        let (_, fallback) = script("antigravity", &new);
        assert_eq!(fallback, Some("storage.googleapis.com/antigravity-public"));

        let download = |driver, managed, present, config: &Value| {
            let source = Source::of(driver, managed, present, config);
            assert!(matches!(source, Some(Source::Download(_))), "{source:?}");
            match source {
                Some(Source::Download(from)) => from,
                _ => "",
            }
        };
        assert!(download("codex", true, false, &new).starts_with("github.com/openai/"));
        assert!(download("antigravity", false, true, &new).starts_with("storage.googleapis"));
        // Its site changed before the scripts came.
        for (version, site) in [
            ("0.0.45", "dl.google.com"),
            ("0.1.9", "dl.google.com"),
            ("0.1.10", "storage.googleapis.com/antigravity-public"),
            ("0.1.14", "storage.googleapis.com/antigravity-public"),
        ] {
            let from = download("antigravity", false, false, &server(version, "linux"));
            assert_eq!(from, site, "{version}");
        }
        let old = server("0.0.45", "linux");
        assert_eq!(
            download("codex", true, false, &old),
            "github.com/openai/codex"
        );

        // What no one can tell the user is not told.
        assert_eq!(Source::of("claudeAgent", false, false, &old), None);
        assert_eq!(Source::of("later", false, false, &new), None);
        assert_eq!(Source::of("claudeAgent", false, false, &json!({})), None);
    }

    #[test]
    fn a_terminal_is_given_what_it_lacks_of_an_output() {
        assert_eq!(unread("abc", Some(3), 0), ("abc", false));
        assert_eq!(unread("abcde", Some(5), 3), ("de", false));
        assert_eq!(unread("abc", Some(3), 3), ("", false));
        // The start is gone, but not what is new.
        assert_eq!(unread("cde", Some(105), 104), ("e", false));
        // So is a part of what is new, or the output is another's.
        assert_eq!(unread("cde", Some(105), 100), ("cde", true));
        assert_eq!(unread("new", Some(3), 40), ("new", true));
        // An older server counts nothing.
        assert_eq!(unread("abc", None, 0), ("abc", false));
        assert_eq!(unread("abcd", None, 3), ("d", false));
        assert_eq!(unread("", None, 0), ("", false));
        // Units of UTF-16: two for the first of these.
        assert_eq!(unread("\u{1f600}é!", Some(4), 2), ("é!", false));
        assert_eq!(unread("\u{1f600}é!", Some(4), 1), ("\u{1f600}é!", false));
    }

    #[test]
    fn what_is_typed_is_cut_between_characters() {
        assert_eq!(first_units("abc", 5), 3);
        assert_eq!(first_units("abc", 2), 2);
        assert_eq!(first_units("a\u{1f600}b", 2), 1);
        assert_eq!(first_units("a\u{1f600}b", 3), 5);
        assert_eq!(first_units("", 3), 0);
    }

    #[test]
    fn only_a_web_address_may_be_opened_and_it_says_its_site() {
        let action = |url: &str| {
            json!({"elicitationId": "e", "url": url, "message": "Sign in",
            "expiresAt": "2026-12-25T10:00:00Z"})
        };
        let read = AddressToOpen::read(&action("https://EXAMPLE.com:8443/a?b=c")).expect("a page");
        assert_eq!(read.site, "example.com:8443");
        assert_eq!(read.url, "https://example.com:8443/a?b=c");
        // The host is the one a browser goes to, not the one the address begins with.
        let disguised = AddressToOpen::read(&action("https://github.com@evil.example/"));
        assert_eq!(disguised.expect("a page").site, "evil.example");
        for refused in [
            action("file:///etc/passwd"),
            action("javascript:alert(1)"),
            action(""),
            json!({"url": "https://example.com"}),
            json!({"elicitationId": " ", "url": "https://example.com"}),
            Value::Null,
        ] {
            assert_eq!(AddressToOpen::read(&refused), None, "{refused}");
        }
    }

    #[test]
    fn the_registry_s_agents_are_read_without_those_that_have_a_driver() {
        let goose = json!({"id": "goose", "name": "Goose", "version": "1.2.3",
            "description": "An agent", "authors": ["Block"], "license": null, "website": null,
            "repository": "https://github.com/block/goose",
            "icon": "https://cdn.agentclientprotocol.com/registry/v1/latest/goose.svg",
            "distribution": "binary", "integrity": "sha256"});
        let odd = json!({"id": "odd", "name": "Odd", "distribution": "docker",
            "icon": "https://cdn.agentclientprotocol.com.evil.example/x.svg",
            "website": "file:///x"});
        let answer = json!({"agents": [goose, odd, {"id": "codex-acp", "name": "Codex"},
            {"name": "no id"}, {"id": "nameless"}, 3]});
        let agents = RegistryAgent::list(&answer).expect("a list");
        let [goose, odd] = agents.as_slice() else {
            panic!("{agents:?}");
        };
        assert_eq!(
            goose.about.as_deref(),
            Some("https://github.com/block/goose")
        );
        assert!(goose.checked && goose.icon.is_some());
        assert_eq!(goose.distribution, Distribution::Binary);
        assert_eq!(odd.distribution, Distribution::Other("docker".into()));
        assert_eq!((&odd.icon, &odd.about), (&None, &None));
        assert!(!odd.checked && odd.version.is_empty());
        assert_eq!(RegistryAgent::list(&json!({"agents": "none"})), None);

        for query in ["", " GOOSE ", "block", "an agent"] {
            assert!(goose.matches(query), "{query}");
        }
        assert!(!goose.matches("cursor") && !odd.matches("block"));
        assert_eq!(
            goose.installation(),
            "Its publisher's program, downloaded by the server. It is checked against the \
             registry's SHA-256."
        );
        assert!(odd.installation().contains("(`docker`)"));

        let run = json!({"a": {"driver": "acpRegistry", "config": {"agentId": "goose"}}});
        assert!(goose.is_added(&run) && !odd.is_added(&run));
        // The same name in a command of the user's own, or under another driver.
        let other = json!({"a": {"driver": "acpRegistry",
                "config": {"agentId": "goose", "source": "local"}},
            "b": {"driver": "codex", "config": {"agentId": "goose"}}, "c": 3});
        assert!(!goose.is_added(&other) && !goose.is_added(&Value::Null));
    }

    #[test]
    fn what_a_stranger_writes_hides_nothing() {
        const RAW: &str = "Go\u{202e}od";
        const NAMED: &str = "GoU+202Eod";
        let agent = json!({"id": RAW, "name": RAW, "version": RAW, "description": RAW,
            "distribution": RAW});
        let agents = RegistryAgent::list(&json!({"agents": [agent]})).expect("a list");
        let agent = &agents[0];
        for text in [&agent.name, &agent.version, &agent.description] {
            assert_eq!(text, NAMED);
        }
        assert!(agent.installation().contains(NAMED));
        // What the server knows it by stays as it is.
        assert_eq!(agent.id, RAW);

        let action = json!({"elicitationId": RAW, "url": "https://a.example/", "message": RAW});
        let address = AddressToOpen::read(&action).expect("a page");
        assert_eq!(
            (address.id.as_str(), address.message.as_str()),
            (RAW, NAMED)
        );

        let state = json!({"phase": "failed", "operationId": RAW, "version": RAW,
            "installedVersion": RAW, "message": RAW});
        let state = Installation::read(&state).expect("a state");
        assert_eq!(state.operation.as_deref(), Some(RAW));
        for text in [state.version, state.installed, state.message] {
            assert_eq!(text.as_deref(), Some(NAMED));
        }

        let method = json!([{"id": "chatgpt-profile:a", "name": RAW}]);
        assert_eq!(ChatGptAccount::list(&method)[0].name, NAMED);
    }

    #[test]
    fn chatgpt_accounts_are_the_profiles_among_the_methods() {
        let methods = json!([
            {"id": "chatgpt", "name": "Sign in with ChatGPT", "type": "agent"},
            {"id": "chatgpt-change-account", "name": "Use a different ChatGPT account"},
            {"id": "chatgpt-profile:a", "name": "ana@example.com", "canRemove": true},
            {"id": "chatgpt-profile:b", "name": "ben@example.com"},
            {"id": "chatgpt-profile:c"}, {"name": "no id"}]);
        let accounts = ChatGptAccount::list(&methods);
        let read: Vec<_> = accounts
            .iter()
            .map(|account| (account.method.as_str(), account.can_remove))
            .collect();
        assert_eq!(
            read,
            [("chatgpt-profile:a", true), ("chatgpt-profile:b", false)]
        );
        assert_eq!(ChatGptAccount::list(&Value::Null), []);
    }
}
