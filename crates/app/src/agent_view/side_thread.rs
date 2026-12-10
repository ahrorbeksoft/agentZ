//! A subthread or subchat beside its parent (t3code's side thread pane, `SideThreadPane` and
//! `openSideThread`; `design/composer-subthreads`, topic 6 C): a click opens it where Settings ›
//! Subthreads › Where they open says, ⌘-click or a middle click in the other place. In the side
//! panel it takes the thread panel's place: its agent's logo, title and time, Open Full Screen
//! and ×, then its conversation and its own composer, while the parent goes on beside it.

use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, Context, Entity, Focusable as _, Pixels, Subscription, Window};
use projects::ThreadId;
use ui::{Tooltip, prelude::*};

use crate::app_settings::SubthreadOpenTarget;
use crate::machines::ThreadKey;
use crate::subthread_rows::{
    has_failed, is_running, open_target, render_agent_avatar, subthread_ran, thread_agent_icon,
    working_thread,
};
use crate::thread_entity::AgentThread;
use crate::thread_inspector::compact_elapsed;

use super::{AgentView, AgentViewEvent, TOOLBAR_HEIGHT};

/// The side panel's width, about t3code's right panel's on a laptop's window.
pub(super) const SIDE_THREAD_WIDTH: Pixels = px(400.);
/// The narrowest the parent's conversation gets beside the side panel: narrower, a click opens
/// the subthread in the main view.
const MIN_CONVERSATION_WIDTH: Pixels = px(400.);

/// The subthread or subchat open in the side panel.
pub(super) struct SideThread {
    /// As the parent's machine knows it.
    pub(super) thread_id: ThreadId,
    /// Where it works: on the parent's machine, or the one its task was delegated to.
    key: ThreadKey,
    pub(super) view: Entity<AgentView>,
    _events: Subscription,
}

impl AgentView {
    /// Opens a subthread or subchat of this thread where a click asks
    /// (`subthread_rows::open_target`): beside it, or in the main view. Without room for the
    /// side panel (a pane of the Workspaces view, or a narrow window), it opens in the main
    /// view, as t3code's does without a panel.
    pub(super) fn open_subthread(
        &mut self,
        thread_id: ThreadId,
        other_place: bool,
        cx: &mut Context<Self>,
    ) {
        let target = open_target(other_place, cx);
        if target == SubthreadOpenTarget::SidePanel
            && self.has_room_for_side_thread()
            && self.show_side_thread(thread_id, cx)
        {
            return;
        }
        let key = ThreadKey {
            machine: self.client.read(cx).machine(),
            thread: thread_id,
        };
        self.open_thread(key, cx);
    }

    fn has_room_for_side_thread(&self) -> bool {
        self.inspector.is_some()
            && !self.is_in_pane
            && !self.is_narrower_than(MIN_CONVERSATION_WIDTH + SIDE_THREAD_WIDTH)
    }

    /// Shows the thread in the side panel, unless this machine doesn't know it yet.
    fn show_side_thread(&mut self, thread_id: ThreadId, cx: &mut Context<Self>) -> bool {
        if self
            .side_thread
            .as_ref()
            .is_some_and(|side| side.thread_id == thread_id)
        {
            self.focus_side_thread = true;
            cx.notify();
            return true;
        }
        let Some(subthread) = self.store.read(cx).thread(thread_id) else {
            return false;
        };
        self.focus_side_thread = true;
        // A task delegated to another machine works there.
        let (client, working) = working_thread(&self.client, subthread, cx);
        let (title, agent_id) = client
            .read(cx)
            .projects()
            .read(cx)
            .thread(working)
            .map(|thread| {
                (
                    SharedString::from(thread.title.clone()),
                    thread.agent_id.clone().map(AgentId::new),
                )
            })
            .unwrap_or_else(|| {
                (
                    subthread.title.clone().into(),
                    subthread.agent_id.clone().map(AgentId::new),
                )
            });
        let key = ThreadKey {
            machine: client.read(cx).machine(),
            thread: working,
        };
        let agent_thread = AgentThread::shared(&client, working, cx);
        let view = cx.new(|cx| {
            let mut view = AgentView::new(working, agent_thread, title, agent_id, cx);
            // Its own header is the side panel's, and it has no panel of its own.
            view.show_in_pane(cx);
            view
        });
        let host = ThreadKey {
            machine: self.client.read(cx).machine(),
            thread: self.thread_id,
        };
        let events = cx.subscribe(&view, move |this, _, event, cx| {
            this.forward_side_thread_event(host, key, event, cx)
        });
        self.side_thread = Some(SideThread {
            thread_id,
            key,
            view,
            _events: events,
        });
        cx.notify();
        true
    }

    /// What the side panel's view asks of the shell, which knows it only through this view.
    fn forward_side_thread_event(
        &mut self,
        host: ThreadKey,
        key: ThreadKey,
        event: &AgentViewEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            AgentViewEvent::OpenThread(other) => {
                let other = ThreadKey {
                    machine: key.machine,
                    thread: *other,
                };
                // Its parent is here already: going back to it closes the panel.
                if other == host {
                    self.close_side_thread(cx);
                } else {
                    self.open_thread(other, cx);
                }
            }
            AgentViewEvent::OpenThreadOn(other) if *other == host => self.close_side_thread(cx),
            AgentViewEvent::OpenThreadOn(other) => cx.emit(AgentViewEvent::OpenThreadOn(*other)),
            AgentViewEvent::OpenDiffFile(path) => cx.emit(AgentViewEvent::OpenDiffFileOf {
                thread: key,
                path: path.clone(),
            }),
            AgentViewEvent::OpenDiffFileOf { thread, path } => {
                cx.emit(AgentViewEvent::OpenDiffFileOf {
                    thread: *thread,
                    path: path.clone(),
                })
            }
            AgentViewEvent::Confirm(request) => cx.emit(AgentViewEvent::Confirm(request.clone())),
            AgentViewEvent::OpenAgentSettings => cx.emit(AgentViewEvent::OpenAgentSettings),
            AgentViewEvent::OpenAgentAccounts { agent_id } => {
                cx.emit(AgentViewEvent::OpenAgentAccounts {
                    agent_id: agent_id.clone(),
                })
            }
            AgentViewEvent::OpenAgentModels { agent_id } => {
                cx.emit(AgentViewEvent::OpenAgentModels {
                    agent_id: agent_id.clone(),
                })
            }
            // A subthread or subchat is never archived, has no header to start threads from,
            // no new thread screen to replace and no panel.
            AgentViewEvent::Unarchive
            | AgentViewEvent::NewThreadInProject(_)
            | AgentViewEvent::Replaced { .. }
            | AgentViewEvent::OpenChangesAgainstBase => {}
        }
    }

    /// The side panel's ×: the thread panel comes back, and focus goes back to this thread.
    pub(super) fn close_side_thread(&mut self, cx: &mut Context<Self>) {
        if self.side_thread.take().is_some() {
            self.focus_side_thread = false;
            self.refocus_after_side_thread = true;
            cx.notify();
        }
    }

    /// The side panel's thread is gone (deleted, or no longer this thread's).
    pub(super) fn sync_side_thread(&mut self, cx: &mut Context<Self>) {
        let Some(side) = &self.side_thread else {
            return;
        };
        if self.store.read(cx).thread(side.thread_id).is_none() {
            self.close_side_thread(cx);
        }
    }

    /// Moves focus into the side panel once it opened, or back here once it closed: the
    /// focused element must stay under the shell for its actions to reach it.
    pub(super) fn sync_side_thread_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.focus_side_thread)
            && let Some(side) = &self.side_thread
        {
            window.focus(&side.view.focus_handle(cx), cx);
        }
        if std::mem::take(&mut self.refocus_after_side_thread) {
            window.focus(&gpui::Focusable::focus_handle(self, cx), cx);
        }
    }

    /// The side panel: t3code's pane header (the agent's logo with its dot while it runs, the
    /// title, its time or state, Open Full Screen and ×) over the thread's own view.
    pub(super) fn render_side_thread(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let side = self.side_thread.as_ref()?;
        let colors = cx.theme().colors();
        let store = side.view.read(cx).store.clone();
        let store = store.read(cx);
        let thread = store.thread(side.key.thread);
        let title: SharedString = thread
            .map(|thread| thread.title.clone().into())
            .unwrap_or_else(|| side.view.read(cx).title.clone());
        let task = thread.and_then(|thread| thread.task.as_ref());
        let running = task.is_some_and(is_running);
        let icon = match thread {
            Some(thread) if thread.is_subchat() => Icon::new(IconName::MessagesSquare),
            Some(thread) => thread_agent_icon(thread, cx),
            None => Icon::new(IconName::Bot),
        };
        // "6m" while it works, "Done · 4m" once it ended, as the tree's rows.
        let time = thread.zip(task).and_then(|(thread, task)| {
            if task.is_queued() {
                return Some(("Queued".to_string(), Color::Muted));
            }
            let ran = compact_elapsed(subthread_ran(thread, SystemTime::now())?.as_secs());
            Some(match task.outcome.as_ref() {
                None => (ran, Color::Muted),
                Some(_) if has_failed(task) => (format!("Failed · {ran}"), Color::Error),
                Some(_) => (format!("Done · {ran}"), Color::Muted),
            })
        });
        let thread_id = side.thread_id;
        let header = h_flex()
            .debug_selector(|| "side-thread-header".into())
            .h(TOOLBAR_HEIGHT)
            .flex_none()
            .pl_2p5()
            .pr_1()
            .gap_2()
            .border_b_1()
            .border_color(colors.border)
            .child(render_agent_avatar(icon, running, IconSize::Small, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(title).size(LabelSize::Small).truncate()),
            )
            .children(time.map(|(time, color)| {
                let selector = format!("side-thread-time-{time}");
                div()
                    .debug_selector(move || selector)
                    .flex_none()
                    .child(Label::new(time).size(LabelSize::XSmall).color(color))
            }))
            .child(
                div()
                    .debug_selector(|| "side-thread-full-screen".into())
                    .child(
                        IconButton::new("side-thread-full-screen", IconName::Maximize)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Open Full Screen"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let key = ThreadKey {
                                    machine: this.client.read(cx).machine(),
                                    thread: thread_id,
                                };
                                this.side_thread = None;
                                this.open_thread(key, cx);
                            })),
                    ),
            )
            .child(
                div().debug_selector(|| "side-thread-close".into()).child(
                    IconButton::new("side-thread-close", IconName::Close)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::text("Close"))
                        .on_click(cx.listener(|this, _, _, cx| this.close_side_thread(cx))),
                ),
            );
        Some(
            v_flex()
                .debug_selector(|| "side-thread".into())
                .w(SIDE_THREAD_WIDTH)
                .flex_none()
                .h_full()
                .border_l_1()
                .border_color(colors.border)
                .bg(colors.editor_background)
                .child(header)
                .child(div().flex_1().min_h_0().w_full().child(side.view.clone()))
                .into_any_element(),
        )
    }
}
