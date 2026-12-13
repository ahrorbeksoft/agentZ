// MCP sign-in, part 1: Settings › MCP Servers. How a remote server that needs a sign-in shows,
// what a signed-in one says, and what happens when a sign-in runs out while an agent uses it.

const MA_NOW = 'Each remote row has the name, a Remote tag, its URL, “Not given to Cursor, which takes local servers only.”, the accounts menu, Configure, Uninstall and the switch. Nothing says whether the server needs a sign-in: agentZ gives agents the URL and headers, and each agent signs in by itself or fails (Claude Agent and Codex keep their own MCP tokens per account folder; Cursor never gets the server). The Configure form is Server Name, URL and Headers, Zed’s words; Zed’s OAuth client ID was left out.';

// 1. Where the sign-in lives on the page.
TOPICS.push({
  id: 'row', section: 'On the MCP Servers page', title: 'Sign-in on a server’s row',
  size: 'wide', rec: 'A',
  ask: 'agentZ now signs remote servers in itself. linear needs a sign-in, notion is signed in, sentry uses a token in a header, github is local. How does the list show which is which, and where’s the button? (This row is one way in; topic 3’s card in a thread, for a server an agent added, is the other. Both start the same sign-in.)',
  now: MA_NOW,
  nowImg: 'img/now-list.png',
  issues: ['A server that needs a sign-in looks the same as one that doesn’t; agents find out mid-turn.', 'Every agent and account signs in separately, Cursor never gets the server.'],
  options: [
    {
      key: 'A', name: 'Zed’s status line under the row', from: 'Zed’s MCP Servers page (settings_ui mcp_servers_page.rs, AiSettingItem)',
      desc: 'The row stays as today. A small dot before the name says the state (Zed’s colors and tooltips: warning “Authentication Required.”, pulsing “Waiting for Authorization…”, green “Server is active.”, red “Server has an error.”). Under a server that needs a sign-in, Zed’s line: ⓘ “Authenticate to connect this server” with an outlined <b>Authenticate</b> at the end. While the browser is open: “Authenticating…” with Cancel. A signed-in server has an outlined <b>Log Out</b> at the end of a quiet line (topic 2 says what else it shows). A server with an Authorization header or no sign-in shows nothing more. “Not given to Cursor” goes away (topic 8).',
      good: 'Zed’s words and places; nothing new to learn; the list keeps its order.', cost: 'A line under each remote server that signs in, so the list is a little taller.',
      mock: () => maPage(maSection([
        MA.agentz(),
        MA.linear({ state: 'auth', under: maUnder('info', 'Authenticate to connect this server', maOutlined('Authenticate')) }),
        MA.notion({ state: 'ok', under: maUnder('check-circle', 'Signed in Dec 14 · renews by itself', maOutlined('Log Out'), { iconCls: 'okc' }) }),
        MA.sentry({ tags: maTag('Header') }),
        MA.github(),
      ]), { h: 600 }),
    },
    {
      key: 'B', name: 'Sign In and Sign Out buttons, servers grouped', from: 't3code’s Tools settings (ToolsSettingsPanel.tsx, toolsSettings.logic.ts)',
      desc: 'Rows are grouped under small headings, as t3code groups them: <b>Signed in</b>, <b>Needs sign-in</b>, <b>Other servers</b>. A server that needs one has a filled <b>Sign In</b> button among its actions; a signed-in one an outlined <b>Sign Out</b>. Other servers get a short note on why there’s no sign-in (“Uses headers”, “No sign-in”, “Runs on this machine”).',
      good: 'What needs doing sits at the top, and the button is where the actions are.', cost: 'Servers move between groups as their state changes; t3code’s words, not Zed’s; agentZ’s built-in server needs a group too.',
      mock: () => maPage(`${maFormSection('Needs sign-in', [MA.linear({ extra: maOutlined('Sign In', { primary: true }) })])}${maFormSection('Signed in', [MA.notion({ extra: maOutlined('Sign Out') })])}${maFormSection('Other servers', [MA.agentz(), MA.sentry({ notes: ['Uses the headers set here. Every agent gets it.'] }), MA.github({ notes: ['Runs on this machine; agents start it themselves.'] })])}`, { h: 720 }),
    },
    {
      key: 'C', name: 'Only in Configure; the row has a tag', from: 'new, with Zed’s Configure form',
      desc: 'The list shows a tag after Remote: <b>Needs sign-in</b> (yellow) or <b>Signed in</b>. Authenticate, Log Out and the details live in a new Sign-in section of the server’s Configure form (topic 2 C).',
      good: 'The list stays as short as today.', cost: 'Signing in is two clicks away and the button isn’t where you see the problem.',
      mock: () => maPage(maSection([
        MA.agentz(),
        MA.linear({ tags: maTag('Needs sign-in', 'warn') }),
        MA.notion({ tags: maTag('Signed in', 'ok') }),
        MA.sentry(),
        MA.github(),
      ]), { h: 500 }),
    },
  ],
});

// 2. What a signed-in server says, and Log Out.
const maSignInSection = ({ state = 'ok' } = {}) => maFormSection('Sign-in', [
  state === 'ok'
    ? `${naRow(`<span class="row g15">${ic('check-circle', 'sm okc')}Signed in on This Mac</span>`, 'Dec 14 at 09:12 · renewed 20 minutes ago, renews by itself', maOutlined('Log Out'))}${naRow('Access', `${maMono('read')} ${maMono('write')} ${maMono('issues:create')} · as the server granted it`, '', { pad: '0 16px 12px' })}${naRow('Signs in with', `${maMono('auth.linear.app')} · client registered by agentZ`, '', { pad: '0 16px 12px' })}`
    : naRow(`<span class="row g15">${ic('info', 'sm warnc')}Not signed in</span>`, 'linear asks for a sign-in. agentZ keeps it on this machine and gives agents fresh tokens.', maOutlined('Authenticate')),
]);
TOPICS.push({
  id: 'signed-in', section: 'On the MCP Servers page', title: 'What a signed-in server shows, and Log Out',
  size: 'wide', rec: 'C',
  ask: 'notion is signed in. What do you see about that sign-in: who, since when, with what access, when it renews? And where’s Log Out? Honest limit: MCP’s OAuth usually tells agentZ no account name or email. The token answer may list its scopes and when it ends; who you signed in as is only known when the server says so (few do).',
  now: 'Nothing: agentZ holds no sign-in. Zed shows only an outlined Log Out on a running server that signs in (none with an Authorization header).',
  nowImg: 'img/now-form.png',
  options: [
    {
      key: 'A', name: 'Just Log Out, as Zed', from: 'Zed’s Running state (mcp_servers_page.rs “running-logout”)',
      desc: 'The green dot and an outlined Log Out on a line of its own under the row. Nothing about when or what.',
      good: 'Zed exactly; nothing to keep up to date.', cost: 'You can’t tell when it was signed in or what it may do.',
      mock: () => maPage(maSection([MA.agentz(), MA.notion({ state: 'ok', under: `<div class="row" style="justify-content:flex-end">${maOutlined('Log Out')}</div>` })]), { h: 330 }),
    },
    {
      key: 'B', name: 'One line: when, renewals, scopes on hover', from: 'Zed’s status line, with what the token answer gives',
      desc: 'Under the row: ✓ “Signed in Dec 14 · renews by itself” and Log Out. Hovering the line lists the scopes the server granted and its authorization server. When a renewal fails, the same line turns into topic 1’s re-sign-in (“Sign-in expired. Authenticate to connect this server”).',
      good: 'One quiet line; the details are there when you look.', cost: 'Scopes only on hover.',
      mock: () => maPage(maSection([MA.agentz(), MA.notion({ state: 'ok', under: maUnder('check-circle', 'Signed in Dec 14 · renews by itself', maOutlined('Log Out'), { iconCls: 'okc' }) })]), { h: 380, over: naTip(`<div class="col" style="gap:3px;white-space:normal;width:260px"><span>Access: ${maMono('read')} ${maMono('write')}</span><span class="mu">Signs in with auth.notion.com</span><span class="mu">Token renewed 20 minutes ago</span></div>`, 'top:230px;left:120px') }),
    },
    {
      key: 'C', name: 'B’s line on the row, details in Configure', from: 'B, with a Sign-in section in Zed’s Configure form',
      desc: 'The row has B’s one line and Log Out. The server’s Configure form gets a <b>Sign-in</b> section under Headers: on which machine it’s signed in, when, when it last renewed, the access granted, the authorization server and how agentZ registered with it, and Log Out (or Authenticate when it isn’t signed in). Saving a new URL signs it out, since the sign-in was for the old one.',
      good: 'The row stays short; everything known is in one place.', cost: 'A new section in a form that was Zed’s exactly.',
      mock: () => maForm({ name: 'notion', url: 'https://mcp.notion.com/mcp', extra: [maSignInSection()], h: 820 }),
    },
  ],
});

// 3. A server an agent just added needs a sign-in: the card in the thread.
const MA_ADD_ASK = 'Hook up Linear so you can read our issues.';
const maAdded = (tail, state = 'ok') => `<div style="max-width:560px">I’ll add Linear’s MCP server to agentZ.</div>${maTool('agentz · mcp_server_add', state, state === 'running' ? 'linear · waiting for you to sign in' : 'linear · https://mcp.linear.app/mcp')}${tail}`;
TOPICS.push({
  id: 'agent-added', section: 'In the thread', title: 'A server an agent just added: the sign-in card',
  size: 'wide', rec: 'B',
  ask: 'Agents will add MCP servers themselves (the parallel round <code>design/agent-control-everything</code>). Claude adds linear, which needs a sign-in. The sign-in is offered right in the thread as a card: Sign In → the browser step (topic 5) → Claude goes on. Settings’ row (topic 1) stays the other way in. How does the card behave, and how does Claude learn it can go on?',
  now: 'Agents can’t add agentZ’s MCP servers yet, and agentZ signs nothing in. t3code shows such a card when an agent added a server for you (<code>McpSignInCard.tsx</code>): the server’s icon and address, “Sign in to &lt;server&gt;”, Sign in, and “The agent needs this sign-in to use the server. You’ll finish it in your browser.”, settling into a quiet “Signed in to &lt;server&gt; ✓” row once T3 holds the sign-in; its notice for that case always shows (<code>requested</code>), unlike the once-per-run one.',
  issues: ['Whichever way you start it, it’s one sign-in: the card and the row both start the same sign-in on the thread’s machine, show the same Authenticating…, and both settle when either finishes. Cancel on one cancels it for both.', 'How the new server reaches Claude’s running session (ACP fixes a session’s MCP servers at session/new) is the parallel round’s; this topic covers the sign-in.'],
  options: [
    {
      key: 'A', name: 't3code’s card; agentZ tells Claude when it’s done', from: 't3code’s McpSignInCard and requested-sign-in notice',
      desc: 'Claude’s add call returns at once (“linear was added; it needs the user to sign in, which agentZ asked for in the thread”). The card shows under the call, in t3code’s words with agentZ’s: “linear needs a sign-in in agentZ”, its address, <b>Sign In</b>. Claude may end its turn or do other work. Once you’re signed in, the card settles to “Signed in to linear ✓” and agentZ sends Claude a short message (“linear is signed in; go on with it”), as a delegated task’s result arrives: mid-turn where the agent takes messages, else as the next prompt.',
      good: 'Nothing waits on you; you can sign in whenever; no tool-call timeout to worry about.', cost: 'Claude has usually moved on or stopped, so “goes on” is a new prompt, not the same turn.',
      mock: () => maThread(maAdded(`<div style="max-width:560px">linear needs you to sign in before I can read issues. I’ll continue once you have.</div>${maCard()}`), { ask: MA_ADD_ASK, title: 'Hook up Linear' }),
    },
    {
      key: 'B', name: 'The add call waits on the card, then Claude goes on', from: 'A’s card, waiting as agentZ’s questions do (agentz_pending_request)',
      desc: 'Claude’s add call stays running while the card is up, and the thread shows it’s waiting on you (as a question does). Sign In runs the browser step; when it finishes, the card settles to “Signed in to linear ✓”, the call returns “linear is added and signed in”, and Claude goes on in the same turn. <b>Not now</b> returns “the user didn’t sign in yet” and leaves the card (and the row) to sign in later, which then works as A (a message tells Claude). After 10 minutes the call returns as Not now does, so no agent’s tool timeout ends it badly.',
      good: 'Sign In → browser → Claude carries on, in one turn, as you described; the thread says it needs you.', cost: 'A tool call that waits on you; marks the thread waiting.',
      mock: () => `<div style="display:flex;flex-direction:column;gap:14px">${maThread(maAdded(`${maCard({ extra: naBtn('Not now', { ghost: true }) })}`, 'running'), { ask: MA_ADD_ASK, title: 'Hook up Linear', h: 420 })}${maThread(maAdded(`${maCard({ state: 'done' })}${maTool('linear · list_issues', 'ok', '42 open issues')}<div style="max-width:560px">Linear is connected. There are 42 open issues; the largest areas are checkout (11) and auth (8).</div>`), { ask: MA_ADD_ASK, title: 'Hook up Linear', h: 420 })}</div>`,
    },
    {
      key: 'C', name: 'A request above the composer', from: 'agentZ’s permission and question cards (agent-input round)',
      desc: 'Instead of a card in the conversation, the sign-in shows where permissions and questions do, above the composer: “Sign in to linear so Claude can use it” with <b>Sign In</b> and <b>Not now</b>, and the add call waits as in B.',
      good: 'Where you already look when an agent needs you.', cost: 'The request leaves once answered, so there’s no record in the conversation of where linear’s sign-in came from; it isn’t a permission, yet looks like one.',
      mock: () => maThread(maAdded('<div class="grow"></div>', 'running'), { ask: MA_ADD_ASK, title: 'Hook up Linear' }).replace('<div style="margin:0 20px 16px;', `<div style="margin:0 20px 8px;padding:12px 14px;border:1px solid var(--bf);border-radius:10px;background:var(--panel);display:flex;align-items:center;gap:10px;flex:none">${ic('plug', 'sm mu')}<span class="grow">Sign in to linear so Claude can use it</span>${naBtn('Not now', { ghost: true })}${maOutlined('Sign In', { primary: true })}</div><div style="margin:0 20px 16px;`),
    },
  ],
});

// 4. When a sign-in runs out while an agent uses it.
TOPICS.push({
  id: 'mid-thread', section: 'In the thread', title: 'When a sign-in runs out during a thread',
  size: 'wide', rec: 'B',
  ask: 'An agent is calling linear’s tools. agentZ renews tokens by itself, but if linear revokes the sign-in (you removed the app in Linear, or its refresh token was refused), the next call fails. What does the agent get, and how do you find out?',
  now: 'agentZ isn’t involved: the agent’s own MCP client gets a 401 and either asks you to sign in in its CLI (outside agentZ) or reports a failed tool call.',
  options: [
    {
      key: 'A', name: 'The tool call fails; the row asks to sign in', from: 'Zed (a 401 moves the server to Authentication Required)',
      desc: 'The call fails with a message the agent can pass on: “agentZ’s sign-in to linear has ended. Ask the user to authenticate it in Settings › MCP Servers.” The server’s row turns to topic 1’s Authenticate. Nothing in the thread beyond the failed call.',
      good: 'No new UI in threads.', cost: 'You learn of it only if the agent says so, or when you open Settings.',
      mock: () => maThread(`<div style="max-width:560px">I’ll start by listing this week’s issues.</div>${maTool('linear · list_issues', 'failed', 'agentZ’s sign-in to linear has ended')}<div style="max-width:560px">I can’t reach Linear: agentZ’s sign-in to it has ended. Could you authenticate linear in Settings › MCP Servers?</div>`),
    },
    {
      key: 'B', name: 'A notice in the thread with Authenticate', from: 't3code’s MCP sign-in notice (McpSignInNotices.ts, McpSignInCard.tsx)',
      desc: 'As A, and the thread shows a notice once per turn, as t3code’s does: “linear needs a sign-in in agentZ” with <b>Authenticate</b>, which runs the same browser step (topic 5) from the thread. Once it’s signed in, the notice settles into a quiet “Signed in to linear ✓”, and the agent’s next call works; you can tell it to go on.',
      good: 'You see it where the work stops, and fix it in one click.', cost: 'A new kind of notice in threads; the agent still has to retry the call.',
      mock: () => maThread(`<div style="max-width:560px">I’ll start by listing this week’s issues.</div>${maTool('linear · list_issues', 'failed', 'agentZ’s sign-in to linear has ended')}<div class="row" style="gap:10px;padding:10px 12px;border:1px solid rgba(222,193,132,.35);background:rgba(222,193,132,.07);border-radius:8px;max-width:600px">${ic('key', 'sm warnc')}<span class="col grow" style="gap:1px"><span>linear needs a sign-in in agentZ</span><span class="xs" style="color:var(--ph)">The agent needs it to use the server. You’ll finish it in your browser.</span></span>${maOutlined('Authenticate', { primary: true })}</div>`),
    },
    {
      key: 'C', name: 'B, and a system notification', from: 'B, with agentZ’s notifications (Attention states)',
      desc: 'As B, and agentZ also sends a notification (“linear needs a sign-in”) and marks the thread as waiting on you, as a permission does, since the agent can’t go on with that server until you act.',
      good: 'You find out even with agentZ in the background.', cost: 'A notification for something the agent may route around; marks a thread waiting that isn’t asking anything.',
      mock: () => maThread(`<div style="max-width:560px">I’ll start by listing this week’s issues.</div>${maTool('linear · list_issues', 'failed', 'agentZ’s sign-in to linear has ended')}<div class="row" style="gap:10px;padding:10px 12px;border:1px solid rgba(222,193,132,.35);background:rgba(222,193,132,.07);border-radius:8px;max-width:600px">${ic('key', 'sm warnc')}<span class="col grow" style="gap:1px"><span>linear needs a sign-in in agentZ</span><span class="xs" style="color:var(--ph)">The agent needs it to use the server.</span></span>${maOutlined('Authenticate', { primary: true })}</div><div class="toast" style="top:46px;right:16px"><div class="row g2">${ic('bell', 'sm mu')}<b class="b5">linear needs a sign-in</b></div><div class="sm mu" style="margin-top:3px">Triage this week’s Linear bugs is waiting on you.</div></div>`),
    },
  ],
});
