// Agents controlling agentZ: building blocks for this round's mocks, on top of board/mock.js,
// the Agents' requests round's thread pieces (agent-input/mock-agent-input.js: qThread, qRow,
// qCard, qBtn, …) and the Network access and Account sync rounds' settings pieces (naRow,
// naSwitch, asCard, …). JetBrains Dark, the user's theme, at the app's sizes: rows 24 px, row
// text 13 px, details 12 px, cards as elicitation_card.rs draws them.

Object.assign(ICONS, {
  agentz: '<rect x="3" y="3" width="18" height="18" rx="4" opacity=".55"/><path d="M8 8h8l-8 8h8"/>',
  key: '<path d="m15.5 7.5 2.3 2.3a1 1 0 0 0 1.4 0l2.1-2.1a1 1 0 0 0 0-1.4L19 4"/><path d="m21 2-9.6 9.6"/><circle cx="7.5" cy="15.5" r="5.5"/>',
  refresh: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
  wifi: '<path d="M12 20h.01"/><path d="M2 8.82a15 15 0 0 1 20 0"/><path d="M5 12.859a10 10 0 0 1 14 0"/><path d="M8.5 16.429a5 5 0 0 1 7 0"/>',
  network: '<rect x="16" y="16" width="6" height="6" rx="1"/><rect x="2" y="16" width="6" height="6" rx="1"/><rect x="9" y="2" width="6" height="6" rx="1"/><path d="M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3"/><path d="M12 12V8"/>',
  phone: '<rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/>',
  book: '<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20"/>',
  hammer: '<path d="m15 12-8.5 8.5c-.83.83-2.17.83-3 0 0 0 0 0 0 0a2.12 2.12 0 0 1 0-3L12 9"/><path d="M17.64 15 22 10.64"/><path d="m20.91 11.7-1.25-1.25c-.6-.6-.93-1.4-.93-2.25v-.86L16.01 4.6a5.56 5.56 0 0 0-3.94-1.64H9l.92.82A6.18 6.18 0 0 1 12 8.4v1.56l2 2h2.47l2.26 1.91"/>',
  sparkle: '<path d="M12 3l1.9 5.6L19.5 10.5l-5.6 1.9L12 18l-1.9-5.6L4.5 10.5l5.6-1.9z"/>',
  ban: '<circle cx="12" cy="12" r="10"/><path d="m4.9 4.9 14.2 14.2"/>',
});
GLYPHS.droid = '❋';

// The agentZ mark on every one of agentZ's tool rows (the agentZ tools round, topic 1 A).
const cMark = () => ic('agentz', 'sm');
// A row of agentZ's: the sentence, then dimmer what came of it (topic 2 B there).
const cRow = (sentence, result = '', { spin = false, failed = false, open = false, waiting = '' } = {}) => qRow(cMark(), `<span class="trunc">${sentence}</span>`, {
  trailing: `${result ? qDim(result) : ''}${waiting ? `<span class="none" style="font-size:12px;color:var(--warn)">${waiting}</span>` : ''}${failed ? '<span class="none" style="font-size:12px;color:var(--del)">Failed</span>' : ''}${open ? qOpen() : ''}${spin ? qSpin() : ''}`,
});
// The dim line under a row once it's answered (the Agents' requests round, topic 10 A).
const cAnswered = (text, icon = 'check', color = 'var(--ok)') => `<div class="row g15" style="margin-left:30px;font-size:12px;color:var(--ph);min-height:20px"><span style="display:inline-flex;color:${color}">${ic(icon, 'xs')}</span>${text}</div>`;
const cSay = (html) => qPara(html);
const cAsk = (html) => qBubble(html);

// A thread: its header naming the project, the conversation, the composer.
const cHead = (title, machine = '') => `<div class="row" style="height:36px;flex:none;padding:0 12px;gap:8px;border-bottom:1px solid var(--b);font-size:13px"><span class="mono" style="background:#4b3034;color:#e06c75;width:16px;height:16px;font-size:7px">AZ</span><span style="color:var(--mu)">agentZ</span><span style="color:var(--ph)">/</span><span class="trunc">${title}</span>${ic('chev-down', 'xs')}<span class="grow"></span>${machine ? `<span class="row g1 sm" style="color:var(--mu)">${ic('server', 'xs')}${machine}</span>` : ''}</div>`;
const cThread = (conv, { h = 520, w = QW, title = 'Set up agentZ', machine = '', dock = '', composer } = {}) => qThread({ conv, h, w, head: cHead(title, machine), dock, composer: composer ?? qComposer({ placeholder: 'Message Claude Agent — @ to add context, / for commands' }) });
// The pill over the composer while a request waits out of view (topic 13 A there).
const cWaitPill = (text = 'Claude Agent is waiting for you') => `<div class="row" style="justify-content:center;margin:2px 0 4px"><span class="row g1" style="height:24px;padding:0 10px;border-radius:12px;background:#2f3134;border:1px solid var(--b);font-size:12px;color:var(--t)">${text}${ic('chev-down', 'xs')}</span></div>`;

// A confirmation agentZ asks for: the elicitation card with what changes, and its buttons.
const cWhat = (lines) => `<div class="col" style="gap:4px">${lines.map(([icon, text]) => `<div class="row" style="gap:8px;align-items:flex-start;font-size:13px;line-height:19px"><span style="display:inline-flex;color:var(--mu);padding-top:2px">${ic(icon, 'xs')}</span><span>${text}</span></div>`).join('')}</div>`;
const cBecause = (text) => `<div class="row g15" style="font-size:12px;color:var(--ph);line-height:17px"><span style="display:inline-flex">${ic('chat', 'xs')}</span><span>You asked: “${text}”</span></div>`;
const cConfirm = ({ title, icon = 'shield', iconColor = 'var(--warn)', lines = [], because = '', allow = 'Allow', always = '', deny = 'Deny', extra = '', border } = {}) => qCard({
  icon, iconColor, title, close: false, border,
  body: `${cWhat(lines)}${extra}${because ? cBecause(because) : ''}`,
  foot: `${qBtn(deny, { kind: 'ghost', key: '⌘⌥Z' })}<span class="grow"></span>${always ? qBtn(always, { key: '⌘⌥Y' }) : ''}${qBtn(allow, { kind: 'primary', key: '⌘Y' })}`,
});

// The login card (the Login round: a card where the reply would be, its methods as rows, each
// step in the card with Back).
const cTile = (icon) => `<span class="mu" style="width:24px;height:24px;flex:none;border-radius:6px;border:1px solid var(--b);display:inline-grid;place-items:center">${ic(icon, 'xs')}</span>`;
const cMethods = (methods, hl = -1) => `<div class="col" style="gap:2px">${methods.map((m, i) => `<div class="row g3" style="padding:8px 10px;border-radius:6px;${i === hl ? 'background:var(--hov)' : ''}">${cTile(m.icon)}<div class="col grow" style="gap:1px;min-width:0"><span style="font-size:13px">${m.name}</span><span style="font-size:12px;color:var(--mu);line-height:1.4">${m.desc}</span></div>${ic('chev-right', 'xs mu')}</div>`).join('')}</div>`;
const cAgentTile = (kind, size = 22) => `<span style="width:${size}px;height:${size}px;flex:none;border-radius:5px;border:1px solid var(--b);background:var(--ed);display:inline-grid;place-items:center;font-size:${Math.round(size * 0.5)}px;color:var(--t)">${GLYPHS[kind] || '•'}</span>`;
const cLoginCard = ({ kind = 'codex', title, line = '', body = '', foot = '', w = 460 }) => `<div style="width:${w}px;border:1px solid var(--b);border-radius:8px;background:${QCARD};margin:6px 0;overflow:hidden">
  <div class="row" style="gap:10px;padding:12px 14px 6px">${cAgentTile(kind)}<div class="col grow" style="gap:2px;min-width:0"><span style="font-size:14px;color:var(--t)">${title}</span>${line ? `<span style="font-size:12px;color:var(--mu)">${line}</span>` : ''}</div></div>
  <div style="padding:4px 8px 10px">${body}</div>${foot ? `<div class="row" style="min-height:40px;padding:6px 10px 6px 14px;gap:8px;border-top:1px solid var(--b)">${foot}</div>` : ''}</div>`;
const CODEX_METHODS = [
  { icon: 'globe', name: 'Log in with ChatGPT', desc: 'Use your ChatGPT plan. Opens chatgpt.com in your browser.' },
  { icon: 'key', name: 'Use an API key', desc: 'Pay per use with an OpenAI API key.' },
];
const CLAUDE_METHODS = [
  { icon: 'terminal', name: 'Claude Subscription', desc: 'Use Claude subscription' },
  { icon: 'terminal', name: 'Anthropic Console', desc: 'Use Anthropic Console (API usage billing)' },
];

// The browser step (the Agents' requests round, topic 8 A: the host first, the address folded).
const cHost = (host) => `<div class="row g2" style="font-size:15px;color:var(--t)"><span style="color:var(--ok);display:inline-flex">${ic('lock', 'sm')}</span>${host}</div>`;
const cWaiting = (host) => `<div class="row g2" style="font-size:13px;color:var(--mu)">${qSpin('var(--ac)')}Waiting for you in the browser at <b style="color:var(--t);font-weight:500">${host}</b>…</div>`;

// The secret card: drawn as a stand-in for the Secrets round's request_secret card.
const cSecretCard = ({ title = 'Codex needs an OpenAI API key', label = 'OpenAI API key', value = '', note = 'agentZ keeps it for the account. Claude Agent never sees it.' } = {}) => qCard({
  icon: 'key', iconColor: 'var(--ac)', title, close: false,
  body: `${qLabel(label)}${qInput(value, { placeholder: 'sk-…', focus: true, mono: true, trailing: ic('eye-off', 'xs mu') })}${qHelp(note)}`,
  foot: `${qBtn('Decline', { kind: 'ghost' })}<span class="grow"></span>${qBtn('Save Key', { kind: 'primary' })}`,
});

// A small grid of words: what each kind of action does. Used by the policy topics.
const cTable = (head, rows, { w = 860, widths = [] } = {}) => `<div class="m" style="width:${w}px;${QT};background:var(--ed);padding:14px 16px;box-sizing:border-box"><table style="border-collapse:collapse;width:100%;font-size:12.5px;line-height:18px">
  <tr>${head.map((h, i) => `<th style="text-align:left;font-weight:500;color:var(--mu);padding:4px 8px;border-bottom:1px solid var(--b);${widths[i] ? `width:${widths[i]}px` : ''}">${h}</th>`).join('')}</tr>
  ${rows.map((row) => `<tr>${row.map((cell) => `<td style="padding:5px 8px;border-bottom:1px solid #2f3134;vertical-align:top;color:var(--t)">${cell}</td>`).join('')}</tr>`).join('')}</table></div>`;
const cPill = (text, color) => `<span class="none" style="font-size:11px;padding:1px 7px;border-radius:9px;background:${color}22;color:${color};white-space:nowrap">${text}</span>`;
const RUNS = cPill('Runs', '#57965d');
const ASKS = cPill('Asks you', '#e0b45c');
const NEVER = cPill('Yours only', '#fa6675');

// Captions inside a mock, to say what each step shows. Not part of the app.
const cStep = (n, text) => qCaption(`${n}. ${text}`);
// Several frames side by side, as a sequence.
const cSeq = (frames, gap = 16) => `<div style="display:flex;gap:${gap}px;align-items:flex-start">${frames.map(([label, html]) => `<div class="col" style="gap:6px"><div style="font:11px -apple-system,sans-serif;color:#e0b45c;letter-spacing:.2px">${label}</div>${html}</div>`).join('')}</div>`;

// A settings page in JetBrains Dark, from the Network access round's pieces.
const cPage = (heading, sections, { w = 760, h = 560, sub = '' } = {}) => `<div class="m" style="width:${w}px;height:${h}px;${QT};background:var(--ed);position:relative;overflow:hidden"><div class="col" style="padding:24px 32px;gap:18px"><div class="col" style="gap:4px"><span style="font-size:20px;font-weight:600">${heading}</span>${sub ? `<span class="sm mu">${sub}</span>` : ''}</div>${sections}</div></div>`;
const cSection = (title, rows, right = '') => `<div class="col" style="gap:8px"><div class="row" style="justify-content:space-between;font-size:12px;font-weight:500;color:var(--mu);text-transform:uppercase;letter-spacing:.4px">${title}${right}</div><div style="border:1px solid var(--b);border-radius:8px;overflow:hidden;background:var(--panel)">${rows.join('<div style="height:1px;background:var(--b)"></div>')}</div></div>`;
const cSetRow = (title, desc, control = '', { pad = '10px 14px' } = {}) => `<div class="row" style="padding:${pad};gap:20px"><div class="col grow" style="gap:2px;min-width:0"><span style="font-size:13px">${title}</span>${desc ? `<span style="font-size:12px;color:var(--mu);line-height:17px">${desc}</span>` : ''}</div>${control}</div>`;
const cDd = (label) => `<span class="row" style="gap:6px;height:24px;padding:0 6px 0 8px;border-radius:6px;border:1px solid var(--b);font-size:12px;white-space:nowrap;flex:none">${label}${ic('chev-down', 'xs')}</span>`;
const cSwitch = (on) => `<span style="width:30px;height:18px;border-radius:9px;flex:none;display:inline-block;position:relative;background:${on ? 'var(--ac)' : '#4a4d54'}"><i style="position:absolute;top:2px;${on ? 'right:2px' : 'left:2px'};width:14px;height:14px;border-radius:50%;background:#fff"></i></span>`;

// Frames in a grid, each under its caption: a flow step by step.
const cGrid = (frames, { cols = 2, gap = 16 } = {}) => `<div style="display:grid;grid-template-columns:repeat(${cols},max-content);gap:${gap}px;align-items:start">${frames.map(([label, html]) => `<div class="col" style="gap:6px"><div style="font:11px -apple-system,sans-serif;color:#e0b45c;letter-spacing:.2px">${label}</div>${html}</div>`).join('')}</div>`;
// The line under a turn (render_generating).
const cGen = (time = 'Working for 23s', label = '') => qGen(label, time);
// The agent's message that ends a turn, then the composer free again.
const cDone = (text) => cSay(text);

// The demo asks.
const ASK_CODEX = 'install Codex and add an account, then have it review my branch';
const ASK_LINEAR = 'set up the Linear MCP server for all my agents';
const ASK_SYNC = 'sync my Claude account to proton';
const ASK_EXIT = 'turn on the HTTPS exit on this Mac for proton';
const ASK_PAIR = 'pair my phone';
