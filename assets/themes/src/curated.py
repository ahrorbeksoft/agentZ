#!/usr/bin/env python3
"""Generates agentZ's 6 curated surface themes (`design/app-redesign` topic 2 B) into
../curated/agentz.json.

Each surface defines a small semantic palette (sidebar, canvas, surface, raised/card,
bubble, text, muted, placeholder, accent, ok/warn/err), mapped onto Zed's theme keys.
Syntax highlighting and terminal ANSI colors come from One Dark / One Light.

    python3 assets/themes/src/curated.py
"""

import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
THEMES = os.path.dirname(HERE)
ONE_PATH = os.path.join(THEMES, "one", "one.json")
OUT_DIR = os.path.join(THEMES, "curated")
OUT_PATH = os.path.join(OUT_DIR, "agentz.json")


def hx(value, alpha="ff"):
    value = value.lstrip("#")
    if len(value) == 8:
        return "#" + value.lower()
    return "#" + value.lower() + alpha.lower()


def alpha_hex(hex_rgb, share):
    return hx(hex_rgb)[:7] + f"{round(share * 255):02x}"


def mix(color, base, share):
    c, b = hx(color), hx(base)
    parts = [
        round(int(c[i : i + 2], 16) * share + int(b[i : i + 2], 16) * (1 - share))
        for i in (1, 3, 5)
    ]
    return "#" + "".join(f"{p:02x}" for p in parts) + "ff"


SURFACES = [
    {
        "name": "Neutral Dark",
        "appearance": "dark",
        "sidebar": "#131417",
        "canvas": "#191b1f",
        "surface": "#21242a",
        "raised": "#272b33",
        "bubble": "#23262d",
        "code": "#121418",
        "text": "#f1f3f7",
        "muted": "#b6bcc8",
        "placeholder": "#868d9c",
        "accent": "#4f86f7",
        "ok": "#6bc484",
        "warn": "#e5bc69",
        "err": "#e66e77",
        "info": "#6eb4f7",
    },
    {
        "name": "Warm Studio",
        "appearance": "dark",
        "sidebar": "#1c1b18",
        "canvas": "#24231f",
        "surface": "#2d2b26",
        "raised": "#34322c",
        "bubble": "#302e28",
        "code": "#191815",
        "text": "#f0eee8",
        "muted": "#bcb8ae",
        "placeholder": "#918d84",
        "accent": "#d97757",
        "ok": "#7ec28b",
        "warn": "#e4be73",
        "err": "#e07272",
        "info": "#74ade8",
    },
    {
        "name": "Midnight Slate",
        "appearance": "dark",
        "sidebar": "#14161b",
        "canvas": "#1a1d24",
        "surface": "#222630",
        "raised": "#282d39",
        "bubble": "#242936",
        "code": "#12141a",
        "text": "#eef1f8",
        "muted": "#aeb6c8",
        "placeholder": "#7f899e",
        "accent": "#639bff",
        "ok": "#72c88d",
        "warn": "#e7c172",
        "err": "#e87481",
        "info": "#639bff",
    },
    {
        "name": "Pure Black",
        "appearance": "dark",
        "sidebar": "#000000",
        "canvas": "#0a0a0b",
        "surface": "#131315",
        "raised": "#1a1a1d",
        "bubble": "#17171a",
        "code": "#060607",
        "text": "#f5f5f7",
        "muted": "#b4b4bc",
        "placeholder": "#888892",
        "accent": "#4f86f7",
        "ok": "#6bc484",
        "warn": "#e8bd68",
        "err": "#ea6c75",
        "info": "#6eb4f7",
    },
    {
        "name": "Warm Paper",
        "appearance": "light",
        "sidebar": "#f1efe9",
        "canvas": "#f9f8f5",
        "surface": "#f3f1eb",
        "raised": "#ffffff",
        "bubble": "#efede6",
        "code": "#f2f0e9",
        "text": "#1c1b18",
        "muted": "#57534a",
        "placeholder": "#7d786d",
        "accent": "#c96442",
        "ok": "#257a4f",
        "warn": "#b47418",
        "err": "#c53030",
        "info": "#2563eb",
    },
    {
        "name": "Clean Light",
        "appearance": "light",
        "sidebar": "#f4f5f7",
        "canvas": "#ffffff",
        "surface": "#f6f7f9",
        "raised": "#ffffff",
        "bubble": "#f1f3f6",
        "code": "#f6f7f9",
        "text": "#111827",
        "muted": "#4b5563",
        "placeholder": "#6b7280",
        "accent": "#3b73f5",
        "ok": "#16803c",
        "warn": "#b45309",
        "err": "#dc2626",
        "info": "#2563eb",
    },
]


def build_theme(spec, base_one):
    is_dark = spec["appearance"] == "dark"
    style = dict(base_one["style"])
    t = spec["text"]
    border = alpha_hex(t, 0.085 if is_dark else 0.095)
    border_variant = alpha_hex(t, 0.06 if is_dark else 0.07)
    hover = alpha_hex(t, 0.055 if is_dark else 0.05)
    selected = alpha_hex(t, 0.095 if is_dark else 0.085)
    scroll = alpha_hex(t, 0.16 if is_dark else 0.18)
    scroll_hover = alpha_hex(t, 0.28 if is_dark else 0.30)

    overrides = {
        "border": border,
        "border.variant": border_variant,
        "border.focused": hx(spec["accent"]),
        "border.selected": hx(spec["accent"]),
        "border.transparent": "#00000000",
        "border.disabled": border_variant,
        "elevated_surface.background": hx(spec["raised"]),
        "surface.background": hx(spec["surface"]),
        "background": hx(spec["canvas"]),
        "element.background": hx(spec["bubble"]),
        "element.hover": mix(t, spec["bubble"], 0.06),
        "element.active": mix(t, spec["bubble"], 0.10),
        "element.selected": mix(t, spec["bubble"], 0.10),
        "element.disabled": hx(spec["surface"]),
        "drop_target.background": alpha_hex(spec["accent"], 0.16),
        "ghost_element.background": "#00000000",
        "ghost_element.hover": hover,
        "ghost_element.active": selected,
        "ghost_element.selected": selected,
        "ghost_element.disabled": "#00000000",
        "text": hx(t),
        "text.muted": hx(spec["muted"]),
        "text.placeholder": hx(spec["placeholder"]),
        "text.disabled": hx(spec["placeholder"]),
        "text.accent": hx(spec["accent"]),
        "icon": hx(t),
        "icon.muted": hx(spec["muted"]),
        "icon.disabled": hx(spec["placeholder"]),
        "icon.placeholder": hx(spec["placeholder"]),
        "icon.accent": hx(spec["accent"]),
        "status_bar.background": hx(spec["sidebar"]),
        "title_bar.background": hx(spec["sidebar"]),
        "title_bar.inactive_background": hx(spec["sidebar"]),
        "toolbar.background": hx(spec["canvas"]),
        "tab_bar.background": hx(spec["sidebar"]),
        "tab.inactive_background": hx(spec["sidebar"]),
        "tab.active_background": hx(spec["canvas"]),
        "panel.background": hx(spec["sidebar"]),
        "panel.focused_border": hx(spec["accent"]),
        "pane.focused_border": hx(spec["accent"]),
        "scrollbar.thumb.background": scroll,
        "scrollbar.thumb.hover_background": scroll_hover,
        "scrollbar.thumb.border": "#00000000",
        "scrollbar.track.background": "#00000000",
        "scrollbar.track.border": "#00000000",
        "editor.foreground": hx(t),
        "editor.background": hx(spec["canvas"]),
        "editor.gutter.background": hx(spec["canvas"]),
        "editor.subheader.background": hx(spec["surface"]),
        "editor.active_line.background": alpha_hex(t, 0.04),
        "editor.highlighted_line.background": alpha_hex(t, 0.06),
        "terminal.background": hx(spec["code"]),
        "terminal.foreground": hx(t),
        "terminal.bright_foreground": hx(t),
        "terminal.dim_foreground": hx(spec["muted"]),
        "link_text.hover": hx(spec["accent"]),
        "version_control.added": hx(spec["ok"]),
        "version_control.modified": hx(spec["info"]),
        "version_control.deleted": hx(spec["err"]),
        "created": hx(spec["ok"]),
        "created.background": alpha_hex(spec["ok"], 0.16),
        "created.border": hx(spec["ok"]),
        "deleted": hx(spec["err"]),
        "deleted.background": alpha_hex(spec["err"], 0.16),
        "deleted.border": hx(spec["err"]),
        "error": hx(spec["err"]),
        "error.background": alpha_hex(spec["err"], 0.16),
        "error.border": hx(spec["err"]),
        "info": hx(spec["info"]),
        "info.background": alpha_hex(spec["info"], 0.16),
        "info.border": hx(spec["info"]),
        "modified": hx(spec["info"]),
        "modified.background": alpha_hex(spec["info"], 0.16),
        "modified.border": hx(spec["info"]),
        "success": hx(spec["ok"]),
        "success.background": alpha_hex(spec["ok"], 0.16),
        "success.border": hx(spec["ok"]),
        "warning": hx(spec["warn"]),
        "warning.background": alpha_hex(spec["warn"], 0.16),
        "warning.border": hx(spec["warn"]),
    }
    style.update(overrides)
    if "players" in style and style["players"]:
        players = [dict(p) for p in style["players"]]
        players[0] = {
            "cursor": hx(spec["accent"]),
            "background": hx(spec["accent"]),
            "selection": alpha_hex(spec["accent"], 0.25),
        }
        style["players"] = players
    return {
        "name": spec["name"],
        "appearance": spec["appearance"],
        "style": style,
    }


def main():
    with open(ONE_PATH) as f:
        one = json.load(f)
    by_app = {theme["appearance"]: theme for theme in one["themes"]}
    family = {
        "$schema": "https://zed.dev/schema/themes/v0.2.0.json",
        "name": "agentZ",
        "author": "agentZ",
        "themes": [build_theme(spec, by_app[spec["appearance"]]) for spec in SURFACES],
    }
    os.makedirs(OUT_DIR, exist_ok=True)
    with open(OUT_PATH, "w") as f:
        json.dump(family, f, indent=2)
        f.write("\n")
    print(f"Wrote {len(family['themes'])} curated themes to {OUT_PATH}")


if __name__ == "__main__":
    main()
