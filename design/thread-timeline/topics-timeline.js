// Thread timeline: the running turn, tool groups between messages, thoughts, the finished turn's
// fold, viewed images and the reply's buttons, as t3code's MessagesTimeline draws them.

const TL_NOW_RUNNING = 'While a turn runs: “Working for 1m 56s ›” with no line under it, and under it only the latest tool call as a live line (“Running ./tooling/bundle-mac.sh…”). Everything else the turn did so far, its messages included, is folded away behind the chevron.';
const TL_NOW_DONE = 'Once the turn ends: “Worked for 21m 58s ›” and the changes (+318 −0), then every image the turn viewed as large thumbnails, even while the turn is folded, then the last reply. No line under the fold. Opened, the turn’s rows come back one by one; runs of tool calls between messages are no longer grouped (they were, before the December 8 switch to t3code’s fold).';

// The running turn, as each option of the first two topics lays it out.
const tlLive = (target) => tlLine('terminal', `${tlShimmer('Running')} ${target}`, { color: 'var(--mu)' });
const tlRunningT3 = ({ chevron = false } = {}) => tlFrame(`${tlBubble(TL_ASK)}${tlWorking('1m 56s', { chevron })}${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1)}${tlPara(TL_MSG2, 'padding-top:10px')}${tlCall(TL_CALLS.edit)}${tlLive(code('cargo test -p app'))}`);

TOPICS.push({
  id: 'working', section: 'While it works', title: 'The line at the head of a running turn',
  size: 'wide', rec: 'A',
  now: TL_NOW_RUNNING, nowImg: 'img/now-working.png',
  issues: ['No line under it, so it doesn’t read as the head of the turn.', 'The chevron hides the turn’s own messages while it works.'],
  options: [
    {
      key: 'A', name: 't3code’s working row', from: 't3code WorkingTimelineRow',
      desc: '“Working for 1m 56s” in muted text, counting each second, no chevron, and a full-width hairline under it; the turn shows below it as it happens.',
      good: 'Exactly t3code; the line marks where the turn starts.', cost: 'Nothing to click: what the turn did is always shown.',
      mock: () => tlRunningT3(),
    },
    {
      key: 'B', name: 'Today’s, with the line', from: 'agentZ today + t3code’s hairline',
      desc: '“Working for 1m 56s ›” keeps its chevron to fold the turn so far; the hairline goes under it.',
      good: 'A long turn stays short while it runs.', cost: 'Folded, you only see the latest step (today’s complaint).',
      mock: () => tlFrame(`${tlBubble(TL_ASK)}${tlWorking('1m 56s', { chevron: true })}${tlLive(code('cargo test -p app'))}`),
    },
    {
      key: 'C', name: 'At the foot of the turn', from: 'Claude desktop',
      desc: 'The turn shows as it happens with no head row; “Working for 1m 56s” and a spinner sit under its last row, just above the composer.',
      good: 'Your eye stays at the bottom, where new rows land.', cost: 'Not t3code; the timer moves down as the turn grows.',
      mock: () => tlFrame(`${tlBubble(TL_ASK)}${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1)}${tlPara(TL_MSG2, 'padding-top:10px')}${tlCall(TL_CALLS.edit)}${tlLive(code('cargo test -p app'))}<div class="row g15" style="padding:10px 4px;color:var(--mu);font-size:14px"><span style="color:var(--ph);display:inline-flex">${ic('loader', 'sm')}</span>Working for 1m 56s</div>`),
    },
  ],
});

TOPICS.push({
  id: 'live', section: 'While it works', title: 'What shows under it while it works',
  size: 'wide', rec: 'A',
  now: TL_NOW_RUNNING, nowImg: 'img/now-working.png',
  options: [
    {
      key: 'A', name: 'The turn as it will read', from: 't3code work-live and thinking rows',
      desc: 'Its messages in full, each finished run of tool calls as one line, the running call as a live line with a shimmer, and “Thinking” with the brain at the end while nothing else runs.',
      good: 'You can read the turn while it works; nothing jumps when it ends but the fold.', cost: 'A long turn is long while it runs.',
      mock: () => tlFrame(`${tlBubble(TL_ASK)}${tlWorking()}${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1)}${tlPara(TL_MSG2, 'padding-top:10px')}${tlCall(TL_CALLS.edit)}${tlCall(TL_CALLS.test2)}${tlThought({ live: true, text: 'Both tests pass. I’ll compare the two screenshots…' })}`),
    },
    {
      key: 'B', name: 'Only the latest step', from: 'agentZ today',
      desc: 'Under the working row, one live line: the call running now, or the latest. The rest waits behind the chevron.',
      good: 'Short and calm.', cost: 'The agent’s messages are hidden until you open it.',
      mock: () => tlFrame(`${tlBubble(TL_ASK)}${tlWorking('1m 56s', { chevron: true })}${tlLive(code('cargo test -p app'))}`),
    },
    {
      key: 'C', name: 'Every call as a row', from: 'Zed’s agent panel',
      desc: 'Messages in full and every tool call as its own row as it comes; runs fold into one line only once the turn ends.',
      good: 'Every step in view.', cost: 'A busy turn fills the screen with rows; groups jump when it ends.',
      mock: () => tlFrame(`${tlBubble(TL_ASK)}${tlWorking()}${tlPara(TL_MSG1)}${tlGroupRows(TL_GROUP1)}${tlPara(TL_MSG2, 'padding-top:6px')}${tlCall(TL_CALLS.edit)}${tlLive(code('cargo test -p app'))}`),
    },
  ],
});

// Tool groups between messages.
const tlGroupMock = (line, open = false, rowsOpts = {}) => tlFrame(`${tlPara(TL_MSG1)}${line}${open ? tlGroupRows(TL_GROUP1, rowsOpts) : ''}${tlPara(TL_MSG2, 'padding-top:10px')}`, { h: open ? 300 : 200 });
TOPICS.push({
  id: 'groups', section: 'Tool calls', title: 'A run of tool calls between messages',
  size: 'wide', rec: 'A',
  ask: 'Each run of calls between two messages folds to one line. Which line? (Each mock shows it closed, then opened.)',
  now: 'Inside a finished turn, each call is its own row. Before December 8, a run of calls folded to one line in t3code’s words, and you picked (tool-calls-2, 12B) the changes and “1 failed” at its end.', nowImg: 'img/now-worked.png',
  options: [
    {
      key: 'A', name: 't3code’s words', from: 't3code work-toggle row',
      desc: 'The icon of what it mostly did (a hammer when mixed) and “Read 2 files, ran 1 command, and performed 1 other action”; a click opens its rows under it, scrolling past 18 rem. A lone call is just its row.',
      good: 'Exactly t3code.', cost: 'Doesn’t say what it changed until opened.',
      mock: () => tlFrame(`${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1)}${tlPara(TL_MSG2, 'padding-top:10px')}${tlGroupLine(TL_GROUP2)}${tlHair('margin:14px 0')}${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1, { open: true })}${tlGroupRows(TL_GROUP1)}`, { h: 420 }),
    },
    {
      key: 'B', name: 'Words, then changes', from: 't3code + your pick 12B (tool-calls-2)',
      desc: 'A’s line, with the lines it changed (+84 −31) and, if a call failed, “1 failed” in red at its end.',
      good: 'You see what a run changed without opening it.', cost: 'One more thing on each line than t3code.',
      mock: () => tlFrame(`${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1, { extra: '<span class="sm" style="color:var(--del);margin-left:8px">1 failed</span>' })}${tlPara(TL_MSG2, 'padding-top:10px')}${tlGroupLine(TL_GROUP2, { extra: `<span class="sm" style="margin-left:8px">${TL_GROUP2.changes}</span>` })}${tlHair('margin:14px 0')}${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1, { open: true, extra: '<span class="sm" style="color:var(--del);margin-left:8px">1 failed</span>' })}${tlGroupRows(TL_GROUP1)}`, { h: 420 }),
    },
    {
      key: 'C', name: 'Words with a chevron', from: 't3code + Zed’s disclosure',
      desc: 'A’s line with a small chevron after the words, so it reads as something that opens.',
      good: 'Says it opens.', cost: 'Not in t3code, which relies on hover.',
      mock: () => tlFrame(`${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1, { chevron: true })}${tlPara(TL_MSG2, 'padding-top:10px')}${tlGroupLine(TL_GROUP2, { chevron: true })}${tlHair('margin:14px 0')}${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1, { open: true, chevron: true })}${tlGroupRows(TL_GROUP1)}`, { h: 420 }),
    },
  ],
});

TOPICS.push({
  id: 'rows', section: 'Tool calls', title: 'A tool call’s row and icon',
  size: 'wide', rec: 'A',
  ask: 'In an opened group (or a lone call), how does each call read?',
  now: 'Zed’s rows: the file’s own icon for reads and edits (your pick 1B in tool-calls), a terminal for commands, a hammer for others; the label in words.', nowImg: 'img/now-working.png',
  options: [
    {
      key: 'A', name: 't3code’s icons by kind', from: 't3code workEntryIconName',
      desc: 'An eye for reads, a pen-in-square for edits, a terminal for commands, a magnifier for code searches, a globe for the web, a wrench for other tools, a bot for subagents; muted, 16 px; the time shows on hover at the right; a failed call gets a red ✕.',
      good: 'Exactly t3code; one look for every agent.', cost: 'Drops the file-type icons you picked in October.',
      mock: () => tlFrame(`${tlGroupLine(TL_GROUP1, { open: true })}${tlCall(TL_CALLS.read1)}${tlCall(TL_CALLS.search, { time: true })}${tlCall(TL_CALLS.read2)}${tlCall(TL_CALLS.test1, { failed: true })}${tlCall(TL_CALLS.edit)}${tlCall(TL_CALLS.img1)}`, { h: 230 }),
    },
    {
      key: 'B', name: 't3code’s rows, file icons', from: 't3code + your pick 1B (tool-calls)',
      desc: 'A’s rows, but reads and edits keep the file’s own icon (code, image, document).',
      good: 'Keeps a pick you made.', cost: 'Reads and edits look alike; t3code tells them apart.',
      mock: () => tlFrame(`${tlGroupLine(TL_GROUP1, { open: true })}${tlCall(TL_CALLS.read1, { icons: 'file' })}${tlCall(TL_CALLS.search, { icons: 'file', time: true })}${tlCall(TL_CALLS.read2, { icons: 'file' })}${tlCall(TL_CALLS.test1, { icons: 'file', failed: true })}${tlCall(TL_CALLS.edit, { icons: 'file' })}${tlCall(TL_CALLS.img1, { icons: 'file' })}`, { h: 230 }),
    },
  ],
});

TOPICS.push({
  id: 'thinking', section: 'Tool calls', title: 'Thinking',
  size: 'wide', rec: 'A',
  now: 'A thought is a row of its own: “Thinking” or “Thought” with a chevron, opening to the whole thought in muted text.', nowImg: 'img/now-working.png',
  options: [
    {
      key: 'A', name: 't3code’s thought rows', from: 't3code ReasoningTraceContent',
      desc: 'A thought is a row in its group: the brain, “Thought”, then its first lines in muted text, up to 4 lines; a click shows all of it. While it thinks, “Thinking” shimmers. A run of only thoughts reads “Thought (×3)”.',
      good: 'Exactly t3code; you read the gist without opening.', cost: 'Takes up to 4 lines per thought in an opened group.',
      mock: () => tlFrame(`${tlGroupLine(TL_GROUP1, { open: true })}${tlThought()}${tlCall(TL_CALLS.read1)}${tlCall(TL_CALLS.search)}${tlThought({ text: 'work_group is called once per row and walks the whole turn, so a folded turn costs the square of its length.' })}${tlCall(TL_CALLS.test1)}${tlHair('margin:12px 0')}${tlThought({ live: true, text: 'Both tests pass. I’ll compare the two screenshots…' })}`, { h: 330 }),
    },
    {
      key: 'B', name: 'One line per thought', from: 't3code’s live row, Codex app',
      desc: 'A thought is one line: the brain and “Thought”, its first words cut at the edge; a click opens it.',
      good: 'Thoughts take no more room than a tool call.', cost: 'You open them to read them.',
      mock: () => tlFrame(`${tlGroupLine(TL_GROUP1, { open: true })}${tlLine('brain', `<span style="color:var(--t)">Thought</span> ${TL_THOUGHT}`)}${tlCall(TL_CALLS.read1)}${tlCall(TL_CALLS.search)}${tlLine('brain', '<span style="color:var(--t)">Thought</span> work_group is called once per row and walks the whole turn, so a folded turn costs the square of its length.')}${tlCall(TL_CALLS.test1)}${tlHair('margin:12px 0')}${tlLine('brain', tlShimmer('Thinking'))}`, { h: 290 }),
    },
    {
      key: 'C', name: 'Zed’s thinking block', from: 'Zed agent panel',
      desc: '“Thinking” with a chevron; opened, the whole thought in a muted, bordered block.',
      good: 'Familiar from Zed.', cost: 'Not t3code; heavier than a row.',
      mock: () => tlFrame(`${tlGroupLine(TL_GROUP1, { open: true })}${tlLine('brain', `Thought <span style="display:inline-flex;vertical-align:middle;color:var(--ph)">${ic('chev-down', 'xs')}</span>`)}<div style="margin:2px 0 6px 30px;border-left:2px solid var(--b);padding:2px 10px;color:var(--mu);font-size:13px;line-height:20px">${TL_THOUGHT}</div>${tlCall(TL_CALLS.read1)}${tlCall(TL_CALLS.search)}${tlLine('brain', `Thought <span style="display:inline-flex;vertical-align:middle;color:var(--ph)">${ic('chev-right', 'xs')}</span>`)}${tlCall(TL_CALLS.test1)}`, { h: 290 }),
    },
  ],
});

// Images.
TOPICS.push({
  id: 'images', section: 'Tool calls', title: 'Images the work viewed',
  size: 'wide', rec: 'A',
  ask: 'Where do the screenshots a run read show? Each mock: the turn folded, then opened.',
  now: 'Every image the turn viewed shows under “Worked for”, even while the turn is folded.', nowImg: 'img/now-worked.png',
  issues: ['A folded turn still shows big thumbnails, so it isn’t folded.'],
  options: [
    {
      key: 'A', name: 'Under the run, inside the fold', from: 't3code viewed-images row',
      desc: 'Thumbnails sit at the end of the run that read them, shown while that run is closed. Folded under “Worked for”, the turn shows none.',
      good: 'Exactly t3code; a folded turn is one line.', cost: 'You open the turn to see what it looked at.',
      mock: () => tlFrame(`${tlBubble(TL_ASK)}${tlFold()}${tlPara(TL_REPLY)}${tlHair('margin:10px 0 14px;border-top:1px dashed var(--b);background:none')}${tlFold('Worked for 21m 58s', { open: true, hair: true })}${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1)}${tlPara(TL_MSG2, 'padding-top:10px')}${tlGroupLine(TL_GROUP2)}${tlGallery()}${tlPara(TL_REPLY)}`, { h: 640 }),
    },
    {
      key: 'B', name: 'Only in an opened run', from: 'new',
      desc: 'No thumbnails under a closed run; open the run and they sit at the end of its rows.',
      good: 'The thread stays text until you dig in.', cost: 'Two clicks to see an image; not t3code.',
      mock: () => tlFrame(`${tlBubble(TL_ASK)}${tlFold('Worked for 21m 58s', { open: true })}${tlPara(TL_MSG2)}${tlGroupLine(TL_GROUP2)}${tlPara(TL_REPLY, 'padding-top:10px')}${tlHair('margin:10px 0 14px;border-top:1px dashed var(--b);background:none')}${tlPara(TL_MSG2)}${tlGroupLine(TL_GROUP2, { open: true })}${tlGroupRows(TL_GROUP2)}${tlGallery()}`, { h: 600 }),
    },
    {
      key: 'C', name: 'Only in the read’s row', from: 'your pick 4B (tool-calls)',
      desc: 'No gallery: an image shows only when you open the call that read it, at most 384 px.',
      good: 'One place for each image.', cost: 'Hard to find what the agent looked at.',
      mock: () => tlFrame(`${tlPara(TL_MSG2)}${tlGroupLine(TL_GROUP2, { open: true })}${tlCall(TL_CALLS.edit)}${tlCall(TL_CALLS.test2)}${tlLine('eye', TL_CALLS.img1.label + ` <span style="display:inline-flex;vertical-align:middle;color:var(--ph)">${ic('chev-down', 'xs')}</span>`)}<div style="padding:4px 0 8px 30px">${tlShot('scroll-before.png', 300, 188)}</div>${tlCall(TL_CALLS.img2)}`, { h: 420 }),
    },
  ],
});

// The finished turn.
const tlDone = (fold, meta = tlMetaT3()) => `${tlBubble(TL_ASK)}${fold}${tlPara(TL_REPLY)}${meta}`;
TOPICS.push({
  id: 'fold', section: 'A finished turn', title: 'The fold over a finished turn',
  size: 'wide', rec: 'A',
  ask: 'Each mock: folded, then opened.',
  now: TL_NOW_DONE, nowImg: 'img/now-worked.png',
  options: [
    {
      key: 'A', name: 't3code’s turn fold', from: 't3code TurnFoldTimelineRow',
      desc: '“Worked for 21m 58s ›” in muted text with a hairline under it and the time on hover at the right; the reply below. Opened: the turn’s messages and runs in order. A stopped turn reads “You stopped after 3m 4s”.',
      good: 'Exactly t3code.', cost: 'Drops today’s +318 −0 from the fold (the panel’s Changes row has it).',
      mock: () => tlFrame(`${tlDone(tlFold('Worked for 21m 58s', { time: true }))}${tlHair('margin:4px 0 14px;border-top:1px dashed var(--b);background:none')}${tlFold('Worked for 21m 58s', { open: true })}${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1)}${tlPara(TL_MSG2, 'padding-top:10px')}${tlGroupLine(TL_GROUP2)}${tlGallery()}${tlPara(TL_REPLY)}`, { h: 700 }),
    },
    {
      key: 'B', name: 'With the turn’s changes', from: 't3code + agentZ today',
      desc: 'A’s fold with the lines the turn changed (+318 −0) after the chevron, as today.',
      good: 'Says what the turn changed at a glance.', cost: 'Not t3code.',
      mock: () => tlFrame(`${tlDone(tlFold('Worked for 21m 58s', { extra: '<span style="margin-left:6px"><span style="color:var(--ok)">+318</span> <span style="color:var(--del)">−0</span></span>' }))}${tlHair('margin:4px 0 14px;border-top:1px dashed var(--b);background:none')}${tlFold('Worked for 21m 58s', { open: true, extra: '<span style="margin-left:6px"><span style="color:var(--ok)">+318</span> <span style="color:var(--del)">−0</span></span>' })}${tlPara(TL_MSG1)}${tlGroupLine(TL_GROUP1)}${tlPara(TL_MSG2, 'padding-top:10px')}${tlGroupLine(TL_GROUP2)}${tlGallery()}${tlPara(TL_REPLY)}`, { h: 700 }),
    },
  ],
});

TOPICS.push({
  id: 'buttons', section: 'A finished turn', title: 'The buttons under the reply',
  size: 'medium', rec: 'B',
  now: 'Under each turn’s reply: the turn’s time (⏱ 21m 59s), the model (✧, on hover), Copy, Fork from This Response, and Start a Subchat.', nowImg: 'img/now-working.png',
  options: [
    {
      key: 'A', name: 't3code’s', from: 't3code AssistantMessageMeta',
      desc: 'Copy, Fork, Reply (quotes the reply into the composer), Read aloud, then the time it ended (9:52 AM); always shown under the turn’s reply.',
      good: 'Exactly t3code.', cost: 'Drops Start a Subchat; Reply and Read aloud are new to agentZ.',
      mock: () => tlFrame(`${tlPara(TL_REPLY)}${tlMetaT3()}`, { w: 560, h: 170 }),
    },
    {
      key: 'B', name: 't3code’s, with Subchat', from: 't3code + agentZ’s Subchat',
      desc: 'A’s buttons with Start a Subchat after Reply.',
      good: 'Keeps subchats one click from a reply.', cost: 'One button more than t3code.',
      mock: () => tlFrame(`${tlPara(TL_REPLY)}${tlMetaT3({ subchat: true })}`, { w: 560, h: 170 }),
    },
    {
      key: 'C', name: 'Today’s, restyled', from: 'agentZ today in t3code’s style',
      desc: 'Today’s set (turn time, model, Copy, Fork, Subchat) as t3code’s 24 px ghost buttons.',
      good: 'Nothing new to learn.', cost: 'Not t3code’s set.',
      mock: () => tlFrame(`${tlPara(TL_REPLY)}<div class="row" style="gap:2px;padding:0 2px 12px;font-size:12px;color:var(--ph)"><span class="row g1" style="margin-right:6px">${ic('clock', 'xs')}21m 59s</span>${tlBtn('sparkle')}${tlBtn('copy')}${tlBtn('fork')}${tlBtn('subchat')}</div>`, { w: 560, h: 170 }),
    },
  ],
});
