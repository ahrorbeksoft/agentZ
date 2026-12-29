# 3. Logging in to an agent (settles w1-22, w1-35, w1-47, w1-49, w2-42)

Pictures, both drawn by `r3.js`: `img/03-agent-login.png` (the question: A or B) and `img/03b-agent-login-steps.png` (the steps and the small
things, the same in both). "Today" is the released 0.8.3 at 2x with the mock agent offering what Codex 2.18.0 and Claude Agent 0.120.1 really
offer; in the composer's picture the mock's model name is covered with "Codex". Buttons are topic 2 A's; if another is picked there, they follow it.

Code: `crates/app/src/agent_login.rs`, `agent_login/{layouts,steps,login_dialog,paste_back}.rs`, `settings_page/{account_dialog,account_card}.rs`,
`agent_view/notices.rs` (`render_login_notice`), `setup_card.rs`, `settings_page/network_access.rs`, `controls.rs` (`code_boxes`).

## The frame (A and B, every step)

- 440 px wide, `.w_full().max_w(CARD_WIDTH)`, in a thread (`.w(CARD_WIDTH)` today: a window under 440 px cuts it at both sides) and in both dialogs (`ADD_ACCOUNT_DIALOG_WIDTH` goes from 480 to 440), 20 px padding, 14 px between parts, `CARD_CORNER_RADIUS` 12
  (the thread's card has 10), `border`, `elevated_surface_background`; a shadow only in a dialog.
- **Head:** the agent's logo, 20 px, no tile, on the title's line, 9 px before it. Title 15 px semibold: "Log in to Codex", "Add a Codex account",
  "Account added". Under it, from the left edge, one 12 px muted line: what the agent said, else the account it's for, else "Every thread with
  Codex shares the login." (login 3 B stays). In Add Account: "Each account has its own login, sessions and history."
- **During a step** that line is the way's name ("ChatGPT with a code"); for a key or a gateway, whose fields have labels, its description. It
  replaces `render_method_heading`.
- **Foot** (`dialog_footer`: a line on top, 12 × 20 px): only in a step or a dialog. **Back** at the left with a small ‹ (14 px, muted; `ActionButton` gets a `start_icon`, which Copy Code uses too); **Cancel** and the main button at
  the right. Back goes to the ways. Cancel is only in a dialog, where it closes it (and removes an account not logged in yet).
  In a thread's card, in Settings' account card and in a card an agent raised, `login-cancel` goes, since it did what Back does. Settings' own
  Cancel at the top of a new account's card stays. Escape as today.
- **On a phone:** the thread's card fills the width less its margins; the dialogs are bottom sheets as today, title 17 px, rows 56 px, buttons and fields
  44 px, Back and Cancel sharing the foot's row.

## The ways: words and icons

A small table by method id, for the agents agentZ knows, since their own descriptions repeat the name ("Use ChatGPT to authenticate"). Any other
method keeps its agent's own name and description, with an icon by kind. The agent's own description stays as the row's tooltip.

| Agent, method id | Main button (A) | Row | Line | Icon |
|---|---|---|---|---|
| Codex `chat-gpt` | Log in with ChatGPT | ChatGPT | Opens your browser | `ToolWeb` |
| Codex `chat-gpt-device-code` | Log in with ChatGPT | ChatGPT with a code | Enter a short code on any device | `Hash` |
| Codex `api-key` | | API key | Pay per use with your OpenAI key | `Key` |
| Claude Agent `claude-ai-login`, `claude-login` | Log in with Claude | Claude subscription | Opens your browser | `ToolWeb` |
| Claude Agent `console-login` | | Anthropic Console | Pay per use, billed by Anthropic | `Coins` |
| both `gateway` | | Custom model gateway | Your own address for the models | `Server` |
| Antigravity `oauth-personal` | Log in with Google | Google | Opens your browser | `ToolWeb` |
| Antigravity, Gemini Enterprise | | Gemini Enterprise | Your company's Google Cloud | `Cloud` |
| Devin `devin-browser` | Log in with your browser | Browser | Opens your browser | `ToolWeb` |
| any other | the method's name | its name | its description | browser `ToolWeb`, terminal `Terminal`, key `Key` (was `Lock`), gateway `Server` |

Check Antigravity's second id in its `initialize` before building: it isn't in our code. Icons missing from `IconName` have their file in `assets/icons` already.

**The usual way** (A's button, B's first row): the first of the table's main ones the agent offers (Codex lists its API key first, and leaves out
`chat-gpt` where there's no browser, so the code way is the usual one there). For an agent not in the table: the first that asks for nothing and
isn't a terminal, else the first terminal one, else the first.

## A. The usual way first (my pick)

- The main button, 36 px high, full width, radius 8, 14 px semibold (a new `ActionSize::Wide`), then its line under it, 12 px muted, centered, 7 px below.
  No line where the button already says it (Devin).
- **Other ways:** a 32 px line, 13 px muted, with › at the right, ⌄ when open (`fold_arrow`, consistency 5). It opens under
  itself; the card grows. Enter and Space work on it. Closed at first; it stays open when Back brings the user from one of those ways.
- The rows in it: 50 px each, 2 px apart; icon 15 px in a 28 px tile (radius 7, `element_background`, `border`), name 14 px, line 12 px on one line cut
  with …, › 14 px. The whole row lights up in `element_hover`, 10 px past the text at both sides.
- Hidden for an agent with one way. "Logged in another way? Check Again" (agents with a terminal way) is the last line under Other ways.
- Add Account: then a line and Copy settings from: name 14 px, "Its settings, but not its login" 12 px, the account's menu at the right. Today's
  long explanation becomes the row's tooltip.
- **In Settings** (`render_rows`, an account not logged in yet; not drawn): the card keeps its own head (its name, "Choose how Codex logs in…", its
  Cancel) and its line. Under it, with 16 px padding: the same button, its line and Other ways, as wide as the card; no logo or title again. In B, the
  rows. A step there has the way's name in the head's gray line's place, and the foot with Back.
- **Changes** login 2 A ("None is filled") and its rows, which are now behind Other ways. Keeps login 1 A, 3 B, 4 A (Back only) and 6 A.

## B. Every way as an even row

A's rows, all in view under the head, the usual way first, none solid; Check Again under them; the rest as A. Keeps login 2 A.

## The steps (A and B)

- **A code:** "Enter this code at **auth.openai.com**" 13 px, centered; `code_boxes` as it is (30 × 38 px, 18 px code font); then a row of 36 px
  buttons: Copy Code (`Outline`, copy icon, turns into Copied with a check) and Open auth.openai.com ↗ (main, fills the row). "Waiting for you to
  finish…" with the ring, 12 px.
- **The browser:** "Finish in your browser" 14 px, "Codex opened auth.openai.com. This updates by itself once you're done." 13 px muted, at most
  300 px wide. Copy Link and Open Again, both `Outline`, sharing the row. Where the page has to be opened here (`must_open`): "Continue in your browser",
  the agent's own message, Copy Link and Open <host> as the main one. The paste-back field (`render_paste_address`) stays under the row, full width.
- **A terminal:** 240 px high, full width, radius 7. Once the command shows a page: Copy Link and Open claude.ai ↗ (main until it's opened, then Open
  Again in `Outline`). Then "Finish in the terminal. Claude Agent starts again once it's done." and the paste-back field.
- **An API key:** label, 28 px masked field in the code font with the eye, "Codex keeps the key. agentZ doesn't store it." Log In in the foot, gray
  until something is typed; Enter logs in. **A gateway** (not drawn): the same with Base URL and Headers (name, value, ×, + Add Header).
- **A failure:** the red × in a circle 18 px, "Couldn't log in" 14 px, the reason 13 px muted, once; Retry as the 36 px main button; Back. In
  `account_card.rs` the line at the top says "Choose how Codex logs in…" while the step shows its failure, so it's no longer written twice (w1-35).
- **Done:** a thread's card goes. The thread's dialog: a green check, "Logged in as maya@hey.com", Done. Add Account: "Account added", the
  account with its plan and limits as today, "You can rename it from its ⋯ menu." (and whose settings it copied), Done.
- Starting, reading the account, already added, couldn't start, couldn't read: today's words in this frame.

## Over the composer (w2-42)

`render_login_notice` gets one button, "Log In" (gray and 22 px, as every notice's, consistency 4), which opens the login dialog on the ways instead of
a button for each one. Changes agent-input 9 A; it is what login 1 C drew first. `login-notice-method-*` go; `a_notices_buttons_go_under_a_title_they_dont_fit_beside` needs other buttons.

## A pairing code (w1-47)

`settings_page/network_access.rs` 285: `code_boxes(&offer.spaced_code(), cx)` in place of the label, its copy button 10 px after it, as the pairing
card in a thread has. Changes network-access 10 A's plain digits.

## Capitals (w1-49)

Titles and field labels as in a sentence, names kept; buttons, menus and nav with capitals. Titles: "Sign in to agentZ", "Create your account", "Change
password", "Combine local and cloud setup" (`user_account_modal.rs` 396, 466 to 474), "Add machine", "Edit machine" (`machine_modal.rs`). Labels: "Invite code",
"Confirm password", "New password", "API key". The button "Update Password" becomes "Change Password". "Server Name" stays (accounts 19 A).

## Must not break

`login-method-<id>`, `login-back`, `login-submit`, `login-try-again`, `login-step-page`, `login-paste-address` and the dialogs' selectors, which tests use;
keys and headers forgotten when leaving a step; Back and Cancel stopping a login under way; the forwards and the callback listener; focus back on the
dialog after Back, so Escape still closes it; Tab through the button, Other ways and the rows. What an agent raises as its own card in Add Account
(`elicitations`) stays under the step.
