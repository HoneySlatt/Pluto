//! Twenty formulas of KaTeX's documentation, to look at: `PLUTO_MATH_SNAPSHOT_DIR=<folder>` writes them.

use super::*;

/// From "Supported functions" and the front page of katex.org.
const FORMULAS: [&str; 20] = [
    r"\displaystyle \int_{-\infty}^\infty \hat f(\xi)\,e^{2 \pi i \xi x} \,d\xi",
    r"\left( \sum_{k=1}^n a_k b_k \right)^2 \leq \left( \sum_{k=1}^n a_k^2 \right) \left( \sum_{k=1}^n b_k^2 \right)",
    r"\frac{1}{\Bigl(\sqrt{\phi \sqrt{5}}-\phi\Bigr) e^{\frac25 \pi}} = 1+\frac{e^{-2\pi}} {1+\frac{e^{-4\pi}} {1+\frac{e^{-6\pi}} {1+\cdots}}}",
    r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
    r"\begin{cases} a &\text{if } b \\ c &\text{if } d \end{cases}",
    r"\begin{aligned} 10&x+ &3&y = 2 \\ 3&x+&13&y = 4 \end{aligned}",
    r"\begin{array}{c:c:c} a & b & c \\ \hline d & e & f \\ \hdashline g & h & i \end{array}",
    r"\overbrace{x+\cdots+x}^{n\text{ times}} \quad \underbrace{a+b}_{\text{note}}",
    r"\widehat{ABC} \quad \overrightarrow{AB} \quad \tilde{a} \quad \ddot{o} \quad \vec{F}",
    r"\sqrt[3]{x^3+y^3 \over 2} \quad \sqrt{\smash[b]{y}}",
    r"\oint_C \vec{B}\cdot d\vec{l} \quad \iiint \quad \prod_{i=1}^{n} \quad \bigcup_{j}",
    r"A \xrightarrow[under]{over} B \quad X \xleftrightarrow{abc} Y",
    r"\mathbb{R} \; \mathcal{L} \; \mathfrak{g} \; \mathscr{P} \; \mathbf{v} \; \mathsf{T} \; \mathtt{x}",
    r"\lim_{x \to 0} \frac{\sin x}{x} = 1, \quad \operatorname*{arg\,max}_\theta f(\theta)",
    r"\textcolor{#228B22}{F=ma} \quad \colorbox{aqua}{$F=ma$} \quad \boxed{\pi=\frac c d}",
    r"\cancel{5} \quad \bcancel{5} \quad \xcancel{ABC} \quad \sout{abc} \quad \phase{-78^\circ}",
    r"\left.\frac{du}{dx}\right|_{x=0} \quad \Biggl\{ \bigl[ \lvert x \rvert \bigr] \Biggr\}",
    r"\alpha\beta\gamma\delta\epsilon\varepsilon\zeta\eta\theta\Gamma\Delta\Theta\Lambda\Xi\Omega",
    r"\forall x \in X, \; \exists y \leq \epsilon \; \therefore a \not= b \iff p \Rightarrow q \nmid r",
    r"\begin{CD} A @>a>> B \\ @VbVV @AAcA \\ C @= D \end{CD}",
];

/// The client has one look, dark; what draws on a light page has its words' colour all the same.
const LOOKS: [(&str, Option<(Color32, Color32)>); 2] = [
    ("dark", None),
    (
        "light",
        Some((Color32::from_rgb(38, 38, 38), Color32::WHITE)),
    ),
];

#[test]
fn the_formulas_of_katex_are_drawn() {
    let folder = std::env::var("PLUTO_MATH_SNAPSHOT_DIR").ok();
    for (look, colors) in LOOKS {
        for scale in [1.0, 2.0] {
            for (part, some) in FORMULAS.chunks(5).enumerate() {
                let lines = some.iter().map(|tex| {
                    // `$` within one would close it.
                    format!("- Inline \\({tex}\\) among words, then \\[{tex}\\]\n")
                });
                let answer = Answer {
                    text: lines.collect(),
                    streaming: false,
                    math: true,
                    thread: Some("a"),
                    width: 860.0,
                    height: 0.0,
                    scroll: 0.0,
                    colors,
                };
                let mut page = page(answer, scale);
                typeset(&mut page);
                let words = seen(&page);
                assert!(!words.contains('\\'), "{words}");
                assert_eq!(store(&page, Store::kept).0, 2 * some.len());
                if let Some(folder) = &folder {
                    let height = page.state().height + 20.0;
                    page.set_size(vec2(900.0, height));
                    page.run_steps(3);
                    let picture = page.render().expect("the picture");
                    let name = format!("katex-{look}-{scale}-{part}.png");
                    let file = std::path::Path::new(folder).join(name);
                    picture.save(file).expect("the file");
                }
            }
        }
    }
}
