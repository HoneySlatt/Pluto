//! The open thread's folder is gone: the card that says so and offers another one
//! (`MissingWorkspaceWarning`, and `missingWorkspace` of `ChatView.tsx`). It takes the place of the
//! error that the last run ended with, at the top of the chat.
//!
//! The server is asked once for each such run whether the folder is back, then when the user asks.
//! Until it is, nothing is sent to the thread.

use eframe::egui::{CornerRadius, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::projects::{self, Standing};
use serde_json::{Value, json};

use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::project_move::path_lines;
use crate::ui::project_requests::Asked;
use crate::ui::toasts::Kind;
use crate::ui::widgets;

/// Why the thread takes no message.
const BLOCKED: &str = "This thread's folder is missing: choose what to do at the top of the chat.";
/// The banner lane's (`thread_error.rs`).
const MAX_WIDTH: f32 = 768.0;

/// What a run did not find, and where the check of it stands.
pub(crate) struct FolderCheck {
    missing: Missing,
    pending: Option<u64>,
    /// The folder is there again, or nobody can tell.
    passed: bool,
}

#[derive(Clone, PartialEq)]
struct Missing {
    thread: String,
    path: String,
    run: Option<String>,
}

impl App {
    /// What the last run of the open thread did not find, when it was its folder.
    fn lost_folder(&self) -> Option<Missing> {
        let thread = self.current_thread()?;
        let error = thread.runtime.as_ref()?.last_error.as_deref()?;
        let path = projects::missing_folder(error)?;
        // A thread that moved since has another one.
        (self.workspace_cwd()? == path).then(|| Missing {
            thread: thread.id.clone(),
            path: path.to_owned(),
            run: thread.latest_run_id.clone(),
        })
    }

    fn check_of(&self, missing: &Missing) -> Option<&FolderCheck> {
        let check = self.projects.folder.as_ref();
        check.filter(|check| check.missing == *missing)
    }

    /// Why no turn starts in the open thread: its folder is missing (`workspaceMissing`), which
    /// holds while the server looks again.
    pub(crate) fn folder_block(&self) -> Option<&'static str> {
        let missing = self.lost_folder()?;
        let check = self.check_of(&missing);
        (!check.is_some_and(|check| check.passed)).then_some(BLOCKED)
    }

    /// Whether a turn may start in the folder of `thread`, and says why when it may not.
    pub(crate) fn may_start_in_folder(&mut self, thread: &str) -> bool {
        let open = self.selected.as_deref() == Some(thread);
        let Some(reason) = self.folder_block().filter(|_| open) else {
            return true;
        };
        self.notify(Kind::Warning, reason);
        false
    }

    /// Why what is typed in the composer cannot leave.
    pub(crate) fn composer_block(&self, draft: bool) -> Option<&str> {
        let keys = self.keys_block();
        let place = keys.or_else(|| self.move_send_block().or_else(|| self.folder_block()));
        let place = place.or_else(|| self.composer_retired(draft));
        place.or_else(|| self.repositories_block(draft))
    }

    /// Draws the card at the top of `body`; `false` when there is nothing to say.
    pub(crate) fn missing_folder_card(&mut self, ui: &mut Ui, body: Rect) -> bool {
        let Some(missing) = self.lost_folder() else {
            self.projects.folder = None;
            return false;
        };
        let known = self.check_of(&missing);
        if known.is_some_and(|check| check.passed) {
            return false;
        }
        let checking = known.is_some_and(|check| check.pending.is_some());
        if known.is_none() && self.connected() {
            self.check_folder(missing.clone());
        }
        let Some(thread) = self.current_thread() else {
            return false;
        };
        let project = self.state.project(&thread.project_id);
        let whole_project = thread.worktree_path.is_none()
            && project.is_some_and(|project| !self.is_scratch(project));
        let moves = self.can_move(&thread) && thread.archived_at.is_none();

        let width = MAX_WIDTH.min(body.width() - 32.0);
        let inner = width - 16.0 - 24.0 - 16.0;
        if inner < 80.0 {
            return true;
        }
        let path = path_lines(ui, &missing.path, inner);
        let mut buttons = Vec::new();
        if moves {
            buttons.push(if whole_project {
                "Change project folder"
            } else {
                "Choose folder"
            });
            buttons.push("Continue without project");
        }
        buttons.push(if checking {
            "Checking…"
        } else {
            "Check again"
        });
        // The buttons go on as many lines as they need.
        let mut places = Vec::new();
        let mut at = Vec2::ZERO;
        for label in buttons {
            let button = widgets::outline_button_width(ui, false, label).min(inner);
            if at.x > 0.0 && at.x + button > inner {
                at = Vec2::new(0.0, at.y + 30.0);
            }
            places.push((label, at, button));
            at.x += button + 6.0;
        }
        let buttons_top = 12.0 + 20.0 + 2.0 + path.size().y + 10.0;
        let height = buttons_top + at.y + 24.0 + 12.0;
        let corner = Pos2::new((body.center().x - width / 2.0).round(), body.top() + 12.0);
        let rect = Rect::from_min_size(corner, Vec2::new(width, height));
        let tone = theme::warning();
        let round = CornerRadius::same(12);
        ui.painter().rect(
            rect,
            round,
            theme::popover(),
            Stroke::NONE,
            StrokeKind::Inside,
        );
        ui.painter().rect(
            rect,
            round,
            theme::alpha(tone, 0.08),
            Stroke::new(1.0, theme::alpha(tone, 0.32)),
            StrokeKind::Inside,
        );
        let icon = Rect::from_min_size(rect.min + Vec2::new(16.0, 14.0), Vec2::splat(16.0));
        theme::paint_icon(ui, "triangle-alert", icon, 16.0, tone);
        let left = rect.left() + 40.0;
        widgets::text(
            ui,
            Pos2::new(left, rect.top() + 12.0),
            "Workspace folder missing",
            font(14.0, Weight::Medium),
            theme::foreground(),
            20.0,
        );
        let under = Pos2::new(left, rect.top() + 34.0);
        ui.painter().galley(under, path, theme::muted_foreground());

        let mut clicked = None;
        for (index, (label, at, width)) in places.into_iter().enumerate() {
            let place = Rect::from_min_size(
                Pos2::new(left, rect.top() + buttons_top) + at,
                Vec2::new(width, 24.0),
            );
            let id = ("missing-folder", index);
            let button = if moves && index == 0 {
                widgets::primary_button(ui, place, id, label, true)
            } else {
                widgets::outline_button(ui, place, id, None, label, CornerRadius::same(8))
            };
            if button.clicked() {
                clicked = Some(label);
            }
        }
        match clicked {
            Some("Change project folder") => self.choose_thread_folder(&thread.id, true),
            Some("Choose folder") => self.choose_thread_folder(&thread.id, false),
            Some("Continue without project") => self.ask_to_move(&thread.id, true),
            Some("Check again") => self.check_folder(missing),
            _ => {}
        }
        true
    }

    fn check_folder(&mut self, missing: Missing) {
        let paths = json!({"paths": [missing.path]});
        let number = self.ask_project(Asked::ThreadFolder, "filesystem.getMetadata", paths);
        self.projects.folder = Some(FolderCheck {
            missing,
            pending: Some(number),
            passed: false,
        });
    }

    pub(crate) fn thread_folder_checked(&mut self, number: u64, result: &Result<Value, String>) {
        let check = self.projects.folder.as_mut();
        let Some(check) = check.filter(|check| check.pending == Some(number)) else {
            return;
        };
        check.pending = None;
        // A check that failed hides nothing of the thread: the run's error shows instead.
        check.passed = match result {
            Ok(answer) => projects::standing(answer) == Some(Standing::Folder),
            Err(_) => true,
        };
    }
}
