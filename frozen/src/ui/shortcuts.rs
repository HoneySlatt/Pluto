//! Global keybindings (`keybindings.ts` `resolveShortcutCommand`, and the
//! handlers in `ChatView.tsx`, `routes/_chat.tsx`, `Sidebar.tsx` and the usage
//! page): the server's resolved bindings, the last match winning, with their
//! when clauses evaluated against this window's state.
//!
//! Handled: the palette modes, Usage and its metric and period keys, new
//! threads, the terminal drawer and its split, new and close, going round
//! the terminals, the right panel and diff toggles, closing a surface and
//! reopening it, thread traversal, jumps and the history (back, forward),
//! undo, settle, pin, read and unread, a new title, the turn before and the
//! next one, citing the selection, copying the thread's reference, steering and
//! editing queued messages, the model picker and the composer's mode, effort
//! and its steps, workspace, branch, previous worktree, stash and dictation,
//! find on the browser's page, and going round the parts of the window, in the
//! settings too (`App::go_round`).
//! A project action's shortcut (`script.<id>.run`) runs it.
//! The alternate sends are the composer's own (`App::composer`'s keys).
//! A page that stands in place of the thread hides it from its keys (`App::is_out_of_sight`).
//! Not ported yet, they fall through: opening the browser, its refresh,
//! address and zoom keys, a right-panel terminal's split, new and close, the
//! composer's host, a pull request's number, stopping a thread, maximizing
//! the panel and themes.
use eframe::egui::{self, Key, Modifiers, Ui};
use serde_json::{Value, json};

use crate::app::{App, Page, PanelTab};
use crate::ui::palette::View;
use crate::ui::terminal_drawer::DrawerAction;

/// The shortcut `key` a press produces (`normalizeEventKey`).
fn event_key(key: Key) -> Option<String> {
    match crate::ui::keybindings::binding_from_key(key, Modifiers::NONE)?.as_str() {
        "space" => Some(" ".into()),
        "esc" => Some("escape".into()),
        token => Some(token.to_owned()),
    }
}

/// Every shortcut key that a press may be (`resolveEventKeys`): the character of the user's layout,
/// and for the key of a symbol, the symbol it has on a US keyboard, which the defaults are named
/// after. Shift turns the first into another character, and a French keyboard has it elsewhere.
fn event_keys(key: Key, physical: Option<Key>, modifiers: Modifiers) -> Vec<String> {
    let Some(typed) = event_key(key) else {
        return Vec::new();
    };
    // `ctrlShiftPunctuationKey`: the comma's key types "." with Shift on a French keyboard, which
    // would step the effort the other way.
    let shifted = modifiers.ctrl && modifiers.shift && !modifiers.alt;
    if shifted && physical == Some(Key::Comma) && key == Key::Period {
        return vec![",".into()];
    }
    let mut keys = vec![typed.clone()];
    let mut add = |other: Option<String>| keys.extend(other.filter(|other| *other != typed));
    if !modifiers.alt && modifiers.shift {
        add(match key {
            Key::OpenCurlyBracket => Some("[".into()),
            Key::CloseCurlyBracket => Some("]".into()),
            _ => None,
        });
    }
    // An unshifted "+" is a zoom key of its own; a named key keeps its name.
    let zoom = key == Key::Plus && !modifiers.shift && !modifiers.alt;
    let letter = typed.chars().all(|c| c.is_ascii_lowercase());
    if !zoom && !letter && typed.chars().count() == 1 {
        let symbol = |key: &Key| {
            matches!(
                key,
                Key::Backtick
                    | Key::Backslash
                    | Key::OpenBracket
                    | Key::CloseBracket
                    | Key::Comma
                    | Key::Period
                    | Key::Slash
                    | Key::Semicolon
                    | Key::Quote
                    | Key::Minus
                    | Key::Equals
                    | Key::Num0
                    | Key::Num1
                    | Key::Num2
                    | Key::Num3
                    | Key::Num4
                    | Key::Num5
                    | Key::Num6
                    | Key::Num7
                    | Key::Num8
                    | Key::Num9
            )
        };
        add(physical.filter(symbol).and_then(event_key));
    }
    keys.dedup();
    keys
}

/// `matchesShortcutModifiers` off macOS: `mod` is Ctrl and nothing maps to Meta.
pub(crate) fn modifiers_match(shortcut: &Value, modifiers: Modifiers) -> bool {
    let flag = |name: &str| shortcut[name] == true;
    !flag("metaKey")
        && modifiers.ctrl == (flag("ctrlKey") || flag("modKey"))
        && modifiers.shift == flag("shiftKey")
        && modifiers.alt == flag("altKey")
}

/// `evaluateWhenNode`: unknown variables are false.
fn when_matches(node: &Value, context: &[(&str, bool)]) -> bool {
    match node["type"].as_str() {
        None => true,
        Some("identifier") => match node["name"].as_str().unwrap_or_default() {
            "true" => true,
            "false" => false,
            name => context.iter().any(|(n, on)| *n == name && *on),
        },
        Some("not") => !when_matches(&node["node"], context),
        Some("and") => {
            when_matches(&node["left"], context) && when_matches(&node["right"], context)
        }
        Some("or") => when_matches(&node["left"], context) || when_matches(&node["right"], context),
        Some(_) => false,
    }
}

/// What sends the message, then opens the next thread.
const SEND_AND_NEXT: &str = "composer.sendAndNextThread";

/// `resolveShortcutForComposerModifier`: where Mod+Enter is what sends, the binding that has it
/// asks for Shift too.
fn gives_way(binding: &Value, context: &[(&str, bool)]) -> bool {
    let shortcut = &binding["shortcut"];
    let others = ["metaKey", "ctrlKey", "altKey", "shiftKey"];
    context.contains(&("composerRequiresModifier", true))
        && binding["command"] == SEND_AND_NEXT
        && shortcut["key"] == "enter"
        && shortcut["modKey"] == true
        && others.iter().all(|key| shortcut[key] != true)
}

/// F1 and the others, which write nothing.
fn is_function_key(key: Key) -> bool {
    let number = key.name().strip_prefix('F').map(str::parse::<u8>);
    number.is_some_and(|number| number.is_ok())
}

/// Whether a key is a shortcut of the recent threads, and then whether it goes backwards.
pub(crate) fn recent_direction(
    bindings: &Value,
    key: Key,
    physical: Option<Key>,
    modifiers: Modifiers,
) -> Option<bool> {
    let keys = event_keys(key, physical, modifiers);
    bindings.as_array()?.iter().rev().find_map(|binding| {
        let backwards = match binding["command"].as_str()? {
            "thread.recent.next" => false,
            "thread.recent.previous" => true,
            _ => return None,
        };
        let shortcut = &binding["shortcut"];
        let pressed = keys.iter().any(|key| shortcut["key"] == key.as_str())
            && modifiers_match(shortcut, modifiers);
        pressed.then_some(backwards)
    })
}

/// The keys that went down since the last frame.
fn presses(ui: &Ui) -> Vec<(Key, Option<Key>, Modifiers)> {
    ui.input(|i| {
        let pressed = i.events.iter().filter_map(|event| match event {
            egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat: false,
                modifiers,
            } => Some((*key, *physical_key, *modifiers)),
            _ => None,
        });
        pressed.collect()
    })
}

/// `resolveShortcutCommand`: the last binding whose condition holds and
/// whose shortcut matches the press, by any of its `keys`.
fn resolve(
    bindings: &Value,
    keys: &[String],
    modifiers: Modifiers,
    context: &[(&str, bool)],
) -> Option<String> {
    bindings.as_array()?.iter().rev().find_map(|binding| {
        let mut modifiers = modifiers;
        if gives_way(binding, context) {
            modifiers.shift = !modifiers.shift;
        }
        (when_matches(&binding["whenAst"], context)
            && keys
                .iter()
                .any(|key| binding["shortcut"]["key"] == key.as_str())
            && modifiers_match(&binding["shortcut"], modifiers))
        .then(|| binding["command"].as_str().unwrap_or_default().to_owned())
    })
}

/// `shortcutLabelForCommand` (`findEffectiveShortcutForCommand`): the label of
/// the last binding of `command` whose condition holds, unless a later binding
/// claims the same keys.
pub(crate) fn effective_shortcut_label(
    bindings: &Value,
    command: &str,
    context: &[(&str, bool)],
) -> Option<String> {
    effective_shortcut(bindings, command, context)
        .map(|shortcut| crate::ui::action_editor::format_shortcut(&shortcut))
}

/// `findEffectiveShortcutForCommand`: the shortcut behind
/// [`effective_shortcut_label`].
pub(crate) fn effective_shortcut(
    bindings: &Value,
    command: &str,
    context: &[(&str, bool)],
) -> Option<Value> {
    let mut claimed = std::collections::HashSet::new();
    for binding in bindings.as_array()?.iter().rev() {
        if !when_matches(&binding["whenAst"], context) {
            continue;
        }
        let shortcut = &binding["shortcut"];
        let flag = |name: &str| shortcut[name] == true;
        let conflict = (
            shortcut["key"].as_str().unwrap_or_default().to_owned(),
            flag("metaKey"),
            flag("ctrlKey") || flag("modKey"),
            flag("shiftKey"),
            flag("altKey"),
        );
        if !claimed.insert(conflict) {
            continue;
        }
        if binding["command"] == command {
            return Some(shortcut.clone());
        }
    }
    None
}

/// Whether `command` acts on one thread's view, its composer first: it is the active one's. The
/// others are the window's.
fn of_the_active_thread(command: &str) -> bool {
    let its_own = [
        "chat.find",
        "chat.citeSelection",
        "thread.copyReference",
        "thread.toggleRead",
        "thread.previousTurn",
        "thread.nextTurn",
        "thread.steerQueuedMessage",
        "thread.editQueuedMessage",
    ];
    command.starts_with("composer.")
        || command.starts_with("modelPicker.")
        || its_own.contains(&command)
}

impl App {
    /// Runs the command bound to a key pressed this frame, consuming it.
    pub(crate) fn run_shortcuts(&mut self, ui: &Ui) {
        let presses = presses(ui);
        if presses.is_empty() {
            return;
        }
        let terminal_focus = self.terminal_focused();
        let focused = ui.memory(|m| m.focused().is_some()) && !terminal_focus;
        // A line of the sidebar or a button that has the keyboard writes nothing.
        let page_focus = self.web_page_focused(ui.ctx());
        let editable = ui.ctx().text_edit_focused() || page_focus;
        let active = self.in_active_pane(|app| {
            let menu = app.open_menu.as_deref();
            let field = app.cite.editor_id;
            (
                menu.is_some_and(|menu| menu.contains("model")),
                app.current_thread().is_some_and(|t| t.is_running()),
                field.is_some_and(|id| ui.memory(|m| m.has_focus(id))),
            )
        });
        let (model_picker, running, composer_focus) = active.unwrap_or_default();
        let thread = self.current_thread();
        let terminal_open = self.drawer_open();
        let panel_open = thread.is_some() && self.panel_open();
        let preview_open = self.browser_open();
        let context = [
            ("terminalFocus", terminal_focus),
            ("terminalOpen", terminal_open),
            (
                "previewFocus",
                preview_open && self.browser_focused(ui.ctx()),
            ),
            ("previewOpen", preview_open),
            ("rightPanelOpen", panel_open),
            ("turnRunning", running),
            ("draftThreadRoute", self.selected.is_none()),
            ("isWeb", false),
            ("isDesktop", true),
            ("editableFocus", editable),
            ("modelPickerOpen", model_picker),
            ("usagePageOpen", self.page == Some(Page::Usage)),
            ("composerFocus", composer_focus),
        ];
        for (key, physical, modifiers) in presses {
            // Plain keys only count where a binding asks for them (the usage
            // page's c/t/l) and never while typing.
            if !modifiers.ctrl && !modifiers.alt && focused && !is_function_key(key) {
                continue;
            }
            let Some(command) = resolve(
                &self.state.config["keybindings"],
                &event_keys(key, physical, modifiers),
                modifiers,
                &context,
            ) else {
                continue;
            };
            // The page that has the keyboard may use the key: it keeps all but the browser's own.
            if page_focus && !command.starts_with("preview.") {
                if !std::mem::replace(&mut self.preview.told_to_leave, true) {
                    let told = "The page has the keyboard. Shift+Escape gives it back to Pluto.";
                    self.notify(crate::ui::toasts::Kind::Info, told);
                }
                continue;
            }
            let handled = match command.as_str() {
                // In the open project filter, the key is the highlighted project's.
                "thread.pin" if self.pin_highlighted_project() => true,
                hidden if self.is_out_of_sight(hidden) => false,
                // What is over the window keeps the key, which has no other use there.
                "workspace.focusNext" | "workspace.focusPrevious" => {
                    self.go_round(ui, command == "workspace.focusNext");
                    true
                }
                "thread.previousTurn" | "thread.nextTurn" | "chat.citeSelection"
                    if self.floats_over(ui) || !self.active_thread_in_sight() =>
                {
                    false
                }
                // What these change shows behind the menu, the dialog or the panel that is open; no
                // command of a thread runs under the palette (`run_command`).
                "thread.toggleRead" | "thread.regenerateTitle"
                    if self.menu_open()
                        || self.list_is_covered(ui)
                        || !self.active_thread_in_sight() =>
                {
                    false
                }
                // As in T3, the thread of the panel is not given a title, nor is the other one.
                "thread.regenerateTitle" if self.panel_thread_active() => false,
                // The level shows in the composer.
                "composer.increaseEffort" | "composer.decreaseEffort"
                    if !self.panel_thread_active() && self.main_composer_covered() =>
                {
                    false
                }
                // Even where the server cannot search the thread: the diff is searched here.
                "chat.find" if self.diff_has_focus(ui.ctx()) => {
                    self.open_diff_find();
                    true
                }
                command if of_the_active_thread(command) => {
                    let run = self.in_active_pane(|app| match command {
                        // The first press shows the level, the next ones change it.
                        "composer.increaseEffort" | "composer.decreaseEffort"
                            if app.unfold_composer(ui.ctx()) =>
                        {
                            true
                        }
                        "thread.steerQueuedMessage" => app.steer_next_queued(),
                        "thread.editQueuedMessage" => app.edit_latest_queued(ui.ctx()),
                        "composer.dictation" => app.dictation_shortcut(key, modifiers),
                        _ => app.run_command(command),
                    });
                    run.unwrap_or(false)
                }
                "thread.recent.next" => self.switch_recent(ui.ctx(), false, modifiers),
                "thread.recent.previous" => self.switch_recent(ui.ctx(), true, modifiers),
                _ => self.run_command(&command),
            };
            if handled {
                ui.ctx().input_mut(|i| i.consume_key(modifiers, key));
            }
        }
    }

    /// The settings stand in the window's place, and their own keys with them: only those that go
    /// round its parts are read there. Not while a shortcut is being recorded.
    pub(crate) fn settings_shortcuts(&mut self, ui: &Ui) {
        if self.records_a_shortcut() {
            return;
        }
        let context = [
            ("isDesktop", true),
            ("editableFocus", ui.ctx().text_edit_focused()),
        ];
        for (key, physical, modifiers) in presses(ui) {
            let keys = event_keys(key, physical, modifiers);
            let bindings = &self.state.config["keybindings"];
            let typed = !modifiers.ctrl && !modifiers.alt && !is_function_key(key);
            let command = resolve(bindings, &keys, modifiers, &context).filter(|_| !typed);
            let palette = match command.as_deref() {
                Some("workspace.focusNext") => None,
                Some("workspace.focusPrevious") => None,
                Some("commandPalette.toggle") => Some(View::Root),
                Some("filePicker.toggle") => Some(View::Files),
                Some("projectSearch.toggle") => Some(View::Content),
                _ => continue,
            };
            match palette {
                None => self.go_round(ui, command.as_deref() == Some("workspace.focusNext")),
                // A dialog waits for its answer.
                Some(_) if !self.palette.open && self.floats_over(ui) => continue,
                Some(view) => self.toggle_palette(view),
            }
            ui.ctx().input_mut(|i| i.consume_key(modifiers, key));
        }
    }

    /// Whether the key that sends the message of the open thread, then opens the next one, was
    /// pressed in its composer. It is read here, where the message is, and by no other.
    pub(crate) fn send_and_next_pressed(&self, ui: &Ui) -> bool {
        let context = [
            ("composerFocus", true),
            ("editableFocus", true),
            ("isDesktop", true),
            ("composerRequiresModifier", self.sends_with_modifier()),
        ];
        let bindings = &self.state.config["keybindings"];
        presses(ui).into_iter().any(|(key, physical, modifiers)| {
            let keys = event_keys(key, physical, modifiers);
            let command = resolve(bindings, &keys, modifiers, &context);
            command.as_deref() == Some(SEND_AND_NEXT)
                && ui.input_mut(|i| i.consume_key(modifiers, key))
        })
    }

    /// Whether `command` acts on the open thread, its composer, its menus or its panels while a
    /// page stands in their place: the user would not see what it does, and the page may have its
    /// own use of the key. The commands named here act on the window, on the list of threads or on
    /// the page itself; one that is not is taken to act on the thread.
    pub(crate) fn is_out_of_sight(&self, command: &str) -> bool {
        let anywhere = matches!(
            command,
            "commandPalette.toggle"
                | "filePicker.toggle"
                | "projectSearch.toggle"
                | "chat.new"
                | "chat.newLocal"
                | "chat.newWithoutProject"
                | "sidebar.toggle"
                | "thread.undo"
                | "thread.previous"
                | "thread.next"
                | "navigation.back"
                | "navigation.forward"
                | "workspace.focusNext"
                | "workspace.focusPrevious"
        ) || command.starts_with("thread.jump.")
            || command.starts_with("thread.recent.")
            || command.starts_with("usage.");
        self.page.is_some() && !anywhere
    }

    /// Runs a keybinding command; returns whether it was handled.
    fn run_command(&mut self, command: &str) -> bool {
        // The open palette keeps only the commands that switch its mode.
        let palette_command = matches!(
            command,
            "commandPalette.toggle" | "filePicker.toggle" | "projectSearch.toggle" | "usage.open"
        );
        if self.palette.open && !palette_command {
            return false;
        }
        let thread = self.current_thread();
        match command {
            "commandPalette.toggle" => self.toggle_palette(View::Root),
            "filePicker.toggle" => self.toggle_palette(View::Files),
            "projectSearch.toggle" => self.toggle_palette(View::Content),
            "usage.open" => {
                self.palette = Default::default();
                self.open_usage();
            }
            // With several projects the new-thread shortcut asks where.
            "chat.new" if self.pickable_projects().len() > 1 => {
                self.toggle_palette(View::NewThreadIn)
            }
            "chat.new" | "chat.newLocal" => self.start_draft(None),
            // Drafts and servers without thread search leave Mod+F alone.
            "chat.find" if thread.is_some() && self.state.config["threadFind"] == true => {
                self.open_thread_find()
            }
            "sidebar.toggle" => self.toggle_sidebar(),
            // Mod+Z falls through when there is nothing to undo.
            "thread.undo" => return self.undo_last(),
            "view.reopenClosed" => return self.reopen_closed_view(),
            "composer.stash" if self.settings_page.is_none() => self.stash_shortcut(),
            "threadPanel.toggle" if self.thread_details_available() => {
                use crate::ui::thread_details::MENU;
                let open = self.open_menu.as_deref() == Some(MENU);
                self.open_menu = (!open).then(|| MENU.to_owned());
            }
            "editor.openFavorite" => return self.open_in_favorite(),
            "chat.newWithoutProject" if self.scratch_root().is_some() => {
                self.start_scratch_thread()
            }
            "terminal.toggle" if thread.is_some() => self.toggle_terminal_drawer(),
            "rightPanel.toggle" if thread.is_some() => {
                if let Some(panel) = self.panel_mut() {
                    panel.open = !panel.open;
                    self.focus_panel_terminal();
                }
            }
            "rightPanel.close" => {
                let Some(panel) = self.panel_mut().filter(|p| p.open && !p.tabs.is_empty()) else {
                    return false;
                };
                let index = panel.active.min(panel.tabs.len() - 1);
                self.close_panel_tab(index, true);
                if let Some(panel) = self.panel_mut()
                    && panel.tabs.is_empty()
                {
                    panel.open = false;
                }
            }
            // The tab bar's "+" menu.
            "rightPanel.new" if !self.panel().tabs.is_empty() => {
                self.open_menu = Some(crate::ui::surfaces::ADD_MENU.to_owned());
            }
            "diff.toggle" if thread.is_some() => {
                if let Some(panel) = self.panel_mut() {
                    if panel.open && panel.active_tab() == Some(&PanelTab::Diff) {
                        panel.open = false;
                    } else {
                        panel.open = true;
                        panel.show(PanelTab::Diff, |t| *t == PanelTab::Diff);
                    }
                }
            }
            "thread.previous" | "thread.next" => {
                let ids = self.ordered_sidebar_threads();
                let target = match self.selected.as_ref() {
                    None if command == "thread.previous" => ids.last().cloned(),
                    None => ids.first().cloned(),
                    Some(current) => {
                        let Some(index) = ids.iter().position(|id| id == current) else {
                            return false;
                        };
                        if command == "thread.previous" {
                            index.checked_sub(1).and_then(|i| ids.get(i)).cloned()
                        } else {
                            ids.get(index + 1).cloned()
                        }
                    }
                };
                let Some(target) = target else {
                    return false;
                };
                self.select_thread(Some(target));
            }
            "navigation.back" | "navigation.forward" => {
                let back = command == "navigation.back";
                let (from, to) = if back {
                    (&mut self.nav_back, &mut self.nav_forward)
                } else {
                    (&mut self.nav_forward, &mut self.nav_back)
                };
                let Some(target) = from.pop() else {
                    return false;
                };
                to.push(self.selected.clone());
                self.navigating = true;
                self.select_thread(target);
                self.navigating = false;
            }
            "thread.copyReference" => {
                // `resolveThreadReferenceCopyTarget`: the thread's pull
                // request link, else its id.
                let Some(thread) = thread else {
                    return false;
                };
                let link = crate::ui::thread_pull_requests::current_link(&thread.pull_requests)
                    .and_then(|l| l["url"].as_str())
                    .map(str::to_owned)
                    .or_else(|| {
                        thread
                            .linked_pull_request
                            .as_ref()
                            .or(thread.branch_pull_request.as_ref())
                            .and_then(|pr| pr["url"].as_str().map(str::to_owned))
                    });
                let (value, title) = match link {
                    Some(url) => (url, "PR link copied"),
                    None => (thread.id.clone(), "Thread ID copied"),
                };
                if let Some(ctx) = &self.egui_ctx {
                    ctx.copy_text(value.clone());
                }
                self.toasts.add(
                    crate::ui::toasts::Toast::new(crate::ui::toasts::Kind::Success, title)
                        .description(value),
                );
            }
            "thread.previousTurn" => return self.go_to_turn(false),
            "thread.nextTurn" => return self.go_to_turn(true),
            "chat.citeSelection" => return self.ask_to_cite(),
            "thread.toggleRead" => return self.toggle_read(),
            "thread.regenerateTitle" => return self.regenerate_title(),
            "preview.find" => self.find_on_page(),
            "modelPicker.toggle" => self.toggle_menu("model-picker"),
            "composer.increaseEffort" => self.step_effort(true),
            "composer.decreaseEffort" => self.step_effort(false),
            "composer.mode" | "composer.effort" => {
                let menu = if command == "composer.mode" {
                    self.composer_controls.0
                } else {
                    self.composer_controls.1
                };
                let Some(menu) = menu else {
                    return false;
                };
                self.toggle_menu(menu);
            }
            "composer.workspace" if self.selected.is_none() => {
                self.toggle_menu("composer-workspace")
            }
            "composer.branch" if self.own_folder_is_repo() => {
                self.toggle_menu(crate::ui::branch_picker::MENU)
            }
            "composer.previousWorktree" if self.selected.is_none() => {
                let current = self.draft_workspace().and_then(|w| w.worktree.clone());
                let Some((branch, path)) = self.draft_project().and_then(|project| {
                    crate::ui::branch_picker::previous_worktree(
                        &self.state.threads,
                        &project.id,
                        current.as_deref(),
                    )
                }) else {
                    return false;
                };
                self.use_previous_worktree(branch, path);
            }
            "terminal.split" | "terminal.splitVertical" | "terminal.new" | "terminal.close"
                if thread.is_some() =>
            {
                return self.terminal_command(command);
            }
            "terminal.previous" | "terminal.next" if thread.is_some() => {
                self.cycle_terminal(command == "terminal.next")
            }
            // `projectScriptIdFromCommand`: an action's shortcut runs it in
            // the open thread's project.
            script if script.starts_with("script.") && script.ends_with(".run") => {
                let id = &script["script.".len()..script.len() - ".run".len()];
                let Some(project) = thread.as_ref().map(|t| t.project_id.clone()) else {
                    return false;
                };
                let Some(entry) = self
                    .project_scripts(&project)
                    .into_iter()
                    .find(|s| s["id"] == id)
                else {
                    return false;
                };
                self.run_project_script(&project, &entry);
            }
            "modelPicker.previousProvider" => self.picker_cycle = Some(-1),
            "modelPicker.nextProvider" => self.picker_cycle = Some(1),
            jump if jump.starts_with("modelPicker.jump.") => {
                let index: usize = jump["modelPicker.jump.".len()..].parse().unwrap_or(0);
                self.picker_jump = Some(index);
            }
            jump if jump.starts_with("thread.jump.") => {
                let index: usize = jump["thread.jump.".len()..].parse().unwrap_or(0);
                let Some(target) = self
                    .ordered_sidebar_threads()
                    .get(index.wrapping_sub(1))
                    .cloned()
                else {
                    return false;
                };
                self.select_thread(Some(target));
            }
            "thread.settle" if self.capability("threadSettlement") => {
                let Some(thread) = thread else {
                    return false;
                };
                if thread.settled_override.as_deref() == Some("settled") {
                    let mut cmd = crate::model::command("thread.unsettle", &thread.id);
                    cmd["reason"] = json!("user");
                    self.dispatch_titled(cmd, "Failed to un-settle thread");
                } else {
                    let settle = crate::model::command("thread.settle", &thread.id);
                    self.park(&thread.id, settle, crate::ui::park::Park::Settle, &[]);
                }
            }
            "thread.pin" if self.capability("threadPinning") => {
                let Some(thread) = thread else {
                    return false;
                };
                if thread.pinned_at.is_some() {
                    self.unpin(&thread);
                } else {
                    let pin = self.pin_command(&thread.id);
                    self.dispatch_titled(pin, "Failed to pin thread");
                }
            }
            "usage.cost" | "usage.tokens" | "usage.limits" if self.page == Some(Page::Usage) => {
                let metric = ["usage.cost", "usage.tokens", "usage.limits"]
                    .iter()
                    .position(|c| *c == command)
                    .unwrap_or(0);
                self.usage.metric = metric;
                if metric == 2 {
                    self.usage.now = chrono::Utc::now();
                    self.refresh_limits(true);
                }
            }
            period if period.starts_with("usage.period.") && self.page == Some(Page::Usage) => {
                let Some(index) = ["day", "week", "month", "quarter"]
                    .iter()
                    .position(|p| period.ends_with(p))
                else {
                    return false;
                };
                if self.usage.metric == 2 {
                    return false;
                }
                self.usage.period = index;
                self.usage.window = None;
            }
            _ => return false,
        }
        true
    }

    /// `thread.previousTurn` and `thread.nextTurn`: the conversation goes there as it is drawn.
    pub(crate) fn go_to_turn(&mut self, forward: bool) -> bool {
        let view = &mut self.timeline_view;
        let shown = self.selected.as_ref() == Some(&view.thread_id) && view.viewport > 0.0;
        if shown {
            view.turn = Some(forward);
        }
        shown
    }

    /// `thread.toggleRead`: a finished answer not seen yet is, else the thread is unread again.
    /// Nothing to tell of a thread that works, was stopped, or whose last run was a quiet one.
    fn toggle_read(&mut self) -> bool {
        let Some(thread) = self.current_thread() else {
            return false;
        };
        let run = thread.latest_run.as_ref();
        let Some(completed) = run
            .filter(|run| !matches!(run.status.as_str(), "interrupted" | "cancelled"))
            .and_then(|run| run.completed_at.clone())
        else {
            return false;
        };
        let working = thread.runtime.as_ref().is_some_and(|r| !r.can_archive());
        if working || thread.latest_run_quiet == Some(true) {
            return false;
        }
        if !self.is_unread(&thread) {
            self.mark_unread(&thread);
            return true;
        }
        let time = crate::timeline::parse_time;
        let later = time(&thread.updated_at) > time(&completed);
        let seen = if later {
            &thread.updated_at
        } else {
            &completed
        };
        // The server has the wake and the answer seen by the same mark.
        self.acknowledge_woke(&thread.id, seen);
        true
    }

    /// `thread.regenerateTitle`: the server writes a new one, one at a time.
    fn regenerate_title(&mut self) -> bool {
        let offered = self.capability("threadTitleRegeneration");
        let Some(thread) = self.current_thread().filter(|_| offered) else {
            return false;
        };
        if thread.title_regeneration.is_none() {
            let mut command = crate::model::command("thread.metadata.update", &thread.id);
            command["regenerateTitle"] = json!(true);
            self.dispatch_titled(command, "Failed to regenerate thread title");
        }
        true
    }

    /// `cycleThreadTerminal`: gives the keyboard to the next terminal, or the previous one, of the
    /// drawer or of the panel, whichever has it; after the last comes the first.
    fn cycle_terminal(&mut self, next: bool) {
        let (Some(thread), Some(focused)) = (self.selected.clone(), self.focused_terminal()) else {
            return;
        };
        let beside = |ids: &[String], active: &str| {
            let index = ids.iter().position(|id| id == active)?;
            let step = if next { 1 } else { ids.len() - 1 };
            Some(ids[(index + step) % ids.len()].clone())
        };
        if let Some(drawer) = self.drawers.get(&thread).filter(|drawer| drawer.open) {
            let groups = drawer.groups.iter();
            let ids: Vec<String> = groups.flat_map(|group| group.ids.clone()).collect();
            if ids.contains(&focused) {
                if let Some(id) = beside(&ids, &drawer.active) {
                    self.drawer_action(&thread, DrawerAction::Activate(id));
                }
                return;
            }
        }
        let terminals = |tab: &PanelTab| match tab {
            PanelTab::Terminal { id, split, .. } => {
                std::iter::once(id).chain(split).cloned().collect()
            }
            _ => Vec::new(),
        };
        let Some(panel) = self.panel_mut().filter(|panel| panel.open) else {
            return;
        };
        let ids: Vec<String> = panel.tabs.iter().flat_map(terminals).collect();
        let Some(id) = beside(&ids, &focused) else {
            return;
        };
        let holds = |tab: &PanelTab| terminals(tab).contains(&id);
        let Some(index) = panel.tabs.iter().position(holds) else {
            return;
        };
        panel.active = index;
        let place = terminals(&panel.tabs[index]).iter().position(|t| *t == id);
        if let (PanelTab::Terminal { active, .. }, Some(place)) = (&mut panel.tabs[index], place) {
            *active = place;
        }
        self.focus_panel_terminal();
    }

    /// Opens a menu, or closes it when it is the open one.
    fn toggle_menu(&mut self, menu: &str) {
        self.open_menu = if self.open_menu.as_deref() == Some(menu) {
            None
        } else {
            Some(menu.to_owned())
        };
    }
}

#[cfg(test)]
mod command_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::settings_parts::testing::Client;

    /// The client on a thread with a draft, `page` in its place, once Ctrl, Shift too when asked,
    /// and `key` were pressed, bound to `command` as the server binds it.
    fn pressed(page: Option<Page>, command: &str, key: Key, shift: bool) -> Client {
        let mut client = Client::new("", egui::Vec2::new(1440.0, 900.0), None);
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2, "projects": [
            {"id": "p", "title": "App", "workspaceRoot": "/srv/app",
                "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z"}],
            "threads": [{"id": "a", "projectId": "p", "title": "Fix the build",
                "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z",
                "modelSelection": {"instanceId": "codex", "model": "gpt-6"}}]}});
        let app = client.app();
        app.state.shell(&shell).expect("the shell loads");
        let token = event_key(key).expect("a key with a name");
        app.state.config["keybindings"] = json!([{"command": command,
            "shortcut": {"key": token, "modKey": true, "shiftKey": shift}}]);
        app.select_thread(Some("a".into()));
        client.steps(3);
        client.app().composer = "For later".into();
        client.app().page = page;
        client.steps(3);
        client.app().open_menu = None;
        client.sent();
        let modifiers = Modifiers {
            ctrl: true,
            command: true,
            shift,
            ..Modifiers::NONE
        };
        for pressed in [true, false] {
            client.harness.event(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            });
        }
        client.steps(3);
        client
    }

    #[test]
    fn no_key_reaches_the_thread_that_a_page_hides() {
        let pages = [
            Page::Usage,
            Page::PullRequests,
            Page::Issues,
            Page::Design,
            Page::Workflows,
        ];
        for page in std::iter::once(None).chain(pages.map(Some)) {
            let hidden = page.is_some();
            let mut client = pressed(page, "composer.stash", Key::S, false);
            let stashed = client.app().composer.is_empty();
            assert_eq!(stashed, !hidden, "the stash, {page:?}");
            for (command, key) in [
                ("modelPicker.toggle", Key::M),
                ("composer.branch", Key::G),
                ("composer.effort", Key::E),
                ("composer.mode", Key::A),
                ("threadPanel.toggle", Key::B),
            ] {
                let mut client = pressed(page, command, key, true);
                let menu = client.app().open_menu.clone();
                assert!(!hidden || menu.is_none(), "{command}, {page:?}: {menu:?}");
                assert!(hidden || command != "modelPicker.toggle" || menu.is_some());
            }
            let mut client = pressed(page, "terminal.toggle", Key::J, false);
            assert_eq!(
                client.app().drawer_open(),
                !hidden,
                "the terminal, {page:?}"
            );
            for command in [
                "thread.settle",
                "thread.pin",
                "thread.steerQueuedMessage",
                "thread.editQueuedMessage",
                "script.build.run",
                "a.command.to.come",
            ] {
                let out_of_sight = client.app().is_out_of_sight(command);
                assert_eq!(out_of_sight, hidden, "{command}, {page:?}");
            }

            // What does not act on the thread goes on.
            let mut client = pressed(page, "commandPalette.toggle", Key::K, false);
            assert!(client.app().palette.open, "the palette, {page:?}");
            let mut client = pressed(page, "chat.new", Key::N, false);
            assert_eq!(client.app().selected, None, "a new thread, {page:?}");
            assert_eq!(client.app().page, None, "a new thread, {page:?}");
            for command in [
                "sidebar.toggle",
                "thread.next",
                "thread.jump.3",
                "usage.cost",
            ] {
                assert!(!client.app().is_out_of_sight(command), "{command}");
            }
        }
    }

    #[test]
    fn the_last_matching_binding_wins_under_its_condition() {
        let bindings = json!([
            {"command": "diff.toggle", "shortcut": {"key": "d", "modKey": true},
             "whenAst": {"type": "not", "node": {"type": "identifier", "name": "terminalFocus"}}},
            {"command": "terminal.split", "shortcut": {"key": "d", "modKey": true},
             "whenAst": {"type": "identifier", "name": "terminalFocus"}},
        ]);
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        };
        let d = ["d".to_owned()];
        let typing = [("terminalFocus", false)];
        let terminal = [("terminalFocus", true)];
        assert_eq!(
            resolve(&bindings, &d, ctrl, &typing).as_deref(),
            Some("diff.toggle")
        );
        assert_eq!(
            resolve(&bindings, &d, ctrl, &terminal).as_deref(),
            Some("terminal.split")
        );
        assert_eq!(resolve(&bindings, &d, Modifiers::NONE, &typing), None);
        assert_eq!(event_key(Key::Space).as_deref(), Some(" "));
    }
}
