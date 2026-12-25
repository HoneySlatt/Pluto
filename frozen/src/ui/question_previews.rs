//! What each choice of a question would give, in Markdown under its row
//! (`ComposerPendingUserInputPanel.tsx`). The text is an agent's, shown before the user answered
//! anything: it does nothing by itself (`markdown::strangers`), and lays out only what is in view.
use std::collections::HashMap;

use eframe::egui::{self, Id, Pos2, Rect, Ui, Vec2};
use pluto_core::forge::Body;

use crate::app::App;
use crate::requests::Question;
use crate::theme;
use crate::ui::markdown::Markdown;

/// Under a preview, before the next choice.
const GAP: f32 = 8.0;

#[derive(Clone)]
struct Shown {
    text: String,
    /// `None` when nothing of it would show.
    body: Option<Body>,
    /// What it was last drawn with; nothing before that.
    height: f32,
    /// The pass that last drew it.
    drawn: u64,
}

/// The previews on screen, by their choice.
#[derive(Clone, Default)]
struct Previews(HashMap<Id, Shown>);

fn previews<T>(ctx: &egui::Context, with: impl FnOnce(&mut Previews) -> T) -> T {
    ctx.data_mut(|data| with(data.get_temp_mut_or_default(Id::NULL)))
}

/// The choice at `index` of a `question` of the request `request_id`.
pub(crate) fn choice(request_id: &str, question: &Question, index: usize) -> Id {
    Id::new(("question-preview", request_id, &question.id, index))
}

/// Called as each frame ends: the previews that it did not draw go, with their question or its page.
pub(crate) fn end_frame(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    previews(ctx, |Previews(shown)| {
        shown.retain(|_, shown| shown.drawn == pass);
    });
}

/// How many previews are held.
#[cfg(test)]
pub(crate) fn held(ctx: &egui::Context) -> usize {
    previews(ctx, |shown| shown.0.len())
}

/// The room that the preview of a `choice` takes under its row, as far as it is known: a preview
/// that was never drawn takes none, and has the frame drawn again once it was.
pub(crate) fn height(ui: &Ui, choice: Id) -> f32 {
    previews(ui.ctx(), |shown| {
        shown.0.get(&choice).map_or(0.0, |shown| shown.height)
    })
}

impl App {
    /// Draws the preview `text` of a `choice` at `at`, and returns the room it takes.
    pub(crate) fn option_preview(
        &mut self,
        ui: &mut Ui,
        choice: Id,
        text: &str,
        at: Pos2,
        width: f32,
    ) -> f32 {
        let ctx = ui.ctx().clone();
        let pass = ctx.cumulative_pass_nr();
        let (body, known) = previews(&ctx, |Previews(shown)| {
            if shown.get(&choice).is_none_or(|shown| shown.text != text) {
                let new = Shown {
                    text: text.to_owned(),
                    body: Body::read(text),
                    height: 0.0,
                    drawn: pass,
                };
                shown.insert(choice, new);
            }
            let shown = shown.get_mut(&choice).expect("inserted above");
            shown.drawn = pass;
            (shown.body.clone(), shown.height)
        });
        let Some(body) = body else {
            return 0.0;
        };
        let room = Rect::from_min_size(at, Vec2::new(width, f32::INFINITY));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(room));
        let word_wrap = self.client_setting("wordWrap") != false;
        let mut markdown = Markdown::new(&mut self.highlighter, choice);
        markdown.line_breaks = true;
        markdown.word_wrap = word_wrap;
        markdown.text_color = Some(theme::alpha(theme::foreground(), 0.7));
        // A stranger's text: without a forge that holds them, all its images wait for a click.
        markdown.show_body(&mut child, &body, width);
        let height = child.cursor().top() - at.y + GAP;
        let link = markdown.strangers.take().and_then(|text| text.opened_link);
        let (image, menu) = (markdown.opened_media.take(), markdown.media_menu.take());
        if (height - known).abs() > 0.5 {
            previews(&ctx, |Previews(shown)| {
                if let Some(shown) = shown.get_mut(&choice) {
                    shown.height = height;
                }
            });
            // The banner was sized without it.
            ctx.request_discard("a preview's height is known");
            ctx.request_repaint();
        }
        if let Some(address) = link {
            self.browse(&address);
        }
        self.markdown_media(Vec::new(), image, menu);
        height
    }
}
