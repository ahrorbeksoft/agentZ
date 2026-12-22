//! The thread's lineage, as t3code's: its parent, its subthreads in Running, Queued and
//! Previous agents groups (`lineage_tree.rs`) and its subchats, each a row with a card beside
//! it on hover.

use agentz_protocol::{Request, Response};
use gpui::{AnyElement, App, Context, anchored, deferred, px};
use projects::{Thread, ThreadId};
use ui::{ContextMenu, ContextMenuEntry, prelude::*, right_click_menu};
use util::ResultExt as _;

use super::{LINEAGE_INITIAL_ROWS, LINEAGE_PAGE_ROWS, ThreadInspector, ThreadInspectorEvent, rows};
use crate::agent_icons::AgentLogo;
use crate::agent_view::confirm_delete_thread;
use crate::project_store::ThreadStatus;
use crate::sidebar::{DETAILS_DELAY, details_card};
use crate::subthread_rows::wants_other_place;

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
                        cx.emit(ThreadInspectorEvent::OpenSubthread {
                            thread: subchat,
                            other_place: false,
                        })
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

    /// t3code's lineage (`ThreadRelationshipsControl`): the parent, which a click goes back
    /// to, and the subchats, which have a block of their own, "Chats". The subthreads' groups
    /// are in `lineage_tree.rs`.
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
                    trailing: Some(state_label(state, parent).into()),
                }
            })
            .into_iter()
            .collect();
        let mut chats: Vec<LineageRow> = store
            .subchats(self.thread_id)
            .map(|subchat| {
                let state = thread_state(project_store.thread_status(subchat.id));
                LineageRow {
                    id: subchat.id,
                    kind: LineageKind::Subchat,
                    title: subchat.title.clone().into(),
                    state,
                    trailing: Some(state_label(state, subchat).into()),
                }
            })
            .collect();
        chats.sort_by_key(|row| std::cmp::Reverse(row.id));
        LineageRows { related, chats }
    }

    /// The lineage's block: "Lineage · 4 running · 1 queued" over the parent, then the
    /// subthreads at work under Running, the ones waiting their turn under Queued with their
    /// places, and the finished folded under "Previous agents" (`design/planned-ui`, topic
    /// 3 A, with `design/composer-subthreads`' rows).
    pub(crate) fn render_lineage_block(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let related = self.lineage_rows(cx).related;
        let groups = self.subthread_groups(cx);
        if related.is_empty()
            && groups.running.is_empty()
            && groups.queued.is_empty()
            && groups.previous.is_empty()
        {
            return None;
        }
        let shows_running = !groups.running.is_empty();
        let shows_queued = !groups.queued.is_empty();
        let heading = counted_heading("Lineage", groups.running.len(), groups.queued.len());
        Some(
            v_flex()
                .debug_selector(|| "inspector-lineage".into())
                .child(lineage_heading(heading))
                .children(self.render_lineage_group(LineageGroup::Related, related, cx))
                .children(shows_running.then(|| lineage_heading("Running")))
                .children(self.render_tree_group(LineageGroup::Running, groups.running, cx))
                .children(shows_queued.then(|| lineage_heading("Queued")))
                .children(self.render_tree_group(LineageGroup::Queued, groups.queued, cx))
                .children(self.render_previous_group(groups.previous, cx))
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
                    block.child(lineage_heading(counted_heading("Chats", running, 0)))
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

    /// A group's rows: the first six, then "Show 12 more" (t3code's `ThreadLineageRowList`).
    /// They scroll with the panel's agents and chats, which take the room left.
    fn render_lineage_group(
        &self,
        group: LineageGroup,
        rows: Vec<LineageRow>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.render_lineage_page(group, rows, |row, cx| self.render_lineage_row(row, cx), cx)
    }

    /// A group's rows, paged as t3code's lineage lists are. Only the rows that show are
    /// rendered.
    pub(super) fn render_lineage_page<Row>(
        &self,
        group: LineageGroup,
        rows: Vec<Row>,
        mut render_row: impl FnMut(Row, &mut Context<Self>) -> AnyElement,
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
        let rows: Vec<_> = rows
            .into_iter()
            .take(shown)
            .map(|row| render_row(row, cx))
            .collect();
        Some(
            v_flex()
                .child(
                    v_flex()
                        .id(("inspector-lineage-list", group as usize))
                        .children(rows),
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

    /// Hides any open or pending lineage hover card (e.g. when a row is clicked or the view is
    /// hidden while navigating to another thread).
    pub(crate) fn clear_hover_card(&mut self, cx: &mut Context<Self>) {
        self.card_delay = None;
        if self.card_row.take().is_some() {
            cx.notify();
        }
    }

    /// Shows a lineage row's card once the pointer has stayed on it a moment, as the sidebar
    /// shows its details popover, and hides it as the pointer leaves.
    pub(super) fn hover_lineage_row(
        &mut self,
        id: ThreadId,
        hovered: bool,
        cx: &mut Context<Self>,
    ) {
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

    /// The parent or a subchat, as t3code's lineage rows: its kind's icon with a dot for how
    /// it stands, its title, and at its end how it stands. A click opens the parent full
    /// screen, and a subchat where the setting says (⌘-click or a middle click the other
    /// place).
    fn render_lineage_row(&self, row: LineageRow, cx: &mut Context<Self>) -> AnyElement {
        let LineageRow {
            id,
            kind,
            title,
            state,
            trailing,
        } = row;
        let colors = cx.theme().colors();
        let status = cx.theme().status();
        let hover = rows::row_hover(cx);
        let icon = match &kind {
            LineageKind::Parent { .. } => Icon::new(IconName::CornerLeftUp),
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
            LineageKind::Subchat => (format!("inspector-subchat-{}", id.0), "Open chat"),
        };
        let is_parent = matches!(kind, LineageKind::Parent { .. });
        let delete_title = title.clone();
        let card = (self.card_row == Some(id)).then(|| {
            details_card(
                title.clone(),
                vec![
                    Label::new(hint)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                ],
                cx,
            )
        });
        let group: SharedString = format!("lineage-row-{}", id.0).into();
        let open = move |other_place: bool| {
            if is_parent {
                ThreadInspectorEvent::OpenThread(id)
            } else {
                ThreadInspectorEvent::OpenSubthread {
                    thread: id,
                    other_place,
                }
            }
        };
        let row = rows::row_frame(("inspector-lineage-row", id.0))
            .debug_selector(move || selector)
            .group(group.clone())
            .relative()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.hover_lineage_row(id, *hovered, cx)
            }))
            .children(card.map(render_card_beside))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.clear_hover_card(cx);
                cx.emit(open(wants_other_place(event, cx)))
            }))
            .on_aux_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if event.is_middle_click() {
                    this.clear_hover_card(cx);
                    cx.emit(open(true))
                }
            }))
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
            // They show where a click goes.
            .child(
                div().visible_on_hover(group).child(
                    Icon::new(IconName::ArrowRight)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                ),
            )
            .children(trailing.map(|trailing| {
                let selector = format!("inspector-trailing-{}-{trailing}", id.0);
                div().debug_selector(move || selector).flex_none().child(
                    Label::new(trailing)
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                )
            }));
        if is_parent {
            return row.into_any_element();
        }
        // A subchat's header has no menu of its own, and the sidebar doesn't list it, so its
        // row here is where it's deleted, as a thread's card is in the sidebar.
        let store = self.store.clone();
        right_click_menu(("inspector-subchat-menu", id.0))
            .trigger(move |_, _, _| row)
            .menu(move |window, cx| {
                let store = store.clone();
                let title = delete_title.clone();
                ContextMenu::build(window, cx, move |menu, _, _| {
                    menu.item(
                        ContextMenuEntry::new("Delete…")
                            .icon(IconName::Trash)
                            .icon_color(Color::Muted)
                            .handler(move |window, cx| {
                                confirm_delete_thread(&store, id, &title, window, cx)
                            }),
                    )
                })
            })
            .into_any_element()
    }
}

/// The lineage's parent, and the subchats'.
struct LineageRows {
    related: Vec<LineageRow>,
    chats: Vec<LineageRow>,
}

/// A heading with how many of its threads are running and queued: "Lineage · 4 running · 2
/// queued".
fn counted_heading(label: &str, running: usize, queued: usize) -> SharedString {
    let mut heading = label.to_string();
    for (count, state) in [(running, "running"), (queued, "queued")] {
        if count > 0 {
            heading.push_str(&format!(" · {count} {state}"));
        }
    }
    heading.into()
}

/// A group's heading.
fn lineage_heading(label: impl Into<SharedString>) -> Div {
    let label = label.into();
    let selector = format!("inspector-heading-{label}");
    h_flex()
        .debug_selector(move || selector)
        .h(px(28.))
        .px(rows::ROW_PADDING)
        .child(
            Label::new(label)
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
}

/// The parent's row or a subchat's.
struct LineageRow {
    id: ThreadId,
    kind: LineageKind,
    title: SharedString,
    state: LineageState,
    /// How it stands.
    trailing: Option<String>,
}

/// t3code's `SubagentTooltipContent`: the title, the agent and model, how it stands with its
/// full time, and the first line of its result.
#[derive(Clone)]
pub(super) struct SubthreadCard {
    pub(super) title: SharedString,
    pub(super) icon: Option<AgentLogo>,
    pub(super) detail: SharedString,
    pub(super) state: LineageState,
    /// The state in words ([`state_label`]).
    pub(super) label: &'static str,
    pub(super) elapsed: Option<String>,
    pub(super) summary: Option<SharedString>,
}

#[derive(Clone)]
enum LineageKind {
    Parent { is_subchat: bool },
    Subchat,
}

/// A subthread's card (t3code's `SubagentTooltipContent`), in the sidebar's details card:
/// its title over the agent and model, how it stands with its full time, and its result's
/// first line.
pub(super) fn render_subthread_card(card: &SubthreadCard, cx: &App) -> AnyElement {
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
        _ => card.label,
    };
    let mut rows = Vec::new();
    if !card.detail.is_empty() {
        rows.push(
            h_flex()
                .gap_1p5()
                .child(
                    match &card.icon {
                        Some(logo) => logo.icon(Color::Muted),
                        None => Icon::new(IconName::Bot).color(Color::Muted),
                    }
                    .size(IconSize::Small),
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
pub(super) fn render_card_beside(card: AnyElement) -> AnyElement {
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
    Running,
    Queued,
    Previous,
    Chats,
}

impl LineageGroup {
    fn show_more_id(self) -> &'static str {
        match self {
            Self::Related => "inspector-related-more",
            Self::Running => "inspector-running-more",
            Self::Queued => "inspector-queued-more",
            Self::Previous => "inspector-previous-more",
            Self::Chats => "inspector-chats-more",
        }
    }
}

/// How a lineage row's thread stands, t3code's statuses: its dot and words.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LineageState {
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
    pub(super) fn label(self) -> &'static str {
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

/// How the thread stands in words: a failed one by what went wrong, as everywhere else its
/// state shows.
pub(super) fn state_label(state: LineageState, thread: &Thread) -> &'static str {
    match state {
        LineageState::Failed => thread.failure_words(),
        state => state.label(),
    }
}

/// A thread's state from its status.
fn thread_state(status: Option<ThreadStatus>) -> LineageState {
    match status {
        // Waiting on its background work, it goes on by itself.
        Some(ThreadStatus::Working | ThreadStatus::Waiting) => LineageState::Running,
        Some(ThreadStatus::AwaitingInput | ThreadStatus::PendingApproval) => LineageState::Waiting,
        Some(ThreadStatus::Failed(_)) => LineageState::Failed,
        Some(ThreadStatus::Completed) => LineageState::Done,
        None => LineageState::Idle,
    }
}

/// t3code's `formatCompactElapsedSeconds`.
pub(crate) fn compact_elapsed(seconds: u64) -> String {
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
