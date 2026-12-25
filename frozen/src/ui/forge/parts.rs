//! What a page is made of around its text: its sections, its notices, what stands for what is not
//! read yet, and what fills it when there is nothing to read.

use eframe::egui::{
    self, Align, Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, WidgetInfo, WidgetType,
};

use super::{Line, held, paint_icon};
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::{show_focus, wrapped};
use crate::ui::widgets;

/// A page with nothing to read, and why.
pub(crate) struct Blank<'a> {
    pub icon: &'a str,
    pub title: &'a str,
    pub text: &'a str,
    pub buttons: &'a [&'a str],
}

impl Blank<'_> {
    /// Draws it in the middle of `rect`; the button that was clicked.
    pub(crate) fn show(&self, ui: &mut Ui, rect: Rect) -> Option<usize> {
        let muted = theme::muted_foreground();
        let width = (rect.width() - 32.0).clamp(80.0, 360.0);
        let text = {
            let format = widgets::format(font(12.0, Weight::Regular), muted, 16.0);
            let mut job = egui::text::LayoutJob::single_section(self.text.to_owned(), format);
            job.wrap.max_width = width;
            job.wrap.break_anywhere = false;
            job.halign = egui::Align::Center;
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let widths: Vec<f32> = self
            .buttons
            .iter()
            .map(|label| widgets::outline_button_width(ui, false, label))
            .collect();
        let height = 24.0 + 8.0 + 20.0 + 4.0 + text.size().y + 12.0 + 24.0;
        let middle = rect.center().x;
        let mut y = (rect.center().y - height / 2.0)
            .max(rect.top() + 16.0)
            .round();
        let icon = Rect::from_min_size(Pos2::new(middle - 12.0, y), Vec2::splat(24.0));
        paint_icon(ui, self.icon, icon, theme::alpha(muted, 0.6));
        y += 32.0;
        let title = font(14.0, Weight::Medium);
        let whole = widgets::text_width(ui, self.title, title.clone()).min(rect.width() - 16.0);
        let line = Rect::from_min_size(
            Pos2::new(middle - whole / 2.0, y),
            Vec2::new(whole + 1.0, 20.0),
        );
        widgets::text_in(ui, line, self.title, title, theme::foreground());
        y += 24.0;
        let height = text.size().y;
        ui.painter().galley(Pos2::new(middle, y), text, muted);
        let said = Rect::from_center_size(
            Pos2::new(middle, y + height / 2.0),
            Vec2::new(width, height),
        );
        // A screen reader hears why the page is empty.
        let whole = match self.text {
            "" => self.title.to_owned(),
            text => format!("{}. {text}", self.title),
        };
        ui.interact(said, ui.id().with("blank"), Sense::hover())
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &whole));
        y += height + 12.0;
        let total = widths.iter().sum::<f32>() + 8.0 * widths.len().saturating_sub(1) as f32;
        let mut x = (middle - total.min(rect.width() - 16.0) / 2.0).round();
        let start = x;
        let mut clicked = None;
        for (index, (label, width)) in self.buttons.iter().zip(widths).enumerate() {
            if x + width > rect.right() - 8.0 && x > start {
                x = start;
                y += 32.0;
            }
            let button = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, 24.0));
            let corners = CornerRadius::same(6);
            let response =
                widgets::outline_button(ui, button, ("blank", index), None, label, corners);
            show_focus(ui, &response, button, 6);
            if response.clicked() {
                clicked = Some(index);
            }
            x += width + 8.0;
        }
        clicked
    }
}

/// A line that says something of the page itself, above what it holds.
pub(crate) struct Notice<'a> {
    pub icon: &'a str,
    pub color: Color32,
    pub text: &'a str,
    pub button: Option<&'a str>,
}

impl Notice<'_> {
    /// Draws it at the cursor; whether its button was clicked.
    pub(crate) fn show(&self, ui: &mut Ui, id: Id, width: f32) -> bool {
        let min = ui.cursor().min;
        let button = self
            .button
            .map(|label| (label, widgets::outline_button_width(ui, false, label)));
        let room = button.map_or(0.0, |(_, width)| width + 8.0);
        let left = min.x + 30.0;
        let text = (width - 30.0 - 10.0 - room).max(40.0);
        let (line, color) = (16.0, theme::foreground());
        let galley = widgets::galley(
            ui,
            self.text,
            font(12.0, Weight::Regular),
            color,
            line,
            text,
        );
        let height = (galley.size().y + 16.0).max(if button.is_some() { 40.0 } else { 0.0 });
        let rect = Rect::from_min_size(min, Vec2::new(width, height));
        ui.painter().rect(
            rect,
            CornerRadius::same(8),
            theme::alpha(self.color, 0.06),
            Stroke::new(1.0, theme::alpha(self.color, 0.25)),
            StrokeKind::Inside,
        );
        let icon = Rect::from_min_size(Pos2::new(min.x + 9.0, min.y + 9.0), Vec2::splat(14.0));
        paint_icon(ui, self.icon, icon, self.color);
        let y = rect.center().y - galley.size().y / 2.0;
        let said = Rect::from_min_size(Pos2::new(left, y), galley.size());
        ui.painter().galley(said.min, galley, color);
        ui.interact(said, id.with("said"), Sense::hover())
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, self.text));
        ui.allocate_rect(rect, Sense::hover());
        let Some((label, own)) = button else {
            return false;
        };
        let button = Rect::from_min_size(
            Pos2::new(rect.right() - 8.0 - own, rect.center().y - 12.0),
            Vec2::new(own, 24.0),
        );
        let corners = CornerRadius::same(6);
        let response = widgets::outline_button(ui, button, id, None, label, corners);
        show_focus(ui, &response, button, 6);
        response.clicked()
    }
}

/// What stands for lines that are not read yet, each as wide as its share of `width`. Nothing
/// moves: a page that waits does not draw.
pub(crate) fn bars(ui: &mut Ui, width: f32, lines: &[(f32, f32)]) {
    let color = theme::alpha(theme::muted_foreground(), 0.15);
    for (share, height) in lines {
        let size = Vec2::new(width * share, *height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(4), color);
        ui.add_space(8.0);
    }
}

/// A button with an icon and no frame.
pub(crate) fn ghost_button(ui: &mut Ui, rect: Rect, id: &str, icon: &str, label: &str) -> bool {
    let response = ui.interact(rect, ui.id().with(id), Sense::click());
    widgets::name_button(&response, label);
    show_focus(ui, &response, rect, 6);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::accent());
    }
    let place = Rect::from_center_size(
        Pos2::new(rect.left() + 13.0, rect.center().y),
        Vec2::splat(14.0),
    );
    paint_icon(ui, icon, place, theme::foreground());
    let label_rect = Rect::from_min_max(Pos2::new(rect.left() + 24.0, rect.top()), rect.max);
    let medium = font(12.0, Weight::Medium);
    widgets::text_in(ui, label_rect, label, medium, theme::foreground());
    response.clicked()
}

/// How wide a `ghost_button` is.
pub(crate) fn ghost_width(ui: &Ui, label: &str) -> f32 {
    24.0 + widgets::text_width(ui, label, font(12.0, Weight::Medium)).ceil() + 6.0
}

/// The heading of a part of the page that folds, with what is told at its right by `aside`; whether
/// it was clicked.
pub(crate) fn section(
    ui: &mut Ui,
    id: Id,
    width: f32,
    title: &str,
    open: bool,
    aside: impl FnOnce(&mut Ui, &mut Line),
) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
    let mut line = Line::new(rect);
    aside(ui, &mut line);
    let medium = font(13.0, Weight::Medium);
    let own = 20.0 + widgets::text_width(ui, title, medium.clone()) + 6.0;
    let button = Rect::from_min_size(rect.min, Vec2::new(own.min(line.right - rect.left()), 32.0));
    let response = ui.interact(button, id, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, title));
    show_focus(ui, &response, button.shrink2(Vec2::new(0.0, 4.0)), 4);
    let color = match response.hovered() {
        true => theme::foreground(),
        false => theme::alpha(theme::foreground(), 0.9),
    };
    let icon = if open {
        "chevron-down"
    } else {
        "chevron-right"
    };
    line.icon(ui, icon, 14.0, theme::muted_foreground(), 6.0);
    line.text(ui, title, medium, color, 0.0);
    response.clicked()
}

/// Muted words in place of a list that holds nothing.
pub(crate) fn nothing(ui: &mut Ui, width: f32, text: &str) {
    let at = ui.cursor().min;
    let muted = theme::muted_foreground();
    let height = wrapped(ui, at, text, 12.0, muted, width);
    ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
}

/// Gives the keyboard back to a control that this frame has drawn: nothing gets it when the control
/// is gone, since a screen reader is told of what the frame holds.
pub(crate) fn give_back(ui: &Ui, control: Id) {
    let ctx = ui.ctx();
    if ctx.viewport(|viewport| viewport.this_pass.widgets.get(control).is_some()) {
        ctx.memory_mut(|memory| memory.request_focus(control));
    }
}

/// A small button under a text or a row.
pub(crate) struct Act<'a> {
    pub id: Id,
    pub icon: Option<(&'a str, Color32)>,
    pub label: &'a str,
    /// Longer words that it said before a first press: the second finds it where the first did.
    /// Words that grow need none.
    pub or: &'a str,
    pub enabled: bool,
}

/// An `Act` that was drawn.
pub(crate) struct Pressed {
    pub id: Id,
    pub rect: Rect,
    /// It was pressed, and not by a key that is held since before.
    pub now: bool,
}

impl Act<'_> {
    fn show(&self, ui: &mut Ui, rect: Rect) -> Pressed {
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(self.id));
        let id = child.id().with("act");
        // What waits for its own answer keeps the keyboard: Tab goes on from it.
        let focused = child.memory(|memory| memory.has_focus(id));
        match (self.enabled, focused) {
            (true, _) => {}
            (false, true) => child.multiply_opacity(0.5),
            (false, false) => child.disable(),
        }
        let corners = CornerRadius::same(6);
        let response =
            widgets::outline_button(&mut child, rect, "act", self.icon, self.label, corners);
        show_focus(ui, &response, rect, 6);
        Pressed {
            id,
            rect,
            now: self.enabled && response.clicked() && !held(ui),
        }
    }
}

/// Buttons on a line of `width`, from the left to the right, at the side that `side` says; in a
/// narrow page, they go on below.
pub(crate) fn acts(ui: &mut Ui, width: f32, side: Align, buttons: &[Act<'_>]) -> Vec<Pressed> {
    const HEIGHT: f32 = 24.0;
    const GAP: f32 = 8.0;
    let wide = |button: &Act<'_>| {
        let of = |label| widgets::outline_button_width(ui, button.icon.is_some(), label);
        of(button.label).max(of(button.or)).min(width)
    };
    let widths: Vec<f32> = buttons.iter().map(wide).collect();
    let mut lines: Vec<(f32, Vec<usize>)> = Vec::new();
    for (index, own) in widths.iter().enumerate() {
        match lines.last_mut() {
            Some((taken, line)) if *taken + GAP + own <= width => {
                *taken += GAP + own;
                line.push(index);
            }
            _ => lines.push((*own, vec![index])),
        }
    }
    let mut pressed = Vec::new();
    for (index, (taken, line)) in lines.iter().enumerate() {
        if index > 0 {
            ui.add_space(6.0);
        }
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::hover());
        let mut x = match side {
            Align::Min => rect.left(),
            Align::Center => rect.center().x - taken / 2.0,
            Align::Max => rect.right() - taken,
        };
        for &place in line {
            let size = Vec2::new(widths[place], HEIGHT);
            let own = Rect::from_min_size(Pos2::new(x.round(), rect.top()), size);
            x += widths[place] + GAP;
            pressed.push(buttons[place].show(ui, own));
        }
    }
    pressed
}
