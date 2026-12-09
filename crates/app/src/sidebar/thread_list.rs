//! The sidebar's list itself: which drafts and cards show, in what order, and the drafts, cards
//! and shelves put together under the search box.

use std::time::{Instant, SystemTime};

use collections::HashMap;
use gpui::{AnyElement, App, Context, DragMoveEvent, Entity, Window, canvas};
use projects::Thread;
use ui::prelude::*;

use super::drag::{DragItem, DragSection, DraggedThread, render_drag_label};
use super::parts::is_listed_in_sidebar;
use super::shelves::HeaderTone;
use super::{ARCHIVED_ROW_HEIGHT, Shelf, Sidebar};
use crate::app_settings::AppSettingsStore;
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::{ProjectStore, ThreadStatus};

impl Sidebar {
    /// The drafts listed above the cards. The open draft's row is the one it had when it was
    /// opened.
    pub(super) fn shown_drafts(&self, cx: &App) -> Vec<(Entity<ProjectStore>, Thread)> {
        let mut drafts = Vec::new();
        for (machine, thread) in self.machines.read(cx).typed_drafts(cx) {
            if !is_listed_in_sidebar(&thread) {
                continue;
            }
            let key = ThreadKey {
                machine,
                thread: thread.id,
            };
            let thread = if self.active_thread == Some(key) {
                match &self.frozen_draft {
                    Some((frozen_key, frozen)) if *frozen_key == key => frozen.clone(),
                    _ => continue,
                }
            } else {
                thread
            };
            if let Some(store) = self.store(machine, cx) {
                drafts.push((store, thread));
            }
        }
        drafts
    }

    /// The thread cards, the pinned ones first. Snoozed threads wait on their shelf.
    pub(super) fn shown_cards(&self, cx: &App) -> Vec<(Entity<ProjectStore>, Thread)> {
        let now = SystemTime::now();
        self.machines
            .read(cx)
            .active_threads(cx)
            .into_iter()
            .filter(|(_, thread)| is_listed_in_sidebar(thread))
            .filter_map(|(machine, thread)| Some((self.store(machine, cx)?, thread)))
            .filter(|(store, thread)| !store.read(cx).is_thread_snoozed(thread.id, now))
            .collect()
    }

    /// Only says so: the main area's Welcome page has Open Folder….
    pub(super) fn render_empty_state(&self) -> impl IntoElement {
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .p_4()
            .child(Label::new("No projects yet").color(Color::Muted))
    }

    pub(super) fn render_threads(
        &self,
        has_projects: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.archived_top.set(None);
        // While searching, t3code swaps the list for the matching threads.
        if !self.search_query(cx).is_empty() {
            return self.render_search_results(window, cx);
        }
        let drag = self.thread_drag.as_ref();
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

        // t3code's draft block: interrupted new threads, one click away above the rest.
        let mut draft_rows: Vec<AnyElement> = self
            .shown_drafts(cx)
            .into_iter()
            .map(|(store, thread)| self.render_draft_row(&store, thread, cx))
            .collect();
        if !draft_rows.is_empty() {
            draft_rows.push(
                div()
                    .mx_2p5()
                    .my_1p5()
                    .h_px()
                    .bg(cx.theme().colors().border)
                    .into_any_element(),
            );
        }

        let snoozed_shelf = self.render_snoozed_shelf(cx);
        let mut cards = self.shown_cards(cx);
        // t3code's Working shelf: threads whose agents work and need nothing from the user
        // fold out of the list into a group of their own. Pinned ones stay where they were
        // put, and a drag leaves the list as it is, so the order it moves is the one on screen.
        let mut working = Vec::new();
        if drag.is_none()
            && AppSettingsStore::global(cx)
                .read(cx)
                .settings()
                .working_group
        {
            let (is_working, rest): (Vec<_>, Vec<_>) =
                cards.into_iter().partition(|(store, thread)| {
                    !thread.is_pinned()
                        && matches!(
                            store.read(cx).thread_status(thread.id),
                            // One waiting on its background work goes on by itself.
                            Some(ThreadStatus::Working | ThreadStatus::Waiting)
                        )
                });
            working = is_working;
            cards = rest;
        }
        let mut rows = Vec::with_capacity(cards.len() + 1);
        match drag {
            None => {
                for (store, thread) in cards {
                    let project = store.read(cx).project(thread.project_id).cloned();
                    rows.push(self.render_thread_card(&store, thread, project, None, cx));
                }
                if rows.is_empty() && working.is_empty() && snoozed_shelf.is_empty() {
                    rows.push(
                        h_flex()
                            .h_8()
                            .px_2p5()
                            .child(
                                Label::new(if has_projects {
                                    "No threads yet"
                                } else {
                                    "No projects yet"
                                })
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                            )
                            .into_any_element(),
                    );
                }
            }
            // The cards in the order the drag shows them, sliding over to make room for the
            // dragged one and the labels.
            Some(drag) => {
                let target = drag.target();
                let mut cards: HashMap<ThreadKey, (Entity<ProjectStore>, Thread)> = cards
                    .into_iter()
                    .map(|(store, thread)| {
                        let key = ThreadKey {
                            machine: store.read(cx).machine(),
                            thread: thread.id,
                        };
                        (key, (store, thread))
                    })
                    .collect();
                let now = Instant::now();
                let mut is_sliding = false;
                for item in &drag.slide.order {
                    let row = match item {
                        DragItem::PinnedLabel => {
                            render_drag_label("Pinned", target == DragSection::Pinned, cx)
                        }
                        DragItem::ActiveLabel => {
                            render_drag_label("Active", target == DragSection::Active, cx)
                        }
                        // Its place, kept while it's held above.
                        DragItem::Thread(key) if *key == drag.thread => div()
                            .debug_selector(|| "dragged-thread-place".into())
                            .flex_none()
                            .h(drag.slide.length(*item))
                            .into_any_element(),
                        DragItem::Thread(key) => {
                            let Some((store, thread)) = cards.remove(key) else {
                                continue;
                            };
                            let project = store.read(cx).project(thread.project_id).cloned();
                            self.render_thread_card(&store, thread, project, None, cx)
                        }
                    };
                    let offset = drag.slide.offset(*item, now, cx);
                    is_sliding |= offset != px(0.);
                    rows.push(div().relative().top(offset).child(row).into_any_element());
                }
                if is_sliding {
                    window.request_animation_frame();
                }
            }
        }

        // t3code's bottom shelves: Working leads the bottom block, above Snoozed and Archived.
        let mut shelf = Vec::with_capacity(working.len() + snoozed_shelf.len() + 4);
        if !working.is_empty() {
            shelf.push(Self::render_shelf_header(
                "working-group-toggle",
                "Working",
                working.len(),
                self.working_expanded,
                HeaderTone::Muted,
                |this, cx| {
                    this.working_expanded = !this.working_expanded;
                    cx.notify();
                },
                cx,
            ));
            if self.working_expanded {
                for (store, thread) in working {
                    let project = store.read(cx).project(thread.project_id).cloned();
                    shelf.push(self.render_thread_card(&store, thread, project, None, cx));
                }
            }
        }
        shelf.extend(snoozed_shelf);
        // Terminal threads running no agent CLI. One that starts an agent becomes a thread
        // card, and comes back here when it ends.
        let shells = self.machines.read(cx).shell_threads(cx);
        if !shells.is_empty() {
            shelf.push(Self::render_shelf_header(
                "shells-shelf-toggle",
                "Shells",
                shells.len(),
                self.shells_expanded,
                HeaderTone::Muted,
                |this, cx| {
                    this.shells_expanded = !this.shells_expanded;
                    cx.notify();
                },
                cx,
            ));
            if self.shells_expanded {
                for (machine, thread) in shells {
                    if let Some(store) = self.store(machine, cx) {
                        shelf.push(self.render_slim_row(&store, thread, Shelf::Shells, None, cx));
                    }
                }
            }
        }
        // Threads started in workspace panes, quiet here: their panes show what they're doing.
        let workspaces_threads = self.machines.read(cx).workspaces_threads(cx);
        if !workspaces_threads.is_empty() {
            let is_expanded = self.machines.read(cx).workspaces_expanded(cx);
            shelf.push(Self::render_shelf_header(
                "workspaces-shelf-toggle",
                "Workspaces",
                workspaces_threads.len(),
                is_expanded,
                HeaderTone::Muted,
                |this, cx| {
                    // Kept by this Mac's server, as Archived's is.
                    if let Some(store) = this.store(MachineId::Local, cx) {
                        store.update(cx, |store, cx| store.toggle_workspaces_expanded(cx));
                    }
                },
                cx,
            ));
            if is_expanded {
                for (machine, thread) in workspaces_threads {
                    if let Some(store) = self.store(machine, cx) {
                        shelf.push(self.render_slim_row(
                            &store,
                            thread,
                            Shelf::Workspaces,
                            None,
                            cx,
                        ));
                    }
                }
            }
        }
        // While a thread that can be archived is held, Archived reads at full strength, even
        // with nothing in it, and takes the accent with the thread over it.
        let archive_tone = match drag.filter(|drag| !drag.is_agent_cli) {
            Some(drag) if drag.target() == DragSection::Archived => Some(HeaderTone::Accent),
            Some(_) => Some(HeaderTone::Emphasized),
            None => None,
        };
        if archived_count > 0 || archive_tone.is_some() {
            let mut archived_rows = vec![Self::render_shelf_header(
                "archived-shelf-toggle",
                "Archived",
                archived_count,
                is_archived_expanded,
                archive_tone.unwrap_or(HeaderTone::Muted),
                |this, cx| {
                    // Kept by this Mac's server, like the thread order.
                    if let Some(store) = this.store(MachineId::Local, cx) {
                        store.update(cx, |store, cx| store.toggle_archived_expanded(cx));
                    }
                },
                cx,
            )];
            if is_archived_expanded {
                let hidden_count = archived_count.saturating_sub(self.archived_shown);
                for (machine, thread) in archived.into_iter().take(self.archived_shown) {
                    let key = ThreadKey {
                        machine,
                        thread: thread.id,
                    };
                    match drag.filter(|drag| drag.thread == key) {
                        // A dragged row's place stays open while it's over Archived, and moves
                        // among the cards with it.
                        Some(drag) if drag.over_archived => archived_rows
                            .push(div().flex_none().h(ARCHIVED_ROW_HEIGHT).into_any_element()),
                        Some(_) => {}
                        None => {
                            if let Some(store) = self.store(machine, cx) {
                                archived_rows.push(self.render_slim_row(
                                    &store,
                                    thread,
                                    Shelf::Archived,
                                    None,
                                    cx,
                                ));
                            }
                        }
                    }
                }
                if hidden_count > 0 {
                    archived_rows.push(self.render_show_more_archived(hidden_count, cx));
                }
            }
            let archived_top = self.archived_top.clone();
            shelf.push(
                v_flex()
                    .relative()
                    .child(
                        canvas(
                            move |bounds, _, _| archived_top.set(Some(bounds.top())),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .children(archived_rows)
                    .into_any_element(),
            );
        }

        v_flex()
            .id("sidebar-threads")
            .flex_1()
            .min_h_0()
            .px_1()
            .pt_1()
            .pb_2()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DraggedThread>, _, cx| {
                    this.drag_thread(event.event.position.y, cx)
                }),
            )
            .children(draft_rows)
            .children(rows)
            .when(!shelf.is_empty(), |list| {
                // Like t3code, the shelf rests at the bottom while the list is short.
                list.child(v_flex().mt_auto().pt_2().children(shelf))
            })
            .into_any_element()
    }
}
