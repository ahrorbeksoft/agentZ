//! Threads and panes that need the user: the count waiting in the title bar, and the sound and
//! system notification when one starts waiting while its window isn't looked at, as herdr's
//! attention states do.

use gpui::{App, Context, SystemNotification, Window};
use ui::prelude::*;

use super::{MainView, Shell};
use crate::app_settings::AppSettingsStore;
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::sidebar::AWAITING_INPUT_COLOR;
use crate::spaces_view::PaneKey;
use crate::{sound, spaces_view};

impl Shell {
    /// The Threads view's threads waiting on the user, and the most urgent of their states.
    pub(super) fn waiting_threads(&self, cx: &App) -> (usize, Option<ThreadStatus>) {
        let machines = self.machines.read(cx);
        let statuses: Vec<ThreadStatus> = machines
            .active_threads(cx)
            .into_iter()
            .filter_map(|(machine, thread)| {
                machines
                    .projects(machine, cx)?
                    .read(cx)
                    .thread_status(thread.id)
            })
            .filter(|status| {
                matches!(
                    status,
                    ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput
                )
            })
            .collect();
        let most_urgent = if statuses.contains(&ThreadStatus::PendingApproval) {
            Some(ThreadStatus::PendingApproval)
        } else {
            statuses.first().copied()
        };
        (statuses.len(), most_urgent)
    }

    /// The thread's sound, as the settings say, and a system notification while agentZ isn't
    /// focused, as t3code notifies.
    pub(super) fn notify_attention(
        &self,
        thread_id: ThreadKey,
        status: ThreadStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        sound::play_for_status(
            status,
            self.is_thread_visible(thread_id, window, cx),
            window.is_window_active(),
            cx,
        );
        // Its turn is over but not its work: the soft sound says so, and the notification
        // waits for its end.
        if status == ThreadStatus::Waiting || !should_notify(status, window, cx) {
            return;
        }
        let machines = self.machines.read(cx);
        let Some(store) = machines.projects(thread_id.machine, cx) else {
            return;
        };
        let store = store.read(cx);
        let Some(thread) = store.thread(thread_id.thread) else {
            return;
        };
        let caption = match status {
            ThreadStatus::PendingApproval => "Waiting for tool confirmation",
            ThreadStatus::AwaitingInput => "Waiting for your input",
            ThreadStatus::Failed(failure) => failure.words(),
            ThreadStatus::Working | ThreadStatus::Waiting | ThreadStatus::Completed => "Finished",
        };
        let project = store
            .thread_project(thread.id)
            .and_then(|project| store.project(project));
        let mut body = match project {
            Some(project) => format!(
                "{} · {caption}",
                machines.project_label(thread_id.machine, project, cx)
            ),
            None => caption.to_string(),
        };
        if thread_id.machine != MachineId::Local {
            body = format!("{} · {body}", machines.label(thread_id.machine, cx));
        }
        cx.show_system_notification(SystemNotification {
            tag: notification_tag(thread_id),
            title: thread.title.clone().into(),
            body: body.into(),
            actions: Vec::new(),
        });
        window.request_attention();
    }

    /// A Workspaces pane's agent CLI finished or got blocked: herdr's sound and toast, as a
    /// thread's.
    pub(super) fn notify_pane_attention(
        &self,
        key: PaneKey,
        status: ThreadStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_visible = window.is_window_active()
            && !self.has_sheet()
            && self.view(cx) == MainView::Workspaces
            && self.spaces_view.read(cx).shows_pane(key, cx);
        sound::play_for_status(status, is_visible, window.is_window_active(), cx);
        if !should_notify(status, window, cx) {
            return;
        }
        let machines = self.machines.read(cx);
        let Some(client) = machines.client(key.machine, cx) else {
            return;
        };
        let client = client.read(cx);
        let Some((space, tab, pane)) = client.spaces().pane(key.pane) else {
            return;
        };
        let Some(agent) = &pane.agent else {
            return;
        };
        let tab_index = space
            .tabs
            .iter()
            .position(|candidate| candidate.id == tab.id)
            .unwrap_or_default();
        let caption = match status {
            ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput => "Needs attention",
            ThreadStatus::Failed(failure) => failure.words(),
            ThreadStatus::Working | ThreadStatus::Waiting | ThreadStatus::Completed => "Finished",
        };
        let mut body = format!(
            "{} › {} · {caption}",
            space.label(),
            spaces_view::tab_label(tab, tab_index)
        );
        if key.machine != MachineId::Local {
            body = format!("{} · {body}", machines.label(key.machine, cx));
        }
        cx.show_system_notification(SystemNotification {
            tag: key.notification_tag(),
            title: agent.name.clone().into(),
            body: body.into(),
            actions: Vec::new(),
        });
        window.request_attention();
    }
}

/// A count in the most urgent waiting state's color, for the view switch.
pub(super) fn render_waiting_badge(count: usize, status: ThreadStatus, cx: &App) -> Div {
    let color = match status {
        ThreadStatus::PendingApproval => cx.theme().status().warning,
        _ => AWAITING_INPUT_COLOR.color(cx),
    };
    div()
        .min_w(px(16.))
        .h(px(16.))
        .px_1()
        .rounded_full()
        .bg(color)
        .flex()
        .items_center()
        .justify_center()
        .child(
            Label::new(count.to_string())
                .size(LabelSize::XSmall)
                .line_height_style(LineHeightStyle::UiLabel)
                .weight(gpui::FontWeight::BOLD)
                .color(Color::Custom(cx.theme().colors().editor_background)),
        )
}

/// Whether an agent's news gets a macOS notification: only while another app is in front, so
/// the sidebar and the sound tell the user otherwise, and only for one that needs the user
/// while Only when a thread needs you is on.
fn should_notify(status: ThreadStatus, window: &Window, cx: &App) -> bool {
    let settings = AppSettingsStore::global(cx).read(cx).settings();
    let needs_user = matches!(
        status,
        ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput
    );
    !window.is_window_active()
        && settings.notify_when_unfocused
        && (needs_user || !settings.notify_only_when_needed)
}

pub(super) fn notification_tag(thread: ThreadKey) -> SharedString {
    format!("thread-{}-{}", thread.machine.slug(), thread.thread.0).into()
}

/// The thread a notification is about, from its tag.
pub(super) fn thread_from_notification_tag(tag: &str) -> Option<ThreadKey> {
    let (machine, thread) = tag.strip_prefix("thread-")?.rsplit_once('-')?;
    Some(ThreadKey {
        machine: MachineId::from_slug(machine)?,
        thread: projects::ThreadId(thread.parse().ok()?),
    })
}
