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
    let declared = |key: &str| -> String {
        csp[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|origin| plain_origin(origin))
            .collect::<Vec<_>>()
            .join(" ")
    };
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
    ]
    .join("; ")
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
