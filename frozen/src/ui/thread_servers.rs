//! The "Servers" section of the thread details card (`ThreadServersPanel.tsx`): the local servers
//! that the thread's terminals and agent started, each opening in the panel's browser, or in the
//! machine's own with Ctrl or the middle button, and stopping. Hidden while none runs.
//!
//! The list is the one of the preview's empty tab (`App::watch_discovered_servers`): one
//! subscription, which lasts as long as one of them shows it.
//!
//! Not ported: port forwarding. A server of another machine opens at that machine's address on a
//! private network; where this machine has none, the section says so.

use eframe::egui::{self, CornerRadius, CursorIcon, Pos2, Rect, Sense, Ui, Vec2};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::app::App;
use crate::protocol::Action;
use crate::theme::{self, Weight, font};
use crate::ui::content_search::paint_spinner;
use crate::ui::settings_parts::{bring, show_focus};
use crate::ui::thread_pane::{OpenIntent, open_intent};
use crate::ui::toasts::{Kind, Toast};
use crate::ui::widgets;
use pluto_core::local_servers::{self, LocalServer};

const STREAM: &str = "discovered-servers";
/// The key of a request to stop a server; what follows is the request's own.
const STOP: &str = "stop-local-server:";
/// `AuthPreviewOperateScope` and `AuthTerminalOperateScope`.
const PREVIEW_OPERATE: &str = "preview:operate";
const TERMINAL_OPERATE: &str = "terminal:operate";
const NO_PREVIEW: &str = "Unable to open preview";

/// `SERVER_PAGE_COUNT`.
const PAGE: usize = 4;
/// `py-1.5` around two lines, as an automation's row.
const ROW: f32 = 48.0;
const MORE: f32 = 32.0;
const HEADING: f32 = 32.0;

/// The subscription to the servers of the machine, and what was asked of one.
#[derive(Default)]
pub(crate) struct LocalServers {
    following: Following,
    /// Something drew the list since the last frame ended.
    wanted: bool,
    /// The server being stopped, by its process and its port, and the request's key.
    stopping: Option<(LocalServer, String)>,
    /// The addresses given to the machine's browser, which no test starts.
    #[cfg(test)]
    pub(crate) opened: Vec<String>,
}

#[derive(Default, PartialEq)]
enum Following {
    #[default]
    No,
    Yes,
    /// The server refused, or ended it: not asked again while the list shows.
    Ended,
}

/// What the section shows, read once a frame, before the card is drawn.
pub(crate) struct Section {
    servers: Vec<LocalServer>,
    shown: usize,
    /// Why no server opens now.
    closed: Option<&'static str>,
    stops: bool,
    stopping: Option<LocalServer>,
}

/// What a click of the section asks.
pub(crate) enum Pick {
    Open(LocalServer, OpenIntent),
    Stop(LocalServer),
    /// This many rows from now on.
    Show(usize),
}

impl App {
    /// Starts `subscribeDiscoveredLocalServers` once, and keeps it until a frame ends in which
    /// nobody called this.
    pub(crate) fn watch_discovered_servers(&mut self) {
        self.local_servers.wanted = true;
        if self.local_servers.following == Following::No && self.connected() {
            self.local_servers.following = Following::Yes;
            self.send(Action::Stream {
                key: STREAM.into(),
                method: local_servers::SUBSCRIBE,
                payload: json!({}),
            });
        }
    }

    pub(crate) fn discovered_servers_end_frame(&mut self) {
        let wanted = std::mem::take(&mut self.local_servers.wanted);
        if wanted || self.local_servers.following == Following::No {
            return;
        }
        if self.local_servers.following == Following::Yes {
            self.send(Action::StopStream(STREAM.into()));
        }
        self.local_servers.following = Following::No;
        // It would be of the past when it shows again.
        self.discovered_servers.clear();
    }

    /// The connection was lost, and what was asked with it. The subscription comes back by itself,
    /// one that ended may be asked again.
    pub(crate) fn local_servers_lost(&mut self) {
        self.local_servers.stopping = None;
        if self.local_servers.following == Following::Ended {
            self.local_servers.following = Following::No;
        }
    }

    /// Another server, whose machine runs other servers.
    pub(crate) fn forget_local_servers(&mut self) {
        self.local_servers = LocalServers::default();
        self.discovered_servers.clear();
    }

    /// The list, or what came of a stop; false for other keys.
    pub(crate) fn local_servers_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if key == STREAM {
            // What was sent before the subscription ended may still arrive.
            if self.local_servers.following != Following::Yes {
                return true;
            }
            match result {
                Ok(Value::Null) | Err(_) => {
                    self.local_servers.following = Following::Ended;
                    self.discovered_servers.clear();
                }
                Ok(list) => {
                    if let Some(list) = list["servers"].as_array() {
                        self.discovered_servers.clone_from(list);
                    }
                }
            }
            return true;
        }
        if !key.starts_with(STOP) {
            return false;
        }
        let asked = self.local_servers.stopping.as_ref();
        if asked.is_some_and(|(_, asked)| asked == key) {
            self.local_servers.stopping = None;
            if let Err(error) = result {
                self.server_failure("Could not stop server", error);
            }
        }
        true
    }

    fn server_failure(&mut self, title: &str, reason: &str) {
        self.toasts
            .add(Toast::new(Kind::Error, title).description(reason));
    }

    /// The section of `thread`, `shown` of its servers at most; None while it has none.
    pub(crate) fn thread_servers(&mut self, thread: &str, shown: Option<usize>) -> Option<Section> {
        self.watch_discovered_servers();
        let servers = local_servers::of_thread(&self.discovered_servers, thread);
        if servers.is_empty() {
            return None;
        }
        let connected = self.connected();
        let stopping = self.local_servers.stopping.as_ref();
        Some(Section {
            shown: shown.unwrap_or(PAGE).min(servers.len()),
            servers,
            closed: if !connected {
                Some("Not connected to the server.")
            } else if !self.access.may(PREVIEW_OPERATE) {
                Some("This connection does not have the preview:operate scope.")
            } else {
                None
            },
            stops: connected
                && self.access.may(TERMINAL_OPERATE)
                && local_servers::stops(&self.state.config),
            stopping: stopping.map(|(server, _)| server.clone()),
        })
    }

    pub(crate) fn open_local_server(
        &mut self,
        ctx: &egui::Context,
        server: &LocalServer,
        intent: OpenIntent,
    ) {
        // A tab that runs beside the server has its localhost.
        if intent == OpenIntent::Primary && self.server_browser_enabled() {
            self.open_browser_tab(ctx, Some(server.url.clone()));
            return;
        }
        let refusal = match intent {
            OpenIntent::Primary => NO_PREVIEW,
            OpenIntent::Alternate => "Unable to open in browser",
        };
        let port = u64::from(server.port);
        let Some(address) = self.local_server_address(&server.url, port, refusal) else {
            return;
        };
        match intent {
            OpenIntent::Primary => self.open_browser_tab(ctx, Some(address)),
            OpenIntent::Alternate => {
                #[cfg(test)]
                self.local_servers.opened.push(address);
                #[cfg(not(test))]
                widgets::open_external(&address);
            }
        }
    }

    /// Goes to a server of the list from the empty tab `tab`.
    pub(crate) fn browse_local_server(&mut self, tab: u64, url: String, port: u64) {
        // A tab that runs beside the server has its localhost.
        let address = if self.server_browser.owns(tab) {
            Some(url)
        } else {
            self.local_server_address(&url, port, NO_PREVIEW)
        };
        if let Some(address) = address {
            self.browser_navigate(tab, address);
        }
    }

    /// Where a program of this machine finds the server that the list has at `url`. None when it
    /// does not, which a message titled `refusal` says.
    fn local_server_address(&mut self, url: &str, port: u64, refusal: &str) -> Option<String> {
        let here = self.server_catches_callback();
        let address = local_servers::reachable(url, &self.connect.server, here);
        if address.is_none() {
            let reason = format!(
                "localhost:{port} runs on another machine, and port forwarding isn't available for it right now."
            );
            self.server_failure(refusal, &reason);
        }
        address
    }

    /// Asks the server to stop `server`, unless it still stops another.
    pub(crate) fn stop_local_server(&mut self, server: LocalServer) {
        if self.local_servers.stopping.is_some() {
            return;
        }
        if let Some(input) = server.stop_input() {
            let key = format!("{STOP}{}", Uuid::new_v4());
            self.local_servers.stopping = Some((server, key.clone()));
            self.send_request(key, local_servers::STOP, input);
        }
    }
}

impl Section {
    /// Its height, from the rule above it to the space below.
    pub(crate) fn height(&self) -> f32 {
        let more = if self.servers.len() > PAGE { MORE } else { 0.0 };
        1.0 + 8.0 + HEADING + 4.0 + self.shown as f32 * ROW + more + 10.0
    }

    /// Draws it at `top`, under the card's rule.
    pub(crate) fn show(&self, ui: &mut Ui, left: f32, width: f32, top: f32) -> Option<Pick> {
        let at =
            |y: f32, height: f32| Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, height));
        let mut y = top + 1.0 + 8.0;
        widgets::text_in(
            ui,
            at(y, HEADING).shrink2(Vec2::new(6.0, 0.0)),
            "Servers",
            font(11.0, Weight::Medium),
            theme::muted_foreground(),
        );
        y += HEADING + 4.0;
        let mut pick = None;
        for server in &self.servers[..self.shown] {
            pick = pick.or(self.row(ui, at(y, ROW), server));
            y += ROW;
        }
        if self.servers.len() > PAGE {
            pick = pick.or(self.more(ui, at(y, MORE)));
        }
        pick
    }

    fn row(&self, ui: &mut Ui, rect: Rect, server: &LocalServer) -> Option<Pick> {
        let id = ui.id().with(("local-server", server.pid, server.port));
        let sense = match self.closed {
            None => Sense::click(),
            Some(_) => Sense::hover(),
        };
        let response = ui.interact(rect, id, sense);
        let origin = if server.by_terminal {
            "Terminal"
        } else {
            "Agent"
        };
        let detail = match &server.process {
            Some(process) => format!("{origin} · {process}"),
            None => origin.to_owned(),
        };
        let title = format!("localhost:{}", server.port);
        response.widget_info(|| {
            let kind = egui::WidgetType::Button;
            egui::WidgetInfo::labeled(kind, self.closed.is_none(), format!("{title} {detail}"))
        });
        if response.gained_focus() {
            bring(ui, rect);
        }
        let hovered = ui.rect_contains_pointer(rect);
        if hovered && self.closed.is_none() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), theme::overlay(0.08));
        }
        show_focus(ui, &response, rect.shrink(2.0), 8);
        let mut pick = None;
        let mut right = rect.right() - 10.0;
        if self.stops && server.pid.is_some() {
            let button = Rect::from_center_size(
                Pos2::new(rect.right() - 4.0 - 12.0, rect.center().y),
                Vec2::splat(24.0),
            );
            // The row keeps the button while the keyboard is on either.
            let shown = hovered || response.has_focus();
            if self.stop_button(ui, button, server, shown) {
                pick = Some(Pick::Stop(server.clone()));
            }
            right = button.left() - 6.0;
        }
        let ink = |color| theme::alpha(color, if self.closed.is_none() { 1.0 } else { 0.64 });
        let icon = Rect::from_center_size(
            Pos2::new(rect.left() + 10.0 + 8.0, rect.center().y),
            Vec2::splat(16.0),
        );
        theme::paint_icon(ui, "globe", icon, 16.0, ink(theme::muted_foreground()));
        let line = |from: f32, to: f32| {
            Rect::from_min_max(
                Pos2::new(rect.left() + 36.0, rect.top() + from),
                Pos2::new(right, rect.top() + to),
            )
        };
        let bright = theme::alpha(theme::foreground(), 0.85);
        let medium = font(14.0, Weight::Medium);
        widgets::text_in(ui, line(6.0, 25.0), &title, medium, ink(bright));
        let small = font(11.0, Weight::Regular);
        let muted = ink(theme::muted_foreground());
        widgets::text_in(ui, line(25.0, 42.0), &detail, small, muted);
        let tip = self.closed.unwrap_or(if cfg!(target_os = "macos") {
            "Open in the browser panel. ⌘-click for your browser."
        } else {
            "Open in the browser panel. Ctrl-click for your browser."
        });
        // On the left, where it hides no other server.
        let mut tooltip = egui::Tooltip::for_enabled(&response);
        tooltip.popup = tooltip.popup.align(egui::RectAlign::LEFT);
        tooltip.show(|ui| ui.label(tip));
        let response = match self.closed {
            Some(_) => response,
            None => response.on_hover_cursor(CursorIcon::PointingHand),
        };
        let opened = open_intent(ui, &response).filter(|_| self.closed.is_none());
        pick.or(opened.map(|intent| Pick::Open(server.clone(), intent)))
    }

    /// The button at `rect`, which only shows while the row is `shown` or the keyboard is on it:
    /// true once pressed.
    fn stop_button(&self, ui: &mut Ui, rect: Rect, server: &LocalServer, shown: bool) -> bool {
        let id = ui.id().with(("stop-server", server.pid, server.port));
        let free = self.stopping.is_none();
        let response = ui.interact(rect, id, Sense::click());
        response.widget_info(|| {
            let name = format!("Stop localhost:{}", server.port);
            egui::WidgetInfo::labeled(egui::WidgetType::Button, free, name)
        });
        let stopping = self.stopping.as_ref();
        if stopping.is_some_and(|one| (one.pid, one.port) == (server.pid, server.port)) {
            paint_spinner(ui, rect.center(), 14.0);
        } else if shown || response.has_focus() {
            if response.hovered() && free {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), theme::overlay(0.08));
            }
            let tint = theme::alpha(theme::error(), if free { 1.0 } else { 0.64 });
            theme::paint_icon(ui, "stop-square", rect, 12.0, tint);
        }
        show_focus(ui, &response, rect.shrink(1.0), 6);
        response.on_hover_text("Stop server").clicked()
    }

    /// "Show N more", or "Show less" once they all show.
    fn more(&self, ui: &mut Ui, rect: Rect) -> Option<Pick> {
        let hidden = self.servers.len() - self.shown;
        let (icon, label, then) = if hidden > 0 {
            let next = hidden.min(PAGE);
            (
                "chevron-down",
                format!("Show {next} more"),
                self.shown + PAGE,
            )
        } else {
            ("chevron-up", "Show less".to_owned(), PAGE)
        };
        let id = ui.id().with("more-servers");
        let response = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        widgets::name_button(&response, &label);
        if response.gained_focus() {
            bring(ui, rect);
        }
        let mut tint = theme::alpha(theme::muted_foreground(), 0.7);
        if response.hovered() {
            tint = theme::alpha(theme::foreground(), 0.8);
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), theme::overlay(0.075));
        }
        show_focus(ui, &response, rect.shrink(2.0), 8);
        let place = Rect::from_center_size(
            Pos2::new(rect.left() + 10.0 + 8.0, rect.center().y),
            Vec2::splat(16.0),
        );
        theme::paint_icon(ui, icon, place, 16.0, tint);
        widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(rect.left() + 36.0, rect.top()), rect.max),
            &label,
            font(14.0, Weight::Medium),
            tint,
        );
        response.clicked().then_some(Pick::Show(then))
    }
}
