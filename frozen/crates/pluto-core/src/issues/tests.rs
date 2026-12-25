mod writing;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::cache::{Cache, KEY, Request, Screen};
use super::list::{Filters, Sort, Which, Whose};
use super::*;
use crate::model::{Project, Thread};
use crate::protocol::remote_error;

const OFFERS: Offers = Offers {
    issues: true,
    threads: true,
    summaries: true,
};

fn entry(number: u64) -> Value {
    json!({
        "projectId": "p1", "projectTitle": "Engine", "tracker": "github", "host": "github.com",
        "scope": "Ada/Engine", "key": number.to_string(), "displayKey": format!("#{number}"),
        "title": format!("Issue {number}"),
        "url": format!("https://github.com/Ada/Engine/issues/{number}"),
        "author": {"login": "ada", "name": "Ada"},
        "state": {"category": "open", "name": "Open"},
        "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-02T10:00:00Z",
        "closedAt": null, "assignees": [{"login": "mary"}],
        "labels": [{"name": "bug", "color": "d73a4a"}], "commentCount": 3,
    })
}

fn detail(number: u64) -> Value {
    with(
        entry(number),
        json!({
            "writable": true, "capabilities": {"comment": true}, "viewerPermissions": {},
            "states": [], "viewer": "ada", "body": "The mill stops.",
            "comments": [{"id": "c1", "author": {"login": "mary"}, "body": "Here too",
                "createdAt": "2026-12-02T10:00:00Z", "url": null}],
            "commentsCursor": "older", "events": [{"id": "e1"}], "linkedPullRequests": [],
        }),
    )
}

fn with(mut value: Value, changes: Value) -> Value {
    for (key, change) in changes.as_object().unwrap() {
        value[key] = change.clone();
    }
    value
}

fn without(mut value: Value, key: &str) -> Value {
    value.as_object_mut().unwrap().remove(key);
    value
}

fn tracker(kind: &str, host: &str) -> Value {
    json!({"tracker": kind, "host": host, "projectCount": 1, "configured": true, "detail": null,
        "capabilities": {"search": true, "labels": true, "assignees": true}})
}

/// An answer of `issues.list` on GitHub.
fn page(entries: Vec<Value>, cursors: Value) -> Value {
    json!({"viewers": {}, "trackers": [tracker("github", "github.com")], "entries": entries,
        "errors": [], "nextCursors": cursors,
        "scopes": [{"projectId": "p1", "tracker": "github", "host": "github.com",
            "scope": "Ada/Engine"}]})
}

fn issue(number: u64) -> Reference {
    Reference::of(&entry(number)).unwrap()
}

fn projects(ids: &[&str]) -> Vec<Project> {
    ids.iter()
        .map(|id| serde_json::from_value(json!({"id": id, "title": id})).unwrap())
        .collect()
}

fn list() -> Screen<'static> {
    Screen {
        list: true,
        ..Screen::default()
    }
}

/// What the only request asked is, after checking its method.
fn only(requests: Vec<Request>, method: &str) -> Request {
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0].method, method);
    requests.into_iter().next().unwrap()
}

/// The keys of the rows of the only group.
fn rows(cache: &mut Cache) -> Vec<String> {
    let (groups, _) = cache.groups(&[]);
    let rows = groups.iter().flat_map(|group| &group.rows);
    rows.map(|row| row.display_key.clone()).collect()
}

// Decoding.

#[test]
fn an_issue_is_read_and_what_is_not_known_of_it_is_kept() {
    let read = Summary::read(&with(
        entry(12),
        json!({"priority": {"name": "High"}, "state": {"category": "triage", "name": ""}}),
    ))
    .unwrap();
    assert_eq!(read.display_key, "#12");
    assert_eq!(read.title, "Issue 12");
    assert_eq!(read.assignees[0].login, "mary");
    assert_eq!(read.labels[0].name, "bug");
    assert_eq!(read.comments, 3);
    // A kind of state from a later server is shown by its own word, as neither open nor closed.
    assert_eq!(read.state.category, Category::Unknown("triage".into()));
    assert_eq!(read.state.name, "Triage");
    assert_eq!(read.state.standing(), Standing::Unknown);
    assert_eq!(read.unread.len(), 1);
    assert_eq!(read.unread["priority"]["name"], "High");
}

#[test]
fn an_issue_of_a_tracker_without_a_connection_is_read_like_the_others() {
    let linear = with(
        entry(7),
        json!({"tracker": "linear", "host": "linear.app", "scope": "ENG", "key": "ENG-7",
            "displayKey": "ENG-7"}),
    );
    let read = Summary::read(&linear).unwrap();
    assert_eq!(read.display_key, "ENG-7");
    assert_eq!(read.reference.payload()["tracker"], "linear");
    let names = ["linear", "jira", "gitlab", "forgejo", "some-tracker"].map(tracker_name);
    assert_eq!(
        names,
        ["Linear", "Jira", "GitLab", "Forgejo", "Some tracker"]
    );
}

#[test]
fn an_issue_is_read_with_the_least_that_names_it() {
    let bare = json!({"projectId": "p1", "tracker": "github", "scope": "a/b", "key": "3",
        "state": {"category": "open"}});
    let read = Summary::read(&bare).unwrap();
    assert_eq!((&*read.display_key, &*read.title), ("3", ""));
    assert_eq!(
        (read.author, read.closed_at, read.comments),
        (None, None, 0)
    );
    for missing in ["projectId", "tracker", "scope", "key", "state"] {
        assert_eq!(
            Summary::read(&without(bare.clone(), missing)),
            None,
            "{missing}"
        );
    }
    for malformed in [json!(null), json!([]), json!("x"), json!({"key": 3})] {
        assert_eq!(Summary::read(&malformed), None);
    }
}

#[test]
fn the_marks_of_a_state() {
    let standing = |state: Value| {
        let read = Summary::read(&with(entry(1), json!({"state": state}))).unwrap();
        read.state.standing()
    };
    let closed = |reason: &str| standing(json!({"category": "closed", "closeReason": reason}));
    assert_eq!(standing(json!({"category": "open"})), Standing::Open);
    assert_eq!(standing(json!({"category": "closed"})), Standing::Done);
    assert_eq!(closed("completed"), Standing::Done);
    assert_eq!(closed("not_planned"), Standing::Dropped);
}

#[test]
fn a_strangers_title_is_one_line_without_what_would_not_show() {
    let title = format!("a\nb\u{202E}{}", "x".repeat(9000));
    let read = Summary::read(&with(entry(1), json!({"title": title}))).unwrap();
    assert!(read.title.starts_with("a b"), "{}", read.title);
    assert!(!read.title.contains(['\n', '\u{202E}']));
    assert!(read.title.chars().count() < 600);
}

#[test]
fn a_detail_is_read_and_what_its_page_does_not_show_is_kept() {
    let read = Detail::read(&detail(12)).unwrap();
    assert!(read.writable);
    assert_eq!(&**read.body.as_ref().unwrap().text(), "The mill stops.");
    assert_eq!(read.comments.all.len(), 1);
    assert_eq!(read.comments.cursor.as_deref(), Some("older"));
    assert!(!read.comments_unavailable);
    let mut kept: Vec<&str> = read.summary.unread.keys().map(String::as_str).collect();
    kept.sort_unstable();
    assert_eq!(
        kept,
        [
            "capabilities",
            "events",
            "linkedPullRequests",
            "states",
            "viewer",
            "viewerPermissions"
        ]
    );

    let bare = Detail::read(&entry(12)).unwrap();
    assert!(!bare.writable && bare.body.is_none() && bare.comments.all.is_empty());
    assert_eq!(Detail::read(&json!({})), Err(UNREADABLE.to_owned()));
}

#[test]
fn a_page_of_comments_is_read_and_the_next_one_is_asked_by_its_cursor() {
    let page = json!({"nextCursor": "c2", "comments": [
        {"id": "a", "author": null, "body": "Hello", "createdAt": "2026-12-01T10:00:00Z"},
        {"id": "b", "body": "For the team", "internal": true}, {"body": "No id"}]});
    let read = Comments::read(&page).unwrap();
    assert_eq!(read.all.len(), 2);
    assert_eq!(read.all[0].said.author, None);
    assert!(!read.all[0].internal && read.all[1].internal);
    assert_eq!(
        read.older(&issue(12)),
        Some(
            json!({"projectId": "p1", "tracker": "github", "host": "github.com",
            "scope": "Ada/Engine", "key": "12", "cursor": "c2"})
        )
    );
    let last = Comments::read(&json!({"comments": [], "nextCursor": null})).unwrap();
    assert_eq!(last.older(&issue(12)), None);
    assert_eq!(Comments::read(&json!({})), Err(UNREADABLE.to_owned()));
}

#[test]
fn the_same_issue_is_known_whatever_its_capitals() {
    let one = issue(12);
    let other = Reference {
        project: "p2".into(),
        host: Some("GitHub.com".into()),
        scope: "ada/engine".into(),
        ..one.clone()
    };
    assert!(one.same_place(&other));
    assert_ne!(one, other);
    assert!(!one.same_place(&issue(13)));
    let gitlab = Reference {
        tracker: "gitlab".into(),
        ..one.clone()
    };
    assert!(!one.same_place(&gitlab));
    let hostless = Reference { host: None, ..one };
    assert!(hostless.same_place(&other));
    assert_eq!(hostless.place(), None);
    assert_eq!(hostless.payload().get("host"), None);
}

// The links of a thread.

fn thread_link() -> Value {
    json!({"tracker": "github", "host": "github.com", "scope": "Ada/Engine", "key": "12",
        "projectId": "p1", "url": "https://github.com/Ada/Engine/issues/12", "source": "agent",
        "linkedAt": "2026-12-02T10:00:00Z", "displayKey": "#12", "title": "Issue 12"})
}

#[test]
fn a_thread_names_its_issues_and_one_that_cannot_be_read_still_shows() {
    let mut later = thread_link();
    later["source"] = json!("workflow");
    let shell = json!({"id": "t1", "issues": [thread_link(), {"url": "https://x.example/9"}, {},
        later]});
    let thread = Thread::from_shell(&shell).unwrap();
    let links: Vec<Link> = thread.issues.iter().map(Link::read).collect();
    assert_eq!(links[0].reference, Some(issue(12)));
    assert_eq!(links[0].source, Source::Agent);
    // Who linked it is not made up: a later server's word is kept, and none is none.
    assert_eq!(links[1].source, Source::Unknown(String::new()));
    assert_eq!(links[3].source, Source::Unknown("workflow".into()));
    assert_eq!(thread.issues[3]["source"], "workflow");
    assert_eq!(
        (&links[1].reference, &*links[1].title),
        (&None, "https://x.example/9")
    );
    assert_eq!(links[2].title, "An issue that this version cannot read");
    assert!(is_linked(&thread.issues, &issue(12)));
    assert!(!is_linked(&thread.issues, &issue(9)));
    // A server without issues says nothing of them, and one that says it badly loses no thread.
    for shell in [json!({"id": "t1"}), json!({"id": "t1", "issues": "?"})] {
        assert!(Thread::from_shell(&shell).unwrap().issues.is_empty());
    }
}

/// What a command says beside its own id.
fn said(command: Option<Value>) -> Value {
    let command = command.unwrap();
    assert!(
        command["commandId"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
    );
    without(command, "commandId")
}

#[test]
fn linking_and_unlinking_say_what_the_server_takes() {
    // What it reads is in `orchestrationV2.ts` (`thread.issue.link`, `thread.issue.unlink`).
    let named = with(
        entry(12),
        json!({"title": " A\u{200B} title\nof two lines "}),
    );
    assert_eq!(
        said(link("t1", &Summary::read(&named).unwrap())),
        json!({"type": "thread.issue.link", "threadId": "t1", "tracker": "github",
            "host": "github.com", "scope": "Ada/Engine", "key": "12", "projectId": "p1",
            "url": "https://github.com/Ada/Engine/issues/12", "displayKey": "#12",
            "title": "A\u{200B} title\nof two lines", "source": "manual"})
    );
    assert_eq!(
        said(unlink("t1", &issue(12))),
        json!({"type": "thread.issue.unlink", "threadId": "t1", "tracker": "github",
            "host": "github.com", "scope": "Ada/Engine", "key": "12"})
    );
    // It would refuse these.
    for missing in ["host", "url"] {
        let read = Summary::read(&without(entry(12), missing)).unwrap();
        assert_eq!(link("t1", &read), None, "{missing}");
    }
}

// Refusals.

#[test]
fn a_refusal_is_said_in_words() {
    let said = |error: Value| {
        let exit = json!({"_tag": "Failure", "cause": [{"_tag": "Fail", "error": error}]});
        Failure::of(&remote_error(&exit)).words().to_owned()
    };
    let unavailable = |reason: &str| {
        said(json!({"_tag": "IssueUnavailableError", "reason": reason, "tracker": "gitlab"}))
    };
    assert_eq!(unavailable("tool-missing"), TOOL_MISSING);
    assert_eq!(unavailable("unauthenticated"), SIGNED_OUT);
    assert_eq!(unavailable("tracker-unsupported"), NOT_READ);
    assert_eq!(
        unavailable("moved-away"),
        "This tracker cannot be read: Moved away."
    );
    assert_eq!(
        said(json!({"_tag": "IssueOperationError", "operation": "detail",
            "detail": "GitHub is resting.", "reason": "rate-limited"})),
        "GitHub is resting."
    );
    assert_eq!(Failure::of(UNKNOWN_REQUEST), Failure::OldServer);
}

// The filters.

#[test]
fn the_filters_say_what_to_list() {
    let normal = json!({"state": "open", "involvement": "all", "limit": 50});
    assert_eq!(Filters::default().payload(&[]), normal);
    let narrow = Filters {
        which: Which::Closed,
        whose: Whose::Mentioned,
        sort: Sort::Created,
        hidden: vec!["p2".into(), "gone".into()],
        host: Some("github.com".into()),
        query: " mill ".into(),
        labels: vec!["ui".into(), "bug".into()],
        assignee: Some("mary".into()),
        ..Filters::default()
    };
    assert_eq!(narrow.count(), 6);
    assert_eq!(
        narrow.payload(&projects(&["p1", "p2"])),
        json!({"state": "closed", "involvement": "mentioned", "limit": 50, "host": "github.com",
            "query": "mill", "labels": ["bug", "ui"], "assignee": "mary", "sort": "created",
            "excludeProjectIds": ["p2"]})
    );
    // Until the projects are known, those saved are named.
    let hidden = narrow.payload(&[]);
    assert_eq!(hidden["excludeProjectIds"], json!(["p2", "gone"]));
    assert!(!narrow.hides_all(&projects(&["p1", "p2"])));
    assert!(narrow.hides_all(&projects(&["p2"])));
    assert!(!narrow.hides_all(&[]));
}

#[test]
fn a_long_search_is_cut_where_the_server_stops() {
    // Each of these is two of the units the server counts.
    let filters = Filters {
        query: format!("a{}", "\u{1F980}".repeat(200)),
        ..Filters::default()
    };
    let query = filters.payload(&[])["query"].as_str().unwrap().to_owned();
    assert_eq!(query.encode_utf16().count(), 199);
}

#[test]
fn the_filters_are_remembered_with_what_a_later_version_said() {
    let saved = json!({"status": "triage", "who": "assigned", "order": "created",
        "hideProjects": ["p2"], "host": "github.com", "q": "mill", "label": ["bug"],
        "assignee": "mary", "view": "mine"});
    let read = Filters::read(&saved);
    assert_eq!(read.which, Which::Unknown("triage".into()));
    assert_eq!(read.save(), saved);
    assert_eq!(read.payload(&[])["state"], "all");
    for unreadable in [json!(null), json!([1]), json!({"label": 3, "status": 4})] {
        let read = Filters::read(&unreadable);
        assert_eq!((read.which, read.labels), (Which::Open, vec![]));
    }
}

// The list.

#[test]
fn the_list_is_read_when_it_shows_and_not_because_time_passes() {
    let mut cache = Cache::default();
    let start = Instant::now();
    let first = only(cache.look(list(), OFFERS, start), "issues.list");
    assert!(first.key.starts_with(KEY));
    assert_eq!(
        first.payload,
        json!({"state": "open", "involvement": "all", "limit": 50})
    );
    assert!(cache.reading() && cache.look(list(), OFFERS, start).is_empty());
    assert!(cache.answer(&first.key, &Ok(page(vec![entry(1)], json!({}))), start));
    assert_eq!(rows(&mut cache), ["#1"]);

    let later = start + Duration::from_secs(3600);
    assert!(cache.look(list(), OFFERS, later).is_empty());
    // It is left, and shows again.
    assert!(cache.look(Screen::default(), OFFERS, later).is_empty());
    only(cache.look(list(), OFFERS, later), "issues.list");
    assert_eq!(rows(&mut cache), ["#1"], "the rows stay while it is read");
}

#[test]
fn a_server_without_issues_is_asked_nothing() {
    let mut cache = Cache::default();
    let screen = Screen {
        list: true,
        issue: Some(&issue(12)),
        links: &[issue(12)],
        filters: true,
        ..Screen::default()
    };
    let none = Offers::default();
    assert!(cache.look(screen, none, Instant::now()).is_empty());
    // One that has them and cannot say the threads is asked the rest.
    let few = Offers {
        issues: true,
        ..none
    };
    let asked = cache.look(screen, few, Instant::now());
    assert!(asked.iter().all(|one| one.method != "issues.linkedThreads"));
    assert_eq!(asked.len(), 3);
}

#[test]
fn nothing_is_read_when_every_project_is_hidden() {
    let mut cache = Cache::default();
    let only_one = projects(&["p1"]);
    cache.narrow(Filters {
        hidden: vec!["p1".into()],
        ..Filters::default()
    });
    let screen = Screen {
        projects: &only_one,
        ..list()
    };
    assert!(cache.look(screen, OFFERS, Instant::now()).is_empty());
    assert_eq!(cache.refresh(&only_one, Instant::now()), None);
}

#[test]
fn a_failure_is_asked_again_by_the_owner_alone() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    cache.answer(&first.key, &Err("No network".into()), now);
    assert_eq!(cache.list_failure().unwrap().words(), "No network");
    assert!(!cache.has_list() && !cache.reading());
    assert!(cache.look(list(), OFFERS, now).is_empty());
    let again = cache.refresh(&[], now).unwrap();
    assert_eq!(again.payload["refresh"], true);
    assert_eq!(cache.refresh(&[], now), None, "one at a time");
    cache.answer(&again.key, &Ok(page(vec![entry(1)], json!({}))), now);
    assert_eq!(cache.list_failure(), None);

    // The rows outlive a later failure.
    let third = cache.refresh(&[], now).unwrap();
    cache.answer(&third.key, &Ok(json!({"entries": 3})), now);
    assert_eq!(cache.list_failure().unwrap().words(), UNREADABLE);
    assert_eq!(rows(&mut cache), ["#1"]);
}

#[test]
fn the_next_issues_are_those_of_one_tracker() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    let gitlab = json!({"tracker": "gitlab", "host": "gitlab.com", "scope": "g/p", "key": "4",
        "displayKey": "#4", "url": "https://gitlab.com/g/p/-/issues/4"});
    let mut answer = page(
        vec![entry(3), with(entry(4), gitlab)],
        json!({"github.com ada/engine": "g1", "gitlab.com g/p": "l1"}),
    );
    answer["trackers"] = json!([
        tracker("gitlab", "gitlab.com"),
        tracker("github", "github.com")
    ]);
    cache.answer(&first.key, &Ok(answer), now);
    let (groups, _) = cache.groups(&[]);
    let hosts: Vec<&str> = groups.iter().map(|one| one.tracker.host.as_str()).collect();
    assert_eq!(hosts, ["github.com", "gitlab.com"]);
    assert!(groups.iter().all(|group| group.more && !group.scopes));

    let more = cache.load_more("github.com", &[], now).unwrap();
    assert_eq!(more.method, "issues.list");
    assert_eq!(
        more.payload["cursors"],
        json!({"github.com ada/engine": "g1"})
    );
    assert_eq!(more.payload.get("refresh"), None);
    assert_eq!(cache.loading(), Some("github.com"));
    assert_eq!(cache.load_more("gitlab.com", &[], now), None);
    // It fails, is tried again, and brings a newer read of the first one with it.
    cache.answer(&more.key, &Err("No network".into()), now);
    let (groups, _) = cache.groups(&[]);
    assert_eq!(groups[0].failure.as_deref(), Some("No network"));
    assert_eq!(groups[1].failure, None);
    let more = cache.load_more("github.com", &[], now).unwrap();
    let newer = with(entry(3), json!({"title": "Issue 3, renamed"}));
    let older = with(entry(2), json!({"updatedAt": "2026-11-02T10:00:00Z"}));
    let page = page(vec![newer, older], json!({}));
    cache.answer(&more.key, &Ok(page), now);
    let (groups, _) = cache.groups(&[]);
    let titles: Vec<&str> = groups[0]
        .rows
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(titles, ["Issue 3, renamed", "Issue 2"]);
    assert!(!groups[0].more && groups[0].failure.is_none() && groups[1].more);
    assert_eq!(cache.load_more("github.com", &[], now), None);
}

/// A cache whose list has its first page and the one after it.
fn two_pages(now: Instant) -> Cache {
    let mut cache = Cache::default();
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    let cursor = json!({"github.com ada/engine": "c1"});
    cache.answer(&first.key, &Ok(page(vec![entry(1)], cursor)), now);
    let more = cache.load_more("github.com", &[], now).unwrap();
    let cursor = json!({"github.com ada/engine": "c2"});
    cache.answer(&more.key, &Ok(page(vec![entry(2)], cursor)), now);
    assert_eq!(rows(&mut cache), ["#1", "#2"]);
    cache
}

#[test]
fn a_refresh_reads_as_deep_as_the_owner_had_gone() {
    let now = Instant::now();
    let mut cache = two_pages(now);
    let first = cache.refresh(&[], now).unwrap();
    let cursor = json!({"github.com ada/engine": "n1"});
    cache.answer(&first.key, &Ok(page(vec![entry(3)], cursor)), now);
    assert_eq!(
        rows(&mut cache),
        ["#1", "#2"],
        "nothing goes away meanwhile"
    );
    assert!(cache.reading());
    assert_eq!(cache.load_more("github.com", &[], now), None);
    let deeper = only(cache.look(list(), OFFERS, now), "issues.list");
    assert_eq!(
        deeper.payload["cursors"],
        json!({"github.com ada/engine": "n1"})
    );
    assert!(cache.look(list(), OFFERS, now).is_empty());
    let cursor = json!({"github.com ada/engine": "n2"});
    cache.answer(&deeper.key, &Ok(page(vec![entry(1)], cursor)), now);
    assert_eq!(rows(&mut cache), ["#3", "#1"]);
    assert!(!cache.reading() && cache.look(list(), OFFERS, now).is_empty());
}

#[test]
fn a_page_on_its_way_is_read_under_a_newer_first_one() {
    let now = Instant::now();
    let mut cache = two_pages(now);
    let more = cache.load_more("github.com", &[], now).unwrap();
    let first = cache.refresh(&[], now).unwrap();
    let cursor = json!({"github.com ada/engine": "n1"});
    cache.answer(&first.key, &Ok(page(vec![entry(9)], cursor)), now);
    // The older page answers too late to be laid over anything.
    let late = Ok(page(vec![entry(5)], json!({})));
    assert!(cache.answer(&more.key, &late, now));
    let mut asked = 0;
    while let Some(deeper) = cache.look(list(), OFFERS, now).pop() {
        asked += 1;
        let cursor = json!({"github.com ada/engine": format!("n{}", asked + 1)});
        let next = page(vec![entry(9 - asked)], cursor);
        cache.answer(&deeper.key, &Ok(next), now);
    }
    assert_eq!(asked, 2);
    assert_eq!(rows(&mut cache), ["#9", "#8", "#7"]);
}

#[test]
fn another_list_starts_over_and_the_answer_of_the_one_before_is_lost() {
    let now = Instant::now();
    let mut cache = two_pages(now);
    let refresh = cache.refresh(&[], now).unwrap();
    cache.narrow(Filters {
        query: "mill".into(),
        ..Filters::default()
    });
    assert!(!cache.has_list());
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    assert_eq!(first.payload["query"], "mill");
    let late = Ok(page(vec![entry(1)], json!({})));
    assert!(cache.answer(&refresh.key, &late, now));
    assert!(!cache.has_list());
    cache.answer(&first.key, &Ok(page(vec![entry(8)], json!({}))), now);
    assert_eq!(rows(&mut cache), ["#8"]);
}

#[test]
fn what_could_not_be_read_is_said_where_its_issues_would_be() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let mut projects = projects(&["p1", "p2", "p3"]);
    projects[1].repository_identity =
        Some(json!({"provider": "gitlab", "canonicalKey": "gitlab.com/g/p"}));
    let mut answer = page(
        vec![entry(1), json!({"projectId": "p1", "title": "?"})],
        json!({}),
    );
    let mut resting = tracker("gitlab", "gitlab.com");
    resting["configured"] = json!(false);
    resting["detail"] = json!("Sign in to glab.");
    answer["trackers"] = json!([tracker("github", "github.com"), resting]);
    answer["errors"] = json!([
        {"projectId": "p2", "projectTitle": "Mill", "message": "Issue operation list failed: No."},
        {"projectId": "p3", "projectTitle": "Loom", "message": "Gone."}]);
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    cache.answer(&first.key, &Ok(answer), now);
    let (groups, lost) = cache.groups(&projects);
    assert_eq!(lost, 1);
    let said = |group: &super::list::Group| {
        let troubles = group.troubles.iter();
        troubles
            .map(|one| format!("{}: {}", one.title, one.message))
            .collect::<Vec<_>>()
    };
    assert_eq!(said(&groups[0]), ["Loom: Gone."]);
    assert_eq!(said(&groups[1]), ["Mill: No."]);
    assert!(!groups[1].tracker.configured);
    assert_eq!(
        groups[1].tracker.detail.as_deref(),
        Some("Sign in to glab.")
    );
}

#[test]
fn a_failure_is_kept_when_the_answer_names_no_tracker() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let mut answer = page(vec![], json!({}));
    answer["trackers"] = json!([]);
    answer["errors"] = json!([
        {"projectId": "p1", "projectTitle": "Engine", "message": "No."},
        {"projectId": "p1", "projectTitle": "Engine", "message": "No."},
        // A later server's, of no project.
        {"message": "Gone."}]);
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    cache.answer(&first.key, &Ok(answer), now);
    let (groups, _) = cache.groups(&projects(&["p1"]));
    let troubles = groups.iter().flat_map(|group| &group.troubles);
    let said: Vec<_> = troubles.map(|one| (&*one.title, &*one.message)).collect();
    assert_eq!(said, [("Engine", "No."), ("", "Gone.")]);
    // No tracker is made up for them.
    assert!(cache.trackers().is_empty());

    // The failure of a project that the owner hid is not said here either.
    cache.narrow(Filters {
        hidden: vec!["p1".into()],
        ..Filters::default()
    });
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    let mut answer = page(vec![], json!({}));
    answer["trackers"] = json!([]);
    answer["errors"] = json!([{"projectId": "p1", "projectTitle": "Engine", "message": "No."}]);
    cache.answer(&first.key, &Ok(answer), now);
    assert!(cache.groups(&[]).0.is_empty());
}

#[test]
fn the_rows_are_narrowed_here_when_the_tracker_cannot() {
    let mut cache = Cache::default();
    let now = Instant::now();
    cache.narrow(Filters {
        query: "MILL".into(),
        hidden: vec!["p2".into()],
        ..Filters::default()
    });
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    let entries = vec![
        with(entry(1), json!({"title": "The mill stops"})),
        entry(2),
        with(
            entry(3),
            json!({"title": "The mill of another", "projectId": "p2"}),
        ),
        // Two projects on one repository.
        with(
            entry(1),
            json!({"title": "The mill stops", "projectId": "p3"}),
        ),
        // Its tracker is not named, and it is shown all the same.
        with(
            entry(4),
            json!({"title": "A mill", "tracker": "linear", "host": "linear.app", "url": "u4"}),
        ),
    ];
    let mut answer = page(entries, json!({}));
    answer["trackers"][0]["capabilities"]["search"] = json!(false);
    cache.answer(&first.key, &Ok(answer), now);
    assert_eq!(rows(&mut cache), ["#1", "#4"]);
}

#[test]
fn the_rows_are_in_the_order_asked() {
    let entries = vec![
        with(
            entry(1),
            json!({"createdAt": "2026-12-03T10:00:00Z", "scope": "ada/Loom"}),
        ),
        with(entry(2), json!({"updatedAt": "2026-12-05T11:00:00+02:00"})),
        with(entry(3), json!({"updatedAt": "2026-12-05T10:00:00Z"})),
        with(entry(4), json!({"updatedAt": "?", "createdAt": "?"})),
    ];
    for (sort, expected) in [
        (Sort::Updated, ["#3", "#2", "#1", "#4"]),
        (Sort::Created, ["#1", "#2", "#3", "#4"]),
    ] {
        let mut cache = Cache::default();
        cache.narrow(Filters {
            sort,
            ..Filters::default()
        });
        let first = only(cache.look(list(), OFFERS, Instant::now()), "issues.list");
        let answer = Ok(page(entries.clone(), json!({})));
        cache.answer(&first.key, &answer, Instant::now());
        assert_eq!(rows(&mut cache), expected);
        assert!(cache.groups(&[]).0[0].scopes);
    }
}

// What the list is narrowed by.

#[test]
fn the_labels_and_people_are_read_when_the_filters_open() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    let mut answer = page(vec![entry(1)], json!({}));
    let scope = |scope: String| {
        json!({"projectId": "p1", "tracker": "github", "host": "github.com",
        "scope": scope})
    };
    let scopes: Vec<Value> = (0..9).map(|n| scope(format!("ada/r{n}"))).collect();
    answer["scopes"] = json!(scopes);
    cache.answer(&first.key, &Ok(answer), now);
    assert!(cache.look(list(), OFFERS, now).is_empty());

    let open = Screen {
        filters: true,
        ..list()
    };
    let asked = cache.look(open, OFFERS, now);
    assert_eq!(asked.len(), 6, "a few at once");
    assert_eq!(asked[0].method, "issues.candidates");
    assert_eq!(asked[0].payload, scopes[0]);
    let given = json!({"labels": [{"name": "ui", "color": "fff", "description": null},
        {"name": "Bug", "color": null, "description": "Broken"}],
        "assignees": [{"login": "mary", "id": "9"}], "truncated": true});
    for request in &asked {
        cache.answer(&request.key, &Ok(given.clone()), now);
    }
    let rest = cache.look(open, OFFERS, now);
    assert_eq!(rest.len(), 3);
    assert_eq!(cache.candidates_state(), (true, false));
    for request in &rest {
        cache.answer(&request.key, &Err("No".into()), now);
    }
    assert_eq!(cache.candidates_state(), (false, true));
    let names: Vec<&str> = cache
        .candidates()
        .labels
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["Bug", "ui"]);
    assert_eq!(cache.candidates().people.len(), 1);
    assert!(cache.candidates().truncated);
    assert!(cache.look(open, OFFERS, now).is_empty());
    // Those that failed are asked again by whoever opens them again.
    cache.look(list(), OFFERS, now);
    assert_eq!(cache.look(open, OFFERS, now).len(), 3);
}

#[test]
fn a_hidden_project_is_asked_neither_its_labels_nor_its_people() {
    let mut cache = Cache::default();
    let now = Instant::now();
    cache.narrow(Filters {
        hidden: vec!["p2".into()],
        ..Filters::default()
    });
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    let mut answer = page(vec![entry(1)], json!({}));
    let scope = |project: &str, scope: &str| {
        json!({"projectId": project, "tracker": "github", "host": "github.com",
        "scope": scope})
    };
    // The server left the project out, or did not: it is told of a thousand of them at most.
    answer["scopes"] = json!([scope("p1", "ada/engine"), scope("p2", "ada/mill")]);
    cache.answer(&first.key, &Ok(answer), now);
    let open = Screen {
        filters: true,
        ..list()
    };
    let asked = only(cache.look(open, OFFERS, now), "issues.candidates");
    assert_eq!(asked.payload, scope("p1", "ada/engine"));
}

// An issue that is opened.

#[test]
fn an_issue_is_read_when_it_opens_with_the_threads_that_name_it() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let twelve = issue(12);
    let row = Arc::new(Summary::read(&entry(12)).unwrap());
    cache.open(&twelve, Some(row), now);
    assert_eq!(
        cache.known(&twelve).unwrap().summary().unwrap().title,
        "Issue 12"
    );
    let screen = Screen {
        issue: Some(&twelve),
        ..Screen::default()
    };
    let asked = cache.look(screen, OFFERS, now);
    assert_eq!(asked[0].method, "issues.detail");
    let place = json!({"tracker": "github", "host": "github.com", "scope": "Ada/Engine",
        "key": "12"});
    assert_eq!(
        asked[0].payload,
        with(place.clone(), json!({"projectId": "p1"}))
    );
    assert_eq!(
        (asked[1].method, &asked[1].payload),
        ("issues.linkedThreads", &place)
    );
    cache.answer(&asked[0].key, &Ok(detail(12)), now);
    let threads = json!({"threads": [{"id": "t1", "projectId": "p1", "title": "Mill",
        "archivedAt": null, "settled": true}, {"title": "No id"}]});
    cache.answer(&asked[1].key, &Ok(threads), now);
    let known = cache.known(&twelve).unwrap();
    assert!(known.detail.value().unwrap().writable);
    assert_eq!(
        **known.threads.value().unwrap(),
        [LinkedThread {
            id: "t1".into(),
            title: "Mill".into(),
            archived: false,
            settled: true
        }]
    );
    let later = now + Duration::from_secs(3600);
    assert!(cache.look(screen, OFFERS, later).is_empty());
    let again = cache.refresh_issue(&twelve, later).unwrap();
    assert_eq!(again.payload["refresh"], true);
    assert_eq!(cache.refresh_issue(&twelve, later), None);
}

#[test]
fn the_threads_are_read_again_when_the_server_says_a_link_changed() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let twelve = issue(12);
    let screen = Screen {
        issue: Some(&twelve),
        ..Screen::default()
    };
    let answer = |cache: &mut Cache, asked: Vec<Request>| {
        for request in asked {
            let answer = match request.method {
                "issues.detail" => detail(12),
                _ => json!({"threads": []}),
            };
            cache.answer(&request.key, &Ok(answer), now);
        }
    };
    cache.followed(now);
    let asked = cache.look(screen, OFFERS, now + Duration::from_millis(1));
    answer(&mut cache, asked);
    // The one that the server repeats to who subscribes is no news.
    cache.linked(&json!(5));
    assert!(cache.look(screen, OFFERS, now).is_empty());
    cache.linked(&json!(6));
    let asked = only(cache.look(screen, OFFERS, now), "issues.linkedThreads");
    answer(&mut cache, vec![asked]);
    assert_eq!(cache.next(now), None, "no list is on screen");

    // The first change ever comes without a repetition.
    let mut cache = Cache::default();
    cache.followed(now);
    let asked = cache.look(screen, OFFERS, now + Duration::from_millis(1));
    answer(&mut cache, asked);
    cache.linked(&json!(1));
    only(cache.look(screen, OFFERS, now), "issues.linkedThreads");
}

#[test]
fn the_list_is_read_again_when_the_server_says_so_and_no_faster_than_it_grows_old() {
    let mut cache = Cache::default();
    let start = Instant::now();
    let after = |seconds: u64| start + Duration::from_secs(seconds);
    let read = |cache: &mut Cache, asked: Request, at: Instant| {
        cache.answer(&asked.key, &Ok(page(vec![entry(1)], json!({}))), at);
    };
    cache.followed(start);
    let first = only(cache.look(list(), OFFERS, after(1)), "issues.list");
    read(&mut cache, first, after(1));
    // Its own repetition is no news.
    cache.linked(&json!(4));
    assert_eq!(cache.next(after(1)), None);

    // An agent works on a linked thread: the server speaks every few seconds.
    for (signal, at) in [(5, 5), (6, 15), (7, 25)] {
        cache.linked(&json!(signal));
        assert!(cache.look(list(), OFFERS, after(at)).is_empty(), "{at}");
        assert_eq!(cache.next(after(at)), Some(Duration::from_secs(31 - at)));
    }
    let again = only(cache.look(list(), OFFERS, after(31)), "issues.list");
    assert!(again.payload.get("refresh").is_none());
    assert_eq!(cache.next(after(31)), None);
    read(&mut cache, again, after(32));
    // Once is enough: time alone reads nothing.
    assert!(cache.look(list(), OFFERS, after(3600)).is_empty());

    // Nothing is read for a list that is not on screen.
    cache.look(Screen::default(), OFFERS, after(3600));
    cache.linked(&json!(8));
    assert_eq!(cache.next(after(3600)), None);
    assert!(
        cache
            .look(Screen::default(), OFFERS, after(3601))
            .is_empty()
    );
}

#[test]
fn what_the_server_tells_waits_until_the_window_is_used() {
    let mut cache = Cache::default();
    let start = Instant::now();
    let after = |seconds: u64| start + Duration::from_secs(seconds);
    let twelve = issue(12);
    let used = Screen {
        issue: Some(&twelve),
        ..list()
    };
    let unused = Screen { away: true, ..used };
    let answer = |cache: &mut Cache, asked: Vec<Request>, at: Instant| {
        let methods: Vec<_> = asked.iter().map(|one| one.method).collect();
        for request in asked {
            let answer = match request.method {
                "issues.list" => page(vec![entry(12)], json!({})),
                "issues.detail" => detail(12),
                _ => json!({"threads": []}),
            };
            cache.answer(&request.key, &Ok(answer), at);
        }
        methods
    };
    // What comes on screen is read all the same.
    let asked = cache.look(unused, OFFERS, start);
    let all = ["issues.list", "issues.detail", "issues.linkedThreads"];
    assert_eq!(answer(&mut cache, asked, start), all);
    cache.linked(&json!(2));
    assert!(cache.look(unused, OFFERS, after(3600)).is_empty());
    let asked = cache.look(used, OFFERS, after(3601));
    let told = ["issues.list", "issues.linkedThreads"];
    assert_eq!(answer(&mut cache, asked, after(3601)), told);
}

#[test]
fn the_issues_kept_are_few() {
    let mut cache = Cache::default();
    let start = Instant::now();
    for number in 1..=40 {
        let now = start + Duration::from_secs(number);
        cache.open(&issue(number), None, now);
    }
    assert!(cache.known(&issue(24)).is_none());
    assert!(cache.known(&issue(25)).is_some());
}

// The issues of a thread.

fn gitlab(number: u64) -> Value {
    with(
        entry(number),
        json!({"tracker": "gitlab", "host": "gitlab.com", "scope": "g/p"}),
    )
}

#[test]
fn a_threads_issues_are_read_together_where_the_server_can() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let links: Vec<Reference> = [gitlab(1), gitlab(2), gitlab(3), entry(12)]
        .iter()
        .map(|one| Reference::of(one).unwrap())
        .collect();
    let screen = Screen {
        links: &links,
        ..Screen::default()
    };
    let asked = cache.look(screen, OFFERS, now);
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].method, "issues.summaries");
    assert_eq!(
        asked[0].payload,
        json!({"projectId": "p1", "tracker": "gitlab", "host": "gitlab.com", "scope": "g/p",
            "keys": ["1", "2", "3"]})
    );
    assert_eq!(asked[1].method, "issues.detail");
    // A summary names no project, and one that the tracker no longer has is left out.
    let summaries = json!([
        without(gitlab(2), "projectId"),
        without(gitlab(1), "projectId")
    ]);
    cache.answer(&asked[0].key, &Ok(summaries), now);
    cache.answer(&asked[1].key, &Ok(detail(12)), now);
    let titles: Vec<Option<&str>> = links
        .iter()
        .map(|link| cache.linked_summary(link).map(|one| one.title.as_str()))
        .collect();
    assert_eq!(
        titles,
        [Some("Issue 1"), Some("Issue 2"), None, Some("Issue 12")]
    );
    assert!(cache.look(screen, OFFERS, now).is_empty());

    // An older server is asked one by one, a few at once.
    let mut cache = Cache::default();
    let older = Offers {
        summaries: false,
        ..OFFERS
    };
    let links: Vec<Reference> = (1..=20)
        .map(|n| Reference::of(&gitlab(n)).unwrap())
        .collect();
    let screen = Screen {
        links: &links,
        ..Screen::default()
    };
    let mut asked = 0;
    loop {
        let requests = cache.look(screen, older, now);
        assert!(requests.len() <= 6);
        if requests.is_empty() {
            break;
        }
        for request in requests {
            assert_eq!(request.method, "issues.detail");
            asked += 1;
            assert!(asked <= 20, "a failure is asked again without end");
            cache.answer(&request.key, &Err("No".into()), now);
        }
    }
    assert_eq!(asked, 20);
}

#[test]
fn the_rows_kept_of_the_threads_issues_are_few() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let row = |number: u64| [Reference::of(&gitlab(number)).unwrap()];
    // One at a time shows, as when many threads are opened one after the other.
    let mut look_at = |number: u64| {
        let links = row(number);
        let screen = Screen {
            links: &links,
            ..Screen::default()
        };
        let asked = only(cache.look(screen, OFFERS, now), "issues.summaries");
        cache.answer(&asked.key, &Ok(json!([gitlab(number)])), now);
        let kept = (1..=number).filter(|n| cache.linked_summary(&row(*n)[0]).is_some());
        kept.collect::<Vec<_>>()
    };
    for number in 1..256 {
        look_at(number);
    }
    assert_eq!(look_at(256).len(), 256);
    // Past it, those that are not on screen go at once.
    assert_eq!(look_at(257), [257]);
}

// The server.

#[test]
fn a_method_the_server_does_not_have_is_asked_once() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let twelve = issue(12);
    let screen = Screen {
        issue: Some(&twelve),
        ..Screen::default()
    };
    let asked = cache.look(screen, OFFERS, now);
    for request in &asked {
        cache.answer(&request.key, &Err(UNKNOWN_REQUEST.into()), now);
    }
    let thirteen = issue(13);
    let other = Screen {
        issue: Some(&thirteen),
        ..Screen::default()
    };
    assert!(cache.look(other, OFFERS, now).is_empty());
    let failure = cache.known(&thirteen).unwrap().detail.failure();
    assert_eq!(failure, Some(&Failure::OldServer));
    // The server that comes back may be a newer one.
    cache.lost();
    assert_eq!(cache.look(other, OFFERS, now).len(), 2);
}

#[test]
fn what_was_on_its_way_is_asked_again_once_the_connection_is_back() {
    let now = Instant::now();
    let mut cache = two_pages(now);
    let refresh = cache.refresh(&[], now).unwrap();
    cache.lost();
    assert!(!cache.reading());
    assert_eq!(rows(&mut cache), ["#1", "#2"]);
    let late = Ok(page(vec![entry(9)], json!({})));
    assert!(cache.answer(&refresh.key, &late, now));
    assert_eq!(rows(&mut cache), ["#1", "#2"]);
    only(cache.look(list(), OFFERS, now), "issues.list");
}

/// It is no longer said to be old: it is read again when it is, and not for a short loss.
#[test]
fn a_list_and_a_threads_issues_grown_old_are_read_again_once_the_connection_is_back() {
    let then = Instant::now();
    let links = [gitlab(5)];
    let of = Reference::of(&links[0]).unwrap();
    let screen = Screen {
        list: true,
        links: std::slice::from_ref(&of),
        ..Screen::default()
    };
    let mut cache = Cache::default();
    let read = |cache: &mut Cache, now: Instant| {
        let asked = cache.look(screen, OFFERS, now);
        for request in &asked {
            let answer = match request.method {
                "issues.list" => page(vec![entry(1)], json!({})),
                _ => json!(links),
            };
            cache.answer(&request.key, &Ok(answer), now);
        }
        asked.len()
    };
    assert_eq!(read(&mut cache, then), 2);
    let soon = then + Duration::from_secs(5);
    cache.lost();
    assert_eq!(read(&mut cache, soon), 0);
    let later = then + Duration::from_secs(600);
    assert_eq!(read(&mut cache, later), 0, "time alone reads nothing");
    cache.lost();
    assert_eq!(read(&mut cache, later), 2);
}

#[test]
fn another_server_is_told_nothing_of_the_one_before() {
    let now = Instant::now();
    let mut cache = two_pages(now);
    cache.narrow(Filters {
        query: "mill".into(),
        ..Filters::default()
    });
    let first = only(cache.look(list(), OFFERS, now), "issues.list");
    cache.forget();
    let late = Ok(page(vec![entry(9)], json!({})));
    assert!(cache.answer(&first.key, &late, now));
    assert!(!cache.has_list() && cache.trackers().is_empty());
    let own = only(cache.look(list(), OFFERS, now), "issues.list");
    assert_ne!(own.key, first.key);
    assert_eq!(own.payload["query"], "mill", "the filters are the owner's");
    assert!(!cache.answer("pull-requests:1", &late, now));
}
