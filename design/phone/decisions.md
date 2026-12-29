# The phone: design decisions

No design board for this one: the user asked for the whole phone to be made good, "open to any mobile design changes without any rounds" (December 29, 2026). This says what was chosen, with a picture before and after of each main screen, and which picks of earlier rounds (`design/mobile-view` above all) it changed. The desktop's picks stay.

The words, icons, status colors, themes and buttons are the desktop's. What differs is what a hand needs: 44 px to press, 16 px to read, the main action where the thumb is, sheets that drag away, and one thing on the page at a time.

## The list

| Before | After |
| --- | --- |
| ![](img/home-before.png) | ![](img/home.png) |

- New is a round button over the end of the list, where the thumb is. It steps aside while a search or a name is typed.
- Usage and Settings are a button each. The account's picture, once signed in, is the Settings one.
- A row has its project's tile while every project is listed, and its agent's icon in one project. Its status and time are words at its end.
- Snoozed and Archived are at the end, folded, with their counts (picked by the user). A swipe wakes or unarchives.
- A search stays while its results are opened.

## A thread that waits for you

| Before | After |
| --- | --- |
| ![](img/approval-before.png) | ![](img/approval.png) |

- The message box rests under an approval or a question, so the turn can still be stopped or told something else. Before, it was gone.
- The banner over another thread says which one waits, and how many more. The list itself has none: its first rows are what waits.
- An answer of your own is typed over the keyboard with its button in sight, and a question passed over says Skip.

## The thread's menu and details

| Before | After |
| --- | --- |
| ![](img/menu-before.png) | ![](img/menu.png) |

- Changes are a tap away in the header.
- The menu also has Files, Thread Details, Find in Thread and Snooze. Thread Details is the side panel's own blocks: branch, commit, servers, subthreads, context, limits.
- In a subthread the second line says whose it is, and Back goes there (picked by the user).

| Thread Details | Files, opened in the app |
| --- | --- |
| ![](img/details.png) | ![](img/files.png) |

## Terminals

| Before | After |
| --- | --- |
| ![](img/terminal-before.png) | ![](img/terminal.png) |

They fill the page, with a row of the keys a phone's keyboard hasn't: Esc, Tab, Ctrl, the arrows, ^C.

## Changes

| Before | After |
| --- | --- |
| ![](img/changes-before.png) | ![](img/changes.png) |

Lines get the width, Revert is a word, and where it can't be used it says why.

## A new thread

| Before | After |
| --- | --- |
| ![](img/new-before.png) | ![](img/new.png) |

Its machine, where it works and its branch are rows under the message.

## Settings and Usage

| Before | After |
| --- | --- |
| ![](img/settings-before.png) | ![](img/settings.png) |
| ![](img/usage-before.png) | ![](img/usage.png) |

- A control that doesn't fit beside its words goes under them.
- Usage's name and switch have a row each, and each account's name is over its bar in the timeline.

## Sideways

| Before | After |
| --- | --- |
| ![](img/sideways-before.png) | ![](img/sideways.png) |

A phone stays a phone however it's held. The desktop's two columns had no height there.

## Everywhere

- Sheets and dialogs follow the finger down from their top and close. A menu dims what's under it, and a tap beside it only closes it.
- Back closes one thing at a time: a menu, a sheet, a dialog, Find, a file, the changes, the terminals, the thread, and a picked project for all of them (picked by the user).
- A message's long press offers Select Text, where the phone's own handles pick a part of it.

## Earlier picks this changed

| Earlier | Now |
| --- | --- |
| New at the top right (`mobile-view`) | A round button at the bottom right |
| The avatar's menu with Settings, Usage and Sign In | A button for Usage and one for Settings, whose first card is the account |
| Rows led by their agent with a status mark on its corner | Led by their project, the status in words |
| The banner over the list too | Over a thread only, and not while typing |
| Approvals and questions in the message box's place | Over it |
| Terminals in a drawer under the conversation (`thread-terminals`) | A page of their own |
| Files opened by the system | Opened in the app |
| Messages at 15 px | At 16 px |
| The machine always named | Only with several |
| Usage's header in one row | In two |
