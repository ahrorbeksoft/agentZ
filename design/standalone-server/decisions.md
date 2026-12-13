# Server without the app: design decisions

Picked on the design board (`design/standalone-server/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Installing a server alone: A. The same script with --server, the app’s path, a link on PATH

*Install*

**Today:** `site/install.sh` installs only the app. On Linux with no desktop session it stops: “this isn’t a desktop session, so there’s no app to install”, and says the app installs its server over SSH. That upload puts it at `~/.agentz/server/agentz-server` (`agentz_client/src/ssh.rs`, `INSTALL_DIRECTORY`), one path for every version because a server hands off to the binary at its own path. It isn’t on `PATH`.

**A. The same script with --server, the app’s path, a link on PATH** (from t3code’s install.sh (a shim in ~/.local/bin), our SSH upload’s path): `curl … | sh -s -- --server`, chosen by itself where there’s no desktop session instead of stopping. It downloads `agentz-server-<target>.gz`, checks it against `SHA256SUMS`, puts it at `~/.agentz/server/agentz-server` (where the app uploads it, so script and app share one file) and links `~/.local/bin/agentz-server` to it, with a line to add that folder to `PATH` if it’s missing (as t3code and herdr do). It ends with what to run next.

## 2. Updating a server with no app: A. Run the script again

*Install*

**Today:** Only from an app: over SSH it uploads its own binary when the SHA-256 differs (`ssh/connect.rs`), then Update Server, or `agentz-server update` on the machine, has the running server hand its terminals and agents to the binary now at its path (`handoff.rs`). When a turn can’t be handed over, `update` refuses and names it.

**A. Run the script again** (from t3code’s and herdr’s install.sh (run again to update)): The same command as installing. It replaces the binary at the same path, and if a server is running it runs `agentz-server update`: the live handoff, turns and terminals kept. When something can’t be handed over it leaves the old server running and says how to finish, as `update` does today.

## 3. Starting at boot, with Update Server’s handoff: A. A launcher that follows the handoff

*Boot*

**Today:** Start at login (`crates/app/src/login_item.rs`): a launch agent on macOS, an XDG autostart entry on Linux, that runs `agentz-server start` once; nothing restarts it. Elsewhere the server starts on demand (`proxy`, the app), detached in its own process group. Update Server: the old server starts `agentz-server run --handoff` itself, as its own child, hands it the socket, terminals and agents, and exits (`handoff.rs`).

**A. A launcher that follows the handoff** (from t3code’s serviceLauncher.ts and bootService.ts): The service runs `agentz-server service run`, a small loop that starts the server and stays. When the server hands off, the launcher follows the new pid instead of restarting it (on Linux it’s the subreaper, so the new server becomes its child once the old one exits; on macOS it watches the pid). If the server dies without handing off, it starts it again after 5 s. Linux: a systemd user unit with linger, so it runs from boot with nobody logged in. macOS: a launch agent with KeepAlive. (t3code’s launcher starts each new version itself; ours follows because our old server starts the new one.)

## 4. agentz-server status: B. Server, work and service, with named problems

*Command line*

**Today:** There’s no `status`. `agentz-server --version` prints the binary’s version; `stop` and `update` print the server’s pid. The server already tells any client, as it connects, its version, pid, protocol, capabilities, the build hash it was installed with and when its binary changed (`ServerWelcome` in `agentz_protocol/src/messages.rs`), and logs to `~/.agentz/logs/server.log`.

**B. Server, work and service, with named problems** (from herdr’s herdr status and t3code’s t3 service status): One screen: whether it runs, since when, its version and binary (and an update waiting), what’s running in it (turns, terminals, agents, connected apps, asked of the server over its socket), the boot service (topic 3), and the log. Under it, each problem by name with the command that fixes it, as t3code’s are (`linger-disabled`, `service-stopped`, `update-installed`, `protocol-mismatch`). `--json` has the same. Exit code 0 running with no problems, 1 not running, 2 running with problems.

## 5. The commands: A. A service group, status and uninstall

*Command line*

**Today:** `crates/agentz_server/src/main.rs`: `run` (the default), `start`, `proxy`, `stop`, `update`, `mcp-bridge`, `tools`, `call`, and hidden `open-url`. Pairing (`agentz-server pair`, `devices`) is the network access round’s.

**A. A service group, status and uninstall** (from t3code’s t3 service install|status|restart|uninstall): `service install` (topic 3’s unit or launch agent, linger on Linux, started now), `service uninstall`, `service restart` (picks up a new launcher too) and `service status`; `status` (topic 4); `uninstall` removes the service, the binary and its link, and keeps `~/.agentz` (it says where). `start` and `stop` go through the service when there is one, so `stop` isn’t undone by it.

## 6. A server already running on this Mac: B. On a Mac with the app, the app’s server

*This Mac*

**Today:** The app connects to whatever listens on `server.sock` and starts the `agentz-server` beside itself only when nothing does (`server_client/connection.rs`, `connect_local`). It calls the server outdated when the binary beside the app changed since the server started (`local_server_is_outdated`, by modification time).

**B. On a Mac with the app, the app’s server** (from new (keeps the bundle’s identity for macOS permissions)): Where the app is installed, the boot service, Start at login and `~/.local/bin/agentz-server` all run the binary in the bundle, `/Applications/agentZ.app/Contents/MacOS/agentz-server`, and the script’s `--server` links to it instead of downloading. Updating the app updates the server’s file; the title bar offers Update Server as now. A Mac without the app (a mini in a closet) uses `~/.agentz/server`, as Linux does. A server running from elsewhere shows its path on This Mac’s row, and Update Server hands it to the app’s binary.

**Changed December 14, 2026 (the bundle's layout, still inside it):** the binary is now the background-only helper `/Applications/agentZ.app/Contents/Helpers/agentz-server.app/Contents/MacOS/agentz-server` (bundle id `dev.agentz.agentZ.server`), and `Contents/MacOS/agentz-server` is a link to it, which the boot service, `~/.local/bin` and the script still name. Started as the app's child, the server kept agentZ in the Dock "Running in Background" after quitting it, so `start`, `service install` and `service restart` now run inside the helper, opened with `open` (`crates/agentz_server/src/helper_app.rs`; Starting the server as the app's helper in `docs/architecture.md`). Update Server hands over to the helper's file.

## 7. Settings for a server run as a service: A. The switch installs the service

*This Mac*

**Today:** Settings › General › Server: Start at login (“Starts the server when you log in, before agentZ opens, so scripts using agentz-server call can reach it.”), a launch agent running `agentz-server start` once, and Continue after restarts (`settings_page/general.rs`). Machines’ This Mac row has Restart Server… and, when outdated, Update Server (`machines_page.rs`).

**A. The switch installs the service** (from t3code’s t3 service install): The same row, “Keep running”: on runs `agentz-server service install` (topic 3: started at login and restarted if it stops), off runs `service uninstall`. It reads the service’s state, so one set up from a shell shows on, and its line says how it runs.

## 8. An SSH machine that already runs a server: A. Use it; update it as now; say it’s a service

*SSH machines*

**Today:** On every connect the app uploads its own server to `~/.agentz/server/agentz-server` when the SHA-256 differs (whatever was there, even newer), then runs `proxy`, which uses the server that listens (`ssh/connect.rs`). A running server of another build shows Update Server; one whose protocol doesn’t match refuses the app.

**A. Use it; update it as now; say it’s a service** (from t3code’s adopted servers, today’s upload): The app uses the server that runs, through `proxy`. With topic 1’s shared path, its upload is the same file the script installs, so Update Server works as now. The row says how it runs: “SSH root@proton · Service · Connected”.

## 9. Keep an SSH machine’s server running, from the app: A. A switch in the machine’s dialog

*SSH machines*

**Today:** No: an SSH machine’s server starts when the app connects and runs until it stops or the machine restarts. Servers aren’t stopped from the app.

**A. A switch in the machine’s dialog** (from new (runs topic 5’s service install over SSH)): Edit… on devbox1 gets “Keep running at boot”, which runs `agentz-server service install` there (or `uninstall`). A problem it reports shows under it with the command to run there, such as linger, which may need `sudo`.
