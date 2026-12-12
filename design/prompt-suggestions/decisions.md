# Prompt Suggestions: design decisions

Picked on the design board (`design/prompt-suggestions/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. How the suggestion shows: A. The placeholder is the suggestion, then an outlined ⇥ Tab key

*Composer*

**Today:** The composer is a rounded card (16 px corners, a faint outline) at the thread’s foot: a two-line editor whose placeholder says “Message the agent…” in every state, over a footer with the round paperclip attach button, the who-answers chip (“✻ Opus 5.5 · High ⌄”), then the context ring and the round ↑ Send at the right, dimmed while the composer is empty. Nothing is suggested after a turn. The picture is from December 8 and is out of date: its footer still has +, the agent chip, a separate Mode menu and a square Stop; the mocks follow today’s code (composer.rs, send_button.rs).

**A. The placeholder is the suggestion, then an outlined ⇥ Tab key** (from t3code): In an empty composer after a turn, the suggestion takes the placeholder’s place, in the placeholder’s color, and an outlined “⇥ Tab” key cap follows its last word (8 px after it, on the same line, wrapping with the text). The key cap is a button: under the pointer its text brightens. Typing anything brings back an ordinary empty-composer state; the suggestion never shows over a draft.

## 2. Keys and clicks: A. Tab accepts + B. → accepts + C. Esc dismisses it for that turn + D. Clicking the hint accepts + E. Clicking the suggestion text accepts

*Composer · pick any*

**Today:** In the composer today, Tab takes the highlighted slash command or mention from their menu and otherwise passes on (it types nothing); → moves the cursor; Esc closes a menu, then the find bar, then cancels editing a message, then stops a running turn; a click in the editor focuses it.

**A. Tab accepts** (from t3code): Tab in an empty composer, with no slash or mention menu open and no modifier held, puts the suggestion in the composer with the cursor at its end. With text typed, or a menu open, Tab does what it does today.

**B. → accepts** (from t3code): The right arrow, under the same conditions as Tab, accepts too. In an empty composer → has nothing to move past, so it takes nothing away.

**C. Esc dismisses it for that turn** (from t3code): Esc in an empty composer with a suggestion hides it until the agent’s next turn ends; “Message the agent…” comes back. The suggestion stays dismissed in every pane and window showing that thread. Menus and the find bar still close first, and a suggestion only shows while nothing runs, so Esc gives up nothing it does today.

**D. Clicking the hint accepts** (from t3code): The ⇥ Tab key cap (or the topic 1 pick’s hint) is a button: a click accepts, as Tab does, and keeps the focus in the editor. Its text brightens under the pointer.

**E. Clicking the suggestion text accepts** (from new): A click anywhere on the suggestion’s words accepts it too.

## 3. The setting: A. A switch in General › Experimental, off by default

*Setting*

**Today:** Settings › General › Experimental has one row, ACP v2 (a switch, off). Nothing asks agents for suggestions. The picture is from December 10; Server has gained “Continue threads after restarts” since.

**A. A switch in General › Experimental, off by default** (from t3code (Labs’ PromptSuggestionsRow)): A row under ACP v2: “Suggest next prompt”, “Show a predicted next message in the empty composer after a turn. Tab uses it. Each is an extra request on your plan. Only Claude Agent sends them; agents started before the change keep their setting until they restart.” Off until you turn it on, for every agent and machine, as ACP v2 is; Reset puts it back to off.
