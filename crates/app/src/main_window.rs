//! The one window the app opens: its frame, client-side decorations, and minimum size.

use gpui::{Bounds, Pixels, Size, WindowDecorations, WindowOptions, point, px, size};

use crate::APP_ID;

/// As Zed's (`references/zed/crates/zed/src/zed.rs`), for every window agentZ opens: under it
/// the title bar's controls no longer fit.
pub(crate) const WINDOW_MIN_SIZE: Size<Pixels> = size(px(360.), px(240.));

pub(crate) fn main_window_options(bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            // X11's own frame shows it when client-side decorations fall back.
            title: cfg!(target_os = "linux").then(|| "agentZ".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(12.), px(12.))),
        }),
        // The shell draws its own title bar and handles its drag and double-click,
        // as Zed's does. Left to AppKit too, macOS 27 zooms the window on the
        // double-click as well, so it zooms and immediately unzooms.
        app_owns_titlebar_drag: true,
        // On Linux, the frame too where the desktop lets it (Zed's default), and
        // the desktop entry's name, which Wayland matches the window to.
        window_decorations: Some(WindowDecorations::Client),
        window_min_size: Some(WINDOW_MIN_SIZE),
        app_id: Some(APP_ID.to_string()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_window_has_zeds_minimum_size() {
        let bounds = gpui::bounds(point(px(0.), px(0.)), size(px(1440.), px(900.)));
        assert_eq!(
            main_window_options(bounds).window_min_size,
            Some(size(px(360.), px(240.)))
        );
        assert!(WINDOW_MIN_SIZE.width >= px(360.));
    }
}
