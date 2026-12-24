//! What was picked and typed for the agents' questions, kept by thread and
//! request until the request ends (`usePendingUserInputAnswers` in
//! `questionAttachments.ts`). The composer always holds the prompt: an answer
//! only borrows its field while it is drawn, so that neither is taken for the
//! other. Unlike upstream, the answers are saved with the drafts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::App;
use crate::model::Detail;
use crate::requests::{self, DraftAnswer, PendingUserInput, Question};
use crate::ui::cite::CommentEditor;
use crate::ui::composer::Mode;
use crate::ui::composer_notices::server_behind;
use crate::ui::drafts::ComposerDraft;
use crate::ui::toasts::{Kind, Toast};

/// The first release sure to take a multi-select with nothing checked: 0.1.12
/// brought it, and one of its nightlies may come before that.
const TAKES_EMPTY_CHOICE: &str = "0.1.13";

/// A request's answers so far.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Answers {
    /// The question shown last.
    index: usize,
    /// By question, where they differ from the text it starts from.
    drafts: BTreeMap<String, DraftAnswer>,
    /// Texts an option took the place of, with their question, in order.
    set_aside: Vec<(String, String)>,
    /// They left for the server, which has not refused them.
    #[serde(skip)]
    sent: bool,
}

impl Answers {
    fn is_empty(&self) -> bool {
        self.index == 0 && self.drafts.is_empty() && self.set_aside.is_empty()
    }
}

#[derive(Default)]
pub(crate) struct Questions {
    /// The request shown: its thread (`App::draft_scope`) and its id.
    shown: Option<(String, String)>,
    /// By thread, then request.
    answers: BTreeMap<String, BTreeMap<String, Answers>>,
    /// Bumped by every change to save.
    pub(crate) revision: u64,
}

impl Questions {
    /// What the last run saved; an entry that cannot be read is left out.
    pub(crate) fn read(saved: &Value) -> Self {
        let mut questions = Self::default();
        for (thread, requests) in saved.as_object().into_iter().flatten() {
            for (request, entry) in requests.as_object().into_iter().flatten() {
                if let Ok(answers) = Answers::deserialize(entry) {
                    let kept = questions.answers.entry(thread.clone()).or_default();
                    kept.insert(request.clone(), answers);
                }
            }
        }
        questions
    }

    pub(crate) fn saved(&self) -> Value {
        let mut saved = serde_json::Map::new();
        for (thread, requests) in &self.answers {
            let kept: serde_json::Map<String, Value> = requests
                .iter()
                .filter(|(_, answers)| !answers.is_empty())
                .map(|(request, answers)| (request.clone(), serde_json::json!(answers)))
                .collect();
            if !kept.is_empty() {
                saved.insert(thread.clone(), Value::Object(kept));
            }
        }
        Value::Object(saved)
    }

    fn current(&self) -> Option<&Answers> {
        let (thread, request) = self.shown.as_ref()?;
        self.answers.get(thread)?.get(request)
    }

    /// The shown request's answers, to change.
    fn change(&mut self) -> &mut Answers {
        self.revision += 1;
        let (thread, request) = self.shown.clone().unwrap_or_default();
        let requests = self.answers.entry(thread).or_default();
        requests.entry(request).or_default()
    }

    /// The answers to `request` did not arrive: they are the user's again.
    pub(crate) fn not_sent(&mut self, request: &str) {
        for requests in self.answers.values_mut() {
            if let Some(answers) = requests.get_mut(request) {
                answers.sent = false;
            }
        }
    }

    /// No question is shown: the next one opens where it was left.
    pub(crate) fn hide(&mut self) {
        self.shown = None;
    }
}

/// The prompt, out of the field while an answer is drawn there.
pub(crate) struct Waiting {
    prompt: ComposerDraft,
    /// A citation's comment being written belongs to the prompt.
    comment: Option<CommentEditor>,
}

/// The draft a question opens with.
fn untouched(question: &Question) -> DraftAnswer {
    requests::seed_drafts(std::slice::from_ref(question))
        .remove(&question.id)
        .unwrap_or_default()
}

impl App {
    /// `input` as this server takes its answers. T3's servers take a
    /// multi-select with nothing checked since 0.1.12; an older one refuses it
    /// or gives the agent an empty text, and one that does not say its version
    /// may be either.
    pub(crate) fn for_this_server(&self, input: &PendingUserInput) -> PendingUserInput {
        let version = &self.state.config["environment"]["serverVersion"];
        let takes_empty_choice = version
            .as_str()
            .is_some_and(|v| !v.trim().is_empty() && !server_behind(v, TAKES_EMPTY_CHOICE));
        let mut input = input.clone();
        for question in &mut input.questions {
            question.takes_empty_choice = takes_empty_choice;
        }
        input
    }

    /// Whether a question of the open thread has the composer's field.
    pub(crate) fn question_shown(&self) -> bool {
        let shown = self.drafts.questions.shown.as_ref();
        shown.is_some_and(|(thread, _)| {
            let open = self.selected.as_deref();
            open.is_some_and(|open| *thread == self.draft_scope(open))
        })
    }

    /// Shows `input`'s questions, where they were left.
    pub(crate) fn open_question(&mut self, input: &PendingUserInput, thread_id: &str) {
        let request = (self.draft_scope(thread_id), input.request_id.clone());
        let questions = &mut self.drafts.questions;
        if questions.shown.as_ref() != Some(&request) {
            questions.shown = Some(request);
            self.question_index = questions.current().map_or(0, |answers| answers.index);
            self.question_collapsed = None;
            // A pick made in another request does not go with this one.
            self.question_advance = None;
        }
        let last = input.questions.len().saturating_sub(1);
        self.question_index = self.question_index.min(last);
    }

    /// The question `mode` shows, if any.
    pub(crate) fn active_question<'a>(&self, mode: &'a Mode) -> Option<&'a Question> {
        match mode {
            Mode::Question(input) => input.questions.get(self.question_index),
            _ => None,
        }
    }

    /// What was picked and typed for the shown request's `question`, or the
    /// text it starts from.
    pub(crate) fn question_draft(&self, question: &Question) -> DraftAnswer {
        let answers = self.drafts.questions.current();
        answers
            .and_then(|answers| answers.drafts.get(&question.id))
            .cloned()
            .unwrap_or_else(|| untouched(question))
    }

    fn keep_question_draft(&mut self, question: &Question, draft: DraftAnswer) {
        let drafts = &mut self.drafts.questions.change().drafts;
        if draft == untouched(question) {
            drafts.remove(&question.id);
        } else {
            drafts.insert(question.id.clone(), draft);
        }
    }

    fn answers_to(&self, questions: &[Question]) -> Option<serde_json::Map<String, Value>> {
        let drafts = questions
            .iter()
            .map(|question| (question.id.clone(), self.question_draft(question)))
            .collect();
        requests::build_answers(questions, &drafts)
    }

    /// Whether the active question may be left: answered, or optional.
    pub(crate) fn question_can_advance(&self, input: &PendingUserInput) -> bool {
        let question = input.questions.get(self.question_index);
        question.is_some_and(|question| self.answers_to(std::slice::from_ref(question)).is_some())
    }

    /// Picks or unpicks an option. Text typed for the question gives way, and
    /// waits for the request's end to return to the composer.
    pub(crate) fn pick_answer(&mut self, question: &Question, value: &str) {
        let mut draft = self.question_draft(question);
        let typed = std::mem::take(&mut draft.custom);
        if !typed.trim().is_empty() && question.initial_answer.as_ref() != Some(&typed) {
            let typed = (question.id.clone(), typed.trim().to_owned());
            self.drafts.questions.change().set_aside.push(typed);
            self.toasts.add(
                Toast::new(Kind::Info, "Your typed text was set aside")
                    .description("It will be back in the composer once the question is answered."),
            );
        }
        requests::toggle_option(question, &mut draft, value);
        self.keep_question_draft(question, draft);
    }

    /// Gives the composer's field to the active question's text, to draw and
    /// edit it there; the prompt waits for `take_field_back`.
    pub(crate) fn lend_field(&mut self, mode: &Mode) -> Option<Waiting> {
        let question = self.active_question(mode)?;
        let text = self.question_draft(question).custom;
        let prompt = self.take_composer();
        self.composer = text;
        Some(Waiting {
            prompt,
            comment: self.cite.comment.take(),
        })
    }

    pub(crate) fn take_field_back(&mut self, mode: &Mode, waiting: Option<Waiting>) {
        let (Some(waiting), Some(question)) = (waiting, self.active_question(mode)) else {
            return;
        };
        let text = std::mem::take(&mut self.composer);
        self.put_composer(waiting.prompt);
        self.cite.comment = waiting.comment;
        // The caret in the field is not the prompt's.
        self.cite.editor_id = None;
        let mut draft = self.question_draft(question);
        if draft.custom == text {
            return;
        }
        requests::type_answer(question, &mut draft, text);
        // Text set aside, then brought back by an undo, is the answer again.
        let set_aside = &mut self.drafts.questions.change().set_aside;
        let again = set_aside
            .iter()
            .rposition(|(id, text)| *id == question.id && *text == draft.custom.trim());
        if let Some(index) = again {
            set_aside.remove(index);
        }
        self.keep_question_draft(question, draft);
    }

    /// Next question, or submits every answer on the last one.
    pub(crate) fn advance_question(&mut self, input: &PendingUserInput, thread_id: &str) {
        if !self.question_can_advance(input) {
            return;
        }
        if self.question_index + 1 < input.questions.len() {
            self.go_to_question(self.question_index + 1);
            return;
        }
        let Some(answers) = self.answers_to(&input.questions) else {
            return;
        };
        let mut command = crate::model::command("runtime-request.respond", thread_id);
        command["requestId"] = serde_json::json!(input.request_id);
        command["answers"] = Value::Object(answers);
        self.drafts.questions.change().sent = true;
        self.dispatch_reply(command, &input.request_id);
    }

    pub(crate) fn previous_question(&mut self) {
        self.go_to_question(self.question_index.saturating_sub(1));
    }

    fn go_to_question(&mut self, index: usize) {
        self.question_index = index;
        self.drafts.questions.change().index = index;
    }

    /// Forgets the replies to the requests of `detail` that ended, here or in
    /// another client. Text that was typed and never sent returns to the
    /// composer, after the prompt (`carryDisplacedCustomAnswerIntoPrompt`).
    pub(crate) fn forget_ended_requests(&mut self, detail: &Detail) {
        self.responding.retain(|id| {
            let mut requests = detail.runtime_requests.iter();
            !requests.any(|request| request.id == *id && request.status != "pending")
        });
        let thread = self.draft_scope(detail.id());
        let Some(requests) = self.drafts.questions.answers.get_mut(&thread) else {
            return;
        };
        let pending = |id: &String| {
            let mut requests = detail.runtime_requests.iter();
            requests.any(|request| request.id == *id && request.status == "pending")
        };
        // Whether an answer on its way arrived is known with its receipt.
        let on_its_way = |id: &String| self.reply_commands.values().any(|sent| sent == id);
        let ended: Vec<String> = requests
            .keys()
            .filter(|id| !pending(id) && !on_its_way(id))
            .cloned()
            .collect();
        if ended.is_empty() {
            return;
        }
        let mut texts = Vec::new();
        let mut unsent = false;
        for answers in ended.iter().filter_map(|id| requests.remove(id)) {
            texts.extend(answers.set_aside.into_iter().map(|(_, text)| text));
            if !answers.sent {
                let typed = answers.drafts.into_values().map(|draft| draft.custom);
                let before = texts.len();
                texts.extend(typed.filter(|text| !text.trim().is_empty()));
                unsent |= texts.len() > before;
            }
        }
        if requests.is_empty() {
            self.drafts.questions.answers.remove(&thread);
        }
        self.drafts.questions.revision += 1;
        if !texts.is_empty() {
            self.add_to_draft(texts.join("\n\n"));
        }
        if unsent {
            self.toasts.add(
                Toast::new(Kind::Info, "The question ended before your answer was sent")
                    .description("What you typed is in the composer."),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_are_saved_by_thread_and_request() {
        let saved = json!({"server\nt": {"r": {"index": 1,
            "drafts": {"q": {"selected": ["A"], "custom": ""}, "n": {"selected": [], "custom": "x"}},
            "setAside": [["q", "typed"]]}}});
        let questions = Questions::read(&saved);
        assert_eq!(questions.saved(), saved);
        // An answer on its way when the program stopped may not have arrived.
        assert!(!questions.answers["server\nt"]["r"].sent);

        // Nothing given is nothing to save, and a malformed entry takes no
        // other with it.
        let odd = json!({"server\nt": {"r": {"index": "x"}, "s": {}, "u": {"index": 2}}, "v": 3});
        let read = Questions::read(&odd);
        assert_eq!(
            read.saved(),
            json!({"server\nt": {"u": {"index": 2, "drafts": {}, "setAside": []}}})
        );
        for absent in [json!(null), json!([]), json!("x")] {
            assert_eq!(Questions::read(&absent).saved(), json!({}));
        }
    }
}
