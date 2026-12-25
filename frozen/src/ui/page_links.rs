//! The address that an agent's page or an MCP app asked to open, shown before it opens (ADR-0106):
//! it can carry what the page shows, and lead where the owner does not expect.

use eframe::egui::{
    self, CornerRadius, Id, Key, Modifiers, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2,
};

use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::widgets;

const WIDTH: f32 = 420.0;
const PADDING: f32 = 16.0;
const BUTTON: f32 = 28.0;
/// The rows of the address that are shown; its host, which decides, is in the title.
const ROWS: usize = 6;
/// How long the card is shown before its button opens the address, in seconds: the page chose where
/// it was clicked, and a second click there is not an answer.
const ARMED: f64 = 0.5;

/// The host that `url` leads to: what follows an `@`, not the name written before it.
fn host(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

impl App {
    /// Shows, over a page drawn in `area`, the last address it asked to go to, until the owner opens
    /// it or not. Called before the page reads the keys: Escape is the card's.
    pub(crate) fn page_link_card(&mut self, ui: &mut Ui, area: Rect, tab: u64) {
        let asked = self.preview.engine.as_ref().and_then(|engine| {
            let links = engine.take_links(tab);
            links.into_iter().next_back()
        });
        let now = ui.input(|i| i.time);
        if let Some(url) = asked {
            self.preview.links.insert(tab, (url, now));
        }
        let Some((url, since)) = self.preview.links.get(&tab).cloned() else {
            return;
        };
        let Some(host) = host(&url) else {
            self.preview.links.remove(&tab);
            return;
        };
        let screen = ui.ctx().content_rect().shrink(8.0);
        let width = WIDTH.min(screen.width());
        let wide = width - 2.0 * PADDING;
        let title = widgets::galley(
            ui,
            &format!("Open {host} in your browser?"),
            font(14.0, Weight::Medium),
            theme::foreground(),
            20.0,
            wide,
        );
        let mut job = egui::text::LayoutJob::single_section(
            url.clone(),
            widgets::format(font(12.0, Weight::Regular), theme::muted_foreground(), 17.0),
        );
        job.wrap.max_width = wide;
        job.wrap.max_rows = ROWS;
        job.wrap.break_anywhere = true;
        job.wrap.overflow_character = Some('…');
        let address = ui.fonts_mut(|f| f.layout_job(job));
        let height = PADDING + title.size().y + 8.0 + address.size().y + 14.0 + BUTTON + PADDING;
        let shown = area.intersect(ui.clip_rect()).intersect(screen);
        let at = Rect::from_center_size(shown.center(), Vec2::new(width, height));
        let inside = (screen.max - at.size()).max(screen.min);
        let rect = Rect::from_min_size(at.min.clamp(screen.min, inside).round(), at.size());
        self.preview.over.push(rect);
        let mut answer =
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape).then_some(false));
        let layer = Id::new(("page-link", tab));
        egui::Area::new(layer)
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                let _ = ui.allocate_rect(rect, egui::Sense::click());
                let (corners, border) = (CornerRadius::same(12), Stroke::new(1.0, theme::border()));
                let inside = StrokeKind::Inside;
                ui.painter()
                    .rect(rect, corners, theme::popover(), border, inside);
                let mut y = rect.top() + PADDING;
                for (text, gap) in [(title, 8.0), (address, 14.0)] {
                    let height = text.size().y;
                    let at = Pos2::new(rect.left() + PADDING, y);
                    ui.painter().galley(at, text, theme::foreground());
                    y += height + gap;
                }
                let button = |right: f32, width: f32| {
                    Rect::from_min_size(Pos2::new(right - width, y), Vec2::new(width, BUTTON))
                };
                let open = button(rect.right() - PADDING, 72.0);
                let cancel = widgets::outline_button_width(ui, false, "Cancel");
                let cancel = button(open.left() - 8.0, cancel);
                let wait = since + ARMED - now;
                if wait > 0.0 {
                    let wait = std::time::Duration::from_secs_f64(wait);
                    ui.ctx().request_repaint_after(wait);
                }
                let id = ("page-link-open", tab);
                if widgets::primary_button(ui, open, id, "Open", wait <= 0.0).clicked() {
                    answer = Some(true);
                }
                let corners = CornerRadius::same(8);
                let id = ("page-link-cancel", tab);
                if widgets::outline_button(ui, cancel, id, None, "Cancel", corners).clicked() {
                    answer = Some(false);
                }
            });
        if let Some(open) = answer {
            self.preview.links.remove(&tab);
            if open {
                widgets::open_external(&url);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_that_decides_is_named() {
        let named = |url| host(url);
        assert_eq!(
            named("https://github.com@evil.example/login").as_deref(),
            Some("evil.example")
        );
        assert_eq!(
            named("http://localhost:5173/a").as_deref(),
            Some("localhost:5173")
        );
        // A name written in another alphabet is shown as the network has it.
        assert_eq!(
            named("https://аpple.com/").as_deref(),
            Some("xn--pple-43d.com")
        );
        assert_eq!(named("mailto:a@b.example"), None);
    }
}
