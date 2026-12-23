//! The list's rows while a thread is dragged, and as it's let go: the cards sliding over to
//! make room, the Pinned and Active labels once the thread is in the other group, the shelves
//! under them, and the list keeping how far it's scrolled through all of it.

use web_time::Instant;

use collections::HashMap;
use gpui::{AnyElement, App, Bounds, Context, FontWeight, ListOffset, Window};
use ui::prelude::*;

use super::card_motion::LeavingCard;
use super::drag::{DRAG_LABEL_HEIGHT, DragItem, DragSection, ThreadDrag};
use super::held_thread::{GHOST_OPACITY, SidebarLine};
use super::shelves::HeaderTone;
use super::sub_rows::sub_rows_height;
use super::thread_list_rows::ThreadListRowKey;
use super::{Shelf, Sidebar};
use crate::machines::{Scope, ThreadKey};
use crate::slide_drag::{eased_progress, slide_offset};

/// Where the cards were drawn as a drag ended, in the list scrolled to its top, for them to
/// slide from there to where they land.
pub(super) struct LetGo {
    tops: HashMap<ThreadKey, Pixels>,
    /// The card held in the list, which fades where it was if it left the cards.
    held: Option<(ThreadKey, Bounds<Pixels>)>,
}

/// The shelves' rows as a drag's labels and places open or close above them, on their way to
/// where they rest.
pub(super) struct ShelvesSlide {
    /// How far from its place each row started.
    from: HashMap<ThreadListRowKey, Pixels>,
    /// When Archived came up for the drag, where the shelf above it is only moving away.
    archived_since: Option<Instant>,
    started: Instant,
}

/// Whether rows are a drag's.
pub(super) fn is_dragged(rows: &[ThreadListRowKey]) -> bool {
    rows.iter()
        .any(|row| matches!(row, ThreadListRowKey::DragThreadPlaceholder(_)))
}

impl Sidebar {
    /// Ends the drag, noting where everything was drawn. What was a label out of the sidebar
    /// fades there.
    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) -> Option<ThreadDrag> {
        let drag = self.thread_drag.take()?;
        let now = cx.background_executor().now();
        if drag.is_outside {
            self.fade_label(SidebarLine::Thread(drag.thread), drag.pointer, now);
        }
        let mut tops = HashMap::default();
        for (index, row) in self.thread_list_row_keys.iter().enumerate() {
            if let ThreadListRowKey::DragCard(key) | ThreadListRowKey::DragThreadPlaceholder(key) =
                row
                && let Some(bounds) = self.thread_list_content_bounds(index)
            {
                let slide = drag
                    .slide
                    .offset(DragItem::Thread(*key), Instant::now(), cx);
                tops.insert(*key, bounds.top() + slide);
            }
        }
        let mut held = None;
        if !drag.is_outside {
            let offset = self.thread_list_offset();
            let top = drag.raised_top(offset, self.thread_list.viewport_bounds(), now, cx);
            tops.insert(drag.thread, top - offset);
            if drag.from != DragSection::Archived {
                let bounds = Bounds::new(
                    gpui::point(drag.left, top),
                    gpui::size(drag.width, drag.height),
                );
                held = Some((drag.thread, bounds));
            }
        }
        self.let_go = Some(LetGo { tops, held });
        Some(drag)
    }

    /// Lists a drag's rows, as it starts, goes on or ends, with the list scrolled as far as it
    /// was, and returns the space that keeps the shelves at the bottom. The list keeps its
    /// place by a row's number, and doesn't know the heights of the rows above it, so the
    /// labels coming or going there would move every card a row or two under the pointer, and
    /// letting go in place would move the thread.
    pub(super) fn sync_dragged_list(
        &mut self,
        rows: &[ThreadListRowKey],
        old_sub_rows: &HashMap<ThreadKey, usize>,
        spacing: Pixels,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        let rem = window.rem_size();
        let now = cx.background_executor().now();
        let scrolled = -self.thread_list_offset();
        let mut measured = HashMap::default();
        let mut card_height = None;
        let mut old_tops = HashMap::default();
        for (index, row) in self.thread_list_row_keys.iter().enumerate() {
            if let Some(bounds) = self.thread_list_content_bounds(index) {
                let height = bounds.size.height;
                measured.insert(*row, height);
                old_tops.insert(*row, bounds.top() + self.shelf_offset(row, cx));
                match row {
                    ThreadListRowKey::Card(key) | ThreadListRowKey::DragCard(key) => {
                        // The cards out of view are as tall, in one scope, but for the lines
                        // under them.
                        let lines = old_sub_rows.get(key).copied().unwrap_or_default();
                        card_height.get_or_insert(height - sub_rows_height(lines, rem));
                    }
                    _ => {}
                }
            }
        }
        let shows_all = self.machines.read(cx).scope(cx) == Scope::All;
        let estimated = |row| self.estimated_row_height(row, rem, shows_all);
        let mut heights: Vec<Pixels> = rows
            .iter()
            .map(|row| match row {
                ThreadListRowKey::ShelfSpacing => px(0.),
                ThreadListRowKey::DragThreadPlaceholder(_) => estimated(*row),
                ThreadListRowKey::Card(key) | ThreadListRowKey::DragCard(key) => card_height
                    .map_or_else(
                        || estimated(*row),
                        |height| height + self.sub_rows_height_of(*key, rem),
                    ),
                _ => measured
                    .get(row)
                    .copied()
                    .unwrap_or_else(|| estimated(*row)),
            })
            .collect();
        // From the heights just drawn, so the shelves stay where they are to the pixel rather
        // than settle there a frame later.
        let spacing = match self.thread_list_frame.get() {
            Some(frame) => {
                let content = heights.iter().fold(px(0.), |sum, height| sum + *height);
                (frame.size.height - rem * 0.75 - content).max(px(0.))
            }
            None => spacing,
        };
        if let Some(index) = rows
            .iter()
            .position(|row| *row == ThreadListRowKey::ShelfSpacing)
        {
            heights[index] = spacing;
        }

        let list = &self.thread_list;
        list.splice(0..list.item_count(), 0);
        let mut top = px(0.);
        let mut scroll_top = None;
        let mut card_tops = Vec::new();
        let mut is_shelf = false;
        let mut shelf_slides = HashMap::default();
        let mut last_slide = px(0.);
        // The list's padding, where its first row starts.
        let first_top = list.viewport_bounds().top() + rem * 0.25;
        for (index, (row, height)) in rows.iter().zip(heights).enumerate() {
            list.splice_with_size_hint(index..index, 1, gpui::size(px(0.), height));
            if scroll_top.is_none() && top + height > scrolled {
                scroll_top = Some(ListOffset {
                    item_ix: index,
                    offset_in_item: scrolled - top,
                });
            }
            match row {
                ThreadListRowKey::Card(key) => card_tops.push((*key, first_top + top)),
                ThreadListRowKey::ShelfGap => is_shelf = true,
                // It measures where the shelves rest, not where they're drawn meanwhile.
                ThreadListRowKey::ListEnd => is_shelf = false,
                _ => {}
            }
            if is_shelf {
                let from = match old_tops.get(row) {
                    Some(old_top) => *old_top - (first_top + top),
                    // The held card's place opens under its shelf's header, and goes with it.
                    None if *row == ThreadListRowKey::WorkingCardPlaceholder => last_slide,
                    None => px(0.),
                };
                if from.abs() > px(0.5) {
                    shelf_slides.insert(*row, from);
                }
                last_slide = from;
            }
            top += height;
        }
        list.scroll_to(scroll_top.unwrap_or(ListOffset {
            item_ix: rows.len(),
            offset_in_item: px(0.),
        }));

        let slides = !cx.reduce_motion();
        let has_archived =
            |rows: &[ThreadListRowKey]| rows.contains(&ThreadListRowKey::ArchivedHeader);
        let archived_since = if has_archived(&self.thread_list_row_keys) {
            self.shelves_slide
                .take()
                .and_then(|slide| slide.archived_since)
        } else {
            has_archived(rows).then_some(now)
        };
        self.shelves_slide = slides.then_some(ShelvesSlide {
            from: shelf_slides,
            archived_since,
            started: now,
        });
        if !is_dragged(rows)
            && let Some(let_go) = self.let_go.take()
            && slides
        {
            self.settle_cards(let_go, &card_tops, now);
        }
        spacing
    }

    /// The cards slide from where they were as the drag ended to where they landed.
    fn settle_cards(&mut self, let_go: LetGo, landed: &[(ThreadKey, Pixels)], now: Instant) {
        for (key, top) in landed {
            if let Some(old_top) = let_go.tops.get(key)
                && *old_top != *top
            {
                self.card_motion.slide(*key, *old_top - *top, now);
            }
        }
        if let Some((key, mut bounds)) = let_go.held
            && landed.iter().all(|(card, _)| *card != key)
            && let Some(frame) = self.thread_list_frame.get()
        {
            bounds.origin -= frame.origin;
            self.card_motion.leaving.push(LeavingCard {
                key,
                bounds,
                started: now,
            });
        }
    }

    /// How far a shelf's row is drawn from its place, as labels and places open or close above
    /// it. Each has its own way to go: the Working shelf moves up as its held card's place
    /// comes back to it, and Archived under it stays.
    pub(super) fn shelf_offset(&self, row: &ThreadListRowKey, cx: &App) -> Pixels {
        let now = cx.background_executor().now();
        self.shelves_slide
            .as_ref()
            .and_then(|slide| Some(slide_offset(*slide.from.get(row)?, slide.started, now)))
            .unwrap_or_default()
    }

    /// How opaque a shelf's row is: Archived fades in as it comes up for a drag.
    pub(super) fn shelf_opacity(&self, row: &ThreadListRowKey, cx: &App) -> f32 {
        self.shelves_slide
            .as_ref()
            .filter(|_| *row == ThreadListRowKey::ArchivedHeader)
            .and_then(|slide| slide.archived_since)
            .map_or(1., |since| {
                eased_progress(since, cx.background_executor().now())
            })
    }

    pub(super) fn render_drag_row(
        &self,
        item: DragItem,
        row: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(drag) = self.thread_drag.as_ref() else {
            return row;
        };
        let target = drag.target();
        let now = cx.background_executor().now();
        let shown = drag.labels_shown(now, cx);
        let row = match item {
            DragItem::PinnedLabel | DragItem::ActiveLabel => {
                if shown < 1. {
                    window.request_animation_frame();
                }
                let (label, section) = if item == DragItem::PinnedLabel {
                    ("Pinned", DragSection::Pinned)
                } else {
                    ("Active", DragSection::Active)
                };
                // It comes up as the cards slide off its place.
                div()
                    .opacity(shown)
                    .child(render_drag_label(label, target == Some(section), cx))
                    .into_any_element()
            }
            DragItem::Thread(key) if key == drag.thread => {
                let height = drag.slide.length(item);
                div()
                    .debug_selector(|| "dragged-thread-place".into())
                    .flex_none()
                    .h(height)
                    .relative()
                    .when(height > px(0.), |place| {
                        place
                            .children(self.render_ghost(drag, window, cx))
                            // Its lines wait where it would land.
                            .child(div().absolute().left_0().right_0().bottom_0().child(row))
                    })
                    .into_any_element()
            }
            DragItem::Thread(_) => row,
        };
        let offset = drag.slide.offset(item, Instant::now(), cx);
        if offset != px(0.) {
            window.request_animation_frame();
        }
        div().relative().top(offset).child(row).into_any_element()
    }

    /// The held thread's own card or row in its place, faint, while it's out of the sidebar.
    pub(super) fn render_ghost(
        &self,
        drag: &ThreadDrag,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = drag.shape.label(cx.background_executor().now(), cx);
        if !drag.is_outside || shown <= 0. {
            return None;
        }
        if shown < 1. {
            window.request_animation_frame();
        }
        let store = self.store(drag.thread.machine, cx)?;
        let thread = store.read(cx).thread(drag.thread.thread)?.clone();
        let row = if drag.from == DragSection::Archived {
            self.render_slim_row(&store, thread, Shelf::Archived, Some(None), cx)
        } else {
            let project = store.read(cx).project(thread.project_id).cloned();
            let card = self.render_thread_card(&store, thread, project, Some(None), None, cx);
            div().py_0p5().child(card).into_any_element()
        };
        Some(
            div()
                .opacity(GHOST_OPACITY * shown)
                .child(row)
                .into_any_element(),
        )
    }
}

/// t3code's drag boundary: "Pinned" over the pinned cards or "Active" over the rest, with a
/// rule, open while a thread dragged from another group is among the cards.
fn render_drag_label(label: &'static str, is_target: bool, cx: &App) -> AnyElement {
    let tone = if is_target {
        HeaderTone::Accent
    } else {
        HeaderTone::Emphasized
    };
    let (color, rule_color) = tone.colors(cx);
    h_flex()
        .debug_selector(move || format!("drag-label-{label}"))
        .h(DRAG_LABEL_HEIGHT)
        .mx_0p5()
        .px_2()
        .gap_2()
        .child(
            Label::new(label)
                .size(LabelSize::Small)
                .weight(FontWeight::MEDIUM)
                .color(color),
        )
        .child(div().flex_1().h_px().bg(rule_color))
        .into_any_element()
}
