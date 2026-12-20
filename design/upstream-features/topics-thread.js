// The composer, the thread and its panel.

// Secret from the composer ---------------------------------------------------------------------
const UF_ADD_CONTEXT = [['Files & Directories', { icon: 'file' }], ['Threads', { icon: 'thread' }], ['Artifacts', { icon: 'layers' }], ['Image', { icon: 'image' }]];
const ufComposerWithMenu = (items, { editor } = {}) => d2Composer({ editor, float: ufMenu(items, { w: 220, style: 'position:static' }), floatAlign: 'left' });
const ufKeyChip = (name, { warn = false } = {}) => `<span class="uf-chip ${warn ? 'warn' : ''}">${ic('key', 'xs')}${name}</span>`;
const ufSecretDialog = () => ufDialog('Add a secret', `<div>${ufLabel('Value')}${ufInput('sk-proj-4f9a1c0d7e3b2a8f6c5d', { masked: true, focus: true, after: ic('eye', 'xs mu') })}</div>
  <div>${ufLabel('Name')}${ufInput('OPENAI_API_KEY', { mono: true })}</div>
  <div class="xs mu" style="line-height:16px">Kept out of chat, in a private file this agent’s commands can read for 24 hours.</div>`,
`${ufBtn('Cancel')}${ufBtn('Add to message', { kind: 'filled' })}`, { w: 400 });
NOW['composer-secret'] = () => ufThread({ composer: ufComposerWithMenu(UF_ADD_CONTEXT) });
TOPICS.push({
  id: 'composer-secret', section: 'Composer', title: 'Add a secret to your message', size: 'wide', rec: 'A',
  ask: 'How do you hand the agent a key without it landing in the chat?',
  now: 'A secret reaches an agent only when it asks: its `request_secret` card saves the value to an owner-only file (`secret_files.rs`, `secrets/files/<32 hex>`, deleted after 24 hours) and the agent gets the path. A key you paste into a message goes into the conversation, the agent’s vendor and its session files. The paperclip’s Add Context menu has Files & Directories, Threads, Artifacts and Image; the / menu has the agent’s commands and /btw.',
  nowImg: 'img/now-composer-secret.png',
  options: [
    { key: 'A', name: 'Secret… and /secret, with a dialog', from: 't3code 431cfeb14',
      desc: 'Secret… in the paperclip’s menu and /secret in the / menu open Add a secret: Value (masked, with Show) and Name (filled in from a known key shape, letters, digits and underscores), then Add to message. The message shows a key chip named OPENAI_API_KEY; the agent gets “OPENAI_API_KEY (saved in `…/secrets/files/…`; read it inside commands and never print it)”, the same file a request_secret answer makes.',
      good: 'On purpose, named, and the same file and lifetime the agent already knows from request_secret.', cost: 'A dialog and a chip kind to build; the agent can still print the file if it ignores the instruction.',
      mock: () => frame(`<div class="row" style="gap:20px;align-items:flex-start;padding:0;height:100%">${ufThread({ w: 540, h: 470, composer: ufComposerWithMenu([...UF_ADD_CONTEXT, 'hr', ['Secret…', { icon: 'key', hl: true }]], { editor: `Deploy with ${d2Caret()}` }) })}<div class="col" style="gap:8px;padding-top:40px">${ufCaption('Secret… or /secret opens:')}${ufSecretDialog()}${ufCaption('Then the message reads:')}<div class="d2-composer" style="width:400px"><div class="d2-editor" style="min-height:24px">Deploy with ${ufKeyChip('OPENAI_API_KEY')} set</div></div></div></div>`, { w: 980, h: 470, style: 'background:transparent' }) },
    { key: 'B', name: 'Caught as you paste', from: 't3code b8c023b5b (pasted keys, the step before A)',
      desc: 'Pasting text shaped like a known key (sk-…, ghp_…, AKIA…) turns it into a key chip named from its shape; its menu renames it or keeps it as plain text. Sending saves each chip’s value to the private file, as in A. No menu item or command.',
      good: 'Catches the paste that would have leaked, with no new step.', cost: 'Only known shapes are caught: a password or an unknown token still goes into chat, and there’s no way to add one on purpose.',
      mock: () => ufThread({ composer: d2Composer({ editor: `Use ${ufKeyChip('OPENAI_API_KEY')} for the eval run` }), over: `<div class="d2-pop uf-abs" style="left:50px;bottom:104px;width:270px;padding:10px;gap:8px"><span class="sm">This looks like an OpenAI key. It’s kept out of chat and saved for the agent’s commands.</span><div class="row g1">${ufBtn('Rename…')}${ufBtn('Send as text')}</div></div>` }) },
    DONT('secrets only through an agent’s request_secret card.', () => NOW['composer-secret']()),
  ],
});

// /fork ----------------------------------------------------------------------------------------
NOW['fork-command'] = () => ufThread({ conversation: UF_CONVERSATION + ufFooter(true), composer: d2Composer({ editor: `/${d2Caret()}`, float: ufSlashMenu([['btw', 'Ask a side question while this thread keeps working', true], ['compact', 'Compact the conversation'], ['review', 'Review the current changes']]), floatAlign: 'left' }) });
TOPICS.push({
  id: 'fork-command', section: 'Composer', title: 'A /fork command', size: 'wide', rec: 'A',
  ask: 'Can you fork from the keyboard?',
  now: 'Fork from This Response sits beside Copy under a finished reply (not in a subthread) and makes “<title> fork” with the conversation up to there, then opens it (`agent_view/forks.rs`). The / menu lists the agent’s own commands and agentZ’s /btw, which yields to an agent’s own /btw.',
  nowImg: 'img/now-fork-command.png',
  options: [
    { key: 'A', name: '/fork forks from the last reply', from: 't3code aafbbc2b5, cadb3f253, 9d4864c19',
      desc: '/fork in the / menu, “Fork from the last response”; Enter forks at once from the last finished reply, as its Fork from This Response would, and opens the fork. Not offered while the agent works or waits on an approval or a question, nor in a subthread; offered in a /btw side chat. An agent’s own /fork wins, as with /btw (t3code hides the agent’s instead).',
      good: 'One more way in to what exists, with nothing new to learn.', cost: 'Small: an entry in the / menu and its conditions.',
      mock: () => ufThread({ composer: d2Composer({ editor: `/fo${d2Caret()}`, float: ufSlashMenu([['fork', 'Fork from the last response', true]]), floatAlign: 'left' }) }) },
    { key: 'B', name: '/fork with a first message', from: 'new',
      desc: 'As A, and what follows /fork becomes the fork’s first message: “/fork try it with a mutex instead” forks, opens the fork and sends that there.',
      good: 'Branching to try something else is one line.', cost: 'A command that sends to another thread; a typo sends there, not here.',
      mock: () => ufThread({ composer: d2Composer({ editor: `/fork try it with a mutex instead${d2Caret()}`, send: 'on', float: ufSlashMenu([['fork', 'Fork from the last response, then send the rest there', true]]), floatAlign: 'left' }) }) },
    DONT('Fork from This Response under the reply only.', () => NOW['fork-command']()),
  ],
});

// Background work inline -------------------------------------------------------------------------
const UF_WORK_CONV = UF_CONVERSATION.replace('I made the clock explicit and ran the suite ten times; it passed each time.', 'I made the clock explicit; the watcher is rerunning it while the dev server stays up.');
const ufWorkThread = (below, { over = '' } = {}) => ufThread({ conversation: UF_WORK_CONV, below, over, h: 520 });
NOW['background-inline'] = () => ufWorkThread(ufWorkLine({ open: true }), { over: `<div class="d2-pop uf-abs" style="left:300px;bottom:118px;width:360px;padding:4px;gap:0">${UF_TASKS.map((task) => ufTaskRow(task)).join('')}</div>` });
TOPICS.push({
  id: 'background-inline', section: 'Thread', title: 'Background work details', size: 'wide', rec: 'A',
  ask: 'Where do the details of what an agent left running show?',
  now: 'Work an agent left running is a line ending the conversation (`agent_view/background_tasks_section.rs`): “Waiting on 2 commands” with their names dimmed, Details once there’s more than one, and Stop for all. Details opens a popover (`background_tasks.rs`) with a row each: a spinner, the name, “Shell · Waiting · 1m 12s”, and Stop.',
  nowImg: 'img/now-background-inline.png',
  options: [
    { key: 'A', name: 'Unfolds under the line', from: 't3code 3f787bcd1, without its output',
      desc: 'Details unfolds the rows under the line, in the conversation, and becomes Hide. Rows hang off the line under a Commands (or Tasks) label, each with its time, Waiting, and Stop. Details also shows for one task whose name is cut off.',
      good: 'Nothing floats over the conversation; it stays open while you read or scroll.', cost: 'The conversation’s end moves as rows come and go.',
      mock: () => ufWorkThread(`${ufWorkLine({ details: 'Hide', open: true })}<div style="padding:2px 0 6px 20px"><div class="xs" style="color:var(--ph);padding:2px 8px">Commands</div>${ufTaskRow(UF_TASKS[0], { branch: '├' })}${ufTaskRow(UF_TASKS[1], { branch: '└' })}</div>`) },
    { key: 'B', name: 'Unfolds, with each command’s output', from: 't3code 3f787bcd1 (BackgroundWorkDetails with CommandOutputPanel)',
      desc: 'As A, and each command shows the last lines it printed under its name, as t3code’s inline details do.',
      good: 'See whether the watcher passed or the server crashed without opening its tool call.', cost: 'Taller, and it streams output into the end of the conversation.',
      mock: () => ufWorkThread(`${ufWorkLine({ details: 'Hide', open: true })}<div style="padding:2px 0 6px 20px"><div class="xs" style="color:var(--ph);padding:2px 8px">Commands</div>${ufTaskRow(UF_TASKS[0], { branch: '├', output: '<div class="uf-out"> ✓ login.test.ts (6 tests) 412ms\n Waiting for file changes…</div>' })}${ufTaskRow(UF_TASKS[1], { branch: '└', output: '<div class="uf-out"> ✓ Ready in 1.2s\n GET /login 200 in 41ms</div>' })}</div>`) },
    DONT('Details opens a popover.', () => NOW['background-inline']()),
  ],
});

// Stop a push ---------------------------------------------------------------------------------------
const ufPushPanel = (commitFooter, { rows = UF_PANEL_TOP, after = UF_PANEL_CHANGES, open = true, spinner = false, text } = {}) => ufPanel(`${rows}${ufPanelRow('git-commit', 'Commit', { open, right: spinner ? '<span class="uf-spin muted"></span>' : '' })}${open ? ufCommitMenu(commitFooter, { text }) : ''}${after}`, { w: 300, h: 300 });
NOW['push-stop'] = () => ufPushPanel(`${ufBtn('Commit & Push', { dis: true })}${ufBtn('Commit', { kind: 'filled', dis: true })}`, { spinner: true });
TOPICS.push({
  id: 'push-stop', section: 'Thread', title: 'Stop a push', size: 'medium', rec: 'A',
  ask: 'Can a Commit & Push that hangs be stopped?',
  now: 'The thread panel’s Commit block (`thread_inspector/git.rs`) has a message, Commit & Push and Commit. While it runs, the row shows a spinner and both buttons are off; a push can’t be stopped and runs until git gives up (`git_actions.rs`, with no password prompt). The Commit block shows by default; the panel’s blocks can each be hidden.',
  nowImg: 'img/now-push-stop.png',
  options: [
    { key: 'A', name: 'Stop while it pushes', from: 't3code 2becd9857',
      desc: 'While pushing, the buttons give way to “Pushing… 6s” and Stop. Stop ends git’s push; the commit stays, and a push the remote already took isn’t undone. The outcome says “Committed a1b2c3d; push stopped”.',
      good: 'A push stuck on a slow or unreachable remote no longer holds the block.', cost: 'Stopping mid-push can leave the remote either way; the outcome has to say so.',
      mock: () => ufPushPanel(`<span class="grow xs mu row g1"><span class="uf-spin muted"></span>Pushing… 6s</span>${ufBtn('Stop', { kind: 'danger', icon: 'stop' })}`) },
    { key: 'B', name: 'Stop, and git hidden by default', from: 't3code 2becd9857 (Git actions hidden by default)',
      desc: 'As A, and the Commit block starts hidden for everyone, as t3code now hides its Git actions; a right-click in the panel (its blocks menu) shows it again.',
      good: 'A quieter panel for people who commit from the terminal or let agents commit.', cost: 'Those who use it lose it after an update until they turn it back on.',
      mock: () => ufPanel(`${UF_PANEL_TOP}${UF_PANEL_CHANGES}<div class="d2-menu uf-abs" style="left:24px;top:110px;width:230px"><div class="menu-head">Top</div>${[['branch', 'Branch', true], ['git-commit', 'Commit', false], ['file-diff', 'Changes', true], ['globe', 'Servers', true]].map(([icon, label, on]) => `<div class="menu-row" style="${on ? '' : 'opacity:.5'}">${ic('grip', 'xs mu')}${ic(icon, 'sm mu')}<span class="grow">${label}</span>${ic(on ? 'eye' : 'eye-off', 'xs mu')}</div>`).join('')}</div>`, { w: 300, h: 300 }) },
    DONT('a push runs until git ends it.', () => NOW['push-stop']()),
  ],
});
