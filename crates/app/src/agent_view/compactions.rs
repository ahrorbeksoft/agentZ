//! Compactions: the agent folding its context into a summary, as a line between messages that
//! opens to what it kept, or why it failed.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::Compaction;
use gpui::{AnyElement, Bounds, Context, FollowMode, Window, canvas, size};
use ui::prelude::*;

use crate::controls::fold_arrow;
use crate::quick_loading::loading_ring;
use crate::status_marks::render_failed_icon;

use super::AgentView;
use super::divider_line::{divider_icon, divider_label, divider_line, opens_on_click};
use super::long_messages::show_more_button;
use super::rendered_markdown::prose_style;

/// An opened compaction's card: the space around its text, and its border.
const CARD_PADDING_X: Pixels = px(12.);
const CARD_PADDING_Y: Pixels = px(8.);
const CARD_BORDER: Pixels = px(1.);

impl AgentView {
    /// A compaction, where its first update came.
    pub(super) fn render_compaction(
        &self,
        index: usize,
        compaction: &Compaction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let has_details = !compaction.summary.is_empty() || compaction.error.is_some();
        let is_expanded = has_details && self.expanded_compactions.contains(&index);
        // t3code's words for the compaction the agent starts by itself while idle.
        let label = match compaction.status {
            acp::CompactionStatus::InProgress if compaction.idle => {
                "Compacting before the cache expires…"
            }
            acp::CompactionStatus::Completed if compaction.idle => {
                "Auto-compacted before cache expiry"
            }
            acp::CompactionStatus::InProgress => "Compacting context…",
            acp::CompactionStatus::Completed => "Context compacted",
            acp::CompactionStatus::Failed => "Compaction failed",
            acp::CompactionStatus::Cancelled => "Compaction canceled",
            _ => "Context compaction",
        };
        let has_failed = compaction.status == acp::CompactionStatus::Failed;
        let icon = match compaction.status {
            acp::CompactionStatus::InProgress => loading_ring(IconSize::XSmall).into_any_element(),
            acp::CompactionStatus::Failed => render_failed_icon()
                .size(IconSize::XSmall)
                .into_any_element(),
            _ => divider_icon(IconName::Compact).into_any_element(),
        };
        let words = h_flex()
            .flex_none()
            .gap_1p5()
            .child(icon)
            .child(divider_label(label).when(has_failed, |label| label.color(Color::Error)))
            .when(has_details, |words| words.child(fold_arrow(is_expanded)));
        let line = divider_line(words, cx);
        let line = if has_details {
            opens_on_click(
                line,
                ("context-compaction", index),
                cx,
                cx.listener(move |this, _, _, cx| this.toggle_compaction(index, cx)),
            )
            .into_any_element()
        } else {
            line.into_any_element()
        };
        let reveal = (is_expanded && self.revealed_compaction.get() == Some(index))
            .then(|| self.render_compaction_reveal(index));
        v_flex()
            .debug_selector(move || format!("compaction-{index}"))
            .relative()
            .w_full()
            .py_2()
            .gap_1p5()
            .children(reveal)
            .child(
                div()
                    .debug_selector(move || format!("compaction-line-{index}"))
                    .child(line),
            )
            .when(is_expanded, |row| {
                row.child(self.render_compaction_card(index, compaction, window, cx))
            })
            .into_any_element()
    }

    /// What an opened compaction shows under its line. One taller than the view ends in Show
    /// Less, so it closes from its end too.
    fn render_compaction_card(
        &self,
        index: usize,
        compaction: &Compaction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut style = prose_style(window, cx);
        style.paragraph_line_height = rems_from_px(20_f32).into();
        let mut error_style = style.clone();
        error_style.base_text_style.color = Color::Error.color(cx);
        let parts = [
            (!compaction.summary.is_empty()).then_some(((index, 1), style)),
            compaction
                .error
                .is_some()
                .then_some(((index, 2), error_style)),
        ];
        let text_width = self
            .column_width(window)
            .map(|width| width - (CARD_PADDING_X + CARD_BORDER) * 2.);
        let text_size = rems_from_px(13_f32);
        let mut height = (CARD_PADDING_Y + CARD_BORDER) * 2.;
        for (key, style) in parts.iter().flatten() {
            if let Some(width) = text_width {
                height += self
                    .markdown_height(*key, style.clone(), text_size, width, window, cx)
                    .unwrap_or_default();
            }
        }
        let is_tall = height > self.conversation_height;
        div()
            .px_5()
            .child(
                v_flex()
                    .debug_selector(move || format!("compaction-card-{index}"))
                    .w_full()
                    .px(CARD_PADDING_X)
                    .py(CARD_PADDING_Y)
                    .gap_2()
                    .text_size(text_size)
                    .border_1()
                    .border_color(cx.theme().colors().border)
                    .rounded(px(8.))
                    .children(
                        parts
                            .into_iter()
                            .flatten()
                            .filter_map(|(key, style)| self.markdown(key, style, cx)),
                    )
                    .when(is_tall, |card| {
                        card.child(
                            show_more_button(
                                ("compaction-show-less", index),
                                "Show Less",
                                cx.listener(move |this, _, _, cx| {
                                    this.toggle_compaction(index, cx)
                                }),
                            )
                            .debug_selector(move || format!("compaction-show-less-{index}")),
                        )
                    }),
            )
            .into_any_element()
    }

    /// Scrolls a compaction the user just opened into view, once its height is final.
    fn render_compaction_reveal(&self, index: usize) -> impl IntoElement + use<> {
        let revealed = self.revealed_compaction.clone();
        let view_height = self.conversation_height;
        let list_state = self.list_state.clone();
        let followed_tail = self.revealed_compaction_followed_tail.clone();
        let is_last_row = self.entry_row(index) + 1 == self.rows.len() - 1;
        let markdowns = [(index, 1), (index, 2)]
            .into_iter()
            .filter_map(|key| self.markdowns.get(&key).cloned())
            .collect::<Vec<_>>();
        canvas(
            move |bounds, window, cx| {
                // The row's height isn't final until its markdown is parsing no longer.
                let parsed = markdowns.iter().all(|markdown| {
                    let markdown = markdown.read(cx);
                    !markdown.options().defer_parsing && !markdown.is_parsing()
                });
                if !parsed {
                    return;
                }
                if revealed.take().is_some() {
                    let height = bounds.size.height.min(view_height);
                    window.request_autoscroll(Bounds::new(
                        bounds.origin,
                        size(bounds.size.width, height),
                    ));
                    if bounds.size.height <= view_height && is_last_row && followed_tail.get() {
                        window.defer(cx, move |_, _| {
                            list_state.set_follow_mode(FollowMode::Tail);
                        });
                    }
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn toggle_compaction(&mut self, index: usize, cx: &mut Context<Self>) {
        let followed_tail = self.list_state.is_following_tail();
        let was_above_view = self.starts_above_view(index);
        self.hold_scroll_for_toggle();
        if !self.expanded_compactions.remove(&index) {
            self.expanded_compactions.insert(index);
            self.revealed_compaction.set(Some(index));
            self.revealed_compaction_followed_tail.set(followed_tail);
            for key in [(index, 1), (index, 2)] {
                if let Some(markdown) = self.markdowns.get(&key) {
                    markdown.update(cx, |markdown, cx| markdown.ensure_parsed(cx));
                }
            }
        } else if self.revealed_compaction.get() == Some(index) {
            self.revealed_compaction.set(None);
            self.revealed_compaction_followed_tail.set(false);
        }
        self.remeasure_entry(index);
        if was_above_view && !self.expanded_compactions.contains(&index) {
            self.show_closed(index);
        }
        cx.notify();
    }
}
