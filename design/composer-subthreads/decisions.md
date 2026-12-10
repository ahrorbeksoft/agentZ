# Composer, subthreads and sheets: design decisions

Picked on the design board (`design/composer-subthreads/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The composer, in t3code’s style: A. Who answers on one chip, context at the right

*Composer*

**Today:** The composer is a card: the text, then + and the agent’s picker (Claude Agent ⌄) at the left, and model · effort ⌄, mode ⌄ and Send at the right (`agent_view/composer.rs`). While the agent works Send turns into Stop, and a message typed then joins the queue: it waits for the turn to end. The agent picker is greyed out until then (`agent_switch`), and a subthread shows its agent’s name without a picker.

**A. Who answers on one chip, context at the right** (from t3code’s ComposerFooterControls and ComposerModelEffort): The footer’s left holds + then one chip for who answers: the agent’s logo, its model and effort (“✻ Opus 5.5 · High ⌄”), whose menu picks the agent, its account, model and effort; then the mode. The right holds the context ring (hover for tokens and the account’s usage) and Send.

**Comment on A:** no context, we need a mic icon there

## 2. Sending while the agent works: Steer, ⌘-click to queue: B. One button that says what it does

*Composer*

**Today:** The composer is a card: the text, then + and the agent’s picker (Claude Agent ⌄) at the left, and model · effort ⌄, mode ⌄ and Send at the right (`agent_view/composer.rs`). While the agent works Send turns into Stop, and a message typed then joins the queue: it waits for the turn to end. The agent picker is greyed out until then (`agent_switch`), and a subthread shows its agent’s name without a picker. A queued message can be steered from the queue afterwards (Steer beside Send Now).

**B. One button that says what it does** (from new): Stop stays; the send button carries its word: “Steer ↵”, and holding ⌘ turns it into “Queue ⌘↵”.

## 3. Queued messages: A. Edit in place of the composer, keeping its place

*Composer*

**Today:** Queued messages sit over the composer in a list that starts open (“2 queued”), each with Edit, Steer, Send Now (moves it first and stops the turn) and ×, and Clear All (`activity_bar.rs`). Edit takes the message off the queue and puts it in the composer; sending it queues it again, last.

**A. Edit in place of the composer, keeping its place** (from t3code’s QueuedRunsControl and useQueuedRunEdit): “2 queued messages” over the composer, each row its text and, on hover, “Send into the current turn” (↑), Edit (pencil) and ×. Edit puts it in the composer but keeps its place in the queue: the row shows it’s being edited and Send becomes “Update queued message”. Send Now goes; steering it does what Send Now did for agents that can’t steer.

## 4. Changing the agent while it works: A. Pick any time; it answers from the next message

*Composer*

**Today:** The agent picker is greyed out while the agent works; between turns, picking another agent or account carries the thread on with it, and its next message brings a context handoff (t3code’s divider “Context handoff · Claude Agent → Devin”). t3code doesn’t lock its picker: the pick applies to the next turn.

**A. Pick any time; it answers from the next message** (from t3code (no lock on the picker)): The picker works while the agent does. The running turn goes on with the agent it started on; the composer already shows the new one, and the next message (a queued one too) goes to it with the handoff. A steer still goes to the running agent.

## 5. Changing the model or effort while it works: A. The turn keeps the model it started on; a divider where it changed

*Composer*

**Today:** The model and effort pickers work mid-turn and agentZ sends the change at once (`set_config_option`); whether the running turn uses it is up to the agent (Claude Agent likely from its next step, Codex from the next turn: not verifiable without prompting real agents). The running turn and its reply’s footer show the thread’s current pick, so a switch Sonnet → Opus mid-turn labels the whole turn Opus.

**A. The turn keeps the model it started on; a divider where it changed** (from t3code’s model switch divider): A turn’s working row, footer and tooltip name the model and effort it started on. A change mid-turn draws t3code’s small divider in the running turn where you made it (“Sonnet 5.5 → Opus 5.5”), and the footer says both (“Sonnet 5.5 → Opus 5.5”).

## 6. Where a subthread opens: C. A setting, with ⌘-click for the other

*Subthreads*

**Today:** A subthread opens full screen, with the breadcrumb project / parent / subthread, “Subagent of · parent” at the top, the parent’s task folded to one line, and a composer (Devin’s, as any thread’s, with mode and model but no agent picker). The panel’s Lineage lists the parent. In the parent, the subthreads it started share a card (“Started 3 subthreads · 3 running”: a row each with Stop and Open ↗), and Lineage lists them flat with their times.

**C. A setting, with ⌘-click for the other** (from t3code’s “Subagents and side chats” setting (sideThreadOpenTarget, #52117)): Settings › Subthreads: “Where a click opens a subthread or a subchat. ⌘-click or middle-click opens it in the main view instead.” Side panel (default) or Main view. A click opens it there; ⌘-click the other.

## 7. Subthreads of subthreads: A. One tree, indented with corner lines

*Subthreads*

**Today:** A subthread may delegate only with `canDelegate`; Lineage lists a thread’s own subthreads flat (Running, then the rest), so a subthread’s children show only once you open it.

**A. One tree, indented with corner lines** (from t3code’s ThreadSubagentsPanel (SubagentRowLayout)): The panel lists the whole tree: each row the agent’s logo (a dot while it runs), the title, its time or state, and its latest line under it; children indent under their parent with a corner line, up to 3 levels. A dot marks the one that’s open. Hover shows the model and result.

## 8. Subthreads in the parent’s conversation: A. Cards with the agent and its latest line

*Subthreads*

**Today:** In the parent, the subthreads it started share one card, “Started 3 subthreads · 3 running”: a row each with a state icon, the title and model, the time, Stop and Open ↗. Nothing says which agent runs each one or what it is doing; you open it to see. Lineage in the panel lists them flat with their times.

**A. Cards with the agent and its latest line** (from t3code’s subagent cards (subagentCardDetail)): The “Started 3 subthreads” card keeps its rows, each now with the agent’s logo (a dot while it runs), the title and model, and its latest line (or its result once done) under it; the time, Stop and Open at the right. A click opens it where the setting says.

## 9. Messaging a subthread: A. The same composer as any thread

*Subthreads*

**Today:** A subthread agentZ delegated has a composer (its mode and model, no agent picker); your message goes to it without telling its parent. An agent’s own subagents, a queued task and one on another machine have none.

**A. The same composer as any thread** (from t3code’s sideThreadComposer): Topic 1’s composer, who-answers chip included: you can change its model and effort, and Steer / ⌘-click Queue work as in a thread. The placeholder says “Message the subthread…”.

## 10. An agent’s own subagents: A. Marked Subagent, with t3code’s read-only bar

*Subthreads*

**Today:** Claude’s own subagents (its Agent tool) open like subthreads, marked Subthread, with no composer and nothing saying why: the space just ends (thread “Room 7 NVIDIA 384.76 reinstall”). ACP can’t message them; t3code shows them read-only too.

**A. Marked Subagent, with t3code’s read-only bar** (from t3code’s ReadOnlyComposerBar for provider subagents): The crumb and Lineage say “Subagent” (agentZ’s own stay “Subthread”), and where the composer would be: “Claude runs this subagent itself, so it takes no messages. Message its parent instead.” with Open Parent.

## 11. Agents’ icons and colors: A. t3code’s logos in their colors

*Agent icons*

**Today:** Each agent shows the icon the ACP Registry ships, drawn in the text color (Claude’s ✻, Antigravity’s Λ), except Devin’s green tile (`agent_icons.rs`). t3code bundles its own logos: Claude’s in #d97757, Antigravity’s in #5b87bf, OpenAI’s and Devin’s in the text color (`Icons.tsx`, `ProviderInstanceIcon.tsx`).

**A. t3code’s logos in their colors** (from t3code’s Icons.tsx and ProviderInstanceIcon): agentZ bundles t3code’s logos (MIT) for the agents it knows: Claude in #d97757, Antigravity in #5b87bf, Codex and Devin in the text color; any other agent keeps its registry icon.

## 12. How big they open: B. Almost the whole window

*Settings, Usage and Stats*

**Today:** Settings, Usage and Stats open as sheets of a fixed 980 × 620 over the dimmed app (`shell/sheets.rs`), whatever the window’s size: on a 1440 × 900 window a third of it is unused, and Usage’s cards scroll.

**B. Almost the whole window** (from t3code’s Settings and Usage pages): The sheet covers the window but the title bar, 24 px in from its edges; Escape or × closes it as now.

## 13. Usage, redesigned: C. Who has room, then the details

*Settings, Usage and Stats*

**Today:** A card per account in two columns, grouped by agent: avatar, email, plan and machine, “read just now”, then a row per limit window (Session, Weekly, Weekly · Fable) with % left, a bar with the even-pace tick, when it resets and a red “runs out in …”; usage credits under it. Three Devin accounts fill a screen; the sheet scrolls.

**C. Who has room, then the details** (from new): A strip on top with one tile per agent: the account with most left, its % and when it resets (“Claude · Work · 59% weekly”). Under it, A’s groups.

**Comment on C:** and big cards are total percentage

## 14. Stats, redesigned: A. Tiles, a full-width chart, then the breakdown

*Settings, Usage and Stats*

**Today:** A big total ($493.56) with an “External” tag and the agents under it at the left, the daily cost chart at the right, then Totals (six figures and an External line), Cost by type and the Breakdown table (t3code’s layout, `stats_view`). On 90 days the chart is mostly empty, External figures repeat everything in a second line, and the totals run together.

**A. Tiles, a full-width chart, then the breakdown** (from dashboard pattern (t3code’s figures as tiles)): A row of tiles (Cost, Tokens, Sessions, Cache hit, Cache savings), the chart across the whole width with the agents as its legend, then Cost by type and the Breakdown. External work is one switch in the header (“Include work outside agentZ”), not a second line everywhere.

## 15. Screen Recording and Accessibility: A. A Permissions page in Settings

*Permissions*

**Today:** agentZ never asks for macOS permissions; an agent’s `screencapture` fails with “could not create image from rect” until the user adds the app by hand in System Settings (as happened this morning). Since the app is now signed with a stable certificate, a grant survives updates. t3code asks in a setup dialog (`SnapShotSetupDialog`) with macOS’s icons for Screen Recording and Accessibility.

**A. A Permissions page in Settings** (from t3code’s SnapShotSetupDialog rows): Settings › Permissions lists Screen Recording and Accessibility with macOS’s icons, what each lets agents do, and Granted or Open System Settings (which opens the right pane and adds agentZ to its list). It checks again when the app comes back to the front.

## 16. The “Agents use their own subagents” setting: A. A switch in Settings › Subthreads

*Permissions*

**Today:** Decided: agents get t3code’s instructions (a subthread you ask for is always agentZ’s; background work too), and a setting, on by default, allows their own subagents for work they split off unasked (t3code’s nativeSubagents). Its place and words are this topic.

**A. A switch in Settings › Subthreads** (from t3code’s orchestration settings): “Agents use their own subagents”, a switch, with the description below it.

## 17. ⌘+ and ⌘− for the font size: A. The whole app, remembered

*Font size*

**Today:** The text is a fixed 14 px (code 13.5 px, `AppThemeSettings` in `main.rs`); only terminals have a font size setting. Zed binds ⌘= / ⌘+, ⌘− and ⌘0 (Ctrl on Linux) to Increase, Decrease and Reset Font Size, 1 px a press; in its agent panel they size the agent’s text, in an editor the code, elsewhere the UI.

**A. The whole app, remembered** (from Zed’s UI font size actions): ⌘+ / ⌘− change every text in the app by 1 px (10 to 24), code and terminals in step; ⌘0 resets. A pill shows the size for a moment (“Text size 15 px”). The size is kept in the app’s settings, and Settings › Appearance gets a Text size stepper with Reset.
