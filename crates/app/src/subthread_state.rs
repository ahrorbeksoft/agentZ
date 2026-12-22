//! How a subthread stands, wherever it shows (`design/small-and-wide`, topic 11 A): one mark for
//! the conversation, the agent panel's list, its tabs and the breadcrumbs. A ring turns round
//! the agent's logo while it works and is dashed while it's queued; when it needs the user or
//! has ended, a small sign sits at the corner, and only needing the user and failing keep a
//! colored ring. An agent's own subagents have the same mark (topic 40 A).

use std::time::Duration;

use gpui::{App, Hsla, TimedTransformation, Transformation, px, svg};
use projects::TaskEnd;
use ui::prelude::*;

use crate::machines::{Machines, ThreadKey};
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::subthread_rows::{subthread_ran, thread_agent_icon};

/// One turn of the ring.
const RING_PERIOD: Duration = Duration::from_millis(1400);
/// The ring moves about 1.5 px a frame at this rate, which reads as smooth, and ten of them
/// present no more often than one.
const RING_MAX_FPS: f32 = 30.;

/// How a subthread stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubthreadState {
    Queued,
    Working,
    NeedsYou,
    Done,
    Failed,
    Stopped,
}

impl SubthreadState {
    /// How the thread stands, or `None` when it isn't a subthread.
    pub(crate) fn of(store: &ProjectStore, thread: &projects::Thread) -> Option<Self> {
        let task = thread.task.as_ref()?;
        if store.is_thread_blocked(thread.id)
            || store.is_thread_awaiting_input(thread.id)
            || store.is_thread_asking_for_secret(thread.id)
        {
            return Some(Self::NeedsYou);
        }
        Some(match task.outcome.as_ref().map(|outcome| outcome.end) {
            None if task.is_queued() => Self::Queued,
            None => Self::Working,
            Some(_) if works_again(store, thread) => Self::Working,
            // Sent more once it was done, its last turn failed.
            Some(TaskEnd::Completed) if thread.failure.is_some() => Self::Failed,
            Some(end) => Self::ended(end),
        })
    }

    /// How the subthread with this key stands, and its words, from the thread where it works:
    /// one delegated to another machine works there.
    pub(crate) fn at_work(
        machines: &Machines,
        key: ThreadKey,
        cx: &App,
    ) -> Option<(Self, &'static str)> {
        let stands = |key: ThreadKey| {
            let store = machines.projects(key.machine, cx)?.read(cx);
            let thread = store.thread(key.thread)?;
            let state = Self::of(store, thread)?;
            Some((state, state.words(thread)))
        };
        stands(machines.working_thread(key, cx)).or_else(|| stands(key))
    }

    /// How a task that ended this way stands.
    pub(crate) fn ended(end: TaskEnd) -> Self {
        match end {
            TaskEnd::Completed => Self::Done,
            TaskEnd::Failed => Self::Failed,
            TaskEnd::Cancelled | TaskEnd::Interrupted => Self::Stopped,
        }
    }

    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Working => "Working",
            Self::NeedsYou => "Needs you",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
        }
    }

    /// Its word where it stands for one subthread: a failed one says what went wrong, as
    /// everywhere else a thread's state shows.
    pub(crate) fn words(self, thread: &projects::Thread) -> &'static str {
        match self {
            Self::Failed => thread.failure_words(),
            state => state.word(),
        }
    }

    pub(crate) fn color(self) -> Color {
        match self {
            Self::Working => Color::Accent,
            Self::NeedsYou => Color::Warning,
            Self::Done => Color::Success,
            Self::Failed => Color::Error,
            Self::Queued | Self::Stopped => Color::Placeholder,
        }
    }

    pub(crate) fn has_ended(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Stopped)
    }

    /// Whether it has started and not ended.
    pub(crate) fn is_live(self) -> bool {
        matches!(self, Self::Working | Self::NeedsYou)
    }

    /// What a row says at its end, its `words` or its time: a time says enough while nothing
    /// is wrong.
    pub(crate) fn row_word(self, words: &'static str, time: Option<String>) -> RowWord {
        match (self, time) {
            (Self::Working | Self::Done, Some(time)) => RowWord {
                text: time.into(),
                color: Color::Placeholder,
                stands_out: false,
            },
            _ => RowWord {
                text: words.into(),
                color: match self {
                    Self::NeedsYou | Self::Failed => self.color(),
                    _ => Color::Placeholder,
                },
                stands_out: matches!(self, Self::NeedsYou | Self::Failed),
            },
        }
    }
}

/// What a row says at its end.
pub(crate) struct RowWord {
    pub(crate) text: SharedString,
    color: Color,
    /// Needing the user, or failing.
    stands_out: bool,
}

impl RowWord {
    pub(crate) fn render(self) -> Label {
        Label::new(self.text)
            .size(LabelSize::Small)
            .color(self.color)
            .when(self.stands_out, |label| {
                label.weight(gpui::FontWeight::MEDIUM)
            })
            .single_line()
    }
}

/// Whether an ended task works again, as the user or its parent messaged it.
fn works_again(store: &ProjectStore, thread: &projects::Thread) -> bool {
    matches!(
        store.thread_status(thread.id),
        Some(ThreadStatus::Working | ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput)
    )
}

/// How long a subthread has worked, or worked in all. None while it's queued, and for an
/// ended one that works again, whose time is its first task's.
pub(crate) fn state_time(state: SubthreadState, thread: &projects::Thread) -> Option<Duration> {
    let ended = thread
        .task
        .as_ref()
        .is_some_and(|task| task.outcome.is_some());
    if state == SubthreadState::Queued || (ended && !state.has_ended()) {
        return None;
    }
    subthread_ran(thread, crate::clock::now())
}

/// The mark: the agent's logo in the state's ring, with its sign at the corner.
#[derive(IntoElement)]
pub(crate) struct SubthreadMark {
    state: SubthreadState,
    logo: Icon,
    /// What the sign is cut out of: the color behind the mark.
    background: Hsla,
    /// The color behind it while the pointer is on its row, by the row's group.
    hovered: Option<(SharedString, Hsla)>,
}

impl SubthreadMark {
    pub(crate) fn new(state: SubthreadState, logo: Icon, background: Hsla) -> Self {
        Self {
            state,
            logo,
            background,
            hovered: None,
        }
    }

    /// The mark of a subthread as it stands now.
    pub(crate) fn of(
        store: &ProjectStore,
        thread: &projects::Thread,
        background: Hsla,
        cx: &App,
    ) -> Option<Self> {
        let state = SubthreadState::of(store, thread)?;
        Some(Self::new(state, thread_agent_icon(thread, cx), background))
    }

    /// Its row, a `group`, is drawn over with `hover` while the pointer is on it.
    pub(crate) fn hovered(mut self, group: SharedString, hover: Hsla) -> Self {
        self.hovered = Some((group, self.background.blend(hover)));
        self
    }
}

impl RenderOnce for SubthreadMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state;
        let color = state.color().color(cx);
        // Zed's icons take their color at paint, so a ring is one sprite and turns without its
        // view drawing again; out of view it isn't painted, and nothing turns.
        let ring = |file: &'static str, color: Hsla| {
            svg()
                .path(file)
                .absolute()
                .inset_0()
                .size_full()
                .text_color(color)
        };
        let still = "icons/subthreads/ring.svg";
        let rings = match state {
            SubthreadState::Queued => {
                vec![ring("icons/subthreads/ring_dashed.svg", color.opacity(0.8))]
            }
            SubthreadState::Working => vec![
                ring(still, color.opacity(0.25)),
                ring("icons/subthreads/ring_arc.svg", color).with_timed_transformation(
                    TimedTransformation::rotation(RING_PERIOD, Transformation::default())
                        .with_max_fps(RING_MAX_FPS),
                ),
            ],
            SubthreadState::NeedsYou | SubthreadState::Failed => vec![ring(still, color)],
            SubthreadState::Done | SubthreadState::Stopped => Vec::new(),
        };
        let sign = match state {
            SubthreadState::Queued | SubthreadState::Working => None,
            SubthreadState::NeedsYou => Some("icons/subthreads/sign_needs_you.svg"),
            SubthreadState::Done => Some("icons/subthreads/sign_done.svg"),
            SubthreadState::Failed => Some("icons/subthreads/sign_failed.svg"),
            SubthreadState::Stopped => Some("icons/subthreads/sign_stopped.svg"),
        };
        let logo_size = if rings.is_empty() { 15_f32 } else { 12_f32 };
        let is_faded = matches!(state, SubthreadState::Queued | SubthreadState::Stopped);
        div()
            .debug_selector(move || format!("subthread-mark-{state:?}"))
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(rems_from_px(22_f32))
            .children(rings)
            .child(
                div()
                    .when(is_faded, |logo| logo.opacity(0.5))
                    .child(self.logo.size(IconSize::Custom(rems_from_px(logo_size)))),
            )
            .children(sign.map(|sign| {
                div()
                    .absolute()
                    .right(px(-3.5))
                    .bottom(px(-3.5))
                    .size(rems_from_px(14_f32))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    // The cut-out round it, in the color behind the mark.
                    .bg(self.background)
                    .when_some(self.hovered, |sign, (group, background)| {
                        sign.group_hover(group, move |style| style.bg(background))
                    })
                    .child(
                        div()
                            .size(rems_from_px(11_f32))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(color)
                            .child(
                                svg()
                                    .path(sign)
                                    .size(rems_from_px(7_f32))
                                    .flex_none()
                                    // Dark on a dark theme's light colors, light on a light
                                    // theme's dark ones.
                                    .text_color(cx.theme().colors().editor_background.alpha(1.)),
                            ),
                    )
            }))
    }
}

/// The state in full with its time, as a breadcrumb's line ends: "Working 1m 4s", "Needs you".
pub(crate) fn render_state_words(
    state: SubthreadState,
    words: &'static str,
    time: Option<String>,
) -> impl IntoElement {
    let color = match state {
        SubthreadState::Queued | SubthreadState::Stopped => Color::Muted,
        _ => state.color(),
    };
    let time = time.filter(|_| {
        !matches!(
            state,
            SubthreadState::NeedsYou | SubthreadState::Failed | SubthreadState::Queued
        )
    });
    h_flex()
        .debug_selector(move || format!("subthread-state-{state:?}"))
        .flex_none()
        .gap_1()
        .child(
            Label::new(words)
                .size(LabelSize::Small)
                .weight(gpui::FontWeight::MEDIUM)
                .color(color)
                .single_line(),
        )
        .children(time.map(|time| {
            Label::new(time)
                .size(LabelSize::Small)
                .color(Color::Placeholder)
                .single_line()
        }))
}

/// How many subthreads stand each way, beside a list's title: "1 needs you · 2 working · 1
/// done". Those none stand in are left out, and needing the user stands out.
pub(crate) fn render_state_counts(counts: &[(usize, SubthreadState)]) -> impl IntoElement {
    let mut line = h_flex().flex_none().gap_1();
    let shown = counts.iter().filter(|(count, _)| *count > 0);
    for (place, (count, state)) in shown.enumerate() {
        let (count, state) = (*count, *state);
        let text = match state {
            SubthreadState::NeedsYou if count > 1 => format!("{count} need you"),
            _ => format!("{count} {}", state.word().to_lowercase()),
        };
        line = line
            .when(place > 0, |line| {
                line.child(
                    Label::new("·")
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder),
                )
            })
            .child(
                div()
                    .debug_selector(move || format!("subthread-count-{count}-{state:?}"))
                    .child(Label::new(text).size(LabelSize::XSmall).color(
                        if state == SubthreadState::NeedsYou {
                            Color::Warning
                        } else {
                            Color::Placeholder
                        },
                    )),
            );
    }
    line
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{TestAppContext, size};

    use super::*;

    struct Rows {
        renders: Rc<Cell<usize>>,
    }

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            let background = cx.theme().colors().editor_background;
            v_flex().children((0..10).map(|_| {
                SubthreadMark::new(
                    SubthreadState::Working,
                    Icon::new(IconName::Terminal),
                    background,
                )
            }))
        }
    }

    /// Ten subthreads at work turn their rings with no render: the window presents its last
    /// frame again.
    #[gpui::test]
    fn ten_rings_turn_without_rendering_their_view_again(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let renders = Rc::new(Cell::new(0));
        cx.open_window(size(px(100.), px(300.)), {
            let renders = renders.clone();
            move |_, _| Rows { renders }
        });
        cx.run_until_parked();
        let before = renders.get();
        for _ in 0..100 {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
        }
        assert_eq!(renders.get(), before, "a ring rendered its view again");
    }
}
