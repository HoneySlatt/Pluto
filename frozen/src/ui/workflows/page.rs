//! The page (`WorkflowsPage.tsx`, `WorkflowInbox.tsx`): its header, the list of what waits or of
//! every run, and why there is nothing to show when there is nothing.

use eframe::egui::{
    self, CornerRadius, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo, WidgetType,
};
use pluto_core::access::counted;
use pluto_core::workflows::{Call, Item, Node, Row, RowKey, SLOTS, Status, Tone};

use super::definitions::Place;
use super::keys::{View, filter_field};
use super::parts::{ago, button_before, empty, item_icon, key_cap, lines, tone_colour};
use super::{Detour, Dialog, Offer, Shown, Standing, Workflows};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::content_search::paint_spinner;
use crate::ui::context_menu;
use crate::ui::settings_parts::{
    Button, Go, Heading, Look, Said, bring, confirm, dialog, hairline, icon_button, show_focus,
};
use crate::ui::usage::segmented;
use crate::ui::widgets;

const GUIDE: &str = "https://github.com/pingdotgg/t3code/blob/main/docs/user/workflows.md";
/// Under this width, the list and the detail take turns.
const NARROW: f32 = 768.0;
/// Under this width of the page, a row leaves its progress out.
const TRACK: f32 = 640.0;
const ROW: f32 = 32.0;
const BAR: f32 = 40.0;
const FOOTER: f32 = 32.0;

/// What chooses the rows, each with a menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Picker {
    Kind,
    Order,
    Workflow,
}

impl App {
    pub(crate) fn workflows_page(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, theme::background());
        self.workflows.facing = None;
        let narrow = rect.width() < NARROW;
        let top = rect.top() + theme::TOPBAR_HEIGHT;
        let bar = Rect::from_min_max(rect.min, Pos2::new(rect.right(), top));
        let body = Rect::from_min_max(Pos2::new(rect.left(), top), rect.max);
        hairline(ui, rect.left(), rect.right(), top - 1.0);

        let offer = self.workflow_offer();
        let connected = self.connected();
        // Until the server has said what it is, nothing tells what it lacks.
        let starting = connected && self.state.config.is_null();
        let offered = offer == Offer::On || !connected;
        let editing = offered && self.workflows.files.place != Place::Runs;
        if editing {
            self.definitions_header(ui, bar, narrow);
        } else {
            self.runs_header(ui, bar, narrow, connected && offered);
        }
        if starting {
            say(ui, body, "Loading workflow runs\u{2026}");
        } else if !offered {
            self.nothing_offered(ui, body, offer);
        } else if editing {
            self.definitions_view(ui, body, narrow);
        } else if !connected {
            self.workflows_away(ui, body);
        } else if let Some(failure) = self.workflow_failure().map(str::to_owned) {
            let title = "Could not load workflow runs";
            if empty(ui, body, title, &failure, &["Try again"]).is_some() {
                self.workflows.live.failure = None;
            }
        } else {
            self.runs_view(ui, body, narrow);
        }
        self.workflow_dialog(ui);
        self.workflows.keyboard.scroll = 0.0;
        self.remember_workflow_focus(ui);
    }

    pub(super) fn workflows_away(&self, ui: &Ui, area: Rect) {
        let title = format!("{} is not connected", self.environment_label());
        let about = "Its workflows show again when it reconnects.";
        empty(ui, area, &title, about, &[]);
    }

    fn nothing_offered(&mut self, ui: &Ui, area: Rect, offer: Offer) {
        if offer == Offer::Missing {
            let title = "This server has no workflows";
            let about = "They came with a later version of it.";
            empty(ui, area, title, about, &[]);
            return;
        }
        let about = "Turn them on for this server in Settings \u{2192} General. A workflow starts \
                     agents on its own, which spends your quota.";
        if empty(ui, area, "Workflows are off", about, &["Open settings"]).is_some() {
            self.open_settings();
        }
    }

    fn runs_header(&mut self, ui: &mut Ui, bar: Rect, narrow: bool, on: bool) {
        let left = self.titlebar_left(bar);
        let title = Rect::from_min_max(
            Pos2::new(left, bar.top() + 16.0),
            Pos2::new(bar.right() - 13.0, bar.top() + 36.0),
        );
        let medium = font(14.0, Weight::Medium);
        widgets::text_in(ui, title, "Workflows", medium, theme::foreground());
        if !on {
            return;
        }
        let name = "Definitions";
        let id = ui.id().with("workflow-definitions");
        let right = bar.right() - 13.0;
        let (opened, end) = if narrow {
            let at = Pos2::new(right - 28.0, bar.top() + 12.0);
            let place = Rect::from_min_size(at, Vec2::splat(28.0));
            let opened = icon_button(ui, place, id, "code-xml", name, true);
            (opened, place.left() - 4.0)
        } else {
            let button = Button::new(name, Look::Outline).icon("code-xml");
            button_before(ui, right, bar.top() + 14.0, id, &button)
        };
        if opened.clicked() {
            self.open_definitions();
        }
        let active = usize::from(!self.workflows.needs_you);
        let labels = ["Needs you", "All runs"];
        let id = "workflow-scope";
        let top = bar.top() + 12.0;
        let (_, clicked) = segmented(ui, end - 2.0, top, &labels, active, false, id);
        for (index, label) in labels.iter().enumerate() {
            if let Some(response) = ui.ctx().read_response(ui.id().with((id, index))) {
                let on = index == active;
                response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, *label));
                show_focus(ui, &response, response.rect, 8);
            }
        }
        if let Some(index) = clicked.filter(|index| *index != active) {
            let state = &mut self.workflows;
            state.release();
            state.needs_you = index == 0;
            state.detour = None;
            state.armed = None;
            state.reading = false;
            state.keyboard.reveal = true;
        }
    }

    fn runs_view(&mut self, ui: &mut Ui, area: Rect, narrow: bool) {
        let mut area = area;
        let loaded = self.workflows.live.listing.loaded.as_ref();
        if loaded.is_some_and(|loaded| loaded.problem.is_some()) {
            area.min.y = self.problem_banner(ui, area);
        }
        let live = &self.workflows.live;
        if live.loaded
            && live.listing.runs.is_empty()
            && live.listing.questions.is_empty()
            && live.listing.workflows == 0
        {
            let about = "A workflow ties agents, code, schedules and questions to you into one run \
                         that survives restarts. Write one under Definitions, or ask an agent to.";
            let buttons = ["Definitions", "Read the guide"];
            match empty(ui, area, "No workflow runs yet", about, &buttons) {
                Some(0) => self.open_definitions(),
                Some(_) => widgets::open_external(GUIDE),
                None => {}
            }
            return;
        }

        let rows = self.workflows.rows();
        let selected = self.workflows.selected(&rows);
        let shown = self.workflows.shown(selected.as_ref());
        // Beside the list, or in its place.
        let is_on_screen = |state: &Workflows| !narrow || state.reading;
        let on_screen = shown.as_ref().filter(|_| is_on_screen(&self.workflows));
        self.workflows.settle_question(ui.ctx(), on_screen);
        let view = View {
            rows: &rows,
            selected: selected.as_ref(),
            shown: shown.as_ref(),
            narrow,
        };
        self.workflow_keys(ui, &view);
        // A key may have changed any of them.
        let rows = self.workflows.rows();
        let selected = self.workflows.selected(&rows);
        self.workflows.keep_place(selected.as_ref());
        let shown = self.workflows.shown(selected.as_ref());
        let on_screen = shown.as_ref().filter(|_| is_on_screen(&self.workflows));
        self.workflows.settle_question(ui.ctx(), on_screen);

        if !narrow {
            let top = area.bottom() - 30.0;
            let legend = Rect::from_min_max(Pos2::new(area.left(), top), area.max);
            self.legend(ui, legend, shown.as_ref());
            area.max.y = top;
        }
        let width = if narrow {
            area.width()
        } else {
            (area.width() * 0.42).clamp(340.0, 620.0)
        };
        let reading = narrow && self.workflows.reading && shown.is_some();
        if !reading {
            let list = Rect::from_min_size(area.min, Vec2::new(width, area.height()));
            self.runs_list(ui, list, &rows, selected.as_ref());
        }
        if narrow && !reading {
            return;
        }
        let mut detail = area;
        if !narrow {
            detail.min.x += width;
            let line = Rect::from_min_size(detail.min, Vec2::new(1.0, detail.height()));
            ui.painter().rect_filled(line, 0.0, theme::border());
            detail.min.x += 1.0;
        }
        match shown {
            Some(shown) => self.workflow_detail(ui, detail, selected.as_ref(), &shown, narrow),
            None if self.workflows.live.loaded && self.workflows.needs_you => {
                self.queue_clear(ui, detail, &rows);
            }
            None => {}
        }
    }

    fn workflow_detail(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        row: Option<&Row>,
        shown: &Shown,
        narrow: bool,
    ) {
        self.read_workflow_run(&shown.run);
        let mut detail = ui.new_child(UiBuilder::new().max_rect(area).id_salt("workflow-detail"));
        detail.set_clip_rect(area.intersect(ui.clip_rect()));
        let ui = &mut detail;
        let mut area = area;
        if let Some(ask) = &shown.ask {
            self.workflows.facing = Some(ask.key());
            area.max.y = self.answers(ui, area, ask);
            if !shown.over {
                self.question_view(ui, area, row, shown, ask, narrow);
                return;
            }
        }
        self.run_view(ui, area, row, shown, narrow);
    }

    /// Returns where the banner ends.
    fn problem_banner(&mut self, ui: &Ui, area: Rect) -> f32 {
        let about = "A workflow file has a problem. The last version that did keeps running.";
        let open = Button::new("Open the file", Look::Outline);
        let width = area.width() - open.width(ui) - 44.0;
        let small = font(12.0, Weight::Regular);
        let colour = theme::error_foreground();
        let about = lines(ui, about, small, colour, width, 4);
        let height = about.size().y.max(24.0) + 16.0;
        let banner = Rect::from_min_size(area.min, Vec2::new(area.width(), height));
        let fill = theme::alpha(theme::error(), 0.04);
        ui.painter().rect_filled(banner, 0.0, fill);
        hairline(ui, area.left(), area.right(), banner.bottom());
        let at = Pos2::new(area.left() + 16.0, banner.center().y - about.size().y / 2.0);
        ui.painter().galley(at.round(), about, colour);
        let id = ui.id().with("workflow-problem");
        let right = area.right() - 13.0;
        let top = banner.center().y - 12.0;
        if button_before(ui, right, top, id, &open).0.clicked() {
            self.open_definitions();
        }
        banner.bottom() + 1.0
    }

    fn runs_list(&mut self, ui: &mut Ui, area: Rect, rows: &[Row], selected: Option<&Row>) {
        let mut child = ui.new_child(UiBuilder::new().max_rect(area).id_salt("workflow-list"));
        child.set_clip_rect(area.intersect(ui.clip_rect()));
        let ui = &mut child;
        let top = self.list_bar(ui, area);
        let bottom = self.list_footer(ui, area, rows);
        let list = Rect::from_min_max(Pos2::new(area.left(), top), Pos2::new(area.right(), bottom));
        if !self.workflows.live.loaded {
            loading(ui, list);
            return;
        }
        let waiting = self.waiting_steps();
        let mut child = ui.new_child(UiBuilder::new().max_rect(list).id_salt("rows"));
        child.set_clip_rect(list.intersect(ui.clip_rect()));
        let reveal = std::mem::take(&mut self.workflows.keyboard.reveal);
        let mut picked = None;
        let mut opened = None;
        ScrollArea::vertical()
            .id_salt(("workflow-rows", self.workflows.needs_you))
            .auto_shrink([false, false])
            .show_viewport(&mut child, |ui, view| {
                let origin = ui.max_rect().min + Vec2::new(0.0, 4.0);
                let place = |index: usize| {
                    let at = origin + Vec2::new(0.0, index as f32 * ROW);
                    Rect::from_min_size(at, Vec2::new(list.width(), ROW))
                };
                let count = waiting.len() + rows.len();
                let size = Vec2::new(list.width() - 1.0, count as f32 * ROW + 8.0);
                ui.allocate_rect(Rect::from_min_size(ui.max_rect().min, size), Sense::hover());
                let first = ((view.top() / ROW).floor().max(0.0) as usize).min(count);
                let last = ((view.bottom() / ROW).ceil().max(0.0) as usize).min(count);
                for index in first..last {
                    if let Some((id, title, asks)) = waiting.get(index) {
                        if waiting_step(ui, place(index), id, title, asks) {
                            opened = Some(id.clone());
                        }
                        continue;
                    }
                    let row = &rows[index - waiting.len()];
                    let current = selected.is_some_and(|picked| picked.key == row.key);
                    if self.run_row(ui, place(index), row, current) {
                        picked = Some(row.clone());
                    }
                }
                let at = rows
                    .iter()
                    .position(|row| selected.is_some_and(|picked| picked.key == row.key));
                if let Some(at) = at.filter(|_| reveal) {
                    bring(ui, place(waiting.len() + at));
                }
            });
        if rows.is_empty() {
            let told = if !self.workflows.needs_you {
                "No run matches the filter."
            } else if self.open_questions() == 0 {
                "Nothing waits on you."
            } else {
                "No question matches the filter."
            };
            let top = list.top() + waiting.len() as f32 * ROW + 32.0;
            let place = Rect::from_min_max(Pos2::new(list.left(), top), list.max);
            centred(ui, place, told);
        }
        if let Some(row) = picked {
            self.workflows.pick(row);
        } else if let Some(thread) = opened {
            self.select_thread(Some(thread));
        }
    }

    /// The steps whose agent waits on the user: nothing in a run's list tells of them. With each
    /// thread, its title and what it asks for.
    fn waiting_steps(&self) -> Vec<(String, String, &'static str)> {
        let threads = self.state.threads.iter();
        let waiting = threads.filter(|one| one.archived_at.is_none() && one.is_waiting_step());
        let told = waiting.map(|thread| {
            let asks = if thread.waits_for_input() {
                "Input needed"
            } else {
                "Approval needed"
            };
            (thread.id.clone(), thread.title.clone(), asks)
        });
        told.collect()
    }

    /// The questions that wait, whatever the filter.
    fn open_questions(&self) -> usize {
        let state = &self.workflows;
        let listed = state.live.listing.questions.iter();
        listed.filter(|ask| state.is_open(&ask.key())).count()
    }

    fn answered_here(&self) -> usize {
        let decisions = self.workflows.decisions.values();
        decisions
            .filter(|one| matches!(one.standing, Standing::Answered(_)))
            .count()
    }

    /// The filter and the pickers above the list. Returns where they end.
    fn list_bar(&mut self, ui: &mut Ui, area: Rect) -> f32 {
        let listing = &self.workflows.live.listing;
        let filter = &self.workflows.filter;
        let mut pickers = Vec::new();
        if self.workflows.needs_you {
            let order = if filter.newest_first {
                "Newest first"
            } else {
                "Oldest first"
            };
            pickers.push((Picker::Order, order.to_owned(), "Order"));
            let kind = filter.kind.as_deref();
            let kind = kind.map_or("All kinds", |kind| listing.kind_label(kind));
            pickers.push((Picker::Kind, kind.to_owned(), "Kind of question"));
        } else if self.workflows.live.tree.workflows().len() > 1 {
            let workflow = filter.workflow.as_deref().unwrap_or("All workflows");
            pickers.push((Picker::Workflow, workflow.to_owned(), "Workflow"));
        }
        let names: Vec<String> = pickers
            .iter()
            .map(|(_, value, name)| format!("{name}: {value}"))
            .collect();
        let values: Vec<String> = pickers.iter().map(|(_, value, _)| short(value)).collect();
        let buttons: Vec<Button> = values
            .iter()
            .zip(&names)
            .map(|(value, name)| {
                Button::new(value, Look::Outline)
                    .icon("chevron-down")
                    .named(name)
            })
            .collect();
        let widths: f32 = buttons.iter().map(|button| button.width(ui) + 6.0).sum();
        let below = area.width() - 16.0 - widths < 144.0;
        let height = if below { BAR + 30.0 } else { BAR };
        let room = area.width() - 16.0 - if below { 0.0 } else { widths };
        let field = Rect::from_min_size(area.min + Vec2::new(8.0, 6.0), Vec2::new(room, 28.0));
        self.filter_runs(ui, field);
        let top = area.top() + 8.0 + if below { 30.0 } else { 0.0 };
        let mut right = area.right() - 8.0;
        for ((picker, ..), button) in pickers.iter().zip(&buttons) {
            let id = ui.id().with(("workflow-picker", button.name));
            let (response, end) = button_before(ui, right, top, id, button);
            if response.clicked() {
                let at = Pos2::new(response.rect.right(), response.rect.bottom() + 4.0);
                let menu = context_menu::State::dropdown(at).aligned_end();
                self.workflows.menu = Some((*picker, menu));
            }
            right = end;
        }
        self.picker_menu(ui);
        let bottom = area.top() + height;
        hairline(ui, area.left(), area.right(), bottom);
        bottom + 1.0
    }

    fn filter_runs(&mut self, ui: &mut Ui, field: Rect) {
        let id = filter_field();
        if std::mem::take(&mut self.workflows.keyboard.to_filter) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = ui.memory(|m| m.has_focus(id));
        let edge = if focused {
            theme::primary()
        } else {
            theme::input()
        };
        let stroke = Stroke::new(1.0, edge);
        ui.painter().rect(
            field,
            CornerRadius::same(8),
            theme::control_surface(),
            stroke,
            StrokeKind::Inside,
        );
        let mut inner = field.shrink2(Vec2::new(10.0, 4.0));
        let hint = self.workflows.filter.text.is_empty();
        if hint {
            key_cap(ui, field.right() - 24.0, field.center().y, "/");
            inner.max.x -= 18.0;
        }
        let regular = font(14.0, Weight::Regular);
        let hint = egui::RichText::new("Filter")
            .font(regular.clone())
            .color(theme::muted_foreground());
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("filter"));
        let response = child.add(
            egui::TextEdit::singleline(&mut self.workflows.filter.text)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(regular)
                .text_color(theme::foreground())
                .hint_text(hint)
                .desired_width(inner.width()),
        );
        let name = if self.workflows.needs_you {
            "Filter questions"
        } else {
            "Filter runs"
        };
        response.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
        if response.changed() {
            self.workflows.keyboard.reveal = true;
        }
    }

    fn picker_menu(&mut self, ui: &mut Ui) {
        let Some((picker, menu)) = self.workflows.menu.take() else {
            return;
        };
        let item = |id: &str, label: &str, on: bool| {
            let mut item = context_menu::Item::new(id, label);
            item.checked = Some(on);
            item
        };
        let state = &self.workflows;
        let filter = &state.filter;
        // A name follows a mark, so that nothing the server says reads as "all".
        let items: Vec<context_menu::Item> = match picker {
            Picker::Order => vec![
                item("oldest", "Oldest first", !filter.newest_first),
                item("newest", "Newest first", filter.newest_first),
            ],
            Picker::Kind => {
                let listing = &state.live.listing;
                let kinds = filter.kinds(listing, |key| !state.is_open(key));
                let all = item("all", "All kinds", filter.kind.is_none());
                let kinds = kinds.into_iter().map(|(kind, count)| {
                    let on = filter.kind.as_ref() == Some(&kind);
                    let mut one = item(&format!("={kind}"), listing.kind_label(&kind), on);
                    one.detail = Some(count.to_string());
                    one
                });
                std::iter::once(all).chain(kinds).collect()
            }
            Picker::Workflow => {
                let all = item("all", "All workflows", filter.workflow.is_none());
                let names = state.live.tree.workflows().into_iter().map(|name| {
                    let on = filter.workflow.as_ref() == Some(&name);
                    item(&format!("={name}"), &name, on)
                });
                std::iter::once(all).chain(names).collect()
            }
        };
        let mut menu = Some(menu);
        let clicked = context_menu::show(ui, &mut menu, &items);
        self.workflows.menu = menu.map(|menu| (picker, menu));
        let Some(clicked) = clicked else {
            return;
        };
        let named = clicked.strip_prefix('=').map(str::to_owned);
        let filter = &mut self.workflows.filter;
        match picker {
            Picker::Order => filter.newest_first = clicked == "newest",
            Picker::Kind => filter.kind = named,
            Picker::Workflow => filter.workflow = named,
        }
        self.workflows.keyboard.reveal = true;
    }

    /// How many there are, under the list. Returns where it begins.
    fn list_footer(&mut self, ui: &Ui, area: Rect, rows: &[Row]) -> f32 {
        let state = &self.workflows;
        let listing = &state.live.listing;
        let open = self.open_questions();
        let told = if state.needs_you {
            let shown = rows.iter().filter(|row| state.asks(row)).count();
            format!("{shown} waiting")
        } else {
            let runs = counted(rows.len(), "run");
            format!("{runs} \u{b7} {open} waiting on you")
        };
        let told = match self.answered_here() {
            0 => told,
            answered => format!("{told} \u{b7} {answered} answered"),
        };
        let small = font(12.0, Weight::Regular);
        let muted = theme::muted_foreground();
        let mut top = area.bottom() - FOOTER;
        let mut notes = Vec::new();
        if listing.unread {
            notes.push("Some of what the server sent could not be read.".to_owned());
        }
        let left_out = [
            (listing.unlisted.runs, "run"),
            (listing.unlisted.questions, "question"),
        ];
        for (count, what) in left_out.into_iter().filter(|(count, _)| *count > 0) {
            let count = usize::try_from(count).unwrap_or(usize::MAX);
            notes.push(format!(
                "{} more on the server, not listed.",
                counted(count, what)
            ));
        }
        if !notes.is_empty() {
            let width = area.width() - 24.0;
            let notes = lines(ui, &notes.join(" "), small.clone(), muted, width, 4);
            top -= notes.size().y + 12.0;
            ui.painter()
                .galley(Pos2::new(area.left() + 12.0, top + 8.0), notes, muted);
        }
        hairline(ui, area.left(), area.right(), top);
        let line = Rect::from_min_max(Pos2::new(area.left(), area.bottom() - FOOTER), area.max);
        let mut right = area.right() - 12.0;
        let skipped = state.live.tree.roots.iter();
        let skipped = skipped.filter(|node| node.run.status == Status::Skipped);
        let skipped = skipped.count();
        if !state.needs_you && skipped > 0 && state.live.loaded {
            let label = if state.filter.skipped {
                "Hide skipped".to_owned()
            } else {
                format!("Show {skipped} skipped")
            };
            let button = Button::new(&label, Look::Plain);
            let id = ui.id().with("workflow-skipped");
            let (clicked, end) = button_before(ui, right + 4.0, line.top() + 4.0, id, &button);
            right = end;
            if clicked.clicked() {
                self.workflows.filter.skipped = !self.workflows.filter.skipped;
            }
        }
        if self.workflows.live.loaded {
            let words = Rect::from_min_max(
                Pos2::new(area.left() + 12.0, line.top()),
                Pos2::new(right, line.bottom()),
            );
            widgets::text_in(ui, words, &told, small, muted);
        }
        top
    }

    /// One row: what it is about, its title, how far its run is, where it stands and since when.
    /// Returns whether it was clicked.
    fn run_row(&self, ui: &Ui, place: Rect, row: &Row, current: bool) -> bool {
        let state = &self.workflows;
        let id = ui.id().with(("workflow-row", &row.key));
        // The keys of the list reach it, so Tab does not stop at each.
        let response = ui.interact(place, id, Sense::CLICK);
        let node = state.node(&row.run_id);
        let key = row.asks();
        let decision = key.as_ref().and_then(|key| state.decisions.get(key));
        let standing = decision.map(|decision| &decision.standing);
        // A run's own row says where the run stands.
        let closed = matches!(&row.key, RowKey::Question(key) if state.closed(key));
        let ended = match standing {
            Some(Standing::Sent(choice) | Standing::Answered(choice)) => Some(choice.as_str()),
            Some(Standing::TooLate { .. }) => Some("Closed elsewhere"),
            _ => closed.then_some("Closed elsewhere"),
        };
        let muted = theme::muted_foreground();
        let (told, colour, since) = match (standing, ended, node) {
            (_, Some(ended), _) => (ended.to_owned(), muted, asked_at(row)),
            (Some(Standing::Sending(choice)), ..) => (choice.clone(), muted, asked_at(row)),
            (refused, _, node) if state.asks(row) || node.is_none() => {
                let kind = row.ask.as_ref().and_then(|ask| ask.kind.as_deref());
                let kind = state.live.listing.kind_label(kind.unwrap_or_default());
                let colour = match refused {
                    Some(_) => theme::error_foreground(),
                    None if state.asks(row) => theme::warning_foreground(),
                    None => muted,
                };
                (kind.to_owned(), colour, asked_at(row))
            }
            (_, _, Some(node)) => {
                let phase = node.phase(self.now);
                let colour = match phase.tone {
                    Tone::Working => theme::foreground(),
                    Tone::Done => muted,
                    tone => tone_colour(tone),
                };
                (phase.text, colour, phase.since)
            }
            (_, _, None) => (String::new(), muted, asked_at(row)),
        };
        response.widget_info(|| {
            let label = format!("{}, {told}", row.title());
            WidgetInfo::selected(WidgetType::SelectableLabel, true, current, label)
        });
        if current {
            ui.painter().rect_filled(place, 0.0, theme::accent());
            let edge = Rect::from_min_size(place.min, Vec2::new(2.0, ROW));
            ui.painter().rect_filled(edge, 0.0, theme::primary());
        } else if response.hovered() {
            let fill = theme::alpha(theme::accent(), 0.5);
            ui.painter().rect_filled(place, 0.0, fill);
        }

        let mark = Rect::from_min_size(place.min + Vec2::new(12.0, 0.0), Vec2::new(14.0, ROW));
        if ended.is_some() {
            theme::paint_icon(ui, "check", mark, 14.0, theme::EMERALD_500);
        } else if matches!(standing, Some(Standing::Sending(_))) {
            paint_spinner(ui, mark.center(), 14.0);
        } else {
            let subject = row.run.as_ref().and_then(|run| run.subject.as_ref());
            let icon = subject.map_or("workflow", |subject| match subject.item() {
                Item::Other => "workflow",
                item => item_icon(item),
            });
            theme::paint_icon(ui, icon, mark, 14.0, muted);
        }

        let small = font(12.0, Weight::Regular);
        let age = ago(&since, self.now);
        let width = widgets::text_width(ui, &age, small.clone()).min(72.0);
        let right = place.right() - 12.0;
        let line = |left: f32, right: f32| {
            Rect::from_min_max(
                Pos2::new(left, place.top()),
                Pos2::new(right, place.bottom()),
            )
        };
        widgets::text_in(
            ui,
            line(right - width, right + 1.0),
            &age,
            small.clone(),
            muted,
        );
        let right = right - 72.0;
        let stands = line(right - 112.0, right - 4.0);
        widgets::text_in(ui, stands, &told, small, colour);
        let mut right = stands.left() - 8.0;
        let wide = ui.ctx().content_rect().width() >= TRACK;
        if let Some(node) = node.filter(|_| wide) {
            track(ui, line(right - 56.0, right), node);
            right -= 64.0;
        }
        let title = line(mark.right() + 8.0, right);
        let regular = font(14.0, Weight::Regular);
        let colour = if ended.is_some() {
            muted
        } else {
            theme::foreground()
        };
        let width = widgets::text_in(ui, title, row.title(), regular, colour);
        if ended.is_some() {
            let y = place.center().y;
            let stroke = Stroke::new(1.0, colour);
            ui.painter()
                .hline(title.left()..=title.left() + width, y, stroke);
        }
        response.clicked()
    }

    fn queue_clear(&mut self, ui: &Ui, area: Rect, rows: &[Row]) {
        let answered = self.answered_here();
        let shown = rows.iter().filter(|row| self.workflows.asks(row)).count();
        let outside = self.open_questions().saturating_sub(shown);
        let title = if answered == 0 {
            "Nothing here waits on you."
        } else {
            "Queue clear."
        };
        let mut about = Vec::new();
        if answered > 0 {
            about.push(format!("{answered} answered in this session."));
        }
        match outside {
            0 => {}
            1 => about.push("1 more waits outside this filter.".into()),
            more => about.push(format!("{more} more wait outside this filter.")),
        }
        let buttons: &[&str] = if outside > 0 { &["Show all"] } else { &[] };
        if empty(ui, area, title, &about.join(" "), buttons).is_some() {
            let filter = &mut self.workflows.filter;
            filter.text.clear();
            filter.kind = None;
        }
    }

    /// The keys that work where the keyboard is, and only those (`ShortcutLegend`).
    fn legend(&self, ui: &Ui, area: Rect, shown: Option<&Shown>) {
        hairline(ui, area.left(), area.right(), area.top());
        let state = &self.workflows;
        let ask = shown.and_then(|shown| shown.ask.as_ref());
        let deciding = ask.is_some_and(|ask| self.can_answer(&ask.key()));
        let mut hints: Vec<(&[&str], &str)> = Vec::new();
        if ui.ctx().text_edit_focused() {
            hints.push((&["Esc"], "back to the list"));
        } else if ui.memory(|m| m.focused()).is_some() {
            hints.push((&["J", "K"], "move"));
            hints.push((&["Enter"], "press"));
            hints.push((&["Esc"], "back to the list"));
        } else {
            hints.push((&["J", "K"], "move"));
            if deciding {
                hints.push((&["1\u{2013}9"], "pick a choice"));
                hints.push((&["Enter"], "confirm"));
                hints.push((&["Esc"], "cancel"));
                hints.push((&["R"], "reason"));
            }
            let links = shown.map(|shown| self.workflow_links(state.picked.as_ref(), shown));
            if links.is_some_and(|links| !links.is_empty()) {
                hints.push((&["L"], "open linked item"));
            }
            if matches!(state.detour, Some(Detour::Run(_))) {
                hints.push((&["O"], "back"));
            } else if ask.is_some() {
                hints.push((&["O"], "open run"));
            }
            hints.push((&["/"], "filter"));
        }
        let small = font(12.0, Weight::Regular);
        let muted = theme::muted_foreground();
        let mut left = area.left() + 12.0;
        for (keys, about) in hints {
            for key in keys {
                left += key_cap(ui, left, area.center().y, key) + 4.0;
            }
            let place = Rect::from_min_max(Pos2::new(left, area.top()), area.max);
            left += widgets::text_in(ui, place, about, small.clone(), muted) + 16.0;
        }
    }

    /// Asks before what starts agents or cannot be taken back.
    fn workflow_dialog(&mut self, ui: &mut Ui) {
        let Some(open) = self.workflows.dialog.clone() else {
            return;
        };
        let screen = ui.ctx().content_rect();
        let title = |id: &str| {
            let run = self.workflows.live.listing.run(id);
            run.map_or("this run", |run| &run.title).to_owned()
        };
        let said = match &open {
            Dialog::Resume(id) => {
                let title = format!("Resume {}?", title(id));
                let heading = Heading {
                    title: &title,
                    about: "Its agents start again and spend your quota. Only the failed step runs \
                            again: what the others did is kept.",
                    closes: true,
                };
                let go = Go {
                    label: "Resume",
                    enabled: true,
                    danger: false,
                };
                dialog(ui, screen, 448.0, &heading, &go, |_| None)
            }
            Dialog::Cancel(id) => {
                let title = format!("Cancel {}?", title(id));
                let mut about = "Its agents stop and the run cannot be resumed.".to_owned();
                if let Some(parent) = self.workflows.goes_on_without(id) {
                    about += &format!(" {parent} is told and goes on, which may start agents.");
                }
                confirm(ui, screen, &title, &about, "Cancel the run")
            }
            Dialog::Delete(name) => {
                let title = format!("Delete {name}?");
                let mut about = "The workflows it defines can no longer be started.".to_owned();
                if self.workflows.has_unsaved(name) {
                    about += " What you wrote here and did not save goes with it.";
                }
                confirm(ui, screen, &title, &about, "Delete")
            }
            Dialog::Discard(name) => {
                let title = format!("Drop your changes to {name}?");
                let about = "What you wrote and did not save is lost. The server keeps the file \
                             as it is.";
                confirm(ui, screen, &title, about, "Drop them")
            }
        };
        let Some(said) = said else {
            return;
        };
        self.workflows.dialog = None;
        if said == Said::Close {
            return;
        }
        match open {
            Dialog::Resume(run) => {
                self.call_workflows(Call::Resume { run });
            }
            Dialog::Cancel(run) => {
                self.call_workflows(Call::Cancel { run });
            }
            Dialog::Delete(name) => {
                self.call_workflows(Call::DeleteFile { name });
            }
            Dialog::Discard(name) => self.drop_workflow_edit(&name),
        }
    }

    /// Moves the detail as far as the keys asked.
    pub(super) fn scroll_by_keys(&mut self, ui: &Ui) {
        let down = std::mem::take(&mut self.workflows.keyboard.scroll);
        if down != 0.0 {
            ui.scroll_with_delta_animation(
                Vec2::new(0.0, -down),
                egui::style::ScrollAnimation::none(),
            );
        }
    }
}

/// When the question was asked, or the run last changed.
fn asked_at(row: &Row) -> String {
    let asked = row.ask.as_ref().map(|ask| &ask.asked_at);
    let changed = row.run.as_ref().map(|run| &run.updated_at);
    asked.or(changed).cloned().unwrap_or_default()
}

/// A picker's value, which may be as long as a workflow's name.
fn short(value: &str) -> String {
    const LONGEST: usize = 22;
    match value.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}\u{2026}", &value[..end]),
        None => value.to_owned(),
    }
}

/// A small text in the middle of the top of `area`.
fn centred(ui: &Ui, area: Rect, text: &str) {
    let small = font(12.0, Weight::Regular);
    let muted = theme::muted_foreground();
    let galley = lines(ui, text, small, muted, area.width() - 24.0, 3);
    let at = Pos2::new(area.center().x - galley.size().x / 2.0, area.top());
    ui.painter().galley(at.round(), galley, muted);
}

/// A line of text where the page will be.
pub(super) fn say(ui: &Ui, area: Rect, text: &str) {
    let place = Rect::from_min_size(area.min + Vec2::splat(24.0), Vec2::new(area.width(), 20.0));
    let regular = font(14.0, Weight::Regular);
    widgets::text_in(ui, place, text, regular, theme::muted_foreground());
}

/// Rows without words, until the list comes.
fn loading(ui: &Ui, area: Rect) {
    let label = |ui: &Ui| {
        let id = ui.id().with("workflows-loading");
        let response = ui.interact(area, id, Sense::hover());
        response
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, "Loading workflow runs"));
    };
    label(ui);
    let count = (area.height() / ROW).floor().clamp(0.0, 14.0) as usize;
    for index in 0..count {
        let middle = area.top() + 4.0 + (index as f32 + 0.5) * ROW;
        let fill = theme::overlay(0.05);
        let dot = Pos2::new(area.left() + 19.0, middle);
        ui.painter().circle_filled(dot, 7.0, fill);
        let share = 0.4 + (index * 17 % 45) as f32 / 100.0;
        let bar = Rect::from_min_size(
            Pos2::new(area.left() + 34.0, middle - 5.0),
            Vec2::new((area.width() - 48.0) * share, 10.0),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(4), fill);
    }
}

/// An agent of a workflow's that waits on the user. Returns whether it was clicked.
fn waiting_step(ui: &Ui, place: Rect, id: &str, title: &str, asks: &str) -> bool {
    let response = ui.interact(place, ui.id().with(("waiting", id)), Sense::click());
    response
        .widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{title}, {asks}")));
    if response.hovered() {
        let fill = theme::alpha(theme::accent(), 0.5);
        ui.painter().rect_filled(place, 0.0, fill);
    }
    let mark = Rect::from_min_size(place.min + Vec2::new(12.0, 0.0), Vec2::new(14.0, ROW));
    theme::paint_icon(ui, "bot", mark, 14.0, theme::warning_foreground());
    let small = font(12.0, Weight::Regular);
    let width = widgets::text_width(ui, asks, small.clone());
    let right = Pos2::new(place.right() - 12.0, place.bottom());
    let told = Rect::from_min_max(Pos2::new(right.x - width, place.top()), right);
    let colour = theme::warning_foreground();
    widgets::text_in(ui, told.expand2(Vec2::new(1.0, 0.0)), asks, small, colour);
    let title_place = Rect::from_min_max(
        Pos2::new(mark.right() + 8.0, place.top()),
        Pos2::new(told.left() - 8.0, place.bottom()),
    );
    let regular = font(14.0, Weight::Regular);
    widgets::text_in(ui, title_place, title, regular, theme::foreground());
    show_focus(ui, &response, place.shrink(3.0), 6);
    response.clicked()
}

/// A run's steps on a line of a fixed width: those done filled, the one it is on ringed
/// (`WorkflowRunTrack`).
fn track(ui: &Ui, place: Rect, node: &Node) {
    let painter = ui.painter();
    let middle = place.center().y;
    let line = Stroke::new(1.0, theme::border());
    painter.hline(place.left() + 2.0..=place.right() - 2.0, middle, line);
    let ended = node.run.ended();
    let filled = node.filled();
    let tone = tone_colour(node.state().1);
    let step = (place.width() - 8.0) / (SLOTS - 1) as f32;
    for index in 0..SLOTS {
        let center = Pos2::new(place.left() + 4.0 + index as f32 * step, middle);
        if !ended && index == filled {
            painter.circle_filled(center, 4.0, theme::background());
            painter.circle_stroke(center, 3.5, Stroke::new(1.5, tone));
            painter.circle_filled(center, 1.5, tone);
        } else if index < filled {
            let fill = if ended {
                tone
            } else {
                theme::alpha(theme::foreground(), 0.7)
            };
            painter.circle_filled(center, 3.0, fill);
        } else {
            painter.circle(center, 2.5, theme::background(), line);
        }
    }
}

impl super::Workflows {
    /// What shows is what is picked, so that the list closing on it says so instead of showing
    /// another row in its place.
    fn keep_place(&mut self, selected: Option<&Row>) {
        let Some(selected) = selected else {
            return;
        };
        if self
            .picked
            .as_ref()
            .is_some_and(|row| row.key != selected.key)
        {
            self.detour = None;
        }
        if self.picked.as_ref() != Some(selected) {
            self.picked = Some(selected.clone());
        }
    }

    /// The run that invoked `id` and goes on once `id` is cancelled, as a dialog names it.
    fn goes_on_without(&self, id: &str) -> Option<String> {
        let parent = self.node(id)?.run.parent.as_deref()?;
        match self.node(parent) {
            Some(parent) if parent.run.ended() => None,
            Some(parent) => Some(format!("\u{201c}{}\u{201d}", parent.run.title)),
            None => Some("The run that invoked it".into()),
        }
    }
}
