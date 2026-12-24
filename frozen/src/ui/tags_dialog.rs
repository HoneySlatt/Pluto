//! The Tags dialog. T3's server keeps tags and its clients can hide the threads that carry them,
//! but none of them sets a tag: this window is Pluto's own.

use std::sync::Arc;

use eframe::egui::{self, Pos2, Rect, Ui, Vec2};
use pluto_core::thread_tags;
use serde_json::json;

use crate::app::App;
use crate::model::Thread;
use crate::theme::{self, Weight, font};
use crate::ui::action_editor::{Kind, footer_button, footer_rect, input};
use crate::ui::organize_dialog::{FIELD, Frame, Part, block, choice};
use crate::ui::settings::switch;
use crate::ui::widgets;

const WIDTH: f32 = 448.0;
const FIELD_ID: &str = "tag-name";
/// The save of the hidden tags ([`App::save_organize_settings`]).
pub(crate) const SAVE: &str = "tags";

pub(crate) struct TagsDialog {
    /// The threads whose tags it changes.
    threads: Vec<String>,
    /// The tags it lists, in the order they had when it opened: a row does not move under the
    /// pointer that ticks it.
    tags: Vec<String>,
    typed: String,
    /// The field takes the keyboard on the next frame.
    focus: bool,
    /// The hidden tags are being saved: a second change would start from the list before.
    saving: bool,
}

/// How many of the dialog's threads carry a tag.
#[derive(Clone, Copy, PartialEq)]
enum Carried {
    None,
    Some,
    All,
}

enum Ask {
    Close,
    /// The tag on every thread, or on none.
    Set(String, bool),
    /// The tag's threads leave the lists, or come back.
    Hide(String, bool),
    /// The filter, on or off.
    Filter(bool),
}

/// What the dialog shows of the app.
struct Shown {
    threads: Vec<Arc<Thread>>,
    hidden: Vec<String>,
    hiding: bool,
}

impl Shown {
    fn carried(&self, tag: &str) -> Carried {
        let carries = |thread: &&Arc<Thread>| thread.tags.iter().any(|own| own == tag);
        match self.threads.iter().filter(carries).count() {
            0 => Carried::None,
            count if count == self.threads.len() => Carried::All,
            _ => Carried::Some,
        }
    }
}

impl TagsDialog {
    fn draw(&mut self, ui: &mut Ui, shown: &Shown) -> Option<Ask> {
        let description = match shown.threads.as_slice() {
            [thread] => thread.title.clone(),
            threads => format!("{} threads", threads.len()),
        };
        let frame = Frame {
            title: "Tags",
            icon: "tag",
            description: &description,
            width: WIDTH,
            closes: true,
        };
        let mut ask = None;
        let closed = frame.show(ui, |ui, part| {
            let asked = match part {
                Part::Content => self.content(ui, shown),
                Part::Footer(line) => {
                    let done = footer_rect(ui, line.right(), line.top(), "Done");
                    footer_button(ui, done, "Done", Kind::Primary).then_some(Ask::Close)
                }
            };
            if asked.is_some() {
                ask = asked;
            }
        });
        if closed { Some(Ask::Close) } else { ask }
    }

    fn content(&mut self, ui: &mut Ui, shown: &Shown) -> Option<Ask> {
        let line = block(ui, FIELD);
        let field = input(
            ui,
            line,
            FIELD_ID,
            &mut self.typed,
            "Find or add a tag",
            false,
        );
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let typed = thread_tags::tag(&self.typed);
        let mut ask = None;
        block(ui, 12.0);
        // Two tags differ by their case alone: one that reads almost the same can still be added.
        if let Some(new) = typed.clone().filter(|tag| !self.tags.contains(tag)) {
            let (row, response) = choice(ui, "add-tag", &format!("Add {new}"));
            theme::paint_icon(ui, "plus", mark(row), 16.0, theme::muted_foreground());
            name(ui, row, &format!("Add “{new}”"), row.right() - 8.0);
            if response.clicked() {
                ask = Some(Ask::Set(new, true));
            }
        }
        let wanted = typed.as_deref().unwrap_or_default().to_lowercase();
        let listed = |tag: &&String| tag.to_lowercase().contains(&wanted);
        for tag in self.tags.iter().filter(listed) {
            let carried = shown.carried(tag);
            let hidden = shown.hidden.contains(tag);
            let (row, response) = choice(ui, ("tag", tag), tag);
            response.widget_info(|| {
                let on = carried == Carried::All;
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), on, tag)
            });
            let icon = match carried {
                Carried::None => "",
                Carried::Some => "minus",
                Carried::All => "check",
            };
            if !icon.is_empty() {
                theme::paint_icon(ui, icon, mark(row), 16.0, theme::foreground());
            }
            let eye = Rect::from_min_size(
                Pos2::new(row.right() - 32.0, row.center().y - 14.0),
                Vec2::splat(28.0),
            );
            name(ui, row, tag, eye.left() - 4.0);
            let (icon, tooltip) = if hidden {
                ("eye-off", format!("Show the threads tagged {tag}"))
            } else {
                ("eye", format!("Hide the threads tagged {tag}"))
            };
            let mut place = ui.new_child(egui::UiBuilder::new().max_rect(eye));
            if self.saving {
                place.disable();
            }
            let muted = theme::muted_foreground();
            let toggle =
                widgets::icon_button(&mut place, eye, ("eye", tag), icon, 16.0, muted, &tooltip);
            if toggle.clicked() {
                ask = Some(Ask::Hide(tag.clone(), !hidden));
            } else if response.clicked() {
                ask = Some(Ask::Set(tag.clone(), carried != Carried::All));
            }
        }
        if self.tags.is_empty() && typed.is_none() {
            let line = block(ui, 36.0);
            let small = font(14.0, Weight::Regular);
            widgets::text_in(ui, line, "No tags yet", small, theme::muted_foreground());
        }
        // Said here: a thread can leave the list the moment it is tagged.
        if !shown.hidden.is_empty() {
            block(ui, 12.0);
            let line = block(ui, 24.0);
            let label = font(14.0, Weight::Regular);
            let text = "Hide threads with a hidden tag";
            widgets::text_in(ui, line, text, label, theme::muted_foreground());
            let mut place = ui.new_child(egui::UiBuilder::new().max_rect(line));
            if self.saving {
                place.disable();
            }
            let (right, middle) = (line.right() - 3.0, line.center().y);
            if switch(&place, right, middle, shown.hiding, "tag-filter", text) {
                ask = Some(Ask::Filter(!shown.hiding));
            }
        }
        if entered {
            self.focus = true;
            ask = typed.map(|tag| Ask::Set(tag, true));
        }
        ask
    }
}

/// The check, before a row's name.
fn mark(row: Rect) -> Rect {
    Rect::from_min_size(
        Pos2::new(row.left() + 8.0, row.center().y - 8.0),
        Vec2::splat(16.0),
    )
}

fn name(ui: &Ui, row: Rect, text: &str, right: f32) {
    let left = row.left() + 32.0;
    let color = theme::foreground();
    let regular = font(14.0, Weight::Regular);
    let galley = widgets::galley_truncated(ui, text, regular, color, 20.0, right - left);
    let at = Pos2::new(left, row.center().y - 10.0);
    ui.painter().galley(at, galley, color);
}

impl App {
    pub(crate) fn open_tags_dialog(&mut self, threads: &[Arc<Thread>]) {
        let hidden = thread_tags::hidden_tags(&self.state.config);
        self.organize.tags_dialog = Some(TagsDialog {
            threads: threads.iter().map(|thread| thread.id.clone()).collect(),
            tags: thread_tags::known(self.state.threads.iter().map(Arc::as_ref), &hidden),
            typed: String::new(),
            focus: true,
            saving: false,
        });
    }

    pub(crate) fn tags_dialog(&mut self, ui: &mut Ui) {
        let Some(mut dialog) = self.organize.tags_dialog.take() else {
            return;
        };
        let config = &self.state.config;
        let of_dialog = |thread: &&Arc<Thread>| dialog.threads.contains(&thread.id);
        let shown = Shown {
            threads: self
                .state
                .threads
                .iter()
                .filter(of_dialog)
                .cloned()
                .collect(),
            hidden: thread_tags::hidden_tags(config),
            hiding: thread_tags::hiding(config),
        };
        // Deleted from another client meanwhile.
        if shown.threads.is_empty() {
            return;
        }
        let ask = dialog.draw(ui, &shown);
        let mut save = None;
        let mut commands = Vec::new();
        match ask {
            Some(Ask::Close) => return,
            Some(Ask::Set(tag, tagged)) => {
                let differs = |thread: &&Arc<Thread>| thread.tags.contains(&tag) != tagged;
                commands.extend(
                    shown
                        .threads
                        .iter()
                        .filter(differs)
                        .map(|thread| thread_tags::set_command(&thread.id, &tag, tagged)),
                );
                if !dialog.tags.contains(&tag) {
                    dialog.tags.insert(0, tag);
                }
                dialog.typed.clear();
            }
            Some(Ask::Hide(tag, hide)) => {
                let mut patch = json!({
                    "hiddenThreadTags": thread_tags::with_hidden(config, &tag, hide),
                });
                // Without the filter, the list would hide nothing.
                if hide && !shown.hiding {
                    patch["hideTaggedThreads"] = json!(true);
                }
                save = Some(patch);
            }
            Some(Ask::Filter(on)) => save = Some(json!({"hideTaggedThreads": on})),
            None => {}
        }
        dialog.saving |= save.is_some();
        self.organize.tags_dialog = Some(dialog);
        if !commands.is_empty() {
            self.dispatch_batch(commands, false);
        }
        if let Some(patch) = save {
            self.save_organize_settings(SAVE, patch);
        }
    }

    /// The save of the hidden tags ended, well or not; whether the dialog waited for one.
    pub(crate) fn hidden_tags_saved(&mut self) -> bool {
        let dialog = self.organize.tags_dialog.as_mut();
        dialog.is_some_and(|dialog| std::mem::take(&mut dialog.saving))
    }
}
