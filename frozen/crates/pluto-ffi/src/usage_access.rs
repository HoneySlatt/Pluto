//! Usage access (`pluto_core::usage_access`, after the desktop's
//! `usage_access.rs`): until the owner answers for each agent the server asks
//! about, the Usage page is the question.

use pluto_core::usage_access::{self, Request};
use serde_json::{Value, json};

use crate::session::{NOT_CONNECTED, Session};
use crate::{Core, catalog, usage};

/// An answer's request key, before the instance.
const KEY: &str = "usage-access:";

/// An agent whose usage waits for the owner's permission.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct UsageRequest {
    pub instance: String,
    pub name: String,
    /// Its mark (`mark_png`).
    pub mark: Option<String>,
    /// What allowing it lets the server read.
    pub reads: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct UsageAnswer {
    pub instance: String,
    pub allowed: bool,
}

/// The agents to ask about, for a page that shows `summary` or, without one,
/// the limits.
pub fn waiting(session: &Session, summary: Option<&Value>) -> Vec<UsageRequest> {
    usage_access::unanswered(summary, session.providers(), session.settings())
        .into_iter()
        .filter(|request| !session.usage_answers.contains_key(&request.instance))
        .map(|request| request_view(session.providers(), request))
        .collect()
}

fn request_view(providers: &[Value], request: Request) -> UsageRequest {
    let provider = providers
        .iter()
        .find(|p| p["instanceId"] == request.instance.as_str());
    let name = provider
        .and_then(|p| p["displayName"].as_str())
        .map(str::trim)
        .filter(|name| !name.is_empty());
    UsageRequest {
        name: name.map_or_else(|| catalog::driver_label(&request.driver), str::to_owned),
        mark: catalog::mark(&request.driver).map(str::to_owned),
        reads: usage_access::reads(&request.driver).to_owned(),
        instance: request.instance,
    }
}

/// What a provider that reports no limits says, by the owner's answer.
pub fn no_limits(provider: &Value, settings: &Value) -> &'static str {
    let instance = provider["instanceId"].as_str().unwrap_or_default();
    let answer = &settings["providerInstances"][instance]["usageAccess"];
    match answer.as_str() {
        _ if provider["usageLimits"]["needsUsageAccess"] != true => "No limits reported.",
        Some("denied") => "Usage access is off. Settings → Providers turns it on, on the computer.",
        _ => "Reading limits…",
    }
}

impl Session {
    fn save_usage_access(&mut self, answer: &UsageAnswer) {
        let id = &answer.instance;
        // An agent removed since the question must not be saved back.
        let provider = self.providers().iter().find(|p| p["instanceId"] == *id);
        let Some(driver) = provider.map(|p| p["driver"].as_str().unwrap_or_default()) else {
            return;
        };
        let saved = usage_access::saved_instance(self.settings(), id).unwrap_or_default();
        let instance = usage_access::answered(saved, driver, answer.allowed);
        self.usage_answers.insert(id.clone(), instance.clone());
        let key = format!("{KEY}{id}");
        self.request(
            key.clone(),
            "server.updateSettings",
            json!({"patch": {}, "providerInstanceMutation": {
                "operation": "upsert", "instanceId": id, "instance": instance}}),
        );
        if !self.waiting(&key) {
            self.usage_access_saved(&key, Some(NOT_CONNECTED));
        }
    }

    /// The server saved the answer under `key`, or did not, which is said and
    /// asked again. Once every answer is in, what was read before them is out
    /// of date. False for another key.
    pub fn usage_access_saved(&mut self, key: &str, error: Option<&str>) -> bool {
        let Some(id) = key.strip_prefix(KEY) else {
            return false;
        };
        let Some(instance) = self.usage_answers.remove(id) else {
            return true;
        };
        if let Some(error) = error {
            self.show_toast(format!("Could not save usage access: {error}"));
        } else if let Some(settings) = self.state.config["settings"].as_object_mut() {
            // Before the server's settings say so.
            let instances = settings.entry("providerInstances").or_insert(json!({}));
            if let Some(instances) = instances.as_object_mut() {
                instances.insert(id.to_owned(), instance);
            }
        }
        if self.usage_answers.is_empty() {
            self.ask_again(usage::SUMMARY);
        }
        true
    }
}

#[uniffi::export]
impl Core {
    /// Saves the owner's answers, each in its agent's settings.
    pub fn answer_usage_access(&self, answers: Vec<UsageAnswer>) {
        self.update(|app, _| {
            let session = &mut app.session;
            for answer in &answers {
                session.save_usage_access(answer);
            }
            if !session.usage_answers.is_empty() {
                // What the page shows next is not what was read without them.
                session.forget(usage::SUMMARY);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::session::fake_server::{Server, core, online_with, silent};
    use crate::usage::UsageSummary;

    fn agent(id: &str, driver: &str, needs: bool) -> Value {
        let mut agent = json!({"instanceId": id, "driver": driver, "enabled": true,
            "installed": true, "status": "ready", "usageLimits": {"windows": []}});
        if needs {
            agent["usageLimits"]["needsUsageAccess"] = json!(true);
        }
        agent
    }

    /// Codex's settings are of before instances; Claude has none.
    fn config() -> Value {
        let mut claude = agent("claudeAgent", "claudeAgent", true);
        claude["displayName"] = json!(" ");
        let mut codex = agent("codex", "codex", true);
        codex["displayName"] = json!("Codex at work");
        json!({"settings": {"providers": {"codex": {"enabled": true, "homePath": "/x"}},
            "providerInstances": {}}, "providers": [claude, codex, agent("pi", "pi", false)]})
    }

    fn answer(core: &Core, answers: &[(&str, bool)]) {
        let answers = answers.iter().map(|(instance, allowed)| UsageAnswer {
            instance: (*instance).to_owned(),
            allowed: *allowed,
        });
        core.answer_usage_access(answers.collect());
    }

    fn asked(core: &Core) -> Vec<String> {
        let requests = core.usage_requests(None, "UTC".into());
        requests.into_iter().map(|r| r.instance).collect()
    }

    fn saved(core: &Core) -> Value {
        let app = core.hub.lock();
        app.session.settings()["providerInstances"].clone()
    }

    #[test]
    fn an_agent_whose_usage_waits_is_asked_about() {
        let core = core();
        let _server = online_with(&core, config());
        let requests = core.usage_requests(None, "UTC".into());
        assert_eq!(
            requests,
            [
                UsageRequest {
                    instance: "claudeAgent".into(),
                    name: "Claude".into(),
                    mark: Some("claude".into()),
                    reads: "Session history and sign-in".into(),
                },
                UsageRequest {
                    instance: "codex".into(),
                    name: "Codex at work".into(),
                    mark: Some("openai".into()),
                    reads: "Session history".into(),
                },
            ]
        );
        // The present server never asks, and nothing is asked before the
        // settings came.
        for config in [
            json!({"settings": {}, "providers": [agent("codex", "codex", false)]}),
            json!({"providers": [agent("codex", "codex", true)]}),
            json!({"settings": "later", "providers": [agent("codex", "codex", true)]}),
        ] {
            let core = crate::session::fake_server::core();
            let _server = online_with(&core, config);
            assert_eq!(asked(&core), [""; 0]);
        }
    }

    #[test]
    fn an_answer_is_saved_and_keeps_the_rest_of_the_instance() {
        let core = core();
        let server = online_with(&core, config());
        answer(&core, &[("claudeAgent", false), ("codex", true)]);
        let claude = json!({"driver": "claudeAgent", "usageAccess": "denied"});
        let codex = json!({"driver": "codex", "enabled": true, "config": {"homePath": "/x"},
            "usageAccess": "allowed"});
        let sent: Vec<_> = server
            .requests()
            .into_iter()
            .map(|(_, method, payload)| (method, payload))
            .collect();
        let upsert = |id: &str, instance: &Value| {
            let mutation = json!({"operation": "upsert", "instanceId": id, "instance": instance});
            let payload = json!({"patch": {}, "providerInstanceMutation": mutation});
            ("server.updateSettings", payload)
        };
        assert_eq!(
            sent,
            [upsert("claudeAgent", &claude), upsert("codex", &codex)]
        );
        // Not asked again while they are saved, nor before the server's
        // settings say they are.
        assert_eq!(asked(&core), [""; 0]);
        for id in ["claudeAgent", "codex"] {
            server.replies(&core, &format!("{KEY}{id}"), Ok(json!({})));
        }
        assert_eq!(asked(&core), [""; 0]);
        assert_eq!(saved(&core), json!({"claudeAgent": claude, "codex": codex}));
        // An agent the server does not know is not written.
        answer(&core, &[("removed", true)]);
        assert_eq!(server.requests(), []);
    }

    #[test]
    fn a_refused_answer_is_asked_again() {
        let core = core();
        let server = online_with(&core, config());
        answer(&core, &[("claudeAgent", true), ("codex", true)]);
        let keys: Vec<String> = server.requests().into_iter().map(|r| r.0).collect();
        server.replies(&core, &keys[0], Err("Read-only settings"));
        assert_eq!(asked(&core), ["claudeAgent"]);
        assert_eq!(
            core.shell().toast.unwrap().text,
            "Could not save usage access: Read-only settings"
        );
        // A drop before the receipt: asked again until the server's settings
        // come back.
        server.hangs_up(&core);
        assert_eq!(asked(&core), ["claudeAgent", "codex"]);
        // Offline, nothing is saved and nothing changes.
        core.dismiss_toast(core.shell().toast.unwrap().serial);
        answer(&core, &[("codex", true)]);
        assert_eq!(asked(&core), ["claudeAgent", "codex"]);
        assert!(core.shell().toast.unwrap().text.contains(NOT_CONNECTED));
    }

    #[test]
    fn an_answer_on_its_way_when_the_connection_is_replaced_is_asked_again() {
        // The app opened again while its service kept the process.
        let (_server, address) = silent();
        let core = core();
        let _online = online_with(&core, config());
        answer(&core, &[("claudeAgent", true)]);
        assert_eq!(asked(&core), ["codex"]);
        core.connect(address, "token".into(), true);
        assert_eq!(asked(&core), ["claudeAgent", "codex"]);
        assert!(core.hub.lock().session.usage_answers.is_empty());
    }

    /// The period's summary requests sent.
    fn summaries(server: &Server) -> Vec<String> {
        let sent = server.requests().into_iter();
        sent.filter(|request| request.1 == "server.getUsageSummary")
            .map(|request| request.0)
            .collect()
    }

    #[test]
    fn a_summary_asks_for_what_it_left_out_and_is_read_again_once_answered() {
        let core = core();
        let mut config = config();
        // Claude alone waits, and only the summary says so.
        config["providers"] = json!([agent("claudeAgent", "claudeAgent", false)]);
        let server = online_with(&core, config);
        let zone = || "UTC".to_owned();
        let period = 1;
        core.usage_open();
        core.usage_follow(period, zone());
        let first = summaries(&server);
        assert_eq!(first.len(), 1);
        let summary = |requests: Value| {
            json!({"contractVersion": 6, "sources": [], "buckets": [],
                "accessRequests": requests})
        };
        let waiting = summary(json!([{"instanceId": "claudeAgent"}, {"instanceId": "gone"}]));
        server.replies(&core, &first[0], Ok(waiting));
        let asked = || core.usage_requests(Some(period), zone());
        assert_eq!(asked().len(), 1);
        assert_eq!(asked()[0].instance, "claudeAgent");
        // The limits do not wait for it.
        assert_eq!(core.usage_requests(None, zone()), []);

        answer(&core, &[("claudeAgent", true)]);
        let shown = || core.usage_summary(period, false, zone());
        assert_eq!(shown(), UsageSummary::Loading);
        // The server reads by the settings it holds: not before they are saved.
        core.usage_follow(period, zone());
        let sent = server.requests();
        assert_eq!(sent.len(), 1);
        server.replies(&core, &sent[0].0, Ok(json!({})));
        core.usage_follow(period, zone());
        let again = summaries(&server);
        assert_eq!(again.len(), 1);
        server.replies(&core, &again[0], Ok(summary(json!([]))));
        assert!(matches!(shown(), UsageSummary::Ready { .. }));
        assert_eq!(asked(), []);
        // Followed again at every change of the page: asked once.
        core.usage_follow(period, zone());
        assert_eq!(summaries(&server), [""; 0]);
    }

    #[test]
    fn limits_say_when_the_owner_refused_them() {
        let core = core();
        let mut config = config();
        config["settings"]["providerInstances"] = json!({
            "claudeAgent": {"driver": "claudeAgent", "usageAccess": "denied"},
            "codex": {"driver": "codex", "usageAccess": "allowed"}});
        let _server = online_with(&core, config);
        let notes: Vec<_> = core
            .usage_limits()
            .into_iter()
            .map(|card| card.note)
            .collect();
        assert!(notes[0].contains("Usage access is off"), "{notes:?}");
        // Just allowed: the server reads them now.
        assert_eq!(notes[1], "Reading limits…");
        assert_eq!(notes[2], "No limits reported.");
    }
}
