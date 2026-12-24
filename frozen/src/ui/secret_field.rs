//! What is typed in the settings' secret fields (`Control::Secret`): kept while it is typed, and no
//! longer. It goes as it is sent, and with its field: another page, another instance, a connection
//! that drops, another server.
use std::collections::BTreeMap;

use eframe::egui::{self, text_edit::TextEditState};
use zeroize::Zeroizing;

/// What the server sends in place of a secret it keeps (`SECRET_REDACTED`).
pub(crate) const REDACTED: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

/// By the id of the settings row.
#[derive(Default)]
pub(crate) struct SecretFields(BTreeMap<String, Typed>);

#[derive(Default)]
struct Typed {
    text: Zeroizing<String>,
    /// The field was drawn since the last `settle`.
    drawn: bool,
}

impl SecretFields {
    /// What is typed in the field of `row`, which is being drawn.
    pub(crate) fn draw(&mut self, row: &str) -> &mut String {
        let typed = self.0.entry(row.to_owned()).or_default();
        typed.drawn = true;
        &mut typed.text
    }

    /// Hands over what is typed in the field of `row`, and forgets it.
    pub(crate) fn take(&mut self, row: &str, ctx: &egui::Context) -> Zeroizing<String> {
        forget_undo(ctx, field_id(row));
        self.0.remove(row).unwrap_or_default().text
    }

    /// Forgets the fields that are no longer drawn, or all of them when `connected` is false:
    /// after the rest of the frame.
    pub(crate) fn settle(&mut self, ctx: &egui::Context, connected: bool) {
        self.0.retain(|row, typed| {
            let kept = std::mem::take(&mut typed.drawn) && connected;
            if !kept {
                forget_undo(ctx, field_id(row));
            }
            kept
        });
    }

    #[cfg(test)]
    pub(crate) fn holds(&self, text: &str) -> bool {
        self.0.values().any(|typed| typed.text.contains(text))
    }
}

/// The field of the settings row `row`.
pub(crate) fn field_id(row: &str) -> egui::Id {
    egui::Id::new(("settings-secret", row))
}

/// Keeps from the text fields `ids`, about to be drawn, the text just pasted that `takes` keeps
/// for itself: a field shows what it receives in the frame that receives it.
pub(crate) fn take_pasted(ui: &egui::Ui, ids: &[&str], mut takes: impl FnMut(&str) -> bool) {
    let focused = ui.memory(|memory| memory.focused());
    if !ids.iter().any(|id| focused == Some(egui::Id::new(*id))) {
        return;
    }
    ui.input_mut(|input| {
        let pasted = |event: &egui::Event| matches!(event, egui::Event::Paste(text) if takes(text));
        if let Some(at) = input.events.iter().position(pasted) {
            input.events.remove(at);
        }
    });
}

/// Drops what egui keeps of the text field `id`: the texts it can undo to.
pub(crate) fn forget_undo(ctx: &egui::Context, id: egui::Id) {
    ctx.data_mut(|data| data.remove::<TextEditState>(id));
}

/// Empties the undo history of the text field `id`, where egui keeps in plain text what was
/// typed, masked or not. To call after each draw of a field that holds a secret.
pub(crate) fn forget_typing(ctx: &egui::Context, id: egui::Id) {
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        state.clear_undoer();
        state.store(ctx, id);
    }
}
