//! The conversation list's rows: dividers to the parent, each entry's row and the rows
//! after the last entry, and getting around it: turns, the waiting pill and scrolling to the end.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::Entry;
use gpui::{AnyElement, App, Context, FollowMode, ListOffset, ListState, Window, canvas};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use crate::tool_calls::ToolCallKind;

use super::timeline::Row;
use super::turn_rail::TurnsInView;
use super::{
    AgentView, MAX_CONTENT_WIDTH, ScrollOutputToNextMessage, ScrollOutputToPreviousMessage,
};

/// Scrolled to within this many rows of the top, the conversation fetches the entries
/// above what's fetched, so they're there by the time it's at the top. Drawing a row
/// doesn't say it's in view: the list measures rows above the view too.
const OLDER_PREFETCH_ROWS: usize = 8;

impl AgentView {
    /// Where the entries not fetched yet are, above those that are: fetched as it shows.
    fn render_older_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let label = if self.thread.read(cx).older_failed() {
            "Couldn't load earlier messages"
        } else {
            "Loading earlier messages…"
        };
        h_flex()
            .debug_selector(|| "older-entries".into())
            .w_full()
            .justify_center()
            .py_2()
            .child(
                Label::new(label)
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
            .into_any_element()
    }

    /// t3code's divider at the top of a subagent or side chat (`TimelineSystemDivider`):
    /// "Subthread of · parent" (or an agent's own subagent's "Subagent of · parent"), or a
    /// subchat's "Context from · parent", a pill between two lines that opens the parent.
    fn render_parent_divider(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let parent = self.parent(cx)?;
        let (icon, label) = if self.is_subthread(cx) {
            if self.is_agents_own_subagent(cx) {
                (IconName::Bot, "Subagent of")
            } else {
                (IconName::Bot, "Subthread of")
            }
        } else {
            (IconName::MessagesSquare, "Context from")
        };
        let title = self.parent_title(cx);
        let colors = cx.theme().colors();
        let border = colors.border;
        let hover = colors.ghost_element_hover;
        let line = || div().flex_1().min_w_4().h_px().bg(border);
        Some(
            h_flex()
                .debug_selector(|| "parent-divider".into())
                .w_full()
                .px_5()
                .pt_2()
                .pb_1()
                .gap_2()
                .child(line())
                .child(
                    h_flex()
                        .id("parent-divider-pill")
                        .debug_selector(|| "parent-divider-pill".into())
                        .flex_none()
                        .max_w(px(420.))
                        .min_w_0()
                        .px_2p5()
                        .py_1()
                        .gap_1p5()
                        .rounded_full()
                        .border_1()
                        .border_color(border)
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .tooltip(Tooltip::text("Open Parent Thread"))
                        .on_click(cx.listener(move |this, _, _, cx| this.open_thread(parent, cx)))
                        .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Muted))
                        .child(
                            div()
                                .debug_selector(move || {
                                    format!("parent-divider-label-{}", label.replace(' ', "-"))
                                })
                                .child(
                                    Label::new(label)
                                        .size(LabelSize::XSmall)
                                        .weight(gpui::FontWeight::MEDIUM)
                                        .color(Color::Muted),
                                ),
                        )
                        .when(!title.is_empty(), |pill| {
                            pill.child(
                                div().min_w_0().max_w(px(320.)).child(
                                    Label::new(format!("· {title}"))
                                        .size(LabelSize::XSmall)
                                        .color(Color::Muted)
                                        .alpha(0.7)
                                        .truncate(),
                                ),
                            )
                        }),
                )
                .child(line())
                .into_any_element(),
        )
    }

    /// One of the conversation list's rows: the head (where the thread came from), an entry,
    /// or the tail (what follows the entries).
    pub(super) fn render_conversation_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(row) = self.rows.get(index).cloned() else {
            return div().into_any_element();
        };
        let is_replaced = self.is_replaced_by_edit(&row, cx);
        // Kept only while a turn's fold moves.
        let moving_row = (!self.fold_motions.is_empty()).then(|| row.clone());
        let content = match row {
            Row::Head => match self.render_parent_divider(cx) {
                Some(divider) => v_flex()
                    .w_full()
                    .children(self.render_open_result(window, cx))
                    .child(divider)
                    .into_any_element(),
                None => div().pt_2().into_any_element(),
            },
            Row::Older => self.render_older_row(cx),
            Row::Entry(entry_index) => {
                let thread = self.thread.read(cx);
                let is_last = entry_index + 1 == thread.entries().len();
                let Some(entry) = thread.entries().get(entry_index).cloned() else {
                    return div().into_any_element();
                };
                let element = self.render_entry(entry_index, &entry, is_last, window, cx);
                // A single-step work run renders as `Row::Entry` instead of `Row::Group`, so
                // render its viewed images here too (unless its own image card is already open).
                let images = match &entry {
                    Entry::ToolCall(tool_call)
                        if !((self.toggled_tool_calls.contains(&tool_call.id)
                            || self.awaits_confirmation(entry_index, cx))
                            && !tool_call.images.is_empty()) =>
                    {
                        self.render_viewed_images(entry_index..entry_index + 1, window, cx)
                    }
                    _ => None,
                };
                let dividers = self.render_fork_dividers(entry_index, cx);
                let outcomes = self.render_setup_outcomes(entry_index..entry_index + 1, cx);
                if images.is_none() && dividers.is_empty() && outcomes.is_empty() {
                    element
                } else {
                    v_flex()
                        .w_full()
                        .child(element)
                        .children(images.map(|images| div().mx_5().pb_1().child(images)))
                        .children(outcomes)
                        .children(dividers)
                        .into_any_element()
                }
            }
            Row::TurnHead(head) => self.render_turn_head(&head, cx),
            Row::Group(group) => {
                let element = self.render_group(&group, window, cx);
                let dividers = self.render_fork_dividers(group.entries.end - 1, cx);
                let outcomes = self.render_setup_outcomes(group.entries.clone(), cx);
                if dividers.is_empty() && outcomes.is_empty() {
                    element
                } else {
                    v_flex()
                        .w_full()
                        .child(element)
                        .children(outcomes)
                        .children(dividers)
                        .into_any_element()
                }
            }
            Row::ReplyFooter(reply) => {
                if self.has_reply_footer(reply, cx) {
                    self.render_reply_footer(reply, cx)
                } else {
                    div().into_any_element()
                }
            }
            Row::TurnEnd(record) => self.render_turn_end(record, cx),
            Row::AgentUpdate(mark) => self.render_agent_update(mark, cx),
            Row::MadeSkill(mark) => self.render_made_skill(mark, cx),
            Row::McpSignIn(card) => self.render_mcp_sign_in(card, cx),
            Row::ModelChange(entry) => self.render_turn_model_change(entry, cx),
            Row::Thinking => self.render_thinking_row(cx),
            Row::Tail => v_flex()
                .w_full()
                .pb_4()
                .children(self.render_tail_rows(cx))
                .into_any_element(),
        };
        let content = if is_replaced {
            self.with_edit_backdrop(index, content, cx)
        } else {
            content
        };
        let content = match &moving_row {
            Some(row) => self.with_fold_motion(index, row, content),
            None => content,
        };
        // The rows pad themselves 20 px on each side; on a phone the margin is 14, which the
        // wrapper gives them by pulling them 6 px wider rather than editing every row.
        let inner = if self.is_phone() {
            div().flex_1().min_w_0().mx(px(-6.)).child(content)
        } else {
            div().w_full().max_w(MAX_CONTENT_WIDTH).child(content)
        };
        div()
            .debug_selector(|| format!("conversation-row-{index}"))
            .w_full()
            .flex()
            .justify_center()
            .child(inner)
            .into_any_element()
    }

    /// What follows the entries: where the thread went on, permission requests without a tool
    /// call or from subthreads, requests for input, and what the agent left running.
    pub(super) fn render_tail_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let entry_count = self.thread.read(cx).entries().len();
        let mut rows: Vec<AnyElement> = self.render_workspace_setup(cx).into_iter().collect();
        // On a phone every waiting request is the dock's, shown there one at a time.
        let phone = self.is_phone();
        let orphans: Vec<(acp::ToolCallId, String)> = if phone {
            Vec::new()
        } else {
            self.thread
                .read(cx)
                .orphan_permission_requests()
                .map(|request| (request.tool_call_id.clone(), request.title.clone()))
                .collect()
        };
        for (offset, (tool_call_id, title)) in orphans.iter().enumerate() {
            if let Some(element) =
                self.render_orphan_permission(entry_count + offset, tool_call_id, title, cx)
            {
                rows.push(element);
            }
        }
        // One of the agent's own subagents asks in its line of the card that has it, and here
        // when none does, naming the subagent.
        let subagent_requests: Vec<(acp::ToolCallId, String, String)> = {
            let thread = self.thread.read(cx);
            thread
                .state
                .permission_requests
                .iter()
                .filter_map(|request| {
                    let card = request.subagent_card.as_ref()?;
                    if self.subagent_card_entry(card, cx).is_some() {
                        return None;
                    }
                    let description = thread.entries().iter().find_map(|entry| match entry {
                        Entry::ToolCall(tool_call) if &tool_call.id == card => {
                            match ToolCallKind::of(tool_call) {
                                ToolCallKind::Subagent(subagent) => Some(subagent.description),
                                _ => Some(tool_call.title.clone()),
                            }
                        }
                        _ => None,
                    })?;
                    Some((
                        request.tool_call_id.clone(),
                        request.title.clone(),
                        description,
                    ))
                })
                .collect()
        };
        if !phone {
            for (offset, (tool_call_id, title, asker)) in subagent_requests.iter().enumerate() {
                let index = entry_count + orphans.len() + offset;
                if let Some(card) =
                    self.render_permission_card(index, tool_call_id, title, Some(asker), cx)
                {
                    rows.push(
                        card.debug_selector(move || format!("subagent-permission-{offset}"))
                            .my_1p5()
                            .mx_5()
                            .into_any_element(),
                    );
                }
            }
            rows.extend(self.render_subthread_permissions(cx));
        }
        rows.extend(
            self.elicitation_cards
                .iter()
                .filter(|card| !card.read(cx).is_for_request())
                // The waiting ones are the phone dock's; an answered one (an opened URL)
                // stays inline.
                .filter(|card| !phone || !card.read(cx).is_waiting())
                .map(|card| div().px_5().py_1p5().child(card.clone()).into_any_element()),
        );
        rows.extend(self.render_open_setup_cards());
        rows.extend(self.render_secret_cards());
        // What the agent left running ends the conversation, as in t3code.
        rows.extend(self.render_background_work_line(cx));
        rows
    }

    /// The entries of the user's own messages: the turns the turn rail goes between. Those
    /// above what's fetched come from the thread's outline.
    pub(super) fn user_turns(&self, cx: &App) -> Vec<usize> {
        let thread = self.thread.read(cx);
        let first_loaded = thread.first_loaded();
        let outline = thread
            .outline()
            .iter()
            .map(|turn| turn.entry)
            .filter(|entry| *entry < first_loaded);
        outline
            .chain(
                thread
                    .entries()
                    .iter()
                    .enumerate()
                    .skip(first_loaded)
                    .filter(|(index, entry)| {
                        matches!(entry, Entry::UserMessage(_)) && !thread.is_task_notice(*index)
                    })
                    .map(|(index, _)| index),
            )
            .collect()
    }

    /// Scrolls to a turn's message, which stops following the end of the conversation; one
    /// above what's fetched once it is.
    pub(super) fn scroll_to_turn(&mut self, entry: usize, cx: &mut Context<Self>) {
        if entry < self.thread.read(cx).first_loaded() {
            self.turn_to_reveal = Some(entry);
            self.list_state.pause_following_tail();
            self.thread
                .update(cx, |thread, cx| thread.load_from(entry, cx));
            return;
        }
        self.list_state.scroll_to(ListOffset {
            item_ix: self.entry_row(entry),
            offset_in_item: px(0.),
        });
        cx.notify();
    }

    /// Zed's ScrollOutputToPreviousMessage: the user's last message above the conversation's
    /// top row.
    pub(super) fn scroll_to_previous_message(
        &mut self,
        _: &ScrollOutputToPreviousMessage,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let top = self.list_state.logical_scroll_top().item_ix;
        if let Some(entry) = self
            .user_turns(cx)
            .into_iter()
            .rfind(|entry| self.entry_row(*entry) < top)
        {
            self.scroll_to_turn(entry, cx);
        }
    }

    /// Zed's ScrollOutputToNextMessage: the user's first message below the conversation's top
    /// row.
    pub(super) fn scroll_to_next_message(
        &mut self,
        _: &ScrollOutputToNextMessage,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let top = self.list_state.logical_scroll_top().item_ix;
        if let Some(entry) = self
            .user_turns(cx)
            .into_iter()
            .find(|entry| self.entry_row(*entry) > top)
        {
            self.scroll_to_turn(entry, cx);
        }
    }

    /// The row of the first request in the conversation waiting on the user: a permission's
    /// tool call, a subthread's card, or the tail, where the other requests show.
    fn waiting_row(&self, cx: &App) -> Option<usize> {
        let thread = self.thread.read(cx);
        let entries = thread.entries();
        let tail = self.rows.len().saturating_sub(1);
        let permissions = thread.state.permission_requests.iter().map(|request| {
            let entry = match &request.subagent_card {
                Some(card) => self.subagent_card_entry(card, cx),
                None => entries.iter().position(|entry| {
                    matches!(entry, Entry::ToolCall(tool_call) if tool_call.id == request.tool_call_id)
                }),
            };
            entry.map_or(tail, |entry| self.entry_row(entry))
        });
        // A subthread asks in its line, or at the end when it has none here.
        let subthreads = self
            .blocked_subthreads
            .iter()
            .filter(|(_, (thread, _))| !thread.read(cx).state.permission_requests.is_empty())
            .map(|(thread_id, _)| *thread_id)
            .map(|thread_id| {
                self.subthread_card_entry(thread_id, cx)
                    .map_or(tail, |entry| self.entry_row(entry))
            })
            .chain(
                self.questioning_subthreads(cx)
                    .filter_map(|thread_id| self.subthread_card_entry(thread_id, cx))
                    .map(|entry| self.entry_row(entry)),
            );
        let elsewhere = (self.has_open_setup_card()
            || self.has_waiting_secret_card(cx)
            || self.elicitation_cards.iter().any(|card| {
                let card = card.read(cx);
                card.is_waiting() && !card.is_for_request()
            }))
        .then_some(tail);
        permissions.chain(subthreads).chain(elsewhere).min()
    }

    /// Whether the conversation's first request waiting on the user is out of view: above it,
    /// or below it.
    fn waiting_out_of_view(list_state: &ListState, row: Option<usize>) -> Option<bool> {
        let row = row?;
        if list_state.item_is_below_viewport(row) == Some(true) {
            Some(false)
        } else if list_state.item_is_above_viewport(row) == Some(true) {
            Some(true)
        } else {
            None
        }
    }

    /// While a request waits out of view, a pill over the composer that scrolls to it.
    pub(super) fn render_waiting_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = self.waiting_row(cx);
        let is_above = Self::waiting_out_of_view(&self.list_state, row)?;
        let warning = cx.theme().status().warning;
        // Opaque, as the thread's background is see-through over a picture and the text
        // behind the pill would show through.
        let mut thread_background = cx.theme().colors().editor_background;
        thread_background.a = 1.;
        let background = thread_background.blend(warning.opacity(0.16));
        Some(
            h_flex()
                .absolute()
                .bottom_2()
                .left_0()
                .right_0()
                .justify_center()
                .child(
                    h_flex()
                        .id("waiting-pill")
                        // A click on the pill isn't one on the row under it too; a scroll over
                        // it still scrolls the conversation.
                        .block_mouse_except_scroll()
                        .debug_selector(|| "waiting-pill".into())
                        .h(px(26.))
                        .px_3()
                        .gap_1p5()
                        .rounded_full()
                        .border_1()
                        .border_color(warning.opacity(0.4))
                        .bg(background)
                        .text_size(rems_from_px(12_f32))
                        .text_color(warning)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(row) = this.waiting_row(cx) {
                                // Following the end would take it back down at once.
                                this.list_state.pause_following_tail();
                                this.list_state.scroll_to_reveal_item(row);
                                cx.notify();
                            }
                        }))
                        .child(
                            Icon::new(IconName::Warning)
                                .size(IconSize::XSmall)
                                .color(Color::Warning),
                        )
                        .child(format!("{} is waiting for you", self.agent_name(cx)))
                        .child(
                            Icon::new(if is_above {
                                IconName::ArrowUp
                            } else {
                                IconName::ArrowDown
                            })
                            .size(IconSize::XSmall)
                            .color(Color::Warning),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Whether the conversation is scrolled up from its end. On long threads where rows above
    /// the viewport haven't been measured yet, `is_scrolled_to_end` returns `None`, so fall back
    /// to whether tail-following disengaged on a scrollable list.
    fn is_scrolled_up(list_state: &ListState) -> bool {
        match list_state.is_scrolled_to_end() {
            Some(at_end) => !at_end,
            None => {
                !list_state.is_following_tail()
                    && list_state.max_offset_for_scrollbar().y > gpui::px(0.)
            }
        }
    }

    /// t3code's Scroll to End: while the conversation is scrolled up from its end, a pill over
    /// the composer that goes back down and follows the end again.
    pub(super) fn render_scroll_to_end_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.drawn_at_end {
            return None;
        }
        let colors = cx.theme().colors();
        // Opaque, as the panel's background is see-through over a blurred window.
        let mut background = colors.elevated_surface_background;
        background.a = 1.;
        Some(
            h_flex()
                .absolute()
                .bottom_2()
                .left_0()
                .right_0()
                .justify_center()
                .child(
                    h_flex()
                        .id("scroll-to-end")
                        // A click on the pill isn't one on the row under it too; a scroll over
                        // it still scrolls the conversation.
                        .block_mouse_except_scroll()
                        .debug_selector(|| "scroll-to-end".into())
                        .h(px(26.))
                        .pl_2()
                        .pr_3()
                        .gap_1()
                        .rounded_full()
                        .border_1()
                        .border_color(colors.border)
                        .bg(background)
                        .shadow_md()
                        .text_size(rems_from_px(12_f32))
                        .text_color(colors.text)
                        .cursor_pointer()
                        .hover(|style| style.bg(colors.element_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.list_state.set_follow_mode(FollowMode::Tail);
                            this.drawn_at_end = true;
                            cx.notify();
                        }))
                        .child(
                            Icon::new(IconName::ChevronDown)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        )
                        .child("Scroll to End"),
                )
                .into_any_element(),
        )
    }

    /// Measures the conversation, whose width places the turn rail, and draws it again when
    /// that changes, when it's scrolled to its end or away from it, or when the rows laid out after the rail was drawn put other turns in
    /// view (as after a jump to a turn whose rows weren't measured yet), or move the request
    /// waiting on the user into view or out of it.
    pub(super) fn render_conversation_measure(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let drawn_width = self.conversation_width;
        let turns: Vec<usize> = self
            .user_turns(cx)
            .into_iter()
            .map(|entry| self.entry_row(entry))
            .collect();
        let list_state = self.list_state.clone();
        let drawn_turns = TurnsInView::of(&list_state, &turns);
        let waiting_row = self.waiting_row(cx);
        let drawn_waiting = Self::waiting_out_of_view(&list_state, waiting_row);
        let drawn_at_end = self.drawn_at_end;
        let fetches_older = self.thread.read(cx).first_loaded() > 0;
        canvas(
            move |bounds, window, cx| {
                // Following the end, the list may be drawn from its top before it's laid out at
                // its end: only a row of what's above in view, or a scroll near it, fetches.
                let older_in_view = list_state.item_is_above_viewport(1) == Some(false)
                    && list_state.item_is_below_viewport(1) == Some(false);
                let near_top = !list_state.is_following_tail()
                    && list_state.logical_scroll_top().item_ix < OLDER_PREFETCH_ROWS;
                if fetches_older && (older_in_view || near_top) {
                    let view = view.clone();
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |view, cx| {
                            view.thread.update(cx, |thread, cx| thread.load_older(cx));
                        })
                        .log_err();
                    });
                }
                let width = bounds.size.width;
                let is_at_end = !Self::is_scrolled_up(&list_state);
                if width != drawn_width
                    || TurnsInView::of(&list_state, &turns) != drawn_turns
                    || Self::waiting_out_of_view(&list_state, waiting_row) != drawn_waiting
                    || is_at_end != drawn_at_end
                {
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |view, cx| {
                            view.set_conversation_width(width);
                            view.drawn_at_end = is_at_end;
                            cx.notify();
                        })
                        .log_err();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }
}
