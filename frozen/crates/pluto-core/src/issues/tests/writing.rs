//! What is done to an issue, a new one, and what is read for them: the comments past the first
//! page, what can be given, where a new issue goes and what it starts from.

use chrono::DateTime;

use super::*;
use crate::forge::{Feeling, Offer};
use crate::issues::conversation::Conversation;
use crate::issues::list::{Candidates, Scope};
use crate::issues::templates::Templates;
use crate::issues::writes::{
    Answered, Changes, Created, Ending, Filed, KEY as WRITES, New, Settled, Write, Writes,
};
use crate::protocol::{NO_RECEIPT, UNKNOWN_REQUEST};

/// What GitHub says of an issue that this account may do everything to.
fn open_to_all() -> Value {
    with(
        detail(12),
        json!({
            "capabilities": {"create": true, "edit": true, "comment": true, "labels": true,
                "assignees": true, "reactions": true},
            "viewerPermissions": {"setState": true, "comment": true, "edit": true, "labels": true,
                "assignees": true},
            "states": [{"category": "open", "name": "Open"},
                {"category": "closed", "name": "Completed", "closeReason": "completed"},
                {"category": "closed", "name": "Not planned", "closeReason": "not_planned"},
                {"category": "closed", "name": "Duplicate", "closeReason": "duplicate"}],
        }),
    )
}

fn on(tracker: &str, changes: Value) -> Detail {
    let host = json!({"tracker": tracker, "host": format!("{tracker}.example")});
    Detail::read(&with(with(open_to_all(), host), changes)).unwrap()
}

fn moves(issue: &Detail) -> Vec<&str> {
    issue.rights.moves.iter().map(|to| &*to.name).collect()
}

/// The payload of `write`, without what names the issue.
fn sent(issue: &Detail, write: Write) -> (&'static str, Value) {
    let request = Writes::default().start(issue, None, write).unwrap();
    let mut payload = request.payload;
    let mut place = issue.summary.reference.payload();
    for (name, value) in place.as_object_mut().unwrap() {
        assert_eq!(
            payload.as_object_mut().unwrap().remove(name).as_ref(),
            Some(&*value)
        );
    }
    assert!(request.key.starts_with(WRITES));
    (request.method, payload)
}

fn comment(text: &str) -> Write {
    Write::Comment(text.into())
}

fn adds(names: &[&str]) -> Changes {
    Changes {
        add: names.iter().map(|name| (*name).to_owned()).collect(),
        remove: Vec::new(),
    }
}

fn takes(names: &[&str]) -> Changes {
    Changes {
        remove: adds(names).add,
        add: Vec::new(),
    }
}

// What may be done.

#[test]
fn what_may_be_done_is_what_the_tracker_can_and_the_account_may() {
    let all = Detail::read(&open_to_all()).unwrap();
    let rights = &all.rights;
    assert!(rights.comments && rights.edits && rights.labels && rights.assignees);
    assert!(rights.reactions);
    // The state it is in is not offered.
    assert_eq!(moves(&all), ["Completed", "Not planned", "Duplicate"]);
    assert!(rights.moves.iter().all(rights::Move::closes));

    for (what, may) in [
        ("comment", "comment"),
        ("edit", "edit"),
        ("labels", "labels"),
        ("assignees", "assignees"),
    ] {
        for (field, name) in [("capabilities", what), ("viewerPermissions", may)] {
            // Refused, not said, or said in a way that this version does not know.
            for answer in [json!(false), Value::Null, json!("yes")] {
                let mut value = open_to_all();
                value[field][name] = answer;
                let rights = Detail::read(&value).unwrap().rights;
                let left = [
                    rights.comments,
                    rights.edits,
                    rights.labels,
                    rights.assignees,
                ];
                assert_eq!(left.iter().filter(|one| **one).count(), 3, "{field}.{name}");
            }
        }
    }
    let mut value = open_to_all();
    value["viewerPermissions"]["setState"] = json!(false);
    assert!(moves(&Detail::read(&value).unwrap()).is_empty());
}

#[test]
fn an_issue_outside_of_the_projects_or_of_another_tracker_is_only_read() {
    let nothing = rights::Rights::default();
    for changes in [
        json!({"writable": false}),
        json!({"writable": null}),
        json!({"tracker": "linear"}),
        json!({"tracker": "jira"}),
        json!({"tracker": "later"}),
        json!({"capabilities": null, "viewerPermissions": "all", "states": 3}),
    ] {
        let issue = Detail::read(&with(open_to_all(), changes.clone())).unwrap();
        assert_eq!(issue.rights, nothing, "{changes}");
        assert!(!issue.may(&comment("Hello")));
        let refused = Writes::default().start(&issue, None, comment("Hello"));
        assert!(refused.is_err(), "{changes}");
    }
    // A comment that could be kept from somebody would need to say from whom.
    let audiences = with(open_to_all(), json!({"commentAudiences": true}));
    assert!(!Detail::read(&audiences).unwrap().rights.comments);
}

#[test]
fn a_closed_issue_moves_where_its_tracker_takes_it() {
    let closed = json!({"state": {"category": "closed", "name": "Completed",
        "closeReason": "completed"}});
    // GitHub never changes why an issue was closed.
    assert_eq!(moves(&on("github", closed.clone())), ["Open"]);
    assert!(!on("github", closed.clone()).rights.moves[0].closes());
    let states = json!([{"category": "open", "name": "Triage"},
        {"category": "closed", "name": "Shipped"}, {"category": "closed", "name": "Completed"},
        {"category": "paused", "name": "Waiting"}, {"category": "open", "name": " "}, 3]);
    // The statuses that an organisation names are moved between as it likes.
    let own = on("github", with(closed, json!({"states": states})));
    assert_eq!(moves(&own), ["Triage", "Shipped", "Waiting"]);
    // A kind of state that this version does not know is asked twice as closing is.
    let closes: Vec<bool> = own.rights.moves.iter().map(rights::Move::closes).collect();
    assert_eq!(closes, [false, true, true]);
}

#[test]
fn what_an_issue_has_and_cannot_be_read_is_never_written_over() {
    let labels = json!([{"name": "bug"}, {"name": 7}]);
    let people = json!([{"login": "mary"}, null]);
    let issue = on("github", json!({"labels": labels, "assignees": people}));
    assert!(!issue.rights.labels && !issue.rights.assignees);
    assert!(issue.rights.comments && issue.rights.edits);
}

// What is sent.

#[test]
fn each_write_says_what_the_server_takes() {
    let issue = Detail::read(&open_to_all()).unwrap();
    assert_eq!(
        sent(&issue, comment("\n\n    a line of code\nAnd more \n\n")),
        (
            "issues.comment",
            json!({"body": "    a line of code\nAnd more"})
        )
    );
    let to = issue.rights.moves[1].clone();
    assert_eq!(
        sent(&issue, Write::Move(to)),
        ("issues.setState", json!({"state": "Not planned"}))
    );
    assert_eq!(
        sent(&issue, Write::Title(" The mill stops ".into())),
        ("issues.update", json!({"title": "The mill stops"}))
    );
    assert_eq!(
        sent(&issue, Write::Description(String::new())),
        ("issues.update", json!({"body": ""}))
    );
    let react = |subject: Option<&str>, given| Write::React {
        subject: subject.map(str::to_owned),
        feeling: Feeling::of("rocket"),
        given,
    };
    assert_eq!(
        sent(&issue, react(None, true)),
        (
            "issues.react",
            json!({"content": "rocket", "reacted": true})
        )
    );
    assert_eq!(
        sent(&issue, react(Some("c1"), false)),
        (
            "issues.react",
            json!({"content": "rocket", "reacted": false, "subjectId": "c1"})
        )
    );
}

#[test]
fn a_change_of_labels_or_of_people_sends_them_all() {
    let labels = json!([{"name": "bug"}, {"name": "a\u{202e}b"}]);
    let issue = on("github", json!({"labels": labels}));
    // By the name that the tracker knows, not the one that shows.
    assert_eq!(
        sent(&issue, Write::Labels(adds(&["ui", "bug"]))),
        (
            "issues.update",
            json!({"labels": ["bug", "a\u{202e}b", "ui"]})
        )
    );
    assert_eq!(
        sent(&issue, Write::Labels(takes(&["bug", "gone"]))).1,
        json!({"labels": ["a\u{202e}b"]})
    );
    assert_eq!(
        sent(&issue, Write::Assignees(takes(&["mary"]))),
        ("issues.update", json!({"assignees": []}))
    );
    // The server would refuse more: what it takes is said instead.
    let many: Vec<String> = (0..60).map(|n| format!("l{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let refused = Writes::default().start(&issue, None, Write::Labels(adds(&many)));
    assert_eq!(
        refused.unwrap_err(),
        "An issue is given 50 labels at most from here."
    );
}

#[test]
fn people_are_sent_as_their_tracker_addresses_them() {
    let known = Candidates::read(&json!({"labels": [], "assignees": [
        {"login": "mary", "id": "41"}, {"login": "007", "id": "42"}, {"login": "ada"}]}))
    .unwrap();
    let issue = on("gitlab", json!({"assignees": [{"login": "007"}]}));
    let ask = |known, names: &[&str]| {
        let write = Write::Assignees(adds(names));
        let request = Writes::default().start(&issue, known, write);
        request.map(|request| request.payload["assignees"].clone())
    };
    assert_eq!(
        ask(Some(&known), &["mary", "ada"]),
        Ok(json!(["42", "41", "ada"]))
    );
    // GitLab would take the name for a number, and give the issue to a stranger.
    assert!(ask(None, &["mary"]).unwrap_err().contains("007"));
    let known = Candidates::read(&json!({"labels": [], "assignees": []})).unwrap();
    assert!(ask(Some(&known), &["mary"]).is_err());
}

// One at a time, once.

fn settled(answer: Option<Answered>) -> Settled {
    match answer {
        Some(Answered::Settled(settled)) => *settled,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_next_write_waits_until_what_the_last_did_was_read() {
    let mut writes = Writes::default();
    let now = Instant::now();
    let issue = Detail::read(&open_to_all()).unwrap();
    let other = Detail::read(&with(open_to_all(), json!({"key": "13"}))).unwrap();
    let place = &issue.summary.reference;
    let first = writes.start(&issue, None, comment("One")).unwrap();
    assert_eq!(writes.busy(place), Some(&comment("One")));
    assert!(writes.start(&issue, None, comment("Two")).is_err());
    // The same issue, read through another project.
    let elsewhere = with(
        open_to_all(),
        json!({"projectId": "p2", "scope": "ada/engine"}),
    );
    let elsewhere = Detail::read(&elsewhere).unwrap();
    assert!(writes.start(&elsewhere, None, comment("Two")).is_err());
    assert!(writes.start(&other, None, comment("Two")).is_ok());

    let done = settled(writes.answer(&first.key, &Ok(json!({})), now));
    assert_eq!(done.ending, Ending::Done);
    assert_eq!(done.told(), ("Comment posted".into(), None));
    assert!(writes.told(place).is_none() && writes.waits(place));
    assert!(writes.start(&issue, None, comment("Two")).is_err());
    assert!(!writes.unread(place).unwrap().doubt);
    writes.read(place);
    assert!(!writes.waits(place));
    assert!(writes.start(&issue, None, comment("Two")).is_ok());
    // An answer that comes twice, or to nothing, is for nobody.
    assert_eq!(
        writes.answer(&first.key, &Ok(json!({})), now),
        Some(Answered::Nobody)
    );
    assert_eq!(
        writes.answer("issue-write:none", &Ok(json!({})), now),
        Some(Answered::Nobody)
    );
    assert_eq!(writes.answer("issues:1", &Ok(json!({})), now), None);
}

#[test]
fn a_refusal_lets_the_reader_try_again_and_a_doubt_waits_for_the_tracker() {
    let mut writes = Writes::default();
    let now = Instant::now();
    let issue = Detail::read(&open_to_all()).unwrap();
    let place = &issue.summary.reference;
    let ask = writes.start(&issue, None, comment("One")).unwrap();
    let no = Err("GitHub API rate limit exceeded.".to_owned());
    let refused = settled(writes.answer(&ask.key, &no, now));
    let why = "GitHub API rate limit exceeded.".to_owned();
    assert_eq!(
        refused.told(),
        ("The comment could not be posted".into(), Some(why))
    );
    assert!(!writes.waits(place) && writes.told(place).is_some());

    let ask = writes.start(&issue, None, comment("One")).unwrap();
    assert!(writes.told(place).is_none(), "another one started");
    let lost = settled(writes.answer(&ask.key, &Err(NO_RECEIPT.into()), now));
    let (title, why) = lost.told();
    assert_eq!(
        title,
        "The answer was lost: it is not known whether the comment was posted"
    );
    assert!(why.unwrap().contains("not sent again"));
    assert!(writes.unread(place).unwrap().doubt);
    writes.dismiss(place);
    assert!(writes.told(place).is_some(), "it stays until it was read");
    assert!(writes.start(&issue, None, comment("One")).is_err());
    writes.read(place);
    assert!(
        writes.told(place).is_some(),
        "what was read does not say it by itself"
    );
    writes.dismiss(place);
    assert!(writes.told(place).is_none());
}

#[test]
fn a_failure_that_says_nothing_of_what_was_done_leaves_a_doubt() {
    let ending = |said: &str| {
        let mut writes = Writes::default();
        let issue = Detail::read(&open_to_all()).unwrap();
        let ask = writes.start(&issue, None, comment("One")).unwrap();
        settled(writes.answer(&ask.key, &Err(said.into()), Instant::now())).ending
    };
    for said in [
        NO_RECEIPT,
        "",
        "The GitHub issue request failed.",
        "Issue operation comment failed: The GitHub issue request failed.",
        "GitHub returned an unreadable create response.",
        "GitLab CLI command failed.",
        "The issue tracker request failed.",
        "Forgejo API request failed (HTTP 502): Bad gateway",
        "Forgejo API request failed (HTTP 408): Request timeout",
        "Forgejo API request timed out.",
        "Forgejo API request failed (ECONNRESET).",
        "Forgejo API request failed without an HTTP status.",
        "Forgejo CLI failed after the server answered (HTTP 201).",
        "Forgejo returned an oversized or invalid response.",
        "Forgejo response exceeded the output limit.",
    ] {
        assert!(ending(said).is_unknown(), "{said}");
    }
    for said in [
        "GitHub CLI is not installed.",
        "GitHub API rate limit exceeded.",
        "GitHub could not find the requested issue.",
        "This repository has no \"Duplicate\" issue status.",
        "Forgejo API request failed (HTTP 403): You timed out of patience",
        "GitLab has no user named mary.",
        "This issue is outside every project's own scope, so it is read-only here.",
        UNKNOWN_REQUEST,
    ] {
        assert!(matches!(ending(said), Ending::Refused(_)), "{said}");
    }
}

#[test]
fn what_was_on_its_way_when_the_connection_went_is_told_and_never_sent_again() {
    let mut writes = Writes::default();
    let now = Instant::now();
    let issue = Detail::read(&open_to_all()).unwrap();
    let ask = writes.start(&issue, None, comment("One")).unwrap();
    let new = writes.file(mill(), None).unwrap();
    let lost = writes.lost(now);
    assert!(lost.settled[0].ending.is_unknown() && lost.filed.unwrap().ending.is_unknown());
    assert!(writes.unread(&issue.summary.reference).unwrap().doubt);
    assert!(writes.filing().is_none());
    for key in [ask.key, new.key] {
        assert_eq!(
            writes.answer(&key, &Ok(json!({})), now),
            Some(Answered::Nobody)
        );
    }
    // Another server has none of these issues.
    writes.forget(now);
    assert!(writes.told(&issue.summary.reference).is_none());
}

// A new issue.

fn mill() -> New {
    New {
        scope: Scope::of(&issue(1)),
        title: " The mill stops ".into(),
        body: "\nAt noon.\n".into(),
        labels: vec!["bug".into()],
        assignees: vec!["mary".into()],
    }
}

fn filed(answer: Option<Answered>) -> Filed {
    match answer {
        Some(Answered::Filed(filed)) => *filed,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_new_issue_leaves_once_and_says_what_it_became() {
    let mut writes = Writes::default();
    let now = Instant::now();
    let ask = writes.file(mill(), None).unwrap();
    assert_eq!(ask.method, "issues.create");
    assert_eq!(
        ask.payload,
        json!({"projectId": "p1", "tracker": "github", "host": "github.com",
            "scope": "Ada/Engine", "title": "The mill stops", "body": "At noon.",
            "labels": ["bug"], "assignees": ["mary"]})
    );
    // A second press makes no second one.
    assert!(writes.file(mill(), None).is_err());
    assert_eq!(writes.filing(), Some(&mill()));
    let answer = json!({"key": "31", "displayKey": "#31", "url": "https://github.com/x"});
    let done = filed(writes.answer(&ask.key, &Ok(answer), now));
    assert_eq!(done.told(), ("Issue #31 created".into(), None));
    assert_eq!(
        done.created,
        Some(Created {
            reference: Scope::of(&issue(1)).issue("31".into()),
            label: "#31".into(),
            url: "https://github.com/x".into(),
        })
    );
    assert!(writes.filing().is_none());
    // An answer that cannot be read is that of an issue that is there.
    let ask = writes.file(mill(), None).unwrap();
    let done = filed(writes.answer(&ask.key, &Ok(json!({"id": 31})), now));
    assert_eq!((done.ending, done.created), (Ending::Done, None));
    // One without what shows is still opened.
    let ask = writes.file(mill(), None).unwrap();
    let done = filed(writes.answer(&ask.key, &Ok(json!({"key": "32"})), now));
    assert_eq!(done.created.unwrap().label, "#32");
}

#[test]
fn a_new_issue_with_too_many_labels_or_with_a_number_for_a_name_does_not_leave() {
    let mut writes = Writes::default();
    let mut new = mill();
    new.labels = (0..51).map(|n| n.to_string()).collect();
    assert!(writes.file(new, None).is_err());
    let mut new = mill();
    new.scope.tracker = "gitlab".into();
    new.assignees = vec!["12".into()];
    assert!(writes.file(new, None).is_err());
    assert!(writes.filing().is_none(), "nothing is on its way");
}

#[test]
fn the_templates_are_read_and_a_strangers_address_is_not_followed() {
    let given = json!({"templates": [
            {"key": "bug.yml", "name": "Bug", "about": "It  breaks", "title": "[Bug] ",
                "body": "### Steps\r\n\r\n", "labels": ["bug", " "], "assignees": ["mary"]},
            {"key": "", "name": "No key"}, {"key": "b", "name": " "}, 4],
        "externalTemplates": [
            {"name": "Security", "about": "Tell us", "url": "https://example.org/security"},
            {"name": "Trap", "about": "", "url": "file:///etc/passwd"}],
        "blankIssuesEnabled": false});
    let read = Templates::read(&given).unwrap();
    assert_eq!(read.own.len(), 1);
    let bug = &read.own[0];
    assert_eq!((&*bug.title, &*bug.body), ("[Bug] ", "### Steps\n\n"));
    assert_eq!((&*bug.about, bug.labels.len()), ("It breaks", 1));
    assert_eq!(
        read.external[0].url.as_deref(),
        Some("https://example.org/security")
    );
    assert_eq!(read.external[1].url, None);
    assert!(!read.blank && !read.is_empty());
    let none = Templates::read(&json!({"templates": []})).unwrap();
    assert!(none.blank && none.is_empty());
    assert_eq!(Templates::read(&json!({})), Err(UNREADABLE.to_owned()));
}

#[test]
fn a_new_issue_can_go_to_any_repository_of_the_projects() {
    let project = |id: &str, provider: &str, key: &str| {
        serde_json::from_value::<Project>(json!({"id": id, "title": id, "repositoryIdentity": {
            "canonicalKey": key, "provider": provider,
            "displayName": key.split_once('/').unwrap().1}}))
        .unwrap()
    };
    let projects = vec![
        project("p1", "github", "github.com/ada/engine"),
        project("p2", "gitlab", "gitlab.com/ada/tools/mill"),
        // The same repository as the first one's.
        project("p3", "github", "github.com/Ada/Engine"),
        project("p4", "bitbucket", "bitbucket.org/ada/mill"),
        project("p5", "forgejo", "code.example/ada/loom"),
        serde_json::from_value(json!({"id": "p6", "title": "A folder"})).unwrap(),
    ];
    let mut cache = Cache::default();
    let now = Instant::now();
    assert!(
        cache.places(&projects)[0].trouble().is_some(),
        "nothing was read"
    );
    cache.narrow(Filters {
        host: Some("github.com".into()),
        ..Filters::default()
    });
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    let mut answer = page(vec![], json!({}));
    let can = json!({"capabilities": {"create": true, "templates": true}});
    answer["trackers"] = json!([
        with(tracker("github", "github.com"), can.clone()),
        tracker("gitlab", "gitlab.com"),
        with(
            with(tracker("forgejo", "code.example"), can),
            json!({"configured": false, "detail": "Sign in with tea."})
        )
    ]);
    // The list is narrowed to GitHub: the server names its repositories alone, a fork's two.
    let scope = |project: &str, scope: &str| json!({"projectId": project, "tracker": "github", "host": "github.com", "scope": scope});
    answer["scopes"] = json!([
        scope("p1", "ada/engine"),
        scope("p1", "upstream/engine"),
        scope("gone", "ada/gone")
    ]);
    cache.answer(&first.key, &Ok(answer), now);
    let places = cache.places(&projects);
    let shown: Vec<_> = places
        .iter()
        .map(|place| (&*place.title, &*place.scope.scope, place.trouble()))
        .collect();
    let cannot = "An issue cannot be created on GitLab from this server.".to_owned();
    assert_eq!(
        shown,
        [
            ("p1", "ada/engine", None),
            ("p2", "ada/tools/mill", Some(cannot)),
            ("p5", "ada/loom", Some("Sign in with tea.".into())),
            ("p1", "upstream/engine", None),
        ]
    );
    // A frame works nothing out: only other projects or another answer do.
    assert!(Arc::ptr_eq(&places, &cache.places(&projects)));
    cache.projects_changed();
    assert_eq!(cache.places(&projects[1..2]).len(), 1);
}

// What is read for it.

fn said_at(id: &str, minute: u32) -> Value {
    json!({"id": id, "author": {"login": "mary"}, "body": id,
        "createdAt": format!("2026-12-02T10:{minute:02}:00Z")})
}

fn some(rows: &[(&str, u32)], cursor: Option<&str>) -> Value {
    let rows: Vec<Value> = rows.iter().map(|(id, at)| said_at(id, *at)).collect();
    json!({"comments": rows, "nextCursor": cursor})
}

fn issue_with(rows: &[(&str, u32)], cursor: Option<&str>) -> Value {
    let page = some(rows, cursor);
    with(
        open_to_all(),
        json!({"comments": page["comments"], "commentsCursor": page["nextCursor"]}),
    )
}

fn ids(conversation: &Conversation) -> Vec<&str> {
    conversation.all().iter().map(|one| &*one.said.id).collect()
}

/// A cache where issue 12 is open and read, with `first` for its first page.
fn opened(first: Value, now: Instant) -> Cache {
    let mut cache = Cache::default();
    let reference = Reference::of(&first).unwrap();
    let screen = Screen {
        issue: Some(&reference),
        ..Screen::default()
    };
    for request in cache.look(screen, OFFERS, now) {
        let answer = match request.method {
            "issues.detail" => first.clone(),
            _ => json!({"threads": []}),
        };
        cache.answer(&request.key, &Ok(answer), now);
    }
    assert!(cache.look(screen, OFFERS, now).is_empty());
    cache
}

fn conversation(cache: &Cache) -> &Conversation {
    &cache.known(&issue(12)).unwrap().conversation
}

fn on_screen(reference: &Reference) -> Screen<'_> {
    Screen {
        issue: Some(reference),
        ..Screen::default()
    }
}

#[test]
fn the_comments_are_read_page_after_page_and_each_shows_once() {
    let now = Instant::now();
    let mut cache = opened(issue_with(&[("d", 4), ("e", 5)], Some("c1")), now);
    assert!(conversation(&cache).has_more());
    let ask = cache.load_comments(&issue(12), now).unwrap();
    assert_eq!(ask.method, "issues.comments");
    assert_eq!(
        ask.payload,
        with(issue(12).payload(), json!({"cursor": "c1"}))
    );
    assert!(conversation(&cache).waiting());
    assert!(
        cache.load_comments(&issue(12), now).is_none(),
        "one page at a time"
    );
    let page = some(&[("b", 2), ("c", 3), ("d", 4)], Some("c2"));
    cache.answer(&ask.key, &Ok(page), now);
    assert_eq!(ids(conversation(&cache)), ["b", "c", "d", "e"]);

    // One that fails keeps what was read, and can be asked again.
    let ask = cache.load_comments(&issue(12), now).unwrap();
    cache.answer(&ask.key, &Err("Slow down".into()), now);
    assert_eq!(conversation(&cache).failure().unwrap().words(), "Slow down");
    assert_eq!(ids(conversation(&cache)).len(), 4);
    let ask = cache.load_comments(&issue(12), now).unwrap();
    assert_eq!(ask.payload["cursor"], "c2");
    cache.answer(&ask.key, &Ok(some(&[("a", 1)], None)), now);
    assert_eq!(ids(conversation(&cache)), ["a", "b", "c", "d", "e"]);
    assert!(!conversation(&cache).has_more() && conversation(&cache).failure().is_none());
    assert!(cache.load_comments(&issue(12), now).is_none());
}

#[test]
fn gitlab_gives_the_oldest_comments_first() {
    let now = Instant::now();
    let place = json!({"tracker": "gitlab", "host": "gitlab.com"});
    let first = with(issue_with(&[("a", 1), ("b", 2)], Some("p2")), place);
    let reference = Reference::of(&first).unwrap();
    let mut cache = opened(first, now);
    let ask = cache.load_comments(&reference, now).unwrap();
    // Two of one instant stay in the order they came.
    cache.answer(&ask.key, &Ok(some(&[("d", 2), ("c", 2)], None)), now);
    let known = cache.known(&reference).unwrap();
    assert_eq!(ids(&known.conversation), ["a", "b", "d", "c"]);
}

#[test]
fn an_issue_read_again_is_read_as_deep_as_the_reader_had_gone() {
    let now = Instant::now();
    let mut cache = opened(issue_with(&[("c", 3), ("d", 4)], Some("c1")), now);
    let ask = cache.load_comments(&issue(12), now).unwrap();
    cache.answer(&ask.key, &Ok(some(&[("b", 2)], Some("c2"))), now);
    // The page of an answer that was replaced meanwhile is not the one that is wanted.
    let late = cache.load_comments(&issue(12), now).unwrap();
    let reference = issue(12);
    cache.written(&reference, false, false, now);
    let ask = only(
        cache.look(on_screen(&reference), OFFERS, now),
        "issues.detail",
    );
    assert_eq!(ask.payload.get("refresh"), None);
    cache.answer(
        &ask.key,
        &Ok(issue_with(&[("d", 4), ("e", 5)], Some("n1"))),
        now,
    );
    cache.answer(&late.key, &Ok(some(&[("a", 1)], None)), now);
    assert_eq!(
        ids(conversation(&cache)),
        ["b", "c", "d"],
        "the older rows stay meanwhile"
    );
    for (cursor, id, next) in [("n1", "c", "n2"), ("n2", "b", "n3")] {
        let ask = only(
            cache.look(on_screen(&reference), OFFERS, now),
            "issues.comments",
        );
        assert_eq!(ask.payload["cursor"], cursor);
        assert!(cache.look(on_screen(&reference), OFFERS, now).is_empty());
        cache.answer(&ask.key, &Ok(some(&[(id, 3)], Some(next))), now);
    }
    assert_eq!(conversation(&cache).all().len(), 4);
    assert!(!conversation(&cache).waiting() && conversation(&cache).has_more());
    assert!(cache.look(on_screen(&reference), OFFERS, now).is_empty());
}

#[test]
fn a_page_that_cannot_be_read_again_leaves_the_rows_that_were_read() {
    let now = Instant::now();
    let reference = issue(12);
    let mut cache = opened(issue_with(&[("c", 3)], Some("c1")), now);
    let ask = cache.load_comments(&reference, now).unwrap();
    cache.answer(&ask.key, &Ok(some(&[("a", 1)], None)), now);
    let ask = cache.refresh_issue(&reference, now).unwrap();
    assert_eq!(ask.payload["refresh"], true);
    let read = issue_with(&[("c", 3), ("d", 4)], Some("n1"));
    cache.answer(&ask.key, &Ok(read.clone()), now);
    let ask = only(
        cache.look(on_screen(&reference), OFFERS, now),
        "issues.comments",
    );
    // The connection goes, and comes back: the issue is read again before the page is.
    cache.lost();
    cache.answer(&ask.key, &Ok(some(&[], None)), now);
    let ask = only(
        cache.look(on_screen(&reference), OFFERS, now),
        "issues.detail",
    );
    cache.answer(&ask.key, &Ok(read), now);
    let ask = only(
        cache.look(on_screen(&reference), OFFERS, now),
        "issues.comments",
    );
    cache.answer(&ask.key, &Err("No".into()), now);
    assert_eq!(ids(conversation(&cache)), ["a", "c", "d"]);
    assert!(conversation(&cache).has_more());
    assert!(cache.look(on_screen(&reference), OFFERS, now).is_empty());

    // An answer without its comments takes none away.
    let ask = cache.refresh_issue(&reference, now).unwrap();
    let without = with(issue_with(&[], None), json!({"commentsUnavailable": true}));
    cache.answer(&ask.key, &Ok(without), now);
    assert_eq!(ids(conversation(&cache)), ["a", "c", "d"]);
}

/// GitLab gives the oldest first: a comment posted from here may be past what was read. It is kept
/// until it is read.
#[test]
fn a_comment_posted_past_the_unread_ones_is_kept_until_it_is_read() {
    let now = Instant::now();
    let first = of_ada("gitlab", Some("2"));
    let issue = Reference::of(&first).unwrap();
    let mut cache = opened(first.clone(), now);
    post(&mut cache, &issue, now);
    assert_eq!(posted(&cache, &issue), 1);
    let ask = only(cache.look(on_screen(&issue), OFFERS, now), "issues.detail");
    cache.answer(&ask.key, &Ok(first), now);
    assert_eq!(posted(&cache, &issue), 1, "it is on another page");
    // The same words of long ago, or of somebody else, are not it.
    for (at, author, left) in [
        ("2026-12-01T10:00:00Z", "ada", 1),
        ("2026-12-03T10:00:00Z", "mary", 1),
        ("2026-12-03T09:58:00Z", "Ada", 0),
    ] {
        let row = json!({"id": at, "author": {"login": author}, "body": POSTED, "createdAt": at});
        let ask = cache.load_comments(&issue, now).unwrap();
        let page = json!({"comments": [row], "nextCursor": "more"});
        cache.answer(&ask.key, &Ok(page), now);
        assert_eq!(posted(&cache, &issue), left, "{at} {author}");
    }

    // GitHub gives the newest first: it is on the page that is read.
    let first = of_ada("github", Some("2"));
    let issue = Reference::of(&first).unwrap();
    let mut cache = opened(first, now);
    post(&mut cache, &issue, now);
    assert_eq!(posted(&cache, &issue), 0);
}

#[test]
fn a_comment_that_starts_a_new_page_shows_until_all_is_read() {
    let now = Instant::now();
    let (whole, longer) = (of_ada("gitlab", None), of_ada("gitlab", Some("2")));
    let issue = Reference::of(&whole).unwrap();
    let mut cache = opened(whole.clone(), now);
    let early = cache.refresh_issue(&issue, now).unwrap();
    post(&mut cache, &issue, now);
    // An answer from before it does not say that there is a new page.
    cache.answer(&early.key, &Ok(whole), now);
    assert_eq!(posted(&cache, &issue), 0);
    let ask = only(cache.look(on_screen(&issue), OFFERS, now), "issues.detail");
    cache.answer(&ask.key, &Ok(longer.clone()), now);
    assert_eq!(posted(&cache, &issue), 1);
    // All is read and it is not there: it was removed since. It does not come back.
    let ask = cache.load_comments(&issue, now).unwrap();
    cache.answer(&ask.key, &Ok(some(&[("b", 2)], None)), now);
    let ask = cache.refresh_issue(&issue, now).unwrap();
    cache.answer(&ask.key, &Ok(longer), now);
    let ask = only(
        cache.look(on_screen(&issue), OFFERS, now),
        "issues.comments",
    );
    cache.answer(&ask.key, &Ok(some(&[("b", 2)], Some("3"))), now);
    let conversation = &cache.known(&issue).unwrap().conversation;
    assert!(conversation.has_more() && conversation.posted().is_empty());
}

/// What `post` posts.
const POSTED: &str = "Same words";

/// An issue that Ada opened, with one comment of somebody else's.
fn of_ada(tracker: &str, cursor: Option<&str>) -> Value {
    let place = json!({"tracker": tracker, "host": "h", "viewer": "ada"});
    with(issue_with(&[("a", 1)], cursor), place)
}

fn post(cache: &mut Cache, issue: &Reference, now: Instant) {
    let at = DateTime::parse_from_rfc3339("2026-12-03T10:00:00Z").unwrap();
    cache.posted(issue, POSTED, at.into());
    cache.written(issue, false, true, now);
}

fn posted(cache: &Cache, issue: &Reference) -> usize {
    let known = cache.known(issue).unwrap();
    known.conversation.posted().len()
}

/// Its cursor is of the answer that is still held: it takes its place, and the next can be asked.
#[test]
fn a_page_on_its_way_outlives_an_answer_without_comments() {
    let now = Instant::now();
    let reference = issue(12);
    let mut cache = opened(issue_with(&[("c", 3)], Some("c1")), now);
    let late = cache.load_comments(&reference, now).unwrap();
    let ask = cache.refresh_issue(&reference, now).unwrap();
    let without = with(issue_with(&[], None), json!({"commentsUnavailable": true}));
    cache.answer(&ask.key, &Ok(without), now);
    cache.answer(&late.key, &Ok(some(&[("b", 2)], Some("c2"))), now);
    assert_eq!(ids(conversation(&cache)), ["b", "c"]);
    assert!(!conversation(&cache).waiting());
    let ask = cache.load_comments(&reference, now).unwrap();
    assert_eq!(ask.payload["cursor"], "c2");
}

/// Nothing says what changed while the connection was gone.
#[test]
fn the_open_issue_is_read_again_once_the_connection_is_back() {
    let now = Instant::now();
    let reference = issue(12);
    let mut cache = opened(open_to_all(), now);
    assert!(cache.known(&reference).unwrap().is_current());
    cache.lost();
    assert!(!cache.known(&reference).unwrap().is_current());
    let ask = only(
        cache.look(on_screen(&reference), OFFERS, now),
        "issues.detail",
    );
    cache.answer(&ask.key, &Ok(open_to_all()), now);
    assert!(cache.known(&reference).unwrap().is_current());
    assert!(cache.look(on_screen(&reference), OFFERS, now).is_empty());
}

/// What is sent back whole is made to what the tracker itself says from then on: neither to an
/// answer that was on its way, nor to what the server keeps.
#[test]
fn only_the_tracker_itself_asked_since_makes_an_issue_fresh() {
    let start = Instant::now();
    let later = |seconds| start + Duration::from_secs(seconds);
    let reference = issue(12);
    let mut cache = opened(open_to_all(), start);
    let is_fresh = |cache: &Cache| cache.known(&reference).unwrap().is_fresh(later(2));
    let read = Ok(open_to_all());
    let early = cache.refresh_issue(&reference, later(1)).unwrap();
    assert!(cache.refresh_issue(&reference, later(2)).is_none());
    cache.answer(&early.key, &read, later(3));
    assert!(!is_fresh(&cache));
    let ask = cache.refresh_issue(&reference, later(4)).unwrap();
    assert!(!is_fresh(&cache));
    cache.answer(&ask.key, &read, later(5));
    assert!(is_fresh(&cache));
    // Shown again, it is read as the server has it.
    cache.look(Screen::default(), OFFERS, later(60));
    let ask = &cache.look(on_screen(&reference), OFFERS, later(60))[0];
    assert_eq!(
        (ask.method, ask.payload.get("refresh")),
        ("issues.detail", None)
    );
    cache.answer(&ask.key, &read, later(61));
    assert!(!is_fresh(&cache));
}

#[test]
fn what_was_done_is_read_and_what_is_in_doubt_is_read_from_the_tracker() {
    let start = Instant::now();
    let later = |seconds| start + Duration::from_secs(seconds);
    let reference = issue(12);
    let mut cache = opened(open_to_all(), start);
    let mut writes = Writes::default();
    let ask = writes
        .start(&Detail::read(&open_to_all()).unwrap(), None, comment("One"))
        .unwrap();
    writes.answer(&ask.key, &Err(NO_RECEIPT.into()), later(5));
    let unread = writes.unread(&reference).unwrap();
    // A read that had left before the write ended says nothing of it.
    let early = cache.refresh_issue(&reference, later(4)).unwrap();
    cache.written(&reference, true, false, later(5));
    cache.answer(&early.key, &Ok(open_to_all()), later(6));
    let has_read = |cache: &Cache| cache.known(&reference).unwrap().has_read(&unread);
    assert!(!has_read(&cache));
    let ask = only(
        cache.look(on_screen(&reference), OFFERS, later(6)),
        "issues.detail",
    );
    assert_eq!(ask.payload["refresh"], true);
    // One that failed is not a reading. It is asked again by the reader, or once it shows again.
    cache.answer(&ask.key, &Err("No".into()), later(7));
    assert!(!has_read(&cache) && cache.known(&reference).unwrap().is_unreadable());
    assert!(
        cache
            .look(on_screen(&reference), OFFERS, later(8))
            .is_empty()
    );
    cache.look(Screen::default(), OFFERS, later(8));
    // Beside the threads that name it.
    let ask = &cache.look(on_screen(&reference), OFFERS, later(8))[0];
    assert_eq!(
        (ask.method, &ask.payload["refresh"]),
        ("issues.detail", &json!(true))
    );
    cache.answer(&ask.key, &Ok(open_to_all()), later(9));
    assert!(has_read(&cache));
}

/// The tracker said that it is done. What sends all of the labels waits all the same: they may be
/// those from before.
#[test]
fn what_was_done_is_over_even_when_the_issue_cannot_be_read() {
    let start = Instant::now();
    let later = |seconds| start + Duration::from_secs(seconds);
    let reference = issue(12);
    let mut cache = opened(open_to_all(), start);
    let mut writes = Writes::default();
    let ask = writes
        .start(&Detail::read(&open_to_all()).unwrap(), None, comment("One"))
        .unwrap();
    writes.answer(&ask.key, &Ok(Value::Null), later(5));
    let unread = writes.unread(&reference).unwrap();
    let is = |cache: &Cache| {
        let known = cache.known(&reference).unwrap();
        (known.has_read(&unread), known.is_current())
    };
    // One that left before the write says nothing of it, even that it cannot be read.
    let early = cache.refresh_issue(&reference, later(4)).unwrap();
    cache.written(&reference, false, false, later(5));
    cache.answer(&early.key, &Err("No".into()), later(6));
    assert_eq!(is(&cache), (false, false));
    let look = |cache: &mut Cache| {
        let asked = cache.look(on_screen(&reference), OFFERS, later(6));
        only(asked, "issues.detail")
    };
    let ask = look(&mut cache);
    assert_eq!(is(&cache), (false, false));
    cache.answer(&ask.key, &Err("No".into()), later(7));
    assert_eq!(is(&cache), (true, false));
    let ask = cache.refresh_issue(&reference, later(8)).unwrap();
    cache.answer(&ask.key, &Ok(open_to_all()), later(9));
    assert_eq!(is(&cache), (true, true));
}

#[test]
fn a_new_issue_that_nobody_heard_of_since_is_told_as_a_lost_one() {
    let (title, why) = Filed::unheard();
    let lost = "The answer was lost: it is not known whether the issue was created";
    assert_eq!(title, lost);
    assert!(why.unwrap().contains("not sent again"));
}

#[test]
fn the_list_is_read_again_after_a_change_that_it_shows() {
    let now = Instant::now();
    let mut cache = Cache::default();
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    cache.answer(&first.key, &Ok(page(vec![entry(12)], json!({}))), now);
    cache.written(&issue(12), false, false, now);
    assert!(cache.look(list(), OFFERS, now).is_empty(), "a reaction");
    cache.written(&issue(12), false, true, now);
    let ask = only(cache.look(list(), OFFERS, now), "issues.list");
    cache.answer(&ask.key, &Ok(page(vec![entry(12)], json!({}))), now);
    cache.filed();
    assert_eq!(cache.look(list(), OFFERS, now).len(), 1);
}

#[test]
fn what_can_be_given_is_read_when_it_is_picked_from() {
    let now = Instant::now();
    let mut cache = opened(open_to_all(), now);
    let scope = Scope::of(&issue(12));
    let reference = issue(12);
    let picking = Screen {
        picked_from: Some(&scope),
        ..on_screen(&reference)
    };
    let ask = only(cache.look(picking, OFFERS, now), "issues.candidates");
    assert_eq!(ask.payload, scope.payload());
    assert!(cache.look(picking, OFFERS, now).is_empty());
    let given = json!({"labels": [{"name": "ui", "color": "fff"}, {"name": "bug"}],
        "assignees": [{"login": "mary", "id": "9", "name": "Mary"}], "truncated": true});
    cache.answer(&ask.key, &Ok(given), now);
    assert!(cache.look(picking, OFFERS, now).is_empty());
    let read = cache
        .candidates_of(&scope)
        .unwrap()
        .value()
        .unwrap()
        .clone();
    assert_eq!((&*read.people[0].login, &*read.people[0].id), ("mary", "9"));
    // The list is of no repository: nothing of these narrows it.
    assert!(cache.candidates().labels.is_empty());
    // One that the issue has and the repository does not name can still be taken off.
    let held = Label::read_all(&json!([{"name": "gone"}, {"name": "bug"}]));
    let held: Vec<_> = held
        .into_iter()
        .map(|one| (one.name.clone(), one))
        .collect();
    let offered = read.labels_with(&held);
    let rows: Vec<_> = offered.all.iter().map(|one| (&*one.id, one.held)).collect();
    assert_eq!(rows, [("gone", true), ("ui", false), ("bug", true)]);
    assert!(offered.truncated && matches!(offered.all[0].offer, Offer::Label(_)));
    let offered = read.people_with(&[]);
    assert!(!offered.all[0].held && matches!(offered.all[0].offer, Offer::Person(_)));
    // Opened again, they are read again once they are old.
    cache.look(on_screen(&reference), OFFERS, now);
    assert!(cache.look(picking, OFFERS, now).is_empty());
    cache.look(on_screen(&reference), OFFERS, now);
    let old = now + Duration::from_secs(60);
    let asked = cache.look(picking, OFFERS, old);
    assert!(
        asked.iter().any(|ask| ask.method == "issues.candidates"),
        "{asked:?}"
    );
}

#[test]
fn the_templates_are_those_of_the_repository_written_for() {
    let now = Instant::now();
    let mut cache = Cache::default();
    let (one, mut other) = (Scope::of(&issue(12)), Scope::of(&issue(12)));
    other.scope = "ada/loom".into();
    let writing = |scope| Screen {
        written_for: Some(scope),
        ..Screen::default()
    };
    let first = only(cache.look(writing(&one), OFFERS, now), "issues.templates");
    assert_eq!(first.payload, one.payload());
    let second = only(cache.look(writing(&other), OFFERS, now), "issues.templates");
    // The answer for the one before is of no use any more.
    cache.answer(&first.key, &Ok(json!({"templates": []})), now);
    assert!(cache.templates_of(&one).is_none());
    assert!(cache.templates_of(&other).unwrap().waiting());
    cache.answer(&second.key, &Err("No".into()), now);
    assert!(
        cache.look(writing(&other), OFFERS, now).is_empty(),
        "the reader asks again"
    );
    cache.refresh_templates();
    let again = only(cache.look(writing(&other), OFFERS, now), "issues.templates");
    cache.answer(&again.key, &Ok(json!({"templates": []})), now);
    assert!(cache.templates_of(&other).unwrap().value().unwrap().blank);
    // An older server has no issues at all: nothing is asked of it.
    let mut cache = Cache::default();
    assert!(cache.look(writing(&one), Offers::default(), now).is_empty());
}

#[test]
fn a_detail_says_what_was_written_and_how_it_was_received() {
    let read = Detail::read(&with(
        open_to_all(),
        json!({"title": "  The  mill\u{202e} ", "body": "<!-- keep -->\r\nIt stops.\r\n",
            "reactions": [{"content": "rocket", "count": 2, "actors": ["mary"],
                "viewerHasReacted": true}, {"content": "later", "count": 1}]}),
    ))
    .unwrap();
    // An edition starts from what is there, not from what shows.
    assert_eq!(read.summary.written_title(), "  The  mill\u{202e} ");
    assert_eq!(&*read.written_body, "<!-- keep -->\nIt stops.\n");
    assert!(read.reactions[0].mine && read.reactions[0].count == 2);
    assert_eq!(read.reactions[1].feeling, Feeling::Unknown("later".into()));
    assert!(!read.summary.unread.contains_key("reactions"));
}
