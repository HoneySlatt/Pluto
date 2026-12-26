//! The text said, and where each word is shown.

use super::super::words::{ends_sentence, sentence_start, split, spoken_address, word_at};
use super::*;

fn spoken(parts: Vec<Part>) -> String {
    said(&read(&[paragraph(1, parts)]))
}

fn file(name: &str, line: Option<u32>) -> Part {
    Part::File {
        name: name.into(),
        line,
        end_line: None,
    }
}

fn formula(tex: &str, display: bool) -> Part {
    Part::Formula {
        tex: tex.into(),
        display,
    }
}

#[test]
fn every_paragraph_item_and_row_is_a_sentence_of_its_own() {
    let cell = |id, word: &str| Piece {
        id,
        parts: vec![text(word)],
    };
    let speech = read(&[
        paragraph(1, vec![text("Findings")]),
        paragraph(2, vec![text("Push the branch:")]),
        paragraph(3, vec![text("See (the docs)")]),
        paragraph(4, vec![text("Hello"), Part::Break, text("world.")]),
        row(vec![cell(5, "File"), cell(6, " Change ")]),
        // A cell with nothing to say leaves no comma behind.
        row(vec![cell(7, "a.ts"), cell(8, " "), cell(9, "Adds x")]),
        row(vec![cell(10, "a"), cell(11, "?")]),
        paragraph(12, vec![text("  Next \n\t line  ")]),
        paragraph(13, vec![text(" ")]),
    ]);
    assert_eq!(
        said(&speech),
        "Findings.\nPush the branch:\nSee (the docs).\nHello.\nworld.\nFile, Change.\n\
         a.ts, Adds x.\na, ?\nNext.\nline."
    );
}

#[test]
fn a_sentence_that_ends_in_any_script_gets_no_other_mark() {
    for ended in [
        "هل فشل الاختبار؟",
        "ٹیسٹ ناکام ہوا۔",
        "「成功！」",
        "『完了。』」",
        "（测试通过。）",
        "श्लोक समाप्त॥",
        "Wait…",
        "He said “Done.”",
    ] {
        assert!(ends_sentence(&chars(ended)), "{ended}");
        assert_eq!(spoken(vec![text(ended)]), ended);
    }
    for open in ["Findings", "See (the docs)", "🎉", "\"'"] {
        assert!(!ends_sentence(&chars(open)), "{open}");
    }
}

#[test]
fn files_are_said_by_their_name_and_lines() {
    let parts = vec![
        text("Open "),
        file("SpeechAligner.ts", Some(120)),
        text(", "),
        Part::File {
            name: "b.ts".into(),
            line: Some(10),
            end_line: Some(20),
        },
        text(", and "),
        file("reader.ts", None),
        text("."),
    ];
    assert_eq!(
        spoken(parts),
        "Open SpeechAligner.ts line 120, b.ts lines 10 to 20, and reader.ts."
    );
}

#[test]
fn a_bare_address_is_said_as_a_person_would() {
    for (link, words) in [
        (
            "https://github.com/pingdotgg/t3code/pull/35910",
            "t3code pull request 35910",
        ),
        (
            "https://github.com/pingdotgg/t3code/commit/7ff4ccb5231f9e0a8d6c4b2e1f0a9b8c7d6e5f4a",
            "t3code commit 7ff4ccb",
        ),
        (
            "https://github.com/pingdotgg/t3code/blob/main/apps/web/src/index.css#L4",
            "index.css in t3code",
        ),
        (
            "https://github.com/pingdotgg/t3code/issues/12",
            "t3code issue 12",
        ),
        ("https://github.com/pingdotgg", "pingdotgg on GitHub"),
        ("https://github.com/", "github.com"),
        (
            "https://gitlab.com/group/sub/proj/-/merge_requests/7",
            "proj merge request 7",
        ),
        ("https://gitlab.com/group/sub/proj", "proj on GitLab"),
        ("https://t3.codes/docs", "t3.codes/docs"),
        ("HTTPS://WWW.Example.com", "example.com"),
        (
            "https://example.com/api/v2/users?filter=active",
            "example.com",
        ),
        (
            "https://example.com/a-very-long-single-segment",
            "example.com",
        ),
        ("https://me:secret@example.com:8080/a", "example.com/a"),
        ("http://[::1]:5173/settings", "[::1]/settings"),
        ("https://example.com:/api/v2?token=secret", "example.com"),
        // What is no web address is said as it is written.
        ("mailto:me@example.com", "mailto:me@example.com"),
        ("https://", "https://"),
        ("https://[::1", "https://[::1"),
        ("https://a:b/", "https://a:b/"),
    ] {
        assert_eq!(spoken_address(link), words, "{link}");
    }
    assert!(is_bare_address("example.com/a", "http://example.com/a"));
    assert!(is_bare_address(
        "https://example.com",
        "https://example.com"
    ));
    assert!(!is_bare_address("the docs", "https://example.com"));
    assert!(!is_bare_address("me@example.com", "mailto:me@example.com"));
}

#[test]
fn a_word_put_in_brings_no_space_before_a_mark() {
    let link = Part::Address("https://example.com".into());
    assert_eq!(
        spoken(vec![text("Go to "), link.clone(), text(", now")]),
        "Go to example.com, now."
    );
    // The answer's own space stays.
    assert_eq!(
        spoken(vec![text("Tout est prêt\u{a0}?")]),
        "Tout est prêt ?"
    );
    assert_eq!(spoken(vec![link]), "example.com.");
}

#[test]
fn keys_are_said_by_their_names() {
    let parts = vec![
        text("Press ⌘K or "),
        text("⌥⇧↓"),
        text(", then ⎋. A → B. ↑ alone, ⌘⎋ too"),
    ];
    assert_eq!(
        spoken(parts),
        "Press Command K or Option Shift Down, then Escape. A → B. ↑ alone, Command Escape too."
    );
}

#[test]
fn formulas_are_said_in_the_words_found_for_them() {
    let blocks = [
        paragraph(
            1,
            vec![text("Area is "), formula("\\pi r^2", false), text(" here.")],
        ),
        // One on a line of its own is a sentence, wherever its paragraph holds it.
        paragraph(2, vec![text("So"), formula("a/b", true), text("is known")]),
        paragraph(3, vec![formula("\\pi r^2", false)]),
        Block {
            silent: true,
            ..paragraph(4, vec![formula("never", false)])
        },
    ];
    let words = |tex: &str, _: bool| match tex {
        "\\pi r^2" => Some("pi r squared".to_owned()),
        _ => None,
    };
    let speech = Speech::new(&blocks, words);
    assert_eq!(
        said(&speech),
        "Area is pi r squared here.\nSo.\na/b.\nis known.\npi r squared."
    );
    // Each is asked for once.
    let asked = [("\\pi r^2".to_owned(), false), ("a/b".to_owned(), true)];
    assert_eq!(formulas(&blocks), asked);
}

#[test]
fn what_is_said_knows_where_it_is_shown() {
    let blocks = [
        paragraph(7, vec![text("Intro")]),
        Block {
            silent: true,
            ..paragraph(8, vec![text("code();")])
        },
        paragraph(
            9,
            vec![
                Part::Silent,
                text("Press ⌘K in "),
                file("a.rs", Some(4)),
                text(" 𝒳 now"),
            ],
        ),
    ];
    let speech = read(&blocks);
    let all = said(&speech);
    assert_eq!(all, "Intro.\nPress Command K in a.rs line 4 𝒳 now.");
    let shown = |word: &str| {
        let start = find(&all, word);
        speech.shown(start..start + word.chars().count())
    };
    let place = |part, chars| Shown {
        piece: 9,
        part,
        chars,
    };
    assert_eq!(shown("Press"), [place(1, Some(0..5))]);
    // The name of a sign stands for the sign alone.
    assert_eq!(shown("Command"), [place(1, Some(6..7))]);
    assert_eq!(shown("K"), [place(1, Some(7..8))]);
    // A chip is one thing, whichever of its words is said.
    assert_eq!(shown("line"), [place(2, None)]);
    assert_eq!(shown("now."), [place(3, Some(3..6))]);
    // A mark that was added is shown nowhere.
    let mark = find(&all, "Intro") + 5;
    assert_eq!(speech.shown(mark..mark + 1), []);
    assert_eq!(speech.block_at(0), [7]);
    assert_eq!(speech.block_at(find(&all, "now")), [9]);
}

#[test]
fn a_place_shown_leads_to_the_word_said_there() {
    let blocks = [
        paragraph(1, vec![text("See "), file("a.rs", Some(4)), text(" again")]),
        Block {
            silent: true,
            ..paragraph(2, vec![text("code();")])
        },
        paragraph(3, vec![text("The end")]),
        Block {
            silent: true,
            ..paragraph(4, vec![text("last();")])
        },
    ];
    let speech = read(&blocks);
    let all = said(&speech);
    let at = |word: &str| Some(find(&all, word));
    assert_eq!(speech.said_at(1, 0, 1), at("See"));
    // Between two words, the next one.
    assert_eq!(speech.said_at(1, 0, 3), at("a.rs"));
    // Wherever the chip was pressed.
    assert_eq!(speech.said_at(1, 1, 5), at("a.rs"));
    assert_eq!(speech.said_at(1, 2, 3), at("again"));
    assert_eq!(speech.said_at(1, 2, 60), None);
    assert_eq!(speech.said_from(1, 2, 60), at("The"));
    // Code that is skipped starts what is read after it, and nothing after the last word.
    assert_eq!(speech.said_at(2, 0, 0), None);
    assert_eq!(speech.said_from(2, 0, 0), at("The"));
    assert_eq!(speech.said_from(4, 0, 0), None);
    assert_eq!(speech.said_from(99, 0, 0), None);
}

#[test]
fn positions_are_counted_as_the_server_counts_them() {
    let speech = read(&[paragraph(1, vec![text("a 𝒳𝒴 b 🎉 c")])]);
    let all = said(&speech);
    let b = find(&all, "b");
    assert_eq!(speech.units(0..b), 7);
    assert_eq!(speech.after_units(0, 7), b);
    // Within a character of two units, the next one.
    assert_eq!(speech.after_units(0, 3), 3);
    assert_eq!(speech.after_units(b, 2), b + 2);
    assert_eq!(speech.after_units(b, 9999), speech.len());
}

#[test]
fn an_answer_with_nothing_to_say_is_empty() {
    let code = Block {
        silent: true,
        ..paragraph(1, vec![text("code();")])
    };
    for blocks in [vec![], vec![code], vec![paragraph(1, vec![text(" \n ")])]] {
        let speech = read(&blocks);
        assert!(speech.is_empty());
        assert_eq!(speech.chunks(0), []);
        assert_eq!(speech.block_at(0), [] as [u64; 0]);
        assert_eq!(speech.word_at(3), 0..0);
        assert_eq!(speech.said_from(1, 0, 0), None);
    }
}

#[test]
fn a_long_text_is_cut_at_its_sentences() {
    let cut = |text: &str, limit: usize| -> Vec<String> {
        let text = chars(text);
        let spans = split(&text, limit).into_iter();
        spans.map(|span| text[span].iter().collect()).collect()
    };
    let long = format!("First sentence. {} tail", "🙂".repeat(15));
    let parts = cut(&long, 20);
    assert_eq!(parts[0], "First sentence.");
    assert!(parts.iter().all(|part| part.encode_utf16().count() <= 20));
    assert_eq!(parts.concat().replace(' ', ""), long.replace(' ', ""));
    for (text, limit, parts) in [
        (
            "He said \"Done.\" Then we (all) left.",
            23,
            ["He said \"Done.\"", "Then we (all) left."],
        ),
        (
            "我修复了这个错误。测试全部通过。现在可以合并了。",
            20,
            ["我修复了这个错误。测试全部通过。", "现在可以合并了。"],
        ),
        (
            "「『成功！』」次に進みます。",
            10,
            ["「『成功！』」", "次に進みます。"],
        ),
        (
            "\"成功！\"\"次に進みます。\"",
            10,
            ["\"成功！\"", "\"次に進みます。\""],
        ),
        (
            "টেস্ট শেষ। এবার কোড দেখো।",
            18,
            ["টেস্ট শেষ।", "এবার কোড দেখো।"],
        ),
        (
            "هل فشل الاختبار؟ هل كان المنفذ مشغولا الآن؟",
            30,
            ["هل فشل الاختبار؟", "هل كان المنفذ مشغولا الآن؟"],
        ),
        // Only at a space: the server drops a word that a cut goes through.
        (
            "هل فشل الاختبار؟نعم كان المنفذ مشغولا",
            30,
            ["هل فشل الاختبار؟نعم كان", "المنفذ مشغولا"],
        ),
    ] {
        assert_eq!(cut(text, limit), parts, "{text}");
    }
    // Whatever the limit, it ends.
    assert_eq!(cut("🙂🙂", 1), ["🙂", "🙂"]);
    assert_eq!(cut("  \n ", 1), [] as [&str; 0]);
}

#[test]
fn a_reading_starts_at_the_sentence_of_its_word() {
    let text = "Done.\nReads the manifest first. Streams a terminal result.";
    for (spoken, word, sentence) in [
        (text, "terminal", "Streams"),
        (text, "manifest", "Reads"),
        ("It says \"Done.\" Restart the server.", "server", "Restart"),
        ("It asks (“Ready?”) \"Run the tests.\"", "tests", "\"Run"),
        ("测试通过了。现在可以合并。", "合并", "现在"),
        ("「成功！」次に進みます。", "進み", "次に"),
        ("هل فشل الاختبار؟ نعم، كان المنفذ مشغولا.", "المنفذ", "نعم"),
        ("هل فشل الاختبار؟نعم، كان المنفذ مشغولا.", "المنفذ", "نعم"),
        ("قال \"هل فشل؟\" نعم، كان المنفذ مشغولا.", "المنفذ", "نعم"),
        ("ٹیسٹ ناکام ہوا۔ سرور دوبارہ شروع کریں۔", "دوبارہ", "سرور"),
        ("টেস্ট শেষ। এবার কোড দেখো।", "কোড", "এবার"),
        ("श्लोक समाप्त॥ अब आगे पढ़ें॥", "आगे", "अब"),
        // The dot of a number ends nothing.
        ("Use version 1.2 of it.", "of", "Use"),
    ] {
        let start = sentence_start(&chars(spoken), find(spoken, word));
        assert_eq!(start, find(spoken, sentence), "{spoken}");
    }
    assert_eq!(sentence_start(&chars(text), 2), 0);
    // Too long to be heard for one word.
    let long = format!("{}end", "word ".repeat(100));
    let end = find(&long, "end");
    assert_eq!(sentence_start(&chars(&long), end), end);
}

#[test]
fn an_answer_longer_than_a_request_is_read_in_several() {
    let sentence = "🎉 Twenty units here. ";
    let blocks = [paragraph(1, vec![text(&sentence.repeat(4000))])];
    let speech = read(&blocks);
    let chunks = speech.chunks(0);
    assert!(chunks.len() > 2);
    let mut end = 0;
    for chunk in &chunks {
        assert!(speech.units(chunk.text.clone()) <= LONGEST_TEXT);
        assert_eq!(chunk.from, chunk.text.start);
        // Nothing but the space between two sentences is left out.
        assert!(chunk.text.start - end <= 1);
        assert!(speech.text(chunk.text.clone()).starts_with("🎉"));
        end = chunk.text.end;
    }
    assert_eq!(end, speech.len());
    // From a word: its sentence is sent too, and only the word on is heard.
    let word = speech.word_at(speech.len() - 5).start;
    let [last] = &speech.chunks(word)[..] else {
        panic!("one sentence is left");
    };
    assert_eq!(speech.text(last.text.clone()), sentence.trim());
    assert_eq!(speech.text(last.from..last.text.end), "here.");
}

#[test]
fn a_word_ends_at_a_space_or_at_the_mark_that_needs_none() {
    let word = |text: &str, inside: &str| -> String {
        let text_of = chars(text);
        let range = word_at(&text_of, find(text, inside));
        text_of[range].iter().collect()
    };
    assert_eq!(word("The cat saw it.", "aw"), "saw");
    assert_eq!(word("The cat saw it.", " saw"), "saw");
    assert_eq!(word("قال (هل فشل؟)نعم، كان مشغولا.", "نعم"), "نعم،");
    assert_eq!(word("قال (هل فشل؟)نعم، كان مشغولا.", "شل"), "فشل؟)");
    assert_eq!(word("测试通过了。现在可以合并。", "可以"), "现在可以合并。");
    assert_eq!(word_at(&chars("end"), 9), 3..3);
}
