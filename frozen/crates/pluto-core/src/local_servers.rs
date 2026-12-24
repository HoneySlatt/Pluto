//! The local servers that run on the server's machine (`DiscoveredLocalServer`, T3's
//! `contracts/preview.ts`): the ones that a thread's terminals and agent started, and where this
//! machine finds them.

use serde_json::{Value, json};
use url::{Host, Url};

pub const SUBSCRIBE: &str = "subscribeDiscoveredLocalServers";
pub const STOP: &str = "preview.stopLocalServer";

/// Whether the server can stop one.
pub fn stops(config: &Value) -> bool {
    config["environment"]["capabilities"]["localServerStop"] == true
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalServer {
    pub port: u16,
    pub url: String,
    pub process: Option<String>,
    /// None when the server's machine does not tell it: such a server cannot be stopped.
    pub pid: Option<u64>,
    /// A terminal of the thread started it, its agent otherwise.
    pub by_terminal: bool,
}

impl LocalServer {
    /// None for an entry without a port or a web address: there is nothing to open.
    fn read(entry: &Value) -> Option<Self> {
        let port = u16::try_from(entry["port"].as_u64()?).ok();
        let url = entry["url"].as_str().filter(|url| web(url).is_some())?;
        Some(Self {
            port: port.filter(|port| *port > 0)?,
            url: url.to_owned(),
            process: entry["processName"].as_str().map(str::to_owned),
            pid: entry["pid"].as_u64().filter(|pid| *pid > 0),
            by_terminal: entry["terminal"].is_object(),
        })
    }

    /// `PreviewStopLocalServerInput`.
    pub fn stop_input(&self) -> Option<Value> {
        self.pid.map(|pid| json!({"pid": pid, "port": self.port}))
    }
}

/// The servers of `list` that the terminals or the agent of `thread` started, in the server's
/// order (`useThreadDiscoveredPorts`). An older server does not say which ones an agent did.
pub fn of_thread(list: &[Value], thread: &str) -> Vec<LocalServer> {
    let started = |by: &Value| by["threadId"] == thread;
    list.iter()
        .filter(|entry| started(&entry["terminal"]) || started(&entry["agent"]))
        .filter_map(LocalServer::read)
        .collect()
}

fn web(address: &str) -> Option<Url> {
    let url = Url::parse(address).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(url)
}

/// Where a program of this machine finds `address`, that the server gave (`resolveExternalServerUrl`).
///
/// A loopback address is the server's machine's own: unless `same_machine`, it is replaced by the
/// one `server` is reached at. None when that one leads no further than this machine (a tunnel) or
/// is public, where nobody expects such a port to be open.
pub fn reachable(address: &str, server: &str, same_machine: bool) -> Option<String> {
    let mut url = web(address)?;
    if same_machine || !url.host().is_some_and(|host| own(&host)) {
        return Some(address.to_owned());
    }
    let server = Url::parse(server.trim()).ok()?;
    let host = server
        .host()
        .filter(|host| !own(host) && private(host))?
        .to_string();
    url.set_host(Some(&host)).ok()?;
    Some(url.into())
}

/// An address that means the machine itself (`isLoopbackHost`, `isWildcardHost`).
fn own(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(name) => *name == "localhost" || name.ends_with(".localhost"),
        Host::Ipv4(ip) => ip.is_loopback() || ip.is_unspecified(),
        Host::Ipv6(ip) => ip.is_loopback() || ip.is_unspecified(),
    }
}

/// `isPrivateNetworkHost`, for a host that is not this machine: a home network's, or an overlay
/// network's such as Tailscale's.
fn private(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(name) => {
            let name = name.trim_end_matches('.');
            let ends = [".local", ".home.arpa", ".ts.net"];
            !name.contains('.') || ends.iter().any(|end| name.ends_with(end))
        }
        Host::Ipv4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_private() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        Host::Ipv6(ip) => ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(port: u16) -> Value {
        json!({"host": "localhost", "port": port, "url": format!("http://localhost:{port}/"),
            "processName": "node", "pid": 41, "terminal": null, "agent": null})
    }

    fn with(mut entry: Value, field: &str, value: Value) -> Value {
        entry[field] = value;
        entry
    }

    #[test]
    fn a_thread_has_what_its_terminals_and_its_agent_started() {
        let terminal = json!({"threadId": "a", "terminalId": "t"});
        let list = [
            with(entry(3), "agent", json!({"threadId": "a"})),
            entry(2),
            with(entry(1), "terminal", terminal.clone()),
            with(entry(4), "agent", json!({"threadId": "b"})),
            // An older server says nothing of agents.
            json!({"host": "localhost", "port": 5, "url": "http://localhost:5", "processName": null,
                "pid": null, "terminal": terminal}),
        ];
        let servers = of_thread(&list, "a");
        let ports: Vec<_> = servers.iter().map(|s| (s.port, s.by_terminal)).collect();
        assert_eq!(ports, [(3, false), (1, true), (5, true)]);
        assert_eq!(
            servers[0].stop_input(),
            Some(json!({"pid": 41, "port": 3})),
            "exactly what the server takes"
        );
        assert_eq!(
            (&servers[2].process, servers[2].stop_input()),
            (&None, None)
        );
    }

    #[test]
    fn an_entry_that_cannot_be_opened_is_left_out_alone() {
        let mine = |entry| with(entry, "agent", json!({"threadId": "a"}));
        let list = [
            mine(with(entry(1), "port", json!(0))),
            mine(with(entry(1), "port", json!(70_000))),
            mine(with(entry(1), "port", json!("80"))),
            mine(with(entry(1), "url", json!("file:///etc/passwd"))),
            mine(with(entry(1), "url", json!(null))),
            json!("nonsense"),
            json!(null),
            mine(with(
                with(entry(7), "pid", json!(-3)),
                "processName",
                json!(8),
            )),
        ];
        let servers = of_thread(&list, "a");
        assert_eq!(servers.len(), 1);
        assert_eq!(
            (servers[0].port, servers[0].pid, &servers[0].process),
            (7, None, &None)
        );
    }

    #[test]
    fn a_loopback_address_leads_to_the_machine_it_is_of() {
        let at = |server: &str, address: &str| reachable(address, server, false);
        let page = "http://localhost:5173/app?x=1#top";
        for (server, expected) in [
            ("http://192.168.1.4:3773", "192.168.1.4"),
            ("http://100.80.0.1:3773", "100.80.0.1"),
            ("https://box.tail1.ts.net", "box.tail1.ts.net"),
            ("http://nas:3773", "nas"),
            ("http://[fd7a::1]:3773", "[fd7a::1]"),
        ] {
            let there = format!("http://{expected}:5173/app?x=1#top");
            assert_eq!(at(server, page), Some(there), "{server}");
            for own in ["127.0.0.1", "0.0.0.0", "[::1]", "[::]", "app.localhost"] {
                let there = format!("http://{expected}:5173/");
                assert_eq!(at(server, &format!("http://{own}:5173/")), Some(there));
            }
        }
        // A tunnel's end is this machine, whose port 5173 is another program's.
        for server in ["http://127.0.0.1:3773", "http://localhost:3773", "junk"] {
            assert_eq!(at(server, page), None, "{server}");
        }
        assert_eq!(at("https://t3.example.com", page), None);
        assert_eq!(at("https://8.8.8.8", page), None);
        // An address that is not a loopback one is right from everywhere.
        let elsewhere = "http://192.168.1.9:8080";
        assert_eq!(
            at("http://127.0.0.1:3773", elsewhere).as_deref(),
            Some(elsewhere)
        );
        assert_eq!(reachable(page, "junk", true).as_deref(), Some(page));
        assert_eq!(reachable("javascript:alert(1)", "junk", true), None);
    }
}
