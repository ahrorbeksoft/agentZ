// Secret requests round: a thread in One Dark at the app's sizes (rows 24 px, row text 13 px,
// details 12 px, the conversation 720 px wide), on top of ../board/mock.js. Every name here
// starts with sc.

Object.assign(ICONS, {
  lock: '<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  key: '<path d="m15.5 7.5 2.3 2.3a1 1 0 0 0 1.4 0l2.1-2.1a1 1 0 0 0 0-1.4L19 4"/><path d="m21 2-9.6 9.6"/><circle cx="7.5" cy="15.5" r="5.5"/>',
  'eye-off': '<path d="M10.73 5.08A10.43 10.43 0 0 1 12 5c7 0 10 7 10 7a13.16 13.16 0 0 1-1.67 2.68"/><path d="M6.61 6.61A13.53 13.53 0 0 0 2 12s3 7 10 7a9.74 9.74 0 0 0 5.39-1.61"/><line x1="2" x2="22" y1="2" y2="22"/>',
  'shield-check': '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/>',
  'arrow-up-right': '<path d="M7 7h10v10"/><path d="M7 17 17 7"/>',
  'arrow-up': '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>',
  minus: '<path d="M5 12h14"/>',
  clipboard: '<rect width="8" height="4" x="8" y="2" rx="1" ry="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/>',
  dots: '<circle cx="9" cy="6" r="1"/><circle cx="15" cy="6" r="1"/><circle cx="9" cy="12" r="1"/><circle cx="15" cy="12" r="1"/><circle cx="9" cy="18" r="1"/><circle cx="15" cy="18" r="1"/>',
  phone: '<rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/>',
  vault: '<rect width="18" height="18" x="3" y="3" rx="2"/><circle cx="7.5" cy="7.5" r=".5" fill="currentColor"/><path d="m7.9 7.9 2.7 2.7"/><circle cx="16.5" cy="7.5" r=".5" fill="currentColor"/><path d="m13.4 10.6 2.7-2.7"/><circle cx="7.5" cy="16.5" r=".5" fill="currentColor"/><path d="m7.9 16.1 2.7-2.7"/><circle cx="16.5" cy="16.5" r=".5" fill="currentColor"/><path d="m13.4 13.4 2.7 2.7"/><circle cx="12" cy="12" r="2"/>',
});

const SC = {
  w: 760,
  mono: "'IBM Plex Mono','SF Mono',Menlo,monospace",
  dim: '#878a98',
  bright: '#c8ccd4',
  card: '#2f343e',
  input: '#282c33',
  bubble: '#3b414d',
  host: 'dash.cloudflare.com',
  url: 'https://dash.cloudflare.com/profile/api-tokens',
  label: 'Cloudflare API token',
  reason: 'To deploy the worker with wrangler. Create one with the “Edit Cloudflare Workers” template.',
  file: '~/Library/Application Support/agentZ/secrets/files/7f3a…c91e',
};

// The thread: the conversation scrolled to its end, then the composer.
function scThread({ conv = '', dock = '', composer = scComposer(), h = 440, w = SC.w, head = scHead() } = {}) {
  return frame(`<div style="position:absolute;inset:0;display:flex;flex-direction:column;background:var(--ed)">${head}
    <div style="flex:1;min-height:0;overflow:hidden;padding:14px 20px 6px;display:flex;flex-direction:column;justify-content:flex-end"><div class="col" style="flex:none;gap:2px">${conv}</div></div>
    ${dock ? `<div style="margin:0 20px">${dock}</div>` : ''}${composer}</div>`, { w, h });
}
const scHead = (title = 'Deploy the worker', state = '') => `<div class="row" style="height:36px;flex:none;padding:0 12px;gap:8px;border-bottom:1px solid var(--b);background:var(--panel);font-size:13px"><span class="mono t">ED</span><span class="mu">edge-api</span><span class="ph">/</span><span class="b5">${title}</span>${state ? pill(state) : ''}<span class="grow"></span><span class="sm mu row g1">${ic('branch', 'xs')} main</span></div>`;
const scComposer = ({ text = '', placeholder = 'Message Claude Agent — @ to add context, / for commands' } = {}) => `<div style="margin:6px 20px 14px;border:1px solid var(--b);border-radius:8px;background:var(--panel);flex:none">
  <div style="padding:9px 12px;min-height:40px;font-size:13px;line-height:20px;color:${text ? 'var(--t)' : 'var(--ph)'}">${text || placeholder}</div>
  <div class="row" style="height:32px;padding:0 6px 0 10px;gap:10px;font-size:12px;color:var(--mu)"><span class="row g1">Default ${ic('chev-down', 'xs')}</span><span class="row g1">Opus 5.5 ${ic('chev-down', 'xs')}</span><span class="grow"></span><span style="width:24px;height:24px;border-radius:6px;background:var(--hov);display:grid;place-items:center;color:var(--mu)">${ic('arrow-up', 'sm')}</span></div></div>`;

const scUser = (html) => `<div style="display:flex;justify-content:flex-end;padding:4px 0 10px"><div style="max-width:78%;background:${SC.bubble};border-radius:12px;padding:8px 12px;line-height:21px">${html}</div></div>`;
const scPara = (html, style = '') => `<div style="line-height:22px;color:var(--t);padding:4px 0;${style}">${html}</div>`;
const scCode = (text, color = 'inherit') => `<span style="font:12px ${SC.mono};color:${color}">${text}</span>`;
const scInline = (text) => `<code style="font:12px ${SC.mono};background:var(--hov);padding:1px 4px;border-radius:3px">${text}</code>`;
const scSpin = () => '<span class="spin" style="margin:0 4px"></span>';
// A tool call's row (render_tool_call): icon, verb, what it acted on, then what trails.
const scRow = (icon, verb, what = '', { trailing = '', color = SC.dim, whatColor = SC.bright, iconColor = SC.dim } = {}) => `<div class="row" style="min-height:24px;gap:6px;padding:0 2px">
  <span style="width:24px;display:inline-flex;justify-content:center;color:${iconColor}">${ic(icon, 'sm')}</span>
  <span class="row grow" style="gap:5px;min-width:0;font-size:13px;color:${color}"><span class="none">${verb}</span>${what ? `<span class="trunc" style="color:${whatColor}">${what}</span>` : ''}</span>${trailing}</div>`;
const scDim = (text, style = '') => `<span class="none" style="font-size:12px;color:var(--ph);${style}">${text}</span>`;
const scGen = (label = 'Awaiting your input', time = '1m 12s') => `<div class="row" style="height:28px;gap:8px;font-size:12px;color:var(--ph);padding-left:2px;margin-top:4px"><span style="display:inline-flex">${ic('dots', 'xs')}</span><span style="color:var(--pur)">${label}</span><span>${time}</span></div>`;
// Board captions inside a mock, to say what a part shows. Not part of the app.
const scCaption = (text) => `<div style="font:11px -apple-system,sans-serif;color:#e5c07b;margin:8px 0 4px;letter-spacing:.2px">${text}</div>`;

function scBtn(text, { kind = 'outline', icon = '', small = false, style = '' } = {}) {
  const look = {
    primary: 'background:var(--ac);border-color:var(--ac);color:#1b1f26;font-weight:500',
    outline: 'background:transparent;border-color:var(--b);color:var(--t)',
    ghost: 'background:transparent;border-color:transparent;color:var(--mu)',
    filled: 'background:var(--hov);border-color:transparent;color:var(--t)',
  }[kind];
  return `<span class="row" style="height:${small ? 22 : 26}px;padding:0 ${small ? 7 : 10}px;gap:6px;border:1px solid;border-radius:6px;font-size:${small ? 12 : 13}px;white-space:nowrap;flex:none;${look};${style}">${icon ? ic(icon, 'xs') : ''}${text}</span>`;
}
// A masked field: dots for what was typed, the eye to show it, the placeholder when empty.
function scSecret({ typed = 0, shown = '', placeholder = 'Paste the secret', focus = false, eye = true, paste = false, plain = '', h = 30, grow = true } = {}) {
  const value = shown || plain;
  const text = value
    ? `<span style="font:12.5px ${SC.mono};color:var(--t)">${value}</span>`
    : typed
      ? `<span style="letter-spacing:1.5px;color:var(--t)">${'•'.repeat(typed)}</span>`
      : `<span class="ph">${placeholder}</span>`;
  const caret = focus ? '<span style="display:inline-block;width:1px;height:14px;background:var(--t);vertical-align:-2px;margin-left:1px"></span>' : '';
  return `<div class="row ${grow ? 'grow' : ''}" style="height:${h}px;border:1px solid ${focus ? 'var(--bf)' : 'var(--b)'};border-radius:6px;background:${SC.input};padding:0 4px 0 10px;gap:4px;font-size:13px;min-width:0">
    <span class="grow trunc">${text}${caret}</span>${paste ? `<span class="row" style="height:22px;padding:0 6px;gap:4px;border-radius:4px;color:var(--mu);font-size:12px">${ic('clipboard', 'xs')}Paste</span>` : ''}${eye && !plain ? `<span class="ibtn sm" style="color:var(--mu)">${ic(shown ? 'eye-off' : 'eye', 'xs')}</span>` : ''}</div>`;
}
const scLabel = (text, extra = '') => `<div class="row g1" style="font-size:12px;color:var(--mu);margin-top:2px">${text}${extra}</div>`;
const scPrivacy = (text = 'Kept out of chat, in a private file only this thread’s commands can read, for 24 hours') => `<span class="row g15" style="font-size:12px;color:var(--ph);min-width:0">${ic('shield-check', 'xs')}<span class="trunc">${text}</span></span>`;
const scOpen = (host = SC.host) => scBtn(`Open ${host}`, { icon: 'external', small: true });

// agentZ's form card (elicitation_card.rs): header with icon and title, body, footer.
function scCard({ icon = 'lock', title = SC.label, body = '', foot = '', border = 'var(--b)', close = false, style = '' } = {}) {
  return `<div style="border:1px solid ${border};border-radius:8px;background:${SC.card};margin:4px 0;overflow:hidden;${style}">
    <div class="row" style="height:36px;padding:0 10px 0 12px;gap:8px"><span style="display:inline-flex;color:var(--pur)">${ic(icon, 'sm')}</span><span class="grow trunc" style="font-size:13px;color:var(--t);font-weight:500">${title}</span>${close ? `<span style="color:var(--ph);display:inline-flex">${ic('x', 'sm')}</span>` : ''}</div>
    ${body ? `<div class="col" style="padding:0 12px 12px;gap:8px">${body}</div>` : ''}
    ${foot ? `<div class="row" style="min-height:40px;padding:6px 10px 6px 12px;gap:8px;border-top:1px solid var(--b)">${foot}</div>` : ''}</div>`;
}
const scReason = (text = SC.reason) => `<div style="font-size:13px;line-height:19px;color:var(--mu)">${text}</div>`;
const scUrl = (url = SC.url) => `<div style="font:11.5px ${SC.mono};color:var(--ph)" class="trunc">${url}</div>`;

// The card agentZ would draw, as the recommended picks have it: agentZ's frame, t3code's
// contents and words.
function scAgentzCard({ typed = 0, shown = '', focus = false, link = true, foot = null, fields = null, saveInline = true, paste = false } = {}) {
  const inputs = fields
    ? fields.map((f) => `${scLabel(f.label)}${scSecret({ typed: f.typed || 0, plain: f.plain || '', placeholder: f.placeholder || '', focus: f.focus, eye: f.secret !== false, paste })}`).join('')
    : `<div class="row g2">${scSecret({ typed, shown, focus, paste })}${saveInline ? scBtn('Save securely', { kind: typed ? 'primary' : 'outline' }) : ''}</div>`;
  return scCard({
    body: `${scReason()}${link ? `<div class="row g2">${scOpen()}<span class="grow"></span></div>` : ''}${inputs}`,
    foot: foot ?? `${scPrivacy()}<span class="grow"></span>${scBtn('Decline', { kind: 'ghost' })}${fields || !saveInline ? scBtn('Save securely', { kind: 'primary' }) : ''}`,
  });
}

const scAsk = scUser('Deploy the worker to Cloudflare');
const scBefore = scPara(`${scInline('wrangler whoami')} says it isn’t logged in on this machine, so I need an API token to deploy.`);
const scToolRow = (status = 'asking') => scRow('lock', status === 'asking' ? 'Asking for' : 'Asked for', SC.label, { trailing: status === 'asking' ? scSpin() : '' });

// The sidebar's thread card (sidebar.rs): project, state, title, branch.
const SC_PILL = { awaiting: ['var(--pur)', 'Awaiting Input'], working: ['var(--ac)', 'Working'], pending: ['var(--warn)', 'Pending Approval'], done: ['var(--ok)', 'Completed'] };
function scSideRow({ title, state = '', label = '', line2 = 'main', active = false, project = 'edge-api', mono: m = 'ED', icon = '' }) {
  const [color, text] = SC_PILL[state] || ['var(--ph)', ''];
  return `<div style="margin:0 4px;padding:7px 10px;border-radius:6px;${active ? 'background:var(--sel);' : ''}">
    <div class="row g2" style="font-size:12px;color:var(--mu)"><span class="mono t">${m}</span><span class="grow trunc">${project}</span>${state ? `<span class="row g1" style="color:${color};font-weight:500">${icon ? ic(icon, 'xs') : `<i style="width:6px;height:6px;border-radius:50%;background:${color};display:inline-block"></i>`}${label || text}</span>` : ''}</div>
    <div style="font-size:14px;color:var(--t);margin:4px 0 2px" class="trunc">${title}</div>
    <div class="row g1 trunc" style="font-size:12px;color:var(--ph)">${ic('branch', 'xs')}${line2}</div></div>`;
}
const scSidebar = (rows, { w = 300, h = 260 } = {}) => frame(`<div style="position:absolute;inset:0;background:var(--panel);display:flex;flex-direction:column;gap:2px">${sbHead()}<div class="col" style="gap:2px;padding:4px 0">${rows}</div></div>`, { w, h });
const scToast = (title, body, style = 'right:12px;top:12px') => `<div class="toast" style="${style}"><div class="row g2"><span style="width:20px;height:20px;border-radius:5px;background:#1b1f26;color:#fff;display:grid;place-items:center;font:700 11px sans-serif">Z</span><b class="sm">${title}</b><span class="grow"></span><span class="xs ph">now</span></div><div class="sm mu" style="margin:4px 0 0 28px">${body}</div></div>`;

// Small diagrams for the delivery and storage topics: boxes and arrows.
const scBox = (icon, title, sub, { accent = false, warn = false, w = 170 } = {}) => `<div class="col" style="width:${w}px;flex:none;border:1px solid ${warn ? 'var(--del)' : accent ? 'var(--ac)' : 'var(--b)'};border-radius:8px;background:var(--panel);padding:8px 10px;gap:4px"><div class="row g15 b5" style="font-size:13px">${ic(icon, 'sm')}${title}</div><div class="xs mu" style="line-height:16px">${sub}</div></div>`;
const scArrow = (text = '', color = 'mu') => `<div class="col" style="align-items:center;gap:2px;flex:none;min-width:60px"><span class="xs" style="color:var(--${color});text-align:center;max-width:110px;line-height:14px">${text}</span><span style="color:var(--${color})">${ic('arrow')}</span></div>`;
const scFlow = (...parts) => `<div class="row" style="gap:8px;align-items:center">${parts.join('')}</div>`;
const scDiagram = (html, { caption = '', w = SC.w, h = 300 } = {}) => frame(`<div class="col" style="position:absolute;inset:0;padding:18px 20px;gap:14px;background:var(--ed)">${html}${caption ? `<div class="sm mu" style="line-height:18px">${caption}</div>` : ''}</div>`, { w, h });
const scFileText = (text, color = 'ph') => `<span style="font:10.5px ${SC.mono};color:var(--${color})">${text}</span>`;
// A text box for what an agent reads, in the agent's words.
const scNote = (title, text, { color = 'var(--b)' } = {}) => `<div style="border:1px solid ${color};border-radius:6px;background:var(--panel);padding:8px 10px"><div class="xs b6 mu" style="margin-bottom:4px">${title}</div><div style="font:12px/17px ${SC.mono};color:var(--t);white-space:pre-wrap">${text}</div></div>`;
