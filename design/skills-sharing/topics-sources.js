// Skills sharing, part 4: where skills come from (a git repo, a catalog) and how they stay
// current.

const SK_ADD_MENU = (hl) => skMenu([['Add from Folder…', { icon: 'folder', hl: hl === 'folder' }], ['Add from GitHub…', { icon: 'github', hl: hl === 'github' }], ['Browse skills.sh…', { icon: 'globe', hl: hl === 'catalog' }], ['Create a Skill', { icon: 'plus' }]], 'top:22px;right:0', 210);
const skRepoSkills = (rows) => `<div class="card" style="max-height:260px;overflow:hidden">${rows.map(([name, on, tag], index) => `<div class="row g2" style="padding:8px 12px;${index ? 'border-top:1px solid var(--bv)' : ''}">${skCheck(on, tag === 'have')}<span class="col grow" style="gap:1px;min-width:0"><span class="row g2">${name}${tag === 'have' ? skTag('Already in agentZ') : tag ? skTag(tag) : ''}</span><span class="sm ph trunc">${SK_SKILLS[name] || ''}</span></span><span class="xs ph">${skPath(`skills/${name}`)}</span></div>`).join('')}</div>`;
const skSource = (text) => skTag(text, 'mu', 'github');

// 8. Adding from a repo or a catalog.
TOPICS.push({
  id: 'sources', section: 'Where skills come from', title: 'Adding skills from GitHub or a catalog',
  size: 'wide', rec: 'A',
  ask: 'Most skills are shared as git repos: Anthropic’s <code>anthropics/skills</code> (pdf, docx, xlsx, webapp-testing, skill-creator…, each Apache-2.0, with a Claude plugin marketplace file), the skills.sh catalog (Vercel’s <code>npx skills add owner/repo</code>, which installs into 79 agents’ folders), GitHub’s <code>gh skill install</code>, Codex’s <code>$skill-installer</code> (its <code>openai/skills</code> repo is now deprecated for plugins). How do you get one into agentZ?',
  now: 'Add from Folder… (a folder on this Mac, up to 32 MB, without <code>.git</code>) or Create a Skill. To add a repo’s skill you clone it, then add its folder; agentZ keeps no note of where it came from. Neither Zed nor t3code installs skills from anywhere.',
  nowImg: 'img/now-skills-mac.png',
  options: [
    {
      key: 'A', name: 'Add from GitHub…: a repo, its skills, checked', from: 'gh skill install; the skills CLI (npx skills add owner/repo)',
      desc: 'Paste <code>anthropics/skills</code> or a URL (a branch or folder in it too). agentZ’s server fetches it and lists the skills inside (every folder with a <code>SKILL.md</code>, or those a marketplace file names), each with a checkbox. Added skills keep where they came from (repo, folder, branch, commit and the folder’s git tree), shown as a tag on the row, for updates (topic 9). A private repo uses the machine’s <code>gh</code> or git login.',
      good: 'The way skills are published; the source is kept, so updates can work; nothing third-party in between.', cost: 'agentZ needs git or GitHub’s API on each machine; a public repo can carry anything (it says so before adding).',
      mock: () => skSheet(`${skCard(skTodayRows().slice(1))}`, { h: 640, actions: `${SK_MACHINE()}<span style="position:relative">${SK_ADD()}</span>`, over: skOver(skDialog('Add skills from GitHub', `${skLabel('Repository', skField('anthropics/skills', { focus: true, mono: true }), 'owner/repo, a URL, or a folder in it. Skills run with your agents’ permissions: add only from sources you trust.')}<span class="sm mu">6 skills in anthropics/skills at main · a1b2c3d</span>${skRepoSkills([['pdf', true], ['webapp-testing', true], ['skill-creator', false], ['frontend-design', false, 'have']])}`, { w: 560, buttons: `${skBtn('Cancel')}${skBtn('Add 2 Skills', { primary: true })}` })) }),
    },
    {
      key: 'B', name: 'Browse skills.sh', from: 'skills.sh’s search (what find-skills uses)',
      desc: 'Add Skill › Browse skills.sh… opens a search over the skills.sh catalog: results with their repo, installs and its security audit (skills.sh hides flagged ones and shows a risk level), a preview of the <code>SKILL.md</code>, and Add, which then works as A.',
      good: 'Find skills without leaving agentZ; the audit helps judge them.', cost: 'Your searches go to a third party; the catalog is Vercel’s; its ranking and audits aren’t agentZ’s to vouch for.',
      mock: () => skSheet(`${skCard(skTodayRows().slice(1))}`, { h: 640, over: skOver(skDialog('Browse skills.sh', `${skField('playwright', { focus: true })}<div class="card">${[['webapp-testing', 'anthropics/skills', '41k installs', 'Low risk'], ['playwright-e2e', 'vercel-labs/agent-skills', '12k installs', 'Low risk'], ['browser-qa', 'someone/qa-skills', '850 installs', 'Medium risk']].map(([name, repo, installs, risk], index) => `<div class="row g3" style="padding:9px 12px;${index ? 'border-top:1px solid var(--bv)' : ''}"><span class="col grow" style="gap:1px"><span class="row g2">${name}${skTag(risk, risk.startsWith('Low') ? 'ok' : 'warn')}</span><span class="sm ph">${repo} · ${installs}</span></span>${skBtn('Add', { sm: true, icon: 'plus' })}</div>`).join('')}</div>`, { w: 560, sub: 'Results from skills.sh. Your searches are sent to it.', buttons: skBtn('Done') })) }),
    },
    {
      key: 'C', name: 'Claude plugin marketplaces', from: 'Claude Code’s /plugin marketplace add',
      desc: 'Add a marketplace (a repo with <code>.claude-plugin/marketplace.json</code>, as <code>anthropics/skills</code> and many others have). agentZ lists its plugins and their skills, and adds the skills as plain agentZ skills for every agent (not <code>plugin:skill</code> names). Hooks, commands and MCP servers in those plugins are left out.',
      good: 'Many collections are published this way already; one place to see a vendor’s set.', cost: 'Only part of a plugin comes over, which can break a skill that relies on its plugin’s hooks or scripts; marketplaces are Claude’s format.',
      mock: () => skPiece(`${skLead('anthropic-agent-skills', skTag('anthropics/skills', 'mu', 'github'))}${skCard([['document-skills', 'docx, pdf, pptx, xlsx'], ['example-skills', 'webapp-testing, skill-creator, frontend-design, …'], ['claude-api', 'claude-api']].map(([plugin, skills]) => skRow(`<span>${plugin}</span>${skTag('Plugin')}`, skills, skBtn('Add Its Skills', { sm: true, icon: 'plus' }))))}${skNote('Only skills come over. A plugin’s hooks, commands and MCP servers stay Claude Code’s.')}`, { w: 760 }),
    },
    {
      key: 'D', name: 'A short suggested list, built in', from: 'Codex’s curated skills ($skill-installer’s list)',
      desc: 'An empty Skills page, or Add Skill › Suggested, offers a handful of well-known skills (Anthropic’s pdf, docx, xlsx, webapp-testing, skill-creator; find-skills), each one click, added as A does.',
      good: 'A good start for someone new to skills, no searching.', cost: 'agentZ has to choose and keep a list; each skill has its own license and author.',
      mock: () => skPiece(`${skLead('Suggested')}${skCard(['pdf', 'webapp-testing', 'skill-creator', 'find-skills'].map((name) => skRow(`<span>${name}</span>${skSource(name === 'find-skills' ? 'vercel-labs/skills' : 'anthropics/skills')}`, SK_SKILLS[name], skBtn('Add', { sm: true, icon: 'plus' }))))}`, { w: 760 }),
    },
    {
      key: 'E', name: 'Folders only, as today', from: 'today (and topic 1 B’s skills folder)',
      desc: 'Clone or <code>npx skills add --copy</code> into a folder of your own, then Add from Folder…, or add that folder as a skills folder (topic 1 B) so <code>git pull</code> there updates agentZ’s.',
      good: 'Nothing new; works with any tool you like.', cost: 'Two steps and a terminal; agentZ doesn’t know where a skill came from.',
      mock: () => skTerm([`${C('ph', '~/code/skills')} ${C('mu', '$')} git clone https://github.com/anthropics/skills anthropic`, C('ph', 'Cloning into \'anthropic\'… done.'), `${C('ph', '~/code/skills')} ${C('mu', '$')} ${C('ph', '# then Settings › Skills › Add from Folder… → anthropic/skills/pdf')}`], { h: 150, title: 'zsh · ~/code/skills' }),
    },
  ],
});

// 9. Keeping them current.
const skUpdateRow = (name, { line, control, tags = '' } = {}) => skSkillRow(name, { tags: `${skSource('anthropics/skills')}${tags}`, controls: control, warn: '' }).replace('</span></div><div class="none', `</span>${line ? `<span class="sm" style="color:var(--ac)">${line}</span>` : ''}</div><div class="none`);
TOPICS.push({
  id: 'updates', section: 'Where skills come from', title: 'Keeping skills from GitHub up to date',
  size: 'wide', rec: 'A',
  ask: 'pdf came from <code>anthropics/skills</code> at commit a1b2c3d. The repo has moved on. How does agentZ’s copy follow it, and what about a skill you edited after adding it?',
  now: 'agentZ keeps no source or version: a skill is its files. Shared marks each skill with a revision (when its files were written) only to know which machines need it again. Claude Code updates official marketplaces by itself (after a random delay, at most 10 minutes) and others on request; the skills CLI and <code>gh skill update</code> compare the folder’s git tree with GitHub’s; <code>gh skill</code> skips skills pinned to a commit and asks before overwriting edits.',
  nowImg: 'img/now-skills-mac.png',
  options: [
    {
      key: 'A', name: '“Update available” with an Update button', from: 'gh skill update; the skills CLI’s check',
      desc: 'Each server checks its GitHub skills once a day and when the Skills page opens (the folder’s git tree, as <code>gh skill update</code> does). A row with news says “Update available” with Update. A skill you edited since adding it (its files no longer match what was added) asks first: Replace, or Keep My Changes (which stops it following). The row’s ⋯ has Pin to This Version.',
      good: 'You see and choose every change to what your agents run; edits are never lost.', cost: 'One more thing to click; a check per skill hits GitHub’s API (anonymous limit: 60 an hour).',
      mock: () => skPiece(`${skCard([
        skUpdateRow('pdf', { line: 'Update available · 3 commits since a1b2c3d', control: `${skDd('Every account')}${skBtn('Update', { sm: true, icon: 'refresh' })}${skOpen()}<span class="ibtn">${ic('dots', 'sm')}</span>` }),
        skUpdateRow('webapp-testing', { line: '', control: `${skDd('Every account')}${skOpen()}<span class="ibtn">${ic('dots', 'sm')}</span>`, tags: skTag('Pinned to a1b2c3d', 'ph') }),
        skSkillRow('review'),
      ])}`, { w: 760 }),
    },
    {
      key: 'B', name: 'Updated by itself', from: 'Claude Code’s auto-update for official marketplaces',
      desc: 'Servers update GitHub skills quietly once a day; the row says “Updated today”. Edited skills aren’t touched and say “Not updated: you changed it”. Pin to This Version stops one.',
      good: 'Always current; nothing to click.', cost: 'What your agents run changes on disk without you looking, which Claude Code’s own security notes warn about for third-party sources.',
      mock: () => skPiece(`${skCard([skUpdateRow('pdf', { line: 'Updated today to f9e8d7c', control: `${skDd('Every account')}${skOpen()}<span class="ibtn">${ic('dots', 'sm')}</span>` }), skUpdateRow('webapp-testing', { line: '', control: `${skDd('Every account')}${skOpen()}<span class="ibtn">${ic('dots', 'sm')}</span>`, tags: skTag('Not updated: you changed it', 'warn') })])}`, { w: 760 }),
    },
    {
      key: 'C', name: 'Only when you ask', from: 'Codex’s $skill-installer (no updates); today',
      desc: 'Nothing checks by itself. The row’s ⋯ has Check for Update, which says what changed and offers Update.',
      good: 'No background requests, no surprises.', cost: 'Skills go stale unless you remember.',
      mock: () => skPiece(`<div style="position:relative;height:200px">${skCard([skUpdateRow('pdf', { line: '', control: `${skDd('Every account')}${skOpen()}<span class="ibtn on">${ic('dots', 'sm')}</span>` })])}${skMenu([['Check for Update', { icon: 'refresh', hl: true }], ['Show Source', { icon: 'github' }], 'hr', ['Delete…', { icon: 'trash', danger: true }]], 'top:64px;right:8px', 200)}</div>`, { w: 760 }),
    },
    {
      key: 'D', name: 'A’s button, and earlier versions kept', from: 'new',
      desc: 'As A, and the last few versions of each skill are kept (in the skill’s hidden folder), so its ⋯ › Versions can go back to one after an update made it worse.',
      good: 'An update is never a one-way door.', cost: 'More to build and to explain; a little disk per skill.',
      mock: () => skPiece(`<div style="position:relative;height:260px">${skCard([skUpdateRow('pdf', { line: 'Updated yesterday to f9e8d7c', control: `${skDd('Every account')}${skOpen()}<span class="ibtn on">${ic('dots', 'sm')}</span>` })])}${skMenu([{ lbl: 'Versions' }, ['f9e8d7c · yesterday', { check: true }], ['a1b2c3d · Nov 30', { check: false }], ['77e1a02 · Oct 12', { check: false }], 'hr', ['Pin to This Version', { icon: 'lock' }]], 'top:64px;right:8px', 230)}</div>`, { w: 760 }),
    },
  ],
});
