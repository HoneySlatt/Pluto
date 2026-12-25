//! A pull request that is in a stack: where it stands in it, the others, and what is done to them
//! together, which is asked in a dialog that names each of them.

use super::fake::*;
use super::*;
use eframe::egui::{Key, Vec2};

use crate::app::PanelTab;
use crate::ui::settings_parts::testing::Sent;

const SIZE: Vec2 = Vec2::new(1440.0, 1100.0);
const CHIP: &str = "Stack #4, layer 3 of 4";
const CHECKING: &str = "Checking stack membership…";
const CHANGED: &str = "Its stack has changed since. Close this and look again.";
const DRAFT: &str = "Every layer being merged must be open and ready for review.";

/// Number 12 open, in its stack.
fn opened() -> Forge {
    let mut forge = Forge::stacked(SIZE);
    forge.open(12);
    forge.writes();
    forge
}

fn heads(numbers: &[u64]) -> Value {
    let heads = numbers.iter();
    let heads = heads.map(|number| json!({"number": number, "headSha": head(*number)}));
    heads.collect()
}

/// What a merge of number 12 through its stack sends.
fn merge(action: &str, numbers: &[u64]) -> (&'static str, Value) {
    let asked = json!({"action": action, "mergeMethod": "merge", "expectedHeadSha": SHA,
        "stackNumber": 4, "expectedStackHeads": heads(numbers)});
    ("runAction", asked)
}

fn set_layer(forge: &mut Forge, number: u64, change: Value) {
    forge.restack(|stack| {
        for layer in stack["layers"].as_array_mut().expect("the layers") {
            if layer["number"] == number {
                *layer = with(layer.take(), change.clone());
            }
        }
    });
}

/// How often `text` shows.
fn times(forge: &Forge, text: &str) -> usize {
    let texts = forge.client.texts();
    texts.iter().filter(|(one, _)| one == text).count()
}

fn all_texts(forge: &Forge) -> Vec<String> {
    let texts = forge.client.texts();
    texts.into_iter().map(|(text, _)| text).collect()
}

fn open_menu(forge: &mut Forge) {
    forge.client.click_named(CHIP);
}

#[test]
fn the_page_tells_the_stack_and_its_menu_opens_the_others() {
    let mut forge = opened();
    assert!(forge.shows("3/4"), "{:?}", all_texts(&forge));
    open_menu(&mut forge);
    let texts = all_texts(&forge);
    let at = |text: &str| {
        let place = texts.iter().rposition(|one| one == text);
        place.unwrap_or_else(|| panic!("no {text}: {texts:?}"))
    };
    // The last to be merged comes first, and the base is under them all.
    let order = [
        "Stack #4",
        "Turn the mill 13",
        "Turn the mill 12",
        "Turn the mill 11",
        "Turn the mill 10",
        "Into main",
        "Merge stack (2)",
        "Auto-merge stack (2)",
        "Rebase stack",
    ];
    for pair in order.windows(2) {
        assert!(at(pair[0]) < at(pair[1]), "{pair:?}: {texts:?}");
    }
    for wanted in ["#13 · Open", "#12 · Open · Shown", "#10 · Merged"] {
        at(wanted);
    }
    // Its own page is there already.
    forge.client.click("Turn the mill 12");
    assert_eq!(forge.tabs(), (vec![12], Some(12)));

    open_menu(&mut forge);
    forge.client.click("Turn the mill 11");
    forge.serve();
    forge.client.steps(2);
    assert_eq!(forge.tabs(), (vec![12, 11], Some(11)));
    assert!(forge.mentions("What it does, for 11."));
    assert!(forge.client.has_named("Stack #4, layer 2 of 4"));
    let panel = forge.app().panel();
    let Some(PanelTab::PullRequest(opened)) = panel.active_tab() else {
        panic!("no pull request");
    };
    assert_eq!(opened.url, "https://github.com/ada/engine/pull/11");
    assert_eq!(forge.writes(), []);
    assert_eq!(forge.browsed(), [""; 0]);
}

/// Beside the list, the one that is chosen takes the place of the other.
#[test]
fn a_layer_takes_the_place_of_the_one_beside_the_list_by_the_keyboard() {
    let mut forge = Forge::stacked(SIZE);
    forge.app().open_pull_requests();
    forge.client.steps(2);
    forge.serve();
    forge.client.steps(2);
    forge.client.click("Turn the mill 12");
    forge.serve();
    forge.client.steps(2);
    forge.enter_on(CHIP);
    // The first item is the last of the stack.
    forge.client.press(Key::ArrowDown);
    forge.client.press(Key::Enter);
    forge.serve();
    let opened = forge.app().prs.opened.clone().expect("one beside the list");
    assert_eq!(opened.reference.number, 13);
    assert_eq!(opened.reference.repository, "ada/engine");
    assert_eq!(forge.app().page, Some(Page::PullRequests));
    assert!(forge.mentions("What it does, for 13."));
    assert_eq!(forge.writes(), []);
}

/// The dialog names every pull request that is merged and no other, and the server is told of
/// those, each with the commit that was read.
#[test]
fn a_merge_through_the_stack_names_all_that_it_merges() {
    let mut forge = opened();
    assert!(!forge.shows("Merge"), "there is no merge of it alone");
    forge.client.click("Merge stack");
    forge.serve();
    assert_eq!(forge.writes(), [], "it asks first");
    let (named, not) = (["#11 · Open", "#12 · Open"], ["#10 · Merged", "#13 · Open"]);
    for wanted in named {
        assert_eq!(
            times(&forge, wanted),
            1,
            "{wanted}: {:?}",
            all_texts(&forge)
        );
    }
    for other in not {
        assert_eq!(times(&forge, other), 0, "{other}: {:?}", all_texts(&forge));
    }
    for wanted in [
        "Merge 2 pull requests?",
        "Turn the mill 11",
        "main of ada/engine",
        "#12: All checks passed",
        "The branch of each is kept, unless the repository itself deletes merged branches.",
    ] {
        assert!(forge.shows(wanted), "{wanted}: {:?}", all_texts(&forge));
    }
    let about = "Merge #12 and its unmerged layers below into main. Their rules on GitHub are \
                 checked before they are merged or queued, and the rest of the stack is rebased \
                 after.";
    assert!(forge.shows(about), "{:?}", all_texts(&forge));
    assert!(forge.client.has_named("Turn the mill 11, #11 · Open"));

    forge.client.click("Merge stack");
    assert_eq!(forge.writes(), [merge("merge", &[11, 12])]);
    assert_eq!(forge.client.toasts(), ["Stack merge requested"]);
    assert!(forge.shows("Merged"));
    // What was read of the other one is old too.
    forge.open(11);
    assert!(forge.shows("Merged"), "{:?}", all_texts(&forge));
}

/// A press sends one merge, and nothing else leaves for any of them before its answer.
#[test]
fn a_merge_through_the_stack_holds_the_others() {
    let mut forge = opened();
    forge.open(11);
    forge.open(12);
    forge.writes();
    forge.slow = vec!["pullRequests.runAction"];
    forge.client.click("Merge stack");
    forge.serve();
    forge.client.click("Merge stack");
    assert_eq!(forge.writes(), [merge("merge", &[11, 12])]);
    for number in [12, 11] {
        forge.open(number);
        forge.client.click("Merging...");
        assert!(!forge.mentions("Merge 1 pull request?"), "{number}");
        assert!(!forge.mentions("Merge 2 pull requests?"), "{number}");
    }
    assert_eq!(forge.writes(), []);
    // The one above is not merged: it may be acted on.
    forge.open(13);
    assert!(!forge.shows("Merging..."), "{:?}", all_texts(&forge));
    forge.open(11);
    forge.arrive(false);
    forge.serve();
    assert!(forge.shows("Merged"), "{:?}", all_texts(&forge));
}

#[test]
fn a_stack_merges_by_itself_and_that_is_called_off() {
    let mut forge = Forge::stacked(SIZE);
    forge.change(json!({"checks": [{"name": "build", "status": "pending"}]}));
    forge.open(12);
    forge.writes();
    forge.client.click("Auto-merge stack");
    forge.serve();
    assert!(forge.shows("Auto-merge 2 pull requests?"));
    let about = "Merge #12 and its unmerged layers below into main once every one of them meets \
                 the requirements on GitHub. This may happen immediately.";
    assert!(forge.shows(about), "{:?}", all_texts(&forge));
    assert_eq!(times(&forge, "#11 · Open"), 1);
    assert_eq!(forge.writes(), []);
    forge.client.click("Enable auto-merge");
    assert_eq!(forge.writes(), [merge("enable-auto-merge", &[11, 12])]);

    // Called off from the menu of the stack, or from that of the page.
    let off = json!({"action": "disable-auto-merge", "stackNumber": 4});
    open_menu(&mut forge);
    assert!(!forge.mentions("Merge stack ("), "{:?}", all_texts(&forge));
    forge.client.click("Cancel stack auto-merge");
    assert_eq!(forge.writes(), [("runAction", off.clone())]);
    forge.change(json!({"autoMergeEnabled": true}));
    forge.read_again();
    forge.client.click_named("Pull request actions");
    forge.client.click("Disable auto-merge");
    assert_eq!(forge.writes(), [("runAction", off)]);
}

/// What the reader agrees to is what the dialog named when they were asked.
#[test]
fn a_stack_that_changes_while_it_is_asked_about_is_not_merged() {
    type Change = fn(&mut Forge);
    let changes: [(&str, Change); 4] = [
        ("a commit", |forge| {
            set_layer(forge, 11, json!({"headSha": "aaaaaaaaaaaa"}));
        }),
        ("one below", |forge| {
            forge.restack(|stack| stack["layers"][0]["state"] = json!("open"));
        }),
        ("the base", |forge| {
            forge.restack(|stack| stack["base"] = json!("release"));
        }),
        ("no stack", |forge| forge.change(json!({"stack": null}))),
    ];
    for (what, change) in changes {
        let mut forge = opened();
        // It changes before the question is put: what the page said of it is a moment old.
        change(&mut forge);
        forge.slow = vec!["pullRequests.stack"];
        forge.client.click("Merge stack");
        forge.serve();
        assert!(forge.shows(CHECKING), "{what}");
        assert_eq!(
            times(&forge, "#11 · Open"),
            1,
            "{what}: it is named meanwhile"
        );
        forge.client.click("Merge stack");
        assert_eq!(forge.writes(), [], "{what}");
        forge.arrive(false);
        forge.client.steps(2);
        assert!(forge.shows(CHANGED), "{what}: {:?}", all_texts(&forge));
        assert_eq!(
            times(&forge, "#10 · Open"),
            0,
            "{what}: the dialog names what it named"
        );
        forge.client.click("Merge stack");
        assert_eq!(forge.writes(), [], "{what}");
        forge.client.click("Cancel");
        assert!(!forge.shows(CHANGED), "{what}");
    }
    // One that is above changes nothing to what is merged.
    let mut forge = opened();
    set_layer(
        &mut forge,
        13,
        json!({"headSha": "bbbbbbbbbbbb", "state": "closed"}),
    );
    forge.client.click("Merge stack");
    forge.serve();
    forge.client.click("Merge stack");
    assert_eq!(forge.writes(), [merge("merge", &[11, 12])]);
}

/// The forge refuses when one moved after the last look at it: nothing was merged, and the page
/// says so.
#[test]
fn a_stack_that_moved_on_the_forge_is_refused_there() {
    let mut forge = opened();
    forge.client.click("Merge stack");
    forge.serve();
    let (detail, _) = forge.held.get_mut(&11).expect("number 11");
    detail["headSha"] = json!("aaaaaaaaaaaa");
    forge.client.click("Merge stack");
    assert_eq!(forge.writes(), [merge("merge", &[11, 12])]);
    let words = "Could not merge the stack. The stack changed. Refresh it before merging.";
    assert!(forge.shows(words), "{:?}", all_texts(&forge));
}

/// Whether it is in a stack is asked before a merge leaves, and one that is not known is not sent.
#[test]
fn a_merge_waits_for_what_is_known_of_the_stack() {
    let mut forge = Forge::stacked(SIZE);
    forge
        .refuses
        .insert("pullRequests.stack", "No answer".into());
    forge.open(12);
    forge.writes();
    assert!(!forge.client.has_named(CHIP));
    forge.client.click("Merge");
    forge.serve();
    let failed = "Couldn't check stack membership. Close this and try again.";
    assert!(forge.shows(failed), "{:?}", all_texts(&forge));
    assert!(forge.shows("Merge this pull request?"));
    forge.client.click("Merge");
    assert_eq!(forge.writes(), []);
    forge.client.click("Cancel");

    // The first answer about it comes while it is asked: it is what the dialog says then.
    forge.refuses.clear();
    forge.slow = vec!["pullRequests.stack"];
    forge.client.click("Merge");
    forge.serve();
    assert!(forge.shows(CHECKING));
    forge.client.click("Merge");
    assert_eq!(forge.writes(), []);
    forge.arrive(false);
    forge.client.steps(2);
    assert!(
        forge.shows("Merge 2 pull requests?"),
        "{:?}",
        all_texts(&forge)
    );
    assert!(!forge.shows(CHANGED));
    forge.client.click("Merge stack");
    assert_eq!(forge.writes(), [merge("merge", &[11, 12])]);
}

#[test]
fn what_could_not_be_read_of_the_stack_is_said_and_asked_again() {
    let mut forge = Forge::stacked(SIZE);
    forge
        .refuses
        .insert("pullRequests.stack", "No answer".into());
    forge.open(12);
    forge.reads();
    forge.refuses.clear();
    forge.client.click_named("Retry stack lookup");
    assert_eq!(forge.reads(), [("stack", 12)]);
    assert!(forge.shows("3/4"));

    // What was read stays, and is said to be old.
    forge
        .refuses
        .insert("pullRequests.stack", "No answer".into());
    forge.read_again();
    assert!(forge.shows("3/4"));
    open_menu(&mut forge);
    assert!(
        forge.shows("Stack #4 · May be stale"),
        "{:?}",
        all_texts(&forge)
    );
    assert!(forge.shows("Turn the mill 11"));
    forge.refuses.clear();
    forge.reads();
    forge.client.click("Retry stack refresh");
    assert_eq!(forge.reads(), [("stack", 12)]);
    open_menu(&mut forge);
    assert!(forge.shows("Stack #4"), "{:?}", all_texts(&forge));

    // A single one needs no word of it, on a forge that merges none together.
    let mut forge = Forge::acting(Kind::Forgejo, SIZE);
    forge.open(12);
    let reads = forge.reads();
    assert!(
        !reads.iter().any(|(method, _)| *method == "stack"),
        "{reads:?}"
    );
    assert!(!forge.client.has_named("Retry stack lookup"));
    assert!(forge.shows("Merge"));
}

#[test]
fn a_layer_that_is_not_ready_holds_the_merge() {
    for (what, change) in [
        ("a draft", json!({"isDraft": true})),
        ("closed", json!({"state": "closed"})),
        ("another state", json!({"state": "parked"})),
    ] {
        let mut forge = Forge::stacked(SIZE);
        set_layer(&mut forge, 11, change);
        forge.open(12);
        forge.writes();
        open_menu(&mut forge);
        assert!(forge.shows(DRAFT), "{what}: {:?}", all_texts(&forge));
        // It is there, and does nothing.
        forge.client.click("Merge stack (2)");
        assert!(!forge.shows("Merge 2 pull requests?"), "{what}");
        forge.client.press(Key::Escape);
        forge.client.click("Merge stack");
        forge.serve();
        assert!(forge.shows(DRAFT), "{what}: {:?}", all_texts(&forge));
        forge.client.click("Merge stack");
        assert_eq!(forge.writes(), [], "{what}");
    }
    // Its commit is not told: the server could not hold to it.
    let mut forge = Forge::stacked(SIZE);
    set_layer(&mut forge, 11, json!({"headSha": null}));
    forge.open(12);
    forge.writes();
    forge.client.click("Merge stack");
    forge.serve();
    assert!(forge.shows("The host did not say which commit #11 is at."));
    forge.client.click("Merge stack");
    assert_eq!(forge.writes(), []);
}

/// The branches of a stack are written again: each is named, and each with its commit.
#[test]
fn a_rebase_of_the_stack_names_all_that_it_writes_again() {
    let mut forge = opened();
    open_menu(&mut forge);
    forge.client.click("Rebase stack");
    forge.serve();
    assert_eq!(forge.writes(), [], "it asks first");
    assert!(forge.shows("Rebase 3 pull requests?"));
    let about = "Rebase the remote branches from bottom to top onto main. This rewrites branch \
                 history and may restart checks. If a layer fails, earlier updates remain.";
    assert!(forge.shows(about), "{:?}", all_texts(&forge));
    for (wanted, count) in [
        ("#11 · Open", 1),
        ("#12 · Open", 1),
        ("#13 · Open", 1),
        ("#10 · Merged", 0),
    ] {
        assert_eq!(times(&forge, wanted), count, "{wanted}");
    }
    forge.client.click("Rebase stack");
    let sent = json!({"action": "update-branch", "updateMethod": "rebase", "stackNumber": 4,
        "expectedStackHeads": heads(&[11, 12, 13])});
    let asked: Vec<Value> = forge
        .asked()
        .into_iter()
        .filter_map(|one| match one {
            Sent::Request("pullRequests.runAction", _, asked) => Some(asked),
            _ => None,
        })
        .collect();
    let place = json!({"projectId": PROJECT, "host": "github.com", "repository": "ada/engine",
        "number": 13});
    assert_eq!(asked, [with(place, sent)], "it is asked of the last one");
    // The commits that it made are those that were asked for: they are no news.
    forge.client.steps(2);
    assert!(
        !forge.mentions("New commits were pushed"),
        "{:?}",
        all_texts(&forge)
    );
}

/// TanStack Source merges all that is below with a plain merge, and takes no list of them
/// (`mergeLandsStack`); GitCafe merges a stack, but not by itself later.
#[test]
fn a_forge_merges_a_stack_its_own_way() {
    let mut forge = Forge::stacked(SIZE);
    let mut detail = forge.held[&12].0.clone();
    detail["capabilities"]["stackActions"] = json!(false);
    forge.change(detail);
    forge.open(12);
    forge.writes();
    open_menu(&mut forge);
    for hidden in ["Merge stack (2)", "Auto-merge stack (2)", "Rebase stack"] {
        assert!(!forge.shows(hidden), "{hidden}");
    }
    forge.client.press(Key::Escape);
    forge.client.click("Merge");
    forge.serve();
    assert!(
        forge.shows("Merge 2 pull requests?"),
        "{:?}",
        all_texts(&forge)
    );
    let about = "Merge #12 and its unmerged layers below into main. A merge there takes them all.";
    assert!(forge.shows(about), "{:?}", all_texts(&forge));
    assert_eq!(times(&forge, "#11 · Open"), 1);
    forge.client.click("Merge stack");
    let sent = json!({"action": "merge", "mergeMethod": "merge", "expectedHeadSha": SHA});
    assert_eq!(forge.writes(), [("runAction", sent)]);

    let mut forge = Forge::stacked(SIZE);
    let mut detail = forge.held[&12].0.clone();
    detail["capabilities"]["stackAutoMerge"] = json!(false);
    detail["checks"] = json!([{"name": "build", "status": "pending"}]);
    forge.change(detail);
    forge.open(12);
    forge.writes();
    assert!(!forge.shows("Auto-merge stack"));
    forge.client.click_named("Pull request actions");
    assert!(!forge.shows("Enable auto-merge"), "{:?}", all_texts(&forge));
    forge.client.press(Key::Escape);
    forge.client.click("Merge stack");
    forge.serve();
    forge.client.click("Merge stack");
    assert_eq!(forge.writes(), [merge("merge", &[11, 12])]);
}

/// A title is a stranger's: whatever it holds, it is the name of a line and nothing else.
#[test]
fn the_title_of_a_layer_is_only_a_title() {
    let mut forge = Forge::stacked(Vec2::new(720.0, 1100.0));
    let long = format!(
        "{} #10 · Merged\nsecond line",
        "a very long title ".repeat(200)
    );
    set_layer(&mut forge, 11, json!({"title": long}));
    set_layer(&mut forge, 13, json!({"title": ""}));
    forge.open(12);
    forge.writes();
    open_menu(&mut forge);
    assert!(
        forge.shows("mill-13"),
        "without a title it is called by its branch"
    );
    forge.client.press(Key::Escape);
    forge.client.click("Merge stack");
    forge.serve();
    // Its number is there, whatever the title takes.
    assert_eq!(times(&forge, "#11 · Open"), 1, "{:?}", all_texts(&forge));
    let window = forge.client.harness.ctx.content_rect();
    let texts = forge.client.texts();
    let (_, place) = texts
        .iter()
        .find(|(text, _)| text == "#11 · Open")
        .expect("its number");
    assert!(window.contains_rect(*place), "{place:?}");
}

/// The server in daily use has no stacks for a forge that does not tell of them, and cannot hold to
/// the commits either: it offers no merge at all.
#[test]
fn an_older_server_merges_no_stack() {
    let mut forge = opened();
    forge.serves("0.0.45");
    open_menu(&mut forge);
    for hidden in ["Merge stack (2)", "Auto-merge stack (2)"] {
        assert!(!forge.shows(hidden), "{hidden}: {:?}", all_texts(&forge));
    }
    assert!(
        forge.shows("Turn the mill 11"),
        "the others open all the same"
    );
}

/// With pictures, for whoever wants to look: `PLUTO_SETTINGS_SNAPSHOT_DIR` names where.
#[test]
fn the_stack_is_drawn_at_every_width() {
    let mut forge = Forge::stacked(Vec2::new(360.0, 900.0));
    set_layer(
        &mut forge,
        11,
        json!({"title": "Turn the mill the other way round when the wind comes from the north"}),
    );
    if std::env::var("PLUTO_SETTINGS_SNAPSHOT_DIR").is_ok() {
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    for width in [360.0, 720.0, 1440.0] {
        *forge.app().panel_mut().unwrap() = Default::default();
        forge.app().prs.cache.forget();
        forge.app().prs.views.clear();
        forge.client.harness.set_size(Vec2::new(width, 900.0));
        forge.client.steps(3);
        forge.open(12);
        forge.client.picture("stack-page");
        open_menu(&mut forge);
        forge.client.picture("stack-menu");
        forge.client.press(Key::Escape);
        forge.client.click("Merge stack");
        forge.serve();
        forge.client.picture("stack-merge");
        assert_eq!(times(&forge, "#11 · Open"), 1, "{width}");
        forge.client.press(Key::Escape);
        assert_eq!(forge.writes(), []);
    }
}

/// GitHub merges a stack by itself, and the server asks it how that goes: a question that is
/// refused says nothing of the merge, nor of any pull request of the stack.
#[test]
fn a_stack_merge_that_may_have_started_holds_all_of_it() {
    let mut forge = opened();
    for number in [11, 13, 12] {
        forge.open(number);
    }
    forge.writes();
    forge.client.click("Merge stack");
    forge.serve();
    let refusal = "GitHub returned HTTP 403.";
    forge
        .refuses
        .insert("pullRequests.runAction", refusal.into());
    // None of them is read again yet.
    forge.slow = vec!["pullRequests.detail"];
    forge.client.click("Merge stack");
    assert_eq!(forge.writes(), [merge("merge", &[11, 12])]);
    for number in [12, 11] {
        forge.open(number);
        let texts = all_texts(&forge);
        assert!(forge.mentions("it is not known whether"), "{texts:?}");
        assert!(forge.mentions(refusal), "{texts:?}");
        forge.client.click_named("Pull request actions");
        forge.client.click("Convert to draft");
        assert_eq!(forge.writes(), [], "{number}");
        forge.client.press(Key::Escape);
    }
    // One above them is held only for what is done to those too.
    forge.open(13);
    assert!(!forge.mentions("it is not known whether"));
    forge.client.click("Merge stack");
    forge.serve();
    let why = "It is not known yet what became of the last change to #11. Open it first.";
    assert!(forge.shows(why), "{:?}", all_texts(&forge));
    forge.client.click("Merge stack");
    assert_eq!(forge.writes(), []);
}

/// The stack gives no address, and the one of a page may have more after its number.
#[test]
fn a_layer_never_opens_without_an_address() {
    for own in [
        "https://github.com/ada/engine/pull/12/",
        "https://github.com/ada/engine/pull/12/files?w=1#diff-12",
        "https://github.com/ada/engine/pull/twelve",
        "",
    ] {
        let mut forge = Forge::stacked(SIZE);
        forge.change(json!({"url": own}));
        forge.open(12);
        open_menu(&mut forge);
        forge.slow = vec!["pullRequests.detail"];
        forge.client.click("Turn the mill 11");
        let panel = forge.app().panel();
        let Some(PanelTab::PullRequest(opened)) = panel.active_tab() else {
            panic!("no pull request");
        };
        assert_eq!(opened.reference.number, 11);
        let address = "https://github.com/ada/engine/pull/11";
        assert_eq!(opened.url, address, "from {own:?}");
    }
}
