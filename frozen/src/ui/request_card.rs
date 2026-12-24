//! What an agent's request is drawn with (`ui/secret_request.rs`,
//! `ui/agent_requests.rs`, the approval banner of `ui/requests_panel.rs`):
//! its wrapped texts are placed first, which gives the height, then drawn.

use std::sync::Arc;

use eframe::egui::{
    Color32, CornerRadius, FontId, Galley, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme;
use crate::ui::{undrawn, widgets};

const CARD_PADDING: f32 = 16.0;
/// A field's label past this width is cut, so that its value keeps the room.
const MAX_LABEL: f32 = 160.0;

/// Texts under one another, laid out from the top left corner.
pub(crate) struct Stack {
    texts: Vec<(Vec2, Arc<Galley>)>,
    /// The room for the texts; less while something sits right of them.
    pub width: f32,
    /// Where the next text goes: the height so far.
    pub y: f32,
    /// Characters that would not show are named (`ui/undrawn.rs`).
    exact: bool,
}

impl Stack {
    fn new(width: f32) -> Self {
        Self {
            texts: Vec::new(),
            width,
            y: 0.0,
            exact: false,
        }
    }

    /// Texts to approve: nothing in them goes unseen.
    pub fn exact(width: f32) -> Self {
        Self {
            exact: true,
            ..Self::new(width)
        }
    }

    /// The content of a card `width` wide (`show_card`).
    pub fn in_card(width: f32) -> Self {
        Self::new(width - 2.0 * CARD_PADDING)
    }

    /// Places `text`, wrapped, at `x`; returns its height and leaves `y`.
    pub fn place(&mut self, ui: &Ui, x: f32, text: &str, font: FontId, color: Color32) -> f32 {
        let line = widgets::line_height_for(font.size);
        let layout = if self.exact {
            undrawn::galley
        } else {
            widgets::galley
        };
        let galley = layout(ui, text, font, color, line, self.width - x);
        let height = galley.size().y;
        self.place_galley(x, galley);
        height
    }

    fn place_galley(&mut self, x: f32, galley: Arc<Galley>) {
        self.texts.push((Vec2::new(x, self.y), galley));
    }

    /// Adds `text`, wrapped, on lines of its own.
    pub fn line(&mut self, ui: &Ui, text: &str, font: FontId, color: Color32) {
        self.y += self.place(ui, 0.0, text, font, color);
    }

    /// Adds labelled values (label, text, the text's font): the labels in a
    /// column as wide as the widest, each value wrapped beside its own.
    pub fn fields(&mut self, ui: &Ui, label_font: &FontId, rows: &[(&str, &str, FontId)]) {
        let line = widgets::line_height_for(label_font.size);
        let labels: Vec<_> = rows
            .iter()
            .map(|(label, ..)| {
                let color = theme::muted_foreground();
                widgets::galley_truncated(ui, label, label_font.clone(), color, line, MAX_LABEL)
            })
            .collect();
        let widest = labels.iter().map(|label| label.size().x);
        let values_x = widest.fold(0.0, f32::max) + 12.0;
        for ((_, text, font), label) in rows.iter().zip(labels) {
            self.place_galley(0.0, label);
            let color = theme::foreground();
            self.y += self.place(ui, values_x, text, font.clone(), color) + 4.0;
        }
    }

    pub fn paint(self, ui: &Ui, origin: Pos2) {
        for (offset, galley) in self.texts {
            ui.painter()
                .galley(origin + offset, galley, theme::foreground());
        }
    }

    /// Draws the texts on a card of their own and returns the content's rect.
    pub fn show_card(self, ui: &mut Ui) -> Rect {
        let content = Vec2::new(self.width, self.y);
        let size = content + Vec2::splat(2.0 * CARD_PADDING);
        let (card, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter().rect(
            card,
            CornerRadius::same(14),
            theme::card(),
            Stroke::new(1.0, theme::alpha(theme::border(), 0.6)),
            StrokeKind::Inside,
        );
        let origin = card.min + Vec2::splat(CARD_PADDING);
        self.paint(ui, origin);
        Rect::from_min_size(origin, content)
    }
}
