//! A thread in a tab of the right panel, beside the main one (`SideThreadPane.tsx`): a subagent or
//! a side chat, live and read only. The timeline and the requests are drawn by the main view's own
//! code, on the pane that `app/panes.rs` keeps; the composer stays the main thread's, so only a
//! request that waits has a card here.
//!
//! And where a link to a thread opens it (`useThreadLifecycle.tsx`): in a tab, or in the main view.

use std::sync::Arc;

use eframe::egui::{self, CornerRadius, Key, Modifiers, Pos2, Rect, Response, Sense, Ui, Vec2};

use crate::app::{App, PanelTab};
use crate::model::Thread;
use crate::theme::{self, Weight, font};
use crate::ui::composer::{self, Mode};
use crate::ui::requests_panel::OVERLAP;
use crate::ui::subagents::overview::{self, Activity};
use crate::ui::thread_details::{Stop, status_label};
use crate::ui::toasts::Kind;
use crate::ui::{cite, widgets};

/// `h-9`.
const HEADER: f32 = 36.0;
/// Between what is under the timeline and the bottom of the panel.
const FOOT: f32 = 16.0;
/// A provider's subagent bar (`App::provider_subagent_bar`).
const BAR: f32 = 48.0;

/// Where a click on a thread's link asks to open it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpenIntent {
    /// Where threads open: in the panel.
    Primary,
    /// The other place: the main view.
    Alternate,
}

/// `useSideThreadTrigger`: a click, or with Ctrl, Cmd or the middle button the other place.
pub(crate) fn open_intent(ui: &Ui, response: &Response) -> Option<OpenIntent> {
    if response.middle_clicked() {
        return Some(OpenIntent::Alternate);
    }
    response.clicked().then(|| {
        if ui.input(|i| i.modifiers.command) {
            OpenIntent::Alternate
        } else {
            OpenIntent::Primary
        }
    })
}

/// `sideThreadKindOf`: whether a thread is one that opens beside its parent.
fn is_side(thread: &Thread) -> bool {
    thread.is_subagent() || (thread.is_side_chat() && thread.lineage.parent_thread_id.is_some())
}

/// What is under the timeline.
enum Foot<'a> {
    Nothing,
    /// The provider owns the conversation.
    Provider(Arc<Thread>),
    Request(&'a Mode),
}

impl App {
    /// Whether the thread `id` is a subagent or a side chat.
    pub(crate) fn is_side_thread(&self, id: &str) -> bool {
        self.listed_thread(id).is_some_and(|thread| is_side(thread))
    }

    /// Opens the thread `id`, that the one being drawn links to. `intent` is the click's when the
    /// link is to a subagent or a side chat: they open in the panel, the others in the main view.
    pub(crate) fn open_related_thread(&mut self, id: &str, intent: Option<OpenIntent>) {
        let Some(thread) = self.listed_thread(id) else {
            self.notify(Kind::Info, "This thread is no longer available");
            return;
        };
        let aside = intent.is_some() || is_side(thread);
        let drawn = self.current_thread();
        let parent = drawn.and_then(|drawn| drawn.lineage.parent_thread_id.clone());
        if !aside || parent.as_deref() == Some(id) {
            self.open_thread_route(id.to_owned());
            return;
        }
        let beside = intent != Some(OpenIntent::Alternate)
            && self.main_thread_id().is_some_and(|main| main != id);
        if beside {
            self.show_thread_tab(id);
        } else {
            self.select_thread(Some(id.to_owned()));
        }
    }

    /// Opens the thread `id` in the main view; a side chat, beside its parent
    /// (`resolveThreadOpenRoute`).
    pub(crate) fn open_thread_route(&mut self, id: String) {
        let parent = self
            .listed_thread(&id)
            .filter(|thread| thread.is_side_chat())
            .and_then(|thread| thread.lineage.parent_thread_id.clone())
            .filter(|parent| self.listed_thread(parent).is_some());
        let Some(parent) = parent else {
            self.select_thread(Some(id));
            return;
        };
        self.in_main_view(move |app| {
            app.select_thread(Some(parent));
            app.show_thread_tab(&id);
        });
    }

    /// Shows the thread `id` in a tab of the panel: its own if it has one.
    fn show_thread_tab(&mut self, id: &str) {
        if let Some(panel) = self.panel_mut() {
            let of_it =
                |tab: &PanelTab| matches!(tab, PanelTab::Thread { id: shown } if shown == id);
            panel.show(PanelTab::Thread { id: id.to_owned() }, of_it);
            panel.open = true;
        }
    }

    /// Closes the tab of the thread `id`, whose panel then closes if it has no other.
    fn close_thread_tab(&mut self, id: &str) {
        let Some(panel) = self.panel_mut() else {
            return;
        };
        let of_it = |tab: &PanelTab| matches!(tab, PanelTab::Thread { id: shown } if shown == id);
        if let Some(index) = panel.tabs.iter().position(of_it) {
            panel.close(index);
            panel.open = !panel.tabs.is_empty();
        }
    }

    /// `useOpenSurfaceInMainView`: the tab closes, and its thread takes the main view.
    pub(crate) fn move_to_main_view(&mut self, id: String) {
        self.in_main_view(move |app| {
            app.close_thread_tab(&id);
            app.select_thread(Some(id));
        });
    }

    /// A tab's title, its icon and what its thread does.
    pub(crate) fn thread_tab(&self, id: &str) -> (String, &'static str, Option<Activity>) {
        let Some(thread) = self.listed_thread(id) else {
            return ("Thread".into(), "bot", None);
        };
        let icon = if thread.is_side_chat() {
            "messages-square"
        } else {
            "bot"
        };
        (side_title(thread), icon, overview::activity_of(thread))
    }

    /// The tab's surface: the thread `id`, on the pane kept for it.
    pub(crate) fn thread_surface(&mut self, ui: &mut Ui, body: Rect, id: &str) {
        // In a narrow window the chat is under the panel: no click goes through to it.
        ui.interact(body, ui.id().with("thread-pane"), Sense::click());
        let mut pane = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("thread-pane", id))
                .max_rect(body),
        );
        pane.set_clip_rect(body.intersect(ui.clip_rect()));
        let drawn = self.in_panel_pane(|app| {
            let its_own = app.selected.as_deref() == Some(id);
            if its_own {
                app.thread_pane(&mut pane, body);
            }
            its_own
        });
        // A tab shown by this very frame has its pane on the next one.
        if drawn != Some(true) && self.panel_thread().as_deref() == Some(id) {
            ui.ctx().request_repaint();
        }
    }

    /// The panel's thread, its fields in `App`'s.
    fn thread_pane(&mut self, ui: &mut Ui, area: Rect) {
        let header = Rect::from_min_size(area.min, Vec2::new(area.width(), HEADER));
        let body = Rect::from_min_max(Pos2::new(area.left(), header.bottom()), area.max);
        let thread = self.current_thread();
        self.thread_pane_header(ui, header, thread.as_deref());
        let missing = self.panel_thread_missing();
        if missing || thread.is_none() {
            let text = if missing {
                "This thread is no longer available."
            } else if self.thread_load_failed() {
                "Could not load this thread"
            } else {
                return;
            };
            widgets::text_in(
                ui,
                Rect::from_min_size(
                    body.min + Vec2::splat(12.0),
                    Vec2::new(body.width() - 24.0, 16.0),
                ),
                text,
                font(12.0, Weight::Regular),
                theme::muted_foreground(),
            );
            return;
        }

        let max_width = self.chat_max_width();
        let column = max_width.min(body.width() - 2.0 * theme::WORKSPACE_GUTTER);
        let column_left = (body.center().x - column / 2.0).round();
        let mode = self.composer_mode(false);
        let foot = match (thread.filter(|t| t.is_provider_native_subagent()), &mode) {
            (Some(thread), _) => Foot::Provider(thread),
            (None, mode @ (Mode::Approval(..) | Mode::Question(_))) => Foot::Request(mode),
            _ => Foot::Nothing,
        };
        let (height, banner) = match &foot {
            Foot::Nothing => (0.0, 0.0),
            Foot::Provider(_) => (BAR, 0.0),
            Foot::Request(mode) => (
                self.request_card_height(ui, column, mode),
                self.request_banner_height(ui, column, mode) - OVERLAP,
            ),
        };
        let top = body.bottom() - FOOT - height;
        let overlay = if height > 0.0 {
            FOOT + height + banner + 26.0
        } else {
            26.0
        };
        let timeline_width = max_width.min(body.width() - 52.0);
        let timeline_left = (body.center().x - timeline_width / 2.0).round();
        let wheel = self.take_request_wheel(ui);
        self.timeline(ui, body, timeline_left, timeline_width, overlay);
        ui.input_mut(|i| i.smooth_scroll_delta += wheel);
        if height > 0.0 {
            // The timeline goes under it, not around.
            ui.painter().rect_filled(
                Rect::from_min_max(
                    Pos2::new(column_left, top + 22.0),
                    Pos2::new(column_left + column, body.bottom()),
                ),
                0.0,
                theme::background(),
            );
        }
        let top_left = Pos2::new(column_left, top);
        if let Foot::Request(mode) = &foot {
            let card = Rect::from_min_size(top_left, Vec2::new(column, height));
            self.request_card(ui, card, mode);
        } else {
            self.cite.editor_id = None;
            self.cite.holds_answer = false;
        }
        if let Foot::Provider(thread) = &foot {
            self.provider_subagent_bar(ui, top_left, column, thread);
        }
        self.thread_find_bar(ui, body);
        self.thread_error_banner(ui, body);
        self.poll_thread_find(ui.ctx());
        self.bubble_context_popover(ui);
    }

    /// `SubagentPaneHeader`, and a side chat's.
    fn thread_pane_header(&mut self, ui: &mut Ui, header: Rect, thread: Option<&Thread>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        ui.painter().hline(
            header.x_range(),
            header.bottom() - 0.5,
            egui::Stroke::new(1.0, theme::alpha(theme::border(), 0.6)),
        );
        let muted = theme::muted_foreground();
        let side_chat = thread.is_some_and(Thread::is_side_chat);
        let button = |right: &mut f32| {
            let rect = Rect::from_center_size(
                Pos2::new(*right - 12.0, header.center().y),
                Vec2::splat(24.0),
            );
            *right = rect.left() - 6.0;
            rect
        };

        let mut right = header.right() - 6.0;
        let close = button(&mut right);
        let label = if side_chat {
            "Close side chat"
        } else {
            "Close"
        };
        if widgets::icon_button(ui, close, "pane-close", "x", 14.0, muted, label).clicked() {
            let id = id.clone();
            self.in_main_view(move |app| app.close_thread_tab(&id));
        }
        if thread.is_some() {
            let main = button(&mut right);
            let label = "Open in main view";
            let icon = "arrow-up-right";
            if widgets::icon_button(ui, main, "pane-main", icon, 14.0, muted, label).clicked() {
                self.move_to_main_view(id.clone());
            }
        }

        let mut left = header.left() + 8.0;
        if !side_chat {
            right = self.subagent_standing(ui, header, right, &id, thread);
            if self.subagents_available() {
                let back = Rect::from_center_size(
                    Pos2::new(left + 12.0, header.center().y),
                    Vec2::splat(24.0),
                );
                let label = "Back to subagents";
                let icon = "arrow-left";
                if widgets::icon_button(ui, back, "pane-back", icon, 14.0, muted, label).clicked() {
                    self.in_main_view(Self::open_subagents);
                }
                left = back.right() + 6.0;
            }
            let driver = thread.and_then(|t| self.provider_driver(&t.model_selection.instance_id));
            let mark = driver.and_then(|driver| crate::ui::pickers::provider_icon(&driver));
            let (icon, tint) = mark.unwrap_or(("bot", muted));
            let mark =
                Rect::from_center_size(Pos2::new(left + 7.0, header.center().y), Vec2::splat(14.0));
            theme::paint_icon(ui, icon, mark, 14.0, tint);
            left = mark.right() + 6.0;
        } else {
            left += 4.0;
        }
        let title = thread.map_or_else(|| "Subagent".into(), side_title);
        let space = Rect::from_min_max(
            Pos2::new(left, header.top()),
            Pos2::new(right.max(left), header.bottom()),
        );
        let color = theme::foreground();
        widgets::text_in(ui, space, &title, font(12.0, Weight::Medium), color);
    }

    /// What the subagent `id` does, how long it took and its Stop, up to `right`; gives where they
    /// start.
    fn subagent_standing(
        &mut self,
        ui: &mut Ui,
        header: Rect,
        mut right: f32,
        id: &str,
        thread: Option<&Thread>,
    ) -> f32 {
        // The one that launched it says more of it than its own thread, when it is on screen.
        let parent = thread.and_then(|thread| thread.lineage.parent_thread_id.as_ref());
        let parent = parent.or(self.main_thread_id());
        let detail = parent.and_then(|parent| self.open_detail(parent));
        let detail = detail.as_deref();
        let record = detail.and_then(|detail| overview::record_of(detail, id));
        if record.is_none() && thread.is_none() {
            return right;
        }
        let standing = overview::standing(record, thread);
        let stop = overview::stop_target(detail, record, thread, &standing);
        if let Some(stop) = stop {
            let button = Rect::from_center_size(
                Pos2::new(right - 12.0, header.center().y),
                Vec2::splat(24.0),
            );
            right = button.left() - 6.0;
            let parent = parent.cloned().unwrap_or_default();
            self.stop_button(ui, button, "pane-stop", &parent, id, stop);
        }
        let small = font(10.0, Weight::Regular);
        let muted = theme::muted_foreground();
        let mut piece = |text: &str, color| {
            let width = widgets::text_width(ui, text, small.clone()).ceil();
            let at = Rect::from_min_max(
                Pos2::new(right - width, header.top()),
                Pos2::new(right + 1.0, header.bottom()),
            );
            widgets::text_in(ui, at, text, small.clone(), color);
            right = at.left() - 4.0;
        };
        if let Some(elapsed) = standing.elapsed() {
            piece(&elapsed, muted);
            piece("·", muted);
            if standing.active() {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        let color = match standing.status {
            _ if standing.active() => theme::BLUE_500,
            "failed" => theme::error(),
            _ => muted,
        };
        piece(status_label(Some(standing.status)), color);
        right - 2.0
    }

    /// The Stop of the subagent `child` of `parent`: off while the server owes the answer to it.
    pub(crate) fn stop_button(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        salt: &str,
        parent: &str,
        child: &str,
        stop: Stop,
    ) {
        let label = if matches!(stop, Stop::Workflow { .. }) {
            "Stop entire workflow"
        } else {
            "Stop subagent"
        };
        let asked = self.subagents.stop_asked(child);
        let waits = asked.is_some_and(|key| self.awaits_reply(key));
        // egui sends the click on a button that is off to what is under it: here the row, which
        // would open.
        ui.interact(rect, ui.id().with((salt, child, "under")), Sense::click());
        ui.add_enabled_ui(!waits, |ui| {
            let red = theme::alpha(theme::error(), if waits { 0.5 } else { 1.0 });
            let id = (salt, child);
            if widgets::icon_button(ui, rect, id, "stop-square", 12.0, red, label).clicked() {
                let key = self.stop_subagent(parent, child, stop);
                self.subagents.stopping(child, key);
            }
        });
    }

    fn request_banner_height(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        match mode {
            Mode::Approval(approval, _) => self.approval_banner_height(ui, approval, width),
            Mode::Question(input) => self.question_banner_height(ui, input, width),
            Mode::Normal | Mode::Plan(_) => OVERLAP,
        }
    }

    fn answer_height(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        let answer = self.active_question(mode).map(|q| self.question_draft(q));
        let text = answer.map(|draft| draft.custom).unwrap_or_default();
        let galley = cite::composer_galley(ui, &text, &[], width - 34.0);
        let height = galley.size().y;
        height.clamp(composer::MIN_TEXT_HEIGHT, composer::MAX_TEXT_HEIGHT)
    }

    fn request_card_height(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        match mode {
            Mode::Question(_) => 17.0 + self.answer_height(ui, width, mode) + 16.0 + 28.0 + 17.0,
            _ => 17.0 + 32.0 + 17.0,
        }
    }

    /// The request that the thread waits on, in the place its composer would have.
    fn request_card(&mut self, ui: &mut Ui, card: Rect, mode: &Mode) {
        let Some(thread) = self.selected.clone() else {
            return;
        };
        match mode {
            Mode::Approval(approval, count) => {
                self.approval_banner(ui, card, approval, *count, &thread);
            }
            Mode::Question(input) => self.question_banner(ui, card, input, &thread),
            Mode::Normal | Mode::Plan(_) => {}
        }
        ui.painter().rect(
            card,
            CornerRadius::same(22),
            composer::card_surface(),
            egui::Stroke::new(1.0, composer::outline()),
            egui::StrokeKind::Inside,
        );
        let question = self.active_question(mode).cloned();
        let choice_only = question.as_ref().is_some_and(|q| !q.allow_custom_answer);
        let placeholder = match (mode, &question) {
            (Mode::Approval(..), _) => "Resolve this approval request to continue",
            (_, None) => "This question cannot be answered here",
            (_, Some(_)) if choice_only => "Choose an option above",
            (_, Some(question)) if question.options.is_empty() => "Type your answer",
            _ => "Type your own answer, or leave this blank to use the selected option",
        };
        let text = Rect::from_min_size(
            card.min + Vec2::splat(17.0),
            Vec2::new(
                card.width() - 34.0,
                match mode {
                    Mode::Question(_) => self.answer_height(ui, card.width(), mode),
                    _ => 32.0,
                },
            ),
        );
        // The question can have changed under the banner: a click there was its answer.
        let mut answer = question.as_ref().map(|q| self.question_draft(q).custom);
        if answer.as_ref().is_none_or(String::is_empty) {
            let galley = composer::placeholder_galley(ui, placeholder, text.width());
            ui.painter()
                .galley(text.min, galley, theme::muted_foreground());
        }
        let Mode::Question(input) = mode else {
            self.cite.editor_id = None;
            self.cite.holds_answer = false;
            return;
        };

        let field = ui
            .id()
            .with(("answer", &input.request_id, self.question_index));
        let before = self.cite.editor_id.replace(field);
        self.cite.holds_answer = question.is_some();
        let locked = choice_only || self.responding.contains(&input.request_id);
        let focused = ui.memory(|m| m.focused());
        // The next question goes on where the last one was answered; and what is typed while
        // nothing has the keyboard is for the active thread.
        let next = before != Some(field) && before.is_some() && focused == before;
        if question.is_some() && !locked && (next || self.typed_here(ui)) {
            ui.memory_mut(|m| m.request_focus(field));
        }
        self.composer_focus.rest(ui);
        let mut submit = false;
        if ui.memory(|m| m.has_focus(field)) {
            let shortcut = self.client_setting("sendShortcut");
            let lines = answer.as_ref().is_some_and(|text| text.contains('\n'));
            let modifier = shortcut == "mod-enter" || (shortcut == "mod-enter-multiline" && lines);
            submit = ui.input_mut(|i| {
                i.consume_key(Modifiers::COMMAND, Key::Enter)
                    || (!modifier && i.consume_key(Modifiers::NONE, Key::Enter))
            });
        }
        if let (Some(question), Some(answer)) = (&question, &mut answer) {
            let was = answer.clone();
            let mut editor = ui.new_child(egui::UiBuilder::new().max_rect(text));
            egui::ScrollArea::vertical()
                .id_salt("answer-scroll")
                .max_height(text.height())
                .show(&mut editor, |ui| {
                    egui::TextEdit::multiline(answer)
                        .id(field)
                        .interactive(!locked)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .font(theme::composer_font())
                        .text_color(theme::foreground())
                        .desired_width(text.width())
                        .min_size(text.size())
                        .layouter(&mut |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                            cite::composer_galley(ui, text.as_str(), &[], wrap)
                        })
                        .show(ui);
                });
            if *answer != was {
                self.type_question(question, std::mem::take(answer));
            }
        }
        let bar_top = text.bottom() + 16.0;
        let right = card.right() - 17.0;
        self.question_actions(ui, right, bar_top, input, &thread, submit);
    }
}

/// A subagent's title without what its provider puts before it; a side chat's as it is.
fn side_title(thread: &Thread) -> String {
    if thread.is_side_chat() {
        thread.title.clone()
    } else {
        crate::model::subagent_display_title(&thread.title)
    }
}
