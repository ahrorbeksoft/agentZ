# Windows: design decisions

Picked on the design board (`design/windows/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Window frame and title bar: Not decided yet

*Window*

**Today:** Nothing builds for Windows today. `crates/gpui_windows` (GPUI’s Windows platform, Direct3D 11 through `gpui_d3d11`) is copied from Zed and named by `gpui_platform`, but no build of the app has used it. On macOS the title bar is agentZ’s with the traffic lights; on Linux agentZ draws its own frame where the desktop leaves it to the app (`window_decorations.rs`, `Shell::render_title_bar`, Zed’s `client_side_decorations`): buttons laid out as the desktop says, double-click to maximize, right-click for the window menu.

## 2. Menus: Not decided yet

*Window*

**Today:** macOS has the app menu (Settings, Check for Updates, Quit, …) in the screen’s menu bar. Linux has none: every item has a key, a button or a command in the palette (Linux in `docs/architecture.md`).

## 3. Keyboard shortcuts: Not decided yet

*Window*

**Today:** The app binds `secondary-…` keys (Cmd on macOS, Ctrl elsewhere: `KeyBinding::new` with `text_input::secondary!`), so a Windows build gets Linux’s keys as they are: Ctrl in place of Cmd, and in terminals Zed’s Linux keys (Ctrl-Shift-C/V/A/F; Ctrl-B, -D, -W, … go to the shell), Workspaces with Ghostty’s Linux keys (Linux in `docs/architecture.md`).

## 4. Installing on Windows: Not decided yet

*Installing and the server*

**Today:** Releases have a DMG per Mac chip and a Linux `.tar.xz` (`.github/workflows/release.yml`); `site/install.sh` installs the app on a Mac or Linux. Nothing is built for Windows. agentZ has no code-signing certificate Windows trusts: an unsigned `.exe` downloaded in a browser gets SmartScreen’s “Windows protected your PC” (herdr lists the same: “Signed binary / SmartScreen avoidance: unsupported”).

## 5. Where data lives: Not decided yet

*Installing and the server*

**Today:** `paths::data_dir` (`crates/paths/src/paths.rs`) picks macOS’s folder on a Mac and `~/.agentz` everywhere else, so a Windows build would use `C:\Users\sam\.agentz`. Over SSH the app uploads the server to `~/.agentz/server/`.

## 6. How the app and the CLI reach the server: Not decided yet

*Installing and the server*

**Today:** The server listens on a Unix socket, `server.sock` in the data folder (`agentz_server/src/main.rs`, `handoff.rs`; `agentz_client.rs` connects with `tokio::net::UnixStream`), and only its owner can open it (0600). Over SSH, `agentz-server proxy` joins ssh’s stdio to it. The pages server is HTTP on 127.0.0.1 with a token (`pages.rs`), which works on Windows as it is.

## 7. Starting the server at login: Not decided yet

*Installing and the server*

**Today:** The app starts the server on demand, detached (`agentz-server start`: a new process group, `agentz_server/src/main.rs`). Start at login (`app/src/login_item.rs`) is a launch agent on macOS and an XDG autostart entry on Linux, each running `agentz-server start` once.

## 8. Updating the server without a live handoff: Not decided yet

*Installing and the server*

**Today:** The live handoff (`handoff.rs`, `server/hand_off.rs`, `terminals/pty.rs`) passes the listening socket, the PTYs and agents’ pipes over a Unix socket with `SCM_RIGHTS`; nothing like it exists on Windows, and herdr says so (“Live server handoff: unsupported”). What exists already: Continuing after restarts (`server/restarts.rs`, t3code’s) continues cut-short turns, and agent CLIs in terminals resume (`agent_resume.rs`). A running `.exe` can’t be overwritten on Windows, only renamed.

## 9. The default shell: Not decided yet

*Terminals and agents*

**Today:** Terminals run the login shell from `$SHELL` through `/usr/bin/env` (`terminals.rs`), and the server reads the login shell’s environment at start (`util::load_login_shell_environment`, `main.rs`). Windows has no `$SHELL` and no login shell.

## 10. Choosing another shell: Not decided yet

*Terminals and agents*

**Today:** There is no shell setting on any platform: Mac and Linux follow the login shell.

## 11. Windows’ terminal layer (ConPTY): Not decided yet

*Terminals and agents*

**Today:** Terminals use `alacritty_terminal` (Zed’s fork) with agentZ’s own PTY wrapper (`terminals/pty.rs`, Unix only today). Its Windows side already uses ConPTY and loads `conpty.dll` and `OpenConsole.exe` from beside the executable when they’re there, else the system’s (`tty/windows/conpty.rs`).

## 12. Agents on Windows: Not decided yet

*Terminals and agents*

**Today:** Binary agents are downloaded for the machine’s platform (`registry/src/install.rs`), npm ones installed with npm and run through Node (`runs_with_node` reads the bin’s first bytes; Node 22+ or a downloaded v24, `node_runtime.rs`). On Windows npm makes `.cmd` and `.ps1` shims for each bin, which can’t be started as a program directly. Agents run in their own process group, killed whole (`agent_thread.rs`: `killpg`).

## 13. How paths show: Not decided yet

*Terminals and agents*

**Today:** The app shortens the home to `~` (`project_switcher::compact_path`) and shows paths as the server sends them, with `/`. Paths are compared as strings in places (canonicalized, `/private/tmp`), which Windows’ drive letters, `\` and case-insensitive names don’t match.

## 14. Pastures on Windows: Not decided yet

*Workspaces and machines*

**Today:** Pastures copy with `clonefile(2)` on macOS, `cp --reflink` or a full copy on Linux (`workspaces/pastures.rs`, cow’s `create`), skipping build folders. Windows has block cloning only on ReFS, which Windows 11’s Dev Drive uses (`FSCTL_DUPLICATE_EXTENTS_TO_FILE`); a project on NTFS (C:) can only be copied whole. Pastures and skills use symlinks (`storage.rs`, `skills.rs`), which Windows allows only with Developer Mode or admin; folders can be junctions instead.

## 15. A Windows machine as an SSH machine: Not decided yet

*Workspaces and machines*

**Today:** Add Machine runs `uname -sm` over ssh, uploads the matching server to `~/.agentz/server/` with `head -c`, and runs `agentz-server proxy` (`agentz_client/src/ssh/session.rs`, `ssh.rs`). All of it assumes a Unix shell; a Windows sshd starts cmd or PowerShell, and kills what a session started when it ends (its job object) unless it breaks away.

## 16. The Windows app reaching Mac and Linux machines: Not decided yet

*Workspaces and machines*

**Today:** The app runs OpenSSH’s `ssh` with `BatchMode` and a shared ControlMaster (`ssh/session.rs`: `ControlMaster=auto`, `ControlPersist=600`), so uploads, forwarded ports and the proxy share one login. Windows 10 and 11 ship OpenSSH’s `ssh.exe`, but its Windows port doesn’t support ControlMaster.
