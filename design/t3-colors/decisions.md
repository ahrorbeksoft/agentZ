# Colors like t3code: design decisions

Picked on the design board (`design/t3-colors/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Add t3code’s palettes: A. T3 Code + B. Ocean + C. Grove + D. Ember + E. Iris + F. T3 Chat

*Themes · pick any*

**Today:** agentZ bundles only Zed theme files (One, JetBrains, JetBrains Islands, One Dark Pro Night Flat, the Claude ones). You are on JetBrains Islands Dark. (A first try on December 8 converted t3themes.com’s palettes, not t3code’s own, and was replaced by the Zed files the same morning.)

**A. T3 Code** (from t3code’s default theme (T3_CODE_DARK/LIGHT_THEME_COLORS)): Neutral near-black: a pure black sidebar, #0a0a0a thread, faint #191919 lines, #f5f5f5 text with #818181 secondary text, one blue (#346bf1) for links, focus and Send. Light: zinc grays on #fcfcfc.

**B. Ocean** (from t3code’s Ocean (dark variant)): A blue-slate palette: navy thread, a slightly lighter sidebar, sky-blue accent and a teal action color.

**C. Grove** (from t3code’s Grove (dark variant)): Deep green surfaces, a mint accent and a gold action color.

**D. Ember** (from t3code’s Ember (dark variant)): Brown-umber surfaces with an orange accent and a coral action color.

**E. Iris** (from t3code’s Iris (dark variant)): Violet surfaces with a purple accent and a pink action color.

**F. T3 Chat** (from t3code’s T3 Chat (dark variant)): T3 Chat’s plum: a darker sidebar than the thread, pink secondary text and a raspberry accent and action color.

## 2. Quieter fills on Zed themes: A. t3code’s quiet fills

*Themes*

**Today:** Since the Theme Colors round (December 8), every part reads the token Zed reads for it, so a Zed theme looks as in Zed: hovered and selected rows are ghost_element_hover/selected, your message element_background, lines border.

**A. t3code’s quiet fills** (from t3code’s dark sidebar ([data-app-sidebar]) and message surface): On every theme: hovered rows the theme’s text at 8% over the sidebar, the selected row at 11%, your message at 8% over the thread, and lines the text at 8%, as t3code draws its own dark theme. Backgrounds, text and accent stay the theme’s.

## 3. The Send button: A. t3code’s action button

*Controls*

**Today:** Send is Zed’s Filled button: element_background with a muted icon (the Theme Colors round). Stop is tinted red.

**A. t3code’s action button** (from t3code’s composer (rounded-full bg-message-action)): A round button filled with the theme’s action color (a t3code palette’s messageAction, a Zed theme’s accent) with its foreground icon. Stop stays as it is.
