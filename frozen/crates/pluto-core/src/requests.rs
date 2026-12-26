//! Pending provider requests, ported from upstream
//! `client-runtime/state/threadRequests.ts` and `pendingUserInput.ts`.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::{Detail, ModelSelection};
use crate::undrawn::named;
use crate::version::server_behind;

/// Said of an answer whose connection dropped before its receipt.
pub const ANSWER_LOST: &str = "The connection dropped while answering. If the request is still here once it is back, answer it again.";

/// Said of a request its provider can no longer take the answer of.
pub const PROVIDER_GONE: &str =
    "Provider process is gone — interrupt or restart the run to respond.";

/// Its label and its warning are only shown: what would not show in them is
/// named already (`undrawn`).
#[derive(Clone, Debug, PartialEq, Hash)]
pub struct ApprovalOption {
    pub decision: String,
    pub label: String,
    pub warning: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct PendingApproval {
    pub request_id: String,
    /// The provider can still take the answer (`responseCapability` live);
    /// otherwise its process is gone.
    pub resumable: bool,
    /// A refusal can carry the user's words to the agent, which goes on with
    /// them (`supportsFeedback`). Older servers never say so.
    pub supports_feedback: bool,
    pub request_kind: String,
    pub created_at: String,
    pub detail: Option<String>,
    /// Why the agent asks, in its words.
    pub reason: Option<String>,
    /// What a push would run, when that is what is asked; empty otherwise.
    pub push_hooks: Vec<ApprovalRow>,
    /// Why this reached the user although the thread has full access.
    pub full_access_override: Option<String>,
    /// The app that asks; what would not show in it is named already.
    pub app_name: Option<String>,
    pub options: Vec<ApprovalOption>,
}

/// One thing an approval names (`ApprovalDetailRow`).
#[derive(Clone, Debug, PartialEq, Hash)]
pub struct ApprovalRow {
    /// What would not show in it is named already.
    pub label: String,
    /// Plain text ahead of the code: a configured hook's name.
    pub name: Option<String>,
    /// A branch, a file path or a command.
    pub code: String,
}

/// `PUSH_HOOKS_APPROVAL_QUESTION`.
pub const PUSH_HOOKS_QUESTION: &str = "Run this repository's push hooks?";

/// The title of an approval of this `kind` (`APPROVAL_PRESENTATION`).
pub fn approval_label(kind: &str) -> &'static str {
    match kind {
        "mcp-elicitation" => "App access approval",
        "command" => "Command approval",
        "file-read" => "File read approval",
        "permission" => "App permission approval",
        _ => "File change approval",
    }
}

impl PendingApproval {
    /// The approval's title, by what it asks.
    pub fn label(&self) -> &'static str {
        if !self.push_hooks.is_empty() {
            return "Push hooks approval";
        }
        approval_label(&self.request_kind)
    }

    /// Provider options, or the upstream defaults.
    pub fn options(&self) -> Vec<ApprovalOption> {
        if !self.options.is_empty() {
            return self.options.clone();
        }
        [
            ("cancel", "Cancel"),
            ("decline", "Decline"),
            ("acceptForSession", "Always allow this session"),
            ("accept", "Approve"),
        ]
        .into_iter()
        .map(|(decision, label)| ApprovalOption {
            decision: decision.into(),
            label: label.into(),
            warning: None,
        })
        .collect()
    }

    /// `fullAccessOverrideExplanation`; a cause this client does not know is
    /// named as sent.
    pub fn full_access_explanation(&self) -> Option<String> {
        Some(match self.full_access_override.as_deref()? {
            "ask_rule" => "Full access skips approvals, but an ask rule in the agent's own \
                settings matches this action, so it still asks. Remove or narrow that rule to \
                stop these prompts."
                .into(),
            "provider_check" => "Full access skips approvals, but the agent still stops for a \
                few safety checks of its own that no setting can skip, such as a delete whose \
                path it can't verify. Pluto can't turn these off, so check the request and \
                approve it if it's what you expect."
                .into(),
            other => format!("Full access skips approvals, but the agent still asks: {other}"),
        })
    }
}

/// The answer to an approval of `thread`, `feedback` being what the agent is
/// told with a refusal (`onRespondToApproval`).
pub fn approval_answer(
    thread: &str,
    request_id: &str,
    decision: &str,
    feedback: Option<&str>,
) -> Value {
    let mut command = crate::model::command("runtime-request.respond", thread);
    command["requestId"] = json!(request_id);
    command["decision"] = json!(decision);
    if let Some(feedback) = feedback {
        command["feedback"] = json!(feedback);
    }
    command
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct QuestionOption {
    pub label: String,
    pub value: String,
    pub description: Option<String>,
    /// What choosing it would give, in markdown.
    pub preview: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Question {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
    /// The fewest options a non-empty multi-select answer may check.
    pub min_selections: Option<usize>,
    pub allow_custom_answer: bool,
    /// The text the answer starts from; it is then taken exactly as written,
    /// empty and spaces included.
    pub initial_answer: Option<String>,
    /// `Some(false)`: may be left unanswered. `Some(true)`: a multi-select
    /// must check something. Absent: an answer, "none of these" included.
    pub required: Option<bool>,
    /// The server takes a multi-select with nothing checked. Nothing in the
    /// question tells, so a client that knows its server sets it; otherwise
    /// something must be checked, which every server takes.
    pub takes_empty_choice: bool,
}

impl Question {
    /// Text cannot stand in for a required minimum of checked options.
    pub fn selections_required(&self) -> bool {
        self.multi_select && self.required == Some(true) && self.min_selections.is_some()
    }

    /// The answer box starts from a text, and what it holds is the answer.
    pub fn is_literal(&self) -> bool {
        self.allow_custom_answer && self.initial_answer.is_some()
    }

    /// What a multi-select asks to check, under the question.
    pub fn selection_hint(&self) -> Option<String> {
        self.multi_select.then(|| match self.min_selections {
            Some(min) if min > 1 => format!("Select at least {min} options."),
            _ => "Select one or more options.".into(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingUserInput {
    pub request_id: String,
    /// Not `not_resumable`: the answer can still reach the provider.
    pub resumable: bool,
    pub created_at: String,
    pub questions: Vec<Question>,
    pub dismissible: bool,
    /// The answer goes to the agent as a message, in a run of its own.
    pub starts_run: bool,
}

/// The first release sure to take a multi-select with nothing checked: 0.1.12
/// brought it, and one of its nightlies may come before that.
const TAKES_EMPTY_CHOICE: &str = "0.1.13";

impl PendingUserInput {
    /// The model to send with the answer (`questionAnswerModel`): that of another agent than the
    /// thread's, picked since, when the answer starts a run.
    pub fn answer_model<'a>(
        &self,
        saved: &ModelSelection,
        picked: Option<&'a ModelSelection>,
    ) -> Option<&'a ModelSelection> {
        picked.filter(|picked| self.starts_run && picked.instance_id != saved.instance_id)
    }

    /// Sets how the server of `config` takes the answers. T3's servers take a
    /// multi-select with nothing checked since 0.1.12; an older one refuses it
    /// or gives the agent an empty text, and one that does not say its version
    /// may be either.
    pub fn for_server(&mut self, config: &Value) {
        let version = &config["environment"]["serverVersion"];
        let takes_empty_choice = version
            .as_str()
            .is_some_and(|v| !v.trim().is_empty() && !server_behind(v, TAKES_EMPTY_CHOICE));
        for question in &mut self.questions {
            question.takes_empty_choice = takes_empty_choice;
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pending {
    pub approvals: Vec<PendingApproval>,
    pub user_inputs: Vec<PendingUserInput>,
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

fn parse_questions(value: &Value) -> Vec<Question> {
    let Some(list) = value.as_array() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|q| {
            let options: Vec<QuestionOption> = q["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|o| {
                    let label = o["label"].as_str()?.to_owned();
                    Some(QuestionOption {
                        value: o["value"]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or(label.clone()),
                        label,
                        description: text(&o["description"]),
                        preview: text(&o["preview"]),
                    })
                })
                .collect();
            let allow_custom_answer = q["allowCustomAnswer"].as_bool() != Some(false);
            if options.is_empty() && !allow_custom_answer {
                return None;
            }
            Some(Question {
                id: q["id"].as_str()?.to_owned(),
                // Without them the question is still shown and answered:
                // dropping it would answer the others without it.
                header: q["header"].as_str().unwrap_or_default().to_owned(),
                question: q["question"].as_str().unwrap_or_default().to_owned(),
                options,
                multi_select: q["multiSelect"] == true,
                min_selections: q["minSelections"]
                    .as_u64()
                    .filter(|min| *min > 0)
                    .and_then(|min| usize::try_from(min).ok()),
                allow_custom_answer,
                initial_answer: q["initialAnswer"].as_str().map(str::to_owned),
                required: q["required"].as_bool(),
                takes_empty_choice: false,
            })
        })
        .collect()
}

/// `pushHooksApprovalRows`: the branch, then each hook the push would run.
/// What this client does not know or cannot read is listed as sent, since the
/// user approves everything the push runs.
fn push_hook_rows(hooks: &Value) -> Vec<ApprovalRow> {
    let row = |label: &str, name: Option<&str>, code: String| ApprovalRow {
        label: named(label),
        name: name.map(str::to_owned),
        code,
    };
    let as_sent = |value: &Value| {
        value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned)
    };
    let Some(fields) = hooks.as_object() else {
        return if hooks.is_null() {
            Vec::new()
        } else {
            vec![row("Push hooks", None, as_sent(hooks))]
        };
    };
    let list = |value: &Value| match value {
        Value::Null => Vec::new(),
        Value::Array(entries) => entries.clone(),
        other => vec![other.clone()],
    };
    let branch = match &hooks["branch"] {
        Value::Null => "unknown".to_owned(),
        branch => as_sent(branch),
    };
    let mut rows = vec![row("Branch", None, branch)];
    for file in list(&hooks["files"]) {
        rows.push(row("Hook file", None, as_sent(&file)));
    }
    for hook in list(&hooks["commands"]) {
        let (Some(name), Some(command)) = (hook["name"].as_str(), hook["command"].as_str()) else {
            rows.push(row("Configured hook", None, as_sent(&hook)));
            continue;
        };
        rows.push(row("Configured hook", Some(name), command.to_owned()));
        for (key, value) in hook.as_object().into_iter().flatten() {
            if !matches!(key.as_str(), "name" | "command") {
                rows.push(row(key, Some(name), as_sent(value)));
            }
        }
    }
    for (key, value) in fields {
        if !matches!(key.as_str(), "branch" | "files" | "commands") {
            rows.push(row(key, None, as_sent(value)));
        }
    }
    rows
}

/// An option's label with what "always" covers: the session unless a scope
/// says more (`PROJECT_APPROVAL_LABEL`).
fn option_label(option: &Value) -> Option<String> {
    let label = option["label"].as_str()?;
    Some(match &option["scope"] {
        Value::Null => label.to_owned(),
        Value::String(scope) if scope == "project" => "Always allow in this project".into(),
        Value::String(scope) => format!("{label} ({scope})"),
        unknown => format!("{label} ({unknown})"),
    })
}

/// Port of `derivePendingThreadRequests`: pending runtime requests, joined
/// to the request items that carry what they show.
pub fn derive(detail: &Detail) -> Pending {
    let mut pending = Pending::default();
    let item = |kind: &str, id: &str| {
        detail
            .turn_items
            .iter()
            .rev()
            .find(|i| i.kind == kind && i.str("requestId") == Some(id))
            .cloned()
    };
    for request in &detail.runtime_requests {
        if request.status != "pending" {
            continue;
        }
        let capability = request.response_capability["type"]
            .as_str()
            .unwrap_or_default();
        if request.kind == "user_input" {
            let Some(item) = item("user_input_request", &request.id) else {
                continue;
            };
            let questions = parse_questions(item.get("questions"));
            pending.user_inputs.push(PendingUserInput {
                request_id: request.id.clone(),
                resumable: capability != "not_resumable",
                created_at: request.created_at.clone(),
                questions,
                dismissible: item.str("responseMode") == Some("message") || capability == "message",
                starts_run: capability == "message",
            });
            continue;
        }
        if request.kind == "auth_refresh" || request.kind == "dynamic_tool_call" {
            continue;
        }
        let item = item("approval_request", &request.id);
        let field = |key: &str| item.as_ref().and_then(|i| text(i.get(key)));
        let options = item
            .as_ref()
            .and_then(|i| i.get("options").as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|o| {
                Some(ApprovalOption {
                    decision: o["decision"].as_str()?.to_owned(),
                    label: named(&option_label(o)?),
                    warning: o["warning"].as_str().filter(|w| !w.is_empty()).map(named),
                })
            })
            .collect();
        pending.approvals.push(PendingApproval {
            request_id: request.id.clone(),
            resumable: capability == "live" || capability.is_empty(),
            supports_feedback: capability == "live"
                && request.response_capability["supportsFeedback"] == true,
            request_kind: request.kind.clone(),
            created_at: request.created_at.clone(),
            detail: field("prompt"),
            reason: field("reason"),
            push_hooks: item
                .as_ref()
                .map(|i| push_hook_rows(i.get("pushHooks")))
                .unwrap_or_default(),
            full_access_override: field("fullAccessOverride"),
            app_name: field("appName").map(|name| named(&name)),
            options,
        });
    }
    pending
        .approvals
        .sort_by(|a, b| a.created_at.cmp(&b.created_at));
    pending
        .user_inputs
        .sort_by(|a, b| a.created_at.cmp(&b.created_at));
    pending
}

/// Draft answer for one question (`PendingUserInputDraftAnswer`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DraftAnswer {
    pub selected: Vec<String>,
    pub custom: String,
    /// How many images and files go with it (`attachmentCount`). Whoever holds them keeps the
    /// count: it is not saved with the answer.
    #[serde(skip)]
    pub attachments: usize,
}

/// `seedUserInputDraftAnswers`: the drafts a request opens with, one per
/// question that comes with a text to start from.
pub fn seed_drafts(questions: &[Question]) -> BTreeMap<String, DraftAnswer> {
    questions
        .iter()
        .filter(|question| question.allow_custom_answer)
        .filter_map(|question| {
            let custom = question.initial_answer.clone()?;
            let draft = DraftAnswer {
                custom,
                ..DraftAnswer::default()
            };
            Some((question.id.clone(), draft))
        })
        .collect()
}

/// `resolvePendingUserInputAnswer`: a custom answer outranks selected
/// options. `None` while the question is unanswered.
pub fn resolve_answer(question: &Question, draft: Option<&DraftAnswer>) -> Option<Value> {
    let custom = draft
        .filter(|_| question.allow_custom_answer)
        .map(|draft| draft.custom.as_str());
    let custom = if question.is_literal() {
        custom
    } else {
        custom.map(str::trim).filter(|custom| !custom.is_empty())
    };
    if let Some(custom) = custom
        && !custom.is_empty()
        && !question.selections_required()
    {
        return Some(json!(custom));
    }
    if question.required == Some(false) && question.options.is_empty() {
        return Some(json!(""));
    }
    let selected: Vec<&String> = draft
        .map(|d| {
            d.selected
                .iter()
                .filter(|v| question.options.iter().any(|o| &o.value == *v))
                .collect()
        })
        .unwrap_or_default();
    // Attachments answer by themselves where words could; a server that takes them takes the empty
    // text that comes with them.
    let attached = question.allow_custom_answer && draft.is_some_and(|draft| draft.attachments > 0);
    // Empty text left only where the question takes its text as written.
    let left_empty = custom
        .or(attached.then_some(""))
        .map(|custom| json!(custom));
    if !question.multi_select {
        return selected.first().map(|v| json!(v)).or(left_empty);
    }
    if selected.is_empty() {
        // Checking nothing answers "none of these", where the server takes it
        // and no choice is required.
        if question.selections_required() || !(question.takes_empty_choice || attached) {
            return None;
        }
        return left_empty.or_else(|| (question.required != Some(true)).then(|| json!([])));
    }
    (selected.len() >= question.min_selections.unwrap_or(1)).then(|| json!(selected))
}

/// `setPendingUserInputCustomAnswer`: typed text takes the place of the picks.
pub fn type_answer(question: &Question, draft: &mut DraftAnswer, text: String) {
    if question.is_literal() || !text.trim().is_empty() {
        draft.selected.clear();
    }
    draft.custom = text;
}

/// `togglePendingUserInputOptionSelection`.
pub fn toggle_option(question: &Question, draft: &mut DraftAnswer, value: &str) {
    draft.custom.clear();
    if question.multi_select {
        if let Some(index) = draft.selected.iter().position(|v| v == value) {
            draft.selected.remove(index);
        } else {
            draft.selected.push(value.to_owned());
        }
    } else {
        draft.selected = vec![value.to_owned()];
    }
}

/// `buildPendingUserInputAnswers`: the answers by question, or `None` while a
/// question still needs one. An optional one left unanswered gets no entry.
pub fn build_answers(
    questions: &[Question],
    drafts: &BTreeMap<String, DraftAnswer>,
) -> Option<serde_json::Map<String, Value>> {
    let mut answers = serde_json::Map::new();
    for question in questions {
        match resolve_answer(question, drafts.get(&question.id)) {
            Some(answer) => {
                answers.insert(question.id.clone(), answer);
            }
            None if question.required == Some(false) => {}
            None => return None,
        }
    }
    Some(answers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail() -> Detail {
        let request = |id: &str, kind: &str, status: &str, at: &str| {
            json!({"id":id,"nodeId":"n","providerTurnId":null,"nativeRequestRef":null,
                "kind":kind,"status":status,"responseCapability":{"type":"live",
                "providerSessionId":"s"},"createdAt":at,"resolvedAt":null})
        };
        let item = |id: &str, kind: &str, request: &str, extra: Value| {
            let mut item = json!({"id":id,"threadId":"t","type":kind,"requestId":request,
                "ordinal":0,"status":"waiting","updatedAt":"1"});
            for (key, value) in extra.as_object().unwrap() {
                item[key] = value.clone();
            }
            item
        };
        serde_json::from_value(json!({
            "thread": {"id": "t"},
            "runtimeRequests": [
                request("a", "command", "resolved", "1"),
                request("b", "file-change", "pending", "3"),
                request("c", "user_input", "pending", "2"),
                request("d", "auth_refresh", "pending", "4"),
            ],
            "turnItems": [
                item("i1", "approval_request", "b", json!({"requestKind":"file-change","prompt":"Edit app.rs"})),
                item("i2", "user_input_request", "c", json!({"questions":[{"id":"q","header":"H",
                    "question":"Which?","options":[{"label":"A","description":"a"}]}]})),
            ],
        }))
        .unwrap()
    }

    #[test]
    fn pending_requests_join_their_items() {
        let pending = derive(&detail());
        assert_eq!(pending.approvals.len(), 1);
        assert_eq!(pending.approvals[0].label(), "File change approval");
        assert_eq!(pending.approvals[0].detail.as_deref(), Some("Edit app.rs"));
        assert_eq!(pending.user_inputs.len(), 1);
        assert_eq!(pending.user_inputs[0].questions[0].question, "Which?");
    }

    /// Only an agent that says so, and that still runs, is told more than no.
    #[test]
    fn words_with_a_refusal_are_for_an_agent_that_takes_them() {
        let takes = |capability: Value| {
            let mut detail = detail();
            let request = detail.runtime_requests.iter_mut().find(|r| r.id == "b");
            request.unwrap().response_capability = capability;
            derive(&detail).approvals[0].supports_feedback
        };
        let with = |fields: Value| {
            let mut capability = json!({"type": "live", "providerSessionId": "s"});
            for (key, value) in fields.as_object().unwrap() {
                capability[key] = value.clone();
            }
            capability
        };
        assert!(takes(with(json!({"supportsFeedback": true}))));
        for fields in [
            json!({}),
            json!({"supportsFeedback": false}),
            json!({"supportsFeedback": null}),
            json!({"supportsFeedback": "yes"}),
            json!({"supportsFeedback": 1}),
            json!({"supportsFeedback": true, "type": "not_resumable"}),
        ] {
            assert!(!takes(with(fields.clone())), "{fields}");
        }
        assert!(!takes(Value::Null));
    }

    #[test]
    fn an_answer_to_an_approval_carries_its_words_only_when_there_are_some() {
        let sent = |feedback: Option<&str>| {
            let mut command = approval_answer("t", "b", "decline", feedback);
            let id = command.as_object_mut().unwrap().remove("commandId");
            assert!(id.is_some_and(|id| id.is_string()));
            command
        };
        let mut plain = json!({"type": "runtime-request.respond", "threadId": "t",
            "requestId": "b", "decision": "decline"});
        assert_eq!(sent(None), plain);
        plain["feedback"] = json!("Use pnpm");
        assert_eq!(sent(Some("Use pnpm")), plain);
    }

    #[test]
    fn answers_prefer_custom_text() {
        let question = Question {
            id: "q".into(),
            header: "H".into(),
            question: "Q?".into(),
            options: vec![QuestionOption {
                label: "A".into(),
                value: "A".into(),
                description: None,
                preview: None,
            }],
            multi_select: false,
            min_selections: None,
            allow_custom_answer: true,
            initial_answer: None,
            required: None,
            takes_empty_choice: false,
        };
        let mut draft = DraftAnswer::default();
        toggle_option(&question, &mut draft, "A");
        assert_eq!(resolve_answer(&question, Some(&draft)), Some(json!("A")));
        draft.custom = "Other".into();
        assert_eq!(
            resolve_answer(&question, Some(&draft)),
            Some(json!("Other"))
        );
    }

    /// A question with the options `A` and `B`, and `fields`.
    fn question(fields: Value) -> Question {
        let mut question = json!({"id": "q", "header": "H", "question": "Q?", "options": [
            {"label": "A", "description": "a"}, {"label": "B", "description": "b"}]});
        for (key, value) in fields.as_object().unwrap() {
            question[key] = value.clone();
        }
        parse_questions(&json!([question])).remove(0)
    }

    fn draft(selected: &[&str], custom: &str) -> DraftAnswer {
        DraftAnswer {
            selected: selected.iter().map(|value| (*value).into()).collect(),
            custom: custom.into(),
            attachments: 0,
        }
    }

    /// `resolvePendingUserInputAnswer` with an `attachmentCount`.
    #[test]
    fn attachments_answer_where_words_could() {
        let with = |selected: &[&str], custom: &str| DraftAnswer {
            attachments: 1,
            ..draft(selected, custom)
        };
        let choice = question(json!({"required": true}));
        assert_eq!(answers(&choice, with(&[], " ")), Some(json!({"q": ""})));
        assert_eq!(
            answers(&choice, with(&[], "see")),
            Some(json!({"q": "see"}))
        );
        assert_eq!(answers(&choice, with(&["A"], "")), Some(json!({"q": "A"})));
        // Whatever the server takes for an empty choice.
        let several = question(json!({"multiSelect": true}));
        assert_eq!(answers(&several, with(&[], "")), Some(json!({"q": ""})));
        // Not in place of what must be picked, nor where only options answer.
        for fields in [
            json!({"multiSelect": true, "minSelections": 1, "required": true}),
            json!({"allowCustomAnswer": false}),
            json!({"allowCustomAnswer": false, "multiSelect": true}),
        ] {
            let asked = question(fields);
            assert_eq!(answers(&asked, with(&[], "")), None, "{asked:?}");
        }
    }

    fn answers(question: &Question, draft: DraftAnswer) -> Option<Value> {
        build_answers(
            std::slice::from_ref(question),
            &BTreeMap::from([(question.id.clone(), draft)]),
        )
        .map(Value::Object)
    }

    #[test]
    fn an_optional_question_may_be_left() {
        // An older server sends no `required`: a choice is asked, as before.
        let asked = question(json!({}));
        assert_eq!(answers(&asked, draft(&[], "")), None);
        let optional = question(json!({"required": false}));
        assert_eq!(answers(&optional, draft(&[], " ")), Some(json!({})));
        assert_eq!(
            answers(&optional, draft(&["B"], "")),
            Some(json!({"q": "B"}))
        );
        // Without options, leaving it is an empty text.
        let text = question(json!({"required": false, "options": []}));
        assert_eq!(answers(&text, draft(&[], "")), Some(json!({"q": ""})));
        let required = question(json!({"required": true, "options": []}));
        assert_eq!(answers(&required, draft(&[], "")), None);
        // One left does not hold back the others.
        let mut other = asked.clone();
        other.id = "other".into();
        let drafts = BTreeMap::from([("other".to_owned(), draft(&["A"], ""))]);
        assert_eq!(
            build_answers(&[optional, other], &drafts).map(Value::Object),
            Some(json!({"other": "A"}))
        );
    }

    #[test]
    fn a_multi_select_asks_for_its_minimum() {
        // On a server that takes nothing checked.
        let question = |fields: Value| Question {
            takes_empty_choice: true,
            ..question(fields)
        };
        let any = question(json!({"multiSelect": true}));
        assert_eq!(answers(&any, draft(&[], "")), Some(json!({"q": []})));
        assert_eq!(
            any.selection_hint().as_deref(),
            Some("Select one or more options.")
        );
        let some = question(json!({"multiSelect": true, "required": true}));
        assert_eq!(answers(&some, draft(&[], "")), None);
        assert_eq!(answers(&some, draft(&["A"], "")), Some(json!({"q": ["A"]})));
        assert_eq!(
            answers(&some, draft(&[], "None")),
            Some(json!({"q": "None"}))
        );

        let two = question(json!({"multiSelect": true, "minSelections": 2}));
        assert_eq!(
            two.selection_hint().as_deref(),
            Some("Select at least 2 options.")
        );
        assert_eq!(answers(&two, draft(&["A"], "")), None);
        assert_eq!(
            answers(&two, draft(&["B", "A"], "")),
            Some(json!({"q": ["B", "A"]}))
        );
        assert_eq!(answers(&two, draft(&[], "")), Some(json!({"q": []})));

        // Text does not stand in for a required minimum.
        let strict = question(json!({"multiSelect": true, "minSelections": 1, "required": true}));
        assert_eq!(answers(&strict, draft(&[], "text")), None);
        assert_eq!(
            answers(&strict, draft(&["A"], "text")),
            Some(json!({"q": ["A"]}))
        );
        // A minimum means nothing for a single choice.
        let single = question(json!({"minSelections": 2}));
        assert_eq!(answers(&single, draft(&["A"], "")), Some(json!({"q": "A"})));
        assert_eq!(single.selection_hint(), None);
    }

    #[test]
    fn typed_text_takes_the_place_of_the_picks() {
        let choice = question(json!({"multiSelect": true}));
        let mut answer = draft(&["A"], "");
        type_answer(&choice, &mut answer, " ".into());
        assert_eq!(answer, draft(&["A"], " "));
        type_answer(&choice, &mut answer, "Neither".into());
        assert_eq!(answer, draft(&[], "Neither"));
        toggle_option(&choice, &mut answer, "B");
        assert_eq!(answer, draft(&["B"], ""));
        // Text to start from is an answer even when erased.
        let literal = question(json!({"initialAnswer": "C"}));
        type_answer(&literal, &mut answer, String::new());
        assert_eq!(answer, draft(&[], ""));
    }

    /// Android asks nothing about its server: its Submit waits for a choice,
    /// as it did before T3 took an empty one.
    #[test]
    fn nothing_checked_is_no_answer_by_default() {
        for fields in [
            json!({"multiSelect": true}),
            json!({"multiSelect": true, "allowCustomAnswer": false}),
            json!({"multiSelect": true, "minSelections": 2}),
            json!({"multiSelect": true, "initialAnswer": "C"}),
        ] {
            let asked = question(fields);
            assert_eq!(resolve_answer(&asked, None), None, "{asked:?}");
            assert_eq!(answers(&asked, draft(&[], "")), None, "{asked:?}");
        }
    }

    #[test]
    fn an_initial_answer_is_taken_as_written() {
        let path = question(json!({"options": [], "initialAnswer": " src/main.rs\n"}));
        let seeded = seed_drafts(std::slice::from_ref(&path));
        assert_eq!(
            build_answers(std::slice::from_ref(&path), &seeded).map(Value::Object),
            Some(json!({"q": " src/main.rs\n"}))
        );
        // Emptied by the user: that is the answer.
        assert_eq!(answers(&path, draft(&[], "")), Some(json!({"q": ""})));
        let choice = question(json!({"initialAnswer": "C"}));
        assert_eq!(answers(&choice, draft(&["A"], "")), Some(json!({"q": "A"})));
        // Not where text is not taken, nor without one.
        let closed = question(json!({"initialAnswer": "C", "allowCustomAnswer": false}));
        assert!(!closed.is_literal());
        assert!(seed_drafts(&[closed, question(json!({}))]).is_empty());
    }

    #[test]
    fn malformed_question_fields_decode_as_absent() {
        let odd = question(json!({"required": "yes", "minSelections": -1,
            "initialAnswer": 3, "multiSelect": "true",
            "options": [{"label": "A", "preview": ["x"]}, {"label": "B", "preview": ""}]}));
        let plain = question(json!({"options": [{"label": "A"}, {"label": "B"}]}));
        assert_eq!(odd, plain);
        // Only a question without an id cannot be answered.
        let partial = parse_questions(&json!([{"id": "q"}, {"question": "Which?"}, null, 3]));
        assert_eq!(partial.len(), 1);
        assert!(partial[0].allow_custom_answer);
        assert_eq!(question(json!({"minSelections": 0})).min_selections, None);
        let shown = question(json!({"options": [{"label": "A", "preview": "+---+\n| A |"}]}));
        assert_eq!(shown.options[0].preview.as_deref(), Some("+---+\n| A |"));
    }

    /// `detail` with its approval's item holding `fields`.
    fn approval(fields: Value) -> PendingApproval {
        let mut detail = detail();
        let mut item = (*detail.turn_items[0]).clone();
        item.data.extend(fields.as_object().unwrap().clone());
        detail.turn_items[0] = std::sync::Arc::new(item);
        derive(&detail).approvals.remove(0)
    }

    fn rows(approval: &PendingApproval) -> Vec<(&str, Option<&str>, &str)> {
        approval
            .push_hooks
            .iter()
            .map(|row| (row.label.as_str(), row.name.as_deref(), row.code.as_str()))
            .collect()
    }

    #[test]
    fn a_push_approval_lists_every_hook() {
        let push = approval(json!({"pushHooks": {"branch": "main",
            "files": [".husky/pre-push", ".git/hooks/pre-push"],
            "commands": [{"name": "audit", "command": "make audit\n&& make sign"}]}}));
        assert_eq!(push.label(), "Push hooks approval");
        assert_eq!(
            rows(&push),
            [
                ("Branch", None, "main"),
                ("Hook file", None, ".husky/pre-push"),
                ("Hook file", None, ".git/hooks/pre-push"),
                ("Configured hook", Some("audit"), "make audit\n&& make sign"),
            ]
        );
    }

    /// What cannot be read is shown as sent: it runs all the same.
    #[test]
    fn unreadable_hooks_are_listed_as_sent() {
        let push = approval(json!({"pushHooks": {"files": ["a", {"path": "b"}],
            "commands": [{"command": "make"}, "lint"], "scripts": ["later"]}}));
        assert_eq!(
            rows(&push),
            [
                ("Branch", None, "unknown"),
                ("Hook file", None, "a"),
                ("Hook file", None, r#"{"path":"b"}"#),
                ("Configured hook", None, r#"{"command":"make"}"#),
                ("Configured hook", None, "lint"),
                ("scripts", None, r#"["later"]"#),
            ]
        );
        // What it does not know beside a hook it can read.
        let more = approval(json!({"pushHooks": {"branch": "main", "commands": [
            {"name": "audit", "command": "make", "cwd": "/srv", "env": {"CI": 1}}]}}));
        assert_eq!(
            rows(&more)[1..],
            [
                ("Configured hook", Some("audit"), "make"),
                ("cwd", Some("audit"), "/srv"),
                ("env", Some("audit"), r#"{"CI":1}"#),
            ]
        );
        let odd = approval(json!({"pushHooks": ["pre-push"]}));
        assert_eq!(rows(&odd), [("Push hooks", None, r#"["pre-push"]"#)]);
        assert_eq!(odd.label(), "Push hooks approval");
        let none = approval(json!({"pushHooks": null}));
        assert!(none.push_hooks.is_empty());
        assert_eq!(none.label(), "File change approval");
    }

    #[test]
    fn an_approval_says_why_and_for_how_long() {
        let asked = approval(
            json!({"reason": "The tests need it", "fullAccessOverride": "ask_rule",
            "options": [
                {"decision": "decline", "label": "Decline"},
                {"decision": "accept", "label": "Approve"},
                {"decision": "acceptAlways", "label": "Always allow Bash", "scope": "project"},
                {"decision": "acceptForSession", "label": "Always allow", "scope": "machine"},
                {"decision": "acceptAlways", "label": "Always allow", "scope": {"in": "org"}},
                {"decision": "accept", "label": "Allow", "scope": null},
                {"decision": "acceptAlways"},
            ]}),
        );
        assert_eq!(asked.reason.as_deref(), Some("The tests need it"));
        assert!(
            asked
                .full_access_explanation()
                .is_some_and(|why| why.contains("an ask rule in the agent's own settings"))
        );
        let labels: Vec<_> = asked.options().into_iter().map(|o| o.label).collect();
        assert_eq!(
            labels,
            [
                "Decline",
                "Approve",
                "Always allow in this project",
                "Always allow (machine)",
                r#"Always allow ({"in":"org"})"#,
                "Allow",
            ]
        );
        let explained =
            |value: &str| approval(json!({"fullAccessOverride": value})).full_access_explanation();
        assert!(explained("provider_check").is_some_and(|why| why.contains("safety checks")));
        assert!(explained("later_cause").is_some_and(|why| why.contains("later_cause")));

        // An older server sends none of it.
        let bare = approval(json!({}));
        assert_eq!((bare.reason, bare.full_access_override), (None, None));
        assert_eq!(bare.options.len(), 0);
        let malformed = approval(json!({"reason": 4, "fullAccessOverride": {}, "options": "x"}));
        assert_eq!(malformed.reason, None);
        assert_eq!(malformed.full_access_explanation(), None);
        assert_eq!(malformed.options().len(), 4);
    }

    #[test]
    fn nothing_beside_an_approvals_text_goes_unseen() {
        let asked = approval(json!({"appName": "Ma\u{200B}il", "options": [
            {"decision": "ac\u{200B}cept", "label": "All\u{202E}ow", "warning": "Sen\u{AD}ds"},
            {"decision": "acceptAlways", "label": "Always", "scope": "o\u{2066}rg"}],
            "pushHooks": {"la\u{200B}ter": "make\u{200B}"}}));
        assert_eq!(asked.app_name.as_deref(), Some("MaU+200Bil"));
        let options = asked.options();
        assert_eq!(options[0].label, "AllU+202Eow");
        assert_eq!(options[0].warning.as_deref(), Some("SenU+00ADds"));
        assert_eq!(options[1].label, "Always (oU+2066rg)");
        // What is sent back stays as it came, and so does what each client
        // names itself, on its colours.
        assert_eq!(options[0].decision, "ac\u{200B}cept");
        assert_eq!(rows(&asked)[1], ("laU+200Bter", None, "make\u{200B}"));
    }

    /// `threadRequests.ts`: a question sent as a message can be put aside
    /// without an answer, whatever its `blocking`, and one that the agent
    /// waits on cannot.
    #[test]
    fn only_a_message_question_can_be_dismissed() {
        let asked = |fields: Value| {
            let mut detail = detail();
            let mut item = (*detail.turn_items[1]).clone();
            item.data.extend(fields.as_object().unwrap().clone());
            detail.turn_items[1] = std::sync::Arc::new(item);
            derive(&detail).user_inputs.remove(0).dismissible
        };
        assert!(asked(json!({"responseMode": "message", "blocking": false})));
        assert!(!asked(json!({"blocking": true})));
        assert!(!asked(json!({})));
    }
}
