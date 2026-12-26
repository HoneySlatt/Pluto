# Notices

Pluto's new code is under MIT OR Apache-2.0, at your choice (`LICENSE-MIT`, `LICENSE-APACHE`).
The root crate (the egui client), `pluto-core`, `pluto-ffi` and `uniffi-bindgen` are under MIT
alone, as their manifests declare: the egui client and `pluto-core` port the client of
[T3 Code](https://t3.codes) (MIT, Copyright (c) 2026 T3 Tools Inc.), whose notice `LICENSE-MIT`
keeps. The notice leaves once no code taken from T3 remains, at Stage 5
([ROADMAP](docs/ROADMAP.md)).

Pluto's logo (`assets/logo/pluto.svg`, the `pluto.png` rendered from it, and the Android app's
icons and `docs/design/desktop/parts/logo.webp` made from it) is not under MIT: its author keeps its rights, and
`assets/logo/README.md` says how it may be shown.

Bundled assets and their licenses:

| Asset | Source | License | Text |
| --- | --- | --- | --- |
| DeepSeek provider mark (`provider-deepseek.svg`, desktop and Android) | [DeepSeek Harness v0.2.1-rc.3](https://github.com/deepseek-ai/deepseek-harness), `website/public/favicon.svg` | MIT; trademark retained by DeepSeek | `assets/DEEPSEEK-LICENSE` |
| Geist, Geist Mono fonts, in `docs/design/desktop` too | Vercel | SIL OFL 1.1 | `assets/fonts/OFL.txt` |
| KaTeX fonts, for mathematics, from the crate `ratex-katex-fonts` 0.1.16 | Design Science, Inc.; Khan Academy | SIL OFL 1.1 | `assets/fonts/KATEX-OFL.txt` |
| Lucide icons (`assets/icons`, `assets/lucide`, `docs/design/desktop/parts/icons`) | Lucide Contributors | ISC (portions MIT, Feather) | `assets/icons/LUCIDE-LICENSE` |
| `diffs-symbol-*` file status icons | @pierre/diffs | Apache-2.0 | `assets/PIERRE-DIFFS-LICENSE` |
| `lang-*` file type icons, recolored white (`scripts/gen-lang-icons.mjs`) | @pierre/trees | Apache-2.0 | `assets/PIERRE-DIFFS-LICENSE` (same text), `assets/PIERRE-TREES-NOTICE.md` |
| NixOS's snowflake (`docs/design/desktop/parts/projects/nixos.svg`) | [NixOS artwork](https://github.com/NixOS/nixos-artwork) | CC BY 4.0; it names a project in a drawing | — |
| pierre-dark code theme | @pierre/theme | MIT | `assets/PIERRE-THEME-LICENSE` |

The provider logos (`assets/icons/provider-*`, `claude.svg`, `openai.svg`,
and their copies in `frozen/crates/pluto-ffi/assets/marks` and
`docs/design/desktop/parts/icons`) are trademarks of their owners
(Anthropic, OpenAI, Google, Moonshot AI, Mistral AI, Zhipu AI, xAI, GitHub,
Anysphere, Ollama, DeepSeek and the others shown). They only identify each provider;
Pluto is not affiliated with these companies.

The Rust crates the programs link keep their own licenses; their notices are
generated with cargo-about (`android/app/notice.gradle.kts` for the Android app,
shown on its Open source licenses page).
