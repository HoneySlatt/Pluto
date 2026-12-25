//! The fallback model (`fallbackModelSelection`): what a new thread starts on while the plan of its
//! default model is used up (`resolveNewThreadModelSelection`), and what a thread stopped by its
//! limit can go on with, on a click.

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::app::App;
use crate::model::ModelSelection;
use crate::ui::composer_notices::{Notice, NoticeAction, Priority, Variant};
use crate::ui::queue;
use crate::ui::usage::upcoming_time;

/// The setting; a server that does not have it knows no fallback.
pub(crate) const KEY: &str = "fallbackModelSelection";
/// Its row in the settings.
pub(crate) const ROW: &str = "fallback-model";

/// The model that a new thread starts on in place of its default one.
struct Fallback {
    selection: ModelSelection,
    default: ModelSelection,
    /// The default's agent, and when its plan has room again.
    agent: String,
    resets_at: Option<String>,
}

/// `exhaustedUsageWindow`: the window of the plan that stops `model`, for now.
fn exhausted_window<'a>(provider: &'a Value, model: &str, now: DateTime<Utc>) -> Option<&'a Value> {
    let driver = provider["driver"].as_str().unwrap_or_default();
    let windows = provider["usageLimits"]["windows"].as_array()?;
    let id = |window: &'a Value| window["id"].as_str().unwrap_or_default();
    let any = |ids: [&str; 2]| windows.iter().any(|window| ids.contains(&id(window)));
    // What is spent past the plan stops nothing while the plan has windows of its own.
    let past_plan = match driver {
        "codex" if any(["primary", "secondary"]) => Some("individual"),
        "claudeAgent" if any(["five_hour", "seven_day"]) => Some("monthly_spend"),
        _ => None,
    };
    let is_for = |window: &Value, key: &str, wanted: &str| {
        let ids = window[key].as_array();
        ids.is_none_or(|ids| ids.iter().any(|id| id == wanted))
    };
    let mut exhausted = windows.iter().filter(|window| {
        let reset = window["resetsAt"].as_str();
        let reset = reset.and_then(crate::timeline::parse_time);
        Some(id(window)) != past_plan
            && window["usedPercent"].as_f64().unwrap_or(0.0) >= 100.0
            && is_for(window, "modelIds", model)
            && is_for(window, "providerIds", model.split('/').next().unwrap_or(""))
            && reset.is_none_or(|at| at > now)
    });
    match driver {
        // A week's allowance of one family of models stops no other.
        "claudeAgent" => exhausted.find(|window| {
            let family = id(window).strip_prefix("seven_day_");
            family.is_none_or(|family| scope_token(model).contains(family))
        }),
        // The models that Cursor's own allowance pays for go on with the other one.
        "cursor" => {
            let exhausted: Vec<&Value> = exhausted.collect();
            let of = |wanted: &str| exhausted.iter().copied().find(|w| id(w) == wanted);
            let own = ["auto", "default", "grok", "composer"];
            let is_own = own.iter().any(|start| model.starts_with(start));
            of("apiPercentUsed").filter(|_| !is_own || of("autoPercentUsed").is_some())
        }
        "antigravity" => {
            let family = antigravity_family(provider, model);
            exhausted.find(|window| {
                let gemini = match id(window) {
                    pool if pool.starts_with("gemini-") => true,
                    pool if pool.starts_with("3p-") => false,
                    _ => return true,
                };
                family.is_none_or(|family| (family == "gemini") == gemini)
            })
        }
        "opencode" => exhausted
            .find(|window| !id(window).starts_with("go_") || model.starts_with("opencode-go/")),
        _ => exhausted.next(),
    }
}

/// `scopeToken`: a name as the ids of Claude's windows hold it.
fn scope_token(name: &str) -> String {
    let mut token = String::with_capacity(name.len());
    for letter in name.to_lowercase().chars() {
        if letter.is_ascii_lowercase() || letter.is_ascii_digit() {
            token.push(letter);
        } else if !token.ends_with('_') {
            token.push('_');
        }
    }
    token
}

/// The maker of an Antigravity model, one that `model` may only be an alias of.
fn antigravity_family(provider: &Value, model: &str) -> Option<&'static str> {
    let models = provider["models"].as_array();
    let aliased = models.into_iter().flatten().find(|entry| {
        let aliases = entry["aliases"].as_array();
        aliases.is_some_and(|aliases| aliases.iter().any(|alias| alias == model))
    });
    let slug = aliased.and_then(|entry| entry["slug"].as_str());
    let maker = slug.unwrap_or(model).split_once('-')?.0;
    ["gemini", "claude", "gpt"]
        .into_iter()
        .find(|family| *family == maker)
}

/// The same model, whatever its options.
pub(crate) fn is_same(one: &ModelSelection, other: &ModelSelection) -> bool {
    one.instance_id == other.instance_id && one.model == other.model
}

impl App {
    /// Whether this server has the setting.
    pub(crate) fn has_fallback_model(&self) -> bool {
        self.state.config["settings"].get(KEY).is_some()
    }

    fn provider(&self, instance: &str) -> Option<&Value> {
        let mut providers = self.providers().iter();
        providers.find(|provider| provider["instanceId"] == instance)
    }

    /// The fallback the owner chose, when `project` can start on it now.
    fn usable_fallback(&self, project: Option<&str>) -> Option<ModelSelection> {
        let settings = &self.state.config["settings"];
        let fallback: ModelSelection = serde_json::from_value(settings[KEY].clone()).ok()?;
        let provider = self.provider(&fallback.instance_id)?;
        // Nothing of this holds for an agent of a retired driver (`model::is_retired`).
        let runs = !fallback.model.is_empty()
            && provider["enabled"] == true
            && provider["installed"] == true
            && provider["auth"]["status"] != "unauthenticated"
            && provider["availability"] != "unavailable";
        let own = project.map(|id| &settings["projectSettingsOverrides"][id]["providerInstances"]);
        let refused = own.is_some_and(|own| own[&fallback.instance_id]["enabled"] == false);
        let limited = exhausted_window(provider, &fallback.model, self.now).is_some();
        (runs && !refused && !limited).then_some(fallback)
    }

    /// What `default` gives way to in a new thread of `project`.
    fn fallback_of(&self, default: &ModelSelection, project: Option<&str>) -> Option<Fallback> {
        let provider = self.provider(&default.instance_id)?;
        let window = exhausted_window(provider, &default.model, self.now)?;
        let named = ["displayName", "driver"].map(|key| provider[key].as_str());
        let selection = self.usable_fallback(project)?;
        let tuned = self.fallback_options.get(&self.draft_key);
        let tuned = tuned.filter(|tuned| is_same(tuned, &selection)).cloned();
        Some(Fallback {
            selection: tuned.unwrap_or(selection),
            default: default.clone(),
            agent: named.into_iter().flatten().next()?.to_owned(),
            resets_at: window["resetsAt"].as_str().map(str::to_owned),
        })
    }

    /// The model that a draft nobody picked one for starts on. `default` is its default one.
    pub(crate) fn default_or_fallback(&self, default: ModelSelection) -> ModelSelection {
        let project = self.draft_project().map(|project| project.id);
        match self.fallback_of(&default, project.as_deref()) {
            Some(fallback) => fallback.selection,
            None => default,
        }
    }

    /// The fallback that the draft is on, and that nobody picked.
    fn draft_fallback(&self) -> Option<Fallback> {
        if self.picked_model(true).is_some() {
            return None;
        }
        let project = self.draft_project().map(|project| project.id);
        self.fallback_of(&self.draft_default_model(true)?, project.as_deref())
    }

    /// Whether the draft's model was taken by fallback: it is not a choice, which nothing may
    /// remember as the last model picked.
    pub(crate) fn starts_on_fallback(&self) -> bool {
        self.draft_fallback().is_some()
    }

    /// The options of this composer's model change, which picks no other model: one taken by
    /// fallback stays so.
    pub(crate) fn set_options(&mut self, draft: bool, selection: ModelSelection) {
        let key = self.composer_key(draft);
        if draft && self.starts_on_fallback() {
            self.fallback_options.insert(key, selection);
            return;
        }
        // A thread that runs on the fallback started on it, or resumed with it: it is the last model
        // picked only where someone picked it.
        let fallback = self.state.config["settings"][KEY].clone();
        let fallback = serde_json::from_value::<ModelSelection>(fallback);
        let is_fallback = fallback.is_ok_and(|fallback| is_same(&fallback, &selection));
        let last_picked = self.sticky_model(draft);
        if !is_fallback || last_picked.is_some_and(|last| is_same(&last, &selection)) {
            self.remember_model(draft, &selection);
        }
        self.composer_selection.insert(key, selection);
    }

    /// `modelFallbackBannerItem`: a draft says that it does not start on its default model.
    pub(crate) fn fallback_notice(&self) -> Option<Notice> {
        if self.fanout_models(true).is_some() {
            return None;
        }
        let fallback = self.draft_fallback()?;
        let reset = fallback.resets_at.as_deref();
        let mut notice = Notice::new(
            // Dismissed, it is until the next window.
            format!(
                "fallback-model:{}:{}",
                fallback.default.instance_id,
                reset.unwrap_or_default()
            ),
            Variant::Info,
            Priority::Notice,
            "gauge",
            format!("Using {}", self.model_label(&fallback.selection).0),
        );
        let agent = &fallback.agent;
        let reset = reset
            .map(|at| upcoming_time(at, self.now))
            .filter(|at| !at.is_empty());
        notice.description = Some(match reset {
            Some(at) => format!("{agent} is out of usage · resets {at}"),
            None => format!("{agent} is out of usage"),
        });
        let default = self.model_label(&fallback.default).0;
        notice.actions = vec![(
            format!("Use {default}"),
            NoticeAction::UseModel(fallback.default),
        )];
        notice.dismissable = true;
        notice.dismiss_label = "Dismiss fallback model notice";
        Some(notice)
    }

    /// The model that the open thread, stopped by its limit, can resume with.
    pub(crate) fn resume_fallback(&self) -> Option<ModelSelection> {
        let (thread, detail) = (self.current_thread()?, self.current_detail()?);
        let runtime = thread.runtime.as_ref()?;
        queue::resumable_run(&detail, runtime.last_error_class.as_deref())?;
        if !self.can_resume() {
            return None;
        }
        let fallback = self.usable_fallback(Some(&thread.project_id))?;
        // Resume does it already.
        if is_same(&fallback, &self.composer_model_selection(false)) {
            return None;
        }
        // Another agent takes the thread over only where the server hands it what was said
        // (`threadSupportsProviderHandoff`).
        let running = [
            &runtime.provider_instance_id,
            &thread.model_selection.instance_id,
        ];
        let running = running.into_iter().find(|id| !id.is_empty())?;
        let same_agent =
            self.provider_driver(running) == self.provider_driver(&fallback.instance_id);
        (same_agent || queue::supports_handoff(&detail)).then_some(fallback)
    }

    /// The model a notice named is this composer's: it stays the pick of this thread alone.
    pub(crate) fn use_model(&mut self, draft: bool, selection: ModelSelection) {
        let key = self.composer_key(draft);
        self.composer_selection.insert(key, selection);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const LATER: &str = "2026-12-24T18:00:00.000Z";

    fn now() -> DateTime<Utc> {
        crate::timeline::parse_time("2026-12-24T12:00:00.000Z").expect("a time")
    }

    fn stops(driver: &str, model: &str, windows: Value) -> Option<String> {
        let provider = json!({"driver": driver, "usageLimits": {"windows": windows},
            "models": [{"slug": "claude-opus-5-6", "aliases": ["best"]}]});
        let window = exhausted_window(&provider, model, now())?;
        Some(window["id"].as_str().unwrap_or("?").to_owned())
    }

    fn used_up(id: &str) -> Value {
        json!({"id": id, "usedPercent": 100, "resetsAt": LATER})
    }

    #[test]
    fn a_window_stops_a_model_until_it_resets() {
        let stopped = |window: Value| stops("grok", "m", json!([window])).is_some();
        assert!(stopped(used_up("w")));
        assert!(stopped(json!({"id": "w", "usedPercent": 130.5})));
        assert!(stopped(
            json!({"id": "w", "usedPercent": 100, "resetsAt": null})
        ));
        assert!(stopped(
            json!({"id": "w", "usedPercent": 100, "resetsAt": "soon"})
        ));
        assert!(!stopped(
            json!({"id": "w", "usedPercent": 100, "resetsAt": "2026-12-24T11:59:59.000Z"})
        ));
        assert!(!stopped(
            json!({"id": "w", "usedPercent": 99.9, "resetsAt": LATER})
        ));
        // What says nothing, or nothing that is read, stops nothing.
        for window in [json!({"id": "w"}), json!(null), json!("full"), json!([])] {
            assert!(!stopped(window.clone()), "{window}");
        }
        assert_eq!(stops("grok", "m", json!("many")), None);
        assert!(exhausted_window(&json!({"driver": "grok"}), "m", now()).is_none());
    }

    /// `exhaustedUsageWindow` of `usageLimits.ts`, agent by agent.
    #[test]
    fn each_agent_counts_its_windows_its_own_way() {
        let both = |one: &str, other: &str| json!([used_up(one), used_up(other)]);
        let with = |full: &str, open: &str| json!([used_up(full), {"id": open, "usedPercent": 1}]);
        let cases = [
            // The credits past a plan stop nothing while it has windows.
            ("codex", "gpt", with("individual", "primary"), None),
            ("codex", "gpt", with("individual", "x"), Some("individual")),
            (
                "claudeAgent",
                "opus",
                with("monthly_spend", "five_hour"),
                None,
            ),
            (
                "claudeAgent",
                "opus",
                with("monthly_spend", "x"),
                Some("monthly_spend"),
            ),
            // A week of one family of models.
            (
                "claudeAgent",
                "claude-opus-5-6",
                with("seven_day_opus", "x"),
                Some("seven_day_opus"),
            ),
            (
                "claudeAgent",
                "claude-sonnet-5-6",
                with("seven_day_opus", "x"),
                None,
            ),
            (
                "claudeAgent",
                "claude-sonnet-5-6",
                both("seven_day_opus", "seven_day"),
                Some("seven_day"),
            ),
            (
                "cursor",
                "gpt-6",
                with("apiPercentUsed", "autoPercentUsed"),
                Some("apiPercentUsed"),
            ),
            (
                "cursor",
                "grok-5",
                with("apiPercentUsed", "autoPercentUsed"),
                None,
            ),
            (
                "cursor",
                "auto",
                both("apiPercentUsed", "autoPercentUsed"),
                Some("apiPercentUsed"),
            ),
            (
                "cursor",
                "gpt-6",
                with("totalPercentUsed", "apiPercentUsed"),
                None,
            ),
            (
                "antigravity",
                "gemini-3-pro",
                with("gemini-5h", "3p-5h"),
                Some("gemini-5h"),
            ),
            (
                "antigravity",
                "gemini-3-pro",
                with("3p-5h", "gemini-5h"),
                None,
            ),
            // An alias of a model of Claude's.
            (
                "antigravity",
                "best",
                with("3p-5h", "gemini-5h"),
                Some("3p-5h"),
            ),
            ("antigravity", "best", with("gemini-5h", "3p-5h"), None),
            (
                "antigravity",
                "other",
                with("gemini-5h", "3p-5h"),
                Some("gemini-5h"),
            ),
            (
                "opencode",
                "opencode-go/kimi",
                with("go_week", "x"),
                Some("go_week"),
            ),
            ("opencode", "anthropic/opus", with("go_week", "x"), None),
        ];
        for (driver, model, windows, expected) in cases {
            let stopped = stops(driver, model, windows.clone());
            assert_eq!(stopped.as_deref(), expected, "{driver} {model} {windows}");
        }
        // A window that names its models, or their providers.
        let of = |key: &str, id: &str| json!([{"id": "w", "usedPercent": 100, key: [id]}]);
        assert!(stops("grok", "a/b", of("modelIds", "a/b")).is_some());
        assert!(stops("grok", "a/c", of("modelIds", "a/b")).is_none());
        assert!(stops("grok", "a/c", of("providerIds", "a")).is_some());
        assert!(stops("grok", "b/c", of("providerIds", "a")).is_none());
    }
}
