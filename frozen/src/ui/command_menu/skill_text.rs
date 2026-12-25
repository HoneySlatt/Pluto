//! `:skill` writes a skill's instructions themselves in the prompt (`insertSkillText` of
//! `ChatComposer.tsx`, `providerSkillInstructions`), to be read and changed before they are sent,
//! where `$skill` only names it.
//!
//! The server reads the skill's file. What it answers goes where it was asked for: the same
//! composer, whose words and caret have not moved meanwhile.

use std::collections::HashMap;

use eframe::egui;
use serde_json::{Value, json};

use super::{Trigger, replaced};
use crate::app::App;
use crate::ui::composer::prompt_length_message;
use crate::ui::toasts::{Kind, Toast};

/// How long a file is waited for, in seconds.
const LONGEST: f64 = 15.0;
const FAILED: &str =
    "Couldn't insert skill instructions. Choose a complete, readable local skill file.";

/// The skills being read, by composer (`App::draft_scope`).
#[derive(Default)]
pub(crate) struct SkillTexts(HashMap<String, Reading>);

struct Reading {
    /// The request, by its key.
    request: String,
    cwd: String,
    /// What the composer held, and the word that the instructions take the place of.
    prompt: String,
    trigger: Trigger,
    /// When it is given up, in egui's time.
    until: f64,
    /// Once the server answered: the instructions, if the file has some that can be used.
    answer: Option<Option<String>>,
}

/// Whether the instructions of `skill` are in a file. Those that an agent's own server gives by
/// name are not.
pub(super) fn has_file(skill: &Value) -> bool {
    let path = skill["path"].as_str().unwrap_or_default();
    !path.is_empty() && !path.starts_with("acp://")
}

/// `providerSkillInstructions`: a skill's file, as `projects.readFile` answers it, without its
/// header (`maskMarkdownFrontmatter`). `None` for a file that is missing, cut or empty.
fn instructions(file: &Value) -> Option<String> {
    if file["exists"] == false || file["truncated"] == true {
        return None;
    }
    let contents = file["contents"].as_str()?;
    let contents = contents.strip_prefix('\u{feff}').unwrap_or(contents);
    let mut lines = contents.split_inclusive(['\r', '\n']);
    let blank = [' ', '\t', '\r', '\n'];
    let mut body = contents;
    if let Some(first) = lines.next().filter(|l| l.trim_end_matches(blank) == "---") {
        let mut header = first.len();
        for line in lines {
            header += line.len();
            if matches!(line.trim_end_matches(blank), "---" | "...") {
                body = &contents[header..];
                break;
            }
        }
    }
    let body = body.trim();
    (!body.is_empty()).then(|| body.to_owned())
}

impl App {
    fn composer_scope(&self, draft: bool) -> String {
        self.draft_scope(&self.composer_key(draft))
    }

    /// Asks for the instructions of the skill `name`, for the place of `trigger`.
    pub(super) fn read_skill_text(
        &mut self,
        ctx: &egui::Context,
        trigger: &Trigger,
        name: &str,
        draft: bool,
    ) {
        let skills = self.provider_list(draft, "skills");
        let skill = skills.iter().find(|s| s["name"] == name && has_file(s));
        let path = skill.and_then(|skill| skill["path"].as_str());
        let (Some(path), Some(cwd)) = (path, self.workspace_cwd()) else {
            self.toasts.add(Toast::new(Kind::Error, FAILED));
            return;
        };
        if self.reading_skill_text(draft) {
            return;
        }
        let request = format!("composer-skill-text:{}", uuid::Uuid::new_v4());
        let input = json!({"cwd": cwd, "relativePath": path});
        let now = ctx.input(|i| i.time);
        let scope = self.composer_scope(draft);
        let readings = &mut self.command_menu.skill_texts.0;
        // Those of a server left meanwhile, which nothing takes any more.
        readings.retain(|_, reading| reading.until > now);
        readings.insert(
            scope,
            Reading {
                request: request.clone(),
                cwd,
                prompt: self.composer.clone(),
                trigger: trigger.clone(),
                until: now + LONGEST,
                answer: None,
            },
        );
        self.send_request(request, "projects.readFile", input);
    }

    /// The answer to a `:skill`; `false` for other keys. It waits for its composer to be drawn,
    /// which knows where the caret is.
    pub(super) fn skill_text_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        let readings = self.command_menu.skill_texts.0.values_mut();
        for reading in readings.filter(|reading| reading.request == key) {
            reading.answer = Some(result.as_ref().ok().and_then(instructions));
        }
        key.starts_with("composer-skill-text:")
    }

    /// Whether instructions are on their way to what this composer holds.
    fn reading_skill_text(&self, draft: bool) -> bool {
        let readings = &self.command_menu.skill_texts.0;
        let reading = readings.get(&self.composer_scope(draft));
        reading.is_some_and(|reading| reading.prompt == self.composer)
    }

    /// Whether what this composer holds has to wait for the instructions asked to be part of it,
    /// which is said (`notifyIfDraftWorkPending`). Every way to send it asks first.
    pub(crate) fn waits_for_skill_text(&mut self, draft: bool) -> bool {
        let waits = self.reading_skill_text(draft);
        if waits {
            let toast = Toast::new(
                Kind::Info,
                "Still inserting skill instructions into this message.",
            );
            self.toasts
                .add(toast.description("Send again once they appear in the draft."));
        }
        waits
    }

    /// Writes the instructions that came for the composer being drawn.
    pub(super) fn settle_skill_text(
        &mut self,
        ctx: &egui::Context,
        editor_id: egui::Id,
        draft: bool,
    ) {
        let scope = self.composer_scope(draft);
        let Some(reading) = self.command_menu.skill_texts.0.get(&scope) else {
            return;
        };
        let left = reading.until - ctx.input(|i| i.time);
        let changed = reading.prompt != self.composer
            || self.workspace_cwd().as_deref() != Some(&reading.cwd);
        if !changed && reading.answer.is_none() && left > 0.0 && self.connected() {
            ctx.request_repaint_after_secs(left as f32);
            return;
        }
        let Some(reading) = self.command_menu.skill_texts.0.remove(&scope) else {
            return;
        };
        let caret = egui::TextEdit::load_state(ctx, editor_id)
            .and_then(|state| state.cursor.char_range())
            .filter(|range| range.primary == range.secondary)
            .map(|range| range.primary.index.0);
        if changed || caret != Some(reading.trigger.end) {
            return;
        }
        let Some(text) = reading.answer.flatten() else {
            self.toasts.add(Toast::new(Kind::Error, FAILED));
            return;
        };
        let (before, after) = replaced(&self.composer, &reading.trigger, &format!("{text}\n"));
        // Refused here rather than once it is sent: the word it takes the place of stays.
        if let Some(error) = prompt_length_message(&format!("{before}{after}")) {
            self.toasts.add(Toast::new(Kind::Error, error));
            return;
        }
        self.write_around_caret(ctx, editor_id, before, &after);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(contents: &str) -> Option<String> {
        instructions(&json!({"contents": contents, "truncated": false}))
    }

    #[test]
    fn the_instructions_are_the_file_without_its_header() {
        let text = |text: &str| Some(text.to_owned());
        assert_eq!(read("Review it.\n"), text("Review it."));
        for header in [
            "---\nname: review\n---\n",
            "\u{feff}---\r\nname: review\r\n---\r\n",
            "---\rname: review\r---\r",
            "--- \t\nname: review\n...\n",
            "---\n---\n",
        ] {
            assert_eq!(read(&format!("{header}\nReview it.")), text("Review it."));
        }
        // What only looks like a header stays: one that never ends, or that does not come first.
        for body in [
            "---\nname: review\nReview it.",
            "--- name\n---\nReview it.",
            "Before\n---\nname: review\n---\nReview it.",
            " ---\nname: review\n---",
            "---",
        ] {
            assert_eq!(read(body), text(body.trim()), "{body}");
        }
        // The first line that ends it does, a rule of the text included.
        assert_eq!(read("---\na: 1\n---\nOne\n---\nTwo"), text("One\n---\nTwo"));
    }

    #[test]
    fn a_file_that_is_missing_cut_or_empty_has_none() {
        assert_eq!(read(""), None);
        assert_eq!(read("---\nname: review\n---\n  \n"), None);
        for file in [
            json!({"contents": "Review", "truncated": true}),
            json!({"contents": "Review", "truncated": false, "exists": false}),
            json!({"truncated": false}),
            json!({"contents": 3, "truncated": false}),
            Value::Null,
        ] {
            assert_eq!(instructions(&file), None, "{file}");
        }
        // An older server says neither.
        assert!(instructions(&json!({"contents": "Review"})).is_some());
    }
}
