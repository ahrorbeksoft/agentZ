use std::{
    cell::Cell,
    ffi::{c_uint, c_void},
};

use gpui::Pixels;
use gpui_util::ResultExt;
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SPI_SETWHEELSCROLLCHARS,
    SPI_SETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SystemParametersInfoW,
};

/// Windows settings pulled from SystemParametersInfo
/// https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-systemparametersinfow
#[derive(Default, Debug, Clone)]
pub(crate) struct WindowsSystemSettings {
    pub(crate) mouse_wheel_settings: MouseWheelSettings,
}

/// How far one wheel notch scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WheelScrollAmount {
    /// One screen, for the "One screen at a time" setting.
    Page,
    /// A number of lines, or characters for horizontal scrolling.
    Units(u32),
}

impl WheelScrollAmount {
    fn from_system_parameter(value: u32) -> Self {
        /// Not exposed by the `windows` crate.
        const WHEEL_PAGESCROLL: u32 = u32::MAX;

        match value {
            WHEEL_PAGESCROLL => Self::Page,
            units => Self::Units(units),
        }
    }

    /// The lines, or characters, this many notches scroll in a window that's `window_extent` long
    /// that way. GPUI's scroll events have no unit for a page, so a page is most of the window.
    pub(crate) fn distance(self, notches: f32, window_extent: Pixels) -> f32 {
        /// What `gpui::list` takes for a line.
        const LINE_HEIGHT: f32 = 20.;
        /// About what a thread shows of an 800 px window, under its bars and above the message
        /// box. A whole window would pass over text that was never on the screen.
        const PAGE_SHARE: f32 = 0.75;

        match self {
            Self::Page => notches * (window_extent.as_f32() * PAGE_SHARE / LINE_HEIGHT).max(1.),
            Self::Units(units) => notches * units as f32,
        }
    }
}

impl Default for WheelScrollAmount {
    fn default() -> Self {
        Self::Units(0)
    }
}

#[derive(Default, Debug, Clone)]
pub(crate) struct MouseWheelSettings {
    /// SEE: SPI_GETWHEELSCROLLCHARS
    pub(crate) wheel_scroll_chars: Cell<WheelScrollAmount>,
    /// SEE: SPI_GETWHEELSCROLLLINES
    pub(crate) wheel_scroll_lines: Cell<WheelScrollAmount>,
}

impl WindowsSystemSettings {
    pub(crate) fn new() -> Self {
        let mut settings = Self::default();
        settings.init();
        settings
    }

    fn init(&mut self) {
        self.mouse_wheel_settings.update();
    }

    pub(crate) fn update(&self, wparam: usize) {
        match SYSTEM_PARAMETERS_INFO_ACTION(wparam as u32) {
            SPI_SETWHEELSCROLLLINES | SPI_SETWHEELSCROLLCHARS => self.update_mouse_wheel_settings(),
            _ => {}
        }
    }

    fn update_mouse_wheel_settings(&self) {
        self.mouse_wheel_settings.update();
    }
}

impl MouseWheelSettings {
    fn update(&self) {
        self.update_wheel_scroll_chars();
        self.update_wheel_scroll_lines();
    }

    fn update_wheel_scroll_chars(&self) {
        let mut value = c_uint::default();
        let result = unsafe {
            SystemParametersInfoW(
                SPI_GETWHEELSCROLLCHARS,
                0,
                Some((&mut value) as *mut c_uint as *mut c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
            )
        };

        let value = WheelScrollAmount::from_system_parameter(value);
        if result.log_err() != None && self.wheel_scroll_chars.get() != value {
            self.wheel_scroll_chars.set(value);
        }
    }

    fn update_wheel_scroll_lines(&self) {
        let mut value = c_uint::default();
        let result = unsafe {
            SystemParametersInfoW(
                SPI_GETWHEELSCROLLLINES,
                0,
                Some((&mut value) as *mut c_uint as *mut c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
            )
        };

        let value = WheelScrollAmount::from_system_parameter(value);
        if result.log_err() != None && self.wheel_scroll_lines.get() != value {
            self.wheel_scroll_lines.set(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WheelScrollAmount;
    use gpui::px;

    #[test]
    fn one_screen_at_a_time_scrolls_most_of_the_window() {
        let distance = |parameter, notches| {
            WheelScrollAmount::from_system_parameter(parameter).distance(notches, px(800.))
        };
        assert_eq!(distance(3, -2.), -6.);
        assert_eq!(distance(0, 1.), 0.);
        assert_eq!(distance(u32::MAX, 1.), 30.);
        assert_eq!(distance(u32::MAX, -0.5), -15.);
    }
}
