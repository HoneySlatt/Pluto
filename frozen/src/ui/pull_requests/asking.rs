//! What is asked in a dialog before it is done: a merge, now or by itself, the updates that rewrite
//! one branch or those of a stack, and the end of the branch. The answer is for what was read when
//! the question was put: what changed since is said, and the button waits.
//!
//! What is merged or written again through a stack is named, each pull request of it. The server is
//! sent those that were named and no other, with the commit that each was at.

use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{
    CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType,
};
use pluto_core::pull_requests::cache::{Cache, Known};
use pluto_core::pull_requests::rights::{Method, Update};
use pluto_core::pull_requests::stacks::{Layer, Scope, Stack, same_commit};
use pluto_core::pull_requests::writes::{Write, changed_by};
use pluto_core::pull_requests::{Detail, Reference, Standing};

use super::actions::short;
use super::stack;
use super::view::plural;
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
        /// The stack that it is in, or that it is in none, as the reader saw it or as the first
        /// answer since says. No later one takes its place: they agree to what they were told.
        stack: Option<Option<Arc<Stack>>>,
    },
    Rebase {
        sha: Option<String>,
        base: String,
    },
    /// The branches of a stack are written again, each on top of the one below it.
    Restack {
        stack: Arc<Stack>,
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
    /// Another one of the stack that nobody knows what the last change did to.
    doubt: Option<u64>,
}

impl Question {
    /// Whether it holds only as long as the commits and the target are those that it names.
    pub fn is_for_what_was_read(&self) -> bool {
        !matches!(self, Self::DeleteBranch)
    }

    /// The stack that it is about.
    fn stack(&self) -> Option<&Stack> {
        match self {
            Self::Merge { stack, .. } => stack.as_ref()?.as_deref(),
            Self::Restack { stack } => Some(stack),
            _ => None,
        }
    }

    /// Those of `stack` that it changes, when it is put on number `own`.
    fn part<'s>(&self, stack: &'s Stack, own: u64) -> Vec<&'s Layer> {
        match self {
            Self::Restack { .. } => stack.unmerged(),
            _ => stack.merged_with(own),
        }
    }

    /// What is sent; or why it cannot be written, in words.
    fn write(&self, detail: &Detail) -> Result<Write, String> {
        let scope = |stack: &Stack| -> Result<Scope, String> {
            let scope = stack.scope(&self.part(stack, detail.number));
            scope.map_err(|number| format!("The host did not say which commit #{number} is at."))
        };
        Ok(match self {
            Self::Merge {
                sha, method, auto, ..
            } => {
                let (method, sha, auto) = (method.clone(), sha.clone(), *auto);
                // Where a plain merge lands those below too, the server takes no list of them
                // (`mergeLandsStack`).
                match self.stack().filter(|_| detail.rights.stack_merges) {
                    Some(stack) => Write::MergeStack {
                        method,
                        sha,
                        auto,
                        scope: scope(stack)?,
                    },
                    None if auto => Write::Arm { method, sha },
                    None => Write::Merge { method, sha },
                }
            }
            Self::Rebase { sha, .. } => Write::Update {
                how: Update::Rebase,
                sha: sha.clone(),
            },
            Self::Restack { stack } => Write::RebaseStack {
                top: stack.top().unwrap_or(detail.number),
                scope: scope(stack)?,
            },
            Self::DeleteBranch => Write::DeleteBranch,
        })
    }

    /// Whether it names what a stack holds.
    fn needs_the_stack(&self, detail: &Detail) -> bool {
        match self {
            Self::Merge { .. } => detail.rights.stacks,
            Self::Restack { .. } => true,
            _ => false,
        }
    }

    /// Why what it says of the stack does not hold, or is not known to.
    fn unstacked(&self, case: &Case<'_>) -> Option<String> {
        let Case { known, detail, .. } = case;
        if !self.needs_the_stack(detail) {
            return None;
        }
        let read = &known.stack;
        if read.waiting() || !read.answered_since(case.since) {
            return Some("Checking stack membership…".into());
        }
        if read.failure().is_some() {
            return Some("Couldn't check stack membership. Close this and try again.".into());
        }
        let own = detail.number;
        let now = read.value().and_then(Option::as_deref);
        let same = match (self.stack(), now) {
            (None, None) => true,
            (Some(told), Some(now)) => {
                told.number == now.number
                    && told.base == now.base
                    && self.part(told, own) == self.part(now, own)
            }
            _ => false,
        };
        if !same {
            return Some("Its stack has changed since. Close this and look again.".into());
        }
        let layers = self.part(now?, own);
        let Self::Merge { sha, auto, .. } = self else {
            let open = |layer: &&Layer| matches!(layer.standing, Standing::Open | Standing::Draft);
            return (!layers.iter().all(open)).then(|| "Every layer must be open.".into());
        };
        if !layers.iter().all(|layer| layer.standing == Standing::Open) {
            return Some("Every layer being merged must be open and ready for review.".into());
        }
        let last = layers.last().and_then(|layer| layer.sha.as_deref());
        if last.is_some_and(|last| !same_commit(last, sha)) {
            return Some("New commits were pushed since. Load them before you merge.".into());
        }
        (*auto && detail.rights.stack_merges && !detail.rights.stack_arms)
            .then(|| "A stack is not merged by itself here. Merge it once it is ready.".into())
    }

    /// Why it cannot be done now, as far as is known.
    fn obstacle(&self, case: &Case<'_>) -> Option<String> {
        let detail = case.detail;
        let one = detail.terms().singular;
        if !case.connected {
            return Some("Not connected. Nothing can be sent.".into());
        }
        if case.waits {
            return Some(format!("Another change to this {one} is on its way."));
        }
        if let Some(number) = case.doubt {
            return Some(format!(
                "It is not known yet what became of the last change to #{number}. Open it first."
            ));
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
        if let Some(why) = self.unstacked(case) {
            return Some(why);
        }
        match self.write(detail) {
            Err(why) => Some(why),
            Ok(write) if !detail.may(&write) => Some(format!(
                "The {one} has changed since: this can no longer be done."
            )),
            Ok(_) => None,
        }
    }
}

/// What becomes of the branch once it is merged, or of the branches of a stack. The server tells it
/// of no forge. Forgejo's follows the repository's own default, which the server reads as it merges
/// (`ForgejoPullRequestProvider.ts`). It asks the others to delete nothing, but they may by
/// themselves: GitHub by the repository's settings, the others by what the merge request says too
/// (GitLab's "delete source branch", Bitbucket's `close_source_branch`).
fn branch_after(detail: &Detail, stacked: bool) -> String {
    // Forgejo has no stacks: its sentence never starts with these words.
    let head = match stacked {
        true => "The branch of each",
        false => &detail.head,
    };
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
    /// Whether the forge is still to be asked if it is merged with others. The page that is being
    /// read again asks it too: this is for one that was read just before the question.
    fn wants_the_stack(&self, cache: &Cache) -> bool {
        let known = cache.known(&self.reference);
        let detail = known.and_then(|known| known.detail.value());
        detail.is_some_and(|detail| self.question.needs_the_stack(detail))
            && known
                .is_some_and(|known| !known.refreshing() && !known.stack.answered_since(self.since))
    }

    /// Takes the first answer about the stack for what the question says.
    fn hear_of_the_stack(&mut self, known: &Known) {
        let read = &known.stack;
        let heard = read.answered_since(self.since) && read.failure().is_none();
        if let Question::Merge { stack, .. } = &mut self.question
            && stack.is_none()
            && heard
        {
            *stack = read.value().cloned();
        }
    }

    /// Draws the question; what was answered.
    fn show(&mut self, ui: &mut Ui, screen: Rect, case: &Case<'_>) -> Option<Said> {
        let detail = case.detail;
        let terms = detail.terms();
        let obstacle = self.question.obstacle(case);
        let head = &detail.head;
        let stack = self.question.stack();
        let part = stack.map_or(Vec::new(), |stack| self.question.part(stack, detail.number));
        let part: Vec<Layer> = part.into_iter().cloned().collect();
        let into = stack.map(|stack| stack.base.clone());
        let all = plural(part.len() as u64, terms.singular);
        let (title, about, label) = match &self.question {
            Question::Merge { auto, .. } if let Some(into) = &into => {
                let (number, forge) = (detail.number, terms.forge_name());
                let through = format!("Merge #{number} and its unmerged layers below into {into}");
                match auto {
                    true => (
                        format!("Auto-merge {all}?"),
                        format!(
                            "{through} once every one of them meets the requirements on {forge}. \
                             This may happen immediately."
                        ),
                        "Enable auto-merge".to_owned(),
                    ),
                    false => (
                        format!("Merge {all}?"),
                        match detail.rights.stack_merges {
                            true => format!(
                                "{through}. Their rules on {forge} are checked before they are \
                                 merged or queued, and the rest of the stack is rebased after."
                            ),
                            false => format!("{through}. A merge there takes them all."),
                        },
                        "Merge stack".to_owned(),
                    ),
                }
            }
            Question::Restack { stack } => (
                format!("Rebase {all}?"),
                format!(
                    "Rebase the remote branches from bottom to top onto {}. This rewrites branch \
                     history and may restart checks. If a layer fails, earlier updates remain.",
                    stack.base
                ),
                "Rebase stack".to_owned(),
            ),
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
            for layer in &part {
                stack::named(ui, layer);
            }
            if !part.is_empty() {
                ui.add_space(8.0);
            }
            let first = match question {
                Question::Merge {
                    sha,
                    base,
                    method,
                    auto,
                    ..
                } => {
                    let into = into.as_deref().unwrap_or(base);
                    merge(ui, detail, (sha, into), method, (*auto, !part.is_empty()))
                }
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

/// What a merge of the commit `sha` into `base` does, by itself (`auto`) or with those below it
/// (`stacked`), and the ways to make it when there are several; the one that is chosen.
fn merge(
    ui: &mut Ui,
    detail: &Detail,
    (sha, base): (&str, &str),
    method: &mut Method,
    (auto, stacked): (bool, bool),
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
    // Only those of this one were read.
    let checks = &detail.checks_sum.words;
    match stacked {
        true => fact(ui, "Checks", &format!("#{}: {checks}", detail.number)),
        false => fact(ui, "Checks", checks),
    }
    if auto && !stacked {
        fact(
            ui,
            "When",
            "By itself, as soon as its checks and its reviews let it.",
        );
    }
    fact(ui, "Branch", &branch_after(detail, stacked));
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
        asking.hear_of_the_stack(known);
        let writes = &self.prs.writes;
        let write = asking.question.write(detail).ok();
        let changed = write.map(|write| changed_by(&asking.reference, &write));
        let doubt = changed.into_iter().flatten().find(|of| writes.in_doubt(of));
        let case = Case {
            known,
            detail,
            since: asking.since,
            connected: self.connected(),
            waits: writes.busy(&asking.reference).is_some()
                || writes.unread(&asking.reference).is_some(),
            doubt: doubt.map(|of| of.number),
        };
        let said = asking.show(ui, screen, &case);
        let free = asking.question.obstacle(&case).is_none();
        let write = asking.question.write(detail).ok().filter(|_| free);
        match (said, write) {
            (Some(Said::Go), Some(write)) if !clicked_again(ui) => {
                if let Question::Merge { method, .. } = &asking.question {
                    self.prs.method = Some(method.clone());
                    crate::app::save_ui_state(self);
                }
                self.write_to_forge(&asking.reference, write);
            }
            (Some(Said::Close), _) => {}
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
