// Settings, Machines and dialogs on a phone, then touch gestures and polish.

const mvSettingsHome = () => `${mvHeader({ left: mvBack(), title: 'Settings', center: true })}<div class="col grow" style="min-height:0;overflow:hidden;background:var(--ed)">
  <div class="row" style="margin:16px 16px 0;padding:12px 14px;gap:12px;border-radius:12px;background:var(--panel);border:1px solid var(--bv)">${mvAvatar(44)}<span class="col grow"><span class="b6" style="font-size:16px">ahrorbek</span><span class="sm mu">Signed in · synced just now</span></span>${ic('chev-right', 'sm ph')}</div>
  ${mvGroup([mvSetRow('settings', 'General', { color: '#6b717d' }), mvSetRow('eye', 'Appearance', { value: 'One Dark', color: '#8a63b5' }), mvSetRow('bell', 'Notifications', { color: '#c0504d' }), mvSetRow('lock', 'Permissions', { color: '#4a8a5a' })])}
  ${mvGroup([mvSetRow('users', 'Agents', { value: '5', color: '#c07a3a' }), mvSetRow('zap', 'Skills', { color: '#b59a3a' }), mvSetRow('broadcast', 'MCP Servers', { color: '#3a8a9a' })], { title: 'Agents' })}
  ${mvGroup([mvSetRow('server', 'Machines', { value: '4', color: '#4a6b9a' }), mvSetRow('wifi', 'Network access', { color: '#3a7ab5' })], { title: 'Machines' })}</div>`;
const mvMachinesPage = () => `${mvHeader({ left: mvBack('Settings'), title: 'Machines', center: true, right: mvIbtn('plus') })}${mvMachinesBody()}`;
const mvMachinesBody = () => `<div class="col grow" style="background:var(--ed)">${mvGroup(MV_MACHINES.map((m) => `<div class="row" style="height:60px;padding:0 14px;gap:12px">${ic(m.icon, 'lg mu')}<span class="col grow"><span style="font-size:15px">${m.name}</span><span class="xs mu">${m.id === 'mac' ? 'This device’s server · v0.42' : m.state === 'ok' ? `${m.id === 'proton' ? 'Tailscale' : 'This network'} · v0.42` : 'Offline since 2h'}</span></span><span class="dot ${m.state === 'ok' ? 'done' : 'idle'}"></span>${ic('chev-right', 'sm ph')}</div>`))}<div class="sm mu" style="padding:10px 30px">Pair a machine with the code from <span class="mono-font">agentz-server pair</span>.</div></div>`;

TOPICS.push({
  id: 'settings', section: 'Settings and dialogs', title: 'Settings on a phone',
  size: 'wide', rec: 'A',
  ask: 'How does Settings’ two-column layout (nav on the left, page on the right) fit a phone?',
  now: 'A Settings tab: a 220px nav of four groups beside the page; rows put the control at the right of a long description.',
  options: [
    { key: 'A', name: 'List that pushes pages', from: 'iOS Settings / t3code mobile',
      desc: 'Settings opens as a grouped list (account at the top); each section pushes its page with a back button; rows stack the control under long text.',
      good: 'The pattern everyone knows from their phone’s Settings.',
      cost: 'Moving between two sections goes back through the list.',
      mock: () => mvTwo([mvPhone(mvSettingsHome()), 'Settings: grouped list'], [mvPhone(mvMachinesPage()), 'Machines pushed']) },
    { key: 'B', name: 'Section picker on top', from: 't3code web',
      desc: 'Keep one page; the nav becomes a dropdown (“Machines ▾”) under the header that switches the page in place.',
      good: 'One screen; fast to hop between sections.',
      cost: 'Hides the list of sections; a dropdown of 15 items is long.',
      mock: () => mvOne(mvPhone(`${mvHeader({ left: mvBack(), title: 'Settings', center: true })}<div style="padding:10px 16px;background:var(--panel);border-bottom:1px solid var(--b)"><span class="row" style="height:42px;border-radius:10px;border:1px solid var(--b);background:var(--ed);padding:0 12px;gap:10px;font-size:15px">${ic('server', 'sm mu')}Machines<span class="grow"></span>${ic('chev-down', 'sm mu')}</span></div>${mvMachinesBody()}`)) },
    { key: 'C', name: 'Scrolling tabs', from: 'Material tabs',
      desc: 'The sections become a horizontally scrolling tab strip under the header; swipe the page sideways to the next section.',
      good: 'Neighbouring sections are a swipe away.',
      cost: 'Swiping sideways clashes with toggles and sliders; most tabs are off-screen.',
      mock: () => mvOne(mvPhone(`${mvHeader({ left: mvBack(), title: 'Settings', center: true })}<div class="row" style="height:44px;background:var(--panel);border-bottom:1px solid var(--b);gap:20px;padding:0 16px;font-size:15px;overflow:hidden;white-space:nowrap">${['General', 'Agents', 'Machines', 'Network', 'Skills'].map((t) => `<span style="height:100%;display:flex;align-items:center;${t === 'Machines' ? 'color:var(--ac);border-bottom:2px solid var(--ac)' : 'color:var(--mu)'}">${t}</span>`).join('')}</div><div class="col grow" style="background:var(--ed)">${mvGroup(MV_MACHINES.map((m) => mvSetRow(m.icon, m.name, { value: m.state === 'ok' ? 'Online' : 'Offline', color: '#4a6b9a' })))}</div>`)) },
  ],
});

const mvPairBody = () => `<div class="col" style="padding:4px 16px;gap:12px"><span class="sm mu" style="line-height:20px">Run <span class="mono-font">agentz-server pair</span> on the machine, then scan its QR code or type its code.</span>
  <div class="row" style="height:180px;border-radius:14px;background:#000;justify-content:center;position:relative;color:#fff">${ic('qr', 'xl')}<span style="position:absolute;inset:30px 90px;border:3px solid #fff;border-radius:16px;opacity:.7"></span><span class="xs" style="position:absolute;bottom:10px;color:#ccc">Point at the QR code</span></div>
  <span class="xs mu" style="text-align:center">or type the code</span>
  <div class="row" style="gap:6px;justify-content:center">${'K7M-2QX'.split('').map((c) => c === '-' ? '<span class="mu" style="font-size:20px">–</span>' : `<span style="width:40px;height:50px;border-radius:10px;border:1px solid var(--b);background:var(--ed);display:grid;place-items:center;font-size:22px;font-weight:600" class="mono-font">${c}</span>`).join('')}</div>
  ${mvBtn('Pair', { kind: 'primary' })}</div>`;

TOPICS.push({
  id: 'dialogs', section: 'Settings and dialogs', title: 'Dialogs: Add Machine, New Thread, Sign In',
  size: 'wide', rec: 'A',
  ask: 'How do the desktop’s centred dialogs open on a phone?',
  now: 'Centred modal dialogs 420–560px wide with buttons at the bottom right; on a phone they overflow the sides.',
  options: [
    { key: 'A', name: 'Bottom sheets, full height when long', from: 't3code mobile',
      desc: 'Short dialogs (Sign In, confirm Archive) are bottom sheets; long ones (Add Machine with its QR scanner, New Thread) open as full-height sheets with Cancel and the action in the header.',
      good: 'Reachable with a thumb; swipe down to dismiss; the camera can scan the QR code.',
      cost: 'Two sheet heights to design.',
      mock: () => mvTwo([mvListScreen({ overlay: mvSheet(mvPairBody(), { top: 70, title: 'Add Machine', right: mvIbtn('x', { size: 36 }) }) }), 'Add Machine: tall sheet, scan or type'], [mvListScreen({ overlay: mvSheet(`<div class="col" style="padding:0 16px;gap:10px">${mvSheetRow(mvGlyph('claude', 24), 'Claude Agent', { sub: 'Personal', on: true, h: 50 }).replace('padding:0 16px', 'padding:0 8px;border-radius:10px')}${mvSheetRow(mvGlyph('devin', 24), 'Devin', { sub: 'Work', h: 50 })}<div class="row" style="gap:8px">${['agentZ', 'This Mac', 'Pasture'].map((v) => `<span class="row grow" style="height:40px;justify-content:center;border-radius:10px;background:var(--hov);border:1px solid var(--bv);font-size:14px;gap:6px">${v}${ic('chev-down', 'xs mu')}</span>`).join('')}</div>${mvBtn('New Thread', { kind: 'primary' })}</div>`, { top: 440, title: 'New Thread' }) }), 'New Thread: short sheet']) },
    { key: 'B', name: 'Full-screen pages', from: 'iOS modal pages',
      desc: 'Every dialog opens as a full screen sliding up, with Cancel on the left and the action on the right of its header.',
      good: 'All the room a form needs; consistent.',
      cost: 'Heavy for a two-button confirm.',
      mock: () => mvOne(mvPhone(`${mvHeader({ left: '<span style="color:var(--ac);font-size:16px;padding-left:8px">Cancel</span>', title: 'Add Machine', center: true, right: '<span style="color:var(--ph);font-size:16px;padding-right:8px">Pair</span>' })}<div class="col grow" style="padding-top:12px">${mvPairBody()}</div>`)) },
    { key: 'C', name: 'Centred, fit to width', from: 'Zed',
      desc: 'Keep centred dialogs, shrunk to the screen less 16px, with full-width stacked buttons.',
      good: 'Same component as desktop.',
      cost: 'The keyboard pushes it up and covers it; no swipe to dismiss.',
      mock: () => mvOne(mvListScreen({ overlay: `<div style="position:absolute;inset:0;background:rgba(0,0,0,.5);z-index:20"></div><div class="col" style="position:absolute;left:16px;right:16px;top:230px;z-index:21;background:var(--panel);border:1px solid var(--b);border-radius:16px;padding:18px;gap:12px;box-shadow:0 20px 50px rgba(0,0,0,.6)"><span class="b6" style="font-size:18px">Sign in to agentZ</span><span class="sm mu" style="line-height:20px">Sync your machines and settings across devices.</span>${mvBtn('Sign In', { kind: 'primary' })}${mvBtn('Create Account')}${mvBtn('Not now', { kind: 'ghost' })}</div>` })) },
  ],
});

TOPICS.push({
  id: 'gestures', section: 'Touch', title: 'Gestures',
  size: 'wide', type: 'multi', rec: ['A', 'B', 'C'],
  ask: 'Which touch gestures should the phone layout have? Pick any.',
  now: 'None: the web app takes clicks and scroll only; hover reveals row buttons, which a phone can’t do.',
  options: [
    { key: 'A', name: 'Swipe back', from: 'iOS navigation',
      desc: 'Swipe from the left edge to go back from a thread or a Settings page to the list (Safari’s own edge swipe is off in a home-screen app).',
      good: 'The expected way back on iOS.', cost: 'Needs care where Safari also swipes back in a tab.',
      mock: () => mvOne(mvPhone(`<div class="row" style="flex:1;min-height:0;position:relative;overflow:hidden"><div class="col" style="position:absolute;inset:0;transform:translateX(-90px);opacity:.6">${mvHeader({ title: 'Threads' })}${mvThreadList()}</div><div class="col" style="position:absolute;top:0;bottom:0;left:150px;width:390px;background:var(--ed);box-shadow:-10px 0 30px rgba(0,0,0,.6)">${mvChatHead()}${mvConversation()}</div><span style="position:absolute;left:118px;top:340px;width:52px;height:52px;border-radius:26px;background:rgba(255,255,255,.22);border:2px solid rgba(255,255,255,.5);z-index:5"></span></div>`)) },
    { key: 'B', name: 'Swipe a thread to archive', from: 'iOS Mail',
      desc: 'Swipe a row left for Snooze and Archive; a full swipe archives (with Undo).',
      good: 'Triage the list with one hand.', cost: 'Hidden until you know it.',
      mock: () => mvOne(mvListScreen({ list: mvThreadRow(MV_THREADS[0]) + mvThreadRow(MV_THREADS[3], { swipe: 150 }) + mvThreadList(MV_THREADS.slice(4)) + mvThreadRow(MV_THREADS[1]) })) },
    { key: 'C', name: 'Long-press for the thread menu', from: 'iOS context menu',
      desc: 'Long-press a row (or a message) to get the desktop’s right-click menu: Rename, Pin, Mark Unread, Fork, Archive.',
      good: 'Reaches every desktop action without hover.', cost: 'Blocks the browser’s own text-selection long-press on rows.',
      mock: () => mvOne(mvListScreen({ overlay: `<div style="position:absolute;inset:0;background:rgba(0,0,0,.5);backdrop-filter:blur(2px);z-index:20"></div><div style="position:absolute;left:12px;right:12px;top:250px;z-index:21;border-radius:14px;overflow:hidden">${mvThreadRow(MV_THREADS[3])}</div><div class="menu" style="left:12px;top:330px;width:250px;font-size:16px;z-index:22">${[['pencil', 'Rename'], ['pin', 'Pin'], ['bell', 'Mark Unread'], ['branch', 'Fork'], ['clock', 'Snooze…']].map(([i, l]) => `<div class="it" style="height:44px">${ic(i, '')}${l}</div>`).join('')}<div class="hr"></div><div class="it danger" style="height:44px">${ic('archive', '')}Archive</div></div>` })) },
    { key: 'D', name: 'Pull to refresh', from: 'iOS / Android lists',
      desc: 'Pull the thread list down to reconnect to every machine and reload the list.',
      good: 'A familiar “retry” after the phone slept or changed networks.', cost: 'The list is live over the WebSocket; it mostly does nothing.',
      mock: () => mvOne(mvListScreen({ list: `<div class="row" style="height:70px;justify-content:center;gap:8px;color:var(--mu);font-size:13px;background:var(--ed)">${ic('refresh', 'sm')}Reconnecting to 4 machines…</div>${mvThreadList(MV_THREADS.slice(0, 6))}` })) },
    { key: 'E', name: 'Swipe between Workspaces panes', from: 'herdr',
      desc: 'In Workspaces on a phone, one pane fills the screen; swipe sideways to the next pane (terminal, agent, server log).',
      good: 'Terminals usable on a phone, one at a time.', cost: 'Terminals need the keyboard’s missing keys (Esc, Ctrl, arrows) as an accessory row.',
      mock: () => mvOne(mvPhone(`${mvHeader({ left: mvIbtn('menu'), title: 'storefront › agents', sub: 'pane 2 of 3', right: mvIbtn('plus') })}<div class="row" style="height:26px;justify-content:center;gap:6px;background:var(--ed)">${[0, 1, 2].map((i) => `<i style="width:${i === 1 ? 16 : 6}px;height:6px;border-radius:3px;background:${i === 1 ? 'var(--ac)' : 'var(--sel)'};display:block"></i>`).join('')}</div>${term(SCREENS.shellIdle.concat(SCREENS.dev), 'font-size:12px;line-height:18px;white-space:pre-wrap')}<div class="row" style="height:44px;gap:6px;padding:0 8px;background:var(--panel);border-top:1px solid var(--b)">${['esc', 'tab', 'ctrl', '↑', '↓', '←', '→', '|', '~'].map((k) => `<span class="row grow" style="height:32px;justify-content:center;border-radius:7px;background:var(--hov);font-size:13px">${k}</span>`).join('')}</div>`)) },
  ],
});

TOPICS.push({
  id: 'home-screen', section: 'Touch', title: 'Home-screen app and safe areas',
  size: 'wide', rec: 'A',
  ask: 'Is agent.1lc.uz installable as a home-screen app, and how does it keep clear of the notch, home indicator and keyboard?',
  now: 'A plain page: no manifest or touch icon, no viewport-fit, so “Add to Home Screen” gives a bookmark that opens in Safari with its bars.',
  options: [
    { key: 'A', name: 'Manifest, standalone, safe areas', from: 't3code web',
      desc: 'A web manifest (standalone, One Dark theme colour, agentZ icons), viewport-fit=cover with interactive-widget=resizes-content, and the header and composer padded by the safe-area insets.',
      good: 'Opens like an app: no Safari bars, the header under the status bar, the composer above the home indicator and keyboard.',
      cost: 'Icons and a manifest to ship; iOS gives no install prompt, so people have to know Share › Add to Home Screen.',
      mock: () => mvTwo([mvPhone(`<div style="flex:1;background:linear-gradient(160deg,#2c3a55,#1a1f2b);padding:30px 26px"><div style="display:grid;grid-template-columns:repeat(4,64px);gap:26px 22px">${[['#d65a5a', 'Mail'], ['#4a8af0', 'Safari'], ['#3a3f4b', 'agentZ'], ['#5ab55a', 'Messages'], ['#f0a03a', 'Notes'], ['#8a63b5', 'Podcasts']].map(([c, n]) => `<span class="col" style="align-items:center;gap:6px;font-size:11.5px;color:#fff"><span style="width:64px;height:64px;border-radius:15px;background:${c};display:grid;place-items:center;font-weight:700;font-size:20px;${n === 'agentZ' ? 'color:#e06c75;box-shadow:0 0 0 2px var(--ac)' : ''}">${n === 'agentZ' ? 'AZ' : ''}</span>${n}</span>`).join('')}</div></div>`, { top: '#2c3a55', bottom: '#1a1f2b' }), 'On the home screen'], [mvThreadScreen({ overlay: mvNote('↑ header below safe-area-inset-top', 'right:14px;top:150px') + mvNote('safe-area-inset-bottom ↓', 'left:14px;bottom:10px') }), 'Standalone: no Safari bars']) },
    { key: 'B', name: 'In Safari, insets only', from: 'new',
      desc: 'Stay a browser page (no manifest), but use the safe-area insets and size the page to the visible viewport so Safari’s bars and the keyboard never cover the composer.',
      good: 'Nothing to install; works in any browser.',
      cost: 'Safari’s URL bar takes ~52px; tabs get lost among other tabs.',
      mock: () => mvOne(mvThreadScreen({ browser: true }), 'In a Safari tab') },
    { key: 'C', name: 'Manifest and an install hint', from: 'PWA install banners',
      desc: 'As A, plus a one-time dismissible hint on phones opened in Safari: “Add agentZ to your Home Screen: Share › Add to Home Screen”.',
      good: 'People learn it can be an app.',
      cost: 'One more banner to dismiss.',
      mock: () => mvOne(mvListScreen({ below: `<div class="row" style="margin:0;padding:12px 14px;gap:12px;background:var(--panel);border-top:1px solid var(--bf)"><span style="width:40px;height:40px;border-radius:10px;background:#3a3f4b;color:#e06c75;display:grid;place-items:center;font-weight:700;flex:none">AZ</span><span class="col grow"><span style="font-size:14px">Add agentZ to your Home Screen</span><span class="xs mu row g1">Tap ${ic('share-ios', 'xs')} then “Add to Home Screen”</span></span>${mvIbtn('x', { size: 32, color: 'var(--mu)' })}</div>`, browser: true }), 'Hint in Safari, once') },
  ],
});

const mvDesktopRow = (t, hover) => `<div class="row" style="height:30px;padding:0 12px;gap:8px;font-size:13px;${hover ? 'background:var(--hov)' : ''}">${dot(t.state === 'idle' ? '' : t.state)}<span class="trunc grow">${t.title}</span>${hover ? `${ic('pin', 'xs mu')}${ic('archive', 'xs mu')}` : `<span class="xs ph">${t.ago}</span>`}</div>`;

TOPICS.push({
  id: 'desktop-chrome', section: 'Touch', title: 'Desktop-only chrome on touch screens',
  size: 'wide', type: 'multi', rec: ['A', 'B', 'C', 'D'],
  ask: 'What of the desktop’s chrome should go away or change on touch screens? Pick any.',
  now: 'The web app shows everything the desktop does: hover-only row buttons, keyboard hints (⌘K, ⌘,), tooltips, resize handles and the window-frame buttons agentZ draws itself on Linux.',
  options: [
    { key: 'A', name: 'Hover buttons become visible or long-press', from: 't3code web',
      desc: 'Buttons that appear on hover (Pin, Archive on rows; Copy, Edit on messages) move into the long-press menu or show at rest where they matter.',
      good: 'Nothing a phone can’t reach.', cost: 'Decide per row which buttons stay visible.',
      mock: () => frame(`<div class="row" style="gap:24px;padding:24px;height:100%;align-items:flex-start"><div class="col" style="gap:8px"><span class="xs mu">Desktop: on hover</span><div style="width:300px;background:var(--panel);border:1px solid var(--b);border-radius:8px;padding:4px 0">${MV_THREADS.slice(0, 4).map((t, i) => mvDesktopRow(t, i === 1)).join('')}</div></div><div class="col" style="gap:8px"><span class="xs mu">Phone: in the long-press menu</span><div style="width:360px;border:1px solid var(--b);border-radius:12px;overflow:hidden">${mvThreadList(MV_THREADS.slice(0, 3))}</div></div></div>`, { w: 760, h: 300 }) },
    { key: 'B', name: 'No keyboard hints', from: 'new',
      desc: 'Hide shortcut hints (⌘K, ⌘N, ⌘,) in menus, empty states and tooltips when the device has no hardware keyboard.',
      good: 'Less noise; no hints that can’t be used.', cost: 'An iPad with a keyboard loses them until one is typed.',
      mock: () => frame(`<div class="row" style="gap:24px;padding:24px;height:100%">${['Desktop', 'Phone'].map((v) => `<div class="col" style="gap:8px;width:300px"><span class="xs mu">${v}</span><div class="menu" style="position:static;width:100%;font-size:${v === 'Phone' ? 16 : 13}px">${[['plus', 'New Thread', '⌘N'], ['search', 'Search Threads', '⌘K'], ['settings', 'Settings', '⌘,']].map(([i, l, k]) => `<div class="it" style="height:${v === 'Phone' ? 44 : 26}px">${ic(i, '')}${l}${v === 'Desktop' ? `<span class="kb">${k}</span>` : ''}</div>`).join('')}</div></div>`).join('')}</div>`, { w: 700, h: 220 }) },
    { key: 'C', name: 'No window controls or resize handles', from: 'new',
      desc: 'Drop the title bar’s drawn window buttons and sidebar/pane resize handles on phones and tablets.',
      good: 'Reclaims the title bar; no handles too thin to grab.', cost: 'Pane sizes on a tablet are fixed.',
      mock: () => frame(`<div class="col" style="gap:14px;padding:24px;height:100%"><span class="xs mu">Desktop title bar</span><div class="row" style="height:36px;background:var(--title);border:1px solid var(--b);border-radius:8px;padding:0 10px;gap:10px">${lights()}${ic('sidebar', 'sm mu')}<span class="sm">All projects</span><span class="grow"></span><span class="viewtabs" style="margin:0;font-size:12px"><span class="on">Agents</span><span>Workspaces</span></span><span class="row g1 mu">${ic('minimize', 'sm')}${ic('maximize', 'sm')}${ic('x', 'sm')}</span></div><span class="xs mu">Phone header</span><div style="width:390px;border:1px solid var(--b);border-radius:8px;overflow:hidden">${mvHeader({ left: mvIbtn('menu'), title: 'agentZ', right: mvIbtn('plus') + mvAvatar() })}</div></div>`, { w: 720, h: 230 }) },
    { key: 'D', name: 'Bigger targets everywhere', from: 'Apple HIG',
      desc: 'Under a coarse pointer every tap target is at least 44×44 and text at least 15px (16px in fields, so iOS doesn’t zoom in on focus).',
      good: 'No mis-taps; no page zoom when typing.', cost: 'Fewer rows per screen.',
      mock: () => frame(`<div class="row" style="gap:30px;padding:24px;height:100%;align-items:flex-start"><div class="col" style="gap:8px"><span class="xs mu">Desktop: 24px buttons, 13px rows</span><div class="row g1" style="background:var(--panel);border:1px solid var(--b);border-radius:8px;padding:6px">${['plus', 'search', 'more', 'x'].map((i) => ibtn(i)).join('')}</div></div><div class="col" style="gap:8px"><span class="xs mu">Touch: 44px targets, 16px in fields</span><div class="row g1" style="background:var(--panel);border:1px solid var(--b);border-radius:12px;padding:6px">${['plus', 'search', 'more-h', 'x'].map((i) => mvIbtn(i, { size: 44 })).join('')}</div><span class="row" style="width:320px;height:44px;border-radius:12px;border:1px solid var(--b);background:var(--ed);padding:0 12px;font-size:16px;color:var(--ph)">Message Claude Agent…</span></div></div>`, { w: 700, h: 220 }) },
    { key: 'E', name: 'No tooltips; labels instead', from: 'new',
      desc: 'Tooltips can’t show without hover, so icon-only buttons on phones get a text label or move into a labelled menu.',
      good: 'Every control explains itself.', cost: 'Labels take width in headers.',
      mock: () => frame(`<div class="row" style="gap:24px;padding:24px;height:100%;align-items:flex-start"><div class="col" style="gap:8px;position:relative"><span class="xs mu">Desktop: icon + tooltip</span><div class="row g1" style="background:var(--panel);border:1px solid var(--b);border-radius:8px;padding:6px">${ibtn('branch')}${ibtn('diff', 'hov')}${ibtn('terminal')}</div><div class="pop" style="position:static;padding:4px 8px;font-size:12px;width:max-content">Review Changes</div></div><div class="col" style="gap:8px"><span class="xs mu">Phone: labelled menu</span><div class="menu" style="position:static;font-size:16px;width:260px">${[['branch', 'Switch Branch'], ['diff', 'Review Changes'], ['terminal', 'Open Terminal']].map(([i, l]) => `<div class="it" style="height:44px">${ic(i, '')}${l}</div>`).join('')}</div></div></div>`, { w: 640, h: 260 }) },
  ],
});
