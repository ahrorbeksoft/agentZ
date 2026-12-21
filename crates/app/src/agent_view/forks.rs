//! Forks: forking a thread from a reply (or the last one, with `/fork`), merging a fork back,
//! the fork's source pill, and the dividers where forks left or came back.

use agentz_protocol::thread::Entry;
use gpui::{Anchor, AnyElement, App, Context};
use projects::ThreadId;
use ui::{ButtonLike, ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use super::{AgentView, AgentViewEvent};

impl AgentView {
    /// Claude Code's ⧉ pill, before the branch (`design/artifacts-2`, topic 3A): the artifact,
    /// opening it, or with several their count, opening a list of only this thread's, each
    /// with a design's state.
    /// A fork's source in its header, as t3code lists it: a pill with the source's title that
    /// opens Open Source Thread and Merge Back.
    pub(super) fn render_fork_source_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.header_parent(cx).is_some() {
            return None;
        }
        let store = self.store.read(cx);
        let source = store
            .thread(self.thread_id)
            .and_then(|thread| thread.forked_from)
            .and_then(|fork_point| store.thread(fork_point.thread))?;
        let source_id = source.id;
        let source_title: SharedString = source.title.clone().into();
        let can_merge = !self.thread.read(cx).is_working() && self.merging.is_none();
        let border = cx.theme().colors().border;
        let hover = cx.theme().colors().ghost_element_hover;
        let view = cx.weak_entity();
        let trigger = h_flex()
            .id("thread-header-fork-source")
            .debug_selector(|| "thread-header-fork-source".into())
            .flex_none()
            .max_w(px(200.))
            .h(px(22.))
            .px_1p5()
            .gap_1()
            .rounded_sm()
            .border_1()
            .border_color(border)
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(
                Icon::new(IconName::GitFork)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .child(
                Label::new(source_title)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
            )
            .child(
                Icon::new(IconName::ChevronDown)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            );
        Some(
            PopoverMenu::new("thread-fork-source-menu")
                .trigger(ButtonLike::new("thread-fork-source-trigger").child(trigger))
                .anchor(Anchor::TopRight)
                .menu(move |window, cx| {
                    let view = view.clone();
                    Some(ContextMenu::build(window, cx, move |menu, _, _| {
                        let open_view = view.clone();
                        let merge_view = view.clone();
                        menu.item(
                            ContextMenuEntry::new("Open Source Thread")
                                .icon(IconName::ArrowUpRight)
                                .icon_color(Color::Muted)
                                .handler(move |_, cx| {
                                    open_view
                                        .update(cx, |_, cx| {
                                            cx.emit(AgentViewEvent::OpenThread(source_id))
                                        })
                                        .log_err();
                                }),
                        )
                        .item(
                            ContextMenuEntry::new("Merge Back")
                                .icon(IconName::GitMerge)
                                .icon_color(Color::Muted)
                                .disabled(!can_merge)
                                .handler(move |_, cx| {
                                    merge_view
                                        .update(cx, |view, cx| view.merge_back(cx))
                                        .log_err();
                                }),
                        )
                    }))
                })
                .into_any_element(),
        )
    }

    /// A subthread's replies aren't forked: a fork is a thread of its own in the project, and
    /// a subthread belongs to its parent's turn.
    pub(super) fn can_fork(&self, cx: &App) -> bool {
        self.header_parent(cx).is_none()
    }

    /// `/fork` (`design/upstream-features`, topic 6 A, t3code's): offered where a reply's
    /// Fork from This Response is, and in a subchat too (t3code's 9d4864c19), but only
    /// between turns with nothing waiting on the user (cadb3f253): no approval or question,
    /// no message being edited, and a finished reply to fork from.
    pub(super) fn can_fork_command(&self, cx: &App) -> bool {
        let is_subchat = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .is_some_and(|thread| thread.is_subchat());
        let thread = self.thread.read(cx);
        (self.can_fork(cx) || is_subchat)
            && !self.is_archived
            && self.editing.is_none()
            && self.editing_queued.is_none()
            && !thread.is_working()
            && !thread.is_awaiting_input()
            && thread.state.permission_requests.is_empty()
            && self.last_finished_reply(cx).is_some()
    }

    /// The last reply with a footer: the one `/fork` forks from.
    fn last_finished_reply(&self, cx: &App) -> Option<usize> {
        let entries = self.thread.read(cx).entries();
        (0..entries.len()).rev().find(|index| {
            matches!(entries[*index], Entry::AgentMessage(_)) && self.has_reply_footer(*index, cx)
        })
    }

    /// `/fork`: forks from the last finished reply, as its Fork from This Response does.
    pub(super) fn fork_last_reply(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.last_finished_reply(cx) {
            self.fork_from(index, cx);
        }
    }

    /// Fork from This Response: a new thread in the same folder that begins with the
    /// conversation up to the end of the reply's turn, and opens it.
    pub(super) fn fork_from(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.forking.is_some() {
            return;
        }
        self.continue_error = None;
        let thread_id = self.thread_id;
        let task = self
            .store
            .update(cx, |store, cx| store.fork_thread(thread_id, index, cx));
        self.forking = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.forking = None;
                match result {
                    Ok(fork) => cx.emit(AgentViewEvent::OpenThread(fork)),
                    Err(error) => {
                        log::error!("couldn't fork the thread: {error:#}");
                        this.continue_error = Some(format!("Couldn't fork: {error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    /// The header's Merge Back: what happened in the fork waits in its source for the next
    /// message there, and the source opens, as t3code's does.
    pub(super) fn merge_back(&mut self, cx: &mut Context<Self>) {
        if self.merging.is_some() {
            return;
        }
        let Some(source) = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .and_then(|thread| thread.forked_from)
            .map(|fork_point| fork_point.thread)
        else {
            return;
        };
        self.continue_error = None;
        let thread_id = self.thread_id;
        let task = self
            .store
            .update(cx, |store, cx| store.merge_back(thread_id, cx));
        self.merging = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.merging = None;
                match result {
                    Ok(()) => cx.emit(AgentViewEvent::OpenThread(source)),
                    Err(error) => {
                        log::error!("couldn't merge the fork back: {error:#}");
                        this.continue_error =
                            Some(format!("Couldn't merge it back: {error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    /// Where a fork came back: Merged back from the fork, which a click opens, over the message
    /// that brought what happened there.
    pub(super) fn render_merge_divider(
        &self,
        index: usize,
        fork: ThreadId,
        title: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fork_exists = self.store.read(cx).thread(fork);
        let title: SharedString = fork_exists
            .map_or_else(|| title.to_string(), |fork| fork.title.clone())
            .into();
        let fork_exists = fork_exists.is_some();
        let border = cx.theme().colors().border;
        let line = || div().flex_1().min_w_4().h_px().bg(border);
        h_flex()
            .debug_selector(move || format!("merged-divider-{index}"))
            .w_full()
            .px_5()
            .pt_3()
            .gap_3()
            .child(line())
            .child(
                h_flex()
                    .flex_none()
                    .max_w(px(420.))
                    .gap_1p5()
                    .child(
                        Icon::new(IconName::GitMerge)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(
                        Label::new("Merged back from")
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .single_line(),
                    )
                    .child(
                        div()
                            .id(("merged-from", index))
                            .min_w_0()
                            .when(fork_exists, |link| {
                                link.cursor_pointer()
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        cx.emit(AgentViewEvent::OpenThread(fork))
                                    }))
                            })
                            .child(
                                Label::new(title)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .when(fork_exists, |label| label.underline())
                                    .truncate(),
                            ),
                    ),
            )
            .child(line())
            .into_any_element()
    }

    /// t3code's pill dividers where the conversation forked, after the entry at `index`, the
    /// last of the turn it forked from: Forked from conversation in a fork, which opens its
    /// source, and Conversation fork in the source, for each fork from there, which opens it.
    pub(super) fn render_fork_dividers(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let pills = self.fork_pills(index, cx);
        let colors = cx.theme().colors();
        let border = colors.border;
        let hover = colors.ghost_element_hover;
        let line = || div().flex_1().min_w_4().h_px().bg(border);
        pills
            .into_iter()
            .map(|(label, tooltip, thread_id, selector)| {
                h_flex()
                    .debug_selector(move || selector)
                    .w_full()
                    .px_5()
                    .pt_3()
                    .gap_3()
                    .child(line())
                    .child(
                        h_flex()
                            .id(("fork-divider", thread_id.0))
                            .flex_none()
                            .gap_1()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .border_1()
                            .border_color(border)
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover))
                            .child(
                                Icon::new(IconName::GitFork)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            )
                            .child(Label::new(label).size(LabelSize::Small).color(Color::Muted))
                            .tooltip(Tooltip::text(tooltip))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(AgentViewEvent::OpenThread(thread_id))
                            })),
                    )
                    .child(line())
                    .into_any_element()
            })
            .collect()
    }

    /// The fork dividers after the entry at `index`: their label, tooltip, the thread they
    /// open, and their selector.
    fn fork_pills(
        &self,
        index: usize,
        cx: &App,
    ) -> Vec<(&'static str, &'static str, ThreadId, String)> {
        let store = self.store.read(cx);
        let mut pills = Vec::new();
        if let Some(fork_point) = store
            .thread(self.thread_id)
            .and_then(|thread| thread.forked_from)
            && fork_point.entries == index + 1
            && store.thread(fork_point.thread).is_some()
        {
            pills.push((
                "Forked from conversation",
                "Open Source Conversation",
                fork_point.thread,
                "forked-from".to_string(),
            ));
        }
        for fork in store.forks(self.thread_id) {
            if fork
                .forked_from
                .is_some_and(|fork_point| fork_point.entries == index + 1)
            {
                pills.push((
                    "Conversation fork",
                    "Open Fork",
                    fork.id,
                    format!("conversation-fork-{}", fork.id.0),
                ));
            }
        }
        pills
    }

    /// The entries the fork dividers follow, so their rows are measured again as they come and
    /// go.
    fn fork_divider_rows(&self, cx: &App) -> Vec<usize> {
        let store = self.store.read(cx);
        let mut rows: Vec<usize> = store
            .forks(self.thread_id)
            .filter_map(|fork| fork.forked_from)
            .chain(
                store
                    .thread(self.thread_id)
                    .and_then(|thread| thread.forked_from),
            )
            .map(|fork_point| fork_point.entries)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        rows
    }

    pub(super) fn sync_fork_dividers(&mut self, cx: &mut Context<Self>) {
        let rows = self.fork_divider_rows(cx);
        if rows == self.synced_fork_rows {
            return;
        }
        // A divider follows the entry before the fork point; one before every entry follows
        // the head.
        for &entries in rows.iter().chain(&self.synced_fork_rows) {
            match entries.checked_sub(1) {
                Some(entry) => self.remeasure_entry(entry),
                None => self.list_state.remeasure_items(0..1),
            }
        }
        self.synced_fork_rows = rows;
    }
}
