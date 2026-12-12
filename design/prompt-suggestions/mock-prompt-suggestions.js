// Prompt suggestions round: agentZ's composer card and Settings in One Dark, at real size.
// Self-contained over ../board/mock.js; every name starts with ps.

Object.assign(ICONS, {
  'arrow-up': '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>',
  paperclip: '<path d="m16 6-8.414 8.586a2 2 0 0 0 2.829 2.829l8.414-8.586a4 4 0 1 0-5.657-5.657l-8.379 8.551a6 6 0 1 0 8.485 8.485l8.379-8.551"/>',
  pointer: '<path d="M4.037 4.688a.495.495 0 0 1 .651-.651l16 6.5a.5.5 0 0 1-.063.947l-6.124 1.58a2 2 0 0 0-1.438 1.435l-1.579 6.126a.5.5 0 0 1-.947.063z"/>',
  'thumbs-up': '<path d="M7 10v12"/><path d="M15 5.88 14 10h5.83a2 2 0 0 1 1.92 2.56l-2.33 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.76a2 2 0 0 0 1.79-1.11L12 2a3.13 3.13 0 0 1 3 3.88Z"/>',
});

// One Dark: elevated_surface_background for the card, text_placeholder for the placeholder.
const PS = {
  card: '#2f343e',
  outline: 'rgba(255,255,255,.05)',
  highlight: 'rgba(255,255,255,.03)',
  claude: '#d97757',
};
const PS_SUGGESTION = 'Run the Lighthouse audit on the checkout page again';
const PS_REPLY = 'Split the checkout bundle and moved the cart reducer behind a change check. The page is now interactive in 1.6 s on a mid-range phone (it was 4.1 s), and <span style="font:12.5px \'IBM Plex Mono\',Menlo,monospace;background:rgba(220,224,229,.08);border-radius:4px;padding:1px 4px">npm test</span> passes.';

const psMuted = (text) => `<span style="color:var(--ph)">${text}</span>`;
// The composer's focused cursor, Zed's player color.
const psCaret = () => '<span style="display:inline-block;width:2px;height:18px;background:var(--ac);vertical-align:-4px;margin-right:1px"></span>';
// t3code's `<Kbd variant="outline">`: an outlined key cap in muted text.
const psKey = (text, { hover = false, style = '' } = {}) => `<span style="display:inline-flex;align-items:center;gap:3px;height:20px;padding:0 6px;border-radius:5px;border:1px solid ${hover ? '#5a6070' : 'var(--b)'};color:${hover ? 'var(--t)' : 'var(--mu)'};font-size:11.5px;line-height:1;vertical-align:1px;white-space:nowrap;${style}">${text}</span>`;
const psPointer = (style) => `<span style="position:absolute;${style};color:#fff;filter:drop-shadow(0 1px 1px rgba(0,0,0,.7));z-index:3">${ic('pointer', 'sm')}</span>`;

// The footer: attach, who answers, then the context ring and the dimmed ↑ of an empty composer.
const psSend = (on = false) => `<span style="width:30px;height:30px;border-radius:50%;display:inline-grid;place-items:center;flex:none;background:${on ? 'var(--t)' : 'rgba(220,224,229,.10)'};color:${on ? 'var(--ed)' : 'rgba(169,175,188,.55)'}">${ic('arrow-up', 'sm')}</span>`;
const psRing = (percent = 31) => `<svg viewBox="0 0 16 16" style="width:16px;height:16px;flex:none"><circle cx="8" cy="8" r="6" fill="none" stroke="rgba(255,255,255,.12)" stroke-width="2"/><circle cx="8" cy="8" r="6" fill="none" stroke="var(--ac)" stroke-width="2" stroke-dasharray="${(percent / 100) * 37.7} 37.7" transform="rotate(-90 8 8)"/></svg>`;
const psFooter = ({ sendOn = false } = {}) => `<div class="row" style="min-height:30px;gap:4px">
  <span style="width:28px;height:28px;border-radius:50%;display:inline-grid;place-items:center;color:var(--mu)">${ic('paperclip', 'sm')}</span>
  <span class="row" style="height:28px;gap:6px;padding:0 8px;border-radius:8px;font-size:13px;color:var(--mu)"><span style="color:${PS.claude};font-size:14px;line-height:1">✻</span>Opus 5.5 · High${ic('chev-down', 'xs')}</span>
  <span class="grow"></span>
  <span class="row" style="gap:6px">${psRing()}${psSend(sendOn)}</span>
</div>`;

// The card (t3code's ComposerSurface): 16 px corners, a faint outline and top highlight, the
// editor two lines tall over the footer.
const psComposer = ({ editor = psCaret() + psMuted('Message the agent…'), sendOn = false, w } = {}) => `<div style="position:relative;${w ? `width:${w}px;` : ''}border:1px solid ${PS.outline};border-radius:16px;background:${PS.card};box-shadow:inset 0 1px 0 ${PS.highlight};padding:8px;display:flex;flex-direction:column;gap:8px">
  <div style="position:relative;padding:4px 10px 0 4px;min-height:48px;font-size:14px;line-height:22px">${editor}</div>
  ${psFooter({ sendOn })}
</div>`;

// The end of a finished thread with the composer at its foot, as in a 700 px wide thread.
const psThread = (composer, { above = '', w = 700, h = 216 } = {}) => frame(`<div class="col" style="height:100%">
  <div class="grow" style="overflow:hidden;padding:12px 26px 0;display:flex;flex-direction:column;justify-content:flex-end">
    <div style="line-height:22px;padding-bottom:8px">${PS_REPLY}</div>
    <div class="row" style="gap:12px;color:var(--ph);padding-bottom:10px">${ic('copy', 'xs')}${ic('thumbs-up', 'xs')}<span class="xs">2m 41s</span></div>
  </div>
  ${above}
  <div style="padding:0 16px 12px;flex:none">${composer}</div>
</div>`, { w, h });

// A key or click, its composer before and after.
const psStep = (before, action, after, { w = 700, h = 296 } = {}) => frame(`<div class="col" style="height:100%;padding:14px 16px;gap:10px">
  ${before}
  <div class="row sm" style="gap:8px;color:var(--mu);padding-left:6px">${action}</div>
  ${after}
</div>`, { w, h });
const psFilled = () => psComposer({ editor: `${PS_SUGGESTION}${psCaret()}`, sendOn: true });
const psEmpty = () => psComposer();
const psOffered = ({ hover = false } = {}) => psComposer({ editor: `${psCaret()}${psMuted(PS_SUGGESTION)}${psKey('⇥ Tab', { hover, style: 'margin-left:8px' })}` });

// Settings in One Dark (the user's Settings page: 290 px nav, 656 px rows in cards).
const psSwitch = (on) => `<span style="width:32px;height:18px;border-radius:9px;flex:none;position:relative;background:${on ? '#5a8dd0' : '#3b414d'};border:1px solid ${on ? '#6c9ce0' : 'var(--b)'}"><span style="position:absolute;top:2px;${on ? 'right:2px' : 'left:2px'};width:12px;height:12px;border-radius:50%;background:${on ? '#2a3a52' : '#878a98'}"></span></span>`;
const psRow = (title, desc, control, { first = false, mark = false } = {}) => `<div class="row" style="gap:16px;padding:12px 16px;${first ? '' : 'border-top:1px solid var(--b);'}${mark ? 'background:rgba(116,173,232,.06);' : ''}">
  <div class="grow"><div style="font-size:14px">${title}</div><div style="font-size:12.5px;color:var(--mu);line-height:19px;margin-top:3px">${desc}</div></div>${control}</div>`;
const psSection = (title, rows) => `<div style="font-size:17px;margin:22px 0 10px">${title}</div><div style="border:1px solid var(--b);border-radius:8px;background:rgba(255,255,255,.015);overflow:hidden">${rows}</div>`;
const psNav = (active) => {
  const groups = [['agentZ', [['settings', 'General'], ['eye', 'Appearance'], ['bell', 'Notifications']]], ['Threads', [['chat', 'Threads'], ['users', 'Subthreads']]], ['Agents', [['bot', 'Agents'], ['activity', 'Usage']]], ['Machines', [['server', 'Machines']]]];
  return `<div class="col none" style="width:290px;height:100%;background:var(--panel);border-right:1px solid var(--b)">
    <div class="row" style="height:36px;padding:0 12px;border-bottom:1px solid var(--b);font-size:15px">Settings<span class="grow"></span>${ic('x', 'xs mu')}</div>
    ${groups.map(([head, items]) => `<div class="sm mu" style="padding:12px 12px 4px">${head}</div>${items.map(([icon, label]) => `<div class="row" style="height:29px;margin:0 4px;padding:0 8px;gap:8px;border-radius:6px;font-size:14px;${label === active ? 'background:var(--sel)' : ''}">${ic(icon, 'xs mu')}${label}</div>`).join('')}`).join('')}
  </div>`;
};
const psSettings = (active, body, { w = 1000, h = 560 } = {}) => frame(`<div class="row" style="height:100%;align-items:stretch">${psNav(active)}<div class="grow" style="overflow:hidden;padding:18px 40px 0 48px"><div style="max-width:656px">${body}</div></div></div>`, { w, h });

const PS_SETTING_TITLE = 'Suggest next prompt';
const PS_SETTING_DESC = 'Show a predicted next message in the empty composer after a turn. Tab uses it. Each is an extra request on your plan. Only Claude Agent sends them; agents started before the change keep their setting until they restart.';
const psGeneral = (on) => psSettings('General', `<div style="font-size:17px">General</div>
  ${psSection('Server', psRow('Start at login', 'Starts the server when you log in, before agentZ opens, so scripts using agentz-server call can reach it.', psSwitch(false), { first: true }) + psRow('Continue threads after restarts', 'When a server restarts (an update, a crash, a reboot), the turns it cut short go on by themselves, on every machine.', psSwitch(true)))}
  ${psSection('Experimental', psRow('ACP v2', 'Asks agents for the draft ACP v2 before v1, on every machine. Most agents’ v2 isn’t stable yet. Agents started after it changes use it.', psSwitch(false), { first: true }) + psRow(PS_SETTING_TITLE, PS_SETTING_DESC, psSwitch(on), { mark: true }))}`);
