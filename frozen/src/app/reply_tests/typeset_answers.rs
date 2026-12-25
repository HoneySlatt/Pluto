//! Formulas in a thread's answers and files, once "Render math" is on; and the line being read, which
//! stays where it is when one above it is typeset.

use super::growing_answers::{answered, lines, read, stays};
use super::opened_at_prompt::{item, offset, showing, top_of, wheel};
use super::side_by_side::content;
use super::*;
use crate::ui::math::{kept, waiting};

const SETTING: &str = "mathRenderingEnabled";

/// Too heavy for the interface's thread, and much higher typeset than as text.
fn tall(name: &str) -> String {
    let rows: String = (0..30)
        .map(|n| format!("{name}_{{{n}}} &= \\frac{{{n}}}{{y}} \\\\ "))
        .collect();
    format!("$$\\begin{{aligned}}{rows}\\end{{aligned}}$$")
}

/// As heavy, and one line high once typeset.
fn flat(name: &str) -> String {
    let sum: String = (0..100).map(|n| format!("{name}_{{{n}}} + ")).collect();
    format!("$${sum} z$$")
}

/// The line is where it was, within the pixel that a line's height of 22.75 points leaves.
fn holds(desk: &Desk, (line, at): (&str, i32)) {
    let now = top_of(desk, line);
    let near = now.is_some_and(|now| (now - at).abs() <= 1);
    assert!(near, "{line}: {now:?}, and it was at {at}");
}

/// Draws until nothing waits to be typeset. The line `kept` is where it was in every frame.
fn typeset(desk: &mut Desk, kept: Option<(&str, i32)>) {
    for _ in 0..2_000 {
        desk.harness.step();
        if let Some(kept) = kept {
            holds(desk, kept);
        }
        if waiting(&desk.harness.ctx) == 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("still typesetting");
}

/// The answer with `formula` between its lines 99 and 100, typeset.
fn with(formula: &str) -> Desk {
    let mut desk = answered(formula);
    desk.app().client_settings[SETTING] = json!(true);
    typeset(&mut desk, None);
    desk.steps(3);
    desk
}

/// The answer changes to one with another formula, which first shows as text.
fn change(desk: &mut Desk, formula: &str) {
    let text = format!("{}{formula}\n\n{}", lines(0, 100), lines(100, 200));
    becomes(desk, item("a", "m", "assistant_message", 2, &text));
}

/// An item of the thread `a` changes, and nothing is drawn yet.
fn becomes(desk: &mut Desk, item: Value) {
    desk.sequence += 1;
    let event = json!({"kind": "event", "sequence": desk.sequence,
        "event": {"type": "turn-item.updated", "threadId": "a", "occurredAt": AT,
            "payload": item}});
    let event = Event::Data(Route::Thread("a".into()), event);
    desk.events.send(event).expect("the client listens");
}

/// `act` changes a formula above the lines read, which first shows as text: they stay where they are.
fn typesets_late(desk: &mut Desk, act: impl FnOnce(&mut Desk)) {
    read(desk, "line 110", 0.0);
    assert_eq!(top_of(desk, "line 99"), None, "the formula is above");
    let at = top_of(desk, "line 112").expect("the line shows");
    let from = offset(desk, "a");
    act(desk);
    let mut moved = 0.0f32;
    for _ in 0..2_000 {
        desk.harness.step();
        holds(desk, ("line 112", at));
        moved = moved.max((offset(desk, "a") - from).abs());
        if waiting(&desk.harness.ctx) == 0 && moved > 0.0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(moved > 50.0, "it was text for a time: {moved}");
    stays(desk, "line 112", |desk| desk.steps(20));
    // Once typeset, it is exactly where it was: nothing adds up.
    assert_eq!(top_of(desk, "line 112"), Some(at));
    assert_eq!(offset(desk, "a"), from);
}

#[test]
fn a_formula_typeset_late_above_moves_no_line_read() {
    for formula in [tall, flat] {
        let mut desk = with(&formula("x"));
        typesets_late(&mut desk, |desk| change(desk, &formula("w")));
    }
}

/// The top of the view cuts the formula: the text under it is read.
#[test]
fn a_formula_cut_by_the_top_moves_no_line_under_it() {
    let mut desk = with(&tall("x"));
    read(&mut desk, "line 100", 100.0);
    assert_eq!(top_of(&desk, "line 99"), None);
    let at = top_of(&desk, "line 100").expect("the line shows");
    change(&mut desk, &tall("w"));
    typeset(&mut desk, Some(("line 100", at)));
    stays(&mut desk, "line 100", |desk| desk.steps(20));
}

/// Turned on while an answer is read from its middle.
#[test]
fn the_setting_moves_no_line_read() {
    let mut desk = answered(&tall("x"));
    read(&mut desk, "line 110", 0.0);
    let from = offset(&mut desk, "a");
    let at = top_of(&desk, "line 112").expect("the line shows");
    desk.app().client_settings[SETTING] = json!(true);
    typeset(&mut desk, Some(("line 112", at)));
    stays(&mut desk, "line 112", |desk| desk.steps(5));
    assert!(offset(&mut desk, "a") > from + 300.0);
}

fn conversation(text: &str) -> Value {
    let items = vec![
        item("a", "p", "user_message", 1, "Why is $x^2$ or \\(y\\) so?"),
        item("a", "m", "assistant_message", 2, text),
    ];
    showing("a", items)
}

/// What is seen of the texts: a typeset formula's LaTeX is there without ink.
fn seen(desk: &Desk) -> String {
    let mut out = String::new();
    for shape in &desk.harness.output().shapes {
        if let egui::Shape::Text(text) = &shape.shape {
            let job = &text.galley.job;
            let inked = |section: &&egui::text::LayoutSection| {
                section.format.color != egui::Color32::TRANSPARENT
            };
            for section in job.sections.iter().filter(inked) {
                out += &job.text[section.byte_range.start.0..section.byte_range.end.0];
            }
            out.push('\n');
        }
    }
    out
}

#[test]
fn answers_are_typeset_and_prompts_are_not() {
    let mut desk = Desk::new();
    content(&mut desk, "a", conversation("Since $z^3$ and \\[w^4\\]"));
    desk.app().composer = "and $v^5$?".into();
    desk.steps(3);
    // Off, as the client starts.
    let words = seen(&desk);
    assert!(words.contains("Since $z^3$ and [w^4]"), "{words}");
    desk.app().client_settings[SETTING] = json!(true);
    typeset(&mut desk, None);
    desk.steps(2);
    let words = seen(&desk);
    assert!(words.contains("Since ") && !words.contains("z^3") && !words.contains("w^4"));
    assert!(words.contains("x^2") && words.contains("$v^5$"), "{words}");
    // Another server, or the same one back: nothing to ask it.
    desk.drop_connection();
    let words = seen(&desk);
    assert!(!words.contains("z^3"), "{words}");
    assert!(
        desk.requests()
            .iter()
            .all(|(key, ..)| !key.contains("math"))
    );
}

fn plan(text: &str) -> Value {
    json!({"id": "l", "threadId": "a", "type": "proposed_plan", "ordinal": 2,
        "status": "completed", "planId": "plan-a", "markdown": text,
        "startedAt": AT, "updatedAt": AT})
}

/// The thread `a`, whose prompt has this plan for an answer.
fn planned(text: &str) -> Desk {
    let mut desk = Desk::new();
    let prompt = item("a", "p", "user_message", 1, "a prompt");
    content(&mut desk, "a", showing("a", vec![prompt, plan(text)]));
    desk.app().client_settings["composerCollapseOnScroll"] = json!(false);
    desk.steps(5);
    desk
}

/// As T3's card: its text through the same Markdown as an answer's, its title through none.
#[test]
fn a_plan_is_typeset_as_an_answer_is() {
    let mut desk = planned("# Bound $t^9$\n\nSince $z^3$ and\n\n\\[w^4\\]\n\nwe go.");
    let words = seen(&desk);
    assert!(words.contains("Since $z^3$ and"), "{words}");
    desk.app().client_settings[SETTING] = json!(true);
    typeset(&mut desk, None);
    desk.steps(2);
    let words = seen(&desk);
    assert!(
        words.contains("Since ") && words.contains("we go."),
        "{words}"
    );
    assert!(!words.contains("z^3") && !words.contains("w^4"), "{words}");
    assert!(words.contains("Bound $t^9$"), "{words}");
    assert_eq!(kept(&desk.harness.ctx), 2);
}

/// A plan read from its middle, as an answer is.
#[test]
fn a_formula_typeset_late_in_a_plan_moves_no_line_read() {
    for formula in [tall, flat] {
        let text =
            |name: &str| format!("{}{}\n\n{}", lines(0, 100), formula(name), lines(100, 200));
        let mut desk = planned(&text("x"));
        desk.app().client_settings[SETTING] = json!(true);
        for _ in 0..60 {
            if desk.shows("Expand plan") {
                break;
            }
            wheel(&mut desk, 400.0);
        }
        desk.click("Expand plan");
        typeset(&mut desk, None);
        wheel(&mut desk, -20_000.0);
        typesets_late(&mut desk, |desk| becomes(desk, plan(&text("w"))));
    }
}

/// Out of sight in their thread, formulas stay for the reader's return; another thread drops them.
#[test]
fn a_threads_formulas_stay_until_another_shows() {
    let mut desk = Desk::new();
    desk.app().client_settings[SETTING] = json!(true);
    let items = vec![
        item("a", "p", "user_message", 1, "a prompt"),
        item("a", "m", "assistant_message", 2, "Since $z^3$ and $w^4$"),
        item("a", "q", "user_message", 3, "another"),
        item("a", "n", "assistant_message", 4, &lines(0, 400)),
    ];
    content(&mut desk, "a", showing("a", items));
    desk.app().client_settings["composerCollapseOnScroll"] = json!(false);
    desk.steps(5);
    for _ in 0..60 {
        if kept(&desk.harness.ctx) > 0 {
            break;
        }
        wheel(&mut desk, 900.0);
    }
    assert_eq!(kept(&desk.harness.ctx), 2, "they are in sight");
    wheel(&mut desk, -6_000.0);
    assert!(!desk.texts().iter().any(|(text, _)| text.contains("Since")));
    assert_eq!(kept(&desk.harness.ctx), 2);
    desk.select("b");
    desk.steps(3);
    assert_eq!(kept(&desk.harness.ctx), 0);
}

#[test]
fn a_markdown_file_is_typeset_too() {
    let mut desk = Desk::new();
    let file = json!({"relativePath": "notes.md", "truncated": false,
        "contents": "# Notes on $a^2$\n\nThen\n\n```math\nb^3\n```\n\n    $c^4$\n"});
    let key = "/fixture/demo\0notes.md".to_owned();
    desk.app().files.reads.insert(key, Ok(file));
    desk.app().files.render_markdown = true;
    desk.app().open_file("notes.md".into());
    desk.steps(5);
    let words = seen(&desk);
    assert!(words.contains("Notes on $a^2$"), "{words}");
    desk.app().client_settings[SETTING] = json!(true);
    typeset(&mut desk, None);
    desk.steps(2);
    let words = seen(&desk);
    assert!(
        words.contains("Notes on") && words.contains("$c^4$"),
        "{words}"
    );
    assert!(!words.contains("a^2") && !words.contains("b^3"), "{words}");
}

/// `PLUTO_MATH_SNAPSHOT_DIR=<folder>` keeps the pictures.
#[test]
fn an_answer_with_formulas_fits_any_width() {
    let text = "The Gaussian integral is $\\int_{-\\infty}^{\\infty} e^{-x^2}\\,dx = \\sqrt{\\pi}$, \
        because its square is an integral over the plane, in polar coordinates:\n\n\
        $$\\left(\\int_{-\\infty}^{\\infty} e^{-x^2}\\,dx\\right)^2 = \\int_0^{2\\pi}\\!\\!\\int_0^{\\infty} e^{-r^2} r\\,dr\\,d\\theta = \\pi$$\n\n\
        ## With $\\sigma > 0$\n\n\
        - The density is \\(\\frac{1}{\\sigma\\sqrt{2\\pi}} e^{-\\frac{(x-\\mu)^2}{2\\sigma^2}}\\), for a mean $\\mu$.\n\
        - A price of $5 or $10 is no formula, nor is `$HOME`.\n\
        - This one is refused: $\\foo{x}$.\n\n\
        | Name | Value |\n|---|---|\n| $\\zeta(2)$ | $\\sum_{n=1}^{\\infty} \\frac{1}{n^2} = \\frac{\\pi^2}{6}$ |\n| Norm | \\(|x| \\le 1\\) |\n\n\
        > So $e^{i\\pi} + 1 = 0$.\n\n\
        ```math\n\\begin{pmatrix} \\cos\\theta & -\\sin\\theta \\\\ \\sin\\theta & \\cos\\theta \\end{pmatrix}\\begin{pmatrix} x \\\\ y \\end{pmatrix} = \\begin{pmatrix} x\\cos\\theta - y\\sin\\theta \\\\ x\\sin\\theta + y\\cos\\theta \\end{pmatrix}\n```\n";
    let folder = std::env::var("PLUTO_MATH_SNAPSHOT_DIR").ok();
    for width in [1440.0, 720.0, 360.0] {
        let mut desk = Desk::new();
        desk.harness.set_size(egui::vec2(width, 1_300.0));
        desk.app().client_settings[SETTING] = json!(true);
        content(&mut desk, "a", conversation(text));
        typeset(&mut desk, None);
        desk.steps(5);
        wheel(&mut desk, -5_000.0);
        desk.steps(5);
        let words = seen(&desk);
        assert!(!words.contains("widget ID"), "{words}");
        // The refused one alone is left as text.
        assert!(
            words.contains("\\foo{x}") && !words.contains("\\pi"),
            "{words}"
        );
        for shape in &desk.harness.output().shapes {
            if let egui::Shape::Mesh(mesh) = &shape.shape
                && mesh.texture_id != egui::TextureId::default()
            {
                let seen = mesh.calc_bounds().intersect(shape.clip_rect);
                assert!(seen.is_negative() || seen.right() <= width, "at {width}");
            }
        }
        if let Some(folder) = &folder {
            let picture = desk.harness.render().expect("the picture");
            let file = std::path::Path::new(folder).join(format!("answer-{width}.png"));
            picture.save(file).expect("the file");
        }
    }
}
