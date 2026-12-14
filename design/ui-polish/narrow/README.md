# Narrow desktop windows

Audit item 4 of `design/mobile-view/audit/README.md`: the native app under 640 px, the
minimum window size, code and diffs at narrow widths, and the tablet range (640–1024 px).

## What was chosen

- **The native app keeps its title bar and window controls at every width**, Settings
  included. The phone chrome (two-row header, home list, full-window sheets, pill composer) is
  the web app's only (`design/mobile-view` 16 C drops window controls on touch devices).
- **Under 640 px the window is a narrow desktop, not a phone**: the thread fills the window
  under the title bar, with the desktop thread header and composer (`design/thread-narrow`),
  and the title bar's sidebar toggle slides the regular sidebar over it as a drawer, closed by
  a press beside it or by opening a thread. Tablet portrait uses the same toggle and drawer
  (its second, list-tree button is gone). Workspaces' sidebar is a drawer there too.
- **The title bar compacts instead of overflowing**: under 800 px Artifacts keeps its icon and
  count and Sign In its icon (names in tooltips), and the project's name truncates; under
  480 px Agents | Workspaces is two icons and the project switcher drops its name. The window
  controls can't be pushed out: only the left group gives way.
- **Settings, Usage and Stats fill the space under the title bar** under 640 px, Settings as
  the list that pushes pages.
- **The Changes panel takes the thread's place** whenever fewer than 600 px are left beside
  the sidebar, and hides its Full Screen button there.
- **Minimum window size 360 × 240**, as Zed's.
- **Inline diffs scroll sideways in their card** (they didn't at any width), and a vertical
  wheel over one still scrolls the conversation. Code blocks already scrolled; under 640 px
  they are 12 px mono (`design/mobile-view` 7 A).
- A Settings row's long title wraps instead of running over its control (640 px).

## Screenshots

Native Linux app under Xvfb (no window manager), mock agent, window height 800:
`before-<width>-thread.png` and `before-<width>-settings.png` against `after-…` at 320, 480,
640, 800 and 1024 px. Also after: `-sidebar` (the drawer open), `-diffscroll` (the diff
scrolled sideways), `after-480-workspaces*.png`, `after-360-thread.png` and
`after-360x240-thread.png` (the minimum), and `after-xprop-wm-normal-hints.txt` (the X11
minimum-size hint). 320 px is under the minimum: X accepts it only with no window manager.

`after-mac-*.png` are headless renders of the macOS build (the Mac box has no Screen Recording
permission), so the traffic lights themselves aren't drawn, only their 80 px of room.
