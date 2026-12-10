// Network access, part 2: agentZ in a browser.

// 7. What runs in the browser.
TOPICS.push({
  id: 'browser-app', section: 'Browser', title: 'What a browser shows',
  size: 'wide', rec: 'A',
  ask: 'Opening devbox1’s address in a browser: is that the whole app, or a page of its own?',
  now: 'There’s no browser version. The server’s pages server shows artifacts (documents and designs) in the browser, on 127.0.0.1 only.',
  options: [
    {
      key: 'A', name: 'The whole app', from: 'GPUI’s web platform (gpui_web, already in crates/), as Zed builds for the web',
      desc: 'The same app compiled to WebAssembly, served by the server and drawn by GPUI in the page (WebGPU, or WebGL2 where it’s missing). Every view is there: threads, Workspaces, terminals, Settings. It talks to the server over a WebSocket with the same protocol the app uses.',
      good: 'One UI to keep; nothing missing in the browser.', cost: 'The biggest job: the app’s code must build without files, sockets or a local server, and the page downloads ~15 MB once. Phones get the desktop layout.',
      mock: () => naBrowser('devbox1.tail4c2e.ts.net', naAppInside({ machines: ['devbox'], w: 1000, h: 550 })),
    },
    {
      key: 'B', name: 'A page of its own', from: 'new, in the style of agentZ’s artifact pages',
      desc: 'An HTML page like the artifacts pages: the threads, a thread’s conversation with its tool calls folded, the composer, permissions and questions to answer, Stop. No Workspaces, terminals or Settings. Fits a phone.',
      good: 'Small and quick; works on a phone.', cost: 'A second UI to keep in step with the app, without most of it.',
      mock: () => naBrowser('devbox1.tail4c2e.ts.net', `<div class="row" style="height:100%;align-items:stretch;background:#24272d;font-family:-apple-system,BlinkMacSystemFont,sans-serif"><div class="col" style="width:260px;border-right:1px solid var(--b);padding:12px;gap:4px"><span style="font-weight:600;margin-bottom:8px">Threads</span>${NA_THREADS.map(([title, state], index) => `<div class="row g15" style="padding:8px;border-radius:8px;${index === 0 ? 'background:#30343c' : ''}">${state ? dot(state) : '<span style="width:7px"></span>'}<span class="trunc sm">${title}</span></div>`).join('')}</div><div class="col grow" style="padding:18px 28px;gap:12px;font-size:14px"><span style="font-weight:600">Add LAN discovery to the server</span><div style="align-self:flex-end;background:#30343c;border-radius:14px;padding:8px 14px">Advertise the server over mDNS.</div><div>I'll add a <code>_agentz._tcp</code> service in <code>network.rs</code>.</div><div class="sm mu">▸ Edited network.rs</div><div class="grow"></div><div style="border:1px solid var(--b);border-radius:14px;padding:10px 14px;color:var(--ph)">Message…</div></div></div>`),
    },
    {
      key: 'C', name: 'The app, and the page on phones', from: 'A and B',
      desc: 'A on a computer’s browser, B on a phone, picked by the screen’s width.',
      good: 'Each device gets what suits it.', cost: 'Both jobs.',
      mock: () => `<div class="row" style="gap:16px;align-items:flex-end">${naBrowser('devbox1.tail4c2e.ts.net', naAppInside({ machines: ['devbox'], w: 760, h: 420 }), { w: 760, h: 490 })}<div class="m" style="width:220px;height:440px;border:6px solid #111;border-radius:28px;overflow:hidden;background:#24272d;display:flex;flex-direction:column"><div style="padding:14px 14px 6px;font-weight:600;font-size:14px">Threads</div>${NA_THREADS.slice(0, 4).map(([title, state]) => `<div class="row g15" style="padding:10px 14px;border-top:1px solid #30343c">${state ? dot(state) : '<span style="width:7px"></span>'}<span class="trunc sm">${title}</span></div>`).join('')}</div></div>`,
    },
  ],
});

// 8. How you get to it.
TOPICS.push({
  id: 'browser-open', section: 'Browser', title: 'Getting to it in a browser',
  size: 'wide', type: 'multi', rec: ['A', 'B'],
  ask: 'Where do you find the address to open? (Pick any.)',
  now: 'Nothing: there’s no address.',
  options: [
    {
      key: 'A', name: 'In Sharing, with a QR code', from: 't3code’s Sharing & access',
      desc: 'Under the Browsers switch, the machine’s addresses (Tailscale’s HTTPS one first, then this network’s) with Copy and Open, and a QR code that’s also a pairing link (topic 3 D), for a phone.',
      good: 'Where you switch browsers on.', cost: '',
      mock: () => naPiece(naPage('', [naSection('Browsers', [naRow('Browsers', 'Serve agentZ to browsers.', naSwitch(true)), `<div class="row" style="padding:12px 16px;gap:18px">${naQr(96)}<div class="col grow" style="gap:8px">${[['lock', 'https://devbox1.tail4c2e.ts.net', 'Anywhere, over Tailscale'], ['wifi', 'http://192.168.1.40:7400', 'On this network']].map(([icon, url, note]) => `<div class="row g2"><span class="row g15 grow">${ic(icon, 'xs mu')}<span class="mono-font" style="font-size:12px">${url}</span><span class="xs mu">${note}</span></span>${naIbtn('copy')}${naIbtn('external')}</div>`).join('')}<span class="xs mu">The QR code pairs a phone as it opens. It works once, for 10 minutes.</span></div></div>`])]), { h: 260 }),
    },
    {
      key: 'B', name: '<code>agentz-server pair</code>', from: 't3code’s t3 pair',
      desc: 'On a machine with no app (a server in a closet, a VPS), <code>agentz-server pair</code> prints the addresses and a pairing link, with the QR code drawn in the terminal.',
      good: 'Headless machines too.', cost: '',
      mock: () => frame(term([`${C('tg', '$')} agentz-server pair`, '', `  ${B('devbox1')} is ready for a browser:`, `  ${C('tb', 'https://devbox1.tail4c2e.ts.net/pair#k=7Qd2…Xw')}`, `  ${C('mu', 'http://192.168.1.40:7400/pair#k=7Qd2…Xw   (this network)')}`, '', '  ▄▄▄▄▄▄▄ ▄ ▄▄ ▄▄▄▄▄▄▄', '  █ ▄▄▄ █ ▀█▄█ █ ▄▄▄ █', '  █ ███ █ ▄▀▀▄ █ ███ █', '  █▄▄▄▄▄█ █ ▀ █ █▄▄▄▄▄█', '', `  ${C('mu', 'Works once, for 10 minutes.')}`], 'height:100%;padding:12px;font-size:12px'), { w: 520, h: 300 }),
    },
    {
      key: 'C', name: 'Open in Browser on the machine', from: 'new',
      desc: 'The machine’s row on Machines gets Open in Browser, which opens its address here with a pairing link already in it.',
      good: 'One click to try it.', cost: 'You’re usually already in the app on this computer.',
      mock: () => naPiece(`<div style="padding:16px">${naMachineRow('devbox', `${naRoute('lan', '192.168.1.40', { ms: '3 ms' })} · Connected`, { buttons: `${naSwitch(true)}${naIbtn('globe', { on: true })}${naIbtn('pencil')}` })}${naTip('Open in Browser', 'top:10px;right:60px')}</div>`, { h: 110 }),
    },
  ],
});

// 9. A browser on this network without Tailscale.
TOPICS.push({
  id: 'browser-lan', section: 'Browser', title: 'A browser on this network, without Tailscale',
  size: 'wide', rec: 'A',
  ask: 'Over Tailscale a browser gets real HTTPS. On this network alone there’s no certificate a browser trusts. What then?',
  now: 'Nothing listens on the network.',
  options: [
    {
      key: 'A', name: 'Plain HTTP on this network', from: 't3code (direct pairing URL over HTTP on a LAN)',
      desc: 'http://192.168.1.40:7400 works; the browser marks it Not secure. GPUI draws with WebGL2 there (WebGPU needs a secure page), and copy and paste use the browser’s own menu. The pairing secret crosses the network once, so pair with a code (topic 3 B) rather than a link.',
      good: 'Works with nothing installed.', cost: 'Anyone on the Wi-Fi could read the traffic.',
      mock: () => naBrowser('192.168.1.40:7400', naAppInside({ machines: ['devbox'], w: 1000, h: 550 }), { secure: false }),
    },
    {
      key: 'B', name: 'HTTPS with the server’s own certificate', from: 'new',
      desc: 'The server makes its own certificate. The browser warns once (“Your connection is not private”); you accept it and see the same fingerprint as Sharing shows. Encrypted from then on.',
      good: 'Encrypted on any network.', cost: 'A scary warning on each new browser; phones make it harder still.',
      mock: () => naBrowser('192.168.1.40:7400', `<div class="col" style="height:100%;align-items:center;justify-content:center;gap:12px;background:#202124;color:#e8eaed;font-family:-apple-system,BlinkMacSystemFont,sans-serif"><span style="font-size:40px;color:#e06c75">⚠</span><span style="font-size:20px">Your connection is not private</span><span class="sm" style="color:#9aa0a6;max-width:460px;text-align:center">The certificate isn’t trusted. agentZ’s Sharing page shows its fingerprint: <span class="mono-font">5C:1E:…:A9</span></span><span class="row g2">${naBtn('Back to safety')}${naBtn('Proceed to 192.168.1.40')}</span></div>`, { secure: false }),
    },
    {
      key: 'C', name: 'Only over Tailscale', from: 'new',
      desc: 'Browsers get only the Tailscale address; this network serves the apps alone. A phone at home uses Tailscale too.',
      good: 'Always secure, one address everywhere.', cost: 'Every browser device needs Tailscale.',
      mock: () => naPiece(naPage('', [naSection('Browsers', [naRow('Browsers', `<span class="row g15">${ic('lock', 'xs')}https://devbox1.tail4c2e.ts.net only</span>`, naSwitch(true))], { note: 'This network serves agentZ apps, not browsers.' })]), { h: 170 }),
    },
  ],
});

// 10. The page before it's let in.
TOPICS.push({
  id: 'browser-pair', section: 'Browser', title: 'The browser’s first page',
  size: 'wide', rec: 'A',
  ask: 'A browser opens the address without a pairing link. What does it see?',
  now: 'Nothing: there’s no address.',
  options: [
    {
      key: 'A', name: 'A code to allow', from: 't3code’s device approval',
      desc: 'agentZ’s mark, “Connect to devbox1”, a 6-digit code, and “Allow it in agentZ on a device already connected to devbox1”. Every connected app gets the notice of topic 3 B; once allowed, the page loads the app and remembers the device for 30 days of not being used.',
      good: 'Nothing to type on the phone.', cost: 'Needs another connected device, or the shell.',
      mock: () => naBrowser('devbox1.tail4c2e.ts.net', `<div class="col" style="height:100%;align-items:center;justify-content:center;gap:14px;background:var(--ed)"><span style="width:44px;height:44px;border-radius:10px;background:#3f4552;display:grid;place-items:center;font-size:22px;font-weight:700">Z</span><span style="font-size:18px">Connect to devbox1</span><span class="mono-font" style="font-size:30px;letter-spacing:6px">482 913</span><span class="sm mu" style="max-width:360px;text-align:center">Allow it in agentZ on a device already connected to devbox1, or run <code>agentz-server pair allow 482913</code> there.</span><span class="row g15 sm mu"><span class="spin"></span>Waiting…</span></div>`),
    },
    {
      key: 'B', name: 'Type the code the machine shows', from: 'new',
      desc: 'A field for a code. Sharing’s Pair a Device (or <code>agentz-server pair</code>) shows one; you type it here.',
      good: 'Works with only the machine itself.', cost: 'Typing on a phone; you must go find the code.',
      mock: () => naBrowser('devbox1.tail4c2e.ts.net', `<div class="col" style="height:100%;align-items:center;justify-content:center;gap:14px;background:var(--ed)"><span style="width:44px;height:44px;border-radius:10px;background:#3f4552;display:grid;place-items:center;font-size:22px;font-weight:700">Z</span><span style="font-size:18px">Connect to devbox1</span><span class="sm mu">Enter the code from agentZ › Settings › Sharing on devbox1.</span><div style="width:220px">${naField('482 9', { focus: true })}</div>${naBtn('Connect', { primary: true, sm: false })}</div>`),
    },
    {
      key: 'C', name: 'Links only', from: 't3code’s hosted pairing URL',
      desc: 'No page to pair from: “Open a pairing link from agentZ › Settings › Sharing”. Only a link or QR code lets a browser in.',
      good: 'Nothing to guess or brute-force.', cost: 'Stuck without the link at hand.',
      mock: () => naBrowser('devbox1.tail4c2e.ts.net', `<div class="col" style="height:100%;align-items:center;justify-content:center;gap:12px;background:var(--ed)"><span style="width:44px;height:44px;border-radius:10px;background:#3f4552;display:grid;place-items:center;font-size:22px;font-weight:700">Z</span><span style="font-size:18px">This browser isn’t paired</span><span class="sm mu">Open a pairing link from agentZ › Settings › Sharing, or scan its QR code.</span></div>`),
    },
  ],
});

// 11. Which machines a browser reaches.
TOPICS.push({
  id: 'browser-machines', section: 'Browser', title: 'Machines in the browser',
  size: 'wide', rec: 'B',
  ask: 'The app is a client of every machine at once. In a browser opened from devbox1, which machines show?',
  now: 'Only the app connects to machines; each server knows only itself (the app relays between them).',
  options: [
    {
      key: 'A', name: 'Only the one it came from', from: 'new',
      desc: 'The browser shows devbox1 alone. To see proton, open proton’s address in another tab.',
      good: 'Simple and clear.', cost: 'Projects on several machines aren’t combined; a tab per machine.',
      mock: () => naBrowser('devbox1.tail4c2e.ts.net', naAppInside({ machines: ['devbox'], w: 1000, h: 550 })),
    },
    {
      key: 'B', name: 'Every machine it’s paired with', from: 't3code’s hosted web (its connection catalog kept in the browser)',
      desc: 'As the app: the browser keeps its own list of machines and connects to each directly over Tailscale or this network. It starts with the one it came from; Settings › Machines › Add Machine adds others found on the tailnet (each pairs once). Machines reached only over SSH can’t be added from a browser.',
      good: 'The same combined view as the app.', cost: 'Each machine pairs the browser once.',
      mock: () => naBrowser('devbox1.tail4c2e.ts.net', naAppInside({ machines: ['all'], w: 1000, h: 550 })),
    },
    {
      key: 'C', name: 'The machines the server’s app sees', from: 'new',
      desc: 'devbox1’s server relays every machine it’s connected to, so one pairing shows all of them.',
      good: 'One pairing.', cost: 'Servers don’t connect to each other today; this adds a relay through one machine, slower and a single point of failure.',
      mock: () => naBrowser('devbox1.tail4c2e.ts.net', naAppInside({ machines: ['all'], w: 1000, h: 550, sidebarTop: `<div class="xs mu" style="padding:2px 12px 4px">Through devbox1</div>` })),
    },
  ],
});
