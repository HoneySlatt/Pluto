//! What the server sends, in the shapes of T3's own tests (`WorkflowStore.test.ts`,
//! `Workflows.test.ts`, `WorkflowRuntime.test.ts`, `client-runtime/workflows.test.ts`), and what
//! a later server or a broken one could send instead.

use serde_json::{Value, json};

use super::*;
use crate::timeline::parse_time;

fn at(minute: u32) -> String {
    format!("2026-11-01T00:{minute:02}:00.000Z")
}

/// `base` with `fields` in place of its own.
fn with(mut base: Value, fields: Value) -> Value {
    if let (Some(base), Value::Object(fields)) = (base.as_object_mut(), fields) {
        base.extend(fields);
    }
    base
}

fn run(id: &str, fields: Value) -> Value {
    let base = json!({"runId": id, "workflow": "release", "version": 1, "title": id,
        "status": "running", "detail": null, "result": null, "pauses": 0, "retired": false,
        "resumesAt": null, "parentRunId": null, "parentStep": null, "startedAt": at(0),
        "updatedAt": at(0), "endedAt": null});
    with(base, fields)
}

fn step(name: &str, kind: &str, from: u32, to: Option<u32>, fields: Value) -> Value {
    let base = json!({"name": name, "kind": kind,
        "status": if to.is_some() { "completed" } else { "running" }, "attempts": 1,
        "detail": null, "threadId": null, "environmentId": null, "result": null, "said": null,
        "startedAt": at(from), "endedAt": to.map(at)});
    with(base, fields)
}

fn question(run: &str, fields: Value) -> Value {
    let base = json!({"runId": run, "name": "approve", "askedAt": at(1), "thread": null,
        "request": {"title": "Ship?", "choices": ["Yes", "No"]}});
    with(base, fields)
}

fn listing(runs: Value, questions: Value) -> Listing {
    let mut listing = Listing::default();
    listing.read(&json!({"workflows": [], "runs": runs, "questions": questions}));
    assert!(!listing.unread, "{listing:?}");
    listing
}

fn tree(runs: Value, questions: Value) -> Tree {
    let listing = listing(runs, questions);
    Tree::new(&listing.runs, &listing.questions)
}

fn ids(nodes: &[Node]) -> Vec<&str> {
    nodes.iter().map(|node| node.run.id.as_str()).collect()
}

/// A story of `steps`, in a run with `fields`.
fn feed(fields: Value, steps: Value, children: Value) -> (Arc<Run>, Feed) {
    let detail = json!({"run": run("r", fields), "steps": steps, "references": [],
        "children": children});
    let detail = Detail::read(&detail).unwrap();
    let feed = Feed::new(&detail.run, &detail.steps, &detail.children);
    (detail.run, feed)
}

fn told(feed: &Feed) -> Vec<String> {
    let entries = feed.entries.iter().map(|entry| match entry {
        Entry::Quick(steps) => {
            let names: Vec<_> = steps.iter().map(|step| step.name.as_str()).collect();
            format!("quick:{}", names.join(","))
        }
        _ => {
            let names: Vec<_> = entry
                .beats()
                .iter()
                .map(|beat| match &beat.child {
                    Some(child) => format!("run:{}", child.title),
                    None => beat.step.name.clone(),
                })
                .collect();
            names.join("+")
        }
    });
    entries.collect()
}

#[test]
fn a_whole_list_is_read_and_a_change_applied_as_a_fresh_list_would_show_it() {
    let mut listing = Listing::default();
    listing.read(&json!({
        "workflows": [{"name": "release", "version": 3, "triggers": ["daily at 09:00"],
            "asks": [{"kind": "merge", "label": "Merges"}]}],
        "runs": [run("c", json!({"startedAt": at(3)})), run("b", json!({"startedAt": at(2)})),
            run("a", json!({}))],
        "questions": [question("b", json!({})), question("c", json!({"kind": "merge"}))],
        "definition": {"revision": 4, "problem": "merge.ts does not load"},
        "unlisted": {"runs": 2, "questions": 1},
    }));
    assert_eq!(listing.workflows, 1);
    assert_eq!(listing.kind_label("merge"), "Merges");
    assert_eq!(listing.kind_label(""), "Other");
    let loaded = listing.loaded.clone().unwrap();
    assert_eq!(
        (loaded.revision, loaded.problem.as_deref()),
        (4, Some("merge.ts does not load"))
    );
    assert_eq!(
        listing.unlisted,
        Unlisted {
            runs: 2,
            questions: 1
        }
    );

    let title = json!({"request": {"title": "Ship now?"}});
    listing.read(&json!({"_tag": "changed",
        "runs": [run("b", json!({"startedAt": at(2), "status": "completed"})),
            run("d", json!({"startedAt": at(4)}))],
        "removed": ["a"],
        "questions": [question("d", json!({"askedAt": at(2)})), question("c", title)],
        "closed": [{"runId": "b", "name": "approve"}]}));
    let runs: Vec<_> = listing
        .runs
        .iter()
        .map(|run| (run.id.as_str(), &run.status))
        .collect();
    let running = &Status::Running;
    assert_eq!(
        runs,
        [("d", running), ("c", running), ("b", &Status::Completed)]
    );
    let asked: Vec<_> = listing
        .questions
        .iter()
        .map(|q| (&*q.run, &*q.title))
        .collect();
    assert_eq!(asked, [("c", "Ship now?"), ("d", "Ship?")]);
    // What a change does not carry stays, but for what is left out, whose absence means nothing.
    assert_eq!(listing.kind_label("merge"), "Merges");
    assert!(listing.loaded.is_some() && !listing.unread);
    assert_eq!(listing.unlisted, Unlisted::default());

    // A connection that comes back begins with a whole list again.
    listing.read(&json!({"workflows": [], "runs": [], "questions": []}));
    assert!(listing.runs.is_empty() && listing.questions.is_empty() && listing.loaded.is_none());
    assert_eq!(listing.revision, 3);
}

#[test]
fn what_a_later_or_broken_server_sends_is_shown_as_unknown_and_never_a_crash() {
    let mut listing = Listing::default();
    let mut odd = run(
        "odd",
        json!({"status": "hibernating", "tags": "none", "pauses": "many",
        "progress": 4, "subject": {"title": "no kind"}, "endedAt": 12}),
    );
    odd["parentRunId"] = json!("odd");
    listing.read(&json!({"runs": [odd, {"title": "no id"}, 7], "questions": [{"runId": "odd"}]}));
    assert!(listing.unread);
    assert_eq!(listing.runs.len(), 1);
    let odd = &listing.runs[0];
    assert_eq!(odd.status, Status::Unknown("hibernating".into()));
    assert!(odd.tags.is_empty() && odd.subject.is_none() && !odd.ended());
    assert_eq!(odd.parent, None);
    let tree = Tree::new(&listing.runs, &listing.questions);
    assert_eq!(tree.roots[0].state(), ("hibernating", Tone::Quiet));
    assert_eq!(tree.roots[0].now(), "hibernating");

    for frame in [
        json!(null),
        json!([]),
        json!({"_tag": "paged"}),
        json!({"runs": {}}),
    ] {
        let mut listing = Listing::default();
        listing.read(&frame);
        assert!(listing.unread && listing.runs.is_empty(), "{frame}");
    }
    // The next whole list says all there is.
    listing.read(&json!({"workflows": [], "runs": [], "questions": []}));
    assert!(!listing.unread);

    // No server sends a run without its name for one, but a title is all that is shown of it.
    let bare = Detail::read(&json!({"run": {"runId": "bare"}})).unwrap();
    assert_eq!(
        (&*bare.run.title, &bare.run.status),
        ("bare", &Status::Unknown(String::new()))
    );
    assert_eq!(Detail::read(&json!({"steps": []})), None);
    let steps = json!([
        step("s", "teleport", 0, Some(1), json!({"status": "lost"})),
        {}
    ]);
    let detail = Detail::read(&json!({"run": run("r", json!({})), "steps": steps})).unwrap();
    assert!(detail.unread);
    assert_eq!(detail.steps[0].kind, StepKind::Unknown("teleport".into()));
    assert_eq!(detail.steps[0].status, StepStatus::Unknown("lost".into()));
    // Never folded with the quick ones: it is nothing that Pluto knows to be done.
    let feed = Feed::new(&detail.run, &detail.steps, &[]);
    assert!(matches!(feed.entries[..], [Entry::Beat(_)]));
}

#[test]
fn a_question_shows_what_can_be_read_of_what_its_workflow_handed_over() {
    let read = |request: Value| {
        let mut listing = listing(
            json!([]),
            json!([question("r", json!({"request": request}))]),
        );
        Arc::unwrap_or_clone(listing.questions.remove(0))
    };
    let choice = |value: &str, description: Option<&str>, needs_reason| Choice {
        value: value.into(),
        description: description.map(Into::into),
        needs_reason,
    };
    let asked = read(json!({"title": "Build this?", "choices": ["Yes", 2, "No"],
        "choiceDetails": [{"value": "No", "description": "It is closed", "requireReason": true}],
        "links": [{"label": "The request", "url": "https://example.com/1"},
            {"label": "Script", "url": "javascript:alert(1)"},
            {"label": "File", "url": "file:///etc/passwd"},
            {"label": "Broken", "url": "not a url"},
            {"label": " ", "url": "https://example.com/2"}],
        "data": {"body": "Diff is small."}}));
    assert_eq!(
        asked.choices,
        [
            choice("Yes", None, false),
            choice("No", Some("It is closed"), true)
        ]
    );
    let links: Vec<_> = asked.links.iter().map(|link| &*link.url).collect();
    assert_eq!(links, ["https://example.com/1"]);
    assert_eq!(asked.body.as_deref(), Some("Diff is small."));

    for request in [
        json!(null),
        json!("Go on?"),
        json!({"title": "  ", "choices": "Yes"}),
    ] {
        let asked = read(request);
        assert_eq!(asked.title, "approve");
        assert!(asked.choices.is_empty() && asked.links.is_empty() && asked.body.is_none());
    }
}

#[test]
fn a_reference_is_named_and_opened_by_what_it_is() {
    let read = |value: Value| Reference::read(&value).unwrap();
    let pull = read(
        json!({"kind": "pullRequest", "key": "k", "title": "Fix", "url": null,
        "address": {"projectId": "p", "repository": "acme/app", "number": 412}}),
    );
    assert_eq!(
        (pull.label().as_str(), pull.item()),
        ("#412", Item::PullRequest)
    );
    let issue = |key: &str| {
        read(
            json!({"kind": "issue", "key": "k", "title": "Crash", "url": null,
            "address": {"projectId": "p", "tracker": "linear", "scope": "s", "key": key}}),
        )
        .label()
    };
    assert_eq!(
        (issue("7").as_str(), issue("ENG-12").as_str()),
        ("#7", "ENG-12")
    );
    let thread = read(
        json!({"kind": "thread", "key": "t", "title": "Look", "url": null,
        "address": {"threadId": "t"}}),
    );
    assert_eq!((thread.thread(), &*thread.label()), (Some("t"), "Look"));
    // By its address when its kind does not say, and by the path alone.
    let page = |url: &str| {
        let page = read(json!({"kind": "url", "key": url, "title": "", "url": url,
            "address": {"url": url, "threadId": "t"}}));
        assert_eq!(page.thread(), None);
        (page.item(), page.label(), page.url)
    };
    let host = |item, host: &str, url: &str| (item, host.to_owned(), Some(url.to_owned()));
    let url = "https://git.acme.dev/acme/app/pull/8";
    assert_eq!(page(url), host(Item::PullRequest, "git.acme.dev", url));
    let url = "https://github.com/acme/issues/issues/7?next=/pull/8";
    assert_eq!(page(url), host(Item::Issue, "github.com", url));
    let url = "https://example.com/report?next=/pull/8#/issues/9";
    assert_eq!(page(url), host(Item::Other, "example.com", url));
    assert_eq!(
        page("javascript:alert(1)"),
        (Item::Other, "url".into(), None)
    );
}

#[test]
fn the_runs_group_into_pieces_of_work_what_needs_someone_first() {
    let ended =
        |minute| json!({"status": "completed", "endedAt": at(minute), "updatedAt": at(minute)});
    let tree = tree(
        json!([
            run("old", ended(1)),
            run("busy", json!({"updatedAt": at(2)})),
            run(
                "parent",
                json!({"status": "waiting", "detail": "check", "updatedAt": at(3)})
            ),
            // The run below is what is paused, so the one above it needs someone.
            run(
                "child",
                json!({"workflow": "check", "status": "paused", "parentRunId": "parent",
                "parentStep": "check"})
            ),
            run(
                "asks",
                json!({"workflow": "old", "status": "waiting", "updatedAt": at(5)})
            ),
            run(
                "orphan",
                with(ended(8), json!({"workflow": "lone", "parentRunId": "gone"}))
            ),
        ]),
        json!([question("asks", json!({}))]),
    );
    assert_eq!(
        ids(&tree.roots),
        ["asks", "parent", "busy", "orphan", "old"]
    );
    assert_eq!(ids(&tree.roots[1].children), ["child"]);
    assert_eq!(tree.workflows(), ["release", "lone", "check", "old"]);
    assert_eq!(tree.root_of("child").unwrap().run.id, "parent");
    assert_eq!(tree.find("child").unwrap().run.id, "child");
    assert!(tree.roots[1].involves("check") && !tree.roots[2].involves("check"));

    // However deep a server nests them, or in a ring, they are only drawn so deep.
    let deep = (0..5_000).map(|at| {
        run(
            &at.to_string(),
            json!({"parentRunId": (at > 0).then(|| (at - 1).to_string())}),
        )
    });
    let runs: Vec<Value> = deep.collect();
    let deep = self::tree(runs.into(), json!([]));
    assert_eq!((deep.roots.len(), deep.roots[0].all().len()), (1, 33));
    let ring = [
        run("a", json!({"parentRunId": "b"})),
        run("b", json!({"parentRunId": "a"})),
    ];
    assert!(self::tree(json!(ring), json!([])).roots.is_empty());
}

#[test]
fn a_run_says_in_a_word_and_a_line_where_it_stands() {
    let told = |fields: Value, questions: Value| {
        let tree = tree(json!([run("a", fields)]), questions);
        format!("{}: {}", tree.roots[0].state().0, tree.roots[0].now())
    };
    let waits = |detail: &str| told(json!({"status": "waiting", "detail": detail}), json!([]));
    assert_eq!(waits("agent review"), "Working: review is working");
    assert_eq!(waits("sleep night"), "Sleeping: Sleeping at night");
    assert_eq!(waits("queue builders"), "Queued: Queued for builders");
    assert_eq!(waits("ci"), "Waiting: Waiting for ci");
    let asked = json!([
        question("a", json!({})),
        question("a", json!({"name": "second"}))
    ]);
    let asks = json!({"status": "waiting", "detail": "approve"});
    assert_eq!(told(asks, asked), "Needs you: Asks: Ship? and 1 more");
    let paused = json!({"status": "paused", "detail": "build: exit 1\n  at build.ts"});
    assert_eq!(told(paused, json!([])), "Paused: build: exit 1");
    let done = json!({"status": "completed", "endedAt": at(1), "result": {"merged": "ba6ac73"}});
    assert_eq!(told(done, json!([])), "Done: merged: ba6ac73");
    let cancelled = json!({"status": "cancelled", "endedAt": at(1), "detail": "superseded"});
    assert_eq!(told(cancelled, json!([])), "Cancelled: superseded");

    for detail in ["agent review", "sleep night", "queue builders"] {
        let tree = tree(
            json!([
                run("parent", json!({"status": "waiting", "detail": detail})),
                run(
                    "child",
                    json!({"status": "waiting", "parentRunId": "parent"})
                )
            ]),
            json!([question("child", json!({}))]),
        );
        assert_eq!(tree.roots[0].state(), ("Needs you", Tone::Input));
        assert_eq!(tree.roots[0].now(), "child: Asks: Ship?");
    }
}

#[test]
fn a_row_says_the_step_a_run_is_on_and_when_it_may_be_stalled() {
    let now = |minute| parse_time(&at(minute)).unwrap();
    let node = |fields: Value| tree(json!([run("a", fields)]), json!([])).roots.remove(0);
    let progress = json!({"done": 30, "failed": 0, "step": {"name": "write-tests_now",
        "kind": "agent", "status": "running", "startedAt": at(10)}});
    let working = node(json!({"progress": progress, "updatedAt": at(4)}));
    let phase = working.phase(now(20));
    assert_eq!(
        (&*phase.text, phase.tone, phase.since),
        ("write tests now", Tone::Working, at(10))
    );
    let phase = working.phase(now(26));
    assert_eq!(
        (&*phase.text, phase.tone),
        ("write tests now \u{b7} may be stalled", Tone::Input)
    );
    // The last place is that of the step it is on, until it ends.
    assert_eq!(working.filled(), SLOTS - 1);
    let sleeping = json!({"status": "waiting", "detail": "sleep night", "progress": progress});
    assert_eq!(node(sleeping).phase(now(50)).text, "Sleeping");
    let done = node(json!({"status": "completed", "endedAt": at(12), "progress": progress}));
    assert_eq!((done.filled(), done.phase(now(50)).since), (SLOTS, at(12)));
}

#[test]
fn the_list_narrows_and_keeps_the_place_of_what_was_answered() {
    let runs = json!([
        run(
            "a",
            json!({"title": "Crash on start", "workflow": "issue-triage", "tags": ["urgent"]})
        ),
        run("b", json!({"title": "Fix crash", "workflow": "pr-review"})),
        run(
            "c",
            json!({"title": "Slow diff", "workflow": "issue-triage"})
        ),
    ]);
    let ask =
        |run: &str, minute, kind: &str| question(run, json!({"askedAt": at(minute), "kind": kind}));
    let mut listing = listing(
        runs,
        json!([ask("a", 1, "bug"), ask("b", 2, "merge"), ask("c", 3, "bug")]),
    );
    let ids = |rows: &[Row]| {
        rows.iter()
            .map(|row| row.run_id.clone())
            .collect::<Vec<_>>()
    };
    let mut filter = Filter::default();
    let rows = filter.questions(&listing, &[]);
    assert_eq!(ids(&rows), ["a", "b", "c"]);
    let none = |_: &QuestionKey| false;
    assert_eq!(
        filter.kinds(&listing, none),
        [("bug".into(), 2), ("merge".into(), 1)]
    );

    let answered = rows[1].clone();
    let close = json!({"_tag": "changed", "closed": [{"runId": "b", "name": "approve"}]});
    listing.read(&close);
    assert_eq!(
        ids(&filter.questions(&listing, std::slice::from_ref(&answered))),
        ["a", "b", "c"]
    );
    assert_eq!(ids(&filter.questions(&listing, &[])), ["a", "c"]);
    filter.kind = Some("merge".into());
    assert_eq!(ids(&filter.questions(&listing, &[answered])), ["b"]);
    // The kind that was picked stays there to be undone.
    assert_eq!(
        filter.kinds(&listing, none),
        [("bug".into(), 2), ("merge".into(), 0)]
    );
    filter = Filter {
        text: "CRASH urgent".into(),
        ..Filter::default()
    };
    assert_eq!(ids(&filter.questions(&listing, &[])), ["a"]);
    filter = Filter {
        newest_first: true,
        ..Filter::default()
    };
    assert_eq!(ids(&filter.questions(&listing, &[])), ["c", "a"]);

    let open = |id: &'static str| move |row: &Row| row.run_id != id;
    let key = |at: usize| rows[at].key.clone();
    assert_eq!(Row::next(&rows, &key(0), open("a")), Some(key(1)));
    assert_eq!(Row::next(&rows, &key(2), open("c")), Some(key(1)));
    assert_eq!(Row::next(&rows, &key(2), |_| false), None);
    let step =
        |from: Option<usize>, back| Row::step(&rows, from.map(key).as_ref(), back, open("b"));
    assert_eq!(step(Some(0), false), Some(key(2)));
    assert_eq!(
        (step(Some(2), false), step(Some(0), true)),
        (Some(key(2)), Some(key(0)))
    );
    assert_eq!(
        (step(None, false), step(None, true)),
        (Some(key(0)), Some(key(2)))
    );
}

#[test]
fn runs_that_their_workflow_skipped_show_when_asked_or_picked() {
    let skipped = json!({"status": "skipped", "endedAt": at(1), "workflow": "check"});
    let tree = tree(json!([run("a", json!({})), run("b", skipped)]), json!([]));
    let mut filter = Filter::default();
    let picked = Row::of_run(tree.root_of("b").expect("the run"));
    let count = |filter: &Filter, picked| filter.runs(&tree, picked).len();
    assert_eq!(
        (count(&filter, None), count(&filter, Some(&picked))),
        (1, 2)
    );
    filter.skipped = true;
    assert_eq!(count(&filter, None), 2);
    filter.workflow = Some("check".into());
    assert_eq!(filter.runs(&tree, None)[0].run_id, "b");
}

#[test]
fn a_question_is_another_one_when_it_is_asked_again() {
    let mut listing = listing(
        json!([run("a", json!({}))]),
        json!([question("a", json!({}))]),
    );
    let first = listing.questions[0].key();
    // The same asking, told again in other words.
    let words = question("a", json!({"request": {"title": "Ship now?"}}));
    listing.read(&json!({"_tag": "changed", "questions": [words]}));
    let told = listing.question(&first).expect("it still waits");
    assert_eq!(told.title, "Ship now?");

    // Asked again, it takes the place of the first in the list, and is not the first.
    let again = question("a", json!({"askedAt": at(9)}));
    listing.read(&json!({"_tag": "changed", "questions": [again]}));
    assert_eq!(listing.questions.len(), 1);
    assert!(!listing.asks(&first) && listing.asks(&listing.questions[0].key()));
    // What the server closes, it names by its run and its name alone.
    let closed = json!([{"runId": "a", "name": "approve"}]);
    listing.read(&json!({"_tag": "changed", "closed": closed}));
    assert!(listing.questions.is_empty());
}

#[test]
fn the_question_a_run_was_picked_with_keeps_its_place_in_the_row() {
    let child = |id: &str, minute| {
        let fields = json!({"parentRunId": "top", "startedAt": at(minute)});
        run(id, fields)
    };
    let runs = json!([run("top", json!({})), child("one", 1), child("two", 2)]);
    let ask = |id: &str, title: &str, minute| {
        let fields = json!({"askedAt": at(minute), "request": {"title": title}});
        question(id, fields)
    };
    let before = tree(runs.clone(), json!([ask("two", "Two?", 3)]));
    let filter = Filter::default();
    let row = filter.runs(&before, None).remove(0);
    assert_eq!(row.ask.as_ref().expect("it asks").title, "Two?");

    // A question comes before it in the work, then the one it was picked with closes.
    let asked = |questions: Value, picked: Option<&Row>| {
        let rows = filter.runs(&tree(runs.clone(), questions), picked);
        assert_eq!(rows.len(), 1);
        rows[0].ask.as_ref().expect("it asks").title.clone()
    };
    let both = json!([ask("two", "Two?", 3), ask("one", "One?", 4)]);
    assert_eq!(asked(both.clone(), None), "One?");
    assert_eq!(asked(both, Some(&row)), "Two?");
    let left = json!([ask("one", "One?", 4)]);
    assert_eq!(asked(left.clone(), None), "One?");
    assert_eq!(asked(left, Some(&row)), "Two?");

    // The server lists the run no more: its row stays, unless the search leaves it out.
    let gone = tree(json!([run("other", json!({}))]), json!([]));
    let ids = |filter: &Filter| {
        let rows = filter.runs(&gone, Some(&row)).into_iter();
        rows.map(|row| row.run_id).collect::<Vec<_>>()
    };
    assert_eq!(ids(&filter), ["top", "other"]);
    let text = "other".into();
    assert_eq!(ids(&Filter { text, ..filter }), ["other"]);
}

#[test]
fn a_run_is_read_again_on_any_change_until_it_ends() {
    let ended = run("old", json!({"endedAt": at(5), "updatedAt": at(5)}));
    let mut listing = listing(json!([ended, run("busy", json!({}))]), json!([]));
    let before = (
        listing.freshness("old"),
        listing.freshness("busy"),
        listing.freshness("gone"),
    );
    listing.read(&json!({"_tag": "changed", "runs": [run("busy", json!({"updatedAt": at(7)}))]}));
    assert_eq!(listing.freshness("old"), before.0);
    assert_ne!(listing.freshness("busy"), before.1);
    assert_ne!(listing.freshness("gone"), before.2);
    let resumed = run("old", json!({"updatedAt": at(8)}));
    listing.read(&json!({"_tag": "changed", "runs": [resumed]}));
    assert_ne!(listing.freshness("old"), before.0);
}

#[test]
fn a_run_that_the_list_leaves_out_is_added_as_read_on_its_own() {
    let listing = listing(
        json!([run("a", json!({}))]),
        json!([question("a", json!({}))]),
    );
    let detail = |id: &str| {
        let detail = json!({"run": run(id, json!({"title": "alone"})), "steps": [],
            "references": [], "questions": [question(id, json!({}))]});
        Detail::read(&detail).unwrap()
    };
    let both = listing.with(&detail("z"));
    assert_eq!((both.runs.len(), both.questions.len()), (2, 2));
    // The list's own copy is the live one.
    let same = listing.with(&detail("a"));
    assert_eq!(same.run("a").unwrap().title, "a");
    assert_eq!(same.questions.len(), 1);
}

#[test]
fn a_run_is_told_by_what_took_time_or_involved_someone() {
    let failed = json!({"status": "failed", "detail": "503"});
    let child = run(
        "c",
        json!({"parentRunId": "r", "parentStep": "check", "title": "Check web"}),
    );
    let steps = json!([
        step("load", "step", 0, Some(0), json!({})),
        step("switch", "queue", 0, Some(0), json!({})),
        step("triage", "agent", 0, Some(3), json!({"threadId": "t1"})),
        // Two reviews at once.
        step("review-a", "agent", 3, Some(5), json!({})),
        step("review-b", "agent", 3, Some(6), json!({})),
        step("record", "step", 6, Some(6), json!({})),
        step("check/start", "step", 6, Some(6), json!({})),
        step("check", "wait", 6, Some(8), json!({})),
        step("build", "step", 8, Some(9), json!({})),
        step("publish", "step", 9, Some(9), failed),
    ]);
    let (_, feed) = feed(json!({}), steps.clone(), json!([child]));
    assert_eq!(
        told(&feed),
        [
            "quick:load,switch",
            "triage",
            "review-a+review-b",
            "quick:record",
            // The step that started the invoked run is told by the wait for it.
            "run:Check web",
            "build",
            // One that failed in no time is told all the same.
            "publish"
        ]
    );
    let thread = feed.beat("triage").unwrap().step.thread.clone().unwrap();
    assert_eq!((&*thread.id, thread.environment), ("t1", None));
    let now = parse_time(&at(20)).unwrap().timestamp_millis();
    assert_eq!(feed.entries[2].elapsed(now), 3 * 60_000);

    // Under way, a step is beside all that starts after it.
    let steps = json!([
        step("first", "agent", 0, None, json!({})),
        step("second", "agent", 5, Some(6), json!({})),
        step("third", "ask", 7, None, json!({}))
    ]);
    let (_, feed) = self::feed(json!({}), steps, json!([]));
    assert_eq!(told(&feed), ["first+second+third"]);
    assert_eq!(feed.entries[0].elapsed(now), 20 * 60_000);
    // A clock that is behind the server's shows no time that goes back.
    assert_eq!(feed.beat("third").unwrap().elapsed(0), 1_000);
}

#[test]
fn the_story_opens_where_it_matters() {
    let agent = |name: &str, from, to| step(name, "agent", from, Some(to), json!({}));
    let ask =
        |to: Option<u32>, result: Value| step("approve", "ask", 5, to, json!({"result": result}));
    let asked = listing(json!([]), json!([question("r", json!({}))])).questions;
    let on = |name: &str| Some(Focus::Step(name.into()));

    // What the last agent said is what is weighed before answering.
    let steps = json!([
        agent("write", 0, 2),
        step("lint", "step", 2, Some(4), json!({})),
        ask(None, json!(null))
    ]);
    let (run, feed) = feed(json!({"status": "waiting"}), steps, json!([]));
    assert_eq!(feed.focus(&run, &asked), on("write"));
    assert!(feed.untold(&asked).is_empty());
    let story = |steps: Value, fields: Value| {
        let (run, feed) = self::feed(fields, steps, json!([]));
        let focus = feed.focus(&run, &[]);
        assert!(
            focus
                .as_ref()
                .is_none_or(|focus| feed.has(focus, &run, &[]))
        );
        focus
    };
    // Answered, but its step does not say so yet.
    let quick = step("load", "step", 0, Some(0), json!({}));
    let steps = json!([quick, ask(None, json!(null))]);
    assert_eq!(story(steps, json!({})), Some(Focus::Quick("load".into())));
    assert_eq!(story(json!([]), json!({})), None);

    let failed = json!({"status": "failed", "detail": "timed out"});
    let paused = json!({"status": "paused"});
    let steps = json!([
        agent("write", 0, 2),
        step("lint", "agent", 2, Some(3), failed.clone())
    ]);
    assert_eq!(story(steps, paused.clone()), on("lint"));
    // The run went on after this failure, which its workflow caught.
    let steps = json!([
        step("lint", "agent", 0, Some(2), failed),
        agent("build", 2, 4)
    ]);
    assert_eq!(story(steps, paused), Some(Focus::Pause));

    let done = |result: Value| json!({"status": "completed", "endedAt": at(9), "result": result});
    let steps = json!([
        agent("write", 0, 2),
        ask(Some(6), json!({"choice": "Merge"}))
    ]);
    assert_eq!(story(steps.clone(), done(json!("Merge"))), on("write"));
    assert_eq!(story(steps.clone(), done(json!(null))), on("write"));
    assert_eq!(
        story(steps.clone(), done(json!({"commit": "abc"}))),
        Some(Focus::End)
    );
    let stopped = json!({"status": "stopped", "endedAt": at(9)});
    assert_eq!(story(steps, stopped), Some(Focus::End));
    let steps = json!([
        agent("write", 0, 2),
        step("ship", "step", 3, None, json!({}))
    ]);
    assert_eq!(story(steps, json!({})), on("ship"));
}

#[test]
fn an_answer_says_who_gave_it() {
    // As `Workflows.test.ts` finds it in the step of the question.
    let answer = json!({"choice": "Merge", "answeredBy": "Laptop",
        "answeredBySession": "session-laptop", "answeredAt": "2026-11-01T00:09:00.000Z"});
    let answer = Outcome::read(&answer);
    assert_eq!(answer.line(Some("session-laptop")), "You said Merge");
    // Another device may have the same name.
    assert_eq!(answer.line(Some("session-phone")), "Laptop said Merge");
    assert_eq!(answer.line(None), "Laptop said Merge");
    let old = Outcome::read(&json!({"choice": "No", "reason": "Out of scope"}));
    assert_eq!(
        (&*old.line(None), old.reason()),
        ("You said No", Some("Out of scope"))
    );
    let withdrawn = json!({"withdrawn": {"by": "the workflow", "reason": " "}});
    let withdrawn = Outcome::read(&withdrawn);
    assert_eq!(
        (&*withdrawn.line(None), withdrawn.reason()),
        ("withdrawn by the workflow", None)
    );
    assert_eq!(Outcome::read(&json!(null)).line(None), "nobody answered");
}

#[test]
fn an_agents_words_are_told_apart_from_the_facts_of_its_result() {
    let of = |fields: Value| {
        let step = step("write", "agent", 0, Some(1), fields);
        AgentSummary::of(&Step::read(&step).unwrap())
    };
    let plain = of(json!({"result": "Fixed in one line.\n"}));
    assert_eq!(
        (plain.said.as_deref(), plain.facts.len()),
        (Some("Fixed in one line."), 0)
    );
    // In alphabetical order: the client's build keeps the server's order, the core's alone sorts.
    let told = of(
        json!({"said": "Reproduced on main.", "result": {"exit_code": 3,
        "kind": "bug", "prUrl": null, "reproduced": true, "surfaces": ["web", "desktop"]}}),
    );
    assert_eq!(told.said.as_deref(), Some("Reproduced on main."));
    let fact = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    assert_eq!(
        told.facts,
        [
            fact("exit code", "3"),
            fact("kind", "bug"),
            fact("reproduced", "yes"),
            fact("surfaces", "web, desktop")
        ]
    );
    let prose =
        "It fails because the reader drops the last line of a file that has no newline there.";
    let told = of(json!({"result": {"rootCause": prose, "area": "reader"}}));
    assert_eq!(told.said.as_deref(), Some(prose));
    assert_eq!(told.facts, [fact("area", "reader")]);
    assert_eq!(of(json!({"result": [1, 2]})), AgentSummary::default());
}

#[test]
fn a_time_reads_the_same_down_a_column() {
    let times = [
        0, 40, 1_450, 9_700, 9_960, 12_000, 59_400, 61_000, 3_600_000,
    ];
    let told: Vec<String> = times.into_iter().map(step_time).collect();
    assert_eq!(
        told,
        [
            "0s", "0.1s", "1.4s", "9.7s", "10s", "12s", "59s", "1m 1s", "1h"
        ]
    );
}

#[test]
fn each_change_asks_for_exactly_what_the_server_takes() {
    let answer = |reason: &str| Call::Answer {
        question: QuestionKey {
            run: "r1".into(),
            name: "merge".into(),
            asked_at: at(1),
        },
        choice: "No".into(),
        reason: reason.into(),
    };
    let operate = "orchestration:operate";
    let program = "terminal:operate";
    let run = || String::from("r1");
    let name = || String::from("release.ts");
    let source = String::from("workflow();");
    for (call, method, payload, scope, starts) in [
        (
            answer(" Out of scope\n"),
            "workflows.answer",
            json!({"runId": "r1", "name": "merge", "choice": "No", "reason": "Out of scope"}),
            operate,
            true,
        ),
        (
            answer("  "),
            "workflows.answer",
            json!({"runId": "r1", "name": "merge", "choice": "No"}),
            operate,
            true,
        ),
        (
            Call::Resume { run: run() },
            "workflows.resume",
            json!({"runId": "r1"}),
            operate,
            true,
        ),
        (
            Call::Cancel { run: run() },
            "workflows.cancel",
            json!({"runId": "r1"}),
            operate,
            true,
        ),
        (
            Call::SaveFile {
                name: name(),
                source,
            },
            "workflows.saveDefinition",
            json!({"name": "release.ts", "source": "workflow();"}),
            program,
            true,
        ),
        (
            Call::DeleteFile { name: name() },
            "workflows.deleteDefinition",
            json!({"name": "release.ts"}),
            program,
            false,
        ),
    ] {
        assert_eq!((call.method(), call.payload()), (method, payload));
        assert_eq!(
            (call.scope(), call.starts_agents()),
            (scope, starts),
            "{call:?}"
        );
    }
}

#[test]
fn the_files_are_read_with_what_is_wrong_with_each() {
    let files = Files::read(&json!({"directory": "/srv/t3/workflows", "single": false,
        "files": [
            {"name": "release.ts", "source": "workflow(", "workflows": ["release@3", "@odd", "check"],
                "problems": [{"message": "Unexpected end", "file": "release.ts", "line": 12}, {}]},
            {"name": "binary.ts", "workflows": []}],
        "problems": [{"message": "Two files define check"}],
        "revision": 9, "problem": "release.ts does not load"}))
    .unwrap();
    // What it holds is not known, so it is not offered to be written over.
    assert!(files.unread && files.file("binary.ts").is_none());
    let file = files.file("release.ts").unwrap();
    assert_eq!(file.workflows, ["release", "@odd", "check"]);
    assert_eq!(
        (file.problems[0].line, file.problems[1].message.as_str()),
        (Some(12), "It does not load.")
    );
    assert_eq!(
        (files.problems.len(), files.loaded.revision, files.single),
        (1, 9, false)
    );
    assert_eq!(Files::read(&json!({"directory": "/x"})), None);

    let saved = Changed::read(&json!({"changed": true, "problems": []})).unwrap();
    assert!(saved.changed && saved.problems.is_empty());
    assert_eq!(Changed::read(&json!({})), None);
    let names = [" release ", "a.mjs", "b.d", "c.ts"].map(file_name);
    assert_eq!(names, ["release.ts", "a.mjs", "b.d.ts", "c.ts"]);
}

#[test]
fn a_change_on_disk_never_replaces_what_is_being_written() {
    let of = DiskChange::of;
    assert_eq!(of("B", "A", "A", false), DiskChange::Follow);
    assert_eq!(of("B", "A", "mine", false), DiskChange::Stale);
    assert_eq!(of("A", "A", "mine", false), DiskChange::Settle);
    assert_eq!(of("A", "A", "A", false), DiskChange::Ignore);
    // It holds what is being written already: a save landed whose receipt was lost.
    assert_eq!(of("mine", "A", "mine", false), DiskChange::Follow);
    // While a save is on its way, its own text comes back from the server; no other is its own.
    assert_eq!(of("C", "A", "C", true), DiskChange::Ignore);
    assert_eq!(of("B", "A", "C", true), DiskChange::Stale);
}
