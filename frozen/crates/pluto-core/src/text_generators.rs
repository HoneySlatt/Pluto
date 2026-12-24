//! The text generators of an environment (T3's `textGenerators.ts`): the APIs that write titles,
//! branch names, commit and pull request texts without starting an agent.
//!
//! The settings are read as the server wrote them, in raw JSON. What this version does not know in
//! one, its service or a field, is named for the interface and goes back untouched. A selection
//! names a generator by the same id as a provider's instance, and the generator comes first.

mod draft;

use serde_json::{Map, Value, json};
use url::Url;

pub use crate::mcp_servers::{is_on, switched};
pub use draft::{Draft, Problem};

/// The protocol a generator speaks (`TextGeneratorKind`).
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    OpenAiCompatible,
    Anthropic,
    /// Another one, by its name, empty when it has none.
    Unknown(String),
}

const OPENAI_COMPATIBLE: &str = "openaiCompatible";
const ANTHROPIC: &str = "anthropic";

/// A service that the form offers (`TextGeneratorPreset`).
pub struct Preset {
    /// The first id tried for a new generator.
    pub id: &'static str,
    pub label: &'static str,
    pub kind: &'static str,
    /// Empty for a server of the user's own, whose address the form asks for.
    pub base_url: &'static str,
}

/// `TEXT_GENERATOR_PRESETS`.
pub const PRESETS: [Preset; 4] = [
    Preset {
        id: "openai",
        label: "OpenAI",
        kind: OPENAI_COMPATIBLE,
        base_url: "https://api.openai.com/v1",
    },
    Preset {
        id: "openrouter",
        label: "OpenRouter",
        kind: OPENAI_COMPATIBLE,
        base_url: "https://openrouter.ai/api/v1",
    },
    Preset {
        id: "anthropic",
        label: "Anthropic",
        kind: ANTHROPIC,
        base_url: "https://api.anthropic.com/v1",
    },
    Preset {
        id: "custom",
        label: "Custom (OpenAI-compatible)",
        kind: OPENAI_COMPATIBLE,
        base_url: "",
    },
];

/// The service a generator reaches, which picks its mark (`textGeneratorBrand`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Brand {
    OpenAi,
    OpenRouter,
    Anthropic,
    Ollama,
    Other,
}

/// The environment's generators by id; none from a server that has no such setting.
pub fn generators(settings: &Value) -> Option<&Map<String, Value>> {
    settings["textGenerators"].as_object()
}

/// `textGeneratorForSelection`: the generator that a selection of `id` names.
pub fn generator<'a>(settings: &'a Value, id: &str) -> Option<&'a Value> {
    generators(settings)?.get(id)
}

pub fn kind(entry: &Value) -> Kind {
    match entry["kind"].as_str() {
        Some(OPENAI_COMPATIBLE) => Kind::OpenAiCompatible,
        Some(ANTHROPIC) => Kind::Anthropic,
        other => Kind::Unknown(other.unwrap_or_default().to_owned()),
    }
}

fn text<'a>(entry: &'a Value, key: &str) -> &'a str {
    entry[key].as_str().unwrap_or_default()
}

/// `textGeneratorDisplayName`: its own name, else its service's, else its address's host.
pub fn name(id: &str, entry: &Value) -> String {
    let (label, base_url) = (text(entry, "label"), text(entry, "baseUrl"));
    if !label.is_empty() {
        return label.to_owned();
    }
    let preset = PRESETS
        .iter()
        .find(|preset| preset.base_url == base_url && entry["kind"] == preset.kind);
    if let Some(preset) = preset.filter(|preset| !preset.base_url.is_empty()) {
        return preset.label.to_owned();
    }
    let host = Url::parse(base_url).ok().and_then(|url| {
        let host = url.host_str()?.to_owned();
        Some(match url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host,
        })
    });
    let shown = host.unwrap_or_else(|| base_url.to_owned());
    if shown.is_empty() {
        id.to_owned()
    } else {
        shown
    }
}

/// Its address as a list shows it, without the scheme.
pub fn shown_address(entry: &Value) -> &str {
    let base_url = text(entry, "baseUrl");
    let bare = base_url
        .strip_prefix("https://")
        .or_else(|| base_url.strip_prefix("http://"));
    bare.unwrap_or(base_url)
}

/// `textGeneratorBrand`.
pub fn brand(entry: &Value) -> Brand {
    match kind(entry) {
        Kind::Anthropic => return Brand::Anthropic,
        Kind::Unknown(_) => return Brand::Other,
        Kind::OpenAiCompatible => {}
    }
    let Ok(url) = Url::parse(text(entry, "baseUrl")) else {
        return Brand::Other;
    };
    match url.host_str().unwrap_or_default() {
        host if host == "openrouter.ai" || host.ends_with(".openrouter.ai") => Brand::OpenRouter,
        "api.openai.com" => Brand::OpenAi,
        host if url.port() == Some(11434) || host.contains("ollama") => Brand::Ollama,
        _ => Brand::Other,
    }
}

/// What the settings say of a generator's key. The key itself never comes from the server.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedKey {
    None,
    /// A mark stands in its place, and keeps it when it goes back.
    Kept,
    /// It is read from a secret source, such as 1Password, by the source's id.
    Reference(String),
    /// Something else, which this version cannot read.
    Unread,
}

pub fn saved_key(entry: &Value) -> SavedKey {
    match &entry["apiKey"] {
        Value::Null => SavedKey::None,
        Value::String(key) if key.is_empty() => SavedKey::None,
        Value::String(_) => SavedKey::Kept,
        key => match (key["provider"].as_str(), key["reference"].as_str()) {
            (Some(source), Some(_)) => SavedKey::Reference(source.to_owned()),
            _ => SavedKey::Unread,
        },
    }
}

/// The fields of a generator that this version does not know, or whose value it cannot read. Those
/// of a service it does not know either are not listed: none of them is understood.
pub fn unknown_fields(entry: &Value) -> Vec<String> {
    if matches!(kind(entry), Kind::Unknown(_)) {
        return Vec::new();
    }
    let fields = entry.as_object().into_iter().flatten();
    let unknown = fields.filter(|(key, value)| match key.as_str() {
        "kind" => false,
        "enabled" => !value.is_boolean(),
        "label" | "baseUrl" => !value.is_string(),
        "apiKey" => saved_key(entry) == SavedKey::Unread,
        _ => true,
    });
    unknown.map(|(key, _)| key.clone()).collect()
}

/// `nextTextGeneratorId`: `base`, or `base` with the first number that makes it free.
pub fn next_id(base: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut id = base.to_owned();
    let mut number: u64 = 2;
    while taken(&id) {
        id = format!("{base}-{number}");
        number += 1;
    }
    id
}

/// The settings' patch that adds a generator, or removes it with none.
pub fn patch(id: &str, config: Option<&Value>) -> Value {
    json!({"textGenerators": {id: config}})
}

/// The settings' patch that writes a generator which is there already. With the server's
/// `textGeneratorUpdates` it changes nothing once another client has removed it; a server without
/// it would add it back.
pub fn update_patch(id: &str, config: &Value, updates: bool) -> Value {
    if updates {
        json!({"textGenerators": {id: {"update": config}}})
    } else {
        patch(id, Some(config))
    }
}

/// Does to the client's copy of the settings what the server has done: `entry` in place of the
/// generator, or none of it.
pub fn keep(settings: &mut Value, id: &str, entry: Option<Value>) {
    let generators = settings.get_mut("textGenerators");
    let Some(generators) = generators.and_then(Value::as_object_mut) else {
        return;
    };
    match entry {
        Some(entry) => {
            generators.insert(id.to_owned(), entry);
        }
        None => {
            generators.remove(id);
        }
    }
}

/// A model that a generator's service lists.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: String,
}

/// The models of an answer of `server.listTextGeneratorModels`; none when it has no list.
pub fn models(answer: &Value) -> Option<Vec<Model>> {
    let read = answer["models"].as_array()?.iter().filter_map(|model| {
        let id = model["id"].as_str().filter(|id| !id.is_empty())?;
        let name = model["name"].as_str().filter(|name| !name.is_empty());
        Some(Model {
            id: id.to_owned(),
            name: name.unwrap_or(id).to_owned(),
        })
    });
    Some(read.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(kind: &str, base_url: &str) -> Value {
        json!({"kind": kind, "baseUrl": base_url, "apiKey": "", "enabled": true})
    }

    #[test]
    fn a_server_without_the_setting_has_no_generators_rather_than_an_empty_list() {
        assert!(generators(&json!({})).is_none());
        assert!(generators(&Value::Null).is_none());
        assert!(generators(&json!({"textGenerators": []})).is_none());
        let settings = json!({"textGenerators": {"openai": at("openaiCompatible", "https://a")}});
        assert_eq!(generators(&settings).map(Map::len), Some(1));
        assert!(generator(&settings, "openai").is_some());
        assert!(generator(&settings, "codex").is_none());
    }

    #[test]
    fn a_generator_is_named_after_its_label_its_service_or_its_host() {
        let mut entry = at("openaiCompatible", "https://api.openai.com/v1");
        assert_eq!(name("a", &entry), "OpenAI");
        entry["label"] = json!("Work");
        assert_eq!(name("a", &entry), "Work");
        // The address of one service under another's protocol is not that service.
        assert_eq!(
            name("a", &at("anthropic", "https://api.openai.com/v1")),
            "api.openai.com"
        );
        let local = at("openaiCompatible", "http://localhost:11434/v1");
        assert_eq!(name("a", &local), "localhost:11434");
        assert_eq!(
            name("a", &at("openaiCompatible", "not an address")),
            "not an address"
        );
        assert_eq!(name("a", &at("openaiCompatible", "")), "a");
        assert_eq!(name("a", &json!(7)), "a");
        assert_eq!(shown_address(&local), "localhost:11434/v1");
        assert_eq!(shown_address(&at("anthropic", "https://x/v1")), "x/v1");
        assert_eq!(shown_address(&json!({})), "");
    }

    #[test]
    fn a_generator_has_the_mark_of_the_service_it_reaches() {
        let compatible = |url: &str| brand(&at("openaiCompatible", url));
        assert_eq!(compatible("https://api.openai.com/v1"), Brand::OpenAi);
        assert_eq!(
            compatible("https://openrouter.ai/api/v1"),
            Brand::OpenRouter
        );
        assert_eq!(compatible("https://eu.openrouter.ai/v1"), Brand::OpenRouter);
        assert_eq!(compatible("https://notopenrouter.ai/v1"), Brand::Other);
        assert_eq!(compatible("http://localhost:11434/v1"), Brand::Ollama);
        assert_eq!(compatible("https://ollama.lan/v1"), Brand::Ollama);
        assert_eq!(compatible("http://localhost:1234/v1"), Brand::Other);
        assert_eq!(compatible("nowhere"), Brand::Other);
        assert_eq!(
            brand(&at("anthropic", "http://localhost:11434")),
            Brand::Anthropic
        );
        assert_eq!(
            brand(&at("later", "https://api.openai.com/v1")),
            Brand::Other
        );
    }

    #[test]
    fn what_this_version_does_not_know_is_named() {
        let mut entry = at("openaiCompatible", "https://a/v1");
        assert_eq!(unknown_fields(&entry), [""; 0]);
        entry["label"] = json!("A");
        entry["region"] = json!("eu");
        assert_eq!(unknown_fields(&entry), ["region"]);
        entry["enabled"] = json!("sometimes");
        entry["apiKey"] = json!({"vault": 3});
        assert_eq!(unknown_fields(&entry), ["apiKey", "enabled", "region"]);
        entry["kind"] = json!("later");
        assert_eq!(kind(&entry), Kind::Unknown("later".into()));
        assert_eq!(kind(&json!({})), Kind::Unknown(String::new()));
        assert_eq!(unknown_fields(&entry), [""; 0]);
    }

    #[test]
    fn a_key_is_none_kept_referenced_or_unread() {
        let key = |value: Value| saved_key(&json!({"apiKey": value}));
        assert_eq!(saved_key(&json!({})), SavedKey::None);
        assert_eq!(key(json!("")), SavedKey::None);
        assert_eq!(key(json!("••••••")), SavedKey::Kept);
        assert_eq!(
            key(json!({"provider": "op", "reference": "op://vault/item/key"})),
            SavedKey::Reference("op".into())
        );
        assert_eq!(key(json!({"provider": "op"})), SavedKey::Unread);
        assert_eq!(key(json!(7)), SavedKey::Unread);
    }

    #[test]
    fn a_new_id_avoids_the_taken_ones() {
        let taken = ["openai", "openai-2", "openai-4"];
        let next = |base: &str| next_id(base, |id| taken.contains(&id));
        assert_eq!(next("openai"), "openai-3");
        assert_eq!(next("custom"), "custom");
    }

    #[test]
    fn each_change_has_its_patch() {
        let entry = at("openaiCompatible", "https://a/v1");
        assert_eq!(
            patch("a", Some(&entry)),
            json!({"textGenerators": {"a": entry}})
        );
        assert_eq!(patch("a", None), json!({"textGenerators": {"a": null}}));
        assert_eq!(
            update_patch("a", &entry, true),
            json!({"textGenerators": {"a": {"update": entry}}})
        );
        assert_eq!(update_patch("a", &entry, false), patch("a", Some(&entry)));
    }

    #[test]
    fn a_switch_keeps_what_it_does_not_know() {
        let entry = json!({"kind": "later", "secret": {"deep": 1}});
        assert!(is_on(&entry));
        let off = switched(&entry, false);
        assert_eq!(
            off,
            json!({"kind": "later", "secret": {"deep": 1}, "enabled": false})
        );
        assert!(!is_on(&off));
    }

    #[test]
    fn the_client_s_copy_follows_the_server() {
        let mut settings = json!({"textGenerators": {"a": {"kind": "anthropic"}}, "other": 1});
        keep(&mut settings, "b", Some(json!({"kind": "later"})));
        keep(&mut settings, "a", None);
        keep(&mut settings, "gone", None);
        assert_eq!(
            settings,
            json!({"textGenerators": {"b": {"kind": "later"}}, "other": 1})
        );
        // A server without the setting is given none.
        let mut older = json!({"other": 1});
        keep(&mut older, "a", Some(json!({})));
        assert_eq!(older, json!({"other": 1}));
    }

    #[test]
    fn models_are_read_and_a_malformed_answer_has_none() {
        let answer = json!({"models": [
            {"id": "m-1", "name": "Model one"},
            {"id": "m-2"},
            {"id": ""},
            {"name": "No id"},
            7,
            {"id": "m-3", "name": "", "later": true},
        ]});
        let read = models(&answer).expect("a list");
        let read: Vec<(&str, &str)> = read
            .iter()
            .map(|model| (model.id.as_str(), model.name.as_str()))
            .collect();
        assert_eq!(read, [("m-1", "Model one"), ("m-2", "m-2"), ("m-3", "m-3")]);
        assert_eq!(models(&json!({"models": []})), Some(Vec::new()));
        for malformed in [json!({}), json!(null), json!({"models": "many"})] {
            assert_eq!(models(&malformed), None);
        }
    }
}
