use std::time::Duration;

use gpui::{Context, Render, TestAppContext, VisualTestContext, Window, px};
use ui::prelude::*;

use super::{HEIGHT_DURATION, Motion, animated_height};

/// A 40 px line over content that opens to 200 px, and a line under it, whose top shows the
/// animated height.
struct Opening {
    open: bool,
}

impl Render for Opening {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w(px(300.))
            .child(div().h(px(40.)))
            .child(animated_height(
                "opening",
                Motion::Toggle(self.open),
                v_flex().when(self.open, |this| this.child(div().h(px(200.)))),
            ))
            .child(div().debug_selector(|| "below".into()).h(px(10.)))
    }
}

fn below(cx: &mut VisualTestContext) -> Pixels {
    cx.debug_bounds("below").expect("the line below").top()
}

/// Moves the clock on and draws the frame the motion asked for.
fn step(cx: &mut VisualTestContext, by: Duration) {
    cx.executor().advance_clock(by);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

/// Opening grows to the content's height over 200 ms, easing out, so what's below slides down;
/// closing shrinks back the same way.
#[gpui::test]
fn the_height_follows_what_opens_and_closes(cx: &mut TestAppContext) {
    cx.update(crate::init_for_test);
    let (view, cx) = cx.add_window_view(|_, _| Opening { open: false });
    cx.run_until_parked();
    assert_eq!(below(cx), px(40.));

    view.update(cx, |view, cx| {
        view.open = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(below(cx), px(40.), "it starts where it was");
    step(cx, HEIGHT_DURATION / 4);
    let quarter = below(cx);
    assert!(quarter > px(40.) && quarter < px(240.), "{quarter:?}");
    step(cx, HEIGHT_DURATION / 4);
    let half = below(cx);
    // Easing out, the first half covers more than half the way.
    assert!(half > px(140.) && half < px(240.), "{half:?}");
    step(cx, HEIGHT_DURATION);
    assert_eq!(below(cx), px(240.));

    view.update(cx, |view, cx| {
        view.open = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(below(cx), px(240.), "it closes from where it was");
    step(cx, HEIGHT_DURATION / 2);
    let closing = below(cx);
    assert!(closing > px(40.) && closing < px(140.), "{closing:?}");
    step(cx, HEIGHT_DURATION);
    assert_eq!(below(cx), px(40.));
}

/// Under Reduce Motion it snaps, as before.
#[gpui::test]
fn reduce_motion_snaps(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        cx.set_reduce_motion(true);
    });
    let (view, cx) = cx.add_window_view(|_, _| Opening { open: false });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.open = true;
        cx.notify();
    });
    cx.run_until_parked();
    // The frame after the change lays it out at its new height.
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(below(cx), px(240.));
}

/// Content that comes with something opening grows from nothing; content that goes with it
/// shrinks to nothing.
#[gpui::test]
fn appearing_and_leaving_content_grows_and_shrinks(cx: &mut TestAppContext) {
    struct Rows {
        motion: Option<Motion>,
    }
    impl Render for Rows {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            v_flex()
                .w(px(300.))
                .children(
                    self.motion
                        .map(|motion| animated_height("row", motion, div().h(px(100.)))),
                )
                .child(div().debug_selector(|| "below".into()).h(px(10.)))
        }
    }
    cx.update(crate::init_for_test);
    let (view, cx) = cx.add_window_view(|_, _| Rows { motion: None });
    cx.run_until_parked();
    let now = cx.executor().now();
    view.update(cx, |view, cx| {
        view.motion = Some(Motion::Appear(now));
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(below(cx), px(0.), "it starts from nothing");
    step(cx, HEIGHT_DURATION / 2);
    let half = below(cx);
    assert!(half > px(50.) && half < px(100.), "{half:?}");
    step(cx, HEIGHT_DURATION);
    assert_eq!(below(cx), px(100.));

    let now = cx.executor().now();
    view.update(cx, |view, cx| {
        view.motion = Some(Motion::Leave(now));
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(below(cx), px(100.), "it starts at its own height");
    step(cx, HEIGHT_DURATION / 2);
    let half = below(cx);
    assert!(half > px(0.) && half < px(50.), "{half:?}");
    step(cx, HEIGHT_DURATION);
    assert_eq!(below(cx), px(0.));
}
