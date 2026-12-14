# Pluto's logo

`pluto.svg` is Pluto's logo: an amber planet with rounded lobes, circled by a ring. A vector
outline clips a raster texture embedded in the file, which is why it weighs about 1 MB.

It is not under the code's license, MIT: its author keeps its rights
([ADR-0013](../../docs/adr/0013-plutos-logo.md)). You may show it, unchanged, to refer to Pluto: in
an article, a talk, or a page that links to it. You may not use it, or something close to it, as
the logo of another project, a fork of Pluto included, nor so as to suggest that a project is Pluto
or endorsed by it.

The applications draw `pluto.png`, the logo rendered from `pluto.svg` and cropped to the planet,
512 pixels wide ([ADR-0084](../../docs/adr/0084-carbonfox-and-the-amber-logo-in-the-frozen-apps.md)).
It is under the same terms, as are the Android icons made from the logo (`android/icon/`). To render
it again after changing the SVG:

```sh
nix shell nixpkgs#resvg nixpkgs#imagemagick nixpkgs#oxipng -c sh -c '
  resvg -w 1254 pluto.svg /tmp/pluto-full.png
  magick /tmp/pluto-full.png -trim +repage -filter Lanczos -resize 512x pluto.png
  oxipng -q -o 4 --strip safe pluto.png'
```

`frozen/src/ui/logo.rs` assumes its width over height, 512 by 404; a test checks it.
