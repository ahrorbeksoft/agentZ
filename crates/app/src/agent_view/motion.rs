//! What opens and closes in the conversation animates its height (`design/next-ideas`,
//! topic 10 A, t3code's `AnimatedHeight`): work groups, tool calls' details, permission
//! cards and folded messages within their rows, and a turn's fold, whose rows come and go.
//! The list keeps a row's height while it's out of view, so the rows that moved are measured
//! again once they're still (the pitfall in AGENTS.md).

use std::time::Instant;

use collections::HashSet;
use gpui::{AnyElement, Context, IntoElement, SharedString};

use crate::animated_height::{HEIGHT_DURATION, Motion, animated_height};

use super::AgentView;
use super::timeline::Row;

/// The rows a turn's fold showed or hid, moving.
pub(super) struct FoldMotion {
    turn: usize,
    rows: Vec<Row>,
    motion: Motion,
}

impl AgentView {
    /// Opens or folds a finished turn (t3code's turn fold). Its rows grow from nothing as it
    /// opens; as it folds they shrink away first, and go once they have.
    pub(super) fn toggle_turn(&mut self, start: usize, cx: &mut Context<Self>) {
        self.hold_scroll_for_toggle();
        let is_closing = self.closing_turns.remove(&start);
        let opens = is_closing || !self.opened_turns.contains(&start);
        self.fold_motions.retain(|motion| motion.turn != start);
        if cx.reduce_motion() {
            if opens {
                self.opened_turns.insert(start);
            } else {
                self.opened_turns.remove(&start);
            }
            self.lay_out_rows(&[], cx);
            cx.notify();
            return;
        }
        let now = cx.background_executor().now();
        if opens {
            let before: Vec<Row> = self.rows.clone();
            self.opened_turns.insert(start);
            self.lay_out_rows(&[], cx);
            let rows = fold_rows(&self.rows, &before);
            self.fold_motions.push(FoldMotion {
                turn: start,
                rows,
                motion: Motion::Appear(now),
            });
        } else {
            let mut closed = self.opened_turns.clone();
            closed.remove(&start);
            let after = self.timeline(&closed, cx).rows;
            let rows = fold_rows(&self.rows, &after);
            self.closing_turns.insert(start);
            self.fold_motions.push(FoldMotion {
                turn: start,
                rows,
                motion: Motion::Leave(now),
            });
        }
        self.settle_fold(start, now, cx);
        cx.notify();
    }

    /// Once the fold's motion is over: a folding turn's rows go, and the rows that moved are
    /// measured at their height.
    fn settle_fold(&mut self, start: usize, started: Instant, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HEIGHT_DURATION).await;
            this.update(cx, |this, cx| {
                let Some(index) = this.fold_motions.iter().position(|motion| {
                    motion.turn == start
                        && matches!(motion.motion, Motion::Appear(at) | Motion::Leave(at) if at == started)
                }) else {
                    return;
                };
                let motion = this.fold_motions.remove(index);
                if this.closing_turns.remove(&start) {
                    this.opened_turns.remove(&start);
                    this.lay_out_rows(&[], cx);
                } else {
                    this.remeasure_rows(&motion.rows);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remeasure_rows(&self, rows: &[Row]) {
        for (index, row) in self.rows.iter().enumerate() {
            if rows.contains(row) {
                self.list_state.remeasure_items(index..index + 1);
            }
        }
    }

    /// Whether the turn starting at `start` is folding: its head shows it closed meanwhile.
    pub(super) fn is_turn_closing(&self, start: usize) -> bool {
        self.closing_turns.contains(&start)
    }

    /// The conversation row `row` at `index`, growing or shrinking while its turn's fold opens
    /// or folds.
    pub(super) fn with_fold_motion(
        &self,
        index: usize,
        row: &Row,
        content: AnyElement,
    ) -> AnyElement {
        let Some(motion) = self
            .fold_motions
            .iter()
            .find(|motion| motion.rows.contains(row))
        else {
            return content;
        };
        animated_height(("fold-motion", index), motion.motion, content).into_any_element()
    }

    /// Notes that the user opened or closed what `key` names, in the row drawing `entry` if
    /// it's in the conversation: for 200 ms its height moves, closing it keeps its content
    /// drawn while it shrinks, and then the row is measured again, in case it left the view
    /// meanwhile. Under Reduce motion it all snaps.
    pub(super) fn note_toggle(
        &mut self,
        key: SharedString,
        closing: bool,
        entry: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if cx.reduce_motion() {
            return;
        }
        let motion = ContentMotion {
            started: cx.background_executor().now(),
            closing,
        };
        self.moving_contents.insert(key.clone(), motion);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HEIGHT_DURATION).await;
            this.update(cx, |this, cx| {
                // Toggled again meanwhile, it has a later timer.
                if this.moving_contents.get(&key) == Some(&motion) {
                    this.moving_contents.remove(&key);
                    cx.notify();
                }
                if let Some(entry) = entry {
                    this.remeasure_entry(entry);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Keeps the conversation where it was while something in it opens or closes: what
    /// opens grows from nothing, so the list would still be at its end and follow it again,
    /// and the line the user clicked would slide up.
    pub(super) fn hold_scroll_while_moving(&self) {
        if !self.moving_contents.is_empty() || !self.fold_motions.is_empty() {
            self.hold_scroll_for_toggle();
        }
    }

    /// Whether what `key` names is closing and still drawn.
    pub(super) fn is_closing(&self, key: &str) -> bool {
        self.moving_contents
            .get(key)
            .is_some_and(|motion| motion.closing)
    }

    /// How what `key` names follows its being `open`: moving if the user just toggled it, and
    /// otherwise at once, since it changed where they didn't see it (a list measures rows out
    /// of view too).
    pub(super) fn content_motion(&self, key: &str, open: bool) -> Motion {
        if self.moving_contents.contains_key(key) {
            Motion::Toggle(open)
        } else {
            Motion::Held(open)
        }
    }
}

/// Something the user opened or closed, moving.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct ContentMotion {
    started: Instant,
    closing: bool,
}

/// The rows a fold opens to: in `open` but not in `closed`, but for the fold's own head.
fn fold_rows(open: &[Row], closed: &[Row]) -> Vec<Row> {
    let closed: HashSet<&Row> = closed.iter().collect();
    open.iter()
        .filter(|row| !matches!(row, Row::TurnHead(_)) && !closed.contains(row))
        .cloned()
        .collect()
}
