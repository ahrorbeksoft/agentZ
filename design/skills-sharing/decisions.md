# Sharing skills and setup across agents, projects and machines: design decisions

Picked on the design board (`design/skills-sharing/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Agents’ own skills: bring them in, or show them: C. Import once: one dialog, all at once

*Skills your agents already have*

**Today:** Settings › Skills lists only agentZ’s own skills (`skills/` in the machine’s data folder). The agents’ own folders (`~/.claude/skills`, `~/.codex/skills`, `~/.config/devin/skills`, `~/.grok/skills`, `~/.qoder/skills`, `~/.gemini/config/skills`) reach only the CLIs run outside agentZ, since each account has its own home. `~/.agents/skills` is read by Codex, Devin, Grok and Qoder whatever their home, but not by Claude or Antigravity. agentZ reads those folders only to skip its own skill where an agent has one of the same name, and never writes into them.

**C. Import once: one dialog, all at once** (from Antigravity’s one-time import from Claude Code; Droid’s “Import from Claude”): Add Skill gets Import from Agents…: a dialog lists every skill found, grouped by the agent whose folder it’s in, each with a checkbox (those agentZ has already are greyed). Import copies the checked ones in. Nothing is shown afterwards; run it again for new ones.

## 2. Skills an agent makes in a thread: B. A’s list, and agentZ offers it in the thread

*Skills your agents already have*

**Today:** An agent’s own skill tools write into its home, which in agentZ is the account’s folder. agentZ links its skills into that folder too but never lists what else is there, so such a skill is invisible in Settings and reaches one account.

**B. A’s list, and agentZ offers it in the thread** (from new (as the thread shows a changed file)): As A, and when a turn leaves a new skill in the account’s folder, the thread says so under the turn: “Claude made the skill pdf, which only Claude Agent on Work loads.” with Add to agentZ (every agent and account) and Dismiss.

## 3. A project’s skills, for every agent: B. Links in the checkout, hidden from git, from Project settings

*Projects and terminals*

**Today:** agentZ does nothing with a repo’s skills: each agent reads its own project folders from the thread’s folder (the table: `.claude/skills` reaches Claude and Devin; `.agents/skills` Codex, Devin and Antigravity; Qoder only `.qoder/skills`; Grok its `.grok/skills`, and Claude’s too by its docs, which don’t name the paths). Zed loads `.agents/skills` only from worktrees you trust, since a cloned repo’s skill can carry hostile instructions.

**B. Links in the checkout, hidden from git, from Project settings** (from new (the skills CLI’s project links; Zed’s trust before loading)): Project settings gets a Skills section: the project’s skills, by folder, with the agents that load each, and a switch “Give every agent this project’s skills” (off at first, since it trusts the repo). On, agentZ links each skill into the folders the other agents read, inside the checkout (`.agents/skills/deploy → ../../.claude/skills/deploy`, `.qoder/skills/…`), lists those links in `.git/info/exclude` so git never shows them, and makes them again in each new worktree or pasture. A skill whose name the other folder already has is left alone.

## 4. Agent CLIs you run in agentZ terminals: A. A terminal on an account

*Projects and terminals*

**Today:** Terminals are plain shells with your environment. The agent picker’s Terminal replaces a draft with one. agentZ gives its skills and MCP servers only to threads’ agents, on agentZ’s accounts.

**A. A terminal on an account** (from new (the agent picker’s Terminal, with accounts as threads have them)): The agent picker’s Terminal gets a submenu per agent with its accounts: Claude Code on Work opens a terminal running `claude` with that account’s home variables (`CLAUDE_CONFIG_DIR=…/accounts/claude-acp/1`), so it has the account’s login, agentZ’s skills and the account’s settings, and `claude --resume` lists that account’s sessions. A plain Terminal stays your own shell.

## 5. Your own instructions, for every agent: C. agentZ’s text, then each agent’s own file

*Beyond skills*

**Today:** agentZ gives agents only its own instructions (orchestration, sent with a thread’s prompts). An account’s home starts empty but for the settings files “Copy settings from” copies, which never include an instructions file. Zed moved its Rules library into one global `AGENTS.md` (its config folder), loaded in every conversation.

**C. agentZ’s text, then each agent’s own file** (from A and B together; Claude’s @imports): A’s page, plus a switch “Also load each agent’s own instructions”. Each account then loads agentZ’s text first and its agent’s own file after: Claude’s `CLAUDE.md` in the account is two imports (`@…/agentZ/instructions.md`, `@~/.claude/CLAUDE.md`); for agents without imports agentZ writes the two joined, again whenever either changes.

## 6. A project’s CLAUDE.md and AGENTS.md: B. agentZ tells the others to read it

*Beyond skills*

**Today:** agentZ does nothing with a project’s instructions files: each agent reads its own names (Codex `AGENTS.md`; Antigravity `AGENTS.md` and `GEMINI.md`; Qoder `AGENTS.md`; Devin and Grok both; Claude `CLAUDE.md`, else `AGENTS.md`).

**B. agentZ tells the others to read it** (from new (agentZ’s instructions with a thread’s prompts)): When a thread’s agent doesn’t read the project’s instructions file by itself, agentZ’s instructions add “This project’s instructions are in CLAUDE.md; read it first.” Nothing in the repo changes.

## 7. Slash commands and subagents: A. Commands become skills; subagents stay each agent’s

*Beyond skills*

**Today:** agentZ shares neither. Most agents are folding commands into skills: Claude Code merged `commands/` into skills (a skill wins a clash), Codex deprecated its prompts for skills, Antigravity its workflows. Subagent files differ: Markdown with frontmatter for most (each with its own fields for tools and models), TOML for Codex. agentZ’s own subthreads already hand work to any agent.

**A. Commands become skills; subagents stay each agent’s** (from Zed’s Rules-to-skills move; Claude Code and Codex folding commands into skills): “Found in your agents” (topic 1) lists commands too, tagged Command. Adding one makes an agentZ skill of it with `disable-model-invocation: true`, so only you call it, as a slash command (Zed turned its non-default Rules into such skills). Subagents aren’t shared: each agent keeps its own, and agentZ’s subthreads cover handing work across agents.

## 8. Adding skills from GitHub or a catalog: A. Add from GitHub…: a repo, its skills, checked

*Where skills come from*

**Today:** Add from Folder… (a folder on this Mac, up to 32 MB, without `.git`) or Create a Skill. To add a repo’s skill you clone it, then add its folder; agentZ keeps no note of where it came from. Neither Zed nor t3code installs skills from anywhere.

**A. Add from GitHub…: a repo, its skills, checked** (from gh skill install; the skills CLI (npx skills add owner/repo)): Paste `anthropics/skills` or a URL (a branch or folder in it too). agentZ’s server fetches it and lists the skills inside (every folder with a `SKILL.md`, or those a marketplace file names), each with a checkbox. Added skills keep where they came from (repo, folder, branch, commit and the folder’s git tree), shown as a tag on the row, for updates (topic 9). A private repo uses the machine’s `gh` or git login.

## 9. Keeping skills from GitHub up to date: A. “Update available” with an Update button

*Where skills come from*

**Today:** agentZ keeps no source or version: a skill is its files. Shared marks each skill with a revision (when its files were written) only to know which machines need it again. Claude Code updates official marketplaces by itself (after a random delay, at most 10 minutes) and others on request; the skills CLI and `gh skill update` compare the folder’s git tree with GitHub’s; `gh skill` skips skills pinned to a commit and asks before overwriting edits.

**A. “Update available” with an Update button** (from gh skill update; the skills CLI’s check): Each server checks its GitHub skills once a day and when the Skills page opens (the folder’s git tree, as `gh skill update` does). A row with news says “Update available” with Update. A skill you edited since adding it (its files no longer match what was added) asks first: Replace, or Keep My Changes (which stops it following). The row’s ⋯ has Pin to This Version.

## 10. Shared skills while the app is closed: B. This Mac’s server keeps Shared; the others pull it

*Across your machines*

**Today:** Shared lives in the app: its skills’ files in `shared-skills/` in the app’s data folder (a browser keeps them on the first machine it paired with). While connected, the app gives each machine that uses shared settings what’s new or changed, one request per skill (a skill by its revision), and notes what each was given. Machines never talk to each other except for account sync, whose target pulls the login from its source over the source’s network listener (TLS pinned to the source, a token per target) when the app is closed.

**B. This Mac’s server keeps Shared; the others pull it** (from account sync’s pull (design/account-sync topic 8 A)): Shared moves from the app to one machine’s server, This Mac’s (where it was made). The app edits it there. Other servers that use shared settings ask that server for what’s new over its network listener, as account sync’s targets do (TLS pinned to This Mac, a token per machine that the app hands out, as it does a sync target’s): when they start, every 15 minutes, and before a thread starts if they haven’t lately. With the app open, it still pushes at once.

## 11. A machine’s own skill, given to every machine: A. “Move to Shared” in the row’s menu

*Across your machines*

**Today:** A machine’s own skills stay on it. To give one to every machine you’d download its folder and Add from Folder… on Shared. Shared’s Add from Folder… reads a folder on this Mac (in a browser, the browser’s folder picker).

**A. “Move to Shared” in the row’s menu** (from new (Settings rows’ ⋯ menus)): A machine’s own skill gets a ⋯ with Move to Shared: the app reads its files from that machine (as Shared’s skills are read today), adds it to Shared, and the machine’s copy becomes the one Shared gives it (tagged Shared). Every other machine that uses shared settings gets it.

## 12. When Shared and a machine both have a skill of one name: B. Ask once, with a comparison

*Across your machines*

**Today:** Shared’s replaces the machine’s skill of the same name, quietly (“what’s new or changed replaces the machine’s of its name”), and the row is then tagged Shared. The agents’ own skills work the other way: an agent that has a skill of a name keeps its own, and agentZ’s row says so.

**B. Ask once, with a comparison** (from new): Before replacing it, the app asks on Shared’s page: “devbox1 has its own review, different from Shared’s.” with Compare (the two `SKILL.md`s side by side), Keep devbox1’s (it stays devbox1’s own; Shared’s isn’t given there) and Use Shared’s.

## 13. Smaller things worth having: A. Check that each agent really loads agentZ’s skills + B. Turn skills off for a project

*Also found · pick any*

**Today:** Settings › Skills lists agentZ’s skills with the accounts menu and a warning line where an agent keeps its own. Nothing checks that an agent actually loads them, and a project can’t turn any off.

**A. Check that each agent really loads agentZ’s skills** (from new (ACP’s available commands, which Claude Agent fills with its skills)): agentZ links into the folder each agent’s description names, but agents move them: Codex’s docs now name only `~/.agents/skills`, though Codex 0.173 still reads `$CODEX_HOME/skills` (its binary has a `codex-home-skills` root). When an agent’s session lists its commands (Claude Agent lists skills there), agentZ compares them with what it linked; one missing shows a line on its row: “Codex 0.180 doesn’t load agentZ’s skills.”

**B. Turn skills off for a project** (from t3code’s per-project skill switches (DisabledSkills project override)): Project settings’ Skills section lists agentZ’s skills with a switch each, on at first: off keeps that skill out of the project’s threads: agentZ’s instructions there tell the agent not to use it, since the account’s folder, shared with other projects, keeps its link.
