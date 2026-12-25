//! The list: what its rows say, what narrows it, its pages, and when it is read.

use std::time::{Duration, Instant};

use eframe::egui::{Key, Vec2};
use serde_json::{Value, json};

use super::fake::*;
use crate::ui::issues::{IssuesState, PAUSE};
use crate::ui::settings_parts::testing::Sent;

const SIZE: Vec2 = Vec2::new(1280.0, 800.0);

/// One that everything is said of.
fn whole() -> Value {
    with(
        entry(ENGINE, 12),
        json!({"title": "The mill\nstops <b>at night</b>", "commentCount": 42,
            "author": null,
            "labels": [{"name": "bug", "color": "d73a4a"}, {"name": "wind"}, {"name": "sails"},
                {"name": "night"}],
            "assignees": [{"login": "mary"}, {"login": "Émile"}]}),
    )
}

#[test]
fn a_row_says_what_a_tracker_says_of_an_issue() {
    let mut desk = Desk::new(SIZE);
    let closed = json!({"state": {"category": "closed", "name": "Closed",
        "closeReason": "not_planned"}});
    desk.held = vec![whole(), with(entry(MILL, 5), closed)];
    desk.app().issues.cache.narrow(Default::default());
    desk.open_page();
    // A title is one line, whatever is in it, and is no markup.
    assert!(desk.shows("The mill stops <b>at night</b>"));
    for words in ["#12", "ghost", "M", "É", "bug", "wind", "sails +1"] {
        assert!(desk.shows(words), "{words}: {:?}", desk.client.texts());
    }
    // Digits are drawn one by one.
    let drawn: String = desk.client.texts().into_iter().map(|one| one.0).collect();
    assert!(drawn.contains("42") && drawn.contains("d ago"), "{drawn}");
    // Who it is given to is an initial, as in the list of pull requests.
    assert!(!desk.shows("mary"));
    for words in ["GitHub", "· github.com · 1 project", "GitLab"] {
        assert!(desk.mentions(words), "{words}: {:?}", desk.client.texts());
    }
    assert!(
        desk.client
            .has_named("#12 The mill stops <b>at night</b>, Open")
    );

    // No room for the labels.
    desk.client.harness.set_size(Vec2::new(500.0, 800.0));
    desk.client.steps(3);
    assert!(desk.shows("#12") && !desk.shows("bug"));
}

#[test]
fn the_filters_say_what_the_trackers_are_asked() {
    let mut desk = Desk::new(SIZE);
    desk.held[0]["labels"] = json!([{"name": "bug", "color": "d73a4a"}]);
    desk.held[1]["assignees"] = json!([{"login": "mary"}]);
    desk.candidates = json!({"truncated": true,
        "labels": [{"name": "bug", "color": "d73a4a"}, {"name": "wind", "color": null}],
        "assignees": [{"id": "1", "login": "mary", "name": "Mary"}, {"id": "2", "login": "bob"}]});
    desk.open_page();
    let usual = json!({"state": "open", "involvement": "all"});
    assert_eq!(desk.listed(), usual);

    desk.client.click_named("Sort issues");
    desk.client.click("Newest");
    desk.client.steps(2);
    let newest = with(usual, json!({"sort": "created"}));
    assert_eq!(desk.listed(), newest);

    desk.client.click_named("Filters");
    // The labels and the people are read when the filters open, and only then.
    let read = desk.requests();
    let read: Vec<_> = read
        .iter()
        .map(|(method, asked)| (*method, &asked["scope"]))
        .collect();
    assert_eq!(
        read,
        [
            ("issues.candidates", &json!("ada/engine")),
            ("issues.candidates", &json!("ada/mill"))
        ]
    );
    desk.client.click_named("State, Open");
    desk.client.click_named("All");
    let all = with(newest, json!({"state": "all"}));
    assert_eq!(desk.listed(), all);
    // The list stays open, to choose again.
    desk.client.click_named("Back from State");
    desk.client.click_named("Labels, Any");
    assert!(desk.shows("More labels exist than are listed here."));
    desk.client.click_named("bug");
    let bugs = with(all.clone(), json!({"labels": ["bug"]}));
    assert_eq!(desk.listed(), bugs);
    assert_eq!(desk.rows(), ["#12"]);
    desk.client.click_named("bug");
    assert_eq!(desk.listed(), all);
    desk.client.click_named("Back from Labels");
    desk.client.click_named("Assignee, Anyone");
    desk.client.click_named("mary, Mary");
    let marys = with(all.clone(), json!({"assignee": "mary"}));
    assert_eq!(desk.listed(), marys);
    assert_eq!(desk.rows(), ["#13"]);
    desk.client.click_named("Back from Assignee");
    desk.client.click_named("Involvement, Everyone");
    desk.client.click_named("Assigned to me");
    let mine = with(marys, json!({"involvement": "assigned"}));
    assert_eq!(desk.listed(), mine);
    desk.client.click_named("Back from Involvement");
    desk.client.click_named("Projects, All projects");
    let folder = std::env::temp_dir().join(format!("pluto-issue-filters-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    desk.app().client_settings_path = Some(folder.join("settings.json"));
    desk.client.click_named("Mill");
    desk.app().file_writer.wait_idle();
    desk.app().client_settings_path = None;
    let saved = std::fs::read_to_string(folder.join("ui-state.json")).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let engines = with(mine, json!({"excludeProjectIds": [MILL]}));
    assert_eq!(desk.listed(), engines);
    desk.client.press(Key::Escape);
    desk.client.press(Key::Escape);
    // The state, the involvement, the projects and the person.
    assert!(desk.client.has_named("Filters, 4 set"));

    // What narrows the list is there the next time.
    let next = IssuesState::read(&serde_json::from_str(&saved).unwrap());
    assert_eq!(next.cache.filters(), desk.app().issues.cache.filters());
}

#[test]
fn a_person_is_asked_for_by_the_login_that_the_tracker_knows() {
    // What shows of it names what nobody sees, and is one line.
    let login = "mary\u{200B}  o'mill";
    let shown = pluto_core::forge::one_line(login);
    assert_ne!(shown, login);
    // The server takes no longer one (`IssueListInput`).
    let endless = "x".repeat(321);
    let mut desk = Desk::new(SIZE);
    desk.held[1]["assignees"] = json!([{"login": login}]);
    desk.candidates = json!({"truncated": false, "labels": [],
        "assignees": [{"id": "1", "login": login, "name": "Mary"}, {"id": "2", "login": endless}]});
    desk.open_page();
    desk.client.click_named("Filters");
    desk.asked();
    desk.client.click_named("Assignee, Anyone");
    desk.client.click_named(&format!("{shown}, Mary"));
    assert_eq!(desk.listed()["assignee"], login);
    assert_eq!(desk.rows(), ["#13"]);
    // They are the one chosen, once.
    assert_eq!(
        desk.app().issues.cache.filters().assignee.as_deref(),
        Some(login)
    );
    let named = desk.client.texts().into_iter().filter(|one| one.0 == shown);
    assert_eq!(named.count(), 1);
    assert!(!desk.mentions("xxxxx"));
    // Whoever the trackers no longer offer is found by the same name, and taken away.
    desk.client.click_named("Back from Assignee");
    assert!(desk.has(&format!("Assignee, {shown}")));
}

#[test]
fn a_list_is_narrowed_to_one_tracker_and_the_others_can_still_be_chosen() {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.asked();
    desk.client.click_named("Filter by tracker: All");
    desk.client.click("GitLab (gitlab.example)");
    assert_eq!(desk.listed()["host"], "gitlab.example");
    assert_eq!(desk.rows(), ["#5"]);
    desk.client
        .click_named("Filter by tracker: GitLab (gitlab.example)");
    desk.client.click("GitHub (github.com)");
    assert_eq!(desk.listed()["host"], "github.com");
    assert_eq!(desk.rows(), ["#12", "#13"]);

    // The one it is narrowed to is gone with its project.
    desk.projects(|projects| projects.retain(|one| one["id"] == MILL));
    desk.client.click_named("Refresh issues");
    desk.serve();
    assert!(desk.shows("No project is on the tracker that the list is narrowed to."));
    desk.client.click("Show all trackers");
    desk.serve();
    assert_eq!(desk.rows(), ["#5"]);
}

#[test]
fn the_search_waits_for_a_pause_or_for_enter() {
    let pause_is_over = |desk: &mut Desk| {
        let typed = &mut desk.app().issues.typed;
        *typed = typed.and_then(|typed| typed.checked_sub(PAUSE));
        desk.client.steps(2);
    };
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.asked();
    desk.client.click_named("Search issues");
    for letter in ["s", "t", "o", "p"] {
        desk.client.type_text(letter);
    }
    assert_eq!(desk.asked(), [], "not at each letter");
    // Nothing is drawn until the pause is over.
    let next = desk.client.frame(0.0);
    assert!(next > Duration::from_millis(30), "{next:?}");
    pause_is_over(&mut desk);
    assert_eq!(desk.listed()["query"], "stop");

    desk.client.type_text(" 13 ");
    desk.client.press(Key::Enter);
    assert_eq!(desk.listed()["query"], "stop 13", "without the pause");
    assert_eq!(desk.focused().as_deref(), Some("Search issues"));
    // The same words are not searched twice.
    desk.client.press(Key::Enter);
    desk.client.type_text(" ");
    pause_is_over(&mut desk);
    assert_eq!(desk.asked(), []);

    desk.client.press(Key::Escape);
    assert_eq!(desk.listed().get("query"), None);
    assert_eq!(desk.app().issues.query, "");
}

#[test]
fn the_answer_of_the_words_before_never_shows() {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.slow = vec!["issues.list"];
    desk.client.click_named("Search issues");
    desk.client.type_text("12");
    desk.client.press(Key::Enter);
    desk.serve();
    desk.client.press(Key::Escape);
    desk.client.type_text("13");
    desk.client.press(Key::Enter);
    desk.serve();
    assert_eq!(desk.waiting.len(), 3);
    desk.arrive(true);
    assert_eq!(desk.rows(), ["#13"]);
}

#[test]
fn a_repository_of_fifty_thousand_is_read_by_pages_and_drawn_where_it_shows() {
    let mut desk = Desk::new(SIZE);
    desk.projects(|projects| projects.truncate(1));
    desk.held = (1..=50_000).map(|n| entry(ENGINE, n)).collect();
    desk.open_page();
    assert_eq!(
        desk.listed(),
        json!({"state": "open", "involvement": "all"})
    );
    let held = |desk: &mut Desk| {
        let projects = desk.app().state.projects.clone();
        let (groups, _) = desk.app().issues.cache.groups(&projects);
        groups[0].rows.len()
    };
    assert_eq!(held(&mut desk), 50);
    let few = desk.rows().len();
    assert!((5..40).contains(&few), "{few} rows are drawn");
    let shapes = |desk: &mut Desk| {
        desk.client.steps(2);
        desk.client.harness.output().shapes.len()
    };

    // The next ones, on a press of the button that Tab leads to, though it is far below.
    desk.reach("Load more");
    let mut drawn = Vec::new();
    for pages in 2..=8 {
        desk.client.press(Key::Enter);
        let asked = desk.listed();
        let from = (50 * (pages - 1)).to_string();
        assert_eq!(asked["cursors"], json!({"github.com ada/engine": from}));
        assert_eq!(held(&mut desk), 50 * pages);
        desk.client.steps(6);
        drawn.push(shapes(&mut desk));
    }
    let (first, last) = (drawn[0], drawn[drawn.len() - 1]);
    assert!(last < first + 20, "the shapes of each length: {drawn:?}");
    assert!(desk.rows().len() < 40);

    // A refresh reads as many again, and the rows stay until they are all there.
    desk.enter_on("Refresh issues");
    let requests = desk.requests();
    assert_eq!(
        requests.len(),
        8,
        "the first page and those that were read after it"
    );
    assert_eq!(requests[0].1["refresh"], true);
    assert_eq!(held(&mut desk), 400);
}

#[test]
fn a_page_that_fails_leaves_the_rows_and_is_asked_again_on_a_press() {
    let mut desk = Desk::new(SIZE);
    desk.projects(|projects| projects.truncate(1));
    desk.held = (1..=6).map(|n| entry(ENGINE, n)).collect();
    desk.page = 3;
    desk.open_page();
    desk.asked();
    desk.refuses
        .insert("issues.list", "Too many requests.".into());
    desk.client.click("Load more");
    desk.serve();
    assert!(desk.shows("Too many requests."));
    assert_eq!(desk.rows().len(), 3);
    desk.asked();
    desk.client.steps(60);
    assert_eq!(desk.asked(), []);
    desk.refuses.clear();
    desk.client.click("Retry");
    desk.serve();
    assert_eq!(desk.rows().len(), 6);
    assert!(!desk.shows("Load more"), "there are no more");
}

#[test]
fn it_is_read_when_it_shows_and_when_the_server_tells_and_not_because_time_passes() {
    let before = Instant::now();
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    let asked = desk.asked();
    let [
        Sent::Stream(method, stream, payload),
        Sent::Request("issues.list", ..),
    ] = &asked[..]
    else {
        panic!("{asked:?}");
    };
    assert_eq!(*method, "pullRequests.subscribeLinkedThreadRefreshes");
    assert_eq!(*payload, json!({}));
    let stream = stream.clone();
    desk.client.pass(3600.0);
    assert!(desk.client.rest() > Duration::from_secs(1));
    assert_eq!(desk.asked(), []);

    // Its last word, repeated to whoever starts to listen, is no news.
    desk.answer(&stream, Ok(json!(7)));
    let next = |desk: &mut Desk| desk.app().issues.cache.next(Instant::now());
    assert_eq!(next(&mut desk), None);
    // The server tells that a thread was linked: the list is read again, but not before the last
    // reading is old enough, since each one asks the trackers.
    desk.answer(&stream, Ok(json!(8)));
    assert_eq!(desk.asked(), []);
    let wait = next(&mut desk).expect("another reading");
    // Thirty seconds after the last one, however slow this machine is.
    let old = Duration::from_secs(30);
    assert!(wait <= old && wait + before.elapsed() >= old, "{wait:?}");
    assert!(desk.client.rest() <= wait, "it is drawn again by then");

    // The stream ends with the page.
    desk.app().page = None;
    desk.client.steps(2);
    assert_eq!(desk.asked(), [Sent::Stop(stream)]);
    assert_eq!(next(&mut desk), None);
}

#[test]
fn a_server_that_tells_no_links_is_not_asked_to() {
    for missing in ["issueLinkedThreads", "linkedThreadRefreshes"] {
        let mut can = capabilities();
        can.as_object_mut().unwrap().remove(missing);
        let mut desk = Desk::with(SIZE, can, json!({}));
        desk.open_page();
        let asked = desk.asked();
        assert!(
            matches!(&asked[..], [Sent::Request("issues.list", ..)]),
            "{asked:?}"
        );
    }
}
