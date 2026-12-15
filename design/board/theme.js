// The board's own colors follow the user's T3 Code theme. The server reads T3's theme choice and
// palette (see bin/t3theme.py) and serves it as /board/theme.json; this applies it as CSS variables
// on <html> and checks again every few seconds, so switching themes in T3 shows here too.
// Without the server (or T3), board.css falls back to stock T3 light/dark.
(() => {
  const root = document.documentElement;
  const dark = window.matchMedia('(prefers-color-scheme: dark)');
  let theme = null;
  let rev = '';

  function apply() {
    if (!theme || !theme.light) return;
    const appearance = theme.mode === 'system' ? (dark.matches ? 'dark' : 'light') : theme.mode;
    const tokens = theme[appearance] || {};
    for (const [name, value] of Object.entries(tokens)) root.style.setProperty(`--${name}`, value);
    root.dataset.appearance = appearance;
    root.style.colorScheme = appearance;
  }

  async function refresh() {
    try {
      const response = await fetch('/board/theme.json', { cache: 'no-store' });
      if (!response.ok) return;
      const next = await response.json();
      if (next.rev === rev) return;
      rev = next.rev;
      theme = next;
      apply();
    } catch {
      // Offline or an old server: keep the stylesheet's defaults.
    }
  }

  dark.addEventListener('change', apply);
  refresh();
  setInterval(() => { if (!document.hidden) refresh(); }, 2500);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) refresh(); });
})();
