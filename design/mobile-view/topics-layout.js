// Layout: the strategy, breakpoints, navigation, the thread list and the tablet.

// The screens most topics start from: the list of threads, and a thread.
const mvListScreen = ({ header, search = true, list = mvThreadList(), below = '', overlay = '', browser = false } = {}) => mvPhone(
  `${header ?? mvHeader({ left: mvIbtn('menu'), title: 'Threads', sub: 'agentZ · 4 machines', right: mvIbtn('plus') + mvAvatar() })}${search ? mvSearch() : ''}<div class="col grow" style="min-height:0;overflow:hidden;background:var(--panel)">${list}</div>${below}`,
  { bottom: 'var(--panel)', overlay, browser });
const mvThreadScreen = ({ header = mvChatHead(), talk = mvTalk(), composer = mvComposer(), browser = false, overlay = '', kb = false } = {}) => mvPhone(
  `${header}${mvConversation(talk)}${composer}${kb ? mvKeyboard() : ''}`, { browser, overlay, homeBar: !kb, bottom: 'var(--ed)' });

// A ruler of widths from 320 to 1440 with the ranges a breakpoint set makes.
function mvRuler(ranges, { w = 1120 } = {}) {
  const min = 320, max = 1440, span = w - 80;
  const x = (px) => 40 + ((Math.min(px, max) - min) / (max - min)) * span;
  const ticks = [320, 390, 430, 640, 744, 768, 1024, 1180, 1440].map((px) => `<span style="position:absolute;left:${x(px)}px;top:0;transform:translateX(-50%);font-size:11px;color:var(--ph)">${px}</span><i style="position:absolute;left:${x(px)}px;top:16px;width:1px;height:8px;background:var(--b);display:block"></i>`).join('');
  const bars = ranges.map(([from, to, label, color, layout]) => `<div class="col" style="position:absolute;left:${x(from) + 2}px;width:${x(to) - x(from) - 4}px;top:30px;gap:10px">
    <div style="height:34px;border-radius:8px;background:${color};display:grid;place-items:center;font-size:13px;font-weight:600;color:#1b1f26">${label}</div>
    <div class="sm mu" style="text-align:center;line-height:1.35">${layout}</div></div>`).join('');
  return `<div style="position:relative;height:150px;width:${w}px">${ticks}${bars}</div>`;
}
// A wireframe thumbnail of a layout: sidebar width (0 for none), drawer, tab bar.
const mvThumb = (w, h, { side = 0, drawer = false, tabs = false, label = '' } = {}) => `<div class="col" style="gap:6px;align-items:center"><div style="width:${w}px;height:${h}px;border:1.5px solid var(--b);border-radius:8px;position:relative;overflow:hidden;background:var(--ed)">
  <div style="height:12px;background:var(--title);border-bottom:1px solid var(--b)"></div>
  ${side ? `<div style="position:absolute;left:0;top:12px;bottom:0;width:${side}px;background:var(--panel);border-right:1px solid var(--b)"></div>` : ''}
  <div class="col" style="position:absolute;left:${side + 8}px;right:8px;top:22px;gap:5px">${[80, 60, 90, 50].map((p) => `<i style="height:5px;width:${p}%;background:var(--sel);border-radius:3px;display:block"></i>`).join('')}</div>
  <div style="position:absolute;left:${side + 6}px;right:6px;bottom:${tabs ? 18 : 6}px;height:12px;border:1px solid var(--b);border-radius:6px"></div>
  ${tabs ? '<div style="position:absolute;left:0;right:0;bottom:0;height:12px;background:var(--panel);border-top:1px solid var(--b)"></div>' : ''}
  ${drawer ? '<div style="position:absolute;left:0;top:0;bottom:0;width:70%;background:var(--panel);border-right:1px solid var(--bf);box-shadow:4px 0 12px rgba(0,0,0,.4)"></div>' : ''}
</div><span class="xs mu">${label}</span></div>`;

TOPICS.push({
  id: 'strategy', section: 'Strategy', title: 'How the web app becomes a phone app',
  size: 'wide', rec: 'A',
  ask: 'One GPUI app that changes its layout by width, a separate phone page, or a mix?',
  now: 'agent.1lc.uz is the desktop app compiled to wasm by gpui_web. On a 390px phone it draws the desktop layout: the 290px sidebar stays open and the thread gets ~100px.',
  nowImg: 'img/now-phone.png',
  issues: ['The sidebar can’t be closed by width and takes 75% of the screen.', 'Targets are desktop size (24–30px) for a thumb.', 'No safe-area insets: the header sits under the notch in a home-screen app.'],
  options: [
    { key: 'A', name: 'One adaptive GPUI app', from: 't3code web',
      desc: 'The same wasm app reads the viewport’s width and swaps the shell’s layout: one pane, touch sizes and sheets below the phone breakpoint, split panes on tablets.',
      good: 'Every feature exists once and reaches the phone the day it ships, as t3code’s web does with its media queries.',
      cost: 'GPUI’s text input has no native autocorrect, dictation key or text selection handles; the composer needs work for those.',
      mock: () => mvTwo([mvListScreen(), 'Phone (< 640px): one pane at a time'], [mvTablet(`<div class="row" style="flex:1;min-height:0;align-items:stretch"><div class="col" style="width:320px;flex:none;border-right:1px solid var(--b);background:var(--panel)">${mvHeader({ title: 'Threads', right: mvIbtn('plus') + mvAvatar() })}${mvSearch()}${mvThreadList(MV_THREADS, { sel: false })}</div><div class="col grow">${mvChatHead({ left: mvIbtn('sidebar') })}${mvConversation()}${mvComposer({ text: '' })}</div></div>`), 'Tablet: list and thread side by side, the same code']) },
    { key: 'B', name: 'Separate phone page', from: 'new',
      desc: 'A small HTML/JS page for phones, served beside the wasm app, speaking the same WebSocket protocol; the GPUI app stays for tablets and desktops.',
      good: 'Native scrolling, keyboard, autocorrect and dictation; loads in a fraction of the wasm and needs no WebGPU.',
      cost: 'A second UI to keep at parity with every feature; it can’t reuse the thread, markdown or diff rendering.',
      mock: () => mvTwo([mvListScreen({ header: mvHeader({ title: 'agentZ', sub: 'phone page · 180 KB', right: mvAvatar() }), overlay: mvNote('HTML + CSS, native scroll', 'left:120px;top:640px') }), 'Phone: its own HTML page'], [mvThreadScreen({ browser: true, overlay: mvNote('&lt;textarea&gt;: autocorrect, dictation', 'right:20px;top:200px') }), 'In Safari, with its URL bar']) },
    { key: 'C', name: 'GPUI with an HTML composer', from: 'new',
      desc: 'GPUI draws everything, but the composer and text fields on phones are real HTML inputs laid over the canvas, so the system keyboard works fully.',
      good: 'One app for every screen, and the phone keyboard’s autocorrect, dictation key, paste menu and selection handles in the one place they matter.',
      cost: 'Two layers to keep in step: the input’s position, focus and height have to follow GPUI’s layout.',
      mock: () => mvOne(mvThreadScreen({ composer: `<div style="position:relative;flex:none">${mvComposer({ text: 'Also hide the traffic lights on the web' })}<div style="position:absolute;inset:6px 8px;border:2px dashed var(--warn);border-radius:22px;pointer-events:none"></div></div>`, kb: true, overlay: mvNote('HTML &lt;textarea&gt; over the canvas ↓', 'right:16px;top:392px') + mvNote('GPUI canvas', 'left:24px;top:160px') }), 'The conversation is GPUI; only the field is HTML') },
    { key: 'D', name: 'Desktop layout, sidebar collapsed', from: 'Zed',
      desc: 'Keep the desktop layout and only close the sidebar by width, as Zed hides its panels; everything else stays at desktop size.',
      good: 'Smallest change: a width check in the shell.',
      cost: 'Desktop-size targets, title bar and hover-only buttons remain; it works but never feels like a phone app.',
      mock: () => mvOne(mvPhone(mvDesktopShell(390, { sidebarW: 0 }).replace('All projects', 'All projects'), {}), 'Sidebar closed; same desktop chrome') },
  ],
});

TOPICS.push({
  id: 'breakpoints', section: 'Strategy', title: 'Breakpoints',
  size: 'wide', rec: 'A',
  ask: 'At which widths does the layout change?',
  now: 'None. The web app has the desktop’s one layout at every width; the sidebar is only closed by hand.',
  nowImg: 'img/now-tablet.png',
  options: [
    { key: 'A', name: 'Phone, tablet, desktop', from: 'iOS size classes',
      desc: 'Below 640: one pane at a time. 640–1024: list and thread side by side, the sidebar an overlay in portrait. Above 1024: today’s desktop layout.',
      good: 'Matches how people hold each device: phones portrait, iPads in either, laptops wide.',
      cost: 'Three layouts to test.',
      mock: () => frame(`<div class="col" style="padding:24px;gap:18px;height:100%"><div class="b6" style="font-size:15px">Three layouts</div>${mvRuler([[320, 640, 'Phone', '#74ade8', 'One pane, pushed screens,<br>bottom sheets'], [640, 1024, 'Tablet', '#a1c181', 'List + thread;<br>sidebar overlays in portrait'], [1024, 1440, 'Desktop', '#dec184', 'Today’s layout']])}<div class="row" style="gap:60px;justify-content:center">${mvThumb(90, 170, { label: '390' })}${mvThumb(170, 230, { side: 60, label: '744 portrait' })}${mvThumb(300, 190, { side: 80, label: '1280' })}</div></div>`, { w: 1200, h: 470 }) },
    { key: 'B', name: 'Compact and regular at 768', from: 't3code web',
      desc: 'One switch at 768px, as t3code’s sidebar does (max-width: 767px): below it the sidebar is a sheet; above it, the desktop layout.',
      good: 'One breakpoint, the one t3code ships.',
      cost: 'An iPad mini in portrait (744) gets the phone layout with lots of empty width.',
      mock: () => frame(`<div class="col" style="padding:24px;gap:18px;height:100%"><div class="b6" style="font-size:15px">Two layouts</div>${mvRuler([[320, 768, 'Compact', '#74ade8', 'Sidebar as a sheet over the thread'], [768, 1440, 'Regular', '#dec184', 'Today’s layout']])}<div class="row" style="gap:60px;justify-content:center">${mvThumb(90, 170, { drawer: true, label: '390, sidebar open' })}${mvThumb(170, 230, { label: '744: compact too' })}${mvThumb(300, 190, { side: 80, label: '1280' })}</div></div>`, { w: 1200, h: 470 }) },
    { key: 'C', name: 'By the thread’s width', from: 'new',
      desc: 'No device classes: the sidebar overlays whenever keeping it would leave the thread under 560px, and touch sizes follow the pointer (coarse), not the width.',
      good: 'Right at any window size, a split-screen iPad and a narrow desktop window included.',
      cost: 'Harder to describe and test; a phone in landscape (844) keeps a 290px sidebar.',
      mock: () => frame(`<div class="col" style="padding:24px;gap:18px;height:100%"><div class="b6" style="font-size:15px">Thread ≥ 560px, or the sidebar overlays · touch sizes when the pointer is coarse</div>${mvRuler([[320, 850, 'Sidebar overlays', '#74ade8', 'width − 290 &lt; 560'], [850, 1440, 'Sidebar beside', '#a1c181', 'width − 290 ≥ 560']])}<div class="row" style="gap:60px;justify-content:center">${mvThumb(90, 170, { label: '390' })}${mvThumb(200, 110, { label: '844 phone landscape' })}${mvThumb(300, 190, { side: 80, label: '1280' })}</div></div>`, { w: 1200, h: 470 }) },
    { key: 'D', name: 'Four, with landscape phones', from: 'Material window classes',
      desc: 'Below 480 phone portrait; 480–840 phone landscape and small tablets (list overlays); 840–1200 tablets (two panes); above 1200 desktop.',
      good: 'Every class gets a tuned layout, as Android’s compact/medium/expanded classes do.',
      cost: 'Four layouts to build and test for little gain over three.',
      mock: () => frame(`<div class="col" style="padding:24px;gap:18px;height:100%"><div class="b6" style="font-size:15px">Four layouts</div>${mvRuler([[320, 480, 'Phone', '#74ade8', 'One pane'], [480, 840, 'Medium', '#56b6c2', 'One pane, wider<br>sheets as dialogs'], [840, 1200, 'Tablet', '#a1c181', 'Two panes'], [1200, 1440, 'Desktop', '#dec184', 'Today']])}<div class="row" style="gap:40px;justify-content:center">${mvThumb(80, 150, { label: '390' })}${mvThumb(170, 100, { label: '844 landscape' })}${mvThumb(200, 150, { side: 60, label: '1024' })}${mvThumb(260, 160, { side: 70, label: '1280' })}</div></div>`, { w: 1200, h: 470 }) },
  ],
});

const MV_MENU = `<div class="col" style="position:absolute;top:0;left:0;bottom:0;width:320px;background:var(--panel);border-right:1px solid var(--b);z-index:21;box-shadow:8px 0 30px rgba(0,0,0,.5)">
  <div class="row" style="height:60px;padding:0 16px;gap:10px;border-bottom:1px solid var(--bv)">${mvAvatar(36)}<span class="col grow"><span class="b6" style="font-size:15px">ahrorbek</span><span class="xs mu">Synced · 4 machines</span></span>${ic('chev-right', 'sm ph')}</div>
  <div style="padding:10px">${mvViewSeg('Agents', { h: 36 })}</div>
  ${mvSection('Projects', 'padding-top:6px')}${MV_PROJECTS.map((p, i) => mvSheetRow(mvMono(p, 24), p.name, { sub: `${p.count} threads`, on: i === 0, h: 48 })).join('')}
  ${mvSection('Machines')}${MV_MACHINES.map((m) => mvSheetRow(ic(m.icon, 'mu'), m.name, { right: `<span class="dot ${m.state === 'ok' ? 'done' : 'idle'}"></span>`, h: 44 })).join('')}
  <span class="grow"></span><div style="border-top:1px solid var(--bv)">${mvSheetRow(ic('settings', 'mu'), 'Settings', { h: 48 })}${mvSheetRow(ic('gauge', 'mu'), 'Usage', { h: 48 })}</div></div>`;

TOPICS.push({
  id: 'top-nav', section: 'Navigation', title: 'Header and switching views',
  size: 'wide', rec: 'A',
  ask: 'Where do the project switcher, Agents/Workspaces, the account and Settings live on a phone?',
  now: 'A 36px title bar: sidebar toggle, “All projects” menu and the Agents | Workspaces switch; Settings and Usage in the sidebar footer. No account in the header.',
  nowImg: 'img/now-phone.png',
  options: [
    { key: 'A', name: 'Compact header, menu drawer', from: 't3code web',
      desc: 'A 52px header with ☰, the project as its title and the avatar; ☰ opens a drawer with Agents | Workspaces, projects, machines, Settings and Usage.',
      good: 'One quiet header line; everything rare is one tap away in the drawer.',
      cost: 'Switching to Workspaces takes two taps.',
      mock: () => mvTwo([mvListScreen({ header: mvHeader({ left: mvIbtn('menu'), title: `<span class="row g15">${mvMono(MV_PROJECTS[0], 20)}agentZ${ic('chev-down', 'sm mu')}</span>`, right: mvIbtn('plus') + mvAvatar() }) }), 'Header: menu, project, new thread, account'], [mvListScreen({ overlay: '<div style="position:absolute;inset:0;background:rgba(0,0,0,.45);z-index:20"></div>' + `<div style="position:absolute;top:47px;left:0;bottom:34px;width:320px;z-index:21">${MV_MENU}</div>` }), '☰ opens the drawer']) },
    { key: 'B', name: 'Two-row header', from: 't3code desktop',
      desc: 'Row one: project switcher and avatar; row two: Agents | Workspaces as a full-width segmented control, always visible.',
      good: 'Both views one tap away; the project is always readable.',
      cost: 'Takes ~96px of height on every screen of the list.',
      mock: () => mvOne(mvListScreen({ header: mvHeader({ left: mvProjectSwitch(), right: mvIbtn('plus') + mvAvatar() }) + `<div class="row" style="padding:6px 16px 10px;background:var(--panel)"><span class="row grow" style="height:34px;border-radius:9px;background:var(--ed);border:1px solid var(--b);padding:2px">${['Agents', 'Workspaces'].map((v, i) => `<span class="row grow" style="height:100%;justify-content:center;border-radius:7px;font-size:14px;${i === 0 ? 'background:#3d4a5c;color:var(--ac);font-weight:500' : 'color:var(--mu)'}">${v}</span>`).join('')}</span></div>` }), 'Project and view both visible') },
    { key: 'C', name: 'Bottom tab bar', from: 'iOS / t3code mobile',
      desc: 'Tabs at the bottom for Threads, Workspaces, Machines and You (account, Settings, Usage); the header holds only the title and New Thread.',
      good: 'Thumb-reachable, the most familiar phone pattern; attention badges on the Threads tab.',
      cost: '56px of every screen; it hides inside a thread, so it’s one more state to manage.',
      mock: () => mvOne(mvListScreen({ header: mvHeader({ title: '<span style="font-size:22px">Threads</span>', h: 56, right: mvIbtn('plus') }), below: mvTabBar([['chat', 'Threads', 2], ['grid', 'Workspaces'], ['server', 'Machines'], ['user', 'You']], 0) }), 'Tabs: Threads · Workspaces · Machines · You') },
    { key: 'D', name: 'Large title, project chips', from: 'iOS Mail',
      desc: 'An iOS-style large title “Threads” that shrinks on scroll, the avatar at the top right, and projects as a row of chips under it.',
      good: 'Switching projects is one tap and visible; feels native on iOS.',
      cost: 'Chips overflow with many projects; Workspaces goes behind the avatar menu.',
      mock: () => mvOne(mvListScreen({ header: `<div class="col" style="background:var(--panel);flex:none;padding:4px 16px 8px;gap:8px"><div class="row" style="height:40px"><span class="grow"></span>${mvIbtn('plus')}${mvAvatar()}</div><span class="b6" style="font-size:30px;line-height:36px">Threads</span><div class="row" style="gap:8px;overflow:hidden">${['All', 'agentZ', 'dictation', 't3code'].map((c, i) => `<span class="row none" style="height:32px;padding:0 14px;border-radius:16px;font-size:14px;${i === 1 ? 'background:var(--ac);color:#1b1f26;font-weight:600' : 'background:var(--hov);color:var(--mu)'}">${c}</span>`).join('')}</div></div>` }), 'Projects as chips under a large title') },
  ],
});

TOPICS.push({
  id: 'thread-list', section: 'Navigation', title: 'Thread list and getting into a thread',
  size: 'wide', rec: 'A',
  ask: 'On a phone, is the thread list its own screen, a drawer over the thread, or something else?',
  now: 'The sidebar is a fixed 290px column beside the thread; at 390px it leaves the thread almost no room.',
  nowImg: 'img/now-phone.png',
  options: [
    { key: 'A', name: 'List screen, push into thread', from: 't3code mobile',
      desc: 'The list is the home screen; tapping a thread pushes it full screen with a back button (and swipe back), as t3code’s phone app and iOS Mail do.',
      good: 'Each screen has the whole width; the back stack is obvious.',
      cost: 'Jumping between two threads goes through the list.',
      mock: () => mvTwo([mvListScreen({ list: mvThreadList(MV_THREADS.map((t, i) => t)) }), 'Home: every thread, attention first'], [mvThreadScreen(), 'Tap pushes the thread; ‹ or swipe goes back'], { arrows: 'tap' }) },
    { key: 'B', name: 'Drawer over the thread', from: 't3code web',
      desc: 'The thread is the home screen; the list slides over it from the left as a sheet nearly the screen’s width (t3code: 100vw − 12px).',
      good: 'Opens where you left off; the list is one swipe from the edge.',
      cost: 'The drawer competes with swipe-back; with no thread open there’s an empty screen.',
      mock: () => mvOne(mvThreadScreen({ overlay: '<div style="position:absolute;inset:0;background:rgba(0,0,0,.5);z-index:20"></div>' + `<div class="col" style="position:absolute;top:47px;left:0;bottom:34px;width:378px;z-index:21;background:var(--panel);border-radius:0 16px 16px 0;overflow:hidden;box-shadow:8px 0 30px rgba(0,0,0,.5)">${mvHeader({ title: 'agentZ', right: mvIbtn('x') })}${mvSearch()}${mvThreadList(MV_THREADS.slice(0, 6), { h: 64 })}</div>` }), 'The list as a sheet over the open thread') },
    { key: 'C', name: 'Needs you, then the rest', from: 'herdr attention',
      desc: 'The home screen sorts into three sections: Needs you (approvals, questions), Running, and Recent; a thread pushes in as in A.',
      good: 'The phone’s main job, answering agents, is the top of the screen.',
      cost: 'Threads move between sections as their state changes.',
      mock: () => mvOne(mvListScreen({ list: `${mvSection('Needs you · 2', 'color:var(--warn)')}${mvThreadList(MV_THREADS.slice(1, 3))}${mvSection('Running · 1')}${mvThreadList(MV_THREADS.slice(0, 1))}${mvSection('Recent')}${mvThreadList(MV_THREADS.slice(3, 6), { compact: true, h: 52 })}` }), 'Sections by what each thread needs') },
    { key: 'D', name: 'Cards grouped by project', from: 't3code sidebar',
      desc: 'Threads as cards under collapsible project headers (with machine), as the desktop sidebar groups them, at touch size.',
      good: 'Same mental model as the desktop sidebar.',
      cost: 'Takes more height per thread; attention is spread across groups.',
      mock: () => mvOne(mvListScreen({ list: `<div class="col" style="padding:4px 12px;gap:8px">${[['agentZ', MV_THREADS.slice(0, 3)], ['dictation', MV_THREADS.slice(4, 5)]].map(([name, ts]) => `<div class="row g2" style="height:36px;padding:0 4px">${mvMono(MV_PROJECTS.find((p) => p.name === name), 20)}<span class="b6" style="font-size:15px">${name}</span><span class="grow"></span>${ic('chev-down', 'sm mu')}</div>${ts.map((t) => `<div style="border:1px solid var(--bv);border-radius:12px;overflow:hidden">${mvThreadRow(t, { h: 64 }).replace('border-bottom:1px solid var(--bv)', '')}</div>`).join('')}`).join('')}</div>` }), 'Project groups, thread cards') },
  ],
});

TOPICS.push({
  id: 'tablet', section: 'Navigation', title: 'Tablets',
  size: 'wide', rec: 'A',
  ask: 'On an iPad (744–1024 wide), what sits beside the thread?',
  now: 'The desktop layout: the 290px sidebar and the thread, desktop-sized; fine in landscape, cramped in portrait.',
  nowImg: 'img/now-tablet.png',
  options: [
    { key: 'A', name: 'List beside the thread', from: 'iPadOS Mail',
      desc: 'A 320px list and the thread side by side at touch sizes; the list hides with the sidebar button to give the thread the full width.',
      good: 'Answer one thread and see the others change, as on the desktop.',
      cost: 'The thread is ~420px in portrait, close to a phone’s.',
      mock: () => mvOne(mvTablet(`<div class="row" style="flex:1;min-height:0;align-items:stretch"><div class="col" style="width:320px;flex:none;border-right:1px solid var(--b);background:var(--panel)">${mvHeader({ left: mvIbtn('sidebar'), title: 'agentZ', right: mvIbtn('plus') + mvAvatar() })}${mvSearch()}${mvThreadList(MV_THREADS, { sel: false }).replace('background:var(--panel)', 'background:var(--sel)')}</div><div class="col grow">${mvChatHead({ left: '' })}${mvConversation()}${mvComposer()}</div></div>`)) },
    { key: 'B', name: 'Thread full, list overlays', from: 't3code web',
      desc: 'In portrait the thread takes the whole width and the list overlays it from the left; in landscape the list stays beside it.',
      good: 'A roomy thread in portrait, the desktop feel in landscape.',
      cost: 'Two behaviors by orientation.',
      mock: () => mvOne(mvTablet(`${mvChatHead({ left: mvIbtn('sidebar', { on: true }) })}${mvConversation()}${mvComposer()}<div style="position:absolute;inset:0;background:rgba(0,0,0,.4);z-index:20"></div><div class="col" style="position:absolute;top:0;left:0;bottom:0;width:340px;z-index:21;background:var(--panel);border-right:1px solid var(--b);box-shadow:8px 0 30px rgba(0,0,0,.5)">${mvHeader({ title: 'agentZ', right: mvIbtn('plus') + mvAvatar() })}${mvSearch()}${mvThreadList()}</div>`)) },
    { key: 'C', name: 'Desktop layout, touch sizes', from: 'Zed',
      desc: 'Keep the desktop shell (290px sidebar, title bar with Agents | Workspaces) and only raise targets and text to touch sizes.',
      good: 'One layout for tablet and desktop; Workspaces’ panes work as on a laptop.',
      cost: 'Title-bar chrome and dense rows that don’t suit fingers.',
      mock: () => mvOne(mvTablet(`<div style="zoom:1.25;height:871px;width:595px">${mvDesktopShell(595, { sidebarW: 240 })}</div>`)) },
  ],
});
