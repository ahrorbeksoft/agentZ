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
  DETACHED_PROCESS`; `status`, `call` and `stop` work. A server that refuses this protocol
  is stopped with `TerminateProcess`.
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

Left:

- The six Unix-oriented server integration-test binaries are entirely `cfg(unix)` for now,
  so Windows lacks their end-to-end update/restart/SSH/browser coverage even though the
  library tests pass.
- Restart-based update (decision 8 A) is built and run on Windows (section 5). Release
  assets, `RemotePlatform`'s Windows variant and the installer are section 6.
- Local-server discovery, Windows process-environment reading, foreground-process detection,
  usage-history file identity/deduplication, full pastures copy semantics, browser shim
  completeness, firewall prompting and network listening behavior are unfinished or only
  compiled.
- Tailscale is compile-checked only; no Tailscale installation was on this machine to verify
  `whois` or `serve`.
- mDNS/Bonjour is cfg'd out on Windows: `announce` and `browse` report that Bonjour is not
  available here. This is intentional for now.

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

- Built on branch `agentz/7bcb5d89` (`w-app`), compiled, clippy-clean and tested on macOS
  only so far (see Left):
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

Left:

- Windows snap layouts were not explicitly exercised, although the caption buttons use the
  native hit-test areas. Upstream GPUI has since stopped treating a move between the client
  area and the caption buttons as leaving the window (`handle_mouse_leave_msg`), not ported:
  check the buttons' hover and the Snap layouts flyout first.
- No real npm coding agent was installed or prompted; npm/`node.exe` behavior is unit-tested
  and the mock agent was verified. Per the rule, no real coding agent was prompted.
- Everything in w-app's list above is unbuilt and unrun on Windows: the box's SSH login
  wasn't up during that work. To run there: Windows clippy and tests; the Shell row's
  shells and a Git Bash terminal; a toast and a sound; Reveal in File Explorer and Open In;
  the box reaching itself over SSH with Windows' `ssh.exe` (probe, upload, proxy, the server
  outliving the session through WMI, a forwarded port), and the Mac reaching the box. Not
  known until then: whether `Start-Process -NoNewWindow` passes ssh's pipes to `proxy` as
  they are, and whether a PowerShell account shell (not cmd or Git Bash) turns `proxy`'s
  output into text.
- The Windows app reaching a Mac or Linux machine can't be run from the box (it reaches no
  Unix machine); only the client side (`ssh.exe`, forwards) is exercised against the box.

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

- The Run entry starts the server once at login; unlike systemd/launchd it does not restart
  it if it exits, as decision 7 B specifies.
- A custom data directory's Run command depends on the generated batch-file association. The
  default entry is the direct executable command and was not installed on the real profile.
- Decision 8 A is built (section 5); its tests run on Unix only so far.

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
  `agentz-server start` over SSH doesn't return while the server it started runs. Not yet
  checked against main without these changes.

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
  optional desktop icon, an uninstaller that runs `agentz-server service uninstall`. It ships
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

Left:

- Nothing of this section was built or run on Windows: the box's SSH connection was down for
  the whole round. Its `cfg(windows)` code (`updates/install.rs`'s `run_setup`, the test's
  Windows helpers) is not yet compiled. To check there: Windows clippy and tests,
  `tests/restart_update.rs` (with the turn in progress), `bundle-windows.ps1`, `install.ps1`
  and `--server` against a fake release in a scratch profile, `update --latest`, and the
  app's update and restart.
- The `windows` release job hasn't run on GitHub; Inno Setup comes from Chocolatey there.
- No arm64 build, and neither the setup nor the binaries are signed (SmartScreen warns).
- SSH install to a Windows machine isn't built (`uname` gives no `Windows`).

## Checks run on this machine

- `cargo fmt --all`
- `cargo clippy -p app -p agent_thread -p projects -p registry -p releases -p text_input
  -p agentz_protocol -p agentz_server -p agentz_client -p child_process --all-targets`
  (passes; Windows builds still emit dead-code/unused warnings from Unix-only handoff and
  service code)
- `cargo test -p app -p agent_thread -p projects -p registry -p releases -p agentz_protocol
  -p agentz_server -p agentz_client -p child_process` passed after the final rebase: app 710
  passed/1 ignored, server library 390, `agent_thread` 99, `agentz_protocol` 95,
  `agentz_client` 22, `projects` 32, `registry` 15/1 ignored, `releases` 5, `child_process`
  3. The six Unix-only integration-test binaries compile but intentionally run 0 tests on
  Windows.
- `cargo check -p agentz_server --bin agentz-server` and `cargo check -p app --bin agentz`
  after the final rebase
