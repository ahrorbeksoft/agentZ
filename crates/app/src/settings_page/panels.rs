//! Settings › Appearance › Panels: the thread panel docked or as a card (`design/panels`,
//! topic 2 A), and whose widths the panels keep (topic 5).

use gpui::{AnyElement, Context, Window};
use ui::{ContextMenu, DropdownMenu, IconPosition, prelude::*};

use super::SettingsPage;
use super::defaults::reset_app_setting;
use super::rows::render_row_with_reset;
use crate::app_settings::{PanelWidths, ThreadPanelStyle};
use crate::settings_page::rows::SettingsSelect as _;

impl SettingsPage {
    pub(super) fn render_thread_panel_style_row(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self.app_settings.read(cx).settings().thread_panel;
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in ThreadPanelStyle::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.thread_panel = value, cx)
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Thread panel",
            "Docked at the thread's right, or a card over the conversation's top right. The \
             header's panel button shows and hides it either way.",
            div()
                .debug_selector(|| "thread-panel-style".to_string())
                .child(
                    DropdownMenu::new("thread-panel-style", current.label(), menu)
                        .settings_select(),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, thread_panel),
            cx,
        )
    }

    pub(super) fn render_panel_widths_row(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self.app_settings.read(cx).settings().panel_widths;
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in PanelWidths::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.panel_widths = value, cx)
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Panel widths",
            "Whose widths the thread panel and Changes keep when you drag their edges: each \
             thread its own, or one each for every thread. Both are kept on this device.",
            div()
                .debug_selector(|| "panel-widths".to_string())
                .child(DropdownMenu::new("panel-widths", current.label(), menu).settings_select())
                .into_any_element(),
            reset_app_setting!(self, cx, panel_widths),
            cx,
        )
    }
}
