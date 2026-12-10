# Composer, subthreads and sheets: design decisions

Picked on the design board (`design/composer-subthreads/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The composer, in t3code’s style: Not decided yet

*Composer*

**Today:** The composer is a card: the text, then + and the agent’s picker (Claude Agent ⌄) at the left, and model · effort ⌄, mode ⌄ and Send at the right (`agent_view/composer.rs`). While the agent works Send turns into Stop, and a message typed then joins the queue: it waits for the turn to end. The agent picker is greyed out until then (`agent_switch`), and a subthread shows its agent’s name without a picker.

## 2. Sending while the agent works: Steer, ⌘-click to queue: Not decided yet

*Composer*

**Today:** The composer is a card: the text, then + and the agent’s picker (Claude Agent ⌄) at the left, and model · effort ⌄, mode ⌄ and Send at the right (`agent_view/composer.rs`). While the agent works Send turns into Stop, and a message typed then joins the queue: it waits for the turn to end. The agent picker is greyed out until then (`agent_switch`), and a subthread shows its agent’s name without a picker. A queued message can be steered from the queue afterwards (Steer beside Send Now).

## 3. Queued messages: Not decided yet

*Composer*

**Today:** Queued messages sit over the composer in a list that starts open (“2 queued”), each with Edit, Steer, Send Now (moves it first and stops the turn) and ×, and Clear All (`activity_bar.rs`). Edit takes the message off the queue and puts it in the composer; sending it queues it again, last.

## 4. Changing the agent while it works: Not decided yet

*Composer*

**Today:** The agent picker is greyed out while the agent works; between turns, picking another agent or account carries the thread on with it, and its next message brings a context handoff (t3code’s divider “Context handoff · Claude Agent → Devin”). t3code doesn’t lock its picker: the pick applies to the next turn.

## 5. Changing the model or effort while it works: Not decided yet

*Composer*

**Today:** The model and effort pickers work mid-turn and agentZ sends the change at once (`set_config_option`); whether the running turn uses it is up to the agent (Claude Agent likely from its next step, Codex from the next turn: not verifiable without prompting real agents). The running turn and its reply’s footer show the thread’s current pick, so a switch Sonnet → Opus mid-turn labels the whole turn Opus.

## 6. Where a subthread opens: Not decided yet

*Subthreads*

**Today:** A subthread opens full screen, with the breadcrumb project / parent / subthread, “Subagent of · parent” at the top, the parent’s task folded to one line, and a composer (Devin’s, as any thread’s, with mode and model but no agent picker). The panel’s Lineage lists the parent. In the parent, the subthreads it started share a card (“Started 3 subthreads · 3 running”: a row each with Stop and Open ↗), and Lineage lists them flat with their times.

## 7. Subthreads of subthreads: Not decided yet

*Subthreads*

**Today:** A subthread may delegate only with `canDelegate`; Lineage lists a thread’s own subthreads flat (Running, then the rest), so a subthread’s children show only once you open it.

## 8. Subthreads in the parent’s conversation: Not decided yet

*Subthreads*

**Today:** In the parent, the subthreads it started share one card, “Started 3 subthreads · 3 running”: a row each with a state icon, the title and model, the time, Stop and Open ↗. Nothing says which agent runs each one or what it is doing; you open it to see. Lineage in the panel lists them flat with their times.

## 9. Messaging a subthread: Not decided yet

*Subthreads*

**Today:** A subthread agentZ delegated has a composer (its mode and model, no agent picker); your message goes to it without telling its parent. An agent’s own subagents, a queued task and one on another machine have none.

## 10. An agent’s own subagents: Not decided yet

*Subthreads*

**Today:** Claude’s own subagents (its Agent tool) open like subthreads, marked Subthread, with no composer and nothing saying why: the space just ends (thread “Room 7 NVIDIA 384.76 reinstall”). ACP can’t message them; t3code shows them read-only too.

## 11. Agents’ icons and colors: Not decided yet

*Agent icons*

**Today:** Each agent shows the icon the ACP Registry ships, drawn in the text color (Claude’s ✻, Antigravity’s Λ), except Devin’s green tile (`agent_icons.rs`). t3code bundles its own logos: Claude’s in #d97757, Antigravity’s in #5b87bf, OpenAI’s and Devin’s in the text color (`Icons.tsx`, `ProviderInstanceIcon.tsx`).

## 12. How big they open: Not decided yet

*Settings, Usage and Stats*

**Today:** Settings, Usage and Stats open as sheets of a fixed 980 × 620 over the dimmed app (`shell/sheets.rs`), whatever the window’s size: on a 1440 × 900 window a third of it is unused, and Usage’s cards scroll.

## 13. Usage, redesigned: Not decided yet

*Settings, Usage and Stats*

**Today:** A card per account in two columns, grouped by agent: avatar, email, plan and machine, “read just now”, then a row per limit window (Session, Weekly, Weekly · Fable) with % left, a bar with the even-pace tick, when it resets and a red “runs out in …”; usage credits under it. Three Devin accounts fill a screen; the sheet scrolls.

## 14. Stats, redesigned: Not decided yet

*Settings, Usage and Stats*

**Today:** A big total ($493.56) with an “External” tag and the agents under it at the left, the daily cost chart at the right, then Totals (six figures and an External line), Cost by type and the Breakdown table (t3code’s layout, `stats_view`). On 90 days the chart is mostly empty, External figures repeat everything in a second line, and the totals run together.

## 15. Screen Recording and Accessibility: Not decided yet

*Permissions*

**Today:** agentZ never asks for macOS permissions; an agent’s `screencapture` fails with “could not create image from rect” until the user adds the app by hand in System Settings (as happened this morning). Since the app is now signed with a stable certificate, a grant survives updates. t3code asks in a setup dialog (`SnapShotSetupDialog`) with macOS’s icons for Screen Recording and Accessibility.

## 16. The “Agents use their own subagents” setting: Not decided yet

*Permissions*

**Today:** Decided: agents get t3code’s instructions (a subthread you ask for is always agentZ’s; background work too), and a setting, on by default, allows their own subagents for work they split off unasked (t3code’s nativeSubagents). Its place and words are this topic.

## 17. ⌘+ and ⌘− for the font size: Not decided yet

*Font size*

**Today:** The text is a fixed 14 px (code 13.5 px, `AppThemeSettings` in `main.rs`); only terminals have a font size setting. Zed binds ⌘= / ⌘+, ⌘− and ⌘0 (Ctrl on Linux) to Increase, Decrease and Reset Font Size, 1 px a press; in its agent panel they size the agent’s text, in an editor the code, elsewhere the UI.
