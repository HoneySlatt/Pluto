//! What is kept with a pull request, on its page: what is asked and when, what opens, what a
//! stranger's name and text may do, and the states of the tab.

use eframe::egui::{Key, Vec2};

use super::diffs::small;
use super::fake::*;
use super::*;
use crate::ui::settings_parts::testing::Sent;

const SIZE: Vec2 = Vec2::new(1440.0, 900.0);
const AT: &str = "2026-12-02T10:00:00Z";
/// What the forge calls the places of those of number 12.
const HOME: &str = "https://github.com/ada/engine/pull/12/artifacts";

fn artifact(number: u64, name: &str, own: Value) -> Value {
    let all = json!({"number": number, "name": name, "author": "ada", "commitSha": SHA,
        "markdown": null, "updatedAt": AT});
    with(all, own)
}

/// A text, a page of HTML, and one that does not open here.
fn three() -> Vec<Value> {
    vec![
        artifact(1, "Report", json!({"markdown": "The mill **turns**."})),
        artifact(
            2,
            "Coverage",
            json!({"html": "<h1>89%</h1>\n<script>alert(1)</script>"}),
        ),
        artifact(3, "Traces", json!({"author": null})),
    ]
}

fn forge_with(kept: Vec<Value>) -> Forge {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    let _ = diffs::Diffs::always(&mut forge, small());
    forge.kept = kept;
    forge
}

impl Forge {
    /// Opens number 12 at its Artifacts tab.
    fn open_artifacts(&mut self) {
        self.open(12);
        self.asked();
        self.client.click("Artifacts");
        self.client.steps(2);
        self.serve();
        self.client.steps(2);
    }

    /// What was asked about them since the last look, without which pull request it is for.
    fn asked_of_artifacts(&mut self) -> Vec<Value> {
        let asked = self.asked().into_iter().filter_map(|one| match one {
            Sent::Request("pullRequests.artifacts", _, mut payload) => {
                let own = payload.as_object_mut().expect("a payload");
                let place = ["projectId", "host", "repository", "number"];
                let place = place.map(|key| own.remove(key).expect("its place"));
                assert_eq!(
                    place,
                    [
                        json!(PROJECT),
                        json!("github.com"),
                        json!("ada/engine"),
                        json!(12)
                    ]
                );
                Some(payload)
            }
            _ => None,
        });
        asked.collect()
    }
}

fn page(number: u64) -> Value {
    json!({"page": number, "headSha": SHA})
}

fn source_of(number: u64, at: &str) -> Value {
    with(
        page(1),
        json!({"html": {"number": number, "updatedAt": at}}),
    )
}

#[test]
fn nothing_of_them_is_asked_before_the_tab_and_the_press() {
    let mut forge = forge_with(three());
    forge.open(12);
    assert!(forge.shows("Artifacts"));
    assert_eq!(forge.asked_of_artifacts(), [] as [Value; 0]);
    forge.client.click("Artifacts");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [page(1)]);
    for words in ["Report", "Coverage", "Traces", "@ada", "0123456"] {
        assert!(forge.shows(words), "{words}: {:?}", forge.client.texts());
    }
    // What the list brought shows once its row is pressed.
    assert!(!forge.mentions("turns"));
    forge.client.click("Report");
    forge.client.steps(2);
    assert!(forge.mentions("turns"));
    assert_eq!(forge.asked_of_artifacts(), [] as [Value; 0]);

    // The source of a page of HTML is asked by the press on it, once. It is text: nothing runs it.
    forge.client.click("Coverage");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [source_of(2, AT)]);
    forge.client.steps(2);
    assert!(forge.shows("<h1>89%</h1>") && forge.shows("<script>alert(1)</script>"));
    assert!(!forge.mentions("turns"), "one is open at a time");
    forge.client.click("Coverage");
    forge.client.steps(2);
    assert!(!forge.mentions("89%"));
    forge.client.click("Coverage");
    forge.client.steps(2);
    assert!(forge.shows("<h1>89%</h1>"));
    assert_eq!(forge.asked_of_artifacts(), [] as [Value; 0], "it is kept");
    assert!(forge.browsed().is_empty() && forge.client.commands().is_empty());

    // The one that does not open here leads to its forge, as an open one may.
    forge.client.click("Traces");
    forge.client.click_named("Open on GitHub");
    assert_eq!(forge.browsed(), [format!("{HOME}/3"), format!("{HOME}/2")]);
}

/// Pages of five, each asked when the reader goes to it.
#[test]
fn the_pages_are_asked_one_at_a_time() {
    let text = |number: u64| {
        artifact(
            number,
            &format!("Report {number}"),
            json!({"markdown": "Well."}),
        )
    };
    let mut forge = forge_with((1..=7).map(text).collect());
    forge.open_artifacts();
    assert_eq!(forge.asked_of_artifacts(), [page(1)]);
    assert!(forge.shows("Report 5") && !forge.shows("Report 6"));
    // There is none before the first.
    forge.client.click("Previous");
    assert_eq!(forge.asked_of_artifacts(), [] as [Value; 0]);
    forge.slow = vec!["pullRequests.artifacts"];
    forge.client.click("Next");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [page(2)]);
    assert!(!forge.shows("Report 1"), "it is another page's");
    assert!(forge.client.has_named("Loading artifacts…"));
    forge.arrive(false);
    forge.client.steps(2);
    assert!(forge.shows("Report 7") && !forge.shows("Report 5"));
    forge.client.click("Next");
    assert_eq!(
        forge.asked_of_artifacts(),
        [] as [Value; 0],
        "it is the last one"
    );
    forge.client.click("Previous");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [page(1)]);
}

/// Those of the commit that is read show, whatever was pushed since; the later one has its own.
#[test]
fn they_are_those_of_the_commit_that_is_read() {
    let text = |number: u64| {
        artifact(
            number,
            &format!("Report {number}"),
            json!({"markdown": "Well."}),
        )
    };
    let mut forge = forge_with((1..=7).map(text).collect());
    forge.open_artifacts();
    forge.client.click("Next");
    forge.client.steps(2);
    forge.serve();
    forge.client.steps(2);
    forge.client.click("Report 7");
    forge.asked();
    let later = "fedcba9876543210fedcba9876543210fedcba98";
    forge.change(json!({"headSha": later, "updatedAt": "2026-12-03T10:00:00Z"}));
    forge.read_again();
    assert_eq!(forge.asked_of_artifacts(), [] as [Value; 0]);
    assert!(forge.mentions("Report 7"));
    forge.client.click("Load new commits");
    forge.client.steps(2);
    forge.serve();
    forge.client.steps(3);
    let own = json!({"page": 1, "headSha": later});
    assert_eq!(
        forge.asked_of_artifacts(),
        [own],
        "nothing of the one that is left"
    );
    assert!(
        forge.shows("Report 1") && !forge.mentions("Well."),
        "nothing is open"
    );
}

/// The later commits could not be read: those of the one that is still read are not waited for.
#[test]
fn they_show_when_the_later_commits_cannot_be_read() {
    let mut forge = forge_with(three());
    forge.open(12);
    let later = "fedcba9876543210fedcba9876543210fedcba98";
    forge.change(json!({"headSha": later, "updatedAt": "2026-12-03T10:00:00Z"}));
    forge.read_again();
    let refused = "GitHub is not answering.".to_owned();
    forge.refuses.insert("pullRequests.activity", refused);
    forge.client.click("Load new commits");
    forge.client.steps(2);
    forge.asked();
    forge.client.click("Artifacts");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [page(1)]);
    forge.client.steps(2);
    assert!(forge.shows("Report"));
}

#[test]
fn a_forge_without_them_has_no_tab() {
    for kind in [Kind::GitLab, Kind::Forgejo] {
        let mut forge = Forge::acting(kind, SIZE);
        forge.open(12);
        assert!(
            forge.shows("Timeline") && !forge.shows("Artifacts"),
            "{kind:?}"
        );
    }
    // The server in daily use says nothing of them.
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.open(12);
    assert!(forge.shows("Timeline") && !forge.shows("Artifacts"));
    assert_eq!(forge.asked_of_artifacts(), [] as [Value; 0]);
}

#[test]
fn a_revision_without_any_says_so() {
    let mut forge = forge_with(Vec::new());
    forge.open_artifacts();
    assert!(forge.shows("No artifacts for this revision"));
    assert!(forge.client.has_named("No artifacts for this revision"));
    assert!(!forge.shows("Next") && !forge.shows("Previous"));
}

#[test]
fn what_could_not_be_read_is_asked_again_by_a_press() {
    let mut forge = forge_with(three());
    let refused = "GitHub is not answering.".to_owned();
    forge
        .refuses
        .insert("pullRequests.artifacts", refused.clone());
    forge.open_artifacts();
    assert!(forge.shows("Could not load artifacts") && forge.mentions(&refused));
    forge.client.steps(5);
    assert_eq!(
        forge.asked_of_artifacts(),
        [page(1)],
        "it is not asked by itself"
    );
    forge.refuses.clear();
    forge.client.click("Retry");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [page(1)]);
    forge.client.steps(2);
    // Then a source.
    forge
        .refuses
        .insert("pullRequests.artifacts", refused.clone());
    forge.client.click("Coverage");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [source_of(2, AT)]);
    forge.client.steps(2);
    let said = format!("Could not load its source. {refused}");
    assert!(forge.shows(&said), "{:?}", forge.client.texts());
    forge.refuses.clear();
    forge.client.click("Retry");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [source_of(2, AT)]);
    forge.client.steps(2);
    assert!(forge.shows("<h1>89%</h1>"));
}

/// A later version of what is open was not pressed: it is offered, not fetched.
#[test]
fn a_source_that_changed_waits_for_a_press() {
    let mut forge = forge_with(three());
    forge.open_artifacts();
    forge.client.click("Coverage");
    forge.client.steps(2);
    forge.asked();
    forge.client.steps(2);
    let later = "2026-12-03T11:00:00Z";
    forge.kept[1] = with(
        forge.kept[1].clone(),
        json!({"updatedAt": later, "html": "<h1>91%</h1>"}),
    );
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [page(1)]);
    forge.client.steps(2);
    assert!(!forge.mentions("89%") && !forge.mentions("91%"));
    forge.client.click("Load source");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [source_of(2, later)]);
    forge.client.steps(2);
    assert!(forge.shows("<h1>91%</h1>"));
}

#[test]
fn a_source_on_its_way_when_the_connection_goes_waits_for_a_press() {
    let mut forge = forge_with(three());
    forge.open_artifacts();
    forge.slow = vec!["pullRequests.artifacts"];
    forge.client.click("Coverage");
    forge.client.steps(2);
    forge.asked();
    assert!(forge.client.has_named("Loading its source…"));
    forge.client.lose_connection();
    assert!(forge.shows("Not connected. Its source is not here."));
    assert!(forge.shows("Report"), "what was read stays");
    forge.waiting.clear();
    forge.slow.clear();
    forge.client.reconnect();
    assert_eq!(forge.asked_of_artifacts(), [] as [Value; 0]);
    forge.client.click("Load source");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [source_of(2, AT)]);
    // Another server knows nothing of what this one said.
    forge.app().forget_pull_requests();
    forge.client.steps(2);
    forge.serve();
    forge.client.steps(2);
    assert!(!forge.mentions("89%") && !forge.shows("Coverage"));
}

/// A name and a text are a stranger's: neither is an address, an instruction or a command.
#[test]
fn a_stranger_s_artifact_does_nothing_by_itself() {
    let name = "../../etc/passwd\u{202e}\nrm -rf ~";
    let text = "[/etc/passwd](/etc/passwd) @thread:other\n\n\
        ![pixel](https://evil.example/pixel.png)\n\n[it](https://evil.example/x)";
    let html = "<img src=\"https://evil.example/2.png\">\n<script src=x></script>";
    let mut forge = forge_with(vec![
        artifact(
            1,
            name,
            json!({"markdown": text, "author": "ada\u{200b}", "commitSha": "; rm"}),
        ),
        artifact(2, "", json!({"html": html})),
        artifact(3, &format!("{name} too"), json!({})),
    ]);
    forge.open_artifacts();
    let shown = |forge: &Forge| {
        let texts = forge.client.texts().into_iter().map(|(text, _)| text);
        let rows = texts.filter(|text| text.contains("passwd"));
        rows.collect::<Vec<String>>()
    };
    let rows = shown(&forge);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(!rows[0].contains(['\n', '\u{202e}']), "{rows:?}");
    forge.client.click(&rows[0]);
    forge.client.steps(2);
    let waits = "Load image from evil.example · pixel";
    assert!(forge.client.has_named(waits), "it waits for a click");
    // A path of this machine, or the name of a thread, leads nowhere.
    let texts = forge.client.texts();
    let link = texts
        .iter()
        .find(|(text, _)| text.starts_with("/etc/passwd"));
    let start = link.expect("its first words").1.left_top();
    forge.client.click_at(start + egui::Vec2::new(20.0, 8.0));
    assert_eq!(forge.app().panel().tabs.len(), 1, "no file opened");
    assert_eq!(forge.browsed(), Vec::<String>::new());
    forge.client.click("Untitled artifact");
    forge.client.steps(2);
    forge.serve();
    forge.client.steps(2);
    assert!(forge.shows("<img src=\"https://evil.example/2.png\">"));
    assert!(!forge.client.has_named(waits));
    // Its own number alone makes the address.
    forge.client.click(&rows[1]);
    forge.client.steps(1);
    forge.asked();
    assert_eq!(forge.browsed(), [format!("{HOME}/3")]);
    assert!(forge.client.commands().is_empty() && forge.writes().is_empty());
    assert_eq!(forge.app().panel().tabs.len(), 1, "no file opened");
}

/// What is out of view of a long source costs nothing, and one line may be the whole of it.
#[test]
fn a_huge_source_is_drawn_by_its_part_in_view() {
    let long = format!("<p>{}</p>", "x".repeat(300_000));
    let html = format!("{long}\n{}", "<i>a line</i>\n".repeat(120_000));
    let mut forge = forge_with(vec![artifact(2, "Coverage", json!({"html": html}))]);
    forge.open_artifacts();
    forge.client.click("Coverage");
    forge.client.steps(2);
    forge.serve();
    forge.client.steps(3);
    assert!(forge.mentions("<p>xxx"));
    assert!(forge.shows("This line goes on. Copy the source to have it whole."));
    let drawn = forge.client.texts();
    assert!(drawn.len() < 400, "{} texts", drawn.len());
    let longest = drawn.iter().map(|(text, _)| text.len()).max();
    assert!(longest < Some(3_000), "{longest:?}");
    let placed = in_view::count_placed(&forge.client.harness.ctx);
    assert!(placed < 300, "{placed} cells");
    // Its end is there, and says that there is more.
    forge.client.press(Key::End);
    forge.client.steps(4);
    let words = "Only the first 100000 lines show. Copy the source to have them all.";
    assert!(forge.shows(words), "{:?}", forge.client.texts());
}

/// The one that was open above closes: what was pressed does not run away from the pointer.
#[test]
fn the_one_that_is_pressed_stays_in_place() {
    let long = "A paragraph of it.\n\n".repeat(150);
    let mut kept = three();
    kept[0]["markdown"] = json!(long);
    kept[1] = artifact(2, "Coverage", json!({ "markdown": long }));
    // Low enough for the row to be higher than it is when nothing is scrolled.
    let mut forge = Forge::acting(Kind::GitHub, Vec2::new(1440.0, 440.0));
    forge.kept = kept;
    forge.open_artifacts();
    forge.client.click("Report");
    forge.client.steps(2);
    forge.client.press(Key::End);
    forge.client.steps(4);
    let place = |forge: &Forge, name: &str| forge.client.named(name).rect().top();
    let before = place(&forge, "Coverage");
    assert!(place(&forge, "Report") < 0.0 && before > 150.0, "{before}");
    forge.client.click("Coverage");
    forge.client.steps(3);
    assert!(forge.mentions("A paragraph of it."));
    let after = place(&forge, "Coverage");
    assert!((after - before).abs() < 2.0, "{before} then {after}");
}

#[test]
fn the_keyboard_opens_one_and_goes_through_the_pages() {
    let mut kept = three();
    kept.extend((4..=6).map(|number| artifact(number, &format!("More {number}"), json!({}))));
    let mut forge = forge_with(kept);
    forge.open_artifacts();
    forge.asked();
    forge.enter_on("Coverage");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [source_of(2, AT)]);
    forge.client.steps(2);
    forge.enter_on("Copy source");
    forge.client.steps(1);
    assert!(forge.client.has_named("Source copied"));
    forge.enter_on("Open on GitHub");
    assert_eq!(forge.browsed(), [format!("{HOME}/2")]);
    forge.enter_on("Open Traces on GitHub");
    assert_eq!(forge.browsed(), [format!("{HOME}/3")]);
    forge.enter_on("Next");
    forge.client.steps(2);
    assert_eq!(forge.asked_of_artifacts(), [page(2)]);
}

/// With pictures, for whoever wants to look: `PLUTO_SETTINGS_SNAPSHOT_DIR` names where.
#[test]
fn the_artifacts_are_drawn_at_every_width() {
    let html = "<!doctype html>\n<title>Coverage</title>\n<table>\n  <tr><td>src/mill.rs</td>\
        <td class=\"high\" style=\"background: linear-gradient(90deg, #1a7f37 89%, #cf222e 89%)\">\
        89%</td></tr>\n</table>";
    let mut kept = three();
    let long = "What the mill does when the wind turns while its sails are being mended";
    let text = "## All well\n\nThe mill **turns**, [as it did](https://example.org/).\n\n\
        | Wind | Turns |\n|---|---|\n| North | 12 |\n| South | 9 |";
    kept[0] = artifact(1, long, json!({"markdown": text}));
    kept[1]["html"] = json!(html);
    kept.extend((4..=6).map(|number| artifact(number, &format!("More {number}"), json!({}))));
    if std::env::var("PLUTO_SETTINGS_SNAPSHOT_DIR").is_ok() {
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    for width in [360.0, 720.0, 1440.0] {
        let mut forge = Forge::acting(Kind::GitHub, Vec2::new(width, 900.0));
        forge.kept = kept.clone();
        forge.open_artifacts();
        forge.client.picture("artifacts-list");
        let row = forge.client.named(long).rect().center();
        forge.client.click_at(row);
        forge.client.steps(2);
        forge.client.picture("artifacts-text");
        forge.client.click("Coverage");
        forge.client.steps(2);
        forge.serve();
        forge.client.steps(2);
        forge.client.picture("artifacts-source");
        assert!(forge.mentions("linear-gradient"), "{width}");
        forge.kept.clear();
        forge.app().prs.views.clear();
        forge.app().prs.cache.forget();
        forge.client.steps(2);
        forge.serve();
        forge.client.steps(2);
        forge.client.click("Artifacts");
        forge.client.steps(2);
        forge.serve();
        forge.client.steps(2);
        assert!(forge.shows("No artifacts for this revision"), "{width}");
        forge.client.picture("artifacts-none");
    }
}
