# Windows port progress

Branch `windows/port`, rebased on `main` at `2c0eb8a4`. Verified on this machine: Windows
Server 2022 x64, MSVC 2022, Rust 1.100.0, Python 3.13, Node 24.22.2. "Verified" below means
run on this machine, not only compiled.

## 1. CI on Windows

Done:

- `.github/workflows/windows.yml` runs on Windows for pushes and pull requests.
- It tests `agentz_protocol`, `projects`, `registry`, `child_process`, `paths` and
  `releases`, then checks both `agentz-server` and `agentz`.

Left:

- The workflow has been added and the same commands pass locally. The release job for Windows
  is in `release.yml` (section 6).

## 2. The server on Windows

Done:

- Local IPC is a per-user named pipe, `\\.\pipe\agentz-<user-SID-hash>`, created through
  `interprocess` with an owner-only security descriptor. The app, `agentz-server call`,
  `proxy` and `mcp-bridge` use it.
- `agentz-server start` detaches the server with `CREATE_NEW_PROCESS_GROUP |
  CREATE_NO_WINDOW` through `CreateProcessW` with a handle list (`windows_spawn.rs`), so it
  inherits only its log and `NUL`; `status`, `call` and `stop` work. A server that refuses
  this protocol is stopped with `TerminateProcess`.
- Agents and terminals are put in job objects using `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`;
  stopping a tree falls back to `taskkill /T` where needed.
- Microsoft ConPTY 1.24 (`conpty.dll` and `OpenConsole.exe`, x64) is embedded in
  `agentz-server.exe` with its license, written beside the executable for alacritty's ConPTY
  loader, and restored after a run with `AGENTZ_WINDOWS_CONPTY=system`.
- Terminals use the Windows shell lookup already in the copied GPUI utilities: PowerShell 7
  where installed, then Windows PowerShell, then `%ComSpec%`. Terminal command invocation uses
  the shell kind's PowerShell/cmd arguments rather than Unix `-c` or `/usr/bin/env`.
- Environment variables removed for a terminal are removed case-insensitively from the
  Windows environment block.
- Unix-only handoff tests and integration harnesses are behind `cfg(unix)`; a Windows server
  does not advertise `CAPABILITY_HAND_OFF`.
- Path and filesystem fixes made the server library tests pass on Windows: `dunce` path
  canonicalization, file/directory symlinks, git test-config isolation, native path fixtures
  and POSIX file-link parsing.
- Tailscale looks for `tailscale.exe`, including `C:\Program Files\Tailscale\tailscale.exe`.

Verified:

- `agentz-server start`, `status`, `call` and `stop` against the named pipe.
- A bundled-ConPTY PowerShell terminal accepted input and printed `BUNDLED_INPUT_OK`; its
  thread exited 0. Bundled mode logged `Using conpty.dll for pseudoconsole`, and system mode
  logged `Using Windows API for pseudoconsole` with the bundled files disabled.
- Job-object unit tests passed. A terminal without a command opened Windows PowerShell,
  spawned a child PowerShell, and stopping the server ended both the shell and its descendant
  through the terminal's job object (no fallback error in the server log).
- The mock Python agent completed a prompt end to end (`Echo: hello`).

Built on branch `agentz/3a1e836c` (`w-server`) and verified on the box on December 13,
2026 (the server's pieces in `docs/architecture.md`, "Windows (the server)"):

- Windows clippy warnings: the ~45 dead-code and unused-import warnings (the handoff's
  pausing, stopped saves, kept socket copies and screen replay; `/proc` and `lsof` parsers;
  tests whose fakes are shell scripts) are gated with `cfg`, no `allow`s; the two
  `cfg_attr(not(unix), allow(dead_code))` there were replaced too. `cargo clippy -p
  agentz_server -p agentz_client -p paths -p agent_thread --all-targets` is clean on the box.
  Main's Windows build was broken by the WSL check in `terminal_shells.rs` (an iterator
  borrowing its registry key); fixed.
- Other processes (`windows_processes.rs`, `sysinfo`): environment, command line and folder
  of the user's own processes; foreground detection through nested shells and launchers. A
  real ConPTY pane ran `python <folder>\codex` at PowerShell's prompt and was shown as Codex,
  then not once it ended (`tests::spaces::agents_started_from_a_panes_shell_are_found`, now
  run on Windows too).
- Local servers: `GetExtendedTcpTable` with pids, matched by the listener's environment
  (read from its PEB; the plan's tree matching wasn't needed). The scan test finds a Python
  server a thread started and stops it; stopping first failed, since `taskkill` without `/F`
  can't ask a console program to close, and now ends it at once.
- Usage history's file identity: volume serial and file index.
- Pastures (decision 14 A): block clone on ReFS, else a full copy without build output.
  Verified on a scratch 4 GB ReFS VHD mounted under `C:\azt\w-server` (`AGENTZ_TEST_REFS`):
  a file and a project folder block-cloned, `target` left out; the full copy on NTFS. Not
  built: the menu's size estimate ("Full copy, about 1.2 GB"); the app still says "A full copy
  here: slow, and as big as the project".
- This network: adapters from `GetAdaptersAddresses` (WSL, Docker and Default Switch left
  out). A scratch server with This network on listened on `0.0.0.0`, took a connection at
  the box's address (172.16.255.2), and announced itself over Bonjour.
- Bonjour: the in-process mDNS responder and browser Linux uses, sharing 5353 with
  Windows' DNS Client. `bonjour::mdns::tests::a_browser_finds_a_responder` (ignored by
  default: it needs multicast) passed on the box.
- The firewall: left to Windows' own prompt when the server first listens on This network
  (the decisions name no firewall handling). Not seen: the box's firewall is off on every
  profile, and turning it on there would have touched the other subthreads' SSH.
- Agents' pages: `BROWSER` names `browser\agentz-open-url.exe`, a hard link to the server
  binary. On the box the server made the link, Python's `webbrowser` ran it through
  `BROWSER`, it asked the server over the pipe to hand the page over (refused: no agent ran
  on that connection) and opened `https://example.com/login?a=1&b=two` intact (through a
  stand-in Explorer beside it, so no browser opened in session 0).
- `start` over SSH from Git Bash (main's fix covered PowerShell only): it returned, but the
  SSH session stayed open until the server was killed. MSYS passes every inheritable handle
  to a native program, so `start` held bash's copies of sshd's pipes and std's spawn handed
  them to the server. Now the server gets a handle list; `start` from Git Bash and from
  PowerShell over SSH returns in 1 and 6 seconds with the server running. Also fixed:
  decision 15 A's WMI start failed with 21 (WMI refuses `CREATE_NO_WINDOW`), which every
  `start` under cargo's job (a kill-on-close job, as the tests run) hit; it starts detached.
  The client also waits up to 5 seconds, not 1, for a free instance of the pipe, which a
  busy box held up past a second.
- Integration tests: `tests/binary.rs` (start, proxy, stop, status, pair), `restart_update.rs`
  and `restarts.rs` run on Windows (`tests/support/processes.rs` lists and ends processes
  with `sysinfo`), as do the Tailscale tests with a batch-file fake CLI. Still Unix-only:
  `binary.rs`'s handoff, download and launcher cases; `agent_control.rs` and `browser.rs`,
  which run the server in-process on a Unix socket (`ServerConfig`'s listener is Unix-only;
  Windows' pipe listener is in the binary); `handoff.rs` (live handoff is Unix-only by
  design); `ssh.rs` (Unix SSH shims).

Left:

- Restart-based update (decision 8 A) is built and run on Windows (section 5). Release
  assets, `RemotePlatform`'s Windows variant and the installer are section 6.
- The firewall prompt wasn't seen: the box's firewall is off on every profile, and it was
  left so. Tailscale access was run with real Tailscale in w-net's round (section 7).
- Not built on Linux this round (`devbox1` didn't resolve from the Mac, `devbox` timed out).
  The Linux-only code wasn't changed, only `cfg`s that covered Windows too were narrowed.
  w-net's round built the server and ran `agentz_server`'s and `agentz_client`'s tests on
  `devin-linux` (section 7).

## 3. The app on Windows

Done:

- `agentz.exe` compiles and runs natively against the Windows server.
- agentZ keeps its own title bar and draws Windows caption buttons with
  `WindowControlArea::{Min,Max,Close}` for native hit-testing. There is no menu bar.
- Linux-style keys are kept, with Alt-F4 bound to Quit.
- Data uses `~\.agentz` unless `AGENTZ_DATA_DIR` overrides it.
- POSIX file links and `file://` links made on Linux/macOS machines are parsed on Windows
  with Unix path semantics, including links in remote SSH threads.
- npm package agents resolve their `package.json` `bin` JavaScript and run it through
  `node.exe` rather than npm's `.cmd`/`.ps1` shims; npm itself is invoked through the Node
  runtime's `npm-cli.js`.

- Built on branch `agentz/7bcb5d89` (`w-app`) on macOS; built and run on the box since
  (below):
  - Settings › General › Terminals › Shell (decision 10 A): the server lists the shells it
    finds (`Request::TerminalShells`: PowerShell 7, Windows PowerShell, Command Prompt, Git
    Bash with `-i -l`, and WSL once a distribution is installed) and keeps the pick
    (`Request::SetTerminalShell`, `terminal-shell.json`) for new plain terminals; commands
    keep the default rule. No row where the server finds none (Macs, Linux). The user's
    list included WSL, which the decision's text leaves out; it's shown only with a
    distribution installed.
  - A Windows machine over SSH (decision 15 A): found when `/bin/sh -c` fails or `uname`
    names MSYS/MinGW/Cygwin, then driven through `powershell.exe -EncodedCommand` (probe,
    upload to `~\.agentz\server\agentz-server.exe` through ssh's input with the running
    binary renamed aside, `proxy` through `Start-Process -NoNewWindow`, `service` commands).
    `start`/`proxy` in a kill-on-close job (sshd's) start `agentz-server start` through WMI
    (`Win32_Process.Create` via PowerShell's CIM commands) so the server outlives the
    session. `RemotePlatform` got `RemoteOs::Windows` (`x86_64-pc-windows-msvc`,
    `aarch64-pc-windows-msvc`; a bundled server is `agentz-server-<target>.exe`), added
    minimally here, ahead of the release work.
  - The Windows app over SSH (decision 16 A): `%SystemRoot%\System32\OpenSSH\ssh.exe`,
    no ControlMaster (already), and each forwarded port an `ssh -N -L` of its own.
  - Sounds through `PlaySound` with the volume applied to the WAV's samples (the input sound
    is now a WAV for it); toasts once the app sets its AppUserModelID; "File Explorer" in the
    reveal and show labels; t3code's Windows editor lookup for Open In.
- Checked against the Linux box from the Mac: the Unix probe and upload still work after the
  probe was reworked (a 30 MB server uploaded and its hash recorded; removed afterwards).

Verified:

- The app launched, connected to the server and rendered the welcome UI.
- Caption minimize, maximize and close were exercised visually and by process state.
- Alt-F4 closed the app.
- The bundled-ConPTY terminal and mock agent verification above were done through the running
  server's public request/agent-thread path.

Built and run on the box (branch `agentz/bbbbe06f`, `w-app2`, December 13, 2026, on main
with `check/w-server2` merged; the app's checks ran in a scratch `AGENTZ_DATA_DIR` in the
interactive session, driven through a scheduled task, so no window took focus on the Mac):

- Windows clippy (every crate AGENTS.md lists, `--all-targets`) is clean; `updates/install.rs`
  and its tests had the app's two warnings and didn't compile on Windows (an `anyhow!` without
  its import), fixed. Tests: `app` 743 passed/1 ignored, `agentz_client` 26, `agentz_server`
  library 434, `binary.rs` 3, `restart_update.rs` 3, `restarts.rs` 1.
- The Shell row: Settings › General › Terminals lists Default, Windows PowerShell, Command
  Prompt, Git Bash and WSL (the box has Ubuntu and Docker Desktop's `docker-desktop`
  distribution, which counts as one); the pick is kept in `terminal-shell.json`. A Git Bash
  terminal opened at the MINGW64 prompt in the project and took input; after switching to
  Windows PowerShell a new drawer terminal ran PowerShell while the first stayed Git Bash.
- Open In with no editor shows "No editor found", Show in File Explorer and Copy Path; Show
  in File Explorer opened the project's parent with it selected. With a stand-in
  `Microsoft VS Code\bin\code.cmd` the menu showed Open in VS Code, which ran it with the
  project's path (removed afterwards).
- A toast: a mock turn finished with the window unfocused showed "think — proj · Finished"
  from agentZ in the Action Center (the AppUserModelID registered). A sound: `PlaySound` was
  called and failed, as the box's audio services are disabled and it has no sound device, so
  no sound was heard.
- Caption buttons: their hover stuck after the pointer left the window from Close or
  Maximize. Upstream's `handle_mouse_leave_msg` (b63557cb) was ported and wasn't enough:
  Windows sends no move outside the window, so GPUI's hit test kept the last position.
  Leaving now also sends a move to where the pointer is (`gpui_windows/src/events.rs`).
  Hovering Maximize highlights it and shows Windows' Maximize tooltip (the `HTMAXBUTTON` hit
  test works). The Snap layouts flyout wasn't seen: the box is Windows Server 2022, which
  has none (Windows 11 only).
- SSH to a Windows machine (decision 15 A): uploads stopped at about 130 KB and never ended,
  from any client: under Windows' sshd, Windows PowerShell's `[Console]::OpenStandardInput()`
  stops handing over ssh's input. The upload now reads a `FileStream` over
  `GetStdHandle(STD_INPUT_HANDLE)`. Then:
  - The Mac reached the box (`agentz_client::connect` with the Mac's OpenSSH, through a
    forward to the box's sshd): the probe found Windows x86_64, the 75 MB debug server
    uploaded in about 90 seconds, started outside sshd's job and answered through `proxy`
    (so `Start-Process -NoNewWindow` passes ssh's pipes as they are); it listed the box's
    shells, ran a mock thread (`Echo: hello`) and a PowerShell terminal (`AZT_42`). The
    box's account shell is Git Bash (set for the box's own SSH access, shared, so it wasn't
    switched); PowerShell and cmd account shells were run by having that shell run each
    command as sshd runs it for them (`powershell.exe -c …`, `cmd.exe /c …`), each with the
    upload, thread and terminal passing, and again with Git off `PATH`, so `uname` is
    missing and Windows is found through PowerShell (connecting then takes about 22 s, not
    11). PowerShell as the account shell doesn't turn `proxy`'s output into text.
  - The box's app reached the box (Windows to Windows, `Administrator@localhost` through
    Windows' `ssh.exe`): it installed the server in 27 seconds and connected; a new mock
    thread there answered `Echo: hello`, and its drawer terminal ran PowerShell.
  - A forwarded port from the Windows app and the server outliving a dropped SSH session
    were run against a Linux machine in w-net's round (section 7).
  - Seen on the way, not a problem for the app: Windows' `ssh.exe` fed from an MSYS pipe
    (Git Bash's `cat |` or `<`) never sends the end of its input, and native programs on the
    other side read nothing; the app's own pipes work.
- No real npm coding agent was installed or prompted; npm/`node.exe` behavior is unit-tested
  and the mock agent was verified. Per the rule, no real coding agent was prompted.
- A sound heard and the Snap layouts flyout need a Windows 11 machine with audio; the box has
  neither.
- The Windows app reaching a Linux machine was run once the box joined the tailnet (section
  7). A Mac wasn't tried: the user's Mac isn't to be changed for it.

## 4. Optional login startup and updates

Done:

- Decision 7 B is implemented: `agentz-server service install` writes an `agentZ Server`
  value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` running
  `agentz-server start` once at login, starts the server now, and reports it in `service
  status`. A custom `AGENTZ_DATA_DIR` gets a distinctly named entry and a small batch file
  that sets the variable.
- `service uninstall` removes the entry and stops the server. `service restart` leaves one
  new server running. Keep running in Settings says it starts at login, not that Windows
  supervises it afterwards.
- Verified with a scratch data directory: install wrote the registry entry and started a new
  server; status showed installed/active; stop left the entry installed but inactive; start
  brought the server back without recursion; restart replaced the pid; uninstall removed the
  entry and stopped the server. No default login entry was installed.

Left:

- None for the Run entry: it starts the server once at login and doesn't restart it if it
  exits, which is what decision 7 B chose, so nothing was added (w-server, December 13).
- A custom data directory's Run command depends on the generated batch-file association. The
  default entry is the direct executable command and was not installed on the real profile.
- Decision 8 A is built (section 5); `tests/restart_update.rs` runs on Windows too and passed
  there (section 2).

## 5. Updating without a live handoff (decision 8 A)

Built on macOS, on branch `agentz/3d0c408b`, as the path for any server without
`CAPABILITY_HAND_OFF` rather than Windows-only code (Updating by restarting in
`docs/architecture.md`):

- Every update (`Request::HandOff`, the bare protocol's `HandOff` and `UpdateTo`, so
  `agentz-server update`, `update --latest`, Update Server, Update All and the title bar's
  Update) restarts such a server: without `stop_running_turns` it answers what would stop
  (`WouldRestart`: running turns and terminals); with it, the server stops as a restart does,
  its binary lets go of the socket, answers `Restarting`, closes every local connection,
  starts the new binary at the same path and records how it went in `server/restart.json`,
  which `agentz-server update` reads. Cut-short turns continue with "Continue where you left off",
  agent CLIs in terminals resume, plain shells start fresh.
- A new server that exits or doesn't listen within 30 seconds is killed, the binary before is
  put back and started, and the update fails with `UpdateStage::Restart` and the reason.
- Installs over a running server (a release's download, an upload, `update --latest` with no
  server) rename the running binary aside to `.agentz-server[.exe].previous` first, from a
  staged `.agentz-server.new`; the next server to start deletes the copy aside, retrying for
  a minute while the old process still runs from it.
- The app asks first, naming what stops ("Restart the server on win to update?" … "stops 2
  running turns and 5 terminals"), Update All restarts such machines one at a time after one
  question, and the Update dialog marks them ("restarts, stopping …").
- `AGENTZ_NO_HAND_OFF=1` makes a Unix server update this way, for tests.

Verified on macOS (`crates/agentz_server/tests/restart_update.rs` against the real binary, and
the app's headless tests): after `update --latest` one server runs the new binary and the copy
aside is gone; a turn in progress (the mock's `running`, which stays open until stopped; `slow`
ends within a second) continues after the restart; a new binary that exits is replaced by the
one before, which runs; the boot service's launcher follows the restarted server.

Verified on Windows Server 2022 (December 13, 2026, from b5838aa7 with the fixes below), with
scratch data in `C:\azt\u1` and the binary in `C:\azt\ubin`, installed by renaming the
running `.exe` aside and copying a new one in:

- The first try failed twice: the new server got "Access is denied" binding the pipe, since
  the old server still held the `update` client's connection, an instance of it, to answer
  once the new one listened; and putting the binary before back over the failed one was
  denied too, so no server ran. Now the old server answers `Restarting` and closes every
  local connection before it starts the new binary (`local_connections.rs`); the new one,
  run with `--restarted`, retries the bind for 15 seconds; putting back renames the failed
  binary aside rather than overwriting it, each rename retried for 20 seconds.
- Success: `update --stop-running-turns` exits 0 in about 5 seconds ("pid 10672 restarted as
  pid 4752 (0.5.0)"), one server runs the new binary, `.previous` is deleted once the old
  process is gone, and `status` shows it. A client that kept its end of the pipe 4 seconds
  after the server closed it didn't hold the new server back (a client's end alone doesn't
  block the pipe being made again).
- Failure: with a new `.exe` that isn't a program (os error 216), and with one that starts
  and exits 1 (a copy of `where.exe`), `update` exits 1 naming why, the binary before is back
  at its path (same hash) and runs, nothing is left beside it, and `status` shows it.
- Not run there: a turn in progress through the update (the Unix test covers it; the
  Windows copy of it didn't get past reading the pipe's name from the log before the box's
  SSH connection closed), and `update --latest` (no Windows release asset yet).
- Seen there, apart from the restart (it happens with no update): a script that runs
  `agentz-server start` over SSH doesn't return while the server it started runs. Fixed in
  section 2 (the server's handle list): `start` from Git Bash and PowerShell over SSH
  returns.

Left for Windows to verify before that (only compiled for it via cfg, not built or run
there):

- Renaming the running `agentz-server.exe` aside and the new one in, and the copy aside being
  deleted once the old process exits (the retries in `previous_binary::remove_when_unused`).
- The old server dropping its named pipe (`drop(listener)` in `main.rs`) before the new one
  binds it, so `prepare_socket_path`'s probe doesn't find the old one.
- A failed new server being killed and its `.exe` replaced by the one put back (Windows keeps
  a running file).
- The detached start (`spawn_server`: `CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS`) from a
  server that is itself detached, and the restarted server continuing ConPTY terminals'
  agent CLIs.
- `tests/restart_update.rs` now runs on Windows too (section 6): processes are listed with
  `tasklist` and `Get-CimInstance`, the broken binary is a copy of `where.exe`, the socket is
  the data directory's pipe, and only the boot-service launcher's case stays Unix-only. The
  saved turn-in-progress test is folded into its turn case.

## 6. Releases and installing (decision 4 A)

Built on macOS, on branch `agentz/76dd0b64` (Releases and Installing on Windows in
`docs/architecture.md`):

- `release.yml` has a `windows` job on `windows-latest`: it builds the server with
  `tooling/build-remote-servers.sh x86_64-pc-windows-msvc` and the setup with
  `tooling/bundle-windows.ps1`, both with a static C runtime (no VC++ redistributable), and
  uploads `agentZ-windows-x86_64-setup.exe` and `agentz-server-x86_64-pc-windows-msvc.gz`,
  which the release job's `SHA256SUMS` covers by the existing names.
- `RemoteOs::Windows` (`agentz_client::ssh`) maps a server's `Windows` to
  `x86_64-pc-windows-msvc`, so `update --latest` and Update Server find the server asset;
  `releases::app_asset_name("windows", …)` names the setup for the app's own update.
- The setup is Inno Setup 6, as the plan names (`crates/app/resources/windows/agentZ.iss`):
  per user with no admin, into `%LOCALAPPDATA%\Programs\agentZ`, a Start menu entry, an
  optional desktop icon, an uninstaller that runs `agentz-server service uninstall` and then
  `agentz-server stop` (w-release2, below). It ships
  only `agentz.exe`, `agentz-server.exe` and the icon: the server writes its embedded ConPTY
  beside itself, so the setup has no files a running server holds. Over a running install it
  renames `agentz.exe` and `agentz-server.exe` aside to `.….exe.previous` instead of closing
  them; the next start of each deletes the copy aside.
- The server asset stays a gzipped `.exe`, following the existing naming, not the plan's
  `.zip`: ConPTY is inside it.
- `site/install.ps1` is `install.sh`'s counterpart: it runs the setup silently, or with
  `--server` puts the server alone in `~\.agentz\server`, adds that folder to the user's
  PATH and runs `agentz-server update`. Both are checked against `SHA256SUMS`, and it reads
  `AGENTZ_RELEASES_URL` (a fake release) and `AGENTZ_VERSION`.
- The app's update on Windows downloads the setup and runs it silently over its own folder
  (only from `%LOCALAPPDATA%\Programs\agentZ`), then Restart relaunches `agentz.exe`; the
  server in that folder takes over as Update does elsewhere.
- `tests/restart_update.rs` runs on Windows (section 5's Left).

Verified on macOS: `cargo clippy` for the touched crates, `cargo test -p releases -p
agentz_client`, and `cargo test -p agentz_server --test restart_update` (4 passed).

Run on the box (w-release2, December 13, on `c72cc2e5` with this round's fixes, in
`C:\azt\w-release2` with scratch data dirs; a fake release served by a small Python server
answering as GitHub's API, `AGENTZ_RELEASES_URL` pointing at it):

- Windows `cargo clippy` for AGENTS.md's crates, `--all-targets`: clean. Tests: `releases` 5,
  `agentz_client` 26 (1 ignored), `app` `updates` 10, and `restart_update.rs` 3/3 eight runs
  in a row, the turn in progress included. Before the pipe fix below it failed about every
  other run.
- `bundle-windows.ps1` with the published profiles (`release`, `release-server`,
  `AGENTZ_RELEASE_TAG=v0.5.0`) built `agentZ-windows-x86_64-setup.exe` (36 MB; 19 minutes for
  the app, as long again for the server's fat LTO). Inno Setup 6 came from Chocolatey.
  `-Profile release-fast` (new) built the 0.5.1 and 0.5.2 setups (the workspace version
  bumped in the box clone only) in 21 minutes the first time and 10 for a version bump.
- `install.ps1`: installed 0.5.0 silently into `%LOCALAPPDATA%\Programs\agentZ` (`agentz.exe`,
  `agentz-server.exe`, `agentZ.ico`, the uninstaller), with the Start menu entry running
  `agentz.exe`, the Settings › Apps entry (agentZ 0.5.0) and no desktop icon.
- `install.ps1 --server` in a scratch `USERPROFILE`: the server in `.agentz\server` with a
  matching `agentz-server.sha256`, the folder added to the user's PATH (a new shell finds
  `agentz-server`; the PATH was restored after). Run again over a server running from there,
  it set the running binary aside and `update` restarted the server into the new one,
  which removed the copy aside.
- `agentz-server update --latest`: a 0.5.0 server in a scratch folder downloaded the 0.5.1
  release's server, checked it, restarted into it at the same path (0.5.1, new pid),
  removed the binary aside, and answered "already runs 0.5.1" when asked again.
- The app's own update, twice (0.5.0 → 0.5.1 → 0.5.2), driven in the desktop session through
  a scheduled task with clicks on the app's window: 15 seconds after starting, the app
  downloaded the setup and ran it silently over itself, the running `agentz.exe` and
  `agentz-server.exe` renamed aside. Update listed This app and This Computer; Update
  restarted the server into the new `agentz-server.exe` (not the copy aside), relaunched
  `agentz.exe` and quit, and the new app and server each removed their copies aside.
- The uninstaller (0.5.2's) stopped the server the app had started, removed the folder,
  the Start menu entry and the Settings › Apps entry, and kept the data dir.

Fixed in that round:

- The server made its pipe before starting up and accepted only once it was up. A
  client connects to a waiting pipe instance whether or not it's accepted, so `start`'s
  probe left every client after it with a busy pipe, and `update --latest` took that for no
  server and installed over the running one. The pipe is now accepted on from the moment
  it's made (`local_ipc.rs`), and `bare::connect_local` says no server only when nothing
  listens.
- The uninstaller's `service uninstall` does nothing without the Run entry, so the server
  kept running and its binary stayed: it's followed by `stop`.
- After updating, the app offered to update This Computer from 0.5.1 to 0.5.1: it compared
  its server's path with std's `canonicalize` (`\\?\C:\…` on Windows) against the server's
  `dunce` one, so it always took its own server for one running elsewhere. Both use `dunce`.

Left:

- Not seen: the "Updated to …" notice (gone after its 12 seconds, before the screenshot);
  `AGENTZ_VERSION` and `AGENTZ_APP_DIR` in `install.ps1`; an update with a turn or terminal
  running in the app's server (covered by `restart_update.rs` only); `install.ps1` piped
  through `irm … | iex` from the real site.
- The relaunched app drops `AGENTZ_RELEASES_URL` (as it drops every `AGENTZ_` variable but
  `AGENTZ_DATA_DIR`), so a test of a second update has to start the app again with it.
- The `windows` release job hasn't run on GitHub; Inno Setup comes from Chocolatey there.
- No arm64 build, and neither the setup nor the binaries are signed (SmartScreen warns).
- SSH install to a Windows machine is built and verified (section 3).

## 7. With another machine (w-net, December 13, 2026)

Run from a clone of main at `2561fffb` (`C:\azt\w-net`, scratch `AGENTZ_DATA_DIR`s) with the
box on the user's tailnet as `devin-windows`: Tailscale 1.106.5 from its MSI (Chocolatey's
download; the MSI refuses while the IP Helper service is disabled, as it was on the box, so
`iphlpsvc` was set to Manual and started), joined with fleet's OAuth step (ephemeral,
`tag:fleet`, the secret over ssh's input). Not with `--ssh`: Tailscale's SSH server doesn't
run on Windows ("not supported on windows"), and the box needed none. The app ran in the
box's desktop session, driven by scheduled tasks, so nothing took focus on the Mac.

- **The Windows app over SSH to a Linux machine** (`devin-linux`, Ubuntu 22.04): the
  tailnet's policy lets no tagged device in through Tailscale SSH ("tailnet policy does not
  permit you to SSH to this node"), and that needs an ACL change, which wasn't made. The
  tailnet does carry the connection, so a scratch OpenSSH `sshd` ran there for the test (its
  own config, port 2222 on the tailnet address only, key login only) for a scratch user,
  `aztwin`, whose `~/.agentz` was a fresh data directory: the app can't be told another data
  directory on a machine, and `~/.agentz` of the box's own user is in use. The target was
  `ssh://aztwin@devin-linux.tail7f203f.ts.net:2222`; the box's Administrator got a key and
  the host key in `known_hosts`, as a user accepting it in a terminal would. A debug app
  takes its Linux server from `AGENTZ_REMOTE_SERVERS`, named for musl
  (`agentz-server-x86_64-unknown-linux-musl`); a stripped glibc debug build of the same
  commit stood in for it. Then:
  - Add Machine installed the server (86 MB in 41 seconds) and connected; Open Folder
    listed the machine's folders with their Linux paths and added `~/proj`.
  - A mock thread there answered `Echo: hello`, and its drawer terminal ran bash there
    (`AZT_42`, `Linux x86_64`, `/home/aztwin/proj`).
  - Killing the app's `ssh.exe`: the machine's server kept running (same pid), the app was
    back in 8 seconds, and the terminal kept its output and took input.
  - A forwarded port, through the mock's browser login (`MOCK_BROWSER_OPEN`): the app made
    an `ssh -N -L 127.0.0.1:<port>:127.0.0.1:<port>` and opened the page in Edge with its
    URL intact, but the login failed with "The login didn't finish". **Fixed**: the
    Windows app waited for its forward by connecting to it, ssh carried that connection to
    the machine, and the agent's callback, which takes one request (as many CLIs' do), took
    it for the browser. The forward is now ready once ssh's own process is in Windows'
    table of listening sockets (`agentz_client/src/ssh/forwards/listeners.rs`). After it,
    the redirect (sent with `curl` on the box, standing in for the browser) reached the
    agent through the forward ("Logged in to the mock agent."), and MockB showed Logged in.
    Unix's own `ssh -N -L` (only when the shared master can't be made) still connects.
  - With Tailscale on in that machine's Sharing (from the Windows app), the app moved to
    the Tailscale route by itself with the token it got over SSH ("Tailscale
    devin-linux.tail7f203f.ts.net · 60 ms · Connected"), the route mark followed, and a
    turn ran over it (`Echo: over tailscale`).
- **Network access with real Tailscale** (the app's own server on the box): Sharing named
  the machine from `tailscale status` and its listen address; Tailscale on listened on
  100.111.23.4; Browsers on turned on `tailscale serve` (`https://devin-windows.tail7f203f.ts.net`
  → `127.0.0.1:<port>`), shown in Sharing, and off again with Browsers.
  - **Fixed**: turning Browsers on beside Tailscale moved the port from 7400 to 7401 ("port
    7400 is taken"), though nothing else held it: moving the listeners aborted their tasks
    and bound the same address at once, before the runtime had dropped the old listener.
    A moved port strands devices paired at the old address and hides the server from
    Found, which asks tailnet peers on 7400. Moving the listeners (and the exit's) now waits
    for the old ones to close, and for a port this server held a moment ago as at a handoff.
    After it, Browsers off and on kept 7401 and turned `tailscale serve` off and on.
  - From the Mac (the client's own `network::connect`, an uncommitted test): paired over
    the tailnet with a code from Pair a Device, and connected again with the token over
    the Tailscale route; the device showed as "App · Tailscale". Without a code, as the
    Mac's Tailscale user, it was refused ("isn't this machine's Tailscale account"): a
    tagged box has no Tailscale user. Sharing still words Trust my Tailscale account with
    the machine's name for one ("Devices signed in to Tailscale as
    devin-windows.tail7f203f.ts.net"), on Linux too; not changed (a UI change).
  - From `devin-linux` as a browser does, through `tailscale serve`: a WebSocket to
    `wss://devin-windows.tail7f203f.ts.net/connect` from `https://example.com` got 403, and
    from `https://agent.1lc.uz` paired with a code and got a token. It's listed with the
    route This machine: `tailscale serve` sends no `Tailscale-User-Login` for a tagged
    device. The web app itself wasn't loaded (agent.1lc.uz's build may not match this
    commit).
  - Not seen: the firewall prompt (the box's firewall is off, left so); `tailscale serve`
    was undone by the server (Browsers off) at the end.
- Linux: the server of this commit built on `devin-linux`, and with both fixes its
  `agentz_client` (30) and `agentz_server` library (480) tests passed there, five full runs
  in a row. `projects_show_their_favicon` failed once there and once on the Mac in a full
  run and passed alone, with and without the fixes: an existing flaky test.
- Not run: Bonjour between machines (the boxes share no network), the Agent HTTPS exit
  between machines, and a Mac as the Windows app's machine.
- Afterwards: the box left the tailnet (`tailscale logout`; Tailscale stays installed and
  `iphlpsvc` stays Manual), and `devin-linux` lost the scratch user, its `sshd` and the
  clone.

## Checks run on this machine

- `cargo fmt --all`
- `cargo clippy -p app -p agent_thread -p projects -p registry -p releases -p text_input
  -p agentz_protocol -p agentz_server -p agentz_client -p child_process --all-targets`
  (passes; the Windows dead-code warnings this note named were gated in w-server's round,
  below)
- `cargo test -p app -p agent_thread -p projects -p registry -p releases -p agentz_protocol
  -p agentz_server -p agentz_client -p child_process` passed after the final rebase: app 710
  passed/1 ignored, server library 390, `agent_thread` 99, `agentz_protocol` 95,
  `agentz_client` 22, `projects` 32, `registry` 15/1 ignored, `releases` 5, `child_process`
  3. The six Unix-only integration-test binaries compile but intentionally run 0 tests on
  Windows.
- `cargo check -p agentz_server --bin agentz-server` and `cargo check -p app --bin agentz`
  after the final rebase
- w-server's round (December 13, on main at `05200434` merged): `cargo clippy -p app -p
  agent_thread -p agentz_server -p agentz_client -p paths --all-targets` has no warnings in
  the server's crates; `app` has two, in `updates/install.rs` and its tests (task 421's).
  `cargo test -p agent_thread -p agentz_server -p agentz_client -p paths` passed:
  `agent_thread` 102, `agentz_client` 26 (+ the ignored mDNS test, run by itself),
  `agentz_server` library 434 (with `AGENTZ_TEST_REFS` on the scratch ReFS volume), its
  binary 3, `binary.rs` 3, `restart_update.rs` 3, `restarts.rs` 1, `paths` 3; the other
  four integration binaries run 0 on Windows (section 2).
- w-net's round (December 13, on main at `2561fffb` with its two fixes): `cargo clippy -p
  agentz_server -p agentz_client --all-targets` clean on the box, the Mac and `devin-linux`;
  `cargo test -p agentz_server -p agentz_client` passed on the box (server library 435,
  `binary.rs` 3, `restart_update.rs` 3, `restarts.rs` 1, the rest 0 on Windows; client 28 + 1
  ignored, with the two new tests of the listening-socket table).
