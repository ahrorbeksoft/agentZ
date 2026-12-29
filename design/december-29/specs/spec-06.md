# 6. Settings (settles w5-10, w5-41, w5-19, w8-30's layout, w5-27, w5-43; goes with w6-10, w5-37, w1-44)

Picture: `img/06-settings.png`, drawn by `r6.js` (parts in `s67.js`). "Today" is the released 0.8.3 at 2x. Five separate yes/no items; each can be
built alone. Main buttons and switches follow topic 2 (`spec-02.md`); the picture draws topic 2 A. 6d's picture keeps today's descriptions, so it
asks about the fold alone; with a yes to 6e they change too. All paths under `crates/app/src/`.

## 6a. One button at the end of a row (w5-10)

One helper in `settings_page/rows.rs`: `row_button(id, label) -> ActionButton` = `ActionButton::new(id, label)` with `ActionStyle::Outline`,
`ActionSize::Default`: 28 px high, 11 px side padding, radius 6, 13 px text, `element_background` fill, no border. No start icon. States: pointed at
`element_hover`, pressed `element_active`, can't be used: topic 2's disabled look (fill `element_disabled`, 1 px `border`, `text_disabled`, no
pointer). While it works the label says so with "…" ("Cleaning…", "Checking…", "Syncing…", "Installing…") and it is disabled.

- **Needs w6-10 first** (`element.background` = text at 8%, hover 11%, active 14% in `assets/themes/src/curated.py`): without it the button has no shape on
  Warm Paper and Clean Light (1.02:1). The picture shows it with that fix.
- **`ActionButton` lacks two things `ui::Button` does here, add them:** `.tooltip(..)`, which must also show while it's disabled ("An agent is running on
  it. …", a failed Retry's reason), and `cx.stop_propagation()` in its click, as `ButtonLike` (`button_like.rs` 901): an installed agent's row opens on a click,
  so without it Update there would open the agent's page too.
- **Red words** (`status.error`, normal weight, same gray fill) only where what the click deletes doesn't come back: Remove Project / Remove… (a project and its
  threads), Remove… of a worktree or pasture (plain today). Needs a small `ActionButton::label_color`; not `ActionStyle::Danger`, which is the filled red of a
  confirm. Storage's Delete (Node.js) and Clear stay plain, since both are fetched again when needed, as do Uninstall, Log Out, Sign Out, Revoke, End and a
  failed Retry (red words today). The confirms behind them are topic 2's.
- **An icon stays only when it says where the click goes**: Open ↗ (`end_icon` ArrowUpRight, 14 px). Gone: the trash on Remove Project, the download on
  Install, the + on Create a Skill and on a found machine's Add. A failed Retry keeps its reason in the tooltip.
- Two buttons side by side: 8 px apart, both gray (Create Account, Sign In; Choose Icon, Choose File, Reset; Update, Uninstall). No blue one in a row.

Where (file:line at 851e07b1), today's look → `row_button`:
`updates.rs` 51 Check Now · `user_account.rs` 57, 66 Create Account, Sign In; 113, 123, 133 Merge (Recommended), Use Cloud, Keep Local; 190, 199 Change
Password…, Sign Out; 346 End · `project_page.rs` 420 Remove…, 567, 576, 586 Choose Icon, Choose File, Reset, 607 Remove Project ·
`storage/build_output.rs` 39 · `storage/cleanup.rs` 164 · `storage/groups.rs` 328 Delete, 405 Clear · `dictation.rs` 139 · `dictation/cleanup.rs` 474 Try
It · `dictation/fn_key.rs` 38 · `dictation/languages.rs` 149 Retry, 312 Download · 38 MB / Select · `permissions.rs` 182 · `skills.rs` 210, 383 Open ↗, 362
Update, 566 Create a Skill · `agents_list.rs` 243 Update, 451–493 Install, Installing…, Update, Uninstall, Retry, 566 Retry ·
`agent_defaults/fusion.rs` 275 Forget (blue words today) · `network_access.rs` 442 and `network_access/machines_using.rs` 194 Revoke · `machine_routes.rs` 245 Add ·
`agent_page.rs` 238 Update, `mcp_servers/sign_in.rs` 557 Authenticate (both Primary today). Already right, only move to the helper: `panels.rs` 102, `agent_threads.rs`
154, 379, 472, `account_sync.rs` 259, 326, `mcp_servers/sign_in.rs` 184, 212, 301, 462, 517; `agent_threads.rs` 449 Open is Ghost today → gray.

Not row buttons, leave: what sits beside a section's title (Add Agent, Add Account, Add Server, Add Variable, Add Term, Hide Deprecated, Pair a Device…, Check All, Update All, and on the Account page
Sync Now and Refresh with their turning arrow: 12 px, muted),
icon buttons, selects, steppers, blue text links in a sentence (`activity.rs` 313, `sharing.rs` 431), a card's or form's foot (`account_card.rs`,
`accounts_tab.rs`, `custom_agent.rs`, `mcp_servers/form.rs`), the route list's small
rows and foot (`machine_routes/list.rs`), Get Tailscale ↗ under its sentence (`network_access/tailscale.rs` 167), and the two answers in a skill's 10 px
conflict line (`skills/conflicts.rs` 65, 90).

Row heights: rows with a one-line title keep about 48 px: `languages.rs` rows take `py(px(9.))` instead of `py_3`; Storage's cache rows `py(px(6.))`. All others
don't change (a 28 px button is lower than their two lines).
Phone: rows whose button is drawn with a touch size today keep it (44 px); others take `ActionSize::Touch` there.
Must not break: every `debug_selector`, tooltip and disabled reason ("An agent is running on it. …"); the confirms behind the red ones.
Changes an earlier pick: none. Extends consistency 8 and 12 (28 px, 13 px) to Settings' rows.

## 6b. Agents to install, as a list (w5-41)

`settings_page/agents_list.rs`, the registry page (`render_registry_card` and its list, ~380–520).

- **One frame**, as `render_rows`: 1 px `border`, radius 8 (`rounded_lg`), `panel_background`, a 1 px `border` line between rows, no space between, no fill of
  their own. It stays a `uniform_list`, so the frame is drawn by the rows: every row left and right border; the first also top border and top corners, the last
  bottom corners. `uniform_list` gives every row the first one's height, so all are 63 px: 62 and the line over it (`border_t_1`); the last draws its bottom line
  inside that height. The `pb_2` between cards goes.
- **A row**: `px_4 py_2p5`, gap 12, as `render_installed_agent`. Tile 32 px as today. Name 14 px and version 12 px muted on one line, 8 px apart; description 12 px muted, one line, truncated.
  At the right the links (14 px icons in 22 px buttons, muted), 8 px, then the button (6a): Install; Installing… (disabled); Update and Uninstall, 8 px apart;
  Uninstall; Retry with the reason as tooltip. Same as the Installed rows one page back, so `render_agent_tile` and the padding are shared.
- **Above it**: the search field 28 px high (`field_frame`; it's 32), 13 px text, and All | Installed | Not Installed at topic 2's size (28 px with its frame, 12 px
  text; 32 px and 14 px today), 8 px between, 12 px under. "No agents match your search." and the loading and failed lines sit in the same frame, as
  a row, with Retry as a gray button.
- Keep: opening scroll position on a filter change, the scrollbar at the window's edge, the search, `registry-card-…`, `registry-install-…` selectors.

Changes: it no longer looks like Zed's registry page (68 px cards, `elevated_surface` at half strength), which it copied.

## 6c. Create Skill looks like the other forms (w5-19)

`settings_page/skills/form.rs` `render_skill_form`. One `render_section("Skill", rows)` in place of "Front-matter", the divider and "Skill Content":

| Row | Layout | Description | Field |
|---|---|---|---|
| Name | `render_row`, field at the right | Required. What you and agents call it. | 320 px (`max_w_full`, w7-10), 28 px high, placeholder "my-new-skill" |
| Description | `render_stacked_row`, field under the words | Required. Tells an agent when to use the skill. | full width, at least 28 px, `TextInput::wrapping(6)`: grows to 6 rows, then scrolls; no line breaks |
| Instructions | `render_stacked_row` | Required. What the agent reads when it uses the skill. | full width, today's body box: at least 160 px, up to `BODY_MAX_LINES` |

- Foot, as `mcp_servers/form.rs` ~350: right-aligned, 8 px apart, Cancel (`Ghost`, `skill-cancel`, calls `close_skill_form`) and Save (`Primary`, "Save", "Saving…"; it said
  Save Skill).
- **A mistake** shows under its own field, 5 px below: the red × in a circle, 12 px (`render_failed_icon`), and the words, 12 px `error`; the field's border is `error`.
  The field and its line are the row's control, so the row grows by 8 px. The form has its own short
  words, with a period: "Use only lowercase letters, numbers and hyphens.", "Don't start or end with a hyphen.", "At most 64 characters.", "At most 1024
  characters."; empty: "Give it a name." / "Say when to use it." / "Write what the agent should do." `validate_name` and `validate_description`
  (`agentz_protocol/src/skills.rs` 165–195) return an enum the form words; the server keeps today's sentences for agents. A failed save (`save_error`) stays as a line over
  the foot, as the other forms' error.
- Phone: `render_row` already puts a field that doesn't fit under its words.
- Keep: Tab through the three fields, Enter for a new line in the body (`SKILL_BODY_KEY_CONTEXT`), Escape (back to the list, w5-4), checks while typing, Shared or machine scope.

Also in the MCP and Custom Agent forms: what the app checks itself (`Server name / Command / URL is required.`, `Duplicate environment variable …`:
`mcp_servers/form.rs` 212 and 256, `custom_agent.rs` 86 and 100) goes under its field the same way; what the server answers stays over the foot.

Changes: the form was Zed's skill creator with its words.

## 6d. Dictation's languages fold away (w5-27)

`settings_page/dictation/languages.rs` `render_dictation_languages`. Order unchanged: Languages (Auto-Detect) · Your languages (when there are any) · **All
languages** · Dictation · Vocabulary · Clean-up · Permission.

- All languages is one group with no section title over it: first row `px_4 py_3`, `fold_arrow(is_open)` (12 px, muted) 10 px before the words, title "All languages" 14 px,
  description "Pick the ones you speak. 59 to choose from, 30 to 39 MB each." (count and sizes computed from `others` and `pack.file.size`; "Select" ones still count). The whole row is the button.
- Open: the description adds "The first also brings 6.5 MB they all share." (today the note under the list; drop it once a pack is here), and the rows follow in
  the same frame, their names in line with the title (38 px in), 48 px high, with 6a's button "Download · 38 MB" or "Select".
- Closed when the page opens; open or closed is kept while Settings is open (a `bool` on the page), not saved. **While the search is on it is open**, so "Hungarian" finds
  its row: build the rows whenever `cx.has_global::<SearchScope>()`.
- A language just added moves up to Your languages with its progress bar, as today; the list stays open.
- Tests: opened, the 59 rows and their selectors `dictation-add-{code}` are there; closed they aren't; a search for a language finds it.

Changes: dictation-2 6 A drew the whole list open. Its order (5 A, languages first) stays.

## 6e. Descriptions in one plain voice (w5-43)

The rule, to go in `rows.rs` over `render_row_description`: one or two short sentences in everyday words; say what the setting does, or what happens when it's on; never
"Whether to …"; no code names, no "surface", "render", "vault"; ends with a period. Titles and values don't change, except where said.

| Where | Now | New |
|---|---|---|
| appearance 286 Accent color | Personalize active indicators and buttons without changing surface contrast. | The color of buttons, links and what is selected. |
| appearance 344 Reduce motion | Whether to reduce non-essential motion, such as loading spinners, by rendering them in a static state. | Keeps spinners and other moving parts still. |
| appearance 252/254 Mode | Follow macOS / the system, or always use the light or dark surface. | Light, dark, or the same as macOS / your system. |
| appearance 31 Text size | The size of every text in agentZ, code and terminals in step. … | The size of all text, code and terminals too. {larger} and {smaller} change it, {reset} resets it. |
| languages 40 Auto-Detect on | Hears which of your languages you speak, and the browser's or keyboard's. | Tells which of your languages you are speaking. |
| languages 42 Auto-Detect off | Only the ticked languages are heard; with one, every dictation is in it. | Only the languages you ticked are recognized. |
| dictation 356 When I finish | Keep the transcript in the composer to read and edit, or send it as soon as the final words are in. | Keep the text in the message box to read and edit, or send it right away. |
| dictation 376 Tones | A soft rising tone when voice input starts listening and a falling one when it finishes; none when it is cancelled. | A soft tone when it starts listening, and another when it stops. |
| dictation 447 Microphone (Mac) | Automatic follows the system input, avoiding a Bluetooth microphone when another input is there. | Automatic uses the system's input, but not a Bluetooth microphone if there is another. |
| cleanup 108 note | Shorter dictations go in as heard. While it works the words stay dimmed; … | Short ones go in as heard. The words are dimmed while it works; Skip or Escape keeps them as heard, ⌘Z brings them back. |
| general 510 Use modifier to send | Whether to always use cmd-enter (or ctrl-enter on Linux or Windows) to send messages. | Enter starts a new line, and Cmd+Enter (Ctrl+Enter elsewhere) sends. |
| general 530 Show thinking | Whether the agent's thoughts show in threads, each as a row that opens to it. | Shows the agent's thoughts in threads, each as a row you can open. |
| general 550 Group working threads | Whether the sidebar groups the threads whose agents are working under Working. … | Puts threads that are working together under Working. Pinned ones, and ones waiting for you, stay where they are. |
| general 732 Usage shown in the composer | The window of an account's limits the composer's gauge and its agent picker show. … | Which limit the gauge by the message box shows. If another one is used up, that one shows. |
| general 356 Agents use their own subagents | On, an agent may use its own subagents (Claude's Agent, …) … | An agent may split work among its own subagents. When you ask for a subthread or background work, it's always an agentZ subthread. |
| general 385 Continue threads after restarts | When a server restarts (an update, a crash, a reboot), the turns it cut short go on by themselves. … | After an update, a crash or a reboot, agents go on where they were cut off. Threads you stopped, archived or snoozed don't. |
| general 422 Approve everything in Bypass permissions | Claude still asks in that mode where your own “ask” rules … | In Bypass permissions Claude still asks about some things, and so does Codex in Full access. On, those are allowed too. Questions and plans still come to you, and dangerous deletes are still refused. |
| general 455 ACP v2 | Asks agents for the draft ACP v2 before v1. … | Tries the new version of the protocol agents speak. Most agents don't support it well yet. Applies to agents started after you change it. |
| general 489 Suggest next prompt | Show a predicted next message in the empty composer after a turn. … | Suggests your next message once an agent is done; Tab takes it. Only Claude Agent does this, and each one uses a little of your plan. Applies to agents started after you change it. |
| general 102 Privacy mode | Blurs email addresses across the app. Click any email to reveal or hide it; tooltips show masked addresses. | Blurs email addresses. Click one to show or hide it. |
| general 631 Auto-archive | Archives a thread nobody has used for this long, going by its last activity. … | Archives threads not used for this long. Pinned, working, waiting and open ones stay. |
| general 808 / 856 | Checkouts of one repository, on this machine or others, share one entry in the projects list. / Combined projects named by their repository show it as owner/repo. | Copies of one repository, on any machine, show as one project. / Shows owner/repo instead of only the repository's name. |
| panels 42 Thread panel | Docked at the thread's right, or a card over the conversation's top right. The header's details button shows and hides it either way. | Fixed at the right of the thread, or a card over it. The button in the thread's header shows and hides it. |
| panels 82 Panel widths | Whose widths the thread panel and Changes keep when you drag their edges: … | Each thread keeps its own widths, or all threads share one. Kept on this device. |
| panels 97 Reset layout | Puts the sidebar, the thread panel and the side panel back to their default sizes, for every thread. | Puts all panels back to their normal sizes, in every thread. |
| notifications 195 Volume | How loud agentZ's sounds play. Letting go plays the finished sound. | How loud agentZ's sounds are. |
| notifications 142 / 73 | When to play a sound as an agent finishes its turn, and a soft click as it waits on background work. / When to play a sound as an agent asks for a permission or an answer. | When an agent is done. A soft click means it waits for background work. / When an agent needs a yes or an answer from you. |
| artifacts 90 / 56 | When a page an agent publishes opens by itself. Otherwise its card's Open does it. / Given to agents as defaults for their designs; they may change them for a project. | When a page an agent made opens by itself. You can always open it from its card. / What agents start from when they design something. A project can have its own. |
| storage/build_output 29; storage/cleanup 429, 444, 459 | Deletes target, .build, DerivedData and .turbo … / Removes worktrees and pastures whose branch is merged … / … with no commits beyond the default branch and no changes. | Keep, but start with the plain part: "Deletes what builds left behind (target, .build, DerivedData, .turbo) in every pasture. {} now." |
| user_account 46 | Sign in to sync your saved machines, Tailscale routes, encrypted device tokens, and preferences across every Mac, Linux box, and browser. | Your machines and settings on every device, encrypted before they leave this one. |
| user_account title, 180, 410–429 | End-to-end encrypted cloud sync · encrypted vault · Uploading and merging encrypted changes … | Sync · {host} · "Syncing…", "Synced {}", "Sign in again to go on syncing." |
| activity 270 and its switches | Agents ask in a card before these changes. On, they make them without asking, on every machine; … Titles "Uninstall", "Delete the skill" over `agentz_agent_uninstall` | Agents ask before these. On, they don't, on every machine. A change sent to another machine always asks. Titles say what they allow: "Uninstall an agent", "Delete a skill", "Remove an account"; the tool's name goes to the tooltip. |
| mcp_servers/form 296–337, custom_agent 172–256 | A unique name used to identify this MCP server. / The base URL of the remote MCP server. / Path to the executable that launches … / Space-separated arguments passed to the command. / … variables provided to the server process. | Required. What you call it. / Required. The server's address. / Required. The program to run. / What to pass to it, with spaces between. / Variables it gets when it starts. ${NAME} takes the machine's own. |

Anything not listed and already plain stays (Thread order, Generate thread titles, Subthreads at once, Shortcut, Sharing's and Machines' lines). The summaries under Use
shared settings are w5-12's. Settings' search matches descriptions, so keep the nouns people search for ("spinners", "terminals", "Bluetooth", "Ctrl+Enter");
`settings_page/tests/search.rs` and the pages' tests assert some of the old sentences: change them with the words. `docs/architecture.md` quotes a few.

Changes: AGENTS.md says to copy Zed's wording; Settings' descriptions stop doing that (the user's word if they say yes; add it to AGENTS.md's Zed line).
