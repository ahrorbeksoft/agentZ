use gpui::{App, BoxShadow, Hsla, Pixels, point, px};
use theme::ActiveTheme as _;

/// The width of the keyboard focus ring, as t3code's `focus-visible:ring-2`.
const FOCUS_RING_WIDTH: Pixels = px(2.);

/// Keyboard focus, as t3code draws it (`focus-visible:ring-2 ring-inset ring-ring`): a 2 px ring
/// inside the element in the theme's focus color, so it takes no room and never looks like a
/// second pick, which is marked with a fill or the accent. Set it from `focus_visible`.
pub fn focus_ring(cx: &App) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: cx.theme().colors().border_focused,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: FOCUS_RING_WIDTH,
        inset: true,
    }]
}

/// [`focus_ring`] for a control filled with the accent or red, which the focus color wouldn't
/// show on: a line in its text's color, just inside its edge.
pub fn focus_ring_on_fill(fill: Hsla, text: Hsla) -> Vec<BoxShadow> {
    let line = |color, spread_radius| BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius,
        inset: true,
    };
    vec![
        line(text, FOCUS_RING_WIDTH * 2.),
        line(fill, FOCUS_RING_WIDTH),
    ]
}
