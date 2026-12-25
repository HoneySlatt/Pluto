//! The stack that a pull request is in (`PullRequestStackMenu.tsx`): where it stands in it, the
//! others, which open from there, and what is done to it together.
//!
//! What is done is asked first, in the dialog of `asking`, which names each pull request of it. A
//! single merge of one that is in a stack is not offered, on a forge that merges them together.

use eframe::egui::{CornerRadius, Pos2, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType};
use pluto_core::pull_requests::rights::{Action, Primary};
use pluto_core::pull_requests::stacks::{Layer, Stack};
use pluto_core::pull_requests::writes::Write;
use pluto_core::pull_requests::{Detail, Standing, State};

use super::glyphs::state_glyph;
use super::view::{Ask, Open, Sheet};
use crate::theme::{self, Weight, font};
use crate::ui::context_menu::Item;
use crate::ui::forge::{AMBER, Line, held};
use crate::ui::settings_parts::show_focus;
use crate::ui::widgets;

const ICON: &str = "layers";
/// What starts the item of a layer, before its number.
const LAYER: &str = "layer:";

/// "#11 · Open".
fn place(layer: &Layer) -> String {
    format!("#{} · {}", layer.number, layer.standing.word())
}

/// One of those that a dialog names.
pub(super) fn named(ui: &mut Ui, layer: &Layer) {
    const HEIGHT: f32 = 32.0;
    let size = Vec2::new(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let words = place(layer);
    let said = ui.interact(rect, ui.id().with(("layer", layer.number)), Sense::hover());
    said.widget_info(|| {
        let name = format!("{}, {words}", layer.name());
        WidgetInfo::labeled(WidgetType::Label, true, name)
    });
    let fill = theme::alpha(theme::muted(), 0.5);
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    let mut line = Line::new(rect.shrink2(Vec2::new(10.0, 0.0)));
    let (icon, tint) = state_glyph(&layer.standing);
    line.icon(ui, icon, 14.0, tint, 8.0);
    let small = font(12.0, Weight::Regular);
    let width = widgets::text_width(ui, &words, small.clone()).ceil() + 1.0;
    // Its number is never what a long title pushes out.
    if let Some(at) = line.take_right(width, 16.0, 10.0) {
        widgets::text_in(ui, at, &words, small, theme::muted_foreground());
    }
    let color = theme::foreground();
    line.text(ui, layer.name(), font(13.0, Weight::Regular), color, 0.0);
    ui.add_space(4.0);
}

impl<'a> Sheet<'a> {
    /// The stack that it is in, when it is known to be in one.
    pub(super) fn stack(&self) -> Option<&'a Stack> {
        self.known?.stack.value()?.as_deref()
    }

    /// What comes next for it. A stack that its forge merges together, but not by itself later, is
    /// merged now.
    pub(super) fn next(&self, detail: &Detail) -> Option<Primary> {
        match detail.primary() {
            Some(Primary::Arm) if !self.arms(detail) => {
                let may = detail.rights.can(&Action::Merge);
                may.then_some(Primary::Merge)
            }
            primary => primary,
        }
    }

    /// Whether its forge can merge it by itself, with those below it when it is in a stack.
    pub(super) fn arms(&self, detail: &Detail) -> bool {
        let rights = &detail.rights;
        self.stack().is_none() || !rights.stack_merges || rights.stack_arms
    }

    /// What takes back the merge that would be made by itself.
    pub(super) fn disarm(&self, detail: &Detail) -> Write {
        match self.stack() {
            Some(stack) if detail.rights.stack_arms && detail.queue.is_none() => {
                Write::DisarmStack(stack.number)
            }
            _ => Write::Disarm,
        }
    }

    /// Its place in its stack, which opens the menu of it; or that nobody could tell.
    pub(super) fn stack_chip(&mut self, ui: &mut Ui, line: &mut Line, detail: &Detail) {
        let Some(known) = self.known.filter(|_| detail.rights.stacks) else {
            return;
        };
        let failed = known.stack.failure().is_some();
        let stack = self.stack();
        let (count, name, tip) = match stack {
            Some(stack) => {
                let at = stack.position(detail.number).map_or(0, |at| at + 1);
                let (number, size) = (stack.number, stack.layers.len());
                let mut tip = format!("View stack #{number}, layer {at} of {size}");
                if failed {
                    tip.push_str(". It may be stale: it couldn't be refreshed.");
                }
                let name = format!("Stack #{number}, layer {at} of {size}");
                (format!("{at}/{size}"), name, tip)
            }
            // Only a merge needs to know it.
            None if failed && detail.rights.stack_merges => {
                let tip = "Couldn't check stack membership. Retry stack lookup.";
                (String::new(), "Retry stack lookup".into(), tip.into())
            }
            None => return,
        };
        let small = font(12.0, Weight::Medium);
        let words = match count.is_empty() {
            true => 0.0,
            false => 4.0 + widgets::text_width(ui, &count, small.clone()).ceil() + 1.0,
        };
        let mark = if failed { 16.0 } else { 0.0 };
        let width = 12.0 + 14.0 + words + mark;
        let Some(place) = line.take_right(width, 24.0, 4.0) else {
            return;
        };
        let response = ui.interact(place, self.around.id.with("stack"), Sense::click());
        widgets::name_button(&response, &name);
        show_focus(ui, &response, place, 6);
        if response.hovered() {
            let round = CornerRadius::same(6);
            ui.painter().rect_filled(place, round, theme::accent());
        }
        let muted = theme::muted_foreground();
        let mut inner = Line::new(place.shrink2(Vec2::new(6.0, 0.0)));
        inner.icon(ui, ICON, 14.0, muted, 4.0);
        if !count.is_empty() {
            let left = Pos2::new(inner.x, place.top());
            let at = Rect::from_min_size(left, Vec2::new(words, place.height()));
            inner.x += widgets::text_in(ui, at, &count, small, muted) + 4.0;
        }
        if failed {
            inner.icon(ui, "triangle-alert", 12.0, AMBER, 0.0);
        }
        if response.on_hover_text(tip).clicked() && !held(ui) {
            match stack {
                Some(_) => self.open_menu(Open::Stack, place),
                None => self.asks.push(Ask::Stack),
            }
        }
    }

    /// The menu of its stack, the last to be merged first; nothing once it is in none.
    pub(super) fn stack_items(&self, detail: &Detail) -> Vec<Item> {
        let (Some(stack), Some(known)) = (self.stack(), self.known) else {
            return Vec::new();
        };
        let rights = &detail.rights;
        let note = |words: String| {
            let mut note = Item::new("", words);
            note.note = Some(theme::muted_foreground());
            note
        };
        let failed = known.stack.failure().is_some();
        let state = match failed {
            true => " · May be stale",
            false if known.stack.waiting() => " · Refreshing…",
            false => "",
        };
        let mut items = vec![note(format!("Stack #{}{state}", stack.number))];
        if failed {
            let mut retry = Item::new("retry", "Retry stack refresh").icon("refresh-cw");
            retry.disabled = !self.around.connected;
            items.push(retry);
        }
        for layer in stack.layers.iter().rev() {
            let (icon, tint) = state_glyph(&layer.standing);
            let mut words = place(layer);
            if layer.number == detail.number {
                words.push_str(" · Shown");
            }
            let mut item = Item::new(format!("{LAYER}{}", layer.number), layer.name()).icon(icon);
            item.icon_tint = Some(tint);
            item.detail = Some(words);
            items.push(item);
        }
        items.push(note(format!("Into {}", stack.base)));

        let layers = stack.merged_with(detail.number);
        let land = layers.iter().all(|layer| layer.standing == Standing::Open);
        let count = layers.len();
        let free = self.free();
        let start = items.len();
        let mut add = |id: &str, label: String, icon, enabled: bool| {
            let mut item = Item::new(id, label).icon(icon);
            item.disabled = !enabled;
            items.push(item);
        };
        let merges = rights.stack_merges
            && detail.state == State::Open
            && !detail.armed()
            && !rights.methods.is_empty()
            && self.ties(detail);
        if merges {
            let ready = free && land && !detail.conflicts() && self.seen_commit(detail).is_some();
            if rights.can(&Action::Merge) {
                add(
                    "merge",
                    format!("Merge stack ({count})"),
                    "git-merge",
                    ready,
                );
            }
            if rights.stack_arms && rights.can(&Action::EnableAutoMerge) {
                let label = format!("Auto-merge stack ({count})");
                add("auto-merge", label, "clock", ready);
            }
        }
        let disarm = self.disarm(detail);
        if matches!(disarm, Write::DisarmStack(_)) && self.offers(detail, &disarm) {
            add("disarm", "Cancel stack auto-merge".into(), "x", free);
        }
        if rights.stack_rebases && self.around.acts.allowed {
            let unmerged = stack.unmerged();
            let open = |layer: &&Layer| matches!(layer.standing, Standing::Open | Standing::Draft);
            let whole = !unmerged.is_empty() && unmerged.iter().all(open);
            add("rebase", "Rebase stack".into(), "refresh-cw", free && whole);
        }
        if merges && !land {
            let why = "Every layer being merged must be open and ready for review.";
            items.push(note(why.into()));
        }
        if let Some(first) = items.get_mut(start) {
            first.separator_before = true;
        }
        items
    }

    /// Does what an item of the menu of its stack says.
    pub(super) fn pick_in_stack(&mut self, detail: &Detail, picked: &str) {
        if let Some(number) = picked.strip_prefix(LAYER) {
            let number: Option<u64> = number.parse().ok();
            let other = number.filter(|number| *number != detail.number);
            self.asks.extend(other.map(Ask::Layer));
            return;
        }
        match picked {
            "retry" => self.asks.push(Ask::Stack),
            "merge" | "auto-merge" => self.merge(detail, picked == "auto-merge"),
            "disarm" => self.asks.push(Ask::Write(self.disarm(detail))),
            "rebase" => self.asks.push(Ask::Restack),
            _ => {}
        }
    }
}
