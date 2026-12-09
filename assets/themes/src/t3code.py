#!/usr/bin/env python3
"""Converts t3code's built-in palettes (t3code-palettes.json, dumped from t3code's
packages/shared/src/themePalettes.ts) into Zed theme files in ../t3code/, and the colors
agentZ draws over a theme's own (Send's action color, the composer's outline and highlight)
into crates/app/src/theme_colors/t3code_colors.json.

t3code's palettes name roles of its window; each maps onto the Zed key agentZ reads for the same
part (`design/t3-colors`): the canvas is the thread (the editor), the sidebar the docks (the
panel), the chrome the title bar, the overlay surface the popovers, the sidebar's row colors the
ghost elements, the message surface your message (the element color). Syntax, terminal ANSI and
player colors, which t3code's palettes lack, are One's.

    python3 assets/themes/src/t3code.py
"""

import json
import math
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
THEMES = os.path.dirname(HERE)
ROOT = os.path.dirname(os.path.dirname(THEMES))

# Tailwind 4's colors, which t3code's stylesheet gives every palette for success and info.
SUCCESS = {"dark": "oklch(0.765 0.177 163.223)", "light": "oklch(0.508 0.118 165.612)"}
INFO = {"dark": "oklch(0.707 0.165 254.624)", "light": "oklch(0.488 0.243 264.376)"}
NAMES = {
    "t3-code": "T3 Code",
    "ocean": "Ocean",
    "grove": "Grove",
    "ember": "Ember",
    "iris": "Iris",
    "t3-chat": "T3 Chat",
}


def oklch_to_hex(value):
    match = re.fullmatch(r"oklch\(([\d.]+) ([\d.]+) ([\d.]+)\)", value)
    if not match:
        return value
    lightness, chroma, hue = (float(part) for part in match.groups())
    a = chroma * math.cos(math.radians(hue))
    b = chroma * math.sin(math.radians(hue))
    l_ = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3
    m_ = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3
    s_ = (lightness - 0.0894841775 * a - 1.2914855480 * b) ** 3
    linear = (
        4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
        -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
        -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_,
    )

    def encode(channel):
        channel = min(max(channel, 0.0), 1.0)
        if channel <= 0.0031308:
            channel *= 12.92
        else:
            channel = 1.055 * channel ** (1 / 2.4) - 0.055
        return round(channel * 255)

    return "#" + "".join(f"{encode(channel):02x}" for channel in linear)


def hex_color(value):
    value = oklch_to_hex(value)
    return value if len(value) == 9 else value + "ff"


def with_alpha(value, alpha):
    return hex_color(value)[:7] + f"{round(alpha * 255):02x}"


def mix(color, base, share):
    """`color-mix(in srgb, color share, base)`, solid."""
    color, base = hex_color(color), hex_color(base)
    channels = [
        round(int(color[i : i + 2], 16) * share + int(base[i : i + 2], 16) * (1 - share))
        for i in (1, 3, 5)
    ]
    return "#" + "".join(f"{channel:02x}" for channel in channels) + "ff"


def composer_frame(palette_id, colors, appearance):
    """The composer's outline and top highlight, as t3code's ComposerSurface.tsx gives a
    palette: its toolbar border in light, its input at 30% over the canvas in dark, with the
    input at 12% along the top inside edge (T3 Chat has its own two)."""
    if appearance == "light":
        return {"composer_outline": hex_color(colors["toolbarBorder"])}
    if palette_id == "t3-chat":
        return {
            "composer_outline": hex_color("#241e28"),
            "composer_highlight": with_alpha("#432d48", 0.12),
        }
    return {
        "composer_outline": mix(colors["input"], colors["canvas"], 0.3),
        "composer_highlight": with_alpha(colors["input"], 0.12),
    }


def read_one():
    text = open(os.path.join(THEMES, "one", "one.json")).read()
    text = re.sub(r"^\s*//.*$", "", text, flags=re.M)
    family = json.loads(text)
    return {theme["appearance"]: theme["style"] for theme in family["themes"]}


def style(colors, appearance, one):
    c = {key: hex_color(value) for key, value in colors.items()}
    success = hex_color(SUCCESS[appearance])
    info = hex_color(INFO[appearance])
    result = json.loads(json.dumps(one[appearance]))
    result.update(
        {
            "background": c["canvas"],
            "border": c["border"],
            "border.variant": c["sidebarBorder"],
            "border.focused": c["focus"],
            "border.selected": c["focus"],
            "border.transparent": "#00000000",
            "border.disabled": c["border"],
            "elevated_surface.background": c["surfaceOverlay"],
            "surface.background": c["surface"],
            "element.background": c["messageSurface"],
            "element.hover": c["accentSurface"],
            "element.active": c["sidebarRowActive"],
            "element.selected": c["sidebarRowActive"],
            "element.disabled": c["muted"],
            "drop_target.background": with_alpha(colors["focus"], 0.15),
            "ghost_element.background": "#00000000",
            "ghost_element.hover": c["sidebarRowHover"],
            "ghost_element.active": c["sidebarRowActive"],
            "ghost_element.selected": c["sidebarRowActive"],
            "ghost_element.disabled": c["muted"],
            "text": c["text"],
            "text.muted": c["mutedForeground"],
            "text.placeholder": c["placeholder"],
            "text.disabled": c["placeholder"],
            "text.accent": c["accent"],
            "icon": c["text"],
            "icon.muted": c["iconMuted"],
            "icon.disabled": c["placeholder"],
            "icon.placeholder": c["placeholder"],
            "icon.accent": c["accent"],
            "status_bar.background": c["chrome"],
            "title_bar.background": c["chrome"],
            "title_bar.inactive_background": c["chrome"],
            "toolbar.background": c["canvas"],
            "tab_bar.background": c["canvas"],
            "tab.inactive_background": c["canvas"],
            "tab.active_background": c["canvas"],
            "search.match_background": c["searchMatchBackground"],
            "search.active_match_background": c["searchMatchActiveBackground"],
            "panel.background": c["sidebar"],
            "panel.focused_border": c["focus"],
            "pane.focused_border": c["focus"],
            "scrollbar.thumb.background": c["terminalScrollbar"],
            "scrollbar.thumb.hover_background": c["terminalScrollbarHover"],
            "scrollbar.thumb.border": "#00000000",
            "scrollbar.track.background": "#00000000",
            "scrollbar.track.border": "#00000000",
            "editor.foreground": c["codeForeground"],
            "editor.background": c["canvas"],
            "editor.gutter.background": c["canvas"],
            "editor.subheader.background": c["surface"],
            "editor.active_line.background": with_alpha(colors["text"], 0.04),
            "editor.highlighted_line.background": with_alpha(colors["text"], 0.06),
            "terminal.background": c["terminalBackground"],
            "terminal.foreground": c["terminalForeground"],
            "terminal.bright_foreground": c["terminalForeground"],
            "link_text.hover": c["accent"],
            "created": success,
            "created.background": with_alpha(SUCCESS[appearance], 0.16),
            "created.border": success,
            "deleted": c["errorForeground"],
            "deleted.background": c["errorSurface"],
            "deleted.border": c["error"],
            "error": c["errorForeground"],
            "error.background": c["errorSurface"],
            "error.border": c["error"],
            "warning": c["warningForeground"],
            "warning.background": c["warningSurface"],
            "warning.border": c["warning"],
            "info": info,
            "info.background": with_alpha(INFO[appearance], 0.16),
            "info.border": info,
            "success": success,
            "success.background": with_alpha(SUCCESS[appearance], 0.16),
            "success.border": success,
            "modified": info,
            "version_control.added": success,
            "version_control.deleted": c["errorForeground"],
            "version_control.modified": info,
        }
    )
    players = result.get("players") or []
    if players:
        players[0] = {
            "cursor": c["accent"],
            "background": c["accent"],
            "selection": with_alpha(colors["accent"], 0.25),
        }
    return result


def main():
    palettes = json.load(open(os.path.join(HERE, "t3code-palettes.json")))
    one = read_one()
    out_dir = os.path.join(THEMES, "t3code")
    os.makedirs(out_dir, exist_ok=True)
    actions = {}
    for palette in palettes:
        name = NAMES[palette["id"]]
        themes = []
        for appearance in ("dark", "light"):
            colors = palette[appearance]
            theme_name = f"{name} {appearance.capitalize()}"
            themes.append(
                {
                    "name": theme_name,
                    "appearance": appearance,
                    "style": style(colors, appearance, one),
                }
            )
            actions[theme_name] = {
                "action": {
                    "background": hex_color(colors["messageAction"]),
                    "hover": hex_color(colors["messageActionHover"]),
                    "foreground": hex_color(colors["messageActionForeground"]),
                },
                **composer_frame(palette["id"], colors, appearance),
            }
        family = {
            "$schema": "https://zed.dev/schema/themes/v0.2.0.json",
            "name": name,
            "author": "T3 Tools Inc. (t3code)",
            "themes": themes,
        }
        with open(os.path.join(out_dir, f"{palette['id']}.json"), "w") as file:
            json.dump(family, file, indent=2)
            file.write("\n")
    actions_path = os.path.join(ROOT, "crates", "app", "src", "theme_colors", "t3code_colors.json")
    os.makedirs(os.path.dirname(actions_path), exist_ok=True)
    with open(actions_path, "w") as file:
        json.dump(dict(sorted(actions.items())), file, indent=2)
        file.write("\n")


if __name__ == "__main__":
    main()
