//! The pages an agent shows, in the conversation and in the Design surface.

use egui_kittest::kittest::Queryable as _;

use super::*;
use crate::app::PanelTab;
use crate::preview::{FakeBrowser, Pointer};

const BROWSER: &str = "Open in my browser";

/// The thread `a` with a page that says it is `height` pixels tall.
fn with_page(height: f32) -> (Desk, FakeBrowser) {
    let mut desk = Desk::new();
    let (preview, browser) = FakeBrowser::new();
    desk.app().preview.engine = Some(preview);
    desk.open("a", json!({}));
    let page = json!({"id": "page", "threadId": "a", "type": "dynamic_tool", "ordinal": 1,
        "status": "completed", "toolName": "mcp__t3-code__html_render", "input": {},
        "startedAt": AT, "updatedAt": AT, "output": {"htmlRender": {"attachmentId": "page",
            "title": "Report", "height": 400, "heights": [[728, 400]]}}});
    desk.update("turn-item.updated", page);
    desk.steps(2);
    let url = Route::Rpc("html-render:page".into());
    desk.receive(Event::Data(url, json!({"relativeUrl": "/page.html"})));
    browser.change(1, |tab| {
        tab.frame = Some(std::sync::Arc::new(egui::ColorImage::filled(
            [64, 64],
            egui::Color32::WHITE,
        )));
        tab.frame_seq = 1;
        tab.content_height = Some(height);
    });
    desk.steps(4);
    (desk, browser)
}

/// Where the button that opens the page in the owner's browser is.
fn button(desk: &Desk) -> Option<egui::Rect> {
    let mut found = desk.harness.query_all_by_label(BROWSER);
    found.next().map(|node| node.rect())
}

/// The page has its own height, and what is seen of it is told to the browser; the way out to the
/// owner's browser is in sight wherever the reader is, without the pointer.
#[test]
fn a_page_takes_its_height_and_opens_elsewhere_from_any_part_of_it() {
    let (mut desk, browser) = with_page(12_000.0);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    for wheel in [0.0, 3_000.0, 3_000.0] {
        desk.harness
            .event(egui::Event::PointerMoved(egui::pos2(700.0, 450.0)));
        desk.harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, wheel),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
        });
        desk.steps(12);
        browser.asked();
        desk.harness.event(egui::Event::PointerGone);
        desk.steps(3);
        let (sizes, _) = browser.asked();
        assert_eq!(sizes.last().map(|size| size.1), Some(12_000));
        let place = button(&desk).expect("the button");
        assert!(screen.contains_rect(place), "{place:?}");
    }
}

/// In the studio, a page that needs twice the panel's width is laid out at that width, and a click
/// lands where it is seen.
#[test]
fn a_wide_page_is_shown_whole_in_the_studio() {
    let (mut desk, browser) = with_page(400.0);
    desk.app().open_design(None);
    desk.steps(3);
    let tab = desk.app().preview.next_tab;
    browser.change(tab, |_| {});
    browser.asked();
    desk.steps(2);
    // The chat's page asks too: the studio's is the taller one.
    let studio = |sizes: Vec<(u32, u32)>| sizes.into_iter().max_by_key(|size| size.1);
    let (width, height) = studio(browser.asked().0).expect("a size");
    let needs = (width * 2) as f32;
    browser.change(tab, |state| {
        state.content_width = Some((width as f32, needs));
        state.frame = Some(std::sync::Arc::new(egui::ColorImage::filled(
            [64, 64],
            egui::Color32::WHITE,
        )));
        state.frame_seq = 1;
    });
    desk.steps(2);
    browser.asked();
    desk.steps(2);
    let (wide, tall) = studio(browser.asked().0).expect("a size");
    assert_eq!(wide, width * 2);
    assert!(tall.abs_diff(height * 2) <= 2, "{tall} for {height}");
    assert!(desk.app().panel().active_tab() == Some(&PanelTab::Design));

    let at = egui::pos2(1400.0, 860.0);
    desk.click_at(at);
    let pressed = browser.pointers();
    let press = pressed.iter().find_map(|(of, event)| match event {
        Pointer::Press { x, y, .. } if *of == tab => Some((*x, *y)),
        _ => None,
    });
    let (x, y) = press.expect("the page is pressed");
    // Near its right edge and its bottom, as the pointer is.
    assert!(x > needs * 0.85 && x < needs, "{x} of {needs}");
    assert!(y > tall as f32 * 0.85 && y < tall as f32, "{y} of {tall}");
}
