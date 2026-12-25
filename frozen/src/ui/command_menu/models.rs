//! The models that `@` offers (`composerModelMentions.ts`, `modelSearch.ts` and
//! `isProviderInstancePickerReady`): one is named in the prompt so that the agent hands work to it.
//!
//! What is written is `model:<instance>/<model>`, words that any agent reads as they are.

use serde_json::Value;

use super::{Item, ItemKind};
use crate::app::App;
use crate::model::is_retired;
use crate::ui::pickers::is_offered;

/// `COMPOSER_MODEL_MENTION_LIMIT`.
const LIMIT: usize = 8;
/// `MODEL_PICKER_EXACT_NAME_SCORE`: the whole query is the model's name.
const EXACT_NAME: i64 = -1000;

/// `formatComposerModelMention`. No `@`: what it starts is a file's.
pub(super) fn model_mention(instance: &str, model: &str) -> String {
    format!("model:{instance}/{model}")
}

/// `isProviderInstancePickerReady`: the agent runs, or an earlier check found its models and the
/// last one only failed or came late.
fn is_ready(provider: &Value) -> bool {
    if provider["enabled"] == false
        || provider["availability"] == "unavailable"
        || is_retired(provider)
    {
        return false;
    }
    let late = provider["status"] == "warning";
    if provider["status"] == "ready" {
        return true;
    }
    let models = provider["models"].as_array().map(Vec::as_slice);
    let models = models.unwrap_or_default();
    if let Some(backends) = provider["subProviders"].as_array() {
        // The models of a backend that has no problem of its own stay offered.
        return late
            && models.iter().any(|model| {
                let of = |backend: &&Value| {
                    backend["name"].is_string() && backend["name"] == model["subProvider"]
                };
                let backend = backends.iter().find(of);
                backend.is_some_and(|backend| backend["unavailableReason"].is_null())
            });
    }
    provider["modelsRetained"] == true
        || late
            && provider["installed"] == true
            && provider["auth"]["status"] == "authenticated"
            && !models.is_empty()
}

/// `mentionSearchQueries`: a mention holds no space, so `:`, `/` and `-` part its words, as in
/// `@gpt:traex`. Nothing under two characters: one letter would fill the menu with models.
fn queries(query: &str) -> Vec<String> {
    let spaced = query.to_lowercase().replace([':', '/'], " ");
    let spaced = spaced.trim().to_owned();
    let unhyphenated = spaced.replace('-', " ").trim().to_owned();
    if unhyphenated.chars().filter(|c| !c.is_whitespace()).count() < 2 {
        return Vec::new();
    }
    if unhyphenated == spaced {
        return vec![spaced];
    }
    vec![spaced, unhyphenated]
}

/// Whether a word of `text` starts with `token`.
fn starts_a_word(text: &str, token: &str) -> bool {
    let mut before: Option<char> = None;
    text.char_indices().any(|(at, c)| {
        let within = before.replace(c).is_some_and(char::is_alphanumeric);
        !within && text[at..].starts_with(token)
    })
}

/// A model with the texts it is found by, in lowercase and in the order of their weight
/// (`getModelPickerSearchFields`): its name, short name, backend, driver and agent, then its slug.
struct Candidate<'a> {
    provider: &'a Value,
    model: &'a Value,
    texts: [String; 6],
}

impl<'a> Candidate<'a> {
    fn new(provider: &'a Value, model: &'a Value) -> Self {
        let lower = |value: &Value| value.as_str().unwrap_or_default().trim().to_lowercase();
        let texts = [
            lower(&model["name"]),
            lower(&model["shortName"]),
            lower(&model["subProvider"]),
            lower(&provider["driver"]),
            lower(display_name(provider)),
            lower(&model["slug"]),
        ];
        Self {
            provider,
            model,
            texts,
        }
    }

    /// `scoreModelPickerSearch`, the lowest the best; `None` when a word of the query starts none
    /// of the model's. T3 also has scores for letters found apart and for the fields read as one
    /// text: a word that starts one of a field's always does better there.
    fn score(&self, words: &[&str]) -> Option<i64> {
        let found = |word: &&str| self.texts.iter().any(|text| starts_a_word(text, word));
        if !words.iter().all(found) {
            return None;
        }
        let query = words.join(" ");
        let same = |name: &String| name.split_whitespace().eq(query.split(' '));
        if self.texts[..2].iter().any(same) {
            return Some(EXACT_NAME);
        }
        // The slug comes after the seventh of T3's fields, all of them joined.
        let bases = [0, 10, 20, 30, 40, 60];
        words
            .iter()
            .map(|word| {
                let scores = self.texts.iter().zip(bases);
                scores
                    .filter_map(|(text, base)| score(text, word, base))
                    .min()
            })
            .sum()
    }

    fn item(&self) -> Option<Item> {
        let instance = self.provider["instanceId"].as_str()?;
        let model = self.model["slug"].as_str()?;
        let name = self.model["name"].as_str().unwrap_or(model);
        let backend = self.model["subProvider"].as_str();
        Some(Item {
            id: format!("model:{instance}:{model}"),
            label: without_qualifier(name, backend.unwrap_or_default()).to_owned(),
            description: backend
                .or(display_name(self.provider).as_str())
                .unwrap_or(instance)
                .to_owned(),
            kind: ItemKind::Model {
                instance: instance.to_owned(),
                model: model.to_owned(),
                driver: self.provider["driver"].as_str().unwrap_or_default().into(),
            },
        })
    }
}

/// An agent's name, else its id.
fn display_name(provider: &Value) -> &Value {
    match &provider["displayName"] {
        Value::Null => &provider["instanceId"],
        name => name,
    }
}

/// `scoreModelPickerSearchToken`: neither the place nor the length of the text counts.
fn score(text: &str, word: &str, base: i64) -> Option<i64> {
    let place = text.find(word)?;
    let marked = |marker: &str| text.contains(&format!("{marker}{word}"));
    Some(match place {
        0 if text.len() == word.len() => base,
        0 => base + 2,
        _ if [" ", "-", "_", "/"].into_iter().any(marked) => base + 4,
        _ => base + 6,
    })
}

/// `stripLeadingQualifier`: "OpenAI: GPT" under OpenAI is "GPT".
fn without_qualifier<'a>(name: &'a str, qualifier: &str) -> &'a str {
    let qualifier = qualifier.trim();
    let head = name.get(..qualifier.len());
    let Some(head) = head.filter(|_| !qualifier.is_empty()) else {
        return name;
    };
    if head.to_lowercase() != qualifier.to_lowercase() {
        return name;
    }
    let rest = &name[qualifier.len()..];
    let bare = rest.trim_start();
    let marked = bare.strip_prefix(['.', ':', '/', '-']);
    let kept = marked.unwrap_or(bare).trim();
    // "GPTs" does not start with the word "GPT", and a name is never emptied.
    if (marked.is_none() && bare.len() == rest.len()) || kept.is_empty() {
        return name;
    }
    kept
}

impl App {
    /// `matchComposerModelItems`: the models that answer `query`, the best first.
    pub(super) fn model_items(&self, query: &str, draft: bool) -> Vec<Item> {
        if queries(query).is_empty() {
            return Vec::new();
        }
        let providers = self.providers();
        let chats = self.chat_context(draft);
        let mut candidates: Vec<Candidate> = Vec::new();
        let here = |provider: &&Value| is_ready(provider) && is_offered(providers, provider, chats);
        for provider in providers.iter().filter(here) {
            // Without the older ones, which the picker folds away.
            let models = self.shown_models(provider);
            let models = models.filter(|model| model["isLegacy"] != true);
            candidates.extend(models.map(|model| Candidate::new(provider, model)));
        }
        search(&candidates, query)
    }
}

/// `rankComposerModelMentions`: what the first of the readings of `query` to find something finds.
fn search(candidates: &[Candidate], query: &str) -> Vec<Item> {
    let mut found = queries(query)
        .into_iter()
        .map(|query| ranked(candidates, &query));
    found.find(|items| !items.is_empty()).unwrap_or_default()
}

/// `rankModelPickerSearch`, cut to what the menu shows: the server's order between equals.
fn ranked(candidates: &[Candidate], query: &str) -> Vec<Item> {
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<(i64, &Candidate)> = candidates
        .iter()
        .filter_map(|candidate| Some((candidate.score(&words)?, candidate)))
        .collect();
    found.sort_by_key(|(score, _)| *score);
    let items = found.into_iter().filter_map(|(_, found)| found.item());
    items.take(LIMIT).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn labels<'a>(providers: &'a [Value], query: &str) -> Vec<String> {
        let models = |provider: &'a Value| provider["models"].as_array().into_iter().flatten();
        let candidates: Vec<Candidate> = providers
            .iter()
            .flat_map(|provider| models(provider).map(move |m| Candidate::new(provider, m)))
            .collect();
        let items = search(&candidates, query).into_iter();
        items.map(|item| item.label).collect()
    }

    fn agents() -> Vec<Value> {
        vec![
            json!({"instanceId": "codex", "driver": "codex", "displayName": "Codex", "models": [
                {"slug": "gpt-6.1", "name": "GPT-6.1"},
                {"slug": "gpt-6.1-mini", "name": "GPT-6.1 Mini", "shortName": "Mini"}]}),
            json!({"instanceId": "claude", "driver": "claudeAgent", "displayName": "Claude",
                "models": [{"slug": "opus", "name": "Claude Opus"},
                    {"slug": "sonnet", "name": "Claude Sonnet"}]}),
            json!({"instanceId": "open", "driver": "opencode", "displayName": "OpenCode",
                "models": [{"slug": "traex/gpt", "name": "Traex: GPT Turbo",
                    "subProvider": "Traex"}]}),
        ]
    }

    #[test]
    fn a_mention_is_parted_into_words() {
        assert_eq!(queries("gpt:traex"), ["gpt traex"]);
        assert_eq!(queries("Claude/Opus"), ["claude opus"]);
        assert_eq!(queries("gpt-mini"), ["gpt-mini", "gpt mini"]);
        for short in ["", "g", "-g", ":g/", "--"] {
            assert!(queries(short).is_empty(), "{short}");
        }
    }

    #[test]
    fn models_are_found_by_the_start_of_their_words() {
        let agents = agents();
        assert_eq!(labels(&agents, "opus"), ["Claude Opus"]);
        assert_eq!(labels(&agents, "sonnet:claude"), ["Claude Sonnet"]);
        // Its words, in any order, over the name, the backend and the agent.
        assert_eq!(labels(&agents, "gpt:traex"), ["GPT Turbo"]);
        // Tried as it is typed, then without its hyphens.
        assert_eq!(labels(&agents, "gpt-6.1-mini"), ["GPT-6.1 Mini"]);
        assert_eq!(labels(&agents, "gpt-turbo"), ["GPT Turbo"]);
        // Neither the middle of a word nor letters found apart.
        assert!(labels(&agents, "pus").is_empty());
        assert!(labels(&agents, "clop").is_empty());
        assert!(labels(&agents, "opus:codex").is_empty());
    }

    #[test]
    fn the_whole_name_comes_first_then_the_name_before_the_agent() {
        let agents = agents();
        // "GPT-6.1" is all of one name and the start of the other.
        assert_eq!(labels(&agents, "gpt-6.1"), ["GPT-6.1", "GPT-6.1 Mini"]);
        // The short name counts as the name does.
        assert_eq!(labels(&agents, "mini")[0], "GPT-6.1 Mini");
        let named = [
            json!({"driver": "x", "displayName": "Opus agent", "instanceId": "x",
                "models": [{"slug": "a", "name": "Other"}]}),
            agents[1].clone(),
        ];
        assert_eq!(labels(&named, "opus"), ["Claude Opus", "Other"]);
        // The same words in their order are the whole name.
        let turned = json!({"instanceId": "a", "driver": "a", "models": [
            {"slug": "a", "name": "Opus Claude"}, {"slug": "b", "name": "Claude  Opus"}]});
        let found = labels(&[turned], "claude:opus");
        assert_eq!(found, ["Claude  Opus", "Opus Claude"]);
    }

    #[test]
    fn eight_models_at_most_in_the_servers_order() {
        let models: Vec<Value> = (0..20)
            .map(|n| json!({"slug": format!("m{n}"), "name": format!("Model {n}")}))
            .collect();
        let agent = json!({"instanceId": "a", "driver": "a", "models": models});
        let found = labels(&[agent], "model");
        assert_eq!(found.len(), LIMIT);
        assert_eq!(found[0], "Model 0");
        assert_eq!(found[7], "Model 7");
    }

    #[test]
    fn a_name_loses_the_backend_it_starts_with() {
        for (name, backend, shown) in [
            ("OpenAI: GPT", "openai", "GPT"),
            ("OpenAI GPT", "OpenAI", "GPT"),
            ("OpenAI/GPT", "OpenAI", "GPT"),
            ("OpenAIs", "OpenAI", "OpenAIs"),
            ("OpenAI", "OpenAI", "OpenAI"),
            ("OpenAI:", "OpenAI", "OpenAI:"),
            ("GPT", "", "GPT"),
            ("É", "É long", "É"),
            ("éa", "e", "éa"),
        ] {
            assert_eq!(without_qualifier(name, backend), shown, "{name}");
        }
    }

    #[test]
    fn an_agent_offers_its_models_while_they_can_run() {
        let agent = |more: Value| {
            let mut agent = json!({"instanceId": "a", "driver": "opencode", "enabled": true,
                "installed": true, "status": "ready", "auth": {"status": "authenticated"},
                "models": [{"slug": "m", "name": "M", "subProvider": "Up"}]});
            for (key, value) in more.as_object().expect("fields") {
                agent[key] = value.clone();
            }
            agent
        };
        for (more, ready) in [
            (json!({}), true),
            (json!({"enabled": false}), false),
            (json!({"availability": "unavailable"}), false),
            (json!({"status": "error"}), false),
            (json!({"status": "a later one"}), false),
            // Its check only failed: the models found before stay.
            (json!({"status": "error", "modelsRetained": true}), true),
            (json!({"status": "warning"}), true),
            (json!({"status": "warning", "installed": false}), false),
            (
                json!({"status": "warning", "auth": {"status": "unknown"}}),
                false,
            ),
            (json!({"status": "warning", "models": []}), false),
            // One of its backends still runs, or none does.
            (
                json!({"status": "warning", "subProviders": [{"name": "Up"}]}),
                true,
            ),
            (
                json!({"status": "warning", "modelsRetained": true,
                    "subProviders": [{"name": "Up", "unavailableReason": "Signed out"}]}),
                false,
            ),
            (
                json!({"status": "warning", "subProviders": [{"name": "Other"}]}),
                false,
            ),
        ] {
            assert_eq!(is_ready(&agent(more.clone())), ready, "{more}");
        }
        assert!(!is_ready(&Value::Null));
    }
}
