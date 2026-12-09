# Usage and Stats: the plan for the data

How agentZ gets what the Usage and Stats views show (`design/usage-stats/`, the round beside
this file). Usage, the accounts' limits, already has its data: every server reads its
accounts (`server/usage_reads.rs`), and the app has each machine's `AgentAccounts`. The new
part is Stats: tokens, cost and cache from each agent's own history on every machine. This is a
plan, not a spec. The round's picks decide the views, and this file decides where their numbers
come from.

## Built in, not ccusage

agentZ should read the histories itself, in `agentz-server`, the way t3code does
(`apps/server/src/usage/`). It shouldn't run `npx ccusage`:

- **Every machine runs a server, and only some have Node.** ccusage needs Node (and npx's
  download) on each SSH machine. The server is one Rust binary that is already there.
- **ccusage reads one agent.** It covers Claude Code, with sibling packages for Codex and a few
  others. It doesn't read Devin, Grok, Antigravity or Qoder. It also reads only the default
  homes (`~/.claude`, `~/.codex`) or one `CLAUDE_CONFIG_DIR`, while agentZ keeps a home per
  account.
- **ccusage starts from scratch on every run.** It parses every file each time and keeps no
  cache. A 90-day window is about 1.4 GB of JSONL in t3code's measurements
  (`usageTranscriptReader.ts`), which is fine for a CLI run now and then and too slow for a view
  opened often.
- **Its output is a CLI's output.** It has no notion of agentZ's accounts, threads, projects or
  machines, and its JSON changes between versions.

t3code's reader does the same job built in. This plan ports its formats, its incremental scan
and its pricing to Rust, as agentZ ports Zed's code: read t3code's code, then rewrite it here.

## Where each agent's history is

An agentZ account's home is `accounts/<agent id>/<account id>/` in the data directory
(`~/Library/Application Support/agentZ/` on macOS, `~/.agentz/` on Linux). The account's
description moves the agent there with its home variables (`accounts/<agent>.rs`,
`AgentDescription::home_variables`). An agent's own home, the one its CLI shares
(`AgentDescription::external_home`: the server's environment variable, else `normal_home` in
the user's home), holds its use on its own login: CLIs run in a terminal, other apps, and
agentZ's threads from before it kept every login. That's **External** usage. It's read only when
the user turns it on, and is always kept apart from the accounts' usage (External usage, below).

| Agent | In an agentZ account's home | In the agent's own home (External) | Format | Read by t3code |
|---|---|---|---|---|
| Claude Agent (`claude-acp`) | `CLAUDE_CONFIG_DIR` = the home: `projects/<cwd, / as ->/<session>.jsonl`, and `projects/…/<session>/subagents/agent-*.jsonl` | `$CLAUDE_CONFIG_DIR`, else `~/.claude/projects/` | JSONL, a line per event | Yes: `apps/server/src/provider/Drivers/claudeUsage.ts` |
| Codex (`codex-acp`) | `CODEX_HOME` = the home: `sessions/YYYY/MM/DD/rollout-<time>-<uuid>.jsonl`, or `.jsonl.zst` from newer Codex | `$CODEX_HOME`, else `~/.codex/sessions/` | JSONL (zstd-compressed once finished), cumulative counters | Yes: `apps/server/src/provider/Drivers/codexUsage.ts`, `apps/server/src/usage/CodexUsageHistory.ts` |
| Devin (`devin`) | `XDG_DATA_HOME` = `<home>/.local/share`: `devin/cli/sessions.db` | `$XDG_DATA_HOME`, else `~/.local/share/devin/cli/sessions.db` | SQLite (WAL), JSON in columns | No |
| Grok (`grok-build`) | `GROK_HOME` = the home: `sessions/<url-encoded cwd>/<session>/updates.jsonl` | `$GROK_HOME`, else `~/.grok/sessions/` | JSONL of ACP `session/update` notifications | Yes, for its retired Grok ACP driver: `apps/server/src/usage/grokTranscriptUsage.ts`, found in `UsageService.ts` (`resolveTranscriptDirs`) |
| Google Antigravity (`antigravity-acp`) | `GEMINI_HOME` = `<home>/.gemini` (and `HOME` = the home for `agy`): `.gemini/antigravity-cli/conversations/<uuid>.db`, and `.gemini/antigravity-acp/` for the fallback ACP server | `~/.gemini/antigravity`, `antigravity-cli`, `antigravity-ide`, `~/.config/antigravity` (`ANTIGRAVITY_DATA_DIR`) | SQLite per conversation, protobuf in its rows | Yes: `apps/server/src/provider/Drivers/AntigravityUsage.ts`, `antigravityUsageReader.ts` |
| Qoder (`qoder`) | `QODER_CONFIG_DIR` = the home: `projects/<cwd, / as ->/<session>.jsonl`, and `<session>/subagents/` | `$QODER_CONFIG_DIR`, else `~/.qoder/projects/` | JSONL in Claude Code's shape (Qoder's docs, "Session Management") | No |
| Custom agents (`agents/custom.json`) | Whatever their `home_variables` move | — | Unknown | — |

### What each format gives

The field names below are from the agents' files and t3code's readers. The values in examples
are made up.

- **Claude Agent.** Count the lines with `"type":"assistant"`: `timestamp`, `sessionId`,
  `requestId`, `cwd`, `isSidechain`, `message.id`, `message.model`, and `message.usage` with
  `input_tokens` (uncached), `cache_read_input_tokens`, `cache_creation_input_tokens` (and
  `cache_creation.ephemeral_1h_input_tokens`, the part written for an hour, priced higher),
  `output_tokens` (thinking included), `speed` (`"fast"`), and `iterations[]`, whose
  `advisor_message` entries are another model's calls at its own rates. Older lines carry
  `costUSD`. Skip the model `<synthetic>`. A message repeats on every content block, and
  resumed or forked sessions copy earlier lines, so count each `message.id:requestId` once,
  taking each channel's maximum (t3code's `mergeUsageCopies`). Subagents' files count toward
  their session. Claude Code deletes transcripts older than `cleanupPeriodDays` (30 by default),
  which is why the scan cache keeps what it read (Retention, below).
- **Codex.** Lines are `{timestamp, type, payload}`. `session_meta` gives the session `id`,
  `cwd`, `model_provider` and `forked_from_id`. `turn_context` gives the `model` the next counts
  belong to. `event_msg` with `payload.type` `token_count` gives `info.total_token_usage` and
  `info.last_token_usage`: `input_tokens` (cached included), `cached_input_tokens`,
  `cache_write_input_tokens`, `output_tokens`, `reasoning_output_tokens`, `total_tokens`.
  The counts are cumulative. A request is the difference from the last snapshot, with the model
  and service tier carried from earlier lines, so the parser keeps state between lines and
  between scans (t3code's `CodexScanState`, persisted in its scan cache). It also handles
  counters that rewind or rebase and turns interrupted before their snapshot. A rollout can be
  copied when it moves, so sessions are deduplicated across files
  (`sharedSessionsAcrossFiles`). agentZ's own title runs use `codex exec --ephemeral`, which
  writes no rollout.
- **Devin.** In `sessions.db`, `sessions` has `id`, `working_directory`, `model`, `created_at`,
  `last_activity_at` and `metadata` (JSON with `total_credit_cost` and `total_acu_cost`).
  `message_nodes` has `row_id` (autoincrement), `session_id`, `created_at` and `chat_message`
  (JSON). An assistant message's `metadata` has `generation_model`, `created_at`, `request_id`
  and `metrics` with `input_tokens`, `output_tokens`, `cache_read_tokens`,
  `cache_creation_tokens` and `context_input_tokens`. Still to check against real lines: whether
  `input_tokens` includes the cache reads (compare with `context_input_tokens`), and which
  `generation_model` names Devin's own models get. Those have no published price, so they show
  as Unpriced, with Devin's credits beside them.
- **Grok.** Count the `params.update` objects with `sessionUpdate: "turn_completed"`:
  `params.sessionId`, `update.prompt_id`, `params._meta.agentTimestampMs` (else the line's
  `timestamp`), and `update.usage` with `inputTokens` (cached included), `cachedReadTokens`,
  `cacheCreationTokens`, `outputTokens`, `reasoningTokens`, `modelCalls`, `costUsdTicks`
  (10¹⁰ per dollar) and `modelUsage` (the same, per model). A reported cost is used as it is.
  Count each `sessionId:prompt_id:timestamp:model` once, keeping the smallest copy
  (`smallestGrokCopy`). Still to check: that `grok-build`'s ACP sessions in an account's home
  write `updates.jsonl` as the files in `~/.grok/sessions` show.
- **Antigravity.** One SQLite database per conversation (tables `gen_metadata` and `steps`),
  whose rows are protobuf. t3code decodes the field numbers it needs (`antigravityUsageReader.ts`)
  and maps Antigravity's model ids to price names (`antigravityRateModel`). It skips the index
  databases (`conversation_summaries.db`).
- **Qoder.** Claude Code's lines and fields, so it reuses the Claude reader. Third-party readers
  report two differences, still to verify: `input_tokens` includes cache reads, and Qoder CLI
  writes tokens only for a model on the user's own key or with `QODER_EXPOSE_TOKEN_USAGE` set,
  recording `usage.credits` otherwise (with the model `auto`). Setting that variable in Qoder's
  description (`variables`) would give agentZ the tokens. That's a decision for the user, since
  it changes the agent's environment.
- **Custom agents.** A custom agent's `accounts` in `agents/custom.json` can name the format it
  writes and where: `"history": {"format": "claude-code", "folder": "projects"}`. The built-in
  descriptions set the same field in code, so one table decides what's read where. The mock
  agent gets it too, writing Claude-format lines into `MOCK_HOME`, so the server's tests drive
  the real path. A custom agent without it isn't counted (see what's cut).

## How the server scans

A new module, `crates/agentz_server/src/usage_history.rs`, with a file per format beside it
(`usage_history/claude.rs`, `codex.rs`, `grok.rs`, `devin.rs`), plus `scan_cache.rs`,
`pricing.rs` and `aggregate.rs`. It runs off the server's state task, as git and favicon reads
do, and comes back as an input.

- **What it reads.** For each agent with a `history`: every account's home, a source per
  account, and, only for the agents the request names in `external`, the agent's own home, a
  source called External. Removed accounts' folders are gone,
  but their records stay in the cache until retention drops them (shown as "Removed account").
  Reading is read-only, of usage fields only. It never copies a file, never writes to an agent's
  folder, and opens SQLite with `mode=ro` and a short busy timeout. No message text leaves the
  parser.
- **When.** Only when asked (`Request::UsageStats`), with no polling. A request answers from the
  last scan at once if it's under a minute old. Otherwise it scans what changed first and answers
  when done. A cold first scan answers early with what's done, marked as scanning, and the app
  asks again (t3code's provisional answers and `maxStaleMs`).
- **Incrementally, per file** (t3code's `usageTranscriptReader.ts` and `usageScanCache.ts`).
  Walk each source's folder for files changed since the retention cutoff, less 36 hours of slack
  for time zones. Stat them, a few at a time. A file with the same size, mtime and device:inode
  uses its cached records. A file that grew resumes from its last complete line, if a hash of
  the 64 bytes before that offset still matches; if not, it's parsed again. A partial last line
  is reread next time. Lines are filtered by an ASCII marker (`"usage"`, `"token_count"`,
  `"turn_completed"`) before any JSON parse, and the parse reads only the selected fields with
  borrowed serde structs. A `.zst` rollout is parsed again only when it changes, which happens
  once, when Codex compresses it at its end (`zstd` is in the workspace). A SQLite database
  resumes from the highest `row_id` it read, kept with the database's device:inode.
- **The cache.** `usage-history.json` in the data directory, owned by the server, 0600, written
  durably and in order (`projects::write_durably`, `OrderedWrites`), debounced by a couple of
  seconds. For each file: its identity, its resume point and the parser's state, and its records
  in t3code's compact form (arrays, with models and sessions as indexes into tables). A record is
  one model call: when, agent, source, session, model, the five token counts, reported cost,
  speed and its dedupe key. Records are kept, not daily totals, so cross-file dedupe and the
  app's time zone still work. A cache from another version is dropped and rebuilt, with no
  migration, as the user's rule says. It's derived data, so losing it costs one scan.
- **Retention: 92 days**, as t3code keeps (`usageHistoryRetentionDays`). The views show up to
  90. Records of files that were deleted (Claude Code's 30-day cleanup) stay until they're 92
  days old, so a 90-day view isn't missing its first two months.
- **Where a session belongs.** The server knows each thread's agent, account, session id and
  workspace. A record's session maps to its thread, and so to its project (a Chats chat, a
  Workspaces thread or a subthread included). Without a matching thread, a record maps by its
  `cwd`: a project's folder, or one of its worktrees or pastures (`worktrees/<repo>/…`,
  `pastures/<repo>/…`); a title run's temporary folder (`agentz-title-*`, Claude's `-p` runs)
  maps to Thread titles. Anything else is "Not in a project". Mapping happens at answer time, so
  a renamed or moved project is current.

## What the app gets from each machine

One new request, which every machine's server answers for its own disk:

```rust
Request::UsageStats {
    since_day: String,          // "2026-11-11", in the app's time zone
    until_day: String,          // "2026-12-10"
    time_zone: String,          // IANA, e.g. "Asia/Tashkent"; the server buckets in it
    hourly: bool,               // Past 24h
    external: Vec<AgentId>,     // the agents whose own home to read too; empty by default
}

Response::UsageStats(UsageStats {
    machine_id: String,         // the server's `machine-id`
    read_at: SystemTime,
    scanning: Option<ScanProgress>, // files done of files, while a scan runs
    sources: Vec<UsageSource>,  // agent, account (Account(id) | External | Removed(id)),
                                // folder, device:inode, status (Ok, Missing,
                                // Partial(why), Failed(why)), sessions
    buckets: Vec<UsageBucket>,
    sessions: Vec<SessionCount>,// distinct sessions per agent, account, model and place
    prices: PricesInfo,         // where the prices came from and when
})

UsageBucket {
    day: String, hour: Option<u8>,
    agent: AgentId, account: AccountRef, model: String, place: UsagePlace,
                                // Project(ProjectId) | Chats | Workspaces | ThreadTitles | None
    tokens: Tokens,             // uncached input, cache read, cache write, output, reasoning
    cost_usd: f64, cache_savings_usd: f64, cost_by_type: CostByType,
    unpriced_tokens: u64, records: u64,
}
```

A bucket is a day (or an hour) by agent, account, model and place. That's a few thousand for
90 days, since most of those combinations never happen. Sessions don't add up across buckets,
so their distinct counts come separately. Costs are priced on the server, per record, because
tiers depend on each request's prompt size (below). Limits for the Usage view need no new
request: they're the accounts' reads each machine already sends.

## How the app puts machines together

- **Asking.** Opening Stats, or changing its range, asks every enabled machine at once
  (`ServerClient::usage_stats`, kept per client). Each answer is shown as it arrives, with the
  partial and failed states of round topic 13. Machines that can't be reached say so and aren't
  counted. The machine filter picks which answers count; the agent filter is the app's.
- **The same folder twice.** A source seen twice, with the same `machine_id`, folder and
  device:inode (one machine added under two names, say), counts once, as t3code's
  `sourceIdentity` and `claimSources` do.
- **Accounts across machines.** One login on several machines is several accounts, one per
  server. In the Usage view and in Stats' Account breakdown, they're one row when the agent,
  email (lowercased) and plan match. That's the key `AgentAccounts::listed_with_login` already
  uses to refuse a duplicate login, and t3code's `accountKey` (agent and email, else a
  credential fingerprint, with the workspace). An account read with no email (a key login) isn't
  merged. Its name is the first machine's Rename, its limits are the newest read's, and its
  Refresh and Use Reset go to the machine that read it last. A reset clears the account
  everywhere, so one machine is enough. "All N accounts" counts each merged account once.
  External isn't merged with anything: agentZ doesn't know which login an agent's own home
  has. It's one row per agent ("Claude Agent · External"), its machines added together, after
  the accounts (round topic 16).
- **Projects across machines.** Combined projects (`Machines::project_groups`) are one row,
  their copies' buckets added together.
- **Totals.** The app adds the buckets up for the figures, chart and breakdowns. The cache hit
  rate is cache reads over all input, with cache writes counted as misses (t3code's
  `cacheHitRate`). Cache savings is what the cache reads would have cost as plain input.

## External usage

External usage is the history of agents run on their own logins: a `claude` or `codex` in a
terminal (agentZ's terminal threads included), other apps such as t3code, and agentZ's own
threads from before it kept every login. agentZ never runs an agent on those logins
(`Server::runs_on`, "Every login is agentZ's" in `AGENTS.md`). This only reads their history,
for numbers.

- **Off by default, per agent.** The user turns it on for an agent where round topic 15 puts the
  switch. The choice is the app's, for every machine (`AppSettings`). Each `Request::UsageStats`
  names those agents in `external`. A server reads an agent's own home only when it's named, and
  turning the switch off drops that source's records from the cache at the next scan.
- **History only.** The scan reads the history files listed below. It never reads a login file
  (`.credentials.json`, `auth.json`, Devin's `credentials.toml`, a keychain), never runs the
  agent's CLI there, and never writes there. So External has no limits: the readers run the CLI
  or send its stored key, which would be agentZ using that login (round topic 18).
- **Kept apart.** External is a source of its own, `AccountRef::External`, and is never merged
  into an account. Its row per agent adds up every machine's External without taking them for
  one login, and it's labelled External per agent in every total, chart and breakdown (round
  topic 16).

### Where each agent's own history is

`external_home` already resolves each agent's own home: the agent's variable in the server's
environment, else `normal_home` in the user's home.

| Agent | Own home | History there |
|---|---|---|
| Claude Agent | `$CLAUDE_CONFIG_DIR`, else `~/.claude` | `projects/*/*.jsonl` and `projects/*/*/subagents/*.jsonl` |
| Codex | `$CODEX_HOME`, else `~/.codex` | `sessions/YYYY/MM/DD/rollout-*.jsonl[.zst]`; check whether `archived_sessions/` should count too |
| Devin | `$XDG_DATA_HOME`, else `~/.local/share` (Devin uses it on macOS too) | `devin/cli/sessions.db`; it may not exist where Devin ran only on agentZ accounts |
| Grok | `$GROK_HOME`, else `~/.grok` | `sessions/<url-encoded cwd>/<session>/updates.jsonl` |
| Google Antigravity | `$HOME/.gemini` (`$ANTIGRAVITY_DATA_DIR` overrides, comma-separated) | `antigravity-cli/conversations/*.db` (the CLI), `antigravity/conversations/*.db` (the IDE), and t3code's other roots: `antigravity-ide`, `antigravity-backup`, `~/.config/antigravity` |
| Qoder | `$QODER_CONFIG_DIR`, else `~/.qoder` | `projects/*/*.jsonl` and `projects/*/*/subagents/*.jsonl` |
| Custom agents | Their description's `normal_home` | Their `history` folder |

On Linux the paths are the same, under `~`. Antigravity's External waits for its reader, as its
accounts do.

### Not counting a session twice

A session can show up both in an account's home and in an agent's own home, or twice in one.
Each case below is handled once, in the order given, and **the account always wins over
External**.

1. **The same folder.** Every source's folder is resolved (`realpath`) and identified by
   device:inode. If an own home's history folder is an account's, is inside one, or contains
   one, the shared part is read once, as the account's. A user's own `CLAUDE_CONFIG_DIR`
   pointing into `accounts/` would do this. The server already drops the account variables it
   inherits (`agentz_server::inherited_account_variables`), so it isn't moved there by agentZ.
   The walk skips any folder that is another source's root.
2. **Links between homes.** An account's home links some entries of the user's folders: Devin's
   `shared_folders` link the user's other `.config` and `.local/share` entries but keep `devin`
   the account's own, and Grok's `external_links` link only `bin`. The walk doesn't follow
   symlinked folders. A check at scan time makes sure no account's history folder resolves into
   an own home, and logs any that does.
3. **The same records in two files.** Resumed and forked sessions, or a session copied by hand
   into another home, repeat the same model calls. Every record has a key: Claude's and Qoder's
   `message.id:requestId`, Codex's session id with its turn and cumulative-usage signature
   (t3code's `lastUsageSignature`), Grok's `sessionId:prompt_id:timestamp:model`, Devin's session
   id and `request_id`. Dedupe runs across all of an agent's sources on a machine, accounts' first
   and External's after, so a call found in both counts once, as the account's.
4. **agentZ's threads from before accounts** (round topic 17). Their session ids are in
   `state.json`: threads with no account (`Thread::account` empty, `Thread::session_id`). With
   pick A, they're External, under their project. With pick B, they're agentZ's, as "Own login,
   before accounts". Only those sessions are read from the own home, even with External off:
   Claude's and Qoder's file named by the session id, Codex's rollout ending in it, Grok's
   folder, Devin's rows. External then leaves them out.
5. **agentZ's title runs.** They're known by their folder (`agentz-title-*`) and always count
   as agentZ's Thread titles, never External, whichever home they're found in. Still to check:
   which home the Claude title run uses.
6. **Across machines.** Each machine reads its own disk, so one session is on one machine. An
   own home shared between machines (a network or synced home) is counted on each. Telling those
   apart needs more than a folder's identity, and is cut (below).

## Pricing

Prices come from LiteLLM's `model_prices_and_context_window.json`, which t3code
(`UsageService.ts`, `LITELLM_RATES_URL`, with GitHub's API as the fallback) and ccusage both use.
Nobody keeps a table by hand.

- **Kept current.** Each server fetches it with its HTTP client, at most once a day, and saves
  it as `usage-prices.json` in the data directory. A model it doesn't list triggers one early
  refetch a day, since new models appear there within days (t3code's
  `refreshForUnlistedModels`). Offline, it uses the saved copy. With no saved copy, it uses a
  snapshot built into the server, trimmed to the vendors agentZ runs (Anthropic, OpenAI, xAI,
  Google) and refreshed by a script at each release. Every machine prices the same way, so
  numbers match across machines.
- **What's read from it**, as t3code's `usagePricing.ts` reads it: per model, input, output,
  cache read, cache write (5 minutes) and cache write above an hour, per token; priority or fast
  rates (`_priority`, `provider_specific_entry.fast`); and context tiers
  (`input_cost_per_token_above_200k_tokens` and the like), where a request whose prompt passes
  the threshold bills every token at that tier. A missing cache rate falls back to the input
  rate, and a missing 1-hour rate to the 5-minute one.
- **Finding a model.** The exact id first, then with the maker's prefix (`anthropic/`,
  `openai/`, `xai/`, `gemini/`), then without a date suffix (`claude-…-20261101`). The maker's
  own price beats a cloud's or a reseller's for a bare name (t3code's maker prefixes). Antigravity
  ids go through t3code's `antigravityRateModel` mapping. A cost the agent reported (Grok's ticks,
  Claude's old `costUSD`) wins over the computed one.
- **The sum**, per record: uncached input × input + cache read × cache read + cache write ×
  cache write (5 minutes or 1 hour) + output × output, at the record's speed and tier. Reasoning
  tokens are inside output, so they aren't added again. A model with no price adds its tokens
  and no cost. The page says how many tokens weren't priced ("API estimate", round topic 12).

The table it builds looks like this. The numbers here are only examples; LiteLLM's file is the
source:

| Model | Input | Output | Cache read | Cache write 5m / 1h | Fast | Above 200k |
|---|---|---|---|---|---|---|
| `claude-opus-5-5` | $5.00 | $25.00 | $0.50 | $6.25 / $10.00 | ×6 | — |
| `claude-sonnet-5-5` | $3.00 | $15.00 | $0.30 | $3.75 / $6.00 | — | $6.00 in, $22.50 out |
| `gpt-5.5-codex` | $1.25 | $10.00 | $0.125 | — | priority ×2 | — |
| `grok-code-2` | $0.20 | $1.50 | $0.02 | — | — | — |
| `gemini-3.5-pro` | $1.25 | $10.00 | $0.31 | — | — | $2.50 in, $15.00 out |
| `swe-2` | — | — | — | — | — | Unpriced |

All per million tokens.

## Tests

- Each format's parser runs over made-up fixtures in its folder (as `accounts/*_reads/` keeps
  the vendors' outputs): copies, resumed and forked sessions, advisor calls, Codex rebases and
  interrupted turns, Grok's per-model split, a truncated last line, a `.zst` rollout.
- `agentz_server` tests drive `Request::UsageStats` against a temporary data directory: the mock
  agent writes Claude-format lines into its account's `MOCK_HOME` as it answers, and the test
  checks the buckets, the incremental rescan after another turn, a deleted file kept until
  retention, and the session-to-project mapping.
- `crates/app` tests merge answers from two test clients: one account on both machines is one
  row, the same source twice counts once, and an unreachable machine shows as partial.
- External: with the mock's own home (`normal_home`) holding a session, nothing of it is read
  until the request names the agent. A record both there and in an account's home counts once,
  as the account's. An own home pointed at an account's folder is read once.

## What's cut from a first version

- **Antigravity's history.** Decoding its protobuf databases is the largest reader, and t3code's
  can be ported as is later. Until then, Stats says Antigravity isn't counted yet. Its limits
  still show in Usage.
- **Agents without a known format**, custom ones included. Later, agentZ could keep what ACP
  reports for each turn it runs (the unstable end-turn `usage` of `session/prompt`'s answer,
  with input, output, thought and cache tokens, and `usage_update`'s cost) in the thread's
  transcript, with the turn's model, and count that where no history can be read. Few agents
  send it yet.
- **Codex's service tier.** Fast and priority pricing need the tier of each turn, which Codex's
  token counts don't carry. t3code looks it up in its own database (`CodexUsageHistory.ts`).
  agentZ could look it up from its transcripts' turn settings later. Until then, Codex prices at
  standard rates.
- **Credits as figures.** Devin's ACUs and credits, and Qoder's credits, are shown as Unpriced
  tokens, without their credit totals.
- **Setting prices or mapping models** (round topic 14 C), unless it's picked.
- **A breakdown by thread**, a choice of retention (fixed at 92 days), hourly buckets beyond the
  past 24 hours, and exports.
- **Reading over a shared or synced home** (two machines on one NFS home, or a synced
  `~/.claude`) beyond counting the same device:inode once.
- **External limits.** An agent's own login isn't read for its limits, since every reader runs
  the agent's CLI or uses its stored key (round topic 18).

Once it's built, `docs/architecture.md` gets a Stats section (and a new Usage section, moved
out of Settings), and the data table gains `usage-history.json` and `usage-prices.json`.
