//! Formulas in an answer: which there are, and how they show, stream, copy and leave.
//!
//! The cases of `T3's rules` are those of its own tests (`packages/shared/src/markdownMath.test.ts`).

mod setting;
mod shown;

use pulldown_cmark::{Event, Parser};

use super::{events, strings};
use crate::ui::markdown::MARKDOWN;

/// The formulas of `text`, `D` before those on a line of their own.
fn formulas_in(text: &str, streaming: bool) -> Vec<String> {
    let events = events(text, MARKDOWN, streaming).unwrap_or_default();
    let formulas = events.into_iter().filter_map(|event| match event {
        Event::InlineMath(tex) => Some(tex.trim().to_owned()),
        Event::DisplayMath(tex) => Some(format!("D {}", tex.trim())),
        _ => None,
    });
    formulas.collect()
}

fn formulas(text: &str) -> Vec<String> {
    formulas_in(text, false)
}

/// What `text` shows outside its formulas, its code included.
fn words(text: &str) -> String {
    let events = events(text, MARKDOWN, false)
        .unwrap_or_else(|| Parser::new_ext(text, MARKDOWN).collect::<Vec<_>>());
    let words = events.into_iter().map(|event| match event {
        Event::Text(words) | Event::Code(words) => words.to_string(),
        _ => String::new(),
    });
    words.collect()
}

/// Each delimiter, among the words and on lines of its own.
#[test]
fn the_four_delimiters_make_formulas() {
    for (text, wanted) in [
        ("a $x^2$ b", &["x^2"][..]),
        ("a \\(y_1\\) b", &["y_1"]),
        ("a $$a+b$$ b", &["D a+b"]),
        ("a \\[c\\] b", &["D c"]),
        (
            "Inline $x^2$ and \\(y_1\\), display $$a+b$$ and \\[c\\].",
            &["x^2", "y_1", "D a+b", "D c"],
        ),
        ("$$\n\\frac{a}{b}\n$$", &["D \\frac{a}{b}"]),
        (
            "Where\n\\[\n\\begin{aligned} a &= b \\\\ c &= d \\end{aligned}\n\\]\nholds.",
            &["D \\begin{aligned} a &= b \\\\ c &= d \\end{aligned}"],
        ),
        ("\\[\nx\n  \\]", &["D x"]),
        ("```math\n\\sum_i x_i\n```", &["D \\sum_i x_i"]),
        ("~~~math\nx\n~~~\nafter", &["D x"]),
        // What looks like Markdown in a block of mathematics is LaTeX.
        ("\\[\nx\n- y\n# z\n\\]\nafter", &["D x\n- y\n# z"]),
        // On the line of the delimiter, one formula all the same.
        ("$$x^2\n+y^2$$", &["D x^2\n+y^2"]),
        // Escaped inside, it closes nothing.
        (
            "Cost $a\\$b$ and \\(\\left(x\\right)\\).",
            &["a\\$b", "\\left(x\\right)"],
        ),
    ] {
        assert_eq!(formulas(text), wanted, "{text}");
    }
}

#[test]
fn what_is_not_closed_is_text() {
    for text in [
        "\\[\n  ",
        "\\[\n1]",
        "$$\nx^2",
        "\\[\nx^2\n- y",
        "$$E=mc^2",
        "a $x",
        "a \\(x",
        "a \\[x",
        "```math\nx",
        "```math\nx\n``",
    ] {
        for streaming in [false, true] {
            assert_eq!(formulas_in(text, streaming), [""; 0], "{text}");
        }
    }
    assert_eq!(words("$$E=mc^2"), "$$E=mc^2");
    assert_eq!(words("Energy \\(E = mc"), "Energy (E = mc");
}

/// T3's rules for a lone `$`.
#[test]
fn prices_shell_variables_and_skills_are_words() {
    for text in [
        "It costs $5 and $10.",
        "Budget $5-$10 per seat, or $20,000-$30,000 a year.",
        "Plans are $5/$10 monthly.",
        "Pay $5,$10 now.",
        "Run $browser then $deploy on it.",
        "Set $HOME before running.",
        "Set $HOME,$PATH before running.",
        "Set $HOME, $PATH before running.",
        "Set $HOME,$_PATH before running.",
        "Set $home,$path before running.",
        "Set $HOME,${PATH} before running.",
        "Set $HOME,$? before running.",
        "Set $HOME,$@ before running.",
        "Set $HOME,$(pwd) before running.",
        "Pay $1,000,$2,000 now.",
        // Nothing opens before a space or a comma.
        "Of $ x$ and $, y$.",
        // A pair is on one line, and closed without a space before it.
        "Pay $5\n$10, or $5\r\n$10.",
        "Since $x\nand y$ here.",
        "It is $x $ here.",
        // Nor is `$$` alone at the end or the start of a line, within a text.
        "a $$\nx$$ b",
        "a $$x\n$$ b",
    ] {
        assert_eq!(formulas(text), [""; 0], "{text}");
        if !text.contains('\n') {
            assert_eq!(words(text), text);
        }
    }
    assert_eq!(formulas("Line\nthen $5 and $x$."), ["x"]);
}

#[test]
fn code_escapes_addresses_and_citations_hold_none() {
    for (text, wanted) in [
        ("Use `$x$` in code.", "Use $x$ in code."),
        (
            "It costs $5 and $10, and `$HOME` stays code.",
            "It costs $5 and $10, and $HOME stays code.",
        ),
        ("Export $PATH, then `$HOME`.", "Export $PATH, then $HOME."),
        ("\\(a `\\)` b", "(a \\) b"),
        (
            "Set $TOKEN, then open [users](https://graph.microsoft.com/v1.0/users?$select=id).",
            "Set $TOKEN, then open users.",
        ),
        ("Set $TOKEN in [users](/r/$id.ts).", "Set $TOKEN in users."),
        (
            "Set $TOKEN, then open <https://graph.microsoft.com/v1.0/users?$select=id>.",
            "Set $TOKEN, then open https://graph.microsoft.com/v1.0/users?$select=id.",
        ),
        (
            "See https://a.b/?$x=1&y=$z then",
            "See https://a.b/?$x=1&y=$z then",
        ),
        ("a $$x https://a.b y$$ b", "a $$x https://a.b y$$ b"),
        ("```\n$x$ \\(y\\)\n```", "$x$ \\(y\\)\n"),
        ("```\n$$\nx\n$$\n```", "$$\nx\n$$\n"),
        ("    $x$ \\(y\\)", "$x$ \\(y\\)"),
        ("```mathematica\nx\n```", "x\n"),
        ("```latex\n$x$\n```", "$x$\n"),
        ("Escaped \\$x\\$ stays.", "Escaped $x$ stays."),
        ("Only \\$x$ here.", "Only $x$ here."),
        ("Escaped \\\\(x\\\\) stays.", "Escaped \\(x\\) stays."),
        (
            "See [docs](https://example.com/\\(a\\)) here.",
            "See docs here.",
        ),
        (
            "As shown in \\[1\\] and \\[2, 3\\].",
            "As shown in [1] and [2, 3].",
        ),
    ] {
        assert_eq!(formulas(text), [""; 0], "{text}");
        assert_eq!(words(text), wanted, "{text}");
    }
}

/// Where a formula begins in a link's label, a price before it opens none, nor does an address.
#[test]
fn labels_and_addresses_keep_their_own() {
    for (text, wanted) in [
        (
            "Pay $5 for [$x^2$](/r/$id.ts) and $[0,1)$.",
            &["x^2", "[0,1)"][..],
        ),
        ("Pay $5 for [$[0,1)$](https://example.com)", &["[0,1)"]),
        ("$[a,b](x)$", &["[a,b](x)"]),
        (
            "Edit [$id.ts](/r/$id.ts). [f$$x$$](https://example.com)",
            &["D x"],
        ),
        (
            "Edit [$id.ts](/r/$id.ts). [\\(a$b\\)](https://example.com)",
            &["a$b"],
        ),
    ] {
        assert_eq!(formulas(text), wanted, "{text}");
    }
    let long = format!("[{}$[0,1)$](https://example.com)", "*a* ".repeat(600));
    assert_eq!(formulas(&long), ["[0,1)"]);
}

#[test]
fn formulas_are_found_in_every_block() {
    for (text, wanted) in [
        ("- a $x$\n- b \\(y\\)\n  - $z$", &["x", "y", "z"][..]),
        ("1. a\n   $$\n   x\n   $$\n2. $y$", &["D x", "y"]),
        ("- a\n  - b\n\n    $$\n    x\n    $$\n- c", &["D x"]),
        // Further in than its item, it is code.
        ("- a\n\n      $$\n      x\n      $$\n", &[]),
        ("- [ ] check \\(x\\)\n- [x] $y$", &["x", "y"]),
        ("> a $x$\n> \\[y\\]", &["x", "D y"]),
        ("> $$\n> x\n> $$", &["D x"]),
        ("## The $x$ of \\(y\\)", &["x", "y"]),
        ("a[^1]\n\n[^1]: note $x$", &["x"]),
        ("**bold $x$** and *$y$*", &["x", "y"]),
        // A bar in a formula ends no cell, escaped or not.
        ("| a | b |\n|---|---|\n| $x$ | \\(y\\) |", &["x", "y"]),
        (
            "| a | b |\n|---|---|\n| x | \\(\\frac{1}{|x|}\\) |",
            &["\\frac{1}{|x|}"],
        ),
    ] {
        assert_eq!(formulas(text), wanted, "{text}");
    }
}

/// While an answer is written, a formula once typeset stays so: what follows never takes it back.
#[test]
fn a_formula_that_streams_never_goes_back_to_text() {
    for text in [
        "Energy \\(E = mc^2\\) and $$\\sum_i x_i$$ done.",
        "Where\n\\[\n  x + y\n  \\]\ndone.",
        "Where\n$$\nx + y\n$$\n\ndone $a$, $b$.",
        "It costs $5-$10, then $x$, $y$-axis and $z$2.",
        "Set $HOME,$PATH, then $x$ (or $y$).",
        "- a $x$\n- b \\[y\\]\n\n```math\nz\n```\n\nend $5",
        "```math\nz\n```x\n```\nend",
        "| a | b |\n|---|---|\n| $x$ | $\\|y\\|$ |\n\n$$z$$",
        "Edit [$verify-pr](/s/verify-pr/SKILL.md:6) and [$fixup](/s/fixup/SKILL.md:6).",
        "[a $x$](https://example.com) and \\[1\\] then \\[1 + n\\].",
        "Pay $1,000,$2,000 or $n$ and `$HOME` then $k$.",
        // What a delimiter still open may take waits for its end.
        "Run `echo $x$ y` then $z$ or ``a $b$ ` c`` and $d$.",
        "Since \\[a \\(y\\) b\\] and \\[\\text{if $x$}\\] then $z$.",
        "Since $$a \\text{if $x$}$$ and \\(\\text{if $x$} b\\) then $z$.",
        "Since\n$$\n\\text{if $x$}\n$$\nand\n\\[\n\\text{if $x$} \\(y\\)\n\\]\nthen $z$.",
        "- `$x$ $y$\n  $z$` a\n- $b$ c",
        "| a | b |\n|---|---|\n| `$x$ y` | $z$ |\n| $k$ | `$j$` $l$ |\n\n$m$ n",
    ] {
        let mut before: Vec<String> = Vec::new();
        for (end, _) in text.char_indices().chain([(text.len(), ' ')]) {
            let now = formulas_in(&text[..end], true);
            assert!(
                now.starts_with(&before),
                "{:?}: {before:?} then {now:?}",
                &text[..end]
            );
            before = now;
        }
        // Written whole, it holds the same, and what waited for its end.
        let whole = formulas(text);
        assert!(whole.starts_with(&before), "{text}: {before:?} {whole:?}");
        assert!(whole.len() <= before.len() + 1, "{text}");
    }
}

/// A delimiter that nothing closes holds what follows it no longer than its own paragraph; nor does one
/// that may close no more.
#[test]
fn an_open_delimiter_holds_back_its_paragraph_alone() {
    for (text, wanted) in [
        ("a ` b $x$ c", &[][..]),
        ("a ` b $x$ c\n\n", &["x"]),
        ("a ` b $x$ c\n\nd $y$ e", &["x", "y"]),
        ("a \\[ b $x$ c\n\nd $y$ e", &["x", "y"]),
        ("$w$ a ` b $x$ c", &["w"]),
        ("$w$ a \\( b $x$ c", &["w"]),
        // Of a price, a shell's variable or a bracket, nothing is to wait for.
        ("a $5 b \\(x\\) c", &["x"]),
        ("a $$b `c` d $x$ e", &["x"]),
        ("a \\(b `c` d $x$ e", &["x"]),
        ("a [b $x$ c", &["x"]),
        ("a (b $x$ c", &["x"]),
        ("a <b $x$ c", &["x"]),
    ] {
        assert_eq!(formulas_in(text, true), wanted, "{text}");
    }
    // Written whole, it takes nothing.
    assert_eq!(formulas("a ` b $x$ c"), ["x"]);
    assert_eq!(formulas("a \\[ b $x$ c"), ["x"]);
}

/// The label of a link is read as T3 reads it: its formula is typeset before its address comes.
#[test]
fn a_formula_in_a_label_does_not_wait_for_the_address() {
    let text = "See [the $x$ axis](https://example.com/x) or [$y$](https://example.com/y) then.";
    let at = |part: &str| formulas_in(&text[..text.find(part).unwrap()], true);
    assert_eq!(at(" axis"), [""; 0]);
    assert_eq!(at("xis]"), ["x"]);
    assert_eq!(at("example.com/x"), ["x"]);
    assert_eq!(at(" or"), ["x"]);
    assert_eq!(at(" then"), ["x", "y"]);
}

/// Neither long nor deep Markdown costs more than its length.
#[test]
fn an_answer_of_delimiters_is_read_in_time() {
    for unit in [
        "$", "$ ", "$$", "$x", "\\(", "\\[", "\\[\n", "$$\n", "[$x", "`$x$", "$x$ ", "> $$\n",
        "| $x ", "- \\[\n", "<b>$", "\\\\(", "[a](b$", "$[x$ ",
    ] {
        let text = unit.repeat(200_000 / unit.len());
        let begin = std::time::Instant::now();
        let _ = formulas_in(&text, true);
        let took = begin.elapsed();
        assert!(took.as_millis() < 2_000, "{unit:?}: {took:?}");
    }
}

/// Texts made of `pieces`, always the same ones.
pub(super) fn made_of(pieces: &[&str], count: usize) -> impl Iterator<Item = String> {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move |under: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 33) as usize % under
    };
    (0..count).map(move |_| {
        let length = 1 + next(24);
        (0..length).map(|_| pieces[next(pieces.len())]).collect()
    })
}

/// Whatever the text, no mark that stood for a formula is left in what shows or in an address.
#[test]
fn no_mark_is_left_in_any_text() {
    let pieces = [
        "$",
        "$$",
        "\\(",
        "\\)",
        "\\[",
        "\\]",
        "\n",
        "\n\n",
        " ",
        "a",
        "x^2",
        "5",
        "`",
        "```",
        "~~~",
        "math",
        "- ",
        "1. ",
        "> ",
        "    ",
        "| ",
        "|---|\n",
        "# ",
        "*",
        "**",
        "[",
        "](",
        ")",
        "![",
        "<b>",
        "<!--",
        "<https://",
        "https://a.b/",
        "[^1]",
        "[^1]: ",
        "]: ",
        "\\",
        "é",
        "~~",
        "\t",
        "[ ] ",
        "\"",
        "::",
        ",",
    ];
    for text in made_of(&pieces, 60_000) {
        for streaming in [false, true] {
            for mut event in events(&text, MARKDOWN, streaming).unwrap_or_default() {
                for shown in strings(&mut event) {
                    let marks = '\u{f0000}'..='\u{f000f}';
                    let left = shown.contains(|c| marks.contains(&c));
                    assert!(!left, "{text:?}: {shown:?}");
                }
            }
        }
    }
}
