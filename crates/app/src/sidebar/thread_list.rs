//! Which drafts and cards the sidebar's list shows. The flat rows and their virtualized
//! rendering are in `thread_list_rows.rs`.

use gpui::{App, Entity};
use projects::Thread;
use ui::prelude::*;

use super::Sidebar;
use super::parts::is_listed_in_sidebar;
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::ProjectStore;

impl Sidebar {
    /// The drafts listed above the cards. The open draft's row is the one it had when it was
    /// opened.
    pub(super) fn shown_drafts(&self, cx: &App) -> Vec<(MachineId, Entity<ProjectStore>, Thread)> {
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
                drafts.push((machine, store, thread));
            }
        }
        drafts
    }

    /// The thread cards, the pinned ones first. Snoozed threads wait on their shelf.
    pub(super) fn shown_cards(&self, cx: &App) -> Vec<(Entity<ProjectStore>, Thread)> {
        self.cards_and_snoozed(cx).0
    }

    /// The thread cards, and the snoozed threads, the soonest to wake first: one pass over the
    /// active threads for both, as the list asks for them on every frame.
    pub(super) fn cards_and_snoozed(
        &self,
        cx: &App,
    ) -> (
        Vec<(Entity<ProjectStore>, Thread)>,
        Vec<(Entity<ProjectStore>, Thread)>,
    ) {
        let now = crate::clock::now();
        let (mut snoozed, cards): (Vec<_>, Vec<_>) = self
            .machines
            .read(cx)
            .active_threads(cx)
            .into_iter()
            .filter(|(_, thread)| is_listed_in_sidebar(thread))
            .filter_map(|(machine, thread)| Some((self.store(machine, cx)?, thread)))
            .partition(|(store, thread)| store.read(cx).is_thread_snoozed(thread.id, now));
        snoozed.sort_by_key(|(_, thread)| thread.snoozed_until);
        (cards, snoozed)
    }

    /// Only says so: the main area's Welcome page has Add Project….
    pub(super) fn render_empty_state(&self) -> impl IntoElement {
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .p_4()
            .child(Label::new("No projects yet").color(Color::Muted))
    }
}
