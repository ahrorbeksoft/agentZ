//! The rendering itself, with merman, which only what renders diagrams links.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use anyhow::{Context as _, Result, anyhow};
use merman::svg::{
    DeterministicTextMeasurer, MeasurementProfileId, TextMeasurementPolicy, TextMeasurementProfile,
    TextMeasurementProfileIdentity, TextStyle,
};
use merman::theme::{Appearance, ThemeCompiler, ThemeSelection};

use crate::{DiagramStyle, MeasureText, TextFont};

pub fn render(source: &str, style: &DiagramStyle, measure: Arc<MeasureText>) -> Result<String> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let diagram_id = format!("merman-{id}");

    let control = merman::OperationControl::new();
    let renderer = merman::Renderer::new().with_presentation_engine(
        merman::MermaidEngine::new().with_site_config(to_merman_config(style)?),
    );
    let label_measurer = Arc::new(LabelMeasurer {
        measure,
        font_family: style.font_family.clone(),
        measurements: Mutex::new(Measurements {
            widths: HashMap::new(),
            remaining_budget: MEASUREMENT_BUDGET,
        }),
        error: OnceLock::new(),
        control: control.clone(),
    });
    let text_measurer = DeterministicTextMeasurer::default().with_width_callback({
        let label_measurer = label_measurer.clone();
        move |text, style| label_measurer.width(text, style)
    });
    let measurement_profile = TextMeasurementProfile::new(
        TextMeasurementProfileIdentity::new(MeasurementProfileId::new("zed.svg-renderer")?, "1")?,
        text_measurer,
    );
    let request = merman::SvgRequest {
        environment: merman::SvgEnvironment::deterministic()
            .with_text_measurement_policy(TextMeasurementPolicy::uniform(measurement_profile)),
        options: merman::svg::SvgRenderOptions {
            diagram_id: Some(diagram_id),
            ..merman::svg::SvgRenderOptions::default()
        },
        pipeline: Some(merman::svg::SvgPipeline::resvg_safe()),
        ..merman::SvgRequest::default()
    }
    .with_native_theme(theme_selection(style)?);

    let output = renderer.render_svg_data(merman::RenderRequest::svg(source, control, request));
    if let Some(error) = label_measurer.error.get() {
        return Err(anyhow!("failed to measure mermaid text: {error}"));
    }
    output
        .context("merman render failed")?
        .context("merman found no diagram")
}

fn theme_selection(style: &DiagramStyle) -> Result<ThemeSelection> {
    let appearance = if style.dark_mode {
        Appearance::Dark
    } else {
        Appearance::Light
    };
    let theme = ThemeCompiler::new()
        // Keep the editor's series fills, but let Merman adjust low-contrast strokes.
        // For example, Ayu Light's yellow is only 1.89:1 against its canvas.
        .with_auto_fix_contrast(true)
        .compile(
            &serde_json::from_value(style.theme.clone())?,
            Some(appearance),
        )?;
    Ok(ThemeSelection::compiled(theme))
}

const MEASUREMENT_BUDGET: usize = 2 << 20;

struct LabelMeasurer {
    measure: Arc<MeasureText>,
    font_family: String,
    measurements: Mutex<Measurements>,
    error: OnceLock<String>,
    control: merman::OperationControl,
}

#[derive(PartialEq, Eq, Hash)]
struct FontKey {
    family: String,
    size_bits: u32,
    weight: String,
    style: String,
}

struct Measurements {
    widths: HashMap<FontKey, HashMap<String, f64>>,
    remaining_budget: usize,
}

impl LabelMeasurer {
    fn width(&self, text: &str, style: &TextStyle) -> f64 {
        if self.error.get().is_some() {
            return 0.0;
        }
        let font = TextFont {
            family: style
                .font_family
                .as_deref()
                .filter(|family| !family.is_empty())
                .unwrap_or(&self.font_family),
            size: style.font_size as f32,
            weight: style.font_weight.as_deref().unwrap_or("normal"),
            style: style.font_style.as_deref().unwrap_or("normal"),
        };
        let mut measurements = self
            .measurements
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Measurements {
            widths,
            remaining_budget,
        } = &mut *measurements;
        let widths = widths
            .entry(FontKey {
                family: font.family.to_owned(),
                size_bits: font.size.to_bits(),
                weight: font.weight.to_owned(),
                style: font.style.to_owned(),
            })
            .or_default();
        if let Some(width) = widths.get(text) {
            return *width;
        }
        let Some(budget_after_measurement) = remaining_budget.checked_sub(measurement_cost(text))
        else {
            return self.fail("the diagram has too much text".to_string());
        };
        *remaining_budget = budget_after_measurement;
        let width = match (self.measure)(text, &font) {
            Ok(width) => f64::from(width),
            Err(error) => return self.fail(error),
        };
        widths.insert(text.to_owned(), width);
        width
    }

    fn fail(&self, error: String) -> f64 {
        self.error.get_or_init(|| error);
        self.control.cancel();
        0.0
    }
}

fn measurement_cost(text: &str) -> usize {
    let len = text.len();
    64 + len + len.saturating_mul(len) / 4096
}

fn to_merman_config(style: &DiagramStyle) -> Result<merman::SourcePresentationConfig> {
    let mut secure_keys = merman::default_site_config()
        .as_value()
        .get("secure")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .context("merman has no default secure keys")?;
    secure_keys.extend(["themeVariables", "fontSize"].map(serde_json::Value::from));

    Ok(merman::SourcePresentationConfig::from_value(
        serde_json::json!({
            "look": "classic",
            "secure": secure_keys,
            "fontFamily": style.font_family,
            // resvg can't rasterize HTML `<foreignObject>` labels, so merman's
            // raster-safe pipeline replaces them with wrapped native SVG text.
            "htmlLabels": true,
            "flowchart": {
                "htmlLabels": true,
                "padding": 16,
                "wrappingWidth": 200,
                "minNodeWidth": 0,
            },
            "state": {
                "wrappingWidth": 200,
                "minNodeWidth": 0,
            },
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measuring_past_the_budget_cancels_the_render() {
        let control = merman::OperationControl::new();
        let label_measurer = LabelMeasurer {
            measure: Arc::new(|_, _| Ok(10.)),
            font_family: "IBM Plex Sans".to_string(),
            measurements: Mutex::new(Measurements {
                widths: HashMap::new(),
                remaining_budget: 0,
            }),
            error: OnceLock::new(),
            control: control.clone(),
        };

        assert_eq!(label_measurer.width("label", &TextStyle::default()), 0.0);
        assert!(control.is_cancelled());
    }

    #[test]
    fn a_failed_measurement_fails_the_render() {
        let accents = [
            "#2563ebff",
            "#7c3aedff",
            "#0891b2ff",
            "#b45309ff",
            "#059669ff",
            "#db2777ff",
            "#475569ff",
            "#dc2626ff",
        ];
        let style = DiagramStyle {
            dark_mode: false,
            font_family: "IBM Plex Sans".into(),
            theme: serde_json::json!({
                "schema_version": 2,
                "seed": {
                    "canvas": "#ffffffff",
                    "surface": "#f8fafcff",
                    "ink": "#0f172aff",
                    "accent": "#2563ebff",
                    "warn": "#b45309ff",
                    "danger": "#dc2626ff",
                },
                "appearances": {
                    "light": {
                        "data": { "ink": accents, "fill": accents, "fill_ink": "auto" },
                    },
                },
            }),
        };
        let error = render(
            "flowchart LR\nA[label]",
            &style,
            Arc::new(|_, _| Err("no fonts".to_string())),
        )
        .expect_err("render succeeded");
        assert_eq!(
            error.to_string(),
            "failed to measure mermaid text: no fonts"
        );
    }
}
