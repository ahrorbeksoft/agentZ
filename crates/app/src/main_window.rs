//! The one window the app opens: its frame, client-side decorations, minimum size, and where
//! it was left, which it opens at again as Zed's does.

use gpui::{
    App, Bounds, DisplayId, Pixels, Size, Window, WindowBounds, WindowDecorations, WindowOptions,
    point, px, size,
};
use serde::{Deserialize, Serialize};

use crate::APP_ID;
use crate::panel_layouts::PanelLayouts;

/// As Zed's (`references/zed/crates/zed/src/zed.rs`), for every window agentZ opens: under it
/// the title bar's controls no longer fit.
pub(crate) const WINDOW_MIN_SIZE: Size<Pixels> = size(px(360.), px(240.));

/// The window's size the first time.
const DEFAULT_SIZE: Size<Pixels> = size(px(1440.), px(900.));

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WindowState {
    #[default]
    Windowed,
    Maximized,
    FullScreen,
}

/// Where the window was. One that fills the screen has the bounds it goes back to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct WindowPlace {
    #[serde(default)]
    state: WindowState,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    /// The display's id that lasts between runs; its bounds are only good there.
    display: String,
}

/// A display connected now, by the id that lasts.
struct Display {
    id: DisplayId,
    lasting_id: String,
    bounds: Bounds<Pixels>,
}

impl WindowPlace {
    fn new(bounds: WindowBounds, display: String) -> Self {
        let state = match bounds {
            WindowBounds::Windowed(_) => WindowState::Windowed,
            WindowBounds::Maximized(_) => WindowState::Maximized,
            WindowBounds::Fullscreen(_) => WindowState::FullScreen,
        };
        let Bounds { origin, size } = bounds.get_bounds();
        Self {
            state,
            x: origin.x.into(),
            y: origin.y.into(),
            width: size.width.into(),
            height: size.height.into(),
            display,
        }
    }

    /// Where the window opens on the display it was on, moved and shrunk to fit a screen that
    /// has become smaller; `None` when that display is gone.
    fn on(&self, displays: &[Display]) -> Option<(WindowBounds, DisplayId)> {
        let display = displays
            .iter()
            .find(|display| display.lasting_id == self.display)?;
        let screen = display.bounds;
        let size = size(px(self.width), px(self.height))
            .min(&screen.size)
            .max(&WINDOW_MIN_SIZE);
        let room = screen.size - size;
        let origin = point(
            px(self.x)
                .min(screen.origin.x + room.width)
                .max(screen.origin.x),
            px(self.y)
                .min(screen.origin.y + room.height)
                .max(screen.origin.y),
        );
        let bounds = Bounds::new(origin, size);
        let bounds = match self.state {
            WindowState::Windowed => WindowBounds::Windowed(bounds),
            WindowState::Maximized => WindowBounds::Maximized(bounds),
            WindowState::FullScreen => WindowBounds::Fullscreen(bounds),
        };
        Some((bounds, display.id))
    }
}

/// Keeps where the window is, as it's moved and resized. A page has no window of its own.
pub(crate) fn remember_place(window: &Window, cx: &mut App) {
    if cfg!(target_family = "wasm") {
        return;
    }
    let bounds = window.inner_window_bounds();
    let size = bounds.get_bounds().size;
    // Windows gives one that's minimized next to no size.
    if size.width < WINDOW_MIN_SIZE.width || size.height < WINDOW_MIN_SIZE.height {
        return;
    }
    let display = window
        .display(cx)
        .and_then(|display| display.uuid().ok())
        .map(|display| display.to_string());
    if let Some(display) = display {
        let mut place = WindowPlace::new(bounds, display);
        // X11 gives a full-screen window as one of the screen's size, which isn't the size it
        // goes back to.
        if window.is_fullscreen() && place.state != WindowState::FullScreen {
            place = PanelLayouts::window(cx).unwrap_or(place);
            place.state = WindowState::FullScreen;
        }
        PanelLayouts::set_window(place, cx);
    }
}

pub(crate) fn main_window_options(cx: &App) -> WindowOptions {
    let displays: Vec<Display> = cx
        .displays()
        .iter()
        .filter_map(|display| {
            Some(Display {
                id: display.id(),
                lasting_id: display.uuid().ok()?.to_string(),
                bounds: display.bounds(),
            })
        })
        .collect();
    let (window_bounds, display_id) = match PanelLayouts::window(cx)
        .filter(|_| !cfg!(target_family = "wasm"))
        .and_then(|place| place.on(&displays))
    {
        Some((bounds, display)) => (bounds, Some(display)),
        None => (WindowBounds::centered(None, DEFAULT_SIZE, cx), None),
    };
    WindowOptions {
        window_bounds: Some(window_bounds),
        display_id,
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

    fn display(lasting_id: &str, x: f32, width: f32) -> Display {
        Display {
            id: DisplayId::new(x as u64),
            lasting_id: lasting_id.into(),
            bounds: Bounds::new(point(px(x), px(0.)), size(px(width), px(1000.))),
        }
    }

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    /// It opens where it was left, on the same display, as full as it was.
    #[test]
    fn the_window_opens_where_it_was() {
        let left = WindowBounds::Fullscreen(bounds(2100., 40., 1200., 800.));
        let place = WindowPlace::new(left, "second".into());
        let saved = serde_json::to_string(&place).expect("saved");
        let place: WindowPlace = serde_json::from_str(&saved).expect("read");
        let displays = [display("first", 0., 2000.), display("second", 2000., 1500.)];
        assert_eq!(place.on(&displays), Some((left, DisplayId::new(2000))));
        // Unplugged since: the default place.
        assert_eq!(place.on(&displays[..1]), None);
    }

    /// A screen that has become smaller still shows all of it.
    #[test]
    fn the_window_fits_a_smaller_screen() {
        let place = WindowPlace::new(
            WindowBounds::Windowed(bounds(600., 300., 1600., 900.)),
            "only".into(),
        );
        let shown = place.on(&[display("only", 0., 1400.)]);
        assert_eq!(
            shown,
            Some((
                WindowBounds::Windowed(bounds(0., 100., 1400., 900.)),
                DisplayId::new(0)
            ))
        );
    }
}
