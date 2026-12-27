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

Left to try: a full GNOME or KDE session, where the desktop could take Ctrl-, itself. **Ask the user
whether they saw it in the browser:** in the web app, shortcuts can't work with a layout that has no
Latin letters. `dom_key_to_gpui_key` (`gpui_web/src/events.rs`) goes by the character alone
(`event.key`), so with a Russian layout Ctrl-, and every letter shortcut, a terminal's Ctrl-C too,
matches nothing. The other platforms fall back to the physical key; there it would be `event.code`.

### A dictation is lost when the new thread's agent, project, machine or account changes

On the new thread's page, picking another agent, project, machine or account while dictating makes
the thread again, and the dictation stays with the one that's gone: the microphone goes on listening
for it, and Send in the new composer sends only the words heard until then. Found by a review on
December 27, 2026.

### With ACP v2 on, prompt suggestions do nothing with Claude Agent

`ask_for_v2` (`agent_thread/src/acp_v2/initialize.rs`) doesn't pass on `session.promptSuggestions`,
which v2's schema has and Claude Agent 0.120.1 reads. Found by reading on December 27, 2026.

### Windows: Claude Code may run without agentZ's proxy

The proxy that steers Claude and refuses dangerous deletes looks for a CLI named `claude`, with no
`.exe`, so it probably never runs on Windows: a message would wait for a running command, and Approve
everything in Bypass permissions would leave Claude's commands to the user. Found by reading on
December 27, 2026, not tried on Windows.

## Features

### Artifacts move with their thread to another machine

From the Artifacts 2 round (`design/artifacts-2/`, decided in its intro and topic 7): an
artifact moves with its thread when the thread goes on on another machine. Nothing moves a
thread to another machine yet (Continue with Another Agent, workspace handoff and the limit
notice stay on its machine), so this waits for that. Until then, a thread can't publish a new
version of another machine's artifact ("there's no artifact … to update").
