# Network access: design decisions

Picked on the design board (`design/network-access/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. A machine reached several ways: A. The route in use in the line, the rest on hover

*Machines*

**Today:** One way per machine: This Mac over its socket, others over SSH (`machines_page.rs` `render_machine_row`: “SSH devbox1 · Connected”). Every byte to devbox1 goes through ssh and the proxy, even when it sits on the same desk.

**A. The route in use in the line, the rest on hover** (from t3code’s environment routes (remote-access.md, “Reach one machine several ways”)): The line names the route it’s connected over and its round trip: “This network · 192.168.1.40 · 3 ms · Connected”. agentZ tries This network first, then Tailscale, then SSH, and moves back up by itself when a better one answers (you come home). Hovering the line lists every route with whether it answers.

## 2. Servers found nearby and on the tailnet: A. A Found section under Machines

*Machines*

**Today:** Nothing is found: every other machine is added by hand with its SSH address (Add Machine, `machine_modal.rs`).

**A. A Found section under Machines** (from t3code’s LAN and Tailscale discovery, new layout): Under the machines, “Found” lists every agentZ server agentZ sees that isn’t added: on this network (Bonjour, `_agentz._tcp`) and on your tailnet (peers from `tailscale status` that answer as agentZ). Each says where and its version, with Add, which pairs (topic 3). A machine already added never shows here; its new routes join its row (topic 1).

## 3. Letting an app or browser in: A. Over SSH, already trusted + C. Your own tailnet is trusted + D. A link or QR code

*Machines · pick any*

**Today:** Only this Mac’s own user reaches the server (its socket is the user’s), and SSH lets in whoever SSH lets in. Nothing else listens.

**A. Over SSH, already trusted** (from new (Zed and herdr trust SSH)): A machine you already have over SSH hands this app a key through SSH, so its network and Tailscale routes connect with no code. Nothing to see: devbox1 just starts using the faster route.

**C. Your own tailnet is trusted** (from new (Tailscale’s identity, its WhoIs)): Over Tailscale the server asks Tailscale who’s connecting. If it’s the same Tailscale user as the server’s machine, it’s let in with no code; anyone else shared into your tailnet still pairs. A switch in Sharing (topic 4), on by default.

**D. A link or QR code** (from t3code’s pairing link (t3 pair)): Sharing (topic 4) has Pair a Device: a link with a secret good for 10 minutes and once, as a QR code for a phone. Opening it in a browser (it opens agent.1lc.uz) or another agentZ lets that device in. `agentz-server pair` prints the same in a terminal, with a code to type instead (topic 9).

## 4. Where a machine’s network access is set: B. A Sharing page, per machine

*Machines*

**Today:** There’s nothing to set: the server listens only on its socket.

**B. A Sharing page, per machine** (from t3code’s Settings › Sharing & access, with Settings’ machine picker): A Sharing page in Settings, beside Machines, with the machine picker at its top as Skills and Storage have: the switches, Pair a Device, who can connect (topic 3), and the devices let in with Revoke.

## 5. Seeing how you’re connected: C. A route mark beside the name

*Machines*

**Today:** Machines show as their icons in the project switcher and New Thread’s machine picker, named in tooltips; an offline one is dimmed. The title bar shows only an outdated server.

**C. A route mark beside the name** (from new): In New Thread’s machine picker and the thread’s header, a small mark after the machine’s name: Wi-Fi for this network, the network mark for Tailscale, a terminal for SSH.

## 6. Using Tailscale: A. Use the Tailscale already running

*Tailscale*

**Today:** agentZ knows nothing of Tailscale; a tailnet machine works only as an SSH address you type.

**A. Use the Tailscale already running** (from t3code’s Tailscale routes and Tailscale HTTPS): Where Tailscale runs, the server listens on its tailnet address and agentZ finds tailnet peers with `tailscale status --json`. For browsers it turns on `tailscale serve` (HTTPS with a real certificate at devbox1.tail4c2e.ts.net, which agent.1lc.uz can connect to) when you switch Browsers on, and off when you switch them off. Where Tailscale isn’t installed or signed in, Sharing says so with a link to install it.

## 7. What a browser shows: A. The whole app

*Browser*

**Today:** There’s no browser version. The server’s pages server shows artifacts (documents and designs) in the browser, on 127.0.0.1 only.

**A. The whole app** (from GPUI’s web platform (gpui_web, already in crates/), as Zed builds for the web): The same app compiled to WebAssembly, loaded from agent.1lc.uz (topic 8) and drawn by GPUI in the page (WebGPU, or WebGL2 where it’s missing). Every view is there: threads, Workspaces, terminals, Settings. It talks to each server over a WebSocket with the same protocol the app uses.

**Note:** The web app has all the functionality the desktop app has, as t3code's web app does (the user's word, December 13).

## 8. Where the web app is loaded from: A. agent.1lc.uz only

*Browser*

**Today:** December 10’s plan had each server serve the web app at its own address (devbox1.tail4c2e.ts.net, http://192.168.1.40:7400), so there was no website. agent.1lc.uz already answers through Cloudflare, which runs 1lc.uz’s DNS.

**A. agent.1lc.uz only** (from t3code’s hosted web (app.t3.codes)): agent.1lc.uz is static files (the wasm, fonts, index.html) on Cloudflare Pages, put there by the release script with each version, as every server is updated. It holds no data: the browser keeps its machines and their device tokens, and talks to each server directly (topics 11–13). The browser caches the app, so it opens with no internet at home and still reaches machines on this network. Servers serve no app, only the WebSocket, and let in pages from https://agent.1lc.uz alone.

**Comment on A:** cloudflare workers (pages is dead now, latest)

## 9. Pairing a browser at agent.1lc.uz: A. The machine’s address and its code

*Browser*

**Today:** December 10 picked “Type the code the machine shows” on the server’s own page, where the machine was the page’s own address. On agent.1lc.uz the page doesn’t know which machine the code is for.

**A. The machine’s address and its code** (from new): Two fields: the machine’s address (as `agentz-server pair` prints it, devbox1.tail4c2e.ts.net or devbox1.lan.1lc.uz) and its 6-digit code. The browser connects there and the server checks the code. agent.1lc.uz never sees either.

**Comment on A:** when pasted the address iwth code auto filled

## 10. Getting a code or link: A. In Sharing, with a QR code + B. <code>agentz-server pair</code>

*Browser · pick any*

**Today:** Nothing: there’s no address.

**A. In Sharing, with a QR code** (from t3code’s Sharing & access): Sharing’s Pair a Device shows the code, and a QR code of the pairing link to agent.1lc.uz for a phone.

**B. <code>agentz-server pair</code>** (from t3code’s t3 pair): On any machine, with or without the app (a server in a closet, a VPS), `agentz-server pair` prints the code, the link and its QR code in the terminal, and waits until a browser pairs (“Paired Safari on iPhone”). `agentz-server devices` lists what’s paired and `agentz-server devices revoke <name>` removes one.

## 11. agent.1lc.uz reaching a machine on this network: D. Tailscale at home too

*Browser*

**Today:** December 10 picked plain HTTP on this network (http://192.168.1.40:7400, served by the server). That works only for a page the server serves itself, not for agent.1lc.uz.

**D. Tailscale at home too** (from December 10’s topic 9 C): agent.1lc.uz reaches machines only at their Tailscale HTTPS names. At home the phone uses Tailscale too, which goes straight across the Wi-Fi.

## 12. Away from home: A. Tailscale only

*Browser*

**Today:** December 10 left remote to Tailscale alone, with no relay.

**A. Tailscale only** (from December 10’s round): Away from home, a machine is reached over Tailscale or not at all. A machine with a public address (proton, a VPS) gets a 1lc.uz name with a certificate as in topic 11 A, pointing at its public address, so it’s reached from anywhere.

## 13. Machines in the browser: B. Every machine it’s paired with

*Browser*

**Today:** Only the app connects to machines; each server knows only itself (the app relays between them).

**B. Every machine it’s paired with** (from t3code’s hosted web (its connection catalog kept in the browser)): As the app: the browser keeps its own list of machines and connects to each directly, on this network (topic 11) or over Tailscale, whichever answers, as the app’s routes do (topic 1). Each machine pairs once (topic 9). Machines reached only over SSH can’t be added from a browser.
