use super::*;
use eframe::egui::{Color32, FontId, Key, Modifiers, PointerButton, Vec2, pos2};
use egui_kittest::Harness;

const ROWS: usize = 3_000;

#[derive(Default)]
struct Column {
    drawn: Vec<usize>,
    /// Where a row was drawn last.
    tops: HashMap<usize, f32>,
    offset: Option<f32>,
    area: Option<Id>,
}

/// `ROWS` rows in a window of 500 points, all in one column or in parts, each `guess`ed.
fn rows(
    in_parts: bool,
    guess: impl Fn(usize) -> Guess + 'static,
    draw: impl Fn(&mut Ui, usize) + 'static,
) -> Harness<'static, Column> {
    Harness::builder()
        .with_size(vec2(300.0, 500.0))
        .build_ui_state(
            move |ui, column: &mut Column| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                column.drawn.clear();
                let mut area = egui::ScrollArea::vertical().auto_shrink(false);
                if let Some(offset) = column.offset.take() {
                    area = area.vertical_scroll_offset(offset);
                }
                let shown = area.show(ui, |ui| {
                    let key = |row: usize| Id::new(("row", row));
                    let mut one = |ui: &mut Ui, row: usize| {
                        column.drawn.push(row);
                        column.tops.insert(row, ui.cursor().top());
                        draw(ui, row);
                    };
                    follow(ui, |ui| match in_parts {
                        true => super::column(ui, ROWS, key, &guess, one),
                        false => (0..ROWS)
                            .for_each(|row| cell(ui, key(row), || guess(row), |ui| one(ui, row))),
                    });
                });
                column.area = Some(shown.id);
                keep_in_place(ui.ctx(), shown.id);
            },
            Column::default(),
        )
}

fn no_stop(height: f32) -> Guess {
    Guess {
        height,
        stops: false,
    }
}

/// Rows of 100 points, thought to be of 40.
fn column() -> Harness<'static, Column> {
    rows(
        false,
        |_| no_stop(40.0),
        |ui, row| {
            let (rect, _) = ui.allocate_exact_size(vec2(200.0, 100.0), Sense::hover());
            let font = FontId::monospace(12.0);
            let text = format!("row {row}");
            let place = egui::Align2::LEFT_TOP;
            ui.painter()
                .text(rect.min, place, text, font, Color32::WHITE);
        },
    )
}

#[test]
fn only_the_rows_in_view_are_drawn() {
    let mut harness = column();
    harness.run_steps(2);
    assert_eq!(harness.state().drawn.first(), Some(&0));
    assert!(
        harness.state().drawn.len() < 20,
        "{:?}",
        harness.state().drawn
    );
    let galleys = harness.ctx.fonts(|fonts| fonts.num_galleys_in_cache());
    assert!(galleys < 20, "{galleys}");
}

#[test]
fn what_is_read_stays_in_place_when_the_rows_above_grow() {
    let mut harness = column();
    harness.run_steps(2);
    // Far below, where no row above was ever drawn.
    harness.state_mut().offset = Some(40_000.0);
    harness.run_steps(3);
    let in_view = |column: &Column| {
        let visible = column.drawn.iter().copied();
        visible
            .filter(|row| (0.0..400.0).contains(&column.tops[row]))
            .collect::<Vec<_>>()
    };
    let row = in_view(harness.state())[0];
    let mut top = harness.state().tops[&row];
    // Up by a little at a time: each step reaches rows never drawn before.
    for step in 0..60 {
        harness.event(egui::Event::PointerMoved(pos2(100.0, 200.0)));
        let area = harness.state().area.unwrap();
        let mut state = State::load(&harness.ctx, area).unwrap();
        state.offset.y -= 5.0;
        state.store(&harness.ctx, area);
        harness.run_steps(1);
        let now = harness.state().tops[&row];
        assert!((now - top - 5.0).abs() < 1.5, "step {step}: {top} to {now}");
        top = now;
    }
}

/// egui forgets a selection whose ends it does not see drawn.
#[test]
fn a_selection_outlives_what_it_is_in_leaving_the_view() {
    let label = |ui: &mut Ui, row: usize| {
        let (rect, said) = ui.allocate_exact_size(vec2(200.0, 20.0), Sense::click_and_drag());
        let font = FontId::monospace(12.0);
        let words = format!("the words of row {row}");
        let galley = ui.painter().layout_no_wrap(words, font, Color32::WHITE);
        let line = egui::Stroke::NONE;
        egui::text_selection::LabelSelectionState::label_text_selection(
            ui,
            &said,
            rect.min,
            galley,
            Color32::WHITE,
            line,
        );
    };
    let mut harness = rows(false, |_| no_stop(20.0), label);
    harness.run_steps(2);
    let selected = |harness: &Harness<'_, Column>| {
        let state = harness
            .ctx
            .plugin::<egui::text_selection::LabelSelectionState>();
        let state = state.lock();
        state.has_selection()
    };
    let press = |pressed| egui::Event::PointerButton {
        pos: if pressed {
            pos2(5.0, 8.0)
        } else {
            pos2(90.0, 8.0)
        },
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    harness.event(egui::Event::PointerMoved(pos2(5.0, 8.0)));
    harness.run_steps(1);
    harness.event(press(true));
    harness.run_steps(1);
    harness.event(egui::Event::PointerMoved(pos2(90.0, 8.0)));
    harness.run_steps(1);
    harness.event(press(false));
    harness.run_steps(1);
    assert!(selected(&harness));
    harness.state_mut().offset = Some(20_000.0);
    harness.run_steps(5);
    assert!(selected(&harness));
    // It costs its row, not those in between.
    let drawn = &harness.state().drawn;
    assert!(drawn.contains(&0) && drawn.len() < 150, "{drawn:?}");
}

/// Rows of 20 points thought to be of 30, of which `with_button` have a button.
fn buttons(
    in_parts: bool,
    stops: fn(usize) -> bool,
    with_button: fn(usize) -> bool,
) -> Harness<'static, Column> {
    rows(
        in_parts,
        move |row| Guess {
            height: 30.0,
            stops: stops(row),
        },
        move |ui, row| {
            let (rect, _) = ui.allocate_exact_size(vec2(200.0, 20.0), Sense::hover());
            if with_button(row) {
                ui.interact(rect, Id::new(("button", row)), Sense::click());
            }
        },
    )
}

/// The row whose button has the keyboard after each of `keys`, which must be in view.
fn walk(harness: &mut Harness<'_, Column>, keys: &[Modifiers]) -> Vec<Option<usize>> {
    let row = |harness: &Harness<'_, Column>| {
        let focused = harness.ctx.memory(|memory| memory.focused())?;
        let row = (0..ROWS).find(|row| focused == Id::new(("button", *row)));
        let top = harness.state().tops[&row.expect("a button")];
        assert!((0.0..=480.0).contains(&top), "{row:?} at {top}");
        row
    };
    let walked = keys.iter().map(|modifiers| {
        harness.key_press_modifiers(*modifiers, Key::Tab);
        harness.run_steps(8);
        row(harness)
    });
    walked.collect()
}

#[test]
fn the_keyboard_goes_through_what_is_out_of_view() {
    const ON: Modifiers = Modifiers::NONE;
    const BACK: Modifiers = Modifiers::SHIFT;
    let some = |row: usize| [0, 700, 701, 2_900].contains(&row);
    for in_parts in [false, true] {
        let mut harness = buttons(in_parts, some, some);
        harness.run_steps(2);
        let walked = walk(&mut harness, &[ON, ON, ON, ON, BACK, BACK, BACK]);
        let expected = [0, 700, 701, 2_900, 701, 700, 0].map(Some);
        assert_eq!(walked, expected, "in parts: {in_parts}");
        // Scrolled away, it keeps its place.
        harness.state_mut().offset = Some(40_000.0);
        harness.run_steps(5);
        assert!(harness.state().drawn.contains(&0));
        assert_eq!(walk(&mut harness, &[ON]), [Some(700)]);
        assert!(harness.state().drawn.len() < 100);
    }
}

#[test]
fn the_keyboard_does_not_stay_where_there_is_nothing_for_it() {
    let thought = |row: usize| [0, 700, 1_500, 2_900].contains(&row);
    let has = |row: usize| [0, 2_900].contains(&row);
    for in_parts in [false, true] {
        let mut harness = buttons(in_parts, thought, has);
        harness.run_steps(2);
        let walked = walk(
            &mut harness,
            &[Modifiers::NONE, Modifiers::NONE, Modifiers::SHIFT],
        );
        assert_eq!(walked, [0, 2_900, 0].map(Some), "in parts: {in_parts}");
    }
}

#[test]
fn a_long_column_costs_what_shows() {
    let mut harness = buttons(true, |_| true, |_| true);
    harness.run_steps(3);
    let placed = count_placed(&harness.ctx);
    assert!(placed < 200, "{placed} cells for {ROWS} rows");
    harness.state_mut().offset = Some(40_000.0);
    harness.run_steps(3);
    let placed = count_placed(&harness.ctx);
    assert!(placed < 300, "{placed} cells for {ROWS} rows");
}
