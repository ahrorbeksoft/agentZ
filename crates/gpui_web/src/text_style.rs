//! The text style the web app draws with, picked for the browser's operating system so text
//! in the page looks like GPUI's own desktop app beside it: unhinted and font-smoothed like
//! CoreGraphics on a Mac, unhinted like CoreText on iOS, hinted and gamma-corrected like
//! DirectWrite elsewhere, with LCD subpixel antialiasing only where a desktop panel's stripe
//! order can be assumed.

use gpui_wgpu::{GlyphBlending, GlyphRasterization};

pub(crate) struct TextStyle {
    pub rasterization: GlyphRasterization,
    pub blending: GlyphBlending,
    pub subpixel: bool,
}

/// The text style of GPUI's own app on the browser's operating system, so text in the page
/// looks like the desktop app's beside it.
pub(crate) fn text_style(os: gpui::OperatingSystem, coarse_pointer: bool) -> TextStyle {
    match os {
        gpui::OperatingSystem::Mac => TextStyle {
            rasterization: GlyphRasterization::Smoothed,
            blending: GlyphBlending::Linear,
            subpixel: false,
        },
        gpui::OperatingSystem::Ios => TextStyle {
            rasterization: GlyphRasterization::Unhinted,
            blending: GlyphBlending::Linear,
            subpixel: false,
        },
        // LCD subpixel text needs the panel's stripe order, which a browser doesn't tell and
        // phones and tablets don't have; desktop Linux/Windows keep it where the renderer
        // can, as native does.
        _ => TextStyle {
            rasterization: GlyphRasterization::Hinted,
            blending: GlyphBlending::GammaCorrected,
            subpixel: !coarse_pointer,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_style_matches_the_host_os() {
        let style = text_style(gpui::OperatingSystem::Mac, false);
        assert_eq!(style.rasterization, GlyphRasterization::Smoothed);
        assert_eq!(style.blending, GlyphBlending::Linear);
        assert!(!style.subpixel);

        let style = text_style(gpui::OperatingSystem::Ios, true);
        assert_eq!(style.rasterization, GlyphRasterization::Unhinted);
        assert_eq!(style.blending, GlyphBlending::Linear);
        assert!(!style.subpixel);

        let style = text_style(gpui::OperatingSystem::Linux, false);
        assert_eq!(style.rasterization, GlyphRasterization::Hinted);
        assert_eq!(style.blending, GlyphBlending::GammaCorrected);
        assert!(style.subpixel);

        for os in [gpui::OperatingSystem::Android, gpui::OperatingSystem::Linux] {
            let style = text_style(os, true);
            assert_eq!(style.rasterization, GlyphRasterization::Hinted);
            assert!(!style.subpixel);
        }
    }
}
