# Server without the app: plan

What `agentz-server` needs in order to run on a machine with no app (installed by itself,
started at boot, inspected from a shell), what the app needs in order to work with a server
that's already there, and what `agentz-server status` reads. The design round in this folder
picks what it looks like; this is what it stands on. The plan assumes the recommended picks
(topics 1 A, 3 A, 4 B, 5 A, 6 B) and says where another pick changes it. t3code
(`scripts/install.sh`, `apps/server/src/serviceLauncher.ts`, `cloud/bootService.ts`,
`cli/service.ts`) and herdr (`src/cli/status.rs`, `platform/macos/launchd_spawn.rs`) are the
models.

## What there is today

- **Installing:** `site/install.sh` installs only the app. A server reaches another machine
  only through the app's SSH upload to `~/.agentz/server/agentz-server`, with the SHA-256
  beside it (`agentz_client/src/ssh.rs`, `ssh/connect.rs`). It isn't on `PATH`.
- **Starting:** `agentz-server start` spawns `run` in its own process group, logging to
  `logs/server.log`, and returns once the socket answers (`agentz_server/src/main.rs`). The app
  (`server_client/connection.rs`, `connect_local`) and `proxy` call it when nothing listens.
  `login_item.rs` runs it once at login: a launch agent (`RunAtLoad`, `AbandonProcessGroup`) on
  macOS, an XDG autostart entry on Linux, which only a desktop login runs.
- **Handoff:** `Request::HandOff` makes the running server start the binary at its own path as
  `run --handoff` (its own child, its own process group), send it the sockets, PTYs and agent
  pipes, and exit (`handoff.rs`). Agents and terminals outlive the old server; nothing that
  started the old server is told.
- **What a client learns:** `ServerWelcome` has the protocol and server version, pid,
  capabilities, the installed build's SHA-256 (`build`) and the binary's modification time
  (`binary_modified`). The app calls this Mac's server outdated by modification time against
  the binary beside the app, and an SSH machine's by the SHA-256 it uploaded.

## Installing (topics 1, 2)

- `install.sh --server`, chosen by itself on Linux without `DISPLAY` or `WAYLAND_DISPLAY`
  (today it fails there). It reuses the script's `download`, `verify` and `has_asset` with the
  release's `agentz-server-<rust target>.gz`, which `release.yml` already publishes.
- It writes `~/.agentz/server/agentz-server` and `agentz-server.sha256` exactly as the SSH
  upload does (same names, so the app's SHA-256 check sees the same file), then links
  `~/.local/bin/agentz-server` to it. When `~/.local/bin` isn't on `PATH`, it prints the line
  to add it, as t3code's and herdr's scripts do. When something else named `agentz-server` is
  there and isn't our link, it stops, as t3code does.
- On a Mac with `/Applications/agentZ.app` (topic 6 B), `--server` links
  `~/.local/bin/agentz-server` to the bundle's binary and downloads nothing.
- The install folder is `~/.agentz/server` whatever `AGENTZ_DATA_DIR` says, as the SSH
  upload's (`INSTALL_DIRECTORY`); the server's own data follows `paths::data_dir()` as today.
- Updating (topic 2 A): the same command replaces the file through a temporary file and
  `mv` (the running server keeps its open copy), then runs `agentz-server update` if a server
  answers, and passes its outcome and exit code through.

## Starting at boot (topic 3)

### The launcher

`agentz-server service run` is what the service manager runs. It never serves itself:

1. It starts `agentz-server run` (the binary at its own path), stdout and stderr to
   `logs/server.log` (the same rotation as `start`'s `open_log`).
2. It learns the server's pid from the welcome on `server.sock` and watches it. On Linux it
   sets `PR_SET_CHILD_SUBREAPER` first, so when a server hands off and exits, the new server
   (a child of the old one) is reparented to the launcher and can be waited for. On macOS
   there's no subreaper: it watches the pid with kqueue (`EVFILT_PROC`, `NOTE_EXIT`).
3. When the watched server exits, it connects to `server.sock`. A different pid answering
   means a handoff: it follows that pid. Nothing answering means a crash or a stop: it starts
   `run` again after 5 seconds, unless the stop was asked for.
4. An asked-for stop (`agentz-server stop`, `service uninstall`) leaves
   `server/.service-stopping` before the server is told to shut down, as t3code's launcher
   does, so the launcher exits instead of restarting it; the service manager then sees a clean
   exit.
5. A server that's already listening when the launcher starts (the app started one before the
   service was installed) is adopted the same way: watched, not replaced.

t3code's launcher differs on one point: it starts each new version itself (a trial child it
commits or rolls back). Ours follows the handoff instead, because our old server starts the
new one and passes it the sockets, PTYs and agent pipes directly; changing that would change
the handoff.

The launcher's own code is what was installed when it started; it updates on
`service restart` or the next boot. `status` reports `launcher-outdated` when the binary's
version differs from the launcher's (t3code's `restart-pending`).

### Files

- **Linux:** `~/.config/systemd/user/agentz-server.service`:
  ```ini
  [Unit]
  Description=agentZ server
  StartLimitIntervalSec=300
  StartLimitBurst=5

  [Service]
  Type=simple
  ExecStart=%h/.agentz/server/agentz-server service run
  Restart=always
  RestartSec=5
  # The launcher marks an asked-for stop before it signals the server; the rest
  # (agents, terminals) is killed only at the stop timeout.
  KillMode=mixed

  [Install]
  WantedBy=default.target
  ```
  `service install` runs `systemctl --user daemon-reload`, `enable --now` and
  `reset-failed`, then checks linger (`loginctl show-user --property=Linger --value`); when
  it's off it tries `loginctl enable-linger --no-ask-password` itself, as t3code does, and
  reports `linger-disabled` with the `sudo` command when that's refused. With
  `AGENTZ_DATA_DIR` set, the unit is `agentz-server-<suffix>.service` with
  `Environment=AGENTZ_DATA_DIR=…`, as `login_item.rs` names scratch login items.
- **macOS:** `~/Library/LaunchAgents/dev.agentz.server.plist` (the login item's label, which
  it replaces): `ProgramArguments` `[<binary>, service, run]`, `RunAtLoad`, `KeepAlive` true,
  `ThrottleInterval` 5, `ProcessType` Interactive, `AbandonProcessGroup` true, stdout and
  stderr to `logs/server.log`. Installed with `launchctl bootstrap gui/<uid>`, removed with
  `bootout`. A launch agent runs from login, not boot; a Mac without a login (a headless mini)
  needs automatic login, which the row and `status` say. A LaunchDaemon would run from boot
  but as root, outside the user's keychain and logins, so it isn't offered.
- **Windows:** t3code uses Task Scheduler (a logon trigger and a one-minute repeat). The
  Windows round decides it.

### The login item

`login_item.rs` goes away: Settings › General's switch (topic 7) runs `service install` and
`service uninstall` through the server binary beside the app, and reads `service status` to
show its state. A login item left from before is replaced by the service's plist of the same
label.

### `start`, `stop` and `update` with a service

- `start`: with a service installed, `systemctl --user start` / `launchctl kickstart`; else as
  today.
- `stop`: marks the stop for the launcher, then `Request::Shutdown` as today.
- `update` and Update Server: unchanged. The launcher follows the new pid.
- Restart Server (the app) and `service restart`: stop as above, then start through the
  service.

If topic 3 picks B (detached, no service manager), the launcher goes away: the unit is a
oneshot with `RemainAfterExit=yes` running `start`, and on macOS `start` leaves the launchd
job (a one-shot job, then fork and `setsid`) as herdr's `launchd_spawn.rs` does. If it picks
C, the server sends `MAINPID=` and `READY=1` over `NOTIFY_SOCKET` after a handoff, and the
plist uses `KeepAlive` `SuccessfulExit` false.

## `agentz-server status` (topic 4)

Read without starting anything:

| Line | Where it comes from |
| --- | --- |
| Running, pid, version | `server.sock`: connect, read `ServerWelcome` (`connect_cli`) |
| Up since | `Request::ServerStatus` (new): the server's start time |
| Binary, update installed | `current_exe()` (followed through the link), its version (`--version`), and `build`/`binary_modified` from the welcome against the file now |
| Running in it | `Request::ServerStatus`: turns in progress, live terminals, agent processes, connected clients (kind and machine name from their hello) |
| Service | the unit or plist file; `systemctl --user is-enabled` / `is-active`, `loginctl` linger; `launchctl print gui/<uid>/dev.agentz.server` |
| Log | `paths::server_log_file()` |
| Protocol | the welcome's `protocol_version` against this binary's, and `welcome.error` |

Named problems, each with the command that fixes it: `not-running`, `service-stopped`,
`service-disabled`, `linger-disabled`, `update-installed` (the binary on disk is newer than
the running server: `agentz-server update`), `launcher-outdated` (`service restart`),
`protocol-mismatch` (the running server refuses this binary's protocol: `update`, or `stop`),
`socket-stale` (the socket exists but nothing answers: `start` cleans it up).

`--json` prints the same as one object (`running`, `pid`, `version`, `up_since`, `binary`,
`installed_version`, `work`, `clients`, `service`, `log`, `problems: [{name, text, fix}]`).
Exit code 0 running with no problems, 1 not running, 2 running with problems.

## The app (topics 6–9)

- **This Mac (6 B):** the app keeps connecting to whatever listens. With the app installed,
  the service, the link and the app all use the bundle's `agentz-server`, so the binary is
  the one macOS permissions (`mac_permissions.rs`) are granted to. A server running from
  another path (the welcome gains `executable`, the running binary's path) shows that path
  on This Mac's row; Update Server sends `Request::HandOff` with that path (new field
  `executable: Option<PathBuf>`) so it hands over to the app's binary.
- **Settings (7 A):** the switch reads and writes the service through `agentz-server service
  status --json` / `install` / `uninstall`, run from the binary beside the app.
- **SSH machines (8 A):** connecting is unchanged (one path, so the script's file and the
  upload are the same). The welcome gains `service: bool` (the server runs under a launcher:
  `AGENTZ_SERVICE=1` in its environment from `service run`), shown on the row.
- **Boot over SSH (9 A):** the machine dialog's switch runs
  `ssh <host> ~/.agentz/server/agentz-server service install|uninstall` and
  `service status --json` through the machine's shared connection, and shows the problems it
  returns.

## Order of work

1. `status` (local reads and the welcome), with `--json` and exit codes.
2. `service run` (the launcher), `service install|uninstall|restart|status`, `uninstall`;
   `start`/`stop` through the service.
3. `install.sh --server` and its update path.
4. The app: `executable` in the welcome and `HandOff`, Settings' switch on the service, the
   row's Service word, the machine dialog's switch.
5. `docs/architecture.md`: Lifetimes, Releases and installing, Machines over SSH (Start at
   login).

## Open questions

- A Mac with no login (a headless mini) runs launch agents only after automatic login; is
  that enough, or is a LaunchDaemon wanted there despite running as root?
- `uninstall` keeps `~/.agentz` (threads, accounts, logins). Whether to offer `--purge` is
  left out until asked.
