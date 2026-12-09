//! The colors agentZ draws over a theme's own (`design/t3-colors`): t3code's quiet fills on Zed
//! themes, and the action color Send is filled with.
//!
//! Zed themes are made for an editor, and their element colors step far from their surfaces (a
//! selected row #43454a on #191a1c), so in agentZ's window they read as heavy blocks. t3code
//! draws rows, your message and lines as its text at a few percent over whatever is under them,
//! and every Zed theme gets the same here. t3code's own palettes (`assets/themes/t3code`) keep
//! their colors, which were made that way.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use gpui::{App, Global, Hsla, Rgba};
use serde::Deserialize;
use theme::{ActiveTheme as _, Theme};
use util::ResultExt as _;

/// The text's share of a hovered row, your message and a line, as t3code's dark sidebar
/// (`color-mix(… foreground 8%, transparent)`).
const QUIET: f32 = 0.08;
/// The text's share of a selected or pressed row, as t3code's active sidebar row.
const QUIET_SELECTED: f32 = 0.11;
/// The text's share of a Send that can't send, as t3code's (`disabled:bg-foreground/12`).
const DISABLED_ACTION: f32 = 0.12;

/// The color of the one thing to press, and of its icon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActionColors {
    pub background: Hsla,
    pub hover: Hsla,
    pub foreground: Hsla,
}

#[derive(Deserialize)]
struct ActionHex {
    background: String,
    hover: String,
    foreground: String,
}

/// t3code's palettes' action colors (their `messageAction`), by theme name, written by
/// `assets/themes/src/t3code.py` with the palettes.
static T3CODE_ACTIONS: LazyLock<HashMap<String, ActionColors>> = LazyLock::new(|| {
    let parse = |hex: &str| Rgba::try_from(hex).log_err().map(Hsla::from);
    serde_json::from_str::<HashMap<String, ActionHex>>(include_str!(
        "theme_colors/t3code_actions.json"
    ))
    .log_err()
    .unwrap_or_default()
    .into_iter()
    .filter_map(|(name, hex)| {
        let colors = ActionColors {
            background: parse(&hex.background)?,
            hover: parse(&hex.hover)?,
            foreground: parse(&hex.foreground)?,
        };
        Some((name, colors))
    })
    .collect()
});

fn is_t3code_palette(theme: &Theme) -> bool {
    T3CODE_ACTIONS.contains_key(theme.name.as_ref())
}

/// Send's colors: a t3code palette's action color, or a Zed theme's accent with white on it, as
/// t3code's own, or black where white wouldn't read.
pub fn action_colors(cx: &App) -> ActionColors {
    let theme = cx.theme();
    if let Some(colors) = T3CODE_ACTIONS.get(theme.name.as_ref()) {
        return *colors;
    }
    let background = Hsla {
        a: 1.,
        ..theme.colors().text_accent
    };
    let foreground = readable_on(background);
    ActionColors {
        background,
        hover: mix(foreground, background, 0.12),
        foreground,
    }
}

/// A Send that can't send: the theme's text at 12% with a muted icon, as t3code's.
pub fn disabled_action_colors(cx: &App) -> ActionColors {
    let colors = cx.theme().colors();
    let background = Hsla {
        a: colors.text.a * DISABLED_ACTION,
        ..colors.text
    };
    ActionColors {
        background,
        hover: background,
        foreground: colors.text_muted,
    }
}

/// The composer's fill. On a t3code palette it's the palette's surface, as t3code's composer
/// has no fill of its own and shows the thread's color inside its outline; on other themes it's
/// raised over the thread, as Zed's popovers are (`design/theme-colors`, topic 2).
pub fn composer_background(cx: &App) -> Hsla {
    let theme = cx.theme();
    let colors = theme.colors();
    if is_t3code_palette(theme) {
        colors.surface_background
    } else {
        colors.elevated_surface_background
    }
}

#[derive(Default)]
struct QuietTheme {
    source: Option<Arc<Theme>>,
    theme: Option<Arc<Theme>>,
}

impl Global for QuietTheme {}

/// `theme` with t3code's quiet fills, or itself for one of t3code's palettes. The same copy is
/// kept while the theme stays, so applying the settings again doesn't change the theme.
pub fn quiet_fills(theme: Arc<Theme>, cx: &mut App) -> Arc<Theme> {
    if is_t3code_palette(&theme) {
        return theme;
    }
    let state = cx.default_global::<QuietTheme>();
    if let (Some(source), Some(quiet)) = (&state.source, &state.theme)
        && Arc::ptr_eq(source, &theme)
    {
        return quiet.clone();
    }
    let quiet = Arc::new(quiet(&theme));
    state.source = Some(theme);
    state.theme = Some(quiet.clone());
    quiet
}

/// Rows, elements (your message, filled buttons) and lines as the theme's text over whatever is
/// under them, so they're as light on a sidebar, the thread or a menu.
fn quiet(theme: &Theme) -> Theme {
    let mut theme = theme.clone();
    let text = theme.styles.colors.text;
    let at = |share: f32| Hsla {
        a: text.a * share,
        ..text
    };
    let colors = &mut theme.styles.colors;
    colors.ghost_element_hover = at(QUIET);
    colors.ghost_element_active = at(QUIET_SELECTED);
    colors.ghost_element_selected = at(QUIET_SELECTED);
    colors.element_background = at(QUIET);
    colors.element_hover = at(QUIET_SELECTED);
    colors.element_active = at(QUIET_SELECTED);
    colors.element_selected = at(QUIET_SELECTED);
    colors.border = at(QUIET);
    colors.border_variant = at(QUIET);
    theme
}

/// White, if an icon in it reads on `background` (3:1, WCAG's contrast for graphics), else black.
fn readable_on(background: Hsla) -> Hsla {
    let luminance = relative_luminance(background.to_rgb());
    if 1.05 / (luminance + 0.05) >= 3. {
        gpui::white()
    } else {
        gpui::black()
    }
}

fn relative_luminance(color: Rgba) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

/// `color` at `share` over `base`, solid.
fn mix(color: Hsla, base: Hsla, share: f32) -> Hsla {
    let (color, base) = (color.to_rgb(), base.to_rgb());
    let channel = |color: f32, base: f32| color * share + base * (1. - share);
    Rgba {
        r: channel(color.r, base.r),
        g: channel(color.g, base.g),
        b: channel(color.b, base.b),
        a: 1.,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_t3code_palette_has_its_action_color() {
        for family in ["T3 Code", "Ocean", "Grove", "Ember", "Iris", "T3 Chat"] {
            for appearance in ["Dark", "Light"] {
                let name = format!("{family} {appearance}");
                assert!(
                    T3CODE_ACTIONS.contains_key(&name),
                    "{name} has no action color"
                );
            }
        }
        assert_eq!(T3CODE_ACTIONS.len(), 12);
    }

    #[test]
    fn the_action_icon_reads_on_its_color() {
        let blue: Hsla = Rgba::try_from("#3474f0").expect("a color").into();
        assert_eq!(readable_on(blue), gpui::white());
        let light_blue: Hsla = Rgba::try_from("#74ade8").expect("a color").into();
        assert_eq!(readable_on(light_blue), gpui::black());
    }
}
