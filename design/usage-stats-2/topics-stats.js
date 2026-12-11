// Topics 5–8: Stats overview layout, hourly/daily chart, token mix, and breakdown table.

const u2StatsHeader = (rightExtra = '') => u2Header(
  'Stats',
  ['All machines', 'All agents'],
  `<div class="row" style="gap:10px">
    <span style="font-size:12.5px;color:${U2.muted}">${U2_STATS.rangeLabel}</span>
    ${u2Seg(['24h', '7d', '30d', '90d'], '24h', { size: 12.5, pad: '4px 9px' })}
    ${u2Seg(['Cost', 'Tokens'], 'Tokens', { size: 12.5, pad: '4px 10px' })}
    ${rightExtra}
  </div>`,
);

// Topic 5: Stats overview & page layout.
TOPICS.push({
  id: 'stats-overview', section: 'Stats', title: 'Stats overview & page layout',
  size: 'wide', rec: 'A',
  now: 'Five identical hollow 1 px tiles with tiny 11 px labels and 20 px values stretched across 1,400 px, a flat 210 × 1,350 px bar chart, a monochrome grey noodle bar, and a wide sparse table with values 1,100 px away from row names.',
  nowImg: 'img/now-stats.jpg',
  issues: [
    'All 5 KPI cards look identical and hollow, with miniature 20 px values floating in empty boxes.',
    'The chart is 6.5× wider than it is tall with faint invisible gridlines.',
    'Nothing connects the wide Breakdown table to the token mix or agent totals.',
  ],
  options: [
    {
      key: 'A', name: 'Hero primary tile + 4 crisp stat cards (1,040 px canvas)', from: 'new',
      desc: 'Leads with a larger accented hero card for the active metric (`2.01B` tokens or `$295.50` cost at 34 px bold, with the other figure right below it), beside 4 elevated secondary tiles (24 px bold, 13 px labels), followed by a taller framed chart and compact breakdown.',
      good: 'Instant hierarchy — your eye lands on the primary figure first, then the chart.',
      cost: 'Still stacks chart, token mix, and breakdown vertically.',
      mock: () => u2Sheet(
        u2StatsHeader(),
        `<div style="max-width:1020px;margin:0 auto;padding:22px 24px;display:flex;flex-direction:column;gap:18px">
          <div style="display:grid;grid-template-columns:1.5fr repeat(4,1fr);gap:12px">
            <div style="background:linear-gradient(135deg,rgba(110,180,247,.14),rgba(42,47,56,.95));border:1px solid rgba(110,180,247,.32);border-radius:14px;padding:16px 18px">
              <div style="font-size:13px;font-weight:600;color:${U2.blue}">Tokens processed</div>
              <div style="font-size:34px;font-weight:700;line-height:1.15;margin:4px 0">${U2_STATS.tokens}</div>
              <div style="font-size:13px;color:${U2.sub}">≈ ${U2_STATS.cost} API estimate</div>
            </div>
            ${[
              ['Cost (API est.)', U2_STATS.cost, 'Published rates', U2.text],
              ['Sessions', U2_STATS.sessions, '3 agents active', U2.text],
              ['Cache hit', U2_STATS.cacheHit, '1.94B cached', U2.green],
              ['Cache savings', U2_STATS.cacheSavings, 'vs uncached input', U2.green],
            ].map(([lbl, val, sub, col]) => `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 16px">
              <div style="font-size:13px;color:${U2.muted};font-weight:500">${lbl}</div>
              <div style="font-size:26px;font-weight:700;line-height:1.2;margin:6px 0 4px;color:${col}">${val}</div>
              <div style="font-size:12px;color:${U2.muted}">${sub}</div>
            </div>`).join('')}
          </div>
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 20px">
            <div class="row" style="margin-bottom:10px"><span style="font-size:16px;font-weight:700">Hourly tokens</span><span class="grow"></span><div class="row" style="gap:14px;font-size:13px;color:${U2.sub}">${U2_STATS.agentTotals.map((a) => `<span class="row g1"><span style="width:9px;height:9px;border-radius:50%;background:${U2_AGENTS[a.id].color};display:inline-block"></span>${U2_AGENTS[a.id].short} <b style="color:${U2.text}">${a.tokens}</b></span>`).join('')}</div></div>
            ${u2HourlyBarsSvg({ w: 940, h: 230 })}
          </div>
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:14px 18px;display:flex;align-items:center;gap:20px">
            <span style="font-size:14px;font-weight:600;flex:none">Token mix</span>
            <div style="flex:1;height:12px;border-radius:999px;overflow:hidden;display:flex;gap:2px">${U2_STATS.tokenTypes.map((t) => `<span style="width:${Math.max(t.pct, 1.5)}%;background:${t.color};border-radius:2px"></span>`).join('')}</div>
            <div class="row" style="gap:14px;font-size:12.5px;color:${U2.sub};flex:none">${U2_STATS.tokenTypes.map((t) => `<span class="row g1"><span style="width:8px;height:8px;border-radius:50%;background:${t.color};display:inline-block"></span>${t.name} <b style="color:${U2.text}">${t.value}</b></span>`).join('')}</div>
          </div>
        </div>`,
        { w: 1140, h: 700 },
      ),
    },
    {
      key: 'B', name: 'Two-column hero: Summary + Agents beside chart', from: 't3code UsagePage, enlarged',
      desc: 'Left column (320 px) puts the big 38 px total, cache hit/savings pills, and an agent leaderboard with bars; right column gives the hourly/daily chart a clean ~2.6:1 proportion instead of a flat 6.5:1 ribbon.',
      good: 'The chart finally has natural proportions, and you see the agent split immediately without scrolling.',
      cost: 'Less horizontal width for 90-day daily bars than full-width.',
      mock: () => u2Sheet(
        u2StatsHeader(),
        `<div style="max-width:1040px;margin:0 auto;padding:22px 24px;display:flex;flex-direction:column;gap:18px">
          <div style="display:grid;grid-template-columns:320px 1fr;gap:18px;align-items:stretch">
            <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:20px;display:flex;flex-direction:column;gap:16px">
              <div>
                <div style="font-size:13px;font-weight:600;color:${U2.muted};text-transform:uppercase;letter-spacing:.05em">Total tokens · 24h</div>
                <div style="font-size:38px;font-weight:700;line-height:1.1;margin:6px 0">${U2_STATS.tokens}</div>
                <div style="font-size:14px;color:${U2.sub}">${U2_STATS.cost} API est. · ${U2_STATS.sessions} sessions</div>
              </div>
              <div class="row g2">${u2Pill('97% cache hit', U2.green, { size: 12.5 })}${u2Pill('$2,942 saved', U2.blue, { size: 12.5 })}</div>
              <div style="border-top:1px solid ${U2.lineSoft};padding-top:14px;display:flex;flex-direction:column;gap:12px">
                ${U2_STATS.agentTotals.map((a) => `<div>
                  <div class="row" style="justify-content:space-between;font-size:13.5px;margin-bottom:5px"><span class="row g2">${u2AgentIcon(a.id, 18)}<span style="font-weight:600">${U2_AGENTS[a.id].short}</span></span><span><b>${a.tokens}</b> <span style="color:${U2.muted}">(${a.share}%)</span></span></div>
                  ${u2Bar(a.share, U2_AGENTS[a.id].color, { h: 7 })}
                </div>`).join('')}
              </div>
            </div>
            <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:20px;display:flex;flex-direction:column">
              <div class="row" style="margin-bottom:12px"><span style="font-size:16px;font-weight:700">Hourly tokens</span><span class="grow"></span><span style="font-size:13px;color:${U2.muted}">Peak 276M at 03:00</span></div>
              <div class="grow" style="display:flex;align-items:center">${u2HourlyBarsSvg({ w: 620, h: 265 })}</div>
            </div>
          </div>
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 20px">
            <div class="row" style="margin-bottom:10px"><span style="font-size:16px;font-weight:700">Breakdown</span><span class="grow"></span>${u2Seg(['Model', 'Agent', 'Account', 'Machine', 'Project'], 'Model', { size: 12.5, pad: '4px 10px' })}</div>
            ${U2_STATS.modelRows.slice(0, 3).map((r) => `<div style="display:flex;align-items:center;gap:14px;padding:9px 0;border-top:1px solid ${U2.lineSoft};font-size:14px">${u2AgentIcon(r.agent, 20)}<span style="font-weight:600" class="grow">${r.name} <span style="color:${U2.muted};font-weight:400;font-size:13px">· ${r.sub}</span></span><span style="width:90px;text-align:right;font-weight:600">${r.cost}</span><span style="width:80px;text-align:right;color:${U2.sub}">${r.tokens}</span><span style="width:65px;text-align:right;color:${U2.green}">${r.hit}</span></div>`).join('')}
          </div>
        </div>`,
        { w: 1140, h: 700 },
      ),
    },
    {
      key: 'C', name: 'Single unified KPI band (no 5 hollow boxes)', from: 'Stripe / Linear analytics',
      desc: 'Replaces the five boxed KPI tiles with one elevated summary band split by crisp vertical hairlines, bold 32 px numerals, and green highlights for cache efficiency.',
      good: 'Far cleaner and calmer than five repeating boxes.',
      cost: 'All five numbers carry equal visual weight.',
      mock: () => u2Sheet(
        u2StatsHeader(),
        `<div style="max-width:1020px;margin:0 auto;padding:22px 24px;display:flex;flex-direction:column;gap:18px">
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 8px;display:grid;grid-template-columns:repeat(5,1fr)">
            ${[
              ['Cost (API est.)', U2_STATS.cost, U2.text],
              ['Tokens', U2_STATS.tokens, U2.text],
              ['Sessions', U2_STATS.sessions, U2.text],
              ['Cache hit', U2_STATS.cacheHit, U2.green],
              ['Cache savings', U2_STATS.cacheSavings, U2.green],
            ].map(([lbl, val, col], i) => `<div style="padding:2px 20px;${i ? `border-left:1px solid ${U2.lineSoft}` : ''}">
              <div style="font-size:12.5px;font-weight:600;text-transform:uppercase;letter-spacing:.05em;color:${U2.muted}">${lbl}</div>
              <div style="font-size:30px;font-weight:700;line-height:1.2;margin-top:6px;color:${col}">${val}</div>
            </div>`).join('')}
          </div>
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 20px">
            <div class="row" style="margin-bottom:10px"><span style="font-size:16px;font-weight:700">Hourly tokens</span><span class="grow"></span><div class="row" style="gap:14px;font-size:13px;color:${U2.sub}">${U2_STATS.agentTotals.map((a) => `<span class="row g1"><span style="width:9px;height:9px;border-radius:50%;background:${U2_AGENTS[a.id].color};display:inline-block"></span>${U2_AGENTS[a.id].short}</span>`).join('')}</div></div>
            ${u2HourlyBarsSvg({ w: 940, h: 245 })}
          </div>
        </div>`,
        { w: 1140, h: 550 },
      ),
    },
    {
      key: 'D', name: 'Chart on top, Breakdown & Token mix side-by-side', from: 'new',
      desc: 'Puts the KPI band and full-width chart on top, then places the Breakdown table (62% width) beside a dedicated Token mix & Cache card (38% width) so neither stretches across empty space.',
      good: 'Eliminates the 1,100 px empty gap in Breakdown AND gives Token mix room to be readable.',
      cost: 'Breakdown rows have slightly less room for very long project paths.',
      mock: () => u2Sheet(
        u2StatsHeader(),
        `<div style="max-width:1040px;margin:0 auto;padding:20px 24px;display:flex;flex-direction:column;gap:16px">
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 20px">
            <div class="row" style="gap:28px;margin-bottom:14px;padding-bottom:14px;border-bottom:1px solid ${U2.lineSoft}">
              ${[['Tokens', U2_STATS.tokens, U2.text], ['Cost est.', U2_STATS.cost, U2.text], ['Sessions', U2_STATS.sessions, U2.text], ['Cache hit', U2_STATS.cacheHit, U2.green], ['Saved', U2_STATS.cacheSavings, U2.green]].map(([l, v, c]) => `<div><div style="font-size:12px;color:${U2.muted}">${l}</div><div style="font-size:24px;font-weight:700;color:${c}">${v}</div></div>`).join('')}
              <span class="grow"></span>
              <div class="row" style="gap:12px;font-size:13px;color:${U2.sub}">${U2_STATS.agentTotals.map((a) => `<span class="row g1"><span style="width:9px;height:9px;border-radius:50%;background:${U2_AGENTS[a.id].color};display:inline-block"></span>${U2_AGENTS[a.id].short}</span>`).join('')}</div>
            </div>
            ${u2HourlyBarsSvg({ w: 960, h: 205 })}
          </div>
          <div style="display:grid;grid-template-columns:1.55fr 1fr;gap:16px">
            <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 18px">
              <div class="row" style="margin-bottom:10px"><span style="font-size:15.5px;font-weight:700">Breakdown</span><span class="grow"></span>${u2Seg(['Model', 'Agent', 'Project'], 'Model', { size: 12, pad: '3px 9px' })}</div>
              ${U2_STATS.modelRows.map((r) => `<div style="position:relative;padding:9px 10px;border-radius:8px;margin-top:4px;overflow:hidden;display:flex;align-items:center;gap:10px;font-size:13.5px">
                <span style="position:absolute;left:0;top:0;bottom:0;width:${r.share}%;background:rgba(110,180,247,.1);pointer-events:none"></span>
                ${u2AgentIcon(r.agent, 18)}<span style="font-weight:600;position:relative" class="grow trunc">${r.name}</span><span style="font-weight:700;position:relative">${r.cost}</span><span style="color:${U2.sub};width:58px;text-align:right;position:relative">${r.tokens}</span>
              </div>`).join('')}
            </div>
            <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 18px;display:flex;flex-direction:column;gap:12px">
              <div style="font-size:15.5px;font-weight:700">Tokens by type</div>
              ${U2_STATS.tokenTypes.map((t) => `<div>
                <div class="row" style="justify-content:space-between;font-size:13.5px;margin-bottom:4px"><span class="row g2"><span style="width:9px;height:9px;border-radius:3px;background:${t.color};display:inline-block"></span><span style="color:${U2.sub}">${t.name}</span></span><span><b>${t.value}</b> <span style="color:${U2.muted};font-size:12px">${t.pct}%</span></span></div>
                ${u2Bar(Math.max(t.pct, 2), t.color, { h: 7 })}
              </div>`).join('')}
            </div>
          </div>
        </div>`,
        { w: 1140, h: 700 },
      ),
    },
  ],
});

// Topic 6: Activity chart (Hourly / Daily).
TOPICS.push({
  id: 'stats-chart', section: 'Stats', title: 'Activity chart (Hourly / Daily)',
  size: 'medium', rec: 'A',
  now: '210 px tall stretched across 1,350 px, nearly invisible gridlines, raw max ticks (<code>276M</code> / <code>138M</code>) in 10 px, only three X-axis labels (<code>00:00</code>, <code>12:00</code>, <code>23:00</code>), sharp unrounded bars, and no baseline under empty hours.',
  nowImg: 'img/now-stats.jpg',
  issues: [
    'With only 3 X-axis labels across 24 bars, you have to count bars to tell when a spike occurred.',
    'Gridlines are practically invisible and empty hours have no baseline.',
    'The legend only names the agents without showing each agent’s total.',
  ],
  options: [
    {
      key: 'A', name: 'Taller rounded bars + visible gridlines, 4h ticks & totals in legend', from: 'ccusage / modern billing charts',
      desc: 'Framed 260 px chart with visible dashed horizontal gridlines at clean round ticks (`0`, `100M`, `200M`, `300M`) in 12 px, X-axis ticks every 4 hours, subtle rounded bar tops, crisp baseline, and agent totals right in the legend.',
      good: 'Immediately readable time and scale; legend carries useful numbers.',
      cost: 'Slightly taller vertical footprint (+50 px).',
      mock: () => frame(`<div style="background:${U2.bg};padding:18px 20px;height:100%;font-variant-numeric:tabular-nums">
        <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 20px">
          <div class="row" style="margin-bottom:10px;gap:12px"><span style="font-size:16px;font-weight:700">Hourly tokens</span><span class="grow"></span><div class="row" style="gap:14px;font-size:13px;color:${U2.sub}">${U2_STATS.agentTotals.map((a) => `<span class="row g1"><span style="width:9px;height:9px;border-radius:50%;background:${U2_AGENTS[a.id].color};display:inline-block"></span>${U2_AGENTS[a.id].short} <b style="color:${U2.text}">${a.tokens}</b></span>`).join('')}</div></div>
          ${u2HourlyBarsSvg({ w: 620, h: 245 })}
        </div>
      </div>`, { w: 700, h: 350 }),
    },
    {
      key: 'B', name: 'Smooth stacked area chart', from: 't3code / Vercel analytics',
      desc: 'Smooth area curves per agent with soft translucent fills and crisp strokes, round gridlines, 4-hour ticks, and agent totals in the legend.',
      good: 'Calmer, softer visual feel than dense vertical bars.',
      cost: 'Individual quiet hours (like 10:00 or 17:00) blend slightly across neighbors.',
      mock: () => {
        const w = 620, h = 245, padL = 48, padR = 14, padT = 18, padB = 28;
        const pw = w - padL - padR, ph = h - padT - padB, peak = 300;
        const pts = (fn) => U2_STATS.hours.map((hr, i) => [padL + (i / 23) * pw, padT + ph - (fn(hr) / peak) * ph]);
        const s1 = pts((r) => r[0]);
        const s2 = pts((r) => r[0] + r[1]);
        const s3 = pts((r) => r[0] + r[1] + r[2]);
        const poly = (top, bot) => `${top.map((p) => p.map((n) => n.toFixed(1)).join(',')).join(' ')} ${bot.slice().reverse().map((p) => p.map((n) => n.toFixed(1)).join(',')).join(' ')}`;
        const base = U2_STATS.hours.map((_, i) => [padL + (i / 23) * pw, padT + ph]);
        const grid = [0, 100, 200, 300].map((v) => {
          const y = padT + ph - (v / peak) * ph;
          return `<line x1="${padL}" y1="${y}" x2="${w - padR}" y2="${y}" stroke="${v ? 'rgba(255,255,255,.08)' : 'rgba(255,255,255,.18)'}" ${v ? 'stroke-dasharray="4 4"' : ''}/><text x="${padL - 10}" y="${y + 4}" text-anchor="end" fill="${U2.muted}" font-size="12">${v ? `${v}M` : '0'}</text>`;
        }).join('');
        const xLbl = [0, 4, 8, 12, 16, 20, 23].map((hr) => `<text x="${(padL + (hr / 23) * pw).toFixed(1)}" y="${h - 6}" text-anchor="middle" fill="${U2.muted}" font-size="12">${String(hr).padStart(2, '0')}:00</text>`).join('');
        return frame(`<div style="background:${U2.bg};padding:18px 20px;height:100%;font-variant-numeric:tabular-nums">
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 20px">
            <div class="row" style="margin-bottom:10px"><span style="font-size:16px;font-weight:700">Hourly tokens</span><span class="grow"></span><div class="row" style="gap:14px;font-size:13px;color:${U2.sub}">${U2_STATS.agentTotals.map((a) => `<span class="row g1"><span style="width:9px;height:9px;border-radius:50%;background:${U2_AGENTS[a.id].color};display:inline-block"></span>${U2_AGENTS[a.id].short}</span>`).join('')}</div></div>
            <svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" style="display:block;width:100%;height:auto">
              ${grid}
              <polygon points="${poly(s3, s2)}" fill="${U2_AGENTS.devin.color}" opacity=".35"/>
              <polygon points="${poly(s2, s1)}" fill="${U2_AGENTS.antigravity.color}" opacity=".45"/>
              <polygon points="${poly(s1, base)}" fill="${U2_AGENTS.claude.color}" opacity=".42"/>
              <polyline points="${s3.map((p) => p.map((n) => n.toFixed(1)).join(',')).join(' ')}" fill="none" stroke="${U2_AGENTS.devin.color}" stroke-width="2"/>
              <polyline points="${s1.map((p) => p.map((n) => n.toFixed(1)).join(',')).join(' ')}" fill="none" stroke="${U2_AGENTS.claude.color}" stroke-width="2"/>
              ${xLbl}
            </svg>
          </div>
        </div>`, { w: 700, h: 350 });
      },
    },
    {
      key: 'C', name: 'Bars with Peak callout & clickable agent pills', from: 'new',
      desc: 'Stacked bars with a direct callout pin on the highest hour (`Peak 03:00 · 276M`) so the main spike is legible without hovering, plus clickable legend pills to solo one agent (dimming the others).',
      good: 'Highlights the biggest moment immediately and makes isolating one agent effortless.',
      cost: 'Peak pin adds one extra element inside the plot.',
      mock: () => frame(`<div style="background:${U2.bg};padding:18px 20px;height:100%;font-variant-numeric:tabular-nums">
        <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 20px">
          <div class="row" style="margin-bottom:10px;gap:8px"><span style="font-size:16px;font-weight:700">Hourly tokens</span><span class="grow"></span>${U2_STATS.agentTotals.map((a) => `<span style="display:inline-flex;align-items:center;gap:6px;padding:4px 10px;border-radius:999px;background:${U2.canvas};border:1px solid ${U2.line};font-size:12.5px;color:${U2.text}"><span style="width:8px;height:8px;border-radius:50%;background:${U2_AGENTS[a.id].color}"></span>${U2_AGENTS[a.id].short}</span>`).join('')}</div>
          ${u2HourlyBarsSvg({ w: 620, h: 245, peakCallout: true })}
        </div>
      </div>`, { w: 700, h: 350 }),
    },
    {
      key: 'D', name: 'Fixed live readout strip above the chart', from: 'Apple Screen Time / Stock charts',
      desc: 'Shows a clean summary line right above the bars (`Avg 84M/hr · Peak 276M at 03:00 · 19 active hrs`) that updates live to the hovered hour’s breakdown instead of covering bars with a floating tooltip.',
      good: 'Zero floating popovers blocking nearby bars; always shows useful summary context.',
      cost: 'Your eyes look up to the strip while hovering a bar.',
      mock: () => frame(`<div style="background:${U2.bg};padding:18px 20px;height:100%;font-variant-numeric:tabular-nums">
        <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 20px">
          <div class="row" style="margin-bottom:10px;padding-bottom:10px;border-bottom:1px solid ${U2.lineSoft}"><span style="font-size:16px;font-weight:700">Hourly tokens</span><span style="margin-left:14px;font-size:13px;color:${U2.sub}">Avg <b style="color:${U2.text}">84M/hr</b> · Peak <b style="color:${U2.text}">276M</b> at 03:00</span><span class="grow"></span><span style="font-size:12.5px;color:${U2.muted}">Hover bar to inspect</span></div>
          ${u2HourlyBarsSvg({ w: 620, h: 235 })}
        </div>
      </div>`, { w: 700, h: 350 }),
    },
  ],
});

// Topic 7: Tokens / Cost by type.
TOPICS.push({
  id: 'stats-token-mix', section: 'Stats', title: 'Tokens & Cost by type',
  size: 'medium', rec: 'A',
  now: 'One thin 1,350 px bar rendered in four nearly identical shades of grey/white (<code>Input</code>, <code>Cache read</code>, <code>Cache write</code>, <code>Output</code>) with tiny 11 px grey dots underneath.',
  nowImg: 'img/now-stats.jpg',
  issues: [
    'Four monochrome grey dots are visually indistinguishable from each other.',
    'When Cache read is 96.5%, Cache write (0.4%) and Output (0.3%) disappear into 2 px slivers.',
    'Percentages aren’t shown next to the counts.',
  ],
  options: [
    {
      key: 'A', name: 'Distinct colors + 14 px bar + 4 stat blocks with %', from: 'new',
      desc: 'Assigns four clean, distinct muted colors (Blue = Cache read, Teal = Input, Amber = Cache write, Purple = Output) to a 14 px rounded segmented bar, with four crisp 14 px stat blocks below showing both count and % share.',
      good: 'Instantly legible color matching plus exact numbers and percentages.',
      cost: 'Uses four more colors on the page (muted so they don’t clash with agent colors).',
      mock: () => frame(`<div style="background:${U2.bg};padding:20px 22px;height:100%;display:flex;align-items:center;font-variant-numeric:tabular-nums">
        <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 20px;width:100%">
          <div style="font-size:16px;font-weight:700;margin-bottom:14px">Tokens by type</div>
          <div style="height:14px;border-radius:999px;overflow:hidden;display:flex;gap:3px;margin-bottom:16px">
            ${U2_STATS.tokenTypes.map((t) => `<span style="width:${Math.max(t.pct, 1.8)}%;background:${t.color};border-radius:3px"></span>`).join('')}
          </div>
          <div style="display:grid;grid-template-columns:repeat(4,1fr);gap:12px">
            ${U2_STATS.tokenTypes.map((t) => `<div style="background:${U2.canvas};border:1px solid ${U2.lineSoft};border-radius:10px;padding:11px 13px">
              <div class="row g15" style="font-size:12.5px;color:${U2.sub}"><span style="width:9px;height:9px;border-radius:3px;background:${t.color};display:inline-block"></span>${t.name}</div>
              <div style="font-size:19px;font-weight:700;margin-top:6px">${t.value}</div>
              <div style="font-size:12.5px;color:${U2.muted};margin-top:2px">${t.pct}% of tokens</div>
            </div>`).join('')}
          </div>
        </div>
      </div>`, { w: 660, h: 265 }),
    },
    {
      key: 'B', name: '4 individual horizontal rows (no crushed slivers)', from: 'new',
      desc: 'Replaces the single stacked strip with 4 clean horizontal rows (`Cache read`, `Input`, `Cache write`, `Output`), each with its own colored bar, bold count, and percentage.',
      good: 'Small categories like Output (6.71M) are just as readable as Cache read (1.94B).',
      cost: 'Takes slightly more vertical space than a single bar.',
      mock: () => frame(`<div style="background:${U2.bg};padding:20px 22px;height:100%;display:flex;align-items:center;font-variant-numeric:tabular-nums">
        <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 20px;width:100%">
          <div style="font-size:16px;font-weight:700;margin-bottom:14px">Tokens by type</div>
          <div style="display:flex;flex-direction:column;gap:12px">
            ${U2_STATS.tokenTypes.map((t) => `<div style="display:grid;grid-template-columns:120px 1fr 90px 64px;align-items:center;gap:14px;font-size:14px">
              <span class="row g2"><span style="width:10px;height:10px;border-radius:3px;background:${t.color};display:inline-block"></span><span style="color:${U2.sub};font-weight:500">${t.name}</span></span>
              ${u2Bar(Math.max(t.pct, 2), t.color, { h: 10 })}
              <span style="text-align:right;font-weight:700">${t.value}</span>
              <span style="text-align:right;color:${U2.muted};font-size:13px">${t.pct}%</span>
            </div>`).join('')}
          </div>
        </div>
      </div>`, { w: 660, h: 265 }),
    },
    {
      key: 'C', name: 'Donut chart (`97% cached`) + spacious 2×2 legend', from: 'new',
      desc: 'A 116 px donut ring highlighting `97% cached` in the center, paired with a bold 2×2 grid of all four token types in distinct colors.',
      good: 'Makes the cache ratio the visual star and reads great next to a Breakdown table.',
      cost: 'Needs a 2-column slot or card so it doesn’t leave empty space beside it.',
      mock: () => {
        const size = 122, stroke = 14, r = (size - stroke) / 2, c = 2 * Math.PI * r;
        let off = 0;
        const segs = U2_STATS.tokenTypes.map((t) => {
          const pct = Math.max(t.pct, 1.5);
          const len = (pct / 100) * c;
          const el = `<circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="${t.color}" stroke-width="${stroke}" stroke-dasharray="${(len - 2).toFixed(1)} ${c.toFixed(1)}" stroke-dashoffset="${(-off).toFixed(1)}"/>`;
          off += len;
          return el;
        }).join('');
        return frame(`<div style="background:${U2.bg};padding:20px 22px;height:100%;display:flex;align-items:center;font-variant-numeric:tabular-nums">
          <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 22px;width:100%;display:flex;align-items:center;gap:28px">
            <div style="position:relative;width:${size}px;height:${size}px;flex:none">
              <svg width="${size}" height="${size}" style="transform:rotate(-90deg)">${segs}</svg>
              <div style="position:absolute;inset:0;display:flex;flex-direction:column;align-items:center;justify-content:center"><span style="font-size:22px;font-weight:700;color:${U2.text}">97%</span><span style="font-size:12px;color:${U2.muted}">cached</span></div>
            </div>
            <div style="flex:1;display:grid;grid-template-columns:1fr 1fr;gap:14px 24px">
              ${U2_STATS.tokenTypes.map((t) => `<div><div class="row g15" style="font-size:13px;color:${U2.sub}"><span style="width:10px;height:10px;border-radius:3px;background:${t.color}"></span>${t.name}</div><div style="font-size:19px;font-weight:700;margin-top:3px">${t.value} <span style="font-size:13px;font-weight:500;color:${U2.muted}">${t.pct}%</span></div></div>`).join('')}
            </div>
          </div>
        </div>`, { w: 660, h: 265 });
      },
    },
    {
      key: 'D', name: 'Compact high-contrast bar + inline colored pills', from: 'Today’s bar, fixed',
      desc: 'Keeps the single-row footprint, thickens the bar to 14 px with minimum visible pill widths and distinct colors, and replaces the faint grey dots with crisp colored pills showing value + %.',
      good: 'Most compact option; fixes every readability issue without adding height.',
      cost: 'Less visual emphasis on individual numbers than A or B.',
      mock: () => frame(`<div style="background:${U2.bg};padding:20px 22px;height:100%;display:flex;align-items:center;font-variant-numeric:tabular-nums">
        <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:18px 20px;width:100%">
          <div class="row" style="justify-content:space-between;margin-bottom:12px"><span style="font-size:15.5px;font-weight:700">Tokens by type</span><span style="font-size:13px;color:${U2.muted}">Total 2.01B</span></div>
          <div style="height:14px;border-radius:999px;overflow:hidden;display:flex;gap:3px;margin-bottom:14px">
            ${U2_STATS.tokenTypes.map((t) => `<span style="width:${Math.max(t.pct, 2.2)}%;background:${t.color};border-radius:3px"></span>`).join('')}
          </div>
          <div class="row" style="gap:10px;flex-wrap:wrap">
            ${U2_STATS.tokenTypes.map((t) => u2Pill(`${t.name}: ${t.value} (${t.pct}%)`, t.color, { size: 12.5 })).join('')}
          </div>
        </div>
      </div>`, { w: 660, h: 265 }),
    },
  ],
});

// Topic 8: Breakdown table readability.
TOPICS.push({
  id: 'stats-breakdown', section: 'Stats', title: 'Breakdown table',
  size: 'wide', rec: 'B',
  now: 'Full 1,350 px width with tiny 12 px row text on the far left and numbers 1,100 px away on the far right. A short 180 px blue bar floats underneath the name with no background track (looking like a stray underline at 100%). On <code>24h</code>, the <code>Day</code> tab shows a single redundant row.',
  nowImg: 'img/now-stats.jpg',
  issues: [
    'Huge horizontal gulf between row names on the left and figures on the right.',
    'Floating blue line under the name has no track so its scale is invisible.',
    '12 px row text and faint dividers make multi-row tables tiring to scan.',
  ],
  options: [
    {
      key: 'A', name: 'Framed 1,040 px table + dedicated Share bar column', from: 'new',
      desc: '48 px tall rows inside a framed card, 14.5 px primary names with agent icons, and a proper Share column combining a 130 px tracked progress bar with the percentage right next to Cost, Tokens, and Cache hit. Defaults to Model on 24h (with Hour in place of single-row Day).',
      good: 'Clean, structured table with clear column alignment and zero mystery underlines.',
      cost: 'Share column takes extra horizontal width.',
      mock: () => frame(`<div style="background:${U2.bg};padding:20px 24px;height:100%;font-variant-numeric:tabular-nums">
        <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;overflow:hidden">
          <div class="row" style="padding:16px 20px;border-bottom:1px solid ${U2.lineSoft}"><span style="font-size:17px;font-weight:700">Breakdown</span><span class="grow"></span>${u2Seg(['Model', 'Agent', 'Account', 'Machine', 'Project', 'Hour'], 'Model', { size: 13 })}</div>
          <div style="display:grid;grid-template-columns:36px 1fr 190px 100px 96px 84px;padding:10px 20px;font-size:12.5px;font-weight:600;color:${U2.muted};border-bottom:1px solid ${U2.lineSoft}">
            <span>#</span><span>Model</span><span>Share</span><span style="text-align:right">Cost</span><span style="text-align:right">Tokens</span><span style="text-align:right">Cache hit</span>
          </div>
          ${U2_STATS.modelRows.map((r, i) => `<div style="display:grid;grid-template-columns:36px 1fr 190px 100px 96px 84px;align-items:center;height:52px;padding:0 20px;${i ? `border-top:1px solid ${U2.lineSoft}` : ''};font-size:14.5px">
            <span style="color:${U2.muted};font-size:13px">${i + 1}</span>
            <span class="row g2" style="min-width:0">${u2AgentIcon(r.agent, 22)}<span style="font-weight:600">${r.name}</span><span style="font-size:13px;color:${U2.muted}">${r.sub}</span></span>
            <span class="row g2" style="padding-right:16px">${u2Bar(r.share, U2_AGENTS[r.agent].color, { h: 8 })}<span style="width:38px;text-align:right;font-size:13px;color:${U2.sub}">${r.share}%</span></span>
            <span style="text-align:right;font-weight:700">${r.cost}</span>
            <span style="text-align:right;color:${U2.sub}">${r.tokens}</span>
            <span style="text-align:right;color:${U2.green};font-weight:600">${r.hit}</span>
          </div>`).join('')}
        </div>
      </div>`, { w: 1080, h: 400 }),
    },
    {
      key: 'B', name: 'Full-row subtle fill bars (Plausible / Vercel style)', from: 'Plausible / Vercel analytics',
      desc: 'Each row’s subtle tinted background fills across the row proportionally to its share. Visually bridges the name on the left to the bold 15 px figures on the right, eliminates the floating underline, and keeps the table ultra-clean.',
      good: 'Effortless eye-tracking across wide rows; share proportions pop instantly.',
      cost: 'Subtle fill is slightly less exact than a dedicated tracked bar column.',
      mock: () => frame(`<div style="background:${U2.bg};padding:20px 24px;height:100%;font-variant-numeric:tabular-nums">
        <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;padding:16px 20px">
          <div class="row" style="margin-bottom:14px"><span style="font-size:17px;font-weight:700">Breakdown</span><span class="grow"></span>${u2Seg(['Model', 'Agent', 'Account', 'Machine', 'Project', 'Hour'], 'Model', { size: 13 })}</div>
          <div style="display:grid;grid-template-columns:1fr 110px 90px 100px 90px;padding:0 14px 8px;font-size:12.5px;font-weight:600;color:${U2.muted}">
            <span>Model</span><span style="text-align:right">Cost</span><span style="text-align:right">Share</span><span style="text-align:right">Tokens</span><span style="text-align:right">Cache hit</span>
          </div>
          <div style="display:flex;flex-direction:column;gap:6px">
            ${U2_STATS.modelRows.map((r) => `<div style="position:relative;display:grid;grid-template-columns:1fr 110px 90px 100px 90px;align-items:center;height:48px;padding:0 14px;border-radius:10px;background:${U2.canvas};overflow:hidden;font-size:14.5px">
              <span style="position:absolute;left:0;top:0;bottom:0;width:${r.share}%;background:${U2_AGENTS[r.agent].color};opacity:.14;pointer-events:none"></span>
              <span class="row g2" style="position:relative;min-width:0">${u2AgentIcon(r.agent, 22)}<span style="font-weight:600">${r.name}</span><span style="font-size:13px;color:${U2.muted}">${r.sub}</span></span>
              <span style="text-align:right;font-weight:700;position:relative">${r.cost}</span>
              <span style="text-align:right;color:${U2.sub};position:relative">${r.share}%</span>
              <span style="text-align:right;color:${U2.sub};position:relative">${r.tokens}</span>
              <span style="text-align:right;color:${U2.green};font-weight:600;position:relative">${r.hit}</span>
            </div>`).join('')}
          </div>
        </div>
      </div>`, { w: 1080, h: 400 }),
    },
    {
      key: 'C', name: 'Card rows with 2-line titles & big numerals', from: 'new',
      desc: 'Each row is a generous rounded card (`padding: 12px 16px`) with a 28 px agent icon, 15 px model title over 13 px subtitle, and big 16 px right-aligned figures.',
      good: 'Maximum readability and clear clickable targets for opening the details dialog.',
      cost: 'Shows fewer rows per screen than a compact table.',
      mock: () => frame(`<div style="background:${U2.bg};padding:20px 24px;height:100%;font-variant-numeric:tabular-nums">
        <div class="row" style="margin-bottom:14px"><span style="font-size:18px;font-weight:700">Breakdown</span><span class="grow"></span>${u2Seg(['Model', 'Agent', 'Account', 'Machine', 'Project', 'Hour'], 'Model', { size: 13 })}</div>
        <div style="display:flex;flex-direction:column;gap:10px">
          ${U2_STATS.modelRows.map((r) => `<div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:12px;padding:12px 18px;display:flex;align-items:center;gap:16px">
            ${u2AgentIcon(r.agent, 28)}
            <div style="width:280px;flex:none"><div style="font-size:15px;font-weight:600">${r.name}</div><div style="font-size:13px;color:${U2.muted}">${r.sub}</div></div>
            <div class="grow" style="padding:0 16px">${u2Bar(r.share, U2_AGENTS[r.agent].color, { h: 8 })}</div>
            <div style="text-align:right;width:100px"><div style="font-size:16px;font-weight:700">${r.cost}</div><div style="font-size:12.5px;color:${U2.muted}">${r.share}% share</div></div>
            <div style="text-align:right;width:90px"><div style="font-size:15px;font-weight:600;color:${U2.sub}">${r.tokens}</div><div style="font-size:12.5px;color:${U2.green}">${r.hit} cache</div></div>
          </div>`).join('')}
        </div>
      </div>`, { w: 1080, h: 400 }),
    },
    {
      key: 'D', name: 'Striped ledger with sortable columns & Total footer', from: 'ccusage / financial tables',
      desc: 'Alternating subtle row tints for effortless horizontal tracking, clickable sort arrows on Cost / Tokens / Cache hit, 14.5 px tabular numerals, and a bold pinned Total row at the bottom.',
      good: 'Best when scanning many rows (e.g. 15 models or 30 days) and checking totals.',
      cost: 'More traditional spreadsheet look; no visual share bar.',
      mock: () => frame(`<div style="background:${U2.bg};padding:20px 24px;height:100%;font-variant-numeric:tabular-nums">
        <div style="background:${U2.card};border:1px solid ${U2.lineSoft};border-radius:14px;overflow:hidden">
          <div class="row" style="padding:14px 20px;border-bottom:1px solid ${U2.lineSoft}"><span style="font-size:17px;font-weight:700">Breakdown</span><span class="grow"></span>${u2Seg(['Model', 'Agent', 'Account', 'Machine', 'Project', 'Hour'], 'Model', { size: 13 })}</div>
          <div style="display:grid;grid-template-columns:1fr 120px 90px 110px 100px;padding:9px 20px;font-size:12.5px;font-weight:600;color:${U2.muted};border-bottom:1px solid ${U2.lineSoft}">
            <span>Model</span><span style="text-align:right;color:${U2.blue}">Cost ↓</span><span style="text-align:right">Share</span><span style="text-align:right">Tokens</span><span style="text-align:right">Cache hit</span>
          </div>
          ${U2_STATS.modelRows.map((r, i) => `<div style="display:grid;grid-template-columns:1fr 120px 90px 110px 100px;align-items:center;height:44px;padding:0 20px;background:${i % 2 ? 'rgba(255,255,255,.025)' : 'transparent'};font-size:14.5px">
            <span class="row g2">${u2AgentIcon(r.agent, 20)}<span style="font-weight:600">${r.name}</span><span style="font-size:13px;color:${U2.muted}">${r.sub}</span></span>
            <span style="text-align:right;font-weight:700">${r.cost}</span>
            <span style="text-align:right;color:${U2.sub}">${r.share}%</span>
            <span style="text-align:right;color:${U2.sub}">${r.tokens}</span>
            <span style="text-align:right;color:${U2.green};font-weight:600">${r.hit}</span>
          </div>`).join('')}
          <div style="display:grid;grid-template-columns:1fr 120px 90px 110px 100px;align-items:center;height:46px;padding:0 20px;border-top:1px solid ${U2.line};background:rgba(255,255,255,.03);font-size:14.5px;font-weight:700">
            <span>Total (4 models)</span><span style="text-align:right">${U2_STATS.cost}</span><span style="text-align:right">100%</span><span style="text-align:right">${U2_STATS.tokens}</span><span style="text-align:right;color:${U2.green}">${U2_STATS.cacheHit}</span>
          </div>
        </div>
      </div>`, { w: 1080, h: 400 }),
    },
  ],
});
