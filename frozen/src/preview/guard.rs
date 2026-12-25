//! What a render tab's page may reach (ADR-0106 for an agent's page, ADR-0051 for an MCP app), and
//! how it is held to it (ADR-0109).
//!
//! Three barriers, each for what the others let through:
//!
//! - **Its requests** are paused by DevTools' `Fetch` before they leave, in the page and in each of
//!   its frames, and refused unless [`Reach::allows`] them.
//! - **Its documents** get a Content-Security-Policy, which also covers what `Fetch` does not see,
//!   such as a WebSocket. The client answers each document itself with the body it received:
//!   Chromium ignores a header added by `Fetch.continueResponse`.
//! - **Its browser context** goes through a proxy that does not exist, but for the hosts it may
//!   reach. It holds what neither sees: WebRTC, a window before it is closed, and what a later
//!   Chromium adds.
//!
//! It opens no window: its sandbox refuses those it asks for, and [`SCRIPT`] stops the clicks that
//! would make Chromium open one by itself. A tab that the client did not ask for is closed. The
//! address is offered to the owner instead.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::{html_render, mcp_app};

/// Where the pages' contexts send what they may not reach: the port `discard`, on this machine.
const NOWHERE: &str = "socks5://127.0.0.1:9";

/// The binding by which [`SCRIPT`] tells the address of a link that would open a tab.
pub(super) const LINK_BINDING: &str = "__plutoLink";

/// Runs in the pages and their frames before any script of theirs.
///
/// It takes WebRTC away, for which they have no use: a call reaches the hosts that a context
/// connects to directly without a request that `Fetch` would see. No policy covers it.
///
/// It stops a click made with the middle button or with Ctrl, Shift, Alt or Meta: on a link, Chromium
/// opens a tab by itself then, whose first request leaves before anything can hold it, and no
/// sandbox prevents it. The page hears the click all the same. The link's address is told instead,
/// as is that of a link or a script that asks for a window, which the pages' sandbox refuses. A
/// link to write a mail does nothing: refused by the profile, it would cost the page its place.
/// Nor does Enter send a form with those keys, which would open a tab for it.
/// What it uses is taken first, for a page to change nothing of it.
pub(super) const SCRIPT: &str = r#"(() => {
    delete globalThis.RTCPeerConnection;
    delete globalThis.webkitRTCPeerConnection;
    const { apply } = Reflect, { stringify } = JSON, tell = globalThis.__plutoLink;
    const later = globalThis.setTimeout, windows = globalThis;
    const read = (of, name) => {
        const get = Object.getOwnPropertyDescriptor(of.prototype, name).get;
        return (from) => apply(get, from, []);
    };
    const held = ['ctrlKey', 'shiftKey', 'altKey', 'metaKey'].map((name) => read(MouseEvent, name));
    const prevented = read(Event, 'defaultPrevented');
    const { preventDefault, composedPath } = Event.prototype;
    const offer = (url) => { if (tell) tell(stringify(String(url))); };
    const click = (event) => {
        const other = event.type === 'auxclick' || held.some((key) => key(event));
        const link = apply(composedPath, event, []).find((at) => at.href && /^(a|area)$/i.test(at.localName));
        const target = link?.target || '_self';
        const window = !/^_(self|parent|top)$/i.test(target) && !(target in windows);
        const url = link && String(link.href.baseVal === undefined ? link.href
            : new URL(link.href.baseVal, link.baseURI));
        if (other || /^mailto:/i.test(url)) apply(preventDefault, event, []);
        if (!link || !(other || window)) return;
        if (other) offer(url);
        else later(() => { if (!prevented(event)) offer(url); });
    };
    addEventListener('click', click, true);
    addEventListener('auxclick', click, true);
    const pressed = read(KeyboardEvent, 'key'), shift = read(KeyboardEvent, 'shiftKey');
    const others = ['ctrlKey', 'altKey', 'metaKey'].map((name) => read(KeyboardEvent, name));
    const { HTMLElement } = globalThis;
    const tag = read(Element, 'localName'), edited = read(HTMLElement, 'isContentEditable');
    addEventListener('keypress', (event) => {
        if (pressed(event) !== 'Enter') return;
        // Shift+Enter writes a line where lines are written.
        const at = apply(composedPath, event, [])[0];
        const lines = () => at instanceof HTMLElement
            && (tag(at) === 'textarea' || (tag(at) !== 'input' && edited(at)));
        if (others.some((key) => key(event)) || (shift(event) && !lines()))
            apply(preventDefault, event, []);
    }, true);
    const { open } = globalThis;
    globalThis.open = function (url, name, ...rest) {
        if (name && name in windows) return apply(open, this, [url, name, ...rest]);
        if (url) offer(new URL(url, document.baseURI));
        return null;
    };
})();"#;

/// The profile's settings: calls go through a context's proxy or not at all, nothing is loaded
/// before it is asked for, which `Fetch` would not see, nor a dictionary, which Brave asks of its
/// maker to check spelling, and no page starts the mail program, which Chromium does without asking
/// and no sandbox prevents outside a frame.
pub(super) const PREFERENCES: &str = r#"{
    "webrtc": {"ip_handling_policy": "disable_non_proxied_udp"},
    "net": {"network_prediction_options": 2},
    "browser": {"enable_spellchecking": false},
    "policy": {"url_blocklist": ["mailto:*"]}
}"#;

/// What a render tab may reach.
pub(super) enum Reach {
    /// A page an agent wrote, with the files of its folder.
    Page { folder: String },
    /// An MCP app: the page that frames it, which the client answers itself at `host`, and the
    /// app's own document, which reaches what `csp` declares.
    App {
        host: String,
        html: String,
        document: String,
        csp: Value,
    },
}

impl Reach {
    pub(super) fn page(url: &str) -> Self {
        Self::Page {
            folder: html_render::page_folder(url).to_owned(),
        }
    }

    /// The address of its server's page.
    fn address(&self) -> &str {
        match self {
            Self::Page { folder } => folder,
            Self::App { host, .. } => host,
        }
    }

    /// The settings of the context it runs in: tabs that share them share it.
    pub(super) fn context(&self) -> Value {
        let hosts = match self {
            Self::Page { .. } => Some(
                html_render::page_hosts()
                    .map(|host| format!("{host}:443"))
                    .collect(),
            ),
            Self::App { csp, .. } => mcp_app::app_hosts(csp),
        };
        // A site that an app frames reaches hosts that nothing names.
        let Some(hosts) = hosts else {
            return json!({});
        };
        // This machine is not exempt, as it would be without the first rule.
        let mut direct = vec!["<-loopback>".to_owned()];
        if let Ok(url) = url::Url::parse(self.address())
            && let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default())
        {
            direct.push(format!("{host}:{port}"));
        }
        direct.extend(hosts);
        json!({"proxyServer": NOWHERE, "proxyBypassList": direct.join(";")})
    }

    /// Whether a context of these `settings` connects to its hosts alone.
    pub(super) fn closed(settings: &Value) -> bool {
        settings["proxyServer"] == NOWHERE
    }

    /// The Content-Security-Policy of its documents.
    fn policy(&self) -> String {
        match self {
            Self::Page { .. } => html_render::page_policy(),
            Self::App { csp, .. } => mcp_app::content_security_policy(csp),
        }
    }

    fn allows(&self, kind: &str, url: &str) -> bool {
        match self {
            Self::Page { folder } => html_render::page_may_load(folder, kind, url),
            Self::App { document, csp, .. } => mcp_app::app_may_load(csp, document, kind, url),
        }
    }

    /// Whether a frame at `url` is a site of its own, which an app declared.
    fn frames(&self, url: &str) -> bool {
        matches!(self, Self::App { csp, .. } if mcp_app::app_frames(csp, url))
    }
}

/// A frame of a tab that has a session of its own.
struct Frame {
    tab: u64,
    id: String,
    /// It is inside a site that an app frames.
    in_a_site: bool,
}

/// The frames of the render tabs' pages.
#[derive(Default)]
pub(super) struct Frames {
    by_session: HashMap<String, Frame>,
    /// Frames that hold a site an app declared: what they load is theirs.
    sites: HashSet<String>,
}

/// What becomes of a paused request.
pub(super) enum Answer {
    /// The DevTools method and its parameters.
    Now(&'static str, Value),
    /// The document's body is asked for first; then [`document`] answers with it.
    WithBody(Value),
    /// The page asked to go to this address: refused, for the owner to decide.
    Leaves(String, Value),
}

impl Frames {
    /// A frame or a worker of the tab `tab` got the session `session`, from `parent`.
    pub(super) fn attached(&mut self, tab: u64, parent: &str, session: &str, id: &str) {
        let above = self.by_session.get(parent);
        let in_a_site = above.is_some_and(|f| f.in_a_site || self.sites.contains(&f.id));
        let frame = Frame {
            tab,
            id: id.to_owned(),
            in_a_site,
        };
        self.by_session.insert(session.to_owned(), frame);
    }

    pub(super) fn detached(&mut self, session: &str) {
        if let Some(frame) = self.by_session.remove(session) {
            self.sites.remove(&frame.id);
        }
    }

    pub(super) fn closed(&mut self, tab: u64) {
        let gone = self.by_session.extract_if(|_, frame| frame.tab == tab);
        for (_, frame) in gone {
            self.sites.remove(&frame.id);
        }
    }

    pub(super) fn tab(&self, session: &str) -> Option<u64> {
        self.by_session.get(session).map(|frame| frame.tab)
    }

    /// Answers `Fetch.requestPaused` in `session`, for a page of `reach` whose main frame is `main`.
    pub(super) fn answer(
        &mut self,
        reach: &Reach,
        main: &str,
        session: &str,
        params: &Value,
    ) -> Answer {
        let request = &params["requestId"];
        let url = params["request"]["url"].as_str().unwrap_or_default();
        let kind = params["resourceType"].as_str().unwrap_or_default();
        let frame = params["frameId"].as_str().unwrap_or_default();
        let document = kind == "Document";
        let through = Answer::Now("Fetch.continueRequest", json!({"requestId": request}));
        let in_a_site = self.by_session.get(session).is_some_and(|f| {
            // A site that goes elsewhere asks again: the app declared it, not where it leads.
            f.in_a_site || (self.sites.contains(&f.id) && !(document && frame == f.id))
        });
        if in_a_site {
            return through;
        }
        if let Some(status) = params["responseStatusCode"].as_u64() {
            // The next address of a redirect is asked in its turn.
            if (300..400).contains(&status) || reach.frames(url) {
                return through;
            }
            return Answer::WithBody(json!({"requestId": request}));
        }
        if !params["responseErrorReason"].is_null() {
            return through;
        }
        if let Reach::App { host, html, .. } = reach
            && url == host
        {
            let headers = json!([
                {"name": "Content-Type", "value": "text/html; charset=utf-8"},
                {"name": "Content-Security-Policy", "value": crate::ui::mcp_apps::HOST_POLICY},
            ]);
            return Answer::Now(
                "Fetch.fulfillRequest",
                json!({"requestId": request, "responseCode": 200, "responseHeaders": headers,
                    "body": super::encode(html.as_bytes())}),
            );
        }
        // A form whose answer would take the page's place: no server of a page answers one.
        let sent = document
            && params["request"]["method"]
                .as_str()
                .is_some_and(|m| m != "GET");
        if !sent && reach.allows(kind, url) {
            if document && reach.frames(url) {
                self.sites.insert(frame.to_owned());
            } else if document {
                self.sites.remove(frame);
            }
            return through;
        }
        if !document {
            let refusal = json!({"requestId": request, "errorReason": "BlockedByClient"});
            return Answer::Now("Fetch.failRequest", refusal);
        }
        // An answer without content leaves the document that is shown in place; a failure would put
        // an error's page there.
        let nothing = json!({"requestId": request, "responseCode": 204});
        if frame == main && !sent {
            Answer::Leaves(url.to_owned(), nothing)
        } else {
            Answer::Now("Fetch.fulfillRequest", nothing)
        }
    }
}

/// The answer that gives a document `body` (`Fetch.getResponseBody`'s result) and the policy of
/// `reach`; one whose body did not come is refused, never let through without its policy.
pub(super) fn document(reach: &Reach, paused: &Value, body: &Value) -> (&'static str, Value) {
    let request = &paused["requestId"];
    let Some(text) = body["body"].as_str() else {
        let refusal = json!({"requestId": request, "errorReason": "Failed"});
        return ("Fetch.failRequest", refusal);
    };
    let body = if body["base64Encoded"] == true {
        text.to_owned()
    } else {
        super::encode(text.as_bytes())
    };
    let mut answer = json!({
        "requestId": request,
        "responseCode": paused["responseStatusCode"],
        "responseHeaders": with_policy(&paused["responseHeaders"], &reach.policy()),
        "body": body,
    });
    if let Some(phrase) = paused["responseStatusText"].as_str()
        && !phrase.is_empty()
    {
        answer["responsePhrase"] = json!(phrase);
    }
    ("Fetch.fulfillRequest", answer)
}

/// A document's response headers with `policy` added. A policy the document sent itself stays:
/// browsers enforce every policy given, so it can only narrow what `policy` allows. The body is
/// given whole and decoded: what described it on its way goes. A listed host is not told the
/// server's address.
fn with_policy(headers: &Value, policy: &str) -> Value {
    let mut headers = headers.as_array().cloned().unwrap_or_default();
    headers.retain(|header| {
        let name = header["name"].as_str().unwrap_or_default();
        !["content-encoding", "content-length", "transfer-encoding"]
            .iter()
            .any(|gone| name.eq_ignore_ascii_case(gone))
    });
    headers.push(json!({"name": "Content-Security-Policy", "value": policy}));
    headers.push(json!({"name": "Referrer-Policy", "value": "no-referrer"}));
    Value::Array(headers)
}

/// The origin of `server` when Chromium would not take it for a safe one: over plain HTTP, and not
/// this machine. A page the client answers itself is one of the internet to Chromium, which keeps
/// it from this machine and its network; the permission to reach them is for safe origins alone.
pub(super) fn plain_origin(server: &str) -> Option<String> {
    let url = url::Url::parse(server.trim()).ok()?;
    let local = match url.host()? {
        url::Host::Ipv4(address) => address.is_loopback(),
        url::Host::Ipv6(address) => address.is_loopback(),
        url::Host::Domain(name) => name == "localhost" || name.ends_with(".localhost"),
    };
    (url.scheme() == "http" && !local).then(|| url.origin().ascii_serialization())
}

/// The permissions a page's context needs to load its own files, by the names Chromium gave them
/// from one version to the next. A context without the closed proxy is not given them: the sites
/// that an app frames would reach this machine's network too.
pub(super) const LOCAL_NETWORK: [&str; 3] =
    ["local-network-access", "local-network", "loopback-network"];

#[cfg(test)]
mod tests {
    use super::*;

    /// A document keeps its headers and its own policy, and gains the client's.
    #[test]
    fn a_document_gains_the_policy_and_keeps_its_own() {
        let headers = json!([
            {"name": "Content-Type", "value": "text/html"},
            {"name": "content-encoding", "value": "gzip"},
            {"name": "Content-Security-Policy", "value": "img-src 'none'"},
        ]);
        let given = with_policy(&headers, "default-src 'none'");
        let given = given.as_array().expect("headers");
        let policies: Vec<&str> = given
            .iter()
            .filter(|h| h["name"] == "Content-Security-Policy")
            .filter_map(|h| h["value"].as_str())
            .collect();
        assert_eq!(policies, ["img-src 'none'", "default-src 'none'"]);
        assert_eq!(given[0]["name"], "Content-Type");
        assert!(given.iter().all(|h| h["name"] != "content-encoding"));
        assert_eq!(with_policy(&Value::Null, "x").as_array().unwrap().len(), 2);
    }

    /// Never the page without its policy.
    #[test]
    fn a_document_without_its_body_is_refused() {
        let reach = Reach::page("http://127.0.0.1:1/t/a.html");
        let paused = json!({"requestId": "1", "responseStatusCode": 200});
        let (method, answer) = document(&reach, &paused, &Value::Null);
        assert_eq!(method, "Fetch.failRequest");
        assert_eq!(answer["requestId"], "1");
        let (method, answer) = document(&reach, &paused, &json!({"body": ""}));
        assert_eq!(
            (method, &answer["body"]),
            ("Fetch.fulfillRequest", &json!(""))
        );
    }

    #[test]
    fn a_context_connects_to_its_server_and_its_hosts_alone() {
        let page = Reach::page("http://127.0.0.1:3999/api/assets/t/a.html").context();
        let direct = page["proxyBypassList"].as_str().expect("the hosts");
        assert!(direct.starts_with("<-loopback>;127.0.0.1:3999;cdnjs.cloudflare.com:443;"));
        assert_eq!(page["proxyServer"], NOWHERE);
        let app = |csp| Reach::App {
            host: "https://pluto.example/h".into(),
            html: String::new(),
            document: String::new(),
            csp,
        };
        assert_eq!(
            app(Value::Null).context()["proxyBypassList"],
            "<-loopback>;pluto.example:443"
        );
        let framing = json!({"frameDomains": ["https://maps.example.net"]});
        assert_eq!(app(framing).context(), json!({}));
    }

    #[test]
    fn a_server_elsewhere_over_plain_http_is_named_to_the_browser() {
        let plain = |server| plain_origin(server);
        assert_eq!(
            plain("http://10.0.0.2:3773/").as_deref(),
            Some("http://10.0.0.2:3773")
        );
        assert_eq!(plain("http://desk.lan").as_deref(), Some("http://desk.lan"));
        for safe in [
            "http://127.0.0.1:3773",
            "http://localhost:3773",
            "http://[::1]:1",
            "https://a.b",
            "",
        ] {
            assert_eq!(plain(safe), None, "{safe}");
        }
    }
}
