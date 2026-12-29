//! A long message of the user's own, cut to its first lines with "Show Full Message" under it
//! (`design/december-29`, topic 12.1), so the reply isn't far below. Its height is known only
//! once it's laid out, so its text is laid out by itself first, at the width it's about to get:
//! the row then has its final height the first time the list measures it, and nothing jumps
//! while an old thread opens.

use agentz_protocol::thread::Entry;
use gpui::{
    AnyElement, App, AvailableSpace, ClickEvent, Context, ElementId, EntityId, ListOffset, Pixels,
    Window, linear_color_stop, linear_gradient, size,
};
use markdown::MarkdownStyle;
use ui::prelude::*;

use crate::animated_height::animated_height;

use super::messages::{message_motion_key, user_message_background};
use super::{AgentView, MAX_CONTENT_WIDTH, MarkdownKey};

/// A message is cut when it's taller than this many lines. One a little over what's shown isn't,
/// so opening always shows something worth it.
const MOST_LINES: f32 = 16.;
/// The lines a cut message shows.
const SHOWN_LINES: f32 = 12.;
/// How much of the last shown lines fades out.
const FADE_HEIGHT: Pixels = px(56.);
/// Text this short, on this few lines, is never taller than a message that isn't cut.
const SHORT_BYTES: usize = 200;
const SHORT_LINES: usize = 5;

/// A markdown's height, and what it was laid out with.
pub(super) struct MeasuredText {
    markdown: EntityId,
    source_length: usize,
    width: Pixels,
    line_height: Pixels,
    pub(super) height: Pixels,
}

/// "Show Full Message" and "Show Less", at the left edge of the text it opens the rest of.
pub(super) fn show_more_button(
    id: impl Into<ElementId>,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    // The button has 4 px of its own at each side.
    h_flex().flex_none().self_start().ml(px(-4.)).child(
        Button::new(id, label)
            .style(ButtonStyle::Transparent)
            .label_size(LabelSize::Small)
            .color(Color::Muted)
            .tab_index(0_isize)
            .on_click(on_click),
    )
}

impl AgentView {
    /// What's inside the bubble of a message the user wrote: its text, cut if it's long, with
    /// what opens it. `sides` is the bubble's space at its sides, `share` the part of the column
    /// it takes at most.
    pub(super) fn render_own_message(
        &self,
        index: usize,
        text: Div,
        style: MarkdownStyle,
        share: f32,
        sides: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let line_height = line_height(&style, window);
        let height = self
            .column_width(window)
            .filter(|_| self.may_be_long(index, cx))
            .and_then(|column| {
                let text_size = if self.is_phone() {
                    self.message_text_size()
                } else {
                    TextSize::default().rems(cx)
                };
                let width = column * share - sides;
                self.markdown_height((index, 0), style, text_size, width, window, cx)
            });
        if height.is_none_or(|height| height <= line_height * MOST_LINES) {
            return text.into_any_element();
        }
        let is_open = self.expanded_messages.contains(&index);
        let background = user_message_background(cx);
        v_flex()
            .child(
                div()
                    .debug_selector(move || format!("long-message-{index}"))
                    .relative()
                    .child(
                        animated_height(
                            ("long-message-motion", index),
                            self.content_motion(&message_motion_key(index), is_open),
                            text,
                        )
                        .closed_height(line_height * SHOWN_LINES),
                    )
                    .when(!is_open, |cut| {
                        cut.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .right_0()
                                .h(FADE_HEIGHT)
                                .bg(linear_gradient(
                                    180.,
                                    linear_color_stop(background.opacity(0.), 0.),
                                    linear_color_stop(background, 1.),
                                )),
                        )
                    }),
            )
            .child(
                show_more_button(
                    ("show-full-message", index),
                    if is_open {
                        "Show Less"
                    } else {
                        "Show Full Message"
                    },
                    cx.listener(move |this, _, _, cx| this.toggle_long_message(index, cx)),
                )
                .debug_selector(move || format!("show-full-message-{index}"))
                .mt_1(),
            )
            .into_any_element()
    }

    /// The width a row's own content gets, less the 20 px at each side that every row has. None
    /// before the conversation was first laid out.
    pub(super) fn column_width(&self, window: &Window) -> Option<Pixels> {
        let width = self.row_width.get();
        if width <= px(0.) {
            return None;
        }
        let row = if self.is_phone() {
            // Its rows are pulled 6 px wider at each side ([`Self::render_conversation_row`]).
            width + px(12.)
        } else {
            width.min(MAX_CONTENT_WIDTH)
        };
        Some(row - rems(1.25).to_pixels(window.rem_size()) * 2.)
    }

    /// How tall a markdown is at a width and the size its container gives its text, laid out by
    /// itself. None while it isn't parsed yet:
    /// its row is measured again once it is.
    pub(super) fn markdown_height(
        &self,
        key: MarkdownKey,
        style: MarkdownStyle,
        text_size: Rems,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Pixels> {
        let markdown = self.markdowns.get(&key)?.clone();
        let source_length = markdown.read(cx).source().len();
        let line_height = line_height(&style, window);
        if let Some(measured) = self.measured_texts.borrow().get(&key)
            && measured.markdown == markdown.entity_id()
            && measured.source_length == source_length
            && measured.width == width
            && measured.line_height == line_height
        {
            return Some(measured.height);
        }
        // Pictures aren't lines of text, so they're left out of it.
        let text = self
            .markdown(key, style, cx)?
            .image_renderer(|_, _, _| div().into_any_element());
        // An id of its own, so it has nothing to do with the one that's drawn.
        let mut element = div()
            .id(("measured-text", key.0))
            .w(width)
            .text_size(text_size)
            .child(text)
            .into_any_element();
        let height = element
            .layout_as_root(
                size(AvailableSpace::Definite(width), AvailableSpace::MinContent),
                window,
                cx,
            )
            .height;
        let is_parsed = {
            let markdown = markdown.read(cx);
            !markdown.options().defer_parsing && !markdown.is_parsing()
        };
        if !is_parsed {
            return None;
        }
        self.measured_texts.borrow_mut().insert(
            key,
            MeasuredText {
                markdown: markdown.entity_id(),
                source_length,
                width,
                line_height,
                height,
            },
        );
        Some(height)
    }

    /// Whether the message's text could be tall enough to be cut, so a short one isn't laid out
    /// twice.
    pub(super) fn may_be_long(&self, index: usize, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        let is_message = match thread.entries().get(index) {
            Some(entry) => matches!(entry, Entry::UserMessage(_)),
            // The first message, waiting for its workspace, is drawn as its entry will be.
            None => index == thread.entries().len() && thread.workspace_setup().is_some(),
        };
        is_message
            && self.markdowns.get(&(index, 0)).is_some_and(|markdown| {
                let source = markdown.read(cx).source();
                source.len() > SHORT_BYTES || source.lines().count() > SHORT_LINES
            })
    }

    fn toggle_long_message(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.expanded_messages.contains(&index) && self.starts_above_view(index) {
            self.expanded_messages.remove(&index);
            self.remeasure_entry(index);
            self.show_closed(index);
            cx.notify();
            return;
        }
        self.toggle_message(index, cx);
        if self.entry_rows.get(index).is_none() {
            // The one waiting for its workspace is in the tail.
            self.remeasure_tail();
        }
    }

    /// Whether the conversation is scrolled to inside the entry's row, past its start.
    pub(super) fn starts_above_view(&self, index: usize) -> bool {
        let top = self.list_state.logical_scroll_top();
        self.entry_rows.get(index) == Some(&top.item_ix) && top.offset_in_item > px(0.)
    }

    /// Goes to the start of what was just closed from far down. It's shorter than what was
    /// scrolled past, so the conversation would land somewhere in what follows.
    pub(super) fn show_closed(&self, index: usize) {
        self.hold_scroll_for_toggle();
        self.list_state.scroll_to(ListOffset {
            item_ix: self.entry_row(index),
            offset_in_item: px(0.),
        });
    }
}

fn line_height(style: &MarkdownStyle, window: &Window) -> Pixels {
    style
        .paragraph_line_height
        .to_pixels(style.base_text_style.font_size, window.rem_size())
        .round()
}
