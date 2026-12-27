//! How a thread stands, drawn the same everywhere (`design/december-26`, topics 13 A, 14 B and
//! 16). A status that shows by itself, on a card or beside a name, has an icon of its own, an
//! outline in the status's color. At the corner of an agent's icon, a tab's or a row's, there's
//! room only for a mark: a dot while it works, and a small sign once it needs the user or has
//! ended. Threads and subthreads have the same ones, and none of them moves.

use gpui::{App, Hsla, px, svg};
use ui::prelude::*;

use crate::project_store::ThreadStatus;
use crate::sidebar::status_color;
use crate::subthread_state::SubthreadState;

const PENDING_APPROVAL: &str = "icons/marks/pending_approval.svg";
const AWAITING_INPUT: &str = "icons/marks/awaiting_input.svg";
const DONE: &str = "icons/marks/done.svg";
const FAILED: &str = "icons/marks/failed.svg";

const DOT_SIZE: f32 = 7.;
const SIGN_SIZE: f32 = 11.;
/// How far a mark reaches past the icon's corner.
const DOT_REACH: f32 = 2.;
const SIGN_REACH: f32 = 5.;
/// What's cut out of the icon round a mark, in the color behind them.
const CUT_OUT: f32 = 1.5;

/// A status's icon, where it shows by itself.
pub(crate) fn render_status_icon(status: ThreadStatus) -> Icon {
    let icon = match status {
        ThreadStatus::Working => IconName::StatusWorking,
        ThreadStatus::AwaitingInput => IconName::StatusAwaitingInput,
        ThreadStatus::PendingApproval => IconName::StatusPendingApproval,
        ThreadStatus::Completed => IconName::StatusCompleted,
        ThreadStatus::Failed(_) => IconName::StatusFailed,
        ThreadStatus::Waiting => IconName::StatusWaiting,
    };
    Icon::new(icon)
        .size(IconSize::Small)
        .color(status_color(status))
}

/// The dot of something at work.
pub(crate) fn render_working_dot(cx: &App) -> Div {
    render_dot(status_color(ThreadStatus::Working), cx)
}

fn render_dot(color: Color, cx: &App) -> Div {
    div()
        .flex_none()
        .size(rems_from_px(DOT_SIZE))
        .rounded_full()
        .bg(color.color(cx))
}

/// The mark at the bottom right corner of an icon, for its `relative` parent, as big as the
/// icon.
#[derive(IntoElement)]
pub(crate) struct CornerMark {
    color: Color,
    /// The dot has none.
    sign: Option<&'static str>,
    /// What it's cut out of: the color behind the icon.
    background: Hsla,
    /// The color behind it while the pointer is on its row, by the row's group.
    hovered: Option<(SharedString, Hsla)>,
    selector: Option<SharedString>,
}

impl CornerMark {
    fn new(color: Color, sign: Option<&'static str>, background: Hsla) -> Self {
        Self {
            color,
            sign,
            background,
            hovered: None,
            selector: None,
        }
    }

    /// Something at work.
    pub(crate) fn working(background: Hsla) -> Self {
        Self::of_thread(ThreadStatus::Working, background)
    }

    pub(crate) fn of_thread(status: ThreadStatus, background: Hsla) -> Self {
        let sign = match status {
            // It goes on by itself, so it has the dot, in its own color.
            ThreadStatus::Working | ThreadStatus::Waiting => None,
            ThreadStatus::AwaitingInput => Some(AWAITING_INPUT),
            ThreadStatus::PendingApproval => Some(PENDING_APPROVAL),
            ThreadStatus::Completed => Some(DONE),
            ThreadStatus::Failed(_) => Some(FAILED),
        };
        Self::new(status_color(status), sign, background)
    }

    pub(crate) fn of_subthread(state: SubthreadState, background: Hsla) -> Self {
        let sign = match state {
            SubthreadState::Working => None,
            SubthreadState::PendingApproval => Some(PENDING_APPROVAL),
            SubthreadState::AwaitingInput => Some(AWAITING_INPUT),
            SubthreadState::Done => Some(DONE),
            SubthreadState::Failed => Some(FAILED),
            SubthreadState::Stopped => Some("icons/marks/stopped.svg"),
        };
        Self::new(state.color(), sign, background)
    }

    /// Its row, a `group`, is drawn over with `hover` while the pointer is on it.
    pub(crate) fn hovered(mut self, group: SharedString, hover: Hsla) -> Self {
        self.hovered = Some((group, self.background.blend(hover)));
        self
    }

    /// Names it for tests.
    pub(crate) fn selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.selector = Some(selector.into());
        self
    }
}

impl RenderOnce for CornerMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (size, reach) = match self.sign {
            Some(_) => (SIGN_SIZE, SIGN_REACH),
            None => (DOT_SIZE, DOT_REACH),
        };
        div()
            .when_some(self.selector, |mark, selector| {
                mark.debug_selector(move || selector.to_string())
            })
            .absolute()
            .right(px(-reach - CUT_OUT))
            .bottom(px(-reach - CUT_OUT))
            .size(rems_from_px(size + CUT_OUT * 2.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(self.background)
            .when_some(self.hovered, |mark, (group, background)| {
                mark.group_hover(group, move |style| style.bg(background))
            })
            .child(match self.sign {
                None => render_dot(self.color, cx),
                Some(sign) => div()
                    .size(rems_from_px(size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(self.color.color(cx))
                    .child(
                        svg()
                            .path(sign)
                            .size(rems_from_px(7_f32))
                            .flex_none()
                            // Dark on a dark theme's light colors, light on a light theme's
                            // dark ones.
                            .text_color(cx.theme().colors().editor_background.alpha(1.)),
                    ),
            })
    }
}
