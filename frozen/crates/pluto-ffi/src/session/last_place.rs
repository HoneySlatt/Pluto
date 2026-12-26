//! Where the app opens: on the last conversation, in its place, or on the new one its owner left it
//! at. An app that Android stopped opens where it was.

use pluto_core::spaces::Space;
use serde_json::{Value, json};

use super::Session;

/// The phone's setting that says it: `{server, chat, thread}`, the thread none for a draft.
const PREF: &str = "lastPlace";

/// What the app does of it.
#[derive(Default)]
pub enum LastPlace {
    /// It starts, and has opened nothing yet.
    #[default]
    ToOpen,
    /// This conversation opened by itself: the list says whether it still exists.
    Opening(String),
    /// The owner opened this one, which the list does not hold yet: it says its place, and
    /// whether to open on it the next time.
    Opened(String),
    /// Nothing more to do.
    Over,
}

impl Session {
    /// Opens it once the server is there and the app is on screen, unless something was opened
    /// before.
    pub(crate) fn open_last_place(&mut self) {
        let ready = self.net.online() && self.notices.on_screen();
        if !ready || !matches!(self.last_place, LastPlace::ToOpen) {
            return;
        }
        self.last_place = LastPlace::Over;
        let last = self.prefs.get(PREF);
        let here = self.link.environment();
        if here.is_none() || last["server"].as_str() != here {
            return;
        }
        let thread = last["thread"].as_str().map(str::to_owned);
        self.chat = last["chat"] == true;
        if let Some(thread) = thread {
            self.select(Some(thread.clone()));
            self.last_place = LastPlace::Opening(thread);
        }
    }

    /// Whether `id` opened by itself, and may be gone.
    pub(super) fn is_opening(&self, id: &str) -> bool {
        matches!(&self.last_place, LastPlace::Opening(opening) if opening == id)
    }

    /// The list has changed: it may hold the open conversation from now on. The draft takes the
    /// place of one that opened by itself and is gone, and nothing is said of it.
    pub(super) fn confirm_last_place(&mut self) {
        match &self.last_place {
            LastPlace::Opening(id) | LastPlace::Opened(id) if self.thread(id).is_some() => {
                let id = id.clone();
                self.keep_place(Some(&id));
            }
            LastPlace::Opening(id) if self.listed && !self.may_be_older(id) => {
                self.select(None);
                self.write_place(Value::Null);
            }
            _ => {}
        }
    }

    /// The owner opened `thread`, or the draft: the app is in its place from then on, and opens on
    /// it the next time, unless it is a temporary chat. One that the list does not hold yet may be
    /// of these.
    pub(crate) fn keep_place(&mut self, thread: Option<&str>) {
        self.last_place = LastPlace::Over;
        if let Some(id) = thread {
            let Some(space) = self.thread(id).map(|thread| self.space(&thread)) else {
                self.last_place = LastPlace::Opened(id.to_owned());
                return;
            };
            if self.temporary.contains(id) || space == Space::Temporary {
                return;
            }
            self.chat = space.is_chat();
        }
        self.write_place(json!(thread));
    }

    /// The owner went to the other place, on the draft.
    pub(crate) fn change_place(&mut self, chat: bool) {
        self.chat = chat;
        self.last_place = LastPlace::Over;
        if self.prefs.get(PREF)["thread"].is_null() {
            self.write_place(Value::Null);
        }
    }

    fn write_place(&mut self, thread: Value) {
        // Before the server is there, whose it is remains to be known.
        let Some(server) = self.link.environment() else {
            return;
        };
        let place = json!({"server": server, "chat": self.chat, "thread": thread});
        if *self.prefs.get(PREF) != place {
            self.prefs.set(PREF, place);
        }
    }

    /// The owner left the server: the next one opens on nothing of it.
    pub(super) fn forget_place(&mut self) {
        if !self.prefs.get(PREF).is_null() {
            self.prefs.set(PREF, Value::Null);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pluto_core::protocol::{Action, Event, Route};
    use serde_json::{Value, json};

    use crate::Core;
    use crate::session::Session;
    use crate::session::fake_server::{Server, core, online_with};

    fn config(server: &str) -> Value {
        json!({"settings": {}, "scratchWorkspaceRoot": "/fixture/scratch",
            "environment": {"environmentId": server, "serverVersion": "0.1.17"},
            "shellThreadFamilies": true, "shellOlderSettled": true})
    }

    fn row(id: &str, project: &str) -> Value {
        json!({"id": id, "projectId": project, "title": format!("The {id}"),
            "createdAt": "2026-12-01T00:00:00.000Z", "updatedAt": "2026-12-01T00:00:00.000Z"})
    }

    fn list(threads: &[Value]) -> Event {
        let list = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1, "projects": [
            {"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"},
            {"id": "c", "title": "Chats", "workspaceRoot": "/fixture/chats"},
            {"id": "t", "title": "Temporary", "workspaceRoot": "/fixture/temporary-chats"}],
            "threads": threads}});
        Event::Data(Route::Shell, list)
    }

    fn threads() -> Vec<Value> {
        let rows = [("code", "p"), ("chat", "c"), ("temporary", "t")];
        rows.map(|(id, project)| row(id, project)).to_vec()
    }

    /// The app on screen, with its server and its threads.
    fn open(core: &Core) -> Server {
        core.set_foreground(true);
        let server = online_with(core, config("home"));
        server.says(core, list(&threads()));
        server
    }

    /// Android stopped the app, which starts again.
    fn again(core: &Core) {
        core.update(|app, _| app.session = Session::new(app.session.prefs.clone()));
    }

    fn place(core: &Core) -> (Option<String>, bool) {
        let shell = core.shell();
        (shell.selected, shell.chat)
    }

    fn at(thread: &str, chat: bool) -> (Option<String>, bool) {
        (Some(thread.to_owned()), chat)
    }

    /// An app whose owner read the thread of code, then left it.
    fn left_in_code() -> Arc<Core> {
        let core = core();
        let server = open(&core);
        core.select(Some("code".into()));
        assert_eq!(place(&core), at("code", false), "in its place");
        drop(server);
        again(&core);
        assert_eq!(place(&core), (None, true));
        core
    }

    #[test]
    fn the_app_opens_on_the_last_conversation_in_its_place() {
        let core = left_in_code();
        core.set_foreground(true);
        let server = online_with(&core, config("home"));
        // Before its list came: nothing else shows meanwhile.
        assert_eq!(place(&core), at("code", false));
        let mut actions = server.actions.try_iter();
        assert!(actions.any(|action| matches!(action, Action::Select(Some(id)) if id == "code")));
        server.says(&core, list(&threads()));
        assert_eq!(place(&core), at("code", false));
        assert!(core.thread("code".into()).listed);
        // Back from it, to the draft of the place it was opened from: the next start is on it all
        // the same.
        core.go_back(None, true);
        assert_eq!(place(&core), (None, true));
        server.says(&core, list(&threads()));
        assert_eq!(place(&core), (None, true));
        drop(server);
        again(&core);
        let _server = open(&core);
        assert_eq!(place(&core), at("code", false));
    }

    #[test]
    fn a_conversation_that_is_gone_leaves_the_draft() {
        for families in [true, false] {
            let core = left_in_code();
            core.set_foreground(true);
            let mut home = config("home");
            home["shellThreadFamilies"] = json!(families);
            let server = online_with(&core, home);
            let failed = Event::Failed(Route::Thread("code".into()), "Not found".into());
            server.says(&core, failed);
            assert_eq!(core.thread("code".into()).failure, None);
            server.says(&core, list(&[row("chat", "c")]));
            if families {
                // Settled long ago, the list would lack it all the same.
                assert_eq!(place(&core), at("code", false));
                let mut requests = server.requests();
                requests.retain(|(_, method, _)| *method == "orchestration.getThreadFamily");
                let none = json!({"snapshotSequence": 1, "threads": []});
                server.replies(&core, &requests[0].0, Ok(none));
            }
            assert_eq!(place(&core), (None, false), "families: {families}");
            assert_eq!(core.shell().toast, None);
            // Forgotten: the next start does not look for it again.
            drop(server);
            again(&core);
            core.set_foreground(true);
            let _server = online_with(&core, config("home"));
            assert_eq!(place(&core), (None, false), "families: {families}");
        }
    }

    /// What a notification opened, or the owner did, stays.
    #[test]
    fn a_tap_wins_over_the_last_conversation() {
        let core = left_in_code();
        core.set_foreground(true);
        core.select(Some("chat".into()));
        let server = open(&core);
        assert_eq!(place(&core), at("chat", true));
        // It is the last one from then on.
        drop(server);
        again(&core);
        let _server = open(&core);
        assert_eq!(place(&core), at("chat", true));

        let core = left_in_code();
        core.set_foreground(true);
        core.set_chat(true);
        let _server = open(&core);
        assert_eq!(place(&core), (None, true));
    }

    /// The service alone, after the phone started, follows no conversation: nobody reads it.
    #[test]
    fn without_a_screen_nothing_opens() {
        let core = left_in_code();
        core.set_foreground(false);
        let server = online_with(&core, config("home"));
        server.says(&core, list(&threads()));
        assert_eq!(place(&core), (None, true));
        core.set_foreground(true);
        assert_eq!(place(&core), at("code", false));
        // Once: gone back to the draft, it stays there.
        core.go_back(None, true);
        core.set_foreground(false);
        core.set_foreground(true);
        assert_eq!(place(&core), (None, true));
    }

    #[test]
    fn a_new_draft_opens_again() {
        let core = left_in_code();
        let server = open(&core);
        core.open_draft();
        drop(server);
        again(&core);
        let server = open(&core);
        assert_eq!(place(&core), (None, false), "in the same place");
        core.set_chat(true);
        drop(server);
        again(&core);
        let _server = open(&core);
        assert_eq!(place(&core), (None, true));
    }

    #[test]
    fn a_temporary_chat_never_opens_again() {
        let core = left_in_code();
        let server = open(&core);
        core.select(Some("temporary".into()));
        drop(server);
        again(&core);
        let _server = open(&core);
        assert_eq!(place(&core), at("code", false), "the one before it");
    }

    /// So for one opened before the list says what it is, by a notification as the app starts.
    #[test]
    fn a_temporary_chat_opened_before_the_list_is_not_remembered() {
        let core = left_in_code();
        core.set_foreground(true);
        let server = online_with(&core, config("home"));
        core.select(Some("temporary".into()));
        let kept = || core.hub.lock().session.prefs.get(super::PREF).to_string();
        assert!(!kept().contains("temporary"), "{}", kept());
        server.says(&core, list(&threads()));
        assert_eq!(core.shell().selected.as_deref(), Some("temporary"));
        assert!(!kept().contains("temporary"), "{}", kept());
        drop(server);
        again(&core);
        let _server = open(&core);
        assert_eq!(place(&core), at("code", false), "the one before it");
    }

    #[test]
    fn another_server_has_none_of_it() {
        let core = left_in_code();
        core.set_foreground(true);
        let server = online_with(&core, config("work"));
        server.says(&core, list(&threads()));
        assert_eq!(place(&core), (None, true));

        // Nor the same one, once its owner left it.
        let core = left_in_code();
        core.disconnect();
        let _server = open(&core);
        assert_eq!(place(&core), (None, true));
    }
}
