// Skills sharing, part 1: the skills your agents already have in their own folders, and the
// ones they make in agentZ threads.

const SK_FOUND = [
  { name: 'design-board', where: ['claude', 'codex'], path: '~/.claude/skills · ~/.codex/skills', real: '~/code/skills/design-board' },
  { name: 'frontend-design', where: ['claude', 'codex'], path: '~/.claude/skills · ~/.codex/skills', real: '~/code/skills/frontend-design', have: true },
  { name: 'prune-tests', where: ['claude'], path: '~/.claude/skills', real: '~/code/skills/prune-tests' },
  { name: 'find-skills', where: ['codex', 'devin', 'grok', 'qoder'], path: '~/.agents/skills' },
  { name: 'pdf', where: ['claude'], path: 'Claude Agent on Work · made in a thread' },
];
const skFoundRow = (found, control) => skRow(
  `<span>${found.name}</span>`,
  SK_SKILLS[found.name],
  control,
  { after: `<span class="row g2" style="margin-top:2px">${skGlyphs(found.where, { size: 14 })}${skPath(found.path)}${found.real ? `${skPath('→', 'ac')}${skPath(found.real)}` : ''}</span>` },
);
const skFoundSection = (control, { right = skDd('All agents') } = {}) => `${skLead('Found in your agents', right)}${skNote('Skills in your agents’ own folders, which only those agents load. Adding one copies it into agentZ’s skills, so every agent and account gets it; their own copy stays as it is.')}${skCard(SK_FOUND.map((found) => skFoundRow(found, control(found))))}`;

// 1. The agents' own skills.
TOPICS.push({
  id: 'own-skills', section: 'Skills your agents already have', title: 'Agents’ own skills: bring them in, or show them',
  size: 'wide', rec: 'AB',
  ask: 'You made <code>design-board</code> and <code>prune-tests</code> for Claude Code, so they sit in <code>~/.claude/skills</code> (many people keep such skills in a folder of their own, say <code>~/code/skills</code>, and link them into <code>~/.claude/skills</code> and <code>~/.codex/skills</code>). In agentZ threads Claude Agent runs on agentZ’s accounts, whose home isn’t <code>~/.claude</code>, so it doesn’t see them, and Codex, Devin and Qoder never did. How do they reach every agent in agentZ?',
  now: 'Settings › Skills lists only agentZ’s own skills (<code>skills/</code> in the machine’s data folder). The agents’ own folders (<code>~/.claude/skills</code>, <code>~/.codex/skills</code>, <code>~/.config/devin/skills</code>, <code>~/.grok/skills</code>, <code>~/.qoder/skills</code>, <code>~/.gemini/config/skills</code>) reach only the CLIs run outside agentZ, since each account has its own home. <code>~/.agents/skills</code> is read by Codex, Devin, Grok and Qoder whatever their home, but not by Claude or Antigravity. agentZ reads those folders only to skip its own skill where an agent has one of the same name, and never writes into them.',
  nowImg: 'img/now-skills-mac.png',
  issues: ['A skill made for Claude Code reaches no agentZ thread, Claude’s included.', 'Add from Folder… takes one folder at a time and copies it, so a skill edited where it lives goes stale in agentZ.'],
  options: [
    {
      key: 'A', name: '“Found in your agents”, each with Add', from: 't3code’s “Found in your agents” (Settings › Tools, for MCP servers)',
      desc: 'Under agentZ’s skills, a section lists the skills found in the agents’ own folders, <code>~/.agents/skills</code>, and each account’s own skills folder, with the agents that load each and where it is (a linked skill shows the folder it really lives in). <b>Add to agentZ</b> copies it into agentZ’s skills; the agent’s own copy stays, so that agent goes on loading its own and the others get agentZ’s. One agentZ already has says “Already in agentZ”, or “Differs from agentZ’s” with Replace…. A filter picks one agent, as t3code’s “Show servers from”.',
      good: 'Nothing changes until you click; the agents’ folders are only read, as the rule wants.', cost: 'A copy: editing the skill where it lives doesn’t reach agentZ’s copy (Replace… brings it again). The section is long once several agents have many skills.',
      mock: () => skSheet(`${skLead('agentZ’s skills')}${skCard(skTodayRows().slice(1))}${skFoundSection((found) => (found.have ? skTag('Already in agentZ') : skBtn('Add to agentZ', { icon: 'plus', sm: true })))}`, { h: 860 }),
    },
    {
      key: 'B', name: 'Add a skills folder: every skill in it, linked', from: 'new (the skills CLI’s link mode; Zed loads ~/.agents/skills as one folder)',
      desc: 'Add Skill gets <b>Add a Skills Folder…</b>: pick <code>~/code/skills</code> (or <code>~/.claude/skills</code>) and every skill in it, now and later, is one of agentZ’s, linked, not copied: <code>skills/design-board</code> is a link to the folder. Edits where it lives reach every agent at once. The folder shows as a row on top with how many skills it gives and Remove; its skills are tagged with it and have no Delete (remove them where they live).',
      good: 'One click for a whole folder you already keep, maybe in git; nothing goes stale.', cost: 'agentZ’s skills then depend on a folder outside agentZ: deleting there deletes them everywhere. A folder on This Mac doesn’t exist on devbox1 (Shared can copy it there, topic 10).',
      mock: () => skSheet(`${skCard([skRow(`${ic('folder', 'sm mu')}<span class="mono-font" style="font-size:13px">~/code/skills</span>${skTag('Folder')}`, '3 skills, linked: edits there reach every agent.', `${skBtn('Show in Finder', { sm: true })}<span class="ibtn">${ic('x', 'sm')}</span>`)])}${skCard([
        skSkillRow('design-board', { tags: skTag('~/code/skills', 'mu', 'link'), controls: `${skDd('Every account')}${skOpen()}` }),
        skSkillRow('frontend-design', { tags: skTag('~/code/skills', 'mu', 'link'), warn: 'Claude Agent has its own skill named frontend-design, so it keeps that one.', controls: `${skDd('Every account')}${skOpen()}` }),
        skSkillRow('prune-tests', { tags: skTag('~/code/skills', 'mu', 'link'), controls: `${skDd('Every account')}${skOpen()}` }),
        skSkillRow('review'),
      ])}`, { h: 700, actions: `${SK_MACHINE()}<span style="position:relative">${SK_ADD()}${skMenu([['Add from Folder…', { icon: 'folder' }], ['Add a Skills Folder…', { icon: 'link', hl: true }], ['Create a Skill', { icon: 'plus' }]], 'top:22px;right:0', 220)}</span>` }),
    },
    {
      key: 'C', name: 'Import once: one dialog, all at once', from: 'Antigravity’s one-time import from Claude Code; Droid’s “Import from Claude”',
      desc: 'Add Skill gets <b>Import from Agents…</b>: a dialog lists every skill found, grouped by the agent whose folder it’s in, each with a checkbox (those agentZ has already are greyed). Import copies the checked ones in. Nothing is shown afterwards; run it again for new ones.',
      good: 'Fast for a first setup; the page stays as it is.', cost: 'A skill added to an agent later goes unnoticed until you think to import again; copies go stale like A’s.',
      mock: () => skSheet(`${skCard(skTodayRows())}`, { h: 640, over: skOver(skDialog('Import skills from your agents', `<div class="col" style="gap:2px;max-height:330px">${[['lbl', 'Claude Agent · ~/.claude/skills'], ['design-board', true], ['prune-tests', true], ['frontend-design', false, true], ['lbl', 'Codex, Devin, Grok, Qoder · ~/.agents/skills'], ['find-skills', true], ['lbl', 'Claude Agent on Work · its own folder'], ['pdf', false]].map(([name, on, dis]) => (name === 'lbl' ? `<div class="xs mu" style="padding:8px 0 3px">${on}</div>` : `<div class="row g2" style="height:28px;${dis ? 'opacity:.5' : ''}">${skCheck(on, dis)}<span>${name}</span>${dis ? skTag('Already in agentZ') : ''}<span class="sm ph trunc grow">${SK_SKILLS[name]}</span></div>`)).join('')}</div>`, { sub: 'Copies the checked skills into agentZ’s, for every agent and account. Your agents keep theirs.', buttons: `${skBtn('Cancel')}${skBtn('Import 3 Skills', { primary: true })}` })) }),
    },
    {
      key: 'D', name: 'Show them, read-only', from: 't3code (lists each provider’s own skills, with switches)',
      desc: 'The page shows the agents’ own skills under agentZ’s, with the agents that load each, read-only: no Add. To give one to every agent you still Add from Folder…. Optionally a switch per skill keeps it off agentZ threads, as t3code’s switches do.',
      good: 'You see everything an agent loads in one place; nothing to keep in sync.', cost: 'Doesn’t solve the gap: a Claude skill still reaches no other agent, nor Claude on agentZ’s accounts.',
      mock: () => skSheet(`${skCard(skTodayRows().slice(1))}${skLead('Your agents’ own skills')}${skNote('Loaded only by the agents shown, from their own folders. agentZ doesn’t change them.')}${skCard(SK_FOUND.slice(0, 4).map((found) => skFoundRow(found, '')))}`, { h: 760 }),
    },
    {
      key: 'E', name: 'Move it into agentZ, leaving a link', from: 'new',
      desc: '<b>Move to agentZ</b> on a found skill moves its folder into agentZ’s skills and leaves a link in the agent’s folder, so the CLI outside agentZ keeps it and every agent in agentZ gets it, one copy for both.',
      good: 'One copy, nothing stale, the CLI keeps working.', cost: '<b>Breaks the rule</b>: agentZ writes into <code>~/.claude/skills</code>, the agent’s own home. Uninstalling agentZ leaves dead links there.',
      mock: () => skSheet(`${skCard(skTodayRows().slice(1))}`, { h: 560, over: skOver(skDialog('Move “prune-tests” into agentZ?', `${skTree([[0, '~/.claude/skills/'], [1, 'prune-tests', { link: '~/Library/Application Support/agentZ/skills/prune-tests', note: 'after' }]], { w: 560 })}`, { sub: 'Its folder moves into agentZ’s skills, and a link takes its place, so Claude Code outside agentZ keeps loading it.', buttons: `${skBtn('Cancel')}${skBtn('Move', { primary: true })}` })) }),
    },
  ],
});

// 2. Skills an agent makes in an agentZ thread.
TOPICS.push({
  id: 'made-in-threads', section: 'Skills your agents already have', title: 'Skills an agent makes in a thread',
  size: 'wide', rec: 'B',
  ask: 'In a Claude Agent thread on your Work account you ask “make this a skill”. Claude writes it where its home says, <code>accounts/claude-acp/1/skills/pdf</code>, so only Claude on Work ever loads it: not Side, not Codex, not devbox1.',
  now: 'An agent’s own skill tools write into its home, which in agentZ is the account’s folder. agentZ links its skills into that folder too but never lists what else is there, so such a skill is invisible in Settings and reaches one account.',
  options: [
    {
      key: 'A', name: 'Found in your agents shows them', from: 'topic 1 A',
      desc: 'Each account’s own skills folder is one of the places “Found in your agents” reads, so the new <code>pdf</code> shows there as “Claude Agent on Work · made in a thread”, with Add to agentZ.',
      good: 'Nothing new to build beyond topic 1 A.', cost: 'You have to notice it on the Skills page.',
      mock: () => skPiece(`${skFoundSection((found) => (found.have ? skTag('Already in agentZ') : skBtn('Add to agentZ', { icon: 'plus', sm: true })))}`, { w: 760 }),
    },
    {
      key: 'B', name: 'A’s list, and agentZ offers it in the thread', from: 'new (as the thread shows a changed file)',
      desc: 'As A, and when a turn leaves a new skill in the account’s folder, the thread says so under the turn: “Claude made the skill pdf, which only Claude Agent on Work loads.” with <b>Add to agentZ</b> (every agent and account) and Dismiss.',
      good: 'You decide right where it happened.', cost: 'The server watches every account’s skills folder after each turn; one more kind of notice in threads.',
      mock: () => `<div class="m" style="width:760px;height:250px;padding:18px 22px"><div class="col" style="gap:12px"><div class="sm mu">Claude Agent · Work</div><div style="line-height:1.5">Done. I saved the steps as a skill named <code style="font-size:12px">pdf</code>, so I’ll use them next time you ask for a PDF.</div><div class="card row g3" style="padding:10px 12px">${ic('book', 'sm mu')}<span class="col grow" style="gap:2px"><span>Claude made the skill pdf</span><span class="sm mu">Only Claude Agent on Work loads it. Add it to agentZ’s skills for every agent and account.</span></span>${skBtn('Dismiss', { ghost: true, sm: true })}${skBtn('Add to agentZ', { sm: true, icon: 'plus' })}</div></div></div>`,
    },
    {
      key: 'C', name: 'agentZ’s instructions tell agents where to make skills', from: 'new (agentZ already sends its instructions with prompts)',
      desc: 'agentZ’s instructions (sent with a thread’s prompts) tell the agent to make a skill with agentZ’s <code>skill_create</code> tool on its <code>agentz</code> MCP server, which writes it into agentZ’s skills, so it reaches every agent at once.',
      good: 'No step afterwards; works for every agent with MCP.', cost: 'Agents follow that only sometimes (Claude’s own skill-creator writes to its home anyway); one more agentZ tool.',
      mock: () => skDiagram(skFlow(skBox('sparkle', 'Claude Agent on Work', '“make this a skill”', { w: 180 }), skArrow('agentz · skill_create', { w: 160 }), skBox('book', 'agentZ’s skills', `${skPath('skills/pdf')}`, { accent: true, w: 170 }), skArrow('linked into', { w: 110 }), skBox('users', 'Every account', 'Claude Work, Side · Codex · Devin', { w: 190 })), { w: 900, h: 170 }),
    },
    {
      key: 'D', name: 'Leave it with the account', from: 'today',
      desc: 'A skill an agent makes stays that account’s. To share it, Add from Folder… the account’s folder (Show in Finder on the account card).',
      good: 'Nothing to build.', cost: 'The gap stays, and the skill is easy to forget about.',
      mock: () => skFrame(skTree([[0, 'accounts/claude-acp/1/skills/'], [1, 'review', { link: 'agentZ/skills/review', note: 'agentZ’s' }], [1, 'pdf/', { note: 'made in a thread · only this account' }], [0, 'accounts/claude-acp/2/skills/'], [1, 'review', { link: 'agentZ/skills/review' }]], { w: 640 })),
    },
  ],
});
