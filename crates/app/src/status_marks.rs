//! How a thread stands, drawn the same everywhere (`design/december-26`, topics 13 A, 14 B and
//! 16), as `project_store/status.rs` says each status looks. A status that shows by itself, on a
//! card, beside a name or on what in the thread waits or failed, has an icon of its own, an
//! outline in the status's color; so do the steps of a list. At the corner of an agent's icon,
//! a tab's or a row's, there's room only for a mark: a dot while it works, and a small sign once
//! it needs the user or has ended. Threads and subthreads have the same ones, and none of them
//! moves.

use gpui::{App, Hsla, svg};
use projects::TurnFailure;
use ui::prelude::*;

use crate::project_store::ThreadStatus;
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

/// A status's icon, where it shows by itself: on a thread's card, or on what in the thread
/// has that status, a question or a request to allow something (`design/consistency`, topic 1).
pub(crate) fn render_status_icon(status: ThreadStatus) -> Icon {
    Icon::new(status.icon())
        .size(IconSize::Small)
        .color(status.color())
}

/// A subthread's, whose stopped ones have a square: no thread's status is theirs.
pub(crate) fn render_subthread_icon(state: SubthreadState) -> Icon {
    match state.status() {
        Some(status) => render_status_icon(status),
        None => Icon::new(IconName::Stop)
            .size(IconSize::Small)
            .color(Color::Muted),
    }
}

/// The mark of anything that failed: a turn, a login, a download. Beside small text it's
/// `IconSize::XSmall`. The triangle only warns, in amber.
pub(crate) fn render_failed_icon() -> Icon {
    render_status_icon(ThreadStatus::Failed(TurnFailure::Other))
}

/// How a step of a list stands: a plan's, or one of making a worktree or pasture.
#[derive(Clone, Copy)]
pub(crate) enum StepState {
    NotStarted,
    Working,
    Done,
    Failed,
}

/// A step's icon, which says what a thread's does: one at work has the dashed circle of
/// Working, so one not started has a whole one (`design/consistency`, topic 3).
pub(crate) fn render_step_icon(step: StepState) -> Icon {
    match step {
        StepState::NotStarted => Icon::new(IconName::StatusNotStarted)
            .size(IconSize::Small)
            .color(Color::Muted),
        StepState::Working => render_status_icon(ThreadStatus::Working),
        StepState::Done => render_status_icon(ThreadStatus::Completed),
        StepState::Failed => render_failed_icon(),
    }
}

/// The dot of something at work.
pub(crate) fn render_working_dot(cx: &App) -> Div {
    render_dot(ThreadStatus::Working.color(), cx)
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
            ThreadStatus::Working | ThreadStatus::Moving | ThreadStatus::Waiting => None,
            ThreadStatus::AwaitingInput => Some(AWAITING_INPUT),
            ThreadStatus::PendingApproval => Some(PENDING_APPROVAL),
            ThreadStatus::Completed => Some(DONE),
            ThreadStatus::Failed(_) => Some(FAILED),
        };
        Self::new(status.color(), sign, background)
    }

    pub(crate) fn of_subthread(state: SubthreadState, background: Hsla) -> Self {
        match state.status() {
            Some(status) => Self::of_thread(status, background),
            None => Self::new(state.color(), Some("icons/marks/stopped.svg"), background),
        }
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
            .right(rems_from_px(-reach - CUT_OUT))
            .bottom(rems_from_px(-reach - CUT_OUT))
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
