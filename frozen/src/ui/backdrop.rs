//! Pluto's backdrop and action fills: the pixel stars around a draft's hero,
//! the primary action buttons (send, Implement, Refine) and the composer
//! toggles that are on. The Carbonfox look is flat: no glow, no gradient
//! (docs/adr/0084-carbonfox-and-the-amber-logo-in-the-frozen-apps.md).
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Ui, Vec2};

use crate::theme;

/// The draft's pixel stars: 64 two- or three-pixel squares from a fixed seed
/// across `body`, none in the ellipse around the hero at `hero`.
pub fn paint_sky(painter: &egui::Painter, body: Rect, hero: Pos2) {
    let color = theme::foreground();
    let mut seed = 11u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut drawn = 0;
    while drawn < 64 {
        let p = Pos2::new(
            body.left() + next() * body.width(),
            body.top() + next() * body.height(),
        );
        let opacity = 0.12 + next() * 0.3;
        let size = if next() < 0.12 { 3.0 } else { 2.0 };
        let d = Vec2::new(
            (p.x - hero.x) / (body.width() * 0.3),
            (p.y - hero.y) / (body.height() * 0.3),
        );
        if d.length_sq() < 1.0 {
            continue;
        }
        drawn += 1;
        painter.rect_filled(
            Rect::from_min_size(p.round(), Vec2::splat(size)),
            0.0,
            theme::alpha(color, opacity),
        );
    }
}

/// Fills a primary action button (`message-action`) with the accent,
/// lighter when `hovered`; returns the color for its label or icon.
pub fn fill_action(
    ui: &Ui,
    rect: Rect,
    corners: CornerRadius,
    hovered: bool,
    opacity: f32,
) -> Color32 {
    let fill = if hovered {
        theme::primary_hover()
    } else {
        theme::primary()
    };
    ui.painter()
        .rect_filled(rect, corners, theme::alpha(fill, opacity));
    theme::alpha(theme::primary_foreground(), opacity)
}

/// A composer toggle that is on (Research, Image): tinted with the accent and
/// outlined in it, so it reads apart from a hovered toggle.
pub fn paint_toggle_on(ui: &Ui, rect: Rect, hovered: bool) {
    let fill = theme::alpha(theme::primary(), if hovered { 0.2 } else { 0.14 });
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(8),
        egui::Stroke::new(1.0, theme::alpha(theme::primary(), 0.45)),
        egui::StrokeKind::Inside,
    );
}
