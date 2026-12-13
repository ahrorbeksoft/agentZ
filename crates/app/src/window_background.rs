//! A picture of the user's behind the window (`design/appearance`). agentZ draws it under
//! everything and makes the theme's colors partly transparent over it, so it looks the same on
//! every desktop, as Warp's and iTerm2's background images do.
//!
//! Painting a translucent color twice doubles its opacity, and much of agentZ paints a surface's
//! color on a surface of the same color (cards on the thread). So only one layer covers the
//! picture: the editor's color at the opacity the user picked. Every other surface color becomes
//! the least opaque color that shows as it over the editor's, so a card in the editor's color
//! adds nothing, and a sidebar or a selected row shows as it would on a solid window.

#[cfg(target_family = "wasm")]
mod browser;

#[cfg(not(target_family = "wasm"))]
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use gpui::{
    App, Decorations, Global, Hsla, ImageSource, ObjectFit, Rgba, StyledImage as _, img, prelude::*,
};
use theme::Theme;
use ui::prelude::*;
#[cfg(not(target_family = "wasm"))]
use util::ResultExt as _;

use crate::app_settings::{AppSettings, WindowBackground};
use crate::window_decorations::RoundedTopCorners as _;

/// How much of the theme's color covers the picture until the user moves the slider: a hint of
/// the picture, mostly the theme (the board's "A little").
pub const DEFAULT_OPACITY: f32 = 0.88;
/// The most of the picture the slider lets show through. Past about 30%, text over the picture
/// gets hard to read, and people keep it at 10–20%.
pub const MAX_SHOWS_THROUGH: f32 = 0.3;

/// Where Choose… keeps its copies of the user's picture, so moving or deleting the original
/// doesn't change the window: the data directory's `backgrounds`, which the server's pages
/// show it from too. A browser's are kept by its first machine's server
/// ([`agentz_protocol::browser_files`]).
#[cfg(not(target_family = "wasm"))]
fn pictures_dir() -> PathBuf {
    window_pictures::folder(paths::data_dir())
}

/// The copy of the picture named `name`, sharp or softened.
#[cfg(not(target_family = "wasm"))]
fn picture_path(name: &str, soften: bool) -> PathBuf {
    window_pictures::picture_path(&pictures_dir(), name, soften)
}

/// One of a picture's copies.
#[derive(Clone, Debug, PartialEq)]
struct PictureCopy {
    name: String,
    soften: bool,
}

/// The copy as an image to draw: the file natively, fetched from the first machine in a
/// browser.
pub fn picture_source(name: &str, soften: bool) -> ImageSource {
    #[cfg(not(target_family = "wasm"))]
    return ImageSource::from(picture_path(name, soften));
    #[cfg(target_family = "wasm")]
    browser::image_source(browser::ServerPicture {
        name: name.to_string(),
        soften,
    })
}

/// Copies a picture for the window (see `window_pictures`). Returns the copies' name, new for
/// each picture so the window's image cache never shows an old one. Slow; run it in the
/// background.
#[cfg(not(target_family = "wasm"))]
fn import_picture(source: &Path) -> Result<String> {
    window_pictures::import(source, &pictures_dir(), "")
}

/// Deletes the copies of every picture but `keep`'s.
#[cfg(not(target_family = "wasm"))]
fn remove_other_pictures(keep: Option<&str>) -> Result<()> {
    window_pictures::remove_others(&pictures_dir(), keep)
}

/// Lets go of a copy the window no longer shows, which its image cache would keep in memory.
pub fn forget_picture(name: &str, soften: bool, cx: &mut App) {
    #[cfg(not(target_family = "wasm"))]
    ImageSource::from(picture_path(name, soften)).remove_asset(cx);
    #[cfg(target_family = "wasm")]
    cx.remove_asset::<browser::ServerPictureLoader>(&browser::ServerPicture {
        name: name.to_string(),
        soften,
    });
}

/// The copy the window shows for these settings, if it shows one and (natively) it's there.
fn picture_to_show(settings: &AppSettings) -> Option<PictureCopy> {
    if settings.window_background != WindowBackground::Picture {
        return None;
    }
    let copy = PictureCopy {
        name: settings.background_picture.clone()?,
        soften: settings.soften_background_picture,
    };
    #[cfg(not(target_family = "wasm"))]
    if !picture_path(&copy.name, copy.soften).exists() {
        return None;
    }
    Some(copy)
}

/// The picture behind the window, and the layer of the theme's color that covers it.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownPicture {
    copy: PictureCopy,
    /// The editor's color at the user's opacity.
    tint: Hsla,
    /// The editor's color, shown while the picture loads or if it can't be read.
    solid: Hsla,
}

impl ShownPicture {
    /// The copy's file name in the data directory's `backgrounds`, which the server serves the
    /// artifacts pages from.
    pub fn file_name(&self) -> Option<String> {
        Some(window_pictures::file_name(
            &self.copy.name,
            self.copy.soften,
        ))
    }

    /// The layer of the editor's color over the picture.
    pub fn tint(&self) -> Hsla {
        self.tint
    }
}

#[derive(Default)]
struct WindowPicture {
    shown: Option<ShownPicture>,
    /// The last see-through theme made, so applying the settings again keeps the same one.
    see_through: Option<SeeThroughTheme>,
}

impl Global for WindowPicture {}

struct SeeThroughTheme {
    source: Arc<Theme>,
    opacity: f32,
    theme: Arc<Theme>,
}

/// The theme to show for these settings: `theme` itself, or with a picture behind the window,
/// its see-through copy. Remembers the picture for the shell, and says whether it changed.
pub fn apply(theme: Arc<Theme>, settings: &AppSettings, cx: &mut App) -> (Arc<Theme>, bool) {
    let picture = picture_to_show(settings);
    let state = cx.default_global::<WindowPicture>();
    let (theme, shown) = match picture {
        None => (theme, None),
        Some(copy) => {
            let opacity = settings
                .background_picture_opacity
                .clamp(1. - MAX_SHOWS_THROUGH, 1.);
            let see_through = match &state.see_through {
                Some(cached)
                    if Arc::ptr_eq(&cached.source, &theme) && cached.opacity == opacity =>
                {
                    cached.theme.clone()
                }
                _ => {
                    let see_through = Arc::new(see_through(&theme, opacity));
                    state.see_through = Some(SeeThroughTheme {
                        source: theme.clone(),
                        opacity,
                        theme: see_through.clone(),
                    });
                    see_through
                }
            };
            let editor = theme.colors().editor_background;
            let shown = ShownPicture {
                copy,
                tint: Hsla {
                    a: opacity,
                    ..editor
                },
                solid: Hsla { a: 1., ..editor },
            };
            (see_through, Some(shown))
        }
    };
    let changed = state.shown != shown;
    state.shown = shown;
    (theme, changed)
}

/// The picture the window shows behind everything, if any.
pub fn shown_picture(cx: &App) -> Option<ShownPicture> {
    cx.try_global::<WindowPicture>()?.shown.clone()
}

/// The theme the window's see-through one was made from, while a picture shows, for colors
/// that must stay solid over it.
pub fn solid_theme(cx: &App) -> Option<Arc<Theme>> {
    let state = cx.try_global::<WindowPicture>()?;
    state.shown.as_ref()?;
    Some(state.see_through.as_ref()?.source.clone())
}

/// The editor's color for a mark drawn in it on a filled shape (Send's arrow, a badge's count):
/// solid while a picture shows, as the see-through theme's is clear and the mark would vanish.
pub fn solid_editor_background(cx: &App) -> Hsla {
    solid_theme(cx).map_or_else(
        || cx.theme().colors().editor_background,
        |theme| theme.colors().editor_background,
    )
}

/// What to paint a surface's color over where it must hide what's under it, as a cover over the
/// end of a long title does: while a picture shows, the editor's color, solid, which the
/// surfaces' colors are drawn to show over; otherwise nothing, as they're solid themselves.
pub fn solid_backdrop(cx: &App) -> Hsla {
    cx.try_global::<WindowPicture>()
        .and_then(|state| state.shown.as_ref())
        .map_or(gpui::transparent_black(), |picture| picture.solid)
}

/// A solid color mixed from the theme's (over [`solid_backdrop`]), made see-through as the
/// theme's own surfaces are while a picture shows.
pub fn see_through_color(color: Hsla, cx: &App) -> Hsla {
    match cx
        .try_global::<WindowPicture>()
        .and_then(|state| state.shown.as_ref())
    {
        Some(picture) => overlay(color, picture.solid.to_rgb()),
        None => color,
    }
}

/// The picture filling the window, under the theme's color, for the shell to put first.
pub fn render_picture(picture: ShownPicture, decorations: Decorations) -> impl IntoElement {
    let ShownPicture { copy, tint, solid } = picture;
    let rounded = move |element: Div| match decorations {
        Decorations::Client { tiling } => element.rounded_top_corners(tiling),
        Decorations::Server => element,
    };
    let solid_fill = move || rounded(div().size_full().bg(solid)).into_any_element();
    div()
        .absolute()
        .inset_0()
        .child(
            img(picture_source(&copy.name, copy.soften))
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .map(|picture| match decorations {
                    Decorations::Client { tiling } => picture.rounded_top_corners(tiling),
                    Decorations::Server => picture,
                })
                .with_loading(solid_fill)
                .with_fallback(solid_fill),
        )
        .child(rounded(div().absolute().inset_0().bg(tint)))
}

/// `theme` with its surfaces partly transparent, for a window whose only cover over the picture
/// is the editor's color at `opacity` (see the module's comment). Menus and popovers open over
/// the window's content rather than its background, so they're their own color at `opacity`.
fn see_through(theme: &Theme, opacity: f32) -> Theme {
    let mut theme = theme.clone();
    let base = Hsla {
        a: 1.,
        ..theme.styles.colors.editor_background
    }
    .to_rgb();
    let colors = &mut theme.styles.colors;
    for color in [
        &mut colors.background,
        &mut colors.surface_background,
        &mut colors.element_background,
        &mut colors.element_hover,
        &mut colors.element_active,
        &mut colors.element_selected,
        &mut colors.element_selection_background,
        &mut colors.element_disabled,
        &mut colors.drop_target_background,
        &mut colors.ghost_element_background,
        &mut colors.ghost_element_hover,
        &mut colors.ghost_element_active,
        &mut colors.ghost_element_selected,
        &mut colors.ghost_element_disabled,
        &mut colors.status_bar_background,
        &mut colors.title_bar_background,
        &mut colors.title_bar_inactive_background,
        &mut colors.toolbar_background,
        &mut colors.tab_bar_background,
        &mut colors.tab_inactive_background,
        &mut colors.tab_active_background,
        &mut colors.panel_background,
        &mut colors.panel_overlay_background,
        &mut colors.panel_overlay_hover,
        &mut colors.scrollbar_track_background,
        &mut colors.editor_background,
        &mut colors.editor_gutter_background,
        &mut colors.editor_subheader_background,
        &mut colors.editor_active_line_background,
        &mut colors.editor_highlighted_line_background,
        &mut colors.editor_diff_hunk_added_background,
        &mut colors.editor_diff_hunk_deleted_background,
        &mut colors.terminal_background,
        &mut colors.terminal_ansi_background,
    ] {
        *color = overlay(*color, base);
    }
    colors.elevated_surface_background = colors.elevated_surface_background.opacity(opacity);
    let status = &mut theme.styles.status;
    for color in [
        &mut status.conflict_background,
        &mut status.created_background,
        &mut status.deleted_background,
        &mut status.error_background,
        &mut status.hidden_background,
        &mut status.hint_background,
        &mut status.ignored_background,
        &mut status.info_background,
        &mut status.modified_background,
        &mut status.predictive_background,
        &mut status.renamed_background,
        &mut status.success_background,
        &mut status.unreachable_background,
        &mut status.warning_background,
    ] {
        *color = overlay(*color, base);
    }
    theme
}

/// The least opaque color that, painted over `base`, shows as `color`: GIMP's color to alpha. A
/// color that's already partly transparent is kept, as it was made to be painted over others.
fn overlay(color: Hsla, base: Rgba) -> Hsla {
    if color.a < 1. {
        return color;
    }
    let target = color.to_rgb();
    let channels = [(target.r, base.r), (target.g, base.g), (target.b, base.b)];
    // Each channel needs at least this much of the overlay to reach the target from the base,
    // with the overlay's channel at 1 (to lighten) or 0 (to darken).
    let alpha = channels
        .iter()
        .map(|&(target, base)| {
            if target > base {
                (target - base) / (1. - base)
            } else if target < base {
                (base - target) / base
            } else {
                0.
            }
        })
        .fold(0., f32::max);
    if alpha <= f32::EPSILON {
        return gpui::transparent_black();
    }
    let channel = |target: f32, base: f32| ((target - base * (1. - alpha)) / alpha).clamp(0., 1.);
    Rgba {
        r: channel(target.r, base.r),
        g: channel(target.g, base.g),
        b: channel(target.b, base.b),
        a: alpha,
    }
    .into()
}

/// Copies the picture at `source` and shows it behind the window, deleting the last one's
/// copies. Done when it's shown, or with why it couldn't be.
#[cfg(not(target_family = "wasm"))]
pub fn choose_picture(source: PathBuf, cx: &mut App) -> gpui::Task<Result<()>> {
    let app_settings = crate::app_settings::AppSettingsStore::global(cx);
    cx.spawn(async move |cx| {
        let name = cx
            .background_spawn(async move { import_picture(&source) })
            .await?;
        let previous = app_settings.update(cx, |store, cx| {
            let previous = store.settings().background_picture.clone();
            store.update(
                |settings| {
                    settings.window_background = WindowBackground::Picture;
                    settings.background_picture = Some(name.clone());
                },
                cx,
            );
            previous
        });
        if let Some(previous) = previous {
            cx.update(|cx| {
                forget_picture(&previous, false, cx);
                forget_picture(&previous, true, cx);
            });
        }
        cx.background_spawn(async move { remove_other_pictures(Some(&name)).log_err() })
            .detach();
        Ok(())
    })
}

/// The web app's Choose…: `bytes`, a picture picked on the browser's device, copied by its
/// first machine's server and shown behind the window, the last one's copies deleted there.
#[cfg(target_family = "wasm")]
pub fn choose_picture(bytes: Vec<u8>, cx: &mut App) -> gpui::Task<Result<()>> {
    browser::choose_picture(bytes, cx)
}

#[cfg(test)]
mod tests {
    use gpui::{Hsla, Rgba, rgb};

    use super::overlay;

    /// `top` painted over `base`, as the renderer blends them.
    fn over(top: Hsla, base: Rgba) -> Rgba {
        let top = top.to_rgb();
        let mix =
            |top_channel: f32, base_channel: f32| top_channel * top.a + base_channel * (1. - top.a);
        Rgba {
            r: mix(top.r, base.r),
            g: mix(top.g, base.g),
            b: mix(top.b, base.b),
            a: 1.,
        }
    }

    /// Painted over the base, a surface's overlay shows as the surface's own color, and the
    /// base's own color adds nothing.
    #[test]
    fn overlays_show_as_their_color_over_the_editor() {
        // JetBrains Dark's editor, under its panel, a selected row, itself, black, white and its
        // accent.
        let editor = rgb(0x1e1f22);
        for color in [0x26282b, 0x43454a, 0x1e1f22, 0x000000, 0xffffff, 0x3474f0] {
            let shown = over(overlay(Hsla::from(rgb(color)), editor), editor);
            let expected = rgb(color);
            for (shown, expected) in [
                (shown.r, expected.r),
                (shown.g, expected.g),
                (shown.b, expected.b),
            ] {
                assert!(
                    (shown - expected).abs() < 0.002,
                    "{color:06x} shows as {shown} for {expected}"
                );
            }
        }
        assert_eq!(overlay(Hsla::from(editor), editor).a, 0.);
        // A color made to be painted over others is kept.
        let hover = Hsla::from(rgb(0xffffff)).opacity(0.1);
        assert_eq!(overlay(hover, editor), hover);
    }
}
