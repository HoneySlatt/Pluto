//! The question asked before a message that needs a new worktree, when nobody approved the commands
//! that make it (`ensureWorktreeLayoutApproved`, `WorktreeLayoutApprovalDialogHost.tsx`).
//!
//! The message stays in its composer meanwhile. It leaves once the server has nothing left to have
//! approved, if its draft is still on screen as it was sent. Pluto approves nothing before the end
//! of every command was in sight, which T3 does not ask.

use eframe::egui::{Id, Pos2, Rect, Sense, Ui, Vec2};
use pluto_core::undrawn::named;
use pluto_core::worktree_layout::{self as layout, Command};
use serde_json::Value;

use super::text::command_text;
use super::{APPROVE, KEY};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::composer::SendIntent;
use crate::ui::project_folders::FILES_READ;
use crate::ui::settings_parts::{Go, Heading, Said, dialog, paint_text, wrapped};
use crate::ui::toasts::{Action, Kind, Toast};
use crate::ui::{request_wait, widgets};

pub(super) struct Review {
    project: String,
    /// The message that waits for it. None for a launch that the server had refused: its message is
    /// back in the composer, and is sent again by hand.
    held: Option<Held>,
    step: Step,
}

enum Step {
    /// The commands are being read, by the request of this key.
    Reads(String),
    Asks(Question),
    /// The texts shown were approved, by the request of this key.
    Approves(String, Question),
}

struct Question {
    /// Tells it from the one before: a press begun on that one answers nothing here.
    number: u64,
    /// What nobody approved, a command of an unknown kind included, which no approval names.
    shown: Vec<Command>,
    /// Each was shown to its end. None before any was drawn.
    read: Option<bool>,
    /// Some was not at once: the question says that it waits for it, for as long as it is open.
    long: bool,
    /// They replace others that had just been approved.
    changed: bool,
    failure: Option<String>,
}

/// A message on its way: what its composer held when it was sent.
#[derive(PartialEq)]
struct Held {
    composer: String,
    text: String,
    attached: Vec<String>,
    contexts: Vec<Value>,
    intent: Option<SendIntent>,
}

impl App {
    fn held(&self) -> Held {
        let images = self.composer_images.iter().map(|image| &image.id);
        let files = self.composer_files.iter().map(|file| &file.id);
        Held {
            composer: self.composer_key(true),
            text: self.composer.clone(),
            attached: images.chain(files).cloned().collect(),
            contexts: self.composer_contexts.clone(),
            intent: self.send_intent,
        }
    }

    /// Whether the message of the draft, which needs a new worktree of `project`, has to wait: the
    /// commands that make it are read first, and approved if nobody has. It is sent again from
    /// here once they are.
    pub(crate) fn waits_for_layout(&mut self, project: &str) -> bool {
        // What cannot be read, or approved by anyone, the server refuses by itself, and says why.
        if std::mem::take(&mut self.worktree_layout.cleared)
            || self.worktree_layout.unsupported
            || !self.access.may(FILES_READ)
            || layout::denied(&self.state.config).is_some()
        {
            return false;
        }
        let held = Some(self.held());
        let review = self.worktree_layout.review.as_ref();
        if review.is_some_and(|review| review.project == project && review.held == held) {
            return true;
        }
        self.review_layout(project, held);
        true
    }

    /// What the message sent from the draft on screen waits for before it leaves.
    pub(crate) fn waited_layout(&self) -> Option<&'static str> {
        let review = self.worktree_layout.review.as_ref()?;
        let held = review.held.as_ref()?;
        let here = held.composer == self.composer_key(true);
        (here && matches!(review.step, Step::Reads(_)))
            .then_some("Checking the project's worktree commands\u{2026}")
    }

    fn review_layout(&mut self, project: &str, held: Option<Held>) {
        let key = self.worktree_layout.next_key("review");
        self.worktree_layout.review = Some(Review {
            project: project.to_owned(),
            held,
            step: Step::Reads(key.clone()),
        });
        self.read_layout(key, project);
    }

    /// Reads the commands of `project` to have them approved, for the launch of its thread that the
    /// server refused.
    pub(crate) fn review_refused_layout(&mut self, project: &str) {
        self.review_layout(project, None);
    }

    /// Says that the server refused a launch for want of an approval, and offers to give it.
    pub(crate) fn offer_layout_review(&mut self, project: &str, failure: &str, given_back: bool) {
        let mut words = named(failure);
        if given_back {
            words.push_str(" Your text is back in the composer.");
        }
        let title = "This project's worktree commands need your approval";
        let mut toast = Toast::new(Kind::Warning, title).description(words);
        toast.timeout = None;
        toast.action = Some((
            "Review commands".into(),
            Action::ReviewLayout(project.to_owned()),
        ));
        self.toasts.add(toast);
    }

    /// The answer to one of the requests of the review. False for the others.
    pub(super) fn review_result(
        &mut self,
        key: &str,
        answer: &Result<Vec<Command>, String>,
    ) -> bool {
        debug_assert!(key.starts_with(KEY));
        let Some(review) = self.worktree_layout.review.take_if(|review| {
            matches!(&review.step, Step::Reads(asked) | Step::Approves(asked, _) if asked == key)
        }) else {
            return false;
        };
        let Review {
            project,
            held,
            step,
        } = review;
        let approved = match (step, answer) {
            (Step::Approves(_, question), Err(failure)) => {
                let failure = Some(failure.clone());
                self.ask(
                    project,
                    held,
                    Question {
                        failure,
                        ..question
                    },
                );
                return true;
            }
            (step, _) => matches!(step, Step::Approves(..)),
        };
        let commands = match (answer, &held) {
            (Ok(commands), _) => commands.as_slice(),
            // The server says itself what it needs when it gets the message.
            (Err(_), Some(_)) => &[],
            (Err(failure), None) => {
                let title = "Could not load the worktree layout commands";
                self.toasts
                    .add(Toast::new(Kind::Error, title).description(failure.as_str()));
                return true;
            }
        };
        if !commands.iter().any(Command::waits) {
            self.layout_approved(&project, held);
        } else if self.access.may(APPROVE) {
            self.worktree_layout.serial += 1;
            let shown = commands.iter().filter(|command| !command.approved);
            let question = Question {
                number: self.worktree_layout.serial,
                shown: shown.cloned().collect(),
                read: None,
                long: false,
                changed: approved,
                failure: None,
            };
            self.ask(project, held, question);
        } else {
            self.notify(
                Kind::Warning,
                "This project sets up worktrees with its own command, which nobody has approved \
                 as it is written now. This connection cannot approve it: approve it from a \
                 client that can use the terminal.",
            );
        }
        true
    }

    fn ask(&mut self, project: String, held: Option<Held>, question: Question) {
        self.worktree_layout.review = Some(Review {
            project,
            held,
            step: Step::Asks(question),
        });
    }

    /// Nothing is left to approve: the message that waited goes on.
    fn layout_approved(&mut self, project: &str, held: Option<Held>) {
        let Some(held) = held else {
            let words = "This project's worktree commands are approved. Send the message again.";
            return self.notify(Kind::Success, words);
        };
        let there = self.page.is_none()
            && self.settings_page.is_none()
            && self.draft_project().is_some_and(|open| open.id == project)
            && self.composer_key(true) == held.composer;
        self.send_intent = held.intent;
        if !there {
            let words = "The new thread was not started: you left its draft before the worktree \
                         commands of its project were checked. The message is still in it.";
            self.notify(Kind::Warning, words);
        } else if self.held() != held {
            let words = "Draft changed while preparing this message. Review it and send again.";
            self.notify(Kind::Warning, words);
        } else {
            self.worktree_layout.cleared = true;
            self.send_message(true, "auto");
            // It may have stopped for another reason, before it came to ask.
            self.worktree_layout.cleared = false;
        }
        self.send_intent = None;
    }

    pub(super) fn review_connection_lost(&mut self) {
        let Some(review) = self.worktree_layout.review.take() else {
            return;
        };
        match review.step {
            Step::Reads(_) => {
                let words = "The connection was lost before the worktree commands of the project \
                             were read. The message was not sent.";
                self.notify(Kind::Warning, words);
            }
            Step::Asks(question) => self.ask(review.project, review.held, question),
            Step::Approves(_, question) => {
                let failure = "The connection was lost before the server answered.";
                let failure = Some(failure.to_owned());
                let question = Question {
                    failure,
                    ..question
                };
                self.ask(review.project, review.held, question);
            }
        }
    }

    /// Whether the question is on screen: the rest of the window takes no key.
    pub(crate) fn layout_dialog_open(&self) -> bool {
        let review = self.worktree_layout.review.as_ref();
        review.is_some_and(|review| !matches!(review.step, Step::Reads(_)))
    }

    pub(crate) fn layout_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(review) = &self.worktree_layout.review else {
            return;
        };
        let (question, approving) = match &review.step {
            Step::Reads(_) => return,
            Step::Asks(question) => (question, false),
            Step::Approves(_, question) => (question, true),
        };
        let Some(project) = self.state.project(&review.project) else {
            // Removed meanwhile, with its threads to come.
            self.worktree_layout.review = None;
            return;
        };
        let ready = request_wait::takes_presses(ui.ctx(), "worktree-commands", question.number);
        let title = named(&project.title);
        let mut about = format!(
            "{title} sets up worktree threads with its own commands from t3.json. They run on \
             this environment's machine with your permissions, outside any agent sandbox. You \
             are asked again whenever their text changes."
        );
        if question.long {
            about.push_str(" You can approve once each command was shown to its end.");
        }
        let heading = Heading {
            title: "Let this project run its worktree commands?",
            about: &about,
            closes: true,
        };
        let go = Go {
            label: match (approving, &review.held) {
                (true, _) => "Approving\u{2026}",
                (false, Some(_)) => "Approve and continue",
                (false, None) => "Approve",
            },
            enabled: ready && !approving && self.connected() && question.read == Some(true),
            danger: false,
        };
        let mut read = None;
        let said = ui.push_id(("worktree-commands", question.number), |ui| {
            dialog(ui, screen, 512.0, &heading, &go, |ui| {
                let scrolls;
                (scrolls, read) = question.draw(ui);
                scrolls
            })
        });
        let long = question.long || read == Some(false);
        if read.is_some_and(|_| (question.read, question.long) != (read, long))
            && let Some(Review {
                step: Step::Asks(question) | Step::Approves(_, question),
                ..
            }) = &mut self.worktree_layout.review
        {
            (question.read, question.long) = (read, long);
            // The button and the words above were drawn before.
            ui.ctx().request_repaint();
        }
        match said.inner {
            Some(Said::Close) => self.worktree_layout.review = None,
            Some(Said::Go) => self.approve_shown(),
            None => {}
        }
    }

    /// Approves the texts on screen, and none other.
    fn approve_shown(&mut self) {
        let Some(review) = self.worktree_layout.review.take() else {
            return;
        };
        let Step::Asks(question) = review.step else {
            self.worktree_layout.review = Some(review);
            return;
        };
        let key = self.worktree_layout.next_key("approve");
        let payload = layout::approve(&review.project, &question.shown);
        let question = Question {
            failure: None,
            ..question
        };
        self.worktree_layout.review = Some(Review {
            step: Step::Approves(key.clone(), question),
            ..review
        });
        self.send_request(key, "workspace.approveLayoutCommands", payload);
    }
}

impl Question {
    /// Returns the first box that the keyboard scrolls, and whether the end of every command was in
    /// sight, once that is known.
    fn draw(&self, ui: &mut Ui) -> (Option<Id>, Option<bool>) {
        let (mut scrolls, mut read) = (None, Some(true));
        let origin = ui.max_rect().min;
        let width = ui.available_width();
        let muted = theme::muted_foreground();
        let mut y = origin.y + 16.0;
        let note = |ui: &Ui, y: &mut f32, words: &str, color| {
            *y += wrapped(ui, Pos2::new(origin.x, *y), words, 12.0, color, width) + 12.0;
        };
        if self.changed {
            let words = "The commands changed since you approved them. Read them again.";
            note(ui, &mut y, words, theme::warning_foreground());
        }
        if let Some(failure) = &self.failure {
            let words = format!("Could not approve the command. {}", named(failure));
            note(ui, &mut y, &words, theme::error_foreground());
        }
        for (i, command) in self.shown.iter().enumerate() {
            let title = command.kind.title();
            let (medium, color) = (font(14.0, Weight::Medium), theme::foreground());
            let laid = widgets::galley(ui, &title, medium, color, 20.0, width);
            let at = Pos2::new(origin.x, y);
            y += paint_text(ui, at, laid, &title).rect.height() + 2.0;
            let about = command.kind.about();
            y += wrapped(ui, Pos2::new(origin.x, y), about, 12.0, muted, width) + 8.0;
            let text = command_text(ui, i, Pos2::new(origin.x, y), width, &command.text);
            y += text.height;
            scrolls = scrolls.or(text.scrolls);
            read = read.zip(text.read).map(|(others, this)| others && this);
            if i + 1 < self.shown.len() {
                y += 16.0;
            }
        }
        let content = Rect::from_min_size(origin, Vec2::new(width, y - origin.y));
        ui.allocate_rect(content, Sense::hover());
        (scrolls, read)
    }
}
