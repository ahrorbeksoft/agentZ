# The browser tab: design decisions

Picked on the design board (`design/web-tab/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: settled.** All 3 topics are decided. `design-board handoff web-tab` exports the picked mocks for building.

## 1. 1. The icon: A. A dot in the corner

*The tab*

**Today:** A red number when threads need you. Working and finished look the same as nothing going on.

**A. A dot in the corner** (from what I suggested): Blue while any thread works, green once one finished that you haven’t opened. The red number stays for threads that need you, and wins over both. Nothing moves.

## 2. 2. The title with a thread open: A. Only what you’d act on

*The tab*

**Today:** Always the thread’s name, then agentZ.

**A. Only what you’d act on** (from what I suggested): (2) when threads need you, ✓ when this one finished and you haven’t looked. While it works the title stays as it is, and the icon says so.

## 3. 3. The title with no thread open: A. How many work

*The tab*

**Today:** Just “agentZ”.

**A. How many work** (from what I suggested): “3 working · agentZ”, or “(2) agentZ” when some need you. Settings, Usage and Stats keep their own names.
