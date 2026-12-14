# Launcher icon

`icon.svg` is the app icon: Pluto's logo (`assets/logo/pluto.svg`, under its own terms,
`assets/logo/README.md`) on Carbonfox's base. The adaptive icon Android draws in its launcher
mask splits it in two: `background.svg` (the base, full bleed) and `foreground.svg` (the logo,
inside the mask's safe zone); the splash screen shows the foreground too. The SVGs place the
logo's own file, so they render with resvg, which loads it beside them. `ic_stat_pluto.xml`, the
status bar's mark, is the logo's silhouette, the outline its SVG clips the texture with.

The PNGs live in `app/src/main/res`. `drawable-nodpi/pluto_logo.png`, the logo the app draws, is a
copy of `assets/logo/pluto.png`. To render them again after changing an SVG or the logo:

```sh
cd android/icon
res=../app/src/main/res
nix shell nixpkgs#resvg nixpkgs#oxipng -c sh -c '
  resvg -w 432 -h 432 foreground.svg $0/drawable-nodpi/ic_launcher_foreground.png
  resvg -w 432 -h 432 background.svg $0/drawable-nodpi/ic_launcher_background.png
  for p in mdpi:48 hdpi:72 xhdpi:96 xxhdpi:144 xxxhdpi:192; do
    resvg -w ${p#*:} -h ${p#*:} icon.svg $0/mipmap-${p%:*}/ic_launcher.png
  done
  cp ../../assets/logo/pluto.png $0/drawable-nodpi/pluto_logo.png
  oxipng -q -o 4 --strip safe $0/drawable-nodpi/*.png $0/mipmap-*/ic_launcher.png' "$res"
```
