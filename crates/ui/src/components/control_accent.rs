//! agentZ's addition to Zed's toggles: the color a control that's on is filled with, and the edge
//! of one that's off. The app sets the first to its action color, as t3code fills switches,
//! checkboxes, radio buttons and sliders with its `--primary` (t3code #25251: "action and state
//! use the accent"), which `ui` can't compute by itself.

use gpui::{App, Global, Hsla};
use theme::ActiveTheme as _;

/// A control's colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlAccent {
    /// A switch's track while it's on, a checked checkbox, a picked radio button.
    pub fill: Hsla,
    /// The check or dot drawn on the fill.
    pub mark: Hsla,
    /// A switch's knob while it's on.
    pub thumb: Hsla,
    /// The edge of an empty box, an unpicked circle or a switch that's off, which shows on
    /// whatever is behind it, where a theme's hairlines don't.
    pub edge: Hsla,
}

struct GlobalControlAccent(fn(&App) -> ControlAccent);

impl Global for GlobalControlAccent {}

/// Draws controls with what `accent` gives for the current theme.
pub fn set_control_accent(accent: fn(&App) -> ControlAccent, cx: &mut App) {
    cx.set_global(GlobalControlAccent(accent));
}

/// The colors controls are drawn with: the app's, or ones made of the theme's accent and text.
pub fn control_accent(cx: &App) -> ControlAccent {
    if let Some(accent) = cx.try_global::<GlobalControlAccent>() {
        return (accent.0)(cx);
    }
    let colors = cx.theme().colors();
    ControlAccent {
        fill: Hsla {
            a: 1.,
            ..colors.border_focused
        },
        mark: colors.background,
        thumb: colors.background,
        edge: colors.text.opacity(0.45),
    }
}
