# Thread Callouts: design decisions

Picked on the design board (`design/thread-callouts/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Its look and where it sits: C. Joined to the composer’s top

*Error banner*

**Today:** render_errors draws ui’s Callout (Error: ⓧ, a 12 px title, the error in muted 12 px, copy and × at the top right) in a div with 8 px sides and 8 px under it, so it spans the whole thread, 8 px from its edges, with a rule along its top and a red tint at 8%. The composer under it is a card 16 px in from the sides and at most 736 px wide, centered. In a pane wider than 768 px the banner runs far past the composer on both sides. Pictures here are recreated from the code in HTML, not captured.

**C. Joined to the composer’s top** (from new): The error becomes the composer card’s top section: inside its outline and 16 px corners, the tinted callout, a rule, then the input. × removes the section and the composer is plain again.

## 2. Its buttons: A. On the title’s line, Zed’s Filled

*Error banner*

**Today:** Under the error’s text, a row: “Verify Google account ↗” as an Outlined button and Retry as a Subtle one, both ButtonSize::Compact (18 px) with the default 14 px label, larger than the callout’s 12 px title and text. Copy and × sit at the top right. Zed’s error callouts put Retry (and Authenticate, Select Model…) on the title’s line as Filled buttons with 12 px labels. The mocks use B of topic 1, for the size; the buttons don’t depend on it.

**A. On the title’s line, Zed’s Filled** (from Zed: render_error_callout, retry_button, authenticate_button): As Zed’s thread errors: the buttons go in the callout’s actions slot, on the title’s line before copy and ×. Both ButtonStyle::Filled, ButtonSize::Default (22 px), LabelSize::Small (12 px): “Verify Google account ↗” then Retry. A narrow pane wraps them under the title, as Callout’s title row does.

## 3. The sign-in card’s look: D. Today’s, toned down

*Sign-in card*

**Today:** When agentZ’s sign-in to an MCP server ends mid-thread (mcp-auth topic 4), the conversation shows a card at most 608 px wide: a 1 px amber border at 35%, an amber tint at 7%, ⚠, the title at 14 px, “The agent needs it to use the server. You’ll finish it in your browser.” in 10 px placeholder text, and Authenticate as agentZ’s Primary ActionButton (28 px, 13 px semibold, accent text on a blue border). The waiting card for a server an agent just added has the same layout, neutral, with a plug in a square, Not now and Sign In. Once signed in, both settle to “Signed in to cloudflare-api ✓”.

**D. Today’s, toned down** (from agentZ today; Zed: Button sizes): Today’s layout with the amber border and fill removed: a neutral box, ⚠ kept in amber as the only color, the title at 13 px, the line at 12 px muted, Authenticate Filled 22 px with a 12 px label.
