//! Swipe back from the left edge (`design/mobile-view`, topic 14 A): a finger pan that the page
//! follows, then a short settle either back over the page underneath or closed again.

use std::time::Duration;

use crate::touch_pan::{PanStep, TouchPan, touch_pan_layer};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Axis, Context, DispatchPhase, IntoElement,
    ParentElement as _, Pixels, ScrollEvent, Styled as _, Task, Window, black, div, ease_out_quint,
    px,
};

/// The pixels a second from which letting go is a flick back: 6 px a frame at 60 Hz.
const FLING_SPEED: Pixels = px(360.);
const EDGE_WIDTH: Pixels = px(24.);
const SETTLE_DURATION: Duration = Duration::from_millis(200);

struct EdgeSettle {
    from: Pixels,
    to: Pixels,
    back: bool,
    generation: u64,
}

/// The left-edge swipe-back gesture's state, which [`pan`] moves for the page that has it.
#[derive(Default)]
pub struct EdgeSwipe {
    pan: TouchPan,
    candidate: bool,
    claimed: bool,
    offset: Pixels,
    settle: Option<EdgeSettle>,
    generation: u64,
    settle_task: Option<Task<()>>,
}

enum EdgeSwipeStep {
    Ignored,
    Changed,
    Released { generation: u64 },
}

impl EdgeSwipe {
    fn step(&mut self, event: &ScrollEvent, width: Pixels) -> EdgeSwipeStep {
        if self.settle.is_some() {
            return EdgeSwipeStep::Ignored;
        }
        let starting = matches!(event.touch_phase, gpui::TouchPhase::Started);
        let Some(step) = self.pan.step(event) else {
            return EdgeSwipeStep::Ignored;
        };
        if starting {
            self.candidate = self.pan.start().x <= EDGE_WIDTH;
            self.claimed = false;
            self.offset = px(0.);
        }
        match step {
            PanStep::Moved => {
                if !self.candidate {
                    return EdgeSwipeStep::Ignored;
                }
                if !self.claimed {
                    self.claimed =
                        self.pan.axis() == Some(Axis::Horizontal) && self.pan.travel().x > px(0.);
                }
                if !self.claimed {
                    return EdgeSwipeStep::Ignored;
                }
                self.offset = self.pan.travel().x.clamp(px(0.), width);
                EdgeSwipeStep::Changed
            }
            PanStep::Released { flung } => {
                if !self.claimed {
                    self.candidate = false;
                    return EdgeSwipeStep::Ignored;
                }
                let back = self.offset > width * 0.35
                    || (flung.x >= FLING_SPEED && self.offset >= px(40.));
                let to = if back { width } else { px(0.) };
                self.generation += 1;
                let generation = self.generation;
                self.settle = Some(EdgeSettle {
                    from: self.offset,
                    to,
                    back,
                    generation,
                });
                self.claimed = false;
                self.candidate = false;
                EdgeSwipeStep::Released { generation }
            }
        }
    }

    /// Whether a horizontal edge pan is moving the page or settling, so this event must not
    /// reach a vertical scroller underneath.
    fn is_active(&self) -> bool {
        self.claimed || self.settle.is_some()
    }

    pub fn is_idle(&self) -> bool {
        !self.is_active() && self.offset == px(0.)
    }

    /// Ends the settle this generation belongs to. `Some(true)` means the owner goes back now.
    fn finish_settle(&mut self, generation: u64) -> Option<bool> {
        let settle = self.settle.as_ref()?;
        if settle.generation != generation {
            return None;
        }
        let back = settle.back;
        self.settle = None;
        self.offset = px(0.);
        self.settle_task = None;
        Some(back)
    }

    pub fn offset_for_render(&self) -> EdgeSwipeRender {
        if let Some(settle) = &self.settle {
            EdgeSwipeRender::Settling {
                from: settle.from,
                to: settle.to,
                generation: settle.generation,
            }
        } else {
            EdgeSwipeRender::At(self.offset)
        }
    }
}

/// One touch event in the edge swipe of `owner`'s page, which `go_back` leaves once a long
/// enough swipe has settled. Claimed events stop here, so they can't also scroll the page.
pub fn pan<T: 'static>(
    owner: &mut T,
    swipe: fn(&mut T) -> &mut EdgeSwipe,
    go_back: fn(&mut T, &mut Window, &mut Context<T>),
    event: &ScrollEvent,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let width = window.viewport_size().width;
    match swipe(owner).step(event, width) {
        EdgeSwipeStep::Changed => {
            cx.stop_propagation();
            cx.notify();
        }
        EdgeSwipeStep::Released { generation } => {
            cx.stop_propagation();
            let task = cx.spawn_in(window, async move |owner, cx| {
                cx.background_executor().timer(SETTLE_DURATION).await;
                owner
                    .update_in(cx, |owner, window, cx| {
                        if swipe(owner).finish_settle(generation) == Some(true) {
                            go_back(owner, window, cx);
                        }
                        cx.notify();
                    })
                    .ok();
            });
            swipe(owner).settle_task = Some(task);
            cx.notify();
        }
        EdgeSwipeStep::Ignored => {
            if swipe(owner).is_active() {
                cx.stop_propagation();
            }
        }
    }
}

pub enum EdgeSwipeRender {
    At(Pixels),
    Settling {
        from: Pixels,
        to: Pixels,
        generation: u64,
    },
}

/// A capture-phase listener for an owner's edge swipe. Add it as the last child over the page.
pub fn edge_swipe_layer(
    on_pan: impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    touch_pan_layer(DispatchPhase::Capture, on_pan)
}

/// The swiping page over the page underneath: the under page dimmed at the left, the top page
/// following the finger with a one-pixel edge line.
pub fn render_edge_swipe(
    under_page: AnyElement,
    page: AnyElement,
    width: Pixels,
    border: gpui::Hsla,
    background: gpui::Hsla,
    render: EdgeSwipeRender,
) -> AnyElement {
    let (offset, settling) = match render {
        EdgeSwipeRender::At(offset) => (offset, None),
        EdgeSwipeRender::Settling {
            from,
            to,
            generation,
        } => (from, Some((to, generation))),
    };
    let progress = if width > px(0.) {
        (offset / width).clamp(0., 1.)
    } else {
        0.
    };
    let scrim = div()
        .absolute()
        .inset_0()
        .bg(black().opacity(0.3 * progress));
    let top = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(offset)
        .w(width)
        .bg(background)
        .border_l_1()
        .border_color(border)
        .child(page);
    let (scrim, top) = if let Some((to, generation)) = settling {
        let end_progress = if width > px(0.) {
            (to / width).clamp(0., 1.)
        } else {
            0.
        };
        let start_opacity = 0.3 * progress;
        let opacity_distance = 0.3 * end_progress - start_opacity;
        let scrim = scrim
            .with_animation(
                ("edge-swipe-scrim", generation),
                Animation::new(SETTLE_DURATION).with_easing(ease_out_quint()),
                move |this, delta| {
                    this.bg(black().opacity(start_opacity + opacity_distance * delta))
                },
            )
            .into_any_element();
        let distance = to - offset;
        let top = top
            .with_animation(
                ("edge-swipe-page", generation),
                Animation::new(SETTLE_DURATION).with_easing(ease_out_quint()),
                move |this, delta| this.left(offset + distance * delta),
            )
            .into_any_element();
        (scrim, top)
    } else {
        (scrim.into_any_element(), top.into_any_element())
    };
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(div().absolute().inset_0().child(under_page))
        .child(scrim)
        .child(top)
        .into_any_element()
}
