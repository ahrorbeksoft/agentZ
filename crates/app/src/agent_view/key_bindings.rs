//! The thread view's keys: the composer's, the conversation's, find's and the permission cards'.

use gpui::{App, KeyBinding};
use text_input::secondary;

use super::{
    AcceptSlashCommand, AllowAlways, AllowOnce, ClearMessageQueue, CycleFavoriteModels,
    CycleModeSelector, DecreaseEffort, DismissThreadSearch, EditFirstQueuedMessage,
    FIND_KEY_CONTEXT, FindInThread, IncreaseEffort, KEY_CONTEXT, OpenParentThread, PasteRaw,
    PickFavorite, RENAME_KEY_CONTEXT, RejectOnce, ScrollOutputToNextMessage,
    ScrollOutputToPreviousMessage, SelectNextThreadMatch, SelectPreviousThreadMatch,
    SendNextQueuedMessage, THREAD_KEY_CONTEXT, ToggleCaseSensitive, ToggleModelSelector,
    ToggleRegex, ToggleWholeWord, dictation, thread_panel,
};
use crate::form_fields::FocusNextField;

pub fn init(cx: &mut App) {
    crate::dictation::session::init(cx);
    dictation::bind_keys(cx);
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new(
            "escape",
            menu::Cancel,
            Some(thread_panel::BLOCKS_MENU_KEY_CONTEXT),
        ),
        // Only acted on while the slash-command menu is open.
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        // While nothing is there to accept, on to a login's card over the message.
        KeyBinding::new("tab", FocusNextField, Some(KEY_CONTEXT)),
        KeyBinding::new("tab", AcceptSlashCommand, Some(KEY_CONTEXT)),
        // Zed's key for cycling the thinking effort steps up; with Shift, down. Shift-' is read
        // as `"`, with no Shift.
        KeyBinding::new("ctrl-'", IncreaseEffort, Some(KEY_CONTEXT)),
        KeyBinding::new("ctrl-\"", DecreaseEffort, Some(KEY_CONTEXT)),
        // Zed's keys for its model selector and favorites: ⌥⌘/ (Ctrl-Alt-/ off macOS) and ⌥⇥
        // (also Alt-M off macOS, below).
        KeyBinding::new(secondary!("alt-/"), ToggleModelSelector, Some(KEY_CONTEXT)),
        KeyBinding::new("alt-tab", CycleFavoriteModels, Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("1"), PickFavorite(0), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("2"), PickFavorite(1), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("3"), PickFavorite(2), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("4"), PickFavorite(3), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("5"), PickFavorite(4), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("6"), PickFavorite(5), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("7"), PickFavorite(6), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("8"), PickFavorite(7), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("9"), PickFavorite(8), Some(KEY_CONTEXT)),
        // Zed's key for its mode selector.
        KeyBinding::new("shift-tab", CycleModeSelector, Some(KEY_CONTEXT)),
        // Zed's key for pasting as it is, which t3code takes for a large paste typed in.
        KeyBinding::new(secondary!("shift-v"), PasteRaw, Some(KEY_CONTEXT)),
    ]);
    // Zed's keys for its message queue, and a second one for the favorites.
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new(
                "cmd-shift-alt-enter",
                SendNextQueuedMessage,
                Some(KEY_CONTEXT),
            ),
            KeyBinding::new("cmd-ctrl-e", EditFirstQueuedMessage, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-alt-backspace", ClearMessageQueue, Some(KEY_CONTEXT)),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new(
                "ctrl-shift-alt-enter",
                SendNextQueuedMessage,
                Some(KEY_CONTEXT),
            ),
            KeyBinding::new("ctrl-alt-e", EditFirstQueuedMessage, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-alt-backspace", ClearMessageQueue, Some(KEY_CONTEXT)),
            // Most desktops keep Alt-Tab for switching windows. Bound after it, so this is the
            // key that shows; Alt-Tab stays for a window manager that leaves it to the app.
            KeyBinding::new("alt-m", CycleFavoriteModels, Some(KEY_CONTEXT)),
        ]);
    }
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(RENAME_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(RENAME_KEY_CONTEXT)),
        // Zed's `use_modifier_to_send`: Cmd-Enter sends and Enter makes a new line.
        KeyBinding::new(
            "enter",
            text_input::Newline,
            Some("AgentComposer && use_modifier_to_send > TextInput"),
        ),
        KeyBinding::new(
            secondary!("enter"),
            menu::Confirm,
            Some("AgentComposer && use_modifier_to_send > TextInput"),
        ),
        // While a menu is open for the composer, its keys act in the menu rather than in the
        // composer's lines.
        KeyBinding::new("up", menu::SelectPrevious, Some("TextInput && menu")),
        KeyBinding::new("down", menu::SelectNext, Some("TextInput && menu")),
        KeyBinding::new("enter", menu::Confirm, Some("TextInput && menu")),
        // Zed's key for copying what's selected in a message.
        KeyBinding::new(secondary!("c"), markdown::Copy, Some("Markdown")),
        // Zed's Go Back in its agent thread, which leaves a subagent for its parent. Ctrl on
        // macOS too, as in Zed.
        KeyBinding::new("ctrl--", OpenParentThread, Some(THREAD_KEY_CONTEXT)),
        // Without a composer, which has its own: back from a subthread in its
        // parent's place.
        KeyBinding::new("escape", menu::Cancel, Some(THREAD_KEY_CONTEXT)),
        // Zed's keys for going between the user's messages, from anywhere in the thread. A
        // terminal keeps them for its scrollback.
        KeyBinding::new(
            "shift-pageup",
            ScrollOutputToPreviousMessage,
            Some(THREAD_KEY_CONTEXT),
        ),
        KeyBinding::new(
            "shift-pagedown",
            ScrollOutputToNextMessage,
            Some(THREAD_KEY_CONTEXT),
        ),
        // Zed's thread search bar's keys.
        KeyBinding::new("enter", SelectNextThreadMatch, Some(FIND_KEY_CONTEXT)),
        KeyBinding::new(
            "shift-enter",
            SelectPreviousThreadMatch,
            Some(FIND_KEY_CONTEXT),
        ),
        KeyBinding::new("escape", DismissThreadSearch, Some(FIND_KEY_CONTEXT)),
    ]);
    // Zed's keys for its thread search, from anywhere in the thread. A terminal keeps its own
    // Find; on Linux the shell keeps these keys too, as Zed's terminal does.
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new("cmd-f", FindInThread, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("cmd-g", SelectNextThreadMatch, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new(
                "cmd-shift-g",
                SelectPreviousThreadMatch,
                Some(THREAD_KEY_CONTEXT),
            ),
            KeyBinding::new("alt-cmd-c", ToggleCaseSensitive, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("alt-cmd-w", ToggleWholeWord, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("alt-cmd-x", ToggleRegex, Some(THREAD_KEY_CONTEXT)),
        ]);
    } else {
        let context = Some("AgentThread && !Terminal");
        cx.bind_keys([
            KeyBinding::new("ctrl-f", FindInThread, context),
            KeyBinding::new("f3", SelectNextThreadMatch, context),
            KeyBinding::new("shift-f3", SelectPreviousThreadMatch, context),
            KeyBinding::new("alt-c", ToggleCaseSensitive, context),
            KeyBinding::new("alt-w", ToggleWholeWord, context),
            KeyBinding::new("alt-r", ToggleRegex, context),
        ]);
    }
    // Zed's keys for answering a permission request.
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new("cmd-y", AllowOnce, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("cmd-alt-y", AllowAlways, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("cmd-alt-z", RejectOnce, Some(THREAD_KEY_CONTEXT)),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new("shift-alt-a", AllowOnce, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("shift-alt-q", AllowAlways, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("shift-alt-x", RejectOnce, Some(THREAD_KEY_CONTEXT)),
        ]);
    }
    crate::attachment_image::init(cx);
}
