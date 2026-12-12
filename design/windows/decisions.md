# Windows: design decisions

Picked on the design board (`design/windows/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Window frame and title bar: A. agentZ’s title bar with Windows’ caption buttons

*Window*

**Today:** Nothing builds for Windows today. `crates/gpui_windows` (GPUI’s Windows platform, Direct3D 11 through `gpui_d3d11`) is copied from Zed and named by `gpui_platform`, but no build of the app has used it. On macOS the title bar is agentZ’s with the traffic lights; on Linux agentZ draws its own frame where the desktop leaves it to the app (`window_decorations.rs`, `Shell::render_title_bar`, Zed’s `client_side_decorations`): buttons laid out as the desktop says, double-click to maximize, right-click for the window menu.

**A. agentZ’s title bar with Windows’ caption buttons** (from Zed (platform_title_bar/platforms/platform_windows.rs)): The title bar stays agentZ’s (sidebar button, projects, Agents/Workspaces), and the right end gets Windows 11’s three caption buttons as Zed draws them: Segoe Fluent Icons glyphs (Segoe MDL2 Assets on Windows 10), 46 px wide, the full height of the bar, Close red on hover. GPUI tells Windows which area is which button, so hovering Maximize opens Snap layouts, and dragging the bar, double-click and Alt-Space work as in any app.

## 2. Menus: A. No menu, as on Linux

*Window*

**Today:** macOS has the app menu (Settings, Check for Updates, Quit, …) in the screen’s menu bar. Linux has none: every item has a key, a button or a command in the palette (Linux in `docs/architecture.md`).

**A. No menu, as on Linux** (from agentZ on Linux): Nothing new: Settings at the sidebar’s foot (Ctrl-,), New Thread (Ctrl-N), the command palette (Ctrl-Shift-P), Quit with Ctrl-Q, Alt-F4 on the window.

## 3. Keyboard shortcuts: A. Linux’s keys, plus Windows’ window keys

*Window*

**Today:** The app binds `secondary-…` keys (Cmd on macOS, Ctrl elsewhere: `KeyBinding::new` with `text_input::secondary!`), so a Windows build gets Linux’s keys as they are: Ctrl in place of Cmd, and in terminals Zed’s Linux keys (Ctrl-Shift-C/V/A/F; Ctrl-B, -D, -W, … go to the shell), Workspaces with Ghostty’s Linux keys (Linux in `docs/architecture.md`).

**A. Linux’s keys, plus Windows’ window keys** (from Zed (keymaps/default-windows.json)): Everything as on Linux, and what Zed’s Windows keymap adds: Alt-F4 closes the window (Windows’ own key), Ctrl-Q quits as on Linux. Terminals copy and paste with Ctrl-Shift-C and Ctrl-Shift-V, so Ctrl-C always reaches the program.

## 4. Installing on Windows: A. A per-user setup .exe, and install.ps1

*Installing and the server*

**Today:** Releases have a DMG per Mac chip and a Linux `.tar.xz` (`.github/workflows/release.yml`); `site/install.sh` installs the app on a Mac or Linux. Nothing is built for Windows. agentZ has no code-signing certificate Windows trusts: an unsigned `.exe` downloaded in a browser gets SmartScreen’s “Windows protected your PC” (herdr lists the same: “Signed binary / SmartScreen avoidance: unsupported”).

**A. A per-user setup .exe, and install.ps1** (from Zed (script/bundle-windows.ps1, resources/windows/zed.iss), herdr’s install.ps1): Each release adds `agentZ-windows-x86_64-setup.exe`, an Inno Setup wizard like Zed’s: no admin (`PrivilegesRequired=lowest`), into `%LOCALAPPDATA%\Programs\agentZ`, a Start menu entry, an uninstaller in Settings › Apps, and the option of a desktop icon. `install.ps1` (`irm …/install.ps1 | iex`) downloads it, checks `SHA256SUMS` and runs it silently, as install.sh does on a Mac. arm64 later.

## 5. Where data lives: B. ~\.agentz, as on Linux

*Installing and the server*

**Today:** `paths::data_dir` (`crates/paths/src/paths.rs`) picks macOS’s folder on a Mac and `~/.agentz` everywhere else, so a Windows build would use `C:\Users\sam\.agentz`. Over SSH the app uploads the server to `~/.agentz/server/`.

**B. ~\.agentz, as on Linux** (from herdr (%USERPROFILE%\.herdr)): Everything in `C:\Users\sam\.agentz`, the folder `paths::data_dir` already gives, and the same `~/.agentz/server/` an SSH install uses on every kind of machine. The app itself installs where the installer puts it (topic 4).

## 6. How the app and the CLI reach the server: A. A named pipe for this user

*Installing and the server*

**Today:** The server listens on a Unix socket, `server.sock` in the data folder (`agentz_server/src/main.rs`, `handoff.rs`; `agentz_client.rs` connects with `tokio::net::UnixStream`), and only its owner can open it (0600). Over SSH, `agentz-server proxy` joins ssh’s stdio to it. The pages server is HTTP on 127.0.0.1 with a token (`pages.rs`), which works on Windows as it is.

**A. A named pipe for this user** (from herdr (src/platform/windows.rs: interprocess, SDDL)): The server listens on `\\.\pipe\agentz-<user’s SID hash>`, with a security descriptor that lets only this user (and not other users or an unelevated process reaching an elevated server) connect, as herdr’s does. The app, `call`, `mcp-bridge` and `proxy` open it as they open the socket today; the protocol is the same bytes.

## 7. Starting the server at login: B. A Run entry that starts it once

*Installing and the server*

**Today:** The app starts the server on demand, detached (`agentz-server start`: a new process group, `agentz_server/src/main.rs`). Start at login (`app/src/login_item.rs`) is a launch agent on macOS and an XDG autostart entry on Linux, each running `agentz-server start` once.

**B. A Run entry that starts it once** (from new (Windows’ counterpart of today’s launch agent and XDG autostart)): Switching it on adds `agentz-server.exe start` under `HKCU\…\CurrentVersion\Run`, so it runs once as you log in, like today’s launch agent and autostart entry. It shows in Task Manager’s and Settings’ Startup apps as “agentZ Server”, where it can also be turned off.

## 8. Updating the server without a live handoff: A. Restart, and continue the turns

*Installing and the server*

**Today:** The live handoff (`handoff.rs`, `server/hand_off.rs`, `terminals/pty.rs`) passes the listening socket, the PTYs and agents’ pipes over a Unix socket with `SCM_RIGHTS`; nothing like it exists on Windows, and herdr says so (“Live server handoff: unsupported”). What exists already: Continuing after restarts (`server/restarts.rs`, t3code’s) continues cut-short turns, and agent CLIs in terminals resume (`agent_resume.rs`). A running `.exe` can’t be overwritten on Windows, only renamed.

**A. Restart, and continue the turns** (from t3code (07_server-updates.md, RestartContinuation.ts)): Update Server asks first, naming what stops (“2 running turns and 5 terminals”), then stops the server and starts the new one at the same path (the old `.exe` renamed aside, deleted at the next start). Cut-short turns go on with “Continue where you left off”, agent CLIs in terminals come back with their sessions, plain shells start fresh in their folders. Update All does it machine by machine.

## 9. The default shell: A. PowerShell 7 if installed, else Windows PowerShell

*Terminals and agents*

**Today:** Terminals run the login shell from `$SHELL` through `/usr/bin/env` (`terminals.rs`), and the server reads the login shell’s environment at start (`util::load_login_shell_environment`, `main.rs`). Windows has no `$SHELL` and no login shell.

**A. PowerShell 7 if installed, else Windows PowerShell** (from t3code (terminal/Manager.ts: pwsh.exe, powershell.exe, %ComSpec%, cmd.exe)): agentZ looks for `pwsh.exe`, then `powershell.exe` (always there), then `%ComSpec%`, and opens the first. Agents’ commands run with the same rule.

## 10. Choosing another shell: A. A Shell row in Settings

*Terminals and agents*

**Today:** There is no shell setting on any platform: Mac and Linux follow the login shell.

**A. A Shell row in Settings** (from Zed (terminal.shell setting), t3code): Settings › General gets a Shell row on Windows: a dropdown of the shells found on this machine (PowerShell 7, Windows PowerShell, Command Prompt, Git Bash) with their paths, and Default. New terminals use it; running ones keep theirs.

## 11. Windows’ terminal layer (ConPTY): B. Ship Microsoft’s ConPTY with agentZ

*Terminals and agents*

**Today:** Terminals use `alacritty_terminal` (Zed’s fork) with agentZ’s own PTY wrapper (`terminals/pty.rs`, Unix only today). Its Windows side already uses ConPTY and loads `conpty.dll` and `OpenConsole.exe` from beside the executable when they’re there, else the system’s (`tty/windows/conpty.rs`).

**B. Ship Microsoft’s ConPTY with agentZ** (from herdr (packaging/windows/conpty.json, vendor/portable-pty)): The installer puts Microsoft’s current `conpty.dll` and `OpenConsole.exe` (from the Windows Terminal release, MIT) beside `agentz-server.exe`; alacritty picks them up by itself. `AGENTZ_WINDOWS_CONPTY=system` uses Windows’ own, for diagnosing.

## 12. Agents on Windows: A. Run the package’s script with node.exe; mark missing builds

*Terminals and agents*

**Today:** Binary agents are downloaded for the machine’s platform (`registry/src/install.rs`), npm ones installed with npm and run through Node (`runs_with_node` reads the bin’s first bytes; Node 22+ or a downloaded v24, `node_runtime.rs`). On Windows npm makes `.cmd` and `.ps1` shims for each bin, which can’t be started as a program directly. Agents run in their own process group, killed whole (`agent_thread.rs`: `killpg`).

**A. Run the package’s script with node.exe; mark missing builds** (from agentZ today, Zed (node_runtime), herdr (job objects)): An npm agent runs as `node.exe <package>\cli.js`, read from its `package.json` as today, never through the `.cmd` shim. Binary agents run their `.exe`. Each agent and what it starts run in a job object that’s ended whole, as the process group is today. An agent with no Windows build in the registry shows “No Windows build” and can’t be installed.

## 13. How paths show: A. ~ with backslashes

*Terminals and agents*

**Today:** The app shortens the home to `~` (`project_switcher::compact_path`) and shows paths as the server sends them, with `/`. Paths are compared as strings in places (canonicalized, `/private/tmp`), which Windows’ drive letters, `\` and case-insensitive names don’t match.

**A. ~ with backslashes** (from new (Windows’ separators, agentZ’s ~)): The home becomes `~` as on a Mac, the rest in Windows’ form: `~\projects\storefront`. Full paths (`C:\Users\sam\…`) in tooltips and copies. Paths from another machine keep that machine’s form.

## 14. Pastures on Windows: A. Clone on a Dev Drive, copy elsewhere, as Linux does

*Workspaces and machines*

**Today:** Pastures copy with `clonefile(2)` on macOS, `cp --reflink` or a full copy on Linux (`workspaces/pastures.rs`, cow’s `create`), skipping build folders. Windows has block cloning only on ReFS, which Windows 11’s Dev Drive uses (`FSCTL_DUPLICATE_EXTENTS_TO_FILE`); a project on NTFS (C:) can only be copied whole. Pastures and skills use symlinks (`storage.rs`, `skills.rs`), which Windows allows only with Developer Mode or admin; folders can be junctions instead.

**A. Clone on a Dev Drive, copy elsewhere, as Linux does** (from cow (reflink, else a full copy), new for ReFS): On a Dev Drive (ReFS) the pasture is block-cloned: instant, sharing space. On NTFS it’s a full copy without build folders, as on Linux without reflinks; the menu says so before you pick it (“Full copy, about 1.2 GB”).

## 15. A Windows machine as an SSH machine: A. Install as today, in PowerShell

*Workspaces and machines*

**Today:** Add Machine runs `uname -sm` over ssh, uploads the matching server to `~/.agentz/server/` with `head -c`, and runs `agentz-server proxy` (`agentz_client/src/ssh/session.rs`, `ssh.rs`). All of it assumes a Unix shell; a Windows sshd starts cmd or PowerShell, and kills what a session started when it ends (its job object) unless it breaks away.

**A. Install as today, in PowerShell** (from herdr (remote/attach.rs: detects Windows, installs the package)): When `uname` fails, agentZ asks PowerShell for the OS and architecture, uploads `agentz-server.exe` (with ConPTY’s two files) to `~\.agentz\server\` the way it uploads today, and runs `proxy`. The server starts outside sshd’s job (herdr starts it through WMI for this) so it outlives the connection. Updates restart it (topic 8).

## 16. The Windows app reaching Mac and Linux machines: A. Windows’ ssh.exe, one connection per use

*Workspaces and machines*

**Today:** The app runs OpenSSH’s `ssh` with `BatchMode` and a shared ControlMaster (`ssh/session.rs`: `ControlMaster=auto`, `ControlPersist=600`), so uploads, forwarded ports and the proxy share one login. Windows 10 and 11 ship OpenSSH’s `ssh.exe`, but its Windows port doesn’t support ControlMaster.

**A. Windows’ ssh.exe, one connection per use** (from Zed (system ssh on Windows), herdr): agentZ runs `C:\Windows\System32\OpenSSH\ssh.exe`, which reads `~\.ssh\config` and uses Windows’ ssh-agent service. Without ControlMaster, each upload, forwarded port and the proxy is its own login; with a key in the agent that’s quick. The machine’s row reads as today.
