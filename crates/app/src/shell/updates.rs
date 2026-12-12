//! The shell's part in updates (`design/updates/`): the title bar's Update opens its dialog
//! here, a failed hand-off asks in the shell's confirm dialog, and the notice after restarting
//! draws over the window.

use gpui::{Context, Entity, Subscription, Window};

use super::Shell;
use crate::updates::{UpdateButton, UpdateButtonEvent, Updates, UpdatesEvent};

impl Shell {
    pub(super) fn follow_updates(
        update_button: &Entity<UpdateButton>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let updates = Updates::global(cx);
        vec![
            cx.subscribe_in(
                update_button,
                window,
                |this, _, event, window, cx| match event {
                    UpdateButtonEvent::OpenDialog => this.open_update_dialog(window, cx),
                },
            ),
            cx.subscribe_in(&updates, window, |this, _, event, window, cx| match event {
                UpdatesEvent::HandOffFailed(request) => {
                    this.open_confirm_dialog(request.clone(), window, cx)
                }
            }),
            // The notice after restarting.
            cx.observe(&updates, |_, _, cx| cx.notify()),
        ]
    }
}
