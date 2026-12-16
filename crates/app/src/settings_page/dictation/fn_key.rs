//! Settings › Dictation's 🌐 row, on macOS only (other keyboards don't report the key): the
//! switch for holding 🌐 to dictate in the composer, and, when macOS's own "Press 🌐 key to"
//! isn't Do Nothing, a line saying so with a way to Keyboard settings. agentZ never changes
//! that setting itself.

use gpui::{AnyElement, Context};
use ui::{Switch, prelude::*};

use super::super::SettingsPage;
use super::super::defaults::reset_app_setting;
use super::super::rows::render_row_with_reset_and_details;
use crate::app_settings::DictationSettings;
use crate::dictation::fn_key::{self, FnUsage};

impl SettingsPage {
    pub(super) fn render_fn_key_row(
        &self,
        settings: &DictationSettings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app_settings = self.app_settings.clone();
        let usage = fn_key::usage(cx).filter(|usage| *usage != FnUsage::DoNothing);
        let details = usage.filter(|_| settings.fn_key).map(|usage| {
            h_flex()
                .debug_selector(|| "dictation-fn-key-usage".into())
                .pt_1()
                .gap_2()
                .flex_wrap()
                .child(
                    Label::new(format!(
                        "“Press 🌐 key to” is {} in macOS, which every press of 🌐 does too. Set it to Do Nothing.",
                        usage.label()
                    ))
                    .size(LabelSize::Small)
                    .color(Color::Warning),
                )
                .child(
                    Button::new("dictation-keyboard-settings", "Open Keyboard Settings")
                        .style(ButtonStyle::Outlined)
                        .label_size(LabelSize::Small)
                        .on_click(|_, _, cx| fn_key::open_keyboard_settings(cx)),
                )
                .into_any_element()
        });
        render_row_with_reset_and_details(
            "Hold 🌐 (fn) to dictate",
            "Holding 🌐 alone in a message box dictates until you let go. A double-tap is hands-free, until the next tap.",
            details,
            div()
                .debug_selector(|| "dictation-fn-key".to_string())
                .child(
                    Switch::new("dictation-fn-key", settings.fn_key.into()).on_click(
                        move |state, _, cx| {
                            let enabled = *state == ToggleState::Selected;
                            app_settings.update(cx, |store, cx| {
                                store.update(|settings| settings.dictation.fn_key = enabled, cx)
                            })
                        },
                    ),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, dictation.fn_key),
            cx,
        )
    }
}
