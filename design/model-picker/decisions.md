# Model picker: design decisions

Picked on the design board (`design/model-picker/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. What the chip opens: C. Agent first, then its models

*The picker*

**Today:** The model chip (“Opus 5.5 · High ⌄”) opens a menu of the thread’s agent’s models only: search, the agent’s favorites on top (marked in Settings › Agents › Models, per agent), then its models, Manage Models…, Effort as a row whose levels open beside it, and the agent’s on/off settings (Fast mode, Ultracode). Changing agent is a separate picker (“✻ Claude Agent ⌄”). Topic 1 of the last round puts agent, account, model and effort on one chip; this round is what that chip opens.

**C. Agent first, then its models** (from macOS cascading menus): The chip opens a short menu of agents and accounts (logo, name, usage left); hovering one opens its models beside it, and the effort levels beside the model. Favorites first in the first menu.

## 2. An agent with several accounts: A. Each account its own row

*The picker*

**Today:** Decided in topic 1: the chip opens a short menu of favorites and agents; hovering an agent opens its models beside it, and the effort levels beside a model. Today’s picker (the image) is one menu of the thread’s agent’s models, with a separate agent picker. The agent picker lists each account of an agent with several (Devin · Work, Devin · Personal, …) with its usage. Threads on such an agent show its logo in white on the account’s color, every account the first included.

**A. Each account its own row** (from agentZ’s agent picker today): The first menu lists every account of an agent with several as its own row (“Devin · Work”, its logo white on the account’s color) with its usage left at the right (red under 10%, the reset date when it’s used up, dimmed); its models open beside it.

## 3. Effort, Fast and the other settings: A. A model’s effort beside it; its other settings at the end of its menu

*The picker*

**Today:** Decided in topic 1: the chip opens a short menu of favorites and agents; hovering an agent opens its models beside it, and the effort levels beside a model. Today’s picker (the image) is one menu of the thread’s agent’s models, with a separate agent picker. Today the effort is a row at the menu’s end whose levels open beside it, and the model’s on/off settings (Fast mode, Ultracode) are switch rows under it.

**A. A model’s effort beside it; its other settings at the end of its menu** (from topic 1 C, with the model’s settings where they belong): Hovering a model opens its effort levels beside it (a click on the model keeps its current effort). The agent’s menu ends with the thread’s other settings, each a row with its own submenu: Speed (Standard / ⚡ Fast), and any on/off setting (Ultracode) as a switch row. Manage Models… last.

## 4. Searching every agent’s models: A. A search field on top of the first menu

*The picker*

**Today:** Decided in topic 1: the chip opens a short menu of favorites and agents; hovering an agent opens its models beside it, and the effort levels beside a model. Today’s picker (the image) is one menu of the thread’s agent’s models, with a separate agent picker. C as drawn has no search; today’s menu searches the thread’s agent’s models (fuzzy, accents ignored).

**A. A search field on top of the first menu** (from today’s search, across every agent): The first menu starts with “Search models…”, focused as it opens; typing turns the menu into one flat list of every agent’s matching models, each with its agent’s mark (and account), Up/Down/Enter to pick.

## 5. Keys: A. Zed’s, across agents, plus number keys

*The picker*

**Today:** ⌥⌘/ (Ctrl-Alt-/ on Linux) opens the model menu and ⌥⇥ moves the thread to its agent’s next favorite (Zed’s, model-visibility topic 12 A). Up, Down and Enter pick in the menu.

**A. Zed’s, across agents, plus number keys** (from Zed’s ToggleModelSelector and CycleFavoriteModels, t3code’s modelPicker.jump): ⌥⌘/ opens the first menu; ⌘1–⌘9 pick the favorite with that number (shown at its row’s end); ⌥⇥ cycles through every favorite, across agents. → opens a submenu, ← closes it, Enter picks.

## 6. Favorites across agents: A. An agent and a model, on top of the first menu

*Favorites*

**Today:** Favorites are each agent’s own (the model-visibility round’s topic 11, as Zed): the picker lists only the thread’s agent’s. You want them global now, as t3code’s are: picking one switches the agent.

**A. An agent and a model, on top of the first menu** (from t3code’s favorites (provider instance + model)): A favorite is an agent with a model (and the account, for an agent with several): its row in Favorites has the agent’s mark and the model’s name. Picking another agent’s switches the thread to it from your next message, with the handoff (last round’s topic 4); hovering it opens its effort levels.

## 7. How you star a model: A. A star in the models menu, on hover

*Favorites*

**Today:** You star models only in Settings › Agents › Models (the model-visibility round’s topic 9); the picker shows favorites but has no star.

**A. A star in the models menu, on hover** (from t3code’s ModelListRow): Each model row in an agent’s menu ends with a star: filled (amber) on favorites, shown on hover on the others (“Add to favorites”). In Favorites, hovering a row shows a filled star to remove it. Settings keeps its stars.

## 8. Where you order and manage favorites: C. Drag in the menu’s Favorites

*Favorites*

**Today:** Each agent’s Settings › Agents › Models tab lists its models in Favorites, All and Hidden from picker, with a grip to reorder, a star and a Shown switch (model-visibility topics 1, 7, 8). With favorites global, their order is across agents.

**C. Drag in the menu’s Favorites** (from t3code’s picker): Favorites are ordered by dragging their rows in the first menu; Settings has no list of them.
