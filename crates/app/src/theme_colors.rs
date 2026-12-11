//! The colors agentZ draws over a theme's own (`design/t3-colors`): t3code's quiet fills on Zed
//! themes, the action color Send, switches, checkboxes and sliders are filled with, the
//! composer's outline and highlight, the ring keyboard focus draws, and the colors of added,
//! deleted and modified changes (t3code's #25251, "color where it means something").
//!
//! Zed themes are made for an editor, and their element colors step far from their surfaces (a
//! selected row #43454a on #191a1c), so in agentZ's window they read as heavy blocks. t3code
//! draws rows, your message and lines as its text at a few percent over whatever is under them,
//! and every Zed theme gets the same here. t3code's own palettes (`assets/themes/t3code`) keep
//! their colors, which were made that way.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use gpui::{App, BoxShadow, Global, Hsla, Pixels, Rgba, point, px};
use serde::Deserialize;
use theme::{ActiveTheme as _, Appearance, Theme};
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

/// What a t3code palette gives the colors agentZ draws over a theme's own.
struct PaletteColors {
    action: ActionColors,
    composer_outline: Hsla,
    composer_highlight: Option<Hsla>,
}

#[derive(Deserialize)]
struct PaletteHex {
    action: ActionHex,
    composer_outline: String,
    composer_highlight: Option<String>,
}

#[derive(Deserialize)]
struct ActionHex {
    background: String,
    hover: String,
    foreground: String,
}

/// t3code's palettes' action colors (their `messageAction`) and composer frames
/// (`ComposerSurface.tsx`), by theme name, written by `assets/themes/src/t3code.py` with the
/// palettes.
static T3CODE_PALETTES: LazyLock<HashMap<String, PaletteColors>> = LazyLock::new(|| {
    let parse = |hex: &str| Rgba::try_from(hex).log_err().map(Hsla::from);
    serde_json::from_str::<HashMap<String, PaletteHex>>(include_str!(
        "theme_colors/t3code_colors.json"
    ))
    .log_err()
    .unwrap_or_default()
    .into_iter()
    .filter_map(|(name, hex)| {
        let colors = PaletteColors {
            action: ActionColors {
                background: parse(&hex.action.background)?,
                hover: parse(&hex.action.hover)?,
                foreground: parse(&hex.action.foreground)?,
            },
            composer_outline: parse(&hex.composer_outline)?,
            composer_highlight: match &hex.composer_highlight {
                Some(highlight) => Some(parse(highlight)?),
                None => None,
            },
        };
        Some((name, colors))
    })
    .collect()
});

fn is_t3code_palette(theme: &Theme) -> bool {
    T3CODE_PALETTES.contains_key(theme.name.as_ref())
}

/// Send's colors: a t3code palette's action color, or a Zed theme's accent with white on it, as
/// t3code's own, or black where white wouldn't read.
pub fn action_colors(cx: &App) -> ActionColors {
    let theme = cx.theme();
    if let Some(palette) = T3CODE_PALETTES.get(theme.name.as_ref()) {
        return palette.action;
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

/// What a control that's on is filled with: a switch's track, a checked checkbox or radio
/// button, a slider's fill. t3code fills them with its `--primary`, which on its palettes is
/// the message action color (`index.css`), so it's Send's color here too.
pub fn control_accent(cx: &App) -> ui::ControlAccent {
    let action = action_colors(cx);
    ui::ControlAccent {
        fill: action.background,
        mark: action.foreground,
        thumb: cx.theme().colors().background,
    }
}

/// The width of the keyboard focus ring, as t3code's `focus-visible:ring-2`.
const FOCUS_RING_WIDTH: Pixels = px(2.);

/// Keyboard focus, as t3code draws it (`focus-visible:ring-2 ring-inset ring-ring`): a 2 px ring
/// inside the element in the theme's focus color, so it takes no room and never looks like a
/// second pick, which is marked with a fill or the accent. Set it from `focus_visible`.
pub fn focus_ring(cx: &App) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: cx.theme().colors().border_focused,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: FOCUS_RING_WIDTH,
        inset: true,
    }]
}

/// The colors of a change, as t3code's (#25251): added green and deleted red, so they lead,
/// and modified a muted blue, so the common case stays quiet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiffColors {
    pub added: Hsla,
    pub deleted: Hsla,
    pub modified: Hsla,
}

/// The theme's added and deleted colors, and t3code's `--diff-modified-icon`: the info color
/// halfway to the muted text on a light theme, and at 65% on a dark one, where a gray mix
/// would stay as bright as the blue. It comes from the info color, which themes keep blue, so
/// a theme's amber "modified" doesn't make every change look like a warning.
pub fn diff_colors(cx: &App) -> DiffColors {
    let theme = cx.theme();
    let status = theme.status();
    let modified = if theme.appearance().is_light() {
        mix(status.info, theme.colors().text_muted, 0.5)
    } else {
        Hsla {
            a: status.info.a * 0.65,
            ..status.info
        }
    };
    DiffColors {
        added: status.created,
        deleted: status.deleted,
        modified,
    }
}

/// A count of added or deleted lines in its color, or muted at zero, as t3code's (`+0` and
/// `-0` in `text-muted-foreground`, `GitActionsControl.tsx`).
pub fn diff_count_color(count: usize, color: Hsla, cx: &App) -> Hsla {
    if count == 0 {
        cx.theme().colors().text_muted
    } else {
        color
    }
}

/// The faint fill that separates a dialog's footer: white at 5% on a dark theme, black at 8%
/// on a light one. The composer's outline uses the same contrast, so the separation survives
/// in both appearances.
pub fn dialog_footer_fill(cx: &App) -> Hsla {
    match cx.theme().appearance {
        Appearance::Dark => gpui::white().opacity(0.05),
        Appearance::Light => gpui::black().opacity(0.08),
    }
}

/// The composer's outline, t3code's `--chat-composer-outline` (`ComposerSurface.tsx`), or a
/// t3code palette's own.
pub fn composer_outline(cx: &App) -> Hsla {
    let theme = cx.theme();
    if let Some(palette) = T3CODE_PALETTES.get(theme.name.as_ref()) {
        return palette.composer_outline;
    }
    dialog_footer_fill(cx)
}

/// The 1 px highlight along the composer's top inside edge on a dark theme, t3code's
/// `--chat-composer-highlight` (white at 3%, or a dark palette's input at 12%); a light theme
/// has none.
pub fn composer_highlight(cx: &App) -> Option<Hsla> {
    let theme = cx.theme();
    if let Some(palette) = T3CODE_PALETTES.get(theme.name.as_ref()) {
        return palette.composer_highlight;
    }
    match theme.appearance {
        Appearance::Dark => Some(gpui::white().opacity(0.03)),
        Appearance::Light => None,
    }
}

/// The composer's shadow: t3code's soft `--shadow-composer` (`0 1px 2px rgb(0 0 0 / 5%)`) on a
/// light theme, and none on a dark one (`dark:shadow-none`).
pub fn composer_shadow(cx: &App) -> Vec<BoxShadow> {
    match cx.theme().appearance {
        Appearance::Light => {
            vec![BoxShadow::new(px(0.), px(1.), gpui::black().opacity(0.05)).blur_radius(px(2.))]
        }
        Appearance::Dark => Vec::new(),
    }
}

/// Send's shadow, t3code's `shadow-xs shadow-message-action/24`: its action color at 24%,
/// 1 px down and 2 px soft.
pub fn action_shadow(action: &ActionColors) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: action.background.opacity(0.24),
        offset: point(px(0.), px(1.)),
        blur_radius: px(2.),
        spread_radius: px(0.),
        inset: false,
    }]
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
    fn every_t3code_palette_has_its_colors() {
        for family in ["T3 Code", "Ocean", "Grove", "Ember", "Iris", "T3 Chat"] {
            for appearance in ["Dark", "Light"] {
                let name = format!("{family} {appearance}");
                let palette = T3CODE_PALETTES
                    .get(&name)
                    .unwrap_or_else(|| panic!("{name} has no colors"));
                // Only t3code's dark composer has a highlight along its top.
                assert_eq!(
                    palette.composer_highlight.is_some(),
                    appearance == "Dark",
                    "{name}'s composer highlight"
                );
            }
        }
        assert_eq!(T3CODE_PALETTES.len(), 12);
    }

    fn use_theme(name: &str, cx: &mut App) {
        let theme = theme::ThemeRegistry::global(cx)
            .get(name)
            .expect("a bundled theme");
        theme::GlobalTheme::update_theme(cx, theme);
    }

    #[gpui::test]
    fn controls_that_are_on_are_filled_with_the_action_color(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            for name in ["T3 Code Dark", "Ocean Light", "One Dark"] {
                use_theme(name, cx);
                let action = action_colors(cx);
                let accent = ui::control_accent(cx);
                assert_eq!(accent.fill, action.background, "{name}");
                assert_eq!(accent.mark, action.foreground, "{name}");
            }
        });
    }

    #[gpui::test]
    fn modified_is_a_muted_blue_from_the_info_color(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            use_theme("T3 Code Dark", cx);
            let info = cx.theme().status().info;
            let colors = diff_colors(cx);
            assert_eq!(colors.modified.a, info.a * 0.65);
            assert_eq!((colors.modified.h, colors.modified.s), (info.h, info.s));
            assert_eq!(colors.added, cx.theme().status().created);
            assert_eq!(colors.deleted, cx.theme().status().deleted);

            use_theme("T3 Code Light", cx);
            let theme = cx.theme();
            let halfway = mix(theme.status().info, theme.colors().text_muted, 0.5);
            assert_eq!(diff_colors(cx).modified, halfway);
            assert_eq!(diff_colors(cx).modified.a, 1.);
        });
    }

    #[gpui::test]
    fn dialog_footer_fills_follow_their_appearance(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            use_theme("One Dark", cx);
            assert_eq!(dialog_footer_fill(cx), gpui::white().opacity(0.05));
            assert_eq!(composer_outline(cx), dialog_footer_fill(cx));

            use_theme("One Light", cx);
            assert_eq!(dialog_footer_fill(cx), gpui::black().opacity(0.08));
            assert_eq!(composer_outline(cx), dialog_footer_fill(cx));
        });
    }

    #[gpui::test]
    fn a_count_of_zero_is_muted(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let added = diff_colors(cx).added;
            assert_eq!(diff_count_color(3, added, cx), added);
            assert_eq!(
                diff_count_color(0, added, cx),
                cx.theme().colors().text_muted
            );
        });
    }

    #[gpui::test]
    fn keyboard_focus_is_a_ring_inside(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let ring = focus_ring(cx);
            assert_eq!(ring.len(), 1);
            assert!(ring[0].inset);
            assert_eq!(ring[0].spread_radius, px(2.));
            assert_eq!(ring[0].blur_radius, px(0.));
            assert_eq!(ring[0].color, cx.theme().colors().border_focused);
        });
    }

    #[test]
    fn the_action_icon_reads_on_its_color() {
        let blue: Hsla = Rgba::try_from("#3474f0").expect("a color").into();
        assert_eq!(readable_on(blue), gpui::white());
        let light_blue: Hsla = Rgba::try_from("#74ade8").expect("a color").into();
        assert_eq!(readable_on(light_blue), gpui::black());
    }
}
