//! What's typed into the terminal: the IME's marked text, keys turned into escape sequences, and
//! the actions for the clipboard, clearing and scrolling the history.

use agentz_protocol::terminal::{TerminalInput, TerminalModes, TerminalScroll};
use agentz_protocol::terminal_keys::{self, Keystroke as TerminalKeystroke};
use gpui::{Context, KeyDownEvent, OperatingSystem, Window};

use super::{
    Clear, Copy, Paste, ScrollLineDown, ScrollLineUp, ScrollPageDown, ScrollPageUp, ScrollToBottom,
    ScrollToTop, SelectAll, SendKeystroke, SendText, TerminalView,
};

impl TerminalView {
    pub(crate) fn marked_text(&self) -> Option<&str> {
        self.marked_text.as_deref()
    }

    /// The marked text's range, in UTF-16.
    pub(crate) fn marked_text_range(&self) -> Option<std::ops::Range<usize>> {
        self.marked_text
            .as_ref()
            .map(|text| 0..text.encode_utf16().count())
    }

    pub(crate) fn set_marked_text(&mut self, text: String, cx: &mut Context<Self>) {
        if text.is_empty() {
            return self.clear_marked_text(cx);
        }
        // A phone's keyboard composes the letter Ctrl is held for as a word of its own.
        if let Some(keystroke) = self.take_ctrl(&text) {
            self.process_keystroke(&keystroke, cx);
            return self.clear_marked_text(cx);
        }
        self.marked_text = Some(text);
        cx.notify();
    }

    pub(crate) fn clear_marked_text(&mut self, cx: &mut Context<Self>) {
        if self.marked_text.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn commit_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(keystroke) = self.take_ctrl(text) {
            self.process_keystroke(&keystroke, cx);
            cx.notify();
        } else if !text.is_empty() {
            self.write(text.as_bytes().to_vec(), cx);
        }
    }

    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.prefer_character_input && event.keystroke.key_char.is_some() {
            return;
        }
        if self.process_keystroke(&terminal_keystroke(&event.keystroke), cx) {
            cx.stop_propagation();
        }
    }

    /// Sends a key's escape sequence. Keys that type text are left to the IME, which commits
    /// them through [`Self::commit_text`].
    pub(super) fn process_keystroke(
        &mut self,
        keystroke: &TerminalKeystroke,
        cx: &mut Context<Self>,
    ) -> bool {
        let modes = self.modes(cx);
        // Option types characters on a Mac's and an iPad's keyboard, in their browsers too.
        let alt_as_meta = !matches!(
            cx.platform_info().os,
            OperatingSystem::Mac | OperatingSystem::Ios
        );
        match terminal_keys::to_esc_str(keystroke, modes, alt_as_meta) {
            Some(esc) => {
                self.write(esc.into_owned().into_bytes(), cx);
                true
            }
            None => false,
        }
    }

    pub(super) fn send_text(&mut self, action: &SendText, _: &mut Window, cx: &mut Context<Self>) {
        self.write(action.0.clone().into_bytes(), cx);
    }

    pub(super) fn send_keystroke(
        &mut self,
        action: &SendKeystroke,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match TerminalKeystroke::parse(&action.0) {
            Some(keystroke) => {
                self.process_keystroke(&keystroke, cx);
            }
            None => log::error!("invalid terminal keystroke: {}", action.0),
        }
    }

    pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.terminal.update(cx, |terminal, cx| terminal.copy(cx));
    }

    pub(super) fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.terminal
                .update(cx, |terminal, cx| terminal.paste(text, cx));
            return;
        }
        #[cfg(target_family = "wasm")]
        {
            let read = cx.read_from_clipboard_async();
            cx.spawn(async move |this, cx| {
                let Ok(Some(item)) = read.await else {
                    return;
                };
                let Some(text) = item.text() else {
                    return;
                };
                this.update(cx, |this, cx| {
                    this.terminal
                        .update(cx, |terminal, cx| terminal.paste(text, cx));
                })
                .ok();
            })
            .detach();
        }
    }

    pub(super) fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.terminal
            .update(cx, |terminal, cx| terminal.select_all(cx));
    }

    pub(super) fn clear(&mut self, _: &Clear, _: &mut Window, cx: &mut Context<Self>) {
        self.terminal
            .update(cx, |terminal, cx| terminal.input(TerminalInput::Clear, cx));
    }

    /// Scrolls the history; full-screen programs have none, so their keys go through.
    fn scroll(&mut self, scroll: TerminalScroll, cx: &mut Context<Self>) {
        if self.modes(cx).contains(TerminalModes::ALT_SCREEN) {
            cx.propagate();
            return;
        }
        self.terminal
            .update(cx, |terminal, cx| terminal.scroll(scroll, cx));
    }

    pub(super) fn scroll_line_up(
        &mut self,
        _: &ScrollLineUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll(TerminalScroll::Lines(1), cx);
    }

    pub(super) fn scroll_line_down(
        &mut self,
        _: &ScrollLineDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll(TerminalScroll::Lines(-1), cx);
    }

    pub(super) fn scroll_page_up(
        &mut self,
        _: &ScrollPageUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll(TerminalScroll::PageUp, cx);
    }

    pub(super) fn scroll_page_down(
        &mut self,
        _: &ScrollPageDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll(TerminalScroll::PageDown, cx);
    }

    pub(super) fn scroll_to_top(
        &mut self,
        _: &ScrollToTop,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll(TerminalScroll::Top, cx);
    }

    pub(super) fn scroll_to_bottom(
        &mut self,
        _: &ScrollToBottom,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll(TerminalScroll::Bottom, cx);
    }
}

/// A GPUI keystroke in the terms of the protocol's key mappings.
fn terminal_keystroke(keystroke: &gpui::Keystroke) -> TerminalKeystroke {
    let modifiers = keystroke.modifiers;
    TerminalKeystroke {
        modifiers: terminal_keys::Modifiers {
            control: modifiers.control,
            alt: modifiers.alt,
            shift: modifiers.shift,
            platform: modifiers.platform,
            function: modifiers.function,
        },
        key: keystroke.key.clone(),
        key_char: keystroke.key_char.clone(),
    }
}
