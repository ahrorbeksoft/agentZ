use gpui::{
    AnyElement, App, Global, InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels,
    Styled as _, Window, anchored, black, div, point, px,
};

/// The height a finger needs of what it presses, as Apple's guidelines have it.
pub const TOUCH_HEIGHT: Pixels = px(44.);

/// Whether the window is worked with fingers: lists and menus then have rows as high as
/// [`TOUCH_HEIGHT`] and larger text, and no key hints.
struct TouchSizes(bool);

impl Global for TouchSizes {}

/// Turns the sizes for fingers on or off for the whole application.
pub fn set_touch_sizes(touch: bool, cx: &mut App) {
    if has_touch_sizes(cx) != touch {
        cx.set_global(TouchSizes(touch));
        crate::KeyBinding::set_default_visibility(cx, !touch);
    }
}

pub fn has_touch_sizes(cx: &App) -> bool {
    cx.try_global::<TouchSizes>().is_some_and(|sizes| sizes.0)
}

/// The rem size of a list or a menu a finger works: its 14 px text at 16 px, in the text size
/// the user picked.
pub fn touch_rem_size(rem_size: Pixels, cx: &App) -> Pixels {
    if has_touch_sizes(cx) {
        rem_size * (16. / 14.)
    } else {
        rem_size
    }
}

/// What an open menu lays over the window under itself where fingers work it, as phones do: a
/// tap outside the menu closes it and presses nothing else.
pub fn touch_menu_backdrop(window: &Window, cx: &App) -> Option<AnyElement> {
    const DIM: f32 = 0.2;
    has_touch_sizes(cx).then(|| {
        let size = window.viewport_size();
        anchored()
            .position(point(px(0.), px(0.)))
            .child(
                div()
                    .w(size.width)
                    .h(size.height)
                    .occlude()
                    .bg(black().opacity(DIM)),
            )
            .into_any_element()
    })
}
