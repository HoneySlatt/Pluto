//! The models the server offers (`config.providers`), as the model sheet
//! lists them, after the desktop's `pickers.rs`: the ready, enabled
//! instances with their models; Ollama in chats only, its OpenCode companion
//! shown as Ollama in code. The sheet's Effort is the model's first select
//! trait (`TraitsPicker`), written like the desktop's traits menu.

use pluto_core::model::ModelSelection;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    pub instance_id: String,
    /// The driver whose mark shows (`ollama` for the OpenCode companion).
    pub driver: String,
    pub name: String,
    pub models: Vec<(String, String)>,
}

/// `is_ollama_companion`: the OpenCode instance beside an Ollama one.
fn ollama_companion(providers: &[Value], provider: &Value) -> bool {
    provider["driver"] == "opencode"
        && provider["instanceId"]
            .as_str()
            .and_then(|id| id.strip_suffix("_code"))
            .is_some_and(|base| {
                providers
                    .iter()
                    .any(|p| p["instanceId"] == base && p["driver"] == "ollama")
            })
}

/// The instances a chat (or a code thread) can pick, their models by label.
pub fn providers(all: &[Value], chat: bool) -> Vec<Provider> {
    let mut out = Vec::new();
    for provider in all {
        if provider["enabled"] == false
            || provider["status"] != "ready"
            || pluto_core::model::is_retired(provider)
        {
            continue;
        }
        let companion = ollama_companion(all, provider);
        let driver = provider["driver"].as_str().unwrap_or_default();
        if (chat && companion) || (!chat && driver == "ollama") {
            continue;
        }
        let instance_id = provider["instanceId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let models: Vec<(String, String)> = provider["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["isLegacy"] != true)
            .filter_map(|m| {
                let slug = m["slug"].as_str()?.to_owned();
                let label = m["displayName"]
                    .as_str()
                    .or(m["name"].as_str())
                    .unwrap_or(&slug)
                    .to_owned();
                Some((slug, label))
            })
            .collect();
        if models.is_empty() {
            continue;
        }
        let name = if companion {
            "Ollama".to_owned()
        } else {
            provider["displayName"]
                .as_str()
                .unwrap_or(&instance_id)
                .to_owned()
        };
        out.push(Provider {
            instance_id,
            driver: if companion {
                "ollama".into()
            } else {
                driver.to_owned()
            },
            name,
            models,
        });
    }
    out
}

fn model_entry<'a>(all: &'a [Value], selection: &ModelSelection) -> Option<&'a Value> {
    all.iter()
        .find(|p| p["instanceId"] == selection.instance_id.as_str())?["models"]
        .as_array()?
        .iter()
        .find(|m| m["slug"] == selection.model.as_str())
}

/// A model in a list (the model sheet, Settings' and a project's defaults,
/// the task editor), `checked` when it is the current one.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ModelOption {
    pub instance_id: String,
    pub slug: String,
    pub label: String,
    pub checked: bool,
}

/// A provider instance and its models, with its mark (`mark_png`).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ModelGroup {
    pub instance_id: String,
    pub name: String,
    pub mark: Option<String>,
    pub models: Vec<ModelOption>,
}

/// The models a chat (or a code thread) can pick, by provider, `current`
/// checked.
pub fn model_groups(
    all: &[Value],
    chat: bool,
    current: Option<&ModelSelection>,
) -> Vec<ModelGroup> {
    providers(all, chat)
        .into_iter()
        .map(|provider| ModelGroup {
            mark: mark(&provider.driver).map(str::to_owned),
            models: provider
                .models
                .iter()
                .map(|(slug, label)| ModelOption {
                    instance_id: provider.instance_id.clone(),
                    checked: current
                        .is_some_and(|c| c.instance_id == provider.instance_id && &c.model == slug),
                    slug: slug.clone(),
                    label: label.clone(),
                })
                .collect(),
            instance_id: provider.instance_id,
            name: provider.name,
        })
        .collect()
}

/// `NEW_THREAD_WORKSPACES`: value, label, detail.
pub const WORKSPACES: [(&str, &str, &str); 2] = [
    (
        "local",
        "Local checkout",
        "Work in the project’s own folder",
    ),
    (
        "worktree",
        "New worktree",
        "A fresh branch in its own folder",
    ),
];

/// The model's label and its instance's mark.
pub fn label(all: &[Value], selection: &ModelSelection) -> (String, String) {
    let label = model_entry(all, selection)
        .and_then(|m| m["displayName"].as_str().or(m["name"].as_str()))
        .map(str::to_owned)
        .unwrap_or_else(|| selection.model.clone());
    let driver = all
        .iter()
        .find(|p| p["instanceId"] == selection.instance_id.as_str())
        .map(|p| {
            if ollama_companion(all, p) {
                "ollama".to_owned()
            } else {
                p["driver"].as_str().unwrap_or_default().to_owned()
            }
        })
        .unwrap_or_default();
    (label, driver)
}

/// The first ready model, when nothing else picks one.
pub fn first_model(all: &[Value], chat: bool) -> ModelSelection {
    providers(all, chat)
        .into_iter()
        .next()
        .and_then(|p| {
            p.models.first().map(|(slug, _)| ModelSelection {
                instance_id: p.instance_id.clone(),
                model: slug.clone(),
                options: None,
            })
        })
        .unwrap_or_default()
}

/// A selection from a `defaultModelSelection`-like value, when it names a
/// model.
pub fn selection(value: &Value) -> Option<ModelSelection> {
    serde_json::from_value::<ModelSelection>(value.clone())
        .ok()
        .filter(|s| !s.model.is_empty())
}

/// A select trait: its id, options (id, label) and current option id.
pub type Trait = (String, Vec<(String, String)>, String);

/// The model's effort trait.
pub fn effort(all: &[Value], selection: &ModelSelection) -> Option<Trait> {
    let descriptor = model_entry(all, selection)?["capabilities"]["optionDescriptors"]
        .as_array()?
        .iter()
        .find(|d| d["type"] == "select")?;
    let id = descriptor["id"].as_str()?.to_owned();
    let options: Vec<(String, String)> = descriptor["options"]
        .as_array()?
        .iter()
        .filter_map(|o| {
            Some((
                o["id"].as_str()?.to_owned(),
                o["label"].as_str().unwrap_or_default().to_owned(),
            ))
        })
        .collect();
    let chosen = selection
        .options
        .as_ref()
        .and_then(|o| match o {
            Value::Array(list) => list
                .iter()
                .find(|e| e["id"] == id.as_str())
                .map(|e| &e["value"]),
            _ => o.get(&id),
        })
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            descriptor["currentValue"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| {
                    options
                        .iter()
                        .zip(descriptor["options"].as_array()?.iter())
                        .find(|(_, o)| o["isDefault"] == true)
                        .map(|((id, _), _)| id.clone())
                })
        })
        .unwrap_or_default();
    Some((id, options, chosen))
}

/// The selection with trait `id` set to `value`.
pub fn with_option(selection: &ModelSelection, id: &str, value: &str) -> ModelSelection {
    let mut next = selection.clone();
    next.options = Some(match next.options.take() {
        Some(Value::Array(mut list)) => {
            match list.iter_mut().find(|o| o["id"] == id) {
                Some(entry) => entry["value"] = json!(value),
                None => list.push(json!({"id": id, "value": value})),
            }
            Value::Array(list)
        }
        Some(mut map) if map.is_object() => {
            map[id] = json!(value);
            map
        }
        _ => json!({ id: value }),
    });
    next
}

/// The selection as sent on the wire.
pub fn wire(selection: &ModelSelection) -> Value {
    let mut model = json!({"instanceId": selection.instance_id, "model": selection.model});
    if let Some(options) = &selection.options {
        model["options"] = options.clone();
    }
    model
}

/// `RUNTIME_MODES` (`pickers.rs`): value, label, icon, description.
pub const ACCESS: [(&str, &str, &str, &str); 4] = [
    (
        "approval-required",
        "Supervised",
        "lock",
        "Ask before commands and file changes.",
    ),
    (
        "auto-accept-edits",
        "Auto-accept edits",
        "pen-line",
        "Auto-approve edits, ask before other actions.",
    ),
    (
        "auto",
        "Auto",
        "sparkles",
        "Supported providers approve routine actions; others still ask.",
    ),
    (
        "full-access",
        "Full access",
        "lock-open",
        "Allow commands and edits without prompts.",
    ),
];

pub fn access(mode: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    ACCESS
        .iter()
        .find(|a| a.0 == mode)
        .copied()
        .unwrap_or(ACCESS[3])
}

/// A driver's mark (`provider_icon`), or a usage source's (`claude`,
/// `codex`, ...): the name of its bundled SVG (`images::mark`).
pub fn mark(driver: &str) -> Option<&'static str> {
    Some(match driver {
        "claudeAgent" | "claude" => "claude",
        "codex" => "openai",
        "kimiCode" | "kimi" => "provider-kimi-dark",
        "deepseekHarness" => "provider-deepseek",
        "mistralVibe" | "vibe" | "mistral" => "provider-mistral-vibe",
        "ollama" => "provider-ollama",
        "zcode" => "provider-zcode",
        "cursor" => "provider-cursor",
        "grok" => "provider-grok",
        "opencode" => "opencode",
        "gemini" => "provider-gemini",
        "pi" => "provider-pi",
        "copilot" => "provider-copilot",
        _ => return None,
    })
}

/// The name of a driver, or of a usage source, which has some names of its own.
pub fn driver_label(driver: &str) -> String {
    let driver = match driver {
        "claude" => "claudeAgent",
        "kimi" => "kimiCode",
        "vibe" => "mistralVibe",
        "gemini" => return "Gemini".into(),
        driver => driver,
    };
    pluto_core::agent_names::driver_label(driver).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Vec<Value> {
        vec![
            json!({"instanceId": "claude", "driver": "claudeAgent", "status": "ready", "displayName": "Claude",
                "models": [{"slug": "opus", "name": "Opus 5.5", "capabilities": {"optionDescriptors": [
                    {"id": "effort", "type": "select", "options": [
                        {"id": "low", "label": "Low"}, {"id": "high", "label": "High", "isDefault": true}]}]}}]}),
            json!({"instanceId": "ollama", "driver": "ollama", "status": "ready", "models": [{"slug": "q"}]}),
            json!({"instanceId": "ollama_code", "driver": "opencode", "status": "ready", "models": [{"slug": "q"}]}),
            json!({"instanceId": "off", "driver": "codex", "status": "ready", "enabled": false, "models": [{"slug": "g"}]}),
            json!({"instanceId": "cursor", "driver": "cursor", "status": "ready", "models": [{"slug": "c"}]}),
        ]
    }

    #[test]
    fn grok_build_is_offered_and_the_agent_t3_retired_only_where_it_still_runs() {
        let grok = |fields: Value| {
            let mut grok = json!({"instanceId": "grok", "driver": "grok", "status": "ready",
                "models": [{"slug": "g"}]});
            for (key, value) in fields.as_object().expect("the fields") {
                grok[key] = value.clone();
            }
            grok
        };
        let offered = |grok: Value| -> Vec<String> {
            let all = [config().pop().expect("Grok Build"), grok];
            let groups = model_groups(&all, false, None);
            groups.into_iter().map(|group| group.instance_id).collect()
        };
        // An older server: signed in, or saying less of it.
        assert_eq!(offered(grok(json!({}))), ["cursor", "grok"]);
        let runs = json!({"enabled": true, "installed": true, "auth": {"status": "unknown"}});
        assert_eq!(offered(grok(runs)), ["cursor", "grok"]);
        for gone in [
            json!({"availability": "unavailable"}),
            json!({"installed": false}),
            json!({"auth": {"status": "unauthenticated"}}),
        ] {
            assert_eq!(offered(grok(gone.clone())), ["cursor"], "{gone}");
        }
        assert_eq!(driver_label("cursor"), "Grok Build");
        assert_eq!(driver_label("grok"), "Grok Build (legacy ACP)");
    }

    #[test]
    fn drivers_and_usage_sources_have_the_names_of_the_desktop() {
        for (known, name) in [
            ("claudeAgent", "Claude"),
            ("antigravity", "Antigravity"),
            ("kiro", "Kiro"),
            ("muse", "Muse Code"),
            ("pi", "Pi"),
            ("acpRegistry", "ACP Registry"),
            ("fx", "fx"),
            // Usage sources, which are no drivers.
            ("claude", "Claude"),
            ("kimi", "Kimi Code"),
            ("vibe", "Mistral Vibe"),
            ("gemini", "Gemini"),
            ("of a later server", "of a later server"),
        ] {
            assert_eq!(driver_label(known), name, "{known}");
        }
    }

    #[test]
    fn chats_take_ollama_and_code_its_companion() {
        let all = config();
        let chat: Vec<String> = providers(&all, true)
            .into_iter()
            .map(|p| p.instance_id)
            .collect();
        let code: Vec<(String, String)> = providers(&all, false)
            .into_iter()
            .map(|p| (p.instance_id, p.driver))
            .collect();
        assert_eq!(chat, ["claude", "ollama", "cursor"]);
        assert_eq!(
            code,
            [
                ("claude".into(), "claudeAgent".into()),
                ("ollama_code".into(), "ollama".into()),
                ("cursor".into(), "cursor".into())
            ]
        );
    }

    #[test]
    fn deepseek_is_available_in_code_and_chat_with_its_model_options() {
        let all = vec![json!({
            "instanceId": "deepseek_work",
            "driver": "deepseekHarness",
            "displayName": "DeepSeek Harness",
            "enabled": true,
            "status": "ready",
            "models": [{
                "slug": "deepseek-official/deepseek-flash",
                "name": "DeepSeek Flash (API)",
                "capabilities": {"optionDescriptors": [{
                    "id": "reasoningEffort", "type": "select", "currentValue": "high",
                    "options": [{"id": "high", "label": "High"}, {"id": "max", "label": "Max"}]
                }]}
            }]
        })];
        let selection = ModelSelection {
            instance_id: "deepseek_work".into(),
            model: "deepseek-official/deepseek-flash".into(),
            options: None,
        };
        for chat in [false, true] {
            let groups = model_groups(&all, chat, Some(&selection));
            assert_eq!(groups.len(), 1);
            assert_eq!(groups[0].mark.as_deref(), Some("provider-deepseek"));
            assert_eq!(groups[0].name, "DeepSeek Harness");
            assert_eq!(groups[0].models[0].label, "DeepSeek Flash (API)");
            assert!(groups[0].models[0].checked);
        }
        let max = with_option(&selection, "reasoningEffort", "max");
        assert_eq!(effort(&all, &max).unwrap().2, "max");
        assert_eq!(wire(&max)["options"]["reasoningEffort"], "max");
    }

    #[test]
    fn effort_reads_and_writes_the_first_select() {
        let all = config();
        let opus = ModelSelection {
            instance_id: "claude".into(),
            model: "opus".into(),
            options: None,
        };
        let (id, options, chosen) = effort(&all, &opus).unwrap();
        assert_eq!(
            (id.as_str(), options.len(), chosen.as_str()),
            ("effort", 2, "high")
        );
        let low = with_option(&opus, "effort", "low");
        assert_eq!(effort(&all, &low).unwrap().2, "low");
        assert_eq!(wire(&low)["options"]["effort"], "low");
    }
}
