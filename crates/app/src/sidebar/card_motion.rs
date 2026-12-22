//! Cards that move by themselves, as t3code's `Sidebar.motion.ts` moves its rows: when the list
//! changes, a card that moved slides from where it was to where it lands, a new card fades in
//! from 40 px above, and one that left (archived, snoozed, deleted) fades out where it was
//! while the cards under it close the gap. All in 150 ms, easing out, the dragged cards'
//! slide (`slide_drag.rs`); with Reduce Motion nothing moves.

use web_time::Instant;

use collections::{HashMap, HashSet};
use gpui::{AnyElement, App, Bounds, Context, Window, px};
use ui::prelude::*;

use super::Sidebar;
use super::drag_rows::is_dragged;
use super::sub_rows::sub_rows_height;
use super::thread_list_rows::ThreadListRowKey;
use crate::app_settings::AppSettingsStore;
use crate::machines::{Scope, ThreadKey};
use crate::slide_drag::{SLIDE_DURATION, eased_progress, slide_offset};

/// How far above its place a new card starts (t3code's `rowTravel`, at most 40 px).
pub(super) const ENTER_TRAVEL: Pixels = px(40.);
/// More cards fading at once than this is a whole new list (a machine connecting, a scope
/// changing), which appears at once, as t3code's `MAX_FADED_ROWS_PER_UPDATE`.
const MAX_FADED_CARDS: usize = 40;

/// What changed among the cards between two lists of rows with their heights.
#[derive(Debug, Default, PartialEq)]
pub(super) struct MotionPlan {
    /// Cards in both lists whose top moved, with how far their old top is from the new one.
    pub(super) moved: Vec<(ThreadKey, Pixels)>,
    /// Cards only in the new list.
    pub(super) entered: Vec<ThreadKey>,
    /// Cards only in the old list.
    pub(super) left: Vec<ThreadKey>,
}

fn card_tops(rows: &[(ThreadListRowKey, Pixels)]) -> HashMap<ThreadKey, Pixels> {
    let mut top = px(0.);
    let mut tops = HashMap::default();
    for (key, height) in rows {
        if let ThreadListRowKey::Card(card) = key {
            tops.insert(*card, top);
        }
        top += *height;
    }
    tops
}

/// Compares the rows before and after a change, each with its height, as t3code compares its
/// rows' offsets.
pub(super) fn plan_motion(
    old: &[(ThreadListRowKey, Pixels)],
    new: &[(ThreadListRowKey, Pixels)],
) -> MotionPlan {
    let old_tops = card_tops(old);
    let new_tops = card_tops(new);
    let mut plan = MotionPlan::default();
    for (key, _) in new {
        let ThreadListRowKey::Card(card) = key else {
            continue;
        };
        match old_tops.get(card) {
            Some(old_top) if *old_top != new_tops[card] => {
                plan.moved.push((*card, *old_top - new_tops[card]))
            }
            Some(_) => {}
            None => plan.entered.push(*card),
        }
    }
    for (key, _) in old {
        if let ThreadListRowKey::Card(card) = key
            && !new_tops.contains_key(card)
        {
            plan.left.push(*card);
        }
    }
    plan
}

/// A card that left the list, drawn where it was as it fades out.
pub(super) struct LeavingCard {
    pub(super) key: ThreadKey,
    /// Where it was, in the list's frame.
    pub(super) bounds: Bounds<Pixels>,
    pub(super) started: Instant,
}

/// The cards moving now.
#[derive(Default)]
pub(super) struct CardMotion {
    /// Cards sliding to their new place: how far from it they started, and when.
    slides: HashMap<ThreadKey, (Pixels, Instant)>,
    /// New cards fading in: how far above their place they started, and when.
    entering: HashMap<ThreadKey, (Pixels, Instant)>,
    pub(super) leaving: Vec<LeavingCard>,
}

impl CardMotion {
    /// How far the card is drawn from its place at `now`.
    pub(super) fn offset(&self, key: ThreadKey, now: Instant) -> Pixels {
        let slide = self
            .slides
            .get(&key)
            .map_or(px(0.), |(from, started)| slide_offset(*from, *started, now));
        let entry = self
            .entering
            .get(&key)
            .map_or(px(0.), |(from, started)| slide_offset(*from, *started, now));
        slide + entry
    }

    /// How opaque the card is at `now`: fading in while it's new.
    pub(super) fn opacity(&self, key: ThreadKey, now: Instant) -> f32 {
        self.entering
            .get(&key)
            .map_or(1., |(_, started)| eased_progress(*started, now))
    }

    /// Slides one card to its place from `from` away.
    pub(super) fn slide(&mut self, key: ThreadKey, from: Pixels, now: Instant) {
        self.slides.insert(key, (from, now));
    }

    pub(super) fn is_moving(&self) -> bool {
        !self.slides.is_empty() || !self.entering.is_empty() || !self.leaving.is_empty()
    }

    /// Forgets what has landed by `now`.
    pub(super) fn prune(&mut self, now: Instant) {
        let landed = |started: &Instant| now.saturating_duration_since(*started) >= SLIDE_DURATION;
        self.slides.retain(|_, (_, started)| !landed(started));
        self.entering.retain(|_, (_, started)| !landed(started));
        self.leaving.retain(|card| !landed(&card.started));
    }

    /// Starts what `plan` moves at `now`. A card already moving starts from where it's drawn,
    /// as t3code carries a running slide's remaining offset into the next.
    fn start(&mut self, plan: MotionPlan, now: Instant) {
        for (key, delta) in plan.moved {
            let from = delta + self.offset(key, now);
            // Its fade goes on, but its travel is part of the slide now.
            if let Some((travel, _)) = self.entering.get_mut(&key) {
                *travel = px(0.);
            }
            if from == px(0.) {
                self.slides.remove(&key);
            } else {
                self.slides.insert(key, (from, now));
            }
        }
        for key in plan.entered {
            self.slides.remove(&key);
            self.entering.insert(key, (-ENTER_TRAVEL, now));
        }
        for key in plan.left {
            self.slides.remove(&key);
            self.entering.remove(&key);
        }
    }
}

impl Sidebar {
    /// The list's rows are about to become `new_rows`: works out how each card moves from
    /// where the list last drew it. `new_spacing` is the space that will keep the shelves at
    /// the bottom, which grows as cards leave.
    pub(super) fn plan_card_motion(
        &mut self,
        new_rows: &[ThreadListRowKey],
        old_sub_rows: &HashMap<ThreadKey, usize>,
        new_spacing: Pixels,
        window: &Window,
        cx: &App,
    ) {
        let scope = self.machines.read(cx).scope(cx);
        let grouped = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .working_group;
        let context = Some((scope.clone(), grouped));
        let same_scope = std::mem::replace(&mut self.card_motion_scope, context.clone()) == context;
        let old_rows = &self.thread_list_row_keys;
        // A new list, a scope or a shelf the user changed, or a drag starting: the list appears
        // as it is. After a drag, its cards move from where they were let go (`drag_rows.rs`).
        let had_cards = old_rows
            .iter()
            .any(|row| matches!(row, ThreadListRowKey::Card(_)));
        if cx.reduce_motion()
            || !same_scope
            || !had_cards
            || is_dragged(old_rows)
            || is_dragged(new_rows)
        {
            self.card_motion = CardMotion::default();
            return;
        }
        let rem = window.rem_size();
        let shows_all = scope == Scope::All;
        let mut measured = HashMap::default();
        let old: Vec<_> = old_rows
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let height = self
                    .thread_list
                    .bounds_for_item(index)
                    .map(|bounds| bounds.size.height)
                    .unwrap_or_else(|| self.estimated_row_height(*key, rem, shows_all));
                measured.insert(*key, height);
                (*key, height)
            })
            .collect();
        let new: Vec<_> = new_rows
            .iter()
            .map(|key| {
                let height = match key {
                    ThreadListRowKey::ShelfSpacing => new_spacing,
                    // Lines can come and go under a card that was measured.
                    ThreadListRowKey::Card(card) => match measured.get(key) {
                        Some(height) => {
                            let old = old_sub_rows.get(card).copied().unwrap_or_default();
                            *height - sub_rows_height(old, rem)
                                + self.sub_rows_height_of(*card, rem)
                        }
                        None => self.estimated_row_height(*key, rem, shows_all),
                    },
                    _ => measured
                        .get(key)
                        .copied()
                        .unwrap_or_else(|| self.estimated_row_height(*key, rem, shows_all)),
                };
                (*key, height)
            })
            .collect();
        let plan = plan_motion(&old, &new);
        if plan.entered.len() + plan.left.len() > MAX_FADED_CARDS {
            self.card_motion = CardMotion::default();
            return;
        }
        let now = cx.background_executor().now();
        // A card that left fades where the list last drew it, if it was in view.
        let left: HashSet<ThreadKey> = plan.left.iter().copied().collect();
        let frame = self.thread_list_frame.get();
        for (index, key) in old_rows.iter().enumerate() {
            let ThreadListRowKey::Card(card) = key else {
                continue;
            };
            if !left.contains(card) {
                continue;
            }
            if let (Some(bounds), Some(frame)) = (self.thread_list.bounds_for_item(index), frame) {
                let mut bounds = bounds;
                bounds.origin -= frame.origin;
                bounds.origin.y += self.card_motion.offset(*card, now);
                self.card_motion.leaving.push(LeavingCard {
                    key: *card,
                    bounds,
                    started: now,
                });
            }
        }
        self.card_motion.start(plan, now);
    }

    /// Draws a card where it is on its way to its place.
    pub(super) fn render_moving_card(
        &self,
        key: ThreadKey,
        card: AnyElement,
        cx: &App,
    ) -> AnyElement {
        let now = cx.background_executor().now();
        div()
            .relative()
            .top(self.card_motion.offset(key, now))
            .opacity(self.card_motion.opacity(key, now) * self.returning_opacity(key, cx))
            .child(card)
            .into_any_element()
    }

    /// The cards that left, fading out where they were, over the list.
    pub(super) fn render_leaving_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = cx.background_executor().now();
        let leaving: Vec<_> = self
            .card_motion
            .leaving
            .iter()
            .map(|card| (card.key, card.bounds, card.started))
            .collect();
        leaving
            .into_iter()
            .filter_map(|(key, bounds, started)| {
                let store = self.store(key.machine, cx)?;
                let thread = store.read(cx).thread(key.thread)?.clone();
                let project = store.read(cx).project(thread.project_id).cloned();
                let card = self.render_thread_card(&store, thread, project, Some(None), None, cx);
                Some(
                    div()
                        .debug_selector(move || format!("leaving-card-{}", key.thread.0))
                        .absolute()
                        .left(bounds.left())
                        .top(bounds.top())
                        .w(bounds.size.width)
                        .h(bounds.size.height)
                        .opacity(1. - eased_progress(started, now))
                        .child(div().py_0p5().child(card))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;
    use web_time::Instant;

    use gpui::{Pixels, px};
    use projects::ThreadId;

    use super::{CardMotion, ENTER_TRAVEL, MotionPlan, plan_motion};
    use crate::machines::{MachineId, ThreadKey};
    use crate::sidebar::thread_list_rows::ThreadListRowKey;

    fn key(id: u64) -> ThreadKey {
        ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(id),
        }
    }

    fn cards(ids: &[u64]) -> Vec<(ThreadListRowKey, Pixels)> {
        ids.iter()
            .map(|id| (ThreadListRowKey::Card(key(*id)), px(80.)))
            .collect()
    }

    #[test]
    fn a_card_that_moves_up_slides_and_the_ones_it_passes_shift_down() {
        // 3 starts working and goes to the top.
        let plan = plan_motion(&cards(&[1, 2, 3]), &cards(&[3, 1, 2]));
        assert_eq!(
            plan,
            MotionPlan {
                moved: vec![(key(3), px(160.)), (key(1), px(-80.)), (key(2), px(-80.))],
                entered: Vec::new(),
                left: Vec::new(),
            }
        );
    }

    #[test]
    fn new_cards_enter_and_the_ones_that_leave_close_the_gap() {
        let plan = plan_motion(&cards(&[1, 2, 3]), &cards(&[4, 1, 3]));
        assert_eq!(plan.entered, [key(4)]);
        assert_eq!(plan.left, [key(2)]);
        // 1 makes room for 4; 3 rises into 2's place.
        assert_eq!(plan.moved, [(key(1), px(-80.))]);
    }

    /// The slide's positions along the way: from the old place, quickly at first, landing in
    /// 150 ms. A new card starts 40 px above, transparent.
    #[test]
    fn the_slide_eases_out_over_150_ms() {
        let start = Instant::now();
        let mut motion = CardMotion::default();
        motion.start(
            MotionPlan {
                moved: vec![(key(3), px(160.))],
                entered: vec![key(4)],
                left: Vec::new(),
            },
            start,
        );
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(motion.offset(key(3), at(0)), px(160.));
        let halfway = motion.offset(key(3), at(75));
        // Ease-out: past halfway by half the time.
        assert!(px(0.) < halfway && halfway < px(40.), "{halfway:?}");
        assert_eq!(motion.offset(key(3), at(150)), px(0.));

        assert_eq!(motion.offset(key(4), at(0)), -ENTER_TRAVEL);
        assert_eq!(motion.opacity(key(4), at(0)), 0.);
        let opacity = motion.opacity(key(4), at(75));
        assert!(0.5 < opacity && opacity < 1., "{opacity}");
        assert_eq!(motion.opacity(key(4), at(150)), 1.);

        motion.prune(at(150));
        assert!(!motion.is_moving());
    }

    /// A card moving again starts from where it's drawn, not from where it was going.
    #[test]
    fn a_card_moving_again_starts_from_where_it_is() {
        let start = Instant::now();
        let mut motion = CardMotion::default();
        motion.start(
            MotionPlan {
                moved: vec![(key(1), px(80.))],
                ..Default::default()
            },
            start,
        );
        let later = start + Duration::from_millis(50);
        let drawn = motion.offset(key(1), later);
        motion.start(
            MotionPlan {
                moved: vec![(key(1), px(-80.))],
                ..Default::default()
            },
            later,
        );
        assert_eq!(motion.offset(key(1), later), drawn - px(80.));
    }
}
