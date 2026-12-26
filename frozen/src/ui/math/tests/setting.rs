//! "Render math", in Settings → Appearance: this device's, and off until someone turns it on. Its
//! twin for chats is on until someone turns it off.

use eframe::egui::{Key, Vec2};
use serde_json::json;

use crate::ui::settings::load_client_settings;
use crate::ui::settings_parts::testing::Client;
use crate::ui::settings_search::search;
use crate::ui::typography::APPEARANCE_PAGE;

const NAME: &str = "Render math";
const IN_CHATS: &str = "Render math in chats";
const DESCRIPTION: &str = "Typeset LaTeX math, such as $x^2$ or \\[x^2\\], in the messages and Markdown previews of code threads. The composer keeps TeX source editable.";

fn page(width: f32) -> Client {
    // Whatever the client asks for, under any key.
    let mut client = Client::new("", Vec2::new(width, 1_400.0), None);
    client.open(APPEARANCE_PAGE);
    client.steps(3);
    client.sent();
    client
}

fn on(client: &mut Client) -> bool {
    client.app().renders_math()
}

#[test]
fn it_is_off_then_what_the_owner_chose() {
    let mut client = page(1440.0);
    assert!(!on(&mut client));
    assert!(client.shows(NAME) && client.mentions(DESCRIPTION));
    client.click_named(NAME);
    assert!(on(&mut client));
    // The keyboard reaches it too.
    for _ in 0..200 {
        if client.focused().as_deref() == Some(NAME) {
            break;
        }
        client.press(Key::Tab);
    }
    client.press(Key::Space);
    assert!(!on(&mut client));
    client.press(Key::Space);
    assert!(on(&mut client));
    // Only this device's: another server finds it as it is, and none hears of it.
    client.lose_connection();
    client.reconnect();
    assert!(on(&mut client));
    let sent = format!("{:?}", client.sent());
    assert!(!sent.contains("mathRendering"), "{sent}");
    assert!(client.commands().is_empty());
    client
        .app()
        .apply_general("math-rendering", crate::ui::settings::RowAction::Reset);
    assert!(!on(&mut client));
}

#[test]
fn it_is_kept_with_the_settings_of_the_device() {
    let folder = std::env::temp_dir().join(format!("pluto-math-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("client-settings.json");
    let mut client = page(1440.0);
    client.app().client_settings_path = Some(path.clone());
    client.click_named(NAME);
    let late = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while load_client_settings(Some(&path))["mathRenderingEnabled"] != true {
        assert!(std::time::Instant::now() < late, "never saved");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // What is no answer to the question is no yes.
    for (saved, wanted) in [
        (json!({"mathRenderingEnabled": true}), true),
        (json!({"mathRenderingEnabled": false}), false),
        (json!({"mathRenderingEnabled": "true"}), false),
        (json!({}), false),
    ] {
        std::fs::write(&path, saved.to_string()).unwrap();
        client.app().client_settings = load_client_settings(Some(&path));
        assert_eq!(on(&mut client), wanted, "{saved}");
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn it_is_found_by_its_name_and_by_latex() {
    for query in ["render math", "latex", "katex equations", "formulas"] {
        let found = search(query, false);
        assert_eq!(found[0].title, NAME, "{query}");
        assert_eq!(found[0].target, "math-rendering");
        assert_eq!(found[0].page, APPEARANCE_PAGE);
    }
}

#[test]
fn chats_have_a_line_of_their_own() {
    let mut client = page(1440.0);
    let chosen = |client: &mut Client| {
        let app = client.app();
        ["mathRenderingEnabled", "chatMathRenderingEnabled"].map(|key| app.client_setting(key))
    };
    assert_eq!(chosen(&mut client), [false, true]);
    client.click_named(IN_CHATS);
    assert_eq!(chosen(&mut client), [false, false]);
    client.click_named(NAME);
    assert_eq!(chosen(&mut client), [true, false]);
    client
        .app()
        .apply_general("chat-math-rendering", crate::ui::settings::RowAction::Reset);
    assert_eq!(chosen(&mut client), [true, true]);
    let found = search("render math in chats", false);
    assert_eq!(found[0].title, IN_CHATS);
    assert_eq!(found[0].target, "chat-math-rendering");
    assert_eq!(found[0].page, APPEARANCE_PAGE);
    // Whoever looks for formulas sees both.
    let found = search("latex", false);
    let titles: Vec<&str> = found
        .iter()
        .take(2)
        .map(|item| item.title.as_str())
        .collect();
    assert_eq!(titles, [NAME, IN_CHATS]);
}

/// Down to the narrowest window that the client takes, at the largest interface size.
#[test]
fn its_row_holds_at_any_width() {
    for width in [1440.0, 720.0, 576.0] {
        let mut client = page(width);
        client.click_named(NAME);
        client.picture("math-setting");
        let switch = client.named(NAME).rect();
        assert!(switch.left() >= 0.0 && switch.right() <= width, "{width}");
        let texts = client.texts();
        let (_, words) = texts.iter().find(|(text, _)| text == DESCRIPTION).unwrap();
        assert!(
            words.right() <= width && !words.intersects(switch),
            "{width}"
        );
    }
}
