# 12. In a conversation (settles w2-40, w2-41 step 1, w2-23, w2-7)

Picture `img/12-conversation.png`, drawn by `r12.js`. Four parts, each picked by itself ("12 A" is A in all four; "12.1
today" keeps that one). Everything is drawn at the app's own size, in a conversation 560 px wide; 12.2 A is the app's real code look.

## 12.1 A long message of yours. `agent_view/messages.rs` (the user's bubble), `find.rs`, `message_edits.rs`

**A (pick): cut, with "Show Full Message".** Only the user's own messages: those from other threads keep their folded bubble.
- Cut when the text is taller than 16 lines (16 × the text's line height, 336 px at the default size): shows 12 lines (252 px),
  the last 56 px fading into `user_message_background` (a `linear_gradient` from that color at 0 to it at 1, as
  `work_group_steps.rs` fades its steps). A message of 13 to 16 lines is never cut, so opening always shows something worth it.
- Under the text, 4 px below (`mt_1`), inside the bubble at its left: `Button` "Show Full Message", and "Show Less" once open, exactly as
  an error's "Show Full Error" / "Show Less" in `notices.rs` (`ButtonStyle::Transparent`, `LabelSize::Small`, `Color::Muted`).
  The button has 4 px of its own at each side, so `-ml_1` puts its words under the text's left edge. Only the
  button toggles, so text can still be selected. It's a real button for the keyboard.
- Open ones are kept in `expanded_messages` through `toggle_message` (its scroll hold, `remeasure_entry` and motion, `animated_height`,
  none with Reduce motion), as folded bubbles are. Show Less
  from far down must leave the bubble's end in view, not jump past the reply.
- Opens by itself: the match Find goes to is in it (`reveal_find_match`, the same fix as w2-14), a Go To result whose words are in the cut part, and Edit from Here (the composer has all the text anyway).
- Copy Message copies everything, open or not. Pictures and chips above the cut show as always; pictures don't count as lines.
- Phone: the same, in its text size, inside its bubble shape; the long-press sheet keeps working over the button.
- The height is known only after layout: decide it from the markdown's measured height, and keep the row's measured height right
  (the pitfall in AGENTS.md on rows measured above the view), so nothing jumps while an old thread opens.
**Today (if kept).** Nothing to build.

## 12.2 Formulas in a reply. `crates/markdown/src/parser.rs`, `markdown.rs`

**A (pick): as code, exactly as written.** An option on `MarkdownOptions` (say `formulas`), on for replies, plans and summaries, off
for the user's own messages and tool output. `$…$` draws as inline code, `$$…$$` as a code block with no language (the reply's own code
look: border `border`, 8 px corners, copy on hover), both with the text between the signs byte for byte (`\,` stays), without the dollar
signs; copying the reply gives the source with them. A `$$…$$` inside a sentence is inline code.
- **Don't just turn `ENABLE_MATH` on and turn wrong ones back into text.** Run against pulldown-cmark 0.13.6, "**$5** to **$10**" and
  "It costs **$5**, not **$7**." come out as one formula that has swallowed the bold marks; so do "$5-$10", "US$5 or A$6",
  "$HOME/$USER" and "${A}${B}". Decide before parsing instead. `w9/formulas.rs` does it and prints both ways for 26 strings:
  1. Walk the text and pair the signs. An opening one has no letter or digit before it and no space after it; its closing one is the
     next of the same kind in the paragraph, has no space before it, and no letter, digit, `_`, `{` or `(` after it.
  2. In a copy of the text, write a byte that means nothing (U+0001) over every `$` that isn't in a pair. `\(…\)` anywhere, and `\[…\]`
     alone in its paragraph, which some models write, become `$$…$$` in the copy: every sign has as many bytes as before, so all ranges
     still fit the real text. Today Markdown eats those backslashes.
  3. Parse the copy with `ENABLE_MATH` and read every range from the real text. A parsed string that is kept (`SubstitutedText`, a link's
     title) gets its `$` back, and `event_for` compares with the copy, or every price turns into a substituted text with U+0001 in it.
- `$` in code spans and code blocks is untouched (pulldown reads code first), as is `\$`.
- "price $5 or 10$." still reads as a formula: it can't be told apart, and is rare.
- While a formula streams in and has no end yet it's plain text; it turns into code once closed.
- Test: the strings of `w9/formulas.rs` that hold prices, shell names and bold, `$a^2 + b^2 = c^2$`, and `$$\int_0^1 x^2 \, dx$$`. Take
  ENABLE_MATH out of `UNWANTED_OPTIONS` (parser.rs:1067). HTML entities and `\` inside a formula stay as typed.
**B: drawn.** A renderer agentZ doesn't have (t3code uses KaTeX, which is JavaScript): fonts, layout of fractions, sums, roots and
matrices, selection and copy. Its own round if picked; A first, as it's what B falls back to for what it can't draw.

## 12.3 The lines between messages. One function for all of them (say `agent_view/divider_line.rs`)

**A (pick): one look.** Row: full width, `px_5`, `gap_3` (12 px) between the lines and the words. Space above and below stays each
one's own: `pt_3` over a message (edit, handoff, model switch, merge), `py_2` for a row by itself (compaction, update, model change in a turn). Lines: 1 px, `border`,
`min_w_4`. Words: 12 px (`LabelSize::Small`), `Color::Muted`, sentence case; icon 12 px (`XSmall`) muted; 6 px between them;
`fold_arrow` (› / ⌄, 12 px, muted) last when it opens. The whole row is the click target when it opens.
Who uses it (all already have this look except the ones marked): the edit's (`render_edit_divider`), the handoff's and both model
switches' (`handoffs.rs`), "Merged back from …" (`forks.rs`, whose title stays a link), "… updated to 0.34.0" (`turn_marks.rs`, now
`gap_2`), the plan's "Plan → Default" (`render_mode_switch`, now paler, `text_placeholder`, 10 and 5 px gaps; it sits inside its tool
call's `mx_5`, so it takes no `px_5`), and **the compaction's** (`render_compaction`, now a Zed Button in full text color between
`ui::Divider`s, whose lines are `border_variant`).
The pills stay as they are, since each is a button to another thread: the fork's (forked-thread 2, "current is fine") and "Subthread of" /
"Context from" at the top (`conversation.rs`, drawn in topic 9).
Compaction words: "Compacting context…" (the loading ring for the icon), "Context compacted", "Compaction failed" (the failed icon
and the words in `error`), "Compaction canceled", "Compacting before the cache expires…" (as now), "Auto-compacted before cache expiry" (as now), and
for a status it doesn't know "Context compaction".
Opened: the row stays as it is with ⌄, and under it, 6 px below, the summary or the error in a card: 1 px `border`, 8 px corners,
8 × 12 px padding, 13 px text on 20 px lines. The foot with ⌃ goes (consistency 5 took ⌃ from folds); a summary taller than the
view ends in "Show Less" as 12.1's, so it can still be closed from its end.
Keep: `reveal` scrolling, following the tail, the tests' selectors (`compaction-{index}`), the phone. The tests in `agent_view/tests/notices.rs` (a tall summary among them) and
docs/architecture.md's Session notices and compaction name today's words and the foot.

## 12.4 Settings beside another agent's models. `model_picker/render/controls.rs` (render_right_column)

**A (pick): full color, and it says what for.** Remove both `opacity(0.5)` (header and body). In the header, where the composer's
model is named, another agent's column says **"For new threads"**: `secondary_size()` (11 px), `Color::Muted`, right-aligned. It
always fits: heading 48 + 8 + 82 px of 156. Tooltip on the header: "What new Quill threads start with. Pick a model to use it
here." with the agent's name (and the account's, for an agent with several). For screen readers and tests keep a selector
(`model-picker-options-other`) in place of `model-picker-options-dimmed`.
Clicks, the accent ring round the composer's own tile, no ✓ in the other agent's models: all as today (`set_target_setting`).
Same words on the phone's sheet if it shows this column. Changes 429a784d's look, which no round picked. The test in
`agent_view/tests/models/tabs.rs:78` looks for the old selector. Correct docs/architecture.md:3097 ("shows dimmed there").
