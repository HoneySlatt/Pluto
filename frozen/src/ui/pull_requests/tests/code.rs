//! The Code tab against a server that gives diffs over HTTP (`diffs`).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{Key, Rect, Vec2};
use egui_kittest::kittest::Queryable;
use pluto_core::http::Cancel;
use pluto_core::pull_requests::changes::{Changes, Of, Order};

use super::diffs::*;
use super::fake::*;
use super::*;
use crate::ui::pull_requests::fetching::read_answer;

const SIZE: Vec2 = Vec2::new(1440.0, 900.0);

fn forge() -> Forge {
    Forge::acting(Kind::GitHub, SIZE)
}

fn of(number: u64) -> Of {
    let host = Some(Kind::GitHub.host());
    Of {
        reference: Reference::new(PROJECT, host, "ada/engine", number),
        commit: None,
    }
}

/// Answers that wait until the test lets them go, one at a time.
fn held(
    answer: Value,
) -> (
    Sender<()>,
    impl Fn(&Value) -> Option<(u16, String)> + Send + Sync,
) {
    let (go, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    let answer = move |_: &Value| {
        wait.lock().unwrap().recv().ok()?;
        Some((200, answer.to_string()))
    };
    (go, answer)
}

#[test]
fn what_a_pull_request_changes_is_read_as_files() {
    let mut forge = forge();
    let diffs = Diffs::always(&mut forge, small());
    forge.open(12);
    assert!(
        diffs.heads().is_empty(),
        "nothing is read before the tab shows"
    );
    forge.show_code();
    forge.read_diffs();
    let heads = diffs.heads();
    assert_eq!(heads.len(), 1, "{heads:?}");
    let bearer = format!("Bearer {TOKEN}");
    assert!(heads[0].contains(&bearer), "it is asked for as the user");
    assert!(forge.shows("3 files"), "{:?}", forge.client.texts());
    for name in ["src/mill.rs", "src/wind/north.rs", "tests/turning.rs"] {
        assert!(forge.client.has_named(name), "{name}");
    }
    // Files start folded, as in the diff panel; a press opens one, and another closes it.
    assert!(!forge.mentions("wind * 2"));
    forge.client.click_named("src/mill.rs");
    assert!(forge.mentions("wind * 2"), "{:?}", forge.client.texts());
    assert!(forge.shows("9 unmodified lines"));
    forge.client.click_named("src/mill.rs");
    assert!(!forge.mentions("wind * 2"));
    // A stranger named it: it is no address and no file of this machine.
    assert_eq!(forge.browsed(), Vec::<String>::new());
    assert!(!forge.mentions(TOKEN));
}

#[test]
fn a_forge_without_diffs_has_no_such_tab() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    let diffs = Diffs::always(&mut forge, small());
    forge.open(12);
    forge.read_diffs();
    assert!(forge.shows("Timeline") && forge.code_tab().is_none());
    // It had one until its capabilities said otherwise.
    forge
        .held
        .insert(12, (Kind::GitHub.own(12), Kind::GitHub.activity(12)));
    forge.read_again();
    forge.show_code();
    forge.read_diffs();
    assert_eq!(diffs.asked().len(), 1);
    forge
        .held
        .insert(12, (Kind::GitHub.detail(12), Kind::GitHub.activity(12)));
    forge.read_again();
    forge.read_diffs();
    assert!(forge.code_tab().is_none() && forge.mentions("What it does, for 12."));
}

/// The next page is read once its place comes near, and never the same one twice.
#[test]
fn pages_are_read_as_their_place_comes_near() {
    let mut forge = forge();
    let many = |from: usize| -> String {
        (from..from + 40)
            .map(|n| patch_of(&format!("file-{n:03}.rs"), HUNK))
            .collect()
    };
    let diffs = Diffs::say(&mut forge, move |asked| {
        let mut page = match asked["cursor"].as_str() {
            None => page(&many(0)),
            Some("2") => page(&many(40)),
            Some("3") => page(&many(80)),
            Some(other) => panic!("{other}"),
        };
        page["nextCursor"] = match asked["cursor"].as_str() {
            None => json!("2"),
            Some("2") => json!("3"),
            _ => Value::Null,
        };
        Some((200, page.to_string()))
    });
    forge.open_code();
    assert_eq!(diffs.asked(), [json!({})]);
    assert!(forge.shows("40+ files"), "{:?}", forge.client.texts());
    forge.client.press(Key::End);
    forge.read_diffs();
    assert_eq!(diffs.asked(), [json!({"cursor": "2"})]);
    assert!(forge.shows("80+ files"), "{:?}", forge.client.texts());
    forge.client.steps(30);
    assert_eq!(diffs.asked(), Vec::<Value>::new());
    forge.client.press(Key::End);
    forge.read_diffs();
    assert_eq!(diffs.asked(), [json!({"cursor": "3"})]);
    assert!(forge.shows("120 files"));
    forge.client.press(Key::End);
    forge.read_diffs();
    assert!(
        forge.client.has_named("file-119.rs"),
        "{:?}",
        forge.client.texts()
    );
    assert_eq!(diffs.asked(), Vec::<Value>::new());
}

/// The tree has the button of the web client, for who wants the rest without going to the end.
#[test]
fn the_tree_reads_the_next_page_by_a_press() {
    let mut forge = forge();
    let many = |from: usize| -> String {
        (from..from + 40)
            .map(|n| patch_of(&format!("file-{n:03}.rs"), HUNK))
            .collect()
    };
    let broken = Arc::new(AtomicBool::new(false));
    let breaks = broken.clone();
    let diffs = Diffs::say(&mut forge, move |asked| {
        let (from, next) = match asked["cursor"].as_str() {
            None => (0, json!("2")),
            Some("2") => (40, json!("3")),
            _ if breaks.load(Ordering::SeqCst) => return None,
            _ => (80, Value::Null),
        };
        let mut page = page(&many(from));
        page["nextCursor"] = next;
        Some((200, page.to_string()))
    });
    forge.open_code();
    forge.client.click_named("Show file tree");
    assert_eq!(diffs.asked(), [json!({})]);
    forge.client.picture("code-more");
    forge.client.click("Load more files");
    forge.read_diffs();
    assert_eq!(diffs.asked(), [json!({"cursor": "2"})]);
    assert!(forge.shows("80+ files"), "{:?}", forge.client.texts());

    broken.store(true, Ordering::SeqCst);
    forge.client.click("Load more files");
    forge.read_diffs();
    assert!(!forge.shows("Load more files"));
    forge.client.steps(30);
    assert_eq!(
        diffs.asked().len(),
        1,
        "it is not asked for again by itself"
    );
    broken.store(false, Ordering::SeqCst);
    // The other one is after the files, out of view.
    let texts = forge.client.texts();
    let in_view = |(text, at): &&(String, Rect)| text == "Retry" && at.bottom() < SIZE.y;
    let (_, retry) = texts.iter().find(in_view).expect("a way to try again");
    forge.client.click_at(retry.center());
    forge.read_diffs();
    assert_eq!(diffs.asked(), [json!({"cursor": "3"})]);
    assert!(forge.shows("120 files"));
    assert!(!forge.shows("Load more files") && !forge.shows("Retry"));
}

#[test]
fn a_connection_lost_between_two_pages_keeps_the_first() {
    let mut forge = forge();
    let broken = Arc::new(AtomicBool::new(true));
    let breaks = broken.clone();
    let diffs = Diffs::say(&mut forge, move |asked| {
        if asked["cursor"].is_null() {
            let mut first = small();
            first["nextCursor"] = json!("2");
            return Some((200, first.to_string()));
        }
        let page = page(&patch_of("last.rs", HUNK)).to_string();
        (!breaks.load(Ordering::SeqCst)).then_some((200, page))
    });
    forge.open_code();
    let words = "The rest of this diff could not be loaded.";
    assert!(forge.mentions(words), "{:?}", forge.client.texts());
    assert!(forge.client.has_named("src/mill.rs"));
    // It is not asked for again by itself.
    let asked = diffs.asked().len();
    forge.client.steps(30);
    assert_eq!((asked, diffs.asked().len()), (2, 0));
    broken.store(false, Ordering::SeqCst);
    forge.client.click("Retry");
    forge.read_diffs();
    assert_eq!(diffs.asked(), [json!({"cursor": "2"})]);
    assert!(forge.shows("4 files") && !forge.mentions(words));
}

#[test]
fn a_diff_that_cannot_be_read_says_why() {
    let mut forge = forge();
    let said = Arc::new(Mutex::new((
        503,
        json!({"_tag": "PullRequestOperationError",
        "operation": "diff", "detail": "API rate limit exceeded"})
        .to_string(),
    )));
    let answers = said.clone();
    let diffs = Diffs::say(&mut forge, move |_| Some(answers.lock().unwrap().clone()));
    forge.open_code();
    assert!(
        forge.shows("GitHub rate limit reached"),
        "{:?}",
        forge.client.texts()
    );
    assert!(forge.shows("API rate limit exceeded"));
    // It is asked for again by whoever wants it.
    forge.client.steps(30);
    assert_eq!(diffs.asked().len(), 1);
    *said.lock().unwrap() = (200, page("").to_string());
    forge.client.click("Try again");
    forge.read_diffs();
    let empty = "This pull request has no file changes.";
    assert!(forge.shows(empty), "{:?}", forge.client.texts());
    // What was read stays when it cannot be read again.
    *said.lock().unwrap() = (200, small().to_string());
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.read_diffs();
    assert!(
        forge.client.has_named("src/mill.rs"),
        "{:?}",
        forge.client.texts()
    );
    *said.lock().unwrap() = (502, String::new());
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.read_diffs();
    assert!(forge.client.has_named("src/mill.rs"));
    assert!(
        forge.mentions("The server answered 502."),
        "{:?}",
        forge.client.texts()
    );
}

/// Whatever goes wrong, what the client is signed in with is in no words, no toast and no record of
/// what was read.
#[test]
fn the_credential_is_in_nothing_that_is_said() {
    let wrong = [
        Some((401, String::new())),
        Some((503, "not what was expected".to_owned())),
        Some((200, "{\"patch\": 3}".to_owned())),
        None,
    ];
    for answer in wrong {
        let mut forge = forge();
        let given = answer.clone();
        let diffs = Diffs::say(&mut forge, move |_| given.clone());
        forge.open_code();
        assert_eq!(diffs.asked().len(), 1, "{answer:?}");
        assert!(forge.shows("Couldn't load the changes"), "{answer:?}");
        let texts = format!("{:?}", forge.client.texts());
        let kept = format!("{:?}", forge.app().prs.changes);
        for said in [texts, kept, forge.client.toasts().join("\n")] {
            assert!(!said.contains(TOKEN), "{answer:?}: {said}");
        }
    }
}

/// The server of daily use has the address; one before it has not.
#[test]
fn a_server_without_diffs_says_that_it_is_older() {
    let mut forge = forge();
    Diffs::say(&mut forge, |_| Some((404, String::new())));
    forge.open_code();
    assert!(
        forge.shows("This server is older"),
        "{:?}",
        forge.client.texts()
    );
    assert!(!forge.shows("Try again"));
    forge.client.click("Open on GitHub");
    assert_eq!(forge.browsed(), [Kind::GitHub.url(12)]);
}

/// A page that comes once its own is closed, or shows another pull request, is of its own only.
#[test]
fn a_late_page_changes_no_other_pull_request() {
    let mut forge = forge();
    let detail = with(Kind::GitHub.own(13), json!({"number": 13}));
    forge.held.insert(13, (detail, Kind::GitHub.activity(13)));
    let (go, late) = held(small());
    let other = page(&patch_of("other.rs", HUNK));
    let diffs = Diffs::say(&mut forge, move |asked| match asked["number"].as_u64() {
        Some(12) => late(asked),
        _ => Some((200, other.to_string())),
    });
    forge.open(12);
    forge.show_code();
    forge.client.steps(5);
    assert!(
        forge.said("Loading pull request diff...") || forge.shows("Loading pull request diff...")
    );
    // Another one shows its own.
    forge.open(13);
    forge.show_code();
    let read = |app: &App| app.prs.changes.get(&of(13)).is_some_and(Changes::read);
    forge.client.steps(3);
    forge.client.wait(read);
    assert_eq!(forge.app().prs.fetches.len(), 1, "the late one");
    go.send(()).unwrap();
    forge.read_diffs();
    assert!(
        forge.client.has_named("other.rs") && !forge.client.has_named("src/mill.rs"),
        "{:?}",
        forge.client.texts()
    );
    let own = forge.app().prs.changes.get(&of(13)).expect("its own");
    assert_eq!(own.files.len(), 1);
    let changes = forge
        .app()
        .prs
        .changes
        .get(&of(12))
        .expect("what came is kept");
    assert_eq!(changes.files.len(), 3);
    // It shows at once for whoever comes back.
    forge.open(12);
    assert!(
        forge.client.has_named("src/mill.rs"),
        "{:?}",
        forge.client.texts()
    );
    assert_eq!(diffs.asked().len(), 2);
}

/// Its page closed meanwhile: what comes opens nothing, and is there for whoever comes back.
#[test]
fn a_page_that_comes_once_its_tab_is_closed_is_kept_for_later() {
    let mut forge = forge();
    let (go, late) = held(small());
    let diffs = Diffs::say(&mut forge, late);
    forge.open(12);
    forge.show_code();
    forge.client.steps(3);
    assert_eq!(forge.app().prs.fetches.len(), 1);
    let panel = forge.app().panel_mut().expect("the panel");
    panel.tabs.clear();
    panel.open = false;
    forge.client.steps(2);
    go.send(()).unwrap();
    forge.read_diffs();
    assert!(!forge.app().panel().open && forge.app().panel().tabs.is_empty());
    assert!(!forge.client.has_named("src/mill.rs"));
    forge.open(12);
    forge.show_code();
    assert!(
        forge.client.has_named("src/mill.rs"),
        "{:?}",
        forge.client.texts()
    );
    assert_eq!(diffs.asked().len(), 1);
}

/// The changes that another server gave are not those of this one, whatever their number.
#[test]
fn the_changes_of_another_server_are_forgotten() {
    let mut forge = forge();
    Diffs::always(&mut forge, small());
    forge.open_code();
    let kept = |forge: &mut Forge| forge.app().prs.changes.get(&of(12)).is_some();
    assert!(kept(&mut forge) && forge.app().prs.changes.weight() > 0);
    forge.app().forget_pull_requests();
    assert!(!kept(&mut forge));
    assert_eq!(forge.app().prs.changes.weight(), 0);
}

/// What another server was asked is given up, and what it said of the same number is forgotten.
#[test]
fn a_page_of_another_server_is_given_up() {
    let mut forge = forge();
    let (go, answer) = held(small());
    Diffs::say(&mut forge, answer);
    forge.open(12);
    forge.show_code();
    forge.client.steps(5);
    assert_eq!(forge.app().prs.fetches.len(), 1);
    forge.app().forget_pull_requests();
    assert!(forge.app().prs.fetches.is_empty());
    // It may be answered all the same.
    let _ = go.send(());
    forge.client.steps(5);
    assert!(
        forge
            .app()
            .prs
            .changes
            .get(&of(12))
            .is_none_or(|changes| !changes.read())
    );
}

#[test]
fn a_file_that_the_host_withheld_is_read_on_its_own() {
    let mut forge = forge();
    let broken = Arc::new(AtomicBool::new(true));
    let breaks = broken.clone();
    let diffs = Diffs::say(&mut forge, move |asked| {
        if asked["path"].is_string() {
            let page = page(&patch_of("src/huge.rs", HUNK)).to_string();
            return (!breaks.load(Ordering::SeqCst)).then_some((200, page));
        }
        let mut said = page(&patch_of("src/huge.rs", ""));
        said["truncated"] = json!(true);
        said["withheldFilesReadable"] = json!(true);
        said["omittedFileStats"] = json!([{"path": "src/huge.rs", "additions": 9_000,
            "deletions": 12}]);
        Some((200, said.to_string()))
    });
    forge.open_code();
    assert!(forge.shows("+9000"), "{:?}", forge.client.texts());
    forge.client.click_named("src/huge.rs");
    assert!(
        forge.shows("Diff too large to display."),
        "{:?}",
        forge.client.texts()
    );
    diffs.asked();
    forge.client.click("Load diff");
    forge.read_diffs();
    assert_eq!(diffs.asked(), [json!({"path": "src/huge.rs"})]);
    assert!(
        forge.shows("Couldn't load this diff."),
        "{:?}",
        forge.client.texts()
    );
    broken.store(false, Ordering::SeqCst);
    forge.client.click("Retry");
    forge.read_diffs();
    assert!(forge.mentions("wind * 2"), "{:?}", forge.client.texts());
}

/// A binary file, a rename without a change, and one whose text is not there.
#[test]
fn a_file_without_lines_says_why() {
    let mut forge = forge();
    let patch = "diff --git a/logo.png b/logo.png\nindex 1..2 100644\n\
        Binary files a/logo.png and b/logo.png differ\n\
        diff --git a/old name.rs b/new name.rs\nsimilarity index 100%\n\
        rename from old name.rs\nrename to new name.rs\n";
    let spaces = patch_of("spaces.rs", "@@ -1 +1 @@\n-a\n+  a\n");
    Diffs::always(&mut forge, page(&format!("{patch}{spaces}")));
    forge.open_code();
    forge.client.click_named("logo.png");
    assert!(
        forge.shows("Binary file not shown"),
        "{:?}",
        forge.client.texts()
    );
    forge.client.click_named("new name.rs");
    assert!(
        forge.shows("No text diff for this file."),
        "{:?}",
        forge.client.texts()
    );
    assert!(forge.app().diff_ignore_whitespace);
    forge.client.click_named("spaces.rs");
    assert!(
        forge.shows("Only whitespace changed."),
        "{:?}",
        forge.client.texts()
    );
}

#[test]
fn one_commit_is_read_by_itself() {
    let mut forge = forge();
    let commits: Vec<Value> = (0..14)
        .map(|n| {
            json!({"oid": format!("{n:02}cdef0123456789"), "messageHeadline": format!("Step {n}"),
                "committedDate": format!("2026-12-01T12:{n:02}:00Z"), "authors": []})
        })
        .collect();
    forge.held.get_mut(&12).unwrap().1["commits"] = json!(commits);
    let diffs = Diffs::say(&mut forge, |asked| {
        let page = match asked["commit"].as_str() {
            Some("13cdef0123456789") => page(&patch_of("last.rs", HUNK)),
            Some(_) => page(""),
            None => small(),
        };
        Some((200, page.to_string()))
    });
    forge.open_code();
    diffs.asked();
    forge.client.click("All commits");
    // The last one first, ten at a time.
    assert!(
        forge.shows("Step 13") && !forge.shows("Step 3"),
        "{:?}",
        forge.client.texts()
    );
    forge.client.click("Show more (4 left)");
    assert!(forge.shows("Step 0"), "{:?}", forge.client.texts());
    forge.client.click("Step 13");
    forge.read_diffs();
    assert_eq!(diffs.asked(), [json!({"commit": "13cdef0123456789"})]);
    assert!(forge.client.has_named("last.rs") && !forge.client.has_named("src/mill.rs"));
    forge.client.click("Step 13");
    forge.client.click("Step 12");
    forge.read_diffs();
    let empty = "This commit has no file changes.";
    assert!(forge.shows(empty), "{:?}", forge.client.texts());
    // A commit that the branch has no more leaves its place to all of them.
    forge.held.get_mut(&12).unwrap().1["commits"] = json!([commits[0]]);
    forge.read_again();
    forge.read_diffs();
    assert!(forge.shows("All commits"), "{:?}", forge.client.texts());
    assert!(forge.client.has_named("src/mill.rs"));
}

/// Commits pushed since are read when the reader goes on to them.
#[test]
fn the_changes_follow_the_commits_that_were_loaded() {
    let mut forge = forge();
    let diffs = Diffs::always(&mut forge, small());
    forge.open_code();
    assert_eq!(diffs.asked().len(), 1);
    forge.change(json!({"headSha": "fedcba9876543210"}));
    forge.read_again();
    forge.read_diffs();
    assert_eq!(diffs.asked().len(), 0);
    forge.client.click("Load new commits");
    forge.read_diffs();
    assert_eq!(diffs.asked().len(), 1);
}

#[test]
fn the_ways_to_show_a_diff_are_those_of_the_diff_panel() {
    let mut forge = forge();
    let spaces = patch_of("spaces.rs", "@@ -1,2 +1,2 @@\n-a\n-b\n+  a\n+c\n");
    let tests = patch_of("tests/turning.rs", HUNK);
    Diffs::always(&mut forge, page(&format!("{spaces}{tests}")));
    forge.open_code();
    let (split, wrap) = (forge.app().diff_split, forge.app().diff_wrap);
    forge.client.click_named(if split {
        "Stacked diff view"
    } else {
        "Split diff view"
    });
    assert_eq!(forge.app().diff_split, !split);
    forge.client.click_named(if wrap {
        "Disable line wrapping"
    } else {
        "Enable line wrapping"
    });
    assert_eq!(forge.app().diff_wrap, !wrap);
    let ignored = forge.app().diff_ignore_whitespace;
    assert!(ignored);
    forge.client.click_named("Show whitespace changes");
    assert!(!forge.app().diff_ignore_whitespace);
    forge.client.click_named("Hide test files");
    assert!(!forge.client.has_named("tests/turning.rs"));
    assert!(
        forge.shows("1 test file hidden"),
        "{:?}",
        forge.client.texts()
    );
    forge.client.click_named("Show test files");
    assert!(forge.client.has_named("tests/turning.rs"));
    forge.client.click_named("Expand all files");
    assert!(forge.mentions("wind * 2"), "{:?}", forge.client.texts());
    forge.client.click_named("Collapse all files");
    assert!(!forge.mentions("wind * 2"));
    // The tree leads to a file, which opens.
    forge.client.click_named("Show file tree");
    assert!(forge.shows("turning.rs"), "{:?}", forge.client.texts());
    forge.client.click("turning.rs");
    assert!(forge.mentions("wind * 2"), "{:?}", forge.client.texts());
    forge.client.click_named("Collapse all folders");
    assert!(!forge.shows("turning.rs"), "{:?}", forge.client.texts());
}

/// A narrow page has the same ways, in a menu.
#[test]
fn a_narrow_page_has_every_way() {
    let mut forge = Forge::acting(Kind::GitHub, Vec2::new(360.0, 900.0));
    Diffs::always(&mut forge, small());
    forge.open_code();
    let wrap = forge.app().diff_wrap;
    forge.client.click_named("Diff options");
    forge.client.click(if wrap {
        "Disable line wrapping"
    } else {
        "Enable line wrapping"
    });
    assert_eq!(forge.app().diff_wrap, !wrap);
    forge.client.click_named("Diff options");
    forge.client.click("Expand all files");
    assert!(forge.mentions("wind * 2"), "{:?}", forge.client.texts());
}

/// Beside the tree, a narrow page keeps the names of the files: what they add and remove, which has
/// no room, does not lie over them.
#[test]
fn the_tree_leaves_room_for_the_names_in_a_narrow_page() {
    let mut forge = Forge::acting(Kind::GitHub, Vec2::new(360.0, 900.0));
    forge.marks = vec![("src/mill.rs".to_owned(), "dismissed")];
    Diffs::always(&mut forge, small());
    forge.open_code();
    assert!(forge.shows("+2") && forge.shows("Changed"));
    let texts = forge.client.texts();
    let whole = texts.iter().find(|(text, _)| text == "src/mill.rs");
    let whole = whole.unwrap().1.width();
    forge.client.click_named("Show file tree");
    let texts = forge.client.texts();
    let (_, tree) = texts.iter().find(|(text, _)| text == "Files").unwrap();
    let header = forge.client.named("src/mill.rs").rect();
    let on_it: Vec<_> = texts
        .iter()
        .filter(|(_, at)| header.contains(at.center()) && at.right() < tree.left())
        .collect();
    let [(_, name)] = on_it[..] else {
        panic!("{on_it:?}");
    };
    assert!((name.width() - whole).abs() < 1.0, "{name:?}, not {whole}");
    // It is still told that it changed.
    assert!(forge.client.has_named("Changed: src/mill.rs"));
}

/// Whoever opened the pull request named its files: a name is text, never a place on this machine
/// nor lines for the shell where it is pasted.
#[test]
fn the_name_of_a_file_is_only_words() {
    let mut forge = forge();
    let long = format!("deep/{}.rs", "x".repeat(4_000));
    let spoken = "../notes\nrm -rf keep.rs";
    let quoted = "diff --git \"a/../notes\\nrm -rf keep.rs\" \"b/../notes\\nrm -rf keep.rs\"\n\
                  index 1..2 100644\n--- \"a/../notes\\nrm -rf keep.rs\"\n\
                  +++ \"b/../notes\\nrm -rf keep.rs\"\n";
    let patch = [
        patch_of("../../etc/passwd", HUNK),
        patch_of("/etc/shadow", HUNK),
        patch_of("a name with spaces.rs", HUNK),
        patch_of("https://evil.example/mill.rs", HUNK),
        format!("{quoted}{HUNK}"),
        patch_of(&long, HUNK),
    ];
    Diffs::always(&mut forge, page(&patch.concat()));
    forge.app().prs.tree = true;
    forge.open_code();
    forge.asked();
    assert!(forge.shows("6 files"), "{:?}", forge.client.texts());
    let shown = &forge
        .app()
        .prs
        .changes
        .get(&of(12))
        .expect("the changes")
        .files;
    let (named, folded): (Vec<_>, Vec<_>) = shown
        .iter()
        .map(|f| (f.path().to_owned(), f.name.clone()))
        .unzip();
    assert_eq!(named[4], spoken);
    assert!(!folded[4].contains('\n'));
    let all = [
        "../../etc/passwd",
        "/etc/shadow",
        "a name with spaces.rs",
        "https://evil.example/mill.rs",
        &folded[4],
    ];
    for name in all {
        // A press on the name itself folds the file open, and closes it.
        let texts = forge.client.texts();
        let own = texts.iter().filter(|(text, _)| text == name);
        // The tree at the right may name it too.
        let own = own.min_by(|(_, one), (_, other)| one.left().total_cmp(&other.left()));
        let (_, at) = own.unwrap_or_else(|| panic!("{name}: {texts:?}"));
        for open in [true, false] {
            forge.client.click_at(at.center());
            assert_eq!(forge.mentions("wind * 2"), open, "{name}");
        }
    }
    // Copied, one of several lines stays one: a shell would run the others.
    let texts = forge.client.texts();
    let of_it = |(text, _): &&(String, Rect)| *text == folded[4];
    let row = texts.iter().find(of_it).expect("its row").1.center().y;
    let buttons = forge.client.harness.query_all_by_label("Copy path");
    let own = buttons.map(|button| button.rect());
    let own: Vec<Rect> = own.filter(|at| at.y_range().contains(row)).collect();
    let copied = forge.client.click_at(own[0].center());
    assert_eq!(copied.as_ref(), Some(&folded[4]));
    assert_eq!(forge.browsed(), Vec::<String>::new());
    assert_eq!(forge.asked().len(), 0);
    let panel = forge.app().panel().tabs.len();
    assert_eq!(panel, 1, "no file of this machine is shown");
}

#[test]
fn the_files_are_reached_and_opened_by_the_keyboard() {
    let mut forge = forge();
    Diffs::always(&mut forge, small());
    forge.open_code();
    forge.enter_on("src/wind/north.rs");
    assert!(forge.mentions("storm"), "{:?}", forge.client.texts());
    forge.reach("tests/turning.rs");
    // A file far below comes into view with the keyboard.
    let many: String = (0..300)
        .map(|n| patch_of(&format!("file-{n:03}.rs"), HUNK))
        .collect();
    Diffs::always(&mut forge, page(&many));
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.read_diffs();
    // A folded file has three places to stop at: itself, its path to copy, and its mark.
    let far = "file-045.rs";
    assert!(!forge.client.has_named(far), "it is not laid out yet");
    forge.reach(far);
    // It is drawn whole, below the bars that stay.
    let header = forge.client.named(far).rect();
    let texts = forge.client.texts();
    let (_, bar) = texts
        .iter()
        .find(|(text, _)| text == "All commits")
        .expect("the tools");
    assert!(
        header.top() > bar.bottom() && header.bottom() < SIZE.y,
        "{header:?}"
    );
}

const LINES: usize = 50_000;
const FILES: usize = 3_000;

/// The work of a frame, wherever the page is scrolled: what it goes through, what it lays out, and
/// how long it takes, for whoever wants to read it (`--nocapture`).
fn frames(forge: &mut Forge, place: &str) {
    let mut longest = std::time::Duration::ZERO;
    for _ in 0..30 {
        let before = std::time::Instant::now();
        forge.client.steps(1);
        longest = longest.max(before.elapsed());
    }
    crate::ui::pull_requests::code::ROWS.set(0);
    forge.client.steps(1);
    let rows = crate::ui::pull_requests::code::ROWS.get();
    let ctx = &forge.client.harness.ctx;
    let placed = in_view::count_placed(ctx);
    let galleys = ctx.fonts(|fonts| fonts.num_galleys_in_cache());
    println!("{place}: {longest:?} at most, {rows} rows, {placed} parts, {galleys} texts");
    assert!(rows < 1_000, "{place}: {rows} rows");
    assert!((1..700).contains(&placed), "{place}: {placed} parts");
    assert!(galleys < 900, "{place}: {galleys} texts");
}

/// A file of 50,000 lines, wrapped or not, and 3,000 files, folded or open.
#[test]
fn a_frame_goes_through_what_shows_of_a_huge_diff() {
    let mut forge = forge();
    let lines: String = (0..LINES)
        .map(|n| {
            format!(
                "+    let value_{n} = compute({n}, \"{}\");\n",
                "long ".repeat(n % 40)
            )
        })
        .collect();
    let long = patch_of("long.rs", &format!("@@ -0,0 +1,{LINES} @@\n{lines}"));
    Diffs::always(
        &mut forge,
        page(&format!("{long}{}", patch_of("next.rs", HUNK))),
    );
    forge.open_code();
    let weight = |forge: &mut Forge| forge.app().prs.changes.weight() >> 20;
    println!("a file of {LINES} lines: {} MiB", weight(&mut forge));
    forge.client.click_named("long.rs");
    frames(&mut forge, "at its start");
    assert!(forge.app().diff_wrap);
    for _ in 0..30 {
        forge.client.press(Key::PageDown);
    }
    frames(&mut forge, "inside it, wrapped");
    forge.client.click_named("Split diff view");
    frames(&mut forge, "inside it, split");
    forge.client.click_named("Disable line wrapping");
    frames(&mut forge, "inside it, not wrapped");
    forge.client.press(Key::End);
    forge.client.steps(10);
    frames(&mut forge, "at its end");
    assert!(
        forge.client.has_named("next.rs"),
        "{:?}",
        forge.client.texts()
    );

    let many: String = (0..FILES)
        .map(|n| patch_of(&format!("src/{}/file-{n:04}.rs", n % 50), HUNK))
        .collect();
    Diffs::always(&mut forge, page(&many));
    forge.client.press(Key::Home);
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.read_diffs();
    println!("{FILES} files: {} MiB", weight(&mut forge));
    assert!(forge.shows("3000 files"), "{:?}", forge.client.texts());
    frames(&mut forge, "all folded");
    forge.client.click_named("Show file tree");
    frames(&mut forge, "with the tree");
    forge.client.click_named("Expand all files");
    frames(&mut forge, "all open");
    forge.client.press(Key::End);
    forge.client.steps(10);
    frames(&mut forge, "at the last");
    let last = format!("file-{:04}.rs", FILES - 1);
    assert!(forge.mentions(&last), "{:?}", forge.client.texts());
}

/// Nothing is drawn while nothing happens, whether it was read or is waited for.
#[test]
fn the_window_rests_on_the_code() {
    let mut forge = forge();
    let (go, answer) = held(small());
    Diffs::say(&mut forge, answer);
    forge.open(12);
    forge.show_code();
    forge.client.steps(5);
    let rest = forge.client.rest();
    assert!(
        rest > std::time::Duration::from_secs(1),
        "waiting: {rest:?}"
    );
    go.send(()).unwrap();
    forge.read_diffs();
    forge.client.click_named("src/mill.rs");
    let rest = forge.client.rest();
    assert!(rest > std::time::Duration::from_secs(1), "read: {rest:?}");
}

/// The header of the file that is read stays below the bars, and folds it from there.
#[test]
fn the_header_of_a_long_file_stays_in_view() {
    let mut forge = forge();
    let lines: String = (0..2_000).map(|n| format!("+line {n}\n")).collect();
    let long = patch_of("long.rs", &format!("@@ -0,0 +1,2000 @@\n{lines}"));
    // Enough below it for the page to stay as long as the view.
    let next: String = (0..60)
        .map(|n| patch_of(&format!("next-{n:02}.rs"), HUNK))
        .collect();
    Diffs::always(&mut forge, page(&format!("{long}{next}")));
    forge.open_code();
    forge.client.click_named("long.rs");
    for _ in 0..4 {
        forge.client.press(Key::PageDown);
    }
    forge.client.steps(4);
    assert!(
        !forge.shows("line 0") && forge.mentions("line 1"),
        "{:?}",
        forge.client.texts()
    );
    let texts = forge.client.texts();
    let (_, bar) = texts
        .iter()
        .find(|(text, _)| text == "All commits")
        .expect("the tools");
    let header = forge.client.named("long.rs").rect();
    assert!(
        (header.top() - bar.center().y).abs() < 30.0,
        "{header:?} under {bar:?}"
    );
    // Nothing of the file shows through or above its header.
    let lines = texts.iter().filter(|(text, _)| text.starts_with("line "));
    let highest = lines.map(|(_, at)| at.bottom()).fold(f32::MAX, f32::min);
    assert!(highest > header.top(), "{highest} {header:?}");
    forge.client.click_named("long.rs");
    forge.client.steps(6);
    let after = forge.client.named("long.rs").rect();
    assert!(
        (after.top() - header.top()).abs() < 2.0,
        "{after:?} was at {header:?}"
    );
    assert!(forge.client.has_named("next-00.rs"));
}

/// A host that leads from page to page and gives nothing would be asked for as long as it shows.
#[test]
fn pages_that_bring_nothing_are_not_asked_for_ever() {
    for first in [String::new(), patch_of("src/mill.rs", HUNK)] {
        let mut forge = forge();
        let count = Arc::new(AtomicUsize::new(0));
        let asked = count.clone();
        let _diffs = Diffs::say(&mut forge, move |payload| {
            let next = asked.fetch_add(1, Ordering::SeqCst) + 2;
            let patch = if payload["cursor"].is_null() {
                &first
            } else {
                ""
            };
            let mut said = page(patch);
            said["nextCursor"] = json!(next.to_string());
            Some((200, said.to_string()))
        });
        forge.open(12);
        forge.show_code();
        for _ in 0..60 {
            forge.client.steps(1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let asked = count.load(Ordering::SeqCst);
        assert!(asked <= 2, "{asked} pages");
        let texts = forge.client.texts();
        let words = "GitHub said that more files follow, and sent none. Look for the rest there.";
        assert!(forge.shows(words), "{texts:?}");
        assert!(!forge.mentions("has no file changes") && !forge.mentions("Loading"));
        forge.client.click("Open on GitHub");
        assert_eq!(forge.browsed(), [Kind::GitHub.url(12)]);
    }
}

/// Each is a request and a processor's work: a few at once, then those that were asked for next.
#[test]
fn the_files_that_were_withheld_are_read_a_few_at_once() {
    let mut forge = Forge::acting(Kind::GitHub, Vec2::new(SIZE.x, 1600.0));
    let names: Vec<String> = (0..7).map(|n| format!("huge-{n}.rs")).collect();
    let patch: String = names.iter().map(|name| patch_of(name, "")).collect();
    let mut said = page(&patch);
    said["withheldFilesReadable"] = json!(true);
    let stats = names
        .iter()
        .map(|name| json!({"path": name, "additions": 9}));
    said["omittedFileStats"] = stats.collect();
    let go = Arc::new(AtomicBool::new(false));
    let waits = go.clone();
    let diffs = Diffs::say(&mut forge, move |asked| {
        let Some(path) = asked["path"].as_str() else {
            return Some((200, said.to_string()));
        };
        while !waits.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Some((200, page(&patch_of(path, HUNK)).to_string()))
    });
    forge.open_code();
    forge.client.click_named("Expand all files");
    diffs.asked();
    for _ in &names {
        forge.client.click("Load diff");
    }
    let texts = forge.client.texts();
    assert!(!forge.shows("Load diff"), "{texts:?}");
    let loading = texts.iter().filter(|(text, _)| text == "Loading...");
    assert_eq!(loading.count(), names.len(), "{texts:?}");
    let count = forge.app().prs.fetches.len();
    assert!(count <= 4, "{count} files are read at once");
    go.store(true, Ordering::SeqCst);
    forge.read_diffs();
    let texts = forge.client.texts();
    let read = texts.iter().filter(|(text, _)| text.contains("wind * 2"));
    assert_eq!(read.count(), names.len(), "{texts:?}");
    assert_eq!(diffs.asked().len(), names.len(), "each is asked for once");
}

/// Its reader went to another server, or closed what needed it, while it was on its way.
#[test]
fn an_answer_is_not_read_once_nobody_waits_for_it() {
    let room = (1 << 20, 10);
    let order = Order {
        serial: 1,
        payload: Value::Null,
        room,
    };
    let (body, cancel) = (small().to_string(), Cancel::default());
    let read = || read_answer((200, body.as_bytes()), &order, &cancel).is_ok();
    assert!(read());
    cancel.cancel();
    assert!(!read());
}

/// The first line that shows whole under the header of `file`, and how far below it.
fn first_line(forge: &Forge, file: &str) -> (String, f32) {
    let header = forge.client.named(file).rect().bottom();
    let texts = forge.client.texts();
    let lines = texts
        .into_iter()
        .filter(|(text, at)| text.starts_with("line ") && at.top() >= header - 1.0);
    let first = lines.min_by(|(_, one), (_, other)| one.top().total_cmp(&other.top()));
    let (text, at) = first.expect("a line");
    let number: String = text.chars().take_while(|c| *c != 'a').collect();
    (number, at.top() - header)
}

/// The edge of the panel is dragged, or the window grows: wrapped lines take another height, and
/// what is read stays where it is, from the first frame on.
#[test]
fn what_is_read_stays_when_the_width_changes() {
    let mut forge = forge();
    let of = |name: &str, count: usize| {
        let long = "a word and another, ".repeat(12);
        let lines: String = (0..count).map(|n| format!("+line {n} {long}\n")).collect();
        patch_of(name, &format!("@@ -0,0 +1,{count} @@\n{lines}"))
    };
    let patch = of("above.rs", 90) + &of("long.rs", 4_000);
    let _ = Diffs::always(&mut forge, page(&patch));
    forge
        .app()
        .panel_mut()
        .expect("the panel of the thread")
        .maximized = true;
    forge.open_code();
    assert!(forge.app().diff_wrap);
    for split in [false, true] {
        if split {
            forge.client.click_named("Split diff view");
        }
        forge.client.press(Key::Home);
        if !split {
            forge.client.click_named("Expand all files");
        }
        for _ in 0..40 {
            forge.client.press(Key::PageDown);
        }
        forge.client.steps(10);
        let stays = |forge: &mut Forge, width: f32, frames: &[usize]| {
            let before = first_line(forge, "long.rs");
            forge.client.harness.set_size(Vec2::new(width, SIZE.y));
            for frames in frames {
                forge.client.steps(*frames);
                let now = first_line(forge, "long.rs");
                let moved = (now.1 - before.1).abs();
                assert!(
                    now.0 == before.0 && moved < 1.0,
                    "{width}, {frames}: {now:?} was {before:?}"
                );
            }
        };
        for width in [1200.0, 1199.0, 1198.0, 1000.0, SIZE.x] {
            stays(&mut forge, width, &[1, 20]);
        }
        // Lines that take three times their height push what is read far out of view, wherever it
        // is among those that are drawn together: its place is found a frame later.
        for _ in 0..8 {
            forge.client.press(Key::PageDown);
            forge.client.steps(5);
            for width in [420.0, SIZE.x] {
                stays(&mut forge, width, &[4]);
            }
        }
    }
}

/// At its top the page stays there, whatever becomes of what is above the first file: it is not the
/// place of a line that is read.
#[test]
fn the_top_of_the_page_stays_when_the_width_changes() {
    let mut forge = forge();
    let long = "a word and another, ".repeat(12);
    let lines: String = (0..400).map(|n| format!("+line {n} {long}\n")).collect();
    let patch = patch_of("long.rs", &format!("@@ -0,0 +1,400 @@\n{lines}"));
    let fails = Arc::new(AtomicBool::new(false));
    let broken = fails.clone();
    let _diffs = Diffs::say(&mut forge, move |_| {
        let read = || (200, page(&patch).to_string());
        let fails = broken.load(Ordering::SeqCst);
        Some(if fails { (502, String::new()) } else { read() })
    });
    let app = forge.app();
    let panel = app.panel_mut().expect("the panel of the thread");
    panel.maximized = true;
    forge.open_code();
    forge.client.click_named("long.rs");
    fails.store(true, Ordering::SeqCst);
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.read_diffs();
    let place = |forge: &Forge, words: &str| {
        let texts = forge.client.texts();
        let found = texts.iter().find(|(text, _)| text.starts_with(words));
        found.unwrap_or_else(|| panic!("no {words}: {texts:?}")).1
    };
    let (title, why) = ("Turn the mill", "Could not refresh");
    let before = (place(&forge, title), place(&forge, why));
    for width in [420.0, 1440.0] {
        forge.client.harness.set_size(Vec2::new(width, SIZE.y));
        forge.client.steps(20);
        // What says why takes more lines in a narrow window.
        let now = (place(&forge, title), place(&forge, why));
        let narrow = width == 420.0;
        assert_eq!(now.1.height() > before.1.height(), narrow, "{width}");
        assert_eq!(now.0.top(), before.0.top(), "{width}");
    }
}
