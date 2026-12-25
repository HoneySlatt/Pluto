//! The reactions to a text of a forge: each with who gave it, and what gives one or takes it back
//! where the reader may.

use eframe::egui::{
    self, CornerRadius, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use pluto_core::forge::{Feeling, Reaction};

use super::confirm::held;
use super::parts::give_back;
use super::{Line, Reader, Wish, paint_icon};
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::show_focus;
use crate::ui::{emoji, widgets};

const HEIGHT: f32 = 24.0;
const ROUND: CornerRadius = CornerRadius::same(12);

/// Who gave a reaction, as far as the forge names them.
fn who(reaction: &Reaction) -> String {
    let named = reaction.people.iter().take(20);
    let mut who = named.cloned().collect::<Vec<_>>().join(", ");
    let more = reaction
        .count
        .saturating_sub(reaction.people.len().min(20) as u64);
    if more > 0 && !who.is_empty() {
        who.push_str(&format!(" and {more} more"));
    }
    who
}

impl Reader<'_> {
    /// The reactions to `subject`, which is a comment, or the text of the page itself.
    pub(crate) fn reactions(
        &mut self,
        ui: &mut Ui,
        left: f32,
        width: f32,
        subject: Option<&str>,
        reactions: &[Reaction],
    ) {
        if reactions.is_empty() && self.reacts.is_none() {
            return;
        }
        let small = font(12.0, Weight::Medium);
        let top = ui.cursor().top();
        let mut at = Pos2::new(left, top);
        let id = ui.id().with(("reactions", subject));
        for reaction in reactions {
            let count = reaction.count.to_string();
            let shown = widgets::text_width(ui, &reaction.shown, small.clone());
            let own = 8.0 + shown + 6.0 + widgets::text_width(ui, &count, small.clone()) + 8.0;
            if at.x + own > left + width && at.x > left {
                at = Pos2::new(left, at.y + 28.0);
            }
            let chip = Rect::from_min_size(at, Vec2::new(own.min(width), HEIGHT));
            at.x += own + 4.0;
            let known = !matches!(reaction.feeling, Feeling::Unknown(_));
            // A word that this version does not know cannot be given back as it is meant.
            let pressed = self.reacts.filter(|_| known);
            let sense = match pressed {
                Some(true) => Sense::click(),
                _ => Sense::hover(),
            };
            let response = ui.interact(chip, id.with(reaction.feeling.word()), sense);
            let (fill, edge) = match (reaction.mine, response.hovered() && pressed == Some(true)) {
                (true, _) => (
                    theme::alpha(theme::primary(), 0.14),
                    theme::alpha(theme::primary(), 0.6),
                ),
                (false, true) => (theme::accent(), theme::alpha(theme::border(), 0.8)),
                (false, false) => (
                    theme::alpha(theme::muted(), 0.5),
                    theme::alpha(theme::border(), 0.8),
                ),
            };
            let border = Stroke::new(1.0, edge);
            ui.painter()
                .rect(chip, ROUND, fill, border, StrokeKind::Inside);
            let mut line = Line::new(chip.shrink2(Vec2::new(8.0, 0.0)));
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
            line.text(ui, &count, small.clone(), theme::muted_foreground(), 0.0);
            if pressed.is_some() {
                let name = format!("{}, {count}", reaction.feeling.name());
                widgets::name_switch(&response, reaction.mine, &name);
                show_focus(ui, &response, chip, 12);
            }
            if response.clicked() && !held(ui) {
                self.wishes.push(Wish::React(Given {
                    subject: subject.map(str::to_owned),
                    feeling: reaction.feeling.clone(),
                    given: !reaction.mine,
                }));
            }
            let who = who(reaction);
            if !who.is_empty() {
                response.on_hover_text(who);
            }
        }
        if let Some(enabled) = self.reacts {
            if at.x + 28.0 > left + width && at.x > left {
                at = Pos2::new(left, at.y + 28.0);
            }
            let place = Rect::from_min_size(at, Vec2::new(28.0, HEIGHT));
            let sense = if enabled {
                Sense::click()
            } else {
                Sense::hover()
            };
            let response = ui.interact(place, id.with("add"), sense);
            widgets::name_button(&response, "Add a reaction");
            show_focus(ui, &response, place, 12);
            let muted = theme::muted_foreground();
            let color = match (enabled, response.hovered()) {
                (true, true) => theme::foreground(),
                (true, false) => muted,
                (false, _) => theme::alpha(muted, 0.5),
            };
            if enabled && response.hovered() {
                ui.painter().rect_filled(place, ROUND, theme::accent());
            }
            let icon = Rect::from_center_size(place.center(), Vec2::splat(14.0));
            paint_icon(ui, "smile-plus", icon, color);
            if response.clicked() && !held(ui) {
                self.wishes.push(Wish::Feelings(Feelings {
                    subject: subject.map(str::to_owned),
                    anchor: place,
                    back: response.id,
                    shown: false,
                }));
            }
            response.on_hover_text("Add a reaction");
        }
        ui.advance_cursor_after_rect(Rect::from_min_max(
            Pos2::new(left, top),
            Pos2::new(left + width, at.y + HEIGHT),
        ));
    }
}

impl Reader<'_> {
    /// The reactions that the page heard, and the one that is chosen in `open`, the list over it.
    pub(crate) fn given(&mut self, ui: &mut Ui, open: &mut Option<Feelings>) -> Vec<Given> {
        let mut heard = Vec::new();
        for wish in std::mem::take(&mut self.wishes) {
            match wish {
                Wish::React(given) => heard.push(given),
                Wish::Feelings(feelings) => *open = Some(feelings),
                other => self.wishes.push(other),
            }
        }
        if let Some(mut feelings) = open.take() {
            match feelings.show(ui) {
                Felt::Nothing => *open = Some(feelings),
                Felt::Closed => {}
                Felt::Chosen(feeling) => heard.push(Given {
                    subject: feelings.subject,
                    feeling,
                    given: true,
                }),
            }
        }
        heard
    }
}

/// A reaction given, or taken back, to a comment or to the text of the page.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Given {
    /// The comment; `None` for the text of the page.
    pub subject: Option<String>,
    pub feeling: Feeling,
    pub given: bool,
}

/// The reactions that one is chosen from, over the page.
pub(crate) struct Feelings {
    subject: Option<String>,
    anchor: Rect,
    /// What opened it, which gets the keyboard back.
    back: Id,
    shown: bool,
}

/// What became of `Feelings`.
#[derive(Debug, PartialEq, Eq)]
enum Felt {
    Nothing,
    Closed,
    Chosen(Feeling),
}

impl Feelings {
    fn show(&mut self, ui: &mut Ui) -> Felt {
        const CELL: f32 = 32.0;
        let count = Feeling::ALL.len();
        let screen = ui.ctx().content_rect().shrink(4.0);
        // Two lines of them where the window has no room for one.
        let columns = match screen.width() >= CELL * count as f32 + 10.0 {
            true => count,
            false => count.div_ceil(2),
        };
        let lines = count.div_ceil(columns);
        let size = Vec2::new(CELL * columns as f32 + 10.0, CELL * lines as f32 + 10.0);
        let mut at = self.anchor.left_bottom() + Vec2::new(0.0, 4.0);
        if at.y + size.y > screen.bottom() {
            at.y = self.anchor.top() - 4.0 - size.y;
        }
        at.x = at.x.min(screen.right() - size.x).max(screen.left());
        let first = !std::mem::replace(&mut self.shown, true);
        let pressed = ui.input(|input| input.pointer.any_pressed());
        let mut felt = Felt::Nothing;
        let area = egui::Area::new(self.back.with("feelings"))
            .order(egui::Order::Foreground)
            .fixed_pos(at.round());
        let area = area.show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            widgets::popup_surface(ui, rect);
            for (index, feeling) in Feeling::ALL.iter().enumerate() {
                let cell = Vec2::new((index % columns) as f32, (index / columns) as f32) * CELL;
                let place =
                    Rect::from_min_size(rect.min + Vec2::splat(5.0) + cell, Vec2::splat(CELL));
                let response = ui.interact(place, ui.id().with(index), Sense::click());
                widgets::name_button(&response, &feeling.name());
                if first && index == 0 {
                    response.request_focus();
                }
                if response.hovered() {
                    let round = CornerRadius::same(6);
                    ui.painter().rect_filled(place, round, theme::accent());
                }
                show_focus(ui, &response, place.shrink(1.0), 6);
                emoji::paint(ui, place.center(), 16.0, &feeling.shown());
                if response.clicked() && !held(ui) {
                    felt = Felt::Chosen(feeling.clone());
                }
                response.on_hover_text(feeling.name());
            }
        });
        let outside = widgets::pressed_outside(ui, &area.response, self.anchor);
        let escape = |input: &mut egui::InputState| input.consume_key(Modifiers::NONE, Key::Escape);
        if felt == Felt::Nothing && !first && (pressed && outside || ui.input_mut(escape)) {
            felt = Felt::Closed;
        }
        if felt != Felt::Nothing && !pressed {
            give_back(ui, self.back);
        }
        felt
    }
}
