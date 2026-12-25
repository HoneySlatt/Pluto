//! An approval's text with the characters that would not show named
//! (`pluto_core::undrawn`), laid out.

use std::borrow::Cow;
use std::sync::Arc;

use eframe::egui::{Color32, FontId, Galley, TextFormat, Ui, text::LayoutJob};
use pluto_core::undrawn::{command_parts, parts};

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
    laid(ui, parts(text), font, color, line_height, wrap_width)
}

/// The same for a command, whose empty lines in a row are named too.
pub(crate) fn command_galley(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    line_height: f32,
    wrap_width: f32,
) -> Arc<Galley> {
    laid(
        ui,
        command_parts(text),
        font,
        color,
        line_height,
        wrap_width,
    )
}

fn laid(
    ui: &Ui,
    parts: Vec<(Cow<str>, bool)>,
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
    for (part, is_name) in parts {
        let format = if is_name { &named } else { &plain };
        job.append(&part, 0.0, format.clone());
    }
    job.wrap.max_width = wrap_width;
    widgets::center_rows(ui.fonts_mut(|f| f.layout_job(job)))
}
