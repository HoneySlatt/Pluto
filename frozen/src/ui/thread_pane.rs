//! A thread in a tab of the right panel, beside the main one (`SideThreadPane.tsx`): a subagent or
//! a side chat, live. The timeline, the requests and the composer are drawn by the main view's own
//! code, on the pane that `app/panes.rs` keeps; only a provider's own subagent, which takes no
//! message, has a bar in the composer's place. How a side chat starts and ends is in
//! `side_chat.rs`.
//!
//! And where a link to a thread opens it (`useThreadLifecycle.tsx`): in a tab, or in the main view.

use eframe::egui::{self, CornerRadius, Pos2, Rect, Response, Sense, Ui, Vec2};

use crate::app::{App, PanelTab};
use crate::model::Thread;
use crate::theme::{self, Weight, font};
use crate::ui::subagents::overview::{self, Activity};
use crate::ui::thread_details::{Stop, status_label};
use crate::ui::toasts::Kind;
use crate::ui::widgets;

/// `h-9`.
const HEADER: f32 = 36.0;
/// A provider's subagent bar (`App::provider_subagent_bar`), and what is under it.
const BAR: f32 = 48.0;
const FOOT: f32 = 16.0;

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
    pub(crate) fn show_thread_tab(&mut self, id: &str) {
        if let Some(panel) = self.panel_mut() {
            let of_it =
                |tab: &PanelTab| matches!(tab, PanelTab::Thread { id: shown } if shown == id);
            panel.show(PanelTab::Thread { id: id.to_owned() }, of_it);
            panel.open = true;
        }
    }

    /// Where the tab of the thread `id` is in the main thread's panel.
    fn thread_tab_index(&self, id: &str) -> Option<usize> {
        let of_it = |tab: &PanelTab| matches!(tab, PanelTab::Thread { id: shown } if shown == id);
        self.panel().tabs.iter().position(of_it)
    }

    /// Closes the tab of the thread `id` as its cross does, and the panel if it has no other.
    fn close_thread_tab(&mut self, id: &str) {
        if let Some(index) = self.thread_tab_index(id) {
            self.close_panel_tab(index, true);
            if let Some(panel) = self.panel_mut() {
                panel.open = !panel.tabs.is_empty();
            }
        }
    }

    /// `useOpenSurfaceInMainView`: the thread leaves its tab for the main view. A side chat that
    /// nobody used yet goes there too, where closing the tab would take it away.
    pub(crate) fn move_to_main_view(&mut self, id: String) {
        self.in_main_view(move |app| {
            if let Some(index) = app.thread_tab_index(&id)
                && let Some(panel) = app.panel_mut()
            {
                panel.close(index);
                panel.open = !panel.tabs.is_empty();
            }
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
            // Its composer left with it when this very frame gave the main view to its thread.
            let its_own = app.selected.as_deref() == Some(id) && !app.composer_owner.is_empty();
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
            self.without_composer(ui);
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
        self.settle_requests(ui.ctx(), &mode);
        // The provider owns a native subagent's conversation: a bar takes the composer's place.
        let provider = thread.filter(|t| t.is_provider_native_subagent());
        let (top, overlay) = if provider.is_some() {
            (body.bottom() - FOOT - BAR, FOOT + BAR + 26.0)
        } else {
            let open = self.open_surface_height(ui, column, &mode);
            self.fold_composer(ui, &mode, open);
            (
                self.composer_layout_top(ui, body, column, &mode),
                self.composer_overlay(ui, column, &mode),
            )
        };
        let timeline_width = max_width.min(body.width() - 52.0);
        let timeline_left = (body.center().x - timeline_width / 2.0).round();
        // What is selected here is looked for among this thread's own answers.
        let copies = ui.ctx().plugin::<widgets::CopyCleanup>();
        copies.lock().sourced.clear();
        let wheel = self.take_request_wheel(ui);
        self.timeline(ui, body, timeline_left, timeline_width, overlay);
        ui.input_mut(|i| i.smooth_scroll_delta += wheel);
        if provider.is_none() {
            self.cite_selection(ui, body);
        }
        // The timeline goes under it, not around.
        ui.painter().rect_filled(
            Rect::from_min_max(
                Pos2::new(column_left, top + 22.0),
                Pos2::new(column_left + column, body.bottom()),
            ),
            0.0,
            theme::background(),
        );
        let top_left = Pos2::new(column_left, top);
        if let Some(thread) = provider {
            self.without_composer(ui);
            self.provider_subagent_bar(ui, top_left, column, &thread);
        } else {
            self.composer(ui, top_left, column, false, &mode);
        }
        self.thread_find_bar(ui, body);
        self.thread_error_banner(ui, body);
        self.poll_thread_find(ui.ctx());
        self.bubble_context_popover(ui);
    }

    /// The panel's thread has no composer to write in: nothing is dropped on one, nor typed in it.
    fn without_composer(&mut self, ui: &mut Ui) {
        self.keep_comment();
        self.composer_rect = None;
        self.cite.editor_id = None;
        self.cite.holds_answer = false;
        self.composer_focus.pass(ui, None);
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
        if let Some(chat) = thread.filter(|_| side_chat) {
            let delete = button(&mut right);
            right = self.side_chat_actions(ui, delete, right, chat);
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

    /// A side chat's Delete, in `delete`, and "Add to chat" up to `right`; gives where they start.
    fn side_chat_actions(&mut self, ui: &mut Ui, delete: Rect, right: f32, chat: &Thread) -> f32 {
        let deleting = self.side_chats.being_deleted(&chat.id);
        // A thread the list does not have is gone, or not here yet.
        let listed = self.listed_thread(&chat.id).is_some();
        ui.add_enabled_ui(listed && !deleting, |ui| {
            let muted = theme::muted_foreground();
            let label = "Delete side chat";
            if widgets::icon_button(ui, delete, "pane-delete", "trash", 14.0, muted, label)
                .clicked()
            {
                self.ask_delete_side_chat(chat);
            }
        });
        let label = "Add to chat";
        let text = font(12.0, Weight::Medium);
        let width = widgets::text_width(ui, label, text.clone()).ceil() + 16.0;
        let add = Rect::from_min_max(
            Pos2::new(right - width, delete.top()),
            Pos2::new(right, delete.bottom()),
        );
        let used = chat.latest_user_message_at.is_some();
        ui.add_enabled_ui(used, |ui| {
            let response = ui.interact(add, ui.id().with("pane-add"), Sense::click());
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, used, label));
            if response.hovered() && used {
                ui.painter()
                    .rect_filled(add, CornerRadius::same(8), theme::accent());
            }
            let color = theme::alpha(theme::foreground(), if used { 1.0 } else { 0.64 });
            let inner = add.shrink2(Vec2::new(8.0, 0.0));
            widgets::text_in(ui, inner.expand2(Vec2::new(1.0, 0.0)), label, text, color);
            let response = response
                .on_hover_text("Adds this side chat to the main thread's next message.")
                .on_disabled_hover_text("Available after the first message.");
            if response.clicked() {
                self.add_to_parent(chat);
            }
        });
        add.left() - 6.0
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
}

/// A subagent's title without what its provider puts before it; a side chat's as it is.
fn side_title(thread: &Thread) -> String {
    if thread.is_side_chat() {
        thread.title.clone()
    } else {
        crate::model::subagent_display_title(&thread.title)
    }
}
