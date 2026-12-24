//! Dragging sidebar rows (`Sidebar.tsx`'s drop plans, `threadContextDrag.ts`):
//! a row dropped on another section pins, unpins, settles, un-settles or
//! wakes it; a row taken out of the list and dropped on the composer becomes
//! a thread context there. While dragging, the target section is marked and a
//! card follows the pointer with what the drop will do. Pluto keeps its own
//! order inside a section (working threads first), so a drop reorders only
//! groups and what is in them (`sidebar_drop`).

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
pub(crate) use pluto_core::thread_groups::Section as Zone;

use crate::app::App;
use crate::model::Thread;
use crate::theme::{self, Weight, font};
use crate::ui::organize::Step;
pub(crate) use crate::ui::sidebar_drop::Dragged;
use crate::ui::sidebar_drop::{Allowed, Landing, Place, landing, plan};
use crate::ui::sidebar_groups::INDENT;
use crate::ui::sidebar_layout::Layout;
use crate::ui::widgets;

pub(crate) struct Drag {
    pub dragged: Dragged,
    pub from: Zone,
    /// The drop among groups last planned: a pointer at rest plans nothing again.
    planned: Option<Planned>,
}

struct Planned {
    layout: Arc<Layout>,
    landing: Landing,
    /// None when the server cannot be asked for it.
    steps: Option<Vec<Step>>,
}

impl Drag {
    pub(crate) fn new(dragged: Dragged, from: Zone) -> Self {
        Self {
            dragged,
            from,
            planned: None,
        }
    }
}

/// What a drop does where the pointer is: its badge, and how.
struct Outcome {
    label: String,
    icon: Glyph,
    /// Where the insertion line goes, on the screen, and how far it is indented.
    line: Option<(f32, f32)>,
    run: Run,
}

enum Run {
    /// Moves the thread to another section.
    Section(Zone),
    Steps(Vec<Step>),
}

/// An icon of the interface's set, or of the whole Lucide set.
#[derive(Clone, Copy)]
enum Glyph {
    Own(&'static str),
    Lucide(&'static str),
}

impl Glyph {
    fn paint(self, ui: &Ui, center: Pos2, size: f32, color: Color32) {
        let rect = Rect::from_center_size(center, Vec2::splat(size));
        match self {
            Glyph::Own(name) => theme::paint_icon(ui, name, rect, size, color),
            Glyph::Lucide(name) => crate::ui::lucide::paint(ui, rect, name, color),
        }
    }
}

/// `resolveSidebarDropVerb`: what a drop from `from` on `to` does, with its
/// badge's icon.
pub(crate) fn verb(from: Zone, to: Zone) -> Option<(&'static str, &'static str)> {
    match (from, to) {
        (a, b) if a == b => None,
        (_, Zone::Pinned) if from != Zone::Settled && from != Zone::Snoozed => Some(("Pin", "pin")),
        (_, Zone::Settled) => Some(("Settle", "circle-check")),
        (Zone::Pinned, Zone::Active) => Some(("Unpin", "pin-off")),
        (Zone::Settled, Zone::Active) => Some(("Un-settle", "undo-2")),
        (Zone::Snoozed, Zone::Active) => Some(("Wake", "alarm-clock-off")),
        _ => None,
    }
}

fn section_outcome(from: Zone, to: Zone) -> Option<Outcome> {
    let (label, icon) = verb(from, to)?;
    Some(Outcome {
        label: label.to_owned(),
        icon: Glyph::Own(icon),
        line: None,
        run: Run::Section(to),
    })
}

/// A group's name as the drop's badge has room for it.
fn shortened(name: &str) -> String {
    const ROOM: usize = 24;
    let mut chars = name.chars();
    let start: String = chars.by_ref().take(ROOM).collect();
    match chars.next() {
        Some(_) => format!("{}…", start.trim_end()),
        None => start,
    }
}

impl App {
    /// A row's response: a drag past the threshold picks it up.
    pub(crate) fn sidebar_row_drag(
        &mut self,
        response: &egui::Response,
        thread: &Thread,
        section: Zone,
    ) {
        if response.drag_started() && self.renaming.is_none() {
            let thread = Dragged::Thread(thread.id.clone());
            self.sidebar_drag = Some(Drag::new(thread, section));
        }
    }

    /// What a drop at `pointer`, over the section `to`, would do.
    fn drop_outcome(&mut self, to: Zone, pointer: Pos2) -> Option<Outcome> {
        let drag = self.sidebar_drag.as_ref()?;
        let from = drag.from;
        let layout = self.organize.layout.clone()?;
        let group = match &drag.dragged {
            // A group moves within its section.
            Dragged::Group(_) if to != from => return None,
            Dragged::Group(id) => Some(id.clone()),
            Dragged::Thread(id) => {
                let thread = layout.listed.iter().find(|thread| thread.id == *id)?;
                thread.group.as_ref().map(|group| group.id.clone())
            }
        };
        let of_cards = |zone: Zone| matches!(zone, Zone::Pinned | Zone::Active);
        if of_cards(from) && of_cards(to) {
            let y = pointer.y - self.organize.tops[to as usize];
            let landing = landing(&layout, to, &drag.dragged, y)?;
            let (label, icon, indent) = match (landing.place, &drag.dragged) {
                (Place::Inside { heading, .. }, _) => {
                    let target = &layout.headings[heading].group;
                    let label = match &group {
                        Some(group) if *group == target.id => "Move".to_owned(),
                        Some(_) => format!("Move to {}", shortened(&target.name)),
                        None => format!("Add to {}", shortened(&target.name)),
                    };
                    (label, "list-tree", INDENT)
                }
                (_, Dragged::Group(_)) => ("Move".to_owned(), "list-tree", 0.0),
                _ if group.is_some() => ("Remove from group".to_owned(), "ungroup", 0.0),
                // The rows out of groups keep the client's own order.
                _ => return section_outcome(from, to),
            };
            let line = landing
                .mark
                .map(|mark| (self.organize.tops[to as usize] + mark, indent));
            return Some(Outcome {
                label,
                icon: Glyph::Lucide(icon),
                line,
                run: Run::Steps(self.planned(layout, landing)?),
            });
        }
        section_outcome(from, to)
    }

    /// The commands of a drop at `landing`, planned once for as long as the pointer stays there.
    fn planned(&mut self, layout: Arc<Layout>, landing: Landing) -> Option<Vec<Step>> {
        let allowed = Allowed {
            pin: self.capability("threadPinning"),
            order_pinned: self.capability("threadPinReorder"),
            order_active: self.capability("threadActiveReorder"),
        };
        let drag = self.sidebar_drag.as_mut()?;
        let known = drag
            .planned
            .take()
            .filter(|planned| planned.landing == landing && Arc::ptr_eq(&planned.layout, &layout));
        let planned = drag.planned.insert(known.unwrap_or_else(|| Planned {
            steps: plan(&layout, &drag.dragged, &landing, allowed, self.now),
            layout,
            landing,
        }));
        planned.steps.clone()
    }

    /// The zone under `pointer` among this frame's sections.
    fn zone_at(&self, pointer: Pos2) -> Option<Zone> {
        self.sidebar_zones
            .iter()
            .find(|(_, rect)| rect.contains(pointer))
            .map(|(zone, _)| *zone)
    }

    /// While dragging: the target's mark and the card at the pointer; on
    /// release, the drop. `list` is the thread list's rect.
    pub(crate) fn sidebar_drag_frame(&mut self, ui: &mut Ui, list: Rect) {
        let Some(drag) = &self.sidebar_drag else {
            return;
        };
        let from = drag.from;
        let thread = match &drag.dragged {
            Dragged::Thread(id) => self.state.threads.iter().find(|t| t.id == *id).cloned(),
            Dragged::Group(_) => None,
        };
        let title = match (&drag.dragged, &thread) {
            (_, Some(thread)) => Some(thread.title.trim()),
            (Dragged::Group(id), _) => {
                let layout = self.organize.layout.as_ref();
                let heading = layout.and_then(|layout| layout.heading(from, id));
                heading.map(|heading| heading.group.name.trim())
            }
            _ => None,
        };
        // Gone from the list, or the drag is given up.
        let Some(title) = title
            .map(str::to_owned)
            .filter(|_| !ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        else {
            self.sidebar_drag = None;
            return;
        };
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let released = ui.input(|i| !i.pointer.primary_down());
        // Out of the list sideways, it carries the thread as context.
        let context = pointer.is_some_and(|p| p.x < list.left() || p.x > list.right());
        let target = pointer.filter(|_| !context).and_then(|p| self.zone_at(p));
        let outcome = target
            .zip(pointer)
            .and_then(|(to, pointer)| self.drop_outcome(to, pointer));
        let over_composer = pointer
            .filter(|_| context && thread.is_some())
            .and_then(|at| self.composer_at(at));
        if released {
            self.sidebar_drag = None;
            match (outcome.map(|outcome| outcome.run), &thread) {
                (_, Some(thread)) if let Some((composer, _)) = over_composer => {
                    self.in_composer(&composer, |app| app.add_thread_context(thread));
                }
                (Some(Run::Steps(steps)), _) => self.dispatch_chain(steps),
                (Some(Run::Section(to)), Some(thread)) => self.apply_drop(thread, from, to),
                _ => {}
            }
            return;
        }
        ui.ctx().request_repaint();
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("sidebar-drag"),
        ));
        // Where it lands among a group's rows.
        if let Some((y, indent)) = outcome.as_ref().and_then(|outcome| outcome.line) {
            let line = Rect::from_min_max(
                Pos2::new(list.left() + 8.0 + indent, y - 1.5),
                Pos2::new(list.right() - 8.0, y + 0.5),
            );
            painter
                .with_clip_rect(list)
                .rect_filled(line, CornerRadius::same(1), theme::primary());
        }
        // The target section, marked in the primary color.
        if let (Some(to), Some(_)) = (target.filter(|to| *to != from), &outcome)
            && let Some((_, rect)) = self.sidebar_zones.iter().find(|(zone, _)| *zone == to)
        {
            let primary = theme::primary();
            painter.rect(
                *rect,
                CornerRadius::same(8),
                theme::alpha(primary, 0.05),
                Stroke::new(1.0, theme::alpha(primary, 0.4)),
                StrokeKind::Inside,
            );
            // The shelves name themselves; the cards' sections get a label.
            let label = match to {
                Zone::Pinned => "Pinned",
                Zone::Active => "Active",
                Zone::Snoozed | Zone::Settled => "",
            };
            painter.text(
                Pos2::new(rect.left() + 8.0, rect.top() + 4.0),
                egui::Align2::LEFT_TOP,
                label,
                font(12.0, Weight::Medium),
                primary,
            );
        }
        if let Some((_, rect)) = over_composer {
            painter.rect(
                rect,
                CornerRadius::same(24),
                theme::alpha(theme::accent(), 0.45),
                Stroke::new(1.0, theme::alpha(theme::primary(), 0.7)),
                StrokeKind::Inside,
            );
        }
        let Some(pointer) = pointer else {
            return;
        };
        // The card: the title and, in the list, the drop's badge; outside it
        // the context ghost (`ThreadContextDragGhost`).
        let title = if title.is_empty() {
            "Thread".to_owned()
        } else {
            title
        };
        let small = font(14.0, Weight::Regular);
        let title_width = widgets::text_width(ui, &title, small.clone()).min(200.0);
        let badge_width = outcome.as_ref().map_or(0.0, |outcome| {
            8.0 + 12.0
                + 4.0
                + widgets::text_width(ui, &outcome.label, font(11.0, Weight::Medium))
                + 6.0
                + 12.0
        });
        let rect = Rect::from_min_size(
            pointer + Vec2::new(12.0, 12.0),
            Vec2::new(12.0 + 16.0 + 8.0 + title_width + badge_width + 12.0, 36.0),
        );
        painter.add(
            egui::epaint::Shadow {
                offset: [0, 6],
                blur: 16,
                spread: 0,
                color: Color32::from_black_alpha(80),
            }
            .as_shape(rect, CornerRadius::same(10)),
        );
        painter.rect(
            rect,
            CornerRadius::same(10),
            theme::popover(),
            Stroke::new(1.0, theme::border()),
            StrokeKind::Inside,
        );
        let child = ui.new_child(
            egui::UiBuilder::new()
                .layer_id(painter.layer_id())
                .max_rect(rect),
        );
        let kind = match &thread {
            Some(_) => Glyph::Own("messages-square"),
            None => Glyph::Lucide("list-tree"),
        };
        let at = Pos2::new(rect.left() + 20.0, rect.center().y);
        kind.paint(&child, at, 16.0, theme::secondary_label());
        widgets::text_in(
            &child,
            Rect::from_min_size(
                Pos2::new(rect.left() + 36.0, rect.top()),
                Vec2::new(title_width, rect.height()),
            ),
            &title,
            small,
            theme::foreground(),
        );
        if let Some(outcome) = &outcome {
            let primary = theme::primary();
            let b = Rect::from_min_size(
                Pos2::new(rect.right() - badge_width, rect.center().y - 10.0),
                Vec2::new(badge_width - 12.0, 20.0),
            );
            painter.rect(
                b,
                CornerRadius::same(6),
                theme::alpha(primary, 0.1),
                Stroke::new(1.0, theme::alpha(primary, 0.4)),
                StrokeKind::Inside,
            );
            let at = Pos2::new(b.left() + 6.0 + 6.0, b.center().y);
            outcome.icon.paint(&child, at, 12.0, primary);
            widgets::text_in(
                &child,
                Rect::from_min_max(Pos2::new(b.left() + 22.0, b.top()), b.max),
                &outcome.label,
                font(11.0, Weight::Medium),
                primary,
            );
        }
    }

    /// Runs a drop's commands.
    fn apply_drop(&mut self, thread: &Thread, from: Zone, to: Zone) {
        match (from, to) {
            (_, Zone::Pinned) => {
                let pin = self.pin_command(&thread.id);
                self.dispatch_titled(pin, "Failed to pin thread");
            }
            (_, Zone::Settled) => {
                let settle = crate::model::command("thread.settle", &thread.id);
                self.park(&thread.id, settle, crate::ui::park::Park::Settle, &[]);
            }
            (Zone::Pinned, Zone::Active) => self.unpin(thread),
            (Zone::Settled, Zone::Active) => {
                let mut command = crate::model::command("thread.unsettle", &thread.id);
                command["reason"] = serde_json::json!("user");
                self.dispatch_titled(command, "Failed to un-settle thread");
            }
            (Zone::Snoozed, Zone::Active) => {
                let mut command = crate::model::command("thread.unsnooze", &thread.id);
                command["reason"] = serde_json::json!("user");
                self.dispatch_titled(command, "Failed to wake thread");
            }
            _ => {}
        }
    }

    /// `thread` as a prompt holds it: its context record, and the text of its chip.
    fn thread_reference(&self, thread: &Thread) -> (serde_json::Value, String) {
        let environment = self.state.config["environment"]["environmentId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let record =
            crate::ui::composer_context::thread_record(&thread.id, &environment, &thread.title);
        let reference = crate::ui::composer_context::format_reference(
            "thread",
            record["contextId"].as_str().unwrap_or_default(),
            record["label"].as_str().unwrap_or_default(),
        );
        (record, reference)
    }

    /// `thread`'s context chip at the end of the draft of `composer`, which is not on screen.
    pub(crate) fn add_thread_to_draft(&mut self, composer: &str, thread: &Thread) {
        let (record, reference) = self.thread_reference(thread);
        let draft = crate::ui::drafts::ComposerDraft {
            text: format!("{reference} "),
            contexts: vec![record],
            ..Default::default()
        };
        self.return_to_composer(composer, draft);
    }

    /// A thread dropped on the composer, or a side chat added to its parent's: its context chip at
    /// the end of the prompt, which a queued message open there sets aside.
    pub(crate) fn add_thread_context(&mut self, thread: &Thread) {
        if self.selected.as_deref() == Some(thread.id.as_str()) {
            return;
        }
        let (record, reference) = self.thread_reference(thread);
        let id = record["contextId"].clone();
        let (text, contexts) = match &mut self.queue.editing {
            Some(edit) => (&mut edit.saved.text, &mut edit.saved.contexts),
            None => (&mut self.composer, &mut self.composer_contexts),
        };
        if !contexts.iter().any(|r| r["contextId"] == id) {
            contexts.push(record);
        }
        if !text.is_empty() && !text.ends_with(char::is_whitespace) {
            text.push(' ');
        }
        text.push_str(&reference);
        text.push(' ');
        self.attachment_changed();
        self.say_where_it_went();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_read_like_upstream() {
        assert_eq!(verb(Zone::Active, Zone::Pinned).map(|v| v.0), Some("Pin"));
        assert_eq!(verb(Zone::Pinned, Zone::Active).map(|v| v.0), Some("Unpin"));
        assert_eq!(
            verb(Zone::Settled, Zone::Active).map(|v| v.0),
            Some("Un-settle")
        );
        assert_eq!(verb(Zone::Snoozed, Zone::Active).map(|v| v.0), Some("Wake"));
        assert_eq!(
            verb(Zone::Pinned, Zone::Settled).map(|v| v.0),
            Some("Settle")
        );
        assert_eq!(verb(Zone::Active, Zone::Active), None);
        assert_eq!(verb(Zone::Active, Zone::Snoozed), None);
    }
}
