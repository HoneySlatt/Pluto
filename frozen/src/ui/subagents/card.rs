//! The card over a subagent's row (`SubagentTooltipContent.tsx`): what it runs on, how it stands,
//! where it works when that is elsewhere, and what it last reported. It shows while the pointer
//! rests on the row or the keyboard is on it, and says only what the client knows already: nothing
//! is asked of the server for it.

use std::time::Duration;

use eframe::egui::{
    self, Color32, CornerRadius, Id, Pos2, Rect, Response, Stroke, StrokeKind, Ui, Vec2,
};
use serde_json::Value;

use crate::app::App;
use crate::model::{ModelSelection, subagent_display_title};
use crate::theme::{self, Weight, font};
use crate::ui::branch_picker::middle_truncate;
use crate::ui::widgets;

/// How long the pointer rests on a row before its card shows (`delay={200}`), in seconds.
const DELAY: f64 = 0.2;
/// `max-w-80`.
const WIDTH: f32 = 320.0;
const PADDING: f32 = 12.0;
const TITLE: f32 = 16.0;
const TITLE_GAP: f32 = 8.0;
const LINE: f32 = 18.0;
/// Where a line's text starts, after its icon.
const TEXT: f32 = 22.0;
/// The least between a card and its row, and between it and the window's edges.
const GAP: f32 = 4.0;
const EDGE: f32 = 5.0;

/// Where a card goes: over its row, or beside the panel that holds the row.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Side {
    Top,
    Left,
}

/// What a card tells of its subagent.
pub(crate) struct Card {
    pub title: String,
    pub driver: String,
    /// Its model is empty when the agent did not say it.
    pub selection: ModelSelection,
    pub status: String,
    pub elapsed: Option<String>,
    /// Its thread and the one that launched it.
    pub child: Option<String>,
    pub parent: Option<String>,
    pub preview: Option<String>,
}

/// The row that the pointer rests on: one at most.
#[derive(Clone, Copy)]
struct Pointed {
    row: Id,
    since: f64,
    /// A press closes its card until the pointer comes back.
    pressed: bool,
    frame: u64,
}

struct Line {
    icon: &'static str,
    tint: Color32,
    /// What it is, for those who do not see the icon.
    label: &'static str,
    text: String,
    color: Color32,
    /// After the text, which is cut first.
    end: Option<(&'static str, String)>,
}

/// `resolveSubagentMetadata`: the model that was `said` to run, else the one `chosen`, whose options
/// tell nothing of another.
pub(crate) fn running_on(
    instance: &str,
    said: Option<&str>,
    chosen: Option<&ModelSelection>,
) -> ModelSelection {
    let said = said.map(str::trim).filter(|model| !model.is_empty());
    let model = said.or(chosen.map(|chosen| chosen.model.trim()));
    let model = model.unwrap_or_default();
    let account = chosen.map(|chosen| chosen.instance_id.as_str());
    let same = chosen.filter(|chosen| chosen.model.trim() == model);
    ModelSelection {
        instance_id: account
            .filter(|id| !id.is_empty())
            .unwrap_or(instance)
            .to_owned(),
        model: model.to_owned(),
        options: same.and_then(|chosen| chosen.options.clone()),
    }
}

/// Whether the card of `row` shows. The pointer decides before the keyboard.
fn shows(ui: &Ui, row: &Response) -> bool {
    let key = Id::new("subagent-card");
    let frame = ui.ctx().cumulative_frame_nr();
    let (now, press) = ui.input(|i| (i.time, i.pointer.any_pressed()));
    // A row that scrolled away or closed no longer says that the pointer left it.
    let last = ui.data(|d| d.get_temp::<Pointed>(key));
    let last = last.filter(|last| last.frame + 1 >= frame);
    if row.hovered() && ui.ctx().dragged_id().is_none() {
        let same = last.filter(|last| last.row == row.id);
        let since = same.map_or(now, |last| last.since);
        let pressed = press || same.is_some_and(|last| last.pressed);
        let pointed = Pointed {
            row: row.id,
            since,
            pressed,
            frame,
        };
        ui.data_mut(|d| d.insert_temp(key, pointed));
        let left = DELAY - (now - since);
        if left > 0.0 && !pressed {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(left));
        }
        return left <= 0.0 && !pressed;
    }
    row.has_focus() && last.is_none_or(|last| last.row == row.id)
}

/// A card's place by its `row`, whole in the window.
fn place(row: Rect, size: Vec2, side: Side, screen: Rect) -> Rect {
    let screen = screen.shrink(EDGE);
    let beside = row.left() - GAP - size.x;
    let min = if side == Side::Left && beside >= screen.left() {
        Pos2::new(beside, row.center().y - size.y / 2.0)
    } else {
        let above = row.top() - GAP - size.y;
        let under = above < screen.top();
        Pos2::new(
            row.center().x - size.x / 2.0,
            if under { row.bottom() + GAP } else { above },
        )
    };
    let last = screen.max - size;
    let min = Pos2::new(min.x.min(last.x), min.y.min(last.y)).max(screen.min);
    Rect::from_min_size(min, size)
}

/// Whether the options state `value`: an effort that nobody chose is not said.
fn states(options: Option<&Value>, value: &str) -> bool {
    match options {
        Some(Value::Array(options)) => options.iter().any(|option| option["value"] == value),
        Some(Value::Object(options)) => options.values().any(|option| option == value),
        _ => false,
    }
}

/// `getTraitsSpeedDisplay`: one of the options asks for a faster model.
fn is_fast(options: Option<&Value>) -> bool {
    let Some(options) = options.and_then(Value::as_array) else {
        return false;
    };
    options.iter().any(|option| {
        let tiers = ["fast", "priority", "ultrafast"];
        let tier = option["value"].as_str();
        option["id"] == "fastMode" && option["value"] == true
            || option["id"] == "serviceTier" && tier.is_some_and(|tier| tiers.contains(&tier))
    })
}

/// "In progress" of `in_progress`.
fn status_word(status: &str) -> String {
    let text = status.replace('_', " ");
    let mut letters = text.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}

impl App {
    /// Shows the card of `row` while it is asked for.
    pub(crate) fn subagent_hover_card(
        &self,
        ui: &Ui,
        row: &Response,
        side: Side,
        card: impl FnOnce() -> Card,
    ) {
        if !shows(ui, row) {
            return;
        }
        let card = card();
        let child = card.child.as_deref().and_then(|id| self.listed_thread(id));
        let title = child.map(|child| subagent_display_title(&child.title));
        let title = title.filter(|title| !title.is_empty());
        let title = title.unwrap_or_else(|| card.title.clone());
        let lines = self.subagent_card_lines(&card);
        paint(ui, row, side, &title, &lines);
        // The keyboard is on the row: the card is what a screen reader says after its name.
        let said = lines.iter().map(|line| {
            let end = line.end.iter().map(|(_, end)| end.as_str());
            let parts = [line.label, &line.text].into_iter().chain(end);
            let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
            parts.join(" ")
        });
        let said = said.collect::<Vec<_>>().join(", ");
        ui.ctx()
            .accesskit_node_builder(row.id, |node| node.set_description(said));
    }

    fn subagent_card_lines(&self, card: &Card) -> Vec<Line> {
        let muted = theme::muted_foreground();
        let line = |icon, label, text| Line {
            icon,
            tint: muted,
            label,
            text,
            color: muted,
            end: None,
        };
        let mut lines = vec![self.subagent_model_line(card)];
        let (icon, color) = match card.status.as_str() {
            "running" | "in_progress" | "pending" | "waiting" => ("circle-dashed", theme::BLUE_500),
            "failed" | "error" => ("circle-x", theme::error()),
            "completed" => ("check", theme::EMERALD_500),
            _ => ("circle-dashed", muted),
        };
        lines.push(Line {
            tint: color,
            color,
            end: card.elapsed.clone().map(|elapsed| ("", elapsed)),
            ..line(icon, "", status_word(&card.status))
        });
        let places = self.subagent_places(card).into_iter();
        lines.extend(places.map(|(icon, label, text)| line(icon, label, text)));
        let preview = card.preview.iter();
        lines.extend(preview.map(|preview| line("terminal", "", preview.clone())));
        lines
    }

    /// The model, the account where several share a mark, and the effort and the speed chosen.
    fn subagent_model_line(&self, card: &Card) -> Line {
        let selection = &card.selection;
        let options = selection.options.as_ref();
        let mut text = if selection.model.trim().is_empty() {
            "Not reported".to_owned()
        } else {
            self.model_label(selection).0
        };
        let providers = self.providers();
        let provider = providers
            .iter()
            .find(|provider| provider["instanceId"] == selection.instance_id.as_str());
        if let Some(provider) = provider {
            // `shouldShowInstanceBadge`.
            let siblings = providers.iter().filter(|other| {
                other["driver"] == provider["driver"]
                    && (provider["enabled"] == false || other["enabled"] != false)
            });
            let accent = provider["accentColor"].as_str();
            let accent = accent.and_then(crate::ui::accent_picker::parse);
            if let Some(name) = provider["displayName"].as_str()
                && (accent.is_some() || siblings.count() > 1)
            {
                text = format!("{text} · {name}");
            }
        }
        let effort = self.effort(selection);
        let effort = effort.filter(|(value, _)| value != "default" && states(options, value));
        let effort = effort.map(|(_, label)| label);
        let fast = is_fast(options);
        let driver = self.provider_driver(&selection.instance_id);
        let mark =
            crate::ui::pickers::provider_icon(driver.as_deref().unwrap_or(card.driver.as_str()));
        let muted = theme::muted_foreground();
        Line {
            icon: mark.map_or("bot", |(icon, _)| icon),
            tint: theme::alpha(muted, if mark.is_some() { 0.6 } else { 1.0 }),
            label: "",
            text,
            color: theme::alpha(theme::foreground(), 0.75),
            end: (fast || effort.is_some())
                .then(|| (if fast { "zap" } else { "" }, effort.unwrap_or_default())),
        }
    }

    /// `resolveSubagentMetadata`: its project and its checkout, when they are not the parent's.
    fn subagent_places(&self, card: &Card) -> Vec<(&'static str, &'static str, String)> {
        let listed = |id: &Option<String>| self.listed_thread(id.as_deref()?);
        let (Some(parent), Some(child)) = (listed(&card.parent), listed(&card.child)) else {
            return Vec::new();
        };
        let project = self.state.project(&child.project_id);
        let mut places = Vec::new();
        if child.project_id != parent.project_id
            && let Some(project) = project
        {
            places.push(("folder", "Project", project.title.clone()));
        }
        let home = self.state.project(&parent.project_id);
        let home = home.map(|project| project.workspace_root.as_str());
        let home = parent.worktree_path.as_deref().or(home);
        let there = project.map(|project| project.workspace_root.as_str());
        let there = child.worktree_path.as_deref().or(there);
        let Some((_, there)) = home.zip(there).filter(|(home, there)| home != there) else {
            return places;
        };
        places.push(match &child.branch {
            Some(branch) => ("git-branch", "Branch", branch.clone()),
            None => {
                let name = there.trim_end_matches('/').rsplit('/').next();
                let label = if child.worktree_path.is_some() {
                    "Worktree"
                } else {
                    "Workspace"
                };
                ("folder", label, name.unwrap_or(there).to_owned())
            }
        });
        places
    }
}

fn paint(ui: &Ui, row: &Response, side: Side, title: &str, lines: &[Line]) {
    let regular = font(12.0, Weight::Regular);
    let medium = font(12.0, Weight::Medium);
    let end_width = |line: &Line| {
        let (icon, text) = line.end.as_ref()?;
        let icon = if icon.is_empty() { 0.0 } else { 16.0 };
        Some(8.0 + icon + widgets::tabular_width(ui, text, regular.clone()))
    };
    let widths = lines.iter().map(|line| {
        let text = widgets::text_width(ui, &line.text, regular.clone());
        TEXT + text + end_width(line).unwrap_or(0.0)
    });
    let widest = widths.fold(widgets::text_width(ui, title, medium.clone()), f32::max);
    let screen = ui.ctx().content_rect();
    let most = WIDTH.min(screen.width() - 2.0 * EDGE);
    let height = PADDING + TITLE + TITLE_GAP + lines.len() as f32 * LINE + PADDING;
    let size = Vec2::new((widest.ceil() + 1.0 + 2.0 * PADDING).min(most), height);
    let rect = place(row.rect, size, side, screen);
    let layer = egui::LayerId::new(egui::Order::Tooltip, row.id.with("card"));
    let painter = ui.ctx().layer_painter(layer);
    let shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 25,
        spread: 0,
        color: Color32::from_black_alpha(60),
    };
    painter.add(shadow.as_shape(rect, CornerRadius::same(6)));
    painter.rect(
        rect,
        CornerRadius::same(6),
        widgets::menu_surface(),
        Stroke::new(1.0, widgets::menu_outline()),
        StrokeKind::Inside,
    );
    // Not a child of the row's: the ids of what follows the row are the same with and without it.
    let builder = egui::UiBuilder::new().layer_id(layer).max_rect(rect);
    let ui = &Ui::new(ui.ctx().clone(), layer.id, builder);
    let inner = rect.shrink(PADDING);
    let at = Rect::from_min_size(inner.min, Vec2::new(inner.width(), TITLE));
    widgets::text_in(ui, at, title, medium, theme::foreground());
    let mut top = at.bottom() + TITLE_GAP;
    for line in lines {
        let center = top + LINE / 2.0;
        let icon_at =
            |left: f32| Rect::from_center_size(Pos2::new(left + 6.0, center), Vec2::splat(12.0));
        theme::paint_icon(ui, line.icon, icon_at(inner.left() + 2.0), 12.0, line.tint);
        let mut right = inner.right();
        if let (Some((icon, text)), Some(width)) = (&line.end, end_width(line)) {
            let mut left = right - width + 8.0;
            right -= width;
            if !icon.is_empty() {
                theme::paint_icon(ui, icon, icon_at(left), 12.0, theme::muted_foreground());
                left += 16.0;
            }
            let at = Pos2::new(left, top + 1.0);
            let color = theme::muted_foreground();
            widgets::tabular_text(ui, at, text, regular.clone(), color, 16.0);
        }
        let at = Rect::from_min_max(
            Pos2::new(inner.left() + TEXT, top),
            Pos2::new(right + 1.0, top + LINE),
        );
        // Branches, folders and paths differ at their end.
        let text = middle_truncate(ui, &line.text, regular.clone(), at.width());
        widgets::text_in(ui, at, &text, regular.clone(), line.color);
        top += LINE;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_card_stays_in_the_window() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 600.0));
        let size = Vec2::new(300.0, 120.0);
        let row =
            |left: f32, top: f32| Rect::from_min_size(Pos2::new(left, top), Vec2::new(340.0, 48.0));
        // Over its row, under it at the top of the window.
        let over = place(row(10.0, 300.0), size, Side::Top, screen);
        assert_eq!(over.bottom(), 296.0);
        let under = place(row(10.0, 60.0), size, Side::Top, screen);
        assert_eq!(under.top(), 112.0);
        // Beside the panel, where there is room.
        let wide = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 600.0));
        let beside = place(row(1000.0, 300.0), size, Side::Left, wide);
        assert_eq!((beside.right(), beside.center().y), (996.0, 324.0));
        let narrow = place(row(10.0, 300.0), size, Side::Left, screen);
        assert_eq!(narrow.bottom(), 296.0);
        for top in [0.0, 30.0, 300.0, 580.0] {
            for side in [Side::Top, Side::Left] {
                for (screen, left) in [(screen, 10.0), (wide, 1000.0), (wide, 1200.0)] {
                    let card = place(row(left, top), size, side, screen);
                    assert!(screen.contains_rect(card), "{card:?} in {screen:?}");
                }
            }
        }
    }

    #[test]
    fn only_what_was_chosen_is_said() {
        let list = json!([{"id": "effort", "value": "high"}, {"id": "fastMode", "value": true}]);
        assert!(states(Some(&list), "high") && !states(Some(&list), "medium"));
        assert!(states(Some(&json!({"effort": "high"})), "high"));
        assert!(!states(None, "high") && !states(Some(&json!("high")), "high"));
        assert!(is_fast(Some(&list)));
        assert!(is_fast(Some(
            &json!([{"id": "serviceTier", "value": "priority"}])
        )));
        for options in [
            json!([{"id": "fastMode", "value": false}]),
            json!([{"id": "serviceTier", "value": "default"}]),
            json!([{"id": "effort", "value": "fast"}]),
            json!(null),
        ] {
            assert!(!is_fast(Some(&options)), "{options}");
        }
        assert!(!is_fast(None));
        assert_eq!(status_word("in_progress"), "In progress");
        assert_eq!(status_word(""), "");
    }
}
