# Updates: plan

How the app and every machine's server would update from within the app, under the design
round in this folder. The round decides what it looks like; this is what it stands on. Zed's
`auto_update` (the app), t3code's update UI and outdated-host update (`apps/desktop/src/updates/`,
`apps/web/src/components/sidebar/`, `packages/client-runtime/src/connection/`) and herdr's
`herdr update` (`src/update.rs`) are the models.

## What there is today

- **Releases** (`.github/workflows/release.yml`): a `v<version>` tag builds and publishes a
  GitHub release with `agentZ-macos-aarch64.dmg`, `agentZ-macos-x86_64.dmg`,
  `agentZ-linux-x86_64.tar.xz`, every platform's `agentz-server-<rust target>.gz`, and
  `SHA256SUMS` over all of them; notes come from `--generate-notes`. The app and the server
  share one version (the workspace's in `Cargo.toml`).
- **Installing** (`site/install.sh`): latest release (or `AGENTZ_VERSION`), checked against
  `SHA256SUMS`; on a Mac the DMG for the chip, mounted, `agentZ.app` copied out with `ditto`
  into `/Applications` (curl doesn't quarantine it, so the self-signed bundle opens without
  notarization); on Linux the tar.xz into `~/.local/agentz.app`. The app never updates itself.
- **Servers** (Machines over SSH in `docs/architecture.md`): a published app downloads other
  machines' `agentz-server-<target>.gz` from its own release (`remote_server_binary`, cached in
  `remote-servers/<tag>/`), uploads it over SSH to `~/.agentz/server/`, then sends
  `Request::HandOff`: the running server starts the binary now at its path and hands it its
  socket, terminals and agents (the live hand-off). This Mac's server hands off to the binary
  in the app bundle. `agentz-server update` sends the same hand-off from a shell.
- **Versions** (`agentz_protocol`): `ClientHello` and `ServerWelcome` carry
  `PROTOCOL_VERSION` (1, never raised); a mismatch makes the server answer with
  `welcome.error`. The payload enums have no `Unknown` fallback, so a frame one side doesn't
  know is a protocol error that drops the connection.

## Reading releases

- One source: `https://api.github.com/repos/<owner>/agentZ/releases/latest` (or
  `/releases/tags/v<version>` for a given version), unauthenticated, with `Accept:
  application/vnd.github+json` (t3code's `resolveNewestVersion`). The asset list gives the
  download URLs; `SHA256SUMS` is fetched from the same release. GitHub's limit of 60
  unauthenticated requests an hour per address is far above an hourly check.
- No release channels: there is one stream of tags. A draft or prerelease isn't `latest`, so
  it's never offered.
- **When** (round topic 1): 15 seconds after start, hourly, and 15 seconds after wake (t3code's
  `AUTO_UPDATE_STARTUP_DELAY` and poll interval; Zed polls hourly too). A check that fails is
  retried at the next tick and logged, and shows nothing unless it was a manual check.
- **Which builds check**: only a published app (built with `AGENTZ_RELEASE_TAG`). A development
  build has no release to compare with and never checks; Settings says why (round topic 5).
- The version is compared as semver against the app's own; only newer is offered.

## Verifying

- Every download (the app's DMG or tar.xz, any `agentz-server-<target>.gz`) is checked against
  the release's `SHA256SUMS` before it's unpacked, as `install.sh` and `remote_server_binary`
  do already; a file the sums don't name, or that doesn't match, is deleted and nothing is
  installed (round topic 10).
- Downloads go to a temporary file beside where they'll be used (`updates/<version>/` in the
  data directory for the app; beside the binary for a server, herdr's
  `.herdr-update-<pid>.tmp`), so the final rename never crosses file systems.
- `SHA256SUMS` comes from the same GitHub release over HTTPS, so it guards against a broken
  download, not a replaced release. Signing the sums is left out (none of the models do more
  than HTTPS and a checksum); see Open questions.

## Installing the app

- **macOS**: the DMG for the Mac's chip, not the running build's (`sysctl hw.optional.arm64`, so
  an Intel build under Rosetta moves to the Apple one; t3code warns about the same case).
  Mounted read-only with `hdiutil attach -nobrowse`, `agentZ.app` copied with `ditto` into
  `updates/<version>/agentZ.app`, unmounted. Then, in the same directory as the installed
  bundle: the new bundle renamed in as a sibling, the old one renamed aside and the new one
  renamed to `agentZ.app` (two renames, so a crash leaves one whole bundle), the old one deleted
  after the restart. The app's own HTTP download sets no quarantine attribute (the app doesn't
  opt into `LSFileQuarantineEnabled`), so the self-signed bundle opens as it does from
  `install.sh`. A running app keeps working from its renamed bundle; it loads its assets from
  its binary (rust-embed).
- **Linux**: the tar.xz unpacked into `updates/<version>/`, then swapped with
  `~/.local/agentz.app` by the same renames; the `~/.local/bin/agentz` link and desktop entry
  already point there.
- **Where it may install**: only an app at the place `install.sh` puts it (`/Applications/
  agentZ.app` or `~/.local/agentz.app`) and writable by the user. Anything else (a copy
  elsewhere, a package, `target/`) offers the download page and says why.
- **When** (round topic 4): after the download (Zed), so Restart to Update only relaunches; or on
  click, with or without t3code's countdown.
- **Relaunching**: the app starts the new bundle's executable detached (`open -n` on a Mac, a
  new session on Linux, without the variables AGENTS.md's run steps strip), then quits. Windows are restored by the existing layout state. The app is only a
  client, so this stops no turn or terminal.
- **This Mac's server**: the bundle carries it, so after the swap the server at the bundle's
  path is the new one; the relaunched app sees the running server is older (the binary's
  modification time, as today) and sends `HandOff`, as part of the Update.
- **Windows** is the Windows round's (its installer); nothing here assumes it.

## A server's own download

- A new request, `Request::UpdateTo { version }` (and `agentz-server update --latest
  [version]`, round topic 8): the server reads the release as above, downloads
  `agentz-server-<its own target>.gz`, checks it, unpacks it beside its binary, sets it
  executable, renames it over its own path (herdr's `install_downloaded_update`), records its
  SHA-256 for `ServerWelcome::build`, then does what `HandOff` does today. It reports progress
  as events (`downloading` with a percentage, `verifying`, `handing off`) so the app's row and
  Update list can show it. On failure it answers with the reason and keeps running the old
  binary; a binary renamed in but not handed off to is left in place, as after an SSH upload.
- The server already has an HTTP client (Zed's `http_client` with `reqwest_client`, used for
  the registry and usage readers), and the app reads releases with it in `server_binary.rs`;
  release reading and checking move to code both share.
- **Fallback** (round topic 7): when the server can't reach GitHub, the app sends the binary,
  over SSH as today or, for a machine reached only over the network, over the agentZ
  connection in chunks (`Request::UploadServer`), then asks for the hand-off.
- **The version**: servers update to the app's version, not the newest release (t3code:
  "Servers to <version>"), so a machine is never ahead of the app that updated it.

## The protocol gate

- The handshake is the part that never changes: `ClientHello` and `ServerWelcome` keep their
  fields' names and meaning across releases (new fields only with `#[serde(default)]`), and
  so do the requests an outdated server must still take: `UpdateTo`, `UploadServer` and
  `HandOff`, framed in a small enum of their own (`BareRequest`) rather than the big
  `Request`, so adding a request never breaks them. That's t3code's outdated-host path: the
  client talks only the bare protocol to a server it can't otherwise use.
- **Gate** (round topic 9): on the protocol version (A, bumped by hand when frames change), or
  on the release version (B: the server's `server_version` against the app's). A gated
  connection stops after the welcome: the machine shows as needing an update, its threads stay
  listed but closed (as an offline machine's are), and Update runs over the bare connection;
  after the hand-off the app reconnects normally. A server newer than the app (updated from
  another computer) gates the other way: it offers the app's update instead.
- The SSH upload path doesn't depend on the gate (it runs over ssh, not the protocol), so an SSH
  machine can always be brought up to date.

## Failures

- Download failed, checksum mismatch, can't install (permissions, disk full), not back within 2
  minutes of a hand-off (t3code's `HANDOFF_TIMEOUT_MS`): each a reason string shown on the
  Update button's list with Retry (round topic 10). A failed hand-off keeps today's
  `ConfirmRequest::restart_after_failed_handoff`.
- `agentz-server update --latest` prints each step and exits non-zero with the reason; the old
  server keeps running.

## Order of work

1. Reading releases and verifying, shared by the app and the server (a small crate, or in
   `agentz_client`, used by `remote_server_binary` too).
2. `UpdateTo` and `agentz-server update --latest`; the bare handshake and gate.
3. The app's check, download and install on macOS and Linux, and Restart to Update.
4. One Update for the app and servers (round topic 3), its list, progress and failures.

## Open questions

- Signing `SHA256SUMS` (minisign, with the public key in the app) would guard against a
  replaced release; none of the models sign beyond HTTPS, so it's left out unless asked.
- A server that has no internet and no SSH (reached only over the network) relies on the app
  sending the binary over the agentZ connection; if topic 7 doesn't pick that, it needs a
  shell and `agentz-server update --latest` with a file at hand.
