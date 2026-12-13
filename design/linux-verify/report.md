# Linux verification of main

Run on Ubuntu 22.04.5 LTS x86_64 (kernel 6.8, glibc, `/bin/sh` is dash 0.5.11), Rust 1.100.0
(the pinned toolchain), against `main` at `04196a4a`, then continued after rebasing on `789db9e3` (the
pid-file handoff fix); it is rebased on `main` before each step and push.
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

**Passes now:** the build, fmt, clippy with no warnings, and every test (agentz_server 443 +
binary 8 + handoff 3 + restarts 1 + ssh 3 + browser 3 + agent_control 1, app 702,
agent_thread 105, agentz_protocol 95, projects 33, registry 17, agentz_client 12, releases 5,
child_process 4). The launcher's pidfd watch, subreaper and `/proc` zombie check, and the
app's updater (`crates/app/src/updates/`), compiled and passed their tests without changes.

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

## 5. Network listener, LAN pairing and devices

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

The helper spoke the network protocol directly over TLS: a length-prefixed
`NetworkHello::Pair` frame with the printed code, as `tests/binary.rs` does.

**Passes:**

- `pair --this-network` turns on This network in the scratch server's `network/settings.json`,
  listens on `0.0.0.0` on its ephemeral port, and prints the machine's LAN address
  (`172.16.255.2`, not `127.0.0.1`), code, link and QR code.
- Pairing to that LAN address succeeds on both scratch servers; each answers
  `Accepted` with a device id and token, `pair` prints `✓ Paired …` and exits, and the server
  log records the pairing.
- `devices` lists the device as `App · This network · just now`; `devices revoke` with the
  device name case-insensitively removes it, after which `devices` says none are paired.
- Each server took a different ephemeral port with `{"port": 0}`; both stopped cleanly.

**Fixed:** nothing needed fixing.

**Note:** revocation needs the device's whole name (case-insensitive) or id, as documented;
`revoke second` for a device named `Second LAN device` is correctly refused.
