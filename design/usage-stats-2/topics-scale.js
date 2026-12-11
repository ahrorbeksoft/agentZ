// Topic 1: Overall canvas width, type scale, and surface contrast (applies to both Usage & Stats).

const u2MiniUsageCards = ({ cardBg, cardBorder, textScale = 1, barH = 10, pad = '16px 18px', radius = 12, shadow = 'none' }) => {
  const numSz = Math.round(30 * textScale);
  const titleSz = Math.round(15 * textScale);
  const subSz = Math.round(13 * textScale);
  const tiles = [
    { id: 'claude', pct: '28%', sub: 'Weekly left · Session 100%', meta: 'alex.work@northwind.dev · resets in 1d 3h', color: U2.text, bar: 28, barColor: U2.blue },
    { id: 'devin', pct: '2%', sub: 'Weekly left · 3 accounts', meta: 'Most left: work@northwind.dev (4%) · 1d 13h', color: U2.red, bar: 2, barColor: U2.red },
    { id: 'antigravity', pct: '34%', sub: 'Weekly Gemini · 5h 78%', meta: 'personal@northwind.dev · resets in 1d 3h', color: U2.text, bar: 34, barColor: U2.blue },
  ];
  return `<div style="display:grid;grid-template-columns:repeat(3,1fr);gap:14px">${tiles.map((t) => `<div style="background:${cardBg};border:${cardBorder};border-radius:${radius}px;padding:${pad};box-shadow:${shadow}">
    <div class="row g2" style="margin-bottom:10px">${u2AgentIcon(t.id, 22)}<span style="font-size:${titleSz}px;font-weight:600;color:${U2.text}">${U2_AGENTS[t.id].name}</span></div>
    <div style="font-size:${numSz}px;font-weight:700;line-height:1.1;color:${t.color};letter-spacing:-0.02em">${t.pct}</div>
    <div style="font-size:${subSz}px;color:${U2.sub};margin:5px 0 12px">${t.sub}</div>
    ${u2Bar(t.bar, t.barColor, { h: barH })}
    <div style="font-size:${Math.max(12, subSz - 1)}px;color:${U2.muted};margin-top:10px" class="trunc">${t.meta}</div>
  </div>`).join('')}</div>`;
};

const u2MiniAccountRow = (agentId, acc, { cardBg, cardBorder, textScale = 1, barH = 10, radius = 12, pad = '16px 18px' }) => {
  const titleSz = Math.round(15 * textScale);
  const subSz = Math.round(13 * textScale);
  const w = acc.windows[0];
  const c = u2StatusColor(w.status);
  return `<div style="background:${cardBg};border:${cardBorder};border-radius:${radius}px;padding:${pad};display:flex;align-items:center;gap:20px">
    <div class="row g2" style="width:270px;flex:none">${u2Avatar(acc, 32)}<div style="min-width:0"><div style="font-size:${titleSz}px;font-weight:600;color:${U2.text}" class="trunc">${acc.name}</div><div style="font-size:${subSz}px;color:${U2.muted};margin-top:2px">${acc.plan} · ${acc.machine}</div></div></div>
    <div style="flex:1;display:grid;grid-template-columns:repeat(${Math.min(acc.windows.length, 3)},1fr);gap:18px">${acc.windows.slice(0, 3).map((win) => {
      const col = u2StatusColor(win.status);
      const rightTxt = win.status === 'out' ? `Resets in ${win.reset}` : win.runsOut ? `Runs out in ${win.runsOut}` : `Resets in ${win.reset}`;
      return `<div>
        <div class="row" style="justify-content:space-between;margin-bottom:7px;gap:8px"><span style="font-size:${subSz}px;color:${U2.sub};font-weight:500">${win.label}</span><span style="font-size:${titleSz}px;font-weight:700;color:${win.status === 'ok' ? U2.text : col}">${win.status === 'out' ? 'Used up' : `${win.left}%`}</span></div>
        ${u2Bar(win.left, col, { h: barH })}
        <div style="font-size:${Math.max(12, subSz - 1)}px;color:${win.runsOut ? col : U2.muted};margin-top:6px">${rightTxt}</div>
      </div>`;
    }).join('')}</div>
  </div>`;
};

TOPICS.push({
  id: 'canvas-scale', section: 'Scale & Canvas', title: 'Content width, typography & surfaces',
  size: 'wide', rec: 'A',
  now: 'Both Usage and Stats stretch edge-to-edge across the full 1,400 px sheet with no max-width. Almost every label, percentage, and countdown is <code>LabelSize::XSmall</code> (10–11 px) in dim <code>Color::Placeholder</code>, KPI numbers are 20–22 px, bars are 5 px hairlines, and hollow 1 px borders sit directly on the flat sheet background.',
  nowImg: 'img/now-usage.jpg',
  issues: [
    '10–12 px dim labels floating across a 1,400 px wide screen feel microscopic and hard to scan.',
    'Hollow 1 px borders everywhere with zero surface elevation make everything blur into one flat grey grid.',
    '5 px progress bars and 20 px KPI values have no visual weight or clear hierarchy.',
  ],
  options: [
    {
      key: 'A', name: 'Centered 1,040 px canvas + larger type & tinted cards', from: 'new (editorial dashboard scale)',
      desc: 'Caps body content at a centered 1,040 px reading width (header stays full-width). Bumps body text to 14–15 px, secondary text to 13 px in higher-contrast grey, hero numbers to 30–34 px, bars to 10 px, and puts cards on a tinted surface (#2a2f38) over a darker canvas (#1c1f24).',
      good: 'Immediate jump in legibility and breathing room without feeling cramped or overly ornate.',
      cost: 'Leaves comfortable margins on ultra-wide monitors.',
      mock: () => u2Sheet(
        u2Header('Usage', ['All machines']),
        `<div style="max-width:1000px;margin:0 auto;padding:24px 24px;display:flex;flex-direction:column;gap:20px">
          ${u2MiniUsageCards({ cardBg: U2.card, cardBorder: `1px solid ${U2.lineSoft}`, textScale: 1, barH: 10 })}
          <div>
            <div class="row g2" style="margin:4px 0 12px">${u2AgentIcon('claude', 20)}<span style="font-size:16px;font-weight:600">Claude Agent</span><span style="font-size:13px;color:${U2.muted}">1 account</span></div>
            ${u2MiniAccountRow('claude', U2_USAGE[0].accounts[0], { cardBg: U2.card, cardBorder: `1px solid ${U2.lineSoft}`, textScale: 1, barH: 10 })}
          </div>
          <div>
            <div class="row g2" style="margin:4px 0 12px">${u2AgentIcon('devin', 20)}<span style="font-size:16px;font-weight:600">Devin</span><span style="font-size:13px;color:${U2.muted}">3 accounts</span></div>
            <div style="display:flex;flex-direction:column;gap:10px">
              ${u2MiniAccountRow('devin', U2_USAGE[1].accounts[0], { cardBg: U2.card, cardBorder: `1px solid ${U2.lineSoft}`, textScale: 1, barH: 10 })}
              ${u2MiniAccountRow('devin', U2_USAGE[1].accounts[2], { cardBg: U2.card, cardBorder: `1px solid ${U2.lineSoft}`, textScale: 1, barH: 10 })}
            </div>
          </div>
        </div>`,
        { w: 1140, h: 690 },
      ),
    },
    {
      key: 'B', name: 'Elevated soft cards (max 960 px, bold scale)', from: 'macOS / Linear style',
      desc: 'Tighter 960 px centered column with higher-contrast elevated surfaces, soft top inner highlight, 15–16 px body text, 34 px bold numbers, 12 px rounded pill meters, and generous 20 px card padding.',
      good: 'Feels plush, crisp, and effortless to read even from a distance.',
      cost: 'Shows fewer rows before scrolling than A or D.',
      mock: () => u2Sheet(
        u2Header('Usage', ['All machines']),
        `<div style="max-width:940px;margin:0 auto;padding:26px 24px;display:flex;flex-direction:column;gap:22px">
          ${u2MiniUsageCards({ cardBg: '#2c323d', cardBorder: '1px solid rgba(255,255,255,.11)', textScale: 1.08, barH: 12, pad: '20px 22px', radius: 14, shadow: '0 6px 20px rgba(0,0,0,.22), inset 0 1px 0 rgba(255,255,255,.06)' })}
          <div style="display:flex;flex-direction:column;gap:12px">
            <div class="row g2" style="margin-bottom:2px">${u2AgentIcon('claude', 22)}<span style="font-size:17px;font-weight:700">Claude Agent</span></div>
            ${u2MiniAccountRow('claude', U2_USAGE[0].accounts[0], { cardBg: '#2c323d', cardBorder: '1px solid rgba(255,255,255,.11)', textScale: 1.06, barH: 12, radius: 14, pad: '20px 22px' })}
            <div class="row g2" style="margin:6px 0 2px">${u2AgentIcon('devin', 22)}<span style="font-size:17px;font-weight:700">Devin</span><span style="font-size:13px;color:${U2.muted}">3 accounts</span></div>
            ${u2MiniAccountRow('devin', U2_USAGE[1].accounts[0], { cardBg: '#2c323d', cardBorder: '1px solid rgba(255,255,255,.11)', textScale: 1.06, barH: 12, radius: 14, pad: '20px 22px' })}
          </div>
        </div>`,
        { w: 1140, h: 690 },
      ),
    },
    {
      key: 'C', name: 'Full-width 2-column split (uses the wide sheet)', from: 'new',
      desc: 'Keeps the full sheet width, but splits content into two balanced columns (summary & schedule on the left 360 px, spacious account cards or charts on the right) instead of stretching single rows across 1,400 px. Body text is 14–15 px throughout.',
      good: 'No empty margins AND no stretched rows; you see both summary and details without scrolling.',
      cost: 'Needs a single-column fallback when the window is narrow.',
      mock: () => u2Sheet(
        u2Header('Usage', ['All machines']),
        `<div style="display:grid;grid-template-columns:340px 1fr;gap:20px;padding:22px 24px;height:100%">
          <div style="display:flex;flex-direction:column;gap:12px">
            <div style="font-size:13px;font-weight:600;text-transform:uppercase;letter-spacing:.06em;color:${U2.muted}">Overview</div>
            ${[
              ['claude', '28%', 'Weekly left · Session 100%', U2.blue, 28],
              ['devin', '2%', 'Weekly left across 3 accounts', U2.red, 2],
              ['antigravity', '34%', 'Weekly Gemini · 5h 78%', U2.blue, 34],
            ].map(([id, pct, sub, col, val]) => `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:12px;padding:15px 16px">
              <div class="row" style="justify-content:space-between;margin-bottom:8px"><span class="row g2">${u2AgentIcon(id, 20)}<span style="font-size:15px;font-weight:600">${U2_AGENTS[id].name}</span></span><span style="font-size:24px;font-weight:700;color:${col === U2.red ? U2.red : U2.text}">${pct}</span></div>
              ${u2Bar(val, col, { h: 9 })}
              <div style="font-size:13px;color:${U2.muted};margin-top:8px">${sub}</div>
            </div>`).join('')}
          </div>
          <div style="display:flex;flex-direction:column;gap:14px">
            <div style="font-size:13px;font-weight:600;text-transform:uppercase;letter-spacing:.06em;color:${U2.muted}">Accounts</div>
            ${U2_USAGE.flatMap((g) => g.accounts.slice(0, g.id === 'devin' ? 2 : 1).map((acc) => `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:12px;padding:14px 16px">
              <div class="row g2" style="margin-bottom:10px">${u2Avatar(acc, 28)}<span style="font-size:15px;font-weight:600">${acc.name}</span><span style="font-size:13px;color:${U2.muted}">${U2_AGENTS[g.id].short} · ${acc.plan}</span><span class="grow"></span><span style="font-size:13px;color:${U2.muted}">Resets in ${acc.windows[0].reset}</span></div>
              <div style="display:grid;grid-template-columns:repeat(${Math.min(acc.windows.length, 2)},1fr);gap:14px">${acc.windows.slice(0, 2).map((w) => `<div><div class="row" style="justify-content:space-between;margin-bottom:5px;font-size:13px"><span style="color:${U2.sub}">${w.label}</span><span style="font-weight:700;color:${w.status === 'ok' ? U2.text : u2StatusColor(w.status)}">${w.status === 'out' ? 'Used up' : `${w.left}% left`}</span></div>${u2Bar(w.left, u2StatusColor(w.status), { h: 8 })}</div>`).join('')}</div>
            </div>`)).join('')}
          </div>
        </div>`,
        { w: 1140, h: 690 },
      ),
    },
    {
      key: 'D', name: 'Open typographic layout (max 1,080 px, minimal boxes)', from: 'Stripe / Vercel analytics',
      desc: 'Drops nested borders and cards altogether: a clean flat canvas with bold 18 px section headers, 32 px numerals, crisp horizontal divider rules, 14–15 px text, and 10 px meters.',
      good: 'Zero box clutter; every pixel of contrast goes to the actual numbers and bars.',
      cost: 'Less visual separation between agents than card-based layouts.',
      mock: () => u2Sheet(
        u2Header('Usage', ['All machines']),
        `<div style="max-width:1040px;margin:0 auto;padding:24px 28px;display:flex;flex-direction:column;gap:24px">
          <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:28px;padding-bottom:20px;border-bottom:1px solid ${U2.line}">
            ${[
              ['claude', '28%', 'Weekly left · Session 100%', U2.text],
              ['devin', '2%', 'Weekly left · 3 accounts', U2.red],
              ['antigravity', '34%', 'Weekly Gemini · 5h 78%', U2.text],
            ].map(([id, pct, sub, col]) => `<div><div class="row g2" style="margin-bottom:8px">${u2AgentIcon(id, 20)}<span style="font-size:14px;font-weight:600;color:${U2.sub}">${U2_AGENTS[id].name}</span></div><div style="font-size:34px;font-weight:700;line-height:1.1;color:${col}">${pct}</div><div style="font-size:13px;color:${U2.muted};margin-top:6px">${sub}</div></div>`).join('')}
          </div>
          ${U2_USAGE.slice(0, 2).map((g) => `<div>
            <div class="row g2" style="margin-bottom:10px">${u2AgentIcon(g.id, 20)}<span style="font-size:17px;font-weight:600">${U2_AGENTS[g.id].name}</span><span style="font-size:13px;color:${U2.muted}">${g.accounts.length} account${g.accounts.length > 1 ? 's' : ''}</span></div>
            ${g.accounts.slice(0, 2).map((acc) => `<div style="padding:14px 0;border-top:1px solid ${U2.lineSoft};display:flex;align-items:center;gap:24px">
              <div class="row g2" style="width:270px;flex:none">${u2Avatar(acc, 30)}<div><div style="font-size:15px;font-weight:600">${acc.name}</div><div style="font-size:13px;color:${U2.muted}">${acc.plan} · ${acc.machine}</div></div></div>
              <div style="flex:1;display:grid;grid-template-columns:repeat(${Math.min(acc.windows.length, 3)},1fr);gap:20px">${acc.windows.slice(0, 3).map((w) => `<div><div class="row" style="justify-content:space-between;margin-bottom:6px"><span style="font-size:13px;color:${U2.sub}">${w.label}</span><span style="font-size:15px;font-weight:700;color:${w.status === 'ok' ? U2.text : u2StatusColor(w.status)}">${w.status === 'out' ? 'Used up' : `${w.left}%`}</span></div>${u2Bar(w.left, u2StatusColor(w.status), { h: 9 })}<div style="font-size:12px;color:${w.runsOut ? u2StatusColor(w.status) : U2.muted};margin-top:5px">${w.runsOut ? `Runs out in ${w.runsOut}` : `Resets in ${w.reset}`}</div></div>`).join('')}</div>
            </div>`).join('')}
          </div>`).join('')}
        </div>`,
        { w: 1140, h: 690, bg: U2.canvas },
      ),
    },
  ],
});
