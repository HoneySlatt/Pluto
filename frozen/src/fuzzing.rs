//! What fuzzing calls in the desktop client, and the replay of what it found
//! ([ADR-0048](../docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)).
//!
//! Compiled under the `fuzzing` feature, which the targets in `fuzz/` turn on, and in tests.
//! Each `pub fn` taking `&[u8]` is a target's entry point: it reads the fuzzer's bytes as the
//! arguments the client's text functions take ([`pluto_core::fuzzing::Input`]), calls them as
//! their callers do, and checks what must hold. A panic is a finding. A function private to its
//! module is reached through that module's own `fuzz`.

use pluto_core::fuzzing::{Input, boundary};

use crate::ui;

/// The composer's prompt: its chips, mentions, citations, context references, the editor's
/// keys, a recalled message, a `pluto://` link and the command menu's trigger.
pub fn prompt(data: &[u8]) {
    let mut input = Input::new(data);
    let (first, second, third) = (input.number(), input.number(), input.number());
    let [prompt, other] = <[String; 2]>::try_from(input.texts(2)).unwrap();

    ui::cite::fuzz(&prompt, first);
    ui::prompt_editor::fuzz(&prompt, first, second, third);

    let _ = ui::citations::collect(&prompt);
    let _ = ui::citations::to_plain_text(&prompt);
    let _ = ui::citations::parse_href(&prompt);
    let from = boundary(&prompt, first);
    if let Some((start, end)) = ui::citations::find_quote(&prompt, &other, from) {
        assert!(start <= end && end <= prompt.len(), "{start}..{end}");
        let _ = ui::citations::create_selector(&prompt, start, end);
    }
    let _ = ui::mentions::collect(&prompt);
    let _ = ui::mentions::collect_skills(&prompt);
    let _ = ui::prompt_history::recallable_prompt(&prompt);
    let _ = ui::prompt_history::replace_context_references(&prompt, |label, _| label.to_owned());
    let _ = ui::prompt_links::parse(&prompt);
    let _ = ui::prompt_links::plain_prompt(&prompt);
    let _ = ui::prompt_links::sanitize(&prompt);
    let caret = first % (prompt.chars().count() + 1);
    let _ = ui::command_menu::detect_trigger(&prompt, caret);
    let _ = ui::command_menu::title_case(&other);
    let _ = ui::command_menu::file_link(&other);
}

/// An answer: its markdown, its HTML, the links and inline code in it, a proposed plan.
pub fn answer(data: &[u8]) {
    let mut input = Input::new(data);
    let line_breaks = input.number() % 2 == 1;
    let [text, query] = <[String; 2]>::try_from(input.texts(2)).unwrap();

    ui::markdown::fuzz(&text, &query, line_breaks);
    let _ = ui::md_html::decode_entities(&text);
    let _ = ui::md_html::tokens(&text);
    let _ = ui::md_html::safe_href(&query);
    let _ = ui::md_links::inline_code_candidate(&query);
    let _ = ui::md_links::parse_file_link(&query);
    let _ = ui::md_links::external_host(&query);
    let _ = ui::plan_card::proposed_plan_title(&text);
    let _ = ui::plan_card::strip_displayed_plan_markdown(&text);
    let _ = ui::plan_card::collapsed_preview(&text, line_breaks as usize * 20 + 1);
    let name = ui::plan_card::markdown_filename(&text);
    assert!(!name.contains(['/', '\\']), "{name:?}");
}

/// A program's output in a terminal, and a paste into it.
pub fn terminal(data: &[u8]) {
    let mut input = Input::new(data);
    let (cols, rows) = (input.number(), input.number());
    let [output, paste] = <[String; 2]>::try_from(input.texts(2)).unwrap();
    ui::terminal_surface::fuzz(&output, cols, rows, &paste);
}

/// The client's other readers of text from servers and agents.
pub fn client_text(data: &[u8]) {
    let mut input = Input::new(data);
    let (first, second, unit) = (input.number(), input.number(), input.number());
    let [text, other] = <[String; 2]>::try_from(input.texts(2)).unwrap();

    ui::content_search::fuzz(&text, &[(first, second), (second, first)]);
    ui::chat_mode::fuzz(&text, &other);
    ui::lifecycle::fuzz(&text);
    ui::inspector::fuzz(&text);
    ui::sidebar::fuzz(&text);
    ui::mcp_apps::fuzz(&text, &other);
    for delimiter in [',', '\t'] {
        let _ = ui::file_previews::parse_delimited(&text, delimiter);
    }
    let _ = ui::file_menu::workspace_path(&text, &other, Some(&other));
    let custom = crate::snooze::CustomSnooze::For(text.clone(), unit % 3);
    let _ = crate::snooze::resolve_custom(&custom, chrono::Utc::now());
    let _ = ui::emoji::first_emoji(&text);
    let _ = ui::project_icon::derived(&text);
}

/// An image's bytes, as an answer, a download or a `data:` URL gives them.
pub fn images(data: &[u8]) {
    let _ = ui::attachments::decode(data);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replay(target: &str, run: fn(&[u8])) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        pluto_core::fuzzing::replay(root, target, run);
    }

    #[test]
    fn what_fuzzing_found_in_prompts_stays_fixed() {
        replay("prompt", prompt);
    }

    #[test]
    fn what_fuzzing_found_in_answers_stays_fixed() {
        replay("answer", answer);
    }

    #[test]
    fn what_fuzzing_found_in_terminals_stays_fixed() {
        replay("terminal", terminal);
    }

    #[test]
    fn what_fuzzing_found_in_client_text_stays_fixed() {
        replay("client-text", client_text);
    }

    #[test]
    fn what_fuzzing_found_in_images_stays_fixed() {
        replay("images", images);
    }
}
