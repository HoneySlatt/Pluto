//! An approval's text with the characters that would not show named
//! (`pluto_core::undrawn`), laid out.

use std::sync::Arc;

use eframe::egui::{Color32, FontId, Galley, TextFormat, Ui, text::LayoutJob};
use pluto_core::undrawn::parts;

use crate::theme;
use crate::ui::widgets;

/// `widgets::galley`, with the characters that would not show named, on the
/// warning's colours.
pub(crate) fn galley(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    line_height: f32,
    wrap_width: f32,
) -> Arc<Galley> {
    let plain = widgets::format(font, color, line_height);
    let named = TextFormat {
        color: theme::warning_foreground(),
        background: theme::alpha(theme::warning(), 0.16),
        ..plain.clone()
    };
    let mut job = LayoutJob::default();
    for (part, is_name) in parts(text) {
        let format = if is_name { &named } else { &plain };
        job.append(&part, 0.0, format.clone());
    }
    job.wrap.max_width = wrap_width;
    widgets::center_rows(ui.fonts_mut(|f| f.layout_job(job)))
}
