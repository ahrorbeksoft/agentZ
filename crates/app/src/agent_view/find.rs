//! Find in the conversation (Zed's buffer search, for a thread): the find bar, searching the
//! entries' text, and revealing a match, opening the run or plan it's folded into.

use std::ops::Range;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, ToolCall};
use collections::HashSet;
use gpui::{
    AnyElement, App, Bounds, Context, Entity, Focusable, FollowMode, HighlightStyle, ListOffset,
    Pixels, Point, StyledText, WeakEntity, Window, canvas, point,
};
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;
use util::ResultExt as _;

use crate::attachment_image::{MessagePiece, image_link_ranges, message_pieces};
use crate::controls::field_frame;
use crate::find_bar::{find_button, find_close, find_steps};
use crate::thread_find::{
    FindOptions, FindTarget, MATCH_TOP_OFFSET, RESCAN_DELAY, Searched, ThreadFind, find_matches,
    find_query, merge_ranges,
};
use crate::tool_calls::{self, ActionLabel, ToolCallKind};

use super::timeline::Row;
use super::tool_call::{is_plan, named_tool_call};
use super::tool_call_label::line_pieces;
use super::{
    AgentView, DismissThreadSearch, FIND_KEY_CONTEXT, FindInThread, MarkdownKey,
    SelectNextThreadMatch, SelectPreviousThreadMatch, ToggleCaseSensitive, ToggleRegex,
    ToggleWholeWord,
};

impl AgentView {
    /// Opens find, or with find open selects its query to type over (t3code's ⌘F).
    pub(super) fn find_in_thread(
        &mut self,
        _: &FindInThread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.open_find(cx);
        input.update(cx, |input, cx| input.select_all_text(cx));
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Go To's message: find on the query it matched, landing on its match in the message at
    /// `entry` once the conversation has loaded (t3code's `openThreadFindOnQuery`).
    pub(crate) fn find_at_message(
        &mut self,
        query: SharedString,
        entry: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.open_find(cx);
        if let Some(find) = &mut self.find {
            find.land_on = Some(entry);
        }
        input.update(cx, |input, cx| input.set_text(query, cx));
        self.search_thread(cx);
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Find's query while it's open.
    #[cfg(test)]
    pub(crate) fn find_query_for_test(&self, cx: &App) -> Option<SharedString> {
        Some(self.find.as_ref()?.input.read(cx).text().clone())
    }

    /// Find's query, opening the bar if it's closed.
    fn open_find(&mut self, cx: &mut Context<Self>) -> Entity<TextInput> {
        // Find looks through the whole thread: what isn't fetched yet is, and it's searched
        // again as it comes.
        self.thread.update(cx, |thread, cx| thread.load_from(0, cx));
        match &self.find {
            Some(find) => find.input.clone(),
            None => {
                let input = cx.new(|cx| TextInput::new("Search this thread…", cx));
                let subscription = cx.subscribe(&input, |this, _, event: &TextInputEvent, cx| {
                    if matches!(event, TextInputEvent::Changed) {
                        this.search_thread(cx);
                    }
                });
                // While find is open the conversation stays where its matches take it, rather
                // than following what the agent writes. At its end, that's once the bar has taken
                // its room, or it would push the last lines under the composer.
                let mut find = ThreadFind::new(input.clone(), subscription);
                find.opened_at_end = self.list_state.is_following_tail();
                if !find.opened_at_end {
                    self.list_state.set_follow_mode(FollowMode::Normal);
                }
                self.find = Some(find);
                input
            }
        }
    }

    /// The conversation stops following its end, which is in view under the bar now.
    fn stop_following_for_find(&mut self) {
        if let Some(find) = &mut self.find
            && std::mem::take(&mut find.opened_at_end)
        {
            self.list_state.set_follow_mode(FollowMode::Normal);
        }
    }

    pub(super) fn dismiss_thread_search(
        &mut self,
        _: &DismissThreadSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_find(window, cx);
    }

    /// Closes find, clearing its matches, and puts the cursor back in the composer. Whether it
    /// was open.
    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(find) = self.find.take() else {
            return false;
        };
        for markdown in find.highlighted.iter().filter_map(WeakEntity::upgrade) {
            markdown.update(cx, |markdown, cx| markdown.clear_search_highlights(cx));
        }
        // It follows the end again once it's scrolled there, from where find left it.
        let top = self.list_state.logical_scroll_top();
        self.list_state.set_follow_mode(FollowMode::Tail);
        self.list_state.scroll_to(top);
        window.focus(&Focusable::focus_handle(self, cx), cx);
        cx.notify();
        true
    }

    pub(super) fn select_next_thread_match(
        &mut self,
        _: &SelectNextThreadMatch,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_find_match(true, cx);
    }

    pub(super) fn select_previous_thread_match(
        &mut self,
        _: &SelectPreviousThreadMatch,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_find_match(false, cx);
    }

    /// Goes to the next or previous match, wrapping around as Zed's do.
    fn step_find_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else {
            return;
        };
        let Some(index) = find.step(forward) else {
            return;
        };
        find.active = Some(index);
        self.paint_find_matches(cx);
        self.reveal_find_match(cx);
        cx.notify();
    }

    pub(super) fn toggle_find_option(
        &mut self,
        toggle: impl FnOnce(&mut FindOptions),
        cx: &mut Context<Self>,
    ) {
        let Some(find) = &mut self.find else {
            return;
        };
        toggle(&mut find.options);
        self.search_thread(cx);
    }

    /// Searches the conversation for the query, as Zed's thread search does: the current match
    /// stays current where it still is; otherwise the one in its place, or the first, becomes
    /// current and is shown.
    pub(super) fn search_thread(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else {
            return;
        };
        find.rescan = None;
        let query = find.input.read(cx).text().to_string();
        let query = match find_query(&query, find.options) {
            Ok(query) => {
                find.error = None;
                query
            }
            Err(error) => {
                find.error = Some(error.into());
                None
            }
        };
        let (matches, unparsed) = match &query {
            Some(query) => {
                let (searched, unparsed) = self.find_sources(cx);
                (find_matches(&searched, query), unparsed)
            }
            None => (Vec::new(), HashSet::default()),
        };
        let Some(find) = &mut self.find else {
            return;
        };
        let previous_index = find.active;
        let previous = find.active_match().cloned();
        find.matches = matches;
        find.unparsed = unparsed;
        let kept =
            previous.and_then(|previous| find.matches.iter().position(|found| *found == previous));
        find.active = kept.or_else(|| {
            (!find.matches.is_empty())
                .then(|| previous_index.filter(|index| *index < find.matches.len()))
                .map(|index| index.unwrap_or(0))
        });
        let mut shows_match = kept.is_none() && find.active.is_some();
        // Go To's message, once the conversation has matches to land on.
        if find.land_on.is_some() && !find.matches.is_empty() {
            if let Some(landing) = find.landing() {
                find.active = Some(landing);
                shows_match = true;
            }
            find.land_on = None;
        }
        self.paint_find_matches(cx);
        if shows_match {
            self.reveal_find_match(cx);
        }
        cx.notify();
    }

    /// Searches again a moment after the thread changed, at most that often while it streams in.
    pub(super) fn schedule_find_rescan(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else {
            return;
        };
        if find.rescan.is_some() {
            return;
        }
        find.rescan = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESCAN_DELAY).await;
            this.update(cx, |this, cx| this.search_thread(cx)).log_err();
        }));
    }

    /// What find looks through, in the order it shows from the top: each message, each tool
    /// call's line and the plan it proposes, then the plan section's steps. With the markdowns
    /// not parsed yet, whose hidden parts aren't known.
    fn find_sources(&self, cx: &mut Context<Self>) -> (Vec<Searched>, HashSet<MarkdownKey>) {
        enum Source {
            Markdown(MarkdownKey, bool),
            Text(Searched),
        }

        let mut sources = Vec::new();
        let thread = self.thread.read(cx);
        for (index, entry) in thread.entries().iter().enumerate() {
            match entry {
                Entry::UserMessage(_) if thread.is_task_notice(index) => {}
                Entry::UserMessage(_) => sources.push(Source::Markdown((index, 0), true)),
                Entry::AgentMessage(text) => {
                    for (part, piece) in message_pieces(text).into_iter().enumerate() {
                        if let MessagePiece::Text(_) = piece {
                            sources.push(Source::Markdown((index, part), false));
                        }
                    }
                }
                Entry::ToolCall(tool_call) => {
                    sources.extend(
                        self.searched_line(index, tool_call, cx)
                            .into_iter()
                            .enumerate()
                            .map(|(piece, text)| {
                                Source::Text(Searched {
                                    target: FindTarget::Title {
                                        entry: index,
                                        piece,
                                    },
                                    text,
                                    hidden: Vec::new(),
                                })
                            }),
                    );
                    if is_plan(tool_call) {
                        for part in 0..tool_call.text.len() {
                            sources.push(Source::Markdown((index, part + 1), false));
                        }
                    }
                }
                Entry::AgentThought(_) | Entry::Compaction(_) | Entry::Plan | Entry::Unloaded => {}
            }
        }
        sources.extend(thread.plan().iter().enumerate().map(|(index, item)| {
            Source::Text(Searched {
                target: FindTarget::PlanItem(index),
                text: item.content.clone().into(),
                hidden: Vec::new(),
            })
        }));

        let mut searched = Vec::new();
        let mut unparsed = HashSet::default();
        for source in sources {
            let (key, images) = match source {
                Source::Text(text) => {
                    searched.push(text);
                    continue;
                }
                Source::Markdown(key, images) => (key, images),
            };
            let Some(markdown) = self.markdowns.get(&key) else {
                continue;
            };
            // A collapsed or off-screen message may not have needed parsing until find asked
            // for its source. It parses in the background now and find is rescanned for it.
            if markdown.read(cx).options().defer_parsing {
                markdown.update(cx, |markdown, cx| markdown.ensure_parsed(cx));
            }
            let markdown = markdown.read(cx);
            // What of it doesn't show is known once it's parsed.
            if markdown.is_parsing() {
                unparsed.insert(key);
            }
            let mut hidden = markdown.non_rendered_source_ranges();
            // An image's link shows as a chip, not as its text.
            if images {
                hidden.extend(image_link_ranges(markdown.source()));
            }
            searched.push(Searched {
                target: FindTarget::Markdown(key),
                text: markdown.source().clone(),
                hidden: merge_ranges(hidden),
            });
        }
        (searched, unparsed)
    }

    /// Paints the matches in the messages and plans that have them, the current one in its
    /// own color, and clears those that no longer have any.
    fn paint_find_matches(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else {
            return;
        };
        // A markdown's matches are found together, so they're side by side.
        let mut painted: Vec<(MarkdownKey, Vec<Range<usize>>, Option<usize>)> = Vec::new();
        for (index, found) in find.matches.iter().enumerate() {
            let FindTarget::Markdown(key) = found.target else {
                continue;
            };
            if painted.last().is_none_or(|(last, _, _)| *last != key) {
                painted.push((key, Vec::new(), None));
            }
            if let Some((_, ranges, active)) = painted.last_mut() {
                if Some(index) == find.active {
                    *active = Some(ranges.len());
                }
                ranges.push(found.range.clone());
            }
        }
        let previous = std::mem::take(&mut find.highlighted);
        for (key, ranges, active) in painted {
            let Some(markdown) = self.markdowns.get(&key) else {
                continue;
            };
            find.highlighted.push(markdown.downgrade());
            markdown.update(cx, |markdown, cx| {
                if markdown.search_highlights() == ranges.as_slice() {
                    markdown.set_active_search_highlight(active, cx);
                } else {
                    markdown.set_search_highlights(ranges, active, cx);
                }
            });
        }
        for markdown in previous {
            let still_painted = find
                .highlighted
                .iter()
                .any(|painted| painted.entity_id() == markdown.entity_id());
            if !still_painted && let Some(markdown) = markdown.upgrade() {
                markdown.update(cx, |markdown, cx| markdown.clear_search_highlights(cx));
            }
        }
    }

    /// Shows the current match, as t3code does: what holds it opens (a folded run, a folded
    /// message, a plan's card, the plan section) and it's scrolled to about 96 px below the top.
    fn reveal_find_match(&mut self, cx: &mut Context<Self>) {
        let Some(found) = self
            .find
            .as_ref()
            .and_then(ThreadFind::active_match)
            .cloned()
        else {
            return;
        };
        let entry = match found.target {
            FindTarget::PlanItem(item) => {
                self.plan_expanded = true;
                if let Some(find) = &self.find {
                    find.scroll_to_line.set(None);
                    find.scroll_to_plan_item.set(Some(item));
                }
                cx.notify();
                return;
            }
            FindTarget::Markdown((entry, _)) | FindTarget::Title { entry, .. } => entry,
        };
        self.open_run_for_find(entry, cx);
        self.scroll_run_to_step(entry, cx);
        self.list_state.scroll_to(ListOffset {
            item_ix: self.entry_row(entry),
            offset_in_item: px(0.),
        });
        let view_height = self.list_state.viewport_bounds().size.height;
        match found.target {
            FindTarget::Markdown(key) => {
                self.open_plan_for_find(entry, cx);
                self.open_message_for_find(entry, cx);
                if let Some(find) = &self.find {
                    find.scroll_to_line.set(None);
                }
                if let Some(markdown) = self.markdowns.get(&key) {
                    markdown.update(cx, |markdown, cx| {
                        markdown.request_autoscroll_to_source_index_at_top(
                            found.range.start,
                            MATCH_TOP_OFFSET,
                            view_height,
                            cx,
                        )
                    });
                }
            }
            // The line asks for the scroll once it's laid out.
            _ => {
                if let Some(find) = &self.find {
                    find.scroll_to_line.set(Some(view_height));
                }
            }
        }
        cx.notify();
    }

    /// Opens the folded turn and the run that hide `entry`.
    fn open_run_for_find(&mut self, entry: usize, cx: &mut Context<Self>) {
        if let Some(Row::TurnHead(head)) = self.rows.get(self.entry_row(entry))
            && !head.is_open
        {
            self.opened_turns.insert(head.start);
            self.lay_out_rows(&[], cx);
        }
        if let Some(Row::Group(group)) = self.rows.get(self.entry_row(entry))
            && !group.is_open
        {
            self.opened_groups.insert(group.entries.start);
            self.lay_out_rows(&[], cx);
        }
    }

    /// Opens the card of a plan the agent proposed, at `entry`.
    fn open_plan_for_find(&mut self, entry: usize, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        let Some(Entry::ToolCall(tool_call)) = thread.entries().get(entry) else {
            return;
        };
        if !is_plan(tool_call) || thread.permission_request(&tool_call.id).is_some() {
            return;
        }
        if self.toggled_tool_calls.insert(tool_call.id.clone()) {
            self.remeasure_entry(entry);
        }
    }

    /// Opens the message at `entry` if it shows only a part of its text: one that another
    /// thread or the CLI sent folds to its first line, and a long one of the user's own is cut.
    fn open_message_for_find(&mut self, entry: usize, cx: &mut Context<Self>) {
        let is_folded = self.message_sender(entry, cx).is_some();
        if is_folded {
            // Opened, it scrolls by itself past 384 px, so the match is scrolled to there too.
            self.found_message_scrolls.entry(entry).or_default();
        } else if !self.may_be_long(entry, cx) {
            return;
        }
        if self.expanded_messages.insert(entry) {
            self.remeasure_entry(entry);
        }
    }

    /// The words of a tool call's line as find searches them. Those of a command or a file that
    /// has ended are kept with their entry's revision, as nothing but the call decides them;
    /// others name another thread, say who waits, or follow another call.
    fn searched_line(&self, index: usize, tool_call: &ToolCall, cx: &App) -> Vec<SharedString> {
        let thread = self.thread.read(cx);
        let revision = thread.entry_revisions().get(index).copied();
        let is_kept = !tool_call.is_running()
            && matches!(
                tool_call.kind,
                acp::ToolKind::Execute
                    | acp::ToolKind::Read
                    | acp::ToolKind::Edit
                    | acp::ToolKind::Delete
                    | acp::ToolKind::Move
                    | acp::ToolKind::Search
            )
            && thread.permission_request(&tool_call.id).is_none();
        let kept = self.find.as_ref().filter(|_| is_kept).zip(revision);
        if let Some((find, revision)) = kept
            && let Some((kept_revision, words)) = find.call_lines.borrow().get(&index)
            && *kept_revision == revision
        {
            return words.clone();
        }
        let words: Vec<SharedString> = self
            .tool_call_line_of(index, tool_call, cx)
            .map(|line| line_pieces(&line).into_iter().map(Into::into).collect())
            .unwrap_or_default();
        if let Some((find, revision)) = kept
            && matches!(ToolCallKind::of(tool_call), ToolCallKind::Plain)
            && self.described_call(tool_call, cx).is_none()
        {
            find.call_lines
                .borrow_mut()
                .insert(index, (revision, words.clone()));
        }
        words
    }

    /// The line a tool call's row shows, when it has one of its own: subagents' and published
    /// artifacts' cards, a delegated task's card, a hidden call and one whose card asks its
    /// questions have none.
    fn tool_call_line_of(
        &self,
        index: usize,
        tool_call: &ToolCall,
        cx: &App,
    ) -> Option<ActionLabel> {
        let needs_confirmation = self
            .thread
            .read(cx)
            .permission_request(&tool_call.id)
            .is_some();
        if tool_calls::is_subagent(tool_call)
            || self.is_asking_questions(tool_call, cx)
            || self.is_requesting_secret(tool_call, cx)
            || (!needs_confirmation
                && (self.delegated_subthreads.contains_key(&index)
                    || tool_calls::published_artifact(tool_call).is_some()))
        {
            return None;
        }
        let tool_call = named_tool_call(tool_call, needs_confirmation);
        let (kind, sentence) = self.tool_call_kind(&tool_call, cx);
        Some(self.tool_call_line(&tool_call, &kind, sentence.as_ref(), cx))
    }

    /// Zed's thread search bar: a strip under the header with the query and its options, ‹ ›,
    /// the count and ×, and why the query isn't a regular expression under them.
    pub(super) fn render_find_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let colors = cx.theme().colors();
        let query = find.input.read(cx).text().clone();
        let has_matches = !find.matches.is_empty();
        let is_invalid = find.error.is_some() || (!query.is_empty() && !has_matches);
        let focus = find.input.focus_handle(cx);
        let option = |id: &'static str,
                      icon: IconName,
                      tooltip: &'static str,
                      action: &'static dyn gpui::Action,
                      is_on: bool| {
            find_button(id, icon, tooltip, action, is_on, true, &focus)
        };
        let options = find.options;
        Some(
            v_flex()
                .debug_selector(|| "thread-find".into())
                .key_context(FIND_KEY_CONTEXT)
                .flex_none()
                .w_full()
                .px_2()
                .py_1()
                .bg(colors.editor_background)
                .border_b_1()
                .border_color(colors.border)
                .children(find.opened_at_end.then(|| {
                    // Once the frame it's drawn in is laid out, the list under it too.
                    let view = cx.entity().downgrade();
                    canvas(
                        move |_, window, cx| {
                            window.defer(cx, move |_, cx| {
                                view.update(cx, |view, _| view.stop_following_for_find())
                                    .log_err();
                            });
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full()
                }))
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            field_frame(focus.is_focused(window), is_invalid, cx)
                                .min_w_32()
                                .flex_1()
                                .pr(px(3.))
                                .child(
                                    div()
                                        .debug_selector(|| "thread-find-query".into())
                                        .flex_1()
                                        .min_w_0()
                                        .child(find.input.clone()),
                                )
                                .child(
                                    h_flex()
                                        .flex_none()
                                        .gap_1()
                                        .child(option(
                                            "thread-find-case",
                                            IconName::CaseSensitive,
                                            "Match Case Sensitivity",
                                            &ToggleCaseSensitive,
                                            options.case_sensitive,
                                        ))
                                        .child(option(
                                            "thread-find-word",
                                            IconName::WholeWord,
                                            "Match Whole Words",
                                            &ToggleWholeWord,
                                            options.whole_word,
                                        ))
                                        .child(option(
                                            "thread-find-regex",
                                            IconName::Regex,
                                            "Use Regular Expressions",
                                            &ToggleRegex,
                                            options.regex,
                                        )),
                                ),
                        )
                        .child(
                            find_steps(
                                "thread-find",
                                find.count(&query),
                                has_matches,
                                &SelectPreviousThreadMatch,
                                &SelectNextThreadMatch,
                                &focus,
                            )
                            .child(find_close(
                                "thread-find",
                                &DismissThreadSearch,
                                &focus,
                            )),
                        ),
                )
                .children(find.error.clone().map(|error| {
                    div()
                        .debug_selector(|| "thread-find-error".into())
                        .child(Label::new(error).size(LabelSize::Small).color(Color::Error))
                }))
                .into_any_element(),
        )
    }
}

/// Text with find's matches in it in the theme's search color, the current one in its active
/// color, as Zed paints them.
pub(crate) fn found_text(
    text: impl Into<SharedString>,
    mut found: Vec<(Range<usize>, bool)>,
    cx: &App,
) -> AnyElement {
    let text = text.into();
    // Text that changed is searched again only in a moment, and what was found in the old one
    // may be past the new one's end.
    found.retain(|(range, _)| text.get(range.clone()).is_some());
    if found.is_empty() {
        return text.into_any_element();
    }
    let colors = cx.theme().colors();
    StyledText::new(text)
        .with_highlights(found.into_iter().map(|(range, is_active)| {
            let color = if is_active {
                colors.search_active_match_background
            } else {
                colors.search_match_background
            };
            (
                range,
                HighlightStyle {
                    background_color: Some(color),
                    ..Default::default()
                },
            )
        }))
        .into_any_element()
}

/// Bounds for a list's autoscroll that leave `position` `MATCH_TOP_OFFSET` below the top of
/// its view, which is `view_height` tall: the list scrolls the least that brings them into
/// view, so bounds as tall as the view put their top at its top.
pub(super) fn scroll_bounds_at_top(position: Point<Pixels>, view_height: Pixels) -> Bounds<Pixels> {
    Bounds::from_corners(
        point(position.x, position.y - MATCH_TOP_OFFSET),
        point(position.x, position.y - MATCH_TOP_OFFSET + view_height),
    )
}
