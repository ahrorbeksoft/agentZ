// Composer, subthreads, icons, sheets and permissions: the pieces this round's topics share.
// Loaded after board/mock.js and the planned-ui and usage-stats rounds' helpers (pu…, us…);
// names here start with cs so they don't clash with them.

Object.assign(ICONS, {
  'panel-right': '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>',
  'corner-down-right': '<polyline points="15 10 20 15 15 20"/><path d="M4 4v7a4 4 0 0 0 4 4h12"/>',
  lock: '<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  steer: '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>',
  'list-plus': '<path d="M11 12H3"/><path d="M16 6H3"/><path d="M16 18H3"/><path d="M18 9v6"/><path d="M21 12h-6"/>',
  screen: '<rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/>',
  hand: '<path d="M18 11V6a2 2 0 0 0-4 0v5"/><path d="M14 10V4a2 2 0 0 0-4 0v6"/><path d="M10 10.5V6a2 2 0 0 0-4 0v8"/><path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15"/>',
  info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
  maximize2: '<polyline points="15 3 21 3 21 9"/><polyline points="9 21 3 21 3 15"/><line x1="21" x2="14" y1="3" y2="10"/><line x1="3" x2="10" y1="21" y2="14"/>',
});

// The agents' marks: t3code's logos (apps/web/src/components/Icons.tsx) in their colors, and
// what agentZ shows today (the registry's icons, drawn in the text color).
const CS_CLAUDE_PATH = 'm50.228 170.321 50.357-28.257.843-2.463-.843-1.361h-2.462l-8.426-.518-28.775-.778-24.952-1.037-24.175-1.296-6.092-1.297L0 125.796l.583-3.759 5.12-3.434 7.324.648 16.202 1.101 24.304 1.685 17.629 1.037 26.118 2.722h4.148l.583-1.685-1.426-1.037-1.101-1.037-25.147-17.045-27.22-18.017-14.258-10.37-7.713-5.25-3.888-4.925-1.685-10.758 7-7.713 9.397.649 2.398.648 9.527 7.323 20.35 15.75L94.817 91.9l3.889 3.24 1.555-1.102.195-.777-1.75-2.917-14.453-26.118-15.425-26.572-6.87-11.018-1.814-6.61c-.648-2.723-1.102-4.991-1.102-7.778l7.972-10.823L71.42 0 82.05 1.426l4.472 3.888 6.61 15.101 10.694 23.786 16.591 32.34 4.861 9.592 2.592 8.879.973 2.722h1.685v-1.556l1.36-18.211 2.528-22.36 2.463-28.776.843-8.1 4.018-9.722 7.971-5.25 6.222 2.981 5.12 7.324-.713 4.73-3.046 19.768-5.962 30.98-3.889 20.739h2.268l2.593-2.593 10.499-13.934 17.628-22.036 7.778-8.749 9.073-9.657 5.833-4.601h11.018l8.1 12.055-3.628 12.443-11.342 14.388-9.398 12.184-13.48 18.147-8.426 14.518.778 1.166 2.01-.194 30.46-6.481 16.462-2.982 19.637-3.37 8.88 4.148.971 4.213-3.5 8.62-20.998 5.184-24.628 4.926-36.682 8.685-.454.324.519.648 16.526 1.555 7.065.389h17.304l32.21 2.398 8.426 5.574 5.055 6.805-.843 5.184-12.962 6.611-17.498-4.148-40.83-9.721-14-3.5h-1.944v1.167l11.666 11.406 21.387 19.314 26.767 24.887 1.36 6.157-3.434 4.86-3.63-.518-23.526-17.693-9.073-7.972-20.545-17.304h-1.36v1.814l4.73 6.935 25.017 37.59 1.296 11.536-1.814 3.76-6.481 2.268-7.13-1.297-14.647-20.544-15.1-23.138-12.185-20.739-1.49.843-7.194 77.448-3.37 3.953-7.778 2.981-6.48-4.925-3.436-7.972 3.435-15.749 4.148-20.544 3.37-16.333 3.046-20.285 1.815-6.74-.13-.454-1.49.194-15.295 20.999-23.267 31.433-18.406 19.702-4.407 1.75-7.648-3.954.713-7.064 4.277-6.286 25.47-32.405 15.36-20.092 9.917-11.6-.065-1.686h-.583L44.07 198.125l-12.055 1.555-5.185-4.86.648-7.972 2.463-2.593 20.35-13.999-.064.065Z';
const CS_BRAND = { claude: '#d97757', antigravity: '#5b87bf', devin: '#dce0e5', codex: '#dce0e5' };
const csLogo = (agent, { size = 14, color, mono = false } = {}) => {
  const fill = mono ? 'currentColor' : color || CS_BRAND[agent];
  if (agent === 'claude') return `<svg viewBox="0 0 256 257" style="width:${size}px;height:${size}px;flex:none;fill:${fill}"><path d="${CS_CLAUDE_PATH}"/></svg>`;
  if (agent === 'devin') return `<svg viewBox="0 0 24 24" style="width:${size}px;height:${size}px;flex:none;fill:${fill}"><path d="M8 2.5 3 5.4v5.8l5 2.9 2.5-1.45V9.1c0-1.6 1.3-2.9 2.9-2.9.5 0 1 .13 1.45.39L17.4 5 12.4 2.1 9.9 3.55V2.5Z" opacity=".95"/><path d="M13.4 8.3a1.5 1.5 0 0 0-1.5 1.5v5.8l-2.5 1.45 5 2.9 5-2.9v-5.8l-5-2.9Z"/></svg>`;
  if (agent === 'antigravity') return `<svg viewBox="0 0 24 24" style="width:${size}px;height:${size}px;flex:none"><path d="M12 3 3 20h3.6L12 9.6 17.4 20H21Z" fill="${fill}"/></svg>`;
  return `<svg viewBox="0 0 24 24" style="width:${size}px;height:${size}px;flex:none;fill:none;stroke:${fill};stroke-width:2"><circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="3"/></svg>`;
};
// Today's marks: the registry's icons, all in the text color (Devin's in its green tile).
const csTodayMark = (agent, size = 14) => agent === 'devin'
  ? `<span style="width:${size}px;height:${size}px;border-radius:3px;background:#4b9a6a;display:inline-grid;place-items:center;flex:none">${csLogo('devin', { size: size - 4, color: '#fff' })}</span>`
  : agent === 'claude' ? `<span style="font-size:${size}px;line-height:1;color:var(--t)">✻</span>` : csLogo(agent, { size, mono: true });

const csMuted = (text) => `<span style="color:var(--ph)">${text}</span>`;
const csFrame = (html, { w = 640, h = 360, pad = '16px 22px 0' } = {}) => frame(`<div style="padding:${pad};height:100%;overflow:hidden;position:relative">${html}</div>`, { w, h });
const csTip = (text, style) => `<span class="xs" style="position:absolute;${style};padding:4px 8px;background:var(--panel);border:1px solid var(--b);border-radius:6px;box-shadow:0 6px 16px rgba(0,0,0,.4);white-space:nowrap;z-index:5;color:var(--t)">${text}</span>`;
const csChip = (html, style = '') => `<span class="row g1 sm" style="height:24px;padding:0 8px;border-radius:6px;color:var(--t);white-space:nowrap;${style}">${html}</span>`;
const csSendIdle = () => `<span style="width:30px;height:30px;border-radius:50%;background:#3a3f4b;display:inline-grid;place-items:center;color:var(--mu)">${ic('send', 'sm')}</span>`;
const csSendOn = () => `<span style="width:30px;height:30px;border-radius:50%;background:var(--ac);display:inline-grid;place-items:center;color:#1b1f26">${ic('send', 'sm')}</span>`;
const csStop = () => `<span style="width:30px;height:30px;border-radius:8px;background:rgba(208,114,119,.15);display:inline-grid;place-items:center;color:var(--del)">${ic('stop', 'sm')}</span>`;
const csSteer = () => `<span style="width:30px;height:30px;border-radius:50%;background:var(--ac);display:inline-grid;place-items:center;color:#1b1f26">${ic('steer', 'sm')}</span>`;
const csQueueBtn = () => `<span style="width:30px;height:30px;border-radius:50%;background:#3a3f4b;display:inline-grid;place-items:center;color:var(--t)">${ic('list-plus', 'sm')}</span>`;
const csRing = (percent = 25) => `<svg viewBox="0 0 20 20" style="width:18px;height:18px;flex:none"><circle cx="10" cy="10" r="7" fill="none" stroke="rgba(255,255,255,.12)" stroke-width="2.4"/><circle cx="10" cy="10" r="7" fill="none" stroke="var(--ac)" stroke-width="2.4" stroke-dasharray="${(percent / 100) * 44} 44" transform="rotate(-90 10 10)"/></svg>`;

// The composer as agentZ draws it today: + · agent ⌄ at the left, model · effort ⌄, mode ⌄ and
// Send or Stop at the right.
const csComposer = ({ text = '', placeholder = 'Message the agent…', working = false, agent = 'claude', agentName = 'Claude Agent', left = '', right, send, top = '', model = 'Opus 5.5 · High', mode = 'Bypass permissions', marks = csTodayMark, border = 'var(--b)', bg = '#2c313a', hint = '' } = {}) => `<div style="border:1px solid ${border};border-radius:12px;background:${bg};padding:10px 12px 8px">
  ${top}<div style="min-height:38px;font-size:14px;line-height:21px;${text ? '' : 'color:var(--ph)'}">${text || placeholder}</div>
  <div class="row g2" style="margin-top:6px">${ic('plus', 'sm mu')}${left || `<span class="row g1 sm" style="color:var(--t)">${marks(agent)}${agentName} ${ic('chev-down', 'xs mu')}</span>`}<span class="grow"></span>${right ?? `<span class="row g1 sm" style="color:var(--t)">${model} ${ic('chev-down', 'xs mu')}</span><span class="row g1 sm" style="color:var(--t)">${mode} ${ic('chev-down', 'xs mu')}</span>`}${send ?? (working ? csStop() : csSendIdle())}</div>
</div>${hint}`;

// A conversation that's working: the user's ask, a reply, a few steps, the working row.
const CS_ASK = 'The checkout page takes 4 seconds to become interactive on a phone. Find out why and speed it up.';
const csWorkingRow = (label = 'Working for 2m 14s') => `<div class="row g2" style="height:28px;color:var(--mu);font-size:13px"><span class="shimmer">${label}</span></div><div style="height:1px;background:var(--b);margin:2px 0 8px"></div>`;
const csStep = (icon, html) => puTool(icon, html);
const csWorkingConversation = () => `${puBubble(CS_ASK)}${csWorkingRow()}${csStep('terminal', 'Ran <span style="font-family:IBM Plex Mono,monospace">npm run build -- --profile</span>')}${puPara('The bundle is 1.4 MB and the cart reducer runs on every keystroke. Splitting the bundle next.')}${csStep('file', 'Read <span style="font-family:IBM Plex Mono,monospace">src/checkout/index.tsx</span>')}`;
const csThreadColumn = ({ conversation = csWorkingConversation(), above = '', composer = csComposer({ working: true }), w = 640, h = 520 } = {}) => frame(`<div class="col" style="height:100%"><div class="grow" style="overflow:hidden;padding:14px 22px 0">${conversation}</div>${above}<div style="padding:6px 16px 14px">${composer}</div></div>`, { w, h });

// Queued messages over the composer.
const CS_QUEUED = ['Also run the Lighthouse audit once the bundle is split.', 'Then update the README’s performance section.'];
const csQueueRow = (text, actions, { first = false, editing = false } = {}) => `<div class="row g2" style="min-height:32px;padding:4px 10px;${first ? '' : 'border-top:1px solid var(--b);'}font-size:13px;${editing ? 'background:rgba(116,173,232,.08)' : ''}"><span class="grow trunc" style="${editing ? 'color:var(--ac)' : ''}">${text}</span>${actions}</div>`;
const csQueueBox = (rows, head = '') => `<div style="margin:0 16px 6px;border:1px solid var(--b);border-radius:8px;background:var(--panel);overflow:hidden">${head}${rows}</div>`;

// Subthreads: this thread's three tasks and one that delegated two of its own.
const CS_SUBS = [
  { title: 'Profile the cart API', agent: 'devin', model: 'Opus 5.5', state: 'done', time: '4m 20s', preview: 'The price lookup runs per line item; batching it saves 1.2 s.', depth: 0 },
  { title: 'Split the checkout bundle', agent: 'claude', model: 'Opus 5.5', state: 'running', time: '6m', preview: 'Moving the address autocomplete into its own chunk…', depth: 0 },
  { title: 'Measure the chunk sizes', agent: 'claude', model: 'Sonnet 5.5', state: 'running', time: '2m', preview: 'Running source-map-explorer on dist/', depth: 1 },
  { title: 'Check the lazy routes', agent: 'devin', model: 'SWE-2.1', state: 'done', time: '1m 10s', preview: 'All four routes load lazily.', depth: 1 },
  { title: 'Audit third-party scripts', agent: 'antigravity', model: 'Gemini 4 Neon', state: 'queued', time: '', preview: 'Waiting for a free slot', depth: 0 },
];
const csStateIcon = (state) => ({
  running: `<span style="width:12px;height:12px;border-radius:50%;border:2px solid var(--ac);border-right-color:transparent;display:inline-block"></span>`,
  done: `<span style="color:var(--ok);display:inline-flex">${ic('check', 'xs')}</span>`,
  failed: `<span style="color:var(--del);display:inline-flex">${ic('x', 'xs')}</span>`,
  queued: `<span style="color:var(--ph);display:inline-flex">${ic('clock', 'xs')}</span>`,
}[state]);
const csStateText = (sub) => sub.state === 'running' ? csMuted(sub.time) : sub.state === 'done' ? csMuted(`Done · ${sub.time}`) : sub.state === 'queued' ? csMuted('Queued') : '<span style="color:var(--del)">Failed</span>';
const csAvatar = (sub, { size = 22, marks = (agent) => csLogo(agent, { size: size - 10 }) } = {}) => `<span style="position:relative;width:${size}px;height:${size}px;border-radius:6px;background:#3a3f4b;display:inline-grid;place-items:center;flex:none">${marks(sub.agent)}${sub.state === 'running' ? '<span style="position:absolute;right:-2px;bottom:-2px;width:7px;height:7px;border-radius:50%;background:var(--ac);border:2px solid var(--panel)"></span>' : ''}</span>`;

// The thread's panel at the right, as today (This Mac, branch, Commit, Changes, Lineage).
const csPanelTop = () => `${puPanelRow('laptop', 'This Mac', ic('folder', 'sm mu'))}${puPanelRow('branch', 'main', ic('chev-down', 'xs mu'))}${puPanelRow('diff', 'Changes vs origin/main', '<span class="xs" style="color:var(--ok)">+266</span> <span class="xs" style="color:var(--del)">−5</span>')}<div style="height:1px;background:var(--b);margin:6px 0"></div>`;
const csSidePanel = (inner, { w = 300, h = 520 } = {}) => `<div class="col none" style="width:${w}px;height:${h}px;background:var(--panel);border-left:1px solid var(--b)">${inner}</div>`;

// Settings rows (from the planned-ui round's Settings).
const csSettingsPage = (title, groups, { w = 760, h = 420 } = {}) => frame(`<div class="row" style="height:100%;align-items:stretch"><div class="col none" style="width:200px;background:var(--panel);border-right:1px solid var(--b);padding-top:8px">${puSearch()}${['General', 'Threads', 'Subthreads', 'Appearance', 'Agents', 'Machines', 'Usage', 'Permissions'].map((item) => `<div class="row" style="height:28px;margin:0 6px;padding:0 10px;border-radius:6px;font-size:13px;${item === title ? 'background:var(--sel)' : 'color:var(--mu)'}">${item}</div>`).join('')}</div><div class="grow" style="padding:20px 24px;overflow:hidden"><div style="font-size:18px;font-weight:600">${title}</div>${groups}</div></div>`, { w, h });
