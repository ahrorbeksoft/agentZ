# Backlog

Features and bugs to implement, in the order they were given. Keep the user's request and any
findings with each entry. Remove an entry once it's built. Screenshots showing private things are
in `backlog/private/`, which isn't committed.

## Bugs

### Linux: Ctrl-, doesn't open Settings while a terminal has focus

On Linux, Ctrl-, does nothing while a terminal has focus; it should open Settings as it does
elsewhere.

Not reproduced (October 18 and December 27, 2026). Settings opened every time with a terminal
focused, in a thread's terminal and a terminal thread, and with a program in it reading the mouse:
on X11 and on Wayland (sway), with IBus and Fcitx5, with US, Russian and Uzbek layouts, and US and
Russian with the second one active. Every xkb layout gives the shortcut its comma by the way agentZ
reads keys (`gpui_linux/src/linux/platform.rs`).

Left to try: a full GNOME or KDE session, where the desktop could take Ctrl-, itself.
