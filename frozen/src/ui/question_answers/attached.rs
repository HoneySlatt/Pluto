//! The images and files attached to the answers (`questionAttachments.ts`): what is chosen, dropped
//! or pasted while a question has the composer's field is that question's, and never the prompt's.
//! It is kept with the answer, saved with it, and leaves with it (`attachmentsByQuestionId`): files
//! by the id of their upload, images once the server stored them, as a message's do.

use std::collections::{BTreeMap, HashMap};

use eframe::egui::Context;
use serde_json::{Map, Value, json};

use super::{Answers, Questions};
use crate::app::App;
use crate::requests::{PendingUserInput, Question};
use crate::ui::attachments::{self, Attached, ComposerFile, Incoming};
use crate::ui::composer::{Mode, caret_at_end};
use crate::ui::drafts::{ComposerDraft, read_draft, stored_entry};
use crate::ui::toasts::{Kind, Toast};

/// The key of the request that stores an answer's images, before its command's id.
const STORED_IMAGES: &str = "answer-images:";
const NO_FILES_HERE: &str = "This question cannot accept attachments.";
const SERVER_TOO_OLD: &str = "Update this server to send files with question answers";
const STILL_READ: &str = "Wait for the files to be read, or close the file chooser.";
/// How long a file chooser left open, or a paste, keeps an answer from leaving, in seconds since the
/// first time it was sent: nothing is there to press, and it must not hold the answer for good. A
/// file being read, or uploaded, has a chip that takes it away.
const LONGEST_WAIT: f64 = 15.0;

/// Attachments by question.
pub(super) type Files = BTreeMap<String, ComposerDraft>;

/// What an option picked since something was given to an answer makes of it, once it is read: it
/// never changes the pick.
#[derive(Clone, Copy, PartialEq)]
enum Picked {
    /// None was picked: all joins the answer.
    Nothing,
    /// Another was picked than the one it was given with: files go with that one too, and a link,
    /// which is words, is set aside.
    Another,
    /// One was picked in the answer's place: all is set aside.
    First,
}

/// What is being read for a question. All its files have one queue, as a composer's have, until an
/// option is picked.
pub(super) struct Reading {
    /// The thread (`App::draft_scope`), its request and the question.
    thread: String,
    request: String,
    question: Question,
    /// Why the question does not take it, said once there is something to take.
    refusal: Option<&'static str>,
    since: Picked,
    /// When the answer was first sent and waited for it, in egui's time; anew after each thing that
    /// is attached or comes.
    waited_since: Option<f64>,
    incoming: Incoming,
}

impl Reading {
    /// Whether it is for the answer to `question` of the request `shown`, which takes it.
    fn is_for(&self, shown: &(String, String), question: &str) -> bool {
        let (thread, request) = shown;
        self.refusal.is_none()
            && (&self.thread, &self.request) == (thread, request)
            && self.question.id == question
    }
}

/// The answer that something was given to.
struct Asked {
    /// Its thread (`App::draft_scope`) and its request.
    request: (String, String),
    question: Question,
    since: Picked,
}

/// An answer whose images are being stored: it leaves after them.
pub(super) struct Leaving {
    /// Its thread (`App::draft_scope`).
    thread: String,
    command: Value,
    /// By question, in order: how many of the images are its own, and its files.
    attached: Vec<(String, usize, Vec<Value>)>,
}

impl Leaving {
    /// The command, with what the server stored for its images.
    fn with_images(self, stored: Value) -> Result<Value, String> {
        let Value::Array(stored) = stored else {
            return Err("the server gave none back.".into());
        };
        let sent: usize = self.attached.iter().map(|(_, images, _)| images).sum();
        if stored.len() != sent {
            // Nothing says which one is missing, and so which question each is for.
            return Err(format!("the server stored {} of {sent}.", stored.len()));
        }
        let mut stored = stored.into_iter();
        let mut by_question = Map::new();
        for (question, images, files) in self.attached {
            let all = stored.by_ref().take(images).chain(files).collect();
            by_question.insert(question, Value::Array(all));
        }
        let mut command = self.command;
        command["attachmentsByQuestionId"] = Value::Object(by_question);
        Ok(command)
    }
}

fn count(files: &Files) -> usize {
    let held = files.values();
    held.map(|held| held.images.len() + held.files.len()).sum()
}

/// What the last run saved.
pub(super) fn read_files(saved: &Value) -> Files {
    let saved = saved.as_object().into_iter().flatten();
    let read = saved.map(|(question, entry)| (question.clone(), read_draft(entry)));
    read.filter(|(_, held)| !held.is_empty()).collect()
}

/// `files` to save; a file still uploading cannot come back. None without any.
pub(super) fn saved_files(files: &Files, encoded: &mut HashMap<String, String>) -> Option<Value> {
    let kept: Map<String, Value> = files
        .iter()
        .map(|(question, held)| (question.clone(), stored_entry(held, encoded)))
        .filter(|(_, entry)| {
            let any = |kind: &str| entry[kind].as_array().is_some_and(|kept| !kept.is_empty());
            any("images") || any("files")
        })
        .collect();
    (!kept.is_empty()).then_some(Value::Object(kept))
}

impl Answers {
    /// An option was picked in place of the answer to `question`, whose attachments are set aside
    /// with its text; or none is picked any more, and they are its own again. Whether something was
    /// set aside.
    pub(super) fn settle_files(&mut self, question: &str, was_picked: bool, picked: bool) -> bool {
        let (from, to) = match (was_picked, picked) {
            (false, true) => (&mut self.attached, &mut self.attached_aside),
            (true, false) => (&mut self.attached_aside, &mut self.attached),
            _ => return false,
        };
        let Some(moved) = from.remove(question) else {
            return false;
        };
        to.entry(question.to_owned()).or_default().take_back(moved);
        picked
    }
}

impl Questions {
    /// The images attached to the answer to `question`, of the request shown, and its files.
    pub(super) fn attached(&self, question: &str) -> Option<&ComposerDraft> {
        self.current()?.attached.get(question)
    }

    /// Lends what is attached to `question` to the composer, until `put_files`.
    pub(super) fn lend_files(&mut self, question: &str) -> ComposerDraft {
        let shown = self.shown.as_ref();
        let answers = shown.and_then(|(thread, request)| {
            let requests = self.answers.get_mut(thread)?;
            requests.get_mut(request)
        });
        let lent = answers.and_then(|answers| answers.attached.remove(question));
        lent.unwrap_or_default()
    }

    /// Takes back what `lend_files` gave, `held` of them, or what is left of it.
    pub(super) fn put_files(&mut self, question: &str, files: ComposerDraft, held: usize) {
        if held == 0 {
            return;
        }
        let revision = self.revision;
        let left = files.images.len() + files.files.len();
        if left > 0 {
            let attached = &mut self.change().attached;
            attached.insert(question.to_owned(), files);
        }
        // Only drawing them changes nothing to save.
        self.revision = revision + u64::from(left != held);
    }

    /// An option was picked, or none is any more, in the answer to `question` shown, like
    /// `Answers::settle_files` for what is still read. Whether a file that shows was set aside.
    pub(super) fn settle_readings(
        &mut self,
        question: &str,
        was_picked: bool,
        picked: bool,
    ) -> bool {
        let Some(shown) = &self.shown else {
            return false;
        };
        let mut set_aside = false;
        let reading = self.reading.iter_mut();
        for reading in reading.filter(|reading| reading.is_for(shown, question)) {
            match (was_picked, picked) {
                (false, true) => {
                    reading.since = Picked::First;
                    set_aside |= !attachments::files_being_read(&reading.incoming).is_empty();
                }
                (true, true) if reading.since == Picked::Nothing => {
                    reading.since = Picked::Another;
                }
                (true, false) => reading.since = Picked::Nothing,
                _ => {}
            }
        }
        set_aside
    }

    /// The file `id` attached to any answer, set aside or not.
    fn file(&mut self, id: &str) -> Option<&mut ComposerFile> {
        let requests = self.answers.values_mut().flat_map(BTreeMap::values_mut);
        let held = requests.flat_map(|answers| {
            let aside = answers.attached_aside.values_mut();
            answers.attached.values_mut().chain(aside)
        });
        held.flat_map(|held| &mut held.files)
            .find(|file| file.id == id)
    }

    /// How much is still being read.
    #[cfg(test)]
    pub(crate) fn readings(&self) -> usize {
        self.reading.len()
    }

    /// The requests of `thread` that are not `pending` ended: gives what is still read for them,
    /// which is the composer's.
    pub(super) fn readings_ended(
        &mut self,
        thread: &str,
        pending: impl Fn(&String) -> bool,
    ) -> Vec<Incoming> {
        let ended = self.reading.extract_if(.., |reading| {
            reading.refusal.is_none() && reading.thread == thread && !pending(&reading.request)
        });
        ended.map(|reading| reading.incoming).collect()
    }
}

impl App {
    /// The file `id`, whichever composer or answer holds it.
    pub(crate) fn uploading_file(&mut self, id: &str) -> Option<&mut ComposerFile> {
        if self.drafts.questions.file(id).is_some() {
            return self.drafts.questions.file(id);
        }
        self.attached_file(id)
    }

    fn takes_answer_files(&self) -> bool {
        self.state.config["environment"]["capabilities"]["questionAttachments"] == true
    }

    /// Why nothing can be attached to what has the composer's field now, if so.
    pub(crate) fn no_files_here(&self, mode: &Mode) -> Option<&'static str> {
        let Mode::Question(input) = mode else {
            return None;
        };
        let words = self.active_question(mode)?.allow_custom_answer;
        if !words || !input.resumable || self.responding.contains(&input.request_id) {
            return Some(NO_FILES_HERE);
        }
        (!self.takes_answer_files()).then_some(SERVER_TOO_OLD)
    }

    /// Where what is chosen, dropped or pasted now is read to: the answer to the question shown,
    /// or the prompt.
    pub(crate) fn attach_here(&mut self, mode: &Mode) -> Incoming {
        let refusal = self.no_files_here(mode);
        let shown = self.drafts.questions.shown.clone();
        let (Some(question), Some(shown)) = (self.active_question(mode), shown) else {
            return self.incoming_images.clone();
        };
        let mut reading = self.drafts.questions.reading.iter_mut();
        let its_own = reading.find(|reading| {
            let open = refusal.is_none() && reading.since == Picked::Nothing;
            open && reading.is_for(&shown, &question.id)
        });
        if let Some(reading) = its_own {
            reading.waited_since = None;
            return reading.incoming.clone();
        }
        let incoming = Incoming::default();
        let (thread, request) = shown;
        self.drafts.questions.reading.push(Reading {
            thread,
            request,
            question: question.clone(),
            refusal,
            since: Picked::Nothing,
            waited_since: None,
            incoming: incoming.clone(),
        });
        incoming
    }

    /// What is read for the answer to `question` of the request shown, or for the prompt without
    /// one, unless a queued message has its place. An answer on its way takes nothing more, and one
    /// that an option took the place of shows nothing.
    fn queues_for(&self, question: Option<&Question>) -> Vec<&Incoming> {
        let Some(question) = question else {
            let shown = (!self.prompt_is_aside()).then_some(&self.incoming_images);
            return shown.into_iter().collect();
        };
        let questions = &self.drafts.questions;
        let shown = questions.shown.as_ref();
        let Some(shown) = shown.filter(|shown| !self.responding.contains(&shown.1)) else {
            return Vec::new();
        };
        let reading = questions.reading.iter();
        reading
            .filter(|reading| reading.since != Picked::First)
            .filter(|reading| reading.is_for(shown, &question.id))
            .map(|reading| &reading.incoming)
            .collect()
    }

    /// The files among it: what takes each back, and its name.
    pub(crate) fn files_being_read(&self, question: Option<&Question>) -> Vec<(String, String)> {
        let queues = self.queues_for(question).into_iter();
        queues.flat_map(attachments::files_being_read).collect()
    }

    /// The file `id` among them is no longer waited for.
    pub(crate) fn take_back_file(&self, question: Option<&Question>, ctx: &Context, id: &str) {
        for queue in self.queues_for(question) {
            attachments::take_back(queue, ctx, id);
        }
    }

    /// How many images and files the answer to `question` holds.
    pub(crate) fn answer_files(&self, question: &Question) -> (usize, usize) {
        let attached = self.drafts.questions.attached(&question.id);
        attached.map_or((0, 0), |held| (held.images.len(), held.files.len()))
    }

    /// What was read for the questions joins their answers, whichever thread is on screen. That of
    /// another server waits for it.
    pub(crate) fn take_answer_files(&mut self) {
        if self.drafts.questions.reading.is_empty() {
            return;
        }
        let server = self.draft_scope("");
        let mut arrived = Vec::new();
        let mut reading = std::mem::take(&mut self.drafts.questions.reading);
        reading.retain_mut(|reading| {
            // Asked first: what is read in between is taken the next time.
            let expected = attachments::expected(&reading.incoming);
            if let Some(composer) = reading.thread.strip_prefix(&server) {
                for read in attachments::read_so_far(&reading.incoming) {
                    reading.waited_since = None;
                    let late = self.responding.contains(&reading.request);
                    let answer = (!late).then(|| Asked {
                        request: (reading.thread.clone(), reading.request.clone()),
                        question: reading.question.clone(),
                        since: reading.since,
                    });
                    arrived.push((composer.to_owned(), answer, reading.refusal, read));
                }
            }
            expected
        });
        self.drafts.questions.reading = reading;
        if arrived.is_empty() {
            return;
        }
        for (composer, answer, refusal, read) in arrived {
            self.on_behalf_of(Some(composer.clone()), |app| match refusal {
                Some(refusal) => app.notify(Kind::Error, refusal),
                None => app.join_answer(&composer, answer, read),
            });
        }
        if let Some(ctx) = &self.egui_ctx {
            // The composer was measured before what joined it.
            ctx.request_repaint();
        }
    }

    /// `read` joins an answer; without one, it came too late and joins the prompt of `composer`.
    fn join_answer(
        &mut self,
        composer: &str,
        answer: Option<Asked>,
        read: Result<Attached, String>,
    ) {
        let set_aside = answer
            .as_ref()
            .is_some_and(|asked| asked.since == Picked::First);
        let held = answer.as_ref().map_or(0, |asked| {
            let (thread, request) = &asked.request;
            let answers = self.drafts.questions.of(thread, request);
            count(if set_aside {
                &answers.attached_aside
            } else {
                &answers.attached
            })
        });
        let Some(read) = self.accept(read, held) else {
            return;
        };
        let Some(asked) = answer else {
            let mut joined = ComposerDraft::default();
            joined.attach(read);
            self.return_to_composer(composer, joined);
            self.in_composer(composer, Self::say_the_prompt_has_it);
            return;
        };
        if let Attached::Folder(path) = &read
            && asked.since == Picked::Nothing
        {
            return self.link_in_answer(composer, asked, path);
        }
        let (thread, request) = &asked.request;
        let answers = self.drafts.questions.of(thread, request);
        if let Attached::Folder(path) = &read {
            let mut link = String::new();
            attachments::add_folder_link(&mut link, path);
            let link = (asked.question.id, link.trim().to_owned());
            answers.set_aside.push(link);
            let title = "The link to your folder was set aside";
            return self.say_late_is_aside(composer, title, "It");
        }
        let files = if set_aside {
            &mut answers.attached_aside
        } else {
            &mut answers.attached
        };
        files.entry(asked.question.id).or_default().attach(read);
        if set_aside {
            self.say_late_is_aside(composer, "Your files were set aside", "They");
        }
    }

    /// `App::say_set_aside` about an answer of `composer`, whether or not it is on screen.
    fn say_late_is_aside(&mut self, composer: &str, title: &str, they: &str) {
        let said = self.in_composer(composer, |app| app.say_set_aside(title, they));
        if said.is_none() {
            let toast = Toast::new(Kind::Info, title);
            self.toasts.add_once(self.elsewhere(toast, composer, false));
        }
    }

    /// A link to the folder `path` at the end of the words of the answer `asked`, whose composer is
    /// `composer`.
    fn link_in_answer(&mut self, composer: &str, asked: Asked, path: &str) {
        let question = &asked.question;
        let shown = self.drafts.questions.shown.replace(asked.request);
        let mut words = self.question_draft(question).custom;
        attachments::add_folder_link(&mut words, path);
        self.type_question(question, words.clone());
        let asked = std::mem::replace(&mut self.drafts.questions.shown, shown);
        self.in_composer(composer, |app| {
            // The field of another answer keeps its caret.
            let its_own = app.cite.holds_answer && app.drafts.questions.shown == asked;
            if let (Some(ctx), Some(field), true) = (&app.egui_ctx, app.cite.editor_id, its_own) {
                caret_at_end(ctx, field, &words);
            }
        });
    }

    /// Whether the answers shown, being sent, wait for something still being read for them.
    fn waits_for_answer_files(&mut self) -> bool {
        let now = self.egui_ctx.as_ref().map(|ctx| ctx.input(|i| i.time));
        let now = now.unwrap_or_default();
        let Questions { shown, reading, .. } = &mut self.drafts.questions;
        let Some((thread, request)) = shown else {
            return false;
        };
        let mut waits = false;
        for reading in reading {
            // What is refused never joins them, nor what an option took the place of.
            let theirs = reading.thread == *thread && reading.request == *request;
            if !theirs || reading.refusal.is_some() || reading.since == Picked::First {
                continue;
            }
            if attachments::files_being_read(&reading.incoming).is_empty() {
                let since = *reading.waited_since.get_or_insert(now);
                waits |= now - since < LONGEST_WAIT;
            } else {
                waits = true;
            }
        }
        waits
    }

    /// Sends the answers `command` to `input`, with what is attached to them. Nothing leaves while
    /// a file is still being read, or has not reached the server, which is said.
    pub(super) fn send_answers(&mut self, mut command: Value, input: &PendingUserInput) {
        if self.waits_for_answer_files() {
            return self.notify(Kind::Warning, STILL_READ);
        }
        let (mut attached, mut images) = (Vec::new(), Vec::new());
        for question in &input.questions {
            let Some(held) = self.drafts.questions.attached(&question.id) else {
                continue;
            };
            match attachments::file_attachments(&held.files) {
                Ok(files) => attached.push((question.id.clone(), held.images.len(), files)),
                Err(reason) => return self.notify(Kind::Warning, reason),
            }
            images.extend(attachments::upload_payload(&held.images));
        }
        if !attached.is_empty() && !self.takes_answer_files() {
            return self.notify(Kind::Error, SERVER_TOO_OLD);
        }
        if images.is_empty() {
            if !attached.is_empty() {
                let files = attached.into_iter();
                let files = files.map(|(question, _, files)| (question, Value::Array(files)));
                command["attachmentsByQuestionId"] = Value::Object(files.collect());
            }
            self.drafts.questions.change().sent = true;
            return self.dispatch_reply(command, &input.request_id);
        }
        let payload = json!({"threadId": command["threadId"],
            "messageId": uuid::Uuid::new_v4().to_string(), "attachments": images});
        let id = command["commandId"].as_str().unwrap_or_default();
        let key = format!("{STORED_IMAGES}{id}");
        // On its way like the answer itself: a lost connection gives both up in the same way.
        let request = input.request_id.clone();
        self.responding.insert(request.clone());
        self.reply_commands.insert(key.clone(), request);
        let (thread, _) = self.drafts.questions.shown.clone().unwrap_or_default();
        let leaving = &mut self.drafts.questions.leaving;
        leaving.retain(|key, _| self.reply_commands.contains_key(key));
        leaving.insert(
            key.clone(),
            Leaving {
                thread,
                command,
                attached,
            },
        );
        self.send_request(key, "assets.persistChatAttachments", payload);
    }

    /// The server stored the images of an answer, which leaves with them, or it did not.
    pub(crate) fn answer_images_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if !key.starts_with(STORED_IMAGES) {
            return false;
        }
        let leaving = self.drafts.questions.leaving.remove(key);
        // Given up with the connection, or its request ended meanwhile: the answer never left.
        let request = self.reply_commands.remove(key);
        let request = request.filter(|request| self.responding.contains(request));
        let (Some(leaving), Some(request)) = (leaving, request) else {
            return true;
        };
        let thread = leaving.thread.clone();
        let stored = result.as_ref().map_err(Clone::clone);
        match stored.and_then(|stored| leaving.with_images(stored["attachments"].clone())) {
            Ok(command) => {
                self.drafts.questions.of(&thread, &request).sent = true;
                self.dispatch_reply(command, &request);
            }
            Err(error) => {
                self.responding.remove(&request);
                self.refused(format!("Could not upload the images: {error}"), false);
            }
        }
        true
    }
}
