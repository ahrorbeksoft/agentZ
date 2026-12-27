//! How a subthread stands, wherever it shows (`design/small-and-wide`, topic 11 A;
//! `design/december-26`, topic 13 A): one mark for the conversation, the agent panel's list and
//! its tabs, the agent's logo with a dot at its corner while it works, and a small sign there
//! when it needs the user or has ended (`status_marks.rs`). An agent's own subagents have the
//! same mark (topic 40 A of the first).

use std::time::Duration;

use gpui::{App, Hsla};
use projects::TaskEnd;
use ui::prelude::*;

use crate::machines::{Machines, ThreadKey};
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::sidebar::status_color;
use crate::status_marks::CornerMark;
use crate::subthread_rows::subthread_ran;

/// How a subthread stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubthreadState {
    Working,
    /// It asks to be allowed a step.
    PendingApproval,
    /// It asks a question, or for a secret.
    AwaitingInput,
    Done,
    Failed,
    Stopped,
}

impl SubthreadState {
    /// How the thread stands, or `None` when it isn't a subthread.
    pub(crate) fn of(store: &ProjectStore, thread: &projects::Thread) -> Option<Self> {
        let task = thread.task.as_ref()?;
        if store.is_thread_blocked(thread.id) {
            return Some(Self::PendingApproval);
        }
        if store.is_thread_awaiting_input(thread.id) || store.is_thread_asking_for_secret(thread.id)
        {
            return Some(Self::AwaitingInput);
        }
        Some(match task.outcome.as_ref().map(|outcome| outcome.end) {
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
            Self::Working => "Working",
            Self::PendingApproval | Self::AwaitingInput => "Needs you",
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
            Self::Working => status_color(ThreadStatus::Working),
            Self::PendingApproval => status_color(ThreadStatus::PendingApproval),
            Self::AwaitingInput => status_color(ThreadStatus::AwaitingInput),
            Self::Done => status_color(ThreadStatus::Completed),
            Self::Failed => Color::Error,
            Self::Stopped => Color::Placeholder,
        }
    }

    pub(crate) fn has_ended(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Stopped)
    }

    /// Whether it hasn't ended.
    pub(crate) fn is_live(self) -> bool {
        !self.has_ended()
    }

    /// Whether it stands still until the user answers it.
    pub(crate) fn needs_user(self) -> bool {
        matches!(self, Self::PendingApproval | Self::AwaitingInput)
    }

    /// What a row says at its end, its `words` or its time: a time says enough while nothing
    /// is wrong.
    pub(crate) fn row_word(self, words: &'static str, time: Option<String>) -> RowWord {
        let stands_out = self.needs_user() || self == Self::Failed;
        match (self, time) {
            (Self::Working | Self::Done, Some(time)) => RowWord {
                text: time.into(),
                color: Color::Placeholder,
                stands_out: false,
            },
            _ => RowWord {
                text: words.into(),
                color: if stands_out {
                    self.color()
                } else {
                    Color::Placeholder
                },
                stands_out,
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

/// How long a subthread has worked, or worked in all. None for an ended one that works again,
/// whose time is its first task's.
pub(crate) fn state_time(state: SubthreadState, thread: &projects::Thread) -> Option<Duration> {
    let ended = thread
        .task
        .as_ref()
        .is_some_and(|task| task.outcome.is_some());
    if ended && !state.has_ended() {
        return None;
    }
    subthread_ran(thread, crate::clock::now())
}

/// The agent's logo with its state's mark at the corner.
#[derive(IntoElement)]
pub(crate) struct SubthreadMark {
    state: SubthreadState,
    logo: Icon,
    mark: CornerMark,
}

impl SubthreadMark {
    pub(crate) fn new(state: SubthreadState, logo: Icon, background: Hsla) -> Self {
        Self {
            state,
            logo,
            mark: CornerMark::of_subthread(state, background),
        }
    }

    /// Its row, a `group`, is drawn over with `hover` while the pointer is on it.
    pub(crate) fn hovered(mut self, group: SharedString, hover: Hsla) -> Self {
        self.mark = self.mark.hovered(group, hover);
        self
    }
}

impl RenderOnce for SubthreadMark {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let state = self.state;
        let logo = self.logo.size(IconSize::Medium);
        div()
            .debug_selector(move || format!("subthread-mark-{state:?}"))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(rems_from_px(22_f32))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        div()
                            .when(state == SubthreadState::Stopped, |logo| logo.opacity(0.5))
                            .child(logo),
                    )
                    .child(self.mark),
            )
    }
}

/// How many of a list's subthreads stand each way, beside its title: "1 needs you · 2 working · 1
/// done". Those none stand in are left out, and needing the user, whatever for, stands out.
pub(crate) fn render_state_counts(states: &[SubthreadState]) -> impl IntoElement {
    let needing = states.iter().filter(|state| state.needs_user()).count();
    let needs_you = if needing == 1 {
        "needs you"
    } else {
        "need you"
    };
    let mut counts = vec![(
        needing,
        "NeedsYou",
        needs_you.to_string(),
        SubthreadState::PendingApproval.color(),
    )];
    counts.extend(
        [
            SubthreadState::Working,
            SubthreadState::Done,
            SubthreadState::Failed,
            SubthreadState::Stopped,
        ]
        .map(|state| {
            let count = states.iter().filter(|other| **other == state).count();
            let word = state.word();
            (count, word, word.to_lowercase(), Color::Placeholder)
        }),
    );
    let mut line = h_flex().flex_none().gap_1();
    let shown = counts.into_iter().filter(|(count, ..)| *count > 0);
    for (place, (count, name, words, color)) in shown.enumerate() {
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
                    .debug_selector(move || format!("subthread-count-{count}-{name}"))
                    .child(
                        Label::new(format!("{count} {words}"))
                            .size(LabelSize::XSmall)
                            .color(color),
                    ),
            );
    }
    line
}
