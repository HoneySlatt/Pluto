//! The server's browser tabs in the Browser surface (`usePreviewSession.ts`,
//! `previewStateStore.ts`, `openPreviewSession.ts`, `closePreviewSession.ts`,
//! `ServerBrowserSurface.tsx`, the reveal handling of `ChatView.tsx`): with
//! the `serverBrowser` capability, Browser tabs run on the server
//! (`preview.open` with `runtime: "server"`) so agents see and drive them,
//! and tabs an agent opens show up when it reveals them. `preview.list` and
//! `subscribePreviewEvents` keep them in step (a new `serverEpoch` lists
//! again, older revisions are dropped).
//!
//! Not ported: the floating mini player (a revealed tab opens in the
//! panel), profiles beside the owner's one (ADR-0108, `profile`).
use std::collections::hash_map::Entry;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use serde_json::{Value, json};

use crate::app::{App, PanelTab};
use crate::preview::TabState;
use crate::theme::{self, Weight, font};
use crate::ui::{request_wait, widgets};

mod asks;
mod dialog;
pub(crate) mod profile;

pub(crate) use asks::{Offer, OpenList};
pub(crate) use dialog::OpenDialog;

const EVENTS: &str = "preview-events";
const LIST: &str = "preview-list:";
const OPEN: &str = "preview-open:";
const REOPEN: &str = "preview-reopen:";

impl App {
    /// Browser tabs run on the server.
    pub(crate) fn server_browser_enabled(&self) -> bool {
        self.connected() && self.capability("serverBrowser")
    }

    /// A Browser tab's state, local or on the server.
    pub(crate) fn browser_state(&self, tab: u64) -> Option<TabState> {
        if self.server_browser.owns(tab) {
            return self.server_browser.tab(tab);
        }
        self.preview.engine.as_ref().and_then(|e| e.tab(tab))
    }

    /// False when the page cannot be led there now.
    pub(crate) fn browser_navigate(&mut self, tab: u64, url: String) -> bool {
        if self.server_browser.owns(tab) {
            if self.server_browser.lost(tab).is_some() {
                // It comes back at this address instead.
                self.server_browser.aim(tab, url);
                self.preview.reopening.remove(&tab);
            } else {
                return self.server_browser.navigate(tab, url);
            }
        } else if let Some(engine) = &self.preview.engine {
            // One that the browser before it had, for another server.
            if engine.tab(tab).is_none() {
                engine.open(tab, Some(url));
            } else {
                engine.navigate(tab, url);
            }
        }
        true
    }

    /// The Refresh of a tab: its page again or, for one of the server's that shows none, what keeps
    /// it from showing one is tried again.
    pub(crate) fn refresh_browser_tab(&mut self, tab: u64) {
        let Some(shown) = self.server_browser.tabs.get(&tab) else {
            if let Some(engine) = &self.preview.engine {
                engine.reload(tab);
            }
            return;
        };
        if !self.server_browser.present(tab) {
            self.server_previews_listed.remove(&shown.thread);
            self.preview.reopening.remove(&tab);
        } else if self.server_browser.stopped(tab) {
            self.server_browser.detach(tab);
        } else {
            self.server_browser.reload(tab);
        }
    }

    pub(crate) fn attach_server_tab(&mut self, tab: u64, ctx: &egui::Context) {
        let server = self.connect.server.clone();
        self.server_browser
            .attach(tab, &server, &self.connect.token, ctx);
    }

    /// The events stream, and the open thread's tabs once.
    pub(crate) fn sync_server_previews(&mut self) {
        if !self.server_browser_enabled() {
            return;
        }
        if !self.streams.iter().any(|(key, ..)| key == EVENTS) {
            self.send(crate::protocol::Action::Stream {
                key: EVENTS.into(),
                method: "subscribePreviewEvents",
                payload: json!({}),
            });
        }
        if let Some(thread) = self.selected.clone()
            && self.server_previews_listed.insert(thread.clone())
        {
            self.send_request(
                format!("{LIST}{thread}"),
                "preview.list",
                json!({"threadId": thread}),
            );
        }
    }

    /// `openPreviewSession`: a server tab on `url`, shown once it exists.
    /// False without a thread to open it in.
    pub(crate) fn open_server_browser_tab(&mut self, url: Option<String>) -> bool {
        let Some(thread) = self.current_thread().map(|t| t.id.clone()) else {
            return false;
        };
        let mut input = json!({"threadId": thread, "runtime": "server"});
        if let Some(url) = url {
            input["url"] = json!(url);
        }
        self.send_request(format!("{OPEN}{thread}"), "preview.open", input);
        true
    }

    /// Server tabs saved with the panels, each in its place: what they
    /// showed last, until the thread's list says what they show.
    pub(crate) fn restore_server_tabs(&mut self, saved: &Value) {
        for (thread, saved) in saved.as_object().into_iter().flatten() {
            let active = saved["active"].as_u64().unwrap_or(0) as usize;
            let tabs = saved["tabs"].as_array().into_iter().flatten();
            for (index, tab) in tabs.enumerate() {
                if tab["kind"] != "server-browser" {
                    continue;
                }
                let next = &mut self.preview.next_tab;
                let Some(id) = self.server_browser.restore(thread, tab, next) else {
                    continue;
                };
                let panel = self.panels.entry(thread.clone()).or_default();
                // Those that this version does not know have no place in the panel.
                let unknown = panel.unknown.iter().filter(|(at, _)| *at < index).count();
                let place = (index - unknown).min(panel.tabs.len());
                panel.tabs.insert(place, PanelTab::Browser { id });
                if index == active {
                    panel.active = place;
                } else if index < active {
                    panel.active = (panel.active + 1).min(panel.tabs.len() - 1);
                }
                panel.open = saved["open"] == true;
            }
        }
    }

    /// Opens again, by its address, a tab shown now that a restarted server lost.
    pub(crate) fn reopen_server_tab(&mut self, id: u64) {
        let Some(lost) = self.server_browser.lost(id) else {
            return;
        };
        if let Entry::Vacant(asked) = self.preview.reopening.entry(id) {
            asked.insert(None);
            // Asked again after an answer that never came, the server gives the same tab.
            let mut input = json!({"threadId": lost.thread, "runtime": "server",
                "url": lost.url, "reopens": lost.tab_id});
            if lost.private {
                input["profileId"] = json!(crate::server_browser::PRIVATE);
            }
            self.send_request(format!("{REOPEN}{id}"), "preview.open", input);
        }
    }

    /// `closePreviewSession`.
    pub(crate) fn close_server_browser_tab(&mut self, tab: u64) {
        if let Some(closed) = self.server_browser.remove(tab) {
            self.send_request(
                format!("preview-close:{}", closed.tab_id),
                "preview.close",
                json!({"threadId": closed.thread, "tabId": closed.tab_id}),
            );
        }
        self.preview.forget(tab);
    }

    /// Shows a server tab in its thread's panel.
    fn show_server_tab(&mut self, thread: &str, id: u64) {
        let panel = self.panels.entry(thread.to_owned()).or_default();
        panel.show(PanelTab::Browser { id }, |t| *t == PanelTab::Browser { id });
        panel.open = true;
    }

    /// A reveal the agent asked for and not handled yet.
    fn reveal(&mut self, snapshot: &Value, id: u64) {
        let Some(request) = snapshot["revealRequest"]["id"].as_str() else {
            return;
        };
        if snapshot["reveal"] != true || !self.server_browser.revealed.insert(request.to_owned()) {
            return;
        }
        if let Some(thread) = snapshot["threadId"].as_str() {
            self.show_server_tab(thread, id);
        }
    }

    /// Drops a tab the server no longer has, and its panel tab.
    fn forget_server_tab(&mut self, id: u64) {
        if let Some(tab) = self.server_browser.remove(id) {
            self.leave_panel(&tab.thread, id);
        }
        self.preview.forget(id);
    }

    fn leave_panel(&mut self, thread: &str, id: u64) {
        let tab = PanelTab::Browser { id };
        if let Some(panel) = self.panels.get_mut(thread)
            && let Some(index) = panel.tabs.iter().position(|t| *t == tab)
        {
            panel.close(index);
        }
    }

    /// `preview.list`, `preview.open` and the events; false for other keys.
    pub(crate) fn server_preview_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if let Some(thread) = key.strip_prefix(LIST) {
            // Refused, it is asked for again with the next connection, or by a tab's Refresh.
            let Ok(value) = result else {
                return true;
            };
            let epoch = value["serverEpoch"].as_str().map(str::to_owned);
            if self.server_browser.epoch != epoch {
                // A restarted server counts its events anew.
                self.server_browser.revision = 0;
                self.server_browser.epoch = epoch;
            }
            self.server_browser.revision = self
                .server_browser
                .revision
                .max(value["revision"].as_u64().unwrap_or(0));
            let sessions: Vec<Value> = value["sessions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|s| s["runtime"] == "server")
                .collect();
            let mut kept = Vec::new();
            for session in &sessions {
                // Reveals from before this client looked are history.
                if let Some(request) = session["revealRequest"]["id"].as_str() {
                    self.server_browser.revealed.insert(request.to_owned());
                }
                if let Some(id) = self
                    .server_browser
                    .upsert(session, &mut self.preview.next_tab)
                {
                    kept.push(id);
                }
            }
            let gone: Vec<u64> = self
                .server_browser
                .tabs
                .iter()
                .filter(|(id, t)| t.thread == thread && !kept.contains(id))
                // One that this run of the server never had comes back by its address.
                .filter(|(id, _)| self.server_browser.lost(**id).is_none())
                .map(|(id, _)| *id)
                .collect();
            for id in gone {
                self.forget_server_tab(id);
            }
            return true;
        }
        if let Some(thread) = key.strip_prefix(OPEN) {
            match result {
                Ok(snapshot) => {
                    let thread = thread.to_owned();
                    if let Some(id) = self
                        .server_browser
                        .upsert(snapshot, &mut self.preview.next_tab)
                    {
                        self.show_server_tab(&thread, id);
                    }
                }
                Err(error) => self.notify(crate::ui::toasts::Kind::Error, error.clone()),
            }
            return true;
        }
        if let Some(id) = key.strip_prefix(REOPEN) {
            let Ok(id) = id.parse() else {
                return true;
            };
            self.preview.reopening.remove(&id);
            match result {
                Ok(snapshot) if self.server_browser.owns(id) => {
                    if let Some(twin) = self.server_browser.reopened(id, snapshot) {
                        self.leave_panel(snapshot["threadId"].as_str().unwrap_or_default(), twin);
                        self.preview.forget(twin);
                    }
                    self.preview.forget(id);
                }
                // Closed here meanwhile.
                Ok(snapshot) => self.send_request(
                    "preview-close:".into(),
                    "preview.close",
                    json!({"threadId": snapshot["threadId"], "tabId": snapshot["tabId"]}),
                ),
                // It stays with its address, and says why.
                Err(error) if self.server_browser.owns(id) => {
                    self.preview.reopening.insert(id, Some(error.clone()));
                }
                Err(_) => {}
            }
            return true;
        }
        if key.starts_with("preview-close:") {
            return true;
        }
        if key == profile::CLEAR {
            self.browser_profile_cleared(result);
            return true;
        }
        if key != EVENTS {
            return false;
        }
        let Ok(event) = result else {
            return true;
        };
        // `applyPreviewServerEvent`.
        let epoch = event["serverEpoch"].as_str();
        if epoch.is_some() && epoch != self.server_browser.epoch.as_deref() {
            // A restarted server: its tabs are new, list again. Those it lost come back when shown.
            self.server_browser.epoch = epoch.map(str::to_owned);
            self.server_browser.revision = 0;
            self.server_previews_listed.clear();
            return true;
        }
        let revision = event["revision"].as_u64().unwrap_or(0);
        if revision <= self.server_browser.revision {
            return true;
        }
        self.server_browser.revision = revision;
        let (Some(thread), Some(tab_id)) = (event["threadId"].as_str(), event["tabId"].as_str())
        else {
            return true;
        };
        match event["type"].as_str() {
            Some("opened" | "navigated" | "resized") => {
                let snapshot = &event["snapshot"];
                if snapshot["runtime"] != "server" {
                    return true;
                }
                if let Some(id) = self
                    .server_browser
                    .upsert(snapshot, &mut self.preview.next_tab)
                {
                    self.reveal(snapshot, id);
                }
            }
            Some("failed") => {
                if let Some(id) = self.server_browser.id_of(thread, tab_id)
                    && let Some(tab) = self.server_browser.tabs.get_mut(&id)
                {
                    tab.snapshot["navStatus"] = json!({
                        "_tag": "LoadFailed", "url": event["url"], "title": event["title"],
                        "code": event["code"], "description": event["description"],
                        "download": event["download"],
                    });
                }
            }
            Some("closed") => {
                if let Some(id) = self.server_browser.id_of(thread, tab_id) {
                    self.forget_server_tab(id);
                }
            }
            _ => {}
        }
        true
    }

    /// Over a server page: who has control with Take or Release control,
    /// the agent's pointer, a page dialog, and a popup to switch to.
    pub(crate) fn server_tab_overlay(&mut self, ui: &mut Ui, page: Rect, tab: u64) {
        if let Some(popup) = self.server_browser.take_popup(tab)
            && let Some(thread) = self.server_browser.tabs.get(&tab).map(|t| t.thread.clone())
        {
            // Its event may have come first, and tells more.
            let known = self.server_browser.id_of(&thread, &popup);
            let id = known.or_else(|| {
                let snapshot =
                    json!({"threadId": thread, "tabId": popup, "navStatus": {"_tag": "Idle"}});
                self.server_browser
                    .upsert(&snapshot, &mut self.preview.next_tab)
            });
            if let Some(id) = id {
                self.show_server_tab(&thread, id);
            }
        }
        if let Some((x, y)) = self.server_browser.agent_pointer(tab) {
            let at = page.min + Vec2::new(x, y);
            ui.painter().circle(
                at,
                5.0,
                theme::alpha(theme::primary(), 0.8),
                Stroke::new(1.5, Color32::WHITE),
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
        self.page_control(ui, page, tab);
        self.page_dialog(ui, page, tab);
    }

    /// Who controls the page, and the button to take or release it.
    fn page_control(&mut self, ui: &mut Ui, page: Rect, tab: u64) {
        let control = self.server_browser.control(tab);
        // `previewStreamControlLabel`.
        let (label, can_take, mine) = match &control {
            None => ("Connecting...", false, false),
            Some(c) if c["canOperate"] != true => ("Read-only", false, false),
            Some(c) => match c["controller"].as_str() {
                Some("you") => ("You have control", false, true),
                Some("agent") => ("Agent has control", true, false),
                Some("another-viewer") => ("Another viewer has control", false, false),
                // The owner's own, which they let go: a server that has no such word lets any
                // tab go that nobody controls.
                _ if self.server_browser.is_owners(tab) && c["handed"] != false => {
                    (profile::HANDED, true, false)
                }
                _ => ("Watching", true, false),
            },
        };
        let small = font(12.0, Weight::Medium);
        let own = mine && self.server_browser.is_owners(tab);
        let button_label = if own {
            "Hand to agents"
        } else if mine {
            "Release control"
        } else {
            "Take control"
        };
        let show_button = mine || can_take;
        let label_width = widgets::text_width(ui, label, small.clone());
        let button_width = widgets::text_width(ui, button_label, small.clone()) + 16.0;
        let width = 12.0 + label_width + if show_button { 8.0 + button_width } else { 0.0 } + 4.0;
        let bar = Rect::from_min_size(
            Pos2::new(page.right() - 8.0 - width, page.bottom() - 8.0 - 28.0),
            Vec2::new(width, 28.0),
        );
        // In a layer of its own, for its presses not to be the page's.
        let area = egui::Area::new(egui::Id::new(("page-control", tab)))
            .order(egui::Order::Middle)
            .fixed_pos(bar.min)
            .constrain(false)
            .fade_in(false);
        area.show(ui.ctx(), |ui| {
            ui.allocate_rect(bar, Sense::click());
            ui.painter().rect(
                bar,
                CornerRadius::same(8),
                theme::popover(),
                Stroke::new(1.0, theme::border()),
                StrokeKind::Inside,
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(bar.min + Vec2::new(12.0, 0.0), bar.max),
                label,
                small,
                theme::muted_foreground(),
            );
            if !show_button {
                return;
            }
            let button = Rect::from_min_size(
                Pos2::new(bar.right() - 4.0 - button_width, bar.top() + 3.0),
                Vec2::new(button_width, 22.0),
            );
            let corners = CornerRadius::same(6);
            let id = ("server-control", tab);
            // It takes the page one way and the other, by turns, in the same place.
            let ready = request_wait::takes_presses(ui.ctx(), id, button_label);
            let pressed = request_wait::button(ui, ready, |ui| {
                widgets::outline_button(ui, button, id, None, button_label, corners)
            });
            if pressed {
                self.server_browser.take_control(tab, !mine);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui;
    use serde_json::json;

    use crate::app::{App, Options, PanelTab};
    use crate::ui::settings_parts::testing::{Client, Sent};

    fn snapshot(tab: &str, reveal: Option<(&str, bool)>) -> serde_json::Value {
        let mut snapshot = json!({"threadId": "a", "tabId": tab, "runtime": "server",
            "navStatus": {"_tag": "Success", "url": "http://localhost:5173/", "title": "Vite"},
            "canGoBack": false, "canGoForward": false, "updatedAt": "2026-01-01T00:00:00Z"});
        if let Some((id, force)) = reveal {
            snapshot["reveal"] = json!(true);
            snapshot["revealRequest"] = json!({"id": id, "force": force});
        }
        snapshot
    }

    /// A thread open on a client that saved a page and a blank tab in it.
    fn restored() -> Client {
        let mut client = Client::new("preview-", egui::vec2(1440.0, 900.0), None);
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2, "projects": [
            {"id": "p", "title": "App", "workspaceRoot": "/srv/app",
                "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z"}],
            "threads": [{"id": "a", "projectId": "p", "title": "Fix the build",
                "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z",
                "modelSelection": {"instanceId": "codex", "model": "gpt-6"}}]}});
        let app = client.app();
        app.state.shell(&shell).expect("the shell loads");
        app.state.config["environment"]["capabilities"]["serverBrowser"] = json!(true);
        let saved = json!({"a": {"open": true, "maximized": false, "active": 1, "tabs": [
            {"kind": "server-browser", "tabId": "blank", "epoch": "e1", "url": "", "title": ""},
            {"kind": "server-browser", "tabId": "site", "epoch": "e1",
                "url": "http://localhost:5173/", "title": "Vite"},
            {"kind": "diff"}]}});
        app.panels = crate::app::panels_from_json(&saved);
        app.restore_server_tabs(&saved);
        app.select_thread(Some("a".into()));
        client.steps(3);
        client
    }

    fn opened(client: &mut Client) -> Vec<(String, serde_json::Value)> {
        let asked = client.sent().into_iter().filter_map(|sent| match sent {
            Sent::Request("preview.open", key, payload) => Some((key, payload)),
            _ => None,
        });
        asked.collect()
    }

    #[test]
    fn a_tab_that_a_restarted_server_lost_comes_back_by_its_address() {
        let mut client = restored();
        let panel = &client.app().panels["a"];
        let Some(PanelTab::Browser { id }) = panel.active_tab().cloned() else {
            panic!("{} tabs", panel.tabs.len())
        };
        assert!((panel.tabs.len(), panel.tabs.last()) == (3, Some(&PanelTab::Diff)));
        assert_eq!(client.app().browser_tab_title(id), "Vite");
        assert_eq!(
            opened(&mut client),
            [],
            "not before the server says what it has"
        );

        let list = json!({"serverEpoch": "e2", "revision": 0, "sessions": []});
        client.answer("preview-list:a", Ok(list));
        let before = client.app().server_browser.addresses();
        let asked = opened(&mut client);
        let [(key, input)] = &asked[..] else {
            panic!("{asked:?}")
        };
        assert_eq!(
            *input,
            json!({"threadId": "a", "runtime": "server", "url": "http://localhost:5173/",
                "reopens": "site"})
        );
        // The event of the new tab comes before the answer: there is one tab all the same.
        let event = json!({"type": "opened", "threadId": "a", "tabId": "new", "serverEpoch": "e2",
            "revision": 1, "createdAt": "2026-01-01T00:00:01Z", "snapshot": snapshot("new", None)});
        client
            .app()
            .server_preview_result("preview-events", &Ok(event));
        client.answer(&key.clone(), Ok(snapshot("new", None)));
        let app = client.app();
        assert_eq!(app.server_browser.id_of("a", "new"), Some(id));
        // The blank tab had nothing to come back to.
        assert!(app.panels["a"].tabs == [PanelTab::Browser { id }, PanelTab::Diff]);
        assert_eq!(app.server_browser.tabs.len(), 1);
        assert_eq!(opened(&mut client), []);
        let app = client.app();
        assert_ne!(app.server_browser.addresses(), before, "it is to be saved");
        let saved = crate::app::panels_to_json(&app.panels, &app.server_browser);
        assert_eq!(saved["a"]["tabs"][0]["epoch"], "e2");
        assert_eq!(saved["a"]["tabs"][0]["url"], "http://localhost:5173/");
    }

    /// The page of an agent's tab was chosen by the agent, which can read it: no log-in of the
    /// owner's goes there when the client opens it again, even once it was saved and read back.
    #[test]
    fn an_agents_tab_comes_back_without_the_log_ins() {
        for (whose, more) in [
            ("an agent's", json!({"automationOwner": "agent"})),
            ("a private one", json!({"profileId": "incognito"})),
            ("the owner's", json!({})),
        ] {
            let mut client = restored();
            let app = client.app();
            let mut site = snapshot("site", None);
            site["navStatus"] = json!({"_tag": "Success", "url": "https://a.test/", "title": ""});
            for (key, value) in more.as_object().expect("fields") {
                site[key] = value.clone();
            }
            let id = app
                .server_browser
                .upsert(&site, &mut app.preview.next_tab)
                .expect("a tab");
            let saved = app.server_browser.saved(id).expect("a tab");
            app.server_browser.remove(id);
            let id = app
                .server_browser
                .restore("a", &saved, &mut app.preview.next_tab)
                .expect("a tab");
            app.server_browser.epoch = Some("e2".into());
            app.reopen_server_tab(id);
            let (_, input) = opened(&mut client).pop().expect("it is opened");
            let private = more != json!({});
            assert_eq!(input["profileId"] == "incognito", private, "{whose}");
            assert_eq!(
                client.app().server_browser.is_owners(id),
                !private,
                "{whose}"
            );
        }
    }

    /// The server may refuse for now, or the link be cut: the address is not lost with the answer.
    #[test]
    fn a_tab_that_cannot_come_back_yet_keeps_its_place() {
        let mut client = restored();
        let list = json!({"serverEpoch": "e2", "revision": 0, "sessions": []});
        client.answer("preview-list:a", Ok(list.clone()));
        let (key, _) = opened(&mut client).pop().expect("asked");
        client.answer(&key, Err("Too many tabs"));
        let panel = client.app().panels["a"].clone();
        let Some(PanelTab::Browser { id }) = panel.active_tab().cloned() else {
            panic!("the tab left")
        };
        assert!(client.shows("Too many tabs"));
        assert_eq!(opened(&mut client), [], "not again by itself");
        let saved = client.app().server_browser.saved(id).expect("the tab");
        assert_eq!(saved["url"], "http://localhost:5173/");

        client.app().refresh_browser_tab(id);
        client.steps(2);
        assert_eq!(opened(&mut client).len(), 1, "asked for again");
        client.answer(&key, Err("Too many tabs"));
        client.lose_connection();
        client.reconnect();
        client.app().reconnected();
        client.answer("preview-list:a", Ok(list));
        let asked = opened(&mut client);
        assert_eq!(asked.len(), 1, "a connection may bring better");
        client.answer(&asked[0].0, Err("Too many tabs"));

        // Another address typed there is the one that opens.
        client
            .app()
            .browser_navigate(id, "http://localhost:8080/".into());
        client.steps(2);
        let asked = opened(&mut client);
        assert_eq!(asked[0].1["url"], "http://localhost:8080/");
    }

    /// Another server and back, neither of them restarted: the tab is still there.
    #[test]
    fn a_tab_waits_for_its_server() {
        let mut client = restored();
        let sessions = json!([snapshot("site", None), snapshot("blank", None)]);
        let list = json!({"serverEpoch": "e1", "revision": 7, "sessions": sessions});
        client.answer("preview-list:a", Ok(list));
        let app = client.app();
        app.forget_server();
        assert_eq!(app.server_browser.epoch, None);
        assert!(app.server_previews_listed.is_empty());
        app.server_browser.epoch = Some("other".into());
        app.forget_server();
        let id = app.server_browser.id_of("a", "site").expect("the tab");
        assert!(app.server_browser.lost(id).is_none());
        assert!(!app.server_browser.present(id), "not known yet");
    }

    /// A refusal is not asked for again at each frame.
    #[test]
    fn a_refused_list_is_asked_for_once() {
        let mut client = restored();
        let lists = |client: &mut Client| {
            let sent = client.sent().into_iter();
            sent.filter(|sent| matches!(sent, Sent::Request("preview.list", ..)))
                .count()
        };
        assert_eq!(lists(&mut client), 1);
        client.answer("preview-list:a", Err("No"));
        client.steps(5);
        assert_eq!(lists(&mut client), 0);
        let id = client.app().server_browser.id_of("a", "site").expect("it");
        client.app().refresh_browser_tab(id);
        client.steps(2);
        assert_eq!(lists(&mut client), 1);
    }

    /// A window that a page opens is known by its event, before the page's tab tells of it.
    #[test]
    fn a_window_opened_by_a_page_shows_what_it_is() {
        let mut client = restored();
        let list = json!({"serverEpoch": "e1", "revision": 7,
            "sessions": [snapshot("site", None), snapshot("blank", None)]});
        client.answer("preview-list:a", Ok(list));
        let event = json!({"type": "opened", "threadId": "a", "tabId": "new", "serverEpoch": "e1",
            "revision": 8, "createdAt": "2026-01-01T00:00:01Z", "snapshot": snapshot("new", None)});
        let ctx = client.harness.ctx.clone();
        let app = client.app();
        app.server_preview_result("preview-events", &Ok(event));
        let site = app.server_browser.id_of("a", "site").expect("the tab");
        let popup = json!({"type": "popup", "tabId": "new"});
        app.server_browser.hear(site, &popup, &ctx);
        client.steps(3);
        let app = client.app();
        let new = app.server_browser.id_of("a", "new").expect("the window");
        eprintln!(
            "{new} {:?} {:?} {}",
            app.server_browser.addresses(),
            app.panels["a"].active,
            app.server_browser.stopped(site)
        );
        assert!(app.panels["a"].active_tab() == Some(&PanelTab::Browser { id: new }));
        assert_eq!(app.browser_tab_title(new), "Vite");
    }

    #[test]
    fn a_tab_closed_while_the_client_was_away_stays_closed() {
        let mut client = restored();
        let list = json!({"serverEpoch": "e1", "revision": 7, "sessions": []});
        client.answer("preview-list:a", Ok(list));
        assert_eq!(opened(&mut client), []);
        assert!(client.app().panels["a"].tabs == [PanelTab::Diff]);
    }

    /// The server restarts under the client, and counts its events from the start again.
    #[test]
    fn a_restart_seen_from_here_keeps_the_tabs() {
        let mut client = restored();
        let list = json!({"serverEpoch": "e1", "revision": 7,
            "sessions": [snapshot("site", None), snapshot("blank", None)]});
        client.answer("preview-list:a", Ok(list));
        assert_eq!(opened(&mut client), []);
        let event = json!({"type": "closed", "threadId": "b", "tabId": "x", "serverEpoch": "e2",
            "revision": 1, "createdAt": "2026-01-01T00:00:01Z"});
        client
            .app()
            .server_preview_result("preview-events", &Ok(event));
        client.steps(2);
        assert_eq!(client.app().panels["a"].tabs.len(), 3);
        let list = json!({"serverEpoch": "e2", "revision": 1, "sessions": []});
        client.answer("preview-list:a", Ok(list));
        assert_eq!(opened(&mut client).len(), 1, "the one shown");
        assert_eq!(client.app().server_browser.revision, 1);
    }

    #[test]
    fn agent_tabs_show_when_revealed_and_leave_when_closed() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 600.0))
            .build_eframe(|cc| {
                App::new(
                    cc,
                    Options {
                        server: None,
                        token: None,
                        client_settings_path: None,
                        block_turn_starts: true,
                    },
                )
            });
        let app = harness.state_mut();
        // A reveal already in the list is history.
        let list = json!({"serverEpoch": "e1", "revision": 3,
            "sessions": [snapshot("old", Some(("r0", false))), {"threadId": "a", "tabId": "desk", "runtime": "desktop"}]});
        assert!(app.server_preview_result("preview-list:a", &Ok(list)));
        assert_eq!(app.server_browser.tabs.len(), 1);
        assert!(app.panels.get("a").is_none_or(|p| p.tabs.is_empty()));
        // An agent reveals a new tab: it opens in the thread's panel.
        let event = json!({"type": "opened", "threadId": "a", "tabId": "new", "serverEpoch": "e1",
            "revision": 4, "createdAt": "2026-01-01T00:00:01Z", "snapshot": snapshot("new", Some(("r1", true)))});
        app.server_preview_result("preview-events", &Ok(event.clone()));
        let id = app.server_browser.id_of("a", "new").unwrap();
        assert!(app.panels["a"].tabs.contains(&PanelTab::Browser { id }));
        assert_eq!(app.server_browser.tab(id).unwrap().title, "Vite");
        // A replayed (older) event changes nothing; a close removes the tab.
        app.server_preview_result("preview-events", &Ok(event));
        let closed = json!({"type": "closed", "threadId": "a", "tabId": "new", "serverEpoch": "e1",
            "revision": 5, "createdAt": "2026-01-01T00:00:02Z"});
        app.server_preview_result("preview-events", &Ok(closed));
        assert!(app.server_browser.id_of("a", "new").is_none());
        assert!(!app.panels["a"].tabs.contains(&PanelTab::Browser { id }));
    }
}
