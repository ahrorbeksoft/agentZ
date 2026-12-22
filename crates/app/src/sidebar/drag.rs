//! Dragging threads in the sidebar, as t3code's does: a card or an archived row held above the
//! list and slid among the cards or onto Archived, and what letting go pins, unpins, archives or
//! unarchives, with the new order it writes.

use std::cell::Cell;
use std::cmp::Ordering;
use std::rc::Rc;

use collections::HashMap;
use gpui::{
    AnyElement, App, Bounds, Context, DragMoveEvent, FontWeight, ListOffset, MouseButton, Point,
    Window, anchored, deferred,
};
use projects::{Thread, ThreadOrder, ThreadSection, order_key};
use ui::prelude::*;

use super::shelves::HeaderTone;
use super::thread_list_rows::{ThreadListRowKey, is_working_card};
use super::{ARCHIVED_ROW_HEIGHT, Shelf, Sidebar};
use crate::machines::{MachineId, Scope, ThreadKey, by_latest_activity};
use crate::slide_drag::{
    DRAG_SCROLL_STEP, SlideDrag, drag_scroll_direction, render_raised_rows, scroll_while_held,
};

/// How tall the Pinned and Active labels open while a thread is dragged (t3code's
/// `SIDEBAR_DRAG_LABEL_HEIGHT`).
pub(super) const DRAG_LABEL_HEIGHT: Pixels = px(24.);

/// How far past the sidebar's edge a held thread still moves in it: a hand moving a card up
/// or down drifts sideways.
pub(super) const DRAG_SLACK: Pixels = px(24.);

/// A thread card or archived row being dragged. The sidebar draws it raised (`ThreadDrag`), so
/// nothing is drawn under the pointer. A composer it's dropped on mentions it.
#[derive(Clone)]
pub(crate) struct DraggedThread {
    pub(crate) thread: ThreadKey,
    /// Set by a drop outside the sidebar that takes the thread, so letting go there doesn't
    /// also pin, archive or move it.
    taken: Rc<Cell<bool>>,
    /// Where the pointer last was over a place outside the sidebar that takes threads.
    over_target: Rc<Cell<Option<Point<Pixels>>>>,
}

impl DraggedThread {
    pub(super) fn new(thread: ThreadKey) -> Self {
        Self {
            thread,
            taken: Rc::default(),
            over_target: Rc::default(),
        }
    }

    /// For the `on_drag_move` of a place that takes threads: near the sidebar's edge, the
    /// place under the pointer has the thread, and the sidebar lets it go.
    pub(crate) fn held_over(event: &DragMoveEvent<Self>, _: &mut Window, cx: &mut App) {
        let position = event.event.position;
        if event.bounds.contains(&position) {
            event.drag(cx).over_target.set(Some(position));
        }
    }

    /// The thread was dropped where something else takes it.
    pub(crate) fn take(&self) {
        self.taken.set(true);
    }
}

impl Render for DraggedThread {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// Where a dragged thread is from, or would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DragSection {
    Pinned,
    Active,
    Archived,
}

impl DragSection {
    /// Where a thread is.
    fn of(thread: &Thread) -> Self {
        if thread.archived_at.is_some() {
            Self::Archived
        } else if thread.is_pinned() {
            Self::Pinned
        } else {
            Self::Active
        }
    }
}

/// What letting go of a dragged thread does, which its badge says (t3code's drop verb).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DropVerb {
    Pin,
    Unpin,
    Archive,
    Unarchive,
}

impl DropVerb {
    /// Nothing when the thread lands where it was.
    fn between(from: DragSection, to: DragSection) -> Option<Self> {
        match (from, to) {
            (DragSection::Pinned, DragSection::Pinned)
            | (DragSection::Active, DragSection::Active)
            | (DragSection::Archived, DragSection::Archived) => None,
            (DragSection::Active | DragSection::Archived, DragSection::Pinned) => Some(Self::Pin),
            (DragSection::Pinned, DragSection::Active) => Some(Self::Unpin),
            (DragSection::Archived, DragSection::Active) => Some(Self::Unarchive),
            (DragSection::Pinned | DragSection::Active, DragSection::Archived) => {
                Some(Self::Archive)
            }
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Pin => "Pin",
            Self::Unpin => "Unpin",
            Self::Archive => "Archive",
            Self::Unarchive => "Unarchive",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Pin => IconName::Pin,
            Self::Unpin => IconName::Unpin,
            Self::Archive => IconName::Archive,
            Self::Unarchive => IconName::Undo,
        }
    }
}

/// What slides along the cards while a thread is dragged: the cards, and the labels that open
/// above the pinned ones and the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum DragItem {
    PinnedLabel,
    ActiveLabel,
    Thread(ThreadKey),
}

/// A thread card, or an archived thread's row, held while dragged up and down the cards or
/// onto Archived, as t3code's sidebar does.
pub(super) struct ThreadDrag {
    pub(super) thread: ThreadKey,
    from: DragSection,
    /// An agent CLI's card only moves among the unpinned cards: terminals aren't pinned or
    /// archived.
    pub(super) is_agent_cli: bool,
    /// When the unpinned cards keep the latest active first, where the thread goes among them,
    /// as they can't be arranged by hand then.
    time_index: Option<usize>,
    /// The pinned cards and the rest in the order shown when the drag started.
    pinned: Vec<ThreadKey>,
    active: Vec<ThreadKey>,
    /// The threads in the Working shelf as the drag started, the held one too when it's from
    /// there. It keeps them while the thread is held, whatever their agents do meanwhile, so
    /// no card comes or goes under it.
    pub(super) working: Vec<ThreadKey>,
    /// The thread's card or row height, with the space around it.
    pub(super) height: Pixels,
    /// The pointer, wherever it is in the window.
    pointer: Point<Pixels>,
    /// Whether the pointer is out of the sidebar, where letting go changes nothing in it: the
    /// cards, the held one too, are back where they were as the drag started.
    is_outside: bool,
    /// Where the thread's card or row was picked up in the list scrolled to its top, and its
    /// place in the order then.
    start_top: Pixels,
    start_index: usize,
    /// For a thread from Archived or the Working shelf, the shelf's header in the list
    /// scrolled to its top as the drag started. The labels opening can push the header under
    /// the pointer, and the thread hasn't left the shelf by that.
    shelf_top: Option<Pixels>,
    /// Whether the thread is still over the shelf it's from, where its place stays open. Its
    /// place among the cards opens once it leaves.
    pub(super) over_own_shelf: bool,
    /// Whether the pointer is on the Archived header or under it.
    pub(super) over_archived: bool,
    /// The cards' top in the list scrolled to its top, where the Pinned label opens.
    top: Pixels,
    /// How far the labels opening moved the card's place down. It stays under the pointer, so
    /// its place is held this far below it, as in t3code.
    bias: Pixels,
    left: Pixels,
    width: Pixels,
    pub(super) slide: SlideDrag<DragItem>,
    /// The dragged thread's marks: [`DraggedThread::take`] and [`DraggedThread::held_over`].
    taken: Rc<Cell<bool>>,
    over_target: Rc<Cell<Option<Point<Pixels>>>>,
}

impl ThreadDrag {
    fn item(&self) -> DragItem {
        DragItem::Thread(self.thread)
    }

    fn index(&self, item: DragItem) -> usize {
        self.slide
            .order
            .iter()
            .position(|candidate| *candidate == item)
            .unwrap_or_default()
    }

    /// The Active label's place in the order without the dragged thread.
    fn active_label_index(&self) -> usize {
        let label = self.index(DragItem::ActiveLabel);
        if self.index(self.item()) < label {
            label - 1
        } else {
            label
        }
    }

    /// The section it would land in, if any: letting go outside the sidebar, or over the
    /// Working shelf it's from, leaves the thread as it was.
    pub(super) fn target(&self) -> Option<DragSection> {
        if self.is_outside {
            None
        } else if self.over_archived {
            Some(DragSection::Archived)
        } else if self.over_own_shelf {
            None
        } else if self.index(self.item()) < self.index(DragItem::ActiveLabel) {
            Some(DragSection::Pinned)
        } else {
            Some(DragSection::Active)
        }
    }

    fn verb(&self) -> Option<DropVerb> {
        DropVerb::between(self.from, self.target()?)
    }

    /// Whether `pointer`, in the list scrolled by `offset`, is over the shelf the thread is
    /// from.
    fn is_over_own_shelf(&self, pointer: Pixels, offset: Pixels) -> bool {
        self.shelf_top.is_some_and(|top| pointer >= top + offset)
    }

    /// The held card's or row's top, with the list scrolled by `offset`.
    fn raised_top(&self, offset: Pixels) -> Pixels {
        if self.is_outside {
            self.start_top + offset
        } else {
            self.slide.held_start()
        }
    }

    /// Opens the place among the cards of a thread that has left the shelf it's from, or
    /// closes it over that shelf.
    fn open_place(&mut self) {
        if self.shelf_top.is_some() {
            let length = if self.over_own_shelf {
                px(0.)
            } else {
                self.height
            };
            self.slide.set_length(self.item(), length);
        }
    }

    /// Puts every card back where it was as the drag started.
    fn put_back(&mut self) {
        self.over_own_shelf = self.shelf_top.is_some();
        self.over_archived = self.from == DragSection::Archived;
        self.open_place();
        self.slide.move_to(self.start_index);
    }

    /// The threads of a section in the order shown.
    pub(super) fn shown(&self, section: DragSection) -> Vec<ThreadKey> {
        let label = self.index(DragItem::ActiveLabel);
        let items = match section {
            DragSection::Pinned => &self.slide.order[..label],
            DragSection::Active => &self.slide.order[label + 1..],
            DragSection::Archived => &[],
        };
        items
            .iter()
            .filter_map(|item| match item {
                DragItem::Thread(key) => Some(*key),
                _ => None,
            })
            .collect()
    }

    /// Where the dragged thread's start crosses from the pinned cards to the rest: halfway
    /// down the Active label, with the thread just above it.
    fn boundary(&self) -> Pixels {
        let item = self.item();
        let label = self.index(DragItem::ActiveLabel);
        let before = self.slide.order[..label]
            .iter()
            .filter(|candidate| **candidate != item)
            .fold(px(0.), |length, candidate| {
                length + self.slide.length(*candidate)
            });
        before + self.slide.length(DragItem::ActiveLabel) / 2.
    }

    /// Moves the thread where the pointer holds it, `offset` being the list's scroll: among
    /// the pinned cards or the rest, never above the Pinned label, and in the order the rest
    /// keep when they keep one of their own.
    fn arrange(&mut self, offset: Pixels) {
        let item = self.item();
        self.open_place();
        let label = self.slide.length(DragItem::PinnedLabel);
        let total = self
            .slide
            .order
            .iter()
            .fold(px(0.), |length, item| length + self.slide.length(*item));
        let last = (total - self.slide.length(item)).max(label);
        let boundary = self.boundary();
        let mut start =
            (self.slide.held_start() - (self.top + offset) + self.bias).clamp(label, last);
        if self.is_agent_cli {
            start = start.max(boundary);
        }
        match self.time_index {
            Some(time_index) if self.is_agent_cli || start > boundary => {
                self.slide
                    .move_to(self.active_label_index() + 1 + time_index);
            }
            Some(_) => {
                // Among the pinned cards, it comes in at their end and moves up from there.
                if self.index(item) > self.index(DragItem::ActiveLabel) {
                    self.slide.move_to(self.active_label_index());
                }
                self.slide.reorder(start.min(boundary));
            }
            None => self.slide.reorder(start),
        }
    }
}

impl Sidebar {
    /// Lists a drag's rows, as it starts, goes on or ends, with the list scrolled as far as it
    /// was. The list keeps its place by a row's number, and doesn't know the heights of the
    /// rows above it, so the labels coming or going there would move every card a row or two
    /// under the pointer, and letting go in place would move the thread.
    pub(super) fn sync_dragged_list(
        &self,
        rows: &[ThreadListRowKey],
        spacing: Pixels,
        window: &Window,
        cx: &App,
    ) {
        let scrolled = -self.thread_list_offset();
        let mut measured = HashMap::default();
        let mut card_height = None;
        for (index, row) in self.thread_list_row_keys.iter().enumerate() {
            if let Some(bounds) = self.thread_list_content_bounds(index) {
                let height = bounds.size.height;
                measured.insert(*row, height);
                if let ThreadListRowKey::Card(_) | ThreadListRowKey::DragCard(_) = row {
                    // The cards out of view are as tall, in one scope.
                    card_height.get_or_insert(height);
                }
            }
        }
        let shows_all = self.machines.read(cx).scope(cx) == Scope::All;
        let estimated = |row| self.estimated_row_height(row, window.rem_size(), shows_all);
        let heights = rows.iter().map(|row| match row {
            ThreadListRowKey::ShelfSpacing => spacing,
            ThreadListRowKey::DragThreadPlaceholder(_) => estimated(*row),
            ThreadListRowKey::Card(_) | ThreadListRowKey::DragCard(_) => {
                card_height.unwrap_or_else(|| estimated(*row))
            }
            _ => measured
                .get(row)
                .copied()
                .unwrap_or_else(|| estimated(*row)),
        });
        let list = &self.thread_list;
        list.splice(0..list.item_count(), 0);
        let mut top = px(0.);
        let mut scroll_top = None;
        for (index, height) in heights.enumerate() {
            list.splice_with_size_hint(index..index, 1, gpui::size(px(0.), height));
            if scroll_top.is_none() && top + height > scrolled {
                scroll_top = Some(ListOffset {
                    item_ix: index,
                    offset_in_item: scrolled - top,
                });
            }
            top += height;
        }
        list.scroll_to(scroll_top.unwrap_or(ListOffset {
            item_ix: rows.len(),
            offset_in_item: px(0.),
        }));
    }

    /// The list's scroll in ScrollHandle's terms: negative as the content moves up.
    pub(super) fn thread_list_offset(&self) -> Pixels {
        self.thread_list.scroll_px_offset_for_scrollbar().y
    }

    /// A row's bounds in the list's content coordinates, as ScrollHandle reported them.
    /// GPUI's list reports window coordinates instead, so the current scroll is put back.
    pub(super) fn thread_list_content_bounds(&self, index: usize) -> Option<gpui::Bounds<Pixels>> {
        let mut bounds = self.thread_list.bounds_for_item(index)?;
        bounds.origin.y -= self.thread_list_offset();
        Some(bounds)
    }

    /// The thread held, until it's let go, wherever that is.
    pub(crate) fn held_thread(&self, cx: &App) -> Option<ThreadKey> {
        self.thread_drag
            .as_ref()
            .filter(|_| cx.has_active_drag())
            .map(|drag| drag.thread)
    }

    /// Where the Archived header is in the window. It isn't drawn while the list is scrolled
    /// far into the rows under it, and the whole list is then under it.
    fn archived_header_top(&self) -> Option<Pixels> {
        self.archived_top.get().or_else(|| {
            let index = self
                .thread_list_row_keys
                .iter()
                .position(|row| *row == ThreadListRowKey::ArchivedHeader)?;
            (index < self.thread_list.logical_scroll_top().item_ix)
                .then(|| self.thread_list.viewport_bounds().top())
        })
    }

    /// Picks up a thread's card, or an archived thread's row held `row_grab` down from its
    /// top, as the list last drew them.
    pub(super) fn start_thread_drag(
        &mut self,
        dragged: &DraggedThread,
        position: Point<Pixels>,
        row_grab: Option<Pixels>,
        rem: Pixels,
        cx: &mut Context<Self>,
    ) {
        let key = dragged.thread;
        let pointer = position.y;
        let Some(thread) = self
            .store(key.machine, cx)
            .and_then(|store| store.read(cx).thread(key.thread).cloned())
        else {
            return;
        };
        let from = DragSection::of(&thread);
        // The cards among which it moves: the Working shelf's stay there, and one dragged
        // from it comes in at the end of the rest, as an archived row does.
        let folds_working = self.folds_working_threads(cx);
        let mut from_working = false;
        let mut working = Vec::new();
        let mut cards: Vec<(ThreadKey, Thread)> = Vec::new();
        for (store, card) in self.shown_cards(cx) {
            let card_key = ThreadKey {
                machine: store.read(cx).machine(),
                thread: card.id,
            };
            let in_shelf =
                folds_working && is_working_card(&card, store.read(cx).thread_status(card.id));
            if in_shelf {
                from_working |= card_key == key;
                working.push(card_key);
            } else {
                cards.push((card_key, card));
            }
        }
        // Each card's row as the list last drew it: drafts, or the Working shelf, can come
        // before or among them.
        let row_bounds = |key: ThreadListRowKey| {
            self.thread_list_row_keys
                .iter()
                .position(|row| *row == key)
                .and_then(|index| self.thread_list_content_bounds(index))
        };
        let bounds = |card_key: ThreadKey| row_bounds(ThreadListRowKey::Card(card_key));
        let card_bounds: Vec<_> = cards
            .iter()
            .map(|(card_key, _)| bounds(*card_key))
            .collect();
        // Cards off screen aren't measured in the virtual list. They are the same height in
        // one scope, so the measured card the drag starts from stands in for them.
        let reference = cards
            .iter()
            .position(|(card_key, _)| *card_key == key)
            .and_then(|index| {
                card_bounds
                    .get(index)
                    .and_then(|bounds| *bounds)
                    .map(|bounds| (index, bounds))
            })
            .or_else(|| {
                card_bounds
                    .iter()
                    .enumerate()
                    .find_map(|(index, bounds)| bounds.map(|bounds| (index, bounds)))
            });
        let Some((reference_index, reference)) = reference else {
            return;
        };
        let first = gpui::Bounds::new(
            gpui::point(
                reference.left(),
                reference.top() - reference.size.height * reference_index as f32,
            ),
            reference.size,
        );
        let mut lengths = HashMap::default();
        let mut pinned = Vec::new();
        let mut active = Vec::new();
        for (index, (card_key, card)) in cards.iter().enumerate() {
            let height = card_bounds
                .get(index)
                .and_then(|bounds| *bounds)
                .map_or(reference.size.height, |bounds| bounds.size.height);
            lengths.insert(DragItem::Thread(*card_key), height);
            if card.is_pinned() {
                pinned.push(*card_key);
            } else {
                active.push(*card_key);
            }
        }
        let mut order: Vec<DragItem> = std::iter::once(DragItem::PinnedLabel)
            .chain(pinned.iter().copied().map(DragItem::Thread))
            .chain(std::iter::once(DragItem::ActiveLabel))
            .chain(active.iter().copied().map(DragItem::Thread))
            .collect();
        let offset = self.thread_list_offset();
        let (height, grab, bias, shelf_top) = match (from, row_grab) {
            // Its place among the cards opens once it leaves Archived.
            (DragSection::Archived, Some(grab)) => {
                order.push(DragItem::Thread(key));
                let header_top = self.archived_header_top().unwrap_or(pointer - grab);
                (
                    ARCHIVED_ROW_HEIGHT.to_pixels(rem),
                    grab,
                    px(0.),
                    Some(header_top - offset),
                )
            }
            // As an archived row's does, once it leaves the Working shelf.
            (DragSection::Active, None) if from_working => {
                let Some(card_bounds) = bounds(key) else {
                    return;
                };
                order.push(DragItem::Thread(key));
                // The list doesn't know where a header scrolled off above it is: then the
                // shelf's first card stands in for it.
                let shelf_top = row_bounds(ThreadListRowKey::WorkingHeader).map_or_else(
                    || {
                        let above = working.iter().take_while(|card| **card != key).count();
                        card_bounds.top() - card_bounds.size.height * above as f32
                    },
                    |header| header.top(),
                );
                (
                    card_bounds.size.height,
                    pointer - (card_bounds.top() + offset),
                    px(0.),
                    Some(shelf_top),
                )
            }
            (DragSection::Pinned | DragSection::Active, None) => {
                let Some(card_bounds) = bounds(key) else {
                    return;
                };
                let labels_above = if from == DragSection::Pinned { 1. } else { 2. };
                (
                    card_bounds.size.height,
                    pointer - (card_bounds.top() + offset),
                    DRAG_LABEL_HEIGHT * labels_above,
                    None,
                )
            }
            _ => return,
        };
        let time_index = (self.machines.read(cx).thread_order(cx) == ThreadOrder::LastActivity)
            .then(|| {
                cards
                    .iter()
                    .filter(|(card_key, card)| {
                        *card_key != key
                            && !card.is_pinned()
                            && by_latest_activity((card_key.machine, card), (key.machine, &thread))
                                == Ordering::Less
                    })
                    .count()
            });
        let start_index = order
            .iter()
            .position(|item| *item == DragItem::Thread(key))
            .unwrap_or_default();
        let mut slide = SlideDrag::new(DragItem::Thread(key), order, lengths, grab, pointer);
        // The labels open, and the cards move down to make room for them.
        slide.set_length(DragItem::PinnedLabel, DRAG_LABEL_HEIGHT);
        slide.set_length(DragItem::ActiveLabel, DRAG_LABEL_HEIGHT);
        self.hide_details(cx);
        self.thread_drag = Some(ThreadDrag {
            thread: key,
            from,
            is_agent_cli: thread.terminal.is_some(),
            time_index,
            pinned,
            active,
            working,
            height,
            pointer: position,
            is_outside: false,
            start_top: pointer - grab - offset,
            start_index,
            shelf_top,
            over_own_shelf: shelf_top.is_some(),
            over_archived: false,
            top: first.top(),
            bias,
            left: first.left(),
            width: first.size.width,
            slide,
            taken: dragged.taken.clone(),
            over_target: dragged.over_target.clone(),
        });
        self.drag_thread(position, cx);
    }

    /// The window's pointer moved with a thread held.
    pub(super) fn on_thread_drag_move(
        &mut self,
        event: &DragMoveEvent<DraggedThread>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The button came up where the window couldn't hear it, so nothing would ever let
        // the thread go.
        if event.event.pressed_button != Some(MouseButton::Left) {
            self.thread_drag = None;
            cx.stop_active_drag(window);
            cx.notify();
            return;
        }
        // Once every place that takes threads has said whether it's over it.
        let position = event.event.position;
        cx.defer_in(window, move |this, _, cx| this.drag_thread(position, cx));
    }

    /// Whether a thread held at `pointer` is the sidebar's: over it, or a little past its edge
    /// with nothing there that takes threads.
    fn holds_thread_at(&self, pointer: Point<Pixels>, drag: &ThreadDrag) -> bool {
        self.bounds.get().is_none_or(|bounds: Bounds<Pixels>| {
            bounds.contains(&pointer)
                || bounds.dilate(DRAG_SLACK).contains(&pointer)
                    && drag.over_target.get() != Some(pointer)
        })
    }

    /// The dragged thread follows the pointer among the cards, which make room for it, or onto
    /// Archived. Out of the sidebar, the cards go back where they were until it comes back.
    fn drag_thread(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.thread_drag.as_ref() else {
            return;
        };
        let is_outside = !self.holds_thread_at(pointer, drag);
        let list = self.thread_list.viewport_bounds();
        let offset = self.thread_list_offset();
        let archived_top = self.archived_header_top();
        let Some(drag) = self.thread_drag.as_mut() else {
            return;
        };
        drag.pointer = pointer;
        drag.is_outside = is_outside;
        if is_outside {
            drag.put_back();
            cx.notify();
            return;
        }
        drag.slide.pointer = pointer.y;
        drag.over_own_shelf = drag.is_over_own_shelf(pointer.y, offset);
        drag.over_archived = !drag.is_agent_cli
            && archived_top.is_some_and(|top| top < list.bottom() && pointer.y >= top);
        if drag.from == DragSection::Archived {
            drag.over_archived |= drag.over_own_shelf;
            drag.over_own_shelf = drag.over_archived;
        }
        drag.arrange(offset);
        if !drag.slide.is_scrolling && self.thread_scroll_direction().is_some() {
            let task = scroll_while_held(Self::scroll_threads_step, cx);
            if let Some(drag) = self.thread_drag.as_mut() {
                drag.slide.is_scrolling = true;
                drag.slide._scroll = task;
            }
        }
        cx.notify();
    }

    fn thread_scroll_direction(&self) -> Option<f32> {
        let drag = self.thread_drag.as_ref().filter(|drag| !drag.is_outside)?;
        let list = self.thread_list.viewport_bounds();
        let top = drag.slide.held_start();
        drag_scroll_direction(
            (top, top + drag.height),
            (list.top(), list.bottom()),
            self.thread_list_offset(),
            self.thread_list.max_offset_for_scrollbar().y,
        )
    }

    fn scroll_threads_step(&mut self, cx: &mut Context<Self>) -> bool {
        // Let go of while the sidebar was hidden, which only its next drawing notices.
        if !cx.has_active_drag() {
            return false;
        }
        let direction = self.thread_scroll_direction();
        let Some(drag) = self.thread_drag.as_mut() else {
            return false;
        };
        let Some(direction) = direction else {
            drag.slide.is_scrolling = false;
            return false;
        };
        let pointer = drag.pointer;
        let offset = self.thread_list_offset();
        let max = self.thread_list.max_offset_for_scrollbar().y;
        let target = (offset + DRAG_SCROLL_STEP * direction).clamp(-max, px(0.));
        // ListState scrolls positive distances toward the end, the opposite of
        // ScrollHandle's negative offsets.
        self.thread_list.scroll_by(offset - target);
        // The cards pass under the held one.
        self.drag_thread(pointer, cx);
        true
    }

    /// Forgets a held thread that can't be let go in the list anymore: the drag ended where the
    /// sidebar didn't hear it (hidden, or behind another view), the thread was archived,
    /// pinned, snoozed or deleted meanwhile, or something else is shown in the list's place.
    pub(super) fn forget_lost_drag(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = self.thread_drag.as_ref() else {
            return;
        };
        let is_held = cx.has_active_drag();
        if is_held
            && self.search_query(cx).is_empty()
            && !self.shows_recent_searches(window, cx)
            && self.is_still_listed(drag, cx)
        {
            return;
        }
        self.thread_drag = None;
        if is_held {
            // Not while drawing, which is when this is noticed.
            window.defer(cx, |window, cx| {
                cx.stop_active_drag(window);
            });
        }
    }

    /// Whether the held thread is still in the section it's from.
    fn is_still_listed(&self, drag: &ThreadDrag, cx: &App) -> bool {
        let key = drag.thread;
        if drag.from == DragSection::Archived {
            return self
                .store(key.machine, cx)
                .and_then(|store| store.read(cx).thread(key.thread).map(DragSection::of))
                == Some(DragSection::Archived);
        }
        self.shown_cards(cx).iter().any(|(store, card)| {
            card.id == key.thread
                && store.read(cx).machine() == key.machine
                && DragSection::of(card) == drag.from
        })
    }

    /// Letting go pins, unpins, archives or unarchives the thread, and leaves it where it was
    /// let go: one new order key between its neighbors', as t3code's `planSidebarThreadDrop`
    /// does. Where nothing in the sidebar has it, nothing changes.
    pub(super) fn drop_thread(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.thread_drag.take() else {
            return;
        };
        cx.notify();
        if drag.taken.get() {
            return;
        }
        let Some(target) = drag.target() else {
            return;
        };
        let key = drag.thread;
        let Some(store) = self.store(key.machine, cx) else {
            return;
        };
        match target {
            DragSection::Archived => {
                if drag.from != DragSection::Archived {
                    store.update(cx, |store, cx| store.archive_thread(key.thread, cx));
                }
            }
            DragSection::Pinned => {
                let order = drag.shown(DragSection::Pinned);
                if drag.from == DragSection::Pinned && order == drag.pinned {
                    return;
                }
                let keys = self.machines.read(cx).order_keys(ThreadSection::Pinned, cx);
                let mut assignments = order_key::plan_reorder(&order, &keys, key);
                if drag.from != DragSection::Pinned {
                    let own_key = assignments
                        .iter()
                        .position(|(assigned, _)| *assigned == key)
                        .map(|index| assignments.remove(index).1);
                    store.update(cx, |store, cx| store.pin_thread(key.thread, own_key, cx));
                }
                self.write_order_keys(ThreadSection::Pinned, assignments, cx);
            }
            DragSection::Active => {
                match drag.from {
                    DragSection::Pinned => {
                        store.update(cx, |store, cx| store.unpin_thread(key.thread, cx))
                    }
                    DragSection::Archived => {
                        store.update(cx, |store, cx| store.unarchive_thread(key.thread, cx))
                    }
                    DragSection::Active => {}
                }
                // Kept latest active first, the unpinned cards have no order to write.
                let order = drag.shown(DragSection::Active);
                if drag.time_index.is_some()
                    || (drag.from == DragSection::Active && order == drag.active)
                {
                    return;
                }
                let keys = self.machines.read(cx).order_keys(ThreadSection::Active, cx);
                let assignments = order_key::plan_reorder(&order, &keys, key);
                self.write_order_keys(ThreadSection::Active, assignments, cx);
            }
        }
    }

    /// Writes new order keys to each thread's machine.
    fn write_order_keys(
        &self,
        section: ThreadSection,
        assignments: Vec<(ThreadKey, String)>,
        cx: &mut Context<Self>,
    ) {
        let mut by_machine: HashMap<MachineId, Vec<_>> = HashMap::default();
        for (key, order_key) in assignments {
            by_machine
                .entry(key.machine)
                .or_default()
                .push((key.thread, order_key));
        }
        for (machine, keys) in by_machine {
            if let Some(store) = self.store(machine, cx) {
                store.update(cx, |store, cx| store.reorder_threads(section, keys, cx));
            }
        }
    }

    /// The dragged card or row, raised above the list where the pointer holds it, saying what
    /// letting go does.
    pub(super) fn render_raised_thread(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let drag = self.thread_drag.as_ref()?;
        let store = self.store(drag.thread.machine, cx)?;
        let thread = store.read(cx).thread(drag.thread.thread)?.clone();
        let verb = drag.verb();
        // A card sits in the space around it, and an archived row fills its own.
        let (content, inset) = if drag.from == DragSection::Archived {
            (
                self.render_slim_row(&store, thread, Shelf::Archived, Some(verb), cx),
                px(0.),
            )
        } else {
            let project = store.read(cx).project(thread.project_id).cloned();
            (
                self.render_thread_card(&store, thread, project, Some(verb), None, cx),
                px(2.),
            )
        };
        let list = self.thread_list.viewport_bounds();
        let top = drag
            .raised_top(self.thread_list_offset())
            .clamp(list.top(), (list.bottom() - drag.height).max(list.top()));
        // `render_raised_rows` draws its background inset from the sides, as workspace rows
        // are, so it spreads past the card's sides by as much, and the card keeps its width.
        Some(
            deferred(
                anchored()
                    .position(gpui::point(drag.left - px(4.), top + inset))
                    .child(render_raised_rows(
                        vec![div().px_1().child(content).into_any_element()],
                        drag.width + px(8.),
                        cx,
                    )),
            )
            .with_priority(1),
        )
    }
}

/// t3code's drag boundary: "Pinned" over the pinned cards or "Active" over the rest, with a
/// rule, open while a thread is dragged.
pub(super) fn render_drag_label(label: &'static str, is_target: bool, cx: &App) -> AnyElement {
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

/// What letting go of a dragged thread does, in the accent, in place of its time or state.
pub(super) fn render_drop_badge(verb: DropVerb, cx: &App) -> AnyElement {
    let accent = Color::Accent.color(cx);
    h_flex()
        .debug_selector(move || format!("drop-badge-{}", verb.label()))
        .flex_none()
        .h_5()
        .px_1p5()
        .gap_1()
        .rounded_sm()
        .border_1()
        .border_color(accent.opacity(0.4))
        .bg(accent.opacity(0.1))
        .child(
            Icon::new(verb.icon())
                .size(IconSize::XSmall)
                .color(Color::Accent),
        )
        .child(
            Label::new(verb.label())
                .size(LabelSize::Small)
                .weight(FontWeight::MEDIUM)
                .color(Color::Accent),
        )
        .into_any_element()
}
