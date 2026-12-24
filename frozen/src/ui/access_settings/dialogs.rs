//! What opens over the page: a new link's choices, and the question before every other client is
//! revoked at once.

use eframe::egui::{
    self, CornerRadius, Id, Key, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use pluto_core::access::{ACCESS_WRITE, Call, Choice};

use super::Session;
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::{
    BUTTON, Button, Go, Heading, Look, Said, confirm, dialog, hairline, show_focus, wrapped,
};
use crate::ui::widgets;

pub(super) enum Dialog {
    Create(Create),
    RevokeOthers,
}

/// The choices of a new link.
pub(super) struct Create {
    pub(super) label: String,
    pub(super) choice: Choice,
    pub(super) failure: Option<String>,
}

impl App {
    /// Offers the choices of a new link, once it is known what this connection can give.
    pub(super) fn create_access_link(&mut self) {
        if let Session::Known(grants) = &self.access.session {
            self.access.dialog = Some(Dialog::Create(Create {
                label: String::new(),
                choice: Choice::new(grants),
                failure: None,
            }));
        }
    }

    /// What is open over the page.
    pub(crate) fn access_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(mut open) = self.access.dialog.take() else {
            return;
        };
        let said = match &mut open {
            Dialog::Create(create) => {
                let job = self.access.job.as_ref();
                let creating = job
                    .is_some_and(|job| job.attended && matches!(job.call, Call::CreateLink { .. }));
                let ready = match self.access.stopped(self.connected()) {
                    None if job.is_some() => Err("Another change is on its way."),
                    None => Ok(()),
                    Some(why) => Err(why),
                };
                create_dialog(ui, screen, create, creating, ready)
            }
            Dialog::RevokeOthers => confirm(
                ui,
                screen,
                "Revoke all other clients?",
                "Every other paired device loses its access now. Each will need a new pairing \
                 link before it can connect again.",
                "Revoke others",
            ),
        };
        match (said, open) {
            (Some(Said::Close), _) => {}
            (Some(Said::Go), Dialog::RevokeOthers) => self.change_access(Call::RevokeOthers),
            (Some(Said::Go), Dialog::Create(mut create)) => {
                create.failure = None;
                let call = Call::CreateLink {
                    label: create.label.trim().to_owned(),
                    scopes: create.choice.scopes(),
                };
                // It stays until the answer, which it shows when it is a refusal.
                self.access.dialog = Some(Dialog::Create(create));
                self.change_access(call);
            }
            (None, open) => self.access.dialog = Some(open),
        }
    }
}

fn create_dialog(
    ui: &mut Ui,
    screen: Rect,
    create: &mut Create,
    creating: bool,
    ready: Result<(), &str>,
) -> Option<Said> {
    let any = create.choice.options().iter().any(|(_, on)| *on);
    let heading = Heading {
        title: "Create pairing link",
        about: "Generate a one-time link that another device can use to pair with this backend \
                as an authorized client.",
        closes: !creating,
    };
    let go = Go {
        label: if creating {
            "Creating\u{2026}"
        } else {
            "Create link"
        },
        enabled: ready.is_ok() && any,
        danger: false,
    };
    let mut entered = false;
    let said = dialog(ui, screen, 448.0, &heading, &go, |ui| {
        if creating {
            ui.disable();
        }
        ui.add_space(16.0);
        let label = label_field(ui, create);
        entered = label.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(20.0);
        permissions(ui, &mut create.choice);
        let width = ui.available_width();
        let (words, color) = if !any {
            ("Select at least one permission.", theme::error_foreground())
        } else if create.choice.holds(ACCESS_WRITE) {
            (
                "This client can create or revoke access for other devices.",
                theme::warning_foreground(),
            )
        } else {
            ("", theme::foreground())
        };
        let failure = create.failure.as_deref().unwrap_or_default();
        // The button waits, and says why.
        let waiting = ready.err().filter(|_| !creating).unwrap_or_default();
        for (words, color) in [
            (words, color),
            (failure, theme::error_foreground()),
            (waiting, theme::muted_foreground()),
        ] {
            if !words.is_empty() {
                let at = ui.cursor().min + Vec2::new(0.0, 10.0);
                let height = 10.0 + wrapped(ui, at, words, 12.0, color, width);
                ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
            }
        }
        Some(label.id)
    });
    said.or((entered && go.enabled).then_some(Said::Go))
}

/// The label's field.
fn label_field(ui: &mut Ui, create: &mut Create) -> Response {
    let width = ui.available_width();
    let (name, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
    let medium = font(12.0, Weight::Medium);
    let line = Rect::from_min_size(name.min, Vec2::new(width, 16.0));
    widgets::text_in(
        ui,
        line,
        "Client label (optional)",
        medium,
        theme::foreground(),
    );
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
    let stroke = Stroke::new(1.0, theme::input());
    let fill = theme::control_surface();
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    let inner = rect.shrink2(Vec2::new(11.0, 1.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt("label"));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    let regular = font(14.0, Weight::Regular);
    let response = child.add(
        egui::TextEdit::singleline(&mut create.label)
            .id(Id::new("access-link-label"))
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(regular.clone())
            .text_color(theme::foreground())
            .vertical_align(egui::Align::Center)
            .desired_width(inner.width())
            .min_size(Vec2::new(0.0, inner.height())),
    );
    if create.label.is_empty() {
        let muted = theme::muted_foreground();
        widgets::text_in(ui, inner, "e.g. Living room iPad", regular, muted);
    }
    // A screen reader hears the words above the field.
    let named = |node: &mut egui::accesskit::Node| node.set_label("Client label");
    ui.ctx().accesskit_node_builder(response.id, named);
    show_focus(ui, &response, rect, 10);
    response
}

/// The permissions to tick, and the two usual choices of them.
fn permissions(ui: &mut Ui, choice: &mut Choice) {
    let width = ui.available_width();
    let standard = Button::new("Standard", Look::Outline);
    let read_only = Button::new("Read only", Look::Outline);
    let buttons = read_only.width(ui) + 4.0 + standard.width(ui);
    let words = width - buttons - 12.0;
    let about = widgets::galley(
        ui,
        "Limit what the paired client can do.",
        font(12.0, Weight::Regular),
        theme::muted_foreground(),
        16.0,
        words,
    );
    let height = 18.0 + about.size().y;
    let (top, _) = ui.allocate_exact_size(Vec2::new(width, height + 12.0), Sense::hover());
    let line = Rect::from_min_size(top.min, Vec2::new(words, 16.0));
    let medium = font(12.0, Weight::Medium);
    widgets::text_in(ui, line, "Permissions", medium, theme::foreground());
    let muted = theme::muted_foreground();
    ui.painter()
        .galley(top.min + Vec2::new(0.0, 18.0), about, muted);
    let mut at = Pos2::new(top.right() - buttons, top.top() + (height - BUTTON) / 2.0);
    if read_only.show(ui, at, ui.id().with("read-only")).clicked() {
        choice.read_only();
    }
    at.x += read_only.width(ui) + 4.0;
    if standard.show(ui, at, ui.id().with("standard")).clicked() {
        choice.standard();
    }

    let backdrop = ui.painter().add(egui::Shape::Noop);
    let start = ui.cursor().min;
    let mut toggled = None;
    for (index, (option, on)) in choice.options().iter().enumerate() {
        let (small, color) = (font(12.0, Weight::Regular), theme::muted_foreground());
        let room = width - 12.0 - 16.0 - 12.0 - 12.0;
        let about = widgets::galley(ui, option.description, small.clone(), color, 16.5, room);
        let warning = option.warning.filter(|_| *on);
        let amber = theme::warning_foreground();
        let warning = warning.map(|text| widgets::galley(ui, text, small, amber, 16.5, room));
        let under = warning.as_ref().map_or(0.0, |text| text.size().y);
        let size = Vec2::new(width, 20.0 + 16.0 + about.size().y + under);
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        let response = ui.interact(row, ui.id().with(option.scope), Sense::click());
        let enabled = ui.is_enabled();
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *on, option.title)
        });
        if response.hovered() {
            ui.painter()
                .rect_filled(row, CornerRadius::same(8), theme::overlay(0.03));
        }
        if index > 0 {
            hairline(ui, row.left() + 1.0, row.right() - 1.0, row.top());
        }
        let tick = Rect::from_min_size(row.min + Vec2::new(12.0, 11.0), Vec2::splat(16.0));
        tick_box(ui, tick, *on);
        let mut at = Pos2::new(tick.right() + 12.0, row.top() + 10.0);
        let title = Rect::from_min_size(at, Vec2::new(room, 16.0));
        let medium = font(12.0, Weight::Medium);
        widgets::text_in(ui, title, option.title, medium, theme::foreground());
        at.y += 16.0;
        let height = about.size().y;
        ui.painter().galley(at, about, color);
        if let Some(text) = warning {
            at.y += height;
            ui.painter().galley(at, text, amber);
        }
        show_focus(ui, &response, row.shrink(3.0), 8);
        if response.clicked() {
            toggled = Some(option.scope);
        }
    }
    if let Some(scope) = toggled {
        choice.toggle(scope);
    }
    let list = Rect::from_min_max(start, Pos2::new(start.x + width, ui.cursor().min.y));
    let (fill, edge) = (theme::overlay(0.02), Stroke::new(1.0, theme::input()));
    let radius = CornerRadius::same(10);
    let shape = egui::epaint::RectShape::new(list, radius, fill, edge, StrokeKind::Inside);
    ui.painter().set(backdrop, shape);
}

fn tick_box(ui: &Ui, rect: Rect, on: bool) {
    let (fill, stroke) = if on {
        (theme::primary(), Stroke::NONE)
    } else {
        let surface = theme::alpha(theme::input(), 0.32);
        (surface, Stroke::new(1.0, theme::input()))
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    if on {
        let color = theme::primary_foreground();
        theme::paint_icon(ui, "check", rect.shrink(2.0), 12.0, color);
    }
}
