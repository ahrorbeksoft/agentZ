#!/usr/bin/env python3
"""Builds the mock/before/after side-by-side panels of design/ui-polish/thread:
one <name>.compare.png per phone capture, the panels scaled to
the same height on a dark background, labelled above. Captures with no before twin
(the new sheets) get mock + after only; the 16-* shots without a mock get before +
after only. Run on the Mac with PIL:

    python3 compare.py
"""
import os
from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HANDOFF = os.path.join(ROOT, "../../mobile-view/handoff")
BEFORE = os.path.join(ROOT, "before")
AFTER = os.path.join(ROOT, "after")

MOCKS = {
    "06-conversation": "conversation-A.png",
    "06-tool-call": "conversation-A.png",
    "07-diff": "diffs-A.png",
    "07-diff-scrolled": "diffs-A.png",
    "08-composer-rest": "composer-A.png",
    "08-composer-focused": "composer-A.png",
    "09-picker-model": "pickers-A.png",
    "09-picker-model-scrolled": "pickers-A.png",
    "09-picker-add": "pickers-A.png",
    "10-approval": "approvals-A.png",
    "11-question": "questions-A.png",
    "11-questions": "questions-A.png",
    "11-plan": "questions-A.png",
    "11-banner": "questions-A.png",
    "16-home": "home-screen-A.png",
}

HEIGHT = 660
PAD = 16
LABEL = 26
BG = (18, 18, 20, 255)


def scaled(path):
    image = Image.open(path).convert("RGBA")
    ratio = HEIGHT / image.height
    return image.resize((round(image.width * ratio), HEIGHT), Image.LANCZOS)


def main():
    if not os.path.isdir(AFTER):
        raise SystemExit("after/ is missing — scp the captures first")
    for name in sorted(os.listdir(AFTER)):
        if not name.endswith(".png") or name.startswith("desktop-"):
            continue
        base = name[:-4]
        panels = []
        mock = MOCKS.get(base)
        if mock and os.path.exists(os.path.join(HANDOFF, mock)):
            panels.append(("mock", scaled(os.path.join(HANDOFF, mock))))
        before = os.path.join(BEFORE, name)
        if os.path.exists(before):
            panels.append(("before", scaled(before)))
        panels.append(("after", scaled(os.path.join(AFTER, name))))
        width = sum(panel.width for _, panel in panels) + PAD * (len(panels) + 1)
        canvas = Image.new("RGBA", (width, HEIGHT + LABEL + PAD * 2), BG)
        draw = ImageDraw.Draw(canvas)
        x = PAD
        for label, panel in panels:
            draw.text((x + 4, PAD // 2), label, fill=(180, 180, 190, 255))
            canvas.paste(panel, (x, LABEL + PAD), panel)
            x += panel.width + PAD
        canvas.convert("RGB").save(os.path.join(ROOT, f"{base}.compare.png"))
        print(f"{base}.compare.png")


if __name__ == "__main__":
    main()
