//! Cell colors in the theme's terms, and the contrast they're drawn with.

use agentz_protocol::terminal::{TerminalColor, TerminalStyle};
use collections::HashMap;
use gpui::{
    App, Font, FontStyle, FontWeight, Hsla, Rgba, StrikethroughStyle, TextRun, UnderlineStyle, px,
};
use theme::{ActiveTheme as _, Theme};
use ui::utils::ensure_minimum_contrast;

use super::grid_layout::GridStyle;

/// Zed's `terminal.minimum_contrast` default.
pub(super) const MINIMUM_CONTRAST: f32 = 45.;

/// Whether the application explicitly picked this foreground color and does not
/// want it adjusted for contrast: 24-bit true color or a 256-color palette entry
/// past the 16 theme-defined ANSI colors.
pub(super) fn is_app_chosen_exact_color(color: TerminalColor) -> bool {
    matches!(
        color,
        TerminalColor::Rgb(..) | TerminalColor::Indexed(16..=255)
    )
}

/// Converts a cell's style to a GPUI text run, for the cells of a run that are `decorative`
/// characters or for the others. Contrasts already worked out are in `contrast_cache`, as in
/// Zed.
pub(super) fn cell_style(
    decorative: bool,
    style: TerminalStyle,
    fg: TerminalColor,
    bg: TerminalColor,
    theme: &Theme,
    grid_style: &GridStyle,
    contrast_cache: &mut HashMap<(Hsla, Hsla), Hsla>,
) -> TextRun {
    let skip_contrast = is_app_chosen_exact_color(fg);
    let mut fg = convert_color(fg, theme);
    let bg = convert_color(bg, theme);

    if !skip_contrast && !decorative {
        let minimum_contrast = grid_style.minimum_contrast;
        fg = *contrast_cache
            .entry((fg, bg))
            .or_insert_with(|| ensure_minimum_contrast(fg, bg, minimum_contrast));
    }

    // Use a dim multiplier that stays close to the existing Alacritty look.
    if style.has(TerminalStyle::DIM) {
        fg.a *= 0.7;
    }

    let underline = (style.has(TerminalStyle::UNDERLINE) || style.has(TerminalStyle::UNDERCURL))
        .then(|| UnderlineStyle {
            color: Some(fg),
            thickness: px(1.0),
            wavy: style.has(TerminalStyle::UNDERCURL),
        });

    let strikethrough = style
        .has(TerminalStyle::STRIKEOUT)
        .then(|| StrikethroughStyle {
            color: Some(fg),
            thickness: px(1.0),
        });

    let weight = if style.has(TerminalStyle::BOLD) {
        FontWeight::BOLD
    } else {
        grid_style.font.weight
    };
    let font_style = if style.has(TerminalStyle::ITALIC) {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    };

    TextRun {
        // A batch counts its own length as cells join it.
        len: 0,
        color: fg,
        background_color: None,
        font: Font {
            weight,
            style: font_style,
            ..grid_style.font.clone()
        },
        underline,
        strikethrough,
    }
}

/// A cell color in the theme's terms.
pub fn convert_color(color: TerminalColor, theme: &Theme) -> Hsla {
    match color {
        // Named colors differ from the palette indices in two places, as alacritty's do.
        TerminalColor::Named(257) => theme.colors().terminal_ansi_background,
        TerminalColor::Named(268) => theme.colors().terminal_dim_foreground,
        TerminalColor::Named(index) => color_at_index(index as usize, theme),
        TerminalColor::Indexed(index) => color_at_index(index as usize, theme),
        TerminalColor::Rgb(r, g, b) => rgba_color(r, g, b),
    }
}

/// Zed's `terminal::get_color_at_index`.
fn color_at_index(index: usize, theme: &Theme) -> Hsla {
    let colors = theme.colors();
    match index {
        0 => colors.terminal_ansi_black,
        1 => colors.terminal_ansi_red,
        2 => colors.terminal_ansi_green,
        3 => colors.terminal_ansi_yellow,
        4 => colors.terminal_ansi_blue,
        5 => colors.terminal_ansi_magenta,
        6 => colors.terminal_ansi_cyan,
        7 => colors.terminal_ansi_white,
        8 => colors.terminal_ansi_bright_black,
        9 => colors.terminal_ansi_bright_red,
        10 => colors.terminal_ansi_bright_green,
        11 => colors.terminal_ansi_bright_yellow,
        12 => colors.terminal_ansi_bright_blue,
        13 => colors.terminal_ansi_bright_magenta,
        14 => colors.terminal_ansi_bright_cyan,
        15 => colors.terminal_ansi_bright_white,
        // 16-231 are a 6x6x6 RGB color cube, mapped to 0-255 using steps defined by XTerm.
        16..=231 => {
            let (r, g, b) = rgb_for_index(index as u8);
            let step = |value: u8| if value == 0 { 0 } else { value * 40 + 55 };
            rgba_color(step(r), step(g), step(b))
        }
        // 232-255 are a 24-step grayscale ramp from (8, 8, 8) to (238, 238, 238).
        232..=255 => {
            let value = (index as u8 - 232) * 10 + 8;
            rgba_color(value, value, value)
        }
        256 => colors.terminal_foreground,
        257 => colors.terminal_background,
        258 => theme.players().local().cursor,
        259 => colors.terminal_ansi_dim_black,
        260 => colors.terminal_ansi_dim_red,
        261 => colors.terminal_ansi_dim_green,
        262 => colors.terminal_ansi_dim_yellow,
        263 => colors.terminal_ansi_dim_blue,
        264 => colors.terminal_ansi_dim_magenta,
        265 => colors.terminal_ansi_dim_cyan,
        266 => colors.terminal_ansi_dim_white,
        267 => colors.terminal_bright_foreground,
        268 => colors.terminal_ansi_black, // 'Dim Background', non-standard color
        _ => gpui::black(),
    }
}

/// The RGB channels in [0, 5] for an index into the 6x6x6 ANSI color cube.
pub(super) fn rgb_for_index(i: u8) -> (u8, u8, u8) {
    let i = i.saturating_sub(16);
    let r = (i - (i % 36)) / 36;
    let g = ((i % 36) - (i % 6)) / 6;
    let b = (i % 36) % 6;
    (r, g, b)
}

fn rgba_color(r: u8, g: u8, b: u8) -> Hsla {
    Rgba {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a: 1.,
    }
    .into()
}

/// The theme's 269 terminal colors, for the server to answer programs that ask for them.
pub fn terminal_palette(cx: &App) -> Vec<[u8; 3]> {
    let theme = cx.theme();
    (0..=268)
        .map(|index| {
            let color = Rgba::from(color_at_index(index, theme));
            let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u8;
            [channel(color.r), channel(color.g), channel(color.b)]
        })
        .collect()
}
