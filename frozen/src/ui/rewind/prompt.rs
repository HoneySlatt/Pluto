//! What a rewound message gives back to its composer (`chatViewSend.ts`'s `rewindToMessage`): its
//! words, the contexts that they name, and its files.
//!
//! The files go up again as copies (`attachments::sent_file`): the server deletes a file with any
//! thread that names it. T3 copies them before it asks for the rewind, and gives everything up if
//! one fails; here the words come back whatever becomes of the files, and one that does not says so.

use std::collections::HashSet;

use serde_json::Value;

use crate::app::App;
use crate::timeline::Message;
use crate::ui::attachments::{ComposerFile, MAX_ATTACHMENTS, sent_file};
use crate::ui::composer_context;
use crate::ui::drafts::ComposerDraft;
use crate::ui::prompt_history::recallable_with;

/// Why the files of a rewind that the connection took away wait to be asked for again.
const DROPPED: &str = "The connection dropped.";

/// A sent message, held until the server took the rewind to before it.
#[derive(Default)]
pub(crate) struct Prompt {
    text: String,
    attachments: Vec<Value>,
    contexts: Vec<Value>,
}

impl From<&Message> for Prompt {
    fn from(message: &Message) -> Self {
        let contexts = message.context["records"].as_array();
        Prompt {
            text: message.text.clone(),
            attachments: message.attachments.clone(),
            contexts: contexts.cloned().unwrap_or_default(),
        }
    }
}

#[cfg(test)]
impl From<&str> for Prompt {
    fn from(text: &str) -> Self {
        Prompt {
            text: text.to_owned(),
            ..Default::default()
        }
    }
}

impl Prompt {
    /// The draft it becomes, its files still to be copied, and why some cannot be.
    fn into_draft(self) -> (ComposerDraft, Vec<String>) {
        let mut files: Vec<ComposerFile> = Vec::new();
        let mut copied = HashSet::new();
        let mut refusals = Vec::new();
        for attachment in &self.attachments {
            match sent_file(attachment) {
                Some(Ok(file)) => {
                    copied.extend(attachment["id"].as_str());
                    files.push(file);
                }
                Some(Err(why)) => refusals.push(why),
                None => {
                    let name = attachment["name"].as_str().unwrap_or("attachment");
                    refusals.push(format!("'{name}' cannot be attached again."));
                }
            }
        }
        // The chip of a file that does not come back would name nothing.
        let mut contexts = self.contexts;
        contexts.retain(|record| {
            let attachment = record["attachmentId"].as_str();
            attachment.is_none_or(|id| copied.contains(id))
        });
        let kept: HashSet<&str> = contexts
            .iter()
            .filter_map(|record| record["contextId"].as_str())
            .collect();
        let text = recallable_with(&self.text, |id| kept.contains(id));
        let draft = ComposerDraft {
            contexts: composer_context::referenced(&text, &contexts),
            text,
            files,
            ..Default::default()
        };
        (draft, refusals)
    }
}

impl App {
    /// Whether the composer of `thread` can take the files of `prompt` with its own.
    pub(super) fn has_room_for(&self, thread: &str, prompt: &Prompt) -> bool {
        let held = self.attachments_held(thread);
        prompt.attachments.is_empty() || held + prompt.attachments.len() <= MAX_ATTACHMENTS
    }

    /// Gives `prompt` back to the composer of `thread`, and has its files copied. Whether there was
    /// something to give.
    pub(super) fn return_rewound_prompt(&mut self, thread: &str, prompt: Prompt) -> bool {
        let (draft, refusals) = prompt.into_draft();
        let requests: Vec<_> = draft.files.iter().map(ComposerFile::next_request).collect();
        let given = self.give_prompt_back(thread, draft, refusals);
        self.on_behalf_of(Some(thread.to_owned()), |app| {
            for (key, method, payload) in requests {
                app.send_request(key, method, payload);
            }
        });
        given
    }

    /// The same without a server to ask: each file says so, and can be asked for again.
    pub(super) fn return_prompt_offline(&mut self, thread: &str, prompt: Prompt) {
        let (mut draft, refusals) = prompt.into_draft();
        for file in &mut draft.files {
            file.upload = Some(Err(DROPPED.into()));
        }
        self.give_prompt_back(thread, draft, refusals);
    }

    fn give_prompt_back(
        &mut self,
        thread: &str,
        draft: ComposerDraft,
        refusals: Vec<String>,
    ) -> bool {
        if !refusals.is_empty() {
            self.on_behalf_of(Some(thread.to_owned()), |app| {
                app.refused(refusals.join(" "), false)
            });
        }
        if draft.is_empty() {
            return false;
        }
        self.return_to_composer(thread, draft);
        true
    }
}
