//! What is asked in a dialog before it is done: a merge, now or by itself, the update that rewrites
//! the branch, and the end of the branch. The answer is for what was read when the question was put:
//! what changed since is said, and the button waits.

use std::time::Instant;

use eframe::egui::{
    CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType,
};
use pluto_core::pull_requests::cache::{Cache, Known};
use pluto_core::pull_requests::rights::{Method, Update};
use pluto_core::pull_requests::writes::Write;
use pluto_core::pull_requests::{Detail, Reference};

use super::actions::short;
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::forge::{AMBER, Line, Notice, clicked_again, give_back, held};
use crate::ui::settings_parts::{Go, Heading, Said, dialog, show_focus, wrapped};

const WIDTH: f32 = 448.0;
/// The room of a name before what it names.
const NAMES: f32 = 72.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Question {
    Merge {
        /// The commit that was read, and the branch it was to go into.
        sha: String,
        base: String,
        method: Method,
        auto: bool,
    },
    Rebase {
        sha: Option<String>,
        base: String,
    },
    DeleteBranch,
}

/// A question that is put to the reader, about one pull request.
pub(super) struct Asking {
    pub reference: Reference,
    pub question: Question,
    pub since: Instant,
    /// What had the keyboard, and gets it back.
    pub back: Option<Id>,
}

/// What stands around a question.
struct Case<'a> {
    known: &'a Known,
    detail: &'a Detail,
    since: Instant,
    connected: bool,
    /// Another change is on its way, or was not read yet.
    waits: bool,
}

impl Question {
    /// Whether it holds only as long as the commits and the target are those that it names.
    pub fn is_for_what_was_read(&self) -> bool {
        !matches!(self, Self::DeleteBranch)
    }

    fn write(&self) -> Write {
        match self {
            Self::Merge {
                sha, method, auto, ..
            } => {
                let (method, sha) = (method.clone(), sha.clone());
                match auto {
                    true => Write::Arm { method, sha },
                    false => Write::Merge { method, sha },
                }
            }
            Self::Rebase { sha, .. } => Write::Update {
                how: Update::Rebase,
                sha: sha.clone(),
            },
            Self::DeleteBranch => Write::DeleteBranch,
        }
    }

    /// Why it cannot be done now, as far as is known.
    fn obstacle(&self, case: &Case<'_>) -> Option<String> {
        let Case { known, detail, .. } = case;
        let one = detail.terms().singular;
        if !case.connected {
            return Some("Not connected. Nothing can be sent.".into());
        }
        if case.waits {
            return Some(format!("Another change to this {one} is on its way."));
        }
        match self {
            Self::Merge { sha, .. } if detail.sha.as_ref() != Some(sha) => {
                return Some("New commits were pushed since. Load them before you merge.".into());
            }
            Self::Rebase { sha, .. } if detail.sha != *sha => {
                return Some("New commits were pushed since. Close this and look again.".into());
            }
            Self::Merge { base, .. } | Self::Rebase { base, .. } if detail.base != *base => {
                return Some(format!(
                    "The {one} goes into {} now, no longer into {base}. Close this and look again.",
                    detail.base
                ));
            }
            _ => {}
        }
        if !detail.may(&self.write()) {
            return Some(format!(
                "The {one} has changed since: this can no longer be done."
            ));
        }
        if !matches!(self, Self::Merge { .. }) || !detail.rights.stacks {
            return None;
        }
        let stack = &known.stack;
        match stack.value() {
            _ if stack.waiting() || !stack.answered_since(case.since) => {
                Some("Checking stack membership…".into())
            }
            _ if stack.failure().is_some() => Some("Couldn't check stack membership.".into()),
            Some(None) => None,
            Some(Some(stack)) => Some(format!(
                "It is in a stack of {}, which are merged together. Merge it on {}.",
                stack.count,
                detail.terms().forge_name()
            )),
            None => Some("Checking stack membership…".into()),
        }
    }
}

/// What becomes of the branch once it is merged. The server tells it of no forge. Forgejo's follows
/// the repository's own default, which the server reads as it merges
/// (`ForgejoPullRequestProvider.ts`). It asks the others to delete nothing, but they may by
/// themselves: GitHub by the repository's settings, the others by what the merge request says too
/// (GitLab's "delete source branch", Bitbucket's `close_source_branch`).
fn branch_after(detail: &Detail) -> String {
    let head = &detail.head;
    match detail.provider.as_str() {
        "forgejo" => format!(
            "If this repository deletes merged branches by default, {head} is deleted with the \
             merge, without another question."
        ),
        "github" => {
            format!("{head} is kept, unless the repository itself deletes merged branches.")
        }
        _ => format!(
            "{head} is deleted with the merge if this {} or its repository is set to do it, which \
             the server does not tell. It is kept otherwise.",
            detail.terms().singular
        ),
    }
}

/// A name and what it names, wrapped.
fn fact(ui: &mut Ui, name: &str, value: &str) {
    let at = ui.cursor().min;
    let width = ui.available_width();
    wrapped(ui, at, name, 12.0, theme::muted_foreground(), NAMES);
    let left = at + Vec2::new(NAMES, 0.0);
    let height = wrapped(ui, left, value, 12.0, theme::foreground(), width - NAMES);
    ui.allocate_exact_size(Vec2::new(width, height + 6.0), Sense::hover());
}

/// One of the methods, chosen or not; whether it was pressed.
fn choice(ui: &mut Ui, id: Id, method: &Method, on: bool) -> bool {
    const HEIGHT: f32 = 44.0;
    let size = Vec2::new(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    let kind = WidgetType::RadioButton;
    response.widget_info(|| WidgetInfo::selected(kind, true, on, method.label()));
    let round = CornerRadius::same(8);
    if response.hovered() {
        let fill = theme::alpha(theme::accent(), 0.5);
        ui.painter().rect_filled(rect, round, fill);
    }
    let edge = match on {
        true => theme::primary(),
        false => theme::input(),
    };
    ui.painter()
        .rect_stroke(rect, round, Stroke::new(1.0, edge), StrokeKind::Inside);
    show_focus(ui, &response, rect, 8);
    let dot = Pos2::new(rect.left() + 18.0, rect.center().y);
    ui.painter().circle_stroke(dot, 7.0, Stroke::new(1.5, edge));
    if on {
        ui.painter().circle_filled(dot, 3.5, theme::primary());
    }
    let left = rect.left() + 36.0;
    let half = |top: f32| {
        let min = Pos2::new(left, rect.top() + top);
        Line::new(Rect::from_min_max(
            min,
            Pos2::new(rect.right() - 10.0, min.y + 18.0),
        ))
    };
    let medium = font(13.0, Weight::Medium);
    half(4.0).text(ui, method.label(), medium, theme::foreground(), 0.0);
    let small = font(12.0, Weight::Regular);
    half(22.0).text(ui, method.about(), small, theme::muted_foreground(), 0.0);
    ui.add_space(6.0);
    response.clicked() && !held(ui)
}

impl Asking {
    /// Whether the forge is still to be asked if it is merged with others.
    fn wants_the_stack(&self, cache: &Cache) -> bool {
        let known = cache.known(&self.reference);
        let detail = known.and_then(|known| known.detail.value());
        matches!(self.question, Question::Merge { .. })
            && detail.is_some_and(|detail| detail.rights.stacks)
            && known.is_some_and(|known| !known.stack.answered_since(self.since))
    }

    /// Draws the question; what was answered.
    fn show(&mut self, ui: &mut Ui, screen: Rect, case: &Case<'_>) -> Option<Said> {
        let detail = case.detail;
        let terms = detail.terms();
        let obstacle = self.question.obstacle(case);
        let head = &detail.head;
        let (title, about, label) = match &self.question {
            Question::Merge { method, auto, .. } => (
                match auto {
                    true => "Enable auto-merge?".to_owned(),
                    false => format!("Merge this {}?", terms.singular),
                },
                format!("{} #{}", detail.title, detail.number),
                match auto {
                    true => "Enable auto-merge",
                    false => method.label(),
                }
                .to_owned(),
            ),
            Question::Rebase { base, .. } => (
                "Update with rebase?".to_owned(),
                format!(
                    "The commits of {head} are written again on top of {base}, and the branch is \
                     replaced. Whoever has it checked out has to fetch it again."
                ),
                "Update with rebase".to_owned(),
            ),
            Question::DeleteBranch => {
                let place = detail
                    .head_repository
                    .as_ref()
                    .unwrap_or(&detail.repository);
                (
                    format!("Delete branch {head}?"),
                    format!(
                        "This deletes {head} from {place}. Local branches and worktrees are not \
                         changed."
                    ),
                    "Delete branch".to_owned(),
                )
            }
        };
        let heading = Heading {
            title: &title,
            about: &about,
            closes: true,
        };
        let go = Go {
            label: &label,
            enabled: obstacle.is_none(),
            danger: self.question == Question::DeleteBranch,
        };
        let question = &mut self.question;
        dialog(ui, screen, WIDTH, &heading, &go, |ui| {
            ui.add_space(12.0);
            let first = match question {
                Question::Merge {
                    sha,
                    base,
                    method,
                    auto,
                } => merge(ui, detail, (sha, base), method, *auto),
                _ => None,
            };
            if let Some(obstacle) = &obstacle {
                ui.add_space(6.0);
                let notice = Notice {
                    icon: "info",
                    color: AMBER,
                    text: obstacle,
                    button: None,
                };
                let (id, width) = (ui.id().with("obstacle"), ui.available_width());
                notice.show(ui, id, width);
            }
            first
        })
    }
}

/// What a merge of the commit `sha` into `base` does, and the ways to make it when there are
/// several; the first of them.
fn merge(
    ui: &mut Ui,
    detail: &Detail,
    (sha, base): (&str, &str),
    method: &mut Method,
    auto: bool,
) -> Option<Id> {
    let methods = &detail.rights.methods;
    let id = ui.id().with("method");
    if methods.len() > 1 {
        for (index, one) in methods.iter().enumerate() {
            if choice(ui, id.with(index), one, one == method) {
                *method = one.clone();
            }
        }
        ui.add_space(6.0);
    } else {
        fact(
            ui,
            "Method",
            &format!("{}. {}.", method.label(), method.about()),
        );
    }
    let from = match &detail.head_repository {
        Some(place) => format!("{}, the last of {} ({place})", short(sha), detail.head),
        None => format!("{}, the last of {}", short(sha), detail.head),
    };
    fact(ui, "Commit", &from);
    fact(ui, "Into", &format!("{base} of {}", detail.repository));
    fact(ui, "Checks", &detail.checks_sum.words);
    if auto {
        fact(
            ui,
            "When",
            "By itself, as soon as its checks and its reviews let it.",
        );
    }
    fact(ui, "Branch", &branch_after(detail));
    // The one that is chosen, so that the arrows start from it.
    let chosen = methods.iter().position(|one| one == method);
    chosen
        .filter(|_| methods.len() > 1)
        .map(|index| id.with(index))
}

impl App {
    /// The question about the pull request that shows. It goes with its page.
    pub(crate) fn pull_request_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(mut asking) = self.prs.asking.take() else {
            return;
        };
        let shown = self.pull_request_in_view();
        let shown = shown.is_some_and(|(opened, _)| opened.reference == asking.reference);
        if shown && self.connected() && asking.wants_the_stack(&self.prs.cache) {
            let request = self.prs.cache.ask_stack(&asking.reference, Instant::now());
            self.ask_of_pull_requests(request);
        }
        let known = self.prs.cache.known(&asking.reference);
        let detail = known.and_then(|known| known.detail.value());
        let (Some(known), Some(detail), true) = (known, detail, shown) else {
            return;
        };
        let writes = &self.prs.writes;
        let case = Case {
            known,
            detail,
            since: asking.since,
            connected: self.connected(),
            waits: writes.busy(&asking.reference).is_some()
                || writes.unread(&asking.reference).is_some(),
        };
        let said = asking.show(ui, screen, &case);
        let free = asking.question.obstacle(&case).is_none();
        match said {
            Some(Said::Go) if free && !clicked_again(ui) => {
                let write = asking.question.write();
                if let Question::Merge { method, .. } = &asking.question {
                    self.prs.method = Some(method.clone());
                    crate::app::save_ui_state(self);
                }
                self.write_to_forge(&asking.reference, write);
            }
            Some(Said::Close) => {}
            _ => {
                self.prs.asking = Some(asking);
                return;
            }
        }
        if let Some(back) = asking.back {
            give_back(ui, back);
        }
    }
}
