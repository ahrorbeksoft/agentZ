# Windows: plan

What it takes to run the agentZ app and `agentz-server` natively on Windows (no WSL), under
the design round in this folder. The round decides what shows; this is the porting work under
it, by crate and subsystem, so its size is visible. herdr (`src/platform/windows.rs`,
`vendor/portable-pty/src/win/`, `docs/next/website/src/content/docs/windows-beta.mdx`) is the
closest model; t3code and Zed fill in the rest. Sizes: **S** a day or less, **M** a few days,
**L** a week or more. Nothing here was built or run on Windows: no Windows machine is set up
for agentZ yet, so the sizes are estimates.

## What already works

- **GPUI on Windows**: `crates/gpui_windows` (Direct3D 11 through `gpui_d3d11`, DirectWrite
  text, IME, Mica backdrops, `WindowControlArea` for caption buttons and Snap layouts) is
  copied from Zed and named by `gpui_platform` for `target_os = "windows"`. No agentZ build has
  compiled it, so expect a round of fixes where agentZ's copies differ from Zed's (`gpui`'s
  scroll latching, `CursorStyle::ZoomIn`).
- **ConPTY**: `alacritty_terminal` (Zed's fork, `tty/windows/`) runs ConPTY and loads a
  `conpty.dll` and `OpenConsole.exe` from beside the executable when they're there.
- **The protocol** is length-prefixed JSON over any byte stream (`agentz_protocol`): no change.
- **tokio** has named pipes (`tokio::net::windows::named_pipe`) and Windows processes.
- **The pages server** is HTTP on 127.0.0.1 (`pages.rs`): unchanged.
- **Keys**: `secondary-` and `text_input::secondary!` already give Ctrl off macOS; the Linux
  key set (terminal Ctrl-Shift keys, Ghostty's Workspaces keys) applies as it is.
- **Continuing after restarts** (`server/restarts.rs`) and **agent CLIs resuming in
  terminals** (`agent_resume.rs`) already cover a server that stops; Windows updates lean on
  them (round topic 8).

## The server (`crates/agentz_server`)

| Subsystem | Unix-only today (files) | On Windows | Size |
|---|---|---|---|
| Listening and connecting | `main.rs` (`UnixListener`, `UnixStream::connect`, stale-socket check, 0600), `handoff.rs`, `agentz_server.rs`; `server.sock` in `paths` | A `listener` module behind one type: Unix socket, or a named pipe `\\.\pipe\agentz-<SID hash>` with an owner-only security descriptor (herdr's `interprocess` + SDDL; refuse unelevated clients of an elevated server, as herdr does). `call`, `mcp-bridge`, `proxy` and `AGENTZ_SOCKET` name the pipe (topic 6) | M |
| Starting detached | `main.rs` `start()` (`process_group(0)`, waits for `server.sock`) | `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB`; under sshd, which kills its session's job, start through WMI `Win32_Process.Create` (herdr). Build the server so no console window flashes | M |
| Stopping, signals | `main.rs` (`nix::signal`, SIGTERM/SIGINT handling), `local_servers.rs` (`nix::sys::signal::kill`) | A named event or a `Stop` request for `agentz-server stop`; Ctrl-C/close handlers via tokio's `ctrl_c`/`windows::ctrl_close` | S |
| Agents' process trees | `agent_thread/src/agent_thread.rs` (`killpg`, `kill`), `server/tools/commands.rs` (process groups, `ExitStatusExt`), `terminals.rs` | A job object per agent and per command with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, ended whole (herdr; t3code's `taskkill /T /F` as fallback). Must not be kill-on-close for agents a handoff passes on (topic 8 B) | M |
| Terminals | `terminals.rs` (`$SHELL` via `/usr/bin/env`, `getsid`, `tcgetpgrp`, `tcgetsid`), `terminals/pty.rs` (`libc::winsize`, `ioctl`, `poll`, `fcntl`, `UnixStream::pair`, adopted PTYs), `terminals/replay.rs` | Started PTYs through alacritty's Windows `tty` (ConPTY); the shell from topic 9 (`pwsh.exe`, `powershell.exe`, `%ComSpec%`); no `Adopted` kind; the `Terminal::end` drain and the SIGCHLD pitfall don't apply, ConPTY's own ones do (close the pseudoconsole before reading to the end). Bundle `conpty.dll`/`OpenConsole.exe` (topic 11) | L |
| What runs in front of a shell | `detect/process.rs` (`tcgetpgrp`, `proc_pidinfo`, `sysctl`, `/proc`), `detect.rs` | No foreground process group on Windows: walk the shell's descendants (Toolhelp32 snapshot) and take the newest non-shell one, recognizing npm/node and Git Bash chains (herdr's "agent process-tree detection") | M |
| A terminal's folder | `detect/process.rs` (`proc_vnodepathinfo`, `/proc/<pid>/cwd`) | Another process's folder isn't readable reliably on Windows; use OSC 7 / shell integration, else the folder it started in (herdr: "live cwd after cd: partial") | S |
| Resuming agent CLIs | `agent_resume.rs`, `agent_resume/agent_files.rs` (reads other processes' environments on Linux) | Same lookups by the agent's own files under the server's and the home's folders; command lines from the process snapshot | S |
| Live handoff | `handoff.rs`, `server/hand_off.rs`, `terminals/pty.rs`, `terminals/replay.rs` (`SCM_RIGHTS`, `nix::sys::socket`, `cmsg_space`) | Not on Windows (herdr: unsupported). Update Server restarts and continues (topic 8 A). Topic 8 B adds agents' pipes passed with `DuplicateHandle` into the new process (documented for pipes); 8 C (ConPTY) would need a prototype first | A: S, B: L, C: unknown |
| Replacing the binary | `agentz-server update` renames the new binary into place over the running one | A running `.exe` can't be overwritten but can be renamed: move it to `agentz-server.exe.old`, put the new one in place, delete `.old` at the next start (or herdr's versioned folders with a `current` junction) | S |
| Keeping awake | `keep_awake.rs` (`caffeinate`, `systemd-inhibit`, `/bin/sh -c cat`) | `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` on a thread the server keeps while work runs, cleared when it ends (Windows' documented way to hold off idle sleep; not taken from Zed, whose code for it wasn't found) | S |
| Login shell environment | `main.rs` (`util::load_login_shell_environment`) | Not needed: a Windows process gets the user's environment from the registry; re-read `PATH` from `HKCU\Environment` and `HKLM\…\Session Manager\Environment` at start so a server started before an install sees new tools | S |
| Opening pages for agents | `browser.rs` (agentZ's own `xdg-open`/`open`, `PermissionsExt`), `main.rs` `open-url` | Agents on Windows open pages with `start`/`ShellExecute`, which can't be intercepted by a script on `PATH`; for a Windows machine over SSH (topic 15), set `BROWSER` to `agentz-server.exe open-url` and accept that agents calling `ShellExecute` directly aren't caught (herdr's limitation too) | M |
| Local servers threads start | `local_servers.rs` (`lsof`, `ps -E`, `/proc`, `nix::unistd`) | `GetExtendedTcpTable` for listeners and their pids; another process's environment isn't readable without `ReadProcessMemory` on its PEB, so match by the process tree under each thread's agent and terminals instead | M |
| Machine load | `machine_load.rs` (`statfs`, `getfsstat`, `sysctlbyname`, PSI) | `sysinfo` already covers CPU, memory and disks on Windows; no pressure reading (omit the row there) | S |
| Settings › Storage | `storage.rs` (`MetadataExt` blocks, symlinks) | File sizes from metadata; hard links counted once by file index (`GetFileInformationByHandle`) | S |
| Editors | `editors.rs` (`process_group`, `PermissionsExt`, macOS app lookup) | t3code's Windows editor lookup (`code.cmd`, `cursor.cmd`, `zed.exe` on `PATH` and in `%LOCALAPPDATA%\Programs`) | S |
| Accounts and readers | `accounts.rs`, `accounts/descriptions.rs` (`/bin/sh` login checks, 0600, symlinked skills), `accounts/login_checks.rs`, `accounts/readers.rs`, `accounts/devin.rs`, `accounts/antigravity.rs` | Login checks run the agent's status command directly, not through `/bin/sh -c`; 0600 becomes an owner-only ACL; skills folders linked by directory junctions (no Developer Mode needed) | M |
| Skills and MCP servers | `skills.rs` (`symlink`, `PermissionsExt`), `mcp_servers.rs` (`/usr/bin/env gh …`) | Junctions for folders; MCP commands resolved on `PATH` with `PATHEXT` (`gh.exe`) | S |
| Claude steering proxy | `claude_steering.rs` (the server named as `CLAUDE_CODE_EXECUTABLE`) | Works as an `.exe`; check how Claude Agent's adapter spawns it on Windows (it may expect a `.cmd`) | S |
| Thread titles | `title_generation.rs` (`PermissionsExt` on a temporary script) | Run the CLI directly with its arguments | S |
| Usage history | `usage_history/files.rs` (`MetadataExt` inode as identity) | File index (volume serial + file id) as the identity | S |
| Pastures and worktrees | `workspaces/pastures.rs` (`clonefile`, `statfs`, `cp --reflink`, symlinks, `OsStrExt`) | Block clone with `FSCTL_DUPLICATE_EXTENTS_TO_FILE` on ReFS (Dev Drive), else a full copy skipping build folders (topic 14); symlinks in a repository copied as they are only with Developer Mode, else as junctions or files, as git for Windows does; long paths need `\\?\` prefixes or `core.longpaths` | M |
| Paths compared as text | `workspaces.rs` (canonicalized, `/private/tmp`), project ids by path, merged projects | Canonicalize with `dunce` (no `\\?\` in what users see), compare case-insensitively on Windows, keep `\` (topic 13) | M |
| Mac-only pieces | `mac_permissions.rs`, the embedded `Info.plist` (`build.rs`) | Left out on Windows (no Screen Recording / Local Network prompts) | — |
| Data folder | `paths` (`~/.agentz` off macOS) | Topic 5: `~\.agentz` as it is, or `%LOCALAPPDATA%\agentZ` | S |
| Durable writes | `projects/src/saving.rs` (`PermissionsExt` 0600, folder `fsync`) | Owner-only ACL; no folder `fsync` on Windows (`ReplaceFileW` or `MoveFileExW` with `MOVEFILE_WRITE_THROUGH` for the rename) | S |
| Running commands for output | `child_process` (the macOS pipe-inheritance pitfall) | Windows has its own: handles are inherited only when marked inheritable and `bInheritHandles` is set, which `std::process` does for its pipes; keep `child_process`'s exit-based ending and check no other handle leaks into children | S |
| Downloads | `registry/src/download.rs` (symlinks, `PermissionsExt` executable bit) | Zip archives for Windows targets, no executable bit, no symlinks | S |

Server total: roughly 5–7 weeks for one person, most of it terminals, process trees, the
listener and the many small `cfg(unix)` pieces (about 40 files carry `cfg(unix)`,
`std::os::unix`, `libc` or `nix` today).

## Agents (`crates/registry`, `crates/agent_thread`)

- **npm agents** (topic 12): read the bin from `package.json` and run it with `node.exe` as
  today; never the `.cmd` shim. `runs_with_node` learns PE (`MZ`) as native. npm itself is
  `npm.cmd`: run `node.exe <npm-cli.js>` from the Node it uses. (S)
- **Node.js** (`node_runtime.rs`): the Windows zip of v24 when the system's is older. (S)
- **Binary agents**: the registry's `windows-x86_64` (and later `windows-aarch64`) targets;
  agents without one show "No Windows build". (S)
- **Process ends**: a job object per agent in place of `killpg` (above). (M, counted above)
- **Agents' environment**: `HOME` stays meaningless on Windows; accounts' home variables
  (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, …) carry over unchanged. Agents that read `USERPROFILE`
  for their home can't be given an account folder: check each agent's Windows behavior before
  promising accounts for it there. (M, per agent)

## The client (`crates/agentz_client`)

- **Local connection** (`agentz_client.rs`): open the named pipe instead of
  `tokio::net::UnixStream`; `start_local_server` runs `agentz-server.exe start` with
  `CREATE_NO_WINDOW`. (S)
- **SSH** (`ssh.rs`, `ssh/session.rs`, `ssh/`, topic 16): Windows' `ssh.exe` has no
  ControlMaster, so every use is its own connection: drop the shared-master code paths on
  Windows (`ControlMaster`, `ControlPath`, `-O stop` through a hard link, `geteuid` in the
  socket's path), and the stuck-master recovery with them; forwarded ports become separate
  `ssh -N -L` processes. (M)
- **Windows machines over SSH** (topic 15): detect Windows when `uname` fails (`powershell
  -NoProfile -Command "$env:PROCESSOR_ARCHITECTURE"`), upload with PowerShell instead of
  `head -c`, run `proxy` through `powershell`/`cmd`, start the server outside sshd's job. (M)
- **Remote servers**: `agentz-server-x86_64-pc-windows-msvc.zip` with ConPTY's two files in each
  release, found by `remote_server_binary` as the others are. (S)

## The app (`crates/app`)

| Subsystem | Today | On Windows | Size |
|---|---|---|---|
| Platform | `Cargo.toml` turns on Linux's `wayland`/`x11` and macOS's deps | `gpui_platform` already picks `gpui_windows`; a `windows` target section (the app manifest for DPI awareness and the common controls, the icon as a resource via `winresource`, `windows_subsystem = "windows"`) | S |
| Window frame | `window_decorations.rs`, `Shell::render_title_bar` (macOS traffic lights, Linux client-side decorations) | Topic 1: port Zed's `platform_title_bar/platforms/platform_windows.rs` (caption buttons with `WindowControlArea`) beside the Linux frame | S |
| Menus | macOS app menu | Topic 2: none (as Linux), or Zed's application menu | 0 / M |
| Keys | `secondary-` bindings | Alt-F4 from Windows itself; nothing else unless topic 3 B/C | S |
| Start at login | `login_item.rs` (launch agent, XDG autostart) | Topic 7: a `HKCU\…\Run` value, or t3code's scheduled task | S |
| Sounds | `sound.rs` (`afplay`, `pw-play`/`paplay`) | `rodio` is already a dependency; play through it on Windows (or `PlaySound`) | S |
| Notifications | GPUI's macOS notifications | Windows toast notifications need an AppUserModelID and a Start menu shortcut (the installer's); `gpui_windows` has none, so a small `windows` crate call | M |
| Window background picture | `window_background.rs` (macOS bits) | Works as drawn; the macOS-only part is left out | S |
| Reveal in Explorer | `ui::utils::reveal_in_file_manager_label`, `diff_panel/header.rs` (`cfg(macos)`) | `explorer /select,<path>`; "Show in Explorer" | S |
| Shared settings files | `shared_settings.rs` (symlinks, 0600) | Junctions and owner-only ACLs | S |
| Names | `machines::LOCAL_MACHINE_NAME` ("This Computer" off macOS) | Unchanged | — |
| Paths shown | `project_switcher::compact_path` (`~/…`) | Topic 13 | S |
| Fonts | IBM Plex bundled, system fallbacks for macOS/Linux | Check fallbacks resolve to Segoe UI / Cascadia where the theme names none | S |

App total: about 2 weeks, mostly the frame, notifications and the many small checks a first
Windows build turns up.

## Building and releasing

- **CI**: a `windows-latest` job in `release.yml` builds the app and server for
  `x86_64-pc-windows-msvc` (arm64 later, `aarch64-pc-windows-msvc` cross-builds on the same
  runner), and a check job runs `cargo clippy` and `cargo test` for the crates in `AGENTS.md`
  on Windows on every push, since no one here has a Windows machine. (M)
- **Installer** (topic 4): `tooling/bundle-windows.ps1` after Zed's `script/bundle-windows.ps1`,
  an Inno Setup script after Zed's `resources/windows/zed.iss` (`PrivilegesRequired=lowest`,
  `%LOCALAPPDATA%\Programs\agentZ`), `site/install.ps1` after herdr's (latest release or
  `AGENTZ_VERSION`, `SHA256SUMS`, silent install). (M)
- **Signing**: none Windows trusts today; SmartScreen warns on a browser download. install.ps1
  and winget avoid it (to be checked on a real machine). A certificate (or Azure Trusted
  Signing) can come later. (—)
- **Profiles**: the same `release` and `release-server` profiles; no size-for-speed trades.
- **Tests**: the mock agent is Python (`python.exe` on Windows); tests that use `/bin/sh`,
  symlinks, `/tmp` paths or Unix sockets get Windows variants or `cfg(unix)`. (M)

## Order of work

1. CI on Windows compiling `agentz_protocol`, `projects`, `registry`, `child_process` and
   `paths`, then the server with Unix-only pieces stubbed behind `cfg`.
2. The listener (named pipe), detached start, stop, job objects: a server the Mac app can't
   reach yet but `agentz-server call` can.
3. The app on Windows against it: the frame, keys, data folder, then terminals (ConPTY) and
   agents (npm through node).
4. Restart-based updates, start at login, keeping awake, sounds and notifications.
5. The installer, install.ps1 and the release job.
6. SSH both ways (topics 15 and 16), pastures, local servers, the rest of the small pieces.

## Not checked

- That `gpui_windows` compiles and runs with agentZ's copies of `gpui` (never built here).
- That a file downloaded by PowerShell skips SmartScreen.
- Which agents honor their home variables on Windows (accounts), and how Claude Agent's adapter
  starts `CLAUDE_CODE_EXECUTABLE` there.
- Whether Git for Windows' OpenSSH supports ControlMaster (topic 16 C).
- Whether a ConPTY can be moved to another process at all (topic 8 C).
