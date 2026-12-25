# 0104. Mathematics are drawn through RaTeX

- Status: Accepted
- Date: 2026-12-25

## Context

T3 Code renders the mathematics of an answer (inventory row 3.12): LaTeX between `$…$`, `$$…$$`,
`\(…\)`, `\[…\]` and in `math` blocks, behind the setting "Render math". Its web client uses KaTeX,
which is JavaScript. Pluto's client shows the LaTeX as it was written. A native client needs a
typesetter of its own, and writing one is months of work.

Crates.io was read on 2026-12-25 for typesetters in Rust that need no JavaScript engine.

## Decision

Pluto typesets mathematics with RaTeX (`ratex-parser`, `ratex-layout` and the crates they need,
MIT), with the KaTeX fonts it packages. RaTeX follows KaTeX: the same LaTeX is accepted as in T3,
and it looks the same.

RaTeX gives a list of what to draw: glyphs, rules and paths with their places. Pluto draws that
list itself. Nothing of RaTeX knows the client's UI framework.

A formula RaTeX refuses is shown as its LaTeX, never as an error in place of the answer. Copying a
formula gives its LaTeX back.

## Alternatives considered

- **`latex-rust`**: one crate that draws straight into egui. Rejected: nearly all its downloads
  date from the last weeks and four of its fifteen versions were withdrawn; it is tied to one exact
  version of egui, so each update of egui would wait for it; and it would not serve on uwui.
- **Typst**, with a converter from LaTeX: a whole typesetting system, far larger than the need, and
  a second grammar between the answer and the page.
- **A JavaScript engine for KaTeX itself**: T3's exact rendering, at the cost of an interpreter in
  a client that has none.
- **No rendering**: no dependency, and the row cut. Rejected by the owner.

## Consequences

- A handful of small crates and the KaTeX fonts (a crate of about 300 KB) enter the client. The
  fonts keep their own license, recorded in `NOTICE.md` when they enter.
- The drawing code is Pluto's, written once for egui and again for uwui; the typesetting is shared.
- RaTeX is young: version 0.1, twenty-four releases so far. Pluto pins its version, and an update
  is read before it is taken.

## Validation and reconsideration

RaTeX's code is read before it enters: what it reads, what it allocates for a hostile formula, and
that it reaches neither the network nor the disk beyond its fonts. A formula of 100,000 characters
and one nested 1,000 deep are bounded in time and memory by a test. KaTeX's own examples are drawn
and compared with T3's. Reconsider if RaTeX stops being maintained, or if reading its code finds a
fault that cannot be fenced: the row then goes back to the owner.
