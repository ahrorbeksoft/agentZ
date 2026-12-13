# Linux verification of main

Run on Ubuntu 22.04.5 LTS x86_64 (kernel 6.8, glibc, `/bin/sh` is dash 0.5.11), Rust 1.100.0
(the pinned toolchain), against `main` at `04196a4a`, then continued after rebasing on `789db9e3` (the
pid-file handoff fix) and on `d452aeb5` (network routes, Bonjour/mDNS and Tailscale); it is
rebased on `main` before each step and push.
Every server, service and update test used a scratch `AGENTZ_DATA_DIR=$(mktemp -d)` and, for
installs, a scratch `HOME`; nothing touched `~/.agentz`.

## 1. Build and check

Commands:

```sh
cargo build -p app -p agentz_server
cargo fmt --all
cargo clippy -p app -p agent_thread -p projects -p registry -p releases -p text_input \
  -p agentz_protocol -p agentz_server -p agentz_client -p child_process --all-targets
GIT_CONFIG_GLOBAL=/dev/null cargo test --no-fail-fast -p app -p agent_thread -p projects \
  -p registry -p releases -p agentz_protocol -p agentz_server -p agentz_client -p child_process
```

**Passes now:** the build, fmt, clippy with no warnings, and every test: 1459 passed, 0
failed (agentz_server 447 + main 2 + binary 8 + handoff 3 + restarts 1 + ssh 3 + browser 3 +
agent_control 1, app 707, agent_thread 105, agentz_protocol 95, projects 33, registry 17,
agentz_client 25, releases 5, child_process 4). The launcher's pidfd watch, subreaper and
`/proc` zombie check, and the app's updater (`crates/app/src/updates/`), compiled and passed
their tests.

**Fixed:**

- `workspaces/pastures.rs`, `tests.rs` (`pasture_cleanup`), `shell/modal_tests.rs`: imports
  and a test module only macOS uses warned on Linux; gated to macOS.
- `util/src/command.rs`: the Linux `Command::output` wrapper tripped `clippy.toml`'s ban on
  `smol::process::Command::output`. The ban exists for darwin's inherited pipes; Linux opens
  pipes close-on-exec atomically, so it's allowed there with that reason.
- `machine_load.rs`: `u64::from` on `statvfs` fields is a no-op on glibc (clippy's
  `useless_conversion`) but needed on other libcs; allowed on that function.
- `terminals/pty.rs` (real bug): an adopted terminal (one taken over in a handoff) never saw
  its shell end on Linux, so it showed as running forever. Its watcher asked `kill(pid, 0)`,
  which a zombie still answers; it now reads the state in `/proc/<pid>/stat` as the launcher
  already does.
- `detect/process.rs` (real bug): a program run by its `#!/bin/sh` line read as a shell, so
  such an agent wasn't detected, because Linux lists the interpreter first in its arguments
  (macOS lists the script). When the kernel named the process after the script, the
  interpreter is dropped.
- `tests/terminal_threads.rs`, `tests/spaces.rs`: the agent-detection tests run their fake
  agent with `/bin/sh -c`, and dash, unlike bash and zsh, doesn't exec a `-c` command, so the
  agent never led its process group. The tests `exec` it.
- `terminals/tests.rs`: `runs_commands_and_reports_their_output_and_exit` typed its command
  before the shell's prompt and, under load, saw the output beside the prompt; it waits for
  the prompt.

**Environment, not code:** this machine's global git config rewrites `github.com` URLs to a
proxy, which fails three tests that check a repository's canonical URL
(`repositories::tests::resolves_a_checkout`, `tests::machines::…`, `tests::turns::…`); they
pass with `GIT_CONFIG_GLOBAL=/dev/null`.

**Still open:** a user whose login shell is dash gets the same undetected `-c` agent as the
tests did (agentZ runs a thread's command with `$SHELL -l -i -c`). Rare, and fixing it would
change detection for every platform, so left as is.

## 2. Boot service

The machine had no login session, so the user manager was started by hand
(`sudo systemctl start user@1000.service`, with `XDG_RUNTIME_DIR=/run/user/1000` and
`DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus`), and the server was copied to a
scratch folder so `update` had a binary of its own to hand off to.

```sh
S=$(mktemp -d /tmp/az-svc.XXXX); mkdir -p "$S/bin" && cp target/debug/agentz-server "$S/bin/"
export AGENTZ_DATA_DIR=$S/data
"$S/bin/agentz-server" service install
cat ~/.config/systemd/user/agentz-server-tmp-az-svc-ujaj-data.service
"$S/bin/agentz-server" status
"$S/bin/agentz-server" update
systemctl --user status agentz-server-tmp-az-svc-ujaj-data.service
kill -9 <server pid>            # once after a handoff, once on the launcher's own child
cp <new build> "$S/bin/agentz-server" && "$S/bin/agentz-server" update
"$S/bin/agentz-server" service install       # again, with a server running
sudo loginctl enable-linger ubuntu && "$S/bin/agentz-server" status
"$S/bin/agentz-server" service uninstall
sudo loginctl disable-linger ubuntu
```

**Passes:**

- The unit is named after the data folder (`agentz-server-tmp-az-svc-ujaj-data.service`),
  runs `"$S/bin/agentz-server" service run` with `AGENTZ_DATA_DIR` set, `Restart=always`,
  `KillMode=mixed`, `WantedBy=default.target`. It starts at install; `status` shows the
  server, the binary, the service (enabled, running, launcher pid) and the log.
- `update` hands off live, twice (once to the same binary, once to a new build): systemd's
  main PID stays the launcher, the new `run --handoff` server is in the unit's cgroup,
  `NRestarts=0`, the journal says "the server (pid …) handed off to pid …", and 20 s later
  there's still exactly one server.
- `kill -9` of the handed-off server (a grandchild the subreaper adopted) and of the
  launcher's own child: the launcher logs "exited; starting it again in 5 seconds" and starts
  one new server each time; systemd never restarts the launcher.
- `service install` again keeps the running server. `status` warns of an installed binary
  newer than the running one.
- `service uninstall` stops the server and removes the unit and its `default.target.wants`
  link; `status` then says "not running". No unit, process or linger file was left behind.
- Rebased on `789db9e3`, the same real systemd run passed again: install, live handoff,
  `kill -9` restart, a second handoff to a replaced binary and uninstall. After every handoff
  and crash restart `server.pid` matched the new server (the race `789db9e3` fixes), systemd's
  main pid stayed the launcher and exactly one `run` process was left.

**Fixed:** `status` and `service install` said nothing about lingering for a user logind
doesn't know (no session and no lingering, as for a server account whose manager was started
by hand): `loginctl show-user` fails for such a user, and that failure was read as "can't
tell". It now counts as not lingering, so install tries `loginctl enable-linger` and, when
that's refused, both report `linger-disabled` with its fix (`sudo loginctl enable-linger
ubuntu`). With lingering on, `status` says "lingering (runs from boot)".

**Still open:** `loginctl enable-linger --no-ask-password` from install is refused without a
login session ("Could not enable linger: No such device or address"); that's logind's policy,
and the problem it reports says what to run. A reboot wasn't tried (it would end this
session), so starting at boot is shown only by the unit and lingering being on.

## 3. Server installer and `update --latest`

```sh
H=$(mktemp -d /tmp/az-home.XXXX)
env -u DISPLAY -u WAYLAND_DISPLAY HOME=$H AGENTZ_DATA_DIR=$H/data PATH=/usr/bin:/bin \
  sh site/install.sh --server                      # nothing running
HOME=$H AGENTZ_DATA_DIR=$H/data $H/.local/bin/agentz-server start
env … sh site/install.sh --server                  # again, with the server running
# A fake release: a few lines of Python answering /releases/latest, /releases/tags/v…
# and /download/… as releases::test_support::FakeRelease does, serving v0.5.1 with
# agentz-server-x86_64-unknown-linux-musl.gz (this branch's build) and its SHA256SUMS.
export AGENTZ_RELEASES_URL=http://127.0.0.1:18731
agentz-server start && agentz-server update --latest
# Then v0.5.2 with a wrong SHA256SUMS:
agentz-server update --latest
```

**Passes:**

- The first run downloads 0.5.0 (the latest release), checks it against `SHA256SUMS`, puts
  the static musl server in `$H/.agentz/server/agentz-server` with its `.sha256`, links
  `$H/.local/bin/agentz-server`, says `~/.local/bin` isn't on `PATH`, and with nothing
  running reports "No server is running" and exits 0.
- The second run, with the server running, replaces the binary and hands off: "Updated the
  server: pid 88566 handed its terminals and agents to pid 88659".
- `update --latest` against the fake release reads `/releases/latest`, downloads
  `SHA256SUMS` and the server, shows progress, checks it, installs it over the binary,
  records its SHA-256 in `agentz-server.sha256` (matches the file) and hands off to it.
- With a wrong checksum it fails with expected and actual hashes, deletes the download,
  leaves the binary as it was, keeps the old server running and exits 1.

**Fixed:** nothing needed fixing.

**Notes:** `AGENTZ_RELEASES_URL` has to be in the running server's environment, not only the
CLI's: the server downloads. Run without it, `update --latest` read GitHub and said the server
already runs 0.5.0. And this branch's CLI can't talk to a 0.5.0 server (protocol 1 against
2), so `update` and `update --latest` from it fail with "closed the connection before it
answered" until that server is stopped (`stop` then sends it SIGTERM). Both are as designed.

## 4. Linux app self-update and bundle

Commands:

```sh
AGENTZ_RELEASE_TAG=v0.5.0 tooling/bundle-linux.sh
tar -tJf target/bundle/agentZ-linux-x86_64.tar.xz | sort
file target/bundle/linux/agentz.app/bin/agentz{,-server}
ldd target/bundle/linux/agentz.app/bin/agentz-server

# A scratch HOME with the bundle installed as ~/.local/agentz.app, then a fake v0.5.1
# release serving the same bundle plus an update-test-version marker:
H=$(mktemp -d /tmp/az-update-home.XXXX)
mkdir -p "$H/.local" "$H/data"
tar -xJf target/bundle/agentZ-linux-x86_64.tar.xz -C "$H/.local"
python3 /tmp/fake_release.py 18732 0.5.1 <fake-agentZ-linux-x86_64.tar.xz> &
HOME="$H" AGENTZ_DATA_DIR="$H/data" AGENTZ_RELEASES_URL=http://127.0.0.1:18732 \
  DISPLAY=:99 "$H/.local/agentz.app/bin/agentz"
# waited for the title bar's Update, clicked it, pressed Enter in the dialog
```

`/tmp/fake_release.py` is the same shape as `releases::test_support`: it answers
`/releases/latest`, `/releases/tags/v…`, `SHA256SUMS` and the asset, with a correct hash and
content length.

**Passes:**

- `tooling/bundle-linux.sh` builds `target/bundle/agentZ-linux-x86_64.tar.xz` (34 MiB). The
  bundle has `bin/agentz`, `bin/agentz-server`, the desktop file and the hicolor icon; both
  executables are 755. The app is a stripped dynamically linked x86-64 glibc executable; the
  server is a stripped static x86-64 executable (`ldd`: not a dynamic executable).
- The installed scratch app checks the fake release after startup, downloads
  `agentZ-linux-x86_64.tar.xz`, checks it against `SHA256SUMS`, unpacks it and swaps it into
  `$HOME/.local/agentz.app`. The log says `installed agentZ 0.5.1; it opens on Restart to
  Update`; the title bar shows Update (`titlebar-update.png`).
- Update opens the dialog (`update-dialog.png`): `This app 0.5.0 → 0.5.1, restarts last` and
  `This Computer 0.5.0 → 0.5.1, server, with the app`. Confirming updates and hands off the
  scratch server (`pid 138055` to `run --handoff` pid `138292`), relaunches the app (pid
  `138324`), leaves the fake release's `update-test-version` marker reading `0.5.1`, removes
  `.agentz.app.previous`, and consumes `updates/updated-to` (`update-restarted.png`).

**Fixed (real bug):** the update check canceled itself. The running foreground task stored
its own `Task` handle in `Updates::check_task`; when the check response was applied, assigning
`None` dropped that handle inside the task itself, so GPUI canceled it at the next await and
the download never finished. The handle is now detached before it is dropped
(`crates/app/src/updates.rs`). Before the fix the filesystem swap could complete while the UI
stayed at `Downloading agentZ 0.5.1…` forever; after it the whole flow above passed.

**Not verifiable in the fake:** the fake 0.5.1 asset necessarily contains the same compiled
0.5.0 binary, so the restarted app still reports 0.5.0 and the “Updated to agentZ 0.5.1”
notice can't be genuine. File replacement, relaunch, server handoff and cleanup were verified;
a real release's version string comes from its own build.

## 5. Network listener, discovery, routes and devices

Original LAN pairing commands:

```sh
A=$(mktemp -d /tmp/az-net-a.XXXX); B=$(mktemp -d /tmp/az-net-b.XXXX)
for D in "$A" "$B"; do mkdir -p "$D/network"; printf '{"port": 0}' > "$D/network/settings.json"; done
AGENTZ_DATA_DIR=$A target/debug/agentz-server run &
AGENTZ_DATA_DIR=$B target/debug/agentz-server run &
AGENTZ_DATA_DIR=$A target/debug/agentz-server pair --this-network
# printed 172.16.255.2:35597 and the one-time code 265 250
python3 /tmp/agentz_pair.py 172.16.255.2:35597 '265 250' 'Linux LAN device'
AGENTZ_DATA_DIR=$A target/debug/agentz-server devices
AGENTZ_DATA_DIR=$A target/debug/agentz-server devices revoke 'Linux LAN device'
# the same on the second server, at 172.16.255.2:41501
AGENTZ_DATA_DIR=$A target/debug/agentz-server stop
AGENTZ_DATA_DIR=$B target/debug/agentz-server stop
```

The first helper spoke the network protocol directly over TLS: a length-prefixed
`NetworkHello::Pair` frame with the printed code, as `tests/binary.rs` does.

**Original listener passes:**

- `pair --this-network` turns on This network in the scratch server's `network/settings.json`,
  listens on `0.0.0.0` on its ephemeral port, and prints the machine's LAN address
  (`172.16.255.2`, not `127.0.0.1`), code, link and QR code.
- Pairing to that LAN address succeeds on both scratch servers; each answers `Accepted` with a
  device id and token, `pair` prints `✓ Paired …` and exits, and the server log records the
  pairing.
- `devices` lists the device as `App · This network · just now`; `devices revoke` with the
  device name case-insensitively removes it, after which `devices` says none are paired.
- Each server took a different ephemeral port with `{"port": 0}`; both stopped cleanly.
- Revocation needs the device's whole name (case-insensitive) or id, as documented;
  `revoke second` for a device named `Second LAN device` is correctly refused.

After rebasing on `d452aeb5`, the extended run used two fresh scratch servers:

```sh
for D in /tmp/az-net2-a /tmp/az-net2-b; do
  mkdir -p "$D/network"
  printf '%s' '{"port":0,"this_network":true,"tailscale":false,"browsers":false,"trust_tailscale":true}' \
    > "$D/network/settings.json"
  AGENTZ_TAILSCALE= AGENTZ_DATA_DIR="$D" target/debug/agentz-server run &
done
/tmp/az-network-probe/target/debug/az-network-probe browse
AGENTZ_DATA_DIR=/tmp/az-net2-a target/debug/agentz-server pair --this-network
# address 172.16.255.2:37023, code 208 364
/tmp/az-network-probe/target/debug/az-network-probe pair-route 172.16.255.2:37023 '208 364'
sudo ss -ulpn | grep ':5353'
```

**Discovery and network-route passes:**

- Bonjour browse finds both scratch servers at once:
  `b97522ea…` at `172.16.255.2:37023` and `22ff9f66…` at `172.16.255.2:45411`, each with its
  own certificate fingerprint. The app's Settings › Machines shows both unknown servers under
  Found (`machines-found-routes.png`).
- `pair-route` paired over the LAN address, probed the server back, verified that connecting
  with the other scratch server's machine id is rejected before token disclosure, and then
  connected with the paired token: output `paired`, `probe`, `wrong-machine-rejected true`,
  `route-connected`.
- A route really moved from SSH to This network. A temporary `azsshtest` user, key and scratch
  remote `$HOME/.agentz` were created; its `network/settings.json` enabled This network with
  port 0. The scratch app connected to target `aztest` over SSH, uploaded the server, learned
  its machine id and token, and its log then records:
  `connected to agentz-server 0.5.0 on aztest (pid 105570)`,
  `moving to This network 172.16.255.2`, and a new connection to the same pid. Settings ›
  Machines then shows `aztest — This network 172.16.255.2 · 1 ms · Connected`
  (`machines-found-routes.png`). The temporary user, keys, SSH control connection and scratch
  app were removed afterward.
- `sudo ss -ulpn` showed three `agentz-server` processes bound to `0.0.0.0:5353` at once, so
  the Linux responder's reuse-port sharing works among multiple agentZ responders.

**Fixed (real bug):** two scratch servers on one host both announced the instance
`devin-box._agentz._tcp.local`; the browser keys Found entries by instance, so they overwrote
each other and browse alternated between them. On Linux the responder now appends the first
eight alphanumeric characters of the machine id to the instance name (`devin-box-b97522ea`),
while the TXT record still shows the host name (`devin-box`). This is Linux-scoped because the
platform mDNSResponder on macOS already probes and renames conflicts. The Bonjour packet and
instance tests pass.

**Not verifiable here:** Avahi is not installed and no `avahi-daemon` runs on this machine, so
sharing 5353 with Avahi itself couldn't be tested. `tailscale` is also absent and there is no
second physical LAN machine available from this VM. Real Tailscale was never touched: the app
and servers ran with `AGENTZ_TAILSCALE=` (none), while the CLI parsing/behavior tests use their
fake `tailscale` script and pass in the `agentz_client` test run.

## 6. Xvfb screenshots

Captured under `Xvfb :99` with openbox and xcompmgr, driven by `xdotool` and captured with
`import -window root`, as `AGENTS.md` describes. Saved here:

- `settings-general.png` — Settings › General: Updates (version, Check Now, automatic
  downloads) and Server › Keep running.
- `settings-sharing.png` — Settings › Sharing: This network, Tailscale absent, Browsers,
  Trust my Tailscale account, pairing with a code, and Devices with access.
- `titlebar-update.png` — the title bar's Update after the fake release downloaded.
- `update-dialog.png` and `update-restarted.png` — the confirmation and the relaunched app.
- `machines-found-routes.png` — Settings › Machines' Found list and the SSH machine after it
  moved to This network.

**Looked wrong, fixed:** server-side X11 decorations initially titled the window “Unnamed
Window”. X11 can't count on client-side decorations here, so the app now gives Linux windows
the title `agentZ`; `WM_NAME` and `_NET_WM_NAME` both read `agentZ`, and the final settings
screenshots show it. (That fix is in `crates/app/src/main.rs`, Linux-only.)

**Still looks wrong:** nothing in the requested screens. The Settings sheet is scrollable, so
lower General rows are partly outside the visible area at the default size; that is layout,
not a rendering failure. The debug build correctly does not offer to replace itself in the
title bar; the release bundle does.

## December 13, on a Devin box (Ubuntu 22.04, KDE over VNC), by the main thread

- **Real Tailscale** (the box joined the tailnet as an ephemeral `tag:fleet` node):
  Browsers turned on `tailscale serve` at `https://devin-linux.tail7f203f.ts.net`; from a Mac
  on the tailnet, `/connect` upgraded with agent.1lc.uz's origin and refused any other (403);
  pairing by code worked, and the device shows as Browser · Tailscale. Found and fixed:
  `pair --browsers` printed `127.0.0.1:<port>`, which no browser elsewhere can reach; a
  browser's code now names the tailnet name. Trust my Tailscale account refuses a tagged
  machine (Tailscale gives it no user), so fleet boxes pair with a code.
- **Avahi** (avahi-daemon 0.8): our responder shares port 5353 with it, and `avahi-browse`
  resolves our record. Found and fixed: it announced Docker's bridge (`docker0`, up with no
  link) beside the machine's address; only reachable addresses are announced now.
- **Window frame**: with KWin's compositing off, GPUI took KWin for a compositor and drew the
  shadow, which showed black. agentZ now draws an opaque frame of its own there (border,
  square corners, grips inside the edges); resizing, Maximize, Restore and Close work.
  The desktop's 2× scale came only through `GDK_SCALE` (no `Xft.dpi`), so the app was at 1×;
  it reads `GDK_SCALE` now. Not seen: the frame with a compositor running.
- **Tests on Linux**: all pass, except three that fail only under Devin's global git
  `insteadOf` (they pass with `GIT_CONFIG_GLOBAL=/dev/null`), and a "Text file busy" race in
  the binary tests, fixed.
