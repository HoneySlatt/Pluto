//! An image is made by Codex, whatever model a chat talks with: where each of its questions goes, from
//! the composer or asked again, before and after one.

use super::again::{ask_again, forked, talks};
use super::refused_versions::{command, edit};
use super::*;

/// The model the chat talks with, and the one that makes images.
fn claude() -> Value {
    json!({"instanceId": "claude", "model": "opus", "options": {"effort": "high"}})
}

fn codex() -> Value {
    json!({"instanceId": "codex", "model": "gpt"})
}

fn two_agents(desk: &mut Desk) {
    let agent = |id: &str, model: &str| {
        json!({"instanceId": id, "driver": id, "displayName": id, "enabled": true,
            "status": "ready", "models": [{"slug": model, "name": model, "isDefault": true}]})
    };
    let providers = json!([agent("codex", "gpt"), agent("claude", "opus")]);
    let config = &mut desk.app().state.config;
    config["providers"] = providers;
    config["environment"]["capabilities"]["inlineMessageContext"] = json!(true);
}

/// `question` asks for an image.
fn image(mut question: Value) -> Value {
    let (text, records) = crate::ui::chat_image::image_message("a red cat", &[]);
    question["text"] = json!(text);
    question["context"] = json!({"version": 1, "records": records});
    question
}

/// The projection of `thread` with `messages`, each run by the model at its place in `models`.
fn run_by(thread: &str, messages: Vec<Value>, models: &[Value]) -> Value {
    let mut talk = talk(thread, messages);
    let runs = talk["runs"].as_array_mut().expect("runs");
    for (run, model) in runs.iter_mut().zip(models) {
        run["modelSelection"] = model.clone();
    }
    talk
}

/// The chat `k` talks with Claude; its second question made an image, which left the chat on Codex.
fn after_an_image() -> Desk {
    let mut chat = titled("k", "chats", "Kitchen");
    chat["modelSelection"] = codex();
    let mut desk = chats(vec![chat]);
    two_agents(&mut desk);
    desk.select("k");
    let mut messages = talks()[..4].to_vec();
    messages[2] = image(messages[2].take());
    let shown = run_by("k", messages, &[claude(), codex()]);
    content(&mut desk, "k", shown);
    desk.steps(3);
    desk.sent();
    desk
}

fn asks_for_an_image(message: &Value) -> bool {
    let records = message["context"]["records"].as_array();
    records.is_some_and(|records| records[0]["kind"] == "image-request")
}

/// What leaves when `words` are sent from the composer.
fn says(desk: &mut Desk, words: &str) -> Value {
    desk.send(words);
    let message = command(desk, "message.dispatch");
    assert_eq!(message["text"], words);
    message
}

#[test]
fn a_question_around_an_image_is_asked_again_to_its_own_model() {
    for edited in [None, Some("other words")] {
        // The first question, by a chat of its own.
        let mut desk = after_an_image();
        match edited {
            None => ask_again(&mut desk, "first answer"),
            Some(words) => {
                edit(&mut desk, "u1", words);
                desk.click("Send");
            }
        }
        let requests = desk.requests().into_iter();
        let mut launches =
            requests.filter(|(_, method, _)| *method == "orchestration.launchThread");
        let (.., launched) = launches.next().expect("a new chat");
        assert_eq!(launched["modelSelection"], claude(), "{edited:?}");

        // The image, with what was asked of it.
        let mut desk = after_an_image();
        match edited {
            None => ask_again(&mut desk, "second answer"),
            Some(words) => {
                edit(&mut desk, "u2", words);
                desk.click("Send");
            }
        }
        let (_, message) = forked(&mut desk);
        assert_eq!(message["modelSelection"], codex(), "{edited:?}");
        assert!(asks_for_an_image(&message), "{message}");
        if let Some(words) = edited {
            assert_eq!(message["text"], words);
        }
    }
}

/// The version goes on as the chat it comes from: its next question is for the chat's own model.
#[test]
fn a_new_version_of_an_image_comes_back_to_the_chats_model() {
    let mut desk = after_an_image();
    ask_again(&mut desk, "second answer");
    let (fork, message) = forked(&mut desk);
    let version = fork["targetThreadId"].as_str().expect("a chat").to_owned();
    assert_eq!(desk.app().selected.as_deref(), Some(version.as_str()));
    let mut made = titled(&version, "chats", "Kitchen");
    made["modelSelection"] = codex();
    list(&mut desk, vec![titled("k", "chats", "Kitchen"), made], &[]);
    two_agents(&mut desk);
    let mut messages = talks()[..4].to_vec();
    messages[2] = image(messages[2].take());
    messages[2]["messageId"] = message["messageId"].clone();
    // A fork holds the run that is its own.
    let mut shown = run_by(&version, messages, &[claude(), codex()]);
    shown["runs"].as_array_mut().expect("runs").remove(0);
    content(&mut desk, &version, shown);
    desk.steps(3);
    desk.sent();
    let next = says(&mut desk, "and now?");
    assert_eq!(next["threadId"], version);
    assert_eq!(next["modelSelection"], claude());
}

/// The composer's next question too, and it says so before: the client may have started again since
/// the image, or another one asked for it.
#[test]
fn the_composer_comes_back_to_the_chats_model() {
    let mut desk = after_an_image();
    let model = |desk: &mut Desk| desk.app().composer_model_json(false);
    assert_eq!(model(&mut desk), claude());
    assert_eq!(
        says(&mut desk, "and now?")["modelSelection"],
        claude(),
        "after an image"
    );

    // An image, then a question before anything of the image shows.
    let mut desk = after_an_image();
    desk.app().toggle_image();
    desk.send("a blue cat");
    let message = command(&mut desk, "message.dispatch");
    assert_eq!(message["modelSelection"], codex());
    assert!(asks_for_an_image(&message));
    assert_eq!(says(&mut desk, "and now?")["modelSelection"], claude());

    // One that the user picks since is the chat's.
    let mut desk = after_an_image();
    let picked = serde_json::from_value(codex()).expect("a model");
    desk.app().composer_selection.insert("k".into(), picked);
    assert_eq!(says(&mut desk, "and now?")["modelSelection"], codex());
}

/// A chat that made only images goes on as a new one starts; one whose last question made none, as
/// it is.
#[test]
fn a_chat_that_talked_with_no_model_goes_on_as_a_new_one() {
    let mut desk = after_an_image();
    let chats = desk.app().state.projects.iter_mut();
    let mut chats = chats.filter(|project| project.id == "chats");
    chats.next().expect("the chats").default_model_selection = Some(claude());
    let messages = vec![
        image(said("k", "r1", "u1", "")),
        said("k", "r1", "a1", "here it is"),
    ];
    content(&mut desk, "k", run_by("k", messages, &[codex()]));
    assert_eq!(desk.app().composer_model_json(false), claude());

    let mut messages = talks();
    messages[0] = image(messages[0].take());
    let models = [codex(), claude(), codex()];
    content(&mut desk, "k", run_by("k", messages, &models));
    assert_eq!(desk.app().composer_model_json(false), codex());
}

/// Without Codex no image is made, again or not: it is said, and the edited text stays.
#[test]
fn an_image_without_codex_is_not_asked_of_another_model() {
    let mut desk = after_an_image();
    let providers = &mut desk.app().state.config["providers"];
    providers[0]["status"] = json!("error");
    edit(&mut desk, "u2", "a green cat");
    desk.click("Send");
    assert!(desk.commands().is_empty());
    let said = desk.app().toasts.titles().join(" ");
    assert!(said.contains("needs Codex"), "{said:?}");
    let kept = desk.app().chat_versions.editing.clone();
    assert_eq!(kept.expect("the editor").1, "a green cat");
}
