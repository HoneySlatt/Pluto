//! What is kept with a pull request for the commit that is read, a report or a page of HTML
//! (`PullRequestArtifactsTab.tsx`). Each opens by a press. The source of a page of HTML is asked by
//! that press alone, and shows as text: nothing here runs it.

use eframe::egui::{
    Align, CornerRadius, Id, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use pluto_core::pull_requests::artifacts::{Artifact, LINES, Source, Wanted};
use pluto_core::pull_requests::cache::Read;
use pluto_core::pull_requests::{Detail, Failure, Reference};

use super::actions::short;
use super::view::{Ask, Sheet, Tab};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::diff_panel;
use crate::ui::forge::{
    AMBER, Act, Blank, Line, Notice, acts, bars, framed, link, nothing, paint_icon,
};
use crate::ui::in_view::{self, Guess};
use crate::ui::settings_parts::show_focus;
use crate::ui::widgets;

/// How many lines of a source are laid out at once.
const PART: usize = 32;

/// How they are being read: a page of them, and the one that is open.
#[derive(Default)]
pub(super) struct Kept {
    wanted: Wanted,
    open: Option<u64>,
}

impl Kept {
    /// The page that is read of those of the commit `sha`. Another commit has its own, from the
    /// first page on.
    fn wanted(&mut self, sha: Option<&str>) -> &Wanted {
        if self.wanted.page == 0 || self.wanted.sha.as_deref() != sha {
            *self = Self {
                wanted: Wanted {
                    page: 1,
                    sha: sha.map(str::to_owned),
                },
                open: None,
            };
        }
        &self.wanted
    }
}

impl App {
    /// The page of them that shows, if one does.
    pub(super) fn artifacts_in_view(&mut self, reference: &Reference) -> Option<Wanted> {
        let known = self.prs.cache.known(reference)?;
        known.detail.value()?.artifacts_url()?;
        let unreadable = known.is_unreadable();
        let mut views = self.prs.views.iter_mut();
        let (_, view) = views.find(|(of, _)| of == reference)?;
        // Those of the commit that is about to be left are not read again.
        let leaving = view.loading.is_some() && !unreadable;
        let shows = view.tab == Tab::Artifacts && !leaving;
        shows.then(|| view.kept.wanted(view.seen.as_deref()).clone())
    }
}

impl Sheet<'_> {
    pub(super) fn artifacts(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let Some(home) = detail.artifacts_url() else {
            return;
        };
        let id = self.around.id.with("artifacts");
        let view = &mut *self.view;
        let wanted = view.kept.wanted(view.seen.as_deref()).clone();
        let read = self.known.and_then(|known| known.artifacts(&wanted));
        let page = read.and_then(Read::value).cloned();
        let waiting = read.is_some_and(Read::waiting);
        let failure = read.and_then(Read::failure).filter(|_| !waiting);
        ui.add_space(4.0);
        let Some(page) = page else {
            self.no_artifacts(ui, id, failure.cloned(), &home, width);
            return;
        };
        if let Some(failure) = failure {
            let why = super::reason(failure);
            let text = format!("Could not refresh the artifacts, so these may be old. {why}");
            ui.add_space(8.0);
            if warning(&text, Some("Retry")).show(ui, id.with("old"), width) {
                self.asks.push(Ask::Artifacts);
            }
            ui.add_space(4.0);
        }
        if page.items.is_empty() && wanted.page == 1 {
            let place = Rect::from_min_size(ui.cursor().min, Vec2::new(width, 200.0));
            let blank = Blank {
                icon: "package",
                title: "No artifacts for this revision",
                text: "",
                buttons: &[],
            };
            blank.show(ui, place);
            ui.add_space(place.height());
        } else if page.items.is_empty() {
            ui.add_space(12.0);
            nothing(ui, width, "No artifacts on this page.");
        }
        let mut above = 0.0;
        for artifact in &page.items {
            let id = id.with(artifact.number);
            above += self.artifact(ui, id, artifact, &home, above, width);
        }
        if wanted.page > 1 || page.more {
            self.artifact_pages(ui, id, &wanted, page.more, width);
        }
    }

    /// The page before the first of them is there: it waits, or says why there is nothing.
    fn no_artifacts(
        &mut self,
        ui: &mut Ui,
        id: Id,
        failure: Option<Failure>,
        home: &str,
        width: f32,
    ) {
        let place = Rect::from_min_size(ui.cursor().min, Vec2::new(width, 240.0));
        let open = format!("Open on {}", self.terms().forge_name());
        let why = failure.as_ref().map(super::reason).unwrap_or_default();
        let blank = match (&failure, self.around.connected) {
            (Some(failure), true) => Blank {
                icon: "package",
                title: "Could not load artifacts",
                text: &why,
                buttons: match failure {
                    // Asking it again changes nothing.
                    Failure::OldServer | Failure::Unsupported => &[&open],
                    _ => &["Retry", &open],
                },
            },
            (_, false) => Blank {
                icon: "wifi-off",
                title: "Not connected",
                text: "The artifacts are read once the server is back.",
                buttons: &[&open],
            },
            _ => {
                loading(ui, id, "Loading artifacts…", width);
                return;
            }
        };
        match blank.show(ui, place).map(|index| blank.buttons[index]) {
            Some("Retry") => self.asks.push(Ask::Artifacts),
            Some(_) => self.reader.wish(home),
            None => {}
        }
        ui.add_space(place.height());
    }

    /// What one is, then what it holds once it is opened; one that does not open here leads to its
    /// forge. Returns how high what it holds is: `above` is the same for those before it.
    fn artifact(
        &mut self,
        ui: &mut Ui,
        id: Id,
        artifact: &Artifact,
        home: &str,
        above: f32,
        width: f32,
    ) -> f32 {
        let muted = theme::muted_foreground();
        let forge = self.terms().forge_name();
        let address = format!("{home}/{}", artifact.number);
        let opens = artifact.opens();
        let open = opens && self.view.kept.open == Some(artifact.number);
        let name = match artifact.name.is_empty() {
            true => "Untitled artifact",
            false => &artifact.name,
        };

        ui.add_space(4.0);
        let medium = font(14.0, Weight::Medium);
        let color = theme::foreground();
        let title = widgets::galley(ui, name, medium, color, 20.0, width - 80.0);
        let about = artifact.author.is_some() || artifact.commit.is_some();
        let below = if about { 16.0 } else { 0.0 };
        let size = Vec2::new(width, title.size().y + below + 20.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let response = ui.interact(rect, id, Sense::click());
        if response.hovered() {
            let fill = theme::alpha(theme::accent(), 0.5);
            ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
        }
        let square = |x: f32, size: f32| {
            Rect::from_center_size(Pos2::new(x, rect.center().y).round(), Vec2::splat(size))
        };
        let icon = match artifact.html {
            Some(_) => "code-xml",
            None => "file-text",
        };
        paint_icon(ui, icon, square(rect.left() + 16.0, 16.0), muted);
        let at = Pos2::new(rect.left() + 36.0, rect.top() + 10.0);
        let under = at.y + title.size().y;
        ui.painter().galley(at, title, color);
        if about {
            let place = Pos2::new(rect.right() - 44.0, under + 16.0);
            let mut line = Line::new(Rect::from_min_max(Pos2::new(at.x, under), place));
            if let Some(author) = &artifact.author {
                let small = font(12.0, Weight::Regular);
                line.text(ui, &format!("@{author}"), small, muted, 8.0);
            }
            if let Some(commit) = &artifact.commit {
                line.text(ui, short(commit), theme::mono(12.0), muted, 0.0);
            }
        }
        let (icon, size) = match (opens, open) {
            (true, true) => ("chevron-down", 16.0),
            (true, false) => ("chevron-right", 16.0),
            (false, _) => ("external-link", 14.0),
        };
        paint_icon(ui, icon, square(rect.right() - 16.0, size), muted);

        if !opens {
            if link(ui, response, &format!("Open {name} on {forge}"), &address) {
                self.reader.wish(&address);
            }
        } else {
            let kind = WidgetType::CollapsingHeader;
            response.widget_info(|| WidgetInfo::selected(kind, true, open, name));
            show_focus(ui, &response, rect, 6);
            if response.clicked() {
                self.view.kept.open = (!open).then_some(artifact.number);
                if !open && artifact.html.is_some() {
                    self.asks.push(Ask::Source(artifact.clone()));
                }
                // The one above it closes: this one stays where it was pressed.
                if above > 0.0 {
                    self.view.move_by(-above);
                }
            }
        }
        let from = ui.cursor().top();
        if open {
            self.opened_artifact(ui, id, artifact, width);
            self.artifact_link(ui, id.with("forge"), &format!("Open on {forge}"), &address);
        }
        let own = ui.cursor().top() - from;
        ui.add_space(4.0);
        let line = ui.cursor().top() + 0.5;
        let border = Stroke::new(1.0, theme::alpha(theme::border(), 0.6));
        ui.painter().hline(rect.x_range(), line, border);
        ui.add_space(1.0);
        own
    }

    fn opened_artifact(&mut self, ui: &mut Ui, id: Id, artifact: &Artifact, width: f32) {
        let min = ui.cursor().min + Vec2::new(8.0, 8.0);
        let inner = width - 16.0;
        let column = Rect::from_min_size(min, Vec2::new(inner, f32::INFINITY));
        let mut child = ui.new_child(UiBuilder::new().max_rect(column));
        match &artifact.text {
            Some(text) if text.text().is_empty() => nothing(&mut child, inner, "It is empty."),
            Some(text) => self.reader.body(&mut child, id.with("text"), text, inner),
            None => {}
        }
        if artifact.html.is_some() {
            self.artifact_source(&mut child, id.with("source"), artifact, inner);
        }
        ui.add_space(child.cursor().top() + 4.0 - ui.cursor().top());
    }

    /// The source of a page of HTML, that its reader asked for by opening it.
    fn artifact_source(&mut self, ui: &mut Ui, id: Id, artifact: &Artifact, width: f32) {
        let read = self.known.and_then(|known| known.source(artifact));
        if read.is_some_and(Read::waiting) {
            loading(ui, id, "Loading its source…", width);
            return;
        }
        if let Some(source) = read.and_then(Read::value).cloned() {
            framed(ui, width, |ui, inner| lines_of(ui, id, &source, inner));
            return;
        }
        // It was not asked for as it is now, or the answer was lost: only a press asks.
        let connected = self.around.connected;
        let why = read.and_then(Read::failure).map(super::reason);
        let (text, button) = match why {
            _ if !connected => ("Not connected. Its source is not here.".to_owned(), None),
            Some(why) => (format!("Could not load its source. {why}"), Some("Retry")),
            None => (
                "The source of this version is not loaded.".to_owned(),
                Some("Load source"),
            ),
        };
        if warning(&text, button).show(ui, id.with("again"), width) {
            self.asks.push(Ask::Source(artifact.clone()));
        }
    }

    fn artifact_link(&mut self, ui: &mut Ui, id: Id, words: &str, address: &str) {
        let small = font(12.0, Weight::Regular);
        let own = 26.0 + widgets::text_width(ui, words, small.clone()).ceil() + 6.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(own, 28.0), Sense::hover());
        let response = ui.interact(rect, id, Sense::click());
        let color = match response.hovered() {
            true => theme::foreground(),
            false => theme::muted_foreground(),
        };
        let mut line = Line::new(rect.with_min_x(rect.left() + 8.0));
        line.text(ui, words, small, color, 4.0);
        line.icon(ui, "external-link", 12.0, theme::muted_foreground(), 0.0);
        if link(ui, response, words, address) {
            self.reader.wish(address);
        }
    }

    fn artifact_pages(&mut self, ui: &mut Ui, id: Id, wanted: &Wanted, more: bool, width: f32) {
        ui.add_space(12.0);
        let button = |label, enabled| Act {
            id: id.with(label),
            icon: None,
            label,
            or: "",
            enabled,
        };
        let buttons = [button("Previous", wanted.page > 1), button("Next", more)];
        let pressed = acts(ui, width, Align::Min, &buttons);
        let page = match &pressed[..] {
            [previous, _] if previous.now => wanted.page - 1,
            [_, next] if next.now => wanted.page.saturating_add(1),
            _ => return,
        };
        self.view.kept.wanted.page = page;
        self.view.kept.open = None;
        self.view.go_to_top();
    }
}

fn warning<'a>(text: &'a str, button: Option<&'a str>) -> Notice<'a> {
    Notice {
        icon: "triangle-alert",
        color: AMBER,
        text,
        button,
    }
}

fn loading(ui: &mut Ui, id: Id, words: &str, width: f32) {
    ui.add_space(8.0);
    let from = ui.cursor().min;
    bars(
        ui,
        width,
        &[(0.5, 16.0), (0.3, 12.0), (0.6, 16.0), (0.3, 12.0)],
    );
    // What a screen reader says of the bars.
    let place = Rect::from_min_max(from, Pos2::new(from.x + width, ui.cursor().top()));
    let named = ui.interact(place, id.with("loading"), Sense::hover());
    named.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, words));
}

/// A source by its lines, of which those in view are laid out.
fn lines_of(ui: &mut Ui, id: Id, source: &Source, width: f32) {
    let muted = theme::muted_foreground();
    let (head, _) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::hover());
    let mut line = Line::new(head);
    if let Some(place) = line.take_right(24.0, 24.0, 4.0) {
        let (copy, done) = ("Copy source", theme::EMERALD_300);
        let text = || source.text().to_owned();
        let own = id.with("copy");
        widgets::copy_button(
            ui,
            place,
            own,
            copy,
            "Source copied",
            done,
            2.0,
            false,
            text,
        );
        // It draws no ring of its own: this is the name it gives its button.
        let button = ui.id().with(ui.id().with(own));
        if let Some(button) = ui.ctx().read_response(button) {
            show_focus(ui, &button, place, 6);
        }
    }
    line.text(ui, "HTML", theme::mono(12.0), muted, 0.0);
    if source.is_empty() {
        nothing(ui, width, "It is empty.");
        ui.add_space(12.0);
        return;
    }
    let height = diff_panel::code_line_height();
    let of = |part: usize| part * PART..source.len().min((part + 1) * PART);
    let guess = |part: usize| Guess {
        height: of(part).len() as f32 * height,
        stops: false,
    };
    let key = |part: usize| id.with(("lines", part));
    in_view::column(ui, source.len().div_ceil(PART), key, guess, |ui, part| {
        for at in of(part) {
            let (text, whole) = source.line(at);
            let color = theme::foreground();
            let galley = widgets::galley(ui, text, theme::code_font(), color, height, width);
            let size = Vec2::new(width, galley.size().y.max(height));
            let (row, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().galley(row.min, galley, color);
            let said = ui.interact(row, id.with(("line", at)), Sense::hover());
            said.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
            if !whole {
                nothing(
                    ui,
                    width,
                    "This line goes on. Copy the source to have it whole.",
                );
            }
        }
    });
    if source.cut {
        let words = format!("Only the first {LINES} lines show. Copy the source to have them all.");
        ui.add_space(8.0);
        nothing(ui, width, &words);
    }
    ui.add_space(12.0);
}
