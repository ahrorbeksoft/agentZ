//! t3code's sidebar emphasis (pingdotgg/t3code#24865, #25251): a row with nothing for the
//! user steps back, its title at 75% of the text in the normal weight, and comes forward
//! under the mouse; a row that needs the user, or is open, keeps its title at full strength
//! in the medium weight.

use gpui::{AnyElement, FontWeight};
use ui::prelude::*;

use crate::machines::ThreadKey;
use crate::project_store::ThreadStatus;

/// How much of the text a receding title keeps (t3code's `text-sidebar-foreground/75`).
const RECEDING_TITLE_OPACITY: f32 = 0.75;

/// t3code's `shouldRecedeThreadListRow`: never the open thread, one waiting on the user
/// (a failed turn does), or one whose machine can't be reached (t3code's connection
/// statuses); always one at work or waiting on background work; a finished one once it's been
/// seen and hasn't woken from a snooze since. `status` is [`ProjectStore::thread_status`], whose Completed is a turn not
/// seen yet.
///
/// [`ProjectStore::thread_status`]: crate::project_store::ProjectStore::thread_status
pub(super) fn should_recede(
    status: Option<ThreadStatus>,
    has_woken: bool,
    is_active: bool,
    is_offline: bool,
) -> bool {
    if is_active || is_offline {
        return false;
    }
    match status {
        Some(
            ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput | ThreadStatus::Failed(_),
        ) => false,
        Some(ThreadStatus::Working | ThreadStatus::Moving | ThreadStatus::Waiting) => true,
        Some(ThreadStatus::Completed) => false,
        None => !has_woken,
    }
}

/// A card's title: receding, the text at 75% in the normal weight, at full strength while
/// the card (`group`) is hovered; otherwise full text in the medium weight.
pub(super) fn render_card_title(
    title: SharedString,
    recedes: bool,
    group: SharedString,
    thread_id: ThreadKey,
) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .debug_selector(move || {
            let tone = if recedes { "receding" } else { "emphasized" };
            format!("thread-title-{tone}-{}", thread_id.thread.0)
        })
        .when(recedes, |this| {
            this.opacity(RECEDING_TITLE_OPACITY)
                .group_hover(group, |this| this.opacity(1.))
        })
        .child(
            Label::new(title)
                .weight(if recedes {
                    FontWeight::NORMAL
                } else {
                    FontWeight::MEDIUM
                })
                .truncate(),
        )
        .into_any_element()
}
