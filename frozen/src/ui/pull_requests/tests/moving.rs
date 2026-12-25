//! Other commits are pushed while the code is read. What is on the page is of the last ones until
//! theirs came: nothing is written on those lines for the new commits, and a comment that waits goes
//! only where its own lines are now.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui_kittest::kittest::NodeT;

use super::diffs::*;
use super::fake::*;
use super::remarks::{FIELD, LATER, SIZE, add, choose, go_to_review, plain, push, review};
use super::*;

/// The code of the new commits: `turn(mill)` is their line 14, and was line 12.
const MOVED: &str = "@@ -10,3 +10,6 @@ fn turn() {\n     let wind = 3;\n-    let mill = wind;\n+    // A\n\
                     +    // B\n+    let mill = wind * 2;\n+    turn(mill);\n     done();\n";

fn moved() -> (u16, String) {
    (200, page(&patch_of("src/mill.rs", MOVED)).to_string())
}

type Said = Arc<Mutex<(u16, String)>>;

/// A page read at its code, and what its server says of any diff from now on. It is the same server
/// all along: what is typed is kept for it.
fn plain_then() -> (Forge, Said) {
    let mut forge = plain(Kind::GitHub);
    let said = Arc::new(Mutex::new((200, small().to_string())));
    let answers = said.clone();
    let _ = Diffs::say(&mut forge, move |_| Some(answers.lock().unwrap().clone()));
    (forge, said)
}

fn say(said: &Said, answer: (u16, String)) {
    *said.lock().unwrap() = answer;
}

/// The reader goes on to the commits that were pushed.
fn load(forge: &mut Forge) {
    forge.client.click("Load new commits");
    forge.serve();
    forge.client.steps(3);
}

/// The lines that show cannot be written on, by the pointer or by the keyboard.
fn assert_no_line_is_chosen(forge: &mut Forge) {
    choose(forge, "turn(mill)");
    let texts = forge.client.texts();
    assert!(!forge.client.has_named(FIELD), "{texts:?}");
    assert!(!forge.shows("Add to review") && !forge.shows("Add to agent"));
    assert!(!forge.client.has_named("Lines of src/mill.rs"));
}

/// The comment `body` on `turn(mill)`, for the new commits.
fn sent_for_them(body: &str) -> (&'static str, Value) {
    let position = json!({"kind": "added", "newLine": 14});
    let comments = json!([{"path": "src/mill.rs", "position": position, "body": body}]);
    review("comment", "", LATER, comments)
}

#[test]
fn nothing_is_written_on_old_lines_when_the_new_ones_cannot_be_read() {
    let (mut forge, said) = plain_then();
    choose(&mut forge, "turn(mill)");
    forge.client.type_text("Half a");
    push(&mut forge);
    say(&said, (502, String::new()));
    load(&mut forge);
    forge.read_diffs();
    assert!(forge.mentions("Could not refresh, so these may be old."));
    // The form went with its lines.
    assert_no_line_is_chosen(&mut forge);
    let why = "These files are of 0123456: no line can be chosen until those of the new commits are \
               read.";
    assert!(forge.mentions(why), "{:?}", forge.client.texts());

    // They are read at last, and what was typed is there for the next lines chosen.
    say(&said, moved());
    forge.client.click("Retry");
    forge.read_diffs();
    assert!(!forge.mentions("no line can be chosen"));
    choose(&mut forge, "turn(mill)");
    assert!(forge.shows("Half a"), "{:?}", forge.client.texts());
    forge.client.click("Add to review");
    go_to_review(&mut forge, 1);
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), [sent_for_them("Half a")]);
}

#[test]
fn nothing_is_written_on_old_lines_while_the_new_ones_are_on_their_way() {
    let mut forge = plain(Kind::GitHub);
    push(&mut forge);
    let go = Arc::new(AtomicBool::new(false));
    let waits = go.clone();
    let _diffs = Diffs::say(&mut forge, move |_| {
        while !waits.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Some(moved())
    });
    load(&mut forge);
    assert_eq!(forge.app().prs.fetches.len(), 1, "they are on their way");
    assert_no_line_is_chosen(&mut forge);
    let why = "These files are of 0123456. Those of the new commits are on their way: no line can be \
               chosen until they are read.";
    assert!(forge.shows(why), "{:?}", forge.client.texts());
    go.store(true, Ordering::SeqCst);
    forge.read_diffs();
    assert!(!forge.mentions("no line can be chosen"));
    add(&mut forge, "turn(mill)", "About this");
    go_to_review(&mut forge, 1);
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), [sent_for_them("About this")]);
}

/// The old page had another one after it: it is of no use for the new commits, and its files say
/// nothing of where a comment is now.
#[test]
fn a_comment_that_waits_is_not_placed_by_old_files() {
    let mut forge = plain(Kind::GitHub);
    let fails = Arc::new(AtomicBool::new(false));
    let broken = fails.clone();
    let many = |from: usize, count: usize| -> String {
        let names = (from..from + count).map(|n| format!("file-{n:03}.rs"));
        names.map(|name| patch_of(&name, HUNK)).collect()
    };
    let diffs = Diffs::say(&mut forge, move |asked| {
        let mut said = page(&(patch_of("src/mill.rs", HUNK) + &many(0, 60)));
        if !asked["cursor"].is_null() {
            said = page(&many(100, 3));
        } else if broken.load(Ordering::SeqCst) {
            return Some((502, String::new()));
        } else {
            said["nextCursor"] = json!("2");
        }
        Some((200, said.to_string()))
    });
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.read_diffs();
    add(&mut forge, "turn(mill)", "Mine");
    diffs.asked();
    fails.store(true, Ordering::SeqCst);
    push(&mut forge);
    load(&mut forge);
    forge.read_diffs();
    assert_eq!(diffs.asked(), [json!({})], "nothing follows the old page");
    go_to_review(&mut forge, 1);
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), []);
    let unread = "1 comment was written on earlier commits. The code tells whether their lines are \
                  still there.";
    assert!(forge.shows(unread), "{:?}", forge.client.texts());
}

/// The new commits leave the diff as it was: the comments that wait go with it.
#[test]
fn a_comment_goes_with_the_same_diff_of_the_new_commits() {
    let mut forge = plain(Kind::GitHub);
    add(&mut forge, "turn(mill)", "Still there");
    push(&mut forge);
    load(&mut forge);
    forge.read_diffs();
    go_to_review(&mut forge, 1);
    forge.client.click("Submit review");
    let position = json!({"kind": "added", "newLine": 12});
    let comments = json!([{"path": "src/mill.rs", "position": position, "body": "Still there"}]);
    assert_eq!(forge.writes(), [review("comment", "", LATER, comments)]);
}

/// Two lines read as its own did: it goes to neither, and its reader is told.
#[test]
fn a_comment_whose_place_is_in_doubt_is_held() {
    let (mut forge, said) = plain_then();
    add(&mut forge, "turn(mill)", "Which one?");
    push(&mut forge);
    // Its number is the other one's now.
    let twice = "@@ -10,3 +10,6 @@ fn turn() {\n     let wind = 3;\n-    let mill = wind;\n\
                 +    let mill = wind * 3;\n+    turn(mill);\n+    let mill = wind * 2;\n\
                 +    turn(mill);\n     done();\n";
    let twice = page(&patch_of("src/mill.rs", twice)).to_string();
    say(&said, (200, twice));
    load(&mut forge);
    forge.read_diffs();
    let left = "Conversations not on the current diff (1)";
    assert!(forge.shows(left), "{:?}", forge.client.texts());
    forge.client.click(left);
    let card = "Other lines read as its own did. Written on 0123456";
    assert!(forge.mentions(card), "{:?}", forge.client.texts());
    go_to_review(&mut forge, 1);
    let held = "Other lines read as those of 1 comment did, so its place is in doubt. Discard it, \
                or write it again on the lines of now.";
    assert!(forge.shows(held), "{:?}", forge.client.texts());
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), []);
}

/// The forge does not send the file any more: nothing says that its lines are gone.
#[test]
fn a_comment_whose_file_is_not_sent_any_more_is_held() {
    let (mut forge, said) = plain_then();
    add(&mut forge, "turn(mill)", "Mine");
    add(&mut forge, "done()", "Mine too");
    push(&mut forge);
    let mut withheld = page(&patch_of("src/mill.rs", ""));
    withheld["omittedFileStats"] = json!([{"path": "src/mill.rs", "additions": 9_000}]);
    say(&said, (200, withheld.to_string()));
    load(&mut forge);
    forge.read_diffs();
    forge
        .client
        .click("Conversations not on the current diff (2)");
    let card = "Its lines are not in what is read here. Written on 0123456";
    assert!(forge.mentions(card), "{:?}", forge.client.texts());
    go_to_review(&mut forge, 2);
    let held = "The lines of 2 comments are not in what is read here. Discard them, or write them \
                on GitHub.";
    assert!(forge.shows(held), "{:?}", forge.client.texts());
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), []);
}

/// The same commit against another base: the lines chosen were of the file as it was.
#[test]
fn the_lines_chosen_go_with_their_file() {
    let (mut forge, said) = plain_then();
    choose(&mut forge, "turn(mill)");
    forge.client.type_text("Half a");
    say(&said, moved());
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.read_diffs();
    assert!(forge.mentions("// B"), "{:?}", forge.client.texts());
    assert!(!forge.client.has_named(FIELD) && !forge.shows("Add to review"));
    // Its words are kept for the next lines.
    choose(&mut forge, "turn(mill)");
    assert!(forge.shows("Half a") && forge.shows("Line 14 of src/mill.rs"));
}

/// A file that the host withheld would come as the new commits have it, among the old ones.
#[test]
fn a_file_is_not_read_on_its_own_among_the_old_ones() {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    let mut withheld = page(&(patch_of("src/mill.rs", HUNK) + &patch_of("huge.rs", "")));
    withheld["withheldFilesReadable"] = json!(true);
    withheld["omittedFileStats"] = json!([{"path": "huge.rs", "additions": 9_000}]);
    let said = Arc::new(Mutex::new((200, withheld.to_string())));
    let answers = said.clone();
    let diffs = Diffs::say(&mut forge, move |_| Some(answers.lock().unwrap().clone()));
    forge.open_code();
    forge.client.click_named("huge.rs");
    assert!(
        !forge
            .client
            .named("Load diff")
            .accesskit_node()
            .is_disabled()
    );
    push(&mut forge);
    say(&said, (502, String::new()));
    load(&mut forge);
    forge.read_diffs();
    diffs.asked();
    assert!(forge.mentions("no line can be chosen"));
    assert!(
        forge
            .client
            .named("Load diff")
            .accesskit_node()
            .is_disabled()
    );
    forge.client.click("Load diff");
    forge.read_diffs();
    assert_eq!(diffs.asked(), Vec::<Value>::new());
}
