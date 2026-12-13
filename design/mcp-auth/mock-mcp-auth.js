// MCP sign-in: Settings › MCP Servers as settings_page/mcp_servers.rs draws it (its rows, Add
// Server, the Remote form), the sign-in states from Zed's MCP Servers page, a thread with a
// notice, and diagrams of machines and agents. Loaded after board/mock.js,
// ../network-access/mock-network.js and ../account-sync/mock-sync.js; names start with ma.

Object.assign(ICONS, {
  info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
  'x-circle': '<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>',
  loader: '<path d="M21 12a9 9 0 1 1-6.219-8.56"/>',
  web: '<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>',
  plug: '<path d="M12 22v-5"/><path d="M9 8V2"/><path d="M15 8V2"/><path d="M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z"/>',
  user: '<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>',
});

const maMono = (text, size = 11.5) => `<span class="mono-font" style="font-size:${size}px">${text}</span>`;
const maTag = (text, color = 'mu') => `<span class="xs none" style="padding:1px 6px;border-radius:4px;background:var(--hov);color:var(--${color});white-space:nowrap">${text}</span>`;
// Zed's AiSettingItem status: a small dot on the server's name (warning for Authentication
// Required, muted and pulsing while authenticating, green when running, red on an error).
const MA_DOT = { auth: 'warn', authing: 'ph', ok: 'ok', error: 'del', expired: 'warn' };
const maDot = (state) => (state ? `<span title="" style="width:7px;height:7px;border-radius:50%;flex:none;display:inline-block;background:var(--${MA_DOT[state]})"></span>` : '');
const maSpin = () => '<span class="spin" style="width:11px;height:11px"></span>';

// The accounts menu's button ("Every account", "2 of 5"), Configure, Uninstall and the switch.
const maAccounts = (label = 'Every account') => `<span class="btn sm ghost" style="color:var(--mu);gap:4px">${ic('users', 'xs')}${label}${ic('chev-down', 'xs')}</span>`;
const maActions = ({ editable = true, on = true, accounts = 'Every account', extra = '' } = {}) => `${extra}${accounts ? maAccounts(accounts) : ''}${editable ? `${naIbtn('settings', { tip: 'Configure MCP Server' })}${naIbtn('trash', { tip: 'Uninstall MCP Server' })}` : ''}${naSwitch(on)}`;

// One server's row, as render_mcp_server_row draws it: name, its tags, the command or URL,
// notes, then the actions; `under` is a line under the row (Zed's status details).
function maRow({ name, kind = 'Remote', detail, notes = [], state = null, tags = '', under = '', actions, on = true, dim = false, editable = true, accounts = 'Every account', extra = '' }) {
  const act = actions !== undefined ? actions : maActions({ editable, on, accounts, extra });
  return `<div class="col" style="padding:12px 16px;gap:6px;${dim ? 'opacity:.55;' : ''}"><div class="row" style="gap:16px"><div class="col grow" style="gap:2px;min-width:0"><span class="row g2">${maDot(state)}<span>${name}</span>${maTag(kind)}${tags}</span><span class="sm mu trunc">${kind === 'Built-in' ? detail : maMono(detail, 12)}</span>${notes.map((n) => `<span class="xs" style="color:var(--ph)">${n}</span>`).join('')}</div><div class="row g1 none">${act}</div></div>${under}</div>`;
}

// Zed's details line under a row: an icon, a muted label, and a button at the end.
const maUnder = (icon, text, button = '', { color = 'mu', iconCls } = {}) => `<div class="row" style="gap:8px;padding:2px 0 0;min-height:26px"><span class="row g2 grow" style="min-width:0">${icon === 'spin' ? maSpin() : ic(icon, `xs ${iconCls || ''}`)}<span class="sm" style="color:var(--${color})">${text}</span></span>${button}</div>`;
const maOutlined = (label, { primary = false, icon = '' } = {}) => `<span class="btn sm ${primary ? 'primary' : ''}">${icon ? ic(icon, 'xs') : ''}${label}</span>`;

// The servers every mock starts from.
const MA = {
  agentz: () => maRow({ name: 'agentz', kind: 'Built-in', detail: 'agentZ’s own tools: threads, tasks, workspaces, terminals and commands.', editable: false }),
  github: (o = {}) => maRow({ name: 'github', kind: 'Local', detail: 'npx -y @modelcontextprotocol/server-github', ...o }),
  linear: (o = {}) => maRow({ name: 'linear', detail: 'https://mcp.linear.app/mcp', notes: o.notes || [], ...o }),
  notion: (o = {}) => maRow({ name: 'notion', detail: 'https://mcp.notion.com/mcp', ...o }),
  sentry: (o = {}) => maRow({ name: 'sentry', detail: 'https://mcp.sentry.dev/mcp', ...o }),
};
const MA_NOT_CURSOR = 'Not given to Cursor, which takes local servers only.';

// The page: MCP Servers, the machine picker, Add Server, then the section of rows.
const maHeader = (machine = 'This Mac', { picker = true } = {}) => `<div class="row" style="justify-content:space-between;gap:12px;min-height:28px"><span class="row" style="gap:6px;font-size:17px"><span class="mu">Settings</span>${ic('chev-right', 'sm mu')}<span>MCP Servers</span></span><span class="row g2">${picker ? naDd(machine, { icon: ic(machine === 'Shared' ? 'layers' : machine === 'This Mac' ? 'laptop' : 'server', 'sm mu') }) : ''}<span class="btn sm ghost">${ic('plus', 'xs')}Add Server${ic('chev-down', 'xs')}</span></span></div>`;
const maSection = (rows, caption = 'Every agent and account gets these in agentZ threads.', { note = '' } = {}) => maFormSection(caption, rows, { note });
const maPage = (body, { w = 760, h = 560, machine = 'This Mac', picker = true, over = '' } = {}) => naPiece(`<div class="col" style="width:${w}px;padding:24px 32px 32px;gap:22px">${maHeader(machine, { picker })}${body}</div>${over}`, { w, h });

// The Remote form (form.rs): crumbs, Server (name, URL), Headers, then what an option adds,
// and Cancel and Save.
// Rows are the title and description on the left, the field on the right, as form.rs lays them.
const maFormRow = (title, desc, field) => `<div class="row" style="padding:12px 16px;gap:24px;align-items:flex-start"><div class="col" style="gap:2px;width:46%;flex:none"><span>${title}</span><span class="sm mu">${desc}</span></div><div class="grow">${field}</div></div>`;
// A form section: a bold title (and an action at its right), the card, a note under it.
const maFormSection = (title, rows, { right = '', note = '' } = {}) => `<div class="col" style="gap:8px"><div class="row" style="justify-content:space-between;min-height:18px"><span class="b6">${title}</span>${right}</div><div class="col" style="border:1px solid var(--b);border-radius:8px;background:var(--panel)">${rows.map((row, index) => `<div style="${index < rows.length - 1 ? 'border-bottom:1px solid var(--b)' : ''}">${row}</div>`).join('')}</div>${note ? `<span class="sm mu">${note}</span>` : ''}</div>`;
const maHeaderPair = (key, value) => `<div class="row g2">${naField(key)}<span class="mu">=</span><span class="grow">${naField(value, { mono: true })}</span>${naIbtn('x')}</div>`;
function maForm({ name = 'linear', url = 'https://mcp.linear.app/mcp', headers = [], extra = [], crumb = 'Configure MCP Server', w = 760, h = 760, over = '', after = '', local = null, pairsNote = '' } = {}) {
  const head = `<div class="row" style="gap:6px;min-height:28px;font-size:17px"><span class="mu">Settings</span>${ic('chev-right', 'sm mu')}<span class="mu">MCP Servers</span>${ic('chev-right', 'sm mu')}<span>${crumb}</span><span class="grow"></span><span class="row g15 sm mu">${ic('laptop', 'sm mu')}This Mac</span></div>`;
  const server = maFormSection('Server', [
    maFormRow('Server Name', 'Required. A unique name used to identify this MCP server.', naField(name)),
    ...(local ? [
      maFormRow('Command', 'Required. Path to the executable that launches the server.', naField(local.command, { mono: true })),
      maFormRow('Arguments', 'Space-separated arguments passed to the command.', naField(local.args, { mono: true })),
    ] : [maFormRow('URL', 'Required. The base URL of the remote MCP server.', naField(url, { mono: true }))]),
  ]);
  const headerRows = headers.length ? headers.map(([k, v]) => maHeaderPair(k, v)).join('') : '<span class="mu">None.</span>';
  const headersSection = maFormSection(local ? 'Environment Variables' : 'Headers', [`<div class="col" style="padding:12px 16px;gap:8px">${headerRows}</div>`], { right: naBtn('Add', { icon: 'plus', ghost: true }), note: `${local ? 'Environment variables provided to the server process.' : 'HTTP headers sent with each request to the server.'}${pairsNote}` });
  const buttons = `<div class="row g2" style="justify-content:flex-end">${naBtn('Cancel')}${naBtn('Save', { primary: true })}</div>`;
  return naPiece(`<div class="col" style="width:${w}px;padding:24px 32px 32px;gap:22px">${head}${server}${headersSection}${extra.join('')}${after}${buttons}</div>${over}`, { w, h });
}

// A thread: its title bar, a few turns, then what an option adds, over the composer.
function maThread(body, { w = 760, h = 520, title = 'Triage this week’s Linear bugs', agent = 'Claude Agent', ask = 'Look through this week’s Linear bugs and group them by area.' } = {}) {
  return `<div class="m" style="width:${w}px;height:${h}px;display:flex;flex-direction:column;background:var(--ed)">
    <div class="row" style="height:36px;padding:0 14px;gap:8px;border-bottom:1px solid var(--b);background:var(--panel);font-size:13px;flex:none"><span class="glyph sm">✻</span><span>${title}</span><span class="grow"></span><span class="xs mu">${agent} · This Mac</span></div>
    <div class="col grow" style="padding:16px 28px;gap:12px;font-size:13px;line-height:1.55;overflow:hidden">
      <div style="align-self:flex-end;background:var(--hov);border-radius:10px;padding:8px 12px;max-width:440px">${ask}</div>
      ${body}
    </div>
    <div style="margin:0 20px 16px;border:1px solid var(--b);border-radius:10px;padding:10px 12px;color:var(--ph);font-size:13px;background:var(--panel);flex:none">Message ${agent}…</div></div>`;
}
const maTool = (name, state = 'failed', detail = '') => `<div class="row g2 sm" style="color:var(--mu)">${ic('hammer', 'xs')}<span class="mono-font" style="font-size:12px">${name}</span>${state === 'failed' ? `<span class="delc">Failed</span>` : state === 'ok' ? '<span class="okc">✓</span>' : state === 'running' ? maSpin() : ''}${detail ? `<span style="color:var(--ph)">${detail}</span>` : ''}</div>`;

// The browser step: a browser window with a sign-in page or the callback page.
const maConsent = (host = 'linear.app') => `<div class="col" style="height:100%;align-items:center;justify-content:center;gap:14px;background:#f6f7f9;color:#1b1f26;font:14px/1.4 -apple-system,sans-serif"><div style="width:44px;height:44px;border-radius:10px;background:#5e6ad2;display:grid;place-items:center;color:#fff;font-weight:700">L</div><div style="font-size:18px;font-weight:600">agentZ wants to access your Linear workspace</div><div style="color:#6b7280">northwind · dana@northwind.dev</div><div style="color:#6b7280;font-size:13px">Read and write issues, projects and comments</div><div class="row" style="gap:10px"><span style="padding:7px 16px;border-radius:6px;border:1px solid #d1d5db">Cancel</span><span style="padding:7px 16px;border-radius:6px;background:#5e6ad2;color:#fff">Authorize</span></div><div style="color:#9ca3af;font-size:11.5px">Redirects to ${host === 'linear.app' ? 'http://127.0.0.1:53817/callback' : host}</div></div>`;
const maDone = (title = 'Authorization Successful', message = 'You can close this tab and return to agentZ.', ok = true) => `<div class="col" style="height:100%;align-items:center;justify-content:center;gap:10px;background:#1b1d22;color:#e6e9ee;font:14px/1.4 -apple-system,sans-serif"><div style="width:40px;height:40px;border-radius:50%;background:${ok ? 'rgba(161,193,129,.18)' : 'rgba(208,114,119,.18)'};display:grid;place-items:center;color:${ok ? '#a1c181' : '#d07277'}">${ok ? ic('check', '') : ic('x', '')}</div><div style="font-size:18px;font-weight:600">${title}</div><div style="color:#a9afbc">${message}</div></div>`;

// A dialog over the dimmed page.
const maDim = (page, dialog, { w = 760, h = 560 } = {}) => `<div class="m" style="width:${w}px;height:${h}px;background:var(--ed);position:relative;overflow:hidden"><div style="position:absolute;inset:0;opacity:.55">${page}</div><div class="modal-back"></div><div style="position:absolute;inset:0;display:grid;place-items:center;z-index:16">${dialog}</div></div>`;

// Diagrams: an agent, agentZ's server, the MCP server, with what travels between them.
const maAgent = (name, sub, o) => asBox('bot', name, sub, { w: 150, ...o });
const maServer = (machine, sub, o) => asBox(machine === 'This Mac' ? 'laptop' : 'server', `agentZ server · ${machine}`, sub, { w: 190, ...o });
const maMcp = (sub = 'mcp.linear.app', o) => asBox('globe', 'linear (MCP)', sub, { w: 160, ...o });
const maFlow = (...parts) => `<div class="row" style="gap:10px;align-items:center">${parts.join('')}</div>`;
const maKey = (text, color = 'ph') => `<span class="mono-font" style="font-size:10.5px;color:var(--${color})">${text}</span>`;

// The sign-in card in a thread (t3code's McpSignInCard): the server, its address, why, and
// Sign In; `state` ready, authing or done (it settles into a quiet row).
function maCard({ state = 'ready', server = 'linear', url = 'https://mcp.linear.app/mcp', why = 'Claude needs this sign-in to use the server. You’ll finish it in your browser.', button = 'Sign In', extra = '' } = {}) {
  if (state === 'done') return `<div class="row g2 sm" style="color:var(--mu)">${ic('plug', 'xs')}<span>Signed in to ${server}</span>${ic('check', 'xs okc')}</div>`;
  const action = state === 'authing' ? `<span class="row g15 sm mu">${maSpin()}Authenticating…</span>${maOutlined('Cancel')}` : `${extra}${maOutlined(button, { primary: true })}`;
  return `<div class="col" style="gap:8px;padding:12px 14px;border:1px solid var(--b);background:var(--panel);border-radius:8px;max-width:620px"><div class="row" style="gap:10px"><span style="width:28px;height:28px;border-radius:6px;background:#3f4552;display:grid;place-items:center;flex:none">${ic('plug', 'sm')}</span><span class="col grow" style="gap:1px;min-width:0"><span>${server} needs a sign-in in agentZ</span><span class="xs mono-font trunc" style="color:var(--ph)">${url}</span></span>${action}</div><span class="xs" style="color:var(--ph)">${why}</span></div>`;
}

// The diagrams here have four boxes in a row, wider than account sync's.
const maDiagram = (html, options = {}) => asDiagram(html, { w: 1120, ...options });
