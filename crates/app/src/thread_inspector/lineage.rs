//! The thread's lineage, as t3code's: its parent, its subthreads, active and previous, and its
//! subchats, each a row with a card beside it on hover.

use std::time::{Duration, SystemTime};

use agentz_protocol::agents::AgentId;
use agentz_protocol::{Request, Response};
use gpui::{AnyElement, App, Context, anchored, deferred, px};
use projects::{TaskEnd, ThreadId};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::{LINEAGE_INITIAL_ROWS, LINEAGE_PAGE_ROWS, ThreadInspector, ThreadInspectorEvent, rows};
use crate::agent_icons::agent_icon;
use crate::agent_view::format_elapsed;
use crate::markdown_text::markdown_text;
use crate::project_store::ThreadStatus;
use crate::sidebar::{DETAILS_DELAY, details_card};

impl ThreadInspector {
    /// A subchat (t3code's side chat): a conversation beside this thread, which opens full
    /// screen, as a subthread does. `/btw` gives it its first message, which it sends.
    pub fn new_subchat(&mut self, prompt: Option<String>, cx: &mut Context<Self>) {
        if self.creating_subchat.is_some() {
            return;
        }
        self.subchat_error = None;
        let request = self.client.read(cx).request(Request::ForkSubchat {
            thread_id: self.thread_id,
            prompt,
            draft: None,
        });
        self.creating_subchat = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.creating_subchat = None;
                match result {
                    Ok(Response::ThreadCreated(subchat)) => {
                        cx.emit(ThreadInspectorEvent::OpenThread(subchat))
                    }
                    Ok(response) => {
                        log::error!("unexpected answer to a subchat: {response:?}");
                        this.subchat_error = Some("Couldn't start a subchat".into());
                    }
                    Err(error) => {
                        this.subchat_error =
                            Some(format!("Couldn't start a subchat: {error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    /// t3code's lineage (`ThreadRelationshipsControl`): "Lineage · 1 running" over the parent,
    /// then the subthreads still working, then the finished ones folded under "Previous
    /// agents"; and the subchats in a block of their own, "Chats". Each group shows six
    /// rows, then twelve more a click. Nothing when the thread has none of them. Subchats
    /// start from `/btw` in the composer (`design/thread-panel-2`, topic 6 A).
    fn lineage_rows(&self, cx: &mut Context<Self>) -> LineageRows {
        let project_store = self.store.read(cx);
        let store = project_store;
        let thread = store.thread(self.thread_id);
        let is_subchat = thread.is_some_and(|thread| thread.is_subchat());
        let related: Vec<LineageRow> = thread
            .and_then(|thread| thread.parent())
            .and_then(|parent| store.thread(parent))
            .map(|parent| {
                let state = thread_state(project_store.thread_status(parent.id));
                LineageRow {
                    id: parent.id,
                    kind: LineageKind::Parent { is_subchat },
                    title: parent.title.clone().into(),
                    state,
                    trailing: Some(state.label().into()),
                    card: None,
                    can_stop: false,
                }
            })
            .into_iter()
            .collect();
        let now = SystemTime::now();
        let (mut active, mut previous) = (Vec::new(), Vec::new());
        // Newest first, as t3code orders them.
        for thread in store.subthreads(self.thread_id) {
            let Some(task) = thread.task.as_ref().filter(|task| task.is_listed()) else {
                continue;
            };
            // An ended task the user messaged works again, as t3code's `currentSubagent` has a
            // newer run; it keeps its first result.
            let works_again = task.outcome.is_some()
                && project_store.thread_status(thread.id) == Some(ThreadStatus::Working);
            let outcome = task.outcome.as_ref().filter(|_| !works_again);
            let state = match outcome.map(|outcome| outcome.end) {
                None if task.is_queued() => LineageState::Queued,
                None => LineageState::Running,
                Some(TaskEnd::Completed) => LineageState::Done,
                Some(TaskEnd::Failed) => LineageState::Failed,
                Some(TaskEnd::Cancelled | TaskEnd::Interrupted) => LineageState::Stopped,
            };
            let icon = thread
                .agent_id
                .as_ref()
                .and_then(|agent| agent_icon(&AgentId::new(agent.clone()), cx));
            let card = SubthreadCard {
                title: thread.title.clone().into(),
                icon: icon.clone(),
                detail: thread.model.clone().unwrap_or_default().into(),
                state,
                elapsed: thread.created_at.and_then(|started_at| {
                    let until = outcome.map_or(now, |outcome| outcome.ended_at);
                    let elapsed = until.duration_since(started_at).ok()?;
                    Some(format_elapsed(elapsed.max(Duration::from_secs(1))))
                }),
                summary: outcome
                    .and_then(|outcome| outcome.summary.as_deref())
                    .and_then(|summary| {
                        markdown_text(summary)
                            .lines()
                            .map(str::trim)
                            .find(|line| !line.is_empty())
                            .map(|line| line.to_string().into())
                    }),
            };
            // A failed one says so; the others how long they've worked or took.
            let trailing = match state {
                LineageState::Failed => Some(state.label().into()),
                // Its time is the first run's.
                _ if works_again => Some(state.label().into()),
                _ => subthread_elapsed(thread.created_at, outcome, now),
            };
            let row = LineageRow {
                id: thread.id,
                kind: LineageKind::Subthread { icon },
                title: thread.title.clone().into(),
                state,
                trailing,
                card: Some(card),
                can_stop: task.can_stop() && task.outcome.is_none(),
            };
            if outcome.is_some() {
                previous.push(row);
            } else {
                active.push(row);
            }
        }
        let mut chats: Vec<LineageRow> = store
            .subchats(self.thread_id)
            .map(|subchat| {
                let state = thread_state(project_store.thread_status(subchat.id));
                LineageRow {
                    id: subchat.id,
                    kind: LineageKind::Subchat,
                    title: subchat.title.clone().into(),
                    state,
                    trailing: Some(state.label().into()),
                    card: None,
                    can_stop: false,
                }
            })
            .collect();
        chats.sort_by_key(|row| std::cmp::Reverse(row.id));

        LineageRows {
            related,
            active,
            previous,
            chats,
        }
    }

    /// The lineage's block: the parent, the subthreads at work and the previous ones.
    pub(crate) fn render_lineage_block(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let LineageRows {
            related,
            active,
            previous,
            ..
        } = self.lineage_rows(cx);
        if related.is_empty() && active.is_empty() && previous.is_empty() {
            return None;
        }
        let running = active
            .iter()
            .filter(|row| row.state == LineageState::Running)
            .count();
        // A lone "Previous agents" names itself; the heading comes back with more.
        let shows_heading = running > 0 || !related.is_empty() || !active.is_empty();
        Some(
            v_flex()
                .debug_selector(|| "inspector-lineage".into())
                .when(shows_heading, |block| {
                    block.child(lineage_heading("Lineage", running))
                })
                .children(self.render_lineage_group(LineageGroup::Related, related, cx))
                .children(self.render_lineage_group(LineageGroup::Active, active, cx))
                .children(self.render_previous_group(previous, cx))
                .into_any_element(),
        )
    }

    /// The subchats' block, "Chats", and why the last one couldn't start.
    pub(crate) fn render_chats_block(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chats = self.lineage_rows(cx).chats;
        let error = self.subchat_error.clone();
        if chats.is_empty() && error.is_none() {
            return None;
        }
        let running = chats
            .iter()
            .filter(|row| row.state == LineageState::Running)
            .count();
        Some(
            v_flex()
                .debug_selector(|| "inspector-chats".into())
                .when(!chats.is_empty(), |block| {
                    block.child(lineage_heading("Chats", running))
                })
                .children(self.render_lineage_group(LineageGroup::Chats, chats, cx))
                .children(error.map(|error| {
                    div().px(rows::ROW_PADDING).pb_1().child(
                        Label::new(error)
                            .size(LabelSize::XSmall)
                            .color(Color::Error),
                    )
                }))
                .into_any_element(),
        )
    }

    /// t3code's "Previous agents": the finished subthreads under a row that folds them, with
    /// how many failed, and how many there are while folded.
    fn render_previous_group(
        &self,
        rows: Vec<LineageRow>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if rows.is_empty() {
            return None;
        }
        let expanded = self.previous_expanded;
        let failed = rows
            .iter()
            .filter(|row| row.state == LineageState::Failed)
            .count();
        let count = rows.len();
        Some(
            v_flex()
                .child(
                    Self::render_row("inspector-previous", cx)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.previous_expanded = !this.previous_expanded;
                            cx.notify();
                        }))
                        .child(rows::row_icon(IconName::Bot))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(rows::row_label("Previous agents", cx).truncate()),
                        )
                        .when(failed > 0, |row| {
                            row.child(
                                Label::new(format!("{failed} failed"))
                                    .size(LabelSize::XSmall)
                                    .color(Color::Error),
                            )
                        })
                        .when(!expanded, |row| {
                            row.child(
                                Label::new(count.to_string())
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            )
                        })
                        .child(rows::row_chevron(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })),
                )
                .when(expanded, |group| {
                    group.children(self.render_lineage_group(LineageGroup::Previous, rows, cx))
                })
                .into_any_element(),
        )
    }

    /// A group's rows: the first six, then "Show 12 more" (t3code's `ThreadLineageRowList`).
    /// They scroll with the panel's agents and chats, which take the room left.
    fn render_lineage_group(
        &self,
        group: LineageGroup,
        rows: Vec<LineageRow>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if rows.is_empty() {
            return None;
        }
        let shown = self
            .shown_rows
            .get(&group)
            .copied()
            .unwrap_or(LINEAGE_INITIAL_ROWS);
        let hidden = rows.len().saturating_sub(shown);
        Some(
            v_flex()
                .child(
                    v_flex()
                        .id(("inspector-lineage-list", group as usize))
                        .children(
                            rows.into_iter()
                                .take(shown)
                                .map(|row| self.render_lineage_row(row, cx)),
                        ),
                )
                .when(hidden > 0, |list| {
                    list.child(
                        Self::render_row(group.show_more_id(), cx)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                *this.shown_rows.entry(group).or_insert(LINEAGE_INITIAL_ROWS) +=
                                    LINEAGE_PAGE_ROWS;
                                cx.notify();
                            }))
                            // A chevron, as the plus means "add" in the panel (t3code PR
                            // #25251).
                            .child(rows::row_chevron(IconName::ChevronDown))
                            .child(
                                rows::row_label(
                                    format!("Show {} more", hidden.min(LINEAGE_PAGE_ROWS)),
                                    cx,
                                )
                                .color(Color::Muted),
                            ),
                    )
                })
                .into_any_element(),
        )
    }

    /// Shows a lineage row's card once the pointer has stayed on it a moment, as the sidebar
    /// shows its details popover, and hides it as the pointer leaves.
    fn hover_lineage_row(&mut self, id: ThreadId, hovered: bool, cx: &mut Context<Self>) {
        if !hovered {
            // Leaving one row may be reported after entering the next, so only this row's
            // card is cancelled.
            if self
                .card_delay
                .as_ref()
                .is_some_and(|(pending, _)| *pending == id)
            {
                self.card_delay = None;
            }
            if self.card_row == Some(id) {
                self.card_row = None;
                cx.notify();
            }
            return;
        }
        if self.card_row == Some(id) {
            return;
        }
        let delay = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DETAILS_DELAY).await;
            this.update(cx, |this, cx| {
                this.card_delay = None;
                this.card_row = Some(id);
                cx.notify();
            })
            .ok();
        });
        self.card_delay = Some((id, delay));
    }

    /// A thread of the lineage, as t3code's: its kind's icon (a subthread's agent's) with a
    /// dot for how it stands, its title, and at its end how it stands or how long it worked;
    /// a running subthread's Stop shows in its place on hover. A click opens it.
    fn render_lineage_row(&self, row: LineageRow, cx: &mut Context<Self>) -> AnyElement {
        let LineageRow {
            id,
            kind,
            title,
            state,
            trailing,
            card,
            can_stop,
        } = row;
        let colors = cx.theme().colors();
        let status = cx.theme().status();
        let hover = rows::row_hover(cx);
        let icon = match &kind {
            LineageKind::Parent { .. } => Icon::new(IconName::CornerLeftUp),
            LineageKind::Subthread { icon: Some(markup) } => Icon::from_svg_markup(markup.clone()),
            LineageKind::Subthread { icon: None } => Icon::new(IconName::Bot),
            LineageKind::Subchat => Icon::new(IconName::MessagesSquare),
        };
        let dot = match state {
            LineageState::Running | LineageState::Queued | LineageState::Waiting => status.info,
            LineageState::Done => status.success,
            LineageState::Failed => status.error,
            LineageState::Stopped | LineageState::Idle => colors.text_muted.opacity(0.45),
        };
        // t3code's `relationshipHint`: what a click does.
        let (selector, hint): (String, &str) = match kind {
            LineageKind::Parent { is_subchat: true } => {
                ("inspector-parent".into(), "Open parent thread in this chat")
            }
            LineageKind::Parent { is_subchat: false } => {
                ("inspector-parent".into(), "Open parent agent in this chat")
            }
            LineageKind::Subthread { .. } => (format!("inspector-subthread-{}", id.0), ""),
            LineageKind::Subchat => (format!("inspector-subchat-{}", id.0), "Open chat"),
        };
        let shows_card = self.card_row == Some(id);
        let card = shows_card.then(|| match card {
            Some(card) => render_subthread_card(&card, cx),
            None => details_card(
                title.clone(),
                vec![
                    Label::new(hint)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                ],
                cx,
            ),
        });
        let is_agent = matches!(kind, LineageKind::Subthread { .. });
        let group: SharedString = format!("lineage-row-{}", id.0).into();
        rows::row_frame(("inspector-lineage-row", id.0))
            .debug_selector(move || selector)
            .group(group.clone())
            .relative()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.hover_lineage_row(id, *hovered, cx)
            }))
            .children(card.map(render_card_beside))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(ThreadInspectorEvent::OpenThread(id))))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(IconSize::Medium.rems())
                    .child(icon.size(IconSize::Medium).color(Color::Muted))
                    .child(
                        div()
                            .absolute()
                            .right(px(-3.))
                            .bottom(px(-3.))
                            .size(px(8.))
                            .rounded_full()
                            .border_2()
                            .border_color(colors.panel_background)
                            .bg(dot),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(rows::row_label(title, cx).truncate()),
            )
            // Threads that aren't agents show where a click goes.
            .when(!is_agent, |row| {
                row.child(
                    div().visible_on_hover(group.clone()).child(
                        Icon::new(IconName::ArrowRight)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    ),
                )
            })
            .children(trailing.map(|trailing| {
                div()
                    .flex_none()
                    .when(can_stop, |label| {
                        label.group_hover(group.clone(), |style| style.invisible())
                    })
                    .child(Label::new(trailing).size(LabelSize::XSmall).color(
                        if state == LineageState::Failed {
                            Color::Error
                        } else {
                            Color::Muted
                        },
                    ))
            }))
            .when(can_stop, |row| {
                row.child(
                    div()
                        .debug_selector(move || format!("inspector-subthread-stop-{}", id.0))
                        .absolute()
                        .right(px(4.))
                        .visible_on_hover(group.clone())
                        .child(
                            IconButton::new(("inspector-subthread-stop", id.0), IconName::Stop)
                                .icon_size(IconSize::XSmall)
                                .icon_color(Color::Error)
                                .tooltip(Tooltip::text("Stop Subagent"))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(ThreadInspectorEvent::StopSubthread(id))
                                })),
                        ),
                )
            })
            .into_any_element()
    }
}

/// The lineage's rows by group, and the subchats'.
struct LineageRows {
    related: Vec<LineageRow>,
    active: Vec<LineageRow>,
    previous: Vec<LineageRow>,
    chats: Vec<LineageRow>,
}

/// A group's heading, with how many of its threads are running.
fn lineage_heading(label: &str, running: usize) -> Div {
    let label: SharedString = match running {
        0 => label.to_string().into(),
        running => format!("{label} · {running} running").into(),
    };
    h_flex().h(px(28.)).px(rows::ROW_PADDING).child(
        Label::new(label)
            .size(LabelSize::XSmall)
            .color(Color::Muted),
    )
}

struct LineageRow {
    id: ThreadId,
    kind: LineageKind,
    title: SharedString,
    state: LineageState,
    /// How it stands, or a subthread's time: working so far, or what it took.
    trailing: Option<String>,
    /// A subthread's card; other rows' say what a click does.
    card: Option<SubthreadCard>,
    can_stop: bool,
}

/// t3code's `SubagentTooltipContent`: the title, the agent and model, how it stands with its
/// full time, and the first line of its result.
#[derive(Clone)]
struct SubthreadCard {
    title: SharedString,
    icon: Option<SharedString>,
    detail: SharedString,
    state: LineageState,
    elapsed: Option<String>,
    summary: Option<SharedString>,
}

#[derive(Clone)]
enum LineageKind {
    Parent {
        is_subchat: bool,
    },
    /// With its agent's icon.
    Subthread {
        icon: Option<SharedString>,
    },
    Subchat,
}

/// A subthread's card (t3code's `SubagentTooltipContent`), in the sidebar's details card:
/// its title over the agent and model, how it stands with its full time, and its result's
/// first line.
fn render_subthread_card(card: &SubthreadCard, cx: &App) -> AnyElement {
    let (icon, color) = match card.state {
        LineageState::Done => (IconName::Check, Color::Success),
        LineageState::Failed => (IconName::XCircle, Color::Error),
        LineageState::Running | LineageState::Waiting => (IconName::LoadCircle, Color::Accent),
        LineageState::Queued | LineageState::Stopped | LineageState::Idle => {
            (IconName::Circle, Color::Muted)
        }
    };
    let state_label = match card.state {
        LineageState::Done => "Completed",
        state => state.label(),
    };
    let mut rows = Vec::new();
    if !card.detail.is_empty() {
        rows.push(
            h_flex()
                .gap_1p5()
                .child(
                    match &card.icon {
                        Some(markup) => Icon::from_svg_markup(markup.clone()),
                        None => Icon::new(IconName::Bot),
                    }
                    .size(IconSize::Small)
                    .color(Color::Muted),
                )
                .child(
                    Label::new(card.detail.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
                .into_any_element(),
        );
    }
    rows.push(
        h_flex()
            .gap_1p5()
            .child(Icon::new(icon).size(IconSize::Small).color(color))
            .child(
                div()
                    .flex_1()
                    .child(Label::new(state_label).size(LabelSize::Small).color(color)),
            )
            .children(card.elapsed.clone().map(|elapsed| {
                Label::new(elapsed)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
            }))
            .into_any_element(),
    );
    rows.extend(card.summary.clone().map(|summary| {
        h_flex()
            .gap_1p5()
            .child(
                Icon::new(IconName::Terminal)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                div().min_w_0().child(
                    Label::new(summary)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .into_any_element()
    }));
    details_card(card.title.clone(), rows, cx)
}

/// A card at the left of the row it belongs to, top-aligned, as t3code places its lineage
/// cards (`side="left"`), kept inside the window. GPUI's tooltips follow the pointer.
fn render_card_beside(card: AnyElement) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .child(
            deferred(
                anchored()
                    .anchor(gpui::Anchor::TopRight)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .debug_selector(|| "inspector-lineage-card".into())
                            .mr_1()
                            .child(card),
                    ),
            )
            .with_priority(1),
        )
        .into_any_element()
}

/// The lineage's groups, each showing its own number of rows.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum LineageGroup {
    Related,
    Active,
    Previous,
    Chats,
}

impl LineageGroup {
    fn show_more_id(self) -> &'static str {
        match self {
            Self::Related => "inspector-related-more",
            Self::Active => "inspector-active-more",
            Self::Previous => "inspector-previous-more",
            Self::Chats => "inspector-chats-more",
        }
    }
}

/// How a lineage row's thread stands, t3code's statuses: its dot and words.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineageState {
    Running,
    Queued,
    Waiting,
    Done,
    Failed,
    Stopped,
    Idle,
}

impl LineageState {
    /// t3code's `threadRelationshipStatusLabel`.
    fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Queued => "Queued",
            Self::Waiting => "Waiting",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
            Self::Idle => "Idle",
        }
    }
}

/// A thread's state from its status.
fn thread_state(status: Option<ThreadStatus>) -> LineageState {
    match status {
        // Waiting on its background work, it goes on by itself.
        Some(ThreadStatus::Working | ThreadStatus::Waiting) => LineageState::Running,
        Some(ThreadStatus::AwaitingInput | ThreadStatus::PendingApproval) => LineageState::Waiting,
        Some(ThreadStatus::Completed) => LineageState::Done,
        None => LineageState::Idle,
    }
}

/// How long a subthread has worked, or took, in t3code's compact form ("45s", "12m", "1.5h").
fn subthread_elapsed(
    started_at: Option<SystemTime>,
    outcome: Option<&projects::TaskOutcome>,
    now: SystemTime,
) -> Option<String> {
    let until = outcome.map_or(now, |outcome| outcome.ended_at);
    let seconds = until.duration_since(started_at?).ok()?.as_secs().max(1);
    Some(compact_elapsed(seconds))
}

/// t3code's `formatCompactElapsedSeconds`.
pub(super) fn compact_elapsed(seconds: u64) -> String {
    let minutes = seconds / 60;
    if seconds < 60 {
        format!("{seconds}s")
    } else if minutes < 60 {
        format!("{minutes}m")
    } else if minutes >= 600 {
        format!("{}h", minutes / 60)
    } else {
        let tenths = minutes / 6;
        if tenths.is_multiple_of(10) {
            format!("{}h", tenths / 10)
        } else {
            format!("{}.{}h", tenths / 10, tenths % 10)
        }
    }
}
