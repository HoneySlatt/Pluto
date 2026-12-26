//! Thread groups in the sidebar (`sidebar/SidebarThreadGroup.tsx`, the outline rows of
//! `SidebarThreadRow.tsx`): a group's heading, which folds it and carries the group's menu, and
//! its members' rows, joined to the heading by a line.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2,
};
use pluto_core::thread_groups::{Section, ThreadGroup};
use serde_json::json;

use crate::app::App;
use crate::model::{Project, Thread, command};
use crate::theme::{self, Weight, font};
use crate::ui::context_menu::{self, Item};
use crate::ui::park::Park;
use crate::ui::settings_parts::show_focus;
use crate::ui::shown_items::RowItems;
use crate::ui::sidebar::{RowState, Status, status_look};
use crate::ui::sidebar_drag::{Drag, Dragged};
use crate::ui::sidebar_drop::{pin_at, top_keys};
use crate::ui::sidebar_keys::{Kind, line_id};
use crate::ui::sidebar_layout::{FOLDS, Heading, is_shelf};
use crate::ui::thread_menu::{lucide_item, snooze_items};
use crate::ui::{project_icon, widgets};

/// How far a group's rows stand in (`ps-5`).
pub(crate) const INDENT: f32 = 20.0;
/// Where the line that joins them runs, and how far it reaches toward a row (`start-3`, `w-2`).
const RAIL: f32 = 12.0;
const BRANCH: f32 = 8.0;
/// The middle of a member's title, from the top of its slot.
const TITLE_MIDDLE: f32 = 18.0;

/// The open menu of a heading.
pub(crate) struct HeadingMenu {
    section: Section,
    group: String,
    state: context_menu::State,
}

/// A stand-in project that wears `icon`: a group's icon has the format of a project's. One this
/// client does not know shows as a question mark.
pub(crate) fn wearing(icon: &serde_json::Value) -> Project {
    let known = matches!(icon["kind"].as_str(), Some("lucide" | "emoji" | "monogram"));
    Project {
        project_icon: Some(match known {
            true => icon.clone(),
            false => json!({"kind": "lucide", "name": "circle-question-mark", "color": "gray"}),
        }),
        ..Project::default()
    }
}

/// How urgent a member's status is on its group's heading, the lowest first; none at rest.
fn urgency(status: Status) -> Option<u8> {
    match status {
        Status::Input => Some(0),
        Status::Approval => Some(1),
        Status::Limited => Some(2),
        Status::Failed => Some(3),
        Status::Working => Some(4),
        Status::Waiting => Some(5),
        Status::Ready => None,
    }
}

impl App {
    /// `resolveHeadingStatus`: the most urgent status among `members`, else that one of them is
    /// done and unread.
    fn heading_status(
        &self,
        members: &[Arc<Thread>],
    ) -> Option<(&'static str, &'static str, Color32)> {
        let ranked = members.iter().filter_map(|thread| {
            let status = self.row_status(thread);
            Some((urgency(status)?, status, thread))
        });
        if let Some((_, status, thread)) = ranked.min_by_key(|(rank, ..)| *rank) {
            let (label, icon, color) = status_look(thread, status, false, false)?;
            let color = match status {
                Status::Waiting => theme::BLUE_400,
                _ => color,
            };
            return Some((label, icon, color));
        }
        let unread = members.iter().find(|thread| self.is_unread(thread))?;
        status_look(unread, Status::Ready, false, true)
    }

    /// The color of the group's icon behind its rows, when the user asked for it. An emoji has
    /// none.
    fn group_tint(&self, group: &ThreadGroup) -> Option<Color32> {
        if self.client_settings["sidebarThreadGroupTint"] != true {
            return None;
        }
        let icon = group.icon().filter(|icon| icon["kind"] != "emoji")?;
        let color = project_icon::color_named(icon["color"].as_str()?)?;
        Some(theme::alpha(color, 0.1))
    }

    /// A group's heading: its fold, icon, name, wake time, pull requests, then its count or,
    /// while it is folded, its most urgent status.
    pub(crate) fn group_heading(&mut self, ui: &mut Ui, slot: Rect, heading: &Heading) {
        let group = &heading.group;
        let salt = (heading.section as usize, group.id.as_str());
        // `pt-1`.
        let rect = Rect::from_min_max(slot.min + Vec2::new(0.0, 4.0), slot.max);
        if let Some(tint) = self.group_tint(group) {
            let below = if heading.folded { 8 } else { 0 };
            let corners = CornerRadius {
                nw: 8,
                ne: 8,
                sw: below,
                se: below,
            };
            ui.painter().rect_filled(rect, corners, tint);
        }
        let line = (Kind::Heading(heading.section), group.id.as_str());
        let id = line_id(ui, line, heading.section);
        let response = ui.interact(rect, id, Sense::click_and_drag());
        response.widget_info(|| {
            let kind = egui::WidgetType::CollapsingHeader;
            egui::WidgetInfo::selected(kind, ui.is_enabled(), !heading.folded, &group.name)
        });
        if response.drag_started() && !is_shelf(heading.section) {
            let dragged = Dragged::Group(group.id.clone());
            self.sidebar_drag = Some(Drag::new(dragged, heading.section));
        }
        let menu_open = matches!(&self.organize.heading_menu,
            Some(menu) if menu.section == heading.section && menu.group == group.id);
        // The open menu holds the hover; a sweep takes it.
        let hovered = menu_open || (response.contains_pointer() && self.sidebar_sweep.is_none());
        if hovered {
            ui.painter()
                .rect_filled(rect, widgets::radius(8.0), theme::accent());
        }
        show_focus(ui, &response, rect.shrink(2.0), 6);
        self.hold(ui, &response, line);
        self.follow_line(ui, line, slot);
        let right = self.heading_end(ui, rect, heading, hovered, salt);
        let middle = rect.center().y;
        let mut x = rect.left() + 6.0;
        let square = |x: f32, size: f32| {
            Rect::from_min_size(Pos2::new(x, middle - size / 2.0), Vec2::splat(size))
        };
        let chevron = if heading.folded {
            "chevron-right"
        } else {
            "chevron-down"
        };
        theme::paint_icon(ui, chevron, square(x, 12.0), 12.0, theme::sidebar_icon());
        x += 12.0 + 8.0;
        if let Some(icon) = group.icon() {
            project_icon::paint(ui, square(x, 16.0), &wearing(icon));
            x += 16.0 + 8.0;
        }
        let color = if heading.open || hovered {
            theme::sidebar_foreground()
        } else {
            theme::alpha(theme::sidebar_foreground(), 0.75)
        };
        let name = widgets::galley_truncated(
            ui,
            &group.name,
            font(14.0, Weight::Medium),
            color,
            20.0,
            right - 8.0 - x,
        );
        let cut = name.elided;
        let at = Pos2::new(x, middle - name.size().y / 2.0);
        ui.painter().galley(at, name, color);
        let response = if cut && !menu_open {
            response.on_hover_text(&group.name)
        } else {
            response
        };
        self.heading_clicked(ui, &response, heading);
    }

    fn heading_clicked(&mut self, ui: &Ui, response: &Response, heading: &Heading) {
        if self.pressed(ui, response) {
            let folds = heading
                .section
                .turn(&heading.group.id, &self.thread_group_folds());
            self.client_settings[FOLDS] = json!(folds);
            self.save_client_settings();
        }
        if response.secondary_clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            self.open_heading_menu(heading, context_menu::State::new(at));
        }
    }

    fn open_heading_menu(&mut self, heading: &Heading, state: context_menu::State) {
        self.open_menu = None;
        self.open_snooze_menu();
        self.organize.heading_menu = Some(HeadingMenu {
            section: heading.section,
            group: heading.group.id.clone(),
            state,
        });
    }

    /// The right end of a heading; returns where it starts.
    fn heading_end(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        heading: &Heading,
        hovered: bool,
        salt: (usize, &str),
    ) -> f32 {
        let small = font(12.0, Weight::Regular);
        let middle = rect.center().y;
        let square = |right: f32, size: f32| {
            Rect::from_min_size(
                Pos2::new(right - size, middle - size / 2.0),
                Vec2::splat(size),
            )
        };
        let number = |ui: &Ui, right: f32, text: &str, color: Color32| {
            let width = widgets::tabular_width(ui, text, small.clone());
            let at = Pos2::new(right - width, middle - 8.0);
            widgets::tabular_text(ui, at, text, small.clone(), color, 16.0);
            right - width
        };
        let mut right = rect.right() - 10.0;
        let status = heading
            .folded
            .then(|| self.heading_status(&heading.members))
            .flatten();
        let count = heading.members.len().to_string();
        let width = match status {
            Some(_) => 16.0,
            None => widgets::tabular_width(ui, &count, small.clone()).max(12.0),
        };
        let button =
            Rect::from_center_size(Pos2::new(rect.right() - 16.0, middle), Vec2::splat(24.0));
        let id = ("group-actions", salt);
        let name = format!("Group actions for {}", heading.group.name);
        // Shown over the count or the status while the heading is hovered. The keyboard finds it at
        // rest too, which shows it.
        let acting = hovered || ui.memory(|memory| memory.has_focus(ui.id().with(id)));
        let actions = if acting {
            let color = theme::sidebar_muted();
            widgets::icon_button(ui, button, id, "ellipsis", 16.0, color, &name)
        } else {
            let hidden = ui.interact(button, ui.id().with(id), Sense::click());
            hidden.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &name)
            });
            hidden
        };
        show_focus(ui, &actions, button, 8);
        let line = (Kind::Heading(heading.section), heading.group.id.as_str());
        self.hold(ui, &actions, line);
        if self.pressed(ui, &actions) {
            let below = Pos2::new(button.right(), button.bottom() + 4.0);
            self.open_heading_menu(heading, context_menu::State::new(below).aligned_end());
        }
        match status {
            _ if acting => {}
            Some((label, icon, color)) => {
                let slot = square(right, 16.0);
                theme::paint_icon(ui, icon, slot, 16.0, color);
                ui.interact(slot, ui.id().with(("group-status", salt)), Sense::hover())
                    .on_hover_text(label);
            }
            None => {
                let text = widgets::tabular_width(ui, &count, small.clone());
                let color = theme::secondary_label();
                number(ui, right - (width - text) / 2.0, &count, color);
            }
        }
        right -= width;
        if heading.pull_requests > 0 {
            let color = theme::secondary_label();
            let count = heading.pull_requests.to_string();
            right = number(ui, right - 8.0, &count, color) - 2.0;
            let icon = square(right, 12.0);
            theme::paint_icon(ui, "git-pull-request-arrow", icon, 12.0, color);
            right = icon.left();
        }
        if let Some(until) = &heading.wake {
            let label = crate::snooze::wake_label(until, self.now);
            right = number(ui, right - 8.0, &label, theme::BLUE_400) - 4.0;
            let icon = square(right, 12.0);
            theme::paint_icon(ui, "clock", icon, 12.0, theme::BLUE_400);
            right = icon.left();
        }
        right
    }

    /// A member's row under its heading, `last` where the group's rows end.
    pub(crate) fn group_member(
        &mut self,
        ui: &mut Ui,
        slot: Rect,
        thread: &Thread,
        heading: &Heading,
        last: bool,
        items: RowItems,
    ) {
        // It crosses the gap above the row.
        let top = slot.top() - 1.0;
        if let Some(tint) = self.group_tint(&heading.group) {
            let below = if last { 8 } else { 0 };
            let corners = CornerRadius {
                sw: below,
                se: below,
                ..CornerRadius::ZERO
            };
            let behind = Rect::from_min_max(Pos2::new(slot.left(), top), slot.max);
            ui.painter().rect_filled(behind, corners, tint);
        }
        paint_rail(ui, slot, top, heading.open, last);
        let rect = Rect::from_min_max(slot.min + Vec2::new(INDENT, 0.0), slot.max);
        if is_shelf(heading.section) {
            let tells_wake = heading.wake.is_none();
            self.slim_row(ui, rect, thread, heading.section, tells_wake);
        } else {
            self.member_row(ui, rect, thread, heading.section, items);
        }
    }

    /// A member in Pinned or Active: its title over what a card shows last. The status shows by
    /// its icon alone, to leave the title its room.
    fn member_row(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        thread: &Thread,
        section: Section,
        items: RowItems,
    ) {
        let response = ui.interact(
            rect,
            line_id(ui, (Kind::Thread, &thread.id), section),
            Sense::click_and_drag(),
        );
        self.sidebar_row_drag(&response, thread, section);
        let row = self.row_state(ui, &response, thread);
        self.row_surface(ui, rect, thread, &row);
        let line = Rect::from_min_max(
            Pos2::new(rect.left() + 12.0, rect.top() + 6.0),
            Pos2::new(rect.right() - 10.0, rect.top() + 30.0),
        );
        let middle = line.center().y;
        let end = self.member_end(ui, line, thread, section, &row);
        let mut x = line.left();
        if let Some(project) = self.state.project(&thread.project_id).cloned() {
            let icon = Rect::from_min_size(Pos2::new(x, middle - 8.0), Vec2::splat(16.0));
            project_icon::paint(ui, icon, &project);
            x += 16.0 + 10.0;
        }
        if !row.active && self.has_draft(&thread.id) {
            self.draft_pen(ui, Pos2::new(x, middle - 6.0), &thread.id);
            x += 12.0 + 6.0;
        }
        let weight = if row.recede {
            Weight::Regular
        } else {
            Weight::Medium
        };
        let pinned = thread.pinned_at.is_some();
        let room = end - 6.0 - if pinned { 16.0 } else { 0.0 };
        let title = Rect::from_min_max(
            Pos2::new(x, line.top()),
            Pos2::new(room.max(x + 1.0), line.bottom()),
        );
        if !self.rename_editor(ui, &thread.id, title) {
            let color = row.title_color(thread);
            let width = widgets::text_in(ui, title, &thread.title, font(14.0, weight), color);
            if pinned {
                let at = Pos2::new(title.left() + width + 4.0, middle - 6.0);
                self.pin_glyph(ui, at, thread);
            }
        }
        if items.any_details() {
            let details = Rect::from_min_max(
                Pos2::new(line.left(), line.bottom()),
                Pos2::new(line.right(), line.bottom() + 16.0),
            );
            self.row_details(ui, details, thread, items);
        }
        self.row_end(ui, rect, &response, thread, row.hovered);
    }

    /// The end of a member's title line: its actions while the pointer or the keyboard is on it, else
    /// its status. Returns where it starts.
    fn member_end(
        &mut self,
        ui: &mut Ui,
        line: Rect,
        thread: &Thread,
        section: Section,
        row: &RowState,
    ) -> f32 {
        let mut right = line.right();
        let slot = |right: f32| {
            let min = Pos2::new(right - 24.0, line.center().y - 10.0);
            Rect::from_min_size(min, Vec2::new(24.0, 20.0))
        };
        let acting = row.acting || self.card_snooze_open(thread);
        if acting && self.capability("threadSettlement") {
            let settle = slot(right + 5.0);
            let response = ui
                .interact(
                    settle,
                    ui.id().with(("settle", &thread.id)),
                    Sense::click_and_drag(),
                )
                .on_hover_text("Settle thread");
            self.sweep_button(&response, thread, "settle", section);
            self.thread_button(ui, &response, settle, "Settle thread", thread);
            let color = if response.hovered() {
                theme::foreground()
            } else {
                theme::sidebar_muted()
            };
            theme::paint_icon(ui, "check", settle, 14.0, color);
            if self.pressed(ui, &response) {
                let settle = command("thread.settle", &thread.id);
                self.park(&thread.id, settle, Park::Settle, &[]);
            }
            right = settle.left();
        }
        if acting && self.can_snooze(thread) {
            let clock = slot(right);
            self.card_snooze_button(ui, clock, thread);
            right = clock.left();
        }
        if let Some((label, icon, color)) = row.look(thread)
            && (!acting || label == "Woke")
        {
            let status = Rect::from_min_size(
                Pos2::new(right - 16.0, line.center().y - 8.0),
                Vec2::splat(16.0),
            );
            theme::paint_icon(ui, icon, status, 16.0, color);
            let (salt, sense, tip) = match &row.woke {
                Some(_) if label == "Woke" => ("woke", Sense::click(), "Dismiss Woke notification"),
                _ => ("status", Sense::hover(), label),
            };
            let response = ui
                .interact(status, ui.id().with((salt, &thread.id)), sense)
                .on_hover_text(tip);
            if salt == "woke" {
                self.thread_button(ui, &response, status, "Woke from snooze", thread);
            }
            if self.pressed(ui, &response)
                && let Some(at) = &row.woke
            {
                self.acknowledge_woke(&thread.id, at);
            }
            right = status.left();
        }
        right
    }

    fn heading_menu_items(&self, heading: &Heading) -> Vec<Item> {
        let mut items = Vec::new();
        // Pinning brings back a snoozed or settled thread: the shelves do not offer it.
        if self.capability("threadPinning") && !is_shelf(heading.section) {
            items.push(match heading.section {
                Section::Pinned => Item::new("unpin", "Unpin group").icon("pin-off"),
                _ => Item::new("pin", "Pin group").icon("pin"),
            });
        }
        if self.capability("threadSettlement") {
            items.push(match heading.section {
                Section::Settled => Item::new("reopen", "Reopen group").icon("undo-2"),
                _ => Item::new("settle", "Settle group").icon("circle-check"),
            });
        }
        if self.capability("threadSnooze") {
            items.push(match heading.section {
                Section::Snoozed => Item::new("wake", "Wake group").icon("alarm-clock-off"),
                _ => Item {
                    disabled: !heading.members.iter().all(|thread| self.can_snooze(thread)),
                    children: snooze_items(&self.organize.snooze_menu),
                    ..Item::new("snooze", "Snooze group").icon("clock")
                },
            });
        }
        items.push(Item::new("edit", "Edit group").icon("pencil").separated());
        items.push(lucide_item("dissolve", "Ungroup threads", "ungroup"));
        items
    }

    pub(crate) fn heading_menu(&mut self, ui: &mut Ui) {
        let Some(menu) = self.organize.heading_menu.take() else {
            return;
        };
        let layout = self.sidebar_layout();
        // The group can go while its menu is open.
        let Some(heading) = layout.heading(menu.section, &menu.group) else {
            return;
        };
        let mut open = Some(menu.state);
        let clicked = context_menu::show(ui, &mut open, &self.heading_menu_items(heading));
        if let Some(state) = open {
            self.organize.heading_menu = Some(HeadingMenu {
                section: menu.section,
                group: menu.group,
                state,
            });
        }
        if let Some(clicked) = clicked {
            self.heading_action(heading, &clicked);
        }
    }

    fn heading_action(&mut self, heading: &Heading, action: &str) {
        let members = &heading.members;
        let ids: Vec<String> = members.iter().map(|thread| thread.id.clone()).collect();
        if let Some(option) = action.strip_prefix("snooze:") {
            self.snooze_threads(option, ids);
            return;
        }
        let mut send_all = |kind: &str, failure: &'static str| {
            for id in &ids {
                let mut back = command(kind, id);
                back["reason"] = json!("user");
                self.dispatch_titled(back, failure);
            }
        };
        match action {
            "reopen" => send_all("thread.unsettle", "Failed to un-settle thread"),
            "wake" => send_all("thread.unsnooze", "Failed to wake thread"),
            "settle" => {
                for id in &ids {
                    let settle = command("thread.settle", id);
                    self.park(id, settle, Park::Settle, &ids);
                }
            }
            "pin" => {
                let keys = match self.capability("threadPinReorder") {
                    true => top_keys(&self.state.threads, ids.len()),
                    false => vec![None; ids.len()],
                };
                // Without keys, each pin goes to the top: the last member goes first.
                for (id, key) in ids.iter().zip(&keys).rev() {
                    self.dispatch_titled(pin_at(id, key.as_deref()), "Failed to pin thread");
                }
            }
            "unpin" => self.unpin_group(&heading.group),
            "edit" => self.open_group_editor(&heading.group),
            "dissolve" => self.open_group_dissolve(&heading.group),
            _ => {}
        }
    }

    /// Unpins every pinned thread of `group`, those the list does not show in Pinned included:
    /// one of them would bring the group back there as soon as it wakes.
    fn unpin_group(&mut self, group: &ThreadGroup) {
        let pinned: Vec<Arc<Thread>> = self
            .group_threads(&group.id)
            .into_iter()
            .filter(|thread| thread.pinned_at.is_some() && thread.archived_at.is_none())
            .collect();
        if self.client_settings["confirmThreadUnpin"] != true {
            for thread in &pinned {
                self.unpin(thread);
            }
            return;
        }
        let mut commands = pinned
            .iter()
            .map(|thread| command("thread.unpin", &thread.id));
        if let Some(first) = commands.next() {
            self.confirm = Some(crate::ui::thread_menu::Confirm {
                title: format!("Unpin group \"{}\"?", group.name),
                message: "This will move the group's threads out of your pinned section.".into(),
                confirm_label: "Unpin",
                command: first,
                more: commands.collect(),
            });
        }
    }

    /// Every thread of the group `id`, those a filter or the archive hides included.
    pub(crate) fn group_threads(&self, id: &str) -> Vec<Arc<Thread>> {
        let of_group = |thread: &&Arc<Thread>| {
            let group = thread.group.as_ref().map(|group| group.id.as_str());
            group == Some(id)
        };
        self.state
            .threads
            .iter()
            .filter(of_group)
            .cloned()
            .collect()
    }
}

/// The line from the heading down to the group's last row, with a branch toward this row's title.
fn paint_rail(ui: &Ui, slot: Rect, top: f32, open: bool, last: bool) {
    // One opaque color: two translucent lines would add up where they meet.
    let share = if open { 0.4 } else { 0.2 };
    let color = theme::mix(theme::sidebar(), theme::sidebar_foreground(), share);
    let stroke = Stroke::new(1.0, color);
    let x = slot.left() + RAIL + 0.5;
    let y = slot.top() + TITLE_MIDDLE;
    if !last {
        ui.painter().vline(x, top..=slot.bottom(), stroke);
    }
    // `rounded-es`.
    const ROUND: f32 = 4.0;
    let bend = (0..=4).map(|step| {
        let angle = std::f32::consts::FRAC_PI_2 * step as f32 / 4.0;
        Pos2::new(
            x + ROUND * (1.0 - angle.cos()),
            y - ROUND * (1.0 - angle.sin()),
        )
    });
    let branch = std::iter::once(Pos2::new(x, top))
        .chain(bend)
        .chain(std::iter::once(Pos2::new(x + BRANCH, y)));
    ui.painter().add(Shape::line(branch.collect(), stroke));
}
