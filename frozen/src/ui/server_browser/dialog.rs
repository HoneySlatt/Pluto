//! What a page of the server's browser asks in a dialog of its own (`alert`, `confirm`, `prompt`),
//! and a site's sign-in, over the page (`ServerBrowserSurface.tsx`, "Browser dialog").

use eframe::egui::{self, CornerRadius, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::secret_field::forget_typing;
use crate::ui::settings::text_input;
use crate::ui::{request_wait, widgets};

const WIDTH: f32 = 400.0;
const PADDING: f32 = 16.0;
const FIELD: f32 = 32.0;
const BUTTON: f32 = 28.0;
/// The lines of a page's words seen.
const ROWS: usize = 8;

/// What the owner writes in the dialog that is open.
#[derive(Default)]
pub(crate) struct OpenDialog {
    id: String,
    text: String,
    password: Zeroizing<String>,
}

/// Which dialog it is: a page may open another as soon as one is answered.
fn id_of(dialog: &Value) -> String {
    let id = dialog["dialogId"]
        .as_str()
        .or(dialog["authChallengeId"].as_str());
    id.map_or_else(|| dialog.to_string(), str::to_owned)
}

/// What is sent back.
fn answer(dialog: &Value, written: &OpenDialog, accept: bool) -> Value {
    let mut answer = json!({"type": "dialog", "accept": accept});
    if let Some(challenge) = dialog["authChallengeId"].as_str() {
        answer["authChallengeId"] = json!(challenge);
    }
    match dialog["type"].as_str() {
        Some("prompt") if accept => answer["promptText"] = json!(written.text),
        Some("auth") if accept => {
            answer["username"] = json!(written.text);
            answer["password"] = json!(*written.password);
        }
        _ => {}
    }
    answer
}

impl App {
    /// The dialog that the page of the tab `tab`, drawn in `page`, waits for.
    pub(super) fn page_dialog(&mut self, ui: &mut Ui, page: Rect, tab: u64) {
        let Some(dialog) = self.server_browser.dialog(tab) else {
            return;
        };
        let mine = self.server_browser.controlling(tab);
        let id = id_of(&dialog);
        let mut written = std::mem::take(&mut self.preview.dialog);
        let fresh = written.id != id;
        if fresh {
            written = OpenDialog {
                id,
                text: dialog["defaultValue"].as_str().unwrap_or_default().into(),
                ..Default::default()
            };
        }
        let place = ("page-dialog", tab);
        let ready = request_wait::takes_presses(ui.ctx(), place, &written.id);
        let fields: &[(&str, bool)] = match dialog["type"].as_str() {
            _ if !mine => &[],
            Some("prompt") => &[("Response", false)],
            Some("auth") => &[("Username", false), ("Password", true)],
            _ => &[],
        };

        let screen = ui.ctx().content_rect().shrink(8.0);
        let width = WIDTH.min(page.width() - 16.0).max(200.0);
        let wide = width - 2.0 * PADDING;
        let mut job = egui::text::LayoutJob::single_section(
            dialog["message"].as_str().unwrap_or_default().to_owned(),
            widgets::format(font(14.0, Weight::Regular), theme::foreground(), 20.0),
        );
        job.wrap.max_width = wide;
        job.wrap.max_rows = ROWS;
        job.wrap.break_anywhere = true;
        job.wrap.overflow_character = Some('…');
        let words = ui.fonts_mut(|f| f.layout_job(job));
        let height = PADDING
            + words.size().y
            + fields.len() as f32 * (FIELD + 8.0)
            + 12.0
            + BUTTON
            + PADDING;
        let size = Vec2::new(width, height);
        let at = Pos2::new(page.center().x - width / 2.0, page.top() + 8.0);
        let inside = (screen.max - size).max(screen.min);
        let rect = Rect::from_min_size(at.clamp(screen.min, inside).round(), size);

        let mut accept = None;
        egui::Area::new(Id::new(("page-dialog", tab)))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.allocate_rect(rect, Sense::click());
                let (corners, border) = (CornerRadius::same(12), Stroke::new(1.0, theme::border()));
                let inside = StrokeKind::Inside;
                ui.painter()
                    .rect(rect, corners, theme::popover(), border, inside);
                let left = rect.left() + PADDING;
                let mut y = rect.top() + PADDING;
                let said = words.size().y;
                ui.painter()
                    .galley(Pos2::new(left, y), words, theme::foreground());
                y += said + 8.0;
                for (index, (name, secret)) in fields.iter().enumerate() {
                    let field = Id::new(("page-dialog-field", tab, index));
                    let line = Rect::from_min_size(Pos2::new(left, y), Vec2::new(wide, FIELD));
                    let text: &mut String = if *secret {
                        &mut written.password
                    } else {
                        &mut written.text
                    };
                    let response = text_input(ui, line, text, (name, name), |edit| {
                        edit.id(field).password(*secret)
                    });
                    if *secret {
                        forget_typing(ui.ctx(), field);
                    }
                    if fresh && index == 0 {
                        response.request_focus();
                    }
                    if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        if ready {
                            accept = Some(true);
                        } else {
                            // What is typed next still goes there.
                            response.request_focus();
                        }
                    }
                    y += FIELD + 8.0;
                }
                y = rect.bottom() - PADDING - BUTTON;
                if !mine {
                    let line = Rect::from_min_size(Pos2::new(left, y), Vec2::new(wide, BUTTON));
                    let words = "Take control to respond.";
                    let small = font(12.0, Weight::Regular);
                    widgets::text_in(ui, line, words, small, theme::muted_foreground());
                    return;
                }
                let button = |right: f32, width: f32| {
                    Rect::from_min_size(Pos2::new(right - width, y), Vec2::new(width, BUTTON))
                };
                let yes = button(rect.right() - PADDING, 72.0);
                let no = widgets::outline_button_width(ui, false, "Dismiss");
                let no = button(yes.left() - 8.0, no);
                let id = ("page-dialog-accept", tab);
                if request_wait::button(ui, ready, |ui| {
                    widgets::primary_button(ui, yes, id, "Accept", true)
                }) {
                    accept = Some(true);
                }
                let (id, corners) = (("page-dialog-dismiss", tab), CornerRadius::same(8));
                if request_wait::button(ui, ready, |ui| {
                    widgets::outline_button(ui, no, id, None, "Dismiss", corners)
                }) {
                    accept = Some(false);
                }
            });
        if let Some(accept) = accept {
            let answer = answer(&dialog, &written, accept);
            self.server_browser.answer_dialog(tab, answer);
            // What was written goes with it, a password above all.
            written = OpenDialog {
                id: written.id,
                ..Default::default()
            };
        }
        self.preview.dialog = written;
    }
}

#[cfg(test)]
mod tests {
    use super::super::asks::testing::{hear, on_a_page, told};
    use super::*;
    use crate::ui::settings_parts::testing::Client;

    fn asking(dialog: Value) -> Value {
        json!({"type": "control", "canOperate": true, "controller": "you", "generation": 1,
            "dialog": dialog})
    }

    #[test]
    fn a_question_gets_the_words_written() {
        let (mut client, id, sent) = on_a_page();
        let dialog = json!({"type": "prompt", "dialogId": "p", "message": "Who are you?",
            "defaultValue": "nobody"});
        hear(&mut client, id, &asking(dialog));
        assert!(client.shows("Who are you?"));
        client.read();
        client.type_text(" at all");
        client.press(Key::Enter);
        let answer = json!({"type": "dialog", "accept": true, "promptText": "nobody at all"});
        assert_eq!(told(&sent, "dialog"), [answer]);
        assert_eq!(client.app().preview.dialog.text, "");
    }

    /// A page opens another dialog as soon as one is answered, in the same place.
    #[test]
    fn the_next_dialog_of_a_page_is_not_answered_unread() {
        type Press = fn(&mut Client);
        let presses: [(&str, Press); 3] = [
            ("Accept", |client| _ = client.click("Accept")),
            ("Dismiss", |client| _ = client.click("Dismiss")),
            ("Enter", |client| client.press(Key::Enter)),
        ];
        for (about, press) in presses {
            let (mut client, id, sent) = on_a_page();
            for name in ["first", "second"] {
                let dialog = json!({"type": "prompt", "dialogId": name, "message": name,
                    "defaultValue": "yes"});
                hear(&mut client, id, &asking(dialog));
                assert!(client.shows(name));
                press(&mut client);
                assert_eq!(told(&sent, "dialog"), [] as [Value; 0], "{about}, {name}");
                client.read();
                assert_eq!(told(&sent, "dialog"), [] as [Value; 0], "{about}, {name}");
                press(&mut client);
                assert_eq!(told(&sent, "dialog").len(), 1, "{about}, {name}");
            }
        }
    }

    #[test]
    fn a_site_is_signed_in_to_or_not() {
        let (mut client, id, sent) = on_a_page();
        let dialog = json!({"type": "auth", "dialogId": "d", "authChallengeId": "c",
            "message": "http://localhost asks you to sign in.", "defaultValue": ""});
        hear(&mut client, id, &asking(dialog.clone()));
        client.read();
        client.type_text("ada");
        client.press(Key::Tab);
        client.type_text("secret");
        client.click("Accept");
        let answer = json!({"type": "dialog", "accept": true, "authChallengeId": "c",
            "username": "ada", "password": "secret"});
        assert_eq!(told(&sent, "dialog"), [answer]);
        assert!(client.app().preview.dialog.password.is_empty());

        // The password was wrong: the site asks again, by another challenge.
        let mut again = dialog;
        (again["dialogId"], again["authChallengeId"]) = (json!("e"), json!("f"));
        hear(&mut client, id, &asking(again));
        client.read();
        client.click("Dismiss");
        let answer = json!({"type": "dialog", "accept": false, "authChallengeId": "f"});
        assert_eq!(told(&sent, "dialog"), [answer]);
    }
}
