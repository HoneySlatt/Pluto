#!/usr/bin/env python3
"""Writes the page whole, `capsule.html`, in one file that opens from the disk: fonts, icons, logos,
styles and scripts inside.

    python3 docs/design/desktop/build.py
"""
import base64, pathlib, re

here = pathlib.Path(__file__).resolve().parent
parts = here / "parts"
b64 = lambda p: base64.b64encode(p.read_bytes()).decode()
FONTS = {"geist-400": ("Geist", 400), "geist-500": ("Geist", 500), "geist-600": ("Geist", 600),
         "mono-400": ("Geist Mono", 400), "mono-500": ("Geist Mono", 500)}


def icons(text):
    out = []
    for svg in sorted((parts / "icons").glob("*.svg")):
        if f'"{svg.stem}"' in text:
            raw = svg.read_text()
            box = re.search(r'viewBox="([^"]+)"', raw)[1]
            inner = re.sub(r"\s+", " ", re.search(r"<svg[^>]*>(.*)</svg>", raw, re.S)[1]).strip()
            inner = re.sub(r' (fill|stroke)="#[0-9a-fA-F]+"', "", inner)
            out.append(f'"{svg.stem}":["{box}",{inner!r}]')
    return "window.ICONS={" + ",".join(out) + "};"



# What a logo shows at 20 pixels: x, y, width and height of its drawing, without its margins or a name too small to read.
FRAMES = {"uwui": (284, 228, 678, 532), "slatty": (200, 160, 854, 934)}


def projects():
    out = []
    for svg in sorted((parts / "projects").glob("*.svg")):
        raw = svg.read_text()
        if svg.stem in FRAMES:
            x, y, w, h = FRAMES[svg.stem]
            raw = re.sub(r'viewBox="[^"]+"', f'viewBox="{x} {y} {w} {h}"', re.sub(r' (width|height)="1254"', "", raw), count=1)
            raw = raw.replace("<svg ", f'<svg width="{w}" height="{h}" ', 1)
        out.append(f'"{svg.stem}":"data:image/svg+xml;base64,{base64.b64encode(raw.encode()).decode()}"')
    return "window.LOGOS={" + ",".join(out) + "};"


# In the order they are read: what each file needs stands before it.
SCRIPTS = ["data", "core", "bot", "ask", "read", "list", "pick", "msgs", "prefs", "make", "project",
           "dash", "crew", "top", "more", "surfaces", "capsule"]
STYLES = ["base", "capsule", "surfaces", "more", "top", "crew", "dash", "project", "make", "prefs",
          "msgs", "pick", "list", "bot"]

css = "".join((parts / f"{name}.css").read_text() for name in STYLES)
scripts = [(parts / f"{name}.js").read_text() for name in SCRIPTS]
title = re.search(r"// title: (.*)", scripts[-1])[1]
faces = "".join(f'@font-face{{font-family:"{f}";font-weight:{w};font-display:block;src:url(data:font/woff2;base64,{b64(parts / "fonts" / (n + ".woff2"))}) format("woff2")}}'
                for n, (f, w) in FONTS.items())
code = "".join(scripts[2:])
html = f"""<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>
<style>{faces}
{css}</style></head>
<body><div id="app"></div>
<script>{icons("".join(scripts))}{projects()}window.LOGO="data:image/webp;base64,{b64(parts / "logo.webp")}";
{scripts[0]}
{scripts[1]}
{code}</script></body></html>
"""
out = here / "capsule.html"
out.write_text(html)
print(out.name, len(html) // 1024, "KB")
