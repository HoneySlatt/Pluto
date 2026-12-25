//! The right panel's Browser surface (`PreviewView.tsx`,
//! `PreviewChromeRow.tsx`, `PreviewEmptyState.tsx`,
//! `PreviewLocalServerCard.tsx`, the preview tab of `RightPanelTabs.tsx`):
//! the navigation row, the local servers to open, and the page, drawn from
//! the headless preview browser's frames (`crate::preview`) with the
//! pointer and keys sent back to it.
//!
//! Not ported: browser profiles, the more menu (hard reload, devtools,
//! zoom, clearing data), annotations, screenshots and recording, the
//! floating mini player, recent URLs and favicons captured from pages. A
//! page's own buttons that copy write in the headless browser's clipboard.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Color32, CornerRadius, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::app::{App, PanelTab};
use crate::preview::{KeyStroke, Pointer, Preview, button_bit};
use crate::theme::{self, Weight, font};
use crate::ui::widgets;

mod address;
mod find;
mod keys;

use keys::{Typed, modifier_bits};

#[derive(Default)]
pub(crate) struct PreviewUi {
    pub(crate) engine: Option<Preview>,
    pub(crate) next_tab: u64,
    /// Each tab's uploaded frame and the frame counter it shows.
    pub(crate) textures: HashMap<u64, (u64, egui::TextureHandle)>,
    /// The address being typed, per tab.
    drafts: HashMap<u64, String>,
    /// The tab drawn this frame and the last one, for pausing hidden pages.
    drawn: Option<u64>,
    shown: Option<u64>,
    /// The page pointer: its last position, the tab it presses and the buttons down there, and
    /// the last press (time, position, count) for click counts.
    pointer: Option<Pos2>,
    pressed: Option<(u64, u32)>,
    last_press: Option<(f64, Pos2, u32)>,
    /// When each tab started loading (the progress bar).
    loading_since: HashMap<u64, f64>,
    /// The find on the page, while its bar is open, and the searches asked for so far.
    find: Option<find::Find>,
    asks: u64,
    surface: find::Surface,
    /// The addresses that pages asked to open, by tab, and since when they are shown.
    pub(crate) links: HashMap<u64, (String, f64)>,
    /// What is drawn over the page about to be drawn, whose presses are not the page's.
    pub(super) over: Vec<Rect>,
    /// The open list of a page of the server's browser, the downloads offered, each after its
    /// toast, from the oldest, and those that were not saved, to be offered again.
    pub(super) list: super::server_browser::OpenList,
    pub(super) dialog: super::server_browser::OpenDialog,
    pub(super) downloads: Vec<(u64, super::server_browser::Offer)>,
    pub(super) unsaved: Arc<Mutex<Vec<super::server_browser::Offer>>>,
    /// The tabs being opened again on a restarted server, with its refusal once it said no.
    pub(crate) reopening: HashMap<u64, Option<String>>,
    /// The server is clearing the owner's profile.
    pub(crate) clearing_profile: bool,
    /// The page that last had the keyboard, its tab, and the keys down on it.
    focused_page: Option<egui::Id>,
    held_on: Option<u64>,
    held: Vec<KeyStroke>,
    /// The owner was told once how the keyboard leaves a page.
    pub(super) told_to_leave: bool,
}

impl PreviewUi {
    /// A page that is gone: its picture and what it asked go too.
    pub(crate) fn forget(&mut self, tab: u64) {
        self.textures.remove(&tab);
        self.links.remove(&tab);
        self.reopening.remove(&tab);
    }
}

/// What a page takes the keyboard with.
fn page_id(ui: &Ui, tab: u64) -> egui::Id {
    ui.id().with(("preview-page", tab))
}

/// `PreviewChromeRow` in the inline panel: `h-7` with `mb-3` below.
const CHROME: f32 = 28.0;
const CHROME_GAP: f32 = 12.0;

impl App {
    pub(crate) fn preview_engine(&mut self, ctx: &egui::Context) -> &Preview {
        let server = &self.connect.server;
        let engine = self.preview.engine.as_ref();
        if engine.is_some_and(|engine| !engine.serves(server)) {
            self.restart_pages();
        }
        let server = &self.connect.server;
        self.preview
            .engine
            .get_or_insert_with(|| Preview::start(ctx.clone(), server))
    }

    /// Forgets every page drawn here, and its browser: the next page starts another.
    fn restart_pages(&mut self) {
        // The browser takes a moment to stop.
        let engine = self.preview.engine.take();
        std::thread::spawn(move || drop(engine));
        self.preview.textures.clear();
        self.preview.links.clear();
        self.html_renders = Default::default();
        self.mcp_apps = Default::default();
        self.design.forget_page();
    }

    /// Closes the pages of agents and apps: each is held to the server it came from.
    pub(crate) fn leave_pages(&mut self) {
        let pages = self.html_renders.tabs().chain(self.mcp_apps.tabs());
        let tabs: Vec<u64> = pages.chain(self.design.tab()).collect();
        for tab in tabs {
            if let Some(engine) = &self.preview.engine {
                engine.close(tab);
            }
            self.preview.forget(tab);
        }
        self.html_renders = Default::default();
        self.mcp_apps = Default::default();
        self.design.forget_server();
    }

    /// `addBrowserSurface` / `openDiscoveredPort`: a new Browser tab in the
    /// thread's panel, on `url` or on its empty state.
    pub(crate) fn open_browser_tab(&mut self, ctx: &egui::Context, url: Option<String>) {
        if self.server_browser_enabled() && self.open_server_browser_tab(url.clone()) {
            return;
        }
        self.preview.next_tab += 1;
        let tab = self.preview.next_tab;
        self.preview_engine(ctx).open(tab, url);
        if let Some(panel) = self.panel_mut() {
            panel.open = true;
            panel.show(PanelTab::Browser { id: tab }, |_| false);
        }
    }

    /// A closed Browser tab's page goes away.
    pub(crate) fn close_browser_tab(&mut self, tab: u64) {
        if self.server_browser.owns(tab) {
            self.close_server_browser_tab(tab);
            self.preview.drafts.remove(&tab);
            return;
        }
        if let Some(engine) = &self.preview.engine {
            engine.close(tab);
        }
        self.preview.forget(tab);
        self.preview.drafts.remove(&tab);
    }

    /// A Browser tab's label and whether it has a page (`surfaceTitle`):
    /// the page title, else its host, else "Browser".
    pub(crate) fn browser_tab_title(&self, tab: u64) -> String {
        let Some(state) = self.browser_state(tab) else {
            return "Browser".into();
        };
        if !state.title.trim().is_empty() {
            return state.title;
        }
        url::Url::parse(&state.url)
            .ok()
            .and_then(|u| {
                u.host_str().map(|h| match u.port() {
                    Some(port) => format!("{h}:{port}"),
                    None => h.to_owned(),
                })
            })
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| "Browser".into())
    }

    /// Pauses the page of a Browser tab that was not drawn this frame, and lets go of the keys of a
    /// page that lost the keyboard.
    pub(crate) fn preview_end_frame(&mut self, ctx: &egui::Context) {
        self.offer_unsaved();
        let focused = self.web_page_focused(ctx);
        // Ctrl with +, - or 0 is the page's too: egui would change the window's size after it.
        if ctx.options(|options| options.zoom_with_keyboard) == focused {
            ctx.options_mut(|options| options.zoom_with_keyboard = !focused);
        }
        let away = !focused || !ctx.input(|i| i.focused);
        if away && let Some(tab) = self.preview.held_on.take() {
            for stroke in keys::let_go(&mut self.preview.held) {
                if self.server_browser.owns(tab) {
                    self.server_browser.key(tab, stroke);
                } else if let Some(engine) = &self.preview.engine {
                    engine.key(tab, stroke);
                }
            }
        }
        let drawn = self.preview.drawn.take();
        if drawn != self.preview.shown {
            for (tab, visible) in [(self.preview.shown, false), (drawn, true)] {
                let Some(tab) = tab else {
                    continue;
                };
                if self.server_browser.owns(tab) {
                    self.server_browser.set_visible(tab, visible);
                } else if let Some(engine) = &self.preview.engine {
                    engine.set_visible(tab, visible);
                }
            }
            self.preview.shown = drawn;
            // The bar went with its page, and its marks: the next page starts without them.
            let page = drawn.filter(|tab| !self.server_browser.owns(*tab));
            if self.preview.find.is_some() && page.is_none() {
                self.close_page_find();
            }
        }
    }

    /// The Browser surface below the panel's tab bar.
    pub(crate) fn browser_surface(&mut self, ui: &mut Ui, body: Rect, tab: u64) {
        let ctx = ui.ctx().clone();
        let server = self.server_browser.owns(tab);
        self.preview.drawn = Some(tab);
        let failure = if server {
            self.reopen_server_tab(tab);
            self.attach_server_tab(tab, &ctx);
            self.preview.reopening.get(&tab).cloned().flatten()
        } else {
            self.preview_engine(&ctx);
            self.preview
                .engine
                .as_ref()
                .and_then(|e| e.failure.lock().ok().and_then(|f| f.clone()))
        };
        let state = self.browser_state(tab).unwrap_or_default();
        let idle = state.url.is_empty() || state.url == "about:blank";
        let chrome = Rect::from_min_size(
            Pos2::new(body.left() + 8.0, body.top()),
            Vec2::new(body.width() - 16.0, CHROME),
        );
        self.browser_drawn(ui, body, tab);
        self.preview_chrome(ui, chrome, tab, &state);
        let page = Rect::from_min_max(
            Pos2::new(body.left(), chrome.bottom() + CHROME_GAP),
            body.max,
        );
        if let Some(error) = failure.or(state.error.clone()) {
            self.close_page_find();
            if server && self.file_instead_of_page(ui, page, tab) {
                return;
            }
            centered_note(ui, page, &error);
            return;
        }
        if idle && !state.loading {
            self.close_page_find();
            self.preview_empty_state(ui, page, tab);
            return;
        }
        self.page_find_room(page);
        if server {
            self.server_page_asks(ui, page, tab);
        }
        self.preview_page(ui, page, tab, &state);
        self.page_find_bar(ui, &state);
        if server {
            self.server_tab_overlay(ui, page, tab);
        }
    }

    /// Back, forward, refresh, the address field with its "Open in my
    /// browser" button, and the loading bar.
    fn preview_chrome(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        tab: u64,
        state: &crate::preview::TabState,
    ) {
        let button = |ui: &mut Ui, x: f32, icon: &str, id: &str, enabled: bool, tooltip: &str| {
            let rect = Rect::from_min_size(Pos2::new(x, rect.center().y - 12.0), Vec2::splat(24.0));
            if enabled {
                widgets::icon_button(
                    ui,
                    rect,
                    (id, tab),
                    icon,
                    14.0,
                    theme::foreground(),
                    tooltip,
                )
                .clicked()
            } else {
                // `disabled:opacity-64`.
                theme::paint_icon(
                    ui,
                    icon,
                    rect,
                    14.0,
                    theme::alpha(theme::foreground(), 0.64 * 0.6),
                );
                false
            }
        };
        let mut x = rect.left();
        let back = button(
            ui,
            x,
            "arrow-left",
            "preview-back",
            state.can_go_back,
            "Back",
        );
        x += 26.0;
        let forward = button(
            ui,
            x,
            "arrow-right",
            "preview-forward",
            state.can_go_forward,
            "Forward",
        );
        x += 26.0;
        let idle = state.url.is_empty() || state.url == "about:blank";
        let refresh = button(
            ui,
            x,
            "refresh-cw",
            "preview-refresh",
            !idle,
            if state.loading {
                "Loading…"
            } else {
                "Refresh"
            },
        );
        x += 24.0 + 4.0;
        if self.server_browser.owns(tab) {
            if back {
                self.server_browser.back(tab);
            }
            if forward {
                self.server_browser.forward(tab);
            }
            if refresh {
                self.refresh_browser_tab(tab);
            }
        } else if let Some(engine) = &self.preview.engine {
            if back {
                engine.back(tab);
            }
            if forward {
                engine.forward(tab);
            }
            if refresh {
                if state.loading {
                    engine.stop(tab);
                } else {
                    engine.reload(tab);
                }
            }
        }

        // `InputGroup variant="ghost" className="h-7 flex-1"`.
        let field = Rect::from_min_max(Pos2::new(x, rect.top()), rect.max);
        let id = ui.id().with(("preview-address", tab));
        let focused = ui.memory(|m| m.has_focus(id));
        let hovered = ui.rect_contains_pointer(field);
        if focused || hovered {
            ui.painter().rect_filled(
                field,
                CornerRadius::same(8),
                theme::overlay(if focused { 0.06 } else { 0.04 }),
            );
        }
        let shown = if idle {
            String::new()
        } else {
            state.url.clone()
        };
        let mut text = if focused {
            self.preview
                .drafts
                .entry(tab)
                .or_insert_with(|| shown.clone())
                .clone()
        } else {
            self.preview.drafts.remove(&tab);
            shown.clone()
        };
        let submit = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        let escape = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let external = !focused && !idle;
        let text_rect = Rect::from_min_max(
            Pos2::new(field.left() + 10.0, field.top()),
            Pos2::new(
                field.right() - if external { 32.0 } else { 10.0 },
                field.bottom(),
            ),
        );
        let response = ui.put(
            text_rect,
            egui::TextEdit::singleline(&mut text)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(font(14.0, Weight::Regular))
                .text_color(theme::foreground())
                .hint_text(
                    egui::RichText::new("Search or enter URL")
                        .color(theme::muted_foreground())
                        .font(font(14.0, Weight::Regular)),
                )
                .vertical_align(egui::Align::Center),
        );
        // Focusing selects the whole address.
        if response.gained_focus()
            && let Some(mut edit) = egui::TextEdit::load_state(ui.ctx(), id)
        {
            edit.cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(text.chars().count()),
                )));
            edit.store(ui.ctx(), id);
        }
        if focused || response.has_focus() {
            self.preview.drafts.insert(tab, text.clone());
        }
        if escape {
            self.preview.drafts.remove(&tab);
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        if submit && !text.trim().is_empty() {
            // What leads nowhere stays, to be written better, and says why.
            let refused = match address::resolve(&text) {
                Some(url) if self.browser_navigate(tab, url.clone()) => None,
                Some(_) => Some("Take control of the page to go elsewhere."),
                None => Some("Only addresses of sites open here: http:// or https://."),
            };
            if let Some(refused) = refused {
                self.notify(crate::ui::toasts::Kind::Warning, refused);
            } else {
                self.preview.drafts.remove(&tab);
                ui.memory_mut(|m| m.surrender_focus(id));
            }
        }
        if external {
            let open = Rect::from_min_size(
                Pos2::new(field.right() - 26.0, field.center().y - 12.0),
                Vec2::splat(24.0),
            );
            if widgets::icon_button(
                ui,
                open,
                ("preview-external", tab),
                "external-link",
                14.0,
                if hovered {
                    theme::foreground()
                } else {
                    theme::muted_foreground()
                },
                "Open in my browser",
            )
            .clicked()
            {
                widgets::open_external(&state.url);
            }
        }

        // `preview-loading-progress`: a 2px primary bar under the row.
        let now = ui.input(|i| i.time);
        if state.loading {
            let since = *self.preview.loading_since.entry(tab).or_insert(now);
            let progress = 0.9 * (1.0 - (-(now - since) / 1.2).exp()) as f32;
            let bar = Rect::from_min_size(
                Pos2::new(rect.left() - 8.0, rect.bottom() - 2.0),
                Vec2::new((rect.width() + 16.0) * progress, 2.0),
            );
            ui.painter()
                .rect_filled(bar, CornerRadius::same(1), theme::primary());
            widgets::draw_again_in(ui.ctx(), widgets::SMALL_MOTION);
        } else {
            self.preview.loading_since.remove(&tab);
        }
    }

    /// `PreviewEmptyState`: the live local servers to open, or "No preview yet".
    fn preview_empty_state(&mut self, ui: &mut Ui, body: Rect, tab: u64) {
        self.watch_discovered_servers();
        let mut servers: Vec<(String, u64, String, String)> = self
            .discovered_servers
            .iter()
            .filter_map(|server| {
                let url = server["url"].as_str()?.to_owned();
                let host = server["host"].as_str().unwrap_or("localhost");
                let port = server["port"].as_u64()?;
                let title = server["processName"]
                    .as_str()
                    .or(server["terminal"]["processName"].as_str())
                    .filter(|n| !n.is_empty())
                    .unwrap_or("Listening")
                    .to_owned();
                Some((url, port, title, format!("{host}:{port}")))
            })
            .collect();
        // `mergeServers`: by port.
        servers.sort_by_key(|(url, ..)| {
            url::Url::parse(url)
                .ok()
                .and_then(|u| u.port_or_known_default())
        });
        servers.dedup_by(|a, b| a.3 == b.3);
        if servers.is_empty() {
            no_preview(ui, body);
            return;
        }
        // `px-5 py-8`, `max-w-xl` centered.
        let width = (body.width() - 40.0).min(576.0);
        let left = body.center().x - width / 2.0;
        let mut y = body.top() + 32.0;
        let header = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, 20.0));
        theme::paint_icon(
            ui,
            "radio-tower",
            Rect::from_min_size(Pos2::new(left, y + 2.0), Vec2::splat(16.0)),
            16.0,
            theme::muted_foreground(),
        );
        widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(left + 24.0, header.top()), header.max),
            "Local servers",
            font(14.0, Weight::Medium),
            theme::muted_foreground(),
        );
        y += 20.0 + 12.0;
        // `DiscoveryList`: rounded-xl, bordered, rows divided.
        let row_height = 12.0 + 36.0 + 12.0;
        let list = Rect::from_min_size(
            Pos2::new(left, y),
            Vec2::new(width, row_height * servers.len() as f32 + 2.0),
        );
        ui.painter().rect(
            list,
            CornerRadius::same(12),
            theme::background(),
            Stroke::new(1.0, theme::alpha(theme::border(), 0.7)),
            StrokeKind::Inside,
        );
        let mut open = None;
        for (index, (url, port, title, address)) in servers.iter().enumerate() {
            let row = Rect::from_min_size(
                Pos2::new(left + 1.0, y + 1.0 + index as f32 * row_height),
                Vec2::new(width - 2.0, row_height),
            );
            if index > 0 {
                ui.painter().rect_filled(
                    Rect::from_min_size(row.min, Vec2::new(row.width(), 1.0)),
                    0.0,
                    theme::alpha(theme::border(), 0.6),
                );
            }
            let response = ui.interact(
                row,
                ui.id().with(("preview-server", tab, index)),
                Sense::click(),
            );
            if response.hovered() {
                let rounding = CornerRadius {
                    nw: if index == 0 { 11 } else { 0 },
                    ne: if index == 0 { 11 } else { 0 },
                    sw: if index + 1 == servers.len() { 11 } else { 0 },
                    se: if index + 1 == servers.len() { 11 } else { 0 },
                };
                ui.painter()
                    .rect_filled(row, rounding, theme::alpha(theme::accent(), 0.4));
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            // `BrowserMockup` stands in for the page's favicon.
            let icon = Rect::from_min_size(
                Pos2::new(row.left() + 12.0, row.center().y - 14.0),
                Vec2::splat(28.0),
            );
            browser_mockup(ui, icon);
            let text_left = icon.right() + 12.0;
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(text_left, row.top() + 12.0),
                    Pos2::new(row.right() - 12.0, row.top() + 32.0),
                ),
                title,
                font(14.0, Weight::Medium),
                theme::foreground(),
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(text_left, row.top() + 32.0),
                    Pos2::new(row.right() - 12.0, row.top() + 48.0),
                ),
                address,
                font(12.0, Weight::Regular),
                theme::muted_foreground(),
            );
            if response.clicked() {
                open = Some((url.clone(), *port));
            }
        }
        y = list.bottom() + 12.0;
        widgets::text_in(
            ui,
            Rect::from_min_size(Pos2::new(left + 4.0, y), Vec2::new(width - 8.0, 16.0)),
            "Select a live local server to open it in this browser tab.",
            font(12.0, Weight::Regular),
            theme::muted_foreground(),
        );
        if let Some((url, port)) = open {
            self.browse_local_server(tab, url, port);
        }
    }

    /// The page: its latest frame, sized to the area (the viewport follows
    /// it), with the pointer, wheel and keys going to the page.
    fn preview_page(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        tab: u64,
        state: &crate::preview::TabState,
    ) {
        let ppp = ui.ctx().pixels_per_point();
        let width = area.width().floor().max(1.0) as u32;
        let height = area.height().floor().max(1.0) as u32;
        if self.server_browser.owns(tab) {
            self.server_browser.resize(tab, width, height);
            let pixels = (area.size() * ppp).ceil();
            self.server_browser.fit_frames(tab, pixels.into());
        } else {
            let Some(engine) = &self.preview.engine else {
                return;
            };
            engine.resize(tab, width, height, ppp);
        }
        ui.painter().rect_filled(area, 0.0, Color32::WHITE);
        self.page_view(ui, area, tab, state, PageInput::default());
    }

    /// A page's latest frame in `area`, with the pointer and keys going to
    /// the page unless `pointer` is off (the Design surface's comment mode
    /// takes them), and the wheel too when `wheel` (else it scrolls what
    /// holds the page). A CSS pixel takes `zoom` points. Returns whether the
    /// page has a frame to show.
    pub(crate) fn page_view(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        tab: u64,
        state: &crate::preview::TabState,
        PageInput {
            wheel,
            pointer,
            zoom,
        }: PageInput,
    ) -> bool {
        let ppp = ui.ctx().pixels_per_point();
        let server = self.server_browser.owns(tab);
        if self.preview.engine.is_none() && !server {
            return false;
        }
        if let Some(frame) = &state.frame {
            let entry = self.preview.textures.get(&tab).map(|(seq, _)| *seq);
            if entry != Some(state.frame_seq) {
                // The frame is shared with the texture upload, not copied.
                let image = egui::ImageData::Color(frame.clone());
                match self.preview.textures.get_mut(&tab) {
                    Some((seq, texture)) => {
                        texture.set(image, egui::TextureOptions::LINEAR);
                        *seq = state.frame_seq;
                    }
                    None => {
                        let texture = ui.ctx().load_texture(
                            format!("preview-{tab}"),
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        self.preview
                            .textures
                            .insert(tab, (state.frame_seq, texture));
                    }
                }
            }
            if let Some((_, texture)) = self.preview.textures.get(&tab) {
                let page = state.display_size.map(|(w, h)| (w * zoom, h * zoom));
                let size = drawn_size(frame.size, page, ppp);
                let min = area.min + Vec2::new(0.0, state.display_top * zoom);
                let min = (min * ppp).round() / ppp;
                ui.painter().image(
                    texture.id(),
                    Rect::from_min_size(min, size),
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }

        if !pointer {
            // Only the wheel reaches the page.
            if wheel && ui.rect_contains_pointer(area) {
                let events = ui.input(|i| i.events.clone());
                let at = ui.input(|i| i.pointer.hover_pos()).unwrap_or(area.center());
                let at = (at - area.min) / zoom;
                if let Some(engine) = self.preview.engine.as_ref().filter(|_| !server) {
                    for event in &events {
                        if let egui::Event::MouseWheel {
                            unit,
                            delta,
                            modifiers,
                            ..
                        } = event
                        {
                            let scale = match unit {
                                egui::MouseWheelUnit::Point => 1.0,
                                egui::MouseWheelUnit::Line => 40.0,
                                egui::MouseWheelUnit::Page => area.height(),
                            };
                            engine.pointer(
                                tab,
                                Pointer::Wheel {
                                    x: at.x,
                                    y: at.y,
                                    dx: -delta.x * scale / zoom,
                                    dy: -delta.y * scale / zoom,
                                },
                                modifier_bits(*modifiers),
                            );
                        }
                    }
                }
                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            }
            return state.frame.is_some();
        }
        // Input.
        let id = page_id(ui, tab);
        let response = ui.interact(area, id, Sense::click_and_drag());
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
        }
        // A page that hears no key does not take them from Pluto either.
        let listens = !server || self.server_browser.listens(tab);
        if listens && (response.clicked() || response.drag_started()) {
            response.request_focus();
        }
        if !listens {
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        let focused = ui.memory(|m| m.has_focus(id));
        if focused {
            self.preview.focused_page = Some(id);
            // An input method writes in a page too. Where the page's cursor is, nothing tells.
            let at = self.preview.pointer.filter(|at| area.contains(*at));
            let at = at.unwrap_or(area.left_bottom());
            ui.output_mut(|output| {
                output.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: area,
                    cursor_rect: Rect::from_min_size(at, Vec2::new(1.0, 20.0)),
                    should_interrupt_composition: false,
                });
            });
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }
        let now = ui.input(|i| i.time);
        let events = ui.input(|i| i.events.clone());
        let local = |pos: Pos2| ((pos.x - area.left()) / zoom, (pos.y - area.top()) / zoom);
        let bar = self.preview.surface.bar;
        let over = std::mem::take(&mut self.preview.over);
        // Whatever Pluto draws over the page keeps the presses made on it: a menu, a dialog, the
        // palette, a notice.
        let (ctx, layer, toasts) = (ui.ctx().clone(), ui.layer_id(), &self.toasts);
        let on_page = |pos: Pos2| {
            let covered = over.iter().chain(&bar).any(|over| over.contains(pos));
            let top = ctx.layer_id_at(pos).is_none_or(|top| top == layer);
            area.contains(pos) && !covered && top && !toasts.cover(pos)
        };
        let reached = response.contains_pointer();
        let local_engine = self.preview.engine.as_ref().filter(|_| !server);
        let browser = &self.server_browser;
        let pointer_to = |event: Pointer, bits: u32| match local_engine {
            Some(engine) => engine.pointer(tab, event, bits),
            None => browser.pointer(tab, event, bits),
        };
        let text_to = |text: String| match local_engine {
            Some(engine) => engine.text(tab, text),
            None => browser.text(tab, text),
        };
        let key_to = |stroke: KeyStroke| match local_engine {
            Some(engine) => engine.key(tab, stroke),
            None => browser.key(tab, stroke),
        };
        let bits_now = modifier_bits(ui.input(|i| i.modifiers));
        for event in &events {
            match event {
                egui::Event::PointerMoved(pos)
                    if (on_page(*pos) && self.preview.pressed.is_none())
                        || self.preview.pressed.is_some_and(|(t, _)| t == tab) =>
                {
                    if self.preview.pointer != Some(*pos) {
                        self.preview.pointer = Some(*pos);
                        let (x, y) = local(*pos);
                        let buttons = self.preview.pressed.map_or(0, |(_, buttons)| buttons);
                        pointer_to(Pointer::Move { x, y, buttons }, bits_now);
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                } => {
                    let name = match button {
                        egui::PointerButton::Primary => "left",
                        egui::PointerButton::Secondary => "right",
                        egui::PointerButton::Middle => "middle",
                        _ => continue,
                    };
                    let (x, y) = local(*pos);
                    let bits = modifier_bits(*modifiers);
                    let bit = button_bit(name);
                    let down = self.preview.pressed.filter(|(of, _)| *of == tab);
                    let down = down.map_or(0, |(_, buttons)| buttons);
                    if *pressed && reached && on_page(*pos) {
                        let clicks = match self.preview.last_press {
                            Some((at, last, count))
                                if now - at < 0.5 && last.distance(*pos) < 5.0 =>
                            {
                                count + 1
                            }
                            _ => 1,
                        };
                        self.preview.last_press = Some((now, *pos, clicks));
                        self.preview.pressed = Some((tab, down | bit));
                        pointer_to(
                            Pointer::Press {
                                x,
                                y,
                                button: name,
                                buttons: down | bit,
                                clicks,
                            },
                            bits,
                        );
                    } else if !*pressed && down & bit != 0 {
                        let clicks = self.preview.last_press.map_or(1, |(_, _, c)| c);
                        let left = down & !bit;
                        self.preview.pressed = (left != 0).then_some((tab, left));
                        pointer_to(
                            Pointer::Release {
                                x,
                                y,
                                button: name,
                                buttons: left,
                                clicks,
                            },
                            bits,
                        );
                    }
                }
                egui::Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } if wheel && response.hovered() => {
                    let scale = match unit {
                        egui::MouseWheelUnit::Point => 1.0,
                        egui::MouseWheelUnit::Line => 40.0,
                        egui::MouseWheelUnit::Page => area.height(),
                    };
                    let (x, y) = local(self.preview.pointer.unwrap_or(area.center()));
                    pointer_to(
                        Pointer::Wheel {
                            x,
                            y,
                            dx: -delta.x * scale / zoom,
                            dy: -delta.y * scale / zoom,
                        },
                        modifier_bits(*modifiers),
                    );
                }
                _ => {}
            }
        }
        if focused {
            for typed in keys::typed(&events, &mut self.preview.held) {
                match typed {
                    Typed::Key(stroke) => key_to(stroke),
                    Typed::Text(text) => text_to(text),
                    Typed::Leave => ui.memory_mut(|m| m.surrender_focus(id)),
                }
            }
            self.preview.held_on = Some(tab);
        }
        // The page scrolls, not the panel.
        if wheel && response.hovered() {
            ui.input_mut(|i| {
                i.smooth_scroll_delta = Vec2::ZERO;
            });
        }
        state.frame.is_some()
    }
}

/// A small browser window glyph (`BrowserMockup`): a rounded frame with
/// its title bar dots.
fn browser_mockup(ui: &Ui, rect: Rect) {
    let frame = rect.shrink2(Vec2::new(1.0, 4.0));
    ui.painter().rect(
        frame,
        CornerRadius::same(4),
        theme::alpha(theme::muted(), 0.6),
        Stroke::new(1.0, theme::border()),
        StrokeKind::Inside,
    );
    ui.painter().rect_filled(
        Rect::from_min_size(
            frame.min + Vec2::new(0.0, 5.0),
            Vec2::new(frame.width(), 1.0),
        ),
        0.0,
        theme::border(),
    );
    for i in 0..3 {
        ui.painter().circle_filled(
            Pos2::new(frame.left() + 3.5 + i as f32 * 3.0, frame.top() + 2.75),
            0.9,
            theme::muted_foreground(),
        );
    }
}

/// `Empty` with the globe, "No preview yet" and its description.
fn no_preview(ui: &Ui, body: Rect) {
    let center = body.center();
    let media = Rect::from_center_size(Pos2::new(center.x, center.y - 56.0), Vec2::splat(36.0));
    ui.painter().rect(
        media,
        CornerRadius::same(8),
        theme::card(),
        Stroke::new(1.0, theme::border()),
        StrokeKind::Inside,
    );
    theme::paint_icon(ui, "globe", media, 18.0, theme::muted_foreground());
    let title = "No preview yet";
    let title_width = widgets::text_width(ui, title, font(20.0, Weight::SemiBold));
    widgets::text_in(
        ui,
        Rect::from_min_size(
            Pos2::new(center.x - title_width / 2.0, media.bottom() + 24.0),
            Vec2::new(title_width + 1.0, 28.0),
        ),
        title,
        font(20.0, Weight::SemiBold),
        theme::foreground(),
    );
    let mut job = egui::text::LayoutJob::single_section(
        "Type a URL above, or run a dev script. Browser-ready localhost servers will show up here automatically.".to_owned(),
        widgets::format(font(14.0, Weight::Regular), theme::muted_foreground(), 20.0),
    );
    job.wrap.max_width = 384.0f32.min(body.width() - 48.0);
    job.halign = egui::Align::Center;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(
        Pos2::new(center.x, media.bottom() + 24.0 + 28.0 + 4.0),
        galley,
        theme::muted_foreground(),
    );
}

fn centered_note(ui: &Ui, area: Rect, text: &str) {
    let width = widgets::text_width(ui, text, font(14.0, Weight::Regular));
    widgets::text_in(
        ui,
        Rect::from_center_size(area.center(), Vec2::new(width + 1.0, 20.0)),
        text,
        font(14.0, Weight::Regular),
        theme::muted_foreground(),
    );
}

/// What of the owner's hands goes to a page, and how large it is drawn.
#[derive(Clone, Copy)]
pub(crate) struct PageInput {
    pub(crate) wheel: bool,
    pub(crate) pointer: bool,
    /// Points for a CSS pixel.
    pub(crate) zoom: f32,
}

impl Default for PageInput {
    fn default() -> Self {
        Self {
            wheel: true,
            pointer: true,
            zoom: 1.0,
        }
    }
}

/// How large a frame of `pixels` is drawn, in points, for a page of `page` CSS pixels: over the
/// whole page, or one texel per physical pixel, which keeps text crisp, when the two differ by a
/// rounding.
fn drawn_size(pixels: [usize; 2], page: Option<(f32, f32)>, ppp: f32) -> Vec2 {
    let native = Vec2::new(pixels[0] as f32, pixels[1] as f32) / ppp;
    let Some((width, height)) = page else {
        return native;
    };
    let page = Vec2::new(width, height);
    let gap = (page - native).abs() * ppp;
    if gap.max_elem() < 1.0 { native } else { page }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_fills_its_page_and_stays_crisp_at_the_screens_own_scale() {
        // Cast at 1x on a screen at 1.5: stretched over the page.
        let page = Some((1000.0, 600.0));
        assert_eq!(drawn_size([1000, 600], page, 1.5), Vec2::new(1000.0, 600.0));
        // At the screen's scale, one texel per pixel: 1001 points are 1501.5 pixels, and a frame
        // stretched by half a pixel would blur.
        let odd = drawn_size([1501, 900], Some((1001.0, 600.0)), 1.5);
        assert!((odd * 1.5 - Vec2::new(1501.0, 900.0)).length() < 0.01);
        assert_eq!(drawn_size([300, 200], None, 2.0), Vec2::new(150.0, 100.0));
    }
}
