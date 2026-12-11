# Model picker (round 2): design decisions

Picked on the design board (`design/model-picker-2/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Account rows in the first menu: A. Account name only

*Model picker*

**Today:** Multi-account rows repeat the agent’s name before the account (“Devin · ahrorbeksoft@g…”) even though the colored badge already carries the agent’s logo. That wastes ~45 px and truncates every email.

**A. Account name only** (from user request): When a row is an account of a multi-account agent, drop the “Agent · ” prefix and show only the account’s name (or email). The colored badge carries the agent’s logo; single-account agents still show their agent name (“Google Antigravity”, “Claude Agent”). Hover tooltip can still show “Devin · alex.work@gmail.com”.

## 2. Search in the models menu: A. Pinned search at top of the models menu

*Model picker*

**Today:** “Search models…” sits pinned at the top of the first menu (which only lists 5 agents/accounts), while the models menu beside it has no search even when an agent offers dozens of models.

**A. Pinned search at top of the models menu** (from user request): Remove search from the first menu completely. The models menu opens with a pinned “Search models…” field at top that filters that agent/account’s models (fuzzy match, highlighted letters). Opening the picker opens the current agent’s models menu right away with search focused, so you can type immediately or arrow/hover the first menu to switch agents.

## 3. Models list max-width and scrolling: A. Pinned search & footer, scrolling model list, 220–280 px max-width

*Model picker*

**Today:** The models menu is a fixed 210 px wide and puts models, Speed, toggles, and Manage Models… inside one scroll box. Long model lists push the bottom controls out of view, and longer model names clip early.

**A. Pinned search & footer, scrolling model list, 220–280 px max-width** (from user request): Search stays fixed at top, only the model rows scroll (max-height ~210 px, ~7–8 visible rows), and Effort / Speed / toggles / Manage Models… stay pinned at the bottom. Menu width adapts to content between 220 px and a 280 px max-width, truncating longer names with a tooltip.

## 4. Effort selection at the bottom of the models menu: B. Selection row with submenu (“Effort   High ›”)

*Model picker*

**Today:** Hovering any model opens a 3rd floating “Effort” menu beside it, and every model row carries a “›” chevron. That creates three cascading menus across the screen.

**B. Selection row with submenu (“Effort   High ›”)** (from macOS menu row, matching Speed): Model rows drop their “›” chevron. At the bottom of the models menu, “Effort High ›” sits right above “Speed Standard ›” in the exact same row style, opening the small Effort list only when you hover/click Effort.

## 5. Speed row and bottom settings: B. Plain “Fast mode” switch (no icon, no submenu)

*Model picker*

**Today:** “⚡ Speed Standard ›” has a lightning bolt before Speed, while “Ultracode” right beneath it has no icon — pushing Speed out of alignment with the rest of the menu.

**B. Plain “Fast mode” switch (no icon, no submenu)** (from matching Ultracode’s switch row): Remove the bolt and turn Speed into a plain “Fast mode” switch row, matching “Ultracode” directly underneath it. One click toggles Fast mode on or off without any submenu.

## 6. Model label on running turns and reply footers: A. Remove from both; show only in timestamp hover tooltip

*Thread*

**Today:** While a turn runs, its header puts “Gemini 4 Neon · High” at the far right of “Working for 17s”. Once it finishes, the reply footer repeats “· Gemini 4 Neon · High” after the timestamp.

**A. Remove from both; show only in timestamp hover tooltip** (from user request + quiet inspection): Remove the model label completely from “Working for …” and from every finished reply footer (leaving just the action icons and “23:14”). Hovering the timestamp quietly shows the model and effort in a tooltip if you ever want to check an older turn.
