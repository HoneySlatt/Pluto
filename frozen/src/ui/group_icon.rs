//! The icon of a thread group, chosen in its Edit dialog (`ThreadGroupIconEditor.tsx`,
//! `ProjectIconPicker`): a Lucide icon or letters in a color, or an emoji.

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::thread_groups::ThreadGroup;
use serde_json::{Value, json};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme::{self, Weight, font};
use crate::ui::action_editor::input;
use crate::ui::organize_dialog::{FIELD, SPACE, block, label};
use crate::ui::{emoji, lucide, project_icon, widgets};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Icon,
    Emoji,
    Letters,
}

const MODES: [(Mode, &str); 3] = [
    (Mode::Icon, "Icon"),
    (Mode::Emoji, "Emoji"),
    (Mode::Letters, "Monogram"),
];

/// The height that holds any mode's fields, so that the dialog keeps its size.
const FIELDS: f32 = 200.0;
/// An icon to pick, and a color.
const CELL: f32 = 36.0;
const SWATCH: f32 = 20.0;

/// The icon being chosen.
pub(crate) struct IconDraft {
    mode: Mode,
    /// A Lucide name.
    name: String,
    color: String,
    emoji: String,
    letters: String,
    search: String,
    /// The group's icon as it would be saved: the one it has until the user changes it.
    chosen: Chosen,
}

#[derive(Clone, Debug, PartialEq)]
enum Chosen {
    None,
    Icon(Value),
    /// What is typed is no emoji, or no letters.
    Invalid,
}

/// `ProjectMonogramText`, at most two characters as the reader sees them, in capitals.
fn monogram(typed: &str) -> Option<String> {
    let text = typed.trim().to_uppercase();
    let count = text.graphemes(true).count();
    let letters = text
        .graphemes(true)
        .all(|grapheme| grapheme.chars().next().is_some_and(char::is_alphanumeric));
    // `Schema.isMaxLength`: accents piled on a letter are cut nowhere, only refused.
    let short = text.encode_utf16().count() <= 32;
    ((1..=2).contains(&count) && letters && short).then_some(text)
}

impl IconDraft {
    /// `initialProjectIconDraft`: starts from the group's icon, else from what its name gives.
    pub(crate) fn new(group: &ThreadGroup) -> Self {
        let icon = group.icon();
        let text = |key: &str| {
            let text = icon.and_then(|icon| icon[key].as_str());
            text.map(str::to_owned)
        };
        let of_kind = |kind: &str| icon.is_some_and(|icon| icon["kind"] == kind);
        let mode = match () {
            () if of_kind("emoji") => Mode::Emoji,
            () if of_kind("monogram") => Mode::Letters,
            () => Mode::Icon,
        };
        let automatic = project_icon::derived(&group.name);
        Self {
            mode,
            name: text("name")
                .filter(|_| of_kind("lucide"))
                .unwrap_or_else(|| "folder-code".into()),
            color: text("color")
                .filter(|name| project_icon::color_named(name).is_some())
                .unwrap_or_else(|| project_icon::derived_color_name(&group.name).into()),
            emoji: text("emoji").unwrap_or_else(|| "💻".into()),
            letters: text("text").unwrap_or(automatic.monogram),
            search: String::new(),
            chosen: icon.map_or(Chosen::None, |icon| Chosen::Icon(icon.clone())),
        }
    }

    /// The icon to save, `Some(None)` for a group without one; `None` when what is typed is not
    /// an icon.
    pub(crate) fn chosen(&self) -> Option<Option<Value>> {
        match &self.chosen {
            Chosen::None => Some(None),
            Chosen::Icon(icon) => Some(Some(icon.clone())),
            Chosen::Invalid => None,
        }
    }

    /// `projectIconFromDraft`.
    fn choose(&mut self) {
        let icon = match self.mode {
            Mode::Icon => Some(json!({"kind": "lucide", "name": self.name, "color": self.color})),
            Mode::Emoji => {
                emoji::first_emoji(&self.emoji).map(|e| json!({"kind": "emoji", "emoji": e}))
            }
            Mode::Letters => monogram(&self.letters)
                .map(|text| json!({"kind": "monogram", "text": text, "color": self.color})),
        };
        self.chosen = icon.map_or(Chosen::Invalid, Chosen::Icon);
    }

    /// The fields, and what the group's heading will look like with `name` and `count` threads.
    pub(crate) fn fields(&mut self, ui: &mut Ui, name: &str, count: usize) {
        let mut changed = self.modes(ui);
        block(ui, 12.0);
        let area = block(ui, FIELDS);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        changed |= match self.mode {
            Mode::Icon => self.icons(&mut child),
            Mode::Emoji => {
                let line = block(&mut child, FIELD);
                let id = "group-emoji";
                input(
                    &mut child,
                    line,
                    id,
                    &mut self.emoji,
                    "Paste an emoji",
                    false,
                )
                .changed()
            }
            Mode::Letters => {
                label(&mut child, "Letters");
                let line = block(&mut child, FIELD);
                let id = "group-letters";
                let typed = input(&mut child, line, id, &mut self.letters, "", false).changed();
                hint(&mut child, "One or two letters or numbers.");
                typed
            }
        };
        if self.mode != Mode::Emoji {
            block(ui, SPACE);
            changed |= self.colors(ui);
        }
        if changed {
            self.choose();
        }
        block(ui, SPACE);
        self.preview(ui, name, count);
    }

    /// The three kinds; true when another one was picked.
    fn modes(&mut self, ui: &mut Ui) -> bool {
        let line = block(ui, 28.0);
        let mut x = line.left();
        let mut picked = false;
        for (mode, name) in MODES {
            let medium = font(14.0, Weight::Medium);
            let width = widgets::text_width(ui, name, medium.clone()) + 24.0;
            let tab = Rect::from_min_size(Pos2::new(x, line.top()), Vec2::new(width, 28.0));
            let response = ui.interact(tab, ui.id().with(("group-icon", name)), Sense::click());
            let on = self.mode == mode;
            response.widget_info(|| {
                let kind = egui::WidgetType::SelectableLabel;
                egui::WidgetInfo::selected(kind, ui.is_enabled(), on, name)
            });
            let color = if on || response.hovered() {
                theme::foreground()
            } else {
                theme::muted_foreground()
            };
            if on {
                ui.painter()
                    .rect_filled(tab, CornerRadius::same(8), theme::overlay(0.08));
            }
            let text = Rect::from_min_max(tab.min + Vec2::new(12.0, 0.0), tab.max);
            widgets::text_in(ui, text, name, medium, color);
            if response.clicked() && !on {
                self.mode = mode;
                picked = true;
            }
            x += width + 4.0;
        }
        picked
    }

    fn icons(&mut self, ui: &mut Ui) -> bool {
        let line = block(ui, FIELD);
        let search = &mut self.search;
        input(
            ui,
            line,
            "group-icon-search",
            search,
            "Search all Lucide icons",
            false,
        );
        block(ui, 8.0);
        let mut names = lucide::filter(&self.search);
        let own = self.name.clone();
        if self.search.trim().is_empty() && !names.contains(&own.as_str()) {
            names.insert(0, own.as_str());
        }
        if names.is_empty() {
            hint(ui, "No icon has this name.");
            return false;
        }
        let tint = project_icon::color_named(&self.color).unwrap_or(theme::foreground());
        let mut picked = None;
        let height = ui.available_height();
        egui::ScrollArea::vertical()
            .id_salt("group-icons")
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let width = ui.available_width();
                let columns = (width / CELL).floor().max(1.0) as usize;
                let rows = names.len().div_ceil(columns);
                let grid = block(ui, rows as f32 * CELL);
                for (index, name) in names.iter().enumerate() {
                    let at = Vec2::new((index % columns) as f32, (index / columns) as f32) * CELL;
                    let cell = Rect::from_min_size(grid.min + at, Vec2::splat(CELL)).shrink(2.0);
                    if !ui.is_rect_visible(cell) {
                        continue;
                    }
                    let response = ui
                        .interact(
                            cell,
                            ui.id().with(("group-icon-cell", *name)),
                            Sense::click(),
                        )
                        .on_hover_text(name.replace('-', " "));
                    let on = *name == own && matches!(self.chosen, Chosen::Icon(_));
                    selectable(ui, cell, on, response.hovered());
                    let icon = Rect::from_center_size(cell.center(), Vec2::splat(18.0));
                    lucide::paint(ui, icon, name, tint);
                    if response.clicked() {
                        picked = Some((*name).to_owned());
                    }
                }
            });
        let clicked = picked.is_some();
        if let Some(name) = picked {
            self.name = name;
        }
        clicked
    }

    fn colors(&mut self, ui: &mut Ui) -> bool {
        label(ui, "Color");
        let step = SWATCH + 7.0;
        let columns = ((ui.available_width() + 7.0) / step).floor().max(1.0) as usize;
        let rows = theme::PROJECT_COLOR_NAMES.len().div_ceil(columns);
        let grid = block(ui, rows as f32 * step - 7.0);
        let mut picked = false;
        for (index, (name, color)) in theme::PROJECT_COLOR_NAMES
            .iter()
            .zip(theme::PROJECT_COLORS)
            .enumerate()
        {
            let at = Vec2::new((index % columns) as f32, (index / columns) as f32) * step;
            let cell = Rect::from_min_size(grid.min + at, Vec2::splat(SWATCH));
            let response = ui
                .interact(cell, ui.id().with(("group-color", *name)), Sense::click())
                .on_hover_text(*name);
            let on = self.color == *name;
            response.widget_info(|| {
                let kind = egui::WidgetType::RadioButton;
                egui::WidgetInfo::selected(kind, ui.is_enabled(), on, *name)
            });
            let radius = if response.hovered() { 9.0 } else { 8.0 };
            ui.painter().circle_filled(cell.center(), radius, color);
            if on {
                let ring = Stroke::new(1.5, theme::foreground());
                ui.painter().circle_stroke(cell.center(), 10.5, ring);
            }
            if response.clicked() {
                self.color = (*name).to_owned();
                picked = true;
            }
        }
        picked
    }

    fn preview(&mut self, ui: &mut Ui, name: &str, count: usize) {
        let title = label(ui, "Preview");
        if self.chosen != Chosen::None {
            let text = "Remove icon";
            let small = font(12.0, Weight::Medium);
            let width = widgets::text_width(ui, text, small.clone());
            let button = Rect::from_min_max(
                Pos2::new(title.right() - width - 12.0, title.top() - 4.0),
                Pos2::new(title.right(), title.top() + 20.0),
            );
            let response = ui.interact(button, ui.id().with("group-no-icon"), Sense::click());
            if response.hovered() {
                ui.painter()
                    .rect_filled(button, CornerRadius::same(6), theme::accent());
            }
            let inside = Rect::from_min_max(button.min + Vec2::new(6.0, 0.0), button.max);
            widgets::text_in(ui, inside, text, small, theme::error_foreground());
            if response.clicked() {
                self.chosen = Chosen::None;
            }
        }
        let row = block(ui, 36.0);
        ui.painter().rect_stroke(
            row,
            CornerRadius::same(10),
            Stroke::new(1.0, theme::border()),
            StrokeKind::Inside,
        );
        let mut x = row.left() + 8.0;
        if let Chosen::Icon(icon) = &self.chosen {
            let slot = Rect::from_min_size(Pos2::new(x, row.center().y - 8.0), Vec2::splat(16.0));
            project_icon::paint(ui, slot, &crate::ui::sidebar_groups::wearing(icon));
            x += 24.0;
        }
        let count = count.to_string();
        let small = font(12.0, Weight::Regular);
        let end = row.right() - 8.0 - widgets::tabular_width(ui, &count, small.clone());
        let at = Pos2::new(end, row.center().y - 8.0);
        widgets::tabular_text(ui, at, &count, small, theme::secondary_label(), 16.0);
        let text = Rect::from_min_max(Pos2::new(x, row.top()), Pos2::new(end - 8.0, row.bottom()));
        let color = theme::foreground();
        widgets::text_in(ui, text, name, font(14.0, Weight::Medium), color);
    }
}

/// A picker cell's surface: ringed when chosen.
fn selectable(ui: &Ui, cell: Rect, on: bool, hovered: bool) {
    let fill = if on || hovered {
        theme::accent()
    } else {
        Color32::TRANSPARENT
    };
    let ring = if on {
        theme::foreground()
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(
        cell,
        CornerRadius::same(8),
        fill,
        Stroke::new(1.0, ring),
        StrokeKind::Inside,
    );
}

/// A line of 12px help under a field.
pub(crate) fn hint(ui: &mut Ui, text: &str) {
    let line = block(ui, 24.0);
    let color = theme::muted_foreground();
    widgets::text_in(ui, line, text, font(12.0, Weight::Regular), color);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(icon: Value) -> ThreadGroup {
        let raw = json!({"id": "g", "name": "Release week", "icon": icon});
        ThreadGroup::try_from(raw).unwrap()
    }

    #[test]
    fn the_icon_stays_as_it_is_until_it_is_changed() {
        for icon in [
            json!({"kind": "lucide", "name": "rocket", "color": "teal"}),
            json!({"kind": "emoji", "emoji": "🚀"}),
            json!({"kind": "monogram", "text": "RW", "color": "pink"}),
            // From a later version of the server.
            json!({"kind": "sticker", "ref": 4}),
        ] {
            let draft = IconDraft::new(&group(icon.clone()));
            assert_eq!(draft.chosen(), Some(Some(icon)));
        }
        assert_eq!(IconDraft::new(&group(Value::Null)).chosen(), Some(None));
    }

    #[test]
    fn each_kind_is_written_as_the_server_reads_it() {
        let mut draft = IconDraft::new(&group(Value::Null));
        draft.color = "teal".into();
        draft.name = "rocket".into();
        draft.choose();
        let lucide = json!({"kind": "lucide", "name": "rocket", "color": "teal"});
        assert_eq!(draft.chosen(), Some(Some(lucide)));

        draft.mode = Mode::Letters;
        draft.letters = " rw ".into();
        draft.choose();
        let letters = json!({"kind": "monogram", "text": "RW", "color": "teal"});
        assert_eq!(draft.chosen(), Some(Some(letters)));

        draft.mode = Mode::Emoji;
        draft.emoji = " 🧪 lab".into();
        draft.choose();
        assert_eq!(
            draft.chosen(),
            Some(Some(json!({"kind": "emoji", "emoji": "🧪"})))
        );
        draft.emoji = "lab".into();
        draft.choose();
        assert_eq!(draft.chosen(), None, "it cannot be saved");
    }

    #[test]
    fn a_monogram_is_one_or_two_letters_or_numbers() {
        for (typed, wanted) in [
            ("a", Some("A")),
            (" é2 ", Some("É2")),
            ("e\u{301}x", Some("E\u{301}X")),
            ("", None),
            ("abc", None),
            ("-", None),
            ("a!", None),
            ("🚀", None),
        ] {
            assert_eq!(monogram(typed).as_deref(), wanted, "{typed:?}");
        }
        assert_eq!(monogram(&format!("e{}", "\u{301}".repeat(40))), None);
    }
}
