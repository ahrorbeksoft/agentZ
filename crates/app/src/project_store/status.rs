//! A thread's state in words, with its icon and its color: the one place that says how each
//! reads and looks, for every view that shows it (`status_marks.rs` draws them).

use projects::Thread;
use ui::prelude::*;

use super::ThreadStatus;

impl ThreadStatus {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::PendingApproval => "Pending Approval",
            Self::AwaitingInput => "Awaiting Input",
            Self::Failed(failure) => failure.words(),
            Self::Working => "Working",
            Self::Waiting => "Waiting",
            Self::Completed => "Completed",
        }
    }

    pub(crate) fn icon(self) -> IconName {
        match self {
            Self::PendingApproval => IconName::StatusPendingApproval,
            Self::AwaitingInput => IconName::StatusAwaitingInput,
            Self::Failed(_) => IconName::StatusFailed,
            Self::Working => IconName::StatusWorking,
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
            Self::Working => Color::Info,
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
            Self::Working | Self::Waiting | Self::Completed => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use agentz_protocol::spaces::SpacesSnapshot;
    use gpui::TestAppContext;
    use projects::TurnFailure;

    use super::*;
    use crate::machines::MachineId;
    use crate::project_store::ProjectStoreEvent;
    use crate::server_client::ServerClient;

    /// A failed turn says what went wrong until the next one starts, and asks for attention
    /// once: not again as work it left in the background ends.
    #[gpui::test]
    fn a_failed_thread_says_what_went_wrong(cx: &mut TestAppContext) {
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            ServerClient::new_for_test(
                MachineId::Local,
                "This Mac".into(),
                SpacesSnapshot::default(),
                cx,
            )
        });
        let project_store = client.read_with(cx, |client, _| client.projects().clone());
        let attention = Rc::new(RefCell::new(Vec::new()));
        cx.update(|cx| {
            let attention = attention.clone();
            cx.subscribe(&project_store, move |_, event: &ProjectStoreEvent, _| {
                if let ProjectStoreEvent::NeedsAttention(_, status) = event {
                    attention.borrow_mut().push(*status);
                }
            })
            .detach();
        });
        let dir = tempfile::tempdir().expect("temp dir");
        let mut store = projects::ProjectStore::load(None).expect("loads");
        let project = store.add_project(dir.path().to_path_buf());
        let thread = store.add_thread(project, "Thread", None).expect("thread");
        let show = |store: &projects::ProjectStore, cx: &mut TestAppContext| {
            project_store.update(cx, |project_store, cx| {
                project_store.set_snapshot(store.snapshot(), cx);
                project_store.thread_status(thread)
            })
        };
        show(&store, cx);

        store.set_thread_working(thread, true);
        show(&store, cx);
        store.set_thread_waiting(thread, true);
        store.set_thread_working(thread, false);
        store.set_thread_failure(thread, Some(TurnFailure::ConnectionLost));
        let failed = ThreadStatus::Failed(TurnFailure::ConnectionLost);
        assert_eq!(show(&store, cx), Some(failed));
        assert_eq!(failed.label(), "Connection lost");
        store.set_thread_waiting(thread, false);
        assert_eq!(show(&store, cx), Some(failed));
        assert_eq!(*attention.borrow(), [failed]);

        store.set_thread_failure(thread, None);
        store.set_thread_working(thread, true);
        assert_eq!(show(&store, cx), Some(ThreadStatus::Working));
        store.set_thread_working(thread, false);
        assert_eq!(show(&store, cx), Some(ThreadStatus::Completed));
        assert_eq!(*attention.borrow(), [failed, ThreadStatus::Completed]);

        // A turn that ended on an action its agent blocked by itself needs the user until
        // they've seen it, in place of saying it finished.
        store.set_thread_working(thread, true);
        show(&store, cx);
        store.set_thread_working(thread, false);
        store.set_thread_stopped_at_block(thread, true);
        assert_eq!(show(&store, cx), Some(ThreadStatus::AwaitingInput));
        assert_eq!(
            attention.borrow().last(),
            Some(&ThreadStatus::AwaitingInput)
        );
        project_store.update(cx, |project_store, cx| {
            project_store.mark_viewed(thread, cx);
            assert_eq!(project_store.thread_status(thread), None);
        });

        // Over a command it left running, whose end isn't news then.
        store.set_thread_working(thread, true);
        store.set_thread_stopped_at_block(thread, false);
        show(&store, cx);
        attention.borrow_mut().clear();
        store.set_thread_waiting(thread, true);
        store.set_thread_working(thread, false);
        store.set_thread_stopped_at_block(thread, true);
        assert_eq!(show(&store, cx), Some(ThreadStatus::AwaitingInput));
        project_store.update(cx, |project_store, cx| {
            project_store.mark_viewed(thread, cx);
            assert_eq!(
                project_store.thread_status(thread),
                Some(ThreadStatus::Waiting)
            );
        });
        store.set_thread_waiting(thread, false);
        assert_eq!(show(&store, cx), None);
        assert_eq!(*attention.borrow(), [ThreadStatus::AwaitingInput]);
    }
}
