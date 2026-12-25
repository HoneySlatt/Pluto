//! What an agent asks, from the narrowest window to the widest.

use super::*;

struct Shot {
    name: &'static str,
    open: fn() -> Scene,
    /// Texts that are whole in the window at every width.
    whole: &'static [&'static str],
}

fn approvals() -> Scene {
    approval_replies::waiting(&json!({"type": "live", "providerSessionId": "s",
        "supportsFeedback": true}))
}

fn outcomes() -> Scene {
    let ends = ["linked", "declined", "cancelled", "from_the_future"];
    let mut items: Vec<Value> = ends.iter().map(|end| link(end)).collect();
    items[0]["linkedLabel"] = json!("Studio");
    items[0]["linkedAccess"] = json!("full-access");
    items.push(item(
        "secret_request",
        json!({"label": "Mail account", "secretStatus": "saved"}),
    ));
    items.push(item(
        "handoff_request",
        json!({"label": "Studio", "handoffStatus": "accepted", "acceptedLabel": "Studio"}),
    ));
    for (at, item) in items.iter_mut().enumerate() {
        item["id"] = json!(format!("i{at}"));
        item["ordinal"] = json!(at);
        item["status"] = json!("completed");
    }
    Scene::new(json!(items), json!([]))
}

fn previews() -> Scene {
    let mut scene = Scene::new(json!([]), json!([]));
    let table = "| Before | After |\n|---|---|\n| one | two |";
    let options = json!([{"label": "A table", "preview": table},
        {"label": "Words", "description": "Said in a line", "preview":
            "**Bold** and `code`, then a long line that goes on past the edge of any narrow window"},
        {"label": "Nothing to see"}]);
    scene.ask(
        json!([{"id": "look", "header": "Look", "question": "Which one?", "options": options}]),
    );
    scene
}

const SHOTS: [Shot; 7] = [
    Shot {
        name: "approval",
        open: approvals,
        whole: &["Decline"],
    },
    Shot {
        name: "outcomes",
        open: outcomes,
        whole: &["Linked Studio · Full access"],
    },
    Shot {
        name: "previews",
        open: previews,
        whole: &["Which one?", "A table", "Before", "After"],
    },
    Shot {
        name: "stopping",
        open: || force_stop::running(false),
        whole: &["Stopping"],
    },
    Shot {
        name: "ignored",
        open: || force_stop::running(true),
        whole: &["Agent not responding to Stop", "Force stop"],
    },
    Shot {
        name: "force-stop",
        open: force_stop::asked,
        whole: &["Agent not responding to Stop", "Cancel"],
    },
    Shot {
        name: "force-stop-many",
        open: force_stop::asked_of_many,
        whole: &["Agent not responding to Stop", "Cancel"],
    },
];

#[test]
fn each_state_fits_every_width() {
    let folder = std::env::var("PLUTO_PANEL_SNAPSHOT_DIR").ok();
    for shot in &SHOTS {
        for width in [360.0, 720.0, 1440.0] {
            let mut scene = (shot.open)();
            scene.harness.set_size(egui::vec2(width, 800.0));
            scene.harness.event(egui::Event::PointerGone);
            scene.harness.run_steps(4);
            let at = format!("{} at {width}", shot.name);
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 800.0));
            for wanted in shot.whole {
                let texts = scene.texts();
                let whole = texts
                    .iter()
                    .any(|(text, rect)| text == wanted && window.contains_rect(*rect));
                assert!(whole, "{at}: {wanted}: {texts:?}");
            }
            if let Some(folder) = &folder {
                let picture = scene.harness.render().expect("the picture");
                let file = std::path::Path::new(folder).join(format!("{}-{width}.png", shot.name));
                picture.save(file).expect("the file");
            }
        }
    }
}

/// Which of the approvals it is stays whole beside a title that has no room for its words.
#[test]
fn an_approvals_title_leaves_its_count_apart() {
    for width in [360.0, 420.0, 720.0] {
        let mut scene = approvals();
        scene.harness.set_size(egui::vec2(width, 800.0));
        scene.harness.run_steps(4);
        let texts = scene.texts();
        let place = |wanted: &dyn Fn(&str) -> bool| {
            let found = texts.iter().rev().find(|(text, _)| wanted(text));
            found.unwrap_or_else(|| panic!("{width}: {texts:?}")).1
        };
        let count = place(&|text| text == "1/2");
        let title = place(&|text| text.starts_with("Command") || text == "\u{2026}");
        assert!(
            title.right() <= count.left(),
            "{width}: {title:?} {count:?}"
        );
    }
}
