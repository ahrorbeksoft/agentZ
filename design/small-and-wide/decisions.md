# Small and Wide: design decisions

Picked on the design board (`design/small-and-wide/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: open.** 4 of 11 topics settled; still open: On a 13-inch MacBook, On a wide monitor, What decides between them, What’s open but out of sight, The thread’s details on a small window, How something opens, A file named in a message.

## 1. Tabs: A. Soft tabs

*What’s in the panel · component, used by the topics after it*

**Today:** Boxed tabs with lines between them and six buttons at the right (+, Split Right, Split Down, Zoom, Full Screen, Hide).

**A. Soft tabs** (from Cursor 3, Arc, Safari): No boxes and no lines: the open tab is a soft shape, the rest are plain words. Each mark carries its state. At the right only +, Expand and Close.

**Provides:** `ui.bar`. Build these once and reuse them everywhere below.

## 2. Color in an opened file: C. Your theme’s colors

*What’s in the panel · component, used by the topics after it*

**Today:** One color for everything. On December 15 you chose plain code in messages; this is only about a file you open to read.

**C. Your theme’s colors** (from Zed): As the same file looks in Zed with the theme you picked.

**Provides:** `ui.code`. Build these once and reuse them everywhere below.

## 3. An opened file: A. A clean page

*What’s in the panel · component, used by the topics after it*

**Today:** A toolbar that starts with the path from the disk’s root, cut off at its left, “Read-only”, then lines at full length that run out of the panel.

**A. A clean page** (from Zed and Xcode, pared down; GitHub’s change bars): The name first, its folder dim after it. Lines wrap to the panel, numbers stay dim, and a thin bar marks what this thread added or changed.

**Provides:** `ui.file`. Build these once and reuse them everywhere below.

## 4. A terminal: B. A line about what runs

*What’s in the panel · component, used by the topics after it*

**Today:** The bare grid against the panel’s edge, in the terminal’s own background, titled “zsh” or the folder. A terminal can also open in the drawer under the chat.

**B. A line about what runs** (from VS Code’s tasks; Claude Desktop’s background tasks): While something runs, one line over the grid: the command, how long, the address it serves, Restart and Stop. At a bare prompt the line isn’t there.

**Provides:** `ui.term`. Build these once and reuse them everywhere below.

## 5. On a 13-inch MacBook: Not decided yet

*Small and wide*

**Today:** Sidebar, thread, details and panel don’t fit at 1,440 px. Opening one thing hides the details, and the panel gets a 360 px strip.

## 6. On a wide monitor: Not decided yet

*Small and wide*

**Today:** The same panel, up to about half the window; the thread keeps its 736 px in the middle of what’s left, with empty space on both sides.

## 7. What decides between them: Not decided yet

*Small and wide*

**Today:** You do, by dragging edges and picking Zoom or Full Screen. One width is kept for every window size.

## 8. What’s open but out of sight: Not decided yet

*Small and wide*

**Today:** Nothing. A hidden panel leaves no trace: you open it again to see what’s in it.

## 9. The thread’s details on a small window: Not decided yet

*Small and wide*

**Today:** A column that goes away as the panel opens, or a floating card from the header’s button.

## 10. How something opens: Not decided yet

*Small and wide*

**Today:** At once: the panel is there on the next frame and the thread jumps to its new width.

## 11. A file named in a message: Not decided yet

*Small and wide*

**Today:** A link in the text, with the path as the agent wrote it.
