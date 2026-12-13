// Account sync, part 2: on the other machine (proton). A synced account's card, and the
// network exit any local account can pick, Antigravity's included.

const asSyncedTag = (source = 'This Mac') => asTag(`Synced from ${source}`, 'mu', 'refresh');
const asViaTag = (source = 'This Mac') => asTag(`via ${source} IP`, 'ac', 'route');
const asSyncRow = (state, button = naBtn('Sync Now', { icon: 'refresh' }), { error = false } = {}) => `<div class="row" style="padding:8px 16px 8px 56px;gap:16px"><span class="col grow" style="gap:2px"><span>Synced from This Mac</span><span class="sm" style="color:var(--${error ? 'del' : 'mu'})">${state}</span></span>${button}</div>`;
const asExitDd = (value = 'This Mac', { open = false } = {}) => naDd(value, { icon: ic(value.startsWith('Direct') ? 'globe' : 'laptop', 'sm mu'), open });
const asExitMenu = (style, { current = 'This Mac', here = 'proton' } = {}) => `<div class="menu" style="${style};width:250px;padding:4px">
  <div class="it ${current.startsWith('Direct') ? 'hl' : ''}"><span style="width:14px;display:inline-grid;place-items:center">${current.startsWith('Direct') ? ic('check', 'xs') : ''}</span>${ic('globe', 'sm')}<span class="grow">Direct (${here})</span></div>
  <div class="it ${current === 'This Mac' ? 'hl' : ''}"><span style="width:14px;display:inline-grid;place-items:center">${current === 'This Mac' ? ic('check', 'xs') : ''}</span>${ic('laptop', 'sm')}<span class="grow">This Mac</span></div>
  <div class="it dis"><span style="width:14px"></span>${ic('server', 'sm')}<span class="grow">devbox1</span><span class="kb">Exit off</span></div>
  <div class="hr"></div><div class="lbl" style="padding:2px 8px 6px;line-height:1.4">Machines with Agent HTTPS Exit on in their Sharing.</div></div>`;
const asErrorNote = (text) => `<span class="xs" style="color:var(--ph);margin:2px 0 -6px">${text}</span>`;

// 3. A synced account on proton.
TOPICS.push({
  id: 'synced-card', section: 'On the other machine', title: 'A synced account’s card',
  size: 'wide', rec: 'C',
  ask: 'On proton, Settings › Agents › Claude Agent now shows dana@northwind.dev, synced from This Mac and sending its AI traffic out through This Mac. How does its card say so, show when it last synced or why it couldn’t, and offer Sync Now, the exit and Remove?',
  now: 'An account’s card shows its avatar, name, tags (Default), the plan, when its usage was read, ⋯, its limits, and “When a limit is reached”. Every account on a machine was logged in on that machine.',
  nowImg: 'img/now-account-card.png',
  options: [
    {
      key: 'A', name: 'Tags, and the rest in the ⋯ menu', from: 'the card’s Default tag and ⋯ menu',
      desc: 'Beside the name, “Synced from This Mac” and, while its traffic goes through This Mac, “via This Mac IP”. The detail line says “Max · synced 2m ago”, or in red why it couldn’t (“Couldn’t sync: This Mac isn’t reachable · last synced 3h ago”). The ⋯ menu has Sync Now, a check item “Route AI Traffic Through This Mac”, and Remove from proton… in place of Log Out. Its plan and email come from This Mac, since Claude’s long-lived login doesn’t report them.',
      good: 'The card keeps today’s shape.', cost: 'Sync Now and the exit are hidden in a menu.',
      mock: () => asWin(asAgentPage('claude', `${asCard('claude', { tags: `${asSyncedTag()}${asViaTag()}`, detail: 'Max · synced 2m ago', more: true, rows: [asAtLimit()] })}${asErrorNote('When it can’t sync:')}${asCard('claude', { tags: asSyncedTag(), detail: 'Couldn’t sync: This Mac isn’t reachable · last synced 3h ago', detailColor: 'del', ago: '', limits: false })}${asMenu([['Sync Now', { icon: 'refresh' }], ['Route AI Traffic Through This Mac', { check: true }], 'hr', ['Rename…'], ['Color', { sub: true }], ['Refresh Usage'], ['Open Usage Page'], 'hr', ['Remove from proton…']], 'top:226px;right:16px', 280)}`, { machine: 'proton' }), { h: 560 }),
    },
    {
      key: 'B', name: 'Tags, a Synced row with Sync Now, and a switch', from: 'the card’s “When a limit is reached” row; the spec’s toggle',
      desc: 'A’s tags. Under the limits, a row “Synced from This Mac · 2 minutes ago” with Sync Now, and a row “Route AI traffic through This Mac” with a switch. When it can’t sync, that row says why in red and keeps the last good login running until it runs out. The ⋯ menu’s Log Out becomes Remove from proton…, which deletes the synced login here; This Mac keeps its account.',
      good: 'Everything the spec asks for is on the card.', cost: 'A local account picks its exit with a dropdown (topic 4) and a synced one with a switch: two controls for one setting.',
      mock: () => asWin(asAgentPage('claude', `${asCard('claude', { tags: `${asSyncedTag()}${asViaTag()}`, rows: [asSyncRow('2 minutes ago'), naRow('Route AI traffic through This Mac', 'Claude’s requests leave from This Mac’s connection; git, npm and the rest go direct.', asSwitch(true), { pad: '8px 16px 8px 56px' }), asAtLimit()] })}${asErrorNote('When it can’t sync:')}${asCard('claude', { tags: asSyncedTag(), ago: '', limits: false, rows: [asSyncRow('Couldn’t sync: This Mac isn’t reachable · last synced 3h ago', naBtn('Try Again'), { error: true })] })}`, { machine: 'proton' }), { h: 660 }),
    },
    {
      key: 'C', name: 'B’s Synced row, and the same Network exit as every account', from: 'B, with topic 4’s row',
      desc: 'As B, but instead of a switch, the card has the Network exit row every account gets (topic 4), set to This Mac when you synced with the route switch on. One control for one setting, synced or not, and a synced account could exit through another machine too. The tags and Remove from proton… are B’s.',
      good: 'One way to choose an exit everywhere.', cost: 'Strays from the spec’s separate toggle; choosing “This Mac” in a dropdown is a click more than a switch.',
      mock: () => asWin(asAgentPage('claude', `${asCard('claude', { tags: `${asSyncedTag()}${asViaTag()}`, rows: [asSyncRow('2 minutes ago'), naRow('Network exit', 'Where Claude’s requests leave from. git, npm and the rest always go direct.', asExitDd(), { pad: '8px 16px 8px 56px' }), asAtLimit()] })}${asErrorNote('When it can’t sync:')}${asCard('claude', { tags: asSyncedTag(), ago: '', limits: false, rows: [asSyncRow('Couldn’t sync: This Mac isn’t reachable · last synced 3h ago', naBtn('Try Again'), { error: true })] })}`, { machine: 'proton' }), { h: 660 }),
    },
  ],
});

// 4. Network exit on any local account.
const asAgyCard = (rows, opts = {}) => asCard('agy', { detail: '', rows, ...opts });
TOPICS.push({
  id: 'network-exit', section: 'On the other machine', title: 'Network exit on any local account',
  size: 'wide', rec: 'A',
  ask: 'Antigravity is logged in on proton itself (its login never leaves a machine). You want its traffic, and its login, to leave from This Mac’s internet connection anyway. Where do you pick that, for this or any account logged in here?',
  now: 'Every agent connects to its vendor straight from the machine it runs on. The card’s one setting row is “When a limit is reached”, a dropdown.',
  nowImg: 'img/now-account-card.png',
  options: [
    {
      key: 'A', name: 'A Network exit row on the card', from: 'the card’s “When a limit is reached” row (Zed’s DropdownMenu)',
      desc: 'A row on every account’s card: “Network exit”, a dropdown with Direct (proton) and each of your machines whose Sharing has Agent HTTPS Exit on (others greyed, “Exit off”). Picking one adds the “via This Mac IP” tag. It applies to the agent, its login and its usage reads; the account’s threads restart on it.',
      good: 'Seen where the account is; the same row on synced accounts (topic 3 C).', cost: 'One more row on every card, though most stay Direct.',
      mock: () => asWin(asAgentPage('agy', `<div style="position:relative">${asAgyCard([naRow('Network exit', 'Where Antigravity’s requests leave from. git, npm and the rest always go direct.', asExitDd('This Mac', { open: true }), { pad: '8px 16px 8px 56px' }), asAtLimit()], { tags: asViaTag() })}${asExitMenu('top:178px;right:16px')}</div>`, { machine: 'proton' }), { h: 520 }),
    },
    {
      key: 'B', name: 'A Network Exit submenu in ⋯', from: 'the ⋯ menu’s Color submenu (Zed’s ContextMenu)',
      desc: 'The ⋯ menu gets “Network Exit ›”, a submenu of Direct (proton) and the machines with their exit on. The tag beside the name shows a choice other than Direct.',
      good: 'No new row on cards that stay Direct.', cost: 'Hidden until you look for it.',
      mock: () => asWin(asAgentPage('agy', `<div style="position:relative">${asAgyCard([asAtLimit()], { tags: asViaTag(), more: true })}${asMenu([['Rename…'], ['Use for New Threads'], ['Color', { sub: true }], ['Network Exit', { sub: true, hl: true }], 'hr', ['Refresh Usage'], ['Show in Finder'], 'hr', ['Log Out'], ['Remove Account…']], 'top:44px;right:-6px')}${asExitMenu('top:118px;right:232px')}</div>`, { machine: 'proton' }), { w: 900, h: 520 }),
    },
    {
      key: 'C', name: 'On the Environment tab, per account', from: 'the agent’s Environment tab (agent_env.rs), where an account’s variables are set',
      desc: 'The exit is part of what the agent runs with, like its environment variables, so it’s a row at the top of the Environment tab, for the account its Account menu picks. The card shows only the tag.',
      good: 'Next to the other things that change how the agent runs.', cost: 'Away from the card; easy to forget it’s set.',
      mock: () => asWin(`<div class="col" style="width:720px;padding:22px 32px 28px;gap:16px"><div class="row g2"><span class="glyph" style="width:28px;height:28px;font-size:14px">✦</span><div class="col grow" style="gap:1px"><span style="font-size:17px">Antigravity</span><span class="sm mu">proton · Installed</span></div>${naDd('proton', { icon: ic('server', 'sm mu') })}</div><div class="row" style="gap:18px;border-bottom:1px solid var(--b);font-size:13px">${['Account', 'Defaults', 'Models', 'Environment', 'Threads'].map((t, i) => `<span style="padding:0 0 8px;${i === 3 ? 'color:var(--t);border-bottom:2px solid var(--ac)' : 'color:var(--mu)'}">${t}</span>`).join('')}</div><div class="row g2"><span class="sm mu">Account</span>${naDd('Personal')}</div>${asSection('Network', [naRow('Network exit', 'Where Antigravity’s requests leave from. git, npm and the rest always go direct.', asExitDd())])}${asSection('Environment variables', [naRow('<span class="mono-font" style="font-size:12px">GOOGLE_CLOUD_PROJECT</span>', '', '<span class="sm mu">not set</span>')])}</div>`, { h: 470 }),
    },
  ],
});
