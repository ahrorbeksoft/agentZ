//! Tests ported from GPUI's shared text-system tests (`gpui_platform/tests/text_system.rs`
//! there), run against `CosmicTextSystem` directly, with the fonts in
//! `crates/gpui/test_fonts` (each made by the script beside it).

use super::*;
use gpui::{FontWeight, px};

const IBM_PLEX: &[u8] =
    include_bytes!("../../../../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");
/// Covers "A" and "m" but not "b", with ascent 800 and descent 200 at 1000 units per em.
const COLOR_FONT: &[u8] = include_bytes!("../../../gpui/test_fonts/GpuiTestColor.ttf");
/// Covers "A" with a COLRv1 color glyph that also has a plain outline.
const COLOR_V1_FONT: &[u8] = include_bytes!("../../../gpui/test_fonts/GpuiTestColorV1.ttf");
const LILEX: &[u8] = include_bytes!("../../../../assets/fonts/lilex/Lilex-Regular.ttf");
/// Regular and Bold named instances whose stems differ in width.
const VARIABLE_FONT: &[u8] = include_bytes!("../../../gpui/test_fonts/GpuiTestVariable.ttf");
/// A weight axis from 100 to 900 and no named instances; covers "m" and "l".
const WEIGHT_AXIS_FONT: &[u8] = include_bytes!("../../../gpui/test_fonts/GpuiTestWeightAxis.ttf");
/// Both faces cover "m" and "y", with a different glyph ID for "y"; only Bold covers "x".
const FALLBACK_REGULAR: &[u8] =
    include_bytes!("../../../gpui/test_fonts/GpuiTestFallback-Regular.ttf");
const FALLBACK_BOLD: &[u8] = include_bytes!("../../../gpui/test_fonts/GpuiTestFallback-Bold.ttf");

fn text_system(fonts: &[&'static [u8]]) -> Result<CosmicTextSystem> {
    let text_system = CosmicTextSystem::new_without_system_fonts("IBM Plex Sans");
    text_system.add_fonts(fonts.iter().map(|font| Cow::Borrowed(*font)).collect())?;
    Ok(text_system)
}

/// A glyph and the face it was drawn from.
///
/// Text systems may give one face several `FontId`s, so faces are told apart by their metrics.
#[derive(Debug, PartialEq)]
struct FaceGlyph {
    glyph_id: GlyphId,
    units_per_em: u32,
    ascent: f32,
    descent: f32,
}

impl FaceGlyph {
    fn new(text_system: &CosmicTextSystem, font_id: FontId, glyph_id: GlyphId) -> Self {
        let FontMetrics {
            units_per_em,
            ascent,
            descent,
            ..
        } = text_system.font_metrics(font_id);
        Self {
            glyph_id,
            units_per_em,
            ascent,
            descent,
        }
    }
}

/// The glyph shaped for the character at `index`.
fn shaped_glyph_at(
    text_system: &CosmicTextSystem,
    layout: &LineLayout,
    index: usize,
) -> Option<FaceGlyph> {
    layout.runs.iter().find_map(|run| {
        let glyph = run.glyphs.iter().find(|glyph| glyph.index == index)?;
        Some(FaceGlyph::new(text_system, run.font_id, glyph.id))
    })
}

/// The glyph `font_id` has for `character`.
fn expected_glyph(
    text_system: &CosmicTextSystem,
    font_id: FontId,
    character: char,
) -> Option<FaceGlyph> {
    let glyph_id = text_system.glyph_for_char(font_id, character)?;
    Some(FaceGlyph::new(text_system, font_id, glyph_id))
}

/// The width of the ink `character` draws at 64px.
fn ink_width(text_system: &CosmicTextSystem, font_id: FontId, character: char) -> Result<i32> {
    let glyph_id = text_system
        .glyph_for_char(font_id, character)
        .with_context(|| format!("no glyph for {character:?}"))?;
    glyph_ink_width(text_system, font_id, glyph_id)
}

/// The width of the ink `glyph_id` draws at 64px.
fn glyph_ink_width(
    text_system: &CosmicTextSystem,
    font_id: FontId,
    glyph_id: GlyphId,
) -> Result<i32> {
    let bounds = text_system.glyph_raster_bounds(&RenderGlyphParams {
        font_id,
        glyph_id,
        font_size: px(64.),
        subpixel_variant: Default::default(),
        scale_factor: 1.,
        is_emoji: false,
        subpixel_rendering: false,
        dilation: 0,
    })?;
    Ok(bounds.size.width.0)
}

#[test]
fn fallback_glyphs_do_not_change_line_ascent_or_descent() -> Result<()> {
    let text_system = CosmicTextSystem::new_without_system_fonts("GpuiTestColor");
    text_system.add_fonts(vec![Cow::Borrowed(COLOR_FONT), Cow::Borrowed(IBM_PLEX)])?;

    // GpuiTestColor has ascent 800 / descent 200 (upem 1000) and only covers 'A' and 'm'.
    // IBM Plex Sans has taller metrics (ascent 1025 / descent 275, upem 1000) and covers 'x'.
    let font_with_explicit_fallback = Font {
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![
            "IBM Plex Sans".to_string(),
        ])),
        ..gpui::font("GpuiTestColor")
    };
    let font_without_explicit_fallback = gpui::font("GpuiTestColor");
    let fallback_id = text_system.font_id(&gpui::font("IBM Plex Sans"))?;
    let font_size = gpui::px(20.0);

    for primary_font in [
        &font_with_explicit_fallback,
        &font_without_explicit_fallback,
    ] {
        let primary_id = text_system.font_id(primary_font)?;

        let primary_only = text_system.layout_line(
            "Am",
            font_size,
            &[FontRun {
                len: 2,
                font_id: primary_id,
            }],
        );
        let with_fallback = text_system.layout_line(
            "Amx",
            font_size,
            &[FontRun {
                len: 3,
                font_id: primary_id,
            }],
        );
        assert!(
            with_fallback
                .runs
                .iter()
                .any(|run| run.font_id == fallback_id),
            "expected 'x' to fall back to IBM Plex Sans"
        );
        assert_eq!(with_fallback.ascent, primary_only.ascent);
        assert_eq!(with_fallback.descent, primary_only.descent);
        assert_eq!(with_fallback.ascent, gpui::px(16.0));
        assert_eq!(with_fallback.descent, gpui::px(4.0));

        // Paragraph-separator splitting should also preserve primary font metrics.
        let with_separator = text_system.layout_line(
            "A\u{001c}x",
            font_size,
            &[FontRun {
                len: "A\u{001c}x".len(),
                font_id: primary_id,
            }],
        );
        assert_eq!(with_separator.ascent, primary_only.ascent);
        assert_eq!(with_separator.descent, primary_only.descent);
    }

    // Explicit secondary FontRuns still contribute to the line's ascent/descent.
    let primary_id = text_system.font_id(&font_with_explicit_fallback)?;
    let explicit_runs = text_system.layout_line(
        "Amx",
        font_size,
        &[
            FontRun {
                len: 2,
                font_id: primary_id,
            },
            FontRun {
                len: 1,
                font_id: fallback_id,
            },
        ],
    );
    assert_eq!(explicit_runs.ascent, gpui::px(20.5));
    assert_eq!(explicit_runs.descent, gpui::px(5.5));

    Ok(())
}

/// A variable font is drawn at a weight between its named instances.
#[test]
fn variable_font_draws_weights_between_its_named_instances() -> Result<()> {
    let text_system = text_system(&[VARIABLE_FONT])?;
    let widths = [FontWeight::NORMAL, FontWeight(550.), FontWeight::BOLD]
        .into_iter()
        .map(|weight| {
            let font_id = text_system.font_id(&Font {
                weight,
                ..gpui::font("GpuiTestVariable")
            })?;
            ink_width(&text_system, font_id, 'l')
        })
        .collect::<Result<Vec<_>>>()?;
    assert!(
        widths.is_sorted_by(|a, b| a < b),
        "stems at 400, 550 and 700 should widen, got {widths:?}"
    );
    Ok(())
}

/// A variable font without named instances is drawn at the requested weight.
#[test]
fn variable_font_without_named_instances_draws_the_requested_weight() -> Result<()> {
    let text_system = text_system(&[WEIGHT_AXIS_FONT])?;
    let widths = [FontWeight::THIN, FontWeight::NORMAL, FontWeight::BLACK]
        .into_iter()
        .map(|weight| {
            let font_id = text_system.font_id(&Font {
                weight,
                ..gpui::font("GpuiTestWeightAxis")
            })?;
            ink_width(&text_system, font_id, 'l')
        })
        .collect::<Result<Vec<_>>>()?;
    assert!(
        widths.is_sorted_by(|a, b| a < b),
        "stems at 100, 400 and 900 should widen, got {widths:?}"
    );
    Ok(())
}

/// A font that lacks the requested weight falls back to the face of that weight.
#[test]
fn fallback_fonts_follow_a_weight_the_font_lacks() -> Result<()> {
    let text_system = text_system(&[COLOR_FONT, FALLBACK_REGULAR, FALLBACK_BOLD])?;
    for weight in [FontWeight::NORMAL, FontWeight::BOLD] {
        let font_id = text_system.font_id(&Font {
            weight,
            fallbacks: Some(FontFallbacks::from_fonts(vec!["GpuiTestFallback".into()])),
            ..gpui::font("GpuiTestColor")
        })?;
        let fallback_id = text_system.font_id(&Font {
            weight,
            ..gpui::font("GpuiTestFallback")
        })?;

        let layout = text_system.layout_line("Ay", px(16.), &[FontRun { font_id, len: 2 }]);

        assert_eq!(
            shaped_glyph_at(&text_system, &layout, 1),
            expected_glyph(&text_system, fallback_id, 'y'),
            "a font with only a regular face falls back to the face of the requested weight {weight:?}"
        );
    }
    Ok(())
}

/// A variable fallback font is drawn at the requested weight when the font lacks it.
#[test]
fn variable_fallback_fonts_draw_a_weight_the_font_lacks() -> Result<()> {
    let text_system = text_system(&[COLOR_FONT, WEIGHT_AXIS_FONT])?;
    let widths = [FontWeight::THIN, FontWeight::NORMAL, FontWeight::BLACK]
        .into_iter()
        .map(|weight| {
            let font_id = text_system.font_id(&Font {
                weight,
                fallbacks: Some(FontFallbacks::from_fonts(vec!["GpuiTestWeightAxis".into()])),
                ..gpui::font("GpuiTestColor")
            })?;
            let layout = text_system.layout_line("Al", px(16.), &[FontRun { font_id, len: 2 }]);
            let (fallback_id, glyph_id) = layout
                .runs
                .iter()
                .find_map(|run| {
                    let glyph = run.glyphs.iter().find(|glyph| glyph.index == 1)?;
                    Some((run.font_id, glyph.id))
                })
                .context("no glyph for 'l'")?;
            assert_eq!(
                Some(FaceGlyph::new(&text_system, fallback_id, glyph_id)),
                expected_glyph(
                    &text_system,
                    text_system.font_id(&gpui::font("GpuiTestWeightAxis"))?,
                    'l'
                ),
                "'l' falls back to GpuiTestWeightAxis at {weight:?}"
            );
            glyph_ink_width(&text_system, fallback_id, glyph_id)
        })
        .collect::<Result<Vec<_>>>()?;
    assert!(
        widths.is_sorted_by(|a, b| a < b),
        "fallback stems at 100, 400 and 900 should widen, got {widths:?}"
    );
    Ok(())
}

/// Swash draws only COLRv0 layers, so a COLRv1 glyph is drawn as text from its outline: a
/// coverage mask with 1 byte per pixel, not a color image.
#[test]
fn colr_v1_glyphs_are_drawn_as_text() -> Result<()> {
    let text_system = text_system(&[COLOR_V1_FONT])?;
    let font_id = text_system.font_id(&gpui::font("GpuiTestColorV1"))?;
    let font_size = px(24.);
    let layout = text_system.layout_line("A", font_size, &[FontRun { font_id, len: 1 }]);
    let glyphs = layout
        .runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .collect::<Vec<_>>();
    let [glyph] = glyphs[..] else {
        anyhow::bail!("expected one glyph for \"A\", got {glyphs:?}");
    };
    assert!(!glyph.is_emoji);

    let params = RenderGlyphParams {
        font_id,
        glyph_id: glyph.id,
        font_size,
        subpixel_variant: Default::default(),
        scale_factor: 1.,
        is_emoji: glyph.is_emoji,
        subpixel_rendering: false,
        dilation: 0,
    };
    let bounds = text_system.glyph_raster_bounds(&params)?;
    let (size, pixels) = text_system.rasterize_glyph(&params, bounds)?;
    assert_eq!(pixels.len(), size.width.0 as usize * size.height.0 as usize);
    assert!(pixels.iter().any(|&byte| byte > 0), "the glyph is drawn");
    Ok(())
}

/// `Window::paint_emoji` sends any glyph to the polychrome atlas, which holds 4 bytes per
/// pixel, so a glyph without color data is drawn from its outline in black.
#[test]
fn plain_glyphs_rasterized_as_emoji_are_drawn_black() -> Result<()> {
    let text_system = text_system(&[LILEX])?;
    let font_id = text_system.font_id(&gpui::font("Lilex"))?;
    let params = RenderGlyphParams {
        font_id,
        glyph_id: text_system
            .glyph_for_char(font_id, 'A')
            .context("no glyph for 'A'")?,
        font_size: px(24.),
        subpixel_variant: Default::default(),
        scale_factor: 1.,
        is_emoji: true,
        subpixel_rendering: false,
        dilation: 0,
    };
    let bounds = text_system.glyph_raster_bounds(&params)?;
    let (size, pixels) = text_system.rasterize_glyph(&params, bounds)?;
    assert_eq!(
        pixels.len(),
        size.width.0 as usize * size.height.0 as usize * 4
    );
    assert!(
        pixels
            .chunks_exact(4)
            .all(|pixel| matches!(pixel, [0, 0, 0, _])),
        "every pixel is black"
    );
    assert!(
        pixels.chunks_exact(4).any(|pixel| pixel[3] > 0),
        "the glyph is drawn"
    );
    Ok(())
}
