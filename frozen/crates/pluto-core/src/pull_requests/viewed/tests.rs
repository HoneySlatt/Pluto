use serde_json::json;

use super::*;
use crate::pull_requests::Reference;
use crate::pull_requests::cache::{Cache, Known, Offers, Request, Screen};
use crate::pull_requests::writes::{Answered, Ending, Write, Writes};

fn reference() -> Reference {
    Reference::new("p1", Some("github.com"), "ada/engine", 12)
}

fn press(path: &str, viewed: bool) -> Press {
    Press {
        path: path.to_owned(),
        viewed,
        revision: None,
    }
}

/// What is asked for the marks while the changes show, or not.
fn look(cache: &mut Cache, marks: bool, now: Instant) -> Option<Request> {
    let reference = reference();
    let screen = Screen {
        pull_request: Some(&reference),
        marks,
        focused: true,
        ..Screen::default()
    };
    let mut asked = cache.look(screen, Offers::default(), now).into_iter();
    asked.find(|request| request.method == "pullRequests.filesViewed")
}

fn read(cache: &mut Cache, request: &Request, files: Value, now: Instant) {
    let answer = json!({"files": files, "truncated": false});
    assert!(cache.answer(&request.key, &Ok(answer), now));
}

fn known(cache: &Cache) -> &Known {
    cache.known(&reference()).expect("a pull request")
}

#[test]
fn the_marks_are_read_with_what_makes_no_sense_in_them() {
    let marks = Marks::read(&json!({"truncated": true, "later": 1, "files": [
        {"path": "a.rs", "state": "viewed"},
        {"path": "b.rs", "state": "dismissed"},
        {"path": "c.rs", "state": "skimmed"},
        {"path": 7, "state": "viewed"},
        {"path": "d.rs"},
        null,
    ]}));
    let marks = marks.expect("the marks");
    assert!(marks.truncated);
    let presses = Presses::default();
    let viewed = Viewed {
        marks: Some(&marks),
        presses: &presses,
    };
    assert!(viewed.is_viewed("a.rs") && !viewed.is_changed("a.rs"));
    assert!(!viewed.is_viewed("b.rs") && viewed.is_changed("b.rs"));
    // A word of a later server claims nothing.
    assert!(!viewed.is_viewed("c.rs") && !viewed.is_changed("c.rs"));
    assert!(!viewed.is_viewed("d.rs") && !viewed.is_viewed("absent.rs"));
    assert_eq!(viewed.mark("c.rs"), Some(&Mark::Unknown("skimmed".into())));
    assert_eq!(
        Marks::read(&json!({"files": {}})),
        Err(UNREADABLE.to_owned())
    );
    assert_eq!(Marks::read(&json!(null)), Err(UNREADABLE.to_owned()));
}

/// T3 reads them every 15 seconds: here when the reader turns to them.
#[test]
fn the_marks_are_asked_when_they_show() {
    let start = Instant::now();
    let mut cache = Cache::default();
    assert_eq!(look(&mut cache, false, start), None);
    let request = look(&mut cache, true, start).expect("they show");
    assert_eq!(request.payload, reference().payload());
    assert_eq!(look(&mut cache, true, start), None);
    read(&mut cache, &request, json!([]), start);
    let later = start + Duration::from_secs(600);
    assert_eq!(
        look(&mut cache, true, later),
        None,
        "never by the clock alone"
    );
    assert_eq!(look(&mut cache, false, later), None);
    let request = look(&mut cache, true, later).expect("the reader came back");
    read(&mut cache, &request, json!([]), later);
    assert_eq!(look(&mut cache, false, later), None);
    assert_eq!(look(&mut cache, true, later), None, "they were just read");
    // A failure is asked about again by whoever comes back.
    cache.marks_settled(&reference(), false, later);
    let request = look(&mut cache, true, later).expect("after a write");
    assert!(cache.answer(&request.key, &Err("No".into()), later));
    assert_eq!(look(&mut cache, true, later), None);
    assert_eq!(look(&mut cache, false, later), None);
    assert!(look(&mut cache, true, later).is_some());
}

#[test]
fn a_press_shows_at_once_and_leaves_a_moment_later() {
    let start = Instant::now();
    let reference = reference();
    let mut cache = Cache::default();
    let request = look(&mut cache, true, start).expect("they show");
    let files =
        json!([{"path": "a.rs", "state": "viewed"}, {"path": "b.rs", "state": "dismissed"}]);
    read(&mut cache, &request, files, start);
    assert_eq!(known(&cache).viewed().count(), 1);
    let version = known(&cache).viewed().version();

    let long = "x".repeat(PATH + 1);
    let presses = ["b.rs", "c.rs", "", long.as_str()].map(|path| press(path, true));
    cache.press(&reference, presses.into(), start);
    cache.press(&reference, vec![press("a.rs", false)], start);
    let viewed = known(&cache).viewed();
    assert!(viewed.is_viewed("b.rs") && viewed.is_viewed("c.rs") && !viewed.is_viewed("a.rs"));
    assert!(!viewed.is_changed("b.rs"));
    assert_eq!(viewed.count(), 2);
    assert_ne!(viewed.version(), version);
    // Another may follow on the page that shows; away from it they leave at once.
    let due = |cache: &Cache, shown: bool, now| cache.pressed(shown.then_some(&reference), now);
    assert_eq!(due(&cache, true, start), [(reference.clone(), PAUSE)]);
    let later = start + PAUSE;
    assert_eq!(
        due(&cache, true, later),
        [(reference.clone(), Duration::ZERO)]
    );
    assert_eq!(
        due(&cache, false, start),
        [(reference.clone(), Duration::ZERO)]
    );

    let batch = cache.marks_to_send(&reference);
    let sent = [
        press("a.rs", false),
        press("b.rs", true),
        press("c.rs", true),
    ];
    assert_eq!(batch, sent);
    cache.marks_sent(&reference);
    assert_eq!(due(&cache, false, later), []);
    // Pressed again while it is on its way, one is sent again after.
    cache.press(&reference, vec![press("c.rs", false)], later);
    cache.marks_settled(&reference, true, later);
    assert_eq!(cache.marks_to_send(&reference), [press("c.rs", false)]);
    assert!(known(&cache).viewed().is_viewed("b.rs"));
}

/// A read that left before the write says nothing of it; the one after says all, a push meanwhile
/// included.
#[test]
fn a_press_stands_until_it_is_read_back() {
    let start = Instant::now();
    let later = |seconds| start + Duration::from_secs(seconds);
    let mut cache = Cache::default();
    let early = look(&mut cache, true, start).expect("they show");
    cache.press(&reference(), vec![press("a.rs", true)], start);
    cache.marks_sent(&reference());
    cache.marks_settled(&reference(), true, later(1));
    read(&mut cache, &early, json!([]), later(2));
    assert!(known(&cache).viewed().is_viewed("a.rs"), "it left before");
    let after = look(&mut cache, true, later(2)).expect("read again after the write");
    let files = json!([{"path": "a.rs", "state": "dismissed"}]);
    read(&mut cache, &after, files, later(3));
    let viewed = known(&cache).viewed();
    assert!(viewed.is_changed("a.rs") && !viewed.is_viewed("a.rs"));
    assert_eq!(viewed.count(), 0);
}

#[test]
fn a_press_that_was_refused_is_taken_back() {
    let now = Instant::now();
    let mut cache = Cache::default();
    let request = look(&mut cache, true, now).expect("they show");
    read(&mut cache, &request, json!([]), now);
    cache.press(
        &reference(),
        vec![press("a.rs", true), press("b.rs", true)],
        now,
    );
    cache.marks_sent(&reference());
    cache.press(&reference(), vec![press("b.rs", true)], now);
    cache.marks_settled(&reference(), false, now);
    let viewed = known(&cache).viewed();
    assert!(!viewed.is_viewed("a.rs"));
    assert!(viewed.is_viewed("b.rs"), "it was pressed since");
    assert!(look(&mut cache, true, now).is_some());
}

/// One name that the server refuses would take those of the other files with it.
#[test]
fn a_version_that_the_server_would_refuse_is_left_out() {
    let now = Instant::now();
    let mut cache = Cache::default();
    look(&mut cache, true, now).expect("they show");
    let versions = [
        "a".repeat(REVISION),
        "b".repeat(REVISION + 1),
        String::new(),
    ];
    let of = |(at, version): (usize, &String)| Press {
        revision: Some(version.clone()),
        ..press(&format!("{at}.rs"), true)
    };
    let presses = versions.iter().enumerate().map(of).collect();
    cache.press(&reference(), presses, now);
    let sent = cache.marks_to_send(&reference()).into_iter();
    let sent: Vec<Option<String>> = sent.map(|press| press.revision).collect();
    assert_eq!(sent, [Some(versions[0].clone()), None, None]);
}

#[test]
fn marks_are_sent_by_the_five_hundred() {
    let now = Instant::now();
    let mut writes = Writes::default();
    let mut files: Vec<Press> = (0..501).map(|n| press(&format!("{n}.rs"), true)).collect();
    files[0].revision = Some("2f8".into());
    files[1].viewed = false;
    let first = writes.start(&reference(), Write::Viewed(files));
    let first = first.expect("a request");
    assert_eq!(first.method, "pullRequests.setFilesViewed");
    let sent = first.payload["files"].as_array().expect("files");
    assert_eq!(sent.len(), 500);
    assert_eq!(
        sent[0],
        json!({"path": "0.rs", "viewed": true, "revision": "2f8"})
    );
    assert_eq!(sent[1], json!({"path": "1.rs", "viewed": false}));
    // One thing at a time leaves for a pull request.
    assert_eq!(writes.start(&reference(), Write::Close), None);
    let next = writes.answer(&first.key, &Ok(Value::Null), now);
    let Some(Answered::Next(next)) = next else {
        panic!("{next:?}")
    };
    assert_eq!(
        next.payload["files"],
        json!([{"path": "500.rs", "viewed": true}])
    );
    let last = writes.answer(&next.key, &Err(crate::protocol::NO_RECEIPT.into()), now);
    let Some(Answered::Settled(settled)) = last else {
        panic!("{last:?}")
    };
    // Nobody waits for the pull request to be read again: it did not change.
    assert_eq!(settled.ending, Ending::Unknown(String::new()));
    assert_eq!(
        (writes.unread(&reference()), writes.told(&reference())),
        (None, None)
    );
    assert!(writes.start(&reference(), Write::Close).is_some());
}

/// Told that it is interrupted, the server kills the forge's tool among the files that it marks.
#[test]
fn marks_on_their_way_are_never_cut() {
    let files = vec![press("a.rs", true)];
    let request = Writes::default().start(&reference(), Write::Viewed(files));
    let method = request.expect("the marks").method;
    assert!(crate::protocol::writes_on_a_forge(method), "{method}");
}
