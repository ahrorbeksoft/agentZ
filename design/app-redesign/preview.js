// Interactive preview keeping agentZ's real 3-column layout (title bar, left sidebar
// with 3-line thread cards + shelves + footer buttons, center thread + composer, right
// inspector panel with machine / Open in Zed / git / Changes / Context & Session gauges),
// dressed in the new curated 6-surface + 5-accent theme system and redesigned 1,020 px
// Usage & Stats (Limits | Activity & Cost) and Settings sheets.

Object.assign(ICONS, {
  sidebar: '<rect width="18" height="18" x="3" y="3" rx="2"/><line x1="9" x2="9" y1="3" y2="21"/>',
  panelRight: '<rect width="18" height="18" x="3" y="3" rx="2"/><line x1="15" x2="15" y1="3" y2="21"/>',
  panelBottom: '<rect width="18" height="18" x="3" y="3" rx="2"/><line x1="3" x2="21" y1="15" y2="15"/>',
  plus: '<line x1="12" x2="12" y1="5" y2="19"/><line x1="5" x2="19" y1="12" y2="12"/>',
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  chart: '<line x1="18" x2="18" y1="20" y2="10"/><line x1="12" x2="12" y1="20" y2="4"/><line x1="6" x2="6" y1="20" y2="14"/>',
  layers: '<polygon points="12 2 2 7 12 12 22 7 12 2"/><polyline points="2 17 12 22 22 17"/><polyline points="2 12 12 17 22 12"/>',
  send: '<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>',
  check: '<polyline points="20 6 9 17 4 12"/>',
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  laptop: '<rect width="18" height="12" x="3" y="4" rx="2"/><line x1="2" x2="22" y1="20" y2="20"/>',
  folder: '<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
  editor: '<path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/>',
  branch: '<line x1="6" x2="6" y1="3" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/>',
  commit: '<circle cx="12" cy="12" r="3"/><line x1="3" x2="9" y1="12" y2="12"/><line x1="15" x2="21" y1="12" y2="12"/>',
  diffBox: '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M12 7v6"/><path d="M9 10h6"/><path d="M9 16h6"/>',
  projects: '<line x1="4" x2="20" y1="6" y2="6"/><line x1="4" x2="20" y1="12" y2="12"/><line x1="4" x2="14" y1="18" y2="18"/>',
  cmd: '<rect width="18" height="14" x="3" y="5" rx="2"/><path d="m7 10 3 2-3 2"/><line x1="13" x2="17" y1="14" y2="14"/>',
});

const SURFACES = {
  codex: {
    name: 'Neutral Dark',
    vars: {
      '--titlebar': '#131417', '--sidebar': '#131417', '--canvas': '#191b1f', '--surface': '#21242a', '--raised': '#272b33',
      '--card-bg': '#232730', '--card-highlight': 'rgba(255,255,255,.06)',
      '--hover': 'rgba(255,255,255,.055)', '--selected': 'rgba(255,255,255,.095)',
      '--line': 'rgba(255,255,255,.08)', '--line-strong': 'rgba(255,255,255,.13)',
      '--text': '#f1f3f7', '--sub': '#b6bcc8', '--muted': '#868d9c',
      '--bubble': '#23262d', '--code-bg': '#121418',
      '--ok': '#6bc484', '--warn': '#e5bc69', '--err': '#e66e77',
      '--shadow': '0 12px 34px rgba(0,0,0,.34)',
      '--card-shadow': '0 6px 18px rgba(0,0,0,.22), inset 0 1px 0 rgba(255,255,255,.06)',
      '--backdrop': 'rgba(0,0,0,.58)',
    },
  },
  claude: {
    name: 'Warm Studio',
    vars: {
      '--titlebar': '#1c1b18', '--sidebar': '#1c1b18', '--canvas': '#24231f', '--surface': '#2d2b26', '--raised': '#34322c',
      '--card-bg': '#2f2d27', '--card-highlight': 'rgba(255,248,235,.06)',
      '--hover': 'rgba(255,248,235,.05)', '--selected': 'rgba(255,248,235,.095)',
      '--line': 'rgba(255,248,235,.085)', '--line-strong': 'rgba(255,248,235,.14)',
      '--text': '#f0eee8', '--sub': '#bcb8ae', '--muted': '#918d84',
      '--bubble': '#302e28', '--code-bg': '#191815',
      '--ok': '#7ec28b', '--warn': '#e4be73', '--err': '#e07272',
      '--shadow': '0 12px 34px rgba(0,0,0,.3)',
      '--card-shadow': '0 6px 18px rgba(0,0,0,.2), inset 0 1px 0 rgba(255,248,235,.06)',
      '--backdrop': 'rgba(12,11,9,.6)',
    },
  },
  linear: {
    name: 'Midnight Slate',
    vars: {
      '--titlebar': '#14161b', '--sidebar': '#14161b', '--canvas': '#1a1d24', '--surface': '#222630', '--raised': '#282d39',
      '--card-bg': '#232834', '--card-highlight': 'rgba(220,232,255,.07)',
      '--hover': 'rgba(220,232,255,.055)', '--selected': 'rgba(110,165,255,.14)',
      '--line': 'rgba(220,232,255,.08)', '--line-strong': 'rgba(220,232,255,.14)',
      '--text': '#eef1f8', '--sub': '#aeb6c8', '--muted': '#7f899e',
      '--bubble': '#242936', '--code-bg': '#12141a',
      '--ok': '#72c88d', '--warn': '#e7c172', '--err': '#e87481',
      '--shadow': '0 14px 36px rgba(0,0,0,.4)',
      '--card-shadow': '0 6px 20px rgba(0,0,0,.26), inset 0 1px 0 rgba(220,232,255,.07)',
      '--backdrop': 'rgba(7,9,14,.62)',
    },
  },
  t3black: {
    name: 'Pure Black',
    vars: {
      '--titlebar': '#000000', '--sidebar': '#000000', '--canvas': '#0a0a0b', '--surface': '#131315', '--raised': '#1a1a1d',
      '--card-bg': '#151518', '--card-highlight': 'rgba(255,255,255,.06)',
      '--hover': 'rgba(255,255,255,.06)', '--selected': 'rgba(255,255,255,.11)',
      '--line': 'rgba(255,255,255,.09)', '--line-strong': 'rgba(255,255,255,.15)',
      '--text': '#f5f5f7', '--sub': '#b4b4bc', '--muted': '#888892',
      '--bubble': '#17171a', '--code-bg': '#060607',
      '--ok': '#6bc484', '--warn': '#e8bd68', '--err': '#ea6c75',
      '--shadow': '0 14px 38px rgba(0,0,0,.6)',
      '--card-shadow': '0 6px 20px rgba(0,0,0,.4), inset 0 1px 0 rgba(255,255,255,.06)',
      '--backdrop': 'rgba(0,0,0,.72)',
    },
  },
  paper: {
    name: 'Warm Paper',
    vars: {
      '--titlebar': '#f1efe9', '--sidebar': '#f1efe9', '--canvas': '#f9f8f5', '--surface': '#ffffff', '--raised': '#ffffff',
      '--card-bg': '#ffffff', '--card-highlight': 'rgba(255,255,255,.9)',
      '--hover': 'rgba(28,25,20,.05)', '--selected': 'rgba(28,25,20,.085)',
      '--line': 'rgba(28,25,20,.09)', '--line-strong': 'rgba(28,25,20,.15)',
      '--text': '#1c1b18', '--sub': '#57534a', '--muted': '#7d786d',
      '--bubble': '#efede6', '--code-bg': '#f2f0e9',
      '--ok': '#257a4f', '--warn': '#b47418', '--err': '#c53030',
      '--shadow': '0 10px 28px rgba(28,25,20,.08)',
      '--card-shadow': '0 3px 12px rgba(28,25,20,.06), inset 0 1px 0 rgba(255,255,255,.9)',
      '--backdrop': 'rgba(28,25,20,.32)',
    },
  },
  cleanLight: {
    name: 'Clean Light',
    vars: {
      '--titlebar': '#f4f5f7', '--sidebar': '#f4f5f7', '--canvas': '#ffffff', '--surface': '#f8f9fb', '--raised': '#ffffff',
      '--card-bg': '#ffffff', '--card-highlight': 'rgba(255,255,255,.9)',
      '--hover': 'rgba(15,23,42,.05)', '--selected': 'rgba(15,23,42,.08)',
      '--line': 'rgba(15,23,42,.09)', '--line-strong': 'rgba(15,23,42,.14)',
      '--text': '#111827', '--sub': '#4b5563', '--muted': '#6b7280',
      '--bubble': '#f1f3f6', '--code-bg': '#f6f7f9',
      '--ok': '#16803c', '--warn': '#b45309', '--err': '#dc2626',
      '--shadow': '0 10px 28px rgba(15,23,42,.08)',
      '--card-shadow': '0 3px 12px rgba(15,23,42,.06), inset 0 1px 0 rgba(255,255,255,.9)',
      '--backdrop': 'rgba(15,23,42,.28)',
    },
  },
};

const ACCENTS = {
  blue: { name: 'Blue', hex: '#4f86f7', rgb: '79,134,247', fg: '#ffffff' },
  terracotta: { name: 'Terracotta', hex: '#d97757', rgb: '217,119,87', fg: '#ffffff' },
  emerald: { name: 'Emerald', hex: '#4fb881', rgb: '79,184,129', fg: '#0c1f14' },
  violet: { name: 'Violet', hex: '#9b7cf6', rgb: '155,124,246', fg: '#ffffff' },
  mono: { name: 'Monochrome', hex: '#e5e7eb', rgb: '229,231,235', fg: '#131417' },
};

const PREVIEW_AGENTS = {
  claude: {
    name: 'Claude Agent', short: 'Claude', color: '#83c987', bg: 'rgba(217,138,100,.16)', fg: '#e69b75',
    svg: '<svg viewBox="0 0 16 16" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><line x1="8" y1="2" x2="8" y2="14"/><line x1="2" y1="8" x2="14" y2="8"/><line x1="3.8" y1="3.8" x2="12.2" y2="12.2"/><line x1="12.2" y1="3.8" x2="3.8" y2="12.2"/></svg>',
  },
  devin: {
    name: 'Devin', short: 'Devin', color: '#e07a73', bg: 'rgba(224,122,115,.16)', fg: '#eef1f6',
    svg: '<svg viewBox="0 0 16 16" style="width:1em;height:1em;display:block" fill="currentColor"><circle cx="4.5" cy="5" r="2.1"/><circle cx="11" cy="5.5" r="1.7"/><circle cx="6.5" cy="11" r="2.2"/><circle cx="11.8" cy="10.5" r="1.5"/></svg>',
  },
  antigravity: {
    name: 'Google Antigravity', short: 'Antigravity', color: '#b988e8', bg: 'rgba(130,152,240,.16)', fg: '#9ab4ff',
    svg: '<svg viewBox="0 0 16 16" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 13 L8 3 L13 13"/><path d="M5.2 9.5 Q8 7.8 10.8 9.5"/></svg>',
  },
};

const THREADS = [
  { id: 't2', project: 'storefront', mono: 'SF', monoBg: 'rgba(185,136,232,.2)', monoFg: '#cfa7f7', title: 'Checkout skeleton loading states', agent: 'claude', model: 'Opus 4.6 · High', machine: 'This Mac', time: 'Waiting', status: 'waiting', branch: 'ui/checkout', add: 48, del: 12, ctx: '64k / 1M', ctxPct: 6, sess: '89% left', sessPct: 89, shelf: 'main',
    prompt: 'Add skeleton headers while the first checkout quote loads so the price summary doesn’t jump.',
    tool: 'Ran 4 commands', toolDetail: 'pnpm test checkout-skeleton\n✓ renders loading placeholder before quote resolves',
    reply: 'Added shimmer placeholders sized to the quote summary rows so layout stays locked while prices arrive.',
    bullets: [['Zero layout shift', 'Matched skeleton line heights to final typography.']],
    code: 'export function QuoteSkeleton() { return <div className="h-[112px] animate-pulse" />; }',
  },
  { id: 't3', project: 'agentZ', mono: 'Z', monoBg: 'rgba(255,255,255,.1)', monoFg: 'var(--text)', title: 'Fix mid-turn Antigravity steering', agent: 'devin', model: 'Devin Max', machine: 'This Mac', time: '21m', status: 'idle', branch: 'fix/steering', add: 54, del: 12, ctx: '112k / 1M', ctxPct: 11, sess: '4% left', sessPct: 4, shelf: 'main',
    prompt: 'Keep synthetic YOLO mode and mid-turn prompt steering intact across agentz-server handoff.',
    tool: 'Ran 6 commands', toolDetail: 'cargo test -p agent_thread steering\nrunning 12 tests ... ok (0.41s)',
    reply: 'Tracked adopted prompts inside `wire.prompts` so a hot server handoff preserves both the active steering queue and Antigravity mode.',
    bullets: [
      ['Handoff persistence', 'Serialized pending steered prompts into the handoff snapshot before spawning the new server.'],
      ['Verified with mock_agent.py', 'All 12 steering and restart tests pass cleanly.'],
    ],
    code: 'wire.prompts.push(AdoptedPrompt::steered(prompt_id, text));',
  },
  { id: 't4', project: 'agentZ', mono: 'Z', monoBg: 'rgba(255,255,255,.1)', monoFg: 'var(--text)', title: 'Audit sidebar scroll latch on Linux', agent: 'claude', model: 'Sonnet 4.6 · Medium', machine: 'devbox1', time: '10m', status: 'idle', branch: 'fix/scroll', add: 19, del: 7, ctx: '42k / 1M', ctxPct: 4, sess: '100% left', sessPct: 100, shelf: 'main',
    prompt: 'Check why mouse wheel scroll in nested code blocks sometimes leaks into the thread list on Wayland.',
    tool: 'Ran 3 commands', toolDetail: 'ssh devbox1 "cd /root/projects/agentZ && cargo test -p gpui scroll_latch"',
    reply: 'Found the cause: Wayland discrete wheel events have no phase, so `scroll_latch` needs to hold for the 500 ms wheel transaction window.',
    bullets: [['Latch timeout', 'Applied Chromium’s 500 ms transaction timeout for phase-less Linux scroll gestures.']],
    code: 'const WHEEL_TRANSACTION_TIMEOUT: Duration = Duration::from_millis(500);',
  },
  { id: 't1', project: 'agentZ', mono: 'Z', monoBg: 'rgba(255,255,255,.1)', monoFg: 'var(--text)', title: 'Redesign Usage, Stats & theme colors', agent: 'claude', model: 'Opus 4.6 · High', machine: 'This Mac', time: 'Working', status: 'working', branch: 'main', add: 192, del: 38, ctx: '97k / 1M', ctxPct: 10, sess: '89% left', sessPct: 89, shelf: 'working',
    prompt: 'Keep the left and right panels mostly the same, update the app colors with the 6 curated surfaces + accent picker, and apply the new Usage & Stats readability redesign.',
    tool: 'Ran 6 commands', toolDetail: 'crates/app/src/theme_colors.rs         +94 -18\ncrates/app/src/usage_view/rows.rs      +68 -22\ncrates/app/src/usage_timeline.rs       +41 -11\ncrates/app/src/stats_view/chart.rs     +33 -5',
    reply: 'Kept the 3-column shell (title bar, left thread cards & shelves, right inspector with git + Context/Session gauges) and applied the new design system:',
    bullets: [
      ['Curated 6 surfaces + 5 accents', 'Every panel now uses calm luminance steps, subtle 8% hairlines, and readable secondary text without fighting 16 uneven Zed themes.'],
      ['Redesigned Usage & Stats sheet', 'Opens as a centered 1,020 px sheet with Limits | Activity & Cost tabs, elevated soft cards, 12 px 3-tier bars, and the 7-day rolling timeline.'],
      ['Same workflow & muscle memory', 'Search, Working/Archived shelves, Open in Zed, Changes vs origin/main, and bottom Context/Session gauges stay right where you expect them.'],
    ],
    code: 'pub const SHEET_MAX_WIDTH: Pixels = px(1020.);\npub const METER_HEIGHT: Pixels = px(12.);\npub const MIN_LABEL_SIZE: Pixels = px(12.5);',
  },
];

const USAGE_GROUPS = [
  {
    id: 'claude',
    pool: [
      { label: 'Session', left: 100, status: 'ok' },
      { label: 'Weekly', left: 28, status: 'ok' },
      { label: 'Weekly · Fable', left: 93, status: 'ok' },
    ],
    accounts: [
      {
        name: 'alex.work@northwind.dev', initial: 'A', bg: '#d7c38a', plan: 'Max', machine: 'This Mac',
        windows: [
          { label: 'Session', left: 100, status: 'ok', reset: '4h 59m' },
          { label: 'Weekly', left: 28, status: 'ok', reset: '1d 3h' },
          { label: 'Weekly · Fable', left: 93, status: 'ok', reset: '1d 3h' },
        ],
      },
    ],
  },
  {
    id: 'devin',
    pool: [{ label: 'Weekly · All 3 accounts', left: 2, status: 'err' }],
    accounts: [
      { name: 'work@northwind.dev', initial: 'W', bg: '#8bd09f', plan: 'Max', machine: 'This Mac', windows: [{ label: 'Weekly', left: 4, status: 'err', reset: '1d 13h', runsOut: '5h 27m' }] },
      { name: 'ops@northwind.dev', initial: 'O', bg: '#d8b099', plan: 'Max', machine: 'This Mac', windows: [{ label: 'Weekly', left: 3, status: 'err', reset: '1d 13h', runsOut: '4h 2m' }] },
      { name: 'ci-bot@northwind.dev', initial: 'C', bg: '#d8b4dd', plan: 'Max', machine: 'This Mac', windows: [{ label: 'Weekly', left: 0, status: 'out', reset: '1d 13h' }] },
    ],
  },
  {
    id: 'antigravity',
    pool: [
      { label: '5-hour · Gemini', left: 78, status: 'warn' },
      { label: 'Weekly · Gemini', left: 34, status: 'ok' },
      { label: 'Weekly · Claude & GPT', left: 50, status: 'warn' },
    ],
    accounts: [
      {
        name: 'personal@northwind.dev', initial: 'P', bg: '#b8c3d8', plan: 'AI Pro', machine: 'This Mac',
        windows: [
          { label: '5-hour · Gemini Models', left: 78, status: 'warn', reset: '4h 18m', runsOut: '2h 27m' },
          { label: 'Weekly · Gemini Models', left: 34, status: 'ok', reset: '1d 3h' },
          { label: '5-hour · Claude & GPT', left: 100, status: 'ok', reset: '5h 00m' },
          { label: 'Weekly · Claude & GPT', left: 50, status: 'warn', reset: '6d 2h', runsOut: '3d 4h' },
        ],
      },
    ],
  },
];

const TIMELINE_LANES = [
  { agent: 'claude', name: 'alex.work@northwind.dev', win: 'Weekly', left: 28, status: 'ok', reset: '1d 3h', hours: 27 },
  { agent: 'antigravity', name: 'personal@northwind.dev', win: 'Weekly · Gemini', left: 34, status: 'ok', reset: '1d 3h', hours: 27.4 },
  { agent: 'devin', name: 'work@northwind.dev', win: 'Weekly', left: 4, status: 'err', reset: '1d 13h', hours: 37 },
  { agent: 'devin', name: 'ops@northwind.dev', win: 'Weekly', left: 3, status: 'err', reset: '1d 13h', hours: 37 },
  { agent: 'devin', name: 'ci-bot@northwind.dev', win: 'Weekly', left: 0, status: 'out', reset: '1d 13h', hours: 37 },
];

const HOURS = [
  [2, 0, 0], [0, 0, 0], [26, 0, 28], [198, 54, 24], [8, 34, 166], [6, 0, 140],
  [4, 0, 132], [18, 0, 148], [46, 0, 92], [88, 0, 92], [0, 0, 0], [10, 0, 46],
  [14, 0, 84], [20, 0, 32], [4, 0, 22], [8, 0, 42], [28, 0, 0], [0, 0, 0],
  [54, 0, 24], [62, 0, 62], [34, 0, 72], [14, 0, 28], [0, 0, 0], [0, 32, 0],
];

const TOKEN_TYPES = [
  { name: 'Cache read', tokens: '1.94B', tPct: 96.5, cost: '$162.40', cPct: 55.0, color: '#6eb4f7' },
  { name: 'Input', tokens: '51.2M', tPct: 2.5, cost: '$68.90', cPct: 23.3, color: '#5ec2cc' },
  { name: 'Cache write', tokens: '8.75M', tPct: 0.4, cost: '$38.10', cPct: 12.9, color: '#e5bc69' },
  { name: 'Output', tokens: '6.71M', tPct: 0.3, cost: '$26.10', cPct: 8.8, color: '#b988e8' },
];

const BREAKDOWN_DATA = {
  Model: [
    { agent: 'devin', name: 'claude-opus-4-6', sub: 'Devin · 29 sessions', cost: '$164.20', share: 56, tokens: '1.14B', hit: '97%' },
    { agent: 'claude', name: 'claude-opus-4-6', sub: 'Claude Agent · 16 sessions', cost: '$91.40', share: 31, tokens: '642M', hit: '98%' },
    { agent: 'claude', name: 'claude-sonnet-4-6', sub: 'Claude Agent · 5 sessions', cost: '$21.40', share: 7, tokens: '170M', hit: '96%' },
    { agent: 'antigravity', name: 'gemini-3-pro', sub: 'Google Antigravity · 6 sessions', cost: '$18.50', share: 6, tokens: '58M', hit: '89%' },
  ],
  Agent: [
    { agent: 'devin', name: 'Devin', sub: '3 accounts · 29 sessions', cost: '$164.20', share: 56, tokens: '1.14B', hit: '97%' },
    { agent: 'claude', name: 'Claude Agent', sub: '1 account · 21 sessions', cost: '$112.80', share: 38, tokens: '812M', hit: '98%' },
    { agent: 'antigravity', name: 'Google Antigravity', sub: '1 account · 6 sessions', cost: '$18.50', share: 6, tokens: '58M', hit: '89%' },
  ],
  Account: [
    { agent: 'claude', name: 'alex.work@northwind.dev', sub: 'Claude Agent · Max', cost: '$112.80', share: 38, tokens: '812M', hit: '98%' },
    { agent: 'devin', name: 'work@northwind.dev', sub: 'Devin · Max', cost: '$84.10', share: 28, tokens: '588M', hit: '97%' },
    { agent: 'devin', name: 'ops@northwind.dev', sub: 'Devin · Max', cost: '$52.40', share: 18, tokens: '362M', hit: '96%' },
    { agent: 'devin', name: 'ci-bot@northwind.dev', sub: 'Devin · Max', cost: '$27.70', share: 9, tokens: '190M', hit: '97%' },
    { agent: 'antigravity', name: 'personal@northwind.dev', sub: 'Google Antigravity · AI Pro', cost: '$18.50', share: 6, tokens: '58M', hit: '89%' },
  ],
  Project: [
    { agent: 'claude', name: 'agentZ', sub: '34 sessions', cost: '$194.30', share: 66, tokens: '1.34B', hit: '98%' },
    { agent: 'devin', name: 'storefront', sub: '16 sessions', cost: '$78.20', share: 26, tokens: '520M', hit: '96%' },
    { agent: 'antigravity', name: 'Chats', sub: '6 sessions', cost: '$23.00', share: 8, tokens: '150M', hit: '91%' },
  ],
};

const state = {
  surface: 'codex',
  accent: 'blue',
  sidebarCollapsed: false,
  rightCollapsed: false,
  filter: '',
  mainView: 'agents', // 'agents' | 'workspaces'
  activeThread: 't1',
  toolExpanded: false,
  changesExpanded: false,
  showTerm: false,
  workingOpen: true,
  sheet: null, // null | 'usage' | 'settings'
  usageTab: 'limits', // 'limits' | 'stats'
  statsRange: '24h',
  statsMetric: 'tokens',
  statsBreakdown: 'Model',
  timelineZoom: 'Weekly',
};

const agentIcon = (id, size = 24) => {
  const a = PREVIEW_AGENTS[id];
  return `<span style="width:${size}px;height:${size}px;border-radius:7px;background:${a.bg};color:${a.fg};display:inline-grid;place-items:center;font-size:${Math.round(size * 0.62)}px;flex:none">${a.svg}</span>`;
};

const agentGlyphMuted = (id, size = 15) => {
  const a = PREVIEW_AGENTS[id];
  return `<span style="width:${size}px;height:${size}px;color:var(--muted);display:inline-grid;place-items:center;font-size:${size}px;flex:none">${a.svg}</span>`;
};

const avatar = (acc, size = 32) => `<span style="width:${size}px;height:${size}px;border-radius:50%;background:${acc.bg};color:#1b1f26;display:inline-grid;place-items:center;font-size:${Math.round(size * 0.45)}px;font-weight:700;flex:none">${acc.initial}</span>`;

const statusColor = (status) => (status === 'warn' ? 'var(--warn)' : status === 'err' || status === 'out' ? 'var(--err)' : 'var(--accent)');

function applyTheme() {
  const root = document.documentElement;
  const s = SURFACES[state.surface];
  for (const [k, v] of Object.entries(s.vars)) root.style.setProperty(k, v);
  const ac = ACCENTS[state.accent];
  const isLight = state.surface === 'paper' || state.surface === 'cleanLight';
  if (state.accent === 'mono' && isLight) {
    root.style.setProperty('--accent', '#1c1b18');
    root.style.setProperty('--accent-rgb', '28,27,24');
    root.style.setProperty('--accent-fg', '#ffffff');
  } else {
    root.style.setProperty('--accent', ac.hex);
    root.style.setProperty('--accent-rgb', ac.rgb);
    root.style.setProperty('--accent-fg', ac.fg);
  }
}

function renderPreviewBar() {
  document.getElementById('theme-chips').innerHTML = Object.entries(SURFACES).map(([id, s]) =>
    `<button class="preview-chip ${state.surface === id ? 'on' : ''}" data-surface="${id}">${s.name}</button>`
  ).join('');
  document.getElementById('accent-dots').innerHTML = Object.entries(ACCENTS).map(([id, a]) =>
    `<button class="swatch-dot ${state.accent === id ? 'on' : ''}" data-accent="${id}" title="${a.name}" style="background:${a.hex}"></button>`
  ).join('');
}

function renderTitleBar() {
  document.getElementById('titlebar').innerHTML = `
    <div class="lights">
      <i style="background:#ff5f56"></i><i style="background:#ffbd2e"></i><i style="background:#27c93f"></i>
    </div>
    <button class="ibtn ${state.sidebarCollapsed ? '' : 'on'}" id="btn-collapse" title="Toggle sidebar">${ic('sidebar', 'sm')}</button>
    <button class="tb-btn">${ic('projects', 'sm')}<span>All projects</span>${ic('chev-down', 'xs')}</button>
    <button class="tb-btn">${ic('layers', 'sm')}<span>Artifacts</span><span style="color:var(--muted)">4</span></button>
    <div style="flex:1"></div>
    <div class="tb-seg">
      <button class="${state.mainView === 'agents' ? 'on' : ''}" data-view="agents">Agents</button>
      <button class="${state.mainView === 'workspaces' ? 'on' : ''}" data-view="workspaces">Workspaces</button>
    </div>
  `;
}

function renderCard(t) {
  const active = state.mainView === 'agents' && state.activeThread === t.id;
  let rightStatus = `<span class="status-chip" style="color:var(--muted)">${t.time}</span>`;
  if (t.status === 'waiting') rightStatus = `<span class="status-chip" style="color:var(--warn)">● Waiting</span>`;
  else if (t.status === 'working') rightStatus = `<span class="status-chip" style="color:var(--accent)">◌ Working</span>`;
  return `<div class="tcard ${active ? 'on' : ''}" data-thread="${t.id}">
    <div class="tcard-l1">
      <span class="proj-mono" style="background:${t.monoBg};color:${t.monoFg}">${t.mono}</span>
      <span>${t.project}</span>
      ${rightStatus}
    </div>
    <div class="tcard-title">${t.title}</div>
    <div class="tcard-l3">
      ${ic('laptop', 'xs')}<span>${t.machine}</span>
      <span style="flex:1"></span>
      ${agentGlyphMuted(t.agent, 14)}
    </div>
  </div>`;
}

function renderSidebar() {
  const sb = document.getElementById('sidebar');
  sb.classList.toggle('collapsed', state.sidebarCollapsed);
  document.getElementById('btn-new').innerHTML = ic('plus', 'sm');
  document.getElementById('search-icon').innerHTML = ic('search', 'sm');

  const q = state.filter.trim().toLowerCase();
  const matches = (t) => !q || t.title.toLowerCase().includes(q) || t.project.toLowerCase().includes(q);
  const mainCards = THREADS.filter((t) => t.shelf === 'main' && matches(t));
  const workCards = THREADS.filter((t) => t.shelf === 'working' && matches(t));

  document.getElementById('sb-list').innerHTML = `
    ${mainCards.map(renderCard).join('')}
    <div style="height:18px"></div>
    <div class="shelf-head" id="btn-shelf-working"><span>Working</span><span class="rule"></span>${ic('chev-down', 'xs')}</div>
    ${state.workingOpen ? workCards.map(renderCard).join('') : ''}
    <div class="shelf-head"><span>Archived</span><span class="rule"></span><span style="font-size:12px;color:var(--muted)">28</span>${ic('chev-down', 'xs')}</div>
    <div style="display:flex;flex-direction:column;gap:1px;padding:2px 6px">
      ${[
        ['Z', 'rgba(255,255,255,.1)', 'var(--text)', 'Apply for Claude Pro OSS', '1h'],
        ['SF', 'rgba(185,136,232,.2)', '#cfa7f7', 'Browser support, LAN and Tailscale', '3h'],
        ['Z', 'rgba(255,255,255,.1)', 'var(--text)', 'Redesign Threads, Agents & Sheets', '3h'],
        ['Z', 'rgba(255,255,255,.1)', 'var(--text)', 'Themes without building the app', '22h'],
      ].map(([m, bg, fg, title, tm]) => `<div style="height:34px;padding:0 9px;border-radius:8px;display:flex;align-items:center;gap:8px;font-size:13px;color:var(--sub);cursor:pointer"><span class="proj-mono" style="background:${bg};color:${fg}">${m}</span><span style="flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${title}</span><span style="font-size:12px;color:var(--muted)">${tm}</span></div>`).join('')}
      <div style="height:32px;padding:0 10px;display:flex;align-items:center;gap:6px;font-size:12.5px;color:var(--muted)">+ Show 24 more</div>
    </div>
  `;

  document.getElementById('sb-foot').innerHTML = `
    <button class="ibtn ${state.sheet === 'settings' ? 'on' : ''}" data-nav="settings" title="Settings">${ic('settings', 'sm')}</button>
    <button class="ibtn ${state.sheet === 'usage' && state.usageTab === 'limits' ? 'on' : ''}" data-open-usage="limits" title="Usage (Limits)">${ic('gauge', 'sm')}</button>
    <button class="ibtn ${state.sheet === 'usage' && state.usageTab === 'stats' ? 'on' : ''}" data-open-usage="stats" title="Stats (Activity & Cost)">${ic('chart', 'sm')}</button>
  `;
}

function renderRightPanel() {
  const rp = document.getElementById('right-panel');
  rp.classList.toggle('collapsed', state.rightCollapsed || state.mainView === 'workspaces');
  const t = THREADS.find((x) => x.id === state.activeThread) || THREADS[3];
  rp.innerHTML = `
    <div class="rp-sec">
      <button class="rp-row">${ic('laptop', 'sm')}<span>${t.machine}</span><span class="r">${ic('folder', 'sm')}</span></button>
      <div style="padding:6px 10px 8px;display:flex;flex-direction:column;gap:8px;font-size:12px;color:var(--muted)">
        <div style="display:grid;grid-template-columns:54px 1fr 94px;align-items:center;gap:8px"><span>CPU</span><div class="rp-track"><span class="rp-fill" style="width:20%;background:var(--sub)"></span></div><span style="text-align:right;color:var(--sub)">20%</span></div>
        <div style="display:grid;grid-template-columns:54px 1fr 94px;align-items:center;gap:8px"><span>Memory</span><div class="rp-track"><span class="rp-fill" style="width:82%;background:var(--sub)"></span></div><span style="text-align:right;color:var(--sub)">13.1 / 16 GB</span></div>
        <div style="display:grid;grid-template-columns:54px 1fr 94px;align-items:center;gap:8px"><span>Disk</span><div class="rp-track"><span class="rp-fill" style="width:93%;background:var(--warn)"></span></div><span style="text-align:right;color:var(--warn)">212 / 228 GB</span></div>
      </div>
    </div>
    <div class="rp-sec">
      <button class="rp-row">${ic('branch', 'sm')}<span>${t.branch}</span><span class="r">${ic('chev-down', 'xs')}</span></button>
      <button class="rp-row">${ic('commit', 'sm')}<span>Commit</span><span class="r">${ic('chev-down', 'xs')}</span></button>
      <button class="rp-row ${state.changesExpanded ? 'on' : ''}" id="btn-changes">
        ${ic('diffBox', 'sm')}<span>Changes vs origin/main</span>
        <span class="r"><span style="color:var(--ok);font-weight:600">+${t.add}</span><span style="color:var(--err);font-weight:600">-${t.del}</span></span>
      </button>
      ${state.changesExpanded ? `<div class="rp-diff-list">
        <div class="rp-diff-file"><span>theme_colors.rs</span><span><b style="color:var(--ok)">+94</b> <b style="color:var(--err)">-18</b></span></div>
        <div class="rp-diff-file"><span>usage_view/rows.rs</span><span><b style="color:var(--ok)">+68</b> <b style="color:var(--err)">-22</b></span></div>
        <div class="rp-diff-file"><span>stats_view/chart.rs</span><span><b style="color:var(--ok)">+30</b> <b style="color:var(--err)">-5</b></span></div>
      </div>` : ''}
    </div>
    <div class="rp-foot">
      <div class="rp-gauge" data-open-usage="limits" title="Click to open Usage & Stats">
        <span>5-hour</span>
        <div class="rp-track"><span class="rp-fill" style="width:${t.sessPct}%;background:${t.sessPct <= 10 ? 'var(--err)' : 'var(--ok)'}"></span></div>
        <span style="text-align:right;color:${t.sessPct <= 10 ? 'var(--err)' : 'var(--text)'};font-weight:500">${t.sess}</span>
      </div>
      <div class="rp-gauge" title="Context fill">
        <span>Context</span>
        <div class="rp-track"><span class="rp-fill" style="width:${t.ctxPct}%;background:var(--accent)"></span></div>
        <span style="text-align:right;color:var(--text);font-weight:500">${t.ctx}</span>
      </div>
    </div>
  `;
}

function renderMain() {
  const main = document.getElementById('main-pane');
  if (state.mainView === 'workspaces') {
    main.innerHTML = `
      <div class="pane-head">
        <span class="pane-crumb"><b>Workspaces</b><span style="color:var(--muted)">/ agentZ · 2 panes</span></span>
      </div>
      <div class="ws-grid">
        <div class="ws-pane">
          <div class="ws-pane-head">${agentIcon('claude', 18)}<b style="color:var(--text)">claude</b><span>~/projects/agentZ</span><span style="flex:1"></span><span style="color:var(--ok)">● idle</span></div>
          <div class="ws-term"><span style="color:var(--muted)">❯</span> cargo test -p app usage_view<br>running 14 tests<br><span style="color:var(--ok)">test usage_view::tests::pooled_limits ... ok</span><br><span style="color:var(--ok)">test usage_view::tests::timeline_rolling_window ... ok</span><br><span style="color:var(--ok)">test result: ok. 14 passed; 0 failed</span></div>
        </div>
        <div class="ws-pane">
          <div class="ws-pane-head">${ic('terminal', 'xs')}<b style="color:var(--text)">zsh</b><span>~/projects/agentZ</span><span style="flex:1"></span><span style="color:var(--muted)">git status</span></div>
          <div class="ws-term"><span style="color:var(--muted)">❯</span> git status -s<br><span style="color:var(--warn)"> M</span> crates/app/src/theme_colors.rs<br><span style="color:var(--warn)"> M</span> crates/app/src/usage_view/rows.rs<br><span style="color:var(--warn)"> M</span> crates/app/src/stats_view/chart.rs<br><br><span style="color:var(--muted)">❯</span> <span style="display:inline-block;width:8px;height:15px;background:var(--accent);vertical-align:-2px"></span></div>
        </div>
      </div>`;
    return;
  }

  const t = THREADS.find((x) => x.id === state.activeThread) || THREADS[3];
  main.innerHTML = `
    <div class="pane-head">
      <div class="pane-crumb">
        <span class="proj-mono" style="background:${t.monoBg};color:${t.monoFg}">${t.mono}</span>
        <span>${t.project}</span>
        <span style="color:var(--muted)">/</span>
        <b>${t.title}</b>
        <span style="color:var(--muted)">${ic('chev-down', 'xs')}</span>
      </div>
      <div style="flex:1"></div>
      <button class="ibtn ${state.rightCollapsed ? '' : 'on'}" id="btn-right" title="Toggle right panel">${ic('panelRight', 'sm')}</button>
      <button class="ibtn ${state.showTerm ? 'on' : ''}" id="btn-term" title="Toggle terminal drawer">${ic('panelBottom', 'sm')}</button>
    </div>
    <div class="thread-scroll scroll-y">
      <div class="measure">
        <div class="user-row"><div class="user-bubble">${t.prompt}</div></div>
        <div class="assistant-turn">
          <button class="tool-line" id="btn-tool">
            ${ic('cmd', 'xs')}
            <span>${t.tool}</span>
            <span style="opacity:.7">${ic('chev-down', 'xs')}</span>
          </button>
          ${state.toolExpanded ? `<div class="tool-body">${t.toolDetail.replace(/\n/g, '<br>')}</div>` : ''}
          <div class="prose">
            <p>${t.reply}</p>
            <ul style="margin-top:12px">${t.bullets.map(([h, d]) => `<li><b>${h}</b> — ${d}</li>`).join('')}</ul>
          </div>
          <div class="code-block">${t.code.replace(/\n/g, '<br>')}</div>
        </div>
      </div>
    </div>
    ${state.showTerm ? `<div class="term-drawer">
      <div class="ws-pane-head">${ic('terminal', 'xs')}<b style="color:var(--text)">Terminal</b><span>${t.project} (${t.branch})</span><span style="flex:1"></span><button class="ibtn" id="btn-close-term">${ic('x', 'xs')}</button></div>
      <div class="ws-term"><span style="color:var(--muted)">❯</span> cargo check -p app<br><span style="color:var(--ok)">    Finished</span> \`dev\` profile in 1.84s</div>
    </div>` : ''}
    <div class="composer-zone">
      <div class="composer">
        <textarea rows="2" placeholder="Message the agent…"></textarea>
        <div class="composer-foot">
          <button class="ibtn" title="Attach">${ic('plus', 'sm')}</button>
          <button class="c-pill">${agentIcon(t.agent, 18)}<span>${PREVIEW_AGENTS[t.agent].name}</span>${ic('chev-down', 'xs')}</button>
          <div style="flex:1"></div>
          <button class="c-pill">${t.model} ${ic('chev-down', 'xs')}</button>
          <button class="c-pill">Bypass permissions ${ic('chev-down', 'xs')}</button>
          <button class="send-btn" title="Send">${ic('send', 'sm')}</button>
        </div>
      </div>
    </div>`;
}

function renderUsageLimits() {
  const days = ['Wed 9', 'Thu 10', 'Fri 11', 'Sat 12', 'Sun 13', 'Mon 14', 'Tue 15', 'Wed 16', 'Thu 17'];
  const nowPct = (2.92 / 9) * 100;

  const cards = USAGE_GROUPS.map((g) => `<div class="soft-card" style="overflow:hidden">
    <div style="padding:16px 20px;border-bottom:1px solid var(--line);display:flex;align-items:center;gap:14px;background:rgba(255,255,255,.018)">
      ${agentIcon(g.id, 28)}
      <div>
        <div style="font-size:16.5px;font-weight:700;color:var(--text)">${PREVIEW_AGENTS[g.id].name}</div>
        <div style="font-size:13px;color:var(--muted)">${g.accounts.length} account${g.accounts.length > 1 ? 's' : ''} · This Mac</div>
      </div>
      <div style="flex:1"></div>
      <div style="display:flex;gap:24px;align-items:baseline">
        ${g.pool.map((p) => `<div style="text-align:right">
          <div style="font-size:28px;font-weight:700;line-height:1.05;letter-spacing:-0.02em;color:${p.status === 'ok' ? 'var(--text)' : statusColor(p.status)}">${p.left}%</div>
          <div style="font-size:12.5px;color:var(--muted);margin-top:3px">${p.label}</div>
        </div>`).join('')}
      </div>
    </div>
    <div style="padding:16px 20px;display:flex;flex-direction:column;gap:14px">
      ${g.accounts.map((acc, idx) => `<div style="${idx ? 'padding-top:14px;border-top:1px solid var(--line);' : ''}display:flex;align-items:center;gap:20px">
        <div style="width:248px;flex:none;display:flex;align-items:center;gap:11px;min-width:0">
          ${avatar(acc, 34)}
          <div style="min-width:0">
            <div style="font-size:14.5px;font-weight:600;color:var(--text);overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${acc.name}</div>
            <div style="font-size:12.5px;color:var(--muted);margin-top:2px">${acc.plan} · ${acc.machine}</div>
          </div>
        </div>
        <div style="flex:1;display:grid;grid-template-columns:repeat(${acc.windows.length === 4 ? 2 : acc.windows.length}, 1fr);gap:12px">
          ${acc.windows.map((w) => {
            const col = statusColor(w.status);
            return `<div style="background:var(--canvas);border:1px solid var(--line);border-radius:11px;padding:12px 14px">
              <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:9px">
                <span style="font-size:13.5px;font-weight:500;color:var(--sub)">${w.label}</span>
                ${w.status === 'out'
                  ? `<span class="status-pill" style="color:var(--err);background:rgba(230,110,119,.15)">Used up</span>`
                  : `<span style="font-size:16px;font-weight:700;color:${w.status === 'ok' ? 'var(--text)' : col}">${w.left}% left</span>`}
              </div>
              <div class="bar-track"><span class="bar-fill" style="width:${w.left}%;background:${col}"></span></div>
              <div style="display:flex;justify-content:space-between;margin-top:8px;font-size:12.5px">
                <span style="color:${w.runsOut ? col : 'var(--muted)'};font-weight:${w.runsOut ? 600 : 400}">${w.runsOut ? `Runs out in ${w.runsOut}` : w.status === 'out' ? 'Empty until reset' : 'On pace'}</span>
                <span style="color:var(--muted)">↻ ${w.reset}</span>
              </div>
            </div>`;
          }).join('')}
        </div>
      </div>`).join('')}
    </div>
  </div>`).join('');

  const timeline = `<div class="soft-card" style="overflow:hidden">
    <div style="padding:16px 20px;border-bottom:1px solid var(--line);display:flex;align-items:center;justify-content:space-between">
      <div>
        <div style="font-size:16.5px;font-weight:700">Limit windows</div>
        <div style="font-size:13px;color:var(--muted);margin-top:2px">Dec 9 – Dec 17 · 7-day rolling view · bars filled with what’s left</div>
      </div>
      <div class="seg">
        ${['Weekly', '5-hour'].map((z) => `<button class="${state.timelineZoom === z ? 'on' : ''}" data-zoom="${z}">${z}</button>`).join('')}
      </div>
    </div>
    <div style="display:grid;grid-template-columns:250px 1fr;padding:10px 0;border-bottom:1px solid var(--line);font-size:12.5px;color:var(--muted)">
      <div style="padding-left:20px;font-weight:600">Account</div>
      <div style="display:grid;grid-template-columns:repeat(9,1fr);text-align:center">${days.map((d, i) => `<span style="${i === 2 ? 'color:var(--accent);font-weight:700' : ''}">${d}</span>`).join('')}</div>
    </div>
    ${TIMELINE_LANES.map((a, idx) => {
      const endPct = ((3 + a.hours / 24) / 9) * 100;
      const col = statusColor(a.status);
      return `<div style="display:grid;grid-template-columns:250px 1fr;align-items:center;height:56px;${idx ? 'border-top:1px solid var(--line);' : ''}">
        <div style="padding:0 14px 0 20px;display:flex;align-items:center;gap:10px;min-width:0">
          ${agentIcon(a.agent, 22)}
          <div style="min-width:0"><div style="font-size:13.5px;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${a.name}</div><div style="font-size:12px;color:var(--muted)">${a.win}</div></div>
        </div>
        <div style="position:relative;height:100%">
          <span style="position:absolute;left:${nowPct.toFixed(1)}%;top:0;bottom:0;width:1.5px;background:rgba(var(--accent-rgb),.5);z-index:2"></span>
          <div style="position:absolute;left:0;top:15px;width:${endPct.toFixed(1)}%;height:26px;border-radius:0 8px 8px 0;background:rgba(255,255,255,.05);border:1.5px solid ${col};border-left:none;overflow:hidden">
            ${a.left > 0 ? `<div style="height:100%;width:${a.left}%;background:${col};opacity:.34"></div>` : ''}
          </div>
          <span style="position:absolute;left:${(endPct + 1.5).toFixed(1)}%;top:19px;font-size:13px;font-weight:600;color:${a.status === 'ok' ? 'var(--text)' : col};white-space:nowrap">${a.status === 'out' ? 'Used up' : `${a.left}% left`} <span style="color:var(--muted);font-weight:400">· resets ${a.reset}</span></span>
        </div>
      </div>`;
    }).join('')}
  </div>`;

  return cards + timeline;
}

function renderUsageStats() {
  const isCost = state.statsMetric === 'cost';
  const mult = { '24h': 1, '7d': 5.4, '30d': 18.2, '90d': 42 }[state.statsRange];
  const costStr = `$${(295.5 * mult).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
  const tokStr = mult === 1 ? '2.01B' : `${(2.01 * mult).toFixed(1)}B`;
  const sessStr = String(Math.round(56 * mult));
  const saveStr = `$${(2942.35 * mult).toLocaleString('en-US', { minimumFractionDigits: 0, maximumFractionDigits: 0 })}`;

  const w = 900, h = 240, padL = 50, padR = 14, padT = 18, padB = 28, peak = 300;
  const pw = w - padL - padR, ph = h - padT - padB, step = pw / 24, bw = Math.max(10, step - 7);
  const cols = [PREVIEW_AGENTS.claude.color, PREVIEW_AGENTS.antigravity.color, PREVIEW_AGENTS.devin.color];
  const grid = [0, 100, 200, 300].map((v) => {
    const y = padT + ph - (v / peak) * ph;
    const lbl = v === 0 ? '0' : isCost ? `$${Math.round(v * 0.15)}` : `${v}M`;
    return `<line x1="${padL}" y1="${y}" x2="${w - padR}" y2="${y}" stroke="${v ? 'var(--line)' : 'var(--line-strong)'}" ${v ? 'stroke-dasharray="4 4"' : ''}/><text x="${padL - 10}" y="${y + 4}" text-anchor="end" fill="var(--muted)" font-size="12.5" font-weight="500">${lbl}</text>`;
  }).join('');
  const bars = HOURS.map((parts, i) => {
    const x = padL + i * step + (step - bw) / 2;
    let y = padT + ph;
    const act = parts.map((val, idx) => ({ val, idx })).filter((p) => p.val > 0);
    return act.map((p, pos) => {
      const sh = Math.max(2, (p.val / peak) * ph);
      y -= sh;
      if (pos === act.length - 1 && sh > 4) {
        const r = 3.5;
        return `<path d="M${x},${y + sh} L${x},${y + r} Q${x},${y} ${x + r},${y} L${x + bw - r},${y} Q${x + bw},${y} ${x + bw},${y + r} L${x + bw},${y + sh} Z" fill="${cols[p.idx]}" opacity=".92"/>`;
      }
      return `<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${bw.toFixed(1)}" height="${sh.toFixed(1)}" fill="${cols[p.idx]}" opacity=".92"/>`;
    }).join('');
  }).join('');
  const xTicks = [0, 4, 8, 12, 16, 20, 23].map((hr) => `<text x="${(padL + hr * step + step / 2).toFixed(1)}" y="${h - 6}" text-anchor="middle" fill="var(--muted)" font-size="12.5" font-weight="500">${String(hr).padStart(2, '0')}:00</text>`).join('');

  const rows = BREAKDOWN_DATA[state.statsBreakdown] || BREAKDOWN_DATA.Model;

  return `
    <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap">
      <div class="seg">${['24h', '7d', '30d', '90d'].map((r) => `<button class="${state.statsRange === r ? 'on' : ''}" data-range="${r}">${r}</button>`).join('')}</div>
      <div class="seg">${[['cost', 'Cost'], ['tokens', 'Tokens']].map(([k, l]) => `<button class="${state.statsMetric === k ? 'on' : ''}" data-metric="${k}">${l}</button>`).join('')}</div>
    </div>
    <div style="display:grid;grid-template-columns:1.5fr repeat(4, 1fr);gap:14px">
      <div class="soft-card" style="padding:18px 20px;background:linear-gradient(135deg, rgba(var(--accent-rgb),.16), var(--card-bg));border-color:rgba(var(--accent-rgb),.36)">
        <div style="font-size:13px;font-weight:600;color:var(--accent)">${isCost ? 'Estimated cost' : 'Tokens processed'}</div>
        <div style="font-size:34px;font-weight:700;line-height:1.15;margin:6px 0 4px;letter-spacing:-0.02em">${isCost ? costStr : tokStr}</div>
        <div style="font-size:13px;color:var(--sub)">${isCost ? `${tokStr} tokens · API rates` : `≈ ${costStr} API estimate`}</div>
      </div>
      ${[
        [isCost ? 'Tokens' : 'Cost (API est.)', isCost ? tokStr : costStr, isCost ? 'All models' : 'Published rates', 'var(--text)'],
        ['Sessions', sessStr, '3 agents active', 'var(--text)'],
        ['Cache hit', '97%', '1.94B cached', 'var(--ok)'],
        ['Cache savings', saveStr, 'vs uncached input', 'var(--ok)'],
      ].map(([l, v, s, c]) => `<div class="soft-card" style="padding:18px 18px">
        <div style="font-size:13px;color:var(--muted);font-weight:500">${l}</div>
        <div style="font-size:26px;font-weight:700;line-height:1.2;margin:6px 0 4px;color:${c}">${v}</div>
        <div style="font-size:12.5px;color:var(--muted)">${s}</div>
      </div>`).join('')}
    </div>
    <div class="soft-card" style="padding:20px 22px">
      <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:12px">
        <span style="font-size:16.5px;font-weight:700">${state.statsRange === '24h' ? 'Hourly' : 'Daily'} ${isCost ? 'cost' : 'tokens'}</span>
        <div style="display:flex;gap:16px;font-size:13px;color:var(--sub)">
          <span style="display:inline-flex;align-items:center;gap:6px"><i style="width:9px;height:9px;border-radius:50%;background:${PREVIEW_AGENTS.devin.color};display:inline-block"></i>Devin <b style="color:var(--text)">1.14B</b></span>
          <span style="display:inline-flex;align-items:center;gap:6px"><i style="width:9px;height:9px;border-radius:50%;background:${PREVIEW_AGENTS.claude.color};display:inline-block"></i>Claude <b style="color:var(--text)">812M</b></span>
          <span style="display:inline-flex;align-items:center;gap:6px"><i style="width:9px;height:9px;border-radius:50%;background:${PREVIEW_AGENTS.antigravity.color};display:inline-block"></i>Antigravity <b style="color:var(--text)">58M</b></span>
        </div>
      </div>
      <svg viewBox="0 0 ${w} ${h}" style="width:100%;height:auto;display:block">${grid}${bars}${xTicks}</svg>
    </div>
    <div class="soft-card" style="padding:20px 22px">
      <div style="font-size:16.5px;font-weight:700;margin-bottom:14px">${isCost ? 'Cost' : 'Tokens'} by type</div>
      <div style="height:14px;border-radius:999px;overflow:hidden;display:flex;gap:3px;margin-bottom:16px">
        ${TOKEN_TYPES.map((t) => `<span style="width:${Math.max(isCost ? t.cPct : t.tPct, 1.8)}%;background:${t.color};border-radius:3px"></span>`).join('')}
      </div>
      <div style="display:grid;grid-template-columns:repeat(4,1fr);gap:12px">
        ${TOKEN_TYPES.map((t) => `<div style="background:var(--canvas);border:1px solid var(--line);border-radius:11px;padding:12px 14px">
          <div style="display:flex;align-items:center;gap:7px;font-size:13px;color:var(--sub)"><i style="width:10px;height:10px;border-radius:3px;background:${t.color};display:inline-block"></i>${t.name}</div>
          <div style="font-size:20px;font-weight:700;margin-top:6px">${isCost ? t.cost : t.tokens}</div>
          <div style="font-size:12.5px;color:var(--muted);margin-top:2px">${isCost ? t.cPct : t.tPct}% of total</div>
        </div>`).join('')}
      </div>
    </div>
    <div class="soft-card" style="overflow:hidden">
      <div style="padding:16px 20px;border-bottom:1px solid var(--line);display:flex;align-items:center;justify-content:space-between">
        <span style="font-size:16.5px;font-weight:700">Breakdown</span>
        <div class="seg">${['Model', 'Agent', 'Account', 'Project'].map((b) => `<button class="${state.statsBreakdown === b ? 'on' : ''}" data-bd="${b}">${b}</button>`).join('')}</div>
      </div>
      <div style="display:grid;grid-template-columns:36px 1fr 190px 105px 95px 86px;padding:11px 20px;font-size:12.5px;font-weight:600;color:var(--muted);border-bottom:1px solid var(--line)">
        <span>#</span><span>${state.statsBreakdown}</span><span>Share</span><span style="text-align:right">Cost</span><span style="text-align:right">Tokens</span><span style="text-align:right">Cache hit</span>
      </div>
      ${rows.map((r, i) => `<div style="display:grid;grid-template-columns:36px 1fr 190px 105px 95px 86px;align-items:center;height:52px;padding:0 20px;${i ? 'border-top:1px solid var(--line);' : ''}font-size:14.5px">
        <span style="color:var(--muted);font-size:13px">${i + 1}</span>
        <span style="display:flex;align-items:center;gap:10px;min-width:0">${agentIcon(r.agent, 22)}<b style="font-weight:600;color:var(--text)">${r.name}</b><span style="font-size:13px;color:var(--muted)">${r.sub}</span></span>
        <span style="display:flex;align-items:center;gap:10px;padding-right:16px"><div class="bar-track" style="height:9px"><span class="bar-fill" style="width:${r.share}%;background:${PREVIEW_AGENTS[r.agent].color}"></span></div><span style="width:36px;text-align:right;font-size:13px;color:var(--sub)">${r.share}%</span></span>
        <span style="text-align:right;font-weight:700">${r.cost}</span>
        <span style="text-align:right;color:var(--sub)">${r.tokens}</span>
        <span style="text-align:right;color:var(--ok);font-weight:600">${r.hit}</span>
      </div>`).join('')}
    </div>`;
}

function renderSheet() {
  const backdrop = document.getElementById('sheet-backdrop');
  const sheet = document.getElementById('sheet');
  if (!state.sheet) {
    backdrop.classList.add('hidden');
    return;
  }
  backdrop.classList.remove('hidden');

  if (state.sheet === 'usage') {
    sheet.innerHTML = `
      <div class="sheet-head">
        <span style="font-size:17px;font-weight:700">Usage &amp; Stats</span>
        <span class="pill">All machines ${ic('chev-down', 'xs')}</span>
        <div style="flex:1"></div>
        <div class="seg">
          <button class="${state.usageTab === 'limits' ? 'on' : ''}" data-utab="limits">Limits</button>
          <button class="${state.usageTab === 'stats' ? 'on' : ''}" data-utab="stats">Activity &amp; Cost</button>
        </div>
        <button class="ibtn" title="Refresh">${ic('refresh', 'sm')}</button>
        <button class="ibtn" id="btn-close-sheet" title="Close (Esc)">${ic('x', 'sm')}</button>
      </div>
      <div class="sheet-body scroll-y">
        <div class="sheet-inner">
          ${state.usageTab === 'limits' ? renderUsageLimits() : renderUsageStats()}
        </div>
      </div>`;
  } else if (state.sheet === 'settings') {
    sheet.innerHTML = `
      <div class="sheet-head">
        <span style="font-size:17px;font-weight:700">Settings</span>
        <span class="pill">Appearance</span>
        <div style="flex:1"></div>
        <button class="ibtn" id="btn-close-sheet" title="Close (Esc)">${ic('x', 'sm')}</button>
      </div>
      <div class="sheet-body scroll-y">
        <div class="sheet-inner" style="max-width:780px">
          <div class="soft-card" style="padding:22px 24px">
            <div style="font-size:16.5px;font-weight:700;margin-bottom:4px">Surface theme</div>
            <div style="font-size:13.5px;color:var(--muted);margin-bottom:16px">Six hand-tuned themes with guaranteed readability across the sidebar, threads, inspector, and charts.</div>
            <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:12px">
              ${Object.entries(SURFACES).map(([id, s]) => `<button data-surface="${id}" style="text-align:left;padding:14px;border-radius:12px;background:${s.vars['--canvas']};border:2px solid ${state.surface === id ? 'var(--accent)' : s.vars['--line-strong']};display:flex;flex-direction:column;gap:10px">
                <div style="display:flex;gap:6px">
                  <span style="width:16px;height:16px;border-radius:4px;background:${s.vars['--sidebar']};border:1px solid ${s.vars['--line-strong']}"></span>
                  <span style="width:16px;height:16px;border-radius:4px;background:${s.vars['--card-bg']};border:1px solid ${s.vars['--line-strong']}"></span>
                  <span style="width:16px;height:16px;border-radius:4px;background:var(--accent)"></span>
                </div>
                <div style="font-size:14px;font-weight:600;color:${s.vars['--text']}">${s.name}</div>
              </button>`).join('')}
            </div>
          </div>
          <div class="soft-card" style="padding:22px 24px">
            <div style="font-size:16.5px;font-weight:700;margin-bottom:4px">Accent color</div>
            <div style="font-size:13.5px;color:var(--muted);margin-bottom:16px">Personalize active indicators, Send button, and highlights without breaking surface contrast.</div>
            <div style="display:flex;gap:10px;flex-wrap:wrap">
              ${Object.entries(ACCENTS).map(([id, a]) => `<button data-accent="${id}" style="display:inline-flex;align-items:center;gap:8px;padding:8px 14px;border-radius:999px;background:${state.accent === id ? 'rgba(var(--accent-rgb),.18)' : 'var(--canvas)'};border:1.5px solid ${state.accent === id ? 'var(--accent)' : 'var(--line-strong)'};font-size:13.5px;font-weight:500;color:var(--text)"><span style="width:12px;height:12px;border-radius:50%;background:${a.hex}"></span>${a.name}</button>`).join('')}
            </div>
          </div>
        </div>
      </div>`;
  }
}

function renderAll() {
  applyTheme();
  renderPreviewBar();
  renderTitleBar();
  renderSidebar();
  renderMain();
  renderRightPanel();
  renderSheet();
}

document.addEventListener('click', (e) => {
  const el = e.target.closest('[data-surface],[data-accent],[data-thread],[data-view],[data-nav],[data-open-usage],[data-utab],[data-range],[data-metric],[data-bd],[data-zoom],#btn-collapse,#btn-right,#btn-tool,#btn-changes,#btn-term,#btn-close-term,#btn-shelf-working,#btn-close-sheet');
  if (!el) {
    if (e.target.id === 'sheet-backdrop') { state.sheet = null; renderAll(); }
    return;
  }
  if (el.dataset.surface) state.surface = el.dataset.surface;
  else if (el.dataset.accent) state.accent = el.dataset.accent;
  else if (el.dataset.thread) { state.activeThread = el.dataset.thread; state.mainView = 'agents'; state.sheet = null; }
  else if (el.dataset.view) { state.mainView = el.dataset.view; state.sheet = null; }
  else if (el.dataset.openUsage) { state.sheet = 'usage'; state.usageTab = el.dataset.openUsage; }
  else if (el.dataset.nav === 'settings') { state.sheet = 'settings'; }
  else if (el.dataset.utab) state.usageTab = el.dataset.utab;
  else if (el.dataset.range) state.statsRange = el.dataset.range;
  else if (el.dataset.metric) state.statsMetric = el.dataset.metric;
  else if (el.dataset.bd) state.statsBreakdown = el.dataset.bd;
  else if (el.dataset.zoom) state.timelineZoom = el.dataset.zoom;
  else if (el.id === 'btn-collapse') state.sidebarCollapsed = !state.sidebarCollapsed;
  else if (el.id === 'btn-right') state.rightCollapsed = !state.rightCollapsed;
  else if (el.id === 'btn-tool') state.toolExpanded = !state.toolExpanded;
  else if (el.id === 'btn-changes') state.changesExpanded = !state.changesExpanded;
  else if (el.id === 'btn-term' || el.id === 'btn-close-term') state.showTerm = !state.showTerm;
  else if (el.id === 'btn-shelf-working') state.workingOpen = !state.workingOpen;
  else if (el.id === 'btn-close-sheet') state.sheet = null;
  renderAll();
});

document.getElementById('thread-filter').addEventListener('input', (e) => {
  state.filter = e.target.value;
  renderSidebar();
});

document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && state.sheet) {
    state.sheet = null;
    renderAll();
  }
});

renderAll();
