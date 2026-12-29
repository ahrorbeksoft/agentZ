//! The turn rail beside the conversation: a strip per user message, its hover preview,
//! and scrolling to a turn from it.

use agentz_protocol::thread::{Entry, TurnOutline, without_handoff};
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, FontWeight, ListState, MouseMoveEvent, Pixels, Window,
    canvas,
};
use ui::{Tooltip, prelude::*};

use crate::attachment_image::{with_image_names, without_image_links};
use crate::markdown_text::markdown_text;

use super::{AgentView, MAX_CONTENT_WIDTH};

/// Which parts of the turn rail the mouse is over, and the turn it last pointed at.
#[derive(Default)]
pub(super) struct TurnRailHover {
    turn: Option<usize>,
    over_strips: bool,
    over_preview: bool,
    over_buttons: bool,
}

/// Which turns' messages are in view, by their place among the turns, and the turn being
/// read: the first in view, or else the last above the view (t3code's
/// `resolveTimelineMinimapCurrentIndex`).
#[derive(PartialEq)]
pub(super) struct TurnsInView {
    in_view: Vec<bool>,
    current: Option<usize>,
}

impl TurnsInView {
    /// For the turns' messages' rows, as the conversation was last laid out.
    pub(super) fn of(list_state: &ListState, rows: &[usize]) -> Self {
        let mut in_view = Vec::with_capacity(rows.len());
        let mut first_in_view = None;
        let mut last_above = None;
        for (turn, &row) in rows.iter().enumerate() {
            let above = list_state.item_is_above_viewport(row);
            let shown =
                above == Some(false) && list_state.item_is_below_viewport(row) == Some(false);
            if shown && first_in_view.is_none() {
                first_in_view = Some(turn);
            }
            if above == Some(true) {
                last_above = Some(turn);
            }
            in_view.push(shown);
        }
        Self {
            in_view,
            current: first_in_view.or(last_above),
        }
    }
}

impl TurnRailHover {
    fn is_hovered(&self) -> bool {
        self.over_strips || self.over_preview || self.over_buttons
    }

    /// The turn whose preview shows: the one under the mouse, kept while the mouse is on its
    /// preview.
    fn previewed(&self) -> Option<usize> {
        self.turn.filter(|_| self.over_strips || self.over_preview)
    }
}

// The turn rail, t3code's timeline minimap: a strip for each of the user's messages in the
// gutter left of the conversation's text, with Previous and Next turn above and below it.
const TURN_RAIL_MIN_TURNS: usize = 2;
const TURN_STRIP_SPACING: Pixels = px(8.);
/// Past a strip every 5 pixels, neighbouring turns share one (t3code's
/// `TIMELINE_MINIMAP_MIN_MARK_SPACING`).
const TURN_STRIP_MIN_SPACING: Pixels = px(5.);
/// The rail is at most a quarter of the window high (and never under 4 rem), so a long
/// thread's rail stays a short gauge rather than a ladder down the window (the user's word of
/// December 16, 2026).
const TURN_RAIL_MAX_HEIGHT_SHARE: f32 = 0.25;
/// From the conversation's left edge.
const TURN_RAIL_LEFT: Pixels = px(12.);
const TURN_RAIL_MAX_WIDTH: Pixels = px(40.);
/// A gutter this wide shows the rail all the time; a narrower one only under the mouse, as
/// it would cover the text otherwise.
const TURN_RAIL_PERSISTENT_GUTTER: Pixels = px(48.);
/// The buttons are centered 4 pixels into the rail, so they reach this far into it, and a
/// rail narrower than that leaves them out rather than have them cover the text.
const TURN_BUTTON_REACH: Pixels = px(14.);
const TURN_BUTTON_SIZE: Pixels = px(20.);
/// From the rail's left edge.
const TURN_PREVIEW_LEFT: Pixels = px(32.);
const TURN_PREVIEW_WIDTH: Pixels = px(320.);

impl AgentView {
    /// t3code's timeline minimap, in the gutter left of the conversation's text: a strip for
    /// each of the user's messages, bright while it's in view, a preview of the turn under the
    /// mouse, and Previous and Next turn buttons. Shown once there are two turns, all the time
    /// where the gutter is wide and only under the mouse where it's narrow.
    pub(super) fn render_turn_rail(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // A phone held sideways has a margin for it, where it's too thin for a finger.
        if self.is_phone() {
            return None;
        }
        let turns = self.user_turns(cx);
        let count = turns.len();
        if count < TURN_RAIL_MIN_TURNS {
            return None;
        }
        let gutter = turn_rail_gutter(self.conversation_width, window.rem_size());
        let collapsed_width = (gutter.floor() - TURN_RAIL_LEFT).min(TURN_RAIL_MAX_WIDTH);
        // It would cover the text.
        if collapsed_width <= px(0.) {
            return None;
        }
        // Now rather than under the mouse, so a preview shows at once.
        self.thread.update(cx, |thread, cx| thread.load_outline(cx));
        let always_shown = gutter >= TURN_RAIL_PERSISTENT_GUTTER;
        let turn_rows: Vec<usize> = turns.iter().map(|&entry| self.entry_row(entry)).collect();
        let TurnsInView { in_view, current } = TurnsInView::of(&self.list_state, &turn_rows);
        let previewed = self
            .turn_rail_hover
            .previewed()
            .filter(|turn| *turn < count);
        let height = turn_rail_height(count, window.viewport_size().height, window.rem_size());
        let colors = cx.theme().colors();

        // A rail too short for every turn groups neighbours onto one strip; the pointer still
        // resolves single turns.
        let strip_count = strip_count(count, height);
        let mut strip_in_view = vec![false; strip_count];
        for (turn, shown) in in_view.iter().enumerate() {
            strip_in_view[strip_of(turn, count, strip_count)] |= *shown;
        }
        let previewed_strip = previewed.map(|turn| strip_of(turn, count, strip_count));
        let strips = strip_in_view.into_iter().enumerate().map(|(strip, shown)| {
            // t3code's fisheye around the turn under the mouse.
            let distance = previewed_strip.map(|previewed| previewed.abs_diff(strip));
            let width = match distance {
                Some(0) => px(24.),
                Some(1) => px(16.),
                Some(2) => px(10.),
                _ => px(8.),
            };
            let color = if shown {
                colors.text.opacity(0.9)
            } else if distance == Some(0) {
                colors.text_muted.opacity(0.75)
            } else {
                colors.text_muted.opacity(0.35)
            };
            div()
                .debug_selector(move || format!("turn-strip-{strip}"))
                .absolute()
                .left_0()
                .top(turn_offset(strip, strip_count, height) - px(1.))
                .h(px(2.))
                .w(width)
                .rounded_full()
                .bg(color)
        });
        let preview = previewed.map(|turn| {
            let thread = self.thread.read(cx);
            let (message, reply) = turn_preview(thread.entries(), thread.outline(), &turns, turn);
            let card = v_flex()
                .id("turn-preview")
                .debug_selector(|| "turn-preview".into())
                // Over it, the turn stays, and a click doesn't jump.
                .occlude()
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    this.turn_rail_hover.over_preview = *hovered;
                    cx.notify();
                }))
                .w(TURN_PREVIEW_WIDTH)
                .p_3()
                .gap_1()
                .elevation_2(cx)
                .child(
                    Label::new(message)
                        .weight(FontWeight::MEDIUM)
                        .single_line()
                        .truncate(),
                )
                .when_some(reply, |this, reply| {
                    this.child(
                        div()
                            .text_ui(cx)
                            .text_color(colors.text_muted)
                            .line_clamp(3)
                            .child(reply),
                    )
                });
            // The first turn's preview hangs below its strip, the last's above it, and the
            // others' are centered on it.
            div()
                .absolute()
                .left(TURN_PREVIEW_LEFT)
                .top(turn_offset(turn, count, height))
                .h_0()
                .w(TURN_PREVIEW_WIDTH)
                .flex()
                .flex_col()
                .map(|this| match turn {
                    0 => this.justify_start(),
                    turn if turn + 1 == count => this.justify_end(),
                    _ => this.justify_center(),
                })
                .child(card)
        });
        let rail_bounds = self.turn_rail_bounds.clone();
        let strips = div()
            .id("turn-rail")
            .debug_selector(|| "turn-rail".into())
            .relative()
            .h(height)
            // With a preview, the way to it stays on the rail.
            .w(if previewed.is_some() {
                TURN_PREVIEW_LEFT + TURN_PREVIEW_WIDTH
            } else {
                collapsed_width
            })
            .cursor_pointer()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.turn_rail_hover.over_strips = *hovered;
                cx.notify();
            }))
            .on_mouse_move({
                let rail_bounds = rail_bounds.clone();
                cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                    let turn = turn_at(event.position.y, rail_bounds.get(), count);
                    if this.turn_rail_hover.turn != turn {
                        this.turn_rail_hover.turn = turn;
                        cx.notify();
                    }
                })
            })
            .on_click({
                let rail_bounds = rail_bounds.clone();
                let turns = turns.clone();
                cx.listener(move |this, event: &ClickEvent, _, cx| {
                    let turn = turn_at(event.position().y, rail_bounds.get(), count);
                    if let Some(entry) = turn.and_then(|turn| turns.get(turn)) {
                        this.scroll_to_turn(*entry, cx);
                    }
                })
            })
            .child(
                canvas(move |bounds, _, _| rail_bounds.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(12.))
                    .h_full()
                    .w(px(1.))
                    .bg(colors.border.opacity(0.15)),
            )
            .children(strips)
            .children(preview);

        // The buttons would reach past a narrow gutter into the text.
        let buttons_fit = collapsed_width >= TURN_BUTTON_REACH;
        let previous = current
            .and_then(|current| current.checked_sub(1))
            .and_then(|turn| turns.get(turn).copied());
        let next = current.and_then(|current| turns.get(current + 1).copied());
        let previous_button = self.render_turn_button(
            "previous-turn",
            IconName::ChevronUp,
            "Previous Turn",
            buttons_fit.then_some(previous),
            cx,
        );
        let next_button = self.render_turn_button(
            "next-turn",
            IconName::ChevronDown,
            "Next Turn",
            buttons_fit.then_some(next),
            cx,
        );
        // The buttons are centered 4 pixels into the rail.
        let buttons_left = TURN_RAIL_LEFT + px(4.) - TURN_BUTTON_SIZE * 0.5;
        Some(
            v_flex()
                .absolute()
                .top_0()
                .bottom_0()
                .left(buttons_left)
                .items_start()
                .justify_center()
                .gap(px(2.))
                .when(
                    !always_shown && !self.turn_rail_hover.is_hovered(),
                    |this| this.opacity(0.),
                )
                .child(previous_button)
                .child(div().pl(TURN_RAIL_LEFT - buttons_left).child(strips))
                .child(next_button)
                .into_any_element(),
        )
    }

    /// Previous or Next turn, seen only under the mouse, as t3code's. `None` leaves its place
    /// empty; `Some(None)` is a button with no turn to go to.
    fn render_turn_button(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        target: Option<Option<usize>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(target) = target else {
            return div().size(TURN_BUTTON_SIZE).into_any_element();
        };
        div()
            .id(id)
            .debug_selector(move || id.into())
            .size(TURN_BUTTON_SIZE)
            .flex()
            .items_center()
            .justify_center()
            .opacity(0.)
            .hover(|style| style.opacity(1.))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.turn_rail_hover.over_buttons = *hovered;
                cx.notify();
            }))
            .child(
                IconButton::new(id, icon)
                    .icon_size(IconSize::Small)
                    .disabled(target.is_none())
                    .tooltip(Tooltip::text(label))
                    .when_some(target, |this, entry| {
                        this.on_click(
                            cx.listener(move |this, _, _, cx| this.scroll_to_turn(entry, cx)),
                        )
                    }),
            )
            .into_any_element()
    }
}

/// The space left of the conversation's text, for the turn rail: beside the centered column,
/// and the rows' own padding (`px_5`).
fn turn_rail_gutter(conversation_width: Pixels, rem_size: Pixels) -> Pixels {
    (conversation_width - conversation_width.min(MAX_CONTENT_WIDTH)) * 0.5 + rem_size * 1.25
}

/// The rail's height for `count` turns: a strip every 8 pixels, up to a quarter of the
/// window's `viewport_height`.
pub(super) fn turn_rail_height(count: usize, viewport_height: Pixels, rem_size: Pixels) -> Pixels {
    let most = (viewport_height * TURN_RAIL_MAX_HEIGHT_SHARE).max(rem_size * 4.);
    (TURN_STRIP_SPACING * count.saturating_sub(1) as f32)
        .min(most)
        .max(px(1.))
}

/// How many strips fit a rail `height` high for `count` turns (t3code's
/// `resolveTimelineMinimapMarkCount`).
pub(super) fn strip_count(count: usize, height: Pixels) -> usize {
    let capacity = (height / TURN_STRIP_MIN_SPACING).floor() as usize + 1;
    count.min(capacity.max(2))
}

/// The strip nearest a turn's own place on the rail (t3code's
/// `resolveTimelineMinimapMarkIndex`).
pub(super) fn strip_of(turn: usize, count: usize, strips: usize) -> usize {
    if strips >= count || count <= 1 {
        return turn.min(strips.saturating_sub(1));
    }
    ((turn as f32 / (count - 1) as f32) * (strips - 1) as f32).round() as usize
}

/// How far down the turn rail a turn's strip is: the turns spread evenly over it.
fn turn_offset(turn: usize, count: usize, height: Pixels) -> Pixels {
    if count <= 1 {
        return px(0.);
    }
    height * (turn.min(count - 1) as f32 / (count - 1) as f32)
}

/// The turn whose strip is nearest `y` on a rail drawn in `rail` (t3code's
/// `resolveTimelineMinimapIndexFromPointer`).
pub(super) fn turn_at(y: Pixels, rail: Bounds<Pixels>, count: usize) -> Option<usize> {
    if count == 0 || rail.size.height <= px(0.) {
        return None;
    }
    let progress = ((y - rail.top()) / rail.size.height).clamp(0., 1.);
    Some(((progress * (count - 1) as f32).round() as usize).min(count - 1))
}

/// What the turn rail's preview shows of a turn: the user's message, and the agent's last
/// message before the next turn, each as one run of words (t3code's `compactMinimapPreview`).
pub(super) fn turn_preview(
    entries: &[Entry],
    outline: &[TurnOutline],
    turns: &[usize],
    turn: usize,
) -> (SharedString, Option<SharedString>) {
    fn compact(text: &str) -> Option<SharedString> {
        let words: Vec<&str> = text.split_whitespace().collect();
        (!words.is_empty()).then(|| words.join(" ").into())
    }
    let Some(&start) = turns.get(turn) else {
        return ("User message".into(), None);
    };
    // A turn above what's fetched, by the start of its message and reply.
    if let Some(Entry::Unloaded) = entries.get(start)
        && let Some(turn) = outline.iter().find(|turn| turn.entry == start)
    {
        let message = compact(&markdown_text(&with_image_names(&turn.message).0));
        let reply = turn
            .reply
            .as_deref()
            .and_then(|reply| compact(&markdown_text(&without_image_links(reply))));
        return (message.unwrap_or_else(|| "User message".into()), reply);
    }
    let end = turns.get(turn + 1).copied().unwrap_or(entries.len());
    let message = match entries.get(start) {
        Some(Entry::UserMessage(text)) => {
            compact(&markdown_text(&with_image_names(without_handoff(text)).0))
        }
        _ => None,
    };
    let reply = entries
        .get(start + 1..end.max(start + 1))
        .unwrap_or_default()
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::AgentMessage(text) => Some(text),
            _ => None,
        })
        .and_then(|text| compact(&markdown_text(&without_image_links(text))));
    (message.unwrap_or_else(|| "User message".into()), reply)
}
