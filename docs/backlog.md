# Backlog

Features and bugs to implement, in the order they were given. Keep the user's request and any
findings with each entry. Remove an entry once it's built. Screenshots showing private things are
in `backlog/private/`, which isn't committed.

## Bugs

### A move can start while an edited message puts files back

Found by reading the code before 0.9.0, not seen in use. A thread whose files Revert is changing
can't be moved to another machine until that's done (`Server::changing_folder`), but one whose
edited message puts files back (`server/message_edits.rs`, `start_edit_from` and
`put_files_back_after_rewind`) isn't marked, so a move started from another device in that moment
could take the files half put back. Mark it in both, and take the mark off in each continuation.

### Linux: Ctrl-, doesn't open Settings while a terminal has focus

On Linux, Ctrl-, does nothing while a terminal has focus; it should open Settings as it does
elsewhere.

Not reproduced (October 18 and December 27, 2026). Settings opened every time with a terminal
focused, in a thread's terminal and a terminal thread, and with a program in it reading the mouse:
on X11 and on Wayland (sway), with IBus and Fcitx5, with US, Russian and Uzbek layouts, and US and
Russian with the second one active. Every xkb layout gives the shortcut its comma by the way agentZ
reads keys (`gpui_linux/src/linux/platform.rs`).

Left to try: a full GNOME or KDE session, where the desktop could take Ctrl-, itself.

### Small ones from the last look at 0.9.0

Each seen in the app or read in the code on December 30, 2026; 0.8.3 has them too.

- After an update, a parent thread is told of its subthread's open question a second time, which
  starts one more turn: `told_questions` starts empty (`server/startup.rs`) and isn't handed over.
- With This Computer's server older than the app, the window says "No projects yet" as if everything
  were gone, while the title bar offers Update.
- The menu that arranges Details' blocks, opened in the floating Details, comes back with it after
  Escape closed both (`panel_blocks.menu` stays set).
- Over a terminal thread's Changes the header names its folder twice ("api / api / Changes"), where
  the thread's own header says "api / Terminal".
- A dialog's main button in dark shows no focus ring, as the ring has the button's color.
