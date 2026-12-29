//! Settings › Appearance › Panels: the thread panel docked or as a card (`design/panels`,
//! topic 2 A), whose widths the panels keep (topic 5), and Reset Layout.

use gpui::{AnyElement, Context, Window};
use ui::{ContextMenu, DropdownMenu, IconPosition, prelude::*};

use super::SettingsPage;
use super::defaults::reset_app_setting;
use super::rows::{render_row, render_row_with_reset};
use crate::app_settings::{PanelWidths, ThreadPanelStyle};
use crate::panel_layouts::PanelLayouts;
use crate::settings_page::rows::SettingsSelect as _;
use crate::settings_page::rows::row_button;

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
            "Fixed at the right of the thread, or a card over it. The button in the thread's header shows and hides it.",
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
            "Each thread keeps its own widths, or all threads share one. Kept on this device.",
            div()
                .debug_selector(|| "panel-widths".to_string())
                .child(DropdownMenu::new("panel-widths", current.label(), menu).settings_select())
                .into_any_element(),
            reset_app_setting!(self, cx, panel_widths),
            cx,
        )
    }

    /// Every size dragged, back to its default, as View › Reset Layout does.
    pub(super) fn render_reset_layout_row(&self, cx: &mut Context<Self>) -> AnyElement {
        render_row(
            "Reset layout",
            "Puts all panels back to their normal sizes, in every thread.",
            div()
                .debug_selector(|| "reset-layout".to_string())
                .child(
                    row_button("reset-layout", "Reset Layout")
                        .on_click(|_, _, cx| PanelLayouts::reset_sizes(cx)),
                )
                .into_any_element(),
            cx,
        )
    }
}
