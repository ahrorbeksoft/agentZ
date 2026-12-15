//! Responsive viewport breakpoints, touch detection, and browser safe-area insets
//! (`design/mobile-view`, topics 1 A, 2 A, 15 A, 16 B–E).

use gpui::{Pixels, Window, px};

// Tests of a narrow pane in a desktop window stand a small window in for it: this switch
// keeps `is_phone`/`is_touch_layout` answering false, as a desktop window that wide would.
#[cfg(test)]
thread_local! {
    static PANE_IN_DESKTOP_WINDOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tells `is_phone`/`is_touch_layout` this test's small window stands for a pane of a
/// desktop window, so they answer false as they would in it.
#[cfg(test)]
pub fn stand_in_for_a_desktop_pane() {
    PANE_IN_DESKTOP_WINDOW.with(|pane| pane.set(true));
}

#[cfg(test)]
fn stands_in_for_a_desktop_pane() -> bool {
    PANE_IN_DESKTOP_WINDOW.with(std::cell::Cell::get)
}

/// Below this width, the app renders one pane at a time with phone chrome and bottom sheets.
pub const PHONE_BREAKPOINT: Pixels = px(640.);
/// Between `PHONE_BREAKPOINT` and this width, the app uses the tablet layout (side-by-side in
/// landscape, overlay sidebar in portrait). Above it, the desktop layout runs unchanged.
pub const TABLET_BREAKPOINT: Pixels = px(1024.);
/// Apple HIG minimum tap target size for touch surfaces (`design/mobile-view`, topic 16 D).
pub const TOUCH_TARGET_MIN: Pixels = px(44.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewportClass {
    Phone,
    Tablet,
    Desktop,
}

impl ViewportClass {
    pub fn from_width(width: Pixels) -> Self {
        if width < PHONE_BREAKPOINT {
            Self::Phone
        } else if width < TABLET_BREAKPOINT {
            Self::Tablet
        } else {
            Self::Desktop
        }
    }

    pub fn of(window: &Window) -> Self {
        Self::from_width(window.viewport_size().width)
    }

    pub fn is_phone(self) -> bool {
        self == Self::Phone
    }

    pub fn is_tablet(self) -> bool {
        self == Self::Tablet
    }
}

pub fn is_phone(window: &Window) -> bool {
    #[cfg(test)]
    if stands_in_for_a_desktop_pane() {
        return false;
    }
    ViewportClass::of(window).is_phone()
}

pub fn is_tablet_portrait(window: &Window) -> bool {
    let size = window.viewport_size();
    ViewportClass::from_width(size.width).is_tablet() && size.width < size.height
}

/// Whether the device has a coarse (touch) pointer or is in the phone breakpoint, so we hide
/// keyboard shortcut hints, window controls, resize handles, and hover-only affordances
/// (`design/mobile-view`, topic 16 A–E).
pub fn is_touch_layout(window: &Window) -> bool {
    #[cfg(target_family = "wasm")]
    let coarse = web_sys::window()
        .and_then(|win| win.match_media("(pointer: coarse)").ok().flatten())
        .is_some_and(|mql| mql.matches());
    #[cfg(not(target_family = "wasm"))]
    let coarse = false;
    #[cfg(test)]
    if stands_in_for_a_desktop_pane() {
        return coarse;
    }
    is_phone(window) || coarse
}

/// CSS `env(safe-area-inset-*)` values reported by the browser (for notched iPhones/iPads in
/// standalone home-screen mode, topic 15 A). Zero on desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SafeAreaInsets {
    pub top: Pixels,
    pub bottom: Pixels,
    pub left: Pixels,
    pub right: Pixels,
}

impl SafeAreaInsets {
    pub fn current() -> Self {
        #[cfg(target_family = "wasm")]
        {
            return read_browser_safe_areas();
        }
        #[cfg(not(target_family = "wasm"))]
        {
            Self::default()
        }
    }
}

#[cfg(target_family = "wasm")]
fn read_browser_safe_areas() -> SafeAreaInsets {
    let Some(window) = web_sys::window() else {
        return SafeAreaInsets::default();
    };
    let Some(document) = window.document() else {
        return SafeAreaInsets::default();
    };
    let Some(root) = document.document_element() else {
        return SafeAreaInsets::default();
    };
    let Ok(Some(style)) = window.get_computed_style(&root) else {
        return SafeAreaInsets::default();
    };
    let parse_px = |prop: &str| -> Pixels {
        let value = style.get_property_value(prop).unwrap_or_default();
        let trimmed = value.trim().trim_end_matches("px");
        px(trimmed.parse::<f32>().unwrap_or(0.).max(0.))
    };
    SafeAreaInsets {
        top: parse_px("--sat"),
        bottom: parse_px("--sab"),
        left: parse_px("--sal"),
        right: parse_px("--sar"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_breakpoints_match_spec() {
        assert_eq!(ViewportClass::from_width(px(390.)), ViewportClass::Phone);
        assert_eq!(ViewportClass::from_width(px(639.)), ViewportClass::Phone);
        assert_eq!(ViewportClass::from_width(px(640.)), ViewportClass::Tablet);
        assert_eq!(ViewportClass::from_width(px(834.)), ViewportClass::Tablet);
        assert_eq!(ViewportClass::from_width(px(1023.)), ViewportClass::Tablet);
        assert_eq!(ViewportClass::from_width(px(1024.)), ViewportClass::Desktop);
        assert_eq!(ViewportClass::from_width(px(1440.)), ViewportClass::Desktop);
    }
}
