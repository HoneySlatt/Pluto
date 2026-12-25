//! Tall and wide pages in a real browser.

use std::time::Duration;

use super::reach_tests::{Net, click, wait};
use super::*;

/// Bands of 100 pixels, each of its own colour, and what a click finds.
const TALL: &str = r#"<!doctype html><title>tall</title><style>body{margin:0}div{height:100px}</style><script>
for (let i = 0; i < 200; i++) document.write(`<div style="background:rgb(${i}, ${255 - i}, 100)"></div>`);
const heights = [];
addEventListener("resize", () => heights.push(innerHeight));
addEventListener("mousedown", (e) => __plutoMcpApp(JSON.stringify([Math.floor(e.clientY), e.target.style.background, heights])));
</script>"#;

/// Whether the frame of `tab` shows, at `y` pixels from the page's top, the band of that place.
fn shows(tab: &TabState, y: f32) -> bool {
    let (Some(frame), Some((_, height))) = (&tab.frame, tab.display_size) else {
        return false;
    };
    let row = ((y - tab.display_top) / height * frame.size[1] as f32) as i64;
    if !(0..frame.size[1] as i64).contains(&row) {
        return false;
    }
    let pixel = frame.pixels[row as usize * frame.size[0] + 10];
    let band = (y / 100.0) as i32;
    let near = |given: u8, wanted: i32| (i32::from(given) - wanted).abs() <= 1;
    near(pixel.r(), band) && near(pixel.g(), 255 - band)
}

#[test]
fn a_tall_page_is_drawn_where_it_is_seen() {
    a_tall_page(1.5);
}

/// The window went to a denser screen after its browser started.
#[test]
fn a_tall_page_is_drawn_where_it_is_seen_on_another_screen() {
    a_tall_page(1.0);
}

/// A tall page at a scale of 1.5, in a browser started at the scale `started`.
fn a_tall_page(started: f32) {
    let net = Net::new(&[("/api/assets/t/page.html", "text/html", TALL)], &[]);
    let preview = net.browser_at(started);
    preview.open_render(1, net.address("/api/assets/t/page.html"));
    preview.resize(1, 800, 600, 1.5);
    wait(&preview, "height", |tab| {
        preview.resize(1, 800, 600, 1.5);
        tab.content_height == Some(20_000.0)
    });
    // To the end, back, then on by less than a window: each time what is seen is drawn, in place.
    for top in [0.0, 5_000.0, 19_100.0, 400.0, 1_500.0, 2_600.0, 3_700.0] {
        preview.resize_in_view(1, (800, 20_000), 1.5, (top, top + 900.0));
        let seen = [top + 5.0, top + 450.0, top + 895.0];
        let tab = wait(&preview, "part seen", |tab| {
            seen.iter().all(|&y| shows(tab, y))
        });
        let (_, height) = tab.display_size.expect("a size");
        assert!(height < 2_000.0, "{height} pixels are drawn");
    }
    // As fast as a screen of 240 Hz scrolls: its end is drawn, whatever was drawn on the way.
    for _ in 0..6 {
        for step in (0..60).rev() {
            let top = 3_700.0 + step as f32 * 170.0;
            preview.resize_in_view(1, (800, 20_000), 1.5, (top, top + 900.0));
            std::thread::sleep(Duration::from_millis(4));
        }
        wait(&preview, "the end of a scroll", |tab| {
            [3_705.0, 4_595.0].iter().all(|&y| shows(tab, y))
        });
    }
    // The pointer is where the page takes it to be, and the page never learnt of the windows.
    click(&preview, 50.0, 4_350.0);
    let tab = wait(&preview, "click", |tab| !tab.app_messages.is_empty());
    let [y, band, heights] = &tab.app_messages[0].as_array().expect("a click")[..] else {
        panic!("{:?}", tab.app_messages)
    };
    assert_eq!((y, band), (&json!(4_350), &json!("rgb(43, 212, 100)")));
    let heights = heights.as_array().expect("the heights");
    assert_eq!(heights.last(), Some(&json!(20_000)));
    let whole = heights.iter().filter(|height| **height == 20_000);
    assert_eq!(whole.count(), 1, "{heights:?}");
    // Its area narrows with each frame of a panel that opens.
    for step in 0..40 {
        preview.resize_in_view(1, (800 - 5 * step, 20_000), 1.5, (3_700.0, 4_600.0));
        std::thread::sleep(Duration::from_millis(4));
    }
    wait(&preview, "a narrower page", |tab| {
        let wide = tab.display_size.is_some_and(|(width, _)| width == 605.0);
        wide && [3_705.0, 4_595.0].iter().all(|&y| shows(tab, y))
    });
    preview.resize_in_view(1, (800, 20_000), 1.5, (3_700.0, 4_600.0));
    wait(&preview, "the page as before", |tab| {
        tab.display_size.is_some_and(|(width, _)| width == 800.0)
    });
    // At rest, nothing is drawn.
    std::thread::sleep(Duration::from_millis(500));
    let rest = preview.tab(1).expect("the tab").frame_seq;
    std::thread::sleep(Duration::from_millis(1_000));
    assert_eq!(preview.tab(1).expect("the tab").frame_seq, rest);
}

#[test]
fn a_page_tells_the_width_it_needs() {
    let wide = "<!doctype html><title>wide</title><body style='margin:0'>\
        <div style='width:1440px;height:100px'>wide</div>";
    let cut = "<!doctype html><title>cut</title><body style='margin:0;overflow-x:hidden'>\
        <div style='width:1440px;height:100px'>cut</div>";
    for (page, needs) in [(wide, 1440.0), (cut, 700.0)] {
        let net = Net::new(&[("/api/assets/t/page.html", "text/html", page)], &[]);
        let preview = net.browser();
        preview.open_render(1, net.address("/api/assets/t/page.html"));
        wait(&preview, "width", |tab| {
            preview.resize(1, 700, 500, 1.0);
            tab.content_width == Some((700.0, needs))
        });
    }
}
