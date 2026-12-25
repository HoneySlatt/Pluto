//! The timeline's minimap (`MessagesTimeline`'s `TimelineMinimap`,
//! `timelineMinimapItems.ts`): one marker per user message on a rail in the
//! left gutter, those on screen lit; hovering the strip widens the marker
//! under the pointer and its neighbours and shows that turn's prompt and
//! answer; a click scrolls to it. Hidden below two turns, and inert when
//! the gutter is too narrow.

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::theme::{self, Weight, font};
use crate::ui::widgets;

/// A user message's row: its top and height in the timeline's content, and
/// the turn's texts, whole: only those of the marker under the pointer are read.
pub(crate) struct Item<'a> {
    pub top: f32,
    pub height: f32,
    pub user: &'a str,
    pub assistant: Option<&'a str>,
}

/// `TIMELINE_MINIMAP_PERSISTENT_GUTTER`: from this gutter it always shows.
const PERSISTENT_GUTTER: f32 = 48.0;
const SPACING: f32 = 8.0;
/// What a turn gone to leaves above it (`TIMELINE_MINIMAP_TARGET_OFFSET`).
const ABOVE: f32 = 24.0;

/// Where to scroll for the turn after the one in sight, or the one before it: `scroll_top` and
/// `height` say what is on screen, and `end` where the scroll ends. The turn in sight is the first
/// whose message is, else the one being read.
pub(crate) fn turn_beside(
    items: &[Item],
    (scroll_top, height, end): (f32, f32, f32),
    forward: bool,
) -> Option<f32> {
    // What ends in the space left above a turn is not in sight, or the next one would be the same.
    let top = scroll_top + ABOVE + 1.0;
    let first = items.partition_point(|item| item.top + item.height <= top);
    let shown = items.get(first);
    let current = if shown.is_some_and(|item| item.top <= scroll_top + height) {
        first
    } else {
        first.checked_sub(1)?
    };
    let beside = if !forward {
        current.checked_sub(1)?
    } else if scroll_top >= end - 1.0 {
        return None;
    } else {
        current + 1
    };
    Some((items.get(beside)?.top - ABOVE).max(0.0))
}

/// Whitespace collapsed, `None` when empty (`timelineMinimapItems.ts`).
fn preview_text(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

fn prompt_preview(prompt: &str) -> Option<String> {
    preview_text(&super::mentions::as_text(prompt))
}

/// The marker's width scale by its distance to the hovered one.
fn scale(distance: Option<usize>) -> f32 {
    match distance {
        Some(0) => 1.0,
        Some(1) => 0.667,
        Some(2) => 0.417,
        _ => 0.333,
    }
}

/// Draws the minimap in `viewport`'s left `gutter`; the scroll offset a
/// click asks for. `scroll_top` and the viewport's height say what is on
/// screen.
pub(crate) fn show(
    ui: &mut Ui,
    viewport: Rect,
    gutter: f32,
    items: &[Item],
    scroll_top: f32,
) -> Option<f32> {
    let n = items.len();
    if n < 2 {
        return None;
    }
    let strip_width = (gutter.floor() - 12.0).clamp(0.0, 40.0);
    let height = ((n - 1) as f32 * SPACING)
        .min(viewport.height() - 288.0)
        .max(SPACING);
    let top = viewport.center().y - height / 2.0;
    let left = viewport.left() + 12.0;
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let hit = Rect::from_min_max(
        Pos2::new(left, top - 6.0),
        Pos2::new(left + strip_width, top + height + 6.0),
    );
    let open_id = ui.id().with("timeline-minimap-open");
    let was_open = ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
    // While the preview shows, the strip widens to reach it (`22rem`).
    let reach = if was_open {
        Rect::from_min_max(hit.min, Pos2::new(left + 352.0, hit.max.y))
    } else {
        hit
    };
    let hovered = strip_width > 0.0 && pointer.is_some_and(|p| reach.contains(p));
    ui.data_mut(|d| d.insert_temp(open_id, hovered));
    let opacity = if gutter >= PERSISTENT_GUTTER || hovered {
        1.0
    } else {
        0.0
    };
    if opacity == 0.0 {
        return None;
    }
    let active = pointer.filter(|_| hovered).map(|p| {
        let t = ((p.y - top) / height).clamp(0.0, 1.0);
        (t * (n - 1) as f32).round() as usize
    });
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        ui.id().with("timeline-minimap"),
    ));
    // The rail.
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(left + 12.0, top), Vec2::new(1.0, height)),
        0.0,
        theme::alpha(theme::border(), 0.15),
    );
    let view_bottom = scroll_top + viewport.height();
    for (index, item) in items.iter().enumerate() {
        let y = top + index as f32 / (n - 1) as f32 * height;
        let distance = active.map(|a| a.abs_diff(index));
        let width = 24.0 * scale(distance);
        let marker = Rect::from_min_size(Pos2::new(left + 12.0, y - 1.0), Vec2::new(width, 2.0));
        let color = if distance == Some(0) {
            theme::alpha(theme::muted_foreground(), 0.75)
        } else {
            theme::alpha(theme::muted_foreground(), 0.35)
        };
        painter.rect_filled(marker, CornerRadius::same(1), color);
        let in_view = item.top < view_bottom && item.top + item.height.max(1.0) > scroll_top;
        if in_view {
            painter.rect_filled(
                marker,
                CornerRadius::same(1),
                theme::alpha(theme::foreground(), 0.9),
            );
        }
    }
    let response = ui.interact(hit, ui.id().with("timeline-minimap-strip"), Sense::click());
    let response = if active.is_some() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    // The active turn's preview, beside its marker.
    if let Some(index) = active {
        let item = &items[index];
        let user = prompt_preview(item.user).unwrap_or_else(|| "User message".into());
        let inner = 320.0 - 24.0;
        let user_galley = widgets::galley_truncated(
            ui,
            &user,
            font(14.0, Weight::Medium),
            theme::foreground(),
            20.0,
            inner,
        );
        let answer = item.assistant.and_then(preview_text).map(|text| {
            let mut job = egui::text::LayoutJob::single_section(
                text,
                widgets::format(font(14.0, Weight::Regular), theme::muted_foreground(), 20.0),
            );
            job.wrap.max_width = inner;
            job.wrap.max_rows = 3;
            job.wrap.overflow_character = Some('…');
            ui.fonts_mut(|f| f.layout_job(job))
        });
        let box_height = 12.0 + 20.0 + answer.as_ref().map_or(0.0, |g| 4.0 + g.size().y) + 12.0;
        let y = top + index as f32 / (n - 1) as f32 * height;
        let box_top = if index == 0 {
            y
        } else if index == n - 1 {
            y - box_height
        } else {
            y - box_height / 2.0
        };
        let rect = Rect::from_min_size(
            Pos2::new(left + 32.0, box_top),
            Vec2::new(320.0, box_height),
        );
        painter.add(
            egui::epaint::Shadow {
                offset: [0, 10],
                blur: 25,
                spread: 0,
                color: Color32::from_black_alpha(60),
            }
            .as_shape(rect, CornerRadius::same(12)),
        );
        painter.rect(
            rect,
            CornerRadius::same(12),
            widgets::menu_surface(),
            Stroke::new(1.0, widgets::menu_outline()),
            StrokeKind::Inside,
        );
        painter.galley(
            rect.min + Vec2::new(12.0, 12.0),
            user_galley,
            theme::foreground(),
        );
        if let Some(answer) = answer {
            painter.galley(
                rect.min + Vec2::new(12.0, 12.0 + 20.0 + 4.0),
                answer,
                theme::muted_foreground(),
            );
        }
    }
    // A click scrolls its turn to 24px under the top.
    if response.clicked()
        && let Some(index) = active
    {
        return Some((items[index].top - ABOVE).max(0.0));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_collapse_whitespace_and_markers_narrow_with_distance() {
        assert_eq!(
            preview_text("  Fix\n the   build "),
            Some("Fix the build".into())
        );
        assert_eq!(preview_text(" \n "), None);
        let link = crate::ui::command_menu::file_link("a/my_file.rs");
        assert_eq!(
            prompt_preview(&format!("fix {link}\nnow")).as_deref(),
            Some("fix my_file.rs now")
        );
        assert_eq!(scale(Some(0)), 1.0);
        assert_eq!(scale(Some(3)), 0.333);
        assert_eq!(scale(None), 0.333);
    }

    /// Four turns, 400 high each, their message 60: the first starts at 24.
    #[test]
    fn a_step_goes_to_the_turn_beside_the_one_in_sight() {
        let items: Vec<Item> = (0..4)
            .map(|turn| Item {
                top: 24.0 + 400.0 * turn as f32,
                height: 60.0,
                user: "",
                assistant: None,
            })
            .collect();
        let go = |from: f32, forward| turn_beside(&items, (from, 300.0, 1400.0), forward);
        assert_eq!(go(0.0, true), Some(400.0));
        assert_eq!(go(0.0, false), None, "the first has none before it");
        // Gone to, it is the one in sight: the next step does not stay on it.
        assert_eq!(go(400.0, true), Some(800.0));
        assert_eq!(go(400.0, false), Some(0.0));
        // In the middle of an answer, no message in sight: the turn is the one being read.
        assert_eq!(go(500.0, true), Some(800.0));
        assert_eq!(go(500.0, false), Some(0.0));
        assert_eq!(go(1200.0, true), None, "the last has none after it");
        assert_eq!(go(1200.0, false), Some(800.0));
        // At the end of the scroll nothing lies further, even with a turn left.
        assert_eq!(turn_beside(&items, (500.0, 300.0, 500.0), true), None);
        assert_eq!(turn_beside(&[], (0.0, 300.0, 0.0), true), None);
        assert_eq!(turn_beside(&[], (0.0, 300.0, 0.0), false), None);
    }
}
