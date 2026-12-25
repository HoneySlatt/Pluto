use super::*;
use crate::diff::{LineKind, Row};

fn of() -> Of {
    Of {
        reference: Reference::new("p1", Some("github.com"), "acme/app", 42),
        commit: None,
    }
}

fn entry(path: &str, body: &str) -> String {
    let head = format!(
        "diff --git a/{path} b/{path}\nindex 1..2f{} 100644\n",
        path.len()
    );
    format!("{head}--- a/{path}\n+++ b/{path}\n{body}")
}

fn answer(patch: &str) -> Value {
    json!({ "patch": patch, "truncated": false, "nextCursor": null })
}

fn page(answer: &Value) -> Result<Page, Failure> {
    Page::read(200, answer.to_string().as_bytes(), (ONE, FILES))
}

const HUNK: &str = "@@ -1 +1,2 @@\n-a\n+b\n+c\n";

fn paths(changes: &Changes) -> Vec<&str> {
    changes.files.iter().map(|file| file.path()).collect()
}

#[test]
fn a_page_is_read_with_what_the_host_withheld() {
    let mut said = answer(&format!(
        "{}{}diff --git a/logo.png b/logo.png\nBinary files a/logo.png and b/logo.png differ\n\
         diff --git a/old name b/new name\nsimilarity index 100%\nrename from old name\n\
         rename to new name\n",
        entry("src/a.rs", HUNK),
        entry("tests/huge.rs", ""),
    ));
    said["truncated"] = json!(true);
    said["nextCursor"] = json!("2");
    said["withheldFilesReadable"] = json!(true);
    said["omittedFileStats"] = json!([
        {"path": "tests/huge.rs", "additions": 90_000, "deletions": 1.0},
        // It came after all, and one that makes no sense.
        {"path": "src/a.rs", "additions": 9, "deletions": 9},
        {"path": 7},
        null,
    ]);
    said["later"] = json!("unknown");
    let page = page(&said).expect("a page");
    let told: Vec<_> = page
        .files
        .iter()
        .map(|file| {
            let counts = (file.additions, file.deletions);
            (file.path(), counts, file.withheld, file.for_tests)
        })
        .collect();
    let expected = [
        ("src/a.rs", (2, 1), false, false),
        ("tests/huge.rs", (90_000, 1), true, true),
        ("logo.png", (0, 0), false, false),
        ("new name", (0, 0), false, false),
    ];
    assert_eq!(told, expected);
    assert_eq!(page.files[0].revision.as_deref(), Some("2f8"));
    assert_eq!(page.files[2].revision, None);
    assert!(page.files[2].whole.file.binary);
    assert!(page.truncated && page.readable && !page.cut && page.raw.is_empty());
    assert_eq!(page.next.as_deref(), Some("2"));
}

/// CRLF, no newline at the end, a path with spaces, one with `..`, one of 4,000 characters.
#[test]
fn a_page_holds_what_strangers_name_their_files() {
    let long = "d/".repeat(1_999) + "ab";
    let body = "@@ -1 +1 @@\n-a\r\n+b\r\n\\ No newline at end of file\n";
    let patch = [
        entry("my file.txt", body),
        entry("../../etc/passwd", body),
        entry(&long, body),
        entry("", body),
        entry("x\u{202e}gnp.exe", body),
    ];
    let page = page(&answer(&patch.concat())).expect("a page");
    let paths: Vec<&str> = page.files.iter().map(ChangedFile::path).collect();
    let expected = [
        "my file.txt",
        "../../etc/passwd",
        &long,
        "",
        "x\u{202e}gnp.exe",
    ];
    assert_eq!(paths, expected);
    let lines: Vec<_> = page.files[0].whole.file.hunks[0].lines().collect();
    assert_eq!((lines.len(), &*lines[1].text), (2, "b"));
    // What a line shows of them is one line, and hides nothing.
    assert!(page.files[2].name.chars().count() < 2_000);
    assert!(!page.files[4].name.contains('\u{202e}'));
}

#[test]
fn a_page_shows_its_changes_without_those_of_whitespace() {
    let body = "@@ -1,2 +1,2 @@\n-a\n-b\n+  a\n+c\n";
    let page = page(&answer(&entry("a.rs", body))).expect("a page");
    let file = &page.files[0];
    let row = |whitespace: bool| match file
        .shown(whitespace)
        .rows(false)
        .row(&file.shown(whitespace).file, 0)
    {
        Some(Row::Lines([Some(line), _])) => line.kind,
        row => panic!("{row:?}"),
    };
    assert_eq!(row(true), LineKind::Deletion);
    assert_eq!(row(false), LineKind::Context);
    assert_eq!((file.additions, file.deletions), (2, 2));
}

#[test]
fn an_answer_that_is_no_page_says_why() {
    let read = |status: u16, body: &str| Page::read(status, body.as_bytes(), (ONE, FILES));
    let error = |status, body: Value| read(status, &body.to_string()).unwrap_err();
    // A server that has no such address.
    assert_eq!(read(404, "").unwrap_err(), Failure::OldServer);
    assert_eq!(
        read(200, "<!doctype html>").unwrap_err(),
        Failure::OldServer
    );
    assert_eq!(read(200, "").unwrap_err(), Failure::OldServer);
    let unread = Failure::Other("The server's answer could not be read.".into());
    assert_eq!(error(200, json!({"patch": 7})), unread);
    let refused = json!({"_tag": "EnvironmentAuthorizationError", "message": "no"});
    let not_allowed = Failure::Other("This connection may not read it.".into());
    assert_eq!(error(403, refused), not_allowed);
    let gone = json!({"_tag": "PullRequestOperationError", "operation": "diff",
        "detail": "This commit is not part of the change request.", "reason": "not-found"});
    assert_eq!(error(503, gone), Failure::NotFound);
    let tool = json!({"_tag": "PullRequestUnavailableError", "reason": "cli-missing",
        "requirement": "Install gh."});
    assert!(matches!(error(503, tool), Failure::NotSetUp(said) if said.contains("Install gh.")));
    let limit = json!({"_tag": "PullRequestOperationError", "operation": "diff",
        "detail": "API rate limit exceeded"});
    assert_eq!(
        error(503, limit),
        Failure::Other("API rate limit exceeded".into())
    );
    assert_eq!(
        read(502, "bad gateway").unwrap_err(),
        Failure::Other("The server answered 502.".into())
    );
}

#[test]
fn a_patch_that_is_not_understood_is_kept_by_its_lines() {
    let read = page(&answer("Index: a.rs\n=====\n+x\n")).expect("a page");
    assert_eq!(read.raw, ["Index: a.rs", "=====", "+x"]);
    let empty = page(&answer("\n")).expect("a page");
    assert!(empty.raw.is_empty() && empty.files.is_empty());
}

#[test]
fn a_page_takes_no_more_than_there_is_room_for() {
    let huge = entry(
        "huge.rs",
        &format!("@@ -0,0 +1,900 @@\n{}", "+\n".repeat(900)),
    );
    let small = entry("small.rs", HUNK);
    let patch = format!("From 1\n\n{small}{huge}{small}");
    let read = |room| Page::read(200, answer(&patch).to_string().as_bytes(), room).expect("a page");
    let page = read((50_000, 10));
    let told: Vec<_> = page
        .files
        .iter()
        .map(|file| (file.path(), file.too_large, file.withheld, file.additions))
        .collect();
    let expected = [
        ("small.rs", false, false, 2),
        ("huge.rs", true, true, 900),
        ("small.rs", false, false, 2),
    ];
    assert_eq!(told, expected);
    assert!(!page.cut);
    assert!(page.weight() < 50_000);
    let page = read((200_000, 2));
    assert_eq!((page.files.len(), page.cut), (2, true));
    // Empty lines: 32 MB of them would be sixteen million.
    assert!(!page.files[1].too_large);
    assert!(page.weight() >= 900 * LINE);
    let none = read((0, 10));
    assert_eq!((none.files.len(), none.cut), (0, true));
}

/// A file may be one line: what no page shows of it is not kept.
#[test]
fn a_line_is_kept_as_far_as_it_shows() {
    let hunk = format!("@@ -0,0 +1 @@\n+{}\n", "x".repeat(1_000_000));
    let read = page(&answer(&entry("one.rs", &hunk))).expect("a page");
    let whole = read.files[0].whole.file.hunks[0]
        .lines()
        .next()
        .map(|line| line.text.len());
    assert!(
        whole.is_some_and(|length| (LONGEST..LONGEST + 100).contains(&length)),
        "{whole:?}"
    );
    assert!(read.weight() < 10_000);
    let raw = page(&answer(&"é".repeat(LONGEST + 1))).expect("a page").raw;
    assert_eq!(raw[0].chars().count(), LONGEST);
}

fn opened(shelf: &mut Shelf, now: Instant) -> Order {
    let order = shelf.look(&of(), Some("aaa"), (true, false), now);
    order.expect("the first page")
}

#[test]
fn each_order_says_what_is_asked_and_no_more() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let place = json!({
        "projectId": "p1", "host": "github.com", "repository": "acme/app", "number": 42,
    });
    assert_eq!(order.payload, place);
    // It is asked once, and what is not there yet is not asked for.
    assert_eq!(shelf.look(&of(), Some("aaa"), (false, false), now), None);
    assert_eq!(shelf.more(&of()), None);
    assert_eq!(shelf.alone(&of(), "big.rs"), None);

    let mut said = answer(&entry("big.rs", ""));
    said["nextCursor"] = json!(" p2 ");
    said["withheldFilesReadable"] = json!(true);
    said["omittedFileStats"] = json!([{"path": "big.rs", "additions": 1, "deletions": 0}]);
    assert!(shelf.answer(order.serial, page(&said), now));
    let next = shelf.more(&of()).expect("another page");
    let mut expected = place.clone();
    expected["cursor"] = json!("p2");
    assert_eq!(next.payload, expected);
    assert_eq!(shelf.more(&of()), None);
    let alone = shelf.alone(&of(), "big.rs").expect("the file on its own");
    let mut expected = place.clone();
    expected["path"] = json!("big.rs");
    assert_eq!((alone.payload, alone.room.1), (expected, 1));
    assert_eq!(shelf.alone(&of(), "big.rs"), None);

    let commit = Of {
        commit: Some("bbb".into()),
        ..of()
    };
    let order = shelf.look(&commit, Some("aaa"), (true, false), now);
    let mut expected = place;
    expected["commit"] = json!("bbb");
    assert_eq!(order.expect("a page").payload, expected);
}

#[test]
fn pages_follow_each_other_until_the_last() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let mut first = answer(&entry("a.rs", HUNK));
    first["nextCursor"] = json!("2");
    shelf.answer(order.serial, page(&first), now);
    let order = shelf.more(&of()).expect("the second page");
    // It has the room that the first one left.
    let first = shelf.get(&of()).expect("the first page").weight();
    assert_eq!(order.room, (ONE - first, FILES - 1));
    assert!(shelf.get(&of()).is_some_and(Changes::loading_more));
    let mut second = answer(&format!("{}{}", entry("b.rs", HUNK), entry("a.rs", HUNK)));
    second["truncated"] = json!(true);
    // A server that goes round in circles is not followed.
    second["nextCursor"] = json!("2");
    shelf.answer(order.serial, page(&second), now);
    let changes = shelf.get(&of()).expect("the changes");
    assert_eq!(paths(changes), ["a.rs", "b.rs", "a.rs"]);
    // Each has a name of its own on the page.
    let keys: Vec<&str> = changes.files.iter().map(|file| &*file.key).collect();
    assert_eq!(keys, ["a.rs", "b.rs", "a.rs\u{0}2"]);
    assert!(changes.truncated() && !changes.more());
    assert_eq!(shelf.more(&of()), None);
}

/// The connection was lost between two pages: what was read stays, and the rest is asked for by
/// whoever wants it.
#[test]
fn a_page_that_could_not_be_read_leaves_the_others() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let mut first = answer(&entry("a.rs", HUNK));
    first["nextCursor"] = json!("2");
    shelf.answer(order.serial, page(&first), now);
    let order = shelf.more(&of()).expect("the second page");
    let failure = Failure::Other("The server could not be reached.".into());
    shelf.answer(order.serial, Err(failure.clone()), now);
    let changes = shelf.get(&of()).expect("the changes");
    assert_eq!(changes.more_failed, Some(failure));
    assert_eq!(paths(changes), ["a.rs"]);
    assert!(changes.failure.is_none() && !changes.loading());
    let again = shelf.more(&of()).expect("asked again");
    assert!(
        shelf
            .get(&of())
            .is_some_and(|changes| changes.more_failed.is_none())
    );
    shelf.answer(again.serial, page(&answer(&entry("b.rs", HUNK))), now);
    assert_eq!(paths(shelf.get(&of()).expect("both")), ["a.rs", "b.rs"]);
}

#[test]
fn the_first_page_is_read_again_when_it_is_old_or_the_reader_went_on() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let mut first = answer(&entry("a.rs", HUNK));
    first["nextCursor"] = json!("2");
    shelf.answer(order.serial, page(&first), now);
    let order = shelf.more(&of()).expect("the second page");
    shelf.answer(order.serial, page(&answer(&entry("b.rs", HUNK))), now);
    let version = shelf.get(&of()).expect("both").version;

    // While it shows, and for whoever comes back at once, nothing is asked.
    let later = now + OLD;
    assert_eq!(shelf.look(&of(), Some("aaa"), (false, false), later), None);
    let soon = now + OLD / 2;
    assert_eq!(shelf.look(&of(), Some("aaa"), (true, false), soon), None);
    // The same page again leaves everything as it was.
    let order = shelf.look(&of(), Some("aaa"), (true, false), later);
    let order = order.expect("an old page");
    shelf.answer(order.serial, page(&first), later);
    let changes = shelf.get(&of()).expect("both");
    assert_eq!(
        (paths(changes), changes.version),
        (vec!["a.rs", "b.rs"], version)
    );

    // Another one takes the place of all of them.
    let order = shelf.look(&of(), Some("bbb"), (false, false), later);
    let order = order.expect("other commits");
    assert_eq!(shelf.get(&of()).and_then(Changes::head), Some("bbb"));
    // The commits may have changed what follows a first page that they left alone.
    shelf.answer(order.serial, page(&first), later);
    let changes = shelf.get(&of()).expect("the first one");
    assert_eq!((paths(changes), changes.more()), (vec!["a.rs"], true));
    let order = shelf.look(&of(), Some("ccc"), (false, false), later);
    let order = order.expect("other commits");
    shelf.answer(order.serial, page(&answer(&entry("c.rs", HUNK))), later);
    let changes = shelf.get(&of()).expect("the new ones");
    assert_eq!(paths(changes), ["c.rs"]);
    assert_ne!(changes.version, version);
    let again = shelf.look(&of(), Some("ccc"), (false, true), later);
    assert!(again.is_some(), "the reader asked for it");
}

/// Whoever goes from one to the next faster than they come does not have them all on their way.
#[test]
fn what_is_waited_for_is_bounded() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let serials: Vec<u64> = (0..KEPT as u64 + 3)
        .map(|number| {
            let of = Of {
                reference: Reference::new("p1", Some("github.com"), "acme/app", number),
                commit: None,
            };
            let order = shelf.look(&of, None, (true, false), now);
            order.expect("a page").serial
        })
        .collect();
    let awaited = serials.iter().filter(|serial| shelf.awaits(**serial));
    assert_eq!(awaited.count(), KEPT);
    assert!(!shelf.awaits(serials[2]) && shelf.awaits(serials[3]));
}

/// A failure is not asked about again and again: by whoever presses, or comes back.
#[test]
fn a_first_page_that_failed_is_asked_for_by_the_reader() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    shelf.answer(order.serial, Err(Failure::NotFound), now);
    assert_eq!(shelf.look(&of(), Some("aaa"), (false, false), now), None);
    assert!(shelf.look(&of(), Some("aaa"), (true, false), now).is_some());
    let order = shelf.look(&of(), Some("aaa"), (false, true), now);
    assert!(order.is_some());
    let changes = shelf.get(&of()).expect("asked for");
    assert!(changes.failure.is_none() && !changes.read());
}

#[test]
fn an_answer_that_nobody_waits_for_changes_nothing() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let late = opened(&mut shelf, now);
    // The reader went on to other commits meanwhile.
    let order = shelf.look(&of(), Some("bbb"), (false, false), now);
    let order = order.expect("other commits");
    let old = page(&answer(&entry("old.rs", HUNK)));
    assert!(!shelf.answer(late.serial, old, now));
    shelf.answer(order.serial, page(&answer(&entry("new.rs", HUNK))), now);
    assert_eq!(paths(shelf.get(&of()).expect("read")), ["new.rs"]);
    // Another server's.
    let order = shelf.look(&of(), Some("ccc"), (false, false), now);
    shelf.forget();
    let old = page(&answer(&entry("old.rs", HUNK)));
    assert!(!shelf.answer(order.expect("asked").serial, old, now));
    assert!(shelf.get(&of()).is_none());
}

#[test]
fn a_withheld_file_is_read_on_its_own() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let patch = ["a", "b", "c", "d"].map(|path| entry(path, "")).concat();
    let mut said = answer(&patch);
    said["withheldFilesReadable"] = json!(true);
    let stats = ["a", "b", "c", "d"].map(|path| json!({"path": path, "additions": 5}));
    said["omittedFileStats"] = json!(stats);
    shelf.answer(order.serial, page(&said), now);
    let mut ask = |path: &str| shelf.alone(&of(), path).expect(path).serial;
    let [a, b, c, d] = ["a", "b", "c", "d"].map(&mut ask);
    let version = shelf.get(&of()).expect("read").version;
    shelf.answer(b, page(&answer("")), now);
    shelf.answer(c, Err(Failure::NotFound), now);
    shelf.answer(a, page(&answer(&entry("a", HUNK))), now);
    // The answer for another file is none for this one.
    shelf.answer(d, page(&answer(&entry("a", HUNK))), now);
    let changes = shelf.get(&of()).expect("read");
    assert!(matches!(changes.alone("a"), Some(Alone::Read(_))));
    assert!(matches!(changes.alone("b"), Some(Alone::Empty)));
    assert!(matches!(
        changes.alone("c"),
        Some(Alone::Failed(Failure::NotFound))
    ));
    assert!(matches!(changes.alone("d"), Some(Alone::Empty)));
    assert_eq!(
        changes.in_full(&changes.files[0]).whole.rows(false).count,
        3
    );
    assert_eq!(
        changes.in_full(&changes.files[2]).whole.rows(false).count,
        0
    );
    assert_ne!(changes.version, version);
    assert!(
        shelf.alone(&of(), "c").is_some(),
        "a failure may be retried"
    );
}

fn filled_page(bytes: usize) -> Result<Page, Failure> {
    let line = format!("+{}\n", "x".repeat(1_000));
    let lines = bytes / (1_000 + LINE);
    let hunk = format!("@@ -0,0 +1,{lines} @@\n{}", line.repeat(lines));
    page(&answer(&entry("big.rs", &hunk)))
}

/// Past what one may take no more is asked for; past what all may take, the ones seen the longest
/// ago go.
#[test]
fn what_is_kept_is_bounded() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let numbered = |number| Of {
        reference: Reference::new("p1", Some("github.com"), "acme/app", number),
        commit: None,
    };
    for number in 1..=4 {
        let of = numbered(number);
        let order = shelf.look(&of, None, (true, false), now).expect("a page");
        shelf.answer(order.serial, filled_page(40 << 20), now);
        assert!(shelf.weight() <= ALL, "{} bytes", shelf.weight());
    }
    let kept: Vec<bool> = (1..=4)
        .map(|number| shelf.get(&numbered(number)).is_some())
        .collect();
    assert_eq!(kept, [false, false, true, true]);

    let of = numbered(9);
    let order = shelf.look(&of, None, (true, false), now).expect("a page");
    let mut patch = String::new();
    for file in 0..FILES + 10 {
        patch += &entry(&format!("{file}.rs"), "");
    }
    let mut said = answer(&patch);
    said["nextCursor"] = json!("2");
    shelf.answer(order.serial, page(&said), now);
    let changes = shelf.get(&of).expect("read");
    assert_eq!((changes.files.len(), changes.full), (FILES, true));
    assert!(!changes.more());
    assert_eq!(shelf.more(&of), None);
}

/// Its reader went on to other commits: what is kept is of the last ones until their page came, and
/// for good when it does not. Nothing is asked with what the old page said.
#[test]
fn what_follows_an_old_page_is_not_asked_for_the_new_commits() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let mut said = answer(&format!("{}{}", entry("a.rs", HUNK), entry("big.rs", "")));
    said["nextCursor"] = json!("2");
    said["withheldFilesReadable"] = json!(true);
    said["omittedFileStats"] = json!([{"path": "big.rs", "additions": 1}]);
    shelf.answer(order.serial, page(&said), now);
    let changes = shelf.get(&of()).expect("the first page");
    assert!(changes.more() && changes.readable);

    let order = shelf.look(&of(), Some("bbb"), (false, false), now);
    let order = order.expect("other commits");
    assert!(shelf.get(&of()).is_some_and(|changes| !changes.more()));
    assert_eq!(shelf.alone(&of(), "big.rs"), None, "on its way");
    let failure = Failure::Other("The server answered 502.".into());
    shelf.answer(order.serial, Err(failure.clone()), now);
    let changes = shelf.get(&of()).expect("the old page");
    assert_eq!(paths(changes), ["a.rs", "big.rs"]);
    assert_eq!(changes.failure, Some(failure));
    assert!(!changes.more());
    assert_eq!(shelf.more(&of()), None, "it could not be read");
    assert_eq!(shelf.alone(&of(), "big.rs"), None, "it could not be read");
    // Whoever comes back to it asks at once, though the old page was read a moment ago.
    assert_eq!(shelf.look(&of(), Some("bbb"), (false, false), now), None);
    let order = shelf.look(&of(), Some("bbb"), (true, false), now);
    shelf.answer(order.expect("asked again").serial, page(&said), now);
    assert!(shelf.get(&of()).is_some_and(Changes::more));
    assert!(shelf.alone(&of(), "big.rs").is_some());
}

/// What was asked of the old commits is of no use once the reader went on.
#[test]
fn a_file_asked_for_before_other_commits_is_not_waited_for() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    shelf.answer(order.serial, page(&withheld(&["big.rs"])), now);
    let alone = shelf.alone(&of(), "big.rs").expect("asked for");
    assert!(shelf.awaits(alone.serial));
    shelf.look(&of(), Some("bbb"), (false, false), now);
    assert!(!shelf.awaits(alone.serial));
    let changes = shelf.get(&of()).expect("the old page");
    assert!(changes.alone("big.rs").is_none());
}

/// Where a comment stands is worked out again when the version changes: the page may be the same
/// for other commits, but where the comments of the last ones stand is not.
#[test]
fn the_same_page_for_other_commits_is_another_version() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let said = answer(&entry("a.rs", HUNK));
    shelf.answer(order.serial, page(&said), now);
    let version = |shelf: &Shelf| shelf.get(&of()).expect("read").version;
    let first = version(&shelf);
    let order = shelf.look(&of(), Some("bbb"), (false, false), now);
    shelf.answer(order.expect("other commits").serial, page(&said), now);
    let second = version(&shelf);
    assert_ne!(first, second);
    // For the same commits it is the same.
    let order = shelf.look(&of(), Some("bbb"), (false, true), now);
    shelf.answer(order.expect("asked again").serial, page(&said), now);
    assert_eq!(version(&shelf), second);
}

/// The host leads from page to page, and nothing comes.
#[test]
fn a_page_that_brings_nothing_ends_them() {
    let now = Instant::now();
    for before in ["", &entry("a.rs", HUNK)] {
        let mut shelf = Shelf::default();
        let order = opened(&mut shelf, now);
        let mut said = answer(before);
        said["nextCursor"] = json!("1");
        shelf.answer(order.serial, page(&said), now);
        let mut asked = 0;
        while let Some(order) = shelf.more(&of()) {
            asked += 1;
            let mut said = answer("");
            said["nextCursor"] = json!((asked + 1).to_string());
            shelf.answer(order.serial, page(&said), now);
            assert!(asked < 3, "it is asked without end");
        }
        assert_eq!(asked, usize::from(!before.is_empty()));
        assert!(shelf.get(&of()).is_some_and(|changes| !changes.more()));
    }
}

/// One small file a page, as slow as a host can give them.
#[test]
fn the_pages_of_a_diff_are_bounded() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let mut order = Some(opened(&mut shelf, now));
    let mut asked = 0;
    while let Some(next) = order {
        asked += 1;
        assert!(asked < 1_000, "it is asked without end");
        let mut said = answer(&entry(&format!("{asked}.rs"), HUNK));
        said["nextCursor"] = json!(asked.to_string());
        shelf.answer(next.serial, page(&said), now);
        order = shelf.more(&of());
    }
    let changes = shelf.get(&of()).expect("read");
    assert_eq!(changes.files.len(), asked);
    assert!(changes.full, "the page says that there is more");
}

/// Lines that change one by one take more than their text: a page is cut by what it takes.
#[test]
fn a_file_of_many_small_changes_takes_no_more_than_the_room() {
    let changes = "+a\n b\n".repeat(20_000);
    let patch = entry("a.rs", &format!("@@ -1 +1 @@\n{changes}"));
    let read = |room| Page::read(200, answer(&patch).to_string().as_bytes(), room).expect("a page");
    let whole = read((ONE, 10));
    assert!(!whole.files[0].too_large);
    let hunk = &whole.files[0].whole.file.hunks[0];
    let lines = hunk.lines().map(|line| size_of_val(line) + line.text.len());
    let made_of = size_of_val(&hunk.blocks[..]) + lines.sum::<usize>();
    assert!(whole.weight() >= made_of, "it is made of {made_of} bytes");
    let room = whole.weight() / 2;
    let cut = fitting(&patch, room, 10);
    assert!(cut.patch.len() < 100, "no line of it is taken apart");
    let page = read((room, 10));
    assert!(page.files[0].too_large, "it says so");
    assert_eq!(page.files[0].additions, 20_000);
    assert!(page.weight() <= room, "{} bytes for {room}", page.weight());
    // At any room: what is counted before the patch is taken apart and after it agree.
    for room in (0..60).map(|at| at * whole.weight() / 50) {
        assert!(read((room, 10)).weight() <= room, "{room}");
    }
    // Lines that are paired otherwise than they came make more changes of one.
    let uneven = "-x\n+y\n+x\n c\n".repeat(5_000);
    let patch = entry("a.rs", &format!("@@ -1 +1 @@\n{uneven}"));
    let read = |room| Page::read(200, answer(&patch).to_string().as_bytes(), room).expect("a page");
    let whole = read((ONE, 10)).weight();
    for room in (0..60).map(|at| at * whole / 50) {
        assert!(read((room, 10)).weight() <= room, "{room}");
    }
}

/// Its lines are cut to 2,000 characters, which are up to 8,000 bytes.
#[test]
fn a_patch_that_is_not_understood_takes_no_more_than_the_room() {
    let said = answer(&format!("{}\n", "é".repeat(LONGEST)).repeat(100));
    let read = |room| Page::read(200, said.to_string().as_bytes(), (room, 10)).expect("a page");
    assert_eq!(read(ONE).raw.len(), 100);
    let page = read(50_000);
    let bytes: usize = page.raw.iter().map(String::len).sum();
    assert!(bytes <= 50_000, "{bytes}");
    assert!(page.cut && !page.raw.is_empty());
    // It is counted among what is kept.
    let (mut shelf, now) = (Shelf::default(), Instant::now());
    let order = shelf.look(&of(), None, (true, false), now).unwrap();
    shelf.answer(order.serial, Ok(page), now);
    assert!(shelf.weight() >= bytes, "{}", shelf.weight());
}

/// A page whose files the host withheld, and reads on their own.
fn withheld(paths: &[&str]) -> Value {
    let patch: String = paths.iter().map(|path| entry(path, "")).collect();
    let mut said = answer(&patch);
    said["withheldFilesReadable"] = json!(true);
    let stats = paths
        .iter()
        .map(|path| json!({"path": path, "additions": 5}));
    said["omittedFileStats"] = stats.collect();
    said
}

/// Lines without a word, which take the most for their text.
fn heavy(path: &str, share: usize) -> Value {
    let lines = "+\n".repeat(ONE / share / LINE);
    answer(&entry(path, &format!("@@ -0,0 +1 @@\n{lines}")))
}

/// Asked for before the first of them came, each has the room that the others leave.
#[test]
fn files_on_their_way_share_the_room() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let names = ["a", "b", "c", "d"];
    shelf.answer(order.serial, page(&withheld(&names)), now);
    let orders: Vec<Order> = names
        .iter()
        .map(|name| shelf.alone(&of(), name).expect("asked for"))
        .collect();
    for (order, name) in orders.iter().zip(names) {
        let body = heavy(name, 3).to_string();
        let page = Page::read(200, body.as_bytes(), order.room);
        shelf.answer(order.serial, page, now);
        assert!(shelf.weight() <= ONE, "{} bytes", shelf.weight());
    }
    let changes = shelf.get(&of()).expect("read");
    assert!(matches!(changes.alone("a"), Some(Alone::Read(_))));
    assert!(matches!(changes.alone("d"), Some(Alone::TooLarge)));
}

/// The next page was asked for before the file came that took the room for it.
#[test]
fn a_page_that_comes_late_has_the_room_that_is_left() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let mut said = withheld(&["a"]);
    said["nextCursor"] = json!("2");
    shelf.answer(order.serial, page(&said), now);
    let next = shelf.more(&of()).expect("the next page");
    let alone = shelf.alone(&of(), "a").expect("asked for");
    let read = |said: Value, room| Page::read(200, said.to_string().as_bytes(), room);
    shelf.answer(alone.serial, read(heavy("a", 2), alone.room), now);
    shelf.answer(next.serial, read(heavy("b", 2), next.room), now);
    assert!(shelf.weight() <= ONE, "{} bytes", shelf.weight());
    let changes = shelf.get(&of()).expect("read");
    // It is told, with what it changes.
    assert_eq!(paths(changes), ["a", "b"]);
    assert!(changes.files[1].too_large);
    assert_eq!(changes.files[1].additions as usize, ONE / 2 / LINE);
}

#[test]
fn a_file_on_its_own_has_the_room_that_is_left() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let mut said = withheld(&["big.rs"]);
    let patch = said["patch"].as_str().expect("a patch").to_owned() + &entry("a.rs", HUNK);
    said["patch"] = json!(patch);
    shelf.answer(order.serial, page(&said), now);
    let kept = shelf.weight();
    assert!(kept > 0);
    let alone = shelf.alone(&of(), "big.rs").expect("asked for");
    assert_eq!(alone.room, (ONE - kept, 1));
}

/// What was cut off a page is not followed by the next one, and the page says that there is more.
#[test]
fn a_page_that_was_cut_is_the_last() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let mut said = answer(&format!("{}{}", entry("a.rs", HUNK), entry("b.rs", HUNK)));
    said["nextCursor"] = json!("2");
    let page = Page::read(200, said.to_string().as_bytes(), (ONE, 1));
    shelf.answer(order.serial, page, now);
    let changes = shelf.get(&of()).expect("read");
    assert_eq!(paths(changes), ["a.rs"]);
    assert!(changes.full && !changes.more());
    assert_eq!(shelf.more(&of()), None);
}

/// Bytes that are no text are not the page of an older server.
#[test]
fn an_answer_that_is_no_text_could_not_be_read() {
    let mut said = answer(&entry("a.rs", HUNK)).to_string().into_bytes();
    said.push(0xFF);
    let unread = Failure::Other("The server's answer could not be read.".into());
    let read = |status| Page::read(status, &said, (ONE, FILES)).unwrap_err();
    assert_eq!(read(200), unread);
    assert_eq!(read(404), Failure::OldServer);
}

/// Each is a request and a processor's work: the others wait, the first asked for first.
#[test]
fn a_few_files_are_read_on_their_own_at_once() {
    let now = Instant::now();
    let mut shelf = Shelf::default();
    let order = opened(&mut shelf, now);
    let names: Vec<String> = (0..10).map(|at| format!("{at}.rs")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    shelf.answer(order.serial, page(&withheld(&names)), now);
    let mut left: std::collections::VecDeque<Order> = names
        .iter()
        .filter_map(|name| shelf.alone(&of(), name))
        .collect();
    assert_eq!(left.len(), ALONE);
    assert_eq!(shelf.next_alone(), None);
    assert_eq!(shelf.alone(&of(), "9.rs"), None, "it is asked for once");
    let mut asked = Vec::new();
    while let Some(order) = left.pop_front() {
        let path = order.payload["path"].as_str().expect("a path").to_owned();
        let read = page(&answer(&entry(&path, HUNK)));
        assert!(shelf.answer(order.serial, read, now));
        asked.push(path);
        left.extend(shelf.next_alone());
        assert!(left.len() <= ALONE);
    }
    assert_eq!(asked, names);
    let changes = shelf.get(&of()).expect("read");
    let read = |name: &&str| matches!(changes.alone(name), Some(Alone::Read(_)));
    assert!(names.iter().all(read));
}

/// A page that nobody waits for is not read to its end.
#[test]
fn a_page_is_given_up_with_its_reader() {
    let said = answer(&entry("a.rs", HUNK)).to_string();
    let read = |given_up: &dyn Fn() -> bool| {
        Page::read_within(
            200,
            said.as_bytes(),
            (ONE, FILES),
            &mut Effort::until(given_up),
        )
        .is_ok()
    };
    assert!(read(&|| false));
    assert!(!read(&|| true));
    // Whenever that is.
    for after in 0..3 {
        let asked = std::cell::Cell::new(0);
        let given_up = || {
            asked.set(asked.get() + 1);
            asked.get() > after
        };
        assert!(!read(&given_up), "{after}");
    }
}
