//! Renders Mermaid diagrams to raster-safe SVG with merman, apart from GPUI. The desktop app
//! calls it through `mermaid_render`, which measures labels with GPUI's SVG renderer; the web
//! app loads it as a module of its own (`mermaid_web`) the first time a diagram shows, since
//! merman is about a quarter of the app's code and most pages never draw a diagram.

use serde::{Deserialize, Serialize};

#[cfg(feature = "render")]
mod render;

#[cfg(feature = "render")]
pub use render::render;

/// How a diagram looks: the editor's colors as a merman Theme v2 document, which
/// `mermaid_render` builds from GPUI's theme, and the labels' font.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagramStyle {
    pub dark_mode: bool,
    pub font_family: String,
    pub theme: serde_json::Value,
}

/// The font a label is measured in.
#[derive(Debug, Clone, Copy)]
pub struct TextFont<'a> {
    /// The `font-family` list.
    pub family: &'a str,
    /// The `font-size`, in pixels.
    pub size: f32,
    /// The `font-weight`.
    pub weight: &'a str,
    /// The `font-style`.
    pub style: &'a str,
}

/// Measures a label's width in pixels, with the fonts the diagram is drawn in.
pub type MeasureText = dyn Fn(&str, &TextFont<'_>) -> Result<f32, String> + Send + Sync;
