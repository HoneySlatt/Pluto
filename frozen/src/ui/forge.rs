//! What the pages of a forge have in common, whatever they are about: its people, its labels, its
//! times, the text and the comments left there, the tabs of a page, what stands for what is not
//! read yet, and why it could not be.
//!
//! A page is drawn with a `Reader`, and does afterwards what the `Reader` heard (`Wish`): nothing
//! here opens a page, and only the forge's own images are fetched without a click (ADR-0096).

mod comments;
mod parts;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use chrono::{DateTime, Utc};
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use pluto_core::forge::{Body, Images, Label, Person, Reaction, breaks_lines};
use url::Url;

use crate::highlight::Highlighter;
use crate::theme::{self, Weight, font};
use crate::ui::attachments::{self, Fetch, MediaState, Turn};
use crate::ui::emoji;
use crate::ui::markdown::{Markdown, Strangers};
use crate::ui::media;
use crate::ui::settings_parts::{show_focus, told};
use crate::ui::widgets;

pub(crate) use comments::{Card, Folds, Listing, framed, guess};
pub(crate) use parts::{Blank, Notice, bars, ghost_button, ghost_width, nothing, section};

pub(crate) const AMBER: Color32 = Color32::from_rgb(0xff, 0xb9, 0x00);
/// The height of a line of 12 pixel text.
pub(crate) const SMALL: f32 = 16.0;

/// The page of a forge that something is on.
pub(crate) struct Origin {
    pub provider: String,
    pub address: String,
    images: Option<Arc<Images>>,
}

impl Origin {
    pub(crate) fn new(provider: &str, address: &str) -> Self {
        Self {
            provider: provider.to_owned(),
            address: address.to_owned(),
            images: Images::of(provider, address).map(Arc::new),
        }
    }
}

/// What the reader of a page asked of it.
pub(crate) enum Wish {
    /// An address, for the browser.
    Open(String),
    /// An image, whole.
    Show(media::Source, Arc<image::RgbaImage>),
    /// The menu of an image.
    ImageMenu(media::Source, Pos2),
}

/// Draws what a page holds, and hears what is asked of it.
pub(crate) struct Reader<'a> {
    pub highlighter: &'a mut Highlighter,
    pub origin: &'a Origin,
    pub now: DateTime<Utc>,
    pub wishes: Vec<Wish>,
}

/// "5m ago", "now"; empty for what is no time.
pub(crate) fn ago(iso: &str, now: DateTime<Utc>) -> String {
    let time = widgets::relative_time(iso, now);
    match time.as_str() {
        "" | "now" => time,
        _ => format!("{time} ago"),
    }
}

/// Places things on one line, from the left, as long as there is room.
pub(crate) struct Line {
    pub x: f32,
    pub right: f32,
    middle: f32,
}

impl Line {
    pub(crate) fn new(rect: Rect) -> Self {
        Self {
            x: rect.left(),
            right: rect.right(),
            middle: rect.center().y,
        }
    }

    /// The next `width` points, less when they are not there; `None` when there are none.
    pub(crate) fn take(&mut self, width: f32, height: f32, gap: f32) -> Option<Rect> {
        let width = width.min(self.right - self.x);
        if width < 4.0 {
            return None;
        }
        let min = Pos2::new(self.x, (self.middle - height / 2.0).round());
        self.x += width + gap;
        Some(Rect::from_min_size(min, Vec2::new(width, height)))
    }

    /// The last `width` points, when they are there.
    pub(crate) fn take_right(&mut self, width: f32, height: f32, gap: f32) -> Option<Rect> {
        if self.right - self.x < width {
            return None;
        }
        self.right -= width;
        let min = Pos2::new(self.right, (self.middle - height / 2.0).round());
        self.right -= gap;
        Some(Rect::from_min_size(min, Vec2::new(width, height)))
    }

    pub(crate) fn icon(&mut self, ui: &Ui, icon: &str, size: f32, color: Color32, gap: f32) {
        if self.right - self.x >= size
            && let Some(rect) = self.take(size, size, gap)
        {
            paint_icon(ui, icon, rect, color);
        }
    }

    /// A text, whole in a tip when it is cut; the place it takes.
    pub(crate) fn text(
        &mut self,
        ui: &Ui,
        text: &str,
        font: FontId,
        color: Color32,
        gap: f32,
    ) -> Option<Rect> {
        let line = widgets::line_height_for(font.size);
        let whole = widgets::text_width(ui, text, font.clone()).ceil();
        let rect = self.take(whole, line, gap)?;
        let id = ui
            .id()
            .with(("told", self.x.to_bits(), rect.top().to_bits()));
        told(ui, rect, id, text, font, color, None);
        Some(rect)
    }
}

/// An icon of the application's, or of the whole Lucide catalog for those only a forge needs.
pub(crate) fn paint_icon(ui: &Ui, icon: &str, rect: Rect, color: Color32) {
    match icon {
        "git-pull-request" | "octagon-x" | "circle-slash" | "tag" | "list-filter" => {
            crate::ui::lucide::paint(ui, rect, icon, color);
        }
        _ => theme::paint_icon(ui, icon, rect, rect.width(), color),
    }
}

/// Marks what is at `response` as a link, with where it goes.
pub(crate) fn link(ui: &Ui, response: Response, name: &str, address: &str) -> bool {
    let kind = egui::WidgetType::Link;
    response.widget_info(|| egui::WidgetInfo::labeled(kind, ui.is_enabled(), name));
    show_focus(ui, &response, response.rect, 4);
    let clicked = response.clicked();
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(address);
    clicked
}

impl Reader<'_> {
    pub(crate) fn wish(&mut self, address: &str) {
        self.wishes.push(Wish::Open(address.to_owned()));
    }

    /// A stranger's text, in the column that starts at the cursor.
    pub(crate) fn body(&mut self, ui: &mut Ui, id: Id, body: &Body, width: f32) {
        let mut markdown = Markdown::new(self.highlighter, id);
        markdown.strangers = Some(Strangers::new(self.origin.images.clone()));
        markdown.line_breaks = breaks_lines(&self.origin.provider);
        markdown.show_body(ui, body, width);
        let link = markdown.strangers.and_then(|text| text.opened_link);
        self.wishes.extend(link.map(Wish::Open));
        let shown = markdown.opened_media;
        self.wishes
            .extend(shown.map(|(source, image)| Wish::Show(source, image)));
        let menu = markdown.media_menu;
        self.wishes
            .extend(menu.map(|(source, at)| Wish::ImageMenu(source, at)));
    }

    /// Someone's picture in a circle, or the first letter of their name. The forge's own loads by
    /// itself; another site's waits for a click, and says whose it is.
    pub(crate) fn avatar(&mut self, ui: &mut Ui, rect: Rect, id: Id, person: Option<&Person>) {
        let address = person.and_then(|person| person.avatar_url.as_deref());
        let url = address.and_then(|address| match &self.origin.images {
            Some(images) => images.address(address),
            None => pluto_core::media::remote_image_url(address),
        });
        let round = CornerRadius::same((rect.width() / 2.0).round() as u8);
        let mut key = String::new();
        let mut state = None;
        if let Some(url) = &url {
            key = format!("avatar:{url}");
            state = attachments::media_state(&key);
            let images = self.origin.images.as_ref();
            let own = images.filter(|images| images.own(url));
            if state.is_none()
                && let Some(images) = own
                && ui.is_rect_visible(rect)
                && let Some(turn) = Turn::take()
            {
                let fetch = Fetch::Forge(images.clone(), turn);
                attachments::load_direct(&key, url.as_str(), fetch, ui.ctx());
            } else if (state.is_none() && own.is_none())
                || matches!(state, Some(MediaState::Refused))
            {
                self.foreign_avatar(ui, rect, id, &key, url);
            }
        }
        if let Some(MediaState::Ready(image)) = state {
            attachments::paint_cover(ui, rect, &key, &image, round);
            return;
        }
        let name = person.map_or("ghost", |person| &person.login);
        let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
        ui.painter().rect_filled(rect, round, theme::muted());
        let border = Stroke::new(1.0, theme::alpha(theme::border(), 0.8));
        ui.painter()
            .rect_stroke(rect, round, border, StrokeKind::Inside);
        let small = font((rect.width() * 0.56).round(), Weight::Medium);
        let muted = theme::muted_foreground();
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            initial,
            small,
            muted,
        );
    }

    /// What loads a picture that another site than the forge holds.
    fn foreign_avatar(&mut self, ui: &mut Ui, rect: Rect, id: Id, key: &str, url: &Url) {
        let host = url.host_str().unwrap_or_default();
        let name = format!("Load the picture from {host}");
        let response = ui.interact(rect, id.with("avatar"), Sense::click());
        widgets::name_button(&response, &name);
        show_focus(ui, &response, rect, (rect.width() / 2.0) as u8);
        if response.on_hover_text(name).clicked() {
            attachments::load_direct(key, url.as_str(), Fetch::Clicked, ui.ctx());
        }
    }

    /// Someone's picture and name, which leads to their page when they have one.
    pub(crate) fn person(
        &mut self,
        ui: &mut Ui,
        line: &mut Line,
        id: Id,
        person: Option<&Person>,
        name: (FontId, Color32),
    ) {
        if let Some(rect) = line.take(16.0, 16.0, 6.0) {
            self.avatar(ui, rect, id, person);
        }
        let login = person.map_or("ghost", |person| &person.login);
        let (font, color) = name;
        let whole = widgets::text_width(ui, login, font.clone()).ceil();
        let height = widgets::line_height_for(font.size);
        let Some(rect) = line.take(whole, height, 6.0) else {
            return;
        };
        let page = person.and_then(|p| p.page(&self.origin.provider, &self.origin.address));
        let mut color = color;
        if let Some(page) = page {
            let response = ui.interact(rect, id.with("person"), Sense::click());
            if response.hovered() {
                color = theme::foreground();
            }
            if link(ui, response, login, &page) {
                self.wish(&page);
            }
        } else if let Some(person) = person {
            let tip = person.full();
            ui.interact(rect, id.with("person"), Sense::hover())
                .on_hover_text(tip);
        }
        widgets::text_in(ui, rect, login, font, color);
        if person.is_some_and(|person| person.bot)
            && let Some(rect) = line.take(24.0, 14.0, 6.0)
        {
            badge(ui, rect, "bot", theme::muted_foreground());
        }
    }

    /// How long ago something was, and when exactly on hover.
    pub(crate) fn time(&self, ui: &Ui, line: &mut Line, before: &str, iso: &str, font: FontId) {
        let time = ago(iso, self.now);
        if time.is_empty() {
            return;
        }
        let text = format!("{before}{time}");
        let muted = theme::muted_foreground();
        let whole = widgets::text_width(ui, &text, font.clone()).ceil();
        let height = widgets::line_height_for(font.size);
        let Some(rect) = line.take(whole, height, 6.0) else {
            return;
        };
        let id = ui
            .id()
            .with(("time", rect.left().to_bits(), rect.top().to_bits()));
        let exact = widgets::timestamp_tooltip(iso);
        told(ui, rect, id, &text, font, muted, Some(&exact));
    }

    /// The reactions to something, each with who gave it.
    pub(crate) fn reactions(&self, ui: &mut Ui, left: f32, width: f32, reactions: &[Reaction]) {
        if reactions.is_empty() {
            return;
        }
        let small = font(12.0, Weight::Medium);
        let mut at = Pos2::new(left, ui.cursor().top());
        for (index, reaction) in reactions.iter().enumerate() {
            let count = reaction.count.to_string();
            let shown = widgets::text_width(ui, &reaction.shown, small.clone());
            let own = 8.0 + shown + 6.0 + widgets::text_width(ui, &count, small.clone()) + 8.0;
            if at.x + own > left + width && at.x > left {
                at = Pos2::new(left, at.y + 28.0);
            }
            let chip = Rect::from_min_size(at, Vec2::new(own.min(width), 24.0));
            let border = Stroke::new(1.0, theme::alpha(theme::border(), 0.8));
            ui.painter().rect(
                chip,
                CornerRadius::same(12),
                theme::alpha(theme::muted(), 0.5),
                border,
                StrokeKind::Inside,
            );
            let mut line = Line::new(chip.shrink2(Vec2::new(8.0, 0.0)));
            let muted = theme::muted_foreground();
            match emoji::first_emoji(&reaction.shown) {
                Some(emoji) if emoji == reaction.shown => {
                    let center = Pos2::new(line.x + shown / 2.0, chip.center().y);
                    emoji::paint(ui, center, 12.0, &emoji);
                    line.x += shown + 6.0;
                }
                _ => {
                    line.text(ui, &reaction.shown, small.clone(), theme::foreground(), 6.0);
                }
            }
            line.text(ui, &count, small.clone(), muted, 0.0);
            let people = &reaction.people;
            if !people.is_empty() {
                let mut who = people
                    .iter()
                    .take(20)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                let more = reaction.count.saturating_sub(people.len().min(20) as u64);
                if more > 0 {
                    who.push_str(&format!(" and {more} more"));
                }
                let id = ui.id().with(("reaction", at.y.to_bits(), index));
                ui.interact(chip, id, Sense::hover()).on_hover_text(who);
            }
            at.x += own + 4.0;
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(
            Pos2::new(left, ui.cursor().top()),
            Vec2::new(width, at.y + 24.0 - ui.cursor().top()),
        ));
    }
}

/// How wide a label is, for `label` to draw it.
pub(crate) fn label_width(ui: &Ui, name: &str) -> f32 {
    (widgets::text_width(ui, name, font(10.0, Weight::Medium)) + 8.0).min(168.0)
}

/// A label of the repository's in its color, `name` being its own or "its own +2".
pub(crate) fn label(ui: &Ui, chip: Rect, id: Id, label: &Label, name: &str) {
    let (fill, color) = match label.color {
        Some([r, g, b]) => {
            let own = Color32::from_rgb(r, g, b);
            let readable = theme::mix(own, theme::foreground(), 0.55);
            (theme::alpha(own, 0.12), readable)
        }
        None => (theme::muted(), theme::foreground()),
    };
    ui.painter().rect_filled(chip, CornerRadius::same(4), fill);
    let inner = Rect::from_min_max(Pos2::new(chip.left() + 4.0, chip.top()), chip.max);
    let small = font(10.0, Weight::Medium);
    told(
        ui,
        inner,
        id,
        name,
        small,
        color,
        label.description.as_deref(),
    );
}

/// A word in a rounded frame of its own color, whole in a tip when it is cut.
pub(crate) fn badge(ui: &Ui, rect: Rect, word: &str, color: Color32) {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), theme::alpha(color, 0.12));
    let small = font(10.0, Weight::Medium);
    let width = widgets::text_width(ui, word, small.clone()).min(rect.width() - 8.0);
    let left = rect.center().x - width / 2.0;
    let inner = Rect::from_min_size(Pos2::new(left, rect.top()), Vec2::new(width, rect.height()));
    let id = ui
        .id()
        .with(("badge", rect.left().to_bits(), rect.top().to_bits()));
    told(ui, inner, id, word, small, color, None);
}

pub(crate) fn badge_width(ui: &Ui, word: &str) -> f32 {
    widgets::text_width(ui, word, font(10.0, Weight::Medium)) + 12.0
}
