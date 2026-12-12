// Network access, part 2: agentZ in a browser, at agent.1lc.uz (the update of December 12).

const NA_SITE = 'agent.1lc.uz';
const naSiteMark = () => '<span style="width:44px;height:44px;border-radius:10px;background:#3f4552;display:grid;place-items:center;font-size:22px;font-weight:700">Z</span>';
const naSitePage = (body) => `<div class="col" style="height:100%;align-items:center;justify-content:center;gap:14px;background:var(--ed)">${naSiteMark()}${body}</div>`;

// 7. What runs in the browser.
TOPICS.push({
  id: 'browser-app', section: 'Browser', title: 'What a browser shows',
  size: 'wide', rec: 'A',
  ask: 'Opening agent.1lc.uz in a browser: is that the whole app, or a page of its own?',
  now: 'There’s no browser version. The server’s pages server shows artifacts (documents and designs) in the browser, on 127.0.0.1 only.',
  options: [
    {
      key: 'A', name: 'The whole app', from: 'GPUI’s web platform (gpui_web, already in crates/), as Zed builds for the web',
      desc: 'The same app compiled to WebAssembly, loaded from agent.1lc.uz (topic 8) and drawn by GPUI in the page (WebGPU, or WebGL2 where it’s missing). Every view is there: threads, Workspaces, terminals, Settings. It talks to each server over a WebSocket with the same protocol the app uses.',
      good: 'One UI to keep; nothing missing in the browser.', cost: 'The biggest job: the app’s code must build without files, sockets or a local server, and the page downloads ~15 MB once. Phones get the desktop layout.',
      mock: () => naBrowser(NA_SITE, naAppInside({ machines: ['all'], w: 1000, h: 550 })),
    },
    {
      key: 'B', name: 'A page of its own', from: 'new, in the style of agentZ’s artifact pages',
      desc: 'An HTML page like the artifacts pages: the threads, a thread’s conversation with its tool calls folded, the composer, permissions and questions to answer, Stop. No Workspaces, terminals or Settings. Fits a phone.',
      good: 'Small and quick; works on a phone.', cost: 'A second UI to keep in step with the app, without most of it.',
      mock: () => naBrowser(NA_SITE, `<div class="row" style="height:100%;align-items:stretch;background:#24272d;font-family:-apple-system,BlinkMacSystemFont,sans-serif"><div class="col" style="width:260px;border-right:1px solid var(--b);padding:12px;gap:4px"><span style="font-weight:600;margin-bottom:8px">Threads</span>${NA_THREADS.map(([title, state], index) => `<div class="row g15" style="padding:8px;border-radius:8px;${index === 0 ? 'background:#30343c' : ''}">${state ? dot(state) : '<span style="width:7px"></span>'}<span class="trunc sm">${title}</span></div>`).join('')}</div><div class="col grow" style="padding:18px 28px;gap:12px;font-size:14px"><span style="font-weight:600">Add LAN discovery to the server</span><div style="align-self:flex-end;background:#30343c;border-radius:14px;padding:8px 14px">Advertise the server over mDNS.</div><div>I'll add a <code>_agentz._tcp</code> service in <code>network.rs</code>.</div><div class="sm mu">▸ Edited network.rs</div><div class="grow"></div><div style="border:1px solid var(--b);border-radius:14px;padding:10px 14px;color:var(--ph)">Message…</div></div></div>`),
    },
    {
      key: 'C', name: 'The app, and the page on phones', from: 'A and B',
      desc: 'A on a computer’s browser, B on a phone, picked by the screen’s width.',
      good: 'Each device gets what suits it.', cost: 'Both jobs.',
      mock: () => `<div class="row" style="gap:16px;align-items:flex-end">${naBrowser(NA_SITE, naAppInside({ machines: ['all'], w: 760, h: 420 }), { w: 760, h: 490 })}<div class="m" style="width:220px;height:440px;border:6px solid #111;border-radius:28px;overflow:hidden;background:#24272d;display:flex;flex-direction:column"><div style="padding:14px 14px 6px;font-weight:600;font-size:14px">Threads</div>${NA_THREADS.slice(0, 4).map(([title, state]) => `<div class="row g15" style="padding:10px 14px;border-top:1px solid #30343c">${state ? dot(state) : '<span style="width:7px"></span>'}<span class="trunc sm">${title}</span></div>`).join('')}</div></div>`,
    },
  ],
});

// 8. Where the web app comes from.
TOPICS.push({
  id: 'web-home', section: 'Browser', title: 'Where the web app is loaded from',
  size: 'wide', rec: 'A',
  ask: 'You want agentZ at agent.1lc.uz, with no app installed. Does the site serve it, the servers, or both?',
  now: 'December 10’s plan had each server serve the web app at its own address (devbox1.tail4c2e.ts.net, http://192.168.1.40:7400), so there was no website. agent.1lc.uz already answers through Cloudflare, which runs 1lc.uz’s DNS.',
  options: [
    {
      key: 'A', name: 'agent.1lc.uz only', from: 't3code’s hosted web (app.t3.codes)',
      desc: 'agent.1lc.uz is static files (the wasm, fonts, index.html) on Cloudflare Pages, put there by the release script with each version, as every server is updated. It holds no data: the browser keeps its machines and their device tokens, and talks to each server directly (topics 11–13). The browser caches the app, so it opens with no internet at home and still reaches machines on this network. Servers serve no app, only the WebSocket, and let in pages from https://agent.1lc.uz alone.',
      good: 'One address for every device; servers stay small.', cost: 'The site and the servers must be updated together (they are, with each release); 1lc.uz must stay yours.',
      mock: () => naBrowser(NA_SITE, naAppInside({ machines: ['all'], w: 1000, h: 550 })),
    },
    {
      key: 'B', name: 'agent.1lc.uz, and each server too', from: 'A and December 10’s plan',
      desc: 'As A, and each server also serves the same app at its own address, for a browser that can’t load agent.1lc.uz. Each address is its own site to the browser: it pairs and keeps its machines separately.',
      good: 'Works with 1lc.uz gone.', cost: 'Two copies to build in; machines paired twice; the server embeds ~15 MB.',
      mock: () => naPiece(naPage('', [naSection('Browsers', [naRow(`<span class="row g15">${ic('lock', 'xs')}https://agent.1lc.uz</span>`, 'Everywhere. Lets in pages from this address.', naSwitch(true)), naRow(`<span class="row g15">${ic('globe', 'xs')}https://devbox1.tail4c2e.ts.net</span>`, 'This server’s own copy of the app.', naSwitch(true))])]), { h: 200 }),
    },
    {
      key: 'C', name: 'Each server only', from: 'December 10’s plan',
      desc: 'No website: each server serves the app at its own address, as planned on December 10. agent.1lc.uz could at most link to them.',
      good: 'Nothing hosted.', cost: 'Not what you asked: an address per machine to remember.',
      mock: () => naBrowser('devbox1.tail4c2e.ts.net', naAppInside({ machines: ['devbox'], w: 1000, h: 550 })),
    },
  ],
});

// 9. The first page.
TOPICS.push({
  id: 'hosted-pair', section: 'Browser', title: 'Pairing a browser at agent.1lc.uz',
  size: 'wide', rec: 'B',
  ask: 'A new browser opens agent.1lc.uz. It knows no machine yet. You run <code>agentz-server pair</code> on devbox1. What does the browser ask for?',
  now: 'December 10 picked “Type the code the machine shows” on the server’s own page, where the machine was the page’s own address. On agent.1lc.uz the page doesn’t know which machine the code is for.',
  options: [
    {
      key: 'A', name: 'The machine’s address and its code', from: 'new',
      desc: 'Two fields: the machine’s address (as <code>agentz-server pair</code> prints it, devbox1.tail4c2e.ts.net or devbox1.lan.1lc.uz) and its 6-digit code. The browser connects there and the server checks the code. agent.1lc.uz never sees either.',
      good: 'Nothing on 1lc.uz but files.', cost: 'Typing a long address on a phone.',
      mock: () => naBrowser(NA_SITE, naSitePage(`<span style="font-size:18px">Add a machine</span><span class="sm mu" style="max-width:380px;text-align:center">Run <code>agentz-server pair</code> on it, or open Settings › Sharing there.</span><div class="col" style="width:300px;gap:8px"><span class="xs mu">Address</span>${naField('devbox1.tail4c2e.ts.net', { mono: true })}<span class="xs mu">Code</span>${naField('482 913', { focus: true, mono: true })}</div>${naBtn('Connect', { primary: true, sm: false })}`)),
    },
    {
      key: 'B', name: 'The code alone', from: 'new (a pairing rendezvous, as t3code’s relay hands out pairing links)',
      desc: '<code>agentz-server pair</code> prints a code like <b>7QD2-X9WM</b>. The server leaves its addresses with agent.1lc.uz under that code’s hash for 10 minutes (a Cloudflare Worker, a few lines); the browser looks them up, connects to the server itself, and the server checks the code. The code works once.',
      good: 'One short code to type, on any device.', cost: 'agent.1lc.uz runs a small Worker (free tier); it learns the machine’s addresses for 10 minutes, never its traffic.',
      mock: () => `<div class="row" style="gap:16px;align-items:flex-start;flex-wrap:nowrap;width:1016px">${naBrowser(NA_SITE, naSitePage(`<span style="font-size:18px">Add a machine</span><span class="sm mu">Enter the code <code>agentz-server pair</code> printed.</span><div style="width:220px">${naField('7QD2-X9', { focus: true, mono: true })}</div>${naBtn('Connect', { primary: true, sm: false })}`), { w: 620, h: 420 })}${frame(term([`${C('tg', '$')} agentz-server pair`, '', `  Pair a browser with ${B('devbox1')}:`, `  open ${C('tb', 'https://agent.1lc.uz')} and enter`, '', `      ${B('7QD2-X9WM')}`, '', `  ${C('mu', 'Works once, for 10 minutes.')}`], 'height:100%;padding:12px;font-size:12px'), { w: 380, h: 240 })}</div>`,
    },
    {
      key: 'C', name: 'A link or QR code only', from: 't3code’s pairing link (t3 pair)',
      desc: 'No field: <code>agentz-server pair</code> and Sharing give a link, <code>https://agent.1lc.uz/pair#devbox1.tail4c2e.ts.net/7Qd2…Xw</code>. The address and secret are after the #, which the browser never sends to agent.1lc.uz.',
      good: 'Nothing to type; nothing on 1lc.uz but files.', cost: 'From a terminal you must get the link to the phone (the QR code in the terminal does it).',
      mock: () => naBrowser(NA_SITE, naSitePage(`<span style="font-size:18px">No machines yet</span><span class="sm mu" style="max-width:380px;text-align:center">Open a pairing link from <code>agentz-server pair</code> or agentZ › Settings › Sharing, or scan its QR code.</span>`)),
    },
  ],
});

// 10. Where the code and link come from.
TOPICS.push({
  id: 'browser-open', section: 'Browser', title: 'Getting a code or link',
  size: 'wide', type: 'multi', rec: ['A', 'B'],
  ask: 'Where do you get what the browser needs (topic 9)? (Pick any.)',
  now: 'Nothing: there’s no address.',
  options: [
    {
      key: 'A', name: 'In Sharing, with a QR code', from: 't3code’s Sharing & access',
      desc: 'Sharing’s Pair a Device shows the code, and a QR code of the pairing link to agent.1lc.uz for a phone.',
      good: 'Where you switch browsers on.', cost: '',
      mock: () => naPiece(naPage('', [naSection('Browsers', [naRow('Let agent.1lc.uz connect', 'Browsers at https://agent.1lc.uz reach this machine on the routes above.', naSwitch(true)), `<div class="row" style="padding:12px 16px;gap:18px">${naQr(96)}<div class="col grow" style="gap:8px"><span class="row g2"><span class="mono-font" style="font-size:20px;letter-spacing:3px">7QD2-X9WM</span>${naIbtn('copy')}</span><span class="row g2"><span class="mono-font grow" style="font-size:12px;color:var(--ph)">https://agent.1lc.uz/pair#…</span>${naIbtn('copy')}${naIbtn('external')}</span><span class="xs mu">Enter the code at agent.1lc.uz, or scan to pair a phone. Works once, for 10 minutes.</span></div></div>`])]), { h: 260 }),
    },
    {
      key: 'B', name: '<code>agentz-server pair</code>', from: 't3code’s t3 pair',
      desc: 'On any machine, with or without the app (a server in a closet, a VPS), <code>agentz-server pair</code> prints the code, the link and its QR code in the terminal, and waits until a browser pairs (“Paired Safari on iPhone”). <code>agentz-server devices</code> lists what’s paired and <code>agentz-server devices revoke &lt;name&gt;</code> removes one.',
      good: 'Headless machines too; no app needed anywhere.', cost: '',
      mock: () => frame(term([`${C('tg', '$')} agentz-server pair`, '', `  Pair a browser with ${B('devbox1')}: open ${C('tb', 'https://agent.1lc.uz')} and enter ${B('7QD2-X9WM')}`, `  or open ${C('tb', 'https://agent.1lc.uz/pair#…')}`, '', '  ▄▄▄▄▄▄▄ ▄ ▄▄ ▄▄▄▄▄▄▄', '  █ ▄▄▄ █ ▀█▄█ █ ▄▄▄ █', '  █ ███ █ ▄▀▀▄ █ ███ █', '  █▄▄▄▄▄█ █ ▀ █ █▄▄▄▄▄█', '', `  ${C('mu', 'Works once, for 10 minutes. Waiting…')}`, `  ${C('tg', '✓')} Paired Safari on iPhone`], 'height:100%;padding:12px;font-size:12px'), { w: 560, h: 320 }),
    },
    {
      key: 'C', name: 'Open in Browser on the machine', from: 'new',
      desc: 'The machine’s row on Machines gets Open in Browser, which opens agent.1lc.uz here with a pairing link already in it.',
      good: 'One click to try it.', cost: 'You’re usually already in the app on this computer.',
      mock: () => naPiece(`<div style="padding:16px">${naMachineRow('devbox', `${naRoute('lan', '192.168.1.40', { ms: '3 ms' })} · Connected`, { buttons: `${naSwitch(true)}${naIbtn('globe', { on: true })}${naIbtn('pencil')}` })}${naTip('Open in Browser', 'top:10px;right:60px')}</div>`, { h: 110 }),
    },
  ],
});

// 11. This network, from an https page.
const naLanRows = (extra) => naPiece(naPage('', [naSection('Network access', [naRow('This network', `<span class="row g15">${ic('lock', 'xs')}https://devbox1.lan.1lc.uz → 192.168.1.40 · certificate renews Feb 9</span>`, naSwitch(true)), ...extra])], { right: naDd('devbox1', { icon: ic('server', 'sm mu') }) }), { h: 260 });
TOPICS.push({
  id: 'hosted-lan', section: 'Browser', title: 'agent.1lc.uz reaching a machine on this network',
  size: 'wide', rec: 'A',
  ask: 'At home, the phone and devbox1 share the Wi-Fi, with no Tailscale. agent.1lc.uz is an https page, and browsers let an https page open only wss:// connections, to a name with a certificate they trust: ws://192.168.1.40 is blocked. How does it reach devbox1?',
  now: 'December 10 picked plain HTTP on this network (http://192.168.1.40:7400, served by the server). That works only for a page the server serves itself, not for agent.1lc.uz.',
  options: [
    {
      key: 'A', name: 'A 1lc.uz name with a real certificate', from: 'Plex’s plex.direct (each server gets a public name for its private address, with a real certificate)',
      desc: 'Each server gets a name, devbox1.lan.1lc.uz, whose DNS record points at its address on this network, and a Let’s Encrypt certificate for it. A Worker on agent.1lc.uz holds the Cloudflare key and only writes that server’s records; the server makes its own certificate key and asks Let’s Encrypt itself, and renews it. A server joins once with the site’s key (in Sharing, or <code>agentz-server web join</code>). The browser then opens wss://devbox1.lan.1lc.uz:7400 and the traffic stays at home.',
      good: 'Real HTTPS on this network, no warnings, nothing installed on the phone.', cost: 'Builds the Worker of topic 9 B further. Your private addresses are in public DNS. A few routers refuse DNS answers that point home (“rebinding protection”); there it falls back to Tailscale.',
      mock: () => naLanRows([naRow('Site key', 'Joined agent.1lc.uz as devbox1 on Dec 12.', naBtn('Leave', { ghost: true }))]),
    },
    {
      key: 'B', name: 'As A, each server with a Cloudflare token', from: 'A, without a Worker',
      desc: 'As A, but each server is given a Cloudflare API token limited to 1lc.uz’s DNS, and writes its own records. No Worker.',
      good: 'Nothing runs on agent.1lc.uz but files.', cost: 'A token that can change 1lc.uz’s DNS on every machine.',
      mock: () => naLanRows([naRow('Cloudflare token', 'Edits DNS of 1lc.uz only.', `<span style="width:180px">${naField('••••••••••••', { mono: true })}</span>`)]),
    },
    {
      key: 'C', name: 'Plain HTTP at the server’s address', from: 'December 10’s pick (topic 9 A then)',
      desc: 'agent.1lc.uz can’t reach it, so at home you open http://192.168.1.40:7400, the server’s own copy of the app (topic 8 B): Not secure, WebGL2, paired separately.',
      good: 'Nothing on 1lc.uz.', cost: 'Not agent.1lc.uz; anyone on the Wi-Fi could read the traffic.',
      mock: () => naBrowser('192.168.1.40:7400', naAppInside({ machines: ['devbox'], w: 1000, h: 550 }), { secure: false }),
    },
    {
      key: 'D', name: 'Tailscale at home too', from: 'December 10’s topic 9 C',
      desc: 'agent.1lc.uz reaches machines only at their Tailscale HTTPS names. At home the phone uses Tailscale too, which goes straight across the Wi-Fi.',
      good: 'Nothing to build beyond Tailscale.', cost: 'Every browser device needs Tailscale; not what you asked for this network.',
      mock: () => naPiece(naPage('', [naSection('Network access', [naRow('This network', 'For agentZ apps only; agent.1lc.uz uses Tailscale.', naSwitch(true)), naRow('Tailscale', `<span class="row g15">${ic('lock', 'xs')}https://devbox1.tail4c2e.ts.net</span>`, naSwitch(true))])]), { h: 200 }),
    },
  ],
});

// 12. Away from home.
TOPICS.push({
  id: 'hosted-away', section: 'Browser', title: 'Away from home',
  size: 'wide', rec: 'A',
  ask: 'You’re out with a phone. Tailscale is optional: with it, agent.1lc.uz reaches devbox1 at its Tailscale HTTPS name (topic 6). Without it?',
  now: 'December 10 left remote to Tailscale alone, with no relay.',
  options: [
    {
      key: 'A', name: 'Tailscale only', from: 'December 10’s round',
      desc: 'Away from home, a machine is reached over Tailscale or not at all. A machine with a public address (proton, a VPS) gets a 1lc.uz name with a certificate as in topic 11 A, pointing at its public address, so it’s reached from anywhere.',
      good: 'Nothing of yours passes through anyone else; nothing more to build.', cost: 'Home machines away from home need Tailscale on the phone.',
      mock: () => naPiece(naMachines([naMachineRow('devbox', `${naRoute('ts', 'devbox1.tail4c2e.ts.net', { ms: '24 ms' })} · Connected`), naMachineRow('proton', `${naRoute('browser', 'proton.1lc.uz', { label: 'Public', ms: '41 ms' })} · Connected`)]), { h: 240 }),
    },
    {
      key: 'B', name: 'Cloudflare Tunnel', from: 'Cloudflare’s cloudflared (1lc.uz is on Cloudflare already)',
      desc: 'With a switch in Sharing, the server runs <code>cloudflared</code>, which connects out to Cloudflare and publishes it at devbox1.agent.1lc.uz. No port opened at home; works anywhere.',
      good: 'No Tailscale, no router setup.', cost: 'Cloudflare decrypts the traffic in between; <code>cloudflared</code> on every machine, signed in to your Cloudflare account.',
      mock: () => naPiece(naPage('', [naSection('Network access', [naRow('Cloudflare Tunnel', `<span class="row g15">${naDot('ok')}https://devbox1.agent.1lc.uz</span>`, naSwitch(true))])]), { h: 170 }),
    },
    {
      key: 'C', name: 'A relay on agent.1lc.uz', from: 't3code’s T3 Connect',
      desc: 'Each server keeps a connection out to agent.1lc.uz (a Worker with a Durable Object); browsers away from home connect there and the relay pairs them up. Encrypted end to end with the keys from pairing, so the relay can’t read it.',
      good: 'Works anywhere, nothing installed, unreadable in between.', cost: 'The most to build and run; every byte goes through Cloudflare and back.',
      mock: () => naPiece(naMachines([naMachineRow('devbox', `${naRoute('browser', 'agent.1lc.uz', { label: 'Relay', ms: '88 ms' })} · Connected`)]), { h: 170 }),
    },
  ],
});

// 13. Which machines a browser reaches.
TOPICS.push({
  id: 'browser-machines', section: 'Browser', title: 'Machines in the browser',
  size: 'wide', rec: 'B',
  ask: 'The app is a client of every machine at once. Which machines does agent.1lc.uz show?',
  now: 'Only the app connects to machines; each server knows only itself (the app relays between them).',
  options: [
    {
      key: 'A', name: 'One machine per tab', from: 'new',
      desc: 'agent.1lc.uz shows one machine at a time, picked at its top.',
      good: 'Simple and clear.', cost: 'Projects on several machines aren’t combined.',
      mock: () => naBrowser(NA_SITE, naAppInside({ machines: ['devbox'], w: 1000, h: 550 })),
    },
    {
      key: 'B', name: 'Every machine it’s paired with', from: 't3code’s hosted web (its connection catalog kept in the browser)',
      desc: 'As the app: the browser keeps its own list of machines and connects to each directly, on this network (topic 11) or over Tailscale, whichever answers, as the app’s routes do (topic 1). Each machine pairs once (topic 9). Machines reached only over SSH can’t be added from a browser.',
      good: 'The same combined view as the app.', cost: 'Each machine pairs the browser once.',
      mock: () => naBrowser(NA_SITE, naAppInside({ machines: ['all'], w: 1000, h: 550 })),
    },
    {
      key: 'C', name: 'The machines one server sees', from: 'new',
      desc: 'devbox1’s server relays every machine it’s connected to, so one pairing shows all of them.',
      good: 'One pairing.', cost: 'Servers don’t connect to each other today; this adds a relay through one machine, slower and a single point of failure.',
      mock: () => naBrowser(NA_SITE, naAppInside({ machines: ['all'], w: 1000, h: 550, sidebarTop: `<div class="xs mu" style="padding:2px 12px 4px">Through devbox1</div>` })),
    },
  ],
});
