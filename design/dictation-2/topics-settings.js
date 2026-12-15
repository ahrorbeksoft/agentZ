// Dictation 2, Settings › Dictation: the page, the language packs, the first download from the
// composer, and the shortcut.

const D2_SETTINGS_NOW = 'No page today: Settings’ nav goes General, Account, Appearance, Notifications, Permissions, then Threads (with Thread titles), Agents and Machines. The picture is today’s Settings › Thread titles, captured from the Linux app, the nearest page to this one.';
const D2_SETTINGS_IMG = 'img/now-thread-titles-crop.png';

// Rows the options share.
const d2Lang = (name, control, sub = '') => d2Row(name, sub, control, { compact: true });
const d2Ready = () => `<span style="color:var(--ok);display:inline-flex">${ic('check', 'sm')}</span>`;
const d2ShortcutRow = () => d2Row('Shortcut', 'Tap to start and stop, or hold it to talk until you let go. Escape cancels.', `${d2Key('⌘')}${d2Key('⇧')}${d2Key('D')}`);
const d2FinishRow = () => d2Row('When I finish', 'Keep the words in the composer to read and edit, or send them as soon as they’re in.', d2Select('Keep the Text'));
const d2SoundsRow = () => d2Row('Start and stop tones', 'A soft rising tone when it starts listening and a falling one when it finishes.', d2Switch(true));
const d2MicRow = () => d2Row('Microphone', 'Automatic follows the system input, avoiding a Bluetooth microphone when another is there.', d2Select('Automatic · MacBook Pro Microphone'));
const d2PermissionRow = () => d2Row('Microphone access', 'Allowed. macOS asks the first time dictation starts.', d2Ready());
const d2CleanupRows = () => d2Row('Clean up dictations', 'A coding agent’s CLI on this Mac tidies each dictation: punctuation, filler words, spoken corrections. Only the text is sent.', d2Switch(true))
  + d2Row('Provider', 'The CLI that cleans up.', d2Select('Claude'))
  + d2Row('Model', 'The model the CLI cleans up with.', d2Select('Claude Haiku 4.5'));
const d2LanguagesShort = () => d2Row('Auto-Detect', 'agentZ hears which of your languages you speak.', d2Switch(true))
  + d2Lang('English', d2Ready())
  + d2Lang('Russian', d2Ready())
  + d2Lang('Uzbek', `${d2Select('Latin')}${d2Ready()}`)
  + d2Row('All languages', '59 languages in 25 packs of 30 to 39 MB; only the ones you pick are downloaded.', d2Btn('Add Language…'));

TOPICS.push({
  id: 'page', section: 'Settings › Dictation', title: 'The page', size: 'wide', rec: 'A',
  ask: 'What’s on Settings › Dictation, and how is it laid out?',
  now: `${D2_SETTINGS_NOW} Before it was removed, Dictation was a page after Permissions (macOS only): When I finish (Keep the text / Send it), the start and stop tones, Languages (25 packs, each a switch), Microphone (“Automatic · MacBook Pro Microphone”), the push-to-talk key and its mode, and Permissions rows for the microphone and Accessibility with Open System Settings. Ovoz’s Settings is a window of seven panes: General, Shortcut, Languages, Output, Clean-up, Sounds, History.`,
  nowImg: D2_SETTINGS_IMG,
  options: [
    { key: 'A', name: 'One page, four sections', from: 'agentZ before removal, with Clean-up added',
      desc: 'Dictation, after Permissions in the nav. Languages first, then Dictation (shortcut, when I finish, tones, microphone), Clean-up, and the microphone’s permission. What other apps need (the push-to-talk key, Accessibility) stays in Ovoz.',
      good: 'Everything on one scroll, in the order you set it up.', cost: 'A long page once languages are listed.',
      mock: () => d2Settings('Dictation', d2Section('Languages', d2LanguagesShort())
        + d2Section('Dictation', d2ShortcutRow() + d2FinishRow() + d2SoundsRow() + d2MicRow())
        + d2Section('Clean-up', d2CleanupRows())
        + d2Section('Permissions', d2PermissionRow()), { h: 1100 }) },
    { key: 'B', name: 'Essentials, the rest under Advanced', from: 't3code’s Voice settings (`AdvancedGroup`)',
      desc: 'The page shows Languages and the Clean up dictations switch. Microphone, Shortcut, Clean-up’s model and instructions, and Sounds are closed groups under them, each with a one-line summary.',
      good: 'Short at first sight; the defaults carry most people.', cost: 'The shortcut and the clean-up model are a click away.',
      mock: () => d2Settings('Dictation', d2Section('Languages', d2LanguagesShort())
        + d2Section('Clean-up', d2Row('Clean up dictations', 'A coding agent’s CLI on this Mac tidies each dictation. Only the text is sent.', d2Switch(true)))
        + d2Group('Shortcut', '⌘⇧D · tap or hold')
        + d2Group('Microphone', 'Automatic · MacBook Pro Microphone')
        + d2Group('Clean-up', 'Claude · Claude Haiku 4.5 · built-in instructions')
        + d2Group('Sounds', 'Start and stop tones on'), { h: 730 }) },
    { key: 'C', name: 'Tabs across the page', from: 'Ovoz’s panes (`design/final`, 19)',
      desc: 'Ovoz’s panes as tabs under the page’s header: General (when I finish, tones, microphone, permission), Languages, Shortcut, Clean-up.',
      good: 'Each part is short; the same split as Ovoz.', cost: 'No other Settings page has tabs; search has to open the right one.',
      mock: () => d2Settings('Dictation', d2Tabs(['General', 'Languages', 'Shortcut', 'Clean-up'], 'Languages')
        + d2Section('Languages', d2LanguagesShort()), { h: 490 }) },
    { key: 'D', name: 'Two pages: Dictation, and Generated text', from: 'new (t3code’s Text generators lists titles and voice clean-up as tasks of one page)',
      desc: 'Dictation keeps languages, the shortcut and the microphone. Clean-up moves beside thread titles: the Thread titles page becomes Generated text, with a Thread titles section and a Dictation clean-up section of the same rows.',
      good: 'One place for “which CLI writes text for agentZ”.', cost: 'Titles are per machine and clean-up is this Mac’s, on one page; a page renamed.',
      mock: () => d2Settings('Generated text', d2Section('Thread titles', d2Row('Generate thread titles', 'Titles a thread from its first message when its agent doesn’t name it.', d2Switch(true))
          + d2Row('Provider', 'The CLI that writes the titles.', d2Select('Codex')) + d2Row('Model', 'The model the CLI writes titles with.', d2Select('GPT-6-Luna')))
        + d2Section('Dictation clean-up', d2CleanupRows(), { note: 'On this Mac only: dictation runs in the app.' }), { h: 660, rename: ['Thread titles', 'Generated text'] }) },
    { key: 'E', name: 'Languages and Clean-up only', from: 'new (“don’t invent extras”)',
      desc: 'Two sections. The rest has no setting: ⌘⇧D is fixed, the words always stay in the composer, the microphone is automatic, and there are no tones.',
      good: 'The least to build and to read.', cost: 'Drops “Send it”, the tones and the microphone choice you had before.',
      mock: () => d2Settings('Dictation', d2Section('Languages', d2LanguagesShort()) + d2Section('Clean-up', d2CleanupRows()), { h: 690 }) },
  ],
});

TOPICS.push({
  id: 'languages', section: 'Settings › Dictation', title: 'Languages and their packs', size: 'wide', rec: 'A',
  ask: 'How do you pick languages, and see what’s downloaded?',
  now: `${D2_SETTINGS_NOW} Before it was removed: tinyasr’s 25 packs, named by their languages (“English, Russian, Ukrainian”) with their size and a switch. On downloaded it (the first also brought 6.5 MB the models share), “Downloading · 43%” showed on the row, a failure said “Download failed … Turn it off and on to try again”, and off removed the file. Uzbek was always Latin. Ovoz since lists the 59 languages one row each, with Download, Select (its pack is already here), a progress bar, a ⋯ menu to remove, a writing-system menu (Uzbek Latin / Mixed / Cyrillic) and an Auto-Detect switch (\`design/final\`, 20 to 22).`,
  nowImg: D2_SETTINGS_IMG,
  options: [
    { key: 'A', name: 'A row per language', from: 'Ovoz’s picks (`design/final`, 20–22; Telegram’s `SpeechSettingsActivity`)',
      desc: 'Auto-Detect, then Your languages (each ready with ✓, its writing system as a menu, ⋯ to remove), then All languages alphabetically with the pack’s size and Download, or Select when its pack is already here. A download shows a progress bar on its row.',
      good: 'You pick languages, not packs; Ovoz’s code and picks as they are.', cost: '59 rows to scroll.',
      mock: () => d2Settings('Dictation', d2Section('Languages', d2Row('Auto-Detect', 'agentZ hears which of your languages you speak.', d2Switch(true)))
        + d2Section('Your languages', d2Lang('English', `${d2Ready()}${ibtn('more')}`) + d2Lang('Russian', `${d2Ready()}${ibtn('more')}`) + d2Lang('Uzbek', `${d2Select('Latin')}${d2Progress(43)}${d2Muted('15 of 34 MB')}${ibtn('x')}`))
        + d2Section('All languages', d2Lang('Afrikaans', `${d2Muted('38 MB')}${d2Btn('Download')}`) + d2Lang('Albanian', `${d2Muted('37 MB')}${d2Btn('Download')}`) + d2Lang('Arabic', `${d2Muted('31 MB')}${d2Btn('Download')}`)
          + d2Lang('Azerbaijani', `${d2Muted('31 MB')}${d2Btn('Download')}`) + d2Lang('Ukrainian', d2Btn('Select'), 'Its pack is already here'), { note: 'The first download also brings 6.5 MB the models share.' }), { h: 720 }) },
    { key: 'B', name: 'A row per pack, with a switch', from: 'agentZ before removal (`settings_page/dictation.rs`)',
      desc: 'The 25 packs, named by their languages, each with its size and a switch. On downloads it, off removes it; progress and failure show under the name.',
      good: 'Shows what is really downloaded; built once already.', cost: 'You look for “Uzbek” inside “English, Uzbek”; no writing system or Auto-Detect choice.',
      mock: () => d2Settings('Dictation', d2Section('Languages', d2Row('English, Russian, Ukrainian', '33 MB · Downloaded', d2Switch(true)) + d2Row('English, Spanish, Italian, Portuguese', '32 MB', d2Switch(false))
        + d2Row('English, Uzbek', 'Downloading · 43%', d2Switch(true)) + d2Row('English, Persian', '30 MB', d2Switch(false)) + d2Row('English, Khmer', '30 MB', d2Switch(false)) + d2Row('Arabic', '31 MB', d2Switch(false)),
        { note: 'Speech is recognized on this Mac with Telegram’s tinyasr models. Each pack downloads once; the first also brings 6.5 MB the models share. Turning one off removes it.' }), { h: 620 }) },
    { key: 'C', name: 'Yours, then Add Language…', from: 'new (macOS’s Keyboard › Dictation languages)',
      desc: 'Only your languages are listed, your keyboard’s offered first with Download. “Add Language…” opens a searchable menu of all 59 with their sizes.',
      good: 'A short page; the long list shows only when you want it.', cost: 'The full list is behind a button.',
      mock: () => d2Settings('Dictation', d2Section('Languages', d2Row('Auto-Detect', 'agentZ hears which of your languages you speak.', d2Switch(true))
        + d2Lang('English', `${d2Ready()}${ibtn('more')}`) + d2Lang('Russian', `${d2Ready()}${ibtn('more')}`) + d2Lang('Uzbek', `${d2Muted('34 MB')}${d2Btn('Download')}`, 'From your keyboard')
        + d2Row('', '', d2Btn('Add Language…', { icon: 'plus' }), { compact: true })), { h: 590, over: d2Menu([
          ['Search languages…', { head: true }], ['Afrikaans', { key: '38 MB' }], ['Albanian', { key: '37 MB' }], ['Arabic', { key: '31 MB' }], ['Azerbaijani', { key: '31 MB' }], ['Bengali', { key: '38 MB' }], ['Bosnian', { key: '37 MB' }], ['Bulgarian', { key: '37 MB' }],
        ], { w: 260 }), overStyle: 'left:290px;top:344px' }) },
    { key: 'D', name: 'A list to search and sort', from: 't3code’s Voice › Models (search, badges, sizes, cancel)',
      desc: 'A search field over every language. Your keyboard’s carry a Recommended badge; each row has its size and Download, a progress bar with cancel, or Delete.',
      good: 'Fast to find one among 59; what’s recommended is marked.', cost: 'Heavier than the rest of agentZ’s Settings rows.',
      mock: () => d2Settings('Dictation', d2Section('Languages', d2Row('', '', d2Field('', { placeholder: 'Search languages', w: 620 }), { compact: true })
        + d2Lang(`English ${d2Tag('Recommended', 'ac')}`, `${d2Ready()}${ibtn('trash')}`) + d2Lang(`Russian ${d2Tag('Recommended', 'ac')}`, `${d2Ready()}${ibtn('trash')}`)
        + d2Lang(`Uzbek ${d2Tag('Recommended', 'ac')}`, `${d2Select('Latin')}${d2Progress(43)}${ibtn('x')}`) + d2Lang('Afrikaans', `${d2Muted('38 MB')}${d2Btn('Download')}`) + d2Lang('Albanian', `${d2Muted('37 MB')}${d2Btn('Download')}`) + d2Lang('Arabic', `${d2Muted('31 MB')}${d2Btn('Download')}`)), { h: 500 }) },
    { key: 'E', name: 'Chips', from: 'new',
      desc: 'One row: your languages as chips, each with × to remove and its writing system inside; “+ Add” opens the list of the rest. A downloading chip fills as it goes.',
      good: 'The smallest; fits the page’s other rows.', cost: 'Little room for progress, sizes or a failed download’s reason.',
      mock: () => d2Settings('Dictation', d2Section('Languages', d2Row('Languages', 'Only the ones you add are downloaded, 30 to 39 MB each.', '')
        + d2Row('', '', `${d2Tag('English ×')}${d2Tag('Russian ×')}${d2Tag('Uzbek · Latin 43%', 'ac')}${d2Btn('Add', { icon: 'plus' })}`, { compact: true })
        + d2Row('Auto-Detect', 'agentZ hears which of your languages you speak.', d2Switch(true))), { h: 370 }) },
  ],
});

TOPICS.push({
  id: 'no-pack', section: 'Settings › Dictation', title: 'Before a language is downloaded', size: 'medium', rec: 'B',
  ask: 'You click the mic and no language pack is here yet. What happens?',
  now: `${D2_NOW} Before it was removed: until a pack was ready the mic showed a struck mic at 45%, with the tooltip “Pick a language in Settings › Dictation”; clicking it did nothing.`,
  nowImg: D2_NOW_IMG,
  options: [
    { key: 'A', name: 'Greyed, with the reason', from: 'agentZ before removal',
      desc: 'A struck mic, dimmed, with “Pick a language in Settings › Dictation” in its tooltip. A click does nothing.',
      good: 'Honest and quiet.', cost: 'A dead control on first run; you have to find the page yourself.',
      mock: () => d2Thread(d2Composer({ mic: d2Mic('off', { tip: 'Pick a language in Settings › Dictation', hover: true }) })) },
    { key: 'B', name: 'A popover that downloads', from: 'new (Ovoz’s first-run “Your languages” step, `design/final`, 27)',
      desc: 'The first click opens a small popover over the mic: your keyboard’s languages ticked, with their sizes, and Download. “All Languages…” opens Settings › Dictation. Dictation starts when the pack is ready.',
      good: 'One click from the mic to dictating; you still choose what’s downloaded.', cost: 'A popover that exists only for the first run.',
      mock: () => d2Thread(d2Composer({ mic: d2Mic('circle', { hover: true }), float: d2Pop(`
        <div style="font-size:13px">Download a language to dictate</div>
        <div class="row" style="gap:8px;font-size:13px">${d2Check(true)}<span class="grow">Uzbek · Latin</span>${d2Muted('34 MB')}</div>
        <div class="row" style="gap:8px;font-size:13px">${d2Check(true)}<span class="grow">English</span>${d2Muted('in Uzbek’s pack')}</div>
        <div class="row" style="gap:8px;font-size:13px">${d2Check(false)}<span class="grow">Russian</span>${d2Muted('33 MB')}</div>
        <div class="row" style="gap:8px;justify-content:space-between">${d2Btn('All Languages…', { kind: 'link' })}${d2Btn('Download 41 MB', { kind: 'primary' })}</div>`, { w: 290 }) }), { h: 400 }) },
    { key: 'C', name: 'Download in place', from: 't3code (`ComposerSpeechDownload`)',
      desc: 'The first click downloads the pack of your keyboard’s language. A capsule over the mic says “Downloading English 43%” with × to cancel, the mic waits as a spinner, and dictation starts when it’s ready.',
      good: 'No choice to make before the first words.', cost: 'Downloads a pack you didn’t pick, against “only the packs you select”.',
      mock: () => d2Thread(d2Composer({ mic: d2Mic('spin'), float: d2Capsule(`${d2X()}${d2Spin()}${d2Muted('Downloading English 43%')}`) })) },
    { key: 'D', name: 'A click opens Settings', from: 't3code (“Set up voice input”, Open voice settings)',
      desc: 'The mic looks ready, with a small dot. Its tooltip says “Set Up Voice Input”, and a click opens Settings › Dictation at Languages.',
      good: 'One place downloads; the mic leads you there.', cost: 'Leaves the thread to set up, then back.',
      mock: () => d2Thread(d2Composer({ mic: d2Mic('circle', { tip: 'Set Up Voice Input', dot: true, hover: true }) })) },
    { key: 'E', name: 'No mic until it’s set up', from: 'new',
      desc: 'The composer has no mic until a language is downloaded in Settings › Dictation.',
      good: 'Nothing new in the composer for people who never dictate.', cost: 'Nobody learns agentZ can dictate.',
      mock: () => d2Thread(d2Composer({ mic: '' })) },
  ],
});

TOPICS.push({
  id: 'shortcut', section: 'Settings › Dictation', title: 'The shortcut', size: 'wide', rec: 'B',
  ask: 'Which key starts dictation, and can you change it?',
  now: `${D2_SETTINGS_NOW} Before it was removed: ⌘⇧D in a composer, fixed. A tap toggled, and holding it 300 ms or more talked until you let go (t3code’s Auto mode); Escape cancelled. Settings also had a push-to-talk key (Off, Right ⌥, Right ⌘, Fn, or one you pressed) in Dictator’s four modes, which worked in every app with Accessibility: that part is Ovoz’s now. Today ⌘⇧D is unbound in a thread; in Workspaces it’s Split Down.`,
  nowImg: D2_SETTINGS_IMG,
  options: [
    { key: 'A', name: '⌘⇧D, fixed', from: 'agentZ before removal; t3code’s default',
      desc: 'The row shows the keys and what they do: tap to start and stop, hold to talk until you let go, Escape cancels. Nothing to choose.',
      good: 'As it was; nothing to set up.', cost: 'Can’t be changed if it clashes or you only want push-to-talk.',
      mock: () => d2Settings('Dictation', d2Section('Dictation', d2ShortcutRow() + d2FinishRow()), { h: 330 }) },
    { key: 'B', name: 'A recorder and a mode', from: 't3code (Dictation shortcut, and its mode: Auto, Hold, Toggle); Ovoz’s recorder',
      desc: 'Click the keys and press a new shortcut. Mode: Auto (tap to toggle, hold to talk), Hold, or Toggle. Works while a composer is focused.',
      good: 'Covers people who only hold or only tap; t3code’s rows as they are.', cost: 'agentZ’s first shortcut you can change.',
      mock: () => d2Settings('Dictation', d2Section('Dictation', d2Row('Shortcut', 'Click, then press the keys. Escape cancels a dictation.', `<span class="row" style="gap:3px;padding:3px 6px;border:1px solid var(--ac);border-radius:6px">${d2Key('⌘')}${d2Key('⇧')}${d2Key('D')}</span>`)
        + d2Row('Shortcut mode', 'Tap to toggle, hold to talk.', d2Select('Auto')) + d2FinishRow()), { h: 390, over: d2Menu([['Auto', { check: true, key: 'Tap to toggle, hold to talk' }], ['Hold', { key: 'Record while held' }], ['Toggle', { key: 'Tap to start, tap to stop' }]], { w: 300 }), overStyle: 'right:86px;top:228px' }) },
    { key: 'C', name: 'B, plus a key held alone', from: 'Ovoz’s picks (`design/final`, 17 and 18; Dictator)',
      desc: 'As B, and a second row: a key held by itself while agentZ is in front (Off, Fn 🌐, Right ⌥, Right ⌘). Hold it to talk, double-tap for hands-free. It listens only in agentZ’s window, so it needs no Accessibility.',
      good: 'One-finger push-to-talk, as in Ovoz.', cost: 'The same key as Ovoz would start both; Fn needs macOS’s 🌐 set to Do Nothing.',
      mock: () => d2Settings('Dictation', d2Section('Dictation', d2Row('Shortcut', 'Click, then press the keys. Escape cancels a dictation.', `${d2Key('⌘')}${d2Key('⇧')}${d2Key('D')}`)
        + d2Row('Shortcut mode', 'Tap to toggle, hold to talk.', d2Select('Auto'))
        + d2Row('Push-to-talk key', 'A key held alone while agentZ is in front. Hold to talk, double-tap for hands-free.', d2Select('Right ⌥')) + d2FinishRow()), { h: 450 }) },
    { key: 'D', name: 'Ovoz’s Shortcut pane', from: 'Ovoz’s pick (`design/final`, 18)',
      desc: 'The recorder, the modes as a list with a line each (Hold or double-tap, Hold, Tap, Double-tap), the cancel key, and a “Try it” strip that lights up as you press.',
      good: 'You see the gesture register before relying on it.', cost: 'A whole section for one key; more than t3code or agentZ had.',
      mock: () => d2Settings('Dictation', d2Section('Shortcut', d2Row('Dictation key', 'A shortcut such as ⌘⇧D, or a modifier alone.', `${d2Key('⌘')}${d2Key('⇧')}${d2Key('D')}${d2Btn('Record')}`)
        + d2Row('Hold or double-tap', 'Hold to talk and let go to finish; double-tap for hands-free, then tap to finish.', d2Check(true), { compact: true })
        + d2Row('Hold', 'Hold to talk and let go to finish.', d2Check(false), { compact: true })
        + d2Row('Tap', 'Tap to start, tap again to finish.', d2Check(false), { compact: true })
        + d2Row('Cancel', 'Escape, while listening. It takes the words back out.', d2Key('esc'))
        + d2Row('', '', `<span class="row" style="gap:8px;color:var(--ac);font-size:13px">${d2Bars(5, { color: 'accent' })}Listening: let go to finish</span>`, { compact: true })), { h: 530 }) },
    { key: 'E', name: 'No setting', from: 'new (agentZ’s other keys are fixed and shown in tooltips)',
      desc: '⌘⇧D, tap or hold, named in the mic’s tooltip. Settings › Dictation has no shortcut row.',
      good: 'Nothing added to Settings.', cost: 'The hold gesture is never explained anywhere.',
      mock: () => d2Thread(d2Composer({ mic: d2Mic('circle', { tip: 'Start Voice Input ⌘⇧D', hover: true }) })) },
  ],
});
