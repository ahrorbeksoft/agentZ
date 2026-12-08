//! The terminal's find bar, as Zed's terminal search has it: the query, the server's matches,
//! stepping through them, and the bar drawn above the terminal.

use agentz_protocol::terminal::{TerminalMatches, TerminalRange};
use anyhow::Result;
use gpui::{Action, Context, Focusable as _, Window};
use text_input::{TextInput, TextInputEvent};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::{
    DismissFind, FIND_KEY_CONTEXT, Find, FindBar, SelectNextMatch, SelectPreviousMatch,
    TerminalView,
};
use crate::controls::text_field;
use crate::terminal_element::TerminalMode;

impl TerminalView {
    /// The find bar's matches, for the element to highlight.
    pub(crate) fn find_matches(&self) -> &[TerminalRange] {
        self.find_bar
            .as_ref()
            .map_or(&[], |find_bar| find_bar.matches.as_slice())
    }

    /// Opens the find bar, or focuses it, with the selection as the query as Zed seeds it.
    pub(super) fn deploy_find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode != TerminalMode::Scrollable {
            cx.propagate();
            return;
        }
        let selection = self.terminal.read(cx).selection_text(cx);
        let find_bar = self.find_bar.get_or_insert_with(|| {
            let input = cx.new(|cx| TextInput::new("Search…", cx));
            let subscription = cx.subscribe(&input, |this, _, _: &TextInputEvent, cx| {
                this.find(true, cx)
            });
            FindBar {
                input,
                matches: Vec::new(),
                total: 0,
                active: None,
                search: None,
                stale: false,
                seed: None,
                _subscription: subscription,
            }
        });
        find_bar.seed = selection.map(|selection| {
            cx.spawn(async move |this, cx| {
                let Some(text) = selection.await.log_err() else {
                    return;
                };
                if text.is_empty() || text.contains('\n') {
                    return;
                }
                this.update(cx, |this, cx| {
                    if let Some(find_bar) = &this.find_bar {
                        find_bar.input.update(cx, |input, cx| {
                            input.set_text(text, cx);
                            input.select_all_text(cx);
                        });
                    }
                })
                .log_err();
            })
        });
        self.focus_find(&Find, window, cx);
    }

    /// Focuses the query with its text selected, to type over.
    fn focus_find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find_bar) = &self.find_bar else {
            return;
        };
        let input = find_bar.input.clone();
        input.update(cx, |input, cx| input.select_all_text(cx));
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    fn dismiss_find(&mut self, _: &DismissFind, window: &mut Window, cx: &mut Context<Self>) {
        self.find_bar = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Searches for the query; `show` then shows the match Zed would.
    fn find(&mut self, show: bool, cx: &mut Context<Self>) {
        let Some(find_bar) = &mut self.find_bar else {
            return;
        };
        find_bar.stale = false;
        let query = find_bar.input.read(cx).text().to_string();
        if query.is_empty() {
            find_bar.search = None;
            find_bar.matches.clear();
            find_bar.total = 0;
            find_bar.active = None;
            cx.notify();
            return;
        }
        let search = self.terminal.read(cx).find(query, cx);
        find_bar.search = Some(cx.spawn(async move |this, cx| {
            let matches = search.await;
            this.update(cx, |this, cx| this.found(matches, show, cx))
                .log_err();
        }));
    }

    /// Searches again after the output moved on, as Zed does on each of a terminal's
    /// wakeups, one search at a time.
    pub(super) fn find_again(&mut self, cx: &mut Context<Self>) {
        let Some(find_bar) = &mut self.find_bar else {
            return;
        };
        if find_bar.input.read(cx).text().is_empty() {
            return;
        }
        if find_bar.search.is_some() {
            find_bar.stale = true;
        } else {
            self.find(false, cx);
        }
    }

    fn found(&mut self, matches: Result<TerminalMatches>, show: bool, cx: &mut Context<Self>) {
        let Some(find_bar) = &mut self.find_bar else {
            return;
        };
        find_bar.search = None;
        let stale = std::mem::take(&mut find_bar.stale);
        if let Some(matches) = matches.log_err() {
            find_bar.matches = matches.matches;
            find_bar.total = matches.total;
            // The match shown is selected, and its selection moves with the output.
            let selection = self
                .terminal
                .read(cx)
                .frame()
                .and_then(|frame| frame.selection);
            find_bar.active = active_match(&find_bar.matches, selection.map(|s| s.end));
            if show && let Some(index) = find_bar.active {
                let range = find_bar.matches[index];
                self.terminal
                    .update(cx, |terminal, cx| terminal.show_match(range, cx));
            }
            cx.notify();
        }
        if stale {
            self.find(false, cx);
        }
    }

    fn select_next_match(&mut self, _: &SelectNextMatch, _: &mut Window, cx: &mut Context<Self>) {
        self.step_match(true, cx);
    }

    fn select_previous_match(
        &mut self,
        _: &SelectPreviousMatch,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_match(false, cx);
    }

    /// Shows the next or previous match, wrapping around as Zed's search does.
    fn step_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(find_bar) = &mut self.find_bar else {
            return;
        };
        let count = find_bar.matches.len();
        if count == 0 {
            return;
        }
        let index = match find_bar.active {
            Some(index) if forward => (index + 1) % count,
            Some(index) => (index + count - 1) % count,
            None => count - 1,
        };
        find_bar.active = Some(index);
        let range = find_bar.matches[index];
        self.terminal
            .update(cx, |terminal, cx| terminal.show_match(range, cx));
        cx.notify();
    }

    pub(super) fn render_find_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let find_bar = self.find_bar.as_ref()?;
        let has_match = find_bar.active.is_some();
        let has_query = !find_bar.input.read(cx).text().is_empty();
        let found_nothing = has_query && find_bar.search.is_none() && find_bar.matches.is_empty();
        let input_focus = find_bar.input.focus_handle(cx);
        let step_button =
            |id: &'static str, icon: IconName, title: &'static str, action: Box<dyn Action>| {
                let input_focus = input_focus.clone();
                IconButton::new(id, icon)
                    .icon_size(IconSize::Small)
                    .disabled(!has_match)
                    .tooltip(move |_, cx| {
                        Tooltip::for_action_in(title, action.as_ref(), &input_focus, cx)
                    })
            };
        Some(
            h_flex()
                .debug_selector(|| "terminal-find".into())
                .key_context(FIND_KEY_CONTEXT)
                .on_action(cx.listener(Self::focus_find))
                .on_action(cx.listener(Self::select_next_match))
                .on_action(cx.listener(Self::select_previous_match))
                .on_action(cx.listener(Self::dismiss_find))
                .flex_none()
                .w_full()
                .px_2()
                .py_1()
                .gap_2()
                .border_b_1()
                .border_color(cx.theme().colors().border)
                .child(text_field(&find_bar.input, found_nothing, window, cx).flex_1())
                .child(
                    step_button(
                        "terminal-find-previous",
                        IconName::ChevronLeft,
                        "Select Previous Match",
                        SelectPreviousMatch.boxed_clone(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.step_match(false, cx))),
                )
                .child(
                    step_button(
                        "terminal-find-next",
                        IconName::ChevronRight,
                        "Select Next Match",
                        SelectNextMatch.boxed_clone(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.step_match(true, cx))),
                )
                .child(
                    div().min_w(rems_from_px(40_f32)).child(
                        Label::new(find_bar.count())
                            .size(LabelSize::Small)
                            .color(if has_match {
                                Color::Default
                            } else {
                                Color::Disabled
                            }),
                    ),
                )
                .child(
                    IconButton::new("terminal-find-close", IconName::Close)
                        .icon_size(IconSize::Small)
                        .tooltip(move |_, cx| {
                            Tooltip::for_action_in(
                                "Close Search Bar",
                                &DismissFind,
                                &input_focus,
                                cx,
                            )
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dismiss_find(&DismissFind, window, cx)
                        })),
                )
                .into_any_element(),
        )
    }
}

/// The match to show, as Zed's terminal picks it: the first at or after the selection's head,
/// else the last, nearest the prompt.
fn active_match(
    matches: &[TerminalRange],
    selection_head: Option<agentz_protocol::terminal::TerminalPoint>,
) -> Option<usize> {
    let last = matches.len().checked_sub(1)?;
    Some(match selection_head {
        Some(head) => matches
            .iter()
            .position(|range| range.end >= head)
            .unwrap_or(last),
        None => last,
    })
}
