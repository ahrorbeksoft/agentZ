// Colors like t3code: the window from the Theme Colors round (../theme-colors/mock-theme-colors.js),
// drawn in t3code's palettes and in the user's theme. Loaded after that file; names start with t3.

// t3code's palettes (references/t3code/packages/shared/src/themePalettes.ts, dark variants),
// mapped onto the tokens the window mock reads: canvas is the editor (the thread), sidebar the
// panel (sidebar and thread panel), chrome the title bar, surfaceOverlay the popovers, the
// sidebar's row colors the ghost elements, messageSurface your bubble, border the lines.
const T3_PALETTES = {
  t3: { name: 'T3 Code Dark', canvas: '#0a0a0a', chrome: '#0a0a0a', sidebar: '#000000', overlay: '#111111', text: '#f5f5f5', muted: '#818181', placeholder: '#818181', border: '#191919', accent: '#346bf1', action: '#346bf1', actionFg: '#ffffff', message: '#141414', rowHover: '#131313', rowActive: '#1a1b1b', code: '#111111', error: '#fb414a', errorFg: '#ff6467', errorSurface: '#301214', warning: '#ffb900', update: '#51a2ff', updateSurface: '#121b34' },
  ocean: { name: 'Ocean', canvas: 'oklch(0.2426 0.0241 250.57)', chrome: 'oklch(0.2426 0.0241 250.57)', sidebar: 'oklch(0.2904 0.032 247.27)', overlay: 'oklch(0.3985 0.0182 255.72)', text: 'oklch(0.9903 0.0084 325.64)', muted: 'oklch(0.6919 0.0163 261.59)', placeholder: 'oklch(0.7216 0.0102 281.27)', border: 'oklch(0.4387 0.0395 245.44)', accent: 'oklch(0.7589 0.1058 241.55)', action: 'oklch(0.7934 0.105 199.89)', actionFg: 'oklch(0.222 0.0348 328.98)', message: 'oklch(0.4452 0.0569 243.41)', rowHover: 'oklch(0.3534 0.0423 245.04)', rowActive: 'oklch(0.3939 0.0488 244.18)', code: 'oklch(0.2966 0.0219 251.97)', error: 'oklch(0.6551 0.2211 23.47)', errorFg: 'oklch(0.7022 0.1892 22.23)', errorSurface: 'color-mix(in oklab, oklch(0.6551 0.2211 23.47) 16%, transparent)', warning: 'oklch(0.829 0.1712 81.04)', update: 'oklch(0.8408 0.0692 240.15)', updateSurface: 'oklch(0.4133 0.0519 243.86)' },
  grove: { name: 'Grove', canvas: 'oklch(0.2609 0.0215 162.75)', chrome: 'oklch(0.2609 0.0215 162.75)', sidebar: 'oklch(0.3099 0.0328 160.94)', overlay: 'oklch(0.4118 0.0144 166.63)', text: 'oklch(0.9903 0.0084 325.64)', muted: 'oklch(0.7154 0.0109 171.43)', placeholder: 'oklch(0.7392 0.0022 223.23)', border: 'oklch(0.4575 0.044 160.97)', accent: 'oklch(0.7962 0.1331 157.32)', action: 'oklch(0.7916 0.1297 83.3)', actionFg: 'oklch(0.222 0.0348 328.98)', message: 'oklch(0.4701 0.0672 158.68)', rowHover: 'oklch(0.375 0.0471 159.69)', rowActive: 'oklch(0.4169 0.0561 159.17)', code: 'oklch(0.313 0.0189 164.08)', error: 'oklch(0.6551 0.2211 23.47)', errorFg: 'oklch(0.7042 0.1875 22.23)', errorSurface: 'color-mix(in oklab, oklch(0.6551 0.2211 23.47) 16%, transparent)', warning: 'oklch(0.829 0.1712 81.04)', update: 'oklch(0.8628 0.0893 159.7)', updateSurface: 'oklch(0.437 0.0603 158.96)' },
  ember: { name: 'Ember', canvas: 'oklch(0.2459 0.0191 42.04)', chrome: 'oklch(0.2459 0.0191 42.04)', sidebar: 'oklch(0.2933 0.0296 46.88)', overlay: 'oklch(0.4011 0.0143 34.9)', text: 'oklch(0.9903 0.0084 325.64)', muted: 'oklch(0.6925 0.0152 30.96)', placeholder: 'oklch(0.7235 0.0087 4.52)', border: 'oklch(0.441 0.0402 48.81)', accent: 'oklch(0.7622 0.1241 52.08)', action: 'oklch(0.748 0.1356 29.43)', actionFg: 'oklch(0.222 0.0348 328.98)', message: 'oklch(0.448 0.0619 50.85)', rowHover: 'oklch(0.3562 0.0429 49.39)', rowActive: 'oklch(0.3966 0.0514 50.2)', code: 'oklch(0.2997 0.0172 39.97)', error: 'oklch(0.6551 0.2211 23.47)', errorFg: 'oklch(0.7022 0.1892 22.23)', errorSurface: 'color-mix(in oklab, oklch(0.6551 0.2211 23.47) 16%, transparent)', warning: 'oklch(0.829 0.1712 81.04)', update: 'oklch(0.8415 0.0796 53.52)', updateSurface: 'oklch(0.416 0.0554 50.48)' },
  iris: { name: 'Iris', canvas: 'oklch(0.226 0.0311 293.74)', chrome: 'oklch(0.226 0.0311 293.74)', sidebar: 'oklch(0.2667 0.0447 294.14)', overlay: 'oklch(0.3867 0.024 297.51)', text: 'oklch(0.9903 0.0084 325.64)', muted: 'oklch(0.6633 0.0259 301.86)', placeholder: 'oklch(0.7062 0.0145 306.61)', border: 'oklch(0.4087 0.0585 295.89)', accent: 'oklch(0.6717 0.1691 293.93)', action: 'oklch(0.7899 0.1301 337.62)', actionFg: 'oklch(0.222 0.0348 328.98)', message: 'oklch(0.4 0.087 294.18)', rowHover: 'oklch(0.3208 0.0622 294.23)', rowActive: 'oklch(0.3557 0.0732 294.22)', code: 'oklch(0.2819 0.0283 295.19)', error: 'oklch(0.6551 0.2211 23.47)', errorFg: 'oklch(0.7022 0.1892 22.23)', errorSurface: 'color-mix(in oklab, oklch(0.6551 0.2211 23.47) 16%, transparent)', warning: 'oklch(0.829 0.1712 81.04)', update: 'oklch(0.785 0.1084 296.34)', updateSurface: 'oklch(0.3724 0.0784 294.2)' },
  chat: { name: 'T3 Chat', canvas: 'oklch(0.2281 0.0204 307.47)', chrome: 'oklch(0.2281 0.0204 307.47)', sidebar: 'oklch(0.1858 0.0194 322.16)', overlay: 'oklch(0.1548 0.0132 338.9)', text: 'oklch(0.9807 0.0041 301.43)', muted: 'oklch(0.8803 0.0308 342.7)', placeholder: 'oklch(0.6571 0.0282 307.99)', border: 'oklch(0.2669 0.0153 302.43)', accent: 'oklch(0.4607 0.1853 4.1)', action: 'oklch(0.4607 0.1853 4.1)', actionFg: 'oklch(0.9012 0.0572 343.69)', message: 'oklch(0.2738 0.0255 309.08)', rowHover: 'oklch(0.2337 0.0261 338.2)', rowActive: 'oklch(0.2337 0.0261 338.2)', code: 'oklch(0.2281 0.0204 307.47)', error: 'oklch(0.4587 0.1697 3.82)', errorFg: 'oklch(0.9012 0.0572 343.69)', errorSurface: 'color-mix(in oklab, oklch(0.4587 0.1697 3.82) 16%, transparent)', warning: 'oklch(0.8369 0.1644 84.43)', update: 'oklch(0.9012 0.0572 343.69)', updateSurface: 'oklch(0.3649 0.0508 308.49)' },
};
for (const [id, p] of Object.entries(T3_PALETTES)) {
  TC_THEMES[id] = {
    name: p.name, title: p.chrome, panel: p.sidebar, ed: p.canvas, tab: p.canvas, elev: p.overlay,
    b: p.border, bv: p.border, bf: p.accent, pfb: p.accent, el: p.message, elh: p.rowHover, ela: p.rowActive, els: p.rowActive,
    gh: p.rowHover, ghs: p.rowActive, t: p.text, mu: p.muted, ph: p.placeholder, ac: p.accent, edfg: p.text,
    ok: '#34d399', del: p.errorFg, err: p.errorFg, errbg: p.errorSurface, errb: p.error,
    info: p.update, infobg: p.updateSurface, infob: p.accent, warn: p.warning, shadow: 'rgba(0,0,0,.5)',
    action: p.action, actionFg: p.actionFg,
  };
}

// The user's theme today (assets/themes/jetbrains/jetbrains-islands-dark.json).
TC_THEMES.jbi = {
  name: 'JetBrains Islands Dark', title: '#26282c', panel: '#191a1c', ed: '#191a1c', tab: '#191a1c', elev: '#26282b',
  b: '#26282c', bv: '#26282c', bf: '#467ff2', pfb: '#3474f0', el: '#393b41', elh: '#3c3e41', ela: '#494a4d', els: '#43454a',
  gh: '#3c3e41', ghs: '#43454a', t: '#dfe1e5', mu: '#b0b1b3', ph: '#6f737a', ac: '#3474f0', edfg: '#bcbec4',
  ok: '#73bd7a', del: '#f75464', err: '#fa6675', errbg: '#402929', errb: '#fa6675',
  info: '#3592c4', infobg: '#393b41', infob: '#3592c4', warn: '#f2c55c', shadow: 'rgba(0,0,0,.45)',
  action: '#3474f0', actionFg: '#ffffff',
};
// The same theme with t3code's quiet fills: rows the text at 8% (hover) and 11% (selected) over
// the sidebar, your message 8%, as t3code's dark sidebar and message surface; lines the text at 8%.
const t3Quiet = (base) => ({
  ...base,
  gh: `color-mix(in srgb, ${base.t} 8%, ${base.panel})`, ghs: `color-mix(in srgb, ${base.t} 11%, ${base.panel})`,
  elh: `color-mix(in srgb, ${base.t} 8%, ${base.panel})`, els: `color-mix(in srgb, ${base.t} 11%, ${base.panel})`,
  el: `color-mix(in srgb, ${base.t} 8%, ${base.ed})`,
  b: `color-mix(in srgb, ${base.t} 8%, ${base.ed})`, bv: `color-mix(in srgb, ${base.t} 8%, ${base.ed})`,
});
TC_THEMES.jbiq = { ...t3Quiet(TC_THEMES.jbi), name: 'JetBrains Islands Dark, quiet fills' };

// What was decided in the Theme Colors round, so the mocks show today's shapes.
const T3_DECIDED = { surf: 'A', comp: 'B', btn: 'A', row: 'B', bub: 'A', card: 'A', send: 't3' };

// The composer idle, with Send in Zed's Filled style (today) or t3code's round action button.
function t3Send(o) {
  if (o.send === 't3') return `<span style="width:28px;height:28px;border-radius:50%;background:${Z('action')};display:inline-grid;place-items:center;flex:none;color:${Z('actionFg')}">${ic('send', 'sm')}</span>`;
  return tcSend(o);
}
tcComposerInner = function (o) {
  return `<div style="padding:10px 12px 0;font-size:14px;color:${Z('ph')}">Message the agent…</div>
    <div class="row g1" style="padding:16px 8px 8px">${tcIconBtn('plus', o)}${tcPicker('<span style="color:' + Z('t') + '">✳ Claude Agent</span>', o)}<span class="grow"></span>${tcPicker('Opus 5.5 · High', o)}${tcPicker('Bypass permissions', o)}<span style="width:4px"></span>${t3Send(o)}</div>`;
};

const t3Win = (th, opts = {}, size = {}) => tcWin({ ...T3_DECIDED, ...opts }, { th, w: 1100, h: 640, ...size });

// The composer alone, in several themes side by side.
function t3ComposerSheet(send, themes) {
  const col = (th) => `<div class="col" style="width:420px;flex:none;${tcVars(th)};background:${Z('ed')};border-right:1px solid #0003">
    <div style="padding:6px 14px;font:600 11px 'IBM Plex Sans',sans-serif;color:${Z('ph')};letter-spacing:.04em;text-transform:uppercase">${TC_THEMES[th].name}</div>
    <div class="grow"></div>${tcComposer({ ...T3_DECIDED, send })}</div>`;
  return frame(`<div class="row" style="height:100%;align-items:stretch;font-family:'IBM Plex Sans',-apple-system,sans-serif">${themes.map(col).join('')}</div>`, { w: 420 * themes.length, h: 190, style: 'border-radius:10px' });
}
