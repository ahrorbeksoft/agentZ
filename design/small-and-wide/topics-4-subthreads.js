// Subthreads and agents' own subagents, topics on this board: the state mark every later mock
// draws with (`ui.subState`, `ui.subWord`), subthreads at work, their results, agents' own
// beside them, the panel's list, an open one, and a map of many. Styles: subthreads.css.

const STX_LOGOS = {
  claude: ['0 0 256 257', '#d97757', 'm50.228 170.321 50.357-28.257.843-2.463-.843-1.361h-2.462l-8.426-.518-28.775-.778-24.952-1.037-24.175-1.296-6.092-1.297L0 125.796l.583-3.759 5.12-3.434 7.324.648 16.202 1.101 24.304 1.685 17.629 1.037 26.118 2.722h4.148l.583-1.685-1.426-1.037-1.101-1.037-25.147-17.045-27.22-18.017-14.258-10.37-7.713-5.25-3.888-4.925-1.685-10.758 7-7.713 9.397.649 2.398.648 9.527 7.323 20.35 15.75L94.817 91.9l3.889 3.24 1.555-1.102.195-.777-1.75-2.917-14.453-26.118-15.425-26.572-6.87-11.018-1.814-6.61c-.648-2.723-1.102-4.991-1.102-7.778l7.972-10.823L71.42 0 82.05 1.426l4.472 3.888 6.61 15.101 10.694 23.786 16.591 32.34 4.861 9.592 2.592 8.879.973 2.722h1.685v-1.556l1.36-18.211 2.528-22.36 2.463-28.776.843-8.1 4.018-9.722 7.971-5.25 6.222 2.981 5.12 7.324-.713 4.73-3.046 19.768-5.962 30.98-3.889 20.739h2.268l2.593-2.593 10.499-13.934 17.628-22.036 7.778-8.749 9.073-9.657 5.833-4.601h11.018l8.1 12.055-3.628 12.443-11.342 14.388-9.398 12.184-13.48 18.147-8.426 14.518.778 1.166 2.01-.194 30.46-6.481 16.462-2.982 19.637-3.37 8.88 4.148.971 4.213-3.5 8.62-20.998 5.184-24.628 4.926-36.682 8.685-.454.324.519.648 16.526 1.555 7.065.389h17.304l32.21 2.398 8.426 5.574 5.055 6.805-.843 5.184-12.962 6.611-17.498-4.148-40.83-9.721-14-3.5h-1.944v1.167l11.666 11.406 21.387 19.314 26.767 24.887 1.36 6.157-3.434 4.86-3.63-.518-23.526-17.693-9.073-7.972-20.545-17.304h-1.36v1.814l4.73 6.935 25.017 37.59 1.296 11.536-1.814 3.76-6.481 2.268-7.13-1.297-14.647-20.544-15.1-23.138-12.185-20.739-1.49.843-7.194 77.448-3.37 3.953-7.778 2.981-6.48-4.925-3.436-7.972 3.435-15.749 4.148-20.544 3.37-16.333 3.046-20.285 1.815-6.74-.13-.454-1.49.194-15.295 20.999-23.267 31.433-18.406 19.702-4.407 1.75-7.648-3.954.713-7.064 4.277-6.286 25.47-32.405 15.36-20.092 9.917-11.6-.065-1.686h-.583L44.07 198.125l-12.055 1.555-5.185-4.86.648-7.972 2.463-2.593 20.35-13.999-.064.065Z'],
  codex: ['100 100 411 411', 'currentColor', 'M252.794 108.802C289.191 99.0484 326.265 110.305 351.148 135.135C385.113 126.072 422.85 134.862 449.492 161.505C476.136 188.149 484.925 225.888 475.862 259.85V259.854C500.696 284.735 511.95 321.81 502.198 358.207C492.447 394.602 464.161 421.084 430.215 430.217C421.083 464.162 394.603 492.448 358.206 502.199C321.812 511.951 284.734 500.693 259.852 475.864C225.887 484.927 188.15 476.137 161.507 449.495C134.864 422.851 126.073 385.111 135.136 351.149C110.304 326.266 99.0496 289.192 108.801 252.795C118.552 216.4 146.84 189.918 180.784 180.785C189.917 146.841 216.396 118.553 252.794 108.802ZM374.292 407.145C374.292 411.271 372.092 415.086 368.517 417.148L283.723 466.102C302.487 480.585 327.555 486.459 352.217 479.852C386.997 470.532 410.068 439.312 410.555 405.006V317.717C410.555 315.08 409.125 312.621 406.843 311.303L374.292 292.509V407.145ZM251.868 415.897C248.296 417.959 243.893 417.959 240.317 415.897L155.526 366.942C152.366 390.436 159.811 415.08 177.866 433.136H177.863C203.325 458.594 241.896 462.962 271.85 446.232L347.449 402.586C349.735 401.268 351.148 398.8 351.148 396.163V358.579L251.868 415.897ZM368.602 220.628C366.319 219.309 363.474 219.318 361.191 220.637L328.641 239.431L427.921 296.749C431.496 298.811 433.697 302.627 433.697 306.752V404.661C455.622 395.654 473.244 376.881 479.851 352.218C489.169 317.442 473.668 281.85 444.201 264.274L368.602 220.628ZM177.303 206.34C155.377 215.348 137.756 234.122 131.148 258.783C121.832 293.561 137.331 329.153 166.799 346.727L242.398 390.373C244.68 391.692 247.525 391.684 249.807 390.366L282.357 371.572L183.078 314.253C179.504 312.189 177.303 308.375 177.303 304.251V206.34ZM259.849 279.145V331.858L305.5 358.213L351.15 331.858V279.145L305.5 252.789L259.849 279.145ZM327.276 144.9C308.512 130.418 283.445 124.543 258.782 131.15C224.002 140.471 200.931 171.691 200.445 205.995V293.286C200.445 295.923 201.875 298.381 204.158 299.7L236.707 318.493V203.856C236.707 199.731 238.909 195.916 242.483 193.853L327.276 144.9ZM433.137 177.867C407.675 152.407 369.103 148.038 339.149 164.769L263.55 208.415C261.265 209.734 259.852 212.202 259.852 214.838V252.423L359.132 195.105C362.703 193.041 367.108 193.041 370.682 195.105L455.473 244.06C458.635 220.567 451.189 195.922 433.135 177.867H433.137Z'],
};
const stxLogo = (item, size = 14, cls = '') => {
  const [box, color, path] = STX_LOGOS[item.agent] || STX_LOGOS.claude;
  return `<svg class="stx-logo ${cls}" viewBox="${box}" width="${size}" height="${size}" style="color:${color}"><path fill-rule="evenodd" d="${path}"/></svg>`;
};

// The demo batch: a storefront's checkout page, split up. `own` marks the agent's own subagents.
const stxPort = { title: 'Port the icon picker', state: 'working', time: '8m', plan: [3, 5], now: [['Running', 'npm test -- icons'], ['Edited', 'src/components/IconPicker.tsx'], ['Read', 'src/lib/icons.ts']], added: 118, model: 'Opus 5.5' };
const stxDraw = { title: 'Draw the missing icons', state: 'working', time: '2m', now: [['Edited', 'public/icons/refund.svg'], ['Edited', 'public/icons/receipt.svg'], ['Read', 'public/icons/cart.svg']], model: 'Opus 5.5', kid: true };
const stxReview = { title: 'Review the pay route', agent: 'codex', state: 'needs', time: '4m', plan: [2, 4], ask: 'npm audit --omit=dev', now: [['Wants to run', 'npm audit --omit=dev'], ['Read', 'src/app/api/orders/route.ts'], ['Read', 'src/lib/pay.ts']], model: 'GPT-5.5' };
const stxTests = { title: 'Write checkout tests', agent: 'codex', state: 'done', time: '2m 30s', plan: [4, 4], added: 214, result: 'Added nine tests for the cart, the pay button and the failed payment. All pass.', short: 'Added nine tests; all pass', files: [['tests/checkout.test.tsx', 196], ['tests/fixtures/cart.ts', 18]], model: 'GPT-5.5' };
const stxLogin = { title: 'Fix the flaky login test', state: 'failed', time: '1m 35s', plan: [1, 3], result: 'API Error: Connection error.', short: 'API Error: Connection error.', model: 'Opus 5.5' };
const stxI18n = { title: 'Translate the receipts', state: 'queued', time: '', plan: [0, 3], model: 'Opus 5.5' };
const stxStopped = { ...stxI18n, state: 'stopped', time: '1m 5s', plan: [1, 3], added: 41, result: 'You stopped it. Uzbek is in; Russian and German aren’t.', short: 'You stopped it. Uzbek is in; Russian and German aren’t.', files: [['src/i18n/uz.json', 41]] };
const stxPrices = { title: 'Find every price format', own: true, state: 'working', time: '3m', now: [['Searching', '“toFixed(2)” in src'], ['Read', 'src/lib/money.ts'], ['Read', 'src/components/CartRow.tsx']], result: 'Prices are formatted in four places; only CartRow rounds.', short: 'Prices are formatted in four places; only CartRow rounds', model: 'Haiku 5.5' };
const stxMobile = { title: 'Try it on a phone', own: true, state: 'stopped', time: '1m 50s', short: 'Stopped with the turn', now: [], model: 'Haiku 5.5' };
const stxPricesDone = { ...stxPrices, state: 'done', time: '3m 20s' };
const stxPortDone = { ...stxPort, state: 'done', time: '9m 4s', plan: [5, 5], short: 'The picker is ported: the grid, the search and the keyboard moves', result: 'The picker is ported: the grid, the search and the keyboard moves.' };
const stxBatch = [stxPort, stxTests, stxReview, stxPrices];
const stxEight = [stxReview, stxLogin, stxPort, stxDraw, stxPrices, stxI18n, stxTests, stxMobile];

// ---- The state mark's options. Other files' items may name states as the board's kits do.
const STX_WORDS = { queued: 'Queued', working: 'Working', needs: 'Needs you', done: 'Done', failed: 'Failed', stopped: 'Stopped' };
const STX_COLORS = { queued: 'ph', working: 'ac', needs: 'warn', done: 'ok', failed: 'del', stopped: 'ph' };
const stxState = (item) => ({ pending: 'needs', awaiting: 'needs', idle: 'stopped' }[item.state] || (STX_WORDS[item.state] ? item.state : 'done'));
const stxColor = (item) => `var(--${STX_COLORS[stxState(item)]})`;
const stxFaded = (state) => (state === 'queued' || state === 'stopped' ? 'stx-dim' : '');
const STX_SIGNS = { needs: '<path d="M12 4v9"/><path d="M12 19.5v.5"/>', done: '<path d="m5 13 5 5 9-11"/>', failed: '<path d="m6 6 12 12"/><path d="M18 6 6 18"/>', stopped: '<path d="M7 7h10v10H7z" fill="currentColor"/>' };
const stxCircle = (attrs) => `<circle cx="11" cy="11" r="10" ${attrs}/>`;
const stxRing = (inner, turning = false) => `<svg class="stx-o ${turning ? 'stx-turning' : ''}" viewBox="0 0 22 22">${inner}</svg>`;

function stxRingMark(item) {
  const state = stxState(item);
  const color = stxColor(item);
  const rings = {
    queued: stxRing(stxCircle('stroke="var(--ph)" stroke-dasharray="1.6 3.64" opacity=".8"')),
    working: stxRing(stxCircle('stroke="var(--ac)" opacity=".25"')) + stxRing(stxCircle('stroke="var(--ac)" stroke-dasharray="20 60"'), true),
    needs: stxRing(stxCircle('stroke="var(--warn)"')),
    failed: stxRing(stxCircle('stroke="var(--del)"')),
    done: '',
    stopped: '',
  };
  const badge = STX_SIGNS[state] ? `<span class="stx-badge" style="background:${color}"><svg viewBox="0 0 24 24">${STX_SIGNS[state]}</svg></span>` : '';
  return `<span class="stx-mark stx-ring">${rings[state]}${stxLogo(item, state === 'done' || state === 'stopped' ? 15 : 12, stxFaded(state))}${badge}</span>`;
}

const STX_CUT = 'stroke="#1f232a" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" fill="none"';
const STX_GLYPHS = {
  queued: '<circle cx="7" cy="7" r="6" fill="none" stroke="var(--ph)" stroke-width="1.5" stroke-dasharray="1.7 2.01"/>',
  working: '<circle cx="7" cy="7" r="6" fill="none" stroke="var(--ac)" stroke-width="1.5" opacity=".28"/><circle class="stx-turning" cx="7" cy="7" r="6" fill="none" stroke="var(--ac)" stroke-width="1.5" stroke-linecap="round" stroke-dasharray="13 40"/><circle cx="7" cy="7" r="2.2" fill="var(--ac)"/>',
  needs: `<circle cx="7" cy="7" r="7" fill="var(--warn)"/><path d="M7 3.6v4M7 10.2v.1" ${STX_CUT}/>`,
  done: `<circle cx="7" cy="7" r="7" fill="var(--ok)"/><path d="m4.2 7.3 2 2 3.7-4.3" ${STX_CUT}/>`,
  failed: `<circle cx="7" cy="7" r="7" fill="var(--del)"/><path d="m4.7 4.7 4.6 4.6M9.3 4.7 4.7 9.3" ${STX_CUT}/>`,
  stopped: '<circle cx="7" cy="7" r="6" fill="none" stroke="var(--ph)" stroke-width="1.5"/><rect x="4.9" y="4.9" width="4.2" height="4.2" rx=".8" fill="var(--ph)"/>',
};
const stxGlyphMark = (item) => `<span class="stx-mark"><svg class="stx-glyph" viewBox="0 0 14 14" style="overflow:visible">${STX_GLYPHS[stxState(item)]}</svg>${stxLogo(item, 14)}</span>`;

const stxCornerFill = (state) => (state === 'queued' || state === 'stopped' ? 'background:var(--stx-bg,var(--panel));border:1.5px solid var(--ph)' : `background:var(--${STX_COLORS[state]})`);
const stxDotMark = (item) => `<span class="stx-mark">${stxLogo(item, 16)}<i class="stx-corner is-${stxState(item)}" style="${stxCornerFill(stxState(item))}"></i></span>`;

const stxEdgeFill = (state) => (state === 'working' ? '' : state === 'queued' ? 'background:repeating-linear-gradient(var(--ph) 0 3px,transparent 3px 5px)' : state === 'stopped' ? 'background:#565c69' : `background:var(--${STX_COLORS[state]})`);
const stxEdgeMark = (item) => `<span class="stx-mark"><i class="stx-edge is-${stxState(item)}" style="${stxEdgeFill(stxState(item))}"></i>${stxLogo(item, 15, stxFaded(stxState(item)))}</span>`;

function stxPlanMark(item) {
  const state = stxState(item);
  const track = stxCircle('stroke="#4a505d"');
  const share = state === 'done' ? 1 : item.plan ? item.plan[0] / item.plan[1] : 0;
  const turning = state === 'working' && !item.plan;
  const arc = turning ? stxRing(stxCircle('stroke="var(--ac)" stroke-dasharray="14 60"'), true)
    : share ? stxRing(`<g transform="rotate(-90 11 11)">${stxCircle(`stroke="${stxColor(item)}" stroke-width="2.2" stroke-dasharray="${(share * 62.83).toFixed(1)} 63"`)}</g>`) : '';
  return `<span class="stx-mark stx-ring">${stxRing(track)}${arc}${stxLogo(item, 12, stxFaded(state))}</span>`;
}

// The state's words at a row's end: a time says enough while nothing is wrong.
const stxWord = (item) => {
  const state = stxState(item);
  if (state === 'needs' || state === 'failed') return `<span class="stx-word" style="color:${stxColor(item)}"><b>${STX_WORDS[state]}</b></span>`;
  return `<span class="stx-word">${state === 'queued' || state === 'stopped' ? STX_WORDS[state] : item.time}</span>`;
};
const stxFullWord = (item) => {
  const state = stxState(item);
  return `<span class="stx-word"><b style="color:${state === 'stopped' || state === 'queued' ? 'var(--mu)' : stxColor(item)}">${STX_WORDS[state]}</b>${item.time && state !== 'needs' && state !== 'failed' ? ` ${item.time}` : ''}</span>`;
};
const stxPlanWord = (item) => (stxState(item) === 'working' && item.plan ? `<span class="stx-word"><span style="color:var(--mu)">${item.plan[0]} of ${item.plan[1]}</span> · ${item.time}</span>` : stxWord(item));

// ---- Pieces every mock below shares.
const stxTab = (ui, item, on, close = on) => `<div class="pn-tab pn-ws-tab ${on ? 'on' : ''}" style="flex:0 1 auto;min-width:70px;padding:0 11px;gap:8px;--stx-bg:var(--${on ? 'ed' : 'panel'})">${ui.subState(item)}<span class="t">${item.title}</span>${close ? `<span class="x">${ic('x', 'xs')}</span>` : ''}</div>`;
const stxTag = (item) => (item.own ? '<span class="stx-tag">Subagent</span>' : '');
const stxStat = (item) => (item.added ? `<span class="stx-word" style="color:var(--ok)">+${item.added}</span>` : '');
const stxStep = ([verb, what]) => `${verb} <b class="stx-code">${what}</b>`;
// What it does now. Its last steps take turns, as they would while it works.
const stxNow = (item, column = false) => `<div class="stx-now ${column ? 'is-col' : ''}"><div>${[...item.now, item.now[0]].map((step) => `<div>${stxStep(step)}</div>`).join('')}</div></div>`;
const stxSay = (item) => (stxState(item) === 'working' ? stxNow(item) : `<span class="stx-sub grow" ${stxState(item) === 'failed' ? 'style="color:var(--del)"' : ''}>${stxState(item) === 'needs' ? `Wants to run <b class="stx-code">${item.ask}</b>` : item.short || 'Starts when another ends'}</span>`);
const stxAnswer = '<span class="stx-act"><span class="btn sm primary">Allow Once</span><span class="btn sm">Deny</span></span>';
const stxStop = `<span class="ibtn sm" style="color:var(--del)">${ic('square', 'sm')}</span>`;
const stxOpen = `<span class="stx-link">Open ${ic('external', 'xs')}</span>`;
const stxChev = `<span class="stx-chev">${ic('chev-right', 'xs')}</span>`;
const stxMd = (html) => `<div class="stx-md">${html}</div>`;
const stxTestsText = `<p>${stxTests.result}</p><ul><li>The cart keeps its total when a line is removed</li><li>Pay is off while a payment is on its way</li><li>A declined card shows the bank’s reason</li></ul>`;
const stxAsked = `${pnBubble('Finish the checkout page')}${stxMd('<p>I split it up: three subthreads, and a search I run myself.</p>')}`;
const stxConv = (body, { w = 720, h = 420, user = true } = {}) => frame(`<div class="stx-conv">${user ? stxAsked : ''}${body}</div>`, { w, h });
const stxWaiting = (text) => `<div class="pn-meta"><span class="spin" style="animation:stx-turn 1.2s linear infinite"></span>${text}</div>`;

const stxSheet = (ui) => frame(`<div class="row" style="height:100%;align-items:stretch">
  <div class="stx-panel none" style="width:300px;border-right:1px solid var(--b);padding:8px 0">${[stxReview, stxLogin, stxPort, stxPrices, stxI18n, stxTests, stxMobile].map((item, i) => `<div class="stx-p is-one ${i === 2 ? 'is-on' : ''}">${ui.subState(item)}<span class="stx-t grow" style="font-weight:400">${item.title}</span>${ui.subWord(item)}</div>`).join('')}</div>
  <div class="grow"><div class="pn-tabbar" style="height:36px;background:var(--panel);border-bottom:1px solid var(--b)">${stxTab(ui, stxPort, true)}${stxTab(ui, stxReview)}</div>
  <div class="stx-six" style="--stx-bg:var(--ed)">${[stxI18n, stxPort, stxReview, stxTests, stxLogin, stxStopped].map((item) => `<div>${ui.subState(item)}<span>${STX_WORDS[item.state]}</span></div>`).join('')}</div></div></div>`, { w: 720, h: 214 });

TOPICS.push({
  id: 'sub-state', section: 'Subthreads', title: 'A subthread’s state, everywhere', component: true, size: 'medium', rec: 'A',
  ask: 'One mark for the panel, the conversation and the tabs. The topics after this one draw with it.',
  now: 'The agent’s logo has a blue dot while it runs, in the panel and on its tab. Waiting for you is the same blue dot; done, failed and stopped have none. In the conversation there’s a spinner, a warning sign, a check or a cross beside the logo instead.',
  nowImg: '../side-and-full/img/now-list.png',
  issues: ['One that waits for you looks like one that works.', 'Done, failed and stopped look the same in the panel.', 'The conversation and the panel use different marks.'],
  options: [
    { key: 'A', name: 'A ring that turns, a sign when it stops', from: 'new, from the ring macOS turns round an app while it updates',
      desc: 'A ring turns round the agent’s logo while it works and is dashed while it’s queued. When it needs you or ends, a small sign sits at the corner: !, ✓, × or a square. Only needing you and failing keep a colored ring.',
      good: 'Agent and state in one 22 px mark; each state also has its own shape, so it doesn’t rest on color.', cost: 'The logo is 12 px inside the ring, a little smaller than today’s 14.',
      ui: { subState: stxRingMark, subWord: stxWord }, mock: stxSheet },
    { key: 'B', name: 'A sign for each state, then the logo', from: 'GitHub’s checks; Linear’s status icons',
      desc: 'A 14 px sign leads: a dashed circle, a turning one with a dot, then filled circles with !, ✓ and ×, and a square in a circle. The agent’s logo follows at full size.',
      good: 'Known from every checks list, and the clearest shapes.', cost: 'Two marks side by side: 35 px before each title, and a tab loses that much of its name.',
      ui: { subState: stxGlyphMark, subWord: stxWord }, mock: stxSheet },
    { key: 'C', name: 'Today’s dot in color, and a word', from: 'herdr’s states; agentZ’s sidebar',
      desc: 'The dot at the logo’s corner takes its state’s color and breathes while it works. Rows always say the word: Working 8m, Needs you, Done 2m 30s.',
      good: 'Nothing to learn, and the logo stays full size.', cost: 'A tab has no room for the word, so there only the dot’s color tells, and queued and stopped share a hollow one. The words also take width from long titles.',
      ui: { subState: stxDotMark, subWord: stxFullWord }, mock: stxSheet },
    { key: 'D', name: 'A colored edge', from: 'VS Code’s changed lines in the gutter',
      desc: 'A 3 px bar before the logo, running downward while it works. Dashed is queued, grey is stopped.',
      good: 'The quietest: a list reads as one colored line down its side.', cost: 'Color alone tells needs you, done and failed apart.',
      ui: { subState: stxEdgeMark, subWord: stxWord }, mock: stxSheet },
    { key: 'E', name: 'A ring that fills with its plan', from: 'Linear’s progress circles',
      desc: 'The ring fills as the subthread ticks off its plan, and rows say 3 of 5. It stays where it got to, in amber or red, when it needs you or fails. One without a plan turns.',
      good: 'The only one that says how far along it is.', cost: 'Many subthreads make no plan, and a plan that grows moves the ring back. Without a sign, amber and red rest on color, and a stopped one looks queued until you read the word.',
      ui: { subState: stxPlanMark, subWord: stxPlanWord }, mock: stxSheet },
  ],
});

// ---- Subthreads at work, in the parent's conversation.
const stxCounts = '<span class="grow"></span><span class="xs ph"><span class="warnc">1 needs you</span> · 2 working · 1 done</span>';
const stxLiveRow = (ui, item, hover = false) => `<div class="stx-row ${hover ? 'is-hover' : ''}">${ui.subState(item)}<span class="stx-t none">${item.title}</span>${stxTag(item)}${stxSay(item)}${stxState(item) === 'needs' ? stxAnswer : `${stxStat(item)}${hover ? stxStop + stxOpen : ui.subWord(item)}`}</div>`;
const stxLiveCard = (ui, item) => `<div class="stx-tile ${item.state === 'needs' ? 'is-needs' : ''}"><div class="row" style="gap:9px;height:22px;flex:none">${ui.subState(item)}<span class="stx-t">${item.title}</span>${stxTag(item)}<span class="grow"></span>${ui.subWord(item)}</div>${item.state === 'needs' ? `<span class="stx-sub">Wants to run <b class="stx-code">${item.ask}</b></span>${stxAnswer}` : item.state === 'done' ? `<span class="stx-sub" style="white-space:normal;line-height:18px;color:var(--mu)">${item.result} ${stxStat(item)}</span>` : `<span class="stx-sub" style="opacity:.6">${stxStep(item.now[1])}</span>${stxNow(item, true)}`}</div>`;
// Lanes: `spans` are [kind, from, to, words], in percent of the time shown.
const stxTicks = (ticks) => ticks.map(([at]) => `<i class="stx-tick" style="left:${at}%"></i>`).join('');
const stxAxis = (ticks) => ticks.map(([at, label]) => `<span class="stx-lbl" style="position:absolute;left:${at}%;top:50%;transform:translate(${at > 95 ? '-100%' : at < 4 ? '0' : '-50%'},-50%)">${label}</span>`).join('');
const stxSpans = (spans) => spans.map(([kind, from, to, words]) => `<div class="stx-bar is-${kind}" style="left:${from}%;width:${to - from}%">${words || ''}</div>`).join('');
const stxLiveTicks = [[0, '14:20'], [24, '14:22'], [48, '14:24'], [72, '14:26'], [97, 'Now']];
const stxLiveLane = (ui, item, spans, end = '') => `<div class="stx-row" style="height:36px"><div class="row none" style="gap:9px;width:226px">${ui.subState(item)}<span class="stx-t">${item.title}</span></div><div class="stx-lane" style="height:36px">${stxTicks(stxLiveTicks)}${stxSpans(spans)}${end}</div></div>`;

const stxStackCard = (ui, open = false) => `<details class="stx-details stx-card" ${open ? 'open' : ''}><summary class="stx-head" style="height:42px;--stx-bg:var(--panel)">${stxChev}<span class="stx-stack">${stxBatch.map((item) => ui.subState(item)).join('')}</span><span class="stx-t none" style="margin-left:4px">Review the pay route</span><span class="stx-sub grow">wants to run <b class="stx-code">npm audit --omit=dev</b></span>${stxAnswer}</summary>${stxBatch.map((item) => stxLiveRow(ui, item)).join('')}</details>`;

TOPICS.push({
  id: 'sub-live', section: 'Subthreads', title: 'Subthreads at work, in the conversation', size: 'medium', rec: 'A',
  now: 'agentZ’s subthreads share a card with a row each: state, title, model, its latest line, how long, Stop and Open. The agent’s own subagents are cards of their own beside it. A question from any of them is another card, at the end of the conversation.',
  nowImg: '../side-and-full/img/now-parent-1600.png',
  issues: ['Two kinds of card for one batch.', 'The question isn’t where the subthread is.'],
  options: [
    { key: 'A', name: 'One card, a line each', from: 'Zed’s subagent card; GitHub’s checks list',
      desc: 'agentZ’s subthreads and the agent’s own share one card. A line says what each does now, and a question is answered in its line. Rows stay in the order they started.',
      good: 'Four in 180 px, and every line reads the same.', cost: 'Stop and Open show on hover, in the time’s place (first row); the model moves to the row’s tooltip. Once the card scrolls away, the line at the end names who waits, and its question is a click up.',
      mock: (ui) => stxConv(`<div class="stx-card"><div class="stx-head"><span class="b5">4 subthreads</span>${stxCounts}</div>${stxBatch.map((item, i) => stxLiveRow(ui, item, i === 0)).join('')}</div>${stxWaiting('Waiting on 3 subthreads <span class="warnc">· Review the pay route needs you</span>')}`, { h: 330 }) },
    { key: 'B', name: 'Small cards side by side', from: 'Cursor’s agent tiles',
      desc: 'Two across, each with its last two steps moving as it works. One that needs you has an amber edge and its buttons; a done one has its result.',
      good: 'Room to follow the work and to read a result without opening it.', cost: 'Eight take 420 px. In a narrow thread they stack one per row, twice as tall. Stop and Open are on hover.',
      mock: (ui) => stxConv(`<div class="stx-grid">${stxBatch.map((item) => stxLiveCard(ui, item)).join('')}</div>${stxWaiting('Waiting on 3 subthreads <span class="warnc">· Review the pay route needs you</span>')}`, { h: 356 }) },
    { key: 'C', name: 'Lanes on a time line', from: 'GitHub Actions’ run timeline; Chrome’s performance panel',
      desc: 'A lane each, from when it started to now, with its current step on the bar. Waiting for you is amber, so you see how long it has been stuck.',
      good: 'Shows what ran at once, and what held things up.', cost: 'The step has only the bar’s width, so one that has just started can’t say what it does. Lines changed are in the panel only.',
      mock: (ui) => stxConv(`<div class="stx-card"><div class="stx-head"><span class="b5 none" style="width:226px;margin-right:1px">4 subthreads</span><div class="stx-lane">${stxAxis(stxLiveTicks)}</div></div>
        ${stxLiveLane(ui, stxPort, [['live', 1, 97, 'Running npm test -- icons']])}
        ${stxLiveLane(ui, stxTests, [['ok', 3, 33, 'Done in 2m 30s']])}
        ${stxLiveLane(ui, stxReview, [['work', 5, 41, 'Read route.ts'], ['wait', 41, 97, 'npm audit?']], `<span style="position:absolute;right:calc(3% + 6px);top:7px">${stxAnswer}</span>`)}
        ${stxLiveLane(ui, stxPrices, [['live', 61, 97, 'Searching “toFixed(2)”']])}</div>${stxWaiting('Waiting on 3 subthreads')}`, { h: 330 }) },
    { key: 'D', name: 'One line with their marks', from: 'the stacked faces on a Slack thread',
      desc: 'The batch is one line: the marks side by side, then whoever needs you with the buttons, or else the newest step. A click opens the rows under it.',
      good: 'The conversation stays about the work, even with twenty.', cost: 'You see one subthread’s step at a time; what the others do takes a click.',
      mock: (ui) => frame(`<div class="stx-conv" style="height:204px">${stxAsked}${stxStackCard(ui)}${stxWaiting('Waiting on 3 subthreads')}</div><div class="stx-cap"><b style="font-weight:500;color:var(--mu)">Opened</b></div><div class="stx-conv" style="height:auto">${stxStackCard(ui, true)}</div>`, { w: 720, h: 458 }) },
  ],
});

// ---- Results, in the parent's conversation.
const stxFiles = (item) => (item.files || []).map(([path, added]) => `<span class="stx-chip">${pnFileIcon(path)}${path}<span class="okc">+${added}</span></span>`).join('');
const stxButtons = (item) => (item.state === 'done' ? `<span class="btn sm">Changes</span>${stxOpen}` : `<span class="btn sm">${ic('retry', 'xs')} ${item.state === 'failed' ? 'Retry' : 'Continue'}</span>${stxOpen}`);
const stxReply = stxMd('<p>The checkout tests are in. The login test lost its connection, so I’ll run it again; the receipts can wait.</p>');
const stxThree = [stxTests, stxLogin, stxStopped];
const stxResultLine = (ui, item, open) => `<details class="stx-details" ${open ? 'open' : ''}><summary class="row" style="gap:9px;height:32px;padding:0 2px">${ui.subState(item)}<span class="stx-t none">${item.title}</span><span class="stx-sub stx-gist grow" ${item.state === 'failed' ? 'style="color:var(--del)"' : ''}>${item.short}</span>${stxStat(item)}${ui.subWord(item)}${stxChev}</summary><div class="col" style="gap:8px;padding:2px 0 8px 33px">${stxMd(item.state === 'done' ? stxTestsText : `<p>${item.result}</p>`)}<div class="row" style="gap:6px">${stxFiles(item)}<span class="grow"></span>${stxButtons(item)}</div></div></details>`;
const stxResultText = (item) => stxMd(`<p ${item.state === 'failed' ? 'style="color:var(--del)"' : ''}>${item.result}</p>`);
const stxResultQuote = (ui, item) => `<div class="stx-quote"><i style="background:${item.state === 'stopped' ? '#565c69' : stxColor(item)}"></i><div><div class="row" style="gap:9px;height:22px">${ui.subState(item)}<span class="stx-t">${item.title}</span><span class="grow"></span>${ui.subWord(item)}</div>${item.files ? `${stxResultText(item)}<div class="row" style="gap:6px;height:22px">${stxFiles(item)}<span class="grow"></span>${stxButtons(item)}</div>` : `<div class="row" style="gap:8px;height:22px">${stxResultText(item)}<span class="grow"></span>${stxButtons(item)}</div>`}</div></div>`;
const stxBackRow = (ui, item) => `<div class="stx-row" style="min-height:48px"><span class="row none" style="align-self:flex-start;margin-top:12px">${ui.subState(item)}</span><div class="col grow" style="padding:6px 0"><span class="stx-t">${item.title}</span>${item.state === 'working' ? stxNow(item, true) : `<span class="stx-sub" style="color:var(--${item.state === 'failed' ? 'del' : 'mu'})">${item.short}</span>`}</div>${stxStat(item)}${item.state === 'failed' ? `<span class="btn sm">${ic('retry', 'xs')} Retry</span>` : item.state === 'stopped' ? `<span class="btn sm">${ic('retry', 'xs')} Continue</span>` : ''}${ui.subWord(item)}</div>`;
const stxLetter = (ui, item) => `<div class="row" style="align-items:flex-start;gap:12px"><span class="none" style="width:24px;display:grid;place-items:center;height:22px">${ui.subState(item)}</span><div class="col grow" style="gap:5px"><div class="row" style="gap:8px;height:22px"><span class="stx-t">${item.title}</span>${ui.subWord(item)}<span class="grow"></span>${stxButtons(item)}</div>${stxMd(item.state === 'done' ? stxTestsText : `<p ${item.state === 'failed' ? 'style="color:var(--del)"' : ''}>${item.result}</p>`)}${item.files ? `<div class="row" style="gap:6px;margin-top:2px">${stxFiles(item)}</div>` : ''}</div></div>`;

TOPICS.push({
  id: 'sub-result', section: 'Subthreads', title: 'What a subthread brings back', size: 'medium', rec: 'B',
  now: 'A thin grey row, “Subthread finished: Write checkout tests … 2m 30s Open”, then the agent’s own reply. A click opens the result under it. Several that end together are one row, “4 subthreads finished”.',
  nowImg: '../side-and-full/img/now-parent-1600.png',
  issues: ['What it found is behind a click, so the reply after it seems to come from nowhere.', 'The files it changed are only a number.', 'A failed one looks nearly like a finished one, and has no way on.'],
  options: [
    { key: 'A', name: 'A line that opens in place', from: 'agentZ’s tool rows',
      desc: 'One line each, with the start of its result or its error. A click opens the whole result, its files and its buttons (try it full size).',
      good: 'Small, and the answer’s first words are there without a click.', cost: 'Long results are cut on the line. Retry and Continue, both new, show only once it’s open, and never for the agent’s own subagents.',
      mock: (ui) => stxConv(`<div>${stxThree.map((item, i) => stxResultLine(ui, item, i === 0)).join('')}</div>${stxReply}`, { h: 292, user: false }) },
    { key: 'B', name: 'A quoted card', from: 'a quoted message in Slack; GitHub’s linked pull requests',
      desc: 'The result’s first three lines, the files it changed and what you can do next, with the state’s color down the side. Results that come together sit one under another.',
      good: 'You see what came back, what changed and what went wrong before the agent’s reply to it.', cost: '70 to 95 px each, so eight at once fill a screen. Retry and Continue are new, and the agent’s own subagents can’t have them.',
      mock: (ui) => stxConv(`<div class="col" style="gap:8px">${stxThree.map((item) => stxResultQuote(ui, item)).join('')}</div>${stxReply}`, { h: 346, user: false }) },
    { key: 'C', name: 'One card that fills in', from: 'GitHub’s checks on a pull request',
      desc: 'The batch keeps one card where it started. Each row’s result replaces its step as it comes back, and the bar at the top counts them.',
      good: 'The whole batch in one place, from start to end.', cost: 'Results don’t show where they came in: the agent’s reply to one is further down, away from it. Files are a number; their names are in the subthread.',
      mock: (ui) => stxConv(`<div class="stx-card"><div class="stx-head"><span class="b5">4 subthreads</span><span class="grow"></span><span class="xs ph">3 of 4 back</span><span class="stx-segs"><i style="background:var(--ok)"></i><i style="background:var(--del)"></i><i style="background:var(--ph)"></i><i class="is-live"></i></span></div>${[stxTests, stxLogin, stxStopped, stxPort].map((item) => stxBackRow(ui, item)).join('')}</div>${stxReply}`, { h: 300, user: false }) },
    { key: 'D', name: 'A message from the subthread', from: 'Slack’s “also sent to the channel”',
      desc: 'The result is a message in the conversation, signed by its subthread, whole and formatted. Past twelve lines it folds.',
      good: 'Reads like people reporting back; nothing to open.', cost: 'The longest: agents’ reports run to a page, and several in a row push the reply down. It can be mistaken for the agent’s own words.',
      mock: (ui) => stxConv(`<div class="col" style="gap:16px">${stxThree.map((item) => stxLetter(ui, item)).join('')}</div><div style="border-top:1px solid var(--bv);padding-top:12px">${stxReply}</div>`, { h: 392, user: false }) },
  ],
});

// ---- The agent's own subagents beside agentZ's subthreads.
const stxPanelRow = (ui, item, { on = false, kid = item.kid, answers = false } = {}) => `<div class="${kid ? 'stx-kid' : ''}"><div class="stx-p ${on ? 'is-on' : ''}">${ui.subState(item)}<div class="col grow"><div class="row g2"><span class="stx-t">${item.title}</span>${stxTag(item)}<span class="grow"></span>${ui.subWord(item)}</div>${stxState(item) === 'working' ? stxNow(item, true) : `<span class="stx-sub" ${stxState(item) === 'failed' ? 'style="color:var(--del)"' : ''}>${stxState(item) === 'needs' ? `Wants to run <b class="stx-code">${item.ask}</b>` : item.short || 'Starts when another ends'}</span>`}${answers && stxState(item) === 'needs' ? `<div style="padding:5px 0 3px">${stxAnswer}</div>` : ''}</div></div></div>`;
const stxOneRow = (ui, item, { on = false, kid = item.kid, lead = '' } = {}) => `<div class="${kid ? 'stx-kid is-one' : ''}"><div class="stx-p is-one ${on ? 'is-on' : ''}">${lead}${ui.subState(item)}<span class="stx-t" style="font-weight:400;${stxState(item) === 'stopped' ? 'color:var(--mu)' : ''}">${item.title}</span>${stxTag(item)}<span class="grow"></span>${ui.subWord(item)}</div></div>`;
const stxH = (text, end = '') => `<div class="stx-h">${text}<span class="grow"></span>${end}</div>`;
const stxBot = (item) => `<div class="row" style="gap:10px;height:26px;font-size:13px;color:var(--mu);padding:0 3px">${ic('bot', 'sm')}<span class="stx-t" style="font-weight:400">${item.title}</span><span class="grow"></span><span class="stx-word">${item.time}</span>${stxOpen}<span class="okc">${ic('check', 'xs')}</span></div>`;
// Left the conversation and right the panel, while they run, then after they ended; under them
// the foot of one of the agent's own, open.
const stxPair = ({ conv, panel, convAfter, panelAfter, foot, h = 190, after = h }) => frame(`<div class="col" style="height:100%">${[['While they run', conv, panel, h], ['After they ended', convAfter, panelAfter, after]].map(([label, left, right, height], i) => `<div class="stx-cap" ${i ? '' : 'style="border-top:0"'}><b style="font-weight:500;color:var(--mu);width:646px">${label}</b><span>The panel</span></div><div class="row none" style="height:${height}px;align-items:stretch"><div class="grow stx-conv" style="height:auto;padding:14px 20px;gap:10px">${left}</div><div class="stx-panel none" style="width:300px;border-left:1px solid var(--b);padding-top:6px">${right}</div></div>`).join('')}<div class="stx-cap"><b style="font-weight:500;color:var(--mu)">One of the agent’s own, opened: its foot</b></div><div class="row grow" style="padding:0 20px;justify-content:center">${foot}</div></div>`, { w: 960, h: 26 * 3 + h + after + 84 });
const stxReadOnly = (words, end) => `<div class="row" style="width:720px;height:44px;border:1px solid var(--b);border-radius:10px;background:var(--panel);padding:0 8px 0 14px;gap:9px;font-size:13px;--stx-bg:var(--panel)">${words}<span class="grow"></span>${end}</div>`;
const stxFoot = stxReadOnly(`${ic('lock', 'sm mu')}<span class="sm mu">Claude runs this subagent itself, so it takes no messages. Message its parent instead.</span>`, '<span class="btn sm ghost">Open Parent</span>');
const stxGroup = (head, rows) => `<div class="stx-card"><div class="stx-head">${head}</div>${rows}</div>`;
const stxPlainRow = (ui, item) => stxLiveRow(ui, { ...item, own: false });
const stxOwnStep = (ui, item) => `<div class="row" style="gap:9px;height:28px;font-size:13px">${ui.subState(item)}<span style="color:var(--mu)" class="none">${item.title}</span>${stxState(item) === 'working' ? stxNow(item) : `<span class="stx-sub grow">${item.short}</span>`}${ui.subWord(item)}</div>`;
const stxTestsLive = { ...stxTests, state: 'working', time: '1m', now: [['Edited', 'tests/checkout.test.tsx'], ['Read', 'src/app/checkout/page.tsx'], ['Read', 'src/lib/pay.ts']], added: 96 };

TOPICS.push({
  id: 'sub-native', section: 'Subthreads', title: 'The agent’s own subagents', size: 'wide', rec: 'A',
  ask: 'Claude and others also start subagents of their own. Where do those go?',
  now: 'Different things: while one runs it’s a card with its steps; once it ends, a thin row with a robot. The panel lists it only while it runs, marked “Subagent”, then drops it. agentZ’s subthreads keep their row in both places. Opened, one of its own says at its foot that it takes no messages.',
  nowImg: '../side-and-full/img/now-parent-1600.png',
  issues: ['One that ended is gone from the panel, and its work with it unless you scroll back.', 'The agent runs them, so you can’t message or restart one, and only some agents let you stop one. You learn that only by opening it.'],
  options: [
    { key: 'A', name: 'The same rows, kept for good', from: 't3code’s subagents panel',
      desc: 'Same card, same rows, same list, kept after they end. A row says “Subagent”, and has Stop only when its agent allows it. Opened, its foot says why it takes no messages, as today. Its changes count as the parent’s, so its row has no lines changed.',
      good: 'One thing to learn, and you can always go back to what one found.', cost: 'An agent that starts twenty fills the list; the panel shows six ended ones, then “Show 14 more”. Agents that report no steps, like Droid, stay a plain row in the conversation.',
      mock: (ui) => stxPair({ h: 178,
        conv: stxGroup('<span class="b5">3 subthreads</span><span class="grow"></span><span class="xs ph">3 working</span>', [stxPort, stxTestsLive, stxPrices].map((item) => stxLiveRow(ui, item)).join('')),
        panel: `${stxH('<b>Subthreads</b>', '3 working')}${[stxPort, stxTestsLive, stxPrices].map((item) => stxPanelRow(ui, item)).join('')}`,
        convAfter: stxGroup('<span class="b5">3 subthreads</span><span class="grow"></span><span class="xs ph">3 done</span>', [stxPortDone, stxTests, stxPricesDone].map((item) => stxLiveRow(ui, item)).join('')),
        panelAfter: `${stxH('<b>Subthreads</b>', '3 done')}${[stxPortDone, stxTests, stxPricesDone].map((item) => stxPanelRow(ui, item)).join('')}`,
        foot: stxFoot }) },
    { key: 'B', name: 'The same, in a group of their own', from: 'Codex’s subagents list',
      desc: 'agentZ’s subthreads first, then “Claude’s own” under its own heading, in the card and in the panel. Both are kept. The heading says once what holds for all: you can read them, not message them.',
      good: 'The difference is said once, not on each row.', cost: 'Two lists for one batch: one of its own that fails is in the second. The heading takes a line even for one subagent.',
      mock: (ui) => stxPair({ h: 206,
        conv: stxGroup('<span class="b5">2 subthreads</span>', [stxPort, stxTestsLive].map((item) => stxPlainRow(ui, item)).join('') + `<div class="stx-head" style="border-top:1px solid var(--bv);height:28px"><span class="b5">Claude’s own</span><span class="xs ph">read only</span></div>${stxPlainRow(ui, stxPrices)}`),
        panel: `${stxH('<b>Subthreads</b>')}${[stxPort, stxTestsLive].map((item) => stxPanelRow(ui, item)).join('')}${stxH('<b>Claude’s own</b>', 'Read only')}${stxPanelRow(ui, { ...stxPrices, own: false })}`,
        convAfter: stxGroup('<span class="b5">2 subthreads</span>', [stxPortDone, stxTests].map((item) => stxPlainRow(ui, item)).join('') + `<div class="stx-head" style="border-top:1px solid var(--bv);height:28px"><span class="b5">Claude’s own</span><span class="xs ph">read only</span></div>${stxPlainRow(ui, stxPricesDone)}`),
        panelAfter: `${stxH('<b>Subthreads</b>')}${[stxPortDone, stxTests].map((item) => stxPanelRow(ui, item)).join('')}${stxH('<b>Claude’s own</b>', 'Read only')}${stxPanelRow(ui, { ...stxPricesDone, own: false })}`,
        foot: stxFoot }) },
    { key: 'C', name: 'Under the message that started them', from: 'GitHub Actions’ runs; agentZ’s “Worked for 4m”',
      desc: 'In the conversation the agent’s own are steps of its turn and fold away with it. The panel groups everything by your message, the latest open, older ones folded. A message to one goes to the parent’s agent, naming it.',
      good: 'You find a subagent by what you asked, weeks later.', cost: 'What needs you isn’t at the top when it’s from an older message. After the turn, its own take two clicks to reach in the conversation. The parent’s agent may not pass your message on.',
      mock: (ui) => stxPair({ h: 206, after: 176,
        conv: `<div>${stxOwnStep(ui, stxPrices)}</div>${stxGroup('<span class="b5">2 subthreads</span>', [stxPort, stxTestsLive].map((item) => stxPlainRow(ui, item)).join(''))}`,
        panel: `${stxH('<b>“Finish the checkout page”</b>', '14:20')}${[stxPort, stxTestsLive, stxPrices].map((item) => stxPanelRow(ui, { ...item, own: false })).join('')}${stxH(`${ic('chev-right', 'xs')}“Add the cart summary”`, '4 · 13:52')}`,
        convAfter: `<div class="pn-meta">Worked for 4m 10s · 1 subagent ${ic('chev-right', 'xs')}</div>${stxGroup('<span class="b5">2 subthreads</span>', [stxPortDone, stxTests].map((item) => stxPlainRow(ui, item)).join(''))}`,
        panelAfter: `${stxH(`${ic('chev-down', 'xs')}<b>“Finish the checkout page”</b>`, '14:20')}${[stxPortDone, stxTests, stxPricesDone].map((item) => stxOneRow(ui, { ...item, own: false })).join('')}${stxH(`${ic('chev-right', 'xs')}“Add the cart summary”`, '4 · 13:52')}`,
        foot: stxReadOnly('<span class="ph">Ask Claude about “Find every price format”…</span>', `<span class="pn-send">${ic('arrow-up', 'sm')}</span>`) }) },
    { key: 'D', name: 'Only while they run', from: 'agentZ today',
      desc: 'While one runs it’s in the card and the panel with the others. Once it ends it leaves the panel, and the conversation keeps a thin row that opens to its last steps and report.',
      good: 'The panel holds only what you handed out.', cost: 'What a subagent found is only in the conversation, wherever that was.',
      mock: (ui) => stxPair({ h: 178, after: 160,
        conv: stxGroup('<span class="b5">3 subthreads</span><span class="grow"></span><span class="xs ph">3 working</span>', [stxPort, stxTestsLive, stxPrices].map((item) => stxLiveRow(ui, item)).join('')),
        panel: `${stxH('<b>Subthreads</b>', '3 working')}${[stxPort, stxTestsLive, stxPrices].map((item) => stxPanelRow(ui, item)).join('')}`,
        convAfter: `${stxGroup('<span class="b5">2 subthreads</span><span class="grow"></span><span class="xs ph">2 done</span>', [stxPortDone, stxTests].map((item) => stxLiveRow(ui, item)).join(''))}${stxBot(stxPricesDone)}`,
        panelAfter: `${stxH('<b>Subthreads</b>', '2 done')}${[stxPortDone, stxTests].map((item) => stxPanelRow(ui, item)).join('')}`,
        foot: stxFoot }) },
  ],
});

// ---- The list in the panel: eight, one of them started by another, one open.
const stxList = (html, h) => frame(`<div class="stx-panel" style="height:100%;padding:4px 0 8px;overflow:hidden">${html}</div>`, { w: 300, h });
const stxListHead = stxH('<b>8 subthreads</b>', '<span><span class="warnc">1 needs you</span> · 3 working</span>');
const stxTree = [stxPort, stxDraw, stxTests, stxReview, stxLogin, stxPrices, stxMobile, stxI18n];
const stxCardIn = (ui, item, on) => `<div class="stx-card" style="margin:0 8px 6px;padding:7px 10px 8px;background:${on ? 'var(--sel)' : 'var(--ed)'};--stx-bg:var(--${on ? 'sel' : 'ed'});${item.state === 'needs' ? 'border-color:rgba(222,193,132,.55)' : ''}"><div class="row" style="gap:9px;height:22px">${ui.subState(item)}<span class="stx-t">${item.title}</span>${stxTag(item)}<span class="grow"></span>${ui.subWord(item)}</div>${item.state === 'needs' ? `<div class="stx-sub" style="margin:3px 0 6px">Wants to run <b class="stx-code">${item.ask}</b></div>${stxAnswer}` : `<div class="stx-sub" style="opacity:.6;margin-top:3px">${stxStep(item.now[1])}</div>${stxNow(item, true)}`}</div>`;

TOPICS.push({
  id: 'sub-list', section: 'Subthreads', title: 'The list in the panel', size: 'narrow', rec: 'A',
  now: '“Lineage · 2 running”, then Running, Queued, and everything that ended folded under “Previous agents”. Two lines a row: the title, its latest line, how long.',
  nowImg: '../side-and-full/img/now-list.png',
  issues: ['One that waits for you sits in Running like the rest.', 'A failed one is folded away.', 'Nothing marks the one that’s open.'],
  options: [
    { key: 'A', name: 'What needs you first, answered there', from: 'herdr’s order of attention',
      desc: 'Needs you, failed, working, queued, then ended, in one list. The question has its buttons in the row. Inside each state they stay in the order they started, and one started by another stays under it. The open one (Port the icon picker) is highlighted.',
      good: 'What’s stuck is at the top, and you free it without opening it.', cost: 'A row moves when its state changes. Eight take 410 px.',
      mock: (ui) => stxList(`${stxListHead}${stxEight.map((item) => stxPanelRow(ui, item, { on: item === stxPort, answers: true })).join('')}`, 426) },
    { key: 'B', name: 'A tree that never moves', from: 'VS Code’s file tree; t3code’s nesting',
      desc: 'One line each, in the order they started, for good. One that started others folds. The state is only in the mark and the word.',
      good: 'You learn where each one is, and any depth of nesting reads clearly.', cost: 'What needs you can be anywhere, or below the fold in a long list, and you open it to answer. What each does now is in the tooltip.',
      mock: (ui) => stxList(`${stxListHead}${stxTree.map((item) => stxOneRow(ui, item, { on: item === stxPort })).join('')}`, 264) },
    { key: 'C', name: 'Cards for the live, lines for the rest', from: 'Zed’s subagent cards',
      desc: 'Each one that works or needs you is a card with its last two steps, moving. Queued and ended ones are a line.',
      good: 'You can follow the work from the list.', cost: 'Four live ones take 340 px, and nesting isn’t shown for cards, only named in the tooltip.',
      mock: (ui) => stxList(`${stxListHead}${[stxReview, stxPort, stxDraw, stxPrices].map((item) => stxCardIn(ui, item, item === stxPort)).join('')}${[stxLogin, stxI18n, stxTests, stxMobile].map((item) => stxOneRow(ui, item)).join('')}`, 500) },
    { key: 'D', name: 'One line each, under its state', from: 'Linear’s issue list',
      desc: 'Headings with counts, Needs you, Failed, Working, Queued and Ended, each folding, with one-line rows. Empty headings aren’t shown.',
      good: 'Twenty still read at a glance, and Ended folds to one line.', cost: 'Headings take five lines even for five subthreads. To answer one or see what it does, you open it.',
      mock: (ui) => stxList([['Needs you', [stxReview]], ['Failed', [stxLogin]], ['Working', [stxPort, stxDraw, stxPrices]], ['Queued', [stxI18n]], ['Ended', [stxTests, stxMobile]]].map(([name, items]) => `${stxH(`${ic('chev-down', 'xs')}<b>${name}</b> ${items.length}`)}${items.map((item) => stxOneRow(ui, item, { on: item === stxPort })).join('')}`).join(''), 370) },
  ],
});

// ---- An open subthread: its top and its result, at 460 and at 760 px.
const stxCrumb = (ui, item, { word = true } = {}) => `<div class="stx-line"><span class="row g1 mu trunc" style="flex:0 1000 auto;min-width:92px">${ic('chev-left', 'sm')}<span class="trunc">Checkout page with pay button</span></span><span class="ph none">/</span><span class="stx-t" style="flex:0 1 auto;min-width:90px">${item.title}</span><span class="grow"></span>${word ? stxStateLine(item) : ''}${ibtn('more')}</div>`;
const stxStateLine = (item) => `<span class="row none" style="gap:8px"><span class="stx-word"><b style="color:${stxColor(item)}">${STX_WORDS[stxState(item)]}</b> ${item.time}</span>${stxState(item) === 'working' ? `<span class="btn sm">${ic('square', 'xs')} Stop</span>` : ''}</span>`;
const stxTask = 'Write tests for the checkout page: the cart, the pay button and a failed payment. Use the fixtures we have, and don’t change the page.';
const stxTaskLine = (open = false) => `<details class="stx-details none" ${open ? 'open' : ''} style="border-bottom:1px solid var(--b);font-size:13px"><summary class="row" style="height:32px;gap:8px;padding:0 12px 0 14px">${stxChev}<span class="mu none">Task</span><span class="trunc grow">${stxTask}</span></summary><div class="stx-md" style="padding:0 14px 10px 34px">${stxTask}</div></details>`;
const stxFileRows = (item) => `<div class="stx-files">${item.files.map(([path, added]) => `<div>${pnFileIcon(path)}<span class="stx-code trunc">${path}</span><span class="grow"></span><span class="okc">+${added}</span></div>`).join('')}</div>`;
const stxResultHead = (ui, item) => `<div class="row" style="gap:9px;height:34px;padding:0 10px 0 12px;border-bottom:1px solid var(--bv);font-size:13px">${ui.subState(item)}<span class="b5">Result</span><span class="grow"></span>${stxStat(item)}<span class="btn sm">Changes</span></div>`;
const stxSteps = [['file', 'Read', 'src/app/checkout/page.tsx', ''], ['file', 'Read', 'tests/fixtures/cart.ts', ''], ['pencil', 'Edited', 'tests/fixtures/cart.ts', '+18'], ['pencil', 'Edited', 'tests/checkout.test.tsx', '+196'], ['terminal', 'Ran', 'npm test -- checkout', '']];
const stxWork = (from = 0) => `${stxSteps.slice(from).map(([icon, verb, what, added], i) => `${i === 2 - from ? stxMd('<p>The fixtures have no declined card, so I’ll add one.</p>') : ''}<div class="row g2" style="font-size:13px;color:var(--mu);height:20px">${ic(icon, 'sm')}<span>${verb}</span><span class="stx-code trunc" style="color:var(--t)">${what}</span><span class="grow"></span>${added ? `<span class="okc sm">${added}</span>` : ''}</div>`).join('')}`;
const stxComposer = (item) => `<div class="pn-composer small"><div class="pn-comp-text">Message the subthread…</div><div class="pn-comp-row">${ic('paperclip', 'sm mu')}<span class="chip" style="gap:6px">${stxLogo(item, 12)}${item.model} · High ${ic('chev-down', 'xs')}</span><span class="grow"></span><span class="pn-send">${ic('arrow-up', 'sm')}</span></div></div>`;
const stxPaneOf = (ui, item, w, h, inner, composer = true) => `<div class="stx-pane" style="width:${w}px;height:${h}px"><div class="pn-tabbar" style="height:36px;background:var(--panel);border-bottom:1px solid var(--b)">${stxTab(ui, item, true)}</div>${inner}${composer ? stxComposer(item) : ''}</div>`;
// Both widths once it's done, and under them the top while it works.
const stxBoth = (ui, done, live, h = 470) => {
  const now = { ...stxTestsLive };
  return frame(`<div class="col" style="height:100%;background:#1b1e24"><div class="stx-cap" style="border-top:0"><b style="font-weight:500;color:var(--mu);width:462px">Done, at the side (460)</b><b style="font-weight:500;color:var(--mu)">Wide (760)</b></div><div class="row none" style="gap:16px;align-items:stretch">${stxPaneOf(ui, stxTests, 460, h, done(460))}${stxPaneOf(ui, stxTests, 760, h, done(760))}</div><div class="stx-cap" style="border-top:0;margin-top:0"><b style="font-weight:500;color:var(--mu)">While it works</b></div><div class="row none" style="gap:16px;align-items:stretch">${stxPaneOf(ui, now, 460, 202, live(now, 460), false)}${stxPaneOf(ui, now, 760, 202, live(now, 760), false)}</div></div>`, { w: 1236, h: h + 202 + 52 });
};
const stxLiveBody = (item) => `<div class="stx-body"><div class="row g2" style="font-size:13px;height:20px;color:var(--mu)">${ic('pencil', 'sm')}${stxNow(item)}</div><div class="pn-meta">Working for 1m 4s</div></div>`;
const stxSection = (label, html, end = '') => `<div class="col" style="gap:5px"><div class="row stx-lbl">${label}<span class="grow"></span>${end}</div>${html}</div>`;
const stxHowRow = `<details class="stx-details" style="border-top:1px solid var(--b);padding-top:9px"><summary class="row" style="gap:8px;height:24px;font-size:13px;color:var(--mu)">${stxChev}How it got there<span class="ph">5 steps</span></summary><div class="col" style="gap:10px;padding:10px 0">${stxWork()}</div></details>`;
const stxSegs = (on, live = false) => `<div class="stx-line" style="height:38px"><span class="seg">${['Result', 'Work'].map((name, i) => `<span class="${i === on ? 'on' : ''}" ${live && !i ? 'style="opacity:.45"' : ''}>${name}</span>`).join('')}</span><span class="grow"></span>${live ? '' : `<span class="okc sm">+214</span><span class="btn sm">Changes</span>`}</div>`;

TOPICS.push({
  id: 'sub-open', section: 'Subthreads', title: 'An open subthread, and its result', size: 'wide', rec: 'A',
  ask: 'The breadcrumb stays in all of them, as you kept it.',
  now: 'As a tab in the panel it’s only its conversation, opened at the end: no state, no time, and Stop only in the composer. The task is a card at the very top. The result is its last message, and what it changed isn’t shown.',
  nowImg: '../side-and-full/img/now-subthread-1600.png',
  issues: ['You can’t tell if it’s still working.', 'The result looks like any other message.', 'What it was asked is a long scroll up.'],
  options: [
    { key: 'A', name: 'Task on a line, then the result', from: 'new, from t3code’s subagent card',
      desc: 'The breadcrumb’s line also has the state, the time and Stop. Under it the task is one line that opens. Once it’s done, its result comes next with the files it changed, and the work follows below.',
      good: 'What was asked, what came back and what changed, before any scrolling, at both widths.', cost: 'The result is there twice: at the top and as its last message. The card scrolls away with the conversation.',
      mock: (ui) => stxBoth(ui,
        (w) => `${stxCrumb(ui, stxTests)}${stxTaskLine()}<div class="stx-body"><div class="stx-card" style="background:var(--panel);--stx-bg:var(--panel);border-color:rgba(161,193,129,.45)">${stxResultHead(ui, stxTests)}<div style="padding:9px 12px 8px;${w > 600 ? 'display:grid;grid-template-columns:1fr 250px;gap:20px' : ''}">${stxMd(stxTestsText)}<div style="${w > 600 ? 'border-left:1px solid var(--bv);padding-left:16px' : 'margin-top:7px;border-top:1px solid var(--bv);padding-top:5px'}">${stxFileRows(stxTests)}</div></div></div>${stxWork(1)}</div>`,
        (item) => `${stxCrumb(ui, item)}${stxTaskLine()}${stxLiveBody(item)}`) },
    { key: 'B', name: 'The result pinned over the work', from: 'GitHub’s sticky review bar',
      desc: 'The result floats over the conversation and stays while you scroll through how it got there. A click folds it to its first line. The task is the first message, as now.',
      good: 'The answer is always in sight, so you can check the work against it.', cost: 'At 460 px it covers a third of the conversation until you fold it. To see the task you scroll up.',
      mock: (ui) => stxBoth(ui,
        () => `${stxCrumb(ui, stxTests)}<details class="stx-details stx-pin" open><summary class="row" style="gap:9px;height:34px;padding:0 10px 0 12px;font-size:13px">${ui.subState(stxTests)}<span class="stx-t grow">${stxTests.result}</span>${stxChev}</summary><div style="padding:0 12px 10px 43px">${stxMd(stxTestsText.replace(/^<p>.*?<\/p>/, ''))}<div class="row" style="margin-top:8px;gap:8px;font-size:12px;color:var(--mu)">2 files ${stxStat(stxTests)}<span class="grow"></span><span class="btn sm">Changes</span></div></div></details><div class="stx-body" style="margin-top:-8px;padding-top:18px">${stxWork()}</div>`,
        (item) => `${stxCrumb(ui, item)}${stxLiveBody(item)}`) },
    { key: 'C', name: 'A brief, then the conversation', from: 'Linear’s issue page; Devin’s session summary',
      desc: 'It reads as a page: title, state, the task, the result and its files. How it got there is folded under them. While it works, the work is open and the result isn’t there yet.',
      good: 'The best to come back to a day later.', cost: 'The conversation is a click away, so checking the work or writing on takes longer. It uses the most height.',
      mock: (ui) => stxBoth(ui,
        (w) => `${stxCrumb(ui, stxTests, { word: false })}<div class="stx-body" style="gap:14px;padding:16px ${w > 600 ? 28 : 18}px 0"><div class="row" style="gap:10px">${ui.subState(stxTests)}<span style="font-size:17px;font-weight:600">${stxTests.title}</span><span class="grow"></span>${stxStateLine(stxTests)}</div>${w > 600 ? `<div style="display:grid;grid-template-columns:1fr 250px;gap:28px"><div class="col" style="gap:14px">${stxSection('Task', stxMd(`<p>${stxTask}</p>`))}${stxSection('Result', stxMd(stxTestsText))}</div>${stxSection('2 files changed', stxFileRows(stxTests), '<span class="stx-link">Changes</span>')}</div>` : `${stxSection('Task', stxMd(`<p>${stxTask}</p>`))}${stxSection('Result', stxMd(stxTestsText))}${stxSection('2 files changed', stxFileRows(stxTests), '<span class="stx-link">Changes</span>')}`}${stxHowRow}</div>`,
        (item) => `${stxCrumb(ui, item, { word: false })}<div class="stx-body" style="padding-top:14px"><div class="row" style="gap:10px">${ui.subState(item)}<span style="font-size:17px;font-weight:600">${item.title}</span><span class="grow"></span>${stxStateLine(item)}</div>${stxSection('Task', `<div class="stx-md trunc">${stxTask}</div>`)}<div class="row g2" style="font-size:13px;height:20px;color:var(--mu)">${ic('pencil', 'sm')}${stxNow(item)}</div></div>`, 566) },
    { key: 'D', name: 'Result and Work, one at a time', from: 'the tabs of a GitHub pull request',
      desc: 'A switch under the breadcrumb. Work is the conversation. Result has the answer, its files and the task, and is what opens once it’s done.',
      good: 'Each gets the whole height, and neither pushes the other away.', cost: 'You can’t see the result beside the work, and a switch joins the panel’s own tabs above it.',
      mock: (ui) => stxBoth(ui,
        (w) => `${stxCrumb(ui, stxTests)}${stxSegs(0)}<div class="stx-body" style="gap:14px;padding:14px ${w > 600 ? 28 : 18}px 0">${stxMd(stxTestsText)}${stxSection('2 files changed', stxFileRows(stxTests))}${stxSection('Task', stxMd(`<p class="mu">${stxTask}</p>`))}</div>`,
        (item) => `${stxCrumb(ui, item)}${stxSegs(1, true)}${stxLiveBody(item)}`, 500) },
    { key: 'E', name: 'Only the state in the breadcrumb', from: 'agentZ today, with t3code’s pane header',
      desc: 'The conversation stays as it is, opened at its end. The breadcrumb’s line gains the state, the time and Stop.',
      good: 'The smallest change, and nothing is shown twice.', cost: 'The result is still just the last message, the files are only in its steps, and the task is a scroll up.',
      mock: (ui) => stxBoth(ui, () => `${stxCrumb(ui, stxTests)}<div class="stx-body" style="justify-content:flex-end;padding-bottom:8px;-webkit-mask-image:linear-gradient(transparent,#000 30px)">${stxWork()}${stxMd(stxTestsText)}</div>`, (item) => `${stxCrumb(ui, item)}${stxLiveBody(item)}`, 416) },
  ],
});

// ---- Many at once.
const stxMapTicks = [[0, '14:20'], [12.5, '14:21'], [25, '14:22'], [37.5, '14:23'], [50, '14:24'], [62.5, '14:25'], [75, '14:26'], [87.5, '14:27'], [100, 'Now']];
const stxSpanOf = new Map([
  [stxReview, [['work', 1, 48, 'Read 6 files'], ['wait', 48, 100, 'Needs you · npm audit --omit=dev']]],
  [stxLogin, [['work', 2, 20, 'Read login.test.ts'], ['bad', 20, 22, '']]],
  [stxPort, [['work', 3, 38, 'Read 4 files'], ['live', 38, 100, 'Edited IconPicker.tsx, running npm test -- icons']]],
  [stxDraw, [['live', 74, 100, 'Edited refund.svg']]],
  [stxPrices, [['live', 62, 100, 'Searching “toFixed(2)” in src']]],
  [stxI18n, [['next', 100, 100, '']]],
  [stxTests, [['work', 4, 24, 'Read 3 files'], ['ok', 24, 35, 'Tests pass']]],
  [stxMobile, [['work', 8, 28, 'Opened /checkout'], ['off', 28, 31, '']]],
]);
const stxMapEnd = new Map([[stxLogin, '<span class="delc">API Error: Connection error.</span>'], [stxTests, 'Added nine tests; all pass <span class="okc">+214</span>'], [stxMobile, 'Stopped with the turn'], [stxI18n, '']]);
const stxMapLane = (ui, item) => {
  const spans = stxSpanOf.get(item);
  const end = stxMapEnd.get(item);
  const after = end ? `<span class="stx-sub" style="position:absolute;left:calc(${spans.at(-1)[2]}% + 9px);top:50%;transform:translateY(-50%)">${end}</span>` : item === stxI18n ? '<span class="stx-sub" style="position:absolute;right:10px;top:50%;transform:translateY(-50%)">Starts when another ends</span>' : '';
  return `<div class="row" style="height:36px;border-top:1px solid rgba(70,75,87,.45);${item === stxPort ? 'background:rgba(69,74,86,.45)' : ''}"><div class="row none" style="gap:9px;width:270px;padding:0 12px;${item.kid ? 'padding-left:34px' : ''}">${ui.subState(item)}<span class="stx-t" style="font-weight:400">${item.title}</span><span class="grow"></span>${ui.subWord(item)}</div><div class="stx-lane" style="margin-right:14px">${stxTicks(stxMapTicks)}${item === stxI18n ? '' : stxSpans(spans)}${after}${item === stxReview ? `<span style="position:absolute;right:10px;top:7px">${stxAnswer}</span>` : ''}</div></div>`;
};
const stxMapHead = (end = '') => `<div class="stx-head" style="height:36px;border-bottom:1px solid var(--b)"><span class="row g1 mu">${ic('chev-left', 'sm')}Checkout page with pay button</span><span class="ph">/</span><span class="b5">8 subthreads</span><span class="grow"></span><span class="xs ph"><span class="warnc">1 needs you</span> · 3 working · 1 queued · 3 ended</span>${end}</div>`;
const stxTileLines = (item) => (stxState(item) === 'queued' ? '<div class="ph">Starts when another ends</div>' : stxState(item) === 'failed' ? `<div class="stx-sub">Read <b class="stx-code">tests/login.test.ts</b></div><div style="color:var(--del)">${item.result}</div>` : stxState(item) === 'done' ? `<div class="stx-sub">Ran <b class="stx-code">npm test -- checkout</b></div><div style="white-space:normal;color:var(--mu)">${item.result} ${stxStat(item)}</div>` : stxState(item) === 'stopped' ? '<div class="stx-sub">Opened <b class="stx-code">localhost:3000/checkout</b></div><div class="ph">Stopped with the turn</div>' : `${[...item.now].reverse().map((step) => `<div class="stx-sub">${stxStep(step)}</div>`).join('')}${stxState(item) === 'needs' ? `<div style="padding-top:3px">${stxAnswer}</div>` : ''}`);
const stxLiveTile = (ui, item) => `<div class="stx-live-tile" style="${item.state === 'needs' ? 'border-color:rgba(222,193,132,.6)' : ''}"><div class="row none" style="gap:9px;height:34px;padding:0 10px;background:var(--panel);border-bottom:1px solid var(--bv)">${ui.subState(item)}<span class="stx-t grow">${item.title}</span>${ui.subWord(item)}</div><div class="stx-term">${stxTileLines(item)}</div></div>`;
const stxBoardCard = (ui, item) => `<div class="stx-kcard"><div class="row" style="gap:9px;height:22px">${ui.subState(item)}<span class="stx-t grow">${item.title}</span>${stxState(item) === 'needs' || stxState(item) === 'queued' ? '' : ui.subWord(item)}</div>${stxState(item) === 'working' ? stxNow(item, true) : `<div class="stx-sub" ${stxState(item) === 'failed' ? 'style="color:var(--del)"' : ''}>${stxState(item) === 'needs' ? `Wants to run <b class="stx-code">${item.ask}</b>` : item.short || 'Starts when another ends'}</div>`}${stxState(item) === 'needs' ? `<div style="padding-top:3px">${stxAnswer}</div>` : ''}</div>`;

TOPICS.push({
  id: 'sub-map', section: 'Subthreads', title: 'Many at once', size: 'wide', rec: 'A',
  ask: 'Only if you want it: for a thread that runs eight. The first, second and fourth open from the list’s heading, in the panel’s wide size.',
  now: 'Nothing. The list in the panel is the only place that has them all.',
  options: [
    { key: 'A', name: 'Lanes over time', from: 'new, from Chrome’s performance panel and GitHub Actions',
      desc: 'A lane each, one started by another indented under it. Blue is work, amber is waiting for you, red and green are how it ended. You answer on the lane, and a click opens that subthread.',
      good: 'The only view that shows what waited, for how long, and what really ran at once.', cost: 'What each did in an hour becomes a few pixels, so long runs need zooming. It shows little of the work itself.',
      mock: (ui) => frame(`${stxMapHead()}<div class="row" style="height:28px"><span class="none" style="width:270px"></span><div class="stx-lane" style="margin-right:14px">${stxAxis(stxMapTicks)}</div></div>${stxEight.map((item) => stxMapLane(ui, item)).join('')}`, { w: 1100, h: 353 }) },
    { key: 'B', name: 'A wall of live tiles', from: 'herdr’s panes; Cursor’s tiled agents',
      desc: 'Every subthread in a tile with its last steps moving, four across. One that needs you has an amber edge and its buttons. A click opens it.',
      good: 'You see the work itself, all of it.', cost: 'The most movement on screen, and the most to draw. Past twelve the tiles scroll. Nesting isn’t shown.',
      mock: (ui) => frame(`<div class="col" style="height:100%">${stxMapHead()}<div style="flex:1;min-height:0;display:grid;grid-template-columns:repeat(4,1fr);grid-template-rows:1fr 1fr;gap:10px;padding:10px">${stxEight.map((item) => stxLiveTile(ui, item)).join('')}</div></div>`, { w: 1100, h: 366 }) },
    { key: 'C', name: 'A strip of marks over the composer', from: 'new, from the row of people in a call',
      desc: 'The marks of all eight sit on the composer’s top edge, in the order they started. One that needs you opens out with its name and buttons. A click opens one; the pointer over it names it and its step.',
      good: 'Always in sight while you write, whatever the panel shows, in 36 px.', cost: 'You took the list off this place before; this is one line of marks, but it’s there again. Marks have no names until you point at them.',
      mock: (ui) => frame(`<div class="stx-conv" style="justify-content:flex-end;gap:0;padding-bottom:16px">${stxReply}<div style="height:18px"></div><div class="row" style="align-self:center;height:36px;width:calc(100% - 28px);border:1px solid var(--b);border-bottom:0;border-radius:10px 10px 0 0;background:var(--panel);--stx-bg:var(--panel);padding:0 12px;gap:11px">${stxTree.map((item) => (item === stxReview ? `<span class="row" style="gap:9px;height:28px;padding:0 4px 0 6px;margin:0 -4px;border-radius:7px;background:rgba(222,193,132,.12);--stx-bg:#3e3f42">${ui.subState(item)}<span class="stx-t none">${item.title}</span><span class="stx-code none" style="color:var(--mu)">npm audit</span>${stxAnswer}</span>` : ui.subState(item))).join('')}</div><div class="pn-composer" style="margin:0;border-radius:14px">${'<div class="pn-comp-text">Message the agent…</div>'}<div class="pn-comp-row">${ic('paperclip', 'sm mu')}<span class="chip" style="gap:6px">${stxLogo({}, 12)}Opus 5.5 · High ${ic('chev-down', 'xs')}</span><span class="grow"></span><span class="pn-send">${ic('arrow-up', 'sm')}</span></div></div></div>`, { w: 760, h: 212 }) },
    { key: 'D', name: 'A board by state', from: 'Linear’s board; Conductor’s workspaces by status',
      desc: 'Four columns, Queued, Working, Needs you and Ended. A card moves across as its state changes, with its step or its result on it. Nothing is dragged: the state is the subthread’s own.',
      good: 'You see at once how far the batch has come.', cost: 'Wide, mostly empty columns for a small batch, and nesting isn’t shown. The order they started in is lost.',
      mock: (ui) => frame(`<div class="col" style="height:100%">${stxMapHead()}<div class="grow" style="min-height:0;display:grid;grid-template-columns:repeat(4,1fr);gap:10px;padding:10px">${[['Queued', [stxI18n]], ['Working', [stxPort, stxDraw, stxPrices]], ['Needs you', [stxReview]], ['Ended', [stxLogin, stxTests, stxMobile]]].map(([name, items]) => `<div class="col" style="gap:8px;background:var(--panel);border-radius:8px;padding:2px 8px 8px;min-width:0"><div class="stx-h" style="padding:0 4px;margin-bottom:-4px"><b>${name}</b>${items.length}</div>${items.map((item) => stxBoardCard(ui, item)).join('')}</div>`).join('')}</div></div>`, { w: 1100, h: 306 }) },
  ],
});
