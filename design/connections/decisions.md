# Connections: design decisions

Picked on the design board (`design/connections/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Where a machine’s routes show: Not decided yet

*Seeing*

**Today:** Settings › Machines, one line per machine (`settings_page/machine_routes.rs` `render_route_part`): the route in use with its icon, kind, address and round trip, then the status: “This network 192.168.1.40 · 3 ms · Connected”. Hovering that line (only when the machine has two or more routes) shows a tooltip listing every route in the order they’re tried: its round trip when it answered, “Not reachable” when it didn’t, nothing when it wasn’t tried. Offline, the line names SSH’s route, else the first. Nothing can be clicked.

## 2. What each route says: Not decided yet

*Seeing*

**Today:** A route has two facts (`server_client/routes.rs` `RouteStatus`): whether it answered when last tried, and its round trip. The tooltip shows “· 24 ms”, “· Not reachable”, or nothing for a route never tried. Why a route failed is written only to the log (`connection/native.rs`: `log::info!("{label} over {kind}: {error}")`). Routes above the one in use are tried by really connecting every 30 seconds; network routes below it are asked who they are (`network::probe`); SSH below it is never checked. The round trip of the route in use is a `Ping` every 30 seconds.

## 3. Choosing the route: Not decided yet

*Choosing*

**Today:** The order is a constant (`agentz_client/src/routes.rs`, `RouteKind`’s order and `ordered`): Local, This network, Tailscale, Relay, SSH. Connecting tries them one after another (`connect_first`), each within its deadline (This network 3 s, Tailscale 5 s, Relay 8 s; SSH and the socket bound their own), and keeps the first that connects. While connected, every 30 seconds, as the Mac wakes and when discovery finds a higher route, it tries the routes above the one in use and moves to the first that connects (`move_up`). There is no setting: a machine’s profile keeps only its SSH target and the addresses it was paired at.

## 4. For one machine, or for all: Not decided yet

*Choosing*

**Today:** One order for every machine, in code (`RouteKind` in `agentz_client/src/routes.rs`). Nothing is kept per machine but its SSH target and paired addresses (`MachineProfile` in `app_settings.rs`).

## 5. When the route in use drops: Not decided yet

*When it drops*

**Today:** When the connection closes (`server_client/connection.rs` `maintain_connection`) the machine becomes Reconnecting, waits its backoff (0.5 s, doubling up to 2 minutes while it keeps failing; back to 0.5 s once a connection has lasted a minute), then tries every route again from the top, each within its deadline. A route that stalls without closing isn’t left: the 30-second check only notes that its ping wasn’t answered within 10 seconds. The connection is closed when the Mac wakes and a ping fails (`system_woke`), or when the transport gives up (ssh’s keepalives, 4 × 15 s). The picture shows a machine waiting to reconnect (mini).

## 6. What you see while it switches: Not decided yet

*When it drops*

**Today:** Any drop makes the machine Reconnecting at once: the composer is replaced by a callout, “devbox1 is offline”, “… New messages can be sent once it reconnects.” (`agent_view/notices.rs` `render_offline_notice`; the draft stays in the editor), the title bar shows the machine’s icon with a dot and “devbox1 · Reconnecting…” (`shell/title_bar.rs`), and Settings › Machines’ line turns red. When it’s back, every open thread and terminal subscribes again (`ServerClient::connected`). Moving up to a better route is silent: the new connection is made first, then the old one closed. Nothing ever says which route a machine moved to. (No picture: a headless render of a whole thread with its composer wasn’t captured in this round. Option E draws the callout from the code.)

## 7. Adding a route to a machine: Not decided yet

*A machine’s routes*

**Today:** There is no “add a route”. A machine added over SSH gains network routes by itself: discovery matches servers on this network and the tailnet to it by machine id (`machines/found.rs`), and its server hands this Mac a token over SSH (`IssueDeviceToken`). A paired machine gets SSH through Edit…, whose dialog (“Edit Machine”) shows an empty SSH target field (`machine_modal.rs`). Pairing a saved machine again at another address goes through Add Machine › Pair: `save_paired` finds the machine with the same id and adds the address to it, saying nothing. The relay is switched on in Sharing on that machine. Found lists only servers that aren’t added. The picture shows Edit… on proton, and Add Machine › Pair.

## 8. Removing a route, or turning it off: Not decided yet

*A machine’s routes*

**Today:** Nothing removes a route. A paired address stays in the machine’s profile for good (`machine_modal/pairing.rs` `save_paired` only adds). A route found on the network comes and goes with discovery. An SSH machine’s target can be changed in Edit… but not emptied (an empty target is taken only for a machine saved without one). The only switches are the whole machine’s: its switch (connect or not) and Remove….

## 9. The route, outside Settings: Not decided yet

*Elsewhere*

**Today:** A route mark, one icon with no words, beside the machine’s name in New Thread’s machine picker (`project_copies.rs`) and in the thread’s details (`thread_inspector.rs`): Wi-Fi for this network, the network mark for Tailscale, a cloud for the relay, a terminal for SSH (`server_client/routes.rs` `route_mark`). The title bar shows a machine’s icon only while it can’t be reached (Reconnecting or needing attention); clicking it opens Settings › Machines (`shell/title_bar.rs`). (No picture: the thread’s details weren’t captured in this round. Option E draws the mark from the code.)

## 10. Smaller controls that are missing: Not decided yet

*Elsewhere · pick any*

**Today:** Retry Now shows only while a machine is offline (`machines_page.rs`); connected, its routes are checked every 30 seconds and can’t be checked on demand. A network route this Mac has no token for fails with “this Mac isn’t paired with it”, in the log only. A machine’s error can’t be copied. A change of route is recorded only as a log line (“moving to Tailscale …”).
