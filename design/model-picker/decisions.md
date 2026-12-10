# Model picker: design decisions

Picked on the design board (`design/model-picker/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. What the chip opens: Not decided yet

*The picker*

**Today:** The model chip (“Opus 5.5 · High ⌄”) opens a menu of the thread’s agent’s models only: search, the agent’s favorites on top (marked in Settings › Agents › Models, per agent), then its models, Manage Models…, Effort as a row whose levels open beside it, and the agent’s on/off settings (Fast mode, Ultracode). Changing agent is a separate picker (“✻ Claude Agent ⌄”). Topic 1 of the last round puts agent, account, model and effort on one chip; this round is what that chip opens.

## 2. An agent with several accounts: Not decided yet

*The picker*

**Today:** The agent picker lists each account of an agent with several (Devin · Work, Devin · Personal, …) with its usage; the model menu is the thread’s account’s. Threads on an agent with several accounts show its logo in white on the account’s color (the icons decision, every account the first included).

## 3. Effort, Fast and the other settings: Not decided yet

*The picker*

**Today:** Effort is a row at the menu’s end (“Effort · High ›”) whose levels open beside the menu (model-visibility topic 13 A); the model’s on/off settings follow as switch rows (Fast mode, Ultracode).

## 4. Keys: Not decided yet

*The picker*

**Today:** ⌥⌘/ (Ctrl-Alt-/ on Linux) opens the model menu and ⌥⇥ moves the thread to its agent’s next favorite (Zed’s, model-visibility topic 12 A). Up, Down and Enter pick in the menu.

## 5. Favorites across agents: Not decided yet

*Favorites*

**Today:** Favorites are each agent’s own (the model-visibility round’s topic 11, “Each agent’s own”, as Zed): the picker lists only the thread’s agent’s, and ⌥⇥ cycles through them. You want them global now, as t3code’s are: its Favorites lists them from every provider, and picking one switches the provider.

## 6. How you star a model: Not decided yet

*Favorites*

**Today:** You star models only in Settings › Agents › Models (the model-visibility round’s topic 9, “Only in Settings”); the picker shows the favorites but has no star.

## 7. Where you order and manage favorites: Not decided yet

*Favorites*

**Today:** Each agent’s Settings › Agents › Models tab lists its models in Favorites, All and Hidden from picker, with a grip to reorder, a star and a Shown switch (model-visibility topics 1, 7, 8). With favorites global, their order is across agents.
