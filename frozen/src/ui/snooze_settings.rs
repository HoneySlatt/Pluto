//! Settings → General → Snooze options (`SnoozePresetsSettings.tsx`): the choices of every snooze
//! menu, a line for each.

use chrono::{DateTime, Local, NaiveDate, TimeZone};
use eframe::egui::{self, CornerRadius, Pos2, Rect, Sense, Ui, Vec2};
use pluto_core::snooze_presets::{self, Day, LIMIT, MAX_MINUTES, SnoozePreset, When};
use serde_json::{Value, json};

use crate::app::App;
use crate::snooze::{menu, resolve};
use crate::theme::{self, Weight, font};
use crate::ui::settings::{Control, Row, RowAction, number_or_text_field};
use crate::ui::widgets;

/// The id of the settings row.
pub(crate) const ROW: &str = "snooze-options";
/// Its saves ([`App::save_organize_settings`]).
pub(crate) const SAVE: &str = "snooze";

const CONTROL: f32 = 28.0;
const GAP: f32 = 8.0;
const AFTER: &str = "after";
/// Minutes in each unit, and its name.
const UNITS: [(u32, &str); 3] = [(1, "minute"), (60, "hour"), (24 * 60, "day")];

/// The lines being edited. They are ahead of the server until it answers: a second change made
/// before that builds on the first one.
#[derive(Default)]
pub(crate) struct SnoozeOptions {
    lines: Vec<Line>,
    /// The saved options the lines were made from; `None` to read them again.
    taken: Option<Value>,
    /// Saves the server did not answer yet.
    waiting: usize,
    next_key: u64,
    /// A line changed since they were put in the menu's order.
    unsorted: bool,
}

struct Line {
    /// Stays with the line when others go or move, and with what is typed in it.
    key: u64,
    preset: SnoozePreset,
    /// The text of its field, until it is left.
    typed: Option<String>,
    /// The unit chosen for a duration, in [`UNITS`]: 59 → 60 minutes does not jump to hours.
    unit: usize,
    /// What the other kind of option held last: a slip on "In" or a day is undone without
    /// typing the value again.
    minutes: u32,
    time: (u32, u32),
}

enum Edit {
    To(When),
    /// The same duration's amount, in another unit.
    Unit(usize),
    Remove,
}

/// The largest unit that divides `minutes`.
fn unit_of(minutes: u32) -> usize {
    UNITS
        .iter()
        .rposition(|(length, _)| minutes.is_multiple_of(*length))
        .unwrap_or(0)
}

impl Line {
    fn new(key: u64, preset: SnoozePreset) -> Self {
        let unit = match preset.when {
            When::After(minutes) => unit_of(minutes),
            _ => 0,
        };
        Self {
            key,
            preset,
            typed: None,
            unit,
            minutes: 60,
            time: (9, 0),
        }
    }

    /// The unit a duration is shown in, and how many of it.
    fn amount(&self, minutes: u32) -> (usize, u32) {
        let unit = if minutes.is_multiple_of(UNITS[self.unit].0) {
            self.unit
        } else {
            unit_of(minutes)
        };
        (unit, minutes / UNITS[unit].0)
    }

    fn change(&mut self, when: When) {
        match self.preset.when {
            When::After(minutes) => self.minutes = minutes,
            When::At { hour, minute, .. } => self.time = (hour, minute),
            When::Unknown => {}
        }
        self.preset = self.preset.at(when);
        self.typed = None;
    }

    /// The option once "When" says `value`.
    fn at(&self, value: &str) -> Option<When> {
        if value == AFTER {
            return Some(When::After(self.minutes));
        }
        let day = Day::ALL.into_iter().find(|day| day.wire() == value)?;
        let (hour, minute) = match self.preset.when {
            When::At { hour, minute, .. } => (hour, minute),
            _ => self.time,
        };
        Some(When::At { day, hour, minute })
    }
}

/// A typed amount of `unit`, within what the server takes.
fn typed_amount(text: &str, unit: usize) -> Option<u32> {
    let amount: f64 = text.trim().parse().ok().filter(|n: &f64| n.is_finite())?;
    let most = f64::from(MAX_MINUTES / UNITS[unit].0);
    Some(amount.round().clamp(1.0, most) as u32)
}

/// A typed time of day: "21:30", "9", "9 pm", "9:30 PM".
fn typed_time(text: &str) -> Option<(u32, u32)> {
    let text = text.trim().to_ascii_lowercase();
    let half = |suffix, after| Some((text.strip_suffix(suffix)?.trim(), after));
    let (clock, after) = half("am", Some(0))
        .or_else(|| half("pm", Some(12)))
        .unwrap_or((&text, None));
    let (hour, minute) = clock.split_once(':').unwrap_or((clock, "00"));
    let number = |digits: &str| {
        let only_digits = digits.bytes().all(|b| b.is_ascii_digit());
        only_digits.then(|| digits.parse::<u32>().ok()).flatten()
    };
    let (hour, minute) = (number(hour)?, number(minute)?);
    let hour = match after {
        Some(noon) if (1..=12).contains(&hour) => hour % 12 + noon,
        Some(_) => return None,
        None => hour,
    };
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// A time of day in the Time format setting.
fn time_text(hour: u32, minute: u32) -> String {
    // The clocks change on no 3 January: every time of that day exists.
    NaiveDate::from_ymd_opt(2000, 1, 3)
        .and_then(|day| day.and_hms_opt(hour, minute, 0))
        .and_then(|at| Local.from_local_datetime(&at).earliest())
        .map(widgets::hour_minute)
        .unwrap_or_default()
}

fn day_name(day: Day) -> String {
    let wire = day.wire();
    wire[..1].to_uppercase() + &wire[1..]
}

/// What a line gives in the menu now: its label and time, or why it gives nothing.
fn previews(lines: &[Line], now: DateTime<Local>) -> Vec<Result<(String, String), &'static str>> {
    let mut seen: Vec<(String, i64)> = Vec::new();
    let mut preview = |line: &Line| {
        if line.preset.when == When::Unknown {
            return Err("Not offered here");
        }
        let preset = resolve(&line.preset, now).ok_or("Passed for today")?;
        // The menu has one row for each minute.
        let minute = preset.until.timestamp().div_euclid(60);
        if seen.iter().any(|(id, _)| *id == preset.id) {
            return Err("Duplicate of an option above");
        }
        if seen.iter().any(|(_, taken)| *taken == minute) {
            return Err("Same time as an option above");
        }
        seen.push((preset.id, minute));
        Ok((preset.label, preset.when))
    };
    lines.iter().map(&mut preview).collect()
}

/// "Menu now: In 1 hour · Tomorrow · Indefinitely".
fn menu_line(options: &[SnoozePreset], now: DateTime<Local>) -> String {
    let menu = menu(options, now);
    let named: Vec<String> = menu
        .iter()
        .map(|preset| {
            let same = menu.iter().filter(|other| other.label == preset.label);
            if same.count() > 1 {
                format!("{} {}", preset.label, preset.when)
            } else {
                preset.label.clone()
            }
        })
        .collect();
    format!("Menu now: {}", named.join(" · "))
}

impl SnoozeOptions {
    fn line(&mut self, preset: SnoozePreset) -> Line {
        self.next_key += 1;
        Line::new(self.next_key, preset)
    }

    fn options(&self) -> Vec<SnoozePreset> {
        self.lines.iter().map(|line| line.preset.clone()).collect()
    }

    /// The setting as it is saved. The defaults go in their own order, not the menu's: the row's
    /// layers compare the setting with its default as it is written.
    fn to_save(&self) -> Vec<Value> {
        let (options, defaults) = (self.options(), snooze_presets::defaults());
        let saved = if snooze_presets::same(&options, &defaults) {
            defaults
        } else {
            options
        };
        saved.iter().map(SnoozePreset::to_value).collect()
    }

    /// Takes the saved options over the lines, unless one of ours is on its way. A line that did
    /// not change keeps what is typed in it.
    fn follow(&mut self, config: &Value, now: DateTime<Local>) {
        let saved = &config["settings"]["snoozePresets"];
        if self.waiting > 0 || self.taken.as_ref() == Some(saved) {
            return;
        }
        self.taken = Some(saved.clone());
        let options = snooze_presets::saved(config);
        if options == self.options() {
            return;
        }
        let mut before = std::mem::take(&mut self.lines);
        for option in options {
            let line = match before.iter().position(|line| line.preset == option) {
                Some(at) => before.remove(at),
                None => self.line(option),
            };
            self.lines.push(line);
        }
        self.sort(now);
    }

    /// The menu's order, then the options it does not offer now.
    fn sort(&mut self, now: DateTime<Local>) {
        self.lines.sort_by_cached_key(|line| {
            let wake = resolve(&line.preset, now).map(|preset| preset.until);
            (wake.is_none(), wake)
        });
        self.unsorted = false;
    }

    fn edit(&mut self, key: u64, edit: Edit) {
        let Some(at) = self.lines.iter().position(|line| line.key == key) else {
            return;
        };
        let line = &mut self.lines[at];
        match edit {
            Edit::To(when) => line.change(when),
            Edit::Unit(unit) => {
                if let When::After(minutes) = line.preset.when {
                    let (_, amount) = line.amount(minutes);
                    line.unit = unit;
                    line.change(When::After((amount * UNITS[unit].0).min(MAX_MINUTES)));
                }
            }
            Edit::Remove => {
                self.lines.remove(at);
            }
        }
        self.unsorted = true;
    }

    fn reset(&mut self, now: DateTime<Local>) {
        self.lines.clear();
        for option in snooze_presets::defaults() {
            let line = self.line(option);
            self.lines.push(line);
        }
        self.sort(now);
    }

    /// A save was answered, or lost with the connection: once none is left, what the server keeps
    /// is what shows, the refused changes undone.
    pub(crate) fn answered(&mut self) {
        self.waiting = self.waiting.saturating_sub(1);
        if self.waiting == 0 {
            self.taken = None;
        }
    }

    /// Whether a save was lost.
    pub(crate) fn connection_lost(&mut self) -> bool {
        let lost = self.waiting > 0;
        self.waiting = 0;
        self.taken = None;
        lost
    }
}

/// Places controls from left to right, and on the next line when the row is too narrow.
struct Flow {
    left: f32,
    right: f32,
    at: Pos2,
}

impl Flow {
    fn place(&mut self, width: f32) -> Rect {
        self.wrap(width);
        let rect = Rect::from_min_size(self.at, Vec2::new(width, CONTROL));
        self.at.x = rect.right() + GAP;
        rect
    }

    /// What is left of a line, when `width` fits in it; the next line otherwise.
    fn rest(&mut self, width: f32) -> Rect {
        self.wrap(width);
        Rect::from_min_max(self.at, Pos2::new(self.right, self.at.y + CONTROL))
    }

    fn wrap(&mut self, width: f32) {
        if self.at.x > self.left && self.at.x + width > self.right {
            self.at = Pos2::new(self.left, self.at.y + CONTROL + GAP);
        }
    }
}

/// The height of the lines, as last drawn: they wrap with the window.
pub(crate) fn height(ui: &Ui) -> f32 {
    // Never nothing, or they would not be drawn at all.
    ui.data(|data| data.get_temp(egui::Id::new(ROW)))
        .unwrap_or(1.0)
}

impl App {
    /// Whether "Reset to default" shows on the row.
    pub(crate) fn snooze_options_changed(&self) -> bool {
        let saved = snooze_presets::saved(&self.state.config);
        !snooze_presets::same(&saved, &snooze_presets::defaults())
    }

    pub(crate) fn reset_snooze_options(&mut self) {
        let now = self.now.with_timezone(&Local);
        self.organize.snooze_options.reset(now);
        self.save_snooze_options();
    }

    fn save_snooze_options(&mut self) {
        let options = &mut self.organize.snooze_options;
        options.waiting += 1;
        let saved = options.to_save();
        self.save_organize_settings(SAVE, json!({"snoozePresets": saved}));
    }

    /// The lines under the row's description, from `area`'s top.
    pub(crate) fn snooze_options(&mut self, ui: &mut Ui, area: Rect) {
        let now = self.now.with_timezone(&Local);
        let mut options = std::mem::take(&mut self.organize.snooze_options);
        options.follow(&self.state.config, now);
        let mut edits = Vec::new();
        let mut y = area.top() + 12.0;
        let previews = previews(&options.lines, now);
        for (index, (line, preview)) in options.lines.iter_mut().zip(previews).enumerate() {
            let mut flow = Flow {
                left: area.left(),
                right: area.right(),
                at: Pos2::new(area.left(), y),
            };
            if let Some(edit) = self.snooze_line(ui, line, &mut flow) {
                edits.push((line.key, edit));
            }
            if preview_and_cross(ui, line.key, index, &preview, &mut flow) {
                edits.push((line.key, Edit::Remove));
            }
            y = flow.at.y + CONTROL + 6.0;
        }
        let small = font(12.0, Weight::Regular);
        let muted = theme::muted_foreground();
        let summary = menu_line(&options.options(), now);
        let summary = widgets::galley(ui, &summary, small.clone(), muted, 16.0, area.width());
        let under = y + summary.size().y + 6.0;
        ui.painter()
            .galley(Pos2::new(area.left(), y), summary, muted);

        let full = options.lines.len() >= LIMIT;
        let mut place = ui.new_child(egui::UiBuilder::new().max_rect(area));
        if full {
            place.disable();
            place.set_opacity(0.64);
        }
        let (add, added) = add_button(&mut place, Pos2::new(area.left(), under));
        if full {
            let beside = Rect::from_min_max(
                Pos2::new(add.right() + GAP, add.top()),
                Pos2::new(area.right(), add.bottom()),
            );
            widgets::text_in(ui, beside, &format!("Up to {LIMIT} options"), small, muted);
        }
        let height = add.bottom() + 8.0 - area.top();

        let mut changed = !edits.is_empty();
        for (key, edit) in edits {
            options.edit(key, edit);
        }
        if added && !full {
            let line = options.line(snooze_presets::candidate(&options.options()));
            options.lines.push(line);
            options.unsorted = true;
            changed = true;
        }
        // A line never moves under the pointer, nor while something is typed or chosen in one.
        let lines = Rect::from_min_size(area.min, Vec2::new(area.width(), height));
        let menu_open = self
            .open_menu
            .as_deref()
            .is_some_and(|menu| menu.contains(ROW));
        let typing = options.lines.iter().any(|line| line.typed.is_some());
        if options.unsorted && !changed && !typing && !menu_open && !ui.rect_contains_pointer(lines)
        {
            options.sort(now);
            ui.ctx().request_repaint();
        }
        self.organize.snooze_options = options;
        if changed {
            self.save_snooze_options();
        }
        if (height - self::height(ui)).abs() > 0.5 {
            ui.data_mut(|data| data.insert_temp(egui::Id::new(ROW), height));
            ui.ctx()
                .request_discard("the height of the snooze options is known");
        }
    }

    /// A select of the settings, `width` wide, called `name`.
    fn snooze_select(
        &mut self,
        ui: &mut Ui,
        id: String,
        name: &str,
        place: Rect,
        value: &str,
        options: Vec<(String, String)>,
    ) -> Option<String> {
        let row = Row {
            id,
            title: name.to_owned(),
            description: String::new(),
            status: None,
            layers: false,
            reset: false,
            control: Control::Select {
                value: value.to_owned(),
                options,
                width: place.width(),
                icon: None,
            },
        };
        match self.settings_control(ui, &row, place.right(), place.center().y, place.width())? {
            RowAction::Select(value) => Some(value),
            _ => None,
        }
    }

    /// "When" and what goes with it.
    fn snooze_line(&mut self, ui: &mut Ui, line: &mut Line, flow: &mut Flow) -> Option<Edit> {
        let id = |part: &str| format!("{ROW}:{part}:{}", line.key);
        let (when_id, unit_id, field_id) = (id("when"), id("unit"), id("field"));
        let small = font(12.0, Weight::Regular);
        let muted = theme::muted_foreground();
        let when = match line.preset.when {
            When::After(_) => AFTER,
            When::At { day, .. } => day.wire(),
            When::Unknown => {
                let text = "Unknown option";
                let place = flow.place(widgets::text_width(ui, text, small.clone()));
                widgets::text_in(ui, place, text, small, muted);
                return None;
            }
        };
        let days = Day::ALL.map(|day| (day.wire().to_owned(), day_name(day)));
        let choices = std::iter::once((AFTER.to_owned(), "In".to_owned()));
        let choices = choices.chain(days).collect();
        let chosen = self.snooze_select(ui, when_id, "When", flow.place(128.0), when, choices);
        if let Some(chosen) = chosen.filter(|chosen| chosen != when) {
            return line.at(&chosen).map(Edit::To);
        }
        match line.preset.when {
            When::After(minutes) => {
                let (unit, amount) = line.amount(minutes);
                let stepper = flow.place(128.0);
                let step = |ui: &mut Ui, left: f32, icon: &str, name: &str| {
                    let place =
                        Rect::from_min_size(Pos2::new(left, stepper.top()), Vec2::splat(CONTROL));
                    let salt = (icon, line.key);
                    widgets::icon_button(ui, place, salt, icon, 14.0, muted, name).clicked()
                };
                let less = step(ui, stepper.left(), "minus", "Decrease");
                let more = step(ui, stepper.right() - CONTROL, "plus", "Increase");
                let field = stepper.shrink2(Vec2::new(CONTROL + 2.0, 0.0));
                let mut text = line.typed.clone().unwrap_or_else(|| amount.to_string());
                let (changed, left, text) =
                    number_or_text_field(ui, field, &field_id, &mut text, ("Snooze for", ""));
                if changed {
                    line.typed = Some(text);
                }
                let mut next = amount;
                if left || less || more {
                    let typed = line.typed.take();
                    next = typed
                        .and_then(|text| typed_amount(&text, unit))
                        .unwrap_or(amount);
                }
                let most = MAX_MINUTES / UNITS[unit].0;
                next = next
                    .saturating_add(more.into())
                    .saturating_sub(less.into())
                    .clamp(1, most);
                let units = UNITS.iter().enumerate().map(|(index, (_, name))| {
                    let name = format!("{name}{}", if amount == 1 { "" } else { "s" });
                    (index.to_string(), name)
                });
                let place = flow.place(112.0);
                let chosen = self.snooze_select(
                    ui,
                    unit_id,
                    "Unit",
                    place,
                    &unit.to_string(),
                    units.collect(),
                );
                let chosen = chosen.and_then(|chosen| chosen.parse().ok());
                if let Some(chosen) = chosen.filter(|chosen| *chosen != unit) {
                    return Some(Edit::Unit(chosen));
                }
                (next != amount).then(|| Edit::To(When::After(next * UNITS[unit].0)))
            }
            When::At { day, hour, minute } => {
                let at = flow.place(widgets::text_width(ui, "at", small.clone()));
                widgets::text_in(ui, at, "at", small, muted);
                let field = flow.place(96.0);
                let shown = || time_text(hour, minute);
                let mut text = line.typed.clone().unwrap_or_else(shown);
                let (changed, left, text) =
                    number_or_text_field(ui, field, &field_id, &mut text, ("Snooze until", ""));
                if changed {
                    line.typed = Some(text);
                }
                if !left {
                    return None;
                }
                let (hour_to, minute_to) = typed_time(&line.typed.take()?)?;
                let to = When::At {
                    day,
                    hour: hour_to,
                    minute: minute_to,
                };
                (to != line.preset.when).then_some(Edit::To(to))
            }
            When::Unknown => None,
        }
    }
}

/// What the line gives in the menu, at the right, and its cross; returns whether it was clicked.
fn preview_and_cross(
    ui: &mut Ui,
    key: u64,
    index: usize,
    preview: &Result<(String, String), &'static str>,
    flow: &mut Flow,
) -> bool {
    let small = font(12.0, Weight::Regular);
    let muted = theme::muted_foreground();
    let (label, when) = match preview {
        Ok((label, when)) => (label.as_str(), when.as_str()),
        Err(reason) => ("", *reason),
    };
    let gap = if label.is_empty() || when.is_empty() {
        0.0
    } else {
        GAP
    };
    let label_width = widgets::text_width(ui, label, small.clone());
    let width = label_width + gap + widgets::text_width(ui, when, small.clone());
    let rest = flow.rest(width + GAP + CONTROL);
    let cross = Rect::from_min_size(
        Pos2::new(rest.right() - CONTROL, rest.top()),
        Vec2::splat(CONTROL),
    );
    let right = cross.left() - GAP;
    let left = (right - width).max(rest.left());
    let color = theme::foreground();
    let named = Rect::from_min_max(Pos2::new(left, rest.top()), Pos2::new(right, rest.bottom()));
    widgets::text_in(ui, named, label, small.clone(), color);
    let timed = Rect::from_min_max(named.min + Vec2::new(label_width + gap, 0.0), named.max);
    widgets::text_in(ui, timed, when, small, muted);
    let name = format!("Remove snooze option {}", index + 1);
    widgets::icon_button(ui, cross, ("remove", key), "x", 14.0, muted, &name).clicked()
}

/// "Add option" at `at`: its place, and whether it was clicked.
fn add_button(ui: &mut Ui, at: Pos2) -> (Rect, bool) {
    let label = "Add option";
    let medium = font(12.0, Weight::Medium);
    let width = 8.0 + 14.0 + 6.0 + widgets::text_width(ui, label, medium.clone()) + 8.0;
    // The label stands on the lines' edge, the hover around it.
    let rect = Rect::from_min_size(at - Vec2::new(8.0, 0.0), Vec2::new(width.ceil(), CONTROL));
    let response = ui.interact(rect, ui.id().with("add-snooze-option"), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let color = if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme::accent());
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    let icon = Rect::from_min_size(rect.min + Vec2::new(8.0, 7.0), Vec2::splat(14.0));
    theme::paint_icon(ui, "plus", icon, 14.0, color);
    let text = Rect::from_min_max(Pos2::new(icon.right() + 6.0, rect.top()), rect.max);
    widgets::text_in(ui, text, label, medium, color);
    (rect, response.clicked())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_saved_as_the_server_writes_them() {
        // The menu then offers "This evening" before "In 1 hour".
        let now = Local.with_ymd_and_hms(2026, 10, 20, 17, 30, 0).unwrap();
        let mut options = SnoozeOptions::default();
        options.reset(now);
        let written: Vec<Value> = snooze_presets::defaults()
            .iter()
            .map(SnoozePreset::to_value)
            .collect();
        assert_ne!(options.options(), snooze_presets::defaults());
        assert_eq!(options.to_save(), written);
        // Any other list goes as it shows.
        let first = options.lines[0].key;
        options.edit(first, Edit::Remove);
        let shown: Vec<Value> = options
            .options()
            .iter()
            .map(SnoozePreset::to_value)
            .collect();
        assert_eq!(options.to_save(), shown);
    }
}
