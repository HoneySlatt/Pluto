//! A setting's choices: a button that says the current one, and under it the list, which the arrows
//! and Enter drive, and which is searched when it is long: `widgets::menu` neither scrolls nor
//! searches, and a model knows a hundred languages.

use eframe::egui::{
    self, CornerRadius, EventFilter, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};

use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::{bring, show_focus};
use crate::ui::widgets;

pub(super) const HEIGHT: f32 = 28.0;
const ROW: f32 = 30.0;
const SEARCH: f32 = 36.0;
const PAD: f32 = 4.0;
/// The rows in view at once, and the most that need no search.
const SHOWN: usize = 9;

pub(super) struct Choice {
    /// What the setting takes.
    pub(super) value: String,
    pub(super) label: String,
    /// At its right, in small print.
    pub(super) hint: String,
}

impl Choice {
    pub(super) fn new(value: &str, label: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            value: value.to_owned(),
            label: label.into(),
            hint: hint.into(),
        }
    }
}

/// What the open list has of its own.
#[derive(Default)]
pub(super) struct List {
    query: String,
    /// The row that Enter takes, among those shown.
    marked: usize,
    /// It was drawn since it opened.
    seen: bool,
}

/// The button's width for `label`, at most `room`.
pub(super) fn width(ui: &Ui, label: &str, room: f32) -> f32 {
    let words = widgets::text_width(ui, label, font(14.0, Weight::Regular));
    (words.ceil() + 40.0).clamp(96.0, room.max(96.0))
}

/// The setting `name`, whose value is `current`: its value then its label. Returns the one chosen.
/// The choices are only made for the open list.
pub(super) fn select(
    ui: &mut Ui,
    open: &mut Option<String>,
    list: &mut List,
    rect: Rect,
    name: &str,
    current: (&str, &str),
    choices: impl FnOnce() -> Vec<Choice>,
) -> Option<String> {
    let menu = format!("voice-select:{name}");
    let trigger = Id::new(&menu);
    let listed = open.as_deref() == Some(menu.as_str());
    // Read before the button, which takes Enter for a click.
    let (step, taken) = if listed {
        ui.input_mut(|i| {
            let mut pressed = |key| i.consume_key(Modifiers::NONE, key);
            let step = isize::from(pressed(Key::ArrowDown)) - isize::from(pressed(Key::ArrowUp));
            (step, pressed(Key::Enter))
        })
    } else {
        (0, false)
    };
    let response = button(ui, rect, trigger, name, current.1, listed);
    if response.clicked() {
        *open = (!listed).then(|| menu.clone());
        response.request_focus();
        *list = List::default();
        // The list is drawn from the next frame on, once this one's keys are over.
        ui.ctx().request_repaint();
        return None;
    }
    if !listed {
        return None;
    }
    let choices = choices();
    let searched = choices.len() > SHOWN;
    if !searched {
        // The arrows are the list's, not a way to the next control.
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            tab: false,
            escape: true,
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(trigger, filter));
    }
    let wanted = list.query.trim().to_lowercase();
    let found: Vec<&Choice> = choices
        .iter()
        .filter(|choice| choice.label.to_lowercase().contains(&wanted))
        .collect();
    let fresh = !std::mem::replace(&mut list.seen, true);
    if fresh {
        let here = found.iter().position(|choice| choice.value == current.0);
        list.marked = here.unwrap_or(0);
    }
    let last = found.len().saturating_sub(1);
    list.marked = list.marked.saturating_add_signed(step).min(last);

    let frame = place(ui, rect, &found, found.len().clamp(1, SHOWN), searched);
    let mut picked = None;
    widgets::popup(ui, open, &menu, frame, rect, |ui, inner| {
        let mut top = inner.top() + PAD;
        if searched {
            let field = Rect::from_min_size(
                Pos2::new(inner.left() + 12.0, top),
                Vec2::new(inner.width() - 24.0, SEARCH),
            );
            let before = list.query.clone();
            widgets::combobox_search(ui, field, &mut list.query, "Search…");
            if list.query != before {
                list.marked = 0;
            }
            top = field.bottom() + PAD;
        }
        let room = Rect::from_min_max(
            Pos2::new(inner.left() + PAD, top),
            inner.max - Vec2::splat(PAD),
        );
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(room));
        egui::ScrollArea::vertical()
            .id_salt((&menu, "list"))
            .auto_shrink([false, false])
            .show(&mut rows, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if found.is_empty() {
                    let (row, _) =
                        ui.allocate_exact_size(Vec2::new(room.width(), ROW), Sense::hover());
                    let row = row.shrink2(Vec2::new(8.0, 0.0));
                    let regular = font(14.0, Weight::Regular);
                    widgets::text_in(
                        ui,
                        row,
                        "Nothing found.",
                        regular,
                        theme::muted_foreground(),
                    );
                }
                for (index, choice) in found.iter().enumerate() {
                    let size = Vec2::new(room.width(), ROW);
                    let (row, response) =
                        ui.allocate_exact_size(size, Sense::click() - Sense::FOCUSABLE);
                    let marked = index == list.marked;
                    if marked && (fresh || step != 0) {
                        bring(ui, row);
                    }
                    line(ui, row, choice, marked, choice.value == current.0);
                    let chosen = choice.value == current.0;
                    response.widget_info(|| {
                        let kind = egui::WidgetType::SelectableLabel;
                        egui::WidgetInfo::selected(kind, true, chosen, &choice.label)
                    });
                    // Moved, not merely there as the list scrolls under it.
                    if response.hovered() && ui.input(|i| i.pointer.is_moving()) {
                        list.marked = index;
                    }
                    if response.clicked() || marked && taken {
                        picked = Some(choice.value.clone());
                    }
                }
            });
    });
    if picked.is_some() {
        *open = None;
    }
    if open.is_none() {
        // Whoever came by the keyboard goes on from the button.
        if ui.input(|i| i.pointer.any_pressed() || i.pointer.any_released()) {
            ui.memory_mut(|memory| memory.surrender_focus(trigger));
        } else {
            response.request_focus();
        }
    }
    picked
}

fn button(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    name: &str,
    label: &str,
    listed: bool,
) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, name);
        info.current_text_value = Some(label.to_owned());
        info
    });
    let fill = if response.hovered() || listed {
        theme::overlay(0.05)
    } else {
        theme::control_surface()
    };
    let stroke = Stroke::new(1.0, theme::input());
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    let words = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.top()),
        Pos2::new(rect.right() - 24.0, rect.bottom()),
    );
    let regular = font(14.0, Weight::Regular);
    widgets::text_in(ui, words, label, regular, theme::foreground());
    let sign = Rect::from_min_max(Pos2::new(rect.right() - 20.0, rect.top()), rect.max);
    theme::paint_icon(ui, "chevron-down", sign, 12.0, theme::muted_foreground());
    show_focus(ui, &response, rect, 10);
    response
}

/// Where the list of `rows` rows opens: under the button, or over it when there is more room there.
fn place(ui: &Ui, button: Rect, found: &[&Choice], rows: usize, searched: bool) -> Rect {
    let screen = ui.ctx().content_rect().shrink(4.0);
    let (regular, small) = (font(14.0, Weight::Regular), font(12.0, Weight::Regular));
    let widest = found.iter().map(|choice| {
        let hint = match choice.hint.as_str() {
            "" => 0.0,
            hint => 24.0 + widgets::text_width(ui, hint, small.clone()),
        };
        widgets::text_width(ui, &choice.label, regular.clone()) + hint
    });
    let widest = widest.fold(0.0, f32::max).ceil() + 2.0 * PAD + 44.0;
    // As wide while it is searched, whatever is found.
    let least = if searched { 280.0 } else { 200.0 };
    let width = widest.max(least).max(button.width()).min(screen.width());
    let search = if searched { SEARCH + PAD } else { 0.0 };
    let whole = rows as f32 * ROW + 2.0 * PAD + search;
    let (under, over) = (
        screen.bottom() - button.bottom() - 4.0,
        button.top() - 4.0 - screen.top(),
    );
    let below = whole <= under || under >= over;
    let height = whole
        .min(if below { under } else { over })
        .max(ROW + search);
    let top = if below {
        button.bottom() + 4.0
    } else {
        button.top() - 4.0 - height
    };
    let left = (button.right() - width).max(screen.left());
    Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, height))
}

fn line(ui: &Ui, row: Rect, choice: &Choice, marked: bool, chosen: bool) {
    if marked {
        ui.painter()
            .rect_filled(row, CornerRadius::same(6), theme::accent());
    }
    let words = Rect::from_min_max(
        Pos2::new(row.left() + 8.0, row.top()),
        Pos2::new(row.right() - 28.0, row.bottom()),
    );
    let small = font(12.0, Weight::Regular);
    let hint = widgets::text_width(ui, &choice.hint, small.clone()).ceil();
    let label = Rect::from_min_max(words.min, words.max - Vec2::new(hint, 0.0));
    let regular = font(14.0, Weight::Regular);
    widgets::text_in(ui, label, &choice.label, regular, theme::foreground());
    if hint > 0.0 {
        let place = Rect::from_min_max(Pos2::new(words.right() - hint, row.top()), words.max);
        let muted = theme::muted_foreground();
        widgets::text_in(
            ui,
            place.expand2(Vec2::new(1.0, 0.0)),
            &choice.hint,
            small,
            muted,
        );
    }
    if chosen {
        let place = Rect::from_min_size(
            Pos2::new(row.right() - 22.0, row.center().y - 7.0),
            Vec2::splat(14.0),
        );
        theme::paint_icon(ui, "check", place, 14.0, theme::muted_foreground());
    }
}
