// Skills sharing, part 3: the rest of an agent's setup. Global and project instructions,
// slash commands and subagents. MCP servers are design/mcp-auth's.

// The user-level instructions file each agent reads, in a home agentZ chooses (each agent's
// docs, December 2026).
const SK_INSTRUCTION_FILES = [
  ['claude', 'CLAUDE.md', 'in CLAUDE_CONFIG_DIR'],
  ['codex', 'AGENTS.md', 'in CODEX_HOME'],
  ['devin', '.config/devin/AGENTS.md', 'and ~/.claude/CLAUDE.md'],
  ['grok', 'GROK_HOME’s rules', 'file name not documented'],
  ['agy', '.gemini/AGENTS.md', 'or GEMINI.md'],
  ['qoder', 'AGENTS.md', 'in QODER_CONFIG_DIR'],
];
const skInstructionsTable = (w = 700) => `<div class="card" style="width:${w}px">${SK_INSTRUCTION_FILES.map(([kind, file, note], index) => `<div class="row g2" style="padding:6px 12px;${index ? 'border-top:1px solid var(--bv)' : ''}">${skGlyph(kind)}<span style="width:110px" class="sm">${SK_AGENTS[kind].name}</span>${skPath(file, 't')}<span class="sm ph">${note}</span><span class="grow"></span>${skPath('→ instructions.md', 'ac')}</div>`).join('')}</div>`;
const skEditor = (lines, { h = 150 } = {}) => `<div class="term" style="flex:none;height:${h}px;border:1px solid var(--b);border-radius:6px;white-space:pre-wrap;line-height:18px;background:var(--ed)">${lines.join('\n')}</div>`;
const SK_INSTRUCTIONS_TEXT = [`${C('ac', '# How I work')}`, '- Answer briefly; say what you couldn’t verify.', '- Never push without asking. Commit with a message that says why.', '- Prefer the project’s own scripts over ad hoc commands.'];

// 5. Global instructions.
TOPICS.push({
  id: 'instructions', section: 'Beyond skills', title: 'Your own instructions, for every agent',
  size: 'wide', rec: 'C',
  ask: 'Each agent has a file of standing instructions it loads into every conversation: Claude Code <code>~/.claude/CLAUDE.md</code>, Codex <code>~/.codex/AGENTS.md</code>, Qoder <code>~/.qoder/AGENTS.md</code>, Antigravity <code>~/.gemini/AGENTS.md</code>… In agentZ every account has its own home, so none of these load in agentZ threads (Devin alone also reads <code>~/.claude/CLAUDE.md</code>), and what you write for one agent never reaches another. Which instructions should agentZ give, and how?',
  now: 'agentZ gives agents only its own instructions (orchestration, sent with a thread’s prompts). An account’s home starts empty but for the settings files “Copy settings from” copies, which never include an instructions file. Zed moved its Rules library into one global <code>AGENTS.md</code> (its config folder), loaded in every conversation.',
  issues: ['Your CLAUDE.md or AGENTS.md doesn’t load in agentZ threads at all.', 'The same rules have to be written once per agent, in different files.'],
  options: [
    {
      key: 'A', name: 'Settings › Instructions: one text for every agent', from: 'Zed’s global AGENTS.md',
      desc: 'A new page under Agents with one Markdown editor, saved as <code>instructions.md</code> in the machine’s data folder. Each account’s home gets its agent’s user-level file as a link to it (the table). Shared gives it to every machine, as it does skills.',
      good: 'One place, every agent and account; agentZ owns the file, so nothing of the agents’ own changes.', cost: 'What you already wrote in <code>~/.claude/CLAUDE.md</code> still doesn’t load in agentZ until you paste it in; Grok’s file name isn’t documented.',
      mock: () => skSheet(`${skNote('Every agent and account loads these instructions in agentZ threads, as its own user-level file.')}${skEditor(SK_INSTRUCTIONS_TEXT)}${skLead('Where each agent finds them')}${skInstructionsTable()}`, { nav: 'Instructions', crumbs: ['Settings', 'Instructions'], actions: SK_MACHINE('Shared'), extraNav: { Agents: [['Instructions', 'scroll']] }, h: 640 }),
    },
    {
      key: 'B', name: 'Each agent’s own file, carried into its accounts', from: 'new',
      desc: 'agentZ links each agent’s own user-level file into that agent’s accounts: <code>~/.claude/CLAUDE.md</code> into every Claude account’s home, <code>~/.codex/AGENTS.md</code> into Codex’s, and so on. Nothing crosses agents. A line on each agent’s page says which file it carries.',
      good: 'Threads behave like the CLI you’re used to; agentZ only reads the agents’ files.', cost: 'Still one file per agent; an agent you never set up has none.',
      mock: () => skDiagram(`${skFlow(skBox('file', '~/.claude/CLAUDE.md', 'yours, for Claude Code', { w: 200 }), skArrow('linked into', { w: 100 }), skBox('users', 'Claude Agent accounts', `${skPath('accounts/claude-acp/1/CLAUDE.md')}<br>${skPath('accounts/claude-acp/2/CLAUDE.md')}`, { accent: true, w: 270 }))}${skFlow(skBox('file', '~/.codex/AGENTS.md', 'yours, for Codex', { w: 200 }), skArrow('linked into', { w: 100 }), skBox('users', 'Codex accounts', `${skPath('accounts/codex-acp/1/AGENTS.md')}`, { accent: true, w: 270 }))}`, { h: 230 }),
    },
    {
      key: 'C', name: 'agentZ’s text, then each agent’s own file', from: 'A and B together; Claude’s @imports',
      desc: 'A’s page, plus a switch “Also load each agent’s own instructions”. Each account then loads agentZ’s text first and its agent’s own file after: Claude’s <code>CLAUDE.md</code> in the account is two imports (<code>@…/agentZ/instructions.md</code>, <code>@~/.claude/CLAUDE.md</code>); for agents without imports agentZ writes the two joined, again whenever either changes.',
      good: 'Shared rules once for all, and each agent’s quirks kept; nothing of yours lost in agentZ threads.', cost: 'A joined file for most agents, which agentZ must keep rewriting; two sources to explain on the page.',
      mock: () => skSheet(`${skNote('Every agent and account loads these instructions in agentZ threads, as its own user-level file.')}${skEditor(SK_INSTRUCTIONS_TEXT, { h: 130 })}${skCard([skRow('Also load each agent’s own instructions', `After these: ${skPath('~/.claude/CLAUDE.md')} for Claude Agent, ${skPath('~/.codex/AGENTS.md')} for Codex, and each agent’s own.`, skSwitch(true))])}${skLead('Where each agent finds them')}${skInstructionsTable()}`, { nav: 'Instructions', crumbs: ['Settings', 'Instructions'], actions: SK_MACHINE('Shared'), extraNav: { Agents: [['Instructions', 'scroll']] }, h: 700 }),
    },
    {
      key: 'D', name: 'Sent with agentZ’s own instructions', from: 'new (agentZ already sends its instructions with a thread’s prompts)',
      desc: 'A’s editor, but nothing is written into homes: agentZ adds your text to the instructions it already sends with a thread’s prompts.',
      good: 'Writes no files; reaches every agent, those without accounts too.', cost: 'It arrives as part of a message, not as the agent’s standing instructions, so agents weigh it less, and compaction can drop it.',
      mock: () => `<div class="m" style="width:760px;height:220px;padding:18px 20px"><div class="col" style="gap:10px"><span class="sm mu">The first prompt of a thread, as the agent receives it</span><div class="term" style="border:1px solid var(--b);border-radius:6px;white-space:pre-wrap;line-height:18px">${C('ph', '&lt;agentz_instructions&gt; … &lt;/agentz_instructions&gt;')}\n${C('ac', '&lt;your_instructions&gt;')}\n- Answer briefly; say what you couldn’t verify.\n- Never push without asking.\n${C('ac', '&lt;/your_instructions&gt;')}\nFix the checkout total rounding.</div></div></div>`,
    },
    {
      key: 'E', name: 'Leave instructions to each agent', from: 'today',
      desc: 'agentZ gives no instructions of yours. To have some in threads, write them in the project’s <code>AGENTS.md</code> or <code>CLAUDE.md</code>.',
      good: 'Nothing to build.', cost: 'Personal rules have to live in every repo, or nowhere.',
      mock: () => skDiagram(skFlow(skBox('file', '~/.claude/CLAUDE.md', 'loads only in Claude Code outside agentZ', { w: 230 }), skArrow('not in agentZ', { color: 'del', dashed: true, w: 120 }), skBox('chat', 'agentZ threads', 'the project’s AGENTS.md / CLAUDE.md only', { w: 230 })), { h: 150 }),
    },
  ],
});

// 6. Project instructions: CLAUDE.md and AGENTS.md.
TOPICS.push({
  id: 'project-instructions', section: 'Beyond skills', title: 'A project’s CLAUDE.md and AGENTS.md',
  size: 'wide', rec: 'B',
  ask: 'A repo written for Claude Code has only <code>CLAUDE.md</code>: Codex, Antigravity and Qoder never read it. A repo with both reaches Claude only through <code>CLAUDE.md</code>, since Claude Code reads <code>AGENTS.md</code> only when there’s no <code>CLAUDE.md</code> (since 2.1.277). agentZ’s own repo solves it with a <code>CLAUDE.md</code> that says <code>@AGENTS.md</code>.',
  now: 'agentZ does nothing with a project’s instructions files: each agent reads its own names (Codex <code>AGENTS.md</code>; Antigravity <code>AGENTS.md</code> and <code>GEMINI.md</code>; Qoder <code>AGENTS.md</code>; Devin and Grok both; Claude <code>CLAUDE.md</code>, else <code>AGENTS.md</code>).',
  options: [
    {
      key: 'A', name: 'Project settings shows it, and offers the fix', from: 'agentZ’s own CLAUDE.md (@AGENTS.md)',
      desc: 'Project settings gets an Instructions row: which file each agent loads, and when some agents load none, <b>Make Every Agent Read It…</b>: with only <code>CLAUDE.md</code>, it moves the text to <code>AGENTS.md</code> and leaves <code>CLAUDE.md</code> as <code>@AGENTS.md</code>, as a change for you to commit.',
      good: 'Fixed in the repo for everyone, the way this repo does it.', cost: 'Changes the repo; teammates see a moved file.',
      mock: () => skProjectPage(`${skLead('Instructions')}${skCard([skRow(`${skPath('CLAUDE.md', 't')}`, `Claude Agent, Devin and Grok load it. ${skGlyphs(['codex', 'agy', 'qoder'], { size: 14, dim: true })} Codex, Antigravity and Qoder load no instructions here.`, skBtn('Make Every Agent Read It…', { sm: true }))])}`, { h: 560 }),
    },
    {
      key: 'B', name: 'agentZ tells the others to read it', from: 'new (agentZ’s instructions with a thread’s prompts)',
      desc: 'When a thread’s agent doesn’t read the project’s instructions file by itself, agentZ’s instructions add “This project’s instructions are in CLAUDE.md; read it first.” Nothing in the repo changes.',
      good: 'Writes nothing; every agent ends up with the project’s rules.', cost: 'The agent reads it as a file, a step later than its own, and may skip it on a short task.',
      mock: () => `<div class="m" style="width:760px;height:180px;padding:18px 20px"><div class="col" style="gap:10px"><span class="sm mu">agentZ’s instructions, as Codex receives them in a repo with only CLAUDE.md</span><div class="term" style="border:1px solid var(--b);border-radius:6px;white-space:pre-wrap;line-height:18px">${C('ph', '…')}\nThis project’s instructions are in CLAUDE.md, which you don’t load by\nyourself. Read it before you start, and follow it as you would AGENTS.md.</div></div></div>`,
    },
    {
      key: 'C', name: 'Leave it to the agents', from: 'today',
      desc: 'Claude Code now reads <code>AGENTS.md</code> where there’s no <code>CLAUDE.md</code>, so a repo with only <code>AGENTS.md</code> reaches every agent already. A repo with only <code>CLAUDE.md</code> stays Claude’s.',
      good: 'Nothing to build; the agents are converging on AGENTS.md.', cost: 'Repos written for Claude Code keep missing Codex, Antigravity and Qoder.',
      mock: () => skReachTablePiece(),
    },
  ],
});
const skReachTablePiece = () => `<div class="m" style="width:700px;padding:16px">${[['AGENTS.md only', ['claude', 'codex', 'devin', 'grok', 'agy', 'qoder'], []], ['CLAUDE.md only', ['claude', 'devin', 'grok'], ['codex', 'agy', 'qoder']], ['both', ['claude', 'codex', 'devin', 'grok', 'agy', 'qoder'], [], 'Claude reads only CLAUDE.md']].map(([what, yes, no, note]) => `<div class="row g3" style="padding:7px 4px;border-bottom:1px solid var(--bv)"><span style="width:130px">${what}</span>${skGlyphs(yes)}${no.length ? `<span class="sm ph">not</span>${skGlyphs(no, { dim: true })}` : ''}${note ? `<span class="sm ph">${note}</span>` : ''}</div>`).join('')}</div>`;

// 7. Slash commands and subagents.
const SK_SUBAGENT_FORMATS = [
  ['claude', '~/.claude/agents/*.md', 'name, description, tools, model'],
  ['codex', '~/.codex/agents/*.toml', 'name, description, developer_instructions'],
  ['devin', '~/.config/devin/agents/<name>.md', 'skill frontmatter'],
  ['agy', '.gemini/config/agents/<name>.md', ''],
  ['qoder', '~/.qoder/agents/*.md', 'name, description'],
];
TOPICS.push({
  id: 'commands-subagents', section: 'Beyond skills', title: 'Slash commands and subagents',
  size: 'wide', rec: 'A',
  ask: 'Beyond skills, agents keep slash commands (Claude’s <code>~/.claude/commands</code>, Codex’s <code>~/.codex/prompts</code>, Qoder’s <code>commands</code>, Gemini’s <code>.toml</code> commands) and subagents (Claude’s <code>agents/*.md</code>, Codex’s <code>agents/*.toml</code>, Devin’s, Qoder’s…). Which should agentZ share across agents, and how? (MCP servers from the agents’ own configs are in <code>design/mcp-auth</code>.)',
  now: 'agentZ shares neither. Most agents are folding commands into skills: Claude Code merged <code>commands/</code> into skills (a skill wins a clash), Codex deprecated its prompts for skills, Antigravity its workflows. Subagent files differ: Markdown with frontmatter for most (each with its own fields for tools and models), TOML for Codex. agentZ’s own subthreads already hand work to any agent.',
  options: [
    {
      key: 'A', name: 'Commands become skills; subagents stay each agent’s', from: 'Zed’s Rules-to-skills move; Claude Code and Codex folding commands into skills',
      desc: '“Found in your agents” (topic 1) lists commands too, tagged Command. Adding one makes an agentZ skill of it with <code>disable-model-invocation: true</code>, so only you call it, as a slash command (Zed turned its non-default Rules into such skills). Subagents aren’t shared: each agent keeps its own, and agentZ’s subthreads cover handing work across agents.',
      good: 'One kind of thing to share, in the format every agent reads; nothing lossy.', cost: 'Arguments (<code>$ARGUMENTS</code>, <code>$1</code>) become plain text in a skill; subagents you wrote for Claude stay Claude’s.',
      mock: () => skPiece(`${skLead('Found in your agents', skDd('All agents'))}${skCard([skRow(`<span>ship</span>${skTag('Command')}`, 'Run the checks, write the changelog entry and open a pull request.', skBtn('Add as a Skill', { icon: 'plus', sm: true }), { after: `<span class="row g2" style="margin-top:2px">${skGlyphs(['claude'], { size: 14 })}${skPath('~/.claude/commands/ship.md')}</span>` }), skRow(`<span>explain</span>${skTag('Command')}`, 'Explain the selected code to a newcomer.', skBtn('Add as a Skill', { icon: 'plus', sm: true }), { after: `<span class="row g2" style="margin-top:2px">${skGlyphs(['codex'], { size: 14 })}${skPath('~/.codex/prompts/explain.md')}${skTag('deprecated by Codex', 'ph')}</span>` }), skRow('<span>design-board</span>', SK_SKILLS['design-board'], skBtn('Add to agentZ', { icon: 'plus', sm: true }), { after: `<span class="row g2" style="margin-top:2px">${skGlyphs(['claude', 'codex'], { size: 14 })}${skPath('~/.claude/skills · ~/.codex/skills')}</span>` })])}${skNote('A command becomes a skill only you call (disable-model-invocation: true), as /ship in every agent.')}`, { w: 760 }),
    },
    {
      key: 'B', name: 'Translate both into every agent’s format', from: 'new',
      desc: 'Settings gets Commands and Subagents pages beside Skills. agentZ writes each into every account in its agent’s format: commands as Markdown, TOML or skills; subagents as Claude’s Markdown, Codex’s TOML (<code>developer_instructions</code>), Devin’s and Qoder’s Markdown.',
      good: 'Everything you set up once reaches every agent.', cost: 'Lossy: tool names, models and permissions don’t translate (a Claude subagent limited to Read and Grep means nothing to Codex); two more pages to build and keep.',
      mock: () => skPiece(`${skLead('Subagents', skBtn('Add Subagent', { icon: 'plus', ghost: true }))}${skCard([skRow('<span>code-reviewer</span>', 'Reviews a diff for bugs. Use after every change.', `${skDd('Every account')}<span class="ibtn">${ic('trash', 'sm')}</span>`, { after: `<span class="sm ph">Written as ${skPath('agents/code-reviewer.md')} for Claude, Devin, Qoder · ${skPath('agents/code-reviewer.toml')} for Codex · tools: Read, Grep ${skTag('Claude only', 'warn')}</span>` })])}${skLead('Where each agent finds them')}<div class="card">${SK_SUBAGENT_FORMATS.map(([kind, path, fields], index) => `<div class="row g2" style="padding:6px 12px;${index ? 'border-top:1px solid var(--bv)' : ''}">${skGlyph(kind)}${skPath(path, 't')}<span class="sm ph">${fields}</span></div>`).join('')}</div>`, { w: 760 }),
    },
    {
      key: 'C', name: 'A’s commands, and subagents where the format matches', from: 'new',
      desc: 'As A for commands. agentZ’s own subagents are Markdown with only a name, description and instructions, the part most agents share; agentZ links them into the accounts of Claude, Devin, Qoder and Antigravity, and writes a TOML twin for Codex. Fields beyond those (tools, model) stay out.',
      good: 'Simple subagents reach every agent, nothing lossy because nothing agent-specific is kept.', cost: 'A page to build for subagents that can’t set tools or models; Claude-specific ones stay Claude’s.',
      mock: () => skDiagram(skFlow(skBox('file', 'agentZ’s subagents', `${skPath('subagents/code-reviewer.md')}<br>name · description · instructions`, { w: 230, accent: true }), skArrow('linked, as is', { w: 110 }), skBox('users', 'Claude · Devin · Qoder · Antigravity', 'their agents/ folder in each account', { w: 240 }), skArrow('TOML twin', { w: 90 }), skBox('users', 'Codex', `${skPath('agents/code-reviewer.toml')}`, { w: 150 })), { h: 170 }),
    },
    {
      key: 'D', name: 'Neither; show them on each agent’s page', from: 'new',
      desc: 'Nothing is shared. Each agent’s page lists its commands and subagents read-only, so you know what it brings.',
      good: 'Nothing to translate or keep in sync.', cost: 'Commands you use daily in Claude Code don’t exist for Codex in agentZ.',
      mock: () => skPiece(`${skLead('Claude Agent’s own')}${skCard([skRow(`<span>/ship</span>${skTag('Command')}`, '~/.claude/commands/ship.md', ''), skRow(`<span>code-reviewer</span>${skTag('Subagent')}`, '~/.claude/agents/code-reviewer.md', '')])}`),
    },
  ],
});
