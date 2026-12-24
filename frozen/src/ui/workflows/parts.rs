//! What the page's views are drawn with: a column of text from the top down, the marks of a
//! workflow and of what it touched, and the page that has nothing to show.

use std::sync::Arc;

use eframe::egui::{
    Align, AsIdSalt, Color32, CornerRadius, FontId, Galley, Id, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use pluto_core::workflows::{Item, Reference, Tone};

use super::text;
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::markdown::Markdown;
use crate::ui::settings_parts::{BUTTON, Button, Look, show_focus};
use crate::ui::widgets;

/// A text is drawn up to here: what a workflow hands over has no limit, and laying it out does.
const LONGEST: usize = 20_000;
const CHIP: f32 = 24.0;
/// The colours of the workflows' letters: the fill, which is faint, and the letters themselves.
const COLOURS: [(Color32, Color32); 5] = [
    (
        Color32::from_rgb(0, 166, 244),
        Color32::from_rgb(116, 212, 255),
    ),
    (
        Color32::from_rgb(142, 81, 255),
        Color32::from_rgb(196, 180, 255),
    ),
    (
        Color32::from_rgb(254, 154, 0),
        Color32::from_rgb(255, 210, 48),
    ),
    (theme::EMERALD_500, theme::EMERALD_300),
    (
        Color32::from_rgb(255, 32, 86),
        Color32::from_rgb(255, 161, 173),
    ),
];

pub(super) fn tone_colour(tone: Tone) -> Color32 {
    match tone {
        Tone::Input => theme::warning_foreground(),
        Tone::Failed => theme::error_foreground(),
        Tone::Working => theme::BLUE_400,
        Tone::Quiet => theme::muted_foreground(),
        Tone::Done => theme::EMERALD_500,
    }
}

/// Text in at most `rows` lines.
pub(super) fn lines(
    ui: &Ui,
    text: &str,
    font: FontId,
    colour: Color32,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    aligned(ui, text, font, colour, width, rows, Align::LEFT)
}

/// [`lines`], each at its left, or centred on where the text is painted.
fn aligned(
    ui: &Ui,
    text: &str,
    font: FontId,
    colour: Color32,
    width: f32,
    rows: usize,
    align: Align,
) -> Arc<Galley> {
    let line = widgets::line_height_for(font.size);
    let end = text.char_indices().nth(LONGEST).map(|(at, _)| at);
    let mut job = eframe::egui::text::LayoutJob::default();
    let text = &text[..end.unwrap_or(text.len())];
    job.append(text, 0.0, widgets::format(font.clone(), colour, line));
    if end.is_some() {
        job.append("\u{2026}", 0.0, widgets::format(font, colour, line));
    }
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = rows;
    job.halign = align;
    widgets::center_rows(ui.fonts_mut(|fonts| fonts.layout_job(job)))
}

/// Texts and controls one under the other.
pub(super) struct Column {
    pub left: f32,
    pub width: f32,
    pub y: f32,
}

impl Column {
    pub fn new(left: f32, y: f32, width: f32) -> Self {
        Self {
            left,
            width: width.max(80.0),
            y,
        }
    }

    pub fn at(&self) -> Pos2 {
        Pos2::new(self.left, self.y)
    }

    pub fn right(&self) -> f32 {
        self.left + self.width
    }

    /// A row `height` high, which the column goes past.
    pub fn row(&mut self, height: f32) -> Rect {
        let row = Rect::from_min_size(self.at(), Vec2::new(self.width, height));
        self.y += height;
        row
    }

    /// Text to read, and to select.
    pub fn text(&mut self, ui: &Ui, id: impl AsIdSalt, text: &str, font: FontId, colour: Color32) {
        let galley = lines(ui, text, font, colour, self.width, usize::MAX);
        let height = galley.size().y;
        widgets::selectable_galley(ui, ui.id().with(id), self.at(), galley, colour);
        self.y += height;
    }

    /// A line of small print.
    pub fn small(&mut self, ui: &Ui, id: impl AsIdSalt, text: &str) {
        let colour = theme::muted_foreground();
        self.text(ui, id, text, font(12.0, Weight::Regular), colour);
    }

    /// Names with their values, or the values alone when none has a name.
    pub fn facts(&mut self, ui: &Ui, id: impl AsIdSalt, facts: &[(Option<String>, String)]) {
        let id = ui.id().with(id);
        let regular = font(14.0, Weight::Regular);
        let names = facts.iter().filter_map(|(name, _)| name.as_deref());
        let widest = names.map(|name| widgets::text_width(ui, name, regular.clone()));
        let widest = widest.fold(0.0, f32::max).min(self.width * 0.4).ceil();
        let aside = if widest > 0.0 { widest + 16.0 } else { 0.0 };
        for (index, (name, value)) in facts.iter().enumerate() {
            if index > 0 {
                self.y += 6.0;
            }
            if let Some(name) = name {
                let place = Rect::from_min_size(self.at(), Vec2::new(widest + 1.0, 20.0));
                let muted = theme::muted_foreground();
                widgets::text_in(ui, place, name, regular.clone(), muted);
            }
            let mut values = Self::new(self.left + aside, self.y, self.width - aside);
            let colour = theme::foreground();
            values.text(ui, (id, index), value, regular.clone(), colour);
            self.y = values.y;
        }
    }

    pub fn line(&mut self, ui: &Ui) {
        crate::ui::settings_parts::hairline(ui, self.left, self.right(), self.y);
        self.y += 1.0;
    }
}

/// The cap of a key, from `left`, centred on `middle`. Returns its width.
pub(super) fn key_cap(ui: &Ui, left: f32, middle: f32, key: &str) -> f32 {
    let label = font(11.0, Weight::Medium);
    let words = widgets::text_width(ui, key, label.clone());
    let width = (words + 8.0).max(18.0).ceil();
    let cap = Rect::from_min_size(Pos2::new(left, middle - 9.0), Vec2::new(width, 18.0));
    ui.painter()
        .rect_filled(cap, CornerRadius::same(4), theme::overlay(0.08));
    let words = Rect::from_center_size(cap.center(), Vec2::new(words + 1.0, 18.0));
    widgets::text_in(ui, words, key, label, theme::muted_foreground());
    width
}

/// The letters of a workflow, in its colour.
pub(super) fn workflow_mark(ui: &Ui, left_top: Pos2, workflow: &str) {
    let (fill, colour) = COLOURS[text::colour(workflow, COLOURS.len())];
    let mark = Rect::from_min_size(left_top, Vec2::splat(16.0));
    ui.painter()
        .rect_filled(mark, CornerRadius::same(4), theme::alpha(fill, 0.15));
    let letters = text::letters(workflow);
    let bold = font(8.0, Weight::SemiBold);
    let width = widgets::text_width(ui, &letters, bold.clone());
    let place = Rect::from_center_size(mark.center(), Vec2::new(width + 1.0, 16.0));
    widgets::text_in(ui, place, &letters, bold, colour);
}

/// "just now", "5m ago".
pub(super) fn ago(iso: &str, now: chrono::DateTime<chrono::Utc>) -> String {
    match widgets::relative_time(iso, now).as_str() {
        "" => "at an unknown time".into(),
        "now" => "just now".into(),
        time => format!("{time} ago"),
    }
}

/// Where something linked to a run opens.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    Thread(String),
    Web(String),
    Nowhere,
}

/// Something linked to a run, as a small control.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Linked {
    pub icon: &'static str,
    pub label: String,
    /// What it is whole.
    pub about: String,
    pub target: Target,
}

impl Linked {
    pub fn of(reference: &Reference) -> Self {
        let target = match (reference.thread(), &reference.url) {
            (Some(thread), _) => Target::Thread(thread.to_owned()),
            (None, Some(url)) => Target::Web(url.clone()),
            (None, None) => Target::Nowhere,
        };
        let state = reference.state.as_deref();
        let label = reference.label();
        let title = if reference.title.is_empty() {
            &label
        } else {
            &reference.title
        };
        Self {
            icon: item_icon(reference.item()),
            about: state.map_or(title.clone(), |state| format!("{title} \u{b7} {state}")),
            label: match state {
                Some(state) => format!("{label} \u{b7} {state}"),
                None => label,
            },
            target,
        }
    }
}

pub(super) fn item_icon(item: Item) -> &'static str {
    match item {
        Item::Issue => "circle-dot",
        Item::PullRequest => "git-pull-request-arrow",
        Item::Thread => "bot",
        Item::Other => "external-link",
    }
}

/// The controls of `links`, in as many lines as they take, with the key that opens the first after
/// it when `key` says so. Returns what was clicked.
pub(super) fn linked(
    ui: &Ui,
    column: &mut Column,
    id: impl AsIdSalt,
    links: &[Linked],
    key: bool,
) -> Option<Target> {
    let id = ui.id().with(id);
    let mut clicked = None;
    let mut left = column.left;
    let mut keyed = !key;
    for (index, link) in links.iter().enumerate() {
        let regular = font(12.0, Weight::Regular);
        let words = widgets::text_width(ui, &link.label, regular.clone());
        let words = words.min(240.0).min(column.width - 34.0);
        let width = (words + 34.0).ceil();
        if left > column.left && left + width > column.right() {
            left = column.left;
            column.y += CHIP + 6.0;
        }
        let place = Rect::from_min_size(Pos2::new(left, column.y), Vec2::new(width, CHIP));
        let opens = link.target != Target::Nowhere;
        let sense = if opens {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(place, id.with(index), sense);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, &link.about));
        let hovered = opens && response.hovered();
        let fill = theme::overlay(if hovered { 0.08 } else { 0.03 });
        let stroke = Stroke::new(1.0, theme::border());
        ui.painter().rect(
            place,
            CornerRadius::same(6),
            fill,
            stroke,
            StrokeKind::Inside,
        );
        let icon = Rect::from_min_size(place.min + Vec2::new(7.0, 0.0), Vec2::new(14.0, CHIP));
        theme::paint_icon(ui, link.icon, icon, 13.0, theme::muted_foreground());
        let label = Rect::from_min_size(
            Pos2::new(place.left() + 26.0, place.top()),
            Vec2::new(words + 1.0, CHIP),
        );
        let colour = theme::foreground();
        widgets::text_in(ui, label, &link.label, regular, colour);
        show_focus(ui, &response, place, 6);
        if response.on_hover_text(&link.about).clicked() {
            clicked = Some(link.target.clone());
        }
        left += width + 6.0;
        if opens && !std::mem::replace(&mut keyed, true) {
            left += key_cap(ui, left - 2.0, place.center().y, "L") + 4.0;
        }
    }
    if !links.is_empty() {
        column.y += CHIP;
    }
    clicked
}

/// A page that has nothing to show: why, and what can be done. Returns which button was clicked.
pub(super) fn empty(
    ui: &Ui,
    area: Rect,
    title: &str,
    about: &str,
    buttons: &[&str],
) -> Option<usize> {
    let width = (area.width() - 48.0).min(440.0);
    let medium = font(16.0, Weight::Medium);
    let regular = font(14.0, Weight::Regular);
    let middle = Align::Center;
    let title = aligned(ui, title, medium, theme::foreground(), width, 3, middle);
    let muted = theme::muted_foreground();
    let about = aligned(ui, about, regular, muted, width, 12, middle);
    let height = title.size().y + 8.0 + about.size().y;
    let mut y = (area.center().y - height / 2.0 - 24.0).max(area.top() + 24.0);
    for (galley, gap) in [(title, 8.0), (about, 16.0)] {
        let height = galley.size().y;
        let at = Pos2::new(area.center().x, y).round();
        ui.painter().galley(at, galley, muted);
        y += height + gap;
    }
    let buttons: Vec<Button> = buttons
        .iter()
        .map(|label| Button::new(label, Look::Outline))
        .collect();
    let widths: Vec<f32> = buttons.iter().map(|button| button.width(ui)).collect();
    let gaps = 8.0 * buttons.len().saturating_sub(1) as f32;
    let mut left = area.center().x - (widths.iter().sum::<f32>() + gaps) / 2.0;
    let mut clicked = None;
    for (index, button) in buttons.iter().enumerate() {
        let id = ui.id().with(("workflows-empty", index));
        let at = Pos2::new(left, y).round();
        if button.show(ui, at, id).clicked() {
            clicked = Some(index);
        }
        left += widths[index] + 8.0;
    }
    clicked
}

/// A button that ends at `right`. Returns whether it was clicked, and where the next one ends.
pub(super) fn button_before(
    ui: &Ui,
    right: f32,
    top: f32,
    id: Id,
    button: &Button,
) -> (Response, f32) {
    let left = right - button.width(ui);
    let response = button.show(ui, Pos2::new(left, top), id);
    (response, left - 6.0)
}

/// How high [`button_before`]'s buttons are.
pub(super) const ACTION: f32 = BUTTON;

impl App {
    /// A text of an agent's or a workflow's, whose links open what they name. Nothing in it loads
    /// from the web by itself.
    pub(super) fn workflow_markdown(
        &mut self,
        ui: &mut Ui,
        column: &mut Column,
        id: impl AsIdSalt,
        text: &str,
    ) {
        let id = ui.id().with(id);
        let place = Rect::from_min_size(column.at(), Vec2::new(column.width, f32::INFINITY));
        let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt(id));
        let mut markdown = Markdown::new(&mut self.highlighter, id);
        column.y += markdown.show(&mut child, text, column.width);
        let thread = markdown.opened_context.take();
        // As in an answer: a link may name anything.
        if thread.is_some()
            && self
                .state
                .threads
                .iter()
                .any(|one| Some(&one.id) == thread.as_ref())
        {
            self.select_thread(thread);
        }
    }

    pub(super) fn open_workflow_link(&mut self, target: Target) {
        match target {
            Target::Thread(id) => self.select_thread(Some(id)),
            Target::Web(url) => widgets::open_external(&url),
            Target::Nowhere => {}
        }
    }
}
