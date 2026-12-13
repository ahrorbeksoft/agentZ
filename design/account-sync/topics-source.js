// Account sync, part 1: on the machine where the account is logged in (This Mac), choosing
// the machines it syncs to, and making Claude's long-lived login for them.

const asClaudeLines = (tags = '', detail = 'Max') => asLines([
  { name: AS_PEOPLE.claude.name, hue: AS_PEOPLE.claude.hue, tags: `${asTag('Default', 'ac')}${tags}`, detail },
  { name: 'dana@studio.dev', hue: 330, detail: 'Pro', s: '88%', wk: '71%' },
]);

// 1. Choosing the machines an account syncs to.
TOPICS.push({
  id: 'sync-to', section: 'Syncing an account', title: 'Sync to machines, on a local account',
  size: 'wide', rec: 'B',
  ask: 'Your Claude account is logged in on This Mac. You want it on proton (a VPS on your tailnet) too, without logging in there. Where do you turn that on, and how do you pick proton and its “Route AI traffic through This Mac” switch?',
  now: 'Each machine’s accounts are its own: Settings › Agents › Claude Agent shows the picked machine’s accounts, and an account is logged in on the machine it runs on. Its ⋯ menu has Rename…, Use for New Threads, Color, Refresh Usage, Open Usage Page, Show in Finder, Log Out and Remove Account…. With two or more accounts, the page lists them as lines and a line opens the full card in a dialog.',
  nowImg: 'img/now-account-menu.png',
  issues: ['A machine without a browser (a VPS) can’t easily finish Claude’s or Codex’s browser login.', 'Logging in again on every machine makes several logins to keep for one account.'],
  options: [
    {
      key: 'A', name: '“Sync to Machines…” in the ⋯ menu', from: 'the card’s ⋯ menu (Zed’s ContextMenu) opening a popover (Zed’s PopoverMenu), as the spec says',
      desc: 'A new item in the account’s ⋯ menu, after Show in Finder. It opens a popover beside the menu: your other machines, each with a checkbox, and under a checked one the switch “Route AI traffic through This Mac”. A machine that’s switched off or not connected is greyed. The card’s detail line then says “Max · Synced to proton”, and its line in the list gets a small synced mark. Antigravity accounts have no such item (their login never leaves the machine).',
      good: 'Nothing new on the card until you use it; follows the spec word for word.', cost: 'Which machines it syncs to is only seen by opening the menu, or from the short detail line.',
      mock: () => asDim(asAgentPage('claude', asClaudeLines(asTag('proton', 'mu', 'refresh'))), `<div style="position:relative">${asCardDialog(asCard('claude', { tags: asTag('Default', 'ac'), detail: 'Max · Synced to proton', more: true, rows: [asAtLimit()] }))}${asMenu([['Rename…'], ['Use for New Threads'], ['Color', { sub: true }], 'hr', ['Refresh Usage', { kb: 'read 2m ago' }], ['Open Usage Page'], ['Show in Finder'], ['Sync to Machines…', { hl: true }], 'hr', ['Log Out'], ['Remove Account…']], 'top:44px;left:578px')}<div class="pop" style="top:196px;left:814px;width:320px;padding:4px 0;z-index:21"><div class="sm mu" style="padding:6px 12px 4px">Sync this account to</div>${asTargetRows({ compact: false })}</div></div>`, { w: 1160, h: 600, at: 'top:150px;left:24px' }),
    },
    {
      key: 'B', name: 'A “Synced to” row on the card, with the picker as its dropdown', from: 'the card’s “When a limit is reached” row (Zed’s DropdownMenu)',
      desc: 'A row on the card under the limits, beside “When a limit is reached”: “Synced to” with a button naming the machines (“proton” or “Not synced”). It drops down the same picker as A: a checkbox per machine and the route switch under each checked one. In the list of accounts, a synced account’s line carries a small “proton” tag. Antigravity’s card has no such row.',
      good: 'Where it syncs is always in sight on the card, in one row; the picker is the spec’s.', cost: 'One more row on every Claude, Codex, Devin and key account, even ones you never sync.',
      mock: () => asDim(asAgentPage('claude', asClaudeLines(asTag('proton', 'mu', 'refresh'))), `<div style="position:relative">${asCardDialog(asCard('claude', { tags: asTag('Default', 'ac'), rows: [naRow('Synced to', '', naDd('proton', { open: true }), { pad: '8px 16px 8px 56px' }), asAtLimit()] }))}<div class="pop" style="top:205px;right:16px;width:340px;padding:4px 0;z-index:21">${asTargetRows({})}</div></div>`, { w: 760, h: 640, at: 'top:90px;left:80px' }),
    },
    {
      key: 'C', name: 'A Machines section in the card, a switch per machine', from: 'Settings rows with switches, as Sharing’s (t3code’s Sharing & access)',
      desc: 'The card lists every other machine as its own row with a switch: on syncs the account there. Under an on machine, an indented row “Route AI traffic through This Mac” with its own switch, and when it last synced. Nothing to open.',
      good: 'Everything visible and one click away.', cost: 'The card grows by a row per machine (three machines: four or five rows); on the list of accounts it’s only in the card’s dialog.',
      mock: () => asDim(asAgentPage('claude', asClaudeLines(asTag('proton', 'mu', 'refresh'))), asCardDialog(asCard('claude', { tags: asTag('Default', 'ac'), rows: [
        `<div class="sm mu" style="padding:10px 16px 0">Sync to other machines</div>${naRow(`<span class="row g15">${ic('server', 'sm mu')}proton</span>`, 'Tailscale · synced 2m ago', asSwitch(true), { pad: '6px 16px' })}${naRow('<span class="sm">Route AI traffic through This Mac</span>', '', asSwitch(true), { pad: '0 16px 8px 40px' })}${naRow(`<span class="row g15">${ic('server', 'sm mu')}devbox1</span>`, 'SSH', asSwitch(false), { pad: '6px 16px' })}${naRow(`<span class="row g15">${ic('monitor', 'sm mu')}studio</span>`, 'Switched off', asSwitch(false), { pad: '6px 16px 10px', dim: true })}`,
        asAtLimit()] })), { w: 760, h: 620 }),
    },
  ],
});

// 2. Claude's long-lived login, made with `claude setup-token`.
const asSetupLines = (done) => [
  `${C('mu', '$')} claude setup-token`,
  '',
  `${B('✻ Welcome to Claude Code')}`,
  '',
  'Opening claude.ai in your browser to authorize a long-lived token…',
  `${C('ph', 'If the browser didn’t open, visit:')}`,
  `${C('tb', 'https://claude.ai/oauth/authorize?code=true&client_id=9d1c…')}`,
  ...(done ? ['', `${C('tg', '✓')} Long-lived authentication token created (valid for 1 year).`, `${C('ph', 'sk-ant-oat01-••••••••••••••••••••••••••')}`] : ['', 'Paste code here if prompted > <span class="cursor"></span>']),
];
const asNeedsToken = (button) => `<div class="row" style="gap:10px;padding:10px 12px;margin:6px 12px 10px;border-radius:6px;background:rgba(222,193,132,.08);border:1px solid rgba(222,193,132,.3)">${ic('key', 'sm warnc')}<span class="col grow" style="gap:2px"><span class="sm">Claude needs a long-lived login to run on other machines</span><span class="xs" style="color:var(--ph)">Made once with Claude’s own <code>claude setup-token</code>; this account here stays as it is.</span></span>${button}</div>`;
TOPICS.push({
  id: 'setup-token', section: 'Syncing an account', title: 'Claude’s long-lived login (setup-token)',
  size: 'wide', rec: 'A',
  ask: 'A Claude account syncs as the long-lived login <code>claude setup-token</code> makes (a year long; the account’s usual login is never copied). The first time you sync a Claude account, it has none yet. How does agentZ run <code>setup-token</code>, which opens claude.ai in a browser and prints the token at the end?',
  now: 'agentZ has two ways to show a login. A <b>terminal login</b> (Antigravity’s Google login, <code>agy acp --login</code>) runs in a small terminal under the login buttons, with a row under it to open the link it prints. A <b>browser login</b> shows “Continue in your browser” with Copy Link and “Open &lt;host&gt;”, a code in boxes when there is one, and Cancel. The image is Add Account’s first step, where each of Claude’s logins “Runs Claude Agent’s login in a terminal where it runs” (rendered with stand-in method names). The terminal output in A’s mock is approximate: <code>setup-token</code> wasn’t run, since it makes a real token.',
  nowImg: 'img/now-add-account.png',
  options: [
    {
      key: 'A', name: 'In a login terminal, read back by agentZ', from: 'today’s terminal logins (t3code’s codeLogin)',
      desc: 'It starts by itself: the first time you check a machine for a Claude account with no long-lived login, agentZ runs <code>claude setup-token</code> in the account’s own folder, in a login terminal in the account’s dialog. Claude opens claude.ai in your browser (or the row under the terminal opens the link), and you approve it there. That one click is Claude’s and can’t be skipped. When Claude prints the token, agentZ keeps it in the account’s folder (readable only by you), closes the terminal, and the sync goes on. The same token then serves every machine you sync the account to, so it’s made once a year, not once per machine. Cancel stops it and leaves the machine unchecked.',
      good: 'You see exactly what Claude says, prompts included; nothing to type over.', cost: 'A terminal in a settings dialog; the token is read from Claude’s output.',
      mock: () => asDim(asAgentPage('claude', asClaudeLines()), `<div class="pop" style="position:relative;width:600px;padding:0">${asCard('claude', { tags: asTag('Default', 'ac'), limits: false })}<div style="border-top:1px solid var(--b);padding:12px 16px;display:flex;flex-direction:column;gap:8px"><span class="sm">Making a long-lived login for proton…</span>${asTerm(asSetupLines(false), { h: 190 })}<div class="row" style="gap:8px">${ic('globe', 'xs mu')}<span class="sm mu grow">claude.ai/oauth/authorize…</span>${naBtn('Copy Link', { icon: 'copy' })}${naBtn('Open claude.ai', { icon: 'ext' })}</div><div class="row" style="justify-content:flex-end">${naBtn('Cancel')}</div></div></div>`, { w: 760, h: 560 }),
    },
    {
      key: 'B', name: 'As a browser login, no terminal', from: 'today’s browser login panel (the login round)',
      desc: 'The same command, run out of sight. The dialog shows today’s browser login: “Continue in your browser” with Copy Link and Open claude.ai, and a field for the code claude.ai shows if Claude asks for one. agentZ answers Claude’s prompts and reads the token itself, then says “Long-lived login made” and syncs.',
      good: 'Looks like every other login in agentZ.', cost: 'agentZ must understand Claude’s prompts; if a new Claude version words them differently, it fails with nothing on screen to explain why.',
      mock: () => asDim(asAgentPage('claude', asClaudeLines()), `<div class="pop" style="position:relative;width:600px;padding:0">${asCard('claude', { tags: asTag('Default', 'ac'), limits: false })}<div class="col" style="border-top:1px solid var(--b);padding:16px;gap:12px"><span class="row g2">${ic('globe', 'sm mu')}<span>Continue in your browser</span></span><span class="sm mu">Authorize a long-lived login for dana@northwind.dev on claude.ai. If it shows a code, paste it here.</span>${naField('', { placeholder: 'Code from claude.ai', focus: true, mono: true })}<div class="row g2">${naBtn('Copy Link', { icon: 'copy' })}${naBtn('Open claude.ai', { icon: 'ext' })}<span class="grow"></span>${naBtn('Cancel')}${naBtn('Continue', { primary: true })}</div></div></div>`, { w: 760, h: 520 }),
    },
    {
      key: 'C', name: 'Paste a token you made', from: 'today’s key login form',
      desc: 'The note in the picker says to run <code>claude setup-token</code> in any terminal and paste what it prints into a masked field, as an API key is entered today. agentZ checks it with <code>claude auth status</code> before syncing.',
      good: 'agentZ runs nothing for you; simplest to build.', cost: 'You run a command and copy a secret by hand each year.',
      mock: () => asDim(asAgentPage('claude', asClaudeLines()), `<div style="position:relative">${asCardDialog(asCard('claude', { tags: asTag('Default', 'ac'), rows: [naRow('Synced to', '', naDd('proton', { open: true }), { pad: '8px 16px 8px 56px' })] }))}<div class="pop" style="top:162px;right:16px;width:420px;padding:4px 0;z-index:21">${asTargetRows({})}${asNeedsToken('')}<div class="col" style="gap:6px;padding:0 12px 12px"><span class="xs" style="color:var(--ph)">Run <code>claude setup-token</code> in a terminal, then paste the token it prints.</span>${naField('sk-ant-oat01-••••••••••••', { mono: true, focus: true })}<div class="row" style="justify-content:flex-end">${naBtn('Save', { primary: true })}</div></div></div></div>`, { w: 760, h: 740, at: 'top:40px;left:80px' }),
    },
  ],
});
