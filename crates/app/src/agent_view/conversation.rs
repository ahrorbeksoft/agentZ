//! The conversation list's rows: dividers to the parent, each entry's row and the rows
//! after the last entry, and getting around it: turns, the waiting pill and scrolling to the end.

use std::cmp::Reverse;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::Entry;
use gpui::{AnyElement, App, Context, FollowMode, ListOffset, ListState, Window, canvas};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use crate::project_store::ThreadStatus;
use crate::quick_loading::loading_line;
use crate::status_marks::render_status_icon;
use crate::theme_colors::words_on_tint;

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
        let line = if self.thread.read(cx).older_failed() {
            Label::new("Couldn't load earlier messages")
                .size(LabelSize::XSmall)
                .color(Color::Muted)
                .into_any_element()
        } else {
            loading_line("Loading earlier messages…")
                .label_size(LabelSize::XSmall)
                .into_any_element()
        };
        h_flex()
            .debug_selector(|| "older-entries".into())
            .w_full()
            .justify_center()
            .py_2()
            .child(line)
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
            (IconName::Chat, "Context from")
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
                        // In a narrow pane the title gives way, so the pill never runs past
                        // its edge.
                        .flex_initial()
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
                                .flex_none()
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
                Some(divider) => divider,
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
                let dividers = self.render_fork_dividers_under(index, entry_index, cx);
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
                let dividers = self.render_fork_dividers_under(index, group.entries.end - 1, cx);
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
                let footer = self
                    .has_reply_footer(reply, cx)
                    .then(|| self.render_reply_footer(reply, cx));
                let dividers = match self.entry_over_footer(index) {
                    Some(entry) => self.render_fork_dividers(entry, cx),
                    None => Vec::new(),
                };
                v_flex()
                    .w_full()
                    .children(footer)
                    .children(dividers)
                    .into_any_element()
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
                .children(self.render_tail_rows(window, cx))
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

    /// The fork dividers after the entry at `entry`, drawn in `row`, unless the turn's footer
    /// comes after it: they're under that then, which is the reply's they left from.
    fn render_fork_dividers_under(
        &self,
        row: usize,
        entry: usize,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.footer_under(row).is_some() {
            return Vec::new();
        }
        self.render_fork_dividers(entry, cx)
    }

    /// The turn's footer right under `row`, past what else stands between a turn's last entry
    /// and its footer.
    pub(super) fn footer_under(&self, row: usize) -> Option<usize> {
        let (footer, _) = self
            .rows
            .iter()
            .enumerate()
            .skip(row + 1)
            .find(|(_, row)| !stands_over_footer(row))?;
        matches!(self.rows[footer], Row::ReplyFooter(_)).then_some(footer)
    }

    /// The entry [`Self::footer_under`] finds the footer in row `footer` for.
    fn entry_over_footer(&self, footer: usize) -> Option<usize> {
        let over = self
            .rows
            .iter()
            .take(footer)
            .rfind(|row| !stands_over_footer(row))?;
        match over {
            Row::Entry(entry) => Some(*entry),
            Row::Group(group) => Some(group.entries.end - 1),
            _ => None,
        }
    }

    /// What follows the entries: where the thread went on, permission requests without a tool
    /// call, requests for input, what its subthreads need, and what the agent left running.
    pub(super) fn render_tail_rows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let entry_count = self.thread.read(cx).entries().len();
        let mut rows: Vec<AnyElement> = self.render_workspace_setup(window, cx);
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
        rows.extend(self.render_subthread_requests(window, cx));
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

    /// The first request in the conversation waiting on the user: its row, a permission's tool
    /// call, or the tail, where the other requests show, the subthreads' among them; and what
    /// it waits for, the most pressing of those in that row, as the thread's status has it.
    fn first_waiting(&self, cx: &App) -> Option<(usize, ThreadStatus)> {
        let thread = self.thread.read(cx);
        let entries = thread.entries();
        let tail = self.rows.len().saturating_sub(1);
        let permissions = thread.state.permission_requests.iter().map(|request| {
            entries
                .iter()
                .position(|entry| {
                    request.subagent_card.is_none()
                        && matches!(entry, Entry::ToolCall(tool_call) if tool_call.id == request.tool_call_id)
                })
                .map_or(tail, |entry| self.entry_row(entry))
        });
        let asks_input = self.has_waiting_secret_card(cx)
            || self.elicitation_cards.iter().any(|card| {
                let card = card.read(cx);
                card.is_waiting() && !card.is_for_request()
            });
        let elsewhere = self
            .setup_cards
            .iter()
            .map(|card| card.read(cx).status())
            .chain(asks_input.then_some(ThreadStatus::AwaitingInput))
            .chain(self.subthreads_waiting_for(cx));
        permissions
            .map(|row| (row, ThreadStatus::PendingApproval))
            .chain(elsewhere.map(|status| (tail, status)))
            .min_by_key(|(row, status)| (*row, Reverse(*status)))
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
        let (row, status) = self.first_waiting(cx)?;
        let is_above = Self::waiting_out_of_view(&self.list_state, Some(row))?;
        let color = status.color().color(cx);
        // Opaque, as the thread's background is see-through over a picture and the text
        // behind the pill would show through.
        let mut thread_background = cx.theme().colors().editor_background;
        thread_background.a = 1.;
        const TINT: f32 = 0.16;
        let background = thread_background.blend(color.opacity(TINT));
        let words = words_on_tint(color, TINT, cx);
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
                        .h(self.pill_height())
                        .px_3()
                        .gap_1p5()
                        .rounded_full()
                        .border_1()
                        .border_color(color.opacity(0.4))
                        .bg(background)
                        .text_size(rems_from_px(if self.is_phone() { 14_f32 } else { 12_f32 }))
                        .text_color(words)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some((row, _)) = this.first_waiting(cx) {
                                // Following the end would take it back down at once.
                                this.list_state.pause_following_tail();
                                this.list_state.scroll_to_reveal_item(row);
                                cx.notify();
                            }
                        }))
                        .child(
                            div()
                                .debug_selector(move || format!("waiting-pill-{}", status.label()))
                                .child(render_status_icon(status)),
                        )
                        .child(format!("{} is waiting for you", self.agent_name(cx)))
                        .child(
                            Icon::new(if is_above {
                                IconName::ArrowUp
                            } else {
                                IconName::ArrowDown
                            })
                            .size(IconSize::XSmall)
                            .color(status.color()),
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
            None => Self::ends_below_view(list_state).unwrap_or_else(|| {
                !list_state.is_following_tail()
                    && list_state.max_offset_for_scrollbar().y > gpui::px(0.)
            }),
        }
    }

    /// Whether the rows from the view's top on go past its bottom, or `None` while one of them
    /// isn't measured. It tells the end without the rows above.
    fn ends_below_view(list_state: &ListState) -> Option<bool> {
        let bottom = list_state.viewport_bounds().bottom() + gpui::px(1.);
        for row in list_state.logical_scroll_top().item_ix..list_state.item_count() {
            if list_state.bounds_for_item(row)?.bottom() > bottom {
                return Some(true);
            }
        }
        Some(false)
    }

    /// t3code's Scroll to End: while the conversation is scrolled up from its end, a pill over
    /// the composer that goes back down and follows the end again.
    pub(super) fn render_scroll_to_end_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.drawn_at_end || self.finds_on_phone() {
            return None;
        }
        let colors = cx.theme().colors();
        // Opaque, as the panel's background is see-through over a blurred window.
        let mut background = colors.elevated_surface_background;
        background.a = 1.;
        let hovered = background.blend(colors.element_hover);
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
                        .h(self.pill_height())
                        .pl_2()
                        .pr_3()
                        .gap_1()
                        .rounded_full()
                        .border_1()
                        .border_color(colors.border)
                        .bg(background)
                        .shadow_md()
                        .text_size(rems_from_px(if self.is_phone() { 14_f32 } else { 12_f32 }))
                        .text_color(colors.text)
                        .cursor_pointer()
                        .hover(move |style| style.bg(hovered))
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
        let waiting_row = self.first_waiting(cx).map(|(row, _)| row);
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
                            view.conversation_width = width;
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

/// Whether a row stands between a turn's last entry and its footer: how the turn ended, or a
/// sign-in card after the entry.
fn stands_over_footer(row: &Row) -> bool {
    matches!(row, Row::TurnEnd(_) | Row::McpSignIn(_))
}
