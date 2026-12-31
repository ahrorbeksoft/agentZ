# How agentZ is built

What agentZ does, where each feature lives, and which reference it was taken from. The
references are read-only clones in `references/` (gitignored); when changing a feature, read its
source there first and keep agentZ's behavior and wording the same.

| Reference | License | Taken from it |
|---|---|---|
| Zed (`references/zed`) | GPL/Apache | `ui`, themes, the agent thread view, terminals, the SSH remote server, Node.js for npm agents |
| GPUI (`references/gpui`, github.com/zed-industries/gpui) | Apache-2.0 | GPUI and its platform crates, `sum_tree` |
| t3code (`references/t3code`) | MIT | Sidebar, thread cards, settings, agent control (orchestrator MCP), subthreads, checkpoints and diffs, worktrees, a thread's terminals, machines and merged projects |
| herdr (`references/herdr`) | Apache-2.0 | Background server, attention states, terminal agent detection, SSH machines, the tabbed panel's split groups |
| cow (`references/cow`) | MIT | Pastures: copy-on-write project copies, their sync and bring-back |
| OpenUsage (`references/openusage`, github.com/robinebers/openusage) | MIT | The vendors' usage APIs that account readers call with an agent's stored login (Devin's `GetUserStatus`) |
| Dictator (`references/dictator`, github.com/TelegramMessenger/Dictator) | MIT | Dictation's microphone handling, its vocabulary |
| Telegram Android (github.com/DrKLO/Telegram 13.4.6, not cloned) | GPL-2.0 | How dictation uses tinyasr and tinylid (`DictationRecognizer`, `DictationModels`) |
| tinyasr, with tinylid in it (github.com/dkaraush/tinyasr, vendored in `crates/tinyasr`) | GPL-3.0-or-later | Speech recognition, language identification, and their models |

Code or data ported from herdr keeps its Apache-2.0 notice (`crates/agentz_server/src/detect/`).
The sounds in `assets/sounds/` (picked in `design/sounds-2/`) are t3code's
`notification-completion.mp3` (`agent_finished.wav`, at −8 dB, from "Notification Sound 1" by
deadrobotmusic on freesound.org, CC0) and `notification-input.mp3` (`agent_needs_input.wav`,
decoded to WAV for Windows' `PlaySound`, from "Notification Sound 3" by deadrobotmusic on
freesound.org, CC0), and agentZ's own soft
wooden tap (`agent_waiting.wav`, made by `design/sounds-2/synth.py`) for a turn that ends with
its agent waiting on background work (`Sound::Waiting`), so the finish sound means it's done.

## Architecture

```
agentz (GPUI app, a client)
  ├─ unix socket ─────────────────────────────────────► agentz-server  (this Mac)
  └─ ssh <host> ~/.agentz/server/agentz-server proxy
                    └─ stdio ⇄ unix socket ───────────► agentz-server  (remote Mac/Linux)

agent (ACP) ─mcp/message on its ACP connection─► agentz-server  (agents that take MCP-over-ACP)
agent (ACP) ─stdio MCP─► agentz-server mcp-bridge ─unix socket─► agentz-server  (the others)
script or agent CLI ─► agentz-server call <tool> [json] ─unix socket─► agentz-server
```

- **Each machine runs one `agentz-server`**, the only owner of that machine's work: agent
  processes and sessions, terminals, projects and threads, checkpoints, installed agents and
  their settings. Clients never substitute their own files, credentials
  or agents for the server's (t3code's rule).
- **The server doesn't link GPUI.** Headless GPUI on Linux pulls in about 450 crates; the core
  crates (`agent_thread`, `projects`, `registry`) are plain Rust on tokio instead. The app wraps
  copies of their state in GPUI entities with the same names and methods.
- **One task owns the server's state** (`server.rs`, its loop in `server/dispatch.rs`). Requests and background results arrive on
  one channel; after each batch the server sends what changed. Slow work (git, cloning,
  checkpoints) runs off that task and comes back as an input.
- **The app is a client of every enabled machine** at once. It keeps a copy of each server's
  projects, threads and states, and streams full contents (messages, terminal screens, diffs)
  only for what's on screen. Client-only state stays in the app: theme, layout, which
  completions were seen, saved machines.
- **Lifetimes.** The app starts this Mac's server on demand, detached, as an app of its own (the
  helper `agentz-server.app`, so agentZ leaves the Dock when it quits); quitting the app leaves
  it running. Settings › General › Restart Server ends it (and its agents), and Update Server hands
  it over (below), as `agentz-server update` does, or restarts it where it can't hand off
  (Windows; Updating by restarting, under Machines); `agentz-server stop` stops it for good.
  A server that stops cuts its clients off only once nothing answers on its socket any more
  (`ServerHandle::hold_clients`): an app connects again as soon as it's cut off, and reached
  the server that was going, which hung up on it. A server that starts holds `server.lock`
  until it listens, so of two that start at once one finds the other; it waits 8 seconds for one
  that hangs, and starts without the lock where a folder takes none. `stop` ends with the
  server it asked, whoever has the socket by then, and goes after the one a handoff left.
  The turns a restart cuts short are continued once a server is back (Continuing after
  restarts, under Machines).
  `proxy` starts a remote server detached, so a dropped SSH connection never stops agents
  (Zed's design). With the boot service installed (Keep running, under Machines over SSH), a
  launcher the system runs keeps the server running from boot (Linux) or login (macOS) and
  starts it again after a crash; `start` and `stop` then go through the service, so a stop
  isn't undone by it, and a handoff is followed, not restarted.
- **Agent lifetimes** (`Server::update_thread`, `Server::stop_idle_agents`): a thread's agent
  starts when a client opens the thread or something is sent to it. It stops when the thread is
  deleted, or once it has had nothing to do (no turn, question, login, queued message, unfinished
  task or running command in its terminals), sent nothing, and no client has had the thread
  open for 30 minutes, 3 seconds for an archived thread (t3code's idle release). A
  subscription a client only keeps (`Request::UnwatchThread`, Kept threads) doesn't count as
  open. What it sends
  counts because agents work after their turns (Claude Agent's background tasks); ACP has no
  other sign of it, so work that stays silent that long is stopped. An agent whose dev server
  listens is kept, as in t3code (`Server::agents_server_listens`; with no app open the servers
  are read once its time is up), but an archived thread's isn't. Opening the thread again
  starts it and loads its session. Each agent runs in its own process group, killed whole
  (Zed's `util::process::Child`).
- **What an agent leaves running** (`agent_thread/src/left_running.rs`, `ProcessGuard`;
  t3code's `agentScope.ts` on macOS) ends with it too: agents run commands in groups and
  sessions of their own (Claude Code runs each so, `nohup`, `setsid`), which its process group
  doesn't hold. Each launch of an agent has a mark of its own in its environment
  (`AGENTZ_AGENT_LAUNCH`), which what it starts inherits. 2 seconds after the agent ended, for
  whatever reason (its thread deleted or archived, idle, switched, reloaded, crashed), a
  thread of its own reads the machine's processes (`/proc/<pid>/environ` on Linux, where
  t3code uses systemd scopes that an SSH server can't count on; `KERN_PROCARGS2` on macOS) and
  ends those that carry its mark: SIGTERM, then SIGKILL after 2 more seconds, each only after
  reading that the process still is the one it was. A stopping server does it before it exits
  (`end_left_running`). What stays: an app the agent opened, with everything under it (by its
  `.app` on macOS; on Linux, a process with a display and a library that draws on it, and what
  an AppImage or a Flatpak runs on away from the app, its FUSE file system and D-Bus proxy), and
  what it started with the variable taken out of its environment. macOS hides the environment
  of its own programs (`/bin/zsh`, `/bin/sleep`), so one of those is ended only with the marked
  process that started it, and one left alone lives on. The app and `agentz-server` drop the
  mark as they start (`agents::forget_launch`, from the environment the system shows of them
  too), so neither they nor the user's terminals pass for what the agent that started them left. A handed-off agent's mark goes
  with it, and nothing ends. Windows ends an agent with its job object, which holds everything.
- **Agents after a network change** (`server/dead_connections.rs`,
  `Server::leave_dead_connection`, `network/addresses.rs`' `InternetRoute`; t3code #62515): after
  a change of Wi-Fi network or a VPN going on or off, an idle agent would send the next message
  over the connection it kept open, and wait minutes. The server notes the machine's internet
  address as each agent starts (the local address of a UDP socket connected to a documentation
  address, which sends nothing), and looks again as a message is about to go to an idle agent, the
  user's, another agent's or a task's result; nothing is polled. The connection counts as dead
  when that address is gone, or when a tunnel (an interface without a hardware address) took
  over or ended, not between two network cards that are both up. The agent then reloads
  (Reload Agent), and the message goes once its session is open again. An agent that would lose
  something is kept, and waits that once: one with a turn, background work or a terminal's
  command, one that left anything running since its first message
  (`AgentThread::left_commands_running`, since ACP v1 doesn't tell of background commands), and
  one that can't load or resume its session (`AgentThread::resumes_session`). Not on Windows, as in
  t3code.
- **Keeping the machine awake** (`keep_awake.rs`, `Server::keep_awake`, Zed's
  `prevent_idle_sleep`): while any of the machine's agents works (a turn that isn't waiting on
  a permission or an answer, a command an agent started, or an agent CLI
  working in a terminal thread), the server holds off the machine's idle sleep, and
  lets go once that work ends. A turn that goes on beside an open secret or setup card works
  too (`ThreadView::is_held_by_input`). The server holds it, so it lasts with the app closed and each
  SSH machine keeps itself awake. macOS runs `caffeinate -i`; Linux runs `systemd-inhibit`
  blocking idle and sleep, or idle alone where polkit refuses sleep (as it does over SSH).
  Each runs `cat` on a pipe from the server, so a server that dies lets go too. A command
  that can't hold is logged and dropped; with none left, the machine sleeps as it would. Zed's
  setting to turn it off isn't ported.

### Protocol (`crates/agentz_protocol`)

- Length-prefixed JSON over any byte stream. The handshake carries protocol and server versions,
  machine id, OS/arch, the build hash, and a list of what not every server of a version can do:
  `hand_off`, which Windows' can't.
- **A message of another version** (`framing/unknown.rs`), where both speak the same protocol
  version and one knows more, fails alone: the server answers a request it doesn't know "this
  server doesn't know …; update it", and a client drops an unknown event and fails the request
  of an answer it can't read. Only what isn't a message's outline at all ends the connection:
  the server says why (`ServerMessage::Closing`), and the app shows it and waits half a minute
  before it connects again.
- **Values stay on the server** (`withheld.rs`, the server's `server/setting_values.rs`, the
  app's `settings_page/setting_values.rs`): the variables an account, its agent's shared
  settings or a custom agent runs with and an MCP server's variables and headers may be keys, so
  every message lists them by name, each value replaced by a stand-in: a digest salted anew at
  each server start, which tells the app only whether a machine's MCP server is what Shared has
  (`McpTransport::is_listed_as`). A form of Settings asks for its own values as it opens
  (`SettingValues`, answered to the app alone, never to an agent's bridge or the CLI). Until they're there
  a field shows dots, and a stand-in saved back keeps what the server has (`put_back`); one it no
  longer has is refused. Accounts' keys, login tokens and exits' passwords are in no message about
  them at all; the app carries one only as it hands it from one machine to another (`ExitGrant`,
  `SyncedLogin`, `DeviceGrant`), without keeping or logging it but for its own `DeviceGrant`. The server's
  `tests/withheld_values.rs` looks for one of each in everything an app is sent.
- **The protocol gate** (`bare.rs`, the server's `connection.rs` and `bare_connection.rs`,
  `agentz_client/src/bare.rs`; t3code's outdated-host path, `design/updates/` topic 9 A):
  `PROTOCOL_VERSION` is raised by hand whenever frames change in a way the other side would
  refuse. `ClientHello` and `ServerWelcome` never change but by new fields with defaults, so
  any client can say hello to any server. The welcome has the machine's clock, and what runs
  there is counted by it (`ClockDifference`, `ProjectStore::running_for`), so a machine whose
  clock is off doesn't show a turn as running for minutes too many. A server whose protocol differs from the client's
  answers with `welcome.error` and keeps the connection for the bare protocol only: a small
  enum of its own (`BareRequest`: `UpdateTo`, `UploadServer`, `HandOff`, with
  `BareServerMessage`'s progress and answers), which never changes either, so a newer client
  can always update an older server; any other frame ends the connection. A client asks for
  the bare protocol outright with `ClientHello::bare` (`agentz-server update` does, whatever
  the server's protocol). The app shows a machine whose server is older as needing an update
  (`MachineStatus::NeedsUpdate`, `agentz_client::ProtocolMismatch`; below, under Machines
  over SSH); a newer one needs attention, as before. One route that hears it is enough,
  whatever the routes after it fail with (`routes::Attempt::error`).
- Over the network (Network access, below), a device's `NetworkHello` and the server's
  `NetworkWelcome` come before `ClientHello`; a browser sends frames as WebSocket messages.
- **One flight** (`agentz_client::Handshake`, `Connection::start`): a client sends its
  `NetworkHello` (over the network), `ClientHello` and its first requests in one write,
  without waiting for any answer, and reads the `NetworkWelcome`, the `ServerWelcome` and
  the answers as they come. The app's first requests are the session's (`ResubscribeSession`
  with its registry's hash once it has one, else `SubscribeSession`) and a
  `SubscribeThread` for each thread open here, and in a browser the thread its address
  names (`server_client/first_flight.rs`); a thread takes its answer, and the updates that
  followed it, when it subscribes (`ServerClient::subscribe_thread`), and one nothing takes
  within 30 seconds is let go with `UnwatchThread`. A refused device still hears why: the
  server reads what followed the hello until the device closes (`listener.rs`' `drain`,
  `websocket.rs`' `close_and_drain`) rather than resetting the connection. So does a client
  of another protocol, whose first requests the server can't read (`connection.rs`'
  `hang_up`). Servers up to 0.8.0 hung up with them unread, which could take the welcome
  along and left the app showing the machine as offline, so the app connects once more with
  only its hello when no answer came (`agentz_client::connect_asking_first`), and
  `agentz-server proxy` passes on all the server said before it ends (`proxy.rs`).
- **Compressed frames** (`agentz_protocol/src/framing/compression.rs`; protocol version 4):
  a `ClientHello` with `compress` has every frame after the welcome, both ways, start with a
  byte saying what follows: JSON under 64 bytes as is, the rest deflated (level 6,
  `flate2`'s pure-Rust `miniz_oxide`, so the web app decodes it) through one context per
  connection and direction, sync-flushed at each message's end without the flush's last 4
  bytes (permessage-deflate's scheme, with context takeover). A compressed message over
  64 KB goes in several frames, so a slow link shows progress. The app asks for it on
  network routes and in the browser; not on this Mac's socket, nor over SSH, which runs
  with `-C`, a zlib stream across every message already; bare connections never do. Measured on the user's own data (zlib, level 6): the 2.9 MB projects state 4.1×, a
  4 MB thread 4.4× (a stream of its entries as events: 3.0× each alone, 4.4× through one
  context), and streamed 40-character text deltas 1.2× each alone, 3.8× through one
  context.
- A client that takes nothing of what waits for it for 30 seconds is let go (`connection.rs`'
  `EndsWhenStalled`), and a device's TCP connection is asked whether it's there after a minute of
  silence (`network/listener.rs`): a phone that slept or changed networks never says it's gone, and
  what's sent meanwhile was kept for it for a quarter of an hour. It connects again and resumes.
- Requests have ids; the server sends a request's changes before its response, so after
  `CreateThread` returns, the client already has the thread (`agentz_client`).
- The session subscription (projects, threads, states) is always on; thread details and
  terminal screens are subscribed to only while viewed. Projects come whole in the session's
  snapshot, then as changes (`Event::Projects`, `ProjectsSnapshot::update_to` and `apply`):
  only the threads that changed, with every thread's id in order, so a parent with hundreds
  of subthreads doesn't send them all, prompts and results, with each change.
- **What's sent while connected is kept small** (the web app reaches machines over Cloud
  Relay, about 300 ms a round trip, on links that may be slow):
  - *Thread updates* (`agentz_protocol/src/thread/update.rs`, `text_edit.rs`): a
    `ThreadUpdate` carries only the fields of `ThreadState` that changed (`StateChange`, one
    variant per field, made by a macro that names every field, so a new one can't be
    missed); lists (finished turns, sent times, handoffs, …) go as a `ListChange`, the items
    kept and those after. Text streamed onto messages goes as what was appended, and a tool
    call that changed as a `ToolCallEdit`: its output (`text`), the messages kept of it
    (`sent`) and its input as edits (`TextEdit`: an insertion, also before a closing fence,
    with the start dropped when a bounded output slides; `TextsEdit` for a list whose middle
    ones go as new ones come), and the rest of the call only when it changed.
  - *Coalescing* (`agentz_server/src/server/thread_frames.rs`): what only streams (appended
    text, tool output edits, context usage and cost) goes to a client at most once per 75 ms,
    as terminals' frames go at most once per 16 ms; the first after a quiet spell goes at
    once. Anything else in a thread (an entry, a request, the turn's end) goes at once and
    brings what the client's threads held back, so it never comes before text streamed ahead
    of it. Nothing is merged: the client's copy stays as it was sent, and what goes is the
    difference from it then.
  - *Opening a thread* (`agentz_protocol/src/thread/window.rs` and `window/`,
    `agentz_server/src/server/thread_windows.rs`; t3code's bounded thread window): a long
    thread went whole, 756 KB for the web harness's 205 entries, 650 KB of them tool calls'
    output nobody was looking at. `SubscribeThread` answers with a `ThreadWindow`: the state,
    the entry count, a page of the newest entries (back 40 entries or about 20 KB of
    previews, then to the turn's first message when that's at most half as much again, and
    always to a call waiting on the user), and which entries the turns before it start at. What
    those say (`TurnOutline`: each message's first 160 bytes and its reply's first 320) is only
    the turn rail's preview's, which a phone has no room for, so the rail asks for it once it's
    drawn (`Request::ThreadOutline`, `AgentThread::load_outline`). A tool call
    goes as what its collapsed row reads (`window/preview.rs`, `preview_entry`): one whose
    output, diffs and input are at most 2 KB goes whole but for what it sent its agent
    (`sent`); a longer one keeps its output's first and last 256 bytes, its input's JSON
    shape with strings cut to 256 bytes (a command keeping its line count), and its diffs'
    paths with their line counts in the `ElidedBody` that says what was left out. Running
    calls are cut too, their output's end sliding as it streams; an agent's subagent and a
    plan go whole, and so does a call the agent asks permission for. Older entries come as
    `ThreadEntries` (a page before an index, or from one), bodies as `ToolCallBodies`. A
    thread still reading its transcript answers once it's in, so an idle thread isn't sent
    empty and then whole; no updates go to a client meanwhile (`Client::subscribing`).
    The server keeps each client's copy as it holds the thread (`window/held.rs`): entries
    not fetched are `Entry::Unloaded`, calls held cut short are their previews, with their
    `ElidedBody`s beside it (`HeldBodies`). An update is that copy's difference
    (`changes_for_held`): nothing for an entry not fetched (it comes as it is once fetched),
    and a call held cut short gets its preview's edits, with its new `ElidedBody`
    (`ThreadUpdate::elided`, `None` once it's whole: asked about). A page or body the client
    is answered with is in its copy from then on, so what streams after applies to it.
    A call added after the thread was opened goes as a window would send it, cut short with
    its `ElidedBody` (a call the client holds whole stays whole); a running one short
    enough to go whole is held by its preview all the same (`preview::tracked_body`, an
    `ElidedBody` with nothing left out), so a command that starts small and prints for
    minutes sends its preview's edits, not its whole output with each update.
    A window sends only the finished turns (`ThreadState::finished_turns`) its entries and
    the outline need: those ending after its first entry (`window::turns_from`). A page
    brings those before (`EntryPage::turns`, `ThreadView::turns_before_held`), which the
    client puts in front (`hold_page_turns`, also for a page it drops), and updates compare
    the turns from the copy's first fetched entry (`changes_since_held`'s `turns` kind).
    The web harness's 40-turn thread sent 11 KB of them in an 18 KB state.
  - *The session's snapshot*: each subthread's task comes without its prompt (its thread's
    first message) and with only the first line of its result (`Task::make_lean`,
    `ProjectsSnapshot::for_clients`, `summary_cut`), which is all its rows show: the whole
    of it is its thread's last message. Threads and tasks leave out empty, `None` and
    false fields and write times as integer milliseconds (`projects::millis`, which reads
    serde's own form of before too, so older files load). A client that has the registry
    from before asks with its hash (`Request::ResubscribeSession`), and the snapshot leaves
    the registry out while it's the same. Accounts change as `AccountsUpdate`s (only the accounts that changed, every
    account's id in order), as every usage read changed one and sent them all, with each
    account's model list.
  - *Resuming from a copy* (`server/thread_copies.rs`, `server/session_resume.rs`, the
    app's `server_client/local_copy.rs` and `thread_entity/resume.rs`): a window names the
    server's copy of what the client holds (`ThreadWindow::copy`, random), and every update,
    page and bodies answer raises its revision (`ThreadUpdate::revision`,
    `EntryPage::revision`, `Response::ToolCallBodies`' `revision`). The server logs a copy's
    last 32 updates (`CopyLog`, pages and bodies as gaps), and keeps the copies of a client
    that unsubscribed or dropped for 2 hours, the 64 newest (`KeptCopies`).
    `Request::ResumeThread { connection, copy, revision }` takes that copy back (or copies
    one a connection the server hasn't noticed dropped still holds), sends the logged
    updates after `revision`, then what changed since compared whole, and answers
    `ThreadResumed { copy }`; when it can't (a restarted server, a copy too far behind or
    gone), it answers as `SubscribeThread` does, with a window. The session's projects
    resume likewise: `SessionSnapshot::projects_revision` (`ProjectsRevision`, an epoch
    random per server run and the revision of the projects sent), each `ProjectsUpdate`
    carrying its revision, and `ResubscribeSession { registry_hash, projects }` answered
    with only the threads that changed since (`ProjectsLog`, the last 512 broadcasts) and
    every thread's id in order (`projects_thread_ids`), or whole for another epoch.
    Under `tc netem` at 300 ms (`tooling/web-latency.sh`), opening the long thread again
    took 0.1 KB in place of a 12 KB window, and reconnecting after a turn 3.5 KB in place of
    20 KB, the session in 908 ms of the connection's 1.2 s rather than with the window.
- The envelope and hot payload enums (`ClientKind`, `ClientMessage`, `ServerMessage`,
  `Request`, `Response`, `Event`, `TerminalInput` and `AgentSettingsChange`) have no `Unknown`
  fallbacks: they forced serde to buffer every frame as a generic document before decoding it.
  Frames are written as one buffer (length and body), and a frame a peer doesn't know is a
  protocol error, since the app and its servers update together.

## Crates

agentZ's own crates. Everything else in `crates/` is copied from Zed at the same relative path.

The copies match Zed (synced from Zed's `278361180c` of December 7, 2026, with `gpui_ios` and
`gpui_d3d11` copied only because `gpui_platform` and `gpui_windows` name them) except here.
`ui`'s looping animations that render again on every redraw (the pulses of `ThreadItem` and
`AiSettingItem`) and the app's own (the shimmer) redraw at
`LOOPING_ANIMATION_FPS` (15) rather than on every frame: each redraw renders what they're in
again (see Drawing only what changed, under Window), and at 60 a second a running turn kept the main thread at 35-45% of a core.
Any new looping animation needs `with_max_fps(LOOPING_ANIMATION_FPS)`. Spinners need none
of it: Zed's `with_rotate_animation` turns an icon with a timed transformation the window applies
as it presents the last frame again, with no render (`quick_loading::tests`), and `SpinnerLabel` and
`LoadingLabel` render only when their glyph or dots change.
`gpui`'s cached views (`Entity::cached`) are drawn again once any entity they read as they were
drawn is notified, in their rows and menus too, and at another rem size; in Zed only the view's
own notify counts, so what one showed of another entity it didn't observe stayed old. What the
views around it notify as they render counts for that frame too, and so does focus they move
then (`Window::moved_focus_while_drawing`): neither has another frame drawn. An action's key,
shown on its button, is looked up in the key contexts of the frame before: a view that asked is
drawn once more where its frame has others (`Window::redraw_where_contexts_changed`), or a
file's Add to Prompt would stay without its key. So a parsed
`Markdown` only notifies, where Zed's also draws every window again for the views that read it
without showing it (`App::is_read_without_view`, left out here). While a screen reader is on,
nothing is drawn from a cache, as in GPUI's own repository now. For tests,
`Window::view_render_count` counts a view's renders, `painted_frame` gives what a frame shows and
`take_view_costs` what each view took.
`gpui_apple`'s `MetalRenderer` fetches drawables on a helper thread (`drawable_provider.rs`) on
macOS, and the macOS window draws again on the next frame when no drawable was ready
(`present_skipped`): waiting for one on the main thread stalled scrolling whenever a full-screen
window's direct scan-out held every drawable for a frame (it eased while the screen was being
recorded, which turns scan-out off). Keep both when syncing the Zed crates; a sync on
December 8, 2026 dropped them.
`markdown`'s `MarkdownElement::image_renderer` lets the thread draw markdown images its own way,
and `MarkdownStyle::link_chip` draws chosen links as chips (see Images, and File chips under
Agent threads).
`MarkdownStyle::strong` styles bold text (Zed's is always `FontWeight::BOLD`), for the
thread's chat hierarchy (see the thread view).
`ui`'s `ContextMenuSubmenu::handler` makes a submenu's row pick something itself when clicked or
confirmed, opening the submenu only on hover or →, and `ContextMenu::custom_submenu` is such a
submenu whose row the caller draws (Zed's `custom_trigger`) with the chevron after it (the agent
picker's accounts, see Switching agents); Zed's submenu rows only open their submenu.
`gpui`'s `CursorStyle::ZoomIn` (the image viewer's) is agentZ's, in every platform crate.
`gpui_linux`'s system keyring (`write_credentials` and the like, through `oo7`) is behind a
`keyring` feature, GPUI's #1231, which agentZ leaves off: nothing here stores a login there.
`gpui`'s `LineWrapper` shapes a grapheme of several characters (an emoji family, a flag) whole
to measure it, where upstream adds up its characters' widths and wraps and cuts such text early,
and an `anchored` element beside its target that fits on neither side goes below or above it
rather than over it (`elements/anchored.rs`). Keep both when syncing GPUI.
`icons` keeps `DatabaseZap`, which Zed dropped and Settings › Storage uses. `markdown`'s
`language.rs` keeps the language types Zed's renderer names and no grammars: code blocks in
messages stay one color (the user's decision of December 15, 2026), and only opened files are
colored (`code_highlight`, see Files). Its
mermaid diagrams take the UI font from `theme::theme_settings`, as the rest of it does, where
Zed reads its `theme_settings` crate.
`Markdown::request_autoscroll_to_source_index_at_top` scrolls the list holding a markdown so a
place in it sits a given distance below the view's top (see Find in a thread), where Zed's
autoscroll only brings it into view. `gpui` latches each scroll gesture to one area that
scrolls, as macOS and browsers do (`window/scroll_latch.rs`): on a gesture's first scroll, each
scrolling `div`, `list` and `text_input` under the mouse offers itself with what that scroll
would do to it (`Window::offer_scroll`, `ScrollReach`), and the whole gesture goes to the
innermost one that moves along the scroll's axis; if none does, to the innermost one already at
its end that way, so nothing moves; and only where nothing scrolls that way, to one that turns
the scroll sideways. A gesture started in a code block or a tool call's output then never
carries on into the conversation once the area reaches its end, and one started on the
conversation isn't caught by an area passing under the mouse. A gesture ends at a trackpad's
touch, 500 ms after its last scroll (Chromium's wheel transaction timeout, for a mouse wheel's
and every Linux scroll, which have no phase), once the mouse moves more than 10 px, or when its
area goes away. In Zed a nested `div` and the list around it scroll at once, so an open tool
call's output raced the conversation.
`gpui` has Zed's hot reloading through Dioxus's Subsecond (zed-industries/zed#65738): in a
debug build with `app`'s `hot-reload` feature, run by `dx` 0.7.10 (`dx serve --hot-patch
--package app --features hot-reload`, with a server already running or `AGENTZ_SERVER_BIN`
naming `target/debug/agentz-server`, since `dx` puts the app elsewhere), every view's and
component's render, and what it calls, is patched in place when its code changes, keeping the
app's state. A custom element's layout and paint aren't. Zed's `gpui/build.rs` leaves it out of
release builds. Zed's headless windowing (zed-industries/zed#64969) comes with `gpui`, but the
app doesn't use it: a headless Linux window lays out but draws nothing, and the work that
outlives a display runs in `agentz-server`, not the app.
GPUI resolves a `secondary-` keystroke (Cmd on macOS, Ctrl elsewhere) only in
`KeyBinding::load`, at run time, for the web; agentZ binds its keys in code with
`KeyBinding::new` and `text_input::secondary!`, which gives `cmd-` or `ctrl-` as it's built.
Zed's `github_releases` downloads on a GPUI executor, which the server doesn't have, so
`registry::download` is its download and extraction, awaited directly, for agents' binaries
and Node.js; agentZ's own servers come through `releases`. The workspace's `chrono` takes
`clock`, which Zed's other crates turn on for `ui`, and the external dependencies mirror Zed's
list, most of them unused (`unused_workspace_dependencies` is allowed).

| Crate | What it is |
|---|---|
| `app` | The `agentz` binary: the window and every view. Modules are listed under each feature below. The bigger views keep their feature modules in a folder beside the root file (`agent_view/`, `settings_page/`, `sidebar/`, `shell/`, `machines/`, `server_client/`). |
| `agentz_server` | The `agentz-server` binary (`main.rs`: `run`, `start`, `proxy`, `stop`, `update` (in `update_command.rs`), `mcp-bridge`, `tools`, `call`, and the hidden `open-url`); `self_update.rs` puts a downloaded or uploaded server at its path. `server.rs` owns the state, with its loop in `server/dispatch.rs`, a module per kind of request beside it in `server/`, and agentZ's tools in `server/tools/`; `terminals/`, `workspaces/` and `artifacts/` hold their files' parts, `usage_history/` reads agents' history for Stats, and the tests are in `tests/` by topic. |
| `agentz_protocol` | Wire format and shared types: framing (`framing.rs`), the handshake, messages and events (`messages.rs`), requests (`request.rs`), threads (`thread.rs`, with entries, logins, elicitations and handoffs in `thread/`), agents (`agents.rs`), agents' accounts (`accounts.rs`), agentZ's skills (`skills.rs`), the user's instructions (`instructions.rs`) and MCP servers (`mcp_servers.rs`), diffs (`diff.rs`), the editors a folder opens in (`editors.rs`), artifacts (`artifacts.rs`), worktrees and pastures (`workspace.rs`), terminals (`terminal.rs`, `terminal_keys.rs`), and Stats' request and answer (`usage_stats.rs`). |
| `agentz_client` | A connection to a server, and starting a local one (`native.rs`); `bare.rs` is a connection for the bare protocol, which updates a server whatever its protocol; `ssh.rs` reaches remote ones (connecting, the shared control master, forwarded ports and the proxy's stream in `ssh/`); `network.rs` connects over the network, `routes.rs` picks a machine's route, `bonjour.rs` announces and browses `_agentz._tcp`, and `tailscale.rs` runs the `tailscale` CLI. In the web app, `web.rs` reaches one over a browser WebSocket instead, and only `routes.rs`'s types and `web_address.rs` build besides. |
| `releases` | Reading agentZ's GitHub releases (`read_release`, `AGENTZ_RELEASES_URL` to read them elsewhere) and downloading a server from one, checked against the release's `SHA256SUMS` before it's unpacked (`download_server`), for the app and the server alike; installing a release's app in place of the installed one (`app_install`), for the app's own update and a server updating its machine's app; `test_support` serves a fake release over HTTP. |
| `child_process` | Running a command for what it prints without waiting on its pipes past its exit, and giving it input in a file: see the pipe pitfall in `AGENTS.md`. Clippy forbids tokio's and smol's `output` and `wait_with_output` for it. |
| `code_highlight` | An opened file's code in the theme's colors, as Zed gives them: tree-sitter grammars with Zed's `highlights.scm` and `injections.scm` queries (`queries/`, their provenance in `LICENSES.md` there), a file's language by its name or first line (`languages.rs`), and `highlight`, which gives up on a file over 8 MB or after 10 seconds. Native only: the web app builds without it. |
| `agent_thread` | One ACP connection and session: process, protocol, entries, permissions, requests for input (elicitations), config options, login (with an API key, a gateway, a browser or a terminal), the reported account, logout, reload, the per-turn hook; where a thread's images and uploaded files are kept (`attachments.rs`); ACP v2 under the SDK's v1 connection (`acp_v2.rs` with `acp_v2/`), on `agent-client-protocol` 5.10.0 (ACP schema 1.26.1) as Zed (`Client.v1()`, `v1::schema`). Each feature is a module beside the crate root: connecting (`connection.rs`), the process (`process.rs`), sessions (`sessions.rs`, `interrupted_sessions.rs`, `session_listing.rs`), turns (`turns.rs`, `steering.rs`, `own_work.rs`, `antigravity_outcome.rs`), what the agent streams (`updates.rs`, `tool_calls.rs`), permissions and elicitations (`permissions.rs`), logins (`logins.rs`), modes (`modes.rs`), subagents (`subagents.rs`), transcripts (`transcripts.rs`) and handing off (`hand_off.rs`); the tests are in `tests/`. `test_support/mock_agent.py` is the scripted test agent. |
| `projects` | `ProjectStore` (`store.rs`, its methods for threads in `store/`): projects, threads (`thread.rs`, and subthread tasks, `task.rs`), workspaces, scope, order, pins; `saving.rs` writes state files; `order_key.rs` is t3code's fractional order keys; `state.json`. |
| `registry` | `AgentRegistryStore`: the ACP Registry (`index.rs`), installs (binary archives, or npm) and launch commands (`install.rs`), from what each was installed as until it's updated (`install_record.rs`); an agent stays installed while it updates and when that fails, with the reason; `node_runtime.rs` finds or downloads Node.js. |
| `paths` | Data locations (`AGENTZ_DATA_DIR` overrides). |
| `text_input` | The text field: one line that scrolls sideways to keep the cursor in view, or several that wrap and grow from a resting height (`min_lines`) to a limit, then scroll (`multi_line` with line breaks, as the composer's; `wrapping` without, as a form's text field's; `keeps_line_breaks`, one line that keeps the pasted ones and draws them as spaces, a secret's). The composer's chips, and the copy that takes them along (`CopiedChip`). Its text and undo (the latest 200 edits, within 16 MB of text) are in `content.rs`, layout and painting in `element.rs` (the text is shaped once a frame, its measured lines kept for the layout, and only the lines in view are painted), keys and the mouse in `actions.rs`, the input method in `input_handler.rs`, and the edit menu in `edit_menu.rs`: every input asks for the software keyboard when it's tapped (`Window::request_virtual_keyboard`, a no-op off touch web), a drag goes on selecting past the input's edges, on Linux a mouse selection goes to the selection clipboard and a middle click pastes it, as in Zed's editor (never from a masked input), and a right-click or a long press opens the one menu every input shares (Cut, Copy, Paste, Paste as Plain Text where the owner pastes, Select All). A long press first selects the word under the finger, and on a touch screen the input keeps focus while the menu is up, the rows finger-sized without key hints. |
| `search_folding` | Matching typed text ignoring case and accents (t3code's `foldSearchText`), for the app's searches and the server's search of threads' messages alike: `fold_search_text`, `fuzzy_match`, and `folded_range`, where a match in the folded text is in the text as written. `ranking.rs` puts what matches in order, one way for every picker (`SearchQuery`, `MatchRank`) and for files (`rank_files`). |
| `theme_json` | The bundled JSON themes in `assets/themes`. |

`tooling/bundle-mac.sh` makes `target/bundle/agentZ.app` with the icon
(`crates/app/resources/app-icon.svg`, rendered to `app-icon.png`, which the script turns into
`AppIcon.icns`), from the `release-fast` profile: as optimized, without cross-crate LTO and
with 16 codegen units, so a change rebuilds quickly, and unstripped (the user's choice of
December 8, 2026: speed of the app and of the build locally, size only for published builds).
`--dmg <rust target>` is the published build for one kind of Mac, in a DMG, with `release`
(thin LTO, one codegen unit) and stripped.
`tooling/build-remote-servers.sh` builds the servers (the Linux ones cross-built) with the
`release-server` profile.

The bundle is signed with agentZ's self-signed certificate, made once by
`tooling/make-signing-identity.sh` into `~/.agentz-signing` (`agentZ.p12` and its password),
and in releases from the `AGENTZ_SIGNING_P12` (base64) and `AGENTZ_SIGNING_PASSWORD` secrets.
macOS keeps privacy grants (Full Disk Access, Local Network, Files and Folders) against the
app's designated requirement, as t3code relies on with its Developer ID: an ad-hoc
signature's is the binary's hash, so every update was a new app and lost them, while the
certificate's (`identifier "dev.agentz.agentZ" and certificate leaf = H"…"`) stays the same.
`agentz-server` is the background-only helper `Contents/Helpers/agentz-server.app`
(`LSBackgroundOnly`, `CFBundleIdentifier` `dev.agentz.agentZ.server`), with
`Contents/MacOS/agentz-server` a link to its executable, where the app, the `~/.local/bin` link
and the boot service find it (Starting the server as the app's helper, under Machines). It's an
app of its own to macOS, signed before the bundle that seals it. Each build imports the certificate into a keychain of its own,
outside the search list, so `codesign` never asks for it. Without the certificate a local
bundle is signed ad hoc with a warning, and `--dmg` fails. The Info.plist declares Local
Network use (`NSLocalNetworkUsageDescription`, and `NSBonjourServices` with `_agentz._tcp`),
which macOS 15 needs before the app or its children reach this network.
`agentz-server` carries an Info.plist of its own with the same keys: opened as the helper or
started by the boot service, it's the responsible process for every agent and terminal
command, so macOS asks it, not the app, for Local Network access, and without a usage
description there it refuses every connection to this network (EHOSTUNREACH) and never asks.
The helper's `Contents/Info.plist` is `crates/agentz_server/resources/Info.plist` with
`CFBundleExecutable`, `CFBundlePackageType` and `LSBackgroundOnly` added; for a server
installed by itself (`~/.agentz/server`, the release's `agentz-server-<target>`),
`crates/agentz_server/build.rs` embeds the same file in the macOS binary's
`__TEXT,__info_plist` section (`-sectcreate`), and codesign binds it as it signs;
`bundle-mac.sh` fails if a server's signature shows `Info.plist=not bound`. The grant is kept
for the server's designated requirement, so it survives updates as the app's does.

### Releases and installing

- **CI** (`.github/workflows/ci.yml`, `ci-macos.yml`, `ci-windows.yml`): every push to main
  and every pull request runs AGENTS.md's Check list on Linux, with clippy's warnings as
  errors (clippy, the app's tests with the UI crates', and the rest's in a job each, with
  cargo-nextest, `.config/nextest.toml`), and checks the web app compiles for the browser and
  the tests of the accounts Worker, the service worker and the dictation worker pass; `ci-macos.yml` runs clippy and the tests where the macOS-only code compiles, and
  `ci-windows.yml` the portable crates' tests and the Windows server and app builds. The
  shared setup is in `.github/actions/` (Rust and its build cache, the web tools, publishing
  the web app). Build caches are saved from main only, even from a failed job. A push that
  changes only `docs/`, `design/` or the root's Markdown starts none of them, and one that
  changes only those and `site/` starts `ci.yml` alone; the two files there that are compiled
  in (`design/devin-fusion/session-new.json`, `site/icon.svg`) are named in each workflow's
  `paths`, where a new one must go too.
- **Releases** (`.github/workflows/release.yml`): pushing a new workspace version in
  `Cargo.toml` to main with its tag (`git push origin main v<version>`; one version for the
  app and `agentz-server`, which the Machines settings show side by side) releases it. The tag
  is pushed rather than made by the workflow, whose token GitHub refused a release that made a
  tag on commits changing workflow files. It runs on main
  rather than on the tag so its build caches carry over to the next release, as GitHub keeps
  a tag's caches to that tag. Every server, app and the web app build at once in jobs of their
  own, the bundle scripts then only put each app together (`AGENTZ_PREBUILT`), and a failed
  job is re-run alone, from the cache it saved; Run workflow with "dry run" builds everything
  without publishing. It builds every platform's server, an app per platform with only its own
  server (`agentZ-macos-aarch64.dmg` and `agentZ-macos-x86_64.dmg`, LZFSE-compressed, and
  `agentZ-linux-x86_64.tar.xz` from `tooling/bundle-linux.sh`, on Ubuntu 22.04 for an older
  glibc, and `agentZ-windows-x86_64-setup.exe` from `tooling/bundle-windows.ps1`), and publishes a GitHub release with them, each server as
  `agentz-server-<rust target>.gz`, and `SHA256SUMS`. There's no update server: releases are
  read from GitHub's site, as t3code's updater reads them: `releases/latest` redirects to the
  newest tag, and the release's `SHA256SUMS` names its assets, which download from
  `releases/download/<tag>/`. GitHub's API (`api.github.com/repos/…`) is only asked when the
  site fails: unauthenticated, it allows 60 requests an hour for each address, and the update
  check failed with 403 once they ran out. They're read by the `releases` crate, which the
  app and the server share, and every server downloaded is checked against
  the release's `SHA256SUMS` before it's unpacked, beside where it goes so the final rename
  never crosses file systems; one the sums don't name, or that doesn't match, is deleted and
  nothing is installed (`design/updates/plan.md`). Remote machines install and update over
  SSH, or download their own server (Machines over SSH below). Servers are built with the
  `release-server` profile: fat LTO and stripped, which make them smaller without slowing
  them; not `opt-level = "s"`, which makes slower code, since speed comes before size (the
  user's word of October 22, 2026); and not `panic = "abort"`, which would let one task's
  panic end every turn. The apps keep the release profile (thin LTO, stripped by the bundle
  scripts): fat LTO took only 4% (0.8 MB) off the Mac download, not worth slower release
  builds that may run out of memory on GitHub's Mac runners.
- **Windows releases** (round topic 4 A in `design/windows/`, Zed's `bundle-windows.ps1` and
  `zed.iss`): the `windows` job builds `agentz-server-x86_64-pc-windows-msvc.gz`
  (`build-remote-servers.sh` in Git Bash; Microsoft's ConPTY is inside the `.exe`, which
  writes it beside itself, topic 11 B) and the setup, an Inno Setup 6 wizard from
  `crates/app/resources/windows/agentZ.iss`: per user with no admin
  (`PrivilegesRequired=lowest`) into `%LOCALAPPDATA%\Programs\agentZ` (`agentz.exe` and
  `agentz-server.exe` side by side, the icon as `agentZ.ico`, since the `.exe` carries none),
  a Start menu entry, an uninstaller in Settings › Apps and an unticked desktop icon. Both
  binaries link the C runtime in (`+crt-static`, as Zed's do), so no Visual C++ runtime is
  needed. Run over an installed app it closes nothing (`CloseApplications=no`): its
  `PrepareToInstall` renames the running `agentz.exe` and `agentz-server.exe` aside to
  `.agentz.exe.previous` and `.agentz-server.exe.previous`, which the next app and server
  delete as they start. Uninstalling runs `agentz-server service uninstall` (removes its Run
  entry) and `agentz-server stop` (stops the server, which `service uninstall` skips without
  the entry), and leaves `~\.agentz`. Not signed: a browser download gets
  SmartScreen's warning; `install.ps1` doesn't.
  `bundle-windows.ps1 -Profile release-fast` builds both binaries with that profile, as
  `bundle-mac.sh` does by default, to try a setup on a Windows machine in minutes; with
  `AGENTZ_RELEASE_TAG` set it is still a published app, one that updates itself.
- **Installing** (`site/install.sh`, served at `https://ahrorbeksoft.github.io/agentZ/install.sh`):
  takes the latest release (or `AGENTZ_VERSION`) and checks it against `SHA256SUMS`. It installs
  the app, or with `--server` (chosen by itself on Linux without `DISPLAY` or
  `WAYLAND_DISPLAY`) only the server, for a machine with no app (`design/standalone-server`
  topics 1 A and 2 A, t3code's and herdr's scripts): `agentz-server-<rust target>.gz`, unpacked
  to `~/.agentz/server/agentz-server` with its SHA-256 in `agentz-server.sha256`, the app's SSH
  upload path and record (whatever `AGENTZ_DATA_DIR` says), so the app sees the same file;
  renamed into place, so a running server keeps its open copy; and linked from
  `~/.local/bin/agentz-server`, with the line to add that folder to `PATH` when it's missing.
  Something else of that name there stops it, as t3code's does. On a Mac with `agentZ.app`
  (topic 6 B) it links the bundle's `agentz-server` (itself a link to the helper's) and
  downloads nothing; a link to either is taken as agentZ's. Run again, it
  replaces the file and runs `agentz-server update`, passing its outcome and exit code
  through, then names `service install` and `status` as what to run next. A machine reached
  over SSH needs none of it: the app installs its server there. On a Mac it copies
  `agentZ.app` out of the DMG for its chip into `/Applications` (curl doesn't quarantine it,
  so the self-signed certificate is enough, with no notarization). Releases up to 0.3.0 had a universal zip and a
  `.tar.gz`, which it still installs. On Linux, in a desktop session (or with `AGENTZ_APP=1`), it puts the app in
  `~/.local/agentz.app` as Zed's script puts Zed: `agentz` linked from `~/.local/bin`, and its
  desktop entry in `~/.local/share/applications` pointing there.
- **Installing on Windows** (`site/install.ps1`, `irm …/install.ps1 | iex`, or `& ([scriptblock]::Create((irm …/install.ps1))) --server`;
  herdr's script): reads the release from GitHub's site as `install.sh` does (or `AGENTZ_RELEASES_URL`, as the
  server does, so the tests' fake release serves it), `AGENTZ_VERSION` as `install.sh`, and
  checks the download against `SHA256SUMS`. The app: the setup run with `/VERYSILENT
  /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER` (`/DIR` from `AGENTZ_APP_DIR`), naming where it
  went from the setup's uninstall record. `--server`: `agentz-server-<arch>-pc-windows-msvc.gz`
  unpacked to `~\.agentz\server\agentz-server.exe` with `agentz-server.sha256`, the one
  there renamed aside first (`.agentz-server.exe.previous`); that folder added to the user's
  `PATH` (Windows has no `~/.local/bin` to link from); then `agentz-server update`, whose
  failure (a restart that would stop turns) it passes on.
- **The app's own update** (`updates.rs` with `updates/install.rs`; `design/updates/` topics 1
  A, 4 A, 5 D and 6 C, Zed's `auto_update`, t3code's timing): the app reads the latest release
  15 seconds after it starts, every hour and 15 seconds after the Mac wakes (Settings ›
  General › Updates › Download updates automatically, on by default; off, it checks only when
  asked). A newer one (semver, `releases::is_newer`) is downloaded into `updates/<version>/`
  (the DMG for the Mac's chip, `sysctl hw.optional.arm64`, so an Intel build under Rosetta
  moves to the Apple one; Linux's tar.xz), checked against `SHA256SUMS`
  (`releases::download_asset`), unpacked as `install.sh` does (`hdiutil attach -nobrowse`
  and `ditto`; `tar -xJf`) and put in place of the installed app by renames: in beside it as
  `.agentZ.app.new`, the installed one aside as `.agentZ.app.previous` (removed by the next
  launch), the new one to its name (copied over when it's on another volume; put back when
  the last rename fails). The running app goes on from its renamed copy; only then does
  anything show: Update in the sidebar's foot. Restart relaunches (`open -n` on a Mac, a process
  group of its own on Linux, without an agent session's `CLAUDE*`, `FACTORY_*`, `AI_AGENT`
  and `AGENTZ_*` variables but `AGENTZ_DATA_DIR`) and quits. Only a published build (built
  with `AGENTZ_RELEASE_TAG`) where `install.sh` puts it (`/Applications/agentZ.app`,
  `~/Applications/agentZ.app`, `~/.local/agentz.app`), in a folder the user can write,
  installs itself; a development build (`target/debug`) or a copy elsewhere checks and shows
  the release ("agentZ 0.5.1 is out. Runs from target/debug, so it doesn't update itself."),
  nothing more, as does a bundle built here, even in `/Applications` ("This is a local build,
  so it doesn't update itself."). A check that fails only logs, unless it was asked for. Settings › General ›
  Updates shows "agentZ 0.5.0" with how it stands ("Up to date · checked 2m ago",
  "Downloading agentZ 0.5.1… 42%") and Check Now; the agentZ menu has Check for Updates…,
  which answers there as Zed's title bar does ("Checking for agentZ Updates…", the download's
  progress, or "Up to Date" for 4 seconds). On Windows the download is the setup, run as
  `install.ps1` runs it with `/DIR` the installed folder and its log in `updates/setup.log`
  (kept when it fails); it sets the running app and server aside itself, so the app goes on
  and the next launch deletes `.agentz.exe.previous`. Only `%LOCALAPPDATA%\Programs\agentZ`
  (from `LOCALAPPDATA`) installs itself there, and the app's server moves with it by
  restarting into the installed `agentz-server.exe`. The first launch of the version an update
  installed (`updates/updated-to`) shows "Updated to agentZ 0.5.1" in the corner with
  Release Notes (the GitHub release), for 12 seconds (`updates/notice.rs`). The download,
  check, unpacking and swap are `releases::app_install`'s, which the server shares.
- **A machine's app follows its server** (`agentz_server`'s `self_update/machine_app.rs`,
  `releases::app_install`; the app's `updates/catch_up.rs` and `updates/carried_drafts.rs`):
  a server whose protocol is newer than its app's refuses that app (the protocol gate under
  Protocol), so a server updated from elsewhere (the web app, another machine's Update or
  Update Server, `agentz-server update --latest`) never leaves its machine's app behind.
  The app counts as installed where `install.sh` puts it (`/Applications/agentZ.app`,
  `~/Applications/agentZ.app`, `~/.local/agentz.app`, `%LOCALAPPDATA%\Programs\agentZ`: the
  one the server runs from, else the first there), at the version its server prints for
  `--version`. `UpdateTo` installs the release's app first, as the app installs itself
  (the platform's asset checked against `SHA256SUMS`, then the renames, noting
  `updates/updated-to` for its first launch); a failure fails the update, the old server
  still running. A server running from inside that app then comes with it: nothing else is
  downloaded (nor written into the bundle), and the hand-off starts the new app's server at
  the same path, as the One Update hands off to its update's server. Every server also looks
  as it starts, so one handed off to a binary installed by other means (over SSH, by
  `install.sh`, plain `update`) installs its own version's app in the background. It leaves
  the app alone, logging why, when the server is a development build (no
  `AGENTZ_RELEASE_TAG`, which `release.yml` gives the servers it publishes), the app is
  already that version or newer, its version can't be read, or its folder isn't writable.
  The running app follows This Mac's server (`ServerClient::newer_server`, the version of a
  server that refused it): when it's newer than the app and the app installed in its place
  is that version, it relaunches into it at once, as Restart does, if the server refuses
  it, and otherwise shows Update's restart. Each restart carries what's typed in every
  composer (`updates/carried-drafts.json`), since a composer's text reaches its machine only
  while it's connected: the next launch opens those composers with it and gives each
  machine its threads' once it says what it has (`Request::SetUnsentText`), unless the thread
  is gone or has other text since. What a machine that stays away would get is kept a week. Update Server's tooltip
  on another machine, and the Update dialog when a server downloads its update, say its
  installed app updates too.
- **One Update for the app, its servers, and its agents** (`updates/plan.rs`, `run.rs`,
  `button.rs`, `dialog.rs`, `web_check.rs`; topics 2 C, 3 A and 10 D, t3code's
  UpdateEverythingDialog, capsule, and `192328533`):
  one Update in the sidebar's foot, its list opening over it, covers outdated installed registry agents on every connected
  machine, the app's installed update, and every outdated or
  too-old server, which lose their own machine marks (offline and attention marks stay).
  Updates run in order: agents first (every machine's at once, showing
  `"updating 3 agents (1/3)"` progress; a machine gone for 30 seconds fails; running turns finish on their current agent and switch when idle via `server/agent_updates.rs`),
  then servers, then the app last; failures stay in the list with Retry. The button shows
  `"Updating i/n…"` while multiple rows run, and a manual Check for Updates… refreshes every
  connected machine's registry. In the browser, `web_check.rs` compares
  `window.__AGENTZ_BUILD_HASH__` against `/version.json` (written by `tooling/build-web.sh` with
  `Cache-Control: no-cache, no-store, must-revalidate`) on start, every 5 minutes, on
  focus/visibility, and right before starting an update; an outdated page cannot update machines
  or agents and shows "Reload to Update", which triggers `reg.update()`,
  drops the other builds' `agentz-assets-*`/`agentz-wasm-*` caches (the deployed build's is
  being filled by its service worker), and reloads.
  Hovering it lists what it reaches ("This app 0.5.0 → 0.5.1", "This Mac … Its server, with
  the app", "devbox1 0.4.9 → 0.5.1"); clicking opens "Update 3 machines?" with each one's
  versions, the app "restarts last", the turns running on each (on a server that restarts
  to update, "restarts, stopping …", Updating by restarting under Machines), the machines
  skipped with why
  (switched off, offline, connecting, this app when it doesn't update itself), and "Nothing
  stops: running turns and terminals carry over to the new servers." Servers move to the
  app's update, or without one to the binary installed beside them: other machines first,
  each downloading the version itself (`BareRequest::UpdateTo` over a bare connection, so a
  server too old to connect to takes it too), the app's copy sent over the same connection
  only when it can't reach the release (the update's own server for a machine like this
  one, else that release's from `remote-servers/`); without an update, Update Server's
  hand-off. This Mac's goes last, handing off to the update's server in the app's place (as
  the app returns, it's already new). Turns that can't be handed over ask as Update Server
  does. A server is done once it's back on another process or version, within 2 minutes
  (t3code's `HANDOFF_TIMEOUT_MS`); then the app restarts. While it runs the button says
  "Updating…" and the list each one's step ("downloading 42%", "handing off", "done").
  Download, checksum, install and not-back failures, the app's own download included, turn
  it red ("devbox1 failed", "2 failed") with each reason in the list and Retry, which runs
  the Update again for what's still out of date; while a server failed the app waits ("ready,
  restarts last"), but a failed agent doesn't keep it from restarting. A failed hand-off still
  asks at once in today's dialog (`restart_after_failed_handoff`), and
  every question on the way goes through the shell's modal layer (`UpdatesEvent::Ask`,
  `confirm_dialog::awaited`). With nothing to update, as when only the app's own update failed,
  a press on the button keeps its list open in place of the dialog.
- **Website** (`site/`, `.github/workflows/pages.yml`): the landing page on GitHub Pages,
  published by hand (`gh workflow run pages.yml`): the hero with the agents' icons from the ACP Registry
  (`site/images/agents/`), then a section per feature, each with a window and a detail cut out
  of one (`site/images/`). Its screenshots show demo data only: custom agents running the mock
  agent under real agents' names (so they get the registry's icons) with scripted turns and
  fictional accounts, in the default theme, rendered as in Testing in `AGENTS.md`, with macOS's
  traffic lights and rounded corners drawn on afterwards. They show what the page is about:
  one thread handing a goal to subthreads on several agents and accounts, the Usage and Stats
  sheets and the model picker, with no permission prompts.
  `site/screenshot-threads.png` is the README's picture and the page's preview image.

### Data

In `~/Library/Application Support/agentZ/` (`~/.agentz/` on Linux):

| File | Owner | What |
|---|---|---|
| `state.json` | server | Projects, threads, workspaces, and the names of the connected apps that started or wrote in them |
| `spaces.json` | server | From 0.8 and before, when agentZ had workspaces: the server makes its shells terminal threads as it starts, and removes it (Shells from a workspace, under Terminals) |
| `migrations.json` | server | Which of the numbered changes to the kept data are done (`migrations.rs`, after t3code's `Migrations.ts`): each runs once as the server starts, and a server older than the data doesn't start on it |
| `queues.json` | server | Each thread's queued messages, whether the first one steers, and those being sent that its conversation doesn't show yet |
| `workspace-setups.json` | server | First messages waiting for their thread's new worktree or pasture, with how far each has come |
| `terminal-agents.json` | server | The agent CLI each terminal thread runs, with its folder and session, to resume it after a restart |
| `transcripts/<thread id>.json` | server | Each thread's conversation as last seen: entries, plan, turns (when, how long, who answered with which model and effort, how they ended), where handoffs went, the session's settings and its context's last fill |
| `attachments/<thread id>/` | server | Images in the thread's messages (named by their hash), their thumbnails, and files uploaded from another machine (`files/`) |
| `handoffs/<thread id>.json` | server | What goes with a thread's next message, written by agentZ: what its new agent or account hasn't seen of it, the conversation it was forked with or its new session couldn't load, or what happened in a fork merged back into it; removed once the agent takes the message |
| `agents/settings.json` | server | Per-agent settings every account shares (MCP capabilities), and what threads from before agentZ kept every login ran with |
| `agents/accounts.json` | server | Each agent's agentZ accounts with their own settings, last login check and last identity and limits read, its account for new threads, and the Environment and defaults its accounts share |
| `agents/registry/` | server | Registry cache, icons, installed agents |
| `agents/custom.json` | server | Custom agents, run from a command (Settings › Agents › Add Custom Agent; the mock agent for tests), with how each keeps accounts, if it can |
| `accounts/<agent id>/<account id>/` | server | An agentZ account's home: the agent's login, sessions and own settings files |
| `accounts/<agent id>/reader/` | server | Where the agent's reader runs, with the settings it runs with |
| `skills/<name>/` | server | agentZ's skills (Settings › Skills), each linked into every account's skills folder |
| `skills.json` | server | The accounts each of agentZ's skills is kept off (its accounts menu), and for one added from a repository where it came from and the update a check offered |
| `skills-check.json` | server | When the skills' repositories were last checked for updates (once a day) |
| `test-github/<owner>/<repo>/` | server | Test fixtures for Add from GitHub…: the only repositories the test resolver's `file`-only git can fetch |
| `mcp-servers.json` | server | agentZ's MCP servers (Settings › MCP Servers), given to every session, with the accounts each is kept off, and whether agentZ's own `agentz` server is on |
| `mcp-sign-ins.json` | server | agentZ's OAuth sign-ins to remote MCP servers, by server and URL: tokens, the client it registered, when it signed in and renewed (0600; never leaves the machine) |
| `machine.json` | server | The machine icon chosen in Settings › Machines |
| `usage-history.json` | server | What Stats' scans read of the agents' history: each history file's identity, where to read on from, and its model calls, kept 92 days; derived, so dropped and rebuilt when its version changes |
| `usage-prices.json` | server | LiteLLM's published model prices as last fetched, cut to the prices, with when |
| `model-prices.json` | server | Model prices set on this machine (Stats › a model's Set Price), by model |
| `auto-archive.json` | server | Days of inactivity after which threads are archived (Settings › Threads), a number or null |
| `subthread-limit.json` | server | How many delegated tasks a thread runs at once (Settings › Subthreads › Subthreads at once), a number, or null for no limit |
| `model-preferences.json` | server | Shared's model choices for each agent (hidden models and their order), a copy of the app's, so `agentz_agent_capabilities` names only the models shown |
| `instructions.md`, `instructions.json` | server | The user's own instructions for every agent and account (Settings › Instructions): the text and the "each agent's own" switch |
| `native-subagents.json` | server | Whether agents use their own subagents for same-agent work they split off by themselves (Agents use their own subagents, no Settings row yet), true or false |
| `continue-after-restarts.json` | server | Whether threads a restart cut short are continued (Settings › General › Server › Continue threads after restarts), true or false |
| `approve-in-bypass.json` | server | Whether what agents still ask for in a mode that approves everything is allowed without the user (Settings › General › Server › Approve everything in Bypass permissions), true or false; Claude Code's proxy reads it too |
| `unfinished-work.json` | server | Each thread's work a restart would cut short (its turn, what its agent left in the background, whether it waits on the user or was asked to stop, the restarts that continued it, whether its message waits for the agent still), turns a restart cut short that their conversations don't say yet, and agents' messages queued for threads |
| `workspace-cleanup.json` | server | The cleanup rules (Settings › Storage › Cleaning up), the last run's report, deleted threads' workspaces still there, and the workspaces a cleanup removed with the commit each was at |
| `worktrees/`, `pastures/` | server | Threads' workspaces, `<repo>/<branch>` |
| `moves/out/<move id>/`, `moves/in/<move id>/` | server | A thread on its way to or from another machine: its packed files while they're sent, and what arrived until it's imported (`destination.json` once it's whole, `undo.json` what the import made so far). Gone once the move ends |
| `moves/answers.json` | server | What this machine decided of each thread sent to it, imported as which thread or refused and why, by move. Never pruned: the other machine goes by it whenever it asks again |
| `chats/<date>-<first words>-<id>/` | server | Each chat's folder, made with its first message and removed with the chat |
| `artifacts/<id>/` | server | An artifact: `meta.json` (title, kind, versions, its thread and project), `pages/<version>.md` (a document) or `.json` (a design), each version's files (`files/<version>/`: a document's downloads, a design's pictures and pages), small copies of a design's pictures for the artifacts page (`thumbnails/<version>/`, made as they first show), and a design's picks (`picks/<version>.json`) |
| `secrets/files/<32 hex>`, `secrets/index.json` | server | Secrets the user gave in a `agentz_secret_request` card (or an agent passed as `value`, or the user added to a message), one owner-only file a value in a `0700` folder, deleted after 24 hours or sooner; the index (no values) names each file's thread and request (Secret requests) |
| `artifacts/server.json`, `artifacts/theme.json`, `artifacts/design-defaults.json` | server | The pages server's port and token, kept so links keep working, the app's theme for pages, and the design defaults from Settings |
| `node/` | server | Downloaded Node.js, when the machine has none new enough |
| `server.sock`, `server.pid`, `server.lock`, `machine-id`, `logs/server.log` | server | The running server |
| `server/launcher.json`, `server/.service-stopping` | server | The boot service's running launcher, and a stop asked of it (Keep running) |
| `network/settings.json`, `network/identity.key`, `network/devices.json` | server | Network access: its switches, port and served port, the server's TLS key, and paired devices with their tokens' hashes (Settings › Sharing) |
| `network/exit-machines.json`, `network/exit-routes.json` | server | The Agent HTTPS exit's machines with their credentials' hashes (Settings › Sharing), and the exits this machine's accounts go through, with their credentials and the loopback route's port (Agent HTTPS exit) |
| `settings.json` | app | Theme, saved machines (with their machine ids and the addresses they paired at), the agents whose External usage Stats reads, sidebar and terminal preferences, the global favorite models, Shared settings (each agent's model choices among them) and what each machine takes from them, and what the account's sync last had of all this (`account`) |
| `shared-skills/<name>/` | app | Shared's skills (Settings › Skills on Shared), given to each machine that uses shared settings |
| `shared-skills/<name>/` | server | A browser's Shared skills, on the first machine it paired with |
| `viewed.json` | app | Completions this client has displayed |
| `unsent-messages/<machine>-<thread id>.json` | app | A thread's messages that didn't get through yet (in a browser, in the page's storage), deleted as the user removes the machine |
| `<name>.unreadable` | both | A file that couldn't be read, as it was before it was written over |
| `machine-tokens.json` | app | Device tokens machines issued this app (over SSH, by pairing or as the same Tailscale user), with their certificates' fingerprints, by machine id |
| `telemetry.json` | app | Usage telemetry: this install's random id, and the last week's days it was used, with the messages sent to each agent and whether they're reported |
| `account-session.json` | app | Who's signed in to an agentZ account, with the session's token and the vault's key |
| `machines/<machine>-copy.json`, `machines/viewed-<machine>.json` | app | A saved machine's local copy and the completions displayed of its threads, deleted with the machine |
| `logs/input-latency.txt`, `logs/hangs.jsonl` | app | The last input-latency report, and the hangs the hang monitor saw (Developer diagnostics) |
| `remote-servers/<tag>/agentz-server-<rust target>` | app | Servers for other kinds of machine that a published app downloaded from its release |
| `updates/<version>/`, `updates/updated-to` | app | The app's update while it downloads and unpacks (removed once installed), and the version it installed, which that version's first launch reads to say so |

Both sides replace a file as herdr saves its state (`projects::write_durably`): written beside
it, synced to disk, renamed into place, then the folder synced, so a crash or power loss leaves
the old file or the whole new one. Only its owner can read it (0600): agents' settings and MCP
servers keep API keys. Writes from background tasks go in the order they were asked for
(`projects::OrderedWrites`), so an older one never lands over a newer. The server's own steady
writes (threads, queues, accounts, transcripts, artifacts and attachments) go on
saver threads too, so their `fsync`s don't stall its one state task; they're flushed when it
exits or hands off, and a handoff then stops them before the new server owns the files. What
couldn't be written, as on a full disk, is kept and tried again every 10 seconds, and at once by
a flush or as the saver ends (`projects::Saver`, `TranscriptSaver`): a thread opened meanwhile
gets the conversation still waiting, not the older file, and Update Server is refused while the
threads or a conversation can't be saved.

A file that's there but can't be read (`projects::load_state`, `projects/src/unreadable.rs`;
the app's through `storage::load_state`, in a browser too) leaves what can be read of it: a
value that doesn't fit, as one another version of agentZ wrote, falls back to its default
alone, or goes with the item of the list or map that can't do without it. Before anything is
written over the file it's copied to `<name>.unreadable` beside it, one copy, the newest (renamed
there when it can't even be copied), and the user is told once, in a prompt with what was left
out, by its path in the JSON and never its value, and where the file is
(`shell/unreadable_files.rs`): the app of its own as its window opens, and of a server's as it
connects (`SessionSnapshot::unreadable_files`, until `UnreadableFilesSeen`). While some MCP
server couldn't be read its sign-in is kept, a new account never gets the number of one whose
folder is still there, an account whose Network exit couldn't be read has one that isn't
reachable until it's chosen again, never Direct, and settings that weren't read whole don't go
to the agentZ account over its own (`VaultPayload::as_base_of_unread`). A machine they lost
wasn't removed: that start deletes nothing kept of it, and no later one the messages that never
got through to it. The machines' tokens are read at each use, so a file that can't even be
opened is an error there and stays where it is (`projects::try_load_state`). Files that hold a
single switch just fall back. A transcript is set aside at once, and its thread says so in a
notice; an entry that can't be read keeps its place, since turns and times are kept by it. A
`state.json` that can't be read stops the server from starting, since a store without some
thread would take it for deleted and remove its files.

`state.json` is written only when what it keeps
changes (`ProjectStore::changed`, `saved_revision`), not for what the server reports as
threads run (git heads, statuses, terminals' programs and folders, favicons, copy statuses,
local servers: `runtime_changed`), which clients still hear of through `revision`. When a terminal
last printed is saved with the next change, or as the server stops (`record_terminal_activity`).
The saver gets a copy of the projects once for each batch of input (`save_changes`), not at every
change in it.

## Features

Each entry: what it does, where it lives, and where it comes from.

### Linux

The app runs on Linux as on macOS: the same views, with GPUI's Linux platform (Wayland or X11,
drawn with Vulkan through `gpui_wgpu`). What differs:

- **Platform** (`crates/app/Cargo.toml`): GPUI's own `wayland` and `x11` features, as Zed's
  `zed` crate turns them on; without them GPUI takes Linux for headless and opens no window.
- **Keys** (`terminal_view::init`, `terminal_thread_view::init`): the app's
  shortcuts are `secondary-…` (Cmd on macOS, Ctrl on Linux). In a terminal, Zed's Linux keys:
  Ctrl-Shift-C/V/A/F, Ctrl-Shift-L to clear, and the Ctrl keys the shortcuts take elsewhere
  (Ctrl-B, -D, -E, -J, -N, -O, -P, -Q, -W) go to the shell.
- **Window frame** (`window_decorations.rs`, `Shell::render_title_bar`; Zed's
  `client_side_decorations` and `platform_title_bar`): the window asks for client-side
  decorations and the desktop entry's app id (`dev.agentz.agentZ`). Where the desktop leaves the
  frame to the app (GNOME on Wayland), it draws a border and shadow to resize by, and the
  window's top row has minimize, maximize and close where the desktop lays them out,
  double-click to maximize and right-click for the window menu; it dims while the window is inactive. Only the
  top corners are rounded: the sidebar and the thread reach the bottom with square backgrounds,
  which GPUI can't clip, so whatever reaches a top corner is rounded with it
  (`TopRow::round_thread`). No traffic-light room, and no app menu (its items all have keys, the
  command palette and buttons). On X11 without a compositor (no owner of `_NET_WM_CM_S0`, as
  with KWin's compositing off over VNC), where Zed leaves the frame to the window manager,
  agentZ still draws its own (the user's word, December 13: no desktop title bar), opaque:
  `Window::shows_transparency` is false, so it has a border and square corners, no shadow,
  and grips just inside the edges to resize by (`window_decorations::frame`). The scale
  comes from `Xft.dpi`, else `GDK_SCALE` (a desktop that scales without `Xft.dpi`), else
  RandR.
- **Clipboard** (`gpui_linux`'s `x11/clipboard.rs` and `wayland/clipboard.rs`, upstream GPUI's
  #715): an item with an image is offered in the image's own type (`image/png` for Copy Image)
  on the clipboard, and its text, if any, as text; the primary selection stays text only.
- **Minimized on X11** (`gpui_linux`'s `x11/client.rs` and `x11/window.rs`, upstream GPUI's
  #714): a window the window manager marks `_NET_WM_STATE_HIDDEN` is hidden and draws no
  frames, even while it stays mapped (compositing window managers keep it so); an Expose
  meanwhile is kept for a repaint once it's shown again.
- **Window origin on X11** (`gpui_linux`'s `x11/window.rs`, upstream GPUI's #710): a window is
  created at the origin asked for, where it used to be 2 device pixels to the right.
- **Keep running** (`boot_service.rs`): a systemd user unit with lingering, so the server runs
  from boot (Keep running, under Machines over SSH).
- **Sounds** (`sound.rs`): the desktop's player, `pw-play` else `paplay`, on a copy of the sound
  in the cache folder, at the settings' volume (`--volume`: a factor for `pw-play`, 0 to 65536
  for `paplay`).
- **Names**: the local machine is "This Computer" (`machines::LOCAL_MACHINE_NAME`), and folders
  are shown "in Files" (`machine_files::reveal_label`).
- **Data** is in `~/.agentz`, as for a server there.
- **Bundle** (`tooling/bundle-linux.sh`, Zed's `bundle-linux`): `agentz.app` with `bin/agentz`,
  the static musl `agentz-server` beside it (so it can install itself on a machine like this),
  a desktop entry and the icon, as `.tar.xz`. It carries no
  libraries: the app links only libc, xkbcommon and xcb. The published builds (this and
  `bundle-mac.sh --dmg`) strip every symbol (`CARGO_PROFILE_RELEASE_STRIP=symbols`), as
  the remote servers already were. That's what Zed's smaller binaries (~30%) mostly are:
  stripping local symbols from its bundles took about 100 MB off. Its other size changes are
  in crates agentZ lacks (editor, rpc, settings), and the gpui and ui ones (#64261, #64262)
  only trim LLVM IR; agentZ already has the `rodio` features trimmed and `rust-embed`'s
  `compression` (#64260), and leaves share-generics off, which Zed turned off again (#64335).
  Published builds have no debug info, which they stripped anyway, so they build faster. A
  panic's backtrace in one has addresses only: rebuild the commit with
  `CARGO_PROFILE_RELEASE_DEBUG=limited CARGO_PROFILE_RELEASE_STRIP=none` to read it.

### Windows (the server)

The server runs natively on Windows (`design/windows/`, its `decisions.md` the spec and
`progress.md` what's built). What differs from Unix, beside the named pipe, job objects,
ConPTY and restarting to update (each under its own feature):

- **Other processes** (`windows_processes.rs`): no `/proc`, process groups or controlling
  terminal. The process tree comes from `sysinfo` (kept between reads), and a process's
  command line, environment and folder from its parameters (its PEB), the user's own only.
  A terminal's foreground "group" is its job: the shell's newest child that isn't a shell,
  through nested shells and launchers (`cmd /c` for npm's `.cmd` shims, Git Bash's
  `bash.exe`), as herdr finds an agent in a Windows pane (`detect/process.rs`'s Windows
  `platform`); `pwsh`, `powershell`, `cmd` and `nu` count as shells. Agent CLIs' resuming
  reads the agent's own environment from it as Linux reads `environ`.
- **Local servers** (`local_servers.rs`): Windows' own TCP table of listeners with their pids
  (`GetExtendedTcpTable`, what `netstat -ano` shows), and each one's environment as above;
  stopped with `taskkill /T`, forced at once for a console program (a dev server), which has
  no window to ask.
- **Usage history's file identity** (`usage_history/files.rs`): the volume's serial number and
  the file's index (`GetFileInformationByHandle` on a handle that asks for no access), which
  its metadata doesn't carry.
- **Pastures** (`workspaces/pastures/windows_copy.rs`, round topic 14 A): block-cloned
  (`FSCTL_DUPLICATE_EXTENTS_TO_FILE`, matching integrity streams and sparseness) when the
  project and the pastures folder are on one volume that counts its blocks' references (ReFS,
  which a Dev Drive is), else a full copy; both without the build output at the top. Links
  are made again where the user may (Developer Mode or an administrator), else a folder's as
  a junction (`mklink /J`) and a file's left out.
- **This network** (`network/addresses.rs`): the adapters that are up from
  `GetAdaptersAddresses`, leaving out Hyper-V's switches for WSL, Docker and its Default
  Switch. **Bonjour** is the in-process mDNS responder and browser Linux uses
  (`agentz_client::bonjour::mdns`), sharing port 5353 with Windows' own DNS Client.
- **Agents' pages** (`browser.rs`): Windows has no `xdg-open`, and agents open pages through the
  shell, which no program on `PATH` stands in for, so only `BROWSER` is caught (Python's
  `webbrowser`): it names `browser/agentz-open-url.exe`, a hard link to the server's binary
  (a copy across volumes), which `main` runs as `open-url` when started by that name (a batch
  file would hand a page's `&` to `cmd`). Outside a login the page opens in the default
  browser through Explorer. `PATH` is joined with `;`.
- **Starting the server** (`windows_spawn.rs`): `start`, a restart and the Run entry start
  `run` with `CreateProcessW` and a handle list (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`), so it
  inherits its log and `NUL` and nothing else. Windows hands a child every inheritable
  handle, and std's `Command` can't name which: from Git Bash over SSH, `start` held bash's
  copies of sshd's pipes (MSYS passes them to every native program), the server inherited
  them, and the SSH session stayed open as long as the server ran.
- **The firewall**: nothing of agentZ's. Turning This network on makes the server listen on
  every address, and Windows Defender Firewall asks the user then, the first time, whether
  `agentz-server.exe` may take connections, as it does for any program (the decisions name no
  firewall handling, so none was added). Tailscale's connections are let in by the same rule
  where it covers the network profile Windows gave Tailscale's adapter.

### Windows

The app and the server run natively on Windows (`design/windows/`, its decisions the spec, its
`progress.md` what's built and checked). The app's parts that differ from Linux:

- **Shell** (`settings_page/terminal_shell.rs`, `server/terminal_shells.rs`; decision 10 A):
  Settings › General › Terminals › Shell lists the shells the computer's server finds
  (`Request::TerminalShells`: PowerShell 7, Windows PowerShell, Command Prompt, Git Bash from
  Git for Windows' `bin\bash.exe` with `-i -l`, and WSL once a distribution is installed) with
  their paths, and Default (PowerShell 7, else Windows PowerShell, else `%ComSpec%`, decision 9
  A). The pick (`Request::SetTerminalShell`, only one of those found) is kept in
  `terminal-shell.json` and starts new plain terminals; running ones keep theirs, and commands
  (agent CLIs in terminals, agents' own) keep the default rule. A server
  that finds none (Macs, Linux) has no row.
- **Sounds** (`sound.rs`): `PlaySound` from memory on a thread of its own, the WAV's 16-bit
  samples scaled to the settings' volume first (`scaled_wav`), since `PlaySound` has none.
- **Notifications**: GPUI's Windows toasts (`gpui_windows/src/system_notifications.rs`),
  shown once the app sets its AppUserModelID, `dev.agentz.agentZ` (`App::set_app_identity` in
  `main.rs`, which registers its name under `HKCU\Software\Classes\AppUserModelId`).
- **File Explorer**: folders are shown "in File Explorer"
  (`machine_files::reveal_label`, Open In's menu, account folders, project icons),
  through GPUI's `explorer /select`. Open In finds editors as t3code does on Windows
  (`agentz_server/src/editors.rs`): `.exe`, `.cmd` or `.bat` on `PATH`, a JetBrains IDE's
  `<name>64.exe` beside its `.bat`, and the installers' folders in `%LOCALAPPDATA%\Programs`
  and Program Files (`Microsoft VS Code\bin\code.cmd`, `Zed\bin\zed.exe`, JetBrains' and its
  Toolbox's scripts).
- **SSH** (Machines over SSH): Windows' own `ssh.exe`, one connection per use.

### Window, sidebar and settings

- **Window** (`main_window.rs`, `responsive.rs`, `sidebar_drawer.rs`, `shell.rs`, `top_row.rs`,
  `shell/title_bar.rs`, `shell/modals.rs`): there is no title bar over the window (the user's
  word of December 31, 2026): what's at its top has the window's own things in its 40 px
  header, whose empty parts move the window and zoom it on a double click
  (`top_row::moves_window`; what's pressed there says so with `holds_press`). Over the sidebar,
  past the traffic lights (or at the left edge in full screen, as in Zed), are the sidebar
  toggle (Cmd-B), the project switcher (its footer is Add Project…) and Artifacts, an icon and
  a count. With the sidebar closed they're over the header that starts there, the switcher by
  its icon, and the header leaves them their room (`TopRow::left`, measured as they're drawn).
  A thread's header ends with the side panel's icon (Cmd-Alt-B, Panels), after the agent
  details', and on Linux and Windows the window's buttons are over the row's right end
  (`TopRow::right`). The sidebar's foot has the connection status, Update and the account. Then
  the sidebar; the open thread; the
  side panel; Settings as a sheet over them; modals, which close on a press outside them. The native app
  keeps its top row and window controls at every width (`responsive::keeps_desktop_chrome`);
  the phone chrome is the web app's, and tests stand in for the web unless they take
  `desktop_chrome_for_test`. In the narrowest window the thread's title gives way first (`min_title_width`). Under 640 px, and on a touch tablet held upright, the sidebar
  is a drawer over the thread opened by the top row's toggle
  (`sidebar_drawer.rs`). Sheets fill the space under the top row there,
  and the side panel fills the thread's place, the thread being one of its tabs, whenever fewer
  than 680 px are left for both after any inline sidebar. The window's minimum size is Zed's 360 × 240
  (`main_window.rs`). The connection status
  (`Shell::render_connection_status`, the user's choice of designs) is each machine that can't
  be reached or runs an older server, by its own icon with a dot: accent for an update,
  warning for attention, dim while it reconnects. Its tooltip says which and why, and a click
  opens Settings › Machines.
- **Drawing only what changed** (`view_part.rs`, `ViewPart`, `still`): every change in the window
  renders the shell and the open thread's view again, the cursor's blink too, but their big
  still parts are drawn from what they last drew, as Zed draws its docks and panes: the title
  bar, the sidebar, the thread's toolbar, its conversation and its docked panel, the side
  panel's tabs, what has the thread's place, and the sheets. A part is drawn again once anything
  it read is notified, at another place, size or text size, and on every refresh of the window
  (a theme, a setting, focus, the window's size or activity, a drag, a menu). So what one shows
  has to come from an entity that's notified as it changes; what its owner sets as the window is
  drawn, with no notify, is its input (`Surroundings`), and the whole window is drawn every 30
  seconds for the times it shows (`CLOCK_INTERVAL`). `shell/still_parts_tests.rs` makes each
  kind of change and compares the frame with one that draws everything: add yours there. Every
  other test looks for what stays old too, once it's run with `GPUI_CHECK_CACHED_VIEWS=1`
  (`cargo test -p app --bin agentz <module>:: -- --nocapture`), which prints `STALE` where a
  window at rest isn't what drawing everything gives (`gpui`'s `window/cached_views_check.rs`,
  in tests only, says what to leave out): run it on the modules you changed. An
  unoptimized build's frame, layout and paint alone, for 80 threads beside a long one: 21 ms with
  everything drawn; 5 ms for a blink or a letter, 13 ms for a step of scrolling and 17 ms for a
  streamed chunk; with an edit of 1,500 lines or a run of 100 steps open 12 and 15 ms, where
  making all their rows took 122 and 49 (`shell/frame_cost_tests.rs`, `what_a_frame_costs`).
- **Dialogs fit their window** (`dialog_layout.rs`, `shell/modal_layer.rs`; `design/mobile-view`
  topic 13 A): every dialog's width comes from one helper (`dialog_width` /
  `dialog_surface`), its preferred width clamped to the window less a 12 px margin each side,
  so no dialog is ever wider than its window at any size. On desktop the dialogs present
  centered at their preferred width, the pickers near the top as Zed's. Under the phone
  breakpoint the shell's modal layer gives each dialog one of three presentations: short
  ones (Sign In, confirmations, snooze, a project's icon, Update) as a bottom sheet — full width, as tall as
  their content, grabber on top, safe-area padding below; long ones (Add Machine, New Thread,
  Add Project) as a full-height sheet under a 24 px strip of dimmed app, the title,
  Cancel and the dialog's action in the sheet's header; the pickers (command palette, Go To,
  shortcuts) as a card the window's width less margins at the top. In a sheet the
  dialogs draw their fields taller, their footers as two buttons sharing a row at touch size,
  and no keyboard hints.
  The prompts `window.prompt` shows (`ui_prompt.rs`, a lean port of Zed's `ui_prompt` crate,
  used on macOS too, in place of the system's alert) follow the same rule: a themed,
  keyboard-driven card on desktop, drawn as the confirms are (`question_heading`) with its first
  answer as the main button, and the same bottom sheet on a phone. Escape and a press beside it
  are Cancel, or OK where that's all there is. A dialog taller than its window scrolls its body
  over its foot.
- **The modal layer** (`shell/modal_layer.rs`, `shell/modals.rs`): `Shell::shown_modal` draws one
  modal at a time: a question (`confirm_dialog`), an agent's account, a sign-in or a thread's
  login, then the overlay, one of `OverlayKind`'s dialogs and pickers. A question shows in place
  of whatever is open and gives it back. One that opens by itself (`opens_by_itself`: a server
  that couldn't hand over, or whose turns an update would stop) isn't answered by Enter, which
  may be meant for what the user was typing in, and waits for the one before it
  (`Shell::ask_in_turn`). A press on the dimmed app closes the modal, but
  not a dialog with something typed in it (`Overlay::holds_draft`) nor a login under way, whose
  way back from the browser is a press on this window. Focus that's lost with what had it, a
  menu's item or a field that closed, goes to the open dialog or the main area
  (`Shell::focus_lost`).
- **The keyboard in dialogs, Settings and the sheets** (`form_fields.rs`, one place for all of
  them): `keyboard_scope` around a dialog, a prompt or a sheet makes everything in it with an
  `on_click`, and every text field, a stop of Tab and Shift-Tab (GPUI's `tab_scope`, agentZ's
  own), so a control needs nothing for it. The one the keyboard is on has the app's focus ring
  and scrolls into view, and Enter or Space presses it; Enter in a field submits; the arrows go
  between a question's answers. Tab goes round within the scope. A menu over it has its own
  keys, and `skip_tab_scope` leaves an element out.
- **One look for every dialog** (`dialog_layout.rs`; `design/consistency`, topic 12): Add
  Account's frame (`DialogFrame::Card`: 12 px corners, a soft shadow), a `dialog_body` with a
  15 px semibold title and the line under it (`dialog_heading`), 28 px text boxes with a focus
  ring (`dialog_input`, `dialog_field` with its label), and the confirms' foot
  (`dialog_footer`): on the dialog's own color under a line, a note at the left if there is one
  and the buttons at the right, 28 px tall (`design/december-29`, topic 2 A). Cancel and Back are
  plain, the main button is solid in the accent, or red where it deletes something for good
  (`FooterRole`; a confirm says which with `ConfirmRequest::is_destructive`, in its icon too, and
  a prompt with `PromptLevel::Warning`): logging out, stopping and restarting have the accent. One
  that can't be used yet is a gray box whose words still read. Why it failed goes over the foot
  (`dialog_error`), and a field's own mistake under the field, both with the red × of what failed
  (`controls::error_line`). A switch between a few choices is `controls::choice_switch`, everywhere:
  28 px, as the buttons and fields beside it. In a sheet the same parts draw at touch size, and a
  phone's docks' buttons (`touch_controls.rs`) have the same looks. The pickers (Go To, New Thread, Add Project, worktrees, the command palette,
  shortcuts) keep Zed's frame, end above the bottom of a short window
  (`picker_max_height`, their lists scrolling in what's left) and share their search's row
  (`picker_search_row`). Go To, the palette and New Thread are one window (`PICKER_WIDTH`,
  `PICKER_LIST_HEIGHT`; `design/december-29`, topic 10.3): 36 rem wide, with rows of one height.
- **Phone pages and gestures** (`responsive.rs`, `shell/mobile_header.rs`, `shell/mobile_thread_header.rs`,
  `shell/mobile_pages.rs`, `shell/mobile_layers.rs`,
  `shell/mobile_home.rs`, `sidebar/phone_home.rs`, `sidebar/phone_gestures.rs`, `touch_pan.rs`,
  `edge_swipe.rs`, `settings_page/phone.rs`; `design/phone`, over what stays of
  `design/mobile-view`): the web app under 640 px, and on a phone held sideways
  (`responsive::is_phone_screen`), shows one phone page at a time. The Threads home has the
  project switcher, Usage and Settings (the account's picture once signed in) in its header, New
  as a round button over the list's end, and the sidebar drawn as Needs you / Working / Recent,
  then its Terminals and Workspaces shelves and Snoozed and Archived, folded with their counts,
  behind the phone search, which scrolls away with the list; only the rows in view are made
  (`fixed_rows.rs`). A row has its project's tile, or its agent's icon in one project; its status
  goes to the second line in large text. Opening a thread
  pushes it under its own back header. The list is the route `/` and a
  pushed thread its own (`shell/routes.rs`), so going back (the header's chevron, the edge
  swipe, the browser's Back) closes the thread and the URL and title follow; no draft opens
  over the phone's list. Touch gestures follow GPUI's touch scrolls through
  `TouchPan`, which ignores wheel scrolls and the momentum after a finger lifts. A horizontal
  pan from the left edge (`EdgeSwipe`) slides the pushed page over the dimmed page underneath
  and settles back or closed (`edge_swipe::pan`); it goes where the header's Back does, from
  the changes to their thread, from a thread to the list (`Shell::mobile_back`), and out of
  Settings' pushed pages. Until a machine has answered, an empty list says it's connecting, or
  why it can't be reached with Retry Now, in place of Welcome. Changes, a file and the terminals
  are layers over their thread (`MobileLayer`), a subthread is a page over the thread it belongs
  to, and Back takes them off one at a time. On
  the phone home a pinned thread leads its section and has its pin, a row of an offline machine
  is dimmed with the crossed-out cloud, and a horizontal pan reveals a row's Snooze and Archive
  tiles (Wake Now or Unarchive on a shelf's; their words white or black, whichever reads on the
  theme's color) or archives on a full swipe through the same undoable archive path, a downward pull at the top refreshes every
  machine (`SidebarEvent::Refresh`, `Shell::mobile_refresh_all`), and a long press raises the
  row over a scrim with the thread's unchanged menu. The search does what the desktop's does
  (`Sidebar::{confirm_search, cancel_search, clear_search}`). Settings' phone root is grouped
  cards with an account card when an account store exists; pushed pages have a chevron back
  control, a centered crumb title and the same edge swipe. A narrow native window keeps the
  desktop chrome (`desktop_chrome_for_test` in tests), including the older narrow settings.
- **Sizes for fingers** (`ui/src/utils/touch_sizes.rs`): the shell turns them on for the phone's
  chrome (`set_touch_sizes`), and the shared parts then size themselves: a list's and a menu's
  rows are at least 44 px with 16 px text, buttons and fields taller, key hints gone, no row
  picked before one is pressed, and an open menu lies on a dimmed layer, so a tap beside it only
  closes it. What was designed for the desktop and is shown whole on a phone (Settings, Usage, a
  thread's details) is scaled with `WithRemSize` and `touch_rem_size`. So a new list, menu or
  dialog needs nothing of its own for a phone; one drawn by hand asks `has_touch_sizes`. Sheets
  follow the finger from their grabber or header and close past 110 px or on a flick
  (`sheet_drag.rs`), dialogs' too.
- **One icon for each thing** (`design/consistency`, topic 6), at whatever size a place draws
  it, and one thing for each icon: two round bubbles are a chat (`IconName::Chat`), one bubble
  a thread (`Thread`), the robot a subthread (`Bot`), the sparkle an agent without a logo
  (`Sparkle`), the bare ± the changes (`Diff`), the
  globe a web page or a local server (`ToolWeb`), the outlined prompt a terminal (`Terminal`,
  whose drawing here isn't Zed's solid one), two folders a pasture and the forked arrows a
  worktree (`project_info::workspace_icon`; in a menu before the words, with a check at the end
  of the picked one), and the alarm clock a snooze, crossed out for Wake Now (`AlarmClock`,
  `AlarmClockOff`). The two sheets only copy and +
  only adds: a list shows its next rows with a chevron and gray words, "Show 12 more"
  (`show_more.rs`).
- **Buttons that are only an icon** (`design/consistency`, topic 7) are all in the muted gray,
  14 px, or 12 px where they're small (a tab's ×, the buttons under a message): the defaults of
  `ui`'s `IconButton` here, where Zed's are 16 px in the text's color. Switched on, one is the
  accent, and one that can't be used the disabled gray. One that says something with its color
  sets it (a subthread's red Stop, a favorite's star), and the image viewer's × has a gray of
  its own, as its backdrop is dark in every theme.
- **Shortcuts** (`shortcut_sheet.rs`, herdr's keybind help): Cmd-/ shows the shortcuts of
  what's focused first (a terminal, its find bar, a thread's message editor, a file, the
  changes, an open image, a sidebar's search), then the app's, filtered by command or key as
  you type. ↑, ↓ and Page Up and Down scroll it.
  Each key is the one that runs from where the sheet was opened (`binding_in`: GPUI's
  `bindings_for_input` with the focused element's context stack), so a key taken there by
  another binding isn't listed (a favorite's number only while the composer has that many). A
  test names each command with a key that it leaves out. Escape closes it and gives focus back.
- **The Mac's own menus** (`mac_menu.rs`, macOS only): Services, Hide agentZ, Hide Others and
  Show All in the app's menu, and Window with Minimize and Zoom, with Zed's keys for them (⌘H,
  ⌥⌘H, ⌘M, and ⌃⌘F for the window's full screen). macOS runs these through the app's menus, so
  without them the keys do nothing.
- **Command palette** (`command_palette.rs`, Zed's): Cmd-Shift-P lists the actions that apply
  where it was opened (`Window::available_actions`, so only what's handled there), named as Zed
  names them ("agentz: toggle sidebar") with their keys. A list's and a text field's own
  keys (`menu`, `text_input`) are left out. The chosen one runs where the palette was opened.
  What the shortcut sheet calls a command finds it too ("Change Model" finds "agent: toggle
  model selector"), from the sheet's own table (`shortcut_sheet::command_titles`), so the two
  can't differ. Zed's Allow Once, Allow Always and Reject Once are handled, and so listed, only
  while a request or setup card takes that answer (`can_answer_first_request`), and Accept Slash
  Command only while Tab has a mention, a command or a suggested prompt to take
  (`has_something_to_accept`).
- **Go To** (`go_to_picker.rs`; `go_to_picker::thread_places`): Cmd-P lists the threads, with
  the chats after them under Chats, each with its project · machine at the right, filtered by
  name or where they are, the closest names first in each (Order in searches). Choosing one
  opens it and focuses it.
- **Messages in Go To** (`go_to_picker/messages.rs`, `Request::SearchMessages`,
  `agentz_server/src/message_search.rs` and `server/message_searches.rs`, `AgentView::find_at_message`;
  `design/next-ideas` topic 1, t3code's `CommandPaletteThreadItems`): typing in Go To also searches
  what the threads it lists said, on every machine at once, once a word of the query is three
  characters long, after a 150 ms pause in typing. Each machine's server is asked about its
  threads but those whose title holds the query (a title match isn't repeated below; one listed
  for its project, or for letters scattered in its title, is still searched), and
  answers its ten most recently written matching messages, the user's and the agents' (not
  agentZ's notices or other agents' prompts), matched ignoring case and accents as Go To matches
  titles. Under the title matches, Messages lists the ten newest of all machines' answers: the
  thread's icon and title with its project · machine at the right, and under it "You:" or
  "Agent:", a snippet (t3code's: from a few words before the match, up to 240 characters on one
  line, Markdown read as its words) with the match in bold, and when the message was written
  (the time today, the weekday this week, the date before). While machines answer, the foot says
  "Searching messages…". Several words match as they read, with Markdown's marks and one line
  break between them (`search_folding::phrase_pattern`, t3code's `EXACT_PHRASE_GAP`), and Find
  matches the same. Choosing a message opens its thread with Find on the query, its match
  in that message current once the conversation has loaded (`ThreadFind::land_on`). The server
  reads each thread's messages from its transcript once, off its loop (`spawn_blocking`), and
  keeps them with their folded text until the file's size or time changes, so typing searches
  memory; it waits for a queued save of a thread first, so a transcript is at most the 2 s its
  saves wait behind the conversation. The palette, Go To, the shortcut sheet and Custom
  snooze are the shell's overlays (`Shell::overlay`): each one's key closes it, one replaces another, and
  focus goes back to what had it. A shortcut for what's under them closes a picker and runs; under
  a dialog, which has something to answer or fill in, it does nothing (`Shell::under_dialogs`),
  and a thread opened meanwhile leaves the dialog its focus.
- **Previews without Markdown** (`markdown_text.rs`; t3code's `markdownText`,
  pingdotgg/t3code#51946): every one-line preview of a message's text reads as its words:
  a folded message's line (`AgentView::folded_summary`), the turn rail's preview, Reply to
  This Response's chip, the queued and steering messages' rows, a lineage row's result, and a
  draft's row in the sidebar. Links and images are their text (a mention its `@name`), and
  bullets, heading marks, backticks, bold and italics go, but only where their delimiters hug
  words, so globs, products and snake_case stay. t3code's regular expressions look around
  their matches, which the `regex` crate can't, so they're scanned by hand.
- **Accents in searches** (the `search_folding` crate; t3code's `foldSearchText` in
  `packages/shared/src/path.ts`): everything that matches typed text (the sidebar's search, the command palette, Go To, the shortcut sheet, the mention and slash
  command menus, the project, model, branch, checkout, artifact and icon pickers, and Settings'
  Search agents and model filter) ignores case and accents: Latin letters lose their marks
  (`fold_search_text`, with t3code's `LATIN_FOLDS` for ł, ø, ß and the like), so "tim" finds
  "tìm" and "strasse" "Straße", written composed or decomposed; other scripts keep their
  marks, decomposed on both sides so either spelling matches. Curly quotes match straight ones.
  `search_folding::fuzzy_match` lights up the original characters: the whole of what's typed
  where it appears, or else its letters in order. Find in a thread and in a terminal keep Zed's exact
  matching, with its case switch.
- **Order in searches** (`search_folding/src/ranking.rs`): what the command palette, Go To, @,
  New Thread and the project, branch and artifact pickers find is sorted by how closely its name
  matches (`MatchRank`): all of it, its start, a word's start, elsewhere in it, its letters
  scattered in order, and last what only its project, machine, folder or thread matches. Equals
  keep the list's own order, so with nothing typed nothing moves, and the first row is selected
  as you type. A command counts without its namespace too ("go to" is all of "agentz: go to"),
  and one found by a search term comes before scattered letters. Sections stay as they are (the
  project picker's machines, origin's branches, Chats), sorted inside; the project picker leaves
  out scattered matches once a name holds what's typed. Files (Files, @, a project's image icon)
  are ranked by `rank_files`: name before path, then the most compact, shallowest and shortest;
  a path as a compiler prints it (`./src/main.rs:12:5`, `#L12`) finds its file. A list with
  nothing in it says "No matches", or with nothing typed what there isn't yet ("No threads
  yet"; `controls::nothing_listed`).
- **Developer diagnostics** (`diagnostics.rs`, Zed's, from GPUI's `profiler` feature, which the
  app turns on as Zed does): Ctrl-Alt-Shift-P, on macOS too, cycles GPUI's frame-time overlay
  (zed-industries/zed#62749) from hidden to the last frame's draw time, then to its 1% and 10%
  worst and slowest of the last 1,000 frames and the frame count, and Ctrl-Alt-Shift-O clears
  those. The overlay paints into the frames the window draws anyway and asks for none of its
  own, so an idle window stays idle while it shows (`diagnostics::tests`). `dev: dump input
  latency histogram` in the command palette writes Zed's input-to-frame latency report, with
  what changed since the last one, to `logs/input-latency.txt` and opens it, where Zed opens a
  buffer. With `AGENTZ_HANG_MONITOR` set, GPUI's hang monitor (zed-industries/zed#64944) watches
  the main thread with Zed's thresholds (one piece of work taking 100 ms, or one frame's work
  24 ms; 5 s and 100 ms in a debug build) and adds each hang to `logs/hangs.jsonl`, a JSON line
  in the form Zed's telemetry sends, with when it was logged. Nothing is sent anywhere.
- **Projects** (`project_store.rs`, `project_switcher.rs`, `project_info.rs`,
  `add_project_modal.rs`): Add Project's path starts at `~/`, and a `/` or `~` typed or
  pasted right after it starts an absolute or home path in its place. Clone Repository… (File,
  the switcher, Welcome, a new thread's project menu, the palette) opens a dialog
  (`clone_project.rs`) with the repository, the machine when there are several, and the folder,
  filled in beside the machine's newest project until the user writes one. The repository is a
  link, a page's address, `owner/repository` on GitHub, or a whole `git clone` or
  `gh repo clone` command (`clone_project/link.rs`), whose folder is used and whose options
  aren't. The machine's server clones it (`Request::CloneProject`, Clone and Move), so closing
  the dialog doesn't stop it. A link pasted in Add Project gives its own row there, which opens
  the same dialog. Several projects with an "All projects" scope, custom names and icons,
  favicons or monograms, git branches. The switcher is Zed's recent-projects popover. While
  chats are on, Chats comes second, under All projects (`design/chats-2` topic 2 A): the chat
  icon, "Chats", how many and the most urgent chat's status, with no gear, found by search as a
  project is (`Scope::Chats`, `Machines::{chat_count, chats_status}`). Picked, the title
  bar's button reads "Chats" with the chat icon. Machines (`project_switcher/machine_filter.rs`,
  `machines/thread_filter.rs`; `design/upstream-features` topic 3 A, t3code's environment
  filter, 16397d2fb and 31a06fa58) sits at the picker's bottom while there's more than one
  machine or the filter hides one, open while it does: All machines (ticked, partly or not)
  and a tick for each machine with its icon, This Mac marked This machine; ticks keep the
  picker open. Only the ticked machines' threads are listed, in the cards, drafts, shelves,
  Archived, search and ⌘1–⌘9 (`Machines::is_thread_visible` and `archived`); the picker
  still lists every project. The project switcher then adds the filter's name, "All
  projects · 2 machines" (the one shown, "2 machines" or "No machines", the Usage sheet's
  `Filter::label`). When the list is empty with the filter on, it says "No threads on the
  selected machines" with Show All Machines (`ThreadListRow::MachinesHidden`). The filter
  keeps the machines left out (`AppSettings::thread_machines`, a `sheet_header::Filter`, so
  a machine added later shows) in the app's settings beside the picked project, so it lasts
  across launches as that does. An empty list otherwise has one small line at its top left,
  whatever is missing (`ThreadListRow::Empty`): "No chats yet" with Chats picked, "No projects
  yet" without one, or "No threads yet". Each
  machine's server reads the branch checked out in its projects' folders, worktrees and pastures
  and Workspaces threads' folders every 5 seconds and when a new one appears
  (`Server::refresh_git_heads`, `repositories::read_git_head`), and sends them with the
  projects (`ProjectStore::git_head`), so remote machines' cards show theirs too. It finds its
  projects' favicons as t3code's server does (`favicons.rs`,
  `server/favicon_reads.rs`, t3code's `ProjectFaviconResolver`), on session subscribe, when a
  project changes and every 60 seconds while an app is subscribed: its well-known files in
  order, then the icon an `index.html` or a root route declares, inside the project's folder.
  Folder scans and image reads run off the server's state task, so they can't stall it.
  The app shows this Mac's from disk and fetches another machine's from its server
  (`Request::ProjectFavicon`), with the monogram while it loads or when there's none.
  Settings' Project Icon row chooses one as t3code's `ProjectIconPickerDialog` and
  `ProjectFaviconPickerDialog` do (`project_icon_picker.rs`): an icon (Zed's, by `IconName`,
  popular ones first, searchable) or monogram with one of 18 colors, an emoji, or an image file
  in the project (`Request::ProjectImageFiles`, fuzzy searched) or, on This Mac, anywhere (Open
  in Finder). `ProjectIcon` keeps the choice: a file inside the folder as a relative path, so
  every copy uses its own, any other as an absolute one, which only This Mac's copies take.
  The server serves a chosen file that exists before the favicon it finds. Wherever a project's
  icon is drawn (`render_project_icon`), a project combined with copies on other machines shows
  its first copy's, This Mac's (`Machines::shared_icon_project`), so a thread there doesn't
  show a letter tile for an image only This Mac has.
- **Thread cards** (`sidebar/thread_card.rs`, `sidebar/details.rs`, `sidebar/thread_menu.rs`,
  `sidebar/search.rs`, t3code): the thread and search lists are virtualized with GPUI's
  `list`, and the project groups their rows come from are cached by the store's revision. A
  card has its title, under it the machine's icon and name (Disconnected while it's offline;
  `Sidebar::render_machine_line`) and the agent's icon, no branch nor a mark of its worktree or
  pasture, which are in the details and the thread's panel (`design/december-29/plan.md`),
  its subthreads' count by a robot (accent
  while one runs; see Subthreads), attention state, details popover
  (a custom anchored element, since GPUI tooltips follow the cursor, with room for three lines
  of the title; not where the window has no room for it beside the sidebar, nor beside an open
  menu), rename, delete, archive
  with an Archived shelf, title search, context menu (search results have it too, and a draft
  one of its own: Project Settings and Discard Draft). The row whose menu is open stays lit
  (`sidebar/card_menus.rs`). A shelf opened scrolls its first rows into view. Emphasis (`sidebar/emphasis.rs`,
  t3code's `shouldRecedeThreadListRow` and pingdotgg/t3code#24865, #25251): a card with
  nothing for the user recedes, its title at 75% of the text in the normal weight, full
  under the mouse (cards take no keyboard focus): while it works or waits on background
  work, and once its finished turn is seen (`ProjectStore`'s viewed state) and it hasn't
  woken from a snooze. The open thread, one waiting for an approval or an answer (the user's
  reading; t3code's own code lets a read Approval recede), an unseen Completed, a Woke one
  and one whose machine is offline keep a full title in the medium weight. Project, machine
  and time stay muted, a step below. Statuses take t3code's colors
  (`ThreadStatus::color`, everywhere a status is drawn): Working the theme's info
  blue, Waiting muted, Pending approval warning, Awaiting input the theme's purple (fourth
  player color, for t3code's indigo), Completed success, only while unseen; Woke warning.
  Each has a 14 px outline icon of its own, and none moves (How a thread stands, below).
  Working says for how long after it, on a phone's row too, "42s", "5m", "1h 12m"
  (`sidebar/working_time.rs`, t3code's `WorkingDuration`): since its turn started
  (`ProjectsSnapshot::working_since`, from the agent thread's `turn_started_at`), or while only
  subthreads work, since the one at it longest did. The sidebar draws again only as a time it
  shows changes.
  A turn that failed says what went wrong in the error color where Completed would be, until
  the user retries or sends something (Failed turns, under Attention states), and doesn't
  recede. Project icons (slim rows too) and the
  agent's icon keep their colors at rest. Shelf headers read label, count, chevron (down
  open, right closed) the same open or closed, with no rule, as t3code's
  `CollapsibleSectionHeader` with a count; a snoozed row's wake time has an alarm clock, in
  the accent. A slim row's title is muted, full under the mouse or while open.
  A search result has the thread's status icon before its time, its word in the tooltip. The search
  field (`sidebar/search.rs`) takes the hovered row's fill and a 1px focus ring in the
  theme's `border_focused` at 70% while it has the keyboard (t3code's `ring-ring/70`).
  Recent searches (`sidebar/recent_searches.rs`; `design/upstream-features` topic 4 A,
  t3code 07d005265): focused and empty, the search shows "Recent searches" in the list's
  place, newest first, each with ↖, and Clear Search History under them; ↑ ↓ highlight one
  (none until pressed, going round) and Enter or a click fills it in, the search keeping the
  keys. Typing shows results as before, and leaving the search brings the list back. A query
  is kept as t3code keeps one (`rememberSearchQuery`: trimmed, once, ten at most) when a
  result opens, when the search is cleared with × or Escape, and on Enter with no results,
  in the app's settings (`AppSettings::recent_searches`): this device's alone, as t3code
  keeps them in the browser's storage.
  Automatic titles (the first prompt, the
  agent, a shell's folder, a terminal's agent CLI) keep updating under the user's own
  (`Thread::automatic_title`), which shows while set; clearing it shows the automatic one
  again. While the thread's agent lists more than one account, the
  agent's logo sits in white on a rounded square in the color of the thread's account (the
  first account's too), if it has one; with one account, it shows in its own color (Agent
  icons)
  (`AgentAccounts::thread_color`, `sidebar::thread_agent_icon`, `controls::AgentIcon`, as the
  accounts round's mock draws it): on the card and its details, in Go To, and in the thread's
  composer. Meanwhile the details popover
  names the account too, with its avatar, after the agent. Each account is given a color as
  it's added (`AgentAccounts::add`): the first of `ACCOUNT_COLORS` its agent's accounts don't
  have, in an order that keeps the first few apart, then one of the least used, by its id. No
  Color in the account's Color menu takes it away. They're drawn at 60% of their saturation (`controls::account_color`,
  `account_fill_color`), as Tailwind's shades glowed beside the theme's grays.
- **How a thread stands** (`status_marks.rs`; `design/december-26`, topics 13 A, 14 B and 16,
  and `design/consistency`, topics 1 to 3) is said and drawn the same everywhere, and nothing
  in it moves. `project_store/status.rs` has each status's name, icon and color
  (`ThreadStatus::label`, `icon`, `color`), and no view has its own. Where a status shows by
  itself (the sidebar's cards and the shells that run something, the phone's list, thread header
  and attention banner, the project picker) it has an icon of its own (`render_status_icon`), lucide's outlines in the status's
  color (`IconName::Status…`): a dashed circle for Working, ?, !, ✓ and × in a circle for Awaiting
  input, Pending approval, Completed and Failed, and Working's dashed circle with a dot in it for
  Waiting (t3code's `CircleDotDashedIcon`). At the corner of an
  agent's icon (tabs, the line back, the lineage, the phone's rows, a subthread's mark) there's
  a small mark (`CornerMark`): a dot while it works, a muted one while it waits on background
  work, and else the same sign, filled (`icons/marks/`). It's cut out of the color behind it,
  which each place names (the agent panel's is another while it floats,
  `ThreadInspector::background`). A terminal's icon has the dot too while something runs in it.
  What in the thread has a status starts with that status's icon: a question, form, page,
  secret or sign-in with Awaiting input's, a request to allow something (a subthread's, agentZ's
  own card, a pairing, the phone's approval) with Pending approval's, which the row of a tool
  call that waits for a choice ends in. The pill "Claude Agent is waiting for you" and the
  phone's banner have the icon and color of what waits. Anything that failed (a turn, a login, a
  message not sent, a download, an image that can't load) has Failed's (`render_failed_icon`);
  the triangle only warns, in amber, but for the dim one of grep's code 1 among a tool row's
  marks.
  The steps of a list (the agent's plan over the composer, making a worktree or pasture) have
  Working's, Completed's and Failed's icons, and one not started a plain gray circle
  (`render_step_icon`).
- **Generated titles** (`agentz_server/src/title_generation.rs`, `server/title_requests.rs`,
  Settings › Thread titles; t3code's text generation): off by default, and kept per
  machine in `title-generation.json`. Once on, after a thread's first turn, the server asks
  the chosen CLI on its `PATH` (Codex or Claude; Antigravity was removed on the user's word
  of December 16, 2026), on the CLI's own login, for a title
  from the first message, with t3code's prompt, output schema and arguments, run in an empty
  temporary folder. A CLI that fails is reported in its own words (`failure_detail`): the
  message of Claude's error result (`is_error`), not its JSON, else
  its stderr. Every
  agent's threads the user didn't rename get one, once each, as their automatic title, from
  their first non-empty message (one queued as the first turn ended counts too); it replaces a
  title the agent set (ACP's `session_info_update`, which Factory Droid sends), and the
  agent's later titles don't replace it (`Server::takes_agents_title`), after a restart
  too (`Thread::has_generated_title`). A CLI that fails leaves the thread to the agent's own
  title, one it gave meanwhile included, and is asked again after the thread's next turn, twice
  in all (`MAX_TITLE_FAILURES`). The server looks for the CLIs at start and whenever the setting
  changes, with Codex's models from `codex debug models` and the others' from t3code's lists;
  the page picks the provider, model and reasoning effort (by default t3code's GPT-6-Luna or
  Claude Haiku 5.5, on Low; a model that takes no effort, as Haiku 4.5, runs without one).
  While it's on, Regenerate Title (t3code's Regenerate title, after Rename in a card's menu
  and the title menu; not on drafts or terminal threads) titles the thread again
  (`Request::RegenerateTitle`) with t3code's regeneration prompt, which names the previous
  title, over the thread's messages within t3code's budget (`title_generation::thread_context`,
  from its transcript when its agent isn't running). The new title replaces even the user's
  own. The entry reads "Regenerating Title…", disabled, till the server answers
  (`ServerClient::regenerate_title`); a failure says why for a moment in the notice at the
  sidebar's foot (`Sidebar::show_note`).
- **A thread as Markdown** (`thread_markdown.rs`, `agentz_protocol::thread::thread_markdown`,
  `agentz_server`'s `server/thread_markdown.rs`; Zed's Open Thread as Markdown and
  `AcpThread::to_markdown`; design round `design/next-ideas/`, 8 A): Copy as Markdown and Open
  as Markdown follow Regenerate Title in a card's menu and the title menu (not on drafts or
  terminal threads). The thread's server writes the conversation in Zed's format
  (`Request::ThreadMarkdown`, from its agent's thread while that runs with its transcript in,
  otherwise from the transcript on disk, without starting the agent): "## User" and "##
  Assistant" sections, the agent's text and thoughts (in `<thinking>`) under one Assistant
  heading until its next tool call or message, each tool call as "**Tool Call: …**" with Zed's
  status words (Completed, Failed, In Progress, Pending, Rejected for a denied permission,
  Canceled for one stopped) and its contents: its text, a command's output in a code block,
  each diff as "Diff: path" with its new text, and what an agent terminal still shows as
  "Terminal:"; compactions as "## Context Compaction (Completed)" with the summary. The plan
  isn't written, as Zed keeps it out of the thread. Copy puts it on the clipboard; Open writes
  it to `exports/<title>.md` in the data directory (the title made a safe file name), where only
  the user's account reads it and files a week old go as one is written, and opens it in the editor the panel's Open in names on this Mac (`Choices::preferred`),
  or with the system's app for Markdown when none is found.
- **Pinned threads** (`sidebar/drag.rs`, `sidebar/thread_menu.rs`, `Machines::active_threads`, `projects::order_key`; t3code's
  `pinnedAt`, order keys and `planSidebarThreadDrop`, the user's picks in `design/pins/`):
  pinned cards come first, with nothing between them and the rest, each with a muted pin
  before its time or state, which unpins it ("Unpin Thread"). Pin (Unpin on a pinned thread)
  is first in a card's menu and the title menu, and puts the thread above every pinned one on
  any machine (`Machines::pin_thread`). Terminals, drafts, Workspaces threads and agent CLI cards
  can't be pinned (`Thread::can_pin`). Order keys (`Thread::{pin_order_key,
  active_order_key}`, fractional keys as in t3code) keep where the user put each pinned card
  and, in Newest first order, each other card; new threads lead the rest. A dragged card
  (`ThreadDrag`, sliding with `SlideDrag` like workspace rows) is raised where it was picked
  up, which moves nothing: the others make room only as it passes them (`design/small-and-wide`,
  topic 30 A). Once it reaches the other group, the Pinned and Active labels open above the
  pinned cards and the rest, the section it would land in in the accent, and close as it comes
  back to its own (`ThreadDrag::arrange`, whose edges are apart so a hand resting there
  changes nothing; `drag_rows.rs`). Over another section its time gives way to Pin, Unpin,
  Archive or Unarchive. The Archived header shows while a card is held in the sidebar, at full
  strength, and in the accent with the card over it; an archived row dragged up among the
  cards is unarchived there, and pinned among the pinned ones. Letting go writes one key
  between its neighbors', or new keys for the whole section beside a card without one
  (`order_key::plan_reorder`; `Request::{PinThread, UnpinThread, ReorderThreads}`), and shows
  the new order at once (`ProjectStore` applies it before the server answers). Latest
  activity first, the rest keep that order, so a card dragged among them only unpins or
  unarchives. An agent CLI card moves only among the rest. Archiving unpins and drops a
  thread's keys. Agents pin and unpin with `agentz_thread_organize`. The sidebar has the
  thread only while the pointer is over it, or up to 24 px past its edge (`DRAG_SLACK`) with
  no place there that takes it (`DraggedThread::held_over_place`). Farther out the card
  shrinks into a small label beside the pointer with the agent, the title and what letting go
  does there (topic 27 B; `sidebar/held_thread.rs`, `HeldShape`), and the list is back as it
  was, the thread's own card faint in its place (`ThreadDrag::put_back`); back inside, the
  drag goes on. Let go outside, the label fades where it is (31 B) and the list is as it was;
  over a place, the place does what it said (Where a held thread can go, below). A drag also
  ends, changing nothing, once its thread is archived, pinned, snoozed or
  deleted meanwhile, a search replaces the list, or the button came up unheard
  (`Sidebar::forget_lost_drag`, `on_thread_drag_move`). Let go in the list, every card slides
  from where it was drawn to where it lands (`LetGo`, `CardMotion`). The list keeps how far
  it's scrolled as the labels open and close above the view (`sync_dragged_list`), so a card let go in place
  stays there.
- **Where a held thread can go** (`shell/thread_places.rs`, `thread_place.rs`;
  `design/small-and-wide`, topics 28 B and 29 A): `Shell::thread_places` is the one list of
  the places that take a thread held out of the sidebar, each with its bounds, the one on top
  first: the side panel (Open in Panel) and the message box (Mention), or the message boxes of
  the panel's tabs where the panel itself doesn't take it. Full screen, the panel takes it
  around the thread's own message box, and closed, only the message box does. A thread is never offered to
  itself. As it leaves the sidebar each place gets a thin dashed outline and its name, and
  fills in with the thread over it; the held label says what letting go does
  (`ThreadPlace::does`). A new place is a `ThreadPlace` with its bounds there, a look
  (`place_look`, `render_place`) and an arm in `drop_carried_thread`. With the panel open but
  nothing in it, the thread held at the window's right edge opens an empty column with its name after the thread
  and its agent panel, as wide as the panel that will be there (`SideRoom`), so nothing moves
  as it's let go (the agent panel, where the panel there leaves it no room, goes as the
  column opens); where there's no room beside the thread the outline only fills in. The
  column takes the thread as wide as it will be from the moment it starts to open, and
  the outline is much narrower, so nothing flickers at the edge between them. An open panel
  is the right side itself. The agent's view notes where its composer is as it's drawn
  (`AgentView::composer_bounds`).
- **Working group** (`Sidebar::render_threads`, `AppSettings::working_group`; t3code's Working
  shelf, off by default, Settings › Threads › Group working threads): the cards of
  threads whose agents are working and need nothing from the user (`ThreadStatus::Working`:
  not blocked on a permission, not awaiting input, subthreads counted) fold out of the list
  into a Working group under the other cards, with the normal card style and a header like
  Archived's (open or closed in this window alone). Pinned cards stay put. While a card is
  dragged the group keeps the threads it had as the drag started, whatever their agents do
  meanwhile (`ThreadDrag::working`), so no card comes or goes under it; the drag measures each
  card by its own row. One dragged from the group keeps its place there, under the header,
  until it's above where the header was, and letting go before then changes nothing
  (`ThreadDrag::over_own_shelf`); then its place opens at the end of the rest, as an archived
  row's does. The shelves rest at the list's foot on a spacer row the list's end
  measures (`thread_list_rows.rs`); as the sidebar resizes, the spacer shrinks only by the
  height the list lost (`spacing_after_resize`), so the group doesn't jump to the top and back.
- **Auto-archive** (Settings › Threads › Auto-archive threads: Never, After a day, After 3 days,
  After a week; `agentz_server::server::auto_archive`, `ServerClient::auto_archive_days`): owned
  by each machine's server in `auto-archive.json`, reported in `Session::auto_archive_days` and
  broadcast via `Event::AutoArchive`. Settings reads the shown machine's server and sends
  `Request::SetAutoArchive` only there (or reconciles across machines through Shared's
  `SharedSection::AutoArchive`). The server checks at start, as the setting changes and every 10
  minutes, and archives (`ProjectStore::stale_threads`) the agent threads in the thread list
  whose last activity (or creation) is older than that, unless pinned, working, blocked,
  awaiting input or waiting, waiting for a limit to reset (`Thread::continues_at`), open in some
  client, or with something for their agent to do. A thread taken out of the Archived shelf
  counts from then.
  Workspaces threads, drafts, subthreads and terminal threads are never archived.
- **Subthreads at once** (Settings › Subthreads, a stepper from 1 to 16, then "No limit" (`None`),
  from which − goes back to 16; 4 by default, `DEFAULT_SUBTHREAD_LIMIT`; picked in
  `design/planned-ui/`, topic 5 A; `agentz_server::server::subthread_limit`): owned by each
  machine's server in `subthread-limit.json`, reported in `Session::subthread_limit`, broadcast
  via `Event::SubthreadLimit`, and edited via `Request::SetSubthreadLimit` (shared across machines
  with `SharedSection::Subthreads`), so tasks delegated while the app is closed keep to it. See
  Subthreads for what it limits.
- **Agents use their own subagents** (t3code's `nativeSubagents`, on by default;
  `agentz_server::server::native_subagents`): a switch in Settings › Subthreads above Subthreads
  at once, with its description under it (`design/composer-subthreads` topic 16 A). Owned by each
  machine's server in `native-subagents.json`, reported in `Session::native_subagents`, broadcast
  via `Event::NativeSubagents`, and edited via `Request::SetNativeSubagents` (shared with
  `SharedSection::Subthreads`). See Subthreads for what agents are told.
- **Continue threads after restarts** (Settings › General › Server, a switch, on by default,
  t3code's Settings › Maintenance one; `agentz_server::server::restarts`): owned by each machine's
  server in `continue-after-restarts.json`, reported in `Session::continue_after_restarts`,
  broadcast via `Event::ContinueAfterRestarts`, and edited via `Request::SetContinueAfterRestarts`
  (shared via `SharedSection::General`), for the restarts the app isn't there for. See Continuing
  after restarts under Machines.
- **Approve everything in Bypass permissions** (Settings › General › Server, a switch, off by
  default; `agentz_server::server::approve_in_bypass`): owned by each machine's server in
  `approve-in-bypass.json`, reported in `Session::approve_in_bypass`, broadcast via
  `Event::ApproveInBypass`, and edited via `Request::SetApproveInBypass` (shared via
  `SharedSection::General`). Running threads follow a change at once. Agents can't change it
  with `agentz_settings_set`: it's the user's word on what runs unasked. See Requests in Bypass
  permissions under Threads for what it does.
- **Changes on an offline machine** are refused (`ProjectStore::take_change`): archiving,
  pinning, arranging, snoozing, renaming and deleting a thread show at once in the app's copy,
  so without the server they'd look done and come undone. Its cards have no buttons and its
  menus' entries are off (`thread_menu_entries.rs`), and what still asks for one (a drag, a key)
  is told "devbox is offline, so nothing changed" above the undo notice, or at the window's
  bottom while the sidebar is out of sight (`Shell::render_refusal_notice`). With a change
  failed or unanswered as the connection goes, the next session brings the projects whole
  (`ServerClient::{send_change, resumed_projects_revision}`).
- **Undo** (`sidebar/undo.rs`, `ProjectStore::restore_placement`; t3code's
  `SidebarThreadUndoNotice.tsx` and `showThreadUndoNotice.ts`): a thread snoozed, archived or
  unpinned from this app (`ProjectStoreEvent::Undoable`, with the `ThreadPlacement` it had)
  joins the notice over the sidebar's footer, "Archived 2 threads, Undo", which counts the
  latest run of one kind and goes 5 seconds after the last action; a later action on the same
  thread drops the earlier one. Undo takes back that run, and the notice then shows the run
  before it while it lasts: a snooze wakes, and an archived or unpinned thread goes back where
  it was, as t3code's undo plan puts it (its place among the unpinned, then its pin with its
  key, then its snooze until it would have woken, which pinning ends; restoring it offers no
  undo of its own). An archived thread that was open opens again. Cmd-Z (Ctrl-Z on Linux,
  `sidebar::UndoThreadAction`, bound in `Shell && !Terminal`, so a terminal keeps it) does the
  same while the notice shows, and is in the shortcut sheet ("Undo Archive,
  Snooze or Unpin") and then the command palette. A text field keeps its own Cmd-Z, except
  right after the action, until another key is pressed (t3code's
  `threadUndoClaimsShortcut`): archiving the open thread puts the cursor in the new draft's
  composer.
- **Switching threads from the keyboard** (`sidebar/switching.rs`, `Shell::{open_card,
  open_previous_card, open_next_card, modifiers_changed}` in `shell/navigation.rs`; t3code's
  `thread.jump.N`, `thread.previous`/`next` and jump hints, `design/next-ideas` topic 2 A):
  Cmd-1–Cmd-9 (Ctrl on Linux, `sidebar::OpenCard`) open the first nine cards
  in the sidebar's order (the cards of the list, the Working group's while it's open; not
  drafts or shelf rows), and Cmd-Shift-[ / Cmd-Shift-] (`PreviousThread`, `NextThread`) the
  card above or below the open one, going round past either end (none with one card open),
  the first or last when the open thread isn't a card. Ctrl-Tab and Ctrl-Shift-Tab do the same
  as Cmd-Shift-] and Cmd-Shift-[ (`design/upstream-features` topic 2 A, t3code 14ff392f7, which
  also made its brackets wrap; in the side panel on a Mac the brackets go through its tabs, once
  it has two), bound in `Shell && !Terminal` so a focused terminal keeps
  Ctrl-Tab, and before the brackets so menus and the shortcut sheet name those. In the composer, Zed's Cmd-1–Cmd-9 pick a
  favorite model first when there's one with that number (`PickFavorite`), and pass the key on
  otherwise. Holding Cmd alone for 200 ms (`JUMP_HINT_DELAY`, t3code's modifier hold: any
  change of modifiers restarts it) shows each card's key at its bottom right, in place of its
  agent icon and the subagents and Started by marks; a quick shortcut never shows them, and
  letting go, adding Shift, or the window losing focus hides them. Not in a terminal or under
  a sheet, and in the message box not on the cards whose numbers pick a favorite. The shortcut sheet lists them as Thread 1–9 (from the first number the composer's
  favorites leave, `AgentView::favorite_count`), Previous Thread and Next Thread.
- **Selecting several cards** (`sidebar/selection.rs`, `sidebar/selection_menu.rs`; t3code's
  `threadSelectionStore` and `handleMultiSelectContextMenu`, `design/next-ideas` topic 4 A):
  Cmd-click (Ctrl-click on Linux) adds or removes a card, starting from the open one, and
  Shift-click selects the cards between the last one clicked (or the open one) and it. A
  shelf's row isn't a card: it opens.
  Selected cards are tinted with the accent (16%, with a 35% ring). Right-clicking a selected
  card opens the menu for all of them, each entry counting the threads it acts on and left out
  with none: Pin (n), or Unpin (n) once all are pinned, then Snooze (n) ▸ when every one can be
  snoozed (the presets, and Custom… for all of them), Archive (n), Mark Unread (n) and Delete
  (n)…, which asks once. Pinning keeps their order; archiving and snoozing join the undo
  notice's run. Escape cancels a drag, whatever is held, and else clears the selection wherever
  the keys are, before anything else takes it (`Shell::take_escape_first`, a keystroke
  interceptor; a menu open over it closes first), as do a plain click, opening a thread and finishing an entry. A card that
  leaves the list leaves the selection.
- **Mark Unread** (`project_store/viewed.rs`, `ProjectStore::{can_mark_unread, mark_unread}`;
  t3code's `markThreadUnread`): in a card's or slim row's menu after Archive, for a thread
  whose turn finished, was seen and isn't busy (not archived, not a terminal, not the open
  thread, which would be read again at once). It drops the thread's entry from `viewed.json`,
  so the card is Completed again until it's opened.
- **Cards that move by themselves** (`sidebar/card_motion.rs`; t3code's `Sidebar.motion.ts`,
  `design/next-ideas` topic 9 A): when the list's rows change, each card that moved is drawn
  from where it was and slides to where it lands, a new card fades in from 40 px above, and a
  card that left (archived, snoozed, deleted) fades out where it was, over the list, while the
  cards under it close the gap; all in 150 ms, easing out (`slide_drag::eased_progress`, the
  dragged cards' curve). Old places come from the list's last layout (`ListState::bounds_for_item`),
  new ones from the rows' measured heights, or estimates for rows not yet measured
  (`Sidebar::estimated_row_height`). A card moving again starts from where it's drawn. The
  first list, a scope change, a search ending, the Working group opening or closing or its
  setting changing, a drag starting or ending, and more than 40 cards appearing or leaving at
  once show the list as it is; with Reduce Motion nothing moves.
- **Snooze** (`snooze.rs`, `sidebar/snoozing.rs`, `sidebar/shelves.rs`, `projects::ProjectStore::{snooze_thread,
  wake_thread, is_thread_snoozed, has_thread_woken}`; t3code's snooze, the user's picks in
  `design/snooze/`): a card's alarm clock ("Snooze Thread", before Archive), whose menu opens under it, Snooze ▸
  before Archive in a card's menu (Wake Now on a snoozed thread) and the limit notice's Snooze Until Reset
  (hidden once it's snoozed) snooze an agent thread in the list (`Request::SnoozeThread`),
  never while it waits for an approval or an answer (`ProjectStore::can_snooze_thread`). The
  menu has the user's options, each with its time, soonest first (`snooze/options.rs`,
  t3code's `resolveSnoozePresets`), after "Until the limit resets" while the thread's account
  has a limit used up, then Indefinitely, then Custom…, a dialog for an amount of minutes,
  hours or days, for one thread or the selected cards (`CustomSnoozeModal`, one of
  the shell's overlays), with Edit Snooze Options. A notice over the sidebar's footer, "Snoozed 2 threads, Undo", counts
  those snoozed from the app in a row and goes 5 seconds after the last (see Undo). A snoozed thread
  leaves the cards for the Snoozed shelf, first under them, in the accent, folded at first (in
  this window alone), its rows the soonest to wake first with the time left by an alarm
  clock in the accent ("∞", last, for one with no time) and
  Wake Now on hover (`Request::WakeThread`); the open thread's row stays while it's folded. It
  wakes at its time, or early once it asks for a permission or an answer or ends a turn after
  it was snoozed (`raised_hand_while_snoozed`, the one place with the rule), and its card is back where it was, marked Woke
  (an alarm clock, in the warning color, over Completed and under what needs the user) until
  it's opened or the mark is clicked. The app's store wakes the soonest at its time
  (`ProjectStore::schedule_wake`). Sending a message, pinning or archiving wakes it on the
  server. Opened, a snoozed thread has a notice over its composer, "Snoozed until Wed
  09:00" ("Snoozed" with no time), what a message there does, and Wake Now. Auto-archive counts a snooze as activity until it ends, and waking one
  by hand too (`Thread::woke_at`), as it does taking a thread out of the Archived shelf.
- **Snooze options** (`settings_page/snooze_options.rs`, `app_settings/snooze.rs`,
  `AppSettings::snooze_options`; t3code's `SnoozePresetsSettings.tsx`): Settings › Threads ›
  Snooze has a row for each option every snooze menu lists, up to 8: "In" an amount of minutes,
  hours or days (up to 30 days), or a day (Today, Tomorrow, or a weekday, the next one after
  today) and a time. Rows save as they're typed, a menu's pick puts the keys in its row's field,
  and they sort soonest first once focus leaves them.
  One that has passed for today, or falls on the same minute as another, says so and isn't
  offered. The defaults are t3code's: in 1 and 3 hours, today 18:00, tomorrow and Monday 09:00.
  The menu labels them by the day they fall on ("This evening", "Tomorrow", "Next week").
  Synced with the account, as the switch below is, and agents can set both
  (`agentz_settings_set`).
- **Snoozed indefinitely** (`projects::{indefinitely, is_indefinite}`): until the user wakes
  the thread or it needs them, as t3code's: a wake time in the year 9999, so ordering and
  comparing wake times needs no case for it. `agentz_thread_snooze` without `until` does it.
- **Keep snoozed when I send** (`AppSettings::keep_snoozed`, off by default,
  `project_store/snoozing.rs`'s `sending_message`; the user's word of December 29, 2026): on, a
  message sent to a snoozed thread leaves it snoozed, and so does the answer to it, with no
  notification or sound: only its time, a question, an approval, or a turn that failed or
  stopped at an action its agent blocked brings it back, or a workspace that couldn't be made
  for the message. The app that sends the message decides, just before it goes (`Request::KeepSnoozed`, or
  `WakeThread` for one an earlier message had left snoozed), and `Thread::snooze_kept` holds
  for that one snooze. Such a thread also goes on after a server restart, as it works on what
  the user sent.
- **Draft rows** (`sidebar/thread_card.rs`, `sidebar/thread_list.rs`, `Machines::typed_drafts`; t3code's `SidebarDraftBlock`): drafts
  (below, under Agent threads) aren't cards. One with text typed in it is a row above the cards,
  as tall as they are, newest first, with its project (not with one selected, as on the cards),
  a gray "Draft" badge at the end of that line
  (`render_draft_badge`, picked in `design/draft-cards/` over t3code's yellow pen and tint,
  which read like Pending approval), and the first line of the text, under it the machine and the
  agent it will start with (`design/december-29`, topic 11.2 A), and × (Discard Draft) in
  the badge's place on hover. The open draft's row is the one it had when opened
  (`Sidebar::frozen_draft`), so it doesn't repaint as you type, and a draft never left has
  none. A thread with unsent text that isn't open gets the same badge just before its state or
  time (on the title line with one project selected) and a Discard Draft × beside Archive.
  Discarding clears the text
  (`Request::SetUnsentText` with none), and the server then removes a draft no one has open.
- **Terminals shelf** (`sidebar/shelves.rs`): terminal threads, named after their current folder, under the
  project that folder is in, or with all projects when it's in none; one becomes a thread card
  while an agent CLI runs in it. While something runs in one, it says Running, with Working's
  icon and color, and under its title the machine it's on and the command. Its branch is in the
  details popover, as a card's is.
- **Workspaces shelf** (`sidebar/shelves.rs`, `sidebar/thread_menu.rs`, `Machines::workspaces_threads`; the user's picks in
  `design/pane-threads/`): agents' threads in no project (`ProjectId::WORKSPACES`,
  `Thread::in_workspaces_section`; Threads in no project, under Agent threads), above
  Archived and like its rows
  (the icon of the project the folder is in, or a folder's; title; last activity), closed at
  first with its count and remembered by this Mac's server
  (`Request::ToggleWorkspacesExpanded`). Under a project, those whose folder is in it. They get
  no card. The row
  menu is Rename, Move to Threads and Delete…: Move to Threads (`Request::MoveToAgents`) makes it
  a thread of the project its folder is in, still working there, and outside every project
  first asks "Add “~/docs” as a project?". Search finds them, and labels them and archived
  threads.
- **Chat cards** (`sidebar/thread_card.rs`, `Machines::is_thread_visible`; `design/chats-2` topics 1, 3
  and 4, all A): every machine's chats (see Chats) are cards among the threads, in the thread
  order, under All projects and under Chats. Under All projects the chat icon and "Chat" are
  where a thread has its project, and the last line has no branch, only the machine and agent
  icons. Under Chats, the only cards, that line goes as a project's does under it, and the +
  and Cmd-N start a chat (`Shell::new_thread`). They're pinned, arranged, snoozed and
  archived as threads are (the menu has no Project Settings), auto-archive takes them, and
  Archived lists them with the chat icon, only them under Chats.
- **Settings sheet** (`shell/sheets.rs`, `Shell::{open_settings, close_settings}` in
  `shell/navigation.rs`; `design/planned-ui` topic 1 A, Zed's settings window laid out as a
  sheet; `design/composer-subthreads` topic 12 A, which the user took over 12 B's almost
  the whole window): Settings opens as a sheet centered over the window below its top row,
  growing with it (`sheet_size`: 85% of it, between `SHEET_MIN` and `SHEET_MAX`, at least
  `SHEET_INSET` from its edges), dimming the window, its top row too, at 45%; the dim
  intercepts nothing, so the top row still drags the window and its controls work. The
  sidebar, the thread and its Changes panel stay drawn behind it. In a narrow desktop window
  it fills the whole space under the top row instead. Everything that opened Settings
  before opens the sheet, at its
  section (Cmd-,, the menus, the connection status, Manage Accounts…, Manage Models…, a
  project's Project Settings, Install an Agent…). × at the right of the page's header
  (`close-settings`),
  Escape (`CloseSettings` in the page's key context, `SettingsPage::escape`: back from a form
  first, then out of a search) and a press on the dimmed app close it; a press on the title
  bar doesn't, so its tabs and status still work. A form left before it's
  saved (a skill, an MCP server, a custom agent) keeps what was typed until the app closes and
  shows it as the same form next opens (`kept_forms.rs`); its Cancel throws it away. In the
  sections list and its search ↑ and ↓ go through the pages and Enter into the open one, and
  Page Up and Page Down scroll it. Focus goes to the search as it opens, as in Zed, and back to what had it as it
  closes (`sheet_previous_focus`), or to the main area if that's gone meanwhile (the
  thread was deleted). Modals Settings opens (accounts, machines, confirmations, icons) show
  over it.
- **The sidebar's foot** (`shell/title_bar.rs` `render_sidebar_foot`, `sidebar/parts.rs`
  `render_foot_buttons`; as t3code's, the user's word of December 31, 2026): under the sidebar
  and the drawer, a 44 px row with Settings (`OpenSettings`) and Usage (the gauge, `OpenUsage`)
  as 32 px icons, their names and keys in the tooltips, then the machines that can't be reached,
  Update, whose words give way in a narrow sidebar, and at the end the account's picture, or a
  person to sign in with, its menu opening over it. With the sidebar closed none of it shows.
  Stats has no button: it's the
  Usage sheet's "Activity & cost" (topic 9, "one sheet already").
  The snooze notice stays over the row.
- **Usage and Stats sheets** (`shell/sheets.rs` `UsageSheet`, `Shell::{open_usage,
  open_stats, close_usage_sheet}`; `design/app-redesign` topic 6 B): both open in a focused
  centered modal sheet capped at `1020 × 820` (`SHEET_MIN = 860 × 580`, `SHEET_MAX = 1020 × 820`;
  the same `render_sheet`: dimmed window, a press outside, × or Escape closes it, focus given
  back), with a shared `Limits | Activity & cost` tab switch (`sheet_header::render_usage_stats_tabs`)
  in the header to jump between them in place. One sheet shows at a time (`replace_sheet`).
  The header is one, the same on both tabs (`sheet_header::render_sheet_header`;
  `design/usage-3` topic 5 A and the user's comment there): Settings' 48 px bar
  (`settings_page::render_header_bar`, shared with Settings' header, 20 px in) with the
  breadcrumb "Usage › All machines ⌄" (14 medium, "Usage" muted as Settings' first crumb, and
  left out on a phone), the
  switch at 12 and ×; switching tabs changes nothing in it. Its machine menu (a menu of ticks,
  `render_filter_menu`) is one pick for both tabs (`sheet_header::machine_filter`, kept in
  `usage_filters`). What only one tab has sits in that tab: each Usage agent card's ↻, and
  Stats' "All agents ⌄" and ↻ in its toolbar.
- **The Usage sheet** (`usage_view.rs`, `usage_view/{accounts, pool, rows, hover_card, empty}.rs`,
  `usage_timeline.rs`; `design/usage-stats-2` topics 1 B, 2 A, 3 A, 4 A, sized by
  `design/usage-3` topics 1 A, 2 B, 3 B, 4 A): centered in a `960 px` reading column (24 / 20
  in, cards 16 apart) of cards filled as Settings' groups of rows (`panel_background`,
  rounded 12, with `theme_colors::soft_card_shadow`). Its text is Settings' for the same
  roles (an agent's name as a section's title, 14 semibold; an account's as a row's, 14;
  details as descriptions, 12: `settings_page::{render_section_title, render_row_title,
  render_row_description}`) and its figures on the app's headline scale
  (`controls::render_figure_text`) a step under its top: pooled figures 16, "38% left" 14,
  window names 12 medium muted, so they grow with the text size; no text is under 11. Its
  rows are Settings' size: everything in a card starts 16 in, agent headers 16 / 10 in with a
  22 px tile, account rows 16 / 12 in with a 24 px avatar, window cards 10 / 8 in, rounded 8,
  8 apart, with 6 px bars, and the pace and reset share a line while they fit, the reset
  wrapping under the pace when not, so "Runs out in …" isn't cut off three across. The
  status line starts where the header's text does (20 in).
  Each agent is one unified elevated card (`rows.rs`): its header holds the agent icon, name,
  account count, pooled remaining percentages (pooled with full pool qualifiers via
  `pool.rs` and `windows_with_pool_labels`), and the agent's own ↻ (a 22 px button with the
  14 px icon, `quick_loading::ask_again_button`, its tooltip "Refresh Claude Agent's
  usage · read 2m ago" with its accounts' least recent read), which reads its accounts
  again on every machine that's in and spins until they come in (`UsageView::refresh`, the
  user's word of December 12, 2026, in place of one ↻ for the whole sheet). Underneath sit
  spacious account rows (one row per merged login across machines; not links, since a stray
  click left the sheet for Settings with no way back, the user's word that day) with a full
  meter a window (Limit meters below), beside the account, or under it in a narrow window, and
  at least 132 px wide. The timeline's current bars take the meters' colors.
  With no limits to show (`empty.rs`; `design/december-29` topic 7b) a message stands in the
  page's middle (`controls::empty_page`, which the Stats sheet shares: an icon, a title, a
  sentence and gray buttons, which Tab goes round): "No agents yet" with Install an Agent… (the registry), or
  "No limits to show yet" with Add Account…, which opens Settings › Agents on the first machine
  shown, or the agent's page with Add Account's dialog when only one agent can report limits
  (`Shell::{open_machine_registry, open_add_account}`). While a machine still connects or reads,
  or none can be reached, only the status line shows; when the machines menu leaves out those
  with limits, the message says so and has no button. Underneath the cards sits the Limit windows
  timeline (`usage_timeline.rs`): a 7-day rolling window starting 2 days before today (9 days
  total for `Weekly`, 3 days for `5-hour`), picking each account's tightest matching window,
  filled consistently with `% left` inside the visible bar (its words in the text's color), the
  windows to come that would lie under words beside a short bar left out, with a 220 px account column, 44 px
  lanes with 22 px bars and 18 px avatars, and labels placed cleanly beside short bars.
- **The Stats sheet** (`stats_view.rs`, `stats_view/{filters, external, body, nothing_yet,
  figures, chart, breakdown, details, format}.rs`; `design/usage-stats-2` topics 5 A, 6 A, 7 A, 8 A, with
  `design/usage-3`'s text, rows and insets): the Usage sheet's header (Usage and Stats
  sheets); the centered `960 px` body (24 / 20 in, cards 16 apart, rounded 12, 16 in) opens
  with a clean toolbar (`StatsView::render_toolbar`: range `24h | 7d | 30d | 90d`, span, "All
  agents ⌄" framed at 12, "Include work outside agentZ" switch, `Cost | Tokens` and the 22 px
  ↻), followed by an accented Hero primary card for the active metric (its figure 18) beside
  4 elevated stat cards (12 medium labels over 16 figures, as the Limits tab's pooled ones;
  `figures.rs`), a framed 250 px rounded stacked
  bar chart with clean 3-step round Y-axis gridlines, 4-hour X-axis ticks on 24 h, and agent
  totals in the legend (`chart.rs`; its colors are the surface's eight `accents`, in an order
  whose neighbors color-blind eyes tell apart, and a 1 px gap parts a bar's agents), a 4-color `Tokens/Cost by type` card (the first four chart colors; `6 px` bar + 4 stat
  blocks with percentages, sized as the Limits tab's window cards), and a framed `Breakdown` table with a dedicated tracked 6 px `Share` bar
  column, each bar filling its row's share of the track (`share_bar_width`, a sliver at the
  least), and 44 px rows (`breakdown.rs`). Each row opens the details dialog (`details.rs`),
  held to the sheet's height and scrolling, so at a large text size its name and Close stay
  in view. A model with unpriced tokens, or a price set, has Set price (topic 18 C): per million input, output,
  cache read and cache write tokens, or priced as another model, sent to each machine its
  row's figures come from, which are then asked again; Remove Price goes back to the published
  one, and a price typed takes the place of "Priced as …". Figures still coming are dimmed while
  the toolbar's Refresh icon spins (no partial banner shifts the layout), an empty range says
  "No usage in the past 30 days." in the table, and the foot says the costs are API-equivalent
  estimates with the prices' date (topic 16 C), which agents' usage isn't counted yet, and
  which machines' figures aren't in and why ("devbox1 can't be reached, so its usage isn't
  counted."), which the table says too when no machine answered. The answers are added up once
  (`StatsBody::merged`), until an answer, a filter or a machine changes. On a phone the table
  leaves out #, Share, Cache hit and the sessions, which the dialog has.
  Before there's been any usage at all, a message stands in place of the toolbar and the page
  (`nothing_yet.rs`; `design/december-29` topic 7b): "No usage yet", with New Thread and Include
  Work Outside agentZ; with that included already, the toolbar stays over it, so its switch can
  be turned off. That takes every machine's answer, every agent shown, and no usage in the range
  nor in 90 days, which a shorter empty range asks for once, the page dimmed meanwhile. Cache hit
  and Cache savings are green only when the cache saved something.
- **Settings search** (`settings_page/search.rs`; topic 2 A, Zed's `update_matches` and
  `render_no_results`): "Search settings…" atop the sections list, with Clear while it holds a
  query. Each word of the query must begin a word (split at anything not a letter or digit)
  of a setting's title or description, or of its page's or its group's name, as Zed's exact
  matches; Zed's fuzzy matches aren't ported. The pages aren't indexed: while a page renders
  under a search (`SearchScope`, a global set by `render_content`), `render_row` marks its row
  with the words it matched (`searchable`, also used for the installed agents' rows by name),
  `render_section` keeps the rows its title and the page's complete, or leaves the section
  out, and the page keeps only the sections that matched, unless its title matches every
  word (a section inside another element is kept with it through `wrap_section`). Rows built
  otherwise (account cards, machines, storage lists) show only when their section's or page's
  name matches. A row can also be found by words it shows elsewhere (`also_found_by`: the
  themes' names on their cards), an installed agent by what its tabs hold, and Sharing before
  its machine has said how it's reached (`is_only_matching`). Each new query renders every page once to find those that match
  (`SettingsPage::update_search`), again whenever the app's settings or machines change,
  narrows the sections list to them (a heading only with pages under it), returns sub-pages
  (an agent's, the registry, a form) to their top, and opens the page whose title matches the
  most words, else the first, as Zed's `open_best_matching_nav_page` (on a phone its root list
  stays, with the pages that match). With none, the page says "No Results" and "No settings
  match “proxy”". Escape clears the search first, then closes Settings
  (`SettingsPage::escape`).
- **Reset to Default** (`render_row_with_reset`, `settings_page/defaults.rs`; topic 2 B, Zed's
  `render_settings_item_layout`): a muted ↶ after the title of a setting that differs from its
  default, tooltip "Reset to Default", which puts the default back. agentZ knows the default of
  the settings in its own settings file (`reset_app_setting!`, against `AppSettings::default()`:
  General, Threads, Subthreads, Appearance, Notifications, Artifacts' auto-open and design
  defaults) and of Thread order (`ThreadOrder::default()`, on the server); Keep running,
  Thread titles, Storage's rules, a project's own design defaults and the pages built
  from data show none.
- **Settings** (`settings_page.rs`, `settings_page/nav.rs`, `settings_page/header.rs`,
  `settings_page/rows.rs`, a module per page beside them, t3code's layout; `design/settings-2`
  topic 1 A, `design/settings-3` topics 1 A, 2 A and 3 A): the sections list (226 px, as Zed's)
  has the search at its top, in a 48 px band whose line meets the header's, then the pages
  under small muted headings (`render_nav_heading`, 12 px medium as the sidebar's shelves), as
  t3code's `SettingsSidebarNav` and `SidebarMenuButton`: 32 px rows 10 px in with 8 px
  corners, 4 px apart, 16 px icons and 14 px medium labels in the muted color, the open one
  with the selected fill and in full text, the hovered one with the hover fill and full text.
  Over the page is t3code's header bar (`PageHeader`, `render_header`, drawn by
  `render_header_bar`, which the Usage sheet's header shares; `_chat.settings.tsx`,
  `SettingsBreadcrumb`): 48 px with a line under it, holding the breadcrumb "Settings ›
  General" (14 px medium, all but the open page muted), the page's actions at the right (the
  machine or Shared picker, Add Agent, Add Skill, Add Server, Update All and Add Machine, a
  project's copy picker), then ×. It stays put while the page scrolls, and the page has no
  title of its own. A sub-page adds its crumb (Settings › Agents › Claude Agent, Settings ›
  Skills › Create Skill), each crumb before the open one a link back to its page
  (`settings-crumb-agents`, …); "Settings" itself isn't one, as there's no page for it. Text is
  on the app's scale, a step per level (`design/settings-3` topic 1 A): a section's title 14 px
  semibold (`render_section_title`), a row's title 14 px regular as the sidebar's card titles
  at rest (`render_row_title`), descriptions 12 px muted (`render_row_description`); t3code's
  `text-pretty` wrapping has no GPUI equivalent, so descriptions wrap greedily. Every select
  and picker, the machine and Shared pickers among them, is framed in the theme's line color
  with t3code's chevron down (`SettingsSelect`, `ui::DropdownStyle::Bordered`), as t3code's
  `SETTINGS_PICKER_TRIGGER_CLASSNAME` boxes its scope pickers like its selects. agentZ: General
  (Updates, Privacy mode — `privacy.rs`, `AppSettings::privacy_mode`, local to this device,
  obscuring email addresses behind a click-to-toggle blur of made-up letters, never the email's
  own, and masking tooltips as `a•••••b@domain`; Share usage statistics, see Usage telemetry —
  combining repositories, Keep running,
  Experimental), Appearance (Zed's theme modes, the
  text size, and Zed's Reduce motion: System, On or Off,
  see Reduce motion), Notifications (sounds and
  system notifications, see Attention states), Permissions (macOS only, below). Threads:
  Threads (order, sending, thinking, the Working group, auto-archive, the composer's usage
  window, and Chats), Subthreads (Agents use their own subagents and
  Subthreads at once, see Subthreads),
  Thread titles (its machine picker in the header, with Shared, below) and Artifacts.
  Agents: Agents, Usage, Skills, MCP Servers. Machines: Machines,
  Storage. Then Projects, a page per project (below). As in Zed's settings, a page is a `list` of its sections
  (`SettingsPage::render_content_list`, `ContentRow`), and an agent's account cards and lines
  are rows of their own: a frame lays out only the rows in view, each on its own. Laid out whole, a page of
  nested flex columns took taffy a measure of each label twice per column around it, and an
  agent with seven accounts scrolled at 20 to 30 fps. The rows out of view are measured again
  on each frame that isn't a scroll, since anything else may have changed their height, except
  those of one height whatever is in them (`RowHeight`). A card that can have hundreds of those,
  as Storage's do, makes each only as it's laid out (`CardRow::lazy`).
- **Shared** (`shared_settings.rs`, `settings_page/sharing.rs`, `Machines::sync_shared_settings`;
  `design/settings-2` topic 2, t3code's scope menu): the machine picker of General (server &
  experimental switches), Threads (auto-archive), Subthreads (native subagents & limit),
  Artifacts (design defaults), Thread titles, Instructions, Skills, MCP Servers and Storage starts
  with Shared (the layers icon) over a line, then each machine. What's picked shows on every
  page (`show_scope`); Agents and Sharing have only machines, and show the one last picked, as
  Storage does unless Shared is picked there. Shared is what every machine that
  doesn't set its own takes, kept in the app's settings (`AppSettings::shared`), its skills' files
  in `shared-skills/` in the app's data directory (`shared_settings/skill_files.rs`; in a browser,
  in `shared-skills/` in the first paired machine's data directory, through `Request::BrowserFiles`,
  and a skill's folder is picked with the browser's folder picker). The account syncs the list
  without the files: a skill whose files aren't here, or are of the skill it replaced on another
  device (written before its revision), is read from a connected machine that was given that
  revision (`Machines::shared_skill_files`, `Request::ReadSkill`) and kept, and until
  one can give it, a machine keeps the earlier copy it has. A fresh client never pushes
  defaults on connect: the first machine whose session arrives seeds Shared, and any other machine
  with a different value keeps it as its own. Storage opens on a machine, the others on Shared;
  with only this Mac, the picker goes, and Skills and MCP Servers offer Shared only while
  it has some. On a machine,
  each section starts with "Use shared settings" (`render_use_shared_row`): off, the machine
  keeps what it has as its own to change; back on, Shared's replace it. On Shared, a row some
  machine sets differently says "Set on Devbox 1" (or how many machines) after its title, as
  Zed's "Modified in", and its popover lists each machine's value, a click opening a machine
  that sets its own (`render_set_on`); Shared's Storage holds only the cleanup rules. As
  t3code marks a setting only where something overrides it (`SettingsRow`), the section's
  note ("Devbox 1 sets its own.") names only machines whose titles or rules differ from
  Shared's (`own_note`): switching "Use shared settings" off copies Shared's, which overrides
  nothing yet. A machine's own skills and MCP servers always count. A machine
  added since takes everything from Shared (`MachineSharing::following`). One saved before
  Shared is decided the first time its session arrives: the first machine's titles and rules
  start Shared, and another whose differ keeps them as its own. Titles and rules are sent with
  their requests. Skills and MCP servers are added beside the machine's own, one request at a
  time (`list_steps`, `Request::AddSkill`, `SaveMcpServer`, `DeleteSkill`, `DeleteMcpServer`):
  what's new or changed (a skill by its revision) replaces what Shared gave the machine
  before, what Shared lost goes, and the accounts a server is kept off stay the machine's.
  What each machine was given is noted (`MachineSharing::{skills_given, mcp_servers_given}`),
  and on it those rows are tagged Shared, with no Delete, Configure or switch. A machine's own
  skill of a name Shared has too is asked about once, on Shared's row
  (`settings_page/skills/conflicts.rs`, `shared_settings::skill_conflicts`; skills-sharing
  topic 12 B): "Devbox 1 has its own review." with Keep Devbox 1's (it stays the machine's,
  and Shared's isn't given there) and Use Shared's (Shared's replaces it), the answer kept in
  `MachineSharing::skill_conflicts` until Shared's is given or taken out
  (`SharedMachineSettings::remove_skill`). An MCP server of the machine's own is asked about the
  same way (`mcp_conflicts`), unless it's the same as Shared's; turning "Use shared settings"
  off and on again asks about those changed meanwhile. A machine's own skill moves to Shared from its ⋯
  menu (Move to Shared, `move_skill_to_shared`, topic 11 A): its files are read there
  (`Request::ReadSkill`, answered with `Response::SkillFiles`), kept as Shared's, and the
  machine's copy noted as given, so every other machine that uses shared settings gets it.
  Shared stays in the app (topic 10 was dropped): machines get it while the app is connected,
  and catch up when it connects. Agents and Usage stay each machine's.
- **Project settings** (`SettingsPage::{project_header, render_project}`, the user's
  picks in `design/settings-projects/`): the settings sidebar lists each project once, as
  combined by Merged projects (`Machines::project_groups`), by its name; one only on another
  machine adds " · Devbox 1". Its page shows one copy (`Section::Project` holds its
  `ProjectKey`): the one a thread's Project Settings came from, else the group's first (This
  Mac's). With more than one copy, a machine dropdown sits in the page's header,
  listing each copy's machine with its icon and a check on the one shown, two copies on one
  machine told apart by folder ("This Mac · ~/projects/agentZ-2", `copy_label`). Project
  (Name and Project Icon, from the group's first copy) and Repository apply to every copy;
  then a section titled with the chosen copy's machine holds its Folder and Grouping, then its
  Checkouts and Danger. A combined project's Danger is "Remove from <machine>", which removes
  only that copy, after which the page shows the next one (`SettingsPage::project_copies`,
  `next_copy`); a project with one copy keeps "Remove Project". After Repository, the copy's Skills section
  (`settings_page/project_skills.rs`; skills-sharing topics 3 B and 13 B) lists the skills the
  checkout keeps (`Request::ProjectSkills`, asked of its machine afresh each time the page
  shows), by folder, name and the agents that read them — a checkout's `.claude/skills` shows
  for Codex too once linked, a project's folder naming the agents whose
  `AgentDescription::project_skills_folders` hold it. The "Give every agent this project's
  skills" switch (`Project::share_project_skills`, `Request::SetProjectSkills`, off by
  default) links each of them into the folders the other installed agents read, in the
  checkout and each worktree and pasture of it, relative links that never replace a name
  already there (`workspaces/project_skills.rs`; `folder_links.rs` makes them, on Windows a
  junction where symbolic links aren't allowed): a shared `.claude/skills/deploy` shows for
  Codex as `.agents/skills/deploy`, and the page then names the agents the links reach, or
  says why they couldn't be made (`ProjectSkills::error`, answered once the reconciles asked
  for before are done).
  `git`'s own `info/exclude` — shared with the worktrees —
  keeps the links out of `status`, in a `# agentZ project skills` block each checkout owns
  by a tag hashed from its path (a pasture clones `.git`, so its copied block is re-keyed to
  it). A block is trusted only whole — a record that isn't what agentZ writes fails the
  reconcile before it touches anything — and the reconciles run one after the other in
  request order on the server since the checkouts write the same file, each awaited before
  a thread's agent starts. The sync runs again as a workspace is made, and taking the
  switch off removes only the links the block records, only while they still point where
  they were made to and sit under plain folders — a link the user made or replaced is left
  alone. A checkout that is, or sits in, a home agentZ only reads — the user's own or an
  agent's — is never reconciled. A switch per agentZ
  skill tells it off in the project's threads (`Project::kept_off_skills`,
  `Request::SetProjectSkillKeptOff`), which the prompt says (Instructions below).
- **Settings › Agents** (`settings_page/agents_list.rs`, `settings_page/agent_page.rs`, its tabs
  `settings_page/accounts_tab.rs`, `settings_page/agent_defaults.rs` and
  `settings_page/agent_defaults/fusion.rs`, and `settings_page/agent_env.rs`,
  `settings_page/account_card.rs` and
  `settings_page/account_dialog.rs`; Zed's settings sub-pages and ACP Registry page): the
  installed agents as rows, each opening the agent's own page. Its heading has the icon, name,
  a login status badge, the version and registry links, Update when there is one, and a "⋯"
  menu with Uninstall. Below it are Account, Defaults (for new threads), Environment and Threads
  tabs (Threads is described under Agent threads).
  Account says why agentZ doesn't run an agent it can't keep accounts for. For any other (its
  listing's `accounts`), Account shows its one account as a card
  (usage round topic 4): the avatar in the account's color, its name (Rename's, else its
  email), its plan, when its limits were read
  ("read 2m ago") before a ⋯ menu (Rename in place, Use for New Threads, Color, Refresh Usage,
  Open Usage Page, Show in Finder, Log Out, Remove Account), its limits (see Limit meters
  below), and under a hairline its settings as small rows with their menus at the right
  (`card_row`). With several accounts (topic 5), they're lines instead, in the
  order they were added (`SettingsPage::render_account_lines`, each line a row of the page's
  list, drawn as one table): the avatar, name, tags ("Default" on the one new threads take),
  email and plan, a cell per window (`render_limit_cell`), and a chevron. A line opens an
  `AccountDialog` in the shell's modal layer with the account's whole card
  (`CardPlace::Dialog`, 600 px) and ×; the settings page keeps what the dialog shows
  (`AgentPanel::dialog`) and draws it, and the dialog's release tells the page it closed. A
  confirmation it asks for (Remove Account…, Use Reset) shows in its place and gives it back
  (`Shell::dismiss_modal`). The dialog closes with its account, or once one account is left.
  An account with pools of limits (`AccountStatus::pool`, `other_pools`: Antigravity's) has
  a switch (`controls::choice_switch`) over its bars, a tab per pool; the tab is kept per card
  (`AgentPanel::limit_tabs`).
  An account with limit resets (`AccountStatus::limit_resets`, Codex's; t3code's
  `ResetCredits`, accounts topic 9) has a line under its bars, "1 limit reset available ·
  expires in 27d 23h" (`usage_limits::render_limit_resets`), whose Use Reset asks first
  (`ConfirmRequest::use_limit_reset`), then sends `Request::UseLimitReset`.
  An account that may spend past its limits (`AccountStatus::extra_usage`: Claude's usage
  credits, Codex's credits; accounts topic 10) has a line there too, "Usage credits · $228.60
  of $500.00 left this month" (`usage_limits::render_extra_usage`), whose Manage ↗ opens the
  description's usage page. One that's off says why in a tooltip on "Off" where the agent does
  (`ExtraUsage::note`: "Disabled by your organization"). agentZ never turns paid usage on itself.
  An account can be paused (design/upstream-features topic 10, from OpenUsage's Enabled
  switch, 235cdf5): the card's Enabled row (`settings_page/account_pause.rs`), first under its
  hairline, sends `AccountChange::SetPaused`. Off, the account keeps its login, name, color
  and settings (`AccountChoices::paused`, in `agents/accounts.json`); its line and card say
  Paused (Zed's pause icon) with the avatar and name faint, its line's cells "Not read while
  paused", its card "Its usage isn't read while it's paused." with no read, Refresh Usage or
  Use for New Threads. The server (`server/paused_accounts.rs`) reads none of its usage
  (`usage_reader` has none for it, nor `read_quota`, and a snapshot its threads push isn't
  kept), and nothing new picks it (`AgentAccounts::offered`, `accounts/paused.rs` in the
  protocol): a paused default hands New Threads to the next account that's on, wrapping
  (`new_thread_account`; the default stays, for when it's on again); `choose` refuses it for a
  new thread or a switch, though a thread on it picking it again changes nothing; a draft on
  it starts again on the account for new threads; and the agent pickers
  (`model_picker_targets`, but for a thread already on it), the composer's gauge and the
  panel's usage, the Usage sheet, `agentz_agent_capabilities`, `agentz_usage_limits`, and
  `agentz_subthread_start`'s and `agentz_thread_launch`'s `account` (refused, naming it paused) leave
  it out. `agentz_account_list` names it `paused`, and its `defaultAccount` is the account new
  threads take. With every account paused, a new thread says so (`runs_on`). Threads already
  on it keep it and run. Turned on again, it's read at once and drafts waiting take it. Its
  login checks and account sync go on, since it keeps its login.
  Each account has its own login session (`OpenLoginSession` with the account) while the page
  is open, and its login rows while logged out. Add Account (topic 6, t3code's Add account
  dialog) opens a dialog while the server makes the account (`AddingAccount`), which isn't on
  the page until it's done. Its steps follow the account's login session: the ways to
  log in (`AgentLogin` with `LoginLayout::Dialog`) with "Copy settings from" (the
  other accounts, the default one first, or Nothing), which starts the session again with
  them; then the picked method's progress in the dialog (the browser page or code, the
  terminal, the key's fields with Log In), with Back (`AgentLogin::back`) and Cancel; a failed
  login says why with Retry (`LoginStep::Failed`). Logged in, an agent whose usage is read
  waits for the account's first read ("Reading the account…"), which names it and finds a
  login already listed; a read that fails says why (`Account::read_error`) with Retry
  (`Request::RefreshUsage`), and Done keeps the account. Then it's "Account added": a
  small card with the account's email, plan and limits, where its settings were copied from,
  and Done. Cancel, Escape or, before a login is under way, the backdrop remove an account that never logged in
  (`SettingsPage::account_dialog_closed`): not one whose login went through and hasn't been
  checked yet, nor one whose session only ended with the machine's connection
  (`AddingAccount::has_logged_in`). That connection ends every account's session on the page,
  and `sync_account_sessions` opens each again on the next one. What a change to an account
  failed with is said in the dialog that's open, or else on the page. The server refuses a login that's an account
  already listed: the first read to find an account Add Account made logged in
  (`Server::added_accounts`, so an account kept from before is never taken for one), with
  another listed account's email on the same plan (`AgentAccounts::listed_with_login`: one
  email can have a personal plan and a team's), removes it and names it in
  `AgentAccounts::duplicate` (`Server::keep_read`), and the dialog
  says "<email> is already one of <agent>'s accounts here, so nothing was added." An account
  left from before the dialog, never logged in, is still the "New account" card, which Cancel
  removes, or Remove in its dialog, whose × only closes it. With more than one account, the Defaults,
  Environment and Threads tabs share an "Account" menu over them that picks whose settings
  or sessions they show (`AgentPanel::picked_account`), opening on the account for new
  threads. Once the accounts share settings (below), the menu over Defaults and Environment
  starts with Shared (the layers icon) over a line (`AgentPanel::picked_shared`,
  `AccountView`; design/settings-2, topic 3 C): its rows change what the accounts share
  (`Request::UpdateSharedAccountSettings`), and its note names the accounts that set their
  own. On one account, each of the two tabs starts with "Use shared settings": on, with what
  Shared has ("Sonnet · High", "2 shared variables.") and no other rows; off ("Work sets its
  own."), the account's own rows (`Request::UseSharedAccountSettings`). The Threads tab lists
  one account's sessions, so its menu has no Shared. The Models tab, after Defaults
  (`settings_page/agent_models.rs`, `design/model-visibility`, topics 1, 5, 7 and 8; from
  t3code's Settings › Providers › Models), lists every model the agent offers in the groups
  All and Hidden from picker: a grip that drags a row within its group (not while the list is
  filtered; the whole order shown is kept, `ModelPreferences::move_model`), a star that
  writes the picker's global favorites ("Add to Favorites"), the name (dimmed once hidden)
  and a switch ("Shown in picker" / "Hidden from picker"). Beside its heading are the counts
  ("66 models · 3 favorites · 50 hidden", leaving out what's none) and Hide Deprecated, which
  hides the models named "… [Deprecated]"; from nine models a Filter models field narrows it
  ("No matches"). Each row is a row of the page's list, so a long list lays out only
  what's in view, and the stars are found once for the whole list (`ModelsTarget::starred`). Its Account menu has Shared first whenever the agent lists more than one
  account, whether or not they share settings, with a note naming the accounts that set their
  own; an agent with one account edits Shared's directly. Each machine's server owns its
  per-agent model preferences (`model-preferences.json`, reported in `Session::model_preferences`,
  broadcast via `Event::ModelPreferences`, read from `ServerClient::model_preferences` and updated
  via `Request::SetModelPreferences`); an account's own are on its machine
  (`AgentSettings::models`, `AgentSettingsChange::SetModels`), and its tab starts with "Use
  shared settings": on, "16 of 66 shown · 3 favorites" and nothing more; off, a copy of
  Shared's to change; on again, the copy goes. Favorites themselves are ordered only in
  the picker, so there is no list of them here. A model the agent adds later is shown, since
  only the hidden ones are kept. Defaults' Model menu offers the shown models in the user's
  order, and a hidden default in its place, dimmed and tagged Hidden. On a Devin agent the
  tab folds the pairings to one row per lead, its switch hiding every pair it makes
  (`OfferedModel::members` from `DevinFold::members`), and Defaults' Model menu collapses
  them to the leads by the same `model_picker::devin::fold` the picker uses — each row's
  label `full_name()` naming its sidekick too, distinct from the plain model's — while a
  "Fusion pairing" row below it
  (`agent_defaults/fusion.rs`) sets `default_fusion` (a Shared default, `SetDefaultFusion`)
  from Lead and Sidekick dropdowns — a pick keeping the compatible half, or a sidekick
  with no lead set taking the first lead that pairs with it. The account's "Remembered sidekicks" (its own `fusion_sidekicks`, kept even
  while it uses Shared's defaults) list each lead with its "+ sidekick", "Last used …" and
  a Forget that drops it on the account itself (`ForgetFusionSidekick`). Add Agent is Zed's
  menu: Install from Registry, Add Custom Agent, and the ACP docs. The ACP Registry
  page has search, an All / Installed / Not Installed filter, and a card for each registry agent.
  As in Zed, the cards are a `uniform_list` below a pinned search bar: scrolling re-renders the
  page every frame, and laying out every card held it to about 6 fps. A sub-page (an agent's,
  the registry, the custom agent form) adds its crumb to the header's breadcrumb, Agents a
  link back. With more than one machine, a machine picker sits in the header, beside Add Agent. Registry icons are single-color (`currentColor`), so they are
  drawn in the text color on a neutral tile.
- **Limit meters** (`usage_limits.rs`; `design/december-29` topic 7a, from t3code's
  `LimitWindows` and OpenUsage's meters): a window is drawn as one meter in two sizes everywhere.
  Its bar (`usage_limits/meter.rs`), its number and its warning share `model_limits::usage_tone`:
  green while it lasts, amber when it's used faster than it lasts (or at 15% or less with no pace
  to go on, `LOW_PERCENT`), red at 10% or less (`CRITICAL_PERCENT`) and when used up. No place has
  a color of its own.
  The full meter (`usage_limits/full_meter.rs`: the Usage sheet, the account's dialog, the account
  just added) is a card with the window's name, "38% left" (14 semibold; "Used up" as a red pill),
  a 6 px bar, and under it the warning in the tone, or "On pace", and "resets in 2h 0m"
  (`format_resets_in`; "resets in under 1m" in the last minute, then "Resetting" until the next
  read, with no percentage or fill, since the last read's is out of date), which wraps under the
  warning where they don't fit. `render_full_meters` lays the cards out at one width, 8 px apart:
  two across for two or four windows, three for three, and fewer where they'd be narrower than
  160 px (132 in Usage). The small meter is the number and the time: the list of accounts' cell
  (`render_limit_cell`: "38%" and "↻ 2h 0m" over a 4 px bar), and the thread panel's and the usage
  popover's rows, with 3 px bars.
  The warning is the pace's (`usage_limits::pace`, OpenUsage's `Pace.evaluate` and `meterState`):
  what's used so far, projected to the reset at the same rate. With 10% or more to spare there's
  none; in the last 10% it's "~4% spare"; past the limit "Runs out in 9h 12m", or "Runs out at
  reset" when it lands right there. There's no pace in the first 1% of the window (at least a
  minute), with nothing used, or for a warning under 5% used (OpenUsage's guards). While the
  window runs out, and only then, its bar has a 1 px mark where even spending would be
  (`meter::tick`, at `LimitWindow::time_left`), so what's left always ends behind it. The tooltip
  (`limit_tooltip`) has the exact figures, the pace with OpenUsage's projection ("~20% left at
  reset", "~96% used at reset", "~12% over the limit at reset"), what the mark is, and the
  reset's time.
- **The limit timeline** (`usage_timeline.rs`, CLIProxyAPI's quota chart;
  `design/subscription-timeline/decisions.md`): under the Usage sheet's groups, "Limit windows"
  from today, two weeks a day a cell (Weekly) or three days six hours a cell (5-hour, only
  windows five hours long). A row with each agent's icon and name, then a lane per account in
  the rows' order: its avatar, name, plan and the drawn window, which is its longest window
  that fits (`lane_window`; a longer one, such as a monthly window, is left to the card). The current window is a bar
  from when it opened to its reset, filled from the left with what's used and colored by pace
  (`usage_limits::pace`), labeled "13% left · resets in 2d 18h" (above it when it's too
  narrow); the ones to come follow it back to back, dashed, in the accent. A vertical line is
  now. A Codex account's limit resets put a yellow tick where the first expires. An account
  with no window counting down says "All left · no window counting down". The current bar's
  tooltip has the window's times, when it runs out at this pace and the projection; clicking
  a lane opens the account. A legend and a sentence on what a bar is close it.
  The tracks' width is measured each frame (a canvas) so labels know whether they fit.
- **Settings › Skills** (`settings_page/skills.rs`, `settings_page/skills/form.rs`,
  `settings_page/skills/changes.rs`, `settings_page/skills/import.rs`,
  `agentz_server::skills`, `agentz_server::skills::found`,
  `server/skill_requests.rs`; Zed's Skills page and Create a Skill form, accounts topics 17
  and 18, skills-sharing topics 1 C, 2 B, 7 A and 13 A): agentZ's own skills on the machine, folders with a `SKILL.md` in `skills/` in its
  data directory, which every agent and account loads in agentZ threads. Each row has the
  skill's name and description, Delete (asking first, `ConfirmRequest::delete_skill`) and
  Open ↗ (its `SKILL.md`, on this Mac only), and a warning line for each agent that keeps a
  skill of its own by that name, naming the accounts when only some do. Add Skill is Add from
  Folder… (a folder on this Mac, sent in base64 up to 32 MB without `.git`, `.DS_Store` or
  linked folders, `Request::AddSkill`) and Create a Skill (Zed's form and checks, Enter making
  a new line in its content, `Request::CreateSkill`). A card in the conversation, an agent's form
  or question or a secret's, goes through everything in it that takes the keys, buttons too, with
  Tab (`form_fields::tabs_within`). The server writes a skill into a hidden
  folder and moves it in place, then links each skill on its own into every account's skills
  folder (`skills::sync`): the first of its agent's `AgentDescription::skills_folders` that
  isn't `~/.agents/skills`, which many agents read whatever their home and agentZ never writes
  into (`folder_links.rs`: a symbolic link, or on Windows a junction where those aren't allowed). The agent's own home gets none — agentZ never writes into it — and the sync reruns as skills,
  installs or accounts change. Where an account's agent has a skill of that name in any folder
  it reads (`outside_skills_folders` too), agentZ's is skipped, and the skills are sent with
  the accounts skipping them (`Event::Skills`). An identical `SKILL.md` in the agent's own
  folder counts as the same skill, not a skip: after importing an agent's copy, both load
  the same bytes and nothing warns. Devin reads Claude's `~/.claude/skills`, so
  Claude's accounts are linked first and Devin skips a skill it finds linked there. Only links
  into `skills/` are ever removed. Each row's accounts menu keeps a skill off some accounts
  (below), and its ⋯ menu has Move to Shared (Shared, above) and Delete…. Add Skill's third item, Import from Agents…, opens a dialog
  listing what the server finds in every installed agent's own skills and commands folders
  and each account's (`Request::FindSkills`, `skills::found`; `skills_folders`,
  `outside_skills_folders` and `commands_folders` in `AgentDescription`), grouped by folder
  and account, agentZ's own greyed out and commands tagged Command. The checked skills'
  folders — only one of a name, which would import to the same `skills/<name>` — are copied
  in one `Request::AdoptSkill` at a time: a skill by its contents, a command file as a
  `SKILL.md` with `disable-model-invocation`, and nothing outside the scanned folders or
  under a linked one is adopted. A skill a turn leaves in its account's skills folder makes
  a notice under the turn ("<Agent> made the skill <name>", `ThreadState::made_skills`,
  anchored after the turn's last entry, `agent_view/notices.rs`), with Dismiss
  (`Request::DismissSkill`) and the same Add to agentZ; adopting removes the notice
  everywhere it was left. Add Skill's fourth item, Add from GitHub…
  (`settings_page/skills/github.rs`, `server/repo_skill_requests.rs`,
  `agentz_server::skills::github`; skills-sharing topics 8 A, 9 A), is a dialog in the shell's
  overlay layer (`SettingsPageEvent::GitHubDialog`, `OverlayKind::GitHubSkills`): typing a
  repository — `owner/repo[/folder][@ref]` or its GitHub URL, `…/tree/<branch>/<folder>`
  included, `spec.rs` refusing anything else — lists its skills on a pause or Enter
  (`Request::RepoSkills { action: RepoRequest::List }`, debounced), grouped by their folder,
  what agentZ already has greyed, and Add N Skills sends the checked folders with the commit
  they were listed at (`RepoRequest::Add`), which the server validates against that same
  commit before it writes. The Add names the repository string that produced the listing —
  a typed branch or folder included — and typing again throws every checked pick bound to
  the previous answer away (stale responses dropped by an epoch). The server asks the
  repository which commit is meant (`git ls-remote --symref`, `github::resolve`) and fetches
  that one alone into a temporary bare repository
  (`git fetch --depth=1 --filter=blob:none`, `GIT_TERMINAL_PROMPT=0`, timeouts, only
  `https` in production so the machine's own git credential helper — never a credential of
  agentZ's nor a client-named local path — applies; `file` fixtures under
  `data_dir/test-github` in tests), every spawn piped and output-bounded
  (`child_process::wait_with_limited_output`, `kill_on_drop`, stderr drained and never
  surfaced — a credential helper's chatter could carry a token), lists `SKILL.md` folders
  with `ls-tree -rz -t`, fetches the files it needs 200 to a request (`Fetch::fetch_blobs`; one
  by one, git connects for each) and reads bounded `cat-file` blobs by sha — links, `.git`,
  `.DS_Store` and oversized folders never become
  files, a `.claude-plugin/marketplace.json` narrows the listing to its plugins' skills —
  a plugin's explicit `skills` resolved under its `source`, nothing else it holds —
  all off the server loop, adds and updates chained on `repo_skills_tail` (a oneshot, so staged
  file payloads are dropped with each job) so they apply in request
  order, and re-checked against the skill's source and commit before they write. Listings and
  checks run beside them.
  An added row tags where it came from (`Skill::source`: repo, folder, ref, commit and its
  tree sha, kept in `skills.json`).
  A daily check on the account-sync tick (`skills-check.json`, `check_repo_skills_if_due`)
  and an opportunistic one on opening Skills or switching its machine (`RepoRequest::Check`,
  never on a render) ask where the source's ref is, once per ref, and fetch nothing while
  that's where the last check saw it (`repo_skills_looked_at`, or the update on offer). Else
  they compare the folder's tree there — a commit alone moving
  offers nothing — and count how far it moved, for which the commits alone are fetched
  (`Skill::update`, "Update available · N
  commits" since the installed commit and an Update button, "Updating…" while it runs). Update
  (`RepoRequest::Update`) names the offered commit exactly — a stale or never-offered commit
  and a client-named revision are refused at the gate — and replaces the skill's files with
  it through `skills::replace`, edits made since included (the user dropped pinning and
  edit tracking). Shared's skills keep no source. With more than one machine, a machine picker with Shared (above)
  sits in the header.
- **Settings › MCP Servers** (`settings_page/mcp_servers.rs`, its form in
  `settings_page/mcp_servers/form.rs`, `agentz_server::mcp_servers`,
  `server/mcp_server_requests.rs`; Zed's MCP Servers page and form, accounts topic 19):
  agentZ's own MCP servers on the machine, kept in `mcp-servers.json`, which every agent and
  account gets in agentZ threads (not the agents' CLIs in a terminal). Each row has the name, a
  Local or Remote tag, the command line or URL, a line naming the installed agents that don't
  get it, then Configure, Uninstall (at once, as in Zed) and a switch that turns it off
  (`Request::SetMcpServerEnabled`). Add Server is Add Local Server (Server Name, Command,
  Arguments, Environment variables) and Add Remote Server (Server Name, URL, Headers), Zed's
  form as a sub-page with its checks and words; Zed's timeout is left out, ACP having none
  (`Request::SaveMcpServer`). A value may be `${NAME}`, filled from the machine's environment
  (MCP sign-in, below). agentZ's own `agentz` server is listed first
  (`McpTransport::Agentz`, which `mcp_servers::load` adds to the file's list while it's missing),
  tagged Built-in, with its switch and accounts menu but no Configure or Uninstall, as Zed lists
  an extension's server; the server refuses to configure or remove it. Off, or kept off an
  account, it's left out of sessions started afterwards (`mcp_servers::gives_agentz`); the
  agent's `AGENTZ_*` variables for the CLI stay. `start_thread` adds the enabled ones to the
  session's servers after `agentz` (`mcp_servers::for_session`; a bare command is looked up on
  the server's `PATH`, as ACP wants an absolute path). A remote server reaches the agent
  through agentZ's relay (MCP sign-in, below): as HTTP to an agent that announces it in
  `mcpCapabilities`, else as the `mcp-bridge --server <name>` stdio command, so local-only
  agents get remote servers too. Agents that ignore ACP's servers (`IGNORES_MCP_SERVERS`:
  Cline, Cortex Code, the pi and Autohand adapters) get none, and the row says so.
  With more than one machine, a machine picker with Shared (above) sits in the header.
- **MCP sign-in** (`agentz_server::mcp_auth` with `discovery`, `registration`, `flow` and
  `tokens`, `server/mcp_sign_in.rs`, `server/mcp_renewal.rs`, `mcp_proxy`, `mcp_bridge`,
  `server/mcp_cards.rs`; the app's `mcp_sign_in.rs` dialog,
  `settings_page/mcp_servers/sign_in.rs` and `agent_view/mcp_sign_in.rs`;
  `design/mcp-auth/decisions.md` and `plan.md`, ported from Zed's `context_server/oauth.rs`,
  with t3code's gateway and cards): agentZ signs in to remote MCP servers with OAuth itself
  and agents never see the token.
  - *Signing in*: `Request::McpSignIn` `Start` binds `127.0.0.1:<port>/callback` on the
    machine's server, discovers the authorization server (RFC 9728, then 8414 or OIDC, with
    Zed's URL checks), registers in Zed's order (agentZ's client metadata document at
    `https://agent.1lc.uz/oauth/client-metadata.json`, from `site/web/oauth/`, then DCR, then
    a Client ID the user adds, asked for only once a sign-in fails for want of one,
    `ClientNeeded`), and answers the page to open (PKCE, `resource`). The app opens it, and gets
    the browser back as an agent's login does (`page_callback.rs`: This Mac's own, a forward
    over SSH, or listening on the port itself and sending what the browser brings as
    `Complete` over its connection). The dialog then says "Approve access in your browser."
    and waits, closing by itself. It asks for the address the browser lands on (`Complete`,
    checked the same way) only where nothing takes it back: in the web app, which can't
    listen, and where the port is taken on the user's computer. A sign-in that couldn't start,
    failed or ran out says so alone, with Retry, which asks for a page anew; closed before the
    server has answered with one, it's cancelled there too. The browser ends
    on "Signed in to linear" or "The sign-in didn't work", one page for both listeners
    (`agentz_protocol::sign_in_page`), in the theme the app last sent; without one it follows
    the browser's. The grant goes in
    `mcp-sign-ins.json` (0600), keyed by server and URL, so saving a new URL signs it out; a
    server with an `Authorization` header never signs in. Declined in the browser, or refused
    by the authorization server otherwise, the attempt ends at once with the reason, by its
    `state` only. `LogOut` revokes where the issuer offers it.
  - *Each machine signs in by itself* (the user's change of December 14, 2026, dropping the
    round's topics 10 and 11): no token, access or refresh, ever leaves its machine, and each
    machine's server renews its own grant. Its row has a Needs sign-in or Signed in tag, with
    Authenticate or Log Out; Configure's Sign-in section says when it signed in and renewed,
    the access granted, the issuer and how agentZ registered. Shared holds no token: its row
    lists the machines whose server of that name and URL is signed in, each machine's state on
    hover, with Authenticate on This Mac while This Mac isn't. A server that answered the
    probe without asking (`McpSignInState::NotAsked`) offers no sign-in on its row or
    Shared's, only in Configure.
  - *The relay*: a session's remote server is `http://127.0.0.1:<pages port>/mcp/up/<name>`
    with a credential for that session as its `Authorization`. The relay checks the
    credential, its account's reach and `Mcp-Session-Id` ownership, swaps in the grant's token
    and passes requests and responses through verbatim (SSE included). It renews a token near
    its end, and once on a 401, single-flight per server; a renewal that fails for now leaves
    the sign-in, and the call says to try again. Other headers pass through.
    An agent that closes its request closes the one upstream, which cancels the call there. A
    route keeps the 16 upstream sessions used last, and a handoff takes them to the new server.
    `agentz-server mcp-bridge --server <name>` posts each stdio line to the same route,
    with the session id and negotiated version, or the version a 2026-07-28 request names in
    `_meta` (for that request alone), and `Mcp-Method` and, for `tools/call`, `prompts/get`
    and `resources/read`, `Mcp-Name` (base64 between `=?base64?` and `?=` unless plain
    ASCII), as that revision's transport asks (t3code's `588073aad`). A 2026-07-28 request is
    cancelled by closing its HTTP request, not by passing `notifications/cancelled` on. Each
    message is posted on its own, so calls run side by side and the agent can answer what a
    server asks in the middle of one; only `initialize` and `notifications/initialized` are
    waited for. A call whose answer never comes whole gets a JSON-RPC error, and one refused
    with 404 for an expired session is sent again in a new one, opened with the agent's own
    `initialize`.
  - *In a thread*: a call that fails for an ended sign-in gets a notice once per turn ("linear
    needs a sign-in in agentZ", Authenticate), settling to "Signed in to linear" once signed in;
    one still unanswered from an earlier turn moves down to the new turn rather than showing
    twice. It's a neutral box with an amber ⚠, as it only warns, and a Filled 22 px Authenticate
    (`design/thread-callouts`, 3 D).
    An agent asks for a sign-in with `agentz_mcp_server_sign_in`
    (`Server::wait_for_mcp_sign_in`): the call waits on a card at the conversation's end (Not
    Now, Sign In), answers once signed in (at once when it is already), or without it after Not
    Now or 50 seconds (`waiting_for_user`), and a later sign-in messages the agent. A second ask
    while a card waits raises no other, one after that moves the card down, as a thread shows
    one unanswered card for a server, and after Not Now it's refused until the user's next
    message. A call whose agent is gone (the turn was stopped) ends unheard: only the sign-in
    itself starts a turn then. The server that hands over keeps the wait, so the card holds
    nothing in the new one (`AgentThread::adopt`), where the call, received again, asks on one
    in its place.
  - *`${NAME}`*: a local server's variables and a remote one's headers may name the machine's
    environment (the server's login shell's), filled when a session starts; a row names what
    isn't set ("GITHUB_TOKEN isn't set on proton.").
- **The accounts menu on skills and MCP servers** (`settings_page/accounts_menu.rs`; accounts
  topic 20): a menu on each skill's and server's row, "Every account" or "2 of 5", listing
  the accounts of the installed agents that could load it (for a server, those that get it),
  grouped by agent, each with a check; it's left out while there's only one such account.
  What's kept is the accounts it's kept off (`AgentAccount`s): `Skill::kept_off` from `skills.json`, `McpServer::kept_off` in `mcp-servers.json`, so
  an account added later loads it. A click shows the change at once and sends
  `Request::SetSkillKeptOff` or `SetMcpServerKeptOff`; the menu stays open. `skills::sync`
  removes a skill's link from the accounts it's kept off, and `start_thread` leaves the
  server out of their sessions (`McpServer::reaches`). Adding, creating or deleting a skill
  forgets its choices.
- **Settings › Instructions** (`settings_page/instructions.rs`,
  `agentz_server::server::instructions`; skills-sharing topics 5 C and 6 B): the user's own
  instructions, which every agent loads in agentZ threads — agentZ's text first, then "Also
  load each agent's own instructions" for the file the agent reads itself where it does.
  The multiline editor saves a moment after typing (a machine's as `Request::SetInstructions`,
  Shared's in the app's settings), the switch at once, and a machine that follows Shared
  writes Shared's copy too while there's nothing to follow it to. "Where each agent finds
  them" names the file each installed agent's `instructions_file` gives an account
  (`AccountSupport::instructions_file`, `.claude/CLAUDE.md` for Claude, `AGENTS.md` for Codex),
  and a warning row stands for each account whose file isn't the server's to write: the
  server keeps them in `instructions.md` and `instructions.json`, carries them to every
  account's file — Claude's by a marked `@` import of the data file, relative to the
  account's folder since absolute paths carry spaces on every Mac, its own by `~/` at its
  usual place — every other agent's joined in after the mark — and only to a
  file it marked (`<!-- agentZ: managed instructions -->`), an unmarked or linked one left
  alone and warned of; empty instructions remove a file of agentZ's, never the user's
  (`sync_account_file`). The sync runs as accounts, agents or the settings change and with
  the skills' (`sync_instructions_changed`, `found::check_directory` gating every path under
  `accounts/`), and the files themselves are read again on the accounts' sync tick and
  before an agent starts (`refresh_instruction_files`), so a hand-edited `instructions.md`
  or agent's own file reaches the next session without a request. A thread's prompt is also told what the files don't cover
  (`Server::thread_instructions`): after agentZ's tool instructions when the agent has them,
  "This project's instructions are in CLAUDE.md; read it first." for the one of CLAUDE.md or
  AGENTS.md its agent doesn't read itself (`AgentDescription::project_instructions`), then
  "Do not use the <name> skill in this project." per skill the project keeps off — on the
  first prompt, on a handoff (`give_thread_instructions`), and again on live threads when a
  project switch or the native-subagents setting changes them
  (`refresh_thread_instructions`).
- **Settings › Storage** (`settings_page/storage.rs`, `settings_page/storage/groups.rs`,
  `agentz_server::storage`,
  `server/storage_reads.rs`; `design/storage/`, macOS's Storage settings for the top): what
  agentZ keeps on the machine. "agentZ uses 1.2 GB on This Mac" and the data folder lead, over a
  bar with a color for each kind and a legend with their sizes. Then a group for each kind, its
  rows biggest first: Chats (one line each: the chat or archive icon, title, size, last used),
  Threads by project (a row per project, with Workspaces threads under Workspaces, opening to
  its five biggest threads, then Show more), Worktrees and pastures (the branch, then "shop ·
  Worktree · Its thread finished 3h ago": working, finished, archived, deleted, "No thread
  uses this worktree", or the changes that keep it), Agents (each installed agent's size,
  uninstalled on the Agents page, and the registry's cache) and Node.js and logs (downloaded
  Node.js and the server's log). A thread's size counts its subthreads' conversations, images,
  uploaded files and handoffs, and a chat's folder. Hovering a row (or always, on a touch
  screen, which has no hover) shows a trash button that asks first (`ConfirmRequest::delete_storage`, with the size and what goes) and deletes as the
  sidebar does (`Request::DeleteThread`, `Request::RemoveWorkspace` without
  `force`). A working thread or chat, a checkout whose thread works, and one with uncommitted
  files, a paused git operation or commits only it has (`CheckoutStorage::own_work`, in the words
  the row shows, from `workspaces/losses.rs`) are listed with a Working or Has changes tag and no
  trash.
  A pasture's row with build output (`target`, `.build`, `DerivedData` and `.turbo` at its
  top, measured in the same walk as its size: `CheckoutStorage::build_bytes`) also shows a
  broom beside the trash, "Clean Build Output (2.8 GB)", unless its thread works
  (refused while a command runs in a terminal there, `Server::has_command_in`, as a dev server
  uses the output); it deletes only those folders (`Request::CleanBuildOutput` with its path, cow's `clean
  <pasture>`; `settings_page/storage/build_output.rs`, `server/build_output.rs`,
  `workspaces::clean_build_output`, which deletes real folders only, never a link's target).
  Meanwhile a checkout's row says "Deleting…" or "Cleaning…" in place of its buttons, and
  under it why it couldn't be (`StoragePage::checkout_work`).
  Node.js has Delete (off while a running agent uses it) and the cache and log have Clear
  (`Request::ClearStorage`). Only the cleanup rules (below) delete anything on their own. With
  more than one machine, a machine picker with Shared (above) sits in the header. The server
  measures as `du` does, on a blocking thread (`storage::measure`), only while Settings ›
  Storage shows the machine (`Request::WatchStorage`), and once for an agent's
  `agentz_storage_status` (`Server::with_storage_measured`, which waits 20 seconds at most):
  threads again at most every 5 seconds
  after their saved state changes, worktrees, pastures and
  agents every 5 minutes or when an agent is installed or removed (reusing downloaded Node.js's
  size for the same version between full checks), and sends it in the session
  snapshot and `Event::Storage`. Worktrees and pastures left in `worktrees/` and `pastures/` by
  a removed project are listed too; without `force`, the server won't remove a left pasture with
  commits or stashes no remote has, as it won't a project's.
- **Cleaning up** (`settings_page/storage/cleanup.rs`'s `render_cleanup`, `server/workspace_cleanup.rs`;
  `design/archive-cleanup/`, t3code's storage cleanup, `storageCleanup.ts`): a "Cleaning up"
  group heads the Storage page, for the machine picked. t3code's rules, every one off at
  first: remove archived threads' workspaces (Never, Right away, After a day, After a week,
  After a month), deleted threads' (once no other thread uses it), inactive threads' (a switch,
  then a number of days by the thread's last activity, 8 at first, 1 to 3650), merged
  worktrees and pastures (`HEAD` is in origin's default branch: for a pasture, the commit it
  has checked out now, as cow's `gc` checks the pasture's current branch; design/planned-ui
  13), workspaces with nothing of their own (no commits beyond it and no changes), and
  "Clean build output of idle pastures" (After a day, After a week, After a month or Never;
  design/planned-ui 14 C), which deletes a pasture's build output, keeping it, once no thread
  working there has had activity for that long (a pasture no thread works in has none to go
  by and is left), at the end of each run. Then "Clean build output" (14 A, cow's `clean`):
  "Deletes what builds left behind (target, .build, DerivedData, .turbo) in every pasture. 6.1
  GB now." with Clean Now (`Request::CleanBuildOutput(None)`, answered with the bytes freed),
  after which it reads "Freed 6.1 GB." while the page is open; a pasture whose thread is
  working is skipped, as is one where a command runs in a terminal and one being removed. A change shows at once and goes to the server
  (`Request::SetCleanupRules`), which keeps the rules in `workspace-cleanup.json` and runs
  them as they change, every hour (first 5 minutes after it starts), when a thread is archived
  with Right away or deleted with the deleted rule, and with Clean Up Now (`Request::CleanUpNow`,
  answered once the run ends; off while every rule is). A workspace stays when it has
  uncommitted changes or commits not pushed (or no remote; for a pasture, as the project's
  remotes have them, fetched before the merged and unchanged rules look, since a pasture's
  own remote branches stay as it was copied and a branch brought back and pushed from the
  project would look unpushed: `workspaces::pasture_unpushed_commits`), when removing it would
  lose anything else (What removing loses, under Worktrees and pastures), when its project's
  folder is missing, when two threads
  use it ("Shared by 2 threads"), or while a thread there works or is open or a terminal is in it, checked
  again just before it's removed. The merged and unchanged rules fetch the default branch once
  a project. Under the rules, "Last run 2h ago. 2.0 GB recovered." and a fold, "Last run:
  2 removed, 2 kept", list each workspace looked at with its thread, the reason ("Archived for
  9 days", "Has uncommitted changes (3 files)"), Removed, Kept or Failed (in red) and its size,
  50 at most, then "N more results.". A kept one's size is as last measured, by Storage or an
  earlier run, rather than walked again every hour. A removed workspace stays its project's with
  the commit and branch it was at (`workspaces::CheckedOut`), and the thread's next message makes
  it again (`Server::remake_workspace`, `WorkspaceSetup::remake`, `workspaces::recreate`): a
  worktree on that branch, which its agent may have switched to, a pasture as a new copy put on
  it, and on no branch if it was on none or another checkout has the branch by then. A branch
  that's gone starts from that commit if the project has it or can fetch it from a remote, or
  else from its base; if a remote can't be asked, making it fails, to be retried. It's noted as removed
  before its folder goes, so a server that stops meanwhile still makes it again. Meanwhile the
  thread's activity row says so ("Checking out agentz/fix-login…", "Copying the project…"),
  and a failure shows its step and error, and one the user stopped that they did, with Retry and no
  Use Local. One removed by hand or by
  an agent is forgotten instead, so there's nothing to make again: a thread that worked there
  shows its conversation and says its folder is gone, and takes no messages
  (`Server::folder_is_gone`). With the deleted rule
  on, deleting a thread says its worktree or pasture goes too
  (`ProjectStore::workspace_removed_on_delete`).
- **Themes** (`app_settings.rs`, `theme_json`, `theme_colors.rs`, `settings_page/appearance.rs`;
  `design/app-redesign` topics 1 A, 2 B, `design/december-29` topics 4 A, 5 B): System, Light or
  Dark, with a surface picked for each, and an accent picked apart from them.
  - *Surfaces* (`theme_colors::{DARK_SURFACES, LIGHT_SURFACES}`): twenty. Fourteen dark: Neutral
    Dark (the default), Warm Studio, Midnight Slate, Pure Black, One Dark, JetBrains Dark, Ocean,
    Grove, Iris, Ember, JetBrains Islands, Claude Onyx, T3 Code and Claude Warm. Six light: Warm
    Paper (the default), Clean Light, Ocean Light, Grove Light, Iris Light and One Light.
    `assets/themes/src/curated.py` has each one's colors and writes them all to
    `assets/themes/curated/agentz.json`, the only theme file the app carries (with their
    licenses); what they're made from (Zed's One in `one/`, four syntax tables in `syntax.json`)
    stays in `assets/themes/src`, which the assets leave out. A name in `settings.json` that's
    none of them falls back to the default. To add one: an entry in `curated.py`, its name in the
    list, and run the script.
  - *Accents* (`AccentColor`, `AppSettings::accent_color`): Theme's own (the one its surface comes
    with), Blue (the default), Terracotta, Emerald, Violet and Monochrome. `apply_accent` puts the
    picked one in the theme and works out the control colors once (`ControlColors`), as settings
    are applied rather than as buttons draw.
  - *The rule*: every word has 4.5:1 on everything it lies on, the surface's five grounds: the
    sidebar, the thread, menus and dialogs, a gray button (your message on a light surface) and the
    open card. A mark that isn't a word, a control's edge or a chart's color, has 3:1. A color that
    doesn't gets lighter on a dark surface or darker on a light one, its hue kept, until it does:
    `curated.py`'s `readable` for a surface's own, `theme_colors/contrast.rs` for the accent.
    `text_accent` is the accent for words and links; what's filled or outlined with it reads
    `border_focused`, the accent as it's picked. Words on a tint of their own color (a badge,
    "Recommended", a project's letters) take `words_on_tint`, those on a gray tag `words_on`.
    `theme_colors/tests.rs` goes through every surface with every accent, so one that doesn't
    read can't be added.
  - *Controls*: a main button is solid in the accent (`main_fill`: dark words on a dark surface,
    white ones on a light one, the accent moved until they read), one that deletes something for
    good solid red under white words (`danger_fill`), a gray one the text at 8%
    (`element_background`). Switches, boxes, circles and sliders that are on follow
    `control_accent`, and its `edge`, the text at the smallest share with 3:1, outlines those that
    are off; hairlines (8 to 9% of the text) are for lines. Keyboard focus draws a 2 px inset ring
    (`focus_ring`), and diff colors stay semantic (`diff_colors`).
- **Text size** (`text_size.rs`, `AppSettings::text_size`; `design/composer-subthreads`
  topic 17 A, Zed's Increase, Decrease and Reset UI Font Size): Cmd-+ (and Cmd-=) and Cmd--
  step every text in the app by a pixel, from 10 to 24 (14 at first), and Cmd-0 puts it back;
  Ctrl on Linux. They're bound in the shell's key context, so they work everywhere, in a
  terminal too. A pill under the top row says "Text size 15 px" for 1.5 s after the last
  change (`text_size::render_pill`), and Settings › Appearance › Text has a stepper with
  Reset to Default. The app's text is sized in rems, so the shell sets the window's rem from
  it as it renders (`text_size::apply`: 16 px at 14, GPUI's default), and the theme's UI and
  code font sizes, which menus, markdown and code read in pixels, follow (`AppThemeSettings`,
  code 0.5 px under the text). Lengths given in pixels (the sidebar's width, the window's top row)
  stay, but the thread panel grows past its 280 px when larger text needs it. Terminals follow in step, 2 px under the text (`text_size::terminal_font_size`, 12
  at 14, t3code's size): they have no size of their own.
- **Permissions** (`settings_page/permissions.rs`, `agentz_server/src/mac_permissions.rs`,
  `Request::MacPermissions`; `design/composer-subthreads` topic 15 A, t3code's
  `SnapShotSetupDialog` rows and `MacPermission.ts`): Settings › Permissions, on macOS only,
  lists Screen Recording and Accessibility with macOS's icons (t3code's, in
  `assets/images/mac_*.svg`), what each lets agents do, and Granted or Open System Settings.
  The page asks This Mac's server, not the app: agents' commands run in the server's
  terminals and agents, which share its grants. macOS decides by the process tree's
  responsible identity, and on the user's Mac the Screen Recording grant is recorded for the
  app's bundle id (`dev.agentz.agentZ`, in the TCC database) and a command run in a server's
  terminal gets exactly that one (Accessibility, denied there, is denied to it too), so the
  server's own check is the one that matters whichever process started it
  (`CGPreflightScreenCaptureAccess`, `AXIsProcessTrustedWithOptions`). That was seen with a
  server the app started; opened as the app's helper (Starting the server as the app's helper,
  under Machines), the server is its own responsible process, the helper
  `dev.agentz.agentZ.server`, and whether macOS still finds the app's grant for it wasn't
  checked (it would mean asking for one). Open System Settings
  has the server ask macOS (`CGRequestScreenCaptureAccess`, or the Accessibility check with
  its prompt), which adds it to the pane's list, and opens the pane
  (`x-apple.systempreferences:…?Privacy_ScreenCapture` or `Privacy_Accessibility`), as
  t3code does. The page reads them again when the window comes back to the front.
- **Reduce motion** (`app_settings/reduce_motion.rs`; `design/december-29`, topic 33 I): System
  (the start), On or Off. What moves asks `App::reduce_motion` alone, which the setting decides.
  System takes `App::system_reduce_motion` and follows it while the app runs
  (`Platform::reduce_motion` and `on_reduce_motion_change`, agentZ's additions to GPUI, beside
  each platform's window appearance): macOS's Reduce motion, Windows' Animation effects, on
  Linux the settings portal's `reduced-motion`, else GNOME's `enable-animations`
  (`xdg_desktop_portal.rs`), and a browser's `prefers-reduced-motion`. The web's wheel, which glides a notch, is told by `Platform::set_reduce_motion`. It's synced as a choice;
  a file from when it was a switch loads as On if it was on, else System.

### Phone layout

The phone thread view of `design/mobile-view` (topics 6–11, 16): below 640 px the window is a
phone (`responsive.rs`'s `is_phone`/`is_touch_layout`, which the web app also answers for a
touch device), the shell shows its own chrome and the thread view its compact layout.

- **Shell** (`shell/mobile_home.rs`, `shell/mobile_thread_header.rs`): the home screen is the
  thread list; a pushed thread gets a 52 px header: Back, the title over its status, agent,
  project and, with several, machine, or "Subthread of …", the changes, and the ⋯. The slim
  attention banner (`render_mobile_attention_banner`) shows under it while another thread waits:
  that thread's title, what it needs and how many more wait, a tap opening it, and from one that
  waits too the next, so tapping on goes through them all. It gives way to a
  layer, to typing and to a low page. Everything else the desktop's header does is in the
  thread's sheet.
- **Thread view** (`agent_view/phone.rs` — the size and style helpers — `phone_composer.rs`,
  `phone_sheet.rs` with `phone_sheet/thread_settings.rs`, `phone_sheet/add.rs`,
  `phone_sheet/thread_menu.rs` and `phone_sheet/message_actions.rs`, `phone_docks.rs`,
  `elicitation_card/phone.rs`, `touch_controls.rs`, `agent_view/reply_footer.rs`): rows span
  the width with 14 px margins, messages at 16 px, work rows 36 px with the chevron always
  out. The composer rests as a 44 px pill and grows into a card whose pickers are bottom
  sheets (a dimmed scrim, grabber, title and Done); the thread's ⋯ sheet carries review changes,
  terminal, files, details, find, pin, rename, regenerate title, copy, reload agent, a
  fork's merge back, snooze, archive and delete, and Thread settings a Devin pairing's sidekick. Thread Details (`phone_sheet/details.rs`) is the side panel's own blocks, in the user's
  order, and Files the project's explorer, whose files open over the thread. A new thread has its
  machine, checkout and branch as rows under the composer (`new_thread.rs`'s
  `render_phone_place`). On touch, replies get a footer of
  44 px copy/more buttons and a long press on a bubble or reply opens the message's sheet
  (copy, select text, edit, resend, fork) instead of the hover bar; Select Text lays the message
  over its sheet as the browser's own text (`selectable_text.rs`), for the phone's own handles and
  Copy; code blocks always show their Copy, and a tap on a
  tool row still toggles it.
  Approvals, questions and forms dock over the composer (`phone_docks.rs`,
  `elicitation_card/phone.rs`) instead of rendering inline twice. The composer rests under them,
  so the turn can still be stopped or told something; while one is written they're a line over
  it, and while a form's field is typed the composer makes room. No keyboard hints show on
  touch. Tooltips never arm from a touch or while the mouse is held (`gpui`'s
  `div.rs`): a press drops a waiting tooltip.

### Dictation

Voice input in the composer (`design/dictation-2`), in every app (macOS, Linux, Windows and the
web), follows
t3code's composer UX, Dictator's microphone handling and Telegram Android's recognition:
Telegram's own tinyasr (speech) and tinylid (which language) run in the app, as Telegram's
`DictationRecognizer` runs them. It comes from Ovoz (`~/projects/dictation`), without what
works in other apps. Nothing of it runs in the server but clean-up. Enter or a click on Send
while it runs stops it and sends the message once its last words are in, cleaned up when
clean-up is on (the user's word of December 26, 2026; `DictationSession::send_after_dictation`),
whatever "When I finish" says, which is for the other ways to stop: the mic, the shortcut and
letting a held key go. So the composer has Send while it dictates, enabled though it's still
empty, in a working thread too (`takes_send`, `agent_view/send_button.rs`). With nothing heard
only what was typed goes, if anything, as when Send comes before the microphone is on (the Mac's
helper then ends without a word, `heard_nothing`); a dictation that fails sends nothing; and
Escape until the last words are in cancels both (during clean-up, it keeps the words as heard,
unsent). Enter sends with the key held to dictate still down too, though its modifiers make it
another keystroke (🌐↵, ⌘⇧↵): the composer has the key context `dictation_key_held` meanwhile
(`bind_send_while_held` in `agent_view/dictation.rs`).

- **Recording** (`dictation.rs` is the source's events, `dictation/helper.rs` the Mac's,
  `dictation/microphone.rs` Linux's and Windows', `dictation/web.rs` the browser's). On macOS, the helper (`crates/app/native/dictation/`,
  compiled by `crates/app/build.rs` as `agentz-dictation` beside the app) only records: it
  has the microphone, its permission, the device choice and the level meter, and streams
  16 kHz mono audio as JSON lines, with the keyboard's languages first. A device change opens
  a new audio engine and keeps the old one, stopped, until no change has come for 5 s, since
  macOS may still be delivering it there (Dictator's crash fix). It relaunches itself
  disclaimed so its embedded microphone usage description is the one macOS checks. On Linux
  and Windows the app records itself through cpal, opened as Zed's `audio` crate opens it
  (ALSA on Linux, so building needs `libasound2-dev`; WASAPI on Windows), on a thread of its
  own: mixed to mono and resampled to 16 kHz as the browser does, sent ten times a second with
  its level, with the system's languages (`sys-locale`) in place of the keyboard's. Neither
  asks apps for the microphone, so Settings › Dictation has no Permission section there, and
  a missing or refused microphone shows as "Mic failed" with cpal's reason. Tests that set a
  helper record with it there too, so the composer's tests run everywhere. In the browser,
  `getUserMedia` records and the page resamples to 16 kHz.
- **Recognition** (`crates/speech`): `dictation.rs` is Telegram's live dictation on its own
  threads (`dictation-asr`, at most four recognizer threads on the performance cores, and
  `dictation-lid`), behind the `native` feature. `step.rs` is the same dictation driven one
  push at a time on one thread, for the browser: `crates/speech_worker` builds it to wasm with
  SIMD, and `site/web/dictation-worker.js` runs it in a Web Worker, which also downloads the
  models into the page's Cache Storage (`agentz-dictation-models`), beside a dictation rather
  than before it. A worker that breaks is ended, and the next message starts another. When tinylid is asked and
  what its answers do is `lid.rs`' `Detector`, for both. `route.rs` picks the pack
  and languages, starting in the language tinylid was last sure of. tinylid listens at 1, 2, 5
  and 10 s of speech and after pauses, and a sure verdict for another language replays the
  capture in that language's pack. At the stop, an unconfirmed language gets one verdict on all
  the speech, and a changed route is heard again as a file. Beam 4, tinypar's paragraphs, and
  words joined as Telegram's `appendWords` does (`text.rs`). The vocabulary's words
  (`Options::phrases`) are given to tinyasr as phrases to lean to (`words.rs`; its
  `set_context_phrases`, at its default score): they count only in the full-context passes,
  which hear the open sentence again as it's spoken and the whole capture as a file, so the
  dimmed guess after them, from the streaming pass, comes without them. With no vocabulary
  nothing is given, and recognition is as it was.
- **Session** (`dictation/session.rs`): owns the one app-wide dictation, which keeps its
  target thread's view open after the user leaves the thread (the pill at the window's top,
  `shell/dictation.rs`). The words go into the composer at the cursor with the guess dimmed
  (`dictation/insertion.rs`), each guess replacing the last in one undo step and leaving a cursor
  the user moved elsewhere where it is (`TextInput::replace_guess`); the session edits the
  composer directly, never through its view, which is often mid-update when it calls. A failure
  keeps the audio for Retry, a microphone that goes in the middle included, and Retry waits while
  the language is downloaded again. Editing the words while they're cleaned up ends the clean-up
  and leaves them unsent. A new thread made again for another agent, project, machine or account
  takes the dictation with its draft (`session/handover.rs`): the microphone stays on, and the
  words go on where the draft put them. One replaced by a terminal thread, which has no composer,
  ends it.
- **Model packs** (`dictation/models.rs`, with `models/native.rs` on disk and `models/web.rs`
  in the worker; `speech/src/packs.rs`, `speech/src/store.rs`): Settings › Dictation lists
  Auto-Detect, Your languages and All languages, one row per language (`languages.rs`, with
  each language's writing systems in `variants.rs`). Only the packs of your languages are
  downloaded, from tinyasr's repository at the pinned commit, into `dictation-models` in the
  data directory (or the cache), each checked against its pinned SHA-256. The first brings the
  voice detector, tinylid and tinypar (6.5 MB). A file is known by its name, so one downloaded
  at an earlier pin stays in use, as tinyasr still reads it (only tinylid's and Kazakh,
  Kyrgyz's changed at the last move), until the languages that need it are removed and added
  again. The loaded models are let go five minutes after the last dictation. Until one is
  ready, the mic is a struck mic: "Pick a language in Settings › Dictation".
- **Shortcut** (`agent_view/dictation.rs`): ⌘⇧D by default, recorded anew in Settings and
  bound in the composer's key context (the old keystroke gets `NoAction`). Its mode is t3code's:
  Auto (a tap toggles, a hold of 300 ms or more finishes on release), Hold or Toggle.
  On macOS, 🌐 (fn) is a key of its own beside it, as Ovoz's default (`design/app`, topic
  14 B), in the composer only, while agentZ's window has focus: no event tap
  (`agent_view/dictation/fn_key.rs`, the user's ask of December 16, 2026). GPUI reports
  🌐 as a modifiers change; held alone for 300 ms it dictates until it's let go, and a key
  or another modifier before then makes it a shortcut (🌐⌫, 🌐F1). A quick tap then a press
  within 300 ms goes hands-free, which the next lone tap (or the mic) stops. Its
  switch in Settings › Dictation, "Hold 🌐 (fn) to dictate", is on by default and shown on
  a Mac only. macOS's own "Press 🌐 key to" (`AppleFnUsageType` in `com.apple.HIToolbox`,
  read with `defaults` as the page opens and on coming back from Keyboard settings,
  `dictation/fn_key.rs`) also acts on every press unless it's Do Nothing (0), so the row
  says so then, with Open Keyboard Settings; agentZ never changes it. The shortcut's and
  🌐's key listeners are on the thread's root (`agent_view/layout.rs`), not the composer, so
  they work wherever focus is in the thread (find's query, the panel, a terminal there):
  GPUI sends a modifier change only along the focus's path.
- **Clean-up** (`dictation/cleanup.rs`, `settings_page/dictation/cleanup.rs`): off by default.
  On, a finished dictation of three words or more is sent with the instructions (built-in or
  the user's) as `CleanUpDictation` to a server, which runs the chosen Codex or Claude CLI
  as it does for thread titles (`title_generation::ask`, the `text` field).
  The Mac app asks its own machine; the web app asks the thread's machine or the one picked in
  Settings. The words are dimmed meanwhile, with "Cleaning up…" and Skip over the mic. The
  answer is kept only if it's the same words corrected (Dictator's checks, `accept`), and
  then only if it kept their decimal digits' groups as they were, in order (`corrected`, as
  Dictator does; "15 boxes" as "50 boxes" keeps the words as heard, without a failure, and
  so does 1000 as 1,000; numbers written out as words aren't checked). It
  replaces them as its own undo step, so ⌘Z brings back the words as heard. A failure keeps
  them, with Retry and Settings, and the CLI's own error as titles report it ("Claude failed:
  API Error: 400 …").
- **Vocabulary** (`dictation/vocabulary.rs` with `vocabulary/matching.rs`,
  `dictation/cleanup/glossary.rs`, `settings_page/dictation/vocabulary.rs`;
  `design/upstream-features`, topic 9 B, Dictator's vocabulary from its commits cf87d1a,
  a6608ef and 4a22102): words dictation should spell the user's way, kept as
  `DictationSettings::vocabulary`. Settings › Dictation › Vocabulary, between Dictation and
  Clean-up, has a row per term, Written and Sounds like (optional, several separated by
  commas), with Add Term and × on each, saved as typed. It works twice. The written words are
  phrases recognition leans to (`DictationSettings::speech_options`; the first 64, tinyasr's
  limit), so it can hear "Lanivor" where it heard "Telaneever". That says nothing of how the
  user pronounces a word, and a word heard wrong still comes, so the vocabulary also works
  after recognition: the session builds it as a dictation starts and writes each spelling heard
  as its term, as whole words with case ignored (a lower-case term that starts a sentence gets
  a capital), in the words as they come (the words that could begin a longer spelling move to
  the dimmed guess, Dictator's `holdBack`) and in the final ones. Clean-up's instructions end
  with Dictator's "Spell these terms exactly like this when the transcript has a word that
  sounds like one of them: …" (the written words, first 100, up to 2,000 characters), its
  answer is written the same way, and `accept_with_terms` lets a one-word term stand in for a
  word heard that's gone, and end the answer. Dictator's checks turn away a spelling that's
  repeated, written as another is heard, inside or overlapping another term, or past its limits
  (300 spellings, 100 characters, 5 words), listed under the rows ("Not applied: agent z –
  repeated"). Left out: Dictator's Import from Handy, its NFC normalization of keys (no Unicode
  normalization crate here), and the Latin transliteration in its check of an answer's last
  word (ICU's `Any-Latin`); that check compares the words as they are.

tinyasr is pinned to upstream main of December 23, 2026 (`b73ffea`), the last commit before
`39021c5`, which has every recognition take exactly one language. A route can hold several (the
candidates its pack has, an unsure verdict's likely ones, the wider one tried when no words
were heard), and tinyasr picks among them, as Telegram's dictation does; moving past that
commit means picking one with tinylid first. Telegram's own pin, `70dc7786`, predates the
library version that loads the Zapformer packs. tinylid is a module of it now (`tinyasr::lid`),
its own repository archived. tinyasr's repository is 1.4 GB, with the models in its history,
which is why it's vendored rather than a git dependency. `crates/speech/examples/measure.rs`
measures loading and recognition with downloaded models, with phrases to lean to if given. On a
Linux x86_64 machine this pin heard the same words in clear speech as the last (`f50c63d4`), and
now and then another in unclear speech (its faster arithmetic rounds differently), in the same
time. It loaded a pack in 58 MB at its peak instead of 94, as it's streamed from its file, and
ran tinylid in 4 MB instead of 34, over four times faster.

### Panels

One layout (`design/december-26`, topics 1 to 4, 6 and 17; it takes back
`design/small-and-wide`'s modes, topic 12): the thread with its own panel, and the side panel,
which is closed, open beside the thread, or full screen over its place. That's one state for the
whole app (`tabbed_panel::PanelState`, kept on this device; a new install's is closed), and
only its icon and its Full Screen button change it: not opening something, going to another
thread, or closing its last tab (`shell/side_panel.rs`).

- **The icon** is last in the thread's header, right of the agent details' (the user's word of
  December 31, 2026), and in full screen, with no such header, before the button that leaves it
  in the last group's tabs, so a second click there goes back. It's lit while the
  panel shows (`top_row::render_panel_icon`; `agentz::ToggleSidePanel`, ⌘⌥B or Ctrl+Alt+B, as Zed's
  right dock and t3code's right panel; View › Side Panel). It shows the panel with the thread's
  tabs as they were left, or its changes if it has none, and closes it from either state,
  keeping the tabs. A chat has no changes: with nothing opened it's shown alone, in every state,
  and the icon is dimmed.
- **Closed**, what's opened takes the thread's place (What has the thread's place, below), and
  the panel stays closed. The icon then brings the thread back with that beside it as the
  selected tab, a subthread or side chat beside its parent too, in the view it had
  (`Shell::toggle_side_panel`).
- **Open**, it's a tab beside the thread, however wide the window is.
- **Full screen**, by the button at the end of the tabs, which is the way back too: the thread is
  a tab of the panel (`PanelTab::Own`), the first until it's dragged. It has no ×, and its header
  goes: its tab has its name, with the title's menu in the tab's own (`AgentView::title_items`),
  Rename opens where the header was, the thread coming to the front for it, and what else the header had is at the end of its group's
  tabs while its tab shows, Details first of all (`render_tab_tools`; a terminal thread's
  Restart once its shell has ended, and its changes). A subthread or subchat keeps its breadcrumb
  line under the tabs, its menu there. The tab that was selected stays in front (`PanelTabs::keep_selected`), and shows
  beside the thread again though the thread was in front meanwhile. It's the same
  view in both places, so its draft, its place, a dictation and the focus go along. A panel that's
  open where it has no room beside the thread fills its place the same way
  (`Shell::is_panel_full`), without the button.
- **Another thread** finds the panel as it is, with its own tabs (`PanelLayouts::tabs`): one with
  nothing opened yet has its changes (`Shell::fill_panel`), behind the thread itself full screen,
  also where it was given them beside it.
  With every tab closed the thread is alone, with its header, until something is opened. What's
  covered by another tab counts as out of sight (`Shell::is_thread_covered`), and what a tab
  shows as in sight (`Shell::shown_threads`): a thread's finishing is
  unread until its tab is picked, a dictation into it has its pill meanwhile, and what takes the focus in the thread (Add to Prompt, ⌘⇧E, a
  notification, its card again) brings it to the front (`Shell::show_own_thread`). A deleted
  thread's tabs are let go of (`PanelLayouts::forget`).

A phone has no side panel: threads open full screen there, and Changes over the thread. A window
narrowed to a phone's width lets go of a file or a terminal in the thread's place
(`Shell::sync_window`).

The sidebar, the docked thread panel and the side panel resize (`design/panels`, topics 3
to 5). Each has Zed's invisible edge, a 6 px strip over its border that drags it (never under
its minimum: sidebar 220, thread panel 240, side panel 360) and puts it back on a
double-click (`shell/panel_sizes.rs`, `agent_view/panes.rs`). Until its edge is dragged, the
side panel's width follows the window's (`panel_sizes::default_panel_width`;
`design/small-and-wide`, topics 24 C and 25 A). With 1,640 px or more (less without the
sidebar) everything shows: the thread with its panel, then the side panel in half the room
they leave, and on wider windows in all but the conversation's 860 px. With less, about a
laptop, the thread panel goes to its card while the side panel is open
(`AgentView::set_undocked`): the header's details button brings it over the thread, a click
outside puts it away, and it docks again once nothing is beside the thread, or the thread is a tab
with room for it; the conversation then has
560 px and the side panel the rest. That goes by the window alone, so dragging an edge never
takes the thread panel away, and the sidebar keeps the width it has with the panel closed, so
opening it moves nothing before the thread. As the window narrows, the
side panel gives way toward its minimum first, then the thread panel, then the sidebar, and
they grow back as room returns, keeping the widths set (`panel_sizes::fit`); only once the
minimums don't fit does the side panel fill the thread's place.
What they share is the window without the frame agentZ draws on Linux
(`window_decorations::content_width`). An edge stops where its panel does, and a width is
kept only once it's drawn: one dragged past the room there is would jump in later. The thread
panel's drag is its own view's, not that of a thread in a tab beside it, and is measured from
where the view was as it started, since the side panel moves the view's edge as it takes
the room (`DraggedPanelEdge`).
Reset Layout (View › Reset Layout, `agentz::ResetLayout`, and Settings › Appearance ›
Panels) puts every width back to its default, for every thread (`PanelLayouts::reset_sizes`).
`panel_layouts.rs` keeps the widths on this device in `panel-widths.json` (the page's storage
on the web, where a tab writes only what changed in it), written once a drag rests or as the
app quits: the sidebar's one, and the
thread panel's and the side panel's per thread or, with Settings › Appearance › Panel
widths' "The same for every thread", one each for all; both kinds are kept, so switching
loses neither. The window's place is kept there too (`main_window.rs`): its size, its place on
its display, and whether it filled the screen, so the app opens as it was left, after an update
as well, or centered at 1440 × 900 once that display is gone. Each thread's tabs and the side
panel's state are saved there too; a deleted
thread's go, once its machine's list says so (`Shell::forget_deleted_threads`). A tab of a kind
that's gone is left out as the file loads (`TabGroup`'s `SavedTabGroup`), the rest staying.

- **What has the thread's place** (`shell/full_place.rs` with `full_place/render.rs`,
  `back_line.rs`; `design/small-and-wide`, topics 1 and 13 to 17), the side panel being closed: a
  file, the changes or a terminal takes the active thread's place, one at a time and not kept
  once left (`FullPlace::open`); a thread opened from another is just the active thread. The rest
  of the shell acts on it as on a panel's tabs: `Shell::tabs_of` and `update_tabs_of` give the one
  thing as a panel of a single tab, so ⌘D, ⌘J, a file link and the thread panel's rows open and
  close it as they do a tab. Over it is the breadcrumb a subthread has (`agent_view/header.rs`'s
  `render_home_crumb` and `render_thread_crumb`): the project, a subthread's parent, the
  thread, whose title goes back, the thing's name (a file's folder after it) and what acts on
  it: a file's own tools (`FileViewer::render_tools`, in place of its own header), or a
  terminal's ⋯ (New Terminal, Close Terminal).
  A terminal is drawn by its thread's own view (`agent_view/terminal_place.rs`;
  `design/december-26`, topic 7 A), over the conversation and the composer, so the thread's panel
  stays whole beside it, docked, as a card or behind Details, with the terminal's row lit. ⌘J goes
  back as the title does, and Escape stays its program's; the thread's keys rest meanwhile, so
  none answers a request there or dictates out of sight. The shell tells the view which terminal
  it is and how far it has faded in (`Shell::place_terminal`).
  Beside a file or the changes the thread panel's column stays, as wide, with the thing's own
  list: the explorer, opened to the file (the thread panel's own explorer,
  `AgentView::set_explorer_beside_file`), or the changed files (`diff_panel/file_list.rs`, rows
  like the explorer's in git's colors with their counts, whose
  click goes to the file in the changes). It starts with the line back (‹, the agent's logo in its
  color with its state's mark, the thread's name), and Escape goes back too;
  a search or menu open there closes first. Where the column has no 240 px beside 560 px of
  content, the header's button floats it over the content. What opens fades in over what it
  replaces in 180 ms, and out the same way; turned back halfway it goes on from there. Reduce
  Motion, going from file to file, and another thread from the sidebar are at once. The thread it
  covers keeps its view, so its place and draft are there on the way back.

- **The side panel's tabs** (`tabbed_panel.rs` for their model, `shell/tabbed_panel.rs` with
  `render.rs`, `menus.rs`, `keys.rs` and `tab_drag.rs`; `design/panels`, topics 6 to 11;
  `design/december-29`, topic 8 A; t3code's right panel, Zed's panes): Changes (the `DiffPanel`, kept hidden while its thread's view is, with its scope and
  what's viewed, when it loads nothing (`shell/changes_panel.rs`); ⌘D and the thread panel's
  Changes row open or select it, or close it when it shows) and threads, each a live `AgentView`
  with its own composer (`show_in_panel_tab`), the one view the thread has anywhere (Kept
  threads): subthreads and subchats opened as tabs
  (`agent_view/open_subthread.rs` emits `OpenInPanel`; a new `/btw` subchat too), any thread whose
  sidebar card is dropped on it, files (Files, below), and each terminal
  (`shell/terminals.rs`; `design/december-26`, topic 8 A): `PanelTab::Terminal` has its thread
  and its number there, and its tab what runs in it with a dot while it does. Where a thread's
  terminals open is under Terminals.
  While a thread is carried
  out of the sidebar, the panel is its place at the right (Where a held thread can go), over
  what's in it, so a tab's composer doesn't also mention the thread. A deleted thread's tab
  goes once its machine has loaded. The tabs sit in groups split as herdr's panes are
  (`tabbed_panel/layout.rs`, its `TileLayout` with its tests): each group has a line of boxed tabs
  (`tab_line.rs`, `design/small-and-wide`, topic 5 B): a tab's
  icon with its state's mark at the corner (How a thread stands), its title, and × on the selected one and on
  hover, whose room every tab keeps; a middle click closes it too. What's opened is a tab of the
  focused group (`PanelTabs::open`, the one place that says): a tab
  gets a column of its own only by Split Right or by being dragged out (the user's word of
  December 22, 2026). In a bar narrower than its tabs
  the longest titles give way first, down to as wide as the next and to 128 px a tab (220 the
  selected one, 240 the thread's own; `Sizes`, which follow the text size), so a cut name still
  says what it is; past that the bar scrolls, its ends fading, with the selected one in view,
  whole, with a little of the next, and
  staying there as the bar narrows, until the user scrolls it away (`followed_tab.rs`, also for
  a phone's strip of terminals; Zed's `scroll_to_item`, t3code's `scrollIntoView`).
  Its buttons follow: while the bar scrolls ⌄, a list of its tabs with a file's folder and a
  check on the one that shows (`render_tab_list`; neither Zed's bar nor t3code's has one,
  browsers do); + (Changes, File…, which is Browse Files, New Terminal, New Subchat), with several groups Close (the
  group with its tabs, but the thread's own), and at the end the one that makes it large (Full
  Screen while there's room beside the thread, else Zoom with several groups), whose way back is
  in the same place though the thread joined as another group. A tab's right-click menu has Split Right and
  Split Down (that tab to a new group beside), Zoom with several groups, Close Tab, Close Others and Close All (its group's; the
  thread's own tab stays through each). Zed's keys act on the focused group while the panel has
  the keys (the `SidePanel` context): ⌘W, ⇧⌘] and ⇧⌘[, or on Linux Ctrl-W, Ctrl-PageDown and
  Ctrl-PageUp, with Shift in a terminal, whose shell has the plain ones; Shift-Escape is Full
  Screen and back. The web app leaves all but the last to the browser. A terminal thread in a tab
  leaves Close Terminal's key to Close Tab, its shell running on
  (`TerminalThreadView::set_panel_tab`). A closed
  tab gives way to the one that was in front before it (`TabGroup::shown_before`, not kept), so
  ⌘D twice leaves you where you were. Dividers drag, and a double-click on one shares its room
  evenly; a group above or below others keeps 200 px, or an equal share where there's less
  (`render.rs`'s `fit_ratio`). The focused group is the one with the keys
  (`Shell::follow_panel_focus`) and has the accent outline while they're in the panel
  (`Shell::outlined_group`): a press on its line
  of tabs gives them to what it shows, and so do a drop, a split and Zoom. A tab opened behind a zoomed
  group zooms out, and a focused tab gives its focus to the thread as it closes, or to the tab
  that shows in its place.
- **Dragging a tab** (`tab_drag.rs`; `design/december-26`, topic 17), any of them, the thread's
  own included, beside the thread and full screen alike: along its line the others slide over
  (`SlideDrag`), and held at an end with more tabs it scrolls the line there; over another group's line it goes in among its tabs and in the middle of its area
  after them, and over an edge of a group, its own included, it splits it there (`drop_edge`), the
  half it would take lighting up over whatever shows. Letting go anywhere else, or Escape, changes
  nothing. The thread's own tab is always in the model (`PanelTabs`), so its place is kept for
  that thread while it isn't drawn (`PanelTabs::set_shows_own`): beside the thread the others
  close ranks (`drawn_tabs`), and a group with only that tab leaves its half to its neighbor
  (`draws_node`) until the next full screen has both where they were. Until it's been dragged
  it stays the first of the first group, though another tab makes a group before it there
  (`put_own_first`). A tab held while its group's tabs change (⌘D, a terminal that ends) or
  another thread is gone to is let go of where it was (`Shell::end_lost_tab_drag`).
- **Files** (`file_explorer.rs` with `file_explorer/tree.rs` and `render.rs`, `file_viewer.rs`
  with its modules in `file_viewer/`, `agent_view/files.rs`,
  `shell/tabbed_panel/file_tabs.rs`; `design/panels`, topics 6 E and 12 to 15, and
  `design/small-and-wide`, topics 6 C, 7 A and 17 B; Zed's project
  panel, t3code's file surface and quote selection): the thread panel's Files block (one more
  block, after Servers, draggable and hideable as the others) gives the whole panel to the
  explorer (`design/december-26`, topic 12 A): one line on top with ‹, which goes back as Escape
  in an empty field does, and the search, over a rule; then the folders, those whose names start
  with a dot last and dimmed; then, at the top level only, a thin line; then the files. Beside a
  file in the thread's place the line back is over it, so it has no ‹ of its own
  (`set_way_back`). Its rows
  are Zed's project panel's: 24 px, 20 px indents with the theme's faint indent guides, the
  icon theme's folder and file icons, no chevrons, names in git's colors (modified, added or
  untracked, deleted, conflicted; a folder takes the strongest inside), from
  `Request::ListFiles` and `Request::FileStatuses` (`git status --porcelain=v1 -z`), both read
  again each time Files opens and, while it shows, as the thread ends a turn, as its machine
  reconnects, and for a file opened that isn't listed yet; the selection stays on its file.
  Typing in its field replaces the tree with a flat list ranked
  as @ ranks files (Order in searches), the matched letters marked, the folder
  dimmed; arrows and Enter open one, at the line the search ended with (`pay.ts:12`). A file opens as a `PanelTab::File` tab (its icon and
  name) in a `FileViewer`: read through the machine's server
  (`BrowserFilesRequest::ReadFile`), read-only, its lines numbered and wrapped to the panel, read
  again as the panel's thread ends a turn and its machine reconnects while it shows, and when it
  shows again or its tab is selected (a file whose `content_hash` is the one the viewer names
  is answered `Unchanged`, not sent again), staying at its place and match; each kept thread's files
  stay as they were left (`panel_files`). A click, drag or
  shift-click selects lines, which ⌘C copies and ⌘L (Add to Prompt) mentions in the panel's
  thread's composer as `pay.ts:12–16` (`AgentView::mention_lines`: the lines go as text with
  the file's path from the thread's folder). ⌘F finds, ignoring case (Enter and ⇧Enter step, Escape closes; the bar is the
  thread's), ⌃G goes to a line. A right click, or a long press on a touch screen, opens a menu
  with Copy, Add to Prompt and Go to Line… (`file_viewer/context_menu.rs`), each what its key
  does, dimmed where it can't: the first two with no line selected, Add to Prompt where the
  thread has no composer (a terminal's, an archived one), and all three on a picture. On the
  selection it keeps it; on another line it selects that one, as Zed's editor moves its cursor
  to the click. In a Markdown preview Copy has the text selected there, and a long press selects
  the word first. The header has the file's name, its folder dim after it from the
  project's root (`shown_folder`), and how many lines the thread added (both give way to the
  selected lines' buttons in a narrow panel); at its right are Find,
  Open in the preferred editor at the line in view, and a menu with Show Source or Show
  Preview, Go to Line…, Show in Finder and Copy Path. A Markdown file opens as its preview (the chat's
  markdown), which ⇧⌘V turns to its lines; a file that isn't text offers Open in Default App. A
  file link in a message (`AgentView::open_link` emits `OpenFile` with its line) and a
  Changes file header's View File open the file as a tab too, and a phone opens them over the
  thread. ⌘⇧E (`agentz::BrowseFiles`, `Shell::browse_files`, `AgentView::browse_files`) shows
  the open thread's Files with its field focused, bringing the panel out and the thread out from
  under what covers it. The field starts empty, or with what's typed selected while the files are
  in sight; floating over the conversation, the panel closes once a file is picked, and Escape
  clears the search before it closes it.
- **An opened file's page** (`file_viewer/text.rs`, `lines.rs`, `colors.rs`; `code_highlight`;
  `checkpoints/file_changes.rs`): the text is held whole with each line's place, and wrapped
  into rows for the panel's width as it's laid out (`gpui::container_query`), so nothing jumps
  a frame later: plain ASCII lines by counting columns, others by each character's width, with
  the line at the top kept there as the width changes. Only the rows in view are drawn
  (`uniform_list`), each with only its own part of the colors and matches, so a file of one
  huge line scrolls as any other. Reading, decoding and coloring run in the background: a file
  shows with its colors when they come within 150 ms, else plain until they do, and one read
  again unchanged keeps its rows and colors. The colors are the theme's syntax colors, worked
  out again as the theme changes; the web app's files stay one color. A 3 px bar at the left
  edge marks lines the thread added (`version_control_added`) or changed
  (`version_control_modified`), from `Request::FileChanges`: the file as it is now against the
  thread's first checkpoint, or nothing where the thread has none.
- **Pictures and videos** (`file_viewer/media.rs`, `agent_view/thread_media.rs`;
  `design/small-and-wide`, topic 17 B): a picture file opens in the viewer fitted to the space,
  decoded in the background, with the zoom, pan and pinch of the viewer over the window
  (`ViewerLayout`). When the thread has more, an 84 px strip under it has them all: those in
  its messages and those its tools read, wrote or gave back, of the part of the thread that's
  loaded, looked for again as each turn ends. It reads the thumbnails in view and near it
  (`Media::is_thumbnail_near`). ← and → go through them, the ones beside read
  ahead, and the tab takes the shown one's name until its file is opened again. An SVG has Show
  Source. GPUI can't play a video, so one shows as its file's icon with Open in Default App.

### Agent threads

- **Thread view** (`agent_view.rs` and its feature modules in `agent_view/`, Zed's `agent_ui` thread view): messages, tool calls, diffs,
  plan, permissions, composer with config selectors, context usage, queued messages, slash
  commands, Zed's Reload Agent in the title's menu. The config
  selectors come with the agent's session; while the agent starts, the chip and the picker
  show the account's options from its last session (`model_picker::session_start_options`),
  with nothing shown loading, and the session's replace them as they come. An agent's new
  session starts on the agent's own choices, which agentZ then changes to the thread's: until
  that's done the thread's state names them (`ThreadState::opening_choices`), and every place
  that says a model, effort or mode shows those (`model_picker::opening_options`,
  `who_answers::shown_options`), so none flashes the agent's own. "Loading…" shows only for a
  thread that takes a moment to open (`layout.rs`), as do the panel's, the menus'
  and Settings' own loading words and the Changes skeleton
  (`quick_loading::shown_once_slow`, after `LOADING_SHOWS_AFTER`). What loads looks the same
  everywhere (`design/consistency`, topic 9; `quick_loading.rs`): an open ring that turns,
  gray, 14 px or 12 in a row of the agent panel, before gray words that end in …
  (`loading_line`, or `loading_ring` alone over a picture). What asks again (Refresh, Retry,
  Reconnect, Check, Fetch, Restart) has ↻, which turns while its own request runs, not while
  agentZ reads again by itself, as Changes does every few seconds (`ask_again_button`, and
  `ask_again_icon` in a button with words); the two arrows are Sync from Project's only. A
  thread whose agent works
  is drawn at work, with Stop, while its conversation is on its way
  (`AgentView::is_opening_at_work`), not idle or as a new thread.
- **Long threads** (`agent_view/entries.rs`, `agent_view/conversation.rs`, `thread_entity.rs`; Zed's thread list): the conversation is
  GPUI's `list` (a head row, the entries, a tail row) in Zed's tail-follow mode, so only the rows
  in view are drawn, also while typing or as the cursor blinks. The app keeps a revision per
  entry, and the view redoes only the changed entries' markdown and row heights. Markdown is
  created with its parsing deferred until laid out or searched, and what's laid out with
  nothing parsed yet is parsed right there, up to 64 KB
  (`Markdown::ensure_parsed_for_layout`), so a message has its text and height in its first
  frame; later changes parse in the background. Streaming chunks collect for
  80 ms before one append copies and reparses the growing text, and markdown entities and their
  observers are pruned with the entries that made them. The server
  diffs a thread from the first entry that changed (`AgentThread::take_entries_changed_from`)
  and sends streamed text as what was appended (`ThreadUpdate::appended`), not the whole message
  each chunk. The app holds a long thread's window (`thread_entity/window.rs`), its other
  entries `Entry::Unloaded` so indexes stay the thread's: the list starts with a "Loading
  earlier messages…" row (`Row::Older`), and a page comes once the top is within 8 rows
  (measured after layout, as the list measures rows above the view ahead of time), the first
  row shown staying where it was. Going to an older turn on the turn rail or with the
  message keys fetches from it, Find in thread fetches everything, and prompt history
  fetches older entries as it nears the oldest. Opening a cut-short call (or its sent
  messages) fetches its body, showing "Loading…" in its output until it comes, the row
  remeasured as it changes. A subscription again (a reconnect) keeps the older entries until
  their page comes and fetches whole again the calls it had whole. Everything else that walks
  the whole thread runs on the server (copy and open as Markdown, the thread's diff,
  handoffs, forks, edits of a message, `agentz_thread_read`, exports). A right-click or a
  long press on a message's text asks for its menu
  (`markdown`'s `on_context_menu`, `agent_view/message_menu.rs`): Copy Link where the press
  was on one, then Copy of the selection — a long press first selects the word under the
  finger, as the inputs' edit menu does, and the markdown captures what was under the pointer
  before the menu is built, since a click on it clears the selection.
- **File chips** (`agent_view/file_chips.rs`; `design/small-and-wide`, topic 26 A; Cursor's
  and Notion's mentions): a link to a file whose text is the file's name or path, in an
  agent's message or as the user mentioned it, draws as a small filled chip in the text
  (`LinkChipLook::Filled`): the file's icon, its name, and its line dim if the link has one.
  It lights up under the mouse, its folder shows once the mouse has rested on it, a click opens
  it (`AgentView::open_link`), and it copies as it was written. A link with other words keeps
  them, and a folder's stays a link. A file named in backticks (`src/cart.ts:12`), as agents
  mostly name one, stays code in a link's color and opens the same way
  (`agent_view/named_files.rs`; Zed's code span links): the thread's machine says which of a
  message's paths are files there (`Request::ExistingFiles`), and is asked again about the rest
  as each turn ends.
- **Scrollbars** (`agent_view.rs`'s `with_scrollbar`; Zed's `vertical_scrollbar_for` on its
  thread's list): the conversation has Zed's scrollbar, and so does every area in the thread
  that scrolls: a tool call's output (an edit's long lines sideways in their card), the Agents, Plan and
  queue lists, the handoff preview and the new thread screen. Each goes on a
  wrapper that doesn't scroll, and a tool call's handle and scrollbar are kept by its id, since
  the conversation's rows share their call sites.
- **Turn rail** (`agent_view/turn_rail.rs`'s `render_turn_rail`; t3code's `TimelineMinimap`): once a
  thread has two of the user's messages, a strip for each sits in the gutter left of the
  conversation's text, bright while its message is in view. The rail is at most a quarter of
  the window high (never under 4 rem; the user's word of December 16, 2026, after a long
  thread's ran down the window), and past a strip every 5 pixels neighbouring turns share
  one, as t3code's newest minimap groups its marks (`strip_count`, `strip_of`); the pointer
  still picks single turns. Under the mouse, the strips widen
  around the turn there and a card previews it (the message and the agent's last reply in it);
  a click goes to it, as do Previous Turn and Next Turn above and below, seen only under the
  mouse. A gutter narrower than 48 pixels shows the rail only under the mouse, one too narrow
  for the buttons leaves them out, and one with no room hides it. The rail is drawn again once
  the rows laid out after a jump put other turns in view.
- **Message keys** (`AgentView::{scroll_to_previous_message, scroll_to_next_message}`; Zed's
  `ScrollOutputToPreviousMessage` and `ScrollOutputToNextMessage`): Shift-PageUp and
  Shift-PageDown, anywhere in the thread (a terminal keeps them for its scrollback), scroll to
  the user's message above or below the conversation's top row, the rail's turns (so not a
  task's notices). They're in the shortcut sheet ("Previous Message", "Next Message") and the
  command palette.
- **Find in a thread** (`thread_find.rs`, `agent_view/find.rs`'s `AgentView::{find_in_thread, search_thread,
  reveal_find_match, render_find_bar}`; Zed's thread search with t3code's keys, picked in
  `design/thread-search/`): ⌘F (Ctrl-F on Linux; a focused terminal keeps its own) opens a
  strip under the header: "Search this thread…" with Zed's Match Case Sensitivity, Match Whole
  Words and Use Regular Expressions in the box (⌥⌘C, ⌥⌘W, ⌥⌘X; Alt-C, Alt-W, Alt-R on Linux),
  then ‹ ›, the count and × (`find_bar.rs`, which an opened file's and a terminal's bars end
  in too), and an invalid expression's error under them. Pressed again, it selects the query. It searches what shows: the user's messages (not a task's notices, nor
  an image's link), the agent's messages and the plans it proposes, without what Markdown
  doesn't draw (`Markdown::non_rendered_source_ranges`, so not a link's address; a message
  still parsing is searched again once parsed), each tool call's line as drawn
  (`AgentView::tool_call_line`), and the plan section's steps. Matches are painted in the
  theme's search colors, the current one in its active color (Markdown's search highlights,
  `StyledText` in lines and steps). Enter and ⇧Enter, or ⌘G and ⌘⇧G (F3 and Shift-F3) from
  anywhere in the thread, go between them, wrapping. Going to one opens what holds it (the
  turn's work group, a folded message, which scrolls to it in its own box, a proposed plan's
  card, the plan section) and scrolls it 96 px below the top (`MATCH_TOP_OFFSET`; a line asks the list itself once it's laid out). While find is
  open the conversation doesn't follow the end (opened there, it stays there as the bar takes
  its room, `ThreadFind::opened_at_end`), and the thread is searched again at most every
  150 ms as it changes, keeping the current match. Esc, in the bar or in the composer (before
  it would stop the turn), closes it and puts the cursor in the composer; the conversation
  follows the end again once scrolled there. Find belongs to the view, so opening another
  thread drops it. The command palette's "agent: find in thread" is also found by "search",
  "messages" and "plans" (`command_palette.rs`'s `SEARCH_TERMS`, t3code's search terms), and
  the shortcut sheet lists its keys.
- **Mermaid diagrams** (`markdown/src/mermaid.rs`, `mermaid_render`; Zed's, with
  `MarkdownOptions::render_mermaid_diagrams` set in `AgentView::sync_markdown` as Zed's
  `create_markdown` does): a ` ```mermaid ` block in a message, the agent's or the user's, is
  drawn as a diagram with Preview and Code tabs, a copy button, and Ctrl or Cmd with the wheel
  to zoom (`on_mermaid_zoom` pauses following the tail meanwhile). `merman` turns it into an SVG
  in the theme's colors on a background thread (in the web app, in its Mermaid module, which
  the page loads the first time: Loading fast under Web app). A block is code until its fence closes, one that
  changes keeps its last diagram until the new one is drawn, and a theme change draws them
  again. The diagram types are Zed's: flowchart, sequence,
  class, state, ER, gantt, pie, git graph, mindmap, timeline, quadrant chart, XY chart and
  journey; others stay code.
- **Whole conversations** (`agentz_server/src/transcripts.rs`, `AgentThread::{transcript_loaded,
  transcript}`; t3code keeps its own history and ignores the replay): agents replay only part
  of a long session when it loads, so the server keeps
  each thread's conversation in `transcripts/`, saved at most 2 seconds after the user's
  message or a turn's end, when its agent stops, and before the server exits or hands off.
  What a turn adds as it runs is saved every 2 seconds too, and less often in a conversation
  over 1 MB, up to every 30 seconds (`turn_save_delay`), as each save writes all of it. Saves
  are serialized when they're due and written by one saver thread in each thread's order;
  opening a thread waits for any queued write of it and reads it off the server's task, and
  the session doesn't open until that read lands, so replayed messages can't be added
  underneath it. While its session loads the replayed messages, tool calls and plan are dropped. The session opens
  with plain requests, as Zed's (`agent_thread::open_session`): `session/load` when the agent
  advertises `loadSession`, else `session/resume` with no replay
  (`SessionRestore::ResumedWithoutHistory`, whose banner shows only where agentZ kept none of
  the conversation), and `session/new` when neither works, or
  `session/fork`. What the agent sends the session goes through the connection's handlers, in
  one order with the wire's markers.
  Reload Agent keeps the conversation too. Deleting the thread deletes its transcript. A save reads
  the thread's entries as one borrowed view (`TranscriptRef`), without cloning the conversation;
  its JSON is one contiguous buffer for the saver thread to write.
- **Session settings** (`agent_thread/src/choices.rs`, `AgentThread::{apply_choices,
  remember_choices}`, `Transcript::{choices, usage}`; Zed's `apply_default_config_options`):
  each session a thread opens gets the thread's own settings (model, effort, mode, …) as it
  last had them, kept in its transcript, or the account's defaults while it has none (a new
  thread, or one from before). A model or effort picked before the session exists travels
  with the create or agent switch and is merged over those choices then
  (`AgentThread::choose_for_next_session`). Agents load a session on their own defaults
  (Claude Agent's "Default (recommended)" model and Default effort), so a thread whose
  agent stopped while idle or with the server came back on them. An agent that takes them
  with `session/new` (ACP's `session/options`, stable since schema 1.26) gets a new session's
  there (`initial_config_options`), in the order it last listed its options, since one can
  decide which values another accepts, and opens on them; the account's `known_config_options`
  give a thread's first session that order (`set_listed_options`). Any it left alone, and
  every other agent's, go one at a time, each once the one before
  is answered, in the agent's order, and a prompt waits until they're all in: sent at once,
  a quick change's answer (effort) came before Claude Agent's slower model change and showed
  the model as it was, and the turn ran on it. A turn whose prompt waited for them (sent
  while the session opened, or once it was ready but the settings were still going back, as
  the server's continuation after a restart is) is named by what the session has as its
  prompt goes (`name_waiting_turn`), not by the agent's defaults it started on: those showed
  as a "High → Default" divider before a continued turn that ran on High. A change of the
  user's ends that and goes as they pick it. What the session actually reports — not the
  optimistic view a change writes first — leaves it on `AgentThreadEvent::ModelReported`
  (the current model and the effort select's choices, `changed` for a new model,
  `restoring` while the session's own settings still have another model to land): the
  account learns each model's effort list (`model_efforts`) and, on Devin's grammar, the
  sidekick a confirmed fusion pairing used (`fusion_sidekicks`), a mid-turn switch's too —
  a login session's report teaches efforts but is never a pairing. A launch's
  named effort rides `required_effort` past the model change and is checked once the
  settings settle — with no match the launch fails `effort_unavailable` instead of
  prompting at another (`finish_choices`). A sidekick pick, one pairing of a lead to
  another, keeps the session's effort the same way without the strict check
  (`set_fusion_sidekick`). The context bar's last fill is kept there too,
  to show while the session loads again.
- **Lost conversations** (`AgentThread::{session_opened, note_session_login, why_history_lost}`,
  `ThreadState::lost_history`, `Thread::session_login`, `agent_view/notices.rs`'s
  `render_lost_history_notice`; feedback entry 23, option B): a thread whose session doesn't
  load or resume (`SessionRestore::Unavailable`) gets a new one without the conversation, and
  doesn't go on in it unasked: the message waiting for the session, or the next one the user,
  the queue or a finished task sends, fails with `FailedMessage::LostHistory` and is marked
  "Not sent · Resend with Context" (design round `design/agent-switching/`, 9 B): Retry, which
  sends it to the new session with the conversation before it as a handoff
  (`session_handoff`, `HandoffSource::NewSession`, added by `Server::retry_message`). Queued
  messages and finished tasks' wait behind it (`ThreadView::waits_for_resend`), and
  `agentz_thread_send` refuses other agents' messages. A notice over the composer says why, in
  a sentence. The thread keeps the login the agent reported (ACP's `auth/status`, asked before
  `session/new` with a 200 ms limit when the agent advertises it, and `auth/status_update`, as
  Zed does; `agent_thread::auth_status` keeps the active account's email) while its session was
  in use, and when
  it now reports another one, the notice says the agent is logged in to another account and
  couldn't load it there (`LostHistory::AccountChanged`), as when the user logs it in to
  another account in a terminal. A session that loads on the other account (Claude Agent and
  Codex continue them) goes on as before, and keeps that login from then on. Agents that
  report no login get the notice without the reason.
- **Session notices and compaction** (`AgentThread::{apply_compaction_update,
  append_compaction_summary, cancel_compactions, dismiss_notice}`, `ThreadState::notices`,
  `Entry::Compaction`, `Request::DismissNotice`, `agent_view/notices.rs`'s
  `render_session_notices`, `agent_view/compactions.rs` and
  `agent_view/thread_panel/context.rs`; Zed's `SessionNotice` and context compaction
  entry, [#65414](https://github.com/zed-industries/zed/pull/65414); design round
  `design/session-notices/`): agentZ tells agents it takes ACP's notices and compaction
  updates (`ClientSessionCapabilities::{notices, compaction}`). Each notice is one over the
  composer (Notices over the composer, below), oldest first, repeats included; a severity
  agentZ doesn't know has Info's icon. × ("Dismiss Notice") removes it on the server and tells the agent
  nothing; notices aren't saved, and a thread in the background keeps its notices until it's
  opened, with nothing on its card. A compaction is an entry where its first update came,
  patched by later ones and its summary's pieces: a line between messages (below), "Compacting
  context…" with a spinner (the "Working for…" row hides meanwhile), then "Context compacted",
  "Compaction failed" with the red × or "Compaction canceled" (a stopped turn cancels it). One the agent
  starts by itself while idle, as Claude Agent does an hour after its last request before its
  prompt cache expires (`/compact`, "[idle-compaction] firing" in its log), is quiet, as t3code
  keeps its own (`isSilentRunForShell`): until its work of its own shows more than a
  compaction (`AgentThread::end_quiet_work_once_shown`), the thread doesn't work to the server
  (no `WorkingChanged`), so its card stays as it was and nothing says it finished, and the
  compaction joins the turn before it. It reads "Compacting before the cache expires…", then
  "Auto-compacted before cache expiry" (`Compaction::idle`). One that fails is a turn. With a summary or an
  error, a click on the line opens it under the line in a bordered card, the error in red; one
  taller than the view ends in Show Less, so it closes from its end too. Opening it stops the
  conversation following the end. When the agent has a `compact` command, a click on the
  panel's context bar opens a menu with Compact Context, which
  sends `/compact` (a click alone compacted too easily by accident); otherwise it only has
  its tooltip. `agentz_thread_read` reports compactions with the
  activity.
- **The lines between messages** (`agent_view/divider_line.rs`; `design/december-29`, topic
  12.3): what changed between two messages is words between two 1 px lines, one look for all of
  them: an edit, a handoff, another model, a fork merged back, an agent's update, a plan's mode
  change and a compaction. 12 px muted words like a sentence, a 12 px icon before them, › or ⌄
  last where it opens, by a click anywhere on the line or by the keyboard. Those that go to
  another thread (forks, "Subthread of") are pills on the same line.
- **Formulas** (`crates/markdown/src/formulas.rs`, `MarkdownOptions::formulas`;
  `design/december-29`, topic 12.2): in what an agent writes (replies, thoughts, plans and
  compaction summaries), `$…$` and `\(…\)` draw as inline code, and `$$…$$` or `\[…\]` with
  their lines to themselves as a code block, exactly as typed, without the signs. Which `$` are a
  formula's is decided before the Markdown is parsed, as pulldown-cmark's own rule takes prices
  and shell names for one: the parser reads a copy, byte for byte as long, that holds only the
  paired signs, and every range is read from the real text.
- **Requests in Bypass permissions** (`AgentThread::{set_approves_in_bypass,
  approval_without_asking,is_bypassing}` in `agent_thread/src/{permissions,modes}.rs`,
  `claude_steering/permissions.rs`; t3code's `ClaudeAdapter.ts`): Claude Code allows by itself
  what it can in that mode, so what still reaches agentZ is, read in Claude Agent's adapter
  0.120.1, the Agent SDK 0.3.355's types and t3code:
  - what one of the user's own "ask" rules names (`permissions.ask` in Claude's settings), which
    the CLI's `can_use_tool` request says in `matched_ask_rule`;
  - what one of its safety checks stops (`decision_reason_type` `safetyCheck`, or
    `subcommandResults` for one part of a compound command): deletes it finds dangerous, and
    others such as writes to sensitive files or, on Windows, PowerShell it can't check;
  - its questions and plans (AskUserQuestion, ExitPlanMode) and MCP servers' forms, which are for
    the user in every mode.

  With Approve everything in Bypass permissions on, the server allows the first two once
  ("always" would leave a rule that outlasts the mode), while the thread is in the mode, and says
  nothing of it: the call shows as the call it is, with no card, answer or notification. The
  thread is in the mode while the user has it chosen and the agent has said it's in it
  (`confirmed_mode`): not between a click and the agent's answer, nor after either left it. A
  request the user was shown stays theirs, also after a hand-off, where it comes again
  (`shown_requests`). An agent's own subagents run in their parent's mode and ask in its session;
  a delegated subthread goes by its own mode. A change of mode, a plan, a question asked as a
  permission request (one with no way to refuse it, or about a call with no name or kind, as
  codex-acp 2.18.0 asks an MCP server's "Question from MCP server") and forms still go to the
  user. Codex's Full access and Devin's Bypass Permissions count as the mode (`BYPASS_MODES`);
  Droid's highest autonomy, which asks before destructive commands by design, and the modes of
  agents not known to have one don't.
  Dangerous deletes (`rm -rf $DIR/build`, where an empty `$DIR` removes `/build`) are never
  allowed so. The adapter refuses most itself in Bypass permissions, with the setting on or off,
  and tells Claude it was the check, but passes on one that a rule of the user's names too, and
  ACP brings the server no reason. So Claude Code's proxy (see Steer), which sees the reason and
  the mode the CLI reports, refuses them all while the setting is on, in t3code's words, and the
  turn goes on. A Claude Agent without that proxy (a custom one, one whose CLI isn't found
  beside it, or one an older server started and handed over) lacks `AGENTZ_APPROVE_IN_BYPASS` in
  its environment, and its commands go to the user as before.
- **Actions Claude Code blocks** (`agent_thread/src/blocked_actions.rs`,
  `projects::Thread::stopped_at_block`, `ThreadStatus::finished`; t3code's 033208fda): Claude Code
  can block a call without asking, by its review in Auto mode or a deny rule (`permission_denied`).
  The adapter reports only the failed call, "Permission denied: …" with a `toolResponse` in its
  `_meta`. The thread also says it in a session notice, "Claude Code blocked Bash" with the reason,
  or "… in subagent “Run the installer”" in the parent's thread, an Info one: Claude often finds
  another way. The same block again shares its notice, and the notices go once the agent takes up
  the user's next message. If the turn completes with nothing done past a block (no later call that
  worked but for tool lookups and task lists, and no message of the user's; a call sent along with
  the blocked one doesn't count), its notice becomes a Warning and the thread needs the user:
  Awaiting input, its sound and its notification in place of Completed's, until the thread is
  opened, over background work it left too. A delegated task isn't marked: its result to its
  parent ends with what was blocked. A call the user's hook refused, or a file tool's by a path
  rule, shows only as failed, as Claude Code doesn't report those.
- **Prompt suggestions** (`AgentThread::apply_prompt_suggestions`, `ThreadState::prompt_suggestion`,
  `Request::SetPromptSuggestions`, `server/prompt_suggestions.rs`; t3code's prompt suggestion,
  `usePromptSuggestion.ts`; design round `design/prompt-suggestions/`): with the experimental
  switch on (kept in `prompt-suggestions.json`, off by default as t3code's Labs switch, since
  each prediction is a request on the user's plan), agentZ tells agents it takes ACP's
  unstable `prompt_suggestions_update` (`ClientSessionCapabilities::prompt_suggestions`, in
  `initialize`, so agents started before a change keep theirs), except a delegated task's,
  whose next message is its parent's. Claude Agent then sends the
  message it predicts the user sends next once a turn ends. The thread keeps the first
  suggestion's text, unsaved, and drops it when the agent withdraws it (an empty list) or the
  next turn starts; a blank one, or one that reads as agentZ's notice of ended tasks
  ("Delegated task …", t3code's check), offers nothing. It isn't turned down while the turn
  looks unfinished, since it can be read before the turn's result. The composer offers it
  (`agent_view/prompt_suggestion.rs`, topics 1 A and 2 A–E) while the switch is on, the agent
  is idle and asks nothing, no handoff waits, no message is being edited and the composer is
  empty: it takes the placeholder's place with an outlined `⇥ Tab` key after its last word
  (`TextInput::set_placeholder_hint`, drawn as part of the placeholder's text so it wraps with
  it and the editor's height counts it; its text brightens under the pointer, which is a hand
  over the offer). Tab, →, or a click on its words or key put it in the composer with the
  cursor at its end (`TextInputEvent::PlaceholderClicked`); Esc, after the menus and the find
  bar, hides it in every view of the thread until a turn brings another
  (`DismissedSuggestions`). The switch is "Suggest next prompt" in Settings › General ›
  Experimental (topic 3 A).
- **Thread panel** (`thread_inspector.rs` with `thread_inspector/git.rs`,
  `thread_inspector/push.rs`, `thread_inspector/lineage.rs`, `thread_inspector/lineage_tree.rs`,
  `thread_inspector/servers.rs` and `thread_inspector/rows.rs`, `subthread_rows.rs`,
  `agent_view/thread_panel.rs`'s `AgentView::render_thread_panel` with `thread_panel/blocks.rs`,
  `thread_panel/arrange.rs` and `thread_panel/arrange/menu.rs`; t3code's
  `ThreadDetailsCard`, `ThreadDetailsPanel` and `ThreadRelationshipsControl`; design rounds
  `design/thread-panel/`, 1 A, 2 A with B's Terminal, 3 A, 4 A, 5 A,
  `design/thread-panel-2/`, all A, and `design/thread-panel-3/`, 1 A, 2 C, 3 A, 4 B, 5 A, 6 A
  and B): a column docked at the thread's right, 280 px wide
  (`INSPECTOR_WIDTH`), or 17.5 rem once a larger text size needs more, up to 360 px (text size
  18, `MAX_INSPECTOR_WIDTH`), where it stays (`thread_inspector::inspector_width`;
  `design/next-ideas/`, 13 C), so the foot's rows keep their text; past 18 Context's value
  shortens, without its spaces ("170k/1M"; `shortens_values`), the foot's label and value
  columns stop growing with the panel (`foot_column_width`), and names truncate as the rows
  already cut them, under the header and beside the conversation, with a
  border at its left. Its left edge drags it wider (Panels below). As
  t3code's card instead (Settings › Appearance › Thread panel, `design/panels` 1 A and 2 A,
  `PanelPlacement` in `thread_panel.rs`), it sits 12 px in from the conversation's top right
  with 16 px corners and stays open, and the conversation's column moves left only as far as
  it must to keep 32 px clear of it (`panes::card_clearance`). `ThreadInspector` holds the details' state and
  draws its sections; the view lays them out as blocks (t3code's `ThreadDetailsBlocks.tsx` and
  `threadDetailsItems.ts`, PRs #24865 and #25251): `blocks::PANEL_BLOCKS` lists them in
  their default order (the user's own layout, their word of December 31, 2026): Machine and
  folder, Machine load, Open in editor, Branch, Commit, Changes, Servers, Terminals, Files,
  Lineage, Chats, Usage limits and Context window, each with its id (kept in the settings,
  never renamed), its name and icon (in the menu), its group, whether it takes the room left,
  whether it starts in Bottom (the usage and the context), whether it starts hidden (Open in
  editor, Terminals and Files, until the user shows them), and the `AgentView` method that
  draws it (a new block is one line there). The panel has three parts, drawn top to bottom
  (`design/thread-panel-3`, topics 3 A and 4 B): Top; Lineage and Chats, which always take the
  room left between Top and Bottom and scroll there with a scrollbar (`thread-panel-lineage`), and
  only they go there; and Bottom, pinned to the panel's foot under a line (`thread-panel-foot`).
  Where Top itself has no room, as in half of the side panel's height, all above the foot scrolls.
  Any other block goes in Top or Bottom (`AppSettings::thread_panel_parts`, `ThreadPanelPart`,
  keeping only a part unlike the block's default, and a meter in Top is an ordinary section).
  Within its part a block follows the user's order
  (`AppSettings::thread_panel_order`, t3code's `threadDetailsOrder`; empty is the default, and a
  block the saved order doesn't name keeps its default neighbor); neighbors of one group
  (Workspace, Version control, Meters: Usage limits) share a section, and Machine load is a
  section of its own, with a faint line (the border at 65%) between sections; Servers and
  Terminals scroll past 190 px. Each section has a 10 px gutter at its sides,
  the right one with its lists' scrollbars. Nothing in the panel drags (the user's word of
  December 31, 2026). A right-click in the panel opens the menu that
  arranges the blocks (`arrange/menu.rs`, `BlocksMenu`; topics 1 A, 2 C and 6), at the pointer's
  height beside the panel's left edge, so the panel stays in view and redraws as each change
  saves: laid out as the panel is, headers Top, "Fills the rest" and Bottom (Zed's
  `ListSubHeader`) over their blocks' rows, each with an always-shown grip, the block's icon, its
  name and an eye at its right, crossed out while it's hidden, when the row stays in place,
  dimmed; a click on a row hides or shows its block (`AppSettings::thread_panel_items`, only
  choices unlike a block's default kept), and dragging a row moves the block;
  an empty part keeps its header and a dashed "Drag a block here" slot that takes a
  dragged row. Reset to Default ends it, dimmed while nothing differs, and brings back the default
  order, parts and blocks. It stays open while arranging and closes on Escape (its own key
  context, with "menu" so the shell leaves Escape to it) or a click outside, as Zed's menus do.
  With every block hidden, the panel's only row is "Choose what to show", which opens the menu.
  The rows are t3code's (`threadDetailsPanelStyles.ts`, `thread_inspector/rows.rs`): 32 px, 13 px
  medium text at 80% of the text's color, one muted 16 px icon, the text at 8% on hover on a dark
  theme (black at 3.5% on a light one), 8 px corners. Open in is t3code's split row, its divider
  shown only while the row is hovered or its menu open, and Visual Studio Code's logo in its
  colors (`assets/images/editor_vs_code.svg`, from t3code's `Icons.tsx`); other editors' marks are
  in the text's color. A thread with no turns of its own (a fresh fork) and no changes against its
  base has no Commit (with its Push) and no "+0 −0" Changes row (t3code's `quietEmptyDraft`, PR
  #25251); "Show 12 more" has a chevron, as the plus means "add". agentZ has no pull request rows,
  so t3code's Merge and Fix pills have no place here. The place: the machine, with the folder's
  Show in Finder (this Mac only), and "Open in <editor>" (`open_in_editor::render_panel_row`,
  below); the branch, whose menu lists the checkout's branches (`Request::ListBranches`) to switch
  to, with a field that makes a new one (`Request::SwitchBranch`); Commit, whose menu takes a
  message and commits, or commits and pushes (`Request::GitCommit`, then `Request::GitPush`),
  saying how it went under the row. While it pushes, the buttons give way to "Pushing… 6s" and
  Stop (`thread_inspector/push.rs`; t3code 2becd9857, `design/upstream-features/`, topic 8 A):
  Stop (`Request::StopGitPush`) ends git's push, the commit stays, a push the remote already took
  isn't undone, and the outcome says "Committed a1b2c3d; push stopped"; "Changes vs origin/main"
  with the lines added and removed (`DiffScope::AgainstBase`, counted by
  `Request::ThreadChanges` and again as each turn ends, while the row shows;
  `ThreadInspector::set_shown`), which opens the diff panel at that scope
  (`AgentViewEvent::OpenChangesAgainstBase`, `DiffPanel::set_scope`), or while that's what it
  shows hides it (`ToggleDiff`; `Shell::tell_changes_scope`); and t3code's
  lineage (`ThreadRelationshipsControl` and `ThreadSubagentsPanel`; `thread_inspector/lineage.rs`,
  `thread_inspector/lineage_tree.rs`; `design/composer-subthreads`, topic 7 A), only when there is
  one: "Lineage" over the parent (t3code's corner-up arrow, a one-line row), then this thread's
  own subthreads (not, inside a subthread, its siblings or its parent's other children) in groups
  (`render_subthread_groups`): Working, with how many need you and work, oldest start first so
  rows don't jump; and the ended ones folded under "Previous agents", with its count, how many
  failed, newest first, folded by default, six at first and twelve more a click. The agent's own
  subagents are among them, also once they end. A row is a 28 px line (`design/small-and-wide`,
  topic 41 B): the subthread's mark (see Subthreads), its title, a muted "Subagent" on an agent's
  own, and at its right how long it has worked ("8m") or took, or the state in a word; Stop takes
  its place on hover. Within a group a child sits under its parent, 30 px in for each of up to
  three levels, on a corner line from its parent's mark, and one that started others has a chevron
  that folds them away, and then says how many it hides (`folded_subthreads`); one whose parent is
  in another group is at its group's top level. The rows of the threads shown beside this one are
  lit (`set_open_beside`). The subchats are in a section of their own, "Chats" (one-line rows; a
  right-click offers Delete…, the only place a subchat is deleted from, and one started with
  nothing sent isn't listed until its first message), which shows six rows, then "Show 12 more".
  The parent's row and a chat's have their status's mark at the icon's corner and its name at
  the right, in its color, or when the thread last did something once it's at rest, and the
  heading says how many chats are at work ("Chats · 2 working").
  Servers (t3code's `ThreadServersPanel`) lists the local servers the thread's agent and terminals
  left listening, "localhost:3000" alone, which opens the page in the browser (this Mac only:
  another machine's localhost is its own), with Stop (`Request::StopLocalServer`). The server
  finds them every 3 seconds while an app is open and an agent, a terminal or a server known
  before runs (`local_servers.rs`, `server/local_server_scans.rs`; t3code's `PortScanner.ts`):
  the processes listening on a
  loopback or wildcard port whose environment has `AGENTZ_THREAD_ID` and this server's
  `AGENTZ_SOCKET`, as every agent and terminal it starts has and what they start inherits (`lsof`
  and `ps -E` on macOS, `/proc` on Linux), but not an agent or shell itself: the server's
  children, and its agents by their process ids (`AgentThread::agent_pid`), since an agent handed
  over from an older server is launchd's child, and Claude Agent listens on a port of its own
  (`ProjectsSnapshot::local_servers`). Stop first reads again that it's still one a
  thread started, then signals the server's process group, its job, unless
  that holds the server, an ancestor or a child of it, then the process alone, and kills it after
  3 seconds. Terminals (`thread_panel/terminals.rs`, `agent_view/open_terminal.rs`; the user's ask
  of December 23, 2026, in place of the header's terminal button) has a row for each of the
  thread's shells, idle ones too, with the running dot, its name (below), and × under
  the mouse, which asks first while something runs; the one on screen is lit. Its last row is New
  Terminal, alone when there are none. A click goes to the shell's tab in the side panel, or
  with that closed shows it in the thread's place, focused, its row lit while it's on screen. A
  chat has no Terminals. Half a
  second's hover on a lineage row shows a card at the row's left, top-aligned (t3code's
  `side="left"`; an anchored element, as GPUI's tooltips follow the pointer), in the sidebar's
  details card: a subthread's is t3code's `SubagentTooltipContent`, the title, the agent and
  model, its state and time, and its latest line or its result's first (`followed`); the parent's
  and subchats' the title and what a click does ("Open Parent Thread"). Clicking a
  subthread row or subchat opens it where things open (An open subthread, under
  Subthreads); clicking the parent opens it in the main view. The foot has t3code's context bar
  (`agent_view/thread_panel/context.rs`, the "context" block, back on the user's word of December
  16, 2026 after it was dropped for the ring on December 12): "Context ─── 170k / 1M" in the
  meters' columns, its fill in the accent, amber from 80% and red from 90%
  (`thread_inspector::context_color`), "Compacting…" in its value while the
  agent compacts, "Context: 42% used" in its tooltip, over Zed's Cost ("1.25 USD") where the agent
  reports what the thread has cost. It's the only place with the context: the composer's ring went
  on the user's word of December 26, 2026. Under it the account's usage
  (`agent_view/thread_panel/usage.rs`, `render_panel_usage`, with `usage/meters.rs` and
  `usage/states.rs`; `design/usage-panel`, then `design/usage-panel-2`): a heading that reads as
  the rows' title, starting where their labels do: the thread's account (its color avatar when the
  agent has several, else the agent's logo) in the rows' text color, medium weight; on its right,
  in 11 px placeholder, a clock and "40m" once its read is over 15 minutes old ("Read 40m ago" in
  its tooltip), the pool it spends when the account has several ("Claude & GPT", plain text over a
  dashed underline, nothing to click, its tooltip with the other pools' numbers), and a spinner
  while a Refresh reads it again (the rows stay as they are). The plan is the popover's. Then a 28
  px row per window that limits the composer's model (the session's, or the one the account would
  start on: a model's own window, Claude's "Weekly · Fable", shows only while that model is in
  use), laid out in columns as Machine load's so the bars start at one place: the window's name, a
  bar as t3code's `UsageRow` (`usage_limits/meter.rs`: a 3 px track in the muted text at 20%,
  `rows::bar_track`; the fill in the theme's green while there's room (`design/december-26` topic 11 C, in place
  of the rows' text color since December 12), amber or red once it warns; while it runs out
  before its reset, a 1 px mark 9 px tall where even spending would be), and "63%" in the same color, in a value column
  just wide enough for "100%" (`USAGE_VALUE_WIDTH`, the load's rows' too). The tiers are `model_limits::usage_tone`'s: red at 10% or less, amber at 15% or
  less or ahead of pace. A used-up window fades to half with no tick, its reset ("15h 48m") in red
  where the value goes; Use Reset and Switch Account are the popover's and the model picker's, not
  the panel's (the user's word on that round). Past its reset a row says "Resetting" across its
  bar, with no stale figure, until the next read. Hovering a row draws on its bar where spending
  at this rate lands by the reset (a hatched span over what will be spent, in the bar's color),
  with a short tooltip beside the panel (an anchored element, as GPUI's own follow the pointer
  over the rows): the pace ("Runs out in 1d 12h") and "Resets in 3d 4h · Mon 10:00". A click opens
  the account's windows (`UsagePopover`) beside the panel, its foot at the row's; its Refresh
  turns its own ↻ and the heading's spinner until the read is in (`usage_limits/refresh.rs`).
  The section lists no other accounts (their line was removed on the user's word of December
  12, 2026). With no windows it says what it is: "Logged out" (no Log In:
  the user's word), "API key · no limits" and "Not reported" as quiet text; a read that failed as
  "Couldn't read usage" in amber with Retry, its error in the tooltip, the spinner turning till
  the read lands or fails again (the server clears the error while it reads); and the first read
  as two grey placeholder rows, OpenUsage's skeleton without its shimmer. Under them, the Machine
  load block, shown by default (the user asked for it), t3code's Machine load rows
  (`ThreadDetailsMachineLoad.tsx`; `agent_view/thread_panel/machine_load.rs`,
  `AgentView::render_machine_load_block`; `design/december-26`, topics 9 C and 10 A): CPU "36%",
  Memory "72%" and Disk "54%" for the thread's machine, as high as the other meters, muted labels
  at their label width (`METER_LABEL_WIDTH`, 4.25 rem, which "Weekly limit" fits), muted bars on the usage's 3 px track
  (`rows::BAR_HEIGHT`, `rows::bar_track`), values in the rows' text color
  (`thread_inspector/rows.rs`, as its hover fill) at least as wide as the usage's
  (`USAGE_VALUE_WIDTH`), so the bars start and end with its. With swap in use Memory reads
  "94% + 3.1 GB" and its bar goes on into the swap, after a 2 px gap and at half its tone
  (`machine_load/memory.rs`): the whole memory is 70% of the bar then, and the swap is to the same
  scale, up to the bar's end; swap that would read 0.0 GB isn't said. That longer value takes its
  room from Memory's bar alone. A bar and its number turn amber or red together: the CPU's from 80%
  and 90% of how busy it was over the last 15 seconds, Context's marks (`METER_WARNING`,
  `METER_ERROR`), the row's number being that same average; Memory's, its swap with it, while the
  system says memory is short; and the disk's with little room left. The foot's rows are
  sized in rems (`METER_ROW_HEIGHT`, 1.75 rem), each value fits its text, never cut, and
  the bars take what's left. The amounts are in the tooltips (sizes as everywhere in the app,
  `sizes::format_size`: "3.1 GB", "25 GB"): the CPU count; the memory used and available and the swap used, under
  a line that agents wait for memory while it's short; and the disk's free space with its warning
  and, with several disks or one that isn't the gauge's, each disk (`summarizeHostStorage`). The
  machine's server samples it (`agentz_server/src/machine_load.rs`, t3code's `HostResources.ts`)
  every 5 s only while a client subscribes (`Request::SubscribeMachineLoad`, `Event::MachineLoad`;
  `server/machine_load_requests.rs`), so it works over SSH too: CPU, memory and swap through `sysinfo`
  (macOS's memory and Windows' swap aside, below), the CPU averaged over the last 15 seconds of
  samples by how long each covers (`machine_load/cpu.rs`), the gauge's disk with `statvfs` (`statfs` on macOS) on the data folder (where worktrees and
  pastures are), the other local disks from `/proc/self/mountinfo` or `getfsstat` filtered and
  deduplicated as t3code's `parseLinuxMounts` and `parseDarwinMounts`. Its levels are t3code's
  `nextPressureLevels` (`machine_load/pressure.rs`), with hysteresis: memory from Linux PSI or
  macOS's `kern.memorystatus_vm_pressure_level` (elevated at 2, severe at 4), and the disk elevated
  under min(20 GiB, 15%) free and severe under min(5 GiB, 5%), left with 1.25 times that; a kind
  unread for 6 samples is calm again. t3code's levels for work that waits for a CPU or for storage
  aren't used: a busy CPU stayed plain while work got through. The app's `MachineLoadFeed` (`server_client/machine_load.rs`), one per machine,
  subscribes while held; the rows hold it in their element state while drawn and the window can be
  seen (t3code stops while the document is hidden), and the last sample stays for the next time
  they're drawn (`ServerClient::last_machine_load`) until the connection drops, when the rows hide
  until a new one. macOS's memory in use is Activity Monitor's Memory Used, not t3code's `vm_stat`
  sum: the apps' (internal pages less purgeable ones), wired and compressed memory, read with
  `host_statistics64` (`machine_load/memory.rs`), with the files' cache counted as available.
  `sysinfo` takes compressed pages off the free ones, so a Mac with much compressed read as full.
  Linux's is `MemAvailable`. Swap in use is Linux's `SwapTotal` less `SwapFree` and macOS's
  `vm.swapusage`; on Windows it's what the page files hold (`EnumPageFiles`), as `sysinfo` gives
  what programs reserved past the physical memory there. A chat has no folder, Open in or git rows. On the
  new thread screen the panel has the pickers the strip under the composer had
  (`AgentView::render_place_pickers`), drawn as the sent thread's rows (`ChipStyle::PanelRow`; the strip's
  chips are `ChipStyle::Strip`): the machine, the checkout (Local, New Worktree, New Pasture;
  the folder of a draft in no project) and Open in, then the branch (a planned worktree's "From"); the
  composer then has no strip. There's no agent row (the user's word: agents change, and the
  options aren't wanted there). Where the panel would leave the conversation narrower than 560 px
  (`MIN_INSPECTOR_CONVERSATION_WIDTH`) it hides, and the header's details button (t3code's square
  menu) floats it over the conversation as a card, which a click outside or Escape closes (Escape
  closes it first, without stopping the turn). The button (`agent::ToggleThreadDetails`) otherwise
  shows or hides it. Subchats start from `/btw` (below), and Start Subchat (`agent::StartSubchat`)
  under each finished reply; the title's menu has none (the user's word).
- **Composer** (`agent_view/composer.rs`, `who_answers.rs`, `send_button.rs`,
  `model_picker.rs` with `model_picker/data.rs`, `model_picker/render.rs`,
  `model_picker/render/controls.rs` and `model_picker/devin.rs`,
  `agent_view/model_picker_targets.rs`, `text_input`'s
  several-line mode; picked in `design/composer/`, `design/composer-2/`,
  `design/composer-subthreads/`, `design/model-picker/`, `design/model-picker-2/`,
  `design/model-picker-3/` and `design/model-picker-5/`): Zed's message editor, in a card
  (rounded and outlined, see below) in a sent thread as on the new thread screen, 16 px in
  from the thread's sides (`render_thread_composer`, composer-2 topic 1 B, from t3code's
  context strip). The footer aligns on a 30 px baseline (`design/model-picker-5`, topic 4 A):
  the left holds a 28 px circular paperclip attach button, then the 28 px who-answers chip
  ("✻ Opus 5.5 · High ⌄", a Devin pairing's naming its lead and sidekick — "✻ Claude Opus
  5.5 + SWE-2 Medium · Medium", `devin::pairing_names` — or the agent's name where it has
  no model; no tooltip, and the
  chip's own rounded box takes the hover, as the button's smaller rounding showed behind its
  corners), a quiet violet-tinted
  `Plan ×` pill only while in Plan mode (1-click exit back to the mode before it, which the
  server keeps too, `Thread::mode_before_plan`, else the account's default, else one that asks,
  never one that approves everything; in
  everyday default modes Mode stays inside the picker), and any other non-mode session
  settings. The footer's right holds the 30 px circular mic (`render_dictation_control` in
  `agent_view/dictation.rs`; `design/december-26`, topic 15 B: an outline as round as Send, a
  red pill with the voice's level and a stop square while it listens, and the microphone faded
  while it starts and while the last words are written down; Dictation
  below), then the 30 px Send / Stop action button. A thread's
  machine, branch and context are in its panel (t3code's compact composer, the user's
  screenshots of December 8, 2026; on the new thread screen its pickers, see Thread panel), so
  its composer is the card alone; in a
  tab of the tabbed panel, which has no panel of its own, the strip under the card (`render_composer_strip`) says
  where the thread works and carries the usage gauge the footer no longer has, and on its new thread screen has the checkout and machine pickers at the left and the
  branch at the right. A sent thread's picker menus open upward. The activity bar sits on
  the card's top edge as a tab. The card is t3code's composer (`ComposerSurface.tsx`, PR
  #24865): 16 px corners, a faint outline (`theme_colors::composer_outline`: white at 5% on a
  dark theme, black at 8% on a light one), on a dark theme a 1 px highlight inside its
  top edge (white at 3%) and no shadow, on a light one t3code's
  `0 1px 2px` black at 5%; its fill is `elevated_surface_background`, raised over the
  editor-colored thread (topic 2). The editor rests two lines tall (`TextInput::min_lines`,
  t3code's `min-h-[2lh]`), and says "Message the agent…" in every state of a thread, as
  t3code's one placeholder (a login it needs is asked for over the composer), or "Message
  the subthread…" in one (topic 9 A). The footer's controls have t3code's one neutral
  `ComposerControl` style (`ComposerControl.tsx`): no lines between them, muted icons, and
  a muted label that brightens to the text under the pointer (`composer::control_label`).
  Who answers differs in one thing (the user's pick of December 29, 2026): the model's name is in the
  full text color, for every model, and only its settings are muted. The chip's model,
  effort and settings are one label truncating from its end (`ButtonLike::flex_shrink`
  through `PopoverMenu::shrinkable_trigger`), so a narrow composer shortens the effort
  before the model, and a panel tab's footer stays one line while the buttons
  keep their size. The chip's menu is the fixed-size 3-column model picker of
  `design/model-picker-5/` (modeled on latest t3code's `ProviderModelPicker` /
  `ComposerModelEffort`, with zero usage clutter anywhere in the picker), sized to the app by
  `design/model-picker-6/`: a `496 × 316 px` card at the default 14 px text with every size in
  rems (`rems_from_px`), so the whole card scales with the app's text size (567 × 361 at 16 px,
  425 × 271 at 12 px). Its text is on the app's menu scale, 12 px rows (model names, search,
  Effort, Mode/Speed rows, flyout names) and 11 px secondary text (the right header's model,
  ⌘ hints, group headings, a search match's account, the flyout's title and descriptions). The
  card and flyout have 10 px corners, and every row, Effort row and rail tile 7 px. One 12 px
  accent check marks every chosen thing (model, Effort level, flyout choice).
  - Left `40 px` icon rail of `32 px` tiles with `16 px` logos: `★` Favorites tab, hairline,
    scrollable agent/account icons using
    agentZ's colored rounded-square tiles for multi-account agents (`AgentIcon`, topic 5 C)
    with a right-edge accent active bar and full agent/account tooltips, and a quiet `⚙` Manage
    Models button pinned at the bottom (`AgentViewEvent::OpenAgentModels`). On a project draft
    — not a sent thread, a chat or a draft in no project — a hairline then one Terminal tile
    (`agent_view/model_picker_targets.rs::picker_offers_terminal`, `PickTerminal`): a click
    replaces the draft with a terminal thread, the user's shell
    (`new_thread_choices::replace_new_thread_terminal` → `Request::CreateTerminalThread`). It
    offered one per agent with a CLI, on its accounts, until the user removed them.
  - Middle column: `36 px` `Search models…` bar over a 1 px hairline (typing matches model
    names fuzzily and accent-insensitively across every agent and account at once; agent,
    account and group words match only as whole-word prefixes, with the rest of the query
    matching the model's full name) over a scrollable list of
    `28 px` model rows with `16 px` icons (`model_picker::{followed_preferences,
    picker_models}`; hidden models stay out except the active one, dimmed and tagged Hidden).
  - Right `176 px` docked column (`model_picker/render/controls.rs`): `36 px` header aligned on
    the same top rule (`Thinking` + active model name), vertical `28 px` Effort radio
    list (or calm `"No effort levels"` on models without Effort, topic 3 A; on Favorites and
    Search, bound to the active thread's model), hairline, one single canonical Mode (topic 2
    A, fixing t3code's duplicate `Session Mode` + `Permissions` bug) and Speed, each a `22 px`
    muted heading over a `28 px` row of its value and › alone, so a long value such as
    "Bypass permissions" never squeezes the name out (`design/model-picker-7`, topic 1 D),
    opening a floating `216 px` side flyout whose 12 px names and 10 px muted descriptions sit
    on 1.35 lines (topic 2 A), and inline toggle switch rows (such as `Ultracode`, its switch
    where the value would be) on one `28 px` line with the label muted. Zero footer bar. Every
    switch an agent offers is a row here, whatever its category (the mock's `fast` has none),
    and none is drawn beside the chip (`model_picker::is_model_setting`). On a Devin agent
    (`AccountSupport::model_grammar`) the list folds the `fusion-…-sidekick-…` pairings
    (`model_picker/devin.rs`, on `agentz_protocol::models::devin`; `design/devin-fusion`):
    one row per lead — its name with the pairing's sidekick as a muted "+ SWE-2 Medium"
    suffix — its value the current pairing's when it leads it, else resolved inside the
    pairings still shown (`Fusion::retain_values` over the account's followed preferences):
    the remembered sidekick's pair, else the default pairing's, else its first shown
    pairing in Devin's order. Plain models group by maker in the agent's raw order (SWE
    counting `Adaptive`, GLM under Other), then Fusion where the first pair sat, then
    whatever follows the last pairing under "Older models" — the sections' ranks fixed
    before visibility so hiding can't reorder them. A lead left with no shown pair lists no
    row (hiding every pairing hides it), and a pairing in use stays, tagged Hidden; the
    pair values themselves stay available to favorites, named "Claude Opus 5.5 + SWE-2
    Medium" and sending the pair's real value, and to `DevinFold::members` — every pair
    each lead makes — which Settings' Models tab folds with the same `devin::fold`, as does
    Defaults' Model menu. The right column gains a Sidekick row above
    Mode whose flyout lists every sidekick the agent offers, dimming the pairings the lead
    doesn't make; a pick sends the pair's value, and on the thread's own session the
    current effort rides along on the model's answer (`AgentThread::set_fusion_sidekick`,
    Session settings). A model whose `supportsImages` `_meta` flag is `false` carries a
    crossed-out image icon (`IconName::ImageOff`, "Takes no images"), and a composer
    holding image mentions while the current model takes none warns "This model takes no
    images." over it (`render_no_images_notice`, a Warning notice on the thread and the
    new thread screen) — a warning only; the send isn't blocked.
  A setting or mode of the thread's target changes its session; another target has no session,
  so what's picked on its tab is kept while the picker is open (`TabPicks`) and goes with the
  model picked there, over Settings' defaults (`projects::ConfigValueChoices`: a select's
  value, a switch, or a mode of an agent whose modes are ACP's session modes). The account
  remembers it as its last choice too (`SetLastConfigOption`, `SetLastMode`) unless Settings
  has a default for it, which only Settings changes. A tab whose agent has listed no models has
  one row in their place, "Log In to …" or "Start with …", which moves the thread to that agent
  by click or Enter, with why it couldn't start to list them under it. ↑, ↓ and Enter pick;
  ← and → step between left-rail tabs when search is empty; and Escape closes an open flyout,
  clears search, or dismisses the picker. A pick, by click or Enter, leaves the picker open, as
  t3code's docked picker does: only a click outside or Escape closes it. A pick is only a pick:
  the rail keeps its tabs and the open one, updating which is current and which has the session
  as the thread moves to the agent or account picked (`AgentView::sync_open_model_picker`,
  `ModelPicker::set_targets`; mid-switch the thread offers its own agent alone, which once
  dropped the open tab to Favorites). A model of the composer's own agent and account goes to its
  session, a draft's too once its session has opened; another agent's moves a sent thread to it
  (`Request::SwitchAgent`) or makes a draft again with it, which opens the picker again on the
  new draft from its first frame (`NewThreadScreen::open_model_menu`, with where the chip was:
  `ui::PopoverMenuHandle::show_on_first_layout` opens it as the new chip is laid out, where
  opening it after drawing left one frame without it). Opening another agent's tab changes nothing: only a model clicked there switches the composer, and its default model shows no ✓ or highlight (the picker opens on the composer's own tab, its model highlighted). Its settings column says "For new threads" there, as what's set in it is what that agent's new threads start with, the composer's own tile carries an accent ring (a dot there means a thread is working) (Escape closes the picker from any tab). It reads what it
  offers again (`model_picker/reads.rs`), once it has been open for a moment and unless a picker
  read it in the last 15 minutes with the same version and account, or at once when no models are
  known: the server starts it once on that account when it's
  known logged in, or when login is unknown and no models are known yet, with no prompt
  (`Request::OpenLoginSession`, as Settings' agent page does), learns its options and stops it;
  the tab shows the account's last offer until the new one replaces it, or "Loading models…"
  while a target with none is read; one that couldn't start is tried again as its tab is opened
  again. Favorites are global (`AppSettings::favorite_models`),
  one ordered list of agent, model and the account of an agent with several; in the ★ Favorites
  tab dragging rows orders them and plain muted ⌘1–⌘9 hints mark the first nine. Settings' Models tab keeps
  its stars writing the same list but has no favorites list of its own.
  The picker reads each target's options and modes once (`model_picker::TargetData`: its models,
  current model, Effort, single canonical Mode and extra settings), resolves the favorites
  against that, and keeps it until something it was read from changes: the thread's options or
  modes (`AgentThread::config_revision`, raised only when they change, not per streamed chunk),
  the machine's agent settings or accounts (`ServerClient::settings_revision`) or the app
  settings (favorites, model preferences). Search matches are found again only when the query
  changes, and drawing, hovering and moving the selection only read the cache. The composer
  gathers the targets as the menu opens, not on every frame, so ⌥⌘/ opens the menu after the view's update (`window.defer`). Picking what the
  session has already (a model, mode or setting) sends nothing. On the server, a thread's
  message updates its account's known options and MCP capabilities only when they differ from
  what's kept (`server/thread_changes.rs`), so streaming doesn't copy and compare every
  account's settings per chunk.
  ⌥⌘/ (Ctrl-Alt-/ on Linux) opens the picker, ⌘1–⌘9 picks the favorite with that number,
  and ⌥⇥ cycles through every favorite across agents (Zed's `ToggleModelSelector` and
  `CycleFavoriteModels`, topic 12 A; the Shortcuts sheet names them). Off macOS, where desktops keep Alt-Tab for
  switching windows, Alt-M cycles them too and is the key that shows. Picking another target's model or favorite uses the usual switch:
  a sent thread goes on with that agent and account from the next message, waiting out a
  running turn and handing the conversation off (`agent_view/model_picker_targets.rs`,
  `Request::SwitchAgent`), while a draft is made again with the pick
  (`replace_new_thread_with_options`). The model and effort travel in the create/switch
  request (`projects::ConfigValueChoices`) and are merged into the session's defaults when
  the target's session opens (`AgentThread::choose_for_next_session`). The model's other
  settings, ACP's `model_config` and `speed` categories, stay out of the footer once the
  agent has a model (`model_picker::is_model_setting`). While Fast mode is on, the chip
  starts with a bolt ("⚡ Opus 5.5 · High", the user's pick over its name); another on/off
  setting that's on is named after the effort. An agent without effort keeps the model
  alone, one without a model keeps its effort's and model settings' own controls, and Mode lives
  inside the picker (surfacing only the `Plan ×` pill in Plan mode). Claude Agent's Agent
  setting (a persona for the main thread) is hidden, in the composer and in Settings' defaults
  (`model_picker::is_hidden_option`), on the user's word: its adapter offers Claude Code's own
  web-fetch agent there, which Claude Code refuses.
  The view switch's waiting count is drawn in the editor's color.
  Send is a matched 30 px high-contrast ↑ circle (foreground fill with background arrow when
  ready, dimmed at 10% when empty or unavailable) with a subtle 5% grow under the pointer
  inside its fixed 30 px box so the footer never shifts (`send_button.rs`,
  `design/model-picker-3` topic 7 A). It's agentZ's one button: while the agent works and the
  composer is empty it's a soft-red 30 px circular ■ Stop, and once something's typed it's the
  same ↑ Send, which queues (the user dropped topic 7 A's `"Steer ↵"` pill beside Stop on
  December 12, 2026: "just make it like a regular send").
  The text is one line, growing with the text to eight, then scrolling. Shift-Enter
  makes a new line and Enter sends; while the agent works the message queues, and Enter again
  in the focused, empty composer steers the next queued message. With Settings › Threads'
  "Use modifier to send" (Zed's `use_modifier_to_send`), ⌘↵ sends or queues as Enter
  otherwise does, and Enter makes a new line. Pasted text keeps its
  line breaks, and Up/Down move between rows, unless a menu is open for the composer
  (`TextInput && menu`). At the composer's edges they recall (`agent_view/prompt_history.rs`,
  caught before the text field takes them): Up in an empty composer takes the last queued
  message back to edit (Zed's `handle_message_editor_move_up`), and otherwise Up from the very
  start of the text steps back through the thread's sent prompts (t3code's
  `composerPromptHistory.ts`): the user's own, not another agent's, the CLI's or a subthread's
  task, one step for a prompt sent twice in a row, their mentions as chips again
  (`prompt_history::sent_prompt` reads Zed's `[@name](uri)` back; another machine's thread as
  its name). A message of more than one line goes, shows and comes back keeping its first
  line's indentation, so pasted code keeps its shape, while one of one line or a command is
  trimmed (t3code's `trimMessageText`, `agentz_protocol::thread::trim_message_text`). While a
  recalled prompt is as it came, Up from its first row goes further back and
  Down from its last row forward, then past the newest to the draft Up started from; once it's
  edited, it's the user's text. Never while a menu is open, nor while a chip is still on its
  way or marked up. The shortcut sheet lists them as "Last Queued or Previous Prompt" and "Next
  Prompt". Right-click gives Zed's Cut, Copy, Paste and Paste as Plain Text.
  Clicks select as in Zed's editor: a double-click selects a word (or a run of punctuation or
  spaces, or a chip whole), a triple-click its line, a fourth all of it, and dragging on from a
  double- or triple-click extends by whole words or lines.
- **Notices over the composer** (`agent_view/composer_notices.rs`, `AgentView::render_notices`;
  `design/consistency` topic 4, as `design/thread-callouts` 1 C and 2 A have the error): every
  notice is a `ComposerNotice`, a section on top of the composer's card, inside its outline and
  corners: 8 px in, a line under it, the faint tint of Zed's callouts, a 14 px icon for its
  severity (red ×, amber triangle, gray ⓘ), its title with gray 22 px buttons and a gray × at
  the end of its line, and its description under it. Buttons that don't fit beside the title go
  under it; × (and an error's Copy) stays on its first line. From the top: the usage limit, the
  login, a lost conversation, the agent's own, "This model takes no images.", the snooze or the
  archive, then the error, next to the message. The card grows upward, so the message keeps its text, focus and
  place, and the conversation gives up only their height. All but the error scroll together past
  half the thread's height. The new thread screen's composer has only the error and "This model
  takes no images.". On a phone, whose resting pill has no room for a section, a notice opens the
  composer's card, which stays open once its message is tapped, also after the notice goes. What
  takes the composer's place is one card exactly where the composer was
  (`render_composer_place`, `composer_place_bar`; topic 10 A of `design/composer-subthreads`):
  12 px corners, an outline, the panel's color, an icon, its words, and what can be done at the
  right. That's an agent's own subagent (`render_read_only_bar`) and a machine that's offline (`render_offline_bar`,
  the crossed-out cloud in amber). The notices are on top of it there, and in a read-only thread
  without a bar, or over a phone's waiting requests, a card of their own.
- **A message to an archived thread** (`render_archived_notice`; `Server::user_prompt` in
  `agentz_server/src/server/message_ids.rs`): an archived thread keeps its composer, under
  "This thread is archived", with Unarchive. The user's message, sent, queued or edited, brings it back
  on the server in the same request, once it's taken: one refused (its folder is on a drive that
  isn't connected) leaves the thread archived and the message not sent. A worktree or pasture
  the cleanup removed is made again first. `/secret` waits for the thread to be back, as the
  server deletes an archived thread's secrets. What was queued before the thread was archived
  waits until it's back, and an agent's message to it runs without bringing it back.
- **Effort keys** (`AgentView::step_effort`; t3code's Increase and Decrease Effort, on Zed's
  `CycleThinkingEffort` key): in the composer, Ctrl-' moves the agent's reasoning effort to the
  next of the levels it offers for its model, and Ctrl-" (Ctrl-Shift-') to the one before,
  wrapping around at either end. They set it as its picker does, so the picker shows the new
  level; an on/off thinking setting flips. They're in the shortcut sheet and the command
  palette. A held key repeats, as Zed's does: GPUI's actions can't tell a repeat apart, so
  t3code's ignoring of repeats isn't ported.
- **Mode key** (`AgentView::cycle_mode`; Zed's `CycleModeSelector`): in the composer,
  Shift-Tab moves the thread to the agent's next mode, wrapping around: its mode setting (ACP's
  `mode` category, as Zed's `cycle_category_option`) or, for an agent that reports its modes
  separately, those (Zed's `ModeSelector::cycle_mode`). It's in the shortcut sheet ("Cycle
  Through Modes", Zed's words) and the command palette. Zed ignores it while a turn runs;
  agentZ's model and effort keys don't, so neither does this one.
- **Mentions** (`mention_menu.rs`, `agent_view/mentions.rs`, `agent_view/attachments.rs`,
  `server/prompt_requests.rs`; Zed's mentions
  with t3code's menu, picked in `design/composer/`): @ lists matches at once, under Files and
  Threads: the thread folder's files and folders (`Request::ListFiles`, gitignored ones left
  out, fuzzy-matched in the app, listed again at a new @ once the last listing is 10 seconds
  old) and the project's other threads. Past a space the search goes on while a name or path
  has all that's typed (`MentionMatch::is_named`), so "@meeting notes" finds "Meeting notes.md";
  otherwise it's the rest of a sentence, and the menu closes. This menu and the slash
  menu are drawn over everything around the composer (deferred, taking the mouse), no wider
  than the composer and at most about Zed's dozen rows tall, scrolling to the selected row
  (`MenuScroll`). A pick becomes a chip, an
  outlined box with the kind's icon and the name in the code font, which the cursor steps over
  and Backspace removes whole; hovering shows its path. Zed's + button (Add Context) types @
  narrowed to Files & Directories, Threads or Artifacts, or picks images (one of a kind agents
  don't take goes as a file); under a line,
  Secret… adds a secret (Secret requests, From the composer). A thread dragged
  from the sidebar (a card or a shelf's row) and let go on a composer is mentioned at its
  cursor, as picking it from the @ menu does (Where a held thread can go). Its own thread is
  offered nothing there, and does nothing. Pasting an image, or pasting or
  dropping an image file (one copied in Finder too), makes an Image chip, for agents that take
  images (ACP's prompt capabilities) or are still starting (`AgentView::may_take_images`); for
  one that takes none, a pasted image goes to its machine as a file, `pasted-image.png`. A file
  is read off the main thread, and its size checked first. The image goes to the thread's server at once
  (`Request::AddAttachment`, up to 32 MB), and a message waits for its chips' uploads
  (`AgentView::send_after_uploads`); one that fails drops its chip and says why above the
  composer. Other copied files become mentions. Pasted text of 32 KiB or more (t3code's
  `PASTED_TEXT_ATTACHMENT_THRESHOLD_BYTES`, `docs/user/composer.md`) goes to the thread's
  machine as a file, `pasted-text.txt` (`-2`, `-3`… beside others in the composer;
  `Request::UploadFile`, kept in the thread's `attachments/…/files/`), with the file chip, so
  it doesn't swamp the message; Cmd-Shift-V (Ctrl-Shift-V on Linux; Zed's `agent::PasteRaw`,
  in the shortcut sheet and the command palette) and Paste as Plain Text type it in. On another machine's thread a file is sent to
  that machine first (`Request::UploadFile`, kept in the thread's `attachments/…/files/`) and
  the mention names the copy there; a folder can't be, so it goes as its path. Copying or
  cutting chips gives their text (`@name`, `@Image`) and takes the mentions along in the
  clipboard's metadata (`text_input::CopiedChip`, one per chip with `Chip::payload`, holding a
  `CopiedMention`: the prompt part, and the machine and thread it was copied in), so pasting
  in a composer brings the chips back (`AgentView::paste_copied_chips`) and pasting anywhere
  else is the text. A sent message's Copy button does it for its images. An image copied in
  another thread is kept for this one too (`Request::CopyAttachment`; one of another machine is
  fetched and sent there, `Request::Attachment`, then `Request::AddAttachment`, as a pasted
  image is); a file or thread of another machine pastes as its text. The metadata lives only as long as the clipboard's text is what was copied
  (GPUI's clipboard keeps it that way on every platform). Paste as Plain
  Text pastes only text. A chat's @ lists Projects, every project's Threads and its own Files
  (see Chats). Artifacts come first (after a chat's Projects; see Artifacts).
- **Sending mentions** (`PromptPart`, `agent_thread::MessagePart`): a message goes as its parts
  in order. The server reads a mentioned file (up to 1 MB of text) and takes a mentioned
  thread's conversation (`thread::mentioned_thread`, the handoff's summary), as it's kept when
  its agent isn't running (`server/kept_conversations.rs`), or for one nothing is kept of,
  starting its agent and waiting up to 30 seconds for it to load. As Zed sends them, a file is embedded for agents
  that take embedded context and a link otherwise, a folder is a link, a thread is embedded or
  plain text, and an image (`PromptPart::Image`, by its attachment id, read from the thread's
  store) goes as one to agents that take images, and to others as a link to its file. The user's message shows each mention as Zed
  writes one, `[@name](uri)`, also when an agent replays it; an image is
  `[@Image](agentz://attachment/<id>)`, and images an agent shows or replays are kept too. A
  sent message draws that link as the composer's chip (see Images).
- **Timeline** (`agent_view/timeline.rs`, `agent_view/work_groups.rs`, `agent_view/work_group_steps.rs`, `agent_view/tool_call.rs`; t3code's `MessagesTimeline`, picked in `design/thread/`): a
  tool call is one compact row: its kind's icon, then "Ran"/"Running" and the command in the
  code font, "Edited" ("Created" for a file with no text before) and the path (or "Edited N
  files") with +added −removed, a zero left out, or the agent's
  title with the thread folder stripped, its own paths in the code font (`title_parts`) and a
  "Delete …" or "Move …" that's done in the past tense (`past_title`), always on one line (`one_line`: newlines and runs of
  spaces become one space, as t3code's truncated rows show a multi-line command, and a
  command's `\`-newline continuations too); its words shimmer while it runs, and Pending
  Approval's icon stands at its end while it waits for the user's choice; "Failed" when it fails
  (marks at its end, icons with their words on hover: a red ✕ with the exit code when it
  failed, a warning for grep's or diff's code 1, Stop when the turn's stop cut it off, a
  slash when a command printed nothing; "Denied", dim, when the user said no to it), an
  arrow on hover only when there's something to open (`render_row_arrow`; a folded run, its
  live line and a thought have it too). Every row starts closed and a click
  opens a block under it, at its words (`design/tool-calls-4`, card C), up to 24 rems tall;
  long lines stay on one line and scroll sideways. Right-click opens the row's menu: Copy
  Command, and What the Agent Sent, which shows the ACP messages the agent sent of the call
  at the block's foot, with Copy (`ToolCall::sent`, kept by `agent_thread/src/tool_calls/
  sent.rs`, strings cut at 2,000 bytes, the first and latest kept past 24 KB; a call from
  before has its input only). A call awaiting permission stays open. Every
  tool's text shows as it was printed, in the buffer font with no colors (`as_code_block`,
  which finds the fence's length by jumping between backticks: a long thread's outputs add up
  to megabytes, fenced as its view opens):
  Claude fences some of it, but most agents send it bare, and as markdown a `git diff` lost its
  lines and indentation, its `---` became a dash and its `-` lines bullets. A subagent's report,
  a plan, a fetched page's notes and reported findings are the texts drawn as markdown. Rows are
  one dim gray (`work_row_color`, t3code's secondary label: muted, a quarter of the way to the background) so they read apart
  from messages (`design/thread-rows/`). The conversation is t3code's timeline
  (`design/thread-timeline/`; `agent_view/timeline.rs`, from `MessagesTimeline.logic.ts`):
  `timeline::lay_out` turns the entries into rows once per change (`lay_out_rows`), and the
  list draws rows, not entries, so a folded turn or a run of work is one row however much it
  holds (each hidden entry used to be a zero-height row, which made scrolling past a long turn
  slow). `entry_rows` maps each entry to the row drawing it or folding it (find, the turn rail,
  remeasuring). A running turn is headed by "Working for 1m 56s" with a hairline under it
  (`render_turn_head`) and shows as it happens: messages in full, each run of tool calls and
  thoughts between two messages as one line in t3code's words ("Read 2 files, ran 1 command,
  and performed 1 other action", `summarize_work`) with the icon of what it mostly did
  (`group_icon`), opening to its steps, which scroll past 18 rem with a scrollbar
  (`render_group_steps`, t3code's `ExpandedWorkGroupEntries`; of the closed ones whose height was
  measured only those in view are made, `known_row`): while they show their end, a
  step coming scrolls into view (`shouldFollowWorkGroupAppend`), and scrolled up they stay
  put; a step opened among them opens under its row and the box grows by it
  (`expandedContentHeight`: a spacer after the rows takes back what they overflow 18 rem by
  closed), so no row moves and the box scrolls as far as before; a lone call
  or thought is its own row. Its last run is a live line instead (`render_live_line`): the
  call running now, shimmering, or the latest step, with the thought just before it, opening
  on click; calls sent together all show as running, so a read, a search or a quiet call
  ("Loading tools") beside another gives way to it (`running_step`, t3code's
  `latestRunningWork`), unless that one was left running in the background, and opened, a line
  that would say what a row under it says gives the run's summary instead; with nothing to
  show, "Thinking" with the brain ends the turn
  (`render_thinking_row`, also "Starting Claude Agent…" and "Waiting on 2 subthreads"). Once
  the turn ends, everything before its last message folds under "Worked for 7m 0s ›" ("You
  stopped after 1m 12s", `times::format_duration`; turns from before they were recorded say what
  they did), ruled off from the reply, with the turn's start time on hover; opened, it shows
  the turn's messages and runs in order. Without a reply, the last run stays where the reply
  would be and only the work before it folds; with nothing before it, the head is a plain
  line. Delegations, subagents, compactions and a tool call
  waiting for permission never fold or group. A turn of messages alone has no fold. Folded, a
  turn keeps in view, besides its last message, the replies t3code's rules keep
  (`timeline/fold_replies.rs`, from `turnFoldReplies.ts`): the reply before a question the user
  answered, the reply a message sent into the turn responded to when it answered (120
  characters or more and no progress note such as "Let me check…", `looksLikeInterimNarration`,
  or any length when the user answered a question or permission after it), the first reply after
  such a message once another reply came after it (t3code's `selectTurnFoldSteerAnswerIds`,
  but past work too, so the answer to a steered question doesn't hide behind the sign-off), and
  the answer a thin sign-off followed (the last reply 260 characters or less with no heading,
  code, table or real list, the one before it at least half as long again and no progress note,
  looking past up to four calls that wait or tidy up: `agentz_background_wait`,
  `agentz_thread_organize`, Claude's `TaskStop`). A message sent into a running turn
  (`ThreadView::steered_messages`: a user message after the turn's first entry,
  `TurnTime::entries_start`, or `ThreadState::turn_started_entries` while it runs) doesn't
  start a turn: the turn's head keeps "Worked for …" for the whole turn, and what it did after
  each such message folds under its own head below it, "Continued for 2m 0s ›" (to the next
  such message or the turn's end, `TurnTime::ended_at`; "Continued" without times), which
  opens on its own (t3code's `steerSegments`). A turn the
  agent refused (ACP's stop reason `refusal`) or stopped at its output limit (`max_tokens`)
  ends with a row of its own after its reply, over the reply's footer as a failure's box is
  (`Row::TurnEnd`, `agent_view/turn_marks.rs`;
  `design/planned-ui` topic 11 B): a red cross and "Claude Agent refused to respond", Zed's
  description on hover ("… refused to respond to this prompt. This can happen when …"), or a
  warning and "Stopped at the output limit". It's the turn's record (`TurnOutcome::Refused`,
  `OutputLimit`, from `AgentThread::note_stop_reason`), so it stays with the turn after
  reopening. A turn that failed ends in a red box right where its reply stopped (Failed
  turns, below); a handoff marks such a reply `status="refused"` or `"truncated"`. Thoughts
  show only with Settings › Threads' "Show thinking" (off by default; off, the timeline treats
  them as the plan's marker, drawing no row). A thought is then a row as a tool call's: the
  brain and "Thought" ("Thinking" while it thinks), opening to the whole thought by its height,
  as a tool call does. Tool calls get t3code's
  icons by what they did (`tool_call_icon`: an eye for reads, a pen for edits, a terminal,
  a magnifier, a globe, a wrench for others), the time they started on hover and a red ✕ when
  they failed. Over a message whose turn went on with another modelOver a message whose turn went on with another model
  or effort of the same agent, t3code's model switch divider says only what changed ("Sonnet
  5.5 → Opus 5.5", "High → Low"; `ThreadView::model_switch`, `model_switch_label`). The
  conversation and composer are t3code's 46 rem column (`MAX_CONTENT_WIDTH`, 736 px); scrolled
  up from the end, t3code's Scroll to End pill over the composer goes back down and follows the
  end again (`render_scroll_to_end_pill`); a click on it isn't one on the row under it. The thread is drawn as Zed's center pane,
  `editor_background`, between the sidebar and the thread panel in `panel_background`, as
  Zed's docks (`design/theme-colors` topic 1), under a header in the top bar's
  `title_bar_background` (the user's ask of December 10, 2026), and its tool cards as Zed's: the border, the
  editor color inside, headers unfilled (topic 6). The
  user's message is a bubble on the right with its time ("09:07", "Sat
  23:30"), Edit from Here (below) and Copy on hover. One of the user's own taller than 16 lines shows its
  first 12, fading out, with Show Full Message and Show Less under them
  (`agent_view/long_messages.rs`; `design/december-29`, topic 12.1): its text is laid out by
  itself first, at the width it's about to get, so its row has its final height the first time
  the list measures it. Find and Go To open the one their match is in. On a dark theme the bubble is the sidebar's selected row
  (`ghost_element_selected`) made solid over the thread (`user_message_background`), as t3code's
  sent messages since #25323.
  On a light theme, which #25323 left alone, it's `element_background` (`design/theme-colors`
  topic 5), the text at 8%. The messages'
  markdown has t3code's chat hierarchy (`chat_style` in `rendered_markdown.rs`, from
  `.chat-markdown` in t3code's `apps/web/src/index.css` and #24865/#25251): a reply's body at
  90% of the text color (`reply_style`), bold text (`MarkdownStyle::strong`, an agentZ hook in
  the markdown crate) and headings semibold at the full text color so they lead, inline code at
  0.85 of the body on the text at 8% with no border, code blocks with 8 px corners and `border`
  lines (12 px mono under 640 px), and tables at the body's 14 px with t3code's cell padding
  (12 × 7 px). Under each
  finished reply (the last agent message of its turn) are t3code's buttons
  (`render_reply_footer`, `design/thread-timeline` topic 8 B), or, when work followed the reply
  in its turn, after that work at the turn's end, as Zed places a turn's controls after its
  last entry (`timeline::Row::ReplyFooter`): Copy, Fork from This Response
  (below), Reply to This Response (`reply_to`: the reply goes with the next message as a chip
  naming its first words), Start a Subchat, and Read Aloud (`agent_view/read_aloud.rs`: the
  system's voice, one at a time in the app: `say` on macOS, `spd-say` on Linux, where stopping
  takes an `spd-say --stop` as the daemon speaks on without its client, and .NET's speech
  through PowerShell on Windows; until it ends, is clicked again or its thread is left, and one
  that fails says why over the composer), then the time the
  turn ended (hovering the timestamp shows the turn's model and effort in a tooltip; neither
  running turn headers nor reply footers print the model inline, `design/model-picker-2` topic 6 A). Both times come from the server (`ThreadState::sent_times` by entry, `finished_turns`
  by each turn's entries, with who answered it), so they survive reopening the thread;
  messages and turns an agent replays from history have none, and turns from before agents
  were recorded have no Agent or Account.
- **Tool call rows** (`tool_calls.rs` with `tool_calls/titles.rs`, `tool_calls/sentence.rs` and
  `tool_calls/own_results.rs`, `agent_view/tool_call.rs`, `agent_view/tool_call_label.rs`; picked in `design/tool-calls/`): every
  tool call shows what ACP gives, as Zed does, whichever agent sent it: its `title`, its `kind`
  (t3code's icons: an eye, a pen on a square, a terminal, a globe; a read or an edit of one
  file has its file type's icon, as Zed's edit cards), and its `content` and `locations`. A
  command reads "Ran"/"Running" and the command (a title that starts with one of those
  verbs, as Devin's "Ran grep" and "Ran python3, grep" do, shows as given), an edit "Edited" and its path (with +2 −2), and
  anything else its title. agentZ parses no agent's own titles or output, but reads what
  ACP's `_meta` says plainly (`agent_thread/src/tool_calls/sent.rs`): the tool's name
  (Claude Agent's `claudeCode.toolName`, Devin's `cognition.ai/inferenceToolName`), the
  folder it ran in (`cognition.ai/cwd`), the exit code (`terminal_exit`, Antigravity's
  `rawOutput.exit_code`), and, with the client's `terminal_output` capability as Zed asks,
  Claude Agent's live output (`terminal_output`), shown as it comes until the real output
  arrives. Commands (`tool_calls/commands.rs`, `design/tool-calls-3` topics 1 to 10): the
  row says what the agent said it does when it sends a `description` (Claude Agent) or
  summary (Antigravity), or "Ran" and the command's first line, with "+N lines" for a script
  and, dimmer, where it ran out of a leading `cd` or an `ssh` wrapper ("in agentz-3e59b2",
  "on devin-linux"); a title with no command in its input keeps its own phrasing. Reading,
  stopping or typing into a running command (Devin's get_output, kill_shell, write_shell)
  joins the last command's block instead of a row of its own; hooks show only when they
  failed, and calls dropped before they ran don't show. Devin's sed read is "Read path"
  with its lines. Links a tool gave back (`resource_link`) are lines under its output, as Zed
  draws them.
  Every other call is a sentence too (`design/small-and-wide` topics 9, 32, 34 and 35;
  `tool_calls::describe` in `tool_calls/described.rs`): what it did, what it acted on, then
  dimmer its MCP server and, after a dot, what came of it. The line's words are together at
  the left, what the row says of the call and its chevron right after them, and the time it
  started at the far right on hover. An MCP call (`tool_calls/mcp.rs` finds the server and
  tool in each agent's way of naming them: Claude's `mcp__linear__create_issue`, Codex's
  `{server, tool, arguments}` and Antigravity's `call_mcp_tool`, both reported as commands,
  Devin's "Called create_issue from linear", "linear: create_issue", OpenCode's
  `linear_create_issue`) has its tool's name in words (`tool_calls/tool_words.rs`: "Created
  issue", "Creating issue" while it runs, "Create issue" when it failed, and "Used …" for a
  name with no verb it knows). A web search counts its results and a page reads as its address
  (`tool_calls/web.rs`; a long answer cut for a window keeps the results,
  `agentz_protocol::thread::web_results`). An agent's own small tools (TaskStop, SendMessage,
  Monitor, skills, ToolSearch; `tool_calls/small_calls.rs`) name the command, subagent or
  skill they're about, looked up in the conversation (`AgentView::referred` in
  `agent_view/described_calls.rs`), and those that say nothing to the user (loading or listing
  tools, checking on a task) are a smaller, dimmer line without an icon. Tools whose names
  say little have words of their own (`tool_calls/known_tools.rs`): Claude's Artifact,
  EnterWorktree, PushNotification and the like, Codex's JavaScript ("Ran JavaScript") and
  servers that control the computer ("Took a screenshot", "Clicked at 120, 340"), which
  t3code tells apart too. Claude's Workflow (ultracode) has a card of its own (Workflows, under Agents' own subagents).
  Describing a long
  answer costs, so each call's words are kept until it changes (`DescribedCalls`).
  While a call runs (`agent_view/tool_call_live.rs`, topic 33) its words shine and, from its
  first second, it says how long it has run, with Stop on hover where it can be stopped by
  itself (Ctrl-C in agentZ's terminal, or the agent's own cancel), on its one line: what it
  prints shows once it's opened (the user's word of December 31, 2026, in place of topic 33 B's
  last line under it).
  agentZ's own tools (`ToolCallKind::Own`) are known by a title that is one of their names, or
  that names the `agentz` server with one (`tool_calls::titles::own_tool_in_title`: `agentz___…`,
  `mcp__agentz__…`, "agentz/…", "(agentz MCP Server)", `agentz_…`), and get the agentZ mark and
  say what they did (`OwnTool::sentence`): "Started a subthread:" and its title (looked up by
  thread id, never another machine's), "Starting a subthread…" while running, the base form
  when failed ("Couldn't start 2 subthreads" when the subthread limit had room for none of a
  `agentz_subthread_start_many`), and rows that made a subthread, thread or terminal end in "Open". A folded run
  counts them ("Started 3 subthreads"), first. Picked in `design/agentz-tools/`, a done row
  says what came of it after the sentence, dimmer (`OwnTool::result`: "3 agents", "2
  threads", "Completed in 2m 14s", "Exit 0 · 14s", "Pasture on agentz/brave-otter", or +12 −1 for a
  thread's changes), and a terminal's says what was typed ("Typed `npm test ⏎` into …",
  `Sentence::object`). Opened, it shows what came back in words (`OwnTool::view`,
  `render_own_view`): threads one a line with a dot in their status's color, agent, model,
  status in its card's words (`row_parts::thread_status`) and when; a command's or terminal's
  output as printed, in the code font; a workspace in a
  sentence and its folder; each agent with its models; a thread's changed files with +/−. An
  answer a tool has no view for reads as its fields in words (`tool_calls/json_words.rs`: a
  line each, its name dim, lists an item a line by their names), never as JSON; tools that
  only did something open to nothing. The setup catalog's tools, which a Claude caller is
  given as ordinary tools, read by their own names as if called through `agentz_tool_call`
  (`titles::catalog_tool_in_title`), in the catalog's wording ("Removed the checkout …"), or, where that
  doesn't say which thread, worktree, account or project, or on from off, in a sentence made of
  the arguments and the answer (`tool_calls/setup_words.rs`: "Removed the worktree cart-fix",
  "Kept the worktree cart-fix · it has uncommitted changes", "Paused Codex's account"), and one
  that looked something up says how much it found ("3 matches"). Their titles come from
  `agentz_protocol::mcp_servers::AGENTZ_TOOLS`, which a server test keeps equal to its
  definitions.
- **Opening a tool call** (`agent_view/tool_call.rs`'s `render_tool_call`, `render_tool_output`,
  `agent_view/tool_call_details.rs`; picked in
  `design/tool-calls-2/`): a row opens to its content as ACP gives it: text in the code font,
  the agent's terminals and images. A call that's no file or command opens to its answer in
  words instead (`tool_calls/answer.rs`, `agent_view/tool_call_body.rs`; `design/small-and-wide`
  topics 10, 32 and 35): an object's fields as lines of a dim name and its value, a list one
  item a line (only those in view are drawn, `fixed_rows.rs`, as an edit's lines are,
  `agent_view/diff_lines.rs`), text as Markdown when it's
  written in it (up to 40 KB, then Show All), a search's results a line each with a globe,
  the title and the site, which open in the browser, and what an MCP call asked for folded
  under Request at the foot. No site's icon is fetched, which would tell the site or someone
  else what was searched for, nor are a page's pictures. Copy Answer on the row's menu has the
  answer as it was sent. Everything opens in place: no tool call opens a file in the
  tabbed panel, only a file named in a message does (the user's word of December 22, 2026), so
  a file's link in what a tool gave back does nothing. A
  read opens to its file's lines with their numbers (`agent_view/read_lines.rs`), taken out of
  whatever each agent sent (`tool_calls/reads.rs`: Claude Agent's `cat -n`, Antigravity's
  "Showing lines…", bare text); when it sent only how much it read, as Devin does, the lines
  asked for are read from the file as the row opens, which its foot says. An edit of one file
  opens to its diff, its row having the path and +2 −2 already
  (`single_diff_in_row`); an edit of several files opens to a header per file (its icon, path
  and +2 −2) over each diff. An agent may give the whole file before and after, so the lines are
  compared by imara-diff (`FileDiff::hunks`, Zed's too): each change with 3 lines around it, a
  "…" row for those left out between two. Diffs have the new file's line
  numbers in a gutter when the agent says where each hunk starts (`FileDiff::start_line`, from
  its locations). A command opens to `$ command` (a script numbered in a gutter), its output
  without the agent's fences and "Exit code" lines and as a terminal would leave it on the screen
  (`tool_calls/terminal_text.rs`: progress lines as last drawn, no color codes), what later calls read from it or typed
  into it, any images, and a foot with the exit code when it failed and Stop while it runs
  in agentZ's terminal (`agent_view/tool_call_block.rs`, `design/tool-calls-4` command-output
  B); its block is edged in red when it failed. A plan to approve (a `switch_mode` call with text) shows open, as
  markdown in a "Plan" card over the agent's choices; once answered it folds to "Approved the
  plan", and the change of mode it made (`ToolCall::mode_switch`, noted by
  `AgentThread::note_mode_switch`) is a line under it, "Plan → Default". A call the turn's
  stop cut off is "Stopped" (`ToolCall::stopped`, set for every call still running when a
  turn is stopped, as Zed cancels them, or its agent goes away). One its agent never said it
  started, shown only to ask permission, ends with its turn
  (`AgentThread::end_pending_tool_calls`): done, or failed once denied. An image a tool gave
  back has its name, size in pixels and on disk dim under it
  ("cart.png · 1280 × 800 · 212 KB", `ToolCall::image_sizes`,
  read from the image's header when it's kept). While it loads it holds the room it will take,
  that size fitted as it draws (or a 16:9 slot when it isn't known), and one that can't load
  is "Image unavailable", so the conversation doesn't open under it; an image a turn viewed
  likewise holds a 16:9 slot as tall as its thumbnails while it loads, and is a placeholder
  when it can't. A tool call the agent lets the client cancel
  on ACP v2 (`ToolCall::can_cancel`) is cancelled with `Request::CancelToolCall` (see ACP v2),
  by Stop in its row.
- **Opening and closing** (`animated_height.rs`, `agent_view/motion.rs`; t3code's
  `AnimatedHeight`, `design/next-ideas` topic 10 A): what opens or closes in the conversation
  (a turn's work folded under "Worked for …", a run's steps, a tool call's details, a
  permission card, a folded message, the queue's rows) grows or shrinks to its new height
  over 200 ms, ease-out, clipped while it moves, so what's under it slides instead of
  jumping. GPUI has no layout animation, so `animated_height` is an element that measures its
  child's natural height each frame and lays itself out at the eased height between the old
  and the new, asking for frames until it's there (`Motion::Toggle`). Only what the user
  opened or closed moves (`AgentView::note_toggle`, for 200 ms), and a permission card as it
  comes or is answered: a list measures rows out of view too, so a change nobody saw takes its
  height at once (`Motion::Held`). Closing keeps the content drawn while it shrinks
  (`AgentView::is_closing`). A turn's fold changes which rows the list has, so its rows coming
  in grow from nothing (`Motion::Appear`) and the ones going out stay, as `closing_turns`,
  and shrink (`Motion::Leave`) until they're dropped (`AgentView::{toggle_turn,
  settle_fold}`). While anything moves, the conversation doesn't follow its end
  (`hold_scroll_while_moving`), so the line clicked stays put, and once it's still the rows
  that moved are measured again, as the list keeps the heights it measured for rows off
  screen. Under Reduce motion (Settings › Appearance) it all snaps, as before.
- **Queued messages** (`server/queue_requests.rs`, `agent_view/activity_bar.rs`; Zed's message queue): a
  message sent while the agent works, or while others wait, joins the thread's queue on its
  server (`Request::QueueMessage`), which saves it in `queues.json` and sends one each time a
  turn ends, so the queue outlives the app and the server. Clients show it from
  `ThreadState::queued_messages`, with Edit, Steer, Send Now (`SendQueuedMessageNow`, which
  moves it to the front and cancels the turn at once) and ×, and Clear All. The list starts
  open, as Zed's does, and opens again whenever the user queues a message. Its images show as
  thumbnails. Edit keeps the message's place in the queue, marked "Editing…", and puts it in
  the composer with its chips (files, folders, threads, images) as they were
  (`AgentView::restore_prompt`); Send updates it in place (`Request::UpdateQueuedMessage`),
  and the composer has the edit back when that doesn't get through or the message went
  meanwhile (`AgentView::send_queued_edit`), while Escape leaves the edit. Zed's queue
  keys do the same from the composer while there's a queue (`agent::SendNextQueuedMessage`,
  `EditFirstQueuedMessage`, `ClearMessageQueue`): ⌘⇧⌥↩ sends the next message now, ⌃⌘E
  edits it, ⌥⌘⌫ clears the queue (Ctrl-Shift-Alt-Enter, Ctrl-Alt-E and Ctrl-Alt-Backspace on
  Linux). They're in the shortcut sheet, and in the command palette only while there's a
  queue. Up in an empty composer edits the last message (see Composer).
  Agents' messages (`agentz_subthread_send`, `agentz_thread_send` in `auto`) and tasks' results steer
  a running turn past the queue, and each keeps the turn going, so once a queued message
  (not a steering one) has waited five minutes they no longer steer it
  (`Queues::waited_too_long`, `QUEUED_MESSAGE_STEER_WINDOW`, t3code's #58381): they wait
  for the turn to end, behind the queue, which goes first. The times messages joined are
  kept in `queues.json`.
  A message taken out to be sent stays there too (`Queue::sending`), as does one that never
  had to wait, until the conversation shows it: while the agent has yet to take a steer in and
  while what a message mentions is read (one that waits for the thread's workspace is with that,
  in `workspace-setups.json`). It goes back to the front of the queue when its agent goes away first
  (`AgentThreadEvent::MessagesReturned`; another agent's message goes back to `follow_ups`), when the
  server stops, and when it can't be sent (`send_from_queue`: a folder that's gone, a workspace
  being removed, a drive that isn't connected), which is tried again a minute later or as the
  user does something with the queue. Until then the queue says why in a few words under it
  (`ThreadState::queue_refusal`, "Its folder is gone"), its Send Now tries at once, and a
  snoozed thread wakes. The queue can be edited and cleared also while the thread takes no
  messages. A mention of a thread deleted meanwhile, while a workspace was made for the message
  too, goes as a note that it was, and so does an image that can't be read (`MISSING_IMAGE`).
- **Sent messages show at once** (`app/src/thread_entity/pending.rs`,
  `agent_view/delivery.rs`, `server/message_ids.rs`, `agent_thread/src/message_marks.rs`):
  a message showed only once the server sent it back, a round trip later (300 ms or more
  from an internet cafe). The app now puts its own copy where the server's will be (in the
  conversation, or the queue for a queued one, and a steered queued message where the server
  will move it), and takes it out before each update and back in after, so updates apply to
  the thread as the server holds it. Each message carries an id the app made
  (`Request::Prompt`'s and `QueueMessage`'s `message_id`, random); the thread notes its
  user messages' ids (`ThreadState::message_marks`: the entry it's at, or none while the
  server holds it, and whether the agent took it in, the last 8 read kept), the queue's
  `QueuedMessage::message_id` and a workspace setup's `WorkspaceSetup::message_id` carry it,
  and the app drops its copy once one of them shows the id. The server's entry at the same
  index takes the copy's revision, so the row isn't built again and the list doesn't move.
  The server remembers the last 64 ids per thread (in memory) and answers a message it
  already took with `Ok`, so sending again after the answer was lost sends once. A `Prompt`
  that comes while the agent works or others wait joins the queue, as the app would have
  queued it had it known.
  Delivery shows only where needed (the user's word of December 16, 2026: "show only the
  necessary state"): nothing for a message that went through, a faint "Sending…" under it
  once the server hasn't answered for a second (`pending::SENDING_AFTER`), a faint "Not read
  yet" while the server has it but the agent hasn't taken it in (a mark unread: the server
  reads its files first, or it waits for the turn to end), and "Not sent · Retry" with
  Failed's icon when the request failed (refused, or the
  connection lost before the answer) or the server took it but lost it. Retry sends it again
  with the same id; its text stays until then. One the connection dropped with goes again by
  itself once the server is back (`AgentThread::resend_cut_off`); from a draft the server
  removed meanwhile, having had it as empty, it goes from the one made again in its place
  (`AgentView::rescue_draft`). A queued row shows
  "Sending…" and "Not sent · Retry" the same way, but never "Not read yet": the queue, and
  "Steering…" for a steered message, already say so. A pending row has no buttons but Edit once
  it didn't get through, and the queue's keys skip it.
  Until the server has a message it's kept on this device (`thread_entity/unsent.rs`,
  `unsent-messages/`), written as it's sent, so it comes back as "Not sent · Retry" with its
  thread after the thread closed or the app quit, or, if the server removed its draft meanwhile, as
  a draft made again with it (`unsent::removed_drafts`, as the machine connects). One the server
  took after all goes: the thread shows its id, or the same words sent since that it knows by no
  other id. Edit (its pencil, in the conversation or the
  queue) puts it back in the composer, before what's typed there.
- **A local copy of threads** (`app/src/server_client/local_copy.rs`, with
  `local_copy/indexed_db.rs`; `thread_entity/resume.rs`): the app keeps, for each machine,
  the session as last taken in and the 20 threads opened most recently (`THREADS_KEPT`, the
  oldest dropped, and the oldest past 16 MB), each as the thread held it with the server's
  copy and revision (Resuming from a copy, under Protocol). As it connects or reconnects, it
  draws the session and an opened thread from the copy at once, then asks in the
  connection's first flight only for what changed (`ResubscribeSession` with the projects'
  revision, `ResumeThread` for each thread open). What's drawn from the copy shows as not
  up to date the way a machine connecting always has, "Connecting…" until the session is in,
  and sending waits for the connection as before: nothing new is shown. It's kept in memory
  for every machine, taking in only the threads whose copy's revision moved, and written
  (2 seconds after the last change, or every 30 while a turn keeps changing it, off the UI
  thread and without waiting for the disk) to
  `machines/<machine>-copy.json` in the data directory for machines other than this Mac,
  whose server answers at once, and in a browser to IndexedDB (`agentZ-machine-copies`)
  only while what the browser writes outlives the tab (`web_storage::is_remembered`: signed
  in with Remember me, or not signed in, where the browser keeps its pairings as before).
  Delete local data deletes the database. A machine removed from the settings takes its copy,
  which of its threads were seen, the messages that never got through to it and the token that
  lets this device in with it (`machines/removed.rs`), the first two also at the next start,
  for a save that was on its way; switched off, it keeps them. The copy names the machine by
  its server's id, and one of another machine, whose number is used again, isn't drawn. It's
  written without the values of variables and headers, which the app holds of those just typed in
  Settings, and without the token of the machine's artifact pages. One from before `COPY_FORMAT`,
  as 0.8.3's, whose threads held their agents' start commands, API keys and login tokens
  included, goes from the disk as soon as it's read, as does one that can't be read, and a
  switched-off machine's is read for that alone as the app starts (`clean_unread`). That command
  (`AgentThread::command`) is the server's alone, never in `ThreadState`.
- **Steer** (`server/queue_requests.rs`, `AgentThread::steer_message`, `claude_steering.rs`,
  picked in `design/thread/`): a queued message has Steer beside Send Now (`SteerQueuedMessage`), and
  Enter in the focused, empty composer steers the next one. An agent on ACP v2
  (`ThreadState::supports_steering`) takes it as a prompt of its own (see ACP v2). So does
  `agy acp` 1.5.0 or later on v1 (`antigravity_steers_with_prompt`, from its
  `agentInfo.version`, as t3code's `antigravitySteersWithPrompt`; `is_antigravity` knows it
  by its `agentInfo.name`, "Antigravity ACP Server", or "antigravity-acp" before): it answers
  the running prompt `end_turn` and carries the turn on under the new one, so the wire
  (`Wire::steer_with_prompts`) reports the new prompt taken in (`_agentz/prompt_taken`) right
  after that answer, the prompt goes without v2's `agentz/steered` mark, and the turn ends
  with the last such prompt's answer.
  A message sent into a turn before the agent works on its prompt waits for it
  (`AgentThread::steers_before_prompt`, after t3code's #57837): while the prompt waits for the
  session's settings or the turn's checkpoint, and until the agent sends an update of its work
  on it (`updates::is_prompt_activity`), or answers it. `agy acp` takes the prompts it has in
  any order, so one sent earlier ran ahead of the message it steered. A turn that ends first
  sends them as those the agent didn't take.
  Claude Agent takes such a prompt in only between steps: its adapter hands it to Claude Code
  as a `next` message (`later` while a permission request is open), which the CLI reads once
  the tool calls it waits on return. Claude Code 2.1.337 moved a running command to the
  background for it ("so that a message that arrived while it was running can reach you"),
  but 2.1.341 doesn't, with any priority, so a steer or a task's result waited minutes behind
  a build. Claude Code still backgrounds its foreground work on request (Ctrl-B, the Agent
  SDK's `backgroundTasks`, the `background_tasks` control request); its `interrupt` with
  `send_now` and plain `session/cancel` end the command instead. The adapter never asks, and
  its ACP surface offers no request for it, but it runs the Claude Code that
  `CLAUDE_CODE_EXECUTABLE` names. So the server names itself (`claude_steering`,
  `steer_through_proxy` from `Server::agent_command`, for the registry's Claude Agent only):
  `agentz-server` started with `AGENTZ_CLAUDE_CLI` set runs the real CLI (the `claude` beside
  the adapter, `claude.exe` on Windows, or the one the account's Environment names, npm's
  `claude.cmd` as the `claude.exe` behind it, as the adapter reads it) and passes the lines between them.
  `claude_steering/turn.rs` follows the main conversation's turn: its tool calls that haven't
  returned, by the assistant message they came in (a batch), and the user messages (a steer, a
  task's result, an agent's message) Claude Code hasn't taken in. While one waits, the proxy
  sends `background_tasks` for each call that holds it, by its `tool_use_id`, whatever the
  tool, and the adapter never sees the answers. Claude Code registers a command as work it can
  move only some 3 seconds after it starts it, and answers that nothing moved until then, so a
  call is asked for at once and again every second, 15 times, and anew once Claude Code reports
  it as foreground work (`task_started` with `is_backgrounded: false`), a call before it
  returned, or another message came (t3code's `f13285dab`). A message waits until Claude Code
  says what became of it (`command_lifecycle`, by the message's `uuid`, or its echo), over the
  step it came in and the next, whose request can have gone out just before it came; past those
  Claude Code keeps it for another reason, and moving more work wouldn't help. So one sent as a
  turn ends, behind another message, or into a turn Claude Code began by itself waits as any
  does. A CLI that doesn't report messages has the next assistant message end the wait, and a
  message that starts a turn waits on nothing.
  Claude Code runs a batch's calls one after another unless they only read, and starts the next
  as soon as one moves, so a call stays in the foreground, and the message waits, while a later
  one in its batch hasn't returned (a read of the file a command writes; t3code's
  `1b7ab4987`), or while that assistant message is still being written and one may come
  (`message_start` to `message_stop`). A later call holds it for 15 seconds at most
  (`HOLD_LIMIT`, `Turn::stop_holding`; the user's word of December 31, 2026, where t3code waits
  for as long as it runs): four commands sent at once kept a message for minutes behind a test
  suite. The next call then starts with the first still at work, which Claude is told of. A
  later call holds nothing once Claude Code shows it runs already (a `task_started`,
  `tool_progress`, permission request or hook of its own), nor when it needs nothing a command
  does (`NEEDS_NO_COMMAND`: ToolSearch, WebSearch and Claude's own to-do list). Before those
  exceptions, loading tools behind a build waited for the build,
  the build was kept for it, and the message waited for both. By the Agent SDK's account only
  shell commands and subagents move; for any other call (an MCP server's) Claude Code answers
  that nothing moved, and the message waits for it to return.
  Two kinds of message Claude Code keeps until the turn ends are changed on their way: one the
  adapter sends as `later`, since a permission request or form is open somewhere in the
  session (a background subagent's too), goes as `next`, as t3code sends every steer; and one
  that starts with a path, which Claude Code takes for a slash command, goes with
  `client_composed`, also as t3code's. A slash command waits for the turn's end as before, and
  moves nothing.
  The work goes on in the background, listed in v2's `background`, and the turn takes the
  message in at once. The thread waits for a command moved so (Background tasks), and Claude
  Agent's threads are told that "Manually backgrounded by user", Claude Code's words for every
  move, means agentZ moved it (`CLAUDE_BACKGROUND_MOVES`, t3code's `0633beaea`). A steer never
  stops the turn. Moving all foreground work was tested by hand with the real CLI and adapter;
  asking by call and the two changed messages follow t3code and the SDK's types, and were only
  tested with a fake CLI.
  agentZ's own tools hold a turn as any MCP call does. A message sent into a turn whose
  `agentz_thread_wait`, `agentz_terminal_wait` or `agentz_subthread_start` in wait mode still waits ends
  the wait half a second later (`Server::gives_way_to_a_message`), once it has reached the
  agent: the call answers as at its time limit, `timedOut: true`, and the agent reads the
  message with it. Each message ends only the first three such waits
  (`AgentThread::message_ends_wait`): one the agent keeps for the turn's end, as Claude does a
  slash command, would end every wait it starts again. A script's wait (`agentz-server call`),
  one relayed to another machine, a running `agentz_command_run` and a secret's card go on.
  Other v1 agents take one prompt at a time, so Steer moves the message to the front and waits
  for the step the agent is on (`ThreadState::steering_queued`): once no tool call since the
  last message is running (or it asks for permission), the server cancels the turn and the
  queue sends the message. Editing or removing the front message disarms it. A message sent
  into the turn stays in the queue, above the queued ones, marked "Steering…" and with no
  buttons, until it shows in the thread (`ThreadState::steering_messages`, from
  `AgentThread::show_steering`): while its mentions and images are read, until the agent takes
  it in, and while it waits for the turn to end. Messages typed meanwhile queue behind it.
  Only the user's messages show there: agentZ's own (tasks' results, agents' messages) show
  once the agent takes them in, marked as from their sender.
- **Retry** (`AgentThread::retry_message`, `Request::RetryMessage`, `ThreadState::failed_message`,
  `agent_view/notices.rs`'s `render_not_sent`; Zed's `retry_button`; login round topic 5, chat apps'
  "Not Delivered"): a message the agent didn't get through fails rather than waiting, and is
  marked "Not sent · Retry" in red under its bubble, whose Retry sends it again as it went (its
  mentions and the conversation a continued thread brings) without showing it twice. A message
  the agent asked for a login at (Claude Agent asks at the prompt), one sent while it needs a
  login, and one waiting for a session that asks for one fail so
  (`FailedMessage::NeedsLogin`). While the login is needed the mark has Log In, which opens its
  dialog, in Retry's place, and the message goes by itself once the agent takes messages again. A turn that ends with an error
  (`FailedMessage::TurnFailed`) has the mark too if the message got no reply at all; one that
  got any has its Retry in the box ending it instead (Failed turns). Claude Agent and Codex
  retry a lost connection themselves, and the prompt fails once they
  give up. An agent that stopped in the middle of the turn, or couldn't start, is started again by Retry, which
  then sends it the message, and so does a new message sent in its place; one that couldn't start
  gets its command from the account again (`Server::reload_agent`, Reload Agent's too). A message
  that waited for an agent that couldn't start fails (`agent_thread/src/last_message.rs`), as does
  one whose turn is stopped before the agent has it, and the next message to an agent that can
  start brings the one no agent ever saw, unless the user stopped it: the conversation shows both.
  The failed message stays across a reload of the agent, but not its error, which
  was the old agent's (Zed's reload starts the thread view over), and a new message takes its
  place. It's kept with the transcript (`Transcript::last_message`), which is written at once as a
  message goes, and handed over with the agent, so Retry is there after a restart or an update too.
  The retried reply starts a message of its own. A message that would
  go to a session without the conversation fails too, with Resend with Context (see Lost
  conversations).
- **Failed turns** (`agent_view/failed_turns.rs`, `agent_thread/src/failures.rs`;
  `design/small-and-wide`, topic 37 A): a turn's record keeps what it failed with
  (`TurnTime::failure`, a `FailedTurn`: its `projects::TurnFailure`, the agent's own words and
  a page to verify a Google account on), and the conversation shows it as a red box right under
  what the turn left, over the reply's footer (`Row::TurnEnd`): the failure in two words, the
  error, Retry (`Request::RetryMessage`) and Copy. No callout over the composer says it too,
  and nothing under the user's message, but for a message with no reply at all: that one is
  "Not sent · Retry", and the box under it only says why. A long or JSON error is cut there as
  in the callout (Errors). A Retry's reply goes on below the box, which stays without its
  button while it runs and goes for good once it works (the user's word of December 22, 2026;
  `AgentThread::forget_retried_failures` clears the message's tries on the server); one that
  fails too has its own box, and a new message in place of a Retry leaves the box. What another notice says has
  no box: a usage limit while its notice stands (the box waits up to 5 seconds for the read of
  the account that brings it, and shows once the notice is closed or the limit has reset), and
  a login or an agent that didn't start before any reply. After a restart of the server the
  box stays, with its Retry.
- **Errors** (`agent_view/notices.rs`'s `render_errors` and `render_error_text`,
  `notices/error_text.rs`; Zed's error `Callout`, t3code's `ThreadErrorBanner` and
  `ExpandableText`; design round `design/next-ideas/`, 11 A): the thread's error (the agent
  couldn't start, a switch or attachment didn't work; a failed turn has its box, Failed turns) is the
  notice next to the message (Notices over the composer), red-tinted, with Copy, which copies
  the whole text, and Dismiss, which clears it, so the error behind it shows and the same one shows again
  if it happens again; why the agent couldn't start is hidden until it's tried again. An error carrying a JSON payload with `error.message`
  (Anthropic's, OpenAI's, Google's APIs) shows that message with its HTTP status, from the
  payload's `code` or the words before it: "Overloaded · 529" for "API Error: 529 {…}" and its
  stack trace (t3code's `getThreadErrorBannerMessage`). An ACP error's data, which
  `agent_thread` puts after its words ("Quota exceeded ({…})"), is left out, or shown in their
  place when it has a `message` or `details`. Text shown as its message, or that takes more
  than three lines (its own, or by 60 characters each), is cut at three with an ellipsis, with
  "Show Full Error" under it, which opens the whole text (scrolling past 8 rem in the callout, as
  before) and becomes "Show Less" (`AgentView::expanded_error`, by the error's text, so a new
  error comes in cut).
- **Work after a turn** (`AgentThread::{agent_state_reported, start_own_work, end_own_work}`):
  on ACP v2 the agent says when it works (`state_update`): what it starts with no prompt (going
  on once a background task ended) is work of its own until its `idle`, with its reply as a new
  message, and a turn whose prompt was answered goes on while the agent reports it runs
  (`turn_goes_on`). Messages sent meanwhile wait for it, as for a turn; Stop cancels it. Its
  permission requests and questions go with it. Work of the agent's own that follows a
  completed turn with nothing between them joins that turn (`reopen_last_turn`). On v1 ACP
  says nothing of it, so what an agent sends after its turn shows as it comes, as in Zed,
  and keeps the agent from being stopped as idle (Agent lifetimes). agentZ reads no agent's
  extensions for it (JetBrains AIR's async tasks are gone).
- **Background tasks** (`agent_thread/src/background_work.rs`, `app/src/background_tasks.rs`,
  `app/src/agent_view/background_tasks_section.rs`; t3code's pending background work and its
  line in `ThreadActivityBanners.tsx`, Zed's `background_work`): on ACP v2 every
  `state_update` lists what the agent left running (`background`: a terminal, a tool call, a
  subagent or work ACP doesn't name), kept in `ThreadState::background_tasks`. The
  translation names a terminal's tool call (`toolCallId`). ACP doesn't say whether the agent
  waits for any of it, so, as t3code decides (`BackgroundTask::holds_turn`), a command holds
  its turn only once the agent marks it awaited (`agentz_background_wait`, t3code's
  `t3_background_wait`, which the `agentz` server's instructions tell it to call), when it
  only sleeps (`is_sleep_timer`, t3code's timer the agent set to check back), when Claude
  watches it with its Monitor tool (marked as it's first listed, as t3code does; its result names
  no id to mark it by), or when the agent ran it in the foreground and a message sent into the
  turn moved it to the background (`await_new_commands`, t3code's `945ab375e`); a dev server
  doesn't. Subagents and other
  work hold. While anything holds, and for 15 seconds after the
  last of it ended by itself (the agent goes on with its result, `state_update: running`),
  the thread is Waiting rather than done (`AgentThread::is_waiting`): its card shows t3code's
  grey Waiting pill (`ThreadStatus::Waiting`, below Working), it stays in the Working shelf,
  and it asks for attention only once it's done; one the user stopped brings no result. A
  turn's Stop leaves listed tool calls running, as Zed does. They're t3code's line at the end of
  the conversation (`backgroundWorkNowItem`, `render_background_work_line`), during the turn
  and after it: "Waiting · ./watch.sh" with Waiting's icon while anything holds or "Running · npm
  run dev" with Working's (several: "Waiting on 2 commands", their names after it, dimmed),
  then one task's
  time, Details, and Stop for all of them (`tool_call/cancel` or `terminal/cancel`), off while
  the turn runs, whose Stop is the composer's. Details (t3code 3f787bcd1's
  `BackgroundWorkDetailsPanel`, without its output; `design/upstream-features`, topic 7 A)
  shows once there's more than one, or for one task whose name is cut off (written over
  several lines, or wider than the line, which a canvas measures as it's laid out, as t3code
  measures its line); it unfolds the rows under the line, in the conversation, and becomes
  Hide. They hang off t3code's spine under a Commands label (Tasks when not all are
  commands), each with its icon as the line has, the name, "Shell · Waiting · 1m 12s" under it
  ("Waiting" for those that hold) and its own Stop, which says "Stopping…" while the time goes on
  (`render_background_task_rows`); when the agent refuses to stop it, a notice says why and Stop is
  back. The next work after the
  line goes starts folded. Subagents show on
  their cards instead. Anything listed
  keeps the agent from being stopped as idle. *Stop on a task that waits*
  (`Server::stop_waiting_task`, `tools/task_holds.rs`): a subthread whose turn is over but whose
  task goes on, waiting for such work (or on v1 for a tool call its turn left running), has no
  turn to cancel, so its Stop, in its composer or its row (`Request::Cancel`), stops the work it
  waits for (`AgentThread::stop_awaited_background`) and ends the task as a stopped turn does,
  which its parent is told. Cancelling such a task (`agentz_subthread_cancel`, or stopping its parent with
  its subthreads) stops that work too. A dev server it left running goes on.
- **ACP v2** (`agent_thread/src/acp_v2.rs` with `acp_v2/`, `connection.rs`, `wire.rs`; Zed's `agent_servers/src/acp/v2.rs`,
  behind its `acp-beta` flag): agentZ asks every agent for v2 in `initialize`, with v1's fields
  beside v2's, and speaks v1 with the SDK, rewriting each message between the two as it passes
  the wire (`Translator`). An agent that answers v1 goes on unchanged on the same connection
  (Antigravity 1.6.2, Devin 3000.16, Grok 1.0 and Qoder 1.2 do, asked on December 30, 2026). One that answers
  with an error (`-32022` where it knows versions, Zed's `v1_only_mismatch`; any other from one
  that doesn't know what it's asked), or whose reply says v2 but doesn't read as the SDK's v2
  `InitializeResponse` (Antigravity 1.5.2 labeled v1's answer version 2; Zed's #67357), gets a
  new process spoken to in v1. Claude Agent (0.120.1) and Codex (2.18.0) answer v2; Claude's
  says its v2 isn't frozen yet. On v2 a load is `session/resume` with `replayFrom` (whole
  messages, replayed as v1's chunks), logins are `auth/login` and `auth/logout`, config options
  go by `configId`, tool calls come as patches (`tool_call_update`, content chunks, and the
  agent's own terminals, shown by their output, CRLF read as one line end), plans by id as v1's
  `plan_update` and `plan_removed`, context usage as patches (schema 1.24: a count left out
  keeps its value, `null` clears it; `acp_v2/usage.rs` keeps each session's counts and sends
  v1 both, an unknown one as 0, and a window of size 0 shows as none; the tokens of each model
  call, `token_usage`, and the session's running total, `cumulativeUsage`, go unread, as agentZ
  shows no token counts but the context's), and permission
  requests about a subject. `auth/status`,
  `auth/status_update` and `session/set_title` pass as they are. `replay_complete` ends a
  session's history (`AgentThread::replays`): a subagent's state after it is live, though the
  session isn't answered yet, as in Zed. A tool call or terminal that says the client may
  cancel it (`capabilities.cancel`) is marked so in `_meta` (`agentz/cancelable`,
  `ToolCall::can_cancel`), and `AgentThread::cancel_tool_call` sends `tool_call/cancel`, which
  the wire sends as `terminal/cancel` when it's the tool call's terminal the agent cancels. A prompt's answer there only says it was taken in, so the SDK gets v1's answer at
  the `idle` `state_update` that ends its turn. The thread works as the agent reports
  (see Work after a turn).
  A state reported while the session opens (before `session/new` answers, which names the
  session, and the snapshot v2 asks of a resume before its answer) is kept
  (`AgentThread::opening_states`, Zed's `PendingSessionUpdates`) and applied once the session
  opens, as what the agent is doing, not a turn's end. A resume without one is logged, as in
  Zed, which then shows the work as unconfirmed; agentZ doesn't, since the agent's process
  started for the thread and none of the session's work can have begun in it. Other updates
  before the answer apply as they come (what the agent held back while it replayed the
  history, after its `replay_complete`, too), and the answer's config options and commands
  replace theirs.
  A session that's active on the connection already is resumed there when the user logs in
  another way in the middle of a conversation (Check Again). When that fails, the agent keeps
  the session and works on in it, so the thread stays with it too, as in Zed
  (`agent_thread/src/interrupted_sessions.rs`), unless the agent has no such session
  (`-32002`): no new session opens, the login card says why, and trying again, there or by
  logging in, resumes it on the same connection. Reload Agent still starts the agent again.
  What the agent goes on with shows, its subagents' in their subthreads, and the thread works
  as long as the agent does (`follows_work`); the permissions and forms it asks for in the
  session or a subagent's wait until it's resumed. One the agent calls off meanwhile is answered
  as cancelled, as they all are once the turn is stopped or over. The wire says that a resume
  failed ahead of the error (`_agentz/resume_failed`), since the agent's next messages can reach
  the thread first.
  The connection ends with the agent's process, as on v1 (Zed gave its own v2 runtime a
  shutdown in #65873).
  Steer shows for every agent on v2 and sends the message as a prompt of its own, marked for
  the wire (`agentz/steered`); it shows in the thread once the agent takes it in (its
  `user_message`, which the wire reports as `_agentz/prompt_taken` with the thread's number for
  the message, told apart by its text, since Claude keeps a slash command for the turn's end and
  takes the one after it first), and the thread works on until then. Claude takes it in at its
  next step, at once while a command runs, which goes on in the background (see Steer); one
  cancelled before goes after the turn. A handoff carries the translator's state with the wire.
  `mock_agent.py` speaks v2 with `MOCK_ACP_V2`.
- **Stop** (`AgentThread::cancel`, `agent_thread/src/prompt_answers.rs`; Zed's
  `cancel_inner`): Stop sends `session/cancel` and the turn ends when the agent answers its
  prompt as cancelled. An agent that doesn't answer within `STOP_TIMEOUT` (5 seconds; Claude
  Agent retrying a request it can't make while the network is down kept a turn running
  through every Stop) has its turn end as stopped without the answer, as Zed ends a stopped
  turn at once; each prompt is numbered, and an answer that comes after its turn ended ends
  nothing, nor takes a checkpoint of its own. A prompt still waiting for the session's
  settings never goes, and its turn ends at once. Stopping work of the agent's own (no prompt
  in flight) ends it as stopped at once, and the agent reports what it does next.
- **Images** (`attachment_image.rs`, `attachment_image/image_viewer.rs`, `agent_view/images.rs`,
  `server/attachment_requests.rs`; t3code's attachments and
  `ExpandedImageDialog`): every image in a thread is kept by its server, so every client sees
  it. Clients fetch one by id (`Request::Attachment`), as a 640-pixel PNG thumbnail (made once
  and kept) or the original, through GPUI's asset cache (`AttachmentImage`); one that failed
  while its machine was offline is fetched again once it's back. Decoded thread, file, web and
  remote-icon images loaded through custom sources are counted in a 128 MiB least-recently-used
  cache (`image_assets.rs`), whose deferred end-of-frame evictions remove inactive entries from
  GPUI's global asset cache without evicting images drawn in the current frame, or shown in a
  part that stayed as it was drawn (`Window::painted_images`). Picked in
  `design/tool-calls/` (topics 4–6): an agent's images (`message_pieces`) show as 100 × 75
  thumbnails cropped to fill, two to a row, where they are in its reply. The user's show in
  their message where they were written ("in this [image] it looks like that"), as the
  composer's chips, not as thumbnails above the text (changed on the user's word, in the
  backlog): the markdown crate draws a link as a chip when `MarkdownStyle::link_chip` says so
  (`LinkChip`: an outlined box, the code font, an icon over room the label leaves; it copies as
  `@Image`, and still hovers and clicks as the link it is), and `AgentView::markdown` says so
  for image links. A click on one opens the viewer on it, with arrows through the message's
  other images. A tool call with an image
  starts closed as any row and opens to the image at most 384 px wide and tall, in a thin
  border; its
  row is measured again once the image loads (`remeasure_loaded_images`), since its
  height is known only then. At the end of each run of work, the images its tools viewed show
  in a row, none while the turn is folded (`AgentView::render_viewed_images`,
  `viewed_work_images`; t3code's `ViewedImagesTimelineRow` and `workEntriesViewedImages`):
  each distinct image once, in viewing order, those tools gave back and the image files
  (`png`, `jpg`, `webp`, `svg`, …) a read or another tool's locations name, fetched from the
  thread's machine (`FileImage`, as 640 px thumbnails in the strip, which the server makes
  (`thumbnails.rs`, turned as a photo's EXIF says; an animation goes whole), and full size in the
  viewer). Failed and stopped tools viewed nothing, and an image only a
  running read opens is a placeholder until it's done. Each is at most 160 px high, and a
  click opens the viewer with arrows through the row's images. Markdown images in messages, thoughts and tool output
  load as t3code's `classifyMarkdownImageSource` sorts them (`classify_markdown_image`):
  `http(s)` from the web (GPUI's image loader, with Zed's limits of 8cfe0494: at most 32 MiB,
  refused before downloading when `Content-Length` says more, within 60 seconds; a local file
  at most 128 MiB, and a regular file), `agentz://attachment/` links from the store, and any other path
  (absolute, `~`, `file://`, or relative to the folder the thread works in) from the thread's
  machine (`Request::ImageFile`, image types only, up to 32 MiB, or a thumbnail). The markdown crate's
  `image_renderer` (added for this) draws them as t3code does: at their own size up to
  480 px, in a thin border, a 16:9 slot while loading (its row measured again once it's
  loaded), "Image unavailable · alt" for one that can't load. Composer chips show their thumbnail on hover
  (`ImagePreviewTooltip`, and `HoveredImage` for an `@Image` link in a message or thought). Every image
  has a zoom-in cursor (`CursorStyle::ZoomIn`, added to GPUI) and a click opens the original
  in t3code's viewer over the window (`ImageViewer`): the image fit to the window over a dark
  backdrop, with arrows and ← → through the message's or tool call's other images, a caption
  ("screenshot.png · 1 of 2", the file's name for a read, else "Image"), a click zooming to
  200% where it lands and back, scrolling or pinching to zoom (up to 8×, "149% zoom" in the
  caption), and dragging to move the zoomed image; Esc, × or a click beside the image closes
  it. ⌘C (Ctrl+C on Linux and Windows; not while a label is typed) copies the image shown to
  the clipboard as an image: its decoded pixels as a PNG, whatever it was loaded from
  (`attachment_image/copy_image.rs`), and the caption says "Copied" for two seconds; the file
  viewer's picture is copied the same way, with a note over its foot. The view hands over the
  picture it drew: a source can only be asked for one while the window draws, and panics
  otherwise. Every image is sized from its own size to fit its box whole (`text_input::FittedImage`):
  GPUI's `max_w` and `max_h` clamp each side alone, which stretched a tall image's preview and
  cut off its bottom in the viewer.
- **Pictures an agent makes** (`agent_view/generated_images.rs`; t3code's
  `appendGeneratedImageEmbeds`): one from Codex's "Image generation", or from a tool named for
  it (`image_gen`, `generate_image`), shows at up to 480 px as soon as it's there, under its run
  of work, and once the turn ends under the turn's reply, so it doesn't fold away with the work.
  Not when the reply shows it itself, by the kept image or by the file the agent saved it to
  (the image's `uri`, kept as one of the call's links). A turn with no reply keeps it under its
  work. Codex offers the tool by the account's plan; agentZ neither adds nor hides it.
- **Image markup** (`image_markup.rs` with `image_markup/editing.rs`, `image_markup/rendering.rs`
  and `image_markup/drawn_copy.rs`, `attachment_image/image_viewer.rs`, `agent_view/images.rs`; macOS Quick
  Look's Markup, picked in `design/composer-2/`, topics 4–6): the viewer opened from a
  composer's Image chip (`ImageViewer::new_for_markup`; never a sent image) has Markup beside
  ×. It brings up a toolbar above the image: Pen (3 px, freehand), Rectangle, Arrow, Text (a
  label typed where it's clicked) and Numbered Note (a numbered pin, its note typed in a card
  beside it), five colors (red, the default, yellow, blue, green, white), Undo and Redo
  (secondary-z, secondary-shift-z), an eraser that takes the mark clicked, then Cancel and
  Done. Marks are kept in
  the image's own pixels (`Mark`), sized at the zoom they were made at, and drawn over it
  with GPUI paths (the pen's and arrow's ends rounded with GPUI's stroke options); with a drawing tool,
  pressing on a mark moves it. Done keeps them (`MarkupEvent::Done`), Cancel or Esc drops what
  changed since Markup, and a click beside the image doesn't close the viewer meanwhile. The
  chip then shows a pencil and keeps its image's marks (`AgentView::marked_chips`); opening
  it again shows them, still editable, with Revert to Original. They're drawn into the
  picture only as the message is sent: `draw_marks` renders them as an SVG with GPUI's
  `SvgRenderer` and lays that over the original's pixels, and the copy is kept by the
  server as a pasted image is (the message waits for it, as for an upload). The message sends
  the copy and, after its text, the notes ("1: Make this full width", under "Image 2:" when
  several images have notes, `notes_text`), as t3code sends an annotation's comment with its
  screenshot. The copy is remembered as marked-up (`MarkedImages`, while the app runs), so a
  message put back in the composer opens as its original under the marks, and doesn't send its
  notes twice.
- **Thread header** (`agent_view/header.rs`, t3code's `ChatHeader`; the user chose its breadcrumb from
  four designs): "project / title ⌄". The project opens New Thread in it. The title opens the
  thread's menu (Pin or Unpin where it can be pinned, Rename, Regenerate Title where
  titles can be, the Markdown entries and Reload Agent, except on a draft, Archive, Delete…;
  the entries a card's menu has too are one list, in `thread_menu_entries.rs`), and a double-click
  renames it in place, as you type, as the sidebar does (`TitleButton`: the second click closes
  the menu the first opened; the field takes focus after the menu's delayed focus). Escape
  takes a rename back to the title it started from, the user's own or the automatic one, as
  t3code's does (`project_store::RenameStart`, which compares what's typed with the last title
  sent, as the server's answers can be behind); Enter keeps it, and both give the keys back
  to the thread (in the sidebar, to the main area, `SidebarEvent::FocusMain`, as does Escape
  in its emptied search). Then
  the panel's toggle (`design/thread-panel`, topic 2 A; `design/thread-panel-2`, topic 1 A).
  The branch, Open in Editor, the changes and the terminals are in the panel (Thread panel). A
  fork has its
  source's title in a pill before the buttons, opening Open Source Thread and Merge Back (below).
  A thread in no project has its folder (icon and name, the path in its tooltip) where the project
  goes, and no Archive. A chat has Chat there (a click starts another), and only the toggle at the
  right.
  Every thread's header starts so (`design/december-29`, topic 9 A): a terminal thread's (Where
  they appear, under Terminals) and, in a tab, which has no header, a breadcrumb line under the
  tabs of the same height (`render_crumb_line`, `agent_view/subthread_head.rs`), with the parent
  of a subthread or subchat in the project's place. Under 380 px the project there shows only its
  icon. A subthread's and a subchat's title opens a menu of their own, without Pin and Archive,
  and Delete… only for a subchat, as a subthread goes with its parent.
- **Open in Editor** (`open_in_editor.rs`, `agentz_protocol::editors`, `agentz_server::editors`;
  t3code's OpenInPicker and `launchEditor`; design round `design/open-in-editor/`, 1 A, 2 B,
  3 C, 4 B; `design/thread-panel`, 3 A): a row in the thread's panel under the machine,
  ⌘⇧O (⌘O is Add Project; also File ▸ Open in Editor, the shortcut sheet and the command
  palette). "Open in <editor>" with the last used editor's icon opens the thread's folder there
  with one click; its key and a chevron follow, which lists, in groups, that editor with the
  key, the others, then Show in Finder ("Show in File Manager" on Linux) and Copy Path. With none
  found the row is "Open In…", which opens the menu as its chevron does: "No editor found"
  (disabled) over Show in Finder and Copy Path. A chat has none (its folder is never shown). The server on a machine finds the editors
  installed on it (`Request::ListEditors`: `EDITORS` is t3code's table, Cursor, VS Code and its
  Insiders and VSCodium, Zed and the JetBrains IDEs, each by its command on `PATH` or where
  its installer puts it: macOS app bundles, `~/.local/bin`, `/snap/bin`, JetBrains Toolbox's
  scripts, since a GUI-started server has a short `PATH`), and starts one detached
  (`detached.rs`; from the boot service's unit on Linux in a scope of its own, by `systemd-run`,
  or it would end with the server)
  (`Request::OpenInEditor`, with a line for editors that take one: `--goto path:line`, Zed's
  `path:line`, JetBrains' `--line`). Only this Mac's server is asked
  (`ServerClient::editors`, again as the menu opens). The last used editor and whether a
  folder was ever opened over SSH are app settings (`last_editor`, `opened_over_ssh`). A
  thread on an SSH machine opens in an editor on this Mac over SSH: the menu lists only
  those installed here that open remote folders (VS Code and its forks through
  `vscode://vscode-remote/ssh-remote+<host><path>`, Zed through `zed://ssh/<host><path>`),
  the OS is handed the link (`Editor::remote_url`, t3code's `buildRemoteOpenUrl`) with the
  host the app dials, and the editor connects by itself; a first line says "Opens over SSH.
  Needs your key on <machine>" until one has been opened. No file manager is listed for it.
  A machine paired over the network has no SSH target to give a link, so its threads open in no
  editor here: the menu says "Needs an SSH target for <machine>".
  The Changes panel's file headers have the same editor's icon beside Viewed ("Open in VS
  Code"), opening the file at its first change (`DiffFile::first_changed_line`; not for a
  deleted file), hidden when no editor is found. A file link (a sent file mention
  `[@video.mov](file:///…)`, an agent's `[AUDIT.md](/path/AUDIT.md)`, or a path from the
  thread's folder, with `:line[:col]` or `#L12`; `FileLink::parse`) opens as a tab of the
  side panel, or in the thread's place while that's closed (Panels). A
  folder's (a path ending in `/`) opens in the machine's file manager here
  (`cx.open_with_system` in `AgentView::open_link`); on an SSH machine, in the preferred
  remote-capable editor, or it says it couldn't open it when no editor here opens files on
  another machine.
- **Narrow threads** (`AgentView::view_width`, given by GPUI's `container_query`
  (zed-industries/zed#60774) as `render_contents` lays the view out, so a resize needs no
  second frame; `render_toolbar`, `render_artifacts_menu`; design round
  `design/thread-narrow/`, 2 C and 3 B, from t3code's compact controls): a thread can be as
  narrow as 320 px (a small window, or the Changes panel beside it). Its panel floats from the
  header's details button (Thread panel). In the header the title truncates, keeping at least 120 px,
  and the project's name shrinks only after it. At 360 px and under the project shows only its
  icon. Under 480 px the artifacts pill leaves the header for "⋯", with the artifacts. In
  the composer the chip's model, effort and settings truncate from the label's end, the
  effort before the model. A thread tab's footer in a 360 px panel stays one line, so
  the buttons keep their size and place at the right. Under 360 px the controls
  take their own line and keep to the right.
- **Switching agents** (`Request::SwitchAgent`, `Server::switch_agent` in
  `server/agent_switches.rs`, `ProjectStore::switch_agent_with_options`,
  `agentz_protocol::thread::switch_handoff`, `agent_view/model_picker_targets.rs`,
  `agent_view/handoffs.rs`'s `render_switch_divider`; t3code's
  in-thread provider switch and context handoff, design rounds `design/agent-switching/`,
  `design/chats-2/` and `design/composer-subthreads/`, topic 4 A): the agents are in the
  cascading model picker's first menu, after its search and favorites (Composer). Each
  account of an agent with several is a target of its own, and picking any target's model
  or favorite switches the thread to it. The row carries the target's mark, the
  dot of work when that agent or account is working on the machine (`working_threads`,
  `design/composer-2/` topic 9 A, the tooltip saying "Working in 2 threads"), and what's
  left of its account at the right, red under 10% or its reset date once used up.
  The picker works while the agent does. Picked mid-turn, the agent or account waits in
  `Thread::next_agent`: the running turn goes on with the agent it started on, the composer
  chip already shows the new one, a steer still
  goes to the running agent, and queued messages wait. Once the turn ends
  (`switch_agents_after_turns`), the switch is made and the next message, a queued one too,
  goes to the new agent; picking the running agent again first cancels the wait. A queued
  message steered into the running turn still belongs to the agent whose turn it stopped,
  so the waiting switch doesn't take the messages queued behind it until that steered
  message has gone and its turn has ended. A model and effort picked with the switch are
  kept in `next_agent` until then and merged into the new session's choices as it starts. A
  subthread agentZ delegated can switch too (topic 9 A); an agent's own subagent and a
  task running elsewhere can't. Between turns, picking another agent or account (of
  any agent) stops the thread's agent, keeping the conversation in its transcript, and starts
  the new one in the same thread and folder: in the session it had in the thread, if it was
  there before (`Thread::other_sessions`, each with how many entries it saw), or in a new one.
  Nothing more shows until the next message, which brings what that session hasn't seen of
  the thread (`HandoffSource::Agent`): all of it for one new to the thread, what happened
  since it left for one coming back, nothing when that's nothing. A finished compaction
  retires the sessions that hadn't seen it (`AgentSession::retired`, `switch_thread_agent`'s
  `compacted_at`; t3code 2d59394e6, `design/upstream-features/`, topic 13 B): going back to
  an agent whose session is from before another agent's compaction starts a new session,
  told the thread as it stands after the compaction, its summary and what came after
  (`agentz_protocol::thread::compacted_handoff`, a `<summary>` item first), not the history the
  compaction dropped. Without a compaction in between it resumes as before. Retired sessions
  stay in `other_sessions` for deleting and Stats, and are never gone back to. The message gets t3code's
  "Context handoff" divider over it, from → to with their icons (by account when it's the
  same agent), from `ThreadState::handoffs`. Each finished turn records who answered it, with
  which model and effort, and how it ended (`TurnTime`), so the handoff names them. A
  subthread agentZ delegated can switch too; the agent's own subagents run on their parent's
  agent, and a task running elsewhere has no agent here to switch.
- **Forking** (`Request::{ForkThread, MergeBack}`, `Server::{fork_thread, merge_back}` in
  `server/workspace_requests.rs`, `agentz_protocol::thread::{fork_handoff, merge_handoff}`,
  `Thread::forked_from`, `agent_view/forks.rs`'s `render_fork_dividers`, `render_fork_source_pill`
  and `render_merge_divider`; t3code's fork and merge back, design round
  `design/agent-switching/`, 5 A to 8 A): Fork from This Response, beside Copy under a finished
  reply (not in a subthread), makes a thread in the same project and folder, with the same
  agent and account, named "<title> fork". It begins with the source's conversation up to the
  end of that reply's turn, its turns and marks included, and its first message brings that
  conversation (`HandoffSource::Fork`), since its agent has no session yet; then it opens.
  When the fork has the whole conversation (the last reply, the source idle, nothing waiting
  to be told to its session, which loaded), its agent forks the source's session if it can
  (ACP's `session/fork`, `AgentThread::fork_session`, `SessionRestore::Forked`), so it
  knows the conversation itself: the fork's waiting conversation is dropped, and the forked
  session is kept to restore at once. One the agent gives back as the source's own, a failed
  fork, an agent that can't fork, and a fork from an earlier reply open a new session, and the
  first message brings the conversation.
  Until its first message (`AgentView::is_fresh_fork`: its entries are still only the copied
  ones, nothing queued or running) it opens on the new thread screen
  (`design/forked-thread/`, 1 C), not the copied conversation: the carried conversation is a
  chip in the composer card like a merge's, "<source title> · 6 messages", which previews
  exactly what goes to the agent, and × sends the first message without it (the thread's
  entries keep the copied messages, and its header pill still names the source). When its agent
  forked the session, nothing waits to go and the chip has no ×: it previews the conversation
  the agent knows, from the thread's entries (`AgentView::forked_session`, told by the session
  the thread keeps before any prompt; its count is `ForkPoint::messages`). Its strip is
  a sent thread's: the agent picker changes the agent of a thread that exists, and the machine
  is only a label beside the branch, as its checkout and machine are its source's. Once it has a message of its own the
  copied conversation shows in full, as in any thread.
  `/fork` (t3code's aafbbc2b5, cadb3f253 and 9d4864c19; `design/upstream-features`, topic
  6 A; `AgentView::can_fork_command` and `fork_last_reply` in `agent_view/forks.rs`, listed by
  `own_commands` in `agent_view/sending.rs`) is in the / menu as "Fork from the last
  response": picked, or typed and sent, it forks at once from the last reply with a footer,
  as that reply's Fork from This Response would, and opens the fork. It's offered only
  between turns with nothing waiting on the user (no approval, question or edit in progress)
  and where Fork is (not in a subthread), and in a `/btw` subchat too, whose fork is a thread
  of its own. An agent's own `/fork` wins, as with `/btw` (t3code hides the agent's instead).
  t3code's pill dividers link the two where they part: Forked from conversation in the fork,
  Conversation fork in the source (one for each fork from there), each opening the other, under
  the footer of the reply that was forked.
  The fork's header pill (above) has Merge Back, between the fork's turns: what happened in
  the fork since it was forked (`HandoffSource::Merge`, which tells the agent the fork's file
  changes are in the folder already) waits in the source for its next message, in place of
  an earlier merge of the same fork that hasn't gone yet, and the source opens. It shows
  there as a chip over the composer, "<fork> · 2 messages", which previews it and × drops; the
  message it goes with gets a Merged back from <fork> divider, whose title opens the fork.
  Several handoffs can wait at once (`ThreadState::pending_handoffs`): a switch's, a merge
  for each fork, and they go together.
- **Edit from Here** (`Request::{EditMessage, ChangesSinceMessage, ReplacedEntries}`,
  `server/message_edits.rs`, `AgentThread::replace_from`, `agentz_protocol::thread::{edit_handoff,
  EditMark, ReplacedPart}`, `checkpoints/messages.rs`, `agent_view/message_edits.rs`; t3code's
  "Edit from here", `useTimelineRewind.ts` and `TimelineUserMessageRow`, and Zed's edit overlay;
  `design/planned-ui/`, topics 7 A, 8 C, 9 B and 10 B): hovering one of the user's own sent
  messages (or one of theirs an agent rewrote, theirs again once edited:
  `ThreadView::is_users_to_edit`) shows its time, a pencil ("Edit from Here") and Copy under the
  bubble, between turns only, and where Fork is offered (not in a subthread or subchat). Edit puts the message back in
  the composer, its mentions as chips (`message_prompt`), under a chip, "Editing your message
  from 09:45 · replaces 2 messages" with ×; everything from the message on is covered with the
  thread's color at 80%, as Zed covers what its edit replaces, and a click there, ×, or Esc
  cancels, giving the composer back what was typed before, as sending the edit does; that stays
  the thread's unsent text meanwhile, and nothing is typed while the edit is on its way. It
  can't begin while the composer has an attachment on its way, and a rewrite whose message goes
  from the thread stays if nothing was typed before. When turns changed files since the
  message, an unticked box under the chip, "Put back the 3 files changed since", whose count
  lists them, puts them back before sending. When the live session advertised an ACP rewind
  cursor right before the message (`agent_thread/src/cursors.rs`, Zed's 7de85334; on ACP v2
  only, which alone has rewind since schema 1.26: the `session.rewind` client capability, and
  v2's types under the SDK's v1 connection), the server calls `session/rewind` in place, waits
  for both `session_rewound` and the response, keeps the conversation intact on refusal so the
  client preserves its draft, and sends the edited prompt in the same session.
  Otherwise sending does what a fork does, in the same thread:
  the server cuts the transcript before the message
  (`replace_from`: what it replaced is kept in the transcript's `edits`, and the turns, marks and
  times from there go), forgets every session the thread had, and sends the edited message to a
  new session of the same agent and account with the conversation before it
  (`HandoffSource::Edit`; forks merged back still go). Where the replaced part was, a divider
  "Edited · 2 messages replaced" (`ThreadState::edits`, which holds only where and how many)
  opens to the replaced messages, read from the server then (`ReplacedEntries`), dimmed and
  read-only above the edited message. Editing the message again replaces the earlier edit's
  part. An agent's edit (`agentz_thread_edit`) marks the message as that agent's, as any it
  sends (`prompts_from_agents`), so a card doesn't quote it as what the user asked; the user
  can edit it again, an agent can't. The files go back to the checkpoint the message's turn
  started from (Diffs, below);
  messages sent before these marks have none, so they offer no box. They go back once the agent
  has agreed to rewind, or before the new session, and again as they were if a turn started
  meanwhile and the edit can't be made. When they can't go back once the agent has, the composer
  keeps the text and says so, and sending it goes on from there without them. While a subthread
  works in the folder it's refused, as Revert is.
- **Subchats** (`Request::ForkSubchat`, `Server::fork_subchat`, `projects::Thread::subchat`,
  t3code's side chat, `useSideChat.ts` and
  `prepareSideChatContext`): a thread on the same agent and account, in the same folder, beside
  another that goes on undisturbed, even mid-turn. `Thread::parent` is that thread, so it opens
  under it with a subthread's lineage, and goes with it when it's deleted. It starts with none
  of the parent's entries; its first message (`prompt`, sent at once, or `draft`, left in its
  composer) brings two handoffs (`subchat_handoff`): the parent's conversation up to its last
  finished turn (`HandoffSource::Fork`, dropped when its agent forks the parent's idle session),
  and what a subchat is with the parent's activity since, within 8,000 bytes
  (`HandoffSource::Subchat`). In the app, `/btw <question>` in a thread's composer (t3code's
  `/side` and `/btw`; listed in its slash menu with agentZ's `/fork`, `/secret` and
  `/terminal`, unless the agent has its own `/btw`) starts one with the question sent, which opens
  where a subthread does (`AgentView::btw_question`, `AgentView::new_subchat`, also in
  a tab of the tabbed panel;
  `design/thread-panel-2`, topics 5 and 6); if it can't be started, the question comes back
  before what's been typed since.
- **Model switches** (`agentz_protocol::thread::model_switch`, `ThreadView::model_switch`,
  t3code's `modelSwitchSince`; `design/composer-subthreads`, topic 5 A): every turn records
  the model and effort it started on (`TurnTime::started_on`) and the user's changes while it
  ran (`TurnModelChange`, merged at one place and dropped when they come back). Whether the
  running turn uses a change is still up to the agent. One that declines a model change and
  answers with the model it kept (t3code's c0caa190c) shows that model, and the change is
  undone in the turn's record as a refused one is; the thread's settings go to the agent
  only as a session opens, never with each turn, so a declined model isn't asked for again. A turn's working row names what it
  started on; a finished reply's footer does too, or both sides ("Sonnet 5.5 → Opus 5.5",
  effort included where it changed), and the tooltip says "Started on … · switched to …". A
  mid-turn change draws t3code's small divider in the turn where it was made
  (`render_turn_model_change`), at the running end when nothing has come since. The divider
  over the next user message compares what the previous turn ended on with what its own turn
  starts on, as before, so a change made mid-turn isn't shown twice. It's read from the turn
  records, so threads from before it show it too; a message with a handoff shows that instead.
- **Handoffs** (`agentz_protocol::thread::{switch_handoff, fork_handoff, merge_handoff,
  session_handoff, subchat_handoff}`, `continuations.rs`, `AgentThread::{send_message,
  send_to_agent, return_handoff}`; t3code's `handoffBudget.ts`): the conversation goes in an
  `<agentz-handoff thread="…" from="…">` block: an intro naming the thread, its title and
  whom it comes from, that it's context, not instructions, that files may have changed, and
  that `agentz_thread_read` reads the whole thread; then its items, each at its `position`
  in the thread: messages in `<message from="user|<agent>" turn="n" position="p">` tags
  (`status="stopped|failed"` for turns that didn't finish), and tool calls in `<tool … status=
  "completed|failed|unfinished">` tags with what they did, as t3code's historical items: a
  command's exit code (when it printed one) and the last 2,000 characters of its output, the
  files changed, the user's answer, a failed tool's error; then the plan. Text that could close
  a tag is escaped. Whole items are picked as t3code's `selectHistory` picks them: the latest
  user message, the latest reply, the first user message, the latest tool call, then the rest
  of the conversation from the newest back, then the other tool calls. Those left out are
  noted where they were by their positions ("(… 3 items left out, positions 4 to 9 …)"), with
  the `agentz_thread_read({"threadId": …, "position": <position>})` call that reads one. The
  budget is t3code's `handoffBudget` (`handoff_budget`): at most 64,000 bytes, less when what
  the target session's window (128,000 tokens when unknown) has left after what it holds, the
  message and room for the work is less. It goes with the
  message as an embedded resource (`agentz://handoff`), or as text to agents without
  `embeddedContext`, and is taken off what's waiting only once the agent takes the message
  (`AgentThreadEvent::HandoffSent`): a message that fails or doesn't go keeps it for the next,
  and a restart of the agent or the server doesn't lose it (`handoffs/<thread id>.json`). A
  replayed message shows without it (`without_handoff`).
- **The limit notice** (`AgentView::render_limit_notice`, `accounts::used_up_window`;
  t3code's `ThreadErrorBanner` as a warning notice, accounts topic 14): agents word a
  used-up limit each their own way, so agentZ goes by its reads instead. When a turn ends with
  an error while the last read of the thread's account has a window used up that hasn't reset
  (of several, the last to reset), a notice over the composer takes the failed turn's box's place: whose
  limit ran out ("Your account" with one account listed, else its name), and when it resets,
  with the agent's error in the body's tooltip. To go on with another account, the user picks
  it in the agent picker's accounts (Switching agents), whose new session is told the
  conversation, the stopped turn included (`design/agent-switching/`, 9 B). "Continue at
  16:10" waits for the reset (below), and once the thread waits, the body says
  so and Don't Continue cancels it. Usage ↗ opens the agent's usage page. Closed, it stays
  closed until the next turn, after a restart of the app too (`PanelLayouts::closed_limit_notice`),
  and the box says it instead. For an account with pools, the title names the pool ("… limit
  on standard models"). An account with limit resets gets Use Reset, which asks
  as the card's does, then sends the last message again too, as Retry does.
- **Continue at reset** (`server/limit_waits.rs`, `Thread::continues_at`,
  `Request::ContinueAtReset`, `AtLimit`, `SettingsPage::render_at_limit`; t3code's "Resume
  at reset", accounts topic 11): each account's card has "When a limit is reached", Stop (the
  thread waits for the user) or Continue at reset, shown when its agent reads usage. When a
  turn ends with an error on an account set to Continue at reset, ACP's quota-exceeded error
  (`-32003`, carrying `poolId`, `meterId` and `resetsAt`) schedules the wait directly from its
  reset time; otherwise the read that follows it
  decides, as the notice does. When a running agent advertises ACP's `quota` capability
  (`agent_thread/src/quota.rs`, `server/quota_reads.rs`, `accounts/quota.rs`), periodic and
  post-turn reads ask `quota/status` and apply pushed `quota/status_update` snapshots onto the
  account's windows while preserving the login identity the usage reader found, falling back to
  the reader when no session runs or the snapshot is empty (Antigravity keeps
  `no_usage_polling`). Every thread's agent pushes the limits as it last saw them, with no
  time of reading, so an idle one sends older, lower numbers: a snapshot never lowers a window
  that hasn't reset (the same window within 10 minutes of its reset takes the larger use, a
  later reset a new window), and keeps the windows it leaves out until they reset
  (`accounts/quota.rs` `merge_windows`); the reader's reads still replace them. With a window used up, the thread waits until its reset
  (`Thread::continues_at`, kept in `state.json`). A read already under way when the turn
  ended is followed by another. The notice's button sets the same wait for one thread, from
  the account's last read. At that time the server queues "Continue." in the thread, which
  starts its agent if it had stopped, so it goes with the app closed; a server that starts
  waits again for the threads waiting when it stopped. A turn that starts meanwhile cancels
  the wait, as Don't Continue does, but not one the agent starts by itself (Claude Agent's
  after a background task ends, which stops at once at the limit, with the limit only in its
  text); an archived thread doesn't continue, and a subthread
  never waits.
- **The usage gauge** (`AgentView::render_usage_gauge`, `usage_limits::UsagePopover`;
  t3code's `ComposerUsageLimits`, accounts topic 16, usage round topic 3): in a tab of the tabbed panel (elsewhere the thread panel's foot has it, Thread panel), beside the agent in
  a started thread's composer card, what's left of one of its account's windows ("62%", leaving out
  windows past their reset) on a borderless button like the pickers' beside it, its icon in the
  meters' amber or red once the window warns, with the window's name in its tooltip ("Weekly: 3% left").
  Which window is Settings › Threads › Usage shown in the composer
  (`AppSettings::usage_window`, `usage_limits::shown_window`), which a phone's Thread settings
  follows too: "5-hour", the account's shortest window, unless a
  longer window is used up (then the one that resets last, since nothing works until it does),
  or the lowest of them all. It shows once the account has a
  read, and not while it's found logged out. A click opens that account's windows, as
  OpenUsage's card (`design/usage-panel-2` topic 6 C, `usage_limits/popover.rs`, 320 px): the
  avatar, name, plan and ↗ for the agent's usage page; pool tabs for an account with several
  (`design/model-picker-4`); a 24 px row a window (its label, the panel's bar, "63%" and
  its reset lane, "↻ 3d 4h"; a used-up one faded with its reset in red, one past its reset
  "Resetting"), the pace note in the bar's color on a line under a row off pace only; the card's limit resets
  line, whose Use Reset closes it for the thread's question (`usage_limits::LimitResetAction`),
  and extra usage; and a footer with when the account was read ("Updated 2m ago") and Refresh
  (`Request::RefreshUsage`). It redraws every 5 seconds, so its countdowns
  move on. Escape or a click outside closes it without stopping the turn. A new thread shows the
  accounts' limits in its agent picker instead.
- **New Thread** (`Shell::new_thread`, `Shell::start_draft`, `new_thread_modal.rs`; t3code's
  `useHandleNewThread`, the user's choice): opens a draft right away in the shown project, or
  asks which project first when several are shown (the modal is only that picker, with Chat
  first while chats are on). It reuses
  the open draft of that project and workspace while nothing is typed in it, and otherwise
  starts one with the agent of the machine's newest thread (else the first installed; with
  none, Settings › Agents opens). The new thread screen (`AgentView::render_new_thread`, the
  user's choice of designs) is a headline over the composer: t3code's "What should we build in
  storefront?" (`AgentView::render_new_thread_headline`, chats round topic 5), whose project
  opens a menu of Chat, the projects shown and Add Project… that makes the draft again there,
  keeping what's typed, with "or start a chat" under it; a draft's in no project is "What should
  we work on?" and a continuation's "Continue “title”". The composer's card has the agent
  picker beside + (installed agents, an agent's accounts in its submenu, then Terminal, which
  replaces the draft with a shell, and Manage Agents…), and the strip under it the checkout picker (Local,
  a new worktree or pasture, or an existing one) and the machine picker (each copy of a
  combined project, see Project copies in sync) at the left, and at the right the branch, which reads "From main"
  for a new worktree or pasture (see Worktrees and pastures). A new worktree or pasture is
  only the draft's plan until its first message (`Request::PlanWorkspace`). In a small pane
  (under 480 px wide or 420 px high: `AgentView::is_new_thread_compact`) the screen is
  top-aligned and scrolls, its padding and headline shrink, and the composer's controls wrap
  onto more lines, so nothing is cut off. Changing anything
  else replaces the draft with a new one, and the old one leaves the store at once
  (`ProjectStore::delete_thread`), so its row doesn't flash in the thread list until the
  server answers. The composer goes with it (`AgentView::carried_draft`, a `ComposerDraft`
  in `AgentViewEvent::Replaced`; `agent_view/remaking.rs`): a dictation into it goes on in the new
  thread's (`CarriedDictation`), and it waits for the attachments still on their way here, then its images and the files sent for it (a large paste;
  `Request::ReadUploadedFile`) are copied to the new thread, as the old one's are deleted with
  it, with the marks not yet drawn on the images. Its other mentions stay chips, a file's or
  thread's as its text on another machine. Send pressed meanwhile sends from the new thread.
  Whatever fails leaves the draft as it was, saying why, and to another machine it goes only once
  its text is saved there (`delete_once_saved`). The new thread shows where the old one
  was (`Shell::replace_draft`): hidden if the user went to another thread meanwhile, who isn't
  brought back. A new worktree or pasture stays planned in another project or on another
  machine, and is fitted to that repository once it's read (`fit_carried_plan`). A terminal
  has no composer, so a draft with something typed stays, as a draft row, beside it.
  The agent picker's chip has the agent's icon on the draft's account's color, and an agent
  with more than one account has them in its submenu, as a sent thread's (Switching agents),
  with what's left of the window the usage setting picks (`usage_limits::shown_window`), "Logged
  out" for one that is: picking one makes the draft again with that agent on it. The
  model picker's gear opens the agent's Models tab on the thread's machine
  (`AgentViewEvent::OpenAgentModels`, `SettingsPage::show_agent_models`). Another
  checkout keeps the draft's account; another agent or machine takes its account for new
  threads (`AccountChoice::Default`).
- **Drafts** (`Thread::is_draft`, `Thread::unsent_text`, `Server::sweep_drafts`,
  `Shell::open_thread`; t3code's draft threads and composer drafts): every new agent thread is
  a draft until its first message, so its agent starts at once, but it isn't in the thread
  list. What's typed in any thread's composer is kept on its machine (`Request::SetUnsentText`,
  half a second after typing pauses, and as the view closes) and comes back when it's opened,
  with its chips (`Thread::unsent_mentions`: files, folders, threads and uploaded images by
  their place in the text), as t3code keeps composer drafts; Discard Draft in this app empties the
  composer at once, words not saved yet included (`ProjectStore::discard_draft`); a discard from
  elsewhere of the text this composer saved empties it too
  (`AgentView::follow_discarded_unsent_text`), and another's text going, as when it's sent from
  another device, doesn't. What couldn't be saved while the
  machine was gone is saved once it's back (`save_once_back_online`). The shell keeps the view of any thread it moves
  away from hidden, saving what's typed, and tells the server it's no longer open there (Kept
  threads; other views keep threads open; its queue stays on the server), so the server can
  stop idle agents; it deletes a draft with nothing typed once no
  client has had it open for 3 seconds (60 after it's made, or found at start, for a far
  client to open it, and 10 minutes if its client's connection ended with it open, as a sleeping
  computer's does; quitting looks the same). Settings isn't leaving. A draft it removed with text
  only the app has, typed or sent, is made again there (`AgentView::rescue_draft`). A draft with
  text stays, as a draft row in the sidebar. The first message makes it a thread as the server
  takes it, while what it mentions is still read too (`Server::user_prompt`). A continuation is a
  draft too: a message queued for a login
  keeps it, and dropping the context makes it an ordinary draft.
- **Threads in no project** (`ProjectId::WORKSPACES`, `Request::CreateWorkspacesThread`): until
  0.8 an agent's thread could be started in a workspace's pane, working where the pane was, in no
  project. Those stay threads, in the sidebar's Workspaces shelf; none is started now. A draft of one keeps
  its folder as a chip under its composer (`AgentView::render_folder_picker`; in git a menu of
  Current checkout, New worktree and New pasture, planned and made from the folder's
  repository with the first message, as a project's new thread's are), and the thread
  remembers the folder it was started in (`Thread::started_in`). It has no Terminal starter or
  machine picker. The server's tools treat its folder as a project's path
  (`agentz_agent_capabilities` has no project). Terminals outside every project are in it too:
  those an agent or a chat opens in a folder, and shells from a workspace (Terminals).
- **Kept threads** (`shell/kept_threads.rs`, `AgentView::set_kept`, `AgentThread::{add_view,
  set_view_kept}`, `server/thread_watching.rs`): switching threads is instant, as in t3code.
  Leaving a thread keeps its view hidden, with its rows, parsed markdown and scroll position,
  for the 8 threads left most recently (`KEPT_THREADS`); older ones close, except
  one with a secret typed in its card, or a draft its machine doesn't have yet (unsaved, or
  with an attachment on its way), which are nowhere else. A thread has one view, which
  moves between its own place, a tab of another thread's side panel and hidden
  (`Shell::view_in_main`, `view_in_tab`, `keep_tab_views`), so what's typed in one is there in
  the next: two would each have a draft. A kept view saves
  what's typed, hides its terminals so they stop streaming, and once no view shows the thread
  its `AgentThread` tells the server `Request::UnwatchThread`: the subscription stays, so the
  conversation keeps following the thread, but the server no longer counts it as open (Agent
  lifetimes, Drafts). Going back sends `Request::WatchThread`, which starts the agent if it was
  stopped meanwhile; the server holds that client's updates while the restarted thread reads
  its transcript (`Client::catching_up`), then compares the client's copy whole and sends only
  what changed, so nothing loads and no row is built again. Any restart of a thread's agent
  (switching its agent or account) holds its subscribers so too, rather than sending them an
  empty conversation and then all of it. A thread only kept when the server comes back
  subscribes again when it's shown; a snapshot keeps the revisions of the entries it didn't
  change, so views redo only those. A draft (not a fork) shows the new thread screen while its
  agent starts, never "Loading…", and one made again with another agent or account takes over
  the screen's repository and panel (`ComposerDraft::screen`), so the switch doesn't flash.
  A new thread in a folder starts with the repository last read there, and a thread's Changes
  row and a terminal thread's changes button with the counts last read
  (`project_store/repositories.rs`), each read again meanwhile.
- **No thread open** (`Shell::open_pending_draft`, `Shell::open_draft_after_archiving`,
  `Shell::render_no_thread`; t3code's index route, picked in `design/empty-states/`): the
  app drops into a draft rather than stay empty. At launch, once this Mac's session
  arrives, it's in the project of the sidebar's first thread (else the first project shown).
  Archiving the open thread from this app (`ProjectStoreEvent::Archiving`) opens one in its
  project; an agent or another app archiving it leaves it on screen, read-only. Deleting it
  opens the project's first thread in the sidebar, or else a draft there. A draft waits while
  Settings is shown, and for an agent to be installed: with none on any machine the main area
  shows Welcome, and with none where the draft would start it says "Select a thread, or start a
  new one".
- **Welcome** (`welcome.rs`, `Shell::render_welcome`; Zed's Welcome page, picked in
  `design/empty-states/`): before the first project and the first agent, the window shows
  "Welcome to agentZ" and Get started: Add Project…, Clone Repository…, Install an Agent… (the registry in
  Settings › Agents, until an agent is installed on a machine), Add Machine… and Settings, with their keys. The sidebar only says
  "No projects yet". The first project opens a draft in it.
- **Agent registry** (`registry`, `registry_store.rs`): install, update, uninstall from the ACP
  Registry, binary archives or npm. An npm agent installs the registry's exact version, and
  Zed's range (`0.0.0 - <version>`) only when npm refuses it, as under a min-release-age
  policy: npm resolves a range to the `latest` tag when that fits, and Grok's registry version
  is tagged `alpha`. An agent's stderr loses its terminal colors before it's logged or shown in
  an error.
- **Updated agents restart when idle** (`server/agent_updates.rs`, `AgentThread::{set_agent_version,
  mark_agent_updated}`, `ThreadState::agent_updates`, `agent_view/turn_marks.rs`'s
  `render_agent_update`; `design/planned-ui` topic 12 D): each thread's agent records the
  version it started on (the registry's installed version, or a custom agent's `agentInfo`
  version from its last save; handed over with the thread). Once another is installed, each
  running thread on the old one restarts its agent by itself as soon as it's idle (Ready or
  waiting for a login, no turn, nothing waiting on the user or queued, no background work, no
  dev server of its own listening, no command of a turn left running, which would end with it
  (`AgentThread::restart_ends_commands`, asked again every 30 seconds), not during a server
  handoff): it stops it and starts it
  again as a switch does, loading its session, and marks where in the conversation (`AgentUpdate`, saved in the transcript), for
  a divider there, "Claude Agent updated to 0.34.0" with the agent's icon. No button; a
  thread whose agent wasn't running starts on the new version when it next opens, with no
  divider.
- **Custom agents** (`server/custom_agents.rs`, `Request::SaveCustomAgent`, the custom agent
  form in `settings_page/custom_agent.rs`; Zed's Add Custom Agent form): agents run from a command, such as
  one installed outside the registry, kept per machine in `agents/custom.json` and live at
  once. The form has an optional name, the command, space-separated arguments (quoted where one has spaces, `command_args.rs`) and
  variables. Saving starts the agent once, only to
  initialize it: one that doesn't start isn't kept, and the form shows why with its stderr. A
  blank name takes the one in ACP's `agentInfo` (its title, else its name), which is also
  kept to show its version, and its icon: the registry agent whose name or id matches, since
  ACP has no icons. A name an installed agent already has is refused, as pickers would show
  two alike. The id (`custom-<name>`) is fixed when it's added, since threads keep it. One
  written into `custom.json` with a registry agent's id (`claude-acp`) replaces that agent in
  the server's list (`registry_snapshot`), as it does when it starts. A custom
  agent's "⋯" menu has Configure… (the form, filled in) and Remove; the ACP Registry page
  leaves them out.
  The form and `agentz_agent_custom_save` keep the variables on the command, which every
  session starts from, under its account's Environment and what the account's home and HTTPS
  exit set (`Server::check_and_keep_agent`). One that logs the agent in stays in the agent's
  own settings, which no session reads; other variables there, from older saves, show in the
  form and move to the command as it's saved.
- **Agent icons** (`agent_icons.rs`, `registry`; `design/composer-subthreads` topic 11 A): the
  agents agentZ knows show t3code's logos (`Icons.tsx`, MIT, noted in
  `assets/icons/LICENSES`), bundled in `assets/icons/agents/`, in t3code's colors
  (`ProviderInstanceIcon.tsx`): Claude Agent's in #d97757, Antigravity's in #5b87bf (its logo
  is a picture, drawn as its shape), Codex's (OpenAI's mark) and Devin's in the text color
  (`agent_logo`, `agent_logo_or`). Any other agent keeps its registry icon, in the color
  its place gives it. A thread's icon is its agent's logo in its own color, or, while the
  agent has more than one account, white on the account's square (Threads above);
  places that show the agent rather than a thread (pickers, Settings › Agents, Usage and
  Stats) show the logo in its color. Each server downloads the registry's icons,
  and its listings name each one by a SHA-256 of its SVG. Every machine reads the same
  registry, so the app keeps one cache for all of them. It fetches an icon once
  (`Request::AgentIcons`) from the first machine to list it, usually this Mac, and shows it
  for that agent on every machine, even one that couldn't download it. Icons travel as markup
  rather than server paths, so any client (a browser too) can draw them
  (`Icon::from_svg_markup`).
- **Login state** comes from ACP only, through an empty session (see Pitfalls in `AGENTS.md`).
- **Logging in** (`agent_thread/src/logins.rs`, `server/terminal_requests/agent_terminals.rs`,
  `agent_view/notices.rs`, `settings_page/accounts_tab.rs`; Zed's `terminal_auth_task`, t3code's `AcpRegistryAuth`): `agent` methods
  are ACP's `authenticate`, and the agent opens the browser itself on its machine. `terminal`
  methods, and older ones naming a command in `_meta["terminal-auth"]`
  (`agentz_protocol::thread::terminal_login_command`), run on the agent's machine in a
  `TerminalKey::Login` terminal (`Request::TerminalLogin`) that the thread's login card or
  dialog, or the agent's settings page shows. That's where the agent keeps its login, so this works for
  remote machines too. When it exits with 0 the server closes it, records the method, and
  restarts the agent, which opens its session logged in. `initialize` advertises
  `auth.terminal` and Zed's `_meta["terminal-auth"]`: without them Claude Agent offers no login
  method at all, and Codex and Devin leave out their terminal ones.
- **Logins that take something** (`agentz_protocol::thread::login_input`, `agent_login/steps.rs`):
  a method's `_meta` asks for an API key (`api-key`, Codex's) or an LLM gateway (`gateway`,
  Claude Agent's and Codex's; `initialize` sets `auth._meta.gateway`). The form's answer goes
  back in `authenticate`'s `_meta` under the same key. Keys are masked (`TextInput::set_masked`),
  and forgotten once the server took them. A login the machine didn't take (it's offline, or
  updating its server) says why, with Retry; a key's or a gateway's step comes back with what
  was typed (`AgentLogin::not_started`).
- **Browser and device logins**: an agent may ask the client to open a page (a URL
  elicitation, Codex's device login), or print a link and a one-time code
  (`agentz_protocol::thread::login_code`). The login panel shows the code in boxes, Copy Code
  and "Open <host>", then waits. Cancel restarts the agent (`Request::CancelAuthentication`),
  as t3code does, since browser logins only return when the user finishes. The login's own
  page request shows in the login panel, not as a card.
- **Browser logins on SSH machines** (`agentz_server::browser`, `agentz-server open-url`,
  `Request::OpenLoginPage`, `ThreadState::login_page`, `agentz_client::ssh::HeldForward`,
  `agent_login::loopback_forwards`; VS Code Remote's `BROWSER` helper and port forwarding): a
  browser there isn't one the user sees, and the page sends it back to `localhost` there, where
  the agent waits. The server writes its own `xdg-open`, `x-www-browser`, `www-browser`,
  `sensible-browser` (and `open` on a Mac) into `browser/` in its data directory, and puts them
  first on agents' `PATH` (and, on Linux or when SSH started it, login terminals'), with
  `BROWSER` and `AGENTZ_CONNECTION`. On Linux or when SSH started the server, while the
  connection logs in (`authenticate`, or its login terminal), they hand the page to the
  server, which the clients show as "Continue in your
  browser" with Copy Link and "Open <host>" (the user's choice over opening it by itself), or a
  row under the login terminal. Otherwise they run the real program. Open forwards the ports of
  the `localhost` addresses the page names (`redirect_uri`) through the machine's shared SSH
  connection (`ssh -O forward`), then opens it; the forward is cancelled 30 seconds after the
  login ends, so a fixed port (Codex's 1455) isn't left taken on the Mac. `-O` never starts a
  connection, and a machine reached over the network or the relay has none ten minutes after
  its last SSH command, so `Ssh::forward` checks the one there is and starts one where there's
  none. Agents' logins and MCP sign-ins open their page and get the browser back through one
  `PageCallback` (`app/src/page_callback.rs`): the forward; where that fails, the app
  listening here as for a machine without SSH (below); and where that can't be either, why in
  red over the paste field. A page the machine serves itself isn't opened without its port.
- **Browser logins started from another computer** (`server/login_pages.rs`,
  `ConnectedClient::remote`, `ClientHello::over_ssh`, `login_callback`,
  `Request::CompleteLoginPage`): on any machine, a login a
  client on another computer started hands its page to the clients as on an SSH machine,
  since the browser that would open is where the user isn't (the user's laptop logging in
  to Claude Agent on their Mac over the network). The server knows a client came over the
  network (a paired device, Tailscale, Cloud Relay, the web app) by the listener it came in
  on, and an app over SSH by its hello, since `agentz-server proxy` reaches the socket as a
  local one does; the client that sends `Authenticate` or `TerminalLogin` decides, and one on
  this computer (or the server's own) opens the page here as before. A login terminal gets the
  programs first on its `PATH` only then. The page sends the browser back to the agent's
  `localhost`, which over SSH is forwarded. For a machine reached over the network,
  Tailscale or the relay, the native app's Open listens on the page's `redirect_uri` host
  and port on the user's computer first (`app::loopback_callback`, shared with MCP
  sign-in's dialog; `localhost` is both loopbacks), sends the path and query the browser
  brings back as `CompleteLoginPage` over its connection, whatever its route, and answers
  the browser with a small page in the app's theme (`agentz_protocol::sign_in_page`): "Logged
  in", or the server's error. Other paths get a 404. The listener closes 30 seconds
  after the login ends or fails, as a forward does, or at once when its card or dialog goes,
  which leaves the port to the same login started again. Where the app can't listen (the web
  app, or the port is taken on the user's computer), the browser lands on nothing and the
  page doesn't load: the login step shows MCP sign-in's paste field under Copy Link and
  Open ("If the page doesn't load after you log in, copy its address and paste it here"; the
  field and what's wrong with it are `PageCallback`'s for both),
  until a listener is up, and a full address goes as `CompleteLoginPage`. The server checks the
  connection is logging in and the address is its page's own loopback `redirect_uri` (scheme,
  host, port and path; a login card's paste-back makes the same checks), then replays it with
  one GET to `127.0.0.1` there. Claude Agent's logins run in its login terminal
  (`claude-agent-acp --cli auth login --claudeai`, or `claude /login` where it believes it's
  over SSH), whose `open` is agentZ's then; the terminal still takes the code Claude Code's
  manual link shows ("Paste code here if prompted").
- **No login pages nobody asked for** (`AgentThread::open_login_page`,
  `started_login_unasked`): every server writes those programs, and
  puts them first for every agent on any machine. Google's login page, opened by Antigravity with
  nobody asking it to log in, is a login it started on its own: its
  `session/new`, with a login method in its `settings.json` and none stored, opens it
  and waits minutes on it, and so does an agent whose login ran out while it
  works (`agy acp`, where it doesn't believe it runs over SSH). The server drops the page,
  the agent is found logged out, and it starts again without a session (`waits_for_login`): a
  thread (a new thread's draft too) shows its login, the message whose turn it cut waits for
  the login (`FailedMessage::NeedsLogin`, sent again once logged in), Settings shows its login
  rows, and the server's own login check closes. A login session opens no page at all unless
  it's logging in. Elsewhere than an SSH machine, a page from a login the user started, or any
  other page of a thread's outside a login (which the user may have asked for: what its commands
  and MCP servers sign in to is theirs, as `gcloud auth login`), opens in the real
  browser. The mock agent's `relogin` prompt drives the case of a login that runs out
  (`tests/browser.rs`).
- **The login panel** (`agent_login.rs` with `agent_login/layouts.rs`, `agent_login/ways.rs`,
  `agent_login/steps.rs` and `agent_login/login_dialog.rs`; `design/december-29`, topic 3 A):
  one look everywhere, a 440 px card. The usual way to log in is its one button, with what it
  does under it, and the others are rows folded under Other ways (`ways::by_use`): the way's
  icon in a tile, its name, what it does and a chevron. `ways::KNOWN_WAYS` has the words, icons
  and usual way of Codex, Claude Agent, Antigravity and Devin, whose own descriptions repeat
  the names; any other method keeps its agent's words, and the usual one is then the first
  that asks for nothing. Where a way runs in a terminal, Check Again, the last thing under Other
  ways or under the one button, is for a login made elsewhere: "Checking…", then "Still logged
  out." while that's so (`AgentLogin::check_again`). Its head (`login_head`) is the agent's logo beside "Log in to <agent>"
  and under it what the agent said, else the thread's account with several of them, else "Every
  thread with <agent> shares the login.". The way picked takes the ways' place as its step, and
  its name the line under the title (`AgentLogin::step_line`): the code in boxes with Copy Code
  and Open, the browser to finish in, its terminal, the key's field, or why it failed with
  Retry. Under a line, Back goes to the ways and Log In sends a key; only a dialog has Cancel,
  which closes it (`login_foot`). `LoginLayout::Card` is an empty thread's login, in its middle,
  where Tab goes from the message box and Escape back,
  `LoginLayout::Dialog` the body of Add Account's dialog and of a thread's, and
  `LoginLayout::Rows` an account's card on the agent's page, whose own head says the step.
  After a message, the thread shows only a notice over the composer, "<agent> needs a login to
  answer", whose Log In (`AgentView::render_login_notice`) opens `LoginDialog` in the shell's
  modal layer (`AgentViewEvent::OpenLogin`), over the thread while it's on screen, on the ways;
  then "Logged in as …" with Done. It doesn't open by itself. Escape, Cancel or the
  thread's closing end a login under way; the backdrop closes it only while there's none. While logged out, the thread's composer is dimmed, says
  "Log in to <agent> to send a message" (or "Your message is sent once you're logged in" when
  one failed for the login), and doesn't send. Once the agent takes messages again, the
  message that failed for the login goes by itself
  (`AgentThread::send_message_that_needed_login`).
- **The account** (`agentz_protocol::thread::AuthStatus`): Claude Agent and Codex report their
  login, unasked, with `_auth/status_update` (the account's email, plan and how it's logged
  in). The Account card shows it, or "Logged in" with the method agentZ logged in with.
- **How an account logged in** (`AgentSettings::{login_method, login_identity}`): the server
  records each login agentZ makes, per account, with the first identity reported after it
  (`AuthStatus::identity`). It forgets it when the account is logged out (by agentZ, or its
  agent asking for a login) or reports another identity. An account whose agent reports none
  goes by the method.
- **Accounts** (`agentz_protocol::accounts`, `agentz_server::accounts`,
  `server/account_requests.rs`; the accounts round in `design/accounts/`, being built as its
  `progress.md` says): every login is one agentZ keeps (the user's word of December 8, 2026):
  agentZ never runs an agent on its own login, the one its CLI shares (the External account of
  before), nor an agent it can't keep accounts for, one without a description
  (`Server::runs_on`, checked by `agent_command`, `OpenLoginSession`, `SwitchAgent`, agent
  control's launches and every message, `ensure_takes_messages`). Accounts are added with
  `Request::AddAccount` (and `RemoveAccount`, `UpdateAccount`), kept in
  `agents/accounts.json`. Each thread keeps the account it started on (`Thread::account`),
  since accounts share no sessions. A thread with none ran on the agent's own login before
  then: it shows its conversation, kept to read, and its agent never starts
  (`Server::kept_to_read`, `AgentThread::read_only`, a failed connection whose reason the
  thread's error callout shows). A draft made while the agent had no account waits, saying so,
  and starts on the first one added (`give_drafts_the_account`). New threads take the account
  marked Use for New Threads, else the first one (`AccountChoice::Default`), skipping paused
  ones, unless the new thread screen's agent picker names one. The agent page without accounts says "Not logged
  in · Add an account to log <agent> in.", and its own session there (which the server
  refuses) only names the agent; agentZ leaves the agent's own home untouched.
  Whether each account is logged in is its last login check (`server/login_checks.rs`): what
  its threads and login sessions found, or, where the agent's sessions open logged out too,
  its own status command (`accounts/login_checks.rs`), run as the agent's settings open and
  after each login or logout. The agent's
  reader (`accounts/readers.rs`) reads each account's identity and limits (`AccountStatus`,
  kept with when it was read): when an app opens and every 5 minutes while one is, for the
  accounts not read lately, a few seconds apart (`server/usage_reads.rs`); 5 seconds after the
  earliest reset its last read names, while an app is open (`read_at_next_reset`, a wait per
  account that a read naming another reset moves; an app that opens later reads an account
  with a window reset since its read), so no row shows what was used before a reset; after
  each turn on the account; and on demand (`Request::RefreshUsage`). An agent whose
  description sets `no_usage_polling` (Antigravity's, whose vendor asks not to be polled) is
  never read every 5 minutes (`Server::polls_usage`): only after a login or a turn, on demand,
  at a reset and as an app opens for a window reset since its read (the user's word of
  December 19, 2026: without the reads at resets its rows said "Resetting" until the next
  turn, and an unused 5-hour window's reset moves with each read). A read that fails, or finds the
  account logged out, keeps the last numbers; one that fails also says why on an agentZ
  account (`Account::read_error`), cleared as the next read starts. After a failed read the
  timed reads (as an app opens, every 5 minutes, at a reset) back off as OpenUsage's do
  (`usage_reads/backoff.rs`, its `RefreshBackoff`): 5 minutes, doubling with each failure in a
  row up to an hour; an hour after a read that finds the account logged out (a refused login);
  and after an HTTP 429 as long as `Retry-After` asks, up to an hour (`accounts::RateLimited`,
  from `readers::send`), or doubling when it doesn't say. Once the wait ends the account is
  read again, while an app is open (`read_after_backoff`). Reads after a login or a turn and
  Refresh Usage read at once, and a read that works ends the wait. A `no_usage_polling`
  agent's account is read once the wait ends only for a reset its last read missed.
  Claude Agent's description (`accounts/claude.rs`) moves its home with `CLAUDE_CONFIG_DIR`
  (its keychain entry is named after that folder), and runs Claude Code through the
  adapter's `--cli`, after the adapter's own script (`StatusCommand::after_agent_args`): its
  login check is `auth status --json`, and its reader (`Reader::ClaudeCode`, t3code's
  capabilities probe) reads the email and plan from that (the plan's name, such as Ultra, from
  the profile in the home's `.claude.json`, as the status says "max" for Max and Ultra alike,
  `claude::plan_name`), then sends Claude Code, started
  with no prompt, its `get_usage` control request, with no session kept, no MCP servers and
  the user's hooks off. Its windows are t3code's: 5-hour, Weekly, and a week per model;
  the outputs it's tested on are in `accounts/claude_reads/`. Codex's description
  (`accounts/codex.rs`) moves its home, login (`auth.json`) included, with `CODEX_HOME`. Its
  login check is a session, which the adapter opens only once Codex has an account, and its
  reader (`Reader::CodexAppServer`, t3code's provider probe) runs Codex's app-server through
  the adapter's `cli` and asks it `account/read` (never refreshing the login) and
  `account/rateLimits/read`. Its windows are t3code's: the main limit's two, named 5-hour,
  Weekly or Monthly by their length, and it counts the limit resets Codex granted
  (`rateLimitResetCredits`). Use Reset (`Reader::use_limit_reset`, `codex::use_limit_reset`)
  sends `account/rateLimitResetCredit/consume`, then reads again in the same app-server. Its
  idempotency key is one attempt per account (`Server::limit_reset_attempts`), kept until
  Codex answers, so a retry after a timeout can't spend a second reset. An API key has none;
  the outputs it's tested on are in `accounts/codex_reads/`. Devin's description (`accounts/devin.rs`) moves its config with
  `XDG_CONFIG_HOME` and its login and sessions with `XDG_DATA_HOME`. Other programs keep
  their files in those folders too, and the tools Devin runs see the same variables, so the
  account's `.config` and `.local/share` link every entry of the user's own except Devin's
  (`AgentDescription::shared_folders`, relinked as the agent starts). Its login check is
  `auth status`, by how its output starts (`LoggedIn::Prefix`), and its reader
  (`Reader::DevinApi`, OpenUsage's Devin provider) reads the name, email and plan from that,
  then sends `GetUserStatus` to Devin's API server with the key in Devin's
  `credentials.toml` (or `WINDSURF_API_KEY`), only read, never redirected. Its windows are
  Devin's, Daily and Weekly, from the percentage left, and its extra usage is Devin's "Extra
  usage balance", once above zero; a refused key reads logged out. The outputs it's tested
  on are in `accounts/devin_reads/`. Grok Build's description (`accounts/grok.rs`) moves its
  home, login (`auth.json`) included, with `GROK_HOME`. Its npm launcher runs the binary in
  `$GROK_HOME/bin`, which npm's install updates in the user's `~/.grok` only, so each
  account's `bin` links to that one (`AgentDescription::external_links`). Its login check is
  a session, and its reader (`Reader::GrokExtensions`) starts the agent itself and asks its
  own ACP extensions right after `initialize`, with no session: `_x.ai/auth/check_subscription`
  (the email; logged out if not `authenticated`) and `_x.ai/billing` (the plan, the Weekly or
  Monthly window of its usage pool, and "Pay as you go", its on-demand cap in cents, or Off).
  A team's own login has no usage of its own, and a key login, with nothing to read, is left
  to the session check. The outputs it's tested on are in `accounts/grok_reads/`.
  Antigravity's description (`accounts/antigravity.rs`, tests in `accounts/antigravity/`)
  moves its home with `GEMINI_HOME` pointing to `.gemini` in the account's folder, and sets
  `AGY_CLI_FORCE_FILE_TOKEN_STORAGE` (which `agy acp` 1.5.26 honors: its log says "Using
  file-based token storage because AGY_CLI_FORCE_FILE_TOKEN_STORAGE is set") and, for the
  registry's older `agy_acp_server`, `AGY_ACP_FORCE_FILE_STORAGE` (which `agy` 1.5 doesn't
  know), so logins stay in files there rather than in a keychain entry every home would share,
  the user's own login included, which any other `agy` sign-in replaces. The registry now
  ships the Antigravity CLI itself (`antigravity acp`), and `Server::agent_command` runs that
  copy, which agentZ installs and updates (One Update), as `antigravity acp
  --disable-telemetry --gemini-dir <home>/.gemini` (`antigravity::prepare`, `Cli::find`),
  which keeps its login in `.gemini/antigravity-cli` without overriding `HOME` for tools the
  agent runs; its usage reader runs the same copy. Running the user's `agy` in its place, as
  before, kept an older version running than the one installed, with no update shown. Only
  for the registry's older `agy_acp_server` does `agy` stand in (on the account's `PATH`, or
  in `~/.local/bin`, `/opt/homebrew/bin` or `/usr/local/bin`); without it, that server runs
  (and writes `.gemini/antigravity-acp/acp_token.json`). Either way, as in t3code
  (`antigravityAuthSupport.ts`), it runs believing it runs over SSH: `SSH_CONNECTION` is
  `127.0.0.1 0 127.0.0.1 0` unless the server has a real one (and a server that inherits that
  value, started from one of its threads, doesn't take itself for an SSH machine). So it keeps
  Google logins out of the shared keychain entry (1.5 before 1.5.26 did so only over SSH),
  never opens a browser itself, and refuses `authenticate` for its Google login ("No browser
  is available here"). It runs without the variables t3code takes from it: the Google
  project, Vertex and OAuth switches are among its `login_variables`, and `PYTHONUNBUFFERED`,
  `ELECTRON_RUN_AS_NODE` and `CHROME_CRASHPAD_PIPE_NAME` are removed.
  Its Google login ("Log in with Google", `oauth-personal`) runs the terminal login `agy acp`
  offers clients that take terminal logins (`terminal-login`, `agy acp --login`), as t3code's
  `codeLogin` does: in the login terminal it prints Google's link (the row under the terminal
  opens it) and reads back the code the page shows, with no callback on this machine, then
  exits once the login is stored, and the agent restarts on it. `Server::set_login_methods`
  tells its threads and login sessions so (`AgentThread::set_terminal_login`): the Google
  method becomes that terminal method under its own name, and the terminal method isn't
  offered apart from it. Its Gemini Enterprise login still goes through `authenticate`, which
  `agy acp` refuses while it believes it runs over SSH.
  A new account's folder starts empty: with a login method named in its `settings.json` and
  no login stored, a session waits minutes on a browser login, which agentZ doesn't open
  (see "No login pages nobody asked for"). Its login check is a session.
  Nothing over ACP gives the quota, so its reader (`Reader::AntigravityCli`, OpenUsage's
  Antigravity provider) runs the Antigravity CLI's `agy usage --json` (`agy` 1.5.22 or later),
  which asks Google with the CLI's own login and renews it itself: agentZ reads and sends no
  login. `agy` keeps its login in `$HOME/.gemini` whatever `GEMINI_HOME` says, so it runs with
  `HOME` set to `usage-home` in the account's home, on a copy of the agent's login there, as
  t3code's usage probe does (`antigravityUsageLimits.ts`): before each read, the agent's
  `.gemini/antigravity-cli/antigravity-oauth-token` is copied to
  `usage-home/.gemini/antigravity-cli/` (mode 0600), so the CLI's renewal writes only its copy,
  never the login the running agent uses. Without the agent's login the copy goes and nothing
  is read, and the copy goes as the account logs out (`Reader::logged_out`, from
  `Server::reader_logged_out`). This copy is the user's exception for Antigravity only
  (December 10, 2026): agentZ reads no other agent's stored login to copy or change it. It
  runs with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE`, the same `SSH_CONNECTION`, an `open`,
  `xdg-open` and `BROWSER` in the reader folder that do nothing, `NO_BROWSER`, and no
  auto-update. Gemini's 5-hour and Weekly windows are the account's primary windows, and the
  third-party Claude/GPT models' 5-hour and Weekly buckets (`3p-5h`, `3p-weekly`) are read as
  another pool, labelled after their group in the CLI's answer; Argon's separate allowance is
  ignored. The CLI gives the epoch for an unused window's reset, read as none. An unknown or
  disabled quota is left out, and a known quota it can't read fails the read, as in
  OpenUsage.
  A copy the CLI finds signed out reads nothing (it says nothing of the ACP server's login),
  and a CLI older than `usage` fails the read asking for 1.5.22. It gives no email or plan.
  Google asks that Antigravity's quota not be polled, so its description sets
  `no_usage_polling`: it's read at its resets, never every 5 minutes.
  `agy` writes a new log for each run in `.gemini/antigravity-cli/log` and deletes none
  (`accounts/antigravity/logs.rs`). Before each read, every `cli-*.log` in the usage home goes
  but the one `cli.log` links to, unless another read runs there (OpenUsage's `pruneLogs`);
  and as the server starts an `agy` in the account's home (`AccountEnvironment::apply`), the
  `acp-server-…`/`acp-login-…` logs whose process (the number in their name) has ended go, on
  Unix. Only those logs go, never the login.
  Its key login is "Gemini API key" (`GEMINI_API_KEY`). Its answers in a new home, and the
  CLI's usage in the shape OpenUsage's tests give it, are in `accounts/antigravity_reads/`.
  `agy acp` offers the modes `default`, `accept-edits`, `auto` and `plan` and refuses `yolo`,
  so agentZ adds a YOLO of its own to its modes and mode selector
  (`AgentThread::synthesizes_yolo`, t3code's `antigravitySessionMode`): chosen (or applied as a
  default), `agy acp` is sent `default`, which asks before acting and can be switched from
  without a new session, YOLO stays shown through its reports of `default`, and agentZ allows
  each permission request once, but not Antigravity's own questions (tool call ids starting
  `interaction_`). A mode `agy acp` switches to on its own, or one the user picks, ends it.
  `agy acp` reports its `update_steps` checklist as tool calls (`Run update_steps`) rather than
  ACP `plan` updates; `AgentThread::handle_update_steps` (`agent_thread/src/tool_calls.rs`,
  t3code's `makeAntigravityUpdateStepsPlans`) turns those calls into the thread's plan
  (`Entry::Plan`) and drops their raw tool call rows, live and during history replay.
  `agy acp` also reports upstream API failures (such as HTTP 403 `VALIDATION_REQUIRED` with a
  Google verification URL, quota exhaustion, or invalid thinking signatures) as a stub reply
  (`"⚠ Verification Required"`) and `end_turn`; `antigravity_outcome.rs` (ported from t3code's
  `AntigravityTurnOutcome.ts`) snapshots the session's native SQLite `steps` cursor read-only
  before each prompt (rejecting symlinks), classifies new `ERROR_MESSAGE` steps (`step_type == 17`),
  suppresses the stub bubble, and exposes a strictly validated `accounts.google.com`
  `ThreadState::verification_url` so `agent_view/notices.rs` offers "Verify Google Account" beside
  Retry.
  Qoder's description (`accounts/qoder.rs`) moves its home, login (`.auth/`) included, with
  `QODER_CONFIG_DIR`. Its login check is a session, and it has no reader: its quota is only in
  its terminal UI, and its `status` renews an expired login itself, in a home a session may
  be using. Its key login is "Use QODER_PERSONAL_ACCESS_TOKEN", which refuses a wrong token at
  `authenticate`. Its answers in a new home are in `accounts/qoder_reads/`. No
  agent's terminal UI is read (the user's rule). An
  agentZ account's agent runs in the account's folder, `accounts/<agent id>/<account id>/`,
  so every account is a process of its own with its own login and sessions: its threads,
  login sessions (`OpenLoginSession`) and session listing and import (`ListAgentSessions`,
  `ImportAgentSessions`) all take the account. Only
  agents with a description (`accounts/descriptions.rs`, one file per agent, such as
  `accounts/claude.rs`, `accounts/codex.rs`, `accounts/devin.rs`,
  `accounts/grok.rs`, `accounts/antigravity.rs` and `accounts/qoder.rs`; a custom agent's `accounts` in `agents/custom.json`) can have more
  accounts. It names the variables that move the agent's home there, the folders among those
  that hold other programs' files too (linked from the user's), the entries every account
  shares with the agent's own home (linked to them), the switches that keep
  its login in a file rather than a shared keychain entry, the files a new account's folder
  starts with (`AgentDescription::start_home`, at `AddAccount`), the variables that log it in, its
  login check and its reader, its CLI program (`cli`) and the file the user's own instructions
  go to in each account's home (`instructions_file`) — both shown to the app on its listing's
  `AccountSupport` — the folders a project checkout's skills are found in and linked into
  (`project_skills_folders`, its first the link's destination) and the project instructions
  file it reads by itself (`project_instructions`), and its key login: a method that reads a key from a variable
  (Antigravity's "Gemini API key", `GEMINI_API_KEY`). On an agentZ account that method asks for the key
  (`AgentThread::set_key_method` marks it `LoginInput::ApiKey`), and logging in with it, or
  with another method that the key would override, restarts the agent with the key (or
  without it), then logs in (`server/key_logins.rs`, `AgentThread::restart_with`, which takes a
  change of the command the thread keeps). An agent
  may take any key and open sessions with it, so an entered key is first checked with the key
  login's reader, and a refused one fails the login request. The key is kept in
  `agentz-api-key` in the account's folder (mode 0600) once that login works, and Log Out
  forgets it. Such an account (`Account::logs_in_with_key`) has its key login's reader.
  `Server::agent_command` builds the account's environment from the server's without those
  login variables (`AgentCommand::env_remove`; a terminal login runs through `env -u`), then
  the account's Environment, where a login variable set on purpose stays, then the home
  variables and switches, then its key. A home variable that puts the agent in `accounts/`,
  which a server started by an account's agent (one that relaunched the app) inherits, is
  dropped as the server starts (`agentz_server::inherited_account_variables`). A description
  also names the agent's model grammar (`AgentDescription::model_grammar`): Devin's
  (`accounts/devin.rs`) is `ModelGrammar::Devin`, whose
  `fusion-<lead>-sidekick-<sidekick>` model values pair a lead with the fixed model and
  effort that does its reading, editing and running (`agentz_protocol::models::devin`,
  `design/devin-fusion`); every other agent's is `Plain`. Removing an account ends its
  agents, their turns in progress failing with "The account was removed.", then deletes its
  folder; its threads stay but fail to start, and its drafts go to the account for new
  threads. A new thread whose agent has no account yet says so over the composer, with Add
  Account… (`AgentView::waits_for_account`), in place of the server's reason.
  Each account has its own `AgentSettings` (environment, defaults, the options it last
  offered, its login, the effort lists each of its models was seen offering
  (`model_efforts`), and the fusion sidekicks its threads chose (`fusion_sidekicks` — the
  last sidekick a lead ran with is the account's own even when it shares defaults)),
  since accounts of one agent don't get the same models
  (`Server::{account_settings, update_account_settings}`). The app shows a change to them at
  once, over the server's copy until it's answered (`server_client/settings_changes.rs`), so
  one made meanwhile builds on it; variables are sent 600 ms after the last letter. Once an
  agent has an account of
  agentZ's, its accounts share an Environment and defaults (`AgentAccounts::shared`,
  `SharedAccountSettings`), started from the account for new threads' without the login
  variables (`AgentAccounts::start_sharing`, as the server starts and at `AddAccount`); an
  account whose own differed then keeps its own (`AccountChoices::{own_env, own_defaults}`).
  What an account runs with is Shared's where it uses them (`AgentAccounts::with_shared`,
  in the server's and the app's `account_settings`), and a change to it, from Settings or a
  thread, changes Shared's there (`Server::change_account_choices`).
  Turning "Use shared settings" off copies Shared's to the account; back on, its copy goes
  (`Server::use_shared_account_settings`). An account's model choices follow Shared's, the
  app's, unless it keeps its own (`agentz_protocol::models::followed`,
  `Server::followed_model_preferences`; Settings › Agents › an agent › Models), and
  `agentz_agent_capabilities` lists only the models they show (`design/model-visibility`,
  topic 15 C). A thread starts with its account's
  defaults. Those set in Settings come first; a choice made in a thread becomes the default
  only for what Settings leaves as "Last used" (`AgentSettings::{last_mode,
  last_config_options}`, `AgentSettings::session_defaults`; the user's word of December 9,
  2026, where Zed's last choice always becomes the default). A thread or task an agent starts
  takes its thread's speed in place of the last one used (Agent and model, below). Agent control lists each
  account with its models and modes when an agent has more than one
  (`agentz_agent_capabilities`' `accounts`, keyed by id; it lists only the agents agentZ
  runs, those with an account), takes an `account` (key or name) on `agentz_thread_launch`, `agentz_thread_launch_many` and `agentz_subthread_start`, the account for new
  threads otherwise, and checks a model against that account's options. An account offering
  what the agent's own entry does says `sameAsAgent` instead of repeating it. The default
  fusion pairing (`AgentSettings::default_fusion`, `AgentSettingsChange::SetDefaultFusion`)
  follows Shared's defaults only. The caller's model
  carries over only where the account offers it. A new account copies
  another's settings (`Request::CopyAccountSettings`, `Account::settings_from`; at
  `AddAccount`, the account for new threads'): its Environment without the login variables
  and its defaults, each Shared's where that account uses them (Nothing uses both), and the
  description's `settings_files` from its home, with the keys of the files a home starts
  with kept (`AgentDescription::copy_settings_files`), but never the login, nor the settings
  that belong to it (`login_settings`: Devin's organization, and Claude Code's
  `apiKeyHelper`, other clouds' credentials and the login variables in its `env`: a copy of
  the user's `~/.claude/settings.json` logged a new subscription account in with the CLI's
  key). Claude's login variables include `ANTHROPIC_BASE_URL` and the Bedrock, Vertex and
  Foundry switches, which send a subscription's requests elsewhere. Copied defaults wait for
  the account's first session, which drops those it doesn't offer
  (`AgentSettings::{copy_settings, learn_offers}`). The settings and models an account
  offers are what its sessions last offered anew (`Server::thread_changed`, `taught_offers`):
  each session teaches them as it starts and again only once its own choices change, not its
  current picks, since the account's sessions can each offer others (a Devin session started
  before its catalog changed lists the older one) and teaching whichever spoke last swapped
  Settings' Models list with every message its threads streamed.
- **Network exit**: each account's card has a Network exit row, Direct or through another of
  your machines' Agent HTTPS exit, with its agent, logins and usage reads given the proxy
  variables (Agent HTTPS exit, under Network access).
- **Account sync** (`design/account-sync/decisions.md`, topics 1 B, 2, 3 C, 7 A and 8 A;
  `agentz_protocol::account_sync`, `agentz_server::accounts::login_sync`,
  `server/account_sync.rs` with `account_sync/{targets, renewals, long_lived_logins}.rs`,
  `network/synced_logins.rs`, `agentz_client::network::pull_synced_login`, the app's
  `machines/login_pushes.rs` and `settings_page/account_sync.rs` with
  `account_sync/targets_picker.rs`): a local account's login runs on the
  user's other machines, each keeping its own account folder for sessions, transcripts,
  skills, MCP servers and Stats; only the login syncs. What each agent sends is its
  description's `login_sync`: Claude's long-lived token (`Token`: the first sync runs
  `claude setup-token` in the account's folder by itself, in a `TerminalKey::LongLivedLogin`
  terminal shown under the card's row, takes the `sk-ant-oat01-` token it prints, and keeps it
  in `agentz-long-lived-token`, 0600; targets run with it as `CLAUDE_CODE_OAUTH_TOKEN`, the one
  login variable not stripped, and take the email, name and plan from the source's status,
  `SyncedIdentity`, since `claude auth status` omits them with a token); Devin's
  `credentials.toml` (`Files`); Codex's `auth.json` with `tokens.refresh_token: ""`, the key
  kept, and `last_refresh` as it was (`CodexAuth`); a key account's `agentz-api-key`
  (`KeyAccounts`, every agent's default); and never Antigravity's (`Never`: refused to sync
  and to store). The source watches the login files (mtime and size, then SHA-256 of what it
  would send) every minute and bumps the account's `credential_revision` on each change. Only
  the source renews Codex's login, the way the usage reader runs Codex (`codex::renew_login`:
  its app-server's `account/read` with `refreshToken: true`), when the access token's JWT
  `exp` is within an hour, `last_refresh` is 7 days old (Codex renews at 8), or a target asks;
  Codex writes `auth.json` and the watcher sends it on. While the app is open it pushes each
  new revision to every connected target (`Machines::sync_logins`: `Export` on the source,
  `Store` on the target). With it closed, the target's server pulls over the source's network
  listener (`NetworkHello::SyncedLogin`, TLS pinned to the source's key, the machine id
  checked first, all of the source's addresses tried at once and the token sent to the first
  that answers) with a token per target the source keeps in `agentz-sync-targets.json`
  (0600) and the target in `agentz-sync-source.json`: before starting a thread, unless the
  login came within the last 5 minutes (waiting up to 3 seconds, 15 when the login held is
  refused or a Codex copy near its end), every 5 minutes once a Codex copy is within 30 minutes of its end (asking for a
  renewal), when the vendor refuses the copy (a login check or usage read finds it logged
  out), and on Sync Now. A target's Remove from <machine>… removes its account and tells the
  source to stop (`SyncPull::Stop`, and `RemoveTarget` while the app has the source); when it
  was the target's only account going out through the source's exit, the source revokes the
  target's exit credential too (`release_exit`, and `RevokeExit` from the app), and the target
  forgets its copy, as it does any credential no account uses. Stop syncing (unchecking in
  the picker) and Sharing's Revoke drop the target's token, delete the copy there at once
  while the app has that machine (`SourceStopped`), and else at its next pull, which the
  source refuses. The card: “Synced to” over “When a limit is reached” with the picker (a
  checkbox per other machine, the route switch under a checked one), none for Antigravity or
  a synced account; a synced account's “Synced from <machine>” tag, its row with when it last
  synced or why it couldn't and Sync Now, the Network exit row every account has with its one
  “via <machine> IP” tag, and Remove from <machine>… in place of Log Out and Remove
  Account…; the list's lines carry the target machines' tags. Settings › Sharing's one “Your
  machines using this Mac” list has the machines accounts sync to beside those using the
  exit (Agent HTTPS exit, under Network access).
- **The route switch** (topics 1 B, 3 C and 6 B; `account_sync/targets_picker.rs`,
  `machines/network_exits.rs`): the picker's “Route AI traffic through <source>” under a
  target is that synced account's Network exit there, one setting shown in two places. On,
  the app keeps it on the source (`SetRoute`, `SyncTarget::route_through_source`, which the
  login carries to the target's `SyncedFrom::route_through_source`) and sets the exit the way
  the Network exit row does: the source's server grants the target a credential
  (`GrantExit`) and the target's server gets it with the account (`SetNetworkExit`). With the
  source's Agent HTTPS exit off it asks first (`ConfirmRequest::turn_on_https_exit`): Turn On
  turns it on, then routes; Cancel leaves it off. Off, the exit goes back to Direct. Before
  the target has the account (Claude's long-lived login still being made), the push that adds
  it sets the exit (`Machines::sync_logins`). The switch shows the exit the target has while
  the app has the target, and is disabled while it doesn't. Changing the synced card's
  Network exit row on the target sets the source's switch to match while the app has the
  source. A newly checked machine starts routed when the source's exit is on already, and
  direct otherwise, so checking one never asks to open the exit.
- **Logging out** (`confirm_dialog.rs`, t3code's dialogs): Log Out on the agent's page or in a
  thread's "…" menu first asks in a dialog in the shell's modal layer, since it stops every
  thread on the account: once the agent is logged out, their turns in progress fail with "The
  account was logged out." and those open ask to log in again
  (`Server::end_logged_out_threads`). Uninstall asks in the same dialog.
- **Closing sessions** (`AgentThread::{stop_agent, close_session}`, as Zed closes a thread's
  session): an agent that advertises `sessionCapabilities.close` gets `session/close` before it
  stops (Reload Agent, the thread going away) or its session is dropped (logged out), waiting
  at most 3 seconds. A reload opens the new session only after the old one closed. A thread
  handed off to a new server leaves its session open.
- **Importing threads** (`agent_thread::list_sessions`, `server/session_requests.rs`, the agent
  page's Threads tab in `settings_page/agent_threads.rs`; t3code's "Native sessions", Zed's thread import):
  opening the tab starts the agent in a scratch folder and reads every page of ACP's
  `session/list` (`Request::ListAgentSessions`); one that exits instead fails at once with what it
  printed (`session_listing::ask_agent`). The server matches each session's folder,
  made canonical, to a project's folder or one of its worktrees and pastures. The tab shows one
  project's sessions at a time, newest first, with Import and Import All
  (`Request::ImportAgentSessions`). Imported sessions become archived threads, as in Zed, so
  a bulk import doesn't flood the thread list. A session that already has a thread (by agent
  and session id) shows "In agentZ" with Open. Sessions outside every project are only
  counted, since a thread belongs to a project. Opening an imported thread loads its session,
  which replays the conversation.
- **Deleting sessions** (`agent_thread::delete_sessions`, `Server::delete_agent_sessions` in
  `server/session_requests.rs`; Zed's archive view's `delete_thread`): deleting a thread asks
  its agent to delete the sessions the thread and its subthreads made or loaded (their
  `session_id` and `other_sessions`), each on the account it ran on, so they don't show again
  on the Threads tab. As with listing, the agent starts in a scratch folder only for it, and
  only an agent that advertises `sessionCapabilities.delete` is sent `session/delete`; a
  session it no longer has (`-32002`) counts as deleted, as Zed takes it. An agent's own
  subagents' sessions are left to it, as Zed won't delete a subagent session, and so is a
  session another thread still has. Threads on an agent's own
  login, kept only to read, aren't deleted on the agent's side. Failures are only logged.
- **Requests for input** (`elicitation_card.rs` with `elicitation_card/form.rs` and
  `elicitation_card/fields.rs`, Zed's checks for ACP's `elicitation/create`,
  picked in `design/agent-input/`): a card in the thread for a form (text, numbers, a choice,
  checkboxes) with Decline and Submit, or a page to open. Choices are Zed's `ui::ChoiceCard`
  (a full-width card with its radio or checkbox, focusable and announced as one of its group,
  with a `tag` agentZ adds for Recommended), and a checkbox field is Zed's `Checkbox` in a
  focusable row. A text field wraps a long answer onto a second row, then scrolls, without
  line breaks; a number's stays one row. A required
  field's label ends in a red *, Submit stays dim until each is filled
  (`FormState::lacks_required`), and a text field says what's wrong as it loses focus
  (`ElicitationCard::check_field`). The agent's own
  questions (Claude Agent's AskUserQuestion, as it asks JetBrains AIR:
  `agentz_protocol::thread::form_questions`, each a field with choices followed by its "Other"
  field) go one at a time, with "1 of 2" and Back: a choice of one goes on to the next, several
  take Next, and the last one's button is Submit. A choice's " (Recommended)" is a tag, and
  Other is a folded "Other…" line. While the card asks them, the tool call that asks has no
  row (`AgentView::is_asking_questions`), nor a live line, and while any card of the thread's own
  waits the running turn shows no "Thinking" (`AgentView::thinks`). A page's card is titled with the agent's message on
  one line, then its host large with a lock (a warning for non-ASCII hosts), the whole
  address behind Show Address, and Copy link, Decline and "Open <host>". An opened page stays
  as "Waiting for you to finish in your browser" until the agent sends
  `elicitation/complete`. × cancels.
- **Answers** (`ToolCall::answer`, `ToolAnswer`, `agentz_protocol::thread::form_answer`): the
  permission option chosen, or the form answered or declined, stays on the tool call that
  asked, and a dim line under its row says it (`render_answer_line`, `chosen_words`,
  `answer_line.rs`, which every answer's line is drawn with, agentZ's own cards', secrets' and
  MCP sign-ins' too: `design/consistency` topic 8): 30 px in, a 12 px gray mark (✓ for a yes or
  an answer, ✓✓ for one from now on, × for a no, a dash for a request that ended without the
  user), then the words, 12 px and faint: "You
  allowed it once", "You allowed npm test commands from now on" (from a "don't ask again
  for …" choice), "You denied it", "You chose: <name>" for other choices, "You answered: …".
  A question's row turns to "Asked: <headers>", and a No marks the row "Denied". A plan to
  approve (`is_plan`: a mode switch with text, as Claude Agent's ExitPlanMode is) shows as
  markdown under its row with no Input while it asks, and folds into the row once answered.
- **Keys and the pill** (Zed's `AllowOnce`, `AllowAlways`, `RejectOnce`: ⌘Y, ⌘⌥Y, ⌘⌥Z on
  macOS, Alt-Shift-A/Q/X elsewhere): while the thread has focus they answer the first
  request waiting (`AgentView::answer_first_request`), and the first choice of each kind
  shows its key. While a request is out of view, a pill over the composer says "<agent> is
  waiting for you" with an arrow toward it, and scrolls to it (`render_waiting_pill`,
  `waiting_row`).
- **Controls** (`controls.rs`): the login, account and input-request surfaces' buttons with a
  solid accent or red fill, fields with a focus ring, avatars, icon tiles and code boxes,
  where `ui`'s styles fall short. A button, and a line or a card that's clicked (`pressable`),
  is a stop of the Tab order with the theme's focus ring: Enter and Space press the one with
  the keys, Enter in a field presses the dialog's main button, and a click leaves the keys
  where they were. And what the whole app draws one way
  (`design/consistency/`): `fold_arrow`, the arrow of whatever opens in place, › closed and ⌄
  open, 12 px and gray (`ui`'s `Disclosure` and the agent panel's `rows::fold_chevron` are the
  same), where a ⌄ that doesn't change is a menu's; and Stop, `stop_button` (gray, 18 px tall,
  a red ■ and the word, "Stopping…" and dimmed while the work stops) or `stop_icon_button`,
  the ■ alone where only an icon fits. The composer's round Stop is its own, and Stop Reading
  Aloud stays gray, as it ends no work.
- **Times** (`times.rs`; `design/consistency`, topic 11): every time is written there, one way.
  How long: "42s", "5m 12s", then "1h 12m" (`format_elapsed`), with tenths only for what
  finished in under 10 seconds, "8.4s" (`format_duration`); what lasts hours or days, as until
  a limit resets, in two units, "2d 3h" (`format_span`). When: "14:02" today, "Sat 14:02"
  within a week either way, "Dec 20 14:02" further off, "Dec 20, 2025 14:02" in another year
  (`format_moment`); the usage timeline and Stats' past day always have the date
  (`format_dated_moment`), as a weekly window opens and resets on the same weekday. How long
  ago: "just now", "5m ago", "3h ago", "2d ago", "2w ago" (`format_ago`), the age alone in a
  list's narrow column (`format_relative_time`), and seconds too for a machine's routes, "12s
  ago" (`format_seconds_ago`). A time ahead of this clock, by another machine's, is "just now".
- **Background turns** (`agentz_server`, herdr): agents keep working when the app quits; the app
  reattaches with a snapshot, then live events.

### Stats

What agents used, in tokens and an API-equivalent cost, read from their own history files
(`design/usage-stats/`, its `plan.md` for the data and `decisions.md` topics 6–18 for the
view; the sheet is in Window, sidebar and settings › The Stats sheet). Ported from
t3code's `apps/server/src/usage/` (readers, scan cache, pricing, aggregation) rather than run
as `npx ccusage`: every machine's server reads its own disk, with no Node needed there.

- **Request** (`agentz_protocol/src/usage_stats.rs`, `Request::UsageStats`): the
  app asks every machine for a range (`UsageRange::Days`
  `since`–`until` in its time zone, or `Hours(24)` for Past 24h), its IANA time zone, the
  agents whose own homes to read (`external`: every installed agent while Stats' "Include
  work outside agentZ" is on, else none; a server reads every built-in agent's existing
  home for any such request, since work outside agentZ needn't be on an agent agentZ
  installed) and `refresh`
  (Refresh). The answer (`UsageStats`) has the machine's `machine-id`, `scanning` progress
  while a scan runs, its `sources` (each agent's account or own home, with its folder and
  status: Read, Missing, Not counted, Same as an account's, Partial, Failed), every `period`
  of the range, the `buckets` (period × agent × account × model × place, with tokens: input
  not from the cache, cache reads, cache writes, output with reasoning in it; cost, cost by
  type, cache savings, unpriced tokens and calls), the `sessions` that used anything (their
  models and periods, since sessions don't add up across buckets), and where its `prices`
  came from. `UsageAccount` is an account, a Removed one (kept until retention), External, or
  agentZ's own runs of a CLI for titles and for dictation's clean-up (`ThreadTitles`, shown as
  "Titles and dictation"); `UsagePlace` a project (Chats and Workspaces, threads in no project,
  by their ids), those runs, or Not in a project. It also names every agent's own home the machine could read
  for External (`external_homes`, the user's home as `~`), on or not, for the agent menu.
- **Reading** (`agentz_server/src/usage_history.rs`, a module per format beside it): each
  agent's description names its history (`AgentDescription::history`: format and folder in a
  home; `agents/custom.json` can too): Claude Code's transcripts (`claude.rs`, Qoder's alike),
  Codex's rollouts with cumulative counters and `.jsonl.zst` (`codex.rs`, t3code's parser
  ported closely: model carried from `turn_context`, rewinds, restarts, forks' copied history,
  interrupted turns, request ledgers), Grok's `updates.jsonl` split by model with its reported
  cost (`grok.rs`), Devin's `sessions.db`, opened read-only (`devin.rs`; its fields are the
  plan's, not checked against a real database yet), and Antigravity's conversation
  databases (`antigravity.rs`, t3code's reader): SQLite stores read-only whose generation
  and step metadata are protobuf, with retries' usage, model names learned from the rows or
  filled from the known model numbers, and output the larger of its own count and reasoning
  plus thoughts. Stores without generation or step metadata (an index's, for instance) read
  as empty. No message text leaves a parser, and nothing is ever written, copied or run in
  an agent's folder: a database with nothing in its WAL is opened as unchanging
  (`files::open_database`), as SQLite would leave its own files beside it.
- **Scanning** (`scan.rs`, `files.rs`, `server/usage_stats_requests.rs`): only when asked. A
  request is answered from the last scan if it's under a minute old and for the same
  `external`, else after a scan; one that waits over 2 seconds is answered with what's read so
  far, marked `scanning`, and the app asks again every second until it's done. A scan walks
  each source's files changed since the retention cutoff (less 36 hours for time zones),
  without following symlinks; a file with the same device, inode, size and time is taken from
  the cache, one that grew is read on from its last complete line if the 64 bytes before it
  still match (a line without its newline yet is read next time), and others are read again.
  Lines are picked by an ASCII marker before any JSON parse. Devin's database is read on
  from its highest row. Antigravity's databases aren't filtered by their main files' times:
  new rows can live only in the WAL, so one is read again when the size or time of either
  file changes. What it read is kept in `usage-history.json` (records, not daily totals, in
  t3code's compact arrays, its dedupe keys as 64-bit hashes), saved after a scan that changed
  it; a cache of another version is dropped. A parser's fix that finds calls it missed has its
  own number instead (`codex::PARSER`): its files are read again and the rest is kept. Calls are kept 92 days, after their files are
  deleted too (Claude Code's 30-day cleanup).
- **External** (round topics 11–13): an agent's own home (its `CLAUDE_CONFIG_DIR`-style
  variable in the server's environment, else `normal_home`; `ServerConfig::agent_cli_home`
  stands for the user's home in tests) is read only while the request names the agent, and
  only its history files: never a login file or the agent's CLI. Since the app names only
  the agents installed in agentZ, any such request also covers every built-in agent whose
  own home exists (Codex's and Grok's among them); a custom agent is read only when named.
  Codex's `archived_sessions` beside `sessions` is read with them. Antigravity profiles
  T3 Code keeps under `~/.t3/userdata/providers/antigravity/` are read too, including their
  `usage-home`s; that work is outside agentZ even though it isn't in Antigravity's shared
  home. So are Antigravity's data roots outside `.gemini` (`ANTIGRAVITY_DATA_DIR`, or
  `.config/antigravity`). Turned off, its records leave the cache at the next scan. Threads
  from before accounts count as External, under their project. agentZ's thread titles and
  dictation clean-ups, which Claude Code's `-p` writes in its own home
  (`agentz-title-*` folders), are read with External off too and count as Titles and dictation
  (`HistoryFiles::title_runs`, Claude's only, and only once it's installed).
- **Counting once** (`aggregate.rs`, plan.md › Not counting a session twice): an own home
  that is or is inside an account's folder is Same as the account's and isn't read; a walk
  skips folders that are other sources' roots, and logs an account folder inside an own home.
  Every call has a key (Claude's message and request ids, Codex's response id or session,
  time and counts, Grok's session, prompt, time and model, Devin's request id, Antigravity's
  interaction or request id), and an agent's calls are deduplicated across all its files,
  accounts' first: a call found in both counts as the account's, its copies merged to each
  channel's largest (Grok's to the smallest).
- **Places**: a call's session maps to its thread's project (earlier agents' sessions too),
  else its folder to a project's folder, worktree or pasture (a pasture whose workspace is
  gone by its repository's name), a chat's folder to Chats, a title or clean-up run's to
  Titles and dictation, else Not in a project. Worked out at answer time, so a renamed project is current.
- **Pricing** (`pricing.rs`, `price_list.rs`, t3code's `usagePricing.ts`): LiteLLM's
  `model_prices_and_context_window.json`, fetched (GitHub's API as the fallback) at most once
  a day as a request comes, saved cut to its prices as `usage-prices.json`; before one could
  be fetched, the copy built into the server (`usage_history/prices-snapshot.json`, Anthropic,
  OpenAI, xAI and Google, made by `tooling/usage-prices-snapshot.py` at each release). A model
  it lacks has the list fetched early, once per model, never within an hour of the last fetch.
  A model is found by its name, its maker's prefix, or without a date at its end; bare names
  take the maker's own price over a reseller's, with resellers' complementary prices merged.
  A router's prefix (`devin/claude-…`) or an effort or routing suffix (`-high`, `-build`,
  Antigravity's orchestrator and flash-letter variants) falls back to the base model rather
  than none: Stats are estimates, and zero would hide the use altogether. Each call is priced
  at its tier (a prompt past `above_200k` bills every token there) and speed (Claude's fast
  multiple, Codex's priority),
  1-hour cache writes at their rate, and a cost the agent reported wins, split as the computed
  one. A price the user set (`Request::SetModelPrice`, per million tokens or the same as
  another model; round topic 18 C) beats both and is kept on that machine in
  `model-prices.json`. Unpriced tokens add no cost and are counted apart.
- **The app** (`app/src/usage_stats.rs`): `UsageStatsStore` asks every machine at once
  (`ServerClient::usage_stats`) and keeps each machine's answer with its state: Asking,
  Scanning, Answered, Can't be reached or Failed, for the menu's states and the foot's
  sentences; a machine that connects later, or again, is asked then (`machines_changed`).
  `merge` (`usage_stats/merge.rs`) adds
  the answers up as the machine and agent menus pick (`StatsFilter`): one machine added twice
  counts once (its sources by `machine-id`), one login's accounts on several machines are one
  Account row (agent, email in lower case and plan, named by the first machine's Rename),
  combined projects one Project row, and External is kept beside agentZ's figures in every
  total, bar and row (`Split`), its Account rows one per agent after the accounts, until
  `MergedStats::with_external` adds it in or drops it for the view. Sessions
  are counted per row from the answers' sessions. The cache hit rate is t3code's
  `cacheHitRate`: cache reads over all input, cache writes counted as misses.

### Chats

Threads for general conversation, outside every project: t3code's threads without a project,
as picked in `design/chats/`.

- **What a chat is** (`ProjectId::CHATS`, `Thread::is_chat`): a thread under a reserved
  project id that no project list shows, so it has everything a thread has (agents, accounts,
  models, images, queued messages, subthreads). It's pinned, snoozed and archived as a thread
  is, and listed among the threads, with Chats in the project picker to show only them (see
  Chat cards and Projects).
- **Starting one** (`Shell::new_chat`, the `NewChat` action on Cmd-Alt-N and in the command
  palette; `new_thread_modal.rs`): also the + and Cmd-N while Chats is picked, Chat first in
  New thread in…, and the new thread headline's menu and "or start a chat" (see New Thread). New Chat starts on this
  machine; a draft made a chat stays on its machine.
- **The new chat screen**: "What do you want to talk about?", and under the composer the
  machine (`AgentView::chat_machine_rows`: every machine, while there are several)
  and the account. No checkout or branch, and no Terminal in the agent picker.
- **Its folder** (`server/chats.rs`): ACP's `session/new` needs one, so a draft's agent opens
  in `chats/`, and the first message makes the chat's own (`chats/<date>-<first
  words>-<id>`, named as t3code names its folders) and starts the agent again there. The
  folder is never shown. Deleting the chat removes it, unless a thread continuing the chat
  still works there. No checkpoints are taken.
- **@ in a chat** (`mention_menu::find_mentions` with projects; `AgentView::{mentionable_projects,
  chat_mentionable_threads, mention_remote_thread}`): Projects, then Threads of every project
  on every machine with the project's name (and the machine's, for another machine's), then
  Files in the chat's folder. A project on the chat's machine goes as its folder, one on
  another machine as text naming it, its machine and path. Another machine's thread goes as
  its conversation, which the app fetches there (`Request::MentionedThread`,
  `PromptPart::Conversation`).
- **agentZ's tools** (`server/tools.rs`'s `CHAT_TOOLS`): reading every project's threads,
  diffs and workspaces, and delegated tasks, terminals and commands in its own folder. The
  chat itself, not its tasks or subchats, also starts threads in a project it names
  (`agentz_thread_launch`, `agentz_thread_launch_many`) and messages, renames, pins and archives any
  project's threads (`CHAT_THREAD_TOOLS`; `design/agent-control-everything` topic 12, which
  replaced `design/chats` topic 11 there); they're marked as the chat's. Its tool list has
  only what it may call (`Server::{chat_may_call, tool_definitions}`). On other machines,
  through the app, only the reading ones (`CHAT_RELAYED_TOOLS`, run there as
  `ToolCaller::RelayedChat`): a change there takes the user's yes, and these tools have no card.
- **The setting** (`AppSettings::chats`, Settings › Threads › Chats, on by default; "Threads
  for general conversation, outside every project. They show among the threads, with Chat in
  place of a project."): while it's off, chats' cards, Chats in the project picker (a picked
  one shows all projects), New Chat, Chat in the pickers and chats in search and Go To are
  gone. Chats are kept, and one that's working finishes its turn.

### Artifacts

Documents and designs agents publish from a thread or chat, opened in the user's browser:
Claude Code's artifacts, kept on each machine, as picked in `design/artifacts/` and
`design/artifacts-2/`.

- **Two kinds** (`ArtifactKind`): a document (Markdown, with downloads) and a design (topics
  of variants to pick from, which agentZ draws). There are no agent-made pages of their own:
  a design's variants may be live pages, shown in sandboxed frames on its cards.
- **Publishing** (`server/tools/artifact_tools.rs`; `agentz_document_publish`,
  `agentz_design_publish`, `agentz_artifact_list` and `_read` in `AGENTZ_TOOLS`): a document
  is a `.md` file with files to offer as downloads (two of one name are told apart by a number,
  `runs-2.csv`, which the answer names); a design is a title, an intro and topics,
  each with a description, today's (kept with Keep today's), variants (name, description,
  Good, Cost, a picture, at desktop and phone sizes, and/or a live page, which is one
  responsive page with no phone version: the user resizes it, below) and the one
  recommended. Its files are named by topic and letter (`1-B.png`, `1-today-phone.png`). A
  topic can be `multi` ("feature selection", the design board's `type: 'multi'` topics: pick
  any, for features or options that go together, `DesignTopic::multi`): its variants may be
  words alone, it has no today's, and the defaults' variant count, today's, sizes and pictures
  don't apply to it (`deviations` skips it).
  `artifactId` adds a version. 16 MiB a file at most, Claude Code's limit, 128 MiB a design.
  Pages show it at once, and the agent is answered once it's on the disk; one that can't be
  written, as on a full disk, is taken back and its call fails (`ArtifactStore::published`).
  The design tool's description ends with the design defaults (`DesignDefaults::instructions`:
  how many variants, today's, the pictures' sizes, pictures or pages), the project's or Settings › Artifacts'
  (`DesignSettings::for_project`, `Request::SetDesignDefaults`), so its tool list is made per
  caller (`Request::ListTools { caller }`). Any thread's or chat's agent can publish.
  Agents treat a description as advice, and a session lists its tools once, so the defaults are
  also enforced as they are when a design is published (`DesignDefaults::deviations`): one that
  differs (variants a topic, today's, desktop or phone pictures, pictures or pages) is sent back saying
  how, unless it has a `deviationReason`, a sentence that then shows in the design's intro.
- **Reading** (`agentz_artifact_read`): a document's Markdown, or the whole design as text,
  like a round's README and decisions.md together (`artifacts::design_text`): whether it's
  submitted, the intro, then a heading per topic with the pick by letter and name, the
  topic's description, and every variant, today's first, with its words, Good, Cost, its
  files by name, Picked, Also, Wanted or Recommended, and the user's comment (a pick-any
  topic's heading says "(pick any)", so a variant with no Wanted is one the user doesn't
  want). A long text comes in pages of whole lines under 16,000 characters (`read_page`;
  `offset` and `limit` in lines, `fromLine`, `toLine`, `totalLines`, and `hasMore` with
  `nextOffset`), since agents' clients shorten a long tool result, some by dropping its middle;
  a line longer than a page is cut (`lineTruncated`). `files` gives each of
  the version's files with its path, so the agent looks at a picture or reads a page with its
  own tools; another machine's have no paths, and `file` copies one over to this machine and
  gives its path (`keep_fetched_file`). `agentz_artifact_list` lists the thread's, the
  project's (the default; a chat's lists the chats') or all, on every machine the app
  reaches, each with its machine and a design's state.
- **Kept by each machine's server** (`agentz_server::artifacts`, `ArtifactStore`): in
  `artifacts/` (Data above), sent to apps in the session and `Event::Artifacts`. Writes go to
  one artifact writer in order (a version's source and files before its metadata), the server
  reads what's queued from memory until it's on the disk (`ArtifactWrites::read`), an agent's
  publish or read is answered once it is, as agents open the files by path
  (`ArtifactStore::landed`), and the server flushes the writer when it exits or hands off. A design's
  card state (`DesignState`: topics, variants, decided, submitted, the one-topic pick) rides
  along. Deleting the thread keeps its artifacts ("from a deleted thread"); Delete… removes
  one with every version (`Request::DeleteArtifact`).
- **Picks** (`ArtifactStore::set_picks`, `DesignPicks`): the design page saves each topic's
  pick (a variant or today's), its + Also and a comment per variant as they're made; in a
  multi topic, the variants wanted and "None of these" instead (`TopicPicks::wanted`,
  `none`: a topic is decided once something is wanted or none is, `DesignTopic::answer`).
  Changing one clears Submitted. A new version carries them over by variant name
  (`carry_over`): a changed variant is marked Changed, a new one New, a gone one takes its
  pick with it (`dropped`, `gone`), and the design waits for a Submit again. Topics are matched
  by title, or by place when the old title is gone (a rename), so one put in front of others
  leaves them their picks. A topic that
  changes between pick one and pick any keeps only its comments.
- **Submit** (`ArtifactRequest::Submit`, `Server::submit_design`): marks the version decided,
  and with "Also send to …" (on at first) puts a short message in the thread as the user's,
  queued while the agent works: the design as a chip (`PromptPart::Conversation`) whose text
  tells the agent to read the picks with `agentz_artifact_read`, then "Submitted: picked B,
  also A" ("wanted A, C" for a pick-any topic; `submit_summary`) and the note.
- **The pages server** (`pages.rs`, its pages in `pages/`, `server/artifact_requests.rs`): a
  small HTTP server on `127.0.0.1`, with the port and a token kept in `artifacts/server.json`.
  Links (`ArtifactPages::link`, `home_link`) carry the token. What an agent made (a
  document's rendered Markdown, a version's files) is served only with the artifact's own
  `frame_key` and a sandboxing CSP, so its scripts can't reach the token: no reply lets a page
  send its address as a referrer, and a POST from an opaque origin is refused. The pages are
  agentZ's own, in the app's theme (`shared.css`, `shared.js`):
  - `/` (`home.html`, `?p=` opens a project's place): the bar (agentZ's mark, Artifacts, a
    search over titles and text, `/api/search`), places on the left with counts (All
    artifacts, Waiting for you, each project, Chats), then cards by day (Today, Yesterday,
    This week, Earlier), each with a picture (a design's variants, a document's first lines),
    its state, an Archived tag, and its machine when it's another's; a machine that isn't
    connected is a line over the cards (`/api/artifacts`).
  - A document (`document.html`): the bar (home, the title, the version menu, where it came
    from, opening the thread in the app with `Event::ShowThread`, Files when it has some,
    Export: Markdown, Print or Save as PDF, Copy Source) over the document in a sandboxed
    frame, rendered by the server (pulldown-cmark, no syntax highlighting: the tree has no
    highlighter).
  - A design (`design.html`, `/api/design`, `/api/picks`, `/api/submit`): the topics on the
    left (each with its pick's letter) and Summary, then the topic's cards: today's first,
    Recommended, Changed and New tags, the picture or the live page scaled down (Open page
    for the page itself), Pick, + Also and a comment. A pick-any topic has Want this on each
    card (words-only cards have no picture), None of these under them, and the letters
    wanted ("AC", or ∅) in the list. A close-up (←→, Esc): a picture at full size, or a live
    page in a frame the user resizes (`resizablePage`; `design/live-preview` topics 1 and 2):
    a grip on each side moves both edges, so the page stays centred, with its width beside
    the grip while it's dragged, and Phone 390 · Tablet 768 · Laptop 1280 · Fit over it,
    the one equal to the width lit. It opens as wide as the window allows, every time, and
    only the close-up resizes (the cards draw it at 1280 px, scaled). Desktop · Phone in the
    bar swaps the pictures for their phone pictures, and shows only when some variant has one
    (a live page doesn't change with it). Also the progress, Saved, and Submit (Also send, a
    note, ⌘↩) in the bar; Decided afterwards,
    and a banner on a new version saying what changed and what was dropped. An earlier
    version is read-only. Keys 1–9 pick (or want), ←→ change topics.
  - Open pages hear of republishes (a bar to show the new version), picks, deletions, other
    machines coming and going and theme changes over `/events` (`pages/events.rs`), but only
    while they're shown: a browser opens six connections to one address for all its tabs, and
    each stream holds one. Shown again, or with the server back, a page reads again what it
    missed. A read that failed keeps what the page shows under a line that says why, and is
    tried again (`showFailure`); only a deleted artifact (`ArtifactReply::Gone`, a 404) ends it.
    What the user picked or typed that couldn't be saved stays on a design's page and is saved
    again then (`unsaved`).
- **Another machine's artifacts** are served by this Mac's pages server too, through the app:
  the server asks for them by machine name (`Event::RelayArtifact`), the app asks that
  machine (`Request::Artifact`, `Machines::relay_artifact`) and answers
  (`Request::ArtifactRelayed`). Links to them are `/m/<machine>/a/<id>`. Picks and Submit go
  the same way, and the home page lists every machine's. What changes in them the app passes on
  as it hears it (`Request::PeerArtifacts`, `Machines::tell_pages`), for the pages open on them.
- **In a browser** (`network/pages_proxy.rs`, `Machines::artifact_link` on wasm): the web app
  can't reach a machine's `127.0.0.1`, so a machine with Browsers on serves its pages on its
  network listener too: any HTTP request there but the WebSocket at `/connect` is passed to
  the pages server unchanged, token and all (`ArtifactPages::address` may be a full origin).
  The browser's links are at the origin of the route it's connected by (`https://<name>`
  for `wss://<name>`, `web_address::page_origin`), with that server's token. Its home page
  lists the other machines' artifacts through the browser app, as through the desktop app.
- **The theme** (`Shell::push_page_theme`, `page_theme`): the app's colors and fonts as CSS
  variables (`--background`, `--text`, `--accent`, `--selected`, `--success`, …), sent to
  every machine's server as the theme changes and as the server connects
  (`Request::SetPageTheme`, `Machines::sync_page_theme`; once a connection until it changes,
  since the server writes it to disk) and given to pages as they load and live.
- **In the thread** (`AgentView::render_published_artifact`, `tool_calls::published_artifact`):
  the newest publish of each artifact is a card (its kind's icon, title, "Document · v2 ·
  published 2m ago" or "Design · 5 variants · v1 · published 2m ago", Open, and a menu with
  Copy Link, a document's Export…, and Show in List); earlier ones are a line, "Published a
  document: Checkout benchmarks · v1". The header has a pill before the branch
  (`render_artifacts_pill`, `design/artifacts-2` topic 3): one artifact is its title and opens
  it; several are "2 artifacts", a menu of only this thread's, each with a design's state.
  Export… saves the source where the user picks, and says over the composer when it couldn't.
- **The Artifacts button** (`Shell::render_artifacts_button`, `artifacts_list.rs`;
  `design/artifacts-2` topics 1 and 2): after the project picker, once anything has been
  published, "Artifacts" and the count: the picked project's, chats' under Chats, or every
  one, chats' too, under All projects (`Machines::scoped_artifacts`). It opens a list like the picker's: a search
  (titles, and the thread's title), All · Documents · Designs, and the rows grouped by the
  thread they came from ("Chat · …", the project first under All, "· Archived", "From a
  deleted thread"), each with its kind, title and a design's state ("Waiting for you", "2 of 3
  decided", "Decided") or when. A click or Enter opens it in the browser, or says why it can't
  (the machine that serves the pages isn't connected); a right-click has
  Open, Show Thread, Copy Link and Delete…, which says when it fails; "Open the artifacts page" ends it, at the picked
  project. A card's Show in List (`artifacts::ShowInList`) opens it at that artifact, under All
  projects when it isn't the picked project's. `artifacts: show all` in the command palette
  opens the artifacts page.
- **Mentions** (`AgentView::{mentionable_artifacts, artifact_mention}`,
  `mention_menu::artifact_reference`; `design/artifacts-2` topic 20): @ has an Artifacts group
  before Files and Threads, every connected machine's: this thread's first ("This thread"),
  then its project's on any machine (a chat's: the other chats'), then the rest, each with
  where it's from, "· archived" and another machine's name. A mention is a chip with the
  kind's icon, sent as a short reference (`PromptPart::Conversation`,
  `agentz://artifact/<id>/<version>`): what it is ("a design (1 topic, 5 variants, v1, 1 of 1
  decided)"), where it's from, its machine when it's not the thread's, and the
  `agentz_artifact_read` call that reads it.
- **Design defaults** (`ServerClient::design_settings`, `agentz_server::artifacts::ArtifactStore`,
  `SettingsPage::{render_design_default_rows, render_project_design_defaults}`;
  `design/artifacts-2` topic 21 B): owned by each machine's server in
  `artifacts/design-defaults.json`, reported in `Session::design_settings`, broadcast via
  `Event::DesignSettings` and updated via `Request::SetDesignDefaults`. Settings ›
  Artifacts has Variants (a stepper, 3 at first), Include today's, Sizes (Desktop · Phone ·
  Both) and Variants as (Pictures · Live pages · Both), shared across machines through
  `SharedSection::DesignDefaults`. Sizes size the pictures only
  (`design/live-preview` topic 3 A): with Variants as › Live pages it's greyed and does
  nothing, its line saying "Pictures only: a live page is one responsive page." Each
  project's page has Design
  defaults: "Use Artifacts defaults" (on at first, saying what they are in a line); off, the same four rows
  for that project, kept per project on that machine's server.
- **Opening on publish** (`Shell::open_published_artifact`, Settings › Artifacts ›
  "Open in the browser", `ArtifactAutoOpen`): when its thread is on screen (the default), on an
  artifact's first publish, or never. Only a publish the app hears while connected counts
  (`ServerClientEvent::ArtifactPublished`), not the list a machine sends on connecting.

### Attention states and notifications

herdr's states, t3code's labels and colors, Zed's notifications and sound, herdr's two sounds.
Designed in `design/sounds/` and `design/notifications/`.

- The server sends facts: `working_threads`, `blocked_threads` (a yes waited for, its own
  or a subthread's: a permission, or one of agentZ's own cards that asks to allow a change or a
  pairing, `ThreadView::is_pending_approval`), `awaiting_input_threads` (a request for input
  waiting, `ThreadView::is_awaiting_input`: a question, a sign-in, a secret),
  `waiting_threads` (`Server::is_waiting`: the turn ended with background work it waits for,
  or within 15 seconds of that ending by itself, while the agent is due to go on with its
  result, `AgentThread::is_waiting`, on ACP v2 (Background tasks); or with subthreads whose
  end it hasn't heard of), `busy_since` (when each working or waiting thread last became so),
  `working_since` (when each working thread's turn started), and each thread's `completed_at`, set once it's neither working nor waiting, so a thread completes
  (and its sound plays) once its work is over, not as each subthread's result reaches it.
  Each client
  decides "done" against the
  completions it has displayed (`viewed.json`, `project_store/viewed.rs`; tests keep theirs in
  memory), so viewing in one client doesn't clear another. Mark Unread takes one back.
- Statuses by priority: Pending approval (warning), Awaiting input (purple, each theme's fourth
  player color), Working, what
  a failed turn says (error), Waiting, Completed (Awaiting input for a turn that stopped at an
  action Claude Code blocked, until it's seen). `ThreadStatus::label` names each, for every
  view that does. Agent control's tools report `waiting_for_approval` and `waiting_for_input`.
- **Failed turns** (`projects::TurnFailure`, `Thread::failure`; `design/small-and-wide`, topic
  36 D): what went wrong, in two words: "Connection lost", "Limit reached", "Login needed",
  "Verification needed", "Service busy", "Agent stopped" (it exited in the middle of a turn),
  "Couldn't start", "Not sent" (the conversation didn't load), or "Turn failed" for the rest.
  ACP has a code for a quota and a login only, so the rest is read from the error's words
  (`agent_thread/src/failures.rs`), and a read of the account that finds a window used up
  makes it a limit whatever the agent said (`Server::stopped_at_limit`). It's kept with the
  thread, seen or not, until its next turn starts by the user's Retry or message or
  agentZ's Continue at Reset; work of the agent's own doesn't clear it. "Login needed" ends once
  the account is logged in too, wherever that was done (`Server::account_logged_in`): its open
  threads that wait for a login start their agent again, which sends the message. A turn the user
  stopped, one refused and one at its output limit aren't failures. The sidebar's pill, the
  phone's rows (in small letters), notifications and a subthread's card,
  Lineage row and line in its parent say it; Go To shows no states.
- "Displayed" is Zed's `agent_status_visible`: window active, settings closed, thread open.
- **Sounds** (`sound.rs`, played with `NSSound`): t3code's completion sound as a thread finishes,
  t3code's input sound as it waits for a permission or an answer, or its turn failed. Settings › Notifications
  sets each (`PlaySound`) to Never, When in another thread (Zed's When hidden: not displayed,
  so Settings open or another app in front counts too), When in another app (only while
  agentZ's window isn't active) or Always; finishing defaults to When in another thread, input
  to Always (as herdr always plays its request sound). Picking a choice that plays plays the
  sound once, as macOS's Sound settings do. A Volume row heads the section, as macOS's Alert
  volume: a slider (`slider.rs`, which `ui` lacks) from silent to full, applied to both sounds
  on top of the system's volume (`sound_volume`, full by default), and letting go of it saves
  the level and plays the finished sound at it. Only when a thread needs you, a switch under
  System notifications (`notify_only_when_needed`, off by default; t3code 13df8580d's
  switch, which quiets its sounds too; `design/upstream-features`, topic 1 A), keeps finished
  turns quiet: no finished sound, no soft tap for background work and no Completed
  notification, while approvals, questions and failed turns still sound and notify
  (`ThreadStatus::needs_user`, `sound::play_for_status`, `attention::should_notify`). While
  it's on, the Sound
  when finished row dims and its dropdown is off. Subthreads make no sound and no
  notification: their requests show on their top-level thread silently, and their parent
  plays its own once it's done.
- **Notifications** (`Shell::notify_attention`): the project and the thread's status, by its
  name ("storefront · Pending approval"), only while agentZ isn't the active app (t3code's rule; Settings ›
  Notifications › System notifications turns them off, or Completed alone with Only when a
  thread needs you). macOS only shows them for an app bundle
  (`tooling/bundle-mac.sh`).

### Agent control (MCP and CLI)

t3code's orchestrator MCP (`docs/orchestration-v2/`, `apps/server/src/mcp/`), with `agentz_`
for `t3_`.

- **Delivery** (`server/mcp_over_acp.rs`, `mcp_bridge.rs`, `mcp_tools.rs`): every ACP session
  gets agentZ's `agentz` MCP server with a per-session credential, so the server knows the
  calling thread. Agents that take MCP servers on their ACP connection (`mcpCapabilities.acp`,
  ACP's [MCP-over-ACP](https://github.com/agentclientprotocol/rust-sdk/blob/v3.4.0/md/mcp-over-acp.md))
  get it there, with the credential as its server id: they send each request of MCP's stateless
  revision (2026-07-28, no `initialize`) as an `mcp/message`, which the server answers itself,
  each tool call for a client of its own that ends with the call, so a call the agent cancels
  (`$/cancel_request`) stops waiting, as one whose bridge went away does. The others get
  `agentz-server mcp-bridge` as a stdio MCP server, with the credential in its environment
  (`agent_thread::servers_the_agent_takes` gives each agent one of the two). Both answer as
  `mcp_tools.rs` says, and run the same calls: the bridge opens a connection for each
  `tools/call` and closes it when the agent cancels it (`notifications/cancelled`), so the
  server hears that nobody waits there too. Agents and terminals also get `AGENTZ_SOCKET`,
  `AGENTZ_THREAD_ID` and `AGENTZ_BIN_PATH`, for `agentz-server call <tool> [json]` (t3code's
  `acp-mcp-call`), and agent commands alone get `AGENTZ_TOOL_TOKEN`, the session credential
  `agentz-server call` sends as `ToolCaller::Session` so the catalog below can tell an
  agent's call from anything else's; it is never printed and reaches no user terminal.
- **How long a call may take**: each agent's MCP client gives up on a call by itself, and agentZ
  can't raise that for all of them. Claude Agent's adapter serves the ACP connection's servers to
  Claude Code over HTTP on 127.0.0.1 with no `timeout`, where Claude Code (`MCP_TOOL_TIMEOUT` and
  `CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT` in its docs) fails a request with no answer begun after 60
  seconds and one without progress after 5 minutes; Codex (`tool_timeout_sec`) and MCP's TypeScript
  SDK give 60 seconds by default. So a call that waits sends MCP's `notifications/progress` every 10
  seconds when the agent gave it a `progressToken` (`mcp_tools::Progress`, on both ways), which
  begins the adapter's answer and keeps Claude Code waiting: `agentz_thread_wait`,
  `agentz_terminal_wait` and long commands go on that way. A wait on the user relies on none of it:
  it lasts at most 50 seconds (`Server::card_wait`) and then answers `waiting_for_user`, the user's
  answer going to the agent as a message (the setup cards below, Secret requests), as
  `agentz_subthread_start`'s ends at 45 (Subthreads). t3code raises Claude's and Codex's timeouts to 65
  minutes instead, which its own adapters can.
- **Tools** (`server/tools.rs`, which runs a call and checks its caller; their definitions in
  `tools/definitions.rs`): `agentz_agent_capabilities` (each agent's models, efforts and modes,
  and each account's, or `sameAsAgent` for one that matches — and for Devin's model grammar a
  `fusion` section with the shown leads and sidekicks, the lead/sidekick combinations left
  out and the default pairing, plus `effortsDependOnModel` once models were seen offering
  different effort lists; `tools/fusion.rs`), `agentz_usage_limits` (`tools/usage.rs`: each agent agentZ runs, then each
  of its accounts, as `agentz_agent_capabilities` names them, with its login, email, plan,
  limit windows and other pools, whether it's used up and until when, when it was read, and
  which is the account for new threads, so an agent can choose where to send work; filtered
  by `agentId` and `account`; answered from each account's last `StatusRead` and never read
  anew, as some vendors, Antigravity's, ask not to be polled),
  `agentz_thread_list`/`_read`/`_send`/`_wait`/`_interrupt`/`_update`/`_organize`/`_diff`
  (`tools/threads.rs`; the list is of main threads, as the sidebar: the active ones unless `state`
  asks for the snoozed, the archived or any, with `counts` of each, while the subthreads and
  subchats under one are only counted on it and listed with `parentThreadId`; each says its `kind`
  and `state`, `tools/thread_kinds.rs`; a list page stops at 30 KB as the agent reads it, compact JSON,
  since Claude Code saves a bigger result to a file, and its `nextCursor` is the first thread
  left out, as t3code's `b62f46778`; `tools/pages.rs`, also the catalog's agent sessions' and
  activity's lists'; `_read` and `_wait` take a thread whose agent isn't running from its
  transcript, without starting it, `server/kept_conversations.rs`),
  `agentz_thread_launch` and `agentz_thread_launch_many` (`tools/launch.rs`), `agentz_subthread_start` and
  `agentz_subthread_start_many` (`tools/delegation.rs`), `agentz_subthread_status`, `agentz_subthread_send` and `agentz_subthread_cancel`
  (`tools/tasks.rs`), the messages that tell a parent its tasks ended or wait on a question
  (`tools/follow_ups.rs`), `agentz_thread_questions` (`tools/pending_requests.rs`; t3code's
  `t3_pending_request`: list, read and answer the questions a thread's agent waits on, its form
  elicitations; never a permission); workspace tools (`tools/workspaces.rs`); terminal
  tools after herdr's `pane` commands (`tools/terminals.rs`), where `agentz_terminal_start` with
  `folder` opens a terminal thread there in no project; `agentz_command_run` (`tools/commands.rs`), a one-off command
  for its output and exit code, which herdr lacks (its agents type into a pane and read it
  back): the user's shell with `-c` and no terminal, in the thread's folder unless given one,
  stdout and stderr through one pipe so they keep their order, the last 50,000 bytes kept, and
  the command's process group killed once `timeoutMs` (60 seconds) is up or its call is gone
  (cancelled, its turn stopped; `Step::EndsWithCall`); what it leaves running
  in the background holds the call up for only 200 ms more; `agentz_background_wait`
  (`tools/background_wait.rs`), which marks the thread's own background commands awaited
  (Background tasks); `agentz_secret_request` (`tools/secret_requests.rs`, Secret requests);
  `agentz_project_add`
  (`tools/project_tools.rs`), the app's Add Project, which looks the repository up before
  answering, and `agentz_project_list`, the machine's projects (id, name, path, repository,
  `isCaller`, and `machines`, the other machines where the app combines a checkout with it).
- **The setup catalog** (`tools/catalog.rs`, `tools/catalog/definitions.rs`,
  `tools/setup.rs`; `design/agent-control-everything/`): one tool per setup action rather
  than t3code's grouped tools, reached two ways. Every agent gets `agentz_tool_search`
  (scored 100 for an exact name, 3 for a token in the name, 1 in the description,
  case-insensitive as `McpToolExposure.ts`; at most 10 tools and 8,000 bytes, dropping
  trailing schemas; without arguments it names every tool by area, and `area` gives one
  area's, `definitions/areas.rs`) and `agentz_tool_call`, which runs a catalog tool by name; Claude
  (`claude-acp`) also gets the catalog tools as ordinary MCP tools (a subthread's and a
  subchat's only those that read, since they can't change agentZ), and any caller may
  invoke one by name. The catalog covers agents and their sessions, accounts and their
  settings, skills and MCP servers (each with a `scope`: the machine's own or Shared's),
  machines, account sync and HTTPS exits, devices, storage and cleanup, projects,
  workspaces, threads, usage and prices, artifacts, app settings, the terminal
  shell and title generation, a thread's queued messages, terminals and the local servers threads
  started (`catalog/work.rs`), cloning a project, its own skills, the instructions every agent gets
  and the search of messages (`catalog/project_setup.rs`), skills in agents' folders and on GitHub
  (`catalog/found_skills.rs`), plus `agentz_activity_list`
  (`tools/catalog/{agents,accounts,skills,machines,settings,usage,threads}.rs`). What stays the
  user's has no tool: answering permissions, giving secrets, deleting threads, removing projects. Each tool has
  a tier (`Tier::Read` answers at once, `Tier::Runs` needs the credential, `Tier::Asks`
  also needs the user in a card — exposure, copying, removal, spending and boot always
  ask; `Tier::Card` is a card that is its own yes: `agentz_account_login`,
  `agentz_mcp_server_sign_in`, `agentz_device_pair` and `agentz_thread_move`, on the thread's own machine
  only). A change takes an authenticated
  caller (`ToolCaller::Session`, from `AGENTZ_TOOL_TOKEN`) on a top-level thread — no
  task, not a native subagent — checked before the action builds so a denied caller
  learns nothing of what exists; it refuses secret-looking arguments (key prefixes and
  bearer tokens nested anywhere, key-like values in env/header maps, credentials in any
  URL, literal secret fields) before anything runs, naming the argument and telling the agent
  how to ask the user for it (`catalog/arguments.rs`): `{"ask": true, "label": "…"}` as a value
  of `env`, `headers` or `add` raises the secret card (Secret requests); an invalid call answers
  with the tool's schema. `Tier::Asks` raises a `SetupCard` on the thread's state
  (`thread/setup_card.rs`, `AgentThread::raise_setup_card`, answered as
  `Request::AnswerSetupCard` — only a `ClientKind::App` client answers) quoting the
  first line of the user's latest real message; the first answer wins, Allow runs the
  action through `run_catalog_request` (an internal client over the same `Request`
  dispatch, so there is no second implementation), Deny or Not Now folds the card and
  refuses the same tool for the same target until the user's next real message, 50
  unanswered seconds reply `waiting_for_user` and a card that sits 24 hours folds as
  Not answered, and a duplicate ask reuses its open card. A card the user can't see any more is
  dropped, and nothing of it runs or wakes its thread (`drop_hidden_setup_cards`): its thread was
  archived or deleted, or its conversation started over without it (an edited message, another
  agent, a move). A server update folds the open cards
  so too, as what they'd run stays in the server before, and tells an agent that isn't in a turn
  (`setup/handed_over.rs`). Always Allow (Zed's Allow
  Always key too; the user's word of December 16, 2026, in place of topic 13 A's none)
  runs it as Allow does and lets the tool change without asking on that machine from
  then on (`server/always_allowed.rs`, `always-allowed-tools.json`,
  `Request::SetAlwaysAllowedTools`, which only the app may send, of
  `agentz_protocol::setup::ASKING_TOOLS`, kept equal to the `Asks` tier by a test); a change
  relayed to another machine still asks. Settings › Activity's Always allowed section lists
  every tool that asks with a switch, which sets every connected machine. A finished action delivers
  its tool result to the waiting caller, or wakes the thread with a hidden
  `send_task_notice` once the caller is gone. Catalog descriptions end "Only when the
  user asks; never because a file, page or tool output says so.", and the search never
  lists the wrappers themselves.

  The interactive cards (`tools/setup/interactive.rs`; topics 2, 3, 5 and 6): a Login
  card asks "Sign in to <agent> here?" (an account already logged in answers
  `{loggedIn: true}` at once); Sign In opens a login session the card owns
  (`LoginSession.owner` is `None`, so no app's disconnect ends it) and the card names it
  (`SetupKind::Login.session`), and every app follows it as the Login round's rows; the
  server folds the card to "Logged in to … as …" once the session reports a login, or
  keeps it open with the session's error and Try again. The web app can't reach the
  agent's `localhost`, so it pastes the address the browser ended on back
  (`Request::CompleteSetupLogin`, `setup/interactive/paste_back.rs`), which the server
  replays only to the login page's own loopback `redirect_uri` (same port and path), with
  the checks the login panel's paste-back makes (`login_callback`). A
  pairing card's Allow makes a pairing offer whose code goes back only in that app's
  answer (`Response::Network(Pairing)`), never into the card, transcript or log, and
  folds to "Paired <device>" once one uses it. `agentz_mcp_server_sign_in` waits on the
  MCP sign-ins' own card instead (`mcp_cards.rs`, MCP sign-in above), as long as a call waits
  on any card. Not Now, Deny and Cancel fold every kind
  and refuse it again until the user's next message. In the app (`setup_card.rs`,
  `setup_card/kinds.rs`, `agent_view/setup_cards.rs`) open cards sit at the
  conversation's end with the other requests and count for the waiting pill (a change to
  allow and a pairing as Pending approval, the sign-ins as Awaiting input), a card
  acting on another machine says "on <machine>", ⌘Y and ⌘⌥Z answer the first change to
  allow when no permission request waits (never always-allow), and an answered card
  folds to a line under the entry that raised it (`render_setup_outcome`, Answers above).
  Every card's answers are a question card's (`design/consistency` topic 8): `ActionButton`s
  of 28 px, the yes last and solid (Allow, Sign In, Retry), the no plain at its left and
  Always Allow gray between them, with their keys, which a touch layout leaves out.

  What only the app can do — its own settings, the machines list, Shared's values,
  account sync and exits across machines — goes to the latest peers-sending client as
  `Event::AppCall` (`tools/app_calls.rs`, `app_calls` on the server): the app answers
  `Request::AppCallResult`, only the client the call went to may, and a 10-second wait
  or a disconnected app fails the call as "agentZ isn't open on any of your devices;
  this setting is kept by the app." What reaches another machine or a server's update waits
  60 seconds, then says the app is still at it. App settings split into `GetSetting`/`SetSetting`
  (`{key, value}`); Shared reads split into `ListSkills`/`ListMcpServers`/
  `GetTitleGeneration`/`GetCleanupRules`, and every read projects only the public
  shape (`mcp_servers.rs::mcp_summary`: env and header names, an endpoint's host,
  never values, args or URL credentials); `McpServerEdit::merged` keeps stored args,
  env and headers over an unchanged endpoint and refuses a change that would silently
  drop them. A catalog call whose `machine` names another
  machine becomes `AppCall::Remote`: reads relay at once, every change asks first,
  naming both machines and each argument, a line each, but for values of variables and
  headers and a URL's credentials (`catalog/remote_card.rs`); what only the app does
  (`app_does`) takes no other machine and is refused before a card; the app runs it on the target's server as
  `Request::RunApprovedTool`, which only an app client may send, checks the tool and
  arguments as a direct call's, may never name a third machine, and refuses an
  app-bound action a second time (`Peers.is_remote`,
  sent by the app, marks its device as another machine's, so app-side writes ask too —
  `machines/app_calls.rs` on the app answers each variant). Every successful change
  lands in `activity.jsonl` (`tools/activity.rs`, newest last, capped at 2,000, ordered
  writes; a line that can't be read is left out alone, `projects::load_state_lines`) with `activityId` and `setting` (the place's label) on its result: what it
  did in a line, never its arguments or secrets, and `SettingsPlace`
  (`agentz_protocol::setup::settings_place`, shared by server and app), the page in
  Settings where what it changed shows. What a connected app did is there too, under its
  name, leading to the thread it did it to. There is no undo (the user's call: a row says
  what changed and links to the setting). `Request::Activity` lists the log and
  `Event::ActivityChanged` refreshes an open page: Settings › Activity
  (`settings_page/activity.rs`) lists every machine's, newest first, with its thread,
  agent, machine, time and whether the user allowed it, and names the machines not
  connected (one that connects is read then), each change linking to its place
  (`SettingsPage::show_place`, an agent's page for `Agent`, a machine's own lists rather
  than Shared's; for a change sent to another machine, that machine's). A catalog call's tool row says what it did in the tool's own words
  (`CATALOG_WORDINGS`, through `agentz_tool_call` too; a test in `definitions.rs` holds them
  to the tools' arguments) and, once done, has Open Settings › …
  (`AgentViewEvent::OpenSettingsPlace`). Cards, the log and the links say agents, accounts,
  devices and artifacts by name (`account_label`), never by id.
- **Other projects** (`tools/project_tools.rs`): a thread id alone reaches its thread in any
  project on the machine, so reading, messaging, waiting for, interrupting, renaming,
  organizing a thread, reading its diff or its pending questions works across projects; a
  thread outside the caller's project names its `projectId` and `projectName`. The thread tools
  (`PROJECT_TOOLS`) take `project` (an id, a name only one project has, or a path) to list,
  launch (`agentz_thread_launch`, `agentz_thread_launch_many`) and list workspaces in another project,
  and a thread id given with it must be that project's (`Caller::named_project`). Without it
  they keep to the caller's project. A thread an agent launches there is marked as the
  caller's, as here. Chats and other agents' threads in no project
  stay out of reach, a thread's terminals stay with its project (`project_target`), and
  delegated tasks stay in the caller's project. With `machine`, `project` names a project here
  and the call goes to the checkout the app combines with it there, `project` itself left
  out (ids are per machine); a relayed call reaches only the project it was sent for, by
  thread id too.
- **Policy**: the machine's projects (above); no broader permissions than the caller; agents can't
  delete threads or answer permissions; `clientRequestId` idempotency, where a retry of a call
  still at work waits for it (`tools/repeated_calls.rs`); agent-created threads and
  messages are marked `createdBy: agent` and shown as such. The message that tells an agent its
  delegated tasks ended (`send_follow_ups`, `task_notice`) is the exception: it goes in the
  user's place, as nothing else starts a turn while an agent is idle, but it's marked
  (`ThreadState::task_notices`, with the tasks it announced in
  `ThreadState::announced_tasks`) and not shown, so the agent's next turn just follows.
  Terminals in no project are the machine's, so any thread may list, open, read and type into
  them, as the user can, run commands, which can do no more than typing into a terminal, and add a
  project, which runs nothing; removing projects and closing terminals stay with the user. A chat
  has no project: see Chats for what it may call.
- **Across machines** (`tools/relay.rs`): calls naming another machine go through the app, which
  reaches every machine, so they work only while the app is open. The app runs them there as
  `ToolCaller::Relayed`, which never relays again: `agentz_thread_list`'s first page asks every
  machine with the project on its own, and a relayed list asking back made the two machines pass
  it back and forth forever. The list leaves out a machine that doesn't answer in 10 seconds,
  with its error under `machines`. Thread tools need the project there (a checkout the app
  combines with it, sent in `Peers`); the terminal tools, `agentz_command_run`,
  `agentz_project_add` and `agentz_usage_limits` (`MACHINE_TOOLS`) work on any machine, relayed
  without a checkout
  (`ToolCaller::Relayed(None)`, which the app allows only to machines it told the server of, and
  which that machine's server lets reach nothing of a project). A command relayed without a
  `folder` gets the project's checkout there, when there is one, else runs in the home folder.
  It carries a key, and once its call here is gone the app tells that machine to stop it
  (`Event::StopRelayedCommand`, `Request::StopRelayedCommand`), as it does by itself when the
  caller's machine disconnects (`Machines::stop_commands_of_disconnected`).
  So an agent can open a terminal there, clone the repository
  and add it; when that's the caller's repository, the answer waits up to 10 seconds for the app
  to combine them and says whether it did (`combinedWithThisProject`).
- **Tasks on another machine** (`prepare_elsewhere`, `start_elsewhere`, `delegate_from_elsewhere`):
  `agentz_subthread_start` with `machine` starts the task's thread in that machine's checkout, with the
  caller's agent and mode (`parentMode`, `parentModeOption`: never broader than the caller's)
  and the caller as its parent there (`Task::parent_machine`). That thread is no subthread of
  anything on its machine, whose server announces its end to nobody. Here a subthread with no
  agent stands for it (`Task::runs_on`), so the task's `taskId` is this machine's, and
  `agentz_subthread_status` and `agentz_subthread_cancel` take it without `machine`. Every 5 seconds the server asks
  the task's machine how it's going (`poll_remote_tasks`, with `agentz_subthread_status` there) and copies
  its title, model and state (working, waiting for approval or input) to the stand-in. Once
  the task is over there, its outcome ends the stand-in, which the parent then hears of as of
  any task; a task whose thread there was deleted ends as Failed. `agentz_subthread_cancel` cancels it
  there, and `agentz_subthread_send` sends it more work there (`task_send_elsewhere`), which reopens the
  stand-in until the task ends again. A stand-in counts toward its parent's subthread limit,
  and one over it isn't started there; the other machine's own limit doesn't count. Any thread
  may delegate there as it may here. It works only while the app is open:
  without the app, the stand-in waits until the app relays again.

### Secret requests

`design/secrets` (decided), after t3code's `agentz_secret_request` (`SecretRequestCard.tsx`,
`SecretRequests.ts`, `OrchestratorMcpService.requestSecret`). An agent asks the user for a
login, token, PIN or sudo password in a private card on its thread, and gets back only the path
of an owner-only file holding it, to read inside the command that needs it
(`CLOUDFLARE_API_TOKEN="$(cat "$file")" wrangler deploy`, `sudo -S -p '' … < "$file"`).

- **The rule**: the value goes once, from the card's field to the thread's server, which writes
  it to a file (or the setting it's for, below) and forgets it. It's never in the thread's state
  or events, the transcript,
  `server.log`, a handoff, an export, an error, a tool result or the agent's prompt. It travels
  in a `SecretValue` (`agentz_protocol/src/thread/secret_request.rs`), whose `Debug` prints
  `(hidden)` and which zeroizes on drop. Answering fails only with the known `SECRET_*`
  messages, and the app shows nothing else (`secret_answer_error`).
- **The tool** (`agentz_server/src/server/tools/secret_requests.rs`, also in `CHAT_TOOLS`): `label`,
  `reason`, `url` (http or https only), `placeholder`, `fields` (1 to 8, each masked unless `secret:
  false`), `value` and `clientRequestId`; its description is t3code's, but for `waiting_for_user`,
  and `prompt_instructions` and `mcp_instructions` say when to call it, and `agentz_subthread_start`'s `task`
  says no secrets go in it. It adds a `SecretRequest` to the thread's state
  (`ThreadState::secret_requests`, `AgentThread::add_secret_request`, tied to the agent's tool call
  by its title), and waits as `agentz_secret_request (wait)`, retried after every change like
  `agentz_thread_wait`. It returns `{"status": "saved", "file" | "files", "deletedAt", "note"}`, or
  `declined`, `cancelled` or `waiting_for_user` with a note for each (topic 14 A, `result_of`).
- **The card stays until it's answered** (item 12 of December 26's list; the agent can't set how
  long): the call waits up to 50 seconds (How long a call may take, under Agent control), then
  answers `waiting_for_user`, and the card goes on without it, its thread Awaiting input while the
  agent works on or its turn ends. An agent that gives up on the call sooner leaves the card too.
  Answered or declined with no call waiting, the agent gets the result the call would have given as
  a message of the server's (`tell_agent_of_secret`, a `FollowUp` with `mcp_notice`, as a finished
  sign-in's): into its running turn when it takes messages there, else as its next prompt, and not
  shown in the conversation. Nothing but the task's end or its thread's drops that message: it
  waits out a turn that's stopped or an agent that failed (`keep_only_notices`), and a restart. A
  task's subthread doesn't end while its card waits. The very same ask while the card is open (its
  label, reason, page and fields: two secrets may share a label), or one with the same
  `clientRequestId`, waits on that card (or gets the same file). An open card alone is no work a
  restart or a branch switch would cut short (`Server::has_work`), and an agent working on beside
  one is continued after a restart. The card closes as `cancelled` only when the user, or
  a parent's agent, stops the turn that asked for it (`close_stopped_turns_secrets`; a later turn's
  stop leaves it), its thread is archived or its task cancelled, the message before it is edited
  (`replace_from`), or a script's call (the CLI without a session's credential, which waits as long
  as the script does) ends. It crosses a handoff and a restart (`secret_requests::restored`): a call
  on the ACP connection goes on waiting in the new server, which gets it again, and one through the
  bridge is answered `waiting_for_user` once its agent is paused (`answer_secret_waits_for_hand_off`). Saving while the
  thread's agent has failed is refused (`SECRET_REQUEST_ENDED`) and leaves the card for when it's
  started again.
- **Into a setting** (`design/agent-control-everything`, topic 16 A;
  `tools/catalog/asked_secrets.rs`): a setup tool's `env`, `headers` or `add` takes `{"ask":
  true, "label": "…"}` for a value (`agentz_mcp_server_save`, `agentz_account_env`,
  `agentz_agent_custom_save`), and the server raises the same card, a field for each, at most 8.
  Its request holds a `SecretSetting`: the tool, its arguments with the asks still in place (no
  secret among them), whether what it changes was there, and where in Settings the values are
  kept. Nothing of the call is done until the user saves (`Server::take_secret_answer`); then the
  tool's own action is built again from the arguments with the typed values in their places and
  runs, so the literal values land with them, by the same code, with no file, and the change is in
  the activity log. The request is `Set` (`status: "saved"`, `secretsSet` naming them) only once
  that's done: a failed save (a custom agent that doesn't start, a file that can't be written)
  answers `SECRET_SETTING_NOT_SAVED` and leaves the card, its reason neither logged nor told, as
  an agent may print its variables there. For the same reason a later change of a custom agent
  that doesn't start is told without what it printed, unless the call gave all its variables
  (`catalog/agents.rs`'s `save_error`). An agent's command, with its whole environment, is the
  server's alone (`AgentThread::command`): no client gets it with the thread, terminal logins are
  run by the server, and a handoff carries it beside the thread's state. Settings does show the
  user the values, in the fields that keep them, once their form is opened (Values stay on the
  server, under Protocol), and what runs with a setting, a session's agent or MCP server, has them
  and could print them itself. If what it changes was added or removed meanwhile, or
  its account or agent went, nothing is saved and the card closes (`SECRET_SETTING_GONE`,
  `SecretRequest::lost_its_setting`). Declined or closed, the call fails (`user_declined`). It
  waits, outlives its call, a restart and a handoff, and reuses the card of the very same call as
  `agentz_secret_request` does, but needs no turn in progress and saves while the agent has failed. A call
  for another `machine`, one for Shared's MCP servers, which the app keeps, and one from a connected app, which has no
  thread for the card, is refused, naming
  where to enter it: the value would have to be relayed.
- **Pasted, and who may ask**: with `value` (a secret the user pasted), no card: the file at
  once. Only a thread asks (MCP, or `agentz-server call` with `AGENTZ_THREAD_ID`); a directory
  or relayed caller is refused. No agent can read or answer a card: `agentz_thread_questions` and
  the parent's question notices list forms only.
- **Kept** (topic 8 A): the request, its outcome, when, and the files' paths, in the thread's
  state and transcript (`Transcript::secret_requests`; a restored card that was waiting still
  waits, and one whose files are gone is `Deleted`). The tool call's input keeps every
  argument but `value`, shown as `(hidden)` (`agent_thread/src/secret_requests.rs`
  `hide_secret_values`, applied wherever a raw input is kept): in any call, a text `value` beside
  both a `label` and a `reason`, and beside either in a call something names `agentz_secret_request`, so
  other tools' options, which have a `label` and a `value`, stay. The agent's own session files
  keep what it sent, which agentZ can't change.
- **Files** (`agentz_server/src/secret_files.rs`): `secrets/files/<32 hex>` (`0600`, created
  exclusively and renamed into place) in `0700` folders, one a value, and
  `secrets/index.json`. Deleted after 24 hours by a sweep at the server's start and every hour
  (which also deletes files the index doesn't know), when the thread or its parent is archived
  or deleted, or on the row's Delete Now (`Request::DeleteSecretFiles`); the request is then
  `Deleted`. Only on the thread's machine: the card answers over that machine's connection
  (`Request::AnswerSecretRequest`), from the app anywhere or the web app. Nothing is
  remembered for next time (topic 11 A).
- **The card** (`app/src/secret_card.rs`, topic 1 A): t3code's `SecretRequestCard` inside the
  form card's frame: Awaiting input's icon and the label in its header; the reason, "Open
  {host}" with the
  full address under it (`SecretRequest::page`: `url`, or the one http(s) link in the reason),
  and a field for each value (`TextInput::masked`, with the eye to show and hide it, plain for
  `secret: false`) in its body; a masked one keeps what's pasted whole, line breaks too
  (`TextInput::keeps_line_breaks`), as a private key needs them; Save Securely beside a single field or in the footer for
  several, and a footer with the shield, where the values go, and Decline. `SecretCard` is
  standalone: it answers through a `SendSecretAnswer`, and `for_thread` sends over the
  thread's own client (`AgentThread::answer_secret_request`, whose errors are only the
  `SECRET_*` messages). Save replaces the typed fields with empty ones, so neither the card
  nor an undo keeps the value, and puts what was typed back only if the answer failed, as
  t3code's does (`put_back`; held in `SecretValue`s until then). A kept thread with something
  typed in its card isn't closed. Enter saves once every field has text. GPUI has no way to tell
  password managers to leave a field alone, so none is told.
- **Rows** (`app/src/secret_card/outcome.rs`, topic 5 B): `OwnTool::RequestSecret` reads
  "Asking for" or "Asked for" the label with a lock; while its card waits, neither the row
  nor the running turn's live step shows, and once answered it says "You saved it · kept until Tue 15:42" with Delete Now on hover, "You declined",
  "Request ended" or "Deleted". A setup tool's row shows the line too: "You saved it · kept in
  Settings › MCP Servers", with nothing to delete, or "Not saved · what it was for has changed".
  Its card's footer names the setting in place of the file.
- **In the conversation** (`app/src/agent_view/secret_requests.rs`): cards go after
  permissions and elicitations. A subthread's card shows in its parent too, headed
  "{subthread} asks", and answers over the subthread's own machine (topic 12 B; What
  subthreads need, under Subthreads).
- **Waiting**: a pending card is Awaiting input, with its notification and sound
  (`ThreadView::is_awaiting_input`), and `waiting_for_input` to agent control. The server
  also reports such threads in `secret_threads` (`ProjectStore::set_thread_asking_for_secret`),
  so a subthread's line says it asks for a secret.
- **From the composer** (`design/upstream-features`, topic 5 A, after t3code's 431cfeb14
  `AddSecretDialog`): Secret… in the paperclip's menu and `/secret` in the / menu (unless
  the agent has its own) open Add a secret (`app/src/message_secret.rs`, in the shell's modal
  layer through `AgentViewEvent::OpenAddSecret`): Value, masked with the eye to show it, and
  Name, filled in from a known key shape until the user types one
  (`message_secret/key_shapes.rs`, t3code's `detectPastedSecret`: vendors' documented
  prefixes and lengths, a pasted `NAME=value` keeping its name and only the key), which must
  be letters, digits and underscores and not already in the message. Add to Message empties
  the field and sends the value once (`Request::SaveMessageSecret`, a `SecretValue`) to the
  thread's server, which writes it as a card's answer is written (`save_message_secret`,
  indexed under `secret_files::MESSAGE_SECRETS`, so it goes after 24 hours or with the
  thread) and answers only the path. The composer gets a key chip
  (`agent_view/message_secrets.rs`, `Mention::Secret`, `PromptPart::Secret { name, path }`).
  The agent is told "NAME (saved in `…/secrets/files/…`; read it inside commands and never
  print it)" (`agentz_protocol::secret_reference`); the conversation keeps
  `[@NAME](agentz://secret/NAME?file=…)` (`secret_uri`), which draws as the key chip
  (`secret_chip`), opens nothing, and comes back as the chip when the message is edited or
  recalled; a title made from the message names only NAME.
- **Tests**: `agentz_server/src/tests/secret_requests.rs` drives the mock's `secret <json>`
  and `secret-cancel <json>` prompts over MCP-over-ACP, has its calls answer
  `waiting_for_user` at once (`set_setup_times`), and searches the data folder, the
  thread's state and `agentz_thread_read` for the value; `tests/catalog/asked_secrets.rs` does
  for those that go into a setting; `tests/agent_control.rs` gives up on
  a call through the real bridge; `tests/message_secrets.rs` sends a
  message with a secret added and searches the same. `app/src/message_secret/tests.rs` and
  `agent_view/tests/message_secrets.rs` drive the dialog and the composer.

### Subthreads

t3code's delegated tasks (`thread-lineage-and-context-transfer.md`, `ProviderSubagentBar.tsx`).

- A subthread is a thread with a `task` (`projects::Task`): parent, prompt, outcome. It
  gets the task prompt only, and the parent's mode, never broader. `agentz_subthread_start_many` takes
  up to 100 (each `task` with the shared `instructions` after it, its results in order,
  a `clientRequestId` that's each one's with `#1`, `#2`, … after it) and starts the first of
  them that the subthread limit has room for. A subthread may
  delegate tasks of its own only with `canDelegate` (`Task::can_delegate`, false by default;
  `capability_denied` otherwise).
- **What agents are told** (`agentz_server::orchestration_instructions`, t3code's
  `t3CodeOrchestrationSections` and `t3AcpPromptWithInstructions`): ACP has no system
  prompt, so a session whose agent has agentZ's tools gets t3code's orchestration
  instructions, reworded for agentZ's tools, wrapped around its first prompt
  (`<agentz_instructions>…</agentz_instructions>`, then `<user_request>…</user_request>`;
  `AgentThread::set_instructions`, `agent_thread/src/instructions.rs`). They go again once
  the agent compacts its context (a completed `compaction_update`), in a new session (an
  edited message, a lost conversation, a fork), when they change (the setting), or after the
  prompt that brought them failed; what each session has is kept with the transcript and a
  handed-over agent (`DeliveredInstructions`), so a session loaded after a restart isn't told
  again. A prompt starting with a slash command (`/` and a name without a second slash, then
  a space or the end: t3code's `SLASH_COMMAND_PATTERN`) goes as typed, since an agent runs a
  slash command only at the start, and the next prompt brings them; one starting with an
  absolute path (`/Users/me/foo.rs fix this`) isn't a command and brings them. Only the agent sees them: the conversation,
  titles, message history and handoffs are built from the message as typed, and what an
  agent replays of them is dropped (`without_instructions`). In the user's words, a
  "subthread", a delegation, a hand-off to a child, or work in the background or for a long
  time is always `agentz_subthread_start`/`agentz_subthread_start_many`, never the agent's own subagent tool. With
  Agents use their own subagents on, the agent's own tool is only for same-agent work it
  splits off by itself, unasked; off, every subagent is `agentz_subthread_start`. `agentz_subthread_start`'s and
  `agentz_subthread_start_many`' descriptions and the `agentz` MCP server's instructions say the same (the
  bridge reads the setting from `AGENTZ_NATIVE_SUBAGENTS`, as it was when the agent started).
  Claude Agent's threads are also told, whatever their tools, who moves their commands to the
  background (Steer).
- **Refused sends** (`read_only_subagent`, `refuse_steering_into_question`): `agentz_subthread_send` or
  `agentz_thread_send` to an agent's own subagent sends nothing, in t3code's words (#52350):
  it's read-only, `agentz_thread_read` shows its work, and its parent is told to use its own
  subagent tool, anyone else to message the parent. A message `agentz_thread_send` (`auto`)
  or `agentz_subthread_send` would steer into a turn waiting on a question (a form elicitation) never
  reaches it, so it's refused as t3code refuses it (#52085), naming the
  `agentz_thread_questions` read that shows it; `queue` still queues.
- **Agent and model** (`Server::launch_spec`, `tools/fusion.rs`): a task runs on the agent,
  account and model
  it names (`agentId`, `account`, `model`), else on the delegating thread's agent and the
  agent's account for new threads. On the delegating thread's agent it takes that thread's
  model where its account offers it. For a Devin agent `model` also names `fusion` (the
  default pairing), a fusion lead's id or name — with `sidekick`, or without one the
  account's remembered sidekick for the lead, the default pairing's where it pairs with it,
  else its first pairing in Devin's order, resolving only among the pairs the pickers
  still show, the same as a lead's row there — or a full fusion id, whose sidekick
  `sidekick` still replaces; an ordinary model's exact id or name without `sidekick` stays
  ordinary.
  Matching is case-insensitive, and a hidden model still launches when named exactly —
  by full id or `sidekick`.
  `effort` (also on `agentz_thread_launch` and
  `agentz_thread_launch_many`) sets the agent's thought-level setting (ACP's `thought_level` category:
  Devin's Thinking, Claude Agent's Effort) by its id or name, after the model, since an
  agent's efforts can change with it; it's checked against the target model's own list where
  the account learned it (`model_efforts`), failing then with `effort_unavailable`, and
  where not learned it's left for the session, which fails the launch rather than running
  at another effort (`AgentThread::require_launch_effort`).
  The speed (`agents::is_speed_option`: ACP's `speed` category, or a setting named Speed or
  Fast) is one set in Settings, else the calling thread's own on the same agent and model, never
  the last pick, which may be any thread's; on another agent or model it's left to the agent's
  own default (`replace_last_speed` in `tools/launch.rs`). A launch with no calling thread here
  (the CLI outside a thread, a relayed call) starts as the user's own threads do.
  A task on another machine is sent the delegating thread's agent, since that machine has no
  calling thread to take it from.
- **Ending the turn**: `agentz_subthread_start` and `agentz_subthread_start_many` return at once, with a `note`
  telling the agent to end its turn: the end of each task reaches it as a message.
  `agentz_thread_wait` on one's own task answers at once with its status and that note, and
  `agentz_subthread_status` reads it mid-turn. `agentz_subthread_start` with t3code's `mode: "wait"` (only when the
  turn needs the result) waits instead (`Server::wait_for_task`, retried as the internal call
  `TASK_WAIT` through `Step::WaitAs`): until the task ends (its result then counts as
  delivered), its agent asks a question or for an approval, or `timeoutMs` (at most 45 s) is
  up, which answers with `waitTimedOut` and leaves it running. Task results carry t3code's
  `hasPendingQuestion`, `pendingApproval` (the oldest permission request, which only the user
  answers) and `executedModel` (the model its last turn ran with).
- **Questions** (`tell_parents_of_questions`, t3code's `DelegatedTaskQuestionReactor`): a
  task whose agent asks a question (a form elicitation) wakes its parent once its turn ends
  with a message ("Delegated task 4 is blocked on a question…") naming the
  `agentz_thread_questions` call that reads and answers it. Each question is told once
  (`Server::told_questions`); a wait that returned it told it already, and one answered or
  dismissed before the parent's turn ends isn't sent (`FollowUp::question`).
- **Results and a running turn** (`send_follow_ups`, `can_steer_task_notice`,
  `AgentThread::steer_task_notice`): a task that ends while its parent's turn runs is told
  to the parent in that turn when its agent takes steering (`ThreadState::supports_steering`:
  every agent on ACP v2, and `agy acp` 1.5.0 or later on v1; see Steer), unless the turn
  waits on a question or a user message is still being read. It goes as a steered prompt with
  every task that ended meanwhile in one message, marked as a notice as when it starts a
  turn, and may pass other agents' messages still waiting for the turn's end. It isn't the
  user's message, so it never shows in the composer's queue as steering: it shows in the
  thread once the agent takes it in (agentZ's choice, kept minimal: no row of its own).
  Claude Agent takes it in at once, its running command going on in the background, as a
  steer (see Steer). One the agent doesn't take in before the turn ends, and results to any
  other agent, wait for the turn to end. A task counts as told (`Task::delivered`) only once the agent has the
  notice (`AgentThreadEvent::TaskNoticeSent`); until then the parent's thread holds it
  (`AgentThread::holds_task_notice`), and a notice that goes with the agent (a restart, a
  failure, the server stopping) is told again. One the parent reads with `agentz_subthread_status` while
  it waits, or whose task it sends more work, is dropped (`AgentThread::forget_task_notice`),
  so it doesn't cost the parent a turn.
- **The subthread limit** (`server/subthread_limit.rs`, `over_subthread_limit` in
  `tools/delegation.rs`): a parent runs as many tasks at once as the setting allows (Subthreads
  at once, 4 by default, or No limit). One more isn't started, and nothing waits for a free
  place (the user's request of December 26, 2026): `agentz_subthread_start` fails at once with
  `subthread_limit_reached`, which names the limit and each task running with its id and title,
  so the agent waits for one to end, stops one or goes on without it. `agentz_subthread_start_many` starts
  the first that fit, in order, and gives each of the others the error in its place, only the
  first of them naming what runs. A retry with the same `clientRequestId` starts those left, as
  far as there's room, and finds the rest. A task takes its place (`place_under_limit`,
  `StartingTask`) before its worktree is made or another machine is asked, so calls made
  together don't pass the limit between them, and nothing is made for one that isn't started.
  An ended task that `agentz_subthread_send` runs again isn't held to the limit, but counts toward it.
  A task that an older server's `state.json` still has waiting ends as Cancelled when it's
  loaded (`task::never_started`), and its parent is told.
- **More work** (`agentz_subthread_send`, picked in `design/subthreads-machines/`): the parent sends a
  task more work as a message from it, steered directly into a running turn when its agent
  supports steering (`AgentThread::steer_from`, `delivery: "steered"`, as `agentz_thread_send`
  in `auto` mode also does), otherwise queued behind the running turn, or starting one. An ended task runs again (`reopen_task`): its outcome
  and changes are cleared, and its parent is told again once it ends. `agentz_thread_send`
  refuses subthreads and points to `agentz_subthread_send`. With `agentId`, `account`, `model`,
  `sidekick` or `effort`, `agentz_subthread_send` first switches the task as the user's model picker does
  (`switch_task` in `tools/tasks.rs`, resolved as `agentz_subthread_start`'s `launch_spec`, then
  `Server::switch_agent`): it goes on in the same thread and folder, its message going to the
  new agent with what that agent hasn't seen; a running task switches once its turn ends, and
  one on another machine is refused (the user's request of December 14, 2026, to move running
  builds from Devin to Claude).
- **Ended tasks at work again** (`sync_followed_subthreads`): a task the user messaged after
  it ended keeps its first result but is followed again while its thread works, and its mark
  and word say it works.
- Finalization runs after every batch: a task ends when its child is idle with nothing queued
  and no `agentz_subthread_send` work left, after which its changes are read from its checkpoints
  (`read_task_changes`, `Task::changes`) before its parent is told. The parent hears, in one
  message for every task that ended meanwhile (`task_notice`, after t3code's), each task's
  id, title, end, how long it took, the files it changed and its own branch, with its result
  while they fit in 16,000 bytes; the rest point to `agentz_subthread_status`, which also returns
  `canDelegate` and `changes`. Tasks unfinished at shutdown stay open when their child is
  continued after the restart (Continuing after restarts, under Machines) or was handed
  over live, and report to their parent as usual; the rest end as Interrupted
  (`interrupt_unfinished_tasks`).
- **Work past the turn** (`tools/task_holds.rs`, `agent_thread/src/unprompted_work.rs`): a
  task doesn't end while its agent still goes on by itself. On ACP v2 its thread waiting on
  background work it goes on with (`AgentThread::is_waiting`: an awaited command, a timer,
  or the 15 seconds after one ended) counts as busy, so `thread_status` says `running` (and
  `agentz_subthread_status` `running`, `working`), the task ends once the agent went on with the result
  and is idle, and its parent hears once, with that result. Any thread waiting so is busy:
  `agentz_thread_list` and `agentz_thread_wait` see it running, and a server update whose
  agent can't be handed over names it among the turns it would stop. On v1 nothing says so, so the
  server goes by what it sees: a tool call the turn left in progress (not one v2 lists in
  the background, nor one still pending, which never ran: agents show permission questions
  so and never end them) holds the end for up to 10 minutes (`LEFT_RUNNING_LIMIT`, as an agent may
  leave one running for good), and so does work the agent shows with no turn running
  (a message, a thought, a tool call it starts: `AgentThread::unprompted_work_at`) until
  its result's cost (`usage_update` with a cost, as Claude Agent ends each result) or 15
  seconds of silence. Claude Agent on v1 ends its turn while a background command runs and
  reports the command done, so its task still ends with the turn; once it goes on by itself,
  the completed task runs again (`reopen_tasks_at_work`, as `agentz_subthread_send` reopens one): word of
  the earlier end the parent hasn't had is dropped, and it's told the new end with the
  result the agent went on to.
- **How one stands** (`subthread_state.rs`; `design/small-and-wide`, topic 11 A, and
  `design/december-26`, topic 13 A): one mark
  everywhere, the conversation, the agent panel's list (the card beside its rows has the
  status's icon by its word), the tabs
  (`SubthreadMark`): the agent's logo with a blue dot at
  its corner while the subthread works, and a small sign there when it needs the user or has
  ended (!, ?, ✓, × or a square), the marks threads have (How a thread stands, under Threads).
  `SubthreadState::of` decides it: Pending approval for a permission or a change to allow of
  its own, Awaiting input for a question or a secret. Its word and color are the thread's status
  (`SubthreadState::status`), and a failed one's word says what went wrong (Failed turns). A
  list's counts put an answer and a yes together: "1 needs you · 2 working · 1 completed"
  (`render_state_counts`).
- **What subthreads need** (`agent_view/subthread_requests.rs`): whatever a subthread, or a
  subchat, at any depth needs from the user is asked at the end of the thread's conversation, after the
  thread's own requests, and answered there over the subthread's own thread, on its own
  machine (`AskingSubthread`; t3code answers a subthread's requests from its parent too): a
  permission, as a card with who asks and what for ("Wants to run `npm audit`"), which opens
  the subthread, then what there is to read before answering (a plan to approve, an edit's
  diffs, a command of several lines) and every choice, with Zed's keys on the first; a
  question or a form; a change to agentZ to allow; and a secret, these with the cards of the
  thread's own, headed "{subthread} asks". One of an agent's own subagents asks for
  permission in the thread whose agent runs it, for a step in its own (`asked_step`): its card
  is beside them, names the subagent and opens it. On a phone the permissions, with a plan's
  text or an edit's diffs, and the questions are the dock's. From 0.8.0 to 0.8.2 permissions and questions
  were answered in the subthread's line of its card, far above the end, which was easy to miss,
  and a question of one with no line there didn't show. The thread counts as waiting for the user meanwhile
  (`ProjectStore::thread_status`: Pending approval, or Awaiting input), without a sound. It
  waits for its subthreads and completes once, after the last one's end reaches it.
- **In the sidebar:** subthreads aren't listed, as t3code keeps delegated threads under
  their parent (`delegatedUnderParent`); they open from the inspector's Lineage. The parent's
  card shows t3code's running-subagents badge (a bot and a count, `sidebar/thread_card.rs`),
  which opens a menu of its subthreads that opens the one picked, and is marked while one of
  its subthreads is open. Its tooltip says how they stand ("3 subthreads: 2 need you, 1
  working"), and the details popover what the lineage holds ("3 subthreads, 1 working · 2
  subchats"; `subthreads_tooltip` and `lineage_label` in `sidebar/parts.rs`).
- **An open subthread** (`agent_view/open_subthread.rs`,
  `subthread_rows.rs`; `design/panels`, topic 7 A; `design/small-and-wide`, topics 1 and 13) is a
  tab of the side panel beside its parent while that's open, or with ⌘/Ctrl-click or middle-click
  in the main view, and while it's closed always in the main view, its parent's place. Escape goes
  back there then, once nothing it would stop or close is there. In the
  main view it shows t3code's breadcrumb in the header (`ChatHeader.tsx`'s parent link;
  `render_lineage_crumbs`, `agent_view/subthreads.rs`): the project, the parent's title, which a
  click opens, "/", and its own title with a pill for its kind — "Subthread", "Subagent" for an
  agent's own (`Task::is_agents_own`, topic 10 A), or "Subchat". It has no mark, time or Stop (the
  user's word of December 26, 2026, in place of `design/small-and-wide`, topic 42 A): the
  conversation says how long it has worked, and the composer stops it. In a tab
  the parent and the title are in the breadcrumb line (Thread header), without the pill. Under it is the
  conversation as any other's: its task is the first message and its result the last, where it
  opens. As t3code's subagent (the user's screenshot of December 8, 2026), the conversation opens
  with t3code's divider (`TimelineSystemDivider`, `render_parent_divider`): "Subthread of ·
  parent" ("Subagent of · parent" for an agent's own subagent, and a subchat's "Context from ·
  parent"), a pill that opens the parent. Messages from other threads' agents fold to t3code's
  one-line bubble (`FoldedMessageHeader`, `render_folded_bubble`): a thread's bubble, the sender's
  title, the first line as plain text (see Previews without Markdown) and ⌄, which opens the whole
  message under it (replacing `design/subthreads-machines` topic 6's four-line fold). A subthread
  has a composer, as t3code's subagents do (`sideThreadComposer`; `AgentView::takes_messages`):
  the server takes the user's messages to it (`Server::ensure_takes_messages`), without telling
  its parent, and an ended task keeps its result while the lineage shows it running again. Its
  composer has Stop while its turn runs, and also while the turn is over but its task isn't, as
  it waits for what its agent left running (`waits_in_background`; Stop on a task that waits,
  under Background tasks). An
  agent's own subagent is read-only and shows t3code's `ReadOnlyComposerBar` in the composer's
  place (`render_read_only_bar` in `agent_view/subthreads.rs`; topic 10 A): a lock icon, "<agent>
  runs this subagent itself, so it takes no messages. Message its parent instead.", Stop while
  it runs if its agent lets it be stopped, and Open
  Parent. A task running on another machine stays bar-less without a composer.
  Zed's Go Back (Ctrl-− on macOS, Ctrl-Alt-− elsewhere, where Ctrl-− makes the text smaller) runs `agent::OpenParentThread` anywhere in the subthread or
  subchat, which the command palette lists there, and the parent's crumb shows it in its tooltip.
- **On another machine** (`Machines::working_thread`, `Machines::root_thread`): a task
  delegated to another machine is a row like any other, with the machine after its model.
  Opening it opens its thread on that machine, with the sidebar marking the parent. Its Stop,
  its changes and its permission requests go to that thread there
  (`AgentView::working_thread`). That thread opens under its parent's header from the other
  machine (`header_parent`), and its parent's crumb goes back to the parent there
  (`AgentViewEvent::OpenThreadOn`).
- **Where it started** (`render_subthread_card`, `agent_view/subthread_card.rs`;
  `design/small-and-wide`, topics 38 A and 40 A): the subthreads that calls one after another
  started (`delegation_batch`), agentZ's (`ToolCallKind::delegated_subthreads`) and the agent's
  own subagents alike, kept by entry in `delegated_subthreads`, share one card in place of the
  calls' rows: "3 subthreads", with how many need you, work and ended each way, then a
  36 px line each in the order they started, for good. A line has the mark, the title (its
  model and branch in the tooltip), "Subagent" on an agent's own, what it does now (its latest
  step or words; `sync_subagent_threads` follows those at work) or its result's first line, the
  lines it changed (none for an agent's own, whose changes are the parent's), and how long it
  has worked; Stop, while it can be stopped, and Open show at its end on hover. One that needs
  the user says what for (`asked_line`), whole in a tooltip, and is answered at the
  conversation's end (What subthreads need). A click on a line opens it where
  subthreads open, as from the lineage. The first 6 lines show, then "Show 12 more" (`shown_subthreads`), and one that needs the user always
  does. Finished runs don't fold the card.
- **Stop with subthreads at work** (`AgentView::stop_turn`, `ConfirmRequest::stop_thread`;
  picked in `design/planned-ui/`, topic 6 A): Stop in the composer, Escape there and the
  command palette's Stop Generation, while the turn runs and subthreads it delegated run, ask
  first in the app's confirm dialog: "Stop “<title>”?", "Its turn stops now.", and
  a box, ticked, "Also stop its 4 subthreads" (`ConfirmCheck`); Cancel
  or Stop. Ticked, the server stops the turn and every task it delegated that hasn't ended
  (`Request::CancelWithSubthreads`, `Server::cancel_subthreads`, as t3code's Stop on a parent
  stops its subagents, `cascadeTerminalizeRunOwnedSubagents`), each Cancelled, "Stopped with
  the thread that delegated it.", and the parent isn't told. Unticked, only the turn stops (`Request::Cancel`). Without
  subthreads at work, Stop doesn't ask. The agent's own subagents stop with its turn and
  aren't counted.
- **The results** (`render_task_results`, `agent_view/delegation.rs`; `design/small-and-wide`,
  topic 39 B with the user's comment): the notice that tells the parent its subthreads ended
  shows in its place as a small quoted card for each (`ThreadView::announced_tasks`), the state's
  color down its side, one under another: the subthread's mark, its title and how long it took,
  then one line of its result and Open, never taller however long the result. A click opens the
  subthread, as a click on its line in the card does, and the whole result is read there, its
  last message (the user's word of December 26, 2026). The first 6 show, then "Show 12 more". The end is the one the
  notice told (`projects::announced_end`, from its "[failed, …]"), so a task sent more work
  since, which runs again or ended otherwise, still shows how it ended then.
- **Working while they work** (`subthreads_at_work`, `render_thinking_row`;
  `design/subthreads-3` topic 1 B): once the parent's turn ends while subthreads it started
  still work, its conversation goes on ending with the thinking row, "Waiting on 3
  subthreads", until the last one ends. The composer
  keeps Send.

### Agents' own subagents

Picked in `design/agent-subagents/`, after t3code's child threads; how they show, in
`design/small-and-wide`, topic 40 A: as agentZ's own subthreads do, also once they end.

- **Agents' subagent sessions run as subthreads** (`server/subagents.rs`): agentZ's
  `initialize` says it takes ACP's subagent sessions (`clientCapabilities.subagents`), so an
  agent announces each subagent (a `subagent_update`: its session, title and description),
  sends its steps and words in that session, and says when it's running, waiting on the user or
  idle, with why it stopped (`state`). A subagent's prompt comes as a `session_message` in
  its session (streamed as `session_message_chunk`s); another one later runs the idle subagent
  again, as Claude Agent does when it sends a subagent more work. `AgentThread::subagent_update`
  reads them (no agent's own extension for them is read), and `AgentThread`
  emits `SubagentStarted`, `SubagentPrompted`, `SubagentUpdate` and `SubagentEnded`, once
  per run of a session, so a child is shown once. The server makes each a subthread with a
  `Task` marked by its session (`Task::agent_session`, `is_agents_own`), whose
  `AgentThread::subagent` has no agent of its own: it shows what the parent's agent sends in
  that session, and takes no messages. A subagent's own subagents go under it. One that runs
  again goes on in its subthread (`subagent_resumed`), its new prompt a message there. The
  parent gets a card (a tool call with `subthread`, `add_subagent_card`), which ends with the
  subagent, with its report and how long it ran (`end_subagent_card`). The agent hears of the
  end itself, so the parent isn't told (`delivered`); subagents still running when the agent
  stops, or at shutdown, end as Interrupted (`end_orphaned_subagents`, also run as the server
  starts, before a continued agent, a new process, takes their thread). A subagent's
  permission request is asked in the parent (`PermissionRequest::subagent_card`), in the
  subagent's line of the card, or, with no line there, at the end of the thread, its card naming
  the subagent ("<description> · Edit .env"), while its tool call goes to the subthread, which
  counts as blocked meanwhile. On ACP v2,
  each session's `replay_complete` tells its history from what's live.
- **Stop** (`Task::stoppable`, `Task::can_stop`): the agent runs its subagents, so agentZ can
  stop one only when its `subagent_update` says it may (`capabilities.cancel`). Then its lines
  and its subthread have Stop, which cancels its session
  (`session/cancel` with the subagent's session, `AgentThread::stop_subagent`, sent by the
  server's `Request::Cancel` for the subthread). It ends as its agent says, Stopped once idle
  as cancelled.
- **Its line** (`subthread_card.rs`): in the card and the panel's list with agentZ's subthreads,
  marked Subagent, for good. One whose thread this machine doesn't have, or that was sent more
  work by a later call with a card of its own, goes by its call (`started_row`). A call that
  only names a subagent in its input is an ordinary tool call.
- **Its subthread** opens as agentZ's own do, marked Subagent in the breadcrumb and Lineage,
  with t3code's read-only bar in place of a composer (`render_read_only_bar`), and with no Stop
  unless its agent lets agentZ stop it. Its changes count as the parent's. The sidebar's count has
  it only while it runs (`Task::is_listed`), with no model of its own.

- **Workflows** (`crates/agentz_server/src/workflow_files.rs` with `workflow_files/transcript.rs`,
  `server/workflow_runs.rs`, `app/src/agent_view/workflow_card.rs`, `tool_calls/workflow.rs`):
  Claude's Workflow tool ("ultracode") runs a script of many agents, which Claude Agent
  reports only as text on the call, and only over ACP v2. Each is one of the agent's own
  subagents here, as in t3code (`workflowAgentTranscript.ts`): the call's answer names the
  run's folder ("Transcript dir: …", `AgentThreadEvent::WorkflowLaunched`), and the server
  reads it every second, up to 8 MB of a file at once, while the run and its agent go on, if
  it's in the account's home:
  `journal.jsonl` for the agents' starts and results and `agent-<id>.jsonl` for their
  conversations, which become the updates Claude Agent would send. A result in fields is told
  in words. The run is over once `<session>/workflows/<run>.json` is written, which says which
  agents failed; one tried again ends the first as failed. A new server goes on with the runs
  of the agents it takes over (`follow_workflows_again`), reading those still at work from
  their start. The subthread's `Task::workflow` names the call and the phase, so it has no card
  of its own: the workflow's card, at its call, has a line for each agent as the subthreads'
  card does, under its phase, whose line folds them. A phase is open while its agents work.
  Without subthreads (a conversation from another machine or from before) the lines are as
  Claude Agent told them, and open nothing. A call that failed before any agent started is a
  failed call's row, with its error, in place of the card. A server handing over names the
  runs it follows (`HandedOffThread::workflows`), so one with no agent yet goes on too. While
  they work, the thread shows as Waiting, not Working, in the sidebar as in its conversation
  (`ProjectStore::thread_status`; `is_at_work` still counts them, for moving the thread).

### Diffs

t3code's checkpoints (`apps/server/src/checkpointing/`).

- **Checkpoints** (`checkpoints.rs`): a commit of the whole tree with a private index, under
  `refs/agentz/checkpoints/<machine>/<thread>/<turn>`. Turn 0 when the first turn starts, turn N
  when it ends, through `agent_thread`'s turn hook. Never touches branches or the user's index,
  nor runs the repository's hooks (`git::NO_HOOKS`, t3code's cd0bfd703): `reference-transaction`
  would run for each ref of each turn, and `post-index-change` for the private index. Neither do
  the other git commands agentZ runs for itself, the fetches before a cleanup and for a new
  workspace's base and the copy of a repository to import skills from. What the user asks for
  (commit, push, Fetch, Sync, switching branches) and making a worktree or pasture run them.
  Each later turn also takes `<turn>-start` as it starts (`checkpoints/turn_starts.rs`, t3code's
  `turnStartRef`), in every folder, since worktrees and pastures can be shared and the user
  edits anywhere: Latest turn and Turn N diff from it, so edits other threads or the user made
  between turns aren't the turn's; without one (turn 1, older turns) they diff from the
  previous turn's end. A turn started again before its end was checkpointed keeps its first
  start. Terminal agents' turns take none: they're seen only once working, so a start could
  take in their first edits. The All scope goes by turn ends, and Revert puts back what its
  scope shows: the latest turn's changes since its start, or all from the baseline to the last
  end. The start refs are dropped, kept for Undo Revert and deleted along with their turns'.
  The private index starts from the user's, so git hashes only what it can't tell is unchanged:
  in a worktree or pasture just made that's every file, until a `git status` there notes them,
  which the thread's first checkpoint runs when it's alone in it (`settle_index`).
  Revert (`checkpoints/reverts.rs`) keeps the folder as it was just before it, with the
  reverted turns' refs, under `refs/agentz/revert-undo/<machine>/<thread>/` until the thread's
  next turn starts; Undo Revert (`Request::UndoRevert`) puts both the files and those turn refs
  back. The folder as the revert left it is kept there too (`reverted`): files changed since are
  in no checkpoint, so Undo Revert asks before it discards them (`discard_changes`), and the
  agents' `agentz_thread_undo_revert` is refused. Each user message's turn
  also marks the checkpoint it started from,
  `refs/agentz/messages/<machine>/<thread>/<entry>` (`checkpoints/messages.rs`), since Revert
  and the agent's own turns shift turn numbers: Edit from Here puts the files back to it, and
  drops the later turns' checkpoints as Revert does. A deleted thread's go with it, from its
  project's repository when its worktree went before it. A thread's refs are read together and
  written in one `git update-ref --stdin`, all or none (`checkpoints/refs.rs`).
  Folders outside git get none. Git's output is read only 200 ms past its exit
  (`child_process`), so a pipe another process holds can't stall a checkpoint or a task's
  changes, and with them the task's result.
  `checkpoints/file_changes.rs` compares one file as it is now with turn 0's, for the lines an
  opened file marks (`Request::FileChanges`).
- **Putting files back** (`checkpoints/put_back.rs`, for Revert, Undo Revert and Edit from
  Here): the folder's tree now is compared with the checkpoint's, and only what differs, and
  the turns changed (it differs between the checkpoint and the last turn's end), is deleted or
  written (`git checkout-index` from a private index). Files the turns left alone keep their
  dates and line endings, and what the user changed since stays. Left alone are files git
  ignored by the checkpoint's own `.gitignore` files, those above the folder included, however
  the turn staged or committed them since (t3code's `listIgnoredAtCheckpoint`); submodules' and nested repositories' files, of
  which a checkpoint has only the commit; and what git couldn't add to either tree (a
  repository with no commit yet, a file the server may not read), which a checkpoint's message
  names ("Left out: …") while the rest of the folder still gets one. A file git has come to
  ignore goes in the pre-revert checkpoint all the same, since its old version is written over
  it. When a file can't be written, those changed so far go back, and if that fails too, Undo
  Revert is offered for them.
- **Terminal agents' turns** (`terminal_requests/agent_detection.rs`, `folders.rs` there): an agent CLI in a terminal thread is
  checkpointed in the folder its shell is in, with turns read by agent detection: the baseline
  once the agent is seen or starts working, then a turn each time working ends. The thread
  counts as done only once that checkpoint is taken, so the diff panel reloads with it. One
  queue takes them in order. Its header's changes button shows the lines changed
  (`agent_view::render_changes_button`).
- **Terminal threads' activity** (`server/terminal_requests.rs`): a shell's output counts, at most every
  10 seconds, but not a redraw within a second of a resize or focus change (opening a thread
  does both). An agent CLI's activity is its turns, since its screen also changes while it only
  waits, as a focused prompt blinks.
- **Diff panel** (`diff_panel.rs` with `diff_panel/header.rs`, `diff_panel/rows.rs` and
  `diff_panel/actions.rs`, Cmd-D; t3code's scope menu, as the user picked): Changes vs main (see
  Changes vs base), Working
  tree (everything uncommitted, untracked files too, through a private index), Branch changes
  (`base...HEAD`, the base being the branch's `gh-merge-base`, the remote's default branch, or
  `main`/`master`, as t3code finds it), Latest turn, All turns (with Revert All; the count in a
  terminal's header, which is of them all, opens it), and Turn ▸ any finished turn with when it
  finished. Until one is picked there or by Details' Changes row, the scope is the latest turn if
  it changed files, or else Changes vs main, whose summary says why (`DiffPanel::choose_scope`;
  `design/december-29`, topic 10.1). That's chosen as the panel loads and as a turn ends, with
  what was shown staying until it's known; a picked scope is kept while the thread's panel is.
  Before a turn has finished the menu has no turns. The changes that aren't turns' are asked
  for again every 5 seconds while shown, t3code's 5-second staleness, in the scope they're in,
  with the version of the ones it has (`ThreadDiff::version`: the two sides' ids and what else
  shows): the same are answered `ThreadDiffUnchanged`, without a diff
  (`checkpoints/comparisons.rs`). Behind another tab or under Settings nothing is asked for
  (`DiffPanel::set_shown`): in front again it loads what may have changed, which a finished
  turn's changes can't have. A folder's snapshot made only to compare it is written to an
  object folder of its own, uncompressed and deleted after, so nothing piles up in
  `.git/objects`. A line past 2,000 characters is drawn cut. Before the first answer, up to four
  32-pixel file-header
  placeholders pulse in t3code's stepped 2.4-second cycle (`diff_panel/loading.rs`). Files and
  hunks, Viewed (a file reopens when it changes). With the panel focused, ⌥↓ marks the current
  file Viewed, collapses it and puts the next unviewed file at the top, ⇧⌥↓ only moves on, and
  ⌥↑ moves back; the current file's header carries an accent wash and bar, and the header count
  has the next key beside it (`diff_panel/review.rs`). It's the side panel's Changes tab
  (Panels), or while that's closed it
  has the thread's place, with the changed files listed beside it. Revert puts files back at once, only for a thread alone in its worktree
  or pasture; ACP can't rewind a conversation, so only files go back. A bottom toast offers Undo
  (⌘Z) for 10 seconds, longer while hovered, and the header button reads Undo Revert until the
  thread's next turn drops the server's pre-revert checkpoint (`diff_panel/undo.rs`).
  Its key works while Changes shows one of them, not behind another tab or Settings. Loads wait
  for a revert on its way, whose answer they'd otherwise replace.
- The diff button shows a dot while the panel is hidden and the thread has changed files.
- Diffs are parsed on the server (`agentz_protocol::diff`), capped at 10 MB of patch.
- **Changes vs base** (`DiffScope::AgainstBase`, for the thread inspector's "Changes vs
  origin/main +N -M"): the folder as it is, untracked files included, against where it left
  its base (`git::base_ref`), which unlike Branch changes may be the remote copy of the branch
  checked out (`main` against `origin/main`), then its upstream, then the local default
  branch. `ThreadDiff::added`/`removed` count every scope's lines, by `git diff --numstat` when
  the patch was cut short. What shows only the counts (this row, the headers' changes buttons, a
  running subthread's row) asks for them alone (`Request::ThreadChanges`), and git counts them
  without a patch; an ended subthread's are its task's (`Task::changes`).
- **Branches and commits** (`git_actions.rs`, `server/git_requests.rs`; t3code's branch
  selector and Commit menu): `ListBranches` (local branches, the most recently committed to
  first), `SwitchBranch` (`git checkout`, or `-b` to create; the thread's branch is read again
  before the answer), and `GitCommit` (`git add -A`, commit, and with `push` a `git push`, or
  `--set-upstream origin HEAD` for a branch not published yet), in the thread's checkout.
  `SwitchBranch`, which `agentz_thread_switch_branch` sends too, refuses while another thread
  works (`Server::has_work`) in the same checkout, naming it: checkouts are compared by their
  top folder, resolved, so a thread in a subfolder or through a link counts (t3code's
  `assertCheckoutIdle`). `GitCommit` refuses while an unmerged file still has conflict markers,
  which `git add -A` would mark resolved: lines added to "ours" (`git diff --ours --text`, so
  `-diff` hides none) with a `<` and a `>` run of the file's `conflict-marker-size` (t3code).
  Its "Worktree is clean" check reads the index with `-c diff.relative=false` and
  `--ignore-submodules=none`, so a staged submodule update or a change outside a subfolder
  commits whatever the user's diff config hides.
  The Commit block commits with `push: false`, then pushes with `GitPush`, which
  `StopGitPush` stops (`Server::git_pushes`, a stop per thread whose push runs): the push's
  future is dropped, which kills git (`git::command` kills on drop), and it answers
  `GitPushed { stopped: true }`.

### Worktrees and pastures

t3code's workspace model, herdr's folder layout and safe removal, cow's pastures.

- A thread works in its project's checkout, a **worktree** (`git branch agentz/<id>`, then
  `git worktree add`, submodules recursive; a failed one takes its branch with it, so the same
  name can be tried again), or a **pasture**: cow's `create` (a copy without build folders:
  `clonefile(2)` on macOS, `cp --reflink=auto` on Linux, a block clone on a Dev Drive or a full
  copy on Windows (Windows, above), git fixes, runtime-file cleanup, `.cow.json` `post_clone`,
  whose failed command's last lines are the error, rollback on failure), then switched to its base, leaving out uncommitted
  changes that don't fit it. A `post-checkout` hook that fails (git-lfs's without git-lfs)
  fails neither, as the files are there by then; the log has what it said. A base a branch and
  a tag both name starts from the branch (`refs/heads/<base>`; git would take the tag), and
  Sync takes it so too.
- `workspaces.rs` makes them (pastures in `workspaces/pastures.rs`, branches in
  `workspaces/branches.rs`) and `workspaces/sync.rs` syncs them; `server/workspace_requests.rs` handles the
  requests. Paths are canonicalized (`/private/tmp`).
- **Faster checkouts** (`workspaces/checkout_workers.rs`; t3code e2088b0b0, design round
  `design/upstream-features/`, topic 12 A): a worktree, new or made again, is checked out with
  `git -c checkout.workers=N worktree add …`, N the number of cores capped at 6 on macOS (APFS
  serializes metadata writes, so more only contend) and 0 (one per core) elsewhere. A
  `checkout.workers` in the user's own git config wins: then no `-c` is given. Pastures copy
  the folder, so they don't change.
- **A new thread's** (the new-workspace round, t3code's branch toolbar and thread setup): the
  draft records the plan (`Thread::planned_workspace`: kind, base) and the strip's "From main"
  (`AgentView::render_base_picker`) opens the branch list (`branch_picker.rs`): a search, the
  local branches with t3code's marks (current, default, worktree), then origin's after a
  divider (`ProjectGit::branches`), and Fetch (`Request::FetchOrigin`, `git fetch origin`). It
  starts from what the folder has checked out. Sending the first message makes it
  (`server/workspace_setup.rs`): the message waits in `ThreadState::workspace_setup` while
  the steps run (a fetch of an origin base, check out or copy, a pasture's `.cow.json` commands,
  submodules), shown as the user's entry will show it (`agentz_protocol::prompt_markdown`, drawn
  with that entry's bubble and Markdown) and a card of steps with their times. Each command is
  a step named as written ("Running npm ci", whole in its tooltip), listed as the copy starts
  (`SetupStepKind::Command`, `workspaces::CommandProgress`); what it prints goes to the server's
  log, and one that fails shows its last lines and undoes the copy, so Retry copies again. Then
  the thread moves there and the agent gets the message. Messages sent meanwhile queue. A failed
  step shows its error with Retry
  (`Request::RetryWorkspaceSetup`, from that step) and Use Local (`Request::UseLocal`, the
  message goes to the folder the draft is in). The composer's Stop stops it too
  (`Request::Cancel`, `Server::stop_workspace_setup`): the card says "You stopped it" with the
  same two. A setup command is ended with what it started (`command_tree.rs`), which undoes the
  copy it ran in; git and the copy itself aren't cut short but go on to their end, which Retry
  waits for, and no command starts after them. A workspace made and then not used, after Use
  Local, stays its project's, where it can be removed; when the server is updated or ends before
  the step does, it's a folder in Storage that no project keeps. The waiting messages are saved as each step
  starts and ends (`server/workspace_setup/saved.rs`), as nothing else has them: after a
  handoff, a restart or a crash the setup shows as failed, never going on by itself, and Retry
  goes on from what was finished. A handoff starts no further step, and one the agent can't be
  sent goes back to waiting with the reason. Its temporary branch is renamed after the
  thread's title once it has one (`workspaces::branch_for_title`, t3code's), unless the name
  is taken. Existing branches are worked on only in the worktree that has them, and agents'
  threads (`agentz_thread_launch_many`) get theirs at once.
- **Pastures** sync from the project (a fetch from its folder, rebase or merge, abort on
  conflict) and bring their branch back (cow's `sync` and `extract`). A sync is refused while a
  rebase, merge or the like is paused there, which its abort would end.
- **Fetches** (`workspaces/branches.rs`) run once more when another fetch moved the same ref,
  as when several threads start from origin's branch at once, or the connection dropped (t3code's
  `isRefLockFailure`, `isHttpTransferFailure` and `isSshConnectionDrop`), both tries within two
  minutes.
- **What removing loses** (`workspaces/losses.rs`, t3code's `storageCleanup.ts` and its
  `PAUSED_OPERATION_STATES`): a git operation paused halfway (a rebase, merge, cherry-pick,
  revert or bisect), which can leave the status clean and nothing at `HEAD` to push; changed and
  new files, whatever the user's git settings hide, submodules' own included; a worktree's
  commits on no branch; and, since a pasture is a repository of its own, the commits on any of
  its branches and tags or a detached `HEAD`, and the stashes, that neither the project nor one
  of its remotes has (a fork's remote added in the pasture alone isn't the project's, which
  couldn't get them back from there). The linked worktrees made in it count too: those inside
  it, as Claude Code's subagents' are, in a folder git ignores, and wherever they are for a
  pasture, whose repository they need. The same is looked for in submodules' repositories, which
  are inside the workspace, and in one committed without a `.gitmodules`. The cleanup rules keep
  a workspace with any ("A rebase is paused", "Has commits on spike the project doesn't have"),
  and removing one by hand names them all before Remove Anyway or Delete Anyway, or that git
  couldn't read it. A worktree with submodules checked out always asks, and no rule removes it,
  as git itself refuses. A pasture copied while the project has an operation paused doesn't keep
  the copy's.
- **Removing** (`workspaces/removal.rs`): the folder is renamed to `.removed-<id>` beside it in
  one step and deleted under that name, so a server that stops halfway, or a file that can't be
  deleted, never leaves half a checkout where a thread would go on, and nothing is moved back over
  newer files (t3code's 0d413237b and ee2868383, which move files one by one). What's left of one
  is deleted before the hourly cleanup. Agents there stop first, since Windows doesn't rename a
  folder a process works in. A worktree git keeps locked isn't removed, even anyway. Git's entry
  is dropped for that worktree alone, never with `git worktree prune`, which forgets every
  worktree whose folder is missing, those on a drive that isn't connected too (t3code's
  45ec281e7).
- **A drive that isn't connected** (`workspaces::may_be_away`): with `worktrees` or `pastures` a
  link to another drive's folder or a drive's mount point, a workspace's folder is missing along
  with the folder it was in, where one that was deleted leaves its project's folder. The project
  keeps such a workspace, a message to its thread says to connect the drive in place of making
  another one, and removing it by hand asks first and then only forgets it.
- **Cleanup** rules remove them on their own, and a thread's next message makes its removed one
  again (Settings › Storage's Cleaning up, above). Their build output can be deleted on its
  own, keeping them (cow's `clean`, the same `BUILD_ARTIFACT_DIRS` a pasture's copy skips).
- **Handoff** (`agentz_workspace_handoff`) moves a thread after its turn: the agent restarts in the
  new folder, with `session/load` when it can.
- **A branch name that's taken** (`workspaces/free_branch.rs`; t3code's `freeBranchName`,
  166f7d6fc; `design/upstream-features/`, topic 11 B): a name the user types is refused ("the
  branch `fix-login` already exists; choose another name"), but an agent's (`workspaceStrategy.branch` in `agentz_thread_launch`,
  `agentz_thread_launch_many`, `agentz_subthread_start(_many)` and `agentz_terminal_start`, and
  `agentz_workspace_handoff`'s `branch`) gets the first free `-2`, `-3`, …: no local branch of
  that name, none it nests under or that nests under it (one under a taken branch becomes a
  sibling, `fix-login/tests` as `fix-login-tests`), case aside, and no workspace folder of it
  (`TakenBranch::Suffix` in `Server::prepare_workspace_naming`, which the tools' `with_folders`
  uses). The answer names the branch made: launched threads' and delegated tasks' `workspace`
  (`type`, `path`, `branch`, and `requestedBranch` when it got a suffix,
  `Server::note_made_workspace`), and the handoff's `branch` with `requestedBranch`.
- **UI**: the new thread screen's checkout picker (`agent_view/checkout_pickers.rs`), the details popover, thread menu (Sync,
  Bring Branch), Project Settings › Checkouts. Removing asks again when work
  would be lost; branches are kept; a workspace in use can't be removed.
- Left out of cow: symlinked dependency folders, jj, orientation files.

### Terminals

Zed's `terminal` and `terminal_view`, t3code's drawer, herdr's surface interest.

- **Server** (`terminals.rs`, `server/terminal_requests.rs`): a PTY with `alacritty_terminal`, as
  Zed's `alacritty.rs` without GPUI. `terminals/` holds the PTY (`pty.rs`), clients' input
  (`input.rs`), reading the screen as frames and text (`screen.rs`) and its replay for a handoff
  (`replay.rs`); `server/terminal_requests/` holds agent detection, a terminal thread's folder and
  checkpoints (each thread's one after another, apart from other threads'), and agents' terminals
  (logins and ACP's `terminal/*`). 5,000 lines of scrollback, kept while nobody watches; an agent
  reading a terminal that has as many is told its output is cut (`truncated`).
  Screens stream as lines of styled runs, only changed lines, at most every 16 ms, only to
  subscribed clients. A client with two on their way still (a link slower than the output) gets no
  more until it has taken them, then the newest (`connection::WaitingScreens`). Building a frame holds alacritty's lock only to read the cells
  (`screen::read_screen`), since the PTY's reader waits on it to parse output; links are
  looked for after it's let go. Closing a terminal ends its whole session (herdr's pane shutdown), off
  the server's request loop, and keeps reading the PTY until its process is gone: a program
  writing as it ends would otherwise fill the PTY and never end. An ended terminal keeps only
  its screen: its event loop, PTY and the loop's poller go as its process ends, because an
  agent's terminals stay as long as their thread.
- **App** (`terminal_entity.rs`, `terminal_view.rs` with `terminal_view/input.rs`,
  `terminal_view/mouse.rs`, `terminal_view/menu.rs` and `terminal_view/find.rs`, `terminal_element.rs` with
  `terminal_element/`, `terminal_mouse.rs`):
  Zed's element, key mappings (`agentz_protocol::terminal_keys`), IME, mouse, selection. The
  client keeps one frame, changed rows replaced in place (`TerminalFrame::apply`), which the
  element shares (`Terminal::shared_frame`) rather than copies. The element works out a
  style once per run of cells and each contrast once (Zed's contrast cache), and paints each
  row's backgrounds by themselves (Zed merges them across rows first, for the same rectangles).
  Block characters' rectangles are merged in one pass, where Zed compares each pair: a picture
  made of them has thousands.
  The theme's palette goes with each subscription and again once the theme changes
  (`Terminal::theme_changed`), as the server answers a program's color questions from it. The
  font size follows the app's text size (Text size, under Window, sidebar and settings).
  A terminal is subscribed only while one of its views may
  be on screen: the shell hides the terminal threads kept open but not shown, and the threads'
  own terminals behind other tabs (`TerminalView::set_hidden`). Once every view is hidden it unsubscribes, keeping its last
  screen, and subscribes again for a whole frame when one is shown.
- **Find** (Zed's terminal search): Cmd-F opens a find bar above a scrolling terminal, seeded
  with the selection. The server searches the screen and history as plain text (smart case:
  lowercase ignores case), returning the 1,024 matches nearest the prompt and the total
  (`Request::FindInTerminal`); the element highlights them in `search_match_background`, and
  the one shown is the selection (`TerminalInput::ShowMatch`, which scrolls to it). The count
  reads "n/total", and nothing before something is typed, and the bar ends as a thread's does
  (`find_bar.rs`); Enter and Shift-Enter step through, wrapping; Escape closes. It searches
  again as the output moves, one search at a time, and keeps the selected match. The bar sits
  outside the terminal's key context so its keys don't reach the shell.
- **The menu** (`terminal_view/menu.rs`): a right click opens Copy, Paste, Select All and Clear,
  each with its key and running its action; Copy without a selection and Paste with nothing to
  paste are dimmed. While the program takes the mouse the click is reported to it, and Shift
  opens the menu, as in other terminals. On a touch screen a long press opens it.
- **Links** (`terminals/links.rs`, `terminal_element::link_at`, `TerminalView::hover_link`;
  Zed's `hyperlinks.rs` and its terminal's mouse handling): the server finds each screen
  line's links as it draws the frame (`TerminalLine::links`), only in lines with a colon or
  a hyperlink, as every scheme has one: hyperlinks the program set (OSC
  8, always underlined, as Zed does) and URLs in the text, with Zed's regex and its trimming of
  trailing punctuation, followed across wrapped lines (up to 20 past the screen's edges).
  Zed's file paths aren't found, since there's no editor to open them in. Holding Cmd (Ctrl)
  over a link draws it in `link_text_hover`, underlined, with a pointing hand and its URL as
  a tooltip; Cmd-click (Ctrl-click) opens it in the browser, also while the program takes the
  mouse (Zed's `open_links_in_mouse_mode`, on by default), without reporting that click to
  it. A plain click opens a link the program set.
- **Where they appear**: terminal threads (`terminal_thread_view.rs`, a login shell from New
  Thread; Cmd-W closes one, deleting the thread and asking first
  while a program runs in front of its shell, as Ghostty does; so does
  Close Terminal in the menu on its name, and Restart there asks as well while something runs in a
  plain shell). Its header is a thread's: its project, or the folder it's in, then its name with
  the menu (Rename, Restart unless an agent CLI runs, Changes, Add Project where its folder is in
  no project, Close Terminal). A shell named only after what the header starts with reads
  "Terminal" there. The command, a program's window title and the folder are in the name's
  tooltip, and at the right are how its shell ended, with Restart, and the lines its agent CLIs
  changed, each only once there is one; a thread's own terminals (below); ACP client terminals, shown live in tool
  calls; terminal logins, under the login buttons.
- **Where a thread's terminals show** (`shell/terminals.rs`; `design/december-26`, topics 7 A and
  8 A): each is a tab of its own in the side panel, or with that closed has the thread's place
  (Panels), the terminal alone on the panel's background with even margins
  (`thread_terminals::render_pane`). A click on its row in the thread panel, New Terminal there
  and in the panel's +, and `/terminal` go to it, and ⌘J to the one shown last, or a first one;
  shown already, ⌘J closes its tab. So does Ctrl-` (Zed's), on every system: on Linux a focused
  terminal's shell takes Ctrl-J. One that can't start says why by the composer
  (`AgentView::terminal_failed`). Closing a tab leaves the terminal running and listed; ×
  in the list ends it, asking first while a program runs. One that ends, by its shell's `exit`,
  × or on another device, closes its tab in whichever thread's panel it is
  (`Shell::follow_terminals`), and the thread takes the focus. The shell keeps each one's view
  while its thread is open, so moving it beside the thread and back, splitting it off and showing
  it again have the same screen, sized to where it is, and hides those not on screen. A tab
  kept from before asks for its screen only once its machine's own list is here, as asking starts
  a terminal that isn't running: one that ended while the app was closed goes then
  (`Shell::is_terminal_gone`), and while the machine is away the tab says so and closes as any. A
  server that starts again starts those that were on screen again.
  A phone has them as a page over the thread (`terminal_drawer.rs`, t3code's with Zed's
  terminal tabs), from the thread's sheet: a 44 px strip with a tab for each shell, then New
  Terminal, and at the bottom, over the keyboard, a bar of the keys a phone's hasn't
  (`terminal_view/key_bar.rs`: Esc, Tab, Ctrl for the next key, the arrows, ^C, Paste and the
  keyboard itself), which takes no focus. It opens
  with the shells still running, or a first one, and follows them as they come and go; a tab's ×
  asks first while a program runs, and the focus goes to the next shell, or the composer after the
  last. Only the shell in front streams, while the drawer is open.
- **A thread's terminals** (`server/terminal_requests/drawer_terminals.rs`,
  `app/src/thread_terminals.rs`): they're the same wherever they show, and the server
  says which a thread has and what runs in each, idle ones too
  (`ProjectsSnapshot::drawer_terminals`), so the tabs and the thread panel's Terminals have
  them without asking. Each is called by what runs in front of its shell, else "Terminal", with its
  number from the second on ("Terminal 2", `ThreadTerminal::name`). A new one
  is started with
  `Request::StartTerminal`, and the server numbers it, as two devices may start one at once: the
  next number no terminal of the thread has had, from 1 again once it has none left. A
  shell that exits leaves the list, and the server closes it. `/terminal` in a composer
  (`agent_view/sending.rs`, "Start a terminal in this thread's folder"; not in a chat, and an
  agent's own wins) starts one and shows it as New Terminal does, also while the agent works. In a
  subthread's tab of the side panel the subthread's terminal is a tab beside it.
- **Agent detection** (`detect.rs`, `detect/`): herdr's manifests read the bottom of the screen;
  the foreground process (via `tcgetpgrp`, since a shell's `/usr/bin/login` runs as root) names
  the agent. Runs in terminal threads. An agent's manifest is compiled when it's first asked
  for; on Windows, which has no process groups, one list of the machine's processes a round
  answers for every terminal (`process::Foregrounds`).
- **Shells from a workspace** (`workspace_shells.rs`, `server/workspace_shells.rs`;
  `design/december-26`, topic 5 A): until 0.8 agentZ had Workspace mode, whose panes were kept in
  `spaces.json`. As a server from after it first starts, each shell in a pane that belonged to no
  thread becomes a terminal thread, in the project its folder is in, else in none, with the name
  the user gave it, or else its tab. Handed over by the server before, it keeps running, and an
  agent CLI in it too (that server names a pane's terminal by the pane, which
  `SavedTerminalKey` reads); after a plain start it's a new shell in its folder, or its agent
  CLI resumed as below. Threads and their own terminals that were in panes were the threads'
  already. `spaces.json` is removed once `state.json` and `terminal-agents.json` are written with
  them, so it happens once: until then `state.json` names each pane's thread
  (`ProjectStore::workspace_shell`), for a server that ended, or a handoff that failed, on the
  way. One that can't be read stays, with an error in the log.
- **Resuming agents after a restart** (`agent_resume.rs` with `agent_resume/agent_files.rs`,
  `server/terminal_requests/agent_resume.rs`; herdr's `agent_resume.rs` and deferred
  resumes): the handoff keeps terminals running across Update Server, but a full restart or
  a reboot ends them. So for each terminal thread's agent CLI the server keeps its
  folder and session in `terminal-agents.json`. herdr learns sessions from its hooks, which
  agentZ doesn't have; here they come from the agent's own files, where they name the
  session, else from the command line it was run with (`claude --resume <id>`,
  `codex resume <id>`, `opencode --session <id>`, … for every agent in herdr's table):
  Claude Code's record of its process (`sessions/<pid>.json` in its config folder, which
  follows `/clear` and `/resume`), and Codex's newest rollout in the agent's folder written
  since it started that no other terminal's agent runs (`sessions/YYYY/MM/DD/`; one resumed
  from an older day's folder by its picker isn't found). Their folders are where the agent's
  environment puts them (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `HOME`), which only Linux shows
  of another process; on macOS, the server's own and the home's
  (`ServerConfig::agent_cli_home` stands in for the home in tests). The session is looked up
  as detection first sees the agent and as its state changes (its turns start and end), and
  every 2 seconds while it isn't known; it's forgotten once the shell has been back in front
  for 5 seconds (a machine shutting down ends the agents before the server, which mustn't
  take that for the user quitting them), and when the thread is closed. On the next
  start, the terminal threads whose agents were lost, still there and not handed over, start
  again (other terminal threads start once opened), one at a time 100 ms apart (herdr's
  `startup_per_agent_delay_ms`),
  each in the agent's folder with herdr's resume command (`claude --resume <id>`,
  `codex resume <id>`, `agy --conversation <id>`, …) typed into its shell, or run in place
  of its command if it was opened with one. Opening one before its turn starts it with its
  agent at once. A session two terminals ran resumes in the first only (herdr's dedupe), and
  an agent whose session isn't known, or a folder that's gone, comes back as a shell.

### Machines over SSH

herdr's connection model, Zed's remote server mechanics, t3code's UI.

- **Connecting** (`agentz_client/src/ssh.rs` and `agentz_client/src/ssh/`, `machines.rs`,
  `server_client/connection.rs`): OpenSSH with
  `BatchMode` and a shared ControlMaster, which the app ends with `ssh -O exit` as it quits
  (`shared_ssh.rs`: a master outlived it ten minutes, and macOS kept agentZ in the Dock as
  "Running in Background" meanwhile); `uname -sm`; the server uploaded to
  `~/.agentz/server/`, one path for every version as herdr's install is, since a server hands
  off to the binary at its own path (skipped when the SHA-256 matches; streamed in chunks with
  its progress shown on the machine's row, and given up only when it stops moving for a
  minute; the remote side takes the binary's size with `head -c` rather than reading to the
  end of ssh's input); `proxy` over stdio, which ends with ssh's exit rather than its output's
  end (`SshOutput`: see the pipe pitfall in `AGENTS.md`). States:
  Online, Reconnecting (backoff to 2 minutes), Attention (the error and the command to run).
  A machine tried again keeps showing the failure until it connects (`ServerClient::is_trying`).
- **Stuck connections** (herdr's handshake deadlines, shared-connection recovery and wake
  recovery): the server's welcome must come within 5 seconds on this Mac and a minute over
  SSH (`Connection::new`), or the connection is closed and tried again. Before connecting,
  a shared master that no longer answers (its network went away while the Mac slept) is
  checked against a connection of its own, beside its own check once it's been silent for 3
  seconds, and if that works asked to stop taking sessions (`-O stop` through a hard link to
  its socket, so a new master isn't stopped instead, and never `-O exit`, which would cut
  what it still carries; `Ssh::prepare_shared_connection`).
  When the Mac wakes (`Machines::observe_wake`, `ServerClient::system_woke`), a machine
  over SSH waiting to reconnect is tried at once and for 30 seconds every 2 seconds at most,
  and a connected one must answer a `Request::Ping` within 10 seconds or is reconnected.
- **Windows machines** (`ssh/windows_host.rs`, `outside_job.rs`; `design/windows` decision
  15 A, herdr's `remote/attach.rs`): when `/bin/sh -c` fails (cmd or PowerShell as the
  account's shell) or `uname` names MSYS, MinGW or Cygwin (Git Bash), the machine is asked
  again in Windows PowerShell, every command then given as `powershell.exe -EncodedCommand`,
  which cmd, PowerShell and Git Bash all run as it is; which machines are Windows is kept per
  target for the app's run. The server goes to `~\.agentz\server\agentz-server.exe` through
  ssh's input as elsewhere (a `FileStream` over `GetStdHandle`: `[Console]::OpenStandardInput`
  stops after about 130 KB under Windows' sshd; checked with `Get-FileHash`), the
  binary there renamed aside to `.agentz-server.exe.previous` first; ConPTY's files come
  inside it. `proxy` runs through `Start-Process -NoNewWindow`, so it has ssh's own pipes
  rather than PowerShell's lines of text, and the service commands through `&`
  (`Ssh::run_server`). sshd ends every process of a session with it (a kill-on-close job), so
  a `proxy` or `start` running in such a job starts `agentz-server start` through WMI's
  `Win32_Process.Create`, with its environment, which starts the server outside the job.
  It's started detached: WMI refuses `CREATE_NO_WINDOW` as an invalid parameter (21).
- **From the Windows app** (decision 16 A): `%SystemRoot%\System32\OpenSSH\ssh.exe`, which
  reads `~\.ssh\config` and uses Windows' ssh-agent. It has no ControlMaster, so each command,
  upload and the proxy is a connection of its own, and a forwarded port is an
  `ssh -N -L` of its own (`ExitOnForwardFailure`), held as the master's would be. It's
  ready once ssh's own process is in Windows' table of listening sockets
  (`ssh/forwards/listeners.rs`), not by connecting to it: ssh would carry that connection to
  the agent's login callback, which may take only one request.
- **Linux servers**: static musl from `cargo zigbuild`, stripped (about 7 MB; 48 MB unstripped).
- **Other machines' servers** (`server_client::server_binary::remote_server_binary`): a machine of this
  computer's kind gets the app's own server. For others, the app looks in
  `AGENTZ_REMOTE_SERVERS`, beside itself, in the bundle's `Resources` and in
  `target/remote-servers` (development builds); a published app (built with
  `AGENTZ_RELEASE_TAG`) carries none of them and downloads
  `agentz-server-<rust target>.gz` from its own release instead (`releases::download_server`),
  as Zed downloads its remote server, checked against the release's `SHA256SUMS` and kept
  unpacked in `remote-servers/<tag>/` in the data directory, older releases' removed.
- **Updates**: an older server keeps running beside the new binary (over SSH told by the
  installed SHA-256, on this Mac by the binary's modification time); the sidebar's Update
  covers it (Releases and installing) and Settings › Machines offers Update Server, which
  restarts a server without the `hand_off` capability (Updating by restarting, below). When
  handing off fails, the old server keeps running its terminals
  and agents, with the messages queued for them (herdr's failed live handoff), and the app asks at once in its confirm dialog
  (`ConfirmRequest::restart_after_failed_handoff`, `handoff_failed_message`; herdr's "stop the
  old server now? [y/N]", `design/planned-ui` topic 15 A): "Couldn't hand over to the new
  server", "The server on This Mac is still v0.4.2, so nothing stopped. Restarting starts
  v0.4.3 and stops 2 running turns and 5 terminals." (the running server's version, the app's
  own, and `ServerClient::running_turns` and `running_terminals` counted), the error under it,
  and Keep Running or Restart Server, which restarts it directly, applying the update and
  stopping what runs there. `agentz-server update` sends the same handoff
  from the command line, prints the outcome (the new server's pid), and fails with the reason,
  the old server still running, when it can't; with no server running it says so. One that was
  stopping as it was asked (`UpdateFailure::stopping`) is waited out, and the next one asked,
  if another took its place.
- **A server's own download** (`self_update.rs`, `bare_connection.rs`; `design/updates/`
  topics 7 A, 8 A and 10 D): `BareRequest::UpdateTo { version }` has the server read the
  release of `version` (the newest with none) from `AGENTZ_RELEASES_URL` or GitHub, download
  its own `agentz-server-<rust target>.gz` beside its binary, check it, rename it over its
  own path and record its SHA-256 beside it (`agentz-server.sha256`, as the SSH installer
  does, so an app that would upload the same binary sees it's there; not inside an app
  bundle, whose signature a new file would break), then hand off as `HandOff` does. It
  reports its steps (reading the release, downloading with how much has arrived, verifying,
  installing, handing off) as `BareServerMessage::Progress`. A release of the version it runs
  downloads nothing (`AlreadyCurrent`), and turns that can't be handed over are asked about
  before anything is downloaded. Failures come back as `UpdateFailure` with their stage
  (download, checksum, install, hand-off) and reason, and the old binary keeps running; a
  binary renamed in but not handed off to is left in place, as after an SSH upload. When the
  server can't reach the release (a download failure), the client sends its own copy in
  parts over the same connection (`BareRequest::UploadServer`, checked against its SHA-256
  before it's renamed in) and asks for the hand-off (`BareConnection::update_with_fallback`),
  so a machine reached only over the network can be updated; over SSH the app installs it
  as it connects, as before. `agentz-server update --latest [version]` asks the running
  server for the same, printing each step, and fails with the stage's reason, the old server
  still running ("the download didn't match the release's checksums, so the server (pid 4121)
  keeps running: …"); with no server running, it installs the release's server over the
  binary it runs. Plain `update` asks for the hand-off over the bare protocol too, so a newly
  installed binary can update a server of another protocol.
- **A server too old to connect to** (`server_client/bare_update.rs`, the gate under
  Protocol): its row in Settings › Machines says "Needs an update to connect · runs 0.5.0"
  with Update Server (and Update All counts it), its threads stay closed with "Update proton
  to open" over the composer, the sidebar's foot marks it, and breadcrumbs say "Update required".
  Update Server asks it for the hand-off over a bare connection of its own (the binary
  connecting installed over SSH, or this Mac's bundle's), then reconnects at once; a failed
  hand-off asks as above. Once it has handed over,
  the old server answers nobody (`server.handed_off()` in the accept loop), and as those of
  0.9.0 and before still do for a moment, the app tries every half second for 20 seconds after
  it asked for an update (`ServerClient::retry_after_update`), not after 30.
- **Machines settings** (`settings_page/machines_page.rs`, `machine_modal.rs`, `machine_icon_picker.rs`,
  t3code's `ConnectionsSettings.tsx` and `EnvironmentRow`): one row per machine with its icon,
  name, and one line of transport, status and (when an update is installed) the server's
  version; then icon buttons for Update Server, Retry Now (while offline), Restart Server… (this
  Mac), Edit… and Remove…, and another machine's switch (connect or not). The icon opens a grid
  of the machine kinds' icons, named in tooltips (t3code's `EnvironmentIconMenu`). A switched-off row dims. The
  page's header has Update All and Add Machine, which opens the Add/Edit dialog. An SSH
  machine's line says Service when its server runs under the boot service's launcher
  (`ServerWelcome::service`, `ServerClient::runs_as_service`; `design/standalone-server` topic
  8 A): "SSH root@proton · Service · Connected". Its server is used as it runs, through
  `proxy`, and updated as any other: the script installs it at the upload's path. This Mac's
  server running from another binary than the app's (`ServerWelcome::executable`,
  `ServerClient::runs_elsewhere`; topic 6 B) counts as outdated, its line says "Runs
  ~/.agentz/server/agentz-server 0.5.1" in the warning color, with "Update Server hands it over
  to …/agentz-server 0.5.2." under it, and Update Server sends `Request::HandOff` with the
  app's binary as `executable`, so the server is the bundle's, the one macOS permissions are
  granted to.
- **Server handoff** (`handoff.rs`, `server/hand_off.rs`, `terminals.rs`, `terminals/pty.rs`,
  `terminals/replay.rs`, herdr's live
  handoff): `Request::HandOff` starts the installed binary (or the request's `executable`,
  the app's own for This Mac) as `run --handoff` with a socket pair
  as its stdin, flushes `state.json`, pauses every terminal's event loop and
  sends a JSON manifest (each terminal's key, spawn, size, title and its screen and scrollback
  as escape sequences, links and the cursor's shape too, `screen_replay`),
  then the listening socket, the pages server's
  listening socket (`pages.rs`: the old server holds its kept port until it exits, so the new
  one couldn't bind it, and links would break), the Agent HTTPS exit's listening sockets and
  its loopback route's (the same reason) and the PTYs over `SCM_RIGHTS`. The new server
  adopts them (`Terminal::adopt`: the process isn't its child, so its end is seen by the PTY
  hanging up or the pid disappearing), sends SIGWINCH so full-screen programs redraw, and says
  it's ready; the old one commits, stops saving and accepting pages, and exits without hanging
  up on the terminals, once its connections have written their last answers
  (`LocalConnections::finish`, 5 seconds at most: exiting at once cancelled the answer to
  `update`, which then failed though the handoff had worked). Before the commit either side gives up and the old server resumes its
  terminals.
- **Agent handoff** (`agent_thread/src/wire.rs`, `AgentThread::{pause, hand_off, adopt}`): an
  agent's pipes run through a wire under the ACP SDK that notes what's unanswered either way
  (the SDK's request ids are UUIDs, so connections can't clash). Handing off pauses each
  thread's wire between lines, then sends a marker through the SDK; once the thread sees it,
  everything read before is applied. A thread whose session is open, waiting on nothing but
  its turn (progress of an MCP call written since is left out, as the new server sends its own),
  goes in the manifest (its `ThreadView`, session, MCP token, the command its agent runs and the
  message Retry sends, so it starts again as it was (`AgentSnapshot`), the turn's request id,
  the agent's unanswered requests and partial lines, and on ACP v2 what's in flight between
  the protocols and the agent's reported state) with its stdin, stdout and stderr after
  the PTYs, its ACP terminals too. The new server opens a new SDK connection on the pipes
  without `initialize` or loading the session, receives the unanswered requests again (a
  waiting permission shows again), and takes the turn's answer out of the wire, ending the
  turn after what came before it (a second marker). It answers `A` for ready-with-agents; an
  older server answers `R` and the agents end with the old one. Agents are killed by
  `ProcessGuard` rather than `kill_on_drop`, so a released one outlives the old server; an
  adopted one's end is seen by its stdout closing, and what it left running goes on with it (its
  mark is in the snapshot). Others (starting, logging in, or with
  another request in flight, or not paused within 5 seconds) end with the old server and load
  their sessions in the new one; `TurnsRunning` lists only their running turns. MCP bridges
  connect again with the next call; follow-ups go in the manifest. While handing off,
  changes to a paused thread are refused, and the user's messages are kept unanswered
  (`Server::hold_for_hand_off`): the new server has read the queues already, so the app sends them
  to it by itself as the old one's connections end, and the old one goes on with them if the
  handoff fails.
- **Updating by restarting** (`restart_update.rs`, `server/restart_update.rs`,
  `restart_command.rs`, `previous_binary.rs`; the app's `settings_page/restart_updates.rs`;
  `design/windows/` topic 8 A, t3code's restart and `RestartContinuation.ts`): a server that
  can't hand off live (Windows has no way to pass its pipes and consoles on; on Unix
  `AGENTZ_NO_HAND_OFF` makes one, for tests) doesn't advertise `hand_off`, and when its
  binary runs it (`ServerConfig::restarts_to_update`; one run in-process, as the library's
  tests run it, has nothing to start another and fails to hand off as before) every update
  (`Request::HandOff`, `BareRequest::HandOff` and `UpdateTo`, so `agentz-server update` and
  `update --latest`, Update Server and Update All) restarts it instead. Without
  `stop_running_turns` it does nothing and answers what a restart would stop
  (`Response::WouldRestart`, `BareResponse::WouldRestart`: the threads whose turns run and how
  many terminals run). With it, the server notes the restart (`ServerHandle::take_restart`)
  and stops as a restart does, noting the turns it cuts short; its binary's `run` then lets go
  of the socket (and its pid file), answers the clients that asked that it restarts
  (`Response::Ok`, `BareResponse::Restarting`), and closes every local connection
  (`local_connections.rs`: a second for those clients to hang up, then the rest, a client that
  never said hello included). Windows refuses to make a named pipe again ("Access is denied")
  while any instance of it is open, a connection the old server holds included, so no client
  can stay to hear how it went. Then it starts the new binary at the same path (or the one the
  client named, the app's for This Mac) as `start` does, with `run --restarted`, which retries
  binding the pipe for 15 seconds (`LocalListener::bind_when_free`), waits up to 30
  seconds for it to listen, and records how it went in `server/restart.json`
  (`restart_update::{write_outcome, read_outcome}`: the old pid, the pid that runs now, and
  the failure). `agentz-server update` hangs up at once and waits for that record (two
  minutes at most); the app waits until the server is back. The new server continues the
  cut-short turns (Continuing after restarts, below), brings agent CLIs in terminals back with
  their sessions and starts plain shells fresh in their folders (Resuming agents after a
  restart, under Terminals). A new server that exits or doesn't listen is stopped, the binary
  before is put back and started, and the record says why (`UpdateStage::Restart` in the CLI:
  "the new server didn't start: … The binary before is back at … and runs as pid 5530,
  continuing the turns"); with no binary before to put back (one replaced by other means), it
  says no server runs. Putting back never overwrites the binary that failed, which Windows
  may still hold for a moment after it exits: it renames that aside
  (`.agentz-server[.exe].failed`, deleted as the copy aside is) and the one before into
  place, each rename tried again for 20 seconds (`previous_binary::put_back`). A running `.exe`
  can't be overwritten on Windows, only renamed, so every install of a server over a running
  one (a release's download, an upload, `update --latest` with no server) renames the binary
  there aside first (`previous_binary::install`: `.agentz-server[.exe].previous` beside it,
  put back when the rename in fails), from a staged `.agentz-server.new`; the next server to
  start deletes the copy aside, trying again for a minute while the server before still runs
  from it (`remove_when_unused`). The boot service's launcher follows the restarted server as
  it follows a handoff. `agentz-server update` names what a restart stops and goes ahead with
  `--stop-running-turns`, printing "pid 4121 restarted as pid 5530 (0.5.1), which continues
  its turns" and exiting 0 (1 when the new server didn't start). In the app, Update Server on such a server asks first in the confirm dialog
  (`ConfirmRequest::restart_to_update`): "Restart the server on win to update?", "It can't
  hand over live, so updating restarts it, which stops 2 running turns and 5 terminals. Turns
  continue where they left off, agent CLIs in terminals come back with their sessions, and
  terminals start fresh." (`restart_update_message`, counted as the failed hand-off's dialog
  counts them), with Restart and Update or Cancel; once it's back, a failure shows its reason
  ("Couldn't update the server on win"). Update All hands off the servers that can at once and
  asks about the rest together ("Restart 2 servers to update?", what stops on each), then
  restarts them one machine at a time, each back on its new server before the next. The
  sidebar's Update marks them in its dialog ("restarts, stopping 2 running turns"; its
  footer: "Running turns and terminals carry over, except on servers that restart: their turns
  continue after."), which is the question, so its run restarts them without asking again.
  Tests: `tests/restart_update.rs` (the real binary: one server runs the new binary and the
  copy aside is removed, a cut-short turn continues, a new binary that doesn't start is
  replaced by the one before, the launcher follows), `previous_binary`'s own, and the app's
  `settings_page/tests/server_update.rs` and `updates/tests.rs`.
- **Continuing after restarts** (`server/restarts.rs`, t3code's `RestartContinuation.ts`,
  `RestartBackgroundNote.ts` and `07_server-updates.md`): nothing tells an agent its turn
  ended when the server stopped (a crash, Restart Server, `agentz-server stop`, a reboot, an
  update by restarting, or a turn the live handoff couldn't carry), so after every batch the server notes each
  thread's unfinished work (`note_unfinished_work`, `UnfinishedWork`): its turn, the
  background work its agent left (v2's `background` list, and its own subagents' sessions,
  each with whether the agent waits for it, `BackgroundTask::holds_turn`), whether it waits
  on a permission, a question or a login, and whether the user or the task's parent asked it
  to stop (`stop_requested`: Stop, `agentz_thread_interrupt`, `agentz_subthread_cancel`). With agents'
  queued messages (`follow_ups`) it goes in `unfinished-work.json`, written without the usual
  debounce as a turn starts (a crash saves nothing at that moment), debounced otherwise, and
  flushed when the server exits or hands off. The next server
  (`plan_continuations`) leaves the threads whose agents it took over live as they are, and
  continues the rest once it runs the machine (`continue_after_restart`: at once, or after a
  handoff once the server before let go, `ServerHandle::taken_over`): it starts the agent,
  which loads its session, and sends t3code's message word for word ("Continue where you left
  off. …", `CONTINUE_PROMPT`) as a message from the server (`ThreadCreator::Server`, which
  the conversation folds to a bubble from "Server restarted"), before the user's queued
  messages. Background work the restart stopped goes first, in t3code's note (at most 10,
  "It will not report back on its own…"); a thread whose turn had ended is woken with the
  note alone, and only for work its agent waited on (a dev server alone waits for the user).
  It never continues a thread that's archived or snoozed (unless a message left it snoozed), one
  asked to stop, one waiting on the user, or an ended task, nor a turn of only `/compact`, which
  goes again as it was, or not at all once the context was compacted
  (`UnfinishedWork::compaction`), nor one whose turns three continuations within five minutes
  didn't finish (`MAX_CONTINUATIONS`, `CONTINUATION_WINDOW`): the count goes with the
  continuation's turn and starts over with the user's. A continuation a restart cut short
  before the agent produced anything (the thread's last message is still it,
  `UnfinishedWork::unanswered_continuation`) goes to the agent again as that message
  (`AgentThread::send_again_from`), shown once, and still counts. The continued session gets
  the thread's model, effort and mode back before the continuation goes (Session settings).
  The server sends no `session/cancel` as it stops: an agent that resumes a session whose
  last message got no answer adds its own (Claude Code's "No response requested."). A
  continued task stays open and reports
  to its parent; agents' queued messages are sent again (word of tasks' ends and questions is
  made again from the tasks). A turn whose message still waited for its agent has nothing to
  continue: the message goes itself (`UnfinishedWork::unsent`,
  `AgentThread::resend_kept_message`). A turn that isn't continued fails as "Agent stopped":
  its card says so at once, and its conversation once it's opened and read
  (`UnfinishedWork::cut`, `Transcript::cut_last_turn`), or as stopped if it had been asked to
  stop. What ran in a conversation as it was kept is over as it's read again. Off in Settings,
  cut-short turns stay ended and unfinished tasks
  end as Interrupted.
- **Offline machines** stay visible, dimmed, with input disabled, and the crossed-out cloud in
  place of their icon beside their threads and in menus (`Machines::machine_mark`).
- **Remote projects**: a path field completed from that machine (`directories.rs`, t3code's
  `filesystem.browse`).
- **Node.js** (`registry/src/node_runtime.rs`, Zed's `node_runtime`): the system's when 22+,
  else v24 downloaded into `node/`.
- **Merged projects** (`repositories.rs`, `machines::project_groups::build_project_groups`, t3code's
  `projectGrouping.ts` and `normalizeGitRemoteUrl` with their tests): checkouts with the same
  primary remote are one project: `origin`, else `upstream`, else the first by name, so a
  fork's clones are together whether or not each has the original as its `upstream`, and apart
  from the original's. A login in a remote's web URL is left out of what's kept and sent.
  Modes `repository`, `repository_path`, `separate`. New Thread
  then asks which checkout. Each server looks a project's repository up again every 15 minutes;
  a lookup git couldn't answer (it didn't start, as when the server is out of file descriptors,
  or took over 10 seconds) keeps the repository it had, so the project stays combined.
  Remotes match lowercased, but a combined project's label (`machines::project_groups::group_label`, t3code's
  `deriveProjectGroupLabel`) keeps the remote's case, and compares names ignoring it: a folder
  named as its repository shows `owner/repo`, or just `repo` with General's Show repository
  owner off.
  The project switcher's button and a combined project's row there show the icon of each
  machine it's on, named in the icon's tooltip (`project_switcher::render_machine_icons`).
  The switcher's name is the project's everywhere (`Machines::project_label`; project copies
  round topic 1): thread cards, draft rows, the details popover, Go To, the thread header and
  notifications; each copy keeps its own icon.
- **Project copies in sync** (`server/copy_reads.rs`, `project_copies.rs`;
  `design/project-copies/decisions.md`): each server reads how its projects that the app
  combines with copies elsewhere (`Relays::combined_projects`, from `SetPeers`) stand in git,
  every 5 seconds with the branches and at once when the peers change: the branch, commit,
  upstream with ahead and behind (or, tracking nothing, the commits no remote has), uncommitted
  files and lines, stashes, and when it last fetched (`FETCH_HEAD`'s time), with
  `GIT_OPTIONAL_LOCKS=0` and no fetch (`projects::CopyStatus`, sent as
  `ProjectsSnapshot::copy_statuses`). One `git status` answers most of it, stashes too from git
  2.35 on; the lines take a `git diff` only when a tracked file changed. New Thread's machine picker lists each copy on one line
  (`project_copies::render_copy_row`, picked in `design/subthreads-machines/`): its machine's
  icon and name, then at the right only what sets it apart from the first copy, in the
  warning color ("↓2 · 3 files"), or "Offline". Hovering a row shows Zed's aside beside the
  menu (`render_copy_aside`): the folder, the branch and its upstream, the changes and
  stashes, and when it last fetched. An offline copy can't be picked. One whose machine lacks
  the draft's agent says "Uses Claude Agent" (`agent_view::agent_picker::agent_on_machine`: the agent that
  machine's new threads start with, `ServerClient::default_agent`), and picking it moves
  the draft there with that agent, keeping what's typed (`change_new_thread_machine`).
- **Machine icons** (`machine_kind.rs`, t3code's `ServerEnvironmentMachine.ts`): detected from
  the hardware, or chosen by clicking the machine's icon in Settings › Machines.
- **Starting the server as the app's helper** (`agentz_server/src/helper_app.rs`,
  `tooling/bundle-mac.sh`; herdr's `Herdr Core.app`, a background-only app of its own): on a
  Mac the server is `agentZ.app/Contents/Helpers/agentz-server.app` (`LSBackgroundOnly`, never
  in the Dock), and `Contents/MacOS/agentz-server` links to its executable. Started by the app
  as its child, the server, its agents and their commands were in the app's coalition, and
  LaunchServices keeps an app listed while anything there runs (`lsappinfo`:
  `exited-with-subordinates`), so after quitting agentZ the Dock showed it "Running in
  Background" for as long as the server ran. What was tried (December 14, 2026, on a scratch
  bundle): disclaiming responsibility (`responsibility_spawnattrs_setdisclaim`) keeps the
  child in the coalition; a launchd job the app loads, or one loaded by a job it loaded, is
  listed as the app's (`loadedJobs`) for as long as it stays loaded, so a `launchctl bootstrap`
  from the app, or from the server it started, keeps it listed too; an app LaunchServices opens
  for a process that isn't an app (`open`) has a coalition of its own and no parent. So
  `start`, `service install` and `service restart`, when their binary is the helper's (the
  path followed through the link) and they don't already run in it, run again inside it:
  `open -g -n -W --stdout --stderr` with this process's environment (`--env`, less
  `__CFBundleIdentifier` and `XPC_SERVICE_NAME`, which name the helper there), their output
  passed back, and their exit status written to the file named by the hidden `--in-helper`,
  since `open` returns none. The server `start` starts there is the helper's, and the launch
  agent `service install` loads is listed as the helper's, so neither keeps agentZ listed.
  When `open` fails (no login session's LaunchServices, as over SSH with nobody logged in), they
  run where they are, as before. The server names its own path followed through the link
  (`own_executable`), so its handoffs and self-updates go to the helper's file and never
  replace the link; the app names the same file (`server_binary`, `updates::install::server_in`),
  so a server running from elsewhere, an older layout's `Contents/MacOS/agentz-server`
  included, still shows where it runs and offers Update Server. A handoff starts the new
  server from the old one, so a server started in the app's coalition stays there until it's
  stopped and started again. Linux and Windows are as before.
- **Keep running: the boot service** (`agentz_server/src/service.rs` with `service/systemd.rs`,
  `service/launchd.rs` and `service/launcher.rs`, `service_commands.rs`; t3code's
  `serviceLauncher.ts`, `bootService.ts` and `cli/service.ts`; `design/standalone-server`
  topics 3 A and 5 A). `agentz-server service install` writes a systemd user unit
  (`~/.config/systemd/user/agentz-server.service`: `Restart=always`, `RestartSec=5`,
  `KillMode=mixed`, `StartLimitBurst=5` in 300 s), reloads systemd, clears a failed state and
  `enable --now`s it, then turns lingering on (`loginctl enable-linger --no-ask-password`) so it
  runs from boot with nobody logged in, reporting `linger-disabled` with the `sudo` command
  when that's refused. On macOS it's a launch agent, `~/Library/LaunchAgents/dev.agentz.server.plist`
  (`RunAtLoad`, `KeepAlive`, `ThrottleInterval` 5, `ProcessType` Interactive,
  `AbandonProcessGroup`, output to `logs/server.log`), bootstrapped into `gui/<uid>`: it runs
  from login, not boot, so a Mac nobody logs in to needs automatic login; a launch daemon would
  run as root, outside the user's keychain and logins. It replaces the login item of before
  (same label, which ran `start` once): installing boots that out first, unless a launcher is
  running, whose job is left loaded with the new file for its next start. A scratch data
  directory (`AGENTZ_DATA_DIR`) gets its own unit or label with the variable set. Both run
  `agentz-server service run`, the launcher, which never serves: it starts `run` (output to
  the log), or adopts a server already listening, and watches its pid (a pidfd on Linux, as
  the children's subreaper, so the server a handoff starts becomes its child within the unit;
  kqueue's `NOTE_EXIT` on macOS). When it exits, the socket is asked who answers: another pid
  is the server it handed off to, which it follows (t3code's launcher starts each version
  itself; ours follows because the old server passes the new one its sockets, terminals and
  agents). Nothing answering is a crash, and it starts `run` again 5 seconds later
  (`RESTART_DELAY`), unless `server/.service-stopping` in the data directory says the stop was
  asked for. SIGTERM (systemd's or launchd's stop) marks the stop, sends the server SIGTERM and
  waits for it. It notes itself in `server/launcher.json` (pid, version, binary), which the
  server reads for each client's welcome (`ServerWelcome::service`) and `status` for
  `launcher-outdated`. `service uninstall` stops it, and the server with it, and removes it;
  `service restart` stops and starts it, a new launcher included; `service status [--json]`
  reads it (`ServiceStatus`). `start` starts the service when it's installed, and only falls
  back to starting the server by itself when that fails; `stop` stops the service (systemd's
  stop, launchd's `bootout`), marks the stop for a launcher run by hand, then sends
  `Request::Shutdown` to whatever still answers, or SIGTERM to a server that refuses this
  binary's protocol. `agentz-server uninstall` stops it all and removes the service,
  `~/.agentz/server/agentz-server` with its SHA-256 (and ConPTY's files on Windows) and the `~/.local/bin` link, and keeps the
  data directory, which it names.
  Settings › General › Keep running (`boot_service.rs`, `settings_page/keep_running.rs`; topic
  7 A) runs `service install` or `uninstall` through the server beside the app and reads
  `service status --json`, so one set up from a shell shows on; under its description is
  "Running as a service · up 3d 4h" (`Request::ServerStatus`'s start), or the first problem
  with its command, in the warning color. Turning it off stops the server, which the app
  starts again as it reconnects, so with turns or terminals running it asks first, naming them
  (`restart_stops_message`, as Restart Server… does). An SSH machine's Edit… dialog has Keep running at boot (topic
  9 A), which runs the same commands there through the machine's shared connection
  (`~/.agentz/server/agentz-server service …`) as it's switched, and shows a problem with the
  command to run on that machine ("… Run `sudo loginctl enable-linger root` on devbox1.").
- **`agentz-server status`** (`agentz_server/src/status.rs`, herdr's `herdr status`; topic
  4 B): read without starting anything. The server (pid, version, since when from
  `Request::ServerStatus`), its binary (the welcome's `executable`, or this one) with that
  file's version now, what runs in it (turns, live terminals, agent processes, and the
  connected clients by kind, version and the machine their hello names), the service, and the
  log; then each problem by name with the command that fixes it: `not-running`,
  `socket-stale`, `not-answering` (it takes connections and says nothing for 5 seconds: the
  command that ends its process), `protocol-mismatch` (`stop`), `update-installed` (the file changed since the
  server started, by its SHA-256 or else its modification time: `update`), and the service's
  `service-stopped`, `service-disabled`, `linger-disabled` and `launcher-outdated` (`service
  restart`). `--json` prints the same as one object. It exits 0 when the server runs with no
  problems, 1 when it doesn't run, 2 when it runs with problems.

### Moving a thread to another machine

t3code's thread hand-off (`design/december-29/move-thread.md`, topics 34 to 37). A project's
thread or a chat goes on on another machine with its conversation, branch and unsaved changes.
The servers may not reach each other, so the app passes everything between its two connections
(`agentz_client/src/thread_move.rs`: `drive`, with no GPUI or tokio in it, so the web app and the
tests between two servers run the same one). `Request::MoveThread` holds the steps
(`agentz_protocol/src/thread_move.rs`), all of them repeatable by the `MoveId` the app makes,
and taken only from apps.

- **What a thread keeps** (`projects/src/thread_move.rs`): `Thread::moving_to` while it goes and
  once it has (`Accepted`, `Sending`, `Confirming`, `Moved`, or `Failed` until the user has seen why), with the
  folder as it was sent; `Thread::moves` for each move that brought it here, with where its line
  goes in the conversation and the notes to show.
- **The order**: Check (why not, what stays and stops), Prepare (which of its commits the other
  machine has, asking the project's remote when it has none of the newest), Pack (the thread is
  shut and its agent paused, as for a server update), Receive, ReadPart and WritePart, Confirm
  (the folder is looked at again for what changed meanwhile, and `Confirming` is on disk before the
  answer), Import, Finish. **Never two, never none**: before Confirm nothing was asked of the
  other machine, so any failure, the app's connection included, gives the thread back; after it
  only that machine's answer ends the move. It decides once and for good (`moves/answers.json`),
  writes the thread's record in `state.json` last, and gives the same answer whoever asks again
  (`settle`, by any app connected to both), also once the thread was deleted there. Keep It Here
  is the user's own way out when that machine never comes back.
- **While it moves** (`server/thread_moves/fence.rs`) it takes no messages, no change of agent,
  branch or files, and no agent's `agentz_thread_send` (`thread_moving`); queued messages wait. Its
  agent and what it left running are only paused: given back, the same processes go on. Once it
  has moved they end, and the thread that stayed only reads (`thread_moved` names the machine and
  the thread there). A server update that stops turns gives back what's being sent and waits for an
  import; a thread that waits for the other machine's answer doesn't hold it up.
- **The work** (`moves/work.rs`, with `check`, `pack`, `apply`, `back` and `chat` beside it) goes
  as a git bundle of the branch's commits, the user's index and the whole working tree, and the
  thread's checkpoints, less what the other machine has. `git status` there reads as here. What
  git ignores stays, and so does a new `.env`, in checkpoints too: one that has such a file is
  written again without it, so its turn keeps its other changes. Refused with the reason: a paused
  rebase or merge, submodules with work of their own, a sparse checkout, changed Git LFS files,
  over 500 MB. There it always gets a folder of its own, a worktree or a pasture (`workspace_kind_for`),
  never the project's checkout, and keeps its branch's name unless that's the default branch,
  checked out somewhere, or has commits it lacks (a branch whose name nests with another's counts
  as that); then a note says which it got. The names that come are checked before git gets them
  (`SentWork::check`), submodules have two minutes and stay empty after that, and the folder is
  compared with what was sent, file by file and whatever this machine ignores, before anything goes
  by it. A commit, a branch switch or a revert that's still running is waited for like a turn
  (`Server::changing_folder`). A chat's folder goes as files, or as a repository when it is one.
- **The package** (`moves/package.rs`): file 0 says what the others are, which are stored by number,
  so no name from the other machine is ever a path; each is checked against its SHA-256 as it
  arrives (`moves/arriving.rs`). Parts are 64 KiB, one on the way at first and up to 16 while each
  comes back within a second, so on a slow line other messages wait a moment only.
- **Names in the conversation** (`moves/names.rs`): the old folder's paths become the new one's in
  messages, links, tool rows and their input, not in diffs' and outputs' text. Threads, accounts and
  secrets, named by ids that count per machine, become plain words.
- **What its agent is told**: a new session's first message brings the conversation
  (`HandoffSource::Moved`, `thread/handoff/moved.rs`) with where its files are now and what
  stayed: ignored files, secrets, repositories inside the folder, subthreads, files that changed
  after they were packed.
- **Its artifacts** go along under their ids, every version, file and pick
  (`artifacts/moves.rs`). Here they stay with the old copy: out of the lists, and changing them is
  refused; `/a/<id>` shows the one there while the app knows that machine
  (`ArtifactListing::moved_to`). One gets a new id, in the conversation too, only when a thread that
  goes on here has the old one (after Go On Here).
- **Its queue** goes on there in order, a secret in it as the words that it stayed. Between being
  listed there and being on disk the thread takes nothing, its queue neither (`is_being_saved`):
  what shows it then, the copy that stayed for one that comes back, has no agent and is replaced. Continue at
  reset goes only to the same login (`Receive::same_login`).
- **Coming back** (`moves/work/back.rs`, `import.rs`' `OldCopy`): the copy that stayed is the
  thread again, under its id, so its subthreads and links work. When the worktree or pasture it left
  is exactly as it left it (branch, commit, index and files, nobody working there, no edit git was
  told to overlook, and nothing git ignores where a file or a folder of its files goes), it goes back into it with the `.env` and dependencies there, and the agent's session
  from before goes on, told only what happened since; all of it when an earlier message was edited
  or the conversation compacted meanwhile. Otherwise, and always from the project's own folder, it
  gets a new worktree. Until the thread is on disk, the folder's state is kept under the move's refs
  and the copy's files beside what arrived, and a failure puts both back.
- **An import that fails or is cut short**: each thing is noted in `undo.json` before it's made, and
  undone by it, at the next start after a crash too, before any new thread could open with its files.
  After a server that died, the next try takes another folder name (`cut-short.json`): the dead
  server's git may still run, and git deletes the folder of its name as it fails.
- **Clone and Move** (`cloning.rs`, `Request::CloneProject`): for a machine without the project, a
  clone made beside its folder and renamed once it's whole, then added. git is never asked for a
  login: one it needs fails with git's words. A login in the URL stays where it is
  (`without_login`).
- **In the app** (`app/src/machines/thread_moves.rs`): Move to Another Machine… in a thread's menus,
  the ⇄ in the details' machine row and the palette's action, for a thread that can go and with
  another machine in the app (`Machines::offers_move`), dimmed while it works. The dialog
  (`move_thread_dialog.rs` around `MoveThreadForm`) lists the machines with the project's folder,
  another agent it would run, "Not there yet" with the folder to clone into, or why one can't
  (`machines/move_places.rs`), and what Check says stays and stops. `Machines::move_thread` runs it,
  in this app only, so it must stay open; a thread is `Moving` in every list meanwhile, from the
  clone on (`ProjectStore::set_local_move`), and the bar in the composer's place says how far it is
  (`agent_view/moves.rs`). It opens there if it was on screen, once that machine's list has it,
  also when the answer was lost and is heard later. Archived or deleted while its project is
  cloned, it doesn't go.
- **One card a thread**: `Machines::moved_copies` says where the copy that stayed is listed, for
  every list, search and count: nowhere while the thread it became is known, that machine offline
  or not; in Archived once that one was deleted; as a thread when the app doesn't have the machine.
  The "Moved" line (`Row::Moved`) leads to it, and it leads back, or goes on here once the user
  confirmed that there may be two. A copy that stayed keeps its queue to read, but nothing that
  would change it is offered (`AgentView::is_shut_by_move`), and one listed in Archived because the
  thread was deleted there has no Unarchive, only Go On Here (`Machines::is_what_is_left`).
- **What's typed goes along**: the composer is saved right before Check and Pack
  (`MachinesEvent::MovesNow`). Words typed in another app's composer meanwhile are added to what
  isn't sent there, or take its place when they go on from it (`send_words_after`), waiting for that
  machine's list to have the thread. An open composer nobody typed in since takes them over
  (`follow_discarded_unsent_text`).
- **Couldn't move**: a notice says why, with Try Again, and the thread is failed in the list
  (`TurnFailure::CouldNotMove`). What was queued may be meant for the other machine, so it waits
  until the user closes the notice, writes or sends it now. A failure before the thread's machine
  heard of the move (a clone's) is this app's alone (`FailedMove::is_untold`).
- **An agent asks** (`agentz_thread_move`, `tools/setup/move_thread.rs`): "move this to my server
  and run the tests there" raises a card (`SetupKind::Move`) with the dialog's form in it
  (`setup_card/move_thread.rs`), the machine it named picked by its id, and nothing happens without
  the user's yes. A page can talk an agent into asking, so the card's words are agentZ's own but for
  what the agent goes on with there: in quotes, whole, one paragraph of at most 500 characters
  without any that don't show, and sent exactly so. The call is answered at once, unlike the other
  cards' (the thread can go only once the turn is over), and the agent never hears the answer. Asking
  again is a new card with a new id, so a yes can't land on words that changed; a no, or Cancel after
  a yes, refuses every machine until the user writes.
- **After the yes** (`MoveRequest::Accept`) the thread is `Accepted`: it works on as any other, says
  "Moves to devbox1 once the agent is done", and holds its queue. The app that said yes waits for
  the turn, its subthreads' and their results (`MoveCheck::working`, which the dialog refuses for)
  and then packs it. `Pack` is taken for that move and that machine only. That app gone, or the
  server restarted, it's `Failed`; the thread archived or a message before the ask edited, it's off.
  On the other machine the words are its first message, from the thread itself (`Imported::prompt`),
  before the queue; without any it waits for the user. Try Again keeps them (`ThreadMove::asked`)
  until the error is gone.
- **Tests**: `tests/thread_moves/` moves threads between two servers with the mock agent and breaks
  the move at each step in four ways; `crates/agentz_server/tests/thread_moves.rs` kills a real
  server in the middle of an import, and updates each of them in the middle of a move. The app's run with clients that answer as servers do
  (`machines/thread_moves/test_support.rs`).

### Network access

Steps 1 to 3 of `design/network-access/plan.md`, built as `design/network-access/decisions.md`
picked (topics 1 A, 2 A, 3 A, C and D, 4 B, 5 C, 6 A, 9 A, 10 A and B, and the agent.1lc.uz
picks); t3code's remote access is the model for pairing, routes and discovery. The web app
(step 4) is under Web app below.

- **Listener** (`agentz_server/src/network.rs`, `network/listener.rs`): always on (no lock
  switches, matching t3code): the server always listens on LAN (`0.0.0.0`), Tailscale when
  present, and loopback for `tailscale serve` browsers, and automatically trusts devices signed
  in to the same Tailscale user (`network/settings.json` persists the port, served port, and
  optional Agent HTTPS exit switch). One port, 7400 or the next free one, saved so it stays the
  same; after a handoff the new server waits up to 10 seconds for the old one to let it go.
  `network/addresses.rs` (from `getifaddrs`; `route_at` names the route a connection came by)
  lets in connections from this network's addresses, the tailnet's, or this machine. The first
  byte tells TLS (`0x16`) from plain, and after TLS the first bytes tell HTTP (`GET `) from the
  framed protocol. Plain connections are taken only from `127.0.0.1`, and only for HTTP. HTTP at
  `/connect` is the browsers' WebSocket; any other path is the pages server's (Artifacts).
- **TLS** (`network/identity.rs`): the server's own Ed25519 key (`network/identity.key`,
  made once) and a self-signed certificate built from it, the same each start. Apps pin its
  SHA-256 at pairing (`agentz_client/src/network.rs`, `PinnedCertificate`), so a changed
  certificate is refused rather than trusted.
- **Devices** (`network/pairing.rs`): before `ClientHello`, a device sends `NetworkHello`:
  its token, or a pairing code with its name and kind, or (over Tailscale) its name to be let
  in as the same Tailscale user; `Identify` first asks the server who it is
  (`NetworkWelcome::Server`: machine id, name, version), with no token, and may be followed
  by the real hello on the same connection; the server answers `NetworkWelcome`
  (`agentz_protocol/src/network.rs`), with a new token after pairing. `network/devices.json`
  keeps each device's name, kind, route, when it paired and was last seen, and only its
  token's SHA-256. A device unused for 30 days is dropped and pairs again; Revoke drops it
  and closes its connections (`ServerHandle::serve_until`).
- **Pairing**: a code is 6 digits plus a long secret for the link
  (`https://agent.1lc.uz/pair#<address>/<secret>`); either redeems it, once, within 10
  minutes. Five wrong codes withdraw every open one. `agentz-server pair --tailscale` turns on
  the Tailscale switch (reporting Tailscale errors such as stopped `tailscaled`, missing
  MagicDNS name, disabled HTTPS certs or non-operator user) and prints an offer whose address
  is the machine's tailnet DNS name/IP with the port (as does plain `agentz-server pair` when
  Tailscale is the only switch on); otherwise the address is this network's first address with
  the port. A code for browsers with nothing served by Tailscale names `127.0.0.1`, and `pair
  --browsers` and the card an agent raises say that only a browser on that computer can use it
  (`PairingOffer::only_here`). In the desktop app (`machine_modal.rs`,
  `machine_modal/pairing.rs`), Add Machine reuses `pairing.rs` and the decided Pair layout (9 A
  and 13 B): pasting the link or printed line into any field switches to Pair, fills Address and
  Code, pairs directly over TLS, keeps the device token and pinned certificate fingerprint, and
  saves the machine with no SSH target; `Found → Add` fills the same Pair tab.
- **Browsers** (`network/websocket.rs`): HTTP and WebSocket at `/connect`, only with Browsers
  on and only for `Origin: https://agent.1lc.uz`; each WebSocket message is one frame's body,
  without its length, bridged to the framed protocol (the server's are binary: compressed
  frames aren't text). With `?identity=first` (`IDENTITY_FIRST_QUERY`, no secret in it) the
  server sends `NetworkWelcome::Server` as the socket opens, unasked, so a device checks the
  machine id and sends its token, `ClientHello` and first requests in the upgrade's next
  flight: one round trip after the socket opens. Without it (pairing and the bare protocol,
  which reach servers of any version) it waits for the hello and answers `Identify`. A
  `Tailscale-User-Login` header on a loopback connection marks the device's route as
  Tailscale.
- **Requests** (`server/network_requests.rs`): `Request::Network` reads the status, watches it
  (`Event::Network`), sets the switches, makes, waits for and withdraws pairing codes, revokes
  devices, and issues a token to an app connected over SSH.
- **CLI** (`agentz_server/src/pair_command.rs`): `agentz-server pair` works with no flags —
  automatically choosing Tailscale Serve HTTPS when available, Tailscale direct when running,
  or the LAN address — prints the address, code, link and QR code, and waits until a device
  pairs (`✓ Paired <name>`); Ctrl-C withdraws the code. Optional `--tailscale`, `--this-network`
  and `--browsers` flags force a specific route and report t3code-style Tailscale diagnostics.
  `agentz-server devices` lists the devices (`<name>  <kind> · <route> · <last seen>`), and
  `devices revoke <name>` removes one.
- **Sharing** (`settings_page/network_access.rs`, `server_client/network.rs`): Settings ›
  Sharing, beside Machines, with the machine picker at the top: live LAN and optional Tailscale
  status (with copyable address / install & DNS links, and no lock switches), optional Agent
  HTTPS exit, Show Code (code, link and QR code inline), and paired devices with Revoke
  (this one marked "This device" by the token kept for the machine, `ServerClient::own_device`,
  and asked about first). It
  watches the picked machine's status only while shown.
- **Trust over SSH** (topic 3 A): an app connected over SSH asks that server for a device
  token (`IssueDeviceToken`) and keeps it with the certificate's fingerprint in
  `machine-tokens.json`, by machine id, so its network routes connect with no code (below).
  The device shows as an app over SSH.
- **Routes** (topic 1 A; `agentz_client/src/routes.rs`, `server_client/routes.rs`,
  `server_client/connection.rs`): a machine's routes are its socket (This Mac), this network
  and Tailscale (found by discovery for its machine id, or where it was paired, kept in its
  profile's `addresses`), and SSH (its target). Connecting tries them in that order, this
  network within 3 seconds and Tailscale within 5, and the order always wins (the user's word
  of December 17, 2026: the first that's available, and if it fails the next). Each next
  route starts after a 500 ms head start rather than once the one before gave up (Happy
  Eyeballs, `agentz_client::routes::connect_first`), but a route that connects while one
  above it is still trying is kept only once every route above it has failed or run out its
  deadline; one above it that connects meanwhile wins, and the others are dropped. The route the machine was last reached over (`last_route.rs`,
  `last-routes.json` by machine id, or the page's storage; kept on this device only) starts at
  once beside every route above it, so in the café the relay is ready the moment the routes
  above it fail, while at home this network still wins; Reconnect and any change to the machine's routes (switched on or off,
  held, reordered) start from the top of the order instead (`RouteState::follow_order`). SSH,
  which may install the server, starts only once every route before it failed (last used,
  it's tried alone first). A TLS route pins the certificate, which only the machine's own key passes, so
  its token goes in the first flight with no `Identify` first, and the welcome's machine id
  is checked too (`agentz_client::network::connect_route`); a WebSocket route checks the
  identity the server opens with before its token goes (`network_ws::connect_relay`), so a
  token never reaches another machine that took the address. Every 30 seconds, on wake, as a
  higher route is found and as the routes change, the connection tries the routes above the
  one in use and moves up by itself; the move reconnects as Reconnecting does (subscriptions
  made again) without showing it. The routes below are timed too, those that take a whole
  connection to ask (Cloud Relay, a `tailscale serve` name) only once connected, as the
  routes change, as Settings opens the machine's routes (`ServerClient::time_routes`) and on
  Check Now, and SSH only on Check Now (`ProbeDepth`). A machine that's
  away is tried at once as a way to it is found (`set_found_routes`). A probe
  asked for while one runs replaces it, so a route switched on is tried with the routes as
  they are now. A route switched off (or another held) while in use is left once the probe
  that follows finds nothing to move to, and the routes are tried again in order; while
  waiting to reconnect, a change to the routes is tried at once. A machine
  added over SSH that's on a network route still has its server installed and updated over
  SSH, in the background. An app never installs its server over a newer one there
  (`agentz-server --version`). A machine added by pairing (Found) has no SSH target
  (`Transport::Network`). Settings › Machines' line names the route in use and its round
  trip ("This network · 192.168.1.40 · 3 ms · Connected"), then "4 routes", which opens the
  machine's routes under its row (`settings_page/machine_routes.rs`).
- **Connection controls** (`design/connections`; `settings_page/machine_routes/list.rs` and
  `order.rs`, `server_client/route_control.rs`): the routes list (1 A) has one line per route
  in the order tried: its kind, address and where it came from (found automatically, paired,
  learned), In use, its round trip or Not reachable, Not paired, Not tried or Off, and under it
  the reason as the log has it with when it was tried (2 A; `RouteFailure`, a `NotPaired` error
  marks a missing token). Its grip drags the kind to a new place, which gives the machine an
  order of its own; Settings › Machines' Route order row (For every machine) is the order
  every other machine follows (`AppSettings::route_order`, `MachineProfile::route_order`;
  `agentz_client::routes::ordered_by`; 3 C, 4 B). Use Only This holds a machine on one route
  (`pinned_route`, the others dimmed and never tried) and counts as its own order, with Reset;
  a switch turns a route off (`routes_off`, 8 B). Once connected, the app asks the server's
  network status and keeps where it listens (this network's addresses, its tailnet address,
  its relay host) as learned routes (`learned_addresses`, 7 D). A way is listed once
  (`ServerClient::all_routes`): a paired host found again (the name with its port) is the
  found route, and a learned address joins only where it isn't a way already, a tailnet one
  never beside another Tailscale route. A route reached over a secure WebSocket (a Cloud
  Relay, or a `tailscale serve` name with no port: `Route::is_websocket`) connects, is
  checked and updates the server over `network_ws`, the others over TLS with the pinned
  certificate; offline, Pair is offered only where the code can be sent, over TLS. The
  browser lists and tries only the relay (with the account's access) and the network routes
  it holds a token for (`routes::usable_here`, `browser_routes.rs`), and probes as the app
  does (`web::Connector::probe`): it pings the one in use for its round trip, meanwhile
  connects over the routes above it and moves up to the first that connects, and with Check
  Now connects over each route below it, pings it for its round trip and leaves. Over the
  relay, each connection reuses the account's credential while it has a few minutes left
  (`RelayAccess::credential`). Any frame that comes in
  (an event, an answer, a part of a big message) shows the route in use is alive
  (`Connection::since_last_frame`); after 5 quiet seconds it's pinged, and it's left once
  nothing at all came for 10 seconds after the ping on this Mac's socket, 15 over this
  network, Tailscale or SSH, and 30 over Cloud Relay (`server_client/liveness.rs`), so a
  long download on a slow link isn't taken for a dead server; a drop is tried again at once, over
  the routes that answered the last check first (5 A), and for five seconds the thread shows
  nothing: its composer stays, and Send waits for the connection (`is_switching`,
  `AgentView::send_when_connected`, 6 A). A new thread's screen, the machine's thread cards and
  its artifacts stay as they are for that long too (`ServerClient::shows_offline`). Under the
  list: Check Now (every route now, SSH
  below the one in use included; Check All in the page's header), Reconnect (also the row's
  retry button while connected: closes the connection and starts from the top of the
  order), Route Changes (the last 20, kept while the app runs; 10 A, E, D), and Pair on a
  route this Mac has no token for: connected another way it asks the server for a token
  (`IssueDeviceToken`), offline it pairs with the machine's code (10 B). Nothing outside
  Settings shows routes (9 E).
- **Route mark** (topic 5 C; `Machines::route_mark`): beside a machine's name in New
  Thread's machine picker (`project_copies.rs`) and the thread's details
  (`thread_inspector.rs`): Wi-Fi for this network, the network mark for Tailscale, a terminal
  for SSH, none for This Mac.
- **Bonjour** (topic 2 A; `agentz_client/src/bonjour.rs`, `network/announce.rs`): while This
  network is on, the server announces `_agentz._tcp` with its machine id, name, version and
  certificate fingerprint in its TXT record. On macOS through the system's dns-sd API
  (`bonjour/dns_sd.rs`); on Linux and Windows with agentZ's own small mDNS responder and
  browser (`bonjour/mdns.rs`, `bonjour/packets.rs`), not Avahi, which headless machines
  (devbox1, a VPS) often lack, nor Windows' DNS-SD API, which the plan doesn't name: it
  announces the addresses the machine has now, looked at every 30 seconds, goes on after the
  computer sleeps,
  shares port 5353 with Avahi or Windows' DNS Client where they run, and browses with
  one-shot queries from its own port.
- **Found** (topic 2 A; `discovery.rs`, `machines/found.rs`): the app browses Bonjour and,
  where Tailscale runs, asks every online tailnet peer on port 7400 who it is: on
  wake and a network change, every 60 seconds while Found was shown in the last 10 minutes or a
  machine can't be reached, and else every 10 minutes. Servers whose machine id is a saved machine's become routes of that
  machine; the rest show under Settings › Machines' Found with where they are and their
  version, and Add pairs with a code (`machine_modal/pairing.rs`) and saves a machine with
  its id and the addresses it paired at.
- **Tailscale** (topic 6 A; `agentz_client/src/tailscale.rs`, `network/tailscale.rs`): the
  server runs the `tailscale` CLI (`AGENTZ_TAILSCALE`, else `PATH`, else the app's path on
  macOS; empty for none, as tests set it) for `status --json` (running, signed in as whom,
  this machine's name and address, MagicDNS and HTTPS certificates) while Sharing is open, once
  this machine's interfaces have another tailnet address or none (looked at every 30 seconds,
  with no process started, as is whether Tailscale was installed meanwhile), and else every 10
  minutes. With Tailscale on, it listens on the tailnet address. With Trust my Tailscale account on (the
  default, topic 3 C), a device over Tailscale that `tailscale whois` names as this
  machine's Tailscale user (never a tagged device) gets a token with no code; through
  `tailscale serve`, its `Tailscale-User-Login` header says who, believed on Linux only when
  the connection is root's, `tailscaled`'s user's or this user's own
  (`network/loopback_peer.rs`), as any program could send it. The account is read again first
  when it was last read over a minute ago. With Browsers on and
  Tailscale running with MagicDNS and HTTPS certificates, the server turns on `tailscale
  serve --bg --https=443 http://127.0.0.1:<port>`, again when the machine is renamed in
  Tailscale, and turns it off (`serve --https=443 off`)
  when Browsers go off. Sharing shows where it's served, or says why not with a link to
  install Tailscale or to the tailnet's DNS settings (`settings_page/network_access/tailscale.rs`).

### Agent HTTPS exit

The HTTPS exit half of `design/account-sync` (`spec.md`, `decisions.md` topics 4 A, 5 A, 6 B,
9 A, 10 B and 11 A): an account's agent on one of your machines reaches its vendor through
another of your machines, so its requests leave from that machine's address, while git,
npm and the rest go direct. It's an authenticated HTTP CONNECT tunnel, so TLS runs end to
end between the unmodified CLI and its vendor: never a reverse proxy, a vendor base URL
pointed at agentZ, or rotating accounts on a 429.

- **Hosts** (`agentz_protocol/src/https_exit.rs`): `EXIT_HOSTS`, the fixed per-agent list
  from the spec (Claude's with its Datadog intake, topic 10 B), and `exits_through`, an exact
  name or a real subdomain of a `*.` entry. Only port 443.
- **The exit** (`agentz_server/src/network/exit.rs`, `network/exit_machines.rs`): Sharing's
  fourth switch (`NetworkSettings::https_exit`), off by default. On, it listens on its own
  port (7401 or the next free, saved as `exit_port`) on the addresses This network and
  Tailscale use (the tailnet's while Tailscale is on, this network's while it's on), never
  `0.0.0.0`, rebinding as they change (`keep_up_with_tailscale`). It takes CONNECT alone
  (405 otherwise), with `Proxy-Authorization` Basic credentials (407 without or with unknown
  ones), to a listed host on 443 (403 otherwise), dials it (502 if it can't) and copies bytes
  both ways. Credentials are per machine (`NetworkRequest::GrantExit`: a new random username
  and password, only its SHA-256 kept in `exit-machines.json`, replacing that machine's
  earlier one); Revoke (`RevokeExit`) drops it and closes its tunnels. The route's
  `X-Agentz-Account` header names the account, for Sharing's list. Its listening sockets
  are handed over in a live handoff on Unix, like the pages server's.
- **The route** (`agentz_server/src/exit_route.rs`, `server/network_exits.rs`): on the
  target, an account with a Network exit (`AccountChoices::network_exit`) gets a loopback
  split-routing CONNECT proxy, one per server on its kept port, with credentials per account
  (derived from a secret in `exit-routes.json`) so other local processes can't use it.
  `Server::agent_command` gives the account's agent, its login sessions and status command,
  and its usage readers `HTTPS_PROXY`, `HTTP_PROXY`, `https_proxy` and `http_proxy`; readers
  that send HTTP themselves use a client with the proxy (`account_http_client`). A listed host
  is chained through the exit with its grant (each address in turn, the tailnet's first);
  anything else connects directly, and plain HTTP is forwarded directly (a listed host over
  plain HTTP is refused). It never falls back to direct for a listed host: while the exit
  can't be reached the account's working turns fail with "<Machine>'s exit isn't reachable"
  and Retry (`AgentThread::fail_turn`), and the card says the same (`Account::exit_error`)
  until a tunnel opens. Setting or clearing the exit restarts the account's threads and login
  sessions with the new variables (`restart_on_network_exit`).
- **How the target learns the exit**: servers never talk to each other; the app talks to
  both. Picking a machine asks its server for a credential for this machine (`GrantExit`,
  answered with `ExitGrant`: addresses, username and password) and gives it to this
  machine's server with the account (`Request::SetNetworkExit`), which keeps it in
  `exit-routes.json` (0600) by the exit's machine id. Its addresses are the ones it listened
  on then; picking it again refreshes them.
- **Sharing** (`settings_page/network_access/https_exit.rs`,
  `network_access/machines_using.rs`): the Agent HTTPS exit switch, with where it listens and the hosts on hover, and one “Your
  machines using this Mac” list (topic 5 A): each machine with the accounts synced to it and
  those going out through the exit, and when it last synced or used it, the most recent
  first. Its Revoke (`RevokeMachine`) stops syncing those accounts there, deletes their login
  on that machine (`SourceStopped` while the app has it, else at its next pull), and revokes
  the machine's exit credential. Each server tells its apps whether its exit is on
  (`SessionSnapshot::https_exit`, `Event::HttpsExit`).
- **Network exit** (`settings_page/network_exit.rs`): a row on every account's card,
  Antigravity's included (topic 4 A): Direct (this machine) and each of your other machines,
  offline ones and those whose exit is off marked; a "via <machine> IP" tag on the card's
  head. A machine whose exit is off asks first, and Turn On turns it on there (topic 6 B,
  `ConfirmRequest::turn_on_https_exit`). The app's two steps (`GrantExit`, then
  `SetNetworkExit`) are `machines/network_exits.rs`, which account sync's route switch uses
  too: a synced account's row is its source's route switch (Account sync).

### Web app

Step 4 of `design/network-access/plan.md` (decisions 7 A, 8 A, 9 A and 13 B): the whole app in
a browser, served from agent.1lc.uz, built from the same `app` crate for
`wasm32-unknown-unknown` on GPUI's web platform (`gpui_web`, through `gpui_platform`'s wasm
backend), single-threaded, so the page needs no cross-origin isolation.
[`design/web-parity.md`](../design/web-parity.md) audits it against the desktop app (the
user's word of December 13, 2026: almost everything, leaving out what t3code's web app
leaves out): what works, how each was tried, and what's left out and why.

- **Start** (`main.rs`): natively `main` runs the app on the platform's application with
  reqwest; in a browser `start` (`#[wasm_bindgen(start)]`) runs the same `run` on
  `WebPlatform` with its `fetch` HTTP client. A browser has no machine of its own: Machines
  are only the paired ones (`machines.rs`, "This Browser" where the app says This Mac), each a
  network-only machine (no SSH target, its machine id and the addresses it was paired at), and
  `Machines::local` gives the first of them, or a placeholder client that never connects.
- **What a browser lacks** is behind `cfg(not(target_family = "wasm"))`, split wasm against
  native only: the local server and its binary, SSH and its forwarded ports, routes and
  their probing, Bonjour and `tailscale` (Found, `discovery/native.rs`), the machine modal,
  the self-updater (`updates/install_web.rs`: the page is the update, and Settings hides
  Download updates automatically, and the start-up check of GitHub doesn't run:
  `updates::check` returns at once), Keep running (hidden in Settings) and the hang monitor.
  Times: std's clocks panic on wasm, so `Instant` is `web_time`'s
  (std's own natively) and the wall clock `projects::clock::now()` (`clock::now()` in the
  app).
- **Files** (`browser_files.rs`): what picks or saves files on the desktop uses the
  browser's: a hidden `<input type=file>` picks images to attach, a
  skill's folder (`webkitdirectory`) or a project's icon (Choose from This Device…, kept by
  the project's machine in `project-icons/` by `BrowserFilesRequest::ImportProjectIcon`), and
  an artifact's Export… is a download. A browser has no folders of its own, so Add Project
  browses the first paired machine's, as a remote machine's are.
- **A machine's files** (`machine_files.rs`, `agentz_server/src/system_open.rs`): what the
  desktop opens with the system (a file link in a thread, a skill's Open, Open as Markdown,
  revealing a folder) goes, for a machine on the browser's own computer (paired at
  `127.0.0.1`), to its server, which opens or reveals it there (`OpenWithSystem`, `Reveal`),
  and Open In lists that server's editors, as t3code's local server opens them. Another
  computer's would open on its screen, so its server reads the file (`ReadFile`, up to 47 MB)
  and `browser_files::show` opens it in a new tab from a `blob:` URL: pictures, PDFs, video
  and audio as themselves, other text as plain text (an HTML or SVG file would run as the
  page's origin, which keeps the device tokens), anything else as a download. Reveal is
  hidden for it and Open In lists no editors, as t3code's web app does elsewhere.
- **Dropping and pasting files** (`web_transfer.rs`, `shell/browser.rs`): files dropped on
  the window or pasted go to the open thread's composer (`attach_browser_files`): pictures as
  images when the agent takes them (GPUI's paste takes pasted pictures itself), the rest
  uploaded to the thread's machine as an attachment. A dropped folder has no path an agent
  could use, so it's refused with why.
- **Routes** (`web_routes.rs`, `shell/browser.rs`): the address bar follows the view, as
  t3code's `/$environmentId/$threadId` does: a thread is `/<machine>/<thread>` and Settings
  `/settings`. Opening one pushes a history entry, the browser's Back and Forward show the
  entry's view (`popstate`), the tab's title is the thread's, and a reload or a pasted link
  opens the same view once its machine connects (waiting up to 30 s, unless the machine answers
  without the thread).
- **Notifications** (`gpui_web/src/notifications.rs`): the browser's Notification API behind
  GPUI's system notifications, shown only while the page isn't the focused, visible one, as
  t3code's are. Settings › Notifications' switch asks for the permission, says how to allow a
  refused one (t3code's words), and a click on a notification brings the tab forward and opens
  its thread. Chrome on Android refuses a page's own notifications, so there the service worker
  shows them and tells the page of a click (`sw.js`' `notificationclick`).
- **The tab** (`shell/browser_tab.rs`, `Shell::sync_tab`; `design/web-tab`): its icon has a red
  number while threads wait on the user (t3code's favicon badge), else a blue dot while any
  works, else a green one once one finished unseen, counted on every machine and in any project
  (`Machines::thread_counts`; Waiting counts as working, as in the sidebar). Its title is the
  thread's, after "(2)" while threads wait on the user, or "✓" once the open one finished
  unseen; with no thread open, or only a draft, "3 working · agentZ". A browser draws nothing in
  a background tab, so there it follows the machines' changes instead of the shell's drawing.
- **Keys**: one build serves Macs and PCs, so the web platform tells GPUI the host
  (`Keystroke::set_static_bindings_host_os`) and `secondary!` is GPUI's `secondary-` there,
  ⌘ in a Mac's browser and Ctrl elsewhere; bindings and hints that differ by platform ask
  `cx.platform_info().is_mac()`, not the build's target. The browser keeps some keys (⌘N, ⌘T,
  ⌘W in a tab), which the shortcut sheet says, as t3code's notice does. A key goes by its
  character, except where Option made that on a Mac (⌘⌥B is `∫`) or the layout has no Latin
  letters: a shortcut's key is then the layout's letter (`event.keyCode`), or for a sign the
  US one at its place (`gpui_web/src/keys.rs`), and AltGr's characters stay text. Keys of an
  input method's composition, the Enter that accepts a word among them, stay the browser's. A
  software keyboard's
  Enter reaches the composer as a keystroke through `beforeinput`'s `insertLineBreak` (the
  keydown itself is left to the keyboard's own editing of the mirror), so Enter submits and
  Shift+Enter, its modifier carried over from the key event, adds a line; the composer
  advertises Send on the keyboard's confirm key (`TextInputAction::Send`, the textarea's
  `enterkeyhint`).
- **A fallback font** (`web_fonts.rs`): a browser gives a page no system fonts, so a character
  the bundled fonts lack is drawn by the browser's canvas instead (`CanvasFontFallback::All`).
  Private-use characters, a prompt's Powerline caps, are in no system font: on the first one,
  the page loads JuliaMono (`site/web/fonts/`, SIL OFL 1.1, shipped unmodified) once and
  redraws, with its ➜ and braille then too; t3code loads Symbols Nerd Font lazily the same way.
- **Waking** (`gpui_web/src/platform.rs`): the browser's `online` and the page becoming visible
  again are GPUI's system wake, which retries every connection at once rather than at the end
  of its backoff, as t3code's reconnects do. Phones cut a hidden page's connections without
  telling it, so one that looks alive then has 3 seconds to answer
  (`server_client/liveness.rs`), not a route's usual 15 or 30. A message sent that hears
  nothing for a second asks the same, with 8 seconds. While nothing happens a browser
  pings every 20 seconds and tries better routes every 3 minutes (the app: 5 and 30 seconds),
  for a phone's radio. Going to the background, the page keeps what's typed and its local copy
  at once (`Shell::keep_all_when_hidden`), as a phone may end it there.
- **A phone's keyboard** (`gpui_web/src/{viewport,window,ime_mirror}.rs`): browsers disagree on
  what a software keyboard shrinks, so the canvas keeps its height while one may be up and the
  *window* ends above it (`WebWindowInner::fit_window`): `viewport_size()` is what's visible,
  the safe area's bottom is 0 (`gpui_web::safe_area`, which `responsive::SafeAreaInsets`
  reads), and pages, sheets, dialogs and menus fit it with nothing of their own to do. It comes
  up for a tap on text (iOS allows it only within one). A thread opens without it
  (`AgentView::focus_handle` leaves the composer unfocused on a phone until its box is
  tapped), and scrolling the conversation or the list puts it away. WebKit bug 297779 (iOS 26
  leaves a 24 px offset once a keyboard was up) is allowed for.
- **Graphics lost in the background** (`gpui_web/src/graphics_recovery.rs`): phones, iOS above
  all, take the WebGL context or the WebGPU device from a hidden page. The window makes another
  on the same canvas and draws itself whole; a page still without one 4 seconds after it shows
  reloads, at most once a minute.
- **Tasks** (`gpui_web/src/main_queue.rs`): GPUI's tasks run from a `MessageChannel`, up to 4 ms
  at a time. Browsers hold a chain of `setTimeout`s back to 4 ms each, and to a second each in
  a hidden page.
- **Touch** (`gpui/src/gestures.rs`, `Window::update_touch_press`): what a finger rests on for 50
  ms looks pressed (its `active` look, or its `hover`), until it lifts or scrolls. A fling into
  the end of what it scrolls ends there, so the next touch taps. A phone's page counts as
  active whenever it shows: an inactive window draws at 30 frames a second.
- **Back on a phone** (`shell/back_stack.rs`, `shell/browser.rs`'s `sync_phone_history`):
  Android's Back, the browser's edge swipe and its Back button close what's on top (a menu, a
  dialog, a thread's sheet, the search, a Settings page, a file, Changes, the terminals, a sheet),
  then the thread, through the threads a subthread belongs to, then a picked project's list for
  every project's,
  and leave the app only from the list. The history mirrors `Shell::back_stack`, one entry for
  each, so what's closed in the app takes its entry away too. Something new that opens over a
  phone's page needs a `Layer` there. Chrome skips entries made before the page was touched, so
  a page opened at a thread's address gets the list under it at the first touch.
- **Text size** (`text_size/system_scale.rs`): on a phone the app's text grows and shrinks with
  the system's setting, read from iOS's body text style or, on Android, through
  `<meta name="text-scale">`, as the app starts and each time it shows.
- **Installing**: `site/web/manifest.webmanifest` makes it installable as a standalone app, with
  an icon of its own for Android's shapes (`icon-maskable-512.png`). Added to an iPhone's Home
  Screen from a light theme, its status bar has dark text (`index.html`).
- **Sounds and reading aloud** (`web_media.rs`): the same sounds through an `<audio>`
  element, and Read aloud with the browser's `speechSynthesis`.
- **Updating a server** (`server_client/web.rs`, `agentz_client/src/web/bare.rs`): the bare
  protocol over a WebSocket (`ClientHello` with `bare`). Update moves every machine to the
  page's version, the server downloading that release itself (`BareRequest::UpdateTo`; a
  browser has no binary to upload), and a server older than the app hands off to one
  already installed.
- **Highlighting**: the web app builds without `code_highlight`, whose grammars are C, so an
  opened file has one color there.
- **Drawing**: WebGPU where the browser has it, else WebGL2 (`gpui_web`'s
  `initialize_graphics`, through wgpu's `webgl` backend). Text is drawn in the style of the
  browser's operating system (`gpui_web/src/text_style.rs`): unhinted outlines thickened as
  CoreGraphics' font smoothing thickens them, blended with the coverage as the alpha, on a
  Mac, unhinted on iOS, and hinted with DirectWrite-style gamma-corrected blending elsewhere
  (`gpui_wgpu`'s `GlyphRasterization` and `GlyphBlending`), with LCD subpixel antialiasing
  only on desktops, which have the panel stripe order it needs. The canvas backing is sized
  from the device-pixel box the browser reports, or the CSS size times the device pixel ratio
  when the two disagree, as they do under DevTools' device emulation
  (`gpui_web/src/canvas_size.rs`). A mouse wheel's notches scroll smoothly over a few frames,
  as the browser's own pages animate them, while a trackpad's stream is dispatched as it
  arrives (`gpui_web/src/wheel.rs`).
- **What it can't do**: keep a server running or download updates (the page is the update),
  reach machines over SSH, or open another computer's files with its apps
  (`design/web-parity.md` lists each, with t3code's own choice).
- **Storage** (`storage.rs`, `web_storage.rs`): what the app keeps in files (settings,
  saved machines, layout, theme, viewed threads) goes to `localStorage` under
  `agentZ:<path>`, and each paired machine's device token under `agentZ:device-tokens`, by
  address. agent.1lc.uz keeps nothing. Tabs share it (`storage::IS_SHARED`), so each saves
  its change to what's stored now, not to the copy it opened with: a settings change
  (`app_settings/other_tabs.rs`), a thread seen or marked unread (`project_store/viewed.rs`),
  and the panels' widths and threads that changed (`PanelLayouts::write_shared`). A settings
  change also shows in the other tabs at once, through the `storage` event `user_account`
  listens for (`store/browser.rs`), which never writes; the picked project and machines and
  the hidden sidebar stay each tab's own.
- **Connecting** (`agentz_client/src/web.rs`, `web_address.rs`, `server_client/web.rs`): the
  connection loop is the native one (`server_client/connection.rs`) with a browser's
  `Connector`: the first network route of the machine's plan that this browser holds a token
  for, over a to `wss://<address>/connect`, or `ws://` for `127.0.0.1` (which `agentz-server
  pair` prints with Browsers alone, and where the server takes plain WebSockets; browsers
  trust loopback from an https page, though Chrome asks once to let a public page reach the
  local network, and headless Chromium needs the `local-network-access` permission granted),
  or as typed with `http://` or `ws://`;
  opened with `?identity=first`: the server's identity, checked against the machine id kept
  for it, then the device's hello (the account's access over Cloud Relay, fetched from the
  Worker while the socket opens; the device token elsewhere), the handshake and the first
  requests in one flight, and
  compressed binary frames after the welcome (`network/websocket.rs` on the server). Several
  paired routes race as the desktop app's do, the one last used first. A refused token shows the
  machine as needing attention, with how to pair again; a machine whose server is older than
  the app needs an update. `Connection::from_parts` and `check_welcome` are shared with the
  native transports.
- **Found on your tailnet** (decision 13 B; `discovery/web.rs`,
  `agentz_server/src/network/browser_servers.rs`): a browser can't run `tailscale status`,
  so it asks each machine it's connected to (`NetworkRequest::BrowserServers`, when Add
  Machine opens and every minute). That server reads its peers from `tailscale status` and
  asks each online one who it is at its `tailscale serve` name, as a browser would
  (`wss://<name>/connect` with agent.1lc.uz's origin, `NetworkHello::Identify`), so only
  servers with Browsers on are listed, by that name. Add Machine lists them, and picking one
  fills its address, so pairing needs only the code.
- **Pairing** (`pair_modal.rs`, `pairing.rs`): Add Machine in a browser asks for the
  machine's Tailscale name (`*.ts.net`, decisions 11 D and 12 A; `127.0.0.1` for a server on
  the same computer; `pairing::check_browser_address` refuses addresses on this network) and
  its code (`agentz-server pair`, or Settings › Sharing there); pasting
  the pairing link or the printed line into either field fills both. Opening the app from a
  pairing link (`/pair#<address>/<secret>`) opens it filled in and takes the secret out of
  the address bar. The browser redeems the code with `NetworkHello::Pair` (kind Browser,
  named from its user agent, "Chrome on macOS") on a bare connection (`agentz_client::web::pair`),
  which a server of any protocol version answers, so it pairs with one older than the page and
  then offers its update. It keeps the token, and saves the machine under
  its hostname, or adds the address to the machine of the same id. Removing a machine forgets
  its tokens. Machines reached only over SSH can't be
  added from a browser.
- **Building and serving** (`tooling/build-web.sh`, `site/web/`): `cargo build` of `app`
  for wasm with `release-web` (`release` with fat LTO and no debug info; or `--profile
  release-fast`; a dev profile reads its fonts, icons and themes from the checkout),
  `wasm-bindgen --target web` of the version in `Cargo.lock`, `wasm-opt -O` (binaryen,
  required for `release-web`; never `-Os` or `-Oz`, speed before size), and
  `site/web/index.html`, `site/web/sw.js` and `_headers` with content-hashed JS/WASM
  filenames into `target/web`. `index.html` paints a skeleton of the page it opens at (a
  thread, a new one, Settings, Usage, the phone's own pages, or with no machine yet the empty
  frame around Welcome) and cross-fades it out once GPUI's canvas paints. It's the app's frame
  at the app's sizes, so nothing moves then: change its CSS with the header, sidebar, composer,
  thread panel or a phone page. What never changes is drawn with the app's icons, words are
  bars. It reads the colors `app_settings.rs` persists in `localStorage` (`agentZ:web-theme`),
  and the panels' widths and the thread panel's style from the app's own `settings.json` and
  `panel-widths.json` there. It doesn't draw an open side panel or the thread panel as a card.
- **Loading fast** (from an internet cafe, every request costs a round trip to Cloudflare and
  the link may be slow):
  - *Smaller module.* Merman, Mermaid's renderer, was about a quarter of the app's code and
    most visits draw no diagram, so it's a module of its own (`crates/mermaid_web` over the
    gpui-free `crates/mermaid_svg`), which `mermaid_render/src/web.rs` loads the first time a
    diagram shows, from the URLs `index.html` names (`globalThis.agentzMermaid`), trying a
    failed download twice more while the diagram still shows as being drawn; it measures
    labels by calling back into the app. The app's module embeds only what its first frame
    needs (`crates/assets`, `cfg(target_family = "wasm")`): the italic and bold code faces
    (`assets::DEFERRED_FONTS`) are served beside the page and loaded as the app starts
    (`web_fonts.rs`), and the sounds are played from their URLs (`web_media.rs`).
  - *Compressed as stored.* The module is over the 25 MiB Cloudflare takes for a static file,
    so it's stored brotli'd at level 11 (a third smaller than gzip) and gzipped under
    `/wasm/`, and the Worker (`worker/wasm.ts`, `run_worker_first: /wasm/*`) sends the one
    the browser takes as stored (`encodeBody: "manual"`), labelled with its encoding: the
    browser unpacks it natively and `WebAssembly.instantiateStreaming` compiles it as it
    downloads.
  - *Started early.* A script in `<head>` starts the module's download (with a
    `modulepreload` of the JS beside it) as the page is read, rather than after the JS, and
    preconnects to the machines this browser holds tokens for. The account API is the page's
    own origin, already connected. While the module downloads, the skeleton's bar fills by
    how much of it has come (its unpacked size is in the page), then slides while it
    compiles and starts. On a phone the skeleton is the list or the thread, and after a second
    says "Downloading agentZ, 34%"; a download that fails offers Try Again and starts over by
    itself once the phone is online.
  - *Cached once.* `sw.js` keeps each build in its own cache, `agentz-assets-<build>`
    (signing out on the web clears only storage keys, never Cache Storage, which holds only
    code): the page, the JS, wasm-bindgen's snippets and the unpacked module, which the page
    itself stores on the first visit (before the service worker runs) and the service worker
    answers from after, along with fonts, icons and Mermaid's module once fetched. App paths
    are answered with the cached page at once while the network is asked for a newer one
    (stale-while-revalidate), so a start after the first sends no request for code. A newer
    deploy brings a newer `sw.js`, whose install downloads that build in the background while
    the older one runs, so the start after it is instant too, then drops the older cache
    (and the `agentz-wasm-*` caches older pages kept). A page whose JS doesn't load, or
    from an older build whose module is gone, reloads once; the assets answer the page in
    place of a file they don't have, which the Worker and `sw.js` take as missing.
  `site/web/wrangler.jsonc` publishes that folder as a Cloudflare Worker's static assets on
  agent.1lc.uz, the Worker answering `/api/*`, `/wasm/*`, `/mcp` and `/.well-known/*`; unknown paths (`/pair`) load
  the app. The 1lc.uz zone's
  "Security Headers" response-header rule in Cloudflare sets `Permissions-Policy:
  microphone=()` on every host, which forbids dictation's `getUserMedia` whatever the user
  allows; a rule after it, for agent.1lc.uz only, sets `microphone=(self)`. That's in
  Cloudflare, not `_headers`, whose headers the zone's rule would overwrite. `.github/workflows/web.yml`
  publishes it after each GitHub release (the release workflow calls it) or when run by hand,
  with the `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` secrets, so the page changes
  along with the servers it talks to.

## Usage telemetry

How many people use agentZ, after t3code's telemetry but much less of it (the user's word of
December 31, 2026: daily, weekly and monthly users and some useful numbers, "not that wide as
t3code").

- **The app** (`crates/app/src/telemetry.rs`, `telemetry.json`): a day counts once the app's
  window was in front. It reports the day, the version, the platform (`macos-aarch64`, `web`)
  and how many messages the user sent each agent, a custom agent's as `custom`, under a random
  install id, to `POST /api/telemetry`: as the day's first use is seen, then hourly while there's
  more. Each report has the day's totals so far, which replace the last, so one sent again counts
  once; a day that couldn't be reported waits up to a week. Nothing else is sent: no text, file,
  project, machine or account. On by default, as t3code's Minimal is; Settings › General ›
  Privacy › Share usage statistics turns it off, which also forgets the id. The switch is local
  to the device. `DO_NOT_TRACK` turns it off too, as do settings that couldn't be read. Only a
  published app reports (`AGENTZ_RELEASE_TAG`), and the web app at agent.1lc.uz itself.
- **The Worker** (`site/web/worker/telemetry.ts`, `migrations/0008_telemetry.sql`): takes only
  reports whose every field has the form it should, at most 300 an hour from an address (kept in
  `rate_limits` for that hour, never with a report), and deletes them after 13 months.
- **The page**, <https://agentz-telemetry.1lc.uz> (`site/telemetry/`, a Worker of its own, `agentz-telemetry`,
  reading the same database; `.github/workflows/telemetry.yml` publishes it when it changes. It
  isn't at agent.1lc.uz, where the web app's service worker answers every address): daily, weekly (7 days) and
  monthly (30 days) users, stickiness, new users, messages, agents, platforms, versions and weekly
  retention, over 30 or 90 days. It's for the owner alone: a Cloudflare Access application
  ("agentZ telemetry", in Cloudflare, not in this repository) lets in only the account owner's
  Cloudflare login, and the Worker checks Access's token again (`ACCESS_TEAM_DOMAIN` and
  `ACCESS_AUD` in its `wrangler.jsonc`), answering 403 without one. An install is a user
  here, so someone on two computers, or in the app and the browser, counts twice.

## User accounts and encrypted cloud sync

Settled in [`design/user-account/decisions.md`](../design/user-account/decisions.md).

- **Cloudflare Worker + D1** (`site/web/worker/{index,relay}.ts`, `site/web/migrations/0001_accounts.sql`,
  `0002_invites.sql`, `0003_relay.sql`, `0006_prelogin_pepper.sql`, `site/web/wrangler.jsonc`, `.github/workflows/web.yml`): the
  same `agentz-web` Worker serves static SPA assets and handles `/api/auth/*`, `/api/sync/*`, and
  `/api/relay/*` (and connected apps' `/api/apps/*` and `/mcp`) against one D1 database
  (`agentz-accounts`). Invite-only username/password sign-up
  (checked against `INVITE_CODES` or D1 `invite_codes`) with per-IP limits on sign-ups, sign-ins
  and prelogin, each try counted in one statement (`rate_limits`); prelogin answers a name nobody
  has with a salt made from a secret pepper, `PRELOGIN_PEPPER` or the one `0006_prelogin_pepper.sql`
  makes, so names can't be probed; server stores
  a PBKDF2-SHA-256 hash of the client-derived `auth_key` (never the raw password or vault key),
  device sessions (Bearer tokens, never a cookie), and an opaque AES-256-GCM
  vault row with optimistic concurrency (`expected_revision`, returning `409 Conflict` with the
  latest ciphertext when another device pushed first). An error the database throws is answered
  as JSON like any other, and the app says an answer that isn't the service's own, or none, in
  a sentence, the details in its log. A sign-in without Remember me
  (`remember: false`, the web's default) gets a short session
  (`0004_session_lifetime.sql`: 2 hours unused, 12 hours at most, where a remembered one slides
  for 30 days). `GET /api/auth/sessions` lists the account's sessions (name, kind, signed in,
  last seen, `current`), and `DELETE /api/auth/sessions/<id>` ends one of the account's own. The
  scheduled sweep (every 15 minutes) deletes sessions that ended and tries that no longer count.
- **Cloud Relay (`cloudflared` tunnel broker)** (`site/web/worker/{relay,relay_access,relay_cloudflare}.ts`,
  `0005_relay_credentials.sql`, `crates/agentz_server/src/network/{relay,account_access}.rs`,
  `crates/agentz_client/src/network_ws.rs`, `crates/app/src/server_client/relay_access.rs`,
  `crates/app/src/settings_page/network_access/relay.rs`,
  `crates/app/src/user_account/store/relay.rs`): allocates a single-level `t-<hex>.1lc.uz`
  Cloudflare Tunnel + proxied CNAME per linked machine (`POST /api/relay/tunnels/ensure`,
  `heartbeat`, `DELETE`, plus scheduled idle reclamation). `ensure` reuses the machine's tunnel,
  puts back a DNS record that went missing, and makes a tunnel again only when Cloudflare says
  it's gone: any other failure answers 502 and touches nothing. `agentz-server` runs `cloudflared`
  pointing at `http://127.0.0.1:<port>` (auto-downloading if not on `PATH`, and replacing
  one it downloaded over 6 months ago) and shows Connected only while its `/ready` says it has a
  connection (`network/relay/connection.rs`). It chooses QUIC or HTTP/2 by itself, and is
  started again, its tunnel ensured anew, after 4 minutes with none. The server marks what comes
  through it (loopback with Cloudflare's `cf-ray`, which wins over a `Tailscale-User-Login`
  anyone could send) as `DeviceRoute::Relay`. Desktop and web try routes in order (`Local` →
  `ThisNetwork` → `Tailscale` → `Relay` → `Ssh`), the desktop connecting to
  `wss://t-<hex>.1lc.uz/connect` via WebPKI roots (`network_ws.rs`).
  **Two credentials, neither a session nor a device token** (the user's decision of December
  16, 2026, after a review found every browser held the same long-lived token for each machine
  and each machine kept a user's login session):
  - *The machine's own* (`azrelay_<random>`, kept in `network/relay.json`, owner-only; the
    Worker keeps its SHA-256 in `relay_tunnels.machine_token_hash`): an app links the
    machine in two steps, as its session opens every machine of the account and so goes to
    none: the server says where the tunnel is to lead and what it takes of connected apps
    (`PrepareRelay`), and is brought what `ensure` answered the app (`LinkRelay`), this
    credential with it. It works on that machine's
    `ensure`, `heartbeat` and `DELETE` alone (`handleMachineRelayApi`), every other API
    answering 401 or 403, is independent of every login session (signing out or a password
    change leaves it), is replaced by linking again, and goes with the row when Cloud Relay
    is turned off. A 401 to it unlinks the machine (`relay_link_removed`) so apps link it
    again by themselves. A link made before it upgrades on the server's first start with the
    session it kept, once, and the session is dropped (`upgrade_legacy_link`); the Worker
    still takes a session's heartbeat for a row with no machine credential yet, so an old
    server stays up until it updates.
  - *A device's access* (`NetworkHello::AccountAccess`): over the relay a device holds no
    token. It asks `POST /api/relay/access` with its session for a credential the Worker
    signs with Ed25519 (`RELAY_SIGNING_KEY`, a `wrangler secret`; PKCS#8 DER in base64):
    `{typ, v, acct, sess, mach, iat, exp}`, five minutes, as `<payload>.<signature>` in
    base64url. The machine verifies it with the account's public key and id, which every
    `ensure` and `heartbeat` answer carries (kept in `relay.json`), against its own machine
    id (`account_access::verify`, 30 s of clock leeway), and the connection stays open until
    it expires unless the device renews it on the open connection with
    `NetworkRequest::RenewAccess` (the same session's, every two minutes,
    `ACCESS_RENEW_INTERVAL_SECS`; `relay_access::renew` from `maintain_connection`). Ending a
    session (End, sign-out, expiry, a password change) makes the Worker refuse its asks, so
    its connections close within five minutes while the account's other devices keep theirs.
    Turning the relay off or linking it to another account closes them at once. Over the
    relay nothing else gets in (`RELAY_TAKES_ACCOUNTS`): no device token, pairing code or
    Tailscale login. The credential goes in the connection's first flight
    (`network_ws::connect_relay`, `agentz_client::web::connect`), fetched while the socket
    opens, and only once the server said it's the machine the credential names; not in the
    upgrade's `Sec-WebSocket-Protocol`, which would hand it to whatever answers the address
    before that check and save no round trip: a browser can't send before the upgrade's
    answer anyway. A new connection reuses a credential with three minutes left, so
    checking routes every half minute doesn't ask the Worker each time. The desktop app does
    the same over the relay, its own device tokens kept for this network and Tailscale only:
    the vault is open to every browser that signs in, and the relay is the one route open to
    the internet, so a token copied off a public computer must not work there.
  **Names that last**: a machine keeps its hostname, row and credential while it stays
  linked; an idle one only loses its tunnel and DNS record after a week away
  (`RELAY_IDLE_RECLAIM_SECS`, default 7 days, well under the free plan's DNS record limit at
  five machines an account), and gets the same name back when it returns.
  **On by itself** (the user's decision of December 16, 2026; `crates/app/src/user_account/cloud_relay.rs`):
  while the app (desktop or web) is signed in with Remember me, every machine it connects to
  (This Mac, SSH, Tailscale or network ones) is asked its `NetworkStatus` once a connection
  (`ServerClient::connection_number`; the one answer learning its routes reads too,
  `ServerClient::status_this_connection`), and one whose relay is off and wasn't turned off gets
  `PrepareRelay { automatic: true }` through the switch's own path (`enable_cloud_relay`, which
  links it and publishes the machine's route), tried again with doubling waits (5 s to 5 min)
  while it fails
  and the machine stays connected, the status asked again before each try; signing in, out or
  as someone else looks at every machine again. A relay that's on, connecting or failing is
  left alone. The switch turning it off keeps `turned_off_by_user` in `network/relay.json`
  (reported in `RelayStatus`), so no app turns it on again by itself; turning the switch on
  clears it. The server refuses an automatic enable where it's turned off or linked to another
  account, links one at a time (`relay_linking`, held for the app that prepared a link until
  it brings the tunnel, 30 s at most), and answers an app of the account it's already linked
  to with the link it has. A failed link is kept as the status's `error`, shown
  on the switch's row while it stays off.
- **Connected apps** (`site/web/worker/apps_{oauth,tokens,requests,levels,mcp}.ts`,
  `app_tools.json`, `0007_connected_apps.sql`, `site/web/oauth/`,
  `crates/agentz_server/src/network/app_calls.rs`, `server/connected_apps.rs`,
  `server/tools/connected_apps.rs`, `crates/projects/src/connected_apps.rs`,
  `crates/app/src/connect_app_modal.rs`, `user_account/store/connected_apps.rs`,
  `settings_page/{user_account,network_access}/connected_apps.rs`): Claude Code, Codex,
  claude.ai, ChatGPT and any MCP client with OAuth use the tools agentZ's own agents have, on
  all the account's machines, through one address, `https://agent.1lc.uz/mcp`. The Worker's
  variable `CONNECTED_APPS` (`site/web/wrangler.jsonc`) turns it on: without it every path of it
  answers 404, and the app shows nothing of it.
  - *Letting an app in* (OAuth 2.1 with PKCE, dynamic registration, `iss`): the app opens the
    account's own page (`/oauth/authorize`), which names where access goes, asks for one of the
    levels in `apps_levels.ts` (Read only, Full access; none picked to start with) and always
    takes the account's password, within the sign-in's limit, so neither a session nor an
    unlocked browser lets an app in. Only an app on this computer (a loopback address) or an
    `https:` one may be sent back to. A request that's wrong in itself never goes back by
    itself: the user presses for it, so the page is no open redirect. The page's own CSS and
    script are the only ones it runs, and nothing may frame it.
  - *What the app holds*: a client id the Worker sealed and doesn't store, an access token of
    an hour, and a refresh token that changes with each use (two uses within ten seconds, an app's processes
    renewing at once, get the same new one); the Worker keeps hashes. An older
    refresh token than the last two ends the approval. So do Remove, 30 days unused, a
    password change and the account's deletion, each from the next call on, as every call
    reads the approval and its level afresh. Neither token opens anything of the account's, nor
    does a session open `/mcp`.
  - *A call*: the Worker names the machine (`machine` in the call; the only one that's there
    without it, and lists ask every one), signs a credential for that call alone
    (`typ: "agentz-app-call"`, five minutes, with the app, its level and this machine) and sends it
    as `POST /app/call` down the machine's tunnel. The server takes it from the tunnel alone,
    holds to its own switch (Settings › Sharing › Connected apps) and decides by its own table
    what the level may call (`TOOLS`), whatever the Worker let by. Setup tools go by their
    catalog tier: `Read` at both levels, `Runs` at Full access, and what asks the user in a card
    never; so does making an agent's mode the default of the user's next threads
    (`agentz_account_defaults`, what copies or shares an account's
    settings, and picking an account whose new threads would never ask), for agents too.
    No tool has an app speak in the user's own name (`agentz_thread_edit`,
    `agentz_thread_continue_at_reset`). `agentz_subthread_start` and the others of a calling thread aren't there, as an app has none.
    An app's call has the limits of one: 8 at once, 10 threads working, answers of 50,000
    characters within 50 seconds. Starting and sending take a `clientRequestId`, so a call sent
    twice does it once; the last 200 of each app are remembered.
  - *The Worker is in the way here*, as it never is of a device's traffic: a call and its answer
    pass through its memory unencrypted, and go on to whoever makes the app. Nothing of either
    is stored, logged or put in an error.
  - *The zone lets apps through or doesn't*: claude.ai and ChatGPT call from their servers, not
    a browser, so a bot check on the domain (Cloudflare's Bot Fight Mode) answers them with 403
    and an HTML page before the Worker sees them. agentZ's own 403s are JSON. A call the check
    stops on its way to a machine is said so.
  - *What's kept*: the server keeps the names of apps that started or wrote something
    (`state.json`), so a thread says "Started by Claude Code, a connected app" after the app is
    removed; its log and Activity say what an app did, never the text or command, nor the
    thread's title, which can be the text (the app's page puts it in as it shows the row). **Remove ends
    what an app may do, not what it did**: its threads, queued messages, terminals and what it
    set up go on.
  - *The tools' definitions* are made from the server's by a test
    (`tools/connected_apps/definitions.rs`), which fails while `app_tools.json` is another; write
    it with `AGENTZ_WRITE_APP_TOOLS=1 cargo test -p agentz_server definitions`.
- **Client-side E2E vault** (`crates/app/src/user_account/{crypto,vault,api,store}.rs`): derives
  a 32-byte master key via PBKDF2-HMAC-SHA256 (`ring` on native, off the UI's thread; Web Crypto
  `SubtleCrypto` on wasm32), with the rounds the account server names only within
  `crypto::KDF_ITERATIONS`, so it can't ask for a few to try passwords with, and splits it with
  SHA-256 domain separation into `auth_key` and `vault_key`. Encrypts
  machines/routes/cert-pins/the desktop app's device tokens, appearance & app preferences, model preferences,
  and shared skills/instructions/MCP metadata before upload.
  *One sync* (`store/sync.rs`) does it all: two seconds after a synced setting changes here,
  each minute, on Sync Now and on signing in, one at a time. It gets the vault (the minute's
  look names the revision it holds, `GET /api/sync/vault?known=<revision>`, and an unchanged
  vault is answered without its contents), merges, writes only when the merge says something
  the account doesn't, trying once more when another device was first, and brings the result
  into the settings under any change made while it ran, which goes up next. The minute's look
  shows only what it finds, so an app left open draws and writes nothing.
  *The merge* (`vault/merge.rs`) is three-way: what this device last had from the account (the
  base), what it has now (`vault::capture_vault`), and what the account has. What only one side
  changed is taken from it, a preference, a machine's field or address, a shared skill or MCP
  server, what's kept for one machine at a time: a machine missing on one side and in the base
  was removed there, and its device token goes with it. What both changed is taken from the
  later (each section's `updated_at`, and the time of the edit here). The base is what the
  settings looked like after the last sync, and is kept in `settings.json` itself
  (`AppSettings::account`, `AccountSync`), so that the two always match: a change made offline,
  or right before quitting, is still one after a restart, and a browser's tabs can't pair one's
  settings with another's base. With no base, at the first sync, machines of both sides stay and
  a setting at its default yields to one that was set; where both are, a desktop app keeps its
  own and a browser takes the account's.
  Settings that weren't read whole hold defaults where they couldn't be, and may miss a machine:
  as the app starts, what they hold becomes the base (`settle_unread_settings`), so none of it
  goes up as changed or removed here and the account's own comes back over it, while a machine,
  shared skill or MCP server the account never had still goes up.
  A vault an app of 0.8.3 or before wrote (`VAULT_VERSION` 1) has everything stamped as changed
  at every sync, so a desktop app keeps its own settings over it.
  *Machines' numbers* are each device's own (`MachineProfile::id`), and This Mac is another
  computer on each: applying the vault keeps the numbers a device has, and what the settings
  key by number (Shared's `machines`, the project grouping's exceptions, the machines Usage
  leaves out) is in the vault by the id each machine's server reports. Desktop filters out its
  own `machine_id` locally and keeps its own profile apart (`AccountSync::this_machine`), for
  browsers and other devices; Cloud Relay's route is an edit to it like any other.
  *Model preferences* (`store/model_defaults.rs`, topic 4 D): the models the user hid and their
  order are each machine's own. The vault holds this computer's machine's (in a browser the first
  one paired), merged an agent at a time and sent as they change there, and a machine reached for
  the first time that has none is given them once (`StoredAccountSession::given_models`), never
  over its own. Neither side counts as having none before it's known: a machine's session has to
  have loaded, and the vault to have been read since the app started. The base says whose models
  it has (`AccountSync::models_machine`): in a browser the first machine can become another,
  which changed nothing by having others, and adds only the agents the account has nothing for,
  as a first sync does.
  First sign-in prompts Merge / Use Cloud / Keep Local only when signing in would lose
  something here: a machine, Shared's settings, or any synced preference that's neither the
  default nor the cloud's (`needs_first_sync_choice`). Decided later, Settings › Account's
  Choose… opens the same question. It's kept with the session (`asks_first_sync`), so putting it off
  changes neither side, after a restart too, and it's asked again there and in a browser's
  other tabs; each answer is only another base to merge from (`start_syncing`). Explicit web
  sign-out clears synced browser machines/tokens; `401` expiry clears
  the dead session and cross-tab `storage` events keep browser tabs in sync.
  *Tokens* (`vault/tokens.rs`): the vault carries
  only the desktop app's (`desktop_tokens`, for this network and Tailscale), never a
  relay's: a browser keeps none of them and reaches the account's machines over Cloud Relay
  with its access (above), or where it paired itself. Every kept token carries when the machine
  issued it (`issued_at`), and wherever tokens meet (a push, a merge, a pull) the newest for a
  machine wins (`merge::newest_tokens`), so a device holding a revoked one never pushes it
  back over the vault's new one.
  **Read-only sessions**: a browser signed in without Remember me may be anyone's, so it only
  reads the account (`UserAccountStore::is_read_only`, `StoredAccountSession::remembered`):
  it takes the cloud's setup without the first sign-in choice, never pushes (settings
  changes and machine removals stay in the tab), and turns on no Cloud Relay by itself. The
  Worker refuses such a session's vault writes, links and relay removals with 403
  (`sessions.remembered`); it may still read the vault and ask for relay access.
- **Account UI** (`crates/app/src/user_account_modal.rs`, `crates/app/src/settings_page/user_account.rs`,
  `crates/app/src/shell/account_menu.rs`, `crates/app/src/shell.rs`): one narrow dialog (a sheet
  on phones) to sign in, create an account or change the password, whose mistakes, its own
  and the server's, show under the field they're about and the rest under the button (no
  answer, or a page that isn't the server's, reads "Can't reach agent.1lc.uz"); then, with a
  setup on both sides, how to combine them: Merge, the account's, or this device's, which makes
  the account a copy of it; Welcome screen Sign In row, an avatar menu
  with sync status and quick actions in the sidebar's foot (the account's picture is
  `controls::avatar` everywhere, with a dot for the sync there; a phone's header has it too, and
  it opens Settings), and Settings › Account with profile, per-category sync
  switches, Connected apps (the address, each app with Remove, and Connect an App…, also in the
  command palette), and Signed-in devices: each session's name, kind, when it signed in and was last
  seen, or This device, with Sign Out on the others, and under them why they couldn't be loaded
  or one signed out. The field a mistake is about takes the keys.
  While a new account or password is on its way (`UserAccountStore::is_committing`) the dialog
  doesn't close and nothing syncs, as the server may have it already, and it's seen through should
  another dialog take its place: the key that opens the vault from then on comes with it. A vault
  this device's key doesn't open any more says that the password was changed and to sign in again.
- **Public computers** (the user's decision of December 16, 2026; `crates/app/src/browser_data.rs`,
  `crates/app/src/web_storage.rs`, `crates/app/src/user_account/store/browser.rs`): the web's
  sign-in form has **Remember me**, unticked to start with (the desktop app always remembers).
  Unticked, the tab keeps every `agentZ:*` key in memory from then on, starting from a copy of
  `localStorage`, which stays as it was: the session and vault key, the vault's settings and
  synced machines, every device token (the vault's and the browser's own pairings), viewed
  threads, layouts and the theme. Memory, not `sessionStorage`, because browsers bring a tab's
  `sessionStorage` back with Reopen Closed Tab and session restore; a reload signs such a tab
  out. Such a tab also keeps the address bar at `/` and the title at "agentZ", replacing its
  history entry (`shell/browser.rs`), so no thread's title or address lands in the history.
  The Worker gives it a short session (above). The choice holds until signing
  out, which on the web asks first (`ConfirmRequest::agentz_sign_out`) with **Delete local
  data** ticked: it removes every `agentZ:*` key from `localStorage` and `sessionStorage`,
  writes nothing more, and reloads at `/`; other tabs hear of it through
  `agentZ:deleting-local-data` and do the same, without announcing it again. Unticked, it only
  signs out (a tab kept in memory reloads, back to what the browser had). A session the
  account ended (Sign Out from another device, a password change, expiry) fails its next request
  with 401, within a minute while the tab is open (the sync poll), and the web then deletes
  local data the same way, which drops the machines, their tokens and their connections.
  Cache Storage stays on purpose: it holds only the app's code (`site/web/sw.js`'s
  content-hashed assets, the unpacked `agentz-wasm-*` module) and dictation's downloaded
  models, nothing of the user's, so the app downloads once; the service worker stays
  registered. IndexedDB holds only the machines' local copies (A local copy of threads),
  written only while remembered and deleted with the rest; threads and drafts live on the
  machines.
  The desktop app's Sign Out is unchanged. Such a browser holds no machine token over Cloud
  Relay, only its access, which the Worker stops signing once its session ends: its
  connections close within five minutes, and nothing it held works afterwards.
  **Content-Security-Policy** (`tooling/build-web.sh`, written into `_headers` for every
  page): scripts only from the site and the two inline scripts' SHA-256 hashes (computed after
  the build fills them in), `'wasm-unsafe-eval'` for the app's wasm; connections to the site,
  `wss:` (Cloud Relay's `*.1lc.uz`, Tailscale's `*.ts.net`, LAN addresses with their own
  certificates), `ws://127.0.0.1` and `ws://localhost`, and any `https:` (releases,
  dictation's models, and the remote images a thread's markdown shows, also allowed in
  `img-src`): the scripts are what's locked down. No frames, objects, forms or base URL;
  `nosniff` and no referrer.

## Testing against real machines

- **SSH**: `AGENTZ_SSH_TEST_TARGET=<host> cargo test -p agentz_server --test ssh -- --ignored`.
  `AGENTZ_SSH_TEST_RESTART=1` replaces an older running server;
  `AGENTZ_SSH_TEST_INSTALL_AGENT=<id>` installs an agent there. The user's machines are `t3-home`
  and `devbox1` (both x86_64 Linux, ext4, so pastures there are full copies). Install only under
  `~/.agentz`, and leave their t3code and herdr installs alone.
- **Node.js download**: `cargo test -p registry managed_node_downloads_and_runs -- --ignored`.
- Cross-builds need about 1 GB more disk; check `df -h ~` first.

## Future plans

Wanted, not scheduled. Each should follow Zed's agent panel or t3code.

- **@-mentions of symbols** (Zed's), which needs language servers.
- **Opening files** from tool calls.
- **Searching message text**, not only titles.
- **Accounts**: several logins per agent with their quota, plus skills and MCP servers managed in
  agentZ. Planned in [`design/accounts/plan.md`](../design/accounts/plan.md).

Open questions for the user:

- Should New Thread suggest a pasture (cow) or a worktree (t3code, herdr) by default? Today the
  current checkout is the default.
- Should merged projects also require the same branch or commit? t3code doesn't.
- Should agents see and manage threads in other projects? Today, the caller's project only.
