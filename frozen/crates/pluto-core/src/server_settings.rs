//! The settings of the server whose form on the wire takes a rule to read or to write. The others
//! are read where they are shown.

use serde_json::{Value, json};

/// Compacts a thread as soon as its user is back.
pub const ON_RETURN: &str = "onReturn";
/// Just before the agent's cache of its prompt expires.
pub const BEFORE_CACHE_EXPIRES: &str = "beforeCacheExpires";
pub const NEVER: &str = "off";

/// `managedCapabilityDenial`: why the organization that manages the server refuses `capability`,
/// which `named` says in words; `None` when it does not.
pub fn policy_denial(config: &Value, capability: &str, named: &str) -> Option<String> {
    let policy = &config["managedPolicy"];
    (policy["limits"][capability] == false).then(|| {
        let name = policy["organization"].as_str().map(str::trim);
        let name = name.filter(|name| !name.is_empty());
        let name = name.unwrap_or("Your organization");
        format!("{name}'s policy does not allow {named}.")
    })
}

/// `globalIdleCompaction`: when idle threads are compacted; none from a server that has no such
/// setting. A mode of a later server comes back by its name.
pub fn idle_compaction(settings: &Value) -> Option<String> {
    if let Some(mode) = settings["idleCompaction"].as_str() {
        return Some(mode.to_owned());
    }
    match settings.get("compactIdleThreads")? {
        // A mode under the switch's old name, from a server between the two.
        Value::String(mode) => Some(mode.clone()),
        Value::Bool(true) => Some(BEFORE_CACHE_EXPIRES.into()),
        _ => Some(ON_RETURN.into()),
    }
}

/// `readsIdleCompactionModes`: a server from before the modes has a switch alone, which cannot
/// say "never".
pub fn reads_idle_compaction_modes(settings: &Value) -> bool {
    settings
        .get("idleCompaction")
        .is_some_and(|mode| !mode.is_null())
        || settings["compactIdleThreads"].is_string()
}

/// `idleCompactionPatch`: the setting to write for `mode`, and its value, as this server reads it.
pub fn idle_compaction_change(settings: &Value, mode: &str) -> (&'static str, Value) {
    if !settings["idleCompaction"].is_null() {
        ("idleCompaction", json!(mode))
    } else if reads_idle_compaction_modes(settings) {
        ("compactIdleThreads", json!(mode))
    } else {
        ("compactIdleThreads", json!(mode == BEFORE_CACHE_EXPIRES))
    }
}

/// `usageModelFilter`: the models that this environment's usage counts, or leaves out. The server
/// applies it only when a request for its usage carries it, and takes no change of it: it is
/// written by hand in the server's `settings.json`. None for one that leaves nothing out
/// (`canonicalModelFilter`): an empty `exclude`, but not an empty `include`, which counts no model.
pub fn usage_model_filter(settings: &Value) -> Option<&Value> {
    let filter = settings.get("usageModelFilter")?;
    let filters = |(field, list): (&String, &Value)| {
        !list.is_null() && (field == "include" || *list != json!([]))
    };
    filter.as_object()?.iter().any(filters).then_some(filter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_compaction_is_read_from_every_generation_of_servers() {
        let read = |settings: Value| idle_compaction(&settings);
        assert_eq!(read(json!({})), None);
        assert_eq!(read(json!(null)), None);
        assert_eq!(
            read(json!({"compactIdleThreads": false})).as_deref(),
            Some(ON_RETURN)
        );
        assert_eq!(
            read(json!({"compactIdleThreads": true})).as_deref(),
            Some(BEFORE_CACHE_EXPIRES)
        );
        assert_eq!(
            read(json!({"compactIdleThreads": "off"})).as_deref(),
            Some(NEVER)
        );
        // The newer setting wins, and a mode of a later server keeps its name.
        assert_eq!(
            read(json!({"compactIdleThreads": true, "idleCompaction": "off"})).as_deref(),
            Some(NEVER)
        );
        assert_eq!(
            read(json!({"compactIdleThreads": false, "idleCompaction": "weekly"})).as_deref(),
            Some("weekly")
        );
    }

    #[test]
    fn idle_compaction_is_written_as_the_server_reads_it() {
        let modes = json!({"idleCompaction": "onReturn", "compactIdleThreads": false});
        assert!(reads_idle_compaction_modes(&modes));
        assert_eq!(
            idle_compaction_change(&modes, NEVER),
            ("idleCompaction", json!("off"))
        );
        let named = json!({"compactIdleThreads": "onReturn"});
        assert!(reads_idle_compaction_modes(&named));
        assert_eq!(
            idle_compaction_change(&named, NEVER),
            ("compactIdleThreads", json!("off"))
        );
        let switch = json!({"compactIdleThreads": false});
        assert!(!reads_idle_compaction_modes(&switch));
        assert_eq!(
            idle_compaction_change(&switch, BEFORE_CACHE_EXPIRES),
            ("compactIdleThreads", json!(true))
        );
        assert_eq!(
            idle_compaction_change(&switch, ON_RETURN),
            ("compactIdleThreads", json!(false))
        );
    }

    #[test]
    fn a_usage_filter_that_is_none_is_not_sent() {
        assert_eq!(usage_model_filter(&json!({})), None);
        assert_eq!(usage_model_filter(&json!({"usageModelFilter": null})), None);
        assert_eq!(usage_model_filter(&json!({"usageModelFilter": "x"})), None);
        let filter = json!({"include": [{"model": "a"}], "exclude": [{"model": "b"},
            {"provider": "codex", "model": "c"}]});
        let settings = json!({"usageModelFilter": filter});
        assert_eq!(usage_model_filter(&settings), Some(&filter));
        // A later server's way to filter goes with the request too.
        let later = json!({"usageModelFilter": {"providers": ["codex"]}});
        assert!(usage_model_filter(&later).is_some());
    }

    #[test]
    fn a_usage_filter_that_includes_no_model_goes_as_it_is() {
        for filter in [
            json!({"include": []}),
            json!({"include": [], "exclude": [{"model": "b"}]}),
        ] {
            let settings = json!({"usageModelFilter": filter});
            assert_eq!(usage_model_filter(&settings), Some(&filter));
        }
        // An empty `exclude` leaves nothing out.
        for filter in [json!({}), json!({"exclude": []})] {
            let settings = json!({"usageModelFilter": filter});
            assert_eq!(usage_model_filter(&settings), None);
        }
    }
}
