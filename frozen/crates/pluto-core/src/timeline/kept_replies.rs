//! The replies that stay in sight once their turn folds, beside its last one
//! (`shared/turnFoldReplies.ts`): what was said before a question that the user answered or before
//! a steer, the answer that a short sign-off followed, and what the agent sent during its turn.
//! Read from every entry, before the reader's choice hides any: a hidden call is still work between
//! two replies.
use std::collections::HashSet;

use super::notices::Phase;
use super::{Entry, Message, TurnGroup, turns};

/// One thing a turn did, as far as it decides which replies stay (`TurnFoldReplyEntry`).
enum Step<'a> {
    Reply(&'a Message),
    Steer,
    /// A question that the user answered.
    Answered,
    /// A request that waited for the user.
    Request,
    Thought,
    /// Anything else, with the name of its tool.
    Work(Option<&'a str>),
}

impl<'a> Step<'a> {
    /// `timelineEntryToTurnFoldReplyEntry`.
    fn of(entry: &'a Entry) -> Self {
        if let Some(message) = entry.reply() {
            return Self::Reply(message);
        }
        let Entry::Work(work) = entry else {
            return Self::Work(None);
        };
        if work.question.is_some() {
            return Self::Answered;
        }
        match work.item_type.as_deref() {
            Some("reasoning") => Self::Thought,
            Some(
                "user_input_request" | "approval_request" | "secret_request" | "link_request"
                | "feedback_request" | "handoff_request",
            ) => Self::Request,
            Some("dynamic_tool") => {
                let item = work.item.as_ref();
                Self::Work(item.and_then(|item| item.str("toolName")))
            }
            _ => Self::Work(None),
        }
    }

    /// Whether it called one of `tools`, under any provider's prefix.
    fn called(&self, tools: &[&str]) -> bool {
        let Self::Work(Some(name)) = self else {
            return false;
        };
        tools.iter().any(|tool| {
            let Some(at) = name.len().checked_sub(tool.len()) else {
                return false;
            };
            let prefix = name.get(..at);
            name.get(at..)
                .is_some_and(|end| end.eq_ignore_ascii_case(tool))
                && prefix.is_some_and(|prefix| {
                    prefix.is_empty()
                        || prefix.ends_with(['.', '_', ':', '/', '-'])
                        || prefix.ends_with(char::is_whitespace)
                })
        })
    }

    fn sent_mid_turn(&self) -> bool {
        matches!(self, Self::Reply(message) if message.notes.mid_turn)
    }
}

/// `QUESTION_TOOL_RE`.
const QUESTION_TOOLS: [&str; 2] = ["askuserquestion", "ask_question"];
/// `HOUSEKEEPING_TOOL_RE`: what an agent calls to wait or tidy up once it has answered.
const HOUSEKEEPING_TOOLS: [&str; 12] = [
    "watch_pull_request",
    "unwatch_pull_request",
    "link_pull_request",
    "link_pull_requests",
    "link_issue",
    "t3_background_wait",
    "taskstop",
    "manage_task",
    "t3_preview_close",
    "preview_close",
    "device_close",
    "t3_thread_organize",
];
const MAX_HOUSEKEEPING: usize = 4;
/// One real call may stand between a long answer and its sign-off, such as a note it edited.
const MAX_WORK: usize = 1;
/// The shortest reply that counts as an answer.
const ANSWER: usize = 180;
/// `TURN_FOLD_CLASSIFICATION_TEXT_MAX_CHARS`: from here on a reply is long, however long.
const LONG: usize = 400;

/// The replies of `entries` that no fold hides, by message id
/// (`deriveFoldRetainedAssistantEntryIds`).
pub(super) fn kept_replies(entries: &[Entry]) -> HashSet<String> {
    // What never folds, a card or a page, is still work in the response it stands in.
    let groups = turns(entries, |entry, runless, response| {
        let alone = response.filter(|_| entry.stands_alone());
        entry
            .fold_run_id(runless)
            .or_else(|| alone.map(str::to_owned))
    });
    let mut kept = HashSet::new();
    for group in groups.iter().filter(|group| !group.streaming()) {
        keep_of_turn(&steps(group), &mut kept);
    }
    kept
}

/// What `group` did, its steers in their places. An empty reply says nothing between two others.
fn steps<'a>(group: &TurnGroup<'a>) -> Vec<Step<'a>> {
    let mut steers = group.steers.iter().peekable();
    let mut steps = Vec::with_capacity(group.entries.len());
    for (index, entry) in group.entries.iter().enumerate() {
        if steers.next_if_eq(&&index).is_some() {
            steps.push(Step::Steer);
        }
        if !entry.reply().is_some_and(Message::is_blank) {
            steps.push(Step::of(entry));
        }
    }
    if steers.next().is_some() {
        steps.push(Step::Steer);
    }
    steps
}

/// `replyBefore`: the reply reached by walking back from `end` past the thoughts and what `skip`
/// accepts.
fn reply_before<'a>(
    steps: &[Step<'a>],
    end: usize,
    mut skip: impl FnMut(&Step) -> bool,
) -> Option<&'a Message> {
    let mut before = steps[..end].iter().rev();
    match before.find(|step| !matches!(step, Step::Thought) && !skip(step))? {
        Step::Reply(message) => Some(message),
        _ => None,
    }
}

/// `selectRetainedTurnFoldAssistantIds` over one turn.
fn keep_of_turn(steps: &[Step], kept: &mut HashSet<String>) {
    let mut keep = |message: &Message| kept.insert(message.id.clone());
    let spoken = |message: &&Message| message.notes.phase != Some(Phase::Commentary);
    for (index, step) in steps.iter().enumerate() {
        match step {
            Step::Reply(message) if message.notes.mid_turn => {
                keep(message);
            }
            Step::Answered => {
                let said = reply_before(steps, index, |step| {
                    step.sent_mid_turn() || step.called(&QUESTION_TOOLS)
                });
                if let Some(message) = said.filter(spoken) {
                    keep(message);
                }
            }
            Step::Steer => {
                let mut asked = false;
                let said = reply_before(steps, index, |step| {
                    let asks = matches!(step, Step::Request | Step::Answered)
                        || step.called(&QUESTION_TOOLS)
                        || step.called(&["request_secret"]);
                    asked |= asks;
                    asks || step.sent_mid_turn()
                });
                let answers = |message: &&Message| {
                    let text = message.text.trim();
                    asked || (length(text) >= 120 && !passing_remark(text))
                };
                if let Some(message) = said.filter(spoken).filter(answers) {
                    keep(message);
                }
            }
            _ => {}
        }
    }
    let last = steps.iter().enumerate().rev().find_map(|(at, step)| {
        let Step::Reply(message) = step else {
            return None;
        };
        (!message.notes.mid_turn).then_some((at, message.text.trim()))
    });
    if let Some((at, sign_off)) = last.filter(|(_, text)| is_thin(text))
        && let Some(answer) = answer_before(steps, at, length(sign_off))
    {
        keep(answer);
    }
}

/// The answer that the short reply at `end`, `sign_off` characters long, came after.
fn answer_before<'a>(steps: &[Step<'a>], end: usize, sign_off: usize) -> Option<&'a Message> {
    let (mut housekeeping, mut work) = (0, 0);
    let answer = reply_before(steps, end, |step| match step {
        Step::Reply(message) => message.notes.mid_turn || length(message.text.trim()) < ANSWER,
        _ if step.called(&HOUSEKEEPING_TOOLS) => {
            housekeeping += 1;
            housekeeping <= MAX_HOUSEKEEPING
        }
        Step::Work(_) => {
            work += 1;
            work <= MAX_WORK
        }
        _ => false,
    })?;
    // An agent that says what each reply is has said that this one is not its last word.
    if answer.notes.phase.is_some() {
        return None;
    }
    let text = answer.text.trim();
    let long = length(text);
    let answers = (work == 0 || long >= LONG) && long * 2 >= sign_off * 3 && !passing_remark(text);
    answers.then_some(answer)
}

/// A text's length as T3 counts it, in UTF-16 units, and no further than the rules look: an answer
/// may be megabytes long.
fn length(text: &str) -> usize {
    text.encode_utf16().take(LONG).count()
}

/// `RICH_STRUCTURE_RE`: a heading, a block of code or a table.
fn is_rich(text: &str) -> bool {
    text.lines().any(|line| {
        let hashes = line.chars().take_while(|&c| c == '#').count();
        let heading = (1..=6).contains(&hashes)
            && line[hashes..].starts_with(char::is_whitespace)
            && !line[hashes..].trim().is_empty();
        let line = line.trim_end();
        let table = line.len() > 2 && line.starts_with('|') && line.ends_with('|');
        heading || table || line.starts_with("```")
    })
}

/// How many items of a list the text has (`LIST_ITEM_RE`).
fn list_items(text: &str) -> usize {
    let is_item = |line: &&str| {
        let line = line.trim_start();
        let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let after = match digits {
            0 => line.strip_prefix(['-', '*', '+']),
            _ => line[digits..].strip_prefix('.'),
        };
        after.is_some_and(|rest| rest.starts_with(char::is_whitespace) && !rest.trim().is_empty())
    };
    text.lines().filter(is_item).count()
}

/// `isThinReply`: a short sign-off without a heading, code, a table or a real list.
fn is_thin(text: &str) -> bool {
    length(text) <= 260 && !is_rich(text) && list_items(text) < 2
}

/// `isShortInterimNarration`: a word on what comes next, not an answer.
fn passing_remark(text: &str) -> bool {
    length(text) < 320
        && !text.contains("\n\n")
        && !is_rich(text)
        && list_items(text) == 0
        && narrates(text)
}

/// `INTERIM_NARRATION_START_RE`'s verbs, after "I'll" or "I am going to".
#[rustfmt::skip]
const VERBS: [&str; 36] = [
    "check", "read", "look", "inspect", "run", "search", "edit", "update", "fix", "test", "verify",
    "start", "open", "create", "write", "build", "investigate", "fetch", "pull", "push", "commit",
    "wait", "watch", "review", "compare", "trace", "find", "grep", "scan", "query", "continue",
    "proceed", "try", "clean", "kill", "stop",
];
/// The same, after "I'm" or "I am still".
#[rustfmt::skip]
const DOING: [&str; 36] = [
    "checking", "reading", "looking", "inspecting", "running", "searching", "editing", "updating",
    "fixing", "testing", "verifying", "starting", "opening", "creating", "writing", "building",
    "investigating", "fetching", "pulling", "pushing", "committing", "waiting", "watching",
    "reviewing", "comparing", "tracing", "finding", "grepping", "scanning", "querying",
    "continuing", "proceeding", "trying", "cleaning", "killing", "stopping",
];

/// `looksLikeInterimNarration`: a note on its progress in the first person, such as "Let me check"
/// or "I'm running". English only.
fn narrates(text: &str) -> bool {
    let text = text.to_lowercase().replace('\u{2019}', "'");
    let text = after_one_of(&text, &["now "]);
    let first = |text: &str| -> String {
        let of_word = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
        text.chars().take_while(of_word).collect()
    };
    if let Some(rest) = text.strip_prefix("let me") {
        return first(rest).is_empty() && !opens_an_answer(rest);
    }
    let Some(said) = text.strip_prefix('i') else {
        return false;
    };
    let will = ["'ll ", " will ", " am ", "'m "].iter();
    let will = will
        .filter_map(|start| said.strip_prefix(start))
        .any(|rest| {
            let verb = first(after_one_of(rest, &["now ", "going to "]));
            VERBS.contains(&verb.as_str())
        });
    let does = [" am ", "'m "].iter();
    will || does
        .filter_map(|start| said.strip_prefix(start))
        .any(|rest| {
            let doing = first(after_one_of(rest, &["now ", "still ", "currently "]));
            DOING.contains(&doing.as_str())
        })
}

/// `text` without the first of `starts` it opens with.
fn after_one_of<'a>(text: &'a str, starts: &[&str]) -> &'a str {
    let mut without = starts.iter().filter_map(|start| text.strip_prefix(start));
    without.next().unwrap_or(text)
}

/// `ANSWER_OPENER_RE`, past "let me": "let me" also opens an answer or a sign-off, such as "Let me
/// be clear" or "Let me know".
fn opens_an_answer(rest: &str) -> bool {
    let rest = after_one_of(rest.trim_start(), &["just ", "briefly "]);
    let rest = after_one_of(rest, &["take a moment to ", "take a second to "]);
    let mut words = rest.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
    match words.next() {
        Some(
            "know" | "summarise" | "summarize" | "explain" | "clarify" | "recap" | "answer"
            | "restate" | "reiterate",
        ) => true,
        Some("be") => matches!(
            words.next(),
            Some("clear" | "honest" | "direct" | "upfront" | "explicit")
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
