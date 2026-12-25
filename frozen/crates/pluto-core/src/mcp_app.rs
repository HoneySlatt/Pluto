//! MCP Apps (`packages/shared/src/mcpApp.ts`, `toolOutput.ts`'s
//! `mcpAppFromToolItem`): an MCP tool can name a `ui://` HTML resource that
//! hosts show as an interactive view of its result. The server snapshots the
//! resource as a thread attachment and records an `McpAppReference` in the
//! tool item's output (`t3McpApp`); `crate::ui::mcp_apps` hosts it.

use serde_json::Value;

use crate::model::TurnItem;

/// `MCP_APP_PROTOCOL_VERSION`.
pub const PROTOCOL_VERSION: &str = "2026-01-26";
/// `MCP_APP_DEFAULT_HEIGHT` and its bounds.
pub const DEFAULT_HEIGHT: f32 = 320.0;
const MIN_HEIGHT: f32 = 80.0;
const MAX_HEIGHT: f32 = 2000.0;
const MAX_NAME_LENGTH: usize = 256;
const MAX_RESOURCE_URI_LENGTH: usize = 4096;

/// `McpAppReference`.
#[derive(Clone, Debug, PartialEq)]
pub struct McpApp {
    pub attachment_id: String,
    pub server: String,
    pub tool: String,
    pub resource_uri: String,
    /// The `_meta.ui.permissions` features the app asked for (`camera`,
    /// `microphone`, `geolocation`, `clipboardWrite`).
    pub permissions: Vec<String>,
    /// The well-formed `_meta.ui.csp`, kept as sent for the host's answer.
    pub csp: Value,
    pub prefers_border: bool,
}

fn bounded(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= MAX_NAME_LENGTH)
        .map(str::to_owned)
}

/// `readMcpAppReference`.
pub fn read_reference(value: &Value) -> Option<McpApp> {
    let resource_uri = value["resourceUri"]
        .as_str()
        .filter(|uri| uri.len() <= MAX_RESOURCE_URI_LENGTH && uri.starts_with("ui://"))?
        .to_owned();
    let permissions = ["camera", "microphone", "geolocation", "clipboardWrite"]
        .iter()
        .filter(|key| value["permissions"][**key].is_object())
        .map(|key| (*key).to_owned())
        .collect();
    Some(McpApp {
        attachment_id: bounded(&value["attachmentId"])?,
        server: bounded(&value["server"])?,
        tool: bounded(&value["tool"])?,
        resource_uri,
        permissions,
        csp: value["csp"].clone(),
        prefers_border: value["prefersBorder"] == true,
    })
}

/// `mcpAppFromToolItem`: a completed call whose output names the app of the
/// tool it is.
pub fn from_tool_item(item: &TurnItem) -> Option<McpApp> {
    if item.kind != "dynamic_tool" || item.status != "completed" {
        return None;
    }
    let app = read_reference(&item.get("output")["t3McpApp"])?;
    (item.str("toolName") == Some(format!("{}.{}", app.server, app.tool).as_str())).then_some(app)
}

/// `clampMcpAppHeight`.
pub fn clamp_height(height: f32) -> f32 {
    if height.is_finite() {
        height.round().clamp(MIN_HEIGHT, MAX_HEIGHT)
    } else {
        DEFAULT_HEIGHT
    }
}

/// `mcpAppFileName`: the tool's name, runs of other characters as one dash.
pub fn file_name(app: &McpApp) -> String {
    let mut name = String::new();
    let mut dash = false;
    for c in app.tool.chars() {
        if c.is_alphanumeric() || c == '_' || c == '.' || c == '-' {
            name.push(c);
            dash = false;
        } else if !dash {
            name.push('-');
            dash = true;
        }
    }
    let name: String = name.chars().take(80).collect();
    format!("{}.html", if name.is_empty() { "app" } else { &name })
}

/// `mcpAppAllowAttribute`.
pub fn allow_attribute(app: &McpApp) -> String {
    app.permissions
        .iter()
        .map(|p| {
            if p == "clipboardWrite" {
                "clipboard-write"
            } else {
                p.as_str()
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The Content-Security-Policy of an app's document (MCP Apps 2026-01-26, *Security*): what its
/// `_meta.ui.csp` declares and nothing more, each origin checked; with nothing declared, the
/// specification's default, which reaches no network.
pub fn content_security_policy(csp: &Value) -> String {
    let declared = |key: &str| declared(csp, key).collect::<Vec<_>>().join(" ");
    let resources = declared("resourceDomains");
    let with = |base: &str| [base, &resources].join(" ").trim_end().to_owned();
    let or = |list: String, otherwise: &str| {
        if list.is_empty() {
            otherwise.to_owned()
        } else {
            list
        }
    };
    [
        "default-src 'none'".to_owned(),
        format!("script-src {}", with("'self' 'unsafe-inline'")),
        format!("style-src {}", with("'self' 'unsafe-inline'")),
        format!("img-src {}", with("'self' data:")),
        format!("font-src {}", with("'self'")),
        format!("media-src {}", with("'self' data:")),
        // Not `'self'` as the specification's example adds: the Pluto server is no origin the
        // app declared.
        format!("connect-src {}", or(declared("connectDomains"), "'none'")),
        format!("frame-src {}", or(declared("frameDomains"), "'none'")),
        "object-src 'none'".to_owned(),
        format!("base-uri {}", or(declared("baseUriDomains"), "'self'")),
        // The frame allows forms, for the scripts that read them: one that is sent leaves.
        "form-action 'none'".to_owned(),
    ]
    .join("; ")
}

/// The plain origins that `csp` declares under `key`.
fn declared<'a>(csp: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    let origins = csp[key].as_array().into_iter().flatten();
    origins
        .filter_map(Value::as_str)
        .filter(|origin| plain_origin(origin))
}

/// Whether an app's document, at `document`, may ask for `url` (`page_may_load`): what it declared
/// for that use.
pub fn app_may_load(csp: &Value, document: &str, kind: &str, url: &str) -> bool {
    let named = |key| declared(csp, key).any(|origin| origin_covers(origin, url));
    match kind {
        "Document" => url == document || named("frameDomains"),
        "Script" | "Stylesheet" | "Image" | "Font" | "Media" | "TextTrack" => {
            url.starts_with("data:") || named("resourceDomains")
        }
        "XHR" | "Fetch" | "EventSource" | "Ping" | "Preflight" => named("connectDomains"),
        _ => false,
    }
}

/// Whether `url` is of a site that the app declared it frames: the site then loads what it needs.
pub fn app_frames(csp: &Value, url: &str) -> bool {
    declared(csp, "frameDomains").any(|origin| origin_covers(origin, url))
}

/// Every host an app may connect to, each with its port; `None` when it frames sites, which reach
/// what they need.
pub fn app_hosts(csp: &Value) -> Option<Vec<String>> {
    if declared(csp, "frameDomains").next().is_some() {
        return None;
    }
    let mut hosts: Vec<String> = ["connectDomains", "resourceDomains"]
        .into_iter()
        .flat_map(|key| declared(csp, key))
        .flat_map(|origin| {
            let (_, host, port) = parts(origin);
            ports(origin, port).map(move |port| format!("{host}:{port}"))
        })
        .collect();
    hosts.sort();
    hosts.dedup();
    Some(hosts)
}

/// The scheme, the host and the port of a plain origin.
fn parts(origin: &str) -> (&str, &str, Option<u16>) {
    let (scheme, authority) = origin.split_once("://").unwrap_or_default();
    match authority.rsplit_once(':') {
        Some((host, port)) => (scheme, host, port.parse().ok()),
        None => (scheme, authority, None),
    }
}

/// The ports an origin covers: its own, or its scheme's; one without TLS covers TLS too, as in a
/// Content-Security-Policy.
fn ports(origin: &str, port: Option<u16>) -> impl Iterator<Item = u16> {
    let plain = origin.starts_with("http://") || origin.starts_with("ws://");
    let first = port.unwrap_or(if plain { 80 } else { 443 });
    let second = (plain && port.is_none()).then_some(443);
    std::iter::once(first).chain(second)
}

/// Whether a declared origin covers `url`, as in a Content-Security-Policy.
fn origin_covers(origin: &str, url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    let (scheme, host, port) = parts(origin);
    let schemes = match scheme {
        "http" => ["http", "https"],
        "ws" => ["ws", "wss"],
        other => [other, other],
    };
    let asked = url.host_str().unwrap_or_default();
    let host = host.to_ascii_lowercase();
    let same_host = match host.strip_prefix('*') {
        Some(domain) => asked.len() > domain.len() && asked.ends_with(domain),
        None => asked == host,
    };
    let asked = url.port_or_known_default();
    schemes.contains(&url.scheme())
        && same_host
        && ports(origin, port).any(|port| Some(port) == asked)
}

/// A scheme, `://`, a host (its first label may be `*`) and an optional port: what an app may
/// declare. A keyword, a lone wildcard or scheme, a path, a space or a `;` is refused, so that
/// nothing declared widens the policy beyond named origins. A host without a dot, such as
/// `localhost`, is refused too.
fn plain_origin(origin: &str) -> bool {
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => authority,
    };
    let host = host.strip_prefix("*.").unwrap_or(host);
    matches!(scheme, "https" | "http" | "wss" | "ws")
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An app reaches only the origins it declared, and only for the use it declared them for;
    /// with none, the specification's default, which reaches no network at all.
    #[test]
    fn an_app_reaches_only_the_origins_it_declared() {
        let none = content_security_policy(&Value::Null);
        for directive in [
            "default-src 'none'",
            "script-src 'self' 'unsafe-inline'",
            "img-src 'self' data:",
            "connect-src 'none'",
            "frame-src 'none'",
            "object-src 'none'",
            "base-uri 'self'",
            "form-action 'none'",
        ] {
            assert!(none.contains(directive), "{directive} missing from {none}");
        }
        let declared = content_security_policy(&json!({
            "connectDomains": ["https://api.example.com", "wss://live.example.com:8443"],
            "resourceDomains": ["https://*.cdn.example.org"],
            "frameDomains": ["https://maps.example.net"],
        }));
        assert!(
            declared.contains("connect-src https://api.example.com wss://live.example.com:8443;")
        );
        assert!(declared.contains("script-src 'self' 'unsafe-inline' https://*.cdn.example.org;"));
        assert!(declared.contains("img-src 'self' data: https://*.cdn.example.org;"));
        assert!(declared.contains("frame-src https://maps.example.net;"));
        assert!(!declared.contains("connect-src 'self'"), "{declared}");
    }

    /// A declared value that is no plain origin never reaches the header: a keyword, a wildcard,
    /// a scheme alone, or a `;` that would start a directive of its own.
    #[test]
    fn a_declared_value_that_is_no_origin_is_dropped() {
        let policy = content_security_policy(&json!({
            "connectDomains": ["*", "https:", "'unsafe-eval'", "https://a.example.com; script-src *",
                "javascript:alert(1)", "https://ok.example.com", 7, "https://*", "data:"],
        }));
        assert!(
            policy.contains("connect-src https://ok.example.com;"),
            "{policy}"
        );
        assert_eq!(policy.matches("script-src").count(), 1, "{policy}");
        assert!(!policy.contains("unsafe-eval") && !policy.contains("javascript"));
    }

    #[test]
    fn an_app_asks_only_for_what_it_declared_for_that_use() {
        let csp = json!({
            "connectDomains": ["https://api.example.com", "http://plain.example.com", "*"],
            "resourceDomains": ["https://*.cdn.example.org:8443"],
        });
        let document = "http://127.0.0.1:3999/api/assets/t/app.html";
        let may = |kind, url| app_may_load(&csp, document, kind, url);
        assert!(may("Document", document));
        assert!(may("Fetch", "https://api.example.com/v1?q=1"));
        assert!(may("XHR", "https://plain.example.com/"));
        assert!(may("Script", "https://a.cdn.example.org:8443/a.js"));
        for (kind, url) in [
            ("Document", "http://127.0.0.1:3999/api/assets/t/other.html"),
            ("Document", "https://api.example.com/"),
            ("Script", "https://api.example.com/a.js"),
            ("Fetch", "https://a.cdn.example.org:8443/a.js"),
            ("Script", "https://a.cdn.example.org/a.js"),
            ("Script", "https://cdn.example.org:8443/a.js"),
            ("Script", "https://evilcdn.example.org:8443/a.js"),
            ("Fetch", "http://api.example.com/"),
            ("Fetch", "https://api.example.com.evil.example/"),
            ("Fetch", "https://evil.example/"),
            ("Manifest", "https://api.example.com/"),
        ] {
            assert!(!may(kind, url), "{kind} {url}");
        }
        let hosts = [
            "*.cdn.example.org:8443",
            "api.example.com:443",
            "plain.example.com:443",
            "plain.example.com:80",
        ];
        assert_eq!(app_hosts(&csp), Some(hosts.map(String::from).to_vec()));
        assert_eq!(app_hosts(&Value::Null), Some(Vec::new()));

        let framing = json!({"frameDomains": ["https://maps.example.net"]});
        let map = "https://maps.example.net/map";
        assert!(app_may_load(&framing, document, "Document", map));
        assert!(app_frames(&framing, map) && !app_frames(&framing, document));
        assert_eq!(app_hosts(&framing), None);
    }

    #[test]
    fn references_need_a_ui_resource_and_their_own_tool() {
        let reference = json!({"attachmentId": "a", "server": "weather", "tool": "forecast",
            "resourceUri": "ui://weather/forecast", "permissions": {"geolocation": {}},
            "prefersBorder": true});
        let app = read_reference(&reference).unwrap();
        assert_eq!(app.permissions, ["geolocation"]);
        assert_eq!(file_name(&app), "forecast.html");
        assert_eq!(allow_attribute(&app), "geolocation");
        let mut bad = reference.clone();
        bad["resourceUri"] = json!("https://example.com");
        assert!(read_reference(&bad).is_none());
        let item = |tool: &str| -> TurnItem {
            serde_json::from_value(json!({"id": "i", "threadId": "t", "ordinal": 1,
                "status": "completed", "updatedAt": "1", "type": "dynamic_tool",
                "toolName": tool, "output": {"t3McpApp": reference}}))
            .unwrap()
        };
        assert!(from_tool_item(&item("weather.forecast")).is_some());
        assert!(from_tool_item(&item("other.forecast")).is_none());
        assert_eq!(clamp_height(10.0), 80.0);
        assert_eq!(clamp_height(f32::NAN), DEFAULT_HEIGHT);
    }
}
