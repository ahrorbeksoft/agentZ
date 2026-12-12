# Updates: design decisions

Picked on the design board (`design/updates/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Learning of a new release: Not decided yet

*The app*

**Today:** It never looks. You learn of a release elsewhere and run `site/install.sh` again, which takes the latest GitHub release, checks it against `SHA256SUMS` and replaces `/Applications/agentZ.app` (on Linux `~/.local/agentz.app`), then says “quit and reopen it”. The app already reads its own release for other machines’ servers (`remote_server_binary`, cached in `remote-servers/<tag>/`).

## 2. Where an update shows: Not decided yet

*The app*

**Today:** Only outdated servers show: each as its machine’s icon at the right of the title bar with an accent dot, “devbox1 · Update available / Runs an older agentz-server” in its tooltip, a click opening Settings › Machines (`title_bar.rs` `render_connection_status`). There Update Server and Update All update them.

## 3. One Update for everything, or separate: Not decided yet

*The app*

**Today:** Servers only: Update Server per machine and Update All on Settings › Machines, which hand off live (a turn that can’t be handed over yet, starting or logging in, asks “Stop the running turns and update?”). The app itself is reinstalled by hand. The app is only a window onto its servers, so quitting it stops nothing.

## 4. Installing the app and restarting: Not decided yet

*The app*

**Today:** `install.sh` does it from a shell: on a Mac it mounts the DMG for the chip, copies `agentZ.app` out with `ditto` into `/Applications` (curl doesn’t quarantine it, so the self-signed bundle opens with no notarization); on Linux it unpacks the tar.xz into `~/.local/agentz.app`. You quit and reopen. Windows is the Windows round’s.

## 5. The version and Check for Updates: Not decided yet

*The app*

**Today:** Nowhere for the app. Settings › Machines shows a server’s version only when it’s older; the agentZ menu has Settings… and Quit agentZ (`main.rs` `set_menus`).

## 6. What changed in a release: Not decided yet

*The app*

**Today:** Nowhere in the app; the GitHub release page has them (`gh release create --generate-notes` in `release.yml`).

## 7. How a server gets its new version: Not decided yet

*Servers*

**Today:** Update Server (`machines_page.rs` `update_server`) uploads the server over SSH to `~/.agentz/server/` (the app’s copy of `agentz-server-<target>.gz`, downloaded from its own release and checked against `SHA256SUMS`), then sends `Request::HandOff`: the running server starts the binary now at its path, hands it its socket, terminals and agents, and exits. This Mac’s server hands off to the binary in the app’s bundle. A machine with no SSH has no way to get a new binary.

## 8. agentz-server update in a terminal: Not decided yet

*Servers*

**Today:** `agentz-server update` hands off to the binary already at the server’s path (after a `cargo build`, or an upload): “Updated the server: pid 4121 handed its terminals and agents to pid 5530 (0.5.1).”, or the reason it couldn’t with the old server still running. It never downloads.

## 9. A server too old to talk to: Not decided yet

*Servers*

**Today:** The handshake carries `PROTOCOL_VERSION` (1, never raised); a mismatch makes the server refuse with “the server speaks protocol version 1, the client 2”, shown as Needs attention. A different version with the same protocol connects, and the first message one side doesn’t know is a protocol error that drops the connection, which then reconnects and drops again (`connection.rs`, Protocol in `docs/architecture.md`).

## 10. When an update fails: Not decided yet

*When it goes wrong*

**Today:** Only a failed hand-off is handled: the old server keeps its terminals and agents, and the app asks at once “Couldn’t hand over to the new server · The server on devbox1 is still v0.5.0, so nothing stopped. Restarting starts v0.5.1 and stops 2 running turns and 5 terminals.” with Keep Running or Restart Server… (`ConfirmRequest::restart_after_failed_handoff`). `agentz-server update` prints the same reason and exits with an error.
