// Theme colors: which of a Zed theme's tokens each part of agentZ reads, so Zed's themes look
// in agentZ as they do in Zed.

const tcOpt = (key, name, from, desc, good, cost, mock) => ({ key, name, from, desc, good, cost, mock });

// 1. Surfaces.
TOPICS.push({
  id: 'surfaces', section: 'Window', title: 'Which color each part of the window is',
  size: 'wide', rec: 'A',
  ask: 'Zed draws its docks and title bar in the panel color and the center in the editor color. Where does the thread go?',
  now: 'The title bar, sidebar, header, conversation and details card are all panel_background (#26282b in JetBrains Dark); only the composer is editor_background (#1e1f22). Zed’s window is two-toned: title bar, docks and status bar in #26282b, the center (editor, active tab) in #1e1f22.',
  nowImg: 'img/now-window.png',
  issues: ['Almost the whole window is one gray, so a theme’s second tone (its editor color) barely shows.', 'Next to Zed, agentZ looks flatter and lighter in the same theme.'],
  options: [
    tcOpt('A', 'Thread as Zed’s center', 'Zed’s workspace: docks around the editor',
      'The thread (header, conversation, composer) is editor_background, as Zed’s center pane; the title bar is title_bar_background and the sidebar and thread panel are panel_background, as Zed’s docks, with border between.',
      'Looks like Zed with any theme: each theme was made for its editor to sit between its panels.', 'The conversation gets darker in dark themes (lighter in light ones) than today.',
      () => tcWin({ surf: 'A' })),
    tcOpt('B', 'Thread as Zed’s agent panel', 'Zed’s agent panel',
      'The conversation is panel_background, as Zed’s agent panel, and the composer is Zed’s message editor: editor_background, full width, docked at the bottom with a border above.',
      'Exactly how Zed draws a thread.', 'The window stays mostly one color, as today; only the composer is the editor’s.',
      () => tcWin({ surf: 'B' })),
    tcOpt('C', 'Today', 'agentZ today',
      'Every region panel_background; the composer is a floating editor_background card.',
      'No change.', 'Flat in two-tone themes; the editor color shows only in the composer.',
      () => tcWin({ surf: 'C', comp: 'T' })),
    tcOpt('D', 'Center with a tab bar', 'Zed’s pane: tab bar over the editor',
      'As A, but the thread’s header is tab_bar_background with a border under it, as Zed’s tab bar sits over the editor.',
      'The header reads as the thread’s tab, as in Zed.', 'One more band of color; in JetBrains Dark the header matches the title bar.',
      () => tcWin({ surf: 'D' })),
  ],
});

// 2. The composer.
const tcComposerSheet = (comp, surf = 'A') => tcSheet((th) => {
  const o = { ...TC_REC, surf, comp };
  const s = tcSurfaces(o);
  return `<div class="col" style="height:100%;background:${Z(s.thread)}"><div class="grow" style="padding:10px 40px;font-size:14px;color:${Z('t')}">The round is committed and pushed.</div>${tcComposer(o)}</div>`;
}, { w: 560, h: 220 });
TOPICS.push({
  id: 'composer', section: 'Window', title: 'The composer',
  size: 'wide', rec: 'A',
  ask: 'With the thread on the editor color (1A), what sets the composer apart?',
  now: 'A rounded card in editor_background with a border, floating over the panel-colored thread. Zed’s message editor is editor_background across the panel’s full width, with a border above it.',
  nowImg: 'img/now-composer.png',
  options: [
    tcOpt('A', 'Card, editor color', 'Zed’s message being edited (editor_background, border)',
      'Today’s rounded card, in editor_background with border, as Zed draws a message you edit; on the editor-colored thread the border sets it apart.',
      'Keeps today’s shape; Zed’s own colors for an editor in the thread.', 'In low-contrast themes only the border marks it.',
      () => tcComposerSheet('A')),
    tcOpt('B', 'Card, raised', 'Zed’s popovers and modals (elevated_surface_background)',
      'The card in elevated_surface_background with border and the theme’s shadow, as Zed draws what floats above the editor.',
      'Stands out in every theme.', 'Looks like a popover rather than a place to type.',
      () => tcComposerSheet('B')),
    tcOpt('C', 'Docked, panel color', 'Zed’s message editor, docked',
      'Full width at the bottom with a border above, in panel_background: Zed’s docked shape, in the docks’ color so it stands apart from the thread.',
      'Zed’s shape, clearly separate from the conversation.', 'Loses the floating card picked in the composer rounds.',
      () => tcComposerSheet('C')),
  ],
});

// 3. Buttons.
const tcButtonSheet = (btn) => tcSheet((th) => {
  const o = { ...TC_REC, btn };
  const band = (bg, html, label) => `<div style="padding:4px 14px 2px;font-size:11px;color:${Z('ph')}">${label}</div><div class="row g1" style="height:42px;padding:0 12px;background:${Z(bg)};border-top:1px solid ${Z('bv')};border-bottom:1px solid ${Z('bv')}">${html}</div>`;
  return band('title', `${tcIconBtn('sidebar', o)}<span class="grow"></span>${tcSwitch(o)}`, 'Title bar')
    + band('ed', `<span style="font-size:13px;color:${Z('t')}" class="grow">Sidebar design options</span>${tcIconBtn('terminal', o, { hover: true })}${tcIconBtn('panel-right', o, { on: true })}`, 'Header (Terminal hovered)')
    + band('ed', `${tcIconBtn('plus', o)}${tcPicker('Opus 5.5 · High', o, true)}<span class="grow"></span>${tcSend(o)}${tcStop(o)}`, 'Composer (a picker hovered, send, stop)')
    + band('elev', `<span class="grow" style="font-size:13px;color:${Z('mu')}">Log in to Claude Agent?</span>${tcDialogButtons(o)}`, 'Dialog');
}, { w: 380, h: 290 });
TOPICS.push({
  id: 'buttons', section: 'Controls', title: 'Buttons',
  size: 'wide', rec: 'A',
  ask: 'Zed has no accent-filled buttons: its buttons are ghost, filled with element_background, or tinted. Follow it?',
  now: 'The view switch’s selected side is the theme’s text at 12% over the title bar (agentZ’s own mix). Open and the changes are chips in element_background. Stop is a solid red circle and Send a solid accent one; login and confirm dialogs have accent-filled primary buttons with dark text.',
  nowImg: 'img/now-buttons.png',
  issues: ['The mixes and solid fills are agentZ’s own, so they don’t follow a theme’s element colors.'],
  options: [
    tcOpt('A', 'Zed’s button styles', 'Zed’s ButtonStyle (ui::ButtonLike)',
      'Icon buttons and pickers ghost (ghost_element_hover on hover); Send Filled (element_background); Stop Tinted(Error); the view switch Zed’s ToggleButtonGroup (selected side Tinted(Accent)); a dialog’s main button Tinted(Accent).',
      'Every button reads the token Zed reads, so any theme’s buttons look as in Zed.', 'Stop and Log in are quieter than today’s solid fills.',
      () => tcButtonSheet('A')),
    tcOpt('B', 'Today', 'agentZ today',
      'Text-at-12% view switch, solid red Stop and accent Send circles, accent-filled dialog buttons.',
      'No change.', 'Its own mixes; dark text on accent fills.',
      () => tcButtonSheet('B')),
    tcOpt('C', 'Zed’s, one accent button', 'Zed’s styles, plus a solid accent action',
      'As A, but Send, Stop and a dialog’s main button stay solid (accent, error), square-cornered like Zed’s; the view switch’s selected side is ghost_element_selected.',
      'The main action still pops.', 'Solid accent buttons aren’t in Zed, so some themes’ accent looks loud.',
      () => tcButtonSheet('C')),
  ],
});

// 4. Rows.
const tcRowSheet = (row) => tcSheet((th) => tcSidebarList({ ...TC_REC, row }, { focused: true }), { w: 320, h: 330 });
TOPICS.push({
  id: 'rows', section: 'Controls', title: 'Hovered and selected rows',
  size: 'wide', rec: 'A',
  ask: 'How does a selected thread look, and how does it show the sidebar has keyboard focus?',
  now: 'Rows are inset 6 px with 8 px corners; hover is ghost_element_hover and the open thread ghost_element_selected (the same tokens as Zed). Nothing shows when the sidebar has keyboard focus. Menus and pickers already use Zed’s ListItem.',
  nowImg: 'img/now-rows.png',
  issues: ['Zed’s thread list runs rows edge to edge and marks the focused one with panel_focused_border; agentZ shows neither.'],
  options: [
    tcOpt('A', 'Zed’s thread rows', 'Zed’s ThreadItem (ui/components/ai/thread_item.rs)',
      'Rows edge to edge, square; hover ghost_element_hover, selected ghost_element_selected; with the sidebar focused, the selected row has a panel_focused_border outline, 2 px on its right.',
      'Exactly Zed’s sidebar.', 'Loses the rounded, inset rows from the thread-rows round.',
      () => tcRowSheet('A')),
    tcOpt('B', 'Today', 'agentZ today (t3code’s rows)',
      'Inset rounded rows in the same tokens; no focus mark.',
      'No change.', 'You can’t tell when arrow keys move in the sidebar.',
      () => tcRowSheet('B')),
    tcOpt('C', 'Rounded, Zed’s focus', 'today’s shape, Zed’s focus mark',
      'Today’s inset rounded rows; with the sidebar focused, the selected row gets a 1 px panel_focused_border ring.',
      'Keeps the shape you picked, gains Zed’s focus mark.', 'Not quite Zed’s look.',
      () => tcRowSheet('C')),
  ],
});

// 5. The user's messages.
const tcBubbleSheet = (bub) => tcSheet((th) => {
  const o = { ...TC_REC, bub };
  return `<div class="col" style="height:100%;gap:12px;padding:12px 18px;background:${Z('ed')};font-size:14px;color:${Z('t')}">
    <div>Tell me when you’ve picked and I’ll build it.</div>${tcBubble('i’ve picked, build it', o)}</div>`;
}, { w: 360, h: 190 });
TOPICS.push({
  id: 'bubble', section: 'Thread', title: 'Your messages',
  size: 'wide', rec: 'A',
  ask: 'On the editor-colored thread (1A), what fills your message?',
  now: 'A right-aligned bubble in the thread’s color mixed 10% toward its text, agentZ’s own mix, because elements vanished on the panel color in One themes. Zed draws your message as a full-width card in editor_background with a border.',
  nowImg: 'img/now-bubble.png',
  options: [
    tcOpt('A', 'Bubble, element color', 'Zed’s element_background',
      'Today’s bubble, filled with element_background, the theme’s own color for things on the editor.',
      'A theme color, no mix; it shows on the editor color in all three themes.', 'Some themes make it quite light or dark.',
      () => tcBubbleSheet('A')),
    tcOpt('B', 'Bubble, outlined', 'Zed’s message card border',
      'Today’s bubble with a border and no fill.',
      'Quiet in every theme.', 'Reads less like a message of yours at a glance.',
      () => tcBubbleSheet('B')),
    tcOpt('C', 'Zed’s message card', 'Zed’s user message (thread_view.rs)',
      'Full width, square-ish corners, editor_background with border, as in Zed’s agent panel.',
      'Exactly Zed.', 'Loses the right-aligned bubble from t3code.',
      () => tcBubbleSheet('C')),
    tcOpt('D', 'Today’s mix', 'agentZ today',
      'The thread’s color 10% toward its text.',
      'No change.', 'Not a theme color.',
      () => tcBubbleSheet('D')),
  ],
});

// 6. Cards.
const tcCardSheet = (card) => tcSheet((th) => `<div style="height:100%;padding:12px 16px;background:${Z('ed')}">${tcCard({ ...TC_REC, card })}</div>`, { w: 380, h: 170 });
TOPICS.push({
  id: 'cards', section: 'Thread', title: 'Tool calls and code blocks',
  size: 'wide', rec: 'A',
  ask: 'How do a command’s card and code blocks sit in the thread?',
  now: 'A tool card’s header is element_background mixed 2.5% toward the editor’s text, with the border at 80%; its body is the thread’s color. Zed draws them in editor_background with border, and no tint on the header.',
  nowImg: 'img/now-cards.png',
  options: [
    tcOpt('A', 'Zed’s cards', 'Zed’s tool call cards',
      'border around, editor_background inside, the header unfilled.',
      'Zed’s look and only theme tokens.', 'On the editor-colored thread only the border marks them.',
      () => tcCardSheet('A')),
    tcOpt('B', 'Panel-colored cards', 'Zed’s docks’ color',
      'The same card in panel_background, so it stands out from the editor-colored thread.',
      'Clear in every theme.', 'Not how Zed fills them.',
      () => tcCardSheet('B')),
    tcOpt('C', 'Today', 'agentZ today',
      'Tinted element header, 80% border.',
      'No change.', 'Its own mix.',
      () => tcCardSheet('C')),
  ],
});
