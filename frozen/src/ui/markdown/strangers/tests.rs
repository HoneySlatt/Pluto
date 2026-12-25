use eframe::egui::{Shape, accesskit::Role, scroll_area::State, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::*;
use crate::highlight::Highlighter;
use crate::ui::attachments::{MediaState, mark_loading, media_state};
use crate::ui::forge::testing::{picture, site};

const GITHUB: &str = "https://github.com/a/b/pull/1";

struct Page {
    body: Body,
    images: Option<Arc<Images>>,
    opened: Option<String>,
    area: Option<Id>,
}

/// `text` on a page of `provider` at `address`, as the panel shows it.
fn page(text: &str, provider: &str, address: &str) -> Harness<'static, Page> {
    let page = Page {
        body: Body::new(text),
        images: Images::of(provider, address).map(Arc::new),
        opened: None,
        area: None,
    };
    let mut highlighter = None;
    let mut harness = Harness::builder()
        .with_size(vec2(720.0, 600.0))
        .build_ui_state(
            move |ui, page: &mut Page| {
                let ctx = ui.ctx().clone();
                let highlighter = highlighter.get_or_insert_with(|| {
                    theme::install(&ctx);
                    ctx.add_plugin(widgets::CopyCleanup::default());
                    Highlighter::new(ctx)
                });
                if ui.ctx().cumulative_frame_nr() == 0 {
                    return;
                }
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let shown = egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let mut markdown = Markdown::new(highlighter, Id::new("strangers"));
                        markdown.strangers = Some(Strangers::new(page.images.clone()));
                        markdown.show_body(ui, &page.body, 680.0);
                        let opened = markdown
                            .strangers
                            .and_then(|strangers| strangers.opened_link);
                        page.opened = opened.or(page.opened.take());
                    });
                page.area = Some(shown.id);
                crate::ui::in_view::keep_in_place(ui.ctx(), shown.id);
            },
            page,
        );
    harness.run_steps(3);
    harness
}

fn github(text: &str) -> Harness<'static, Page> {
    page(text, "github", GITHUB)
}

/// The text drawn, a line for each galley.
fn drawn(harness: &Harness<'_, Page>) -> String {
    let shapes = harness.output().shapes.iter();
    let texts = shapes.filter_map(|shape| match &shape.shape {
        Shape::Text(text) => Some(text.galley.text().to_owned() + "\n"),
        _ => None,
    });
    texts.collect()
}

/// The runs of the text, whose links are set apart.
fn runs(text: &str) -> Vec<(String, Option<String>)> {
    READING.set(true);
    let blocks = tame(parse_with(text, false));
    READING.set(false);
    let mut runs = Vec::new();
    for block in blocks {
        let Block::Paragraph(inlines) = block else {
            panic!("{block:?} is no paragraph");
        };
        for inline in inlines {
            match inline {
                Inline::Text(text, style) => runs.push((text, style.link)),
                Inline::Code(code) => runs.push((format!("`{code}`"), None)),
                other => panic!("{other:?} is more than text"),
            }
        }
    }
    runs
}

#[test]
fn a_path_is_never_a_file_nor_a_chip() {
    for text in [
        "/etc/passwd",
        "`/etc/passwd`",
        "`src/main.rs:12`",
        "[a](/etc/passwd)",
        "[a](src/main.rs)",
        "[a](file:///etc/passwd)",
        "[a](t3-thread://v1/1)",
        "[a](t3-context://v1/skill/1)",
        "[a](pluto-task:0)",
        "[a](javascript:alert(1))",
        "[a](data:text/html,x)",
        "[a](ssh://host/x)",
        "[a](https://)",
        "- [ ] /etc/passwd",
    ] {
        let text = text.trim_start_matches("- ");
        assert!(runs(text).iter().all(|(_, link)| link.is_none()), "{text}");
    }
    // Its words are left as they are, where a chip would have its own.
    assert_eq!(runs("[a](src/main.rs)"), [("a".into(), None)]);
    assert_eq!(
        runs("`src/main.rs:12`"),
        [("`src/main.rs:12`".into(), None)]
    );
    // An answer's own text keeps its chips.
    let answer = parse_with("`src/main.rs:12`", false);
    let [Block::Paragraph(inlines)] = &answer[..] else {
        panic!("{answer:?}");
    };
    assert!(matches!(inlines[..], [Inline::File(_)]), "{inlines:?}");
}

#[test]
fn a_task_is_no_box_and_a_command_does_not_run() {
    let mut harness = github("- [ ] deploy\n\n```sh\nrm -rf /\n```");
    harness.run_steps(1);
    assert!(drawn(&harness).contains("☐ "));
    let named = |role| harness.query_all_by_role(role).count();
    assert_eq!(named(Role::CheckBox) + named(Role::Link), 0);
    let buttons = harness.query_all_by_role(Role::Button);
    let buttons: Vec<_> = buttons
        .filter_map(|node| node.accesskit_node().label())
        .collect();
    assert!(
        !buttons.iter().any(|name| name.contains("Run")),
        "{buttons:?}"
    );
}

#[test]
fn a_link_says_where_it_goes_before_it_opens() {
    let text = "See [https://github.com](https://github.com@evil.example/x), \
                [gіthub](https://gіthub.com/a) and [mail](mailto:ada@example.org).";
    let mut harness = github(text);
    // Its name says it, for who does not see the page.
    let link = harness.get_by_label("https://github.com (evil.example)");
    assert!(!drawn(&harness).contains("evil.example"));
    link.hover();
    harness.run_steps(2);
    let said = drawn(&harness);
    assert!(said.contains("evil.example\n"), "{said}");
    assert!(said.contains("https://github.com@evil.example/x"), "{said}");
    assert_eq!(harness.state().opened, None);
    harness
        .get_by_label("https://github.com (evil.example)")
        .click();
    harness.run_steps(2);
    let opened = harness.state_mut().opened.take();
    assert_eq!(opened.unwrap(), "https://github.com@evil.example/x");
    // A letter of another script shows.
    let odd = harness.query_all_by_role(Role::Link);
    let names: Vec<_> = odd
        .filter_map(|link| link.accesskit_node().label())
        .collect();
    assert_eq!(names[1], "gіthub (xn--gthub-n2e.com)");
    assert_eq!(names[2], "mail (Mail)");
    harness.get_by_label(&names[1]).hover();
    harness.run_steps(2);
    let said = drawn(&harness);
    assert!(said.contains("https://xn--gthub-n2e.com/a"), "{said}");
}

/// Their code is read before it is drawn: a diagram may be made to look like anything.
#[test]
fn a_diagram_shows_its_code_until_it_is_asked_drawn() {
    let mut harness = github("```mermaid\ngraph TD; A-->B;\n```");
    harness.run_steps(3);
    assert!(drawn(&harness).contains("graph TD; A-->B;"));
}

#[test]
fn the_keyboard_reaches_a_link_and_is_told_too() {
    let long = "word ".repeat(60);
    let mut harness = github(&format!(
        "[{long}](https://a.example/) [b](https://b.example/)"
    ));
    let mut reached = Vec::new();
    for _ in 0..3 {
        harness.key_press(egui::Key::Tab);
        harness.run_steps(2);
        let said = drawn(&harness);
        let host = ["a.example\n", "b.example\n"]
            .into_iter()
            .find(|host| said.contains(host));
        reached.extend(host);
    }
    // Once each, though the first takes several rows.
    assert_eq!(reached[..2], ["a.example\n", "b.example\n"], "{reached:?}");
    harness.key_press(egui::Key::Tab);
    harness.run_steps(1);
    harness.get_by_label("b (b.example)").focus();
    harness.run_steps(1);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert_eq!(
        harness.state().opened.as_deref(),
        Some("https://b.example/")
    );
}

#[test]
fn what_would_not_show_is_named_wherever_it_is() {
    let text = "a\u{202e}b\n\n`c\u{200b}d`\n\n```\ne\u{2066}f\n```\n\n\
                | g\u{200b}h |\n|---|\n| i\u{202e}j |\n\n![k\u{200b}l](/x)";
    let harness = github(text);
    let said = drawn(&harness);
    for named in [
        "aU+202Eb", "cU+200Bd", "eU+2066f", "gU+200Bh", "iU+202Ej", "kU+200Bl",
    ] {
        assert!(said.contains(named), "{named}: {said}");
    }
}

fn wait_for(harness: &mut Harness<'_, Page>, address: &str, state: fn(&MediaState) -> bool) {
    for _ in 0..500 {
        harness.run_steps(1);
        if media_state(&format!("md-direct:{address}")).is_some_and(|now| state(&now)) {
            harness.run_steps(1);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{address} never came to it");
}

fn ready(state: &MediaState) -> bool {
    matches!(state, MediaState::Ready(_))
}

#[test]
fn an_image_of_the_forge_loads_by_itself_and_another_waits_for_its_own_click() {
    let (elsewhere, unheard) = site(|_| picture());
    let (origin, heard) = site(|_| picture());
    let text = format!(
        "![own]({origin}/own.png)\n\n![](/attachments/1f)\n\n![one]({elsewhere}/1.png)\n\n\
         ![two]({elsewhere}/2.png)"
    );
    let mut harness = page(&text, "forgejo", &format!("{origin}/a/b/pulls/1"));
    wait_for(&mut harness, &format!("{origin}/own.png"), ready);
    wait_for(&mut harness, &format!("{origin}/attachments/1f"), ready);
    let mut asked: Vec<_> = heard.try_iter().collect();
    asked.sort();
    assert_eq!(asked, ["/attachments/1f", "/own.png"]);
    // The others say whose they are, and nothing was asked there.
    assert!(unheard.try_recv().is_err());
    harness.get_by_label("Load image from 127.0.0.1 · one");
    harness
        .get_by_label("Load image from 127.0.0.1 · two")
        .click();
    wait_for(&mut harness, &format!("{elsewhere}/2.png"), ready);
    // The click loaded that one alone.
    assert_eq!(unheard.try_iter().collect::<Vec<_>>(), ["/2.png"]);
    harness.get_by_label("Load image from 127.0.0.1 · one");
}

#[test]
fn a_redirect_out_of_the_forge_waits_for_a_click() {
    let (elsewhere, unheard) = site(|_| picture());
    let to = format!("HTTP/1.1 302 Found\r\nLocation: {elsewhere}/x.png\r\n\r\n");
    let (origin, heard) = site(move |_| to.clone().into_bytes());
    let address = format!("{origin}/moved.png");
    let text = format!("![moved]({address})");
    let mut harness = page(&text, "gitlab", &format!("{origin}/a/b/-/merge_requests/1"));
    wait_for(&mut harness, &address, |state| {
        matches!(state, MediaState::Refused)
    });
    harness.run_steps(20);
    assert_eq!(heard.try_iter().count(), 1);
    assert!(unheard.try_recv().is_err());
    harness
        .get_by_label("Load image from 127.0.0.1 · moved")
        .click();
    wait_for(&mut harness, &address, ready);
    assert_eq!(unheard.try_iter().collect::<Vec<_>>(), ["/x.png"]);
}

#[test]
fn an_image_the_forge_refuses_opens_in_the_browser_and_is_not_asked_again() {
    let (origin, heard) = site(|_| b"HTTP/1.1 404 Not Found\r\n\r\n".to_vec());
    let address = format!("{origin}/private.png");
    let text = format!("![private]({address})");
    let mut harness = page(&text, "forgejo", &format!("{origin}/a/b/pulls/1"));
    wait_for(&mut harness, &address, |state| {
        matches!(state, MediaState::Failed)
    });
    harness.run_steps(50);
    assert_eq!(heard.try_iter().count(), 1);
    harness.get_by_label(OPEN_IMAGE).click();
    harness.run_steps(2);
    assert_eq!(harness.state().opened.as_deref(), Some(&address[..]));
    assert_eq!(heard.try_iter().count(), 0);
}

#[test]
fn an_image_that_only_looks_like_the_forges_waits() {
    let addresses = [
        "https://githubusercontent.com.evil.example/x.png",
        "https://evilgithubusercontent.com/x.png",
        "https://github.com@evil.example/user-attachments/assets/1",
        "https://github.com:8443/user-attachments/assets/1",
        "http://github.com/user-attachments/assets/1",
    ];
    let text: String = addresses
        .iter()
        .map(|at| format!("![]({at})\n\n"))
        .collect();
    let mut harness = github(&text);
    harness.run_steps(3);
    let said = drawn(&harness);
    for (address, host) in addresses.iter().zip([
        "githubusercontent.com.evil.example",
        "evilgithubusercontent.com",
        "evil.example",
        "github.com",
        "github.com",
    ]) {
        assert!(
            said.contains(&format!("Load image from {host}\n")),
            "{said}"
        );
        assert!(
            media_state(&format!("md-direct:{address}")).is_none(),
            "{address}"
        );
    }
}

/// What a screen reader says of what waits, which starts with `words`.
fn waiting(harness: &Harness<'_, Page>, words: &str) -> Vec<String> {
    let named = harness.query_all_by(|node| {
        let label = node.label();
        label.is_some_and(|label| label.starts_with(words))
    });
    named
        .filter_map(|node| node.accesskit_node().label())
        .collect()
}

#[test]
fn an_image_among_words_is_there_wherever_it_stands() {
    for (text, alts, words) in [
        (
            "![one](https://evil.example/1.png)\n![two](https://evil.example/2.png)",
            &["one", "two"][..],
            "",
        ),
        (
            "![](https://evil.example/1.png)\n![](https://evil.example/2.png)",
            &["", ""],
            "",
        ),
        (
            "Before: ![one](https://evil.example/1.png) and after",
            &["one"],
            "Before:\nand after\n",
        ),
        (
            "| Before | After |\n|---|---|\n| ![one](https://evil.example/1.png) | \
             so ![two](https://evil.example/2.png) |",
            &["one", "two"],
            "Before\nAfter\nso\n",
        ),
        (
            "[![CI](https://evil.example/badge.svg)](https://evil.example/ci)",
            &["CI"],
            "",
        ),
        (
            "[![](https://evil.example/badge.svg)](https://evil.example/ci)",
            &[""],
            "",
        ),
        (
            "<img width=\"400\" src=\"https://evil.example/1.png\"> \
             <img src=\"https://evil.example/2.png\">",
            &["", ""],
            "",
        ),
        (
            "<p align=\"center\">So <img src=\"https://evil.example/1.png\" alt=\"logo\"></p>",
            &["logo"],
            "So\n",
        ),
        ("- ![one](https://evil.example/1.png)", &["one"], ""),
        (
            "- a ![one](https://evil.example/1.png)\n- b",
            &["one"],
            "a\nb\n",
        ),
        ("> ![one](https://evil.example/1.png)", &["one"], ""),
        (
            "# Look ![one](https://evil.example/1.png)",
            &["one"],
            "Look\n",
        ),
        (
            "Said[^1].\n\n[^1]: ![one](https://evil.example/1.png)",
            &["one"],
            "",
        ),
    ] {
        let harness = github(text);
        let chips: Vec<String> = alts
            .iter()
            .map(|alt| match *alt {
                "" => "Load image from evil.example".to_owned(),
                alt => format!("Load image from evil.example · {alt}"),
            })
            .collect();
        assert_eq!(waiting(&harness, "Load image"), chips, "{text}");
        let said = drawn(&harness);
        for word in words.lines() {
            assert!(said.lines().any(|line| line == word), "{word}: {said}");
        }
        for image in ["1.png", "2.png", "badge.svg"] {
            let key = format!("md-direct:https://evil.example/{image}");
            assert!(media_state(&key).is_none(), "{text}");
        }
    }
    // A summary has no room for one: its name stands for it.
    let text = "<details><summary>Shots <img src=\"https://evil.example/s.png\" alt=\"s\"></summary>\n\n\
                ![one](https://evil.example/1.png)\n\n</details>";
    let mut harness = github(text);
    assert!(drawn(&harness).contains("Shots s"), "{}", drawn(&harness));
    for key in [egui::Key::Tab, egui::Key::Enter] {
        harness.key_press(key);
        harness.run_steps(4);
    }
    let chips = waiting(&harness, "Load image");
    assert_eq!(chips, ["Load image from evil.example · one"]);
}

/// A picture wider than any column.
fn wide() -> Vec<u8> {
    let mut png = Vec::new();
    image::RgbaImage::new(3_000, 200)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", png.len());
    [head.into_bytes(), png].concat()
}

#[test]
fn an_image_of_the_forge_loads_by_itself_among_words_and_stays_in_its_cell() {
    let (origin, heard) = site(|_| wide());
    let text = format!(
        "Look: ![line]({origin}/line.png)\n\n- ![item]({origin}/item.png)\n\n\
         | Before | After | Words |\n|---|---|---|\n\
         | ![before]({origin}/before.png) | ![after]({origin}/after.png) | some |"
    );
    let mut harness = page(&text, "forgejo", &format!("{origin}/a/b/pulls/1"));
    for name in ["line", "item", "before", "after"] {
        wait_for(&mut harness, &format!("{origin}/{name}.png"), ready);
    }
    assert_eq!(heard.try_iter().count(), 4);
    harness.run_steps(3);
    let place = |name: &str| harness.get_by_label(&format!("Show {name}")).rect();
    let words = |wanted: &str| {
        let shapes = harness.output().shapes.iter();
        let mut texts = shapes.filter_map(|shape| match &shape.shape {
            Shape::Text(text) if text.galley.text() == wanted => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            _ => None,
        });
        texts.next().unwrap_or_else(|| panic!("no {wanted}"))
    };
    // Side by side, each under the name of its column, and not over the next.
    let (before, after) = (place("before"), place("after"));
    assert_eq!(before.top(), after.top());
    assert!(before.left() >= words("Before").left() - 1.0, "{before:?}");
    assert!(before.right() <= words("After").left(), "{before:?}");
    assert!(after.left() >= words("After").left() - 1.0, "{after:?}");
    assert!(after.right() <= words("Words").left(), "{after:?}");
    assert!(before.width() > 40.0 && before.height() > 2.0, "{before:?}");
    // Those of a line and of an item fill what they have.
    assert!(place("line").top() > words("Look:").bottom() - 4.0);
    assert!(place("line").right() <= 700.0 && place("item").right() <= 700.0);
}

#[test]
fn an_image_in_a_link_opens_the_link_once_it_is_loaded() {
    let (origin, heard) = site(|path| match path {
        "/gone.png" => b"HTTP/1.1 404 Not Found\r\n\r\n".to_vec(),
        _ => picture(),
    });
    let text = format!(
        "[![CI]({origin}/badge.png)](https://ci.example/run) \
         [![]({origin}/bare.png)](https://bare.example/) \
         [![gone]({origin}/gone.png)](https://gone.example/) \
         [![here](badge.svg)](https://here.example/)\n\n\
         | a |\n|---|\n| [![cell]({origin}/cell.png)](https://cell.example/) |"
    );
    // The forge's own load by themselves; elsewhere the first click loads the image alone.
    let mut own = page(&text, "gitlab", &format!("{origin}/a/b/-/merge_requests/1"));
    wait_for(&mut own, &format!("{origin}/badge.png"), ready);
    wait_for(&mut own, &format!("{origin}/bare.png"), ready);
    wait_for(&mut own, &format!("{origin}/cell.png"), ready);
    wait_for(&mut own, &format!("{origin}/gone.png"), |state| {
        matches!(state, MediaState::Failed)
    });
    assert_eq!(heard.try_iter().count(), 4);
    for (name, address) in [
        ("CI (ci.example)", "https://ci.example/run"),
        ("Image (bare.example)", "https://bare.example/"),
        ("cell (cell.example)", "https://cell.example/"),
        (
            "Image unavailable · Open its link (gone.example)",
            "https://gone.example/",
        ),
        (
            "Image unavailable · here (here.example)",
            "https://here.example/",
        ),
    ] {
        own.get_by_label(name).hover();
        own.run_steps(2);
        let host = address.split('/').nth(2).expect("a host");
        assert!(drawn(&own).contains(&format!("{host}\n")), "{name}");
        assert_eq!(own.state().opened, None);
        own.get_by_label(name).click();
        own.run_steps(2);
        assert_eq!(own.state_mut().opened.take().as_deref(), Some(address));
    }

    let (elsewhere, heard) = site(|_| picture());
    let mut harness = github(&format!(
        "[![CI]({elsewhere}/other.png)](https://ci.example/run)"
    ));
    harness
        .get_by_label("Load image from 127.0.0.1 · CI")
        .click();
    wait_for(&mut harness, &format!("{elsewhere}/other.png"), ready);
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), ["/other.png"]);
    assert_eq!(harness.state().opened, None);
    // The keyboard is still on it.
    harness.get_by_label("CI (ci.example)").focus();
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    let opened = harness.state().opened.as_deref();
    assert_eq!(opened, Some("https://ci.example/run"));
}

#[test]
fn an_image_in_a_link_opens_nothing_before_it_shows_nor_what_is_not_on_the_web() {
    mark_loading("md-direct:https://cdn.example/slow.png");
    let mut harness = github("[![slow](https://cdn.example/slow.png)](https://ci.example/)");
    harness.get_by_label("Loading slow").click();
    harness.run_steps(2);
    assert_eq!(harness.state().opened, None);

    let (origin, _heard) = site(|_| picture());
    let links = ["javascript:alert(1)", "/etc/passwd", "file:///etc/passwd"];
    let one = |(at, link)| format!("[![at {at}]({origin}/{at}.png)]({link})\n\n");
    let text: String = links.iter().enumerate().map(one).collect();
    let mut harness = page(&text, "forgejo", &format!("{origin}/a/b/pulls/1"));
    for at in 0..links.len() {
        wait_for(&mut harness, &format!("{origin}/{at}.png"), ready);
        harness.get_by_label(&format!("Show at {at}"));
    }
}

#[test]
fn a_cell_shows_a_few_images_and_says_there_are_more() {
    let many: String = (0..12)
        .map(|n| format!("![{n}](https://cdn.example/{n}.png) "))
        .collect();
    let harness = github(&format!("| a |\n|---|\n| {many} |"));
    assert_eq!(waiting(&harness, "Load image").len(), 8);
    assert!(drawn(&harness).contains("…\n"), "{}", drawn(&harness));
}

#[test]
fn the_keyboard_reaches_an_image_far_in_the_text() {
    let long: String = (0..200).map(|n| format!("Paragraph {n}.\n\n")).collect();
    let mut harness = github(&(long + "![far](https://cdn.example/far.png)"));
    harness.key_press(egui::Key::Tab);
    harness.run_steps(8);
    let chip = harness.get_by_label("Load image from cdn.example · far");
    assert!(chip.is_focused());
}

/// An answer's images follow ADR-0072's own rule, and are drawn as they were.
#[test]
fn an_agents_answer_is_read_as_before_after_a_strangers_text() {
    let text = "See ![chart](https://evil.example/c.png) and `src/main.rs:12`\n\n\
                ![alone](https://evil.example/a.png)\n\n\
                [![badge](https://evil.example/b.png)](https://ci.example/)\n\n\
                | a |\n|---|\n| ![cell](https://evil.example/d.png) |";
    let before = format!("{:?}", parse_with(text, false));
    let harness = github(text);
    assert_eq!(waiting(&harness, "Load image").len(), 4);
    let answer = parse_with(text, false);
    assert_eq!(format!("{answer:?}"), before);
    let words = |inlines: &[Inline]| super::super::plain(inlines);
    let [
        Block::Paragraph(line),
        Block::Image(alone),
        Block::Paragraph(badge),
        Block::Table { rows, .. },
    ] = &answer[..]
    else {
        panic!("{answer:?}");
    };
    let own_images = format!("{line:?}{badge:?}{rows:?}").contains("Image(");
    assert!(!own_images, "{answer:?}");
    assert_eq!(words(line), "See chart and src/main.rs:12");
    assert!(matches!(line.last(), Some(Inline::File(_))), "{line:?}");
    assert_eq!((&alone.alt[..], &alone.link), ("alone", &None));
    assert_eq!(words(badge), "badge");
    assert_eq!(words(&rows[0][0]), "cell");
}

#[test]
fn an_image_is_never_a_file_nor_in_the_text_itself() {
    let harness = github(
        "![a](/etc/passwd.png)\n\n![b](file:///x.png)\n\n![c](data:image/png;base64,AAAA)\n\n\
         ![d](x.png)",
    );
    let said = drawn(&harness);
    for alt in ["a", "b", "c", "d"] {
        assert!(
            said.contains(&format!("Image unavailable · {alt}\n")),
            "{said}"
        );
    }
}

#[test]
fn a_video_waits_for_a_click_even_on_the_forge() {
    let harness = github("![demo](https://github.com/user-attachments/assets/demo.mp4)");
    harness.get_by_label("Load video from github.com · demo");
}

/// The galleys laid out for what is in view, once it is still: the colours of code come from another
/// thread, and the frame that gets them holds its lines twice, plain and coloured.
fn laid_out(harness: &mut Harness<'_, Page>) -> usize {
    let (mut galleys, mut same) = (0, 0);
    for _ in 0..500 {
        harness.run_steps(1);
        let now = harness.ctx.fonts(|fonts| fonts.num_galleys_in_cache());
        same = if now == galleys { same + 1 } else { 0 };
        galleys = now;
        if same == 5 {
            return galleys;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("never still: {galleys} galleys");
}

/// Waits for a long text, read beside the interface's thread.
fn read_through(harness: &mut Harness<'_, Page>) {
    for _ in 0..3_000 {
        harness.run_steps(1);
        if !drawn(harness).contains("Reading…") {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the text was never read");
}

#[test]
fn only_what_is_in_view_of_a_megabyte_is_laid_out() {
    // No two alike: what is laid out once would be counted once.
    let many = |count: usize, part: fn(usize) -> String| (0..count).map(part).collect::<String>();
    let row = |row: usize| {
        let cells: String = (0..20).map(|cell| format!(" {row}.{cell} |")).collect();
        format!("|{cells}\n")
    };
    let table =
        format!("{}|{}\n", row(0), "---|".repeat(20)) + &(1..7_000).map(row).collect::<String>();
    let texts = [
        ("one line", many(150_000, |n| format!("w{n} "))),
        ("a line without a space", many(150_000, |n| format!("w{n}"))),
        (
            "paragraphs",
            many(50_000, |n| format!("Some words, {n}.\n\n")),
        ),
        ("a list", many(90_000, |n| format!("- item {n}\n"))),
        ("lines", many(90_000, |n| format!("line {n}\\\n"))),
        (
            "code",
            format!(
                "```rust\n{}```",
                many(60_000, |n| format!("let a = {n};\n"))
            ),
        ),
        (
            "a line of code",
            format!("```\n{}\n```", many(150_000, |n| format!("w{n}"))),
        ),
        (
            "inline code",
            format!("`{}`", many(150_000, |n| format!("w{n}"))),
        ),
        (
            "links",
            many(35_000, |n| format!("[w{n}](https://a.example/{n}) ")),
        ),
        (
            "images",
            many(30_000, |n| format!("![w{n}](https://a.example/{n}.png) ")),
        ),
        (
            "a quote",
            format!("> {}", many(150_000, |n| format!("w{n} "))),
        ),
        ("nested", format!("{} deep", ">".repeat(1_000_000))),
        ("hidden", many(100_000, |n| format!("w{n}\u{200b}"))),
        ("headings", many(100_000, |n| format!("# w{n}\n"))),
        (
            "notes",
            many(40_000, |n| format!("[^{n}] ")) + &many(40_000, |n| format!("\n\n[^{n}]: b{n}")),
        ),
        ("a table", table),
    ];
    for (what, text) in texts {
        let mut harness = github(&text);
        read_through(&mut harness);
        let looks = |harness: &mut Harness<'static, Page>, place: &str| {
            let galleys = laid_out(harness);
            let characters = drawn(harness).trim().chars().count();
            // A table measures each cell for its columns before it lays it out.
            let most = if what == "a table" { 1_600 } else { 300 };
            assert!(galleys < most, "{what}, {place}: {galleys} galleys");
            assert!(
                (4..40_000).contains(&characters),
                "{what}, {place}: {characters}"
            );
        };
        looks(&mut harness, "at its top");
        let area = harness.state().area.unwrap();
        let mut state = State::load(&harness.ctx, area).unwrap();
        state.offset.y = 20_000.0;
        state.store(&harness.ctx, area);
        looks(&mut harness, "inside");
    }
}

#[test]
fn a_text_is_cut_without_losing_any() {
    let line = "word ".repeat(1_000);
    let long = "é".repeat(5_000);
    let text = format!("{line}**{long}** `{long}` [{long}](https://a.example/)");
    READING.set(true);
    let blocks = tame(parse_with(&text, false));
    READING.set(false);
    let [Block::Group { blocks, gap }] = &blocks[..] else {
        panic!("one piece");
    };
    assert_eq!(*gap, Some(0.0));
    let mut whole = String::new();
    for piece in blocks {
        let Block::Paragraph(inlines) = piece else {
            panic!("{piece:?}");
        };
        let piece = super::super::plain(inlines);
        assert!(piece.chars().count() <= PIECE);
        whole.push_str(&piece);
    }
    assert_eq!(whole, format!("{line}{long} {long} {long}"));
    // The whole of a long block of code is what its copy takes.
    let code = "a line\n".repeat(1_000);
    let Block::Group { blocks: parts, .. } = tame_code("rust", &code, "") else {
        panic!("one part");
    };
    let mut texts = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let Block::Code {
            code: text, part, ..
        } = part
        else {
            panic!("{part:?}");
        };
        let part = part.as_ref().unwrap();
        assert_eq!(
            (part.first, part.last),
            (index == 0, index + 1 == parts.len())
        );
        assert_eq!(&part.whole[..], code);
        texts.push(&text[..]);
    }
    assert_eq!(texts.join("\n"), code);
}

#[test]
fn a_link_within_the_text_finds_its_place_out_of_view() {
    let filler = "Some words.\n\n".repeat(400);
    let mut harness = github(&format!("[go](#the-end)\n\n{filler}# The end\n\nHere."));
    assert!(!drawn(&harness).contains("The end"));
    harness.get_by_label("go (In this text)").click();
    harness.run_steps(60);
    assert!(drawn(&harness).contains("The end"));
    assert_eq!(harness.state().opened, None);
    // A place that is nowhere is looked for once.
    let mut harness = github("[go](#nowhere)");
    harness.get_by_label("go (In this text)").click();
    harness.run_steps(5);
    let id = Id::new("strangers").with(harness.state().body.key());
    let left = |id: Id| harness.ctx.data(|data| data.get_temp::<String>(id));
    assert_eq!(
        (left(id.with(FRAGMENT)), left(Id::new(FRAGMENT))),
        (None, None)
    );
}

#[test]
fn the_text_is_read_once_and_not_kept_for_ever() {
    let ctx = egui::Context::default();
    let body = Body::new("once");
    let first = read(&ctx, &body, false);
    assert!(Arc::ptr_eq(&first, &read(&ctx, &body, false)));
    // Its lines break as its forge has them: another reading.
    assert!(!Arc::ptr_eq(&first, &read(&ctx, &body, true)));
    for frame in 0..5 {
        for index in 0..KEPT {
            read(&ctx, &Body::new(&format!("{frame} {index}")), false);
        }
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
            output.textures_delta.clear();
        }
    }
    assert!(!Arc::ptr_eq(&first, &read(&ctx, &body, false)));
}
