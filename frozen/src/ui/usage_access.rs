//! Usage access (`components/usage/UsageAccessDialog.tsx`, `UsageAccessReads.tsx`,
//! `client-runtime/state/usageAccess.ts`): a server reads an agent's usage and its limits only
//! once the owner allowed that agent. Until each one has an answer, the Usage page is the
//! question; the answer is saved as the instance's `usageAccess`, which its card in Settings →
//! Providers changes later. A server that reads every agent without asking shows none of it.

use eframe::egui::{Pos2, Rect, Ui, Vec2};
use serde_json::{Value, json};

use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::widgets;

const WIDTH: f32 = 384.0; // max-w-sm
const ROW: f32 = 60.0;

/// An agent the owner has not answered for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Request {
    pub instance: String,
    pub driver: String,
}

/// `unansweredUsageAccessRequests`: the enabled agents whose limits, or whose part of `summary`,
/// wait for an answer. The live settings decide: a summary names those of when its scan began.
pub(crate) fn unanswered(
    summary: Option<&Value>,
    providers: &[Value],
    settings: &Value,
) -> Vec<Request> {
    // An answer rewrites the instance from its settings, so nothing is asked before they load.
    if !settings.is_object() {
        return Vec::new();
    }
    let asked = |id: &str| {
        summary
            .and_then(|s| s["accessRequests"].as_array())
            .is_some_and(|requests| requests.iter().any(|r| r["instanceId"] == id))
    };
    providers
        .iter()
        .filter(|p| p["enabled"] == true && !crate::model::is_retired(p))
        .filter_map(|p| {
            let id = p["instanceId"].as_str()?;
            let waits = p["usageLimits"]["needsUsageAccess"] == true || asked(id);
            let answered = settings["providerInstances"][id]["usageAccess"].is_string();
            (waits && !answered).then(|| Request {
                instance: id.to_owned(),
                driver: p["driver"].as_str().unwrap_or_default().to_owned(),
            })
        })
        .collect()
}

/// `withProviderUsageAccess`: the instance as saved, or a built-in one's first entry.
fn answered(saved: Value, driver: &str, allowed: bool) -> Value {
    let mut instance = if saved.is_object() {
        saved
    } else {
        json!({"driver": driver})
    };
    instance["usageAccess"] = json!(if allowed { "allowed" } else { "denied" });
    instance
}

/// `usageAccessReadsLabel`: what an answer lets the server read.
fn reads(driver: &str) -> &'static str {
    match driver {
        "claudeAgent" | "grok" | "antigravity" => "Session history and sign-in",
        "cursor" => "Account usage from Cursor",
        "opencode" => "Usage database and Go key",
        _ => "Session history",
    }
}

/// `UsageAccessReads`, for the agent's card in the settings; none for one whose usage no server
/// reads.
pub(crate) fn reads_in_full(driver: &str) -> Option<&'static str> {
    match driver {
        "claudeAgent" => Some(
            "Reads its session history, and its sign-in to match limits to your account and ask Anthropic for your reset credits.",
        ),
        "opencode" => {
            Some("Reads its usage database, and its Go key to ask OpenCode for your Go limits.")
        }
        "antigravity" => {
            Some("Reads its conversation history, and its sign-in to ask Google for your limits.")
        }
        "cursor" => {
            Some("Asks Grok Build for your account's usage, using the API key you gave Pluto.")
        }
        "codex" | "deepseekHarness" | "grok" | "kimiCode" | "mistralVibe" | "muse" | "pi"
        | "zcode" => Some("Reads its session history."),
        _ => None,
    }
}

impl App {
    /// Whether the server asks before it reads usage: an answer is saved, or one is awaited.
    pub(crate) fn server_asks_usage_access(&self) -> bool {
        let saved = self.state.config["settings"]["providerInstances"]
            .as_object()
            .is_some_and(|all| all.values().any(|i| i["usageAccess"].is_string()));
        saved
            || self
                .providers()
                .iter()
                .any(|p| p["usageLimits"]["needsUsageAccess"] == true)
            || self
                .usage
                .summaries
                .values()
                .any(|s| s.as_ref().is_ok_and(|s| s["accessRequests"].is_array()))
    }

    /// Saves an answer for each agent, then reads the usage again (`usage_access_saved`).
    pub(crate) fn answer_usage_access(&mut self, answers: &[(Request, bool)]) {
        for (request, allowed) in answers {
            let saved = self.saved_instance(&request.instance).unwrap_or_default();
            let before = saved["usageAccess"].clone();
            let instance = answered(saved, &request.driver, *allowed);
            self.usage
                .answering
                .insert(request.instance.clone(), before);
            self.mutate_provider_instance(json!({
                "operation": "upsert",
                "instanceId": request.instance,
                "instance": instance,
            }));
        }
        self.usage.summaries.clear();
        self.usage.declined.clear();
    }

    /// The server saved an instance, or could not: once it has every answer, what it read before
    /// is read again. An answer it refused is forgotten, so that the question comes back.
    pub(crate) fn usage_access_saved(&mut self, id: &str, error: Option<String>) {
        let Some(before) = self.usage.answering.remove(id) else {
            return;
        };
        if let Some(error) = error {
            let instances = &mut self.state.config["settings"]["providerInstances"];
            // One that this answer had made is gone already (`provider_instance_saved`).
            if let Some(instance) = instances.get_mut(id) {
                instance["usageAccess"] = before;
            }
            self.notify(
                crate::ui::toasts::Kind::Error,
                format!("Could not save usage access: {error}"),
            );
        }
        if self.usage.answering.is_empty() {
            self.usage.requested.clear();
            self.usage.summaries.clear();
        }
    }

    /// `UsageAccessQuestion`: the page's content until every agent listed has an answer. It is
    /// centered in `body`; returns its bottom edge, below `body`'s when it is taller.
    pub(crate) fn usage_access_question(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        requests: &[Request],
    ) -> f32 {
        let height = 28.0 + 44.0 + 20.0 + requests.len() as f32 * ROW + 20.0 + 32.0;
        let left = body.center().x - WIDTH / 2.0;
        let mut y = (body.center().y - height / 2.0).max(body.top() + 24.0);
        let muted = theme::muted_foreground();
        widgets::text(
            ui,
            Pos2::new(left, y),
            "Show agent usage?",
            font(20.0, Weight::SemiBold),
            theme::foreground(),
            28.0,
        );
        y += 32.0;
        for line in [
            "Pluto's server reads these from each agent, system-wide.",
            "Pick which agents to allow.",
        ] {
            widgets::text(
                ui,
                Pos2::new(left, y),
                line,
                font(14.0, Weight::Regular),
                muted,
                20.0,
            );
            y += 20.0;
        }
        y += 20.0;
        for request in requests {
            let row = Rect::from_min_size(Pos2::new(left, y), Vec2::new(WIDTH, ROW));
            self.paint_provider_mark(
                ui,
                &request.driver,
                Pos2::new(row.left(), row.center().y - 10.0),
                1.0,
            );
            let name = self.agent_name(request);
            let line = |top: f32| {
                Rect::from_min_max(
                    Pos2::new(row.left() + 32.0, row.top() + top),
                    Pos2::new(row.right() - 44.0, row.top() + top + 20.0),
                )
            };
            widgets::text_in(
                ui,
                line(10.0),
                &name,
                font(14.0, Weight::Medium),
                theme::foreground(),
            );
            widgets::text_in(
                ui,
                line(30.0),
                reads(&request.driver),
                font(12.0, Weight::Regular),
                muted,
            );
            let on = !self.usage.declined.contains(&request.instance);
            let id = format!("usage-access:{}", request.instance);
            if crate::ui::settings::switch(ui, row.right(), row.center().y, on, &id) {
                if on {
                    self.usage.declined.insert(request.instance.clone());
                } else {
                    self.usage.declined.remove(&request.instance);
                }
            }
            y += ROW;
        }
        y += 20.0;
        let any = requests
            .iter()
            .any(|r| !self.usage.declined.contains(&r.instance));
        let right = left + WIDTH;
        let allow = Rect::from_min_size(Pos2::new(right - 64.0, y), Vec2::new(64.0, 28.0));
        let label = "Don't allow";
        let width = widgets::outline_button_width(ui, false, label);
        let refuse = Rect::from_min_size(
            Pos2::new(allow.left() - 8.0 - width, y),
            Vec2::new(width, 28.0),
        );
        let refused = widgets::outline_button(
            ui,
            refuse,
            "usage-access-refuse",
            None,
            label,
            widgets::radius(theme::CONTROL_RADIUS as f32),
        )
        .clicked();
        let allowed =
            widgets::primary_button(ui, allow, "usage-access-allow", "Allow", any).clicked();
        if refused || allowed {
            let answers: Vec<(Request, bool)> = requests
                .iter()
                .map(|r| {
                    (
                        r.clone(),
                        allowed && !self.usage.declined.contains(&r.instance),
                    )
                })
                .collect();
            self.answer_usage_access(&answers);
        }
        allow.bottom()
    }

    fn agent_name(&self, request: &Request) -> String {
        self.providers()
            .iter()
            .find(|p| p["instanceId"] == request.instance.as_str())
            .and_then(|p| p["displayName"].as_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| crate::ui::usage::driver_label(&request.driver))
            .to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, driver: &str, needs: bool) -> Value {
        let mut agent = json!({"instanceId": id, "driver": driver, "enabled": true,
            "usageLimits": {"windows": []}});
        if needs {
            agent["usageLimits"]["needsUsageAccess"] = json!(true);
        }
        agent
    }

    fn ids(requests: &[Request]) -> Vec<&str> {
        requests.iter().map(|r| r.instance.as_str()).collect()
    }

    #[test]
    fn only_agents_without_an_answer_are_asked_about() {
        let mut off = agent("grok", "grok", true);
        off["enabled"] = json!(false);
        let providers = [
            agent("claudeAgent", "claudeAgent", true),
            agent("second", "claudeAgent", true),
            agent("codex", "codex", false),
            off,
            agent("cursor", "cursor", true),
        ];
        let settings = json!({"providerInstances": {"second": {"driver": "claudeAgent",
            "usageAccess": "denied"}}});
        assert_eq!(
            ids(&unanswered(None, &providers, &settings)),
            ["claudeAgent", "cursor"]
        );
        // The summary adds the agents whose history it left unread, never one that is gone.
        let summary = json!({"accessRequests": [{"instanceId": "codex"}, {"instanceId": "second"},
            {"instanceId": "removed"}]});
        assert_eq!(
            ids(&unanswered(Some(&summary), &providers, &settings)),
            ["claudeAgent", "codex", "cursor"]
        );
        assert!(unanswered(Some(&summary), &providers, &Value::Null).is_empty());
        // A server that does not ask.
        let older = json!({"buckets": []});
        assert!(unanswered(Some(&older), &[agent("codex", "codex", false)], &json!({})).is_empty());
    }

    #[test]
    fn grok_build_says_what_the_server_would_read() {
        assert_eq!(reads("cursor"), "Account usage from Cursor");
        assert_eq!(
            reads_in_full("cursor"),
            Some("Asks Grok Build for your account's usage, using the API key you gave Pluto.")
        );
        // The agent T3 retired left transcripts, which an answer still lets the server read.
        assert_eq!(reads_in_full("grok"), Some("Reads its session history."));
        // Signed out on an older server, it is not asked about.
        let mut signed_out = agent("grok", "grok", true);
        assert_eq!(
            ids(&unanswered(
                None,
                std::slice::from_ref(&signed_out),
                &json!({})
            )),
            ["grok"]
        );
        signed_out["auth"] = json!({"status": "unauthenticated"});
        assert!(unanswered(None, &[signed_out], &json!({})).is_empty());
    }

    #[test]
    fn an_answer_keeps_the_rest_of_the_instance_and_a_refused_one_is_asked_again() {
        let mut harness = egui_kittest::Harness::builder().build_eframe(|cc| {
            App::new(
                cc,
                crate::app::Options {
                    server: None,
                    token: None,
                    client_settings_path: None,
                    block_turn_starts: true,
                },
            )
        });
        let app = harness.state_mut();
        // Codex's settings are of before instances; Claude has none.
        app.state.config = json!({
            "settings": {
                "providers": {"codex": {"enabled": true, "homePath": "/x"}},
                "providerInstances": {},
            },
            "providers": [agent("claudeAgent", "claudeAgent", true), agent("codex", "codex", true)],
        });
        let waiting = |app: &App| unanswered(None, app.providers(), &app.state.config["settings"]);
        let requests = waiting(app);
        assert_eq!(ids(&requests), ["claudeAgent", "codex"]);
        app.usage.requested.insert("usage-summary:before".into());
        app.answer_usage_access(&[(requests[0].clone(), false), (requests[1].clone(), true)]);
        assert_eq!(
            app.state.config["settings"]["providerInstances"],
            json!({
                "claudeAgent": {"driver": "claudeAgent", "usageAccess": "denied"},
                "codex": {"driver": "codex", "enabled": true, "config": {"homePath": "/x"},
                    "usageAccess": "allowed"},
            })
        );
        assert!(waiting(app).is_empty());
        app.usage_access_saved("codex", None);
        assert!(
            !app.usage.requested.is_empty(),
            "Claude's answer is not saved yet"
        );
        app.usage_access_saved("claudeAgent", Some("offline".into()));
        assert!(app.usage.requested.is_empty());
        assert_eq!(ids(&waiting(app)), ["claudeAgent"]);
    }
}
