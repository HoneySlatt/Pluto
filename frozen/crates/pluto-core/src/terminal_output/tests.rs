use serde::Deserialize;

use super::*;

/// `sgr`.
fn escape(pen: &Pen) -> String {
    let color = |base: u8, color: Color| match color {
        Color::Default => String::new(),
        Color::Named(code) => format!(";{code}"),
        Color::Indexed(index) => format!(";{};5;{index}", base + 8),
        Color::Rgb(r, g, b) => format!(";{};2;{r};{g};{b}", base + 8),
    };
    let flags = [
        (pen.bold, ";1"),
        (pen.dim, ";2"),
        (pen.italic, ";3"),
        (pen.underline, ";4"),
        (pen.inverse, ";7"),
        (pen.strike, ";9"),
    ];
    let flags = flags.iter().filter(|(on, _)| *on).map(|(_, code)| *code);
    let flags: String = flags.collect();
    let (fg, bg) = (color(30, pen.foreground), color(40, pen.background));
    format!("\u{1b}[0{flags}{fg}{bg}m")
}

/// The text as T3 writes it, its styles as escapes.
fn styled(output: &TerminalOutput) -> String {
    let mut text = String::new();
    for index in 0..output.len() {
        if index > 0 {
            text.push('\n');
        }
        let line = output.line(index);
        let mut pen = Pen::default();
        let from = text.len();
        for run in line.runs() {
            if run.pen != pen {
                text.push_str(&escape(&run.pen));
                pen = run.pen;
            }
            text.push_str(&run.text);
        }
        if pen != Pen::default() {
            text.push_str(&escape(&Pen::default()));
        }
        assert_eq!(units_of(&text[from..]), line.serialized());
        assert_eq!(units_of(&line_text(line)), line.units);
        assert_eq!(width_of(&line_text(line)), line.width);
    }
    text
}

fn line_text(line: &Line) -> String {
    line.runs().iter().map(|run| run.text.as_str()).collect()
}

fn feed_within(max: usize, chunks: &[&str]) -> TerminalOutput {
    let mut output = TerminalOutput::with_limit(max);
    for chunk in chunks {
        output.append(chunk);
    }
    output
}

fn feed(chunks: &[&str]) -> String {
    styled(&feed_within(TAIL_UNITS, chunks))
}

#[derive(Deserialize)]
struct Case {
    max: usize,
    chunks: Vec<String>,
    text: String,
    truncated: bool,
}

/// What T3's `appendTerminalOutput` (v0.1.17) answers to generated outputs: text, colours, cursor
/// moves, broken sequences and wide characters, in random pieces, within small and large limits.
#[test]
fn folds_as_the_server_does() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("t3-cases.json")).expect("the cases");
    assert!(cases.len() > 100);
    for case in &cases {
        let chunks: Vec<&str> = case.chunks.iter().map(String::as_str).collect();
        let output = feed_within(case.max, &chunks);
        let (max, chunks) = (case.max, &case.chunks);
        assert_eq!(styled(&output), case.text, "within {max}: {chunks:?}");
        assert_eq!(output.truncated(), case.truncated, "{max}: {chunks:?}");
    }
}

#[test]
fn a_redraw_leaves_its_last_frame() {
    assert_eq!(
        feed(&["[1/3]", "\r[2/3]", "\r[3/3] done\nnext"]),
        "[3/3] done\nnext"
    );
    assert_eq!(
        feed(&[
            "layer a: 10%\nlayer b: 10%\n",
            "\u{1b}[2A\u{1b}[2Klayer a: 60%\n\u{1b}[2Klayer b: 40%\n",
            "\u{1b}[2A\u{1b}[2Klayer a: done\n\u{1b}[2Klayer b: done\n",
        ]),
        "layer a: done\nlayer b: done\n"
    );
    assert_eq!(
        feed(&["进度\r\n完成", "\u{1b}[2Dx"]),
        "进度\n完x ",
        "columns, not characters"
    );
    assert_eq!(
        feed(&["old\nmore\u{1b}[31m\u{1b}cfresh\n"]),
        "fresh\n",
        "a reset"
    );
}

#[test]
fn a_sequence_waits_for_its_end_and_a_broken_one_hides_nothing() {
    let mut output = feed_within(TAIL_UNITS, &["red: \u{1b}[3"]);
    assert_eq!(styled(&output), "red: ");
    output.append("1mR\u{1b}[0m");
    assert_eq!(styled(&output), "red: \u{1b}[0;31mR\u{1b}[0m");
    // A title, however long and however cut, is never shown.
    let title = "t".repeat(100);
    assert_eq!(feed(&["a\u{1b}]0;", &title, "\u{7}b"]), "ab");
    assert_eq!(
        feed(&[&format!("a\u{1b}]0;{title}"), "\u{1b}", "\\b"]),
        "ab"
    );
    assert_eq!(
        feed(&["ok\u{1b}]", &"x".repeat(200), "\nafter"]),
        "ok\nafter"
    );
    // Whatever the byte where the output is cut.
    let whole = "a\u{1b}[1;\u{1b}[32mb\u{1b}[0m\u{1b}(Bc\u{1b}]8;;x\u{1b}\\d\u{9b}1mé";
    let expected = feed(&[whole]);
    for (cut, _) in whole.char_indices() {
        assert_eq!(feed(&[&whole[..cut], &whole[cut..]]), expected, "at {cut}");
    }
}

#[test]
fn an_endless_output_stays_bounded() {
    let mut output = TerminalOutput::with_limit(4_096);
    let lines = "y\n".repeat(200);
    for _ in 0..5_000 {
        output.append(&lines);
    }
    assert!(output.truncated());
    assert!(units_of(&styled(&output)) <= 4_096);
    assert_eq!(output.first_line() + output.len() as u64, 1_000_001);
    // Without a newline, in one piece, in many, and with a style a character.
    let endless = |chunk: &str, times: usize| {
        let mut output = TerminalOutput::with_limit(4_096);
        for _ in 0..times {
            output.append(chunk);
        }
        let kept: usize = output.lines.iter().map(|line| line.units).sum();
        assert!(kept <= 4_096 && output.lines[0].runs.len() <= MAX_LINE_RUNS);
        assert!(output.truncated());
        output.text()
    };
    assert_eq!(endless(&"x".repeat(1_000_000), 3), "x".repeat(4_096));
    assert_eq!(endless(&"ab".repeat(50), 1_000), "ab".repeat(2_048));
    let rainbow: String = (0..200)
        .map(|n| format!("\u{1b}[{}m-", 31 + n % 7))
        .collect();
    assert!(endless(&rainbow, 100).chars().all(|c| c == '-'));
    // Control codes alone leave nothing behind.
    let mut output = TerminalOutput::default();
    output.append(&"\u{0}\u{7}\u{1}\u{7f}\u{85}\u{1b}[m\r\u{8}".repeat(100_000));
    assert!(output.is_empty() && !output.truncated());
}

/// A line keeps its stamp and its number while others are written, scroll out and leave.
#[test]
fn an_unchanged_line_keeps_its_stamp() {
    let mut output = TerminalOutput::with_limit(4_096);
    for line in 0..100 {
        output.append(&format!("line {line}\n"));
    }
    let (first, stamp) = (output.first_line(), output.line(50).stamp());
    output.append("more\n");
    assert_eq!(output.line(50).stamp(), stamp);
    assert_eq!(output.first_line(), first);
    let last = output.len() - 2;
    let written = output.line(last).stamp();
    output.append("\u{1b}[1AMORE\n");
    assert_ne!(output.line(last).stamp(), written);
    for line in 0..1_000 {
        output.append(&format!("line {line}\n"));
    }
    assert!(output.first_line() > 100);
    // A new output does not pass for the old one.
    let (stamps, changes) = (output.stamps, output.changes());
    output.append("");
    assert_eq!(output.changes(), changes);
    output.restart();
    assert_ne!(output.changes(), changes);
    assert!(output.is_empty() && output.first_line() == 0 && !output.truncated());
    output.append("again");
    assert!(output.line(0).stamp() > stamps);
}

#[test]
fn colours_come_from_the_palette_and_stay_readable() {
    let look = |text: &str| {
        let output = feed_within(TAIL_UNITS, &[text]);
        output.line(0).runs()[0].pen.look()
    };
    let color = |color| Look {
        color: Some(color),
        background: None,
    };
    assert_eq!(look("plain"), Look::default());
    assert_eq!(look("\u{1b}[31mx"), color([0xf4, 0x70, 0x67]));
    assert_eq!(look("\u{1b}[92mx"), color([0x6b, 0xc4, 0x6d]));
    assert_eq!(look("\u{1b}[38;5;4mx"), color([0x53, 0x9b, 0xf5]));
    assert_eq!(look("\u{1b}[38;5;208mx"), color([255, 135, 0]));
    assert_eq!(look("\u{1b}[38;5;255mx"), color([238; 3]));
    assert_eq!(look("\u{1b}[38:2::12:34:56mx"), color([12, 34, 56]));
    // `PASS`: white on a light green would not read.
    let pass = look("\u{1b}[37;42mPASS");
    assert_eq!(pass.background, Some([0x57, 0xab, 0x5a]));
    assert_eq!(pass.color, Some([0x1f, 0x23, 0x28]));
    let inverse = look("\u{1b}[7mx");
    assert_eq!(inverse.background, Some(PALETTE[7]));
    assert_eq!(inverse.color, Some([0x1f, 0x23, 0x28]));
}

#[test]
fn characters_have_the_width_of_their_cells() {
    let widths = [
        ('a', 1),
        ('é', 1),
        ('\u{301}', 0),
        ('\u{ad}', 0),
        ('\u{200d}', 0),
        ('\u{fe0f}', 0),
        ('进', 2),
        ('한', 2),
        ('👍', 2),
        ('─', 1),
        ('\u{a0}', 1),
        ('\u{10ffff}', 1),
    ];
    for (character, width) in widths {
        assert_eq!(char_width(character), width, "{character:?}");
    }
}
