<p align="center"><img src="crates/app/resources/app-icon.png" width="128" alt="agentZ icon"></p>

# agentZ

A native app for macOS, Linux and Windows for working with coding agents over the
[Agent Client Protocol](https://agentclientprotocol.com) (ACP). Run Claude Agent, Codex, Devin,
Google Antigravity, Grok Build and Qoder CLI side by side, across your projects and machines, with
several accounts each and real terminals beside them. Give one agent the goal and it hands the
parts to the others as subthreads, each on the account with the most usage left. A background
server on each machine keeps the agents working while the app is closed. It is built on GPUI,
[Zed](https://zed.dev)'s UI framework.

Website: <https://ahrorbeksoft.github.io/agentZ/>

![agentZ](site/screenshot-threads.png)

## What it does

### Subthreads

- **One agent runs the rest.** Ask for the whole thing, and the agent splits it into subthreads
  on the agents, models and accounts best at each part, each in its own worktree or pasture,
  working at the same time. They show in a card in the parent's turn and in the thread panel's
  lineage, and any of them opens beside its parent.
- **They come back to the parent.** A subthread's question waits in the parent, and its result
  reports back as it finishes. Message, steer or stop any of them mid-turn, on this machine or
  another one.
- **Agents' own subagents** (Claude Agent's) run as subthreads too.

### Agents

- **The agents agentZ keeps accounts for.** Install and update Claude Agent, Codex, Devin, Grok
  Build, Google Antigravity and Qoder CLI from the
  [ACP Registry](https://github.com/agentclientprotocol/registry) in Settings › Agents, or add
  your own command as a custom agent. Log in the way each agent offers: in the browser, with an
  API key or a gateway, or in a terminal, on this computer or a remote one.
- **The agent's whole turn.** Messages, tool calls with their output, edits as diffs, the
  agent's plan, permission requests, the questions and forms it asks, images, Mermaid diagrams,
  slash commands, and the agent's models and modes.
- **A composer that keeps up.** Mention files, folders, other threads and artifacts with @, and
  paste images. Queue messages while the agent works, or steer the turn in progress. Edit an
  earlier message to take the thread another way. What you type is kept as a draft until you
  send it.
- **Import** an agent's own past sessions as threads.

### Accounts and usage

- **Several accounts per agent.** Log in to each agent as many times as you have accounts. Each
  account runs as its own process with its own login, sessions and settings, so threads on
  different accounts work in parallel. Pick the account for each new thread, or set the one new
  threads take. Each account's color marks its threads.
- **Usage at a glance.** agentZ reads each account's plan and limits and shows what's left: as a
  gauge in the thread's composer and for every account on every machine in the Usage sheet, with a
  timeline of the windows to come. The bars are colored by pace, so you see whether a limit runs
  out before it resets.
- **Keep going at a limit.** When a turn stops at a used-up limit, continue the thread on the
  account with the most left, or let agentZ continue it by itself when the limit resets, even
  with the app closed. Codex's limit resets are a click away.
- **Stats.** The tokens every agent used and what they'd cost at API prices, by day, agent and
  model, over every account and machine, and how much the cache saved.

### Continue in another agent

A thread's menu has Continue with Another Agent. It starts a thread with another agent, or
another account of the same agent, in the same checkout, and gives it the conversation so far:
your messages, the agent's replies, the tools it used and its plan. You can preview exactly what
goes before you send, and the two threads link to each other.

### Projects, threads and checkouts

- **Every project in one sidebar.** Threads from all your projects and machines, with their
  agent, branch, machine and state. Working threads fold into their own shelf, and one that
  needs you moves up. Pin, drag to reorder, snooze, archive and search them; titles can be
  generated for you.
- **A checkout per thread.** A thread works in the project's folder, in a new git worktree, or in
  a pasture: an instant copy-on-write copy of the project. Pastures sync from the project and
  bring their branch back.
- **Diffs by turn.** agentZ checkpoints the tree around every turn without touching your branches
  or index. The diff panel shows the working tree, the branch's changes, the latest turn or any
  earlier one, and reverts files.
- **Chats** are threads outside every project, for questions that aren't about one, with the
  same agents and accounts.

### Terminals

- **Real terminals** as threads of their own, beside a thread or in its place, and live in
  agents' tool calls, with scrollback, find and the mouse.
- **Agent CLIs** (Claude Code, Codex, Devin, Antigravity, OpenCode and more) in them: agentZ
  sees when one is working, done or waiting for you, and tells you.
- **Beside a thread**, a panel holds its changes, files, terminals and other threads in tabs
  and split groups. Drag threads in from the sidebar.

### Machines

- **Remote machines over SSH.** Add a Mac or a Linux machine in Settings › Machines: agentZ
  installs its server there and keeps it updated. Its projects, threads and terminals show
  beside this computer's.
- **One project on several machines.** Checkouts of the same repository combine into one
  project, and New Thread shows how each copy stands in git (branch, ahead and behind,
  uncommitted files) before you pick one. Agents can delegate tasks to another machine's copy.
- **Agents keep running.** Each machine's server owns its agents and terminals, so quitting the
  app or losing the connection doesn't stop them. Updating a server hands its running agents and
  terminals over to the new one.

### Artifacts and designs

Agents publish documents and designs from any thread or chat, and agentZ opens them in your
browser, in the app's theme. A document is Markdown with files to download, and exports to
Markdown or PDF. A design is a set of decisions, each with a few variants, as pictures or live
pages, beside what's there today: you pick one, take parts of others, comment, and submit, and
the agent reads your picks. Each publish is a new version. The Artifacts button lists them by
thread, and @ mentions them in any thread.

### Agent control

Every agent gets agentZ's own MCP server, and scripts and agent CLIs get the
`agentz-server call` command. With them an agent checks every account's usage, delegates tasks
to subthreads on this machine or another, lists, reads and messages threads in any project,
opens terminals, runs commands and publishes documents and designs. It never gets more
permission than the thread that calls it.

### Everything else

- **Skills and MCP servers** added once in Settings reach every agent and account, and each can
  be kept off some accounts.
- **Sounds and notifications** when a thread finishes or waits for you.
- **Storage** shows what agentZ keeps on each machine (threads, chats, worktrees and pastures,
  agents) and deletes what you pick.
- **The keyboard** reaches everything: the command palette (Cmd-Shift-P), Go To (Cmd-P) for
  every thread, and the shortcuts sheet (Cmd-/). On Linux, Ctrl stands
  for Cmd.
- **Themes**: fourteen dark and six light, with five accent colors or each theme's own.

## Install

On a Mac (Apple silicon or Intel, macOS 10.15.7 or later), in Terminal:

```sh
curl -fsSL https://ahrorbeksoft.github.io/agentZ/install.sh | sh
```

It installs `agentZ.app` in `/Applications` (or `~/Applications` when `/Applications` isn't
writable). Run it again to update. `AGENTZ_VERSION=0.8.3` installs a given release, and
`AGENTZ_APP_DIR` picks another folder.

On a Linux desktop (x86_64), the same command installs the app in `~/.local/agentz.app`, with
`agentz` in `~/.local/bin` and an entry in your applications (`AGENTZ_APP=1` installs it outside
a desktop session too). It needs Wayland or X11, Vulkan, and xkbcommon, which desktops have.

On Windows (x86_64), in PowerShell:

```powershell
irm https://ahrorbeksoft.github.io/agentZ/install.ps1 | iex
```

It runs the release's setup, which needs no admin rights and isn't signed: Windows may ask before
running one downloaded with a browser.

A machine you reach from the app over SSH needs nothing installed: add it under Settings ›
Machines › Add Machine, and the app downloads and installs its server there when it connects.

On a headless Linux or macOS server you want to pair (over LAN or Tailscale, without SSH),
install the server alone and run `pair`:

```sh
curl -fsSL https://ahrorbeksoft.github.io/agentZ/install.sh | sh
agentz-server pair
```

Then paste the printed link or `<address>  <code>` line into Settings › Machines › Add Machine
(Pair tab) in the desktop or web app. Devices on your Tailscale account connect automatically.

You can also download a build from the [releases
page](https://github.com/ahrorbeksoft/agentZ/releases/latest) and check it against `SHA256SUMS`: the
DMG for your Mac's chip (`aarch64` for Apple silicon, `x86_64` for Intel), the `.tar.xz` for Linux,
or the setup for Windows. The Mac app is signed ad hoc, not notarized by Apple, so a DMG downloaded
with a browser is quarantined and macOS refuses to open the app.
Clear that once:

```sh
xattr -dr com.apple.quarantine /Applications/agentZ.app
```

### Uninstall

The server keeps running when you quit the app, so stop it first:

```sh
# macOS
/Applications/agentZ.app/Contents/MacOS/agentz-server stop
rm -rf /Applications/agentZ.app

# Linux
~/.local/agentz.app/bin/agentz-server stop
rm -rf ~/.local/agentz.app ~/.local/bin/agentz ~/.local/share/applications/dev.agentz.agentZ.desktop

# A machine the app reached over SSH
~/.agentz/server/agentz-server stop
rm -rf ~/.agentz/server
```

Your threads and settings stay in `~/Library/Application Support/agentZ/` on a Mac and
`~/.agentz/` on Linux; delete that folder too to remove everything.

## Usage statistics

agentZ counts how many people use it. On a day you use it, the app sends its version, your kind of
system and how many messages went to each agent, under a random id. It never sends what you write,
your files, or the names of projects, machines, accounts or custom agents. Turn it off in
Settings › General › Privacy › Share usage statistics, or with `DO_NOT_TRACK=1`. Builds from source
send nothing.

## Build from source

Needs Rust (the version in `rust-toolchain.toml` installs itself through rustup). On Linux, also a
C toolchain and the libraries GPUI builds against; on Debian and Ubuntu: `build-essential cmake
clang libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libfontconfig-dev
libzstd-dev libasound2-dev`.

```sh
cargo build                       # the app (target/debug/agentz) and agentz-server
tooling/bundle-mac.sh             # target/bundle/agentZ.app, optimized and quick to rebuild
tooling/bundle-linux.sh           # target/bundle/agentZ-linux-<arch>.tar.xz, on Linux
tooling/build-remote-servers.sh   # servers for SSH machines (Linux ones need zig and cargo-zigbuild)
```

[`docs/architecture.md`](docs/architecture.md) maps the code: the architecture, the crates, the
data files, and where each feature lives. [`AGENTS.md`](AGENTS.md) has the conventions and how
to run and test it.

## Releases

Pushing a tag that matches the version in `Cargo.toml` (`[workspace.package]`, the app's and the
server's) publishes a release:

```sh
git tag v0.1.0
git push origin v0.1.0
```

`.github/workflows/release.yml` builds the servers (static musl for Linux, x86_64 and arm64,
and both kinds of Mac), a DMG per kind of Mac and the x86_64 Linux app, each with only its
own server, and publishes them with the servers and `SHA256SUMS` as a GitHub release. The
app downloads the server for a machine of another kind from its release. The website in `site/` deploys to GitHub Pages from
`.github/workflows/pages.yml`, run by hand. `install.sh` always fetches from
the latest release, so there's no update server.

## Credits and license

agentZ is a lean port of parts of [Zed](https://github.com/zed-industries/zed) (GPUI, the `ui`
components, themes, terminals), and takes its designs from
[t3code](https://github.com/pingdotgg/t3code), [herdr](https://github.com/ogulcancelik/herdr) and
[cow](https://github.com/joeinnes/cow), and reads some agents' usage as
[OpenUsage](https://github.com/robinebers/openusage) does. See
[`docs/architecture.md`](docs/architecture.md) for what came from where.

Dictation recognizes speech on the Mac and in the browser with Telegram's
[tinyasr](https://github.com/dkaraush/tinyasr), by Dmitry Karaush, vendored unmodified in
`crates/tinyasr` with its `LICENSE`. It and its models are GPL-3.0-or-later, and so is tinylid,
its language identification. The models agentZ downloads from tinyasr's repository were trained
on YODAS (CC BY 3.0), the Uzbek one with kotib.ai, and the voice activity detector is Silero
VAD (MIT).

The app and agentZ's own crates are licensed under the GPL-3.0-or-later
([`LICENSE-GPL`](LICENSE-GPL)); the crates copied from Zed keep their own licenses, GPL-3.0 or
Apache-2.0 ([`LICENSE-APACHE`](LICENSE-APACHE)), as declared in each crate's `Cargo.toml`.
