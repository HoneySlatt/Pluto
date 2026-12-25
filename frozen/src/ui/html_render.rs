//! Pages agents publish with `html_render`, inline in the chat
//! (`components/chat/HtmlRenderFrame.tsx`, `HtmlRenderTimelineRow` in
//! `MessagesTimeline.tsx`, `HtmlRenderDocument` in
//! `files/BrowserDocumentFrame.tsx`).
//!
//! Upstream frames the page in a sandboxed iframe. egui has no web view,
//! so the preview browser (`crate::preview`) renders each page off screen
//! and the row draws its frames, the pointer and keys going back to the
//! page like in the Browser panel. The page loads from its signed asset URL,
//! fits its reported height, and pauses while scrolled out of view; a page
//! unseen for a while gives its tab back.
//!
//! Differences from upstream: the buttons open the page in the Design
//! surface (`crate::ui::design`, instead of a full-screen dialog) or in the
//! system browser, whose button is always in sight and not on hover only, a
//! tall page is drawn around what is seen of it only, links the page opens go to the system browser (like chat
//! links here), app shortcuts are not passed out of a focused page, and the
//! loading skeleton is the generic one (the server's outline is not drawn).

use std::collections::HashMap;

use eframe::egui::{self, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use serde_json::{Value, json};

use crate::app::App;
use crate::html_render::HtmlRender;
use crate::preview::Pointer;
use crate::theme;
use crate::ui::preview::PageInput;
use crate::ui::widgets;

/// Seconds a page may stay out of view before its tab closes.
const IDLE_CLOSE: f64 = 120.0;

/// `SKELETON_SECTION_HEIGHT`.
const SKELETON_SECTION: f32 = 264.0;

#[derive(Default)]
pub(crate) struct HtmlRenders {
    pages: HashMap<String, Page>,
}

#[derive(Default)]
struct Page {
    url: Url,
    tab: Option<u64>,
    /// Drawn this frame, and whether its tab is casting.
    drawn: bool,
    shown: bool,
    last_drawn: f64,
    /// Where it was drawn last.
    area: Option<Rect>,
}

#[derive(Default, PartialEq)]
enum Url {
    #[default]
    Unrequested,
    Pending,
    /// The signed URL, without any fragment.
    Ready(String),
    Failed,
}

/// `htmlRenderFileName`: the title without characters file systems reject.
fn file_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if "\\/:*?\"<>|".contains(c) || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let name: String = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect();
    let name = name.trim();
    format!("{}.html", if name.is_empty() { "Page" } else { name })
}

impl HtmlRenders {
    pub(crate) fn tabs(&self) -> impl Iterator<Item = u64> {
        self.pages.values().filter_map(|page| page.tab)
    }
}

/// Whether the wheel, turned by `turned` points this frame (down when negative), scrolls the page
/// inside its frame, which it does past the tallest frame there is: the conversation moves until the
/// frame's end is in view, then the page, and once it is at its own end, the conversation again.
fn scrolls_inside(turned: f32, end_in_view: bool, (top, most): (f32, f32)) -> bool {
    end_in_view && (turned < 0.0 && top < most - 1.0 || turned > 0.0 && top > 1.0)
}

impl App {
    /// Asks for a page's signed URL the first time it is needed.
    pub(crate) fn request_html_render_url(&mut self, render: &HtmlRender) {
        let id = render.attachment_id.clone();
        let page = self.html_renders.pages.entry(id.clone()).or_default();
        if page.url == Url::Unrequested {
            page.url = Url::Pending;
            self.send_request(
                format!("html-render:{id}"),
                "assets.createUrl",
                json!({"resource": {
                    "_tag": "attachment",
                    "attachmentId": id,
                    "fileName": file_name(&render.title),
                    "mimeType": "text/html",
                    "disposition": "inline",
                }}),
            );
        }
    }

    /// A page's URL: `Some(Ok)` once signed, `Some(Err)` when it could not
    /// be, `None` while waiting.
    pub(crate) fn html_render_url(&self, id: &str) -> Option<Result<String, ()>> {
        match &self.html_renders.pages.get(id)?.url {
            Url::Ready(url) => Some(Ok(url.clone())),
            Url::Failed => Some(Err(())),
            Url::Unrequested | Url::Pending => None,
        }
    }

    /// Gives the page under the pointer the wheel, turned by `wheel` points in the conversation drawn
    /// in `view`, when the page takes it. Whether it did.
    pub(crate) fn scroll_page(&self, ui: &Ui, view: Rect, wheel: f32) -> bool {
        let (Some(engine), Some(at)) = (&self.preview.engine, ui.input(|i| i.pointer.hover_pos()))
        else {
            return false;
        };
        let mut pages = self.html_renders.pages.values().filter(|page| page.shown);
        let under = pages.find_map(|page| {
            let area = page.area.filter(|area| area.contains(at))?;
            Some((page.tab?, area))
        });
        let Some((tab, area)) = under else {
            return false;
        };
        let end_in_view = area.bottom() <= view.bottom() + 1.0;
        let scroll = engine.tab(tab).map_or((0.0, 0.0), |state| state.scroll);
        let taken = scrolls_inside(wheel, end_in_view, scroll);
        if taken {
            let (Vec2 { x, y }, dx, dy) = (at - area.min, 0.0, -wheel);
            engine.pointer(tab, Pointer::Wheel { x, y, dx, dy }, 0);
        }
        taken
    }

    /// `HtmlRenderTimelineRow`: the page `px-1` inside the column.
    pub(crate) fn html_render_row(&mut self, ui: &mut Ui, render: &HtmlRender, width: f32) {
        let frame_width = (width - 8.0).max(1.0);
        let id = render.attachment_id.clone();
        let now = ui.input(|i| i.time);
        self.request_html_render_url(render);
        let state = self.html_render_tab(ui.ctx(), &id);
        let content = state.as_ref().and_then(|s| s.content_height);
        let height = render.frame_height(frame_width, content);
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let area = Rect::from_min_size(
            Pos2::new(row.left() + 4.0, row.top()),
            Vec2::new(frame_width, height),
        );
        if !ui.is_rect_visible(area) {
            return;
        }
        let in_panel = self.in_panel();
        let page = self.html_renders.pages.entry(id.clone()).or_default();
        // A fork and its source on screen together show one page: it keeps the main view's size.
        let drawn_in_main = in_panel && page.drawn;
        page.drawn = true;
        page.last_drawn = now;
        page.area = Some(area);
        let failed = page.url == Url::Failed
            || state.as_ref().is_some_and(|s| s.error.is_some())
            || self
                .preview
                .engine
                .as_ref()
                .is_some_and(|e| e.failure.lock().is_ok_and(|f| f.is_some()));
        let signed = matches!(page.url, Url::Ready(_));
        let buttons = buttons(ui, area, signed, !in_panel);
        if failed {
            self.html_render_buttons(ui, &id, &buttons);
            let text = format!("Unable to load {}", render.title);
            let text_width =
                widgets::text_width(ui, &text, theme::font(12.0, theme::Weight::Regular));
            widgets::text_in(
                ui,
                Rect::from_center_size(area.center(), Vec2::new(text_width + 1.0, 16.0)),
                &text,
                theme::font(12.0, theme::Weight::Regular),
                theme::muted_foreground(),
            );
            return;
        }
        let mut shown = false;
        if let (Some(tab), Some(state)) = (self.html_renders.pages[&id].tab, &state) {
            let ppp = ui.ctx().pixels_per_point();
            if let Some(engine) = &self.preview.engine
                && !drawn_in_main
            {
                let clip = ui.clip_rect();
                engine.resize_in_view(
                    tab,
                    (
                        area.width().floor().max(1.0) as u32,
                        area.height().floor().max(1.0) as u32,
                    ),
                    ppp,
                    (clip.top() - area.top(), clip.bottom() - area.top()),
                );
            }
            // The page keeps the frame's area clipped to the chat.
            let mut page_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(area)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            page_ui.set_clip_rect(area.intersect(ui.clip_rect()));
            self.page_link_card(&mut page_ui, area, tab);
            // Shown once the page reported its height, like upstream's
            // `ready` on the frame's first size message.
            self.preview
                .over
                .extend(buttons.iter().filter(|b| b.shown).map(|b| b.rect));
            // The wheel comes by `scroll_page`.
            let input = PageInput {
                wheel: false,
                ..PageInput::default()
            };
            shown = self.page_view(&mut page_ui, area, tab, state, input)
                && state.content_height.is_some();
        }
        if !shown {
            // The frame stays clear until the page is ready.
            ui.painter().rect_filled(area, 0.0, theme::background());
            skeleton(ui, area, now);
            self.html_render_buttons(ui, &id, &buttons);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        self.html_render_buttons(ui, &id, &buttons);
    }

    /// Opens the page elsewhere (`variant="glass"` buttons at `end-2 top-2`).
    fn html_render_buttons(&mut self, ui: &mut Ui, id: &str, buttons: &[Button]) {
        for Button { open, rect, shown } in buttons {
            let (icon, tip) = match open {
                Open::Browser => ("external-link", "Open in my browser"),
                Open::Design => ("palette", "Open in Design"),
            };
            if *shown {
                ui.painter().rect(
                    *rect,
                    CornerRadius::same(6),
                    theme::alpha(theme::popover(), 0.9),
                    Stroke::new(1.0, theme::border()),
                    StrokeKind::Inside,
                );
            }
            let salt = ("html-render-open", icon, id);
            let response = widgets::icon_button_while(*shown, ui, *rect, salt, icon, 14.0, tip);
            if !response.clicked() {
                continue;
            }
            match open {
                Open::Design => self.open_design(Some(id.to_owned())),
                Open::Browser => {
                    if let Some(Ok(url)) = self.html_render_url(id) {
                        widgets::open_external(&url);
                    }
                }
            }
        }
    }

    /// The page's tab state, opening its tab once its URL is known.
    fn html_render_tab(
        &mut self,
        ctx: &egui::Context,
        id: &str,
    ) -> Option<crate::preview::TabState> {
        let page = self.html_renders.pages.get(id)?;
        if let Some(tab) = page.tab {
            return self.preview.engine.as_ref().and_then(|e| e.tab(tab));
        }
        let Url::Ready(url) = &page.url else {
            return None;
        };
        let url = url.clone();
        self.preview.next_tab += 1;
        let tab = self.preview.next_tab;
        self.preview_engine(ctx).open_render(tab, url);
        if let Some(page) = self.html_renders.pages.get_mut(id) {
            page.tab = Some(tab);
            page.shown = true;
        }
        None
    }

    /// A page's signed URL.
    pub(crate) fn html_render_url_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        let Some(id) = key.strip_prefix("html-render:") else {
            return false;
        };
        let base = url::Url::parse(self.connect.server.trim()).ok();
        let url = result.as_ref().ok().and_then(|r| {
            let relative = r["relativeUrl"].as_str()?;
            base?.join(relative).ok()
        });
        if let Some(page) = self.html_renders.pages.get_mut(id) {
            page.url = match url {
                // A fragment would carry a theme the page no longer takes.
                Some(mut url) => {
                    url.set_fragment(None);
                    Url::Ready(url.to_string())
                }
                None => Url::Failed,
            };
        }
        true
    }

    /// Pauses pages scrolled out of view and closes those unseen for a
    /// while; called once a frame after the chat drew.
    pub(crate) fn html_renders_end_frame(&mut self, now: f64) {
        let Some(engine) = &self.preview.engine else {
            for page in self.html_renders.pages.values_mut() {
                page.drawn = false;
            }
            return;
        };
        let mut closed = Vec::new();
        for page in self.html_renders.pages.values_mut() {
            let Some(tab) = page.tab else {
                page.drawn = false;
                continue;
            };
            if page.drawn != page.shown {
                engine.set_visible(tab, page.drawn);
                page.shown = page.drawn;
            }
            if !page.drawn && now - page.last_drawn > IDLE_CLOSE {
                engine.close(tab);
                closed.push(tab);
                page.tab = None;
            }
            page.drawn = false;
        }
        for tab in closed {
            self.preview.forget(tab);
        }
    }
}

/// Where a page opens from the chat.
#[derive(Clone, Copy)]
enum Open {
    Browser,
    Design,
}

struct Button {
    open: Open,
    rect: Rect,
    /// Drawn; else it waits for the pointer or the keyboard.
    shown: bool,
}

/// The buttons of a page in `area`, at the top of the part of it that is seen. The owner's browser,
/// which shows a page that this client draws badly, is always in sight once the page has an
/// address; the Design surface, which shows the main thread's pages, comes with the pointer.
fn buttons(ui: &Ui, area: Rect, signed: bool, design: bool) -> Vec<Button> {
    let hovered = ui.rect_contains_pointer(area);
    let browser = signed.then_some((Open::Browser, true));
    let design = design.then_some((Open::Design, hovered));
    let seen = ui.clip_rect().top().max(area.top()) + 8.0;
    let top = seen.min(area.bottom() - 32.0).max(area.top() + 8.0);
    let places = browser.into_iter().chain(design).enumerate();
    places
        .map(|(at, (open, shown))| {
            let right = area.right() - 8.0 - 28.0 * at as f32;
            let rect = Rect::from_min_size(Pos2::new(right - 24.0, top), Vec2::splat(24.0));
            Button { open, rect, shown }
        })
        .collect()
}

/// `HtmlRenderSkeleton` without an outline: a heading, a line of text and a
/// chart-sized block, repeated to fill the frame, pulsing.
fn skeleton(ui: &Ui, area: Rect, now: f64) {
    // `animate-skeleton`: a 2s pulse.
    let pulse = 0.5 + 0.5 * ((now * std::f64::consts::PI).cos() as f32).abs();
    let color = theme::alpha(theme::foreground(), 0.04 + 0.04 * pulse);
    let painter = ui.painter_at(area);
    let mut y = area.top() + 4.0;
    while y < area.bottom() {
        let bar = |y: f32, fraction: f32, height: f32| {
            Rect::from_min_size(
                Pos2::new(area.left(), y),
                Vec2::new(area.width() * fraction, height),
            )
        };
        painter.rect_filled(bar(y, 0.4, 16.0), CornerRadius::same(4), color);
        painter.rect_filled(bar(y + 24.0, 0.6, 12.0), CornerRadius::same(4), color);
        painter.rect_filled(bar(y + 44.0, 1.0, 160.0), CornerRadius::same(12), color);
        y += SKELETON_SECTION;
    }
}
