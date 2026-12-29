//! An opened run's steps, as t3code's `ExpandedWorkGroupEntries` shows them: a box of their
//! rows that scrolls past 18 rem, keeps showing its end as steps come while it shows its end,
//! and grows by what the rows opened in it show, so opening one moves no row.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use agentz_protocol::thread::Entry;
use collections::HashMap;
use gpui::{
    AnyElement, App, Bounds, Context, ElementId, Pixels, ScrollHandle, WeakEntity, Window, canvas,
    fill, linear_color_stop, linear_gradient, point, size,
};
use ui::{ScrollAxes, Scrollbars, WithScrollbar as _, prelude::*};
use util::ResultExt as _;

use super::tool_call::tool_call_motion_key;
use super::{AgentView, Row};
use crate::fixed_rows::known_row;

/// A closed step's row until it's drawn, t3code's `compactWorkEntryHeight`.
const STEP_ROW_HEIGHT: Pixels = px(24.);

/// Where an opened run's steps are scrolled, kept while the run is folded.
#[derive(Clone, Default)]
pub(super) struct StepsScroll {
    handle: ScrollHandle,
    /// How many steps the box drew last, so steps coming can be told from steps opening.
    drawn_steps: Rc<Cell<usize>>,
    /// Each step's row as last drawn closed, by its entry.
    closed_heights: Rc<RefCell<HashMap<usize, Pixels>>>,
    /// How wide the box was and how large the text as they were drawn.
    measured_at: Rc<Cell<(Pixels, Pixels)>>,
}

#[cfg(test)]
impl StepsScroll {
    pub(super) fn offset(&self) -> gpui::Point<Pixels> {
        self.handle.offset()
    }
}

impl AgentView {
    /// A step changed, so its row may have another height.
    pub(super) fn forget_step_height(&self, entry: usize) {
        for scroll in self.group_scrolls.borrow().values() {
            scroll.closed_heights.borrow_mut().remove(&entry);
        }
    }

    /// Scrolls an opened run to the step find is showing, counting only the rows it draws.
    pub(super) fn scroll_run_to_step(&self, entry: usize, cx: &App) {
        let Some(Row::Group(group)) = self.rows.get(self.entry_row(entry)) else {
            return;
        };
        let step = self.thread.read(cx).entries()[group.entries.start..entry]
            .iter()
            .filter(|entry| self.draws_step(entry))
            .count();
        self.group_scrolls
            .borrow_mut()
            .entry(group.entries.start)
            .or_default()
            .handle
            .scroll_to_item(step);
    }

    /// The rows of the run starting at `start`, its `steps` as their entries' indices. The box
    /// shows about a dozen, so of those drawn before only the ones in view, and those open, are
    /// made.
    pub(super) fn render_group_steps(
        &self,
        start: usize,
        entries: Vec<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry_count = self.thread.read(cx).entries().len();
        let scroll = self
            .group_scrolls
            .borrow_mut()
            .entry(start)
            .or_default()
            .clone();
        let handle = scroll.handle;
        // At another width or text size every row is measured again.
        let measured_at = (handle.bounds().size.width, window.rem_size());
        if scroll.measured_at.replace(measured_at) != measured_at {
            scroll.closed_heights.borrow_mut().clear();
        }
        // t3code's `shouldFollowWorkGroupAppend`: a step coming while the box shows its end
        // (or all of it) is scrolled into view; scrolled up, the box stays where it is.
        let drawn = scroll.drawn_steps.replace(entries.len());
        let shows_end = handle.offset().y <= px(1.) - handle.max_offset().y;
        if drawn > 0 && entries.len() > drawn && shows_end {
            handle.scroll_to_bottom();
        }
        // t3code's `expandedContentHeight`: the box is 18 rem plus what its opened rows add,
        // so opening a row moves no row and the box scrolls as far as before. That is all its
        // rows less what they overflow 18 rem by closed, which a spacer after them takes
        // back, so the box grows with a row as it opens.
        let opened: Vec<bool> = entries
            .iter()
            .map(|index| {
                let entry = self.thread.read(cx).entries().get(*index);
                entry.is_some_and(|entry| self.is_step_open(*index, entry, cx))
            })
            .collect();
        let known: Vec<Option<Pixels>> = {
            let heights = scroll.closed_heights.borrow();
            let known = entries
                .iter()
                .zip(&opened)
                .map(|(index, is_open)| (!is_open).then(|| heights.get(index).copied()).flatten());
            known.collect()
        };
        let closed = closed_height(&entries, &scroll.closed_heights.borrow());
        let max_height = rems(18.).to_pixels(window.rem_size());
        let overflow = (closed - max_height).max(px(0.));
        let view = cx.entity().downgrade();
        let rows: Vec<AnyElement> = entries
            .iter()
            .zip(&known)
            .map(|(&index, known)| {
                let is_last = index + 1 == entry_count;
                let Some(height) = *known else {
                    return self.render_step(index, is_last, window, cx);
                };
                let heights = scroll.closed_heights.clone();
                let (made, resized) = (view.clone(), view.clone());
                known_row(
                    height,
                    move |window, cx| {
                        made.update(cx, |view, cx| view.render_step(index, is_last, window, cx))
                            .unwrap_or_else(|_| gpui::Empty.into_any_element())
                    },
                    // What's above it stays where it is; the run is drawn again with it.
                    move |height, cx| {
                        heights.borrow_mut().insert(index, height);
                        remeasure_run(resized, start, cx);
                    },
                )
                .into_any_element()
            })
            .collect();
        let measured = handle.clone();
        let steps = v_flex()
            .on_children_prepainted(move |_, _, cx| {
                let mut heights = scroll.closed_heights.borrow_mut();
                for (row, entry) in entries.iter().enumerate() {
                    if known[row].is_none()
                        && let (false, Some(bounds)) = (opened[row], measured.bounds_for_item(row))
                    {
                        heights.insert(*entry, bounds.size.height);
                    }
                }
                if (closed_height(&entries, &heights) - closed).abs() < px(0.5) {
                    return;
                }
                // A new row drawn at another height than it was taken for changes the spacer.
                remeasure_run(view.clone(), start, cx);
            })
            .id(("work-group-steps", start))
            .debug_selector(move || format!("work-group-steps-{start}"))
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&handle)
            .children(rows)
            .child(div().mt(-overflow));
        // Subtle top/bottom fades read the scroll handle on each paint, so scrolled rows
        // don't cut off hard against the group header (t3code's `ExpandedWorkGroupEntries`).
        let fade_handle = handle.clone();
        let background = cx.theme().colors().editor_background;
        let fades = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let max_y = fade_handle.max_offset().y;
                if max_y <= px(1.) {
                    return;
                }
                let offset_y = fade_handle.offset().y;
                let fade = px(16.).min(bounds.size.height / 2.);
                if offset_y < px(-1.) {
                    let top = Bounds::new(bounds.origin, size(bounds.size.width, fade));
                    window.paint_quad(fill(
                        top,
                        linear_gradient(
                            180.,
                            linear_color_stop(background, 0.),
                            linear_color_stop(background.opacity(0.), 1.),
                        ),
                    ));
                }
                if offset_y > px(1.) - max_y {
                    let bottom = Bounds::new(
                        point(bounds.origin.x, bounds.bottom() - fade),
                        size(bounds.size.width, fade),
                    );
                    window.paint_quad(fill(
                        bottom,
                        linear_gradient(
                            0.,
                            linear_color_stop(background, 0.),
                            linear_color_stop(background.opacity(0.), 1.),
                        ),
                    ));
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        // t3code's steps show their scrollbar; it goes on a wrapper that doesn't scroll,
        // keyed per thread and run so two opened runs don't share one `ScrollbarState`.
        let scrollbar_id = ElementId::Name(
            format!("work-group-steps-scrollbar-{}-{start}", self.thread_id.0).into(),
        );
        div()
            .id(("work-group-steps-scroll", start))
            .w_full()
            .mt_0p5()
            .relative()
            .child(steps)
            .child(fades)
            .custom_scrollbars(
                Scrollbars::new(ScrollAxes::Vertical)
                    .id(scrollbar_id)
                    .tracked_scroll_handle(&handle),
                window,
                cx,
            )
            .into_any_element()
    }

    fn render_step(
        &self,
        index: usize,
        is_last: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.thread.read(cx).entries().get(index).cloned() {
            Some(entry) => self.render_work_row(index, &entry, is_last, window, cx),
            None => gpui::Empty.into_any_element(),
        }
    }

    /// Whether a step's row is open or still moving between open and closed, so its height
    /// isn't recorded as its closed height.
    fn is_step_open(&self, index: usize, entry: &Entry, cx: &App) -> bool {
        match entry {
            Entry::ToolCall(tool_call) => {
                self.toggled_tool_calls.contains(&tool_call.id)
                    || self.has_live_line(&tool_call.id)
                    || self
                        .moving_contents
                        .contains_key(&tool_call_motion_key(&tool_call.id))
                    || self
                        .thread
                        .read(cx)
                        .permission_request(&tool_call.id)
                        .is_some()
            }
            Entry::AgentThought(_) => self.toggled_thoughts.contains(&index),
            _ => false,
        }
    }
}

/// Draws the run's row again. The list is laying its rows out, so it's after that.
fn remeasure_run(view: WeakEntity<AgentView>, start: usize, cx: &mut App) {
    cx.defer(move |cx| {
        view.update(cx, |view, cx| {
            view.remeasure_entry(start);
            cx.notify();
        })
        .log_err();
    });
}

/// The `entries`' rows as last drawn closed, or a closed row's usual height for one not
/// drawn yet.
fn closed_height(entries: &[usize], heights: &HashMap<usize, Pixels>) -> Pixels {
    entries
        .iter()
        .map(|entry| heights.get(entry).copied().unwrap_or(STEP_ROW_HEIGHT))
        .sum()
}
