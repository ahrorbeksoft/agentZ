# Thread Panel: design decisions

Picked on the design board (`design/thread-panel/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. What the panel is: A. Docked column

*The panel*

**Today:** The details card floats at the top right of a sent thread, 272 px wide: This Mac with Reveal in Finder, the branch, Commit, Changes vs origin/main, New Subchat and the context bar. The header above it has Open (the last editor) ⌄, the card’s toggle, the changes (+192 −0), Terminal and ⋯ (the agent’s options).

**A. Docked column** (from Zed’s right dock): A full-height column at the right of the thread, under the header, with a border at its left; the conversation centers in what’s left.

## 2. What stays in the header: A. Title and toggle + also B. Keep Terminal

*The panel*

**Today:** Open ⌄, the details toggle, the changes (+192 −0), Terminal with its running dot, and ⋯ with the agent’s options (Reauthenticate, Log Out…, Reload Agent).

**A. Title and toggle** (from t3code’s ChatHeader): Only “project / title ⌄” and the panel’s toggle; Open, the changes, Terminal and the agent’s options are rows in the panel.

**Also take from B. Keep Terminal** (from new): Terminal stays in the header (it opens the drawer under the conversation, not something in the panel); the rest moves.

## 3. What the panel holds: A. One list, rules between

*The panel*

**Today:** Today’s card: This Mac with Reveal in Finder · main ⌄ · Commit ⌄ · Changes vs origin/main +192 −0 · New Subchat (and the lineage) · Context 28k / 1M.

**A. One list, rules between** (from t3code’s ThreadDetailsPanel order): Where it works (This Mac, Open in Zed, Terminal) · Git (branch, Commit, Changes) · Lineage and New Subchat · the agent with its options · Context.

## 4. The panel on a new thread: A. Pickers move into the panel

*New thread*

**Today:** No card. The headline “What should we build in agentZ?”, the composer, and a strip under it: Local ⌄ and This Mac ⌄ at the left, main ⌄ at the right. The header has the project and “New Thread”.

**A. Pickers move into the panel** (from t3code’s BranchToolbar in the panel): Machine, Checkout (Local, New Worktree, New Pasture), Branch, Open in Zed and Terminal as rows; the strip under the composer goes away.

## 5. When the window is narrow: A. Hides, toggle floats it

*Small windows*

**Today:** The card hides where it would leave the conversation under 560 px, and the header’s toggle floats it over the conversation. Under 480 px the header folds its buttons into ⋯.

**A. Hides, toggle floats it** (from today’s card, t3code’s popover mode): The panel hides; its toggle opens it as a card over the conversation, closing on a click outside.
