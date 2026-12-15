//! Dragging threads in the sidebar, as t3code's does: a card or an archived row held above the
//! list and slid among the cards or onto Archived, and what letting go pins, unpins, archives or
//! unarchives, with the new order it writes.

use std::cell::Cell;
use std::cmp::Ordering;
use std::rc::Rc;

use collections::HashMap;
use gpui::{AnyElement, App, Context, FontWeight, Window, anchored, deferred};
use projects::{Thread, ThreadOrder, ThreadSection, order_key};
use ui::prelude::*;

use super::shelves::HeaderTone;
use super::thread_list_rows::{ThreadListRowKey, is_working_card};
use super::{ARCHIVED_ROW_HEIGHT, Shelf, Sidebar, SidebarEvent};
use crate::machines::{MachineId, ThreadKey, by_latest_activity};
use crate::slide_drag::{
    DRAG_SCROLL_STEP, SlideDrag, drag_scroll_direction, render_raised_rows, scroll_while_held,
};

/// How tall the Pinned and Active labels open while a thread is dragged (t3code's
/// `SIDEBAR_DRAG_LABEL_HEIGHT`).
pub(super) const DRAG_LABEL_HEIGHT: Pixels = px(24.);

/// A thread card or archived row being dragged. The sidebar draws it raised (`ThreadDrag`), so
/// nothing is drawn under the pointer. A composer it's dropped on mentions it.
#[derive(Clone)]
pub(crate) struct DraggedThread {
    pub(crate) thread: ThreadKey,
    /// Set by a drop outside the sidebar that takes the thread, so letting go there doesn't
    /// also pin, archive or move it.
    taken: Rc<Cell<bool>>,
}

impl DraggedThread {
    pub(super) fn new(thread: ThreadKey) -> Self {
        Self {
            thread,
            taken: Rc::default(),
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
    /// The other threads in the Working shelf as the drag started. It keeps them while the
    /// thread is held, whatever their agents do meanwhile, so no card comes or goes under it.
    pub(super) working: Vec<ThreadKey>,
    /// The thread's card or row height, with the space around it.
    height: Pixels,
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
    /// [`DraggedThread::take`]'s mark.
    taken: Rc<Cell<bool>>,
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

    pub(super) fn target(&self) -> DragSection {
        if self.over_archived {
            DragSection::Archived
        } else if self.index(self.item()) < self.index(DragItem::ActiveLabel) {
            DragSection::Pinned
        } else {
            DragSection::Active
        }
    }

    fn verb(&self) -> Option<DropVerb> {
        DropVerb::between(self.from, self.target())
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
        // An archived row's place opens among the cards once it leaves Archived.
        if self.from == DragSection::Archived {
            let length = if self.over_archived {
                px(0.)
            } else {
                self.height
            };
            self.slide.set_length(item, length);
        }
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
    /// The list's scroll in ScrollHandle's terms: negative as the content moves up.
    fn thread_list_offset(&self) -> Pixels {
        self.thread_list.scroll_px_offset_for_scrollbar().y
    }

    /// A row's bounds in the list's content coordinates, as ScrollHandle reported them.
    /// GPUI's list reports window coordinates instead, so the current scroll is put back.
    fn thread_list_content_bounds(&self, index: usize) -> Option<gpui::Bounds<Pixels>> {
        let mut bounds = self.thread_list.bounds_for_item(index)?;
        bounds.origin.y -= self.thread_list_offset();
        Some(bounds)
    }

    /// Picks up a thread's card, or an archived thread's row held `row_grab` down from its
    /// top, as the list last drew them.
    pub(super) fn start_thread_drag(
        &mut self,
        dragged: &DraggedThread,
        pointer: Pixels,
        row_grab: Option<Pixels>,
        rem: Pixels,
        cx: &mut Context<Self>,
    ) {
        let key = dragged.thread;
        let Some(thread) = self
            .store(key.machine, cx)
            .and_then(|store| store.read(cx).thread(key.thread).cloned())
        else {
            return;
        };
        let from = if thread.archived_at.is_some() {
            DragSection::Archived
        } else if thread.is_pinned() {
            DragSection::Pinned
        } else {
            DragSection::Active
        };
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
            if !in_shelf {
                cards.push((card_key, card));
            } else if card_key == key {
                from_working = true;
            } else {
                working.push(card_key);
            }
        }
        // Each card's row as the list last drew it: drafts, or the Working shelf, can come
        // before or among them.
        let bounds = |card_key: ThreadKey| {
            self.thread_list_row_keys
                .iter()
                .position(|row| *row == ThreadListRowKey::Card(card_key))
                .and_then(|index| self.thread_list_content_bounds(index))
        };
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
        let (height, grab, bias) = match (from, row_grab) {
            // Its place among the cards opens once it leaves Archived.
            (DragSection::Archived, Some(grab)) => {
                order.push(DragItem::Thread(key));
                (ARCHIVED_ROW_HEIGHT.to_pixels(rem), grab, px(0.))
            }
            (DragSection::Active, None) if from_working => {
                let Some(card_bounds) = bounds(key) else {
                    return;
                };
                order.push(DragItem::Thread(key));
                lengths.insert(DragItem::Thread(key), card_bounds.size.height);
                (
                    card_bounds.size.height,
                    pointer - (card_bounds.top() + offset),
                    px(0.),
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
            over_archived: false,
            top: first.top(),
            bias,
            left: first.left(),
            width: first.size.width,
            slide,
            taken: dragged.taken.clone(),
        });
        cx.emit(SidebarEvent::ThreadHeld(true));
        self.drag_thread(pointer, cx);
    }

    /// The dragged thread follows the pointer among the cards, which make room for it, or onto
    /// Archived.
    pub(super) fn drag_thread(&mut self, pointer: Pixels, cx: &mut Context<Self>) {
        let list = self.thread_list.viewport_bounds();
        let offset = self.thread_list_offset();
        let archived_top = self.archived_top.get();
        let Some(drag) = self.thread_drag.as_mut() else {
            return;
        };
        drag.slide.pointer = pointer;
        drag.over_archived = !drag.is_agent_cli
            && archived_top.is_some_and(|top| top < list.bottom() && pointer >= top);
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
        let drag = self.thread_drag.as_ref()?;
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
        let direction = self.thread_scroll_direction();
        let Some(drag) = self.thread_drag.as_mut() else {
            return false;
        };
        let Some(direction) = direction else {
            drag.slide.is_scrolling = false;
            return false;
        };
        let pointer = drag.slide.pointer;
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

    /// Letting go pins, unpins, archives or unarchives the thread, and leaves it where it was
    /// let go: one new order key between its neighbors', as t3code's `planSidebarThreadDrop`
    /// does.
    pub(super) fn drop_thread(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.thread_drag.take() else {
            return;
        };
        cx.emit(SidebarEvent::ThreadHeld(false));
        cx.notify();
        if drag.taken.get() {
            return;
        }
        let key = drag.thread;
        let Some(store) = self.store(key.machine, cx) else {
            return;
        };
        match drag.target() {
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
            .slide
            .held_start()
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
