//! Tests for the bounded cache of glyphs' raster bounds.

use super::*;
use crate::NoopTextSystem;

fn params(glyph: u32) -> RenderGlyphParams {
    RenderGlyphParams {
        font_id: FontId(1),
        glyph_id: GlyphId(glyph),
        font_size: px(13.),
        subpixel_variant: Point::default(),
        scale_factor: 2.,
        is_emoji: false,
        subpixel_rendering: false,
        dilation: 0,
    }
}

#[test]
fn raster_bounds_never_exceeds_its_cap() -> Result<()> {
    let text_system = TextSystem::new(Arc::new(NoopTextSystem::new()));
    let glyphs = MAX_RASTER_BOUNDS as u32 + 3;
    for glyph in 0..glyphs {
        text_system.raster_bounds(&params(glyph))?;
        assert!(text_system.raster_bounds.read().len() <= MAX_RASTER_BOUNDS);
    }
    // The table was emptied once when full; entries added after are kept.
    assert_eq!(text_system.raster_bounds.read().len(), 3);
    assert!(
        text_system
            .raster_bounds
            .read()
            .contains_key(&params(glyphs - 1))
    );
    // An evicted entry is measured again on demand.
    text_system.raster_bounds(&params(0))?;
    assert_eq!(text_system.raster_bounds.read().len(), 4);
    Ok(())
}

#[test]
fn add_fonts_clears_cached_raster_bounds() -> Result<()> {
    let text_system = TextSystem::new(Arc::new(NoopTextSystem::new()));
    text_system.raster_bounds(&params(7))?;
    assert_eq!(text_system.raster_bounds.read().len(), 1);

    text_system.add_fonts(Vec::new())?;
    assert!(text_system.raster_bounds.read().is_empty());
    Ok(())
}
