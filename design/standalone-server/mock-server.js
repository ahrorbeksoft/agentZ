// Server without the app: terminal windows on the demo machines, process trees for the boot
// service, and file listings. Loaded after board/mock.js and ../network-access/mock-network.js
// (Settings rows, machine rows, dialogs); names start with ss so they don't clash with either.

// The demo machines: This Mac has the app; devbox1's server came from the app over SSH; proton
// is a VPS with no app, its server installed by the script.
const SS_HOSTS = {
  mac: { user: 'dana', host: 'MacBook-Pro', home: '/Users/dana' },
  devbox: { user: 'root', host: 'devbox1', home: '/root' },
  proton: { user: 'root', host: 'proton', home: '/root' },
};

// A shell prompt on a machine, and a command typed at it.
const ssPrompt = (machine = 'proton') => {
  const h = SS_HOSTS[machine];
  return machine === 'mac' ? `${C('tg', '➜')}  ${C('tc', B('~'))} ` : `${C('tg', `${h.user}@${h.host}`)}:${C('tb', '~')}$ `;
};
const ssCmd = (command, machine = 'proton') => `${ssPrompt(machine)}${command}`;
const ssDim = (text) => C('ph', text);
const ssOk = (text) => `${C('tg', '✓')} ${text}`;
const ssWarn = (text) => `${C('ty', '!')} ${text}`;

// A terminal window: a title bar with the window's title, then the screen.
function ssTerm(title, lines, { w = 640, h = 360, font = 12 } = {}) {
  return `<div class="m" style="width:${w}px;height:${h}px;border:1px solid #1e2127;border-radius:10px;overflow:hidden;display:flex;flex-direction:column;background:var(--term)">
    <div class="row" style="height:28px;padding:0 10px;gap:10px;background:#21252b;flex:none;position:relative">${lights()}<span class="xs mu" style="position:absolute;left:0;right:0;text-align:center;pointer-events:none">${title}</span></div>
    ${term(lines, `padding:10px 12px;font-size:${font}px;line-height:${Math.round(font * 1.42)}px`)}</div>`;
}

// Several pieces side by side, top-aligned, in one mock.
const ssSide = (pieces, { gap = 16, w } = {}) => `<div class="m row" style="display:flex;background:transparent;gap:${gap}px;align-items:flex-start;flex-wrap:nowrap;${w ? `width:${w}px;` : ''}">${pieces.join('')}</div>`;
const ssStack = (pieces, { gap = 16, w } = {}) => `<div class="m col" style="display:flex;flex-direction:column;background:transparent;gap:${gap}px;${w ? `width:${w}px;` : ''}">${pieces.join('')}</div>`;

// A file's contents, as a titled code block.
const ssFile = (path, lines, { w = 520 } = {}) => `<div class="m" style="width:${w}px;border:1px solid var(--b);border-radius:8px;overflow:hidden;background:var(--ed)"><div class="row g15" style="height:28px;padding:0 10px;background:var(--panel);border-bottom:1px solid var(--b)">${ic('file', 'xs mu')}<span class="mono-font xs mu">${path}</span></div><div class="mono-font" style="padding:8px 12px;font-size:11.5px;line-height:17px;white-space:pre;color:#c8ccd4">${lines.join('\n')}</div></div>`;

// A process tree: each node a box with its name and a detail, children indented under it with
// a line. `gone` dims a node that has exited, `fresh` marks one that just started.
function ssTree(node, depth = 0) {
  const { name, detail = '', gone = false, fresh = false, children = [], icon = 'terminal' } = node;
  const box = `<div class="row g15" style="height:30px;padding:0 10px;border-radius:6px;border:1px ${gone ? 'dashed var(--bv)' : `solid ${fresh ? 'var(--bf)' : 'var(--b)'}`};background:${gone ? 'transparent' : fresh ? 'var(--bsel)' : 'var(--panel)'};${gone ? 'opacity:.55;' : ''}white-space:nowrap;align-self:flex-start">${ic(icon, 'xs mu')}<span class="mono-font" style="font-size:12px;${gone ? 'text-decoration:line-through;' : ''}">${name}</span>${detail ? `<span class="xs" style="color:var(--ph)">${detail}</span>` : ''}</div>`;
  const kids = children.length ? `<div class="col" style="gap:6px;margin-left:18px;padding-left:14px;border-left:1px solid var(--b)">${children.map((child) => ssTree(child, depth + 1)).join('')}</div>` : '';
  return `<div class="col" style="gap:6px">${box}${kids}</div>`;
}
// A titled panel around a tree or notes.
const ssPanel = (title, body, { w = 340, h, tone = '' } = {}) => `<div class="col" style="width:${w}px;${h ? `height:${h}px;` : ''}gap:10px;padding:14px 16px;border:1px solid var(--b);border-radius:10px;background:var(--ed)"><span class="sm ${tone ? '' : 'mu'}" style="${tone ? `color:var(--${tone})` : ''}">${title}</span>${body}</div>`;
const ssNote = (text, color = 'mu') => `<span class="sm" style="color:var(--${color});line-height:1.45">${text}</span>`;

// The agents and terminals under a server, as a tree's children.
const ssWork = () => [
  { name: 'claude-agent-acp', detail: 'turn in progress', icon: 'sparkle' },
  { name: 'zsh', detail: 'npm run dev', icon: 'terminal' },
];
