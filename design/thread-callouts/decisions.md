# Thread Callouts: design decisions

Picked on the design board (`design/thread-callouts/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Its look and where it sits: Not decided yet

*Error banner*

**Today:** render_errors draws ui’s Callout (Error: ⓧ, a 12 px title, the error in muted 12 px, copy and × at the top right) in a div with 8 px sides and 8 px under it, so it spans the whole thread, 8 px from its edges, with a rule along its top and a red tint at 8%. The composer under it is a card 16 px in from the sides and at most 736 px wide, centered. In a pane wider than 768 px the banner runs far past the composer on both sides. Pictures here are recreated from the code in HTML, not captured.

## 2. Its buttons: Not decided yet

*Error banner*

**Today:** Under the error’s text, a row: “Verify Google account ↗” as an Outlined button and Retry as a Subtle one, both ButtonSize::Compact (18 px) with the default 14 px label, larger than the callout’s 12 px title and text. Copy and × sit at the top right. Zed’s error callouts put Retry (and Authenticate, Select Model…) on the title’s line as Filled buttons with 12 px labels. The mocks use B of topic 1, for the size; the buttons don’t depend on it.

## 3. The sign-in card’s look: Not decided yet

*Sign-in card*

**Today:** When agentZ’s sign-in to an MCP server ends mid-thread (mcp-auth topic 4), the conversation shows a card at most 608 px wide: a 1 px amber border at 35%, an amber tint at 7%, ⚠, the title at 14 px, “The agent needs it to use the server. You’ll finish it in your browser.” in 10 px placeholder text, and Authenticate as agentZ’s Primary ActionButton (28 px, 13 px semibold, accent text on a blue border). The waiting card for a server an agent just added has the same layout, neutral, with a plug in a square, Not now and Sign In. Once signed in, both settle to “Signed in to cloudflare-api ✓”.

## 4. How the two read together: Not decided yet

*Both at once*

**Today:** Both show at once when a turn needs a sign-in and fails for another reason, as here: the amber sign-in card ends the conversation, and right under it the red full-width banner sits over the composer. Two warning surfaces in two styles (a rounded amber box, a square red strip) and three button styles (blue ActionButton, Outlined, bare).
