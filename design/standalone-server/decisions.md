# Server without the app: design decisions

Picked on the design board (`design/standalone-server/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Installing a server alone: Not decided yet

*Install*

**Today:** `site/install.sh` installs only the app. On Linux with no desktop session it stops: “this isn’t a desktop session, so there’s no app to install”, and says the app installs its server over SSH. That upload puts it at `~/.agentz/server/agentz-server` (`agentz_client/src/ssh.rs`, `INSTALL_DIRECTORY`), one path for every version because a server hands off to the binary at its own path. It isn’t on `PATH`.

## 2. Updating a server with no app: Not decided yet

*Install*

**Today:** Only from an app: over SSH it uploads its own binary when the SHA-256 differs (`ssh/connect.rs`), then Update Server, or `agentz-server update` on the machine, has the running server hand its terminals and agents to the binary now at its path (`handoff.rs`). When a turn can’t be handed over, `update` refuses and names it.

## 3. Starting at boot, with Update Server’s handoff: Not decided yet

*Boot*

**Today:** Start at login (`crates/app/src/login_item.rs`): a launch agent on macOS, an XDG autostart entry on Linux, that runs `agentz-server start` once; nothing restarts it. Elsewhere the server starts on demand (`proxy`, the app), detached in its own process group. Update Server: the old server starts `agentz-server run --handoff` itself, as its own child, hands it the socket, terminals and agents, and exits (`handoff.rs`).

## 4. agentz-server status: Not decided yet

*Command line*

**Today:** There’s no `status`. `agentz-server --version` prints the binary’s version; `stop` and `update` print the server’s pid. The server already tells any client, as it connects, its version, pid, protocol, capabilities, the build hash it was installed with and when its binary changed (`ServerWelcome` in `agentz_protocol/src/messages.rs`), and logs to `~/.agentz/logs/server.log`.

## 5. The commands: Not decided yet

*Command line*

**Today:** `crates/agentz_server/src/main.rs`: `run` (the default), `start`, `proxy`, `stop`, `update`, `mcp-bridge`, `tools`, `call`, and hidden `open-url`. Pairing (`agentz-server pair`, `devices`) is the network access round’s.

## 6. A server already running on this Mac: Not decided yet

*This Mac*

**Today:** The app connects to whatever listens on `server.sock` and starts the `agentz-server` beside itself only when nothing does (`server_client/connection.rs`, `connect_local`). It calls the server outdated when the binary beside the app changed since the server started (`local_server_is_outdated`, by modification time).

## 7. Settings for a server run as a service: Not decided yet

*This Mac*

**Today:** Settings › General › Server: Start at login (“Starts the server when you log in, before agentZ opens, so scripts using agentz-server call can reach it.”), a launch agent running `agentz-server start` once, and Continue after restarts (`settings_page/general.rs`). Machines’ This Mac row has Restart Server… and, when outdated, Update Server (`machines_page.rs`).

## 8. An SSH machine that already runs a server: Not decided yet

*SSH machines*

**Today:** On every connect the app uploads its own server to `~/.agentz/server/agentz-server` when the SHA-256 differs (whatever was there, even newer), then runs `proxy`, which uses the server that listens (`ssh/connect.rs`). A running server of another build shows Update Server; one whose protocol doesn’t match refuses the app.

## 9. Keep an SSH machine’s server running, from the app: Not decided yet

*SSH machines*

**Today:** No: an SSH machine’s server starts when the app connects and runs until it stops or the machine restarts. Servers aren’t stopped from the app.
