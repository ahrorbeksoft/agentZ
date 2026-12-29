# 14. Move a thread to another machine

Picture: `img/14-move-thread.png`. The whole plan (behavior, protocol, steps, tests): `move-thread.md`.
My picks: 14.1 A (a dialog), 14.2 A (it waits for you). 14.3 goes with any pick. "Today" is the released 0.8.3 at 2x.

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
- **14.1 B instead:** "Move to ▸" with the same rows as items; the dialog opens only for "Not there yet", or for a reason it can't.
- **While it moves.** The dialog closes. In the composer's place (`composer_place_bar`, `LoadCircle`): "Moving to devbox1 ·
  Packing", "· Sending 12 of 48 MB", "· Setting it up there" (also "· Cloning storefront"), with Cancel until Confirm. The card's status is
  "Moving", with the working mark. Another app on it sees "Moving to devbox1…".
- **Arrived.** The shared divider (December 29 topic 12.3): arrows icon, "Moved", the machines with their icons, 12 px muted. The old
  machine's name opens the copy left there, underlined on hover, tooltip "Open the copy on This Mac"; plain text while that machine
  isn't connected or the copy is gone. Notes (its branch, files that changed meanwhile, checkpoints left) are one gray notice (`ComposerNotice`, `Severity::Info`) with ×, gone for good once closed.
- **14.2 B instead:** import sends `CONTINUE_PROMPT`'s words as `ThreadCreator::Server`, unless messages are queued. (Its label is "Server restarted" today, `message_sender`: it needs "Moved" here.)
- **Couldn't.** `ComposerNotice`, `Severity::Error`: "Couldn't move to devbox1", the reason and "Everything is still here.", Try Again
  (opens the dialog on that machine) and ×, which clears it on every client (`Release`, `Dismissed`).
- **The machine it's on is offline.** The offline bar as today, and at its right Open on This Mac when it moved from a connected machine.
- **The old copy.** `composer_place_bar`, ⓘ: "This thread moved to devbox1, which is offline." and Go On Here; with the machine
  online, "This thread moved to devbox1." and Open on devbox1; where the app doesn't know that machine, "This thread moved to devbox1." and Go On Here (which asks first, `confirm_dialog`). Confirming, with that machine not connected: "Waiting to hear from devbox1." and Keep It Here.
