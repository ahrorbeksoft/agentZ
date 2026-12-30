// A browser's tab strip, with the page's icon at its real 16 px, for every mock of the round.
// In a scope of its own: the board has helpers of the same names.
var TABS = (() => {
const BLUE = '#3b9eff', GREEN = '#30a46c', RED = '#e5484d';
const TAB_CSS = `
.strip{display:flex;align-items:flex-end;gap:2px;padding:8px 8px 0;border-radius:8px 8px 0 0}
.strip.dark{background:#1f2023;color:#e8eaed}.strip.light{background:#dee1e6;color:#202124}
.tab{display:flex;align-items:center;gap:8px;height:34px;padding:0 10px;border-radius:8px 8px 0 0;font:400 12px/1 system-ui,sans-serif;width:var(--tw,190px);box-sizing:border-box;min-width:0}
.tab span.t{overflow:hidden;white-space:nowrap;text-overflow:clip;flex:1;min-width:0;line-height:16px}
.strip.dark .tab.on{background:#3c4043}.strip.light .tab.on{background:#fff}
.strip .tab.other{opacity:.65}
.ico{position:relative;flex:none;width:var(--s,16px);height:var(--s,16px);display:inline-block}
.ico svg{position:absolute;inset:0;width:100%;height:100%;display:block}
.cap{font:400 12px/1.4 'IBM Plex Sans',system-ui,sans-serif;color:#8a8f98;margin:14px 0 6px}
.cap:first-child{margin-top:0}
.big{display:flex;gap:18px;align-items:flex-start}.big>div{width:76px;text-align:center;font:400 11px/1.3 system-ui,sans-serif;color:#8a8f98}
.big .ico{--s:56px;margin-bottom:6px}
.wrap{padding:16px;background:#17181a;border-radius:10px}`;
const MARK = `<rect x="100" y="100" width="824" height="824" rx="185" fill="#161616" stroke="#4a4a4a" stroke-width="14"/><path d="M330 330H694L330 694H694" fill="none" stroke="#f4f4f4" stroke-width="84" stroke-linejoin="miter"/>`;
const icon = (over = '', dim = 1) => `<span class="ico"><svg viewBox="0 0 1024 1024"><g opacity="${dim}">${MARK}</g>${over}</svg></span>`;
const badge = (n, color = RED) => `<circle cx="760" cy="264" r="264" fill="${color}"/><text x="760" y="370" font-family="sans-serif" font-size="300" font-weight="700" fill="#fff" text-anchor="middle">${n}</text>`;
const dot = (color) => `<circle cx="790" cy="790" r="234" fill="#1f2023"/><circle cx="790" cy="790" r="180" fill="${color}"/>`;
const ring = (color) => `<rect x="60" y="60" width="904" height="904" rx="225" fill="none" stroke="${color}" stroke-width="110"/>`;
const tab = (ico, title, on = false) => `<div class="tab ${on ? 'on' : ''}">${ico}<span class="t">${title}</span></div>`;
const other = (title, color) => `<div class="tab other"><span class="ico" style="background:${color};border-radius:4px"></span><span class="t">${title}</span></div>`;
const strip = (tabs, look = 'dark', w = 190) => `<div class="strip ${look}" style="--tw:${w}px">${tabs}</div>`;
const cap = (words) => `<div class="cap">${words}</div>`;
const sheet = (html, w) => `<style>${TAB_CSS}</style><div class="wrap" style="width:${w}px;box-sizing:border-box">${html}</div>`;
return { BLUE, GREEN, RED, icon, badge, dot, ring, tab, other, strip, cap, sheet };
})();
