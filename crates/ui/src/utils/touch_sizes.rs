use gpui::{App, Global, Pixels, px};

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
