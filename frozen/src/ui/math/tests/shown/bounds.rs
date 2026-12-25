//! What a formula may cost: a frame's time, the memory of what draws it, and never the client.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::super::super::MOST_LATEX;
use super::super::super::store::{LIGHT, MOST_BYTES, State};
use super::super::super::typeset::typeset as laid;
use super::*;

/// The thread whose formulas the pages show.
fn owner() -> Owner {
    Owner::thread(Some("a"))
}

/// Seven braces, of 170 KB once typeset, in a formula of `length` bytes.
fn braces(length: usize, number: usize) -> Arc<Formula> {
    let mut tex = "\\overbrace{\\rule{99em}{1em}}".repeat(7);
    let end = format!("x_{{{number:04}}}");
    tex += &" ".repeat(length - tex.len() - end.len());
    tex += &end;
    let display = true;
    Arc::new(Formula { tex, display })
}

/// Whether the page asks for no other frame.
fn rests(ctx: &egui::Context, output: &egui::FullOutput) -> bool {
    let viewports = output.viewport_output.values();
    let delay = viewports.map(|output| output.repaint_delay).min();
    delay == Some(Duration::MAX) && !ctx.has_requested_repaint()
}

/// A formula of no width, or of less than none, leaves its words as they are.
#[test]
fn a_formula_of_no_size_is_drawn() {
    for tex in [
        "\\kern-1em",
        "\\kern-99999999999999999999em",
        "\\kern0em",
        "\\hspace{-3em}",
        "\\!\\!\\!",
        "\\rule{0em}{0em}",
        "\\rule{-1em}{-1em}",
        "x\\kern-9em",
    ] {
        for text in [
            format!("a ${tex}$ b"),
            format!("a $${tex}$$ b"),
            format!("- a\n- ${tex}$ b"),
            format!("| a | b |\n|---|---|\n| ${tex}$ | b |"),
            format!("a **b [${tex}$](https://example.com)**"),
        ] {
            let page = shown(&text);
            let words = seen(&page);
            assert!(words.contains('a') && words.contains('b'), "{text}");
            assert!(!words.contains('\\'), "{text}: {words}");
        }
    }
}

/// Whatever panics while a formula is drawn, it shows as its LaTeX, and the page goes on.
#[test]
fn a_fault_while_a_formula_is_drawn_ends_nothing() {
    let mut page = shown("a $$x$$ b $y$ c");
    assert_eq!(drawn(&page).len(), 2);
    let formula = Arc::new(Formula::new("x", true));
    let mut broken = laid(&formula).expect("a formula");
    // What `typeset` never gives: the tiles of such a formula cannot be counted.
    broken.list.width = -1.0;
    let store = page.ctx.plugin::<Store>();
    store.lock().swap(&(owner(), formula), broken);
    page.run_steps(3);
    let words = seen(&page);
    assert!(words.contains('x') && words.contains('c'), "{words}");
    assert_eq!(drawn(&page).len(), 1, "the other one");
    // It says so once, and is never drawn again.
    page.run_steps(3);
    assert!(rests(&page.ctx, page.output()));
}

/// The formulas of a page whose words nothing draws: those laid out, and those in sight.
struct Alone {
    laid_out: Range<usize>,
    sight: Range<usize>,
}

fn formulas_alone(formulas: Vec<Arc<Formula>>) -> Harness<'static, Alone> {
    let whole = Alone {
        laid_out: 0..formulas.len(),
        sight: 0..0,
    };
    let page = move |ui: &mut egui::Ui, page: &mut Alone| {
        let ctx = ui.ctx().clone();
        let store = ctx.plugin_or_default::<Store>();
        let mut store = store.lock();
        for formula in &formulas[page.laid_out.clone()] {
            store.state(&ctx, owner(), formula);
        }
        for formula in &formulas[page.sight.clone()] {
            store.list(&ctx, &(owner(), formula.clone()));
        }
    };
    Harness::builder().build_ui_state(page, whole)
}

/// Until the thread has nothing left, and the page neither. `holds` is asked of every frame.
fn settles<S>(page: &mut Harness<'static, S>, holds: impl Fn()) {
    let store = page.ctx.plugin::<Store>();
    for _ in 0..2_000 {
        page.step();
        holds();
        if store.lock().waiting() == 0 && rests(&page.ctx, page.output()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("still {} to typeset", store.lock().waiting());
}

/// 1,500 formulas of 4,900 bytes at once: 7 MB of LaTeX. The first are typeset, the others stay text,
/// until the first are no longer laid out.
#[test]
fn an_answer_of_too_much_latex_is_typeset_in_part() {
    let all: Vec<_> = (0..1_500).map(|number| braces(4_900, number)).collect();
    let mut page = formulas_alone(all.clone());
    let store = page.ctx.plugin::<Store>();
    let ctx = page.ctx.clone();
    let holds = || {
        let store = store.lock();
        let (counted, _, waits) = store.bytes();
        assert!(counted <= MOST_BYTES && waits <= MOST_BYTES);
        assert_eq!(store.kept().0, MOST_LATEX / 4_900);
    };
    let ready = |number: usize| {
        let state = store.lock().state(&ctx, owner(), &all[number]);
        matches!(state, State::Ready(_))
    };
    settles(&mut page, holds);
    assert!(ready(0) && ready(32) && !ready(33) && !ready(1_499));
    page.state_mut().laid_out = 1_400..1_500;
    settles(&mut page, holds);
    assert!(ready(1_400) && ready(1_432) && !ready(1_499) && !ready(0));
}

/// Short formulas made to weigh: 88 MB. Their sizes are all known, and what draws them stays within its
/// bound, whoever holds it.
#[test]
fn what_draws_the_formulas_stays_within_its_bound() {
    // Too long for a frame to typeset.
    let length = LIGHT + 10;
    let all: Vec<_> = (0..MOST_LATEX / length)
        .map(|number| braces(length, number))
        .collect();
    let one = laid(&all[0]).expect("a formula").weight();
    assert!(one * all.len() > 5 * MOST_BYTES / 2);
    let mut page = formulas_alone(all.clone());
    let store = page.ctx.plugin::<Store>();
    // No frame comes while the thread works: what it has done waits.
    while store.lock().at_work() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let (.., waits) = store.lock().bytes();
    assert!(
        (MOST_BYTES..=MOST_BYTES + 2 * one).contains(&waits),
        "{waits}"
    );
    page.step();
    let holds = || {
        let (counted, here, waits) = store.lock().bytes();
        assert!(here <= counted && counted <= MOST_BYTES, "{here} {counted}");
        assert!(waits <= MOST_BYTES + 2 * one, "{waits}");
        here
    };
    assert!(holds() > MOST_BYTES / 2);
    for formula in &all {
        let state = store.lock().state(&page.ctx, owner(), formula);
        assert!(matches!(state, State::Ready(_)), "{state:?}");
    }
    let ctx = page.ctx.clone();
    let held = |formula: &Arc<Formula>| {
        let key = (owner(), formula.clone());
        store.lock().list(&ctx, &key).is_some()
    };
    assert!(!held(&all[450]));
    // In sight, those let go are typeset again, in the place of others.
    for sight in [450..460, 200..210, 0..10, 100..400] {
        page.state_mut().sight = sight.clone();
        settles(&mut page, || {
            holds();
        });
        let here = all[sight.clone()].iter().filter(|formula| held(formula));
        let room = (MOST_BYTES / one).min(sight.len());
        assert_eq!(here.count(), room, "{sight:?}");
    }
}

/// Where those in sight have no room for what draws them, the rest show as their LaTeX, in the room of
/// each: no line moves, and the page rests.
#[test]
fn a_formula_without_what_draws_it_is_its_latex_in_its_place() {
    let formulas = ["\\frac{a}{b}", "\\frac{c}{d}", "\\frac{e}{f}"];
    let text = format!(
        "p\n\n$${}$$\n\n$${}$$\n\n$${}$$\n\ns",
        formulas[0], formulas[1], formulas[2]
    );
    let mut page = shown(&text);
    assert_eq!(drawn(&page).len(), 3);
    let places = |page: &Page| (page.state().height, baseline(page, 's'));
    let before = places(&page);
    for tex in formulas {
        let formula = Arc::new(Formula::new(tex, true));
        let mut heavy = laid(&formula).expect("a formula");
        let item = size_of_val(&heavy.list.items[0]);
        heavy.list.items.reserve_exact(MOST_BYTES * 2 / 3 / item);
        let store = page.ctx.plugin::<Store>();
        store.lock().swap(&(owner(), formula), heavy);
    }
    let there = |page: &Page| formulas.map(|tex| seen(page).contains(&format!("\\[{tex}\\]")));
    page.run_steps(4);
    assert_eq!(there(&page), [false, true, true]);
    assert_eq!(drawn(&page).len(), 1);
    assert_eq!(places(&page), before);
    assert!(rests(&page.ctx, page.output()));
    // The first leaves its room to the others as it goes out of sight.
    let second = drawn(&page)[0].0.bottom();
    page.state_mut().scroll = second + 4.0;
    settles(&mut page, || {});
    assert_eq!(there(&page), [false; 3]);
    assert_eq!(drawn(&page).len(), 2);
    page.state_mut().scroll = 0.0;
    settles(&mut page, || {});
    assert_eq!(drawn(&page).len(), 3);
    assert_eq!(places(&page), before);
}

/// Each layout of so long a paragraph weighs hundreds of times its text: it stays as it is written, and
/// is laid out once.
#[test]
fn a_paragraph_of_too_much_latex_stays_text() {
    let formula = format!("{}y", "x+".repeat(2_000));
    let fits = MOST_LATEX / formula.len();
    let of = |count: usize| {
        let text = format!("${formula}$ ").repeat(count);
        let mut page = shown(&format!("$z$ is alone.\n\n{text}"));
        typeset(&mut page);
        (seen(&page).contains("x+x+"), store(&page, Store::kept).0)
    };
    assert_eq!(of(fits), (false, 2));
    assert_eq!(of(fits + 1), (true, 1));
}

/// The longer its formulas take, the more of them come at once: the text is laid out again for each lot.
#[test]
fn a_text_is_laid_out_few_times_while_its_formulas_come() {
    let slow = |n: usize| format!("${}{n}$ ", "\\TeX ".repeat(90));
    let mut page = shown("nothing");
    page.state_mut().text = (0..100).map(slow).collect();
    let begin = Instant::now();
    let mut before = usize::MAX;
    let mut lots = 0;
    while before > 0 {
        page.step();
        let latex = seen(&page).matches("TeX").count();
        lots += usize::from(latex != before);
        before = latex;
        assert!(begin.elapsed().as_secs() < 60);
        std::thread::sleep(Duration::from_millis(2));
    }
    let took = begin.elapsed().as_secs_f32();
    // At 50 ms, then after twice as long each time, then at the end; and all of them at first.
    let most = (took / 0.05).log2().max(0.0) as usize + 4;
    assert!(lots <= most, "{lots} in {took} s");
}

/// Short formulas may be slow too: a frame typesets some, and leaves the rest to the thread.
#[test]
fn a_frame_typesets_no_more_than_its_share() {
    let slow = |n: usize| format!("${}{n}$ ", "\\TeX".repeat(58));
    let mut page = shown("nothing");
    page.state_mut().text = (0..40).map(slow).collect();
    assert!(slow(39).len() < LIGHT);
    page.step();
    // One alone takes a millisecond at least.
    assert!(store(&page, Store::waiting) >= 35);
    typeset(&mut page);
    assert!(!seen(&page).contains("TeX"));
}

/// Three hundred formulas that a frame brings are drawn in a few.
#[test]
fn a_frame_draws_no_more_than_its_share() {
    let text: String = (0..300).map(|n| format!("$x_{{{n}}}$ ")).collect();
    let mut page = shown("nothing");
    // Typeset while they are out of sight.
    page.state_mut().scroll = 5_000.0;
    page.state_mut().text = text;
    typeset(&mut page);
    assert_eq!(store(&page, Store::kept), (300, 0));
    page.state_mut().scroll = 0.0;
    page.step();
    let first = drawn(&page).len();
    assert!(first < 200, "{first} in one frame");
    assert!(store(&page, Store::waiting) > 0);
    assert!(!seen(&page).contains('x'), "their room is there");
    typeset(&mut page);
    assert_eq!(drawn(&page).len(), 300);
}

/// A hundred and twenty squares, each over the last, wider than the page and `height` ems high.
fn squares(height: usize) -> String {
    let square = format!("\\cancel{{\\rule{{60em}}{{{height}em}}}}");
    format!("{square}\\kern-60em").repeat(119) + &square
}

/// A formula may ask for as many pixels as a screen has, again and again.
#[test]
fn a_formula_slow_to_draw_is_drawn_beside_the_interface() {
    let mut page = shown("nothing");
    page.state_mut().text = format!("$${}$$ s", squares(40));
    page.step();
    let begin = Instant::now();
    while seen(&page).contains("cancel") {
        assert!(begin.elapsed().as_secs() < 60);
        std::thread::sleep(Duration::from_millis(1));
        page.step();
    }
    // Its room is made: nothing moves when its pixels come.
    assert!(drawn(&page).is_empty(), "the frame drew it");
    assert!(store(&page, Store::waiting) > 0);
    let before = (page.state().height, baseline(&page, 's'));
    // The thread has it: the next frames do not begin it again.
    page.step();
    assert_eq!(store(&page, Store::spent), Duration::ZERO);
    typeset(&mut page);
    assert!(!drawn(&page).is_empty());
    assert_eq!((page.state().height, baseline(&page, 's')), before);
    page.run_steps(3);
    assert!(rests(&page.ctx, page.output()));
}

/// The graphics card takes the pixels that the thread drew a little in each frame.
#[test]
fn a_frame_takes_no_more_pixels_than_its_share() {
    let slow = |n: usize| format!("$${} {n}$$\n\n", squares(14));
    let mut page = shown("nothing");
    page.set_pixels_per_point(2.0);
    page.run_steps(1);
    // The zoom took its share of the window.
    page.set_size(vec2(720.0, 900.0));
    page.state_mut().scroll = 5_000.0;
    page.state_mut().text = (0..3).map(slow).collect();
    typeset(&mut page);
    page.state_mut().scroll = 0.0;
    page.step();
    assert!(drawn(&page).is_empty());
    let store = page.ctx.plugin::<Store>();
    while store.lock().at_work() {
        std::thread::sleep(Duration::from_millis(5));
    }
    page.step();
    let first = drawn(&page).len();
    typeset(&mut page);
    let all = drawn(&page).len();
    assert!(0 < first && first < all, "{first} of {all}");
}

/// The timeline draws some frames twice: both share what one may spend.
#[test]
fn the_passes_of_a_frame_share_what_it_spends() {
    let spent = Rc::new(RefCell::new(Vec::new()));
    let told = spent.clone();
    let mut page = Harness::new_ui(move |ui| {
        let ctx = ui.ctx().clone();
        let pass = ctx.current_pass_index();
        if pass == 0 {
            ctx.request_discard("a second pass");
        }
        let store = ctx.plugin_or_default::<Store>();
        let mut store = store.lock();
        let before = store.spent();
        let number = ctx.cumulative_pass_nr();
        let formula = Arc::new(Formula::new(&format!("x_{{{number}}}"), false));
        store.state(&ctx, owner(), &formula);
        told.borrow_mut().push((pass, before, store.spent()));
    });
    spent.borrow_mut().clear();
    page.run_steps(2);
    let spent = spent.borrow();
    let [(0, none, first), (1, second, _), (0, other, _), _] = spent[..] else {
        panic!("{spent:?}");
    };
    assert_eq!((none, other), (Duration::ZERO, Duration::ZERO));
    assert!(first > Duration::ZERO && second == first, "{spent:?}");
}
