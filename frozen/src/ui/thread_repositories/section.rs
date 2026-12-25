//! The lines of the section, and how each is drawn (`ThreadDetailsControl`).

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Galley, Id, Pos2, Rect, Response, Sense, Ui, Vec2,
};
use pluto_core::repositories::{Named, Summary};
use pluto_core::undrawn::named;

use super::Pick;
use crate::theme::{self, Weight, font};
use crate::ui::context_menu::Item;
use crate::ui::git_actions::{Place, QuickAction, QuickKind};
use crate::ui::settings_parts::{bring, paint_text, show_focus, told};
use crate::ui::widgets;

const ROW: f32 = 32.0;
/// `ps-4`: what a repository opens on is within it.
const INSIDE: f32 = 16.0;
/// Where a line's words start, past its icon.
const WORDS: f32 = 36.0;
/// The rule above the title, the title, and what surrounds it.
const TITLE_TOP: f32 = 1.0 + 8.0;
const TITLE: f32 = 32.0;
const HEADING: f32 = TITLE_TOP + TITLE + 4.0;
const BOTTOM: f32 = 10.0;
const NOTE_PADDING: f32 = 8.0;
/// The card's, less its outline and its padding.
const WIDTH: f32 = 262.0;
/// The button that lists the other actions.
const CHEVRON: f32 = 32.0;

/// What the section shows, read once a frame, before the card is drawn.
pub(crate) struct Section {
    pub(super) parts: Vec<Part>,
}

pub(super) enum Part {
    Repository(Repository),
    Quick(Quick),
    Row(Row),
    /// Words that ask for nothing, and may take several lines.
    Note(Arc<Galley>, String),
}

/// `RepositorySection`'s own line.
pub(super) struct Repository {
    pub path: String,
    pub cwd: String,
    pub name: String,
    pub opened: bool,
    pub failure: Option<String>,
    /// `None` until the server says how it is.
    pub summary: Option<Summary>,
}

/// The action that the state of a repository suggests, beside the button of the others.
pub(super) struct Quick {
    pub action: QuickAction,
    pub icon: &'static str,
    /// The others are listed.
    pub lists: bool,
    pub place: Place,
}

/// A line that asks for one thing.
pub(super) struct Row {
    icon: Option<&'static str>,
    label: String,
    tip: Option<String>,
    enabled: bool,
    indent: f32,
    pick: Pick,
}

impl Row {
    pub(super) fn plain(label: String, pick: Pick) -> Self {
        Self {
            icon: None,
            label,
            tip: None,
            enabled: true,
            indent: 0.0,
            pick,
        }
    }

    pub(super) fn action(item: Item, place: Place) -> Self {
        Self {
            icon: item.icon,
            tip: item.tooltip,
            enabled: !item.disabled,
            indent: INSIDE,
            ..Self::plain(item.label, Pick::Action(item.id, place))
        }
    }

    pub(super) fn icon(self, icon: &'static str) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }

    pub(super) fn inside(self) -> Self {
        Self {
            indent: INSIDE,
            ..self
        }
    }

    pub(super) fn tip(self, tip: String) -> Self {
        Self {
            tip: Some(tip),
            ..self
        }
    }

    pub(super) fn disabled(self) -> Self {
        Self {
            enabled: false,
            ..self
        }
    }

    /// It stays the same while the words of the line change.
    fn id(&self) -> Id {
        match &self.pick {
            Pick::List(_) => other_id(),
            Pick::Add(Named { path, .. }) => Id::new(("thread-repository-add", path)),
            Pick::Remove(path) => Id::new(("thread-repository-remove", path)),
            Pick::Action(id, place) => Id::new(("thread-repository-action", id, &place.cwd)),
            Pick::Initialize(cwd) => Id::new(("thread-repository-initialize", cwd)),
            // Only one line has any of the others.
            _ => Id::new("thread-repositories-all"),
        }
    }
}

/// The line of the repository at `path`.
pub(super) fn repository_id(path: &str) -> Id {
    Id::new(("thread-repository", path))
}

/// The line that lists what can be added.
pub(super) fn other_id() -> Id {
    Id::new("thread-repositories-other")
}

pub(super) fn note(ui: &Ui, words: String) -> Part {
    let words = named(&words);
    let small = font(12.0, Weight::Regular);
    let muted = theme::muted_foreground();
    let laid = widgets::galley(ui, &words, small, muted, 18.0, WIDTH - 20.0);
    Part::Note(laid, words)
}

impl Part {
    fn height(&self) -> f32 {
        match self {
            Part::Note(laid, _) => laid.size().y + 2.0 * NOTE_PADDING,
            _ => ROW,
        }
    }

    /// Whether it is the line that `id` names.
    pub(super) fn is(&self, id: Id) -> bool {
        match self {
            Part::Repository(repository) => repository_id(&repository.path) == id,
            Part::Row(row) => row.id() == id,
            Part::Quick(_) | Part::Note(..) => false,
        }
    }
}

impl Section {
    /// Its height, from the rule above it to the space below.
    pub(crate) fn height(&self) -> f32 {
        HEADING + self.parts.iter().map(Part::height).sum::<f32>() + BOTTOM
    }

    /// Draws it at `top`, under the card's rule. The one thing that a press asked for, if any.
    pub(crate) fn show(&self, ui: &mut Ui, left: f32, width: f32, top: f32) -> Option<Pick> {
        let title = Rect::from_min_size(
            Pos2::new(left + 6.0, top + TITLE_TOP),
            Vec2::new(width - 12.0, TITLE),
        );
        let (medium, muted) = (font(11.0, Weight::Medium), theme::muted_foreground());
        widgets::text_in(ui, title, "Repositories", medium, muted);
        let mut y = top + HEADING;
        let mut pick = None;
        for part in &self.parts {
            let at = Pos2::new(left, y);
            let line = Rect::from_min_size(at, Vec2::new(width, part.height()));
            let picked = match part {
                Part::Repository(repository) => repository.show(ui, line),
                Part::Quick(quick) => quick.show(ui, line),
                Part::Row(row) => row.show(ui, line),
                Part::Note(laid, words) => {
                    let at = line.min + Vec2::new(10.0, NOTE_PADDING);
                    paint_text(ui, at, laid.clone(), words);
                    None
                }
            };
            pick = pick.or(picked);
            y = line.bottom();
        }
        pick
    }
}

/// The control at `rect`, which a screen reader calls `spoken`: the ground under the pointer, and
/// the ring of the keyboard, that it brings into view.
fn control(ui: &Ui, rect: Rect, id: Id, spoken: &str, enabled: bool) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, spoken));
    if response.gained_focus() {
        bring(ui, rect);
    }
    if response.hovered() && enabled {
        let radius = CornerRadius::same(8);
        ui.painter().rect_filled(rect, radius, theme::overlay(0.08));
    }
    show_focus(ui, &response, rect.shrink(2.0), 8);
    let cursor = if enabled {
        CursorIcon::PointingHand
    } else {
        CursorIcon::Default
    };
    response.on_hover_cursor(cursor)
}

/// The icon of a line, or the arrow of one that unfolds.
fn icon(ui: &Ui, rect: Rect, name: &str, color: Color32) {
    let place = Rect::from_center_size(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        Vec2::splat(16.0),
    );
    theme::paint_icon(ui, name, place, 16.0, color);
}

fn words_of(rect: Rect) -> Rect {
    Rect::from_min_max(
        Pos2::new(rect.left() + WORDS, rect.top()),
        Pos2::new(rect.right() - 10.0, rect.bottom()),
    )
}

/// On the left of the card, where it hides no other line.
fn tip(response: &Response, words: &str) {
    let mut tooltip = egui::Tooltip::for_enabled(response);
    tooltip.popup = tooltip.popup.align(egui::RectAlign::LEFT);
    tooltip.show(|ui| ui.label(words));
}

impl Repository {
    /// What follows the name: the branch, or why there is none.
    fn state(&self) -> String {
        match (&self.failure, &self.summary) {
            (Some(error), _) => named(error),
            (None, None) => String::new(),
            (None, Some(summary)) if !summary.is_repository => "Not a Git repository".into(),
            (None, Some(summary)) => match &summary.branch {
                Some(branch) => named(branch),
                None => "Detached HEAD".into(),
            },
        }
    }

    /// The counts and the pull request, from left to right.
    fn figures(&self) -> Vec<(String, Color32)> {
        let summary = self.summary.as_ref().filter(|s| s.is_repository);
        let Some(summary) = summary.filter(|_| self.failure.is_none()) else {
            return Vec::new();
        };
        let request = summary.pull_request.as_ref();
        let request = request.map(|r| (format!("#{}", r.number), theme::muted_foreground()));
        let mut figures: Vec<_> = request.into_iter().collect();
        if summary.files > 0 {
            let added = format!("+{}", summary.insertions);
            let removed = format!("-{}", summary.deletions);
            figures.push((added, theme::diff_addition_foreground()));
            figures.push((removed, theme::diff_deletion_foreground()));
        }
        figures
    }

    fn show(&self, ui: &Ui, line: Rect) -> Option<Pick> {
        let (state, figures) = (self.state(), self.figures());
        let mut spoken = format!("Repository {}", self.name);
        if !state.is_empty() {
            spoken += &format!(", {state}");
        }
        for (figure, _) in &figures {
            spoken += &format!(", {figure}");
        }
        let response = control(ui, line, repository_id(&self.path), &spoken, true);
        let arrow = if self.opened {
            "chevron-down"
        } else {
            "chevron-right"
        };
        let muted = theme::muted_foreground();
        icon(ui, line, arrow, muted);

        let words = words_of(line);
        let mut right = words.right();
        let small = theme::mono(11.0);
        for (figure, color) in figures.iter().rev() {
            let width = widgets::text_width(ui, figure, small.clone()).ceil();
            let place = Rect::from_min_max(
                Pos2::new(right - width, words.top()),
                Pos2::new(right + 1.0, words.bottom()),
            );
            widgets::text_in(ui, place, figure, small.clone(), *color);
            right = place.left() - 8.0;
        }
        // The name goes first: the branch has what it leaves, a third of the line at least.
        let room = (right - words.left()).max(0.0);
        let medium = font(13.0, Weight::Medium);
        let named_in = Rect::from_min_size(words.min, Vec2::new(room * 2.0 / 3.0, ROW));
        let whole = widgets::text_width(ui, &self.name, medium.clone());
        let named_in = if state.is_empty() {
            Rect::from_min_size(words.min, Vec2::new(room, ROW))
        } else {
            named_in
        };
        let bright = theme::alpha(theme::foreground(), 0.8);
        let taken = widgets::text_in(ui, named_in, &self.name, medium, bright);
        let left = words.left() + taken + 6.0;
        let mut cut = whole > named_in.width();
        if right - left > 12.0 {
            let place = Rect::from_min_max(
                Pos2::new(left, words.top()),
                Pos2::new(right, words.bottom()),
            );
            let regular = font(13.0, Weight::Regular);
            cut |= widgets::text_width(ui, &state, regular.clone()) > place.width();
            widgets::text_in(ui, place, &state, regular, muted);
        }
        // Where it is, and what the line has no room for.
        let place = if cut && !state.is_empty() {
            format!("{}\n{state}\n{}", self.name, self.cwd)
        } else {
            self.cwd.clone()
        };
        tip(&response, &place);
        response.clicked().then(|| Pick::Open(self.path.clone()))
    }
}

impl Quick {
    fn show(&self, ui: &Ui, line: Rect) -> Option<Pick> {
        let line = Rect::from_min_max(line.min + Vec2::new(INSIDE, 0.0), line.max);
        let edge = line.right() - CHEVRON;
        let main = Rect::from_min_max(line.min, Pos2::new(edge, line.bottom()));
        let more = Rect::from_min_max(Pos2::new(edge, line.top()), line.max);
        let ink = |color| theme::alpha(color, if self.action.disabled { 0.64 } else { 1.0 });
        let id = Id::new(("thread-repository-quick", &self.place.cwd));
        let spoken = format!("{} in {}", self.action.label, self.place.name);
        // One that cannot run still says why when it is pressed, as the header's.
        let response = control(ui, main, id, &spoken, true);
        icon(ui, main, self.icon, ink(theme::muted_foreground()));
        let bright = ink(theme::alpha(theme::foreground(), 0.8));
        let medium = font(13.0, Weight::Medium);
        widgets::text_in(ui, words_of(main), &self.action.label, medium, bright);
        if let QuickKind::ShowHint(hint) = &self.action.kind {
            tip(&response, hint);
        }

        // `THREAD_DETAILS_PANEL_SPLIT_SEPARATOR_CLASS`.
        let rule = Rect::from_center_size(more.left_center(), Vec2::new(1.0, 16.0));
        ui.painter()
            .rect_filled(rule, 0.0, theme::alpha(theme::border(), 0.65));
        let options = "Git action options";
        let spoken = format!("{options} for {}", self.place.name);
        let listed = control(ui, more, id.with("options"), &spoken, true);
        let arrow = if self.lists {
            "chevron-up"
        } else {
            "chevron-down"
        };
        theme::paint_icon(ui, arrow, more, 16.0, theme::muted_foreground());
        let listed = listed.on_hover_text(options);
        if listed.clicked() {
            return Some(Pick::Actions(!self.lists));
        }
        response.clicked().then(|| Pick::Quick(self.place.clone()))
    }
}

impl Row {
    fn show(&self, ui: &Ui, line: Rect) -> Option<Pick> {
        let line = Rect::from_min_max(line.min + Vec2::new(self.indent, 0.0), line.max);
        let response = control(ui, line, self.id(), &self.label, self.enabled);
        let ink = |color| theme::alpha(color, if self.enabled { 1.0 } else { 0.64 });
        let muted = ink(theme::muted_foreground());
        if let Some(name) = self.icon {
            icon(ui, line, name, muted);
        }
        let color = match self.pick {
            Pick::Action(..) | Pick::Add(_) | Pick::Initialize(_) => {
                ink(theme::alpha(theme::foreground(), 0.8))
            }
            _ => muted,
        };
        let medium = font(13.0, Weight::Medium);
        let id = self.id().with("words");
        match &self.tip {
            Some(words) => {
                widgets::text_in(ui, words_of(line), &self.label, medium, color);
                tip(&response, words);
            }
            None => {
                told(ui, words_of(line), id, &self.label, medium, color, None);
            }
        }
        (response.clicked() && self.enabled).then(|| self.pick.clone())
    }
}
