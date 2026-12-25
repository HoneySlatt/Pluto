//! An answer read from its middle: the line at the top of the view stays there, whatever comes above
//! or below it in the answer.

use super::opened_at_prompt::{item, offset, showing, top_of, wheel};
use super::side_by_side::content;
use super::subagents_page::merge;
use super::*;

/// A picture that is on its way.
struct Late {
    address: String,
    key: String,
}

impl Late {
    fn new() -> Self {
        let address = format!("https://images.example/{}.png", uuid::Uuid::new_v4());
        let key = format!("md-direct:{address}");
        crate::ui::attachments::mark_loading(&key);
        Self { address, key }
    }

    /// It comes, `height` points high.
    fn comes(&self, desk: &mut Desk, height: u32) {
        use base64::Engine;
        let mut bytes = std::io::Cursor::new(Vec::new());
        let image = image::RgbImage::new(300, height);
        let written = image.write_to(&mut bytes, image::ImageFormat::Png);
        written.expect("a PNG");
        let data = base64::engine::general_purpose::STANDARD.encode(bytes.get_ref());
        let data = format!("data:image/png;base64,{data}");
        let asked = crate::ui::attachments::Fetch::Clicked;
        crate::ui::attachments::load_direct(&self.key, &data, asked, &desk.harness.ctx);
        for _ in 0..1_000 {
            if crate::ui::attachments::cached_image(&self.key).is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the picture did not come");
    }
}

pub(super) fn lines(from: usize, to: usize) -> String {
    (from..to).map(|n| format!("line {n}\n\n")).collect()
}

/// The thread `a` whose answer has 200 lines, with `picture` between the lines 99 and 100.
pub(super) fn answered(picture: &str) -> Desk {
    let mut desk = Desk::new();
    let text = format!("{}{picture}\n\n{}", lines(0, 100), lines(100, 200));
    let items = vec![
        item("a", "p", "user_message", 1, "a prompt"),
        item("a", "m", "assistant_message", 2, &text),
    ];
    content(&mut desk, "a", showing("a", items));
    desk.app().client_settings["composerCollapseOnScroll"] = json!(false);
    desk.steps(5);
    desk
}

/// Scrolls until `line` is just under the top of the view, `by` points lower.
pub(super) fn read(desk: &mut Desk, line: &str, by: f32) {
    for _ in 0..60 {
        if top_of(desk, line).is_some() {
            break;
        }
        wheel(desk, 400.0);
    }
    let view = desk.app().timeline_view.viewport;
    assert!(view > 300.0);
    let top = top_of(desk, line).expect("the line shows") as f32;
    wheel(desk, by + 60.0 - top);
    desk.steps(3);
}

/// Whatever `act` brings, `line` is where it was in every frame.
pub(super) fn stays(desk: &mut Desk, line: &str, act: impl FnOnce(&mut Desk)) {
    let at = top_of(desk, line);
    assert!(at.is_some(), "{line} shows: {:?}", desk.texts());
    act(desk);
    for frame in 0..6 {
        desk.steps(1);
        assert_eq!(top_of(desk, line), at, "{line} in frame {frame}");
    }
}

/// Higher than the space kept for it, or lower.
const HEIGHTS: [u32; 2] = [400, 40];

#[test]
fn a_picture_that_comes_above_moves_no_line_read() {
    // Alone, or in a list.
    for before in ["", "- a step\n\n  "] {
        for height in HEIGHTS {
            let late = Late::new();
            let mut desk = answered(&format!("{before}![shot]({})", late.address));
            read(&mut desk, "line 110", 0.0);
            assert_eq!(top_of(&desk, "line 99"), None, "the picture is above");
            let from = offset(&mut desk, "a");
            stays(&mut desk, "line 112", |desk| late.comes(desk, height));
            let moved = offset(&mut desk, "a") - from;
            assert!(moved.abs() > 50.0, "it took its place: {moved}");
            // At the place it then has, the reader scrolls as anywhere.
            stays(&mut desk, "line 112", |desk| desk.steps(20));
        }
    }
}

/// The top of the view cuts the picture: the text under it is read.
#[test]
fn a_picture_cut_by_the_top_moves_no_line_under_it() {
    for height in HEIGHTS {
        let late = Late::new();
        let mut desk = answered(&format!("![shot]({})", late.address));
        read(&mut desk, "line 100", 100.0);
        assert_eq!(top_of(&desk, "line 99"), None);
        stays(&mut desk, "line 100", |desk| late.comes(desk, height));
    }
}

/// It pushes what is under it, as an answer that is written goes on at its end.
#[test]
fn what_comes_below_moves_no_line_read() {
    for height in HEIGHTS {
        let late = Late::new();
        let mut desk = answered(&format!("![shot]({})", late.address));
        read(&mut desk, "line 95", 0.0);
        let under = top_of(&desk, "line 100").expect("the line shows");
        let from = offset(&mut desk, "a");
        stays(&mut desk, "line 96", |desk| late.comes(desk, height));
        assert_eq!(offset(&mut desk, "a"), from);
        assert_ne!(top_of(&desk, "line 100"), Some(under));
        let text = format!(
            "{}![shot]({})\n\n{}",
            lines(0, 100),
            late.address,
            lines(100, 260)
        );
        stays(&mut desk, "line 96", |desk| {
            desk.update(
                "turn-item.updated",
                item("a", "m", "assistant_message", 2, &text),
            );
        });
        assert_eq!(offset(&mut desk, "a"), from);
    }
}

/// Near the end as anywhere, what the picture gives back is taken once.
#[test]
fn a_picture_that_comes_above_moves_no_line_near_the_end() {
    for height in HEIGHTS {
        let late = Late::new();
        let mut desk = answered(&format!("![shot]({})", late.address));
        wheel(&mut desk, 30.0);
        stays(&mut desk, "line 195", |desk| late.comes(desk, height));
    }
}

/// The top of the view cuts a long block, which has more at its end.
#[test]
fn what_a_block_gains_at_its_end_moves_nothing() {
    let code = |lines: usize| {
        let code: String = (0..lines).map(|n| format!("code {n}\n")).collect();
        format!("```text\n{code}```")
    };
    let mut desk = answered(&code(100));
    read(&mut desk, "line 100", 300.0);
    let from = offset(&mut desk, "a");
    let under = top_of(&desk, "line 100").expect("the line shows");
    let text = format!("{}{}\n\n{}", lines(0, 100), code(110), lines(100, 200));
    desk.update(
        "turn-item.updated",
        item("a", "m", "assistant_message", 2, &text),
    );
    desk.steps(5);
    assert_eq!(offset(&mut desk, "a"), from);
    let now = top_of(&desk, "line 100").expect("the line shows");
    assert!(now > under + 100, "{under} {now}");
}

/// An agent's app says how high it is once it runs. The answer under it is read.
#[test]
fn an_app_cut_by_the_top_moves_no_line_under_it() {
    let app = json!({"attachmentId": "page", "server": "notes", "tool": "show",
        "resourceUri": "ui://notes/show", "permissions": []});
    let tool = json!({"toolName": "notes.show", "output": {"t3McpApp": app}});
    let tool = merge(item("a", "app", "dynamic_tool", 2, ""), tool);
    let mut desk = Desk::new();
    let items = vec![
        item("a", "p", "user_message", 1, "a prompt"),
        tool.clone(),
        item("a", "m", "assistant_message", 3, &lines(0, 100)),
    ];
    content(&mut desk, "a", showing("a", items));
    desk.app().client_settings["composerCollapseOnScroll"] = json!(false);
    desk.steps(5);
    read(&mut desk, "line 0", 100.0);
    let called: crate::model::TurnItem = serde_json::from_value(tool).expect("an item");
    let entry = crate::timeline::McpAppEntry {
        id: called.id.clone(),
        run_id: None,
        created_at: String::new(),
        source_thread_id: "a".into(),
        app: crate::mcp_app::from_tool_item(&called).expect("the app"),
        item: std::sync::Arc::new(called),
    };
    for height in [700, 120] {
        let size = json!({"jsonrpc": "2.0", "method": "ui/notifications/size-changed",
            "params": {"height": height}});
        let from = offset(&mut desk, "a");
        stays(&mut desk, "line 0", |desk| {
            desk.app().receive_mcp_message(&entry, size);
        });
        assert_ne!(offset(&mut desk, "a"), from);
    }
}

/// One above the line read and one below it, at once.
#[test]
fn pictures_on_both_sides_move_no_line_read() {
    let (above, below) = (Late::new(), Late::new());
    let mut desk = answered(&format!(
        "![one]({})\n\n{}![two]({})",
        above.address,
        (0..10)
            .map(|n| format!("between {n}\n\n"))
            .collect::<String>(),
        below.address
    ));
    read(&mut desk, "between 5", 0.0);
    let from = offset(&mut desk, "a");
    stays(&mut desk, "between 6", |desk| {
        for late in [above, below] {
            late.comes(desk, 400);
        }
    });
    assert!(offset(&mut desk, "a") > from + 100.0);
}

/// A page further up, the top of the view cuts an answer that was never drawn, and that is not as
/// high as it was thought to be: the lines that were there are a page lower all the same.
#[test]
fn a_page_up_to_an_answer_never_drawn_goes_a_page() {
    let mut desk = Desk::new();
    let short: String = (0..30).map(|n| format!("short {n}\n\n")).collect();
    let items = vec![
        item("a", "p", "user_message", 1, "a prompt"),
        item("a", "m", "assistant_message", 2, &lines(0, 100)),
        item("a", "q", "user_message", 3, "another"),
        item("a", "n", "assistant_message", 4, &short),
    ];
    content(&mut desk, "a", showing("a", items));
    desk.app().client_settings["composerCollapseOnScroll"] = json!(false);
    desk.steps(5);
    let line = (0..30).map(|n| format!("short {n}"));
    let mut line = line.filter(|line| top_of(&desk, line).is_some_and(|top| top < 200));
    let line = line.next().expect("a line at the top");
    let at = top_of(&desk, &line).expect("the line shows");
    let page = desk.app().timeline_view.viewport - 36.0;
    desk.harness.key_press(egui::Key::PageUp);
    for frame in 0..4 {
        desk.steps(1);
        let now = top_of(&desk, &line).expect("the line shows");
        assert!(
            (now - at - page.round() as i32).abs() <= 1,
            "{frame}: {at} {now} {page}"
        );
    }
}
