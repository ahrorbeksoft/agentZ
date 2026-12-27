//! The thread's place among its subthreads and subagents: keeping their cards, summaries
//! and blocked states in step with the store, the lineage crumbs, and stopping them. Apart from the
//! conversation's rows, which only draw what this keeps.

use std::collections::HashSet;
use std::ops::Range;
use std::time::SystemTime;

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{ConnectionStatus, Entry};
use agentz_protocol::{CAPABILITY_THREAD_DIFF, Request};
use gpui::{AnyElement, App, Context, Entity};
use projects::ThreadId;
use ui::prelude::*;
use util::ResultExt as _;

use crate::confirm_dialog::ConfirmRequest;
use crate::layout_mode::LayoutMode;
use crate::machines::{Machines, ThreadKey};
use crate::panel_layouts::PanelLayouts;
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::server_client::ServerClient;
use crate::subthread_state::SubthreadState;
use crate::thread_entity::AgentThread;

use super::header::render_crumb_slash;
use super::thread_panel::load_change_stat;
use super::{AgentView, AgentViewEvent, MarkdownKey, summary_part};

impl AgentView {
    /// Follows the subthreads at work with a line in a card, the agent's own subagents among
    /// them, as Zed's subagent cards follow their threads: the line says what they do now.
    pub(super) fn sync_subagent_threads(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let shown: HashSet<ThreadId> = self
            .delegated_subthreads
            .values()
            .flatten()
            .copied()
            .filter(|thread_id| {
                store
                    .thread(*thread_id)
                    .and_then(|thread| SubthreadState::of(store, thread))
                    .is_some_and(SubthreadState::is_live)
            })
            .collect();
        self.subagent_threads
            .retain(|thread_id, _| shown.contains(thread_id));
        for thread_id in shown {
            if self.subagent_threads.contains_key(&thread_id) {
                continue;
            }
            // A task delegated to another machine works there.
            let (client, working_thread) = match self.store.read(cx).thread(thread_id) {
                Some(subthread) => self.working_thread(subthread, cx),
                None => (self.client.clone(), thread_id),
            };
            let thread = AgentThread::shared(&client, working_thread, cx);
            // Its line's height stays, whatever it says.
            let subscription = cx.observe(&thread, |_, _, cx| cx.notify());
            self.subagent_threads
                .insert(thread_id, (thread, subscription));
        }
    }

    /// Follows the subthreads this thread started as they run and end: their cards and result
    /// rows show their state, and their summary once they're done, and the end of the
    /// conversation how many it waits for.
    pub(super) fn sync_delegated_cards(&mut self, cx: &mut Context<Self>) {
        self.sync_delegated_summaries(cx);
        let thread = self.thread.read(cx);
        let rows: Vec<usize> = self
            .delegated_subthreads
            .keys()
            .copied()
            .chain(
                thread
                    .state
                    .announced_tasks
                    .iter()
                    .map(|(notice, _)| *notice),
            )
            .collect();
        for index in rows {
            self.remeasure_entry(index);
        }
        self.remeasure_tail();
        self.sync_subagent_threads(cx);
    }

    /// The summary of each subthread whose end this thread heard of, as markdown, for its
    /// result, by the notice's entry.
    pub(super) fn sync_delegated_summaries(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let thread = self.thread.read(cx);
        let subthreads: Vec<(MarkdownKey, ThreadId)> = thread
            .state
            .announced_tasks
            .iter()
            .flat_map(|(notice, subthreads)| {
                subthreads
                    .iter()
                    .enumerate()
                    .map(move |(position, thread_id)| {
                        ((*notice, summary_part(position)), *thread_id)
                    })
            })
            .collect();
        let summaries: Vec<(MarkdownKey, String)> = subthreads
            .iter()
            .filter_map(|(key, thread_id)| {
                Some((*key, store.task_summary(*thread_id)?.to_string()))
            })
            .collect();
        // The server sends the start of each; the rest is asked for once shown here.
        self.store.update(cx, |store, cx| {
            store.fetch_task_summaries(subthreads.iter().map(|(_, thread_id)| *thread_id), cx)
        });
        for (key, summary) in summaries {
            self.sync_markdown(key, &summary, cx);
        }
    }

    /// The calls starting subthreads made one after another, the agent's own subagents' among
    /// them, whose subthreads share a card, drawn at the first: those around the call at
    /// `index`. What draws nothing between them (a hidden thought, a plan's marker) doesn't
    /// part them.
    pub(super) fn delegation_batch(&self, index: usize, cx: &App) -> Option<Range<usize>> {
        if !self.delegated_subthreads.contains_key(&index) {
            return None;
        }
        let entries = self.thread.read(cx).entries();
        let draws_nothing = |index: usize| match entries.get(index) {
            Some(Entry::Plan) => true,
            Some(Entry::AgentThought(_)) => !self.shows_thoughts,
            _ => false,
        };
        let mut range = index..index + 1;
        for (before, _) in self.delegated_subthreads.range(..index).rev() {
            if !(before + 1..range.start).all(draws_nothing) {
                break;
            }
            range.start = *before;
        }
        for (after, _) in self.delegated_subthreads.range(index + 1..) {
            if !(range.end..*after).all(draws_nothing) {
                break;
            }
            range.end = after + 1;
        }
        Some(range)
    }

    /// Whether this thread works on a task, delegated by a thread here or on another machine.
    pub(super) fn is_subthread(&self, cx: &App) -> bool {
        self.store
            .read(cx)
            .thread(self.thread_id)
            .is_some_and(|thread| thread.task.is_some())
    }

    /// Whether the user can message the thread. A subthread delegated here can, as t3code's
    /// subagents can (`sideThreadComposer`); the agent's own subagents, a task waiting for its
    /// turn and one running on another machine are read-only.
    pub(super) fn takes_messages(&self, cx: &App) -> bool {
        self.store
            .read(cx)
            .thread(self.thread_id)
            .and_then(|thread| thread.task.as_ref())
            .is_none_or(|task| !task.is_agents_own() && !task.is_queued() && task.runs_on.is_none())
    }

    /// The thread that delegated this one, also from another machine.
    pub(super) fn parent(&self, cx: &App) -> Option<ThreadKey> {
        let thread = self.store.read(cx).thread(self.thread_id)?;
        if let Some(parent) = thread.parent() {
            return Some(ThreadKey {
                machine: self.client.read(cx).machine(),
                thread: parent,
            });
        }
        let parent = thread.remote_parent()?;
        Machines::global(cx).read(cx).remote_thread(&parent, cx)
    }

    /// Shows a thread on this view's machine or another.
    pub(super) fn open_thread(&self, key: ThreadKey, cx: &mut Context<Self>) {
        if key.machine == self.client.read(cx).machine() {
            cx.emit(AgentViewEvent::OpenThread(key.thread));
        } else {
            cx.emit(AgentViewEvent::OpenThreadOn(key));
        }
    }

    /// The client of the machine a subthread's task was delegated to and its thread there, or
    /// this view's client and the subthread itself.
    pub(super) fn working_thread(
        &self,
        subthread: &projects::Thread,
        cx: &App,
    ) -> (Entity<ServerClient>, ThreadId) {
        crate::subthread_rows::working_thread(&self.client, subthread, cx)
    }

    /// Asks what each subthread changed after each of its turns, for its card.
    pub(super) fn load_subthread_changes(&mut self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let store = store.read(cx);
        // The agent's own subagents change files in its thread, which counts them.
        let subthreads: Vec<(ThreadId, Option<SystemTime>)> = store
            .subthreads(self.thread_id)
            .into_iter()
            .filter(|thread| {
                thread
                    .task
                    .as_ref()
                    .is_some_and(|task| !task.is_agents_own())
            })
            .map(|thread| (thread.id, thread.completed_at))
            .collect();
        for (thread_id, completed_at) in subthreads {
            if self.subthread_changes_asked_for.get(&thread_id) == Some(&completed_at) {
                continue;
            }
            let Some(subthread) = store.thread(thread_id) else {
                continue;
            };
            // A task delegated to another machine changes files there.
            let (client, working_thread) = self.working_thread(subthread, cx);
            let client = client.read(cx);
            if !client.has_capability(CAPABILITY_THREAD_DIFF) {
                continue;
            }
            self.subthread_changes_asked_for
                .insert(thread_id, completed_at);
            let request = load_change_stat(client, working_thread);
            let load = cx.spawn(async move |this, cx| {
                let Some(changes) = request.await else {
                    return;
                };
                this.update(cx, |this, cx| {
                    if this.subthread_changes.get(&thread_id) != Some(&changes) {
                        this.subthread_changes.insert(thread_id, changes);
                        cx.notify();
                    }
                })
                .ok();
            });
            self._subthread_change_loads.insert(thread_id, load);
        }
    }

    /// Stop, from the composer, its key or the command palette: with subthreads running or
    /// queued it asks first, whether they stop too, ticked to start with
    /// (`design/planned-ui`, topic 6 A); otherwise the turn stops at once.
    pub(super) fn stop_turn(&mut self, cx: &mut Context<Self>) {
        let (running, queued) = self.unfinished_subthreads(cx);
        if running + queued == 0 || !self.thread.read(cx).is_working() {
            self.thread.update(cx, |thread, cx| thread.cancel(cx));
            return;
        }
        let title = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .map(|thread| thread.title.clone())
            .unwrap_or_default();
        let thread = self.thread.downgrade();
        let request =
            ConfirmRequest::stop_thread(&title, running, queued, move |with_subthreads, _, cx| {
                thread
                    .update(cx, |thread, cx| {
                        if with_subthreads {
                            thread.cancel_with_subthreads(cx)
                        } else {
                            thread.cancel(cx)
                        }
                    })
                    .log_err();
            });
        cx.emit(AgentViewEvent::Confirm(request));
    }

    /// How many of the subthreads this thread delegated run, and how many wait their turn.
    /// The agent's own subagents stop with its turn.
    fn unfinished_subthreads(&self, cx: &App) -> (usize, usize) {
        let store = self.store.read(cx);
        let tasks: Vec<&projects::Task> = store
            .subthreads(self.thread_id)
            .into_iter()
            .filter_map(|thread| thread.task.as_ref())
            .filter(|task| task.outcome.is_none() && !task.is_agents_own())
            .collect();
        let queued = tasks.iter().filter(|task| task.is_queued()).count();
        (tasks.len() - queued, queued)
    }

    /// Whether this is a subthread whose turn has ended but not its task: it waits for what its
    /// agent left running, a command in the background say, which the composer's Stop stops.
    /// One that waits for its own subthreads isn't: each has its own Stop.
    pub(super) fn waits_in_background(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        if thread.is_working() || *thread.status() != ConnectionStatus::Ready {
            return false;
        }
        let store = self.store.read(cx);
        let is_unfinished = |thread: &projects::Thread| {
            thread
                .task
                .as_ref()
                .is_some_and(|task| task.outcome.is_none() && !task.is_agents_own())
        };
        store
            .thread(self.thread_id)
            .is_some_and(|thread| is_unfinished(thread) && thread.runs_on().is_none())
            && !store
                .subthreads(self.thread_id)
                .into_iter()
                .any(is_unfinished)
    }

    /// Stops a subthread's turn from its row, as its own Stop does.
    pub(super) fn stop_subthread(&self, thread_id: ThreadId, cx: &mut Context<Self>) {
        let Some(subthread) = self.store.read(cx).thread(thread_id) else {
            return;
        };
        let (client, working_thread) = self.working_thread(subthread, cx);
        let request =
            client
                .read(cx)
                .request(Request::Cancel(agentz_protocol::ConnectionId::Thread(
                    working_thread,
                )));
        cx.background_spawn(async move {
            request.await.log_err();
        })
        .detach();
    }

    /// Whether this is one of its parent's agent's own subagents, which take no messages.
    pub(super) fn is_agents_own_subagent(&self, cx: &App) -> bool {
        self.store
            .read(cx)
            .thread(self.thread_id)
            .and_then(|thread| thread.task.as_ref())
            .is_some_and(projects::Task::is_agents_own)
    }

    /// t3code's read-only bar (`ReadOnlyComposerBar` for provider subagents;
    /// `design/composer-subthreads`, topic 10 A), where an agent's own subagent's composer
    /// would be: why it takes no messages, Stop, as the composer has, while it runs and its
    /// agent lets it be stopped, and Open Parent.
    pub(super) fn render_read_only_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.is_agents_own_subagent(cx) {
            return None;
        }
        let parent = self.parent(cx);
        let can_stop = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .and_then(|thread| thread.task.as_ref())
            .is_some_and(projects::Task::can_stop);
        let colors = cx.theme().colors();
        let text = format!(
            "{} runs this subagent itself, so it takes no messages. Message its parent instead.",
            self.agent_name(cx)
        );
        Some(
            h_flex()
                .w_full()
                .px_4()
                .pb_3()
                .justify_center()
                .child(
                    h_flex()
                        .debug_selector(|| "read-only-bar".into())
                        .w_full()
                        .max_w(super::MAX_CONTENT_WIDTH)
                        .min_w_0()
                        .min_h(px(44.))
                        .py_1p5()
                        .pl_3()
                        .pr_1p5()
                        .gap_2()
                        .rounded_xl()
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.panel_background)
                        .child(
                            Icon::new(IconName::Lock)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Label::new(text).size(LabelSize::Small).color(Color::Muted)),
                        )
                        .when(can_stop, |bar| {
                            bar.child(
                                div().debug_selector(|| "read-only-stop".into()).child(
                                    Button::new("read-only-stop", "Stop")
                                        .label_size(LabelSize::Small)
                                        .start_icon(
                                            Icon::new(IconName::Stop)
                                                .size(IconSize::Small)
                                                .color(Color::Error),
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| this.stop_turn(cx))),
                                ),
                            )
                        })
                        .children(parent.map(|parent| {
                            div()
                                .debug_selector(|| "read-only-open-parent".into())
                                .child(
                                    Button::new("read-only-open-parent", "Open Parent")
                                        .label_size(LabelSize::Small)
                                        .start_icon(
                                            Icon::new(IconName::ArrowUpLeft)
                                                .size(IconSize::Small)
                                                .color(Color::Muted),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_thread(parent, cx)
                                        })),
                                )
                        })),
                )
                .into_any_element(),
        )
    }

    /// The thread this one took the place of, in Full Screen: the parent it opened from. A
    /// phone, a workspace pane and a tab have their own ways.
    pub(super) fn full_screen_parent(&self, cx: &App) -> Option<ThreadKey> {
        let is_in_place = !self.is_in_pane
            && !self.is_panel_tab
            && !self.in_mobile_shell
            && PanelLayouts::mode(cx) == LayoutMode::FullScreen;
        self.parent(cx).filter(|_| is_in_place)
    }

    /// Escape in a subthread that took its parent's place goes back there, once there's
    /// nothing else for it to close and no turn to stop.
    pub(super) fn go_back_on_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(parent) = self.full_screen_parent(cx) else {
            return false;
        };
        let is_at_rest = matches!(
            self.store.read(cx).thread_status(self.thread_id),
            None | Some(ThreadStatus::Completed)
        );
        if is_at_rest {
            self.open_thread(parent, cx);
        }
        is_at_rest
    }

    /// Breadcrumb for a subthread or subchat: the parent, which a click (or Ctrl-−) goes back to,
    /// then its own title marked Subthread, Subagent (an agent's own, `design/composer-subthreads`,
    /// topic 10 A) or Subchat.
    pub(super) fn render_lineage_crumbs(
        &self,
        parent: ThreadKey,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let border = cx.theme().colors().border;
        let stored = self.store.read(cx).thread(self.thread_id);
        let kind = match stored.and_then(|thread| thread.task.as_ref()) {
            Some(task) if task.is_agents_own() => "Subagent",
            Some(_) => "Subthread",
            None => "Subchat",
        };
        h_flex()
            .debug_selector(|| "thread-lineage-crumbs".into())
            .w_full()
            .min_w_0()
            .gap_1()
            .child(self.render_parent_crumb(parent, false, cx))
            .child(render_crumb_slash())
            // As far from the "/" as the parent's title is, inside its hover padding.
            .child(
                div()
                    .debug_selector(|| "thread-header-child-title".into())
                    .min_w(px(48.))
                    .px_1()
                    .child(
                        div()
                            .debug_selector(|| "thread-header-child-title-label".into())
                            .min_w_0()
                            .child(
                                Label::new(self.title.clone())
                                    .size(LabelSize::Small)
                                    .truncate(),
                            ),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || format!("thread-header-child-kind-{kind}"))
                    .flex_none()
                    .px_1p5()
                    .rounded_full()
                    .border_1()
                    .border_color(border)
                    .child(Label::new(kind).size(LabelSize::XSmall).color(Color::Muted)),
            )
            .into_any_element()
    }
}

/// How many threads are working with the agent right now, on the account when one is given
/// (`Some(None)` being the External one).
pub(crate) fn working_threads(
    store: &ProjectStore,
    agent_id: &AgentId,
    account: Option<Option<AccountId>>,
) -> usize {
    store
        .threads()
        .iter()
        .filter(|thread| thread.agent_id.as_deref() == Some(agent_id.0.as_str()))
        .filter(|thread| account.is_none_or(|account| thread.account == account))
        .filter(|thread| store.is_thread_working(thread.id))
        .count()
}

/// The sidebar's working dot, after the name of an agent or account working in a thread.
pub(crate) fn render_working_dot(selector: String, cx: &App) -> Div {
    div()
        .debug_selector(move || selector)
        .flex_none()
        .child(crate::sidebar::render_status_dot(ThreadStatus::Working, cx))
}

pub(crate) fn working_tooltip(threads: usize) -> String {
    if threads == 1 {
        "Working in 1 thread".to_string()
    } else {
        format!("Working in {threads} threads")
    }
}
