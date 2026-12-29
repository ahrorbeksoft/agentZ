//! A thread's state in words, with its icon and its color: the one place that says how each
//! reads and looks, for every view that shows it (`status_marks.rs` draws them).

use projects::Thread;
use ui::prelude::*;

use super::ThreadStatus;

impl ThreadStatus {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::PendingApproval => "Pending approval",
            Self::AwaitingInput => "Awaiting input",
            Self::Failed(failure) => failure.words(),
            Self::Working => "Working",
            Self::Moving => "Moving",
            Self::Waiting => "Waiting",
            Self::Completed => "Completed",
        }
    }

    pub(crate) fn icon(self) -> IconName {
        match self {
            Self::PendingApproval => IconName::StatusPendingApproval,
            Self::AwaitingInput => IconName::StatusAwaitingInput,
            Self::Failed(_) => IconName::StatusFailed,
            Self::Working | Self::Moving => IconName::StatusWorking,
            Self::Waiting => IconName::StatusWaiting,
            Self::Completed => IconName::StatusCompleted,
        }
    }

    /// t3code's status colors (`SidebarThreadRow`'s `runStatus`): Working in the info color,
    /// Waiting muted, Approval warning, and Done in the success color, which shows only while
    /// the turn hasn't been seen. A failed turn is the error color's
    /// (`design/small-and-wide`, topic 36 D).
    pub(crate) fn color(self) -> Color {
        match self {
            Self::PendingApproval => Color::Warning,
            // Purple, apart from the other statuses' colors. Every bundled theme's fourth
            // player color is one, and `Color::Player` skips the first (the local user's).
            Self::AwaitingInput => Color::Player(2),
            Self::Failed(_) => Color::Error,
            Self::Working | Self::Moving => Color::Info,
            Self::Waiting => Color::Muted,
            Self::Completed => Color::Success,
        }
    }

    /// How a thread's finished turn shows until the user has seen it. One that ended on an
    /// action its agent blocked by itself needs them, as t3code has it.
    pub(super) fn finished(thread: &Thread) -> Self {
        if thread.stopped_at_block {
            Self::AwaitingInput
        } else {
            Self::Completed
        }
    }

    /// Whether the thread stands still until the user does something: an approval, an answer,
    /// or the Retry of a failed turn.
    pub(crate) fn needs_user(self) -> bool {
        match self {
            Self::PendingApproval | Self::AwaitingInput | Self::Failed(_) => true,
            Self::Working | Self::Moving | Self::Waiting | Self::Completed => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use projects::TurnFailure;

    use super::*;
    use crate::project_store::tests::Demo;

    /// A failed turn says what went wrong until the next one starts, and asks for attention
    /// once: not again as work it left in the background ends.
    #[gpui::test]
    fn a_failed_thread_says_what_went_wrong(cx: &mut TestAppContext) {
        let mut demo = Demo::new(cx);
        let thread = demo
            .server
            .add_thread(demo.project, "Thread", None)
            .expect("thread");
        demo.show(thread, cx);

        demo.server.set_thread_working(thread, true);
        demo.show(thread, cx);
        demo.server.set_thread_waiting(thread, true);
        demo.server.set_thread_working(thread, false);
        demo.server
            .set_thread_failure(thread, Some(TurnFailure::ConnectionLost));
        let failed = ThreadStatus::Failed(TurnFailure::ConnectionLost);
        assert_eq!(demo.show(thread, cx), Some(failed));
        assert_eq!(failed.label(), "Connection lost");
        demo.server.set_thread_waiting(thread, false);
        assert_eq!(demo.show(thread, cx), Some(failed));
        assert_eq!(demo.attention(), [(thread, failed)]);

        demo.server.set_thread_failure(thread, None);
        demo.server.set_thread_working(thread, true);
        assert_eq!(demo.show(thread, cx), Some(ThreadStatus::Working));
        demo.server.set_thread_working(thread, false);
        assert_eq!(demo.show(thread, cx), Some(ThreadStatus::Completed));
        assert_eq!(
            demo.attention(),
            [(thread, failed), (thread, ThreadStatus::Completed)]
        );

        // A turn that ended on an action its agent blocked by itself needs the user until
        // they've seen it, in place of saying it finished.
        demo.server.set_thread_working(thread, true);
        demo.show(thread, cx);
        demo.server.set_thread_working(thread, false);
        demo.server.set_thread_stopped_at_block(thread, true);
        assert_eq!(demo.show(thread, cx), Some(ThreadStatus::AwaitingInput));
        assert_eq!(
            demo.attention().last(),
            Some(&(thread, ThreadStatus::AwaitingInput))
        );
        demo.store.update(cx, |project_store, cx| {
            project_store.mark_viewed(thread, cx);
            assert_eq!(project_store.thread_status(thread), None);
        });

        // Over a command it left running, whose end isn't news then.
        demo.server.set_thread_working(thread, true);
        demo.server.set_thread_stopped_at_block(thread, false);
        demo.show(thread, cx);
        demo.forget_attention();
        demo.server.set_thread_waiting(thread, true);
        demo.server.set_thread_working(thread, false);
        demo.server.set_thread_stopped_at_block(thread, true);
        assert_eq!(demo.show(thread, cx), Some(ThreadStatus::AwaitingInput));
        demo.store.update(cx, |project_store, cx| {
            project_store.mark_viewed(thread, cx);
            assert_eq!(
                project_store.thread_status(thread),
                Some(ThreadStatus::Waiting)
            );
        });
        demo.server.set_thread_waiting(thread, false);
        assert_eq!(demo.show(thread, cx), None);
        assert_eq!(demo.attention(), [(thread, ThreadStatus::AwaitingInput)]);
    }
}
