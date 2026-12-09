// Colors like t3code: t3code's palettes in agentZ, its quieter fills on Zed themes, and its Send.

const t3Opt = (key, name, from, desc, good, cost, mock) => ({ key, name, from, desc, good, cost, mock });

// 1. Palettes.
TOPICS.push({
  id: 'palettes', section: 'Themes', title: 'Add t3code’s palettes',
  size: 'wide', type: 'multi', rec: 'A',
  ask: 'Which of t3code’s built-in palettes should agentZ bundle? Each comes with its light version, and shows in Settings › Appearance beside the Zed themes.',
  now: 'agentZ bundles only Zed theme files (One, JetBrains, JetBrains Islands, One Dark Pro Night Flat, the Claude ones). You are on JetBrains Islands Dark. (A first try on December 8 converted t3themes.com’s palettes, not t3code’s own, and was replaced by the Zed files the same morning.)',
  nowImg: 'img/now-window.png',
  issues: [
    'Zed themes are made for an editor: their fills step far apart (a selected row is #43454a on #191a1c, your message #393b41), so in a chat app they read as heavy gray blocks.',
    't3code’s palettes are made for exactly this window: near-neutral, tiny steps between layers (#000 sidebar, #0a0a0a thread, #1a1b1b selected row, #141414 your message, #191919 lines), bright text over clearly dimmer secondary text, and one color for acting.',
  ],
  options: [
    t3Opt('A', 'T3 Code', 't3code’s default theme (T3_CODE_DARK/LIGHT_THEME_COLORS)',
      'Neutral near-black: a pure black sidebar, #0a0a0a thread, faint #191919 lines, #f5f5f5 text with #818181 secondary text, one blue (#346bf1) for links, focus and Send. Light: zinc grays on #fcfcfc.',
      'The look you see in t3code by default.', 'Very dark; layers are told apart by lines more than fills.',
      () => t3Win('t3')),
    t3Opt('B', 'Ocean', 't3code’s Ocean (dark variant)',
      'A blue-slate palette: navy thread, a slightly lighter sidebar, sky-blue accent and a teal action color.',
      'Calm, colored, still low contrast between layers.', 'Tinted throughout.',
      () => t3Win('ocean')),
    t3Opt('C', 'Grove', 't3code’s Grove (dark variant)',
      'Deep green surfaces, a mint accent and a gold action color.',
      'Warm and distinct.', 'Strongly tinted.',
      () => t3Win('grove')),
    t3Opt('D', 'Ember', 't3code’s Ember (dark variant)',
      'Brown-umber surfaces with an orange accent and a coral action color.',
      'Warm, easy on the eyes at night.', 'Strongly tinted.',
      () => t3Win('ember')),
    t3Opt('E', 'Iris', 't3code’s Iris (dark variant)',
      'Violet surfaces with a purple accent and a pink action color.',
      'Distinct, playful.', 'Strongly tinted.',
      () => t3Win('iris')),
    t3Opt('F', 'T3 Chat', 't3code’s T3 Chat (dark variant)',
      'T3 Chat’s plum: a darker sidebar than the thread, pink secondary text and a raspberry accent and action color.',
      'T3 Chat’s recognizable look.', 'The most colored of the six.',
      () => t3Win('chat')),
  ],
});

// 2. Fills on Zed themes.
TOPICS.push({
  id: 'fills', section: 'Themes', title: 'Quieter fills on Zed themes',
  size: 'wide', rec: 'B',
  ask: 'Should Zed themes keep the fills Zed gives them, or get t3code’s quieter ones?',
  now: 'Since the Theme Colors round (December 8), every part reads the token Zed reads for it, so a Zed theme looks as in Zed: hovered and selected rows are ghost_element_hover/selected, your message element_background, lines border.',
  nowImg: 'img/now-window.png',
  options: [
    t3Opt('A', 't3code’s quiet fills', 't3code’s dark sidebar ([data-app-sidebar]) and message surface',
      'On every theme: hovered rows the theme’s text at 8% over the sidebar, the selected row at 11%, your message at 8% over the thread, and lines the text at 8%, as t3code draws its own dark theme. Backgrounds, text and accent stay the theme’s.',
      'Any theme gets t3code’s light touch; no heavy gray blocks.', 'Zed themes no longer look exactly as in Zed (undoes part of the Theme Colors round).',
      () => t3Win('jbiq', { send: 'zed' })),
    t3Opt('B', 'Zed’s, as today', 'Zed (the Theme Colors round)',
      'Zed themes keep Zed’s tokens; t3code’s look comes from picking a t3code palette (topic 1).',
      'Zed themes match Zed, as you asked on December 8.', 'Zed themes stay as heavy as in the screenshot.',
      () => t3Win('jbi', { send: 'zed' })),
  ],
});

// 3. Send.
TOPICS.push({
  id: 'send', section: 'Controls', title: 'The Send button',
  size: 'wide', rec: 'A',
  ask: 'Send in the theme’s action color, as t3code, or filled with the element color, as Zed?',
  now: 'Send is Zed’s Filled button: element_background with a muted icon (the Theme Colors round). Stop is tinted red.',
  options: [
    t3Opt('A', 't3code’s action button', 't3code’s composer (rounded-full bg-message-action)',
      'A round button filled with the theme’s action color (a t3code palette’s messageAction, a Zed theme’s accent) with its foreground icon. Stop stays as it is.',
      'The one thing to press stands out, in every theme.', 'One more solid color in the window.',
      () => t3ComposerSheet('t3', ['t3', 'ocean', 'jbi'])),
    t3Opt('B', 'Zed’s Filled, as today', 'Zed’s ButtonStyle::Filled',
      'Element background with a muted icon.', 'Quiet, as Zed.', 'Easy to miss; in a t3code palette it’s the message color.',
      () => t3ComposerSheet('zed', ['t3', 'ocean', 'jbi'])),
  ],
});
