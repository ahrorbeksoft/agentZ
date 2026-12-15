# Connections: design decisions

Picked on the design board (`design/connections/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Where a machine’s routes show: A. A routes list under the row

*Seeing*

**Today:** Settings › Machines, one line per machine (`settings_page/machine_routes.rs` `render_route_part`): the route in use with its icon, kind, address and round trip, then the status: “This network 192.168.1.40 · 3 ms · Connected”. Hovering that line (only when the machine has two or more routes) shows a tooltip listing every route in the order they’re tried: its round trip when it answered, “Not reachable” when it didn’t, nothing when it wasn’t tried. Offline, the line names SSH’s route, else the first. Nothing can be clicked.

**A. A routes list under the row** (from t3code: SavedEnvironmentRows.tsx (“3 routes ›” in the line), EnvironmentRoutesList.tsx): The machine’s line ends with “4 routes ›”. A click opens the routes under the row, in the order they’re tried: one line each with In use, the address, its round trip or why not, and “found automatically”. It stays open until closed. Every control in the topics below lives in this list.

## 2. What each route says: A. State, round trip, and the reason

*Seeing*

**Today:** A route has two facts (`server_client/routes.rs` `RouteStatus`): whether it answered when last tried, and its round trip. The tooltip shows “· 24 ms”, “· Not reachable”, or nothing for a route never tried. Why a route failed is written only to the log (`connection/native.rs`: `log::info!("{label} over {kind}: {error}")`). Routes above the one in use are tried by really connecting every 30 seconds; network routes below it are asked who they are (`network::probe`); SSH below it is never checked. The round trip of the route in use is a `Ping` every 30 seconds.

**A. State, round trip, and the reason** (from t3code: EnvironmentRoutesList.tsx (“In use”, “Sign-in refused” with what to do under it); herdr: machine_diagnostics.rs (the error itself)): Each route says In use, or its round trip when it answers, or one word (Not reachable, Not paired, Not tried) with the reason under it as the log has it (“Didn’t answer within 5 seconds”, “This Mac has no token for it”), when it was tried, and what fixes it.

## 3. Choosing the route: C. Order, and Use Only

*Choosing*

**Today:** The order is a constant (`agentz_client/src/routes.rs`, `RouteKind`’s order and `ordered`): Local, This network, Tailscale, Relay, SSH. Connecting tries them one after another (`connect_first`), each within its deadline (This network 3 s, Tailscale 5 s, Relay 8 s; SSH and the socket bound their own), and keeps the first that connects. While connected, every 30 seconds, as the Mac wakes and when discovery finds a higher route, it tries the routes above the one in use and moves to the first that connects (`move_up`). There is no setting: a machine’s profile keeps only its SSH target and the addresses it was paired at.

**C. Order, and Use Only** (from t3code’s order (EnvironmentRoutesList.tsx) + new): A’s list, and a pin on each route: Use Only This holds the connection on that route (it says Only; the others dim and aren’t tried) until you unpin it. Unpinned, the order rules.

## 4. For one machine, or for all: B. A default, and a machine’s own

*Choosing*

**Today:** One order for every machine, in code (`RouteKind` in `agentz_client/src/routes.rs`). Nothing is kept per machine but its SSH target and paired addresses (`MachineProfile` in `app_settings.rs`).

**B. A default, and a machine’s own** (from new (today’s one order, made a setting; t3code’s per-machine order on top)): Machines gets one Route order row for every machine: the kinds in the order they’re tried, dragged to change. A machine follows it until its own list is reordered or pinned; then it says Own order, with Reset.

## 5. When the route in use drops: A. The next route that answered, at once

*When it drops*

**Today:** When the connection closes (`server_client/connection.rs` `maintain_connection`) the machine becomes Reconnecting, waits its backoff (0.5 s, doubling up to 2 minutes while it keeps failing; back to 0.5 s once a connection has lasted a minute), then tries every route again from the top, each within its deadline. A route that stalls without closing isn’t left: the 30-second check only notes that its ping wasn’t answered within 10 seconds. The connection is closed when the Mac wakes and a ping fails (`system_woke`), or when the transport gives up (ssh’s keepalives, 4 × 15 s). The picture shows a machine waiting to reconnect (mini).

**A. The next route that answered, at once** (from t3code: its routes fall back and its supervisor probes before replacing (connection/supervisor.ts); herdr: endpoint/health.rs (a ping every 5 s, 10 s to answer)): A ping every 5 seconds notices a stalled route within 10. On a drop there’s no backoff: agentZ connects over the routes that answered the last check, in order, then the rest. It moves back up when the better route answers, as today.

## 6. What you see while it switches: A. Quiet for five seconds

*When it drops*

**Today:** Any drop makes the machine Reconnecting at once: the composer is replaced by a callout, “devbox1 is offline”, “… New messages can be sent once it reconnects.” (`agent_view/notices.rs` `render_offline_notice`; the draft stays in the editor), the title bar shows the machine’s icon with a dot and “devbox1 · Reconnecting…” (`shell/title_bar.rs`), and Settings › Machines’ line turns red. When it’s back, every open thread and terminal subscribes again (`ServerClient::connected`). Moving up to a better route is silent: the new connection is made first, then the old one closed. Nothing ever says which route a machine moved to. (No picture: a headless render of a whole thread with its composer wasn’t captured in this round. Option E draws the callout from the code.)

**A. Quiet for five seconds** (from t3code: docs/internals/09_connection-runtime.md (an involuntary disconnect keeps what’s cached; transport health and what’s shown are separate)): While agentZ is switching routes, the thread stays as it is for up to 5 seconds: the composer open, the draft kept, Send waiting. Only after that does today’s offline callout show. A change of route shows nothing in the thread.

## 7. Adding a route to a machine: D. Learned while connected

*A machine’s routes*

**Today:** There is no “add a route”. A machine added over SSH gains network routes by itself: discovery matches servers on this network and the tailnet to it by machine id (`machines/found.rs`), and its server hands this Mac a token over SSH (`IssueDeviceToken`). A paired machine gets SSH through Edit…, whose dialog (“Edit Machine”) shows an empty SSH target field (`machine_modal.rs`). Pairing a saved machine again at another address goes through Add Machine › Pair: `save_paired` finds the machine with the same id and adds the address to it, saying nothing. The relay is switched on in Sharing on that machine. Found lists only servers that aren’t added. The picture shows Edit… on proton, and Add Machine › Pair.

**D. Learned while connected** (from t3code: learned LAN and Tailscale routes and “Pair directly” (docs/user/remote-access.md); agentZ’s trust over SSH (design/network-access 3 A)): Once connected any way, agentZ asks the server where else it listens (this network’s addresses, its tailnet name, its relay host) and for a token, and adds those as routes by itself, marked “learned”. Only SSH still needs typing.

## 8. Removing a route, or turning it off: B. A switch on each route

*A machine’s routes*

**Today:** Nothing removes a route. A paired address stays in the machine’s profile for good (`machine_modal/pairing.rs` `save_paired` only adds). A route found on the network comes and goes with discovery. An SSH machine’s target can be changed in Edit… but not emptied (an empty target is taken only for a machine saved without one). The only switches are the whole machine’s: its switch (connect or not) and Remove….

**B. A switch on each route** (from new): Each route has a switch. Off, it stays listed, dimmed, and is never tried. Nothing is removed.

## 9. The route, outside Settings: E. Only in Settings

*Elsewhere*

**Today:** A route mark, one icon with no words, beside the machine’s name in New Thread’s machine picker (`project_copies.rs`) and in the thread’s details (`thread_inspector.rs`): Wi-Fi for this network, the network mark for Tailscale, a cloud for the relay, a terminal for SSH (`server_client/routes.rs` `route_mark`). The title bar shows a machine’s icon only while it can’t be reached (Reconnecting or needing attention); clicking it opens Settings › Machines (`shell/title_bar.rs`). (No picture: the thread’s details weren’t captured in this round. Option E draws the mark from the code.)

**E. Only in Settings** (from today): The mark stays as it is. Seeing and choosing routes happens in Settings › Machines only.

## 10. Smaller controls that are missing: A. Check Now + E. Reconnect + D. A log of route changes + B. Pair, on a route that isn’t

*Elsewhere · pick any*

**Today:** Retry Now shows only while a machine is offline (`machines_page.rs`); connected, its routes are checked every 30 seconds and can’t be checked on demand. A network route this Mac has no token for fails with “this Mac isn’t paired with it”, in the log only. A machine’s error can’t be copied. A change of route is recorded only as a log line (“moving to Tailscale …”).

**A. Check Now** (from herdr: `herdr machine status` (checks saved machines without prompting) and its click-to-retry badge): A button on a machine’s routes (and Check All in Machines’ header) that tries every route now and updates the list, connected or not.

**E. Reconnect** (from herdr: its retry (machine_diagnostics.rs retry_machine), for a live connection too): Today’s Retry Now, also while connected: closes the connection and connects again from the top of the order.

**D. A log of route changes** (from new): A machine’s last 20 route changes, opened from its routes: “14:02 moved to Tailscale: This network didn’t answer within 3 seconds”.

**B. Pair, on a route that isn’t** (from t3code: “Pair directly” and “Sign-in refused … Pair this address again” (EnvironmentRoutesList.tsx)): A route this Mac has no token for says Not paired, with Pair. Connected another way, it pairs with no code (the token is asked for over the live connection, as over SSH today); otherwise it asks for the machine’s code.
