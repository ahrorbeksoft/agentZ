#!/usr/bin/env python3
"""Generates agentZ's surface themes (`design/app-redesign` topic 2 B, `design/december-29`
topics 4 and 5) into ../curated/agentz.json.

Each surface is a small palette of the parts agentZ draws, mapped onto Zed's theme keys. What it
doesn't name (terminal colors, search matches, …) comes from Zed's One Dark or One Light
(`one/one.json`), and so do its syntax colors, unless `syntax.json` has the surface's own.

Every color of a word then goes through one step, `readable`: it gets lighter on a dark surface
or darker on a light one, its hue and strength kept, until it has 4.5:1 on each of the surface's
grounds. The palettes below are finished colors, so it changes nothing in them; it's there for a
color added later. `theme_colors.rs`' tests check the same in the app.

    python3 assets/themes/src/curated.py
"""

import json
import math
import os

HERE = os.path.dirname(os.path.abspath(__file__))
OUT_PATH = os.path.join(os.path.dirname(HERE), "curated", "agentz.json")

# A word's contrast with what's behind it: WCAG's 4.5 for body text, and a hair more, which the
# app loses where it doesn't round a see-through color to eight bits as `over` does.
READS = 4.52

# The least a chart color has against a card, WCAG's for graphics, is 3:1. In this order
# neighbors can be told apart with red- and green-blind eyes too, so don't reorder or replace one
# without checking again (`design/december-29/specs/spec-07.md`).
CHART_COLORS = {
    "dark": "#429ef5 #00958c #c79524 #ae87df #c24b71 #67b16d #686dd3 #bd6004".split(),
    "light": "#2868c6 #0b968b #b07d12 #7f4aa8 #d05779 #2b7d33 #7c7dd7 #b0440a".split(),
}

# sidebar, canvas (the thread), surface (groups of rows), raised (dialogs, menus, the composer),
# code; the text, the muted and the quietest one; the accent; the statuses; and the purple of
# Awaiting Input.
SURFACES = [
    {
        "name": "Neutral Dark", "appearance": "dark",
        "sidebar": "#131417", "canvas": "#191b1f", "surface": "#21242a", "raised": "#272b33", "code": "#121418",
        "text": "#f1f3f7", "muted": "#b6bcc8", "placeholder": "#8c93a1", "accent": "#4f86f7",
        "ok": "#6bc484", "warn": "#e5bc69", "err": "#e66e77", "info": "#6eb4f7", "purple": "#b97bd4",
    },
    {
        "name": "Warm Studio", "appearance": "dark",
        "sidebar": "#1c1b18", "canvas": "#24231f", "surface": "#2d2b26", "raised": "#34322c", "code": "#191815",
        "text": "#f0eee8", "muted": "#bcb8ae", "placeholder": "#9e9b92", "accent": "#d97757",
        "ok": "#7ec28b", "warn": "#e4be73", "err": "#e97a79", "info": "#74ade8", "purple": "#c083dc",
    },
    {
        "name": "Midnight Slate", "appearance": "dark",
        "sidebar": "#14161b", "canvas": "#1a1d24", "surface": "#222630", "raised": "#282d39", "code": "#12141a",
        "text": "#eef1f8", "muted": "#aeb6c8", "placeholder": "#8c95a9", "accent": "#639bff",
        "ok": "#72c88d", "warn": "#e7c172", "err": "#e87481", "info": "#639bff", "purple": "#bb7ed6",
    },
    {
        "name": "Pure Black", "appearance": "dark",
        "sidebar": "#000000", "canvas": "#0a0a0b", "surface": "#131315", "raised": "#1a1a1d", "code": "#060607",
        "text": "#f5f5f7", "muted": "#b4b4bc", "placeholder": "#888892", "accent": "#4f86f7",
        "ok": "#6bc484", "warn": "#e8bd68", "err": "#ea6c75", "info": "#6eb4f7", "purple": "#b477cf",
    },
    {
        "name": "Warm Paper", "appearance": "light",
        "sidebar": "#f1efe9", "canvas": "#f9f8f5", "surface": "#f3f1eb", "raised": "#ffffff", "code": "#f2f0e9",
        "text": "#1c1b18", "muted": "#57534a", "placeholder": "#656158", "accent": "#c96442",
        "ok": "#166f45", "warn": "#964f00", "err": "#bb2427", "info": "#1855dd", "purple": "#953c9d",
    },
    {
        "name": "Clean Light", "appearance": "light",
        "sidebar": "#f4f5f7", "canvas": "#ffffff", "surface": "#f6f7f9", "raised": "#ffffff", "code": "#f6f7f9",
        "text": "#111827", "muted": "#4b5563", "placeholder": "#5d6473", "accent": "#3b73f5",
        "ok": "#007432", "warn": "#a54a00", "err": "#cb0314", "info": "#1c59e0", "purple": "#983fa0",
    },
    # Atom's order, a sidebar darker than the thread, with Zed's texts and statuses.
    {
        "name": "One Dark", "appearance": "dark",
        "sidebar": "#21252b", "canvas": "#282c34", "surface": "#2c313a", "raised": "#31353d", "code": "#21252b",
        "text": "#dce0e5", "muted": "#b7bcc7", "placeholder": "#a0a3ae", "accent": "#74ade8",
        "ok": "#a1c181", "warn": "#dec184", "err": "#e8888c", "info": "#74ade8", "purple": "#ca8ce5",
    },
    {
        "name": "JetBrains Dark", "appearance": "dark",
        "sidebar": "#26282b", "canvas": "#1e1f22", "surface": "#242528", "raised": "#2f3134", "code": "#191a1d",
        "text": "#dfe1e5", "muted": "#babcbe", "placeholder": "#a0a3a9", "accent": "#3474f0",
        "ok": "#72b277", "warn": "#f2c55c", "err": "#ff7984", "info": "#52acdf", "purple": "#c98be4",
    },
    # Ocean to Iris Light: t3code's palettes, their sidebars darker and calmer, with agentZ's
    # own statuses in place of its neon ones.
    {
        "name": "Ocean", "appearance": "dark",
        "sidebar": "#1b2733", "canvas": "#17212b", "surface": "#1d2731", "raised": "#27333f", "code": "#121c26",
        "text": "#fffaff", "muted": "#bcbec6", "placeholder": "#a4a4ac", "accent": "#70b9ee",
        "ok": "#6bc484", "warn": "#e5bc69", "err": "#f87e86", "info": "#6eb4f7", "purple": "#ca8ce6",
    },
    {
        "name": "Grove", "appearance": "dark",
        "sidebar": "#1f2f27", "canvas": "#1b2821", "surface": "#212e27", "raised": "#2b3b33", "code": "#16231c",
        "text": "#fffaff", "muted": "#c2c5c5", "placeholder": "#a9abab", "accent": "#69d69a",
        "ok": "#6bc484", "warn": "#e5bc69", "err": "#ff858d", "info": "#6eb4f7", "purple": "#d092ec",
    },
    {
        "name": "Iris", "appearance": "dark",
        "sidebar": "#211d30", "canvas": "#1d1929", "surface": "#231f2f", "raised": "#2d293c", "code": "#181424",
        "text": "#fffaff", "muted": "#bcb6c3", "placeholder": "#a29ea8", "accent": "#9d7df2",
        "ok": "#6bc484", "warn": "#e5bc69", "err": "#f17880", "info": "#6eb4f7", "purple": "#c385de",
    },
    {
        "name": "Ember", "appearance": "dark",
        "sidebar": "#31241c", "canvas": "#291e1a", "surface": "#2f2420", "raised": "#3d3028", "code": "#241915",
        "text": "#fffaff", "muted": "#c5bcbc", "placeholder": "#aba3a5", "accent": "#f09a64",
        "ok": "#6bc484", "warn": "#e5bc69", "err": "#f97f87", "info": "#6eb4f7", "purple": "#ca8ce5",
    },
    {
        "name": "Ocean Light", "appearance": "light",
        "sidebar": "#e4ecf2", "canvas": "#f5f7f8", "surface": "#ecf2f5", "raised": "#ffffff", "code": "#e9eff4",
        "text": "#241523", "muted": "#534955", "placeholder": "#645b65", "accent": "#2672af",
        "ok": "#006d2f", "warn": "#9c4500", "err": "#c00011", "info": "#1652da", "purple": "#92389a",
    },
    {
        "name": "Grove Light", "appearance": "light",
        "sidebar": "#e2ede7", "canvas": "#f3f7f4", "surface": "#eaf2ee", "raised": "#ffffff", "code": "#e7f0eb",
        "text": "#241523", "muted": "#534a53", "placeholder": "#645b64", "accent": "#1b7d50",
        "ok": "#006d2f", "warn": "#9b4500", "err": "#c00011", "info": "#1652da", "purple": "#913899",
    },
    {
        "name": "Iris Light", "appearance": "light",
        "sidebar": "#edeaf4", "canvas": "#f8f7f9", "surface": "#f2f0f6", "raised": "#ffffff", "code": "#f0eef6",
        "text": "#241523", "muted": "#554956", "placeholder": "#675c67", "accent": "#7253b9",
        "ok": "#006e2f", "warn": "#9d4600", "err": "#c20011", "info": "#1753db", "purple": "#92399a",
    },
    {
        "name": "JetBrains Islands", "appearance": "dark",
        "sidebar": "#191a1c", "canvas": "#191a1c", "surface": "#1f2022", "raised": "#212224", "code": "#141517",
        "text": "#dfe1e5", "muted": "#b0b1b3", "placeholder": "#91949a", "accent": "#3474f0",
        "ok": "#62a268", "warn": "#f2c55c", "err": "#fa6675", "info": "#419dcf", "purple": "#b97cd4",
    },
    # Its statuses are a step livelier than the original's, which were grayer than the plain words
    # beside them.
    {
        "name": "Claude Onyx", "appearance": "dark",
        "sidebar": "#1f1e1d", "canvas": "#141413", "surface": "#1a1a19", "raised": "#272625", "code": "#0f0f0e",
        "text": "#faf9f5", "muted": "#dedcd1", "placeholder": "#9d9b93", "accent": "#d97757",
        "ok": "#a5bf84", "warn": "#dcb96b", "err": "#e57f67", "info": "#8ebade", "purple": "#c083dc",
    },
    {
        "name": "T3 Code", "appearance": "dark",
        "sidebar": "#000000", "canvas": "#0a0a0a", "surface": "#0f0f0f", "raised": "#111111", "code": "#060606",
        "text": "#f5f5f5", "muted": "#9b9b9b", "placeholder": "#848484", "accent": "#346bf1",
        "ok": "#00d492", "warn": "#ffb900", "err": "#ff6467", "info": "#51a2ff", "purple": "#b477cf",
    },
    {
        "name": "Claude Warm", "appearance": "dark",
        "sidebar": "#150f05", "canvas": "#1a1206", "surface": "#20180b", "raised": "#221a0d", "code": "#150d03",
        "text": "#d4c4a0", "muted": "#ad9d7c", "placeholder": "#968766", "accent": "#d4a054",
        "ok": "#98c379", "warn": "#e5c07b", "err": "#e06c75", "info": "#61afef", "purple": "#b477cf",
    },
    {
        "name": "One Light", "appearance": "light",
        "sidebar": "#ebebec", "canvas": "#fafafa", "surface": "#f2f2f3", "raised": "#ffffff", "code": "#f0f0f0",
        "text": "#242529", "muted": "#4d4d50", "placeholder": "#5d5f64", "accent": "#5c78e2",
        "ok": "#346b27", "warn": "#924e00", "err": "#a8392c", "info": "#4057be", "purple": "#933a9b",
    },
]  # fmt: skip


def channels(color):
    return [int(color[i : i + 2], 16) for i in (1, 3, 5)]


def hexed(values):
    return "#" + "".join(f"{round(value):02x}" for value in values)


def solid(color):
    return color[:7].lower() + "ff"


def share_byte(share):
    return round(share * 255)


def see_through(color, share):
    return color[:7].lower() + f"{share_byte(share):02x}"


def over(color, share, base):
    """`see_through(color, share)` as it looks over `base`."""
    share = share_byte(share) / 255
    return hexed(c * share + b * (1 - share) for c, b in zip(channels(color), channels(base)))


def linear(channel):
    return channel / 12.92 if channel <= 0.04045 else ((channel + 0.055) / 1.055) ** 2.4


def gamma(value):
    value = min(1, max(0, value))
    return 12.92 * value if value <= 0.0031308 else 1.055 * value ** (1 / 2.4) - 0.055


def contrast(one, other):
    """WCAG's, from 1 to 21."""
    lights = []
    for color in (one, other):
        r, g, b = (linear(value / 255) for value in channels(color))
        lights.append(0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05)
    return max(lights) / min(lights)


def reads(color, grounds):
    return all(contrast(color, ground) >= READS for ground in grounds)


def to_oklch(color):
    r, g, b = (linear(value / 255) for value in channels(color))
    long = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b) ** (1 / 3)
    medium = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b) ** (1 / 3)
    short = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b) ** (1 / 3)
    a = 1.9779984951 * long - 2.4285922050 * medium + 0.4505937099 * short
    b = 0.0259040371 * long + 0.7827717662 * medium - 0.8086757660 * short
    lightness = 0.2104542553 * long + 0.7936177850 * medium - 0.0040720468 * short
    return lightness, math.hypot(a, b), math.atan2(b, a)


def from_oklch(lightness, chroma, hue):
    """The nearest color of that lightness and hue a screen has, less colorful if it must be."""
    lightness = min(1, max(0, lightness))

    def rgb(chroma):
        a, b = chroma * math.cos(hue), chroma * math.sin(hue)
        long = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3
        medium = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3
        short = (lightness - 0.0894841775 * a - 1.2914855480 * b) ** 3
        return (
            4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short,
            -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short,
            -0.0041960863 * long - 0.7034186147 * medium + 1.7076147010 * short,
        )

    def shown(chroma):
        return all(-1e-4 <= value <= 1.0001 for value in rgb(chroma))

    if not shown(chroma):
        low, high = 0, chroma
        for _ in range(30):
            middle = (low + high) / 2
            low, high = (middle, high) if shown(middle) else (low, middle)
        chroma = low
    return hexed(255 * gamma(value) for value in rgb(chroma))


def shade(color, grounds, is_dark):
    """`color`, lighter on a dark surface or darker on a light one with its hue and strength
    kept, until it reads on every one of `grounds`. Mixed toward the text instead, amber turns
    to mud and red to gray."""
    if reads(color, grounds):
        return color
    lightness, chroma, hue = to_oklch(color)
    for step in range(1, 1000):
        moved = from_oklch(lightness + (step if is_dark else -step) / 1000, chroma, hue)
        if reads(moved, grounds):
            return moved
    return "#ffffff" if is_dark else "#000000"


def toward(color, text, grounds):
    """A gray, mixed toward the text until it reads on every one of `grounds`."""
    for percent in range(101):
        mixed = hexed(
            t * percent / 100 + c * (1 - percent / 100)
            for t, c in zip(channels(text), channels(color))
        )
        if reads(mixed, grounds):
            return mixed
    return text


def grounds(spec):
    """What words lie on: the sidebar, the thread, a menu or dialog, a gray button or your
    message in the thread, and the open card."""
    selected = 0.095 if spec["appearance"] == "dark" else 0.085
    return [
        spec["sidebar"],
        spec["canvas"],
        spec["raised"],
        over(spec["text"], 0.08, spec["canvas"]),
        over(spec["text"], selected, spec["sidebar"]),
    ]


def readable(spec):
    """`spec` with every color of a word strong enough to read."""
    spec, behind = dict(spec), grounds(spec)
    for name in ("muted", "placeholder"):
        spec[name] = toward(spec[name], spec["text"], behind)
    for name in ("ok", "warn", "err", "info", "purple"):
        spec[name] = shade(spec[name], behind, spec["appearance"] == "dark")
    return spec


def build_theme(spec, one, own_syntax):
    spec = readable(spec)
    is_dark = spec["appearance"] == "dark"
    text, quiet = spec["text"], solid(spec["placeholder"])
    style = dict(one["style"])

    hairline = see_through(text, 0.085 if is_dark else 0.095)
    faint_hairline = see_through(text, 0.06 if is_dark else 0.07)
    hover = see_through(text, 0.055 if is_dark else 0.05)
    selected = see_through(text, 0.095 if is_dark else 0.085)
    pressed = see_through(text, 0.14)

    style.update({
        "border": hairline,
        "border.variant": faint_hairline,
        "border.focused": solid(spec["accent"]),
        "border.selected": solid(spec["accent"]),
        "border.transparent": "#00000000",
        "border.disabled": faint_hairline,
        "elevated_surface.background": solid(spec["raised"]),
        "surface.background": solid(spec["surface"]),
        "background": solid(spec["canvas"]),
        # The text at a few percent over whatever is under it (`design/t3-colors` 2 A), so a gray
        # button shows on a card, in a dialog and on a tinted box alike.
        "element.background": see_through(text, 0.08),
        "element.hover": see_through(text, 0.11),
        "element.active": pressed,
        "element.selected": pressed,
        "element.disabled": solid(spec["surface"]),
        "drop_target.background": see_through(spec["accent"], 0.16),
        "ghost_element.background": "#00000000",
        "ghost_element.hover": hover,
        "ghost_element.active": selected,
        "ghost_element.selected": selected,
        "ghost_element.disabled": "#00000000",
        "text": solid(text),
        "text.muted": solid(spec["muted"]),
        "text.placeholder": quiet,
        "text.disabled": quiet,
        "text.accent": solid(spec["accent"]),
        "icon": solid(text),
        "icon.muted": solid(spec["muted"]),
        "icon.disabled": quiet,
        "icon.placeholder": quiet,
        "icon.accent": solid(spec["accent"]),
        "status_bar.background": solid(spec["sidebar"]),
        "title_bar.background": solid(spec["sidebar"]),
        "title_bar.inactive_background": solid(spec["sidebar"]),
        "toolbar.background": solid(spec["canvas"]),
        "tab_bar.background": solid(spec["sidebar"]),
        "tab.inactive_background": solid(spec["sidebar"]),
        "tab.active_background": solid(spec["canvas"]),
        "panel.background": solid(spec["sidebar"]),
        "panel.focused_border": solid(spec["accent"]),
        "pane.focused_border": solid(spec["accent"]),
        "scrollbar.thumb.background": see_through(text, 0.16 if is_dark else 0.18),
        "scrollbar.thumb.hover_background": see_through(text, 0.28 if is_dark else 0.30),
        "scrollbar.thumb.border": "#00000000",
        "scrollbar.track.background": "#00000000",
        "scrollbar.track.border": "#00000000",
        "editor.foreground": solid(text),
        "editor.background": solid(spec["canvas"]),
        "editor.gutter.background": solid(spec["canvas"]),
        "editor.subheader.background": solid(spec["surface"]),
        "editor.active_line.background": see_through(text, 0.04),
        "editor.highlighted_line.background": see_through(text, 0.06),
        "editor.line_number": quiet,
        "terminal.background": solid(spec["code"]),
        "terminal.foreground": solid(text),
        "terminal.bright_foreground": solid(text),
        "terminal.dim_foreground": solid(spec["muted"]),
        "link_text.hover": solid(spec["accent"]),
        "version_control.added": solid(spec["ok"]),
        "version_control.modified": solid(spec["info"]),
        "version_control.deleted": solid(spec["err"]),
        "accents": [solid(color) for color in CHART_COLORS[spec["appearance"]]],
    })
    for status, name in {
        "conflict": "warn",
        "created": "ok",
        "deleted": "err",
        "error": "err",
        "info": "info",
        "modified": "info",
        "success": "ok",
        "warning": "warn",
    }.items():
        style[status] = style[f"{status}.border"] = solid(spec[name])
        style[f"{status}.background"] = see_through(spec[name], 0.16)

    # Code lies on the canvas, a terminal on its own ground. Zed's light terminal colors are made
    # for its own ground and pale here; the dark ones read.
    if not is_dark:
        for name, color in one["style"].items():
            if name.startswith("terminal.ansi.") and ".dim_" not in name:
                style[name] = solid(shade(color, [spec["canvas"], spec["code"]], is_dark))
        style["terminal.ansi.bright_white"] = solid(spec["muted"])
    syntax = {name: dict(look) for name, look in (own_syntax or one["style"]["syntax"]).items()}
    for name, look in syntax.items():
        if name in ("comment", "comment.doc"):
            look["color"] = quiet
        elif look.get("color"):
            look["color"] = solid(shade(look["color"], [spec["canvas"]], is_dark))
    style["syntax"] = syntax

    players = [dict(player) for player in style["players"]]
    # The first is you, in the accent; the fourth is what `Color::Player(2)` reads.
    for index, color, share in ((0, spec["accent"], 0.25), (3, spec["purple"], 0.24)):
        players[index] = {
            "cursor": solid(color),
            "background": solid(color),
            "selection": see_through(color, share),
        }
    style["players"] = players
    return {"name": spec["name"], "appearance": spec["appearance"], "style": style}


def main():
    with open(os.path.join(HERE, "one", "one.json")) as file:
        one = {theme["appearance"]: theme for theme in json.load(file)["themes"]}
    with open(os.path.join(HERE, "syntax.json")) as file:
        syntax = json.load(file)
    family = {
        "$schema": "https://zed.dev/schema/themes/v0.2.0.json",
        "name": "agentZ",
        "author": "agentZ",
        "themes": [
            build_theme(spec, one[spec["appearance"]], syntax.get(spec["name"]))
            for spec in SURFACES
        ],
    }
    with open(OUT_PATH, "w") as file:
        json.dump(family, file, indent=2)
        file.write("\n")
    print(f"Wrote {len(family['themes'])} surfaces to {OUT_PATH}")


if __name__ == "__main__":
    main()
