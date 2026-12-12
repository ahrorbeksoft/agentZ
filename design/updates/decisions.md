# Updates: design decisions

Picked on the design board (`design/updates/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Learning of a new release: A. Download in the background, then Restart to Update

*The app*

**Today:** It never looks. You learn of a release elsewhere and run `site/install.sh` again, which takes the latest GitHub release, checks it against `SHA256SUMS` and replaces `/Applications/agentZ.app` (on Linux `~/.local/agentz.app`), then says “quit and reopen it”. The app already reads its own release for other machines’ servers (`remote_server_binary`, cached in `remote-servers/<tag>/`).

**A. Download in the background, then Restart to Update** (from Zed’s auto_update (poll hourly, download, install, “Restart to Update”)): The app asks GitHub for the latest release 15 seconds after it starts, every hour and right after the Mac wakes (t3code’s timing). When it’s newer, it downloads the app for this Mac’s chip, checks it against the release’s SHA256SUMS and installs it beside the running one (topic 4). Only then does anything show: Restart to Update.

## 2. Where an update shows: C. One Update in the title bar, the list on hover

*The app*

**Today:** Only outdated servers show: each as its machine’s icon at the right of the title bar with an accent dot, “devbox1 · Update available / Runs an older agentz-server” in its tooltip, a click opening Settings › Machines (`title_bar.rs` `render_connection_status`). There Update Server and Update All update them.

**C. One Update in the title bar, the list on hover** (from Zed’s button, with t3code’s hover preview; new merge): One “Update” button in the title bar covers the app and every outdated server, so outdated servers lose their own marks (offline and needing-attention marks stay). Hovering it lists what will update, as B’s popover; clicking starts it (topic 3).

## 3. One Update for everything, or separate: A. One Update, listed in a dialog first

*The app*

**Today:** Servers only: Update Server per machine and Update All on Settings › Machines, which hand off live (a turn that can’t be handed over yet, starting or logging in, asks “Stop the running turns and update?”). The app itself is reinstalled by hand. The app is only a window onto its servers, so quitting it stops nothing.

**A. One Update, listed in a dialog first** (from t3code’s UpdateEverythingDialog and useUpdateEverything): Update opens “Update 4 machines?”: each with its versions, the app marked “restarts last”, and the machines skipped with why (switched off, offline, no way to get the release). Servers move to the app’s new version, then the app restarts. Its footer says what t3code can’t: nothing stops.

## 4. Installing the app and restarting: A. Installed once downloaded; Restart only relaunches

*The app*

**Today:** `install.sh` does it from a shell: on a Mac it mounts the DMG for the chip, copies `agentZ.app` out with `ditto` into `/Applications` (curl doesn’t quarantine it, so the self-signed bundle opens with no notarization); on Linux it unpacks the tar.xz into `~/.local/agentz.app`. You quit and reopen. Windows is the Windows round’s.

**A. Installed once downloaded; Restart only relaunches** (from Zed’s auto_update (Installing, then Restart to Update)): Right after the check, the new app replaces the old one at its place (renamed in, the old bundle moved aside and removed after the restart); the running app goes on from memory. Restart to Update quits and opens the new one at once, and quitting any other way gets you 0.5.1 next time. This Mac’s server comes from the same bundle, so it hands off to 0.5.1 as the app returns.

## 5. The version and Check for Updates: D. A and C

*The app*

**Today:** Nowhere for the app. Settings › Machines shows a server’s version only when it’s older; the agentZ menu has Settings… and Quit agentZ (`main.rs` `set_menus`).

**D. A and C** (from Zed (both)): The Updates section in General, and Check for Updates… in the agentZ menu on a Mac.

## 6. What changed in a release: C. A notice after restarting

*The app*

**Today:** Nowhere in the app; the GitHub release page has them (`gh release create --generate-notes` in `release.yml`).

**C. A notice after restarting** (from Zed’s auto_update_ui (“Updated to Zed …”, View Release Notes)): The first launch of 0.5.1 shows “Updated to agentZ 0.5.1” in the corner with Release Notes, which opens the GitHub release, and goes away by itself.

## 7. How a server gets its new version: A. The server downloads its own; the app sends it as the fallback

*Servers*

**Today:** Update Server (`machines_page.rs` `update_server`) uploads the server over SSH to `~/.agentz/server/` (the app’s copy of `agentz-server-<target>.gz`, downloaded from its own release and checked against `SHA256SUMS`), then sends `Request::HandOff`: the running server starts the binary now at its path, hands it its socket, terminals and agents, and exits. This Mac’s server hands off to the binary in the app’s bundle. A machine with no SSH has no way to get a new binary.

**A. The server downloads its own; the app sends it as the fallback** (from Zed’s remote server (downloaded on the host, uploaded when it can’t)): Update asks the server to fetch 0.5.1 itself: it downloads its `agentz-server-<target>.gz` from GitHub beside its binary, checks `SHA256SUMS`, renames it over itself and hands off. Only if it can’t reach GitHub does the app send the binary, over SSH as today or over the agentZ connection. The row shows where it is.

## 8. agentz-server update in a terminal: A. update --latest [version]

*Servers*

**Today:** `agentz-server update` hands off to the binary already at the server’s path (after a `cargo build`, or an upload): “Updated the server: pid 4121 handed its terminals and agents to pid 5530 (0.5.1).”, or the reason it couldn’t with the old server still running. It never downloads.

**A. update --latest [version]** (from herdr’s herdr update, t3code’s t3 update [version]): Plain `update` stays as it is. `--latest` asks GitHub for the newest release (or the version given), downloads this machine’s server beside the binary, checks `SHA256SUMS`, renames it into place and hands off, printing each step.

## 9. A server too old to talk to: A. Gate on the protocol version, update on the bare connection

*Servers*

**Today:** The handshake carries `PROTOCOL_VERSION` (1, never raised); a mismatch makes the server refuse with “the server speaks protocol version 1, the client 2”, shown as Needs attention. A different version with the same protocol connects, and the first message one side doesn’t know is a protocol error that drops the connection, which then reconnects and drops again (`connection.rs`, Protocol in `docs/architecture.md`).

**A. Gate on the protocol version, update on the bare connection** (from t3code’s compatibility.ts and outdatedHostUpdate.ts): The protocol version goes up whenever messages change incompatibly. The handshake and two requests (update to a version, hand off) stay the same forever, so a server with another protocol still takes them: its row says “Needs an update to connect · runs 0.5.0” with Update Server, and its threads dim with “Update proton to open”.

## 10. When an update fails: D. A, with today’s dialog for a failed hand-off

*When it goes wrong*

**Today:** Only a failed hand-off is handled: the old server keeps its terminals and agents, and the app asks at once “Couldn’t hand over to the new server · The server on devbox1 is still v0.5.0, so nothing stopped. Restarting starts v0.5.1 and stops 2 running turns and 5 terminals.” with Keep Running or Restart Server… (`ConfirmRequest::restart_after_failed_handoff`). `agentz-server update` prints the same reason and exits with an error.

**D. A, with today’s dialog for a failed hand-off** (from t3code’s capsule, herdr’s failed live handoff (today)): Download, checksum, install and not-back failures show on the button and its list with Retry (A). A failed hand-off still asks at once, as today, because it needs a decision: keep the old server running, or restart into the new one and stop what runs.
