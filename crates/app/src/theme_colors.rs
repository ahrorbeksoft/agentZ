//! The surfaces and accents Settings › Appearance offers (`design/app-redesign` topic 2,
//! `design/december-29` topics 4 and 5), and the colors agentZ draws over a theme's own: a main
//! button's and a deleting one's fill, what Send, switches, checkboxes and sliders are filled
//! with, the edge of a control that's off, the composer's outline and highlight, the ring
//! keyboard focus draws, and the colors of added, deleted and modified changes (t3code's #25251,
//! "color where it means something").
//!
//! Every word has to read on what's behind it, in every surface with every accent
//! (`contrast.rs`; `tests.rs` checks them all, so a surface that doesn't read can't be added).

use std::sync::Arc;

use gpui::{App, BoxShadow, Global, Hsla, Pixels, point, px};
use serde::{Deserialize, Serialize};
use theme::{ActiveTheme as _, Appearance, Theme};

mod contrast;
#[cfg(test)]
mod tests;

use contrast::{MARKS, Toward, WORDS, contrast, mix, until_it_reads};

/// The surfaces to pick from, in the order Settings shows them; the first of each is what the app
/// starts with. Their colors are in `assets/themes/curated/agentz.json`.
pub const DARK_SURFACES: &[&str] = &[
    "Neutral Dark",
    "Warm Studio",
    "Midnight Slate",
    "Pure Black",
    "One Dark",
    "JetBrains Dark",
    "Ocean",
    "Grove",
    "Iris",
    "Ember",
    "JetBrains Islands",
    "Claude Onyx",
    "T3 Code",
    "Claude Warm",
];
pub const LIGHT_SURFACES: &[&str] = &[
    "Warm Paper",
    "Clean Light",
    "Ocean Light",
    "Grove Light",
    "Iris Light",
    "One Light",
];

pub fn surfaces(appearance: Appearance) -> &'static [&'static str] {
    match appearance {
        Appearance::Dark => DARK_SURFACES,
        Appearance::Light => LIGHT_SURFACES,
    }
}

/// The surface `name` names, or the one the app starts with where it names none, as a theme
/// settings kept from before they had only these.
pub fn surface_or_default(name: &str, appearance: Appearance) -> &'static str {
    let surfaces = surfaces(appearance);
    surfaces
        .iter()
        .find(|surface| **surface == name)
        .unwrap_or(&surfaces[0])
}

/// The accent, picked apart from the surface (`design/app-redesign` topic 2 B).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentColor {
    /// The one that comes with the surface.
    Theme,
    #[default]
    Blue,
    Terracotta,
    Emerald,
    Violet,
    Monochrome,
}

impl AccentColor {
    pub const ALL: [Self; 6] = [
        Self::Theme,
        Self::Blue,
        Self::Terracotta,
        Self::Emerald,
        Self::Violet,
        Self::Monochrome,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Theme => "Theme's own",
            Self::Blue => "Blue",
            Self::Terracotta => "Terracotta",
            Self::Emerald => "Emerald",
            Self::Violet => "Violet",
            Self::Monochrome => "Monochrome",
        }
    }

    /// This accent on `surface`, a theme as it's bundled: the one on the screen has the picked
    /// accent in place of its own.
    pub fn on(self, surface: &Theme) -> Hsla {
        let (dark, light) = match self {
            Self::Theme => return surface.colors().border_focused,
            Self::Blue => (0x4f86f7, 0x3b73f5),
            Self::Terracotta => (0xd97757, 0xc96442),
            Self::Emerald => (0x4fb881, 0x1d8a55),
            Self::Violet => (0x9b7cf6, 0x7c5ce0),
            Self::Monochrome => (0xe5e7eb, 0x1c1b18),
        };
        gpui::rgb(match surface.appearance {
            Appearance::Dark => dark,
            Appearance::Light => light,
        })
        .into()
    }
}

/// What words lie on: the sidebar, the thread, a menu or dialog, then a gray button (or your
/// message on a light surface) in the thread and the open card. What isn't a word is on the
/// first three.
fn grounds(theme: &Theme) -> [Hsla; 5] {
    let colors = theme.colors();
    let [sidebar, thread, raised] = plain_grounds(theme);
    [
        sidebar,
        thread,
        raised,
        thread.blend(colors.element_background),
        sidebar.blend(colors.ghost_element_selected),
    ]
}

fn plain_grounds(theme: &Theme) -> [Hsla; 3] {
    let colors = theme.colors();
    [
        colors.panel_background,
        colors.editor_background,
        colors.elevated_surface_background,
    ]
}

fn away_from_the_ground(theme: &Theme) -> Toward {
    match theme.appearance {
        Appearance::Dark => Toward::Lighter,
        Appearance::Light => Toward::Darker,
    }
}

/// `color` for words that lie on a tint of it, `share` of it over the surface: a badge, the
/// "Recommended" on an answer, a project's two letters.
pub fn words_on_tint(color: Hsla, share: f32, cx: &App) -> Hsla {
    let theme = cx.theme();
    until_it_reads(
        color,
        grounds(theme).map(|ground| ground.blend(color.opacity(share))),
        WORDS,
        away_from_the_ground(theme),
    )
}

/// The Usage and Stats sheets' cards' shadow (`design/usage-stats-2` topic 1 B); they're
/// filled as Settings' groups of rows.
pub fn soft_card_shadow(cx: &App) -> Vec<BoxShadow> {
    match cx.theme().appearance {
        Appearance::Dark => vec![
            BoxShadow::new(px(0.), px(6.), gpui::black().opacity(0.22)).blur_radius(px(18.)),
            BoxShadow {
                color: gpui::white().opacity(0.06),
                offset: point(px(0.), px(1.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            },
        ],
        Appearance::Light => {
            vec![BoxShadow::new(px(0.), px(3.), gpui::black().opacity(0.06)).blur_radius(px(12.))]
        }
    }
}

/// A fill, what's drawn on it, and the fill as it's pointed at and pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActionColors {
    pub background: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub foreground: Hsla,
}

impl ActionColors {
    /// `hover` and `pressed` move away from the words, so they only get easier to read.
    fn new(background: Hsla, foreground: Hsla) -> Self {
        let away = if foreground.l > 0.5 {
            gpui::black()
        } else {
            gpui::white()
        };
        Self {
            background,
            hover: mix(away, background, 0.12),
            pressed: mix(away, background, 0.2),
            foreground,
        }
    }

    /// The accent as it's picked, with white on it, or the dark words where white doesn't show.
    fn action(theme: &Theme) -> Self {
        let background = picked_accent(theme);
        let foreground = if contrast(gpui::white(), background) >= MARKS {
            gpui::white()
        } else {
            gpui::black()
        };
        Self {
            hover: mix(foreground, background, 0.12),
            ..Self::new(background, foreground)
        }
    }

    /// The accent under words. A light surface has white ones, and the accent gets darker until
    /// they read; a dark one has whichever of dark and white ones needs the smaller change.
    fn main(theme: &Theme) -> Self {
        let accent = picked_accent(theme);
        let under_white = until_it_reads(accent, [gpui::white()], WORDS, Toward::Darker);
        if theme.appearance == Appearance::Dark {
            let under_dark = until_it_reads(accent, [dark_words()], WORDS, Toward::Lighter);
            if under_dark.l - accent.l <= accent.l - under_white.l {
                return Self::new(under_dark, dark_words());
            }
        }
        Self::new(under_white, gpui::white())
    }

    /// The error color under white words on every surface, so it never looks like a main button
    /// in a warm accent.
    fn danger(theme: &Theme) -> Self {
        let error = theme.status().error;
        let background = if contrast(gpui::white(), error) >= WORDS {
            error
        } else {
            // Some surfaces' red is a pale, very pure one, which glows once it's darker.
            let calm = Hsla {
                s: error.s.min(DANGER_SATURATION),
                ..error
            };
            until_it_reads(calm, [gpui::white()], WORDS, Toward::Darker)
        };
        Self::new(background, gpui::white())
    }
}

/// How pure a deleting button's red may be, about what the first surfaces' are.
const DANGER_SATURATION: f32 = 0.75;

/// Words on a light fill of a dark surface.
pub fn dark_words() -> Hsla {
    gpui::rgb(0x16181d).into()
}

/// The accent as it's picked, for what fills or draws a line; `text_accent` is the one made for
/// words.
fn picked_accent(theme: &Theme) -> Hsla {
    Hsla {
        a: 1.,
        ..theme.colors().border_focused
    }
}

/// The edge of a control that's off, a box, a circle or a switch: the text at the smallest share
/// that shows on the sidebar, the thread, menus and dialogs. Hairlines are for lines.
fn control_edge(theme: &Theme) -> Hsla {
    let text = theme.colors().text;
    let grounds = plain_grounds(theme);
    let shows = |share: f32| {
        grounds
            .iter()
            .all(|ground| contrast(ground.blend(text.opacity(share)), *ground) >= MARKS)
    };
    let percent = (30..100).find(|percent| shows(*percent as f32 / 100.));
    text.opacity(percent.unwrap_or(100) as f32 / 100.)
}

/// What agentZ works out from a theme once, as it's applied, for every button and box to read.
#[derive(Clone, Copy)]
struct ControlColors {
    action: ActionColors,
    main: ActionColors,
    danger: ActionColors,
    edge: Hsla,
}

impl ControlColors {
    fn of(theme: &Theme) -> Self {
        Self {
            action: ActionColors::action(theme),
            main: ActionColors::main(theme),
            danger: ActionColors::danger(theme),
            edge: control_edge(theme),
        }
    }

    fn get(cx: &App) -> Self {
        let theme = cx.theme();
        match cx.try_global::<AppliedTheme>() {
            Some(applied) if Arc::ptr_eq(&applied.theme, theme) => applied.controls,
            _ => Self::of(theme),
        }
    }
}

/// Send's colors, and those of what's on: the picked accent and an icon on it.
pub fn action_colors(cx: &App) -> ActionColors {
    ControlColors::get(cx).action
}

/// The main button's (`design/december-29`, topic 2 A): solid, in the accent.
pub fn main_fill(cx: &App) -> ActionColors {
    ControlColors::get(cx).main
}

/// The button's that deletes something for good: solid red.
pub fn danger_fill(cx: &App) -> ActionColors {
    ControlColors::get(cx).danger
}

/// What a control is drawn with: a switch's track, a checked checkbox or radio button and a
/// slider's fill in Send's color, as t3code fills them with its `--primary`, and the edge of one
/// that's off.
pub fn control_accent(cx: &App) -> ui::ControlAccent {
    let ControlColors { action, edge, .. } = ControlColors::get(cx);
    ui::ControlAccent {
        fill: action.background,
        mark: action.foreground,
        thumb: cx.theme().colors().background,
        edge,
    }
}

/// The composer's fill: raised over the thread, as Zed's popovers are (`design/theme-colors`,
/// topic 2).
pub fn composer_background(cx: &App) -> Hsla {
    cx.theme().colors().elevated_surface_background
}

/// The composer's outline, t3code's `--chat-composer-outline` (`ComposerSurface.tsx`): white at
/// 5% on a dark theme, black at 8% on a light one.
pub fn composer_outline(cx: &App) -> Hsla {
    match cx.theme().appearance {
        Appearance::Dark => gpui::white().opacity(0.05),
        Appearance::Light => gpui::black().opacity(0.08),
    }
}

/// The 1 px highlight along the composer's top inside edge on a dark theme, t3code's
/// `--chat-composer-highlight` (white at 3%); a light theme has none.
pub fn composer_highlight(cx: &App) -> Option<Hsla> {
    match cx.theme().appearance {
        Appearance::Dark => Some(gpui::white().opacity(0.03)),
        Appearance::Light => None,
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

/// The theme on the screen, what it was made from, and the colors worked out for it.
struct AppliedTheme {
    source: Arc<Theme>,
    accent: AccentColor,
    theme: Arc<Theme>,
    controls: ControlColors,
}

impl Global for AppliedTheme {}

/// `surface` with the user's accent in it. The same two give the same theme again, so settings
/// that change something else don't redraw the app.
pub fn apply_accent(surface: Arc<Theme>, accent: AccentColor, cx: &mut App) -> Arc<Theme> {
    if let Some(applied) = cx.try_global::<AppliedTheme>()
        && Arc::ptr_eq(&applied.source, &surface)
        && applied.accent == accent
    {
        return applied.theme.clone();
    }
    let theme = Arc::new(with_accent(&surface, accent.on(&surface)));
    cx.set_global(AppliedTheme {
        source: surface,
        accent,
        theme: theme.clone(),
        controls: ControlColors::of(&theme),
    });
    theme
}

/// `surface` with `accent` where a theme has its own, tinted fills included. Words and links get
/// a shade of it that reads; what's filled or outlined keeps the accent as it's picked.
fn with_accent(surface: &Theme, accent: Hsla) -> Theme {
    let mut theme = surface.clone();
    let words = until_it_reads(
        accent,
        grounds(surface),
        WORDS,
        away_from_the_ground(surface),
    );
    let colors = &mut theme.styles.colors;
    colors.text_accent = words;
    colors.link_text_hover = words;
    colors.icon_accent = accent;
    colors.border_focused = accent;
    colors.border_selected = accent;
    colors.panel_focused_border = accent;
    colors.pane_focused_border = accent;
    colors.drop_target_background = accent.opacity(0.16);
    theme.styles.status.info_background = accent.opacity(0.16);
    theme.styles.status.info_border = accent;
    if let Some(player) = theme.styles.player.0.first_mut() {
        player.cursor = accent;
        player.background = accent;
        player.selection = accent.opacity(0.25);
    }
    theme
}
