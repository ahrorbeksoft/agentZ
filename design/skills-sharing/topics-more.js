// Skills sharing, part 6: smaller things found along the way, each its own feature.

TOPICS.push({
  id: 'more', section: 'Also found', title: 'Smaller things worth having',
  size: 'wide', type: 'multi', rec: 'AB',
  ask: 'Separate features that came up while looking at the rest. Want any, all or none.',
  now: 'Settings › Skills lists agentZ’s skills with the accounts menu and a warning line where an agent keeps its own. Nothing checks that an agent actually loads them, and a project can’t turn any off.',
  nowImg: 'img/now-skills-mac.png',
  options: [
    {
      key: 'A', name: 'Check that each agent really loads agentZ’s skills', from: 'new (ACP’s available commands, which Claude Agent fills with its skills)',
      desc: 'agentZ links into the folder each agent’s description names, but agents move them: Codex’s docs now name only <code>~/.agents/skills</code>, though Codex 0.173 still reads <code>$CODEX_HOME/skills</code> (its binary has a <code>codex-home-skills</code> root). When an agent’s session lists its commands (Claude Agent lists skills there), agentZ compares them with what it linked; one missing shows a line on its row: “Codex 0.180 doesn’t load agentZ’s skills.”',
      good: 'You learn an update broke it before an agent silently goes without.', cost: 'Only agents that list skills over ACP can be checked; the rest stay unknown.',
      mock: () => skPiece(`${skCard([skSkillRow('review', { warn: 'Codex 0.180 doesn’t load agentZ’s skills: it no longer reads the folder agentZ links them into.' })])}`),
    },
    {
      key: 'B', name: 'Turn skills off for a project', from: 't3code’s per-project skill switches (DisabledSkills project override)',
      desc: 'Project settings’ Skills section lists agentZ’s skills with a switch each, on at first: off keeps that skill out of the project’s threads: agentZ’s instructions there tell the agent not to use it, since the account’s folder, shared with other projects, keeps its link.',
      good: 'A personal skill stays out of a client’s repo; fewer skills where they don’t fit.', cost: 'Account folders are shared across projects, so “off” can only hide a skill agentZ links per project or tell the agent to ignore it.',
      mock: () => skPiece(`${skLead('agentZ’s skills in storefront')}${skCard(['review', 'release-notes', 'frontend-design'].map((name) => skRow(name, SK_SKILLS[name], skSwitch(name !== 'frontend-design'))))}`),
    },
    {
      key: 'C', name: 'Which skills a thread has', from: 't3code’s thread tools list (AgentToolsList)',
      desc: 'A thread’s ⋯ menu gets Skills: the skills its agent loads (agentZ’s, the agent’s own, the project’s), each with where it’s from.',
      good: 'Answers “why didn’t it use my skill?” in the thread.', cost: 'Another list; what the agent loads can only be read from its folders and its commands.',
      mock: () => `<div class="m" style="width:760px;height:280px">${skMenu([{ lbl: 'Skills in this thread' }, ['review', { kb: 'agentZ' }], ['release-notes', { kb: 'agentZ' }], ['frontend-design', { kb: 'Claude’s own' }], ['deploy', { kb: 'storefront' }], ['db-migrate', { kb: 'storefront · linked' }]], 'top:20px;left:380px', 300)}</div>`,
    },
    {
      key: 'D', name: 'Mark copies that drifted from their source', from: 'new (the skills CLI’s content hash)',
      desc: 'A skill added from an agent’s folder (topic 1 A) or a repo remembers a hash of its files; its row says “Differs from Claude’s” or “Edited since added” when they no longer match, with Compare.',
      good: 'You know which copy is current.', cost: 'Reading and hashing those folders now and then.',
      mock: () => skPiece(`${skCard([skSkillRow('design-board', { tags: skTag('Differs from Claude’s', 'warn') })])}`),
    },
    {
      key: 'E', name: 'Back up agentZ’s skills to a repo', from: 'new',
      desc: 'Skills › ⋯ › Export to Folder… writes every agentZ skill (Shared’s too) into a folder, ready to commit, in the <code>.agents/skills</code> layout other tools read.',
      good: 'Your skills outlive agentZ and go where you like.', cost: 'A copy that goes stale unless you export again (topic 1 B or 10 D keep one live instead).',
      mock: () => `<div class="m" style="width:760px;padding:16px">${skTree([[0, '~/code/agent-skills/'], [1, '.agents/skills/'], [2, 'review/SKILL.md'], [2, 'release-notes/SKILL.md'], [2, 'deploy-proton/SKILL.md', { note: 'from devbox1' }]], { w: 520 })}</div>`,
    },
  ],
});
