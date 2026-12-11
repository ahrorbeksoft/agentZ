//! The placeholder file headers shown while the panel's first diff is on its way, as t3code's
//! `DiffFileLoadingBoundary` draws them.

use gpui::{Animation, AnimationExt as _, AnyElement, App};
use ui::prelude::*;

/// t3code's skeleton breath: 2.4 seconds, stepped so a handful of frames draws each cycle.
const SKELETON_FPS: f32 = 6.;
const WIDTHS: [f32; 4] = [0.46, 0.60, 0.38, 0.52];

pub(super) fn render_loading_placeholder(cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let skeleton = colors.text_muted.opacity(0.15);
    v_flex()
        .flex_1()
        .min_h_0()
        .children(WIDTHS.into_iter().enumerate().map(|(index, width)| {
            let pill = |width: gpui::DefiniteLength, height: Pixels, radius: Pixels| {
                div()
                    .w(width)
                    .h(height)
                    .rounded(radius)
                    .bg(skeleton)
                    .flex_none()
            };
            div()
                .debug_selector(move || format!("diff-loading-header-{index}"))
                .border_t_1()
                .border_color(colors.border.opacity(0.4))
                .child(
                    h_flex()
                        .h(px(32.))
                        .flex_none()
                        .pl_2()
                        .pr_2p5()
                        .gap_2()
                        .with_animation(
                            ("diff-loading-header", index),
                            Animation::new(std::time::Duration::from_millis(2400))
                                .repeat()
                                .with_max_fps(SKELETON_FPS)
                                .with_easing(skeleton_alpha),
                            |row, alpha| row.opacity(alpha),
                        )
                        .child(
                            h_flex()
                                .w(px(20.))
                                .h_full()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .child(div().size(px(10.)).rounded_full().bg(skeleton)),
                        )
                        .child(pill(px(20.).into(), px(20.), px(5.)))
                        .child(pill(relative(width), px(12.), px(6.)))
                        .child(div().flex_1())
                        .child(pill(px(20.).into(), px(12.), px(6.)))
                        .child(pill(px(20.).into(), px(12.), px(6.))),
                )
        }))
        .into_any_element()
}

/// t3code's `@keyframes skeleton`: hold bright, step down to 55%, hold, then step back.
fn skeleton_alpha(delta: f32) -> f32 {
    fn stepped(from: f32, to: f32, delta: f32) -> f32 {
        let progress = (delta * 4.).ceil().clamp(0., 4.) / 4.;
        from + (to - from) * progress
    }
    if delta < 0.42 {
        1.
    } else if delta < 0.5 {
        stepped(1., 0.55, (delta - 0.42) / 0.08)
    } else if delta < 0.92 {
        0.55
    } else {
        stepped(0.55, 1., (delta - 0.92) / 0.08)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skeleton_pulse_holds_and_steps() {
        assert_eq!(skeleton_alpha(0.), 1.);
        assert_eq!(skeleton_alpha(0.41), 1.);
        assert_eq!(skeleton_alpha(0.49), 0.55);
        assert_eq!(skeleton_alpha(0.6), 0.55);
        assert_eq!(skeleton_alpha(0.99), 1.);
    }
}
