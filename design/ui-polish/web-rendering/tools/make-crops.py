#!/usr/bin/env python3
"""Cuts the README's side-by-side crops out of the captures in img/.

    python3 tools/make-crops.py [--prune]

Each crop is the same region of two or three captures, one under the other, enlarged without
smoothing so single device pixels stay visible, with a caption over each. Needs Pillow.
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
IMG = ROOT / "img"
OUT = IMG / "crops"
FONT = ImageFont.truetype(
    str(ROOT.parents[2] / "assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf"), 18
)
CAPTION = 30
GAP = 6
# The captures the crops were cut from; `--prune` deletes the others from img/before and
# img/after.
USED = set()


def crop(path, box, scale, zoom, shift=(0, 0)):
    """A crop to cut when its sheet is laid out. `box` and `shift` are in logical pixels of a
    capture taken at `scale`."""
    return lambda: cut(path, box, scale, zoom, shift)


def cut(path, box, scale, zoom, shift):
    if not (IMG / path).exists():
        raise Missing(path)
    USED.add(path)
    image = Image.open(IMG / path).convert("RGB")
    left, top, right, bottom = (
        round((box[0] + shift[0]) * scale),
        round((box[1] + shift[1]) * scale),
        round((box[2] + shift[0]) * scale),
        round((box[3] + shift[1]) * scale),
    )
    piece = image.crop((left, top, right, bottom))
    return piece.resize((piece.width * zoom, piece.height * zoom), Image.NEAREST)


class Missing(Exception):
    """A capture a crop needs isn't in img/: only the 1x captures are kept in the repository,
    the others come from a run of `capture.sh` and `mac-matrix.sh`."""


def side_by_side(name, panels, columns=1):
    """`panels` is a list of (caption, lazy image), laid out in rows of `columns`: one under
    the other by default, which keeps wide crops readable."""
    try:
        panels = [(caption, image()) for caption, image in panels]
    except Missing as missing:
        print(f"skipping {name}: no {missing}")
        return
    rows = [panels[i : i + columns] for i in range(0, len(panels), columns)]
    width = max(sum(image.width for _, image in row) + GAP * (len(row) - 1) for row in rows)
    height = sum(max(image.height for _, image in row) + CAPTION for row in rows) + GAP * (
        len(rows) - 1
    )
    sheet = Image.new("RGB", (width, height), (255, 255, 255))
    draw = ImageDraw.Draw(sheet)
    y = 0
    for row in rows:
        x = 0
        for caption, image in row:
            draw.text((x + 4, y + 3), caption, fill=(20, 20, 20), font=FONT)
            sheet.paste(image, (x, y + CAPTION))
            x += image.width + GAP
        y += max(image.height for _, image in row) + CAPTION + GAP
    OUT.mkdir(exist_ok=True)
    sheet.save(OUT / f"{name}.png", optimize=True)
    print(f"{name}.png {sheet.size}")


# The Linux app draws its own window frame, one pixel wide, so its content sits one logical
# pixel right of and below the page's.
NATIVE_SHIFT = (1, 1)


def mac_pipelines(name, theme, scale, box, zoom):
    side_by_side(
        name,
        [
            ("macOS app (CoreText, Metal)", crop(f"mac/{theme}-{scale}x-native.png", box, scale, zoom)),
            ("web before", crop(f"mac/{theme}-{scale}x-web-before.png", box, scale, zoom)),
            ("web after", crop(f"mac/{theme}-{scale}x-web-after.png", box, scale, zoom)),
        ],
    )


def linux_three(name, screen, scale, box, zoom):
    side_by_side(
        name,
        [
            (
                "Linux app",
                crop(f"after/linux-native-{screen}-{scale}x.png", box, float(scale), zoom, NATIVE_SHIFT),
            ),
            ("web before (Chrome on Linux)", crop(f"before/linux-web-{screen}-{scale}x.png", box, float(scale), zoom)),
            ("web after (Chrome on Linux)", crop(f"after/linux-web-{screen}-{scale}x.png", box, float(scale), zoom)),
        ],
    )


def as_mac(name, screen, scale, box, zoom):
    side_by_side(
        name,
        [
            ("web before, as a Mac's browser", crop(f"before/linux-web-as-mac-{screen}-{scale}x.png", box, float(scale), zoom)),
            ("web after, as a Mac's browser", crop(f"after/linux-web-as-mac-{screen}-{scale}x.png", box, float(scale), zoom)),
        ],
    )


def mac_chrome(name, screen, scale, box, zoom):
    side_by_side(
        name,
        [
            ("web before (Chrome on macOS)", crop(f"before/mac-web-{screen}-{scale}x.png", box, float(scale), zoom)),
            ("web after (Chrome on macOS)", crop(f"after/mac-web-{screen}-{scale}x.png", box, float(scale), zoom)),
        ],
    )


def main():
    # The macOS app's own text system and renderer against the web's, on the Mac box.
    heading = (222, 28, 462, 108)
    code = (222, 104, 520, 204)
    sidebar = (8, 60, 208, 196)
    for theme in ("dark", "light"):
        mac_pipelines(f"mac-{theme}-2x-text", theme, 2, heading, 3)
        mac_pipelines(f"mac-{theme}-1x-text", theme, 1, heading, 5)
    mac_pipelines("mac-dark-2x-code", "dark", 2, code, 2)
    mac_pipelines("mac-dark-1x-code", "dark", 1, code, 4)
    mac_pipelines("mac-dark-2x-sidebar", "dark", 2, sidebar, 3)
    mac_pipelines("mac-light-2x-code", "light", 2, code, 2)

    # The real apps on Linux, and the page as a Mac's browser draws it.
    text = (246, 160, 546, 260)
    for scale, zoom in (("1", 4), ("1.5", 3), ("2", 2)):
        linux_three(f"linux-thread-{scale}x-text", "thread", scale, text, zoom)
    linux_three("linux-thread-2x-titlebar", "thread", "2", (0, 0, 190, 70), 3)
    linux_three("linux-menu-2x-popover", "menu", "2", (286, 400, 486, 500), 3)
    linux_three("linux-menu-1x-popover", "menu", "1", (286, 400, 486, 500), 5)
    linux_three("linux-selection-2x", "selection", "2", (246, 690, 546, 780), 2)
    linux_three("linux-composer-2x", "composer", "2", (246, 690, 546, 780), 2)
    # The Linux app itself changes at scales above 1: glyphs now sit at the subpixel position
    # they were laid out at.
    side_by_side(
        "linux-native-2x-positions",
        [
            ("Linux app before", crop("before/linux-native-thread-2x.png", (246, 196, 446, 246), 2, 4, NATIVE_SHIFT)),
            ("Linux app after", crop("after/linux-native-thread-2x.png", (246, 196, 446, 246), 2, 4, NATIVE_SHIFT)),
        ],
    )
    linux_three("linux-settings-1x", "settings", "1", (0, 0, 420, 300), 2)
    for scale, zoom in (("1", 4), ("2", 2)):
        as_mac(f"as-mac-thread-{scale}x-text", "thread", scale, text, zoom)
        mac_chrome(f"mac-chrome-thread-{scale}x-text", "thread", scale, text, zoom)
    as_mac("as-mac-thread-2x-sidebar", "thread", "2", (0, 60, 232, 200), 3)
    mac_chrome("mac-chrome-thread-2x-sidebar", "thread", "2", (0, 60, 232, 200), 3)
    mac_chrome("mac-chrome-settings-2x", "settings", "2", (0, 0, 420, 300), 2)


if __name__ == "__main__":
    import sys

    main()
    if "--prune" in sys.argv:
        for folder in ("before", "after"):
            for capture in sorted((IMG / folder).glob("*.png")):
                if f"{folder}/{capture.name}" not in USED:
                    capture.unlink()
                    print(f"pruned {folder}/{capture.name}")
