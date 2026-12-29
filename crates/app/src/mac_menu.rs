//! macOS's own menu items, as Zed has them: Services, Hide and Minimize, with their keys. The
//! system gives an app's window none of these itself: they only work through the app's menus.

use gpui::{App, KeyBinding, Menu, MenuItem, SystemMenuType, Window, actions};
use util::ResultExt as _;

actions!(
    agentz,
    [
        /// Hides agentZ.
        Hide,
        /// Hides the other apps.
        HideOthers,
        /// Shows the apps that were hidden.
        ShowAll,
        /// Minimizes the window to the Dock.
        Minimize,
        /// Zooms the window to the screen, or back.
        Zoom,
        /// Fills the screen with the window, or puts it back. An action's name is the app's only
        /// one: `ToggleFullScreen` is the side panel's.
        ToggleWindowFullScreen,
    ]
);

/// The handlers are the app's, so the items work with nothing focused.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| with_active_window(Window::minimize_window, cx));
    cx.on_action(|_: &Zoom, cx| with_active_window(Window::zoom_window, cx));
    cx.on_action(|_: &ToggleWindowFullScreen, cx| {
        with_active_window(Window::toggle_fullscreen, cx)
    });
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("ctrl-cmd-f", ToggleWindowFullScreen, None),
    ]);
}

/// The app menu's, above Quit.
pub fn app_items() -> [MenuItem; 6] {
    [
        MenuItem::os_submenu("Services", SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action("Hide agentZ", Hide),
        MenuItem::action("Hide Others", HideOthers),
        MenuItem::action("Show All", ShowAll),
        MenuItem::separator(),
    ]
}

/// Named "Window", it's where the system lists the app's windows.
pub fn window_menu() -> Menu {
    Menu::new("Window").items([
        MenuItem::action("Minimize", Minimize),
        MenuItem::action("Zoom", Zoom),
    ])
}

fn with_active_window(change: fn(&Window), cx: &mut App) {
    // A key's action runs while its window is being updated, which can't be updated again.
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window() {
            window.update(cx, |_, window, _| change(window)).log_err();
        }
    });
}
