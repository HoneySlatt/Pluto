//! The switcher of recent threads (`recentThreads/RecentThreadSwitcher.tsx`): with a shortcut of
//! Ctrl, a tap goes back to the last thread and a hold shows the list, until Ctrl comes up.
//!
//! The keys are the server's bindings of `thread.recent.next` and `thread.recent.previous`. T3 binds
//! none by default: its Ctrl+Tab follows the sidebar (`thread.next`).

use std::time::Duration;

use eframe::egui::{
    self, Context, CornerRadius, Event, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};
use egui::accesskit::Live;

use crate::app::{App, Screen};
use crate::model::Thread;
use crate::theme::{self, Weight, font};
use crate::ui::palette::{self, Item};
use crate::ui::shortcuts::recent_direction;
use crate::ui::widgets;

/// How many threads the list holds, those opened in this window aside (`RECENT_THREAD_LIMIT`).
const FILLED_TO: usize = 10;
/// How long the keys are held before the list shows (`SHOW_DELAY_MS`), in seconds.
const SHOW_DELAY: f64 = 0.2;
const HEADING: f32 = 28.0;
const FOOTER: f32 = 40.0;

/// The threads opened in this window, and the list while its keys are held.
#[derive(Default)]
pub(crate) struct RecentThreads {
    /// The last one first. It lives with the window only.
    visits: Vec<String>,
    list: Option<List>,
}

/// The threads as they were when the keys went down: none moves under the reader's fingers.
struct List {
    order: Vec<String>,
    highlight: usize,
    /// The highlighted row that was last brought in sight.
    in_sight: Option<usize>,
    /// The first of them is not on screen: another page is, or a new thread.
    covered: bool,
    shown: bool,
    opened_at: f64,
}

/// What a key asks of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Asked {
    Step { backwards: bool },
    Commit,
    Cancel,
}

impl List {
    /// `openSwitcher`. None when there is no other thread to go to.
    fn open(order: Vec<String>, own: usize, covered: bool, backwards: bool) -> Option<Self> {
        if order.is_empty() || order.len() == 1 && !covered {
            return None;
        }
        let highlight = match (covered, backwards) {
            (true, _) => 0,
            (false, false) => 1,
            // The oldest of those opened here.
            (false, true) if own >= 2 => own - 1,
            (false, true) => order.len() - 1,
        };
        Some(Self {
            order,
            highlight,
            in_sight: None,
            covered,
            shown: false,
            opened_at: 0.0,
        })
    }

    fn step(&mut self, backwards: bool) {
        let count = self.order.len();
        let by = if backwards { count - 1 } else { 1 };
        self.highlight = (self.highlight + by) % count;
        self.shown = true;
    }

    /// The thread to open for the row `index`: none for the one on screen.
    fn target(&self, index: usize) -> Option<&String> {
        let stays = index == 0 && !self.covered;
        self.order.get(index).filter(|_| !stays)
    }
}

/// Whether Ctrl is up again in the frame that brought the press: a slow one brings a whole tap. The
/// window that loses the keyboard releases nothing.
fn ctrl_came_up(ctx: &Context) -> bool {
    ctx.input(|input| {
        let pressed = |event: &&Event| matches!(event, Event::Key { pressed: true, .. });
        let mut since = input
            .events
            .iter()
            .rev()
            .take_while(|event| !pressed(event));
        let released = |event| matches!(event, &Event::ModifiersChanged(held) if !held.ctrl);
        input.focused && (!input.modifiers.ctrl || since.any(released))
    })
}

impl App {
    /// Follows what is opened, and gives the keys to the list while it is open. Called before what
    /// else reads them.
    pub(crate) fn watch_recent_threads(&mut self, ctx: &Context) {
        if let Some(id) = &self.selected
            && self.recent.visits.first() != Some(id)
        {
            let id = id.clone();
            self.recent.visits.retain(|visited| *visited != id);
            self.recent.visits.insert(0, id);
        }
        let Some(list) = &mut self.recent.list else {
            return;
        };
        if self.screen != Screen::Main || self.settings_page.is_some() {
            self.recent.list = None;
            return;
        }
        // The window that loses the keyboard never hears of the release.
        let mut asked = (!ctx.input(|i| i.focused)).then_some(Asked::Cancel);
        let bindings = &self.state.config["keybindings"];
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                // The first answer closes the list: what follows it is not the list's.
                if matches!(asked, Some(Asked::Commit | Asked::Cancel)) {
                    return true;
                }
                match event {
                    Event::ModifiersChanged(held) if !held.ctrl => {
                        asked = Some(Asked::Commit);
                        true
                    }
                    // Once shown, a press is the list's.
                    Event::PointerButton { pressed: true, .. } if !list.shown => {
                        asked = Some(Asked::Cancel);
                        true
                    }
                    Event::Key {
                        key,
                        physical_key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        let direction = recent_direction(bindings, *key, *physical_key, *modifiers);
                        asked = key_asks(*key, *modifiers, direction);
                        if let Some(Asked::Step { backwards }) = asked {
                            list.step(backwards);
                        }
                        false
                    }
                    Event::Text(_) | Event::Paste(_) | Event::Copy | Event::Cut => false,
                    _ => true,
                }
            });
        });
        let now = ctx.input(|i| i.time);
        list.shown |= now - list.opened_at >= SHOW_DELAY;
        match asked {
            Some(Asked::Commit) => self.commit_recent(ctx, None),
            Some(Asked::Cancel) => self.close_recent(ctx),
            _ if !list.shown => {
                let left = SHOW_DELAY - (now - list.opened_at);
                ctx.request_repaint_after(Duration::from_secs_f64(left.max(0.0)));
            }
            _ => {}
        }
    }

    /// Whether this thread may be opened from the list.
    fn is_openable(&self, thread: &Thread) -> bool {
        thread.archived_at.is_none()
            && thread.deleted_at.is_none()
            && !self.tag_hidden_threads().contains(thread.id.as_str())
    }

    /// `thread.recent.next` and `.previous`. Only Ctrl holds the list: another key switches at once.
    pub(crate) fn switch_recent(
        &mut self,
        ctx: &Context,
        backwards: bool,
        held: Modifiers,
    ) -> bool {
        let dialog = ctx.memory(|m| m.top_modal_layer().is_some());
        if self.palette.open || dialog {
            return false;
        }
        let (order, own) = self.recent_order();
        let on_screen = self.selected.as_ref().filter(|_| self.page.is_none());
        let covered = order.first() != on_screen;
        self.recent.list = List::open(order, own, covered, backwards);
        if let Some(list) = &mut self.recent.list {
            list.opened_at = ctx.input(|i| i.time);
            if held.ctrl && !ctrl_came_up(ctx) {
                ctx.request_repaint();
            } else {
                self.commit_recent(ctx, None);
            }
        }
        true
    }

    /// `recentThreadList`: the threads opened here, then the others by their last use, and how many
    /// are of the first kind.
    fn recent_order(&self) -> (Vec<String>, usize) {
        let threads = &self.state.threads;
        let opened = self.recent.visits.iter().filter(|id| {
            let thread = threads.iter().find(|thread| thread.id == **id);
            thread.is_some_and(|thread| self.is_openable(thread))
        });
        let mut order: Vec<String> = opened.cloned().collect();
        let own = order.len();
        for thread in self.threads_by_use() {
            if order.len() >= FILLED_TO {
                break;
            }
            if !order.contains(&thread.id) {
                order.push(thread.id.clone());
            }
        }
        (order, own)
    }

    /// Opens the thread of the row `index`, else the highlighted one.
    fn commit_recent(&mut self, ctx: &Context, index: Option<usize>) {
        let Some(list) = &self.recent.list else {
            return;
        };
        let target = list.target(index.unwrap_or(list.highlight)).cloned();
        self.close_recent(ctx);
        // One archived or deleted while the list was open is not opened.
        let thread = target.and_then(|id| self.state.threads.iter().find(|t| t.id == id).cloned());
        if let Some(thread) = thread.filter(|thread| self.is_openable(thread)) {
            self.select_thread(Some(thread.id.clone()));
        }
    }

    fn close_recent(&mut self, ctx: &Context) {
        self.recent.list = None;
        ctx.request_repaint();
    }

    /// The list, once its keys have been held for a moment.
    pub(crate) fn recent_threads_list(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(list) = self.recent.list.as_mut().filter(|list| list.shown) else {
            return;
        };
        let highlight = list.highlight;
        let moved = list.in_sight.replace(highlight) != Some(highlight);
        let Some(list) = &self.recent.list else {
            return;
        };
        let count = list.order.len();
        let mut rows: Vec<(usize, Item, String)> = Vec::new();
        for (index, id) in list.order.iter().enumerate() {
            let Some(thread) = self.state.threads.iter().find(|thread| thread.id == *id) else {
                continue;
            };
            let mut item = self.thread_item(thread);
            let current = index == 0 && !list.covered;
            if current {
                item.time = Some("Current".into());
            }
            let project = self.state.project(&thread.project_id);
            let spoken = [
                Some(thread.title.clone()),
                project.map(|project| project.title.clone()),
                item.status.map(|(status, _)| status.to_owned()),
                current.then(|| "current".to_owned()),
                Some(format!("{} of {count}", index + 1)),
            ];
            let spoken: Vec<String> = spoken.into_iter().flatten().collect();
            rows.push((index, item, spoken.join(", ")));
        }
        let rows_height: f32 = rows.iter().map(|(_, item, _)| item.height()).sum();
        let list_height = rows_height
            .min(palette::LIST_MAX)
            .min((screen.height() - palette::TOP - HEADING - FOOTER - 24.0).max(0.0));
        let width = palette::WIDTH.min(screen.width() - 16.0);
        let rect = Rect::from_min_size(
            Pos2::new(screen.center().x - width / 2.0, palette::TOP),
            Vec2::new(width, 8.0 + HEADING + list_height + 8.0 + FOOTER),
        );
        let mut chosen = None;
        let mut left = false;
        egui::Area::new(Id::new("recent-threads"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ui.ctx(), |ui| {
                let (_, around) = ui.allocate_exact_size(screen.size(), Sense::click());
                let pressed = ui.input(|i| i.pointer.any_pressed());
                left = pressed && around.contains_pointer() && !ui.rect_contains_pointer(rect);
                let shadow = egui::epaint::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 0,
                    color: egui::Color32::from_black_alpha(110),
                };
                ui.painter()
                    .add(shadow.as_shape(rect, CornerRadius::same(18)));
                ui.painter().rect(
                    rect,
                    CornerRadius::same(18),
                    palette::surface(),
                    Stroke::new(1.0, theme::input()),
                    StrokeKind::Inside,
                );
                let heading = Rect::from_min_size(
                    rect.min + Vec2::new(17.0, 8.0),
                    Vec2::new(width - 34.0, HEADING),
                );
                widgets::text_in(
                    ui,
                    heading,
                    "Recent threads",
                    font(12.0, Weight::Medium),
                    theme::muted_foreground(),
                );
                // The keyboard stays where it was: the highlighted row is read out from here.
                let spoken = rows.iter().find(|(index, ..)| *index == highlight);
                let spoken = spoken
                    .map(|(_, _, spoken)| spoken.clone())
                    .unwrap_or_default();
                let voice = ui.interact(heading, Id::new("recent-threads-spoken"), Sense::hover());
                voice.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Label, true, spoken.clone())
                });
                ui.ctx()
                    .accesskit_node_builder(voice.id, |node| node.set_live(Live::Polite));

                let place = Rect::from_min_size(
                    Pos2::new(rect.left() + 9.0, heading.bottom()),
                    Vec2::new(width - 18.0, list_height),
                );
                let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(place));
                egui::ScrollArea::vertical()
                    .id_salt("recent-threads-rows")
                    .show(&mut list_ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        for (index, item, spoken) in &rows {
                            let size = Vec2::new(place.width(), item.height());
                            let (row, response) = ui.allocate_exact_size(size, Sense::click());
                            let selected = *index == highlight;
                            response.widget_info(|| {
                                let kind = egui::WidgetType::SelectableLabel;
                                egui::WidgetInfo::selected(kind, true, selected, spoken.clone())
                            });
                            if selected {
                                ui.painter().rect_filled(
                                    row,
                                    CornerRadius::same(6),
                                    theme::accent(),
                                );
                                if moved {
                                    response.scroll_to_me(None);
                                }
                            }
                            palette::paint_item(ui, row, item);
                            if response.clicked() {
                                chosen = Some(*index);
                            }
                        }
                    });
                let footer = Rect::from_min_max(
                    Pos2::new(rect.left() + 1.0, rect.bottom() - FOOTER),
                    rect.max - Vec2::splat(1.0),
                );
                palette::fill_footer(ui, footer);
                let mut at = footer.min + Vec2::new(16.0, 10.0);
                for (key, does) in [("Ctrl", "Release to open"), ("Esc", "Cancel")] {
                    at.x = palette::key_chip(ui, at, key, false) + 4.0;
                    at.x = palette::key_label(ui, at, footer.right(), does) + 12.0;
                }
            });
        if let Some(index) = chosen {
            self.commit_recent(ui.ctx(), Some(index));
        } else if left {
            self.close_recent(ui.ctx());
        }
    }
}

/// `switcherKeyEvent`: `backwards` is the way of the shortcut that this key is, if it is one.
fn key_asks(key: Key, held: Modifiers, backwards: Option<bool>) -> Option<Asked> {
    match (key, backwards) {
        (Key::Escape, _) => Some(Asked::Cancel),
        // Ctrl came up without a word, over another window for one.
        _ if !held.ctrl => Some(Asked::Commit),
        (_, Some(backwards)) => Some(Asked::Step { backwards }),
        (Key::Tab, None) => Some(Asked::Step {
            backwards: held.shift,
        }),
        (Key::Enter, None) => Some(Asked::Commit),
        _ => None,
    }
}
