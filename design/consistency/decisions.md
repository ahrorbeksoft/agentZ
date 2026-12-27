# Consistency: what the user picked

On December 27, 2026 the user asked for thread statuses that "feel and look consistent" (december-26, topic 16), liked the today/new picture of them, and wrote: "any more this kinda consistency changes are welcome, as long as you show them like this". These 12 were shown as pictures (`img/`, today at the left, new at the right; drawn from the code, not screenshots) and picked: "all the consistency changes are great, build all of them".

Where the picture and the text differ, the notes under a topic win. They build on `design/december-26/decisions.md`, whose topics 13, 14 and 16 give the marks and icons.

## 1. A question, an approval and a failure look the same in the thread as on the card

![A question, an approval and a failure look the same in the thread as on the card](img/01-status-icons-in-thread.png)

**Today.** Topic 16 gives the card a purple ? , an amber ! and a red × , each in a circle, 14 px. In the thread the same three look different.

Question: the desktop card starts with two chat bubbles, 14 px, in accent blue. A page to open has a blue globe, a secret and an MCP sign-in a blue lock, an account to sign in a blue person. The phone's question card already has the purple ? in a circle.

Approval: a subthread's request has an amber triangle, 14 px. agentZ's own Allow or Deny card, pairing a device and the phone's approval have an amber shield, 14 px. The tool row that waits for your choice ends in a gray ring, 12 px, turning, as if it were running. For agentZ's own Allow or Deny card and for pairing, the sidebar says Awaiting Input in purple, while the card is an amber approval.

The pill "Claude Agent is waiting for you" is always amber with a 12 px triangle, also for a question. The phone's strip about another thread is amber too, with a 6 px dot.

Failure: the failed turn's box, the error over the composer and failed logins have a × in an eight-sided sign with a faint fill, 14 px (16 px in the login). "Not sent", "… failed" in the title bar's Update button and an error inside a card have a red triangle, 12 px. "Couldn't list Claude Agent's threads" in Settings has a red dot, 7 px. A dictation language whose download failed has an amber triangle on its Retry.

**New.** The status's own icon, in its color. What waits for an answer (question, form, page, secret, sign-in) starts with the purple ? in a circle, 14 px, as the phone's question card does today. What waits for a yes (a subthread's permission, agentZ's own Allow or Deny, pairing, the phone's approval) starts with the amber ! in a circle, 14 px. The tool row that waits ends in that amber !, still. The pill and the phone's strip take the icon and color of what waits. Allow or Deny and pairing count as Pending Approval, so the sidebar and the card agree.

What failed always has the red × in a round circle: 14 px, 12 px beside small text like "Not sent", 16 px in the login. The triangle is only a warning, and only amber. The small red ✕ at the end of a tool row stays as picked.

**Notes**

- A tool call held on an MCP sign-in starts with a plug today; it gets the purple ? like the other cards.
- Only agentZ's own Allow or Deny and pairing cards move to Pending Approval. Its account and MCP sign-in cards wait for an answer and stay Awaiting Input (`is_awaiting_input` in `agentz_protocol/src/thread.rs` counts every open setup card today).

**Changes an earlier pick:** agent-control-everything 4 B (the shield), secrets 1 A (the lock in the header), agent-input 2 ("keep it as is") and tool-calls-2 11 A ("Today's spinner"), the last two only for the row that waits. december-26 topic 16 is newer and says one icon for each status; it was never carried over to the cards.

**Where:** `crates/app/src/elicitation_card.rs:586`, `crates/app/src/elicitation_card/phone.rs:64`, `crates/app/src/secret_card.rs:565`, `crates/app/src/setup_card.rs:285`, `crates/app/src/setup_card/kinds.rs:17`, `crates/app/src/setup_card/kinds.rs:50`, `crates/app/src/agent_view/mcp_sign_in.rs:70`, `crates/app/src/agent_view/subthread_requests.rs:368`, `crates/app/src/agent_view/tool_call.rs:408`, `crates/app/src/agent_view/conversation.rs:434`, `crates/app/src/agent_view/phone_docks.rs:206`, `crates/app/src/shell/mobile_thread_header.rs:206`, `crates/agentz_protocol/src/thread.rs:599`, `crates/app/src/agent_view/failed_turns.rs:249`, `crates/app/src/agent_view/notices.rs:188`, `crates/app/src/agent_view/notices.rs:676`, `crates/app/src/agent_view/delivery.rs:46`, `crates/app/src/agent_login/steps.rs:78`, `crates/app/src/updates/button.rs:309`, `crates/app/src/settings_page/agent_threads.rs:151`, `crates/app/src/settings_page/dictation/languages.rs:152`, `assets/icons/x_circle.svg`

## 2. One name for each status

![One name for each status](img/02-status-words.png)

**Today.** Needs your approval: "Pending Approval" on the sidebar's card (amber), "needs approval" in the phone's list, "Waiting for tool confirmation" in the notification, "Waiting" with a blue dot on the parent's and chats' rows in the agent panel, "Needs you" for a subthread, "waiting for approval" where an agent lists threads.

Has a question: "Awaiting Input" (purple), "needs input", "Waiting for your input", "Waiting" with the same blue dot, and "Needs you" in amber, not purple.

At work: "Working" on the card and for subthreads, "Running" on the panel's rows and headings ("Running", "Chats · 2 running") and over the phone's list ("RUNNING · 3").

Finished: "Completed" on the card, "Done" on the panel's rows and in subthreads' counts ("1 done"), "Finished" in the notification.

Waiting means two opposite things: on a card the thread goes on by itself, in the panel it waits for you. A thread whose card says Waiting reads "Running" in the panel.

**New.** The card's words and colors everywhere: Working (blue), Awaiting Input (purple), Pending Approval (amber), Completed (green), Waiting (gray, only when it goes on by itself), and a failure in its own words (red). A subthread says which of the two it needs.

The notification reads "storefront · Pending Approval". The panel's parent and chat rows get topic 13's small corner marks in place of the dot, and at rest their time ("3h") as the card has, in place of "Idle". Headings say "Working", "Chats · 2 working", "WORKING · 3". Counts say "1 needs you · 2 working · 1 completed": "needs you" stays only for a group or a count of both kinds. A tool row says "Stopped a subthread", as the subthread itself does.

**Notes**

- In the phone's list, Working and Completed get their word with its icon too, in place of the bare ring and the time.
- A chat that is Waiting (it goes on by itself) has a gray dot at its corner: topic 13 of december-26 names no mark for it.
- Three more places say it their own way and follow: the sidebar's details card ("2 subthreads, 2 running", `sidebar/parts.rs`), a shell's row in the sidebar ("Running", `sidebar/shelves.rs`: a shell runs, so that word stays) and Settings › Storage ("Working" in amber, `settings_page/storage/groups.rs`: it's blue).

**Changes an earlier pick:** mobile-view 4 C and planned-ui 3 A (both name a section "Running"), small-and-wide 11 A (the subthreads' words). The phone's strip "Devin on devbox1 needs approval" stays, as picked in mobile-view 11 A.

**Where:** `crates/app/src/project_store/status.rs:10`, `crates/app/src/shell/attention.rs:67`, `crates/app/src/sidebar/phone_home.rs:286`, `crates/app/src/sidebar/phone_home.rs:476`, `crates/app/src/thread_inspector/lineage.rs:273`, `crates/app/src/thread_inspector/lineage.rs:406`, `crates/app/src/thread_inspector/lineage.rs:591`, `crates/app/src/thread_inspector/lineage.rs:613`, `crates/app/src/thread_inspector/lineage_tree.rs:199`, `crates/app/src/subthread_state.rs:77`, `crates/app/src/subthread_state.rs:293`, `crates/app/src/tool_calls/row_parts.rs:188`, `crates/app/src/tool_calls/sentence.rs:325`

## 3. The dashed circle means Working, never "not started"

![The dashed circle means Working, never "not started"](img/03-step-icons.png)

**Today.** The plan over the composer (14 px icons): a step not started is a gray dashed circle, the same drawing as the one picked for Working. The step it's on is that dashed circle with a dot in it, blue, turning. Done is a green check in a circle.

The steps while a worktree or pasture is made (12 px icons): not started is a small filled dot in the faintest gray, the step it's on a gray open ring, turning, done a bare green check, failed a red × in an eight-sided sign.

The line for work left running has the filled terminal when it's all commands, else the gray ring standing still, 14 px. The rows Details opens right under it have the same ring at 12 px, turning.

**New.** One set for all three, 14 px, none turning. Not started: a plain gray circle outline (one new icon, from the same set as topic 16's). Working on it: the blue dashed circle. Done: the green check in a circle. Failed: the red × in a circle.

The line for work left running and its rows have the icon of what they say: the blue dashed circle for "Running", the gray clock for "Waiting", as on the thread's card.

**Notes**

- Subagents aren't among the work left running, so its rows are commands and background tasks.

**Where:** `crates/app/src/agent_view/activity_bar.rs:648`, `crates/app/src/agent_view/activity_bar.rs:654`, `crates/app/src/agent_view/workspace_setup.rs:41`, `crates/app/src/agent_view/background_tasks_section.rs:132`, `crates/app/src/agent_view/background_tasks_section.rs:242`, `crates/app/src/background_tasks.rs:90`, `assets/icons/todo_pending.svg`, `assets/icons/todo_progress.svg`

## 4. Every notice over the composer is part of it, as the error is

![Every notice over the composer is part of it, as the error is](img/04-composer-notices.png)

**Today.** An error is the top section of the composer's card: inside its outline and 16 px corners, icon, title, gray 22 px buttons on the title's line, ×.

The others are square bars with a line on top. The usage limit, "needs a login to answer" and "Snoozed until …" run the whole thread's width, 8 px from its edges, past the composer (at most 736 px wide). "This model takes no images." touches both edges. "Conversation not loaded" and an agent's own notices are as wide as the composer. "needs a login" and "Conversation not loaded" have no icon.

Their buttons differ too: 28 px with the first one blue for a login, 22 px gray for Wake Now, up to three outlined 22 px ones under the text for the limit. The limit's × is bright, the others' gray.

What takes the composer's place has two looks. An agent's own subagent has a card where the composer was, with 12 px corners and an outline. An archived thread and an offline machine have a bar from edge to edge with nothing under it, and offline shows a triangle though the code asks for the unplugged icon.

**New.** As you picked for errors. Every notice is a section on top of the composer's card, inside its outline and corners, 8 px padding, a line under it; several stack. Always a 14 px icon first: red ×, amber triangle or gray ⓘ. Buttons are gray, 22 px, 12 px text, on the title's line before a gray 14 px ×, and go under the title only when they don't fit.

What takes the composer's place is always the subagent's card: exactly where the composer was, 12 px corners, outline, the panel's color, 12 px under it. Archived has the gray ⓘ and Unarchive at the right. Offline has the amber unplugged icon.

**Notes**

- A machine that's offline has the crossed-out cloud, in amber (`IconName::Disconnected`).
- The notices keep the faint tint each has today, as sections of the card.

**Changes an earlier pick:** Carries thread-callouts 1 C and 2 A (made for errors) and composer-subthreads 10 A (made for a subagent) to the rest. Changes the look of session-notices 1 A, snooze 7 B and agent-input 9 A.

**Where:** `crates/app/src/agent_view/notices.rs:57`, `crates/app/src/agent_view/notices.rs:89`, `crates/app/src/agent_view/notices.rs:118`, `crates/app/src/agent_view/notices.rs:264`, `crates/app/src/agent_view/notices.rs:295`, `crates/app/src/agent_view/notices.rs:326`, `crates/app/src/agent_view/notices.rs:579`, `crates/app/src/agent_view/notices.rs:661`, `crates/app/src/agent_view/limit_notice.rs:281`, `crates/app/src/agent_view/limit_notice.rs:324`, `crates/app/src/agent_view/layout.rs:238`, `crates/app/src/agent_view/subthreads.rs:317`, `crates/app/src/agent_view/composer.rs:158`, `crates/ui/src/components/callout.rs:122`

## 5. Arrows that fold things point the same way

![Arrows that fold things point the same way](img/05-fold-arrows.png)

**Today.** "Worked for 7m 0s": › closed, ⌄ open, after the words. A command or edit right under it: ⌄ closed, ⌃ open, after the words, only under the pointer. "Ran 3 commands", a folded run: opens on a click but has no arrow.

Context Compacted: ⌄ closed, ⌃ open. "Edited · 2 messages replaced", the same kind of line across the thread: › closed, ⌄ open. A message another thread sent: ⌄ closed, ⌃ open. Show Address: ⌄ closed, ⌃ open. "Request", Plan and Queued Messages: › closed, ⌄ open.

So ⌄ means open on one line and closed on the line under it.

**New.** › closed, ⌄ open, 12 px, gray, wherever something opens in place, as "Worked for", the sidebar's Snoozed and Archived and the agent panel's Previous agents have it. ⌃ is gone from these. Each arrow stays where it is on its line, and a folded run gets one like a command's: after its words, under the pointer. ⌄ that doesn't change stays the sign of a menu.

**Notes**

- Show Address on an MCP server's sign-in card has no arrow today, and gets one.
- Plan and Queued Messages point the right way already; their arrows go from 14 to 12 px.

**Changes an earlier pick:** thread-timeline 3 A only in that a folded run gets an arrow, which t3code's row doesn't have

**Where:** `crates/app/src/agent_view/work_groups.rs:137`, `crates/app/src/agent_view/work_groups.rs:213`, `crates/app/src/agent_view/tool_call.rs:434`, `crates/app/src/agent_view/messages.rs:146`, `crates/app/src/agent_view/messages.rs:421`, `crates/app/src/agent_view/message_edits.rs:446`, `crates/app/src/agent_view/tool_call_body.rs:184`, `crates/app/src/agent_view/activity_bar.rs:115`, `crates/app/src/agent_view/activity_bar.rs:183`, `crates/app/src/elicitation_card.rs:389`, `crates/app/src/setup_card/kinds.rs:195`, `crates/app/src/settings_page/machine_routes/list.rs:123`, `crates/app/src/project_switcher/machine_filter.rs:43`

## 6. One icon for each thing, and one thing for each icon

![One icon for each thing, and one thing for each icon](img/06-one-icon-per-thing.png)

**Today.** Chat: two round bubbles in the sidebar, the project picker and under a reply; two square bubbles on the tab that opens, in the agent panel's Chats and on "Context from".

Thread: one bubble in the @ and + menus; the chat's two round bubbles in Settings › Threads; the two square ones on a message another thread sent.

Subthread: a robot on the card; two people in the details beside that card and in Settings › Subthreads; a tree list for Lineage in the panel's menu; the brain, which means thinking, on "Waiting on 2 subthreads".

Changes: a page with ± in the agent panel, a bare ± on its tab and in the header. A local server: radio waves, while everything else on the web has the globe. A terminal: a solid block in the panel and on tabs, an outlined one on commands in the thread.

A pasture: the two sheets that mean Copy everywhere else. Snooze: a plain clock on the button and in the menus, an alarm clock once snoozed; topic 16 now gives the plain clock to Waiting. "Show 12 more": a + in the sidebar, the thread and an agent's Threads tab, ⌄ in the agent panel, no icon and blue words in Storage.

**New.** Chat: the two round bubbles. Thread: the one bubble. Subthread: the robot. Changes: the bare ±. A local server: the globe. A terminal: the outlined one. Snooze: the alarm clock, crossed out for Wake Now, so the plain clock is only Waiting. Show 12 more: ⌄ and gray words, so + only adds. A pasture gets one new drawing, two folders one behind the other, so the two sheets only copy. Sizes stay as they are in each place.

**Notes**

- Settings › Storage marks threads with the chat's bubbles too: they get the one bubble.
- The radio waves are also a machine's network exit and a paired browser in Settings: those stay, a local server gets the globe.
- The plain clock is also Settings › Activity's icon and is used in the agent panel's usage block: neither is a status, and both stay.
- The pasture's drawing is lucide's `folders`.

**Changes an earlier pick:** snooze 1 A ("A clock on the card"), which december-26 topic 16 now contradicts by giving the clock to Waiting

**Where:** `crates/app/src/shell/tabbed_panel/render.rs:390`, `crates/app/src/shell/tabbed_panel/render.rs:397`, `crates/app/src/shell/tabbed_panel/render.rs:434`, `crates/app/src/thread_inspector/lineage.rs:270`, `crates/app/src/agent_view/conversation.rs:54`, `crates/app/src/agent_view/messages.rs:130`, `crates/app/src/settings_page/nav.rs:32`, `crates/app/src/sidebar/details.rs:271`, `crates/app/src/agent_view/work_groups.rs:398`, `crates/app/src/agent_view/work_groups.rs:475`, `crates/app/src/agent_view/thread_panel/blocks.rs:110`, `crates/app/src/agent_view/thread_panel/blocks.rs:121`, `crates/app/src/agent_view/thread_panel/blocks.rs:132`, `crates/app/src/agent_view/thread_panel/blocks.rs:154`, `crates/app/src/agent_view/thread_panel/blocks.rs:165`, `crates/app/src/thread_inspector/git.rs:544`, `crates/app/src/thread_inspector/servers.rs:72`, `crates/app/src/thread_terminals.rs:85`, `crates/app/src/project_info.rs:27`, `crates/app/src/sidebar/thread_card.rs:292`, `crates/app/src/sidebar/thread_menu.rs:438`, `crates/app/src/sidebar/selection_menu.rs:243`, `crates/app/src/sidebar/phone_gestures.rs:339`, `crates/app/src/sidebar/shelves.rs:442`, `crates/app/src/agent_view/subthread_card.rs:192`, `crates/app/src/agent_view/delegation.rs:62`, `crates/app/src/settings_page/agent_threads.rs:541`, `crates/app/src/settings_page/storage/groups.rs:199`

## 7. The small icon buttons are all the same gray

![The small icon buttons are all the same gray](img/07-icon-buttons-one-gray.png)

**Today.** Some are in the full text color (#dce0e5 in One Dark), others in the muted gray (#a9afbc), often one above the other.

In the side panel, the +, Full Screen and × of the tab line are gray. Right under them, Changes has Collapse All, Revert and Refresh bright, and a file has Copy, Find, Open in and ⋯ bright. The title bar's sidebar icon and the thread header's Details, Changes and ⋯ are bright too.

The pencil under a sent message is gray, the one on a queued message bright. The × is gray on errors and agents' notices, bright on the usage limit and the plan.

In Settings the trash is gray in Machines, bright in MCP Servers, Skills and Storage.

**New.** Every button that is only an icon is the muted gray, as the side panel's tab line and Settings › Machines have it: 14 px, and 12 px where it is small today (a tab's ×, the buttons under a message). Switched on it is the accent, and one you can't use is the disabled gray. It's one default in the shared button.

**Notes**

- A thread's header has only Details; it's the accent while the panel shows.
- The shared default changes them all, those not drawn too: New Thread's +, the × of Settings and Usage, the find bars' arrows and ×, Storage's broom, the image viewer's ×.

**Where:** `crates/ui/src/components/button/icon_button.rs:40`, `crates/app/src/shell/tabbed_panel/render.rs:627`, `crates/app/src/diff_panel/header.rs:136`, `crates/app/src/diff_panel/header.rs:209`, `crates/app/src/diff_panel/header.rs:223`, `crates/app/src/file_viewer/render.rs:233`, `crates/app/src/file_viewer/render.rs:253`, `crates/app/src/file_viewer/render.rs:321`, `crates/app/src/shell/title_bar.rs:204`, `crates/app/src/agent_view/thread_panel.rs:449`, `crates/app/src/agent_view/thread_panel.rs:508`, `crates/app/src/agent_view/thread_panel.rs:613`, `crates/app/src/agent_view/messages.rs:263`, `crates/app/src/agent_view/activity_bar.rs:118`, `crates/app/src/agent_view/activity_bar.rs:352`, `crates/app/src/agent_view/activity_bar.rs:362`, `crates/app/src/agent_view/limit_notice.rs:312`, `crates/app/src/settings_page/mcp_servers.rs:400`, `crates/app/src/settings_page/mcp_servers.rs:423`, `crates/app/src/settings_page/skills.rs:200`, `crates/app/src/settings_page/storage.rs:563`, `crates/app/src/settings_page/machines_page.rs:403`

## 8. Cards that ask have the same buttons, and leave the same line

![Cards that ask have the same buttons, and leave the same line](img/08-cards-that-ask.png)

**Today.** Buttons, on cards with the same frame. A question, form, page or secret: 28 px tall, 13 px text, 6 px corners, Submit, Open and Save Securely tinted blue and semibold, Decline plain. agentZ's own cards (allow a change, sign in, pair a device): 22 px tall, 12 px text, 4 px corners, Allow and Sign In plain gray. Decline is just left of Submit, but at the far left on a page to open.

The line your answer leaves under the row, 12 px. An agent's tool: gray ✓ "You allowed it once". A question: blue ✓ "You answered: …". agentZ's own card: green ✓ "You allowed it", and one green ✓ for "You always allow it", where an agent's tool has ✓✓ "… from now on". A secret: green ✓ "Saved · kept until 15:42", or "Declined". An MCP sign-in from the agent's own card: a gray plug, "Signed in to linear", then a green ✓ at the end, and not indented like the others.

**New.** The question card's buttons on all of them: 28 px, 13 px text, the yes last at the right and tinted blue (Submit, Open, Allow, Sign In, Retry), the no plain on its left, and Always Allow gray between them. Allow, Always Allow and Deny keep their keys. A single secret keeps Save Securely beside its field.

The line is the one an agent's permission leaves: 30 px in, a 12 px gray mark first, 12 px faint text. ✓ for a yes or an answer, ✓✓ for from now on, × for a no, a dash for one that ended without you. "You allowed it from now on", "You saved it · kept until 15:42", "You declined", "Signed in to linear".

The agents' own choices listed under a tool's row stay as they are.

**Notes**

- A secret card's own buttons are already the question card's, so only the line it leaves changes.
- Its picture shows the icons and arrows as they were: 1 and 5 change those.

**Changes an earlier pick:** Carries theme-colors 3 A ("a dialog's main button Tinted(Accent)") and agent-input 10 A ("one dim line") to the cards made after them. mcp-auth 3 B and 4 B draw "Signed in to linear ✓" with the check at the end.

**Where:** `crates/app/src/setup_card/kinds.rs:225`, `crates/app/src/setup_card/kinds.rs:246`, `crates/app/src/setup_card/kinds.rs:288`, `crates/app/src/setup_card/kinds.rs:338`, `crates/app/src/elicitation_card.rs:422`, `crates/app/src/elicitation_card.rs:515`, `crates/app/src/secret_card.rs:412`, `crates/app/src/agent_view/permissions.rs:247`, `crates/app/src/secret_card/outcome.rs:45`, `crates/app/src/setup_card.rs:322`, `crates/app/src/agent_view/mcp_sign_in.rs:203`, `crates/agentz_server/src/server/tools/setup.rs:251`

## 9. One ring for loading, one arrow for refresh

![One ring for loading, one arrow for refresh](img/09-loading-ring.png)

**Today.** Loading is an open ring in the thread and the agent panel (gray, 12 px beside words, 14 to 16 px on pictures), but two arrows chasing each other in Settings, the login, MCP sign-in, Skills and the line on top of Usage (14 px, gray or blue). "Making the pasture again…" has braille dots. A thread's "Loading…" and "Starting…" by the composer fade in and out.

The same two arrows, standing still, are the button for Refresh in Changes, Fetch in the branch list, Restart Server… and Reconnect under a machine's routes. Refresh in Usage and Stats, Retry on a failed turn and Reconnect in the machine's own row have one round arrow ↻.

So Reconnect has one icon in a machine's row and another right under it, and reading usage turns a ring in the agent panel, two arrows on the Usage page and ↻ in its button.

**New.** Loading is always the open ring, gray, turning, in front of gray words that end in …: 14 px, 12 px in a row of the agent panel. The braille dots and the fading words go.

Asking again (Refresh, Retry, Reconnect, Check, Fetch, Restart) is always ↻, and it turns while its own request runs, as Usage's does. The two arrows stay only on Sync from Project, which is what they show.

Then what turns is agentZ loading, and an agent's work never turns, as in topics 13 and 14.

**Notes**

- "Waiting for you to finish in your browser" and "Usage is partial while … reads its accounts" end in … now.
- The login's line goes from centered to the left, as the others.

**Where:** `crates/app/src/controls.rs:583`, `crates/app/src/usage_view.rs:497`, `crates/app/src/agent_login/steps.rs:102`, `crates/app/src/agent_view/workspace_setup.rs:233`, `crates/app/src/agent_view/layout.rs:181`, `crates/app/src/agent_view/composer.rs:382`, `crates/app/src/diff_panel/header.rs:223`, `crates/app/src/branch_picker.rs:274`, `crates/app/src/settings_page/machines_page.rs:372`, `crates/app/src/settings_page/machines_page.rs:379`, `crates/app/src/settings_page/machine_routes/list.rs:214`, `crates/app/src/settings_page/machine_routes/list.rs:225`, `crates/app/src/sheet_header.rs:368`, `crates/app/src/agent_view/thread_panel/usage.rs:323`

## 10. Stop is the same red square everywhere

![Stop is the same red square everywhere](img/10-stop-button.png)

**Today.** A running command has two: on its row a gray button with a red ■ 12 px and "Stop", 18 px tall, under the pointer; at the foot once it's opened, ■ in the text's bright color and "Stop" with no fill, 22 px.

Once it runs in the background, its Stop is the gray word alone, also on each row under Details.

A subthread has a red ■ alone: 14 px in the thread, 12 px in the agent panel. A subagent's own bar has red ■ 14 px and "Stop", no fill. A local server in the panel has a gray ■, 14 px. Pushing has a red-tinted button, 22 px.

**New.** Where the word fits, the running command's button: gray fill, 18 px tall, red ■ 12 px, "Stop" in 12 px. That's its opened foot, background work and its rows, a subagent's bar and pushing. Where only an icon fits (a subthread's row, a server): the same red ■, 12 px. While it stops, "Stopping…", dimmed. The composer's round red Stop stays as it is, and Stop Reading Aloud stays gray, as it ends no work.

**Notes**

- A background task being stopped says "Stopping…" in its button and keeps its running time under its name.

**Where:** `crates/app/src/agent_view/tool_call_live.rs:272`, `crates/app/src/agent_view/tool_call_block.rs:285`, `crates/app/src/agent_view/background_tasks_section.rs:211`, `crates/app/src/background_tasks.rs:70`, `crates/app/src/agent_view/subthread_card.rs:435`, `crates/app/src/agent_view/subthreads.rs:368`, `crates/app/src/thread_inspector/lineage_tree.rs:520`, `crates/app/src/thread_inspector/servers.rs:83`, `crates/app/src/thread_inspector/push.rs:133`

## 11. Times are written one way

![Times are written one way](img/11-times-one-way.png)

**Today.** How long. A subthread at work for 1 hour, 12 minutes and 40 seconds is "1h 12m 40s" in the thread and "1.2h" in the agent panel beside it, under the turn's "Working for 1h 12m". At 5 minutes 12 seconds the panel says "5m", the thread "5m 12s". In its first 10 seconds the thread counts tenths ("3.2s"), the panel doesn't.

When. A message from another day: "yesterday at 14:02", then "12/20 14:02". The same message in Go To: "Sat", then "Dec 20". A limit's reset: "16:10", "Mon 16:10", "Mar 3 16:10". The usage timeline: "Dec 20, 14:05". Snoozes and saved secrets write "9:10" where the rest write "09:10".

How long ago. "5m ago" for accounts, Usage, sync and artifacts; "3 hours ago" in Storage, for updates and for Devin's sidekick; "an hour ago" for MCP servers.

**New.** How long, as the turn's own line says it: "42s", "5m 12s", then "1h 12m" with no seconds past an hour. Tenths only for something finished in under 10 seconds ("1.2s").

When, as the limits do: "14:02" today, "Sat 14:02" within a week, "Dec 20 14:02" before that, "Dec 20, 2025 14:02" for another year. The month in letters, no comma before the time, hours always with two digits.

How long ago: "just now", "5m ago", "3h ago", "2d ago".

**Notes**

- The usage timeline keeps its dates (a weekly window opens and resets on the same weekday) and drops only the comma.
- Weeks stay, short: "2w ago". A machine's routes also write seconds: "12s ago".

**Changes an earlier pick:** snooze 2 A (writes 9:00) and archive-cleanup 6 A (writes "Last run 2 hours ago"), in how the time is written only

**Where:** `crates/app/src/agent_view/work_groups.rs:766`, `crates/app/src/agent_view/format.rs:40`, `crates/app/src/agent_view/format.rs:72`, `crates/app/src/agent_view/format.rs:91`, `crates/app/src/agent_view/subthread_card.rs:324`, `crates/app/src/thread_inspector/lineage.rs:622`, `crates/app/src/thread_inspector/lineage_tree.rs:344`, `crates/app/src/background_tasks.rs:50`, `crates/app/src/tool_calls/small_calls.rs:615`, `crates/app/src/go_to_picker/messages.rs:310`, `crates/app/src/usage_limits.rs:545`, `crates/app/src/usage_timeline.rs:256`, `crates/app/src/usage_view/hover_card.rs:184`, `crates/app/src/snooze.rs:34`, `crates/app/src/snooze.rs:158`, `crates/app/src/secret_card/outcome.rs:13`, `crates/app/src/settings_page/mcp_servers/sign_in.rs:102`, `crates/app/src/settings_page/mcp_servers/sign_in.rs:107`, `crates/app/src/settings_page/storage.rs:318`, `crates/app/src/settings_page/updates.rs:123`, `crates/app/src/settings_page/agent_defaults/fusion.rs:18`

## 12. One look for every dialog

![One look for every dialog](img/12-dialogs-one-look.png)

**Today.** Add Account, Log in, the project's icon, MCP sign-in, Update and the confirms: 12 px corners, a deep soft shadow, a semibold title (15 px, 14 px on Update and the confirms), buttons 28 px tall with 13 px text and 6 px corners, the main one tinted blue, or red where it deletes.

Add Machine, pairing a browser, Sign In to agentZ and Custom snooze: 8 px corners, a fainter outline, a regular 14 px title, buttons 22 px tall with 14 px text and 4 px corners, the main one plain gray. Their text boxes have no ring when you type in them; the others' have a 3 px one.

Import skills and Add from GitHub have the first frame with 22 px gray buttons and 12 px text.

The feet differ too: a line over a faint fill, a line alone, or nothing.

**New.** Add Account's look for all of them: 12 px corners with its shadow, a 15 px semibold title, text boxes 28 px tall with the ring, buttons 28 px tall with 13 px text, Cancel plain and the main one tinted blue, red where it deletes. The foot is the confirms': a line over the faint fill, a note at the left if there is one, the buttons at the right. The pickers (Go To, New Thread, the command palette) keep their own frame.

**Notes**

- Add Account changes a little as well: Cancel is plain beside Back, and its foot gets the line and the fill. The confirms' and Update's titles go from 14 to 15 px.
- Add from GitHub's repository field gets a box; it has none today.

**Changes an earlier pick:** None changed. theme-colors 3 A ("a dialog's main button Tinted(Accent)") was never carried over to Add Machine, pairing, Sign In, Custom snooze and the two skill dialogs.

**Where:** `crates/app/src/controls.rs:517`, `crates/app/src/controls.rs:535`, `crates/app/src/dialog_layout.rs:86`, `crates/app/src/dialog_layout.rs:317`, `crates/app/src/dialog_layout.rs:324`, `crates/app/src/dialog_layout.rs:357`, `crates/app/src/machine_modal.rs:454`, `crates/app/src/pair_modal.rs:338`, `crates/app/src/user_account_modal.rs:573`, `crates/app/src/snooze.rs:415`, `crates/app/src/settings_page/account_dialog.rs:305`, `crates/app/src/settings_page/skills/import.rs:416`, `crates/app/src/settings_page/skills/github.rs:449`, `crates/app/src/confirm_dialog.rs:485`, `crates/app/src/updates/dialog.rs:304`
