// Skills sharing, part 5: skills across your machines. Shared without the app, a machine's own
// skill made Shared, and two versions of one skill.

// 10. Shared while the app is closed.
TOPICS.push({
  id: 'shared-closed', section: 'Across your machines', title: 'Shared skills while the app is closed',
  size: 'wide', rec: 'B',
  ask: 'You add a skill to Shared on This Mac, then close agentZ. proton (a VPS on your tailnet) and devbox1 (SSH) only get it once the app connects to them again. A delegated task or a phone that starts a thread on proton meanwhile runs without it.',
  now: 'Shared lives in the app: its skills’ files in <code>shared-skills/</code> in the app’s data folder (a browser keeps them on the first machine it paired with). While connected, the app gives each machine that uses shared settings what’s new or changed, one request per skill (a skill by its revision), and notes what each was given. Machines never talk to each other except for account sync, whose target pulls the login from its source over the source’s network listener (TLS pinned to the source, a token per target) when the app is closed.',
  nowImg: 'img/now-skills-devbox.png',
  options: [
    {
      key: 'A', name: 'Pushed by the app only', from: 'today',
      desc: 'As now: the app gives each machine Shared’s changes whenever it’s connected to it.',
      good: 'Nothing new listens or runs; simplest.', cost: 'A machine the app hasn’t reached since a change runs without it, maybe for days.',
      mock: () => skDiagram(skFlow(skBox('laptop', 'agentZ app on This Mac', `${skPath('shared-skills/review')}`, { accent: true, w: 210 }), skArrow('while connected', { w: 130 }), skBox('server', 'proton', 'gets it next time the app connects', { w: 210 }), skArrow('app closed: nothing', { color: 'del', dashed: true, w: 130 }), skBox('server', 'devbox1', 'over SSH', { w: 150 })), { h: 170 }),
    },
    {
      key: 'B', name: 'This Mac’s server keeps Shared; the others pull it', from: 'account sync’s pull (design/account-sync topic 8 A)',
      desc: 'Shared moves from the app to one machine’s server, This Mac’s (where it was made). The app edits it there. Other servers that use shared settings ask that server for what’s new over its network listener, as account sync’s targets do (TLS pinned to This Mac, a token per machine that the app hands out, as it does a sync target’s): when they start, every 15 minutes, and before a thread starts if they haven’t lately. With the app open, it still pushes at once.',
      good: 'Machines stay current with the app closed; reuses the link and tokens account sync made.', cost: 'Needs This Mac’s network access on (this network or Tailscale) and This Mac awake; a machine reached only over SSH still waits for the app. Moving Shared out of the app is a migration of its settings.',
      mock: () => skDiagram(`${skFlow(skBox('server', 'This Mac’s server', `keeps Shared<br>${skPath('shared-skills/review')}`, { accent: true, w: 210 }), skArrow('proton asks: anything new?', { back: true, w: 170 }), skBox('server', 'proton', 'Tailscale · every 15 min, on start, before a thread', { w: 240 }))}${skFlow(skBox('laptop', 'agentZ app', 'edits Shared on This Mac’s server; pushes at once while open', { w: 210 }), skArrow('SSH only: when the app connects', { dashed: true, w: 170 }), skBox('server', 'devbox1', 'over SSH', { w: 240 }))}`, { h: 240 }),
    },
    {
      key: 'C', name: 'Every server keeps Shared and passes it on', from: 'new',
      desc: 'Each server keeps a copy of Shared with its revisions. Any machine that learns of a newer skill passes it to the machines it can reach; the newest revision of a skill wins.',
      good: 'No single machine has to be awake.', cost: 'Two machines changed while apart conflict (newest wins quietly); much harder to build, test and explain.',
      mock: () => skDiagram(skFlow(skBox('laptop', 'This Mac', 'Shared r7', { w: 160 }), skArrow('newer passes on', { w: 120 }), skBox('server', 'proton', 'Shared r7', { w: 160 }), skArrow('newer passes on', { w: 120 }), skBox('server', 'devbox1', 'Shared r6 → r7', { w: 160 })), { h: 170 }),
    },
    {
      key: 'D', name: 'Shared is a git repo you choose', from: 'topic 8 A’s GitHub source',
      desc: 'Settings › Skills on Shared takes a repo (a private GitHub repo of yours). Shared’s skills are the skills in it; every server that uses shared settings pulls it on a timer with its own git login; the app commits and pushes your changes.',
      good: 'Nothing new listening; history and rollback come with git; works with the app and This Mac off.', cost: 'Needs a repo and a git login on every machine; edits round-trip through GitHub.',
      mock: () => skDiagram(skFlow(skBox('laptop', 'agentZ app', 'commits and pushes Shared’s changes', { w: 200 }), skArrow('git push', { w: 90 }), skBox('github', 'you/agent-skills', 'private repo', { accent: true, w: 170 }), skArrow('git pull, every 15 min', { back: true, w: 150 }), skBox('server', 'proton · devbox1', 'each with its own git login', { w: 200 })), { h: 170 }),
    },
  ],
});

// 11. A machine's own skill, made Shared.
TOPICS.push({
  id: 'promote', section: 'Across your machines', title: 'A machine’s own skill, given to every machine',
  size: 'wide', rec: 'A',
  ask: 'devbox1 has <code>deploy-proton</code>, added there. You want every machine to have it.',
  now: 'A machine’s own skills stay on it. To give one to every machine you’d download its folder and Add from Folder… on Shared. Shared’s Add from Folder… reads a folder on this Mac (in a browser, the browser’s folder picker).',
  nowImg: 'img/now-skills-devbox.png',
  options: [
    {
      key: 'A', name: '“Move to Shared” in the row’s menu', from: 'new (Settings rows’ ⋯ menus)',
      desc: 'A machine’s own skill gets a ⋯ with <b>Move to Shared</b>: the app reads its files from that machine (as Shared’s skills are read today), adds it to Shared, and the machine’s copy becomes the one Shared gives it (tagged Shared). Every other machine that uses shared settings gets it.',
      good: 'One click; afterwards there’s one copy to edit, on Shared.', cost: 'On that machine it can’t be deleted or changed any more but on Shared.',
      mock: () => skSheet(`${skCard([skRow('Use shared settings', '1 shared skill.', skSwitch(true)), skSkillRow('deploy-proton', { controls: `${skDd('Every account')}${skOpen()}<span class="ibtn on">${ic('dots', 'sm')}</span>` }), skSkillRow('review', { tags: skTag('Shared'), controls: `${skDd('Every account')}${skOpen()}` })])}`, { actions: `${SK_MACHINE('devbox1')}${SK_ADD()}`, h: 560, over: skMenu([['Move to Shared', { icon: 'layers', hl: true }], ['Copy to This Mac', { icon: 'laptop' }], 'hr', ['Delete…', { icon: 'trash', danger: true }]], 'top:248px;right:96px', 210) }),
    },
    {
      key: 'B', name: 'Copy to other machines, one by one', from: 'new',
      desc: 'The ⋯ menu offers <b>Copy to</b> with each other machine; the copy is that machine’s own, separate from devbox1’s. Shared isn’t involved.',
      good: 'Fine control; no Shared needed.', cost: 'Copies drift apart; a machine added later doesn’t get it.',
      mock: () => skSheet(`${skCard([skSkillRow('deploy-proton', { controls: `${skDd('Every account')}${skOpen()}<span class="ibtn on">${ic('dots', 'sm')}</span>` })])}`, { actions: `${SK_MACHINE('devbox1')}${SK_ADD()}`, h: 420, over: `${skMenu([['Copy to', { icon: 'copy', sub: true, hl: true }], 'hr', ['Delete…', { icon: 'trash', danger: true }]], 'top:150px;right:96px', 180)}${skMenu([['This Mac', { icon: 'laptop' }], ['proton', { icon: 'server' }], ['studio', { icon: 'monitor', dis: true, kb: 'switched off' }]], 'top:150px;right:280px', 200)}` }),
    },
    {
      key: 'C', name: 'A “Shared” switch on every row', from: 'new (Sharing’s switches)',
      desc: 'Each of a machine’s skills has a switch “On every machine”. On makes it Shared’s; off makes it this machine’s own again (the other machines lose it).',
      good: 'Visible and reversible at a glance.', cost: 'A switch on every row of every machine, mostly off; turning it off on one machine removes it from all.',
      mock: () => skSheet(`${skCard([skSkillRow('deploy-proton', { controls: `<span class="sm mu">On every machine</span>${skSwitch(false)}${skOpen()}` }), skSkillRow('review', { controls: `<span class="sm mu">On every machine</span>${skSwitch(true)}${skOpen()}` })])}`, { actions: `${SK_MACHINE('devbox1')}${SK_ADD()}`, h: 420 }),
    },
  ],
});

// 12. One name, two versions.
TOPICS.push({
  id: 'conflicts', section: 'Across your machines', title: 'When Shared and a machine both have a skill of one name',
  size: 'wide', rec: 'B',
  ask: 'devbox1 has its own <code>review</code>, tuned for its Rust repos. You add a different <code>review</code> to Shared. What happens on devbox1?',
  now: 'Shared’s replaces the machine’s skill of the same name, quietly (“what’s new or changed replaces the machine’s of its name”), and the row is then tagged Shared. The agents’ own skills work the other way: an agent that has a skill of a name keeps its own, and agentZ’s row says so.',
  nowImg: 'img/now-skills-shared.png',
  options: [
    {
      key: 'A', name: 'Shared’s replaces it', from: 'today',
      desc: 'As now: devbox1’s own <code>review</code> is replaced by Shared’s.',
      good: 'One rule, simple; every machine runs the same review.', cost: 'devbox1’s own version is gone without a word.',
      mock: () => skDiagram(skFlow(skBox('layers', 'Shared', `${skPath('review')} r7`, { accent: true, w: 170 }), skArrow('replaces', { color: 'del', w: 100 }), skBox('server', 'devbox1', `${skPath('review')} (its own) → Shared’s`, { w: 230 })), { h: 150, caption: '<span class="delc">devbox1’s own review is deleted.</span>' }),
    },
    {
      key: 'B', name: 'Ask once, with a comparison', from: 'new',
      desc: 'Before replacing it, the app asks on Shared’s page: “devbox1 has its own review, different from Shared’s.” with Compare (the two <code>SKILL.md</code>s side by side), <b>Keep devbox1’s</b> (it stays devbox1’s own; Shared’s isn’t given there) and <b>Use Shared’s</b>.',
      good: 'Nothing lost without you knowing; the choice is remembered per machine.', cost: 'A question to answer for each machine that differs; Shared then isn’t the same everywhere.',
      mock: () => skSheet(`${skCard([skRow(`${ic('warn', 'sm warnc')}<span>devbox1 has its own review, different from Shared’s</span>`, 'Shared’s would replace it there.', `${skBtn('Compare', { sm: true })}${skBtn('Keep devbox1’s', { sm: true })}${skBtn('Use Shared’s', { sm: true, primary: true })}`), skSkillRow('review', { reach: '', controls: `<span class="ibtn">${ic('trash', 'sm')}</span>${skOpen()}` })])}`, { actions: `${SK_MACHINE('Shared')}${SK_ADD()}`, h: 460 }),
    },
    {
      key: 'C', name: 'The machine’s own wins, as an agent’s own does', from: 'agentZ’s own skip rule for agents’ skills',
      desc: 'Shared never replaces a machine’s own skill of the same name: devbox1 keeps its own, and Shared’s row says “devbox1 keeps its own skill named review.”, as agentZ’s rows say an agent keeps its own.',
      good: 'Same rule as the agents’ own skills; nothing ever lost.', cost: 'A stale copy on a machine wins over the Shared one you meant to roll out, until you delete it there.',
      mock: () => skSheet(`${skCard([skSkillRow('review', { reach: '', warn: 'devbox1 keeps its own skill named review.', controls: `<span class="ibtn">${ic('trash', 'sm')}</span>${skOpen()}` })])}`, { actions: `${SK_MACHINE('Shared')}${SK_ADD()}`, h: 400 }),
    },
  ],
});
