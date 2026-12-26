//! An answer with formulas, drawn.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, Event, Modifiers, OutputCommand, PointerButton, Pos2, Rect, Shape, Vec2, pos2,
    vec2,
};
use egui_kittest::Harness;
use egui_kittest::kittest::NodeT;

use super::super::raster::Extent;
use super::super::store::{MOST, MOST_PIXELS, Store};
use super::super::{Formula, Owner};
use crate::highlight::Highlighter;
use crate::theme;
use crate::ui::markdown::Markdown;
use crate::ui::widgets::CopyCleanup;

mod bounds;
mod pictures;

struct Answer {
    text: String,
    streaming: bool,
    math: bool,
    thread: Option<&'static str>,
    width: f32,
    height: f32,
    /// How far down the page is read.
    scroll: f32,
    /// The colour of its words and the page's, in place of the client's.
    colors: Option<(Color32, Color32)>,
}

type Page = Harness<'static, Answer>;

const LEFT: f32 = 20.0;

fn page(answer: Answer, scale: f32) -> Page {
    let mut highlighter = None;
    let mut page = Harness::builder()
        .with_size(vec2(answer.width + 2.0 * LEFT, 900.0))
        .with_pixels_per_point(scale)
        .build_ui_state(
            move |ui, answer: &mut Answer| {
                let ctx = ui.ctx().clone();
                let highlighter = highlighter.get_or_insert_with(|| {
                    theme::install(&ctx);
                    ctx.add_plugin(CopyCleanup::default());
                    Highlighter::new(ctx)
                });
                if ui.ctx().cumulative_frame_nr() == 0 {
                    return;
                }
                let (words, back) = match answer.colors {
                    Some((words, back)) => (Some(words), back),
                    None => (None, theme::background()),
                };
                let whole = ui.ctx().content_rect();
                ui.painter().rect_filled(whole, 0.0, back);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let top = 10.0 - answer.scroll;
                let place = Rect::from_min_size(pos2(LEFT, top), vec2(answer.width, 1e6));
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place));
                if let Some(thread) = answer.thread {
                    super::super::thread_shown(ui.ctx(), thread);
                }
                let mut markdown = Markdown::new(highlighter, egui::Id::new("answer"));
                markdown.math = answer.math;
                markdown.streaming = answer.streaming;
                markdown.media_thread = answer.thread.map(str::to_owned);
                markdown.text_color = words;
                answer.height = markdown.show(&mut ui, &answer.text, answer.width);
            },
            answer,
        );
    page.run_steps(2);
    typeset(&mut page);
    page
}

fn wide(text: &str, width: f32) -> Page {
    let answer = Answer {
        text: text.into(),
        streaming: false,
        math: true,
        thread: Some("a"),
        width,
        height: 0.0,
        scroll: 0.0,
        colors: None,
    };
    page(answer, 1.0)
}

fn shown(text: &str) -> Page {
    wide(text, 680.0)
}

/// Where each formula's pixels are drawn, their tint, and what cuts them.
fn drawn(page: &Page) -> Vec<(Rect, Color32, Rect)> {
    let shapes = page.output().shapes.iter();
    let images = shapes.filter_map(|shape| match &shape.shape {
        Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
            Some((mesh.calc_bounds(), mesh.vertices[0].color, shape.clip_rect))
        }
        _ => None,
    });
    images.collect()
}

/// The words that have ink, a line for each text.
fn seen(page: &Page) -> String {
    let mut out = String::new();
    for shape in &page.output().shapes {
        if let Shape::Text(text) = &shape.shape {
            let job = &text.galley.job;
            for section in &job.sections {
                if section.format.color != Color32::TRANSPARENT {
                    out += &job.text[section.byte_range.start.0..section.byte_range.end.0];
                }
            }
            out.push('\n');
        }
    }
    out
}

fn store<R>(page: &Page, read: impl FnOnce(&Store) -> R) -> R {
    read(&page.ctx.plugin_or_default::<Store>().lock())
}

/// Until the thread that typesets has nothing left: on a machine that is busy, it has some of every
/// page.
fn typeset(page: &mut Page) {
    for _ in 0..2_000 {
        page.run_steps(1);
        let store = page.ctx.plugin_opt::<Store>();
        let done = |store: &Store| store.waiting() == 0 && !store.at_work();
        if store.is_none_or(|store| done(&store.lock())) {
            page.run_steps(1);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("still {} to typeset", store(page, Store::waiting));
}

#[test]
fn a_formula_is_drawn_and_its_latex_is_not_seen() {
    for text in [
        "a $x^2$ b",
        "a \\(x^2\\) b",
        "a $$x^2$$ b",
        "a \\[x^2\\] b",
        "- a $x^2$\n- b",
        "> a $x^2$ b",
        "## a $x^2$ b",
        "| a | b |\n|---|---|\n| $x^2$ | b |",
        "a\n\n```math\nx^2\n```\n\nb",
        "a **bold $x^2$** b",
    ] {
        let page = shown(text);
        let words = seen(&page);
        assert!(!words.contains("x^2"), "{text}: {words}");
        assert!(words.contains('b'), "{text}: {words}");
        assert_eq!(drawn(&page).len(), 1, "{text}");
        assert_eq!(store(&page, Store::kept), (1, 1), "{text}");
    }
}

/// Off, an answer is what it was, and nothing of the mathematics exists.
#[test]
fn without_the_setting_the_latex_shows_as_written() {
    let mut page = shown("a $x^2$ and $$y$$");
    page.state_mut().math = false;
    page.run_steps(2);
    assert!(seen(&page).contains("a $x^2$ and $$y$$"));
    assert!(drawn(&page).is_empty());

    let answer = Answer {
        text: "a $x^2$ b".into(),
        streaming: false,
        math: false,
        thread: Some("a"),
        width: 680.0,
        height: 0.0,
        scroll: 0.0,
        colors: None,
    };
    let page = self::page(answer, 1.0);
    assert!(page.ctx.plugin_opt::<Store>().is_none());
    // No more than with it on, where there is no formula.
    let page = shown("It costs $5 and $10.");
    assert!(page.ctx.plugin_opt::<Store>().is_none());
}

/// A file's chip is named after its path, and the dollars of its label pair with none around it.
#[test]
fn a_files_label_is_no_formula() {
    for (label, address) in [
        ("$org-$repo.ts", "/r/$org-$repo.ts"),
        ("\\_app.$org.$repo.tsx", "/r/_app.%24org.%24repo.tsx:6"),
        ("$org/$repo.ts", "/r/$org/$repo.ts"),
        ("routes/$id/[slug].tsx", "/r/routes/$id/[slug].tsx"),
    ] {
        let page = shown(&format!("Pay $5 for [{label}]({address}) then $y$."));
        let words = seen(&page);
        assert!(words.contains("Pay $5 for"), "{label}: {words}");
        assert!(words.contains(" then "), "{label}: {words}");
        assert!(!words.contains("$y$"), "{label}: {words}");
        assert_eq!(store(&page, Store::kept).0, 1, "{label}");
    }
}

/// The first galley with words, its place, and its baseline where `wanted` stands.
fn baseline(page: &Page, wanted: char) -> f32 {
    for shape in &page.output().shapes {
        let Shape::Text(text) = &shape.shape else {
            continue;
        };
        for row in &text.galley.rows {
            if let Some(glyph) = row.row.glyphs.iter().find(|glyph| glyph.chr == wanted) {
                return text.pos.y + row.pos.y + glyph.pos.y;
            }
        }
    }
    panic!("{wanted} is not shown");
}

/// At any scale, on whole pixels: never blurred, and on the baseline of the words.
#[test]
fn a_formula_sits_on_the_baseline_and_on_whole_pixels() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for tex in ["x", "\\frac{x}{2}", "\\sum_i x_i", "x_{y_z}"] {
            let mut page = shown(&format!("Qa ${tex}$ b"));
            page.set_pixels_per_point(scale);
            page.run_steps(2);
            typeset(&mut page);
            let [(rect, ..)] = drawn(&page)[..] else {
                panic!("{tex} at {scale}");
            };
            for edge in [rect.left(), rect.top(), rect.right(), rect.bottom()] {
                let pixels = edge * scale;
                assert!((pixels - pixels.round()).abs() < 0.01, "{tex} at {scale}");
            }
            let formula = Formula::new(tex, false);
            let laid = super::super::typeset::typeset(&formula).expect("a formula");
            let em = 14.0 * 1.21 * scale;
            let extent = Extent::new(&laid, em);
            assert_eq!((rect.width() * scale).round() as i32, extent.width);
            let on = rect.top() * scale - extent.top as f32;
            let words = baseline(&page, 'Q') * scale;
            assert!((on - words).abs() <= 0.51, "{tex} at {scale}: {on} {words}");
        }
    }
}

/// It goes to the next line whole, and never lies over a word.
#[test]
fn a_formula_wraps_as_a_word_does() {
    let text = "aaaa bbbb $x + y + z$ cccc $w$, dddd $u$$v$ eeee";
    let mut lines = std::collections::BTreeSet::new();
    for width in (90..500).step_by(7) {
        let page = wide(text, width as f32);
        let images = drawn(&page);
        assert_eq!(images.len(), 4, "at {width}");
        // The tile's own margin, which holds no ink here.
        let inks = images.iter().map(|(rect, ..)| rect.shrink2(vec2(5.0, 0.0)));
        let inks: Vec<Rect> = inks.collect();
        for ink in &inks {
            let column = LEFT - 1.0..=LEFT + width as f32 + 1.0;
            assert!(column.contains(&ink.left()), "at {width}: {ink}");
            assert!(column.contains(&ink.right()), "at {width}: {ink}");
        }
        let mut words = Vec::new();
        for shape in &page.output().shapes {
            let Shape::Text(text) = &shape.shape else {
                continue;
            };
            lines.insert(text.galley.rows.len());
            for row in &text.galley.rows {
                // Its LaTeX is on its line, whole.
                let line = row.text();
                assert_eq!(line.matches("\\(").count(), line.matches("\\)").count());
                for glyph in &row.row.glyphs {
                    if glyph.chr.is_ascii_alphabetic() && glyph.font_height > 1.0 {
                        let at = text.pos + row.pos.to_vec2() + glyph.pos.to_vec2();
                        let size = vec2(glyph.advance_width, 4.0);
                        words.push(Rect::from_min_size(at - vec2(0.0, 4.0), size));
                    }
                }
            }
        }
        assert_eq!(words.len(), 20, "at {width}");
        for (index, ink) in inks.iter().enumerate() {
            for other in words.iter().chain(&inks[index + 1..]) {
                let common = ink.intersect(*other);
                let over = common.width() > 1.0 && common.height() > 1.0;
                assert!(!over, "at {width}: {ink} over {other}");
            }
        }
    }
    assert!(lines.len() > 2, "{lines:?}");
}

#[test]
fn a_formula_on_its_own_line_is_centred() {
    let page = shown("before $$x + y$$ after");
    let [(rect, ..)] = drawn(&page)[..] else {
        panic!("no formula");
    };
    assert!((rect.center().x - (LEFT + 340.0)).abs() <= 1.5, "{rect}");
    assert!(baseline(&page, 'b') < rect.top());
    assert!(baseline(&page, 'a') > rect.bottom());
}

/// Wider than the answer, it is cut there and scrolls; the answer stays as wide as it was.
#[test]
fn a_wide_formula_scrolls_in_its_place() {
    let sum = (0..60).map(|n| format!("x_{{{n}}}+")).collect::<String>();
    for text in [
        format!("before\n\n$${sum}y$$\n\nafter"),
        format!("before ${sum}y$ after"),
    ] {
        let mut page = shown(&text);
        typeset(&mut page);
        let images = drawn(&page);
        let (first, _, cut) = images[0];
        assert!(images.len() > 1 || first.width() > 1_000.0);
        assert!(cut.left() >= LEFT - 1.0 && cut.right() <= LEFT + 681.0);
        page.event(Event::PointerMoved(pos2(300.0, first.center().y)));
        page.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(-200.0, 0.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        page.run_steps(12);
        let (scrolled, _, still) = drawn(&page)[0];
        assert_eq!(cut, still);
        assert!(scrolled.left() < first.left() - 100.0, "{scrolled}");
    }
}

/// The row is as high as its formula asks, and the words around keep their distance.
#[test]
fn a_tall_formula_makes_room() {
    let flat = shown("one\n\ntwo a b\n\nthree").state().height;
    let same = shown("one\n\ntwo $a$ b\n\nthree").state().height;
    assert!((same - flat).abs() <= 1.0, "{same} {flat}");
    let page = shown("one\n\ntwo $\\dfrac{\\dfrac{a}{b}}{\\dfrac{c}{d}}$ b\n\nthree");
    assert!(page.state().height > flat + 20.0);
    let (rect, ..) = drawn(&page)[0];
    let above = baseline(&page, 'n');
    let below = baseline(&page, 'h');
    // The tile reaches a quarter of an em further than the formula.
    assert!(rect.top() + 5.0 > above && rect.bottom() - 5.0 < below - 8.0);
}

/// A list's marker stays by the first line of its item, which a formula may lower.
#[test]
fn a_marker_goes_with_the_line_of_a_tall_formula() {
    let tall = "\\dfrac{a}{\\dfrac{b}{\\dfrac{c}{d}}}";
    let markers = |text: &str| {
        let page = shown(text);
        let shapes = page.output().shapes.iter();
        let dots = shapes.filter_map(|shape| match &shape.shape {
            Shape::Circle(circle) => Some(circle.center.y),
            _ => None,
        });
        let letters = ['p', 'q', 's'].map(|letter| baseline(&page, letter));
        // An item's comes after those within it.
        let mut dots: Vec<f32> = dots.collect();
        dots.sort_by(f32::total_cmp);
        assert_eq!(dots.len(), 3, "{text}");
        [0, 1, 2].map(|n| (letters[n] - dots[n]).round())
    };
    let plain = markers("- p\n- q\n  - s");
    assert_eq!(plain[0], plain[1]);
    assert_eq!(markers(&format!("- p ${tall}$\n- q\n  - s")), plain);
    assert_eq!(markers(&format!("- p\n- q\n  - s ${tall}$")), plain);
    // One lower in the item changes nothing for it.
    assert_eq!(markers(&format!("- p\n\n  ${tall}$\n- q\n  - s")), plain);
}

/// The words of `text` go with the page's colours, and its formulas with them.
#[test]
fn a_formula_has_the_colour_of_the_words_around_it() {
    let words = Color32::from_rgb(20, 30, 40);
    let mut page = shown("a $x$ b");
    let before = drawn(&page)[0].1;
    page.state_mut().colors = Some((words, Color32::WHITE));
    page.run_steps(2);
    assert_ne!(before, words);
    assert_eq!(drawn(&page)[0].1, words);
    // Neither typeset nor drawn again for it.
    assert_eq!(store(&page, |store| store.asked), 1);
    assert_eq!(store(&page, Store::kept), (1, 1));
    // In a heading, in a link.
    page.state_mut().text = "[a $x$](https://example.com/a)".into();
    typeset(&mut page);
    assert_ne!(drawn(&page).last().expect("a formula").1, words);
}

/// 500 formulas, written a few characters at a time: each is typeset once.
#[test]
fn an_answer_that_streams_typesets_each_formula_once() {
    let line = |n: usize| match n % 5 {
        0 => format!("- item $a_{{{n}}}$\n"),
        1 => format!("\n$$\n\\sum_{{i={n}}} x_i\n$$\n\n"),
        2 => format!("then \\(b^{{{n}}}\\) and\n"),
        3 => format!("\\[c_{{{n}}}\\]\n\n"),
        _ => format!("costs $5, or $d_{{{n}}}$.\n\n"),
    };
    let text: String = (0..500).map(line).collect();
    let mut page = shown("");
    page.state_mut().streaming = true;
    let mut most = 0;
    let mut end = 0;
    while end < text.len() {
        end = (end + 61).min(text.len());
        page.state_mut().text = text[..end].into();
        page.run_steps(1);
        let found = super::formulas_in(&text[..end], true).len();
        let asked = store(&page, |store| store.asked);
        assert_eq!(asked, found, "at {end}");
        // Never a formula back to text, nor one that waits.
        let kept = store(&page, Store::kept).0;
        assert!(kept >= most, "at {end}");
        most = kept;
    }
    page.state_mut().streaming = false;
    typeset(&mut page);
    page.run_steps(10);
    assert_eq!(store(&page, |store| store.asked), 500);
    assert_eq!(store(&page, Store::kept).0, 500);
    assert!(!seen(&page).contains('_'), "{}", seen(&page));
}

/// A formula cut by the end of what has come is text until its delimiter does, whichever the cut.
#[test]
fn a_formula_split_between_two_chunks_shows_once_whole() {
    let text = "a \\(x^2 + y\\) b $z^3$ c";
    let mut page = shown("");
    page.state_mut().streaming = true;
    for end in 1..=text.len() {
        page.state_mut().text = text[..end].into();
        typeset(&mut page);
        // Until what follows it has come: `$5-$` may be the start of `$5-$10`.
        let formulas = ['b', 'c']
            .iter()
            .filter(|after| text[..end].contains(**after));
        assert_eq!(drawn(&page).len(), formulas.count(), "{:?}", &text[..end]);
        let words = seen(&page);
        assert_eq!(words.contains("x^2"), (7..15).contains(&end), "{words}");
    }
}

/// Past what a frame can bear, a formula shows as text until its thread has typeset it.
#[test]
fn a_heavy_formula_is_typeset_beside_the_interface() {
    let heavy = format!("a $${}$$ b", "\\frac{x}{y}+".repeat(100) + "z");
    let mut page = shown(&heavy);
    typeset(&mut page);
    assert_eq!(store(&page, |store| store.asked), 1);
    assert!(!drawn(&page).is_empty());
    assert!(!seen(&page).contains("frac"));
    // Another in its place: its LaTeX, with its delimiters, then the formula. What the thread has
    // done only shows in the next frame.
    page.state_mut().text = heavy.replace("z$", "w$");
    page.step();
    assert_eq!(store(&page, Store::waiting), 1);
    assert!(seen(&page).contains("\\[\\frac{x}{y}+"));
    typeset(&mut page);
    assert!(!seen(&page).contains("frac"));
    // Nothing is left that would draw again.
    let delay = |page: &Page| {
        let viewports = page.output().viewport_output.values();
        viewports.map(|output| output.repaint_delay).min()
    };
    for _ in 0..1_000 {
        page.run_steps(3);
        if delay(&page) == Some(std::time::Duration::MAX) {
            return;
        }
        // The thread asks for one frame more as it ends.
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("it still draws: {:?}", delay(&page));
}

#[test]
fn the_formulas_of_a_thread_leave_with_it() {
    let text: String = (0..50).map(|n| format!("$x_{{{n}}}$ ")).collect();
    let heavy = "\\frac{x}{y}+".repeat(100) + "z";
    let mut page = shown(&format!("{text} $${heavy}$$"));
    typeset(&mut page);
    assert_eq!(store(&page, Store::kept).0, 51);
    // Another answer of the same thread: they are there when the reader is back.
    page.state_mut().text = "no formula".into();
    page.run_steps(3);
    assert_eq!(store(&page, Store::kept).0, 51);
    page.state_mut().thread = Some("b");
    page.run_steps(3);
    assert_eq!(store(&page, Store::kept), (0, 0));
    assert_eq!(store(&page, |store| store.settled.len()), 0);
    // Those that waited are not typeset for nobody.
    let slow = |n: usize| format!("${}{n}$ ", "\\TeX ".repeat(100));
    page.state_mut().text = (0..300).map(slow).collect();
    page.step();
    assert!(store(&page, Store::waiting) >= 300);
    page.state_mut().text = String::new();
    page.state_mut().thread = Some("a");
    page.run_steps(2);
    assert!(store(&page, Store::waiting) <= 1);
    // One that is still being typeset when its thread leaves comes to nobody.
    page.state_mut().text = format!("$${heavy}1$$");
    page.step();
    page.state_mut().text = String::new();
    page.state_mut().thread = None;
    typeset(&mut page);
    assert_eq!(store(&page, Store::kept), (0, 0));
}

/// Beyond the bound, a formula is text, and the page goes on.
#[test]
fn no_more_formulas_are_kept_than_the_bound() {
    let text: String = (0..MOST + 50).map(|n| format!("$x_{{{n}}}$ ")).collect();
    let mut page = shown(&text);
    typeset(&mut page);
    assert_eq!(store(&page, Store::kept).0, MOST);
    assert_eq!(store(&page, |store| store.asked), MOST);
    assert!(seen(&page).contains(&format!("\\(x_{{{}}}\\)", MOST + 49)));
    // The next page takes the place of the last.
    page.state_mut().text = text.replace("x_", "y_");
    page.run_steps(2);
    typeset(&mut page);
    page.run_steps(2);
    assert_eq!(store(&page, Store::kept).0, MOST);
}

/// The pixels of the scales that a window went through do not add up.
#[test]
fn no_more_pixels_are_kept_than_the_bound() {
    let mut page = shown("$\\rule{39em}{49em}$ $\\rule{39em}{49em}$");
    let mut drew = 0.0;
    for step in 0..20 {
        let scale = 2.0 + step as f32 / 100.0;
        page.set_pixels_per_point(scale);
        page.run_steps(1);
        // The zoom took its share of the window.
        page.set_size(vec2(720.0, 900.0));
        page.run_steps(2);
        typeset(&mut page);
        let tiles = drawn(&page).into_iter().map(|(rect, ..)| rect.area());
        let frame = tiles.sum::<f32>() * scale * scale;
        drew += frame;
        let kept = store(&page, |store| store.pixels);
        assert!(kept <= MOST_PIXELS + 2 * frame as usize, "{kept} at {step}");
    }
    // Without the bound, they would be past it by now.
    assert!(drew as usize > 2 * MOST_PIXELS, "{drew} in all");
}

/// A table gives a formula the width and the height it asks.
#[test]
fn a_tables_cells_hold_their_formulas() {
    let sum = (0..14).map(|n| format!("x_{{{n}}}+")).collect::<String>();
    let table = format!(
        "| k | v |\n|---|---|\n| $\\dfrac{{\\dfrac{{a}}{{b}}}}{{\\dfrac{{c}}{{d}}}}$ | p |\n| q | ${sum}y$ |\n| s | u |"
    );
    let page = shown(&table);
    // In a narrower answer the table scrolls, and not the formula within its cell.
    let narrow = wide(&table, 440.0);
    let rows = |page: &Page| baseline(page, 'u') - baseline(page, 'q');
    assert_eq!(rows(&narrow), rows(&page));
    let [(tall, ..), (long, _, cut)] = drawn(&page)[..] else {
        panic!("two formulas");
    };
    assert!(baseline(&page, 'k') < tall.top() + 5.0);
    assert!(baseline(&page, 'q') - 10.0 > tall.bottom() - 5.0);
    assert!(long.width() > 400.0, "wider than a cell of words");
    // The tile's own margin holds no ink.
    let ink = long.shrink2(vec2(5.0, 0.0));
    assert!(cut.contains_rect(ink), "{long} in {cut}");
}

/// What shows words alone shows the LaTeX: the name of a chip, code written in HTML.
#[test]
fn a_chip_and_the_code_of_html_show_the_latex() {
    let page = shown("a [on $x^2$](t3-thread://v1/abc) b");
    let words = seen(&page).replace('\u{a0}', " ");
    assert!(words.contains("on $x^2$"), "{words}");
    let page = shown("a <code>x $y^2$</code> b");
    assert!(seen(&page).contains("x \\(y^2\\)"), "{}", seen(&page));
}

/// Its LaTeX as code, with RaTeX's words under the pointer, among words that stay.
#[test]
fn a_refused_formula_is_code_that_says_why() {
    for (tex, why) in [
        ("\\foo{x}", "Undefined control sequence: \\foo"),
        ("x^2^3", "Double superscript"),
        (
            "\\href{https://example.com}{x}",
            "Links, images and HTML are not",
        ),
        ("\\def\\a{b}\\a", "Definitions are not"),
    ] {
        for text in [
            format!("one \\({tex}\\) two"),
            format!("one \\[{tex}\\] two"),
        ] {
            let mut page = shown(&text);
            let words = seen(&page);
            assert!(words.contains(tex), "{words}");
            assert!(!words.contains("\\(") && !words.contains("\\["), "{words}");
            assert!(words.contains("one") && words.contains("two"));
            assert!(drawn(&page).is_empty());
            let middle = place(&page, tex.chars().nth(1).unwrap());
            page.event(Event::PointerMoved(middle));
            page.run_steps(60);
            assert!(seen(&page).contains(why), "{tex}: {}", seen(&page));
        }
    }
}

/// A fault while a formula is drawn costs that formula alone.
#[test]
fn a_formula_that_cannot_be_drawn_is_code() {
    let mut page = shown("a $x^2$ and $y$ b");
    let formula = Arc::new(Formula::new("x^2", false));
    let laid = super::super::typeset::typeset(&formula).expect("a formula");
    // Its place is past what an integer counts.
    let nowhere = Extent {
        left: i32::MAX,
        ..Extent::new(&laid, 20.0)
    };
    let key = (Owner::thread(Some("a")), formula);
    let ctx = page.ctx.clone();
    let store = ctx.plugin::<Store>();
    let drawn_there = store.lock().tile(
        &ctx,
        &key,
        &Arc::new(laid),
        &nowhere,
        (1, 0),
        Color32::WHITE,
    );
    assert_eq!(drawn_there, None);
    page.run_steps(2);
    assert!(seen(&page).contains("x^2"), "{}", seen(&page));
    assert_eq!(drawn(&page).len(), 1);
}

/// The middle of the first `wanted` of the first text.
fn place(page: &Page, wanted: char) -> Pos2 {
    let shapes = page.output().shapes.iter();
    let mut texts = shapes.filter_map(|shape| match &shape.shape {
        Shape::Text(text) => Some(text),
        _ => None,
    });
    let text = texts.next().expect("a text");
    for row in &text.galley.rows {
        if let Some(glyph) = row.row.glyphs.iter().find(|glyph| glyph.chr == wanted) {
            let at = text.pos + row.pos.to_vec2() + glyph.pos.to_vec2();
            return at + vec2(glyph.advance_width / 2.0, -4.0);
        }
    }
    panic!("no {wanted}");
}

/// What copying gives, once the pointer has gone from `from` to `to` with its button down.
fn copied(page: &mut Page, from: Pos2, to: Pos2) -> String {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    page.event(Event::PointerMoved(from));
    page.event(button(from, true));
    page.event(Event::PointerMoved(from.lerp(to, 0.5)));
    page.event(Event::PointerMoved(to));
    page.run_steps(1);
    page.event(button(to, false));
    copy(page)
}

fn copy(page: &mut Page) -> String {
    page.event(Event::Copy);
    page.run_steps(1);
    let commands = page.output().platform_output.commands.iter();
    let mut texts = commands.filter_map(|command| match command {
        OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    });
    texts.next().unwrap_or_default()
}

#[test]
fn a_formula_copies_its_latex_with_its_delimiters() {
    let end = pos2(LEFT + 679.0, 800.0);
    for (text, wanted) in [
        ("a $x^2 + y$ b", "a \\(x^2 + y\\) b"),
        ("a $$x$$ b", "a\\[\nx\n\\]\n\nb"),
        (
            "- a \\(x\\)\n- **b $y$**",
            "- a \\(x\\)\n- **b** **\\(y\\)**",
        ),
        ("a $\\foo$ b", "a \\(\\foo\\) b"),
    ] {
        let mut page = shown(text);
        let start = place(&page, 'a') - vec2(6.0, 0.0);
        assert_eq!(copied(&mut page, start, end), wanted, "{text}");
    }
    // Pressed or left within the formula, as when all of it is taken.
    let mut page = shown("a $x + y + z$ b");
    let formula = drawn(&page)[0].0.center();
    assert_eq!(copied(&mut page, formula, end), "\\(x + y + z\\) b");
    let mut page = shown("a $x + y + z$ b");
    let start = pos2(LEFT, 20.0);
    assert_eq!(copied(&mut page, start, formula), "a \\(x + y + z\\)");
    // The words beside it alone.
    let mut page = shown("a $x + y + z$ b");
    let after = place(&page, 'b') - vec2(4.0, 0.0);
    assert_eq!(copied(&mut page, after, end), "b");
}

/// "Select All" and a citation take the text as it is: nothing in it but the LaTeX.
#[test]
fn a_plain_copy_holds_no_hidden_character() {
    let mut page = shown("a $x^2$ b, $$y$$ c");
    page.ctx.plugin::<CopyCleanup>().lock().select_all = true;
    page.run_steps(1);
    assert_eq!(copy(&mut page), "a \\(x^2\\) b,\n\\[y\\]\nc");
    page.ctx.plugin::<CopyCleanup>().lock().select_all = false;

    let plugin = page.ctx.plugin::<CopyCleanup>();
    (plugin.lock().capture, plugin.lock().capture_plain) = (20, true);
    copied(&mut page, pos2(LEFT, 14.0), pos2(LEFT + 679.0, 800.0));
    let captured = plugin.lock().captured.take();
    assert_eq!(captured.as_deref(), Some("a \\(x^2\\) b,\n\\[y\\]\nc"));
}

/// "Select All" gives the text of each formula, whatever its place shows: a line break may end a
/// comment, and one that is refused is a formula all the same.
#[test]
fn select_all_gives_each_formula_as_it_was_written() {
    for (text, wanted) in [
        ("a $x^2 + y$ b", "a \\(x^2 + y\\) b"),
        (
            "a\n\n\\[\nx % note\n+ y\n\\]\n\nb",
            "a\n\n\\[\nx % note\n+ y\n\\]\n\nb",
        ),
        (
            "a\n\n$$\nx \\\\\ny\n$$\n\nb",
            "a\n\n\\[\nx \\\\\ny\n\\]\n\nb",
        ),
        ("a $\\foo$ b", "a \\(\\foo\\) b"),
        ("a **b $\\foo$** $x$, c", "a b \\(\\foo\\) \\(x\\), c"),
        ("- a $x$\n- $y$ $z$ b", "a \\(x\\)\n\n\\(y\\) \\(z\\) b"),
    ] {
        let mut page = shown(text);
        page.ctx.plugin::<CopyCleanup>().lock().select_all = true;
        page.run_steps(1);
        assert_eq!(copy(&mut page), wanted, "{text}");
    }
}

/// What a text wrote of its own is copied with it, on a page that shows formulas.
#[test]
fn a_copy_keeps_the_empty_characters_of_the_text() {
    let end = pos2(LEFT + 679.0, 800.0);
    for text in [
        "a c\u{200b}d $x$ b",
        "a c\u{200b}\u{200b}d $x$ e\u{200b}f b",
        "a $x$\u{200b} b",
        "$x$ b\u{200b}",
    ] {
        let wanted = text.replace("$x$", "\\(x\\)");
        let mut page = shown(text);
        page.ctx.plugin::<CopyCleanup>().lock().select_all = true;
        page.run_steps(1);
        assert_eq!(copy(&mut page), wanted, "{text:?}");
        page.ctx.plugin::<CopyCleanup>().lock().select_all = false;
        let plugin = page.ctx.plugin::<CopyCleanup>();
        (plugin.lock().capture, plugin.lock().capture_plain) = (20, true);
        copied(&mut page, pos2(LEFT, 14.0), end);
        let captured = plugin.lock().captured.take();
        assert_eq!(captured.as_deref(), Some(wanted.as_str()), "{text:?}");
    }
    // From within a formula: what holds its room is no text.
    let mut page = shown("a $x + y + z$ b");
    let within = drawn(&page)[0].0.left_center() + vec2(12.0, 0.0);
    let plugin = page.ctx.plugin::<CopyCleanup>();
    (plugin.lock().capture, plugin.lock().capture_plain) = (20, true);
    copied(&mut page, within, end);
    let captured = plugin.lock().captured.take();
    assert_eq!(captured.as_deref(), Some(" b"));
    // In a block of code, beside a formula that reaches over its indentation: egui leaves out of a
    // selection what is not under it.
    let mut page = shown("$x + y$\n\n```\nc\u{200b}d\n```");
    let copied = copied(&mut page, pos2(LEFT, 14.0), end);
    assert_eq!(copied, "\\(x + y\\)\n\n```\nc\u{200b}d\n```");
}

#[test]
fn a_screen_reader_reads_the_latex() {
    let page = shown("The area $\\pi r^2$ grows.");
    let mut read = String::new();
    let mut nodes = vec![page.root()];
    while let Some(node) = nodes.pop() {
        read += &node.accesskit_node().value().unwrap_or_default();
        nodes.extend(node.children());
    }
    let read = read.replace('\u{200b}', "").replace('\u{a0}', " ");
    assert!(read.contains("The area \\(\\pi r^2\\) grows."), "{read}");
}

/// The atlas of the client's texts keeps its size: the fonts of KaTeX never enter it.
#[test]
fn the_atlas_of_the_texts_stays_as_it_was() {
    let atlas = |page: &Page| page.ctx.fonts(|fonts| fonts.font_image_size());
    let words = "It is $5: The energy, (E = mc^2) [a_b] {c} \\sum + - / * | & 0123456789";
    let mut page = shown(words);
    let before = atlas(&page);
    page.state_mut().text =
        format!("{words}\n\n$E = mc^2$ \\(\\sum_{{i}} \\frac{{a}}{{b}}\\) $$x$$");
    typeset(&mut page);
    assert_eq!(drawn(&page).len(), 3);
    assert_eq!(atlas(&page), before);
}

/// How a word at rest is drawn, against the texts of the same letters: neither shape nor place.
#[test]
fn the_words_around_stay_where_they_were() {
    let letters = |page: &Page| {
        let mut places = BTreeMap::new();
        for shape in &page.output().shapes {
            if let Shape::Text(text) = &shape.shape {
                let row = &text.galley.rows[0];
                for glyph in &row.row.glyphs {
                    if glyph.font_height > 1.0 {
                        let at = text.pos + row.pos.to_vec2() + glyph.pos.to_vec2();
                        places.insert(glyph.chr, (at.x, at.y));
                    }
                }
            }
        }
        places
    };
    let plain = letters(&shown("abc def"));
    let with = letters(&shown("abc def $x$"));
    for letter in "abcdef".chars() {
        assert_eq!(plain[&letter], with[&letter], "{letter}");
    }
}
