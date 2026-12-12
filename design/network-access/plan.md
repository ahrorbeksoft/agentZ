# Network access: plan

How browsers, machines on the same network and machines over Tailscale would reach a server,
under the design round in this folder. The round decides what it looks like; this is what it
stands on. t3code (`docs/user/remote-access.md`, `docs/internals/05_remote.md`) is the model;
its relay (T3 Connect) is left out: machines elsewhere are reached over Tailscale.

## What there is today

- Each server listens only on `server.sock`; other machines are reached by `ssh <host>
  agentz-server proxy`, stdio to that socket (`agentz_client/src/ssh.rs`).
- The protocol is length-prefixed JSON over any byte stream (`agentz_protocol/src/framing.rs`),
  with a handshake that carries the machine id, so it runs unchanged over another stream.
- The pages server (`agentz_server/src/pages.rs`) is HTTP on 127.0.0.1 with a token.
- `crates/gpui_web` is GPUI's browser platform (WebGPU with a WebGL2 fallback), copied but
  unused.

## The server

1. **A network listener** (`agentz_server/src/network/`), off by default, switched per route in
   Sharing: one port (7400, or the next free one) on this network's addresses and/or the
   tailnet address. It speaks TLS with the server's own key (`network/identity.key`, made once,
   ed25519, self-signed certificate); an app pins its fingerprint when it pairs, so no
   certificate authority is involved. Over it run the same framed protocol (apps) and HTTP with
   a WebSocket (browsers), told apart by the first bytes.
2. **Announcing on this network**: Bonjour/mDNS `_agentz._tcp` with the machine id, name,
   version and fingerprint in its TXT record, only while the network switch is on (macOS:
   `dns-sd`'s API; Linux: Avahi, or a plain mDNS responder in Rust where Avahi is missing).
3. **Tailscale**: `tailscale status --json` tells whether it runs, the tailnet name and this
   machine's tailnet address; `tailscale whois <addr>` tells who a connection is from (round
   topic 3 C). With Browsers on, `tailscale serve --bg --https=443 http://127.0.0.1:<port>` for
   real HTTPS, removed when they're switched off (topic 6 A).
4. **Pairing and devices** (`network/pairing.rs`, `devices.json`): each paired app or browser
   gets a device id and a token (only its hash kept), with a name, kind and when it was last
   seen; Revoke deletes it and closes its connections. Pairing codes and links are one-time,
   10 minutes. A device unused for 30 days must pair again (t3code's rule). Requests to allow a
   device go to every connected app as an event.
5. **Trust from SSH** (topic 3 A): an app already connected over SSH asks for a device token
   over that connection, then uses it on the other routes.
6. **Browsers**: the server serves the web build (index.html, the wasm and fonts) and upgrades
   `/connect` to a WebSocket carrying the same frames.

## The app

1. **Routes** (`agentz_client/src/routes.rs`): a machine has a list of routes (local socket,
   this network, Tailscale, SSH), each with an address. Connecting tries them in order with
   short deadlines, checks the server's fingerprint and machine id before sending the token
   (t3code: routes are untrusted hints), and keeps the first that works. While on a lower
   route it probes the higher ones every 30 seconds and on wake, and moves when one answers.
   A route change is a reconnect the user doesn't see: subscriptions are made again as after
   Reconnecting today.
2. **Discovery**: Bonjour browsing for `_agentz._tcp`, and the tailnet's peers probed on the
   agentZ port. Found servers whose machine id is already known become routes of that machine;
   others are Found (topic 2).
3. **Settings**: Machines shows each machine's route; Sharing (or wherever topic 4 puts it)
   sets each machine's switches and devices through requests to that machine's server, so a
   headless devbox1 is set from this Mac.

## agent.1lc.uz (the update of December 12)

The user wants agentZ in a browser at agent.1lc.uz, with no app installed, reaching servers
directly; Tailscale optional; pairing by a code from `agentz-server pair`. 1lc.uz's DNS is on
Cloudflare. Round topics 8, 9, 11 and 12 decide the parts below; this is what they stand on.

Picked (December 13): the site only (8 A), on Cloudflare Workers; address and code (9 A);
Tailscale for browsers at home and away (11 D, 12 A); the web app with everything the desktop
app has, as t3code's (7 A, the user's note).

- **Browsers' rule:** an https page opens only `wss://` connections to a name with a trusted
  certificate (mixed content). Tailscale HTTPS (`tailscale serve`) gives one, so browsers reach
  machines only at their tailnet names (`wss://devbox1.tail4c2e.ts.net`); a LAN address is
  blocked, and no `lan.1lc.uz` names or certificates are made.
- **The site:** a Cloudflare Worker serving static assets (the wasm, fonts, `index.html`;
  the user: Pages is superseded by Workers), deployed by the release script with each version.
  No Worker code beyond serving files: nothing for pairing or DNS. It keeps no data; the browser
  stores its machines and device tokens and caches the app for offline use.
- **Pairing:** Add a Machine asks for the address and the code that `agentz-server pair` or
  Sharing shows. Pasting the pairing link, or the line `agentz-server pair` prints, into either
  field fills both (the user's comment on 9 A). The browser connects to the address and the
  server checks the code.
- **Servers** check a WebSocket's `Origin` and let in `https://agent.1lc.uz` only (and the
  app's own connections). `agentz-server pair` prints the address, code, link and QR code and
  waits for the browser; `agentz-server devices` lists and revokes.

## The browser

The app built for `wasm32-unknown-unknown` with `gpui_platform`'s web backend, if topic 7
picks A. What it takes:

- The app crate must build without what a browser lacks: `tokio` sockets, `std::fs`,
  spawning `agentz-server`, SSH, `dirs`, sounds, login items, the editor opener. These go
  behind a `native` feature or `cfg(not(target_family = "wasm"))`, with a WebSocket transport
  in `agentz_client` (`transport/web.rs`).
- What the app keeps in files (saved machines, layout, theme) goes to the browser's storage.
- Built single-threaded (`gpui_web` without `multithreaded`), so the page needs no
  cross-origin isolation headers and works on plain HTTP too (WebGL2 there).
- `tooling/build-web.sh` runs `wasm-bindgen`; the server embeds the result, so each server
  serves the web app of its own version.

## Order of work

1. Network listener with TLS, devices and pairing by code; Sharing page; `agentz-server pair`.
2. Routes in the app, Bonjour on this network, trust from SSH.
3. Tailscale: listening on the tailnet, finding peers, `whois` trust, `tailscale serve`.
4. The web build: split the app's native parts, WebSocket transport, served by the server.

## Open questions

- Phones: GPUI's web platform has little touch support; round topic 7 C would add a page of
  its own for them.
- Linux without Avahi: a small mDNS responder in Rust, or no announcing there.
