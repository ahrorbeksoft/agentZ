# Thread Panel: design decisions

Picked on the design board (`design/thread-panel/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. What the panel is: Not decided yet

*The panel*

**Today:** The details card floats at the top right of a sent thread, 272 px wide: This Mac with Reveal in Finder, the branch, Commit, Changes vs origin/main, New Subchat and the context bar. The header above it has Open (the last editor) ⌄, the card’s toggle, the changes (+192 −0), Terminal and ⋯ (the agent’s options).

## 2. What stays in the header: Not decided yet

*The panel*

**Today:** Open ⌄, the details toggle, the changes (+192 −0), Terminal with its running dot, and ⋯ with the agent’s options (Reauthenticate, Log Out…, Reload Agent).

## 3. What the panel holds: Not decided yet

*The panel*

**Today:** Today’s card: This Mac with Reveal in Finder · main ⌄ · Commit ⌄ · Changes vs origin/main +192 −0 · New Subchat (and the lineage) · Context 28k / 1M.

## 4. The panel on a new thread: Not decided yet

*New thread*

**Today:** No card. The headline “What should we build in agentZ?”, the composer, and a strip under it: Local ⌄ and This Mac ⌄ at the left, main ⌄ at the right. The header has the project and “New Thread”.

## 5. When the window is narrow: Not decided yet

*Small windows*

**Today:** The card hides where it would leave the conversation under 560 px, and the header’s toggle floats it over the conversation. Under 480 px the header folds its buttons into ⋯.
