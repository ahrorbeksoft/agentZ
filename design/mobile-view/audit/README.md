# UI audit, December 14, 2026

What I found using agentZ as a user would, before fixing anything. Builds: the web app at
`https://agent.1lc.uz` (0.6.4) paired with a scratch `agentz-server` on Linux and the mock
agent, and the native Linux app (`target/debug`, at `1bd9e940`) under Xvfb. Phone means
Chrome's device emulation (390 × 660, touch, Android user agent); desktop widths are a real
Chrome window. No real phone was used, so the software keyboard itself was never on screen.

Screenshots are in `img/`.

## Reported by the user

### 1. Sign In doesn't fit a phone

The account dialog (Sign In, Create Account, Change Password) is 32 rem (512 px) wide in
every layout (`user_account_modal.rs`, lines 360 and 530). On phones the modal layer makes
the container full width and docks it as a bottom sheet (`shell.rs`, `modal-container`),
but the dialog inside keeps 512 px: under 512 px it is cut off on the right (the Sign In and
Create Account tabs, the description, Cancel and Sign In); from 512 to 640 px it leaves an
empty strip. The native app does the same below 640 px
(`img/native-480-signin.png`; at 760 px, `img/native-760-signin.png`, it is fine).

Only `machine_modal.rs` switches to `w_full()` on phones. These keep a fixed width too:
`pair_modal.rs` (32 rem), `add_project_modal.rs` (36), `new_thread_modal.rs` (36),
`worktree_modal.rs` (36), `command_palette.rs` (38), `go_to_picker.rs` (34),
`project_icon_picker.rs` (34), `shortcut_sheet.rs` (30), `updates/dialog.rs` (520 px),
`background_tasks.rs` (440 px).

![Phone, 390 px](img/phone-signin-clipped.png)
![Web, 600 px](img/web-600-signin-gap.png)
![Native, 480 px](img/native-480-signin.png)

### 2. Tapping Username or Password doesn't bring up the keyboard

The tap focuses the field: typed text goes in (`img/phone-signin-typed-no-keyboard.png`).
But the hidden textarea the browser types into stays `inputmode="none"`, so a phone shows no
keyboard. The same tap on the composer, or on a question's "Other" field, sets it to
`inputmode="text"`. Read from the DOM after each tap:

| Tapped | `inputmode` after |
|---|---|
| Composer | `text` |
| Question card › Other… field | `text` |
| Sign In › Username | `none` |
| Sign In › Password | `none` |

The keyboard is armed only in the touch `pointerup` handler in
`crates/gpui_web/src/events.rs` (`register_pointer_up`), when the tap completes, the
viewport is stable, the tap wasn't `default_prevented`, and `pointer_targets_text_input`
says the focused input's bounds contain the tap. One of those fails for a field in a dialog.
Which one is not yet confirmed; the next step is logging each condition for a Sign In tap.

![Typed into, no keyboard](img/phone-signin-typed-no-keyboard.png)

### 3. No copy, cut or paste on touch

Long-pressing a message or a field does nothing: no selection, no handles, no menu
(`img/phone-thread-small-targets.png` is the screen after a 900 ms long-press on the
message text, unchanged). GPUI recognizes long presses (`gpui/src/gestures.rs`,
`LongPressEvent`), but nothing in `text_input`, `markdown` or `app` handles one.

On desktop web these work: selecting with the mouse, Ctrl+C, Ctrl+X, Ctrl+V into the
composer, and the composer's right-click menu (Cut, Copy, Paste, Paste as Plain Text).
Message text has no right-click menu.

### 4. Making the desktop window smaller breaks it

Below 640 px the native app switches to the phone layout, which has no title bar: no
minimize, maximize or close, and nothing to drag the window by. Settings, full screen at
that width, has none either. 640 px still has them; 560 px doesn't.

At 320 px the code block in a message is cut off with no way to scroll it. An X11 resize to
300 px was accepted; the window sets no minimum size.

![Native, 640 px](img/native-640-thread.png)
![Native, 560 px](img/native-560-thread.png)
![Native, 480 px](img/native-480-thread.png)
![Native, 480 px, Settings](img/native-480-settings.png)
![Native, 320 px](img/native-320-thread.png)

## Also found

5. **The model picker on a phone is the desktop popover**, cut off on the right: the
   Thinking and Mode column is half hidden. Topic 9 makes it one settings sheet.
   ![](img/phone-model-picker-clipped.png)
6. **Workspaces › New Workspace… does nothing on a phone.** On desktop it opens the folder
   picker.
   ![](img/phone-workspaces-dead-new.png)
   ![](img/web-desktop-new-workspace-works.png)
   - **Fixed** (December 15, 2026): the picker's popover lived in the Workspaces sidebar's
     header, which a phone doesn't draw. The phone's Workspaces page now has its own anchor
     for it, so the header's + and this row open it. Seen:
     `design/ui-polish/navigation/audit-6-new-workspace.after.png` (the header's +; the empty
     page's row is covered by a test only).
7. **Keyboard hints on touch:** ⌥⇧A and ⌥⇧X on the inline approval, "⏎ to submit" on
   questions, and Go To, Command Palette and Shortcuts rows with their shortcuts on the empty
   Workspaces page (6). Topic 16 B: no keyboard hints on touch.
   ![](img/phone-approval-hints.png)
   ![](img/phone-question-hints.png)
8. **Add Machine on a phone** cuts its text off on the right, and opens as a bottom sheet;
   `design/mobile-view` topic 13 makes it a full-height sheet with Cancel and the action in
   the header.
   ![](img/phone-add-machine-clipped.png)
9. **Tooltips stay after a click:** "Sign in to sync machines & settings" over the Sign In
   sheet (1, the 600 px screenshot), "Settings ⌃," over the Settings sheet. Topic 16 E has
   no tooltips on touch.
   ![](img/web-760-settings-sticky-tooltip.png)
10. **Small tap targets:** a message's actions (copy, fork, reply, …) are about 12 px, and the
    header's "±" is small and unlabeled, against the 44 px of topic 16 D.
    ![](img/phone-thread-small-targets.png)
11. **Phone routes:** going back from a thread to Threads leaves the URL at the thread
    (`/remote-1/2`) and the tab titled after it. Switching to Agents on desktop, or reloading
    on a phone, opened a new blank thread (`/remote-1/3`, `/remote-1/4`) rather than the list
    or the last thread.
    ![](img/phone-list-stale-url.png)
    - **Fixed on phones** (December 15, 2026): the list is the phone's landing and its own
      route. Going back (the header's chevron, the edge swipe, the browser's Back) closes the
      thread, and the URL is `/` and the title `agentZ` again; no draft opens over the list, so
      reloading or switching Threads and Workspaces starts no thread (7 threads before and
      after two reloads). Seen: `design/ui-polish/navigation/gestures-A.after-2.png`,
      `audit-11-reload.after.png`. **Left as is on desktop:** with no thread open, the desktop
      still lands on a new draft, as the native app does.
12. **Enter on a phone** neither sent the prompt nor added a line (sent through CDP's key
    events, so possibly emulation only; check on a real phone).
    ![](img/phone-enter-not-sent.png)
13. **An approval shows twice**, inline in the turn and docked over the composer (topic 10),
    both with buttons (`img/phone-approval-hints.png`). A question is the reverse: inline
    in the turn only, where topic 11 docks it (`img/phone-question-hints.png`).
14. **The composer's menu offers Cut with nothing selected** (Copy is greyed, Cut isn't).
    ![](img/web-composer-menu-cut-enabled.png)
15. **The browser keeps showing the page as loading** (the tab's spinner and the stop button)
    the whole time agentZ is open on the web.

## Works

On a phone: the one-pane layout, Settings as pushed pages, settings dropdowns, scrolling by
swipe, pairing a machine by address and code, a new thread with the mock agent, Markdown and
code, approving a permission, answering a question with Other, the plan bar, and the composer
docked at the bottom. On desktop at 760 px and up: Settings, Sign In, and threads lay out
well.

## Not tested

A real iPhone or Android phone (so the keyboard itself, its Enter key, and the browser's own
paste), tablets (topic 5 is still open), the plan approval flow, a terminal on a phone,
swipe gestures, and macOS and Windows.
