// Setting things up in the thread: the cards an agent can raise when a step needs the user
// (log an agent's account in, sign in to an MCP server, a key, a yes to something that exposes
// the machine or copies a login), how the agent waits and goes on, what a no or a failed
// browser step does, and how it all looks on other machines and in the web app.

const FW = 560; // A frame in a flow, narrower than a thread so two sit side by side.

// The Codex flow's pieces.
const codexRows = (extra = '') => `${cAsk(ASK_CODEX)}${cRow('Installed Codex', 'v0.48 · This Mac')}${cRow('Added a Codex account', 'Codex 1 · logged out')}${extra}`;
const codexAsk = () => qCard({ icon: 'lock', iconColor: 'var(--warn)', title: 'Sign in to Codex here?', close: false,
  body: `<div style="font-size:13px;line-height:19px">Codex is installed on This Mac with a new account, <b style="font-weight:500">Codex 1</b>. It needs a login before it can run; Claude Agent starts your review on it once you’re in.</div>`,
  foot: `${qBtn('Not now', { kind: 'ghost' })}<span class="grow"></span>${qBtn('Sign In', { kind: 'primary', key: '⏎' })}` });
const codexMethods = (hl = -1) => cLoginCard({ kind: 'codex', title: 'Log in to Codex', line: 'Codex 1 · This Mac', w: 480, body: cMethods(CODEX_METHODS, hl), foot: `${qBtn('Not now', { kind: 'ghost' })}<span class="grow"></span>` });
const codexBrowser = () => cLoginCard({ kind: 'codex', title: 'Log in to Codex', line: 'Codex 1 · This Mac', w: 480,
  body: `<div class="col" style="gap:8px;padding:2px 6px">${cHost('chatgpt.com')}${cWaiting('chatgpt.com')}</div>`,
  foot: `${qBtn('Back', { kind: 'ghost', icon: 'arrow-left' })}<span class="grow"></span>${qBtn('Copy link', { icon: 'copy' })}${qBtn('Open again', { icon: 'arrow-up-right' })}${qBtn('Cancel')}` });
const codexDone = () => `${cAnswered('Logged in to Codex as alex@hey.com · Plus')}${cRow('Started a subthread: Review checkout-flow', 'Codex · gpt-5', { spin: true, open: true })}`;

TOPICS.push({
  id: 'waiting', section: 'Setting things up in the thread', title: 'How the agent waits for you',
  size: 'wide', rec: 'C',
  ask: 'An agent asked to set something up reaches a step only you can do: a login, a sign-in, a key, a yes. agentZ shows the card for it in the thread. What does the agent’s tool call do meanwhile, and how does the agent go on once you’re done? (Codex gives an MCP tool call 60 seconds by default, and a browser login can take minutes.)',
  now: 'Nothing waits on you from agentZ’s side: every card in a thread today is the agent’s own (a permission, a question, a page to open), sent over ACP, and the agent’s turn waits on its answer. agentZ’s tools never ask you anything. A wait that outlasts a tool call is done today with a message agentZ sends in your place, hidden, as when subthreads end (the agentZ tools round, topic 13 A), which starts the agent’s next turn.',
  nowImg: 'img/now-tool-rows.png',
  options: [
    { key: 'A', name: 'The tool call waits on the card', from: 'Zed (a tool waits on its permission), as agentZ’s thread_wait waits',
      desc: 'The tool’s row spins with “Waiting for you” beside it while the card shows; the agent’s turn holds, as for a permission. When you finish, the tool answers (“logged in”, “you declined”, “the browser step failed”) and the agent goes on in the same turn. A call that runs out of time (Codex’s 60 seconds) answers “still waiting”, and the agent calls again to keep waiting.',
      good: 'One turn, no hidden messages; reads like any permission.', cost: 'Each agent’s tool timeout cuts long logins into repeated waits; an agent that gives up leaves a card with nobody waiting on it.',
      mock: () => cThread(codexRows(`${cRow('Logging in Codex', '', { spin: true, waiting: 'Waiting for you' })}${codexBrowser()}${cGen('Working for 1m 12s', 'Awaiting Input')}`), { h: 540, w: 640 }) },
    { key: 'B', name: 'The tool answers at once; agentZ wakes the agent when you’re done', from: 'agentZ’s task notices (the agentZ tools round, topic 13 A)',
      desc: 'The tool answers at once (“a login card for Codex is in the thread”), the agent says it’ll go on once you’re in, and its turn ends; the thread shows Awaiting Input. When you finish, agentZ tells the agent, hidden, as it tells a parent its subthreads ended, and its next turn just follows. Not now, or a failed step, is told the same way.',
      good: 'No timeouts; a login can take an hour; the agent isn’t holding a turn.', cost: 'Two turns, and a message you don’t see starts the second.',
      mock: () => cGrid([
        ['While the card shows', cThread(codexRows(`${cRow('Asked you to log in to Codex', 'Waiting for you')}${cSay('Codex needs a login before it can review. I’ll start the review as soon as you’re in.')}${codexBrowser()}`), { h: 540, w: FW })],
        ['After you log in: its next turn', cThread(codexRows(`${cRow('Asked you to log in to Codex', 'Logged in')}${cAnswered('Logged in to Codex as alex@hey.com · Plus')}${cRow('Started a subthread: Review checkout-flow', 'Codex · gpt-5', { spin: true, open: true })}${cGen('Working for 4s')}`), { h: 540, w: FW })],
      ]) },
    { key: 'C', name: 'Waits while it’s short, then wakes the agent', from: 'A and B together',
      desc: 'The call waits up to 50 seconds (under every agent’s timeout), as in A: a quick yes, or a key pasted, goes on in the same turn. If you’re not done by then it answers “waiting for you; you’ll be told when it’s done”, the agent ends its turn as in B, and agentZ’s hidden message wakes it once you finish.',
      good: 'Quick answers stay in one turn; long logins never hit a timeout.', cost: 'Two ways to resume, both to build and test.',
      mock: () => cGrid([
        ['Under 50 seconds: same turn', cThread(codexRows(`${cRow('Logging in Codex', '', { spin: true, waiting: 'Waiting for you' })}${codexBrowser()}${cGen('Working for 31s', 'Awaiting Input')}`), { h: 540, w: FW })],
        ['Past 50 seconds: the turn ends, the card stays', cThread(codexRows(`${cRow('Asked you to log in to Codex', 'Waiting for you')}${cSay('I’ll start the review once you’re logged in.')}${codexBrowser()}`), { h: 540, w: FW })],
      ]) },
  ],
});

TOPICS.push({
  id: 'agent-login', section: 'Setting things up in the thread', title: 'Logging an agent’s account in, in the thread',
  size: 'wide', rec: 'A',
  ask: '“Install Codex and add an account, then have it review my branch.” The agent installs Codex and adds an account; the account has no login yet. How does the thread offer the login, so the agent can go on (here, start the review on Codex)?',
  now: 'Agents can’t install agents or add accounts. A login shows in a thread only when the thread’s own agent asks for one (the Login round’s card where the reply would be, its methods as rows, each method’s step in the card with Back). Adding an account and logging it in are in Settings › Agents › Codex and the Add Account dialog. The image is today’s login in a thread.',
  nowImg: 'img/now-login-thread.png',
  options: [
    { key: 'A', name: 'Ask first, then the login in the same card', from: 'your words (“Sign in to <agent> here?”), then the Login round’s card',
      desc: 'A card asks “Sign in to Codex here?”, naming the account and the machine, with Not now and Sign In. Sign In turns the same card into the Login round’s login card: Codex’s methods as rows; the browser step with the host and Copy link; the terminal step; or, for an API key, the Secrets round’s key card. Once logged in, the card folds to a line (“Logged in to Codex as alex@hey.com · Plus”) and the agent goes on.',
      good: 'You say yes before anything opens; then it’s the login you know.', cost: 'One more click than B.',
      mock: () => cGrid([
        ['1. The agent installs Codex and adds an account', cThread(codexRows(codexAsk()), { h: 470, w: FW })],
        ['2. Sign In: the same card shows Codex’s logins', cThread(codexRows(codexMethods(0)), { h: 470, w: FW })],
        ['3. Log in with ChatGPT: the browser step', cThread(codexRows(codexBrowser()), { h: 470, w: FW })],
        ['4. Logged in; the agent goes on', cThread(`${codexRows(codexDone())}${cGen('Working for 3s')}`, { h: 470, w: FW })],
      ]) },
    { key: 'B', name: 'The login card straight away', from: 'the Login round’s card (topic 1 A)',
      desc: 'No question: the login card shows at once with Codex’s methods and a Not now at its foot. Picking a method is the yes. The rest as A.',
      good: 'One click fewer.', cost: 'A login opens before you said you want to log in now.',
      mock: () => cGrid([
        ['1. The login card at once', cThread(codexRows(codexMethods(-1)), { h: 470, w: FW })],
        ['2. Logged in; the agent goes on', cThread(`${codexRows(codexDone())}${cGen('Working for 3s')}`, { h: 470, w: FW })],
      ]) },
    { key: 'C', name: 'A line that opens Add Account', from: 'the Login round’s also-C (t3code’s banner to setup)',
      desc: 'The agent’s row ends in “Log In…”, which opens the Add Account dialog over the thread on the new account, as Settings does. The agent waits as the topic before decides.',
      good: 'Reuses the dialog as is.', cost: 'A dialog over the thread, away from where the agent asked.',
      mock: () => `<div style="position:relative">${cThread(codexRows(`${cRow('Added a Codex account', 'Logged out', { open: false })}<div class="row" style="margin-left:30px;gap:8px">${qBtn('Log In…', { small: true })}</div>`), { h: 470, w: 640 })}<div style="position:absolute;inset:0;background:rgba(0,0,0,.45)"></div><div style="position:absolute;top:70px;left:90px;${QT}">${cLoginCard({ kind: 'codex', title: 'Log in to Codex', line: 'Add Account · Codex 1 on This Mac', w: 460, body: cMethods(CODEX_METHODS), foot: `<span class="grow"></span>${qBtn('Cancel')}` })}</div></div>` },
  ],
});

// The MCP sign-in flow's pieces (the MCP sign-in round, design/mcp-auth, does the sign-in).
const linearRows = (extra = '') => `${cAsk(ASK_LINEAR)}${cRow('Added the MCP server linear', 'Remote · mcp.linear.app · all machines')}${extra}`;
const linearCard = (waiting = false) => qCard({ icon: 'globe', iconColor: 'var(--ac)', title: '<b style="font-weight:500">linear</b> needs you to sign in', close: false,
  body: waiting ? cWaiting('linear.app') : `${cHost('linear.app')}<div class="row g1" style="font-size:12px;color:var(--mu)">Show address${ic('chev-down', 'xs')}</div><div style="font-size:12px;color:var(--ph)">agentZ keeps the sign-in; every agent on your machines uses it.</div>`,
  foot: waiting ? `${qBtn('Cancel', { kind: 'ghost' })}<span class="grow"></span>${qBtn('Copy link', { icon: 'copy' })}${qBtn('Open again', { icon: 'arrow-up-right' })}` : `${qBtn('Not now', { kind: 'ghost' })}<span class="grow"></span>${qBtn('Copy link', { icon: 'copy' })}${qBtn('Sign In', { kind: 'primary', icon: 'arrow-up-right', iconColor: '#fff' })}` });
const linearDone = () => `${cAnswered('Signed in to linear as alex@hey.com')}${cRow('Checked the MCP server linear', '24 tools')}${cSay('linear is set up and signed in for every agent on This Mac, proton and devbox1. New threads get its tools; this one gets them from its next message.')}`;

TOPICS.push({
  id: 'mcp-signin', section: 'Setting things up in the thread', title: 'Signing in to an MCP server, in the thread',
  size: 'wide', rec: 'A',
  ask: '“Set up the Linear MCP server for all my agents.” The agent adds it, and linear needs a sign-in. The MCP sign-in round (<code>design/mcp-auth</code>) decides the sign-in itself; this is its entry from a thread, in place of “go to Settings”.',
  now: 'Agents can’t add MCP servers. A server that needs a sign-in is signed in by each agent CLI by itself, if at all; the MCP sign-in round is designing agentZ’s own sign-in in Settings › MCP Servers (Authenticate on the row, the browser step, Log Out). A page to open in a thread today is the agent’s URL elicitation card (the image).',
  nowImg: 'img/now-url.png',
  options: [
    { key: 'A', name: 'The page card, with Sign In', from: 'the Agents’ requests round (topic 8 A: the host first, the address folded)',
      desc: 'Under the agent’s “Added the MCP server linear” row, the card the Agents’ requests round picked for a page to open: “linear needs you to sign in”, the host big with its lock, the address folded, and Sign In, which starts the MCP sign-in round’s browser flow (the same one as Settings’ Authenticate). While you’re in the browser: “Waiting for you in the browser at linear.app…”, Cancel, Copy link, Open again. Done: a line “Signed in to linear”, and the agent checks the server and tells you.',
      good: 'Looks like every page an agent asks you to open; one place to sign in, shared with Settings.', cost: 'None beyond the sign-in round’s.',
      mock: () => cGrid([
        ['1. Added; linear asks for a sign-in', cThread(linearRows(linearCard(false)), { h: 440, w: FW })],
        ['2. In the browser', cThread(linearRows(linearCard(true)), { h: 440, w: FW })],
        ['3. Signed in; the agent goes on', cThread(linearRows(linearDone()), { h: 440, w: FW })],
      ], { cols: 3 }) },
    { key: 'B', name: 'The server’s Settings row, in the thread', from: 'the MCP sign-in round’s row (Zed’s “Authenticate to connect this server”)',
      desc: 'The thread shows linear’s row as Settings › MCP Servers draws it, with its “Authenticate to connect this server” line and Authenticate; it behaves as it does there.',
      good: 'Exactly what Settings shows.', cost: 'A settings row in a conversation reads oddly; no host to check.',
      mock: () => cThread(linearRows(`<div style="margin:6px 0;border:1px solid var(--b);border-radius:8px;background:${QCARD};padding:10px 12px" class="col"><div class="row g2"><span style="display:inline-flex;color:var(--mu)">${ic('plug', 'sm')}</span><span style="font-size:13px">linear</span><span class="grow"></span>${cSwitch(true)}</div><div class="row g2" style="margin-top:6px;font-size:12px;color:var(--warn)">${ic('alert', 'xs')}Authenticate to connect this server<span class="grow"></span>${qBtn('Authenticate', { small: true })}</div></div>`), { h: 440, w: 640 }) },
    { key: 'C', name: 'The sign-in dialog over the thread', from: 'the MCP sign-in round’s dialog',
      desc: 'The agent’s row ends in Sign In…, which opens the sign-in round’s dialog over the thread.',
      good: 'Reuses the dialog.', cost: 'A dialog away from the conversation; one more click.',
      mock: () => cThread(linearRows(`${cRow('Added the MCP server linear', 'Needs a sign-in')}<div class="row" style="margin-left:30px;gap:8px">${qBtn('Sign In…', { small: true })}</div>`), { h: 440, w: 640 }) },
  ],
});

TOPICS.push({
  id: 'confirm', section: 'Setting things up in the thread', title: 'A yes for something that exposes your machine or copies a login',
  size: 'wide', rec: 'B',
  ask: '“Turn on the HTTPS exit on this Mac for proton.” “Sync my Claude account to proton.” The account is logged in and the machines are added, so the agent can just do it, once you say yes (topic 10 decides which actions ask). What does the yes look like?',
  now: 'agentZ never asks on its own. An agent’s own permission request is its tool’s row with its choices under it as plain lines (a check for once, a double check for always, a red × for no), which the Agents’ requests round kept as is (the image). Turning on the exit or syncing an account is done in Settings › Sharing and on the account’s card.',
  nowImg: 'img/now-permission.png',
  options: [
    { key: 'A', name: 'Today’s permission lines under the row', from: 'Zed’s permission buttons, as agentZ draws them today',
      desc: 'The tool’s row, in the order form (“Turn on the HTTPS exit on This Mac for proton”), with a spinner, and under it Allow once and Deny as today’s lines, with ⌘Y and ⌘⌥Z. What it changes is only in the row’s words.',
      good: 'Same as every permission; nothing new to build in the UI.', cost: 'One line says little about a change that exposes the machine or copies a login.',
      mock: () => cThread(`${cAsk(ASK_EXIT)}${cRow('Turn on the HTTPS exit on This Mac for proton', '', { spin: true })}${qTodayButtons([['once', 'Allow once'], ['reject', 'Deny']])}${cGen('Working for 6s', 'Awaiting Confirmation')}`, { h: 360 }) },
    { key: 'B', name: 'A card saying what changes, and why it asks', from: 'Zed’s elicitation card (the Agents’ requests round’s card), with its permission keys',
      desc: 'The elicitation card, its icon a shield. Title: what will happen (“Turn on the HTTPS exit for proton?”). Body: what it changes, a line each (where it listens, which machine may use it, what passes through), then dim, the message of yours that led to it (“You asked: …”), so a request you didn’t make stands out. Deny and Allow, with ⌘⌥Z and ⌘Y. After: a line “You allowed it” under the row.',
      good: 'You see what you’re agreeing to, and that you asked for it.', cost: 'A card per change; a new card for agentZ to raise.',
      mock: () => cGrid([
        ['The HTTPS exit', cThread(`${cAsk(ASK_EXIT)}${cRow('Turning on the HTTPS exit on This Mac', '', { spin: true })}${cConfirm({ title: 'Turn on the HTTPS exit for proton?', lines: [['broadcast', 'This Mac listens on Tailscale (100.84.12.7:7401) for proton.'], ['server', 'proton’s accounts that pick this exit send their AI traffic out through This Mac’s internet.'], ['lock', 'Only the agents’ own hosts, tunneled: TLS end to end, nothing read.']], because: ASK_EXIT })}`, { h: 520, w: FW })],
        ['Account sync', cThread(`${cAsk(ASK_SYNC)}${cRow('Syncing Claude · dana@northwind.dev to proton', '', { spin: true })}${cConfirm({ title: 'Sync dana@northwind.dev to proton?', lines: [['key', 'Claude’s long-lived login (a year long) is copied to proton. Your login here stays as it is.'], ['server', 'Threads on proton can then run on this account.'], ['undo', 'Stop syncing removes it from proton.']], because: ASK_SYNC })}`, { h: 520, w: FW })],
      ]) },
    { key: 'C', name: 'B, with the settings it changes drawn as in Settings', from: 'B, with Settings’ own rows (the Account sync round’s mocks)',
      desc: 'As B, but the body shows the Settings rows it changes, before and after: “Agent HTTPS exit” off → on, “proton” added under it. You see exactly the switch it flips.',
      good: 'The most exact.', cost: 'Taller cards; settings rows in a conversation.',
      mock: () => cThread(`${cAsk(ASK_EXIT)}${cRow('Turning on the HTTPS exit on This Mac', '', { spin: true })}${cConfirm({ title: 'Turn on the HTTPS exit for proton?', lines: [], extra: `<div style="border:1px solid var(--b);border-radius:6px;overflow:hidden">${cSetRow('Agent HTTPS exit', 'Accounts on your other machines can send their AI traffic through This Mac.', `<span class="row g2">${cSwitch(false)}<span style="color:var(--ph)">→</span>${cSwitch(true)}</span>`)}<div style="height:1px;background:var(--b)"></div>${cSetRow(`<span class="row g15">${ic('server', 'xs mu')}proton <span style="font-size:11px;color:var(--ok)">new</span></span>`, 'May use this exit · its own password', '')}</div>`, because: ASK_EXIT })}`, { h: 520 }) },
  ],
});

TOPICS.push({
  id: 'declined', section: 'Setting things up in the thread', title: 'Not now, a failed browser step, and a closed card',
  size: 'wide', rec: 'C',
  ask: 'You click Not now or Deny; or the browser step fails (you closed the tab, the code expired, the callback never came); or you never answer. What does the agent hear, what stays in the thread, and may it ask again?',
  now: 'For an agent’s own requests: Deny sends the no and the row says “Denied”, with a line “You denied it” (the Agents’ requests round, topics 3 D and 10 A); the agent decides what next. A login that fails in today’s card shows its error in the card, which stays.',
  options: [
    { key: 'A', name: 'One answer, and no asking again this turn', from: 'Zed (Deny ends it), with a rule of agentZ’s',
      desc: 'Not now, Deny, Cancel and a failed step all end the card: it folds to a line (“You declined”, “The browser step failed: the code expired”) and the agent is told. agentZ refuses the same request again until you send a message, so an agent can’t keep putting the card back.',
      good: 'Simple; no nagging.', cost: 'A browser hiccup ends it; you ask the agent again.',
      mock: () => cThread(`${codexRows(`${cRow('Asked you to log in to Codex', 'Not logged in')}${cAnswered('The browser step failed: the code expired', 'x', 'var(--del)')}`)}${cSay('The login didn’t go through, so I haven’t started the review. Say when you want to try again.')}`, { h: 400 }) },
    { key: 'B', name: 'The card stays with Try again', from: 'today’s login card (its error stays in the card)',
      desc: 'A failed step keeps the card, with the reason in red and Try again; only Not now or Cancel ends it. The agent waits meanwhile.',
      good: 'A hiccup is one click to retry.', cost: 'The agent waits on a card you may have left for good.',
      mock: () => cThread(codexRows(cLoginCard({ kind: 'codex', title: 'Log in to Codex', line: 'Codex 1 · This Mac', w: 480, body: `<div class="col" style="gap:8px;padding:2px 6px">${qErr('The browser step failed: the code expired.')}</div>`, foot: `${qBtn('Not now', { kind: 'ghost' })}<span class="grow"></span>${qBtn('Try again', { kind: 'primary', icon: 'refresh', iconColor: '#fff' })}` })), { h: 400 }) },
    { key: 'C', name: 'A no ends it; a failure keeps the card', from: 'A and B together',
      desc: 'Not now, Deny and Cancel end it as in A (folded to a line, the agent told, no asking again until your next message). A failed browser step keeps the card as in B, with Try again; the agent hears only once you succeed or give up. A card left open for a day folds to “Not answered”, and the agent is told.',
      good: 'Your no is final; a hiccup isn’t.', cost: 'Two endings to explain.',
      mock: () => cGrid([
        ['Not now: folded, the agent told', cThread(`${codexRows(`${cRow('Asked you to log in to Codex', 'Not logged in')}${cAnswered('You chose Not now', 'x', 'var(--ph)')}`)}${cSay('OK, I’ve left Codex installed with its account logged out. You can log it in from Settings › Agents › Codex.')}`, { h: 400, w: FW })],
        ['The browser step failed: Try again', cThread(codexRows(cLoginCard({ kind: 'codex', title: 'Log in to Codex', line: 'Codex 1 · This Mac', w: 480, body: `<div class="col" style="gap:8px;padding:2px 6px">${qErr('The browser step failed: the code expired.')}</div>`, foot: `${qBtn('Not now', { kind: 'ghost' })}<span class="grow"></span>${qBtn('Try again', { kind: 'primary', icon: 'refresh', iconColor: '#fff' })}` })), { h: 400, w: FW })],
      ]) },
  ],
});

// A thread on proton, seen from This Mac's app and from a phone's web app.
const protonRows = (extra = '') => `${cAsk('log in the Claude account on this machine')}${cRow('Added a Claude Agent account', 'Claude 2 · logged out · proton')}${extra}`;
const protonLogin = (line = 'Claude 2 · on proton') => cLoginCard({ kind: 'claude', title: 'Log in to Claude Agent', line, w: 460, body: cMethods(CLAUDE_METHODS), foot: `${qBtn('Not now', { kind: 'ghost' })}<span class="grow"></span>` });
const phone = (html, { w = 390, h = 700 } = {}) => `<div style="width:${w + 20}px;height:${h + 20}px;border-radius:36px;background:#111;padding:10px;box-sizing:border-box"><div style="width:${w}px;height:${h}px;border-radius:28px;overflow:hidden;position:relative">${html}</div></div>`;

TOPICS.push({
  id: 'elsewhere', section: 'Setting things up in the thread', title: 'On your other machines, and in the web app',
  size: 'wide', rec: 'A',
  ask: 'A thread on proton (a VPS with no browser) asks to log an account in there, or a thread on devbox1 asks to change This Mac’s settings; or you’re answering from your phone in the web app. Where do the cards show, and where does the browser step run?',
  now: 'A login for an account on another machine runs there: a browser login’s page opens on the device you’re using, and its callback reaches the machine through agentZ (as logins over SSH do today, <code>tests/browser.rs</code>). The web app shows the same thread cards as the app. A tool call naming another machine goes through the app, so it works only while the app is open.',
  options: [
    { key: 'A', name: 'The same card wherever you look; it says which machine', from: 'today’s logins on other machines, and the MCP sign-in round’s web-app topic',
      desc: 'Every app and web app showing the thread shows the card; the first answer wins and the others fold. The card names the machine it acts on when that’s not the thread’s (“on proton”, “This Mac’s settings”). Browser steps open on the device you answer from; the callback reaches the machine through agentZ, as logins on other machines do. In the web app, where a page on 127.0.0.1 can’t reach your phone, the step asks you to paste back the address the browser ended on, as the MCP sign-in round’s web topic does.',
      good: 'Answer from anywhere; the card always says where it acts.', cost: 'The paste-back step on the phone.',
      mock: () => cGrid([
        ['The app on This Mac, a thread on proton', cThread(protonRows(protonLogin()), { h: 460, w: FW, machine: 'proton', title: 'Log in on proton' })],
        ['The web app on your phone, the same thread', phone(cThread(protonRows(protonLogin('Claude 2 · on proton')), { h: 700, w: 390, machine: 'proton', title: 'Log in on proton', composer: qComposer({ placeholder: 'Message Claude Agent' }) }), { h: 700 })],
      ]) },
    { key: 'B', name: 'Logins only from the desktop app', from: 'new',
      desc: 'As A in the app. The web app shows the card with its logins greyed and “Finish this on a computer with agentZ”, since browser callbacks can’t reach a phone; confirmations and keys still work there.',
      good: 'No paste-back step.', cost: 'From your phone you can’t finish a login an agent asked for.',
      mock: () => phone(cThread(protonRows(cLoginCard({ kind: 'claude', title: 'Log in to Claude Agent', line: 'Claude 2 · on proton', w: 360, body: `<div style="opacity:.45">${cMethods(CLAUDE_METHODS)}</div><div class="row g15" style="padding:6px 10px;font-size:12px;color:var(--mu)">${ic('laptop', 'xs')}Finish this on a computer with agentZ.</div>`, foot: `${qBtn('Not now', { kind: 'ghost' })}<span class="grow"></span>` })), { h: 700, w: 390, machine: 'proton', title: 'Log in on proton', composer: qComposer({ placeholder: 'Message Claude Agent' }) }), { h: 700 }) },
    { key: 'C', name: 'The card only on the machine the thread runs on', from: 'new',
      desc: 'Cards show only in the app on the thread’s own machine (or the app that runs its server’s machine); elsewhere the thread says “Waiting for you on proton”.',
      good: 'Simplest routing.', cost: 'proton has no screen: its threads could never get an answer.',
      mock: () => cThread(protonRows(`<div class="row g2" style="margin:6px 0;padding:8px 12px;border:1px dashed var(--b);border-radius:8px;font-size:13px;color:var(--mu)">${ic('server', 'sm')}Waiting for you on proton</div>`), { h: 360, w: 640, machine: 'proton', title: 'Log in on proton' }) },
  ],
});
