//! A project's page: the composer, the project's chats, then its instructions, files and memory, each
//! folded to a line that says what it holds.

use super::*;

/// The page of the project "Cuisine", which holds this many chats.
fn page(count: usize) -> Desk {
    let chat = |n: usize| {
        let mut chat = titled(&format!("c{n}"), "open", &format!("Recipe {n}"));
        chat["latestUserMessageAt"] = json!(format!("2026-12-{:02}T10:00:00Z", 28 - n % 28));
        chat
    };
    let mut desk = chats((0..count).map(chat).collect());
    desk.app().open_project_page("open");
    desk.steps(3);
    desk.sent();
    desk
}

/// The keys of the requests that read the project's folder.
const FILES: &str = "chat-project-files:open";
const INSTRUCTIONS: &str = "chat-file:read:project:/x/chat-projects/o";
const MEMORY: &str = "chat-file:read:memory:/x/chat-projects/o";

/// What the server answers about the project's folder.
fn holds(desk: &mut Desk, instructions: &str, files: &[&str], memories: &[&str]) {
    let read = |key: &str| Route::Rpc(key.to_owned());
    let file = json!({"version": 1, "name": "Cuisine", "instructions": instructions}).to_string();
    desk.receive(Event::Data(read(INSTRUCTIONS), json!({"contents": file})));
    let entry = |name: &&str| json!({"kind": "file", "path": format!("files/{name}")});
    let entries: Vec<Value> = files.iter().map(entry).collect();
    desk.receive(Event::Data(read(FILES), json!({"entries": entries})));
    let memory = |text: &&str| json!({"id": text, "text": text});
    let memories: Vec<Value> = memories.iter().map(memory).collect();
    let file = json!({"version": 1, "memories": memories}).to_string();
    desk.receive(Event::Data(read(MEMORY), json!({"contents": file})));
}

/// The top of the text `wanted` right of the sidebar.
fn top(desk: &Desk, wanted: &str) -> Option<f32> {
    let texts = desk.texts();
    let mut found = texts
        .iter()
        .filter(|(text, rect)| text == wanted && rect.left() > 260.0);
    found.next().map(|(_, rect)| rect.top())
}

fn at(desk: &Desk, wanted: &str) -> f32 {
    top(desk, wanted).unwrap_or_else(|| panic!("{wanted:?} is not shown: {:?}", desk.texts()))
}

/// What the line of the card `title` reads beside it.
fn line(desk: &Desk, title: &str) -> String {
    let middle = |rect: egui::Rect| rect.center().y;
    let texts = desk.texts();
    let of = |(text, rect): &&(String, egui::Rect)| text == title && rect.left() > 260.0;
    let heading = texts.iter().find(of);
    let heading = heading
        .unwrap_or_else(|| panic!("{title:?} is not shown: {texts:?}"))
        .1;
    let beside = texts.iter().find(|(_, rect)| {
        rect.left() > heading.right() && (middle(*rect) - middle(heading)).abs() < 4.0
    });
    beside.map(|(text, _)| text.clone()).unwrap_or_default()
}

fn fold(desk: &mut Desk, title: &str) {
    let texts = desk.texts();
    let heading = texts
        .iter()
        .find(|(text, rect)| text == title && rect.left() > 260.0);
    let at = heading.expect("the card").1.center();
    desk.click_at(at);
}

/// Types `more` at the end of the instructions `text`, in their open card.
fn write_after(desk: &mut Desk, text: &str, more: &str) {
    let texts = desk.texts();
    let shown = texts.iter().find(|(shown, _)| shown == text);
    let end = shown.expect("the instructions").1.right_center();
    desk.click_at(end);
    desk.harness.event(egui::Event::Text(more.into()));
    desk.steps(2);
}

#[test]
fn a_project_opens_on_its_chats() {
    let mut desk = page(2);
    assert_eq!(line(&desk, "Memory"), "Loading…");
    holds(
        &mut desk,
        "Answer in French.\nCite the files.",
        &["menu.pdf", "bill.txt"],
        &["No garlic", "Two guests"],
    );
    let order = [
        "Chats",
        "Recipe 0",
        "Recipe 1",
        "Instructions",
        "Files",
        "Memory",
    ];
    let tops = order.map(|text| at(&desk, text));
    assert!(tops.is_sorted(), "{order:?} at {tops:?}");
    let composer = desk.app().composer_rect.expect("a composer");
    assert!(composer.top() < tops[0]);
    // Each card is one line, which says what it holds.
    assert_eq!(
        line(&desk, "Instructions"),
        "Answer in French. Cite the files."
    );
    assert_eq!(line(&desk, "Files"), "2 files: menu.pdf, bill.txt");
    assert_eq!(line(&desk, "Memory"), "2 memories");
    for hidden in ["Save", "Add files", "Delete all", "No garlic"] {
        assert_eq!(top(&desk, hidden), None, "{hidden}");
    }
    assert!(tops[5] - tops[3] < 130.0, "{tops:?}");
    desk.picture("project-page");
}

#[test]
fn a_card_opens_and_folds_where_it_is() {
    let mut desk = page(1);
    holds(
        &mut desk,
        "Answer in French.",
        &["menu.pdf"],
        &["No garlic"],
    );
    for (title, inside) in [
        ("Instructions", "Save"),
        ("Files", "Add files"),
        ("Memory", "No garlic"),
    ] {
        let before = at(&desk, title);
        fold(&mut desk, title);
        assert!(top(&desk, inside).is_some(), "{title}: {:?}", desk.texts());
        assert!((at(&desk, title) - before).abs() < 6.0, "{title}");
        fold(&mut desk, title);
        assert_eq!(top(&desk, inside), None, "{title}");
    }
    // The keyboard opens one too, and its name says what it is.
    let card = desk.harness.get_by_label("Files, 1 file: menu.pdf");
    card.focus();
    desk.steps(1);
    desk.key(egui::Key::Enter, NONE);
    assert!(top(&desk, "Add files").is_some());
    // Left and opened again, the page is as it was.
    desk.select("a");
    desk.app().open_project_page("open");
    desk.steps(3);
    assert!(top(&desk, "Add files").is_some());
    desk.picture("project-page-open");
}

#[test]
fn an_empty_project_says_so() {
    let mut desk = page(0);
    holds(&mut desk, "", &[], &[]);
    for (title, wanted) in [
        ("Instructions", "None yet"),
        ("Files", "None yet"),
        ("Memory", "None yet"),
    ] {
        assert_eq!(line(&desk, title), wanted, "{title}");
    }
    assert!(at(&desk, "The chats you start here will appear here.") < at(&desk, "Instructions"));
}

/// Instructions being written stay, folded or not, and when the page is read again.
#[test]
fn instructions_not_saved_are_never_lost() {
    let mut desk = page(1);
    holds(&mut desk, "Answer in French.", &[], &[]);
    fold(&mut desk, "Instructions");
    write_after(&mut desk, "Answer in French.", " Briefly.");
    assert!(
        desk.shows("Answer in French. Briefly."),
        "{:?}",
        desk.texts()
    );
    fold(&mut desk, "Instructions");
    assert_eq!(line(&desk, "Instructions"), "Unsaved changes");
    desk.select("a");
    desk.app().open_project_page("open");
    desk.steps(3);
    holds(&mut desk, "Answer in French.", &[], &[]);
    fold(&mut desk, "Instructions");
    assert!(
        desk.shows("Answer in French. Briefly."),
        "{:?}",
        desk.texts()
    );
    // Saved, they are what the next reading gives.
    desk.click("Save");
    holds(&mut desk, "Answer in French.", &[], &[]);
    let sent = desk.requests();
    let mut saved = sent
        .iter()
        .filter(|(.., payload)| payload["contents"].is_string());
    let (key, _, file) = saved.next_back().unwrap_or_else(|| panic!("{sent:?}"));
    let file = file["contents"].as_str();
    assert!(
        file.is_some_and(|file| file.contains("Briefly.")),
        "{sent:?}"
    );
    desk.receive(Event::Data(Route::Rpc(key.clone()), json!({})));
    desk.app().open_project_page("open");
    desk.steps(3);
    holds(&mut desk, "Answer in English.", &[], &[]);
    assert!(desk.shows("Answer in English."), "{:?}", desk.texts());
}

/// Without a server the page is what was known of it, and says nothing is missing.
#[test]
fn a_page_opened_without_a_server_keeps_what_it_knew() {
    let mut desk = page(1);
    holds(
        &mut desk,
        "Answer in French.",
        &["menu.pdf"],
        &["No garlic"],
    );
    desk.select("a");
    desk.receive(Event::Disconnected("gone".into()));
    desk.app().open_project_page("open");
    desk.steps(3);
    assert_eq!(line(&desk, "Instructions"), "Answer in French.");
    assert_eq!(line(&desk, "Files"), "1 file: menu.pdf");
    assert_eq!(line(&desk, "Memory"), "1 memory");
}

/// Folded, a card says what of it could not be read or saved; open, it has what repairs that.
#[test]
fn a_folded_card_says_what_went_wrong() {
    use crate::ui::memory_settings::MemoryScope;
    let mut desk = page(1);
    let read = |key: &str, held: &str| {
        let held = json!({"contents": held, "byteLength": held.len()});
        Event::Data(Route::Rpc(key.into()), held)
    };
    desk.receive(read(INSTRUCTIONS, "{\"vers"));
    desk.receive(Event::Failed(Route::Rpc(MEMORY.into()), "Too busy.".into()));
    let damaged = line(&desk, "Instructions");
    assert!(
        damaged.starts_with("Could not be read: .pluto/project.json is damaged"),
        "{damaged:?}"
    );
    assert_eq!(line(&desk, "Memory"), "Could not be read: Too busy.");
    for (card, over) in [("Instructions", 1), ("Memory", 0)] {
        assert!(!desk.shows("Try again"), "{:?}", desk.texts());
        fold(&mut desk, card);
        let texts = desk.texts();
        let shown = |wanted: &str| texts.iter().filter(|(text, _)| text == wanted).count();
        assert_eq!(shown("Try again"), 1, "{card}: {texts:?}");
        assert_eq!(shown("Start over"), over, "{card}: {texts:?}");
        desk.picture(&format!("project-page-unread-{card}"));
        let heading = desk.harness.get_by_label(&format!("Fold {card}")).rect();
        desk.click_at(heading.center());
    }
    // Read, the instructions refuse a change, and so does the memory.
    desk.app().open_project_page("open");
    holds(&mut desk, "Answer in French.", &[], &["No garlic"]);
    fold(&mut desk, "Instructions");
    write_after(&mut desk, "Answer in French.", " Briefly.");
    fold(&mut desk, "Instructions");
    assert_eq!(line(&desk, "Instructions"), "Unsaved changes");
    let scope = MemoryScope::Project("open".into());
    desk.app().edit_memory(scope, "No garlic", "No onions");
    desk.steps(2);
    desk.click("Save");
    desk.receive(Event::Failed(Route::Rpc(MEMORY.into()), "Too busy.".into()));
    assert_eq!(
        line(&desk, "Memory"),
        "1 not saved. Could not be read: Too busy."
    );
    desk.app().open_project_page("open");
    holds(&mut desk, "Answer in French.", &[], &["No garlic"]);
    assert_eq!(line(&desk, "Memory"), "1 memory, 1 not saved");
}

/// What the client asks the server about the folder of "Cuisine".
fn reads(desk: &mut Desk) -> Vec<String> {
    let asked = desk.requests().into_iter().map(|(key, ..)| key);
    let kinds = [FILES, INSTRUCTIONS, MEMORY];
    let mut reads: Vec<String> = asked.filter(|key| kinds.contains(&key.as_str())).collect();
    reads.sort_unstable();
    reads
}

/// Opened first without a server, or read as the connection dropped, a page is read once it is back.
#[test]
fn a_page_is_read_when_the_connection_is_back() {
    for lost_while_reading in [false, true] {
        let mut desk = chats(vec![titled("c", "open", "Recipe")]);
        if lost_while_reading {
            desk.app().open_project_page("open");
            desk.steps(2);
            desk.sent();
            desk.receive(Event::Disconnected("gone".into()));
        } else {
            desk.receive(Event::Disconnected("gone".into()));
            desk.app().open_project_page("open");
        }
        desk.steps(3);
        assert_eq!(line(&desk, "Files"), "Loading…");
        // It is not the reader's to fix.
        assert!(!desk.shows("Could not update the project"));
        assert_eq!(desk.app().toasts.titles(), Vec::<&str>::new());
        desk.connect();
        desk.steps(3);
        let asked = reads(&mut desk);
        assert_eq!(asked.len(), 3, "{lost_while_reading}: {asked:?}");
        holds(&mut desk, "In French.", &["menu.pdf"], &["No garlic"]);
        assert_eq!(line(&desk, "Files"), "1 file: menu.pdf");
        assert_eq!(line(&desk, "Instructions"), "In French.");
        assert_eq!(line(&desk, "Memory"), "1 memory");
        // Once: nothing asks again while the page shows.
        desk.steps(10);
        assert_eq!(reads(&mut desk), Vec::<String>::new());
    }
}

/// Written while it was away, instructions are not replaced by those read again.
#[test]
fn instructions_written_without_a_server_are_kept() {
    let mut desk = page(1);
    holds(&mut desk, "Answer in French.", &[], &[]);
    fold(&mut desk, "Instructions");
    desk.receive(Event::Disconnected("gone".into()));
    write_after(&mut desk, "Answer in French.", " Briefly.");
    desk.connect();
    desk.steps(3);
    assert_eq!(reads(&mut desk).len(), 3);
    holds(&mut desk, "Answer in French.", &[], &[]);
    let texts = desk.texts();
    assert!(desk.shows("Answer in French. Briefly."), "{texts:?}");
}

/// Going down the page by the keyboard, each of its controls comes into view.
#[test]
fn what_the_keyboard_comes_to_is_in_view() {
    let mut desk = page(30);
    holds(&mut desk, "Answer in French.", &["menu.pdf"], &[]);
    desk.click("Show all 30 chats");
    let window = desk.harness.ctx.content_rect();
    let composer = desk.app().composer_rect.expect("a composer").bottom();
    for name in [
        "Memory, None yet",
        "Files, 1 file: menu.pdf",
        "Instructions, Answer in French.",
        "Recipe 0",
        "Recipe 29",
    ] {
        desk.harness.get_by_label(name).focus();
        desk.steps(3);
        let at = desk.harness.get_by_label(name).rect();
        let shown = at.top() >= composer && at.bottom() <= window.bottom();
        assert!(shown, "{name} at {at:?} in {window:?}, under {composer}");
    }
    // So does the line that lists them all.
    let mut desk = page(30);
    holds(&mut desk, "Answer in French.", &["menu.pdf"], &[]);
    for card in ["Files", "Instructions"] {
        fold(&mut desk, card);
    }
    desk.harness.get_by_label("Memory, None yet").focus();
    desk.steps(3);
    let all = "Show all 30 chats";
    desk.harness.get_by_label(all).focus();
    desk.steps(3);
    let at = desk.harness.get_by_label(all).rect();
    assert!(at.top() >= composer, "{at:?} under {composer}");
}

/// However many chats a project holds, the cards stay within reach.
#[test]
fn many_chats_leave_the_cards_within_reach() {
    let mut desk = page(60);
    holds(&mut desk, "Answer in French.", &[], &[]);
    assert!(at(&desk, "Instructions") - at(&desk, "Chats") < 500.0);
    assert_eq!(top(&desk, "Recipe 27"), None);
    desk.click("Show all 60 chats");
    let texts = desk.texts();
    let listed = texts
        .iter()
        .filter(|(text, rect)| text.starts_with("Recipe") && rect.left() > 260.0);
    assert!(listed.count() > 10, "{texts:?}");
}
