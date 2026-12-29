//! A text input: one line, which scrolls sideways to follow the cursor once the text is wider
//! than it, or several that wrap and grow up to a limit ([`TextInput::multi_line`],
//! [`TextInput::wrapping`]).
//!
//! Derived from gpui's `examples/input.rs` (Apache-2.0), restyled with the active theme and
//! made to emit [`TextInputEvent`]s so owners can react to edits. An input of several lines also
//! holds chips: a piece of its text drawn as an outlined box with an icon, which the cursor steps
//! over and Backspace removes whole (Zed's mention creases).

/// A keystroke held with the platform's main modifier, Cmd on macOS and Ctrl elsewhere, for
/// [`gpui::KeyBinding::new`]: `secondary!("shift-z")` is `"cmd-shift-z"` on macOS. GPUI resolves
/// a `secondary-` keystroke only in [`gpui::KeyBinding::load`], at run time (for the web, where
/// the host is only known then); agentZ runs on macOS and Linux, known when it's built.
#[cfg(target_os = "macos")]
#[macro_export]
macro_rules! secondary {
    ($keystroke:literal) => {
        concat!("cmd-", $keystroke)
    };
}

/// A keystroke held with the platform's main modifier, Cmd on macOS and Ctrl elsewhere, for
/// [`gpui::KeyBinding::new`]: `secondary!("shift-z")` is `"ctrl-shift-z"` on Linux. GPUI resolves
/// a `secondary-` keystroke only in [`gpui::KeyBinding::load`], at run time (for the web, where
/// the host is only known then); agentZ runs on macOS and Linux, known when it's built.
#[cfg(not(any(target_os = "macos", target_family = "wasm")))]
#[macro_export]
macro_rules! secondary {
    ($keystroke:literal) => {
        concat!("ctrl-", $keystroke)
    };
}

/// A keystroke held with the platform's main modifier, for [`gpui::KeyBinding::new`]: in a
/// browser, where one build serves Macs and PCs, GPUI's `secondary-`, which the web platform
/// resolves to Cmd in a Mac's browser and Ctrl elsewhere, as t3code's `mod` keys are.
#[cfg(target_family = "wasm")]
#[macro_export]
macro_rules! secondary {
    ($keystroke:literal) => {
        concat!("secondary-", $keystroke)
    };
}

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

// GPUI's clock: std's natively, the browser's on the web.
use web_time::Instant;

use serde::{Deserialize, Serialize};

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, EventEmitter, FocusHandle, Focusable,
    ImageSource, KeyBinding, MouseButton, Pixels, SharedString, Size, Subscription, Window,
    actions, div, prelude::*, px,
};

mod actions;
mod chip_preview;
mod content;
mod edit_menu;
mod element;
mod input_handler;
#[cfg(test)]
mod tests;

pub use chip_preview::{FittedImage, image_size};
use edit_menu::EditMenu;
pub use edit_menu::{anchored_menu, touch_menu_entry};
use element::{TextElement, TextLayout};

actions!(
    text_input,
    [
        Backspace,
        Delete,
        DeleteToPreviousWordStart,
        DeleteToNextWordEnd,
        DeleteToBeginningOfLine,
        DeleteToEndOfLine,
        Left,
        Right,
        WordLeft,
        WordRight,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectUp,
        SelectDown,
        SelectAll,
        Home,
        End,
        SelectToBeginningOfLine,
        SelectToEndOfLine,
        MoveToBeginning,
        MoveToEnd,
        SelectToBeginning,
        SelectToEnd,
        Newline,
        ShowCharacterPalette,
        Paste,
        /// Pastes the clipboard's text, without what an owner makes of the rest of it.
        PasteRaw,
        Cut,
        Copy,
        Undo,
        Redo,
    ]
);

const CURSOR_BLINK_INTERVAL: Duration = Duration::from_millis(500);
/// Edits this close together undo as one, as in Zed's buffers (`text::History`).
const UNDO_GROUP_INTERVAL: Duration = Duration::from_millis(300);
/// The most edits undo goes back through.
const UNDO_LIMIT: usize = 200;
/// The most text the undo history keeps, its latest edit's however long.
const UNDO_BYTES_LIMIT: usize = 16 * 1024 * 1024;
const CURSOR_WIDTH: Pixels = px(1.5);
const MASK: char = '•';
const KEY_CONTEXT: &str = "TextInput";
/// In the key context of an input of several lines.
pub const MULTI_LINE_CONTEXT: &str = "multiline";
/// In the key context while the input's owner shows a menu for it, such as completions, so the
/// owner's bindings for the menu's keys come before the input's.
pub const MENU_CONTEXT: &str = "menu";
/// A chip's text: room for its icon, then its label, then a little space. Non-breaking, so a
/// chip isn't wrapped across rows.
const CHIP_ICON_ROOM: &str = "\u{a0}\u{a0}\u{a0}";
const CHIP_END: &str = "\u{a0}";
const CHIP_LABEL_MAX_CHARS: usize = 40;
/// The most an image chip's hover preview takes.
pub const CHIP_IMAGE_PREVIEW_SIZE: Size<Pixels> = Size {
    width: px(320.),
    height: px(240.),
};

pub fn init(cx: &mut App) {
    let multi_line = Some("TextInput && multiline");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some(KEY_CONTEXT)),
        KeyBinding::new("delete", Delete, Some(KEY_CONTEXT)),
        KeyBinding::new("left", Left, Some(KEY_CONTEXT)),
        KeyBinding::new("right", Right, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-left", SelectLeft, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-right", SelectRight, Some(KEY_CONTEXT)),
        KeyBinding::new("home", Home, Some(KEY_CONTEXT)),
        KeyBinding::new("end", End, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-home", SelectToBeginningOfLine, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-end", SelectToEndOfLine, Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("a"), SelectAll, Some(KEY_CONTEXT)),
        // On the web, `read_from_clipboard()` isn't synchronous: paste arrives through
        // the browser's DOM `paste` event into `EntityInputHandler::paste`, which binding
        // `secondary-v` here would suppress via `prevent_default()`.
        #[cfg(not(target_family = "wasm"))]
        KeyBinding::new(secondary!("v"), Paste, Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("c"), Copy, Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("x"), Cut, Some(KEY_CONTEXT)),
        // Zed's: Cmd-Z and Cmd-Shift-Z on macOS, Ctrl-Z, Ctrl-Shift-Z and Ctrl-Y elsewhere.
        KeyBinding::new(secondary!("z"), Undo, Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("shift-z"), Redo, Some(KEY_CONTEXT)),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some(KEY_CONTEXT)),
        // Zed's message editor: Shift-Enter for a new line, as Enter sends.
        KeyBinding::new("shift-enter", Newline, multi_line),
        KeyBinding::new("up", Up, multi_line),
        KeyBinding::new("down", Down, multi_line),
        KeyBinding::new("shift-up", SelectUp, multi_line),
        KeyBinding::new("shift-down", SelectDown, multi_line),
    ]);
    // Checked at runtime so a Mac browser gets macOS word/line keys too.
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new("cmd-left", Home, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-right", End, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-shift-left", SelectToBeginningOfLine, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-shift-right", SelectToEndOfLine, Some(KEY_CONTEXT)),
            KeyBinding::new("alt-left", WordLeft, Some(KEY_CONTEXT)),
            KeyBinding::new("alt-right", WordRight, Some(KEY_CONTEXT)),
            KeyBinding::new("alt-shift-left", SelectWordLeft, Some(KEY_CONTEXT)),
            KeyBinding::new("alt-shift-right", SelectWordRight, Some(KEY_CONTEXT)),
            KeyBinding::new(
                "alt-backspace",
                DeleteToPreviousWordStart,
                Some(KEY_CONTEXT),
            ),
            KeyBinding::new("alt-delete", DeleteToNextWordEnd, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-backspace", DeleteToBeginningOfLine, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-k", DeleteToEndOfLine, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-up", MoveToBeginning, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-down", MoveToEnd, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-shift-up", SelectToBeginning, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-shift-down", SelectToEnd, Some(KEY_CONTEXT)),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new("ctrl-y", Redo, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-left", WordLeft, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-right", WordRight, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-shift-left", SelectWordLeft, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-shift-right", SelectWordRight, Some(KEY_CONTEXT)),
            KeyBinding::new(
                "ctrl-backspace",
                DeleteToPreviousWordStart,
                Some(KEY_CONTEXT),
            ),
            KeyBinding::new("ctrl-delete", DeleteToNextWordEnd, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-home", MoveToBeginning, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-end", MoveToEnd, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-shift-home", SelectToBeginning, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-shift-end", SelectToEnd, Some(KEY_CONTEXT)),
        ]);
    }
}

pub enum TextInputEvent {
    Changed,
    /// Paste or Paste as Plain Text (`plain`) in an input whose owner pastes
    /// ([`TextInput::handles_paste`]).
    Paste {
        item: ClipboardItem,
        plain: bool,
    },
    /// A click on a chip that selected nothing.
    ChipClicked(ChipId),
    /// A click on the placeholder's words or its hint, while it has a hint
    /// ([`TextInput::set_placeholder_hint`]): the placeholder is an offer the click takes.
    PlaceholderClicked,
}

pub type ChipId = u64;

/// What hovering a chip shows.
#[derive(Clone)]
pub enum ChipPreview {
    Text(SharedString),
    Image(ImageSource),
}

/// A piece of the text drawn as one outlined box with an icon.
#[derive(Clone)]
pub struct Chip {
    pub id: ChipId,
    /// Its text in the input's.
    pub range: Range<usize>,
    /// The icon's SVG asset path.
    pub icon: SharedString,
    pub preview: ChipPreview,
    /// What copying it gives.
    pub copy_text: SharedString,
    /// What its owner keeps to bring it back when what's copied is pasted ([`CopiedChip`]).
    pub payload: Option<SharedString>,
}

/// A chip in copied text: where its `copy_text` is in the text, and its payload. The clipboard
/// keeps these beside the text, so pasting in the owner brings the chips back; anywhere else
/// pastes the text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CopiedChip {
    pub range: Range<usize>,
    pub payload: String,
}

impl CopiedChip {
    /// A copy of `text` that takes its chips along.
    pub fn clipboard_item(text: String, chips: Vec<CopiedChip>) -> ClipboardItem {
        if chips.is_empty() {
            return ClipboardItem::new_string(text);
        }
        ClipboardItem::new_string_with_json_metadata(text, chips)
    }

    /// The text of a copy with chips, and the chips in it.
    pub fn from_clipboard(item: &ClipboardItem) -> Option<(String, Vec<CopiedChip>)> {
        let text = item.text()?;
        let chips: Vec<CopiedChip> = serde_json::from_str(item.metadata()?).ok()?;
        // The clipboard keeps the metadata only for the text it was copied with, but whatever
        // else wrote it may not have.
        let fits = |chip: &CopiedChip| text.get(chip.range.clone()).is_some();
        let mut previous_end = 0;
        let is_ordered = chips.iter().all(|chip| {
            let ordered = chip.range.start >= previous_end && fits(chip);
            previous_end = chip.range.end;
            ordered
        });
        is_ordered.then_some((text, chips))
    }
}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    /// A key drawn in an outlined box after the placeholder's last word, as t3code's prompt
    /// suggestion's `⇥ Tab`: it makes the placeholder an offer a click takes.
    placeholder_hint: Option<SharedString>,
    /// Whether the pointer is over the placeholder's hint, which brightens it.
    hint_hovered: bool,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    /// The guess an owner such as dictation is still replacing, drawn dimmed.
    dimmed_range: Option<Range<usize>>,
    layout: Option<TextLayout>,
    is_selecting: bool,
    select_mode: SelectMode,
    /// Whether the blinking cursor is in its visible phase.
    cursor_visible: bool,
    is_blinking: bool,
    /// Invalidates pending blinks when blinking restarts or stops.
    blink_epoch: usize,
    /// Starts/stops blinking on focus, blur and window activation (registered on first render,
    /// which is the first time a window is at hand).
    focus_subscriptions: Vec<Subscription>,
    /// Shows a bullet for each character, for secrets, and doesn't copy them.
    masked: bool,
    /// With several lines, how many show before it scrolls.
    max_lines: Option<usize>,
    /// The rows a several-line input is tall when it has fewer.
    min_lines: usize,
    /// Whether Shift-Enter and pasting make line breaks, with several lines.
    line_breaks: bool,
    /// Whether pasted text keeps its line breaks on the input's one line.
    keeps_line_breaks: bool,
    chips: Vec<Chip>,
    next_chip_id: ChipId,
    scroll_top: Pixels,
    /// How far one line is scrolled sideways.
    scroll_left: Pixels,
    /// Scroll the cursor into view at the next layout.
    autoscroll: bool,
    /// Where Up and Down aim, kept across a run of them as in any editor.
    goal_x: Option<Pixels>,
    menu_open: bool,
    handles_paste: bool,
    /// The user can't change the text now ([`TextInput::set_locked`]).
    locked: bool,
    /// The edit menu a right-click or long press opened, while it's up.
    edit_menu: Option<EditMenu>,
    /// What a software keyboard's confirm key advertises ([`TextInput::input_action`]).
    input_action: gpui::TextInputAction,
    hovered_chip: Option<(ChipId, Bounds<Pixels>)>,
    /// The chip a click went down on, a click on it once the mouse goes up there.
    pressed_chip: Option<ChipId>,
    /// Stands for the input in the window's scroll latching (`Window::takes_scroll`).
    scroll_area: Rc<()>,
    /// What the text was before each group of edits, the latest last.
    undo_stack: Vec<Snapshot>,
    /// What undoing went back from, the latest undone last.
    redo_stack: Vec<Snapshot>,
    /// When the last edit was, for grouping the next with it; none after an undo or redo, or a
    /// replacement of the whole text, so the next edit starts a group of its own.
    last_edit_at: Option<Instant>,
    /// Whether the last edit was a guess the next one replaces in the same undo step
    /// ([`TextInput::replace_guess`]).
    last_edit_was_guess: bool,
}

/// The text, its chips and the selection, as undo brings them back.
struct Snapshot {
    content: SharedString,
    chips: Vec<Chip>,
    selected_range: Range<usize>,
    selection_reversed: bool,
}

/// What a drag selects by, set by the click that started it (Zed's editor's `SelectMode`).
enum SelectMode {
    Character,
    /// Whole words, from the double-clicked one.
    Word(Range<usize>),
    /// Whole lines, from the triple-clicked one.
    Line(Range<usize>),
    All,
}

/// Zed's `CharKind`, ordered so a word wins over punctuation, and punctuation over whitespace.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CharKind {
    Whitespace,
    Punctuation,
    Word,
}

impl CharKind {
    fn of(character: char) -> Self {
        if character.is_alphanumeric() || character == '_' {
            Self::Word
        } else if character.is_whitespace() {
            Self::Whitespace
        } else {
            Self::Punctuation
        }
    }
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_subscriptions.is_empty() {
            let focus_handle = self.focus_handle.clone();
            self.focus_subscriptions = vec![
                cx.on_focus(&focus_handle, window, |this, window, cx| {
                    if window.is_window_active() {
                        this.cursor_visible = true;
                        this.schedule_blink(window, cx);
                        cx.notify();
                    }
                }),
                cx.on_blur(&focus_handle, window, |this, _, cx| {
                    this.stop_blinking(cx);
                }),
                cx.observe_window_activation(window, |this, window, cx| {
                    if this.is_actively_focused(window) {
                        this.cursor_visible = true;
                        this.schedule_blink(window, cx);
                        cx.notify();
                    } else {
                        this.stop_blinking(cx);
                    }
                }),
            ];
        }
        if self.is_actively_focused(window) {
            if !self.is_blinking {
                self.cursor_visible = true;
                self.schedule_blink(window, cx);
            }
        } else if self.is_blinking || self.cursor_visible {
            self.cursor_visible = false;
            self.is_blinking = false;
            self.blink_epoch += 1;
        }
        let preview = self.render_chip_preview(cx);
        div()
            .id("text-input")
            .flex()
            .w_full()
            .key_context({
                let mut context = gpui::KeyContext::new_with_defaults(cx.platform_info().os);
                context.add(KEY_CONTEXT);
                if self.is_multi_line() {
                    context.add(MULTI_LINE_CONTEXT);
                }
                if self.menu_open {
                    context.add(MENU_CONTEXT);
                }
                context
            })
            .track_focus(&{
                let focus_handle = self.focus_handle(cx);
                // Every field in a dialog or a page of controls is one of its stops.
                if window.is_in_tab_scope() {
                    focus_handle.tab_stop(true)
                } else {
                    focus_handle
                }
            })
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_to_previous_word_start))
            .on_action(cx.listener(Self::delete_to_next_word_end))
            .on_action(cx.listener(Self::delete_to_beginning_of_line))
            .on_action(cx.listener(Self::delete_to_end_of_line))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_to_beginning_of_line))
            .on_action(cx.listener(Self::select_to_end_of_line))
            .on_action(cx.listener(Self::move_to_beginning))
            .on_action(cx.listener(Self::move_to_end))
            .on_action(cx.listener(Self::select_to_beginning))
            .on_action(cx.listener(Self::select_to_end))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::paste_raw))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .map(|this| {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                let this =
                    this.on_mouse_up(MouseButton::Middle, cx.listener(Self::on_middle_mouse_up));
                this.on_mouse_move(cx.listener(Self::on_mouse_move))
            })
            // Moves are only heard over the input, so leaving it ends a chip's or hint's hover.
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered {
                    let chip = this.hovered_chip.take().is_some();
                    let hint = std::mem::take(&mut this.hint_hovered);
                    if chip || hint {
                        cx.notify();
                    }
                }
            }))
            .on_scroll(cx.listener(Self::on_scroll_wheel))
            .child(TextElement { input: cx.entity() })
            .children(preview)
            .children(self.edit_menu.as_ref().map(|edit_menu| {
                edit_menu::anchored_menu(
                    edit_menu.menu.clone(),
                    edit_menu.position,
                    edit_menu.from_touch,
                )
            }))
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
