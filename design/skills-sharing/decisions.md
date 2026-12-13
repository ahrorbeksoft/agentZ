# Sharing skills and setup across agents, projects and machines: design decisions

Picked on the design board (`design/skills-sharing/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Agents’ own skills: bring them in, or show them: Not decided yet

*Skills your agents already have*

**Today:** Settings › Skills lists only agentZ’s own skills (`skills/` in the machine’s data folder). The agents’ own folders (`~/.claude/skills`, `~/.codex/skills`, `~/.config/devin/skills`, `~/.grok/skills`, `~/.qoder/skills`, `~/.gemini/config/skills`) reach only the CLIs run outside agentZ, since each account has its own home. `~/.agents/skills` is read by Codex, Devin, Grok and Qoder whatever their home, but not by Claude or Antigravity. agentZ reads those folders only to skip its own skill where an agent has one of the same name, and never writes into them.

## 2. Skills an agent makes in a thread: Not decided yet

*Skills your agents already have*

**Today:** An agent’s own skill tools write into its home, which in agentZ is the account’s folder. agentZ links its skills into that folder too but never lists what else is there, so such a skill is invisible in Settings and reaches one account.

## 3. A project’s skills, for every agent: Not decided yet

*Projects and terminals*

**Today:** agentZ does nothing with a repo’s skills: each agent reads its own project folders from the thread’s folder (the table: `.claude/skills` reaches Claude and Devin; `.agents/skills` Codex, Devin and Antigravity; Qoder only `.qoder/skills`; Grok its `.grok/skills`, and Claude’s too by its docs, which don’t name the paths). Zed loads `.agents/skills` only from worktrees you trust, since a cloned repo’s skill can carry hostile instructions.

## 4. Agent CLIs you run in agentZ terminals: Not decided yet

*Projects and terminals*

**Today:** Terminals are plain shells with your environment. The agent picker’s Terminal replaces a draft with one. agentZ gives its skills and MCP servers only to threads’ agents, on agentZ’s accounts.

## 5. Your own instructions, for every agent: Not decided yet

*Beyond skills*

**Today:** agentZ gives agents only its own instructions (orchestration, sent with a thread’s prompts). An account’s home starts empty but for the settings files “Copy settings from” copies, which never include an instructions file. Zed moved its Rules library into one global `AGENTS.md` (its config folder), loaded in every conversation.

## 6. A project’s CLAUDE.md and AGENTS.md: Not decided yet

*Beyond skills*

**Today:** agentZ does nothing with a project’s instructions files: each agent reads its own names (Codex `AGENTS.md`; Antigravity `AGENTS.md` and `GEMINI.md`; Qoder `AGENTS.md`; Devin and Grok both; Claude `CLAUDE.md`, else `AGENTS.md`).

## 7. Slash commands and subagents: Not decided yet

*Beyond skills*

**Today:** agentZ shares neither. Most agents are folding commands into skills: Claude Code merged `commands/` into skills (a skill wins a clash), Codex deprecated its prompts for skills, Antigravity its workflows. Subagent files differ: Markdown with frontmatter for most (each with its own fields for tools and models), TOML for Codex. agentZ’s own subthreads already hand work to any agent.

## 8. Adding skills from GitHub or a catalog: Not decided yet

*Where skills come from*

**Today:** Add from Folder… (a folder on this Mac, up to 32 MB, without `.git`) or Create a Skill. To add a repo’s skill you clone it, then add its folder; agentZ keeps no note of where it came from. Neither Zed nor t3code installs skills from anywhere.

## 9. Keeping skills from GitHub up to date: Not decided yet

*Where skills come from*

**Today:** agentZ keeps no source or version: a skill is its files. Shared marks each skill with a revision (when its files were written) only to know which machines need it again. Claude Code updates official marketplaces by itself (after a random delay, at most 10 minutes) and others on request; the skills CLI and `gh skill update` compare the folder’s git tree with GitHub’s; `gh skill` skips skills pinned to a commit and asks before overwriting edits.

## 10. Shared skills while the app is closed: Not decided yet

*Across your machines*

**Today:** Shared lives in the app: its skills’ files in `shared-skills/` in the app’s data folder (a browser keeps them on the first machine it paired with). While connected, the app gives each machine that uses shared settings what’s new or changed, one request per skill (a skill by its revision), and notes what each was given. Machines never talk to each other except for account sync, whose target pulls the login from its source over the source’s network listener (TLS pinned to the source, a token per target) when the app is closed.

## 11. A machine’s own skill, given to every machine: Not decided yet

*Across your machines*

**Today:** A machine’s own skills stay on it. To give one to every machine you’d download its folder and Add from Folder… on Shared. Shared’s Add from Folder… reads a folder on this Mac (in a browser, the browser’s folder picker).

## 12. When Shared and a machine both have a skill of one name: Not decided yet

*Across your machines*

**Today:** Shared’s replaces the machine’s skill of the same name, quietly (“what’s new or changed replaces the machine’s of its name”), and the row is then tagged Shared. The agents’ own skills work the other way: an agent that has a skill of a name keeps its own, and agentZ’s row says so.

## 13. Smaller things worth having: Not decided yet

*Also found · pick any*

**Today:** Settings › Skills lists agentZ’s skills with the accounts menu and a warning line where an agent keeps its own. Nothing checks that an agent actually loads them, and a project can’t turn any off.
