# Theme Colors: design decisions

Picked on the design board (`design/theme-colors/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Which color each part of the window is: Not decided yet

*Window*

**Today:** The title bar, sidebar, header, conversation and details card are all panel_background (#26282b in JetBrains Dark); only the composer is editor_background (#1e1f22). Zed’s window is two-toned: title bar, docks and status bar in #26282b, the center (editor, active tab) in #1e1f22.

## 2. The composer: Not decided yet

*Window*

**Today:** A rounded card in editor_background with a border, floating over the panel-colored thread. Zed’s message editor is editor_background across the panel’s full width, with a border above it.

## 3. Buttons: Not decided yet

*Controls*

**Today:** The view switch’s selected side is the theme’s text at 12% over the title bar (agentZ’s own mix). Open and the changes are chips in element_background. Stop is a solid red circle and Send a solid accent one; login and confirm dialogs have accent-filled primary buttons with dark text.

## 4. Hovered and selected rows: Not decided yet

*Controls*

**Today:** Rows are inset 6 px with 8 px corners; hover is ghost_element_hover and the open thread ghost_element_selected (the same tokens as Zed). Nothing shows when the sidebar has keyboard focus. Menus and pickers already use Zed’s ListItem.

## 5. Your messages: Not decided yet

*Thread*

**Today:** A right-aligned bubble in the thread’s color mixed 10% toward its text, agentZ’s own mix, because elements vanished on the panel color in One themes. Zed draws your message as a full-width card in editor_background with a border.

## 6. Tool calls and code blocks: Not decided yet

*Thread*

**Today:** A tool card’s header is element_background mixed 2.5% toward the editor’s text, with the border at 80%; its body is the thread’s color. Zed draws them in editor_background with border, and no tint on the header.
