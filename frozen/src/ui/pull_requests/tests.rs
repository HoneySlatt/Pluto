//! The list of pull requests, and the page of one against a forge that is not there.

use super::*;
use serde_json::json;

mod acting;
mod agents;
mod artifacts;
mod code;
mod diffs;
mod doubts;
mod fake;
mod keyboard;
mod limits;
mod moving;
mod offline;
mod opening;
mod pictures;
mod reading;
mod reads;
mod remarks;
mod stacks;
mod states;
mod viewed;
mod writing;

#[test]
fn other_forges_get_the_neutral_mark() {
    assert_eq!(provider_icon("github"), "sc-github");
    assert_eq!(provider_icon("gitlab"), "sc-gitlab");
    assert_eq!(provider_icon("forgejo"), "sc-forgejo");
    assert_eq!(provider_icon("bitbucket"), "git-pull-request-arrow");
    assert_eq!(provider_icon("azure-devops"), "git-pull-request-arrow");
}

fn entry(number: u64, author: &str, review: bool) -> Value {
    json!({"number": number, "host": "github.com", "author": {"login": author},
           "viewerReviewRequested": review, "state": "open", "title": format!("PR {number}"),
           "repository": "o/r", "headBranch": "b", "updatedAt": format!("2026-10-0{number}T00:00:00Z"),
           "additions": 0, "deletions": 0})
}

#[test]
fn groups_follow_involvement() {
    let viewers = json!({"github.com": "me"});
    let groups = group_entries(
        vec![
            entry(1, "other", true),
            entry(2, "me", false),
            entry(3, "x", false),
        ],
        &viewers,
    );
    let keys: Vec<&str> = groups.iter().map(|g| g.key).collect();
    assert_eq!(keys, ["authored", "reviewRequested", "others"]);
}

#[test]
fn merge_readiness_puts_approved_passing_first() {
    let mut a = entry(1, "x", false);
    let mut b = entry(2, "x", false);
    b["checksState"] = json!("passing");
    b["reviewDecision"] = json!("approved");
    a["mergeability"] = json!("conflicting");
    let mut groups = vec![Group {
        key: "others",
        label: "Others",
        entries: vec![a, b],
    }];
    sort_groups(&mut groups, "ready");
    assert_eq!(groups[0].entries[0]["number"], 2);
}
