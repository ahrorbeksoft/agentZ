//! Windows' caption buttons in agentZ's own title bar (decision 1 A), as Zed's
//! `platform_title_bar` draws them. The platform turns their hitboxes into the matching
//! non-client areas, so hover, Snap layouts and the system close behavior stay Windows'.

use gpui::{AnyElement, Hsla, Pixels, Rgba, Window, WindowControlArea, px};
use ui::prelude::*;

/// The buttons Windows 11 draws in Segoe Fluent Icons; Windows 10 has the same glyphs in
/// Segoe MDL2 Assets.
fn caption_font() -> &'static str {
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;

    let mut version: OSVERSIONINFOW = unsafe { std::mem::zeroed() };
    version.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
    let status = unsafe { RtlGetVersion(&mut version) };
    if status >= 0 && version.dwBuildNumber >= 22000 {
        "Segoe Fluent Icons"
    } else {
        "Segoe MDL2 Assets"
    }
}

pub(crate) fn window_controls(button_height: Pixels, window: &Window, cx: &App) -> AnyElement {
    div()
        .id("windows-window-controls")
        .font_family(caption_font())
        .flex()
        .flex_row()
        .justify_center()
        .content_stretch()
        .h(button_height)
        .child(caption_button(CaptionButton::Minimize, window, cx))
        .child(caption_button(
            if window.is_maximized() {
                CaptionButton::Restore
            } else {
                CaptionButton::Maximize
            },
            window,
            cx,
        ))
        .child(caption_button(CaptionButton::Close, window, cx))
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptionButton {
    Minimize,
    Restore,
    Maximize,
    Close,
}

impl CaptionButton {
    fn id(self) -> &'static str {
        match self {
            Self::Minimize => "minimize",
            Self::Restore => "restore",
            Self::Maximize => "maximize",
            Self::Close => "close",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Minimize => "\u{e921}",
            Self::Restore => "\u{e923}",
            Self::Maximize => "\u{e922}",
            Self::Close => "\u{e8bb}",
        }
    }

    fn control_area(self) -> WindowControlArea {
        match self {
            Self::Close => WindowControlArea::Close,
            Self::Maximize | Self::Restore => WindowControlArea::Max,
            Self::Minimize => WindowControlArea::Min,
        }
    }
}

fn caption_button(button: CaptionButton, window: &Window, cx: &App) -> AnyElement {
    let enabled = match button {
        CaptionButton::Minimize => window.is_minimizable(),
        CaptionButton::Restore | CaptionButton::Maximize => window.is_resizable(),
        CaptionButton::Close => true,
    };
    let (hover_bg, hover_fg, active_bg, active_fg) = match button {
        CaptionButton::Close => {
            let color: Hsla = Rgba {
                r: 232.0 / 255.0,
                g: 17.0 / 255.0,
                b: 32.0 / 255.0,
                a: 1.0,
            }
            .into();
            (
                color,
                gpui::white(),
                color.opacity(0.8),
                gpui::white().opacity(0.8),
            )
        }
        _ => (
            cx.theme().colors().ghost_element_hover,
            cx.theme().colors().text,
            cx.theme().colors().ghost_element_active,
            cx.theme().colors().text,
        ),
    };

    h_flex()
        .id(button.id())
        .justify_center()
        .content_center()
        .occlude()
        // Windows caption buttons are wider than Linux's small frame buttons: 46 px, the
        // width Windows itself gives them, across the title bar's full height.
        .w(px(46.))
        .h_full()
        .text_size(px(10.0))
        .when(!enabled, |style| {
            style.text_color(cx.theme().colors().text_disabled)
        })
        .when(enabled, |style| {
            style
                .hover(|style| style.bg(hover_bg).text_color(hover_fg))
                .active(|style| style.bg(active_bg).text_color(active_fg))
        })
        .window_control_area(button.control_area())
        .child(button.icon())
        .into_any_element()
}
