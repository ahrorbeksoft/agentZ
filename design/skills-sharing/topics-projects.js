// Skills sharing, part 2: a project's own skills, and the agent CLIs you run in agentZ's
// terminals.

// Which project folder each agent reads (each agent's docs, December 2026; Grok's reading of
// Claude's folder is documented without its paths).
const SK_READS = [
  ['.claude/skills', { claude: 'y', devin: 'y', grok: '?' }],
  ['.agents/skills', { codex: 'y', devin: 'y', agy: 'y' }],
  ['.grok/skills', { grok: 'y' }],
  ['.qoder/skills', { qoder: 'y' }],
  ['.devin/skills', { devin: 'y' }],
];
const SK_KINDS = ['claude', 'codex', 'devin', 'grok', 'agy', 'qoder'];
const skReachTable = ({ highlight = [], w = 640 } = {}) => `<div class="card" style="width:${w}px;font-size:12px"><div class="row" style="padding:8px 12px;gap:0;border-bottom:1px solid var(--b)"><span class="grow xs mu">In the repo</span>${SK_KINDS.map((kind) => `<span class="col" style="width:54px;align-items:center;gap:3px">${skGlyph(kind)}<span style="font-size:9.5px;color:var(--ph);white-space:nowrap">${SK_AGENTS[kind].name.split(' ')[0]}</span></span>`).join('')}</div>${SK_READS.map(([folder, reads]) => `<div class="row" style="padding:6px 12px;${highlight.includes(folder) ? 'background:rgba(116,173,232,.08)' : ''}"><span class="grow">${skPath(folder, 't')}</span>${SK_KINDS.map((kind) => `<span style="width:54px;text-align:center;color:var(--${reads[kind] === 'y' ? 'ok' : reads[kind] === '?' ? 'warn' : 'faint'})">${reads[kind] === 'y' ? '✓' : reads[kind] === '?' ? '?' : '·'}</span>`).join('')}</div>`).join('')}</div>`;

// The project page's Skills section (a new section after Repository).
const skProjectSkillRow = (name, folder, reach, missing, { control = '', tags = '' } = {}) => skRow(`<span>${name}</span>${tags}`, SK_SKILLS[name], control, {
  after: `<span class="row g2" style="margin-top:2px">${skPath(folder)}<span class="sm ph">·</span>${skGlyphs(reach, { size: 14 })}${missing.length ? `<span class="sm ph">not</span>${skGlyphs(missing, { size: 14, dim: true })}` : ''}</span>`,
});
const SK_PROJECT_ROWS = (control = () => '') => [
  skProjectSkillRow('deploy', '.claude/skills', ['claude', 'devin'], ['codex', 'agy', 'qoder'], { control: control('deploy') }),
  skProjectSkillRow('db-migrate', '.agents/skills', ['codex', 'devin', 'agy'], ['claude', 'qoder'], { control: control('db-migrate') }),
];
const skProjectPage = (skillsSection, { h = 700, over = '' } = {}) => skSheet(`${skLead('Project')}${skCard([skRow('Name', '', skField('storefront')), skRow('Repository', 'github.com/northwind/storefront', '')])}${skillsSection}${skLead('This Mac')}${skCard([skRow('Folder', '~/projects/storefront', skBtn('Show in Finder', { sm: true }))])}`, { nav: 'storefront', crumbs: ['Settings', 'storefront'], actions: '', h, over });

// 3. Project skills.
TOPICS.push({
  id: 'project-skills', section: 'Projects and terminals', title: 'A project’s skills, for every agent',
  size: 'wide', rec: 'B',
  ask: 'storefront has <code>.claude/skills/deploy</code> (written for Claude Code) and <code>.agents/skills/db-migrate</code> (for Codex). In agentZ threads on storefront, Claude never sees <code>db-migrate</code>, Codex and Antigravity never see <code>deploy</code>, and Qoder sees neither. How does a project’s skill reach every agent?',
  now: 'agentZ does nothing with a repo’s skills: each agent reads its own project folders from the thread’s folder (the table: <code>.claude/skills</code> reaches Claude and Devin; <code>.agents/skills</code> Codex, Devin and Antigravity; Qoder only <code>.qoder/skills</code>; Grok its <code>.grok/skills</code>, and Claude’s too by its docs, which don’t name the paths). Zed loads <code>.agents/skills</code> only from worktrees you trust, since a cloned repo’s skill can carry hostile instructions.',
  issues: ['No single folder reaches every agent: a project needs four folders to reach six agents.', 'agentZ’s account folders are shared by every thread of the account, in any project, so nothing project-specific can go there safely.'],
  nowImg: 'img/now-project-reach.png',
  options: [
    {
      key: 'A', name: 'Link them into each account as a thread starts', from: 'new (how agentZ links its own skills)',
      desc: 'When a thread starts on storefront, agentZ links the project’s skills into the account’s skills folder (as it does its own), and takes them out when no thread of that project runs on the account. Nothing is written into the repo.',
      good: 'The repo stays untouched; every agent gets them.', cost: 'An account runs threads in several projects at once: while a storefront thread runs, a thread on agentZ on the same account loads storefront’s <code>deploy</code> too. Two projects with a <code>deploy</code> each collide.',
      mock: () => skDiagram(skFlow(skBox('folder', 'storefront', `${skPath('.claude/skills/deploy')}<br>${skPath('.agents/skills/db-migrate')}`, { w: 200 }), skArrow('linked while its thread runs', { w: 170 }), skBox('users', 'Claude Agent on Work', `${skPath('accounts/claude-acp/1/skills/')}<br>${skPath('deploy, db-migrate, review')}`, { accent: true, w: 230 }), skArrow('also loads them', { color: 'del', w: 110 }), skBox('chat', 'A thread on agentZ', 'same account, other project', { w: 170 })), { w: 1000, h: 190, caption: '<span class="delc">The account’s folder is shared by all its threads, so project skills leak across projects.</span>' }),
    },
    {
      key: 'B', name: 'Links in the checkout, hidden from git, from Project settings', from: 'new (the skills CLI’s project links; Zed’s trust before loading)',
      desc: 'Project settings gets a <b>Skills</b> section: the project’s skills, by folder, with the agents that load each, and a switch <b>“Give every agent this project’s skills”</b> (off at first, since it trusts the repo). On, agentZ links each skill into the folders the other agents read, inside the checkout (<code>.agents/skills/deploy → ../../.claude/skills/deploy</code>, <code>.qoder/skills/…</code>), lists those links in <code>.git/info/exclude</code> so git never shows them, and makes them again in each new worktree or pasture. A skill whose name the other folder already has is left alone.',
      good: 'Every agent, and the CLIs in that project’s terminals too, load the project’s skills; nothing reaches other projects; git sees no change.', cost: 'agentZ writes untracked links into your checkout, visible in a file tree. Turning it off removes them.',
      mock: () => skProjectPage(`${skLead('Skills', skSwitch(true))}${skNote('Give every agent this project’s skills: agentZ links them into the folders other agents read, in this checkout and its worktrees and pastures, hidden from git.')}${skCard(SK_PROJECT_ROWS(() => skOpen()).map((row, i) => row.replace(i === 0 ? 'not</span>' : 'not</span>', 'also linked for</span>').replace(/opacity:\.35/g, '')))}`, { h: 720 }),
    },
    {
      key: 'C', name: 'One shared folder, committed', from: 'the skills CLI’s project layout (.agents/skills, linked for Claude)',
      desc: 'Project settings’ Skills section offers <b>Share with Every Agent…</b>: agentZ moves the skills into <code>.agents/skills</code> and adds committed links for the agents that don’t read it (<code>.claude/skills/deploy → ../../.agents/skills/deploy</code>, <code>.qoder/skills/…</code>), as a change in the thread’s diff for you to commit.',
      good: 'Fixed for everyone who clones the repo, in any tool, once.', cost: 'Changes the repo for your teammates; links in git are awkward on Windows; a folder another tool adds later isn’t covered.',
      mock: () => skPiece(`${skLead('Share storefront’s skills with every agent?')}${skNote('agentZ moves them into one folder and links it for the agents that read another, as a change you commit.')}${skTree([[0, '.agents/skills/'], [1, 'deploy/', { note: 'moved from .claude/skills', color: 'ok' }], [1, 'db-migrate/'], [0, '.claude/skills/'], [1, 'deploy', { link: '../../.agents/skills/deploy', color: 'ok' }], [1, 'db-migrate', { link: '../../.agents/skills/db-migrate', color: 'ok' }], [0, '.qoder/skills/', { color: 'ok' }], [1, 'deploy', { link: '../../.agents/skills/deploy', color: 'ok' }], [1, 'db-migrate', { link: '../../.agents/skills/db-migrate', color: 'ok' }]], { w: 700 })}<div class="row g2" style="justify-content:flex-end">${skBtn('Cancel')}${skBtn('Make the Change', { primary: true })}</div>`, { w: 760 }),
    },
    {
      key: 'D', name: 'Tell the agent where they are', from: 'new (agentZ already wraps a thread’s prompts in its instructions)',
      desc: 'Nothing is linked. agentZ’s instructions name the project’s skills the agent doesn’t load by itself (“This project has skills in .claude/skills: deploy — read its SKILL.md when it applies.”), so the agent reads the file when it fits.',
      good: 'Writes nothing anywhere; works for every agent, even those without accounts.', cost: 'Not real skills: no slash command, and the agent’s own skill matching never sees them; more words in every thread.',
      mock: () => `<div class="m" style="width:760px;height:220px;padding:18px 20px"><div class="col" style="gap:10px"><span class="sm mu">agentZ’s instructions, as Codex receives them in a storefront thread</span><div class="term" style="border:1px solid var(--b);border-radius:6px;white-space:pre-wrap;line-height:18px">${C('ph', '…')}\n${C('ac', '## This project’s other skills')}\nThis project has skills your own skills folders don’t load. When one applies,\nread its SKILL.md and follow it:\n- deploy (.claude/skills/deploy/SKILL.md): Deploy this repo’s preview with the project’s script.</div></div></div>`,
    },
    {
      key: 'E', name: 'Through ACP, once agents take skills from the client', from: 'ACP’s Agent Skills RFD (merged November 2026, unstable, v2 only)',
      desc: 'ACP’s skills proposal lets a client offer skills through a session’s extra directories or an MCP server that serves them. agentZ would hand each session the project’s skill folders that way, writing nothing.',
      good: 'The way the protocol is heading; nothing on disk.', cost: 'Draft and v2-only; no agent agentZ runs takes skills this way yet, as far as I could find.',
      mock: () => skDiagram(skFlow(skBox('folder', 'storefront', `${skPath('.claude/skills')}<br>${skPath('.agents/skills')}`, { w: 190 }), skArrow('session/new · skill folders', { w: 190 }), skBox('sparkle', 'Every agent on ACP v2', 'once it supports unstable_agent_skills', { accent: true, w: 240 })), { h: 150 }),
    },
  ],
});

// 4. Agent CLIs in agentZ's terminals.
TOPICS.push({
  id: 'terminal-clis', section: 'Projects and terminals', title: 'Agent CLIs you run in agentZ terminals',
  size: 'wide', rec: 'A',
  ask: 'You open a terminal in agentZ and run <code>claude</code> or <code>codex</code>. They run as they would anywhere, in their own home (<code>~/.claude</code>, <code>~/.codex</code>) on their own login, so they don’t get agentZ’s skills. Should they, and how, without agentZ writing into those homes?',
  now: 'Terminals are plain shells with your environment. The agent picker’s Terminal replaces a draft with one. agentZ gives its skills and MCP servers only to threads’ agents, on agentZ’s accounts.',
  options: [
    {
      key: 'A', name: 'A terminal on an account', from: 'new (the agent picker’s Terminal, with accounts as threads have them)',
      desc: 'The agent picker’s Terminal gets a submenu per agent with its accounts: <b>Claude Code on Work</b> opens a terminal running <code>claude</code> with that account’s home variables (<code>CLAUDE_CONFIG_DIR=…/accounts/claude-acp/1</code>), so it has the account’s login, agentZ’s skills and the account’s settings, and <code>claude --resume</code> lists that account’s sessions. A plain Terminal stays your own shell.',
      good: 'Fits “every login is agentZ’s”; writes nothing anywhere; the same skills as the account’s threads.', cost: 'Only agents with accounts; agentZ’s MCP servers still reach only threads (ACP gives them, a CLI’s config doesn’t).',
      mock: () => `<div class="m" style="width:760px;height:330px;padding:18px"><div class="card" style="width:430px;padding:10px 12px;position:absolute;left:18px;bottom:18px"><div class="sm ph">What should we build in storefront?</div><div class="row g2" style="margin-top:28px"><span class="chip">${ic('plus', 'xs')}</span><span class="chip">${ic('terminal', 'xs')}Terminal${ic('chev-down', 'xs')}</span></div></div>${skMenu([['Claude Agent', { sub: true }], ['Codex', { sub: true }], 'hr', ['Terminal', { icon: 'terminal' }], ['Claude Code on…', { icon: 'terminal', sub: true, hl: true }], ['Codex on…', { icon: 'terminal', sub: true }], 'hr', ['Manage Agents…']], 'left:78px;bottom:66px', 220)}${skMenu([{ lbl: 'Claude Code on' }, ['Work', { check: true, kb: '62% left' }], ['Side', { check: false, kb: '88% left' }]], 'left:302px;bottom:118px', 200)}</div>`,
    },
    {
      key: 'B', name: 'Shims that add each CLI’s own skill flags', from: 'the agents’ own options (claude --plugin-dir, COPILOT_SKILLS_DIRS, Grok’s and Amp’s skills paths)',
      desc: 'agentZ puts small wrappers first on its terminals’ <code>PATH</code> that start the real CLI with its own way of loading more skills: <code>claude --plugin-dir</code> with a plugin agentZ keeps of its skills (they show as <code>agentz:review</code>), Copilot’s <code>COPILOT_SKILLS_DIRS</code>, Grok’s and Amp’s skills paths. The CLI keeps its own login and home.',
      good: 'Your own CLIs, logins and sessions, plus agentZ’s skills; nothing written into their homes.', cost: 'Only where a CLI offers a way: Codex, Devin and Qoder have none, so they get nothing; Claude’s are namespaced; wrappers that change a CLI’s arguments surprise.',
      mock: () => skTerm([`${C('ph', '~/projects/storefront')} ${C('tb', 'main')} ${C('mu', '$')} claude`, C('ph', '# agentZ’s wrapper runs: claude --plugin-dir ~/…/agentZ/cli-plugin'), '', `${C('ac', '✻')} Welcome to Claude Code`, '', `${C('mu', '>')} /agentz:review`, C('ph', '  Skills: agentz:review, agentz:release-notes, design-board, prune-tests')], { h: 210 }),
    },
    {
      key: 'C', name: 'Through the project’s links', from: 'topic 3 B',
      desc: 'With topic 3 B on for a project, its terminals’ CLIs load the project’s skills from the links in the checkout. agentZ’s own skills could be linked there too (hidden from git), so a CLI run in that project gets them.',
      good: 'Any CLI that reads project folders gets them, on its own login.', cost: 'Only inside projects that have it on; agentZ’s skills then sit in your checkout; a same-named project skill wins.',
      mock: () => `<div class="m" style="width:760px;padding:16px">${skTree([[0, '~/projects/storefront/'], [1, '.claude/skills/'], [2, 'deploy/', { note: 'the project’s' }], [2, 'db-migrate', { link: '../../.agents/skills/db-migrate', note: 'agentZ, hidden from git' }], [2, 'review', { link: '~/…/agentZ/skills/review', note: 'agentZ’s own, hidden from git' }], [1, '.agents/skills/'], [2, 'db-migrate/', { note: 'the project’s' }], [2, 'deploy', { link: '../../.claude/skills/deploy', note: 'agentZ, hidden from git' }]], { w: 720 })}</div>`,
    },
    {
      key: 'D', name: 'No: terminals are your own', from: 'today',
      desc: 'A CLI in a terminal is yours, outside agentZ’s accounts: it loads its own skills. Settings › Skills says “Agent CLIs you run in a terminal use their own skills.”',
      good: 'Nothing to build; no surprises.', cost: 'Two sets of skills to keep: agentZ’s and each CLI’s.',
      mock: () => skPiece(`${skNote('Every agent and account loads these in agentZ threads. Agent CLIs you run in a terminal use their own skills.')}${skCard(skTodayRows().slice(1))}`),
    },
  ],
});
