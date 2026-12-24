//! Usage access (`client-runtime/state/usageAccess.ts`): a server reads an agent's usage and its
//! limits only once the owner allowed that agent. The answer is saved as the instance's
//! `usageAccess`. A server that reads every agent without asking shows none of it.

use serde_json::{Value, json};

use crate::model::is_retired;

/// An agent the owner has not answered for.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub instance: String,
    pub driver: String,
}

/// `unansweredUsageAccessRequests`: the enabled agents whose limits, or whose part of `summary`,
/// wait for an answer. The live settings decide: a summary names those of when its scan began.
pub fn unanswered(summary: Option<&Value>, providers: &[Value], settings: &Value) -> Vec<Request> {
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
        .filter(|p| p["enabled"] == true && !is_retired(p))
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
pub fn answered(saved: Value, driver: &str, allowed: bool) -> Value {
    let mut instance = if saved.is_object() {
        saved
    } else {
        json!({"driver": driver})
    };
    instance["usageAccess"] = json!(if allowed { "allowed" } else { "denied" });
    instance
}

/// `usageAccessReadsLabel`: what an answer lets the server read.
pub fn reads(driver: &str) -> &'static str {
    match driver {
        "claudeAgent" | "grok" | "antigravity" => "Session history and sign-in",
        "cursor" => "Account usage from Cursor",
        "opencode" => "Usage database and Go key",
        _ => "Session history",
    }
}

/// `DEFAULT_DISABLED_PROVIDER_DRIVERS` (contracts `settings.ts`): built-in
/// drivers that stay off until the user turns them on.
pub const DEFAULT_DISABLED_DRIVERS: [&str; 10] = [
    "cursor",
    "muse",
    "kimiCode",
    "deepseekHarness",
    "mistralVibe",
    "zcode",
    "ollama",
    "pi",
    "opencode",
    "antigravity",
];

/// The instance `id` as an edit of it saves it: its entry in `settings`, or, for a driver's
/// default one, the entry made of the settings it had before instances.
pub fn saved_instance(settings: &Value, id: &str) -> Option<Value> {
    let entry = settings["providerInstances"].get(id).cloned();
    entry.or_else(|| {
        let mut config = settings["providers"][id].as_object()?.clone();
        let enabled = config
            .remove("enabled")
            .unwrap_or_else(|| json!(!DEFAULT_DISABLED_DRIVERS.contains(&id)));
        Some(json!({"driver": id, "enabled": enabled, "config": config}))
    })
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

    #[test]
    fn only_agents_without_an_answer_are_asked_about() {
        let ids = |requests: &[Request]| -> Vec<String> {
            requests.iter().map(|r| r.instance.clone()).collect()
        };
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
    fn a_signed_out_retired_agent_is_not_asked_about() {
        let mut signed_out = agent("grok", "grok", true);
        let asked = unanswered(None, std::slice::from_ref(&signed_out), &json!({}));
        assert_eq!(asked.len(), 1);
        signed_out["auth"] = json!({"status": "unauthenticated"});
        assert!(unanswered(None, &[signed_out], &json!({})).is_empty());
    }

    #[test]
    fn an_agent_off_by_default_stays_off_when_saved() {
        let settings = json!({"providers": {"cursor": {"apiKey": "x"}, "codex": {}}});
        let enabled = |id: &str| saved_instance(&settings, id).map(|i| i["enabled"].clone());
        assert_eq!(enabled("cursor"), Some(json!(false)));
        assert_eq!(enabled("codex"), Some(json!(true)));
        assert_eq!(reads("cursor"), "Account usage from Cursor");
    }

    #[test]
    fn an_instance_is_saved_from_what_it_was() {
        let settings = json!({
            "providers": {"codex": {"enabled": false, "homePath": "/x"}, "grok": {}},
            "providerInstances": {"work": {"driver": "codex", "displayName": "Work"},
                "grok": {"driver": "grok", "enabled": true}},
        });
        assert_eq!(
            saved_instance(&settings, "work"),
            Some(json!({"driver": "codex", "displayName": "Work"}))
        );
        assert_eq!(
            saved_instance(&settings, "codex"),
            Some(json!({"driver": "codex", "enabled": false, "config": {"homePath": "/x"}}))
        );
        // Its entry goes before the settings of before instances.
        assert_eq!(
            saved_instance(&settings, "grok"),
            Some(json!({"driver": "grok", "enabled": true}))
        );
        for settings in [
            &settings,
            &json!({}),
            &Value::Null,
            &json!({"providers": 3}),
        ] {
            assert_eq!(saved_instance(settings, "claudeAgent"), None);
        }
    }
}
