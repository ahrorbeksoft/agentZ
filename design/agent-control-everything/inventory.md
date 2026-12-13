# Agents controlling agentZ: inventory

Every user-facing setting and action in agentZ on December 14, 2026, with the `Request` the app
sends for it today (`crates/agentz_protocol/src/request.rs` and its sub-requests), whether one of
agentZ's 36 agent-control tools already does it, and where the setting lives. Paths are in
`crates/app/src/` unless named; `sp/` is `settings_page/`.

## Where things live, and what that means for an agent

An agent's tool call reaches the **server of the machine the thread runs on** (`tools.rs`), and
another machine's server through the app (`tools/relay.rs`, only while an app is open). So:

- **Server (per machine).** Stored in that machine's data directory and changed by a `Request`
  to its server. An agent's tool can send the same request in the server, and reach other
  machines with `machine` as the relayed tools do. Column *Side*: `server`.
- **App, pushed to every server.** Kept in the app's `settings.json` (`AppSettings`) and sent to
  each server as it connects and as it changes (`machines/sync.rs:93`, `:261-377`): auto-archive,
  subthread limit, model preferences, ACP v2, prompt suggestions, continue after restarts,
  native subagents, design defaults, the page theme, `SetPeers`, and Shared's titles, cleanup
  rules, skills and MCP servers for machines that follow Shared. **A server changing one of
  these itself is overwritten by the app's next push.** They must be changed in the app.
  *Side*: `app → all`.
- **App only.** Never reaches a server: Appearance, Notifications, most of Threads, update
  settings, favorites, the machines list (`AppSettings.machines`), project grouping, Shared's
  membership switches, saved layouts. *Side*: `app`.
- **Neither.** Keep running is a CLI the app runs (`agentz-server service install`, locally
  or over SSH); adding a machine over SSH installs its server over SSH from the app; pairing a
  found machine is a handshake (`NetworkHello::Pair`), not a request. *Side*: `app (CLI)`.

For the last three, the plan (`plan.md`, "App-side settings") has the server ask the app,
the reverse of today's relay. *Tool today*: `—` none, or the tool that does it.

## Settings › General

| Setting / action | Request today | Tool today | Side |
|---|---|---|---|
| Check Now (app update) | none (`Updates::check`) | — | app |
| Download updates automatically | `download_updates` | — | app |
| Combine matching repositories across machines; Combine by | `project_grouping`, `last_combined_grouping` | — | app (servers hear the result in `SetPeers`) |
| Show repository owner | `show_repository_owner` | — | app |
| Shell (Windows) | `SetTerminalShell` (`TerminalShells` reads) | — | server (This computer) |
| Keep running | none: the app runs `agentz-server service install\|uninstall\|status --json` (`boot_service.rs:109`); `ServerStatus` reads | — | app (CLI) → launchd / systemd / login item |
| Continue threads after restarts | `SetContinueAfterRestarts` | — | app → all |
| Experimental › ACP v2 | `SetAcpV2` | — | app → all |
| Experimental › Suggest next prompt | `SetPromptSuggestions` | — | app → all |

## Settings › Appearance and Notifications

| Setting / action | Request today | Tool today | Side |
|---|---|---|---|
| Mode, dark theme, light theme, accent color | `theme_mode`, `dark_theme`, `light_theme`, `accent_color` (+ `SetPageTheme` to all) | — | app (→ all for pages) |
| Text size | `text_size` | — | app |
| Background, picture, soften, opacity | `window_background`, `background_picture`, … | — | app |
| Reduce motion | `reduce_motion` | — | app |
| Volume, sound when finished, sound when input is needed | `sound_volume`, `play_sound_when_*` | — | app |
| Notify when agentZ isn't focused | `notify_when_unfocused` | — | app |
| Permissions (macOS): Screen Recording, Accessibility | `MacPermissions{ask}` + System Settings | — | server (This Mac) + macOS |

## Settings › Threads, Subthreads, Thread titles, Artifacts

| Setting / action | Request today | Tool today | Side |
|---|---|---|---|
| Thread order | `SetThreadOrder` | — | server (This Mac's `state.json`) |
| Use modifier to send, Show thinking, Group working threads, Chats, Usage shown in the composer | `AppSettings` fields | — | app |
| Auto-archive threads | `SetAutoArchive` | — | app → all |
| Agents use their own subagents | `SetNativeSubagents` | — | app → all |
| Where subthreads open | `subthread_open_target` | — | app |
| Subthreads at once | `SetSubthreadLimit` | — | app → all |
| Thread titles: generate, provider, model, effort (Shared) | `shared.title_generation`, then `SetTitleGeneration` to followers | — | app → all |
| Thread titles: one machine's own; Use shared settings | `SetTitleGeneration`; `shared.machines[slug].own` | — | server / app |
| Artifacts: open in the browser | `artifact_auto_open` | — | app |
| Artifacts: variants, include today's, sizes, variants as (and per project) | `SetDesignDefaults` (`design_defaults`, `project_design_defaults`) | — | app → all |

## Settings › Agents (per machine)

| Setting / action | Request today | Tool today | Side |
|---|---|---|---|
| Install / update an agent from the registry | `InstallAgent` | — | server |
| Uninstall an agent | `UninstallAgent` | — | server |
| Refresh the registry | `RefreshRegistry` | — | server |
| Add / change / remove a custom agent | `SaveCustomAgent`, `RemoveCustomAgent` | — | server (`agents/custom.json`) |
| Add an account | `AddAccount` (Cancel: `RemoveAccount`) | — | server |
| Log an account in (methods, key, terminal, page) | `OpenLoginSession`, `Authenticate`, `TerminalLogin`, `OpenLoginPage`, `CancelAuthentication`, `CheckLogin`, `CloseLoginSession` | — | server (the agent's home) |
| Log out, Reauthenticate | `Logout`, `Reauthenticate` | — | server |
| Rename, Use for New Threads, Color | `UpdateAccount{Rename\|MakeDefault\|SetColor}` | — | server |
| Remove account | `RemoveAccount` | — | server (deletes its folder) |
| Refresh usage | `RefreshUsage` | `agentz_usage` reads the last read only | server |
| Use a limit reset | `UseLimitReset` | — | server |
| When a limit is reached | `UpdateAccount{SetAtLimit}` | — | server |
| Copy settings from | `CopyAccountSettings` | — | server |
| Network exit (Direct / a machine) | `SetNetworkExit` here + `Network(GrantExit)` on the exit machine (+ `Network(Set{https_exit})` if off) | — | server ×2 |
| Synced to (account sync) and its route | `AccountSync(AddTarget\|RemoveTarget\|SetRoute)`, then `Export` → `Store` | — | server ×2, app carries logins |
| Long-lived login (Claude setup-token) | `AccountSync(MakeLongLivedLogin)` | — | server (source) |
| Sync Now, Remove from <machine> | `AccountSync(Export\|Pull)`; `AccountSync(RemoveTarget)` + `Network(RevokeExit)` | — | server ×2 |
| Defaults: model, effort, mode; Use shared settings | `UpdateAgentSettings{SetDefaultConfigOption\|SetDefaultMode}`, `UpdateSharedAccountSettings`, `UseSharedAccountSettings` | — | server |
| Models: shown, order, hide deprecated (Shared) | `SetModelPreferences` | `orchestrator_capabilities` reads | app → all |
| Models: an account's own list | `UpdateAgentSettings{SetModels}` | — | server |
| Favorite models | `favorite_models` | — | app |
| Environment variables (account or Shared) | `UpdateAgentSettings{SetEnv}`, `UpdateSharedAccountSettings{SetEnv}` | — | server |
| Threads tab: list and import sessions | `ListAgentSessions`, `ImportAgentSessions` | — | server |

## Settings › Skills and MCP Servers

| Setting / action | Request today | Tool today | Side |
|---|---|---|---|
| Add a skill from a folder; create one | `AddSkill`, `CreateSkill` (Shared: app's `shared-skills/` then `AddSkill` to followers) | — | server / app → all |
| Delete a skill | `DeleteSkill` (Shared: app) | — | server / app → all |
| Keep a skill off accounts | `SetSkillKeptOff` | — | server |
| Add / change an MCP server (local or remote) | `SaveMcpServer` (Shared: `shared.mcp_servers`) | — | server / app → all |
| Delete, switch on/off | `DeleteMcpServer`, `SetMcpServerEnabled` | — | server / app → all |
| Keep a server off accounts | `SetMcpServerKeptOff` | — | server |
| Sign in to a remote MCP server | being designed in `design/mcp-auth` | — | (that round) |
| Use shared settings (per machine) | `shared.machines[slug].own` | — | app |

## Settings › Machines, Sharing, Storage

| Setting / action | Request today | Tool today | Side |
|---|---|---|---|
| Add a machine over SSH (its server installs over SSH on connect) | none: `AppSettings.machines`; `agentz_client::ssh::connect` installs | — | app |
| Add a found machine (network, Tailscale) with its code | none: `NetworkHello::Pair` handshake, then `AppSettings.machines` | — | app |
| Edit, enable, remove a machine | `AppSettings.machines` | — | app |
| Keep running at boot (SSH machine) | none: `agentz-server service install` over SSH | — | app (CLI over SSH) |
| Machine icon | `SetMachineIcon` | — | server |
| Update Server / Update All | `HandOff` (or the bare protocol's `HandOff` / `UpdateTo` for an old server) | — | server (via the app) |
| Restart Server (This Mac) | `Shutdown`, the app starts it again | — | server |
| Retry Now | none (reconnect) | — | app |
| This network, Tailscale, Browsers | `Network(Set{this_network\|tailscale\|browsers})` | — | server |
| Agent HTTPS exit | `Network(Set{https_exit})` | — | server |
| Trust my Tailscale account | `Network(Set{trust_tailscale})` | — | server |
| Pair a device (code, link, QR); cancel | `Network(CreatePairing\|WaitForPairing\|CancelPairing)` | — | server |
| Revoke a device | `Network(Revoke)` | — | server |
| Revoke a machine using this one's accounts or exit | `AccountSync(RevokeMachine)` + `SourceStopped` on the target | — | server ×2 |
| Cleanup rules (Shared or a machine's) | `SetCleanupRules` (Shared: app → followers) | — | server / app → all |
| Clean Up Now, Clean build output | `CleanUpNow`, `CleanBuildOutput` | — | server |
| Delete a thread, remove a checkout (from Storage) | `DeleteThread`, `RemoveWorkspace` | — (deleting threads stays the user's) | server |
| Delete Node.js, clear registry cache or server log | `ClearStorage` | — | server |

## Projects (Settings › a project, and the sidebar)

| Setting / action | Request today | Tool today | Side |
|---|---|---|---|
| Add a project | `AddProject` (`BrowseDirectories`) | `agentz_project_add` | server |
| List projects | (state) | `agentz_project_list` | server |
| Rename, icon (icon, emoji, monogram, file), reset | `SetProjectName`, `SetProjectIcon` to every copy | — | server ×copies |
| Grouping override | `project_grouping_overrides` | — | app |
| Remove a checkout | `RemoveWorkspace` | — | server |
| Project design defaults | `project_design_defaults` → `SetDesignDefaults` | — | app → all |
| Remove project | `RemoveProject` | — | server |

## Threads (sidebar menus, thread view)

| Action | Request today | Tool today | Side |
|---|---|---|---|
| Start threads, chats | `CreateThread`, `CreateWorkspacesThread` | `agentz_thread_launch`, `create_threads`, `delegate_task(s)` | server |
| Send, queue, steer | `Prompt`, `QueueMessage`, `SteerQueuedMessage`, … | `agentz_thread_send`, `task_send` | server |
| Stop, stop with subthreads | `Cancel`, `CancelWithSubthreads` | `agentz_thread_interrupt`, `task_cancel` | server |
| Rename | `RenameThread` | `agentz_thread_update` | server |
| Pin, unpin, archive, unarchive | `PinThread`, `UnpinThread`, `ArchiveThread`, `UnarchiveThread` | `agentz_thread_organize` | server |
| Regenerate title | `RegenerateTitle` | — | server |
| Snooze, wake | `SnoozeThread`, `WakeThread` | — | server |
| Mark unread | app's viewed file | — | app |
| Reorder | `ReorderThreads` | — | server |
| Delete | `DeleteThread` | — (stays the user's) | server |
| Fork, merge back, edit from here, start subchat | `ForkThread`, `MergeBack`, `EditMessage`, `ForkSubchat` | — | server |
| Switch agent or account | `SwitchAgent` | — | server |
| Model, effort, mode of a thread | `SetConfigOption`, `SetMode` | at launch only | server |
| Answer a permission | `RespondToPermission` | — (stays the user's) | server |
| Answer a question or form | `RespondToElicitation`, `DismissElicitation` | `agentz_pending_request` | server |
| Revert, undo revert | `RestoreCheckpoint`, `UndoRevert` | — | server |
| Switch branch, commit | `SwitchBranch`, `GitCommit` | (`agentz_command_run` with git) | server |
| Pasture sync, bring back; hand off | `SyncWorkspace`, `BringBackWorkspace` | `agentz_workspace_*` (this thread only) | server |
| Continue at reset | `ContinueAtReset` | — | server |
| Retry, reload | `RetrySession`, `RetryMessage`, `Reload` | — | server |
| Open in editor | `OpenInEditor` | — | server |
| Read diff, read thread, list | (state) | `agentz_thread_diff`, `_read`, `_list`, `_wait` | server |

## Workspaces view, terminals, usage, artifacts

| Action | Request today | Tool today | Side |
|---|---|---|---|
| New workspace, tab, split; open a terminal | `Spaces(CreateSpace\|CreateTab\|SplitPane)` | `agentz_terminal_start` | server |
| Close pane, tab, workspace | `Spaces(ClosePane\|CloseTab\|CloseSpace)` | — (stays the user's today) | server |
| Rename, move, resize | `Spaces(Rename*\|Move*\|SwapPanes\|SetSplitRatio)` | — | server |
| Save layout | `saved_layouts` | — | app |
| Type into, read, wait for terminals; run a command | `TerminalInput`, … | `agentz_terminal_*`, `agentz_command_run` | server |
| Usage: read | (state) | `agentz_usage` | server |
| Stats, set a model's price | `UsageStats`, `SetModelPrice` | — | server |
| Publish, list, read artifacts | `Artifact(…)` | `agentz_document_publish`, `_design_publish`, `agentz_artifact_*` | server |
| Delete an artifact | `DeleteArtifact` | — | server |

## Count

About **150 settings and actions** above (each table row, plus the ones a row groups). The 36
tools cover about **30 of them, all of them threads, terminals, workspaces, projects, artifacts
and usage**: no setting in Settings is reachable by an agent today except adding a project and
reading usage and models. Of the rest:

- about **75 are server-side**: a tool can send the request in the server;
- about **35 are the app's** (pushed to all servers, or app only), reached only through the app;
- **4 have no request at all**: Keep running (here and over SSH), adding a machine over SSH,
  pairing with a found machine; the app does them itself;
- **these stay the user's** by today's policy, and the plan keeps them so: deleting threads,
  answering permissions, removing projects, closing panes (agentZ's tools note each).

## Facts the plan stands on

- **Tool definitions today: 64,010 characters, about 16,000 tokens** for the 36 tools (descriptions
  21,148; input schemas 36,420), measured from `agentz-server tools`. The biggest are
  `agentz_design_publish` (6,303), `delegate_task` (5,367), `delegate_tasks` (4,435),
  `create_threads` (3,509), `agentz_thread_launch` (3,358). t3code budgets its list at 64,033
  bytes (`agentContextBudget.json`) and fails CI on growth.
- **Claude Code already defers agentZ's tools** behind its ToolSearch (only
  `agentz_background_wait` has `anthropic/alwaysLoad`). Codex, Droid, Devin, OpenCode and the
  rest load every definition into every session.
- **The instructions block** (`orchestration_instructions.rs:40`) is about 3,100 characters
  (~790 tokens), the same for every agent, thread and subthread.
- **The server never asks the user anything.** Permission and elicitation cards come only from
  the agent over ACP (`agent_thread/src/inbox.rs:451`); a server-raised card needs its own
  responder, and can't be tied to the agent's tool-call row (MCP's `tools/call` carries no ACP
  tool-call id).
- **`agentz-server call` trusts `AGENTZ_THREAD_ID`** (`ToolCaller::Thread`): any process that
  reaches the socket can call tools as any thread. Fine for threads and terminals; not for
  tools that change settings (plan: a per-session token, as the bridge has).
- **No log of agent-made changes** exists beyond `created_by` on threads and the calling
  thread's own tool rows.
