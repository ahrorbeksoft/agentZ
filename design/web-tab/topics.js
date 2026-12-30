{
  const { BLUE, GREEN, icon, badge, dot, ring, tab, other, strip, cap, sheet } = TABS;
  // Each state's icon by itself, then in a real strip on a dark and a light browser.
  const icons = (work, done, need = icon(badge(2)), rest = icon()) => {
    const states = [[need, 'Needs you'], [work, 'Working'], [done, 'Finished, not seen'], [rest, 'Nothing going on']];
    const row = states.map(([ico]) => tab(ico, 'Fix login · agentZ')).join('');
    return sheet(
      `<div class="big">${states.map(([ico, word]) => `<div>${ico}<br>${word}</div>`).join('')}</div>` +
      cap('At its real size, in the same order') + strip(row, 'dark', 150) + '<div style="height:10px"></div>' + strip(row, 'light', 150), 660);
  };
  TOPICS.push({
    id: 'icon', section: 'The tab', title: '1. The icon', size: 'wide', rec: 'A',
    ask: 'How does the icon say what your threads are doing, across every project?',
    now: 'A red number when threads need you. Working and finished look the same as nothing going on.',
    nowUrl: 'now.html',
    options: [
      { key: 'A', name: 'A dot in the corner', from: 'what I suggested', desc: 'Blue while any thread works, green once one finished that you haven’t opened. The red number stays for threads that need you, and wins over both. Nothing moves.', good: 'The colors the sidebar has for the same states.', cost: 'Small: about 6 px across in the tab.',
        mock: () => icons(icon(dot(BLUE)), icon(dot(GREEN))) },
      { key: 'B', name: 'A ring around it', from: 'new', desc: 'The same states and colors, as an edge around the whole icon.', good: 'Easier to see from far away.', cost: 'Changes the logo’s look for as long as anything works.',
        mock: () => icons(icon(ring(BLUE)), icon(ring(GREEN))) },
      { key: 'C', name: 'A number for each', from: 'new', desc: 'How many threads work, in blue, or finished, in green, where the red number goes.', good: 'Says how many.', cost: 'Three kinds of number to tell apart by color alone, and the tab always looks like it wants you.',
        mock: () => icons(icon(badge(3, BLUE)), icon(badge(1, GREEN))) },
    ],
  });

  const titles = (need, work, done, rest) => sheet([
    ['Two threads need you', icon(badge(2)), need],
    ['This thread works', icon(dot(BLUE)), work],
    ['This thread finished, and you haven’t looked', icon(dot(GREEN)), done],
    ['Nothing going on', icon(), rest],
  ].map(([words, ico, title]) => cap(words) + strip(tab(ico, title, true) + other('Inbox', '#c5221f') + other('Pull requests', '#8250df'), 'dark', 190)).join(''), 620);
  TOPICS.push({
    id: 'title', section: 'The tab', title: '2. The title with a thread open', size: 'wide', rec: 'A',
    ask: 'What comes before the thread’s name?',
    now: 'Always the thread’s name, then agentZ.',
    nowUrl: 'now-title.html',
    options: [
      { key: 'A', name: 'Only what you’d act on', from: 'what I suggested', desc: '(2) when threads need you, ✓ when this one finished and you haven’t looked. While it works the title stays as it is, and the icon says so.', good: 'The name stays readable, and what’s in front of it always means something to do.', cost: 'Without the icon, working isn’t said.',
        mock: () => titles('(2) Fix login · agentZ', 'Fix login · agentZ', '✓ Fix login · agentZ', 'Fix login · agentZ') },
      { key: 'B', name: 'A sign for every state', from: 'new', desc: 'As A, and ● in front while this thread works.', good: 'Also says it in window lists and bookmarks, which show no icon.', cost: 'Repeats the icon.',
        mock: () => titles('(2) Fix login · agentZ', '● Fix login · agentZ', '✓ Fix login · agentZ', 'Fix login · agentZ') },
      { key: 'C', name: 'In words', from: 'new', desc: 'The state’s word, as on the thread’s card.', good: 'Nothing to learn.', cost: 'In a narrow tab the word pushes the thread’s name out.',
        mock: () => titles('Awaiting input · Fix login · agentZ', 'Working · Fix login · agentZ', 'Completed · Fix login · agentZ', 'Fix login · agentZ') },
    ],
  });

  const home = (title) => sheet(cap('Three threads work, none is open') + strip(tab(icon(dot(BLUE)), title, true) + other('Inbox', '#c5221f') + other('Pull requests', '#8250df'), 'dark', 170), 560);
  TOPICS.push({
    id: 'home', section: 'The tab', title: '3. The title with no thread open', size: 'medium', rec: 'A',
    now: 'Just “agentZ”.',
    options: [
      { key: 'A', name: 'How many work', from: 'what I suggested', desc: '“3 working · agentZ”, or “(2) agentZ” when some need you. Settings, Usage and Stats keep their own names.', good: 'There’s no thread’s name to show, so the room is free.',
        mock: () => home('3 working · agentZ') },
      { key: 'B', name: 'Just agentZ', from: 'as today', desc: 'Only “(2) agentZ” when some need you.', good: 'Quiet.',
        mock: () => home('agentZ') },
    ],
  });
}
