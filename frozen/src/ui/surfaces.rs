//! Right-panel surfaces (`RightPanelTabs.tsx`): the "Open a surface" launcher
//! an empty panel shows and the tab bar's "+" menu.
//!
//! Beside a chat the panel has no terminal, no diff and no pull requests (Pluto, not upstream):
//! `offers_code_tools` says so to every way that leads there.
use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{
    CornerRadius, Key, Pos2, Rect, ScrollArea, Sense, Ui, UiBuilder, Vec2, WidgetType,
};

use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::widgets::{self, MenuEntry, MenuItem};

/// The room that the buttons at the right of the panel's tabs take (`diff_panel::panel_controls`
/// and the thread's details).
const CONTROLS: f32 = 13.0 + 4.0 * 32.0;

struct Surface {
    label: &'static str,
    icon: &'static str,
    shortcut: &'static str,
    key: Key,
    /// `SURFACE_UNAVAILABLE_HINTS`
    hint: &'static str,
}

/// The one that reads the pull request of the thread's branch (`crate::ui::pull_requests`).
const PULL_REQUEST: &str = "Pull request";

/// The surfaces of code, which a chat goes without.
const TERMINAL: &str = "Terminal";
const DIFF: &str = "Diff";

const SURFACES: [Surface; 9] = [
    Surface {
        label: "Browser",
        icon: "earth",
        shortcut: "B",
        key: Key::B,
        hint: "Needs Chromium or another Chromium-based browser.",
    },
    Surface {
        label: TERMINAL,
        icon: "square-terminal",
        shortcut: "T",
        key: Key::T,
        hint: "Available when a project is open.",
    },
    Surface {
        label: "Files",
        icon: "files",
        shortcut: "F",
        key: Key::F,
        hint: "Available when a project is open.",
    },
    Surface {
        label: DIFF,
        icon: "file-diff",
        shortcut: "D",
        key: Key::D,
        hint: "Available for Git repositories.",
    },
    Surface {
        label: PULL_REQUEST,
        icon: "git-pull-request-arrow",
        shortcut: "P",
        key: Key::P,
        hint: "This thread's branch has no pull request yet.",
    },
    Surface {
        label: LINKED,
        icon: "link-2",
        shortcut: "L",
        key: Key::L,
        hint: "No linked pull requests available.",
    },
    Surface {
        label: "Subagents",
        icon: "bot",
        shortcut: "A",
        key: Key::A,
        hint: "No subagents in this thread yet.",
    },
    Surface {
        label: SIDE_CHAT,
        icon: "messages-square",
        shortcut: "S",
        key: Key::S,
        hint: "Available after the first message.",
    },
    // Pluto: the thread's published pages (`crate::ui::design`).
    Surface {
        label: "Design",
        icon: "palette",
        shortcut: "G",
        key: Key::G,
        hint: "Available once the agent publishes a page.",
    },
];

/// The pull requests of a thread, and its issues, when it names some: then the list is called
/// `LINKED_ITEMS`.
const LINKED: &str = "Linked pull requests";
const LINKED_ITEMS: &str = "Linked items";

/// The one that is not there at all where the server or the thread has none.
const SIDE_CHAT: &str = "Side chat";

pub(crate) const ADD_MENU: &str = "add-surface";
const ROW: f32 = 32.0; // h-8
const ROW_GAP: f32 = 2.0; // gap-0.5
const WIDTH: f32 = 320.0; // max-w-xs

impl crate::app::PanelTab {
    /// A terminal, a diff or pull requests: the panel of a chat has none.
    fn is_of_code(&self) -> bool {
        matches!(
            self,
            Self::Terminal { .. } | Self::Diff | Self::PullRequests | Self::PullRequest(_)
        )
    }
}

impl App {
    /// Whether terminals, diffs and pull requests open beside the main thread: any but a chat.
    pub(crate) fn offers_code_tools(&self) -> bool {
        let main = self.main_thread_id().and_then(|id| self.thread_row(id));
        main.is_none_or(|thread| !self.is_chat_thread(&thread))
    }

    /// Beside a chat, closes the tabs and the drawer that an earlier version left there, without
    /// a word. The terminals' sessions stay on the server, which ends them with the chat.
    pub(crate) fn close_code_tools(&mut self) {
        let Some(main) = self.main_thread_id() else {
            return;
        };
        let panel = self.panels.get(main);
        let tabs = panel.is_some_and(|panel| panel.tabs.iter().any(|tab| tab.is_of_code()));
        let drawer = self.drawers.get(main).is_some_and(|drawer| drawer.open);
        if !(tabs || drawer) || self.offers_code_tools() {
            return;
        }
        let main = main.clone();
        if let Some(panel) = self.panels.get_mut(&main) {
            for index in (0..panel.tabs.len()).rev() {
                if panel.tabs[index].is_of_code() {
                    panel.close(index);
                }
            }
            panel.open &= !tabs || !panel.tabs.is_empty();
        }
        if let Some(drawer) = self.drawers.get_mut(&main) {
            drawer.open = false;
        }
        crate::app::save_ui_state(self);
    }

    /// The surfaces to choose from, those that cannot open now included.
    fn surfaces(&self) -> Vec<&'static Surface> {
        let side_chats = self.side_chat_offered();
        let reads = self.reads_pull_requests();
        let code = self.offers_code_tools();
        let offered = |surface: &&Surface| match surface.label {
            SIDE_CHAT => side_chats,
            PULL_REQUEST => reads && code,
            TERMINAL | DIFF | LINKED => code,
            _ => true,
        };
        SURFACES.iter().filter(offered).collect()
    }

    /// Which surfaces can open: the browser needs the desktop app, the
    /// linked pull requests a linked pull request, the diff a repository.
    fn surface_available(&self, surface: &Surface) -> bool {
        match surface.label {
            SIDE_CHAT => self.side_chat_blocked().is_none(),
            // The browser needs a Chromium-based browser to run headless.
            "Browser" => {
                self.server_browser_enabled() || crate::preview::browser_binary().is_some()
            }
            // `pullRequestsSurfaceAvailable`.
            LINKED => {
                self.links_pull_requests() && self.linked_pull_request_count() > 0
                    || self.linked_issue_count() > 0
            }
            DIFF => self.workspace_is_repo() || self.reaches_repositories(),
            PULL_REQUEST => self.has_branch_pull_request(),
            "Subagents" => self.subagents_available(),
            "Design" => !self.thread_pages().is_empty(),
            _ => true,
        }
    }

    /// What `surface` is called for the open thread.
    fn surface_label(&self, surface: &Surface) -> &'static str {
        match surface.label {
            LINKED if self.linked_issue_count() > 0 => LINKED_ITEMS,
            label => label,
        }
    }

    /// Why `surface` cannot open.
    fn surface_hint(&self, surface: &Surface) -> &'static str {
        let reason = self.side_chat_blocked();
        reason
            .filter(|_| surface.label == SIDE_CHAT)
            .unwrap_or(surface.hint)
    }

    /// `view.reopenClosed`: the last closed panel tab whose thread is
    /// still there opens again, in that thread (a browser tab on its last
    /// page); false when none.
    pub(crate) fn reopen_closed_view(&mut self) -> bool {
        while !self.closed_views.is_empty() {
            let (thread, tab, url) = self.closed_views.remove(0);
            let Some(listed) = self.listed_thread(&thread) else {
                continue;
            };
            if tab.is_of_code() && self.is_chat_thread(listed) {
                continue;
            }
            // A side chat that nobody used went with its tab.
            if let crate::app::PanelTab::Thread { id } = &tab
                && self.listed_thread(id).is_none()
            {
                continue;
            }
            if self.selected.as_deref() != Some(thread.as_str()) {
                self.select_thread(Some(thread));
            }
            if matches!(tab, crate::app::PanelTab::Browser { .. }) {
                let Some(ctx) = self.egui_ctx.clone() else {
                    return false;
                };
                self.open_browser_tab(&ctx, url);
                return true;
            }
            if let Some(panel) = self.panel_mut() {
                let wanted = tab.clone();
                panel.show(tab, |t| *t == wanted);
                panel.open = true;
            }
            return true;
        }
        false
    }

    fn open_surface(&mut self, label: &str) {
        if label == DIFF {
            if let Some(panel) = self.panel_mut() {
                panel.show(crate::app::PanelTab::Diff, |t| {
                    *t == crate::app::PanelTab::Diff
                });
            }
        } else if label == TERMINAL {
            self.open_terminal_tab();
        } else if label == "Browser" {
            if let Some(ctx) = self.egui_ctx.clone() {
                self.open_browser_tab(&ctx, None);
            }
        } else if label == PULL_REQUEST {
            self.open_branch_pull_request();
        } else if label == LINKED {
            self.show_linked_pull_requests();
        } else if label == "Subagents" {
            self.open_subagents();
        } else if label == SIDE_CHAT {
            self.start_side_chat(crate::ui::side_chat::Opening::Nothing);
        } else if label == "Design" {
            self.open_design(None);
        } else if label == "Files"
            && let Some(panel) = self.panel_mut()
        {
            panel.show(crate::app::PanelTab::Files { file: None }, |t| {
                matches!(t, crate::app::PanelTab::Files { .. })
            });
        }
    }

    /// Whether the surface list is shown and a letter of its own was just pressed.
    pub(crate) fn launcher_takes_key(&self, ui: &Ui) -> bool {
        self.panel_open()
            && self.panel().active_tab().is_none()
            && self
                .surfaces()
                .iter()
                .any(|s| self.surface_available(s) && ui.input(|i| i.key_pressed(s.key)))
    }

    /// The empty panel's centered surface list with letter shortcuts;
    /// `body` is the panel below its `topbar`-tall tab bar.
    pub(crate) fn surface_launcher(&mut self, ui: &mut Ui, body: Rect, topbar: f32) {
        let surfaces = self.surfaces();
        let available: Vec<usize> = (0..surfaces.len())
            .filter(|&i| self.surface_available(surfaces[i]))
            .collect();
        // The list centers against the whole panel: the bottom padding
        // matches the topbar above the body.
        let content = 24.0 + 20.0 + 12.0 + surfaces.len() as f32 * (ROW + ROW_GAP) - ROW_GAP + 24.0;
        let center_y = (body.top() + body.bottom() - topbar) / 2.0;
        let top = (center_y - content / 2.0).max(body.top());
        let left = body.center().x - WIDTH / 2.0;
        let launcher = Rect::from_min_size(Pos2::new(left, top), Vec2::new(WIDTH, content));

        // Focus on mount so the letter shortcuts work right away; a focused
        // text field keeps its typing.
        let focus_id = ui.id().with("surface-launcher");
        let focus = ui.interact(launcher, focus_id, Sense::focusable_noninteractive());
        if !self.launcher_focused {
            self.launcher_focused = true;
            self.launcher_highlight = None;
            focus.request_focus();
        }
        let typing = ui.memory(|m| m.focused().is_some_and(|id| id != focus_id));
        let mut chosen: Option<usize> = None;
        if !typing {
            ui.input(|i| {
                if i.modifiers.any() {
                    return;
                }
                for &index in &available {
                    if i.key_pressed(surfaces[index].key) {
                        chosen = Some(index);
                    }
                }
                let count = available.len();
                if count > 0 {
                    let current = self.launcher_highlight;
                    if i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowRight) {
                        self.launcher_highlight = Some(current.map_or(0, |h| (h + 1) % count));
                    } else if i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowLeft) {
                        self.launcher_highlight =
                            Some(current.map_or(count - 1, |h| (h + count - 1) % count));
                    } else if i.key_pressed(Key::Enter)
                        && let Some(h) = current
                    {
                        chosen = available.get(h).copied();
                    }
                }
            });
        }

        let title = "Open a surface";
        let title_width = widgets::text_width(ui, title, font(14.0, Weight::Medium));
        widgets::text(
            ui,
            Pos2::new(launcher.center().x - title_width / 2.0, top + 24.0),
            title,
            font(14.0, Weight::Medium),
            theme::foreground(),
            20.0,
        );
        let mut y = top + 24.0 + 20.0 + 12.0;
        for (index, surface) in surfaces.iter().enumerate() {
            let row = Rect::from_min_size(Pos2::new(left, y), Vec2::new(WIDTH, ROW));
            y += ROW + ROW_GAP;
            let slot = available.iter().position(|&i| i == index);
            let response = ui.interact(
                row,
                ui.id().with(("surface", index)),
                if slot.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if slot.is_some() && response.hovered() {
                self.launcher_highlight = slot;
            }
            let highlighted = slot.is_some() && slot == self.launcher_highlight;
            if highlighted {
                ui.painter().rect_filled(
                    row,
                    widgets::radius(theme::CONTROL_RADIUS as f32),
                    theme::overlay(0.024),
                );
            }
            let alpha = if slot.is_some() { 1.0 } else { 0.5 };
            let color = theme::alpha(theme::foreground(), alpha);
            theme::paint_icon(
                ui,
                surface.icon,
                Rect::from_min_size(
                    Pos2::new(row.left() + 10.0, row.center().y - 8.0),
                    Vec2::splat(16.0),
                ),
                16.0,
                color,
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(row.left() + 36.0, row.top()),
                    Pos2::new(row.right() - 40.0, row.bottom()),
                ),
                self.surface_label(surface),
                font(14.0, Weight::Regular),
                color,
            );
            let kbd = Rect::from_min_size(
                Pos2::new(row.right() - 30.0, row.center().y - 10.0),
                Vec2::splat(20.0),
            );
            ui.painter().rect_filled(
                kbd,
                CornerRadius::same(4),
                theme::alpha(theme::overlay(0.03), alpha),
            );
            let key_font = font(12.0, Weight::Medium);
            let key_width = widgets::text_width(ui, surface.shortcut, key_font.clone());
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(kbd.center().x - key_width / 2.0, kbd.top()),
                    kbd.max,
                ),
                surface.shortcut,
                key_font,
                theme::alpha(theme::muted_foreground(), alpha),
            );
            let response = if slot.is_none() {
                response.on_hover_text(self.surface_hint(surface))
            } else {
                response
            };
            if response.clicked() {
                chosen = Some(index);
            }
        }
        if let Some(index) = chosen {
            self.open_surface(surfaces[index].label);
        }
    }

    /// The tab bar's "+" button and its surface menu.
    /// The panel's tab bar (`RightPanelTabs`): one tab per open surface
    /// (`pl-1.5 pr-2`, a 12px glyph that turns into a close button while the
    /// tab is hovered) and the "+" surface menu.
    pub(crate) fn panel_tab_bar(&mut self, ui: &mut Ui, inner: Rect) {
        let mut left = inner.left() + 8.0;
        if !self.sidebar_docked() {
            // A panel that reaches the window's edge has the sidebar's own button there.
            left = left.max(self.titlebar_left(ui.max_rect()));
        }
        // The tabs scroll before the "+" and the panel's own buttons.
        let strip = Rect::from_min_max(
            Pos2::new(left, 14.0),
            Pos2::new(inner.right() - CONTROLS - 28.0, 38.0),
        );
        let mut room = ui.new_child(UiBuilder::new().max_rect(strip));
        // A wheel that only turns up and down scrolls them too.
        room.style_mut().always_scroll_the_only_direction = true;
        let shown = ScrollArea::horizontal()
            .id_salt("panel-tabs")
            .animated(false)
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(&mut room, |ui| self.panel_tabs(ui));
        self.panel_tab_menu(ui);
        let end = strip.left() + shown.content_size.x.min(strip.width());
        let add = Rect::from_min_size(Pos2::new(end + 4.0, 14.0), Vec2::splat(24.0));
        self.add_surface_button(ui, add);
    }

    fn panel_tabs(&mut self, ui: &mut Ui) {
        let panel = self.panel();
        let left = ui.max_rect().left();
        let mut x = left;
        let mut select = None;
        let mut close = None;
        let mut menu = None;
        let mut active_tab = Rect::NOTHING;
        for (index, tab) in panel.tabs.iter().enumerate() {
            let mut activity = None;
            // What its glyph tells, in a word.
            let mut said = None;
            let (label, icon, tint) = match tab {
                crate::app::PanelTab::Subagents => {
                    activity = self.subagents_activity();
                    ("Subagents".to_owned(), "bot", theme::foreground())
                }
                crate::app::PanelTab::Thread { id } => {
                    let (title, icon, state) = self.thread_tab(id);
                    activity = state;
                    (title, icon, theme::foreground())
                }
                crate::app::PanelTab::Diff => ("Diff".to_owned(), "file-diff", theme::foreground()),
                crate::app::PanelTab::PullRequests => {
                    let label = match self.linked_issue_count() {
                        0 => "Pull requests",
                        _ => LINKED_ITEMS,
                    };
                    (label.to_owned(), "link-2", theme::foreground())
                }
                crate::app::PanelTab::PullRequest(opened) => {
                    let standing = self.opened_standing(opened);
                    let (icon, tint) = standing.as_ref().map_or(
                        ("git-pull-request-arrow", theme::muted_foreground()),
                        crate::ui::pull_requests::state_glyph,
                    );
                    said = standing.map(|standing| standing.word());
                    (opened.label(), icon, tint)
                }
                crate::app::PanelTab::Issue(opened) => {
                    let (label, icon, tint, state) = self.issue_tab(opened);
                    said = state;
                    (label, icon, tint)
                }
                crate::app::PanelTab::Design => {
                    ("Design".to_owned(), "palette", theme::foreground())
                }
                crate::app::PanelTab::Browser { id } => {
                    (self.browser_tab_title(*id), "earth", theme::foreground())
                }
                crate::app::PanelTab::Files { file: None } => {
                    ("Files".to_owned(), "files", theme::foreground())
                }
                crate::app::PanelTab::Terminal { number, .. } => (
                    format!("Terminal {number}"),
                    "square-terminal",
                    theme::foreground(),
                ),
                crate::app::PanelTab::Files { file: Some(path) } => {
                    let name = path.rsplit('/').next().unwrap_or(path).to_owned();
                    let extension = name.rsplit('.').next().unwrap_or_default().to_owned();
                    let (icon, tint) = crate::ui::markdown::language_icon(&extension)
                        .unwrap_or(("file-text", theme::foreground()));
                    (name, icon, tint)
                }
            };
            let mut text_width = widgets::text_width(ui, &label, font(12.0, Weight::Regular));
            if matches!(tab, crate::app::PanelTab::Thread { .. }) {
                // `max-w-36`: a thread's title can be a whole sentence.
                text_width = text_width.min(144.0 - 32.0);
            }
            let rect = Rect::from_min_size(
                Pos2::new(x, 14.0),
                Vec2::new((6.0 + 12.0 + 6.0 + text_width + 8.0).round(), 24.0),
            );
            x = rect.right() + 4.0;
            let active = index == panel.active.min(panel.tabs.len() - 1);
            if active {
                active_tab = rect;
            }
            let response = ui.interact(rect, ui.id().with(("panel-tab", index)), Sense::click());
            if active || response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), theme::accent());
            }
            let glyph = Rect::from_min_size(
                Pos2::new(rect.left() + 4.0, rect.center().y - 8.0),
                Vec2::splat(16.0),
            );
            let close_response = ui
                .interact(
                    glyph,
                    ui.id().with(("close-panel-tab", index)),
                    Sense::click(),
                )
                .on_hover_text(format!("Close {label}"));
            if close_response.hovered() {
                ui.painter()
                    .rect_filled(glyph, CornerRadius::same(6), theme::muted());
            }
            let hovered = ui.rect_contains_pointer(rect);
            crate::ui::forge::paint_icon(
                ui,
                if hovered { "x" } else { icon },
                Rect::from_center_size(glyph.center(), Vec2::splat(12.0)),
                if hovered { theme::foreground() } else { tint },
            );
            if let Some(activity) = activity {
                if !hovered {
                    let dot = Pos2::new(glyph.center().x + 5.0, glyph.center().y - 5.0);
                    ui.painter().circle_filled(dot, 3.0, activity.color());
                }
                response.widget_info(|| {
                    let name = format!("{label}, {}", activity.word());
                    eframe::egui::WidgetInfo::labeled(WidgetType::Button, true, name)
                });
            } else if matches!(
                tab,
                crate::app::PanelTab::Thread { .. }
                    | crate::app::PanelTab::Subagents
                    | crate::app::PanelTab::PullRequest(_)
                    | crate::app::PanelTab::Issue(_)
            ) {
                let name = match said {
                    Some(said) => format!("{label}, {said}"),
                    None => label.clone(),
                };
                response.widget_info(|| {
                    eframe::egui::WidgetInfo::labeled(WidgetType::Button, true, &name)
                });
            }
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    rect.min + Vec2::new(24.0, 0.0),
                    Pos2::new(rect.left() + 24.0 + text_width + 1.0, rect.bottom()),
                ),
                &label,
                font(12.0, Weight::Regular),
                if active {
                    theme::foreground()
                } else {
                    theme::muted_foreground()
                },
            );
            if close_response.clicked() || response.middle_clicked() {
                close = Some(index);
            } else if response.clicked() {
                select = Some(index);
            }
            if response.secondary_clicked()
                && let Some(pos) = response.interact_pointer_pos()
            {
                menu = Some((index, crate::ui::context_menu::State::new(pos)));
            }
        }
        if menu.is_some() {
            self.panel_tab_menu = menu;
        }
        if let Some(index) = close {
            self.close_panel_tab(index, true);
        } else if let Some(index) = select
            && let Some(panel) = self.panel_mut()
        {
            panel.active = index;
            self.focus_panel_terminal();
        }
        let row = Rect::from_min_max(Pos2::new(left, 14.0), Pos2::new(x - 4.0, 38.0));
        ui.allocate_rect(row, Sense::hover());
        // The active tab comes into sight when it changes, and when the room does.
        let known = ui.id().with("panel-tab-seen");
        let room = ui.clip_rect().width();
        let now = (panel.active, panel.tabs.len(), room, self.selected.clone());
        if ui.data(|data| data.get_temp(known)) != Some(now.clone()) {
            ui.data_mut(|data| data.insert_temp(known, now));
            ui.scroll_to_rect(active_tab, None);
        }
    }

    /// Closes tab `index`: a terminal's sessions end (asking first when
    /// `confirm`), a browser tab's page and the other views can come back
    /// (`closedViewStore`, newest first, 20 at most).
    pub(crate) fn close_panel_tab(&mut self, index: usize, confirm: bool) {
        let Some(thread) = self.selected.clone() else {
            return;
        };
        let Some(tab) = self.panel().tabs.get(index).cloned() else {
            return;
        };
        if let crate::app::PanelTab::Terminal { id, split, .. } = &tab {
            let ids: Vec<String> = std::iter::once(id).chain(split.iter()).cloned().collect();
            if confirm {
                self.confirm_close_terminals(&thread, ids, false);
            } else {
                for id in ids {
                    self.close_terminal(&thread, &id);
                }
            }
            return;
        }
        let url = match &tab {
            crate::app::PanelTab::Browser { id } => {
                let url = self
                    .preview
                    .engine
                    .as_ref()
                    .and_then(|e| e.tab(*id))
                    .map(|state| state.url)
                    .filter(|u| !u.trim().is_empty());
                self.close_browser_tab(*id);
                url
            }
            _ => None,
        };
        if let crate::app::PanelTab::Thread { id } = &tab {
            self.side_chat_closed(id);
        }
        if let Some(panel) = self.panel_mut() {
            let shown = panel.active_tab() == Some(&tab);
            panel.close(index);
            // `focusPanelTerminalAfterClose`: a terminal may show in its place.
            if shown {
                self.focus_panel_terminal();
            }
        }
        self.closed_views
            .retain(|(t, v, _)| !(*t == thread && *v == tab));
        self.closed_views.insert(0, (thread, tab, url));
        self.closed_views.truncate(20);
    }

    /// The tab's right-click menu: Copy path for a file, then Close,
    /// Close others, Close to the right and Close all (terminals close
    /// without asking, as upstream's bulk closes do).
    fn panel_tab_menu(&mut self, ui: &mut Ui) {
        let Some((index, state)) = self.panel_tab_menu.take() else {
            return;
        };
        let tabs = self.panel().tabs.clone();
        let Some(tab) = tabs.get(index) else {
            return;
        };
        let mut items = Vec::new();
        if let crate::app::PanelTab::Thread { .. } = tab {
            items.push(crate::ui::context_menu::Item::new(
                "main-view",
                "Open in main view",
            ));
        }
        if let crate::app::PanelTab::Files { file: Some(_) } = tab {
            items.push(crate::ui::context_menu::Item::new("copy-path", "Copy path"));
        }
        items.push(crate::ui::context_menu::Item::new("close", "Close"));
        items.push(crate::ui::context_menu::Item {
            disabled: tabs.len() <= 1,
            ..crate::ui::context_menu::Item::new("close-others", "Close others")
        });
        items.push(crate::ui::context_menu::Item {
            disabled: index + 1 >= tabs.len(),
            ..crate::ui::context_menu::Item::new("close-to-right", "Close to the right")
        });
        items.push(crate::ui::context_menu::Item::new("close-all", "Close all"));
        let mut open = Some(state);
        let chosen = crate::ui::context_menu::show(ui, &mut open, &items);
        if let Some(state) = open {
            self.panel_tab_menu = Some((index, state));
        }
        let Some(chosen) = chosen else {
            return;
        };
        self.panel_tab_menu = None;
        let bulk: Vec<usize> = match chosen.as_str() {
            "copy-path" => {
                if let crate::app::PanelTab::Files { file: Some(path) } = tab {
                    ui.ctx().copy_text(path.clone());
                }
                return;
            }
            "main-view" => {
                if let crate::app::PanelTab::Thread { id } = tab {
                    self.move_to_main_view(id.clone());
                }
                return;
            }
            "close" => {
                self.close_panel_tab(index, true);
                return;
            }
            "close-others" => (0..tabs.len()).filter(|&i| i != index).collect(),
            "close-to-right" => (index + 1..tabs.len()).collect(),
            "close-all" => (0..tabs.len()).collect(),
            _ => return,
        };
        for i in bulk.into_iter().rev() {
            self.close_panel_tab(i, false);
        }
    }

    pub(crate) fn add_surface_button(&mut self, ui: &mut Ui, button: Rect) {
        let open = self.open_menu.as_deref() == Some(ADD_MENU);
        if open {
            ui.painter()
                .rect_filled(button, CornerRadius::same(8), theme::accent());
        }
        if widgets::icon_button(
            ui,
            button,
            "panel-add-tab",
            "plus",
            14.0,
            if open {
                theme::foreground()
            } else {
                theme::muted_foreground()
            },
            "Add a tab",
        )
        .clicked()
        {
            self.open_menu = if open { None } else { Some(ADD_MENU.into()) };
        }
        let surfaces = self.surfaces();
        let entries: Vec<MenuEntry> = surfaces
            .iter()
            .map(|surface| {
                let available = self.surface_available(surface);
                MenuEntry::Item(MenuItem {
                    icon: Some(surface.icon),
                    icon_size: 16.0,
                    shortcut: Some(surface.shortcut),
                    disabled: !available,
                    tooltip: (!available).then(|| self.surface_hint(surface)),
                    ..MenuItem::new(self.surface_label(surface))
                })
            })
            .collect();
        // `sideOffset={6}` against the menu helper's 4px.
        let anchor = button.translate(Vec2::new(0.0, 2.0));
        if let Some(index) =
            widgets::menu(ui, &mut self.open_menu, ADD_MENU, anchor, false, &entries)
        {
            self.open_surface(surfaces[index].label);
        }
    }
}
