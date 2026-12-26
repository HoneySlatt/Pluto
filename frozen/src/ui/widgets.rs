use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, CornerRadius, Event, FontId, Galley, Id, Key, Pos2, Rect, Response,
    Sense, Stroke, StrokeKind, Ui, Vec2, text::LayoutJob,
};

use crate::theme;

/// Text laid out like a CSS block: `line_height` is the CSS line box.
pub fn galley(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    line_height: f32,
    wrap_width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, format(font, color, line_height));
    job.wrap.max_width = wrap_width;
    center_rows(ui.fonts_mut(|f| f.layout_job(job)))
}

/// Single-line text truncated with an ellipsis at `max_width`.
pub fn galley_truncated(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    line_height: f32,
    max_width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, format(font, color, line_height));
    job.wrap.max_width = max_width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    center_rows(ui.fonts_mut(|f| f.layout_job(job)))
}

pub fn format(font: FontId, color: Color32, line_height: f32) -> egui::TextFormat {
    egui::TextFormat {
        font_id: font,
        color,
        line_height: Some(line_height),
        valign: Align::Center,
        ..Default::default()
    }
}

/// Paints text whose CSS line box starts at `pos`; returns its size.
pub fn text(
    ui: &Ui,
    pos: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    line_height: f32,
) -> Vec2 {
    let galley = galley(ui, text, font, color, line_height, f32::INFINITY);
    let size = galley.size();
    ui.painter().galley(pos, galley, color);
    size
}

/// Tailwind's paired line height for a font size (`text-xs` 12/16, `text-sm` 14/20…).
pub fn line_height_for(size: f32) -> f32 {
    match size.round() as i32 {
        11 => 16.0,
        12 => 16.0,
        13 => 18.0,
        14 => 20.0,
        16 => 24.0,
        18 => 28.0,
        _ => (size * 1.4).round(),
    }
}

/// Paints text vertically centered in `rect`, starting at its left edge.
pub fn text_in(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) -> f32 {
    let line = line_height_for(font.size);
    let galley = galley_truncated(ui, text, font, color, line, rect.width());
    let width = galley.size().x;
    let pos = Pos2::new(rect.left(), (rect.center().y - line / 2.0).round());
    ui.painter().galley(pos, galley, color);
    width
}

pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    galley(ui, text, font, Color32::WHITE, 20.0, f32::INFINITY)
        .size()
        .x
}

/// Geist's tabular figure advance (`tabular-nums`), in ems.
const TABULAR_ADVANCE: f32 = 0.625;

/// Lays out `text` with `tabular-nums`: each digit is centered in a fixed
/// cell. Returns the glyph offsets and the total width.
fn tabular_layout(ui: &Ui, text: &str, font: &FontId) -> (Vec<(char, f32, f32)>, f32) {
    let mut x = 0.0;
    let mut glyphs = Vec::new();
    for c in text.chars() {
        let width = text_width(ui, c.encode_utf8(&mut [0; 4]), font.clone());
        let advance = if c.is_ascii_digit() {
            font.size * TABULAR_ADVANCE
        } else {
            width
        };
        glyphs.push((c, x + (advance - width) / 2.0, width));
        x += advance;
    }
    (glyphs, x)
}

pub fn tabular_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    tabular_layout(ui, text, &font).1
}

/// `text` with `tabular-nums`, its CSS line box starting at `pos`.
pub fn tabular_text(
    ui: &Ui,
    pos: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    line_height: f32,
) -> f32 {
    let (glyphs, width) = tabular_layout(ui, text, &font);
    for (c, x, _) in glyphs {
        self::text(
            ui,
            Pos2::new(pos.x + x, pos.y),
            c.encode_utf8(&mut [0; 4]),
            font.clone(),
            color,
            line_height,
        );
    }
    width
}

pub fn radius(r: f32) -> CornerRadius {
    CornerRadius::same(r.round() as u8)
}

/// Says to a screen reader what the button drawn at `response` does.
pub fn name_button(response: &Response, name: &str) {
    let kind = egui::WidgetType::Button;
    response.widget_info(|| egui::WidgetInfo::labeled(kind, response.enabled(), name));
}

/// Says what the switch drawn at `response` is for, and whether it is on.
pub fn name_switch(response: &Response, on: bool, name: &str) {
    let kind = egui::WidgetType::Checkbox;
    response.widget_info(|| egui::WidgetInfo::selected(kind, response.enabled(), on, name));
}

/// Says what the select drawn at `response` chooses, and what is chosen.
pub fn name_select(response: &Response, name: &str, chosen: &str) {
    response.widget_info(|| egui::WidgetInfo {
        current_text_value: Some(chosen.to_owned()),
        ..egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, response.enabled(), name)
    });
}

/// Says what the text field at `response` holds: the words beside a field are not part of it.
pub fn name_field(response: &Response, name: &str) {
    let named = |node: &mut egui::accesskit::Node| node.set_label(name);
    response.ctx.accesskit_node_builder(response.id, named);
}

/// Paints the placeholder of the empty field `response` in `line`, and tells it whole in a tip
/// where it is cut: egui's hint text renders lighter than the same muted color elsewhere.
pub fn placeholder(ui: &Ui, response: Response, line: Rect, words: &str, font: FontId) -> Response {
    let whole = text_width(ui, words, font.clone());
    text_in(ui, line, words, font, theme::muted_foreground());
    if whole > line.width() {
        response.on_hover_text(words)
    } else {
        response
    }
}

/// Ghost icon button (`variant="ghost"`): transparent until hovered. `tooltip` is its name too:
/// an icon alone says nothing to a screen reader.
pub fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    id: impl egui::AsIdSalt,
    icon: &str,
    icon_size: f32,
    tint: Color32,
    tooltip: &str,
) -> Response {
    debug_assert!(!tooltip.is_empty(), "{icon} has no name");
    let response = ui.interact(rect, ui.id().with(id), Sense::click());
    name_button(&response, tooltip);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, radius(theme::CONTROL_RADIUS as f32), theme::accent());
    }
    let tint = if response.hovered() {
        theme::foreground()
    } else {
        tint
    };
    theme::paint_icon(ui, icon, rect, icon_size, tint);
    response.on_hover_text(tooltip)
}

/// An `icon_button` drawn only while `shown`, or while it has the keyboard, which always
/// reaches it.
pub fn icon_button_while(
    shown: bool,
    ui: &mut Ui,
    rect: Rect,
    id: impl egui::AsIdSalt,
    icon: &str,
    icon_size: f32,
    tooltip: &str,
) -> Response {
    let salt = egui::Id::new(id);
    let place = ui.id().with(salt);
    if shown || ui.memory(|memory| memory.has_focus(place)) {
        let tint = theme::muted_foreground();
        return icon_button(ui, rect, salt, icon, icon_size, tint, tooltip);
    }
    let response = ui.interact(rect, place, Sense::click());
    name_button(&response, tooltip);
    response
}

/// A galley whose text the pointer selects (drag, double click) and Ctrl+C
/// copies, egui's label selection running across every selectable galley
/// of the frame; returns its click-and-drag response.
pub fn selectable_galley(
    ui: &Ui,
    id: egui::Id,
    pos: Pos2,
    galley: Arc<Galley>,
    color: Color32,
) -> Response {
    let rect = Rect::from_min_size(pos, galley.size());
    let response = ui.interact(rect, id, Sense::click_and_drag() - Sense::FOCUSABLE);
    // "Select All" from the text menu highlights every selectable text and
    // gathers it for the copy.
    let select_all = {
        let plugin = ui.ctx().plugin::<CopyCleanup>();
        let mut plugin = plugin.lock();
        plugin.rects.push(rect);
        plugin.placed.push(crate::ui::md_copy::Placed {
            id,
            galley: galley.clone(),
        });
        // Where the selection started, for copying it as markdown.
        let at = if response.drag_started() {
            ui.input(|i| i.pointer.press_origin())
        } else if response.double_clicked() || response.triple_clicked() {
            response.interact_pointer_pos()
        } else {
            None
        };
        if let Some(at) = at {
            plugin.anchor = Some((id, galley.cursor_from_pos(at - pos).index.0));
        }
        if let Some(source) = plugin.source.clone() {
            plugin.sourced.push(Sourced {
                source,
                id,
                pos,
                galley: galley.clone(),
            });
        }
        if response.dragged() || response.double_clicked() || response.triple_clicked() {
            plugin.has_range = true;
        }
        if plugin.select_all {
            plugin.collected.push(galley.text().to_owned());
        }
        plugin.select_all
    };
    if select_all {
        for placed in &galley.rows {
            ui.painter().rect_filled(
                placed.rect().translate(pos.to_vec2()),
                0.0,
                ui.visuals().selection.bg_fill,
            );
        }
    }
    if response.secondary_clicked()
        && let Some(at) = response.interact_pointer_pos()
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(TEXT_MENU_REQUEST), (at, None::<String>)));
    }
    egui::text_selection::LabelSelectionState::label_text_selection(
        ui,
        &response,
        pos,
        galley,
        color,
        Stroke::NONE,
    );
    response
}

/// A selectable galley of an assistant message, for citing its text.
#[derive(Clone)]
pub struct Sourced {
    /// The message id.
    pub source: String,
    /// The galley's.
    pub id: egui::Id,
    pub pos: Pos2,
    pub galley: Arc<Galley>,
}

/// Where a right click on selectable text asks for the text menu: the
/// pointer and the link under it.
pub const TEXT_MENU_REQUEST: &str = "text-menu-request";

/// Cleans text the selection copies: layout-only line breaks (marked with a
/// zero-width space) go, and the no-break spaces that keep chips whole
/// become plain spaces. It also holds the text menu's "Select All", which
/// egui's label selection lacks: every selectable text of the frame is
/// gathered and a copy takes them all.
#[derive(Default)]
pub struct CopyCleanup {
    pub select_all: bool,
    /// While the text menu is open a press does not drop "Select All".
    pub menu_open: bool,
    collected: Vec<String>,
    /// Selectable text rects of the last pass and this one.
    rects: Vec<Rect>,
    last_rects: Vec<Rect>,
    /// A right click kept away from the selection (Chromium keeps it).
    request: Option<Pos2>,
    /// The text menu reads the selection when it opens (a press on the
    /// menu clears egui's selection before Copy is chosen): the next copy
    /// is kept here instead of reaching the clipboard.
    /// Passes left to catch that copy (it lands on the pass after the
    /// menu opens).
    pub capture: u8,
    pub captured: Option<String>,
    /// Whether text is really selected: egui keeps an empty range after a
    /// plain click, which Chromium would not count. A drag or a double or
    /// triple click on text selects; any new press starts over.
    pub has_range: bool,
    /// A right click being kept from egui, press through release.
    intercepting: bool,
    /// The assistant message whose text is being drawn, and this pass's
    /// galleys of assistant messages (`cite`).
    pub source: Option<String>,
    pub sourced: Vec<Sourced>,
    /// This pass's selectable galleys, how rendered markdown copies, and
    /// where the selection started and its pointer went (`md_copy`).
    placed: Vec<crate::ui::md_copy::Placed>,
    pub(crate) recipes: std::collections::HashMap<egui::Id, Arc<crate::ui::md_copy::Recipe>>,
    anchor: Option<(egui::Id, usize)>,
    /// The next capture keeps the plain text (a citation's quote).
    pub capture_plain: bool,
}

impl CopyCleanup {
    /// This pass's selectable texts, in the order they were drawn.
    pub(crate) fn placed(&self) -> &[crate::ui::md_copy::Placed] {
        &self.placed
    }

    /// How many texts "Select All" gathered so far in this frame.
    pub fn gathered(&self) -> usize {
        self.collected.len()
    }

    /// Gathers `whole` in place of the texts drawn since there were `from`, the part of it in
    /// sight.
    pub fn gather_whole(&mut self, from: usize, whole: String) {
        self.collected.truncate(from);
        self.collected.push(whole);
    }
}

impl egui::Plugin for CopyCleanup {
    fn debug_name(&self) -> &'static str {
        "CopyCleanup"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // egui starts a new selection on any press; a right click on
        // selected text opens the menu without reaching it.
        let _ = ctx;
        let selecting = self.select_all || self.has_range;
        let rects = &self.last_rects;
        let mut request = None;
        let mut intercepting = self.intercepting;
        input.events.retain(|event| match event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: true,
                ..
            } if selecting && rects.iter().any(|r| r.contains(*pos)) => {
                intercepting = true;
                false
            }
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: false,
                ..
            } if intercepting => {
                intercepting = false;
                request = Some(*pos);
                false
            }
            _ => true,
        });
        self.intercepting = intercepting;
        if request.is_some() {
            self.request = request;
        }
    }

    fn on_begin_pass(&mut self, ui: &mut Ui) {
        self.collected.clear();
        self.sourced.clear();
        self.placed.clear();
        self.recipes.clear();
        if ui.input(|i| i.pointer.primary_pressed()) && !self.menu_open {
            self.anchor = None;
        }

        self.last_rects = std::mem::take(&mut self.rects);
        if !self.menu_open && ui.input(|i| i.pointer.primary_pressed()) {
            self.has_range = false;
        }
        if let Some(at) = self.request.take() {
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new(TEXT_MENU_REQUEST), (at, None::<String>))
            });
        }
        if self.select_all && !self.menu_open && ui.input(|i| i.pointer.primary_pressed()) {
            self.select_all = false;
        }
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let copy = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if self.select_all && copy && !self.collected.is_empty() {
            ui.ctx().copy_text(self.collected.join("\n\n"));
        }
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        let plain = self.capture_plain && self.capture > 0;
        for command in &mut output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                let cleaned = crate::ui::cite::restore_copied(
                    &text.replace("\u{200B}\n", "").replace('\u{a0}', " "),
                );
                // A selection in rendered markdown copies as markdown.
                let markdown = match self.anchor {
                    Some(anchor) if !plain && !self.select_all => {
                        crate::ui::md_copy::selection_markdown(
                            &self.placed,
                            &self.recipes,
                            anchor,
                            &cleaned,
                        )
                    }
                    _ => None,
                };
                *text = markdown.unwrap_or(cleaned);
            }
        }
        if self.capture > 0 {
            self.capture -= 1;
            let commands = &mut output.platform_output.commands;
            if let Some(index) = commands
                .iter()
                .position(|c| matches!(c, egui::OutputCommand::CopyText(_)))
                && let egui::OutputCommand::CopyText(text) = commands.remove(index)
            {
                self.captured = Some(text);
                self.capture = 0;
                self.capture_plain = false;
            }
        }
    }
}

/// A copy button: `CopyIcon`, swapped for `CheckIcon` in `copied_tint` for
/// `feedback` seconds once `text` is on the clipboard.
#[allow(clippy::too_many_arguments)]
pub fn copy_button(
    ui: &mut Ui,
    rect: Rect,
    id: impl egui::AsIdSalt,
    tooltip: &str,
    copied_tooltip: &str,
    copied_tint: Color32,
    feedback: f64,
    toast: bool,
    text: impl FnOnce() -> String,
) {
    let id = ui.id().with(id);
    let key = id.with("copied");
    let now = ui.input(|i| i.time);
    let left = ui
        .data(|d| d.get_temp::<f64>(key))
        .map(|at| feedback - (now - at))
        .filter(|left| *left > 0.0);
    // A message copy button is disabled while it confirms (`MessageCopyButton`).
    if toast && left.is_some() {
        theme::paint_icon(ui, "check", rect, 12.0, copied_tint);
        let left = left.unwrap_or_default();
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
        copied_toast(ui, rect);
        return;
    }
    let response = icon_button(
        ui,
        rect,
        id,
        if left.is_some() { "check" } else { "copy" },
        12.0,
        if left.is_some() {
            copied_tint
        } else {
            theme::muted_foreground()
        },
        if left.is_some() {
            copied_tooltip
        } else {
            tooltip
        },
    );
    if let Some(left) = left {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
        if toast {
            copied_toast(ui, rect);
        }
    }
    if response.clicked() {
        ui.ctx().copy_text(text());
        ui.data_mut(|d| d.insert_temp(key, now));
    }
}

/// `showAnchoredCopySuccessToast`: a tooltip-style "Copied!" (`dropdown-glass
/// rounded-md px-2 py-1 text-xs`) 4px above the button.
fn copied_toast(ui: &Ui, anchor: Rect) {
    let label_font = theme::font(12.0, theme::Weight::Regular);
    let width = text_width(ui, "Copied!", label_font.clone()) + 16.0;
    let rect = Rect::from_center_size(
        Pos2::new(anchor.center().x, anchor.top() - 4.0 - 12.0),
        Vec2::new(width, 24.0),
    );
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("copied-toast"),
    ));
    painter.rect(
        rect,
        CornerRadius::same(6),
        menu_surface(),
        Stroke::new(1.0, menu_outline()),
        StrokeKind::Inside,
    );
    let galley = galley(
        ui,
        "Copied!",
        label_font,
        theme::foreground(),
        16.0,
        f32::INFINITY,
    );
    painter.galley(
        Pos2::new(rect.left() + 8.0, rect.top() + 4.0),
        galley,
        theme::foreground(),
    );
}

/// Outline button used by the workspace header (`variant="outline" size="xs"`).
pub fn outline_button(
    ui: &mut Ui,
    rect: Rect,
    id: impl egui::AsIdSalt,
    icon: Option<(&str, Color32)>,
    label: &str,
    corners: CornerRadius,
) -> Response {
    let response = ui.interact(rect, ui.id().with(id), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let fill = if response.hovered() {
        theme::overlay(0.06)
    } else {
        theme::control_surface()
    };
    ui.painter().rect(
        rect,
        corners,
        fill,
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 7.0;
    if let Some((name, tint)) = icon {
        let icon_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 6.0, rect.top()),
            Vec2::new(14.0, rect.height()),
        );
        theme::paint_icon(ui, name, icon_rect, 14.0, tint);
        x = rect.left() + 24.0;
    }
    if !label.is_empty() {
        text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(x, rect.top()),
                Pos2::new(rect.right(), rect.bottom()),
            ),
            label,
            theme::font(12.0, theme::Weight::Medium),
            theme::foreground(),
        );
    }
    response
}

/// Width of an outline button for a label, matching `outline_button` padding.
pub fn outline_button_width(ui: &Ui, has_icon: bool, label: &str) -> f32 {
    let label_width = if label.is_empty() {
        0.0
    } else {
        text_width(ui, label, theme::font(12.0, theme::Weight::Medium))
    };
    ((if has_icon { 24.0 } else { 7.0 }) + label_width + 7.0).ceil()
}

/// Relative time label used by the sidebar (`formatRelativeTime`, compact).
pub fn relative_time(iso: &str, now: chrono::DateTime<chrono::Utc>) -> String {
    let Some(date) = crate::timeline::parse_time(iso) else {
        return String::new();
    };
    let seconds = (now - date).num_seconds();
    if seconds < 60 {
        return "now".into();
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes}m");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours}h");
    }
    format!("{}d", hours / 24)
}

/// The Time format setting (`timestampFormat`), set every frame: 0 the
/// system's locale, 1 12-hour, 2 24-hour.
static TIME_FORMAT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_time_format(setting: &str) {
    let value = match setting {
        "12-hour" => 1,
        "24-hour" => 2,
        _ => 0,
    };
    TIME_FORMAT.store(value, std::sync::atomic::Ordering::Relaxed);
}

/// The system's time locale (`LC_ALL`, `LC_TIME`, `LANG`), read once.
fn time_locale() -> &'static str {
    static LOCALE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    LOCALE.get_or_init(|| {
        ["LC_ALL", "LC_TIME", "LANG"]
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty())
            .unwrap_or_default()
    })
}

/// Regions whose clock and numeric dates read like en-US's (12-hour,
/// month first); elsewhere 24-hour and day first, as `Intl` would format
/// them for the system's locale.
fn us_style() -> bool {
    let tag = time_locale().split(['.', '@']).next().unwrap_or_default();
    matches!(tag, "" | "C" | "POSIX" | "en_US" | "en_PH" | "es_US")
}

/// A wall-clock time in the Time format setting (`getTimestampFormatter`).
pub fn hour_minute(local: chrono::DateTime<chrono::Local>) -> String {
    let twelve = match TIME_FORMAT.load(std::sync::atomic::Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => us_style(),
    };
    if twelve {
        local.format("%-I:%M %p").to_string()
    } else {
        local.format("%H:%M").to_string()
    }
}

/// A numeric date (`numericDateFormatter`, with the year when it is not
/// this year's).
pub fn numeric_date(local: chrono::DateTime<chrono::Local>, with_year: bool) -> String {
    let format = match (us_style(), with_year) {
        (true, false) => "%-m/%-d",
        (true, true) => "%-m/%-d/%Y",
        (false, false) => "%d/%m",
        (false, true) => "%d/%m/%Y",
    };
    local.format(format).to_string()
}

/// `formatDayAwareTimestamp`: the time today, "yesterday at" it, else the
/// numeric date before it.
/// `formatChatTimestampTooltip`: "12:04 PM, 4th June 2026" (English month
/// names, the time per the Time format setting).
pub fn timestamp_tooltip(iso: &str) -> String {
    let Some(date) = crate::timeline::parse_time(iso) else {
        return String::new();
    };
    let local = date.with_timezone(&chrono::Local);
    let day = chrono::Datelike::day(&local);
    let suffix = match (day % 100, day % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!(
        "{}, {day}{suffix} {} {}",
        hour_minute(local),
        local.format("%B"),
        chrono::Datelike::year(&local)
    )
}

pub fn clock_time(iso: &str, now: chrono::DateTime<chrono::Utc>) -> String {
    let Some(date) = crate::timeline::parse_time(iso) else {
        return String::new();
    };
    let local = date.with_timezone(&chrono::Local);
    let today = now.with_timezone(&chrono::Local).date_naive();
    let time = hour_minute(local);
    match (today - local.date_naive()).num_days() {
        ..=0 => time,
        1 => format!("yesterday at {time}"),
        _ => {
            let same_year =
                chrono::Datelike::year(&local.date_naive()) == chrono::Datelike::year(&today);
            format!("{} {time}", numeric_date(local, !same_year))
        }
    }
}

/// Places glyphs like a CSS line box: the tallest font gets equal
/// half-leading above and below, and every font shares its baseline.
/// epaint puts each glyph at the top of tall rows instead.
///
/// epaint hands back the same cached galley every pass while its text is
/// shown, and centering copies every row, so results are kept by input
/// galley; an entry goes once epaint drops the galley it came from.
pub fn center_rows(galley: Arc<Galley>) -> Arc<Galley> {
    type Centered = std::collections::HashMap<usize, (Arc<Galley>, Arc<Galley>)>;
    static CENTERED: std::sync::Mutex<Option<(Centered, usize)>> = std::sync::Mutex::new(None);
    let key = Arc::as_ptr(&galley) as usize;
    let mut guard = CENTERED.lock().unwrap_or_else(|e| e.into_inner());
    let (cache, kept) = guard.get_or_insert_with(Default::default);
    if let Some((_, centered)) = cache.get(&key) {
        return centered.clone();
    }
    if cache.len() >= (*kept * 2).max(256) {
        cache.retain(|_, (input, _)| Arc::strong_count(input) > 1);
        *kept = cache.len();
    }
    let centered = center_rows_uncached(galley.clone());
    cache.insert(key, (galley, centered.clone()));
    centered
}

fn center_rows_uncached(mut galley: Arc<Galley>) -> Arc<Galley> {
    let galley_mut = Arc::make_mut(&mut galley);
    // CSS keeps fractional line boxes (22.75px); epaint rounds every row.
    let uniform_line = galley_mut
        .job
        .sections
        .first()
        .and_then(|s| s.format.line_height)
        .filter(|line| {
            galley_mut
                .job
                .sections
                .iter()
                .all(|s| s.format.line_height == Some(*line))
        });
    if let Some(line) = uniform_line {
        for (index, placed) in galley_mut.rows.iter_mut().enumerate() {
            placed.pos.y = (index as f32 * line).round();
        }
        let rows = galley_mut.rows.len().max(1) as f32;
        galley_mut.rect.max.y = galley_mut.rect.min.y + rows * line;
    }
    for placed in &mut galley_mut.rows {
        let Some(strut) = placed
            .row
            .glyphs
            .iter()
            .max_by(|a, b| a.font_height.total_cmp(&b.font_height))
        else {
            continue;
        };
        let baseline = ((placed.row.size.y - strut.font_height) / 2.0).round() + strut.font_ascent;
        let row = Arc::make_mut(&mut placed.row);
        let vertex_end = row.visuals.mesh.vertices.len() as u32;
        let starts: Vec<u32> = row.glyphs.iter().map(|g| g.first_vertex).collect();
        let mut moved_any = false;
        for (index, glyph) in row.glyphs.iter_mut().enumerate() {
            let dy = (baseline - glyph.pos.y).round();
            if dy == 0.0 {
                continue;
            }
            moved_any = true;
            glyph.pos.y += dy;
            let end = starts
                .get(index + 1)
                .copied()
                .unwrap_or(row.visuals.glyph_vertex_range.end as u32)
                .min(vertex_end);
            for vertex in &mut row.visuals.mesh.vertices[glyph.first_vertex as usize..end as usize]
            {
                vertex.pos.y += dy;
            }
        }
        if moved_any {
            row.visuals.mesh_bounds = row
                .visuals
                .mesh
                .vertices
                .iter()
                .fold(egui::Rect::NOTHING, |r, v| {
                    r.union(egui::Rect::from_min_max(v.pos, v.pos))
                });
        }
    }
    galley
}

/// A menu row (`MenuItem`, `MenuGroupLabel`, `MenuSeparator`).
pub enum MenuEntry<'a> {
    Header(&'a str),
    Separator,
    Item(MenuItem<'a>),
}

pub struct MenuItem<'a> {
    pub label: &'a str,
    pub icon: Option<&'a str>,
    /// Current value: highlighted surface (`bg-foreground/8`).
    pub selected: bool,
    pub badge: Option<&'a str>,
    pub detail: Option<&'a str>,
    /// Bold title, as in the runtime mode menu.
    pub strong: bool,
    /// Destructive action (`data-[variant=destructive]`), drawn in red.
    pub destructive: bool,
    /// Trailing `MenuShortcut` text.
    pub shortcut: Option<&'a str>,
    /// 14px by default; plain `MenuItem` icons are 16px (`size-4 -mx-0.5`).
    pub icon_size: f32,
    /// `data-disabled`: dimmed to 64% and inert; `tooltip` says why.
    pub disabled: bool,
    pub tooltip: Option<&'a str>,
    /// `MenuCheckboxItem`: a check column, ticked when true.
    pub checked: Option<bool>,
}

impl<'a> MenuItem<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            selected: false,
            badge: None,
            detail: None,
            strong: false,
            destructive: false,
            shortcut: None,
            icon_size: 14.0,
            disabled: false,
            tooltip: None,
            checked: None,
        }
    }
}

pub(crate) fn menu_surface() -> Color32 {
    theme::popover()
}
pub(crate) fn menu_outline() -> Color32 {
    theme::overlay(0.1)
}
fn menu_selected() -> Color32 {
    theme::overlay(0.078)
}

fn menu_entry_height(entry: &MenuEntry) -> f32 {
    match entry {
        MenuEntry::Header(_) => 26.0,
        MenuEntry::Separator => 9.0,
        MenuEntry::Item(item) => match (item.detail, item.icon) {
            (Some(_), Some(_)) => 46.0,
            (Some(_), None) => 44.0,
            _ => 28.0,
        },
    }
}

/// Paints the dropdown surface shared by menus and pickers.
pub fn popup_surface(ui: &Ui, rect: Rect) {
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        menu_surface(),
        Stroke::new(1.0, menu_outline()),
        StrokeKind::Inside,
    );
}

/// The keys that answer a dialog.
const ANSWERS: [Key; 3] = [Key::Enter, Key::Space, Key::Escape];

/// The presses that a dialog on screen may not take for answers.
#[derive(Clone, Copy)]
struct OldPresses {
    step: Id,
    opened: u64,
    drawn: u64,
    /// The keys, among `ANSWERS`, not pressed anew since the step is on screen.
    held: [bool; 3],
}

/// Leaves `dialog` only the answers given to what it shows: neither the press that opened it, which
/// it would read in the same frame, nor the one that led to its present `step`, as long as the key
/// is held. `dialog_backdrop` calls it; a dialog of several steps, or one that reads its keys before
/// it is drawn, does so itself, before it reads them.
pub fn fresh_answers(ctx: &egui::Context, dialog: Id, step: impl egui::AsId) {
    let id = dialog.with("old-presses");
    let step = Id::new(step);
    let frame = ctx.cumulative_frame_nr();
    let known = ctx.data(|data| data.get_temp::<OldPresses>(id));
    let known = known.filter(|known| known.drawn + 1 >= frame);
    let opened = known.map_or(frame, |known| known.opened);
    let same = known.filter(|known| known.step == step);
    let mut held = same.map_or([true; 3], |known| known.held);
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            let Event::Key {
                key,
                pressed,
                repeat,
                ..
            } = event
            else {
                return true;
            };
            let Some(held) = ANSWERS.iter().zip(&mut held).find(|(k, _)| *k == key) else {
                return true;
            };
            let held = held.1;
            if opened == frame {
                return !pressed;
            }
            *held &= *pressed && *repeat;
            !*held
        });
    });
    let known = OldPresses {
        step,
        opened,
        drawn: frame,
        held,
    };
    ctx.data_mut(|data| data.insert_temp(id, known));
}

/// Drops what a key that answered a dialog still sends, held since: what has the keyboard back once
/// the dialog closed is not pressed by it. Whether one is still down: the next frame has to ask
/// again.
pub fn ignore_held_answers(ctx: &egui::Context) -> bool {
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            let Event::Key {
                key,
                pressed,
                repeat,
                ..
            } = event
            else {
                return true;
            };
            !(*pressed && *repeat && ANSWERS.contains(key))
        });
        ANSWERS.iter().any(|key| input.key_down(*key))
    })
}

/// Whether Enter answers the dialog that `ui` draws: not when a button of it holds the keyboard,
/// which Enter presses instead. Read inside the dialog, once its controls are drawn.
pub fn enter_answers(ui: &Ui) -> bool {
    if !ui.input(|input| input.key_pressed(Key::Enter)) {
        return false;
    }
    let held = ui.memory(|memory| memory.focused());
    let held = held.and_then(|id| ui.ctx().read_response(id));
    ui.ctx().text_edit_focused() || held.is_none_or(|control| control.layer_id != ui.layer_id())
}

/// The backdrop of a dialog, `size` being the window's: until the dialog closes, neither the pointer
/// nor the keyboard reaches what is behind it, and what opened it does not answer it. The caller
/// paints it.
pub fn dialog_backdrop(ui: &mut Ui, size: Vec2) -> (Rect, Response) {
    ui.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
    fresh_answers(ui.ctx(), ui.layer_id().id, ());
    // Tab goes from control to control, never to the backdrop.
    ui.allocate_exact_size(size, Sense::click() - Sense::FOCUSABLE)
}

/// Whether a press landed neither on the popup that `area` shows nor on the `anchor` that opened it.
///
/// It reads where the area is drawn: near the window's edge, egui moves an area back inside, but its
/// response's `contains_pointer` still answers for the place asked for.
pub fn pressed_outside(ui: &Ui, area: &Response, anchor: Rect) -> bool {
    // The anchor may be in a dialog, on another layer than `ui`: its place alone counts.
    let on_anchor =
        |i: &egui::InputState| i.pointer.interact_pos().is_some_and(|p| anchor.contains(p));
    ui.input(|i| i.pointer.any_pressed() && !on_anchor(i))
        && !ui.ctx().rect_contains_pointer(area.layer_id, area.rect)
}

/// Shows a popup at `rect` in the foreground layer; closes `open` on an
/// outside click or Escape. Returns the area response.
pub fn popup(
    ui: &mut Ui,
    open: &mut Option<String>,
    id: &str,
    rect: Rect,
    anchor: Rect,
    content: impl FnOnce(&mut Ui, Rect),
) {
    let area = egui::Area::new(ui.id().with(("popup", id)))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ui.ctx(), |ui| {
            let (inner, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            popup_surface(ui, inner);
            content(ui, inner);
        });
    // Escape closes this popup only: the dialog under it stays.
    if pressed_outside(ui, &area.response, anchor)
        || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        *open = None;
    }
}

/// `MenuShortcut`: 12px medium, `tracking-widest` (0.1em after each glyph).
fn shortcut_galley(ui: &Ui, text: &str) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            extra_letter_spacing: 1.2,
            ..format(
                theme::font(12.0, theme::Weight::Medium),
                theme::muted_foreground(),
                16.0,
            )
        },
    );
    center_rows(ui.fonts_mut(|f| f.layout_job(job)))
}

/// Dropdown menu (`MenuPopup`) above or below `anchor`, left-aligned with it.
/// Returns the index (into `entries`) of a clicked item and closes the menu.
pub fn menu(
    ui: &mut Ui,
    open: &mut Option<String>,
    id: &str,
    anchor: Rect,
    above: bool,
    entries: &[MenuEntry],
) -> Option<usize> {
    menu_aligned(ui, open, id, anchor, above, false, entries)
}

/// `menu` with `align="end"` when `end` is set: right edges line up, and the
/// menu falls back to the anchor's left edge when that overflows the window.
pub fn menu_aligned(
    ui: &mut Ui,
    open: &mut Option<String>,
    id: &str,
    anchor: Rect,
    above: bool,
    end: bool,
    entries: &[MenuEntry],
) -> Option<usize> {
    if open.as_deref() != Some(id) {
        return None;
    }
    let body = theme::font(14.0, theme::Weight::Regular);
    let strong = theme::font(14.0, theme::Weight::Medium);
    let small = theme::font(12.0, theme::Weight::Regular);
    let badge_font = theme::font(10.0, theme::Weight::Medium);
    let content_width = entries
        .iter()
        .map(|entry| match entry {
            MenuEntry::Header(label) => {
                text_width(ui, label, theme::font(12.0, theme::Weight::Medium))
            }
            MenuEntry::Separator => 0.0,
            MenuEntry::Item(item) => {
                let title = if item.strong {
                    strong.clone()
                } else {
                    body.clone()
                };
                let mut width = text_width(ui, item.label, title)
                    + if item.icon.is_some() { 20.0 } else { 0.0 }
                    + if item.checked.is_some() { 24.0 } else { 0.0 };
                if let Some(badge) = item.badge {
                    width += 6.0 + text_width(ui, badge, badge_font.clone()) + 8.0;
                }
                if let Some(detail) = item.detail {
                    width = width.max(text_width(ui, detail, small.clone()));
                }
                if let Some(shortcut) = item.shortcut {
                    width += 8.0 + shortcut_galley(ui, shortcut).size().x;
                }
                width
            }
        })
        .fold(0.0, f32::max);
    let width = (content_width + 26.0).max(172.0).max(anchor.width()).ceil();
    let height = entries.iter().map(menu_entry_height).sum::<f32>() + 10.0;
    // Flip to the other side when the preferred one overflows the window.
    let screen = ui.ctx().content_rect();
    let below = anchor.bottom() + 4.0;
    let over = anchor.top() - 4.0 - height;
    let y = if above {
        if over < screen.top() && below + height <= screen.bottom() {
            below
        } else {
            over
        }
    } else if below + height > screen.bottom() && over >= screen.top() {
        over
    } else {
        below
    };
    let preferred = if end && anchor.right() - width >= screen.left() + 5.0 {
        anchor.right() - width
    } else {
        anchor.left()
    };
    let x = preferred
        .min(screen.right() - width - 4.0)
        .max(screen.left() + 4.0);
    let origin = Pos2::new(x, y.max(screen.top() + 4.0));
    let mut clicked = None;
    popup(
        ui,
        open,
        id,
        Rect::from_min_size(origin, Vec2::new(width, height)),
        anchor,
        |ui, rect| {
            let mut y = rect.top() + 5.0;
            for (index, entry) in entries.iter().enumerate() {
                let row = Rect::from_min_size(
                    Pos2::new(rect.left() + 5.0, y),
                    Vec2::new(rect.width() - 10.0, menu_entry_height(entry)),
                );
                y = row.bottom();
                match entry {
                    MenuEntry::Header(label) => {
                        text(
                            ui,
                            Pos2::new(row.left() + 8.0, row.top() + 6.0),
                            label,
                            theme::font(12.0, theme::Weight::Medium),
                            theme::muted_foreground(),
                            16.0,
                        );
                    }
                    MenuEntry::Separator => {
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                Pos2::new(row.left() + 8.0, row.top() + 4.0),
                                Vec2::new(row.width() - 16.0, 1.0),
                            ),
                            0.0,
                            theme::border(),
                        );
                    }
                    MenuEntry::Item(item) => {
                        let response = ui.interact(
                            row,
                            ui.id().with(("menu-item", id, index)),
                            if item.disabled {
                                Sense::hover()
                            } else {
                                Sense::click()
                            },
                        );
                        response.widget_info(|| {
                            let (enabled, label) = (!item.disabled, item.label);
                            match item.checked {
                                Some(on) => {
                                    let kind = egui::WidgetType::Checkbox;
                                    egui::WidgetInfo::selected(kind, enabled, on, label)
                                }
                                None => {
                                    let kind = egui::WidgetType::Button;
                                    egui::WidgetInfo::labeled(kind, enabled, label)
                                }
                            }
                        });
                        let response = match item.tooltip {
                            Some(tip) => response.on_hover_text(tip),
                            None => response,
                        };
                        let dim = |color: Color32| {
                            if item.disabled {
                                theme::alpha(color, 0.64)
                            } else {
                                color
                            }
                        };
                        if item.selected {
                            ui.painter()
                                .rect_filled(row, CornerRadius::same(6), menu_selected());
                        } else if (response.hovered() || response.has_focus()) && !item.disabled {
                            ui.painter()
                                .rect_filled(row, CornerRadius::same(6), theme::accent());
                        }
                        let mut x = row.left() + 8.0;
                        let title_top = row.top() + 4.0;
                        if let Some(checked) = item.checked {
                            if checked {
                                theme::paint_icon(
                                    ui,
                                    "check",
                                    Rect::from_min_size(
                                        Pos2::new(x, title_top + 2.0),
                                        Vec2::splat(16.0),
                                    ),
                                    16.0,
                                    dim(theme::foreground()),
                                );
                            }
                            x += 24.0;
                        }
                        if let Some(icon) = item.icon {
                            let size = item.icon_size;
                            theme::paint_icon(
                                ui,
                                icon,
                                Rect::from_min_size(
                                    Pos2::new(x - (size - 14.0), title_top),
                                    Vec2::new(size, 20.0),
                                ),
                                size,
                                dim(if item.destructive {
                                    theme::error_foreground()
                                } else {
                                    theme::muted_foreground()
                                }),
                            );
                            x += 20.0;
                        }
                        let title = if item.strong {
                            strong.clone()
                        } else {
                            body.clone()
                        };
                        let size = self::text(
                            ui,
                            Pos2::new(x, title_top),
                            item.label,
                            title,
                            dim(if item.destructive {
                                theme::error_foreground()
                            } else {
                                theme::foreground()
                            }),
                            20.0,
                        );
                        if let Some(badge) = item.badge {
                            let badge_width = text_width(ui, badge, badge_font.clone()) + 8.0;
                            let chip = Rect::from_min_size(
                                Pos2::new((x + size.x + 6.0).round(), title_top + 2.0),
                                Vec2::new(badge_width.ceil(), 16.0),
                            );
                            ui.painter().rect(
                                chip,
                                CornerRadius::same(4),
                                theme::control_surface(),
                                Stroke::new(1.0, theme::input()),
                                StrokeKind::Inside,
                            );
                            text_in(
                                ui,
                                Rect::from_min_max(chip.min + Vec2::new(4.0, 0.0), chip.max),
                                badge,
                                badge_font.clone(),
                                theme::foreground(),
                            );
                        }
                        if let Some(shortcut) = item.shortcut {
                            let galley = shortcut_galley(ui, shortcut);
                            let pos =
                                Pos2::new(row.right() - 8.0 - galley.size().x, title_top + 2.0);
                            ui.painter().galley_with_override_text_color(
                                pos,
                                galley,
                                dim(theme::muted_foreground()),
                            );
                        }
                        if let Some(detail) = item.detail {
                            let gap = if item.icon.is_some() { 2.0 } else { 0.0 };
                            let color = if item.icon.is_some() {
                                theme::muted_foreground()
                            } else {
                                theme::alpha(theme::muted_foreground(), 0.8)
                            };
                            text(
                                ui,
                                Pos2::new(row.left() + 8.0, title_top + 20.0 + gap),
                                detail,
                                small.clone(),
                                color,
                                16.0,
                            );
                        }
                        if response.clicked() {
                            clicked = Some(index);
                        }
                    }
                }
            }
        },
    );
    if clicked.is_some() {
        *open = None;
    }
    clicked
}

/// Filled button (`variant="default" size="xs"`), primary background.
pub fn primary_button(
    ui: &mut Ui,
    rect: Rect,
    id: impl egui::AsIdSalt,
    label: &str,
    enabled: bool,
) -> Response {
    let response = ui.interact(
        rect,
        ui.id().with(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let fill = if response.hovered() && enabled {
        theme::primary_hover()
    } else {
        theme::primary()
    };
    let fill = if enabled {
        fill
    } else {
        theme::alpha(fill, 0.64)
    };
    ui.painter()
        .rect_filled(rect, radius(theme::CONTROL_RADIUS as f32), fill);
    let width = text_width(ui, label, theme::font(12.0, theme::Weight::Medium));
    text_in(
        ui,
        Rect::from_min_max(
            Pos2::new(rect.center().x - width / 2.0, rect.top()),
            rect.max,
        ),
        label,
        theme::font(12.0, theme::Weight::Medium),
        theme::primary_foreground(),
    );
    response
}

/// Search field heading a combobox popup (`ComboboxSearchInput`): magnifier,
/// borderless input and a focus-ring underline. `rect` is the 33px field.
pub fn combobox_search(ui: &mut Ui, rect: Rect, query: &mut String, hint: &str) -> Response {
    ui.painter().rect_filled(
        Rect::from_min_size(
            Pos2::new(rect.left(), rect.bottom() - 1.0),
            Vec2::new(rect.width(), 1.0),
        ),
        0.0,
        theme::primary(),
    );
    theme::paint_icon(
        ui,
        "search",
        Rect::from_min_size(rect.min, Vec2::new(16.0, rect.height())),
        16.0,
        theme::alpha(theme::muted_foreground(), 0.55),
    );
    let mut edit_ui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(
        Pos2::new(rect.left() + 20.0, rect.top() + 4.0),
        Pos2::new(rect.right(), rect.bottom() - 8.0),
    )));
    let response = edit_ui.add(
        egui::TextEdit::singleline(query)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(theme::font(14.0, theme::Weight::Regular))
            .text_color(theme::foreground())
            .hint_text(
                egui::RichText::new(hint)
                    .font(theme::font(14.0, theme::Weight::Regular))
                    .color(theme::muted_foreground()),
            )
            .desired_width(rect.width() - 20.0),
    );
    response.request_focus();
    response
}

/// Opens an http(s) URL in the system browser (`shell.openExternal`); this
/// build has no `links` feature, so `xdg-open` stands in for it.
pub fn open_external(url: &str) {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:"))
    {
        return;
    }
    #[cfg(test)]
    OPENED.with_borrow_mut(|opened| opened.push(url.to_owned()));
    #[cfg(not(test))]
    let _ = std::process::Command::new("xdg-open")
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

#[cfg(test)]
thread_local! {
    /// The addresses a test would have opened: it must not reach the browser of whoever runs it.
    static OPENED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The addresses that this test sent to the system browser since it last asked.
#[cfg(test)]
pub(crate) fn opened_outside() -> Vec<String> {
    OPENED.take()
}

/// The pace of a small thing that keeps moving, a spinner or a loading bar: its steps are under a
/// pixel, and the whole window is drawn for each.
pub(crate) const SMALL_MOTION: f32 = 1.0 / 60.0;

/// Draws again in `wait` seconds, and not before. egui takes the length of a frame off a wait: a
/// motion that asks for its next step directly gets frames where it has not moved yet.
pub(crate) fn draw_again_in(ctx: &egui::Context, wait: f32) {
    let wait = wait + ctx.input(|i| i.predicted_dt);
    ctx.request_repaint_after(std::time::Duration::from_secs_f32(wait));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_tooltips_read_like_upstream() {
        set_time_format("12-hour");
        let local = |y, m, d| {
            chrono::TimeZone::with_ymd_and_hms(&chrono::Local, y, m, d, 12, 4, 0)
                .unwrap()
                .with_timezone(&chrono::Utc)
                .to_rfc3339()
        };
        assert_eq!(
            timestamp_tooltip(&local(2026, 6, 4)),
            "12:04 PM, 4th June 2026"
        );
        assert_eq!(
            timestamp_tooltip(&local(2026, 6, 1)),
            "12:04 PM, 1st June 2026"
        );
        assert_eq!(
            timestamp_tooltip(&local(2026, 6, 12)),
            "12:04 PM, 12th June 2026"
        );
        assert_eq!(
            timestamp_tooltip(&local(2026, 6, 23)),
            "12:04 PM, 23rd June 2026"
        );
        set_time_format("locale");
    }

    #[test]
    fn a_popup_moved_back_inside_the_window_keeps_a_press_on_it() {
        let open = |press: Pos2| {
            let anchor = Rect::from_min_size(Pos2::new(250.0, 10.0), Vec2::new(40.0, 20.0));
            let rect = Rect::from_min_size(Pos2::new(250.0, 34.0), Vec2::new(200.0, 100.0));
            let mut harness = egui_kittest::Harness::builder()
                .with_size(Vec2::new(300.0, 200.0))
                .build_ui_state(
                    move |ui, open: &mut Option<String>| {
                        if open.is_some() {
                            popup(ui, open, "test", rect, anchor, |_, _| {});
                        }
                    },
                    Some("test".to_owned()),
                );
            harness.run_steps(2);
            harness.event(egui::Event::PointerMoved(press));
            harness.event(egui::Event::PointerButton {
                pos: press,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            });
            harness.run_steps(2);
            harness.state().is_some()
        };
        // Asked for from 250 to 450, it is drawn from 100 to 300.
        assert!(open(Pos2::new(120.0, 80.0)), "a press on its left part");
        assert!(open(Pos2::new(280.0, 80.0)), "a press on its right part");
        assert!(!open(Pos2::new(50.0, 80.0)), "a press beside it");
    }

    #[test]
    fn a_dialog_keeps_the_keyboard_from_the_page_behind() {
        #[derive(Default)]
        struct Seen {
            open: bool,
            behind: usize,
            dialog: [usize; 2],
        }
        let mut harness = egui_kittest::Harness::builder()
            .with_size(Vec2::new(300.0, 200.0))
            .build_ui_state(
                |ui, seen: &mut Seen| {
                    for name in ["one", "two", "three"] {
                        seen.behind += usize::from(ui.button(name).clicked());
                    }
                    if !seen.open {
                        return;
                    }
                    egui::Area::new(egui::Id::new("dialog"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(Pos2::ZERO)
                        .show(ui.ctx(), |ui| {
                            let (rect, _) = dialog_backdrop(ui, Vec2::new(300.0, 200.0));
                            for (n, name) in ["yes", "no"].into_iter().enumerate() {
                                let y = 100.0 + 30.0 * n as f32;
                                let at = Rect::from_min_size(
                                    rect.min + Vec2::new(20.0, y),
                                    Vec2::new(80.0, 24.0),
                                );
                                let pressed = ui.put(at, egui::Button::new(name)).clicked();
                                seen.dialog[n] += usize::from(pressed);
                            }
                        });
                },
                Seen::default(),
            );
        // The button that opens a dialog still has the focus when it opens.
        harness.key_press(egui::Key::Tab);
        harness.run_steps(2);
        harness.state_mut().open = true;
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        harness.run_steps(2);
        for _ in 0..7 {
            harness.key_press(egui::Key::Tab);
            harness.run_steps(2);
            harness.key_press(egui::Key::Enter);
            harness.run_steps(2);
        }
        assert_eq!(harness.state().behind, 0, "presses on the page behind");
        let [yes, no] = harness.state().dialog;
        assert!(yes > 0 && no > 0, "yes pressed {yes} times, no {no} times");
    }

    #[test]
    fn a_quick_tap_in_a_dialog_opens_a_popup_drawn_from_the_page() {
        let button = Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::new(80.0, 24.0));
        let mut harness = egui_kittest::Harness::builder()
            .with_size(Vec2::new(300.0, 200.0))
            .build_ui_state(
                move |ui, open: &mut Option<String>| {
                    egui::Area::new(egui::Id::new("dialog"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(Pos2::ZERO)
                        .show(ui.ctx(), |ui| {
                            dialog_backdrop(ui, Vec2::new(300.0, 200.0));
                            if ui.put(button, egui::Button::new("model")).clicked() {
                                *open = Some("test".to_owned());
                            }
                        });
                    if open.is_some() {
                        let rect = button.translate(Vec2::new(0.0, 28.0));
                        popup(ui, open, "test", rect, button, |_, _| {});
                    }
                },
                None,
            );
        harness.run_steps(2);
        let pos = button.center();
        harness.event(egui::Event::PointerMoved(pos));
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Both in one frame, as a touchpad's tap.
        let tap = [press(true), press(false)];
        harness.input_mut().events.extend(tap);
        harness.run_steps(2);
        assert!(harness.state().is_some());
    }
}
