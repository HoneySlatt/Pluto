# 0084. Carbonfox and the amber logo in the frozen apps

- Status: Accepted; supersedes in part [0010](0010-todays-features-triaged.md) (what the frozen
  apps receive) and [0013](0013-plutos-logo.md) (when the logo becomes the applications' icon)
- Date: 2026-12-14

## Context

The egui client and the Android app are frozen until the end of Stage 5
([ADR-0010](0010-todays-features-triaged.md), [ADR-0038](0038-a-new-foundation-beside-the-fork.md)).
They drew Pluto's first look: near-black tinted violet, a violet glow behind the main area, violet
gradients on the primary buttons, and a violet pixel planet as the logo. The notifications showed
T3 Code's "TC" mark. The owner's logo, the amber planet of `assets/logo/pluto.svg`, appeared only
in the README: [ADR-0013](0013-plutos-logo.md) left it for the move to uwui, as the frozen apps
were about to be replaced and the logo's SVG, with its raster texture of about 1 MB, was too heavy
to draw as it is.

The owner uses both apps every day until Stage 5 and asked for the logo everywhere, and for the
Carbonfox of their desktop shell, Amane (`themes.conf`), in place of the violet.

## Decision

**The frozen apps receive only:**
- fixes;
- the triage's cuts;
- DeepSeek Harness ([ADR-0021](0021-deepseek-harness-in-todays-pluto.md));
- the owner's look: the Carbonfox palette and the amber logo, below.

They are never moved to Pluto's protocol ([ADR-0038](0038-a-new-foundation-beside-the-fork.md)).

**Carbonfox is the apps' one palette.** It takes Amane's Carbonfox values: base `#161616`, mantle
`#121212`, surfaces `#222222` and `#2a2a2a`, text `#f2f4f8`, grays for muted text and icons, a
light gray accent (`#dfdfe0`, white on hover). The look is flat: no glow and no gradient. The
warnings, errors and diffs keep their colors, which carry meaning. The desktop's values are in
`frozen/src/theme.rs` (`PLUTO`), the phone's in `ui/Theme.kt` (`P`).

**The amber logo is the logo everywhere, now.** It replaces the pixel planet in both apps, T3's
mark in the desktop's notifications, and the Android app's launcher icon, splash screen and status
bar mark. Both apps draw one PNG, `assets/logo/pluto.png`, rendered once from the SVG and cropped
to the planet. The desktop resamples it to each size it shows, once per size. The logo keeps its
author's rights (ADR-0013).

## Alternatives considered

- **Waiting for uwui**, as ADR-0013 planned: no work on code about to go, but the owner looks at the
  violet look and the old logo every day until Stage 5.
- **Carbonfox from nightfox.nvim**, the original: colored accents (blue `#78a9ff`, magenta), not
  the owner's desktop, whose Carbonfox is monochrome.
- **Drawing the SVG itself at each size**: no PNG to keep in step, but parsing 1 MB of SVG, its
  base64 texture included, at each size, for no better result at the sizes shown.

## Consequences

- The apps look like the owner's desktop. Pluto's look on uwui is still to decide
  ([ADR-0016](0016-uwuis-decisions-of-2026-11-07-taken-by-pluto.md)); this palette is not that
  decision.
- `assets/icon.svg`, T3's mark, is gone. `assets/logo/README.md` says how to render the PNG again.
  `android/icon/README.md` does the same for the Android icons.
- The desktop binary and the APK each carry the 163 KB PNG.
- The desktop's notifications write their icon to a new name, `notification-icon.png`. The old
  `notification-icon.svg` stays in the cache, unread.

## Validation and reconsideration

The logo's tests check that it asks for no frame at rest and resamples to any size, edge sizes
included. The look was checked on the desktop client's screens that run without a server. Any
other change to the frozen apps' look is a new decision for the owner.
