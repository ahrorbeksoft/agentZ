# Skills sharing: plan

The technical side of the round in this folder, for the options it recommends (and the likely
alternates where they change the work). The board decides; this says where each part would
live, which requests and events it adds, what each agent reads, and how it's tested. Written
December 14, 2026 against `main` at `faba3065`.

## What there is today

- **agentZ's skills** (`agentz_server::skills`, `server/skill_requests.rs`,
  `agentz_protocol::skills`): folders with a `SKILL.md` in `skills/` in the data directory.
  `Request::{AddSkill, CreateSkill, DeleteSkill, SetSkillKeptOff}`; `Event::Skills(Vec<Skill>)`
  with each skill's `skipped` (`SkippedSkill { agent_id, account, own }`) and `kept_off`.
  `skills::sync(folder, skills, targets)` links each skill on its own into each
  `SkillTarget::folder` (the first of the agent's `AgentDescription::skills_folders` that
  isn't `~/.agents/skills`, from `AgentDescription::skill_folders`), skips it where an
  `other_folders` entry has a skill of the name, and removes only links into `skills/`.
- **Descriptions** (`accounts/{claude,codex,devin,grok,antigravity,qoder}.rs`,
  `accounts/descriptions.rs`): `home_variables`, `skills_folders`, `outside_skills_folders`,
  `SHARED_SKILLS_FOLDER` (`.agents/skills`), `external_home()`/`external_path()` (the agent's
  own home, where its CLI lives; agentZ no longer runs agents there and removes its links
  from it).
- **Shared** (the app: `shared_settings.rs`, `shared_settings/skill_files.rs`,
  `Machines::sync_shared_settings`): `SharedSkill { name, description, revision }`, files in
  the app's `shared-skills/`; `list_steps` turns Shared into `AddSkill`/`DeleteSkill` requests
  per machine; `MachineSharing::skills_given` notes what each was given.
- **Account sync's pull** (`agentz_protocol::network::NetworkHello::SyncedLogin`,
  `agentz_client::network::pull_synced_login`, `server/account_sync/`): a target's server
  connects to the source's network listener, TLS pinned to the source's key, with a token the
  source keeps per target. The model for a server pulling Shared (topic 10 B).
- **agentZ's instructions** (`orchestration_instructions.rs`): `prompt_instructions` and
  `mcp_instructions`, sent with a thread's prompts. The model for topics 3 D, 5 D and 6 B.
- **Project settings** (`settings_page/project_page.rs`): Project, Repository, the copy's
  machine, Checkouts, Design defaults, Danger. A Skills section would sit after Repository.

## What each agent reads (from their docs, December 2026)

| Agent | User skills | Project skills | User instructions | Commands | Subagents |
|---|---|---|---|---|---|
| Claude Code | `$CLAUDE_CONFIG_DIR/skills` | `.claude/skills` | `$CLAUDE_CONFIG_DIR/CLAUDE.md` | `commands/` (merged into skills) | `agents/*.md` |
| Codex | `~/.agents/skills`; 0.173 still reads `$CODEX_HOME/skills` | `.agents/skills` | `$CODEX_HOME/AGENTS.md` | `prompts/` (deprecated) | `$CODEX_HOME/agents/*.toml` |
| Devin | `~/.config/devin/skills`, `~/.agents/skills`, `~/.claude/skills`, others | `.devin/`, `.agents/`, `.claude/`, `.codex/`, `.github/skills` | `~/.config/devin/AGENTS.md`, `~/.claude/CLAUDE.md` | skills only | `~/.config/devin/agents/` |
| Grok Build | `$GROK_HOME/skills`, `~/.agents/skills` | `.grok/skills` (+ Claude's, paths unstated) | in `$GROK_HOME` (name unstated) | skills, `~/.agents/commands` | `.grok/agents/` |
| Antigravity | `.gemini/config/skills`, `.gemini/antigravity-cli/skills` | `.agents/skills` (one level deep) | `.gemini/AGENTS.md`, `GEMINI.md` | workflows (deprecated) | `.agents/agents/` |
| Qoder | `$QODER_CONFIG_DIR/skills` | `.qoder/skills` | `$QODER_CONFIG_DIR/AGENTS.md` | `commands/*.md` | `agents/*.md` |

Sources: code.claude.com/docs/en/{skills,memory,sub-agents}, learn.chatgpt.com/docs/{build-skills,
agent-configuration/agents-md,custom-prompts,agent-configuration/subagents},
docs.devin.ai/cli/extensibility/skills/overview, docs.grok.com/build/features/*,
antigravity.google/docs/customization-discovery, docs.qoder.com/cli/{Skills,memory,commands,
subagent}. Unverified: Grok's user instructions file and whether it reads `.claude/skills`;
that `CLAUDE_CONFIG_DIR` moves `CLAUDE.md` (it moves the rest of `~/.claude`; the plan's first
step checks it by reading Claude Code's code, never by prompting it). Codex's
`codex-home-skills` root is in its 0.173 binary; its docs no longer name it, so it may go
(topic 13 A watches for that).

## Rules this keeps

- agentZ never writes into an agent's real home (`external_home()`) or `~/.agents/skills`.
  Scanning them (topic 1) only reads, and never opens a login file: the scanner reads only
  `SKILL.md` frontmatter under the skills folders the descriptions name, and commands and
  subagent folders for topic 7, nothing else in a home.
- Topic 1 E (Move) and any write into those folders needs the user's exception first; the
  plan doesn't build it unless picked.
- Tests never touch the real home: every function that looks at the user's home takes it as a
  parameter (today `util::paths::home_dir()` is read inside `skill_folders`; the scanner and
  `skill_folders` get a `user_home: &Path` argument, and tests pass a temporary folder).

## Topic 1 A + B: found skills, and skills folders

- **Server.** `skills/found.rs`: `scan(user_home, descriptions, accounts) -> Vec<FoundSkill>`.
  For each installed agent with a description: `external_path` of each `skills_folders`
  entry and each `outside_skills_folders` entry, plus each account's own skills folder
  (entries that aren't agentZ's links). A `FoundSkill { name, description, places:
  Vec<FoundPlace { agent_id, account: Option<AccountId>, path, resolved: Option<PathBuf> }>,
  in_agentz: Option<Sameness> }` (`Same`/`Differs` by hashing the files as the skills CLI's
  `computedHash` does: sorted relative paths, sizes and bytes, CRLF as LF). Read on request
  (`Request::FindSkills` → `Response::FoundSkills`), not on a timer.
- **Add to agentZ** is `Request::AddSkill` with the files read on the server
  (`Request::AdoptSkill { path }`, refused unless `path` is one `scan` returned), so nothing
  travels through the app. **Replace…** deletes then adopts.
- **Skills folders (B).** `skills.json` gains `folders: Vec<SkillsFolder { path }>`
  (`#[serde(default)]`). `skills::sync` first reconciles `skills/` with them: each skill in a
  folder is a link `skills/<name> → <folder>/<name>` (marked as a folder's by its target's
  parent), added and removed as the folder changes; a name agentZ already has as its own
  wins and the row says so. `Skill` gains `from_folder: Option<PathBuf>`; such rows have no
  Delete. `Request::{AddSkillsFolder(path), RemoveSkillsFolder(path)}`. The server watches
  each folder (notify, as `agent_settings` watches files) to rerun the sync.
  `skills::read` (Shared's) follows the top link, so a folder's skill can still go to Shared.
- **App.** `settings_page/skills.rs` gets the folder rows and the “Found in your agents”
  section (`settings_page/skills/found.rs`, t3code's filter as a `SettingsSelect`); Add Skill
  gets Add a Skills Folder… (a folder picker on This Mac; a typed path on another machine).
- **Tests** (`agentz_server` `tests/skills_found.rs`): the mock's description gets
  `"skills_folders": [".mock/skills"]` and `"outside_skills_folders": [".agents/skills"]`
  with a temporary user home; write skills into the temp home's `.mock/skills`,
  `.agents/skills` and an account's `.mock/skills`; `FindSkills` lists them with their places
  and `Same`/`Differs`; `AdoptSkill` copies one and the next sync skips it for the agent whose
  own it is; a path outside the scan is refused. A folder's skills appear and disappear as
  the temp folder changes, and removing the folder removes only its links.

## Topic 2 B: skills made in threads

- After each turn (`Server::thread_changed` on `idle`), list the account's own skills folder;
  new entries (not agentZ links, not seen before; kept per account in `skills.json`'s
  `seen_in_accounts`) become an `Entry::Notice`-like thread notice with `Add to agentZ`
  (`Request::AdoptSkill`) and Dismiss. A as the scan above.
- **Tests:** the mock gets a `make-skill <name>` prompt that writes
  `$MOCK_HOME/.mock/skills/<name>/SKILL.md`; the thread shows the notice once, and adopting
  links it into the other accounts.

## Topic 3 B: a project's skills in the checkout

- **Server.** `workspaces/project_skills.rs`: for a project with the switch on (kept in the
  project's settings, `#[serde(default)]`), compute the project skill folders every installed
  agent reads (a new `project_skills_folders` in each description: Claude `.claude/skills`,
  Codex and Antigravity `.agents/skills`, Qoder `.qoder/skills`, Grok `.grok/skills`, Devin
  none needed). For each skill found in any of them, link it into the others with a relative
  link, skipping names already there, and add each link's path to `.git/info/exclude` (the
  common dir's, so worktrees share it) between `# agentZ project skills` markers. Rerun when
  a thread starts in the checkout, when a worktree or pasture is made
  (`workspaces/checkouts.rs`, `pastures.rs`), and on the switch. Off removes only agentZ's
  links (relative links whose target is another project skill folder, listed between the
  markers) and the markers.
- **Protocol.** `Request::SetProjectSkills { project, on }`; the project snapshot carries the
  project's skills with each one's folder and the agents that read it.
- **App.** A Skills section in `project_page.rs` after Repository.
- **Tests:** a temporary git repo with `.claude/skills/deploy` and `.agents/skills/db-migrate`;
  on links each into the other, `git status --porcelain` stays empty, a worktree gets them,
  off removes them and leaves the repo's own files; a mock agent with
  `project_skills_folders: [".mock/skills"]` gets both linked there.

## Topic 4 A: a terminal on an account

- `Request::StartTerminal` gains `account: Option<AgentAccount>`; the server builds the
  environment with `AgentDescription::apply` for that account's home (as `agent_command`
  does, login variables stripped, the account's key or synced login added), then runs the
  agent's CLI (a new `cli` in the description: `claude`, `codex`, `devin`, `grok`, `agy`,
  `qodercli`) in the shell. The picker's Terminal submenu lists the accounts. Refused for an
  agent without accounts (`Server::runs_on`).
- **Tests:** the mock's description names `cli` as the mock script; a terminal on account 1
  sees `MOCK_HOME` pointing at `accounts/mock/1` (the mock's `--status` prints it) and none
  of the login variables.

## Topic 5 C: instructions

- **Server.** `instructions.rs`: `instructions.md` in the data directory, and the switch in
  `instructions.json`. Each description gets `instructions_file` (Claude `CLAUDE.md`, Codex
  `AGENTS.md`, Devin `.config/devin/AGENTS.md`, Antigravity `.gemini/AGENTS.md`, Qoder
  `AGENTS.md`, Grok left out until its file is known). A sync like `skills::sync` writes each
  account's file: for Claude a file of `@<data>/instructions.md` and, with the switch, the
  `@` of `external_path(instructions_file)`; for the others the two joined, rewritten when
  either changes (agentZ marks its own file with a first line `<!-- agentZ: … -->` and never
  overwrites a file without it, so an agent's own edits there are kept and the row warns).
- **Protocol.** `Request::SetInstructions { text, also_agents_own }`, `Event::Instructions`.
  Shared carries the text as it carries thread titles.
- **App.** Settings › Instructions (`settings_page/instructions.rs`) under Agents, with the
  machine/Shared picker.
- **Tests:** a mock description with `instructions_file: ".mock/AGENTS.md"`; setting the text
  writes it into each account; the switch appends the temp user home's own file; a file
  without agentZ's mark isn't touched. The mock gets an `instructions-file` prompt that
  echoes its home's file, so a thread test sees the text arrive.

## Topic 6 B: a project's other instructions file

- `orchestration_instructions::prompt_instructions` gains the thread's folder and the agent's
  description; when the folder has `CLAUDE.md` but no `AGENTS.md` and the agent's
  `project_instructions` (new: Codex, Antigravity, Qoder `AGENTS.md`) don't include it, it
  adds the line. Unit tests on the function; the mock's `instructions` prompt shows it.

## Topic 7 A: commands as skills

- The scanner of topic 1 also reads each description's `commands_folders` (Claude
  `commands`, Codex `prompts`, Qoder `commands`) and returns them as `FoundSkill` with
  `kind: Command`. Adopting one writes a skill whose frontmatter is the command's name, its
  `description` (or first line), and `disable-model-invocation: true`, with the body as is
  (`skills::create`). Tests: a temp home's `.mock/commands/ship.md` adopts into
  `skills/ship/SKILL.md` with the flag.

## Topic 8 A and 9 A: GitHub sources and updates

- **Server.** `skills/github.rs`: resolve `owner/repo[/path][@ref]` with the GitHub API
  (`GET /repos/{o}/{r}/git/trees/{ref}?recursive=1`, anonymous, then the machine's `gh auth
  token` if `gh` is installed, never a token agentZ stores), list folders with a `SKILL.md`
  (or a `.claude-plugin/marketplace.json`'s `skills`), download the chosen ones as a tarball
  of the commit (`/tarball/{sha}`), and add them with `skills::add`. `skills.json` keeps
  `source: Option<SkillSource { repo, path, ref_name, commit, tree_sha, files_hash, pinned }>`.
  A daily check (and on `Request::CheckSkillUpdates`) compares the folder's tree SHA; `Skill`
  gains `update: Option<SkillUpdate { commit, behind }>` and `edited: bool` (files hash
  differs). `Request::{ListRepoSkills, AddRepoSkills, UpdateSkill { keep_changes }, PinSkill}`.
  The base URL comes from `AGENTZ_GITHUB_API_URL`, so tests point it at a fake server (as
  `releases::test_support` does), never at GitHub.
- **App.** Add from GitHub… dialog (`settings_page/skills/github.rs`), the source tag, the
  Update button and the ⋯ menu.
- **Tests:** a fake GitHub (trees, tarball) with two skills; listing, adding one, a new
  commit shows `update`, updating replaces files, an edited skill asks (`keep_changes`), a
  pinned one never shows an update.

## Topic 10 B: Shared on This Mac's server

- **Move Shared** from `AppSettings::shared` and the app's `shared-skills/` to a home server
  (This Mac's): `shared/settings.json` and `shared/skills/` in its data directory. The app
  reads and edits it with requests to that server (`Request::{SharedSettings, SetShared…}`,
  `Event::Shared`); a browser already keeps its Shared on its first machine
  (`browser_file_requests.rs`), which this generalizes. Existing users' Shared is moved by
  the app on first connect (data, not a migration of format).
- **Pull.** `NetworkHello::SharedSettings { token, have: BTreeMap<String, u64> }` answered with
  `NetworkWelcome::Shared { changes }` (skills by revision, with files), the token per machine
  kept in `shared/machines.json` (0600) and handed to each machine by the app
  (`Request::SetSharedSource { machine, address, key, token }`, as account sync's
  `agentz-sync-source.json`). Each following server pulls on start, every 15 minutes, before
  a thread starts if its last pull is older than that, and applies `list_steps` itself
  (moved from the app to `agentz_server::shared`).
- **Tests:** two in-process servers as account sync's tests run them
  (`tests/account_sync.rs`): a skill added on the home server reaches the other with no app
  connected; a revoked token is refused; a machine with its own skill of the name follows
  topic 12's pick.

## Topics 11 A and 12 B: Move to Shared, and conflicts

- **Move to Shared**: `Request::ReadSkill(name)` (the files, as `skills::read`) on the
  machine, then Shared's add, then the machine's skill is recorded as given
  (`skills_given`), so `list_steps` sees nothing to do there.
- **Conflicts**: `list_steps` returns `ListStep::Conflict { name }` where the machine's own
  skill of the name isn't one it was given and its files hash differs; the app shows the row
  on Shared's page; Keep records `MachineSharing::kept_own`, Use Shared's proceeds. Unit tests
  in `shared_settings` tests; an app test (`settings_page/skills/tests.rs`) for the row.

## Topic 13 A and B

- **A**: after `available_commands_update`, compare skill names agentZ linked for the account
  with the commands the agent listed, for agents whose description says it lists skills there
  (`lists_skills_as_commands`, Claude Agent's); a missing one sets `SkippedSkill`-like
  `not_loaded` with the agent's version. The mock gets `MOCK_LISTS_SKILLS` to add the skills
  in its `.mock/skills` to `availableCommands`; tests drop one to see the line.
- **B**: per project, `kept_off_skills: Vec<String>`, sent in the project's instructions.

## Order

1. `user_home` parameter through `skill_folders` (tests' safety), and checking where Claude
   Code reads `CLAUDE.md` under `CLAUDE_CONFIG_DIR`.
2. Topic 1 (scan, adopt, folders) and 2; 7 A rides on the scanner.
3. Topic 3 B and 4 A.
4. Topic 5, then 6.
5. Topics 8 and 9.
6. Topic 10 B (the biggest: Shared moves), then 11 and 12.

Each step updates `docs/architecture.md`'s Settings › Skills and Shared sections, and
AGENTS.md's mock agent notes for the new prompts and variables.
