// Approvals: which actions run when an agent asks, which ask you first, and which stay yours;
// whether a yes can be remembered; and which threads may use the tools at all.

const POLICY_ROWS = (tiers) => [
  ['Settings that only change how agentZ looks or behaves for you: titles, auto-archive, subthread limit, appearance, sounds, thread order, design defaults', tiers.look],
  ['Add or change a skill, an MCP server (no secret in it), a custom agent; rename or color an account; make it the default; defaults, models, environment without secrets', tiers.add],
  ['Install or update an agent; update a server; add an account; refresh usage; import sessions; clean up now, clean build output', tiers.install],
  ['Log an account in, sign in to an MCP server, enter a key', `${ASKS} <span style="color:var(--ph)">always: the login card, the sign-in card or the key card is itself the yes</span>`],
  ['<b>Exposes or connects a machine:</b> This network, Tailscale, Browsers, trust my Tailscale account, the HTTPS exit, an account’s exit, pairing a device, adding a machine', tiers.expose],
  ['<b>Runs at startup:</b> Keep running, here or on an SSH machine (a login service)', tiers.expose],
  ['<b>Copies a login:</b> account sync, its route, Claude’s long-lived login', tiers.copy],
  ['<b>Removes:</b> uninstall an agent, remove an account, log out, delete a skill or MCP server, remove a machine, revoke a device or a machine, clear storage, remove a checkout', tiers.remove],
  ['<b>Spends:</b> use a limit reset', tiers.spend],
  ['Delete threads, answer permissions, remove projects, close panes', tiers.yours],
];
const policyTable = (tiers) => cTable(['What the agent asks for', 'When an agent calls it'], POLICY_ROWS(tiers), { w: 860, widths: [520] });

TOPICS.push({
  id: 'policy', section: 'Approvals', title: 'Which actions run, which ask you first, which stay yours',
  size: 'wide', rec: 'A',
  ask: 'You ask an agent for something, and it calls the tool. Some changes are harmless; some expose your machine to a network, copy a login to another machine, remove things or use up something you can’t get back. Which ones show you a yes card (topic 4) first?',
  now: 'Today’s tools never ask: an agent may start threads, message them, run commands and type into terminals as you could, within its thread’s project and with no more room than its thread. Deleting threads and answering permissions are left to you (there’s no tool). t3code has no approval card for its settings tools; it lets only threads in full-access or default mode change settings. Zed asks for every tool by default, and always asks before an edit to its settings files. The image: Settings › Sharing on This Mac, whose switches each expose the machine.',
  nowImg: 'img/now-sharing.png',
  options: [
    { key: 'A', name: 'By what it does', from: 'Zed (always asks before editing its own settings), with agentZ’s rule that deleting threads stays yours',
      desc: 'Fixed for each action, by its kind (the table). Changes that stay on your machines and undo easily run; anything that exposes a machine, copies a login, removes something or spends runs only after your yes; a few stay yours alone. Logins, sign-ins and keys are always their own cards.',
      good: 'Quiet for everyday changes; a card exactly where it matters.', cost: 'The kinds are agentZ’s judgment, fixed in code.',
      mock: () => policyTable({ look: RUNS, add: RUNS, install: RUNS, expose: ASKS, copy: ASKS, remove: ASKS, spend: ASKS, yours: NEVER }) },
    { key: 'B', name: 'Every change asks', from: 'Zed’s default (Confirm for every tool)',
      desc: 'Reading runs; every change shows a yes card, however small.',
      good: 'Nothing changes without you seeing it.', cost: '“Set up linear and add my two skills” is four cards.',
      mock: () => policyTable({ look: ASKS, add: ASKS, install: ASKS, expose: ASKS, copy: ASKS, remove: ASKS, spend: ASKS, yours: NEVER }) },
    { key: 'C', name: 'Nothing asks; the thread’s mode decides', from: 't3code (writesEnvironment: only full-access or default threads)',
      desc: 'No cards: a thread whose agent runs in its default or a full-access mode may change anything; one in a read-only or plan mode may not. What it did shows in its rows and the log (topic 14).',
      good: 'No interruptions.', cost: 'A prompt injection in a full-access thread can open your machine to the network or copy a login with nothing to stop it.',
      mock: () => policyTable({ look: RUNS, add: RUNS, install: RUNS, expose: RUNS, copy: RUNS, remove: RUNS, spend: RUNS, yours: NEVER }) },
  ],
});

TOPICS.push({
  id: 'remember', section: 'Approvals', title: 'Remembering a yes',
  size: 'wide', rec: 'A',
  ask: 'An action that asks (topic 10) asks every time. Should you be able to say yes once for all time, and where do you take that back?',
  now: 'Agents’ own permissions offer their own “always” choices (Claude Agent’s “Yes, and don’t ask again for npm test commands”), which the agent keeps. Zed offers “Always for <tool>” in its dropdown and keeps it in <code>agent.tool_permissions</code>; t3code has no always-allow at all (“T3 Code prompts you every time”).',
  options: [
    { key: 'A', name: 'No always: every one asks every time', from: 't3code (“There is no always allow option”)',
      desc: 'The cards have Deny and Allow only. What asks is rare and serious (exposing, copying, removing, spending), so it always asks.',
      good: 'Nothing to manage; a yes never outlives the moment.', cost: 'Removing three skills is three cards.',
      mock: () => cThread(`${cAsk('remove the old review and deploy skills')}${cRow('Removing the skill review', '', { spin: true })}${cConfirm({ title: 'Delete the skill review?', icon: 'trash', lines: [['book', 'From This Mac, and from every account’s skills.']], because: 'remove the old review and deploy skills' })}`, { h: 340 }) },
    { key: 'B', name: '“Always allow” on removing, for low-risk kinds', from: 'Zed (“Always for <tool>”), agents’ own always choices',
      desc: 'Cards for removing things and using limit resets add “Always allow” (⌘⌥Y), which stops asking for that kind from then on; exposing a machine and copying a login never offer it. Settings › Agents › Agent control lists what you’ve always allowed, with Ask Again.',
      good: 'Fewer cards for chores you trust agents with.', cost: 'A remembered yes is also a yes for an agent that was misled.',
      mock: () => cThread(`${cAsk('remove the old review and deploy skills')}${cRow('Removing the skill review', '', { spin: true })}${cConfirm({ title: 'Delete the skill review?', icon: 'trash', lines: [['book', 'From This Mac, and from every account’s skills.']], always: 'Always allow deleting skills', because: 'remove the old review and deploy skills' })}`, { h: 340 }) },
    { key: 'C', name: 'A Settings page of what agents may do', from: 'Zed’s tool_permissions (Allow, Confirm, Deny per tool)',
      desc: 'Settings › Agents › Agent control: each kind of action with Ask, Allow or Never; exposing a machine and copying a login offer only Ask or Never. Turning one to Never hides those tools from agents.',
      good: 'Everything in one place; you can shut whole kinds off.', cost: 'A new page to keep in step with every tool.',
      mock: () => cPage('Agent control', cSection('What agents may do when you ask', [
        cSetRow('Change settings', 'Titles, auto-archive, appearance, thread order, …', cDd('Allow')),
        cSetRow('Add skills, MCP servers and agents', 'Install agents, add accounts, skills, MCP servers', cDd('Allow')),
        cSetRow('Remove things', 'Uninstall, remove accounts and machines, log out, revoke, clear storage', cDd('Ask')),
        cSetRow('Expose or add a machine', 'Network access, pairing, the HTTPS exit, adding machines, Keep running', cDd('Ask')),
        cSetRow('Copy a login', 'Account sync and its route', cDd('Never')),
        cSetRow('Use limit resets', '', cDd('Ask')),
      ]), { h: 470, sub: 'Agents change agentZ only when you ask them to; these say which changes wait for your yes.' }) },
  ],
});

TOPICS.push({
  id: 'who', section: 'Approvals', title: 'Which threads may use them',
  size: 'wide', rec: 'C',
  ask: 'Any thread’s agent gets agentZ’s tools today, subthreads and agents’ own subagents included, and a thread on devbox1 can call tools on This Mac through the app. Which threads may change agentZ?',
  now: 'Every session gets the same 36 tools; chats get fewer (23) and relayed calls fewer still, checked when called. A subthread can do what its parent can, never more. A call naming another machine runs there as a relayed call; its server knows it came from elsewhere, not from which thread.',
  options: [
    { key: 'A', name: 'Every thread', from: 'agentZ’s tools today',
      desc: 'Any thread, subthread or chat, on any machine, under topic 10’s rules.',
      good: 'Simplest; a subthread you asked to “set up linear” can.', cost: 'A subthread reading untrusted pages gets the same reach as you.',
      mock: () => cThread(`${cRow('Started a subthread: Research MCP servers for issue trackers', 'Opus 4.1', { open: true })}${cAnswered('Inside it: “Added the MCP server linear”', 'check', 'var(--ph)')}`, { h: 180, w: 640 }) },
    { key: 'B', name: 'Top-level threads and chats only', from: 'new (t3code hides some tools from subagents)',
      desc: 'Subthreads and agents’ own subagents get the read tools (what’s installed, which accounts) but not the changing ones: a call fails with “Ask your parent thread: only top-level threads change agentZ”, and the subthread reports back to its parent, whose agent can then ask you.',
      good: 'Work you delegated can’t change your setup behind your back.', cost: '“Delegate: set up linear on all machines” needs the parent to do the last step.',
      mock: () => cThread(`${cRow('Add the MCP server linear', '', { failed: true })}${cAnswered('Only top-level threads change agentZ; I’ll tell the parent.', 'x', 'var(--ph)')}`, { h: 160, w: 640, title: 'Research MCP servers (subthread)' }) },
    { key: 'C', name: 'B, and another machine’s thread always asks', from: 'B, with agentZ’s relayed calls',
      desc: 'As B, and a call that changes a machine other than the thread’s own shows a yes card even for what runs without one at home, naming both (“A thread on devbox1 wants to change This Mac”). Logins, sign-ins and keys are cards anyway.',
      good: 'A thread on a shared or exposed box can’t quietly change your Mac.', cost: 'More cards when you work from one machine on others.',
      mock: () => cThread(`${cAsk('install Codex on my mac too')}${cRow('Installing Codex on This Mac', '', { spin: true })}${cConfirm({ title: 'A thread on devbox1 wants to change This Mac', icon: 'server', lines: [['download', 'Install Codex (v0.48) on This Mac.'], ['server', 'Asked by “Fix flaky login test” on devbox1.']], because: 'install Codex on my mac too' })}`, { h: 360, machine: 'devbox1', title: 'Fix flaky login test' }) },
    { key: 'D', name: 'Chosen per agent in Settings', from: 'Zed (per-profile tools)',
      desc: 'Settings › Agents › an agent › a switch “May change agentZ”, on by default for top-level threads.',
      good: 'You decide which agents you trust.', cost: 'One more switch per agent; the risk is the content an agent reads, not which agent it is.',
      mock: () => cPage('Claude Agent', cSection('Agent control', [cSetRow('May change agentZ', 'Install agents, add accounts, skills, MCP servers, machines and settings when you ask.', cSwitch(true)), cSetRow('In subthreads too', '', cSwitch(false))]), { h: 260, sub: 'This Mac · v0.13.4' }) },
  ],
});
