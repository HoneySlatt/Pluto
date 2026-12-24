//! What the server says has changed on the forges (`pullRequests.subscribeRefreshes`, T3's
//! `appendPullRequestRefreshLog` and `pullRequestRefreshMatchesRef`): which reads are old.

use serde_json::Value;

use super::Reference;

/// The last signal received, by which a lost one is noticed.
#[derive(Debug, Default)]
pub struct Refreshes {
    last: Option<Value>,
}

/// What a signal says is old.
#[derive(Debug)]
pub struct Change {
    /// `None` for everything.
    scope: Option<Value>,
    /// An agent's turn ended: what one pull request says may have moved, not which there are.
    pub turn: bool,
}

impl Refreshes {
    /// What `signal` changes; `None` when it is the last one again, which a connection that comes
    /// back repeats, or the start of a server where nothing changed yet. An older server sends
    /// its revisions alone.
    pub fn take(&mut self, signal: &Value) -> Option<Change> {
        let revision = signal["revision"].as_u64().or(signal.as_u64())?;
        let event = match signal.is_object() {
            true => signal.clone(),
            false => serde_json::json!({"revision": revision}),
        };
        if self.last.is_none() && revision == 0 || self.last.as_ref() == Some(&event) {
            return None;
        }
        // One was missed, or the server started anew: nothing tells what the lost ones covered.
        let missed = match &self.last {
            None => revision > 1,
            Some(last) => {
                last["streamId"] != event["streamId"]
                    || last["revision"].as_u64().map(|last| last + 1) != Some(revision)
            }
        };
        let change = Change {
            scope: event.get("scope").filter(|_| !missed).cloned(),
            turn: !missed && event["reason"] == "turn",
        };
        self.last = Some(event);
        Some(change)
    }
}

impl Change {
    /// Whether it covers `target`, which the server reads through the project `served` when it has
    /// said so.
    pub fn covers(&self, target: &Reference, served: Option<&str>) -> bool {
        let Some(scope) = &self.scope else {
            return true;
        };
        let list = |key: &str| scope[key].as_array().into_iter().flatten();
        let in_repository = |of: &Value| {
            let repository = of["repository"].as_str().unwrap_or_default();
            target.beside(of["host"].as_str(), repository)
        };
        let repositories = || list("repositories");
        if let Some(one) = scope.get("reference").filter(|one| one.is_object()) {
            // The scope names every copy of the repository that this pull request may be read
            // through.
            return one["number"].as_u64() == Some(target.number)
                && (in_repository(one) || repositories().any(in_repository));
        }
        if repositories().any(in_repository) {
            return true;
        }
        let projects: Vec<&str> = list("projectIds")
            .chain([&scope["projectId"]])
            .filter_map(Value::as_str)
            .collect();
        if projects.is_empty() || projects.contains(&target.project.as_str()) {
            return true;
        }
        match (served, &target.host) {
            (Some(served), _) => projects.contains(&served),
            // The project it is served through is not known yet: any on its host may be the one.
            (None, Some(host)) => {
                let same = |of: &Value| {
                    of["host"]
                        .as_str()
                        .is_some_and(|h| h.eq_ignore_ascii_case(host))
                };
                repositories().next().is_none() || repositories().any(same)
            }
            (None, None) => false,
        }
    }
}
