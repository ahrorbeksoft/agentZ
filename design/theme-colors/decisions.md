# Theme Colors: design decisions

Picked on the design board (`design/theme-colors/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Which color each part of the window is: A. Thread as Zed’s center

*Window*

**Today:** The title bar, sidebar, header, conversation and details card are all panel_background (#26282b in JetBrains Dark); only the composer is editor_background (#1e1f22). Zed’s window is two-toned: title bar, docks and status bar in #26282b, the center (editor, active tab) in #1e1f22.

**A. Thread as Zed’s center** (from Zed’s workspace: docks around the editor): The thread (header, conversation, composer) is editor_background, as Zed’s center pane; the title bar is title_bar_background and the sidebar and thread panel are panel_background, as Zed’s docks, with border between.

## 2. The composer: B. Card, raised

*Window*

**Today:** A rounded card in editor_background with a border, floating over the panel-colored thread. Zed’s message editor is editor_background across the panel’s full width, with a border above it.

**B. Card, raised** (from Zed’s popovers and modals (elevated_surface_background)): The card in elevated_surface_background with border and the theme’s shadow, as Zed draws what floats above the editor.

## 3. Buttons: A. Zed’s button styles

*Controls*

**Today:** The view switch’s selected side is the theme’s text at 12% over the title bar (agentZ’s own mix). Open and the changes are chips in element_background. Stop is a solid red circle and Send a solid accent one; login and confirm dialogs have accent-filled primary buttons with dark text.

**A. Zed’s button styles** (from Zed’s ButtonStyle (ui::ButtonLike)): Icon buttons and pickers ghost (ghost_element_hover on hover); Send Filled (element_background); Stop Tinted(Error); the view switch Zed’s ToggleButtonGroup (selected side Tinted(Accent)); a dialog’s main button Tinted(Accent).

## 4. Hovered and selected rows: B. Today

*Controls*

**Today:** Rows are inset 6 px with 8 px corners; hover is ghost_element_hover and the open thread ghost_element_selected (the same tokens as Zed). Nothing shows when the sidebar has keyboard focus. Menus and pickers already use Zed’s ListItem.

**B. Today** (from agentZ today (t3code’s rows)): Inset rounded rows in the same tokens; no focus mark.

## 5. Your messages: A. Bubble, element color

*Thread*

**Today:** A right-aligned bubble in the thread’s color mixed 10% toward its text, agentZ’s own mix, because elements vanished on the panel color in One themes. Zed draws your message as a full-width card in editor_background with a border.

**A. Bubble, element color** (from Zed’s element_background): Today’s bubble, filled with element_background, the theme’s own color for things on the editor.

## 6. Tool calls and code blocks: A. Zed’s cards

*Thread*

**Today:** A tool card’s header is element_background mixed 2.5% toward the editor’s text, with the border at 80%; its body is the thread’s color. Zed draws them in editor_background with border, and no tint on the header.

**A. Zed’s cards** (from Zed’s tool call cards): border around, editor_background inside, the header unfilled.
