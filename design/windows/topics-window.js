// Windows, part 1: the window's frame and title bar, menus, and keys.

const WN_NOW_NOTHING = 'Nothing builds for Windows today. <code>crates/gpui_windows</code> (GPUI’s Windows platform, Direct3D 11 through <code>gpui_d3d11</code>) is copied from Zed and named by <code>gpui_platform</code>, but no build of the app has used it.';

// 1. The window's frame.
TOPICS.push({
  id: 'frame', section: 'Window', title: 'Window frame and title bar',
  size: 'wide', rec: 'A',
  ask: 'On Windows, who draws the title bar and the minimize, maximize and close buttons?',
  now: `${WN_NOW_NOTHING} On macOS the title bar is agentZ’s with the traffic lights; on Linux agentZ draws its own frame where the desktop leaves it to the app (<code>window_decorations.rs</code>, <code>Shell::render_title_bar</code>, Zed’s <code>client_side_decorations</code>): buttons laid out as the desktop says, double-click to maximize, right-click for the window menu.`,
  nowImg: 'img/now-window.png',
  options: [
    {
      key: 'A', name: 'agentZ’s title bar with Windows’ caption buttons', from: 'Zed (platform_title_bar/platforms/platform_windows.rs)',
      desc: 'The title bar stays agentZ’s (sidebar button, projects, Agents/Workspaces), and the right end gets Windows 11’s three caption buttons as Zed draws them: Segoe Fluent Icons glyphs (Segoe MDL2 Assets on Windows 10), 46 px wide, the full height of the bar, Close red on hover. GPUI tells Windows which area is which button, so hovering Maximize opens Snap layouts, and dragging the bar, double-click and Alt-Space work as in any app.',
      good: 'One bar, as on macOS and Linux; looks native where it matters; Snap layouts work.', cost: 'Port Zed’s caption buttons (small).',
      mock: () => wnDesktop(`<div style="position:absolute;left:20px;top:20px">${wnWindow(wnAgentzTitle({ caption: wnCaption({ hover: 'max' }) }) + wnBody(1000, 565), { w: 1000, h: 600 })}</div>${wnSnap('right:52px;top:58px')}`, { w: 1040, h: 640 }),
    },
    {
      key: 'B', name: 'Windows’ own title bar above agentZ’s', from: 'new',
      desc: 'The window keeps the system frame: Windows’ title bar (“agentZ” and its buttons), and agentZ’s bar under it as it is, without window buttons.',
      good: 'Nothing to draw; behaves exactly as Windows expects.', cost: 'Two bars: 32 px lost, and the system bar ignores the theme.',
      mock: () => wnDesktop(`<div style="position:absolute;left:20px;top:20px">${wnWindow(wnNativeTitle() + wnAgentzTitle({ caption: '' }) + wnBody(1000, 533), { w: 1000, h: 600 })}</div>`, { w: 1040, h: 640 }),
    },
    {
      key: 'C', name: 'The Linux frame as it is', from: 'agentZ on Linux (Zed’s client-side decorations)',
      desc: 'The same title bar and buttons agentZ draws on GNOME: small round minimize, maximize and close in the app’s icons, at the right.',
      good: 'One code path for Linux and Windows.', cost: 'Looks foreign on Windows; no Snap layouts flyout.',
      mock: () => {
        const round = (name) => `<span class="ibtn" style="width:22px;height:22px;border-radius:50%;background:var(--hov)">${ic(name, 'xs')}</span>`;
        return wnDesktop(`<div style="position:absolute;left:20px;top:20px">${wnWindow(wnAgentzTitle({ caption: `<span class="row g2" style="padding-right:10px">${round('minimize')}${round('maximize')}${round('x')}</span>` }) + wnBody(1000, 565), { w: 1000, h: 600 })}</div>`, { w: 1040, h: 640 });
      },
    },
    {
      key: 'D', name: 'A, on Windows 11’s Mica backdrop', from: 'Zed’s window_background_appearance (gpui_windows: Mica)',
      desc: 'A’s title bar and buttons, with the title bar and sidebar letting the desktop’s colors through, blurred, as Windows 11’s own apps do (GPUI’s <code>MicaBackdrop</code>). The rest stays the theme’s colors.',
      good: 'Feels most like a Windows 11 app.', cost: 'Changes the theme’s colors there; Windows 10 has no Mica (falls back to A).',
      mock: () => wnDesktop(`<div style="position:absolute;left:20px;top:20px">${wnWindow(`<div style="background:rgba(40,52,74,.82)">${wnAgentzTitle({ caption: wnCaption() }).replace('background:var(--title)', 'background:transparent')}</div>${wnBody(1000, 565).replace('background:var(--panel)', 'background:rgba(44,56,78,.92)')}`, { w: 1000, h: 600 })}</div>`, { w: 1040, h: 640 }),
    },
  ],
});

// 2. Menus.
const wnMenu = (items, style) => `<div class="menu" style="${style}">${items.map((item) => (item === '-' ? '<div class="hr"></div>' : `<div class="it ${item[2] ? 'hl' : ''}">${item[0]}${item[1] ? `<span class="kb">${item[1]}</span>` : ''}</div>`)).join('')}</div>`;
TOPICS.push({
  id: 'menus', section: 'Window', title: 'Menus',
  size: 'wide', rec: 'A',
  ask: 'Windows has no menu bar at the top of the screen. Where do macOS’s agentZ menu items go?',
  now: 'macOS has the app menu (Settings, Check for Updates, Quit, …) in the screen’s menu bar. Linux has none: every item has a key, a button or a command in the palette (Linux in <code>docs/architecture.md</code>).',
  options: [
    {
      key: 'A', name: 'No menu, as on Linux', from: 'agentZ on Linux',
      desc: 'Nothing new: Settings at the sidebar’s foot (Ctrl-,), New Thread (Ctrl-N), the command palette (Ctrl-Shift-P), Quit with Ctrl-Q, Alt-F4 on the window.',
      good: 'Nothing to build; the same app on Linux and Windows.', cost: 'Nowhere to browse what the app can do but the palette.',
      mock: () => wnWindow(wnAgentzTitle() + wnBody(820, 386), { w: 820, h: 420 }),
    },
    {
      key: 'B', name: 'A menu button in the title bar', from: 'Zed’s application menu (title_bar/application_menu.rs, show_menus off)',
      desc: 'A ☰ button at the left of the title bar opens the menus macOS has (agentZ, File, Edit, View, Window, Help) as one menu with submenus, each item with its key. Alt opens it from the keyboard.',
      good: 'Every command findable by clicking; what Zed does on Windows by default.', cost: 'One more button; the same menus to keep up on two platforms.',
      mock: () => wnWindow(wnAgentzTitle({ lead: `<span class="ibtn on" style="width:26px;height:26px">${ic('menu', 'sm')}</span>` }) + wnBody(820, 386) + wnMenu([['agentZ ›'], ['File ›', '', true], ['Edit ›'], ['View ›'], ['Window ›'], ['Help ›']], 'left:8px;top:34px;min-width:150px') + wnMenu([['New Thread', 'Ctrl+N'], ['New Chat', 'Ctrl+Alt+N'], ['Open Folder…', 'Ctrl+O'], '-', ['Settings', 'Ctrl+,'], '-', ['Close Window', 'Alt+F4'], ['Quit', 'Ctrl+Q']], 'left:162px;top:62px'), { w: 820, h: 420 }),
    },
    {
      key: 'C', name: 'File, Edit, View… in the title bar', from: 'Zed with show_menus on',
      desc: 'The menus’ names sit in the title bar after the sidebar button, as a Windows app’s menu bar, each opening its menu; hovering moves between them once one is open.',
      good: 'The most familiar on Windows.', cost: 'Takes the title bar’s room; little in agentZ needs a menu.',
      mock: () => wnWindow(wnAgentzTitle({ extra: `<span class="row" style="gap:2px;font-size:12px;margin-left:6px">${['agentZ', 'File', 'Edit', 'View', 'Window', 'Help'].map((name, index) => `<span style="padding:3px 8px;border-radius:4px;${index === 1 ? 'background:var(--hov)' : 'color:var(--mu)'}">${name}</span>`).join('')}</span>` }) + wnBody(820, 386) + wnMenu([['New Thread', 'Ctrl+N'], ['New Chat', 'Ctrl+Alt+N'], ['Open Folder…', 'Ctrl+O'], '-', ['Settings', 'Ctrl+,'], '-', ['Quit', 'Ctrl+Q']], 'left:236px;top:34px'), { w: 820, h: 420 }),
    },
  ],
});

// 3. Keys.
const wnKeys = (rows, { w = 520, title = 'Keys on Windows' } = {}) => waPiece(`<div class="col" style="padding:18px 20px;gap:10px"><span class="sm mu">${title}</span><div class="col" style="border:1px solid var(--b);border-radius:8px;background:var(--panel)">${rows.map(([what, key, note], index) => `<div class="row" style="padding:8px 12px;gap:12px;${index < rows.length - 1 ? 'border-bottom:1px solid var(--bv)' : ''}"><span class="grow">${what}${note ? ` <span class="xs" style="color:var(--ph)">${note}</span>` : ''}</span><span class="row g1">${key.split(' / ').map((k) => keycap(k)).join('<span class="xs mu">or</span>')}</span></div>`).join('')}</div></div>`, { w });
TOPICS.push({
  id: 'keys', section: 'Window', title: 'Keyboard shortcuts',
  size: 'medium', rec: 'A',
  ask: 'macOS uses Cmd. Which keys does Windows get, in the app and in terminals?',
  now: 'The app binds <code>secondary-…</code> keys (Cmd on macOS, Ctrl elsewhere: <code>KeyBinding::new</code> with <code>text_input::secondary!</code>), so a Windows build gets Linux’s keys as they are: Ctrl in place of Cmd, and in terminals Zed’s Linux keys (Ctrl-Shift-C/V/A/F; Ctrl-B, -D, -W, … go to the shell), Workspaces with Ghostty’s Linux keys (Linux in <code>docs/architecture.md</code>).',
  options: [
    {
      key: 'A', name: 'Linux’s keys, plus Windows’ window keys', from: 'Zed (keymaps/default-windows.json)',
      desc: 'Everything as on Linux, and what Zed’s Windows keymap adds: Alt-F4 closes the window (Windows’ own key), Ctrl-Q quits as on Linux. Terminals copy and paste with Ctrl-Shift-C and Ctrl-Shift-V, so Ctrl-C always reaches the program.',
      good: 'Nothing new to learn after Linux; Ctrl-C never lost in a terminal.', cost: 'People used to Windows Terminal reach for Ctrl-V.',
      mock: () => wnKeys([['New Thread', 'Ctrl+N'], ['Settings', 'Ctrl+,'], ['Close Window', 'Alt+F4'], ['Quit', 'Ctrl+Q'], ['Copy in a terminal', 'Ctrl+Shift+C'], ['Paste in a terminal', 'Ctrl+Shift+V'], ['Interrupt in a terminal', 'Ctrl+C', 'always to the program']]),
    },
    {
      key: 'B', name: 'A, and Windows Terminal’s copy and paste', from: 'new (Windows Terminal’s defaults)',
      desc: 'A, but in terminals Ctrl-C copies when text is selected (and interrupts otherwise) and Ctrl-V pastes, as Windows Terminal does; Ctrl-Shift-C/V still work.',
      good: 'What Windows users’ fingers expect.', cost: 'A selection left on screen turns an interrupt into a copy; Ctrl-V no longer reaches agents that read it (pasting an image into Claude Code).',
      mock: () => wnKeys([['Copy in a terminal', 'Ctrl+C / Ctrl+Shift+C', 'with a selection'], ['Interrupt in a terminal', 'Ctrl+C', 'without one'], ['Paste in a terminal', 'Ctrl+V / Ctrl+Shift+V'], ['Close Window', 'Alt+F4'], ['Quit', 'Ctrl+Q']]),
    },
    {
      key: 'C', name: 'A, with Windows Terminal’s keys in Workspaces', from: 'new (Windows Terminal’s defaults)',
      desc: 'A, and Workspaces takes Windows Terminal’s tab and pane keys in place of Ghostty’s Linux ones: Ctrl-Shift-T new tab, Alt-Shift-Plus and Alt-Shift-Minus split, Ctrl-Tab next tab, Alt-arrows between panes.',
      good: 'Matches the terminal Windows users already know.', cost: 'Workspaces’ keys differ between Linux and Windows.',
      mock: () => wnKeys([['New tab', 'Ctrl+Shift+T'], ['Split right', 'Alt+Shift+Plus'], ['Split down', 'Alt+Shift+Minus'], ['Next tab', 'Ctrl+Tab'], ['Move between panes', 'Alt+Arrow'], ['Close pane', 'Ctrl+Shift+W']], { title: 'Workspaces on Windows' }),
    },
  ],
});
