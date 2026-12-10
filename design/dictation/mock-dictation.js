// Dictation: the pieces this round's mocks share. Loaded after board/mock.js and the
// composer-subthreads round's helpers (cs…); names here start with dc.

Object.assign(ICONS, {
  mic: '<path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/>',
  'mic-off': '<line x1="2" x2="22" y1="2" y2="22"/><path d="M18.89 13.23A7.12 7.12 0 0 0 19 12v-2"/><path d="M5 10v2a7 7 0 0 0 12 5"/><path d="M15 9.34V5a3 3 0 0 0-5.68-1.33"/><path d="M9 9v3a3 3 0 0 0 5.12 2.12"/><line x1="12" x2="12" y1="19" y2="22"/>',
  volume: '<path d="M11 5 6 9H2v6h4l5 4V5z"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/>',
});

// A waveform: bars whose heights follow the level, newest at the right.
const DC_LEVELS = [0.15, 0.3, 0.55, 0.8, 0.6, 0.35, 0.7, 0.95, 0.75, 0.4, 0.25, 0.5, 0.85, 0.65, 0.3, 0.2, 0.45, 0.7, 0.55, 0.3, 0.15, 0.35, 0.6, 0.9, 0.7, 0.4, 0.2, 0.3];
const dcWave = ({ bars = 28, h = 18, w = 2, gap = 2, color = 'var(--t)', fade = true } = {}) => `<span class="row" style="gap:${gap}px;height:${h}px;align-items:center;flex:none">${Array.from({ length: bars }, (_, index) => DC_LEVELS[(index * 7) % DC_LEVELS.length]).map((level, index) => `<i style="display:block;width:${w}px;height:${Math.max(2, Math.round(level * h))}px;border-radius:${w}px;background:${color};opacity:${fade ? (0.35 + 0.65 * (index / bars)).toFixed(2) : 1}"></i>`).join('')}</span>`;
const dcDot = (color = 'var(--del)') => `<span style="width:8px;height:8px;border-radius:50%;background:${color};flex:none"></span>`;
const dcRound = (html, style = '') => `<span style="width:28px;height:28px;border-radius:50%;display:inline-grid;place-items:center;flex:none;${style}">${html}</span>`;
const dcMic = (style = '') => dcRound(ic('mic', 'sm'), `color:var(--mu);${style}`);

// The composer as decided (topic 1 A with the user's mic): + · who answers · mode at the left,
// the mic then Send at the right.
const DC_CHIP = () => `${csChip(`${csLogo('claude')}Opus 5.5 · High ${ic('chev-down', 'xs mu')}`, 'background:rgba(255,255,255,.07)')}${csChip(`${ic('zap', 'xs mu')}Bypass ${ic('chev-down', 'xs mu')}`)}`;
const dcComposer = ({ text = '', right = `${dcMic()}${csSendIdle()}`, top = '', border, bg, hint = '', left = DC_CHIP() } = {}) => csComposer({ text, left, right, send: '', top, border, bg, hint });
// A conversation above, the composer at the bottom.
const dcScene = (composer, { w = 700, h = 430, above = '', conversation } = {}) => csFrame(`<div class="col" style="height:100%"><div class="grow" style="overflow:hidden;padding-top:16px">${conversation ?? `${puBubble(CS_ASK)}${puPara('The bundle is 1.4 MB and the cart reducer runs on every keystroke. I split the bundle and memoized the cart; the page is interactive in 1.6 s now.')}`}</div>${above}${composer}<div style="height:12px"></div></div>`, { w, h, pad: '0 22px' });

// Text as it's heard: the firm part, then the part still changing (dimmed).
const DC_FIRM = 'Now do the same for the product page, and';
const DC_VOLATILE = ' check the image sizes too';
const dcLive = (firm = DC_FIRM, volatile = DC_VOLATILE, style = 'color:var(--ph)') => `${firm}<span style="${style}">${volatile}</span>`;
const dcCaret = () => '<span style="display:inline-block;width:1.5px;height:16px;background:var(--ac);vertical-align:-3px;margin-left:1px"></span>';
const dcTimer = (text = '0:07') => `<span class="xs" style="color:var(--mu);font-variant-numeric:tabular-nums">${text}</span>`;
