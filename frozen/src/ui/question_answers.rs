//! What was picked and typed for the agents' questions, kept by thread and
//! request until the request ends (`usePendingUserInputAnswers` in
//! `questionAttachments.ts`). The composer always holds the prompt: an answer
//! only borrows its field while it is drawn, so that neither is taken for the
//! other. Unlike upstream, the answers are saved with the drafts. What is
//! attached to them is in `attached.rs`.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::Detail;
use crate::requests::{self, DraftAnswer, PendingUserInput, Question};
use crate::ui::attachments;
use crate::ui::composer::Mode;
use crate::ui::drafts::ComposerDraft;
use crate::ui::toasts::{Kind, Toast};

mod attached;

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
    /// The images and files attached, and those an option took the place of.
    #[serde(skip)]
    attached: attached::Files,
    #[serde(skip)]
    attached_aside: attached::Files,
    /// They left for the server, which has not refused them.
    #[serde(skip)]
    sent: bool,
    /// The server took them: they are the agent's.
    #[serde(skip)]
    taken: bool,
    /// They left, and no receipt will come: the connection dropped, or the
    /// program stopped before it. The server may have them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unconfirmed: bool,
}

impl Answers {
    fn is_empty(&self) -> bool {
        self.index == 0 && self.drafts.is_empty() && self.set_aside.is_empty()
    }

    /// What the next run finds, if anything: nothing the agent has, and the
    /// doubt over what is still on its way.
    fn saved(&self, encoded: &mut HashMap<String, String>) -> Option<Value> {
        let mut saved = Self {
            set_aside: self.set_aside.clone(),
            ..Self::default()
        };
        let mut files = vec![(ATTACHED_ASIDE, &self.attached_aside)];
        if !self.taken {
            saved.index = self.index;
            saved.drafts = self.drafts.clone();
            saved.unconfirmed = self.unconfirmed || self.sent;
            files.push((ATTACHED, &self.attached));
        }
        let files = files.into_iter();
        let files =
            files.filter_map(|(key, held)| Some((key, attached::saved_files(held, encoded)?)));
        let files: Vec<_> = files.collect();
        if saved.is_empty() && files.is_empty() {
            return None;
        }
        let mut entry = json!(saved);
        for (key, held) in files {
            entry[key] = held;
        }
        Some(entry)
    }

    fn read(entry: &Value) -> Option<Self> {
        let answers = Self::deserialize(entry).ok()?;
        Some(Self {
            attached: attached::read_files(&entry[ATTACHED]),
            attached_aside: attached::read_files(&entry[ATTACHED_ASIDE]),
            ..answers
        })
    }
}

/// Where the drafts file keeps an answer's attachments, beside the fields of
/// [`Answers`].
const ATTACHED: &str = "attachments";
const ATTACHED_ASIDE: &str = "attachmentsAside";

#[derive(Default)]
pub(crate) struct Questions {
    /// The request shown: its thread (`App::draft_scope`) and its id.
    pub(crate) shown: Option<(String, String)>,
    /// By thread, then request.
    answers: BTreeMap<String, BTreeMap<String, Answers>>,
    /// What is still being read for them.
    reading: Vec<attached::Reading>,
    /// Those that wait for their images to be stored, by that request's key.
    leaving: HashMap<String, attached::Leaving>,
    /// The attached images as they are saved, by id, so that a write does not
    /// encode them again.
    encoded: HashMap<String, String>,
    /// Bumped by every change to save.
    pub(crate) revision: u64,
}

impl Questions {
    /// What the last run saved; an entry that cannot be read is left out.
    pub(crate) fn read(saved: &Value) -> Self {
        let mut questions = Self::default();
        for (thread, requests) in saved.as_object().into_iter().flatten() {
            for (request, entry) in requests.as_object().into_iter().flatten() {
                if let Some(answers) = Answers::read(entry) {
                    let kept = questions.answers.entry(thread.clone()).or_default();
                    kept.insert(request.clone(), answers);
                }
            }
        }
        questions
    }

    pub(crate) fn saved(&mut self) -> Value {
        let mut saved = serde_json::Map::new();
        let mut images = HashSet::new();
        for (thread, requests) in &self.answers {
            let mut kept = serde_json::Map::new();
            for (request, answers) in requests {
                if let Some(entry) = answers.saved(&mut self.encoded) {
                    kept.insert(request.clone(), entry);
                }
                let held = answers.attached.values();
                let held = held.chain(answers.attached_aside.values());
                images.extend(held.flat_map(|held| held.images.iter().map(|image| &image.id)));
            }
            if !kept.is_empty() {
                saved.insert(thread.clone(), Value::Object(kept));
            }
        }
        self.encoded.retain(|id, _| images.contains(id));
        Value::Object(saved)
    }

    fn current(&self) -> Option<&Answers> {
        let (thread, request) = self.shown.as_ref()?;
        self.answers.get(thread)?.get(request)
    }

    /// The shown request's answers, to change.
    fn change(&mut self) -> &mut Answers {
        let (thread, request) = self.shown.clone().unwrap_or_default();
        self.of(&thread, &request)
    }

    /// The answers to `request` in `thread`, to change.
    fn of(&mut self, thread: &str, request: &str) -> &mut Answers {
        self.revision += 1;
        let requests = self.answers.entry(thread.to_owned()).or_default();
        requests.entry(request.to_owned()).or_default()
    }

    fn of_request(&mut self, request: &str) -> impl Iterator<Item = &mut Answers> {
        self.revision += 1;
        let requests = self.answers.values_mut();
        requests.filter_map(move |requests| requests.get_mut(request))
    }

    /// The answers to `request` did not arrive: they are the user's again.
    pub(crate) fn not_sent(&mut self, request: &str) {
        for answers in self.of_request(request) {
            answers.sent = false;
        }
    }

    /// Whether the answers to `request` arrived will never be known: they are
    /// the user's again, with that doubt. Whether there are any.
    pub(crate) fn unconfirmed(&mut self, request: &str) -> bool {
        let mut any = false;
        for answers in self.of_request(request) {
            answers.unconfirmed |= std::mem::take(&mut answers.sent);
            any |= answers.unconfirmed;
        }
        any
    }

    /// The server took the answers to `request`.
    pub(crate) fn taken(&mut self, request: &str) {
        for answers in self.of_request(request) {
            answers.taken = answers.sent;
        }
    }

    /// No question is shown: the next one opens where it was left.
    pub(crate) fn hide(&mut self) {
        self.shown = None;
    }
}

/// What gave the composer up to a question (`App::lend_field`): the prompt, and
/// how many images and files the answer had then.
pub(crate) struct Lent {
    prompt: ComposerDraft,
    held: usize,
}

/// The draft a question opens with.
fn untouched(question: &Question) -> DraftAnswer {
    requests::seed_drafts(std::slice::from_ref(question))
        .remove(&question.id)
        .unwrap_or_default()
}

impl App {
    /// `input` as this server takes its answers.
    pub(crate) fn for_this_server(&self, input: &PendingUserInput) -> PendingUserInput {
        let mut input = input.clone();
        input.for_server(&self.state.config);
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
            .map(|question| {
                let (images, files) = self.answer_files(question);
                let draft = DraftAnswer {
                    attachments: images + files,
                    ..self.question_draft(question)
                };
                (question.id.clone(), draft)
            })
            .collect();
        requests::build_answers(questions, &drafts)
    }

    /// Whether the active question may be left: answered, or optional, and no pasted key waits in
    /// its answer.
    pub(crate) fn question_can_advance(&self, input: &PendingUserInput) -> bool {
        let question = input.questions.get(self.question_index);
        question.is_some_and(|question| self.answers_to(std::slice::from_ref(question)).is_some())
            && self.answer_keys_block(input).is_none()
    }

    /// Picks or unpicks an option. Text typed for the question gives way with
    /// what is attached to it, and waits for the request's end to return to the
    /// composer. What is attached after a pick goes with it.
    pub(crate) fn pick_answer(&mut self, question: &Question, value: &str) {
        let mut draft = self.question_draft(question);
        let was_picked = !draft.selected.is_empty();
        let typed = std::mem::take(&mut draft.custom);
        requests::toggle_option(question, &mut draft, value);
        let picked = !draft.selected.is_empty();
        self.keep_question_draft(question, draft);
        let words = !typed.trim().is_empty() && question.initial_answer.as_ref() != Some(&typed);
        let answers = self.drafts.questions.change();
        if words {
            let typed = (question.id.clone(), typed.trim().to_owned());
            answers.set_aside.push(typed);
        }
        let files = answers.settle_files(&question.id, was_picked, picked);
        let questions = &mut self.drafts.questions;
        let files = questions.settle_readings(&question.id, was_picked, picked) || files;
        match (words, files) {
            (true, false) => self.say_set_aside("Your typed text was set aside", "It"),
            (true, true) => self.say_set_aside("Your typed text and files were set aside", "They"),
            (false, true) => self.say_set_aside("Your files were set aside", "They"),
            (false, false) => {}
        }
    }

    /// What was set aside waits for the request's end.
    fn say_set_aside(&mut self, title: &str, they: &str) {
        let composer = if self.in_panel() {
            "this thread's composer"
        } else {
            "the composer"
        };
        let back = format!("{they} will be back in {composer} once the question is answered.");
        self.toasts
            .add_once(Toast::new(Kind::Info, title).description(back));
    }

    /// Gives the composer's field to the active question's text and files, to
    /// draw and edit them there; gives the prompt, which waits for
    /// `take_field_back`.
    pub(crate) fn lend_field(&mut self, mode: &Mode) -> Option<Lent> {
        let question = self.active_question(mode)?;
        let text = self.question_draft(question).custom;
        let files = self.drafts.questions.lend_files(&question.id);
        let held = files.images.len() + files.files.len();
        let prompt = self.take_composer();
        self.put_composer(ComposerDraft { text, ..files });
        Some(Lent { prompt, held })
    }

    pub(crate) fn take_field_back(&mut self, mode: &Mode, lent: Option<Lent>) {
        let (Some(lent), Some(question)) = (lent, self.active_question(mode)) else {
            return;
        };
        let answer = self.take_composer();
        self.put_composer(lent.prompt);
        let files = ComposerDraft {
            images: answer.images,
            files: answer.files,
            ..ComposerDraft::default()
        };
        self.drafts
            .questions
            .put_files(&question.id, files, lent.held);
        self.type_question(question, answer.text);
    }

    /// `text` is what the field now holds for `question`.
    pub(crate) fn type_question(&mut self, question: &Question, text: String) {
        let mut draft = self.question_draft(question);
        if draft.custom == text {
            return;
        }
        let was_picked = !draft.selected.is_empty();
        requests::type_answer(question, &mut draft, text);
        let answers = self.drafts.questions.change();
        let picked = !draft.selected.is_empty();
        answers.settle_files(&question.id, was_picked, picked);
        // Text set aside, then brought back by an undo, is the answer again.
        let set_aside = &mut answers.set_aside;
        let again = set_aside
            .iter()
            .rposition(|(id, text)| *id == question.id && *text == draft.custom.trim());
        if let Some(index) = again {
            set_aside.remove(index);
        }
        self.keep_question_draft(question, draft);
        if was_picked && !picked {
            let questions = &mut self.drafts.questions;
            questions.settle_readings(&question.id, was_picked, picked);
        }
    }

    /// Something joined the prompt from elsewhere: while a question has the
    /// composer, nothing shows it, so a notice does.
    pub(crate) fn say_where_it_went(&mut self) {
        if matches!(self.composer_mode(false), Mode::Question(_)) {
            self.toasts.add(
                Toast::new(Kind::Info, "Added to your prompt")
                    .description("The composer shows it once the agent's request is answered."),
            );
        }
    }

    /// Next question, or submits every answer on the last one.
    pub(crate) fn advance_question(&mut self, input: &PendingUserInput, thread_id: &str) {
        let shown = input.questions.get(self.question_index);
        if shown.is_some_and(|question| self.answer_aside(question)) {
            return;
        }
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
        command["requestId"] = json!(input.request_id);
        command["answers"] = Value::Object(answers);
        let picked = self.picked_model(false);
        if let Some(thread) = self.current_thread()
            && input
                .answer_model(&thread.model_selection, picked)
                .is_some()
        {
            command["modelSelection"] = self.composer_model_json(false);
        }
        self.send_answers(command, input);
    }

    pub(crate) fn previous_question(&mut self) {
        self.go_to_question(self.question_index.saturating_sub(1));
    }

    fn go_to_question(&mut self, index: usize) {
        // What is pressed in this frame, or let go, was meant for the question that leaves.
        self.requests_ready.composer = false;
        self.question_index = index;
        self.drafts.questions.change().index = index;
    }

    /// Forgets the replies to the requests of `detail` that ended, here or in
    /// another client. What was typed and attached and never sent returns to the
    /// composer, after the prompt (`carryDisplacedCustomAnswerIntoPrompt`).
    pub(crate) fn forget_ended_requests(&mut self, detail: &Detail) {
        self.responding.retain(|id| {
            let mut requests = detail.runtime_requests.iter();
            !requests.any(|request| request.id == *id && request.status != "pending")
        });
        let thread = self.draft_scope(detail.id());
        let pending = |id: &String| {
            let mut requests = detail.runtime_requests.iter();
            requests.any(|request| request.id == *id && request.status == "pending")
        };
        for queue in self.drafts.questions.readings_ended(&thread, pending) {
            attachments::join(&self.incoming_images, queue);
        }
        self.pasted_keys.answers_ended(&thread, pending);
        let Some(requests) = self.drafts.questions.answers.get_mut(&thread) else {
            return;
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
        // Their images and files.
        let mut returned = ComposerDraft::default();
        let (mut unsent, mut unconfirmed) = (false, false);
        // What the notices are about: words, files.
        let (mut words, mut attached) = (false, false);
        for answers in ended.iter().filter_map(|id| requests.remove(id)) {
            texts.extend(answers.set_aside.into_iter().map(|(_, text)| text));
            for files in answers.attached_aside.into_values() {
                returned.take_back(files);
            }
            if !answers.sent {
                let typed = answers.drafts.into_values().map(|draft| draft.custom);
                let before = texts.len();
                texts.extend(typed.filter(|text| !text.trim().is_empty()));
                let typed = texts.len() > before;
                let files = !answers.attached.is_empty();
                for files in answers.attached.into_values() {
                    returned.take_back(files);
                }
                words |= typed;
                attached |= files;
                unsent |= (typed || files) && !answers.unconfirmed;
                unconfirmed |= (typed || files) && answers.unconfirmed;
            }
        }
        if requests.is_empty() {
            self.drafts.questions.answers.remove(&thread);
        }
        self.drafts.questions.revision += 1;
        if !texts.is_empty() {
            self.add_to_draft(texts.join("\n\n"));
        }
        if !returned.is_empty() {
            self.return_to_composer(&self.composer_key(false), returned);
        }
        let what = match (words, attached) {
            (true, true) => "typed and attached",
            (false, true) => "attached",
            _ => "typed",
        };
        let composer = if self.in_panel() {
            "that thread's composer"
        } else {
            "the composer"
        };
        if unsent {
            self.toasts.add(
                Toast::new(Kind::Info, "The question ended before your answer was sent")
                    .description(format!("What you {what} is in {composer}.")),
            );
        }
        if unconfirmed {
            self.toasts.add(
                Toast::new(Kind::Warning, "Your answer may have reached the agent").description(
                    format!(
                        "The question ended without a receipt for it. What you {what} is in \
                         {composer}: check the thread before sending it again."
                    ),
                ),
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
        let mut questions = Questions::read(&saved);
        assert_eq!(questions.saved(), saved);
        // An answer on its way when the program stopped may not have arrived.
        assert!(!questions.answers["server\nt"]["r"].sent);

        // Nothing given is nothing to save, and a malformed entry takes no
        // other with it.
        let odd = json!({"server\nt": {"r": {"index": "x"}, "s": {}, "u": {"index": 2}}, "v": 3});
        let mut read = Questions::read(&odd);
        assert_eq!(
            read.saved(),
            json!({"server\nt": {"u": {"index": 2, "drafts": {}, "setAside": []}}})
        );
        for absent in [json!(null), json!([]), json!("x")] {
            assert_eq!(Questions::read(&absent).saved(), json!({}));
        }
    }

    #[test]
    fn attachments_are_saved_with_their_answer() {
        let held = |id: &str| {
            json!({"q": {"prompt": "", "images": [], "contexts": [], "files": [
                {"id": id, "name": "a.txt", "mimeType": "text/plain", "size": 3,
                    "attachmentId": format!("up-{id}")}]}})
        };
        let entry = |files: Value| {
            let mut entry = json!({"index": 0, "drafts": {}, "setAside": []});
            for (key, held) in files.as_object().expect("files") {
                entry[key] = held.clone();
            }
            json!({"server\nt": {"r": entry}})
        };
        let saved = entry(json!({"attachments": held("1"), "attachmentsAside": held("2")}));
        let mut questions = Questions::read(&saved);
        assert_eq!(questions.saved(), saved);
        // The agent has the answer: only what an option took the place of is left.
        let requests = questions.answers.get_mut("server\nt").expect("the thread");
        requests.get_mut("r").expect("the request").taken = true;
        assert_eq!(
            questions.saved(),
            entry(json!({"attachmentsAside": held("2")}))
        );

        // What cannot be read is left out, and takes nothing with it.
        for odd in [json!("x"), json!({"q": 3}), json!({"q": {"files": [{}]}})] {
            let mut read = Questions::read(&entry(json!({"attachments": odd})));
            assert_eq!(read.saved(), json!({}));
        }
    }
}
