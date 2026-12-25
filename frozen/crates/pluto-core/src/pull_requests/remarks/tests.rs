use std::time::Instant;

use super::*;
use crate::pull_requests::Reference;
use crate::pull_requests::changes::{FILES, ONE, Of, Page, Shelf};

const OLD: &str = "1111111";
const NEW: &str = "2222222";
const HUNKS: &str = "@@ -10,4 +10,5 @@\n one\n-two\n+deux\n+2\n three\n four\n\
    @@ -40,2 +41,2 @@\n-gone\n+came\n kept\n";

fn entry(path: &str, body: &str) -> String {
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n{body}")
}

/// What was read of a diff at `head`, from the server's answer.
struct Read {
    shelf: Shelf,
    of: Of,
}

impl Read {
    fn new(head: &str, answer: Value) -> Self {
        let (mut shelf, now) = (Shelf::default(), Instant::now());
        let of = Of {
            reference: Reference::new("p", Some("github.com"), "ada/engine", 12),
            commit: None,
        };
        let order = shelf.look(&of, Some(head), (true, false), now).unwrap();
        let page = Page::read(200, answer.to_string().as_bytes(), (ONE, FILES));
        assert!(shelf.answer(order.serial, page, now));
        Self { shelf, of }
    }

    fn patch(head: &str, patch: &str) -> Self {
        Self::new(
            head,
            json!({"patch": patch, "truncated": false, "nextCursor": null}),
        )
    }

    fn changes(&self) -> &Changes {
        self.shelf.get(&self.of).unwrap()
    }

    fn remark(&self, rows: (usize, usize), ranges: bool) -> Option<Remark> {
        Remark::new(&self.changes().files[0], rows, ranges, OLD, "Why?")
    }
}

/// On the lines from `first` to `last` of the diff that most of these are about.
fn remark(first: usize, last: usize) -> Remark {
    let read = Read::patch(OLD, &entry("a.rs", HUNKS));
    read.remark((first, last), true).unwrap()
}

#[test]
fn a_comment_is_on_the_lines_as_the_contract_names_them() {
    // The rows: 9 hidden, one, two, deux, 2, three, four, 26 hidden, gone, came, kept.
    let payload = |first, last| {
        let remark = remark(first, last);
        remark.payload(remark.lines())
    };
    let one = |position: Value| json!({"path": "a.rs", "position": position, "body": "Why?"});
    let context = json!({"kind": "context", "oldLine": 12, "newLine": 13, "side": "right"});
    assert_eq!(payload(5, 5), one(context.clone()));
    assert_eq!(
        payload(2, 2),
        one(json!({"kind": "deleted", "oldLine": 11}))
    );
    let added = json!({"kind": "added", "newLine": 11});
    assert_eq!(payload(3, 3), one(added.clone()));
    let mut several = one(context);
    several["startPosition"] = added;
    assert_eq!(payload(3, 5), several);
    assert_eq!(remark(3, 5).lines().label(), "Lines 11 to 13");
    assert_eq!(remark(3, 3).lines().label(), "Line 11");
}

#[test]
fn a_range_that_the_forge_would_refuse_is_its_last_line() {
    let read = Read::patch(OLD, &entry("a.rs", HUNKS));
    let last = json!({"kind": "context", "oldLine": 41, "newLine": 42, "side": "right"});
    let sent = |rows, ranges| {
        let remark = read.remark(rows, ranges).unwrap();
        remark.payload(remark.lines())
    };
    // Over two hunks, then on a forge that takes one line.
    assert_eq!(sent((3, 10), true)["startPosition"], Value::Null);
    assert_eq!(sent((3, 10), true)["position"], last);
    assert_eq!(sent((3, 5), false)["startPosition"], Value::Null);
    // Lines that are hidden, and none at all.
    assert_eq!(read.remark((7, 7), true), None);
    assert_eq!(read.remark((0, 0), true), None);
    assert_eq!(read.remark((90, 91), true), None);
}

#[test]
fn a_file_that_was_renamed_has_both_its_names() {
    let patch = "diff --git a/old name.rs b/new name.rs\nsimilarity index 90%\n\
        rename from old name.rs\nrename to new name.rs\n--- a/old name.rs\n+++ b/new name.rs\n\
        @@ -1 +1 @@\n-a\n+b\n";
    let read = Read::patch(OLD, patch);
    let remark = read.remark((1, 1), true).unwrap();
    let payload = remark.payload(remark.lines());
    assert_eq!(payload["path"], "new name.rs");
    assert_eq!(payload["oldPath"], "old name.rs");
    assert_eq!(Remark::read(&remark.to_json().to_string()), Some(remark));
}

#[test]
fn what_is_kept_is_read_back_or_left_as_it_is() {
    for (first, last) in [(1, 1), (2, 2), (3, 5)] {
        let remark = remark(first, last);
        assert_eq!(Remark::read(&remark.to_json().to_string()), Some(remark));
    }
    let whole = remark(3, 5).to_json();
    let with = |key: &str, to: Value| {
        let mut saved = whole.clone();
        saved[key] = to;
        Remark::read(&saved.to_string())
    };
    assert!(with("later", json!("unknown")).is_some());
    for (key, to) in [
        ("path", Value::Null),
        ("position", json!({"kind": "hologram"})),
        ("position", json!({"kind": "added", "newLine": 0})),
        ("position", json!({"kind": "added", "newLine": 1.0e12})),
        ("startPosition", json!("line 4")),
        ("startText", Value::Null),
        ("rows", json!(1)),
        ("rows", json!(u64::MAX)),
        ("commit", json!(7)),
        ("body", Value::Null),
    ] {
        assert_eq!(with(key, to.clone()), None, "{key}: {to}");
    }
    for nothing in ["", "null", "[]", "{", "\"words\""] {
        assert_eq!(Remark::read(nothing), None, "{nothing}");
    }
}

#[test]
fn a_comment_follows_its_lines_through_later_commits() {
    let remark = remark(3, 5);
    let stand = |patch: &str| remark.stand(NEW, Some(Read::patch(NEW, patch).changes()));
    // Until the later commits are loaded, it is for the one it was written on.
    assert_eq!(remark.stand(OLD, None), Stand::At(remark.lines()));
    assert_eq!(remark.stand(NEW, None), Stand::Unread);
    let old = Read::patch(OLD, &entry("a.rs", HUNKS));
    assert_eq!(remark.stand(NEW, Some(old.changes())), Stand::Unread);

    assert_eq!(stand(&entry("a.rs", HUNKS)), Stand::At(remark.lines()));
    // Ten lines came before them.
    let moved = HUNKS.replace("+10,5", "+20,5").replace("+41,2", "+51,2");
    let lines = Lines {
        start: Some(Position::Added(21)),
        end: Position::Context { old: 12, new: 23 },
    };
    assert_eq!(stand(&entry("a.rs", &moved)), Stand::At(lines));
    let sent = remark.payload(lines);
    assert_eq!(sent["position"]["newLine"], 23);
    assert_eq!(sent["startPosition"]["newLine"], 21);

    // One of its lines reads otherwise, or is no longer added.
    assert_eq!(
        stand(&entry("a.rs", &HUNKS.replace("+deux", "+zwei"))),
        Stand::Gone
    );
    let unchanged = "@@ -10,5 +10,5 @@\n one\n deux\n 2\n three\n-four\n+4\n";
    assert_eq!(stand(&entry("a.rs", unchanged)), Stand::Gone);
    assert_eq!(stand(&entry("b.rs", HUNKS)), Stand::Gone);
    assert_eq!(stand(""), Stand::Gone);
    // Which of two that read the same is it?
    let twice = moved + "@@ -90,2 +100,4 @@\n one\n+deux\n+2\n three\n";
    assert_eq!(stand(&entry("a.rs", &twice)), Stand::Gone);
}

#[test]
fn a_comment_waits_for_the_page_that_has_its_file() {
    let remark = remark(3, 3);
    let answer = |next: Value, readable: bool, patch: &str| {
        json!({"patch": patch, "truncated": true, "nextCursor": next,
            "withheldFilesReadable": readable,
            "omittedFileStats": [{"path": "a.rs", "additions": 9, "deletions": 9}]})
    };
    let stand = |answer: Value| remark.stand(NEW, Some(Read::new(NEW, answer).changes()));
    let other = entry("b.rs", HUNKS);
    assert_eq!(stand(answer(json!("2"), true, &other)), Stand::Unread);
    // The host withheld it: it may be read on its own, or not at all.
    let withheld = entry("a.rs", "");
    assert_eq!(stand(answer(Value::Null, true, &withheld)), Stand::Unread);
    assert_eq!(stand(answer(Value::Null, false, &withheld)), Stand::Gone);
}

/// What was read of the diff at `OLD`, then of `now` at `NEW` as far as its answer.
fn moved_on(then: &str, now: Option<&str>) -> Read {
    let mut read = Read::patch(OLD, &entry("a.rs", then));
    let time = Instant::now();
    let order = read.shelf.look(&read.of, Some(NEW), (false, false), time);
    if let Some(now) = now {
        let said = json!({"patch": entry("a.rs", now), "truncated": false, "nextCursor": null});
        let page = Page::read(200, said.to_string().as_bytes(), (ONE, FILES));
        read.shelf.answer(order.unwrap().serial, page, time);
    }
    read
}

/// The lines kept are those of the old commits until the new ones were read: their numbers say
/// nothing of the new commit, whose page is on its way or could not be read.
#[test]
fn a_comment_waits_until_the_lines_of_the_new_commits_were_read() {
    let above = HUNKS.replace(" one\n", " one\n+0\n+1\n");
    let mut read = moved_on(HUNKS, None);
    let remark = read.remark((3, 3), true).unwrap();
    assert_eq!(remark.stand(NEW, Some(read.changes())), Stand::Unread);
    // The next answer is a failure.
    let time = Instant::now();
    let order = read.shelf.look(&read.of, Some(NEW), (false, true), time);
    let failure = crate::pull_requests::Failure::Other("HTTP 502".into());
    read.shelf.answer(order.unwrap().serial, Err(failure), time);
    assert_eq!(remark.stand(NEW, Some(read.changes())), Stand::Unread);
    // They are read at last.
    let read = moved_on(HUNKS, Some(&above));
    let lines = Lines {
        start: None,
        end: Position::Added(13),
    };
    assert_eq!(remark.stand(NEW, Some(read.changes())), Stand::At(lines));
}

/// Where a comment on the rows of `then` stands once the diff reads as `now`.
fn followed(then: &str, rows: (usize, usize), now: &str) -> Stand {
    let remark = Read::patch(OLD, &entry("a.rs", then)).remark(rows, true);
    let read = Read::patch(NEW, &entry("a.rs", now));
    remark.unwrap().stand(NEW, Some(read.changes()))
}

const WANTED: &str = "+fn wanted() {\n+    return;\n+}\n";
const OTHER: &str = "+fn other() {\n+    return;\n+}\n";

fn added(functions: &[&str]) -> String {
    let lines = functions.concat();
    format!("@@ -0,0 +1,{} @@\n{lines}", lines.lines().count())
}

/// The line that has its number now reads the same, and is another function's.
#[test]
fn a_comment_is_not_taken_to_another_line_that_reads_the_same() {
    let one = added(&[WANTED]);
    assert_eq!(
        followed(&one, (1, 1), &added(&[OTHER, WANTED])),
        Stand::Gone
    );
    assert_eq!(
        followed(&one, (1, 1), &added(&[WANTED, OTHER])),
        Stand::Gone
    );
    // It was one of two then: the one that is left may be the other.
    let two = added(&[OTHER, WANTED]);
    assert_eq!(followed(&two, (1, 1), &one), Stand::Gone);
    assert_eq!(followed(&two, (4, 4), &one), Stand::Gone);
    // Its own went, and the only one that reads so is in another function. A brace is under both.
    assert_eq!(followed(&one, (1, 1), &added(&[OTHER])), Stand::Gone);
}

/// What was changed beside its line does not lose it, as long as the other neighbour is there.
#[test]
fn a_comment_follows_its_line_when_what_is_beside_it_changed() {
    let one = "@@ -10,2 +10,4 @@\n x\n+above\n+mine\n+below\n y\n";
    let at = |now: &str| followed(one, (3, 3), now);
    let on = |line| {
        Stand::At(Lines {
            start: None,
            end: Position::Added(line),
        })
    };
    let moved = one.replace("+10,4", "+20,4");
    assert_eq!(at(&moved), on(22));
    assert_eq!(at(&moved.replace("above", "over")), on(22));
    assert_eq!(at(&moved.replace("below", "under")), on(22));
    let both = moved.replace("above", "over").replace("below", "under");
    assert_eq!(at(&both), Stand::Gone);
}

/// Nothing changed around it: it is where it was, however many lines read like it.
#[test]
fn a_comment_stays_on_its_line_when_its_hunk_did_not_change() {
    let two = added(&[OTHER, WANTED]);
    let at = |line| {
        Stand::At(Lines {
            start: None,
            end: Position::Added(line),
        })
    };
    assert_eq!(followed(&two, (1, 1), &two), at(2));
    assert_eq!(followed(&two, (4, 4), &two), at(5));
    let below = format!("{two}@@ -90 +97,2 @@\n x\n+    return;\n");
    assert_eq!(followed(&two, (4, 4), &below), at(5));
    // The same hunk a line lower: what has its number now is the line before its own.
    let alike = "@@ -10 +10,4 @@\n x\n+turn();\n+turn();\n+turn();\n";
    assert_eq!(followed(alike, (3, 3), alike), at(12));
    let lower = alike.replace("-10 +10,4", "-11 +11,4");
    assert_eq!(followed(alike, (3, 3), &lower), Stand::Gone);
}

/// The forge takes no range over two hunks, though their lines follow each other.
#[test]
fn a_range_is_looked_for_within_one_hunk() {
    let one = "@@ -10,2 +10,4 @@\n x\n+a\n+b\n y\n";
    let two = "@@ -20 +20,2 @@\n x\n+a\n@@ -21 +22,2 @@\n+b\n y\n";
    let moved = one.replace("-10,2 +10,4", "-20,2 +20,4");
    let lines = Lines {
        start: Some(Position::Added(21)),
        end: Position::Added(22),
    };
    assert_eq!(followed(one, (2, 3), &moved), Stand::At(lines));
    assert_eq!(followed(one, (2, 3), two), Stand::Gone);
}

/// The lines between its first and its last are its own too.
#[test]
fn a_range_whose_middle_changed_is_not_followed() {
    let one = "@@ -10,2 +10,5 @@\n x\n+a\n+b\n+c\n y\n";
    let other = "@@ -20,2 +20,5 @@\n x\n+a\n+B\n+c\n y\n";
    assert_eq!(followed(one, (2, 4), other), Stand::Gone);
}

/// The reader is told why a comment has no place, for they know what to do about it.
#[test]
fn a_comment_without_a_place_says_why() {
    let one = Read::patch(OLD, &entry("a.rs", &added(&[WANTED])));
    let remark = one.remark((1, 1), true).unwrap();
    let loss = |answer: Value| remark.loss(NEW, Some(Read::new(NEW, answer).changes()));
    let of = |patch: String| json!({"patch": patch, "truncated": false, "nextCursor": null});
    assert_eq!(loss(of(entry("a.rs", &added(&[WANTED])))), None);
    assert_eq!(remark.loss(NEW, None), None, "it is not known yet");
    assert_eq!(remark.loss(OLD, None), None);
    let twice = entry("a.rs", &added(&[OTHER, WANTED]));
    assert_eq!(loss(of(twice)), Some(Loss::Doubt));
    let none = entry("a.rs", "@@ -1 +1 @@\n-a\n+b\n");
    assert_eq!(loss(of(none)), Some(Loss::Gone));
    assert_eq!(loss(of(entry("b.rs", HUNKS))), Some(Loss::Gone));
    // Its file is withheld, or past what is read here.
    let mut withheld = of(entry("a.rs", ""));
    withheld["omittedFileStats"] = json!([{"path": "a.rs", "additions": 9}]);
    assert_eq!(loss(withheld), Some(Loss::Beyond));
    let mut empty = of(String::new());
    empty["nextCursor"] = json!("2");
    assert_eq!(loss(empty), Some(Loss::Beyond));
}

/// A comment kept without what tells its place again stands on its own commit, and nowhere else.
#[test]
fn a_comment_kept_without_its_hunk_is_not_followed() {
    let two = added(&[OTHER, WANTED]);
    let read = Read::patch(OLD, &entry("a.rs", &two));
    let mut saved = read.remark((1, 1), true).unwrap().to_json();
    assert!(saved["hunk"].is_u64() && saved["around"].is_null());
    saved["hunk"] = Value::Null;
    let remark = Remark::read(&saved.to_string()).unwrap();
    assert_eq!(remark.stand(OLD, None), Stand::At(remark.lines()));
    let read = Read::patch(NEW, &entry("a.rs", &two));
    assert_eq!(remark.stand(NEW, Some(read.changes())), Stand::Gone);
}

/// What a comment would be on is told as the reader chooses its lines.
#[test]
fn the_lines_of_a_comment_are_known_before_it_is_written() {
    let read = Read::patch(OLD, &entry("a.rs", HUNKS));
    let file = &read.changes().files[0];
    for (rows, ranges) in [
        ((3, 5), true),
        ((3, 5), false),
        ((3, 10), true),
        ((2, 2), true),
    ] {
        let remark = read.remark(rows, ranges).unwrap();
        assert_eq!(lines_of(file, rows, ranges), Some(remark.lines()));
    }
    assert_eq!(lines_of(file, (7, 7), true), None);
}
