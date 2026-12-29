//! A window drawn in every place that shows limits: one tone and one rule for the mark, in each
//! theme, and the full meters' cards of one width.

use std::time::Duration;

use agentz_protocol::accounts::{LimitWindow, Pace, pace};
use gpui::{Context, Entity, Hsla, Render, TestAppContext, VisualTestContext, Window};
use ui::prelude::*;

use super::meter::render_meter_bar;
use super::model_limits::{UsageTone, usage_tone};
use super::popover::render_popover_windows;
use super::{render_full_meters, render_limit_cell, render_limit_windows};

const HOUR: Duration = Duration::from_secs(60 * 60);

/// The bars' fills and marks: the list of accounts', the account's dialog's, Usage's, the
/// popover's, the panel's, and the panel's while its row is hovered.
const FILLS: [&str; 5] = [
    "limit-list-fill-0",
    "limit-dialog-fill-0",
    "limit-usage-fill-0",
    "limit-gauge-0-fill",
    "panel-0-fill",
];
const MARKS: [&str; 6] = [
    "limit-list-hairline-0",
    "limit-dialog-hairline-0",
    "limit-usage-hairline-0",
    "limit-gauge-0-tick",
    "panel-0-tick",
    "hovered-0-tick",
];

struct Meters {
    windows: Vec<LimitWindow>,
    width: Pixels,
}

impl Render for Meters {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = crate::clock::now();
        let first = self.windows.first();
        v_flex()
            .w(self.width)
            .gap_4()
            .children(first.map(|window| render_limit_cell("list", 0, window, now, cx)))
            .child(render_limit_windows("dialog", &self.windows, now, cx))
            .child(render_full_meters(
                "usage",
                "usage",
                &self.windows,
                px(132.),
                true,
                now,
                cx,
            ))
            .child(render_popover_windows(&self.windows, now, cx))
            .children(first.map(|window| render_meter_bar("panel-0", window, now, false, cx)))
            .children(first.map(|window| render_meter_bar("hovered-0", window, now, true, cx)))
    }
}

/// A 5-hour window with two hours to go.
fn window(used_percent: f64) -> LimitWindow {
    LimitWindow {
        label: "5-hour".into(),
        used_percent,
        resets_at: Some(crate::clock::now() + 2 * HOUR),
        length: Some(5 * HOUR),
    }
}

fn meters(cx: &mut TestAppContext) -> (Entity<Meters>, &mut VisualTestContext) {
    cx.update(crate::init_for_test);
    let (view, cx) = cx.add_window_view(|_, _| Meters {
        windows: Vec::new(),
        width: px(523.),
    });
    cx.simulate_resize(gpui::size(px(800.), px(1600.)));
    (view, cx)
}

fn show(view: &Entity<Meters>, windows: Vec<LimitWindow>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.windows = windows;
        cx.notify();
    });
    cx.run_until_parked();
}

/// The solid color painted over the selector's exact bounds.
fn painted(cx: &mut VisualTestContext, selector: &'static str) -> Option<Hsla> {
    let bounds = cx.debug_bounds(selector)?;
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let is_at = |painted: f32, drawn: Pixels| (painted - drawn.as_f32() * scale).abs() < 1.;
        window
            .painted_quads()
            .iter()
            .filter(|quad| {
                is_at(quad.bounds.left().as_f32(), bounds.left())
                    && is_at(quad.bounds.top().as_f32(), bounds.top())
                    && is_at(quad.bounds.right().as_f32(), bounds.right())
                    && is_at(quad.bounds.bottom().as_f32(), bounds.bottom())
            })
            .filter_map(|quad| quad.background.as_solid())
            .next_back()
    })
}

/// Green while it lasts, amber as it's used too fast, red at 10% or less: the same in every
/// place, with the mark in all of them only while the window runs out before its reset.
#[gpui::test]
fn a_window_has_one_tone_and_one_mark_everywhere(cx: &mut TestAppContext) {
    let (view, cx) = meters(cx);
    let on_course = window(34.);
    let close = window(57.);
    let runs_out = window(62.);
    let nearly_gone = window(92.);
    let now = crate::clock::now();
    assert!(matches!(pace(&on_course, now), Some(Pace::OnCourse { .. })));
    assert!(matches!(pace(&close, now), Some(Pace::Close { .. })));
    assert!(matches!(pace(&runs_out, now), Some(Pace::RunsOut { .. })));
    assert!(matches!(
        pace(&nearly_gone, now),
        Some(Pace::RunsOut { .. })
    ));
    for (window, tone, has_mark) in [
        (on_course, UsageTone::Healthy, false),
        (close, UsageTone::Low, false),
        (runs_out, UsageTone::Low, true),
        (nearly_gone, UsageTone::Critical, true),
    ] {
        let used = window.used_percent;
        assert_eq!(usage_tone(&window, now), tone);
        show(&view, vec![window], cx);
        let expected = cx.update(|_, cx| tone.hsla(cx));
        for selector in FILLS {
            assert_eq!(
                painted(cx, selector),
                Some(expected),
                "{selector} at {used}% used"
            );
        }
        // Its warning is under its bar wherever there's room for one, or there's none.
        let warns = tone != UsageTone::Healthy;
        for selector in [
            "limit-dialog-pace-0",
            "limit-usage-pace-0",
            "limit-gauge-pace-0",
        ] {
            assert_eq!(
                cx.debug_bounds(selector).is_some(),
                warns,
                "{selector} at {used}% used"
            );
        }
        for selector in MARKS {
            assert_eq!(
                cx.debug_bounds(selector).is_some(),
                has_mark,
                "{selector} at {used}% used"
            );
        }
    }

    // Used up: no fill and no mark anywhere.
    show(&view, vec![window(100.)], cx);
    for selector in FILLS.into_iter().chain(MARKS) {
        assert!(cx.debug_bounds(selector).is_none(), "{selector}");
    }
}

/// The mark reaches 3 px past the bar on both sides, so it isn't lost on the fill.
#[gpui::test]
fn the_mark_stands_out_of_its_bar(cx: &mut TestAppContext) {
    let (view, cx) = meters(cx);
    show(&view, vec![window(62.)], cx);
    for (bar, mark) in [
        ("limit-list-bar-0", "limit-list-hairline-0"),
        ("limit-dialog-bar-0", "limit-dialog-hairline-0"),
        ("limit-gauge-0-track", "limit-gauge-0-tick"),
    ] {
        let bar = cx.debug_bounds(bar).expect("the bar");
        let mark = cx.debug_bounds(mark).expect("its mark");
        assert!((bar.top() - mark.top() - px(3.)).abs() < px(0.6));
        assert!((mark.bottom() - bar.bottom() - px(3.)).abs() < px(0.6));
    }
}

/// In the dialog's 523 px, two and four windows are two across and three are three across, all
/// of one width; in a phone's, they're one under another, still within it.
#[gpui::test]
fn full_meters_wrap_at_one_width(cx: &mut TestAppContext) {
    let (view, cx) = meters(cx);
    let cards = |count: usize, cx: &mut VisualTestContext| {
        show(&view, vec![window(62.); count], cx);
        (0..count)
            .map(|index| {
                let selector: &'static str = format!("limit-dialog-window-{index}").leak();
                cx.debug_bounds(selector).expect("a window's card")
            })
            .collect::<Vec<_>>()
    };
    let across = |cards: &[gpui::Bounds<Pixels>]| {
        cards
            .iter()
            .filter(|card| card.top() == cards[0].top())
            .count()
    };
    for (count, expected) in [(1, 1), (2, 2), (3, 3), (4, 2), (5, 3)] {
        let cards = cards(count, cx);
        assert_eq!(across(&cards), expected, "{count} windows");
        for card in &cards {
            assert!(
                (card.size.width - cards[0].size.width).abs() < px(1.),
                "{count} windows: {cards:?}"
            );
            assert!(card.size.width >= px(160.), "{count} windows: {cards:?}");
            assert!(card.right() <= px(523.5), "{count} windows: {cards:?}");
        }
    }

    view.update(cx, |view, _| view.width = px(300.));
    let cards = cards(3, cx);
    assert_eq!(across(&cards), 1);
    for card in &cards {
        assert!((card.size.width - px(300.)).abs() < px(1.), "{cards:?}");
    }
    assert!((cards[1].top() - cards[0].bottom() - px(8.)).abs() < px(1.));
}

/// A window that's used up has a pill in place of its number, lower than one.
#[gpui::test]
fn bars_side_by_side_line_up(cx: &mut TestAppContext) {
    let (view, cx) = meters(cx);
    show(&view, vec![window(62.), window(100.)], cx);
    let bar = |index: usize, cx: &mut VisualTestContext| {
        let selector: &'static str = format!("limit-dialog-bar-{index}").leak();
        cx.debug_bounds(selector).expect("a window's bar")
    };
    let (left, used_up) = (bar(0, cx), bar(1, cx));
    assert!(
        (left.top() - used_up.top()).abs() < px(0.5),
        "{left:?} {used_up:?}"
    );
}
