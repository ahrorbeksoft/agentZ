// Settings: dictation's vocabulary and pausing an account.

// Vocabulary ----------------------------------------------------------------------------------
const ufCleanupSection = () => d2Section('Clean-up', [
  d2Row('Clean up dictations', 'When you finish a dictation of three words or more, a coding agent’s CLI drops filler words and fixes grammar, punctuation and misheard words. Only the text is sent.', d2Switch(true)),
  d2Row('Provider', '', d2Select('Claude Code'), { compact: true }),
  d2Row('Model', 'The model the CLI cleans up with.', d2Select('Haiku 5.5'), { compact: true }),
  d2Row('Instructions', 'What the CLI is told to do with the words.', d2Select('Built-in')),
].join(''), { note: 'Shorter dictations go in as heard. While it works the words stay dimmed; Skip or Escape keeps them as heard, and ⌘Z after it brings them back.' });
const ufDictationSection = () => d2Section('Dictation', [
  d2Row('Shortcut', 'Starts and stops voice input while a message box has focus.', '<span class="d2-key">⌥</span><span class="d2-key">Space</span>', { compact: true }),
  d2Row('When I finish', 'Keep the transcript in the composer, or send it.', d2Select('Keep it to edit'), { compact: true }),
].join(''));
const ufDictationPage = (sections, { h = 700 } = {}) => d2Settings('Dictation', sections.join(''), { w: 1000, h });
const UF_VOCAB_LINES = ['agentZ', 'tinyasr', 'Postgres', 'k eight s → k8s', 'pasture', 'Ahrorbek'];
NOW.vocabulary = () => ufDictationPage([ufDictationSection(), ufCleanupSection()]);
TOPICS.push({
  id: 'vocabulary', section: 'Dictation', title: 'Words dictation should spell your way', size: 'wide', rec: 'A',
  ask: 'How do you teach dictation your names and terms?',
  now: 'Settings › Dictation has Dictation (shortcut, mode, when I finish, tones, microphone), the languages, and Clean-up (Clean up dictations, Provider, Model, Reasoning effort, Instructions, Try It). There’s no vocabulary: recognized text goes in as tinyasr hears it, and the clean-up prompt (`dictation/cleanup.rs`, built-in or your own instructions) knows none of your words. tinyasr takes no word hints that I found, so a vocabulary can only work after recognition.',
  nowImg: 'img/now-vocabulary.png',
  options: [
    { key: 'A', name: 'A Vocabulary field', from: 'Dictator cf87d1a, a6608ef, 4a22102, 447ec03, 6398bb2, 1ecf4ca',
      desc: 'A Vocabulary section with one text field, one entry a line: a word as it should be written (“tinyasr”), or heard → written (“k eight s → k8s”). Replacements apply to every dictation as whole words; the words go to clean-up as “Spell these terms exactly like this when the transcript has a word that sounds like one of them: …” (the first 100, up to 2,000 characters), and clean-up’s check accepts them as stand-ins for what was heard. Lines it can’t use are listed under it (“Not applied: …, repeated”). Dictator’s Import from Handy is left out.',
      good: 'Dictator’s rules and limits, already worked out; fast to edit a long list.', cost: 'A free-form field means a small syntax (the arrow) to learn.',
      mock: () => ufDictationPage([ufDictationSection(), d2Section('Vocabulary', d2Row('', '', d2Area(UF_VOCAB_LINES.join('<br>'), { h: 118 })), { note: 'Words and names dictation should spell right. One per line: heard → written, or just a word. With clean-up on, they’re sent with the text to its CLI.' }), ufCleanupSection()], { h: 760 }) },
    { key: 'B', name: 'A table of terms', from: 'new, over Dictator’s term (written, heard)',
      desc: 'The same behavior as A, entered as rows: Written, and Sounds like (optional, several separated by commas), with Add Term and a × on each.',
      good: 'No syntax; each term’s parts are labeled.', cost: 'Slower for a long list, and more UI to build than a field.',
      mock: () => ufDictationPage([ufDictationSection(), d2Section('Vocabulary', [
        `<div class="row xs" style="padding:8px 16px;gap:12px;color:var(--mu);border-bottom:1px solid var(--b)"><span style="width:200px">Written</span><span class="grow">Sounds like</span></div>`,
        ...[['agentZ', 'agent z, agent zed'], ['tinyasr', 'tiny asr'], ['k8s', 'k eight s, kates'], ['Ahrorbek', '']].map(([written, heard]) => `<div class="row" style="padding:6px 16px;gap:12px;border-bottom:1px solid var(--b)">${d2Field(written, { w: 200 })}${d2Field(heard, { w: 300, placeholder: 'Optional' })}<span class="grow"></span>${ic('x', 'xs mu')}</div>`),
        `<div class="row sm" style="padding:8px 16px;gap:6px;color:var(--mu)">${ic('plus', 'xs')}Add Term</div>`,
      ].join(''), { note: 'With clean-up on, the written words are sent with the text to its CLI.' }), ufCleanupSection()], { h: 760 }) },
    { key: 'C', name: 'Words for clean-up only', from: 'new, Dictator’s glossary alone',
      desc: 'A Terms field in the Clean-up section: words as written, one a line, given to the clean-up prompt and its check. Nothing is replaced, and with clean-up off it does nothing.',
      good: 'Smallest: no replacement rules on recognized text.', cost: 'Short dictations (under three words) and clean-up off get no help.',
      mock: () => ufDictationPage([ufDictationSection(), d2Section('Clean-up', [
        d2Row('Clean up dictations', 'When you finish a dictation of three words or more, a coding agent’s CLI drops filler words and fixes grammar, punctuation and misheard words. Only the text is sent.', d2Switch(true)),
        d2Row('Provider', '', d2Select('Claude Code'), { compact: true }),
        d2Row('Terms', 'Spelled exactly like this when the words sound like one of them. One a line.', ''),
        d2Row('', '', d2Area('agentZ<br>tinyasr<br>Postgres<br>k8s', { h: 92 })),
      ].join(''))], { h: 700 }) },
    DONT('no vocabulary; words go in as heard, and clean-up knows none of yours.', () => NOW.vocabulary()),
  ],
});

// Pause an account ------------------------------------------------------------------------------
const ufAccountsPage = (lines, over = '', { h = 470 } = {}) => {
  const page = ufAgentPage(lines, { w: 720, h });
  return over ? ufDim(page, over, { w: 720, h, at: 'left:60px;top:390px' }) : page;
};
NOW['pause-account'] = () => ufAccountsPage(ufLines(UF_ACCOUNTS), `${ufAccountCard(UF_ACCOUNTS[2], { more: true, rows: [ufRow('When a limit is reached', '', d2Select('Stop'))], menu: ufMenu(UF_ACCOUNT_MENU, { w: 230, style: 'right:40px;top:44px' }) })}`, { h: 760 });
TOPICS.push({
  id: 'pause-account', section: 'Accounts', title: 'Pause an account', size: 'wide', rec: 'A',
  ask: 'How do you set an account aside without losing it?',
  now: 'Settings › Agents › an agent › Account lists its accounts as lines; a line opens its card (avatar, name, plan, limits, When a limit is reached, ⋯). The ⋯ menu has Rename…, Use for New Threads, Color, Refresh Usage, Open Usage Page, Show in Finder, Log Out and Remove Account…. Setting one aside means Log Out (its login is gone) or Remove (everything is gone); otherwise its usage is still read and it’s still offered.',
  nowImg: 'img/now-pause-account.png',
  options: [
    { key: 'A', name: 'An Enabled switch on its card', from: 'OpenUsage 235cdf5, ecfa390',
      desc: 'An Enabled row on the account’s card. Off, the account keeps its login, name, color and settings; its usage isn’t read; it’s left out of the Usage sheet, the composer’s gauge, the agent pickers and orchestrator_capabilities, and no new thread or limit switch goes to it (a paused default hands New Threads to the next account). Its line says Paused. Threads already on it keep it. Turning it back on reads its usage again.',
      good: 'OpenUsage’s model; easy to find where the account’s other settings are.', cost: 'Every place that lists accounts has to leave paused ones out.',
      mock: () => ufAccountsPage(ufLines(UF_ACCOUNTS, { paused: 2 }), ufAccountCard(UF_ACCOUNTS[2], { paused: true, rows: [ufRow('Enabled', 'Off: its login and settings are kept, its usage isn’t read, and new threads don’t use it.', d2Switch(false)), ufRow('When a limit is reached', '', d2Select('Stop'))] }), { h: 640 }) },
    { key: 'B', name: 'Pause Account in the ⋯ menu', from: 'new placement of OpenUsage’s Enabled',
      desc: 'The same behavior, from Pause Account… in the ⋯ menu (Resume Account once paused), beside Log Out and Remove Account….',
      good: 'Sits with the other ways to stop using an account, where you’d look for them.', cost: 'Its state shows only as the Paused tag; there’s no switch to read at a glance.',
      mock: () => ufAccountsPage(ufLines(UF_ACCOUNTS), ufAccountCard(UF_ACCOUNTS[2], { more: true, rows: [ufRow('When a limit is reached', '', d2Select('Stop'))], menu: ufMenu([...UF_ACCOUNT_MENU.slice(0, 8), ['Pause Account', { icon: 'pause', hl: true }], ...UF_ACCOUNT_MENU.slice(8)], { w: 230, style: 'right:40px;top:44px' }) }), { h: 760 }) },
    DONT('Log Out or Remove Account are the only ways to stop using an account.', () => NOW['pause-account']()),
  ],
});
