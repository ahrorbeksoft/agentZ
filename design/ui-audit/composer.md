# UI audit: composer, model picker, requests, subthreads, snooze and pins

December 15, 2026. This audit covers these rounds: composer, composer-2, composer-subthreads,
agent-input, model-picker through model-picker-7, model-visibility, agent-switching, subthreads,
subthreads-3, subthreads-machines, agent-subagents, devin-fusion, snooze and pins. It's the list
the fix tasks will be built from.

**How it was checked.** The app was built from this branch (`70eaf6a1`) and run natively on
Linux under Xvfb at 1440×900, in the dark theme ("Neutral Dark"). It used a scratch data
directory with two custom agents:
- **Mock:** the mock agent with two accounts.
- **Fusion Mock:** the mock with `MOCK_MODELS_FILE=devin_models.json` and
  `model_grammar: "devin"`.

The mock's prompts (`demo`, `running`, `run-tests`, `question`, `questions`, `plan`, `form`,
`page`, `subagents 1`, `mcp delegate_tasks …`, `hello`) scripted the states. Screenshots are in
`img/`, full window at 1440×900. Code locations are under `crates/app/src/` unless they say
otherwise. Each finding was seen in the app or read in the code, and says which.

**Not seen** (code only, or not at all):
- The batch card "Started N subthreads". The mock reports its `delegate_tasks` call as echoed
  JSON, so no card is drawn.
- The results row's Show more, and the caps with 100 subthreads.
- The machine menu. It needs a second machine.
- The limit notice.
- Image chips and markup.
- The macOS look. I didn't use the Mac box; everything here is Linux.

Sizes: **S** is under an hour, **M** is about half a day, **L** is a day or more, or needs a
decision first.

**Superseded or removed, not counted as mismatches:**
- composer-2 topics 7–8. The user dropped them.
- composer-2 topic 1's strip under the card. thread-panel moved the machine, checkout and
  branch into the panel.
- composer-subthreads topic 1's "mic" comment, and model-picker-3 topic 8. Dictation was
  removed in `10bd5df7`.
- model-picker-3 topic 7's "Steer ↵" pill and composer-subthreads topic 2's Steer/Queue words.
  The user's word of December 12 replaced them with one ↑ button; see the comment at
  `agent_view/send_button.rs:63-66`.
- model-picker topics 1–4 and model-visibility topics 13–14. The 3-column card replaced them
  (model-picker-3, then rounds 4–7).
- model-visibility topics 9–11. Replaced by model-picker topics 6–8: favorites are global and
  starred in the menu.
- model-picker-3 topic 2 and composer-2 topic 10, which put usage % in the picker. Replaced by
  model-picker-4 topic 1 A ("zero percentages").
- subthreads-3 topic 5. The user asked for t3code's background-work line instead (`9a16fbcb`).
- agent-switching topic 1, two pickers. composer-subthreads topic 1 replaced it with one
  who-answers chip.
- agent-switching topic 4, the footer's icon. The thread-timeline round replaced it.

---

## model-picker-6 and -7, devin-fusion, model-picker (the picker card)

What's right: the card is 494×314 px (round 6 B asked for 496×316). The rail is 40 px with an
accent bar on the active tab and a ring on the composer's agent. Mode and Speed are headings
over value rows (round 7 D). The Mode flyout is 214 px (round 7 A). There's "No effort levels",
"Star any model to pin it here", and fusion leads with a muted "+ SWE-2 Medium".

1. **The current fusion row truncates its own name when there's room for it** (devin-fusion 1
   C: "Claude Opus 5.5 + SWE-2 High ✓"). Once picked, the row reads "Claude Opus… + SWE-2
   Medi… ✓" with about 60 px free after it. Unpicked, the same row shows in full.
   - Seen: `img/devin-fusion-current-row-and-clipped-column.png`.
   - Code: `model_picker/render.rs:562-603`. Name, suffix and check share a `min_w_0` box that
     shrinks against the `flex_1` spacer.
   - Fix: give the name a `flex_shrink_0` up to its width (or let the inner box `flex_1`), and
     truncate only the suffix. **S**
   - **Fixed** (December 15, 2026): the lead's name no longer shrinks, only its suffix does, and the row's
     spare spacer went. Seen: `design/ui-polish/composer/``2-3-fusion-picker-after.png`.
2. **The right column cuts off Speed and hides Fast when a fusion model is chosen.** The
   Sidekick heading and row (devin-fusion 1 C) push Mode and Speed down. "Standard ›" is cut
   at the card's bottom edge and the Fast switch is out of sight, with no scrollbar or fade.
   - Seen: the same image, and `img/devin-fusion-sidekick-flyout.png`.
   - Code: `model_picker/render/controls.rs:142-166`. The body is `overflow_y_scroll` with no
     scrollbar. The card is fixed at `CARD_HEIGHT` 316 (`model_picker/render.rs:26`).
   - Fix: tighten the column (one hairline and gap less, 24 px headings over 26 px rows), and
     when it still overflows, show a scrollbar or a bottom fade. **M**
   - **Fixed** (December 15, 2026): a scrollbar shows whenever the column overflows; nothing was resized.
     Seen: `2-3-fusion-picker-after.png`, `2-fusion-picker-after-scrolled.png`, and
     `2-plain-picker-after.png` (no scrollbar when it fits).
3. **An agent that hasn't run yet can't be picked at all.** Its tab says "Models load when this
   agent starts". A tile click only switches tabs (`model_picker/render.rs:383-385`), so in a
   new thread there's no way to switch to it until something else starts the agent. I had to
   open Settings › Agents › Mock to load its models.
   - Seen: `img/model-picker-models-not-loaded.png`.
   - Code: `model_picker/render.rs:788-800`.
   - Fix: opening the tab should start the agent's empty session (as its Settings page does)
     and show a loading row. Failing that, offer "Use Mock" so the thread switches and loads it.
     **M**
   - **Fixed** (December 15, 2026): opening the tab already started a logged-in account's agent; it now
     also starts one whose login isn't known yet and whose models aren't either, and says
     "Loading models…" meanwhile. An account known logged out still isn't started. Seen:
     `4-models-loading-after.png`, `4-models-loaded-after.png`.
4. **Search matches the agent's name, so every model matches.** "son" lists all nine Fusion
   Mock models, because "Fu**s**i**on** Mock" fuzzy-matches; only "Claude Sonnet" is
   highlighted, and it's fourth. Fusion results are cut to "Claude… + SWE…" beside the agent
   column. model-picker-3 topic 5 asked for a search of every agent's models, each match with
   its icon and account; model-picker-2 topic 2 asked for highlighted letters.
   - Seen: `img/model-picker-3-search.png`.
   - Code: `model_picker/data.rs:578-612` (`target_matches`, the fuzzy match on
     "{target_label} {full_name}", and no ranking).
   - Fix: match the agent's name only by word prefix, put name matches first, and drop the
     agent column's text to the icon and its tooltip so names have room. **S**
   - **Fixed** (December 15, 2026): agent, account and group words match only as word prefixes, and
     model-name matches come first. The agent column's text is as it was. Seen:
     `6-search-after.png`.
5. **⌘ shows on Linux and in the browser.** The Favorites tooltip reads "Favorites (⌘1–⌘9)",
   and favorite rows end in "⌘1"…, while the keys are `secondary!("1")`, which is Ctrl on
   Linux.
   - Code only: `model_picker/render.rs:217`, `:492`; `agent_view.rs:213-221`.
   - Fix: draw the hint with `ui::KeyBinding` for `PickFavorite(n)`, or by platform. **S**
6. **Every model row has a hover tooltip with its own name**, even when nothing is cut. GPUI
   tooltips follow the cursor, so a box trails the pointer across the list. The user already
   had the chip's tooltip removed for this (`1f60e544`). model-picker-2 topic 3 asked for a
   tooltip only on truncated names.
   - Code: `model_picker/render.rs:608`.
   - Fix: only add it when the name is truncated, or use the row's full name in a delayed
     tooltip. **S**
7. **The flyout title doesn't match its heading.** The heading says "Mode" (round 7 D), but its
   flyout is titled "Agent Mode".
   - Seen: `img/model-picker-7-mode-flyout.png`.
   - Code: `model_picker/render/controls.rs:279` vs `:511`.
   - Fix: title the flyout "Mode". **S**
8. **The card sits on the chip with no gap.** Its top edge lands on the composer card's bottom
   border at y=583, so it reads as glued on.
   - Seen: `img/model-picker-7-card.png`.
   - Fix: offset it 4–6 px from the chip, as Zed's popovers are. **S**
9. **The right column's headers are mixed sizes.** "Thinking" is 12 px, while "Mode" and
   "Sidekick" are 11 px (round 6 B: secondary text 11 px). An agent with no levels gets
   "Effort" instead.
   - Code: `model_picker/render/controls.rs:48`, `:79-81`.
   - Fix: one heading style, 11 px muted, one word ("Thinking") for every agent. **S**
10. **The chip's text weight changes with the model.** A plain model's chip ("Sonnet · Medium")
    is all muted until hover. A fusion chip's lead is bright text with a muted rest. Two
    threads side by side look inconsistent.
    - Seen: `img/devin-fusion-plain-chip.png` vs `img/devin-fusion-current-row-and-clipped-column.png`.
    - Code: `agent_view/composer.rs:577-589` vs `agent_view/who_answers.rs:274-292`.
    - Fix: give every chip devin-fusion 6 B's rule: the model in text color, "· effort" muted.
      **S**
11. **"Other" is a fixed list** (devin-fusion 2 C: "makers with fewer than three"). Code only:
    `model_picker/devin.rs:37-45`.
    - Fix: count each maker's models and fold the small ones into Other. **S**

## model-visibility (Settings › Agents › an agent › Models)

1. **The "Models" heading changes size between Shared and an account.**
   - On an account it's a 14 px semibold section title. On Shared it's a 12 px muted label
     with a 10 px "3 models".
   - Seen: `img/model-visibility-account-tab.png` vs `img/model-visibility-shared-tab.png`.
   - Code: `settings_page/agent_models.rs:438`, `:522-526`.
   - Fix: one heading, Settings' section style, with the counts in 12 px muted beside it. **S**
2. **Fusion pairings look like duplicates.** The list shows two "Claude Opus 5.5" rows; the
   pairing's "+ SWE-2 Medium" sits far right by the switch. The picker groups by maker under a
   Fusion heading (devin-fusion 2 C).
   - Seen: `img/model-visibility-fusion-list.png`.
   - Fix: put the suffix right after the name, as the picker does, and use the picker's group
     headings in this list. **M**
3. **The group label and counts are 10 px.** "All" has no heading (topic 7 D: Favorites, All,
   Hidden from picker), "Hidden from picker" is 10 px, and the counts "9 models · 2 hidden"
   are 10 px. Nothing else in Settings is that small.
   - Code: `settings_page/agent_models.rs:526`, `:569-584`.
   - Fix: 12 px headings for All and Hidden from picker; counts at 12 px. Favorites stays out,
     per model-picker topic 8 C. **S**
4. **Hidden models look different in Settings and in the picker** (topic 3 A). Defaults' menu
   dims a hidden model with `opacity(0.5)`, a 10 px `Chip`, and a Small check. The picker uses
   the Placeholder color, an 11 px chip, and the 12 px accent check.
   - Code only: `settings_page/agent_defaults.rs:203-219` vs `model_picker/render.rs:576-601`.
   - Fix: share one "Hidden" tag and one check. **S**
5. **The empty-search wording differs.** The picker says "No matching models" and Settings
   says "No models match." (topic 7 A).
   - Code: `model_picker/render.rs:737`, `settings_page/agent_models.rs:621`.
   - Fix: use "No models match." in both. **S**
6. **The Defaults menu says "Last used"** where topic 15 A has "Agent's choice". Code only:
   `settings_page/agent_defaults.rs:172-176`.
   - It may be deliberate. If so, record it in the round's decisions; otherwise rename it. **S**
7. **Not built:** the chip's tooltip listing ⌥⌘/ and ⌥⇥ (topic 12 A). It was removed on the
   user's word (`1f60e544`), so the keys are only in the shortcut sheet. No change unless the
   user wants them back.

## composer, composer-2 and model-picker-3/-5 (the composer card)

What's right:
- The card grows to 8 lines, then scrolls (`img/composer-grows-to-8-lines.png`).
- The @ menu groups its matches. A mention is an outlined chip in the code font.
- The paperclip menu has Files & Directories, Threads, Artifacts and Image; Image is greyed
  for an agent without images.
- The right-click menu has Cut, Copy, Paste and Paste as Plain Text.
- Send is a round ↑: grey when empty, light when ready. Stop is a soft-red round button.
- The Plan pill appears only in Plan mode (`img/agent-input-plan.png`).

1. **The context ring looks like a loading spinner.** At low usage it's a 16 px blue arc on a
   track you can barely see, beside Send. It stays there after the turn ends, so the composer
   always looks busy.
   - Seen: `img/composer-2-thread-composer.png` (spinner-like mark left of ↑).
   - Code: `agent_view/usage.rs:43-45`.
   - Fix: draw the track at `border` strength, and either grey the arc until 50% or show the
     ring only once context is over a threshold, as t3code does. **S**
   - **Fixed** (December 15, 2026): the track is drawn in `border`, and the ring shows only from half
     full. Seen: `1-context-ring-after-low.png`; the mock's context never reaches half, so
     the ring with its new track is covered by a test only.
2. **The composer card, the bar above it and the conversation have three different widths.**
   The conversation column is 696 px. The activity bar is 712 px (`MAX_CONTENT_WIDTH - 24`).
   The card is 736 px. So none of their edges line up, and the snooze callout (below) is wider
   still.
   - Seen: `img/composer-subthreads-queue.png` (edges at x=377, 369 and 357).
   - Code: `agent_view.rs:181`, `agent_view/activity_bar.rs:541`, `agent_view/composer.rs:206`,
     `agent_view/layout.rs:166-179`.
   - Fix: one column width. Inset the activity bar to the card's inner edge (16 px radius) and
     the text column to the card's text inset, or make all three 736 px. **M**
   - **Left as is** (December 15, 2026): not a one-constant fix. All three share the 736 px column; the
     bar is a tab inset 12 px from the card's sides on purpose, and the text is padded 20 px
     inside the column. Lining them up means moving the conversation's text or the bar.
3. **The @ menu covers the new-thread headline and isn't aligned with the card.** It opens
   above the composer, 26 rem wide, about 9 px right of the card's edge, over "What should we
   build in proj ?". Its "Files" heading is 10 px.
   - Seen: `img/composer-mention-menu.png`.
   - Code: `mention_menu.rs:71-75`.
   - Fix: align it to the card's left edge. On the new-thread screen open it below the card,
     which has room, and use the 11 px heading the picker uses. **S**
4. **The paperclip menu is cramped.** Its rows have 12 px text, 12 px icons and no top or
   bottom padding, and it sits 2 px off the paperclip.
   - Seen: `img/composer-add-context-menu.png`.
   - Code: `agent_view/mentions.rs:638-670`.
   - Fix: use `ContextMenu`'s normal row height and padding, as the right-click menu does.
     **S**
5. **Cut is enabled with nothing selected.** Copy is greyed out, but Cut isn't (composer topic
   7 A: Zed greys out what can't act).
   - Seen: `img/composer-right-click-menu.png`.
   - Code: `agent_view/mentions.rs:720`.
   - Fix: `action_disabled_when(!has_selection, "Cut", …)`. **S**
6. **A mention chip's code font reads larger than the text beside it**, and the chip leaves a
   double space after it ("README.md  and fix it").
   - Seen: `img/composer-mention-chip.png`.
   - Fix: size the chip's label in `buffer_font` at the UI size minus 1 px, as Zed's crease
     does, and don't add a trailing space when the text already has one. **S**
7. **The new-thread headline has a stray space**, "What should we build in proj ⌄ ?". It's
   outside these rounds, but it's the first thing on the composer screen
   (`img/model-picker-new-thread.png`).
   - Fix: no gap before "?". **S**

## composer-subthreads (composer, queue, subthreads, sheets, text size)

1. **Editing a queued message takes it off the queue** (topic 3 A: "Edit puts it in the
   composer but keeps its place in the queue: the row shows it's being edited and Send becomes
   'Update queued message'"). In the app, Edit removes the row ("2 Queued Messages" becomes "1
   Queued Message"), and sending it queues it again, last.
   - Seen: `img/composer-subthreads-queue.png` → `img/composer-subthreads-queue-edit.png`.
   - Code: `agent_view/activity_bar.rs:479-497` (`remove_queued_message`).
   - Fix: keep the row, marked "Editing", and update it in place; Send's tooltip says "Update
     Queued Message". **M**
   - **Fixed** (December 15, 2026): Edit keeps the row, marked "Editing…"; Send updates it in place
     (`Request::UpdateQueuedMessage`) and its tooltip says "Update Queued Message"; Escape
     leaves the edit. Seen: `5-queue-edit-after.png`, `5-queue-updated-after.png`.
2. **The queue rows aren't the picked design.** Topic 3 A: "2 queued messages", each row's
   text with ↑ "Send into the current turn", a pencil and × on hover, and "Send Now goes". The
   app has:
   - "2 Queued Messages" in title case, and "Clear All".
   - A trash icon, a pencil, a text "Steer" button and a text "Send Now" button.
   - The first row shows its buttons without hover.
   - Seen: `img/composer-subthreads-queue.png`.
   - Code: `agent_view/activity_bar.rs:164-166`, `:192`, `:315-349`.
   - Fix: icon buttons ↑, pencil and × on hover only; drop Send Now (Steer does that for
     agents that can't steer); the header reads "2 queued messages". **M**
3. **An agentZ subthread is labelled "Subagent of"** at the top of its conversation, while its
   breadcrumb pill on the same screen says "Subthread" (topic 10 A: "agentZ's own stay
   'Subthread'").
   - Seen: `img/composer-subthreads-subthread-full-screen.png`,
     `img/composer-subthreads-subthread-side-panel.png`.
   - Code: `agent_view/conversation.rs:24-25`.
   - Fix: "Subthread of" for delegated tasks, "Subagent of" only for an agent's own. **S**
   - **Fixed** (December 15, 2026). Seen: `7-subthread-divider-after.png`.
4. **The folded task message is hard to read.** The first message in a subthread shows as
   "Checkout page wit…  running ⌄": the parent's title is cut, and the task (bold) is cut
   beside it. In the side panel both are cut ("Checkout page wit…  Find the co…").
   - Seen: the two subthread images, and `img/composer-subthreads-subagent-read-only.png`.
   - Code: `agent_view/messages.rs:89-168`.
   - Fix: the task's first line on its own line, with "from ‹parent›" muted under it. **S**
5. **The read-only bar wraps to three lines in the side panel.** It reads "Mock runs this
   subagent itself, so it takes no messages. Message its parent instead." in a boxed bar with
   a lock (the lock isn't in the spec) and "Open Parent". In a 400 px panel it's three lines
   beside a button, and the parent is already open on the left.
   - Seen: `img/composer-subthreads-subagent-read-only.png`.
   - Code: `agent_view/subthreads.rs:483-526`.
   - Fix: in the side panel, shorten it to "Runs on its own · takes no messages", and hide
     Open Parent when the parent is the main view. **S**
6. **A subthread's composer in the side panel keeps a strip** ("This Computer … master") that
   the main composer no longer has (thread-panel moved it).
   - Seen: `img/composer-subthreads-subthread-side-panel.png`.
   - Fix: drop the strip in the side panel too. **S**
7. **The "Where they open" description is wrong when Main view is chosen.** It always says
   "Ctrl-click or middle-click opens it in the main view instead". Code only:
   `settings_page/subthread_open.rs:17-18`.
   - Fix: name the other place, according to the setting. **S**
8. **The side panel bypasses "Where they open".** A subagent card's full-screen strip and the
   subagent permission header open the subthread through `AgentViewEvent::OpenThread`, while
   the Open buttons follow the setting.
   - Code only: `agent_view/subagents.rs:359-361`, `agent_view/subthreads.rs:435-437`.
   - Fix: route both through the setting. **S**
9. **The text-size pill and the Text size stepper work** (topic 17 A, seen in
   `img/composer-subthreads-text-size-pill.png`). But several places use hard-coded px and
   don't grow with the text: the theme cards' names (`settings_page/appearance.rs:156`), Stats'
   chart and tiles (`stats_view/chart.rs:16`, `stats_view/figures.rs:96`), and the Permissions
   icon (`settings_page/permissions.rs:195`). Code only.
   - Fix: `rems_from_px` for those. **M**
10. **No Usage strip of tiles** (topic 13 C, with the comment "and big cards are total
    percentage"). usage-stats-2 topic 2 A later put the pooled % in each agent card's header
    instead. `usage_view.rs:2` still describes the strip, and `pool::most_left` is only used
    in tests (`usage_view/pool.rs:85`).
    - Fix: update the module comment, and delete the dead helper. **S**

## agent-input (permissions, questions, plans, forms, pages)

What's right:
- Answer lines read "You allowed npm test commands from now on", "Asked: Approach" and "You
  answered: Design round first" (`img/agent-input-answer-lines.png`).
- "Recommended" is a tag, and Other is a folded "+ Other…".
- Several questions step "1 of 2" → "2 of 2" with Back.
- Required fields carry a red *, and Submit stays dim until they're filled.
- The plan renders as markdown.
- Page cards show the host large, with the address folded.
- The waiting pill reads "Mock is waiting for you ↓".
- Permission keys show on their buttons.

1. **The "Asking for your input" row still shows over the question card** (topic 5 B: "The
   'Asking for your input' row goes, so the card is the one title"). Seen with `question` and
   `questions`, both shaped as Claude Agent's AskUserQuestion.
   - Seen: `img/agent-input-question.png`, `img/agent-input-questions-1-of-2.png`.
   - Code: `agent_view/tool_call.rs:37-39`. It hides the row only when `asks_questions_for` the
     same tool call id (`agent_view/permissions.rs:273-277`), and these cards aren't linked to
     the row's id.
   - Fix: hide the row for any open elicitation card in the same turn, or link the card to the
     row. **S**
2. **The request cards don't look like one family.**
   - The elicitation card uses `panel_background`, `border`, an 8 px radius, and 14/10 px
     padding (`elicitation_card.rs:530-539`).
   - The permission choices are plain lines under the tool row
     (`agent_view/permissions.rs:311-314`).
   - The subthread permission card has a ⚠ header ("Mock in "Edit the env file" wants to:
     Edit .env", `agent_view/subthreads.rs:419-436`), while an agent's own subagent gets
     "{description} · {tool}" (`agent_view/permissions.rs:322-339`).
   - Text sizes inside run 13, 12, 11 and 10 px.
   - Seen: `img/agent-input-permission.png`, `img/subthreads-3-waiting-on.png` (the
     subthread's card at the bottom), `img/agent-input-form.png`.
   - Fix: one card style (background, border, radius, padding) for every request. Header in
     topic 11's words for both kinds: "‹who› wants to ‹step›". Body 13 px, secondary 12 px.
     **M**
3. **"1 of 2" sits alone on its own row** under the title on the first question, and "⏎ to
   submit" shows only on the last step.
   - Seen: `img/agent-input-questions-1-of-2.png` vs `…-2-of-2.png`.
   - Code: `elicitation_card/fields.rs:91-127`.
   - Fix: put "1 of 2" (and Back) in the title row, and keep the key hint on every step. **S**
4. **The page card's foot is in another order** (topic 8 A: "Open, Copy link and Decline").
   It's Decline at the left, then an unlabeled copy icon, then "Open linear.app ↗". The tool
   row above shows the raw id "mcp__linear__list_issues". Decline's text is 12 px further in
   than the card's text.
   - Seen: `img/agent-input-page.png`.
   - Code: `elicitation_card.rs:465-480`.
   - Fix: Open, then "Copy Link" as a labelled button, then Decline. Name the tool row "List
     issues · linear" as tool rows do elsewhere. **S**
5. **The plan card adds a "Plan" header row**, 26 px with 12 px text, that the spec doesn't
   have.
   - Seen: `img/agent-input-plan.png`.
   - Code: `agent_view/tool_call_details.rs:277-284`.
   - Fix: drop the header; the "Approve Plan" row already names it. **S**
6. **⌘⌥Z can't answer a request whose only No is "reject always".** Code only:
   `agent_view/permissions.rs:248`, `:352`.
   - Fix: fall back to the first reject of any kind. **S**
7. **The waiting pill adds a ⚠ icon and has no hover or shadow**, unlike the "Scroll to end"
   pill it replaces.
   - Seen: `img/agent-input-waiting-pill.png`.
   - Code: `agent_view/conversation.rs:359-418` vs `:456-467`.
   - Fix: the same pill style as Scroll to end; a ↓ only. **S**

## agent-switching

1. **Fork shows under every reply, not on hover** (topic 5 A: "Earlier replies show it on
   hover; the last reply always shows it"). Every footer always shows Copy, Fork, Reply,
   Subchat and Read Aloud. Ten replies make ten rows of icons.
   - Seen: `img/agent-input-answer-lines.png`.
   - Code: `agent_view/reply_footer.rs:104-117`. The doc comment at `:63-64` still says
     on-hover.
   - Fix: `visible_on_hover` for every reply but the last. **S**
2. **The "Merged back from" divider is plain text**, while the fork dividers are pills (topic
   6 A and topic 8 A).
   - Code only: `agent_view/forks.rs:175-233`.
   - Fix: the same pill divider. **S**
3. **The mode-change divider ("Plan → Default") has its own spacing and size**, 10 px gaps and
   12 px text, against the handoff divider's `gap_3` and `LabelSize::Small`. Code:
   `agent_view/messages.rs:654-677` vs `agent_view/handoffs.rs:131-153`. It's visible in
   `img/agent-input-page.png`.
   - Fix: one divider component. **S**
4. **"Resend with Context" is 10 px** (`LabelSize::XSmall`) under a failed message. Code only:
   `agent_view/notices.rs:168-208`.
   - Fix: 12 px, as the rest of the footer. **S**

## subthreads, subthreads-3, subthreads-machines (the parent and the open subthread)

1. **Decided designs were replaced by an undecided t3code layout.** In `9851e5ad` (December 8,
   "Adopt t3code thread layout … full-screen subthreads") and `edb73629`, the app replaced:
   - The open subthread's title bar (subthreads-3 topic 4 D: ↳, title and state, "Opus 5.5 ·
     Working 3m 40s", Stop and –). It's now a breadcrumb, "proj / parent / title [Subthread]",
     with no model, time, Stop or Minimize.
   - The sidebar's nested subthread rows (subthreads-machines topics 1–2, and subthreads-3
     topic 2's comment "just show the completed ones at bottom"). They're gone; the parent's
     card shows "🤖 2", which isn't clickable.

   No design round records that change.
   - Seen: `img/composer-subthreads-subthread-full-screen.png`, `img/pins-pinned-card.png`.
   - Code: `agent_view/subthreads.rs:544-642`, `sidebar/parts.rs:217-219`,
     `sidebar/thread_card.rs:561-605`.
   - Fix: ask the user which stands. If the rounds do, put the title bar back on the
     breadcrumb row and bring back the sidebar rows, with finished ones at the bottom. **L**
     (decision first)
   - **Decided and fixed in part** (December 15, 2026): the user keeps t3code's layout, and the parent
     card's count now opens a small menu of its subthreads, each opening the one picked.
     Seen: `8-subthread-badge-menu-after.png`, `8-subthread-opened-after.png`. The open
     subthread's header is as it was.
2. **"Waiting on 2 subthreads" has no time or count of running** (subthreads-3 topic 1 B:
   "Working for 4m 12s · 3 subthreads running"; subthreads-machines topic 8 A: a spinner). It
   shows a Brain icon with a shimmering label, and the time it already computes is never shown.
   - Seen: `img/subthreads-3-waiting-on.png`.
   - Code: `agent_view/work_groups.rs:374-379`, `:393-397`; `since` at
     `agent_view/delegation.rs:755-784`.
   - Fix: "Working for 4m 12s · 2 subthreads running", with the turn's spinner. **S**
3. **Lineage is in three text sizes.** "Lineage · 2 running" and "Running" are 10 px, the rows
   13 px with an 11 px "Subagent" tag, and steps 10 px. Finished subthreads fold under
   "Previous agents" (subthreads, not agents).
   - Seen: `img/agent-subagents-running.png`, `img/subthreads-3-waiting-on.png`.
   - Code: `thread_inspector/lineage_tree.rs:222-304`, `:353`.
   - Fix: 11 px headings, 12 px secondary; "Finished" in place of "Previous agents". **S**
4. **Show more and row heights differ between surfaces.** The batch card and the results row
   use a + icon for "Show N more", and Lineage uses a chevron. Rows are `h(px(28.))` in one
   place and `min_h(px(24.))` in another. Code only: `agent_view/delegation.rs:107`, `:115`,
   `:466`, `:474`; `thread_inspector/lineage.rs:202-203`.
   - Fix: one Show more row, one row height. **S**
5. **The state-order cap rule isn't built.** subthreads-3 topic 3 A orders "waiting for you,
   then running, then ended, then queued"; planned-ui topic 4 later chose start order for the
   batch card. Lineage puts waiting-for-you rows nowhere first. Code only:
   `thread_inspector/lineage_tree.rs:222-235`.
   - Fix: decide with the user whether waiting rows lead in Lineage. **S**
6. **The "Subagents running" tooltip** on the parent's card says "N subagents running" for
   agentZ's subthreads. Code only: `sidebar/parts.rs:207-212`.
   - Fix: "N subthreads running". **S**

## agent-subagents

1. **There's no type tag on a subagent's row** (topic 1 C: "the type as a small tag"). The
   done rows show bot, description, Open ↗, time and ✓; `SubagentCall` has no type.
   - Seen: `img/agent-subagents-done.png`.
   - Code: `tool_calls.rs:135-140`, `agent_view/subagents.rs:70`.
   - Fix: read the type from the agent's tool input (Claude's `subagent_type`) and draw it as a
     10–11 px tag. **M**
2. **The running card and the done row look like two different things.** Running, it's a
   bordered card with a spinner glyph (⋮), a red ■, the step and a ⤢ strip
   (`img/agent-subagents-running.png`). Done, it's a borderless row with a bot icon. The
   description is 13 px muted in the row but bright in the card.
   - Code: `agent_view/subagents.rs:62-86`, `:100-221`. The `when(is_running)` spinner at
     `:175-182` is dead code.
   - Fix: keep the bot icon and the description's color in both, and swap only the trailing
     spinner/Stop for the time and ✓. **S**

## snooze

What's right: the clock on hover; the presets with their times and Custom…; "Snoozed 1
thread, Undo"; the callout's wording and Wake Now; the Snoozed shelf; Snooze Until Reset (in
code).

1. **The callout runs edge to edge** across the main area (299–1151 px), while the composer
   under it is 736 px and centered.
   - Seen: `img/snooze-shelf-and-callout.png`.
   - Code: `agent_view/notices.rs:66-72` (`px_2` with no `max_w`).
   - Fix: `max_w(MAX_CONTENT_WIDTH)` and centered, the same width as the composer card. **S**
2. **The snooze menu opens over the card, not under the clock**, and the "Snooze Thread"
   tooltip stays on screen next to the open menu (topic 1 A: "opens the snooze menu under
   it").
   - Seen: `img/snooze-menu.png`.
   - Code: `sidebar/snoozing.rs:113-118` (anchored at the click point).
   - Fix: anchor it to the clock button's bounds, top-left under it, and dismiss the tooltip on
     open. **S**
   - **Fixed in part** (December 15, 2026): the clock has no tooltip while its menu is open. The menu
     still opens where it was clicked. Seen: `9-snooze-menu-after.png`.
3. **The Snoozed shelf header isn't in the accent color** (topic 4 A: "'Snoozed (2)' folded,
   in the accent color"). It's muted, with the count at the right like the other shelves.
   `docs/architecture.md:909` says accent.
   - Seen: `img/snooze-shelf-and-callout.png`.
   - Code: `sidebar/thread_list_rows.rs:647-657` (`HeaderTone::Muted`).
   - Fix: `HeaderTone::Accent` for Snoozed. **S**
4. **"60m" where t3code says "1h"** for the time left, and the row's hover offers only an
   alarm-off icon where the spec has the words "Wake Now".
   - Code: `sidebar/shelves.rs:204-237`.
   - Fix: hours from 60 minutes; a "Wake Now" text button on hover. **S**
5. **The thread's conversation blanked for a moment after snoozing.** Seen once: the reply
   was gone in the first frame after the toast (`img/snooze-shelf-and-callout.png`) and back a
   second later. I couldn't reproduce it, so it's unconfirmed.
   - Fix: check that snoozing doesn't reset the conversation list's state. **S**
6. **The title menu has no Snooze** (topic 1 B puts it in "the thread menu"). The card's menu
   has it after Archive. Code only: `agent_view/header.rs:297-345`.
   - Fix: add "Snooze ▸" or "Wake Now" after Archive in the title menu too. **S**

## pins

What's right: the muted pin before the state; Pin first in the card's menu; while dragging,
the "Pin" badge in the accent, the "Active" label with a rule, and the Archived header showing
with nothing archived (`img/pins-drag.png`).

1. **The "Pinned" label wasn't visible while dragging.** The held card covers the top of the
   list where it opens, and with nothing pinned there's no empty slot to drop into (topic 4 A:
   "'Pinned' and an empty slot open at the top"). Partly seen in `img/pins-drag.png`; the
   empty slot is code only.
   - Code: `sidebar/drag.rs:375-378`, `:634-655`.
   - Fix: open the empty slot when nothing is pinned, and keep the held card offset under the
     cursor so the label shows. **S**
2. **The title menu has a separator before Archive and the card's menu doesn't**, so the two
   menus read differently. Code only: `agent_view/header.rs:324` vs
   `sidebar/thread_menu.rs:337-362`.
   - Fix: the same groups in both. **S**

---

## Top 15 fixes across these rounds

Most visible first:

1. **The context ring reads as a spinner** beside Send in every thread. Give it a visible track
   and hide it at low fill (`agent_view/usage.rs:43`). S **Fixed.**
2. **The model picker's right column clips Speed and Fast** once Sidekick shows. Tighten it and
   add a scrollbar or fade (`model_picker/render/controls.rs:142-166`). M **Fixed** (a scrollbar).
3. **The current fusion model's name truncates** in its own row with room to spare
   (`model_picker/render.rs:562-603`). S **Fixed.**
4. **An agent whose models aren't known can't be picked** from the picker: start its session
   when its tab opens (`model_picker/render.rs:788-800`). M **Fixed.**
5. **One column width** for the conversation, the activity bar, the composer and the snooze
   callout (696, 712, 736 and full width today). M **Left as is** (not a one-constant fix).
6. **Editing a queued message should keep its place**, with "Update queued message"
   (`agent_view/activity_bar.rs:479-497`). M **Fixed.**
7. **The queue rows as picked:** ↑, pencil and × on hover, no Send Now, "2 queued messages"
   (`agent_view/activity_bar.rs:164-349`). M
8. **Picker search:** match agent names by prefix only, rank name matches first, and give
   names room (`model_picker/data.rs:578-612`). S **Fixed** (matching and ranking; the rows are as they were).
9. **"Subthread of" for agentZ's own subthreads**, not "Subagent of"
   (`agent_view/conversation.rs:24-25`). S **Fixed.**
10. **Remove the "Asking for your input" row** over question cards
    (`agent_view/tool_call.rs:37-39`). S
11. **One style for request cards**, with one header wording for subagents' and subthreads'
    requests (`elicitation_card.rs`, `agent_view/permissions.rs`, `agent_view/subthreads.rs`).
    M
12. **Settle the open subthread's header and the sidebar's subthread rows** with the user. The
    rounds' picks were replaced by an undecided t3code layout (`agent_view/subthreads.rs:544-642`,
    `sidebar/parts.rs:217-219`). L **Decided:** t3code's layout stays, and the card's count opens a menu of its subthreads (**fixed**).
13. **"Working for 4m 12s · 2 subthreads running"** in place of "Waiting on 2 subthreads"
    (`agent_view/work_groups.rs:374-379`). S
14. **Fork and the other reply icons on hover** for every reply but the last
    (`agent_view/reply_footer.rs:104-117`). S
15. **The snooze menu under its clock, without the lingering tooltip, and the Snoozed header
    in the accent color** (`sidebar/snoozing.rs:113-118`, `sidebar/thread_list_rows.rs:647-657`).
    S **The tooltip is fixed**; the rest is open.
