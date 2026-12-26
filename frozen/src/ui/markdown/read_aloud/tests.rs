use std::cell::RefCell;
use std::rc::Rc;

use eframe::egui::{CentralPanel, Shape, epaint::ClippedShape, vec2};
use egui_kittest::Harness;

use super::*;

/// Each kind of block and of inline that an answer may hold.
const ANSWER: &str = "\
# A title of `code`

First *words* of [a link](https://example.dev/x), then https://example.dev/page and `src/main.rs:12` \
end here[^1].

- An item
- [x] Tasks

> Quoted

> [!NOTE]
> Alerted

| Head | Count |
| --- | --- |
| **Cell** | 12 |

<details open><summary>More</summary>

Inside

</details>

```rust
let a = 1;
```

Since $x^2$ grows, 日本語 and naïve 👍🏽 stop.

[^1]: The note.
";

/// The text that is under a tint of this strength, one bar between two places.
pub(in crate::ui) fn tinted(shapes: &[ClippedShape], alpha: f32) -> String {
    let color = theme::alpha(theme::BLUE_500, alpha);
    let mut read = Vec::new();
    for clipped in shapes {
        let Shape::Rect(tint) = &clipped.shape else {
            continue;
        };
        if tint.fill != color {
            continue;
        }
        let texts = shapes.iter().filter_map(|clipped| match &clipped.shape {
            Shape::Text(text) => Some(text),
            _ => None,
        });
        let mut over = texts.filter(|text| {
            let place = text.galley.rect.translate(text.pos.to_vec2());
            place.expand(1.0).contains_rect(tint.rect)
        });
        let text = over.next().expect("a text over its tint");
        let at = |x: f32| {
            let pos = Pos2::new(x, tint.rect.center().y) - text.pos;
            text.galley.cursor_from_pos(pos).index.0
        };
        let (from, to) = (at(tint.rect.left()), at(tint.rect.right()));
        let chars = text.galley.text().chars();
        read.push(chars.skip(from).take(to - from).collect::<String>());
    }
    read.join("|")
}

struct Page {
    harness: Harness<'static>,
    speech: Arc<Speech>,
    word: Rc<RefCell<Option<Range<usize>>>>,
    pressed: Rc<RefCell<Option<usize>>>,
}

fn page(text: &'static str, skip_code: bool) -> Page {
    let word = Rc::new(RefCell::new(None));
    let pressed = Rc::new(RefCell::new(None));
    let speech = Rc::new(RefCell::new(None));
    let (now, press, made) = (word.clone(), pressed.clone(), speech.clone());
    let mut highlighter = None;
    let mut harness = Harness::builder()
        .with_size(vec2(720.0, 1600.0))
        .build_ui(move |ui| {
            let ctx = ui.ctx().clone();
            let highlighter = highlighter.get_or_insert_with(|| {
                theme::install(&ctx);
                ctx.add_plugin(widgets::CopyCleanup::default());
                Highlighter::new(ctx.clone())
            });
            if ctx.cumulative_frame_nr() == 0 {
                return;
            }
            CentralPanel::default().show(ui, |ui| {
                let mut markdown = Markdown::new(highlighter, egui::Id::new("answer"));
                markdown.math = true;
                let speech = made
                    .borrow_mut()
                    .get_or_insert_with(|| {
                        let blocks = markdown.said(&ctx, text, skip_code);
                        Arc::new(Speech::new(&blocks, |_, _| Some("x squared".into())))
                    })
                    .clone();
                ctx.plugin::<widgets::CopyCleanup>().lock().source = Some("m".into());
                markdown.said = Some(Said::new(speech, now.borrow().clone()));
                markdown.show(ui, text, 680.0);
                let said = markdown.said.take().expect("it stays");
                *press.borrow_mut() = press.take().or(said.pressed);
            });
        });
    harness.run_steps(3);
    let speech = speech.borrow().clone().expect("it was drawn");
    Page {
        harness,
        speech,
        word,
        pressed,
    }
}

impl Page {
    fn words(&self) -> Vec<Range<usize>> {
        let mut words: Vec<Range<usize>> = Vec::new();
        let mut at = 0;
        while at < self.speech.len() {
            let word = self.speech.word_at(at);
            if words.last().is_some_and(|last| last.end >= word.end) {
                break;
            }
            at = word.end;
            words.push(word);
        }
        words
    }

    fn mark(&mut self, word: &Range<usize>) -> (String, String) {
        *self.word.borrow_mut() = Some(word.clone());
        self.harness.run_steps(1);
        let shapes = &self.harness.output().shapes;
        (tinted(shapes, PARAGRAPH), tinted(shapes, WORD))
    }
}

/// What is marked for each word, and what is said when it is not what is written.
fn marked(page: &mut Page) -> Vec<String> {
    let mut marked = Vec::new();
    for word in page.words() {
        let said = page.speech.text(word.clone());
        let (_, shown) = page.mark(&word);
        let shown = shown.replace('\u{a0}', " ").replace('\u{200b}', "");
        let (said, shown) = (said.trim(), shown.trim());
        marked.push(if said == shown {
            shown.to_owned()
        } else {
            format!("{said} for {shown}")
        });
    }
    marked
}

#[test]
fn each_word_is_marked_where_it_is_shown() {
    let mut page = page(ANSWER, false);
    let wished = [
        "A",
        "title",
        "of",
        "code. for code",
        "First",
        "words",
        "of",
        "a",
        "link, for link|,",
        "then",
        "example.dev/page for https://example.dev/page",
        "and",
        "main.rs for main.rs · L12",
        "line for main.rs · L12",
        "12 for main.rs · L12",
        "end",
        "here. for here|.",
        "An",
        "item. for item",
        "Tasks. for Tasks",
        "Quoted. for Quoted",
        "Alerted. for Alerted",
        "Head, for Head",
        "Count. for Count",
        "Cell, for Cell",
        "12. for 12",
        "More. for More",
        "Inside. for Inside",
        "let",
        "a",
        "=",
        "1;",
        "Since",
        r"x for \(x^2\)",
        r"squared for \(x^2\)",
        "grows,",
        "日本語",
        "and",
        "naïve",
        "👍🏽",
        "stop.",
        "The",
        "note.",
    ];
    assert_eq!(marked(&mut page), wished);
}

#[test]
fn the_paragraph_said_is_marked_whole() {
    let mut page = page(ANSWER, true);
    let paragraphs = page.words().into_iter().map(|word| page.mark(&word).0);
    let mut paragraphs: Vec<String> = paragraphs.collect();
    paragraphs.dedup();
    let starts: Vec<&str> = paragraphs
        .iter()
        .map(|text| text.split(' ').next().unwrap())
        .collect();
    // The code that is skipped is not among them.
    let wished = [
        "A",
        "First",
        "An",
        "☑",
        "Quoted",
        "Alerted",
        "Head|Count",
        "Cell|12",
        "More",
        "Inside",
        "Since",
        "The",
    ];
    assert_eq!(starts, wished, "{paragraphs:?}");
}

/// The tints are under the text they mark.
#[test]
fn a_mark_never_hides_its_text() {
    let mut page = page(ANSWER, false);
    for word in page.words() {
        page.mark(&word);
        let shapes = &page.harness.output().shapes;
        let tints = shapes.iter().enumerate().filter_map(|(rank, clipped)| {
            let color = theme::alpha(theme::BLUE_500, WORD);
            match &clipped.shape {
                Shape::Rect(tint) if tint.fill == color => Some((rank, tint.rect)),
                _ => None,
            }
        });
        for (rank, tint) in tints {
            let text = shapes.iter().position(|clipped| match &clipped.shape {
                Shape::Text(text) => {
                    let place = text.galley.rect.translate(text.pos.to_vec2());
                    place.expand(1.0).contains_rect(tint)
                }
                _ => false,
            });
            assert!(text > Some(rank), "{}", page.speech.text(word.clone()));
        }
    }
}

/// Where a selection starts is known by what it would copy.
#[test]
fn a_place_shown_is_found_in_the_speech() {
    let mut page = page(ANSWER, false);
    for word in page.words() {
        let shown = page.speech.shown(word.clone());
        page.mark(&word);
        let plugin = page.harness.ctx.plugin::<widgets::CopyCleanup>();
        let plugin = plugin.lock();
        let found = shown.first().and_then(|shown| {
            let mut recipes = plugin.recipes.values();
            let recipe = recipes.find(|recipe| recipe.piece.value() == shown.piece)?;
            let start = recipe
                .segments
                .get(shown.part)
                .map_or(0, |(range, inline)| words_of(inline, range.clone()).start);
            let at = shown.chars.as_ref().map_or(0, |chars| chars.start);
            let (piece, part, at) = place_of(recipe, start + at);
            page.speech.said_from(piece, part, at)
        });
        let said = page.speech.text(word.clone());
        let found = found.unwrap_or_else(|| panic!("{said} is nowhere"));
        // Of what stands for something else, the first word is found.
        match &shown[0].chars {
            Some(_) => assert_eq!(found, word.start, "{said}"),
            None => assert_eq!(page.speech.shown(page.speech.word_at(found))[0], shown[0]),
        }
    }
}

/// Where the letters `wanted` are drawn, at the second of them.
fn at_text(page: &Page, wanted: &str) -> Pos2 {
    let mut texts = page.harness.output().shapes.iter();
    let found = texts.find_map(|clipped| match &clipped.shape {
        Shape::Text(text) => {
            let at = text.galley.text().find(wanted)?;
            let before = text.galley.text()[..at].chars().count() + 1;
            let cursor = egui::text::CCursor::new(before);
            Some(text.pos + text.galley.pos_from_cursor(cursor).center().to_vec2())
        }
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no {wanted}"))
}

/// Presses there, and returns the word that is read from.
fn press(page: &mut Page, pos: Pos2) -> Option<String> {
    // Two presses in a row would be a double one.
    let now = page.harness.ctx.input(|i| i.time);
    page.harness.input_mut().time = Some(now + 2.0);
    page.harness.event(egui::Event::PointerMoved(pos));
    page.harness.run_steps(1);
    for pressed in [true, false] {
        page.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    page.harness.run_steps(2);
    let pressed = page.pressed.take()?;
    let word = page.speech.word_at(pressed);
    Some(page.speech.text(word).trim().to_owned())
}

#[test]
fn a_press_on_a_word_is_known_and_not_one_on_what_opens() {
    let mut page = page(ANSWER, false);
    for (wanted, said) in [
        ("title", Some("title")),
        ("words", Some("words")),
        ("item", Some("item.")),
        ("Quoted", Some("Quoted.")),
        ("Cell", Some("Cell,")),
        ("note.", Some("note.")),
        ("naïve", Some("naïve")),
        // They open something.
        ("link", None),
        ("main.rs", None),
        ("More", None),
    ] {
        let pos = at_text(&page, wanted);
        assert_eq!(press(&mut page, pos).as_deref(), said, "{wanted}");
    }
}

#[test]
fn a_press_past_the_end_of_a_line_is_on_no_word() {
    let mut page = page(
        "A short one  \nthen a line that is a good deal longer.",
        false,
    );
    let last = at_text(&page, "one");
    // The end of a line is read as that of a sentence.
    assert_eq!(press(&mut page, last).as_deref(), Some("one."));
    assert_eq!(press(&mut page, last + egui::vec2(80.0, 0.0)), None);
}

/// What is said of an answer, its code skipped.
fn spoken(text: &str) -> String {
    let ctx = egui::Context::default();
    theme::install(&ctx);
    let mut highlighter = Highlighter::new(ctx.clone());
    let markdown = Markdown::new(&mut highlighter, egui::Id::new("answer"));
    let speech = Speech::new(&markdown.said(&ctx, text, true), |_, _| None);
    speech.text(0..speech.len())
}

/// The answers of T3's own tests (`readAloud.test.ts`), and its words for them.
#[test]
fn files_are_said_with_their_lines_as_in_t3() {
    for (text, words) in [
        (
            // Its chip shows the file's name in place of `the reader`.
            "Open `apps/server/src/SpeechAligner.ts:120`, [`a.ts:4`](/repo/a.ts#L4), \
             `b.ts:10-20`, and [the reader](src/reader.ts).",
            "Open SpeechAligner.ts line 120, a.ts line 4, b.ts lines 10 to 20, and reader.ts.",
        ),
        (
            "See [app.ts](src/app.ts#L12) and `lib/b.ts:10-20` to line 20 of app.ts",
            "See app.ts line 12 and b.ts lines 10 to 20 to line 20 of app.ts.",
        ),
        (
            "[main.rs](/home/x/src/main.rs#L3-L9) and `src/main.rs#L12C5-L14C2`",
            "main.rs lines 3 to 9 and main.rs lines 12 to 14.",
        ),
        // No range goes back.
        ("`src/main.rs:12-12`", "main.rs line 12."),
    ] {
        assert_eq!(spoken(text), words, "{text}");
    }
}

#[test]
fn a_link_that_shows_its_address_is_said_as_in_t3() {
    let addresses = [
        (
            "https://github.com/pingdotgg/t3code/pull/35910",
            "t3code pull request 35910",
        ),
        (
            "https://github.com/pingdotgg/t3code/blob/main/apps/web/src/index.css#L4",
            "index.css in t3code",
        ),
        (
            "https://gitlab.com/group/sub/proj/-/merge_requests/7",
            "proj merge request 7",
        ),
        ("<https://t3.codes/docs>", "t3.codes/docs"),
        (
            "https://example.com/api/v2/users?filter=active",
            "example.com",
        ),
        ("[labeled](https://example.com/a/b/c)", "labeled"),
        ("<http://[::1]:5173/settings>", "[::1]/settings"),
        // Written without its scheme, by the answer or by the link's label.
        (
            "[github.com/a/b/pull/12](https://github.com/a/b/pull/12)",
            "b pull request 12",
        ),
        ("www.example.com/very/long/path?x=1", "example.com"),
    ];
    let (links, words): (Vec<&str>, Vec<&str>) = addresses.into_iter().unzip();
    assert_eq!(spoken(&links.join(", ")), format!("{}.", words.join(", ")));
    // What follows the address without a space is said too.
    for (text, words) in [
        (
            "下载 https://example.com/api/v2。不要安装旧版。",
            "下载 example.com 。不要安装旧版。",
        ),
        (
            "تحميل https://example.com/api/v2؟لا تثبت الإصدار القديم.",
            "تحميل example.com ؟لا تثبت الإصدار القديم.",
        ),
    ] {
        assert_eq!(spoken(text), words);
    }
}

#[test]
fn nothing_is_said_of_what_is_only_shown() {
    for silent in [
        "",
        "---",
        "![shot](https://example.dev/a.png)",
        "```mermaid\ngraph\n```",
    ] {
        assert!(page_is_silent(silent, false), "{silent}");
    }
    assert!(page_is_silent("```rust\nlet a = 1;\n```", true));
    assert!(!page_is_silent("```rust\nlet a = 1;\n```", false));
}

fn page_is_silent(text: &'static str, skip_code: bool) -> bool {
    page(text, skip_code).speech.is_empty()
}
