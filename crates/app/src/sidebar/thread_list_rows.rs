//! The sidebar's flat thread-list rows. Holding their data apart from their elements lets
//! GPUI's list make elements only for the rows in view, including the shelves at the bottom.

use std::rc::Rc;

use collections::HashMap;
use gpui::{AnyElement, App, Bounds, Context, Entity, ListState, Pixels, Window, canvas, list};
use projects::Thread;
use ui::{WithScrollbar as _, prelude::*};
use util::ResultExt as _;

use super::drag::{DragItem, DragSection};
use super::drag_rows::is_dragged;
use super::held_thread::DraggedThread;
use super::shelves::HeaderTone;
use super::{ARCHIVED_ROW_HEIGHT, CARD_HEIGHT, Shelf, Sidebar};
use crate::app_settings::AppSettingsStore;
use crate::machines::{MachineId, Scope, ThreadKey};
use crate::project_store::{ProjectStore, ThreadStatus};

/// How many of a shelf's rows opening it scrolls into view.
const REVEALED_ROWS: usize = 3;

type CardData = (ThreadKey, Entity<ProjectStore>, Thread);

/// One row in the flat virtualized list. The rows carry only data; elements are made for the
/// rows the list is about to paint, not for every thread in the window's machines.
enum ThreadListRow {
    Draft(MachineId, Entity<ProjectStore>, Thread),
    DraftDivider,
    Card {
        key: ThreadKey,
        store: Entity<ProjectStore>,
        thread: Thread,
        status: Option<Option<ThreadStatus>>,
    },
    Empty {
        has_projects: bool,
    },
    /// The machine filter leaves out every thread there'd be (t3code 31a06fa58).
    MachinesHidden,
    DragLabel(DragItem),
    DragCard {
        key: ThreadKey,
        store: Entity<ProjectStore>,
        thread: Thread,
    },
    DragThreadPlaceholder(ThreadKey),
    WorkingHeader {
        count: usize,
    },
    SnoozedHeader {
        count: usize,
    },
    Slim {
        key: ThreadKey,
        store: Entity<ProjectStore>,
        thread: Thread,
        shelf: Shelf,
    },
    ShellsHeader {
        count: usize,
    },
    WorkspacesHeader {
        count: usize,
    },
    ArchivedHeader {
        count: usize,
        expanded: bool,
        tone: Option<HeaderTone>,
    },
    ArchivedRowPlaceholder,
    /// The place in the Working shelf of a card dragged from it, as tall as the card.
    WorkingCardPlaceholder(Pixels),
    ShowMoreArchived {
        hidden: usize,
    },
    ShelfSpacing,
    ShelfGap,
    ListEnd {
        has_shelf: bool,
    },
}

/// A row's identity, so a reorder or a shelf opening remeasures the list without resetting
/// the place scrolled to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ThreadListRowKey {
    Draft(ThreadKey),
    DraftDivider,
    Card(ThreadKey),
    Empty,
    MachinesHidden,
    DragLabel(DragItem),
    DragCard(ThreadKey),
    DragThreadPlaceholder(ThreadKey),
    WorkingHeader,
    SnoozedHeader,
    Slim(Shelf, ThreadKey),
    ShellsHeader,
    WorkspacesHeader,
    ArchivedHeader,
    ArchivedRowPlaceholder,
    WorkingCardPlaceholder,
    ShowMoreArchived,
    ShelfSpacing,
    ShelfGap,
    ListEnd,
}

impl ThreadListRow {
    fn key(&self) -> ThreadListRowKey {
        match self {
            Self::Draft(machine, _, thread) => ThreadListRowKey::Draft(ThreadKey {
                machine: *machine,
                thread: thread.id,
            }),
            Self::DraftDivider => ThreadListRowKey::DraftDivider,
            Self::Card { key, .. } => ThreadListRowKey::Card(*key),
            Self::Empty { .. } => ThreadListRowKey::Empty,
            Self::MachinesHidden => ThreadListRowKey::MachinesHidden,
            Self::DragLabel(item) => ThreadListRowKey::DragLabel(*item),
            Self::DragCard { key, .. } => ThreadListRowKey::DragCard(*key),
            Self::DragThreadPlaceholder(key) => ThreadListRowKey::DragThreadPlaceholder(*key),
            Self::WorkingHeader { .. } => ThreadListRowKey::WorkingHeader,
            Self::SnoozedHeader { .. } => ThreadListRowKey::SnoozedHeader,
            Self::Slim { key, shelf, .. } => ThreadListRowKey::Slim(*shelf, *key),
            Self::ShellsHeader { .. } => ThreadListRowKey::ShellsHeader,
            Self::WorkspacesHeader { .. } => ThreadListRowKey::WorkspacesHeader,
            Self::ArchivedHeader { .. } => ThreadListRowKey::ArchivedHeader,
            Self::ArchivedRowPlaceholder => ThreadListRowKey::ArchivedRowPlaceholder,
            Self::WorkingCardPlaceholder(_) => ThreadListRowKey::WorkingCardPlaceholder,
            Self::ShowMoreArchived { .. } => ThreadListRowKey::ShowMoreArchived,
            Self::ShelfSpacing => ThreadListRowKey::ShelfSpacing,
            Self::ShelfGap => ThreadListRowKey::ShelfGap,
            Self::ListEnd { .. } => ThreadListRowKey::ListEnd,
        }
    }
}

fn sync_list_count(list: &ListState, count: usize, rem: Pixels) {
    let listed = list.item_count();
    if count != listed {
        let kept = count.min(listed);
        list.splice_with_size_hint(
            kept..listed,
            count - kept,
            gpui::size(px(0.), CARD_HEIGHT.to_pixels(rem) + px(4.)),
        );
    }
}

/// The shelf spacer as the list's frame goes from `previous` to `bounds`, or `None` to keep
/// it: a shorter frame takes back what it lost, a wider, narrower or taller one keeps it.
pub(super) fn spacing_after_resize(
    spacing: Pixels,
    previous: Option<Bounds<Pixels>>,
    bounds: Bounds<Pixels>,
) -> Option<Pixels> {
    let lost = previous?.size.height - bounds.size.height;
    (lost > px(0.) && spacing > px(0.)).then(|| (spacing - lost).max(px(0.)))
}

/// Whether a card folds into the Working shelf: its agent works, or waits on its background
/// work, and it needs nothing from the user. Pinned ones stay where they were put.
pub(super) fn is_working_card(thread: &Thread, status: Option<ThreadStatus>) -> bool {
    !thread.is_pinned() && matches!(status, Some(ThreadStatus::Working | ThreadStatus::Waiting))
}

pub(super) fn card_key(store: &Entity<ProjectStore>, thread: &Thread, cx: &App) -> ThreadKey {
    ThreadKey {
        machine: store.read(cx).machine(),
        thread: thread.id,
    }
}

impl Sidebar {
    /// The thread rows as one flat list, virtualized: rows hold their data, and elements are
    /// made only for the rows in view. A short list still ends in the shelves at the bottom.
    pub(super) fn render_threads(
        &mut self,
        has_projects: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.archived_top.set(None);
        // While searching, t3code swaps the list for the matching threads.
        if !self.search_query(cx).is_empty() {
            // The list isn't drawn meanwhile, so what it last drew is no place to move from.
            self.card_motion_scope = None;
            return self.render_search_results(window, cx);
        }
        if self.shows_recent_searches(window, cx) {
            self.card_motion_scope = None;
            return self.render_recent_searches(cx);
        }
        self.recent_search_index = None;
        let rows = self.thread_list_rows(has_projects, cx);
        let row_keys: Vec<_> = rows.iter().map(ThreadListRow::key).collect();
        self.selection.retain(|key| {
            row_keys.iter().any(|row| {
                matches!(row, ThreadListRowKey::Card(card) | ThreadListRowKey::DragCard(card)
                    if *card == key)
            })
        });
        let rows_changed = row_keys != self.thread_list_row_keys;
        if rows_changed {
            let spacing = self.estimated_shelf_spacing(&rows, window, cx);
            // Before the list forgets where it drew each row.
            self.plan_card_motion(&row_keys, spacing, window, cx);
            let spacing = if is_dragged(&row_keys) || is_dragged(&self.thread_list_row_keys) {
                self.sync_dragged_list(&row_keys, spacing, window, cx)
            } else {
                sync_list_count(&self.thread_list, rows.len(), window.rem_size());
                self.thread_list.remeasure();
                spacing
            };
            self.thread_list_row_keys = row_keys;
            self.shelf_spacing.set(spacing);
        } else {
            sync_list_count(&self.thread_list, rows.len(), window.rem_size());
        }
        self.scroll_to_revealed_shelf();
        let cards: Vec<_> = self
            .thread_list_row_keys
            .iter()
            .filter_map(|row| match row {
                ThreadListRowKey::Card(key) => Some(*key),
                _ => None,
            })
            .collect();
        self.set_jump_hint_cards(cards.into_iter());
        self.card_motion.prune(cx.background_executor().now());
        if self.card_motion.is_moving() {
            window.request_animation_frame();
        }
        let leaving_cards = self.render_leaving_cards(cx);
        let has_shelf = rows
            .iter()
            .any(|row| matches!(row, ThreadListRow::ShelfSpacing));
        if !has_shelf {
            self.shelf_spacing.set(px(0.));
        } else if self.shelf_spacing.get() > px(0.) {
            if rows_changed {
                // Rows just added count as cards until they're measured, which says nothing of
                // whether they fit: the estimate does, and the next frame checks it.
                window.request_animation_frame();
            } else if self.thread_list.max_offset_for_scrollbar().y > px(0.5) {
                self.shelf_spacing.set(px(0.));
            }
        }

        let rows = Rc::new(rows);
        let render_rows = cx.processor(move |this, index, window, cx| {
            let row = rows.get(index).map_or_else(
                || div().into_any_element(),
                |row| this.render_thread_list_row(row, window, cx),
            );
            let (offset, opacity) = this
                .thread_list_row_keys
                .get(index)
                .map_or((px(0.), 1.), |key| {
                    (this.shelf_offset(key, cx), this.shelf_opacity(key, cx))
                });
            if offset == px(0.) && opacity >= 1. {
                return row;
            }
            window.request_animation_frame();
            div()
                .relative()
                .top(offset)
                .opacity(opacity)
                .child(row)
                .into_any_element()
        });
        let frame = self.thread_list_frame.clone();
        let spacing = self.shelf_spacing.clone();
        let sidebar = cx.entity().downgrade();
        div()
            .id("sidebar-threads")
            .flex_1()
            .min_h_0()
            .relative()
            .on_drag_move::<DraggedThread>(cx.listener(Self::on_thread_drag_move))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let previous = frame.replace(Some(bounds));
                        // A shorter view can put an end the spacer pushed down out of reach,
                        // where its feedback can't run: the spacer gives up what the view lost.
                        // Only then: wider or narrower (the sidebar's edge dragged), the end
                        // stays in view and its feedback settles it, while starting from none
                        // flung the shelves up under the cards every frame of the drag.
                        if let Some(adjusted) =
                            spacing_after_resize(spacing.get(), previous, bounds)
                        {
                            spacing.set(adjusted);
                            cx.defer(move |cx| {
                                sidebar.update(cx, |_, cx| cx.notify()).log_err();
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                list(self.thread_list.clone(), render_rows)
                    .size_full()
                    .px_1()
                    .pt_1()
                    .pb_2(),
            )
            .children(leaving_cards)
            .vertical_scrollbar_for(&self.thread_list, window, cx)
            .into_any_element()
    }

    /// Opened near the end of a scrolled list, a shelf's rows are below its edge: they scroll
    /// into view as they come.
    fn reveal_shelf_when(&mut self, shelf: Shelf, opens: bool) {
        self.revealed_shelf = opens.then_some(shelf);
    }

    /// Scrolls as far as shows the shelf's third row, or its last if it has fewer.
    fn scroll_to_revealed_shelf(&mut self) {
        let Some(shelf) = self.revealed_shelf.take() else {
            return;
        };
        let header = match shelf {
            Shelf::Working => ThreadListRowKey::WorkingHeader,
            Shelf::Snoozed => ThreadListRowKey::SnoozedHeader,
            Shelf::Shells => ThreadListRowKey::ShellsHeader,
            Shelf::Workspaces => ThreadListRowKey::WorkspacesHeader,
            Shelf::Archived => ThreadListRowKey::ArchivedHeader,
        };
        let Some(header) = self
            .thread_list_row_keys
            .iter()
            .position(|row| *row == header)
        else {
            return;
        };
        let shown = self.thread_list_row_keys[header + 1..]
            .iter()
            .take(REVEALED_ROWS)
            .take_while(|row| match row {
                ThreadListRowKey::Card(_) => shelf == Shelf::Working,
                ThreadListRowKey::Slim(row, _) => *row == shelf,
                _ => false,
            })
            .count();
        if shown > 0 {
            self.thread_list.scroll_to_reveal_item(header + shown);
        }
    }

    /// Whether working threads fold into the Working shelf, as the user can ask.
    pub(super) fn folds_working_threads(&self, cx: &App) -> bool {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .working_group
    }

    /// The cards in the list, in its order: the ones ⌘1–⌘9 open, and that ⇧-click selects
    /// between.
    pub(super) fn listed_cards(&self, cx: &App) -> Vec<ThreadKey> {
        self.thread_list_rows(true, cx)
            .into_iter()
            .filter_map(|row| match row {
                ThreadListRow::Card { key, .. } => Some(key),
                _ => None,
            })
            .collect()
    }

    /// A row's height before the list measures it, in rems so it follows the text size.
    /// `shows_all` is whether cards have their project line, as they do with every project
    /// shown.
    pub(super) fn estimated_row_height(
        &self,
        row: ThreadListRowKey,
        rem: Pixels,
        shows_all: bool,
    ) -> Pixels {
        // All-projects cards are fixed; scoped cards leave their project line out. The scoped
        // height is a close estimate only: the end row's feedback settles the exact spacing.
        let card_height = if shows_all {
            CARD_HEIGHT.to_pixels(rem) + px(4.)
        } else {
            // 58 px at the default text size.
            rem * 3.625
        };
        match row {
            ThreadListRowKey::Draft(_)
            | ThreadListRowKey::Card(_)
            | ThreadListRowKey::DragCard(_) => card_height,
            ThreadListRowKey::DraftDivider => px(1.) + rem * 0.75,
            ThreadListRowKey::Empty => rem * 2.,
            // 98 px at the default text size: its margins, line, gap and button.
            ThreadListRowKey::MachinesHidden => rem * 6.125,
            ThreadListRowKey::DragLabel(_) => super::drag::DRAG_LABEL_HEIGHT,
            ThreadListRowKey::DragThreadPlaceholder(key) => self
                .thread_drag
                .as_ref()
                .map_or(px(0.), |drag| drag.slide.length(DragItem::Thread(key))),
            ThreadListRowKey::WorkingCardPlaceholder => self
                .thread_drag
                .as_ref()
                .map_or(card_height, |drag| drag.height),
            ThreadListRowKey::WorkingHeader
            | ThreadListRowKey::SnoozedHeader
            | ThreadListRowKey::ShellsHeader
            | ThreadListRowKey::WorkspacesHeader
            | ThreadListRowKey::ArchivedHeader => rem * 2.,
            // 55 px at the default text size: its padding, its line and what's under it.
            ThreadListRowKey::Slim(Shelf::Shells, _) => rem * 3.4375,
            ThreadListRowKey::Slim(..)
            | ThreadListRowKey::ArchivedRowPlaceholder
            | ThreadListRowKey::ShowMoreArchived => ARCHIVED_ROW_HEIGHT.to_pixels(rem),
            ThreadListRowKey::ShelfGap => rem * 0.5,
            ThreadListRowKey::ShelfSpacing | ThreadListRowKey::ListEnd => px(0.),
        }
    }

    /// How much space the shelf needs above it to rest at the bottom, from the rows' fixed
    /// heights. The end row's own measurement settles the few heights that can vary, but a
    /// close first estimate keeps the shelf from jumping when it opens during a drag.
    fn estimated_shelf_spacing(&self, rows: &[ThreadListRow], window: &Window, cx: &App) -> Pixels {
        let Some(frame) = self.thread_list_frame.get() else {
            return px(0.);
        };
        let rem = window.rem_size();
        let shows_all = self.machines.read(cx).scope(cx) == Scope::All;
        let content = rows
            .iter()
            .map(|row| self.estimated_row_height(row.key(), rem, shows_all))
            .fold(px(0.), |sum, height| sum + height);
        let visible = frame.size.height - rem * 0.25 - rem * 0.5;
        (visible - content).max(px(0.))
    }

    /// The rows' data in the order they show. Keeping this flat is what lets the virtual list
    /// use one index space, including the labels and placeholders that open while dragging.
    fn thread_list_rows(&self, has_projects: bool, cx: &App) -> Vec<ThreadListRow> {
        let mut rows = Vec::new();
        let mut had_drafts = false;
        for (machine, store, thread) in self.shown_drafts(cx) {
            had_drafts = true;
            rows.push(ThreadListRow::Draft(machine, store, thread));
        }
        if had_drafts {
            rows.push(ThreadListRow::DraftDivider);
        }

        let machines = self.machines.read(cx);
        let is_archived_expanded = machines.archived_expanded(cx);
        let (archived_count, archived) = machines.archived_page(
            if is_archived_expanded {
                self.archived_shown
            } else {
                0
            },
            cx,
        );
        let (cards, snoozed) = self.cards_and_snoozed(cx);
        let snoozed_count = snoozed.len();
        let snoozed_rows = self.snoozed_shelf_entries(snoozed, cx);
        let mut cards: Vec<CardData> = cards
            .into_iter()
            .map(|(store, thread)| {
                let key = card_key(&store, &thread, cx);
                (key, store, thread)
            })
            .collect();

        // t3code's Working shelf: threads whose agents work and need nothing from the user
        // fold out of the list into a group of their own. Pinned ones stay where they were
        // put. While a thread is dragged, the shelf keeps the threads it had as the drag
        // started: one whose agent starts or stops meanwhile would otherwise move under it.
        let mut working = Vec::new();
        let mut card_statuses = HashMap::default();
        if self.folds_working_threads(cx) {
            let mut rest = Vec::new();
            for (key, store, thread) in cards {
                let status = store.read(cx).thread_status(thread.id);
                let in_shelf = match self.thread_drag.as_ref() {
                    Some(drag) => drag.working.contains(&key),
                    None => is_working_card(&thread, status),
                };
                if in_shelf {
                    working.push((key, store, thread, status));
                } else {
                    card_statuses.insert(key, status);
                    rest.push((key, store, thread));
                }
            }
            cards = rest;
        }

        match self.thread_drag.as_ref() {
            None => {
                for (key, store, thread) in cards {
                    let status = card_statuses.get(&key).copied();
                    rows.push(ThreadListRow::Card {
                        key,
                        store,
                        thread,
                        status,
                    });
                }
                if rows.is_empty() && working.is_empty() && snoozed_count == 0 {
                    // Chats need no project, so the filter can be hiding some without one.
                    let is_chats = machines.scope(cx) == Scope::Chats;
                    rows.push(
                        if (has_projects || is_chats) && machines.hides_machines(cx) {
                            ThreadListRow::MachinesHidden
                        } else {
                            ThreadListRow::Empty { has_projects }
                        },
                    );
                }
            }
            // The cards in the order the drag shows them, sliding over to make room for the
            // dragged one and the labels.
            Some(drag) => {
                let mut cards: HashMap<ThreadKey, (Entity<ProjectStore>, Thread)> = cards
                    .into_iter()
                    .map(|(key, store, thread)| (key, (store, thread)))
                    .collect();
                for item in &drag.slide.order {
                    match item {
                        DragItem::PinnedLabel | DragItem::ActiveLabel
                            if !drag.labels_are_open() => {}
                        DragItem::PinnedLabel | DragItem::ActiveLabel => {
                            rows.push(ThreadListRow::DragLabel(*item));
                        }
                        DragItem::Thread(key) if *key == drag.thread => {
                            rows.push(ThreadListRow::DragThreadPlaceholder(*key));
                        }
                        DragItem::Thread(key) => {
                            if let Some((store, thread)) = cards.remove(key) {
                                rows.push(ThreadListRow::DragCard {
                                    key: *key,
                                    store,
                                    thread,
                                });
                            }
                        }
                    }
                }
            }
        }

        let shells = machines.shell_threads(cx);
        let workspaces_threads = machines.workspaces_threads(cx);
        let workspaces_expanded = machines.workspaces_expanded(cx);
        // While a thread that can be archived is held in the sidebar, Archived reads at full
        // strength, even with nothing in it, and takes the accent with the thread over it.
        let archive_tone = match self
            .thread_drag
            .as_ref()
            .filter(|drag| !drag.is_agent_cli && !drag.is_outside)
        {
            Some(drag) if drag.target() == Some(DragSection::Archived) => Some(HeaderTone::Accent),
            Some(_) => Some(HeaderTone::Emphasized),
            None => None,
        };
        let has_shelf = !working.is_empty()
            || snoozed_count > 0
            || !shells.is_empty()
            || !workspaces_threads.is_empty()
            || archived_count > 0
            || archive_tone.is_some();
        if has_shelf {
            rows.push(ThreadListRow::ShelfSpacing);
            rows.push(ThreadListRow::ShelfGap);
        }
        if !working.is_empty() {
            rows.push(ThreadListRow::WorkingHeader {
                count: working.len(),
            });
            if self.working_expanded {
                for (key, store, thread, status) in working {
                    // A dragged card's place stays open while it's over the shelf, and moves
                    // among the cards with it.
                    if let Some(drag) = self.thread_drag.as_ref().filter(|drag| drag.thread == key)
                    {
                        if drag.over_own_shelf {
                            rows.push(ThreadListRow::WorkingCardPlaceholder(drag.height));
                        }
                        continue;
                    }
                    rows.push(ThreadListRow::Card {
                        key,
                        store,
                        thread,
                        status: Some(status),
                    });
                }
            }
        }
        if snoozed_count > 0 {
            rows.push(ThreadListRow::SnoozedHeader {
                count: snoozed_count,
            });
            for (store, thread) in snoozed_rows {
                let key = card_key(&store, &thread, cx);
                rows.push(ThreadListRow::Slim {
                    key,
                    store,
                    thread,
                    shelf: Shelf::Snoozed,
                });
            }
        }
        if !shells.is_empty() {
            rows.push(ThreadListRow::ShellsHeader {
                count: shells.len(),
            });
            if self.shells_expanded {
                for (machine, thread) in shells {
                    if let Some(store) = self.store(machine, cx) {
                        rows.push(ThreadListRow::Slim {
                            key: ThreadKey {
                                machine,
                                thread: thread.id,
                            },
                            store,
                            thread,
                            shelf: Shelf::Shells,
                        });
                    }
                }
            }
        }
        if !workspaces_threads.is_empty() {
            rows.push(ThreadListRow::WorkspacesHeader {
                count: workspaces_threads.len(),
            });
            if workspaces_expanded {
                for (machine, thread) in workspaces_threads {
                    if let Some(store) = self.store(machine, cx) {
                        rows.push(ThreadListRow::Slim {
                            key: ThreadKey {
                                machine,
                                thread: thread.id,
                            },
                            store,
                            thread,
                            shelf: Shelf::Workspaces,
                        });
                    }
                }
            }
        }
        if archived_count > 0 || archive_tone.is_some() {
            rows.push(ThreadListRow::ArchivedHeader {
                count: archived_count,
                expanded: is_archived_expanded,
                tone: archive_tone,
            });
            if is_archived_expanded {
                let hidden_count = archived_count.saturating_sub(self.archived_shown);
                for (machine, thread) in archived.into_iter().take(self.archived_shown) {
                    let key = ThreadKey {
                        machine,
                        thread: thread.id,
                    };
                    match self.thread_drag.as_ref().filter(|drag| drag.thread == key) {
                        // A dragged row's place stays open while it's over Archived, and moves
                        // among the cards with it.
                        Some(drag) if drag.over_archived => {
                            rows.push(ThreadListRow::ArchivedRowPlaceholder);
                        }
                        Some(_) => {}
                        None => {
                            if let Some(store) = self.store(machine, cx) {
                                rows.push(ThreadListRow::Slim {
                                    key,
                                    store,
                                    thread,
                                    shelf: Shelf::Archived,
                                });
                            }
                        }
                    }
                }
                if hidden_count > 0 {
                    rows.push(ThreadListRow::ShowMoreArchived {
                        hidden: hidden_count,
                    });
                }
            }
        }
        rows.push(ThreadListRow::ListEnd { has_shelf });
        rows
    }

    fn render_thread_list_row(
        &self,
        row: &ThreadListRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match row {
            ThreadListRow::Draft(_, store, thread) => {
                self.render_draft_row(store, thread.clone(), cx)
            }
            // The list doesn't count a row's own margins, so they're inside it.
            ThreadListRow::DraftDivider => div()
                .debug_selector(|| "draft-divider".into())
                .py_1p5()
                .child(div().mx_2p5().h_px().bg(cx.theme().colors().border))
                .into_any_element(),
            ThreadListRow::Card {
                key,
                store,
                thread,
                status,
            } => {
                let project = store.read(cx).project(thread.project_id).cloned();
                let card =
                    self.render_thread_card(store, thread.clone(), project, None, *status, cx);
                self.render_moving_card(*key, card, cx)
            }
            // Only says so: the main area's Welcome page has Add Project….
            ThreadListRow::Empty { has_projects } => h_flex()
                .debug_selector(|| "empty-sidebar".into())
                .h_8()
                .px_2p5()
                .child(
                    Label::new(if self.machines.read(cx).scope(cx) == Scope::Chats {
                        "No chats yet"
                    } else if !*has_projects {
                        "No projects yet"
                    } else {
                        "No threads yet"
                    })
                    .size(LabelSize::Small)
                    .color(Color::Placeholder),
                )
                .into_any_element(),
            ThreadListRow::MachinesHidden => v_flex()
                .debug_selector(|| "machines-hidden".into())
                .mx_4()
                .my_6()
                .gap_2p5()
                .items_center()
                .child(
                    Label::new("No threads on the selected machines")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    div().debug_selector(|| "show-all-machines".into()).child(
                        Button::new("show-all-machines", "Show All Machines")
                            .style(ButtonStyle::Outlined)
                            .label_size(LabelSize::Small)
                            .on_click(|_, _, cx| crate::machines::Machines::show_all_machines(cx)),
                    ),
                )
                .into_any_element(),
            ThreadListRow::DragLabel(item) => {
                self.render_drag_row(*item, gpui::Empty.into_any_element(), window, cx)
            }
            ThreadListRow::DragCard { key, store, thread } => {
                let project = store.read(cx).project(thread.project_id).cloned();
                let card = self.render_thread_card(store, thread.clone(), project, None, None, cx);
                self.render_drag_row(DragItem::Thread(*key), card, window, cx)
            }
            ThreadListRow::DragThreadPlaceholder(key) => self.render_drag_row(
                DragItem::Thread(*key),
                gpui::Empty.into_any_element(),
                window,
                cx,
            ),
            ThreadListRow::WorkingHeader { count } => Self::render_shelf_header(
                "working-group-toggle",
                "Working",
                *count,
                self.working_expanded,
                HeaderTone::Muted,
                |this, cx| {
                    this.working_expanded = !this.working_expanded;
                    this.reveal_shelf_when(Shelf::Working, this.working_expanded);
                    // Its cards appear or go at once, as the user asked.
                    this.card_motion_scope = None;
                    cx.notify();
                },
                cx,
            ),
            ThreadListRow::SnoozedHeader { count } => Self::render_shelf_header(
                "snoozed-shelf-toggle",
                "Snoozed",
                *count,
                self.snoozed_expanded,
                HeaderTone::Muted,
                |this, cx| {
                    this.snoozed_expanded = !this.snoozed_expanded;
                    this.reveal_shelf_when(Shelf::Snoozed, this.snoozed_expanded);
                    cx.notify();
                },
                cx,
            ),
            ThreadListRow::Slim {
                key,
                store,
                thread,
                shelf,
            } => {
                let opacity = self.returning_opacity(*key, cx);
                let row = self.render_slim_row(store, thread.clone(), *shelf, None, cx);
                if opacity < 1. {
                    div().opacity(opacity).child(row).into_any_element()
                } else {
                    row
                }
            }
            ThreadListRow::ShellsHeader { count } => Self::render_shelf_header(
                "shells-shelf-toggle",
                "Terminals",
                *count,
                self.shells_expanded,
                HeaderTone::Muted,
                |this, cx| {
                    this.shells_expanded = !this.shells_expanded;
                    this.reveal_shelf_when(Shelf::Shells, this.shells_expanded);
                    cx.notify();
                },
                cx,
            ),
            ThreadListRow::WorkspacesHeader { count } => {
                let expanded = self.machines.read(cx).workspaces_expanded(cx);
                Self::render_shelf_header(
                    "workspaces-shelf-toggle",
                    "Workspaces",
                    *count,
                    expanded,
                    HeaderTone::Muted,
                    move |this, cx| {
                        this.reveal_shelf_when(Shelf::Workspaces, !expanded);
                        // Kept by this Mac's server, as Archived's is.
                        if let Some(store) = this.store(MachineId::Local, cx) {
                            store.update(cx, |store, cx| store.toggle_workspaces_expanded(cx));
                        }
                    },
                    cx,
                )
            }
            ThreadListRow::ArchivedHeader {
                count,
                expanded,
                tone,
            } => {
                let archived_top = self.archived_top.clone();
                let opens = !*expanded;
                div()
                    .relative()
                    .child(Self::render_shelf_header(
                        "archived-shelf-toggle",
                        "Archived",
                        *count,
                        *expanded,
                        tone.unwrap_or(HeaderTone::Muted),
                        move |this, cx| {
                            this.reveal_shelf_when(Shelf::Archived, opens);
                            // Kept by this Mac's server, like the thread order.
                            if let Some(store) = this.store(MachineId::Local, cx) {
                                store.update(cx, |store, cx| store.toggle_archived_expanded(cx));
                            }
                        },
                        cx,
                    ))
                    .child(
                        canvas(
                            move |bounds, _, _| archived_top.set(Some(bounds.top())),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .into_any_element()
            }
            ThreadListRow::ArchivedRowPlaceholder => div()
                .flex_none()
                .h(ARCHIVED_ROW_HEIGHT)
                .children(
                    self.thread_drag
                        .as_ref()
                        .and_then(|drag| self.render_ghost(drag, window, cx)),
                )
                .into_any_element(),
            ThreadListRow::WorkingCardPlaceholder(height) => div()
                .debug_selector(|| "working-card-place".into())
                .flex_none()
                .h(*height)
                .children(
                    self.thread_drag
                        .as_ref()
                        .and_then(|drag| self.render_ghost(drag, window, cx)),
                )
                .into_any_element(),
            ThreadListRow::ShowMoreArchived { hidden } => {
                self.render_show_more_archived(*hidden, cx)
            }
            ThreadListRow::ShelfSpacing => div().h(self.shelf_spacing.get()).into_any_element(),
            ThreadListRow::ShelfGap => div().h(gpui::rems(0.5)).into_any_element(),
            ThreadListRow::ListEnd { has_shelf } => {
                if !has_shelf {
                    return gpui::Empty.into_any_element();
                }
                let frame = self.thread_list_frame.clone();
                let spacing = self.shelf_spacing.clone();
                let bottom_padding = window.rem_size() * 0.5;
                let sidebar = cx.entity().downgrade();
                canvas(
                    move |bounds, _, cx| {
                        let Some(frame) = frame.get() else {
                            return;
                        };
                        let delta = f32::from(frame.bottom() - bottom_padding - bounds.top());
                        if delta.abs() <= 0.5 {
                            return;
                        }
                        let adjusted = (spacing.get() + px(delta)).max(px(0.));
                        if adjusted != spacing.get() {
                            spacing.set(adjusted);
                            cx.defer(move |cx| {
                                sidebar.update(cx, |_, cx| cx.notify()).log_err();
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .into_any_element()
            }
        }
    }
}
