// Thread callouts mocks: the foot of an Antigravity thread whose turn failed, as agentZ draws it
// (agent_view/layout.rs, mcp_sign_in.rs, notices.rs, composer.rs), and the pieces the options
// take from Zed's agent panel (Callout, render_error_callout) and t3code (Alert,
// ThreadErrorBanner, McpSignInCard).

Object.assign(ICONS, {
  'x-circle': '<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>',
  warning: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
  'circle-alert': '<circle cx="12" cy="12" r="10"/><line x1="12" x2="12" y1="8" y2="12"/><line x1="12" x2="12.01" y1="16" y2="16"/>',
  'arrow-up-right': '<path d="M7 7h10v10"/><path d="M7 17 17 7"/>',
  plug: '<path d="M12 22v-5"/><path d="M9 8V2"/><path d="M15 8V2"/><path d="M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z"/>',
  'arrow-up': '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>',
  paperclip: '<path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/>',
});

const TC_W = 980;
const TC_H = 540;
const TC = {
  error: '#d07277', errorBg: 'rgba(208,114,119,.08)', errorBorder: '#4c2b2c',
  warn: '#dec184',
};
const tcIcon = (name, color, cls = 'sm') => `<span style="display:inline-flex;color:${color}">${ic(name, cls)}</span>`;

// The thread's header (render_toolbar), simplified: project, title, branch, Terminal, ⋯.
const tcHeader = () => `<div class="row tc-head">
  <span class="row g15 sm mu none" style="padding:2px 4px">${mono('AZ', 'p')}agentZ</span><span class="sm mu">/</span>
  <span class="grow row" style="min-width:0;padding:2px 6px;font-size:13px">Clean up stale DNS records</span>
  <span class="row g1 sm mu none">${ic('branch', 'xs')}main</span>
  <span class="row none" style="gap:6px;margin-left:6px">${ibtn('terminal')}${ibtn('more')}</span></div>`;

// The conversation up to the failed turn.
const tcUser = (text) => `<div class="tc-user"><div>${text}</div></div>`;
const tcAgent = (html) => `<div class="tc-agent">${html}</div>`;
const tcWork = (summary) => `<div class="tc-work"><span class="chev">${ic('chev-right', 'xs')}</span><span class="trunc">${summary}</span></div>`;
const tcRows = (signIn) => [
  tcUser('Clean up the stale DNS records on agentz.dev'),
  tcAgent('I’ll list the zone’s records through the Cloudflare MCP server first.'),
  tcWork('Called cloudflare-api 1 time'),
  signIn,
];

// Buttons ------------------------------------------------------------------------------------
// Zed's Button: `size` is its height (22 Default, 18 Compact), `text` its label (12 Small, 14
// Default). agentZ's ActionButton is `action`: 28 px, 13 px semibold.
function tcButton(label, { style = 'filled', h = 22, text = 12, px = 6, end = '' } = {}) {
  const tail = end ? `<span class="end" style="${style === 'tinted' || style === 'action' || style === 't3' ? 'color:inherit' : ''}">${ic(end, 'xs')}</span>` : '';
  return `<span class="tc-b ${style}" style="height:${h}px;font-size:${text}px;padding:0 ${px}px">${label}${tail}</span>`;
}
const tcActionPrimary = (label) => tcButton(label, { style: 'action', h: 28, text: 13, px: 11 });
const tcZed = (label, style = 'filled', end = '') => tcButton(label, { style, end });
const tcIb = (name) => `<span class="tc-ib">${ic(name, 'sm')}</span>`;

// Zed's Callout. `actions` sit on the title's line before copy and ×; `below` is a row under
// the description (what agentZ does today for Verify and Retry).
function tcCallout({ sev = 'error', title, desc = '', actions = '', below = '', copy = true, x = true, style = '' } = {}) {
  const icon = sev === 'error' ? tcIcon('x-circle', TC.error) : tcIcon('warning', TC.warn);
  const bg = sev === 'error' ? TC.errorBg : 'rgba(222,193,132,.02)';
  const tools = `${actions}${copy ? tcIb('copy') : ''}${x ? tcIb('x') : ''}`;
  return `<div class="tc-callout" style="background:${bg};${style}"><span class="ic">${icon}</span><div class="grow col" style="min-width:0">
    <div class="row g1" style="min-height:20px;flex-wrap:wrap;justify-content:space-between"><span class="tt">${title}</span>${tools ? `<span class="acts">${tools}</span>` : ''}</div>
    ${desc ? `<div class="ds">${desc}</div>` : ''}${below ? `<div class="row" style="gap:6px;margin-top:6px">${below}</div>` : ''}</div></div>`;
}

// The Antigravity error, with its buttons in the given place.
const TC_ERROR = { title: 'Google account verification required', desc: 'Verify your Google account, then retry this turn.' };
const tcErrorToday = () => tcCallout({
  ...TC_ERROR,
  style: 'border-top:1px solid var(--b)',
  below: tcButton('Verify Google account', { style: 'outlined', h: 18, text: 14, px: 6, end: 'arrow-up-right' }) + tcButton('Retry', { style: 'subtle', h: 18, text: 14, px: 6 }),
});
const tcErrorZed = ({ style = 'border-top:1px solid var(--b)' } = {}) => tcCallout({
  ...TC_ERROR, style,
  actions: tcZed('Verify Google account', 'filled', 'arrow-up-right') + tcZed('Retry'),
});

// The composer card and its strip (render_thread_composer), with Antigravity on it.
const tcComposerCard = (top = '') => `<div class="tc-comp" style="${top ? 'padding-top:0' : ''}">${top}
  <div class="ph"><span class="ph" style="padding:0;height:auto;color:var(--ph)">Message Antigravity…</span></div>
  <div class="bar">${ic('paperclip', 'sm')}<span class="grow"></span><span class="row g1">Gemini 3 Pro ${ic('chev-down', 'xs')}</span><span class="tc-send">${ic('arrow-up', 'sm')}</span></div></div>`;
const tcStrip = () => `<div class="tc-strip"><span class="row g15">${glyph('gemini')}Antigravity</span><span class="row g1">${ic('laptop', 'xs')}This Mac</span><span class="grow"></span><span class="row g1">${ic('branch', 'xs')}main</span></div>`;
const tcComposer = (top = '') => `<div class="tc-dock" style="padding-bottom:10px"><div class="tc-dock-in" style="gap:6px">${tcComposerCard(top)}${tcStrip()}</div></div>`;

// What sits between the conversation and the composer, at three widths.
const tcAboveToday = (html) => `<div style="flex:none;padding:0 8px 8px">${html}</div>`;
const tcAboveFlush = (html) => `<div style="flex:none">${html}</div>`;
const tcAboveDocked = (html) => `<div class="tc-dock" style="padding-bottom:8px"><div class="tc-dock-in">${html}</div></div>`;
// A callout drawn as a card at the composer's width: t3code's Alert shape, Zed's content.
const tcErrorCard = (callout = tcErrorZed({ style: '' })) => `<div style="border:1px solid ${TC.errorBorder};border-radius:10px;overflow:hidden">${callout}</div>`;

// A whole thread's foot: header, conversation, what's above the composer, the composer.
const tcScene = ({ w = TC_W, h = TC_H, signIn = tcSignInToday(), above = tcAboveToday(tcErrorToday()), composer = tcComposer(), overlay = '' } = {}) =>
  frame(`<div class="col" style="height:100%">${tcHeader()}<div class="tc-conv"><div class="tc-col">${tcRows(signIn).join('')}</div>${overlay}</div>${above}${composer}</div>`, { w, h, style: 'border:1px solid var(--b);border-radius:8px' });
// Only the bottom: a sliver of conversation, then the banner and the composer.
const tcFoot = ({ w = 820, h = 250, above = '', composer = tcComposer(), overlay = '', signIn = '' } = {}) =>
  frame(`<div class="col" style="height:100%"><div class="tc-conv"><div class="tc-col">${signIn || tcWork('Called cloudflare-api 1 time')}</div>${overlay}</div>${above}${composer}</div>`, { w, h, style: 'border:1px solid var(--b);border-radius:8px' });
const tcCaption = (text) => `<div class="tc-cap">${text}</div>`;

// The sign-in card ---------------------------------------------------------------------------
const TC_SIGN_IN = { title: 'cloudflare-api needs a sign-in in agentZ', line: 'The agent needs it to use the server. You’ll finish it in your browser.' };
const tcSignInWrap = (html) => `<div style="padding:0 20px 12px">${html}</div>`;
// Today: amber border and tint, ⚠, a 14 px title, a 10 px placeholder line, ActionButton Primary.
const tcSignInToday = () => tcSignInWrap(`<div class="row" style="gap:10px;padding:12px;max-width:608px;border-radius:8px;border:1px solid rgba(222,193,132,.35);background:rgba(222,193,132,.07)">
  ${tcIcon('warning', TC.warn)}<div class="grow col" style="gap:2px;min-width:0"><span style="font-size:14px;line-height:18px">${TC_SIGN_IN.title}</span><span class="trunc" style="font-size:10px;line-height:14px;color:var(--ph)">${TC_SIGN_IN.line}</span></div>${tcActionPrimary('Authenticate')}</div>`);
// Zed's warning Callout, boxed as a conversation card.
const tcSignInZed = () => tcSignInWrap(`<div style="max-width:608px;border:1px solid var(--b);border-radius:6px;overflow:hidden">${tcCallout({ sev: 'warn', title: TC_SIGN_IN.title, desc: TC_SIGN_IN.line, actions: tcZed('Authenticate'), copy: false, x: false })}</div>`);
// t3code's McpSignInCard: neutral card, the server's icon in a tile, button xs, the line under.
const tcSignInT3 = () => tcSignInWrap(`<div class="col" style="gap:10px;max-width:608px;padding:14px;border-radius:12px;border:1px solid rgba(70,75,87,.6);background:var(--panel)">
  <div class="row" style="gap:12px"><span class="tc-tile">${ic('plug', 'sm')}</span><span class="grow trunc b5" style="font-size:13px">${TC_SIGN_IN.title}</span>${tcButton('Authenticate', { style: 'filled', h: 24, text: 12, px: 8 })}</div>
  <span style="font-size:13px;line-height:19px;color:var(--mu)">${TC_SIGN_IN.line}</span></div>`);
// t3code's WorkLogRow line (the row it shows before and after), with Zed's small button.
const tcSignInRow = () => `<div class="row" style="gap:8px;margin:0 20px 12px;min-height:24px;font-size:12px;color:var(--mu)">${tcIcon('plug', 'var(--mu)', 'xs')}<span class="trunc">${TC_SIGN_IN.title}</span>${tcZed('Authenticate')}</div>`;
const tcSignedIn = () => `<div class="row" style="gap:8px;margin:0 20px 12px;min-height:24px;font-size:12px;color:var(--mu)">${tcIcon('plug', 'var(--mu)', 'xs')}<span>Signed in to cloudflare-api</span>${tcIcon('check', 'var(--ok)', 'xs')}</div>`;
// Today's layout without the amber: a neutral box, ⚠ kept, Zed's small button.
const tcSignInQuiet = () => tcSignInWrap(`<div class="row" style="gap:10px;padding:10px 12px;max-width:608px;border-radius:8px;border:1px solid var(--b);background:var(--panel)">
  ${tcIcon('warning', TC.warn)}<div class="grow col" style="min-width:0"><span style="font-size:13px;line-height:18px">${TC_SIGN_IN.title}</span><span class="trunc" style="font-size:12px;line-height:18px;color:var(--mu)">${TC_SIGN_IN.line}</span></div>${tcZed('Authenticate')}</div>`);

// t3code's floating error banner: pinned to the conversation's top, as wide as its text.
const tcT3Banner = (buttons = '') => `<div style="position:absolute;top:12px;left:0;right:0;display:flex;justify-content:center;z-index:5"><div class="tc-alert" style="max-width:min(768px,calc(100% - 32px));border-color:rgba(208,114,119,.32);background:rgba(52,40,44,.92);box-shadow:0 8px 24px rgba(0,0,0,.35)">
  ${tcIcon('circle-alert', TC.error, '')}<div class="col" style="min-width:0;gap:2px"><span style="color:#f0c6c8">${TC_ERROR.title}</span><span style="color:rgba(240,198,200,.8)">${TC_ERROR.desc}</span></div>
  <span class="row" style="gap:4px;flex:none;align-self:flex-start">${buttons}${tcIb('x')}</span></div></div>`;
