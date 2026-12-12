# Model Picker: Smaller & Aligned: design decisions

Picked on the design board (`design/model-picker-6/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Text sizes: B. The app's menu scale: 12 px rows, 11 px secondary

*Text*

**Today:** The picker mixes three text sizes and two scales of its own. Model names and the search are 14 px (`LabelSize::Default`), Effort levels, Mode/Speed values and the flyout's names 12 px (`Small`), and the smaller texts 10 px (`XSmall`): ⌘ key caps, group headings ("Older models"), the account under a search match, the model name in the right header, the "Mode"/"Speed"/"Ultracode" labels, the flyout's title and its descriptions. The chip that opens it says the model at 12 px (`text_ui_sm`).

**B. The app's menu scale: 12 px rows, 11 px secondary** (from agentZ composer chip + usage popover): Every row reads 12 px, as the chip that opens it: model names, the search field, Effort levels, Mode/Speed values and the flyout's names. Secondary text is 11 px: the right header's model, "Mode"/"Speed" labels, ⌘ keys, group headings, a search match's account, the flyout's title and descriptions. Nothing at 10 px. Checks shrink to 12 px with the text.

## 2. Card size and density: B. On the app's 28 px grid: 496 × 316

*Size*

**Today:** A fixed 560 × 356 px card with 14 px corners: a 44 px rail of 36 px tiles with 20 px logos (the Favorites star 14 px), a 44 px search header, 34 px model rows with 17 px icons, 8 px list padding, a 192 px right column with 30 px Effort rows and two-line (~40 px) Mode/Speed rows, and a 204 px flyout. Drawn here with 1 B's text, so only the boxes change.

**B. On the app's 28 px grid: 496 × 316** (from agentZ 28 px controls + t3code rail): 40 px rail with 32 px tiles and 16 px logos (`IconSize::Medium`), 14 px star and gear; 36 px header; 28 px model rows with 16 px icons, 8 px padding and 7 px corners; 6 px list padding, 1 px gaps; 176 px right column with 28 px Effort rows; 18 px key caps (if kept); 188 px flyout.

## 3. Mode, Speed and switch rows: B. One line: label left, value and › right

*Consistency*

**Today:** Mode, Speed and boolean settings (Ultracode) are two-line rows, a 10 px muted label over a 12 px value, about 40 px tall, under 30 px one-line Effort rows. Needed only if the card shrinks: two-line rows are what fill the smaller right column first.

**B. One line: label left, value and › right** (from agentZ settings rows, Zed context menu): "Mode ……… YOLO ›" on one 28 px line, the label muted, as tall as the Effort rows above; Ultracode's switch sits where the value would be.

## 4. Corners: B. 10 px card and flyout, 7 px rows and tiles

*Consistency*

**Today:** The card's corners are 14 px, the flyout's 11 px, rows 8 px, Effort rows 7 px, rail tiles 8 px, key caps 6 px: five radii in one popover.

**B. 10 px card and flyout, 7 px rows and tiles** (from agentZ usage popover (Zed's popovers)): Card and flyout at 10 px, every row, Effort row and rail tile at 7 px, as the usage card beside the composer.

## 5. Checks, stars, key hints and the search rule: B. One accent check, plain ⌘ hints, hairline search

*Consistency*

**Today:** The current model has a 14 px accent check, the current Effort level a 14 px white check on a selected background, the flyout's choice an accent check. Favorites show boxed 21 px ⌘1–⌘9 key caps; stars are 12 px; the search field has a 1.5 px accent underline.

**B. One accent check, plain ⌘ hints, hairline search** (from Zed ui::KeyBinding + go-to picker): A 12 px accent check marks every chosen thing (model, Effort level, flyout choice); ⌘1–⌘9 are plain 11 px muted glyphs; stars 12 px; the search field sits over a 1 px hairline like the go-to picker's.

## 6. With the app's text size (⌘+ / ⌘−): B. In rems: the card scales with the text

*Consistency*

**Today:** The picker's boxes are in pixels (`px(560.)`, `px(34.)`), but its text is in rems, which ⌘+ and ⌘− grow from 10 to 24 px. At 16 px text the labels grow 14% inside the same boxes; the rest of the app (the go-to picker's `rems(34.)` width, `ui` components) grows with it.

**B. In rems: the card scales with the text** (from Zed ui (rems), agentZ go-to picker): Every size in the picker in rems (`rems_from_px`), so at 16 px text the card is 567 × 361 and at 12 px 425 × 271, always in the same proportion as at 14 px.
