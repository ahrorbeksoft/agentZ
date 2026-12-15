# Web capture rig for the thread view (topics 6–11, 16)

Drives the GPUI web app in headless Chrome on the Linux build box against a scratch
`agentz-server` with the mock agent, and captures the phone and desktop thread-view
screenshots of `design/mobile-view`. `before/` has the captures of the unchanged app.

Everything runs on the box (`devin-linux`, `~/work/agentz-55d97ad1`); the Mac only holds
these scripts and the shots. Node is the box's nvm Node 24
(`~/.nvm/versions/node/v24.22.3/bin`).

## Pieces (all on the box)

- `/tmp/az-data-104` — the scratch server's data dir: the mock agent in `agents/custom.json`
  with one account, `network/settings.json` `{"browsers": true, "port": 8105}`.
- `/tmp/az-proj-104` — a scratch git repo the threads work in (project id 0).
- `/tmp/az-rig-104` — the rig: copies of these scripts, the self-signed cert, logs,
  `threads.json` (the scenario threads' ids).
- `rig.sh server|serve|chrome|all|stop` — starts the pieces (each a no-op when running):
  - the scratch server: `AGENTZ_DATA_DIR=/tmp/az-data-104 AGENTZ_TAILSCALE= …/target/debug/agentz-server run`
  - `sudo python3 serve.py` — target/web on `127.0.0.1:8104` (plain, convention port) and on
    `127.0.0.1:443` TLS with a self-signed cert for `agent.1lc.uz`. The page must be at
    exactly the origin `https://agent.1lc.uz`: the server lets only that `Origin` into
    `/connect` (`crates/agentz_server/src/network/websocket.rs`). 443 needs root;
    tailscale's own listener is on the tailscale interface, not loopback, so it's free.
  - headless Chrome on `127.0.0.1:9224` with `--host-resolver-rules=MAP agent.1lc.uz 127.0.0.1`,
    `--ignore-certificate-errors`, `--disable-features=LocalNetworkAccessChecks`.
- Pairing is done once by hand (it persists in the browser profile): open
  `https://agent.1lc.uz/pair#127.0.0.1:8105/<secret>` from `agentz-server pair` and click
  Pair — in desktop emulation, the Add Machine sheet doesn't fit the phone layout.

## Capturing

```sh
ssh ubuntu@devin-linux.tail7f203f.ts.net
export PATH=$HOME/.nvm/versions/node/v24.22.3/bin:$PATH
cd /tmp/az-rig-104
bash rig.sh all          # no-ops for what's running
node capture_all.mjs /tmp/az-out --profile phone       # the phone scenarios
node capture_all.mjs /tmp/az-out-desktop --profile desktop
node capture_all.mjs /tmp/az-out-1024 --profile desktop-1024 --only 06-conversation
```

`capture_all.mjs` creates the approval/question/plan threads fresh each run (they stay
pending) through `azctl.py`; if duplicates pile up, list with
`python3 azctl.py /tmp/az-data-104 threads` and delete with
`python3 azctl.py /tmp/az-data-104 raw '{"DeleteThread": <id>}'`.

`capture.mjs` is the interactive single-step driver (`shot`, `tap x y`, `type`, `key`,
`swipe`, `scroll`, `open`, `eval`) for finding coordinates. Careful: every invocation
re-applies its profile (phone unless `--profile` says otherwise), so pass `--profile` on
each command of a chain, and CDP emulation overrides can still die between sessions —
for anything chained, extend `capture_all.mjs` instead.

Both drivers emulate dark `prefers-color-scheme` (`Emulation.setEmulatedMedia`), which the
app follows — the captures are dark to match the `design/mobile-view` mocks. Light would be
the headless default otherwise.

Leftover attention: pending permission/question/plan threads pile up across runs and put
the machine's "needs approval" banner into every capture. Cancel their turns (or all
threads') before a batch:
`for i in $(seq 1 40); do python3 azctl.py /tmp/az-data-104 cancel $i 2>/dev/null; done`

## Gotchas found while building it

- Emulated DPR 3 can't represent a real phone: emulation doesn't rasterize at the emulated
  ratio, so `devicePixelContentBox` keeps reporting CSS pixels and `gpui_web`
  (`window.rs`) computes logical width = css ÷ dpr — the layout renders at a third of the
  viewport, everything three times too big. The phone profile therefore uses DPR 1, which
  is what the December 14 audit's 390-px shots were taken at. Whether real phones hit the
  same math is worth checking on a device: if they do, the current phone UI is giant.
- The static server must answer every route with `index.html` (the app routes
  `/pair`, `/<machine>/<thread>` itself).
- Reusing a pairing link or re-navigating to the same URL is a same-document no-op in
  Chrome: go through `about:blank` first.
- `pkill -f` patterns match the ssh command line itself; `rig.sh` brackets them.
