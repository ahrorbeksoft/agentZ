# 14. Move a thread to another machine

Pictures: `img/14-move-thread.png`, and `img/14b-move-asked.png` for 14.4. The whole plan (behavior, protocol, steps, tests): `move-thread.md`.
Picked: 14.1 A (a dialog), 14.2 A (it waits for you), 14.3 A (as drawn), 14.4 A (an agent may ask, with a card). "Today" is the released 0.8.3 at 2x.

Parts of the app only; the numbers are the picture's, which are the app's.

- **Start.** "Move to Another Machine…" after Reload Agent in the header's menu and after the Markdown items in the card's
  (`IconName::ArrowRightLeft`), dimmed while it works. The machine row in the panel: with another machine in the app it
  hovers as the other rows, shows the same icon 14 px before the folder's button, tooltip "Move to another machine", and a
  click opens the same dialog. `agent: move to another machine` in the palette. On a phone the item is in the thread's menu.
- **Dialog (14.1 A).** `dialog_surface(Card, px(480.))`, a bottom sheet on a phone. "Move to another machine" / "Its
  conversation, branch and unsaved changes go into a folder of its own there. Nothing is deleted here." (a chat: "Its conversation and files go along. …"). Machines in one frame (1 px `border`, 8 px
  corners, 4 px in), rows 32 px (44 in a sheet) as Add Project's: icon, name, the project's folder in 12 px muted, at the right "Uses
  Codex" with its logo, "Not there yet", or, disabled, "Offline", "Needs an update" (`MachineStatus::NeedsUpdate`) or "No agents installed", and a 14 px check on the picked one. The first that
  has the project is picked as it opens. ↑ ↓ and Enter work. Under it 12 px lines: "Stays here:
  files git ignores, like .env and node_modules." (then, when there are any, "1 stash", "vendor/kit, a repository of its own", "3 subthreads") and, in the warning color, "Stops here: pnpm dev, in this thread's
  terminal." (and "Continue at reset, 18:00"). For "Not there yet": "Clone github.com/sam/storefront into" over a field. Foot: Cancel, and "Move to devbox1"
  or "Clone and Move" (solid, December 29 topic 2 A). When it can't move: the reason with the red × over the foot, and the
  button disabled. While `Check` runs the button is disabled for a moment, no spinner before 300 ms (`quick_loading`).
- **While it moves.** The dialog closes. In the composer's place (`composer_place_bar`, `LoadCircle`): "Moving to devbox1 ·
  Packing", "· Sending 12 of 48 MB", "· Setting it up there" (also "· Cloning storefront"), with Cancel until Confirm. The card's status is
  "Moving", with the working mark. Another app on it sees "Moving to devbox1…".
- **Arrived.** The shared divider (December 29 topic 12.3): arrows icon, "Moved", the machines with their icons, 12 px muted. The old
  machine's name opens the copy left there, underlined on hover, tooltip "Open the copy on This Mac"; plain text while that machine
  isn't connected or the copy is gone. Notes (its branch, files that changed meanwhile, checkpoints left) are one gray notice (`ComposerNotice`, `Severity::Info`) with ×, gone for good once closed.
- **Couldn't.** `ComposerNotice`, `Severity::Error`: "Couldn't move to devbox1", the reason and "Everything is still here.", Try Again
  (opens the dialog on that machine) and ×, which clears it on every client (`Release`, `Dismissed`), as the next message does. In the list the thread is failed, "Couldn't move", with a failed turn's
  sound and notification. Messages in the queue stay there meanwhile.
- **The machine it's on is offline.** The offline bar as today, and at its right Open on This Mac when it moved from a connected machine.
- **The old copy.** `composer_place_bar`, ⓘ: "This thread moved to devbox1, which is offline." and Go On Here; with the machine
  online, "This thread moved to devbox1." and Open on devbox1; where the app doesn't know that machine, "This thread moved to devbox1." and Go On Here (which asks first, `confirm_dialog`). Confirming, with that machine not connected: "Waiting to hear from devbox1." and Keep It Here.
- **An agent asks (14.4 A,** `img/14b-move-asked.png`**).** A setup card, `SetupCardView`'s frame and paddings as they are, at the conversation's end: the Pending Approval
  icon, "Move this thread to another machine?", then in 13 px "Its conversation, branch and unsaved changes go into a folder of its own there. Nothing is deleted
  here." (a chat's as in the dialog). Under it the dialog's form, 8 px between its parts: the machines in their frame, on `editor_background`, with names in 13 px like the card's words; the
  clone field when needed; and its 12 px lines, first "Goes on there: “Run all the tests and fix what fails.”" (`IconName::PlayOutlined`, in `text`, in quotes, as plain text, never cut; not
  there without a `prompt`). Then "You asked: …" and, last, the reason it can't with the red ×: "devbox1 is offline. Wait for it, or pick another." (it stays picked, its row in the offline colors),
  "devbox1 isn't in this app. Pick another, or answer in one that has it." (none picked), or `Check`'s. Foot: "Not Now" (`Ghost`) and "Move to devbox1", "Clone and Move" or, with none picked, "Move"
  (`Primary`; gray while it can't). No keys, as on a pairing, and no Always Allow. It never takes the focus: ↑ ↓ and Enter are its own only once the user clicked or tabbed into it. Touch: rows 44 px, the rest as the other cards.
- **An app with no other machine.** In place of the form, 13 px: "This app isn't connected to your other machines. Answer it in one that is.", and only Not Now.
- **Accepted, the agent still at work.** The card is a line under "Asked to move this thread" (`answer_line`, ✓): "You accepted the move". Over the composer, which takes messages,
  `ComposerNotice`, `Severity::Info`: "Moves to devbox1 once the agent is done" and Cancel, no ×. The thread's card in the list stays as it is (Working). Then the bar "While it moves", from its first step on (cloning, or packing).
- **Its other lines.** ✕ "You chose Not Now", ✕ "You cancelled it", – "Not answered", ✓ "You moved it".
- **It's there, with something to do.** Under the "Moved" divider the folded bubble other agents' messages have (`render_folded_bubble`), sender "Agent", with the card's words; the agent works
  under it. Couldn't: the error as above, and the dialog Try Again opens has the "Goes on there" line too.
