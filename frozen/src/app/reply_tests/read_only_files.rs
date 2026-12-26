//! A file that a link takes out of the project: the server shows it and refuses every write.

use super::*;

const KEY: &str = "/fixture/demo\0notes.md";

/// The file `notes.md` in the panel, as the server read it.
fn opened(read_only: bool, rendered: bool) -> Desk {
    let mut desk = Desk::new();
    let mut read = json!({"relativePath": "notes.md", "contents": "- [ ] water the plants\n",
        "byteLength": 23, "truncated": false});
    if read_only {
        read["readOnly"] = json!(true);
    }
    desk.app().files.reads.insert(KEY.into(), Ok(read));
    desk.app().files.render_markdown = rendered;
    desk.app().open_file("notes.md".into());
    desk.steps(5);
    desk.sent();
    desk
}

#[test]
fn a_read_only_file_opens_no_editor() {
    for (read_only, editor) in [(false, true), (true, false)] {
        let mut desk = opened(read_only, false);
        desk.click("- [ ] water the plants");
        assert_eq!(desk.app().edits.editing(KEY), editor, "{read_only}");
    }
}

/// Nor do the boxes of its list take a click.
#[test]
fn a_read_only_files_tasks_cannot_be_ticked() {
    for (read_only, saved) in [(false, 1), (true, 0)] {
        let mut desk = opened(read_only, true);
        let words = desk.texts();
        let (_, line) = words
            .iter()
            .find(|(text, _)| text.contains("water the plants"))
            .unwrap_or_else(|| panic!("{words:?}"));
        let at = egui::pos2(line.left() + 6.0, line.top() + 9.0);
        desk.click_at(at);
        let writes = desk.requests().into_iter();
        let writes = writes.filter(|(_, method, _)| *method == "projects.writeFile");
        assert_eq!(writes.count(), saved, "{read_only}");
    }
}
