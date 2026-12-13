# The next release: what's decided and the order of work

Four design rounds, every topic picked by the user on December 13, 2026. Each round's
`decisions.md` is its spec and its `plan.md` what it stands on; this file only orders them.

| Round | Spec | What it adds |
|---|---|---|
| Server without the app | `standalone-server/decisions.md` | `install.sh --server`, a launcher run as a boot service that follows the handoff, `agentz-server status`, `service install\|uninstall\|restart\|status`, `uninstall`; Settings' Keep running; SSH machines' Service mark and switch |
| Updates | `updates/decisions.md` | The app updates itself from GitHub releases (background download, Restart to Update), one Update in the title bar for the app and every server, servers download their own release (`update --latest`), a protocol gate with updating on the bare connection |
| Network access | `network-access/decisions.md` | Routes (this network, Tailscale, SSH), Found servers, pairing and devices, Sharing page, Tailscale HTTPS; the whole app in a browser at agent.1lc.uz (a Cloudflare Worker serving files), with everything the desktop app has, as t3code's |
| Windows | `windows/decisions.md` | The app and server native on Windows: named pipe, ConPTY shipped, restart-based server updates, setup .exe and install.ps1, SSH both ways |

## Order

1. **Server without the app** (`standalone-server/plan.md` steps 1–4). Everything after
   relies on a server that runs, updates and reports by itself.
2. **Updates** (`updates/plan.md` steps 1–4). Shares the release reading with step 1's
   install script; the protocol gate comes before any new client (browser, Windows).
3. **Network access for apps** (`network-access/plan.md` steps 1–3): listener, pairing and
   devices, Sharing, routes, Bonjour, Tailscale.
4. **The web app** (`network-access/plan.md` step 4 and the agent.1lc.uz section): the app
   built for wasm with every feature, WebSocket transport, the Worker deploy.
5. **Windows** (`windows/plan.md` steps 1–6). Its first step (CI compiling the plain crates
   on Windows) can start any time; the rest after step 2, since it touches the same server
   code.

Builds on this Mac fit about two tasks at a time (8 GB of memory, ~26 GB of disk free on
December 13); the order above keeps at most two running.

## Status (December 13, 2026)

1. Server without the app: built.
2. Updates: built; servers that can't hand off (Windows) restart to update, checked on the
   Windows box.
3. Network access: built; pairing over a real tailnet through `tailscale serve` checked from
   a browser on a Linux box.
4. The web app: built with near parity (`design/web-parity.md`); checked end to end in Chrome
   on the Linux box (pair, add a project, a thread, a terminal). Not yet published to
   agent.1lc.uz: that waits for the user's word.
5. Windows: built and checked on a Windows Server 2022 box (`windows/progress.md`): the
   build, clippy and tests; the setup, `install.ps1`, `update --latest` and the app's own
   update; the server's network listener, Bonjour, discovery and pastures; the Shell row,
   SSH from a Mac to Windows and from Windows to itself, File Explorer and notifications.
   Not seen yet: the release job's Windows build on GitHub, the firewall's prompt, real
   Tailscale there, sounds and Snap layouts (the box has neither), and a Windows app reaching
   a Mac or Linux machine.

Also in this release, from the user's request of December 13: account sync and the Agent
HTTPS exit (`account-sync/decisions.md`), built and joined.

## Open questions

- Phones: t3code's web app has a mobile layout; GPUI's web platform has little touch support.
  The user asked for everything t3code's web has, so a phone layout is likely wanted, but no
  round decided it.
- A headless Mac with no login runs launch agents only after automatic login
  (`standalone-server/plan.md`).
