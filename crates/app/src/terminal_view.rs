//! A terminal on screen, from Zed's `TerminalView`: keys, the IME, the clipboard and the mouse,
//! turned into input for the server's terminal. The mouse handling is Zed's `Terminal`'s, kept
//! here because the app's copy of a terminal may be shown in more than one place.

use agentz_protocol::terminal::{TerminalModes, TerminalRange};
use gpui::{
    Action, App, Context, Entity, FocusHandle, Focusable, KeyBinding, Pixels, Point, Subscription,
    Task, Window, actions, px,
};
use text_input::TextInput;
use ui::{Tooltip, prelude::*};

use crate::app_settings::AppSettingsStore;
use crate::terminal_element::{self, GridLayout, HoveredLink, TerminalElement, TerminalMode};
use crate::terminal_entity::Terminal;
use crate::terminal_mouse::SelectionSide;

mod find;
mod input;
mod mouse;

pub(crate) const KEY_CONTEXT: &str = "Terminal";
/// The find bar's, outside the terminal's so the keys typed there don't reach the shell.
pub(crate) const FIND_KEY_CONTEXT: &str = "TerminalFind";

actions!(
    terminal,
    [
        /// Copies the selection.
        Copy,
        /// Pastes the clipboard's text.
        Paste,
        /// Selects everything, history included.
        SelectAll,
        /// Clears the screen and history, keeping the prompt.
        Clear,
        /// Scrolls back one line.
        ScrollLineUp,
        /// Scrolls forward one line.
        ScrollLineDown,
        /// Scrolls back a screen.
        ScrollPageUp,
        /// Scrolls forward a screen.
        ScrollPageDown,
        /// Scrolls to the start of the history.
        ScrollToTop,
        /// Scrolls back to the prompt.
        ScrollToBottom,
        /// Makes every terminal's text bigger.
        IncreaseFontSize,
        /// Makes every terminal's text smaller.
        DecreaseFontSize,
        /// Puts every terminal's text back to its default size.
        ResetFontSize,
        /// Finds text in the terminal and its history.
        Find,
        /// Shows the next match, toward the prompt.
        SelectNextMatch,
        /// Shows the previous match, back in the history.
        SelectPreviousMatch,
        /// Closes the find bar.
        DismissFind,
    ]
);

/// Types text into the terminal.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = terminal, no_json)]
pub struct SendText(pub String);

/// Presses a key in the terminal, as `ctrl-c` names it.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = terminal, no_json)]
pub struct SendKeystroke(pub String);

pub fn init(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    let send_keystroke = |key: &str| SendKeystroke(key.to_string());
    let send_text = |text: &str| SendText(text.to_string());
    cx.bind_keys([
        KeyBinding::new("alt-delete", send_text("\u{1b}d"), context),
        // Terminal.app compatibility
        KeyBinding::new("alt-left", send_text("\u{1b}b"), context),
        KeyBinding::new("alt-right", send_text("\u{1b}f"), context),
        KeyBinding::new("alt-b", send_text("\u{1b}b"), context),
        KeyBinding::new("alt-f", send_text("\u{1b}f"), context),
        KeyBinding::new("ctrl-delete", send_text("\u{1b}[3;5~"), context),
        // There are conflicting bindings for these keys in parent contexts.
        KeyBinding::new("up", send_keystroke("up"), context),
        KeyBinding::new("pageup", send_keystroke("pageup"), context),
        KeyBinding::new("down", send_keystroke("down"), context),
        KeyBinding::new("pagedown", send_keystroke("pagedown"), context),
        KeyBinding::new("escape", send_keystroke("escape"), context),
        KeyBinding::new("enter", send_keystroke("enter"), context),
        KeyBinding::new("ctrl-c", send_keystroke("ctrl-c"), context),
        KeyBinding::new("ctrl-r", send_keystroke("ctrl-r"), context),
        KeyBinding::new("ctrl-backspace", send_keystroke("ctrl-w"), context),
        KeyBinding::new("shift-pageup", ScrollPageUp, context),
        KeyBinding::new("shift-pagedown", ScrollPageDown, context),
        KeyBinding::new("shift-up", ScrollLineUp, context),
        KeyBinding::new("shift-down", ScrollLineDown, context),
        KeyBinding::new("shift-home", ScrollToTop, context),
        KeyBinding::new("shift-end", ScrollToBottom, context),
        KeyBinding::new("enter", SelectNextMatch, Some(FIND_KEY_CONTEXT)),
        KeyBinding::new("shift-enter", SelectPreviousMatch, Some(FIND_KEY_CONTEXT)),
        KeyBinding::new("escape", DismissFind, Some(FIND_KEY_CONTEXT)),
    ]);
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            KeyBinding::new("cmd-c", Copy, context),
            KeyBinding::new("cmd-v", Paste, context),
            KeyBinding::new("cmd-a", SelectAll, context),
            KeyBinding::new("cmd-k", Clear, context),
            // Some nice conveniences
            KeyBinding::new("cmd-backspace", send_keystroke("ctrl-u"), context),
            KeyBinding::new("cmd-delete", send_keystroke("ctrl-k"), context),
            KeyBinding::new("cmd-right", send_keystroke("ctrl-e"), context),
            KeyBinding::new("cmd-left", send_keystroke("ctrl-a"), context),
            KeyBinding::new("cmd-up", ScrollPageUp, context),
            KeyBinding::new("cmd-down", ScrollPageDown, context),
            KeyBinding::new("cmd-home", ScrollToTop, context),
            KeyBinding::new("cmd-end", ScrollToBottom, context),
            // Zed's keys for the font size.
            KeyBinding::new("cmd-=", IncreaseFontSize, context),
            KeyBinding::new("cmd-+", IncreaseFontSize, context),
            KeyBinding::new("cmd--", DecreaseFontSize, context),
            KeyBinding::new("cmd-0", ResetFontSize, context),
            // Zed's buffer search keys.
            KeyBinding::new("cmd-f", Find, context),
            KeyBinding::new("cmd-f", Find, Some(FIND_KEY_CONTEXT)),
        ]);
    } else {
        // Zed's Linux terminal keys: the app's own hold Shift as well as Ctrl, and the Ctrl
        // keys its shortcuts take elsewhere (Toggle Diff's Ctrl-D…) go to the shell here.
        cx.bind_keys([
            KeyBinding::new("ctrl-shift-c", Copy, context),
            KeyBinding::new("ctrl-insert", Copy, context),
            KeyBinding::new("ctrl-shift-v", Paste, context),
            KeyBinding::new("shift-insert", Paste, context),
            KeyBinding::new("ctrl-shift-a", SelectAll, context),
            KeyBinding::new("ctrl-shift-l", Clear, context),
            KeyBinding::new("ctrl-b", send_keystroke("ctrl-b"), context),
            KeyBinding::new("ctrl-d", send_keystroke("ctrl-d"), context),
            KeyBinding::new("ctrl-e", send_keystroke("ctrl-e"), context),
            KeyBinding::new("ctrl-j", send_keystroke("ctrl-j"), context),
            KeyBinding::new("ctrl-n", send_keystroke("ctrl-n"), context),
            KeyBinding::new("ctrl-o", send_keystroke("ctrl-o"), context),
            KeyBinding::new("ctrl-p", send_keystroke("ctrl-p"), context),
            KeyBinding::new("ctrl-q", send_keystroke("ctrl-q"), context),
            KeyBinding::new("ctrl-w", send_keystroke("ctrl-w"), context),
            KeyBinding::new("ctrl-=", IncreaseFontSize, context),
            KeyBinding::new("ctrl-+", IncreaseFontSize, context),
            KeyBinding::new("ctrl--", DecreaseFontSize, context),
            KeyBinding::new("ctrl-0", ResetFontSize, context),
            KeyBinding::new("ctrl-shift-f", Find, context),
            KeyBinding::new("ctrl-shift-f", Find, Some(FIND_KEY_CONTEXT)),
        ]);
    }
}

/// Zed's terminal search bar: a query, its matches' count and buttons to step through them.
struct FindBar {
    input: Entity<TextInput>,
    /// The matches the server returned, from the top of the history down.
    matches: Vec<TerminalRange>,
    /// How many there are, those the server left out included.
    total: usize,
    /// The match shown, into `matches`.
    active: Option<usize>,
    search: Option<Task<()>>,
    /// The terminal changed while the search ran, so its matches may have moved.
    stale: bool,
    /// The selection on its way to become the query.
    seed: Option<Task<()>>,
    _subscription: Subscription,
}

impl FindBar {
    /// Zed's count: the match shown and how many there are, or 0/0.
    fn count(&self) -> String {
        match self.active {
            Some(index) => format!(
                "{}/{}",
                self.total - self.matches.len() + index + 1,
                self.total
            ),
            None => "0/0".to_string(),
        }
    }
}

pub struct TerminalView {
    terminal: Entity<Terminal>,
    focus_handle: FocusHandle,
    mode: TerminalMode,
    /// The IME's text before it's committed.
    marked_text: Option<String>,
    /// Where the grid was last drawn.
    grid: Option<GridLayout>,
    /// Pixels scrolled that haven't added up to a line yet.
    scroll_px: Pixels,
    selecting: bool,
    mouse_down_position: Option<Point<Pixels>>,
    last_mouse: Option<(agentz_protocol::terminal::TerminalPoint, SelectionSide)>,
    /// Whether the view had focus when it last rendered: focus changes are noticed there, so
    /// views can be made without a window, as a thread's tool calls make them.
    was_focused: bool,
    find_bar: Option<FindBar>,
    /// The link under the mouse while Cmd (Ctrl) is held, and where the mouse is, to find it
    /// again as the screen changes.
    hovered_link: Option<HoveredLink>,
    link_position: Option<Point<Pixels>>,
    /// The link a Cmd-press (Ctrl-press) was on: released on it, it opens.
    mouse_down_link: Option<HoveredLink>,
    /// Its owner hid it ([`Self::set_hidden`]).
    is_hidden: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalView {
    pub fn new(terminal: Entity<Terminal>, mode: TerminalMode, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let view = cx.entity_id();
        let weak_terminal = terminal.downgrade();
        let subscriptions = vec![
            cx.observe(&terminal, |this, _, cx| {
                this.find_again(cx);
                if let Some(position) = this.link_position {
                    this.hovered_link = this.link_at(position, cx);
                }
                cx.notify();
            }),
            cx.on_release(move |_, cx| {
                weak_terminal
                    .update(cx, |terminal, cx| terminal.remove_view(view, cx))
                    .ok();
            }),
        ];
        terminal.update(cx, |terminal, cx| terminal.add_view(view, cx));
        Self {
            terminal,
            focus_handle,
            mode,
            marked_text: None,
            grid: None,
            scroll_px: px(0.),
            selecting: false,
            mouse_down_position: None,
            last_mouse: None,
            was_focused: false,
            find_bar: None,
            hovered_link: None,
            link_position: None,
            mouse_down_link: None,
            is_hidden: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn terminal(&self) -> &Entity<Terminal> {
        &self.terminal
    }

    /// Its owner shows or hides it: a terminal stops streaming while every view is hidden.
    pub fn set_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        if self.is_hidden == hidden {
            return;
        }
        self.is_hidden = hidden;
        let view = cx.entity_id();
        self.terminal.update(cx, |terminal, cx| {
            terminal.set_view_hidden(view, hidden, cx)
        });
    }

    pub(crate) fn set_grid_layout(&mut self, grid: GridLayout) {
        self.grid = Some(grid);
    }

    fn write(&self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.terminal
            .update(cx, |terminal, cx| terminal.write(bytes, cx));
    }

    fn modes(&self, cx: &App) -> TerminalModes {
        self.terminal.read(cx).modes()
    }

    fn focus_changed(&mut self, focused: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.was_focused = focused;
        self.terminal
            .update(cx, |terminal, cx| terminal.focus(focused, cx));
        if focused {
            window.invalidate_character_coordinates();
        }
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        if focused != self.was_focused {
            self.focus_changed(focused, window, cx);
        }
        // The focused view is the one the user is using, also when it comes back on screen
        // still focused after another view of the terminal was used.
        let view = cx.entity_id();
        if focused && !self.terminal.read(cx).is_sized_by(view) {
            self.terminal
                .update(cx, |terminal, cx| terminal.set_sizing_view(view, cx));
        }
        let terminal = self.terminal.read(cx);
        let status = match (terminal.frame(), terminal.error()) {
            (_, Some(error)) => Some(error.clone()),
            (None, None) => Some("Starting…".into()),
            (Some(_), None) => None,
        };
        let scrollable = self.mode == TerminalMode::Scrollable;
        let find_bar = self.render_find_bar(window, cx);
        let screen = div()
            .id("terminal-view")
            .w_full()
            .when(scrollable, |this| this.flex_1().min_h_0())
            .relative()
            .track_focus(&self.focus_handle)
            .key_context(KEY_CONTEXT)
            .when(scrollable, |this| {
                this.on_action(cx.listener(Self::deploy_find))
            })
            .on_action(cx.listener(Self::send_text))
            .on_action(cx.listener(Self::send_keystroke))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::clear))
            .on_action(cx.listener(Self::scroll_line_up))
            .on_action(cx.listener(Self::scroll_line_down))
            .on_action(cx.listener(Self::scroll_page_up))
            .on_action(cx.listener(Self::scroll_page_down))
            .on_action(cx.listener(Self::scroll_to_top))
            .on_action(cx.listener(Self::scroll_to_bottom))
            .on_action(|_: &IncreaseFontSize, _, cx| change_font_size(Some(1.), cx))
            .on_action(|_: &DecreaseFontSize, _, cx| change_font_size(Some(-1.), cx))
            .on_action(|_: &ResetFontSize, _, cx| change_font_size(None, cx))
            .on_action(cx.listener(Self::select_all))
            .on_key_down(cx.listener(Self::key_down))
            .when_some(
                self.hovered_link.as_ref().map(|link| link.url.clone()),
                |this, url| this.tooltip(Tooltip::text(url)),
            )
            .child(TerminalElement::new(
                self.terminal.clone(),
                cx.entity(),
                self.focus_handle.clone(),
                focused,
                self.mode,
            ))
            .when_some(status, |this, status| {
                this.child(
                    div().absolute().top_2().right_3().child(
                        Label::new(status)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
                )
            });
        // The find bar sits beside the terminal rather than in it, outside its key context.
        v_flex()
            .w_full()
            .when(scrollable, |this| this.h_full())
            .children(find_bar)
            .child(screen)
    }
}

/// Steps every terminal's font size by a point, or back to the default, and redraws them.
fn change_font_size(step: Option<f32>, cx: &mut App) {
    let size = match step {
        Some(step) => Some((f32::from(terminal_element::font_size(cx)) + step).clamp(
            terminal_element::MIN_FONT_SIZE,
            terminal_element::MAX_FONT_SIZE,
        )),
        None => None,
    };
    AppSettingsStore::global(cx).update(cx, |store, cx| {
        store.update(|settings| settings.terminal_font_size = size, cx)
    });
    cx.refresh_windows();
}

#[cfg(test)]
mod tests;
