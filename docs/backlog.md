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

## Features

### Artifacts move with their thread to another machine

From the Artifacts 2 round (`design/artifacts-2/`, decided in its intro and topic 7): an
artifact moves with its thread when the thread goes on on another machine. Nothing moves a
thread to another machine yet (Continue with Another Agent, workspace handoff and the limit
notice stay on its machine), so this waits for that. Until then, a thread can't publish a new
version of another machine's artifact ("there's no artifact … to update").
