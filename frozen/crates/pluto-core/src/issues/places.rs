//! The repositories that a new issue can be written in: those of the projects on a git host.
//!
//! The server names the repositories of a list, one project for each, and leaves out those that the
//! list is narrowed away from. The projects' own say the others (`issueBindings`).

use std::collections::HashMap;

use super::list::{Scope, Tracker};
use super::tracker_name;
use crate::change_request::ProjectRepository;
use crate::model::Project;

/// A repository, and whether an issue can be created in it from here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub scope: Scope,
    /// The project it is read through.
    pub title: String,
    /// What its tracker can do; `None` when the server did not say.
    pub tracker: Option<Tracker>,
}

impl Place {
    /// Those of the `projects`, in their order. `named` are the ones that the server named: a fork
    /// has two, and only the server says which.
    pub(super) fn all(projects: &[Project], named: &[Scope], trackers: &[Tracker]) -> Vec<Self> {
        let own = projects.iter().filter_map(|project| {
            let identity = project.repository_identity.as_ref()?;
            let of = ProjectRepository::of(identity)?;
            Some(Scope {
                project: project.id.clone(),
                tracker: identity["provider"].as_str()?.to_owned(),
                host: Some(of.host),
                scope: of.repository,
            })
        });
        let titles: HashMap<&str, &str> = projects
            .iter()
            .map(|project| (&*project.id, &*project.title))
            .collect();
        // The hosts of those found so far, by their tracker and their name: comparing each with all
        // the others takes seconds for thousands of projects.
        let mut found: HashMap<(String, String), Vec<Option<String>>> = HashMap::new();
        let mut places: Vec<Self> = Vec::new();
        for scope in own.chain(named.iter().cloned()) {
            // Pluto writes to the git hosts alone (ADR-0103).
            if !matches!(&*scope.tracker, "github" | "gitlab" | "forgejo") {
                continue;
            }
            let Some(title) = titles.get(&*scope.project) else {
                continue;
            };
            let of = (scope.tracker.clone(), scope.scope.to_lowercase());
            let host = scope.host.as_ref().map(|host| host.to_lowercase());
            let hosts = found.entry(of).or_default();
            // As `Scope::same_place`: one without a host may be on any.
            let same = |one: &Option<String>| one.is_none() || host.is_none() || *one == host;
            if hosts.iter().any(same) {
                continue;
            }
            hosts.push(host);
            let name = scope.host.as_deref().unwrap_or_default();
            let tracker = trackers.iter().find(|one| one.is(&scope.tracker, name));
            places.push(Self {
                title: crate::forge::one_line(title),
                tracker: tracker.cloned(),
                scope,
            });
        }
        places
    }

    /// Why no issue can be created there; `None` when one can.
    pub fn trouble(&self) -> Option<String> {
        let name = tracker_name(&self.scope.tracker);
        match &self.tracker {
            // The list says it, and leaves out the trackers of the projects that its filters hide.
            None => Some(format!(
                "The list does not say what {name} can do. Show this project in its filters first."
            )),
            Some(tracker) if !tracker.configured => {
                let detail = tracker.detail.clone();
                Some(detail.unwrap_or_else(|| super::SIGNED_OUT.to_owned()))
            }
            Some(tracker) if !tracker.creates => Some(format!(
                "An issue cannot be created on {name} from this server."
            )),
            Some(_) => None,
        }
    }
}
