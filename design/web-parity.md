# The web app against the desktop app

What the web app (the `app` crate built for wasm, served at agent.1lc.uz, reaching each paired
machine's server over a WebSocket) does of what the desktop app does, audited December 13,
2026 (the user's word of that day: "i want full feature parity in web (some features can be
left though that t3code does for web) but i want almost everything to work there").

Each row was tried in headless Chromium (playwright-core's, Chrome 14x) against scratch
servers with the mock agent: one on `127.0.0.1` (this device's own server) and one reached as
`faraway.test` (mapped to loopback by `--host-resolver-rules`, so the app treats it as another
computer). The page was served from `target/web` under agent.1lc.uz's origin, and nothing
else on the internet was reachable. **Works** means it was tried and behaved as on the
desktop; **shared** means it's the desktop's own code with nothing browser-specific under it,
tried in passing (it drew and answered) rather than feature by feature.

## Left out, as t3code's web app leaves them out

| Feature | Why a browser can't, or shouldn't | t3code |
| --- | --- | --- |
| Keeping a server running, the boot service | A page has no processes; the machine's own app or `agentz-server service install` keeps it. | Desktop only (its desktop app owns the backend). |
| The app updating itself | The page is the update: a reload brings the release agent.1lc.uz serves. Settings says so and the start-up check of GitHub doesn't run. | Desktop only (`electron-updater`). |
| Machines over SSH, SSH discovery | A browser can't open TCP or run `ssh`. Pair the machine over the network instead. | Desktop only (`sshEnvironment`, `discoverSshHosts`). |
| Bonjour and `tailscale status` discovery | No mDNS or CLI in a browser; **Found on your tailnet** asks a connected server instead. | Desktop only. |
| A folder of this device as a project | A browser has no folders of its own to run agents in; Open Folder browses the paired machine's. | Desktop only (folder drop and native picker are behind `isElectron`). |
| Dropping a folder on the composer | A browser gives a page a dropped folder's files but not a path an agent could use. It says so. | Desktop only (`getPathForFile`). |
| Opening another computer's file with its apps, revealing it in its Finder | It would open on that computer's screen, not this one. The file is shown in a tab instead (below). | Only with its local server (`local-exec`); elsewhere a file opens in the browser. |
| Open In an editor | On a machine on this device, its server's editors; none on another computer, as t3code lists editors only with its local server. | The loopback machine's menu listed Zed; the far machine's said "No editor found" with Copy Path, whose path reached the clipboard. |
| The hang monitor | It samples threads with the system's tools. | — |
| Shortcuts the browser takes first (⌘N, ⌘T, ⌘W, ⌘Q, and ⌘1…⌘9, which pick a Workspaces pane) | The browser handles them before the page sees them. Installed as an app (the manifest makes it standalone) most come to the page. The shortcut sheet says so. | The same keys, with the same notice; its ⌘1…⌘9 are desktop only. |

## Works

| Feature | In the browser | How it was tried |
| --- | --- | --- |
| Pairing (code, link, `/pair#…`) | As the desktop's Add Machine, by address and code. A browser with no machine now opens on the welcome with **Add Machine…** (it drew nothing before). | Paired three scratch servers: on `127.0.0.1` by link, a far one by typing its `*.ts.net` name and code (behind a TLS proxy standing in for `tailscale serve`), and an older one by link (below). A fresh browser showed the welcome. |
| Threads: composer, sending, timeline, tool calls, permissions, Stop | Shared code. Clicking Stop or Send did nothing in the browser (each dispatched its key's action from the composer's focus, which the press takes away); they now act directly. | Mock prompts `hello`, `permission` (answered with ⌘Y), `running` (stopped with Escape, and after the fix by a click on Stop), a message sent by a click on Send, `tool-call` (a publish's card). The desktop test `a_click_on_stop_stops_the_turn` clicks Stop. |
| Sidebar, thread cards, Settings and its search | Shared code. | Drew and answered: Settings sections, its search ("background"), thread cards with Pending Approval. Go To, the command palette, Usage and Stats weren't opened feature by feature. |
| Routes | Each thread has a path (`/<machine>/<thread>`), as do `/settings` and `/workspaces`. Opening a thread pushes a history entry, the browser's Back and Forward move between them, a reload or a pasted link opens the same thread once the machine connects, and the tab's title is the thread's. As t3code's `/$environmentId/$threadId`. | Back/Forward between two threads and Settings; reload at a thread's path; renamed a thread and read `document.title`. |
| Notifications for threads needing attention | The browser's `Notification`, shown only while the page isn't the focused, visible one, after the permission asked for by Settings › Notifications' switch; clicking one focuses the tab and opens the thread. As t3code's. | With the permission granted and the page unfocused, a finished turn posted one and its click opened the thread. |
| Waiting count on the tab | The favicon gets a red badge with the number of threads waiting, as t3code's. | Rendered the favicon's SVG. |
| A fallback font for symbols | A browser gives a page no system fonts, so prompt and TUI symbols (➜ ⏺ ⎿, braille, box drawing, powerline) showed as boxes. On the first glyph the bundled fonts lack, the page loads JuliaMono (SIL OFL 1.1, 3.3 MB, `site/web/fonts/`), once; t3code loads Symbols Nerd Font the same lazy way. | A terminal with oh-my-zsh's ➜ prompt; the font's request and the redrawn glyphs. |
| Opening a machine's file (links in threads, a skill's Open, Open as Markdown) | On a machine on this device (`127.0.0.1`), through its server with the system, as the desktop does (`BrowserFilesRequest::OpenWithSystem`). Elsewhere the server reads it (up to 64 MB) and the page shows it in a new tab: pictures, PDFs, video and audio as themselves, text as plain text (HTML and SVG too, so a file can't script the page's origin, which keeps device tokens), anything else as a download. As t3code splits on `local-exec`. | On the far machine: a markdown link opened a tab of `text/plain` with the file's text, an attached PNG's link one of `image/png` (127 bytes, as on disk), Open as Markdown the thread's markdown, a shared skill's Open its `SKILL.md`. On this device's machine the link goes to its server (not clicked: it opens an app on the user's screen). |
| Revealing a folder or file | On a machine on this device, through its server (`open -R`, `explorer /select,`, the folder with `xdg-open`). Hidden elsewhere. | Shown for the loopback machine, absent from the far machine's Open In menu and thread panel (not clicked on loopback, for the same reason). Server test `browsers_read_the_machines_files_and_keep_project_icons_there`. |
| Open In an editor | On a machine on this device, its server's editors; none on another computer, as t3code lists editors only with its local server. | The loopback machine's menu listed Zed; the far machine's said "No editor found" with Copy Path, whose path reached the clipboard. |
| A project's icon from this device | Choose from This Device… picks a picture in the browser and the machine keeps it (`ImportProjectIcon`, in `project-icons/` of its data directory, named by its hash, pictures only). | Picked a PNG: `project-icons/c441b59eb0eec1543ef0025c.png` appeared on the far machine and the sidebar showed it. |
| Pasting and dropping files on the composer | Pictures attach as images when the agent takes them (GPUI's paste, and drops); other files, and pictures for an agent that doesn't, upload to the thread's machine as the desktop's attachments do. A dropped folder says it can't be. | Pasted a text file and dropped a PNG and a CSV: each became a chip, and sending put them in the far machine's `attachments/` and the mock's echo named them. |
| Clipboard | Copy through the async Clipboard API, paste through the browser's paste event (needs a secure context, which agent.1lc.uz is). | Copy Path's text read back with `navigator.clipboard.readText()`; ⌘V put clipboard text in the composer. |
| Keys | ⌘ in a Mac's browser, Ctrl elsewhere: the web platform names the host and `secondary!` is GPUI's `secondary-` there; platform-specific bindings and hints ask the host, not the build (wasm counted as Linux before, so a Mac's browser had Ctrl keys and Ctrl hints). | In headless Chromium with a Mac user agent: ⌘A selected the composer's text, ⌘N opened a new thread at its own route, a permission row offered ⌘Y and ⌥⌘Z, and ⌘Y answered it. |
| Reconnecting | The connection loop retries as the desktop's does, and the browser's `online` and the page becoming visible again wake it at once (GPUI's `on_system_wake`), as t3code's does. While it's away the thread says the machine is offline. | Cut the far machine's connection: the thread showed it offline and retries backed off to 32 s. With the machine back, going offline and online reconnected in 0.4 s, and `visibilitychange` in 0.3 s. |
| Sounds and Read aloud | `<audio>` and `speechSynthesis`. | Letting go of the volume slider played the finished sound at that volume (the play wasn't refused); Read aloud spoke the reply and a second click cancelled it. |
| Export… of an artifact | A download of the document's markdown. | A published document's card › Export… downloaded `Report.md` with the document's text. Open in the Browser opened it at the machine's own address (`https://<machine>/a/<id>`), whose page answered. |
| Diffs with a background picture | As the desktop: added lines are the theme's color made see-through over the editor's (`window_background::see_through`), so over a picture they take its color. | With a pink picture, an added line drew (207, 211, 210), and the overlay arithmetic gives (206, 213, 210): WebGL blends as the desktop does. Its gray is the design's, the same on the desktop, not the browser's. |
| Updating an older server, pairing with one | The bare protocol over the WebSocket: Update has the server download the page's release itself and hand off to it. Pairing now redeems the code on a bare connection, which a server of any protocol version answers, so a browser pairs with an older server and then offers its update; it used to fail the pairing on the version. | A scratch server built as 0.4.9 with protocol 1, its releases a fake one on loopback (`AGENTZ_RELEASES_URL`) holding the current server. Paired by link (it showed as needing an update, with Update in the title bar), Update › Update: the server fetched the release, its `SHA256SUMS` and the gzipped server, installed it (the same SHA-256 as the current build), handed off, and the page connected to the new 0.5.0 server with Update gone. |
| Installing as an app | `manifest.webmanifest` (standalone, the icon, theme color), as t3code's. | The page links the manifest and it's served as JSON (`display: standalone`); installing wasn't tried (headless has no install prompt). |

## Phones and touch

Not redesigned (the task said not to). What a phone layout would need, from t3code's (the
sidebar becomes a sheet below 768 px, `SIDEBAR_MOBILE_QUERY`; safe-area insets on the edges):

- The sidebar as an overlay below about 768 px, opened from a button in the thread header,
  closing once a thread is picked.
- Panels (diff, terminal, Workspaces panes) one at a time, full width, in place of side by side.
- Touch: GPUI's web platform turns touches into mouse events, so taps work, but there's no
  hover (thread details, hover-only buttons need a long press or to show always) and no
  momentum scrolling.
- The on-screen keyboard: the composer should stay above it (`visualViewport`), and the page
  should use `env(safe-area-inset-*)` around the notch.
- Text size: a larger default below that width.

## Chrome's Local Network Access

A page from agent.1lc.uz (public) connecting to `ws://127.0.0.1` is a request to the local
network, which Chrome 14x asks the user to allow once per site. Headless Chromium refuses it
outright (`ERR_BLOCKED_BY_LOCAL_NETWORK_ACCESS_CHECKS`) unless the permission is granted, so
the tests grant `local-network-access`. Machines reached by their Tailscale names (`wss://`,
public names) aren't affected.
