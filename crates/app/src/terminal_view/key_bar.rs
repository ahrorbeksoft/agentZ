//! The keys a phone's keyboard lacks, in a bar under the terminal (`design/phone`, after
//! t3code's): Esc, Tab, the arrows and the signs shells are full of, with Ctrl for the next key
//! typed. Paste and the keyboard's own key stay at the end while the rest scrolls.

use gpui::{
    AnyElement, App, Context, Focusable as _, MouseButton, SharedString, Stateful, Window, div,
};
use ui::utils::has_touch_sizes;
use ui::{prelude::*, rems_from_px};

use super::{Paste, TerminalView};
use crate::responsive::{SafeAreaInsets, TOUCH_TARGET_MIN};
use agentz_protocol::terminal_keys::Keystroke as TerminalKeystroke;

/// What a key of the bar does.
enum BarKey {
    /// Presses a key, as [`super::SendKeystroke`] names it.
    Press(&'static str),
    Type(&'static str),
}

/// Each key's label, what a screen reader calls it, and what it does, those used most first.
const KEYS: &[(&str, &str, BarKey)] = &[
    ("esc", "Escape", BarKey::Press("escape")),
    ("tab", "Tab", BarKey::Press("tab")),
    ("↑", "Up", BarKey::Press("up")),
    ("↓", "Down", BarKey::Press("down")),
    ("←", "Left", BarKey::Press("left")),
    ("→", "Right", BarKey::Press("right")),
    ("^C", "Control C", BarKey::Press("ctrl-c")),
    ("/", "Slash", BarKey::Type("/")),
    ("-", "Dash", BarKey::Type("-")),
    ("|", "Pipe", BarKey::Type("|")),
    ("~", "Tilde", BarKey::Type("~")),
    ("^D", "Control D", BarKey::Press("ctrl-d")),
    ("home", "Home", BarKey::Press("home")),
    ("end", "End", BarKey::Press("end")),
    ("pgup", "Page Up", BarKey::Press("pageup")),
    ("pgdn", "Page Down", BarKey::Press("pagedown")),
];

impl TerminalView {
    /// The bar, where the terminal is typed into with fingers.
    pub(super) fn render_key_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !has_touch_sizes(cx) {
            return None;
        }
        let border = cx.theme().colors().border;
        let background = cx.theme().colors().panel_background;
        let is_ctrl_held = self.is_ctrl_held;
        // Over the home bar, while no keyboard covers it.
        let bottom = SafeAreaInsets::current().bottom;
        let ctrl = key("terminal-key-ctrl", "Control", is_ctrl_held, cx)
            .child("ctrl")
            .on_click(cx.listener(|this, _, _, cx| {
                this.is_ctrl_held = !this.is_ctrl_held;
                cx.notify();
            }));
        let mut keys = Vec::with_capacity(KEYS.len() + 1);
        for (index, (label, name, action)) in KEYS.iter().enumerate() {
            if index == 2 {
                break;
            }
            keys.push(self.render_bar_key(label, name, action, cx));
        }
        keys.push(ctrl.into_any_element());
        for (label, name, action) in &KEYS[2..] {
            keys.push(self.render_bar_key(label, name, action, cx));
        }
        Some(
            h_flex()
                .debug_selector(|| "terminal-key-bar".into())
                .flex_none()
                .w_full()
                .h(TOUCH_TARGET_MIN + bottom)
                .pb(bottom)
                .border_t_1()
                .border_color(border)
                .bg(background)
                .child(
                    h_flex()
                        .id("terminal-keys")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_x_scroll()
                        .children(keys),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .h_full()
                        .border_l_1()
                        .border_color(border)
                        .child(
                            key("terminal-key-paste", "Paste", false, cx)
                                .child("paste")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.paste(&Paste, window, cx)
                                })),
                        )
                        .child(
                            key("terminal-key-keyboard", "Keyboard", false, cx)
                                .child(
                                    Icon::new(IconName::Keyboard)
                                        .size(IconSize::Medium)
                                        .color(Color::Muted),
                                )
                                .on_click(cx.listener(Self::toggle_keyboard)),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_bar_key(
        &self,
        label: &'static str,
        name: &'static str,
        action: &'static BarKey,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        key(
            SharedString::from(format!("terminal-key-{name}")),
            name,
            false,
            cx,
        )
        .child(label)
        .on_click(cx.listener(move |this, _, _, cx| {
            match action {
                BarKey::Press(keystroke) => {
                    if let Some(keystroke) = TerminalKeystroke::parse(keystroke) {
                        this.process_keystroke(&keystroke, cx);
                    }
                }
                BarKey::Type(text) => this.commit_text(text, cx),
            }
            cx.notify();
        }))
        .into_any_element()
    }

    /// Brings the keyboard up, or puts it away while it's up: a phone's own key for that is
    /// missing from iOS'.
    fn toggle_keyboard(
        &mut self,
        _: &gpui::ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_keyboard_wanted {
            window.dismiss_virtual_keyboard();
        } else {
            window.focus(&self.focus_handle(cx), cx);
            window.request_virtual_keyboard();
        }
        self.is_keyboard_wanted = !self.is_keyboard_wanted;
        cx.notify();
    }

    /// With the bar's Ctrl held, the key for `text` typed with it: Ctrl lasts for one key.
    pub(super) fn take_ctrl(&mut self, text: &str) -> Option<TerminalKeystroke> {
        if !self.is_ctrl_held {
            return None;
        }
        self.is_ctrl_held = false;
        let mut characters = text.chars();
        let character = characters.next()?.to_ascii_lowercase();
        if characters.next().is_some() || !character.is_ascii_graphic() {
            return None;
        }
        TerminalKeystroke::parse(&format!("ctrl-{character}"))
    }
}

/// One key of the bar, lit while it's held.
fn key(
    id: impl Into<gpui::ElementId>,
    name: &'static str,
    is_held: bool,
    cx: &App,
) -> Stateful<gpui::Div> {
    let colors = cx.theme().colors();
    let (pressed, held) = (colors.element_active, colors.element_selected);
    div()
        .id(id)
        .debug_selector(move || format!("terminal-key-{name}"))
        .role(gpui::Role::Button)
        .aria_label(name)
        // The terminal keeps the focus, and with it the keyboard.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .flex_none()
        .min_w(TOUCH_TARGET_MIN)
        .h_full()
        .px_2()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(rems_from_px(15_f32))
        .text_color(colors.text)
        .when(is_held, |key| key.bg(held))
        .active(move |style| style.bg(pressed))
}
