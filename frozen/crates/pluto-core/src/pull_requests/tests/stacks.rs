//! Pull requests that are merged together: how they are read, what is sent for them, and what is
//! known of them after. The words of the forges are those of T3's `githubStackActions.ts` and
//! `githubStackRebase.ts`.

use super::writes::{SHA, ended, no, set, whole};
use super::*;
use crate::forge::Terms;
use crate::pull_requests::rights::Method;
use crate::pull_requests::stacks::{Scope, Stack, same_commit};
use crate::pull_requests::writes::{Ending, KEY, Write, Writes, changed_by};

fn layer(number: u64, more: Value) -> Value {
    let layer = json!({"number": number, "title": format!("Part {number}"), "isDraft": false,
        "headSha": sha(number), "headBranch": format!("part-{number}"), "state": "open"});
    with(layer, more)
}

fn sha(number: u64) -> String {
    match number {
        12 => SHA.to_owned(),
        number => format!("{number:040x}"),
    }
}

/// Ten is merged; twelve goes into eleven, and thirteen into twelve.
fn stack() -> Value {
    json!({"id": "s", "number": 4, "url": "https://github.com/Ada/Engine/stacks/4", "base": "main",
        "layers": [layer(10, json!({"state": "merged"})), layer(11, json!({})),
            layer(12, json!({})), layer(13, json!({}))]})
}

fn scope(numbers: &[u64]) -> Scope {
    Scope {
        stack: 4,
        heads: numbers
            .iter()
            .map(|number| (*number, sha(*number)))
            .collect(),
    }
}

fn merge(auto: bool) -> Write {
    Write::MergeStack {
        method: Method::Squash,
        sha: SHA.into(),
        auto,
        scope: scope(&[11, 12]),
    }
}

fn rebase() -> Write {
    Write::RebaseStack {
        top: 13,
        scope: scope(&[11, 12, 13]),
    }
}

#[test]
fn a_merge_takes_what_is_below_and_not_merged_yet() {
    let stack = Stack::read(&stack(), 12).unwrap();
    assert_eq!(
        (stack.number, stack.base.as_str(), stack.position(12)),
        (4, "main", Some(2))
    );
    let numbers = |own| {
        let layers = stack.merged_with(own);
        layers
            .iter()
            .map(|layer| layer.number)
            .collect::<Vec<u64>>()
    };
    assert_eq!(numbers(12), [11, 12]);
    assert_eq!(numbers(13), [11, 12, 13]);
    assert_eq!(numbers(10), [0; 0]);
    assert_eq!(numbers(99), [0; 0]);
    assert_eq!(stack.unmerged().len(), 3);
    assert_eq!(stack.top(), Some(13));
    assert_eq!(stack.scope(&stack.merged_with(12)), Ok(scope(&[11, 12])));
    assert_eq!(stack.layers[1].name(), "Part 11");
}

/// A merge names every pull request that it merges: one that cannot be read is not left out.
#[test]
fn a_stack_that_cannot_be_read_whole_is_not_read() {
    let changed = |at: &str, to: Value| Stack::read(&set(stack(), at, to), 12);
    assert_eq!(changed("/layers/1/number", json!("eleven")), None);
    assert_eq!(changed("/layers/1/state", Value::Null), None);
    assert_eq!(changed("/number", json!(0)), None);
    assert_eq!(changed("/layers", json!({"0": 11})), None);
    // Nor is one that says nothing of the pull request that it was read for.
    assert_eq!(Stack::read(&stack(), 14), None);
    for odd in [
        json!("odd"),
        json!({}),
        json!([1]),
        json!({"number": 4, "layers": []}),
    ] {
        assert_eq!(Stack::read(&odd, 12), None, "{odd}");
    }
    // What the contract lets it leave out, and what a later server may say.
    let bare = json!({"number": 4, "layers": [{"number": 11, "headBranch": "mill\n", "state": "open"},
        {"number": 12, "headBranch": "wind", "state": "parked"}]});
    let bare = Stack::read(&bare, 12).unwrap();
    assert_eq!(bare.layers[0].name(), "mill");
    assert_eq!(bare.layers[1].standing, Standing::Unknown("parked".into()));
    assert_eq!(
        bare.scope(&bare.merged_with(12)),
        Err(11),
        "its commit is not known"
    );
}

#[test]
fn a_commit_may_be_written_short() {
    assert!(same_commit(SHA, SHA) && same_commit(SHA, &SHA[..7]));
    assert!(same_commit(&SHA[..10].to_uppercase(), SHA));
    assert!(!same_commit(SHA, &SHA[..6]) && !same_commit(SHA, "") && !same_commit(SHA, &sha(11)));
}

#[test]
fn each_action_on_a_stack_names_the_commits_that_were_read() {
    let heads = |numbers: &[u64]| -> Value {
        let heads = numbers
            .iter()
            .map(|number| json!({"number": number, "headSha": sha(*number)}));
        heads.collect()
    };
    let place = json!({"projectId": "p1", "host": "github.com", "repository": "Ada/Engine",
        "number": 12, "stackNumber": 4});
    let merges = |name: &str| {
        with(
            place.clone(),
            json!({"action": name, "mergeMethod": "squash",
            "expectedHeadSha": SHA, "expectedStackHeads": heads(&[11, 12])}),
        )
    };
    let cases = [
        (merge(false), merges("merge")),
        (merge(true), merges("enable-auto-merge")),
        (
            Write::DisarmStack(4),
            with(place.clone(), json!({"action": "disable-auto-merge"})),
        ),
        (
            rebase(),
            // It is asked of the last one.
            with(
                place.clone(),
                json!({"number": 13, "action": "update-branch",
                "updateMethod": "rebase", "expectedStackHeads": heads(&[11, 12, 13])}),
            ),
        ),
    ];
    for (write, payload) in cases {
        let request = Writes::default()
            .start(&reference(12), write.clone())
            .unwrap();
        assert_eq!(
            (request.method, request.payload),
            ("pullRequests.runAction", payload)
        );
        assert_eq!(write.is_tied(), !matches!(write, Write::DisarmStack(_)));
        assert_eq!(
            write.needs_the_host(),
            matches!(write, Write::RebaseStack { .. })
        );
    }
}

#[test]
fn a_stack_is_acted_on_where_the_forge_and_the_account_can() {
    let armed = json!({"autoMergeEnabled": true});
    let able = set(whole(), "/capabilities/stackAutoMerge", json!(true));
    let able = set(able, "/viewerPermissions/stackRebase", json!(true));
    let may = |value: &Value, write: Write| read(value.clone()).may(&write);
    assert!(may(&able, merge(false)) && may(&able, merge(true)) && may(&able, rebase()));
    assert!(!may(&able, Write::DisarmStack(4)));
    assert!(may(&with(able.clone(), armed), Write::DisarmStack(4)));
    // GitCafe says nothing of auto-merge, and an account may not rewrite the branches.
    assert!(may(&whole(), merge(false)) && !may(&whole(), merge(true)) && !may(&whole(), rebase()));
    let alone = set(able.clone(), "/capabilities/stackActions", json!(false));
    for write in [merge(false), merge(true), rebase()] {
        assert!(!may(&alone, write.clone()), "{write:?}");
    }
    assert!(
        read(alone).rights.stacks,
        "what is merged with it is still told"
    );
    for changes in [
        json!({"isDraft": true}),
        json!({"state": "closed"}),
        json!({"headSha": sha(11)}),
        json!({"mergeability": "conflicting"}),
    ] {
        assert!(
            !may(&with(able.clone(), changes.clone()), merge(false)),
            "{changes}"
        );
    }
    // What it names ends with this one, at the commit that was read.
    for heads in [
        vec![],
        vec![(12, sha(13))],
        vec![(12, sha(12)), (13, sha(13))],
    ] {
        let scope = Scope { stack: 4, heads };
        let write = Write::MergeStack {
            method: Method::Squash,
            sha: SHA.into(),
            auto: false,
            scope,
        };
        assert!(!may(&able, write.clone()), "{write:?}");
    }
}

/// One write at a time for a pull request: those of a stack that is on its way are all held.
#[test]
fn nothing_else_leaves_for_a_pull_request_that_is_merged_with_another() {
    let mut writes = Writes::default();
    let request = writes.start(&reference(12), merge(false)).unwrap();
    assert_eq!(writes.start(&reference(11), Write::Close), None);
    assert_eq!(writes.busy(&reference(11)), Some(&merge(false)));
    let elsewhere = Reference::new("p1", Some("github.com"), "ada/other", 11);
    assert!(writes.start(&elsewhere, Write::Close).is_some());
    assert!(writes.start(&reference(13), Write::Close).is_some());
    let stands = Reference::new("p2", None, "ada/engine", 14);
    let two = Write::RebaseStack {
        top: 14,
        scope: scope(&[11, 14]),
    };
    assert_eq!(
        writes.start(&stands, two),
        None,
        "one of its own is on its way"
    );
    assert!(request.key.starts_with(KEY));
    writes.answer(&request.key, &Ok(Value::Null), Instant::now());
    assert!(writes.start(&reference(11), Write::Close).is_some());

    let changed = changed_by(&reference(12), &merge(false));
    assert_eq!(changed, [reference(12), reference(11)]);
    assert_eq!(changed_by(&reference(12), &Write::Close), [reference(12)]);
}

#[test]
fn what_became_of_a_stack_is_said_as_far_as_it_is_known() {
    let terms = Terms::of("github");
    let told = |write: Write, said: &str| {
        let (_, settled) = ended(write, &[no(said)]);
        (settled.ending.clone(), settled.told(terms))
    };
    // It goes on by itself on GitHub.
    let running = "The merge is still running on GitHub. Check its status there before submitting \
                   another request.";
    let (ending, (title, _)) = told(merge(false), running);
    assert!(matches!(ending, Ending::Unknown(_)), "{ending:?}");
    assert_eq!(
        title,
        "No clear answer came: it is not known whether the stack was merged"
    );
    let refused = "GitHub refused the stack merge. Check the stack's branch rules and merge \
                   requirements.";
    let (ending, (title, why)) = told(merge(false), refused);
    assert!(matches!(ending, Ending::Refused(_)));
    assert_eq!(
        (title.as_str(), why.as_deref()),
        ("Could not merge the stack", Some(refused))
    );
    // A rebase stops where it stands.
    let half = "PR #12 conflicts with the layer below it. 1 layers were rebased; resolve #12 with \
                `gh stack rebase` and push.";
    let (ending, (title, _)) = told(rebase(), half);
    assert!(matches!(ending, Ending::Partly(_)));
    assert_eq!(
        title,
        "The stack was not rebased whole: some of its branches may already be"
    );
    for before in [
        "PR #11 conflicts with the layer below it. 0 layers were rebased; resolve it and push.",
        "The stack changed. Refresh it before trying again.",
    ] {
        let (ending, (title, _)) = told(rebase(), before);
        assert!(matches!(ending, Ending::Refused(_)), "{before}");
        assert_eq!(title, "Could not rebase the stack");
    }
    let (ending, _) = told(
        rebase(),
        "PR #14 conflicts with the layer below it. 10 layers were rebased; resolve it and push.",
    );
    assert!(matches!(ending, Ending::Partly(_)));
}

/// GitHub merges a stack by itself, and the server asks it how that goes (`runGitHubStackAction`): a
/// question that is refused says nothing of the merge.
#[test]
fn a_merge_that_may_have_started_is_not_said_to_be_refused() {
    let end = |write: Write, said: &str| ended(write, &[no(said)]).1.ending;
    for said in [
        "GitHub returned HTTP 403.",
        "GitHub returned HTTP 404.",
        "GitHub returned HTTP 429.",
        "GitHub API rate limit exceeded.",
    ] {
        assert!(
            matches!(end(merge(false), said), Ending::Unknown(_)),
            "{said}"
        );
    }
    // It said no, or it was not asked.
    for said in [
        "GitHub refused the stack merge. Check the stack's branch rules and merge requirements.",
        "The stack changed. Refresh it before trying again.",
        "The stack changed since it was read. Refresh it and try again.",
        "This operation is not supported for this stack.",
        "Review the new commits first.",
        UNKNOWN_REQUEST,
    ] {
        assert!(
            matches!(end(merge(false), said), Ending::Refused(_)),
            "{said}"
        );
    }
    // To arm it is one request.
    let said = "GitHub returned HTTP 403.";
    assert!(matches!(end(merge(true), said), Ending::Refused(_)));
}

/// Nobody knows whether the stack was merged: neither do those of its other pull requests.
#[test]
fn a_doubt_about_a_stack_holds_all_of_it() {
    let now = Instant::now();
    let mut writes = Writes::default();
    writes.start(&reference(12), merge(false)).unwrap();
    writes.lost(now);
    for number in [11, 12] {
        let own = reference(number);
        assert_eq!(writes.start(&own, Write::Close), None, "{number}");
        assert!(writes.unread(&own).is_some_and(|unread| unread.doubt));
        assert!(matches!(
            writes.told(&own).map(|settled| &settled.ending),
            Some(Ending::Unknown(_))
        ));
        // Nobody looked yet: it is not put away.
        writes.dismiss(&own);
        assert!(writes.told(&own).is_some(), "{number}");
    }
    assert!(writes.start(&reference(13), Write::Close).is_some());
    // Each is free once its own page was read again.
    writes.read(&reference(11));
    assert!(writes.unread(&reference(11)).is_none());
    assert_eq!(writes.start(&reference(12), Write::Close), None);
    // One that holds both waits for both.
    assert_eq!(writes.start(&reference(12), merge(false)), None);
    writes.read(&reference(12));
    assert!(writes.start(&reference(11), Write::Close).is_some());
    assert!(writes.start(&reference(12), Write::Close).is_some());

    // The doubt may be about one of them alone: the others are free, all of them together are not.
    let mut writes = Writes::default();
    writes.start(&reference(11), Write::Close).unwrap();
    writes.lost(now);
    assert_eq!(writes.start(&reference(12), merge(false)), None);
    assert!(writes.start(&reference(12), Write::Close).is_some());
}

/// Rebased in part, its other branches may be written again already.
#[test]
fn a_stack_that_was_rebased_in_part_holds_all_of_it() {
    let half = "PR #13 conflicts with the layer below it. 2 layers were rebased; resolve it.";
    let (writes, settled) = ended(rebase(), &[no(half)]);
    assert!(matches!(settled.ending, Ending::Partly(_)));
    for number in [11, 12, 13] {
        assert!(writes.unread(&reference(number)).is_some(), "{number}");
    }
    // What was refused, or done, holds nobody else.
    let (writes, _) = ended(
        rebase(),
        &[no("The stack changed. Refresh it before trying again.")],
    );
    assert!(writes.unread(&reference(11)).is_none());
}

/// It is read with its page on a forge that has any, again with what tells that it changed, and
/// never by the clock.
#[test]
fn a_stack_is_read_with_the_page_that_it_shows_on() {
    let mut desk = Desk::showing(12);
    for request in desk.look() {
        match request.method {
            "pullRequests.detail" => desk.answer(&request, whole()),
            _ => desk.answer(&request, activity()),
        }
    }
    let asked = desk.look();
    assert_eq!(names(&asked), ["stack"]);
    desk.answer(&asked[0], stack());
    let read = desk.shown().stack.value().unwrap().as_ref().unwrap();
    assert_eq!(read.layers.len(), 4);
    assert!(!names(&desk.after(300)).contains(&"stack"));
    desk.cache.written(&reference(12));
    assert!(names(&desk.look()).contains(&"stack"));

    // A forge without any is not asked.
    let mut desk = Desk::showing(12);
    desk.open(detail(12));
    assert_eq!(names(&desk.look()), [""; 0]);
}
