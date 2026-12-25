use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::protocol::UNKNOWN_REQUEST;
use crate::pull_requests::cache::{Cache, Offers, Request, Screen};
use crate::pull_requests::{Detail, Failure, Reference};

const SHA: &str = "0123456789abcdef";
const AT: &str = "2026-12-02T10:00:00Z";

fn reference(number: u64) -> Reference {
    Reference::new("p1", Some("github.com"), "ada/engine", number)
}

fn wanted(page: u32) -> Wanted {
    Wanted {
        page,
        sha: Some(SHA.to_owned()),
    }
}

/// A text, a page of HTML, and one that is neither (`pullRequestsArtifacts` of `ws.ts`).
fn page() -> Value {
    json!({"items": [
        {"number": 1, "name": "Report", "author": "ada", "commitSha": SHA, "markdown": "# All well"},
        {"number": 2, "name": "Coverage", "author": null, "commitSha": null, "markdown": null,
            "htmlUpdatedAt": AT},
        {"number": 3, "name": "Traces", "author": "bob", "commitSha": SHA, "markdown": null}],
        "hasNextPage": true})
}

fn read(value: Value) -> Result<Artifacts, String> {
    Artifacts::read(&value)
}

/// What is asked of them while the page `wanted` shows.
fn look(cache: &mut Cache, wanted: &Wanted, now: Instant) -> Vec<Request> {
    let reference = reference(12);
    let screen = Screen {
        pull_request: Some(&reference),
        artifacts: Some(wanted),
        focused: true,
        ..Screen::default()
    };
    let asked = cache.look(screen, Offers::default(), now).into_iter();
    asked
        .filter(|request| request.method == "pullRequests.artifacts")
        .collect()
}

fn answer(cache: &mut Cache, request: &Request, value: Value, now: Instant) {
    assert!(cache.answer(&request.key, &Ok(value), now));
}

#[test]
fn each_kind_is_told_from_the_others() {
    let artifacts = read(page()).unwrap();
    assert!(artifacts.more);
    let [report, coverage, traces] = &artifacts.items[..] else {
        panic!("{artifacts:?}");
    };
    assert_eq!(report.text.as_ref().unwrap().text().as_ref(), "# All well");
    assert_eq!(
        (report.author.as_deref(), report.commit.as_deref()),
        (Some("ada"), Some(SHA))
    );
    assert_eq!(
        (coverage.html.as_deref(), &coverage.text),
        (Some(AT), &None)
    );
    assert!(report.opens() && coverage.opens() && !traces.opens());

    // What the contract lets be left out, and a name that is not one line.
    let bare = json!({"items": [{"number": 4, "name": "a\nb\u{202e}c"}]});
    let bare = read(bare).unwrap();
    assert!(!bare.more && !bare.items[0].opens());
    assert!(
        !bare.items[0].name.contains(['\n', '\u{202e}']),
        "{:?}",
        bare.items[0].name
    );
    // One that is there and says nothing opens on nothing; one that is too long is not here.
    let text = |text: &str| {
        let one = json!({"items": [{"number": 4, "name": "a", "markdown": text}]});
        read(one).unwrap().items.remove(0).text
    };
    assert_eq!(text("<!-- a mark -->"), Some(Body::new("")));
    assert_eq!(text(&"a".repeat(TEXT + 1)), None);
}

#[test]
fn what_is_not_a_page_of_them_is_not_read_as_an_empty_one() {
    for odd in [
        json!(null),
        json!({}),
        json!({"items": "none"}),
        json!({"items": [{"name": "without a number"}]}),
        json!({"items": [{"number": 0, "name": "zero"}]}),
    ] {
        assert_eq!(read(odd.clone()), Err(UNREADABLE.to_owned()), "{odd}");
    }
    assert_eq!(read(json!({"items": []})).unwrap().items, []);
}

#[test]
fn a_source_is_read_by_its_lines() {
    let source = Source::of("<html>\r\n\n<b>é</b>\nend").unwrap();
    let lines: Vec<(&str, bool)> = (0..source.len()).map(|at| source.line(at)).collect();
    assert_eq!(
        lines,
        [
            ("<html>", true),
            ("", true),
            ("<b>é</b>", true),
            ("end", true)
        ]
    );
    assert_eq!(source.line(4), ("", true));
    assert_eq!(Source::of("one\n").unwrap().len(), 1);
    assert!(Source::of("").unwrap().is_empty());

    // The whole of a page may be one line: it is cut, and says so.
    let long = "é".repeat(LONGEST + 1);
    let source = Source::of(&format!("{long}\n{}\nlast", &long[2..])).unwrap();
    let (shown, whole) = source.line(0);
    assert_eq!((shown.chars().count(), whole), (LONGEST, false));
    let (shown, whole) = source.line(1);
    assert_eq!((shown.chars().count(), whole), (LONGEST, true));
    assert_eq!(source.line(2), ("last", true));

    let many = Source::of(&"\n".repeat(LINES + 5)).unwrap();
    assert_eq!((many.len(), many.cut), (LINES, true));
    assert_eq!(many.text().len(), LINES + 5, "it is copied whole");
    let just = Source::of(&"a\n".repeat(LINES)).unwrap();
    assert_eq!((just.len(), just.cut), (LINES, false));
    assert!(Source::of(&"a".repeat(HTML)).is_ok());
    assert!(Source::of(&"a".repeat(HTML + 1)).is_err());
    assert!(Source::read(&json!({"items": [], "hasNextPage": false})).is_err());
}

#[test]
fn only_a_forge_that_has_them_shows_them() {
    let detail = |changes: &[(&str, Value)]| {
        let mut value = json!({"provider": "github", "repository": "ada/engine", "number": 12,
            "state": "open", "url": "https://github.com/ada/engine/pull/12",
            "capabilities": {"artifacts": true}});
        for (key, change) in changes {
            value[*key] = change.clone();
        }
        Detail::read(&value).unwrap().artifacts_url()
    };
    let own = "https://github.com/ada/engine/pull/12/artifacts";
    assert_eq!(detail(&[]).as_deref(), Some(own));
    let slash = json!("https://github.com/ada/engine/pull/12/");
    assert_eq!(detail(&[("url", slash)]).as_deref(), Some(own));
    for (key, other) in [
        ("capabilities", json!({})),
        ("capabilities", json!({"artifacts": "yes"})),
        ("provider", json!("gitlab")),
        // Neither GitHub's own server, nor one that looks like it.
        ("url", json!("https://git.example/ada/engine/pull/12")),
        (
            "url",
            json!("https://github.com.evil.example/ada/engine/pull/12"),
        ),
    ] {
        assert_eq!(detail(&[(key, other.clone())]), None, "{key} {other}");
    }
}

#[test]
fn a_page_of_them_is_asked_when_it_shows_and_once() {
    let (mut cache, now) = (Cache::default(), Instant::now());
    let asked = look(&mut cache, &wanted(1), now);
    let own = json!({"projectId": "p1", "host": "github.com", "repository": "ada/engine",
        "number": 12, "page": 1, "headSha": SHA});
    assert_eq!(
        asked.iter().map(|one| &one.payload).collect::<Vec<_>>(),
        [&own]
    );
    assert_eq!(look(&mut cache, &wanted(1), now), []);
    answer(&mut cache, &asked[0], page(), now);
    let known = cache.known(&reference(12)).unwrap();
    assert_eq!(
        known
            .artifacts(&wanted(1))
            .unwrap()
            .value()
            .unwrap()
            .items
            .len(),
        3
    );
    assert!(
        known.artifacts(&wanted(2)).is_none(),
        "it is another page's"
    );
    let later = now + Duration::from_secs(3600);
    assert_eq!(
        look(&mut cache, &wanted(1), later),
        [],
        "nothing is asked by the clock"
    );

    // Without a commit there is none to name.
    let bare = Wanted { page: 1, sha: None };
    let asked = look(&mut cache, &bare, now);
    assert!(asked[0].payload["headSha"].is_null());
    assert_eq!(asked.len(), 1);
}

/// The answer for the page that was left is not taken for that of the one that shows.
#[test]
fn a_late_page_is_not_shown_as_another() {
    let (mut cache, now) = (Cache::default(), Instant::now());
    let first = look(&mut cache, &wanted(1), now).remove(0);
    let second = look(&mut cache, &wanted(2), now).remove(0);
    assert_eq!(second.payload["page"], 2);
    answer(&mut cache, &first, page(), now);
    let shown = |cache: &Cache| {
        let known = cache.known(&reference(12)).unwrap();
        let read = known.artifacts(&wanted(2)).unwrap();
        read.value().map(|page| page.items.len())
    };
    assert_eq!(shown(&cache), None);
    answer(&mut cache, &second, json!({"items": []}), now);
    assert_eq!(shown(&cache), Some(0));
}

#[test]
fn one_that_failed_is_asked_again_by_a_press_and_an_older_server_is_not() {
    let (mut cache, now) = (Cache::default(), Instant::now());
    let asked = look(&mut cache, &wanted(1), now).remove(0);
    cache.answer(&asked.key, &Err("No answer".to_owned()), now);
    let failure = |cache: &Cache| {
        let known = cache.known(&reference(12)).unwrap();
        known.artifacts(&wanted(1)).unwrap().failure().cloned()
    };
    assert!(failure(&cache).is_some());
    assert_eq!(look(&mut cache, &wanted(1), now), []);
    cache.artifacts_again(&reference(12));
    let asked = look(&mut cache, &wanted(1), now).remove(0);
    cache.answer(&asked.key, &Err(UNKNOWN_REQUEST.to_owned()), now);
    assert_eq!(failure(&cache), Some(Failure::OldServer));
    assert_eq!(
        look(&mut cache, &wanted(2), now),
        [],
        "it is known not to have them"
    );
}

/// The source of a page of HTML is asked by a press alone, and one is kept for all.
#[test]
fn a_source_is_asked_by_a_press_and_one_is_kept() {
    let (mut cache, now) = (Cache::default(), Instant::now());
    let asked = look(&mut cache, &wanted(1), now).remove(0);
    answer(&mut cache, &asked, page(), now);
    let artifacts = read(page()).unwrap();
    let (report, coverage) = (&artifacts.items[0], &artifacts.items[1]);
    assert_eq!(
        cache.ask_source(&reference(12), report, now),
        None,
        "it has none"
    );
    let asked = cache.ask_source(&reference(12), coverage, now).unwrap();
    let own = json!({"projectId": "p1", "host": "github.com", "repository": "ada/engine",
        "number": 12, "page": 1, "headSha": SHA, "html": {"number": 2, "updatedAt": AT}});
    assert_eq!(
        (asked.method, &asked.payload),
        ("pullRequests.artifacts", &own)
    );
    assert_eq!(cache.ask_source(&reference(12), coverage, now), None);
    let html = json!({"items": [], "hasNextPage": false, "html": "<b>89%</b>"});
    answer(&mut cache, &asked, html, now);
    let lines = |cache: &Cache, of: &Artifact| {
        let known = cache.known(&reference(12)).unwrap();
        known
            .source(of)
            .and_then(Read::value)
            .map(|source| source.len())
    };
    use crate::pull_requests::cache::Read;
    assert_eq!(lines(&cache, coverage), Some(1));
    assert_eq!(
        cache.ask_source(&reference(12), coverage, now),
        None,
        "it is there"
    );
    // Changed since, it is another one: nobody has asked for it.
    let changed = Artifact {
        html: Some("later".to_owned()),
        ..coverage.clone()
    };
    assert_eq!(lines(&cache, &changed), None);

    // Another pull request's takes its place.
    let other = reference(13);
    let screen = Screen {
        pull_request: Some(&other),
        focused: true,
        ..Screen::default()
    };
    cache.look(screen, Offers::default(), now);
    assert!(cache.ask_source(&other, coverage, now).is_some());
    assert_eq!(lines(&cache, coverage), None);
    // What is on its way when the connection goes is not waited for, nor asked by itself.
    cache.lost();
    let known = cache.known(&other).unwrap();
    assert!(!known.source(coverage).unwrap().waiting());
    assert!(cache.ask_source(&other, coverage, now).is_some());
}
