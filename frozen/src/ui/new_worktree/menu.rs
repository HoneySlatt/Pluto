//! The control beside the workspace's, under the composer, and the list it opens.

use eframe::egui::{
    self, CornerRadius, Id, Key, Modifiers, Pos2, Rect, Response, Sense, Ui, UiBuilder, Vec2,
};
use pluto_core::repositories::{Choice, Selection};
use pluto_core::undrawn::named;

use crate::app::App;
use crate::model::Project;
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::{follow_keyboard, show_focus, told};
use crate::ui::widgets;

const MENU: &str = "composer-repositories";
/// A list this long gets a filter.
const FILTER_ABOVE: usize = 8;
const ROW: f32 = 28.0;
const FIELD: f32 = 42.0;
const TITLE: f32 = 26.0;
const LINE: f32 = 9.0;
/// The rows in sight before the list scrolls.
const ROWS_SHOWN: usize = 10;
const WIDTH: f32 = 320.0;
/// The least room in which the control still says something beside its icon.
const LEAST: f32 = 48.0;

#[derive(Default)]
pub(super) struct Menu {
    filter: String,
    /// The branch as it is typed, until the list closes.
    branch: String,
}

enum Act {
    Choose(Vec<String>),
    Branch(String),
}

/// What the open list shows.
struct List<'a> {
    choices: &'a [Choice],
    selection: &'a Selection,
    /// A plain folder has no branch of its own to pick: one is named here for its repositories.
    asks_branch: bool,
}

/// `foldSearchText`: the case does not count.
fn matches(choice: &Choice, filter: &str) -> bool {
    let place = choice.way.as_deref().unwrap_or(&choice.path);
    [&choice.name, place]
        .iter()
        .any(|text| text.to_lowercase().contains(filter))
}

impl App {
    /// The control that chooses the repositories of the draft's new worktree, from `left` to
    /// `right` at most. Returns where it ends.
    pub(in crate::ui) fn repositories_control(
        &mut self,
        ui: &mut Ui,
        top: f32,
        (left, right): (f32, f32),
    ) -> f32 {
        let Some(project) = self.draft_project() else {
            return left;
        };
        let Some((choices, selection)) = self.draft_repositories(&project) else {
            return left;
        };
        let small = font(12.0, Weight::Regular);
        let label = &selection.label;
        let whole = widgets::text_width(ui, label, small.clone());
        let room = right - left - 7.0 - 12.0 - 4.0 - 7.0;
        let words = if room >= LEAST.min(whole) {
            whole.min(room)
        } else {
            0.0
        };
        let width = 7.0 + 12.0 + if words > 0.0 { 4.0 + words } else { 0.0 } + 7.0;
        let control = Rect::from_min_size(Pos2::new(left, top + 4.0), Vec2::new(width, 24.0));
        let id = ui.id().with(MENU);
        let response = ui.interact(control, id, Sense::click());
        let spoken = format!("Repositories in the new worktree: {label}");
        widgets::name_button(&response, &spoken);
        if response.hovered() {
            let radius = CornerRadius::same(6);
            ui.painter().rect_filled(control, radius, theme::accent());
        }
        show_focus(ui, &response, control, 6);
        let color = if selection.needs_choice {
            theme::warning_foreground()
        } else {
            theme::alpha(theme::muted_foreground(), 0.7)
        };
        let icon = Rect::from_min_size(Pos2::new(left + 7.0, top + 10.0), Vec2::splat(12.0));
        theme::paint_icon(ui, "folder-git-2", icon, 12.0, color);
        if words > 0.0 {
            let at = Pos2::new(icon.right() + 4.0, top + 4.0);
            let line = Rect::from_min_size(at, Vec2::new(words.ceil(), 24.0));
            widgets::text_in(ui, line, label, small, color);
        }
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&spoken);
        let open = self.open_menu.as_deref() == Some(MENU);
        if response.clicked() && open {
            self.open_menu = None;
        } else if response.clicked() {
            self.open_menu = Some(MENU.into());
            self.new_worktrees.menu = Menu {
                filter: String::new(),
                branch: self.plain_base(&project).to_owned(),
            };
            // A repository may have had its first commit since.
            self.folders.again(&project.id);
        }
        if self.open_menu.as_deref() == Some(MENU) {
            let list = List {
                choices: &choices,
                selection: &selection,
                asks_branch: !self.workspace_is_repo(),
            };
            self.repositories_menu(ui, &project, control, &list);
        }
        control.right()
    }

    /// Says where the repositories of a plain folder start, which has no branch control.
    pub(in crate::ui) fn plain_base_told(&mut self, ui: &Ui, top: f32, (left, right): (f32, f32)) {
        let Some(project) = self.draft_project() else {
            return;
        };
        let words = match self.plain_base(&project) {
            "" => "Each repository starts from its own default branch".to_owned(),
            branch => {
                let branch = named(branch);
                format!("Repositories start from {branch} where they have it")
            }
        };
        let small = font(12.0, Weight::Regular);
        let start = (right - widgets::text_width(ui, &words, small.clone())).max(left);
        if right - start < LEAST {
            return;
        }
        let line = Rect::from_min_max(Pos2::new(start, top + 4.0), Pos2::new(right, top + 28.0));
        let color = theme::alpha(theme::muted_foreground(), 0.7);
        told(
            ui,
            line,
            ui.id().with("plain-base"),
            &words,
            small,
            color,
            None,
        );
    }

    fn repositories_menu(&mut self, ui: &mut Ui, project: &Project, anchor: Rect, list: &List) {
        let menu = Id::new((MENU, &project.id));
        // The press that opened the list chooses nothing in it.
        widgets::fresh_answers(ui.ctx(), menu, "open");
        let filters = list.choices.len() > FILTER_ABOVE;
        let screen = ui.ctx().content_rect();
        let fixed = if filters { FIELD } else { 0.0 }
            + if list.asks_branch {
                LINE + TITLE + FIELD
            } else {
                0.0
            }
            + TITLE
            + LINE
            + 2.0 * ROW
            + 10.0;
        let above = anchor.top() - screen.top() - 8.0;
        let below = screen.bottom() - anchor.bottom() - 8.0;
        let goes_above = above >= fixed + ROW || above >= below;
        let room = if goes_above { above } else { below };
        let shown = list.choices.len().min(ROWS_SHOWN) as f32 * ROW;
        let rows = shown.min(room - fixed).max(ROW);
        let size = Vec2::new(WIDTH.min(screen.width() - 16.0), fixed + rows);
        let left = anchor.left().min(screen.right() - 8.0 - size.x);
        let top = if goes_above {
            anchor.top() - 4.0 - size.y
        } else {
            anchor.bottom() + 4.0
        };
        let at = Pos2::new(left.max(screen.left() + 8.0), top.max(screen.top() + 4.0));
        let mut open = self.open_menu.take();
        let mut state = std::mem::take(&mut self.new_worktrees.menu);
        let mut act = None;
        let frame = Rect::from_min_size(at, size);
        widgets::popup(ui, &mut open, MENU, frame, anchor, |ui, frame| {
            let first = list.draw(ui, frame, rows, &mut state, &mut act);
            // The keyboard begins in the list, and stays there until it closes.
            let layer = ui.layer_id();
            let focused = ui.memory(|memory| memory.focused());
            let focused = focused.and_then(|id| ui.ctx().read_response(id));
            let here = focused.is_some_and(|control| control.layer_id == layer);
            if !here && !ui.input(|i| i.key_pressed(Key::Tab)) {
                ui.memory_mut(|memory| memory.request_focus(first));
            }
        });
        // Closed by a key: the prompt goes on (`useComposerMenuProps`). A press elsewhere gives the
        // keyboard to what it landed on.
        if open.is_none() && !ui.input(|i| i.pointer.any_pressed()) {
            if let Some(holder) = ui.memory(|memory| memory.focused()) {
                ui.memory_mut(|memory| memory.surrender_focus(holder));
            }
            self.composer_focus.opened();
        }
        self.open_menu = open;
        self.new_worktrees.menu = state;
        match act {
            Some(Act::Choose(paths)) => self.choose_repositories(project, paths),
            Some(Act::Branch(branch)) => self.remember(project, |known| known.branch = branch),
            None => {}
        }
    }
}

impl List<'_> {
    fn takes(&self, choice: &Choice) -> bool {
        self.selection.taken.contains(&choice.path)
    }

    /// Those taken once `turned` is taken, or left when it was.
    fn with(&self, turned: &Choice) -> Vec<String> {
        let kept = |choice: &&Choice| (choice.path == turned.path) != self.takes(choice);
        let kept = self.choices.iter().filter(kept);
        kept.map(|choice| choice.path.clone()).collect()
    }

    /// Draws the list in `frame`, `rows` high for the repositories. Returns the control where the
    /// keyboard begins.
    fn draw(
        &self,
        ui: &mut Ui,
        frame: Rect,
        rows: f32,
        state: &mut Menu,
        act: &mut Option<Act>,
    ) -> Id {
        let mut first = None;
        let (left, width) = (frame.left() + 5.0, frame.width() - 10.0);
        let mut y = frame.top() + 5.0;
        if self.choices.len() > FILTER_ABOVE {
            let place = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, FIELD));
            let words = "Filter repositories";
            first = Some(field(ui, place, "filter", &mut state.filter, words, words).id);
            y += FIELD;
        }
        let title = if self.selection.needs_choice {
            "Choose the repositories this thread works on"
        } else {
            "Each gets its own worktree on the thread's branch"
        };
        heading(ui, left, y, width, title);
        y += TITLE;

        let filter = state.filter.trim().to_lowercase();
        let fits: Vec<&Choice> = self
            .choices
            .iter()
            .filter(|choice| matches(choice, &filter))
            .collect();
        let view = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, rows));
        if fits.is_empty() {
            let line = Rect::from_min_size(view.min + Vec2::new(32.0, 0.0), Vec2::new(width, ROW));
            let muted = theme::muted_foreground();
            let regular = font(14.0, Weight::Regular);
            widgets::text_in(ui, line, "No repositories match", regular, muted);
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(view).id_salt("repositories"));
        child.set_clip_rect(view);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                follow_keyboard(ui, view, |ui| {
                    for choice in fits {
                        let (row, _) =
                            ui.allocate_exact_size(Vec2::new(width, ROW), Sense::hover());
                        let response = self.row(ui, row, choice);
                        first = first.or(Some(response.id));
                        if response.clicked() {
                            *act = Some(Act::Choose(self.with(choice)));
                        }
                    }
                });
            });
        y += rows;

        if self.asks_branch {
            y = line(ui, left, y, width);
            let title = "Start from this branch where a repository has it";
            heading(ui, left, y, width, title);
            y += TITLE;
            let place = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, FIELD));
            let hint = "Each repository's default branch";
            let typed = field(ui, place, "branch", &mut state.branch, hint, "Base branch");
            if typed.changed() {
                *act = Some(Act::Branch(state.branch.trim().to_owned()));
            }
            y += FIELD;
        }

        y = line(ui, left, y, width);
        let taken = self.selection.taken.len();
        let all = (taken < self.choices.len(), true);
        // None by default is not a choice yet: it can be made one.
        let none = (taken > 0 || !self.selection.chosen, false);
        for (label, (enabled, takes)) in [("Select all", all), ("Select none", none)] {
            let row = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, ROW));
            if command(ui, row, label, enabled) {
                let paths = self.choices.iter().filter(|_| takes);
                let paths = paths.map(|choice| choice.path.clone()).collect();
                *act = Some(Act::Choose(paths));
            }
            y += ROW;
        }
        first.unwrap_or_else(|| ui.id().with(("repositories-command", "Select all")))
    }

    /// A repository, ticked when the worktree has it, with its place in the project.
    fn row(&self, ui: &Ui, row: Rect, choice: &Choice) -> Response {
        let (on, name) = (self.takes(choice), named(&choice.name));
        let id = ui.id().with(("repository", &choice.path));
        let response = ui.interact(row, id, Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, &name)
        });
        if response.hovered() || response.has_focus() {
            let radius = CornerRadius::same(6);
            ui.painter().rect_filled(row, radius, theme::accent());
        }
        if on {
            let at = Pos2::new(row.left() + 8.0, row.top() + 6.0);
            let tick = Rect::from_min_size(at, Vec2::splat(16.0));
            theme::paint_icon(ui, "check", tick, 16.0, theme::foreground());
        }
        let text = Rect::from_min_max(
            Pos2::new(row.left() + 32.0, row.top()),
            Pos2::new(row.right() - 8.0, row.bottom()),
        );
        let (color, muted) = (theme::foreground(), theme::muted_foreground());
        let taken = told(
            ui,
            text,
            id.with("name"),
            &name,
            font(14.0, Weight::Regular),
            color,
            None,
        );
        let place = choice.way.as_deref().filter(|way| *way != choice.name);
        // Two of one name are told apart by where they are.
        let twin = |other: &&Choice| other.name == choice.name && other.path != choice.path;
        let place = place.or_else(|| {
            let twins = self.choices.iter().find(twin);
            twins.map(|_| choice.path.as_str())
        });
        let rest = Rect::from_min_max(Pos2::new(text.left() + taken + 8.0, text.top()), text.max);
        if let Some(place) = place.filter(|_| rest.width() > 24.0) {
            let small = font(12.0, Weight::Regular);
            told(
                ui,
                rest,
                id.with("place"),
                &named(place),
                small,
                muted,
                None,
            );
        }
        response
    }
}

fn heading(ui: &Ui, left: f32, y: f32, width: f32, title: &str) {
    let line = Rect::from_min_size(Pos2::new(left + 8.0, y), Vec2::new(width - 16.0, TITLE));
    let (medium, muted) = (font(12.0, Weight::Medium), theme::muted_foreground());
    told(
        ui,
        line,
        ui.id().with(("heading", title)),
        title,
        medium,
        muted,
        None,
    );
}

fn line(ui: &Ui, left: f32, y: f32, width: f32) -> f32 {
    let at = Pos2::new(left + 8.0, y + 4.0);
    let line = Rect::from_min_size(at, Vec2::new(width - 16.0, 1.0));
    ui.painter().rect_filled(line, 0.0, theme::border());
    y + LINE
}

/// A line to type in, which says `name` to a screen reader.
fn field(
    ui: &mut Ui,
    place: Rect,
    id: &str,
    text: &mut String,
    hint: &str,
    name: &str,
) -> Response {
    let frame = place.shrink2(Vec2::new(4.0, 5.0));
    let radius = CornerRadius::same(theme::CONTROL_RADIUS);
    ui.painter()
        .rect_filled(frame, radius, theme::control_surface());
    let regular = font(14.0, Weight::Regular);
    let hint = egui::RichText::new(hint).font(regular.clone());
    let inner = frame.shrink2(Vec2::new(8.0, 6.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
    let edit = egui::TextEdit::singleline(text)
        .id(ui.id().with(("repositories-field", id)))
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .font(regular)
        .text_color(theme::foreground())
        .hint_text(hint.color(theme::muted_foreground()))
        .desired_width(inner.width());
    let response = child.add(edit);
    let value = text.clone();
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, name);
        info.current_text_value = Some(value.clone());
        info
    });
    show_focus(ui, &response, frame, theme::CONTROL_RADIUS);
    // Enter is for the list, which stays open: the field keeps the keyboard.
    if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        response.request_focus();
        ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    }
    response
}

/// A row that acts on the whole list. Whether it was pressed.
fn command(ui: &Ui, row: Rect, label: &str, enabled: bool) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(row, ui.id().with(("repositories-command", label)), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if enabled && (response.hovered() || response.has_focus()) {
        let radius = CornerRadius::same(6);
        ui.painter().rect_filled(row, radius, theme::accent());
    }
    let color = theme::alpha(theme::foreground(), if enabled { 1.0 } else { 0.5 });
    let text = Rect::from_min_max(row.min + Vec2::new(32.0, 0.0), row.max);
    widgets::text_in(ui, text, label, font(14.0, Weight::Regular), color);
    response.clicked()
}
