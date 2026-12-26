//! Pages agents publish with T3's `html_render` tool
//! (`packages/shared/src/htmlRender.ts`, `toolOutput.ts`'s
//! `htmlRenderFromToolItem`, `t3McpToolPresentation.ts`'s tool name
//! resolution): the reference a completed call carries, and the frame height
//! at a width.

use serde_json::Value;

use crate::model::TurnItem;

/// The hosts of libraries whose scripts, styles and fonts an agent's page may load (ADR-0106).
const LIBRARY_HOSTS: [&str; 6] = [
    "cdnjs.cloudflare.com",
    "cdn.jsdelivr.net",
    "cdn.tailwindcss.com",
    "code.jquery.com",
    "unpkg.com",
    "cdn.plot.ly",
];
/// Google Fonts: its styles come from the first host, its fonts from the second.
const STYLE_HOST: &str = "fonts.googleapis.com";
const FONT_HOST: &str = "fonts.gstatic.com";

/// Every host an agent's page may load from, besides its own folder.
pub fn page_hosts() -> impl Iterator<Item = &'static str> {
    LIBRARY_HOSTS.into_iter().chain([STYLE_HOST, FONT_HOST])
}

/// The Content-Security-Policy of an agent's published page: its own files and inline code, those
/// that the server put in it as `data:` addresses, the scripts, styles and fonts of the listed
/// hosts, and nothing else of the network (ADR-0106). `'unsafe-eval'` reaches nothing more, and libraries of the list compile
/// their templates with it. In its sandbox it opens no window.
pub fn page_policy() -> String {
    let libraries = LIBRARY_HOSTS
        .map(|host| format!("https://{host}"))
        .join(" ");
    format!(
        "sandbox allow-scripts allow-forms; default-src 'none'; \
         script-src 'self' 'unsafe-inline' 'unsafe-eval' data: {libraries}; \
         style-src 'self' 'unsafe-inline' data: {libraries} https://{STYLE_HOST}; \
         img-src 'self' data:; font-src 'self' data: {libraries} https://{FONT_HOST}; \
         media-src 'self' data:; connect-src 'none'; frame-src 'self'; object-src 'none'; \
         base-uri 'self'; form-action 'none'"
    )
}

/// The folder of the page at `url`, whose files it may load and frame: the server signs an address
/// for a page and what lies beside and below it.
pub fn page_folder(url: &str) -> &str {
    let end = url.find(['?', '#']).unwrap_or(url.len());
    let folder = url[..end].rfind('/').map_or(end, |slash| slash + 1);
    &url[..folder]
}

/// Whether an agent's page whose files are in `folder` may ask for `url`, `kind` being DevTools'
/// name for what it asks (`Network.ResourceType`). The policy says the same to the page; this holds
/// where a policy has no word, as for a page that goes elsewhere.
pub fn page_may_load(folder: &str, kind: &str, url: &str) -> bool {
    if url.starts_with("data:") {
        return kind != "Document";
    }
    if folder.contains("://") && url.starts_with(folder) {
        return matches!(
            kind,
            "Document" | "Script" | "Stylesheet" | "Font" | "Image" | "Media" | "TextTrack"
        );
    }
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    let host = url.host_str().unwrap_or_default();
    let library = LIBRARY_HOSTS.contains(&host);
    url.scheme() == "https"
        && url.port().is_none()
        && match kind {
            "Script" => library,
            "Stylesheet" => library || host == STYLE_HOST,
            "Font" => library || host == FONT_HOST,
            _ => false,
        }
}

pub const MIN_HEIGHT: f32 = 80.0;
/// The most an agent may ask for, and the server's own measurement counts for.
pub const MAX_HEIGHT: f32 = 2000.0;
/// `HTML_RENDER_MAX_FIT_HEIGHT`: a frame fits its page up to this height. It only stops a page that
/// grows with its frame.
pub const MAX_FIT_HEIGHT: f32 = 20_000.0;
const MAX_TITLE_LENGTH: usize = 200;
const MAX_MEASURED_HEIGHTS: usize = 24;
/// `HTML_RENDER_COLUMN_WIDTH`.
pub const COLUMN_WIDTH: f32 = 728.0;

/// `HtmlRenderReference`.
#[derive(Clone, Debug, PartialEq)]
pub struct HtmlRender {
    pub attachment_id: String,
    pub title: String,
    /// The agent's frame height, and the cap on any measured height.
    pub height: f32,
    /// `[width, contentHeight]` the server measured at publish, by width.
    pub heights: Vec<(f32, f32)>,
}

/// `clampHtmlRenderHeight`.
pub fn clamp_height(height: f32) -> f32 {
    height.round().clamp(MIN_HEIGHT, MAX_HEIGHT)
}

/// `resolveT3McpToolId`: whether `name` is T3's `tool` under any of the
/// prefixes providers give T3's server (`mcp__t3-code__`, `t3-code.`, …).
pub fn is_t3_tool(name: &str, tool: &str) -> bool {
    crate::tool_presentation::t3_tool(name).is_some_and(|t| t.name == tool)
}

/// `readHtmlRenderReference`.
fn read_reference(value: &Value) -> Option<HtmlRender> {
    let attachment_id = value["attachmentId"].as_str()?;
    if attachment_id.is_empty() || attachment_id.len() > 256 {
        return None;
    }
    let title = value["title"].as_str()?;
    let height = value["height"].as_f64().filter(|h| h.is_finite())? as f32;
    let title: String = title.trim().chars().take(MAX_TITLE_LENGTH).collect();
    let mut heights: Vec<(f32, f32)> = value["heights"]
        .as_array()
        .filter(|list| !list.is_empty() && list.len() <= MAX_MEASURED_HEIGHTS)
        .and_then(|list| {
            list.iter()
                .map(|entry| {
                    let pair = entry.as_array().filter(|p| p.len() == 2)?;
                    let width = pair[0].as_u64().filter(|w| (1..=10_000).contains(w))?;
                    let height = pair[1].as_f64().filter(|h| h.is_finite())?;
                    Some((width as f32, clamp_height(height as f32)))
                })
                .collect::<Option<Vec<_>>>()
        })
        .unwrap_or_default();
    heights.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(HtmlRender {
        attachment_id: attachment_id.to_owned(),
        title: if title.is_empty() {
            "HTML".into()
        } else {
            title
        },
        height: clamp_height(height),
        heights,
    })
}

/// `htmlRenderFromToolItem` on a completed `dynamic_tool` item, whose wire
/// output the server already compacted (`compactDynamicToolOutput`).
pub fn from_tool_item(item: &TurnItem) -> Option<HtmlRender> {
    read_reference(crate::tool_presentation::published(
        item,
        "html_render",
        "htmlRender",
    )?)
}

/// `measuredHeight`: the taller of the heights at the nearest widths on
/// each side.
fn measured_height(heights: &[(f32, f32)], width: f32) -> f32 {
    let high = heights
        .iter()
        .position(|(w, _)| *w >= width)
        .unwrap_or(heights.len() - 1);
    let low = if heights[high].0 == width {
        high
    } else {
        high.saturating_sub(1)
    };
    heights[low].1.max(heights[high].1)
}

impl HtmlRender {
    /// `htmlRenderFrameHeight`: the height the page reports, when known; before it does, the
    /// server's measurement at this width, or the agent's height, which caps the measurement only
    /// when the agent asked for a scrolling frame.
    pub fn frame_height(&self, width: f32, content: Option<f32>) -> f32 {
        if let Some(content) = content {
            return fit_height(content);
        }
        if self.heights.is_empty() {
            return clamp_height(self.height);
        }
        let cap = if measured_height(&self.heights, COLUMN_WIDTH) > self.height {
            self.height
        } else {
            MAX_HEIGHT
        };
        clamp_height(cap.min(measured_height(&self.heights, width)))
    }
}

/// `fitHtmlRenderHeight`.
fn fit_height(content: f32) -> f32 {
    content.ceil().clamp(MIN_HEIGHT, MAX_FIT_HEIGHT)
}

/// `htmlRenderHeightFollower`: a page that sizes itself from its frame can chase it forever and
/// shake the thread. Once the heights it reports change direction four times within a second, the
/// frame holds the taller of the last two for the rest of the page's life.
#[derive(Default)]
pub struct HeightFollower {
    previous: Option<f32>,
    /// Whether it last grew.
    grew: Option<bool>,
    /// When it last changed direction, in seconds.
    turns: Vec<f64>,
    held: Option<f32>,
}

impl HeightFollower {
    /// The height to give the page that reports `height` at `now`, in seconds.
    pub fn follow(&mut self, height: f32, now: f64) -> f32 {
        if let Some(held) = self.held {
            return held;
        }
        // As the frame shows them, so that a page past the cap is never held.
        let height = fit_height(height);
        let previous = self.previous.replace(height);
        let grows = previous
            .filter(|&previous| previous != height)
            .map(|previous| height > previous);
        if let Some(grows) = grows {
            if self.grew.is_some_and(|grew| grew != grows) {
                self.turns.retain(|&at| now - at < 1.0);
                self.turns.push(now);
                if self.turns.len() >= 4 {
                    self.held = Some(height.max(previous.unwrap_or(height)));
                }
            }
            self.grew = Some(grows);
        }
        self.held.unwrap_or(height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The policy leaves nothing open but what ADR-0106 lists.
    #[test]
    fn a_pages_policy_names_the_listed_hosts_alone() {
        let policy = page_policy();
        for directive in [
            "default-src 'none'",
            // What an agent's page names beside it, which the server puts in it.
            "script-src 'self' 'unsafe-inline' 'unsafe-eval' data: https:",
            "style-src 'self' 'unsafe-inline' data: https:",
            "connect-src 'none'",
            "img-src 'self' data:;",
            "frame-src 'self';",
            "object-src 'none'",
            "form-action 'none'",
        ] {
            assert!(policy.contains(directive), "{directive} missing");
        }
        let named = policy.split([' ', ';']).filter(|word| word.contains("//"));
        for source in named {
            let host = source
                .strip_prefix("https://")
                .expect("an address in https");
            assert!(page_hosts().any(|listed| listed == host), "{host}");
        }
        for host in page_hosts() {
            assert!(policy.contains(&format!("https://{host}")), "{host}");
        }
    }

    #[test]
    fn a_page_loads_its_folder_and_the_listed_hosts() {
        let page = "http://127.0.0.1:3999/api/assets/t.s/deck.html?v=1#two";
        let folder = page_folder(page);
        assert_eq!(folder, "http://127.0.0.1:3999/api/assets/t.s/");
        let may = |kind, url| page_may_load(folder, kind, url);
        assert!(may("Document", page));
        assert!(may(
            "Image",
            "http://127.0.0.1:3999/api/assets/t.s/assets/a.png"
        ));
        assert!(may("Script", "https://unpkg.com/react@19/index.js"));
        assert!(may(
            "Stylesheet",
            "https://fonts.googleapis.com/css2?family=Inter"
        ));
        assert!(may("Font", "https://fonts.gstatic.com/s/inter.woff2"));
        assert!(may("Image", "data:image/png;base64,AA=="));
        for (kind, url) in [
            (
                "Document",
                "http://127.0.0.1:3999/api/assets/other/deck.html",
            ),
            ("Script", "http://127.0.0.1:3999/api/threads"),
            ("Fetch", "http://127.0.0.1:3999/api/assets/t.s/deck.html"),
            ("Document", "https://unpkg.com/react@19/index.js"),
            ("Image", "https://unpkg.com/a.png"),
            ("Fetch", "https://unpkg.com/react@19/index.js"),
            ("Script", "http://unpkg.com/react@19/index.js"),
            ("Script", "https://unpkg.com:8443/react@19/index.js"),
            ("Script", "https://unpkg.com.evil.example/a.js"),
            ("Script", "https://unpkg.com@evil.example/a.js"),
            ("Script", "https://sub.unpkg.com/a.js"),
            ("Script", "https://fonts.gstatic.com/a.js"),
            ("Document", "data:text/html,x"),
            ("Script", "file:///etc/passwd"),
            ("Script", "not an address"),
        ] {
            assert!(!may(kind, url), "{kind} {url}");
        }
        // Without a server's address there is no folder that everything starts with.
        for odd in ["", "about:blank", "?", "page.html"] {
            assert!(!page_may_load(
                page_folder(odd),
                "Script",
                "http://a.example/x"
            ));
        }
    }

    fn item(tool: &str, status: &str, output: Value) -> TurnItem {
        serde_json::from_value(json!({
            "id": "i", "threadId": "t", "ordinal": 1, "status": status,
            "updatedAt": "2026-10-27T00:00:00Z", "type": "dynamic_tool",
            "toolName": tool, "input": {}, "output": output,
        }))
        .unwrap()
    }

    #[test]
    fn reads_the_page_from_any_t3_prefix() {
        let output = json!({"htmlRender": {"attachmentId": "a-html", "title": " Chart ",
            "height": 300, "heights": [[728, 420], [320, 900]]}});
        for tool in [
            "mcp__t3-code__html_render",
            "t3-code.html_render",
            "t3_code:html_render",
            "t3-code-thread_1_html_render",
        ] {
            let render = from_tool_item(&item(tool, "completed", output.clone())).unwrap();
            assert_eq!(render.title, "Chart");
            assert_eq!(render.heights, vec![(320.0, 900.0), (728.0, 420.0)]);
        }
        assert!(
            from_tool_item(&item(
                "mcp__other__html_render",
                "completed",
                output.clone()
            ))
            .is_none()
        );
        assert!(from_tool_item(&item("mcp__t3-code__html_render", "inProgress", output)).is_none());
        let failed = json!({"isError": true, "htmlRender": {"attachmentId": "a", "title": "x", "height": 100}});
        assert!(from_tool_item(&item("mcp__t3-code__html_render", "completed", failed)).is_none());
    }

    /// OpenCode reports a script's calls as one, with what the script returned.
    #[test]
    fn a_page_that_a_script_returned_is_shown() {
        let page = json!({"attachmentId": "a-html", "title": "Sales", "height": 300});
        let output = json!({"htmlRender": page});
        let render = from_tool_item(&item("execute", "completed", output.clone()));
        assert_eq!(render.map(|page| page.title).as_deref(), Some("Sales"));
        assert!(from_tool_item(&item("execute", "failed", output.clone())).is_none());
        assert!(from_tool_item(&item("execute", "completed", json!({"rows": 2}))).is_none());
        let failed = json!({"isError": true, "htmlRender": page});
        assert!(from_tool_item(&item("execute", "completed", failed)).is_none());
        // Another server's tool that ends in the same word.
        assert!(from_tool_item(&item("mcp__db__execute", "completed", output)).is_none());
    }

    #[test]
    fn frames_fit_the_page_like_upstream() {
        let render = HtmlRender {
            attachment_id: "a".into(),
            title: "t".into(),
            height: 2000.0,
            heights: vec![(320.0, 900.0), (728.0, 420.0), (1000.0, 380.0)],
        };
        // Between two measured widths: the taller of the two.
        assert_eq!(render.frame_height(500.0, None), 900.0);
        assert_eq!(render.frame_height(728.0, None), 420.0);
        assert_eq!(render.frame_height(728.0, Some(450.0)), 450.0);
        // The agent asked for a scrolling frame: its height caps the page.
        let capped = HtmlRender {
            height: 300.0,
            ..render.clone()
        };
        assert_eq!(capped.frame_height(728.0, None), 300.0);
        // The page's own word wins: a frame shorter than its page takes the reader's scroll.
        assert_eq!(capped.frame_height(728.0, Some(449.2)), 450.0);
        assert_eq!(capped.frame_height(728.0, Some(12_000.0)), 12_000.0);
        assert_eq!(capped.frame_height(728.0, Some(90_000.0)), MAX_FIT_HEIGHT);
        // Never measured: the agent's height, or less once the page reports.
        let unmeasured = HtmlRender {
            heights: Vec::new(),
            ..capped
        };
        assert_eq!(unmeasured.frame_height(728.0, Some(10.0)), MIN_HEIGHT);
    }

    #[test]
    fn a_page_that_chases_its_frame_is_held() {
        let mut follower = HeightFollower::default();
        let heights = [400.0, 420.0, 400.0, 420.0, 400.0, 420.0];
        let given: Vec<f32> = (0..6)
            .map(|at| follower.follow(heights[at], at as f64 * 0.1))
            .collect();
        assert_eq!(given[..4], heights[..4]);
        assert_eq!(given[5], 420.0);
        assert_eq!(follower.follow(900.0, 9.0), 420.0);
    }

    #[test]
    fn a_page_that_grows_or_folds_is_followed() {
        let mut follower = HeightFollower::default();
        for at in 0..60 {
            let height = 400.0 + at as f32 * 40.0;
            assert_eq!(follower.follow(height, at as f64 * 0.02), height);
        }
        // A part opened and closed by hand, every other second.
        for at in 0..20 {
            let height = if at % 2 == 0 { 500.0 } else { 800.0 };
            assert_eq!(follower.follow(height, 10.0 + at as f64 * 2.0), height);
        }
    }
}
