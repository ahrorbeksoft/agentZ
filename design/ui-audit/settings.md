# UI audit: Settings, accounts, usage, skills, MCP, machines (December 15, 2026)

Rounds: settings-2, settings-3, settings-projects, accounts, login, account-sync, user-account,
usage, usage-3, usage-panel, usage-panel-2, usage-stats, usage-stats-2, subscription-timeline,
storage, skills-sharing, mcp-auth, secrets, agentz-tools, agent-control-everything,
network-access, standalone-server, updates, windows (UI only).

**How it was checked.** I read each round's `decisions.md` and the picked option's mocks, then
the code.
- **The running app:** I ran the native Linux app (this branch, debug build) on devin-linux
  under Xvfb, 1440×900 at 96 dpi, in the default dark theme (Neutral Dark). It used a scratch
  data directory with:
  - the mock agent as a custom agent with two accounts (a `windows` file: one account healthy,
    one with its 5-hour window used up);
  - a second, logged-out mock;
  - synthetic Claude Code history for Stats;
  - one project.
- **Screenshots:** in `img/`.
- **Tags:** **(seen)** means I saw it in the app. **(code)** means I only read it in the code.
  Code paths are relative to `crates/app/src/` unless they say otherwise.
- **Sizes:** S is under an hour, M is a few hours, L is more.

**Not seen, and why:**
- **Needed several machines:** Shared and "Set on …" rows, Synced to / Synced from, Network exit
  routes, the Agent HTTPS exit, Found pairing, Update Server progress, and outdated-server rows.
  I had one machine.
- **Needed a signed-in cloud account:** the title-bar avatar menu, Settings › Account signed in,
  and the first-sign-in merge choice.
- **Couldn't reach:**
  - The MCP sign-in dialog: it needs a server that answers 401.
  - The empty-thread login card and the "needs a login" line over the composer: the
    logged-out agent offers no model until it starts, so the picker can't select it.
- **Windows-only items:** read in the code only.

**The scale everything is measured against** (settings-3 topic 1 A):
- page title 16 semibold
- section titles 14 semibold
- row titles 14 regular
- descriptions 12 muted
- nav rows 14 in 32 px rows
- controls 14

Ten-pixel text (`LabelSize::XSmall`) is below every level of it, and it is the most common
mismatch below.

---

## settings-3: Text sizes, nav, page header

1. **Nav rows are squeezed to 25 px, not 32 (seen).**
   - Decided: "32 px rows (`h-8`), 10 px in, 16 px icons".
   - Now: the code asks for `px(32.)` (`settings_page/nav.rs:294-298`). But the rows sit in a
     `v_flex` that scrolls with `gap_1` (`nav.rs:224-235`) and have no `flex_none`. The list
     overflows the sheet, so flex shrinks every row and heading. I measured the selected fill at
     25 px tall (y 196–220), so rows are 28 px apart and the Projects list never scrolls.
     `img/settings-3-general.png`.
   - Fix: add `.flex_none()` to nav items and headings so the list scrolls instead. Size: S.
   - **Fixed (December 15):** nav rows and headings are `flex_none`, so rows keep their 32 px
     and the list scrolls.

2. **An agent's page has a second, off-scale title under the breadcrumb (seen).**
   - Decided: "A sub-page adds its crumb: Settings › Agents › Claude Agent".
   - Now: the breadcrumb already says "Mock". The page then repeats it as an 18 px semibold
     name in a 52 px icon tile, with 13 px tabs (`settings_page/agent_page.rs:222-223`, `:279`).
     `img/accounts-account-tab-list.png`.
   - Fix: bring the page header down to the scale (name 16 semibold, tabs 14), or drop the
     repeated name and keep the status pill and ⋯ beside the tabs. Size: S.

3. **The page title is never 16 semibold (code and seen).**
   - Topic 1 A wants a 16 semibold page title. Topic 3 A made the breadcrumb the title, at 14
     medium (`settings_page/header.rs:172-180`).
   - The page name is therefore lighter than its own 14 semibold section titles, and on
     Threads, Subthreads, Thread titles and Artifacts the first section repeats the page's name
     (`settings_page/general.rs:210, 256`; `thread_titles.rs:72, 116`; `artifacts.rs:53`).
     `img/settings-2-subthreads.png`.
   - Fix: make the last crumb 16 semibold, and drop or rename section titles that repeat the
     page name. Size: S.

4. **Header actions are 12 px while the picker beside them is 14 (seen).**
   - Decided: "Controls 14".
   - Now:
     - Add Agent, Add Machine, Add Skill and Add Server are 12 px Subtle buttons
       (`settings_page/agents_list.rs:159-162`, `machines_page.rs:198-210`).
     - The × sits 8 px from Add Agent.
     - The Add Skill and Add Server menus are 12 px too (`img/skills-sharing-add-menu.png`).
   - Fix: one 14 px header-action style, with 8–12 px before ×. Size: S.

5. **Hovering a nav row leaves its icon muted (code).**
   - Decided: "hover gives the hover fill and full text".
   - Now: only the label has `group_hover` (`nav.rs:325`). The icon keeps `icon_color`.
   - Fix: give the icon `group_hover` to full color as well. Size: S.

6. **Hand-set sizes on settings pages (code).**
   - MCP's "Not given to…" note is 10 px (`settings_page/mcp_servers.rs:366-368`).
   - Theme cards are 13 px semibold (`appearance.rs:156-157`).
   - Fix: use `render_row_title` and `render_row_description`. Size: S.

Built as picked:
- the nav's 10 px inset, 16 px icons, 14 medium labels and 8 px corners
- nav headings at 12 medium
- the search in a 48 px band
- the 48 px header bar with a line, a breadcrumb that links back, actions and ×
- section and row title sizes

## settings-2: How Settings is organized, shared settings

Topics 4–5 (subthread roles) were skipped: roles were removed (5a39e8ab).

1. **"Use shared settings" isn't first in its section (code).**
   - Decided (2 C): "on one machine each section starts with a Use … switch".
   - Now:
     - On Threads, it comes after Thread order, Use modifier, Show thinking and Group working
       threads (`settings_page/general.rs:169-195`).
     - On General, it comes second in Server, after Keep running (`general.rs:56-69`).
     - When it's on, Experimental vanishes with no word (`general.rs:78-87`).
   - Fix: give the governed rows their own section that starts with the switch, and say what
     Experimental follows. Size: M.

2. **General, Threads, Subthreads and Artifacts never say a machine differs (code).**
   - Decided (2 B and 2 C): "Set on Devbox 1" after a row's title, and "Devbox 1 sets its own"
     on Shared.
   - Now: only Thread titles, Storage, Skills, MCP and Instructions call
     `own_note` / `render_set_on`. `general.rs` and `artifacts.rs:31-59` don't.
   - Fix: add the note for the General, AutoArchive, Subthreads and DesignDefaults sections.
     Size: M.

3. **The "Set on" popover has no ↺ (code).**
   - Decided (2 B): "each machine with its value, its own ones with ↺".
   - Now: name and value only (`settings_page/sharing.rs:396-425`).
   - Fix: add ↺ (Use shared) on machines that set their own. Size: S.

4. **The single-machine Instructions note is misleading (seen).**
   - Now: with only This Computer, the page still says "The machine loads Shared's
     instructions; set its own to change them here." No picker or switch exists, and the
     editor is already editable (`settings_page/instructions.rs:241-242`; the branch ignores
     `has_remotes`). `img/skills-sharing-instructions.png`.
   - Fix: show no note when there are no other machines. Size: S.

Built as picked:
- the nav groups (agentZ / Threads / Agents / Machines / Projects)
- General split into pages
- Thread titles' picker in the header
- "Shared" first in the machine picker
- pages open on Shared
- Both "All machines/All accounts feels awkward" comments were applied as "Shared" and "Use
  shared settings" (`sharing.rs:297`, `agent_defaults.rs:53-67`).

## settings-projects

1. **The skills switch has no label (seen).**
   - Now: the Skills section's switch sits in the section heading. Its meaning ("Give every
     agent this project's skills…") is a note under the card. `img/settings-projects-page.png`.
   - Fix: make it a row ("Give every agent this project's skills") inside the section, as
     every other switch is. Size: S.

2. **Remove's button doesn't say what it removes (code).**
   - Decided: "Remove from Ahrorbek's Laptop".
   - Now: the row title says that, but the button says "Remove…"
     (`settings_page/project_page.rs:606-613`).
   - Fix: label the button "Remove from {machine}…". Size: S.

3. **Per-copy sections sit among the shared ones (code and seen).**
   - Decided: Project and Repository apply to every copy, then the machine's section.
   - Now: Skills (one copy's) sits between them, and Design defaults sits between Checkouts
     and Danger (`project_page.rs:664-676`).
   - Fix: move per-copy sections under the machine-named section. Size: S.

4. **Remove's confirmation is the unthemed white box on Linux (code).**
   - It uses `window.prompt`. See network-access 1.

5. **Row buttons differ between pages (seen).**
   - Now:
     - Choose icon and Choose file are full-size Outlined 14 px (`project_page.rs:419-420`).
     - Storage's Clear and Clean Now are compact chips with a border.
     - Updates' Check Now is a borderless 12 px Subtle (`settings_page/updates.rs:49-52`).
   - Fix: one row-button style across Settings. Size: S.

Built as picked: one row per project, the header dropdown of copies with icons and a check, the
machine-titled section, "Combined with" gone, and Remove taking only that copy.

## storage

1. **Group headings use a different style from the page's sections (seen).**
   - Decided: settings-3, section titles 14 semibold.
   - Now:
     - "Agents 300 KB" and "Node.js and logs 3.0 KB" are 12 muted labels
       (`settings_page/storage.rs:436-456`).
     - "Cleaning up" above them is 14 semibold (`storage/cleanup.rs:238`).
   - `img/storage-groups.png`.
   - Fix: use `render_section` titles, with the size as a muted note beside them. Size: S.

2. **Row details are 10 px (seen).**
   - Decided: descriptions 12 muted.
   - Now: "The ACP Registry's list and icons…", last-used and tags are 10 px placeholder
     (`storage.rs:496-500, 513-515, 537`).
   - Fix: Small, muted. Size: S.

3. **Storage rows don't line up with the Cleaning up rows (seen).**
   - Now: `pl_3 pr_3 py_1`, 34 px minimum (`storage.rs:478-488`). Every other row is 16 px in
     with `py_3` (`settings_page/rows.rs:362-367`).
   - Fix: 16 px horizontal padding and the same vertical padding. Size: S.

4. **Three button labels for one kind of action (seen).**
   - Now: "Clear", "Clean Now" and "Clean Up Now", each in a different chip.
     `img/storage-groups.png`.
   - Fix: one compact outlined style. Keep the words, but make them consistent. Size: S.

5. **The machine menu has no icons, and Storage follows Agents' machine (code).**
   - Now: no icons in the menu (`sharing.rs:226-234`). Storage opens on `agents_machine`,
     which it shares with Agents, Skills and MCP (`sharing.rs:116-124, 157-165`).
   - Fix: add icons, and give Storage its own machine that starts on This Mac. Size: S–M.

6. **The "isn't connected" state still draws the empty "Measuring…" bar (code).**
   - Where: `storage.rs:354-367`. Size: S.

Built as picked: the total with its folder, the colored bar and legend, kinds biggest first,
trash on hover with dialogs, and the Working / Has changes tags.
Topic 13 was changed on purpose to measure only while the page is open (6bb5cad9).

## updates

1. **Failures offer Retry but no Dismiss (code).**
   - Decided (10 D): "each failure's reason with Retry and Dismiss".
   - Now: Retry only (`updates/button.rs:355-369`).
   - Size: S.

2. **A Machines row shows nothing during its own Update Server (code).**
   - Decided (7 A): "The row shows where it is."
   - Now: `updating` only blocks a second click (`settings_page/machines_page.rs:62`). Progress
     shows only in the title bar's list (`updates/run.rs:354-360`).
   - Fix: put the step in the row's status line and disable the button. Size: M.

3. **The version row is plain text, and Check Now is a 12 px borderless button (seen).**
   - The mock sets the version in mono. `img/settings-3-general.png`.
   - Size: S.

Built as picked: the background checks, the title-bar Update with its list, the "Update N
machines?" dialog, General › Updates, the menu item, the "Updated to" notice, and the "Needs an
update" rows.

---

## accounts (with usage topics 4–6, which replaced accounts 1 and 3)

1. **One account card mixes four text schemes (seen).**
   - Decided: usage 4 A, setting rows at "the body's size", on the settings-3 scale.
   - Now:
     - Network exit: title 12, a 10 px description that wraps, and a 14 px dropdown
       (`settings_page/network_exit.rs:145-159`).
     - When a limit is reached: 12, with no description (`account_limits.rs:242-253`).
     - Synced to: 12 (`account_sync.rs:158-160`).
     - Copy settings from: 14/12 on the page but 12/10 in the dialog (`account_card.rs:618,
       631-636`).
   - `img/accounts-card-dialog.png`.
   - Fix: one `card_row(title, description, control)` at 14/12, used by all four. Size: M.

2. **The account table's small text is 10 px (seen).**
   - Now: the "Account", "5-hour" and "Weekly" column heads, the plan line ("Pro"), "↻ 1h 56m"
     and "read 3m ago" are all XSmall (`accounts_tab.rs:403-414, 492-496`;
     `usage_limits.rs:223-225`; `account_card.rs:357-359`). The card's own detail is 12.
     `img/accounts-account-tab-list.png`.
   - Fix: 12 px (11 for the reset lane at most). Size: S.

3. **The Account tab's bars aren't the panel's (seen).**
   - The healthy fill is green, the track is `element_background`, and the used-up cell says
     "resetting" in lowercase (`usage_limits.rs:201-202, 361-362`).
   - See usage-3 1.

4. **The empty state has no button in the card (code).**
   - Decided: Add Account starts the flow.
   - Now: "Not logged in · Add an account to log X in.", and the only way on is the small
     header "Add Account" (`accounts_tab.rs:290-323`).
   - Fix: a primary Add Account in the empty card. Size: S.

5. **The Account tab still has External-login wording (code).**
   - Decided: AGENTS.md says every login is agentZ's.
   - Now: for an agent that can't keep accounts, `render_account_tab` still offers Change
     Account and the "External login … logs out the CLI too" callout (`accounts_tab.rs:101,
     152, 771-776`). The "External" tag code is dead (`accounts_tab.rs:482-484`,
     `account_card.rs:255-278`).
   - Fix: one line saying agentZ can't keep accounts for it, and delete the dead tag. Size: M.

6. **"Copy settings from" can run to three sentences (code).**
   - Where: `account_card.rs:587-601`.
   - Fix: cut the shared-settings sentence. Size: S.

Built as picked:
- limit rows with pace colors
- the ⋯ menu (Rename, Use for New Threads, Color, Refresh, Open Usage Page, Log Out, Remove)
- the account picker
- limit-reset and extra-usage lines
- When a limit is reached
- account colors
- the account list whose rows open the card dialog
- the Add Account dialog

## login

1. **The agent's own login text is misaligned and unstyled (seen).**
   - Now: in the account card's login, the agent's "Your code: MOCK-1234 / Click Log In." sits
     at 14 px, 25 px left of the title text above it. It reads as body text, not as a step.
     `img/login-account-methods.png`.
   - Fix: align it with the title column, give it the code step's mono style, and set it at
     12–13 px. Size: S.

2. **Method descriptions are 10 px (seen).**
   - Decided (2 A): the description under the name; the mock uses 11 px.
   - Now: XSmall (`agent_login/layouts.rs:77-79`). `img/login-account-methods.png`.
   - Fix: Small. Size: S.

3. **The line over the composer offers every method (code).**
   - Decided (1 C): "Factory Droid needs a login" with Log In….
   - Now: a Callout "{agent} needs a login to answer" with a 28 px button per method
     (`agent_view/notices.rs:216-276`).
   - Fix: one Log In… that opens the dialog on its list. Size: S.

4. **Off-scale sizes in the login card (code).**
   - Now:
     - card title 15 px (`agent_login/layouts.rs:209-210`)
     - step lines 13 px (`agent_login/steps.rs:416-423`)
     - result title 16 px (`steps.rs:514`)
     - `dialog_title`, a fixed `px(15.)` that ignores the UI text size (`controls.rs:496-501`)
   - Fix: 14 semibold titles and 12 lines, in rems. Size: S.

Built as picked: the 440 px card in an empty thread, rows with an icon tile and chevron, Back
with Cancel, "Not sent · Retry", and one look in the thread, the dialog and the card (from the
code; I couldn't open a logged-out thread).

## account-sync (code only: needs two machines)

1. **The "Synced to" trigger is a different control (code).**
   - Decided (1 B): a button in the style of "When a limit is reached".
   - Now: an Outlined `Button` with a 12 px label (`settings_page/account_sync.rs:178-187`),
     beside `DropdownMenu::settings_select()` rows.
   - Fix: use the same bordered dropdown. Size: S.

2. **The "Synced from" row is off-scale (code).**
   - Decided: a 14 title and 12 state, with a small Sync Now that has an icon.
   - Now: title 12 (`account_sync.rs:316`), and a 28 px `ActionButton` with no icon
     (`:329-334`), taller than the rows around it.
   - Size: S.

3. **Tags and menus have no icons (code).**
   - Decided: "Synced from This Mac" with a refresh icon, an accent "via This Mac" with a route
     icon, and each machine's own icon in the Network exit menu.
   - Now:
     - plain muted tags (`account_sync.rs:81, 98`; `account_card.rs:295`)
     - `IconName::Server` for every exit (`network_exit.rs:105, 137-141`)
   - Size: S.

4. **The picker's rows have no route line (code).**
   - Decided: "Tailscale · Connected" under each machine's name.
   - Now: the name, then status at the right (`account_sync/targets_picker.rs:219-228`).
   - Size: S.

Built as picked: the checkbox picker with route switches, Remove from <machine>…, Direct and
"Exit off", the Sharing exit switch with its greyed reason, the confirm's wording, hosts on
hover, and the unreachable-exit line.

## user-account

1. **The sign-in dialog's layout doesn't match the mock (seen).**
   - Decided (8 A): the title "agentZ Account" with "Syncs with …" under it, then the toggle,
     about 390 px wide.
   - Now:
     - The title changes by mode and is 14 regular.
     - The Sign In / Create Account toggle sits beside it, and "Create Account" touches the
       toggle's border.
     - The dialog is 512 px wide (`user_account_modal.rs:435-450, 530, 551`).
   - `img/user-account-sign-in-modal.png`.
   - Fix: a fixed title and subtitle, the toggle under them, a narrower dialog. Size: S.

2. **Settings › Account, signed out (seen).**
   - The one row's description is long: "Sign in to sync your saved machines, Tailscale
     routes, encrypted device tokens, and preferences across every Mac, Linux box, and
     browser." (`settings_page/user_account.rs:40`).
   - Create Account and Sign In are two unstyled buttons.
   - `img/user-account-signed-out.png`.
   - Fix: a short line, and Sign In as the primary button. Size: S.

3. **Settings › Account, signed in, differs from 7 A (code).**
   - Now:
     - The section is "Profile" (`user_account.rs:201`), with a 34 px avatar and "@username".
     - Sync Now sits in the section header, and the status row has an empty control
       (`:249, 291-296`).
     - The devices section is "Signed-in Devices", with no icons and "Current" as a plain
       label (`:325-360`).
     - The empty state says "No active sessions loaded" (`:314`).
   - Fix: build the mock's three sections and wording, using `controls::avatar`. Size: M.

4. **The title-bar avatar menu is a plain context menu (code).**
   - Decided (6 D): an avatar header with a green "Synced · just now", icons on the items, and
     a red Sign Out.
   - Now: `shell/title_bar.rs:717-743`.
   - Size: M.

5. **First sign-in labels disagree with each other and with the decision (code).**
   - Decided (5 B): Merge with cloud / Replace local with cloud / Push local to cloud.
   - Now:
     - The modal says "Combine Local & Cloud Setup / Use cloud only / Keep this device"
       (`user_account_modal.rs:371, 385-401`). "Keep this device" overwrites the cloud, which
       the label doesn't say.
     - Settings says "Merge (Recommended) / Use Cloud / Keep Local"
       (`settings_page/user_account.rs:99-134`).
   - Size: S.

6. **The Welcome row says "Sign In…" (seen).**
   - Decided (3 B): "Sign in to sync machines & settings…".
   - Where: `shell.rs:562-572`. Size: S.

---

## usage-3 / usage-stats-2 / usage-panel-2: one usage look

Effective spec:
- Usage sheet: usage-stats-2 1–4, sized by usage-3.
- Panel and popover: usage-panel-2.
- Timeline: subscription-timeline, as changed by usage-stats-2 4 A.

1. **The same window is drawn three ways (seen).**
   - Decided: usage-3 says bars use "the thread panel meters' tiers". usage-panel-2 2 A: "fill
     in the text color … amber or red only when it warns".
   - Now: at once, for the same Weekly 65% window:
     - the panel shows a neutral bar with a tick;
     - the sheet's card shows a green bar (`usage_limits/model_limits.rs:207-214`,
       `usage_view/rows.rs:431`, `usage_timeline.rs:555`);
     - Settings' table shows a green 6 px bar with a hairline (`usage_limits.rs:361`).
   - Comments at `usage_limits.rs:360` claim they match.
   - `img/usage-3-limits-sheet.png`, `img/usage-panel-2-popover.png`,
     `img/accounts-account-tab-list.png`.
   - Fix: route every bar through the panel's `meter::tone_fill` and `bar_track`. Size: S.
   - **Fixed (December 15):** `UsageTone::hsla` is the rows' text color while there's room, and
     the sheet's cards and Settings' table take `bar_track`, so every bar matches the panel's.

2. **The panel's usage block and Machine load don't line up (seen).**
   - Decided: 2 A, "the same as Machine load's muted bars, so the foot reads as one block".
   - Now: usage tracks run to x 1379 and CPU / Memory / Disk tracks stop at 1315, because the
     value column fits "8.06 GB / 126 GB". `img/usage-panel-2-popover.png`.
   - Fix: one shared bar and value column width for the foot. Size: S.

3. **The timeline's coming windows run off the card and are pills (seen).**
   - Now:
     - The dashed "windows to come" bars and their "resets Dec 25, 06:53" labels end at the
       card's right edge and are cut there.
     - Bars are `rounded_full()`; only the current one gets 6 (`usage_timeline.rs:629, 656`).
     - The account name truncates ("personal@example…") in a 220 px column.
   - `img/usage-3-limits-sheet.png`.
   - Fix: clip bars inside the grid with an end cap, radius 6 for every bar. Size: S.

4. **Clicking a lane still opens Settings (code).**
   - Decided: rows were made not to open Settings ("a stray click took the user to Settings,
     with no way back", 38610e94).
   - Now: lanes do, with a hover chevron (`usage_timeline.rs:790-827` →
     `usage_view.rs:579-586`).
   - Size: S.

5. **The two tabs differ on a partial read (code).**
   - Decided (usage-3 5 A): "i don't want things to different in stats/activity tab".
   - Now: Limits shows a strip with a spinner under the header (`usage_view.rs:432-510`).
     Stats removed its strip (5d925e62).
   - Size: S.

6. **Cards differ from Settings' groups (seen).**
   - Decided (2 B): "the sheet reads as one of its pages".
   - Now: the sheet's cards are rounded 12 with a shadow (`usage_view/rows.rs:165-170`).
     Settings' groups are 8 with no shadow (`settings_page/rows.rs:127-130`).
   - Size: S.

7. **Bad empty and resetting states (code).**
   - Accounts with no read yet are dropped, and the sheet says "No agent on these machines
     reports its accounts' limits." as a bare left-aligned line (`usage_view.rs:513-518`;
     `usage_view/accounts.rs:110-115`).
   - A resetting card says "Resetting", "Waiting for next read" and "resetting" together
     (`usage_view/rows.rs:340-373`).
   - Fix: show the panel's states (Logged out, Couldn't read, skeleton) in the sheet's rows, in
     a centered empty card. Size: M.

8. **The pool and the account have different names and sizes (code).**
   - The panel says "Gemini", the popover tab "Gemini Models", and the sheet "5-hour · Gemini
     Models" (`agent_view/thread_panel/usage.rs:346`, `usage_limits/popover.rs:385-396`).
   - The account name is 12 medium in the panel, 13 semibold in the popover
     (`popover.rs:320`) and 14 in the sheet.
   - A used-up row's reset is 12, not 11 (`agent_view/thread_panel/usage/meters.rs:130-140`),
     which narrows every bar in the section.
   - Size: S.

Built as picked:
- the sheet's 48 px header with "Usage › All machines" and the Limits / Activity & Cost tabs
- pooled figures
- window cards (1–3 a row) with "Used up" pills and pace lines
- the 22 px refresh
- the panel's calm bars, faded used-up rows, states, hatched projection, the 24 px-row popover
  with its footer, and "Resetting"
- usage-panel 8 A's sidebar foot

## usage-stats / usage-stats-2: Activity & Cost

1. **Empty Stats is a blank chart (seen).**
   - Now: with no history the page shows $0.00, "—", an empty framed chart with no axis values,
     an empty "Cost by type" track and green "$0.00" savings. `img/usage-stats-empty.png`.
   - Fix: one centered "No usage in the last 30 days" card in place of chart and type, and
     neutral figures. Size: S.

2. **Green that doesn't mean good (seen).**
   - Decided (9 B): Cache hit is a column "so a low one stands out".
   - Now: every Cache hit and Cache savings value is green semibold, $0.00 included
     (`stats_view/breakdown.rs:333-340`, `stats_view/figures.rs:143, 150`).
     `img/usage-stats-2-activity.png`.
   - Fix: neutral by default, and amber or red below a threshold. Size: S.

3. **The chart isn't the pick (seen).**
   - Decided (6 A): "Framed 260 px chart with visible dashed horizontal gridlines", with
     rounded bar tops.
   - Now:
     - `CHART_HEIGHT` 250 (`stats_view/chart.rs:16`)
     - solid gridlines (`:154`)
     - flat bar tops in the render
     - x labels left-aligned at the bar's start, not centered (`:201-212`)
   - Size: S.

4. **There's no Hour breakdown on 24h (code).**
   - Decided (8 A): "with Hour in place of single-row Day".
   - Now: `StatsBreakdown` has no Hour (`stats_view/filters.rs:98-106`).
   - Size: M.

5. **Share-bar tracks vanish on One Dark (code).**
   - Now: `element_background` on `panel_background` (`stats_view/breakdown.rs:293`,
     `figures.rs:291`).
   - Fix: use `bar_track`. Size: S.

Built as picked: the hero cost card with tiles, the legend with totals, cost by type with "% of
total", the framed breakdown table with Share bars, the breadcrumb menus, the foot note,
Refresh, Set price, and remembered filters.

## usage, usage-panel, subscription-timeline (older rounds)

Most of these were superseded by the rounds above. What's left:
- **The composer gauge (code).** In workspace panes it turns yellow at 15% or less and red only
  at 0%, ignoring pace (`agent_view/usage.rs:186-192`). Decided (usage 1 D): "colored by pace".
  Fix: use `usage_tone`. Size: S.
- **Built:** usage-panel 1 A, 3 A and 8 A, and the timeline's legend, sentence, idle lane and
  limit-reset ticks.

---

## skills-sharing

1. **Add from GitHub fails on the most common repository (seen).**
   - Now: typing `anthropics/skills` shows "Reading the repository…", then "git printed more
     than it could need" in red. The server's output limit for `git` is smaller than this
     repository's listing (`crates/agentz_server/src/skills/github.rs:121-127`).
   - The message is also jargon.
   - `img/skills-sharing-github-error.png`.
   - Fix: raise or stream the limit for tree listings, and word the error as "The repository is
     too large to list". Size: S–M.
   - **Fixed in part (December 15):** the listing reads each `SKILL.md` up to the file limit, so
     one over the 100 KB skill limit is left out instead of failing the repository. The error's
     wording is unchanged.

2. **Importing an agent's skill immediately warns about it (seen).**
   - Decided (1 C): "Import copies the checked ones in. Nothing is shown afterwards."
   - Now: right after importing `pdf` from Mock, its row says in amber at 10 px "Mock on
     work@example.com has its own skill named pdf, so it keeps that one." with a ⚠ by the name
     (`settings_page/skills.rs:579-598`). `img/skills-sharing-after-import.png`.
   - Fix: when the agent's own copy is the import's source, replace it with agentZ's link (or
     treat it as the same skill), and show no warning. Size: M.
   - **Fixed (December 15):** an agent's own copy with the same `SKILL.md` counts as the same
     skill, not a skip (`agentz_server/src/skills.rs`), so nothing warns after an import.

3. **The Repository field in Add from GitHub has no frame (seen).**
   - Decided (8 A): a labelled, framed, mono field with a hint.
   - Now: a bare `TextInput` that reads as plain text. The hint and status are 10 px, and the
     blocks have no gaps (`settings_page/skills/github.rs:386-401`).
   - The dialog also opens at the window's top, over the sheet's header, while Import's opens
     centered. `img/skills-sharing-github-reading.png`.
   - Fix: wrap it in `text_field`, use the mock's gaps, set the hint Small, and center the
     dialog. Size: S.

4. **The Skills page's section title is a sentence, and "global" isn't the app's word (seen).**
   - Now: "Every agent and account loads these in agentZ threads." is the 14 semibold title
     (`settings_page/skills.rs:112-116, 136-140`). The empty state reads "No global skills
     installed." with a centered button (`:557-577`). MCP Servers does the same
     (`mcp_servers.rs:163-167`).
   - `img/skills-sharing-empty.png`, `img/mcp-auth-list.png`.
   - Fix: title "agentZ's skills", with the sentence as a note, and one empty pattern for
     Skills and MCP. Size: S.

5. **The "made the skill" notice is a blue strip with ⓘ (seen).**
   - Decided (2 B): a card with a book icon, a 14 title and a 12 muted line.
   - Now: Zed's `Callout` (Info), which ignores `.icon(Book)`. It's a tinted strip, 12 px, 8 px
     in, where the sibling cards are 20 (`agent_view/notices.rs:403-450`).
     `img/skills-sharing-made-skill-notice.png`.
   - Fix: the neutral rounded card the secret and setup cards use. Size: S.
   - **Fixed (December 15):** the setup and secret cards' neutral frame, 20 px in, with a book
     icon, a 14 px title and a 12 px muted line.

6. **The Import from Agents dialog is 10–12 px (seen).**
   - Decided: rows 28 px, name 14, description 12, group label 11.
   - Now: name 12, description 10, group label 10 (`settings_page/skills/import.rs:277, 284,
     331`). `img/skills-sharing-import-dialog.png`.
   - Size: S.

7. **A skill row's controls are in the wrong order (seen).**
   - Decided (9 A and 11 A): accounts, Update, Open, then ⋯ last; Delete… in red; Update with a
     refresh icon; the update line at 12.
   - Now: ⋯ comes before Open (`skills.rs:378-400`), Delete is muted (`:429-434`), Update has
     no icon (`:361-363`), and the line is 10 px (`:332-336`).
     `img/skills-sharing-after-import.png`.
   - Size: S.

8. **The Instructions page lists agents that aren't installed (seen).**
   - Now: "Where each agent finds them" lists Google Antigravity, Claude Agent, Codex, Devin
     and Qoder on a machine with only Mock. The switch's description always names Claude and
     Codex (`settings_page/instructions.rs:297`).
   - The editor is proportional (`settings_page.rs:381-384`) where the mock is mono, and paths
     are proportional with no note (`instructions.rs:434`).
   - `img/skills-sharing-instructions.png`.
   - Fix: list installed agents only, and use mono for the editor and paths. Size: S.

9. **The project Skills section doesn't match 3 B and 13 B (code).**
   - Decided: "also linked for" at full opacity when the switch is on, a mono folder with Open,
     and agentZ's skills under their own heading.
   - Now: always "not", dimmed (`settings_page/project_skills.rs:225-235`), a proportional
     folder (`:216`), and "agentZ's skills" as a small label inside the same card (`:131-142`;
     visible in `img/settings-projects-page.png`).
   - Size: M.

10. **The conflict question is a 10 px inline line (code).**
    - Decided (12 B): its own row with an icon, a 14 title, Keep outlined and Use Shared's
      primary.
    - Now: `settings_page/skills/conflicts.rs:47-108`. Size: S.

Built as picked: Import from Agents with greyed duplicates and Command tags, Add / Dismiss on
the notice, Add from GitHub's listing and source tag (when it works), Update, Move to Shared,
and per-project skill switches.

## mcp-auth

1. **The sign-in dialog always asks for a paste-back (code).**
   - Decided (5 A): on This Mac the browser reaches it directly, "Continue in your browser"
     with Copy Link and Open <host>, and pasting only where that can't work.
   - Now: it always says the page "may not load: copy that page's address and paste it here",
     with a field. `forward_failed` is tracked but unused (`mcp_sign_in.rs:362-382`).
   - Size: M.

2. **The agent's sign-in tool is a stub (code, server).**
   - Now: `MCP_SIGN_IN_AVAILABLE = false` returns "needs agentZ's MCP sign-in, which this build
     doesn't have yet" (`crates/agentz_server/src/server/tools/setup/interactive.rs:30-39`).
     The waiting card has no caller (`server/mcp_cards.rs:2-4`). The thread's sign-in card and
     agent-control 3 A's page card can't appear.
   - Size: L.

3. **The add form's wording and empty list (seen).**
   - Decided (14 B): the form says "Use ${NAME} to take a value from the machine's
     environment."
   - Now:
     - No hint (`settings_page/mcp_servers/form.rs:326-327`).
     - The empty Headers list is a whole row reading "None." (`:436`).
     - Row titles are Title Case ("Server Name"), where Settings uses sentence case elsewhere.
   - `img/mcp-auth-add-remote.png`.
   - Size: S.

4. **The two sign-in cards are styled differently (code).**
   - Decided: thread-callouts 3 D, 13 px title, 12 px line, Filled 22 px.
   - Now: the expired notice follows it. The waiting card has a 14 title, a 10 px line and a
     28 px `ActionButton` (`agent_view/mcp_sign_in.rs:186-201`).
   - Size: S.

5. **The signed-in line and the Sign-in section (code).**
   - Decided: "✓ Signed in Dec 14 · renews by itself" with scopes on hover, and an
     Authenticating state with Cancel.
   - Now:
     - "Signed in here · Dec 14", with no icon and no tooltip.
     - Authenticating still shows Authenticate (`settings_page/mcp_servers/sign_in.rs:182-200`).
     - Scopes are joined with " | " (`:508`).
     - The not-signed-in line says "The server asks for one." (`:571`).
   - Size: S.

6. **Delete differs from Skills (code).**
   - Now: Trash deletes at once with the tooltip "Uninstall" (`mcp_servers.rs:419-449`).
     Skills asks first.
   - Size: S.

Built as picked: the Needs sign-in / Signed in tags, Log Out and the Sign-in section, the shared
row's per-machine tooltip, the static-header rule with its confirmation, Client ID / Secret only
when needed, and the missing-variable warning.

## secrets

1. **The tool row shows while the card waits (seen).**
   - Decided (1 A): "The tool's row stays hidden while the card shows, as a question's does."
   - Now: "Asking for Cloudflare API token" sits above the card. `img/secrets-card.png`.
   - Fix: hide the request's row while its card is open. Size: S.
   - **Fixed (December 15):** neither the row nor the turn's live step shows while the card
     waits.

2. **The answered line is blue and hidden in the fold (seen).**
   - Decided (5 B): a green check, "Saved", "kept until …", and an outlined "Delete now".
   - Now: an accent check (blue) and a borderless Delete now, 30 px in
     (`secret_card/outcome.rs:44-87`). It also folds into "Worked for 25s" with the turn, so
     it's out of sight unless the fold is opened. `img/secrets-answered.png`.
   - Size: S.
   - **Fixed in part (December 15):** the Saved check is green. Still open: the outlined Delete
     now, and the line folding with the turn.

3. **Card details (seen).**
   - Decided: a 13 px medium title, "Open dash.cloudflare.com" as a 22 px button with the icon
     first, the address on one truncated line, and a one-line footer.
   - Now: a 14 regular title, a 28 px `ActionButton` with ↗ at the end, and a footer that may
     wrap (`secret_card.rs:395-409, 482-487, 520-524`). `img/secrets-card.png`.
   - Size: S.

Built as picked: the card frame with a lock, reason, Open and address, the masked field with
Show, Save securely inline, Decline, the privacy footer, and the outcome words.

## agentz-tools

No mismatches. Topics 7–9, 12 B and 13 were replaced by later rounds.
- Built as picked: the agentZ mark on its own tools, sentence rows with a dim 12 px result,
  spinner and failure states, opened rows in words, Open on rows that made something, folded
  runs, and Zed's subagent card.

## agent-control-everything

1. **The setup cards don't follow 4 B (seen).**
   - Decided:
     - Deny, Not now or Back at the left and the primary at the right.
     - An icon per "what it changes" line and a chat icon on "You asked".
     - An amber shield.
     - A green check on "You allowed it".
   - Now:
     - Both buttons sit at the right (`setup_card/kinds.rs:241-338`).
     - The lines are plain (`:67-69`).
     - The shield is Accent for every kind (`setup_card.rs:253`).
     - The outcome check is Muted (`:297-303`).
   - `img/agent-control-everything-confirm-card.png`,
     `img/agent-control-everything-allowed.png`.
   - Size: S (the icons per line are M: they're in the protocol).
   - **Fixed in part (December 15):** the shield is amber and "You allowed it" has a green
     check. Still open: the dismiss button at the left, and the icons per line.

2. **The cards' buttons come in two sizes (code).**
   - Now: Confirm uses Filled 22 px (`kinds.rs:243-263`). The login, MCP and pairing cards use
     28 px `ActionButton` (`:266-336`).
   - Fix: the thread-callouts 3 D Filled 22 px everywhere. Size: S.
   - **Fixed (December 15):** every setup card's buttons are the 22 px `Button`, the primary
     Filled.

3. **The Activity row shows ids, not names (seen).**
   - Decided (14 C): a subtitle "What agents changed in agentZ when you asked them, on all your
     machines.", the time in a left column, and the section "Changes made by agents".
   - Now: "make-skill pdf2 · mock · devin-box · now · you allowed it". That shows:
     - the agent's id (`mock`, not "Mock");
     - the server's hostname, not the machine's name in agentZ ("This Computer");
     - the time inline.
     
     The section is "What agents changed", with no subtitle
     (`settings_page/activity.rs:140, 153-168`).
   - `img/agent-control-everything-activity-row.png`.
   - Fix: map the agent id to its name and the machine to its label, and follow the mock's
     layout. Size: S.
   - **Fixed in part (December 15):** the row names the agent as its machine's registry does and
     the machine by its label in agentZ. Still open: the mock's subtitle, section title and time
     column.

4. **No "Waiting for you" on the tool row (code).**
   - Decided (1 C, 7 D): "Logging in Codex · Waiting for you" in amber while the card is open.
   - Now: `agent_view/tool_call.rs:147-155` knows only Denied and Stopped. Size: S.

5. **The login and MCP page cards (code).**
   - Now:
     - The login card has a Person icon and "The account X logs in on Y; agents never see the
       login." (`kinds.rs:24, 74-77`).
     - The MCP card has a lock, no "Show address ⌄", no note, and Cancel where "Not now" was
       decided (`kinds.rs:179-223`). It's unreachable anyway (mcp-auth 2).
   - Size: S.

Built as picked: the Confirm card's title, lines and "You asked:", Deny / Allow on Zed's keys,
"on <machine>", Try Again, the tool search and call sentences, and the Activity page in the nav.

---

## network-access

1. **Linux confirmations are an unthemed white box (seen).**
   - Decided: every round's mocks draw confirmations in the app's own dialogs.
   - Now: Restart Server… on This Computer opens a white card with black text and
     grey-bordered full-width buttons: GPUI's fallback (`crates/gpui/src/window/prompts.rs:108`,
     `.bg(white())`).
     - `window.prompt` has no platform prompt on Linux, and the app never calls
       `set_prompt_builder`.
     - 26 calls in `crates/app` do this, among them Machines' Restart, Update and Remove
       (`settings_page/machines_page.rs:28, 78, 456`), a project's Remove, the sidebar's thread
       menu, the diff panel and spaces.
   - `img/network-access-restart-prompt-linux.png`.
   - Fix: register a themed prompt builder once, as Zed's `ui_prompt` does. Size: M.
   - **Fixed (December 15):** `themed_prompt.rs` is the prompt builder where the platform has no
     alert (Linux, Windows, the web): `confirm_dialog`'s frame over a dimmed window, Enter for
     the first answer, Escape for Cancel, and nothing behind it takes clicks. macOS keeps its
     native alert.

2. **Raw backticks in Sharing and Machines (seen).**
   - Now:
     - "…with Pair a Device or \`agentz-server pair\`." (`settings_page/network_access.rs:228`)
     - "served by \`tailscale serve\`" (`network_access/tailscale.rs:80, 98`)
     - `machine_modal.rs:365, 461`
     - `boot_service.rs:52-53`
   - `img/network-access-sharing.png`.
   - Fix: render code spans in the buffer font, or drop the backticks. Size: S.
   - **Fixed (December 15):** the backticks are gone from those labels.

3. **Sharing's sections don't follow 4 B (seen).**
   - Decided (4 B): "Network access", then "Who can connect" with **Pair a Device…** (QR icon)
     in its heading, then "Devices with access".
   - Now:
     - "Connect to this machine", whose This network and Tailscale rows have empty controls
       (`network_access.rs:159-176`).
     - "Pair a device", whose only row, "Pair with a code", has no control and points at the
       heading's button.
     - The button uses a Link icon (`:199`).
   - Fix: the mock's sections, drop the redundant row, and a QR icon. Size: S–M.

4. **Tailscale names the host as the login on a tagged machine (seen).**
   - Now: on devin-linux (tag:fleet), "Devices signed in to Tailscale as
     devin-linux.tail7f203f.ts.net connect automatically", then "Signed in as
     devin-linux.tail7f203f.ts.net · devin-linux.tail7f203f.ts.net". Tailscale reports a
     tagged node's own name as its LoginName (`network_access/tailscale.rs:18-51`).
   - The login is said twice even when it's right (6 A wants one line).
   - Fix: treat a tagged node as "Tagged device (tag:fleet)", and keep one sentence. Size: S.

5. **Found lists servers you can't tell apart (seen).**
   - Now: four "devin-box · This network 172.16.255.2 · agentZ 0.6.4" rows, the same text for
     different servers on one host (different ports).
   - The note under the list says "on your tailnet when Tailscale runs on this Mac" on Linux
     (`settings_page/machine_routes.rs:172-175`).
   - `img/network-access-machines-found.png`.
   - Fix: add the port (or data folder) when names and addresses collide, and use the local
     machine's name in the note. Size: S.

6. **Machines rows are shorter than other rows (code).**
   - Now: `py_2p5` and `gap_3` (`machines_page.rs:379-381`, `machine_routes.rs:194-196`)
     against `py_3` elsewhere.
   - Also: This Computer's row has a cloud icon, while its status line has a laptop icon.
   - Size: S.

7. **The route mark is missing on the thread's machine chip (code).**
   - Decided (5 C).
   - Now: `agent_view/composer.rs:477-497`. Size: S.

8. **The pairing code is smaller than the mock (code).**
   - Decided: 20 px, letter-spaced.
   - Now: `LabelSize::Large` (`network_access.rs:288-290`). Size: S.

Built as picked: routes on the row with all routes on hover, Found with Add, Pair a Device with
code, link and QR, link pasting, `agentz-server pair` / `devices`, and Devices with access.
The Sharing switches were removed on purpose (dc3c727b).

## standalone-server

1. **Add Machine's tabs and footer (seen).**
   - Now:
     - The title is 14 regular, while the import dialog's is semibold.
     - The tabs read "SSH / Pair (Tailscale / LAN)" in a Filled `ToggleButtonGroup` wrapped in
       a second border (`machine_modal.rs:386-401`).
     - On the SSH tab the footer says "…or paste a pairing link above", but there's no such
       field on that tab.
     - The hint names `pair --tailscale`, which no longer needs a flag (`:365, 461`).
   - `img/standalone-server-add-machine.png`.
   - Fix: semibold title, "SSH" / "Pair", one border, and the footer sentence on the Pair tab
     only. Size: S.

2. **Edit on a paired machine shows a dead Keep running switch (code).**
   - Now: the switch shows for any saved machine, but `change_keep_running` returns when the
     target is empty (`machine_modal.rs:161-167, 194-195`). The dialog also shows an empty "SSH
     target" field.
   - Fix: hide the switch without a target, or give paired machines a name-only edit. Size: S.

3. **The Edit dialog doesn't match 9 A (code).**
   - Decided: titled with the machine's name, the field "SSH address", the row title at full
     size.
   - Now: "Edit Machine" (`:437-441`), "SSH target" (`:477`), Small row title (`:217`).
   - Size: S.

4. **The CLI's `status` output differs from the 4 B mock (code).**
   - Decided: a "running for 3 days" header, then Version / Binary / Running / Apps / Service /
     Log, with `~` paths.
   - Now: `crates/agentz_server/src/status.rs:208-247`.
   - `pair` still says "(Settings › Sharing)" for switches that are gone
     (`pair_command.rs:85`).
   - Size: S–M.

Built as picked: the "Runs <path> <version>" warning, General › Server › Keep running with its
status line, "SSH root@proton · Service · Connected", and the CLI's `install`, `service` and
`uninstall`.

## windows (code only)

1. **Paths mix separators on Windows.** `~/{}` gives `~/projects\storefront`
   (`project_switcher.rs:512`, `settings_page/machines_page.rs:598`, `updates/install.rs:90`).
   Decided (13 A): `~\projects\storefront`. Size: S.
2. **Agents without a build for the platform are hidden.** Decided (12 A): shown as "No
   Windows build", not installable. Now: filtered out (`settings_page/agents_list.rs:296-297`).
   Size: S.
3. **Keep running says "service" on Windows.** It's a Run entry there. Now: "Running as a
   service" and "Installing the service…" (`boot_service.rs:69`, `keep_running.rs:109-110`).
   Size: S.
4. **No size estimate for a full-copy pasture.** Decided (14 A): "Full copy, about 1.2 GB".
   Now: "as big as the project" (`worktree_modal.rs:326-329`); progress.md lists it as not
   built. Size: M.

Built as picked: the 46 px caption buttons and Snap areas, the Linux frame buttons by the
desktop's layout, no menu, Alt-F4 / Ctrl-Q, the restart-to-update dialog, and General ›
Terminals › Shell.

---

## Outside my rounds, seen in passing

- **Smart quotes in user messages.** The user's own message bubbles turn straight quotes into
  curly ones, so JSON typed in a prompt shows as `{“label”:…}` (`img/secrets-card.png`).
- **A stray "=" mark.** A "=" glyph shows in the thread's left gutter beside the turn
  (`img/secrets-card.png`, x≈309).
- **The thread panel's "Local" row.** Its "Local" label is centered while the other rows are
  left-aligned (`img/usage-panel-2-popover.png` shows the panel).

---

## Top 15 fixes across these rounds

1. **Settings nav rows squeezed to 25 px:** `flex_none` on nav items so the list scrolls
   (settings-3; `settings_page/nav.rs:294`). S.
   **Fixed (December 15).**
2. **Linux confirmations are an unthemed white box:** a themed prompt builder for all 26
   `window.prompt` calls (network-access, settings-projects; `machines_page.rs:28`). M.
   **Fixed (December 15).**
3. **Usage bars drawn three ways:** one healthy color and track from the panel's meters in the
   sheet, timeline and Settings' Account tab (usage-3 / usage-panel-2;
   `usage_limits/model_limits.rs:207`, `usage_limits.rs:361`). S.
   **Fixed (December 15).**
4. **10 px text across Settings:** sweep `XSmall` to `Small`. It's in Storage details, account
   table heads and plan lines, login method descriptions, Import from Agents, GitHub hints,
   skill update and conflict lines, MCP notes and the network exit description (settings-3
   scale). M.
5. **Add from GitHub fails on `anthropics/skills`** with "git printed more than it could
   need": raise the limit, and word the error plainly (skills-sharing;
   `agentz_server/src/skills/github.rs:127`). S–M.
   **Fixed in part (December 15):** the listing works; the error's wording is unchanged.
6. **Importing an agent's skill shows a "keeps that one" warning at once:** no warning when the
   agent's copy is the import's source (skills-sharing 1 C; `settings_page/skills.rs:579`). M.
   **Fixed (December 15).**
7. **One account card, four text schemes:** one `card_row` at 14/12 for Network exit, Limit,
   Synced to and Copy settings (accounts / account-sync; `network_exit.rs:145`,
   `account_limits.rs:242`, `account_sync.rs:158`). M.
8. **Raw backticks in Sharing, Machines and Keep running labels:** a code span or none
   (network-access; `network_access.rs:228`, `tailscale.rs:80`). S.
   **Fixed (December 15):** dropped.
9. **Sentences as section titles on Skills and MCP, and "No global skills installed.":** short
   titles, a muted note and one empty pattern (skills-sharing, mcp-auth; `skills.rs:112`,
   `mcp_servers.rs:163`). S.
10. **Setup cards:** dismiss at the left, amber shield, green "You allowed it", one 22 px button
    size (agent-control-everything; `setup_card/kinds.rs:241`, `setup_card.rs:253, 297`). S.
    **Fixed in part (December 15):** the colors and the one button size; the dismiss button is
    still at the right.
11. **The made-skill notice is a blue ⓘ Callout strip:** the neutral rounded card with a book
    icon (skills-sharing 2 B; `agent_view/notices.rs:403`). S.
    **Fixed (December 15).**
12. **Storage looks unlike the rest of Settings:** section-style group headings, 16 px row
    insets and 12 px details (storage; `settings_page/storage.rs:436, 478, 496`). S.
13. **The Activity row shows `mock` and `devin-box`:** the agent's name and the machine's label,
    plus the mock's title and subtitle (agent-control-everything;
    `settings_page/activity.rs:153`). S.
    **Fixed in part (December 15):** the names; the mock's title and subtitle are still open.
14. **The secret card's tool row shows while it waits:** hide it, as decided (secrets 1 A).
    Also a green Saved check and an outlined Delete now (`secret_card/outcome.rs:44`). S.
    **Fixed in part (December 15):** the row is hidden and the Saved check is green; Delete now
    is still borderless.
15. **"Use shared settings" sits mid-section, and no "Set on" for General, Threads, Subthreads
    or Artifacts:** a first-row switch and the notes (settings-2 2 B/C; `general.rs:56, 169`). M.

Next in line:
- the timeline's coming bars cut at the card's edge (S)
- the sign-in dialog's layout (S)
- Sharing's section structure and the Tailscale "signed in as <host>" line (S)
- the MCP sign-in dialog's always-paste flow (M)
- the empty Stats chart (S)
- the agent page's repeated 18 px title (S)
