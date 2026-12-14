// The thread on a phone: the conversation, tool calls and diffs, the composer, its pickers,
// approvals and questions.

const mvToolRows = () => mvTool('file', 'Read', 'crates/app/src/shell.rs') + mvTool('search', 'Search', '"sidebar_width" in crates/app') + mvTool('file', 'Read', 'crates/gpui_web/src/window.rs');
const mvEditOpen = (opts = {}) => mvTool('pencil', 'Edit', 'crates/app/src/shell.rs', { open: true, extra: '<span class="xs"><span class="okc">+4</span> <span class="delc">−1</span></span>', body: mvDiff(MV_DIFF, opts) });

TOPICS.push({
  id: 'conversation', section: 'Thread', title: 'The conversation at 390px',
  size: 'wide', rec: 'A',
  ask: 'How do messages and the agent’s work fit a phone’s width?',
  now: 'The desktop thread: centred column up to 850px with 40px side padding, 14px text, every tool call on its own line.',
  options: [
    { key: 'A', name: 'Full-width text, folded work', from: 'Zed + t3code mobile',
      desc: 'The agent’s text spans the width with 14px margins; your messages are bubbles at the right; a turn’s tool calls fold into one “Read 3 files, searched 2 times” line.',
      good: 'Most of the screen is the answer; work is one tap from detail.',
      cost: 'Seeing what it’s doing right now takes a tap while it works.',
      mock: () => mvOne(mvThreadScreen()) },
    { key: 'B', name: 'Every tool call shown', from: 'Zed',
      desc: 'Today’s thread at phone sizes: each tool call a 42px row, edits with their counts, nothing folded.',
      good: 'Nothing hidden; the same as the desktop.',
      cost: 'A busy turn is screens of rows before its answer.',
      mock: () => mvOne(mvThreadScreen({ talk: mvUser('On a phone the sidebar eats the screen. Make the thread usable at 390px wide.') + mvAgentText('First I’ll read how the shell lays out the sidebar.') + mvToolRows() + mvTool('search', 'Search', '"viewport_size" in crates/gpui') + mvTool('pencil', 'Edit', 'crates/app/src/shell.rs', { extra: '<span class="xs"><span class="okc">+4</span> <span class="delc">−1</span></span>' }) + mvTool('terminal', 'Run', 'cargo check -p app', { status: 'run' }) })) },
    { key: 'C', name: 'Chat bubbles both sides', from: 'iMessage / ChatGPT app',
      desc: 'The agent’s replies in left bubbles, yours on the right, and work as a small “3 steps” chip inside the bubble.',
      good: 'Instantly reads as a chat.',
      cost: 'Bubbles lose ~40px of width for code and markdown tables.',
      mock: () => mvOne(mvThreadScreen({ talk: mvUser('On a phone the sidebar eats the screen. Make the thread usable at 390px wide.') + `<div class="row" style="padding:6px 0"><div style="max-width:86%;background:var(--panel);border:1px solid var(--bv);border-radius:16px 16px 16px 4px;padding:10px 13px;font-size:15px;line-height:22px">I’ll switch the shell to one pane below 640px.<div class="row g15" style="margin:8px 0 2px;font-size:13px;color:var(--mu)"><span class="row g1" style="padding:3px 9px;border-radius:12px;background:var(--hov)">${ic('layers', 'xs')}5 steps · 1 edit</span></div>The shell now drops the sidebar below 640px.</div></div>` })) },
    { key: 'D', name: 'Latest step pinned', from: 'new',
      desc: 'As A, plus a one-line live strip above the composer showing the current step (“Running cargo check…”) while the turn works.',
      good: 'You see progress without opening the folded work.',
      cost: 'One more line above the composer while a turn runs.',
      mock: () => mvOne(mvThreadScreen({ composer: `<div class="row" style="height:36px;flex:none;padding:0 16px;gap:8px;font-size:13px;color:var(--mu);background:var(--ed);border-top:1px solid var(--bv)"><span class="spin"></span><span class="trunc grow">Running ${mvCode('cargo check -p app')}</span><span class="xs ph">1m 12s</span></div>` + mvComposer({ stop: true }) })) },
  ],
});

TOPICS.push({
  id: 'diffs', section: 'Thread', title: 'Tool calls and diffs on a phone',
  size: 'wide', rec: 'B',
  ask: 'An edit’s diff is wider than the phone: scroll it, wrap it, or open it on its own screen?',
  now: 'A tool call opens in place; its diff is a desktop-width block with long lines cut off at the edge.',
  options: [
    { key: 'A', name: 'Inline, scrolls sideways', from: 'Zed',
      desc: 'The diff opens inside the card at 12px mono; long lines scroll horizontally within it.',
      good: 'Code keeps its shape; nothing leaves the thread.',
      cost: 'Sideways scrolling inside a vertical scroll is fiddly on a phone.',
      mock: () => mvOne(mvThreadScreen({ talk: mvUser('Make the thread usable at 390px wide.') + mvWorkGroup('Read 3 files, searched 2 times') + mvEditOpen() + mvAgentText('The shell drops the sidebar below 640px.') })) },
    { key: 'B', name: 'Summary inline, diff on its own screen', from: 't3code mobile',
      desc: 'Edits show as a file row with +/− counts; tapping one pushes a full-screen diff viewer with the file’s hunks and next/previous file.',
      good: 'The thread stays readable; the diff gets the whole screen and can wrap or zoom.',
      cost: 'One push to see the change.',
      mock: () => mvTwo([mvThreadScreen({ talk: mvUser('Make the thread usable at 390px wide.') + mvWorkGroup('Read 3 files, searched 2 times') + `<div class="col" style="border:1px solid var(--bv);border-radius:12px;background:var(--panel);margin:4px 0">${['crates/app/src/shell.rs|+4|−1', 'crates/app/src/sidebar.rs|+18|−6', 'site/web/index.html|+2|−1'].map((r) => { const [f, a, d] = r.split('|'); return `<div class="row" style="height:46px;padding:0 12px;gap:10px;border-bottom:1px solid var(--bv)">${ic('file', 'sm mu')}<span class="trunc grow mono-font" style="font-size:13px">${f}</span><span class="xs okc">${a}</span><span class="xs delc">${d}</span>${ic('chev-right', 'xs ph')}</div>`; }).join('')}<div class="row" style="height:42px;padding:0 12px;gap:8px;font-size:14px;color:var(--ac)">${ic('diff', 'sm')}Review 3 files</div></div>` + mvAgentText('The shell drops the sidebar below 640px.') }), 'Edits as file rows'], [mvPhone(`${mvHeader({ left: mvBack(), title: 'shell.rs', sub: '1 of 3 · +4 −1', right: mvIbtn('chev-up', { size: 36 }) + mvIbtn('chev-down', { size: 36 }) })}<div class="col grow" style="min-height:0;background:var(--ed)">${mvDiff(MV_DIFF, { size: 13, wrap: true })}${mvDiff([['@@', '@@ -240,4 +244,6 @@'], [' ', '    fn sidebar(&self) -> AnyElement {'], ['+', '        if self.narrow { return'], ['+', '            div().into_any(); }'], [' ', '        self.sidebar.render()']], { size: 13, wrap: true })}</div>`), 'Full-screen diff, lines wrap'], { arrows: 'tap' }) },
    { key: 'C', name: 'Diff in a bottom sheet', from: 'iOS sheets',
      desc: 'Tapping an edit raises a tall sheet over the thread with its diff; swipe down to return to where you were.',
      good: 'Context stays visible behind it; quick to dismiss.',
      cost: 'A sheet is a bit shorter than a screen; long diffs scroll inside it.',
      mock: () => mvOne(mvThreadScreen({ overlay: mvSheet(mvDiff(MV_DIFF, { size: 13, wrap: true }) + mvDiff([['@@', '@@ -240,4 +244,6 @@'], ['+', '        if self.narrow { return div() }']], { size: 13, wrap: true }), { top: 220, title: `<span class="row g2">${ic('file', 'sm mu')}shell.rs <span class="xs"><span class="okc">+4</span> <span class="delc">−1</span></span></span>`, right: mvIbtn('x', { size: 36 }) }) })) },
    { key: 'D', name: 'Inline, lines wrap', from: 'GitHub mobile',
      desc: 'The diff opens in place with lines wrapped to the phone’s width and a smaller gutter.',
      good: 'No sideways scroll and no extra screen.',
      cost: 'Wrapped code is harder to read; long diffs push the conversation away.',
      mock: () => mvOne(mvThreadScreen({ talk: mvUser('Make the thread usable at 390px wide.') + mvWorkGroup('Read 3 files, searched 2 times') + mvEditOpen({ wrap: true, size: 12 }) + mvAgentText('The shell drops the sidebar below 640px.') })) },
  ],
});

const mvCompRow = (extra = '') => `${mvIbtn('plus', { size: 36, color: 'var(--mu)' })}${extra}<span class="grow"></span>${mvIbtn('mic', { size: 36, color: 'var(--mu)' })}`;

TOPICS.push({
  id: 'composer', section: 'Composer', title: 'The composer and the keyboard',
  size: 'wide', rec: 'A',
  ask: 'How does the composer sit at the bottom, and what happens when the keyboard opens?',
  now: 'The desktop composer bar: a text area over a row of chips (+, agent, account, usage, context ring, mode, model, effort, Send). On a phone the chips overflow.',
  options: [
    { key: 'A', name: 'One line until focused', from: 't3code web',
      desc: 'At rest a single pill (+, “Message…”, mic, send); focused, it grows to the full composer with its controls, docked on the keyboard.',
      good: 'The most reading room while you read, as t3code collapses its composer on phones.',
      cost: 'Controls are a tap away when not typing.',
      mock: () => mvTwo([mvThreadScreen({ composer: `<div class="row" style="padding:8px 10px;gap:6px;background:var(--ed);border-top:1px solid var(--b);flex:none">${mvIbtn('plus', { size: 40, color: 'var(--mu)', style: 'background:var(--panel);border:1px solid var(--b)' })}<span class="row grow" style="height:40px;border-radius:20px;border:1px solid var(--b);background:var(--panel);padding:0 6px 0 14px;font-size:16px;color:var(--ph)">Message Claude Agent…<span class="grow"></span>${mvIbtn('mic', { size: 32, color: 'var(--mu)' })}</span></div>` }), 'Reading: one line'], [mvThreadScreen({ composer: mvComposer({ text: 'Also hide the traffic lights on the web' }), kb: true }), 'Typing: full composer on the keyboard']) },
    { key: 'B', name: 'Always full, chips scroll', from: 'Zed',
      desc: 'Today’s composer kept whole; the chip row scrolls sideways under the text when it doesn’t fit.',
      good: 'Every control always visible and in its usual order.',
      cost: '~110px of the screen at all times; hidden chips off the edge.',
      mock: () => mvOne(mvThreadScreen({ composer: mvComposer({ controls: `${mvIbtn('plus', { size: 36, color: 'var(--mu)' })}<span class="row" style="gap:6px;overflow:hidden;flex:1;mask-image:linear-gradient(90deg,#000 80%,transparent)">${mvPill(mvGlyph('claude', 16), 'Claude Agent')}${mvPill(mvAvatar(16), 'Personal')}${mvPill('', 'Opus 5.5')}${mvPill('', 'High')}</span>${mvSend({ ready: false })}` }) }), 'Chips scroll under the text') },
    { key: 'C', name: 'Text only, settings in a sheet', from: 'ChatGPT app',
      desc: 'The composer is the field plus +, mic and send; agent, model, effort and mode move into one “Opus 5.5 · High” button that opens a sheet.',
      good: 'Simplest bar; the field gets the width.',
      cost: 'You don’t see the mode or account without opening the sheet.',
      mock: () => mvOne(mvThreadScreen({ composer: `<div class="col" style="padding:6px 10px 8px;background:var(--ed);border-top:1px solid var(--b);flex:none;gap:6px"><span class="row" style="gap:6px;font-size:13px;color:var(--mu);padding:0 4px">${mvGlyph('claude', 16)}Opus 5.5 · High · Default${ic('chev-down', 'xs')}</span><div class="row" style="gap:6px">${mvIbtn('plus', { size: 40, color: 'var(--mu)', style: 'background:var(--panel);border:1px solid var(--b)' })}<span class="row grow" style="min-height:40px;border-radius:20px;border:1px solid var(--b);background:var(--panel);padding:0 4px 0 14px;font-size:16px">Also hide the traffic lights<span class="grow"></span>${mvSend({ size: 32 })}</span></div></div>` })) },
    { key: 'D', name: 'Floating card', from: 't3code mobile',
      desc: 'The composer floats as a rounded card over the bottom of the conversation, with the thread scrolling behind it.',
      good: 'Feels light; the conversation uses the full height.',
      cost: 'The last message hides behind it unless padded; harder to see on bright themes.',
      mock: () => mvOne(mvThreadScreen({ composer: '<div style="height:92px;flex:none"></div>', overlay: `<div style="position:absolute;left:10px;right:10px;bottom:44px;z-index:5;box-shadow:0 10px 30px rgba(0,0,0,.55);border-radius:22px">${mvComposer({ pad: '0' }).replace('border-top:1px solid var(--b);', '').replace('background:var(--ed);', '')}</div>` })) },
  ],
});

const mvPickSheet = () => mvSheet(`${mvSection('Agent', 'padding-top:4px')}${mvSheetRow(mvGlyph('claude', 24), 'Claude Agent', { sub: 'Personal · 69% left', on: true })}${mvSheetRow(mvGlyph('devin', 24), 'Devin', { sub: 'Work · 88% left' })}
  ${mvSection('Model')}${mvSheetRow('', 'Opus 5.5', { on: true, h: 46 })}${mvSheetRow('', 'Sonnet 5.5', { h: 46 })}
  ${mvSection('Thinking')}<div class="row" style="gap:8px;padding:4px 16px">${['Low', 'Medium', 'High', 'Max'].map((v) => `<span class="row grow" style="height:40px;justify-content:center;border-radius:10px;font-size:14px;${v === 'High' ? 'background:var(--sel);color:var(--t);border:1px solid var(--bf)' : 'background:var(--hov);color:var(--mu);border:1px solid var(--bv)'}">${v}</span>`).join('')}</div>`, { top: 270, title: 'Thread settings', right: `<span style="color:var(--ac);font-size:16px">Done</span>` });

TOPICS.push({
  id: 'pickers', section: 'Composer', title: 'Agent, model and effort pickers; attachments and voice',
  size: 'wide', rec: 'A',
  ask: 'How do you pick the agent, model and effort, attach a file and dictate on a phone?',
  now: 'Each chip opens a desktop popover menu above it (agent and account, model, effort, mode); + opens Add Context; dictation is the system’s, if any.',
  options: [
    { key: 'A', name: 'One chip, one settings sheet', from: 't3code mobile',
      desc: 'A single “Opus 5.5 · High” chip opens a sheet with Agent, Model and Thinking together; + opens a sheet of Photo, File, Camera; the mic uses the keyboard’s dictation.',
      good: 'One place for every setting, thumb-sized rows.',
      cost: 'Changing only effort still opens the whole sheet.',
      mock: () => mvTwo([mvThreadScreen({ composer: mvComposer({ text: 'Make the drawer swipeable' }), overlay: mvPickSheet() }), 'Opus 5.5 ▾ opens one sheet'], [mvThreadScreen({ composer: mvComposer({ text: 'Why does this crash?' }), overlay: mvSheet(`<div class="row" style="gap:10px;padding:8px 16px">${[['image', 'Photos'], ['clip', 'Files'], ['monitor', 'Camera']].map(([i, l]) => `<span class="col grow" style="height:84px;border-radius:14px;background:var(--hov);border:1px solid var(--bv);align-items:center;justify-content:center;gap:8px;font-size:14px">${ic(i, 'lg')}${l}</span>`).join('')}</div>${mvSection('Context')}${mvSheetRow(ic('file', 'mu'), 'File in agentZ…', { h: 48 })}${mvSheetRow(ic('chat', 'mu'), 'Another thread…', { h: 48 })}`, { top: 470, title: 'Add' }) }), '+ opens attachments']) },
    { key: 'B', name: 'A sheet per chip', from: 'Material bottom sheets',
      desc: 'Keep separate chips (agent, model, effort) in a scrolling row; each opens its own short bottom sheet.',
      good: 'Each setting is one tap from the composer.',
      cost: 'The chip row overflows on 375px phones.',
      mock: () => mvOne(mvThreadScreen({ composer: mvComposer({ text: 'Make the drawer swipeable', controls: `${mvIbtn('plus', { size: 36, color: 'var(--mu)' })}<span class="row" style="gap:6px;overflow:hidden;flex:1">${mvPill(mvGlyph('claude', 16), '')}${mvPill('', 'Opus 5.5')}${mvPill('', 'High')}</span>${mvSend()}` }), overlay: mvSheet(`${['Low', 'Medium', 'High', 'Max'].map((v) => mvSheetRow('', v, { on: v === 'High', sub: v === 'Max' ? 'Slowest, most thorough' : '' })).join('')}`, { top: 520, title: 'Thinking' }) })) },
    { key: 'C', name: 'Desktop popovers, bigger', from: 'Zed',
      desc: 'The same popover menus as the desktop, anchored to each chip, at touch row heights.',
      good: 'One component for every size.',
      cost: 'Popovers near the keyboard get squeezed; hard to dismiss with a thumb.',
      mock: () => mvOne(mvThreadScreen({ composer: mvComposer({ text: 'Make the drawer swipeable' }), overlay: `<div class="menu" style="left:58px;bottom:150px;width:250px;font-size:15px">${['Opus 5.5', 'Sonnet 5.5', 'Haiku 5.5'].map((m, i) => `<div class="it ${i === 0 ? 'hl' : ''}" style="height:44px">${m}${i === 0 ? `<span class="kb">${ic('check', 'sm')}</span>` : ''}</div>`).join('')}</div>` })) },
    { key: 'D', name: 'Hold the mic to dictate', from: 'WhatsApp / Telegram',
      desc: 'As A, plus agentZ’s own voice button: hold to record, release to transcribe into the field (the dictation app’s model on the server).',
      good: 'Fast voice prompts without the keyboard opening.',
      cost: 'A recorder and transcription to build; the keyboard’s own mic already does most of it.',
      mock: () => mvOne(mvThreadScreen({ composer: `<div class="row" style="padding:8px 10px;gap:8px;background:var(--ed);border-top:1px solid var(--b);flex:none;height:60px"><span class="row grow" style="height:44px;border-radius:22px;background:rgba(208,114,119,.14);border:1px solid rgba(208,114,119,.4);padding:0 14px;gap:10px;color:var(--del);font-size:15px"><span class="dot" style="background:var(--del);width:9px;height:9px"></span>0:07<span class="row" style="gap:2px;flex:1;align-items:center">${Array.from({ length: 26 }, (_, i) => `<i style="width:3px;border-radius:2px;background:var(--del);height:${6 + ((i * 7) % 18)}px;display:block;opacity:.8"></i>`).join('')}</span><span class="xs mu">‹ slide to cancel</span></span><span style="width:56px;height:56px;border-radius:28px;background:var(--del);display:grid;place-items:center;color:#fff;margin-top:-10px">${ic('mic', 'lg')}</span></div>` })) },
  ],
});

const mvPermCard = ({ buttons = 'row' } = {}) => `<div class="col" style="border:1px solid rgba(222,193,132,.5);border-radius:14px;background:var(--panel);margin:6px 0;overflow:hidden">
  <div class="row" style="padding:12px 14px 4px;gap:8px;font-size:14px;color:var(--warn)">${ic('shield', 'sm')}Allow this command?</div>
  <div class="mono-font" style="margin:6px 14px;padding:10px 12px;border-radius:8px;background:var(--ed);font-size:13px;line-height:19px;white-space:pre-wrap">cargo test -p agentz_server proxy::exits_without_stdin</div>
  ${buttons === 'row' ? `<div class="row" style="gap:8px;padding:8px 12px 12px">${mvBtn('Deny', { grow: true })}${mvBtn('Always', { grow: true })}${mvBtn('Allow', { kind: 'primary', grow: true })}</div>` : `<div class="col" style="gap:8px;padding:8px 12px 12px">${mvBtn('Allow once', { kind: 'primary' })}${mvBtn('Always allow cargo test')}${mvBtn('Deny', { kind: 'ghost' })}</div>`}</div>`;
const mvPermTalk = (card = '') => mvUser('Fix the proxy hang when the server quits') + mvAgentText(`Tokio waits for stdin on shutdown. I switched ${mvCode('proxy')} to ${mvCode('shutdown_background')}; now I’ll run its test.`) + card;
const mvDevinHead = () => mvHeader({ left: mvBack(), title: 'Fix SSH proxy hang on exit', sub: `${mvDotHtml('pending')} Devin · agentZ · devbox1`, right: mvIbtn('more-h') });

TOPICS.push({
  id: 'approvals', section: 'Approvals', title: 'Approving commands and edits',
  size: 'wide', rec: 'A',
  ask: 'Where does a permission request sit on a phone, and how big are its buttons?',
  now: 'An inline card in the thread with small buttons (Allow, Allow Always, Reject) and keyboard hints.',
  options: [
    { key: 'A', name: 'Docked above the composer', from: 't3code web',
      desc: 'The request docks over the composer with its command and three 44px buttons in thumb reach, as t3code’s banner dock does; the thread scrolls freely behind it.',
      good: 'Always visible and reachable, wherever you scrolled.',
      cost: 'Covers the bottom of the conversation until answered.',
      mock: () => mvOne(mvThreadScreen({ header: mvDevinHead(), talk: mvPermTalk(), composer: `<div style="padding:8px 10px;background:var(--ed);border-top:1px solid var(--b);flex:none">${mvPermCard()}</div>` })) },
    { key: 'B', name: 'Inline card, stacked buttons', from: 'Zed',
      desc: 'Today’s card in the conversation, with full-width stacked buttons: Allow once, Always allow …, Deny.',
      good: 'Reads in order with the agent’s reasoning; big unambiguous buttons.',
      cost: 'Scrolls away if you read back up.',
      mock: () => mvOne(mvThreadScreen({ header: mvDevinHead(), talk: mvPermTalk(mvPermCard({ buttons: 'stack' })) })) },
    { key: 'C', name: 'Sheet that asks', from: 'iOS action sheet',
      desc: 'The request opens a bottom sheet over the thread; answering closes it.',
      good: 'Impossible to miss; full focus.',
      cost: 'Blocks reading the thread while deciding; feels modal.',
      mock: () => mvOne(mvThreadScreen({ header: mvDevinHead(), talk: mvPermTalk(), overlay: mvSheet(`<div class="col" style="padding:0 16px;gap:10px"><span class="sm mu">Devin wants to run on devbox1:</span><div class="mono-font" style="padding:12px;border-radius:10px;background:var(--ed);font-size:14px;line-height:20px;white-space:pre-wrap">cargo test -p agentz_server proxy::exits_without_stdin</div>${mvBtn('Allow once', { kind: 'primary' })}${mvBtn('Always allow cargo test')}${mvBtn('Deny', { kind: 'danger' })}</div>`, { top: 440, title: `<span class="row g2">${ic('shield', 'warnc')}Allow this command?</span>` }) })) },
    { key: 'D', name: 'Swipe to allow', from: 'new',
      desc: 'A compact banner at the bottom: swipe right to allow, left to deny, tap for options.',
      good: 'One gesture, very little space.',
      cost: 'Gestures aren’t discoverable and are easy to trigger by accident for a dangerous command.',
      mock: () => mvOne(mvThreadScreen({ header: mvDevinHead(), talk: mvPermTalk(), composer: `<div style="padding:10px;background:var(--ed);border-top:1px solid var(--b);flex:none"><div class="row" style="height:58px;border-radius:29px;background:var(--panel);border:1px solid rgba(222,193,132,.5);padding:5px;gap:10px"><span style="width:48px;height:48px;border-radius:24px;background:var(--ok);color:#1b1f26;display:grid;place-items:center;flex:none">${ic('chev-right', 'lg')}</span><span class="col grow"><span style="font-size:14px">Allow ${mvCode('cargo test')}</span><span class="xs mu">swipe → allow · ← deny · tap for more</span></span></div></div>` })) },
  ],
});

TOPICS.push({
  id: 'questions', section: 'Approvals', title: 'Questions, plans and attention from elsewhere',
  size: 'wide', rec: 'A',
  ask: 'How do questions and plans look, and how do you learn another thread needs you?',
  now: 'Questions are inline cards with option rows; other threads’ attention shows only as dots in the sidebar.',
  options: [
    { key: 'A', name: 'Question docked, banner for others', from: 't3code web + herdr',
      desc: 'A question docks above the composer with its options as 48px rows; when another thread needs you, a slim banner drops under the header (“Devin on devbox1 needs approval ›”).',
      good: 'Answer here and jump to the next without going back to the list.',
      cost: 'Banners can stack when several threads ask at once (shown as “2 threads need you”).',
      mock: () => mvOne(mvThreadScreen({ header: mvHeader({ left: mvBack(), title: 'Account sync for Codex auth.json', sub: `${mvDotHtml('awaiting')} Claude Agent · proton`, right: mvIbtn('more-h') }) + `<div class="row" style="height:40px;flex:none;padding:0 14px;gap:8px;background:rgba(222,193,132,.12);border-bottom:1px solid rgba(222,193,132,.35);font-size:13px">${mvDotHtml('pending')}<span class="trunc grow">Devin on devbox1 needs approval</span>${ic('chev-right', 'sm mu')}</div>`, talk: mvUser('Sync Codex’s login to the other machines') + mvAgentText('Codex renews auth.json only on its source machine.'), composer: `<div class="col" style="padding:10px;background:var(--ed);border-top:1px solid var(--b);flex:none;gap:6px"><div class="col" style="border:1px solid rgba(180,119,207,.5);border-radius:14px;background:var(--panel);overflow:hidden"><div class="row" style="padding:12px 14px 6px;gap:8px;font-size:15px">${ic('question', 'sm purc')}Which machine is the source?</div>${['This Mac', 'proton', 'devbox1'].map((m, i) => `<div class="row" style="height:48px;padding:0 14px;gap:10px;border-top:1px solid var(--bv);font-size:15px"><span style="width:20px;height:20px;border-radius:10px;${i === 0 ? 'border:6px solid var(--ac)' : 'border:1.5px solid var(--ph)'}"></span>${m}</div>`).join('')}<div class="row" style="padding:10px 12px;gap:8px">${mvBtn('Other…', { grow: true })}${mvBtn('Answer', { kind: 'primary', grow: true })}</div></div></div>` })) },
    { key: 'B', name: 'Full-screen question', from: 'Claude Agent AskUserQuestion',
      desc: 'A question pushes a screen of its own, one question per page with big choices, and returns to the thread once answered.',
      good: 'Room for long options and several questions in a row.',
      cost: 'Leaves the thread’s context.',
      mock: () => mvOne(mvPhone(`${mvHeader({ left: mvBack(), title: 'Question 1 of 2', center: true, right: '<span style="color:var(--ac);font-size:16px;padding-right:8px">Skip</span>' })}<div class="col grow" style="padding:24px 16px;gap:12px"><span class="xs mu">Claude Agent · Account sync for Codex auth.json</span><span class="b6" style="font-size:22px;line-height:29px">Which machine is the source of Codex’s login?</span>${['This Mac|Renews there, sent to the others', 'proton|The VPS, always on', 'devbox1|At home'].map((r, i) => { const [a, b] = r.split('|'); return `<div class="col" style="padding:14px 16px;border-radius:14px;border:1.5px solid ${i === 0 ? 'var(--ac)' : 'var(--b)'};background:${i === 0 ? 'rgba(116,173,232,.08)' : 'var(--panel)'};gap:2px"><span style="font-size:16px">${a}</span><span class="sm mu">${b}</span></div>`; }).join('')}<span class="grow"></span>${mvBtn('Next', { kind: 'primary' })}</div>`)) },
    { key: 'C', name: 'Plan as a reviewable page', from: 't3code plans',
      desc: 'A plan to approve shows as a card with its first steps and “Read full plan”, which pushes the plan as a page with Approve and Keep planning at the bottom.',
      good: 'Long plans get a real reading view.',
      cost: 'Only for plans; questions still need A or B.',
      mock: () => mvTwo([mvThreadScreen({ talk: mvUser('Plan the mobile layout first') + `<div class="col" style="border:1px solid var(--bv);border-radius:14px;background:var(--panel);padding:12px 14px;gap:8px;margin:6px 0"><span class="row g2 b6" style="font-size:15px">${ic('list', 'sm ac')}Plan · 6 steps</span><span class="sm mu" style="line-height:20px">1. One pane below 640px<br>2. Thread list as the home screen<br>3. Composer collapses to one line…</span><span style="color:var(--ac);font-size:14px">Read full plan ›</span></div>`, composer: `<div class="row" style="padding:10px;gap:8px;background:var(--ed);border-top:1px solid var(--b);flex:none">${mvBtn('Keep planning', { grow: true })}${mvBtn('Approve', { kind: 'primary', grow: true })}</div>` }), 'Card with Approve docked'], [mvPhone(`${mvHeader({ left: mvBack(), title: 'Plan', center: true })}<div class="col grow" style="padding:16px;gap:10px;font-size:15px;line-height:22px"><span class="b6" style="font-size:20px">Mobile layout</span>${['One pane below 640px; the shell drops the sidebar.', 'The thread list becomes the home screen; tapping pushes a thread.', 'The composer collapses to one line until focused.', 'Approvals dock above the composer.', 'Settings becomes a list that pushes each page.', 'Safe-area insets and a web manifest.'].map((s, i) => `<div class="row" style="gap:10px;align-items:flex-start"><span class="b6 ac" style="width:18px">${i + 1}.</span><span>${s}</span></div>`).join('')}</div><div class="row" style="padding:10px;gap:8px;border-top:1px solid var(--b)">${mvBtn('Keep planning', { grow: true })}${mvBtn('Approve', { kind: 'primary', grow: true })}</div>`), 'Read full plan'], { arrows: true }) },
  ],
});
