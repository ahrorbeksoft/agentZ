# Model Picker: Long Values & Descriptions: design decisions

Picked on the design board (`design/model-picker-7/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. A one-line row with a long value: D. A heading above, like Thinking

*Right column*

**Today:** Mode, Speed and switch rows are one 28 px line: the label ("Mode", 12 px muted) on the left, the value (12 px) and › on the right. With Claude Agent on "Bypass permissions" the row reads "… Bypass permissions ›": the label is squeezed to an ellipsis. Why: the label sits in a `flex_1` box (grow 1, shrink 1, basis 0) and the value in a box sized to its text, so the value keeps its full ~112 px and the label only gets what's left of the row's 148 px after the 12 px chevron and two 6 px gaps (~18 px). "Accept edits" (~74 px) and Antigravity's "YOLO" leave room, so their labels show.

**D. A heading above, like Thinking** (from agentZ model list's group headings): "Mode" and "Speed" become 22 px headings (11 px muted) over rows that hold only the value and ›, as "Older models" heads its models. Ultracode stays a switch row.

## 2. The flyout's descriptions: A. 10 px descriptions, tight lines, a little wider

*Mode flyout*

**Today:** The "Agent Mode" flyout is 188 px wide (5 px padding). Each choice is a 12 px name over an 11 px muted description, with 6 px above and below. Both lines use GPUI's default line height, 1.618: 19 px lines for the name and 18 px lines for an 11 px description, so the descriptions read nearly as large as the names. In the 142 px left for text they wrap: Claude's over two lines each, Antigravity's over two or three ("Ask before edits and / commands, per your / permission settings."). Antigravity's flyout is about 410 px tall.

**A. 10 px descriptions, tight lines, a little wider** (from agentZ (round 6's 1 B scale, one step down), Zed's menu line heights): Descriptions at 10 px muted with 1.35 line height (13.5 px lines), names at 1.35 too; 5 px above and below each choice, 1 px between name and description. The flyout grows to 216 px, so Claude's descriptions fit one line and Antigravity's two.
