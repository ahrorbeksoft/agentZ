# Backlog

Features and bugs to implement, in the order they were given. Keep the user's request and any
findings with each entry. Remove an entry once it's built.

The entries numbered as items are the user's list of December 26, 2026, still being collected:
start on them only when the user says so. Those that change the UI go through a design round
first (`design/README.md`), which names what each design removes. None is looked into yet, so
a cause given in one is a guess. Screenshots showing private things are in `backlog/private/`,
which isn't committed.

## Bugs

### Linux: Ctrl-, doesn't open Settings while a terminal has focus

On Linux, Ctrl-, does nothing while a terminal has focus; it should open Settings as it does
elsewhere.

Not reproduced yet: headless tests (`shell::tests::cmd_comma_opens_settings_while_…`) show the
binding (`secondary-,` in the `Shell` context) reaching `OpenSettings` with a terminal focused,
so the cause is likely in what a real Linux keyboard sends (xkb's key and `key_char` for the
comma while Ctrl is down). Needs a run under a real X or Wayland session.

Skipped for now (October 18, 2026). Not reproduced under X11 either: on Xvfb with no input
method, `xdotool key ctrl+comma` opened Settings with focus in a Workspaces pane, a thread's
terminal drawer and a terminal thread. Left to try: Wayland, an input method (IBus or Fcitx,
which get every key on X11 through XIM), a desktop shortcut on Ctrl-, and non-US layouts.

### Subthreads' permissions and questions don't reach the main thread

Item 5. Whatever a subthread needs from the user (a permission, a question, a plan to approve,
a form) should show in the main thread and be answered there, without opening the subthread. The
user says it worked this way before: find the change that removed it and bring that back, rather
than designing something new.

### The secret card closes after about 30 seconds

Item 12. A `request_secret` card ends ("Request ended") long before the user can fill in several
long values. They see about 30 seconds, though the tool's default is 10 minutes. Seen with Claude
Agent.

To check: whether the agent passes a short `timeoutMs` itself (the tool takes as little as 1
second), or gives up on the call and the card closes with it. Wanted: the card stays until it's
answered or dismissed, an agent can't shorten that, and what was typed isn't lost.

### Steering Claude in the middle of a turn isn't reliable

Item 13. Two messages stayed on "Steering…" and never reached Claude while a command had been
running for 4m 43s (screenshot: `backlog/private/claude-steering-stuck.png`). A steer should move
the running command to the background (`claude_steering`), and here it didn't.

In the same turn "Loading tools" had been running for 4m 22s, where it should take a moment. To
test first: whether that stuck call holds the turn, since it isn't a command that can move to
the background. The same "Loading tools" line also shows twice, in its own row and again under
the running command. The secret request of the entry above ended in this turn too, so the two
may share a cause.

## Features

### Artifacts move with their thread to another machine

From the Artifacts 2 round (`design/artifacts-2/`, decided in its intro and topic 7): an
artifact moves with its thread when the thread goes on on another machine. Nothing moves a
thread to another machine yet (Continue with Another Agent, workspace handoff and the limit
notice stay on its machine), so this waits for that. Until then, a thread can't publish a new
version of another machine's artifact ("there's no artifact … to update").

### Machine stats that say something: memory, swap and colors

Item 1. In the agent panel, Memory always reads about 8.00 GB / 8.00 GB, which tells nothing.
Show what's really in use, perhaps as a percentage, and swap too. To check: whether caches count
as used on macOS, and whether memory pressure, as in Activity Monitor, is the better number.

The bars have no color when something runs high. The user expects CPU at 100% has none either.
The usage bars below are the same (Session at 100% is plain), so include them unless the user
says otherwise. Needs a design round.

![CPU, Memory and Disk in the agent panel, Memory at 8.00 GB / 8.00 GB, with plain bars](backlog/machine-stats.png)

### One layout with a side panel, in place of Full Screen, Side and Workspace

Item 2. Remove the three-way switch. The side panel's icon comes back and is the only control:

- **Panel closed:** everything opens full screen, in the thread's place. Opening something
  doesn't open the panel.
- **Panel open:** everything opens in it, beside the thread.
- **Panel full screen:** the main thread joins it by itself as a tab, in place of Workspace.
  Splits stay.

If a choice is still needed, it's a general setting, not a switch that's always on screen. Needs
a design round.

![The Full Screen, Side and Workspace switch](backlog/layout-switch.png)

### Remove the agent icon, working time and Stop from a subthread's header

Item 3. Remove the spinning agent icon before the subthread's title, and "Working 3h 39m 21s"
with its Stop at the right (screenshot: `backlog/private/subthread-header.png`). The composer
stops a thread, and the time already shows in the conversation.

While a subthread only waits on a background command, the composer shows Send and not Stop. Make
sure it can still be stopped then without the header's button.

### Replace the moving icons on subthreads

Item 4. The user doesn't like the animations. Find every place a subthread shows a moving icon
and cover them all in one design round, so they match. Open: whether the spinner beside Working
on the sidebar's cards is included; only subthreads unless the user says so.

### Approve by itself what Claude still asks in Bypass Permissions

Item 6. Claude now asks for some permissions even in "Bypass permissions". The user wants an
option in agentZ that approves those by itself. Find out which requests still come in that mode.
Questions and plans to approve still go to the user. Proposed, not confirmed: one general
setting, which applies only while a thread is in Bypass Permissions, subthreads included.

### Terminals in the agent panel open as chats do

Item 7. Opening a terminal from the agent panel shouldn't replace the panel: its whole list
stays, and the terminal opens in the thread's place, as a chat does. There's a way back to the
thread, above the terminal or in the list; a design round decides which. The rest of the panel
stays as it is. With the side panel of item 2 open, the terminal opens beside the thread, and the
round should show that too.

### A better file list in the panel

Item 8. The list looks bad and needs dividing better: the "Details" back row sits right on the
search field, and folders and files run together as one long flat list. Needs a design round,
together with item 7's.

![The panel's file list: Details, the search field, then folders and files in one list](backlog/panel-file-list.png)

### A subthread's card opens the subthread

Item 9. Clicking a subthread's card in the main thread opens the subthread, and its result is
read there. The card no longer opens the result inside the main thread.

### Remove queueing from subthreads

Item 10. The limits stay, but a subthread over one no longer waits in a queue: the agent gets an
error at once, with the limit and what's running, so it knows and can wait or stop one. Remove
the queue's code and its state in the UI completely. This is about subthreads waiting for a free
slot; messages to a busy subthread still queue as in any thread.

### Composer: remove the context ring, and send while dictating

Item 11.

- Remove the context ring from the composer completely; the agent panel shows the context. If
  its click or hover does something the panel doesn't, tell the user before removing it.
- Give the dictation button a ring or something like it, so it reads as a button. Needs a design
  round (a plain outline is proposed, since the user doesn't like animations).
- While dictating, clicking Send or pressing Enter ends the dictation and sends the message, the
  last words included.

![The composer, with the context ring, the dictation button and Send](backlog/composer-context-and-dictation.png)
