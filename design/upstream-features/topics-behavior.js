// Worktrees, and how a thread goes back to an agent after another one compacted it.

// A taken branch name ----------------------------------------------------------------------------
const ufWorktreePage = (modal) => ufDim(ufThread({ w: 760, h: 380 }), modal, { w: 760, h: 380, at: 'left:100px;top:70px' });
const ufToolResult = (lines) => `<div class="d2-pop" style="width:560px;padding:10px 12px;gap:6px"><div class="row g15 sm mu">${ic('worktree', 'xs')}agentz_thread_launch · workspaceStrategy</div><div class="uf-out" style="white-space:pre-wrap">${lines}</div></div>`;
NOW['branch-suffix'] = () => ufWorktreePage(ufWorktreeModal({ error: 'the branch `fix-login` already exists; choose another name' }));
TOPICS.push({
  id: 'branch-suffix', section: 'Worktrees', title: 'A branch name that’s taken', size: 'wide', rec: 'B',
  ask: 'What happens when a new worktree or pasture asks for a branch that exists?',
  now: 'Making a worktree or pasture checks the branch first and refuses a taken one: “the branch `fix-login` already exists; choose another name” (`workspaces.rs`, lines 85–98). That goes for New Worktree, an agent’s `workspaceStrategy.branch` in agentz_thread_launch and delegate_task, and agentz_workspace_handoff’s `branch`. Without a name the branch is agentz/<short id>, which doesn’t collide. An agent that picks a name like fix-login fails and has to try again.',
  nowImg: 'img/now-branch-suffix.png',
  options: [
    { key: 'A', name: 'Always a free suffix', from: 't3code 166f7d6fc, 4413b5b75',
      desc: 'A taken name gets the first free -2, -3, … (fix-login-2), for names you type and names agents ask for, checking nested names too (no fix-login/x beside fix-login). The dialog says so as you type (“it’ll be fix-login-2”), and the thread and the tool’s answer name the branch it really got.',
      good: 'Nothing fails for a name; agents never retry.', cost: 'Typing an existing branch you meant to open makes a new one instead (Open Worktree… is for that).',
      mock: () => ufWorktreePage(ufWorktreeModal({ hint: '<span class="xs mu">fix-login is taken: it’ll be fix-login-2</span>' })) },
    { key: 'B', name: 'A suffix for agents only', from: 'new, t3code’s suffix for agents',
      desc: 'Agents’ names get the free suffix as in A, and their tool answer names the branch made (“branch: fix-login-2”). New Worktree keeps refusing a name you typed, saying so as you type, so you choose.',
      good: 'Fixes where it matters (an agent can’t see your branches as you do) and never surprises you in the dialog.', cost: 'Two rules for one name check.',
      mock: () => frame(`<div class="col" style="gap:14px;padding:14px;height:100%">${ufToolResult('{"threadId": "t-0193", "workspace": {"type": "worktree", "branch": "fix-login-2",\n  "requestedBranch": "fix-login"}}')}${ufWorktreeModal({ error: 'fix-login is taken. Choose another name, or open it with Open Worktree….', footer: '<span class="grow">Worktree · a new branch and folder</span><span class="row g1" style="opacity:.45">Create<span class="uf-key">⏎</span></span>' })}</div>`, { w: 620, h: 330 }) },
    DONT('a taken name is refused for everyone, agents included.', () => NOW['branch-suffix']()),
  ],
});

// Parallel checkout ---------------------------------------------------------------------------------
const ufCommand = (title, lines, caption) => ufDiagram(`<span class="sm b5">${title}</span><div class="uf-out" style="font-size:12px;line-height:18px;padding:10px 12px">${lines}</div>${ufCaption(caption)}`, { w: 680, h: 210 });
TOPICS.push({
  id: 'checkout-workers', section: 'Worktrees', title: 'Faster worktree checkouts', size: 'medium', rec: 'A',
  ask: 'Should new worktrees check out files in parallel? (No UI: the mocks only show the command.)',
  now: 'A new worktree runs plain `git worktree add <path> <branch>` (`workspaces.rs`), which checks files out with one worker unless your git config sets `checkout.workers`. Pastures copy the folder instead (clonefile on macOS), so they don’t change.',
  options: [
    { key: 'A', name: 'Build it', from: 't3code e2088b0b0',
      desc: 'Run it as `git -c checkout.workers=N worktree add …`: N is the number of cores, capped at 6 on macOS (APFS serializes metadata writes, so more workers only contend), and 0 (one per core) on Linux and Windows. A `checkout.workers` in your own git config wins.',
      good: 'Big repositories’ worktrees appear sooner, with nothing to set.', cost: 'Uses more cores for the seconds a checkout takes.',
      mock: () => ufCommand('No UI: the command a new worktree runs', '<span style="color:var(--ph)"># macOS, 12 cores</span>\ngit -c checkout.workers=6 worktree add ~/.agentz/worktrees/storefront/fix-login fix-login\n<span style="color:var(--ph)"># Linux</span>\ngit -c checkout.workers=0 worktree add …', 'Not set when your git config already has checkout.workers.') },
    DONT('git’s default, one worker, unless your git config says otherwise.', () => ufCommand('No UI: the command a new worktree runs today', 'git worktree add ~/.agentz/worktrees/storefront/fix-login fix-login', 'One checkout worker, git’s default, unless your git config sets checkout.workers.')),
  ],
});

// Switching back after a compaction -------------------------------------------------------------------
const ufSwitchDiagram = (laneB, caption) => ufDiagram(`<span class="sm b5">Claude → Codex → back to Claude</span>
  ${ufLane('Conversation', `${ufTurn('1–4')}${ufArrow()}${ufTurn('switch to Codex', { agent: 'codex' })}${ufArrow()}${ufTurn('5–9', { agent: 'codex' })}${ufArrow()}${ufTurn('Codex compacts 1–9', { kind: 'compact' })}${ufArrow()}${ufTurn('10', { agent: 'codex' })}${ufArrow()}${ufTurn('back to Claude')}`)}
  ${ufLane('Claude gets', laneB)}${ufCaption(caption)}`, { w: 860, h: 200 });
TOPICS.push({
  id: 'compaction-switch', section: 'Agent switching', title: 'Going back to an agent after another one compacted', size: 'wide', rec: 'B',
  ask: 'After Codex compacted the thread, what does Claude get when you switch back?',
  now: 'Switching agents keeps the old agent’s session (`thread_details.rs` lines 144–152, `other_sessions`, with how many entries it had seen). Switching back resumes that session and hands it what came since. If the other agent compacted meanwhile, Claude still resumes its own session from before, with the whole history the compaction dropped, plus a handoff of everything since.',
  options: [
    { key: 'A', name: 'Keep resuming', from: 'today',
      desc: 'Claude resumes its old session with turns 1–4 as it had them, and gets 5–10 as a handoff, as today. Named here to compare; it’s what Don’t build keeps.',
      good: 'Claude keeps its own detail of 1–4.', cost: 'The compaction is undone for Claude: it carries the long history plus a long handoff, and its context fills sooner.',
      mock: () => ufSwitchDiagram(`${ufTurn('its session: 1–4')}${ufTurn('+ handoff of 5–10', { kind: 'new' })}`, 'The context Codex compacted comes back on Claude’s side.') },
    { key: 'B', name: 'A new session after a compaction', from: 't3code 2d59394e6',
      desc: 'A finished compaction by another agent retires the sessions from before it: switching back starts Claude on a new session with a handoff of the thread as it stands after the compaction (its summary and what came after). Without a compaction in between, it resumes as today.',
      good: 'The compaction holds for whichever agent goes on; no context comes back that was dropped on purpose.', cost: 'Claude loses its own detail of 1–4, keeping only the summary.',
      mock: () => ufSwitchDiagram(`${ufTurn('its session: 1–4', { kind: 'dim' })}${ufTurn('new session: summary of 1–9 + 10', { kind: 'new' })}`, 'Claude’s old session is retired, as t3code does since 2d59394e6.') },
    { key: 'C', name: 'Ask on the way back', from: 'new',
      desc: 'Switching back after another agent compacted asks: Resume Claude’s Session (its history from before, and what came since) or Start Fresh (the summary and what came after).',
      good: 'You decide each time, with both costs named.', cost: 'A question on every such switch, about something most people don’t want to weigh.',
      mock: () => ufDim(ufThread({ w: 760, h: 380 }), ufDialog('Codex compacted this thread', '<span>Claude’s session is from before the compaction. Resume it with everything since, or start Claude fresh from the summary?</span>', `${ufBtn('Cancel')}${ufBtn('Resume Claude’s Session')}${ufBtn('Start Fresh', { kind: 'filled' })}`, { w: 460 }), { w: 760, h: 380 }) },
    DONT('Claude resumes its old session plus a handoff (A).', () => ufSwitchDiagram(`${ufTurn('its session: 1–4')}${ufTurn('+ handoff of 5–10', { kind: 'new' })}`, 'Today: the context Codex compacted comes back on Claude’s side.')),
  ],
});
