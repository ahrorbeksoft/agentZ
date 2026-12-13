//! Settings › Subthreads › Where they open (t3code's "Open subagents and side chats in",
//! `sideThreadOpenTarget`, #52117; `design/composer-subthreads`, topic 6 C): the side panel or
//! the main view, and ⌘-click the other.

use gpui::{AnyElement, Context, Window};
use ui::{ContextMenu, DropdownMenu, IconPosition, prelude::*};

use super::SettingsPage;
use super::defaults::reset_app_setting;
use super::rows::render_row_with_reset;
use crate::app_settings::SubthreadOpenTarget;
use crate::settings_page::rows::SettingsSelect as _;

/// The row's description, naming the host's modifier (a Mac's browser's too).
fn description(is_mac: bool) -> &'static str {
    if is_mac {
        "Where a click opens a subthread or a subchat. ⌘-click or middle-click opens it in the \
         main view instead."
    } else {
        "Where a click opens a subthread or a subchat. Ctrl-click or middle-click opens it in \
         the main view instead."
    }
}

impl SettingsPage {
    pub(super) fn render_subthread_open_row(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self.app_settings.read(cx).settings().subthread_open_target;
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in SubthreadOpenTarget::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.subthread_open_target = value, cx)
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Where they open",
            description(cx.platform_info().is_mac()),
            div()
                .debug_selector(|| "subthread-open-target".to_string())
                .child(
                    DropdownMenu::new("subthread-open-target", current.label(), menu)
                        .settings_select(),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, subthread_open_target),
            cx,
        )
    }
}
