// Usage & Stats (Readability round): shared icons, demo data mirroring the user's real
// workload shape (made-up emails), and clean typographic/chart primitives.
// Loaded after ../board/mock.js; names start with u2 so they never clash.

Object.assign(ICONS, {
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
  flame: '<path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z"/>',
  clock: '<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>',
  laptop: '<rect width="18" height="12" x="3" y="4" rx="2"/><line x1="2" x2="22" y1="20" y2="20"/>',
  check: '<polyline points="20 6 9 17 4 12"/>',
});

// Palette tuned for high legibility on One Dark (#1f2329 / #282c33).
const U2 = {
  bg: '#1c1f24',
  canvas: '#22262d',
  card: '#2a2f38',
  card2: '#313742',
  line: '#3a404c',
  lineSoft: 'rgba(255,255,255,.08)',
  text: '#edf0f5',
  sub: '#b6bcc8',
  muted: '#8f96a6',
  blue: '#6eb4f7',
  green: '#83c987',
  amber: '#e8c06f',
  red: '#e66c75',
  purple: '#b988e8',
  teal: '#5ec2cc',
};

const U2_AGENTS = {
  claude: {
    name: 'Claude Agent', short: 'Claude', color: '#83c987', badgeBg: 'rgba(217,138,100,.16)', badgeFg: '#e69b75',
    svg: '<svg viewBox="0 0 16 16" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><line x1="8" y1="2" x2="8" y2="14"/><line x1="2" y1="8" x2="14" y2="8"/><line x1="3.8" y1="3.8" x2="12.2" y2="12.2"/><line x1="12.2" y1="3.8" x2="3.8" y2="12.2"/></svg>',
  },
  devin: {
    name: 'Devin', short: 'Devin', color: '#e07a73', badgeBg: 'rgba(224,122,115,.16)', badgeFg: '#eef1f6',
    svg: '<svg viewBox="0 0 16 16" style="width:1em;height:1em;display:block" fill="currentColor"><circle cx="4.5" cy="5" r="2.1"/><circle cx="11" cy="5.5" r="1.7"/><circle cx="6.5" cy="11" r="2.2"/><circle cx="11.8" cy="10.5" r="1.5"/></svg>',
  },
  antigravity: {
    name: 'Google Antigravity', short: 'Antigravity', color: '#b988e8', badgeBg: 'rgba(130,152,240,.16)', badgeFg: '#9ab4ff',
    svg: '<svg viewBox="0 0 16 16" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 13 L8 3 L13 13"/><path d="M5.2 9.5 Q8 7.8 10.8 9.5"/></svg>',
  },
};

// Realistic Usage data matching the exact shape of the user's screenshots (using demo emails).
const U2_USAGE = [
  {
    id: 'claude',
    pool: [
      { label: 'Session', left: 100, status: 'ok' },
      { label: 'Weekly', left: 28, status: 'ok', reset: '1d 3h' },
      { label: 'Weekly · Fable', left: 93, status: 'ok', reset: '1d 3h' },
    ],
    accounts: [
      {
        name: 'alex.work@northwind.dev', initial: 'A', avatarBg: '#d7c38a', plan: 'Max', machine: 'This Mac',
        resetDay: 'Sun, Dec 13', resetTime: '02:59', resetHours: 27,
        windows: [
          { label: 'Session', left: 100, status: 'ok', reset: '4h 59m', pacePct: 98 },
          { label: 'Weekly', left: 28, status: 'ok', reset: '1d 3h', pacePct: 16 },
          { label: 'Weekly · Fable', left: 93, status: 'ok', reset: '1d 3h', pacePct: 16 },
        ],
      },
    ],
  },
  {
    id: 'devin',
    pool: [
      { label: 'Weekly', left: 2, status: 'critical', reset: '1d 13h' },
    ],
    accounts: [
      {
        name: 'work@northwind.dev', initial: 'W', avatarBg: '#8bd09f', plan: 'Max', machine: 'This Mac',
        resetDay: 'Sun, Dec 13', resetTime: '13:00', resetHours: 37,
        windows: [
          { label: 'Weekly', left: 4, status: 'critical', reset: '1d 13h', runsOut: '5h 27m', pacePct: 22 },
        ],
      },
      {
        name: 'ops@northwind.dev', initial: 'O', avatarBg: '#d8b099', plan: 'Max', machine: 'This Mac',
        resetDay: 'Sun, Dec 13', resetTime: '13:00', resetHours: 37,
        windows: [
          { label: 'Weekly', left: 3, status: 'critical', reset: '1d 13h', runsOut: '4h 2m', pacePct: 22 },
        ],
      },
      {
        name: 'ci-bot@northwind.dev', initial: 'C', avatarBg: '#d8b4dd', plan: 'Max', machine: 'This Mac',
        resetDay: 'Sun, Dec 13', resetTime: '13:00', resetHours: 37,
        windows: [
          { label: 'Weekly', left: 0, status: 'out', reset: '1d 13h', pacePct: 22 },
        ],
      },
    ],
  },
  {
    id: 'antigravity',
    pool: [
      { label: '5-hour · Gemini', left: 78, status: 'warn', reset: '4h 18m' },
      { label: 'Weekly · Gemini', left: 34, status: 'ok', reset: '1d 3h' },
      { label: 'Weekly · Claude & GPT', left: 50, status: 'warn', reset: '6d 2h' },
    ],
    accounts: [
      {
        name: 'personal@northwind.dev', initial: 'P', avatarBg: '#b8c3d8', plan: 'AI Pro', machine: 'This Mac',
        resetDay: 'Sun, Dec 13', resetTime: '03:22', resetHours: 27.4,
        windows: [
          { label: '5-hour · Gemini Models', left: 78, status: 'warn', reset: '4h 18m', runsOut: '2h 27m', pacePct: 86 },
          { label: 'Weekly · Gemini Models', left: 34, status: 'ok', reset: '1d 3h', pacePct: 16 },
          { label: '5-hour · Claude & GPT', left: 100, status: 'ok', reset: '5h 00m', pacePct: 100 },
          { label: 'Weekly · Claude & GPT', left: 50, status: 'warn', reset: '6d 2h', runsOut: '3d 4h', pacePct: 87 },
        ],
      },
    ],
  },
];

// Realistic Stats data matching the user's Stats screenshot (24h, $295.50, 2.01B, 56 sessions, 97%, $2,942.35).
const U2_STATS = {
  cost: '$295.50',
  tokens: '2.01B',
  sessions: '56',
  cacheHit: '97%',
  cacheSavings: '$2,942.35',
  rangeLabel: 'Dec 10, 23:55 – Dec 11, 23:55',
  // 24 hourly buckets (millions of tokens): [claude, antigravity, devin]
  hours: [
    [2, 0, 0], [0, 0, 0], [26, 0, 28], [198, 54, 24], [8, 34, 166], [6, 0, 140],
    [4, 0, 132], [18, 0, 148], [46, 0, 92], [88, 0, 92], [0, 0, 0], [10, 0, 46],
    [14, 0, 84], [20, 0, 32], [4, 0, 22], [8, 0, 42], [28, 0, 0], [0, 0, 0],
    [54, 0, 24], [62, 0, 62], [34, 0, 72], [14, 0, 28], [0, 0, 0], [0, 32, 0],
  ],
  tokenTypes: [
    { name: 'Cache read', value: '1.94B', pct: 96.5, color: '#6eb4f7', costVal: '$162.40', costPct: 55.0 },
    { name: 'Input', value: '51.2M', pct: 2.5, color: '#5ec2cc', costVal: '$68.90', costPct: 23.3 },
    { name: 'Cache write', value: '8.75M', pct: 0.4, color: '#e8c06f', costVal: '$38.10', costPct: 12.9 },
    { name: 'Output', value: '6.71M', pct: 0.3, color: '#b988e8', costVal: '$26.10', costPct: 8.8 },
  ],
  agentTotals: [
    { id: 'devin', cost: '$164.20', share: 56, tokens: '1.14B', hit: '97%', sessions: 29 },
    { id: 'claude', cost: '$112.80', share: 38, tokens: '812M', hit: '98%', sessions: 21 },
    { id: 'antigravity', cost: '$18.50', share: 6, tokens: '58M', hit: '89%', sessions: 6 },
  ],
  modelRows: [
    { agent: 'devin', name: 'claude-opus-4-6', sub: 'Devin · 29 sessions', cost: '$164.20', share: 56, tokens: '1.14B', hit: '97%' },
    { agent: 'claude', name: 'claude-opus-4-6', sub: 'Claude Agent · 16 sessions', cost: '$91.40', share: 31, tokens: '642M', hit: '98%' },
    { agent: 'claude', name: 'claude-sonnet-4-6', sub: 'Claude Agent · 5 sessions', cost: '$21.40', share: 7, tokens: '170M', hit: '96%' },
    { agent: 'antigravity', name: 'gemini-3-pro', sub: 'Google Antigravity · 6 sessions', cost: '$18.50', share: 6, tokens: '58M', hit: '89%' },
  ],
};

// Small helpers.
const u2AgentIcon = (id, size = 18) => {
  const a = U2_AGENTS[id];
  return `<span style="width:${size}px;height:${size}px;border-radius:6px;background:${a.badgeBg};color:${a.badgeFg};display:inline-grid;place-items:center;font-size:${Math.round(size * 0.65)}px;flex:none">${a.svg}</span>`;
};

const u2Avatar = (account, size = 28) => `<span style="width:${size}px;height:${size}px;border-radius:50%;background:${account.avatarBg};color:#1b1f26;display:inline-grid;place-items:center;font-size:${Math.round(size * 0.46)}px;font-weight:700;flex:none">${account.initial}</span>`;

const u2StatusColor = (status) => ({
  ok: U2.blue,
  warn: U2.amber,
  critical: U2.red,
  out: U2.red,
}[status] || U2.blue);

const u2Pill = (text, color, { bgOpacity = 0.14, size = 12 } = {}) => {
  const rgb = {
    [U2.blue]: '110,180,247',
    [U2.green]: '131,201,135',
    [U2.amber]: '232,192,111',
    [U2.red]: '230,108,117',
    [U2.purple]: '185,136,232',
    [U2.muted]: '143,150,166',
  }[color] || '255,255,255';
  return `<span style="display:inline-flex;align-items:center;gap:5px;padding:3px 9px;border-radius:999px;font-size:${size}px;font-weight:600;color:${color};background:rgba(${rgb},${bgOpacity});white-space:nowrap;line-height:1.2">${text}</span>`;
};

const u2Seg = (items, active, { size = 13, pad = '5px 12px' } = {}) => `<span style="display:inline-flex;background:${U2.bg};border:1px solid ${U2.line};border-radius:8px;padding:2px;gap:2px;font-size:${size}px;flex:none">${items.map((item) => `<span style="padding:${pad};border-radius:6px;font-weight:${item === active ? 600 : 500};${item === active ? `background:${U2.card2};color:${U2.text};box-shadow:0 1px 2px rgba(0,0,0,.25)` : `color:${U2.muted}`}">${item}</span>`).join('')}</span>`;

const u2Drop = (label) => `<span style="display:inline-flex;align-items:center;gap:5px;padding:4px 9px;border-radius:6px;font-size:14px;color:${U2.sub};font-weight:500">${label}${ic('chev-down', 'xs')}</span>`;

const u2Sheet = (header, body, { w = 1140, h = 680, bg = U2.bg } = {}) => frame(
  `<div style="display:flex;flex-direction:column;height:100%;background:${bg};color:${U2.text};font-variant-numeric:tabular-nums">${header}<div style="flex:1;min-height:0;overflow:hidden">${body}</div></div>`,
  { w, h, style: `border:1px solid ${U2.line};border-radius:14px;background:${bg}` },
);

const u2Header = (title, crumbs = ['All machines'], right = '') => `<div style="height:52px;flex:none;display:flex;align-items:center;gap:6px;padding:0 20px;border-bottom:1px solid ${U2.lineSoft};background:${U2.canvas}"><span style="font-size:16px;font-weight:600;color:${U2.text}">${title}</span>${crumbs.map((c) => `<span style="color:${U2.muted};font-size:14px">›</span>${u2Drop(c)}`).join('')}<span style="flex:1"></span>${right}<span style="width:30px;height:30px;border-radius:7px;display:inline-grid;place-items:center;color:${U2.sub};margin-left:6px">${ic('refresh', 'sm')}</span><span style="width:30px;height:30px;border-radius:7px;display:inline-grid;place-items:center;color:${U2.sub}">${ic('x', 'sm')}</span></div>`;

const u2Bar = (pct, color, { h = 10, pacePct = null, radius = 999, track = 'rgba(255,255,255,.09)' } = {}) => {
  const fill = pct > 0 ? `<span style="display:block;height:100%;width:${pct}%;background:${color};border-radius:${radius}px"></span>` : '';
  const tick = pacePct !== null ? `<span style="position:absolute;left:${pacePct}%;top:-3px;bottom:-3px;width:2px;border-radius:1px;background:rgba(237,240,245,.55)"></span>` : '';
  return `<div style="position:relative;width:100%;height:${h}px;border-radius:${radius}px;background:${track}">${fill}${tick}</div>`;
};

const u2Ring = (pct, color, { size = 48, stroke = 5, label = null } = {}) => {
  const r = (size - stroke) / 2;
  const c = 2 * Math.PI * r;
  const dash = (pct / 100) * c;
  return `<div style="position:relative;width:${size}px;height:${size}px;flex:none">
    <svg width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" style="transform:rotate(-90deg)">
      <circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="rgba(255,255,255,.1)" stroke-width="${stroke}"/>
      ${pct > 0 ? `<circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="${color}" stroke-width="${stroke}" stroke-linecap="round" stroke-dasharray="${dash.toFixed(1)} ${c.toFixed(1)}"/>` : ''}
    </svg>
    <div style="position:absolute;inset:0;display:grid;place-items:center;font-size:${size >= 48 ? 13 : 11}px;font-weight:700;color:${pct === 0 ? U2.red : U2.text}">${label ?? (pct === 0 ? '0%' : `${pct}%`)}</div>
  </div>`;
};

// Reusable readable hourly stacked bar chart (SVG) for Stats topics.
const u2HourlyBarsSvg = ({ w = 960, h = 240, peak = 300, ticks = [0, 100, 200, 300], xSteps = [0, 4, 8, 12, 16, 20, 23], rounded = 3, showGrid = true, peakCallout = false, solo = null } = {}) => {
  const padL = 48, padR = 14, padT = 18, padB = 28;
  const pw = w - padL - padR;
  const ph = h - padT - padB;
  const step = pw / 24;
  const bw = Math.max(8, step - 6);
  const colors = [U2_AGENTS.claude.color, U2_AGENTS.antigravity.color, U2_AGENTS.devin.color];

  const gridLines = showGrid ? ticks.map((v) => {
    const y = padT + ph - (v / peak) * ph;
    const isZero = v === 0;
    return `<line x1="${padL}" y1="${y.toFixed(1)}" x2="${w - padR}" y2="${y.toFixed(1)}" stroke="${isZero ? 'rgba(255,255,255,.18)' : 'rgba(255,255,255,.08)'}" ${isZero ? '' : 'stroke-dasharray="4 4"'}/>
      <text x="${padL - 10}" y="${(y + 4).toFixed(1)}" text-anchor="end" fill="${U2.muted}" font-size="12" font-weight="500">${v === 0 ? '0' : `${v}M`}</text>`;
  }).join('') : '';

  const bars = U2_STATS.hours.map((parts, i) => {
    const x = padL + i * step + (step - bw) / 2;
    let y = padT + ph;
    const activeParts = parts.map((val, idx) => ({ val, idx })).filter((p) => p.val > 0);
    return activeParts.map((p, pos) => {
      const sh = Math.max(2, (p.val / peak) * ph);
      y -= sh;
      const isTop = pos === activeParts.length - 1;
      const op = solo !== null && solo !== p.idx ? 0.16 : 0.92;
      if (rounded && isTop && sh > rounded) {
        const r = Math.min(rounded, bw / 2);
        return `<path d="M${x},${y + sh} L${x},${y + r} Q${x},${y} ${x + r},${y} L${x + bw - r},${y} Q${x + bw},${y} ${x + bw},${y + r} L${x + bw},${y + sh} Z" fill="${colors[p.idx]}" opacity="${op}"/>`;
      }
      return `<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${bw.toFixed(1)}" height="${sh.toFixed(1)}" fill="${colors[p.idx]}" opacity="${op}"/>`;
    }).join('');
  }).join('');

  const xLabels = xSteps.map((hr) => {
    const x = padL + hr * step + step / 2;
    return `<text x="${x.toFixed(1)}" y="${h - 6}" text-anchor="middle" fill="${U2.muted}" font-size="12" font-weight="500">${String(hr).padStart(2, '0')}:00</text>`;
  }).join('');

  const callout = peakCallout ? (() => {
    const px = padL + 3 * step + step / 2;
    const py = padT + ph - (276 / peak) * ph;
    return `<g><line x1="${px}" y1="${py - 4}" x2="${px + 28}" y2="${py - 12}" stroke="${U2.sub}" stroke-width="1"/><rect x="${px + 28}" y="${py - 23}" width="128" height="22" rx="6" fill="${U2.card2}" stroke="${U2.line}"/><text x="${px + 38}" y="${py - 8}" fill="${U2.text}" font-size="11.5" font-weight="600">Peak 03:00 · 276M</text></g>`;
  })() : '';

  return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" style="display:block;width:100%;height:auto">${gridLines}${bars}${xLabels}${callout}</svg>`;
};
