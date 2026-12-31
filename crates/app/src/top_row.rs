//! The window's top row. There is no title bar over it: whatever is at the window's top has the
//! window's own things in its header. The shell draws what's at the left (`shell/title_bar.rs`)
//! over the sidebar, or with the sidebar closed over the header that starts there, which leaves
//! it [`TopRow::left`]. The header that ends the row leaves the window's buttons their room, and
//! a thread's has the side panel's icon at its end. Each empty part of the row moves the window.

use std::cell::Cell;

use gpui::{App, Decorations, Global, MouseButton, Stateful, WindowControlArea};
use ui::{Tooltip, prelude::*};

use crate::ToggleSidePanel;

thread_local! {
    /// A press on an empty part of the row, which moves the window once the pointer does.
    static PRESSED: Cell<bool> = const { Cell::new(false) };
    /// The last press in the row was on something in it ([`holds_press`]).
    static HELD: Cell<bool> = const { Cell::new(false) };
}

/// What the headers at the window's top leave room for, as the shell set it for the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TopRow {
    /// What the shell draws over the row's start, with no sidebar there.
    pub left: Pixels,
    /// The window's own buttons at the row's end.
    pub right: Pixels,
    /// How round the window's corner is at the row's start, with no sidebar there, and at its
    /// end (`window_decorations::top_corners`).
    pub left_corner: Pixels,
    pub right_corner: Pixels,
    pub panel_icon: Option<PanelIcon>,
}

/// The side panel's icon, in the header of what has the thread's place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PanelIcon {
    pub is_shown: bool,
    /// Whether there's something to show.
    pub is_enabled: bool,
}

impl Global for TopRow {}

impl TopRow {
    pub(crate) fn get(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// The room at the end of a thread's header: with the side panel open that's the panel's.
    pub(crate) fn thread_right(self) -> Pixels {
        if self.is_panel_shown() {
            px(0.)
        } else {
            self.right
        }
    }

    fn is_panel_shown(self) -> bool {
        self.panel_icon.is_some_and(|icon| icon.is_shown)
    }

    /// Rounds what's drawn at the top of the thread's place with the window's corners it's in.
    pub(crate) fn round_thread<E: Styled>(self, element: E) -> E {
        let element = element.rounded_tl(self.left_corner);
        if self.is_panel_shown() {
            element
        } else {
            element.rounded_tr(self.right_corner)
        }
    }
}

/// The header of what has the thread's place: its padding, the room it leaves, and its empty
/// parts moving the window.
pub(crate) fn thread_header(header: Div, id: &'static str, cx: &App) -> Stateful<Div> {
    let row = TopRow::get(cx);
    moves_window(
        row.round_thread(header)
            .pl(px(8.) + row.left)
            .pr(px(8.) + row.thread_right())
            .id(id),
    )
}

/// `row`, whose empty parts move the window, and on a double click zoom it, as a title bar's
/// do. What's pressed in it says so with `prevent_default`, as every button does, or
/// [`holds_press`], which leaves the press giving focus as it does.
pub(crate) fn moves_window(row: Stateful<Div>) -> Stateful<Div> {
    row.window_control_area(WindowControlArea::Drag)
        .capture_any_mouse_down(|_, _, _| HELD.set(false))
        .on_mouse_down(MouseButton::Left, |_, window, _| {
            if window.default_prevented() {
                HELD.set(true);
            }
            PRESSED.set(!HELD.get());
        })
        // Linux's window menu, where agentZ draws the window's frame.
        .on_mouse_down(MouseButton::Right, |event, window, _| {
            let is_empty = !HELD.get() && !window.default_prevented();
            if is_empty
                && window.window_controls().window_menu
                && matches!(window.window_decorations(), Decorations::Client { .. })
            {
                window.show_window_menu(event.position);
            }
        })
        .on_mouse_up(MouseButton::Left, |_, _, _| PRESSED.set(false))
        .on_mouse_down_out(|_, _, _| PRESSED.set(false))
        .on_mouse_move(|event, window, _| {
            if event.pressed_button != Some(MouseButton::Left) {
                PRESSED.set(false);
            } else if PRESSED.take() {
                window.start_window_move();
            }
        })
        .on_click(|event, window, _| {
            if event.click_count() != 2 || HELD.get() {
                return;
            }
            if cfg!(target_os = "macos") {
                window.titlebar_double_click();
            } else if window.window_controls().maximize && window.is_resizable() {
                window.zoom_window();
            }
        })
}

/// `element`, in a row that [`moves_window`], whose press is its own: a tab, or a crumb.
pub(crate) fn holds_press<E: InteractiveElement>(element: E) -> E {
    element.on_any_mouse_down(|_, _, _| HELD.set(true))
}

/// The side panel's icon, last in the header (the user's word of December 31, 2026), lit while
/// the panel shows.
pub(crate) fn render_panel_icon(cx: &App) -> Option<AnyElement> {
    let PanelIcon {
        is_shown,
        is_enabled,
    } = TopRow::get(cx).panel_icon?;
    Some(
        div()
            .debug_selector(|| "toggle-side-panel".into())
            .flex_none()
            .child(
                IconButton::new(
                    "toggle-side-panel",
                    if is_shown {
                        IconName::ThreadsSidebarRightOpen
                    } else {
                        IconName::ThreadsSidebarRightClosed
                    },
                )
                .icon_size(IconSize::Small)
                .toggle_state(is_shown)
                .disabled(!is_shown && !is_enabled)
                .tooltip(|_, cx| Tooltip::for_action("Toggle Side Panel", &ToggleSidePanel, cx))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSidePanel), cx)),
            )
            .into_any_element(),
    )
}
