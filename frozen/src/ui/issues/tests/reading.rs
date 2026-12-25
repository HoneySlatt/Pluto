//! An issue on its page: what is read of it, what its strangers cannot do there, and the threads
//! that name it.

use std::time::Duration;

use eframe::egui::Vec2;
use pluto_core::issues::list::{Filters, Which};
use serde_json::{Value, json};

use super::fake::*;
use crate::app::{Page, PanelTab, panels_from_json, panels_to_json};
use crate::ui::attachments::{MediaState, media_state};
use crate::ui::forge::testing::{picture, site};
use crate::ui::issues::Opened;
use crate::ui::settings_parts::testing::Sent;

const SIZE: Vec2 = Vec2::new(1280.0, 900.0);

/// The page with number 12 beside the list.
fn opened(desk: &mut Desk) {
    desk.open_page();
    desk.asked();
    desk.client.click("The mill stops 12");
    desk.serve();
    desk.client.steps(2);
}

#[test]
fn an_issue_is_read_beside_the_list() {
    let mut desk = Desk::new(SIZE);
    desk.held[0] = with(
        entry(ENGINE, 12),
        json!({"state": {"category": "closed", "name": "Closed", "closeReason": "completed"},
            "closedAt": "2026-11-30T10:00:00Z", "commentCount": 3,
            "labels": [{"name": "bug", "color": "d73a4a"}], "assignees": [{"login": "mary"}]}),
    );
    let body = "It stops **at night**.\n\n- [ ] /etc/passwd";
    desk.details
        .insert("#12".into(), json!({"body": body, "writable": false}));
    desk.app().issues.cache.narrow(Filters {
        which: Which::All,
        ..Filters::default()
    });
    opened(&mut desk);
    for words in [
        "ada/engine",
        "Closed",
        "Read-only",
        "Labels",
        "bug",
        "Assignees",
        "mary",
        "Description",
        "Linked threads",
        "No thread names this issue.",
        "Read 3 comments on GitHub",
    ] {
        assert!(desk.shows(words), "{words}: {:?}", desk.client.texts());
    }
    assert!(desk.mentions("It stops at night."));
    desk.client.click("Read 3 comments on GitHub");
    desk.client.click_named("Open issue #12 on GitHub");
    let url = "https://github.com/ada/engine/issues/12";
    assert_eq!(desk.browsed(), [url, url]);
    // It is folded, and stays so.
    desk.client.click_named("Description");
    assert!(!desk.mentions("It stops"));
    // At rest, nothing is drawn.
    assert!(desk.client.rest() > Duration::from_secs(1));
}

#[test]
fn opening_asks_for_the_issue_and_its_threads_and_a_refresh_for_both_anew() {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.asked();
    desk.client.click("The mill stops 5");
    let place = json!({"tracker": "gitlab", "host": "gitlab.example", "scope": "ada/mill",
        "key": "5"});
    let own = with(place.clone(), json!({"projectId": MILL}));
    let mut asked = desk.requests();
    asked.sort_by_key(|one| one.0);
    assert_eq!(
        asked,
        [
            ("issues.detail", own.clone()),
            ("issues.linkedThreads", place.clone())
        ]
    );
    desk.held[2]["title"] = json!("The mill goes on");
    desk.client.click_named("Refresh issue");
    let asked = desk.requests();
    let fresh = with(own, json!({"refresh": true}));
    assert!(asked.contains(&("issues.detail", fresh)), "{asked:?}");
    assert!(desk.shows("The mill goes on"));
}

#[test]
fn what_a_stranger_wrote_opens_no_file_and_loads_no_image_by_itself() {
    let (elsewhere, heard) = site(|_| picture());
    let mut desk = Desk::new(SIZE);
    let body = format!(
        "[a](/etc/passwd) and `src/main.rs:12`\n\n![one]({elsewhere}/1.png)\n\n\
         [site](https://notes.example/mill)"
    );
    desk.details.insert("#12".into(), json!({"body": body}));
    opened(&mut desk);
    desk.client.steps(20);
    assert!(heard.try_recv().is_err(), "nobody asked for the image");
    // A path is its words, with no page behind it and no file of this machine's.
    let texts = desk.client.texts();
    let path = texts.iter().find(|one| one.0.contains("src/main.rs:12"));
    let (_, place) = path.expect("the path");
    for at in [place.left_center() + Vec2::new(3.0, 0.0), place.center()] {
        desk.client.click_at(at);
    }
    assert_eq!(desk.browsed(), [""; 0]);
    assert!(desk.app().panel().tabs.is_empty(), "nor a tab");
    desk.client.click_named("Load image from 127.0.0.1 · one");
    let asked = heard.recv_timeout(Duration::from_secs(10));
    assert_eq!(asked.as_deref(), Ok("/1.png"));
    // It comes from another thread, and moves what is under it.
    let picture = format!("md-direct:{elsewhere}/1.png");
    desk.client
        .wait(|_| matches!(media_state(&picture), Some(MediaState::Ready(_))));
    let link = desk.at_rest("site");
    desk.client.click_at(link.center());
    assert_eq!(desk.browsed(), ["https://notes.example/mill"]);
}

#[test]
fn an_issue_that_cannot_be_read_says_why() {
    let mut desk = Desk::with(
        SIZE,
        capabilities(),
        json!({"issues": [link(ENGINE, 12), link(ENGINE, 99)]}),
    );
    desk.app().show_linked_pull_requests();
    desk.client.steps(2);
    desk.serve();
    desk.refuses
        .insert("issues.detail", "The token expired.".into());
    // One of which the thread alone tells.
    desk.client.click("The mill stops 99");
    desk.serve();
    assert!(desk.shows("Could not load this issue"));
    assert!(desk.shows("The token expired."));
    desk.client.click("Open on GitHub");
    assert_eq!(desk.browsed(), ["https://github.com/ada/engine/issues/99"]);
    desk.held.push(entry(ENGINE, 99));
    desk.refuses.clear();
    desk.client.click("Retry");
    desk.serve();
    assert!(desk.shows("What #99 is about."));
    // What was read stays when it cannot be read again.
    desk.refuses
        .insert("issues.detail", "The token expired.".into());
    desk.client.click_named("Refresh issue");
    desk.serve();
    assert!(desk.shows("Could not refresh this issue. The token expired."));
    assert!(desk.shows("What #99 is about."));
}

#[test]
fn a_late_answer_changes_nothing_of_the_issue_opened_since() {
    let mut desk = Desk::new(SIZE);
    desk.slow = vec!["issues.detail"];
    opened(&mut desk);
    assert!(desk.client.has_named("Loading issue…"));
    desk.client.click("The mill stops 13");
    desk.serve();
    assert_eq!(desk.waiting.len(), 2);
    desk.arrive(true);
    assert!(desk.shows("What #13 is about.") && !desk.shows("What #12 is about."));
    // Nor does it open a panel that was closed.
    desk.slow = vec!["issues.detail"];
    desk.client.click_named("Refresh issue");
    desk.serve();
    desk.client.click_named("Collapse issue panel");
    desk.arrive(false);
    assert!(!desk.app().issues.panel);
    assert!(!desk.shows("What #13 is about."));
}

#[test]
fn the_threads_that_name_an_issue_open_from_it() {
    let mut desk = Desk::new(SIZE);
    desk.threads = json!([{"id": "other", "title": "Another\nthread", "archivedAt": null,
        "settled": true}, {"id": "gone", "title": "", "archivedAt": AT, "settled": false},
        {"title": "no id"}]);
    opened(&mut desk);
    assert!(desk.shows("Linked from 2 threads"));
    assert!(desk.shows("Settled") && desk.shows("Archived") && desk.shows("Untitled thread"));
    desk.client.click_named("Open thread Another thread");
    assert_eq!(desk.app().selected.as_deref(), Some("other"));
    assert_eq!(desk.app().page, None);
    assert_eq!(
        desk.commands(),
        [Value::Null; 0],
        "opening a thread sends nothing"
    );
}

#[test]
fn the_threads_that_the_tag_filter_hides_are_neither_named_nor_counted() {
    let mut desk = Desk::new(SIZE);
    desk.threads(|threads| threads[1]["tags"] = json!(["private"]));
    let named = |id: &str, title: &str| {
        json!({"id": id, "title": title, "archivedAt": null,
        "settled": false})
    };
    // The shell does not hold the last one: nobody here knows its tags.
    desk.threads = json!([
        named("other", "Another thread"),
        named("t", "Mend the mill"),
        named("put-away", "An older try")
    ]);
    opened(&mut desk);
    let titles = ["Another thread", "Mend the mill", "An older try"];
    let shown = |desk: &Desk| {
        let mut shown = titles.to_vec();
        shown.retain(|title| desk.has(&format!("Open thread {title}")));
        shown
    };
    assert_eq!(shown(&desk), titles);
    assert!(desk.shows("Linked from 3 threads"));

    desk.hide_tags(Some(&["private"]));
    assert_eq!(shown(&desk), ["Mend the mill"]);
    assert!(desk.shows("Linked from 1 thread"));
    // Another tag is hidden, then a thread gets it.
    desk.hide_tags(Some(&["later"]));
    assert_eq!(shown(&desk), ["Another thread", "Mend the mill"]);
    desk.threads(|threads| threads[0]["tags"] = json!(["later"]));
    assert_eq!(shown(&desk), ["Another thread"]);
    // The server names others.
    desk.threads = json!([named("t", "Mend the mill")]);
    desk.client.click_named("Refresh issue");
    desk.app().issues.cache.relinked(&reference(ENGINE, 12));
    desk.client.steps(2);
    desk.serve();
    assert_eq!(shown(&desk), [""; 0]);
    assert!(desk.shows("Linked threads"));
    // Which is not to say that there are none.
    assert!(!desk.shows("No thread names this issue."));
    assert!(desk.shows("The threads that name this issue are hidden by their tags."));
    // The threads are thousands: they are looked through once, not in each frame.
    let named = |desk: &mut Desk| desk.app().threads_naming(&reference(ENGINE, 12));
    let (first, second) = (named(&mut desk).unwrap(), named(&mut desk).unwrap());
    assert!(std::sync::Arc::ptr_eq(&first, &second));

    desk.hide_tags(None);
    assert_eq!(shown(&desk), ["Mend the mill"]);
}

#[test]
fn a_server_that_cannot_say_the_threads_is_not_asked_them() {
    let mut can = capabilities();
    can.as_object_mut().unwrap().remove("issueLinkedThreads");
    let mut desk = Desk::with(SIZE, can, json!({}));
    desk.open_page();
    desk.asked();
    desk.client.click("The mill stops 12");
    let asked = desk.requests();
    assert!(matches!(&asked[..], [("issues.detail", _)]), "{asked:?}");
    assert!(!desk.shows("Linked threads"));
}

#[test]
fn a_tab_is_kept_across_runs_and_one_that_cannot_be_read_with_it() {
    let opened = Opened {
        reference: reference(MILL, 5),
        url: "https://gitlab.example/ada/mill/-/issues/5".into(),
    };
    let own = opened.to_json();
    assert_eq!(
        own,
        json!({"kind": "issue", "projectId": MILL, "tracker": "gitlab", "host": "gitlab.example",
            "scope": "ada/mill", "key": "5", "url": opened.url})
    );
    // One of a later version, which this one cannot tell.
    let odd = json!({"kind": "issue", "key": 5});
    let saved = json!({"t": {"open": true, "maximized": false, "active": 1, "tabs": [odd, own]}});
    let mut desk = Desk::new(SIZE);
    desk.app().panels = panels_from_json(&saved);
    assert!(desk.app().panel().tabs == [PanelTab::Issue(opened.clone())]);
    let app = desk.app();
    let again = panels_to_json(&app.panels, &app.server_browser);
    assert_eq!(again["t"]["tabs"], json!([odd, own]));

    let mut desk = Desk::new(SIZE);
    desk.app().show_issue(opened.clone());
    desk.client.steps(3);
    // The tab says what is known of it before and after it is read.
    assert!(desk.client.has_named("#5"));
    desk.serve();
    desk.client.steps(2);
    assert!(desk.client.has_named("#5, Open"));
    assert!(desk.shows("What #5 is about."));
    // The same issue has one tab, whatever its project or its capitals.
    let mut same = opened.clone();
    same.reference.scope = "Ada/Mill".into();
    desk.app().show_issue(same);
    let tabs = desk.app().panel().tabs.clone();
    assert_eq!(
        tabs.iter()
            .filter(|tab| matches!(tab, PanelTab::Issue(_)))
            .count(),
        1
    );
}

#[test]
fn the_stream_is_open_while_an_issue_or_the_list_shows() {
    let mut desk = Desk::new(SIZE);
    let streams = |desk: &mut Desk| {
        let asked = desk.asked().into_iter();
        let asked = asked.filter_map(|one| match one {
            Sent::Stream(..) => Some("opened"),
            Sent::Stop(_) => Some("closed"),
            _ => None,
        });
        asked.collect::<Vec<_>>()
    };
    desk.client.steps(5);
    assert_eq!(streams(&mut desk), [""; 0]);
    let opened = Opened {
        reference: reference(MILL, 5),
        url: String::new(),
    };
    desk.app().show_issue(opened);
    desk.client.steps(3);
    assert_eq!(streams(&mut desk), ["opened"]);
    desk.app().page = Some(Page::Issues);
    desk.client.steps(3);
    assert_eq!(streams(&mut desk), [""; 0], "it goes on");
    desk.app().page = Some(Page::Usage);
    desk.client.steps(3);
    assert_eq!(streams(&mut desk), ["closed"]);
    desk.app().page = None;
    desk.client.steps(3);
    assert_eq!(streams(&mut desk), ["opened"]);
    desk.app().open_settings_page(0);
    desk.client.steps(3);
    assert_eq!(streams(&mut desk), ["closed"]);
}

#[test]
fn what_the_server_tells_is_read_once_the_window_is_used_again() {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    let stream = desk.asked().into_iter().find_map(|one| match one {
        Sent::Stream(_, key, _) => Some(key),
        _ => None,
    });
    let stream = stream.expect("the stream of the links");
    desk.client.click("The mill stops 12");
    desk.asked();
    desk.client.harness.input_mut().focused = false;
    desk.client.steps(2);
    // Its last word, repeated to whoever starts to listen, is no news.
    desk.answer(&stream, Ok(json!(7)));
    let quiet = desk.client.rest();
    desk.answer(&stream, Ok(json!(8)));
    assert_eq!(desk.asked(), []);
    // Nothing wakes the client for it either.
    assert_eq!(desk.client.rest(), quiet);
    desk.client.harness.input_mut().focused = true;
    desk.client.steps(2);
    let requests = desk.requests();
    let [("issues.linkedThreads", asked)] = &requests[..] else {
        panic!("{requests:?}");
    };
    assert_eq!(asked["key"], "12");
}
