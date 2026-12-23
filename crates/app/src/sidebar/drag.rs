//! Dragging threads in the sidebar, as t3code's does: a card or an archived row held above the
//! list and slid among the cards or onto Archived, and what letting go pins, unpins, archives or
//! unarchives, with the new order it writes. What's held is drawn in `held_thread.rs`, the
//! list's rows meanwhile in `drag_rows.rs`.

use std::cell::Cell;
use std::cmp::Ordering;
use std::rc::Rc;
use web_time::Instant;

use collections::HashMap;
use gpui::{App, Bounds, Context, CursorStyle, DragMoveEvent, MouseButton, Point, Window};
use projects::{Thread, ThreadOrder, ThreadSection, order_key};
use ui::prelude::*;

use super::held_thread::{DraggedThread, HeldShape, SidebarLine};
use super::thread_list_rows::{ThreadListRowKey, is_working_card};
use super::{ARCHIVED_ROW_HEIGHT, Sidebar, SidebarEvent};
use crate::machines::{MachineId, ThreadKey, by_latest_activity};
use crate::slide_drag::{
    DRAG_SCROLL_STEP, SlideDrag, drag_scroll_direction, eased_progress, scroll_while_held,
};

/// How tall the Pinned and Active labels open once a dragged thread reaches the other group
/// (t3code's `SIDEBAR_DRAG_LABEL_HEIGHT`).
pub(super) const DRAG_LABEL_HEIGHT: Pixels = px(24.);

/// How far past the sidebar's edge a held thread still moves in it: a hand moving a card up
/// or down drifts sideways.
pub(super) const DRAG_SLACK: Pixels = px(24.);

/// How far a card goes up into the pinned ones, or how near it comes back to where they end,
/// before it's in the other group. Apart, so a hand resting there doesn't open and close the
/// labels.
const PIN_REACH: Pixels = px(12.);
const PIN_LEAVE: Pixels = px(4.);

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

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Pin => "Pin",
            Self::Unpin => "Unpin",
            Self::Archive => "Archive",
            Self::Unarchive => "Unarchive",
        }
    }

    pub(super) fn icon(self) -> IconName {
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
    pub(super) from: DragSection,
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
    /// The height of its place in the list: with the lines under its card, in Workspace mode.
    pub(super) place_height: Pixels,
    /// The pointer, wherever it is in the window.
    pub(super) pointer: Point<Pixels>,
    /// Whether the pointer is out of the sidebar, where letting go changes nothing in it: the
    /// list is back as it was, and what's held is a small label.
    pub(super) is_outside: bool,
    /// The held card turning into the label, or back.
    pub(super) shape: HeldShape,
    /// Its place in the order as the drag started.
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
    /// When the Pinned and Active labels opened, while they're open: once the thread is in
    /// another group than it's from.
    labels_opened: Option<Instant>,
    pub(super) left: Pixels,
    pub(super) width: Pixels,
    pub(super) slide: SlideDrag<DragItem>,
    /// [`DraggedThread::held_over_place`].
    over_place: Rc<Cell<Option<Point<Pixels>>>>,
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

    fn is_among_pinned(&self) -> bool {
        self.index(self.item()) < self.index(DragItem::ActiveLabel)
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
        } else if self.is_among_pinned() {
            Some(DragSection::Pinned)
        } else {
            Some(DragSection::Active)
        }
    }

    pub(super) fn verb(&self) -> Option<DropVerb> {
        DropVerb::between(self.from, self.target()?)
    }

    /// Whether `pointer`, in the list scrolled by `offset`, is over the shelf the thread is
    /// from.
    fn is_over_own_shelf(&self, pointer: Pixels, offset: Pixels) -> bool {
        self.shelf_top.is_some_and(|top| pointer >= top + offset)
    }

    /// The held card's or row's top in the window, with the list scrolled by `offset`: where
    /// the pointer holds it, in `list`, and under the Pinned label once that's open.
    pub(super) fn raised_top(
        &self,
        offset: Pixels,
        list: Bounds<Pixels>,
        now: Instant,
        cx: &App,
    ) -> Pixels {
        let mut highest = list.top();
        if self.is_among_pinned() {
            let label = self.slide.length(DragItem::PinnedLabel) * self.labels_shown(now, cx);
            highest = highest.max(self.top + offset + label);
        }
        self.slide
            .held_start()
            .clamp(highest, (list.bottom() - self.height).max(highest))
    }

    pub(super) fn labels_are_open(&self) -> bool {
        self.labels_opened.is_some()
    }

    /// How far the labels have come up at `now`, from 0 to 1.
    pub(super) fn labels_shown(&self, now: Instant, cx: &App) -> f32 {
        match self.labels_opened {
            Some(_) if cx.reduce_motion() => 1.,
            Some(opened) => eased_progress(opened, now),
            None => 0.,
        }
    }

    /// Opens the Pinned and Active labels, or closes them, the cards sliding over.
    fn show_labels(&mut self, open: bool, now: Instant) {
        if open == self.labels_are_open() {
            return;
        }
        self.labels_opened = open.then_some(now);
        let length = if open { DRAG_LABEL_HEIGHT } else { px(0.) };
        self.slide.set_length(DragItem::PinnedLabel, length);
        self.slide.set_length(DragItem::ActiveLabel, length);
    }

    /// Opens the place among the cards of a thread that has left the shelf it's from, or
    /// closes it over that shelf.
    fn open_place(&mut self) {
        if self.shelf_top.is_some() {
            let length = if self.over_own_shelf {
                px(0.)
            } else {
                self.place_height
            };
            self.slide.set_length(self.item(), length);
        }
    }

    /// Puts every card back where it was as the drag started.
    fn put_back(&mut self, now: Instant) {
        self.over_own_shelf = self.shelf_top.is_some();
        self.over_archived = self.from == DragSection::Archived;
        self.open_place();
        self.show_labels(false, now);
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

    /// The other pinned cards' length.
    fn pinned_length(&self) -> Pixels {
        let held = self.item();
        self.slide.order[..self.index(DragItem::ActiveLabel)]
            .iter()
            .filter(|item| **item != held && **item != DragItem::PinnedLabel)
            .fold(px(0.), |length, item| length + self.slide.length(*item))
    }

    /// Whether the thread, its top `start` from the cards', is among the pinned ones. Where
    /// they end is taken without the labels, whose opening would otherwise move it past the
    /// pointer. A pinned card leaves them once it's halfway past the next one, where its new
    /// place then opens under it.
    fn reaches_pinned(&self, start: Pixels) -> bool {
        if self.is_agent_cli {
            return false;
        }
        let end = self.pinned_length();
        let is_among_pinned = self.is_among_pinned();
        let edge = match self.from {
            DragSection::Pinned if is_among_pinned => end + self.height / 2.,
            DragSection::Pinned => end + PIN_REACH,
            DragSection::Active if is_among_pinned => end - PIN_LEAVE,
            DragSection::Active => end - PIN_REACH,
            // The labels are open all the while it's among the cards.
            DragSection::Archived if is_among_pinned => end + DRAG_LABEL_HEIGHT,
            DragSection::Archived => end + PIN_REACH,
        };
        start < edge
    }

    /// Moves the thread where the pointer holds it, `offset` being the list's scroll: among
    /// the pinned cards or the rest, and in the order the rest keep when they keep one of
    /// their own. The labels are open only while it's in another group than its own.
    fn arrange(&mut self, offset: Pixels, now: Instant) {
        self.open_place();
        if self.over_own_shelf {
            self.show_labels(false, now);
            self.slide.move_to(self.start_index);
            return;
        }
        let start = self.slide.held_start() - (self.top + offset);
        let reaches_pinned = self.reaches_pinned(start);
        self.show_labels(
            match self.from {
                DragSection::Pinned => !reaches_pinned,
                DragSection::Active => reaches_pinned,
                DragSection::Archived => true,
            },
            now,
        );
        if reaches_pinned {
            if !self.is_among_pinned() {
                self.slide.move_to(self.active_label_index());
            }
            // The Pinned label pushed the cards down under the held one, which goes among them
            // as if it hadn't.
            let label = self.slide.length(DragItem::PinnedLabel);
            let last = label + self.pinned_length();
            self.slide.reorder((start + label).clamp(label, last));
            return;
        }
        let first = self.active_label_index() + 1;
        if let Some(time_index) = self.time_index {
            self.slide.move_to(first + time_index);
            return;
        }
        if self.is_among_pinned() {
            self.slide.move_to(first);
        }
        let labels =
            self.slide.length(DragItem::PinnedLabel) + self.slide.length(DragItem::ActiveLabel);
        self.slide.reorder(start.max(labels + self.pinned_length()));
    }
}

/// A thread or a thread's terminal held out of the sidebar, and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CarriedThread {
    pub(crate) line: SidebarLine,
    pub(crate) pointer: Point<Pixels>,
}

impl Sidebar {
    /// What's held out of the sidebar, until it's let go.
    pub(crate) fn carried_thread(&self, cx: &App) -> Option<CarriedThread> {
        if let Some(held) = &self.held_sub_row {
            return (held.is_outside && cx.has_active_drag()).then_some(CarriedThread {
                line: held.dragged.line,
                pointer: held.pointer,
            });
        }
        self.thread_drag
            .as_ref()
            .filter(|drag| drag.is_outside && cx.has_active_drag())
            .map(|drag| CarriedThread {
                line: SidebarLine::Thread(drag.thread),
                pointer: drag.pointer,
            })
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
        let SidebarLine::Thread(key) = dragged.line else {
            return;
        };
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
        let lines = |key: ThreadKey| self.sub_rows_height_of(key, rem);
        // A card alone, without the lines Workspace mode has under some.
        let card_height = reference.size.height
            - cards
                .get(reference_index)
                .map_or(px(0.), |(key, _)| lines(*key));
        let above = cards
            .iter()
            .take(reference_index)
            .fold(px(0.), |sum, (key, _)| sum + card_height + lines(*key));
        let first = gpui::Bounds::new(
            gpui::point(reference.left(), reference.top() - above),
            reference.size,
        );
        let mut lengths = HashMap::default();
        let mut pinned = Vec::new();
        let mut active = Vec::new();
        for (index, (card_key, card)) in cards.iter().enumerate() {
            let height = card_bounds
                .get(index)
                .and_then(|bounds| *bounds)
                .map_or(card_height + lines(*card_key), |bounds| bounds.size.height);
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
        let (place_height, grab, shelf_top) = match (from, row_grab) {
            // Its place among the cards opens once it leaves Archived.
            (DragSection::Archived, Some(grab)) => {
                order.push(DragItem::Thread(key));
                let header_top = self.archived_header_top().unwrap_or(pointer - grab);
                (
                    ARCHIVED_ROW_HEIGHT.to_pixels(rem),
                    grab,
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
                        let above = working
                            .iter()
                            .take_while(|card| **card != key)
                            .fold(px(0.), |sum, card| sum + card_height + lines(*card));
                        card_bounds.top() - above
                    },
                    |header| header.top(),
                );
                (
                    card_bounds.size.height,
                    pointer - (card_bounds.top() + offset),
                    Some(shelf_top),
                )
            }
            (DragSection::Pinned | DragSection::Active, None) => {
                let Some(card_bounds) = bounds(key) else {
                    return;
                };
                (
                    card_bounds.size.height,
                    pointer - (card_bounds.top() + offset),
                    None,
                )
            }
            _ => return,
        };
        let height = match from {
            DragSection::Archived => place_height,
            DragSection::Pinned | DragSection::Active => place_height - lines(key),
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
        let slide = SlideDrag::new(DragItem::Thread(key), order, lengths, grab, pointer);
        self.hide_details(cx);
        self.fading_label = None;
        self.thread_drag = Some(ThreadDrag {
            thread: key,
            from,
            is_agent_cli: thread.terminal.is_some(),
            time_index,
            pinned,
            active,
            working,
            height,
            place_height,
            pointer: position,
            is_outside: false,
            shape: HeldShape::default(),
            start_index,
            shelf_top,
            over_own_shelf: shelf_top.is_some(),
            over_archived: false,
            top: first.top(),
            labels_opened: None,
            left: first.left(),
            width: first.size.width,
            slide,
            over_place: dragged.over_place.clone(),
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
            self.end_drag(cx);
            self.held_sub_row = None;
            cx.stop_active_drag(window);
            cx.notify();
            return;
        }
        // The hand that holds it, over whatever it passes.
        cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
        // Once every place that takes threads has said whether it's over it.
        let position = event.event.position;
        cx.defer_in(window, move |this, _, cx| this.drag_thread(position, cx));
    }

    /// Whether a thread held at `pointer` is the sidebar's: over it, or a little past its edge
    /// with nothing there that takes threads.
    fn holds_thread_at(
        &self,
        pointer: Point<Pixels>,
        over_place: &Cell<Option<Point<Pixels>>>,
    ) -> bool {
        self.bounds.get().is_none_or(|bounds: Bounds<Pixels>| {
            bounds.contains(&pointer)
                || bounds.dilate(DRAG_SLACK).contains(&pointer) && over_place.get() != Some(pointer)
        })
    }

    /// The dragged thread follows the pointer among the cards, which make room for it, or onto
    /// Archived. Out of the sidebar it's a label, and the list as it was, until it comes back.
    fn drag_thread(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(over_place) = self
            .held_sub_row
            .as_ref()
            .map(|held| held.dragged.over_place.clone())
        {
            let is_outside = !self.holds_thread_at(pointer, &over_place);
            if let Some(held) = self.held_sub_row.as_mut() {
                held.pointer = pointer;
                held.is_outside = is_outside;
            }
            cx.notify();
            return;
        }
        let Some(drag) = self.thread_drag.as_ref() else {
            return;
        };
        let is_outside = !self.holds_thread_at(pointer, &drag.over_place);
        let list = self.thread_list.viewport_bounds();
        let offset = self.thread_list_offset();
        let archived_top = self.archived_header_top();
        let now = cx.background_executor().now();
        let Some(drag) = self.thread_drag.as_mut() else {
            return;
        };
        drag.pointer = pointer;
        drag.is_outside = is_outside;
        drag.shape.turn(is_outside, now);
        // The card stays under the pointer as it turns into the label, too.
        drag.slide.pointer = pointer.y;
        if is_outside {
            drag.put_back(now);
            cx.notify();
            return;
        }
        drag.over_own_shelf = drag.is_over_own_shelf(pointer.y, offset);
        drag.over_archived = !drag.is_agent_cli
            && archived_top.is_some_and(|top| top < list.bottom() && pointer.y >= top);
        if drag.from == DragSection::Archived {
            drag.over_archived |= drag.over_own_shelf;
            drag.over_own_shelf = drag.over_archived;
        }
        drag.arrange(offset, now);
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
        if !cx.has_active_drag() {
            self.held_sub_row = None;
        }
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
        if !is_held {
            // Let go of a while ago, so nothing is left to fade or to slide.
            self.thread_drag = None;
        } else {
            self.end_drag(cx);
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

    /// Escape while a thread is held: nothing happens to it.
    pub(crate) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if self.end_drag(cx).is_some() || self.held_sub_row.take().is_some() {
            cx.notify();
        }
    }

    /// Letting go pins, unpins, archives or unarchives the thread, and leaves it where it was
    /// let go: one new order key between its neighbors', as t3code's `planSidebarThreadDrop`
    /// does. Out of the sidebar its label fades there, and the shell does what the place under
    /// it says, if there's one.
    pub(super) fn drop_thread(&mut self, cx: &mut Context<Self>) {
        if let Some(held) = self.held_sub_row.take() {
            cx.notify();
            if held.is_outside {
                let line = held.dragged.line;
                self.fade_label(line, held.pointer, cx.background_executor().now());
                cx.emit(SidebarEvent::LetGoOutside(CarriedThread {
                    line,
                    pointer: held.pointer,
                }));
            }
            return;
        }
        let Some(drag) = self.end_drag(cx) else {
            return;
        };
        cx.notify();
        if drag.is_outside {
            cx.emit(SidebarEvent::LetGoOutside(CarriedThread {
                line: SidebarLine::Thread(drag.thread),
                pointer: drag.pointer,
            }));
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
}
