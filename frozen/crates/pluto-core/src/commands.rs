//! The commands that start a turn, shared by the clients
//! (`startThreadTurn`, `orchestration.launchThread`).

use serde_json::{Value, json};

/// `startThreadTurn`'s `message.dispatch` for an existing thread. The
/// server resolves how a follow-up reaches a running turn
/// (`serverResolvedCommandContext`): `mode` is `auto`, `steer`, `queue`
/// (`queue_after_active`) or `start` (`start_immediately`, no intent).
pub fn message_dispatch(thread_id: &str, text: &str, model: &Value, mode: &str) -> Value {
    let mut command = json!({
        "type": "message.dispatch",
        "commandId": uuid::Uuid::new_v4().to_string(),
        "createdBy": "user",
        "creationSource": "web",
        "threadId": thread_id,
        "messageId": uuid::Uuid::new_v4().to_string(),
        "text": text,
        "attachments": [],
        "modelSelection": model,
        "dispatchMode": {"type": if mode == "queue" { "queue_after_active" } else { "start_immediately" }},
    });
    if mode != "queue" && mode != "start" {
        command["deliveryIntent"] = json!(mode);
    }
    command
}

/// `orchestration.launchThread`'s input: a new thread with its first
/// message, in the project's root checkout.
pub fn launch_input(
    thread_id: &str,
    project_id: &str,
    title: &str,
    text: &str,
    model: &Value,
    runtime: &str,
    interaction: &str,
) -> Value {
    json!({
        "commandId": uuid::Uuid::new_v4().to_string(),
        "creationSource": "web",
        "threadId": thread_id,
        "projectId": project_id,
        "title": title,
        "generateTitle": true,
        "modelSelection": model,
        "runtimeMode": runtime,
        "interactionMode": if interaction.is_empty() { "default" } else { interaction },
        "workspaceStrategy": {"type": "root"},
        "initialMessage": {
            "messageId": uuid::Uuid::new_v4().to_string(),
            "text": text,
            "attachments": [],
        },
    })
}

/// The items of the list at `pointer`, if there is one.
fn items<'a>(message: &'a mut Value, pointer: &str) -> impl Iterator<Item = &'a mut Value> {
    let list = message.pointer_mut(pointer);
    list.and_then(Value::as_array_mut).into_iter().flatten()
}

/// Names the attachment `old` of `message` by `new`, the id of its copy, there and in what the
/// message's context says of it. The server gives a new thread's files ids of its own, and follows
/// them in the context by what the attachments are named here. `kind` is what the copy is, `image`
/// or `file`: a source tells of the other kind only.
pub fn rename_attachment(message: &mut Value, old: &str, new: &str, kind: &str) {
    for attachment in items(message, "/attachments") {
        if attachment["id"] != old {
            continue;
        }
        attachment["id"] = json!(new);
        if attachment["type"] != kind
            && let Some(fields) = attachment.as_object_mut()
        {
            fields.insert("type".into(), json!(kind));
            fields.remove("source");
        }
    }
    for record in items(message, "/context/records") {
        if record["attachmentId"] == old {
            record["attachmentId"] = json!(new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_takes_the_place_of_its_attachment() {
        let sent = json!({"text": "See", "attachments": [
            {"type": "image", "id": "t-1", "name": "a.png", "source": {"kind": "snap-shot"}},
            {"type": "image", "id": "t-2", "name": "b.svg", "source": {"kind": "snap-shot"}}],
            "context": {"version": 1, "records": [
                {"kind": "image", "id": "c1", "attachmentId": "t-1"},
                {"kind": "terminal", "id": "t-1"},
                {"kind": "file", "id": "c2", "attachmentId": "t-2"}]}});
        let mut message = sent.clone();
        rename_attachment(&mut message, "t-1", "pending-1", "image");
        let mut expected = sent;
        expected["attachments"][0]["id"] = json!("pending-1");
        expected["context"]["records"][0]["attachmentId"] = json!("pending-1");
        assert_eq!(message, expected);
        rename_attachment(&mut message, "t-2", "pending-2", "file");
        expected["attachments"][1] = json!({"type": "file", "id": "pending-2", "name": "b.svg"});
        expected["context"]["records"][2]["attachmentId"] = json!("pending-2");
        assert_eq!(message, expected);
    }

    #[test]
    fn a_message_without_context_or_files_stays_as_it_is() {
        for sent in [
            json!({"text": "Hi"}),
            json!({"attachments": [], "context": null}),
        ] {
            let mut message = sent.clone();
            rename_attachment(&mut message, "t-1", "pending-1", "file");
            assert_eq!(message, sent);
        }
    }
}
