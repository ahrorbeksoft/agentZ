// Topics 2–4: Usage page layout, limit meters & colors, and limit windows timeline.

const u2MeterBlock = (w, { compact = false } = {}) => {
  const col = u2StatusColor(w.status);
  const valText = w.status === 'out' ? 'Used up' : `${w.left}% left`;
  const note = w.runsOut ? `Runs out in ${w.runsOut} · resets ${w.reset}` : `Resets in ${w.reset}`;
  return `<div style="background:${U2.canvas};border:1px solid ${U2.lineSoft};border-radius:10px;padding:${compact ? '10px 12px' : '12px 14px'}">
    <div class="row" style="justify-content:space-between;gap:8px;margin-bottom:8px">
      <span style="font-size:13px;font-weight:500;color:${U2.sub}" class="trunc">${w.label}</span>
      <span style="font-size:16px;font-weight:700;color:${w.status === 'ok' ? U2.text : col};white-space:nowrap">${valText}</span>
    </div>
    ${u2Bar(w.left, col, { h: 10 })}
    <div style="font-size:12px;color:${w.runsOut ? col : U2.muted};margin-top:7px">${note}</div>
  </div>`;
};

// Topic 2: Usage page layout & hierarchy.
TOPICS.push({
  id: 'usage-layout', section: 'Usage', title: 'Usage page layout & hierarchy',
  size: 'wide', rec: 'A',
  now: 'Three stacked layers repeat the same agents: a 3-tile summary strip on top, bordered agent tables with fixed 3-column 5 px bars in the middle (leaving two-thirds of Devin blank and wrapping Antigravity’s 4th window awkwardly), and the Limit windows timeline underneath.',
  nowImg: 'img/now-usage.jpg',
  issues: [
    'Every agent is listed three times on one page (summary strip, account list, timeline).',
    'Fixed 3-column bars waste 66% of Devin’s rows while cramping Google Antigravity’s 4 windows.',
    'Google Antigravity’s top tile hides its Claude & GPT pool and drops the Gemini Models label.',
  ],
  options: [
    {
      key: 'A', name: 'Unified agent cards (pooled header + roomy rows)', from: 'new',
      desc: 'Removes the redundant top summary strip. Each agent is one substantial card: a bold header bar showing its pooled remaining % (30 px) and status pill, followed by generous full-width account rows whose window meters adapt cleanly to 1, 3, or 4 windows.',
      good: 'Zero repetition; you read each agent once from big summary down to individual accounts.',
      cost: 'Multi-agent overview requires scanning down the page instead of one horizontal strip.',
      mock: () => u2Sheet(
        u2Header('Usage', ['All machines']),
        `<div style="max-width:1020px;margin:0 auto;padding:22px 24px;display:flex;flex-direction:column;gap:18px">
          ${U2_USAGE.map((g) => `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;overflow:hidden">
            <div class="row" style="padding:14px 18px;border-bottom:1px solid ${U2.lineSoft};background:rgba(255,255,255,.02);gap:14px">
              ${u2AgentIcon(g.id, 26)}
              <div><div style="font-size:16px;font-weight:700">${U2_AGENTS[g.id].name}</div><div style="font-size:12.5px;color:${U2.muted}">${g.accounts.length} account${g.accounts.length > 1 ? 's' : ''}</div></div>
              <span class="grow"></span>
              <div class="row" style="gap:20px">${g.pool.map((p) => `<div style="text-align:right"><div style="font-size:22px;font-weight:700;line-height:1.1;color:${p.status === 'ok' ? U2.text : u2StatusColor(p.status)}">${p.left}%</div><div style="font-size:12px;color:${U2.muted}">${p.label}</div></div>`).join('')}</div>
            </div>
            <div style="padding:12px 16px;display:flex;flex-direction:column;gap:10px">
              ${g.accounts.slice(0, g.id === 'devin' ? 2 : 1).map((acc) => `<div style="display:flex;align-items:center;gap:18px;padding:6px 4px">
                <div class="row g2" style="width:240px;flex:none">${u2Avatar(acc, 30)}<div style="min-width:0"><div style="font-size:14.5px;font-weight:600" class="trunc">${acc.name}</div><div style="font-size:12.5px;color:${U2.muted}">${acc.plan} · ${acc.machine}</div></div></div>
                <div style="flex:1;display:grid;grid-template-columns:repeat(${acc.windows.length === 4 ? 2 : acc.windows.length},1fr);gap:10px">${acc.windows.slice(0, g.id === 'antigravity' ? 2 : 3).map((w) => u2MeterBlock(w, { compact: true })).join('')}</div>
              </div>`).join('')}
            </div>
          </div>`).join('')}
        </div>`,
        { w: 1140, h: 700 },
      ),
    },
    {
      key: 'B', name: 'Two-column spacious account cards', from: 'agentZ Account cards, enlarged',
      desc: 'Each agent gets a clear section heading with a pooled summary pill (“2% weekly across 3”), then roomy 2-column account cards (15 px name, 18 px percentages, 10 px bars) where every window stacks cleanly on its own full-width line.',
      good: 'Never wraps awkwardly whether an account has 1 window or 4; very calm to read.',
      cost: 'Two cards side-by-side makes comparing the same window across 3 Devin accounts slightly slower.',
      mock: () => u2Sheet(
        u2Header('Usage', ['All machines']),
        `<div style="max-width:1020px;margin:0 auto;padding:22px 24px;display:flex;flex-direction:column;gap:22px">
          <div>
            <div class="row g2" style="margin-bottom:12px">${u2AgentIcon('claude', 22)}<span style="font-size:16px;font-weight:700">Claude Agent</span>${u2Pill('28% Weekly left', U2.blue)}<span class="grow"></span>${u2AgentIcon('antigravity', 22)}<span style="font-size:16px;font-weight:700">Google Antigravity</span>${u2Pill('34% Weekly Gemini', U2.blue)}</div>
            <div style="display:grid;grid-template-columns:1fr 1fr;gap:16px">
              ${[U2_USAGE[0], U2_USAGE[2]].map((g) => {
                const acc = g.accounts[0];
                return `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 20px;display:flex;flex-direction:column;gap:12px">
                  <div class="row g2">${u2Avatar(acc, 34)}<div class="grow" style="min-width:0"><div style="font-size:15px;font-weight:600" class="trunc">${acc.name}</div><div style="font-size:13px;color:${U2.muted}">${U2_AGENTS[g.id].name} · ${acc.plan} · ${acc.machine}</div></div></div>
                  ${acc.windows.map((w) => {
                    const col = u2StatusColor(w.status);
                    return `<div><div class="row" style="justify-content:space-between;margin-bottom:5px"><span style="font-size:13.5px;color:${U2.sub}">${w.label}</span><span style="font-size:14.5px;font-weight:700;color:${w.status === 'ok' ? U2.text : col}">${w.left}% left <span style="font-weight:400;font-size:12.5px;color:${w.runsOut ? col : U2.muted}">· ${w.runsOut ? `runs out ${w.runsOut}` : `resets ${w.reset}`}</span></span></div>${u2Bar(w.left, col, { h: 9 })}</div>`;
                  }).join('')}
                </div>`;
              }).join('')}
            </div>
          </div>
          <div>
            <div class="row g2" style="margin-bottom:12px">${u2AgentIcon('devin', 22)}<span style="font-size:16px;font-weight:700">Devin</span>${u2Pill('2% Weekly across 3 accounts', U2.red)}</div>
            <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:14px">
              ${U2_USAGE[1].accounts.map((acc) => {
                const w = acc.windows[0];
                return `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 18px">
                  <div class="row g2" style="margin-bottom:12px">${u2Avatar(acc, 30)}<div style="min-width:0"><div style="font-size:14.5px;font-weight:600" class="trunc">${acc.name}</div><div style="font-size:12.5px;color:${U2.muted}">${acc.plan} · ${acc.machine}</div></div></div>
                  <div class="row" style="justify-content:space-between;margin-bottom:7px"><span style="font-size:13px;color:${U2.sub}">Weekly</span><span style="font-size:18px;font-weight:700;color:${U2.red}">${w.status === 'out' ? 'Used up' : `${w.left}% left`}</span></div>
                  ${u2Bar(w.left, U2.red, { h: 10 })}
                  <div style="font-size:12.5px;color:${w.runsOut ? U2.red : U2.muted};margin-top:8px">${w.runsOut ? `Runs out in ${w.runsOut}` : `Resets in ${w.reset}`}</div>
                </div>`;
              }).join('')}
            </div>
          </div>
        </div>`,
        { w: 1140, h: 700 },
      ),
    },
    {
      key: 'C', name: 'Compact hero strip + adaptive metric tiles', from: 'Today’s strip, redesigned',
      desc: 'Keeps a crisp top strip of who has room (showing all pools accurately, 28 px numbers), then renders each account as a spacious row with self-contained metric tiles that flex naturally to fit 1, 3, or 4 windows with no wasted whitespace.',
      good: 'Fast top-of-page glance plus crisp, uniform detail rows below.',
      cost: 'Still lists each agent twice (strip + rows).',
      mock: () => u2Sheet(
        u2Header('Usage', ['All machines']),
        `<div style="max-width:1020px;margin:0 auto;padding:20px 24px;display:flex;flex-direction:column;gap:18px">
          <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:14px">
            ${U2_USAGE.map((g) => `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:12px;padding:14px 16px">
              <div class="row g2" style="margin-bottom:8px">${u2AgentIcon(g.id, 20)}<span style="font-size:14.5px;font-weight:600">${U2_AGENTS[g.id].name}</span><span class="grow"></span><span style="font-size:12px;color:${U2.muted}">${g.accounts.length} acct</span></div>
              <div class="row" style="gap:16px;flex-wrap:wrap">${g.pool.slice(0, 2).map((p) => `<div><div style="font-size:26px;font-weight:700;line-height:1.1;color:${p.status === 'ok' ? U2.text : u2StatusColor(p.status)}">${p.left}%</div><div style="font-size:12px;color:${U2.muted};margin-top:2px">${p.label}</div></div>`).join('')}</div>
            </div>`).join('')}
          </div>
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 18px;display:flex;flex-direction:column;gap:16px">
            ${[
              [U2_USAGE[0], U2_USAGE[0].accounts[0]],
              [U2_USAGE[1], U2_USAGE[1].accounts[0]],
              [U2_USAGE[2], U2_USAGE[2].accounts[0]],
            ].map(([g, acc], i) => `<div style="${i ? `border-top:1px solid ${U2.lineSoft};padding-top:16px` : ''}">
              <div class="row g2" style="margin-bottom:10px">${u2AgentIcon(g.id, 20)}${u2Avatar(acc, 24)}<span style="font-size:15px;font-weight:600">${acc.name}</span><span style="font-size:13px;color:${U2.muted}">${U2_AGENTS[g.id].name} · ${acc.plan} · ${acc.machine}</span></div>
              <div style="display:grid;grid-template-columns:repeat(${acc.windows.length === 4 ? 4 : acc.windows.length},1fr);gap:10px">${acc.windows.map((w) => u2MeterBlock(w, { compact: true })).join('')}</div>
            </div>`).join('')}
          </div>
        </div>`,
        { w: 1140, h: 700 },
      ),
    },
    {
      key: 'D', name: 'Left agents rail + full-size detail pane', from: 'macOS Settings / master-detail',
      desc: 'A 280 px left rail lists All Agents plus each agent with a big remaining % badge and status dot; clicking one shows large, generous account cards and its reset schedule on the right with zero crowding.',
      good: 'Scales cleanly to 5+ agents and many accounts without ever feeling long or cramped.',
      cost: 'Comparing two agents at once requires clicking “All agents” or switching.',
      mock: () => u2Sheet(
        u2Header('Usage', ['All machines']),
        `<div style="display:grid;grid-template-columns:280px 1fr;height:100%">
          <div style="border-right:1px solid ${U2.lineSoft};background:${U2.canvas};padding:14px;display:flex;flex-direction:column;gap:6px">
            <div style="padding:10px 12px;border-radius:10px;font-size:14px;font-weight:500;color:${U2.sub}">All agents <span style="float:right;color:${U2.muted}">5 accounts</span></div>
            <div style="height:1px;background:${U2.lineSoft};margin:4px 6px"></div>
            ${[
              ['claude', '28%', 'Weekly · 1 acct', U2.blue, false],
              ['devin', '2%', 'Weekly · 3 accts', U2.red, false],
              ['antigravity', '34%', 'Weekly · 1 acct', U2.blue, true],
            ].map(([id, pct, sub, col, on]) => `<div style="padding:12px;border-radius:10px;background:${on ? U2.card2 : 'transparent'};border:1px solid ${on ? U2.line : 'transparent'};display:flex;align-items:center;gap:10px">
              ${u2AgentIcon(id, 26)}
              <div class="grow" style="min-width:0"><div style="font-size:14.5px;font-weight:600;color:${U2.text}" class="trunc">${U2_AGENTS[id].name}</div><div style="font-size:12px;color:${U2.muted}">${sub}</div></div>
              <span style="font-size:17px;font-weight:700;color:${col === U2.red ? U2.red : U2.text}">${pct}</span>
            </div>`).join('')}
          </div>
          <div style="padding:26px 28px;display:flex;flex-direction:column;gap:20px">
            <div class="row g3">${u2AgentIcon('antigravity', 34)}<div><div style="font-size:22px;font-weight:700">Google Antigravity</div><div style="font-size:13.5px;color:${U2.muted}">1 account · This Mac · updated 1m ago</div></div></div>
            <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:20px 22px">
              <div class="row g2" style="margin-bottom:18px">${u2Avatar(U2_USAGE[2].accounts[0], 34)}<div><div style="font-size:16px;font-weight:600">personal@northwind.dev</div><div style="font-size:13px;color:${U2.muted}">AI Pro · This Mac</div></div></div>
              <div style="display:grid;grid-template-columns:1fr 1fr;gap:16px">${U2_USAGE[2].accounts[0].windows.map((w) => u2MeterBlock(w)).join('')}</div>
            </div>
            <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 20px">
              <div style="font-size:14px;font-weight:600;margin-bottom:8px">Next resets</div>
              <div class="row" style="justify-content:space-between;font-size:14px;color:${U2.sub}"><span>Weekly · Gemini Models</span><span style="color:${U2.text};font-weight:600">Sun, Dec 13 at 03:22 <span style="color:${U2.muted};font-weight:400">(1d 3h)</span></span></div>
            </div>
          </div>
        </div>`,
        { w: 1140, h: 700 },
      ),
    },
    {
      key: 'E', name: 'Readiness board (Ready / Tight / Exhausted)', from: 'new',
      desc: 'Groups accounts by usability right now instead of by agent: “Ready to use” on top with big remaining figures, “Low or burning fast” in the middle, and “Exhausted — coming back soon” at the bottom.',
      good: 'Answers “which account should I run my next thread on?” in one second.',
      cost: 'Splits an agent’s accounts across sections if one is full and another is empty.',
      mock: () => u2Sheet(
        u2Header('Usage', ['All machines'], u2Seg(['By readiness', 'By agent'], 'By readiness')),
        `<div style="max-width:1020px;margin:0 auto;padding:22px 24px;display:flex;flex-direction:column;gap:20px">
          <div>
            <div class="row g2" style="margin-bottom:10px">${u2Pill('Ready to use · 2 accounts', U2.green, { size: 13 })}</div>
            <div style="display:grid;grid-template-columns:1fr 1fr;gap:14px">
              ${[
                ['claude', U2_USAGE[0].accounts[0], 'Session 100% · Weekly 28% · Fable 93%', 28, U2.blue, 'Resets Sun 02:59'],
                ['antigravity', U2_USAGE[2].accounts[0], '5h Gemini 78% · Weekly Gemini 34% · Claude/GPT 100%', 34, U2.blue, 'Resets Sun 03:22'],
              ].map(([id, acc, sub, pct, col, rst]) => `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 18px">
                <div class="row g2" style="margin-bottom:10px">${u2AgentIcon(id, 22)}${u2Avatar(acc, 28)}<div class="grow" style="min-width:0"><div style="font-size:15px;font-weight:600" class="trunc">${acc.name}</div><div style="font-size:12.5px;color:${U2.muted}">${U2_AGENTS[id].name} · ${acc.plan}</div></div><span style="font-size:24px;font-weight:700">${pct}%</span></div>
                ${u2Bar(pct, col, { h: 10 })}
                <div class="row" style="justify-content:space-between;margin-top:9px;font-size:12.5px;color:${U2.muted}"><span>${sub}</span><span>${rst}</span></div>
              </div>`).join('')}
            </div>
          </div>
          <div>
            <div class="row g2" style="margin-bottom:10px">${u2Pill('Running low · 2 accounts', U2.amber, { size: 13 })}</div>
            <div style="display:grid;grid-template-columns:1fr 1fr;gap:14px">
              ${U2_USAGE[1].accounts.slice(0, 2).map((acc) => {
                const w = acc.windows[0];
                return `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 18px">
                  <div class="row g2" style="margin-bottom:10px">${u2AgentIcon('devin', 22)}${u2Avatar(acc, 28)}<div class="grow" style="min-width:0"><div style="font-size:15px;font-weight:600" class="trunc">${acc.name}</div><div style="font-size:12.5px;color:${U2.muted}">Devin · ${acc.plan}</div></div><span style="font-size:24px;font-weight:700;color:${U2.red}">${w.left}%</span></div>
                  ${u2Bar(w.left, U2.red, { h: 10 })}
                  <div class="row" style="justify-content:space-between;margin-top:9px;font-size:12.5px"><span style="color:${U2.red}">Runs out in ${w.runsOut}</span><span style="color:${U2.muted}">Resets Sun 13:00</span></div>
                </div>`;
              }).join('')}
            </div>
          </div>
          <div>
            <div class="row g2" style="margin-bottom:10px">${u2Pill('Exhausted · 1 account', U2.red, { size: 13 })}</div>
            <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:14px 18px;display:flex;align-items:center;gap:14px">
              ${u2AgentIcon('devin', 22)}${u2Avatar(U2_USAGE[1].accounts[2], 28)}<span style="font-size:15px;font-weight:600">ci-bot@northwind.dev</span><span style="font-size:13px;color:${U2.muted}">Devin · Max</span><span class="grow"></span>${u2Pill('Back in 1d 13h · Sun 13:00', U2.red, { size: 12.5 })}
            </div>
          </div>
        </div>`,
        { w: 1140, h: 700 },
      ),
    },
  ],
});

// Topic 3: Limit meters, pace warnings & colors.
const u2SampleMeters = [
  { label: 'Session', left: 100, status: 'ok', reset: '4h 59m', pacePct: 98 },
  { label: '5-hour · Gemini Models', left: 78, status: 'warn', reset: '4h 18m', runsOut: '2h 27m', pacePct: 86 },
  { label: 'Weekly', left: 4, status: 'critical', reset: '1d 13h', runsOut: '5h 27m', pacePct: 22 },
  { label: 'Weekly', left: 0, status: 'out', reset: '1d 13h', pacePct: 22 },
];

TOPICS.push({
  id: 'usage-meters', section: 'Usage', title: 'Limit meters, pace warnings & colors',
  size: 'medium', rec: 'A',
  now: '5 px bars with 10–11 px text and an unexplained grey vertical tick. Bright red triggers on <code>78% left</code> and <code>50% left</code> when burning ahead of pace (even without a “runs out” explanation), while Devin’s <code>2%</code> top tile is amber and <code>Used up</code> tints the entire empty track red.',
  nowImg: 'img/now-usage.jpg',
  issues: [
    'Bright red on “78% left” contradicts itself at a glance; red should mean critically low or out.',
    '5 px bars and 10–11 px labels are too thin to read quickly.',
    '“Used up” turns the whole track pink-red, making 0% look heavier than 4%.',
  ],
  options: [
    {
      key: 'A', name: 'Thick 10 px bar + 3-tier color (Blue / Amber / Red)', from: 'new',
      desc: '10 px rounded bar filled with % left, bold 16 px percentage, and clear 3-tier color: Blue when on pace, Amber when burning faster than pace (like 78% left running out in 2h 27m), and Red strictly for critically low (≤10%) or Used up (clean empty track + red badge).',
      good: 'Instant, intuitive color reading — red always means “almost out or empty”.',
      cost: 'Drops the pace tick from the bar itself (shows pace as text instead) unless combined with B.',
      mock: () => frame(`<div style="padding:20px 22px;background:${U2.bg};height:100%;display:grid;grid-template-columns:1fr 1fr;gap:14px;align-content:center;font-variant-numeric:tabular-nums">
        ${u2SampleMeters.map((w) => {
          const col = u2StatusColor(w.status);
          return `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:12px;padding:15px 16px">
            <div class="row" style="justify-content:space-between;margin-bottom:10px"><span style="font-size:13.5px;color:${U2.sub};font-weight:500">${w.label}</span>${w.status === 'out' ? u2Pill('Used up', U2.red, { size: 12 }) : `<span style="font-size:18px;font-weight:700;color:${w.status === 'ok' ? U2.text : col}">${w.left}% left</span>`}</div>
            ${u2Bar(w.left, col, { h: 10 })}
            <div class="row" style="justify-content:space-between;margin-top:9px;font-size:12.5px"><span style="color:${w.runsOut ? col : U2.muted}">${w.runsOut ? `Fast pace · runs out in ${w.runsOut}` : w.status === 'out' ? 'Empty until reset' : 'On pace'}</span><span style="color:${U2.muted}">↻ ${w.reset}</span></div>
          </div>`;
        }).join('')}
      </div>`, { w: 660, h: 340 }),
    },
    {
      key: 'B', name: '10 px bar with explicit Pace tick + always-shown Reset', from: 'agentZ pace tick, clarified',
      desc: 'Keeps the even-pace marker on a thicker 10 px bar, adds a tiny hover/legend cue, uses 3-tier colors, and ALWAYS displays Reset time on the left and Pace warning on the right so “resets in …” never disappears when burning fast.',
      good: 'Shows exact pace math visually without ever hiding when the window resets.',
      cost: 'Slightly taller meter block (two footer items).',
      mock: () => frame(`<div style="padding:20px 22px;background:${U2.bg};height:100%;display:grid;grid-template-columns:1fr 1fr;gap:14px;align-content:center;font-variant-numeric:tabular-nums">
        ${u2SampleMeters.map((w) => {
          const col = u2StatusColor(w.status);
          return `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:12px;padding:15px 16px">
            <div class="row" style="justify-content:space-between;margin-bottom:10px"><span style="font-size:13.5px;color:${U2.sub};font-weight:500">${w.label}</span><span style="font-size:17px;font-weight:700;color:${w.status === 'ok' ? U2.text : col}">${w.status === 'out' ? 'Used up' : `${w.left}% left`}</span></div>
            ${u2Bar(w.left, col, { h: 10, pacePct: w.pacePct })}
            <div class="row" style="justify-content:space-between;margin-top:10px;font-size:12.5px"><span style="color:${U2.muted}">Resets in ${w.reset}</span><span style="color:${w.runsOut ? col : U2.muted};font-weight:${w.runsOut ? 600 : 400}">${w.runsOut ? `Runs out in ${w.runsOut}` : 'Safe pace'}</span></div>
          </div>`;
        }).join('')}
      </div>`, { w: 660, h: 340 }),
    },
    {
      key: 'C', name: 'Segmented 10-cell block meter + status pill', from: 'new',
      desc: 'Ten crisp 10%-each blocks instead of a continuous thin bar, paired with a high-contrast status pill (`Ready`, `Runs out 2h 27m`, `Used up`). Easy to read 20%, 50%, 80% at a glance.',
      good: 'Chunky and tactile; immediately shows remaining headroom in 10% increments.',
      cost: 'Less exact for small single-digit numbers (4% vs 3%).',
      mock: () => frame(`<div style="padding:20px 22px;background:${U2.bg};height:100%;display:grid;grid-template-columns:1fr 1fr;gap:14px;align-content:center;font-variant-numeric:tabular-nums">
        ${u2SampleMeters.map((w) => {
          const col = u2StatusColor(w.status);
          const lit = w.left === 0 ? 0 : Math.max(1, Math.round(w.left / 10));
          return `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:12px;padding:15px 16px">
            <div class="row" style="justify-content:space-between;margin-bottom:10px"><span style="font-size:13.5px;color:${U2.sub};font-weight:500">${w.label}</span><span style="font-size:17px;font-weight:700;color:${w.status === 'ok' ? U2.text : col}">${w.status === 'out' ? '0%' : `${w.left}%`}</span></div>
            <div style="display:grid;grid-template-columns:repeat(10,1fr);gap:4px;height:12px">${Array.from({ length: 10 }, (_, i) => `<span style="border-radius:3px;background:${i < lit ? col : 'rgba(255,255,255,.09)'}"></span>`).join('')}</div>
            <div class="row" style="justify-content:space-between;margin-top:10px;font-size:12px">${u2Pill(w.status === 'out' ? 'Used up' : w.runsOut ? `Runs out ${w.runsOut}` : 'On pace', w.status === 'ok' ? U2.green : col, { size: 11.5 })}<span style="color:${U2.muted}">↻ ${w.reset}</span></div>
          </div>`;
        }).join('')}
      </div>`, { w: 660, h: 340 }),
    },
    {
      key: 'D', name: 'Circular ring gauges with centered %', from: 'macOS Battery / Activity style',
      desc: 'A 50 px circular ring per window with bold centered percentage, and the window name + reset/pace text cleanly beside it in 13–14 px.',
      good: 'Big visual focal point for each window; scales gracefully from 1 to 4 windows.',
      cost: 'Harder to compare lengths horizontally than straight bars.',
      mock: () => frame(`<div style="padding:20px 22px;background:${U2.bg};height:100%;display:grid;grid-template-columns:1fr 1fr;gap:14px;align-content:center;font-variant-numeric:tabular-nums">
        ${u2SampleMeters.map((w) => {
          const col = u2StatusColor(w.status);
          return `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:12px;padding:16px 18px;display:flex;align-items:center;gap:16px">
            ${u2Ring(w.left, col, { size: 54, stroke: 6, label: w.status === 'out' ? 'Out' : `${w.left}%` })}
            <div style="min-width:0">
              <div style="font-size:14.5px;font-weight:600;color:${U2.text}" class="trunc">${w.label}</div>
              <div style="font-size:13px;color:${w.runsOut ? col : U2.sub};margin-top:4px">${w.runsOut ? `Runs out in ${w.runsOut}` : w.status === 'out' ? 'Used up' : 'On pace'}</div>
              <div style="font-size:12.5px;color:${U2.muted};margin-top:2px">Resets in ${w.reset}</div>
            </div>
          </div>`;
        }).join('')}
      </div>`, { w: 660, h: 340 }),
    },
  ],
});

// Topic 4: Limit windows timeline / reset schedule.
const u2TimelineAccounts = [
  { agent: 'claude', name: 'alex.work@northwind.dev', win: 'Weekly', left: 28, status: 'ok', reset: '1d 3h', at: 'Sun, Dec 13 · 02:59', hours: 27, next: 'Dec 20, 02:59' },
  { agent: 'antigravity', name: 'personal@northwind.dev', win: 'Weekly · Gemini', left: 34, status: 'ok', reset: '1d 3h', at: 'Sun, Dec 13 · 03:22', hours: 27.4, next: 'Dec 20, 03:22' },
  { agent: 'devin', name: 'work@northwind.dev', win: 'Weekly', left: 4, status: 'critical', reset: '1d 13h', at: 'Sun, Dec 13 · 13:00', hours: 37, next: 'Dec 20, 13:00' },
  { agent: 'devin', name: 'ops@northwind.dev', win: 'Weekly', left: 3, status: 'critical', reset: '1d 13h', at: 'Sun, Dec 13 · 13:00', hours: 37, next: 'Dec 20, 13:00' },
  { agent: 'devin', name: 'ci-bot@northwind.dev', win: 'Weekly', left: 0, status: 'out', reset: '1d 13h', at: 'Sun, Dec 13 · 13:00', hours: 37, next: 'Dec 20, 13:00' },
];

TOPICS.push({
  id: 'usage-timeline', section: 'Usage', title: 'Limit windows timeline & reset schedule',
  size: 'wide', rec: 'B',
  now: 'A 14-day calendar grid starting today. Bars fill with <i>what’s used</i> (opposite of the bars above), so weekly windows that opened 5–6 days ago clip their fill off-screen — Claude’s <code>93% left</code> and Antigravity’s <code>34% left</code> look identically empty. Emails truncate at 168 px, the “now” line cuts through floating labels, Claude shows Fable (93%) instead of Weekly (28%), and 80% of the chart is two empty future weeks.',
  nowImg: 'img/now-timeline.jpg',
  issues: [
    'Inverted fill direction (used vs left) plus off-screen clipping makes 34% left and 93% left look identical.',
    '168 px account column truncates every email; “now” line slices through labels above short bars.',
    '80% of the width goes to empty dashed future boxes while today’s active window is squeezed into 15%.',
  ],
  options: [
    {
      key: 'A', name: '7-day rolling window (starts 2d ago) + % left fill', from: 'Timeline, fixed',
      desc: 'Shows 2 days back + 7 days ahead (9 days instead of 14) so active windows have real width. Bars fill consistently with % left, account column widens to 250 px with 24 px avatars, labels sit cleanly beside short bars (never under the “now” line), and the tightest weekly window (Weekly 28%) is shown.',
      good: 'Keeps a calendar timeline while fixing every visual bug and readability issue.',
      cost: 'Only looks 1 week ahead instead of 2.',
      mock: () => {
        const days = ['Wed 9', 'Thu 10', 'Fri 11', 'Sat 12', 'Sun 13', 'Mon 14', 'Tue 15', 'Wed 16', 'Thu 17'];
        const nowPct = (2.92 / 9) * 100;
        return frame(`<div style="background:${U2.bg};padding:22px 24px;height:100%;font-variant-numeric:tabular-nums">
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;overflow:hidden">
            <div class="row" style="padding:16px 20px;border-bottom:1px solid ${U2.lineSoft}">
              <div><div style="font-size:17px;font-weight:700">Limit windows</div><div style="font-size:13px;color:${U2.muted}">Dec 9 – Dec 17 · filled with what’s left</div></div>
              <span class="grow"></span>${u2Seg(['Weekly', '5-hour'], 'Weekly')}
            </div>
            <div style="display:grid;grid-template-columns:250px 1fr;border-bottom:1px solid ${U2.lineSoft};padding:10px 0;font-size:12.5px;color:${U2.muted}">
              <div style="padding-left:20px;font-weight:600">Account</div>
              <div style="display:grid;grid-template-columns:repeat(9,1fr);text-align:center">${days.map((d, i) => `<span style="${i === 2 ? `color:${U2.blue};font-weight:700` : ''}">${d}</span>`).join('')}</div>
            </div>
            ${u2TimelineAccounts.map((a, idx) => {
              const endPct = ((3 + a.hours / 24) / 9) * 100;
              const col = u2StatusColor(a.status);
              return `<div style="display:grid;grid-template-columns:250px 1fr;align-items:center;height:56px;${idx ? `border-top:1px solid ${U2.lineSoft}` : ''}">
                <div class="row g2" style="padding:0 14px 0 20px;min-width:0">${u2AgentIcon(a.agent, 22)}<div style="min-width:0"><div style="font-size:13.5px;font-weight:600" class="trunc">${a.name}</div><div style="font-size:12px;color:${U2.muted}">${a.win}</div></div></div>
                <div style="position:relative;height:100%">
                  <span style="position:absolute;left:${nowPct.toFixed(1)}%;top:0;bottom:0;width:1.5px;background:rgba(110,180,247,.45);z-index:2"></span>
                  <div style="position:absolute;left:0;top:15px;width:${endPct.toFixed(1)}%;height:26px;border-radius:0 8px 8px 0;background:rgba(255,255,255,.05);border:1px solid ${col};border-left:none;overflow:hidden">
                    ${a.left > 0 ? `<div style="height:100%;width:${a.left}%;background:${col};opacity:.32"></div>` : ''}
                  </div>
                  <span style="position:absolute;left:${(endPct + 1.5).toFixed(1)}%;top:19px;font-size:13px;font-weight:600;color:${a.status === 'ok' ? U2.text : col};white-space:nowrap">${a.status === 'out' ? 'Used up' : `${a.left}% left`} <span style="color:${U2.muted};font-weight:400">· resets ${a.reset}</span></span>
                </div>
              </div>`;
            }).join('')}
          </div>
        </div>`, { w: 1100, h: 460 });
      },
    },
    {
      key: 'B', name: 'Chronological “Next resets” agenda', from: 'new',
      desc: 'Replaces the wide Gantt grid with a clean reset schedule grouped by day (“Sun, Dec 13”, “Sun, Dec 20”). Shows exact reset time, full account name, agent icon, and a clear remaining-quota pill. Accounts resetting together sit right next to each other.',
      good: 'Zero clipping, zero truncated emails, zero wasted width — answers “when do my accounts come back?” instantly.',
      cost: 'Doesn’t draw a visual horizontal calendar bar.',
      mock: () => frame(`<div style="background:${U2.bg};padding:22px 24px;height:100%;font-variant-numeric:tabular-nums">
        <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;overflow:hidden">
          <div class="row" style="padding:16px 20px;border-bottom:1px solid ${U2.lineSoft}">
            <div><div style="font-size:17px;font-weight:700">Upcoming resets</div><div style="font-size:13px;color:${U2.muted}">Grouped by when each account comes back</div></div>
            <span class="grow"></span>${u2Seg(['Weekly', '5-hour'], 'Weekly')}
          </div>
          <div style="padding:16px 20px;display:flex;flex-direction:column;gap:14px">
            <div style="font-size:13px;font-weight:700;text-transform:uppercase;letter-spacing:.06em;color:${U2.blue}">Sun, Dec 13 · tomorrow</div>
            <div style="display:flex;flex-direction:column;gap:8px">
              ${u2TimelineAccounts.map((a) => {
                const col = u2StatusColor(a.status);
                return `<div style="display:flex;align-items:center;gap:16px;padding:11px 14px;border-radius:10px;background:${U2.canvas};border:1px solid ${U2.lineSoft}">
                  <span style="width:62px;font-size:14.5px;font-weight:700;color:${U2.text};flex:none">${a.at.split('· ')[1]}</span>
                  ${u2AgentIcon(a.agent, 22)}
                  <div class="grow" style="min-width:0"><span style="font-size:14.5px;font-weight:600;color:${U2.text}">${a.name}</span> <span style="font-size:13px;color:${U2.muted};margin-left:8px">${a.win}</span></div>
                  ${u2Pill(a.status === 'out' ? 'Used up' : `${a.left}% left`, a.status === 'ok' ? U2.blue : col, { size: 12.5 })}
                  <span style="width:92px;text-align:right;font-size:13px;color:${U2.sub}">in ${a.reset}</span>
                </div>`;
              }).join('')}
            </div>
          </div>
        </div>
      </div>`, { w: 1100, h: 460 }),
    },
    {
      key: 'C', name: 'Countdown tracks from Now → Reset', from: 'new (relative timeline)',
      desc: 'X-axis is time from now (`Now`, `+12h`, `+1d`, `+2d`, `+3d`, `+5d`, `+7d`). Every account’s bar starts cleanly at Now on the left and stops at its reset time — accounts that come back together end on the exact same vertical line, with zero off-screen clipping.',
      good: 'Visual alignment of resets AND 100% of the chart width is useful.',
      cost: 'Doesn’t show future week-2 dashed repeats.',
      mock: () => {
        const marks = [['Now', 0], ['+12h', 12], ['+1d', 24], ['+2d', 48], ['+3d', 72], ['+5d', 120], ['+7d', 168]];
        return frame(`<div style="background:${U2.bg};padding:22px 24px;height:100%;font-variant-numeric:tabular-nums">
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;overflow:hidden">
            <div class="row" style="padding:16px 20px;border-bottom:1px solid ${U2.lineSoft}">
              <div><div style="font-size:17px;font-weight:700">Time until reset</div><div style="font-size:13px;color:${U2.muted}">Bars end together when accounts reset together</div></div>
              <span class="grow"></span>${u2Seg(['Weekly', '5-hour'], 'Weekly')}
            </div>
            <div style="display:grid;grid-template-columns:260px 1fr;padding:10px 20px;border-bottom:1px solid ${U2.lineSoft};font-size:12.5px;color:${U2.muted}">
              <div style="font-weight:600">Account</div>
              <div style="position:relative;height:18px">${marks.map(([lbl, hr]) => `<span style="position:absolute;left:${((hr / 168) * 100).toFixed(1)}%;transform:${hr === 0 ? 'none' : hr === 168 ? 'translateX(-100%)' : 'translateX(-50%)'};${hr === 0 ? `color:${U2.blue};font-weight:700` : ''}">${lbl}</span>`).join('')}</div>
            </div>
            ${u2TimelineAccounts.map((a, idx) => {
              const col = u2StatusColor(a.status);
              const wPct = Math.max(12, (a.hours / 168) * 100);
              return `<div style="display:grid;grid-template-columns:260px 1fr;align-items:center;height:54px;padding:0 20px;${idx ? `border-top:1px solid ${U2.lineSoft}` : ''}">
                <div class="row g2" style="min-width:0;padding-right:12px">${u2AgentIcon(a.agent, 22)}<div style="min-width:0"><div style="font-size:13.5px;font-weight:600" class="trunc">${a.name}</div><div style="font-size:12px;color:${U2.muted}">${a.win}</div></div></div>
                <div style="position:relative;height:28px;display:flex;align-items:center">
                  <div style="width:${wPct.toFixed(1)}%;height:24px;border-radius:8px;background:rgba(255,255,255,.06);border:1.5px solid ${col};overflow:hidden;position:relative;flex:none">
                    ${a.left > 0 ? `<div style="height:100%;width:${a.left}%;background:${col};opacity:.35"></div>` : ''}
                  </div>
                  <span style="margin-left:12px;font-size:13px;font-weight:600;color:${a.status === 'ok' ? U2.text : col};white-space:nowrap">${a.status === 'out' ? 'Used up' : `${a.left}% left`} <span style="color:${U2.muted};font-weight:400">· ${a.at}</span></span>
                </div>
              </div>`;
            }).join('')}
          </div>
        </div>`, { w: 1100, h: 460 });
      },
    },
    {
      key: 'D', name: 'Move reset schedule into its own tab', from: 't3code / segmented sheet views',
      desc: 'Adds an Accounts | Reset schedule switch in the Usage header. The main Usage view stays completely focused on big, readable account limits, while Reset schedule gets the entire sheet height when you want it.',
      good: 'Cuts the Usage page height in half and eliminates scrolling past a duplicate list.',
      cost: 'One click to check upcoming reset alignment.',
      mock: () => u2Sheet(
        u2Header('Usage', ['All machines'], u2Seg(['Accounts', 'Reset schedule'], 'Reset schedule')),
        `<div style="max-width:1020px;margin:0 auto;padding:24px;display:flex;flex-direction:column;gap:18px">
          <div class="row" style="justify-content:space-between"><div><div style="font-size:20px;font-weight:700">Reset schedule</div><div style="font-size:13.5px;color:${U2.muted}">Every account’s next weekly reset, in order</div></div>${u2Seg(['Weekly', '5-hour'], 'Weekly')}</div>
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 20px;display:flex;flex-direction:column;gap:10px">
            <div style="font-size:13px;font-weight:700;color:${U2.blue};text-transform:uppercase;letter-spacing:.06em;margin-bottom:2px">Sun, Dec 13</div>
            ${u2TimelineAccounts.map((a) => `<div style="display:flex;align-items:center;gap:14px;padding:12px 14px;border-radius:10px;background:${U2.canvas};border:1px solid ${U2.lineSoft}">
              <span style="width:62px;font-size:15px;font-weight:700">${a.at.split('· ')[1]}</span>${u2AgentIcon(a.agent, 22)}<span style="font-size:15px;font-weight:600" class="grow">${a.name} <span style="font-size:13px;color:${U2.muted};font-weight:400">· ${a.win}</span></span>${u2Pill(a.status === 'out' ? 'Used up' : `${a.left}% left`, u2StatusColor(a.status), { size: 13 })}<span style="width:90px;text-align:right;font-size:13.5px;color:${U2.sub}">in ${a.reset}</span>
            </div>`).join('')}
          </div>
        </div>`,
        { w: 1100, h: 510 },
      ),
    },
  ],
});
