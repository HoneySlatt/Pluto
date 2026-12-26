//! The section of a project's settings.

use eframe::egui::{Id, Pos2, Rect, Ui, Vec2};
use pluto_core::undrawn::named;
use pluto_core::worktree_layout::{self as layout, Command};

use super::text::command_text;
use super::{APPROVE, LAYOUT_TARGET};
use crate::app::App;
use crate::model::Project;
use crate::theme::{self, Weight, font};
use crate::ui::forge::{badge, badge_width};
use crate::ui::project_folders::FILES_READ;
use crate::ui::request_wait;
use crate::ui::settings_parts::{BUTTON, Button, Look, PAD, Sheet, Tone, told, wrapped};

/// The room from which a command's button stands at the end of its title (`sm`).
const WIDE: f32 = 440.0;
const UNREAD: &str = "You can approve it once it was shown to its end.";

enum Act {
    Save(Command, bool),
    ReadAgain,
}

/// What holds for every command of the section.
struct Limits {
    /// Why the organization that manages the server lets none run.
    denied: Option<String>,
    may_approve: bool,
    /// Neither a list nor an approval is on its way.
    free: bool,
}

impl App {
    /// The section of `project` from `top`, when its `t3.json` declares commands. Returns where it
    /// ends.
    pub(crate) fn worktree_layout_section(
        &mut self,
        ui: &mut Ui,
        project: &Project,
        (left, width): (f32, f32),
        top: f32,
    ) -> f32 {
        let is_place = !self.is_scratch(project) && !self.is_chats(project);
        if !is_place || !self.access.may(FILES_READ) {
            return top;
        }
        self.follow_layout(&project.id);
        let Some(shown) = &self.worktree_layout.shown else {
            return top;
        };
        let failure = shown.failure.as_deref();
        let commands = shown.commands.as_deref();
        // Most projects declare none. A first read that failed says nothing of that.
        if commands.map_or(failure.is_none(), <[Command]>::is_empty) {
            return top;
        }
        let connected = self.connected();
        let limits = Limits {
            denied: layout::denied(&self.state.config),
            may_approve: self.access.may(APPROVE),
            free: connected
                && !(shown.wanted || shown.asked.is_some())
                && !self.worktree_layout.saving(&project.id),
        };
        let mut act = None;
        let mut sheet = Sheet::new(left, top, width);
        sheet.heading(ui, "Worktree layout", 0.0);
        let card = sheet.card(ui, |sheet, ui| {
            if let Some(commands) = commands {
                let about = limits.denied.as_deref().unwrap_or(
                    "This project's t3.json sets up worktree threads with its own commands. They \
                     run on this environment's machine with your permissions, and only as \
                     approved here: a command whose text changes needs approval again.",
                );
                sheet.say(ui, Tone::Quiet, about);
                for command in commands {
                    act = row(sheet, ui, &project.id, command, &limits).or(act.take());
                }
            }
            if !limits.may_approve {
                let words = "This connection cannot approve commands. Use a client that can use \
                             the terminal.";
                sheet.say(ui, Tone::Quiet, words);
            }
            if let Some(failure) = failure {
                let what = "Could not load the worktree layout commands.";
                sheet.say(ui, Tone::Warning, &format!("{what} {}", named(failure)));
                let again = Button::new("Retry", Look::Outline).enabled(limits.free);
                let at = Pos2::new(sheet.left + PAD + 22.0, sheet.y - 4.0);
                let id = Id::new(("worktree-layout-again", &project.id));
                if again.show(ui, at, id).clicked() {
                    act = Some(Act::ReadAgain);
                }
                sheet.y += BUTTON + 8.0;
            }
        });
        match act {
            Some(Act::Save(command, approves)) => {
                self.save_approval(&project.id, &command, approves);
            }
            Some(Act::ReadAgain) => {
                if let Some(shown) = &mut self.worktree_layout.shown {
                    shown.wanted = true;
                }
            }
            None => {}
        }
        self.settings_target_row(ui, LAYOUT_TARGET, card);
        card.bottom()
    }
}

/// A command, its state, its whole text, and the button that approves this text.
fn row(
    sheet: &mut Sheet,
    ui: &mut Ui,
    project: &str,
    command: &Command,
    limits: &Limits,
) -> Option<Act> {
    sheet.divide(ui);
    let (top, left) = (sheet.y, sheet.left + PAD);
    let width = sheet.width - 2.0 * PAD;
    let kind = command.kind.title();
    let (label, name) = if command.approved {
        ("Revoke", format!("Revoke approval of the {kind}"))
    } else {
        ("Approve", format!("Approve the {kind}"))
    };
    let look = if command.approved {
        Look::Plain
    } else {
        Look::Outline
    };
    let button = Button::new(label, look).named(&name);
    let button = command.can_change().then_some(button);
    let taken = button
        .as_ref()
        .map_or(0.0, |button| button.width(ui) + 12.0);
    let wide = sheet.width >= WIDE;
    let room = if wide { width - taken } else { width };

    let (word, color) = match (&limits.denied, command.approved) {
        (Some(_), _) => ("Off", theme::muted_foreground()),
        (None, true) => ("Approved", theme::EMERALD_300),
        (None, false) => ("Needs approval", theme::warning_foreground()),
    };
    let word_width = badge_width(ui, word);
    let line = Rect::from_min_size(
        Pos2::new(left, top + 10.0),
        Vec2::new(room - word_width - 8.0, 20.0),
    );
    let id = Id::new(("worktree-layout", project, &kind));
    let medium = font(14.0, Weight::Medium);
    let end = told(ui, line, id, &kind, medium, theme::foreground(), None);
    let at = Pos2::new(left + end + 8.0, top + 12.0);
    let place = Rect::from_min_size(at, Vec2::new(word_width, 16.0));
    badge(ui, place, word, color);
    let muted = theme::muted_foreground();
    let at = Pos2::new(left, top + 32.0);
    sheet.y = at.y + wrapped(ui, at, command.kind.about(), 12.0, muted, room) + 8.0;
    let at = Pos2::new(left, sheet.y);
    let text = command_text(ui, (project, &kind), at, width, &command.text);
    sheet.y += text.height + 12.0;
    // Another text may take its place, and "Revoke" takes that of "Approve".
    let place = ("worktree-command", project, &kind);
    let shown = (&command.text, command.approved);
    let ready = request_wait::takes_presses(ui.ctx(), place, shown);
    let unread = !command.approved && text.read != Some(true);
    let allowed = command.approved || limits.denied.is_none();
    let allowed = allowed && limits.may_approve && limits.free;
    let button = button?.enabled(allowed && !unread && ready);
    let at = if wide {
        Pos2::new(left + width - button.width(ui), top + 10.0)
    } else {
        // A button without a frame starts where the text does.
        let inset = if button.look == Look::Plain { 8.0 } else { 0.0 };
        let at = Pos2::new(left - inset, sheet.y - 4.0);
        sheet.y += BUTTON + 8.0;
        at
    };
    // Of its text: the keyboard never stays on "Approve" while another one takes its place.
    let id = id.with((&command.text, command.approved));
    let mut button = button.show(ui, at, id);
    if unread {
        button = button.on_hover_text(UNREAD);
    }
    let pressed = button.clicked();
    pressed.then(|| Act::Save(command.clone(), !command.approved))
}
