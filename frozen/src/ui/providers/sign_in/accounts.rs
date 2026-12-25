//! The ChatGPT accounts that the server keeps for a Codex of its own (`CodexSetupSection.tsx`,
//! `ChatGptAccountPicker.tsx`): the one that is connected, the choice of another, and the removal of
//! one that never connected; then the name of a new instance for another account
//! (`AddCodexAccountDialog.tsx`).
//!
//! The server holds what each account gives it; what comes here is its name, and the method that
//! signs in with it.
use eframe::egui::{self, Id, Key, Pos2, Rect, Ui, Vec2};
use pluto_core::provider_setup::{ChatGptAccount, LAST_CHATGPT_ACCOUNT, OTHER_CHATGPT_ACCOUNT};
use serde_json::{Value, json};

use super::{Account, Act, BUTTON, Button, Followed, GAP, button_width, paragraph};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::dialog_parts::{Row, radio_rows};
use crate::ui::providers::add_instance::{
    Kind, Next, dialog_button_enabled, place, text_input, window,
};
use crate::ui::providers::setup::keeps_accounts;
use crate::ui::settings::{Flow, TEXT_MAX};
use crate::ui::widgets;

pub(in crate::ui::providers) const TITLE: &str = "ChatGPT account";
const CONTINUE: &str = "Continue with ChatGPT";
const GONE: &str = "The account chosen is no longer there. Choose again.";
const NAME: &str = "add-chatgpt-account-name";

/// The list of accounts, to choose the next one to connect.
#[derive(Default)]
pub(super) struct Picker {
    open: bool,
    /// The keyboard went to it since it opened.
    reached: bool,
    /// The method of the account chosen, empty until one is.
    chosen: String,
}

impl Picker {
    /// The place in `accounts` of what is chosen, their number for another account; none when it
    /// has gone since, for which no other is taken.
    fn at(&self, accounts: &[ChatGptAccount]) -> Option<usize> {
        match self.chosen.as_str() {
            "" => Some(0),
            OTHER_CHATGPT_ACCOUNT => Some(accounts.len()),
            chosen => accounts.iter().position(|a| a.method == chosen),
        }
    }

    /// The account chosen was removed here: the choice begins again.
    pub(super) fn forget_choice(&mut self) {
        self.chosen.clear();
    }
}

impl Account {
    /// The row of the accounts that the server keeps for `live`.
    pub(super) fn of_chatgpt(followed: Option<&Followed>, live: &Value) -> Self {
        let mut account = Self::of(followed, live, "");
        account.title = TITLE;
        let none = Value::Null;
        let state = followed.map_or(&none, |f| &f.state);
        let phase = state["phase"].as_str();
        if account.active {
            let methods = state["methods"].as_array().into_iter().flatten();
            let mut asked = methods.filter(|m| followed.is_some_and(|f| m["id"] == f.method));
            let email = asked.next().and_then(|m| m["accountEmail"].as_str());
            if let Some(email) = email.filter(|_| phase == Some("waiting")) {
                account.text = format!("Continue as {email} on OpenAI.");
            }
            return account;
        }

        let signed_in = live["auth"]["status"] == "authenticated";
        let installed = live["installed"] != false;
        // The server says that it signed in before it looks at Codex again.
        let finishing = phase == Some("succeeded") && !signed_in && !account.ready;
        account.email = account.email.filter(|_| signed_in);
        account.text = match &account.email {
            _ if finishing => "Finishing sign-in\u{2026}",
            Some(_) => "Signed in as",
            None if signed_in => "Signed in with ChatGPT.",
            None if !installed => "Use your ChatGPT subscription, once Codex is installed.",
            None => "Use your ChatGPT subscription.",
        }
        .to_owned();
        let message = state["message"].as_str();
        let local =
            message.filter(|m| phase == Some("idle") && m.starts_with("Signed out locally."));
        account.status = account.status.or(local.map(str::to_owned));

        let known = account.ready && phase.is_some();
        let runs = known && installed && live["enabled"] != false;
        account
            .buttons
            .retain(|button| matches!(button.act, Act::Follow));
        let mut offer = |act, label, kind, enabled| {
            account.buttons.push(Button {
                act,
                label,
                kind,
                enabled,
            });
        };
        if followed.is_some_and(|f| f.picker.open) {
            return account;
        }
        let other = || Act::Connect(OTHER_CHATGPT_ACCOUNT.into());
        if signed_in {
            offer(Act::Choose(true), "Change account", Kind::Outline, runs);
            if live["auth"]["canLogout"] != false {
                offer(Act::SignOut, "Disconnect", Kind::GhostMuted, known);
            }
        } else if ChatGptAccount::list(&state["methods"]).is_empty() {
            let last = Act::Connect(LAST_CHATGPT_ACCOUNT.into());
            offer(last, CONTINUE, Kind::Outline, runs);
        } else {
            offer(Act::Choose(true), "Reconnect account", Kind::Outline, runs);
            offer(other(), "Use a different account", Kind::GhostMuted, runs);
        }
        account
    }
}

impl App {
    /// The accounts to choose from, under the row, from the top of `place`.
    pub(super) fn account_list(
        &mut self,
        ui: &mut Ui,
        live: &Value,
        account: &Account,
        place: Rect,
    ) -> (f32, Option<Act>) {
        let followed = self.provider_sign_in.followed.as_mut();
        let Some(followed) = followed.filter(|f| f.picker.open && !account.active) else {
            return (place.top(), None);
        };
        let accounts = ChatGptAccount::list(&followed.state["methods"]);
        let picker = &mut followed.picker;
        let chosen = picker.at(&accounts);
        let ready = account.ready && live["installed"] != false && live["enabled"] != false;
        let names = accounts.iter().map(|account| account.name.as_str());
        let rows: Vec<Row> = names
            .chain(["Use a different account"])
            .enumerate()
            .map(|(index, title)| Row {
                icon: None,
                title,
                about: "",
                warning: None,
                on: Some(index) == chosen,
                enabled: ready,
            })
            .collect();
        let words = match chosen {
            Some(_) => "On OpenAI, sign in with the account you choose here.",
            None => GONE,
        };
        let width = place.width().min(TEXT_MAX);
        let muted = theme::muted_foreground();
        let top = place.top() + paragraph(ui, words, muted, place.min, width) + 8.0;
        let list = Rect::from_min_max(
            Pos2::new(place.left(), top),
            Pos2::new(place.left() + width, place.bottom()),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let drawn = radio_rows(&mut child, "ChatGPT account to connect", &rows);
        // The button that opened the list is gone.
        if !std::mem::replace(&mut picker.reached, true)
            && let Some(first) = drawn.first
        {
            ui.memory_mut(|m| m.request_focus(first));
        }
        let method = |index: usize| {
            let known = accounts.get(index).map(|account| account.method.clone());
            known.unwrap_or_else(|| OTHER_CHATGPT_ACCOUNT.to_owned())
        };
        if let Some(index) = drawn.chosen {
            picker.chosen = method(index);
        }

        let mut act = None;
        let buttons = Pos2::new(place.left(), child.cursor().top() + 12.0);
        let mut flow = Flow::new(buttons, place.right(), BUTTON + GAP);
        ui.push_id("chatgpt-accounts", |ui| {
            let mut button = |label: &str, kind, enabled, pressed: Act| {
                let size = Vec2::new(button_width(ui, label), BUTTON);
                let rect = Rect::from_min_size(flow.place(size.x, GAP), size);
                if dialog_button_enabled(ui, rect, label, None, kind, enabled) {
                    act = Some(pressed);
                }
            };
            let connect = Act::Connect(chosen.map(method).unwrap_or_default());
            button(CONTINUE, Kind::Outline, ready && chosen.is_some(), connect);
            // An older server keeps them all, and says of none that it may go.
            let removable = chosen.and_then(|chosen| accounts.get(chosen));
            if let Some(chosen) = removable.filter(|chosen| chosen.can_remove) {
                let remove = Act::RemoveAccount(chosen.method.clone());
                button("Remove connection", Kind::GhostMuted, account.ready, remove);
            }
            button("Cancel", Kind::GhostMuted, true, Act::Choose(false));
        });
        (flow.top() + BUTTON + 8.0, act)
    }

    /// Opens the list of accounts, or closes it.
    pub(super) fn choose_account(&mut self, open: bool) {
        if let Some(followed) = self.provider_sign_in.followed.as_mut() {
            followed.failure = None;
            followed.picker = Picker {
                open,
                ..Picker::default()
            };
        }
    }

    /// Begins the sign-in by `method`, one of an account or of none yet.
    pub(super) fn connect_account(&mut self, method: String) {
        self.choose_account(false);
        if let Some(followed) = self.provider_sign_in.followed.as_mut() {
            followed.method = method;
        }
        self.start_provider_sign_in();
    }

    /// The server heard that an account of `instance` is connected, and does not look at Codex by
    /// itself: `late` when it was so before this page followed it.
    pub(super) fn account_connected(&mut self, late: bool) {
        let Some(followed) = self.provider_sign_in.followed.as_ref() else {
            return;
        };
        let known = followed.standing[3] == "authenticated";
        if followed.state["phase"] != "succeeded" || (late && known) {
            return;
        }
        let mut rows = self.provider_rows().into_iter();
        if !rows.any(|row| row.id == followed.instance && keeps_accounts(&row)) {
            return;
        }
        if let Some(followed) = self.provider_sign_in.followed.as_mut() {
            // What brought the sign-in to its end may be answered after it.
            followed.pending = None;
        }
        let then = super::Then::Nothing;
        self.ask_provider_sign_in("server.refreshProviders", None, json!({}), then);
    }

    /// "Add ChatGPT account" over `screen`: `name` is the new instance's.
    pub(in crate::ui::providers) fn new_account_dialog(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        name: &mut String,
    ) -> Next {
        let mut next = Next::Stay;
        let mut add = false;
        let place = place(screen, 97.0 + 24.0 + 32.0 + 8.0 + 36.0 + 65.0);
        let about = "Each account has its own Codex instance and sign-in.";
        let closed = window(ui, screen, place, "Add ChatGPT account", about, |ui| {
            let inner = place.shrink2(Vec2::new(25.0, 0.0));
            let mut at = Pos2::new(inner.left(), place.top() + 97.0);
            let label = font(12.0, Weight::Medium);
            widgets::text(ui, at, "Account name", label, theme::foreground(), 16.0);
            at.y += 24.0;
            let field = Rect::from_min_size(at, Vec2::new(inner.width(), 32.0));
            if ui.memory(|m| m.focused().is_none()) {
                ui.memory_mut(|m| m.request_focus(Id::new(NAME)));
            }
            let typing = ui.memory(|m| m.has_focus(Id::new(NAME)));
            text_input(ui, field, NAME, name, "e.g. Personal or Work");
            let entered = typing && ui.input(|i| i.key_pressed(Key::Enter));
            at.y = field.bottom() + 8.0;
            let help = "Shown in the provider list and model picker. Choose the account itself on \
                the sign-in page.";
            paragraph(ui, help, theme::muted_foreground(), at, inner.width());

            let named = !name.trim().is_empty();
            let mut right = inner.right();
            let mut button = |label: &str, kind, enabled| {
                let size = Vec2::new(button_width(ui, label), 32.0);
                let min = Pos2::new(right - size.x, place.bottom() - 49.0);
                right = min.x - 8.0;
                let rect = Rect::from_min_size(min, size);
                dialog_button_enabled(ui, rect, label, None, kind, enabled)
            };
            add = button("Continue", Kind::Primary, named) || (entered && named);
            if button("Cancel", Kind::Outline, true) {
                next = Next::Close;
            }
        });
        if closed || ui.input(|i| i.key_pressed(Key::Escape)) {
            next = Next::Close;
        }
        if add {
            let id = format!("codex_{}", uuid::Uuid::new_v4());
            self.mutate_provider_instance(json!({
                "operation": "create",
                "instanceId": id,
                "instance": {
                    "driver": "codex",
                    "displayName": format!("ChatGPT - {}", name.trim()),
                    "enabled": true,
                    "config": {"enabled": true, "setupMode": "managed"},
                },
            }));
            // Its program and its sign-in are on its page.
            self.providers_selected = Some(id);
            next = Next::Close;
        }
        next
    }
}

#[cfg(test)]
mod tests;
