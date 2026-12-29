//! Responsive viewport breakpoints, chrome choice, touch detection, and browser safe-area
//! insets (`design/mobile-view`, topics 1 A, 2 A, 15 A, 16 B–E).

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
        if is_phone_screen() {
            return Self::Phone;
        }
        Self::from_width(window.viewport_size().width)
    }

    pub fn is_phone(self) -> bool {
        self == Self::Phone
    }

    pub fn is_tablet(self) -> bool {
        self == Self::Tablet
    }
}

/// A touch screen whose short side is narrower than this is a phone's, however it's held: turned
/// sideways it's as wide as a small tablet, but has no height for a tablet's two columns.
#[cfg(target_family = "wasm")]
const PHONE_SCREEN_SIDE: i32 = 500;

/// Whether the browser runs on a phone's screen. The screen, not the window: an open keyboard
/// makes a tablet's window as low as a phone's. Asked once, as layouts ask many times a frame.
#[cfg(target_family = "wasm")]
fn is_phone_screen() -> bool {
    thread_local! {
        static IS_PHONE_SCREEN: std::cell::OnceCell<bool> = const { std::cell::OnceCell::new() };
    }
    IS_PHONE_SCREEN.with(|is_phone| {
        *is_phone.get_or_init(|| {
            has_coarse_pointer()
                && web_sys::window()
                    .and_then(|window| window.screen().ok())
                    .and_then(|screen| Some(screen.width().ok()?.min(screen.height().ok()?)))
                    .is_some_and(|side| side > 0 && side < PHONE_SCREEN_SIDE)
        })
    })
}

#[cfg(not(target_family = "wasm"))]
fn is_phone_screen() -> bool {
    false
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

#[cfg(test)]
thread_local! {
    static DESKTOP_CHROME_FOR_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this app keeps its desktop chrome at every width. The native app does: a narrow
/// window is a narrow desktop, with its title bar and window controls compacted. The web app
/// doesn't: there the phone breakpoint brings its touch chrome. Tests stand in for the web app
/// unless they ask for the desktop's, so phone-chrome tests written without a platform in mind
/// keep exercising the phone chrome.
#[cfg(test)]
pub fn keeps_desktop_chrome() -> bool {
    DESKTOP_CHROME_FOR_TEST.with(std::cell::Cell::get)
}

/// Whether this app keeps its desktop chrome at every width. The native app does: a narrow
/// window is a narrow desktop, with its title bar and window controls compacted. The web app
/// doesn't: there the phone breakpoint brings its touch chrome.
#[cfg(all(not(test), not(target_family = "wasm")))]
pub fn keeps_desktop_chrome() -> bool {
    true
}

/// Whether this app keeps its desktop chrome at every width: in the browser it doesn't.
#[cfg(all(not(test), target_family = "wasm"))]
pub fn keeps_desktop_chrome() -> bool {
    false
}

/// Gives a test the native app's desktop chrome until the guard drops. It resets rather than
/// restoring a previous value: tests don't nest platform choices, and a leaked previous true
/// would make unrelated phone tests platform-dependent.
#[cfg(test)]
pub fn desktop_chrome_for_test() -> DesktopChromeGuard {
    DESKTOP_CHROME_FOR_TEST.with(|desktop| desktop.set(true));
    DesktopChromeGuard
}

#[cfg(test)]
pub struct DesktopChromeGuard;

#[cfg(test)]
impl Drop for DesktopChromeGuard {
    fn drop(&mut self) {
        DESKTOP_CHROME_FOR_TEST.with(|desktop| desktop.set(false));
    }
}

/// Whether the phone breakpoint brings the web app's phone chrome. On native a narrow window
/// keeps the desktop chrome instead.
pub fn has_phone_chrome(window: &Window) -> bool {
    is_phone(window) && !keeps_desktop_chrome()
}

/// Whether the window is under the phone breakpoint in the native app's desktop chrome.
pub fn is_narrow_desktop(window: &Window) -> bool {
    is_phone(window) && keeps_desktop_chrome()
}

/// Whether the sidebar has no room beside the content and opens over it instead: on a touch
/// tablet held upright, or in a narrow desktop window. A wider desktop window keeps it whatever
/// its height, as half a screen is often taller than wide.
pub fn sidebar_is_drawer(window: &Window) -> bool {
    (is_tablet_portrait(window) && is_touch_layout(window)) || is_narrow_desktop(window)
}

/// Whether the device's own pointer is a finger. Only a browser runs on one.
fn has_coarse_pointer() -> bool {
    #[cfg(target_family = "wasm")]
    return web_sys::window()
        .and_then(|window| window.match_media("(pointer: coarse)").ok().flatten())
        .is_some_and(|query| query.matches());
    #[cfg(not(target_family = "wasm"))]
    false
}

/// Whether typing takes a software keyboard, which giving a text the focus brings up. A narrow
/// browser window on a computer has the phone's page without it. Tests stand in for a phone.
pub fn is_touch_device() -> bool {
    cfg!(test) || has_coarse_pointer()
}

/// Whether the device has a coarse (touch) pointer or shows the web app's phone chrome, so we
/// hide keyboard shortcut hints, window controls, resize handles, and hover-only affordances
/// (`design/mobile-view`, topic 16 A–E). A narrow native window keeps its mouse chrome.
pub fn is_touch_layout(window: &Window) -> bool {
    let coarse = has_coarse_pointer();
    #[cfg(test)]
    if stands_in_for_a_desktop_pane() {
        return coarse;
    }
    coarse || has_phone_chrome(window)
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
            // Sampled by GPUI before each frame. Without what a keyboard covers: the window
            // ends above that.
            let gpui::Edges {
                top,
                right,
                bottom,
                left,
            } = gpui_web::safe_area();
            return Self {
                top,
                bottom,
                left,
                right,
            };
        }
        #[cfg(not(target_family = "wasm"))]
        {
            Self::default()
        }
    }
}
