//! What each choice of a question would give, read as Markdown under its row.

use super::*;
use crate::ui::attachments::media_state;
use crate::ui::question_previews;

fn choices(previews: &[&str]) -> Value {
    let options = previews.iter().enumerate();
    let options: Vec<Value> = options
        .map(|(index, preview)| json!({"label": format!("Choice {index}"), "preview": preview}))
        .collect();
    json!([{"id": "look", "header": "Look", "question": "Which one?", "options": options}])
}

fn asking(previews: &[&str]) -> Scene {
    let mut scene = Scene::new(json!([]), json!([]));
    scene.ask(choices(previews));
    scene
}

/// Where `wanted` was drawn.
#[track_caller]
fn at(scene: &Scene, wanted: &str) -> egui::Rect {
    let found = scene.texts().into_iter().find(|(text, _)| text == wanted);
    found
        .unwrap_or_else(|| panic!("{wanted:?} is not shown: {:?}", scene.texts()))
        .1
}

/// The frame drawn asked for no other, but the caret's and the drafts'.
fn rests(scene: &Scene) -> bool {
    let causes = scene.harness.ctx.repaint_causes();
    let ours = |file: &str| {
        ["question_previews", "in_view", "markdown"]
            .iter()
            .any(|f| file.contains(f))
    };
    !causes.iter().any(|cause| ours(cause.file))
}

#[test]
fn a_preview_is_read_as_markdown() {
    let mut scene = asking(&[
        "# Plan\n\n**bold** and `code`\nnext line",
        "<!-- nothing to see -->",
        "| Before | After |\n|---|---|\n| one | two |",
    ]);
    for (raw, read) in [
        ("# Plan", "Plan"),
        ("**bold**", "bold and"),
        ("|---|", "Before"),
    ] {
        assert!(scene.shows(read), "{read}: {:?}", scene.texts());
        assert!(!scene.shows(raw), "{raw}: {:?}", scene.texts());
    }
    // Each stands between its choice and the next one, in the banner sized for them.
    let tops = ["Choice 0", "Plan", "Choice 1", "Choice 2", "two"];
    let tops = tops.map(|text| at(&scene, text).top());
    assert!(tops.is_sorted(), "{tops:?}");
    let composer = scene.app().composer_rect.unwrap();
    assert!(at(&scene, "two").bottom() < composer.top());
    assert!(scene.app().request_scroll.is_none());
    // What would not show takes no room.
    assert!(tops[3] - tops[2] < 45.0, "{tops:?}");
    assert!(rests(&scene));
}

/// An agent wrote it, and the user read none of it yet.
#[test]
fn a_preview_does_nothing_by_itself() {
    let mut scene = asking(&[
        "![one](https://evil.example/track.png) ![two](/fixture/demo/shot.png)\n\n\
         [the key](/home/someone/.ssh/id_ed25519) src/main.rs:10\n\n[site](https://example.com/a)",
        "nothing",
    ]);
    let asked = scene.requests();
    assert!(asked.is_empty(), "{asked:?}");
    assert!(media_state("md-direct:https://evil.example/track.png").is_none());
    assert!(scene.shows("Load image from evil.example · one"));
    // A picture of the server's machine is not even looked for.
    assert!(
        scene.shows("Image unavailable · two"),
        "{:?}",
        scene.texts()
    );
    // A path is a path, not a file to open.
    for path in ["the key", "src/main.rs:10"] {
        let shown = scene.texts();
        let (_, line) = shown.iter().find(|(text, _)| text.contains(path)).unwrap();
        let line = *line;
        for step in 1..20 {
            let x = egui::lerp(line.x_range(), step as f32 / 20.0);
            scene.click_at(egui::pos2(x, line.center().y));
        }
    }
    assert!(scene.requests().is_empty());
    assert!(scene.app().prs.browsed.is_empty());

    // A link opens on a click, which picks no choice.
    let link = at(&scene, "site");
    scene.click_at(link.center());
    assert_eq!(scene.app().prs.browsed, ["https://example.com/a"]);
    assert!(scene.app().question_advance.is_none());
    assert!(scene.commands().is_empty());
}

#[test]
fn a_huge_preview_stays_bounded() {
    let huge = "a line of a very long preview\n\n".repeat(60_000);
    let mut scene = asking(&[&huge, "short"]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !scene.shows("a line of a very long preview") {
        assert!(std::time::Instant::now() < deadline, "{:?}", scene.texts());
        std::thread::sleep(std::time::Duration::from_millis(5));
        scene.harness.run_steps(1);
    }
    scene.harness.run_steps(6);
    // The banner has its limit and scrolls; what is out of view is not laid out.
    let body = scene.app().request_scroll.expect("it scrolls");
    assert!(body.height() <= 384.0, "{body:?}");
    let drawn = scene.texts();
    let lines = drawn.iter().filter(|(text, _)| text.contains("a line of"));
    assert!(lines.count() < 100);
    assert!(rests(&scene));

    // A choice out of view is picked by its key, and goes a moment later.
    let digit = egui::Key::Num2;
    scene
        .harness
        .key_press_modifiers(egui::Modifiers::ALT, digit);
    scene.harness.run_steps(2);
    std::thread::sleep(std::time::Duration::from_millis(210));
    scene.harness.run_steps(3);
    let sent = scene.commands();
    assert_eq!(sent[0]["answers"], json!({"look": "Choice 1"}));
}

/// An agent's text can be long: none is held once its question is off the screen.
#[test]
fn previews_go_with_the_last_question() {
    let held = |scene: &Scene| question_previews::held(&scene.harness.ctx);
    let mut scene = asking(&["**first**", "second"]);
    assert_eq!(held(&scene), 2);
    scene.app().settings_page = Some(0);
    scene.harness.run_steps(2);
    assert_eq!(held(&scene), 0);
    scene.app().settings_page = None;
    scene.harness.run_steps(3);
    assert!(scene.shows("first"));
    assert_eq!(held(&scene), 2);

    // In the frame that shows it no more: nothing asks for another one.
    let ended = json!({"kind": "event", "sequence": scene.sequence + 1, "event":
        {"type": "runtime-request.updated", "threadId": "t", "occurredAt": AT,
            "payload": question_is("resolved")}});
    let event = Event::Data(Route::Thread("t".into()), ended);
    scene.events.send(event).unwrap();
    while scene.shows("first") {
        scene.harness.run_steps(1);
    }
    assert_eq!(held(&scene), 0);
}

/// The next question starts from its own preview, and one that changes is read again.
#[test]
fn a_preview_follows_its_question() {
    let mut scene = asking(&["**first**\n\nlong\n\nlonger", "second"]);
    let tall = at(&scene, "Choice 1").top() - at(&scene, "Choice 0").top();
    scene.update("turn-item.updated", asked(choices(&["*other*", "second"])));
    assert!(scene.shows("other") && !scene.shows("first"));
    let short = at(&scene, "Choice 1").top() - at(&scene, "Choice 0").top();
    assert!(short + 40.0 < tall, "{short} {tall}");
}
